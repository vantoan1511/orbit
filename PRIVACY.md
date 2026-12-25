# Privacy Policy — Orbit

**Effective Date:** December 25, 2026

Orbit is a local-first, open-source desktop Kubernetes client distributed under the MIT License.

## Data Collection

Orbit does **not** collect, store, transmit, or sell personal information, telemetry, analytics, crash reports, or usage metrics to the developer or any third party.

## Local Data & Credentials

- All Kubernetes cluster configurations, kubeconfig files, certificates, and tokens remain strictly on your device and are accessed only by your local Orbit process to communicate directly with the Kubernetes API servers you configure.
- Application preferences and rotating log files are stored locally under `~/.orbit/` (`%USERPROFILE%\.orbit\`).

## Network Connections

Orbit initiates network connections only in the following cases:

1. **Kubernetes API Servers:** Connections to clusters explicitly configured by you in your kubeconfig or added in Orbit.
2. **Release Notes / Standalone Update Checks:** Requests to `github.com` / `api.github.com` to fetch public release notes ("What's New") and, on standalone (non-Microsoft Store) builds, check for newer Orbit releases.
   - Microsoft Store (MSIX) builds **never** run GitHub release update checks or download executables; updates are delivered automatically by the Microsoft Store.

## Contact

If you have questions about this privacy policy or Orbit's data handling, please open an issue at:
https://github.com/vantoan1511/orbit/issues
