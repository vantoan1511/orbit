# Rust Module & File Organization

## Core Rule: Avoid God Files

Keep production Rust source files focused, modular, and easy for both humans and IDEs (`rust-analyzer`) to navigate. Do **not** let a single `.rs` file grow into a multi-thousand-line monolith.

---

## 1. File Size Thresholds

- **Target size**: **300–800 lines** per production `.rs` file.
- **Split threshold**: When a production file exceeds **1,000 lines**, or when adding a new feature/domain to an already-large file, refactor it into a directory module (`<module>/mod.rs` + cohesive submodules) instead of appending more code to the bottom.
- **Entry point (`main.rs`)**: Keep `main.rs` lean (~100–300 lines) for application bootstrapping, CLI/window setup, and top-level module declarations. Move application structs, state handlers, and rendering logic into dedicated modules (e.g., `src/app/`).

---

## 2. How to Split Large Rust Modules

Take advantage of Rust's module system—unlike Java, a single `struct` can have multiple `impl` blocks spread across submodules in the same crate:

- **Split by domain / responsibility**:
  - `state.rs` → `state/mod.rs` (re-exports + root state) + `state/cluster.rs`, `state/workloads.rs`, `state/storage.rs`, `state/preferences.rs`, etc.
  - `bridge.rs` → `bridge/mod.rs` + `bridge/commands.rs`, `bridge/watchers.rs`, `bridge/port_forward.rs`, `bridge/log_stream.rs`.
  - `workspace_render.rs` → `workspace_render/mod.rs` + `header.rs`, `sidebar.rs`, `content.rs`, `overlays.rs`.
- **Re-export via `mod.rs`**: Keep external import paths stable (`pub use ...;` in `mod.rs`) so callers outside the module do not need churn when a file is split.
- **Keep tests external**: Follow [`rust-testing-organization.md`](rust-testing-organization.md) and place unit tests in `<crate>/src/tests/` rather than inline.

---

## 3. Boy Scout Rule for Legacy Large Files

For existing files already over 1,000 lines (`main.rs`, `workspace_render.rs`, `state.rs`, `data_table.rs`, `edit_forms.rs`, `bridge.rs`):
- Do not add substantial new logic inline.
- Extract the new capability (and adjacent cohesive code if practical) into a submodule, then re-export it cleanly.
