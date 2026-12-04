"""生成 Light Editor 应用图标（PNG + ICO），纯标准库实现，无需 Pillow。

设计跟 assets/icons/app-icon.svg 保持一致：
  圆角渐变底板 + 白色文稿 + 折角 + 三行正文 + 光束光标。
"""
import math
import struct
import zlib

SS = 4  # 超采样倍数


def lerp(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def rounded_rect_cov(px, py, x0, y0, x1, y1, r):
    """点是否落在圆角矩形内（用于 1 位覆盖率）。"""
    if px < x0 or px > x1 or py < y0 or py > y1:
        return False
    cx = min(max(px, x0 + r), x1 - r)
    cy = min(max(py, y0 + r), y1 - r)
    return (px - cx) ** 2 + (py - cy) ** 2 <= r * r or (x0 + r <= px <= x1 - r) or (y0 + r <= py <= y1 - r)


def render(size):
    """返回 size*size 的 RGBA 字节（每像素 4 字节）。"""
    W = size * SS
    # 画布
    buf = [[(0, 0, 0, 0)] * W for _ in range(W)]

    def put(x, y, color):
        if 0 <= x < W and 0 <= y < W:
            buf[y][x] = color

    tile_top = (0x5B, 0x8C, 0xFF)
    tile_mid = (0x3A, 0x5C, 0xE8)
    tile_bot = (0x24, 0x36, 0xC4)
    s = W / 256.0
    radius = 58 * s

    # 1) 底板：圆角矩形 + 对角渐变
    for y in range(W):
        for x in range(W):
            if rounded_rect_cov(x + 0.5, y + 0.5, 0, 0, W, W, radius):
                t = (x / W * 0.35 + y / W * 0.65)
                if t < 0.55:
                    c = lerp(tile_top, tile_mid, t / 0.55)
                else:
                    c = lerp(tile_mid, tile_bot, (t - 0.55) / 0.45)
                put(x, y, (c[0], c[1], c[2], 255))

    # 2) 顶部高光
    for y in range(int(0 * s), int(90 * s)):
        for x in range(W):
            if buf[y][x][3] == 0:
                continue
            a = max(0.0, 1.0 - (y / (90 * s)))
            base = buf[y][x]
            hl = (255, 255, 255, int(26 * a))
            r = int(base[0] + (hl[0] - base[0]) * (hl[3] / 255))
            g = int(base[1] + (hl[1] - base[1]) * (hl[3] / 255))
            b = int(base[2] + (hl[2] - base[2]) * (hl[3] / 255))
            put(x, y, (r, g, b, 255))

    # 3) 文稿（圆角 10）+ 折角
    dx0, dy0, dx1, dy1 = 68 * s, 40 * s, 176 * s, 226 * s
    for y in range(int(dy0), int(dy1)):
        for x in range(int(dx0), int(dx1)):
            if rounded_rect_cov(x + 0.5, y + 0.5, dx0, dy0, dx1, dy1, 10 * s):
                t = (y - dy0) / max(1.0, (dy1 - dy0))
                c = lerp((255, 255, 255), (0xEA, 0xF0, 0xFF), t)
                put(x, y, (c[0], c[1], c[2], 255))
    # 折角
    for y in range(int(dy0), int(dy0 + 34 * s)):
        for x in range(int(142 * s), int(dx1)):
            if x - 142 * s >= y - dy0 - 34 * s + 34 * s:
                pass
            if (dx1 - x) >= (y - dy0) * 0 and (x - 142 * s) <= (y - dy0):
                put(x, y, (0xB9, 0xCD, 0xFF, 255))

    # 4) 正文行
    lines = [(90, 112, 62, 0x4D), (90, 136, 86, 0x33), (90, 160, 48, 0x33)]
    for lx, ly, lw, alpha in lines:
        for y in range(int(ly * s), int((ly + 11) * s)):
            for x in range(int(lx * s), int((lx + lw) * s)):
                if 0 <= x < W and 0 <= y < W:
                    base = buf[y][x]
                    if base[3] == 0:
                        continue
                    a = alpha / 255.0
                    put(x, y, (
                        int(base[0] + (0x2B - base[0]) * a),
                        int(base[1] + (0x44 - base[1]) * a),
                        int(base[2] + (0xD8 - base[2]) * a),
                        255,
                    ))

    # 5) 光束（横向青色条）
    for y in range(int(88 * s), int(96 * s)):
        for x in range(int(90 * s), int(172 * s)):
            t = (x - 90 * s) / (82 * s)
            c = lerp((0x9B, 0xEB, 0xFF), (0x5F, 0xD4, 0xFF), t)
            put(x, y, (c[0], c[1], c[2], 255))

    # 6) 光标竖线 + 底线
    for y in range(int(180 * s), int(214 * s)):
        for x in range(int(85 * s), int(95 * s)):
            put(x, y, (0x2B, 0x44, 0xD8, 255))
    for y in range(int(212 * s), int(220 * s)):
        for x in range(int(104 * s), int(168 * s)):
            t = (x - 104 * s) / (64 * s)
            c = lerp((0x9B, 0xEB, 0xFF), (0x5F, 0xD4, 0xFF), t)
            put(x, y, (c[0], c[1], c[2], 255))

    # 下采样
    out = bytearray(size * size * 4)
    for y in range(size):
        for x in range(size):
            r = g = b = a = 0
            for dy in range(SS):
                for dx in range(SS):
                    px = buf[y * SS + dy][x * SS + dx]
                    r += px[0] * px[3]
                    g += px[1] * px[3]
                    b += px[2] * px[3]
                    a += px[3]
            n = SS * SS
            if a == 0:
                out[(y * size + x) * 4:(y * size + x) * 4 + 4] = b"\x00\x00\x00\x00"
            else:
                out[(y * size + x) * 4:(y * size + x) * 4 + 4] = bytes(
                    (r // a, g // a, b // a, a // n)
                )
    return bytes(out)


def png_bytes(size, rgba):
    raw = bytearray()
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y * size * 4:(y + 1) * size * 4])

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def dib_bytes(size, rgba):
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, size * size * 4, 0, 0, 0, 0)
    pixels = bytearray()
    for y in range(size - 1, -1, -1):
        for x in range(size):
            i = (y * size + x) * 4
            r, g, b, a = rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]
            pixels.extend((b, g, r, a))
    mask_row = ((size + 31) // 32) * 4
    mask = b"\x00" * (mask_row * size)
    return header + bytes(pixels) + mask


def ico_bytes(images):
    """images: [(size, payload_bytes)]，256 用 PNG，小尺寸用 DIB。"""
    count = len(images)
    header = struct.pack("<HHH", 0, 1, count)
    entries = b""
    offset = 6 + 16 * count
    payloads = b""
    for size, data in images:
        entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
        payloads += data
    return header + entries + payloads


def main():
    base = r"F:\项目管理\light-editor-rs\apps\desktop\assets"
    sizes = {256: None, 64: None, 48: None, 32: None, 16: None}
    for size in sizes:
        sizes[size] = render(size)

    # 主 PNG（256）
    with open(base + r"\app-icon.png", "wb") as f:
        f.write(png_bytes(256, sizes[256]))

    images = [(256, png_bytes(256, sizes[256]))]
    for size in (48, 32, 16):
        images.append((size, dib_bytes(size, sizes[size])))
    with open(base + r"\app-icon.ico", "wb") as f:
        f.write(ico_bytes(images))
    print("icon written")


if __name__ == "__main__":
    main()
