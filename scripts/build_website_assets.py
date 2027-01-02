"""Zero-dependency asset builder for the Orbit static marketing landing page.

Syncs canonical fonts, screenshots, and favicons into ``website/assets/`` and
generates crisp web icons plus a branded 1200x630 Open Graph share image
(``og-card.png``) reusing the PNG primitives from ``scripts/generate_msix_assets.py``.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import shutil
import sys

REPO_ROOT = Path(__file__).resolve().parents[1]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from scripts.generate_msix_assets import (  # noqa: E402
    _area_downsample_rgba,
    _read_rgba_png,
    encode_rgba_png_bytes,
)

DEFAULT_OUT_DIR = REPO_ROOT / "website" / "assets"
DEFAULT_SOURCE_ICON = REPO_ROOT / "mockups" / "icon.png"
FALLBACK_SOURCE_ICON = (
    REPO_ROOT / "packaging" / "windows" / "msix" / "assets" / "Square310x310Logo.png"
)
DEFAULT_FAVICON_ICO = REPO_ROOT / "assets" / "icons" / "icon.ico"
DEFAULT_FONTS_DIR = REPO_ROOT / "assets" / "fonts"
DEFAULT_SCREENSHOTS_DIR = REPO_ROOT / "screenshots"

SCREENSHOT_FILES: tuple[str, ...] = (
    "screenshot.png",
    "overview.png",
    "deployments.png",
)

WEB_ICON_SPECS: tuple[tuple[str, int], ...] = (
    ("icon-32.png", 32),
    ("apple-touch-icon.png", 180),
    ("icon-192.png", 192),
    ("logo.png", 256),
)

OG_WIDTH = 1200
OG_HEIGHT = 630

# Orbit Noir dark palette (synced with src-gpui/src/theme/palettes.rs)
NOIR_BG = (11, 13, 15, 255)          # #0b0d0f
NOIR_PANEL = (17, 20, 25, 255)       # #111419
NOIR_BORDER = (31, 34, 38, 255)      # #1f2226
NOIR_BORDER_STRONG = (42, 45, 49, 255)  # #2a2d31
NOIR_ACCENT = (106, 168, 255, 255)   # #6aa8ff


def _fill_rect(
    canvas: bytearray,
    canvas_w: int,
    x0: int,
    y0: int,
    w: int,
    h: int,
    rgba: tuple[int, int, int, int],
) -> None:
    row_bytes = bytes(rgba) * w
    for y in range(y0, y0 + h):
        start = (y * canvas_w + x0) * 4
        canvas[start : start + w * 4] = row_bytes


def _stroke_rect(
    canvas: bytearray,
    canvas_w: int,
    x0: int,
    y0: int,
    w: int,
    h: int,
    rgba: tuple[int, int, int, int],
) -> None:
    _fill_rect(canvas, canvas_w, x0, y0, w, 1, rgba)
    _fill_rect(canvas, canvas_w, x0, y0 + h - 1, w, 1, rgba)
    _fill_rect(canvas, canvas_w, x0, y0, 1, h, rgba)
    _fill_rect(canvas, canvas_w, x0 + w - 1, y0, 1, h, rgba)


def _blit_rgba(
    canvas: bytearray,
    canvas_w: int,
    dst_x: int,
    dst_y: int,
    src_w: int,
    src_h: int,
    src: bytes,
) -> None:
    for y in range(src_h):
        src_row = y * src_w * 4
        dst_row = ((dst_y + y) * canvas_w + dst_x) * 4
        for x in range(src_w):
            sp = src_row + x * 4
            sa = src[sp + 3]
            if sa == 0:
                continue
            dp = dst_row + x * 4
            if sa == 255:
                canvas[dp : dp + 4] = src[sp : sp + 4]
            else:
                fa = sa / 255.0
                inv = 1.0 - fa
                canvas[dp] = max(0, min(255, int(round(canvas[dp] * inv + src[sp] * fa))))
                canvas[dp + 1] = max(0, min(255, int(round(canvas[dp + 1] * inv + src[sp + 1] * fa))))
                canvas[dp + 2] = max(0, min(255, int(round(canvas[dp + 2] * inv + src[sp + 2] * fa))))
                canvas[dp + 3] = 255


def _build_og_card_bytes(
    icon_w: int,
    icon_h: int,
    icon_rgba: bytes,
    shot_w: int,
    shot_h: int,
    shot_rgba: bytes,
) -> bytes:
    """Compose a 1200x630 Orbit Noir Open Graph preview image."""
    canvas = bytearray(bytes(NOIR_BG) * (OG_WIDTH * OG_HEIGHT))

    # Outer Noir card panel with subtle structural border and accent strip
    panel_x, panel_y, panel_w, panel_h = 32, 32, OG_WIDTH - 64, OG_HEIGHT - 64
    _fill_rect(canvas, OG_WIDTH, panel_x, panel_y, panel_w, panel_h, NOIR_PANEL)
    _stroke_rect(canvas, OG_WIDTH, panel_x, panel_y, panel_w, panel_h, NOIR_BORDER)
    _fill_rect(canvas, OG_WIDTH, panel_x + 1, panel_y + 1, panel_w - 2, 3, NOIR_ACCENT)

    # Orbit emblem on the left column
    emblem_size = 180
    emblem = _area_downsample_rgba(icon_w, icon_h, icon_rgba, emblem_size, emblem_size)
    emblem_x = 104
    emblem_y = (OG_HEIGHT - emblem_size) // 2
    _stroke_rect(
        canvas,
        OG_WIDTH,
        emblem_x - 1,
        emblem_y - 1,
        emblem_size + 2,
        emblem_size + 2,
        NOIR_BORDER_STRONG,
    )
    _blit_rgba(canvas, OG_WIDTH, emblem_x, emblem_y, emblem_size, emblem_size, emblem)

    # Scaled GPUI screenshot preview framed on the right
    preview_w = 780
    preview_h = int(round(preview_w * (shot_h / shot_w)))
    preview = _area_downsample_rgba(shot_w, shot_h, shot_rgba, preview_w, preview_h)
    preview_x = OG_WIDTH - 64 - preview_w
    preview_y = (OG_HEIGHT - preview_h) // 2
    _stroke_rect(
        canvas,
        OG_WIDTH,
        preview_x - 1,
        preview_y - 1,
        preview_w + 2,
        preview_h + 2,
        NOIR_BORDER_STRONG,
    )
    _blit_rgba(canvas, OG_WIDTH, preview_x, preview_y, preview_w, preview_h, preview)

    return encode_rgba_png_bytes(OG_WIDTH, OG_HEIGHT, bytes(canvas))


def build_website_assets(
    out_dir: Path = DEFAULT_OUT_DIR,
    source_icon: Path | None = None,
    favicon_ico: Path = DEFAULT_FAVICON_ICO,
    fonts_dir: Path = DEFAULT_FONTS_DIR,
    screenshots_dir: Path = DEFAULT_SCREENSHOTS_DIR,
) -> list[Path]:
    """Sync static website assets and generate web icons + OG card."""
    resolved_icon = source_icon
    if resolved_icon is None:
        resolved_icon = (
            DEFAULT_SOURCE_ICON if DEFAULT_SOURCE_ICON.is_file() else FALLBACK_SOURCE_ICON
        )

    for required in (resolved_icon, favicon_ico):
        if not required.is_file():
            raise FileNotFoundError(f"Required source asset not found: {required}")

    out_dir.mkdir(parents=True, exist_ok=True)
    generated: list[Path] = []

    # 1. Favicon ICO
    dest_ico = out_dir / "favicon.ico"
    shutil.copy2(favicon_ico, dest_ico)
    generated.append(dest_ico)

    # 2. Fonts & font licenses
    dest_fonts = out_dir / "fonts"
    dest_fonts.mkdir(parents=True, exist_ok=True)
    for pattern in ("*.ttf", "OFL-*.txt"):
        for font_file in sorted(fonts_dir.glob(pattern)):
            dest_font = dest_fonts / font_file.name
            shutil.copy2(font_file, dest_font)
            generated.append(dest_font)

    # 3. Canonical GPUI screenshots
    dest_shots = out_dir / "screenshots"
    dest_shots.mkdir(parents=True, exist_ok=True)
    for name in SCREENSHOT_FILES:
        src_shot = screenshots_dir / name
        if not src_shot.is_file():
            raise FileNotFoundError(f"Required screenshot not found: {src_shot}")
        dest_shot = dest_shots / name
        shutil.copy2(src_shot, dest_shot)
        generated.append(dest_shot)

    # 4. Crisp web icons from source icon
    icon_w, icon_h, icon_rgba = _read_rgba_png(resolved_icon)
    for filename, size in WEB_ICON_SPECS:
        pixels = _area_downsample_rgba(icon_w, icon_h, icon_rgba, size, size)
        dest_icon = out_dir / filename
        dest_icon.write_bytes(encode_rgba_png_bytes(size, size, pixels))
        generated.append(dest_icon)

    # 5. Branded 1200x630 Open Graph preview image
    shot_w, shot_h, shot_rgba = _read_rgba_png(screenshots_dir / "screenshot.png")
    og_path = out_dir / "og-card.png"
    og_path.write_bytes(
        _build_og_card_bytes(icon_w, icon_h, icon_rgba, shot_w, shot_h, shot_rgba)
    )
    generated.append(og_path)

    return generated


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=DEFAULT_OUT_DIR,
        help="Destination directory for website assets (default: website/assets)",
    )
    args = parser.parse_args()
    paths = build_website_assets(out_dir=args.out_dir)
    for path in paths:
        try:
            display = path.relative_to(REPO_ROOT)
        except ValueError:
            display = path
        print(f"Built {display}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
