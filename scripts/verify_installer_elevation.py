#!/usr/bin/env python3
"""Verify that a Windows NSIS installer requests elevation-free 'asInvoker' execution."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
import sys

# Ensure repo root is importable when executed directly as `python scripts/verify_installer_elevation.py`
_REPO_ROOT = Path(__file__).resolve().parent.parent
if str(_REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(_REPO_ROOT))

from scripts.lib.installer_manifest import (  # noqa: E402
    InstallerExecutionLevel,
    extract_manifest_xml,
    parse_installer_execution_level,
)

GOTCHAS_DOC = ".agents/references/gotchas/updater-backward-compat.md"


@dataclass(frozen=True)
class VerificationResult:
    ok: bool
    level: InstallerExecutionLevel
    message: str


def verify_installer_file(installer_path: str | Path) -> VerificationResult:
    path = Path(installer_path)
    if not path.is_file():
        return VerificationResult(
            ok=False,
            level="unknown",
            message=f"Installer file not found at: {path}",
        )

    manifest_xml = extract_manifest_xml(path.read_bytes())
    if not manifest_xml:
        return VerificationResult(
            ok=False,
            level="unknown",
            message=(
                f"Failed to find embedded application manifest in {path}. "
                "Ensure the binary is a valid Windows PE executable."
            ),
        )

    level = parse_installer_execution_level(manifest_xml)
    if level != "asInvoker":
        return VerificationResult(
            ok=False,
            level=level,
            message=(
                f"Forbidden installer requestedExecutionLevel '{level}' in {path}.\n"
                "The NSIS installer must have requestedExecutionLevel 'asInvoker' "
                "(configured via `RequestExecutionLevel user` in packaging/windows/nsis/installer.nsi).\n"
                "Legacy Orbit clients (<= 0.17.0) invoke updates via CreateProcess which cannot handle "
                "elevation prompts (fails with OS error 740).\n"
                f"See: {GOTCHAS_DOC}"
            ),
        )

    return VerificationResult(
        ok=True,
        level=level,
        message=f"Verified installer {path.name} has requestedExecutionLevel 'asInvoker' (elevation-free).",
    )


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    if not args:
        print("Usage: python scripts/verify_installer_elevation.py <path-to-installer.exe>", file=sys.stderr)
        return 1

    result = verify_installer_file(Path(args[0]).resolve())
    if not result.ok:
        print(f"[ERROR] Verification failed: {result.message}", file=sys.stderr)
        return 1

    print(f"[PASS] {result.message}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
