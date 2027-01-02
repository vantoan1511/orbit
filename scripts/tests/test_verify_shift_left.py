import importlib.util
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SHIFT_LEFT_PATH = REPO_ROOT / ".agents" / "scripts" / "verify_shift_left.py"

SPEC = importlib.util.spec_from_file_location("verify_shift_left", SHIFT_LEFT_PATH)
assert SPEC is not None and SPEC.loader is not None
verify_shift_left = importlib.util.module_from_spec(SPEC)
sys.modules["verify_shift_left"] = verify_shift_left
SPEC.loader.exec_module(verify_shift_left)


class TestVerifyShiftLeft(unittest.TestCase):
    def test_flags_orbit_shell_new_in_gpui_tests(self) -> None:
        path = REPO_ROOT / "src-gpui" / "src" / "tests" / "main.rs"
        content = "let shell = OrbitShell::new(&config, window, cx);\n"
        violations = verify_shift_left.check_gpui_test_isolation(path, content)
        self.assertEqual(len(violations), 1)
        self.assertIn("OrbitShell::new_for_test", violations[0].suggestion)

    def test_allows_orbit_shell_new_for_test_in_gpui_tests(self) -> None:
        path = REPO_ROOT / "src-gpui" / "src" / "tests" / "main.rs"
        content = "let shell = OrbitShell::new_for_test(&config, window, cx);\n"
        violations = verify_shift_left.check_gpui_test_isolation(path, content)
        self.assertEqual(violations, [])

    def test_allows_orbit_shell_new_in_production_app_code(self) -> None:
        path = REPO_ROOT / "src-gpui" / "src" / "main.rs"
        content = "let shell = OrbitShell::new(&config, window, cx);\n"
        violations = verify_shift_left.check_gpui_test_isolation(path, content)
        self.assertEqual(violations, [])

    def test_flags_orbit_shell_new_inside_inline_cfg_test_module(self) -> None:
        path = REPO_ROOT / "src-gpui" / "src" / "app" / "shell.rs"
        content = (
            "pub fn prod() { OrbitShell::new(&cfg, w, cx); }\n"
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    fn t() { OrbitShell::new(&cfg, w, cx); }\n"
            "}\n"
        )
        violations = verify_shift_left.check_gpui_test_isolation(path, content)
        self.assertEqual(len(violations), 1)
        self.assertEqual(violations[0].line, 4)

    def test_ignores_commented_or_explicitly_ignored_orbit_shell_new(self) -> None:
        path = REPO_ROOT / "src-gpui" / "src" / "tests" / "main.rs"
        content = (
            "// OrbitShell::new(&config, window, cx);\n"
            "let shell = OrbitShell::new(&config, window, cx); // shift-left-ignore\n"
        )
        violations = verify_shift_left.check_gpui_test_isolation(path, content)
        self.assertEqual(violations, [])

    def test_allows_hex_tokens_in_website_tokens_css(self) -> None:
        path = REPO_ROOT / "website" / "styles" / "tokens.css"
        content = ":root { --bg-app: #0b0d0f; }\n"
        violations = verify_shift_left.check_design_tokens(path, content)
        self.assertEqual(violations, [])

    def test_flags_hardcoded_hex_in_website_main_css(self) -> None:
        path = REPO_ROOT / "website" / "styles" / "main.css"
        content = "body { color: #ffffff; }\n"
        violations = verify_shift_left.check_design_tokens(path, content)
        self.assertEqual(len(violations), 1)
        self.assertIn("#ffffff", violations[0].rule)


if __name__ == "__main__":
    unittest.main()
