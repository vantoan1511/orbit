#!/usr/bin/env python3
"""Combined micro-validation helper for Orbit Rust/GPUI changes.

Runs shift-left pre-flight checks, auto-selected (or explicit) cargo tests,
and optional clippy / binary smoke checks in a single command to minimize
agent tool-call round-trips and redundant Cargo passes.
"""

from __future__ import annotations

import argparse
import os
import shutil
import signal
import subprocess
import sys
import time
from collections.abc import Mapping
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[2]
SHIFT_LEFT_SCRIPT = REPO_ROOT / ".agents" / "scripts" / "verify_shift_left.py"
WINDOWS_LINKER_ENV_KEY = "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER"
LLVM_WINDOWS_LLD_PATH = Path(r"C:\Program Files\LLVM\bin\lld-link.exe")
DEFAULT_TEST_TIMEOUT_SECONDS = 600
TIMEOUT_EXIT_CODE = 124


def detect_rustc_sysroot() -> Path | None:
    try:
        proc = subprocess.run(
            ["rustc", "--print", "sysroot"],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError:
        return None
    if proc.returncode != 0:
        return None
    raw = proc.stdout.strip()
    return Path(raw) if raw else None


def resolve_windows_lld_linker() -> str | None:
    on_path = shutil.which("lld-link.exe")
    if on_path:
        return on_path
    if LLVM_WINDOWS_LLD_PATH.exists():
        return str(LLVM_WINDOWS_LLD_PATH)
    sysroot = detect_rustc_sysroot()
    if sysroot is not None:
        rust_lld = (
            sysroot
            / "lib"
            / "rustlib"
            / "x86_64-pc-windows-msvc"
            / "bin"
            / "rust-lld.exe"
        )
        if rust_lld.exists():
            return str(rust_lld)
    return None


def build_cargo_env(base_env: Mapping[str, str] | None = None) -> dict[str, str]:
    env = dict(os.environ if base_env is None else base_env)
    if sys.platform == "win32" and not env.get(WINDOWS_LINKER_ENV_KEY):
        lld = resolve_windows_lld_linker()
        if lld:
            env[WINDOWS_LINKER_ENV_KEY] = lld
    return env


def resolve_step_timeout(label: str, timeout: int | None) -> int | None:
    if timeout is not None:
        return timeout if timeout > 0 else None
    if label.startswith("test:"):
        return DEFAULT_TEST_TIMEOUT_SECONDS
    return None


def terminate_process_tree(proc: subprocess.Popen[bytes]) -> None:
    """Terminate a child process and its descendants so Cargo locks release immediately."""
    if sys.platform == "win32":
        subprocess.run(
            ["taskkill", "/F", "/T", "/PID", str(proc.pid)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )
    else:
        try:
            os.killpg(proc.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()


def run_step(
    label: str,
    cmd: list[str],
    env: Mapping[str, str] | None = None,
    timeout: int | None = None,
) -> int:
    print(f"\n==> [{label}] {' '.join(cmd)}", flush=True)
    started = time.monotonic()
    step_env = dict(env) if env is not None else None
    if sys.platform == "win32":
        proc = subprocess.Popen(
            cmd,
            cwd=str(REPO_ROOT),
            env=step_env,
            creationflags=subprocess.CREATE_NEW_PROCESS_GROUP,
        )
    else:
        proc = subprocess.Popen(
            cmd,
            cwd=str(REPO_ROOT),
            env=step_env,
            start_new_session=True,
        )
    try:
        returncode = proc.wait(timeout=timeout)
    except subprocess.TimeoutExpired:
        terminate_process_tree(proc)
        elapsed = time.monotonic() - started
        print(
            f"[TIMEOUT] {label} exceeded {timeout}s timeout ({elapsed:.1f}s)",
            file=sys.stderr,
        )
        return TIMEOUT_EXIT_CODE
    except KeyboardInterrupt:
        terminate_process_tree(proc)
        raise

    elapsed = time.monotonic() - started
    if returncode != 0:
        print(
            f"[FAIL] {label} exited with code {returncode} ({elapsed:.1f}s)",
            file=sys.stderr,
        )
    else:
        print(f"[OK] {label} ({elapsed:.1f}s)", flush=True)
    return returncode


def detect_changed_crates() -> list[str]:
    proc = subprocess.run(
        ["git", "status", "--porcelain"],
        cwd=str(REPO_ROOT),
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        return ["orbit-gpui"]

    crates: list[str] = []
    for line in proc.stdout.splitlines():
        path = line[3:].strip().replace("\\", "/")
        if path.startswith("crates/orbit-core/") and "orbit-core" not in crates:
            crates.append("orbit-core")
        elif path.startswith("src-gpui/") and "orbit-gpui" not in crates:
            crates.append("orbit-gpui")
    return crates or ["orbit-gpui"]


def append_test_filters(cmd: list[str], test_filter: str | None) -> list[str]:
    if not test_filter:
        return cmd
    tokens = test_filter.split()
    if len(tokens) == 1:
        cmd.append(tokens[0])
    elif len(tokens) > 1:
        cmd.append("--")
        cmd.extend(tokens)
    return cmd


def cargo_check_cmd(crates: list[str], verbose: bool = False) -> list[str]:
    cmd = ["cargo", "check", "--tests"]
    if not verbose:
        cmd.append("--quiet")
    for crate in crates:
        cmd.extend(["-p", crate])
    return cmd


def cargo_clippy_cmd(verbose: bool = False) -> list[str]:
    cmd = ["cargo", "clippy", "--workspace", "--all-targets"]
    if not verbose:
        cmd.append("--quiet")
    cmd.extend(["--", "-D", "warnings"])
    return cmd


def cargo_workspace_test_cmd(test_filter: str | None, verbose: bool = False) -> list[str]:
    cmd = ["cargo", "test", "--workspace"]
    if not verbose:
        cmd.append("--quiet")
    return append_test_filters(cmd, test_filter)


def cargo_test_cmd(crate: str, test_filter: str | None, verbose: bool = False) -> list[str]:
    cmd = ["cargo", "test", "-p", crate]
    if crate == "orbit-gpui":
        # orbit-gpui is a binary-only crate ([[bin]] name = "orbit").
        cmd.extend(["--bin", "orbit"])
    if not verbose:
        # cargo test --quiet suppresses both Cargo progress lines and libtest per-test lines.
        cmd.append("--quiet")
    return append_test_filters(cmd, test_filter)


def plan_verification_steps(
    crates: list[str],
    crate_arg: str,
    test_filter: str | None,
    check_only: bool,
    clippy: bool,
    smoke: bool,
    verbose: bool,
) -> list[tuple[str, list[str]]]:
    if check_only:
        if clippy:
            return [("clippy", cargo_clippy_cmd(verbose=verbose))]
        return [("check", cargo_check_cmd(crates, verbose=verbose))]

    steps: list[tuple[str, list[str]]] = []
    if clippy:
        # Run clippy first as the fail-fast compile + lint gate (avoids redundant cargo check).
        steps.append(("clippy", cargo_clippy_cmd(verbose=verbose)))
    elif len(crates) > 1:
        steps.append(("check", cargo_check_cmd(crates, verbose=verbose)))

    if smoke:
        smoke_cmd = ["cargo", "check", "-p", "orbit-gpui", "--bin", "orbit"]
        if not verbose:
            smoke_cmd.append("--quiet")
        steps.append(("gpui-smoke", smoke_cmd))

    if crate_arg == "all" or len(crates) > 1:
        # Single workspace invocation keeps feature unification consistent and avoids rebuilding orbit-core twice.
        steps.append(("test:workspace", cargo_workspace_test_cmd(test_filter, verbose=verbose)))
    else:
        for crate in crates:
            steps.append((f"test:{crate}", cargo_test_cmd(crate, test_filter, verbose=verbose)))

    return steps


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run Orbit GPUI/Rust micro-validation.")
    parser.add_argument(
        "--crate",
        choices=["auto", "orbit-gpui", "orbit-core", "all"],
        default="auto",
        help="Target crate(s) to test (default: auto from git status).",
    )
    parser.add_argument(
        "--filter",
        dest="test_filter",
        default=None,
        help="Optional cargo test name filter (space-separated for multiple filters).",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Run fast compile check (cargo check --tests) only and skip running tests/clippy.",
    )
    parser.add_argument(
        "--clippy",
        action="store_true",
        help="Run cargo clippy --workspace --all-targets -- -D warnings as the fail-fast gate.",
    )
    parser.add_argument(
        "--clippy-only",
        action="store_true",
        help="Run workspace clippy (-D warnings) only and skip running cargo tests.",
    )
    parser.add_argument(
        "--smoke",
        action="store_true",
        help="Verify orbit-gpui binary compiles cleanly (cargo check --bin orbit).",
    )
    parser.add_argument(
        "--verbose",
        action="store_true",
        help="Show full cargo/libtest per-test output instead of compact quiet summaries.",
    )
    parser.add_argument(
        "--skip-shift-left",
        action="store_true",
        help="Skip verify_shift_left.py --changed.",
    )
    parser.add_argument(
        "--timeout",
        type=int,
        default=None,
        help=(
            "Per-step timeout in seconds (0 disables timeouts; "
            f"defaults to {DEFAULT_TEST_TIMEOUT_SECONDS}s for test steps)."
        ),
    )
    args = parser.parse_args(argv)

    total_started = time.monotonic()

    if not args.skip_shift_left and SHIFT_LEFT_SCRIPT.exists():
        rc = run_step("shift-left", [sys.executable, str(SHIFT_LEFT_SCRIPT), "--changed"])
        if rc != 0:
            return rc

    if args.crate == "auto":
        crates = detect_changed_crates()
    elif args.crate == "all":
        crates = ["orbit-core", "orbit-gpui"]
    else:
        crates = [args.crate]

    cargo_env = build_cargo_env()
    if sys.platform == "win32" and WINDOWS_LINKER_ENV_KEY in cargo_env:
        print(f"==> [linker] {cargo_env[WINDOWS_LINKER_ENV_KEY]}", flush=True)

    check_only = args.check or args.clippy_only
    clippy = args.clippy or args.clippy_only
    steps = plan_verification_steps(
        crates=crates,
        crate_arg=args.crate,
        test_filter=args.test_filter,
        check_only=check_only,
        clippy=clippy,
        smoke=args.smoke,
        verbose=args.verbose,
    )

    for label, cmd in steps:
        rc = run_step(
            label,
            cmd,
            env=cargo_env,
            timeout=resolve_step_timeout(label, args.timeout),
        )
        if rc != 0:
            return rc

    total_elapsed = time.monotonic() - total_started
    if check_only and clippy:
        print(f"\n[PASS] Orbit GPUI clippy check succeeded ({total_elapsed:.1f}s).")
    elif check_only:
        print(f"\n[PASS] Orbit GPUI compile check succeeded ({total_elapsed:.1f}s).")
    else:
        print(f"\n[PASS] Orbit GPUI verification succeeded ({total_elapsed:.1f}s).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
