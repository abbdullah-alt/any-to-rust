use crate::pipeline::{run_transpile, TranspileMode, TranspileOptions};
use anyhow::{Context, Result};
use oxidize_ir::SourceLang;
use oxidize_llm::LlmConfig;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "__pycache__",
    ".venv",
    "venv",
    "dist",
    "build",
    ".next",
    ".idea",
    ".vscode",
];

#[derive(Debug)]
pub struct ProjectConvertReport {
    pub files_converted: usize,
    pub files_skipped: usize,
    pub detected_crates: Vec<String>,
    pub cargo_check_passed: Option<bool>,
    pub output_dir: PathBuf,
}

pub async fn convert_project(
    input_dir: &Path,
    output_dir: &Path,
    mode: TranspileMode,
    llm: Option<LlmConfig>,
    run_cargo_check: bool,
) -> Result<ProjectConvertReport> {
    let src_dir = output_dir.join("src");
    std::fs::create_dir_all(&src_dir)
        .with_context(|| format!("Failed to create '{}'", src_dir.display()))?;

    let pkg_name = output_dir
        .file_name()
        .and_then(|s| s.to_str())
        .map(sanitize_crate_name)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "oxidized_app".to_string());

    let mut source_files = Vec::new();
    collect_files(input_dir, &mut source_files)?;

    let detected_crates = detect_manifest_crates(input_dir);
    let mut modules: Vec<String> = Vec::new();
    let mut main_code: Option<String> = None;
    let mut files_converted = 0usize;
    let mut files_skipped = 0usize;

    for file in source_files {
        let Some(ext) = file.extension().and_then(|e| e.to_str()) else {
            files_skipped += 1;
            continue;
        };
        let lang = SourceLang::from_extension(ext);
        if !lang.is_deterministic() && mode == TranspileMode::Deterministic {
            files_skipped += 1;
            continue;
        }
        if !is_code_extension(ext) {
            files_skipped += 1;
            continue;
        }

        let rel = file.strip_prefix(input_dir).unwrap_or(&file);
        let source = match std::fs::read_to_string(&file) {
            Ok(s) => s,
            Err(_) => {
                files_skipped += 1;
                continue;
            }
        };

        let out = run_transpile(TranspileOptions {
            source,
            language: lang,
            mode,
            llm: llm.clone(),
            auto_check: false,
            max_repair_rounds: 2,
        })
        .await?;

        let mod_name = module_name_from_rel(rel);
        let has_main = out.rust_code.contains("fn main(");

        if has_main && main_code.is_none() {
            main_code = Some(out.rust_code);
        } else {
            let target_file = src_dir.join(format!("{}.rs", mod_name));
            std::fs::write(&target_file, &out.rust_code)?;
            modules.push(mod_name);
        }
        files_converted += 1;
    }

    // Write src/lib.rs if there are library modules
    if !modules.is_empty() {
        modules.sort();
        modules.dedup();
        let mut lib_rs = String::from("// Auto-generated module index by Oxidize\n\n");
        for m in &modules {
            lib_rs.push_str(&format!("pub mod {};\n", m));
        }
        std::fs::write(src_dir.join("lib.rs"), lib_rs)?;
    }

    // Write src/main.rs if an entrypoint was found
    if let Some(code) = main_code {
        std::fs::write(src_dir.join("main.rs"), code)?;
    }

    // Write Cargo.toml
    let mut cargo_toml = format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n",
        pkg_name
    );
    for dep in &detected_crates {
        cargo_toml.push_str(&format!("{}\n", dep));
    }
    std::fs::write(output_dir.join("Cargo.toml"), cargo_toml)?;

    let cargo_check_passed = if run_cargo_check {
        let status = Command::new("cargo")
            .arg("check")
            .current_dir(output_dir)
            .status()
            .context("Failed to run `cargo check` on generated project")?;
        Some(status.success())
    } else {
        None
    };

    Ok(ProjectConvertReport {
        files_converted,
        files_skipped,
        detected_crates,
        cargo_check_passed,
        output_dir: output_dir.to_path_buf(),
    })
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)
        .with_context(|| format!("Failed to read directory '{}'", dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !IGNORED_DIRS.contains(&name) {
                collect_files(&path, out)?;
            }
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn is_code_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "py" | "js" | "jsx" | "ts" | "tsx" | "c" | "go" | "java" | "rb" | "php" | "cs" | "kt"
            | "swift"
            | "cpp"
    )
}

fn module_name_from_rel(rel: &Path) -> String {
    let joined = rel
        .with_extension("")
        .to_string_lossy()
        .replace(['\\', '/', '-', '.', ' '], "_")
        .to_ascii_lowercase();
    let cleaned: String = joined
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if cleaned.is_empty() || cleaned.chars().next().unwrap().is_ascii_digit() {
        format!("mod_{}", cleaned)
    } else if matches!(cleaned.as_str(), "main" | "lib" | "mod" | "type" | "match") {
        format!("{}_mod", cleaned)
    } else {
        cleaned
    }
}

fn sanitize_crate_name(name: &str) -> String {
    let s: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    s.trim_matches(|c| c == '-' || c == '_').to_string()
}

fn detect_manifest_crates(input_dir: &Path) -> Vec<String> {
    let mut deps = BTreeSet::new();

    if let Ok(req) = std::fs::read_to_string(input_dir.join("requirements.txt")) {
        let lower = req.to_ascii_lowercase();
        if lower.contains("requests") || lower.contains("httpx") {
            deps.insert("reqwest = { version = \"0.12\", features = [\"json\"] }".to_string());
        }
        if lower.contains("flask") || lower.contains("fastapi") {
            deps.insert("axum = \"0.8\"".to_string());
            deps.insert("tokio = { version = \"1\", features = [\"full\"] }".to_string());
        }
    }

    if let Ok(pkg) = std::fs::read_to_string(input_dir.join("package.json")) {
        let lower = pkg.to_ascii_lowercase();
        if lower.contains("\"axios\"") || lower.contains("\"node-fetch\"") {
            deps.insert("reqwest = { version = \"0.12\", features = [\"json\"] }".to_string());
        }
        if lower.contains("\"express\"") || lower.contains("\"fastify\"") {
            deps.insert("axum = \"0.8\"".to_string());
            deps.insert("tokio = { version = \"1\", features = [\"full\"] }".to_string());
        }
    }

    deps.into_iter().collect()
}
