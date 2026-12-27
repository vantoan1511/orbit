import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import dev_test_apps


class TestDevTestApps(unittest.TestCase):
    def test_find_tool_returns_bare_name_and_raises_when_missing(self) -> None:
        with mock.patch.object(dev_test_apps.shutil, "which", return_value=r"C:\bin\kubectl.EXE"):
            self.assertEqual(dev_test_apps.find_tool("kubectl"), "kubectl")
        with mock.patch.object(dev_test_apps.shutil, "which", return_value=None):
            with self.assertRaises(FileNotFoundError):
                dev_test_apps.find_tool("kubectl")

    def test_resolve_apps_defaults_and_custom(self) -> None:
        self.assertEqual(
            dev_test_apps.resolve_apps(None),
            ["boutique", "podinfo", "otel-demo"],
        )
        self.assertEqual(
            dev_test_apps.resolve_apps(["podinfo", "boutique"]),
            ["podinfo", "boutique"],
        )
        self.assertEqual(
            dev_test_apps.resolve_apps(["boutique,podinfo", "podinfo"]),
            ["boutique", "podinfo"],
        )

    def test_resolve_apps_rejects_unknown_app(self) -> None:
        with self.assertRaises(ValueError):
            dev_test_apps.resolve_apps(["unknown-app"])

    def test_build_boutique_ingress_manifest(self) -> None:
        manifest = dev_test_apps.build_boutique_ingress_manifest("nginx", "boutique.localhost")
        self.assertIn("kind: Ingress", manifest)
        self.assertIn("namespace: boutique", manifest)
        self.assertIn("ingressClassName: nginx", manifest)
        self.assertIn("host: boutique.localhost", manifest)
        self.assertIn("name: frontend", manifest)

    def test_patch_otel_demo_manifest_scales_workloads_and_skips_daemonset(self) -> None:
        sample = """---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: frontend
spec:
  replicas: 2
  selector:
    matchLabels:
      app: frontend
---
apiVersion: apps/v1
kind: StatefulSet
metadata:
  name: opensearch
spec:
  serviceName: opensearch
---
apiVersion: apps/v1
kind: DaemonSet
metadata:
  name: otel-collector-agent
spec:
  selector:
    matchLabels:
      app: agent
---
apiVersion: v1
kind: Service
metadata:
  name: frontend
spec:
  ports:
    - port: 8080
"""
        patched_yaml, workload_count, skipped_ds = dev_test_apps.patch_otel_demo_manifest(sample)
        self.assertEqual(workload_count, 2)
        self.assertEqual(skipped_ds, 1)
        self.assertNotIn("kind: DaemonSet", patched_yaml)
        self.assertNotIn("replicas: 2", patched_yaml)
        self.assertEqual(patched_yaml.count("  replicas: 0"), 2)
        self.assertIn("kind: Service", patched_yaml)

    def test_patch_otel_demo_manifest_handles_empty_input(self) -> None:
        patched_yaml, workload_count, skipped_ds = dev_test_apps.patch_otel_demo_manifest("")
        self.assertEqual(workload_count, 0)
        self.assertEqual(skipped_ds, 0)
        self.assertEqual(patched_yaml, "")

    def test_with_context_appends_kube_context_flag(self) -> None:
        self.assertEqual(
            dev_test_apps._with_context(["kubectl", "get", "pods"], None, tool="kubectl"),
            ["kubectl", "get", "pods"],
        )
        self.assertEqual(
            dev_test_apps._with_context(["kubectl", "get", "pods"], "rancher-desktop", tool="kubectl"),
            ["kubectl", "--context", "rancher-desktop", "get", "pods"],
        )
        self.assertEqual(
            dev_test_apps._with_context(["helm", "upgrade"], "rancher-desktop", tool="helm"),
            ["helm", "--kube-context", "rancher-desktop", "upgrade"],
        )

    def test_up_down_status_dry_run_do_not_invoke_subprocess(self) -> None:
        with (
            mock.patch.object(dev_test_apps, "find_tool", side_effect=lambda name: f"/bin/{name}"),
            mock.patch.object(subprocess, "run") as run_mock,
        ):
            rc_up = dev_test_apps.main(["up", "--dry-run"])
            rc_down = dev_test_apps.main(["down", "--dry-run"])
            rc_status = dev_test_apps.main(["status", "--dry-run"])

        self.assertEqual(rc_up, 0)
        self.assertEqual(rc_down, 0)
        self.assertEqual(rc_status, 0)
        run_mock.assert_not_called()

    def test_down_cleans_otel_cluster_scoped_resources(self) -> None:
        calls: list[list[str]] = []

        def fake_run(cmd: list[str], **_: object) -> subprocess.CompletedProcess[str]:
            calls.append(cmd)
            return subprocess.CompletedProcess(args=cmd, returncode=0, stdout="", stderr="")

        with (
            mock.patch.object(dev_test_apps, "find_tool", side_effect=lambda name: f"/bin/{name}"),
            mock.patch.object(subprocess, "run", side_effect=fake_run),
        ):
            rc = dev_test_apps.main(["down", "--apps", "otel-demo"])

        self.assertEqual(rc, 0)
        self.assertTrue(any("namespace" in c and "otel-demo" in c for c in calls))
        self.assertTrue(any("clusterrole" in c and "grafana-clusterrole" in c for c in calls))
        self.assertTrue(
            any("clusterrolebinding" in c and "grafana-clusterrolebinding" in c for c in calls)
        )


if __name__ == "__main__":
    unittest.main()
