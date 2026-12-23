# Technical Plan: Oxidize Polyglot-to-Rust Transpiler

## 1. Repository Layout
```
oxidize/
├── Cargo.toml                     # Cargo workspace root
├── README.md                      # Setup, CLI usage, Web UI guide
├── .specify/memory/constitution.md
├── specs/001-oxidize-transpiler/
│   ├── spec.md
│   ├── plan.md
│   └── tasks.md
├── crates/
│   ├── oxidize-ir/                # Typed IR structs, SourceLang, Diagnostic, TranspileResult
│   ├── oxidize-parser/            # Tree-sitter frontends (Python, JS, TS, C, Go, Java) -> IrModule
│   ├── oxidize-codegen/           # IrModule -> formatted, idiomatic Rust source code
│   ├── oxidize-llm/               # Multi-provider LLM client (Ollama, Gemini, OpenAI, Anthropic)
│   ├── oxidize-check/             # Isolated rustc compiler verification + JSON diagnostic parser
│   └── oxidize-cli/               # `oxidize` CLI (transpile, check, serve) + Axum HTTP API
└── web/                           # React 19 + Vite + TypeScript + Tailwind CSS v4 workbench
    ├── index.html
    ├── package.json
    ├── vite.config.ts
    └── src/
        ├── App.tsx
        ├── api.ts
        ├── samples.ts
        └── components/
```

## 2. Core Pipeline
1. **Language Resolution**: Explicit `--lang` / API field, or auto-detected by file extension (`.py`, `.js`, `.ts`, `.c`, `.go`, `.java`, etc.).
2. **Deterministic Path (`deterministic` & `hybrid`)**:
   - Tree-sitter parses source into CST.
   - Language-specific lowerer walks CST and emits `IrModule` (`imports`, `structs`, `functions`, `top_level_stmts`) + `Vec<Diagnostic>`.
   - `oxidize-codegen` emits clean Rust with inferred types, `mut` tracking, `println!` mapping, `Vec<T>` / `String` handling, and `fn main()` wrapping for top-level scripts.
3. **LLM Path (`llm` & `hybrid`)**:
   - `oxidize-llm` constructs structured prompts for Ollama (`/api/chat`), Gemini (`generateContent`), OpenAI (`/v1/chat/completions`), or Anthropic (`/v1/messages`).
   - In `hybrid` mode, runs `oxidize-check` (`rustc --error-format=json`) on deterministic output and optionally feeds diagnostics to the LLM for up to `max_iterations` repair rounds.
4. **Live Compiler Check (`oxidize-check`)**:
   - Writes generated Rust to a unique temp directory.
   - Detects whether `fn main(` is present (`--crate-type bin` vs `--crate-type lib`).
   - Runs `rustc --emit=metadata --error-format=json --edition 2021` and parses structured compiler diagnostics.

## 3. HTTP API (`oxidize serve`)
- `GET /api/health` → `{ status, rustc_version, rustc_available }`
- `GET /api/languages` → list of supported deterministic languages + "other (LLM)"
- `GET /api/providers` → supported LLM providers + default models + env var status
- `POST /api/transpile` → `{ source, language, mode, provider?, model?, api_key?, base_url?, auto_check?, auto_fix? }` → `{ rust_code, ir, diagnostics, check?, engine_used, elapsed_ms }`
- `POST /api/check` → `{ rust_code }` → `{ success, diagnostics, raw_stderr, elapsed_ms }`

## 4. Verification Strategy
- `cargo test --workspace` testing all 6 deterministic language frontends, IR serialization, Rust codegen, and live `rustc` compilation of transpiled outputs.
- `npm run build` in `web/` and real browser verification via Playwright MCP against live `oxidize serve` + Vite dev server.
