#!/usr/bin/env python3
"""Helper CLI for manual dev-mode testing of Orbit GPUI settings."""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import subprocess
import sys
from pathlib import Path
from typing import Any


def resolve_dev_config_dir(override: str | None = None) -> Path:
    if override:
        return Path(override)
    env_dir = os.environ.get("ORBIT_CONFIG_DIR")
    if env_dir:
        return Path(env_dir)
    return Path.home() / ".orbit-dev"


def seed_logs(config_dir: Path, count: int) -> list[Path]:
    logs_dir = config_dir / "logs"
    logs_dir.mkdir(parents=True, exist_ok=True)
    today = dt.date.today()
    created: list[Path] = []
    for offset in range(1, max(count, 0) + 1):
        day = today - dt.timedelta(days=offset)
        path = logs_dir / f"orbit.log.{day.isoformat()}"
        path.write_text(f"synthetic orbit dev log for {day.isoformat()}\n", encoding="utf-8")
        created.append(path)
    return created


def clean_dev_autostart(config_dir: Path) -> bool:
    target = config_dir / "autostart-dev.json"
    if target.exists():
        target.unlink()
        return True
    return False


def inspect_dev_state(config_dir: Path) -> dict[str, Any]:
    config_path = config_dir / "config.json"
    autostart_path = config_dir / "autostart-dev.json"
    logs_dir = config_dir / "logs"

    config_data: Any = None
    if config_path.exists():
        try:
            config_data = json.loads(config_path.read_text(encoding="utf-8"))
        except json.JSONDecodeError as exc:
            config_data = f"<invalid json: {exc}>"

    autostart_data: Any = None
    if autostart_path.exists():
        try:
            autostart_data = json.loads(autostart_path.read_text(encoding="utf-8"))
        except json.JSONDecodeError as exc:
            autostart_data = f"<invalid json: {exc}>"

    log_files: list[str] = []
    if logs_dir.exists():
        log_files = sorted(
            p.name
            for p in logs_dir.iterdir()
            if p.is_file() and (p.name == "orbit.log" or p.name.startswith("orbit.log."))
        )

    return {
        "config_dir": str(config_dir),
        "config_path": str(config_path),
        "config": config_data,
        "autostart_dev_path": str(autostart_path),
        "autostart_dev": autostart_data,
        "logs_dir": str(logs_dir),
        "log_count": len(log_files),
        "log_files": log_files,
    }


def run_hidden(real_autostart: bool) -> int:
    env = os.environ.copy()
    env["ORBIT_DEV"] = "1"
    if real_autostart:
        env["ORBIT_ALLOW_DEV_AUTOSTART"] = "1"
    cmd = ["cargo", "run", "-p", "orbit-gpui", "--", "--hidden"]
    return subprocess.call(cmd, env=env)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Inspect and exercise Orbit GPUI settings in isolated ~/.orbit-dev mode."
    )
    parser.add_argument(
        "--config-dir",
        help="Override dev config directory (defaults to ORBIT_CONFIG_DIR or ~/.orbit-dev).",
    )
    parser.add_argument(
        "--inspect",
        action="store_true",
        help="Print ~/.orbit-dev/config.json, autostart-dev.json, and logs/ summary.",
    )
    parser.add_argument(
        "--seed-logs",
        type=int,
        metavar="N",
        help="Create N synthetic orbit.log.YYYY-MM-DD archive files in ~/.orbit-dev/logs/.",
    )
    parser.add_argument(
        "--clean-dev-autostart",
        action="store_true",
        help="Remove ~/.orbit-dev/autostart-dev.json.",
    )
    parser.add_argument(
        "--run-hidden",
        action="store_true",
        help="Launch `cargo run -p orbit-gpui -- --hidden` in dev mode.",
    )
    parser.add_argument(
        "--real-autostart",
        action="store_true",
        help="When combined with --run-hidden, sets ORBIT_ALLOW_DEV_AUTOSTART=1.",
    )

    args = parser.parse_args(argv)
    config_dir = resolve_dev_config_dir(args.config_dir)

    if args.seed_logs is not None:
        created = seed_logs(config_dir, args.seed_logs)
        print(f"Seeded {len(created)} synthetic log archive(s) in {config_dir / 'logs'}")

    if args.clean_dev_autostart:
        removed = clean_dev_autostart(config_dir)
        status = "Removed" if removed else "Not present"
        print(f"{status}: {config_dir / 'autostart-dev.json'}")

    if args.inspect or not (
        args.seed_logs is not None or args.clean_dev_autostart or args.run_hidden
    ):
        print(json.dumps(inspect_dev_state(config_dir), indent=2))

    if args.run_hidden:
        return run_hidden(args.real_autostart)

    return 0


if __name__ == "__main__":
    sys.exit(main())
