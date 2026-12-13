import json
import tempfile
import unittest
from pathlib import Path
import sys

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import dev_test_settings


class TestDevTestSettings(unittest.TestCase):
    def test_seed_logs_and_inspect(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            config_dir = Path(tmp)
            created = dev_test_settings.seed_logs(config_dir, 4)
            self.assertEqual(len(created), 4)
            for path in created:
                self.assertTrue(path.exists())
                self.assertTrue(path.name.startswith("orbit.log."))

            (config_dir / "config.json").write_text(
                json.dumps({"maxLogFiles": 10}), encoding="utf-8"
            )
            (config_dir / "autostart-dev.json").write_text(
                json.dumps({"Orbit Dev": '"orbit.exe" --hidden'}), encoding="utf-8"
            )

            report = dev_test_settings.inspect_dev_state(config_dir)
            self.assertEqual(report["config_dir"], str(config_dir))
            self.assertEqual(report["log_count"], 4)
            self.assertIsNotNone(report["config"])
            self.assertIsNotNone(report["autostart_dev"])

            removed = dev_test_settings.clean_dev_autostart(config_dir)
            self.assertTrue(removed)
            self.assertFalse((config_dir / "autostart-dev.json").exists())
            self.assertFalse(dev_test_settings.clean_dev_autostart(config_dir))


if __name__ == "__main__":
    unittest.main()
