"""Unit tests for PE installer manifest extraction and asInvoker elevation guard."""

from pathlib import Path
import tempfile
import unittest

from scripts.lib.installer_manifest import (
    extract_manifest_xml,
    parse_installer_execution_level,
)
from scripts.verify_installer_elevation import verify_installer_file


def _fake_pe_with_manifest(level: str) -> bytes:
    xml = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">'
        "<trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\"><security>"
        "<requestedPrivileges>"
        f'<requestedExecutionLevel level="{level}" uiAccess="false"/>'
        "</requestedPrivileges></security></trustInfo></assembly>"
    )
    return b"MZ\x90\x00\x03\x00" + b"\x00" * 32 + xml.encode("latin-1") + b"\x00" * 16


class TestInstallerElevation(unittest.TestCase):
    def test_extract_and_parse_as_invoker(self) -> None:
        raw = _fake_pe_with_manifest("asInvoker")
        xml = extract_manifest_xml(raw)
        self.assertIsNotNone(xml)
        assert xml is not None
        self.assertEqual(parse_installer_execution_level(xml), "asInvoker")

    def test_parse_elevated_and_unknown_levels(self) -> None:
        self.assertEqual(
            parse_installer_execution_level('<requestedExecutionLevel level="highestAvailable" uiAccess="false"/>'),
            "highestAvailable",
        )
        self.assertEqual(
            parse_installer_execution_level('<requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>'),
            "requireAdministrator",
        )
        self.assertEqual(
            parse_installer_execution_level('<requestedExecutionLevel level="customLevel"/>'),
            "unknown",
        )
        self.assertEqual(parse_installer_execution_level("<assembly></assembly>"), "unknown")

    def test_extract_manifest_missing_returns_none(self) -> None:
        self.assertIsNone(extract_manifest_xml(b"MZ\x90\x00not a manifest"))

    def test_verify_installer_file_levels(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)

            ok_exe = tmp / "orbit-ok.exe"
            ok_exe.write_bytes(_fake_pe_with_manifest("asInvoker"))
            res_ok = verify_installer_file(ok_exe)
            self.assertTrue(res_ok.ok)
            self.assertEqual(res_ok.level, "asInvoker")

            high_exe = tmp / "orbit-high.exe"
            high_exe.write_bytes(_fake_pe_with_manifest("highestAvailable"))
            res_high = verify_installer_file(high_exe)
            self.assertFalse(res_high.ok)
            self.assertEqual(res_high.level, "highestAvailable")

            admin_exe = tmp / "orbit-admin.exe"
            admin_exe.write_bytes(_fake_pe_with_manifest("requireAdministrator"))
            res_admin = verify_installer_file(admin_exe)
            self.assertFalse(res_admin.ok)
            self.assertEqual(res_admin.level, "requireAdministrator")

            no_manifest_exe = tmp / "orbit-nomanifest.exe"
            no_manifest_exe.write_bytes(b"MZ\x90\x00\x00\x00")
            res_none = verify_installer_file(no_manifest_exe)
            self.assertFalse(res_none.ok)
            self.assertEqual(res_none.level, "unknown")

            res_missing = verify_installer_file(tmp / "does-not-exist.exe")
            self.assertFalse(res_missing.ok)
            self.assertEqual(res_missing.level, "unknown")


if __name__ == "__main__":
    unittest.main()
