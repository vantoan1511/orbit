"""Zero-dependency PNG resizer for Orbit Microsoft Store MSIX assets.

Decodes the canonical high-resolution Orbit icon (`mockups/icon.png`, 1254x1254
RGBA) using only the Python standard library and produces crisp,
premultiplied-alpha area-averaged PNGs for all MSIX tile and Store listing slots.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import struct
import zlib


REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_SOURCE_ICON = REPO_ROOT / "mockups" / "icon.png"
DEFAULT_OUT_DIR = REPO_ROOT / "packaging" / "windows" / "msix" / "assets"

ASSET_SPECS: tuple[tuple[str, int, int], ...] = (
    ("Square44x44Logo.png", 44, 44),
    ("StoreLogo.png", 50, 50),
    ("Square150x150Logo.png", 150, 150),
    ("Wide310x150Logo.png", 310, 150),
    ("Square310x310Logo.png", 310, 310),
    ("StoreListingIcon300x300.png", 300, 300),
)

# Matches the solid background inside mockups/icon.png so wide tiles blend cleanly.
WIDE_BG_RGBA = (0, 0, 0, 255)
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"


def _png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + chunk_type + data + struct.pack(">I", crc)


def encode_rgba_png_bytes(width: int, height: int, pixels: bytes) -> bytes:
    """Encode raw 8-bit RGBA pixels into an in-memory PNG byte string."""
    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)  # filter type 0 (None)
        raw.extend(pixels[y * stride : (y + 1) * stride])

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=9)
    return (
        PNG_SIGNATURE
        + _png_chunk(b"IHDR", ihdr)
        + _png_chunk(b"IDAT", idat)
        + _png_chunk(b"IEND", b"")
    )


def _write_rgba_png(path: Path, width: int, height: int, pixels: bytes) -> None:
    path.write_bytes(encode_rgba_png_bytes(width, height, pixels))


def _paeth_predictor(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def _read_rgba_png(path: Path) -> tuple[int, int, bytes]:
    """Decode an 8-bit non-interlaced RGB or RGBA PNG into raw RGBA bytes."""
    data = path.read_bytes()
    if data[:8] != PNG_SIGNATURE:
        raise ValueError(f"{path} is not a valid PNG file")

    pos = 8
    width = height = bit_depth = color_type = interlace = 0
    idat_parts: list[bytes] = []

    while pos + 8 <= len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        chunk_type = data[pos + 4 : pos + 8]
        chunk_data = data[pos + 8 : pos + 8 + length]
        pos += 12 + length

        if chunk_type == b"IHDR":
            width, height, bit_depth, color_type, _, _, interlace = struct.unpack(
                ">IIBBBBB", chunk_data
            )
        elif chunk_type == b"IDAT":
            idat_parts.append(chunk_data)
        elif chunk_type == b"IEND":
            break

    if bit_depth != 8 or interlace != 0 or color_type not in (2, 6):
        raise ValueError(
            f"Unsupported PNG format in {path}: "
            f"bit_depth={bit_depth}, color_type={color_type}, interlace={interlace}"
        )

    bpp = 4 if color_type == 6 else 3
    stride = width * bpp
    raw = zlib.decompress(b"".join(idat_parts))
    expected_len = height * (stride + 1)
    if len(raw) != expected_len:
        raise ValueError(f"Corrupt PNG stream in {path}: expected {expected_len} bytes, got {len(raw)}")

    rows = bytearray(height * stride)
    src_pos = 0
    for y in range(height):
        flt = raw[src_pos]
        src_pos += 1
        row_start = y * stride
        prev_start = (y - 1) * stride
        for x in range(stride):
            val = raw[src_pos + x]
            left = rows[row_start + x - bpp] if x >= bpp else 0
            up = rows[prev_start + x] if y > 0 else 0
            up_left = rows[prev_start + x - bpp] if (y > 0 and x >= bpp) else 0
            if flt == 0:
                recon = val
            elif flt == 1:
                recon = (val + left) & 0xFF
            elif flt == 2:
                recon = (val + up) & 0xFF
            elif flt == 3:
                recon = (val + ((left + up) >> 1)) & 0xFF
            elif flt == 4:
                recon = (val + _paeth_predictor(left, up, up_left)) & 0xFF
            else:
                raise ValueError(f"Unsupported PNG filter {flt} in {path}")
            rows[row_start + x] = recon
        src_pos += stride

    if color_type == 6:
        return width, height, bytes(rows)

    rgba = bytearray(width * height * 4)
    out_idx = 0
    for i in range(0, len(rows), 3):
        rgba[out_idx] = rows[i]
        rgba[out_idx + 1] = rows[i + 1]
        rgba[out_idx + 2] = rows[i + 2]
        rgba[out_idx + 3] = 255
        out_idx += 4
    return width, height, bytes(rgba)


def _area_downsample_rgba(
    src_w: int, src_h: int, src: bytes, dst_w: int, dst_h: int
) -> bytes:
    """Premultiplied-alpha box/area average downsample for crisp icon edges."""
    scale_x = src_w / dst_w
    scale_y = src_h / dst_h
    out = bytearray(dst_w * dst_h * 4)
    out_idx = 0

    for dy in range(dst_h):
        sy0 = dy * scale_y
        sy1 = (dy + 1) * scale_y
        iy0 = int(sy0)
        iy1 = min(src_h, int(sy1) + (1 if sy1 > int(sy1) else 0))

        for dx in range(dst_w):
            sx0 = dx * scale_x
            sx1 = (dx + 1) * scale_x
            ix0 = int(sx0)
            ix1 = min(src_w, int(sx1) + (1 if sx1 > int(sx1) else 0))

            sum_r = sum_g = sum_b = sum_a = sum_w = 0.0
            for sy in range(iy0, iy1):
                wy = min(sy + 1.0, sy1) - max(float(sy), sy0)
                if wy <= 0.0:
                    continue
                row_offset = sy * src_w * 4
                for sx in range(ix0, ix1):
                    wx = min(sx + 1.0, sx1) - max(float(sx), sx0)
                    if wx <= 0.0:
                        continue
                    w = wx * wy
                    p = row_offset + sx * 4
                    a = src[p + 3] / 255.0
                    sum_r += src[p] * a * w
                    sum_g += src[p + 1] * a * w
                    sum_b += src[p + 2] * a * w
                    sum_a += a * w
                    sum_w += w

            if sum_w <= 0.0 or sum_a <= 0.0:
                out[out_idx : out_idx + 4] = b"\x00\x00\x00\x00"
            else:
                out[out_idx] = max(0, min(255, int(round(sum_r / sum_a))))
                out[out_idx + 1] = max(0, min(255, int(round(sum_g / sum_a))))
                out[out_idx + 2] = max(0, min(255, int(round(sum_b / sum_a))))
                out[out_idx + 3] = max(0, min(255, int(round((sum_a / sum_w) * 255.0))))
            out_idx += 4

    return bytes(out)


def _composite_centered(
    bg_w: int,
    bg_h: int,
    bg_rgba: tuple[int, int, int, int],
    fg_w: int,
    fg_h: int,
    fg: bytes,
) -> bytes:
    """Alpha-composite a foreground RGBA image centered onto a solid background."""
    canvas = bytearray(bytes(bg_rgba) * (bg_w * bg_h))
    ox = (bg_w - fg_w) // 2
    oy = (bg_h - fg_h) // 2

    for y in range(fg_h):
        for x in range(fg_w):
            fp = (y * fg_w + x) * 4
            fa = fg[fp + 3] / 255.0
            if fa <= 0.0:
                continue
            bp = ((oy + y) * bg_w + (ox + x)) * 4
            inv = 1.0 - fa
            canvas[bp] = max(0, min(255, int(round(bg_rgba[0] * inv + fg[fp] * fa))))
            canvas[bp + 1] = max(0, min(255, int(round(bg_rgba[1] * inv + fg[fp + 1] * fa))))
            canvas[bp + 2] = max(0, min(255, int(round(bg_rgba[2] * inv + fg[fp + 2] * fa))))
            canvas[bp + 3] = 255

    return bytes(canvas)


def generate_all_assets(
    out_dir: Path = DEFAULT_OUT_DIR,
    source_icon: Path = DEFAULT_SOURCE_ICON,
) -> list[Path]:
    if not source_icon.is_file():
        raise FileNotFoundError(f"Canonical source icon not found: {source_icon}")

    src_w, src_h, src_rgba = _read_rgba_png(source_icon)
    out_dir.mkdir(parents=True, exist_ok=True)
    generated: list[Path] = []

    for filename, width, height in ASSET_SPECS:
        dest = out_dir / filename
        if width == height:
            pixels = _area_downsample_rgba(src_w, src_h, src_rgba, width, height)
        else:
            # Leave comfortable breathing room on wide tiles (120px inside 310x150).
            mark_size = int(round(min(width, height) * 0.80))
            mark = _area_downsample_rgba(src_w, src_h, src_rgba, mark_size, mark_size)
            pixels = _composite_centered(width, height, WIDE_BG_RGBA, mark_size, mark_size, mark)
        _write_rgba_png(dest, width, height, pixels)
        generated.append(dest)

    return generated


def main() -> int:
    parser = argparse.ArgumentParser(description="Resize canonical Orbit icon into MSIX assets.")
    parser.add_argument(
        "--source",
        type=Path,
        default=DEFAULT_SOURCE_ICON,
        help="Path to the high-resolution source PNG (default: mockups/icon.png).",
    )
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=DEFAULT_OUT_DIR,
        help="Output directory for generated MSIX PNG assets.",
    )
    args = parser.parse_args()
    paths = generate_all_assets(out_dir=args.out_dir, source_icon=args.source)
    for p in paths:
        print(f"Generated {p} ({p.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
