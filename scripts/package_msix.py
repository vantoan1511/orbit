"""Build and verify an unsigned Windows MSIX package for Orbit.

Uses zero third-party Python dependencies. Stages `orbit.exe`, rendered
`AppxManifest.xml`, `Assets/*.png`, and license notices, invokes Windows SDK
`makeappx.exe`, and verifies the resulting `.msix` archive contents.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from xml.sax.saxutils import escape as xml_escape
import zipfile


REPO_ROOT = Path(__file__).resolve().parents[1]
MSIX_DIR = REPO_ROOT / "packaging" / "windows" / "msix"
MANIFEST_TEMPLATE_PATH = MSIX_DIR / "AppxManifest.xml.in"
STORE_CONFIG_PATH = MSIX_DIR / "store-config.json"
ASSETS_DIR = MSIX_DIR / "assets"

SEMVER_RE = re.compile(r"^v?(\d+)\.(\d+)\.(\d+)(?:-[0-9A-Za-z.-]+)?$")
UNRESOLVED_TOKEN_RE = re.compile(r"\$\{[^}]+\}")
PACKAGED_ASSETS: tuple[str, ...] = (
    "Square44x44Logo.png",
    "StoreLogo.png",
    "Square150x150Logo.png",
    "Wide310x150Logo.png",
    "Square310x310Logo.png",
)


def to_msix_version(semver_str: str) -> str:
    """Convert semver (`Major.Minor.Patch[-pre]`) into Store-valid 4-part `Major.Minor.Patch.0`."""
    match = SEMVER_RE.match(semver_str.strip())
    if not match:
        raise ValueError(f"Invalid semver version for MSIX: {semver_str!r}")
    parts = [int(match.group(i)) for i in (1, 2, 3)]
    for part in parts:
        if part < 0 or part > 65535:
            raise ValueError(f"MSIX version component out of 0..=65535 range: {semver_str!r}")
    return f"{parts[0]}.{parts[1]}.{parts[2]}.0"


def load_store_config(config_path: Path = STORE_CONFIG_PATH) -> dict[str, str]:
    data = json.loads(config_path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"Expected JSON object in {config_path}")
    return {k: str(v) for k, v in data.items()}


def render_appx_manifest(
    version: str,
    *,
    display_name: str | None = None,
    identity_name: str | None = None,
    publisher: str | None = None,
    publisher_display_name: str | None = None,
    template_path: Path = MANIFEST_TEMPLATE_PATH,
    config_path: Path = STORE_CONFIG_PATH,
) -> str:
    """Render and validate `AppxManifest.xml` from the parameterized template."""
    config = load_store_config(config_path)
    msix_version = to_msix_version(version)
    resolved_app_display = (display_name or "").strip() or config.get("displayName", "Orbit")
    resolved_identity = (identity_name or "").strip() or config["identityName"]
    resolved_publisher = (publisher or "").strip() or config["publisher"]
    resolved_display = (publisher_display_name or "").strip() or config["publisherDisplayName"]

    replacements = {
        "${DISPLAY_NAME}": xml_escape(resolved_app_display, {'"': "&quot;"}),
        "${IDENTITY_NAME}": xml_escape(resolved_identity, {'"': "&quot;"}),
        "${PUBLISHER}": xml_escape(resolved_publisher, {'"': "&quot;"}),
        "${PUBLISHER_DISPLAY_NAME}": xml_escape(resolved_display, {'"': "&quot;"}),
        "${MSIX_VERSION}": xml_escape(msix_version, {'"': "&quot;"}),
    }

    rendered = template_path.read_text(encoding="utf-8")
    for token, value in replacements.items():
        rendered = rendered.replace(token, value)

    unresolved = UNRESOLVED_TOKEN_RE.findall(rendered)
    if unresolved:
        raise ValueError(f"Unresolved template tokens in AppxManifest.xml: {unresolved}")

    # Parse to confirm well-formed XML and verify required Store constraints.
    root = ET.fromstring(rendered)
    if "AppExecutionAlias" in rendered:
        raise ValueError("AppExecutionAlias must not be declared in Orbit AppxManifest.xml")
    if "runFullTrust" not in rendered:
        raise ValueError("runFullTrust capability is required in Orbit AppxManifest.xml")
    ns = {"m": "http://schemas.microsoft.com/appx/manifest/foundation/windows10"}
    identity_el = root.find("m:Identity", ns)
    if identity_el is None or identity_el.attrib.get("Version") != msix_version:
        raise ValueError("Rendered AppxManifest.xml Identity Version mismatch")
    return rendered


def find_makeappx() -> str | None:
    """Locate Windows SDK `makeappx.exe` on PATH or under Windows Kits."""
    on_path = shutil.which("makeappx") or shutil.which("makeappx.exe")
    if on_path:
        return on_path
    kits_root = Path(r"C:\Program Files (x86)\Windows Kits\10\bin")
    if not kits_root.is_dir():
        return None
    candidates = sorted(kits_root.glob("*/x64/makeappx.exe"), reverse=True)
    return str(candidates[0]) if candidates else None


def verify_msix_archive(msix_path: Path) -> list[str]:
    """Verify the generated `.msix` zip contains required manifest, binary, and assets."""
    if not msix_path.is_file() or msix_path.stat().st_size == 0:
        raise ValueError(f"MSIX output is missing or empty: {msix_path}")
    with zipfile.ZipFile(msix_path, "r") as zf:
        names = zf.namelist()
    normalized = {name.replace("\\", "/") for name in names}
    required = {"AppxManifest.xml", "orbit.exe", *(f"Assets/{a}" for a in PACKAGED_ASSETS)}
    missing = sorted(required - normalized)
    if missing:
        raise ValueError(f"MSIX archive is missing required entries: {missing}")
    return names


def package_msix(
    version: str,
    binary_path: Path,
    output_path: Path,
    *,
    display_name: str | None = None,
    identity_name: str | None = None,
    publisher: str | None = None,
    publisher_display_name: str | None = None,
    assets_dir: Path = ASSETS_DIR,
    makeappx_path: str | None = None,
) -> Path:
    if not binary_path.is_file() or binary_path.stat().st_size == 0:
        raise FileNotFoundError(f"Orbit binary is missing or empty: {binary_path}")

    tool = makeappx_path or find_makeappx()
    if not tool:
        raise RuntimeError(
            "makeappx.exe not found. Install the Windows 10/11 SDK or add makeappx.exe to PATH."
        )

    manifest_xml = render_appx_manifest(
        version,
        display_name=display_name,
        identity_name=identity_name,
        publisher=publisher,
        publisher_display_name=publisher_display_name,
    )

    output_path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="orbit_msix_stage_") as tmp:
        stage_dir = Path(tmp)
        (stage_dir / "AppxManifest.xml").write_text(manifest_xml, encoding="utf-8")
        shutil.copy2(binary_path, stage_dir / "orbit.exe")

        stage_assets = stage_dir / "Assets"
        stage_assets.mkdir()
        for asset_name in PACKAGED_ASSETS:
            src = assets_dir / asset_name
            if not src.is_file():
                raise FileNotFoundError(f"Required MSIX asset missing: {src}")
            shutil.copy2(src, stage_assets / asset_name)

        for notice in ("LICENSE", "THIRD_PARTY_LICENSES.txt"):
            src = REPO_ROOT / notice
            if src.is_file():
                shutil.copy2(src, stage_dir / notice)

        if output_path.exists():
            output_path.unlink()

        result = subprocess.run(
            [tool, "pack", "/o", "/d", str(stage_dir), "/p", str(output_path)],
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode != 0:
            raise RuntimeError(
                f"makeappx.exe failed (exit {result.returncode}):\n"
                f"STDOUT:\n{result.stdout}\nSTDERR:\n{result.stderr}"
            )

    verify_msix_archive(output_path)
    return output_path


def _parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Package Orbit as an unsigned Windows MSIX.")
    parser.add_argument("--version", required=True, help="Semver version (e.g. 1.2.0)")
    parser.add_argument("--binary", required=True, type=Path, help="Path to orbit.exe")
    parser.add_argument("--output", required=True, type=Path, help="Destination .msix path")
    parser.add_argument("--display-name", default=None, help="Override Package Properties DisplayName")
    parser.add_argument("--identity-name", default=None, help="Override Package Identity Name")
    parser.add_argument("--publisher", default=None, help="Override Package Identity Publisher")
    parser.add_argument(
        "--publisher-display-name",
        default=None,
        help="Override PublisherDisplayName",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(argv)
    try:
        out = package_msix(
            args.version,
            args.binary,
            args.output,
            display_name=args.display_name,
            identity_name=args.identity_name,
            publisher=args.publisher,
            publisher_display_name=args.publisher_display_name,
        )
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1
    print(f"Packaged and verified MSIX: {out} ({out.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
