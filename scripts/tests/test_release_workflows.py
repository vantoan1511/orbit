"""Contract tests for CI, Release, and WinGet GitHub Actions workflows."""

import json
from pathlib import Path
import unittest


REPO_ROOT = Path(__file__).resolve().parents[2]
UPDATE_MANIFEST = REPO_ROOT / "update-manifest.json"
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
            "-windows-x64-setup.exe",
            "-windows-x64-portable.exe",
            "orbit-${VERSION}-macos-arm64",
            "orbit-${VERSION}-macos-x64",
            "-linux-x64",
            "SHA256SUMS.txt",
            "scripts/verify_installer_elevation.py",
            "scripts/lib/release_helpers.py",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in release.yml")

    def test_winget_workflow_uses_cargo_toml_and_native_installer_regex(self) -> None:
        content = WINGET_YML.read_text(encoding="utf-8")
        self.assertIn("Cargo.toml", content)
        self.assertIn(r"^orbit-native-.*-windows-x64-setup\.exe$", content)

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
        build_section = content.split("  build:", 1)[1].split("  package-windows:", 1)[0]
        self.assertEqual(
            build_section.count("os: macos-15"),
            1,
            "Expected a single macOS matrix entry to avoid competing for macos-15 runners",
        )
        self.assertIn("aarch64-apple-darwin,x86_64-apple-darwin", build_section)

    def test_release_workflow_installs_windows_nsis_before_build(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        self.assertIn("  package-windows:", content, "Missing package-windows job in release.yml")
        package_section = content.split("  package-windows:", 1)[1].split("  verify-release:", 1)[0]
        for expected in (
            "choco install nsis",
            "GITHUB_PATH",
            "makensis /VERSION",
            "makensis `",
        ):
            self.assertIn(expected, package_section, f"Missing '{expected}' in package-windows job")
        self.assertLess(
            package_section.index("choco install nsis"),
            package_section.index("makensis `"),
            "NSIS installation must run before makensis invocation in package-windows",
        )

    def test_release_workflow_passes_windows_backslash_paths_to_makensis(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        package_section = content.split("  package-windows:", 1)[1].split("  verify-release:", 1)[0]
        makensis_block = package_section.split("makensis `", 1)[1].split("if ($LASTEXITCODE", 1)[0]
        for define in (
            "/DOUTFILE=",
            "/DBINARY_PATH=",
            "/DLICENSE_PATH=",
            "/DTHIRD_PARTY_LICENSES_PATH=",
            "/DICON_PATH=",
            "/DHEADER_IMAGE=",
            "/DSIDEBAR_IMAGE=",
        ):
            matching_lines = [line.strip() for line in makensis_block.splitlines() if define in line]
            self.assertEqual(len(matching_lines), 1, f"Expected single {define} line in makensis call")
            value = matching_lines[0].split(define, 1)[1].rstrip(" `")
            self.assertNotIn(
                "/",
                value,
                f"NSIS define {define} must use Windows backslashes, got: {value}",
            )
            self.assertIn(
                "\\",
                value,
                f"NSIS define {define} must use Windows backslashes, got: {value}",
            )

    def test_setup_rust_env_saves_cache_on_release_refs_and_supports_override(self) -> None:
        content = RUST_ACTION_YML.read_text(encoding="utf-8")
        self.assertIn("  save-cache:", content, "Missing optional save-cache input in setup-rust-env")
        for expected in (
            "inputs.save-cache",
            "refs/heads/main",
            "refs/heads/release/",
            "refs/heads/hotfix/",
            "refs/tags/v",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in setup-rust-env save-if policy")

    def test_release_workflow_has_five_stage_dag_and_preflight(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        for expected in (
            "  prepare:",
            "  warm-deps:",
            "  build:",
            "  package-windows:",
            "  verify-release:",
            "  publish:",
            "needs: prepare",
            "needs: [prepare, warm-deps]",
            "needs: [prepare, build]",
            "needs: [prepare, build, package-windows]",
            "needs: [prepare, verify-release]",
            "verify_shift_left.py",
            "unittest discover -s scripts/tests",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in release.yml")

    def test_release_workflow_caches_per_os_cargo_deps_and_linux_apt(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        self.assertIn("  warm-deps:", content, "Missing warm-deps job in release.yml")
        warm_section = content.split("  warm-deps:", 1)[1].split("  build:", 1)[0]
        for expected in (
            "windows-latest",
            "macos-15",
            "ubuntu-latest",
            "cargo-deps-${{ runner.os }}-${{ hashFiles('Cargo.lock') }}",
            "cargo fetch --locked",
        ):
            self.assertIn(expected, warm_section, f"Missing '{expected}' in warm-deps job")

        build_section = content.split("  build:", 1)[1].split("  package-windows:", 1)[0]
        for expected in (
            "~/.cache/apt-archives",
            'Dir::Cache::archives="$HOME/.cache/apt-archives"',
            "APT::Keep-Downloaded-Packages=true",
        ):
            self.assertIn(expected, build_section, f"Missing '{expected}' in build job")

    def test_release_workflow_has_concurrency_guard_and_dry_run(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        for expected in (
            "concurrency:",
            "cancel-in-progress: false",
            "dry_run:",
            "dry_run != 'true'",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in release.yml")

        header_section = content.split("jobs:", 1)[0]
        self.assertIn("contents: read", header_section, "Top-level permissions must be contents: read")
        self.assertNotIn("contents: write", header_section, "Top-level permissions must not grant contents: write")

        publish_section = content.split("  publish:", 1)[1]
        self.assertIn("contents: write", publish_section, "publish job must request contents: write")

    def test_release_workflow_does_not_block_on_linux_or_macos_build_failures(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")

        warm_section = content.split("  warm-deps:", 1)[1].split("  build:", 1)[0]
        self.assertIn(
            "continue-on-error: ${{ matrix.os != 'windows-latest' }}",
            warm_section,
            "warm-deps must tolerate non-Windows failures so Linux/macOS runner issues do not block release",
        )
        self.assertIn("timeout-minutes:", warm_section, "warm-deps must bound hung dependency fetches")

        build_section = content.split("  build:", 1)[1].split("  package-windows:", 1)[0]
        self.assertIn(
            "continue-on-error: ${{ !matrix.required }}",
            build_section,
            "build job must set continue-on-error based on matrix.required",
        )
        self.assertEqual(
            build_section.count("required: true"),
            1,
            "Only windows-x64 should be marked required: true in build matrix",
        )
        self.assertEqual(
            build_section.count("required: false"),
            2,
            "Both macos and linux-x64 should be marked required: false in build matrix",
        )
        macos_step = build_section.split("Build Native GPUI Binary (macOS)", 1)[1].split(
            "Build Native GPUI Binary (Linux)", 1
        )[0]
        linux_step = build_section.split("Build Native GPUI Binary (Linux)", 1)[1].split(
            "Show sccache stats", 1
        )[0]
        self.assertIn("timeout-minutes:", macos_step, "macOS build step must define timeout-minutes")
        self.assertIn("timeout-minutes:", linux_step, "Linux build step must define timeout-minutes")

        verify_section = content.split("  verify-release:", 1)[1].split("  publish:", 1)[0]
        self.assertIn("required_files=(", verify_section, "verify-release must separate required_files")
        self.assertIn("optional_files=(", verify_section, "verify-release must separate optional_files")
        required_block = verify_section.split("required_files=(", 1)[1].split(")", 1)[0]
        optional_block = verify_section.split("optional_files=(", 1)[1].split(")", 1)[0]
        for artifact in (
            "orbit-${VERSION}-windows-x64-portable.exe",
            "orbit-native-${VERSION}-windows-x64-setup.exe",
            "LICENSE",
            "THIRD_PARTY_LICENSES.txt",
        ):
            self.assertIn(artifact, required_block, f"Required artifact '{artifact}' missing from required_files")
        for artifact in (
            "orbit-${VERSION}-macos-arm64",
            "orbit-${VERSION}-macos-x64",
            "orbit-${VERSION}-linux-x64",
        ):
            self.assertIn(artifact, optional_block, f"Optional artifact '{artifact}' missing from optional_files")
            self.assertNotIn(
                artifact,
                required_block,
                f"Optional artifact '{artifact}' must not be in required_files",
            )
        self.assertIn('sha256sum "${checksum_files[@]}" > SHA256SUMS.txt', verify_section)

    def test_winget_workflow_skips_when_release_publish_job_skipped(self) -> None:
        content = WINGET_YML.read_text(encoding="utf-8")
        for expected in (
            "github.event.workflow_run.id",
            "actions/runs/",
            "Publish GitHub Release",
            "should_publish=false",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in winget.yml")

    def test_legacy_update_manifest_points_to_v1_windows_installer(self) -> None:
        self.assertTrue(
            UPDATE_MANIFEST.is_file(),
            "update-manifest.json must exist on main so frozen v0.14.8-v0.20.3 clients can auto-update to v1.0.0",
        )
        manifest = json.loads(UPDATE_MANIFEST.read_text(encoding="utf-8"))
        self.assertEqual(manifest.get("version"), "1.0.0")
        self.assertEqual(
            manifest.get("url"),
            "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit-native-1.0.0-windows-x64.exe",
        )
        self.assertTrue(
            manifest["url"].startswith("https://github.com/vantoan1511/orbit/releases/download/"),
            "update-manifest.json url must satisfy frozen client is_trusted_update_url prefix",
        )


if __name__ == "__main__":
    unittest.main()
