#!/usr/bin/env python3
"""Prepare an Orbit release by bumping Cargo.toml, syncing Cargo.lock, and opening a release PR."""

from __future__ import annotations

from pathlib import Path
import subprocess
import sys
import tempfile

_REPO_ROOT = Path(__file__).resolve().parent.parent
if str(_REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(_REPO_ROOT))

from scripts.lib.release_helpers import (  # noqa: E402
    build_pr_body,
    build_pr_branch_name,
    parse_release_args,
    parse_semver,
    read_cargo_workspace_version,
    resolve_base_branch,
    update_cargo_manifest_version,
)


def _run(cmd: list[str], *, capture: bool = False) -> str:
    if not capture:
        print(f"> {' '.join(cmd)}")
    proc = subprocess.run(cmd, capture_output=capture, text=True, check=True)
    return proc.stdout.strip() if capture else ""


def _print_help() -> None:
    print(
        """
Usage: python scripts/release.py [version] [options]

Arguments:
  [version]           Target semver version (e.g. 0.22.0 or v0.22.0). If omitted, bumps current patch.

Options:
  --base <branch>     Target base branch for PR creation (default: current checked-out branch).
  --direct            Commit and push directly on the current release/* or hotfix/* branch (refuses main/master).
  --tag               Create and push git tag v<version> (requires --direct or --no-pr).
  --no-pr             Skip creating a GitHub Pull Request.
  --dry-run           Preview changes and commands without committing, pushing, or creating PR.
  -h, --help          Display this help message.
"""
    )


def main(argv: list[str] | None = None) -> int:
    try:
        cli = parse_release_args(sys.argv[1:] if argv is None else argv)
    except ValueError as err:
        print(f"Error: {err}", file=sys.stderr)
        return 1

    if cli.help:
        _print_help()
        return 0

    current_branch = _run(["git", "branch", "--show-current"], capture=True)
    try:
        base_branch = resolve_base_branch(cli.base_branch, current_branch, direct=cli.direct)
    except ValueError as err:
        print(f"Error: {err}", file=sys.stderr)
        return 1

    cargo_toml = Path("Cargo.toml")
    current_version = read_cargo_workspace_version(cargo_toml.read_text(encoding="utf-8"))
    target_version = cli.target_version_arg

    if not target_version:
        parsed = parse_semver(current_version)
        if not parsed:
            print(
                f"Current version ({current_version}) is not standard semver. "
                "Please provide a version: python scripts/release.py <version>",
                file=sys.stderr,
            )
            return 1
        target_version = f"{parsed.major}.{parsed.minor}.{parsed.patch + 1}"
        print(f"No version specified. Auto-bumping patch version from {current_version} to {target_version}")

    target_version = target_version.lstrip("v")
    if not parse_semver(target_version):
        print(f'Error: Invalid semver version string: "{target_version}"', file=sys.stderr)
        return 1

    print(f"\n=== Preparing Orbit Release v{target_version}{' (DRY RUN)' if cli.dry_run else ''} ===\n")

    branch_name = base_branch if cli.direct else build_pr_branch_name(target_version)
    commit_msg = f"chore: release v{target_version}"
    pr_body = build_pr_body(target_version, current_version, base_branch)
    tag_name = f"v{target_version}"

    if _run(["git", "status", "--porcelain"], capture=True):
        print(
            "Error: Git working tree has uncommitted changes. Please stash or commit them before releasing.",
            file=sys.stderr,
        )
        return 1

    if cli.direct:
        print(f"1. Using current branch {branch_name} (--direct mode)...")
    else:
        print(f"1. Checking out PR prep branch {branch_name} (base: {base_branch})...")
        checkout_cmd = (
            ["git", "checkout", "-b", branch_name, base_branch]
            if cli.base_branch and base_branch != current_branch
            else ["git", "checkout", "-b", branch_name]
        )
        try:
            _run(checkout_cmd)
        except subprocess.CalledProcessError:
            print(f"Branch {branch_name} might already exist, checking out...")
            _run(["git", "checkout", branch_name])

    print(f"\n2. Updating version numbers to {target_version}...")
    updated_cargo = update_cargo_manifest_version(cargo_toml.read_text(encoding="utf-8"), target_version)
    cargo_toml.write_text(updated_cargo, encoding="utf-8")
    print("Updated Cargo.toml")

    print("\n3. Updating Cargo.lock...")
    _run(["cargo", "update", "--workspace"])

    print("\n4. Running workspace check...")
    _run(["cargo", "check", "--workspace", "--tests", "--quiet"])

    if cli.dry_run:
        print("\n[DRY RUN] Skipping git commit, push, tag, and PR creation.")
        print("[DRY RUN] Would execute:")
        print("  git add Cargo.toml Cargo.lock")
        print(f'  git commit -m "{commit_msg}"')
        print(f"  git push origin {branch_name}")
        if cli.tag:
            print(f"  git tag {tag_name}")
            print(f"  git push origin {tag_name}")
        if not cli.direct and not cli.skip_pr:
            print(
                f'  gh pr create --title "{commit_msg}" --base {base_branch} --head {branch_name} --label chore --body-file <tmp>'
            )
        print(f"\nDry run completed for v{target_version}!")
        return 0

    print("\n5. Staging modified release files and committing...")
    _run(["git", "add", "Cargo.toml", "Cargo.lock"])
    _run(["git", "commit", "-m", commit_msg])

    print(f"\n6. Pushing branch {branch_name} to origin...")
    _run(["git", "push", "origin", branch_name])

    if cli.tag:
        print(f"\n7. Creating and pushing tag {tag_name}...")
        _run(["git", "tag", tag_name])
        _run(["git", "push", "origin", tag_name])

    if cli.direct or cli.skip_pr:
        if cli.skip_pr:
            print("\nSkipping GitHub Pull Request creation (--no-pr flag set).")
        print(f"\nRelease v{target_version} prepared and pushed successfully!")
        return 0

    print(f"\n7. Creating GitHub Pull Request (base: {base_branch})...")
    with tempfile.NamedTemporaryFile("w", suffix=".md", encoding="utf-8", delete=False) as tmp:
        tmp.write(pr_body)
        body_file = Path(tmp.name)

    try:
        try:
            _run(
                [
                    "gh",
                    "pr",
                    "create",
                    "--title",
                    commit_msg,
                    "--base",
                    base_branch,
                    "--head",
                    branch_name,
                    "--label",
                    "chore",
                    "--body-file",
                    str(body_file),
                ]
            )
        except subprocess.CalledProcessError:
            print("Retrying PR creation without labels...")
            try:
                _run(
                    [
                        "gh",
                        "pr",
                        "create",
                        "--title",
                        commit_msg,
                        "--base",
                        base_branch,
                        "--head",
                        branch_name,
                        "--body-file",
                        str(body_file),
                    ]
                )
            except subprocess.CalledProcessError:
                print(
                    "\nWarning: Failed to create PR automatically via gh cli. You can create it manually on GitHub.",
                    file=sys.stderr,
                )
    finally:
        body_file.unlink(missing_ok=True)

    print(f"\nRelease v{target_version} prepared and PR opened successfully!")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
