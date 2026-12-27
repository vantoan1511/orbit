# Orbit — Agent Notes

Pure-Rust GPUI desktop Kubernetes client. `GEMINI.md` has the fuller SDLC/branching guide; this file covers what's easy to miss.

## Workspace & entrypoints
- Cargo workspace (Rust 1.85+, edition 2024): `crates/orbit-core` (lib — `kube-rs` client/watchers/dry-run diff, `~/.orbit/config.json`, PTY, port-forward, updater) and `src-gpui` (app — `[[bin]] name = "orbit"`). Run with `cargo run -p orbit-gpui --bin orbit`.
- `src-gpui` is **binary-only**: always use `cargo test -p orbit-gpui --bin orbit <filter>`, never `--lib`.
- `gpui = { package = "gpui-kit" }` re-exports `gpui-pre-*`; stock UI components live in `$env:USERPROFILE\.cargo\registry\src\*\gpui-component-*`. Inspect those APIs before writing new GPUI views/components.
- Debug builds use `~/.orbit-dev/` for config/logs (override with `ORBIT_CONFIG_DIR`); release builds use `~/.orbit/`. `scripts/dev_test_settings.py` seeds/inspects dev config, logs, and autostart state.

## Verification
- **Work on a feature/fix branch**: `.agents/scripts/verify_shift_left.py` hard-fails on `main`/`master` before any other check.
- Primary micro-validation: `python .agents/scripts/verify_gpui.py --crate all --clippy` (shift-left pre-flight + workspace clippy `-D warnings` + tests; 600s per-test-step timeout, quiet output). It already runs `verify_shift_left.py --changed` — don't chain that script around it. Useful flags: `--crate auto|orbit-gpui|orbit-core|all`, `--filter <test>`, `--clippy-only`, `--check`, `--verbose`, `--skip-shift-left`.
- CI parity (`.github/workflows/ci.yml`): `python3 .agents/scripts/verify_shift_left.py`, `python3 -m unittest discover -s scripts/tests -v`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- `.cargo/config.toml` pins `linker = "rust-lld"` on `x86_64-pc-windows-msvc` so Cargo CLI, IDEs, and `verify_gpui.py` share one build cache — don't override via env, and don't run two Cargo/verify processes concurrently.
- `[workspace.lints.clippy]` denies `unwrap_used`/`expect_used` in production (`clippy.toml` allows them in tests); `verify_shift_left.py` also rejects `panic!` and `// shift-left-ignore` suppresses a line.
- Unit tests go in `<crate>/src/tests/` linked via `#[cfg(test)] #[path = "tests/..."] mod tests;` (see `.agents/rules/rust-testing-organization.md`); shared core fixtures live behind the `orbit-core` `test-utils` feature.
- GPUI tests must construct `OrbitShell::new_for_test` (never `OrbitShell::new`, which spawns real K8s tasks and mutates `~/.orbit-dev/config.json`). Never schedule `window.defer` inside `render()`-triggered sync helpers — it hangs visual tests via render feedback loops.

## Gotchas
- `.agents/rules/orbit-design-system.md`, `orbit-configuration-system.md`, and the `.agents/scripts/shift_left_hook.py` reminder contain legacy Vue/PrimeVue/Tauri guidance; no Vue/Tauri code remains. Treat the Rust/GPUI code, `Cargo.toml`, and `.github/workflows/` as authoritative.
- `src-gpui/build.rs` requires `assets/icons/icon.ico` on Windows and passes `/STACK:8388608` on MSVC (GPUI debug builds overflow the 1 MB default stack).
- Release prep: `python scripts/release.py <version>` (requires a clean tree; bumps workspace version, runs `cargo update --workspace`, commits/pushes a `chore: release vX.Y.Z` PR; supports `--dry-run`, `--direct`, `--tag`, `--no-pr`). `.github/workflows/release.yml` runs on `chore: release v...` commits to `main`/`hotfix/**` or `v*` tags. For multi-line `gh` bodies, always use `--body-file` (PowerShell 5.1 quoting).
