"""Contract and behavioral tests for the Orbit marketing & SEO landing page."""

from __future__ import annotations

from html.parser import HTMLParser
import importlib.util
import json
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[2]
WEBSITE_DIR = REPO_ROOT / "website"
CANONICAL_URL = "https://vantoan1511.github.io/orbit/"


def _read_workspace_version() -> str:
    cargo_toml = (REPO_ROOT / "Cargo.toml").read_text(encoding="utf-8")
    section = cargo_toml.split("[workspace.package]", 1)[1].split("[", 1)[0]
    match = re.search(r'^version\s*=\s*"([^"]+)"', section, re.MULTILINE)
    if not match:
        raise AssertionError("Could not parse [workspace.package].version from Cargo.toml")
    return match.group(1)


class _LandingHtmlInspector(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.html_attrs: dict[str, str | None] = {}
        self.tags: list[tuple[str, dict[str, str | None]]] = []
        self.title_text = ""
        self._in_title = False
        self._in_jsonld = False
        self.jsonld_blocks: list[str] = []
        self._current_jsonld: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attr_map = dict(attrs)
        if tag == "html":
            self.html_attrs = attr_map
        self.tags.append((tag, attr_map))
        if tag == "title":
            self._in_title = True
        elif tag == "script" and attr_map.get("type") == "application/ld+json":
            self._in_jsonld = True
            self._current_jsonld = []

    def handle_endtag(self, tag: str) -> None:
        if tag == "title":
            self._in_title = False
        elif tag == "script" and self._in_jsonld:
            self._in_jsonld = False
            self.jsonld_blocks.append("".join(self._current_jsonld).strip())

    def handle_data(self, data: str) -> None:
        if self._in_title:
            self.title_text += data
        if self._in_jsonld:
            self._current_jsonld.append(data)


def _load_verify_shift_left():
    shift_left_path = REPO_ROOT / ".agents" / "scripts" / "verify_shift_left.py"
    spec = importlib.util.spec_from_file_location("verify_shift_left_web", shift_left_path)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    sys.modules["verify_shift_left_web"] = mod
    spec.loader.exec_module(mod)
    return mod


def _read_png_dimensions(path: Path) -> tuple[int, int]:
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise AssertionError(f"{path} is not a valid PNG file")
    width, height = struct.unpack(">II", data[16:24])
    return width, height


class TestWebsiteAssetBuilder(unittest.TestCase):
    EXPECTED_ASSET_FILES = (
        "favicon.ico",
        "icon-32.png",
        "apple-touch-icon.png",
        "icon-192.png",
        "logo.png",
        "og-card.png",
        "screenshots/screenshot.png",
        "screenshots/overview.png",
        "screenshots/deployments.png",
        "fonts/Inter-Regular.ttf",
        "fonts/Inter-Medium.ttf",
        "fonts/Inter-SemiBold.ttf",
        "fonts/Inter-Bold.ttf",
        "fonts/GeistMono-Regular.ttf",
        "fonts/GeistMono-Medium.ttf",
        "fonts/GeistMono-Bold.ttf",
        "fonts/OFL-Inter.txt",
        "fonts/OFL-GeistMono.txt",
    )

    def _assert_assets_complete(self, assets_dir: Path) -> None:
        for rel in self.EXPECTED_ASSET_FILES:
            target = assets_dir / rel
            self.assertTrue(target.is_file(), f"Missing website asset: {rel}")
            self.assertGreater(target.stat().st_size, 0, f"Empty website asset: {rel}")

        self.assertEqual(_read_png_dimensions(assets_dir / "icon-32.png"), (32, 32))
        self.assertEqual(_read_png_dimensions(assets_dir / "apple-touch-icon.png"), (180, 180))
        self.assertEqual(_read_png_dimensions(assets_dir / "icon-192.png"), (192, 192))
        self.assertEqual(_read_png_dimensions(assets_dir / "logo.png"), (256, 256))
        self.assertEqual(_read_png_dimensions(assets_dir / "og-card.png"), (1200, 630))

    def test_committed_website_assets_exist_with_expected_dimensions(self) -> None:
        self._assert_assets_complete(WEBSITE_DIR / "assets")

    def test_build_website_assets_generates_expected_files_and_dimensions(self) -> None:
        from scripts.build_website_assets import SCREENSHOT_FILES, build_website_assets
        from scripts.generate_msix_assets import encode_rgba_png_bytes

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            source_icon = tmp_path / "icon.png"
            source_icon.write_bytes(
                encode_rgba_png_bytes(16, 16, bytes((106, 168, 255, 255)) * (16 * 16))
            )

            shots_dir = tmp_path / "screenshots"
            shots_dir.mkdir()
            shot_bytes = encode_rgba_png_bytes(32, 18, bytes((17, 20, 25, 255)) * (32 * 18))
            for name in SCREENSHOT_FILES:
                (shots_dir / name).write_bytes(shot_bytes)

            out_dir = tmp_path / "assets"
            generated = build_website_assets(
                out_dir=out_dir,
                source_icon=source_icon,
                screenshots_dir=shots_dir,
            )
            self.assertGreater(len(generated), 0)
            self._assert_assets_complete(out_dir)


def _relative_luminance(hex_color: str) -> float:
    raw = hex_color.lstrip("#")
    if len(raw) == 3:
        raw = "".join(ch * 2 for ch in raw)
    rgb = [int(raw[i : i + 2], 16) / 255.0 for i in (0, 2, 4)]
    linear = [c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4 for c in rgb]
    return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]


def _contrast_ratio(fg_hex: str, bg_hex: str) -> float:
    l1 = _relative_luminance(fg_hex)
    l2 = _relative_luminance(bg_hex)
    hi, lo = max(l1, l2), min(l1, l2)
    return (hi + 0.05) / (lo + 0.05)


def _extract_theme_tokens(tokens_css: str) -> dict[str, dict[str, str]]:
    blocks = {
        "dark": re.search(r':root,\s*\[data-theme="dark"\]\s*\{([^}]+)\}', tokens_css, re.S),
        "light": re.search(r'\[data-theme="light"\]\s*\{([^}]+)\}', tokens_css, re.S),
    }
    parsed: dict[str, dict[str, str]] = {}
    for theme_name, match in blocks.items():
        if not match:
            raise AssertionError(f"Could not locate {theme_name} token block in tokens.css")
        parsed[theme_name] = {
            k: v.strip()
            for k, v in re.findall(r"(--[a-z0-9-]+)\s*:\s*([^;]+);", match.group(1))
        }
    return parsed


class TestWebsiteStyles(unittest.TestCase):
    def test_tokens_css_defines_noir_palettes_and_self_hosted_fonts(self) -> None:
        tokens_path = WEBSITE_DIR / "styles" / "tokens.css"
        self.assertTrue(tokens_path.is_file(), "website/styles/tokens.css must exist")
        content = tokens_path.read_text(encoding="utf-8")

        for expected in (
            "--bg:",
            "--surface:",
            "--surface-raised:",
            "--surface-sunken:",
            "--bg-app:",
            "--bg-panel:",
            "--bg-card:",
            "--border:",
            "--text-primary:",
            "--text-muted:",
            "--accent:",
            '[data-theme="light"]',
            "@font-face",
            "Inter",
            "Geist Mono",
            "font-display: swap",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in website/styles/tokens.css")

    def test_palette_has_no_pure_black_white_or_gradients_and_uses_stepped_elevations(self) -> None:
        pure_hex_re = re.compile(r"#(?:000000|ffffff|000|fff)\b", re.IGNORECASE)
        for rel in (
            "styles/tokens.css",
            "styles/main.css",
            "index.html",
            "scripts/landing.js",
            "site.webmanifest",
        ):
            text = (WEBSITE_DIR / rel).read_text(encoding="utf-8")
            self.assertIsNone(
                pure_hex_re.search(text),
                f"Pure #000000 / #ffffff found in website/{rel}",
            )

        tokens_text = (WEBSITE_DIR / "styles" / "tokens.css").read_text(encoding="utf-8")
        self.assertNotIn("gradient(", tokens_text.lower(), "Decorative gradient found in styles/tokens.css")

        main_text = (WEBSITE_DIR / "styles" / "main.css").read_text(encoding="utf-8")
        for sel in ("body", ".btn-primary", ".btn-secondary", ".stat-tile", ".manifesto-card"):
            block = re.search(rf"(?:^|\n){re.escape(sel)}\s*\{{([^}}]+)\}}", main_text)
            if block:
                self.assertNotIn(
                    "gradient(",
                    block.group(1).lower(),
                    f"Avoid decorative background gradient on {sel}",
                )

        themes = _extract_theme_tokens((WEBSITE_DIR / "styles" / "tokens.css").read_text(encoding="utf-8"))
        for theme_name, tokens in themes.items():
            elevations = [
                tokens["--surface-sunken"],
                tokens["--bg"],
                tokens["--surface"],
                tokens["--surface-raised"],
            ]
            self.assertEqual(
                len(set(elevations)),
                4,
                f"{theme_name} theme must define 4 distinct surface elevations: {elevations}",
            )

    def test_text_and_accent_tokens_pass_wcag_aa_contrast(self) -> None:
        themes = _extract_theme_tokens((WEBSITE_DIR / "styles" / "tokens.css").read_text(encoding="utf-8"))
        surface_keys = ("--surface-sunken", "--bg", "--surface", "--surface-raised", "--surface-hover")
        text_keys = ("--text-primary", "--text-secondary", "--text-muted", "--accent", "--accent-hover")

        for theme_name, tokens in themes.items():
            for fg_key in text_keys:
                for bg_key in surface_keys:
                    ratio = _contrast_ratio(tokens[fg_key], tokens[bg_key])
                    self.assertGreaterEqual(
                        ratio,
                        4.5,
                        f"{theme_name}: {fg_key} ({tokens[fg_key]}) on {bg_key} ({tokens[bg_key]}) "
                        f"contrast {ratio:.2f}:1 is below WCAG AA 4.5:1",
                    )

            for accent_key in ("--accent", "--accent-hover", "--accent-active"):
                ratio = _contrast_ratio(tokens["--on-accent"], tokens[accent_key])
                self.assertGreaterEqual(
                    ratio,
                    4.5,
                    f"{theme_name}: --on-accent ({tokens['--on-accent']}) on {accent_key} "
                    f"({tokens[accent_key]}) contrast {ratio:.2f}:1 is below WCAG AA 4.5:1",
                )

    def test_main_css_has_zero_hardcoded_hex_and_supports_responsive_and_reduced_motion(self) -> None:
        main_path = WEBSITE_DIR / "styles" / "main.css"
        self.assertTrue(main_path.is_file(), "website/styles/main.css must exist")
        content = main_path.read_text(encoding="utf-8")

        verify_shift_left = _load_verify_shift_left()
        violations = verify_shift_left.check_design_tokens(main_path, content)
        self.assertEqual(
            violations,
            [],
            f"Hardcoded hex violations in main.css: {[str(v) for v in violations]}",
        )
        self.assertIn("@media", content)
        self.assertIn("prefers-reduced-motion", content)

    def test_borders_are_subtle_hairlines_and_radii_follow_nested_math(self) -> None:
        tokens_css = (WEBSITE_DIR / "styles" / "tokens.css").read_text(encoding="utf-8")
        main_css = (WEBSITE_DIR / "styles" / "main.css").read_text(encoding="utf-8")
        themes = _extract_theme_tokens(tokens_css)

        # Dark theme borders must be low-opacity neutral rgba hairlines (alpha <= 0.2)
        for key in ("--border", "--border-strong"):
            val = themes["dark"][key]
            m = re.match(r"rgba\(\s*(\d+),\s*(\d+),\s*(\d+),\s*([0-9.]+)\s*\)$", val)
            self.assertIsNotNone(m, f"dark {key} must be low-opacity rgba(...), got: {val}")
            assert m is not None
            alpha = float(m.group(4))
            self.assertLessEqual(alpha, 0.2, f"dark {key} alpha {alpha} is too high-contrast")

        # Light theme borders must be soft warm gray (R >= G >= B, high luminance)
        for key in ("--border", "--border-strong"):
            val = themes["light"][key]
            m = re.match(r"#([0-9a-fA-F]{6})$", val)
            self.assertIsNotNone(m, f"light {key} must be a soft warm gray hex, got: {val}")
            assert m is not None
            r, g, b = (int(m.group(1)[i : i + 2], 16) for i in (0, 2, 4))
            self.assertTrue(
                r >= g >= b >= 190 and r >= 200,
                f"light {key} ({val}) must be a soft warm gray (R >= G >= B >= 190, R >= 200)",
            )

        # Consistent radii: no 999px pill cards/badges; concentric outer = inner + pad
        self.assertNotIn("--radius-pill", tokens_css)
        self.assertNotIn("999px", main_css)
        self.assertIn("--pad-nested:", tokens_css)
        self.assertIn("calc(var(--radius-sm) + var(--pad-nested))", tokens_css)

        # No thick (>1px) solid borders in main.css
        thick_border = re.search(r"border(?:-(?:top|right|bottom|left))?\s*:\s*([2-9]|\d{2,})px\b", main_css)
        self.assertIsNone(
            thick_border,
            f"Thick border found in main.css: {thick_border.group(0) if thick_border else ''}",
        )

        # Flattened containers: no nested box borders on .command-well, .cta-card, or .metric-card
        for selector in (".command-well", ".cta-card", ".metric-card"):
            block = re.search(rf"{re.escape(selector)}\s*\{{([^}}]+)\}}", main_css)
            self.assertIsNotNone(block, f"Expected {selector} rule in main.css")
            assert block is not None
            body = block.group(1)
            self.assertIsNone(
                re.search(r"(?<![a-z-])border\s*:", body),
                f"{selector} should not draw a nested 4-sided box border",
            )
            self.assertNotIn(
                "border-radius:",
                body,
                f"{selector} should not be a nested rounded card box",
            )

    def test_layout_uses_4px_8px_spacing_scale_and_asymmetric_splits(self) -> None:
        tokens_css = (WEBSITE_DIR / "styles" / "tokens.css").read_text(encoding="utf-8")
        main_css = (WEBSITE_DIR / "styles" / "main.css").read_text(encoding="utf-8")
        index_html = (WEBSITE_DIR / "index.html").read_text(encoding="utf-8")
        themes = _extract_theme_tokens(tokens_css)

        space_tokens = {
            k: v for k, v in themes["dark"].items() if k.startswith("--space-")
        }
        self.assertGreaterEqual(
            len(space_tokens),
            8,
            "tokens.css must define a 4px/8px --space-* scale",
        )
        for key, val in space_tokens.items():
            m = re.match(r"^(\d+)px$", val)
            self.assertIsNotNone(m, f"{key} must be an integer px value, got: {val}")
            assert m is not None
            px = int(m.group(1))
            self.assertEqual(px % 4, 0, f"{key} ({val}) must be a multiple of 4px")

        # Break symmetrical 2x2 / 3-up equal card grids in favor of asymmetric splits
        self.assertNotIn("repeat(2, minmax(0, 1fr))", main_css)
        self.assertNotIn("repeat(3, minmax(0, 1fr))", main_css)
        for split in ("minmax(0, 8fr)", "minmax(0, 4fr)", "minmax(0, 7fr)", "minmax(0, 5fr)"):
            self.assertIn(split, main_css, f"Expected asymmetric grid track '{split}' in main.css")

        for cls in ("hero-grid", "section-split", "benchmarks-layout", "metric-card--primary"):
            self.assertIn(cls, index_html, f"Expected layout hook '{cls}' in website/index.html")

    def test_typography_hierarchy_uses_tight_headings_body_measure_tabular_nums_and_no_uppercase_labels(
        self,
    ) -> None:
        tokens_css = (WEBSITE_DIR / "styles" / "tokens.css").read_text(encoding="utf-8")
        main_css = (WEBSITE_DIR / "styles" / "main.css").read_text(encoding="utf-8")
        themes = _extract_theme_tokens(tokens_css)
        dark = themes["dark"]

        # Heading tracking tokens stay in [-0.03em, -0.02em]
        for key in ("--tracking-heading-lg", "--tracking-heading-md", "--tracking-heading-sm"):
            self.assertIn(key, dark, f"Missing typography token {key} in tokens.css")
            m = re.match(r"^(-0\.0[23]\d*)em$", dark[key])
            self.assertIsNotNone(m, f"{key} must be between -0.03em and -0.02em, got: {dark[key]}")

        # Comfortable body line-height (1.5-1.6) and measure (60ch-65ch)
        leading = float(dark["--leading-body"])
        self.assertTrue(1.5 <= leading <= 1.6, f"--leading-body {leading} outside 1.5-1.6")
        measure_m = re.match(r"^(\d+)ch$", dark["--measure-body"])
        self.assertIsNotNone(measure_m, f"--measure-body must be in ch, got: {dark['--measure-body']}")
        assert measure_m is not None
        self.assertTrue(
            60 <= int(measure_m.group(1)) <= 65,
            f"--measure-body {dark['--measure-body']} outside 60ch-65ch",
        )

        # Tuned grotesque features, tabular-nums for metrics/tables, no uppercase label spam
        self.assertIn("font-feature-settings:", main_css)
        self.assertIn("font-variant-numeric: tabular-nums;", main_css)
        self.assertNotIn("text-transform: uppercase", main_css)

    def test_flat_crisp_layering_without_glassmorphism_glows_or_dot_clutter(self) -> None:
        tokens_css = (WEBSITE_DIR / "styles" / "tokens.css").read_text(encoding="utf-8")
        main_css = (WEBSITE_DIR / "styles" / "main.css").read_text(encoding="utf-8")
        index_html = (WEBSITE_DIR / "index.html").read_text(encoding="utf-8")
        themes = _extract_theme_tokens(tokens_css)

        # No gratuitous glassmorphism or translucent header blur
        self.assertNotIn("backdrop-filter", main_css)
        for theme_name, tokens in themes.items():
            self.assertNotIn(
                "rgba(",
                tokens["--bg-header"],
                f"{theme_name} --bg-header should be an opaque tonal surface, got: {tokens['--bg-header']}",
            )
            # Soft multi-layered ambient shadow reserved for floating elements
            floating = tokens.get("--shadow-floating", "")
            self.assertIn(
                ",",
                floating,
                f"{theme_name} --shadow-floating must be a multi-layered ambient shadow, got: {floating}",
            )

        # Inline frames stay flat (hairline + tone only); floating drawer gets ambient shadow
        self.assertNotIn("--shadow-frame", tokens_css)
        self.assertNotIn("--shadow-frame", main_css)
        self.assertNotIn("0 0 0 4px var(--focus-ring)", main_css)

        drawer_block = re.search(r"\.mobile-drawer\s*\{([^}]+)\}", main_css)
        self.assertIsNotNone(drawer_block)
        assert drawer_block is not None
        self.assertIn("var(--shadow-floating)", drawer_block.group(1))

        # No decorative dot clutter classes
        for dot_cls in ("pill-dot", "trust-marker", "pillar-dot"):
            self.assertNotIn(dot_cls, main_css, f"Remove decorative dot class .{dot_cls} from main.css")
            self.assertNotIn(dot_cls, index_html, f"Remove decorative dot class .{dot_cls} from index.html")

    def test_core_components_enforce_restraint_open_tables_and_numeric_alignment(self) -> None:
        main_css = (WEBSITE_DIR / "styles" / "main.css").read_text(encoding="utf-8")
        index_html = (WEBSITE_DIR / "index.html").read_text(encoding="utf-8")

        # Secondary button is a subtle bordered/ghost variant
        sec_btn = re.search(r"\.btn-secondary\s*\{([^}]+)\}", main_css)
        self.assertIsNotNone(sec_btn)
        assert sec_btn is not None
        self.assertIn("background-color: transparent;", sec_btn.group(1))

        # Matched 16px icon sizing across header/button controls
        for icon_sel in (".icon-btn svg", ".nav-github svg"):
            block = re.search(rf"{re.escape(icon_sel)}\s*\{{([^}}]+)\}}", main_css)
            self.assertIsNotNone(block, f"Expected {icon_sel} rule in main.css")
            assert block is not None
            self.assertIn("width: 16px;", block.group(1))
            self.assertIn("height: 16px;", block.group(1))

        # Tables use open layout (no 4-sided card wrapper), right-aligned numeric columns, and row hover
        table_scroll = re.search(r"\.table-scroll\s*\{([^}]+)\}", main_css)
        self.assertIsNotNone(table_scroll)
        assert table_scroll is not None
        self.assertIsNone(re.search(r"(?<![a-z-])border\s*:", table_scroll.group(1)))
        self.assertNotIn("border-radius:", table_scroll.group(1))

        cell_num = re.search(r"\.cell-num\s*\{([^}]+)\}", main_css)
        self.assertIsNotNone(cell_num, "Expected .cell-num rule for right-aligned numeric table columns")
        assert cell_num is not None
        self.assertIn("text-align: right;", cell_num.group(1))
        self.assertIn("cell-num", index_html)
        self.assertIn(".data-table tbody tr:hover", main_css)

    def test_icons_uniform_stroke_no_badges_or_emojis_and_clean_loading_empty_states(self) -> None:
        main_css = (WEBSITE_DIR / "styles" / "main.css").read_text(encoding="utf-8")
        index_html = (WEBSITE_DIR / "index.html").read_text(encoding="utf-8")
        landing_js = (WEBSITE_DIR / "scripts" / "landing.js").read_text(encoding="utf-8")

        # All inline SVG icons use a single uniform 1.5px stroke set (no mixed solid/2px icons)
        svgs = re.findall(r"<svg\b[^>]*>", index_html)
        self.assertGreaterEqual(len(svgs), 4, "Expected inline Lucide SVG icons in index.html")
        for svg_tag in svgs:
            self.assertIn('stroke-width="1.5"', svg_tag, f"SVG missing 1.5px stroke: {svg_tag}")
            self.assertIn('fill="none"', svg_tag, f"SVG must use stroked fill='none': {svg_tag}")
            self.assertIn('stroke="currentColor"', svg_tag, f"SVG missing stroke='currentColor': {svg_tag}")
            self.assertNotIn('fill="currentColor"', svg_tag)

        # No UI emojis
        emoji_re = re.compile(r"[\U0001F300-\U0001FAFF\u2600-\u27BF]")
        for rel, text in (("index.html", index_html), ("main.css", main_css), ("landing.js", landing_js)):
            self.assertIsNone(emoji_re.search(text), f"UI emoji found in website/{rel}")

        # No decorative pill-badge clutter
        self.assertNotIn("pill-badge", index_html)
        self.assertNotIn("pill-badge", main_css)

        # Clean skeleton loader and helpful empty/error state with next action
        self.assertIn(".showcase-panel.is-loading", main_css)
        self.assertIn("@keyframes skeleton-pulse", main_css)
        self.assertIn(".showcase-empty", main_css)
        self.assertIn("showcase-empty", index_html)
        self.assertIn("is-loading", landing_js)

    def test_interactive_states_use_fast_ease_out_transitions_complete_states_and_no_layout_anim(
        self,
    ) -> None:
        tokens_css = (WEBSITE_DIR / "styles" / "tokens.css").read_text(encoding="utf-8")
        main_css = (WEBSITE_DIR / "styles" / "main.css").read_text(encoding="utf-8")
        themes = _extract_theme_tokens(tokens_css)

        # Fast 120-200ms ease-out transition token & active surface tone in both themes
        for theme_name, tokens in themes.items():
            self.assertIn("--surface-active", tokens, f"Missing --surface-active in {theme_name} theme")

        trans = themes["dark"]["--transition-fast"]
        dur_m = re.match(r"^(\d+)ms\s+", trans)
        self.assertIsNotNone(dur_m, f"--transition-fast must start with ms duration, got: {trans}")
        assert dur_m is not None
        self.assertTrue(
            120 <= int(dur_m.group(1)) <= 200,
            f"--transition-fast duration {dur_m.group(1)}ms must be within 120-200ms",
        )
        self.assertTrue(
            "ease-out" in trans or "var(--ease-out)" in trans,
            f"--transition-fast must use an ease-out curve, got: {trans}",
        )

        # Complete hover, active, disabled, and focus-visible coverage on interactive controls
        for sel in (
            ":focus-visible",
            ".btn:active",
            ".icon-btn:active",
            ".nav-github:active",
            ".tab-btn:active",
            ".copy-btn:active",
            ":disabled",
            '[aria-disabled="true"]',
        ):
            self.assertIn(sel, main_css, f"Missing interactive state '{sel}' in main.css")

        # No layout-thrashing transition properties (no transition: all/width/height/padding/margin/top/left)
        forbidden_prop = re.compile(
            r"\b(?:all|width|height|padding|margin|top|left|right|bottom|font-size)\b"
        )
        for match in re.finditer(r"transition\s*:\s*([^;]+);", main_css):
            self.assertIsNone(
                forbidden_prop.search(match.group(1)),
                f"Avoid animating layout property or 'all': transition: {match.group(1)}",
            )

        # Reduced-motion disables animation iterations and motion transforms
        reduced_block = re.search(
            r"@media\s*\(prefers-reduced-motion:\s*reduce\)\s*\{(.+)\}\s*@media print",
            main_css,
            re.S,
        )
        self.assertIsNotNone(reduced_block)
        assert reduced_block is not None
        self.assertIn("animation-iteration-count: 1 !important", reduced_block.group(1))
        self.assertIn("transform: none", reduced_block.group(1))

    def test_layout_handles_short_long_and_unbroken_edge_case_content(self) -> None:
        main_css = (WEBSITE_DIR / "styles" / "main.css").read_text(encoding="utf-8")

        # Hero metadata wraps cleanly on narrow screens or long prerelease version strings
        hero_meta = re.search(r"\.hero-meta\s*\{([^}]+)\}", main_css)
        self.assertIsNotNone(hero_meta)
        assert hero_meta is not None
        self.assertIn("flex-wrap: wrap;", hero_meta.group(1))

        # Buttons preserve vertical padding and readable line-height when labels wrap
        btn = re.search(r"\.btn\s*\{([^}]+)\}", main_css)
        self.assertIsNotNone(btn)
        assert btn is not None
        self.assertIn("padding: var(--space-2) var(--space-4);", btn.group(1))
        self.assertNotIn("line-height: 1;", btn.group(1))
        self.assertIn("max-width: 100%;", btn.group(1))

        # Command code shrinks inside flex well so long commands scroll instead of pushing Copy off-screen
        cmd_code = re.search(r"\.command-code\s*\{([^}]+)\}", main_css)
        self.assertIsNotNone(cmd_code)
        assert cmd_code is not None
        self.assertIn("min-width: 0;", cmd_code.group(1))

        # Feature deep-dives and privacy banner are asymmetric splits whose tracks can shrink below content width
        deep_dive_grid = re.search(r"\.deep-dive-grid\s*\{([^}]+)\}", main_css)
        self.assertIsNotNone(deep_dive_grid)
        assert deep_dive_grid is not None
        self.assertIn("grid-template-columns: minmax(0, 5fr) minmax(0, 7fr);", deep_dive_grid.group(1))

        privacy_banner = re.search(r"\.privacy-banner\s*\{([^}]+)\}", main_css)
        self.assertIsNotNone(privacy_banner)
        assert privacy_banner is not None
        self.assertIn("grid-template-columns: minmax(0, 7fr) minmax(0, 5fr);", privacy_banner.group(1))

        # Brand icon never squishes when adjacent text wraps
        brand_icon = re.search(r"\.brand-icon\s*\{([^}]+)\}", main_css)
        self.assertIsNotNone(brand_icon)
        assert brand_icon is not None
        self.assertIn("flex-shrink: 0;", brand_icon.group(1))

        # Long unbroken tokens and inline code paths wrap safely without horizontal blowout
        self.assertIn("overflow-wrap: break-word;", main_css)
        self.assertIn("overflow-wrap: anywhere;", main_css)

        # Mobile single-column grid collapse uses minmax(0, 1fr) (not bare 1fr) so long tokens cannot widen tracks
        mobile_grid = re.search(r"@media\s*\(max-width:\s*960px\)\s*\{(.+?)\n\}\s*\n@media\s*\(max-width:\s*767px\)", main_css, re.S)
        self.assertIsNotNone(mobile_grid)
        assert mobile_grid is not None
        self.assertNotIn("grid-template-columns: 1fr;", mobile_grid.group(1))
        self.assertIn("grid-template-columns: minmax(0, 1fr);", mobile_grid.group(1))

    def test_css_url_references_resolve_to_existing_files(self) -> None:
        for css_name in ("tokens.css", "main.css"):
            css_path = WEBSITE_DIR / "styles" / css_name
            content = css_path.read_text(encoding="utf-8")
            for match in re.finditer(r"url\(['\"]?([^)'\"]+)['\"]?\)", content):
                ref = match.group(1).strip()
                if ref.startswith(("http://", "https://", "data:")):
                    continue
                resolved = (css_path.parent / ref).resolve()
                self.assertTrue(
                    resolved.is_file(),
                    f"CSS url({ref}) in {css_name} does not resolve to an existing file: {resolved}",
                )


class TestWebsiteSeoAndHtml(unittest.TestCase):
    def _parse_index(self) -> tuple[str, _LandingHtmlInspector]:
        index_path = WEBSITE_DIR / "index.html"
        self.assertTrue(index_path.is_file(), "website/index.html must exist")
        html = index_path.read_text(encoding="utf-8")
        inspector = _LandingHtmlInspector()
        inspector.feed(html)
        return html, inspector

    def test_semantic_structure_and_accessibility_invariants(self) -> None:
        html, inspector = self._parse_index()
        self.assertEqual(inspector.html_attrs.get("lang"), "en")

        tag_names = [tag for tag, _ in inspector.tags]
        self.assertEqual(tag_names.count("h1"), 1, "Landing page must have exactly one <h1>")
        for landmark in ("header", "main", "footer", "nav"):
            self.assertIn(landmark, tag_names, f"Missing semantic <{landmark}> landmark")

        skip_links = [
            attrs for tag, attrs in inspector.tags if tag == "a" and attrs.get("href") == "#main-content"
        ]
        self.assertGreaterEqual(len(skip_links), 1, "Missing skip-to-content link targeting #main-content")

        imgs = [attrs for tag, attrs in inspector.tags if tag == "img"]
        self.assertGreaterEqual(len(imgs), 4, "Expected brand icon + 3 GPUI screenshots")
        for img in imgs:
            src = img.get("src") or ""
            alt = (img.get("alt") or "").strip()
            width = img.get("width") or ""
            height = img.get("height") or ""
            self.assertTrue(alt, f"<img> missing non-empty alt text: {src}")
            self.assertTrue(width.isdigit() and int(width) > 0, f"<img> missing integer width: {src}")
            self.assertTrue(height.isdigit() and int(height) > 0, f"<img> missing integer height: {src}")

        # Verify all local src/href asset references exist under website/
        for tag, attrs in inspector.tags:
            for attr_name in ("src", "href"):
                val = attrs.get(attr_name)
                if not val or val.startswith(("http://", "https://", "#", "mailto:", "ms-windows-store:")):
                    continue
                clean = val.split("?", 1)[0].split("#", 1)[0]
                if not clean:
                    continue
                resolved = (WEBSITE_DIR / clean).resolve()
                self.assertTrue(
                    resolved.is_file(),
                    f"Broken local {attr_name}='{val}' on <{tag}>: {resolved}",
                )

        # Ensure outbound CTAs carry attribution + conversion tracking attributes
        outbound_ctas = [
            attrs for tag, attrs in inspector.tags if tag == "a" and "data-utm-outbound" in attrs
        ]
        self.assertGreaterEqual(len(outbound_ctas), 5, "Expected outbound CTAs with data-utm-outbound")
        for cta in outbound_ctas:
            self.assertTrue(
                (cta.get("data-track-event") or "").strip(),
                f"Outbound CTA missing data-track-event: {cta.get('href')}",
            )

        # Ensure no placeholder social proof logos from legacy mockups
        self.assertNotIn("Trusted by", html)

    def test_copy_avoids_ai_cliches_placeholders_and_uniform_bullet_templates(self) -> None:
        html = (WEBSITE_DIR / "index.html").read_text(encoding="utf-8")

        banned_phrases = (
            "Unleash your potential",
            "Seamless workflow",
            "John Doe",
            "Acme Corp",
            "Lorem ipsum",
            "Built for engineers who",
            "Ready for a faster",
            "IDE-grade",
            "on bare metal",
            "zero synthetic estimates",
            "Install Orbit in seconds",
            "Small binary. One process. Real numbers.",
            "Install Orbit on Windows, macOS, or Linux",
            "Core guarantees",
            "Capabilities",
        )
        lower_html = html.lower()
        for phrase in banned_phrases:
            self.assertNotIn(
                phrase.lower(),
                lower_html,
                f"Found placeholder or AI-cliche phrase '{phrase}' in website/index.html",
            )

        # Feature headings should have natural length variation (not identical word-count cadence)
        feature_headings = [
            re.sub(r"\s+", " ", re.sub(r"<[^>]+>", "", m)).strip()
            for m in re.findall(r'<div class="crop-copy">\s*<h2[^>]*>(.*?)</h2>', html, re.S)
        ]
        self.assertGreaterEqual(len(feature_headings), 3, f"Expected >= 3 UI crop headings, got {feature_headings}")
        lengths = [len(h) for h in feature_headings]
        self.assertGreaterEqual(
            max(lengths) - min(lengths),
            15,
            f"Feature headings are too uniform in length ({lengths}): {feature_headings}",
        )

        # Avoid repeating the exact same <li><strong>Label:</strong> template on every list item
        all_lis = re.findall(r"<li\b[^>]*>(.*?)</li>", html, re.S)
        self.assertGreaterEqual(len(all_lis), 8)
        bold_lead_count = sum(1 for li in all_lis if re.match(r"\s*<strong>[^<]+:</strong>", li))
        self.assertEqual(
            bold_lead_count,
            0,
            f"Avoid robotic '<strong>Label:</strong>' template across feature bullets (found {bold_lead_count})",
        )

    def test_page_features_kinetic_clip_headline_real_screenshots_and_scroll_reveals(self) -> None:
        html = (WEBSITE_DIR / "index.html").read_text(encoding="utf-8")
        main_css = (WEBSITE_DIR / "styles" / "main.css").read_text(encoding="utf-8")
        landing_js = (WEBSITE_DIR / "scripts" / "landing.js").read_text(encoding="utf-8")

        # Fluid clamp display headline with word-by-word clip + blur-rise reveal
        self.assertIn("clamp(", main_css)
        self.assertIn("@keyframes word-clip-rise", main_css)
        self.assertIn("clip-path: inset(", main_css)
        self.assertEqual(html.count('class="clip-mask"'), 2)
        self.assertGreaterEqual(html.count('class="word-rise"'), 5)

        # Interactive architectural app stage + 3-step pipeline + 3 right-bleeding deep dives
        for shot in ("screenshot.png", "overview.png", "deployments.png"):
            self.assertIn(f"assets/screenshots/{shot}", html)
        self.assertEqual(html.count("data-shot-tab="), 3)
        self.assertEqual(html.count("data-step-trigger="), 3)
        self.assertEqual(html.count("bleed-frame--"), 3)

        # Scroll-driven Houdini word-by-word manifesto reveal + IntersectionObserver + GPU scaleX bars
        self.assertIn("@property --quote-progress", main_css)
        self.assertIn("initScrollManifesto", landing_js)
        self.assertIn("initPipelineShowcase", landing_js)
        self.assertIn("IntersectionObserver", landing_js)
        self.assertIn("has-reveal", landing_js)
        self.assertGreaterEqual(html.count("data-reveal"), 6)
        self.assertEqual(html.count("bench-bar-fill"), 4)
        self.assertIn("scaleX(var(--bar-scale", main_css)

        # Honest known gaps disclosed alongside the comparison table
        self.assertIn("compare-footnote", html)
        self.assertIn("unsigned", html)

    def test_seo_meta_tags_canonical_and_json_ld_match_workspace_version(self) -> None:
        _, inspector = self._parse_index()
        self.assertIn("Orbit", inspector.title_text)

        meta_by_name = {
            attrs.get("name"): attrs.get("content")
            for tag, attrs in inspector.tags
            if tag == "meta" and attrs.get("name")
        }
        meta_by_prop = {
            attrs.get("property"): attrs.get("content")
            for tag, attrs in inspector.tags
            if tag == "meta" and attrs.get("property")
        }

        self.assertTrue(meta_by_name.get("description"))
        self.assertEqual(meta_by_name.get("robots"), "index, follow")
        self.assertEqual(meta_by_name.get("twitter:card"), "summary_large_image")
        self.assertEqual(meta_by_name.get("twitter:image"), f"{CANONICAL_URL}assets/og-card.png")

        self.assertEqual(meta_by_prop.get("og:type"), "website")
        self.assertEqual(meta_by_prop.get("og:url"), CANONICAL_URL)
        self.assertEqual(meta_by_prop.get("og:image"), f"{CANONICAL_URL}assets/og-card.png")
        self.assertEqual(meta_by_prop.get("og:image:width"), "1200")
        self.assertEqual(meta_by_prop.get("og:image:height"), "630")

        canonicals = [
            attrs.get("href")
            for tag, attrs in inspector.tags
            if tag == "link" and attrs.get("rel") == "canonical"
        ]
        self.assertEqual(canonicals, [CANONICAL_URL])

        self.assertEqual(len(inspector.jsonld_blocks), 1, "Expected 1 JSON-LD structured data block")
        data = json.loads(inspector.jsonld_blocks[0])
        self.assertEqual(data.get("@type"), "SoftwareApplication")
        self.assertEqual(data.get("name"), "Orbit")
        self.assertEqual(data.get("url"), CANONICAL_URL)
        self.assertEqual(data.get("softwareVersion"), _read_workspace_version())
        self.assertEqual(data.get("image"), f"{CANONICAL_URL}assets/og-card.png")

    def test_crawl_and_manifest_files_are_valid(self) -> None:
        robots = (WEBSITE_DIR / "robots.txt").read_text(encoding="utf-8")
        self.assertIn(f"Sitemap: {CANONICAL_URL}sitemap.xml", robots)

        sitemap_tree = ET.parse(WEBSITE_DIR / "sitemap.xml")
        locs = [el.text for el in sitemap_tree.getroot().iter() if el.tag.endswith("loc")]
        self.assertIn(CANONICAL_URL, locs)

        manifest = json.loads((WEBSITE_DIR / "site.webmanifest").read_text(encoding="utf-8"))
        self.assertEqual(manifest.get("name"), "Orbit")
        self.assertTrue(manifest.get("icons"), "site.webmanifest must list icons")
        for icon in manifest["icons"]:
            icon_path = (WEBSITE_DIR / icon["src"]).resolve()
            self.assertTrue(icon_path.is_file(), f"Manifest icon missing: {icon['src']}")

        self.assertTrue((WEBSITE_DIR / ".nojekyll").is_file(), "website/.nojekyll must exist")


class TestWebsiteScripts(unittest.TestCase):
    def test_landing_js_static_safety_and_tracking_contract(self) -> None:
        js_path = WEBSITE_DIR / "scripts" / "landing.js"
        self.assertTrue(js_path.is_file(), "website/scripts/landing.js must exist")
        content = js_path.read_text(encoding="utf-8")

        self.assertNotIn("document.cookie", content, "Landing page must remain cookieless")
        self.assertNotIn("eval(", content, "Avoid eval in landing.js")
        self.assertNotIn(".innerHTML", content, "Avoid innerHTML in landing.js")

        for expected in (
            "orbitTrack",
            "orbit:track",
            "dataLayer",
            "AbortController",
            "appendAttributionParams",
            "detectOsFromUa",
            "selectReleaseAssetUrls",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in website/scripts/landing.js")

    def test_landing_js_pure_helpers_behavior(self) -> None:
        js_path = WEBSITE_DIR / "scripts" / "landing.js"
        self.assertTrue(js_path.is_file(), "website/scripts/landing.js must exist")
        node_bin = shutil.which("node")
        if not node_bin:
            self.skipTest("node not installed in PATH")

        harness = r"""
const assert = require("assert");
const mod = require(process.argv[1]);

// 1. parseUtmParams filters to whitelisted keys only
const parsed = mod.parseUtmParams("?utm_source=hn&utm_campaign=launch&ref=blog&ignored=1&utm_medium=");
assert.deepStrictEqual(parsed, { utm_source: "hn", utm_campaign: "launch", ref: "blog" });

// 2. appendAttributionParams preserves existing query & hash, never overwrites existing UTM, skips non-http
assert.strictEqual(
  mod.appendAttributionParams("https://github.com/vantoan1511/orbit?tab=readme&utm_source=existing#install", parsed, "https://vantoan1511.github.io"),
  "https://github.com/vantoan1511/orbit?tab=readme&utm_source=existing&utm_campaign=launch&ref=blog#install"
);
assert.strictEqual(
  mod.appendAttributionParams("ms-windows-store://pdp/?productid=9N1WVRN2NW51", parsed, "https://vantoan1511.github.io"),
  "ms-windows-store://pdp/?productid=9N1WVRN2NW51"
);
assert.strictEqual(
  mod.appendAttributionParams("#install", parsed, "https://vantoan1511.github.io"),
  "#install"
);

// 3. detectOsFromUa classifies Windows, macOS, Linux, and defaults unknown to windows
assert.strictEqual(mod.detectOsFromUa("Mozilla/5.0 (Windows NT 10.0; Win64; x64)"), "windows");
assert.strictEqual(mod.detectOsFromUa("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0)"), "macos");
assert.strictEqual(mod.detectOsFromUa("Mozilla/5.0 (X11; Linux x86_64)"), "linux");
assert.strictEqual(mod.detectOsFromUa("Googlebot/2.1"), "windows");

// 4. selectReleaseAssetUrls maps expected release assets and degrades gracefully on malformed input
const mapped = mod.selectReleaseAssetUrls({
  tag_name: "v1.4.0",
  assets: [
    { name: "orbit-native-1.4.0-windows-x64-setup.exe", browser_download_url: "https://example.com/setup.exe" },
    { name: "orbit-1.4.0-windows-x64-portable.exe", browser_download_url: "https://example.com/portable.exe" },
    { name: "orbit-1.4.0-macos-arm64.dmg", browser_download_url: "https://example.com/arm64.dmg" },
    { name: "orbit-1.4.0-macos-arm64", browser_download_url: "https://example.com/raw-arm64" },
    { name: "orbit-1.4.0-macos-x64.dmg", browser_download_url: "https://example.com/x64.dmg" },
    { name: "orbit-1.4.0-macos-x64.tar.gz", browser_download_url: "https://example.com/x64.tar.gz" },
    { name: "orbit-1.4.0-linux-x64", browser_download_url: "https://example.com/linux" },
    { name: "orbit-native-1.4.0-windows-x64-setup.exe", browser_download_url: "javascript:alert(1)" }
  ]
});
assert.strictEqual(mapped.version, "v1.4.0");
assert.strictEqual(mapped.assets["windows-setup"], "https://example.com/setup.exe");
assert.strictEqual(mapped.assets["windows-portable"], "https://example.com/portable.exe");
assert.strictEqual(mapped.assets["macos-arm64"], "https://example.com/arm64.dmg");
assert.strictEqual(mapped.assets["macos-x64"], "https://example.com/x64.dmg");
assert.strictEqual(mapped.assets["linux-x64"], "https://example.com/linux");

const bad = mod.selectReleaseAssetUrls(null);
assert.strictEqual(bad, null);
console.log("JS_HELPERS_OK");
"""
        proc = subprocess.run(
            [node_bin, "-e", harness, str(js_path)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(
            proc.returncode,
            0,
            f"Node behavioral harness failed:\nSTDOUT: {proc.stdout}\nSTDERR: {proc.stderr}",
        )
        self.assertIn("JS_HELPERS_OK", proc.stdout)


class TestPagesWorkflow(unittest.TestCase):
    def test_pages_workflow_deploys_website_without_node_or_tauri(self) -> None:
        pages_yml = REPO_ROOT / ".github" / "workflows" / "pages.yml"
        self.assertTrue(pages_yml.is_file(), ".github/workflows/pages.yml must exist")
        content = pages_yml.read_text(encoding="utf-8")

        for expected in (
            "actions/configure-pages@v5",
            "actions/upload-pages-artifact@v3",
            "actions/deploy-pages@v4",
            "path: website",
            "pages: write",
            "id-token: write",
            "workflow_dispatch",
        ):
            self.assertIn(expected, content, f"Missing '{expected}' in .github/workflows/pages.yml")

        for forbidden in ("package.json", "npm ", "src-tauri", "tauri:build"):
            self.assertNotIn(
                forbidden,
                content,
                f"Forbidden legacy reference '{forbidden}' in .github/workflows/pages.yml",
            )


if __name__ == "__main__":
    unittest.main()
