"""Zero-dependency macOS `.icns` generator for Orbit.

Decodes the canonical high-resolution Orbit icon (`mockups/icon.png`) using the
standard-library PNG helpers in `scripts/generate_msix_assets.py` and writes a
multi-resolution Apple Icon Image (`packaging/macos/Orbit.icns`) containing
embedded PNG chunks for all standard and Retina sizes (16px through 1024px).
"""

from __future__ import annotations

import argparse
from pathlib import Path
import struct
import sys
import zlib

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from scripts.generate_msix_assets import (  # noqa: E402
    PNG_SIGNATURE,
    _area_downsample_rgba,
    _png_chunk,
    _read_rgba_png,
)


REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_SOURCE_ICON = REPO_ROOT / "mockups" / "icon.png"
DEFAULT_OUTPUT_ICNS = REPO_ROOT / "packaging" / "macos" / "Orbit.icns"

# Standard macOS ICNS PNG-backed icon types and their exact pixel dimensions.
ICNS_SPECS: tuple[tuple[bytes, int], ...] = (
    (b"icp4", 16),
    (b"icp5", 32),
    (b"icp6", 64),
    (b"ic07", 128),
    (b"ic08", 256),
    (b"ic09", 512),
    (b"ic10", 1024),
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic13", 256),
    (b"ic14", 512),
)


def encode_rgba_png_bytes(width: int, height: int, pixels: bytes) -> bytes:
    """Encode raw 8-bit RGBA pixels into an in-memory PNG byte string."""
    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)
        raw.extend(pixels[y * stride : (y + 1) * stride])

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=9)
    return (
        PNG_SIGNATURE
        + _png_chunk(b"IHDR", ihdr)
        + _png_chunk(b"IDAT", idat)
        + _png_chunk(b"IEND", b"")
    )


def build_icns_bytes(src_w: int, src_h: int, src_rgba: bytes) -> bytes:
    """Build a multi-resolution ICNS archive from decoded RGBA source pixels."""
    rendered_by_size: dict[int, bytes] = {}
    body = bytearray()

    for chunk_type, size in ICNS_SPECS:
        png_data = rendered_by_size.get(size)
        if png_data is None:
            pixels = (
                src_rgba
                if (src_w == size and src_h == size)
                else _area_downsample_rgba(src_w, src_h, src_rgba, size, size)
            )
            png_data = encode_rgba_png_bytes(size, size, pixels)
            rendered_by_size[size] = png_data
        body.extend(struct.pack(">4sI", chunk_type, 8 + len(png_data)))
        body.extend(png_data)

    total_length = 8 + len(body)
    return struct.pack(">4sI", b"icns", total_length) + bytes(body)


def parse_icns_chunks(data: bytes) -> list[tuple[bytes, bytes]]:
    """Parse and validate an ICNS header and return `(chunk_type, payload)` pairs."""
    if len(data) < 8:
        raise ValueError(f"ICNS data too short: {len(data)} bytes")
    magic, total_len = struct.unpack(">4sI", data[:8])
    if magic != b"icns":
        raise ValueError(f"Invalid ICNS magic header: {magic!r}")
    if total_len != len(data):
        raise ValueError(f"ICNS declared length {total_len} does not match file size {len(data)}")

    chunks: list[tuple[bytes, bytes]] = []
    pos = 8
    while pos < len(data):
        if pos + 8 > len(data):
            raise ValueError(f"Truncated ICNS chunk header at offset {pos}")
        chunk_type, chunk_len = struct.unpack(">4sI", data[pos : pos + 8])
        if chunk_len < 8 or pos + chunk_len > len(data):
            raise ValueError(f"Invalid ICNS chunk length {chunk_len} for {chunk_type!r} at offset {pos}")
        chunks.append((chunk_type, data[pos + 8 : pos + chunk_len]))
        pos += chunk_len
    return chunks


def generate_icns(
    source_icon: Path = DEFAULT_SOURCE_ICON,
    output_path: Path = DEFAULT_OUTPUT_ICNS,
) -> Path:
    """Generate and write a multi-resolution `.icns` file from `source_icon`."""
    if not source_icon.is_file():
        raise FileNotFoundError(f"Canonical source icon not found: {source_icon}")

    src_w, src_h, src_rgba = _read_rgba_png(source_icon)
    icns_bytes = build_icns_bytes(src_w, src_h, src_rgba)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_bytes(icns_bytes)
    return output_path


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Generate Orbit.icns from the canonical PNG icon.")
    parser.add_argument(
        "--source",
        type=Path,
        default=DEFAULT_SOURCE_ICON,
        help="Path to the high-resolution source PNG (default: mockups/icon.png).",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=DEFAULT_OUTPUT_ICNS,
        help="Destination .icns path (default: packaging/macos/Orbit.icns).",
    )
    args = parser.parse_args(argv)
    out = generate_icns(source_icon=args.source, output_path=args.output)
    print(f"Generated {out} ({out.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
