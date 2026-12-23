use anyhow::{anyhow, Result};
use oxidize_check::{check_rust, CheckResult};
use oxidize_codegen::generate_rust;
use oxidize_ir::{Diagnostic, IrModule, SourceLang};
use oxidize_llm::{refine_rust, translate_to_rust, LlmConfig};
use oxidize_parser::parse_to_ir;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranspileMode {
    Deterministic,
    Hybrid,
    Llm,
}

impl TranspileMode {
    pub fn from_name(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "hybrid" => Self::Hybrid,
            "llm" | "ai" => Self::Llm,
            _ => Self::Deterministic,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TranspileOptions {
    pub source: String,
    pub language: SourceLang,
    pub mode: TranspileMode,
    pub llm: Option<LlmConfig>,
    pub auto_check: bool,
    pub max_repair_rounds: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranspileOutput {
    pub rust_code: String,
    pub language: String,
    pub engine_used: String,
    pub ir: Option<IrModule>,
    pub diagnostics: Vec<Diagnostic>,
    pub check: Option<CheckResult>,
    pub elapsed_ms: u128,
}

pub async fn run_transpile(opts: TranspileOptions) -> Result<TranspileOutput> {
    let start = Instant::now();
    let mut diagnostics = Vec::new();
    let mut ir_out = None;

    let use_llm_direct = opts.mode == TranspileMode::Llm || !opts.language.is_deterministic();

    let (mut rust_code, mut engine_used) = if use_llm_direct {
        let cfg = opts.llm.as_ref().ok_or_else(|| {
            anyhow!(
                "Language '{}' or mode '{:?}' requires an LLM provider (ollama, gemini, openai, or anthropic).",
                opts.language.display_name(),
                opts.mode
            )
        })?;
        let code = translate_to_rust(&opts.source, &opts.language.display_name(), cfg).await?;
        (
            code,
            format!("llm:{:?}/{}", cfg.provider, cfg.resolved_model()),
        )
    } else {
        let module = parse_to_ir(&opts.source, &opts.language)?;
        diagnostics.extend(module.diagnostics.clone());
        let rust = generate_rust(&module);
        ir_out = Some(module);
        (rust, "deterministic:tree-sitter-ir".to_string())
    };

    let mut check_res = if opts.auto_check || opts.mode == TranspileMode::Hybrid {
        Some(check_rust(&rust_code))
    } else {
        None
    };

    if opts.mode == TranspileMode::Hybrid {
        if let Some(cfg) = &opts.llm {
            let rounds = opts.max_repair_rounds.max(1);
            for round in 1..=rounds {
                let err_text = check_res
                    .as_ref()
                    .filter(|c| !c.success)
                    .map(|c| {
                        c.diagnostics
                            .iter()
                            .filter_map(|d| d.rendered.clone().or_else(|| Some(d.message.clone())))
                            .collect::<Vec<_>>()
                            .join("\n")
                    });

                let refined = refine_rust(
                    &opts.source,
                    &opts.language.display_name(),
                    &rust_code,
                    err_text.as_deref(),
                    cfg,
                )
                .await?;
                rust_code = refined;
                engine_used = format!(
                    "hybrid:ast+{:?}/{} (round {})",
                    cfg.provider,
                    cfg.resolved_model(),
                    round
                );

                let next_check = check_rust(&rust_code);
                let passed = next_check.success;
                check_res = Some(next_check);
                if passed {
                    break;
                }
            }
        } else {
            diagnostics.push(Diagnostic::info(
                "Hybrid mode selected without an LLM provider; kept deterministic AST output.",
            ));
        }
    }

    Ok(TranspileOutput {
        rust_code,
        language: opts.language.display_name(),
        engine_used,
        ir: ir_out,
        diagnostics,
        check: check_res,
        elapsed_ms: start.elapsed().as_millis(),
    })
}
