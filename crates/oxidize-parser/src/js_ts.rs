use crate::{
    compound_assign_op, node_text, parse_number, parse_tree, unquote, warn_unsupported, ParseError,
};
use oxidize_ir::{
    Diagnostic, IrBinOp, IrExpr, IrField, IrFunction, IrModule, IrParam, IrStmt, IrStruct, IrType,
    IrUnaryOp, SourceLang,
};
use tree_sitter::Node;

pub fn parse_js(source: &str) -> Result<IrModule, ParseError> {
    let tree = parse_tree(source, tree_sitter_javascript::LANGUAGE.into())?;
    Ok(lower_root(tree.root_node(), source, SourceLang::JavaScript))
}

pub fn parse_ts(source: &str) -> Result<IrModule, ParseError> {
    let tree = parse_tree(source, tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())?;
    Ok(lower_root(tree.root_node(), source, SourceLang::TypeScript))
}

fn lower_root(root: Node<'_>, source: &str, lang: SourceLang) -> IrModule {
    let mut module = IrModule::new(lang);
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        match child.kind() {
            "import_statement" => {
                module.imports.push(node_text(child, source).trim().to_string());
            }
            "export_statement" => {
                if let Some(decl) = child.child_by_field_name("declaration") {
                    lower_top_decl(decl, source, &mut module);
                }
            }
            _ => lower_top_decl(child, source, &mut module),
        }
    }
    module
}

fn lower_top_decl(node: Node<'_>, source: &str, module: &mut IrModule) {
    match node.kind() {
        "function_declaration" => {
            if let Some(f) = lower_function(node, source, false, &mut module.diagnostics) {
                module.functions.push(f);
            }
        }
        "class_declaration" => {
            if let Some(st) = lower_class(node, source, &mut module.diagnostics) {
                module.structs.push(st);
            }
        }
        "comment" => {}
        _ => {
            let mut stmts = lower_stmt(node, source, &mut module.diagnostics);
            module.top_level_stmts.append(&mut stmts);
        }
    }
}

fn lower_class(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Option<IrStruct> {
    let name = node
        .child_by_field_name("name")
        .map(|n| node_text(n, source).to_string())?;
    let mut fields = Vec::new();
    let mut methods = Vec::new();

    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for member in body.named_children(&mut cursor) {
            match member.kind() {
                "public_field_definition" | "field_definition" => {
                    let fname = member
                        .child_by_field_name("name")
                        .or_else(|| member.child_by_field_name("property"))
                        .map(|n| node_text(n, source).to_string())
                        .unwrap_or_else(|| "field".to_string());
                    let ty = extract_ts_type(member, source);
                    fields.push(IrField {
                        name: fname,
                        ty,
                        default_value: None,
                    });
                }
                "method_definition" => {
                    let mname = member
                        .child_by_field_name("name")
                        .map(|n| node_text(n, source))
                        .unwrap_or("");
                    if mname == "constructor" {
                        if let Some(mbody) = member.child_by_field_name("body") {
                            let mut mc = mbody.walk();
                            for stmt in mbody.named_children(&mut mc) {
                                if stmt.kind() == "expression_statement" {
                                    if let Some(assign) = stmt.named_child(0) {
                                        if assign.kind() == "assignment_expression" {
                                            if let Some(lhs) = assign.child_by_field_name("left") {
                                                let txt = node_text(lhs, source);
                                                if let Some(fname) = txt.strip_prefix("this.") {
                                                    if !fields.iter().any(|f| f.name == fname) {
                                                        fields.push(IrField {
                                                            name: fname.to_string(),
                                                            ty: IrType::Int,
                                                            default_value: None,
                                                        });
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    } else if let Some(m) = lower_function(member, source, true, diags) {
                        methods.push(m);
                    }
                }
                _ => {}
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
                "identifier" => params.push(IrParam {
                    name: node_text(p, source).to_string(),
                    ty: IrType::Inferred,
                }),
                "required_parameter" | "optional_parameter" => {
                    let pname = p
                        .child_by_field_name("pattern")
                        .or_else(|| p.named_child(0))
                        .map(|n| node_text(n, source).to_string())
                        .unwrap_or_else(|| "arg".to_string());
                    let ty = extract_ts_type(p, source);
                    params.push(IrParam { name: pname, ty });
                }
                "assignment_pattern" => {
                    let pname = p
                        .child_by_field_name("left")
                        .map(|n| node_text(n, source).to_string())
                        .unwrap_or_else(|| "arg".to_string());
                    params.push(IrParam {
                        name: pname,
                        ty: IrType::Inferred,
                    });
                }
                _ => {}
            }
        }
    }

    let return_type = node
        .child_by_field_name("return_type")
        .map(|rt| {
            let txt = node_text(rt, source).trim().trim_start_matches(':').trim();
            IrType::from_hint(txt)
        })
        .unwrap_or(IrType::Inferred);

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

fn extract_ts_type(node: Node<'_>, source: &str) -> IrType {
    node.child_by_field_name("type")
        .map(|t| {
            let txt = node_text(t, source).trim().trim_start_matches(':').trim();
            IrType::from_hint(txt)
        })
        .unwrap_or(IrType::Inferred)
}

fn lower_block(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Vec<IrStmt> {
    if node.kind() != "statement_block" {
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
        "comment" | "empty_statement" => Vec::new(),
        "lexical_declaration" | "variable_declaration" => {
            let is_const = node_text(node, source).trim_start().starts_with("const ");
            let mut stmts = Vec::new();
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "variable_declarator" {
                    let name = child
                        .child_by_field_name("name")
                        .map(|n| node_text(n, source).to_string())
                        .unwrap_or_else(|| "_".to_string());
                    let ty = extract_ts_type(child, source);
                    let value = child
                        .child_by_field_name("value")
                        .map(|v| lower_expr(v, source));
                    stmts.push(IrStmt::Let {
                        name,
                        ty,
                        value,
                        mutable: !is_const,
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
        "for_statement" => lower_c_style_for(node, source, diags),
        "for_in_statement" => {
            let var = node
                .child_by_field_name("left")
                .map(|n| {
                    node_text(n, source)
                        .split_whitespace()
                        .last()
                        .unwrap_or("item")
                        .to_string()
                })
                .unwrap_or_else(|| "item".to_string());
            let iter = node
                .child_by_field_name("right")
                .map(|r| lower_expr(r, source))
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
            warn_unsupported(node, "JS/TS", diags);
            vec![IrStmt::Comment(format!(
                "TODO(oxidize): {}",
                node_text(node, source).trim()
            ))]
        }
    }
}

fn lower_c_style_for(node: Node<'_>, source: &str, diags: &mut Vec<Diagnostic>) -> Vec<IrStmt> {
    let body = node
        .child_by_field_name("body")
        .map(|b| lower_block(b, source, diags))
        .unwrap_or_default();

    // Detect simple `for (let i = start; i < end; i++)` -> `for i in start..end`
    if let (Some(init), Some(cond)) = (
        node.child_by_field_name("initializer"),
        node.child_by_field_name("condition"),
    ) {
        let init_stmts = lower_stmt(init, source, diags);
        let cond_expr = if cond.kind() == "expression_statement" {
            cond.named_child(0).map(|c| lower_expr(c, source))
        } else {
            Some(lower_expr(cond, source))
        };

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

        // General fallback: init; while cond { body; increment; }
        let mut stmts = init_stmts;
        let mut loop_body = body;
        if let Some(inc) = node.child_by_field_name("increment") {
            loop_body.append(&mut lower_expr_as_stmt(inc, source));
        }
        stmts.push(IrStmt::While {
            condition: cond_expr.unwrap_or(IrExpr::BoolLit(true)),
            body: loop_body,
        });
        return stmts;
    }

    vec![IrStmt::While {
        condition: IrExpr::BoolLit(true),
        body,
    }]
}

fn lower_expr_as_stmt(expr: Node<'_>, source: &str) -> Vec<IrStmt> {
    match expr.kind() {
        "assignment_expression" => {
            if let (Some(l), Some(r)) = (
                expr.child_by_field_name("left"),
                expr.child_by_field_name("right"),
            ) {
                return vec![IrStmt::Assign {
                    target: lower_expr(l, source),
                    op: None,
                    value: lower_expr(r, source),
                }];
            }
            Vec::new()
        }
        "augmented_assignment_expression" => {
            if let (Some(l), Some(op), Some(r)) = (
                expr.child_by_field_name("left"),
                expr.child_by_field_name("operator"),
                expr.child_by_field_name("right"),
            ) {
                return vec![IrStmt::Assign {
                    target: lower_expr(l, source),
                    op: compound_assign_op(node_text(op, source)),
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
                let ftxt = node_text(func, source);
                if ftxt == "console.log" || ftxt == "console.info" {
                    let args = extract_args(expr, source);
                    return vec![IrStmt::Print {
                        args,
                        newline: true,
                    }];
                }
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
        "number" => parse_number(node_text(node, source)),
        "true" => IrExpr::BoolLit(true),
        "false" => IrExpr::BoolLit(false),
        "null" | "undefined" => IrExpr::NullLit,
        "string" | "template_string" => IrExpr::StringLit(unquote(node_text(node, source))),
        "identifier" | "property_identifier" => IrExpr::Ident(node_text(node, source).to_string()),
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
        "member_expression" => {
            let obj = node
                .child_by_field_name("object")
                .map(|n| lower_expr(n, source))
                .unwrap_or_else(|| IrExpr::Ident("self".to_string()));
            let prop = node
                .child_by_field_name("property")
                .map(|n| node_text(n, source).to_string())
                .unwrap_or_default();
            IrExpr::FieldAccess {
                object: Box::new(obj),
                field: prop,
            }
        }
        "subscript_expression" => {
            let obj = node
                .child_by_field_name("object")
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
        "array" => {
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
