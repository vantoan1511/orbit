# Rust Testing Organization

## Core Rule: Keep Production Files Lean

Do **not** append large `#[cfg(test)] mod tests { ... }` blocks inline inside production Rust source files (`src-gpui/src/`, `crates/orbit-core/src/`, `src-tauri/src/`). Inline tests bloat source files, slow down IDE/rust-analyzer indexing, and mix test boilerplate with production logic.

---

## 1. Unit Tests Placement (`src/tests/`)

- Place unit test modules under `<crate>/src/tests/` (outside `crates/` integration `tests/` so Cargo does not treat them as standalone integration test binaries).
- Link the external test file from the production module using `#[path = ...]`:

  ```rust
  // Top-level module (e.g., src-gpui/src/bridge.rs, src-gpui/src/state.rs)
  #[cfg(test)]
  #[path = "tests/bridge.rs"]
  mod tests;
  ```

  ```rust
  // Nested module (e.g., src-gpui/src/components/data_table.rs)
  #[cfg(test)]
  #[path = "../tests/data_table.rs"]
  mod tests;
  ```

- **Submodule splitting**: When a test file grows large (e.g., > 1,000 lines), split it into a directory `<crate>/src/tests/<module>/mod.rs` with focused submodules by feature/domain.
- **Threshold**: Only tiny, self-contained modules (< ~50 lines of tests) may keep inline `mod tests`. Any new test suite or existing module exceeding ~50 lines of tests must be placed in `src/tests/`.
- **Relative asset/source paths**: Remember that `include_str!` / `include_bytes!` resolves relative to the file where the macro is invoked (e.g., `include_str!("../main.rs")` inside `src/tests/main.rs`).

---

## 2. Shared Test Helpers & Integration Tests

- **Shared mocks/fixtures**: Put reusable backend test helpers in `orbit-core` behind the `test-utils` feature flag (`orbit-core = { workspace = true, features = ["test-utils"] }` in `[dev-dependencies]`).
- **Integration tests (`<crate>/tests/`)**: For library crates (`orbit-core`), use the single-binary pattern (`tests/it/main.rs` + `mod common;` + feature submodules) instead of multiple top-level `tests/*.rs` files to avoid redundant link steps.
- **GPUI test invariants (`src-gpui`)**:
  - Always construct `OrbitShell` via `OrbitShell::new_for_test` in GPUI tests — never `OrbitShell::new`, which spawns real background Kubernetes tasks and can mutate `~/.orbit-dev/config.json` (enforced by `verify_shift_left.py`).
  - Never schedule `window.defer` inside `render()`-triggered sync helpers that mutate observed entities; this triggers infinite render feedback loops that hang GPUI visual tests.

---

## 3. Verification

After adding, moving, or refactoring Rust tests:
- Run `cargo test -p <crate>` (e.g., `cargo test -p orbit-gpui`)
- Run `cargo clippy -p <crate> --tests`
- Format new/extracted test files with `rustfmt --edition 2024`
