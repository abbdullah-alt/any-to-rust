use crate::{
    compound_assign_op, node_text, parse_number, parse_tree, unquote, warn_unsupported, ParseError,
};
use oxidize_ir::{
    Diagnostic, IrBinOp, IrExpr, IrField, IrFunction, IrModule, IrParam, IrStmt, IrStruct, IrType,
    IrUnaryOp, SourceLang,
};
use tree_sitter::Node;

pub fn parse(source: &str) -> Result<IrModule, ParseError> {
    let tree = parse_tree(source, tree_sitter_c::LANGUAGE.into())?;
    let root = tree.root_node();
    let mut module = IrModule::new(SourceLang::C);

    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        match child.kind() {
            "preproc_include" => {
                module.imports.push(node_text(child, source).trim().to_string());
            }
            "function_definition" => {
                if let Some(f) = lower_function(child, source, &mut module.diagnostics) {
                    module.functions.push(f);
                }
            }
            "struct_specifier" => {
                if let Some(st) = lower_struct(child, source) {
                    module.structs.push(st);
                }
            }
            "declaration" => {
                if let Some(st_node) = find_child_kind(child, "struct_specifier") {
                    if let Some(st) = lower_struct(st_node, source) {
                        module.structs.push(st);
                        continue;
                    }
                }
                let mut stmts = lower_stmt(child, source, &mut module.diagnostics);
                module.top_level_stmts.append(&mut stmts);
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

fn find_child_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    let found = node.named_children(&mut cursor).find(|c| c.kind() == kind);
    found
}

fn lower_struct(node: Node<'_>, source: &str) -> Option<IrStruct> {
    let name = node
        .child_by_field_name("name")
        .map(|n| node_text(n, source).to_string())?;
    let mut fields = Vec::new();
    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for f in body.named_children(&mut cursor) {
            if f.kind() == "field_declaration" {
                let ty = f
                    .child_by_field_name("type")
                    .map(|t| IrType::from_hint(node_text(t, source)))
                    .unwrap_or(IrType::Int);
                let fname = f
                    .child_by_field_name("declarator")
                    .map(|d| extract_ident(d, source))
                    .unwrap_or_else(|| "field".to_string());
                fields.push(IrField {
                    name: fname,
                    ty,
                    default_value: None,
                });
            }
        }
    }
    Some(IrStruct {
        name,
        fields,
        methods: Vec::new(),
    })
}

fn extract_ident(node: Node<'_>, source: &str) -> String {
    match node.kind() {
        "identifier" | "field_identifier" => node_text(node, source).to_string(),
        "pointer_declarator" | "array_declarator" | "function_declarator" => node
            .child_by_field_name("declarator")
            .map(|d| extract_ident(d, source))
            .unwrap_or_else(|| node_text(node, source).to_string()),
        _ => node_text(node, source).trim().to_string(),
    }
}

fn lower_function(
    node: Node<'_>,
    source: &str,
    diags: &mut Vec<Diagnostic>,
) -> Option<IrFunction> {
    let return_type = node
        .child_by_field_name("type")
        .map(|t| IrType::from_hint(node_text(t, source)))
        .unwrap_or(IrType::Int);

    let declarator = node.child_by_field_name("declarator")?;
    let name = extract_ident(declarator, source);

    let mut params = Vec::new();
    if let Some(param_list) = declarator.child_by_field_name("parameters") {
        let mut cursor = param_list.walk();
        for p in param_list.named_children(&mut cursor) {
            if p.kind() == "parameter_declaration" {
                let ty_txt = p
                    .child_by_field_name("type")
                    .map(|t| node_text(t, source))
                    .unwrap_or("int");
                let pname = p
                    .child_by_field_name("declarator")
                    .map(|d| extract_ident(d, source))
                    .unwrap_or_default();
                if pname.is_empty() && ty_txt == "void" {
                    continue;
                }
                let ty = if p
                    .child_by_field_name("declarator")
                    .map(|d| d.kind() == "pointer_declarator")
                    .unwrap_or(false)
                    && ty_txt.contains("char")
                {
                    IrType::String
                } else {
                    IrType::from_hint(ty_txt)
                };
                params.push(IrParam { name: pname, ty });
            }
        }
    }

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
        is_method: false,
        takes_mut_self: false,
    })
}

fn lower_block(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Vec<IrStmt> {
    if node.kind() != "compound_statement" {
        return lower_stmt(node, source, diags);
    }
    let mut out = Vec::new();
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        out.append(&mut lower_stmt(child, source, diags));
    }
    out
}

fn lower_stmt(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Vec<IrStmt> {
    match node.kind() {
        "comment" => Vec::new(),
        "declaration" => {
            let base_ty = node
                .child_by_field_name("type")
                .map(|t| IrType::from_hint(node_text(t, source)))
                .unwrap_or(IrType::Int);
            let mut stmts = Vec::new();
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                match child.kind() {
                    "init_declarator" => {
                        let name = child
                            .child_by_field_name("declarator")
                            .map(|d| extract_ident(d, source))
                            .unwrap_or_else(|| "x".to_string());
                        let value = child
                            .child_by_field_name("value")
                            .map(|v| lower_expr(v, source));
                        let is_array = child
                            .child_by_field_name("declarator")
                            .map(|d| d.kind() == "array_declarator")
                            .unwrap_or(false);
                        let ty = if is_array {
                            IrType::Vec(Box::new(base_ty.clone()))
                        } else {
                            base_ty.clone()
                        };
                        stmts.push(IrStmt::Let {
                            name,
                            ty,
                            value,
                            mutable: true,
                        });
                    }
                    "identifier" => {
                        stmts.push(IrStmt::Let {
                            name: node_text(child, source).to_string(),
                            ty: base_ty.clone(),
                            value: None,
                            mutable: true,
                        });
                    }
                    _ => {}
                }
            }
            stmts
        }
        "expression_statement" => {
            if let Some(expr) = node.named_child(0) {
                return lower_expr_as_stmt(expr, source);
            }
            Vec::new()
        }
        "return_statement" => {
            let expr = node.named_child(0).map(|n| lower_expr(n, source));
            vec![IrStmt::Return(expr)]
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
                .map(|alt| {
                    if alt.kind() == "else_clause" {
                        alt.named_child(0)
                            .map(|inner| lower_block(inner, source, diags))
                            .unwrap_or_default()
                    } else {
                        lower_block(alt, source, diags)
                    }
                })
                .unwrap_or_default();
            vec![IrStmt::If {
                condition: cond,
                then_body,
                else_body,
            }]
        }
        "while_statement" => {
            let cond = node
                .child_by_field_name("condition")
                .map(|c| lower_expr(c, source))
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
            let body = node
                .child_by_field_name("body")
                .map(|b| lower_block(b, source, diags))
                .unwrap_or_default();
            let init_stmts = node
                .child_by_field_name("initializer")
                .map(|i| lower_stmt(i, source, diags))
                .unwrap_or_default();
            let cond_expr = node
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
            ) = (init_stmts.first(), cond_expr.as_ref())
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

            let mut out = init_stmts;
            let mut loop_body = body;
            if let Some(upd) = node.child_by_field_name("update") {
                loop_body.append(&mut lower_expr_as_stmt(upd, source));
            }
            out.push(IrStmt::While {
                condition: cond_expr.unwrap_or(IrExpr::BoolLit(true)),
                body: loop_body,
            });
            out
        }
        "break_statement" => vec![IrStmt::Break],
        "continue_statement" => vec![IrStmt::Continue],
        _ => {
            warn_unsupported(node, "C", diags);
            vec![IrStmt::Comment(format!(
                "TODO(oxidize): {}",
                node_text(node, source).trim()
            ))]
        }
    }
}

fn lower_expr_as_stmt(expr: Node<'_>, source: &str) -> Vec<IrStmt> {
    match expr.kind() {
        "assignment_expression" => {
            if let (Some(l), Some(op), Some(r)) = (
                expr.child_by_field_name("left"),
                expr.child_by_field_name("operator"),
                expr.child_by_field_name("right"),
            ) {
                let op_txt = node_text(op, source);
                let bin = if op_txt == "=" {
                    None
                } else {
                    compound_assign_op(op_txt)
                };
                return vec![IrStmt::Assign {
                    target: lower_expr(l, source),
                    op: bin,
                    value: lower_expr(r, source),
                }];
            }
            Vec::new()
        }
        "update_expression" => {
            let txt = node_text(expr, source);
            let target = expr
                .child_by_field_name("argument")
                .map(|a| lower_expr(a, source))
                .unwrap_or_else(|| IrExpr::Ident("i".to_string()));
            let op = if txt.contains("--") {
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
        "call_expression" => {
            if let Some(func) = expr.child_by_field_name("function") {
                if node_text(func, source) == "printf" {
                    let args = extract_args(expr, source);
                    return vec![lower_printf(args)];
                }
            }
            vec![IrStmt::Expr(lower_expr(expr, source))]
        }
        _ => vec![IrStmt::Expr(lower_expr(expr, source))],
    }
}

fn lower_printf(args: Vec<IrExpr>) -> IrStmt {
    if args.is_empty() {
        return IrStmt::Print {
            args: Vec::new(),
            newline: true,
        };
    }
    if let IrExpr::StringLit(fmt) = &args[0] {
        let newline = fmt.ends_with("\\n") || fmt.ends_with('\n');
        let cleaned = fmt
            .trim_end_matches("\\n")
            .trim_end_matches('\n')
            .to_string();
        if args.len() == 1 {
            return IrStmt::Print {
                args: vec![IrExpr::StringLit(cleaned)],
                newline,
            };
        }
        // Pass remaining args cleanly
        let rest: Vec<IrExpr> = args.into_iter().skip(1).collect();
        return IrStmt::Print {
            args: rest,
            newline,
        };
    }
    IrStmt::Print {
        args,
        newline: true,
    }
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
        "number_literal" => parse_number(node_text(node, source)),
        "true" => IrExpr::BoolLit(true),
        "false" => IrExpr::BoolLit(false),
        "null" => IrExpr::NullLit,
        "string_literal" => IrExpr::StringLit(unquote(node_text(node, source))),
        "char_literal" => {
            let s = unquote(node_text(node, source));
            IrExpr::CharLit(s.chars().next().unwrap_or('\0'))
        }
        "identifier" => IrExpr::Ident(node_text(node, source).to_string()),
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
                .child_by_field_name("argument")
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
        "field_expression" => {
            let obj = node
                .child_by_field_name("argument")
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
        "subscript_expression" => {
            let obj = node
                .child_by_field_name("argument")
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
        "initializer_list" => {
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
