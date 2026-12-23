use serde::{Deserialize, Serialize};
use std::process::Command;
use std::time::Instant;
use tempfile::TempDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompilerDiagnostic {
    pub level: String,
    pub message: String,
    pub code: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub rendered: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckResult {
    pub success: bool,
    pub rustc_available: bool,
    pub diagnostics: Vec<CompilerDiagnostic>,
    pub raw_stderr: String,
    pub elapsed_ms: u128,
}

/// Returns the installed `rustc --version` string if `rustc` is on PATH.
pub fn rustc_version() -> Option<String> {
    let out = Command::new("rustc").arg("--version").output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

/// Type-checks and borrow-checks a Rust source snippet using the real `rustc` compiler
/// inside an isolated temporary directory (no binaries are executed).
pub fn check_rust(rust_code: &str) -> CheckResult {
    let start = Instant::now();
    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            return CheckResult {
                success: false,
                rustc_available: false,
                diagnostics: vec![CompilerDiagnostic {
                    level: "error".to_string(),
                    message: format!("Failed to create temp directory: {}", e),
                    code: None,
                    line: None,
                    column: None,
                    rendered: None,
                }],
                raw_stderr: e.to_string(),
                elapsed_ms: start.elapsed().as_millis(),
            };
        }
    };

    let src_path = dir.path().join("main.rs");
    let out_path = dir.path().join("out.rmeta");
    if let Err(e) = std::fs::write(&src_path, rust_code) {
        return CheckResult {
            success: false,
            rustc_available: false,
            diagnostics: vec![CompilerDiagnostic {
                level: "error".to_string(),
                message: format!("Failed to write temp source file: {}", e),
                code: None,
                line: None,
                column: None,
                rendered: None,
            }],
            raw_stderr: e.to_string(),
            elapsed_ms: start.elapsed().as_millis(),
        };
    }

    let crate_type = if rust_code.contains("fn main(") || rust_code.contains("fn main (") {
        "bin"
    } else {
        "lib"
    };

    let output = Command::new("rustc")
        .arg("--edition")
        .arg("2021")
        .arg("--crate-type")
        .arg(crate_type)
        .arg("--emit=metadata")
        .arg("--error-format=json")
        .arg("-o")
        .arg(&out_path)
        .arg(&src_path)
        .output();

    let output = match output {
        Ok(o) => o,
        Err(e) => {
            return CheckResult {
                success: false,
                rustc_available: false,
                diagnostics: vec![CompilerDiagnostic {
                    level: "error".to_string(),
                    message: format!("Could not invoke rustc: {}", e),
                    code: None,
                    line: None,
                    column: None,
                    rendered: None,
                }],
                raw_stderr: e.to_string(),
                elapsed_ms: start.elapsed().as_millis(),
            };
        }
    };

    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let diagnostics = parse_rustc_json(&stderr);

    CheckResult {
        success: output.status.success(),
        rustc_available: true,
        diagnostics,
        raw_stderr: stderr,
        elapsed_ms: start.elapsed().as_millis(),
    }
}

fn parse_rustc_json(stderr: &str) -> Vec<CompilerDiagnostic> {
    let mut diags = Vec::new();
    for line in stderr.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        let level = val
            .get("level")
            .and_then(|v| v.as_str())
            .unwrap_or("note")
            .to_string();
        if level == "failure-note" {
            continue;
        }
        let message = val
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if message.is_empty() || message.starts_with("aborting due to") {
            continue;
        }
        let code = val
            .get("code")
            .and_then(|c| c.get("code"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let primary_span = val
            .get("spans")
            .and_then(|s| s.as_array())
            .and_then(|arr| {
                arr.iter()
                    .find(|sp| sp.get("is_primary").and_then(|b| b.as_bool()).unwrap_or(false))
                    .or_else(|| arr.first())
            });
        let line_no = primary_span
            .and_then(|sp| sp.get("line_start"))
            .and_then(|v| v.as_u64())
            .map(|n| n as usize);
        let col_no = primary_span
            .and_then(|sp| sp.get("column_start"))
            .and_then(|v| v.as_u64())
            .map(|n| n as usize);
        let rendered = val
            .get("rendered")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        diags.push(CompilerDiagnostic {
            level,
            message,
            code,
            line: line_no,
            column: col_no,
            rendered,
        });
    }
    diags
}
