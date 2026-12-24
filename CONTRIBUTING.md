# Contributing to Oxidize

Contributions are welcome! Whether you want to improve an existing Tree-sitter frontend, add a new deterministic language, refine Rust codegen idioms, or enhance the Web Workbench, here is how to get started.

## Adding a New Deterministic Language Frontend

1. Add the `tree-sitter-<lang>` crate to the workspace `Cargo.toml` and `crates/oxidize-parser/Cargo.toml`.
2. Add the variant to `SourceLang` in `crates/oxidize-ir/src/lib.rs`.
3. Implement `crates/oxidize-parser/src/<lang>.rs` lowering Tree-sitter CST nodes into `IrModule`.
4. Wire it in `crates/oxidize-parser/src/lib.rs` and add a real `rustc` compilation integration test in `crates/oxidize-cli/tests/transpile_tests.rs`.

## Verification Before Opening a PR

```bash
cargo test --workspace
cd web && npm install && npm run build
```
