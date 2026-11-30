"""Generate minimal placeholder icons for the M1 Tauri scaffold (stdlib only)."""

from __future__ import annotations

import struct
import zlib
from pathlib import Path

OUT = Path(__file__).resolve().parents[1] / "src-tauri" / "icons"
COLOR = (56, 189, 248, 255)  # primary accent from style.css


def chunk(tag: bytes, data: bytes) -> bytes:
    return (
        struct.pack(">I", len(data))
        + tag
        + data
        + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    )


def make_png(size: int) -> bytes:
    row = b"\x00" + bytes(COLOR) * size
    raw = row * size
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def make_ico(images: list[tuple[int, bytes]]) -> bytes:
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries = b""
    payload = b""
    for size, png in images:
        dimension = 0 if size >= 256 else size
        entries += struct.pack(
            "<BBBBHHII", dimension, dimension, 0, 0, 1, 32, len(png), offset
        )
        payload += png
        offset += len(png)
    return header + entries + payload


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    images = [(32, make_png(32)), (128, make_png(128)), (256, make_png(256))]
    (OUT / "32x32.png").write_bytes(images[0][1])
    (OUT / "128x128.png").write_bytes(images[1][1])
    (OUT / "128x128@2x.png").write_bytes(images[2][1])
    (OUT / "icon.ico").write_bytes(make_ico(images))
    print(f"icons written to {OUT}")


if __name__ == "__main__":
    main()
