use serde::{Deserialize, Serialize};
use std::fmt;

/// Supported source programming languages.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceLang {
    Python,
    JavaScript,
    TypeScript,
    C,
    Go,
    Java,
    /// Any other language (handled by LLM backend).
    Other(String),
}

impl SourceLang {
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "py" | "python" | "python3" => Self::Python,
            "js" | "jsx" | "javascript" | "mjs" | "cjs" => Self::JavaScript,
            "ts" | "tsx" | "typescript" => Self::TypeScript,
            "c" | "h" => Self::C,
            "go" | "golang" => Self::Go,
            "java" => Self::Java,
            other => Self::Other(other.to_string()),
        }
    }

    pub fn from_extension(ext: &str) -> Self {
        Self::from_name(ext.trim_start_matches('.'))
    }

    pub fn is_deterministic(&self) -> bool {
        !matches!(self, Self::Other(_))
    }

    pub fn display_name(&self) -> String {
        match self {
            Self::Python => "Python".to_string(),
            Self::JavaScript => "JavaScript".to_string(),
            Self::TypeScript => "TypeScript".to_string(),
            Self::C => "C".to_string(),
            Self::Go => "Go".to_string(),
            Self::Java => "Java".to_string(),
            Self::Other(name) => {
                if name.is_empty() {
                    "Auto".to_string()
                } else {
                    name.clone()
                }
            }
        }
    }
}

impl fmt::Display for SourceLang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.display_name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticLevel {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub level: DiagnosticLevel,
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

impl Diagnostic {
    pub fn warning(message: impl Into<String>, line: Option<usize>, column: Option<usize>) -> Self {
        Self {
            level: DiagnosticLevel::Warning,
            message: message.into(),
            line,
            column,
        }
    }

    pub fn info(message: impl Into<String>) -> Self {
        Self {
            level: DiagnosticLevel::Info,
            message: message.into(),
            line: None,
            column: None,
        }
    }

    pub fn error(message: impl Into<String>, line: Option<usize>, column: Option<usize>) -> Self {
        Self {
            level: DiagnosticLevel::Error,
            message: message.into(),
            line,
            column,
        }
    }
}

/// Top-level IR module produced by a language frontend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrModule {
    pub source_lang: SourceLang,
    pub imports: Vec<String>,
    pub structs: Vec<IrStruct>,
    pub functions: Vec<IrFunction>,
    pub top_level_stmts: Vec<IrStmt>,
    pub diagnostics: Vec<Diagnostic>,
}

impl IrModule {
    pub fn new(source_lang: SourceLang) -> Self {
        Self {
            source_lang,
            imports: Vec::new(),
            structs: Vec::new(),
            functions: Vec::new(),
            top_level_stmts: Vec::new(),
            diagnostics: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrStruct {
    pub name: String,
    pub fields: Vec<IrField>,
    pub methods: Vec<IrFunction>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrField {
    pub name: String,
    pub ty: IrType,
    pub default_value: Option<IrExpr>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrFunction {
    pub name: String,
    pub params: Vec<IrParam>,
    pub return_type: IrType,
    pub body: Vec<IrStmt>,
    pub is_public: bool,
    pub is_method: bool,
    pub takes_mut_self: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrParam {
    pub name: String,
    pub ty: IrType,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum IrType {
    Unit,
    Int,
    Float,
    Bool,
    Char,
    String,
    Vec(Box<IrType>),
    Custom(String),
    Inferred,
}

impl IrType {
    pub fn from_hint(raw: &str) -> Self {
        let cleaned = raw.trim();
        if cleaned.is_empty() {
            return Self::Inferred;
        }
        match cleaned {
            "void" | "None" | "()" | "undefined" => Self::Unit,
            "int" | "i32" | "i64" | "long" | "short" | "size_t" | "usize" | "isize"
            | "int32" | "int64" | "uint" | "uint32" | "uint64" | "byte" | "Integer" | "Long" => {
                Self::Int
            }
            "float" | "double" | "f32" | "f64" | "float32" | "float64" | "number" | "Double"
            | "Float" => Self::Float,
            "bool" | "boolean" | "Boolean" => Self::Bool,
            "char" | "rune" | "Character" => Self::Char,
            "str" | "string" | "String" | "char*" | "const char*" | "&str" => Self::String,
            other => {
                if let Some(inner) = other
                    .strip_prefix("list[")
                    .and_then(|s| s.strip_suffix(']'))
                    .or_else(|| other.strip_prefix("List<").and_then(|s| s.strip_suffix('>')))
                    .or_else(|| other.strip_prefix("Array<").and_then(|s| s.strip_suffix('>')))
                    .or_else(|| other.strip_prefix("[]"))
                    .or_else(|| other.strip_suffix("[]"))
                {
                    Self::Vec(Box::new(Self::from_hint(inner)))
                } else {
                    Self::Custom(other.to_string())
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum IrStmt {
    Let {
        name: String,
        ty: IrType,
        value: Option<IrExpr>,
        mutable: bool,
    },
    Assign {
        target: IrExpr,
        op: Option<IrBinOp>,
        value: IrExpr,
    },
    Return(Option<IrExpr>),
    Expr(IrExpr),
    Print {
        args: Vec<IrExpr>,
        newline: bool,
    },
    If {
        condition: IrExpr,
        then_body: Vec<IrStmt>,
        else_body: Vec<IrStmt>,
    },
    While {
        condition: IrExpr,
        body: Vec<IrStmt>,
    },
    ForRange {
        var: String,
        start: IrExpr,
        end: IrExpr,
        inclusive: bool,
        body: Vec<IrStmt>,
    },
    ForEach {
        var: String,
        iterable: IrExpr,
        body: Vec<IrStmt>,
    },
    Break,
    Continue,
    Comment(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum IrExpr {
    IntLit(i64),
    FloatLit(f64),
    BoolLit(bool),
    CharLit(char),
    StringLit(String),
    NullLit,
    Ident(String),
    Binary {
        left: Box<IrExpr>,
        op: IrBinOp,
        right: Box<IrExpr>,
    },
    Unary {
        op: IrUnaryOp,
        operand: Box<IrExpr>,
    },
    Call {
        callee: Box<IrExpr>,
        args: Vec<IrExpr>,
    },
    FieldAccess {
        object: Box<IrExpr>,
        field: String,
    },
    Index {
        object: Box<IrExpr>,
        index: Box<IrExpr>,
    },
    ArrayLit(Vec<IrExpr>),
    StructInit {
        name: String,
        fields: Vec<(String, IrExpr)>,
    },
    Raw(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IrBinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

impl IrBinOp {
    pub fn as_rust_str(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Rem => "%",
            Self::Eq => "==",
            Self::Neq => "!=",
            Self::Lt => "<",
            Self::Lte => "<=",
            Self::Gt => ">",
            Self::Gte => ">=",
            Self::And => "&&",
            Self::Or => "||",
            Self::BitAnd => "&",
            Self::BitOr => "|",
            Self::BitXor => "^",
            Self::Shl => "<<",
            Self::Shr => ">>",
        }
    }

    pub fn from_symbol(sym: &str) -> Option<Self> {
        match sym.trim() {
            "+" => Some(Self::Add),
            "-" => Some(Self::Sub),
            "*" => Some(Self::Mul),
            "/" | "//" => Some(Self::Div),
            "%" => Some(Self::Rem),
            "==" | "===" => Some(Self::Eq),
            "!=" | "!==" => Some(Self::Neq),
            "<" => Some(Self::Lt),
            "<=" => Some(Self::Lte),
            ">" => Some(Self::Gt),
            ">=" => Some(Self::Gte),
            "&&" | "and" => Some(Self::And),
            "||" | "or" => Some(Self::Or),
            "&" => Some(Self::BitAnd),
            "|" => Some(Self::BitOr),
            "^" => Some(Self::BitXor),
            "<<" => Some(Self::Shl),
            ">>" => Some(Self::Shr),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IrUnaryOp {
    Neg,
    Not,
}

impl IrUnaryOp {
    pub fn as_rust_str(self) -> &'static str {
        match self {
            Self::Neg => "-",
            Self::Not => "!",
        }
    }
}
