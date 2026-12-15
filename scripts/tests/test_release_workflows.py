"""Contract tests for CI, Release, and WinGet GitHub Actions workflows."""

from pathlib import Path
import unittest


REPO_ROOT = Path(__file__).resolve().parents[2]
CI_YML = REPO_ROOT / ".github" / "workflows" / "ci.yml"
RELEASE_YML = REPO_ROOT / ".github" / "workflows" / "release.yml"
WINGET_YML = REPO_ROOT / ".github" / "workflows" / "winget.yml"
RUST_ACTION_YML = REPO_ROOT / ".github" / "actions" / "setup-rust-env" / "action.yml"


class TestReleaseWorkflows(unittest.TestCase):
    def test_no_legacy_node_or_tauri_references(self) -> None:
        for path in (CI_YML, RELEASE_YML, WINGET_YML, RUST_ACTION_YML):
            content = path.read_text(encoding="utf-8")
            for forbidden in ("package.json", "npm ", "src-tauri", "tauri:build"):
                self.assertNotIn(
                    forbidden,
                    content,
                    f"Forbidden legacy reference '{forbidden}' found in {path.relative_to(REPO_ROOT)}",
                )

    def test_release_workflow_produces_expected_artifacts_and_verifies_elevation(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        for expected in (
            "orbit-native-",
            "-windows-x64.exe",
            "macos-arm64",
            "macos-x64",
            "orbit-${VERSION}-${{ matrix.target_name }}",
            "-linux-x64",
            "SHA256SUMS.txt",
            "scripts/verify_installer_elevation.py",
            "scripts/lib/release_helpers.py",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in release.yml")

    def test_winget_workflow_uses_cargo_toml_and_native_installer_regex(self) -> None:
        content = WINGET_YML.read_text(encoding="utf-8")
        self.assertIn("Cargo.toml", content)
        self.assertIn(r"^orbit-native-.*-windows-x64\.exe$", content)

    def test_release_workflow_installs_linux_tray_system_dependencies(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        for expected in (
            "libgtk-3-dev",
            "libxdo-dev",
            "libayatana-appindicator3-dev",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in release.yml")

    def test_release_workflow_uses_supported_macos_runner(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        self.assertNotIn("os: macos-14", content, "Retired macos-14 runner found in release.yml")
        self.assertIn("os: macos-15", content, "Expected supported macos-15 runner in release.yml")

    def test_release_workflow_installs_windows_nsis_before_build(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        for expected in (
            "choco install nsis",
            "GITHUB_PATH",
            "makensis /VERSION",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in release.yml")
        self.assertLess(
            content.index("choco install nsis"),
            content.index("Build Native GPUI Binary (Windows)"),
            "NSIS installation must run before the Windows release build",
        )


if __name__ == "__main__":
    unittest.main()
