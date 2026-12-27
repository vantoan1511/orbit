#!/usr/bin/env python3
"""Deploy, inspect, and clean up sample microservices apps for local Orbit testing."""

from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ALL_APPS = ("boutique", "podinfo", "otel-demo")
DEFAULT_INGRESS_CLASS = "nginx"

BOUTIQUE_NAMESPACE = "boutique"
BOUTIQUE_MANIFEST_URL = (
    "https://raw.githubusercontent.com/GoogleCloudPlatform/microservices-demo/main/release/kubernetes-manifests.yaml"
)
BOUTIQUE_HOST = "boutique.localhost"

PODINFO_NAMESPACE = "podinfo"
PODINFO_REPO_NAME = "podinfo"
PODINFO_REPO_URL = "https://stefanprodan.github.io/podinfo"
PODINFO_CHART = "podinfo/podinfo"
PODINFO_HOST = "podinfo.localhost"
PODINFO_REPLICAS = 2

OTEL_NAMESPACE = "otel-demo"
OTEL_REPO_NAME = "open-telemetry"
OTEL_REPO_URL = "https://open-telemetry.github.io/opentelemetry-helm-charts"
OTEL_CHART = "open-telemetry/opentelemetry-demo"
OTEL_CLUSTER_ROLES = ("grafana-clusterrole", "otel-collector", "prometheus")
OTEL_CLUSTER_ROLE_BINDINGS = ("grafana-clusterrolebinding", "otel-collector", "prometheus")

_DOC_SPLIT_RE = re.compile(r"(?m)^---\s*$")
_DAEMONSET_RE = re.compile(r"^kind:\s*DaemonSet\s*$", re.M)
_SCALABLE_RE = re.compile(r"^kind:\s*(Deployment|StatefulSet)\s*$", re.M)
_TOP_SPEC_RE = re.compile(r"^spec:\s*$", re.M)
_SPEC_REPLICAS_RE = re.compile(r"^  replicas:\s*\d+\s*$", re.M)


def find_tool(name: str) -> str:
    """Verify a required CLI binary is on PATH and return its bare name.

    Returning the bare name avoids breaking Rancher Desktop's Windows kubectl
    shim when shutil.which resolves it to an uppercase `.EXE` path.
    """
    if shutil.which(name):
        return name
    raise FileNotFoundError(f"Required tool '{name}' not found on PATH.")


def resolve_apps(raw_apps: list[str] | None) -> list[str]:
    """Expand and validate requested app names, preserving order without duplicates."""
    if not raw_apps:
        return list(ALL_APPS)

    resolved: list[str] = []
    seen: set[str] = set()
    for item in raw_apps:
        for part in item.split(","):
            name = part.strip()
            if not name:
                continue
            if name not in ALL_APPS:
                allowed = ", ".join(ALL_APPS)
                raise ValueError(f"Unknown app '{name}'. Choose from: {allowed}")
            if name not in seen:
                resolved.append(name)
                seen.add(name)
    if not resolved:
        raise ValueError(f"No apps specified. Choose from: {', '.join(ALL_APPS)}")
    return resolved


def _with_context(cmd: list[str], context: str | None, *, tool: str) -> list[str]:
    if not context:
        return cmd
    flag = "--context" if tool == "kubectl" else "--kube-context"
    return [cmd[0], flag, context, *cmd[1:]]


def _run(
    cmd: list[str],
    *,
    input_text: str | None = None,
    capture: bool = False,
    check: bool = True,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        cmd,
        input=input_text,
        text=True,
        capture_output=capture,
        check=check,
    )


def build_boutique_ingress_manifest(ingress_class: str, host: str) -> str:
    return f"""apiVersion: networking.k8s.io/v1
kind: Ingress
metadata:
  name: frontend-ingress
  namespace: {BOUTIQUE_NAMESPACE}
spec:
  ingressClassName: {ingress_class}
  rules:
    - host: {host}
      http:
        paths:
          - path: /
            pathType: Prefix
            backend:
              service:
                name: frontend
                port:
                  number: 80
"""


def patch_otel_demo_manifest(manifest: str) -> tuple[str, int, int]:
    """Scale every Deployment/StatefulSet to 0 replicas and drop DaemonSets."""
    if not manifest.strip():
        return "", 0, 0

    docs = _DOC_SPLIT_RE.split(manifest)
    out: list[str] = []
    workload_count = 0
    skipped_ds = 0

    for doc in docs:
        stripped = doc.strip()
        if not stripped:
            continue
        if _DAEMONSET_RE.search(stripped):
            skipped_ds += 1
            continue
        if _SCALABLE_RE.search(stripped):
            workload_count += 1
            match = _TOP_SPEC_RE.search(stripped)
            if match:
                head, tail = stripped[: match.end()], stripped[match.end() :]
                if _SPEC_REPLICAS_RE.search(tail):
                    tail = _SPEC_REPLICAS_RE.sub("  replicas: 0", tail, count=1)
                else:
                    tail = "\n  replicas: 0" + tail
                stripped = head + tail
        out.append(stripped)

    return "\n---\n".join(out) + "\n", workload_count, skipped_ds


def _ensure_namespace(
    kubectl_bin: str,
    namespace: str,
    context: str | None,
    *,
    dry_run: bool,
) -> None:
    if dry_run:
        print(f"kubectl create namespace {namespace} --dry-run=client -o yaml | kubectl apply -f -")
        return
    rendered = _run(
        _with_context(
            [kubectl_bin, "create", "namespace", namespace, "--dry-run=client", "-o", "yaml"],
            context,
            tool="kubectl",
        ),
        capture=True,
    )
    _run(
        _with_context([kubectl_bin, "apply", "-f", "-"], context, tool="kubectl"),
        input_text=rendered.stdout,
    )


def _ensure_helm_repo(
    helm_bin: str,
    name: str,
    url: str,
    *,
    dry_run: bool,
) -> None:
    if dry_run:
        print(f"{helm_bin} repo add {name} {url} --force-update")
        print(f"{helm_bin} repo update {name}")
        return
    _run([helm_bin, "repo", "add", name, url, "--force-update"])
    _run([helm_bin, "repo", "update", name])


def _up_boutique(kubectl_bin: str, args: argparse.Namespace) -> None:
    print("==> Setting up Online Boutique (namespace: boutique)...")
    _ensure_namespace(kubectl_bin, BOUTIQUE_NAMESPACE, args.context, dry_run=args.dry_run)
    apply_cmd = _with_context(
        [kubectl_bin, "apply", "-n", BOUTIQUE_NAMESPACE, "-f", BOUTIQUE_MANIFEST_URL],
        args.context,
        tool="kubectl",
    )
    ingress_cmd = _with_context([kubectl_bin, "apply", "-f", "-"], args.context, tool="kubectl")
    wait_cmd = _with_context(
        [
            kubectl_bin,
            "wait",
            "--for=condition=Available",
            "deployment",
            "--all",
            "-n",
            BOUTIQUE_NAMESPACE,
            "--timeout=180s",
        ],
        args.context,
        tool="kubectl",
    )
    if args.dry_run:
        print(" ".join(apply_cmd))
        print(" ".join(ingress_cmd), f"# frontend-ingress -> {BOUTIQUE_HOST}")
        if not args.no_wait:
            print(" ".join(wait_cmd))
        return

    _run(apply_cmd)
    _run(
        ingress_cmd,
        input_text=build_boutique_ingress_manifest(args.ingress_class, BOUTIQUE_HOST),
    )
    if not args.no_wait:
        _run(wait_cmd)
    print(f"    Ready: http://{BOUTIQUE_HOST}")


def _up_podinfo(helm_bin: str, args: argparse.Namespace) -> None:
    print("==> Setting up Podinfo (namespace: podinfo)...")
    _ensure_helm_repo(helm_bin, PODINFO_REPO_NAME, PODINFO_REPO_URL, dry_run=args.dry_run)
    cmd = _with_context(
        [
            helm_bin,
            "upgrade",
            "--install",
            "podinfo",
            PODINFO_CHART,
            "--namespace",
            PODINFO_NAMESPACE,
            "--create-namespace",
            "--set",
            f"replicaCount={PODINFO_REPLICAS}",
            "--set",
            "ingress.enabled=true",
            "--set",
            f"ingress.className={args.ingress_class}",
            "--set",
            f"ingress.hosts[0].host={PODINFO_HOST}",
            "--set",
            "ingress.hosts[0].paths[0].path=/",
            "--set",
            "ingress.hosts[0].paths[0].pathType=Prefix",
        ],
        args.context,
        tool="helm",
    )
    if not args.no_wait:
        cmd.extend(["--wait", "--timeout", "120s"])
    if args.dry_run:
        print(" ".join(cmd))
        return
    _run(cmd)
    print(f"    Ready: http://{PODINFO_HOST}")


def _up_otel_demo(helm_bin: str, kubectl_bin: str, args: argparse.Namespace) -> None:
    print("==> Setting up OpenTelemetry Demo scaled to 0 (namespace: otel-demo)...")
    _ensure_helm_repo(helm_bin, OTEL_REPO_NAME, OTEL_REPO_URL, dry_run=args.dry_run)
    _ensure_namespace(kubectl_bin, OTEL_NAMESPACE, args.context, dry_run=args.dry_run)
    template_cmd = [helm_bin, "template", "otel-demo", OTEL_CHART, "-n", OTEL_NAMESPACE]
    apply_cmd_preview = _with_context(
        [kubectl_bin, "apply", "--server-side", "-n", OTEL_NAMESPACE, "-f", "<patched-yaml>"],
        args.context,
        tool="kubectl",
    )
    if args.dry_run:
        print(" ".join(template_cmd), "| patch replicas=0 (skip DaemonSet)")
        print(" ".join(apply_cmd_preview))
        return

    rendered = _run(template_cmd, capture=True)
    patched, workload_count, skipped_ds = patch_otel_demo_manifest(rendered.stdout)
    print(
        f"    Patched {workload_count} Deployments/StatefulSets to replicas: 0; "
        f"skipped {skipped_ds} DaemonSet(s)"
    )

    with tempfile.NamedTemporaryFile(
        mode="w", suffix=".yaml", encoding="utf-8", delete=False
    ) as tmp:
        tmp.write(patched)
        tmp_path = Path(tmp.name)
    try:
        _run(
            _with_context(
                [kubectl_bin, "apply", "--server-side", "-n", OTEL_NAMESPACE, "-f", str(tmp_path)],
                args.context,
                tool="kubectl",
            )
        )
    finally:
        tmp_path.unlink(missing_ok=True)


def _down_boutique(kubectl_bin: str, args: argparse.Namespace) -> None:
    print("==> Removing Online Boutique (namespace: boutique)...")
    cmd = _with_context(
        [kubectl_bin, "delete", "namespace", BOUTIQUE_NAMESPACE, "--ignore-not-found"],
        args.context,
        tool="kubectl",
    )
    if args.dry_run:
        print(" ".join(cmd))
        return
    _run(cmd)


def _down_podinfo(helm_bin: str, kubectl_bin: str, args: argparse.Namespace) -> None:
    print("==> Removing Podinfo (namespace: podinfo)...")
    uninstall_cmd = _with_context(
        [helm_bin, "uninstall", "podinfo", "-n", PODINFO_NAMESPACE, "--ignore-not-found"],
        args.context,
        tool="helm",
    )
    ns_cmd = _with_context(
        [kubectl_bin, "delete", "namespace", PODINFO_NAMESPACE, "--ignore-not-found"],
        args.context,
        tool="kubectl",
    )
    if args.dry_run:
        print(" ".join(uninstall_cmd))
        print(" ".join(ns_cmd))
        return
    _run(uninstall_cmd)
    _run(ns_cmd)


def _down_otel_demo(kubectl_bin: str, args: argparse.Namespace) -> None:
    print("==> Removing OpenTelemetry Demo (namespace: otel-demo + RBAC)...")
    cmds = [
        _with_context(
            [kubectl_bin, "delete", "namespace", OTEL_NAMESPACE, "--ignore-not-found"],
            args.context,
            tool="kubectl",
        ),
        _with_context(
            [kubectl_bin, "delete", "clusterrole", *OTEL_CLUSTER_ROLES, "--ignore-not-found"],
            args.context,
            tool="kubectl",
        ),
        _with_context(
            [
                kubectl_bin,
                "delete",
                "clusterrolebinding",
                *OTEL_CLUSTER_ROLE_BINDINGS,
                "--ignore-not-found",
            ],
            args.context,
            tool="kubectl",
        ),
    ]
    if args.dry_run:
        for cmd in cmds:
            print(" ".join(cmd))
        return
    for cmd in cmds:
        _run(cmd)


def cmd_up(args: argparse.Namespace) -> int:
    apps = resolve_apps(args.apps)
    kubectl_bin = find_tool("kubectl")
    helm_bin = find_tool("helm") if any(a in apps for a in ("podinfo", "otel-demo")) else ""

    for app in apps:
        if app == "boutique":
            _up_boutique(kubectl_bin, args)
        elif app == "podinfo":
            _up_podinfo(helm_bin, args)
        elif app == "otel-demo":
            _up_otel_demo(helm_bin, kubectl_bin, args)
    return 0


def cmd_down(args: argparse.Namespace) -> int:
    apps = resolve_apps(args.apps)
    kubectl_bin = find_tool("kubectl")
    helm_bin = find_tool("helm") if "podinfo" in apps else ""

    for app in apps:
        if app == "boutique":
            _down_boutique(kubectl_bin, args)
        elif app == "podinfo":
            _down_podinfo(helm_bin, kubectl_bin, args)
        elif app == "otel-demo":
            _down_otel_demo(kubectl_bin, args)
    return 0


def cmd_status(args: argparse.Namespace) -> int:
    apps = resolve_apps(args.apps)
    kubectl_bin = find_tool("kubectl")
    resources_by_app = {
        "boutique": (BOUTIQUE_NAMESPACE, "pods,ingress"),
        "podinfo": (PODINFO_NAMESPACE, "pods,ingress"),
        "otel-demo": (OTEL_NAMESPACE, "deploy,sts,pods"),
    }
    for app in apps:
        namespace, resources = resources_by_app[app]
        cmd = _with_context(
            [kubectl_bin, "get", resources, "-n", namespace],
            args.context,
            tool="kubectl",
        )
        print(f"==> {app} (namespace: {namespace})")
        if args.dry_run:
            print(" ".join(cmd))
            continue
        _run(cmd, check=False)
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Deploy, inspect, and clean up sample microservices apps for Orbit testing.",
    )
    sub = parser.add_subparsers(dest="command", required=True)

    def add_common_flags(p: argparse.ArgumentParser) -> None:
        p.add_argument(
            "--apps",
            nargs="+",
            help=f"Subset of apps to target (comma- or space-separated). Choices: {', '.join(ALL_APPS)}.",
        )
        p.add_argument("--context", help="Optional kubectl/helm context name.")
        p.add_argument("--dry-run", action="store_true", help="Print commands without running them.")

    p_up = sub.add_parser("up", help="Deploy selected test apps.")
    add_common_flags(p_up)
    p_up.add_argument(
        "--ingress-class",
        default=DEFAULT_INGRESS_CLASS,
        help=f"IngressClass for boutique/podinfo (default: {DEFAULT_INGRESS_CLASS}).",
    )
    p_up.add_argument("--no-wait", action="store_true", help="Do not wait for rollouts to finish.")
    p_up.set_defaults(func=cmd_up)

    p_down = sub.add_parser("down", help="Remove selected test apps and cluster resources.")
    add_common_flags(p_down)
    p_down.set_defaults(func=cmd_down)

    p_status = sub.add_parser("status", help="Show current status for selected test apps.")
    add_common_flags(p_status)
    p_status.set_defaults(func=cmd_status)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except (FileNotFoundError, ValueError, subprocess.CalledProcessError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
