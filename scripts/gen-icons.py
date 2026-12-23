#!/usr/bin/env python3
"""Write simple DeskSignal PNG and ICO icons. No third-party packages."""

import struct
import zlib
from pathlib import Path

OUT = Path(__file__).resolve().parents[1] / "src-tauri" / "icons"


def chunk(tag: bytes, data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)


def png(width: int, height: int, pixel) -> bytes:
    rows = []
    for y in range(height):
        row = bytearray([0])
        for x in range(width):
            row.extend(pixel(x, y, width, height))
        rows.append(bytes(row))
    raw = b"".join(rows)
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def pixel(x: int, y: int, w: int, h: int) -> bytes:
    # Deep ink square with a signal bar. Readable at tray size.
    margin = max(1, w // 16)
    if x < margin or y < margin or x >= w - margin or y >= h - margin:
        return bytes((0, 0, 0, 0))
    nx = (x + 0.5) / w
    ny = (y + 0.5) / h
    # Three ascending bars.
    bars = ((0.22, 0.38, 0.62), (0.42, 0.58, 0.46), (0.62, 0.78, 0.30))
    for left, right, top in bars:
        if left <= nx <= right and top <= ny <= 0.78:
            return bytes((61, 214, 168, 255))
    return bytes((18, 32, 48, 255))


def ico(png_bytes: bytes, size: int) -> bytes:
    # PNG-compressed icon image, accepted by current Windows.
    header = struct.pack("<HHH", 0, 1, 1)
    entry = struct.pack("<BBBBHHII", size if size < 256 else 0, size if size < 256 else 0, 0, 0, 1, 32, len(png_bytes), 22)
    return header + entry + png_bytes


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    images = {}
    for size in (32, 128, 256):
        images[size] = png(size, size, pixel)
    (OUT / "32x32.png").write_bytes(images[32])
    (OUT / "128x128.png").write_bytes(images[128])
    (OUT / "icon.png").write_bytes(images[256])
    (OUT / "icon.ico").write_bytes(ico(images[256], 256))
    print(f"wrote icons in {OUT}")


if __name__ == "__main__":
    main()
