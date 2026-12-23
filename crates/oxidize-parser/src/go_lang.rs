use crate::{
    compound_assign_op, node_text, parse_number, parse_tree, unquote, warn_unsupported, ParseError,
};
use oxidize_ir::{
    Diagnostic, IrBinOp, IrExpr, IrField, IrFunction, IrModule, IrParam, IrStmt, IrStruct, IrType,
    IrUnaryOp, SourceLang,
};
use tree_sitter::Node;

pub fn parse(source: &str) -> Result<IrModule, ParseError> {
    let tree = parse_tree(source, tree_sitter_go::LANGUAGE.into())?;
    let root = tree.root_node();
    let mut module = IrModule::new(SourceLang::Go);

    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        match child.kind() {
            "package_clause" | "comment" => {}
            "import_declaration" => {
                module.imports.push(node_text(child, source).trim().to_string());
            }
            "function_declaration" => {
                if let Some(f) = lower_function(child, source, false, &mut module.diagnostics) {
                    module.functions.push(f);
                }
            }
            "method_declaration" => {
                if let Some(f) = lower_function(child, source, true, &mut module.diagnostics) {
                    module.functions.push(f);
                }
            }
            "type_declaration" => {
                lower_type_decl(child, source, &mut module.structs);
            }
            _ => {
                let mut stmts = lower_stmt(child, source, &mut module.diagnostics);
                module.top_level_stmts.append(&mut stmts);
            }
        }
    }

    Ok(module)
}

fn lower_type_decl(node: Node<'_>, source: &str, structs: &mut Vec<IrStruct>) {
    let mut cursor = node.walk();
    for spec in node.named_children(&mut cursor) {
        if spec.kind() == "type_spec" {
            let name = spec
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_string())
                .unwrap_or_else(|| "Item".to_string());
            if let Some(ty_node) = spec.child_by_field_name("type") {
                if ty_node.kind() == "struct_type" {
                    let mut fields = Vec::new();
                    let mut tc = ty_node.walk();
                    for child in ty_node.named_children(&mut tc) {
                        if child.kind() == "field_declaration_list" {
                            let mut fc = child.walk();
                            for field in child.named_children(&mut fc) {
                                if field.kind() == "field_declaration" {
                                    let fname = field
                                        .child_by_field_name("name")
                                        .map(|n| node_text(n, source).to_string())
                                        .unwrap_or_else(|| "field".to_string());
                                    let fty = field
                                        .child_by_field_name("type")
                                        .map(|t| IrType::from_hint(node_text(t, source)))
                                        .unwrap_or(IrType::Int);
                                    fields.push(IrField {
                                        name: fname,
                                        ty: fty,
                                        default_value: None,
                                    });
                                }
                            }
                        }
                    }
                    structs.push(IrStruct {
                        name,
                        fields,
                        methods: Vec::new(),
                    });
                }
            }
        }
    }
}

fn lower_function(
    node: Node<'_>,
    source: &str,
    is_method: bool,
    diags: &mut Vec<Diagnostic>,
) -> Option<IrFunction> {
    let name = node
        .child_by_field_name("name")
        .map(|n| node_text(n, source).to_string())?;

    let mut params = Vec::new();
    if let Some(param_list) = node.child_by_field_name("parameters") {
        let mut cursor = param_list.walk();
        for p in param_list.named_children(&mut cursor) {
            if p.kind() == "parameter_declaration" {
                let ty = p
                    .child_by_field_name("type")
                    .map(|t| IrType::from_hint(node_text(t, source)))
                    .unwrap_or(IrType::Int);
                let mut pc = p.walk();
                let names: Vec<String> = p
                    .children_by_field_name("name", &mut pc)
                    .map(|n| node_text(n, source).to_string())
                    .collect();
                for pname in names {
                    params.push(IrParam {
                        name: pname,
                        ty: ty.clone(),
                    });
                }
            }
        }
    }

    let return_type = node
        .child_by_field_name("result")
        .map(|r| IrType::from_hint(node_text(r, source)))
        .unwrap_or(IrType::Unit);

    let body = node
        .child_by_field_name("body")
        .map(|b| lower_block(b, source, diags))
        .unwrap_or_default();

    Some(IrFunction {
        name,
        params,
        return_type,
        body,
        is_public: true,
        is_method,
        takes_mut_self: false,
    })
}

fn lower_block(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Vec<IrStmt> {
    if node.kind() != "block" {
        return lower_stmt(node, source, diags);
    }
    let mut out = Vec::new();
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "statement_list" {
            let mut sc = child.walk();
            for s in child.named_children(&mut sc) {
                out.append(&mut lower_stmt(s, source, diags));
            }
        } else {
            out.append(&mut lower_stmt(child, source, diags));
        }
    }
    out
}

fn lower_stmt(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Vec<IrStmt> {
    match node.kind() {
        "comment" | "empty_statement" => Vec::new(),
        "short_var_declaration" => {
            if let (Some(l), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("right"),
            ) {
                let name = l
                    .named_child(0)
                    .map(|n| node_text(n, source).to_string())
                    .unwrap_or_else(|| node_text(l, source).to_string());
                let val = r
                    .named_child(0)
                    .map(|n| lower_expr(n, source))
                    .unwrap_or_else(|| lower_expr(r, source));
                return vec![IrStmt::Let {
                    name,
                    ty: IrType::Inferred,
                    value: Some(val),
                    mutable: true,
                }];
            }
            Vec::new()
        }
        "var_declaration" => {
            let mut stmts = Vec::new();
            let mut cursor = node.walk();
            for spec in node.named_children(&mut cursor) {
                if spec.kind() == "var_spec" {
                    let name = spec
                        .child_by_field_name("name")
                        .map(|n| node_text(n, source).to_string())
                        .unwrap_or_else(|| "x".to_string());
                    let ty = spec
                        .child_by_field_name("type")
                        .map(|t| IrType::from_hint(node_text(t, source)))
                        .unwrap_or(IrType::Inferred);
                    let value = spec
                        .child_by_field_name("value")
                        .and_then(|v| v.named_child(0).or(Some(v)))
                        .map(|v| lower_expr(v, source));
                    stmts.push(IrStmt::Let {
                        name,
                        ty,
                        value,
                        mutable: true,
                    });
                }
            }
            stmts
        }
        "assignment_statement" => {
            if let (Some(l), Some(op), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("operator"),
                node.child_by_field_name("right"),
            ) {
                let target = l
                    .named_child(0)
                    .map(|n| lower_expr(n, source))
                    .unwrap_or_else(|| lower_expr(l, source));
                let val = r
                    .named_child(0)
                    .map(|n| lower_expr(n, source))
                    .unwrap_or_else(|| lower_expr(r, source));
                let op_txt = node_text(op, source);
                let bin = if op_txt == "=" {
                    None
                } else {
                    compound_assign_op(op_txt)
                };
                return vec![IrStmt::Assign {
                    target,
                    op: bin,
                    value: val,
                }];
            }
            Vec::new()
        }
        "inc_statement" | "dec_statement" => {
            let target = node
                .named_child(0)
                .map(|n| lower_expr(n, source))
                .unwrap_or_else(|| IrExpr::Ident("i".to_string()));
            let op = if node.kind() == "dec_statement" {
                IrBinOp::Sub
            } else {
                IrBinOp::Add
            };
            vec![IrStmt::Assign {
                target,
                op: Some(op),
                value: IrExpr::IntLit(1),
            }]
        }
        "return_statement" => {
            let expr = node
                .named_child(0)
                .and_then(|list| list.named_child(0).or(Some(list)))
                .map(|n| lower_expr(n, source));
            vec![IrStmt::Return(expr)]
        }
        "call_expression" => {
            if let Some(func) = node.child_by_field_name("function") {
                let ftxt = node_text(func, source);
                if matches!(ftxt, "fmt.Println" | "fmt.Print" | "println" | "print") {
                    let args = extract_args(node, source);
                    return vec![IrStmt::Print {
                        args,
                        newline: ftxt.ends_with("ln"),
                    }];
                }
            }
            vec![IrStmt::Expr(lower_expr(node, source))]
        }
        "expression_statement" => {
            if let Some(inner) = node.named_child(0) {
                return lower_stmt(inner, source, diags);
            }
            Vec::new()
        }
        "if_statement" => {
            let cond = node
                .child_by_field_name("condition")
                .map(|c| lower_expr(c, source))
                .unwrap_or(IrExpr::BoolLit(true));
            let then_body = node
                .child_by_field_name("consequence")
                .map(|b| lower_block(b, source, diags))
                .unwrap_or_default();
            let else_body = node
                .child_by_field_name("alternative")
                .map(|b| lower_block(b, source, diags))
                .unwrap_or_default();
            vec![IrStmt::If {
                condition: cond,
                then_body,
                else_body,
            }]
        }
        "for_statement" => lower_for(node, source, diags),
        "break_statement" => vec![IrStmt::Break],
        "continue_statement" => vec![IrStmt::Continue],
        _ => {
            warn_unsupported(node, "Go", diags);
            vec![IrStmt::Comment(format!(
                "TODO(oxidize): {}",
                node_text(node, source).trim()
            ))]
        }
    }
}

fn lower_for(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Vec<IrStmt> {
    let body = node
        .child_by_field_name("body")
        .map(|b| lower_block(b, source, diags))
        .unwrap_or_default();

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "for_clause" => {
                let init = child
                    .child_by_field_name("initializer")
                    .map(|i| lower_stmt(i, source, diags))
                    .unwrap_or_default();
                let cond = child
                    .child_by_field_name("condition")
                    .map(|c| lower_expr(c, source));
                if let (
                    Some(IrStmt::Let {
                        name,
                        value: Some(start),
                        ..
                    }),
                    Some(IrExpr::Binary {
                        left,
                        op,
                        right: end,
                    }),
                ) = (init.first(), cond.as_ref())
                {
                    if matches!(left.as_ref(), IrExpr::Ident(id) if id == name)
                        && matches!(op, IrBinOp::Lt | IrBinOp::Lte)
                    {
                        return vec![IrStmt::ForRange {
                            var: name.clone(),
                            start: start.clone(),
                            end: (**end).clone(),
                            inclusive: *op == IrBinOp::Lte,
                            body,
                        }];
                    }
                }
                let mut stmts = init;
                let mut loop_body = body;
                if let Some(upd) = child.child_by_field_name("update") {
                    loop_body.append(&mut lower_stmt(upd, source, diags));
                }
                stmts.push(IrStmt::While {
                    condition: cond.unwrap_or(IrExpr::BoolLit(true)),
                    body: loop_body,
                });
                return stmts;
            }
            "range_clause" => {
                let var = child
                    .child_by_field_name("left")
                    .map(|l| {
                        let txt = node_text(l, source);
                        txt.split(',').last().unwrap_or("item").trim().to_string()
                    })
                    .unwrap_or_else(|| "item".to_string());
                let iter = child
                    .child_by_field_name("right")
                    .map(|r| lower_expr(r, source))
                    .unwrap_or(IrExpr::ArrayLit(Vec::new()));
                return vec![IrStmt::ForEach {
                    var,
                    iterable: iter,
                    body,
                }];
            }
            "block" => {}
            _ => {
                return vec![IrStmt::While {
                    condition: lower_expr(child, source),
                    body,
                }];
            }
        }
    }

    vec![IrStmt::While {
        condition: IrExpr::BoolLit(true),
        body,
    }]
}

fn extract_args(call_node: Node<'_>, source: &str) -> Vec<IrExpr> {
    let mut args = Vec::new();
    if let Some(arg_list) = call_node.child_by_field_name("arguments") {
        let mut cursor = arg_list.walk();
        for c in arg_list.named_children(&mut cursor) {
            args.push(lower_expr(c, source));
        }
    }
    args
}

fn lower_expr(node: Node<'_>, source: &str) -> IrExpr {
    match node.kind() {
        "int_literal" | "float_literal" => parse_number(node_text(node, source)),
        "true" => IrExpr::BoolLit(true),
        "false" => IrExpr::BoolLit(false),
        "nil" => IrExpr::NullLit,
        "interpreted_string_literal" | "raw_string_literal" => {
            IrExpr::StringLit(unquote(node_text(node, source)))
        }
        "identifier" | "field_identifier" => IrExpr::Ident(node_text(node, source).to_string()),
        "parenthesized_expression" => node
            .named_child(0)
            .map(|n| lower_expr(n, source))
            .unwrap_or_else(|| IrExpr::Raw(node_text(node, source).to_string())),
        "binary_expression" => {
            if let (Some(l), Some(op), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("operator"),
                node.child_by_field_name("right"),
            ) {
                if let Some(bin_op) = IrBinOp::from_symbol(node_text(op, source)) {
                    return IrExpr::Binary {
                        left: Box::new(lower_expr(l, source)),
                        op: bin_op,
                        right: Box::new(lower_expr(r, source)),
                    };
                }
            }
            IrExpr::Raw(node_text(node, source).to_string())
        }
        "unary_expression" => {
            let op_txt = node
                .child_by_field_name("operator")
                .map(|n| node_text(n, source))
                .unwrap_or("!");
            let operand = node
                .child_by_field_name("operand")
                .map(|n| lower_expr(n, source))
                .unwrap_or(IrExpr::BoolLit(false));
            let op = match op_txt.trim() {
                "-" => IrUnaryOp::Neg,
                _ => IrUnaryOp::Not,
            };
            IrExpr::Unary {
                op,
                operand: Box::new(operand),
            }
        }
        "call_expression" => {
            let callee = node
                .child_by_field_name("function")
                .map(|n| lower_expr(n, source))
                .unwrap_or_else(|| IrExpr::Ident("unknown".to_string()));
            let args = extract_args(node, source);
            IrExpr::Call {
                callee: Box::new(callee),
                args,
            }
        }
        "selector_expression" => {
            let obj = node
                .child_by_field_name("operand")
                .map(|n| lower_expr(n, source))
                .unwrap_or_else(|| IrExpr::Ident("obj".to_string()));
            let field = node
                .child_by_field_name("field")
                .map(|n| node_text(n, source).to_string())
                .unwrap_or_default();
            IrExpr::FieldAccess {
                object: Box::new(obj),
                field,
            }
        }
        "index_expression" => {
            let obj = node
                .child_by_field_name("operand")
                .map(|n| lower_expr(n, source))
                .unwrap_or_else(|| IrExpr::Ident("arr".to_string()));
            let idx = node
                .child_by_field_name("index")
                .map(|n| lower_expr(n, source))
                .unwrap_or(IrExpr::IntLit(0));
            IrExpr::Index {
                object: Box::new(obj),
                index: Box::new(idx),
            }
        }
        "composite_literal" => {
            let mut items = Vec::new();
            if let Some(body) = node.child_by_field_name("body") {
                let mut cursor = body.walk();
                for c in body.named_children(&mut cursor) {
                    if c.kind() == "literal_element" {
                        if let Some(inner) = c.named_child(0) {
                            items.push(lower_expr(inner, source));
                        }
                    } else {
                        items.push(lower_expr(c, source));
                    }
                }
            }
            IrExpr::ArrayLit(items)
        }
        _ => IrExpr::Raw(node_text(node, source).to_string()),
    }
}
