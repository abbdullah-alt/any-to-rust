# Implementation Tasks: Oxidize

- [x] T001 Install Rust (`x86_64-pc-windows-gnu`) and 64-bit MinGW-w64 (WinLibs) toolchain
- [x] T002 Create Cargo workspace `Cargo.toml` and crate manifests
- [x] T003 Implement `oxidize-ir` (IR AST types, `SourceLang`, `Diagnostic`, `TranspileResult`)
- [x] T004 Implement `oxidize-codegen` (idiomatic Rust emitter with `mut` inference and formatting)
- [x] T005 Implement `oxidize-parser` frontends for Python, JavaScript, TypeScript, C, Go, and Java
- [x] T006 Implement `oxidize-check` (real `rustc --error-format=json` isolated checker)
- [x] T007 Implement `oxidize-llm` (Ollama, Gemini, OpenAI, Anthropic providers + repair loop)
- [x] T008 Implement `oxidize-cli` (`transpile`, `check`, `serve` Axum HTTP API)
- [x] T009 Add workspace unit & integration tests verifying all 6 languages compile with `rustc`
- [x] T010 Scaffold and build `web/` React + Vite + Tailwind workbench UI
- [x] T011 Verify full end-to-end flow (CLI, `cargo test`, `oxidize serve`, and Playwright UI check)
- [x] T012 Write comprehensive `README.md`
