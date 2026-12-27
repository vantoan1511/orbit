#!/usr/bin/env python3
"""Create, inspect, and clean up lightweight local k3d clusters for Orbit multi-cluster testing."""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import string
import subprocess
import sys
from pathlib import Path

DEFAULT_PREFIX = "orbit-tiny"
DEFAULT_COUNT = 2
CLUSTER_NAME_RE = re.compile(r"^[a-z0-9][a-z0-9-]{0,30}$")
DISABLED_COMPONENTS = ("traefik", "servicelb", "metrics-server")


def find_tool(name: str) -> str:
    """Locate a required CLI binary, including Windows WinGet package paths for k3d."""
    found = shutil.which(name)
    if found:
        return found

    if os.name == "nt" and name == "k3d":
        local_app_data = os.environ.get("LOCALAPPDATA")
        if local_app_data:
            link = Path(local_app_data) / "Microsoft" / "WinGet" / "Links" / "k3d.exe"
            if link.is_file():
                return str(link)
            packages_dir = Path(local_app_data) / "Microsoft" / "WinGet" / "Packages"
            if packages_dir.is_dir():
                for candidate in sorted(packages_dir.rglob("k3d.exe")):
                    if candidate.is_file():
                        return str(candidate)

    raise FileNotFoundError(
        f"Required tool '{name}' not found on PATH. Install k3d (e.g. `winget install k3d.k3d`)."
    )


def validate_cluster_name(name: str) -> str:
    if not CLUSTER_NAME_RE.match(name):
        raise ValueError(
            f"Invalid cluster name '{name}': must match {CLUSTER_NAME_RE.pattern}"
        )
    return name


def resolve_cluster_names(
    count: int,
    prefix: str,
    names: list[str] | None,
) -> list[str]:
    if names:
        return [validate_cluster_name(n) for n in names]

    validate_cluster_name(prefix)
    if count < 1 or count > len(string.ascii_lowercase):
        raise ValueError(f"--count must be between 1 and {len(string.ascii_lowercase)}")

    return [validate_cluster_name(f"{prefix}-{string.ascii_lowercase[i]}") for i in range(count)]


def build_create_command(k3d_bin: str, name: str, *, loopback: bool) -> list[str]:
    cmd = [k3d_bin, "cluster", "create", name, "--no-lb"]
    if loopback:
        cmd.extend(["--api-port", "127.0.0.1:0"])
    for component in DISABLED_COMPONENTS:
        cmd.extend(["--k3s-arg", f"--disable={component}@server:0"])
    cmd.extend(["--kubeconfig-switch-context=false", "--wait"])
    return cmd


def build_workload_manifest(name: str) -> str:
    """Return a minimal Namespace + Deployment + Service for testing logs, terminal, and port-forward."""
    return f"""apiVersion: v1
kind: Namespace
metadata:
  name: {name}
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: {name}
  namespace: {name}
spec:
  replicas: 1
  selector:
    matchLabels:
      app: {name}
  template:
    metadata:
      labels:
        app: {name}
    spec:
      containers:
        - name: app
          image: busybox:1.36
          ports:
            - containerPort: 8080
          command:
            - sh
            - -c
            - |
              mkdir -p /www
              echo "hello from k3d-{name}" > /www/index.html
              httpd -p 8080 -h /www
              i=0
              while true; do i=$((i+1)); echo "[{name}] tick $i $(date -u +%H:%M:%S)"; sleep 3; done
          resources:
            requests:
              cpu: 10m
              memory: 16Mi
---
apiVersion: v1
kind: Service
metadata:
  name: {name}
  namespace: {name}
spec:
  selector:
    app: {name}
  ports:
    - port: 8080
      targetPort: 8080
"""


def _run(cmd: list[str], *, input_text: str | None = None, capture: bool = False) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        cmd,
        input=input_text,
        text=True,
        capture_output=capture,
        check=True,
    )


def list_matching_clusters(k3d_bin: str, prefix: str) -> list[str]:
    result = _run([k3d_bin, "cluster", "list", "-o", "json"], capture=True)
    raw = json.loads(result.stdout or "[]")
    if not isinstance(raw, list):
        raise ValueError("Unexpected output from `k3d cluster list -o json`")
    return sorted(
        entry["name"]
        for entry in raw
        if isinstance(entry, dict)
        and isinstance(entry.get("name"), str)
        and (entry["name"] == prefix or entry["name"].startswith(f"{prefix}-"))
    )


def _cluster_server_url(kubectl_bin: str, context: str) -> str:
    result = subprocess.run(
        [
            kubectl_bin,
            "config",
            "view",
            "--minify",
            f"--context={context}",
            "-o",
            "jsonpath={.clusters[0].cluster.server}",
        ],
        text=True,
        capture_output=True,
        check=False,
    )
    return result.stdout.strip() if result.returncode == 0 else "<unknown>"


def cmd_up(args: argparse.Namespace) -> int:
    names = resolve_cluster_names(args.count, args.prefix, args.names)
    k3d_bin = find_tool("k3d")
    kubectl_bin = find_tool("kubectl")

    for name in names:
        create_cmd = build_create_command(k3d_bin, name, loopback=args.loopback)
        if args.dry_run:
            print(" ".join(create_cmd))
            if not args.no_seed:
                print(f"{kubectl_bin} --context k3d-{name} apply -f -  # busybox:1.36 echo+httpd")
            continue

        print(f"==> Creating cluster '{name}'...")
        _run(create_cmd)

        if not args.no_seed:
            context = f"k3d-{name}"
            print(f"==> Seeding tiny workload in '{context}'...")
            _run(
                [kubectl_bin, "--context", context, "apply", "-f", "-"],
                input_text=build_workload_manifest(name),
            )
            _run(
                [
                    kubectl_bin,
                    "--context",
                    context,
                    "-n",
                    name,
                    "rollout",
                    "status",
                    f"deployment/{name}",
                    "--timeout=60s",
                ]
            )

    if not args.dry_run:
        print("Ready contexts:")
        for name in names:
            context = f"k3d-{name}"
            print(f"  - {context} ({_cluster_server_url(kubectl_bin, context)})")
    return 0


def cmd_down(args: argparse.Namespace) -> int:
    k3d_bin = find_tool("k3d")
    if args.names:
        targets = [validate_cluster_name(n) for n in args.names]
    else:
        validate_cluster_name(args.prefix)
        if args.dry_run:
            print(f"{k3d_bin} cluster delete <matching prefix '{args.prefix}'>")
            return 0
        targets = list_matching_clusters(k3d_bin, args.prefix)

    if not targets:
        print(f"No k3d clusters matched prefix '{args.prefix}'.")
        return 0

    delete_cmd = [k3d_bin, "cluster", "delete", *targets]
    if args.dry_run:
        print(" ".join(delete_cmd))
        return 0

    print(f"==> Deleting cluster(s): {', '.join(targets)}")
    _run(delete_cmd)
    return 0


def cmd_status(args: argparse.Namespace) -> int:
    validate_cluster_name(args.prefix)
    k3d_bin = find_tool("k3d")
    kubectl_bin = find_tool("kubectl")
    matches = list_matching_clusters(k3d_bin, args.prefix)
    if not matches:
        print(f"No k3d clusters matched prefix '{args.prefix}'.")
        return 0

    for name in matches:
        context = f"k3d-{name}"
        print(f"{context}\t{_cluster_server_url(kubectl_bin, context)}")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Manage tiny local k3d clusters for Orbit multi-cluster testing."
    )
    sub = parser.add_subparsers(dest="command", required=True)

    up = sub.add_parser("up", help="Create tiny k3d clusters and seed a minimal test workload.")
    up.add_argument(
        "--count",
        type=int,
        default=DEFAULT_COUNT,
        help=f"Number of clusters to create (default: {DEFAULT_COUNT}).",
    )
    up.add_argument(
        "--prefix",
        default=DEFAULT_PREFIX,
        help=f"Cluster name prefix (default: {DEFAULT_PREFIX}).",
    )
    up.add_argument(
        "--names",
        nargs="+",
        help="Explicit cluster names (overrides --count and --prefix).",
    )
    up.add_argument(
        "--loopback",
        action="store_true",
        help="Bind API port to 127.0.0.1:0 instead of k3d's default 0.0.0.0.",
    )
    up.add_argument(
        "--no-seed",
        action="store_true",
        help="Skip deploying the busybox echo+httpd workload into each cluster.",
    )
    up.add_argument(
        "--dry-run",
        action="store_true",
        help="Print commands without creating clusters.",
    )
    up.set_defaults(func=cmd_up)

    down = sub.add_parser("down", help="Delete tiny k3d clusters and their kubeconfig entries.")
    down.add_argument(
        "--prefix",
        default=DEFAULT_PREFIX,
        help=f"Delete clusters matching this prefix (default: {DEFAULT_PREFIX}).",
    )
    down.add_argument(
        "--names",
        nargs="+",
        help="Explicit cluster names to delete (overrides --prefix).",
    )
    down.add_argument(
        "--dry-run",
        action="store_true",
        help="Print commands without deleting clusters.",
    )
    down.set_defaults(func=cmd_down)

    status = sub.add_parser("status", help="List matching k3d clusters and their server URLs.")
    status.add_argument(
        "--prefix",
        default=DEFAULT_PREFIX,
        help=f"Filter clusters by prefix (default: {DEFAULT_PREFIX}).",
    )
    status.set_defaults(func=cmd_status)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return int(args.func(args))
    except (FileNotFoundError, ValueError, subprocess.CalledProcessError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
