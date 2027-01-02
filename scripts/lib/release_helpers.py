#!/usr/bin/env python3
"""SemVer, Cargo.toml version management, tag resolution, and release notes helpers."""

from __future__ import annotations

from dataclasses import dataclass
import json
from pathlib import Path
import re
import subprocess
import sys
from typing import Iterable, Optional

SEMVER_REGEX = re.compile(r"^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$")
NUMERIC_ID_REGEX = re.compile(r"^\d+$")
SECTION_HEADER_REGEX = re.compile(r"^\[.+\]$")
VERSION_LINE_REGEX = re.compile(r'^(\s*version\s*=\s*")([^"]+)(".*)$')
JSONLD_SOFTWARE_VERSION_REGEX = re.compile(r'("softwareVersion"\s*:\s*")([^"]+)(")')
HTML_RELEASE_VERSION_SPAN_REGEX = re.compile(r'(<span\b[^>]*\bdata-release-version\b[^>]*>)([^<]+)(</span>)')
LANDING_JS_CURRENT_RELEASE_VERSION_REGEX = re.compile(
    r'(var\s+currentRelease\s*=\s*\{\s*version\s*:\s*")([^"]+)(")'
)
COMMIT_PREFIX_REGEX = re.compile(r"^([a-zA-Z]+)(?:\([^)]*\))?!?:\s*")
PR_SUFFIX_REGEX = re.compile(r"\s*\(#(\d+)\)\s*$")
RELEASE_COMMIT_REGEX = re.compile(r"^chore(?:\([^)]*\))?:\s*release\s+v?\d+\.\d+\.\d+", re.IGNORECASE)

RELEASE_STAGED_FILES: tuple[str, ...] = (
    "Cargo.toml",
    "Cargo.lock",
    "website/index.html",
    "website/scripts/landing.js",
)

RELEASE_CATEGORY_ORDER = (
    "🚀 Features",
    "🐛 Bug Fixes",
    "📚 Documentation",
    "🛠 Maintenance & Refactoring",
    "🧰 Other Changes",
)

CATEGORY_PREFIX_RULES: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("🚀 Features", ("feat", "feature", "enhancement")),
    ("🐛 Bug Fixes", ("fix", "bug", "bugfix")),
    ("📚 Documentation", ("docs", "doc", "documentation")),
    ("🛠 Maintenance & Refactoring", ("chore", "refactor", "perf", "ci", "build", "test", "style")),
)


@dataclass(frozen=True)
class SemVer:
    major: int
    minor: int
    patch: int
    prerelease: Optional[str] = None


@dataclass(frozen=True)
class ReleaseArgs:
    help: bool
    dry_run: bool
    skip_pr: bool
    direct: bool
    tag: bool
    base_branch: Optional[str]
    target_version_arg: Optional[str]


def parse_semver(version_str: str) -> Optional[SemVer]:
    if not isinstance(version_str, str):
        return None
    match = SEMVER_REGEX.match(version_str.strip())
    if not match:
        return None
    return SemVer(
        major=int(match.group(1)),
        minor=int(match.group(2)),
        patch=int(match.group(3)),
        prerelease=match.group(4) or None,
    )


def _compare_prerelease(pre_a: Optional[str], pre_b: Optional[str]) -> int:
    if pre_a == pre_b:
        return 0
    if not pre_a:
        return 1
    if not pre_b:
        return -1

    parts_a = pre_a.split(".")
    parts_b = pre_b.split(".")
    for i in range(max(len(parts_a), len(parts_b))):
        if i >= len(parts_a):
            return -1
        if i >= len(parts_b):
            return 1
        a, b = parts_a[i], parts_b[i]
        a_num = bool(NUMERIC_ID_REGEX.match(a))
        b_num = bool(NUMERIC_ID_REGEX.match(b))
        if a_num and b_num:
            diff = int(a) - int(b)
            if diff != 0:
                return -1 if diff < 0 else 1
        elif a_num:
            return -1
        elif b_num:
            return 1
        elif a != b:
            return -1 if a < b else 1
    return 0


def compare_semver(a: str, b: str) -> int:
    parsed_a = parse_semver(a)
    parsed_b = parse_semver(b)
    if not parsed_a:
        raise ValueError(f'Invalid semver string: "{a}"')
    if not parsed_b:
        raise ValueError(f'Invalid semver string: "{b}"')

    for lhs, rhs in (
        (parsed_a.major, parsed_b.major),
        (parsed_a.minor, parsed_b.minor),
        (parsed_a.patch, parsed_b.patch),
    ):
        if lhs != rhs:
            return -1 if lhs < rhs else 1
    return _compare_prerelease(parsed_a.prerelease, parsed_b.prerelease)


def compute_make_latest(
    target_version: str,
    existing_tags: Iterable[str] = (),
    override: str = "auto",
) -> dict[str, object]:
    parsed_target = parse_semver(target_version)
    if not parsed_target:
        raise ValueError(f'Invalid target semver version: "{target_version}"')

    is_prerelease = bool(parsed_target.prerelease)
    if override in ("true", "false"):
        return {"make_latest": override, "is_prerelease": is_prerelease}

    if is_prerelease:
        return {"make_latest": "false", "is_prerelease": True}

    for tag in existing_tags:
        parsed_tag = parse_semver(tag)
        if not parsed_tag or parsed_tag.prerelease:
            continue
        if compare_semver(tag, target_version) > 0:
            return {"make_latest": "false", "is_prerelease": False}

    return {"make_latest": "true", "is_prerelease": False}


def read_cargo_workspace_version(content: str) -> str:
    in_target_section = False
    for line in content.splitlines():
        trimmed = line.strip()
        if SECTION_HEADER_REGEX.match(trimmed):
            in_target_section = trimmed in ("[workspace.package]", "[package]")
            continue
        if in_target_section:
            match = VERSION_LINE_REGEX.match(line)
            if match:
                return match.group(2)
    raise ValueError(
        'Could not find literal `version = "..."` inside [workspace.package] or [package] in Cargo manifest.'
    )


def update_cargo_manifest_version(content: str, new_version: str) -> str:
    lines = content.splitlines(keepends=True)
    in_target_section = False
    updated = False

    for idx, line in enumerate(lines):
        trimmed = line.strip()
        if SECTION_HEADER_REGEX.match(trimmed):
            in_target_section = trimmed in ("[workspace.package]", "[package]")
            continue
        if in_target_section:
            line_no_eol = line.rstrip("\r\n")
            eol = line[len(line_no_eol) :]
            match = VERSION_LINE_REGEX.match(line_no_eol)
            if match:
                lines[idx] = f"{match.group(1)}{new_version}{match.group(3)}{eol}"
                updated = True
                break

    if not updated:
        raise ValueError(
            'Could not find literal `version = "..."` inside [workspace.package] or [package] in Cargo manifest.'
        )
    return "".join(lines)


def _normalize_semver_version(new_version: str) -> str:
    if not isinstance(new_version, str) or not parse_semver(new_version):
        raise ValueError(f'Invalid semver version string: "{new_version}"')
    return new_version.strip().removeprefix("v")


def update_website_index_version(content: str, new_version: str) -> str:
    bare_version = _normalize_semver_version(new_version)
    updated, jsonld_count = JSONLD_SOFTWARE_VERSION_REGEX.subn(
        rf"\g<1>{bare_version}\g<3>",
        content,
    )
    if jsonld_count != 1:
        raise ValueError(
            f'Expected exactly 1 JSON-LD "softwareVersion" entry in website/index.html, found {jsonld_count}.'
        )
    updated, span_count = HTML_RELEASE_VERSION_SPAN_REGEX.subn(
        rf"\g<1>v{bare_version}\g<3>",
        updated,
    )
    if span_count < 1:
        raise ValueError(
            "Expected at least 1 <span data-release-version> element in website/index.html, found 0."
        )
    return updated


def update_landing_js_version(content: str, new_version: str) -> str:
    bare_version = _normalize_semver_version(new_version)
    updated, count = LANDING_JS_CURRENT_RELEASE_VERSION_REGEX.subn(
        rf"\g<1>v{bare_version}\g<3>",
        content,
    )
    if count != 1:
        raise ValueError(
            f"Expected exactly 1 `var currentRelease = {{ version: ... }}` entry in website/scripts/landing.js, found {count}."
        )
    return updated


def parse_release_args(args: list[str]) -> ReleaseArgs:
    help_flag = False
    dry_run = False
    skip_pr = False
    direct = False
    tag = False
    base_branch: Optional[str] = None
    target_version_arg: Optional[str] = None

    i = 0
    while i < len(args):
        arg = args[i]
        if arg in ("--help", "-h"):
            help_flag = True
        elif arg == "--dry-run":
            dry_run = True
        elif arg == "--no-pr":
            skip_pr = True
        elif arg == "--direct":
            direct = True
        elif arg == "--tag":
            tag = True
        elif arg == "--base":
            if i + 1 >= len(args) or args[i + 1].startswith("-"):
                raise ValueError("Missing value for --base <branch> option.")
            base_branch = args[i + 1]
            i += 1
        elif arg.startswith("--base="):
            value = arg[len("--base=") :].strip()
            if not value:
                raise ValueError("Missing value for --base=<branch> option.")
            base_branch = value
        elif arg.startswith("-"):
            raise ValueError(f"Unknown option: {arg}")
        elif target_version_arg is None:
            target_version_arg = arg
        else:
            raise ValueError(f"Unexpected extra argument: {arg}")
        i += 1

    if tag and not direct and not skip_pr:
        raise ValueError("--tag can only be used together with --direct or --no-pr.")

    return ReleaseArgs(
        help=help_flag,
        dry_run=dry_run,
        skip_pr=skip_pr,
        direct=direct,
        tag=tag,
        base_branch=base_branch,
        target_version_arg=target_version_arg,
    )


def resolve_base_branch(explicit_base: Optional[str], current_branch: str, *, direct: bool) -> str:
    trimmed_explicit = explicit_base.strip() if isinstance(explicit_base, str) else ""
    trimmed_current = current_branch.strip() if isinstance(current_branch, str) else ""

    if direct:
        if not trimmed_current:
            raise ValueError(
                "Cannot use --direct from a detached HEAD. Check out a release/* or hotfix/* branch first."
            )
        if trimmed_current in ("main", "master"):
            raise ValueError(
                f'Refusing --direct release on protected branch "{trimmed_current}". '
                "Use PR mode or check out a release/* or hotfix/* branch."
            )
        return trimmed_current

    if trimmed_explicit:
        return trimmed_explicit

    if not trimmed_current:
        raise ValueError(
            "Cannot determine base branch from detached HEAD. Pass --base <branch> or check out a branch."
        )
    return trimmed_current


def build_pr_branch_name(target_version: str) -> str:
    return f"chore/release-v{target_version}"


def build_pr_body(target_version: str, current_version: str, base_branch: str) -> str:
    return f"""## Summary

Release preparation for Orbit **v{target_version}**.

## Changes

- Bumps version from `{current_version}` to `{target_version}` in `Cargo.toml`, `website/index.html`, and `website/scripts/landing.js`.
- Synchronizes `Cargo.lock` via `cargo update --workspace`.
- Verified Rust workspace build and tests via `cargo check --workspace --tests`.

## Automated Release Process

Upon merging this PR into `{base_branch}`:
1. The GitHub Actions `Release` workflow will build the native Windows GPUI binary and NSIS installer (`orbit-native-{target_version}-windows-x64-setup.exe`), and `Release Optional OS Artifacts` will attach macOS installers (`orbit-{target_version}-macos-arm64.dmg` and `orbit-{target_version}-macos-x64.dmg`) and the Linux binary.
2. Installer elevation level (`asInvoker`) will be verified automatically.
3. Git tag `v{target_version}`, `SHA256SUMS.txt`, and GitHub Release notes will be published (with automatic semver `make_latest` gating).
4. Automated WinGet and Homebrew Cask publishing workflows will be dispatched (skipped automatically for prereleases or older hotfix versions).
"""


def _pick_highest_tag_below(
    target_version: str,
    target_is_prerelease: bool,
    tags: Iterable[str],
) -> Optional[str]:
    best_tag: Optional[str] = None
    for raw_tag in tags:
        tag = raw_tag.strip() if isinstance(raw_tag, str) else ""
        if not tag:
            continue
        parsed_tag = parse_semver(tag)
        if not parsed_tag:
            continue
        if not target_is_prerelease and parsed_tag.prerelease:
            continue
        if compare_semver(tag, target_version) >= 0:
            continue
        if best_tag is None or compare_semver(tag, best_tag) > 0:
            best_tag = tag
    return best_tag


def resolve_previous_tag(
    target_version: str,
    merged_tags: Iterable[str] = (),
    all_tags: Iterable[str] = (),
) -> Optional[str]:
    parsed_target = parse_semver(target_version)
    if not parsed_target:
        raise ValueError(f'Invalid target semver version: "{target_version}"')
    is_pre = bool(parsed_target.prerelease)
    return _pick_highest_tag_below(target_version, is_pre, merged_tags) or _pick_highest_tag_below(
        target_version, is_pre, all_tags
    )


def has_whats_changed_section(body: Optional[str]) -> bool:
    if not isinstance(body, str) or not body.strip():
        return False
    lines = body.splitlines()
    heading_idx = next(
        (i for i, line in enumerate(lines) if re.match(r"^##\s+What's Changed\s*$", line.strip(), re.IGNORECASE)),
        -1,
    )
    if heading_idx == -1:
        return False

    for line in lines[heading_idx + 1 :]:
        trimmed = line.strip()
        if not trimmed:
            continue
        if re.match(r"^\*\*Full Changelog\*\*:", trimmed, re.IGNORECASE):
            break
        if re.match(r"^[*-]\s+\S", trimmed):
            return True
    return False


def categorize_commit_prefix(subject: str) -> str:
    if not isinstance(subject, str):
        return "🧰 Other Changes"
    match = COMMIT_PREFIX_REGEX.match(subject.strip())
    if not match:
        return "🧰 Other Changes"
    commit_type = match.group(1).lower()
    for category, prefixes in CATEGORY_PREFIX_RULES:
        if any(commit_type == p or commit_type.startswith(p) for p in prefixes):
            return category
    return "🧰 Other Changes"


def parse_git_log_lines(stdout: str) -> list[dict[str, str]]:
    if not isinstance(stdout, str) or not stdout.strip():
        return []
    entries: list[dict[str, str]] = []
    for raw_line in stdout.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        parts = line.split("\t")
        sha = parts[0].strip() if len(parts) > 0 else ""
        author = parts[1].strip() if len(parts) > 1 else ""
        subject = "\t".join(parts[2:]).strip() if len(parts) > 2 else ""
        if not subject:
            continue
        entries.append({"sha": sha, "author": author, "subject": subject})
    return entries


def parse_commit_entry(entry: dict[str, str]) -> dict[str, object]:
    sha = entry.get("sha", "").strip()
    subject = entry.get("subject", "").strip()
    author = entry.get("author", "").strip() or "unknown"

    pr_match = PR_SUFFIX_REGEX.search(subject)
    pr_number = int(pr_match.group(1)) if pr_match else None
    clean_subject = subject[: pr_match.start()].strip() if pr_match else subject
    category = categorize_commit_prefix(clean_subject)
    is_release_commit = bool(RELEASE_COMMIT_REGEX.match(clean_subject))

    return {
        "sha": sha,
        "subject": subject,
        "clean_subject": clean_subject,
        "author": author,
        "pr_number": pr_number,
        "category": category,
        "is_release_commit": is_release_commit,
    }


def build_fallback_release_notes(
    *,
    target_tag: str,
    previous_tag: Optional[str],
    repository: str,
    commits: Iterable[dict[str, str]],
    include_release_commit: bool = False,
) -> str:
    grouped: dict[str, list[str]] = {category: [] for category in RELEASE_CATEGORY_ORDER}

    for raw_commit in commits:
        parsed = parse_commit_entry(raw_commit)
        clean_subject = str(parsed["clean_subject"])
        if not clean_subject:
            continue
        if not include_release_commit and bool(parsed["is_release_commit"]):
            continue

        category = str(parsed["category"])
        bucket = grouped.get(category, grouped["🧰 Other Changes"])
        sha = str(parsed["sha"])
        short_sha = sha[:7] if sha else ""
        author = str(parsed["author"])
        pr_number = parsed["pr_number"]
        if pr_number is not None:
            line = f"* {clean_subject} by {author} in https://github.com/{repository}/pull/{pr_number}"
        elif short_sha:
            line = f"* {clean_subject} by {author} ({short_sha})"
        else:
            line = f"* {clean_subject} by {author}"
        bucket.append(line)

    sections = ["## What's Changed"]
    has_entries = False
    for category in RELEASE_CATEGORY_ORDER:
        items = grouped[category]
        if not items:
            continue
        has_entries = True
        sections.append(f"### {category}")
        sections.extend(items)

    if not has_entries:
        sections.append("* No notable changes recorded.")

    if previous_tag and repository:
        sections.append("")
        sections.append(
            f"**Full Changelog**: https://github.com/{repository}/compare/{previous_tag}...{target_tag}"
        )

    return "\n".join(sections)


def select_release_notes(generated_notes: Optional[str], fallback_notes: str) -> dict[str, str]:
    if has_whats_changed_section(generated_notes):
        assert generated_notes is not None
        return {"source": "github", "body": generated_notes}
    normalized = fallback_notes if fallback_notes.endswith("\n") else f"{fallback_notes}\n"
    return {"source": "fallback", "body": normalized}


def _git_output(args: list[str]) -> str:
    proc = subprocess.run(["git", *args], capture_output=True, text=True, check=False)
    return proc.stdout if proc.returncode == 0 else ""


def _cli_version(argv: list[str]) -> int:
    cargo_path = Path(argv[0]) if argv else Path("Cargo.toml")
    version = read_cargo_workspace_version(cargo_path.read_text(encoding="utf-8"))
    print(version)
    return 0


def _cli_meta(argv: list[str]) -> int:
    if not argv:
        print("Usage: release_helpers.py meta <version> [make_latest_override]", file=sys.stderr)
        return 1
    version = argv[0].lstrip("v")
    override = argv[1] if len(argv) > 1 else "auto"
    tags = [t.strip() for t in _git_output(["tag", "-l", "v*"]).splitlines() if t.strip()]
    tag_name = f"v{version}"
    should_release = tag_name not in tags
    meta = compute_make_latest(version, tags, override=override)
    print(
        json.dumps(
            {
                "version": version,
                "tag": tag_name,
                "should_release": should_release,
                "make_latest": meta["make_latest"],
                "is_prerelease": meta["is_prerelease"],
            }
        )
    )
    return 0


def _cli_notes(argv: list[str]) -> int:
    if len(argv) < 3:
        print(
            "Usage: release_helpers.py notes <target_tag> <repository> <output_file> [generated_notes_file]",
            file=sys.stderr,
        )
        return 1
    target_tag, repository, output_file = argv[0], argv[1], Path(argv[2])
    generated_file = Path(argv[3]) if len(argv) > 3 else None
    generated_notes = (
        generated_file.read_text(encoding="utf-8")
        if generated_file and generated_file.is_file()
        else ""
    )

    merged_tags = [t.strip() for t in _git_output(["tag", "--merged", "HEAD", "-l", "v*"]).splitlines() if t.strip()]
    all_tags = [t.strip() for t in _git_output(["tag", "-l", "v*"]).splitlines() if t.strip()]
    previous_tag = resolve_previous_tag(target_tag, merged_tags, all_tags)
    rev_range = f"{previous_tag}..HEAD" if previous_tag else "HEAD"
    log_stdout = _git_output(["log", rev_range, "--no-merges", "--format=%H%x09%an%x09%s"])
    commits = parse_git_log_lines(log_stdout)

    fallback = build_fallback_release_notes(
        target_tag=target_tag,
        previous_tag=previous_tag,
        repository=repository,
        commits=commits,
    )
    selected = select_release_notes(generated_notes, fallback)
    output_file.write_text(selected["body"], encoding="utf-8")
    print(f"Release notes written to {output_file} (source={selected['source']}, previous_tag={previous_tag})")
    return 0


def main(argv: Optional[list[str]] = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    if not args:
        print("Usage: release_helpers.py <version|meta|notes> ...", file=sys.stderr)
        return 1
    cmd, rest = args[0], args[1:]
    if cmd == "version":
        return _cli_version(rest)
    if cmd == "meta":
        return _cli_meta(rest)
    if cmd == "notes":
        return _cli_notes(rest)
    print(f"Unknown subcommand: {cmd}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
