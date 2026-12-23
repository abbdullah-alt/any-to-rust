# Feature Spec: Oxidize Core Transpiler, CLI & Web Workbench

## 1. Problem Statement
Developers migrating scripts, algorithms, or services from Python, JavaScript/TypeScript, C, Go, Java, or other languages into Rust face a steep translation barrier (types, ownership, control flow, idioms). Pure LLM converters are slow, non-deterministic, and require network/keys; pure rule-based transpilers break on unfamiliar languages or complex idioms.

## 2. Goals & User Stories
- **US1 (Offline Deterministic Transpilation)**: As a developer, I can convert Python, JavaScript, TypeScript, C, Go, and Java code into Rust completely offline via CLI or Web UI, inspecting both the generated Rust and the intermediate representation (IR).
- **US2 (Any-Language LLM Fallback & Hybrid Refinement)**: As a developer, I can translate *any* language (e.g., Ruby, PHP, Kotlin, C#) or refine deterministic Rust output using my choice of Ollama (local), Gemini, OpenAI, or Anthropic.
- **US3 (Live Rust Compiler Verification)**: As a developer, I can run real `rustc` checks on generated Rust from the CLI (`--check`) or Web UI and see exact line/column diagnostics (and optionally trigger an LLM auto-fix loop).
- **US4 (CLI + Web UI)**: As a developer, I can use `oxidize transpile` / `oxidize check` in my terminal or launch `oxidize serve` + the React Web UI for an interactive side-by-side transpilation workbench.

## 3. Functional Requirements
- **FR1**: Parse Python, JS, TS, C, Go, and Java into a unified `IrModule` covering functions, parameters, return types, variable bindings/assignments, structs/classes, conditionals (`if/else`), loops (`for`, `while`), binary/unary expressions, function/method calls, arrays/lists, print/console statements, and return statements.
- **FR2**: Generate clean, readable, properly indented Rust code from `IrModule`, mapping primitive types, collections (`Vec<T>`), structs + `impl` blocks, `println!`, and `fn main()`.
- **FR3**: Support three transpilation modes: `deterministic` (AST -> IR -> Rust, offline), `hybrid` (deterministic + LLM idiomatic refinement & compiler-error repair), and `llm` (direct LLM translation for any language).
- **FR4**: Support four LLM providers: `ollama`, `gemini`, `openai`, `anthropic` with configurable model name, endpoint URL (for Ollama), and API key.
- **FR5**: Provide live Rust compilation checking via `rustc --crate-type bin --emit=metadata` (or `--crate-type lib` when no `main` exists) in an isolated temp folder, returning structured diagnostics.
- **FR6**: Provide an HTTP API (`oxidize serve`) and React/Vite Web UI with side-by-side code editors, language presets, IR JSON inspector, diagnostics panel, live `rustc` check output, and LLM provider configuration.

## 4. Non-Goals (v1)
- Full whole-project C preprocessor macro expansion or third-party package ecosystem mapping (e.g., NumPy/React).
- Executing untrusted transpiled binaries in the Web UI (compilation/type-checking only for safety).

## 5. Acceptance Criteria
- `cargo test` passes across all workspace crates, including deterministic transpilation tests for Python, JS, TS, C, Go, and Java.
- Generated Rust for standard sample programs in all 6 deterministic languages passes real `rustc` compilation with 0 errors.
- `oxidize transpile` CLI converts files and directories cleanly and exits non-zero if `--check` fails.
- `oxidize serve` + Web UI load cleanly in a real browser with zero console errors, allowing live transpilation, IR inspection, and `rustc` checking.
