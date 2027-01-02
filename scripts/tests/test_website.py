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

        for css_rel in ("styles/tokens.css", "styles/main.css"):
            css_text = (WEBSITE_DIR / css_rel).read_text(encoding="utf-8")
            self.assertNotIn("gradient(", css_text.lower(), f"Decorative gradient found in {css_rel}")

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
