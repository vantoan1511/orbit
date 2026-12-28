"""Unit tests for Python release helpers and Cargo-only version management."""

import unittest

from scripts.lib.release_helpers import (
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
)


SAMPLE_CARGO_TOML = """[workspace]
members = ["crates/orbit-core", "src-gpui"]
resolver = "2"

[workspace.package]
version = "0.21.0"
edition = "2024"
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


if __name__ == "__main__":
    unittest.main()
