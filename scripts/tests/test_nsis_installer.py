"""Static contract tests for the standalone Windows NSIS installer assets."""

from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


REPO_ROOT = Path(__file__).resolve().parents[2]
NSIS_DIR = REPO_ROOT / "packaging" / "windows" / "nsis"
INSTALLER_NSI = NSIS_DIR / "installer.nsi"
ENGLISH_NSH = NSIS_DIR / "languages" / "English.custom.nsh"
VIETNAMESE_NSH = NSIS_DIR / "languages" / "Vietnamese.custom.nsh"
MAKENSIS_PATH = shutil.which("makensis")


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

    def test_installer_cleans_legacy_tauri_binaries_and_shortcuts(self) -> None:
        content = INSTALLER_NSI.read_text(encoding="utf-8")
        # Legacy v0.20.x Tauri main binary and gpui sidecar binary
        self.assertIn(r'Delete /REBOOTOK "$INSTDIR\orbit-app.exe"', content)
        self.assertIn(r'Delete /REBOOTOK "$INSTDIR\orbit-gpui.exe"', content)
        # Legacy top-level Start Menu shortcut from Tauri NSIS
        self.assertIn(r'Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"', content)
        # Dynamic previous MainBinaryName tracking for future binary renames
        self.assertIn('ReadRegStr $OldMainBinaryName HKCU "${UNINSTKEY}" "MainBinaryName"', content)
        self.assertIn('WriteRegStr HKCU "${UNINSTKEY}" "MainBinaryName" "${MAINBINARYNAME}"', content)
        self.assertIn(r'Delete /REBOOTOK "$INSTDIR\$OldMainBinaryName"', content)

    def test_installer_migrates_existing_startup_run_entry(self) -> None:
        content = INSTALLER_NSI.read_text(encoding="utf-8")
        self.assertIn('ReadRegStr $R3 HKCU "${RUNKEY}" "${PRODUCTNAME}"', content)
        self.assertIn('DeleteRegValue HKCU "${RUNKEY}" "${PRODUCTNAME}"', content)

    @unittest.skipUnless(MAKENSIS_PATH, "makensis is not installed")
    def test_makensis_compiles_without_errors(self) -> None:
        assert MAKENSIS_PATH is not None
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            dummy_bin = tmp_dir / "orbit.exe"
            dummy_bin.write_bytes(b"MZ")
            out_exe = tmp_dir / "orbit-test-setup.exe"
            result = subprocess.run(
                [
                    MAKENSIS_PATH,
                    "/WX",
                    "/DVERSION=1.0.1",
                    "/DVI_VERSION=1.0.1.0",
                    f"/DOUTFILE={out_exe}",
                    f"/DBINARY_PATH={dummy_bin}",
                    f"/DLICENSE_PATH={REPO_ROOT / 'LICENSE'}",
                    f"/DTHIRD_PARTY_LICENSES_PATH={REPO_ROOT / 'THIRD_PARTY_LICENSES.txt'}",
                    f"/DICON_PATH={REPO_ROOT / 'assets' / 'icons' / 'icon.ico'}",
                    f"/DHEADER_IMAGE={NSIS_DIR / 'header.bmp'}",
                    f"/DSIDEBAR_IMAGE={NSIS_DIR / 'sidebar.bmp'}",
                    str(INSTALLER_NSI),
                ],
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(
                result.returncode,
                0,
                f"makensis failed:\nSTDOUT:\n{result.stdout}\nSTDERR:\n{result.stderr}",
            )
            self.assertTrue(out_exe.is_file(), "makensis did not emit setup executable")


if __name__ == "__main__":
    unittest.main()
