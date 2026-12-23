use crate::{
    compound_assign_op, node_text, parse_number, parse_tree, unquote, warn_unsupported, ParseError,
};
use oxidize_ir::{
    Diagnostic, IrBinOp, IrExpr, IrField, IrFunction, IrModule, IrParam, IrStmt, IrStruct, IrType,
    IrUnaryOp, SourceLang,
};
use tree_sitter::Node;

pub fn parse(source: &str) -> Result<IrModule, ParseError> {
    let tree = parse_tree(source, tree_sitter_python::LANGUAGE.into())?;
    let root = tree.root_node();
    let mut module = IrModule::new(SourceLang::Python);

    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        match child.kind() {
            "import_statement" | "import_from_statement" => {
                module.imports.push(node_text(child, source).trim().to_string());
            }
            "function_definition" => {
                if let Some(func) = lower_function(child, source, false, &mut module.diagnostics) {
                    module.functions.push(func);
                }
            }
            "class_definition" => {
                if let Some(st) = lower_class(child, source, &mut module.diagnostics) {
                    module.structs.push(st);
                }
            }
            "comment" => {}
            _ => {
                let mut stmts = lower_stmt(child, source, &mut module.diagnostics);
                module.top_level_stmts.append(&mut stmts);
            }
        }
    }

    Ok(module)
}

fn lower_class(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Option<IrStruct> {
    let name = node
        .child_by_field_name("name")
        .map(|n| node_text(n, source).to_string())?;
    let mut fields = Vec::new();
    let mut methods = Vec::new();

    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for child in body.named_children(&mut cursor) {
            if child.kind() == "function_definition" {
                let fn_name = child
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                if fn_name == "__init__" {
                    // Extract self.<field> = ... as struct fields
                    if let Some(init_body) = child.child_by_field_name("body") {
                        let mut bc = init_body.walk();
                        for stmt in init_body.named_children(&mut bc) {
                            if stmt.kind() == "expression_statement" {
                                if let Some(assign) = stmt.named_child(0) {
                                    if assign.kind() == "assignment" {
                                        if let (Some(lhs), Some(rhs)) = (
                                            assign.child_by_field_name("left"),
                                            assign.child_by_field_name("right"),
                                        ) {
                                            let lhs_txt = node_text(lhs, source);
                                            if let Some(fname) = lhs_txt.strip_prefix("self.") {
                                                let ty = assign
                                                    .child_by_field_name("type")
                                                    .map(|t| IrType::from_hint(node_text(t, source)))
                                                    .unwrap_or(IrType::Int);
                                                let val = lower_expr(rhs, source);
                                                fields.push(IrField {
                                                    name: fname.to_string(),
                                                    ty,
                                                    default_value: Some(val),
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(m) = lower_function(child, source, true, diags) {
                    methods.push(m);
                }
            }
        }
    }

    Some(IrStruct {
        name,
        fields,
        methods,
    })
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
    if let Some(params_node) = node.child_by_field_name("parameters") {
        let mut cursor = params_node.walk();
        for p in params_node.named_children(&mut cursor) {
            match p.kind() {
                "identifier" => {
                    let pname = node_text(p, source);
                    if is_method && pname == "self" {
                        continue;
                    }
                    params.push(IrParam {
                        name: pname.to_string(),
                        ty: IrType::Inferred,
                    });
                }
                "typed_parameter" | "typed_default_parameter" => {
                    let pname = p
                        .named_child(0)
                        .map(|n| node_text(n, source))
                        .unwrap_or("arg");
                    if is_method && pname == "self" {
                        continue;
                    }
                    let ty = p
                        .child_by_field_name("type")
                        .map(|t| IrType::from_hint(node_text(t, source)))
                        .unwrap_or(IrType::Inferred);
                    params.push(IrParam {
                        name: pname.to_string(),
                        ty,
                    });
                }
                "default_parameter" => {
                    let pname = p
                        .child_by_field_name("name")
                        .map(|n| node_text(n, source))
                        .unwrap_or("arg");
                    if is_method && pname == "self" {
                        continue;
                    }
                    params.push(IrParam {
                        name: pname.to_string(),
                        ty: IrType::Inferred,
                    });
                }
                _ => {}
            }
        }
    }

    let return_type = node
        .child_by_field_name("return_type")
        .map(|r| IrType::from_hint(node_text(r, source)))
        .unwrap_or(IrType::Inferred);

    let mut body = Vec::new();
    if let Some(body_node) = node.child_by_field_name("body") {
        let mut cursor = body_node.walk();
        for stmt in body_node.named_children(&mut cursor) {
            body.append(&mut lower_stmt(stmt, source, diags));
        }
    }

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
    let mut out = Vec::new();
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        out.append(&mut lower_stmt(child, source, diags));
    }
    out
}

fn lower_stmt(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Vec<IrStmt> {
    match node.kind() {
        "comment" | "pass_statement" => Vec::new(),
        "expression_statement" => {
            if let Some(inner) = node.named_child(0) {
                return lower_stmt(inner, source, diags);
            }
            Vec::new()
        }
        "assignment" => {
            let lhs = node.child_by_field_name("left");
            let rhs = node.child_by_field_name("right");
            let ty = node
                .child_by_field_name("type")
                .map(|t| IrType::from_hint(node_text(t, source)))
                .unwrap_or(IrType::Inferred);

            if let (Some(l), Some(r)) = (lhs, rhs) {
                if l.kind() == "identifier" {
                    return vec![IrStmt::Let {
                        name: node_text(l, source).to_string(),
                        ty,
                        value: Some(lower_expr(r, source)),
                        mutable: false,
                    }];
                } else {
                    return vec![IrStmt::Assign {
                        target: lower_expr(l, source),
                        op: None,
                        value: lower_expr(r, source),
                    }];
                }
            }
            Vec::new()
        }
        "augmented_assignment" => {
            if let (Some(l), Some(op), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("operator"),
                node.child_by_field_name("right"),
            ) {
                return vec![IrStmt::Assign {
                    target: lower_expr(l, source),
                    op: compound_assign_op(node_text(op, source)),
                    value: lower_expr(r, source),
                }];
            }
            Vec::new()
        }
        "return_statement" => {
            let expr = node.named_child(0).map(|n| lower_expr(n, source));
            vec![IrStmt::Return(expr)]
        }
        "call" => {
            if let Some(func) = node.child_by_field_name("function") {
                if node_text(func, source) == "print" {
                    let args = extract_call_args(node, source);
                    return vec![IrStmt::Print {
                        args,
                        newline: true,
                    }];
                }
            }
            vec![IrStmt::Expr(lower_expr(node, source))]
        }
        "if_statement" => {
            let cond = node
                .child_by_field_name("condition")
                .map(|n| lower_expr(n, source))
                .unwrap_or(IrExpr::BoolLit(true));
            let then_body = node
                .child_by_field_name("consequence")
                .map(|b| lower_block(b, source, diags))
                .unwrap_or_default();

            let mut else_body = Vec::new();
            let mut cursor = node.walk();
            let alternatives: Vec<Node<'_>> = node
                .children_by_field_name("alternative", &mut cursor)
                .collect();
            for alt in alternatives.into_iter().rev() {
                match alt.kind() {
                    "else_clause" => {
                        if let Some(b) = alt.child_by_field_name("body") {
                            else_body = lower_block(b, source, diags);
                        }
                    }
                    "elif_clause" => {
                        let c = alt
                            .child_by_field_name("condition")
                            .map(|n| lower_expr(n, source))
                            .unwrap_or(IrExpr::BoolLit(true));
                        let tb = alt
                            .child_by_field_name("consequence")
                            .map(|b| lower_block(b, source, diags))
                            .unwrap_or_default();
                        else_body = vec![IrStmt::If {
                            condition: c,
                            then_body: tb,
                            else_body,
                        }];
                    }
                    _ => {}
                }
            }

            vec![IrStmt::If {
                condition: cond,
                then_body,
                else_body,
            }]
        }
        "while_statement" => {
            let cond = node
                .child_by_field_name("condition")
                .map(|n| lower_expr(n, source))
                .unwrap_or(IrExpr::BoolLit(true));
            let body = node
                .child_by_field_name("body")
                .map(|b| lower_block(b, source, diags))
                .unwrap_or_default();
            vec![IrStmt::While {
                condition: cond,
                body,
            }]
        }
        "for_statement" => {
            let var = node
                .child_by_field_name("left")
                .map(|n| node_text(n, source).to_string())
                .unwrap_or_else(|| "i".to_string());
            let body = node
                .child_by_field_name("body")
                .map(|b| lower_block(b, source, diags))
                .unwrap_or_default();

            if let Some(right) = node.child_by_field_name("right") {
                if right.kind() == "call" {
                    if let Some(f) = right.child_by_field_name("function") {
                        if node_text(f, source) == "range" {
                            let args = extract_call_args(right, source);
                            let (start, end) = match args.len() {
                                1 => (IrExpr::IntLit(0), args[0].clone()),
                                len if len >= 2 => (args[0].clone(), args[1].clone()),
                                _ => (IrExpr::IntLit(0), IrExpr::IntLit(0)),
                            };
                            return vec![IrStmt::ForRange {
                                var,
                                start,
                                end,
                                inclusive: false,
                                body,
                            }];
                        }
                    }
                }
                return vec![IrStmt::ForEach {
                    var,
                    iterable: lower_expr(right, source),
                    body,
                }];
            }
            Vec::new()
        }
        "break_statement" => vec![IrStmt::Break],
        "continue_statement" => vec![IrStmt::Continue],
        _ => {
            warn_unsupported(node, "Python", diags);
            vec![IrStmt::Comment(format!(
                "TODO(oxidize): {}",
                node_text(node, source).trim()
            ))]
        }
    }
}

fn extract_call_args(call_node: Node<'_>, source: &str) -> Vec<IrExpr> {
    let mut args = Vec::new();
    if let Some(arg_list) = call_node.child_by_field_name("arguments") {
        let mut cursor = arg_list.walk();
        for child in arg_list.named_children(&mut cursor) {
            args.push(lower_expr(child, source));
        }
    }
    args
}

fn lower_expr(node: Node<'_>, source: &str) -> IrExpr {
    match node.kind() {
        "integer" | "float" => parse_number(node_text(node, source)),
        "true" => IrExpr::BoolLit(true),
        "false" => IrExpr::BoolLit(false),
        "none" => IrExpr::NullLit,
        "string" => IrExpr::StringLit(unquote(node_text(node, source))),
        "identifier" => IrExpr::Ident(node_text(node, source).to_string()),
        "parenthesized_expression" => node
            .named_child(0)
            .map(|n| lower_expr(n, source))
            .unwrap_or_else(|| IrExpr::Raw(node_text(node, source).to_string())),
        "binary_operator" | "boolean_operator" => {
            if let (Some(l), Some(op), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("operator"),
                node.child_by_field_name("right"),
            ) {
                let op_str = node_text(op, source);
                if let Some(bin_op) = IrBinOp::from_symbol(op_str) {
                    return IrExpr::Binary {
                        left: Box::new(lower_expr(l, source)),
                        op: bin_op,
                        right: Box::new(lower_expr(r, source)),
                    };
                }
            }
            IrExpr::Raw(node_text(node, source).to_string())
        }
        "comparison_operator" => {
            if node.child_count() >= 3 {
                let l = node.child(0).unwrap();
                let op = node.child(1).unwrap();
                let r = node.child(2).unwrap();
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
        "unary_operator" | "not_operator" => {
            let op_text = node
                .child_by_field_name("operator")
                .map(|n| node_text(n, source))
                .unwrap_or("not");
            let operand = node
                .child_by_field_name("argument")
                .or_else(|| node.named_child(0))
                .map(|n| lower_expr(n, source))
                .unwrap_or(IrExpr::BoolLit(false));
            let op = match op_text.trim() {
                "-" => IrUnaryOp::Neg,
                _ => IrUnaryOp::Not,
            };
            IrExpr::Unary {
                op,
                operand: Box::new(operand),
            }
        }
        "call" => {
            let callee = node
                .child_by_field_name("function")
                .map(|n| lower_expr(n, source))
                .unwrap_or_else(|| IrExpr::Ident("unknown".to_string()));
            let args = extract_call_args(node, source);
            if let IrExpr::FieldAccess { object, field } = &callee {
                if field == "append" {
                    return IrExpr::Call {
                        callee: Box::new(IrExpr::FieldAccess {
                            object: object.clone(),
                            field: "push".to_string(),
                        }),
                        args,
                    };
                }
            }
            IrExpr::Call {
                callee: Box::new(callee),
                args,
            }
        }
        "attribute" => {
            let obj = node
                .child_by_field_name("object")
                .map(|n| lower_expr(n, source))
                .unwrap_or_else(|| IrExpr::Ident("self".to_string()));
            let attr = node
                .child_by_field_name("attribute")
                .map(|n| node_text(n, source).to_string())
                .unwrap_or_default();
            IrExpr::FieldAccess {
                object: Box::new(obj),
                field: attr,
            }
        }
        "subscript" => {
            let obj = node
                .child_by_field_name("value")
                .map(|n| lower_expr(n, source))
                .unwrap_or_else(|| IrExpr::Ident("arr".to_string()));
            let idx = node
                .child_by_field_name("subscript")
                .map(|n| lower_expr(n, source))
                .unwrap_or(IrExpr::IntLit(0));
            IrExpr::Index {
                object: Box::new(obj),
                index: Box::new(idx),
            }
        }
        "list" | "tuple" => {
            let mut items = Vec::new();
            let mut cursor = node.walk();
            for c in node.named_children(&mut cursor) {
                items.push(lower_expr(c, source));
            }
            IrExpr::ArrayLit(items)
        }
        _ => IrExpr::Raw(node_text(node, source).to_string()),
    }
}
