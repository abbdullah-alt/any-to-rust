use crate::{
    compound_assign_op, node_text, parse_number, parse_tree, unquote, warn_unsupported, ParseError,
};
use oxidize_ir::{
    Diagnostic, IrBinOp, IrExpr, IrField, IrFunction, IrModule, IrParam, IrStmt, IrStruct, IrType,
    IrUnaryOp, SourceLang,
};
use tree_sitter::Node;

pub fn parse(source: &str) -> Result<IrModule, ParseError> {
    let tree = parse_tree(source, tree_sitter_java::LANGUAGE.into())?;
    let root = tree.root_node();
    let mut module = IrModule::new(SourceLang::Java);

    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        match child.kind() {
            "package_declaration" | "line_comment" | "block_comment" => {}
            "import_declaration" => {
                module.imports.push(node_text(child, source).trim().to_string());
            }
            "class_declaration" => {
                lower_class(child, source, &mut module);
            }
            _ => {
                let mut stmts = lower_stmt(child, source, &mut module.diagnostics);
                module.top_level_stmts.append(&mut stmts);
            }
        }
    }

    Ok(module)
}

fn lower_class(node: Node<'_>, source: &str, module: &mut IrModule) {
    let class_name = node
        .child_by_field_name("name")
        .map(|n| node_text(n, source).to_string())
        .unwrap_or_else(|| "Main".to_string());

    let mut fields = Vec::new();
    let mut instance_methods = Vec::new();

    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for member in body.named_children(&mut cursor) {
            match member.kind() {
                "field_declaration" => {
                    let ty = member
                        .child_by_field_name("type")
                        .map(|t| IrType::from_hint(node_text(t, source)))
                        .unwrap_or(IrType::Int);
                    let mut fc = member.walk();
                    for decl in member.named_children(&mut fc) {
                        if decl.kind() == "variable_declarator" {
                            let fname = decl
                                .child_by_field_name("name")
                                .map(|n| node_text(n, source).to_string())
                                .unwrap_or_else(|| "field".to_string());
                            fields.push(IrField {
                                name: fname,
                                ty: ty.clone(),
                                default_value: None,
                            });
                        }
                    }
                }
                "method_declaration" => {
                    let is_static = node_text(member, source).contains("static ");
                    if let Some(f) =
                        lower_method(member, source, !is_static, &mut module.diagnostics)
                    {
                        if is_static || f.name == "main" {
                            module.functions.push(f);
                        } else {
                            instance_methods.push(f);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if !fields.is_empty() || !instance_methods.is_empty() {
        module.structs.push(IrStruct {
            name: class_name,
            fields,
            methods: instance_methods,
        });
    }
}

fn lower_method(
    node: Node<'_>,
    source: &str,
    is_method: bool,
    diags: &mut Vec<Diagnostic>,
) -> Option<IrFunction> {
    let name = node
        .child_by_field_name("name")
        .map(|n| node_text(n, source).to_string())?;

    let return_type = node
        .child_by_field_name("type")
        .map(|t| IrType::from_hint(node_text(t, source)))
        .unwrap_or(IrType::Unit);

    let mut params = Vec::new();
    if let Some(param_list) = node.child_by_field_name("parameters") {
        let mut cursor = param_list.walk();
        for p in param_list.named_children(&mut cursor) {
            if p.kind() == "formal_parameter" {
                let ty = p
                    .child_by_field_name("type")
                    .map(|t| IrType::from_hint(node_text(t, source)))
                    .unwrap_or(IrType::Int);
                let pname = p
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source).to_string())
                    .unwrap_or_else(|| "arg".to_string());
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
        out.append(&mut lower_stmt(child, source, diags));
    }
    out
}

fn lower_stmt(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Vec<IrStmt> {
    match node.kind() {
        "line_comment" | "block_comment" => Vec::new(),
        "local_variable_declaration" => {
            let ty = node
                .child_by_field_name("type")
                .map(|t| IrType::from_hint(node_text(t, source)))
                .unwrap_or(IrType::Inferred);
            let mut stmts = Vec::new();
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "variable_declarator" {
                    let name = child
                        .child_by_field_name("name")
                        .map(|n| node_text(n, source).to_string())
                        .unwrap_or_else(|| "x".to_string());
                    let value = child
                        .child_by_field_name("value")
                        .map(|v| lower_expr(v, source));
                    stmts.push(IrStmt::Let {
                        name,
                        ty: ty.clone(),
                        value,
                        mutable: true,
                    });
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
                .map(|b| lower_block(b, source, diags))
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
            let init = node
                .child_by_field_name("init")
                .map(|i| lower_stmt(i, source, diags))
                .unwrap_or_default();
            let cond = node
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
            if let Some(upd) = node.child_by_field_name("update") {
                loop_body.append(&mut lower_expr_as_stmt(upd, source));
            }
            stmts.push(IrStmt::While {
                condition: cond.unwrap_or(IrExpr::BoolLit(true)),
                body: loop_body,
            });
            stmts
        }
        "enhanced_for_statement" => {
            let var = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_string())
                .unwrap_or_else(|| "item".to_string());
            let iter = node
                .child_by_field_name("value")
                .map(|v| lower_expr(v, source))
                .unwrap_or(IrExpr::ArrayLit(Vec::new()));
            let body = node
                .child_by_field_name("body")
                .map(|b| lower_block(b, source, diags))
                .unwrap_or_default();
            vec![IrStmt::ForEach {
                var,
                iterable: iter,
                body,
            }]
        }
        "break_statement" => vec![IrStmt::Break],
        "continue_statement" => vec![IrStmt::Continue],
        _ => {
            warn_unsupported(node, "Java", diags);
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
                .named_child(0)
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
        "method_invocation" => {
            let full = node_text(expr, source);
            if full.starts_with("System.out.println") || full.starts_with("System.out.print") {
                let args = extract_args(expr, source);
                return vec![IrStmt::Print {
                    args,
                    newline: full.starts_with("System.out.println"),
                }];
            }
            vec![IrStmt::Expr(lower_expr(expr, source))]
        }
        _ => vec![IrStmt::Expr(lower_expr(expr, source))],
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
        "decimal_integer_literal"
        | "hex_integer_literal"
        | "decimal_floating_point_literal" => parse_number(node_text(node, source)),
        "true" => IrExpr::BoolLit(true),
        "false" => IrExpr::BoolLit(false),
        "null_literal" => IrExpr::NullLit,
        "string_literal" => IrExpr::StringLit(unquote(node_text(node, source))),
        "character_literal" => {
            let s = unquote(node_text(node, source));
            IrExpr::CharLit(s.chars().next().unwrap_or('\0'))
        }
        "identifier" => IrExpr::Ident(node_text(node, source).to_string()),
        "this" => IrExpr::Ident("self".to_string()),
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
        "method_invocation" => {
            let mname = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_string())
                .unwrap_or_else(|| "call".to_string());
            let callee = if let Some(obj) = node.child_by_field_name("object") {
                IrExpr::FieldAccess {
                    object: Box::new(lower_expr(obj, source)),
                    field: mname,
                }
            } else {
                IrExpr::Ident(mname)
            };
            let args = extract_args(node, source);
            IrExpr::Call {
                callee: Box::new(callee),
                args,
            }
        }
        "field_access" => {
            let obj = node
                .child_by_field_name("object")
                .map(|n| lower_expr(n, source))
                .unwrap_or_else(|| IrExpr::Ident("self".to_string()));
            let field = node
                .child_by_field_name("field")
                .map(|n| node_text(n, source).to_string())
                .unwrap_or_default();
            IrExpr::FieldAccess {
                object: Box::new(obj),
                field,
            }
        }
        "array_access" => {
            let obj = node
                .child_by_field_name("array")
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
        "array_initializer" => {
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
