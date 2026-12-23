mod pipeline;
mod project;
mod server;

use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};
use oxidize_check::check_rust;
use oxidize_ir::SourceLang;
use oxidize_llm::{LlmConfig, LlmProvider};
use pipeline::{run_transpile, TranspileMode, TranspileOptions};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "oxidize",
    version,
    about = "Polyglot-to-Rust transpiler (deterministic Tree-sitter AST + multi-provider LLM + live rustc check)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Transpile a source file into Rust
    Transpile {
        /// Input source file path
        input: PathBuf,
        /// Override source language (python, js, ts, c, go, java, ruby, ...)
        #[arg(short, long)]
        lang: Option<String>,
        /// Output .rs file path (prints to stdout if omitted)
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Engine mode: deterministic, hybrid, or llm
        #[arg(short, long, default_value = "deterministic")]
        mode: String,
        /// LLM provider: ollama, gemini, openai, anthropic
        #[arg(short, long)]
        provider: Option<String>,
        /// Override LLM model name
        #[arg(long)]
        model: Option<String>,
        /// Override base URL (e.g. Ollama endpoint)
        #[arg(long)]
        base_url: Option<String>,
        /// Run `rustc` to verify generated Rust code
        #[arg(long)]
        check: bool,
        /// Print parsed IR as JSON to stderr
        #[arg(long)]
        emit_ir: bool,
    },
    /// Convert an entire multi-file directory/project into a Cargo Rust project
    Project {
        /// Input project directory
        input_dir: PathBuf,
        /// Output directory for the generated Cargo project
        #[arg(short, long)]
        out: PathBuf,
        /// Engine mode: deterministic, hybrid, or llm
        #[arg(short, long, default_value = "deterministic")]
        mode: String,
        /// LLM provider: ollama, gemini, openai, anthropic
        #[arg(short, long)]
        provider: Option<String>,
        /// Override LLM model name
        #[arg(long)]
        model: Option<String>,
        /// Override base URL (e.g. Ollama endpoint)
        #[arg(long)]
        base_url: Option<String>,
        /// Run `cargo check` on the generated Rust project
        #[arg(long)]
        check: bool,
    },
    /// Verify a Rust file with `rustc` and print diagnostics
    Check {
        /// Rust file to check
        file: PathBuf,
    },
    /// Start the HTTP API server for the Web UI
    Serve {
        /// Host to bind
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Port to listen on
        #[arg(short, long, default_value_t = 3001)]
        port: u16,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Transpile {
            input,
            lang,
            out,
            mode,
            provider,
            model,
            base_url,
            check,
            emit_ir,
        } => {
            let source = std::fs::read_to_string(&input)
                .with_context(|| format!("Failed to read input file '{}'", input.display()))?;

            let detected_lang = match lang {
                Some(l) => SourceLang::from_name(&l),
                None => input
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(SourceLang::from_extension)
                    .unwrap_or_else(|| SourceLang::Other("unknown".to_string())),
            };

            let llm = provider
                .as_deref()
                .and_then(LlmProvider::from_name)
                .map(|p| LlmConfig {
                    provider: p,
                    model,
                    api_key: None,
                    base_url,
                });

            let result = run_transpile(TranspileOptions {
                source,
                language: detected_lang,
                mode: TranspileMode::from_name(&mode),
                llm,
                auto_check: check,
                max_repair_rounds: 2,
            })
            .await?;

            if emit_ir {
                if let Some(ir) = &result.ir {
                    eprintln!("{}", serde_json::to_string_pretty(ir)?);
                }
            }

            if let Some(out_path) = out {
                std::fs::write(&out_path, &result.rust_code)
                    .with_context(|| format!("Failed to write '{}'", out_path.display()))?;
                eprintln!(
                    "Wrote {} ({}, {} ms)",
                    out_path.display(),
                    result.engine_used,
                    result.elapsed_ms
                );
            } else {
                println!("{}", result.rust_code);
            }

            for diag in &result.diagnostics {
                eprintln!("[{:?}] {}", diag.level, diag.message);
            }

            if let Some(chk) = &result.check {
                if chk.success {
                    eprintln!("rustc check: PASSED ({} ms)", chk.elapsed_ms);
                } else {
                    eprintln!("rustc check: FAILED ({} ms)", chk.elapsed_ms);
                    for d in &chk.diagnostics {
                        eprintln!(
                            "  [{}] {}: {}",
                            d.level,
                            d.line.map(|l| format!("line {}", l)).unwrap_or_default(),
                            d.message
                        );
                    }
                    return Err(anyhow!("Generated Rust failed rustc verification"));
                }
            }
        }
        Commands::Project {
            input_dir,
            out,
            mode,
            provider,
            model,
            base_url,
            check,
        } => {
            let llm = provider
                .as_deref()
                .and_then(LlmProvider::from_name)
                .map(|p| LlmConfig {
                    provider: p,
                    model,
                    api_key: None,
                    base_url,
                });

            let report = project::convert_project(
                &input_dir,
                &out,
                TranspileMode::from_name(&mode),
                llm,
                check,
            )
            .await?;

            println!(
                "Converted {} file(s) ({} skipped) into Cargo project at {}",
                report.files_converted,
                report.files_skipped,
                report.output_dir.display()
            );
            if !report.detected_crates.is_empty() {
                println!(
                    "Mapped {} crate dependency(ies) into Cargo.toml.",
                    report.detected_crates.len()
                );
            }
            if let Some(passed) = report.cargo_check_passed {
                if passed {
                    println!("cargo check: PASSED");
                } else {
                    return Err(anyhow!("Generated Cargo project failed `cargo check`"));
                }
            }
        }
        Commands::Check { file } => {
            let code = std::fs::read_to_string(&file)
                .with_context(|| format!("Failed to read '{}'", file.display()))?;
            let res = check_rust(&code);
            if res.success {
                println!("OK: {} compiled cleanly ({} ms)", file.display(), res.elapsed_ms);
            } else {
                for d in &res.diagnostics {
                    eprintln!("{}", d.rendered.as_deref().unwrap_or(&d.message));
                }
                return Err(anyhow!("rustc check failed"));
            }
        }
        Commands::Serve { host, port } => {
            server::start_server(&host, port).await?;
        }
    }

    Ok(())
}
