"""Contract and unit tests for macOS ICNS icon, .app/.dmg packaging, and Homebrew Cask."""

from __future__ import annotations

from pathlib import Path
import plistlib
import struct
import subprocess
import tempfile
import unittest
from unittest import mock

from scripts import generate_homebrew_cask, generate_macos_icon, package_macos
from scripts.generate_msix_assets import PNG_SIGNATURE, _write_rgba_png


REPO_ROOT = Path(__file__).resolve().parents[2]
ORBIT_ICNS_PATH = REPO_ROOT / "packaging" / "macos" / "Orbit.icns"
README_PATH = REPO_ROOT / "README.md"

EXPECTED_ICNS_SPECS: tuple[tuple[bytes, int], ...] = (
    (b"icp4", 16),
    (b"icp5", 32),
    (b"icp6", 64),
    (b"ic07", 128),
    (b"ic08", 256),
    (b"ic09", 512),
    (b"ic10", 1024),
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic13", 256),
    (b"ic14", 512),
)


def _png_dimensions(data: bytes) -> tuple[int, int]:
    if data[:8] != PNG_SIGNATURE:
        raise AssertionError("Embedded ICNS chunk is not a valid PNG")
    length, chunk_type = struct.unpack(">I4s", data[8:16])
    if chunk_type != b"IHDR" or length != 13:
        raise AssertionError(f"Expected 13-byte IHDR chunk, got {chunk_type!r} ({length})")
    width, height = struct.unpack(">II", data[16:24])
    return width, height


class TestMacosIcon(unittest.TestCase):
    def test_committed_orbit_icns_has_valid_header_and_all_required_resolutions(self) -> None:
        self.assertTrue(ORBIT_ICNS_PATH.is_file(), f"Missing committed icon: {ORBIT_ICNS_PATH}")
        data = ORBIT_ICNS_PATH.read_bytes()
        self.assertGreater(len(data), 8)
        magic, declared_len = struct.unpack(">4sI", data[:8])
        self.assertEqual(magic, b"icns")
        self.assertEqual(declared_len, len(data))

        chunks = generate_macos_icon.parse_icns_chunks(data)
        chunk_map = {chunk_type: payload for chunk_type, payload in chunks}
        for chunk_type, expected_size in EXPECTED_ICNS_SPECS:
            self.assertIn(chunk_type, chunk_map, f"Missing ICNS chunk {chunk_type!r}")
            self.assertEqual(
                _png_dimensions(chunk_map[chunk_type]),
                (expected_size, expected_size),
                f"Chunk {chunk_type!r} dimensions mismatch",
            )

    def test_build_icns_from_synthetic_png_and_rejects_missing_source(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            src = tmp_dir / "source.png"
            out = tmp_dir / "out" / "Orbit.icns"

            pixels = bytes([30, 144, 255, 255]) * (64 * 64)
            _write_rgba_png(src, 64, 64, pixels)

            generated = generate_macos_icon.generate_icns(source_icon=src, output_path=out)
            self.assertEqual(generated, out)
            data = out.read_bytes()
            magic, declared_len = struct.unpack(">4sI", data[:8])
            self.assertEqual(magic, b"icns")
            self.assertEqual(declared_len, len(data))

            chunks = generate_macos_icon.parse_icns_chunks(data)
            self.assertEqual(len(chunks), len(EXPECTED_ICNS_SPECS))
            for chunk_type, expected_size in EXPECTED_ICNS_SPECS:
                payload = dict(chunks)[chunk_type]
                self.assertEqual(_png_dimensions(payload), (expected_size, expected_size))

            with self.assertRaises(FileNotFoundError):
                generate_macos_icon.generate_icns(
                    source_icon=tmp_dir / "missing.png",
                    output_path=tmp_dir / "missing.icns",
                )

    def test_parse_icns_chunks_rejects_corrupt_inputs(self) -> None:
        for bad in (
            b"icns",
            struct.pack(">4sI", b"NOPE", 8),
            struct.pack(">4sI", b"icns", 99),
            struct.pack(">4sI", b"icns", 12) + b"icp4",
            struct.pack(">4sI", b"icns", 16) + struct.pack(">4sI", b"icp4", 4),
        ):
            with self.assertRaises(ValueError):
                generate_macos_icon.parse_icns_chunks(bad)


class TestMacosPackaging(unittest.TestCase):
    def test_to_macos_bundle_version_normalizes_and_rejects_invalid(self) -> None:
        self.assertEqual(package_macos.to_macos_bundle_version("1.3.0"), "1.3.0")
        self.assertEqual(package_macos.to_macos_bundle_version("v1.3.0-rc.1"), "1.3.0")
        for bad in ("invalid", "1.2", ""):
            with self.assertRaises(ValueError):
                package_macos.to_macos_bundle_version(bad)

    def test_macos_dmg_filename_validates_arch_and_version(self) -> None:
        self.assertEqual(package_macos.macos_dmg_filename("1.3.0", "arm64"), "orbit-1.3.0-macos-arm64.dmg")
        self.assertEqual(package_macos.macos_dmg_filename("v1.3.0", "x64"), "orbit-1.3.0-macos-x64.dmg")
        with self.assertRaises(ValueError):
            package_macos.macos_dmg_filename("1.3.0", "amd64")
        with self.assertRaises(ValueError):
            package_macos.macos_dmg_filename("not-semver", "arm64")

    def test_render_info_plist_produces_valid_plist_and_escapes_xml(self) -> None:
        rendered = package_macos.render_info_plist(
            "v1.3.0-rc.1",
            bundle_identifier="com.example.orbit&dev",
            copyright_text="Copyright <2026> Toan & Team",
        )
        self.assertNotIn("${", rendered)
        parsed = plistlib.loads(rendered.encode("utf-8"))
        self.assertEqual(parsed["CFBundleName"], "Orbit")
        self.assertEqual(parsed["CFBundleDisplayName"], "Orbit")
        self.assertEqual(parsed["CFBundleIdentifier"], "com.example.orbit&dev")
        self.assertEqual(parsed["CFBundleShortVersionString"], "1.3.0-rc.1")
        self.assertEqual(parsed["CFBundleVersion"], "1.3.0")
        self.assertEqual(parsed["CFBundleExecutable"], "orbit")
        self.assertEqual(parsed["CFBundleIconFile"], "Orbit.icns")
        self.assertEqual(parsed["CFBundlePackageType"], "APPL")
        self.assertEqual(parsed["LSMinimumSystemVersion"], "12.0")
        self.assertEqual(parsed["LSApplicationCategoryType"], "public.app-category.developer-tools")
        self.assertIs(parsed["NSHighResolutionCapable"], True)
        self.assertIs(parsed["NSSupportsAutomaticGraphicsSwitching"], True)
        self.assertEqual(parsed["NSHumanReadableCopyright"], "Copyright <2026> Toan & Team")

    def test_render_info_plist_rejects_unresolved_tokens_and_missing_keys(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            bad_token = Path(tmp) / "token.plist.in"
            bad_token.write_text(
                package_macos.INFO_PLIST_TEMPLATE_PATH.read_text(encoding="utf-8") + "<!-- ${UNKNOWN} -->",
                encoding="utf-8",
            )
            with self.assertRaises(ValueError):
                package_macos.render_info_plist("1.3.0", template_path=bad_token)

            missing_key = Path(tmp) / "missing.plist.in"
            missing_key.write_text(
                '<?xml version="1.0" encoding="UTF-8"?>\n'
                '<plist version="1.0"><dict><key>CFBundleName</key><string>Orbit</string></dict></plist>\n',
                encoding="utf-8",
            )
            with self.assertRaises(ValueError):
                package_macos.render_info_plist("1.3.0", template_path=missing_key)

    def test_assemble_and_verify_app_bundle(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            fake_bin = tmp_dir / "orbit"
            fake_bin.write_bytes(b"\xcf\xfa\xed\xfe-fake-macho")
            app_dir = tmp_dir / "Orbit.app"

            package_macos.assemble_app_bundle("1.3.0", fake_bin, app_dir)
            self.assertTrue((app_dir / "Contents" / "Info.plist").is_file())
            self.assertGreater((app_dir / "Contents" / "MacOS" / "orbit").stat().st_size, 0)
            self.assertTrue((app_dir / "Contents" / "Resources" / "Orbit.icns").is_file())
            self.assertTrue((app_dir / "Contents" / "Resources" / "LICENSE").is_file())
            self.assertTrue((app_dir / "Contents" / "Resources" / "THIRD_PARTY_LICENSES.txt").is_file())

            package_macos.verify_app_bundle(app_dir)

            (app_dir / "Contents" / "Resources" / "Orbit.icns").unlink()
            with self.assertRaises(ValueError):
                package_macos.verify_app_bundle(app_dir)

            (app_dir / "Contents" / "Info.plist").write_text("not-valid-plist", encoding="utf-8")
            with self.assertRaises(Exception):
                package_macos.verify_app_bundle(app_dir)

            (app_dir / "Contents" / "MacOS" / "orbit").unlink()
            with self.assertRaises(Exception):
                package_macos.verify_app_bundle(app_dir)

    def test_package_macos_invokes_codesign_and_hdiutil_commands_via_mocks(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            fake_bin = tmp_dir / "orbit"
            fake_bin.write_bytes(b"binary-bytes")
            out_dmg = tmp_dir / "dist" / "orbit-1.3.0-macos-arm64.dmg"

            recorded_cmds: list[list[str]] = []
            recorded_symlinks: list[tuple[Path, str]] = []

            def fake_run(cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
                recorded_cmds.append(cmd)
                if cmd[1:3] == ["create", "-volname"]:
                    Path(cmd[-1]).write_bytes(b"fake-dmg-bytes")
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            def fake_symlink(self_path: Path, target: str) -> None:
                recorded_symlinks.append((self_path, target))

            with (
                mock.patch.object(package_macos.subprocess, "run", side_effect=fake_run),
                mock.patch.object(Path, "symlink_to", autospec=True, side_effect=fake_symlink),
            ):
                result = package_macos.package_macos(
                    "1.3.0",
                    fake_bin,
                    out_dmg,
                    codesign_path="codesign",
                    hdiutil_path="hdiutil",
                )

            self.assertEqual(result, out_dmg)
            self.assertTrue(out_dmg.is_file())
            self.assertEqual(len(recorded_symlinks), 1)
            self.assertEqual(recorded_symlinks[0][0].name, "Applications")
            self.assertEqual(recorded_symlinks[0][1], "/Applications")
            self.assertEqual(len(recorded_cmds), 4)
            self.assertEqual(recorded_cmds[0][:5], ["codesign", "--force", "--deep", "--sign", "-"])
            self.assertEqual(recorded_cmds[1][:4], ["codesign", "--verify", "--deep", "--strict"])
            self.assertEqual(recorded_cmds[2][:3], ["hdiutil", "create", "-volname"])
            self.assertIn("UDZO", recorded_cmds[2])
            self.assertEqual(recorded_cmds[3][:2], ["hdiutil", "verify"])

            def failing_run(cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
                return subprocess.CompletedProcess(cmd, 1, stdout="", stderr="codesign error")

            with (
                mock.patch.object(package_macos.subprocess, "run", side_effect=failing_run),
                mock.patch.object(Path, "symlink_to", autospec=True, side_effect=fake_symlink),
            ):
                with self.assertRaises(RuntimeError):
                    package_macos.package_macos(
                        "1.3.0",
                        fake_bin,
                        out_dmg,
                        codesign_path="codesign",
                        hdiutil_path="hdiutil",
                    )

            with mock.patch.object(package_macos.shutil, "which", return_value=None):
                with self.assertRaises(RuntimeError):
                    package_macos.package_macos("1.3.0", fake_bin, out_dmg)

            app_only_out = tmp_dir / "Orbit.app"
            res = package_macos.package_macos(
                "1.3.0",
                fake_bin,
                app_only_out,
                skip_sign=True,
                app_only=True,
            )
            self.assertEqual(res, app_only_out)
            self.assertTrue((app_only_out / "Contents" / "Info.plist").is_file())

    def test_build_and_verify_dmg_rejects_non_dmg_suffix_and_retries_resource_busy(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            fake_bin = tmp_dir / "orbit"
            fake_bin.write_bytes(b"binary-bytes")
            app_dir = tmp_dir / "Orbit.app"
            package_macos.assemble_app_bundle("1.3.0", fake_bin, app_dir)

            with self.assertRaises(ValueError):
                package_macos.build_and_verify_dmg(app_dir, tmp_dir / "orbit-1.3.0-macos-arm64.out", hdiutil_path="hdiutil")

            out_dmg = tmp_dir / "orbit-1.3.0-macos-arm64.dmg"
            create_attempts = 0

            def flaky_run(cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
                nonlocal create_attempts
                if cmd[1:3] == ["create", "-volname"]:
                    create_attempts += 1
                    if create_attempts < 3:
                        return subprocess.CompletedProcess(cmd, 1, stdout="", stderr="hdiutil: create failed - Resource busy")
                    Path(cmd[-1]).write_bytes(b"fake-dmg-bytes")
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            with (
                mock.patch.object(package_macos.subprocess, "run", side_effect=flaky_run),
                mock.patch.object(package_macos.time, "sleep") as mock_sleep,
                mock.patch.object(Path, "symlink_to", autospec=True),
            ):
                result = package_macos.build_and_verify_dmg(app_dir, out_dmg, hdiutil_path="hdiutil")

            self.assertEqual(result, out_dmg)
            self.assertEqual(create_attempts, 3)
            self.assertEqual(mock_sleep.call_count, 2)


class TestHomebrewCask(unittest.TestCase):
    def test_extract_macos_dmg_checksums_parses_sha256sums_and_rejects_missing_or_invalid(self) -> None:
        arm_sha = "a" * 64
        x64_sha = "b" * 64
        sums = (
            f"{'c' * 64}  orbit-native-1.3.0-windows-x64-setup.exe\n"
            f"{arm_sha.upper()} *orbit-1.3.0-macos-arm64.dmg\n"
            f"{x64_sha}  orbit-1.3.0-macos-x64.dmg\n"
        )
        self.assertEqual(
            generate_homebrew_cask.extract_macos_dmg_checksums(sums, "v1.3.0"),
            (arm_sha, x64_sha),
        )

        with self.assertRaises(ValueError):
            generate_homebrew_cask.extract_macos_dmg_checksums(
                f"{arm_sha}  orbit-1.3.0-macos-arm64.dmg\n",
                "1.3.0",
            )

        with self.assertRaises(ValueError):
            generate_homebrew_cask.extract_macos_dmg_checksums(
                f"not-a-sha  orbit-1.3.0-macos-arm64.dmg\n{x64_sha}  orbit-1.3.0-macos-x64.dmg\n",
                "1.3.0",
            )

        with self.assertRaises(ValueError):
            generate_homebrew_cask.extract_macos_dmg_checksums(
                f"{arm_sha}  orbit-1.3.0-macos-arm64.dmg\n"
                f"{x64_sha}  orbit-1.3.0-macos-arm64.dmg\n"
                f"{x64_sha}  orbit-1.3.0-macos-x64.dmg\n",
                "1.3.0",
            )

    def test_render_homebrew_cask_produces_valid_cask_with_dual_arch_checksums(self) -> None:
        arm_sha = "1" * 64
        x64_sha = "2" * 64
        rendered = generate_homebrew_cask.render_homebrew_cask("v1.3.0", arm_sha, x64_sha)
        self.assertNotIn("${", rendered)
        self.assertIn('cask "orbit"', rendered)
        self.assertIn('arch arm: "arm64", intel: "x64"', rendered)
        self.assertIn('version "1.3.0"', rendered)
        self.assertIn(f'arm:   "{arm_sha}"', rendered)
        self.assertIn(f'intel: "{x64_sha}"', rendered)
        self.assertIn("orbit-#{version}-macos-#{arch}.dmg", rendered)
        self.assertIn('app "Orbit.app"', rendered)
        self.assertIn("zap trash:", rendered)

        with self.assertRaises(ValueError):
            generate_homebrew_cask.render_homebrew_cask("bad-version", arm_sha, x64_sha)
        with self.assertRaises(ValueError):
            generate_homebrew_cask.render_homebrew_cask("1.3.0", "short", x64_sha)

    def test_generate_homebrew_cask_cli_writes_output_file(self) -> None:
        arm_sha = "a" * 64
        x64_sha = "f" * 64
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            sums_file = tmp_dir / "SHA256SUMS.txt"
            sums_file.write_text(
                f"{arm_sha}  orbit-1.3.0-macos-arm64.dmg\n{x64_sha}  orbit-1.3.0-macos-x64.dmg\n",
                encoding="utf-8",
            )
            out_file = tmp_dir / "Casks" / "orbit.rb"
            code = generate_homebrew_cask.main(
                ["--version", "1.3.0", "--checksums", str(sums_file), "--output", str(out_file)]
            )
            self.assertEqual(code, 0)
            content = out_file.read_text(encoding="utf-8")
            self.assertIn(arm_sha, content)
            self.assertIn(x64_sha, content)


class TestReadmeMacosDocs(unittest.TestCase):
    def test_readme_documents_homebrew_and_dmg_installers(self) -> None:
        content = README_PATH.read_text(encoding="utf-8")
        for expected in (
            "brew install --cask vantoan1511/tap/orbit",
            "xattr -cr /Applications/Orbit.app",
            "orbit-<version>-macos-arm64.dmg",
            "orbit-<version>-macos-x64.dmg",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in README.md")


if __name__ == "__main__":
    unittest.main()
