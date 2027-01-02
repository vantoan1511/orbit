"""Unit tests for Python release helpers and release script version management."""

from contextlib import redirect_stderr, redirect_stdout
import io
import json
import os
from pathlib import Path
import re
import shutil
import tempfile
import unittest
from unittest import mock

import scripts.release as release_script
from scripts.lib.release_helpers import (
    RELEASE_STAGED_FILES,
    build_fallback_release_notes,
    build_pr_body,
    build_pr_branch_name,
    compare_semver,
    compute_make_latest,
    has_whats_changed_section,
    parse_release_args,
    parse_semver,
    read_cargo_workspace_version,
    resolve_base_branch,
    resolve_previous_tag,
    select_release_notes,
    update_cargo_manifest_version,
    update_landing_js_version,
    update_website_index_version,
)


SAMPLE_CARGO_TOML = """[workspace]
members = ["crates/orbit-core", "src-gpui"]
resolver = "2"

[workspace.package]
version = "0.21.0"
edition = "2024"
"""

SAMPLE_WEBSITE_INDEX_HTML = """<!DOCTYPE html>
<html lang="en">
  <head>
    <script type="application/ld+json">
      {
        "@context": "https://schema.org",
        "@type": "SoftwareApplication",
        "name": "Orbit",
        "softwareVersion": "1.3.0"
      }
    </script>
  </head>
  <body>
    <span data-release-version>v1.3.0</span>
    <a href="#">Download (<span data-release-version>v1.3.0</span>)</a>
    <footer><span data-release-version>v1.3.0</span></footer>
  </body>
</html>
"""

SAMPLE_LANDING_JS = """(function () {
    function selectReleaseAssetUrls(release) {
      var tag = release.tag_name;
      return {
        version: tag,
        assets: {},
      };
    }

    var currentRelease = {
      version: "v1.3.0",
      assets: {},
    };
})();
"""


class TestReleaseHelpers(unittest.TestCase):
    def test_read_and_update_cargo_workspace_version(self) -> None:
        self.assertEqual(read_cargo_workspace_version(SAMPLE_CARGO_TOML), "0.21.0")
        updated = update_cargo_manifest_version(SAMPLE_CARGO_TOML, "0.22.0")
        self.assertEqual(read_cargo_workspace_version(updated), "0.22.0")
        self.assertIn('edition = "2024"', updated)

    def test_parse_and_compare_semver(self) -> None:
        parsed = parse_semver("v1.2.3-beta.1")
        self.assertIsNotNone(parsed)
        assert parsed is not None
        self.assertEqual((parsed.major, parsed.minor, parsed.patch, parsed.prerelease), (1, 2, 3, "beta.1"))
        self.assertIsNone(parse_semver("not-a-version"))

        self.assertEqual(compare_semver("1.2.3", "1.2.4"), -1)
        self.assertEqual(compare_semver("1.2.3", "1.2.3"), 0)
        self.assertEqual(compare_semver("1.2.3", "1.2.3-rc.1"), 1)
        self.assertEqual(compare_semver("1.2.3-rc.2", "1.2.3-rc.10"), -1)

    def test_compute_make_latest(self) -> None:
        self.assertEqual(
            compute_make_latest("0.22.0", ["v0.20.0", "v0.21.0"]),
            {"make_latest": "true", "is_prerelease": False},
        )
        self.assertEqual(
            compute_make_latest("0.20.1", ["v0.20.0", "v0.21.0"]),
            {"make_latest": "false", "is_prerelease": False},
        )
        self.assertEqual(
            compute_make_latest("0.22.0-rc.1", ["v0.21.0"]),
            {"make_latest": "false", "is_prerelease": True},
        )
        self.assertEqual(
            compute_make_latest("0.22.0-rc.1", ["v0.21.0"], override="true"),
            {"make_latest": "true", "is_prerelease": True},
        )

    def test_parse_release_args_and_resolve_base_branch(self) -> None:
        args = parse_release_args(["0.22.0", "--base", "main", "--dry-run"])
        self.assertEqual(args.target_version_arg, "0.22.0")
        self.assertEqual(args.base_branch, "main")
        self.assertTrue(args.dry_run)

        with self.assertRaises(ValueError):
            parse_release_args(["--tag"])

        self.assertEqual(resolve_base_branch(None, "main", direct=False), "main")
        self.assertEqual(resolve_base_branch("release/0.22", "main", direct=False), "release/0.22")
        self.assertEqual(resolve_base_branch(None, "release/0.22", direct=True), "release/0.22")
        with self.assertRaises(ValueError):
            resolve_base_branch(None, "main", direct=True)

        self.assertEqual(build_pr_branch_name("0.22.0"), "chore/release-v0.22.0")

    def test_resolve_previous_tag(self) -> None:
        self.assertEqual(
            resolve_previous_tag("0.22.0", ["v0.20.0", "v0.21.0", "v0.22.0-rc.1"], ["v0.21.5"]),
            "v0.21.0",
        )
        self.assertEqual(
            resolve_previous_tag("0.22.0", [], ["v0.20.0", "v0.21.5"]),
            "v0.21.5",
        )
        self.assertIsNone(resolve_previous_tag("0.1.0", ["v0.2.0"], ["v0.2.0"]))

    def test_release_notes_selection_and_fallback(self) -> None:
        self.assertTrue(has_whats_changed_section("## What's Changed\n* feat: hello\n"))
        self.assertFalse(has_whats_changed_section("## What's Changed\n**Full Changelog**: https://example.com\n"))

        fallback = build_fallback_release_notes(
            target_tag="v0.22.0",
            previous_tag="v0.21.0",
            repository="vantoan1511/orbit",
            commits=[
                {"sha": "abcdef1234567", "author": "alice", "subject": "feat: native gpui packaging (#375)"},
                {"sha": "1234567abcdef", "author": "bob", "subject": "fix: installer manifest"},
                {"sha": "9999999abcdef", "author": "bot", "subject": "chore: release v0.22.0"},
            ],
        )
        self.assertIn("### 🚀 Features", fallback)
        self.assertIn("### 🐛 Bug Fixes", fallback)
        self.assertNotIn("chore: release v0.22.0", fallback)
        self.assertIn("https://github.com/vantoan1511/orbit/pull/375", fallback)
        self.assertIn("compare/v0.21.0...v0.22.0", fallback)

        selected_gh = select_release_notes("## What's Changed\n* item\n", fallback)
        self.assertEqual(selected_gh["source"], "github")
        selected_fb = select_release_notes("", fallback)
        self.assertEqual(selected_fb["source"], "fallback")

    def test_build_pr_body_has_no_legacy_node_or_tauri_references(self) -> None:
        body = build_pr_body("0.22.0", "0.21.0", "main")
        self.assertIn("Cargo.toml", body)
        self.assertIn("Cargo.lock", body)
        self.assertIn("orbit-0.22.0-macos-arm64.dmg", body)
        self.assertIn("orbit-0.22.0-macos-x64.dmg", body)
        self.assertNotIn("package.json", body)
        self.assertNotIn("src-tauri", body)
        self.assertNotIn("npm ", body)

    def test_update_website_index_version_updates_json_ld_and_release_spans(self) -> None:
        updated = update_website_index_version(SAMPLE_WEBSITE_INDEX_HTML, "1.4.0")
        self.assertIn('"softwareVersion": "1.4.0"', updated)
        self.assertEqual(updated.count("<span data-release-version>v1.4.0</span>"), 3)
        self.assertNotIn("1.3.0", updated)

        updated_pre = update_website_index_version(SAMPLE_WEBSITE_INDEX_HTML, "v1.4.0-rc.1")
        self.assertIn('"softwareVersion": "1.4.0-rc.1"', updated_pre)
        self.assertEqual(updated_pre.count("<span data-release-version>v1.4.0-rc.1</span>"), 3)

    def test_update_website_index_version_raises_on_missing_markers_or_invalid_semver(self) -> None:
        no_json_ld = SAMPLE_WEBSITE_INDEX_HTML.replace('"softwareVersion": "1.3.0"', '"name": "Orbit"')
        with self.assertRaises(ValueError):
            update_website_index_version(no_json_ld, "1.4.0")

        no_spans = SAMPLE_WEBSITE_INDEX_HTML.replace("data-release-version", "data-other")
        with self.assertRaises(ValueError):
            update_website_index_version(no_spans, "1.4.0")

        duplicate_json_ld = SAMPLE_WEBSITE_INDEX_HTML.replace(
            '"softwareVersion": "1.3.0"',
            '"softwareVersion": "1.3.0",\n        "softwareVersion": "1.3.0"',
        )
        with self.assertRaises(ValueError):
            update_website_index_version(duplicate_json_ld, "1.4.0")

        with self.assertRaises(ValueError):
            update_website_index_version(SAMPLE_WEBSITE_INDEX_HTML, "not-a-version")

        with self.assertRaises(ValueError):
            update_website_index_version(SAMPLE_WEBSITE_INDEX_HTML, "vv1.4.0")

    def test_update_landing_js_version_updates_only_current_release_fallback(self) -> None:
        updated = update_landing_js_version(SAMPLE_LANDING_JS, "1.4.0")
        self.assertIn('version: "v1.4.0",', updated)
        self.assertIn("version: tag,", updated)
        self.assertNotIn("v1.3.0", updated)

        updated_pre = update_landing_js_version(SAMPLE_LANDING_JS, "v1.4.0-rc.1")
        self.assertIn('version: "v1.4.0-rc.1",', updated_pre)
        self.assertIn("version: tag,", updated_pre)

        with self.assertRaises(ValueError):
            update_landing_js_version("var other = { version: 'v1.3.0' };", "1.4.0")

        with self.assertRaises(ValueError):
            update_landing_js_version(SAMPLE_LANDING_JS, "not-a-version")

    def test_build_pr_body_mentions_website_files(self) -> None:
        self.assertEqual(
            RELEASE_STAGED_FILES,
            ("Cargo.toml", "Cargo.lock", "website/index.html", "website/scripts/landing.js"),
        )
        body = build_pr_body("1.4.0", "1.3.0", "main")
        for expected in RELEASE_STAGED_FILES:
            self.assertIn(expected, body)


REPO_ROOT = Path(__file__).resolve().parents[2]


class TestReleaseScript(unittest.TestCase):
    def _copy_release_files(self, target_dir: Path) -> dict[str, Path]:
        rel_paths = ("Cargo.toml", "website/index.html", "website/scripts/landing.js")
        copied: dict[str, Path] = {}
        for rel in rel_paths:
            src = REPO_ROOT / rel
            dst = target_dir / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dst)
            copied[rel] = dst
        return copied

    def _run_in_temp_workspace(self, argv: list[str], files_setup=None) -> tuple[int, str, str, list[list[str]], dict[str, str], dict[str, str]]:
        executed_cmds: list[list[str]] = []

        def fake_run(cmd: list[str], *, capture: bool = False) -> str:
            executed_cmds.append(list(cmd))
            if cmd == ["git", "branch", "--show-current"]:
                return "main"
            if cmd == ["git", "status", "--porcelain"]:
                return ""
            return ""

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            copied = self._copy_release_files(tmp_path)
            if files_setup is not None:
                files_setup(tmp_path, copied)
            before = {rel: path.read_bytes() for rel, path in copied.items()}

            stdout_buf = io.StringIO()
            stderr_buf = io.StringIO()
            prev_cwd = Path.cwd()
            try:
                os.chdir(tmp_path)
                with (
                    mock.patch.object(release_script, "_run", side_effect=fake_run),
                    redirect_stdout(stdout_buf),
                    redirect_stderr(stderr_buf),
                ):
                    exit_code = release_script.main(argv)
            finally:
                os.chdir(prev_cwd)

            after = {rel: path.read_bytes() for rel, path in copied.items()}
            return exit_code, stdout_buf.getvalue(), stderr_buf.getvalue(), executed_cmds, before, after

    def test_release_dry_run_does_not_mutate_files_or_checkout_branch(self) -> None:
        exit_code, stdout, stderr, cmds, before, after = self._run_in_temp_workspace(["9.9.9", "--dry-run"])
        self.assertEqual(exit_code, 0, msg=stderr)
        self.assertEqual(
            cmds,
            [
                ["git", "branch", "--show-current"],
                ["git", "status", "--porcelain"],
            ],
        )
        self.assertEqual(after, before)
        for rel in ("Cargo.toml", "website/index.html", "website/scripts/landing.js"):
            self.assertIn(rel, stdout)
        self.assertIn("git add Cargo.toml Cargo.lock website/index.html website/scripts/landing.js", stdout)

    def test_release_non_dry_run_syncs_all_files_and_stages_them(self) -> None:
        exit_code, _stdout, stderr, cmds, before, after = self._run_in_temp_workspace(["9.9.9", "--no-pr"])
        self.assertEqual(exit_code, 0, msg=stderr)
        self.assertEqual(read_cargo_workspace_version(after["Cargo.toml"].decode("utf-8")), "9.9.9")

        # Preserve exact original line endings (LF website files must not turn into CRLF on Windows).
        for rel in ("Cargo.toml", "website/index.html", "website/scripts/landing.js"):
            self.assertEqual(b"\r\n" in after[rel], b"\r\n" in before[rel], msg=f"EOL changed for {rel}")

        index_html = after["website/index.html"].decode("utf-8")
        self.assertEqual(index_html.count("<span data-release-version>v9.9.9</span>"), 3)
        jsonld_match = re.search(
            r'<script\s+type="application/ld\+json"\s*>(.*?)</script>',
            index_html,
            re.DOTALL,
        )
        self.assertIsNotNone(jsonld_match)
        assert jsonld_match is not None
        jsonld_data = json.loads(jsonld_match.group(1))
        self.assertEqual(jsonld_data["softwareVersion"], "9.9.9")

        self.assertIn('version: "v9.9.9",', after["website/scripts/landing.js"].decode("utf-8"))
        self.assertIn(
            ["git", "add", "Cargo.toml", "Cargo.lock", "website/index.html", "website/scripts/landing.js"],
            cmds,
        )

    def test_release_fails_before_writing_if_website_file_is_malformed(self) -> None:
        def corrupt_index(_tmp_path: Path, copied: dict[str, Path]) -> None:
            copied["website/index.html"].write_text("<html><body>broken</body></html>", encoding="utf-8")

        exit_code, _stdout, stderr, cmds, before, after = self._run_in_temp_workspace(
            ["9.9.9", "--no-pr"],
            files_setup=corrupt_index,
        )
        self.assertNotEqual(exit_code, 0)
        self.assertIn("softwareVersion", stderr)
        self.assertEqual(after["Cargo.toml"], before["Cargo.toml"])
        self.assertNotIn(["git", "checkout", "-b", "chore/release-v9.9.9"], cmds)


if __name__ == "__main__":
    unittest.main()
