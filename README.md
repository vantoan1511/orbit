<div align="center">

<h1>Orbit 🛰️</h1>

<p><strong>A pure-Rust, GPU-accelerated Kubernetes desktop workspace built with GPUI.</strong></p>

<p>Desktop Kubernetes clients shouldn't burn a gigabyte of RAM on Chromium just to check a Pod or tail a log.<br />Orbit ships as a single native binary—<strong>zero Electron, zero WebView2, zero account required</strong>.</p>

<p>
  <a href="https://github.com/vantoan1511/orbit/releases/latest"><img src="https://img.shields.io/github/v/release/vantoan1511/orbit?style=flat-square&color=4f8cff&label=Release" alt="Latest Release"></a>
  <a href="https://apps.microsoft.com/detail/9N1WVRN2NW51"><img src="https://img.shields.io/badge/Microsoft%20Store-Available-0078D4?style=flat-square&logo=microsoft" alt="Microsoft Store"></a>
  <a href="https://github.com/vantoan1511/orbit/stargazers"><img src="https://img.shields.io/github/stars/vantoan1511/orbit?style=flat-square&label=Stars" alt="Stars"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-emerald?style=flat-square&logo=mit" alt="License"></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.85%2B-orange?style=flat-square&logo=rust" alt="Rust"></a>
  <a href="https://www.gpui.rs/"><img src="https://img.shields.io/badge/UI-GPUI-purple?style=flat-square" alt="GPUI"></a>
</p>

<p>
  <strong>
    <a href="#installation">Install</a> ·
    <a href="#features">Features</a> ·
    <a href="#benchmarks">Benchmarks</a> ·
    <a href="#comparison">Comparison</a> ·
    <a href="#how-orbit-works">Architecture</a> ·
    <a href="#roadmap">Roadmap</a> ·
    <a href="#local-development">Development</a>
  </strong>
</p>

<img src="screenshots/screenshot.png" alt="Orbit split-pane workspace showing Deployments and live Pod logs" width="880" />
<br />
<em>Native GPUI split-pane workspace: Deployments on top, live Pod logs below with severity filters, regex search, and JSON/CSV export.</em>

</div>

<details>
<summary><strong>More screenshots (Cluster Overview & Deployments)</strong></summary>
<br />

| Cluster Overview | Deployments |
| :---: | :---: |
| <img src="screenshots/overview.png" alt="Orbit Cluster Overview with live CPU/memory telemetry, top consumers, and health charts" /> | <img src="screenshots/deployments.png" alt="Orbit Deployments table with namespace filtering and dynamic CRDs sidebar" /> |

</details>

---

## Features

### Observe
- **Live cluster telemetry:** Real-time CPU and memory utilization gauges and top consumers on Overview (graceful fallback when Metrics Server isn't installed).
- **Coalesced live watchers:** Real-time Kubernetes watch updates via `kube-rs` with batched UI updates to keep scrolling smooth during cluster churn.
- **Scoped events & health views:** Overview dashboards for Cluster, Workloads, Storage, and Security with per-resource event inspection and retry.

### Operate
- **Full core & dynamic CRD coverage:** Browse Pods, Deployments, StatefulSets, DaemonSets, ReplicaSets, Jobs, CronJobs, HPAs, Services, Ingresses, NetworkPolicies, PVs/PVCs, StorageClasses, ConfigMaps, Secrets, Quotas, Admission Webhooks, Nodes, Namespaces, and dynamic **CRDs** grouped in the sidebar with `additionalPrinterColumns`.
- **Rollout lifecycle:** Inspect workload rollout history, pause or resume rollouts, and roll back revisions directly from the detail drawer.
- **Fast day-to-day edits:** Create resources from templates, inline-edit replicas and images, scale, restart, clone, bulk-act on selected rows, and manage local **port forwarding**.
- **Flexible cluster onboarding:** Import kubeconfigs from file, paste YAML, or configure manual endpoints with custom aliases, tags, and accent colors.

### Debug & Safety
- **Production Safe Mode:** Mark clusters as Production / Read-Only to lock destructive actions behind an explicit timed unlock.
- **Server-side dry-run YAML diff:** Preview live server-side dry-run diffs before applying resource edits so surprises are caught before mutation.
- **Serious Pod & Workload logs:** Stream multi-pod logs with `--previous` container support, `--since` time-range presets, severity chips (`ERROR`, `WARN`), regex search, line wrapping or horizontal scroll, and JSON/CSV export.
- **Native PTY terminal:** Built-in local and Pod shell sessions with drag selection, context menu, and smart copy/paste.
- **Local-only credentials:** Kubeconfig credentials, certificates, and tokens never leave the local Rust process (`~/.orbit/config.json`).

### Workspace & Speed
- **GPU-accelerated native shell:** Built on [GPUI](https://www.gpui.rs/) and `gpui-kit`—no embedded browser, no Node.js runtime, no WebView2 dependency.
- **Split-pane IDE ergonomics:** Resizable split panes, drag-to-split, cross-pane tab drops, folder tabs, Command Palette, customizable shortcuts, appearance presets, and native system tray integration.

---

## Benchmarks

### Release Size (Official GitHub Releases, Windows x64)

Measured directly from each project's latest GitHub Release assets as of December 2026:

| Client | Release | Installer | Portable | Installed Size | Processes |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Orbit** | `v1.2.1` | **11.1 MB** | **46.1 MB** | **~46.3 MB** | **1** |
| Kite Desktop | `v0.22.0` | 27.2 MB | 39.4 MB (zip) | — | — |
| Headlamp | `v0.47.0` | 134.5 MB *(179.7 MB MSI)* | — | — | Multi *(Electron)* |
| Freelens | `v2.2.0` | 168.3 MB *(177.0 MB MSI)* | 142.4 MB | — | Multi *(Electron)* |

### Runtime Footprint (Windows 11)

Measured on Windows 11 64-bit (`Intel i5-12450HX`, `27.7 GB RAM`, local `rancher-desktop` k3s `v1.35.4` with 16 pods):

| Metric | **Orbit `v1.2.1`** |
| :--- | ---: |
| Binary on disk (`orbit.exe`) | **46.1 MB** |
| Process count | **1** |
| Idle RAM | **~30 MB** |
| Typical / peak RAM | **30–50 MB** *(~50 MB peak, rarely reaching 70 MB)* |

> Comparative same-machine numbers for **cold start (p50/p99), 1,000-pod RAM, and log-scroll FPS** against Freelens, Headlamp, and Kite Desktop will be added once run in a single reproducible session. We only publish numbers we actually measure.

---

## Comparison

| | **Orbit** | Freelens | Headlamp (Desktop) | Kite (Desktop) | K9s | Aptakube |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Open source** | ✅ MIT | ✅ MIT | ✅ Apache-2.0 | ✅ Apache-2.0 | ✅ Apache-2.0 | ❌ |
| **Free for work use** | ✅ | ✅ | ✅ | ✅ | ✅ | ❌ Paid |
| **No account / login required** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **UI runtime** | **Native GPUI (Rust)** | Electron | Electron / Web | Web UI + Go | Terminal (TUI) | Tauri (WebView) |
| **Zero Electron / WebView overhead** | ✅ | ❌ | ❌ | ❌ | ✅ | ❌ |
| **Split panes & drag-to-split tabs** | ✅ | Tabs | ❌ | Separate windows | ❌ | Multi-cluster |
| **Server-side dry-run YAML diff** | ✅ | — | — | — | — | — |
| **Rollout history & rollback** | ✅ | — | Plugin | ✅ | — | — |
| **Dynamic CRDs** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Helm management** | 🔜 Roadmap | ✅ | Plugin | ✅ | ✅ | ✅ |
| **Built-in AI / MCP** | 🔜 Roadmap | ❌ | ❌ | ✅ AI chat | ❌ | ❌ |
| **Self-hosted team web console** | ❌ Desktop-first | ❌ | ✅ | ✅ | ❌ | ❌ |

---

## How Orbit Works

```text
kubeconfig / OS env ──► orbit-core (kube-rs + tokio) ──► coalesced bridge ──► orbit-gpui (GPUI)
                        • typed models & watchers        • log streams        • GPU-rendered tables
                        • dry-run diff & rollout ops     • PTY & port-fwd     • split panes & drawers
                        • config & self-updater
```

| Path | Responsibility |
| :--- | :--- |
| **`crates/orbit-core/`** | Shared Kubernetes engine (`kube-rs`, `k8s-openapi`), resource models, batch fetchers, real-time watchers, dry-run diff, PTY terminal (`portable-pty`), port forwarding, self-updater, and `~/.orbit/config.json`. |
| **`src-gpui/`** | Pure-Rust native desktop app (`orbit`) built with GPUI and `gpui-kit`. |
| **`packaging/` & `scripts/`** | Per-user elevation-free Windows NSIS installer, Microsoft Store MSIX assets/manifest, macOS `.app`/`.dmg` + Homebrew Cask tooling, and Python 3 release/verification scripts. |

---

## Installation

### Windows (Microsoft Store)

Recommended for Windows 10/11 — Microsoft-signed MSIX packages with automatic updates and zero SmartScreen warnings.

<a href="https://apps.microsoft.com/detail/9N1WVRN2NW51"><img src="https://get.microsoft.com/images/en-us%20dark.svg" width="180" alt="Get it from Microsoft" /></a>

Or install the Store package via WinGet:

```powershell
winget install 9N1WVRN2NW51
```

### Windows (WinGet)

```powershell
winget install vantoan1511.Orbit
```

### macOS (Homebrew)

```bash
brew install --cask vantoan1511/tap/orbit
```

> **Note:** Until Apple Developer ID notarization is enabled, macOS Gatekeeper may warn on first launch. You can either pass `--no-quarantine` during install (`brew install --cask --no-quarantine vantoan1511/tap/orbit`) or clear the quarantine attribute after installing:
> ```bash
> xattr -cr /Applications/Orbit.app
> ```

### Download Release Binaries (Windows, macOS & Linux)

Grab the latest packages from [GitHub Releases](https://github.com/vantoan1511/orbit/releases/latest) (verify with `SHA256SUMS.txt`):

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 Installer** | `orbit-native-<version>-windows-x64-setup.exe` *(per-user, elevation-free NSIS)* |
| **Windows x64 Portable** | `orbit-<version>-windows-x64-portable.exe` |
| **macOS Apple Silicon** | `orbit-<version>-macos-arm64.dmg` *(native `Orbit.app` bundle)* |
| **macOS Intel** | `orbit-<version>-macos-x64.dmg` *(native `Orbit.app` bundle)* |
| **Linux x64** | `orbit-<version>-linux-x64` |

*(Orbit also includes built-in update checking against GitHub Releases.)*

---

## Roadmap

Development is tracked in [GitHub Issues](https://github.com/vantoan1511/orbit/issues). Key upcoming milestones:

- **Deep Operations:** Node cordon, uncordon, and safe drain; unified pod crash diagnostics & resource relationship map; RBAC Explorer for ServiceAccounts, Roles, and Bindings.
- **Concurrent Multi-Cluster:** Pooled client registry so multiple clusters stay live side-by-side.
- **Helm & Cloud Discovery:** Helm v3/v4 release inspection, upgrade, rollback, and chart repos; AWS EKS, GCP GKE, and Azure AKS discovery.
- **AI-Native & MCP:** Built-in read-safe MCP server for external coding agents and one-click BYOK/local-CLI root-cause triage.
- **Reproducible Benchmarks:** Cross-client startup, RAM, and frame-time benchmark suite against Freelens, Headlamp, and Kite Desktop.

---

## Local Development

### Prerequisites

- [Rust](https://www.rust-lang.org/) (`>= 1.85`, stable toolchain, Edition 2024)
- [Python 3](https://www.python.org/) (for shift-left verification, packaging, and release scripts)

### Quickstart

```bash
git clone https://github.com/vantoan1511/orbit.git
cd orbit
cargo run -p orbit-gpui --bin orbit
```

### Verification Commands

| Command | Description |
| :--- | :--- |
| `cargo test --workspace` | Run unit tests across `orbit-core` and `orbit-gpui` |
| `cargo clippy --workspace --all-targets -- -D warnings` | Run strict Clippy lints across all Rust crates |
| `python -m unittest discover -s scripts/tests -v` | Run packaging, elevation-guard, and release script tests |
| `python .agents/scripts/verify_gpui.py --crate all --clippy` | Run shift-left pre-flight, Rust tests, and Clippy |

### Releasing

```bash
python scripts/release.py <version>
```

---

## License

Distributed under the [MIT License](LICENSE). Copyright &copy; 2026 Toan Nguyen.
