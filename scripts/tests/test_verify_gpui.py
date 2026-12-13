import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[2]
VERIFY_GPUI_PATH = REPO_ROOT / ".agents" / "scripts" / "verify_gpui.py"

SPEC = importlib.util.spec_from_file_location("verify_gpui", VERIFY_GPUI_PATH)
assert SPEC is not None and SPEC.loader is not None
verify_gpui = importlib.util.module_from_spec(SPEC)
sys.modules["verify_gpui"] = verify_gpui
SPEC.loader.exec_module(verify_gpui)


class TestVerifyGpui(unittest.TestCase):
    def test_cargo_clippy_cmd_enforces_deny_warnings(self) -> None:
        cmd = verify_gpui.cargo_clippy_cmd(verbose=False)
        self.assertEqual(
            cmd,
            ["cargo", "clippy", "--workspace", "--all-targets", "--quiet", "--", "-D", "warnings"],
        )

    def test_cargo_workspace_test_cmd_unifies_all_crates(self) -> None:
        cmd = verify_gpui.cargo_workspace_test_cmd(test_filter=None, verbose=False)
        self.assertEqual(cmd, ["cargo", "test", "--workspace", "--quiet"])

    def test_cargo_test_cmd_supports_multiple_filters(self) -> None:
        cmd = verify_gpui.cargo_test_cmd("orbit-gpui", "bridge settings", verbose=False)
        self.assertEqual(
            cmd,
            ["cargo", "test", "-p", "orbit-gpui", "--bin", "orbit", "--quiet", "--", "bridge", "settings"],
        )

    def test_cargo_test_cmd_single_filter(self) -> None:
        cmd = verify_gpui.cargo_test_cmd("orbit-core", "autostart", verbose=False)
        self.assertEqual(
            cmd,
            ["cargo", "test", "-p", "orbit-core", "--quiet", "autostart"],
        )

    def test_resolve_windows_lld_linker_falls_back_to_bundled_rust_lld(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            sysroot = Path(tmp)
            rust_lld = sysroot / "lib" / "rustlib" / "x86_64-pc-windows-msvc" / "bin" / "rust-lld.exe"
            rust_lld.parent.mkdir(parents=True, exist_ok=True)
            rust_lld.write_text("", encoding="utf-8")

            with (
                mock.patch.object(verify_gpui.shutil, "which", return_value=None),
                mock.patch.object(verify_gpui, "LLVM_WINDOWS_LLD_PATH", sysroot / "missing-lld.exe"),
                mock.patch.object(verify_gpui, "detect_rustc_sysroot", return_value=sysroot),
            ):
                resolved = verify_gpui.resolve_windows_lld_linker()
                self.assertEqual(resolved, str(rust_lld))

    def test_build_cargo_env_sets_linker_without_touching_rustflags(self) -> None:
        base_env = {"PATH": "C:\\Windows"}
        with (
            mock.patch.object(verify_gpui.sys, "platform", "win32"),
            mock.patch.object(
                verify_gpui,
                "resolve_windows_lld_linker",
                return_value="C:\\rustup\\bin\\rust-lld.exe",
            ),
        ):
            env = verify_gpui.build_cargo_env(base_env)
            self.assertEqual(
                env["CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER"],
                "C:\\rustup\\bin\\rust-lld.exe",
            )
            self.assertNotIn("RUSTFLAGS", env)

    def test_build_cargo_env_respects_existing_linker_override(self) -> None:
        base_env = {"CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER": "custom-lld.exe"}
        with mock.patch.object(verify_gpui.sys, "platform", "win32"):
            env = verify_gpui.build_cargo_env(base_env)
            self.assertEqual(env["CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER"], "custom-lld.exe")

    def test_plan_verification_steps_deduplicates_check_when_clippy_enabled(self) -> None:
        steps = verify_gpui.plan_verification_steps(
            crates=["orbit-core", "orbit-gpui"],
            crate_arg="all",
            test_filter=None,
            check_only=False,
            clippy=True,
            smoke=False,
            verbose=False,
        )
        labels = [label for label, _ in steps]
        self.assertEqual(labels, ["clippy", "test:workspace"])
        self.assertIn("-D", steps[0][1])
        self.assertIn("warnings", steps[0][1])


if __name__ == "__main__":
    unittest.main()
