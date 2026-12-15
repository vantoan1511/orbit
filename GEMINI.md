# GEMINI.md — Orbit Workspace Context

## 1. Project Overview

Orbit is a lightweight, high-performance native desktop Kubernetes dashboard built purely in Rust with GPUI.

### Technology Stack & Workspace Layout
Orbit is a Cargo workspace with two crates:
- **Native Desktop Frontend (`src-gpui/`)**: Binary crate `orbit-gpui` (`[[bin]] name = "orbit"`, no `--lib` target) using `gpui-kit` (`gpui = { package = "gpui-kit" }`) and `lucide-icons`.
- **Shared Core Crate (`crates/orbit-core/`)**: Kubernetes client (`kube-rs`, `k8s-openapi`), kubeconfig management, state, config (`~/.orbit/config.json`), self-updater, and background services.
- **Packaging & Release Tooling**: Standalone Windows NSIS installer (`packaging/windows/nsis/installer.nsi`), app icons (`assets/icons/`), and zero-dependency Python 3 release/verification scripts (`scripts/`).

#### Canonical Verification & Tooling Commands
- **Combined GPUI micro-validation**: `python .agents/scripts/verify_gpui.py [--check] [--clippy-only] [--filter <test>] [--crate orbit-gpui|orbit-core|all] [--clippy] [--smoke] [--timeout <sec>] [--skip-shift-left] [--verbose]` *(defaults to quiet test output and a `600s` test-step timeout — pass `--timeout 0` to disable; already runs `verify_shift_left.py --changed` internally, so do not chain `verify_shift_left.py` around `verify_gpui.py`. `.cargo/config.toml` configures `linker = "rust-lld"` workspace-wide so `cargo`, IDEs, and `verify_gpui.py` share the same build cache; use `--clippy-only` during lint-fix loops and never overlap two active Cargo/verify runs.)*
- **Targeted GPUI tests**: `cargo test -p orbit-gpui --bin orbit <filter>` *(note: `orbit-gpui` is a binary-only crate — never pass `--lib`)*
- **Core crate tests**: `cargo test -p orbit-core <filter>`
- **Workspace lint**: `cargo clippy --workspace --all-targets -- -D warnings`
- **Packaging & release script tests**: `python -m unittest discover -s scripts/tests -v`
- **Search & Shell Conventions (Windows PowerShell 5.1)**:
  - `rg` (ripgrep) is **not installed** in this environment. Use `codegraph_explore` for structural discovery and `git grep -n "<pattern>" -- <path>` for fast text search instead of `rg` or `Select-String`. Always place context flags (`-A`, `-B`, `-C`) **before** the pattern (e.g., `git grep -n -A 8 "<pattern>" -- <path>`).
  - For all multi-line `gh` write commands (`gh pr create`, `gh issue edit`, `gh issue create`), **always** write Markdown to a file and pass `--body-file <path>` (never inline `--body` or PowerShell here-strings with backticks).
- **GPUI UI Reference Gate**:
  - Before implementing or modifying GPUI views/components in `src-gpui/`, inspect the stock component API/examples in the local Cargo registry: `gpui-kit-*` is a thin re-export wrapper (`src/lib.rs`), while the actual component implementations live in `$env:USERPROFILE\.cargo\registry\src\*\gpui-component-*` — list the `gpui-component-*` directory first (`Get-ChildItem`) rather than guessing internal paths — and confirm layout expectations during `/specify`.

---

## 2. SDLC & Shift-Left Engineering (`my-harness`)

Orbit strictly adheres to the **Shift-Left Quality & Architecture Constitution** defined in `my-harness` (`rules/AGENTS.md`):
- **Branch Protection**: Never commit directly to `main` or `master`. Work on dedicated feature/fix branches.
- **Contract-First Design**: Define Rust data models and service contracts before writing business logic.
- **Test-First (TDD)**: Write failing tests in `<crate>/src/tests/` (`#[cfg(test)] #[path = "tests/<module>.rs"] mod tests;`, see [`.agents/rules/rust-testing-organization.md`](.agents/rules/rust-testing-organization.md)) or `scripts/tests/` before writing implementation code.
- **Micro-Validation**: Run the pre-flight verification tool after every single file edit:
  ```bash
  python .agents/scripts/verify_shift_left.py --changed
  ```
- **Standard Workflows**:
  - `/specify`: Reconnaissance existing patterns and generate contract-first spec in `.agents/PRPs/plans/`.
  - `/prp-plan`: Structured architecture planning with atomic TDD task checklists.
  - `/implement`: Autonomous execution of the plan with continuous micro-validation loops.
  - `/code-review`: Shift-left audit of uncommitted diffs or GitHub PRs.
  - `/commit` & `/pr`: Conventional staging and PR generation.

### Branching Model
- **`main`**: Continuously releasable production branch; standard single-PR features and fixes target `main`.
- **`feat/<initiative>` Integration Branches**: Multi-PR initiatives or large migrations target a shared `feat/<initiative>` branch (validated by CI `pull_request` triggers on `feat/**`) with periodic `main` syncs before merging into `main`.
- **`release/**` & `hotfix/**`**: Release stabilization and patch branches for targeted releases without blocking `main`.

---

## 3. Architecture & Boundary Invariants

### Core (`crates/orbit-core`)
- Owns all Kubernetes communication, kubeconfig parsing, background processes (e.g. port forwards), filesystem persistence (`~/.orbit/`), self-updater discovery, and business logic.
- **Rust Safety**: Zero `unwrap()` or `expect()` in production code (enforced via `[workspace.lints.clippy]`). Handle errors explicitly via `Result<T, E>` and `?`.

### Desktop Shell (`src-gpui`)
- Purely native GPUI desktop UI consuming `orbit-core` services and `gpui-kit` components.
- Embeds Windows PE metadata and `assets/icons/icon.ico` via `src-gpui/build.rs`.

### Storage Hierarchy ([ADR-003](file:///d:/Projects/orbit/.agents/references/architecture/adr-003-storage-and-state.md))
- **Global Config**: Owned by Rust `OrbitConfig`, saved to `~/.orbit/config.json`.

---

## 4. Specialized Workspace Rules & Skills

### Rules (`.agents/rules/`)
- [`orbit-design-system.md`](.agents/rules/orbit-design-system.md): Authoritative visual constitution. Noir monochrome palette, typography scale, information density, and K8s status colors.
- [`orbit-configuration-system.md`](.agents/rules/orbit-configuration-system.md): Centralized system-defined configuration model.
- [`rust-testing-organization.md`](.agents/rules/rust-testing-organization.md): Rust unit test placement in `src/tests/`, `#[path = ...]` linking, and shared `test-utils` conventions.
- [`rust-module-organization.md`](.agents/rules/rust-module-organization.md): Rust file size thresholds (< 800–1,000 lines), directory module splitting, and `impl` decomposition.

### Domain Skills (`.agents/skills/`)
- `winget`: Windows Package Manager distribution and release automation.

---

## 5. Definition of Done

A task is complete only when:
- The requested behavior is implemented according to repository evidence discovered via `codegraph_explore` or `git grep`.
- Existing components and patterns (`gpui-kit` stock components) were evaluated for reuse before introducing new code.
- Shift-left scanner passes: `python .agents/scripts/verify_shift_left.py --changed`.
- `python .agents/scripts/verify_gpui.py --crate all --clippy` passes with zero warnings/errors.
- `python -m unittest discover -s scripts/tests -v` passes when packaging/release scripts or workflows are modified.
- Final git diff is atomic and contains only changes within requested scope.
