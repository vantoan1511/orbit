import importlib.util
import io
import subprocess
import sys
import tomllib
import unittest
from contextlib import redirect_stderr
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

    def test_build_cargo_env_does_not_inject_linker_or_rustflags(self) -> None:
        base_env = {"PATH": "C:\\Windows"}
        with mock.patch.object(verify_gpui.sys, "platform", "win32"):
            env = verify_gpui.build_cargo_env(base_env)
            self.assertEqual(env, base_env)
            self.assertNotIn("CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER", env)
            self.assertNotIn("RUSTFLAGS", env)

    def test_build_cargo_env_respects_existing_linker_override(self) -> None:
        base_env = {"CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER": "custom-lld.exe"}
        with mock.patch.object(verify_gpui.sys, "platform", "win32"):
            env = verify_gpui.build_cargo_env(base_env)
            self.assertEqual(env["CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER"], "custom-lld.exe")

    def test_cargo_config_sets_windows_rust_lld_linker(self) -> None:
        config_path = REPO_ROOT / ".cargo" / "config.toml"
        self.assertTrue(config_path.exists(), f"Missing {config_path}")
        with config_path.open("rb") as fh:
            config = tomllib.load(fh)
        self.assertEqual(
            config.get("target", {}).get("x86_64-pc-windows-msvc", {}).get("linker"),
            "rust-lld",
        )

    def test_ci_setup_rust_env_defers_windows_linker_to_cargo_config(self) -> None:
        action_path = REPO_ROOT / ".github" / "actions" / "setup-rust-env" / "action.yml"
        content = action_path.read_text(encoding="utf-8")
        self.assertNotIn("CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER", content)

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

    def test_plan_verification_steps_check_and_clippy_skips_tests(self) -> None:
        steps = verify_gpui.plan_verification_steps(
            crates=["orbit-gpui"],
            crate_arg="orbit-gpui",
            test_filter=None,
            check_only=True,
            clippy=True,
            smoke=False,
            verbose=False,
        )
        labels = [label for label, _ in steps]
        self.assertEqual(labels, ["clippy"])
        self.assertIn("-D", steps[0][1])
        self.assertIn("warnings", steps[0][1])

    def test_resolve_step_timeout_defaults_test_steps_only(self) -> None:
        self.assertEqual(
            verify_gpui.resolve_step_timeout("test:orbit-gpui", None),
            verify_gpui.DEFAULT_TEST_TIMEOUT_SECONDS,
        )
        self.assertEqual(
            verify_gpui.resolve_step_timeout("test:workspace", None),
            verify_gpui.DEFAULT_TEST_TIMEOUT_SECONDS,
        )
        self.assertIsNone(verify_gpui.resolve_step_timeout("clippy", None))
        self.assertIsNone(verify_gpui.resolve_step_timeout("check", None))

    def test_resolve_step_timeout_respects_explicit_value_and_disable(self) -> None:
        self.assertEqual(verify_gpui.resolve_step_timeout("clippy", 180), 180)
        self.assertEqual(verify_gpui.resolve_step_timeout("test:orbit-gpui", 180), 180)
        self.assertIsNone(verify_gpui.resolve_step_timeout("test:orbit-gpui", 0))

    def test_run_step_returns_timeout_exit_code_and_terminates_tree_on_expiry(self) -> None:
        err_buf = io.StringIO()
        fake_proc = mock.MagicMock()
        fake_proc.pid = 4242
        fake_proc.wait.side_effect = subprocess.TimeoutExpired(cmd=["cargo", "test"], timeout=120)
        with (
            mock.patch.object(verify_gpui.subprocess, "Popen", return_value=fake_proc) as popen_mock,
            mock.patch.object(verify_gpui, "terminate_process_tree") as kill_tree_mock,
            redirect_stderr(err_buf),
        ):
            rc = verify_gpui.run_step("test:orbit-gpui", ["cargo", "test"], timeout=120)

        self.assertEqual(rc, verify_gpui.TIMEOUT_EXIT_CODE)
        popen_mock.assert_called_once()
        fake_proc.wait.assert_called_once_with(timeout=120)
        kill_tree_mock.assert_called_once_with(fake_proc)
        self.assertIn("[TIMEOUT]", err_buf.getvalue())
        self.assertIn("120s", err_buf.getvalue())

    def test_run_step_terminates_process_tree_on_keyboard_interrupt(self) -> None:
        fake_proc = mock.MagicMock()
        fake_proc.pid = 4243
        fake_proc.wait.side_effect = KeyboardInterrupt()
        with (
            mock.patch.object(verify_gpui.subprocess, "Popen", return_value=fake_proc),
            mock.patch.object(verify_gpui, "terminate_process_tree") as kill_tree_mock,
        ):
            with self.assertRaises(KeyboardInterrupt):
                verify_gpui.run_step("test:orbit-gpui", ["cargo", "test"], timeout=120)

        kill_tree_mock.assert_called_once_with(fake_proc)

    def test_main_forwards_timeout_flag_to_run_step(self) -> None:
        with (
            mock.patch.object(verify_gpui, "detect_changed_crates", return_value=["orbit-gpui"]),
            mock.patch.object(verify_gpui, "build_cargo_env", return_value={}),
            mock.patch.object(verify_gpui, "run_step", return_value=0) as run_step_mock,
        ):
            rc = verify_gpui.main(["--skip-shift-left", "--timeout", "180"])

        self.assertEqual(rc, 0)
        run_step_mock.assert_called_once()
        self.assertEqual(run_step_mock.call_args.kwargs.get("timeout"), 180)

    def test_main_clippy_only_runs_clippy_without_tests(self) -> None:
        with (
            mock.patch.object(verify_gpui, "detect_changed_crates", return_value=["orbit-gpui"]),
            mock.patch.object(verify_gpui, "build_cargo_env", return_value={}),
            mock.patch.object(verify_gpui, "run_step", return_value=0) as run_step_mock,
        ):
            rc = verify_gpui.main(["--skip-shift-left", "--clippy-only"])

        self.assertEqual(rc, 0)
        run_step_mock.assert_called_once()
        self.assertEqual(run_step_mock.call_args.args[0], "clippy")


if __name__ == "__main__":
    unittest.main()
