# Oxidize — Project Constitution

## 1. Mission
Oxidize is a fast, modular, open-source polyglot-to-Rust transpiler that converts source code from multiple programming languages into clean, idiomatic, compiling Rust. It combines a deterministic offline Tree-sitter AST → IR → Rust codegen pipeline with an optional multi-provider LLM fallback/refinement engine and live `rustc` verification.

## 2. Core Engineering Principles
1. **Deterministic-First, Offline-Capable**: Python, JavaScript, TypeScript, C, Go, and Java must transpile completely offline via Tree-sitter AST parsing and IR lowering without requiring any API key or network call.
2. **Clean Architecture Boundaries**: Separate IR definitions (`oxidize-ir`), language frontends (`oxidize-parser`), Rust code generation (`oxidize-codegen`), LLM providers (`oxidize-llm`), compiler verification (`oxidize-check`), and CLI/HTTP server (`oxidize-cli`) into dedicated Cargo workspace crates.
3. **Never Silently Drop Code**: When a language frontend encounters an unsupported AST node, emit a structured diagnostic warning and a clear `// TODO(oxidize): ...` comment in the generated Rust rather than silently discarding logic.
4. **Real Compiler Verification**: Live Rust verification must invoke the real `rustc` binary in an isolated temporary directory and return structured diagnostics (never mock compiler output).
5. **Security & Secrets**: API keys for cloud LLM providers (`GEMINI_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`) must be read from environment variables or per-request headers and never persisted to disk or logged.
6. **Testability**: Every language frontend, IR lowering rule, Rust codegen pass, and HTTP API endpoint must have automated unit/integration tests verifying both output quality and `rustc` compilability on representative programs.
7. **Frontend Craft**: The Web UI (`web/`) must feel like a refined, focused developer workbench — crisp typography, generous breathing room, high-contrast code panes, real live `rustc` feedback, and zero generic AI-template clutter.
