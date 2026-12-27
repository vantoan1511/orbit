import json
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import dev_test_clusters


class TestDevTestClusters(unittest.TestCase):
    def test_resolve_cluster_names_defaults_and_custom(self) -> None:
        self.assertEqual(
            dev_test_clusters.resolve_cluster_names(count=2, prefix="orbit-tiny", names=None),
            ["orbit-tiny-a", "orbit-tiny-b"],
        )
        self.assertEqual(
            dev_test_clusters.resolve_cluster_names(count=3, prefix="tiny", names=None),
            ["tiny-a", "tiny-b", "tiny-c"],
        )
        self.assertEqual(
            dev_test_clusters.resolve_cluster_names(count=5, prefix="ignored", names=["one", "two"]),
            ["one", "two"],
        )

    def test_resolve_cluster_names_rejects_invalid_inputs(self) -> None:
        with self.assertRaises(ValueError):
            dev_test_clusters.resolve_cluster_names(count=0, prefix="orbit-tiny", names=None)
        with self.assertRaises(ValueError):
            dev_test_clusters.resolve_cluster_names(count=27, prefix="orbit-tiny", names=None)
        with self.assertRaises(ValueError):
            dev_test_clusters.resolve_cluster_names(count=1, prefix="Bad_Prefix", names=None)
        with self.assertRaises(ValueError):
            dev_test_clusters.resolve_cluster_names(count=1, prefix="orbit-tiny", names=["UPPER"])

    def test_build_create_command_flags(self) -> None:
        cmd = dev_test_clusters.build_create_command("k3d.exe", "orbit-tiny-a", loopback=False)
        self.assertEqual(cmd[:4], ["k3d.exe", "cluster", "create", "orbit-tiny-a"])
        self.assertIn("--no-lb", cmd)
        self.assertIn("--kubeconfig-switch-context=false", cmd)
        self.assertIn("--wait", cmd)
        self.assertNotIn("--api-port", cmd)

        loopback_cmd = dev_test_clusters.build_create_command("k3d", "orbit-tiny-b", loopback=True)
        idx = loopback_cmd.index("--api-port")
        self.assertEqual(loopback_cmd[idx + 1], "127.0.0.1:0")

    def test_build_workload_manifest_contains_unique_namespace_and_app(self) -> None:
        manifest = dev_test_clusters.build_workload_manifest("orbit-tiny-a")
        self.assertIn("name: orbit-tiny-a", manifest)
        self.assertIn("namespace: orbit-tiny-a", manifest)
        self.assertIn("app: orbit-tiny-a", manifest)
        self.assertIn("busybox:1.36", manifest)
        self.assertIn("containerPort: 8080", manifest)

    def test_list_matching_clusters_filters_by_prefix(self) -> None:
        fake_output = json.dumps(
            [
                {"name": "orbit-tiny-a"},
                {"name": "orbit-tiny-b"},
                {"name": "other-cluster"},
            ]
        )
        completed = subprocess.CompletedProcess(
            args=["k3d", "cluster", "list", "-o", "json"],
            returncode=0,
            stdout=fake_output,
            stderr="",
        )
        with mock.patch.object(subprocess, "run", return_value=completed):
            matched = dev_test_clusters.list_matching_clusters("k3d", "orbit-tiny")
        self.assertEqual(matched, ["orbit-tiny-a", "orbit-tiny-b"])

    def test_up_and_down_dry_run_do_not_invoke_subprocess(self) -> None:
        with (
            mock.patch.object(dev_test_clusters, "find_tool", side_effect=lambda name: f"/bin/{name}"),
            mock.patch.object(subprocess, "run") as run_mock,
        ):
            rc_up = dev_test_clusters.main(["up", "--count", "2", "--loopback", "--dry-run"])
            rc_down = dev_test_clusters.main(
                ["down", "--names", "orbit-tiny-a", "orbit-tiny-b", "--dry-run"]
            )

        self.assertEqual(rc_up, 0)
        self.assertEqual(rc_down, 0)
        run_mock.assert_not_called()

    def test_down_with_no_matching_clusters_exits_zero(self) -> None:
        completed = subprocess.CompletedProcess(
            args=["k3d", "cluster", "list", "-o", "json"],
            returncode=0,
            stdout="[]",
            stderr="",
        )
        with (
            mock.patch.object(dev_test_clusters, "find_tool", return_value="/bin/k3d"),
            mock.patch.object(subprocess, "run", return_value=completed) as run_mock,
        ):
            rc = dev_test_clusters.main(["down", "--prefix", "orbit-tiny"])

        self.assertEqual(rc, 0)
        self.assertEqual(run_mock.call_count, 1)


if __name__ == "__main__":
    unittest.main()
