"""Zero-dependency PNG generator for Orbit Microsoft Store MSIX assets.

Generates crisp, supersampled anti-aliased RGBA PNG icons matching Orbit's noir
monochrome orb mark (`#09090B` background, concentric orbital rings, crisp core).
"""

from __future__ import annotations

import math
from pathlib import Path
import struct
import zlib


REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUT_DIR = REPO_ROOT / "packaging" / "windows" / "msix" / "assets"

ASSET_SPECS: tuple[tuple[str, int, int], ...] = (
    ("Square44x44Logo.png", 44, 44),
    ("StoreLogo.png", 50, 50),
    ("Square150x150Logo.png", 150, 150),
    ("Wide310x150Logo.png", 310, 150),
    ("Square310x310Logo.png", 310, 310),
    ("StoreListingIcon300x300.png", 300, 300),
)

BG_RGB = (9, 9, 11)          # #09090B noir background
RING_OUTER_RGB = (63, 63, 70) # #3F3F46 subtle outer ring
RING_INNER_RGB = (228, 228, 231) # #E4E4E7 orbital ring
CORE_RGB = (250, 250, 250)   # #FAFAFA crisp core
ACCENT_RGB = (96, 165, 250)  # #60A5FA satellite dot


def _png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + chunk_type + data + struct.pack(">I", crc)


def _write_rgba_png(path: Path, width: int, height: int, pixels: bytes) -> None:
    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)  # filter type 0 (None)
        raw.extend(pixels[y * stride : (y + 1) * stride])

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=9)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + _png_chunk(b"IHDR", ihdr)
        + _png_chunk(b"IDAT", idat)
        + _png_chunk(b"IEND", b"")
    )
    path.write_bytes(png)


def _blend(base: tuple[float, float, float], fg: tuple[int, int, int], alpha: float) -> tuple[float, float, float]:
    a = max(0.0, min(1.0, alpha))
    return (
        base[0] * (1.0 - a) + fg[0] * a,
        base[1] * (1.0 - a) + fg[1] * a,
        base[2] * (1.0 - a) + fg[2] * a,
    )


def _sample_orbit_mark(nx: float, ny: float) -> tuple[int, int, int]:
    """Evaluate the Orbit mark at normalized coordinates centered on (0, 0)."""
    color = (float(BG_RGB[0]), float(BG_RGB[1]), float(BG_RGB[2]))
    r = math.hypot(nx, ny)

    # Subtle radial vignette lift inside the tile
    if r < 0.72:
        glow = (1.0 - r / 0.72) ** 2 * 0.10
        color = _blend(color, (63, 63, 70), glow)

    # Outer faint circular track
    outer_dist = abs(r - 0.56)
    if outer_dist < 0.025:
        color = _blend(color, RING_OUTER_RGB, 1.0 - outer_dist / 0.025)

    # Tilted elliptical orbit ring (-28 degrees)
    angle = math.radians(-28.0)
    ca, sa = math.cos(angle), math.sin(angle)
    rx = nx * ca - ny * sa
    ry = nx * sa + ny * ca
    # Implicit ellipse radius for semi-axes (0.58, 0.24)
    ellipse_r = math.hypot(rx / 0.58, ry / 0.24)
    ellipse_dist = abs(ellipse_r - 1.0)
    if ellipse_dist < 0.095:
        color = _blend(color, RING_INNER_RGB, 1.0 - ellipse_dist / 0.095)

    # Center orb (dark ring + crisp bright core)
    if r < 0.26:
        edge = max(0.0, min(1.0, (0.26 - r) / 0.02))
        color = _blend(color, BG_RGB, edge)
    if r < 0.20:
        edge = max(0.0, min(1.0, (0.20 - r) / 0.02))
        color = _blend(color, CORE_RGB, edge)

    # Satellite dot on the upper-right orbit arc
    sat_angle = math.radians(32.0)
    sx_local = 0.58 * math.cos(sat_angle)
    sy_local = -0.24 * math.sin(sat_angle)
    sx = sx_local * ca + sy_local * sa
    sy = -sx_local * sa + sy_local * ca
    sd = math.hypot(nx - sx, ny - sy)
    if sd < 0.115:
        color = _blend(color, BG_RGB, max(0.0, min(1.0, (0.115 - sd) / 0.02)))
    if sd < 0.078:
        color = _blend(color, ACCENT_RGB, max(0.0, min(1.0, (0.078 - sd) / 0.02)))

    return (
        max(0, min(255, int(round(color[0])))),
        max(0, min(255, int(round(color[1])))),
        max(0, min(255, int(round(color[2])))),
    )


def render_asset_png(path: Path, width: int, height: int, supersample: int = 3) -> None:
    scale = float(min(width, height)) * 0.5
    cx = width * 0.5
    cy = height * 0.5
    inv_samples = 1.0 / float(supersample * supersample)

    buf = bytearray(width * height * 4)
    idx = 0
    for y in range(height):
        for x in range(width):
            tr = tg = tb = 0.0
            for sy in range(supersample):
                py = y + (sy + 0.5) / supersample
                ny = (py - cy) / scale
                for sx in range(supersample):
                    px = x + (sx + 0.5) / supersample
                    nx = (px - cx) / scale
                    r, g, b = _sample_orbit_mark(nx, ny)
                    tr += r
                    tg += g
                    tb += b
            buf[idx] = int(round(tr * inv_samples))
            buf[idx + 1] = int(round(tg * inv_samples))
            buf[idx + 2] = int(round(tb * inv_samples))
            buf[idx + 3] = 255
            idx += 4

    _write_rgba_png(path, width, height, bytes(buf))


def generate_all_assets(out_dir: Path = DEFAULT_OUT_DIR) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    generated: list[Path] = []
    for filename, width, height in ASSET_SPECS:
        dest = out_dir / filename
        render_asset_png(dest, width, height)
        generated.append(dest)
    return generated


def main() -> int:
    paths = generate_all_assets()
    for p in paths:
        print(f"Generated {p.relative_to(REPO_ROOT)} ({p.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
