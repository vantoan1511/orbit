"""Contract tests for CI, Release, and WinGet GitHub Actions workflows."""

import json
from pathlib import Path
import unittest


REPO_ROOT = Path(__file__).resolve().parents[2]
SRC_GPUI_CARGO_TOML = REPO_ROOT / "src-gpui" / "Cargo.toml"
CARGO_LOCK = REPO_ROOT / "Cargo.lock"
THIRD_PARTY_LICENSES = REPO_ROOT / "THIRD_PARTY_LICENSES.txt"
UPDATE_MANIFEST = REPO_ROOT / "update-manifest.json"
CI_YML = REPO_ROOT / ".github" / "workflows" / "ci.yml"
RELEASE_YML = REPO_ROOT / ".github" / "workflows" / "release.yml"
RELEASE_OPTIONAL_OS_YML = REPO_ROOT / ".github" / "workflows" / "release-optional-os.yml"
WINGET_YML = REPO_ROOT / ".github" / "workflows" / "winget.yml"
MSSTORE_YML = REPO_ROOT / ".github" / "workflows" / "msstore.yml"
HOMEBREW_YML = REPO_ROOT / ".github" / "workflows" / "homebrew.yml"
RUST_ACTION_YML = REPO_ROOT / ".github" / "actions" / "setup-rust-env" / "action.yml"


class TestReleaseWorkflows(unittest.TestCase):
    def test_no_legacy_node_or_tauri_references(self) -> None:
        for path in (
            CI_YML,
            RELEASE_YML,
            RELEASE_OPTIONAL_OS_YML,
            WINGET_YML,
            MSSTORE_YML,
            HOMEBREW_YML,
            RUST_ACTION_YML,
        ):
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
            "SHA256SUMS.txt",
            "scripts/verify_installer_elevation.py",
            "scripts/lib/release_helpers.py",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in release.yml")

        optional_content = RELEASE_OPTIONAL_OS_YML.read_text(encoding="utf-8")
        for expected in (
            "scripts/package_macos.py",
            "orbit-${VERSION}-macos-arm64.dmg",
            "orbit-${VERSION}-macos-x64.dmg",
            "-linux-x64",
            "SHA256SUMS.txt",
        ):
            self.assertIn(expected, optional_content, f"Missing '{expected}' in release-optional-os.yml")
        self.assertNotIn(
            'cp target/aarch64-apple-darwin/release/orbit "dist/orbit-${VERSION}-macos-arm64"',
            optional_content,
        )
        self.assertNotIn(
            'cp target/x86_64-apple-darwin/release/orbit "dist/orbit-${VERSION}-macos-x64"',
            optional_content,
        )

    def test_winget_workflow_uses_cargo_toml_and_native_installer_regex(self) -> None:
        content = WINGET_YML.read_text(encoding="utf-8")
        self.assertIn("Cargo.toml", content)
        self.assertIn(r"^orbit-native-.*-windows-x64-setup\.exe$", content)

    def test_optional_os_workflow_installs_linux_tray_system_dependencies(self) -> None:
        content = RELEASE_OPTIONAL_OS_YML.read_text(encoding="utf-8")
        for expected in (
            "libgtk-3-dev",
            "libxdo-dev",
            "libayatana-appindicator3-dev",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in release-optional-os.yml")

    def test_optional_os_workflow_uses_supported_macos_runner(self) -> None:
        content = RELEASE_OPTIONAL_OS_YML.read_text(encoding="utf-8")
        self.assertNotIn("macos-14", content, "Retired macos-14 runner found in release-optional-os.yml")
        self.assertIn("runs-on: macos-15", content, "Expected supported macos-15 runner in release-optional-os.yml")
        build_macos_section = content.split("  build-macos:", 1)[1].split("  warm-deps-linux:", 1)[0]
        self.assertEqual(
            build_macos_section.count("runs-on: macos-15"),
            1,
            "Expected a single macOS build job to avoid competing for macos-15 runners",
        )
        self.assertIn("aarch64-apple-darwin,x86_64-apple-darwin", build_macos_section)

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

    def test_release_workflow_caches_windows_cargo_deps_and_optional_os_caches_linux_apt(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        self.assertIn("  warm-deps:", content, "Missing warm-deps job in release.yml")
        warm_section = content.split("  warm-deps:", 1)[1].split("  build:", 1)[0]
        for expected in (
            "runs-on: windows-latest",
            "cargo-deps-${{ runner.os }}-${{ hashFiles('Cargo.lock') }}",
            "cargo fetch --locked",
        ):
            self.assertIn(expected, warm_section, f"Missing '{expected}' in warm-deps job")
        self.assertNotIn("macos-15", warm_section, "release.yml warm-deps must not depend on macOS runners")
        self.assertNotIn("ubuntu-latest", warm_section, "release.yml warm-deps must not depend on Linux runners")

        optional_content = RELEASE_OPTIONAL_OS_YML.read_text(encoding="utf-8")
        build_linux_section = optional_content.split("  build-linux:", 1)[1].split("  attach-release:", 1)[0]
        for expected in (
            "~/.cache/apt-archives",
            'Dir::Cache::archives="$HOME/.cache/apt-archives"',
            "APT::Keep-Downloaded-Packages=true",
        ):
            self.assertIn(expected, build_linux_section, f"Missing '{expected}' in build-linux job")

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

    def test_release_workflow_requires_windows_only_and_decouples_optional_os(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")

        warm_section = content.split("  warm-deps:", 1)[1].split("  build:", 1)[0]
        self.assertIn("runs-on: windows-latest", warm_section)
        self.assertIn("timeout-minutes:", warm_section, "warm-deps must bound hung dependency fetches")
        self.assertNotIn("macos-15", warm_section)
        self.assertNotIn("ubuntu-latest", warm_section)

        build_section = content.split("  build:", 1)[1].split("  package-windows:", 1)[0]
        self.assertIn("runs-on: windows-latest", build_section)
        self.assertNotIn("macos-15", build_section, "release.yml build must only require Windows")
        self.assertNotIn("ubuntu-latest", build_section, "release.yml build must only require Windows")
        self.assertNotIn("linux-x64", build_section, "release.yml build must not include Linux target")

        verify_section = content.split("  verify-release:", 1)[1].split("  publish:", 1)[0]
        self.assertIn("required_files=(", verify_section, "verify-release must verify required_files")
        required_block = verify_section.split("required_files=(", 1)[1].split(")", 1)[0]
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
            self.assertNotIn(
                artifact,
                required_block,
                f"Optional artifact '{artifact}' must not be required in release.yml",
            )
        self.assertIn('sha256sum "${required_files[@]}" > SHA256SUMS.txt', verify_section)

    def test_optional_os_workflow_is_independent_and_rerunnable(self) -> None:
        self.assertTrue(
            RELEASE_OPTIONAL_OS_YML.is_file(),
            "release-optional-os.yml must exist for optional macOS and Linux builds",
        )
        content = RELEASE_OPTIONAL_OS_YML.read_text(encoding="utf-8")

        header_section = content.split("jobs:", 1)[0]
        for expected in (
            "workflow_dispatch:",
            "tag:",
            "include_macos:",
            "include_linux:",
            "dry_run:",
            "workflow_run:",
            'workflows: ["Release"]',
            "concurrency:",
            "cancel-in-progress: false",
            "contents: read",
        ):
            self.assertIn(expected, header_section, f"Missing '{expected}' in release-optional-os.yml header")
        self.assertNotIn("contents: write", header_section, "Top-level permissions must not grant contents: write")

        for expected in (
            "  prepare:",
            "  warm-deps-macos:",
            "  build-macos:",
            "  warm-deps-linux:",
            "  build-linux:",
            "  attach-release:",
            "Publish GitHub Release",
            "gh release upload",
            "--clobber",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in release-optional-os.yml")

        build_macos_section = content.split("  build-macos:", 1)[1].split("  warm-deps-linux:", 1)[0]
        self.assertIn("needs: [prepare, warm-deps-macos]", build_macos_section)
        self.assertIn("always()", build_macos_section, "build-macos must still run if warm-deps-macos fails")
        self.assertIn("timeout-minutes:", build_macos_section, "build-macos must define timeout-minutes")

        build_linux_section = content.split("  build-linux:", 1)[1].split("  attach-release:", 1)[0]
        self.assertIn("needs: [prepare, warm-deps-linux]", build_linux_section)
        self.assertIn("always()", build_linux_section, "build-linux must still run if warm-deps-linux fails")
        self.assertIn("timeout-minutes:", build_linux_section, "build-linux must define timeout-minutes")

        attach_section = content.split("  attach-release:", 1)[1]
        self.assertIn("contents: write", attach_section, "attach-release must request contents: write")
        self.assertIn("needs: [prepare, build-macos, build-linux]", attach_section)
        self.assertIn("always()", attach_section, "attach-release must upload whichever optional OS succeeded")
        self.assertIn('index("SHA256SUMS.txt") != null', attach_section)
        self.assertNotIn('| grep -Fxq "SHA256SUMS.txt"', attach_section)

    def test_winget_workflow_skips_when_release_publish_job_skipped(self) -> None:
        content = WINGET_YML.read_text(encoding="utf-8")
        for expected in (
            "github.event.workflow_run.id",
            "actions/runs/",
            "Publish GitHub Release",
            "should_publish=false",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in winget.yml")

    def test_release_workflow_does_not_trigger_on_release_pr_branch_push(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        header_section = content.split("jobs:", 1)[0]
        self.assertIn("- main", header_section)
        self.assertIn("- 'hotfix/**'", header_section)
        self.assertIn("- 'v*'", header_section)
        self.assertNotIn(
            "release/**",
            header_section,
            "release.yml must not trigger on push to release/** PR branches (races with merge to main)",
        )

    def test_winget_workflow_serializes_submissions_with_concurrency_guard(self) -> None:
        content = WINGET_YML.read_text(encoding="utf-8")
        header_section = content.split("jobs:", 1)[0]
        self.assertIn("concurrency:", header_section, "Missing concurrency guard in winget.yml")
        self.assertIn("group: publish-winget", header_section)
        self.assertIn("cancel-in-progress: false", header_section)

    def test_winget_workflow_skips_existing_manifest_or_open_pr(self) -> None:
        content = WINGET_YML.read_text(encoding="utf-8")
        for expected in (
            "repos/microsoft/winget-pkgs/contents/$manifestPath",
            "search/issues",
            "is:open",
            "should_publish=false",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' duplicate-submission guard in winget.yml")

    def test_release_workflow_builds_msix_artifact_without_polluting_github_release_assets(self) -> None:
        content = RELEASE_YML.read_text(encoding="utf-8")
        self.assertIn("ORBIT_MS_STORE_PRODUCT_ID: ${{ vars.MS_STORE_PRODUCT_ID }}", content)
        self.assertIn("scripts/package_msix.py", content)
        self.assertIn("msix-windows-x64-", content)

        verify_section = content.split("  verify-release:", 1)[1].split("  publish:", 1)[0]
        required_block = verify_section.split("required_files=(", 1)[1].split(")", 1)[0]
        self.assertNotIn(".msix", required_block, "Unsigned .msix must not be attached to public GitHub Releases")

    def test_msstore_workflow_mirrors_winget_guards_and_skips_cleanly_without_secrets(self) -> None:
        self.assertTrue(MSSTORE_YML.is_file(), ".github/workflows/msstore.yml must exist")
        content = MSSTORE_YML.read_text(encoding="utf-8")
        for expected in (
            "workflow_dispatch:",
            "workflow_run:",
            'workflows: ["Release"]',
            "Publish GitHub Release",
            "should_publish=false",
            "MS_STORE_TENANT_ID",
            "MS_STORE_CLIENT_ID",
            "MS_STORE_CLIENT_SECRET",
            "MS_STORE_SELLER_ID",
            "MS_STORE_PRODUCT_ID",
            "microsoft/setup-msstore-cli",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in msstore.yml")

    def test_homebrew_workflow_mirrors_guards_and_skips_cleanly_without_token(self) -> None:
        self.assertTrue(HOMEBREW_YML.is_file(), ".github/workflows/homebrew.yml must exist")
        content = HOMEBREW_YML.read_text(encoding="utf-8")
        header_section = content.split("jobs:", 1)[0]
        self.assertIn("contents: read", header_section)
        self.assertNotIn("contents: write", header_section)
        self.assertIn("group: publish-homebrew", header_section)
        for expected in (
            "workflow_dispatch:",
            "workflow_run:",
            'workflows: ["Release Optional OS Artifacts"]',
            "Build (macos)",
            "Attach Optional OS Artifacts to Release",
            "WORKFLOW_RUN_ID",
            "WORKFLOW_RUN_HEAD_SHA",
            "isDraft",
            "isPrerelease",
            "HOMEBREW_TAP_TOKEN",
            "should_generate=true",
            "should_publish=false",
            "scripts/generate_homebrew_cask.py",
            "Casks/orbit.rb",
            "::add-mask::",
            'GIT_CONFIG_KEY_0="http.https://github.com/.extraheader"',
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in homebrew.yml")
        self.assertNotIn(
            'git -c "http.https://github.com/.extraheader=',
            content,
            "homebrew.yml must pass git extraheader via masked env vars, not CLI -c args",
        )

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

    def test_orbit_ui_uses_crates_io_version_not_git(self) -> None:
        cargo_toml = SRC_GPUI_CARGO_TOML.read_text(encoding="utf-8")
        self.assertIn(
            'orbit-ui = "0.1.3"',
            cargo_toml,
            "src-gpui/Cargo.toml must depend on orbit-ui from crates.io",
        )
        self.assertNotIn(
            "github.com/vantoan1511/orbit-ui",
            cargo_toml,
            "src-gpui/Cargo.toml must not reference orbit-ui via git URL",
        )

        cargo_lock = CARGO_LOCK.read_text(encoding="utf-8")
        self.assertNotIn(
            "git+https://github.com/vantoan1511/orbit-ui",
            cargo_lock,
            "Cargo.lock must not contain git source entries for orbit-ui",
        )
        orbit_ui_blocks = [
            block
            for block in cargo_lock.split("[[package]]")
            if 'name = "orbit-ui"' in block
        ]
        self.assertEqual(
            len(orbit_ui_blocks),
            1,
            f"Expected exactly 1 orbit-ui package entry in Cargo.lock, found {len(orbit_ui_blocks)}",
        )
        self.assertIn('version = "0.1.3"', orbit_ui_blocks[0])
        self.assertIn(
            'source = "registry+https://github.com/rust-lang/crates.io-index"',
            orbit_ui_blocks[0],
        )
        self.assertIn("checksum = ", orbit_ui_blocks[0])

        third_party = THIRD_PARTY_LICENSES.read_text(encoding="utf-8")
        self.assertIn(
            "- orbit-ui 0.1.3 (MIT OR Apache-2.0)",
            third_party,
            "THIRD_PARTY_LICENSES.txt must list orbit-ui 0.1.3 (MIT OR Apache-2.0)",
        )


if __name__ == "__main__":
    unittest.main()
