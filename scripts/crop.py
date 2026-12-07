"""从截屏里裁一块并放大，方便读状态栏的「行/列」。

只依赖标准库：PNG 是自己写的（RGBA8 / 无滤波），所以解码也就是 zlib + 去滤波字节。
"""

from __future__ import annotations

import os
import struct
import sys
import zlib


def load(path: str):
    data = open(path, "rb").read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", "不是 PNG"
    pos, idat = 8, b""
    width = height = 0
    while pos < len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        kind = data[pos + 4 : pos + 8]
        chunk = data[pos + 8 : pos + 8 + length]
        if kind == b"IHDR":
            width, height, depth, color = struct.unpack(">IIBB", chunk[:10])
            assert depth == 8 and color == 6, f"只支持 RGBA8，实际 {depth}/{color}"
        elif kind == b"IDAT":
            idat += chunk
        pos += 12 + length
    raw = zlib.decompress(idat)
    stride = width * 4 + 1
    rows = []
    for y in range(height):
        line = raw[y * stride : (y + 1) * stride]
        assert line[0] == 0, "只支持滤波类型 0"
        rows.append(line[1:])
    return width, height, rows


def write(path: str, width: int, height: int, rows) -> None:
    raw = bytearray()
    for row in rows:
        raw.append(0)
        raw.extend(row)

    def chunk(kind: bytes, payload: bytes) -> bytes:
        return (
            struct.pack(">I", len(payload))
            + kind
            + payload
            + struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF)
        )

    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(bytes(raw), 6))
    png += chunk(b"IEND", b"")
    open(path, "wb").write(png)


def crop(src: str, dst: str, x0: int, y0: int, x1: int, y1: int, scale: int = 3) -> None:
    width, height, rows = load(src)
    x1 = min(x1, width)
    y1 = min(y1, height)
    out = []
    for y in range(y0, y1):
        row = bytearray()
        for x in range(x0, x1):
            pixel = rows[y][x * 4 : x * 4 + 4]
            row.extend(pixel * scale)
        for _ in range(scale):
            out.append(bytes(row))
    write(dst, (x1 - x0) * scale, len(out), out)
    print(f"cropped {x1 - x0}x{y1 - y0} -> {dst}")


if __name__ == "__main__":
    if len(sys.argv) != 8:
        print("用法: crop.py <src> <dst> <x0> <y0> <x1> <y1> <scale>")
        raise SystemExit(2)
    crop(
        sys.argv[1],
        sys.argv[2],
        int(sys.argv[3]),
        int(sys.argv[4]),
        int(sys.argv[5]),
        int(sys.argv[6]),
        int(sys.argv[7]),
    )
    _ = os.environ.get("TEMP")
