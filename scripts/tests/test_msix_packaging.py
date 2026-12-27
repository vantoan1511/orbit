"""Contract tests for Orbit Microsoft Store MSIX packaging assets and tooling."""

from __future__ import annotations

import json
from pathlib import Path
import struct
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET


REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT / "scripts"))

import generate_msix_assets  # noqa: E402
import package_msix  # noqa: E402


MSIX_DIR = REPO_ROOT / "packaging" / "windows" / "msix"
ASSETS_DIR = MSIX_DIR / "assets"
PRIVACY_MD = REPO_ROOT / "PRIVACY.md"
STORE_LISTING_MD = MSIX_DIR / "STORE_LISTING.md"
STORE_CONFIG = MSIX_DIR / "store-config.json"
MANIFEST_TEMPLATE = MSIX_DIR / "AppxManifest.xml.in"
MAKEAPPX_PATH = package_msix.find_makeappx()


def _read_png_dimensions(path: Path) -> tuple[int, int]:
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise AssertionError(f"{path} is not a valid PNG file")
    width, height = struct.unpack(">II", data[16:24])
    return width, height


class TestMsixPackaging(unittest.TestCase):
    def test_msix_files_privacy_policy_and_assets_exist_with_exact_dimensions(self) -> None:
        self.assertTrue(PRIVACY_MD.is_file(), "PRIVACY.md must exist at repo root")
        self.assertTrue(STORE_LISTING_MD.is_file(), "STORE_LISTING.md must exist")
        self.assertTrue(STORE_CONFIG.is_file(), "store-config.json must exist")
        self.assertTrue(MANIFEST_TEMPLATE.is_file(), "AppxManifest.xml.in must exist")

        config = json.loads(STORE_CONFIG.read_text(encoding="utf-8"))
        for key in ("identityName", "publisher", "publisherDisplayName", "privacyPolicyUrl"):
            self.assertIn(key, config, f"Missing '{key}' in store-config.json")
            self.assertTrue(config[key], f"'{key}' must be non-empty in store-config.json")

        for filename, expected_w, expected_h in generate_msix_assets.ASSET_SPECS:
            asset_path = ASSETS_DIR / filename
            self.assertTrue(asset_path.is_file(), f"Missing MSIX asset: {asset_path}")
            self.assertEqual(
                _read_png_dimensions(asset_path),
                (expected_w, expected_h),
                f"Unexpected dimensions for {filename}",
            )

    def test_to_msix_version_normalizes_and_validates_bounds(self) -> None:
        self.assertEqual(package_msix.to_msix_version("1.2.1"), "1.2.1.0")
        self.assertEqual(package_msix.to_msix_version("v1.2.1-beta.1"), "1.2.1.0")
        self.assertEqual(package_msix.to_msix_version("0.0.0"), "0.0.0.0")
        self.assertEqual(package_msix.to_msix_version("65535.1.2"), "65535.1.2.0")

        for invalid in ("invalid", "1.2", "70000.0.0", "1.2.70000", ""):
            with self.assertRaises(ValueError, msg=f"Expected ValueError for {invalid!r}"):
                package_msix.to_msix_version(invalid)

    def test_render_appx_manifest_produces_valid_xml_with_run_full_trust_and_no_alias(self) -> None:
        xml_text = package_msix.render_appx_manifest("1.2.1")
        root = ET.fromstring(xml_text)

        self.assertNotIn("${", xml_text, "Rendered manifest must have no unresolved tokens")
        self.assertNotIn("AppExecutionAlias", xml_text, "Must omit AppExecutionAlias")
        self.assertIn("runFullTrust", xml_text, "Must declare runFullTrust capability")

        ns = {"m": "http://schemas.microsoft.com/appx/manifest/foundation/windows10"}
        identity = root.find("m:Identity", ns)
        self.assertIsNotNone(identity)
        assert identity is not None
        self.assertEqual(identity.attrib["Version"], "1.2.1.0")
        self.assertEqual(identity.attrib["ProcessorArchitecture"], "x64")

        for asset_name in package_msix.PACKAGED_ASSETS:
            self.assertIn(f"Assets\\{asset_name}", xml_text)
            self.assertTrue((ASSETS_DIR / asset_name).is_file())

    def test_render_appx_manifest_respects_overrides_and_escapes_xml(self) -> None:
        xml_text = package_msix.render_appx_manifest(
            "2.0.0-rc.1",
            display_name="Orbit & Friends K8s",
            identity_name="Custom.Orbit",
            publisher="CN=12345678-1234-1234-1234-1234567890AB",
            publisher_display_name="Orbit & Friends",
        )
        ET.fromstring(xml_text)
        self.assertIn("<DisplayName>Orbit &amp; Friends K8s</DisplayName>", xml_text)
        self.assertIn('Name="Custom.Orbit"', xml_text)
        self.assertIn('Publisher="CN=12345678-1234-1234-1234-1234567890AB"', xml_text)
        self.assertIn("Orbit &amp; Friends", xml_text)
        self.assertIn('Version="2.0.0.0"', xml_text)

    @unittest.skipUnless(MAKEAPPX_PATH, "makeappx.exe is not installed")
    def test_package_msix_builds_and_verifies_archive(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            dummy_bin = tmp_dir / "orbit.exe"
            dummy_bin.write_bytes(b"MZ" + b"\x00" * 64)
            out_msix = tmp_dir / "orbit-native-1.2.1-windows-x64.msix"

            result = package_msix.package_msix("1.2.1", dummy_bin, out_msix)
            self.assertEqual(result, out_msix)
            entries = package_msix.verify_msix_archive(out_msix)
            self.assertIn("AppxManifest.xml", entries)
            self.assertIn("orbit.exe", entries)


if __name__ == "__main__":
    unittest.main()
