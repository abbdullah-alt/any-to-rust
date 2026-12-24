# Any-to-Rust (Oxidize) — Convert Any Programming Language to Rust

**Any-to-Rust** (powered by the **Oxidize** engine) converts single files and multi-file projects from **Python, JavaScript, TypeScript, C, Go, Java, Ruby, PHP, C#, Kotlin, Swift, C++**, and more into clean, idiomatic, compiling **Rust**.

## Highlights

- **Deterministic Offline AST → IR → Rust Engine** — Powered by Tree-sitter for **Python, JavaScript, TypeScript, C, Go, and Java** (fast, 100% offline, zero API key required).
- **Any-Language LLM & Hybrid Repair Engine** — Supports **Ollama** (local), **Google Gemini**, **OpenAI**, and **Anthropic** to translate *any* language (Ruby, PHP, C#, Kotlin, Swift, C++, etc.) or iteratively repair compiler/borrow-checker errors.
- **Live `rustc` Verification** — Runs real `rustc --emit=metadata --error-format=json` in an isolated temp sandbox and surfaces structured line/column diagnostics.
- **Full-Project Directory Converter** — `oxidize project <dir> --out <rust-dir>` walks a multi-file folder, generates `Cargo.toml` + `src/lib.rs` / `src/main.rs`, and verifies with `cargo check`.
- **Interactive Web Workbench** — React 19 + Vite + Tailwind CSS v4 side-by-side editor with IR Tree inspector and live `rustc` feedback.

## Workspace Layout

- `crates/oxidize-ir` — Typed Intermediate Representation (`IrModule`, `IrFunction`, `IrStruct`, `IrStmt`, `IrExpr`, `IrType`)
- `crates/oxidize-parser` — Tree-sitter frontends for Python, JavaScript, TypeScript, C, Go, and Java
- `crates/oxidize-codegen` — Idiomatic Rust code generator with `mut` & type inference
- `crates/oxidize-check` — Isolated `rustc` compiler checker & JSON diagnostic parser
- `crates/oxidize-llm` — Multi-provider LLM client (Ollama, Gemini, OpenAI, Anthropic)
- `crates/oxidize-cli` — `oxidize` CLI (`transpile`, `project`, `check`, `serve`) + Axum HTTP API
- `web/` — React + Vite + TypeScript Web Workbench
- `examples/` — Sample programs ready to transpile

## Quick Start

### 1. Build & Run Tests
```bash
cargo test --workspace
```

### 2. Convert a Single File
```bash
# Offline deterministic AST transpilation + live rustc check
cargo run --bin oxidize -- transpile examples/fibonacci.py --check

# Write output to main.rs and inspect the IR JSON
cargo run --bin oxidize -- transpile examples/factorial.c --out main.rs --check --emit-ir

# Hybrid mode: deterministic AST + local Ollama refinement
cargo run --bin oxidize -- transpile examples/sum.js --mode hybrid --provider ollama --model qwen2.5-coder:7b --check

# Any-language LLM mode (e.g., Ruby -> Rust via Gemini)
export GEMINI_API_KEY="your-key"
cargo run --bin oxidize -- transpile app.rb --mode llm --provider gemini --check
```

### 3. Convert a Full Multi-File Project
```bash
cargo run --bin oxidize -- project ./examples --out ./oxidized-examples --check
```

### 4. Launch the Web Workbench
```bash
# Terminal 1 — Rust API server (port 3001)
cargo run --bin oxidize -- serve --port 3001

# Terminal 2 — React Web UI (port 5173)
cd web
npm install
npm run dev
```
Open `http://localhost:5173` in your browser.

## License

MIT — see [LICENSE](LICENSE).
