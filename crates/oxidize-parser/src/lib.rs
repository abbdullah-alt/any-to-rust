pub mod c_lang;
pub mod go_lang;
pub mod java_lang;
pub mod js_ts;
pub mod python;

use oxidize_ir::{Diagnostic, IrBinOp, IrExpr, IrModule, SourceLang};
use thiserror::Error;
use tree_sitter::{Node, Parser};

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("Language '{0}' is not supported by the deterministic AST parser; use LLM or Hybrid mode.")]
    UnsupportedLanguage(String),
    #[error("Failed to initialize Tree-sitter grammar: {0}")]
    GrammarInit(String),
    #[error("Tree-sitter failed to produce a syntax tree")]
    ParseFailed,
}

/// Parses source code in a supported deterministic language into an `IrModule`.
pub fn parse_to_ir(source: &str, lang: &SourceLang) -> Result<IrModule, ParseError> {
    match lang {
        SourceLang::Python => python::parse(source),
        SourceLang::JavaScript => js_ts::parse_js(source),
        SourceLang::TypeScript => js_ts::parse_ts(source),
        SourceLang::C => c_lang::parse(source),
        SourceLang::Go => go_lang::parse(source),
        SourceLang::Java => java_lang::parse(source),
        SourceLang::Other(name) => Err(ParseError::UnsupportedLanguage(name.clone())),
    }
}

pub(crate) fn parse_tree(
    source: &str,
    language: tree_sitter::Language,
) -> Result<tree_sitter::Tree, ParseError> {
    let mut parser = Parser::new();
    parser
        .set_language(&language)
        .map_err(|e| ParseError::GrammarInit(e.to_string()))?;
    parser.parse(source, None).ok_or(ParseError::ParseFailed)
}

pub(crate) fn node_text<'a>(node: Node<'a>, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

pub(crate) fn unquote(raw: &str) -> String {
    let s = raw.trim();
    for quote in ["\"\"\"", "'''", "\"", "'", "`"] {
        if s.len() >= quote.len() * 2 && s.starts_with(quote) && s.ends_with(quote) {
            return s[quote.len()..s.len() - quote.len()].to_string();
        }
    }
    s.to_string()
}

pub(crate) fn parse_number(raw: &str) -> IrExpr {
    let cleaned = raw.trim().replace('_', "");
    let cleaned = cleaned.trim_end_matches(|c| matches!(c, 'L' | 'l' | 'U' | 'u' | 'F' | 'f' | 'D' | 'd'));
    if let Ok(i) = cleaned.parse::<i64>() {
        IrExpr::IntLit(i)
    } else if let Some(hex) = cleaned.strip_prefix("0x").or_else(|| cleaned.strip_prefix("0X")) {
        if let Ok(i) = i64::from_str_radix(hex, 16) {
            IrExpr::IntLit(i)
        } else {
            IrExpr::Raw(raw.to_string())
        }
    } else if let Ok(f) = cleaned.parse::<f64>() {
        IrExpr::FloatLit(f)
    } else {
        IrExpr::Raw(raw.to_string())
    }
}

pub(crate) fn compound_assign_op(op_text: &str) -> Option<IrBinOp> {
    match op_text.trim() {
        "+=" => Some(IrBinOp::Add),
        "-=" => Some(IrBinOp::Sub),
        "*=" => Some(IrBinOp::Mul),
        "/=" | "//=" => Some(IrBinOp::Div),
        "%=" => Some(IrBinOp::Rem),
        "&=" => Some(IrBinOp::BitAnd),
        "|=" => Some(IrBinOp::BitOr),
        "^=" => Some(IrBinOp::BitXor),
        "<<=" => Some(IrBinOp::Shl),
        ">>=" => Some(IrBinOp::Shr),
        _ => None,
    }
}

pub(crate) fn warn_unsupported(node: Node<'_>, lang: &str, diags: &mut Vec<Diagnostic>) {
    let pos = node.start_position();
    diags.push(Diagnostic::warning(
        format!("Unsupported {} syntax node '{}'; emitted TODO comment.", lang, node.kind()),
        Some(pos.row + 1),
        Some(pos.column + 1),
    ));
}
