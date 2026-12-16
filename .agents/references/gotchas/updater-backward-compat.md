# Gotcha: Update Bridge for Runtime-Breaking Framework Migrations

## Context

When migrating from one desktop app runtime (e.g. Neutralino → Tauri) while maintaining an in-app updater:

- Old users already have the **old updater binary** (`orbit-apply.exe`) installed on their machines.
- The old updater binary's behavior is **frozen** — you cannot patch or alter it before the update is applied.
- The transitional release MUST satisfy the old updater's exact artifact expectations.
- However, shipping legacy `.zip` payloads indefinitely for all future releases adds unnecessary CI debt and maintenance overhead.

## The Two-Phase Updater Lifecycle

### Phase 1: Legacy Bridge (v0.14.4 → v0.14.8)

1. **Legacy Clients (`<= 0.14.4`)**:
   - Fetch `https://raw.githubusercontent.com/vantoan1511/orbit/main/update-manifest.json`.
   - Read `{ "version": "0.14.8", "url": ".../v0.14.8/orbit-update.zip" }`.
   - `orbit-apply.exe` downloads the zip, unpacks `orbit-win_x64.exe` (the renamed NSIS installer), and launches the installer GUI.
   - User machine is upgraded to Orbit `v0.14.8` (Tauri runtime).
2. **Permanent Manifest Capping**:
   - `update-manifest.json` on `main` is **permanently frozen at v0.14.8**.
   - Any legacy client that launches months or years later will only see up to `0.14.8` and upgrade via the bridge zip.

### Phase 2: Native Installer Updater (v0.14.8 → Future Releases v0.15.0+)

1. **Direct GitHub Releases Discovery**:
   - `src-tauri` queries `https://api.github.com/repos/vantoan1511/orbit/releases/latest` directly.
   - Matches the NSIS setup installer asset (`Orbit_<version>_x64-setup.exe`).
   - Ignores `.msi`, `.zip`, `.sig`, and malformed tags.
   - Gracefully handles GitHub API rate limits (HTTP 403 / 429) without crashing or disrupting the user.
2. **Atomic Download & Safe Elevation**:
   - Streams the installer directly to `%TEMP%/orbit_updates/Orbit_<version>_setup.exe.part`.
   - Validates stream completion, flushes, and renames to `.exe`.
   - Spawns the installer via `ShellInstallerLauncher` using Win32 `ShellExecuteExW` (`open` verb).
   - **Critical Safety Guard**: `OrbitEvent::UpdateReady` is emitted strictly after the launcher returns `Ok(())`, and Orbit **only exits** (`std::process::exit(0)`) after a successful launch. If the user declines the Windows UAC elevation prompt or launch fails, Orbit stays running, emits `OrbitEvent::UpdateInstallFailed`, and resets the download state.
3. **Zero Zip Maintenance & Manifest Bridge for Frozen `0.14.8–0.20.3` Clients**:
   - The native Rust updater engine in `crates/orbit-core/src/updater/` (supporting both binary self-update with transactional rollback and installer launch, plus SHA-256 checksum verification) does not use `update-manifest.json`.
   - However, frozen Tauri clients (`0.14.8–0.20.3`) fall back to `https://raw.githubusercontent.com/vantoan1511/orbit/main/update-manifest.json` whenever `/releases/latest` has no `Orbit_*.exe` / `*_setup.exe` asset (which is true for `v1.0.0+`). Deleting `update-manifest.json` causes a startup JSON decode error on those clients.
   - Therefore, `update-manifest.json` is kept on `main` pointing to the `v1.0.0` Windows NSIS installer (`orbit-native-1.0.0-windows-x64.exe`), allowing frozen `0.14.8–0.20.3` clients to auto-update directly to `v1.0.0` (whose `crates/orbit-core/src/migration.rs` migrates legacy Tauri settings on first launch).
   - The legacy `Package Update Zip` and `Update Manifest` steps remain retired from `.github/workflows/release.yml`, and `dist/*.zip` is not uploaded for `v1.0.0+`.

### Phase 3: Tauri-to-GPUI Bridge (`v0.20.9` → `v1.0.0`)

1. **Mandatory `v0.20.9` Bridge Gate (`< 0.20.9` → `v0.20.9` → `v1.0.0`)**:
   - Orbit `v1.0.0` migrates from Tauri v2 + Vue 3 (`0.20.x`) to the standalone native Rust GPUI runtime.
   - Shared policy in `crates/orbit-core/src/releases.rs` (`evaluate_bridge_policy`) gates any client on `< 0.20.9` whenever `/releases/latest` is `>= 1.0.0`:
     - Both `orbit-core::releases::check_latest_release` (GPUI release banner) and `src-tauri/src/updater.rs::UpdateManifest::fetch_from_github` redirect `< 0.20.9` clients to `/releases/tags/v0.20.9`.
     - If `v0.20.9` is unavailable (404 / rate limit), update checks return `Ok(None)` instead of leaking `v1.0.0`.
     - `src-tauri` caps aggregated release notes at `0.20.9` and prepends `BRIDGE_UPGRADE_NOTICE`.
     - `src-tauri/src/ipc/handlers/update.rs` enforces defense-in-depth via `validate_update_target`, rejecting direct `>= 1.0.0` installs from `< 0.20.9` before download and emitting `OrbitEvent::UpdateInstallFailed`.
2. **Native Installer Asset Naming Contract (Issue #375)**:
   - Frozen Tauri clients (`0.14.8–0.20.3`) hardcode `find_windows_installer` to match `*_setup.exe` or `Orbit_*.exe` from `/releases/latest`.
   - Therefore, `v1.0.0+` Windows installers produced in #375 **MUST** be named `orbit-native-<version>-windows-x64-setup.exe` (deliberately avoiding `Orbit_*.exe` and `*_setup.exe` with an underscore).
   - Frozen `<= 0.20.3` clients ignore `orbit-native-*.exe` and never attempt to jump directly to `v1.0.0`.
   - Clients on `>= 0.20.9` use `find_windows_installer_for_version`, which prefers `orbit-native-*.exe` for `>= 1.0.0` (with fallback to legacy `Orbit_*.exe` / `*_setup.exe`).

## Elevation & Installer Spawning (os error 740)

### Problem
When the NSIS installer uses `installMode: both` or `perMachine`, its embedded application manifest specifies `requestedExecutionLevel highestAvailable`. Under Windows UAC with an administrator user, launching the installer executable requires elevation.
If launched via `std::process::Command::new(...).spawn()` (which wraps Win32 `CreateProcessW`), Windows fails immediately with:
```
Failed to launch installer: The requested operation requires elevation. (os error 740)
```
`CreateProcessW` cannot display a UAC elevation consent prompt.

### Solution
1. **Spawn via `ShellExecuteExW`**:
   On Windows, use `ShellExecuteExW` with the `open` verb and `SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI`. The Windows Shell properly triggers the UAC elevation dialog when required, while suppressing modal error message boxes so errors are cleanly captured via `GetLastError()`.
2. **Post-Launch `UpdateReady` Invariant**:
   Never emit `UpdateReady` prior to spawning. Only emit `UpdateReady` (and begin shutdown countdown) after the launcher reports `Ok(())`.
3. **Classification of Denial vs Failure**:
   - `ERROR_CANCELLED (1223)` and `ERROR_ACCESS_DENIED (5)` are classified as `ElevationDenied`.
   - Other codes are classified as `LaunchFailed` with detailed OS error messages.
   - On error, emit `OrbitEvent::UpdateInstallFailed` so the frontend UI can notify the user without closing Orbit or leaving the updater locked in downloading state.

### Legacy Client Backward-Compatibility (≤ 0.17.0 Clients & CreateProcess)

#### Root Cause
Clients on versions ≤ 0.17.0 (including 0.16.3 and 0.17.0) launch installers using `CreateProcessW`. Because `CreateProcessW` cannot trigger UAC elevation, any installer with `requestedExecutionLevel highestAvailable` or `requireAdministrator` triggers an immediate OS error 740 on admin user accounts. While v0.17.1 introduced `ShellExecuteExW` to support elevation, that fix cannot reach existing clients in the field because they run the old launcher code to apply the update. Furthermore, NSIS's `MultiUser.nsh` hardcodes `RequestExecutionLevel highest` when `installMode: both` is selected, making an elevation-free `both` installer impossible.

#### Permanent Fix (v0.17.2+)
In v0.17.2, Orbit configured `bundle.windows.nsis.installMode = "currentUser"`. In this mode, NSIS outputs `RequestExecutionLevel user`, embedding `<requestedExecutionLevel level="asInvoker" uiAccess="false"/>` into the executable manifest. This ensures the installer runs without requiring elevation tokens, allowing legacy `CreateProcessW` clients (≤ 0.17.0) to update successfully with zero manual intervention and no UAC dialog.

#### Invariant & CI Guard
- **asInvoker Invariant**: The NSIS installer MUST retain `requestedExecutionLevel asInvoker` (`installMode: "currentUser"`) as long as any supported in-field client launches updates via `CreateProcessW`. Re-evaluating `installMode: both` is strictly deferred until a future major milestone where ≥ 0.17.1 is the enforced minimum baseline for all active clients.
- **Automated CI Elevation Guard**: `.github/workflows/release.yml` executes `node --experimental-strip-types scripts/verify-installer-elevation.ts <path-to-*setup.exe>` after bundling. The build fails immediately if the installer PE manifest does not specify `asInvoker`.

#### Per-Machine Install Caveat & Detection Notice
Users who previously chose an "All Users" (`perMachine` / `%ProgramFiles%\Orbit`) installation during v0.17.0/v0.17.1 will have new updates installed to `%LOCALAPPDATA%\Orbit`.
- **Interactive Notice**: In interactive installer runs (when not silent, passive, or automated update mode), the installer checks `HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\Orbit\UninstallString`. If a system-wide installation exists, it displays an informational dialog (`$(perMachineInstallDetected)`) advising the user that the app will install per-user and they can safely uninstall the old system-wide version via Windows Settings.
- **Unattended Mode Bypass**: In automated updater runs (`$UpdateMode = 1` or `$Silent = 1` / `$PassiveMode = 1`), the notice is automatically bypassed to prevent blocking background or automated installations.
- **Release Note Recommendation**: Release notes for versions migrating to per-user should explicitly notify users who originally installed Orbit for "All Users" to uninstall the legacy Program Files installation from Windows Settings > Installed Apps.

## Rules & Takeaways

- **Never drop release assets** referenced by existing in-field clients without a permanent stepping-stone bridge.
- **Freeze legacy manifests** at the bridge version so old updaters never encounter unsupported future formats.
- **Always verify spawn success before exiting** the host application when delegating to an external installer.
