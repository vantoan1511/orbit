#!/usr/bin/env python3
"""Combined micro-validation helper for Orbit Rust/GPUI changes.

Runs shift-left pre-flight checks, auto-selected (or explicit) cargo tests,
and optional clippy / binary smoke checks in a single command to minimize
agent tool-call round-trips.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[2]
SHIFT_LEFT_SCRIPT = REPO_ROOT / ".agents" / "scripts" / "verify_shift_left.py"


def run_step(label: str, cmd: list[str]) -> int:
    print(f"\n==> [{label}] {' '.join(cmd)}", flush=True)
    result = subprocess.run(cmd, cwd=str(REPO_ROOT))
    if result.returncode != 0:
        print(f"[FAIL] {label} exited with code {result.returncode}", file=sys.stderr)
    return result.returncode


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
        elif path.startswith("crates/orbit-ui/") and "orbit-ui" not in crates:
            crates.append("orbit-ui")
        elif path.startswith("src-gpui/") and "orbit-gpui" not in crates:
            crates.append("orbit-gpui")
    return crates or ["orbit-gpui"]


def cargo_check_cmd(crates: list[str], verbose: bool = False) -> list[str]:
    cmd = ["cargo", "check", "--tests"]
    if not verbose:
        cmd.append("--quiet")
    for crate in crates:
        cmd.extend(["-p", crate])
    return cmd


def cargo_test_cmd(crate: str, test_filter: str | None, verbose: bool = False) -> list[str]:
    cmd = ["cargo", "test", "-p", crate]
    if crate == "orbit-gpui":
        # orbit-gpui is a binary-only crate ([[bin]] name = "orbit").
        cmd.extend(["--bin", "orbit"])
    if not verbose:
        # cargo test --quiet suppresses both Cargo progress lines and libtest per-test lines.
        cmd.append("--quiet")
    if test_filter:
        cmd.append(test_filter)
    return cmd


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run Orbit GPUI/Rust micro-validation.")
    parser.add_argument(
        "--crate",
        choices=["auto", "orbit-gpui", "orbit-core", "orbit-ui", "all"],
        default="auto",
        help="Target crate(s) to test (default: auto from git status).",
    )
    parser.add_argument(
        "--filter",
        dest="test_filter",
        default=None,
        help="Optional cargo test name filter.",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Run fast compile check (cargo check --tests) only and skip running tests/clippy.",
    )
    parser.add_argument(
        "--clippy",
        action="store_true",
        help="Also run cargo clippy --workspace --all-targets.",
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
    args = parser.parse_args(argv)

    if not args.skip_shift_left and SHIFT_LEFT_SCRIPT.exists():
        rc = run_step("shift-left", [sys.executable, str(SHIFT_LEFT_SCRIPT), "--changed"])
        if rc != 0:
            return rc

    if args.crate == "auto":
        crates = detect_changed_crates()
    elif args.crate == "all":
        crates = ["orbit-core", "orbit-ui", "orbit-gpui"]
    else:
        crates = [args.crate]

    if args.check:
        rc = run_step("check", cargo_check_cmd(crates, verbose=args.verbose))
        if rc != 0:
            return rc
        print("\n[PASS] Orbit GPUI compile check succeeded.")
        return 0

    if len(crates) > 1 or args.clippy:
        # Fail fast on compile errors before running slower multi-crate test suites or clippy.
        rc = run_step("check", cargo_check_cmd(crates, verbose=args.verbose))
        if rc != 0:
            return rc

    if args.smoke:
        smoke_cmd = ["cargo", "check", "-p", "orbit-gpui", "--bin", "orbit"]
        if not args.verbose:
            smoke_cmd.append("--quiet")
        rc = run_step("gpui-smoke", smoke_cmd)
        if rc != 0:
            return rc

    for crate in crates:
        rc = run_step(f"test:{crate}", cargo_test_cmd(crate, args.test_filter, verbose=args.verbose))
        if rc != 0:
            return rc

    if args.clippy:
        clippy_cmd = ["cargo", "clippy", "--workspace", "--all-targets"]
        if not args.verbose:
            clippy_cmd.append("--quiet")
        rc = run_step("clippy", clippy_cmd)
        if rc != 0:
            return rc

    print("\n[PASS] Orbit GPUI verification succeeded.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
