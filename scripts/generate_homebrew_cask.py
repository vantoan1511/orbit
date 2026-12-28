"""Generate the Homebrew Cask definition (`Casks/orbit.rb`) from `SHA256SUMS.txt`.

Zero third-party Python dependencies. Extracts the arm64 and x64 macOS `.dmg`
checksums, validates semver and SHA-256 format, and renders
`packaging/macos/homebrew/orbit.rb.in` with strict placeholder verification.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import sys


REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_TEMPLATE_PATH = REPO_ROOT / "packaging" / "macos" / "homebrew" / "orbit.rb.in"

SEMVER_RE = re.compile(r"^v?(\d+)\.(\d+)\.(\d+)(?:-[0-9A-Za-z.-]+)?$")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
UNRESOLVED_TOKEN_RE = re.compile(r"\$\{[^}]+\}")


def _normalize_version(version: str) -> str:
    stripped = version.strip()
    if not SEMVER_RE.match(stripped):
        raise ValueError(f"Invalid semver version for Homebrew Cask: {version!r}")
    return stripped.lstrip("v")


def _validate_sha256(digest: str, label: str) -> str:
    normalized = digest.strip().lower()
    if not SHA256_RE.match(normalized):
        raise ValueError(f"Invalid SHA-256 digest for {label}: {digest!r}")
    return normalized


def extract_macos_dmg_checksums(checksums_text: str, version: str) -> tuple[str, str]:
    """Parse `SHA256SUMS.txt` and return `(sha256_arm64, sha256_x64)` for `version`."""
    normalized_version = _normalize_version(version)
    arm64_name = f"orbit-{normalized_version}-macos-arm64.dmg"
    x64_name = f"orbit-{normalized_version}-macos-x64.dmg"

    entries: dict[str, str] = {}
    for raw_line in checksums_text.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split(None, 1)
        if len(parts) != 2:
            continue
        digest, raw_name = parts
        name = Path(raw_name.lstrip("*").strip()).name
        if name in (arm64_name, x64_name):
            validated = _validate_sha256(digest, name)
            existing = entries.get(name)
            if existing is not None and existing != validated:
                raise ValueError(
                    f"Conflicting duplicate SHA-256 entries for {name}: {existing} vs {validated}"
                )
            entries[name] = validated

    missing = [name for name in (arm64_name, x64_name) if name not in entries]
    if missing:
        raise ValueError(f"Missing macOS DMG checksums in SHA256SUMS.txt: {missing}")
    return entries[arm64_name], entries[x64_name]


def render_homebrew_cask(
    version: str,
    sha256_arm64: str,
    sha256_x64: str,
    *,
    template_path: Path = DEFAULT_TEMPLATE_PATH,
) -> str:
    """Render and validate `orbit.rb` from the Homebrew Cask template."""
    normalized_version = _normalize_version(version)
    arm_digest = _validate_sha256(sha256_arm64, "arm64")
    x64_digest = _validate_sha256(sha256_x64, "x64")

    replacements = {
        "${VERSION}": normalized_version,
        "${SHA256_ARM64}": arm_digest,
        "${SHA256_X64}": x64_digest,
    }
    rendered = template_path.read_text(encoding="utf-8")
    for token, value in replacements.items():
        rendered = rendered.replace(token, value)

    unresolved = UNRESOLVED_TOKEN_RE.findall(rendered)
    if unresolved:
        raise ValueError(f"Unresolved template tokens in Homebrew Cask: {unresolved}")
    return rendered


def _parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Generate Homebrew Cask orbit.rb from SHA256SUMS.txt.")
    parser.add_argument("--version", required=True, help="Semver version (e.g. 1.3.0)")
    parser.add_argument("--checksums", required=True, type=Path, help="Path to SHA256SUMS.txt")
    parser.add_argument("--output", required=True, type=Path, help="Destination orbit.rb path")
    parser.add_argument("--template", type=Path, default=DEFAULT_TEMPLATE_PATH, help="Cask template path")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(argv)
    try:
        checksums_text = args.checksums.read_text(encoding="utf-8")
        arm_sha, x64_sha = extract_macos_dmg_checksums(checksums_text, args.version)
        rendered = render_homebrew_cask(
            args.version,
            arm_sha,
            x64_sha,
            template_path=args.template,
        )
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(rendered, encoding="utf-8")
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1
    print(f"Generated Homebrew Cask: {args.output} (v{_normalize_version(args.version)})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
