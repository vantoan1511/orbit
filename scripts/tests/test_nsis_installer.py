"""Static contract tests for the standalone Windows NSIS installer assets."""

from pathlib import Path
import unittest


REPO_ROOT = Path(__file__).resolve().parents[2]
NSIS_DIR = REPO_ROOT / "packaging" / "windows" / "nsis"
INSTALLER_NSI = NSIS_DIR / "installer.nsi"
ENGLISH_NSH = NSIS_DIR / "languages" / "English.custom.nsh"
VIETNAMESE_NSH = NSIS_DIR / "languages" / "Vietnamese.custom.nsh"


class TestNsisInstaller(unittest.TestCase):
    def test_installer_files_and_bitmaps_exist(self) -> None:
        self.assertTrue(INSTALLER_NSI.is_file(), "packaging/windows/nsis/installer.nsi must exist")
        self.assertTrue(ENGLISH_NSH.is_file(), "English.custom.nsh must exist")
        self.assertTrue(VIETNAMESE_NSH.is_file(), "Vietnamese.custom.nsh must exist")
        self.assertTrue((NSIS_DIR / "header.bmp").is_file(), "header.bmp must exist")
        self.assertTrue((NSIS_DIR / "sidebar.bmp").is_file(), "sidebar.bmp must exist")

    def test_no_handlebars_or_webview2_references(self) -> None:
        for path in (INSTALLER_NSI, ENGLISH_NSH, VIETNAMESE_NSH):
            content = path.read_text(encoding="utf-8")
            self.assertNotIn("{{", content, f"Handlebars token found in {path.name}")
            self.assertNotIn("}}", content, f"Handlebars token found in {path.name}")
            self.assertNotIn("WebView2", content, f"WebView2 reference found in {path.name}")
            self.assertNotIn("webview2", content.lower(), f"webview2 reference found in {path.name}")

    def test_installer_core_directives(self) -> None:
        content = INSTALLER_NSI.read_text(encoding="utf-8")
        for directive in (
            "RequestExecutionLevel user",
            "ManifestDPIAware true",
            "ManifestDPIAwareness PerMonitorV2",
            "SetCompressor /SOLID lzma",
            r"$LOCALAPPDATA\${PRODUCTNAME}",
        ):
            self.assertIn(directive, content, f"Missing required directive: {directive}")

    def test_installer_languages_tasks_and_hooks(self) -> None:
        content = INSTALLER_NSI.read_text(encoding="utf-8")
        self.assertIn("English.custom.nsh", content)
        self.assertIn("Vietnamese.custom.nsh", content)
        # Task hooks (Desktop, Start Menu, Launch on Startup)
        self.assertIn("CreateDesktopShortcut", content)
        self.assertIn("CreateStartMenuShortcut", content)
        self.assertIn("LaunchOnStartup", content)
        # Per-machine HKLM detection notice
        self.assertIn("HKLM", content)
        self.assertIn("perMachineInstallDetected", content)
        # ~/.orbit purge on uninstall
        self.assertIn(".orbit", content)
        self.assertIn("purgeOrbitConfigData", content)


if __name__ == "__main__":
    unittest.main()
