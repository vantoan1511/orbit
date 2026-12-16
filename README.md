# Orbit 🛰️

<p align="center">
  <strong>A lightweight, pure-Rust native Kubernetes desktop dashboard built with GPUI.</strong>
</p>

<p align="center">
  <a href="https://github.com/vantoan1511/orbit/releases"><img src="https://img.shields.io/github/v/release/vantoan1511/orbit?style=flat-square&color=4f8cff" alt="Latest Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-emerald?style=flat-square&logo=mit" alt="License"></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Language-Rust-orange?style=flat-square&logo=rust" alt="Rust"></a>
  <a href="https://www.gpui.rs/"><img src="https://img.shields.io/badge/UI-GPUI-purple?style=flat-square" alt="GPUI"></a>
</p>

---

Desktop Kubernetes management shouldn't require running a dedicated Chromium instance consuming 1–2 GB of RAM just to check a Pod status or inspect an ingress rule.

**Orbit** is built for engineers who want a snappy, GPU-accelerated native desktop experience without Electron or WebView overhead. By pairing a shared **Rust core engine (`orbit-core`)** with a pure-Rust **GPUI desktop shell (`orbit-gpui`)**, Orbit starts instantly, sips memory, and keeps cluster operations isolated and fast.

<p align="center">
  <img src="screenshots/screenshot.png" alt="Orbit Preview" width="850" />
  <br />
  <em>Fast, compact, and designed for day-to-day cluster navigation.</em>
</p>

---

## ⚡ Why Orbit?

- **Pure-Rust Native UI**: Built on [GPUI](https://www.gpui.rs/) for GPU-accelerated rendering, instant startup, and minimal memory footprint—zero Electron and zero WebView2 dependency.
- **Compiled Rust Core**: High-throughput Kubernetes communication, real-time watchers, streaming log parsers, and batch resource fetching run in native Rust via `kube-rs` and `tokio`.
- **Security by Isolation**: Kubeconfig credentials, certificates, and cluster tokens stay exclusively inside the local Rust process.
- **IDE-Grade Density**: Technical, information-dense monochrome/noir interface with multi-tab workflows, customizable keyboard shortcuts, and selectable UI style presets.

---

## 🏗️ Architecture

Orbit is organized as a two-crate Rust workspace:

```
┌─────────────────────────────────────────────────────────────────┐
│                    Native GPUI Desktop Shell                    │
│  src-gpui/ — Pure-Rust GPU-accelerated desktop UI (orbit-gpui)  │
└───────────────────────────────┬─────────────────────────────────┘
                                │
┌───────────────────────────────▼─────────────────────────────────┐
│                        Shared Core Crate                        │
│  crates/orbit-core/ — kube-rs client, models, batch fetchers,   │
│                       PTY terminal, port-forward, OrbitConfig,  │
│                       self-updater                              │
└─────────────────────────────────────────────────────────────────┘
```

- **`crates/orbit-core/`**: Shared Kubernetes client (`kube-rs`, `k8s-openapi`), typed resource models, batch fetchers, PTY sessions, port forwarding, self-updater, and centralized configuration stored at `~/.orbit/config.json`.
- **`src-gpui/`**: Pure-Rust native desktop application (`orbit`) built with GPUI and `gpui-kit`.
- **`packaging/` & `scripts/`**: Standalone Windows NSIS installer (`packaging/windows/nsis/installer.nsi`) and zero-dependency Python 3 release/verification scripts.

---

## 💾 Installation

### Windows (WinGet)

```powershell
winget install vantoan1511.Orbit
```

### Windows, macOS & Linux (GitHub Releases)

1. Visit the [GitHub Releases](https://github.com/vantoan1511/orbit/releases) page.
2. Download the artifact for your platform:
   - **Windows x64 Installer**: `orbit-native-<version>-windows-x64-setup.exe` (per-user, elevation-free NSIS installer)
   - **Windows x64 Portable**: `orbit-<version>-windows-x64-portable.exe`
   - **macOS Apple Silicon**: `orbit-<version>-macos-arm64`
   - **macOS Intel**: `orbit-<version>-macos-x64`
   - **Linux x64**: `orbit-<version>-linux-x64`
3. Verify checksums against `SHA256SUMS.txt` if desired.

---

## 💻 Local Development

### Prerequisites

- [Rust](https://www.rust-lang.org/) (`>= 1.85`, stable toolchain, Edition 2024)
- [Python 3](https://www.python.org/) (for shift-left checks and packaging/release scripts)

### Quickstart

```bash
git clone https://github.com/vantoan1511/orbit.git
cd orbit
cargo run -p orbit-gpui --bin orbit
```

### Verification Commands

| Command | Description |
| --- | --- |
| `cargo test --workspace` | Runs unit tests across `orbit-core` and `orbit-gpui` |
| `cargo clippy --workspace --all-targets -- -D warnings` | Runs strict Clippy lints across all Rust crates |
| `python -m unittest discover -s scripts/tests -v` | Runs packaging, elevation-guard, and release script tests |
| `python .agents/scripts/verify_gpui.py --crate all --clippy` | Runs shift-left pre-flight, Rust tests, and Clippy |

### Releasing

```bash
python scripts/release.py <version>
```

---

## ⚖️ License

Distributed under the [MIT License](LICENSE). Copyright &copy; 2026 Toan Nguyen.
