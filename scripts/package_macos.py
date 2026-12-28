"""Build and verify a macOS `.app` bundle and `.dmg` installer for Orbit.

Uses zero third-party Python dependencies. Renders `Info.plist`, assembles
`Orbit.app` with the release binary, `Orbit.icns`, and license notices,
optionally ad-hoc signs with `codesign`, and builds/verifies a UDZO `.dmg`
with `hdiutil`.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import plistlib
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from xml.sax.saxutils import escape as xml_escape


REPO_ROOT = Path(__file__).resolve().parents[1]
MACOS_DIR = REPO_ROOT / "packaging" / "macos"
INFO_PLIST_TEMPLATE_PATH = MACOS_DIR / "Info.plist.in"
DEFAULT_ICON_PATH = MACOS_DIR / "Orbit.icns"

DEFAULT_BUNDLE_IDENTIFIER = "com.vantoan1511.orbit"
DEFAULT_COPYRIGHT = "Copyright © 2026 Toan Nguyen. MIT License."
SUPPORTED_ARCHES: frozenset[str] = frozenset({"arm64", "x64"})

SEMVER_RE = re.compile(r"^v?(\d+)\.(\d+)\.(\d+)(?:-[0-9A-Za-z.-]+)?$")
UNRESOLVED_TOKEN_RE = re.compile(r"\$\{[^}]+\}")

REQUIRED_PLIST_KEYS: tuple[str, ...] = (
    "CFBundleName",
    "CFBundleDisplayName",
    "CFBundleIdentifier",
    "CFBundleShortVersionString",
    "CFBundleVersion",
    "CFBundleExecutable",
    "CFBundleIconFile",
    "CFBundlePackageType",
    "LSMinimumSystemVersion",
    "LSApplicationCategoryType",
    "NSHighResolutionCapable",
    "NSSupportsAutomaticGraphicsSwitching",
    "NSHumanReadableCopyright",
)


def normalize_semver(version: str) -> str:
    """Normalize a semver string by stripping an optional leading `v`."""
    stripped = version.strip()
    if not SEMVER_RE.match(stripped):
        raise ValueError(f"Invalid semver version for macOS packaging: {version!r}")
    return stripped.lstrip("v")


def to_macos_bundle_version(semver_str: str) -> str:
    """Convert semver (`Major.Minor.Patch[-pre]`) into numeric `Major.Minor.Patch`."""
    match = SEMVER_RE.match(semver_str.strip())
    if not match:
        raise ValueError(f"Invalid semver version for macOS bundle: {semver_str!r}")
    return f"{int(match.group(1))}.{int(match.group(2))}.{int(match.group(3))}"


def macos_dmg_filename(version: str, arch: str) -> str:
    """Return the canonical release DMG filename for `version` and `arch`."""
    normalized_version = normalize_semver(version)
    normalized_arch = arch.strip().lower()
    if normalized_arch not in SUPPORTED_ARCHES:
        raise ValueError(f"Unsupported macOS arch {arch!r}; expected one of {sorted(SUPPORTED_ARCHES)}")
    return f"orbit-{normalized_version}-macos-{normalized_arch}.dmg"


def render_info_plist(
    version: str,
    *,
    bundle_identifier: str = DEFAULT_BUNDLE_IDENTIFIER,
    copyright_text: str = DEFAULT_COPYRIGHT,
    template_path: Path = INFO_PLIST_TEMPLATE_PATH,
) -> str:
    """Render and validate `Contents/Info.plist` from `Info.plist.in`."""
    short_version = normalize_semver(version)
    bundle_version = to_macos_bundle_version(version)
    replacements = {
        "${BUNDLE_IDENTIFIER}": xml_escape(bundle_identifier.strip()),
        "${SHORT_VERSION}": xml_escape(short_version),
        "${BUNDLE_VERSION}": xml_escape(bundle_version),
        "${COPYRIGHT}": xml_escape(copyright_text.strip()),
    }

    rendered = template_path.read_text(encoding="utf-8")
    for token, value in replacements.items():
        rendered = rendered.replace(token, value)

    unresolved = UNRESOLVED_TOKEN_RE.findall(rendered)
    if unresolved:
        raise ValueError(f"Unresolved template tokens in Info.plist: {unresolved}")

    parsed = plistlib.loads(rendered.encode("utf-8"))
    if not isinstance(parsed, dict):
        raise ValueError("Rendered Info.plist root must be a dictionary")
    missing = [key for key in REQUIRED_PLIST_KEYS if key not in parsed]
    if missing:
        raise ValueError(f"Rendered Info.plist missing required keys: {missing}")
    return rendered


def assemble_app_bundle(
    version: str,
    binary_path: Path,
    app_path: Path,
    *,
    bundle_identifier: str = DEFAULT_BUNDLE_IDENTIFIER,
    copyright_text: str = DEFAULT_COPYRIGHT,
    icon_path: Path = DEFAULT_ICON_PATH,
    template_path: Path = INFO_PLIST_TEMPLATE_PATH,
    repo_root: Path = REPO_ROOT,
) -> Path:
    """Create `Orbit.app` bundle contents and validate the resulting layout."""
    if not binary_path.is_file() or binary_path.stat().st_size == 0:
        raise FileNotFoundError(f"Orbit binary is missing or empty: {binary_path}")
    if not icon_path.is_file() or icon_path.stat().st_size == 0:
        raise FileNotFoundError(f"Orbit ICNS icon is missing or empty: {icon_path}")

    info_plist = render_info_plist(
        version,
        bundle_identifier=bundle_identifier,
        copyright_text=copyright_text,
        template_path=template_path,
    )

    if app_path.exists():
        if not app_path.is_dir() or app_path.suffix != ".app":
            raise ValueError(f"Refusing to overwrite non-.app path: {app_path}")
        shutil.rmtree(app_path)

    contents_dir = app_path / "Contents"
    macos_bin_dir = contents_dir / "MacOS"
    resources_dir = contents_dir / "Resources"
    macos_bin_dir.mkdir(parents=True, exist_ok=True)
    resources_dir.mkdir(parents=True, exist_ok=True)

    (contents_dir / "Info.plist").write_text(info_plist, encoding="utf-8")

    dest_binary = macos_bin_dir / "orbit"
    shutil.copy2(binary_path, dest_binary)
    mode = dest_binary.stat().st_mode
    dest_binary.chmod(mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

    shutil.copy2(icon_path, resources_dir / "Orbit.icns")

    for notice in ("LICENSE", "THIRD_PARTY_LICENSES.txt"):
        src = repo_root / notice
        if src.is_file():
            shutil.copy2(src, resources_dir / notice)

    verify_app_bundle(app_path)
    return app_path


def verify_app_bundle(app_path: Path) -> None:
    """Verify required `Orbit.app` files exist and `Info.plist` is valid."""
    contents_dir = app_path / "Contents"
    plist_path = contents_dir / "Info.plist"
    binary_path = contents_dir / "MacOS" / "orbit"
    icon_path = contents_dir / "Resources" / "Orbit.icns"

    if not plist_path.is_file():
        raise ValueError(f"App bundle missing Contents/Info.plist: {plist_path}")
    parsed = plistlib.loads(plist_path.read_bytes())
    if not isinstance(parsed, dict):
        raise ValueError(f"Invalid Info.plist root object: {plist_path}")
    missing = [key for key in REQUIRED_PLIST_KEYS if key not in parsed]
    if missing:
        raise ValueError(f"Info.plist missing required keys: {missing}")

    if not binary_path.is_file() or binary_path.stat().st_size == 0:
        raise ValueError(f"App bundle missing or empty executable: {binary_path}")
    if not icon_path.is_file() or icon_path.stat().st_size == 0:
        raise ValueError(f"App bundle missing or empty icon: {icon_path}")


def _run_checked(cmd: list[str], label: str) -> None:
    result = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if result.returncode != 0:
        raise RuntimeError(
            f"{label} failed (exit {result.returncode}):\n"
            f"STDOUT:\n{result.stdout}\nSTDERR:\n{result.stderr}"
        )


def _find_tool(name: str) -> str | None:
    return shutil.which(name)


def sign_and_verify_app(app_path: Path, *, codesign_path: str | None = None) -> None:
    """Ad-hoc sign `Orbit.app` and verify signature integrity."""
    tool = codesign_path or _find_tool("codesign")
    if not tool:
        raise RuntimeError("codesign not found. Run on macOS or pass --skip-sign.")
    _run_checked([tool, "--force", "--deep", "--sign", "-", str(app_path)], "codesign")
    _run_checked([tool, "--verify", "--deep", "--strict", str(app_path)], "codesign --verify")


HDIUTIL_MAX_ATTEMPTS = 3


def _run_hdiutil_create(cmd: list[str]) -> None:
    """Run `hdiutil create`, retrying boundedly on transient macOS Spotlight `Resource busy` errors."""
    for attempt in range(1, HDIUTIL_MAX_ATTEMPTS + 1):
        result = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if result.returncode == 0:
            return
        combined = f"{result.stdout}\n{result.stderr}"
        if "resource busy" in combined.lower() and attempt < HDIUTIL_MAX_ATTEMPTS:
            time.sleep(attempt)
            continue
        raise RuntimeError(
            f"hdiutil create failed (exit {result.returncode}):\n"
            f"STDOUT:\n{result.stdout}\nSTDERR:\n{result.stderr}"
        )


def build_and_verify_dmg(
    app_path: Path,
    output_dmg: Path,
    *,
    volume_name: str = "Orbit",
    hdiutil_path: str | None = None,
) -> Path:
    """Stage `Orbit.app` + `/Applications` symlink into a compressed UDZO `.dmg` and verify it."""
    if output_dmg.suffix.lower() != ".dmg":
        raise ValueError(f"DMG output path must end with '.dmg': {output_dmg}")

    tool = hdiutil_path or _find_tool("hdiutil")
    if not tool:
        raise RuntimeError("hdiutil not found. Run on macOS or pass --app-only.")

    output_dmg.parent.mkdir(parents=True, exist_ok=True)
    if output_dmg.exists():
        output_dmg.unlink()

    with tempfile.TemporaryDirectory(prefix="orbit_dmg_stage_") as tmp:
        stage_dir = Path(tmp)
        shutil.copytree(app_path, stage_dir / app_path.name, symlinks=True)
        (stage_dir / "Applications").symlink_to("/Applications")

        _run_hdiutil_create(
            [
                tool,
                "create",
                "-volname",
                volume_name,
                "-srcfolder",
                str(stage_dir),
                "-ov",
                "-format",
                "UDZO",
                str(output_dmg),
            ],
        )

    _run_checked([tool, "verify", str(output_dmg)], "hdiutil verify")
    if not output_dmg.is_file() or output_dmg.stat().st_size == 0:
        raise RuntimeError(f"DMG output is missing or empty after hdiutil create: {output_dmg}")
    return output_dmg


def package_macos(
    version: str,
    binary_path: Path,
    output_path: Path,
    *,
    bundle_identifier: str = DEFAULT_BUNDLE_IDENTIFIER,
    copyright_text: str = DEFAULT_COPYRIGHT,
    icon_path: Path = DEFAULT_ICON_PATH,
    template_path: Path = INFO_PLIST_TEMPLATE_PATH,
    repo_root: Path = REPO_ROOT,
    skip_sign: bool = False,
    app_only: bool = False,
    codesign_path: str | None = None,
    hdiutil_path: str | None = None,
) -> Path:
    """Assemble `Orbit.app`, optionally ad-hoc sign, and build/verify a `.dmg`."""
    if app_only:
        assemble_app_bundle(
            version,
            binary_path,
            output_path,
            bundle_identifier=bundle_identifier,
            copyright_text=copyright_text,
            icon_path=icon_path,
            template_path=template_path,
            repo_root=repo_root,
        )
        if not skip_sign:
            sign_and_verify_app(output_path, codesign_path=codesign_path)
        return output_path

    with tempfile.TemporaryDirectory(prefix="orbit_app_stage_") as tmp:
        app_path = Path(tmp) / "Orbit.app"
        assemble_app_bundle(
            version,
            binary_path,
            app_path,
            bundle_identifier=bundle_identifier,
            copyright_text=copyright_text,
            icon_path=icon_path,
            template_path=template_path,
            repo_root=repo_root,
        )
        if not skip_sign:
            sign_and_verify_app(app_path, codesign_path=codesign_path)
        return build_and_verify_dmg(app_path, output_path, hdiutil_path=hdiutil_path)


def _parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Package Orbit as a macOS .app bundle and .dmg installer.")
    parser.add_argument("--version", required=True, help="Semver version (e.g. 1.3.0)")
    parser.add_argument("--binary", required=True, type=Path, help="Path to compiled macOS orbit binary")
    parser.add_argument("--output", required=True, type=Path, help="Destination .dmg (or .app with --app-only) path")
    parser.add_argument("--bundle-identifier", default=DEFAULT_BUNDLE_IDENTIFIER, help="CFBundleIdentifier override")
    parser.add_argument("--copyright", default=DEFAULT_COPYRIGHT, help="NSHumanReadableCopyright override")
    parser.add_argument("--icon", type=Path, default=DEFAULT_ICON_PATH, help="Path to Orbit.icns")
    parser.add_argument("--skip-sign", action="store_true", help="Skip ad-hoc codesign step")
    parser.add_argument("--app-only", action="store_true", help="Assemble Orbit.app without creating a .dmg")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(argv)
    try:
        out = package_macos(
            args.version,
            args.binary,
            args.output,
            bundle_identifier=args.bundle_identifier,
            copyright_text=args.copyright,
            icon_path=args.icon,
            skip_sign=args.skip_sign,
            app_only=args.app_only,
        )
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1
    size_label = f"{out.stat().st_size} bytes" if out.is_file() else "bundle directory"
    print(f"Packaged and verified macOS artifact: {out} ({size_label})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
