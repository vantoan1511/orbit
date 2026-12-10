# GEMINI.md — Orbit Workspace Context

## 1. Project Overview

Orbit is a lightweight, high-performance native desktop Kubernetes dashboard.

### Technology Stack & Workspace Layout
Orbit is a Cargo workspace with a native Rust GPUI desktop frontend (primary active development) alongside the legacy Tauri + Vue frontend:
- **Native Desktop Frontend (Primary)**: Rust GPUI (`src-gpui/`, binary crate `orbit-gpui` with `[[bin]] name = "orbit"`, no `--lib` target) using `gpui-kit` (`gpui = { package = "gpui-kit" }`) and `lucide-icons`.
- **Shared Core & UI Crates**: `crates/orbit-core/` (Kubernetes client, kubeconfig, state, config, releases, background services) and `crates/orbit-ui/`.
- **Legacy Desktop Runtime (Tauri/Vue)**: `src-tauri/` (Rust) + `src/` (Vue 3 Composition API, TypeScript, Vite, Tailwind CSS v4, PrimeVue v4 Nora Noir, Pinia, Vue Router).

#### Canonical Verification & Tooling Commands
- **Rust / GPUI (Primary)**:
  - Combined micro-validation: `python .agents/scripts/verify_gpui.py [--check] [--filter <test>] [--crate orbit-gpui|orbit-core|orbit-ui|all] [--clippy] [--smoke] [--verbose]` *(defaults to quiet test output; runs fail-fast `cargo check --tests` before multi-crate/clippy suites)*
  - Targeted GPUI tests: `cargo test -p orbit-gpui --bin orbit <filter>` *(note: `orbit-gpui` is a binary-only crate — never pass `--lib`)*
  - Core / UI crate tests: `cargo test -p orbit-core <filter>` / `cargo test -p orbit-ui <filter>`
  - Workspace lint: `cargo clippy --workspace --all-targets`
- **Legacy Vue / Tauri (`src/` changes only)**:
  - `npm test`, `npm run type-check`, `npm run lint`
- **Search & Shell Conventions (Windows PowerShell 5.1)**:
  - `rg` (ripgrep) is **not installed** in this environment. Use `codegraph_explore` for structural discovery and `git grep -n "<pattern>" -- <path>` for fast text search instead of `rg` or `Select-String`. Always place context flags (`-A`, `-B`, `-C`) **before** the pattern (e.g., `git grep -n -A 8 "<pattern>" -- <path>`) — placing them after the pattern fails with `fatal: unable to resolve revision: -A`.
  - For all multi-line `gh` write commands (`gh pr create`, `gh issue edit`, `gh issue create`), **always** write Markdown to a file and pass `--body-file <path>` (never inline `--body` or PowerShell here-strings with backticks).
- **GPUI UI Reference Gate**:
  - Before implementing or modifying GPUI views/components in `src-gpui/`, inspect the stock `gpui-kit` component API/examples in the local Cargo registry (`$env:USERPROFILE\.cargo\registry\src\*\gpui-kit-*`) — list the crate directory first (`Get-ChildItem`) rather than guessing internal paths like `src/component/...` — and confirm layout expectations (wireframe or screenshot reference) during `/specify`.

---

## 2. SDLC & Shift-Left Engineering (`my-harness`)

Orbit strictly adheres to the **Shift-Left Quality & Architecture Constitution** defined in `my-harness` (`rules/AGENTS.md`):
- **Branch Protection**: Never commit directly to `main` or `master`. Work on dedicated feature/fix branches.
- **Contract-First Design**: Define Rust IPC request/response data models and TypeScript interfaces before writing business logic.
- **Test-First (TDD)**: Write failing tests in `src/**/__tests__/*.test.ts` (Node native test runner) or `<crate>/src/tests/` (`#[cfg(test)] #[path = "tests/<module>.rs"] mod tests;`, see [`.agents/rules/rust-testing-organization.md`](.agents/rules/rust-testing-organization.md)) before writing implementation code.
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

### Backend (`src-tauri`)
- Owns all Kubernetes communication, kubeconfig parsing, background processes (e.g. port forwards), filesystem persistence (`~/.orbit/`), and business logic.
- **Rust Safety**: Zero `unwrap()` or `expect()` in production code. Handle errors explicitly via `Result<T, E>` and `?`. Return structured machine-readable error codes across the IPC boundary.

### Frontend (`src`)
- Purely representational: renders UI, manages local view state, and handles user interactions.
- **IPC & Boundary Discipline**:
  - **Zero direct imports of `@tauri-apps/api` or `@tauri-apps/plugin-*`** in Vue components, views, or composables.
  - All native, OS, windowing, and IPC operations must route through domain services (`@/services/*`, e.g. `nativeService`, `appSettingsService`).
- **Startup Lifecycle Sequence** ([ADR-001](file:///d:/Projects/orbit/.agents/references/architecture/adr-001-application-lifecycle.md)):
  - `app.mount('#app')` in `src/main.ts` must execute synchronously before `init()`.
  - Store hydration from native storage must occur asynchronously in the background (`void Promise.allSettled(...)`) after mounting. Never block `app.mount('#app')` with top-level `await`.
- **Storage Hierarchy** ([ADR-003](file:///d:/Projects/orbit/.agents/references/architecture/adr-003-storage-and-state.md)):
  - **Global Config**: Owned by Rust `OrbitConfig`, saved to `~/.orbit/config.json`.
  - **App State**: Persisted via `nativeService.storage` in `.storage/`. Never use browser `localStorage` or `sessionStorage` in production code. Always wrap disk storage calls with `withTimeout()`.
  - **Single Source of Truth**: Kubernetes live data lives exclusively in `useKubernetesStore`.

---

## 4. Specialized Workspace Rules & Skills

Orbit delegates detailed guidelines to specialized workspace rules and skills:

### Rules (`.agents/rules/`)
- [`orbit-design-system.md`](.agents/rules/orbit-design-system.md): Authoritative visual constitution. Noir monochrome palette, typography scale, information density, and K8s status colors.
- [`orbit-primevue.md`](.agents/rules/orbit-primevue.md): PrimeVue v4 Nora theme conventions, PassThrough rules, and single-source-of-truth component styling.
- [`orbit-frontend-engineering.md`](.agents/rules/orbit-frontend-engineering.md): Component reuse guidelines, PrimeVue component/v-tooltip enforcement, and settings partitioning.
- [`orbit-configuration-system.md`](.agents/rules/orbit-configuration-system.md): Centralized system-defined configuration model across Rust and Vue.
- [`rust-testing-organization.md`](.agents/rules/rust-testing-organization.md): Rust unit test placement in `src/tests/`, `#[path = ...]` linking, and shared `test-utils` conventions.
- [`rust-module-organization.md`](.agents/rules/rust-module-organization.md): Rust file size thresholds (< 800–1,000 lines), directory module splitting, and `impl` decomposition.

### Domain Skills (`.agents/skills/`)
- `orbit-resource-page`: Standard pattern for adding/editing Kubernetes resource pages (Deployments, Pods, Services, etc.).
- `orbit-primevue-customization`: Customizing PrimeVue components using Nora theme tokens.
- `orbit-ui-implementation`: Building UI screens matching Orbit's technical desktop IDE aesthetic.
- `orbit-ui-review`: Consistency review gate for visual fidelity and token compliance.
- `winget`: Windows Package Manager distribution and release automation.

---

## 5. Definition of Done

A task is complete only when:
- The requested behavior is implemented according to repository evidence discovered via `codegraph_explore` or `git grep`.
- Existing components and patterns (`gpui-kit` stock components for GPUI; PrimeVue v4 Nora for legacy Vue) were evaluated for reuse before introducing new code.
- Shift-left scanner passes: `python .agents/scripts/verify_shift_left.py --changed`.
- **If Rust / GPUI (`src-gpui/`, `crates/`) modified**: `python .agents/scripts/verify_gpui.py` (or targeted `cargo test -p orbit-gpui --bin orbit` / `cargo test -p orbit-core`) and `cargo clippy --workspace --all-targets` pass with zero warnings/errors.
- **If legacy Vue (`src/`) modified**: PrimeVue v4 Nora controls, `v-tooltip`, and `src/assets/base.css` tokens are used, and `npm test`, `npm run type-check`, and `npm run lint` pass.
- Final git diff is atomic and contains only changes within requested scope.
