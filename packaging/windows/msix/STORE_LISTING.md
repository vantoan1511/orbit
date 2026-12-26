# Microsoft Store Submission & Listing Guide — Orbit

This document captures the Partner Center metadata, visual assets, restricted-capability justification, and GitHub Actions setup for publishing Orbit's MSIX package to the Microsoft Store.

## 1. Store Listing Copy

- **App name:** `Orbit - A fast, tiny K8s client`
- **Publisher display name:** `vantoan1511`
- **Store ID:** `9N1WVRN2NW51`
- **Store URL:** `https://apps.microsoft.com/detail/9N1WVRN2NW51`
- **Store protocol link:** `ms-windows-store://pdp/?productid=9N1WVRN2NW51`
- **Category:** `Developer tools`
- **Pricing:** Free (MIT License)
- **Privacy Policy URL:** `https://github.com/vantoan1511/orbit/blob/main/PRIVACY.md`
- **Website / Support URL:** `https://github.com/vantoan1511/orbit`
- **Short description:**
  > A pure-Rust, GPU-accelerated Kubernetes desktop workspace built with GPUI. Zero Electron, zero WebView2, zero account required.
- **Key features:**
  - Live cluster telemetry and coalesced real-time Kubernetes watch updates
  - Core and dynamic CRD browsing with rollout history, pause/resume, and rollback
  - Server-side dry-run YAML diff before applying mutations
  - Production Safe Mode with explicit timed unlock
  - Multi-pod streaming logs with severity filters, regex search, and JSON/CSV export
  - Built-in local and Pod PTY terminal plus local port forwarding
  - Local-only credentials (`~/.orbit/config.json`) with zero telemetry or cloud account

## 2. Visual Assets

| Partner Center Slot | File | Dimensions |
| --- | --- | --- |
| App tile / Store icon | `packaging/windows/msix/assets/StoreListingIcon300x300.png` | `300×300` |
| Screenshot 1 (Split-pane workspace) | `screenshots/screenshot.png` | Existing repo asset |
| Screenshot 2 (Cluster Overview) | `screenshots/overview.png` | Existing repo asset |
| Screenshot 3 (Deployments) | `screenshots/deployments.png` | Existing repo asset |

Packaged MSIX tile assets (embedded automatically by `scripts/package_msix.py`):
- `Assets/Square44x44Logo.png` (`44×44`)
- `Assets/StoreLogo.png` (`50×50`)
- `Assets/Square150x150Logo.png` (`150×150`)
- `Assets/Wide310x150Logo.png` (`310×150`)
- `Assets/Square310x310Logo.png` (`310×310`)

Regenerate all Store PNGs with:

```bash
python scripts/generate_msix_assets.py
```

## 3. Restricted Capability Justification (`runFullTrust`)

When Partner Center prompts for justification of `rescap:Capability Name="runFullTrust"`:

> Orbit is a native Win32/Rust desktop Kubernetes client (GPUI) that must read user-configured kubeconfig files (`%USERPROFILE%\.kube\config`, `~/.orbit/config.json`), connect directly to user-specified Kubernetes API servers (including localhost/LAN/VPN clusters), spawn local PTY shells (PowerShell/cmd/bash) for interactive terminal and pod exec sessions, and bind local TCP ports for `port-forward` sessions.

## 4. Store Policy 10.2.1 Compliance (Updates)

When running inside an MSIX package (detected via Win32 `GetCurrentPackageFullName`), Orbit:
- Disables startup and manual GitHub Release update checks
- Suppresses the titlebar update pill and startup stale-artifact cleanup
- Displays **Managed by Microsoft Store** with an **Open Microsoft Store** button in **Settings → About & Updates**
- Displays **Managed by Store** in **Settings → General** (no dead update toggle)
- Keeps **What's New** release notes viewing functional

## 5. GitHub Actions Automation (`.github/workflows/msstore.yml`)

After reserving the app name and creating an Entra ID (Azure AD) service principal in Partner Center, configure these repository settings:

### Repository Variables
- `MS_STORE_PRODUCT_ID`: Store Product ID (e.g. `9NXXXXXXXXXX`)
- `MSIX_IDENTITY_NAME`: Exact `Package/Identity/Name` from Partner Center
- `MSIX_PUBLISHER`: Exact `Package/Identity/Publisher` from Partner Center (`CN=...`)
- `MSIX_PUBLISHER_DISPLAY_NAME`: Exact `PublisherDisplayName` from Partner Center

### Repository Secrets
- `MS_STORE_TENANT_ID`: Microsoft Entra tenant ID
- `MS_STORE_CLIENT_ID`: App registration client ID
- `MS_STORE_CLIENT_SECRET`: App registration client secret
- `MS_STORE_SELLER_ID`: Partner Center Seller ID

Until these secrets are configured, `.github/workflows/msstore.yml` skips cleanly on automatic `Release` `workflow_run` events so public GitHub Releases and WinGet submissions are never blocked.

## 6. Local Verification Commands

```powershell
# Generate MSIX assets
python scripts/generate_msix_assets.py

# Build and verify an unsigned MSIX package locally (requires Windows SDK makeappx.exe)
python scripts/package_msix.py --version 1.2.0 --binary target/release/orbit.exe --output dist/orbit-native-1.2.0-windows-x64.msix

# Run MSIX packaging tests
python -m unittest scripts.tests.test_msix_packaging -v
```
