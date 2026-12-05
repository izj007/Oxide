"""按窗口标题或进程名截一张图，输出 PNG。

没有 Pillow 的机器上也能用：直接走 Win32 GDI（BitBlt + GetDIBits），
PNG 用 zlib 手写（RGBA / 8bit / 无滤波），不依赖任何第三方库。

用法：
    python scripts/screenshot.py --title Oxide --out docs/images/screenshot-main.png
    python scripts/screenshot.py --pid 1234 --out shot.png
"""

from __future__ import annotations

import argparse
import ctypes
import struct
import sys
import time
import zlib
from ctypes import wintypes

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)

SRCCOPY = 0x00CC0020
SW_RESTORE = 9
DIB_RGB_COLORS = 0


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [
        ("biSize", wintypes.DWORD),
        ("biWidth", wintypes.LONG),
        ("biHeight", wintypes.LONG),
        ("biPlanes", wintypes.WORD),
        ("biBitCount", wintypes.WORD),
        ("biCompression", wintypes.DWORD),
        ("biSizeImage", wintypes.DWORD),
        ("biXPelsPerMeter", wintypes.LONG),
        ("biYPelsPerMeter", wintypes.LONG),
        ("biClrUsed", wintypes.DWORD),
        ("biClrImportant", wintypes.DWORD),
    ]


def find_window(title: str | None, pid: int | None) -> int:
    """按标题（子串匹配）或进程 id 找可见的顶层窗口。

    按标题匹配时优先选"进程名和标题一致"的窗口：桌面上可能有同名的资源管理器
    文件夹窗口（比如 D:\\Soft\\Oxide），只按标题会抓错。
    """
    hits: list[tuple[int, str, str]] = []  # (hwnd, 标题, 进程名)

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def enum_proc(hwnd, _param):
        if not user32.IsWindowVisible(hwnd):
            return True
        length = user32.GetWindowTextLengthW(hwnd)
        if length == 0:
            return True
        buf = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(hwnd, buf, length + 1)
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if (title and title.lower() in buf.value.lower()) or (pid and owner.value == pid):
            hits.append((hwnd, buf.value, process_name(owner.value)))
        return True

    user32.EnumWindows(enum_proc, 0)
    if not hits:
        raise SystemExit("没找到匹配的窗口")

    def rank(item: tuple[int, str, str]) -> tuple[int, int]:
        _hwnd, caption, exe = item
        # 进程名与标题相同（oxide.exe vs "Oxide"）最优先，其次是标题更短的
        starts = 0 if exe.lower().startswith(caption.strip().lower()) else 1
        exact = 0 if caption.strip().lower() == (title or "").lower() else 1
        return (starts, exact, len(caption))

    hits.sort(key=rank)
    return hits[0][0]


def process_name(pid: int) -> str:
    """进程可执行文件名（取不到就返回空串）。"""
    PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    handle = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not handle:
        return ""
    try:
        size = wintypes.DWORD(1024)
        buf = ctypes.create_unicode_buffer(size.value)
        if kernel32.QueryFullProcessImageNameW(handle, 0, buf, ctypes.byref(size)):
            return buf.value.rsplit("\\", 1)[-1]
        return ""
    finally:
        kernel32.CloseHandle(handle)


def write_png(path: str, width: int, height: int, bgra: bytes) -> None:
    """BGRA 像素 → PNG（RGBA8）。"""
    pixels = bytearray(bgra)
    # B 与 R 交换：扩展切片一次完成，比逐像素循环快得多
    pixels[0::4], pixels[2::4] = pixels[2::4], pixels[0::4]

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)  # filter type: None
        raw.extend(pixels[y * stride : (y + 1) * stride])

    def chunk(tag: bytes, data: bytes) -> bytes:
        body = struct.pack(">I", len(data)) + tag + data
        return body + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 6))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as fh:
        fh.write(png)


def capture(hwnd: int, path: str, method: str = "screen") -> tuple[int, int]:
    user32.ShowWindow(hwnd, SW_RESTORE)
    user32.SetForegroundWindow(hwnd)
    time.sleep(0.8)

    # 用客户区而不是窗口矩形：GetWindowRect 会把不可见的边框/阴影算进去，
    # 截出来底部会带一条属于背后窗口的杂边。
    client = wintypes.RECT()
    if not user32.GetClientRect(hwnd, ctypes.byref(client)):
        raise SystemExit("GetClientRect 失败")
    origin = wintypes.POINT(0, 0)
    if not user32.ClientToScreen(hwnd, ctypes.byref(origin)):
        raise SystemExit("ClientToScreen 失败")
    width = client.right - client.left
    height = client.bottom - client.top
    if width <= 0 or height <= 0:
        raise SystemExit(f"窗口尺寸异常: {width}x{height}")

    screen_dc = user32.GetDC(0)
    mem_dc = gdi32.CreateCompatibleDC(screen_dc)
    bitmap = gdi32.CreateCompatibleBitmap(screen_dc, width, height)
    gdi32.SelectObject(mem_dc, bitmap)
    try:
        if method == "print":
            # PW_RENDERFULLCONTENT：让窗口自己画一遍，被别的窗口挡住也能拿到内容。
            # GPUI 走 DirectComposition，只有这个标志有效果（0 会得到黑图）。
            if not user32.PrintWindow(hwnd, mem_dc, 2):
                raise SystemExit("PrintWindow 失败")
        elif not gdi32.BitBlt(
            mem_dc, 0, 0, width, height, screen_dc, origin.x, origin.y, SRCCOPY
        ):
            raise SystemExit("BitBlt 失败（窗口可能被遮挡或已最小化）")

        header = BITMAPINFOHEADER(
            biSize=ctypes.sizeof(BITMAPINFOHEADER),
            biWidth=width,
            biHeight=-height,  # 负值 = 自上而下
            biPlanes=1,
            biBitCount=32,
            biCompression=0,
        )
        size = width * height * 4
        buf = ctypes.create_string_buffer(size)
        if not gdi32.GetDIBits(
            mem_dc, bitmap, 0, height, buf, ctypes.byref(header), DIB_RGB_COLORS
        ):
            raise SystemExit("GetDIBits 失败")
        write_png(path, width, height, buf.raw)
    finally:
        gdi32.DeleteObject(bitmap)
        gdi32.DeleteDC(mem_dc)
        user32.ReleaseDC(0, screen_dc)

    return width, height


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--title", help="窗口标题子串，例如 Oxide")
    parser.add_argument("--pid", type=int, help="进程 id")
    parser.add_argument("--out", required=True, help="输出 PNG 路径")
    parser.add_argument(
        "--method",
        choices=["screen", "print"],
        default="screen",
        help="screen=抓屏幕区域（默认）；print=让窗口自己渲染，适合被遮挡时",
    )
    args = parser.parse_args()

    if not args.title and not args.pid:
        parser.error("--title 和 --pid 至少给一个")

    hwnd = find_window(args.title, args.pid)
    width, height = capture(hwnd, args.out, args.method)
    print(f"saved {args.out} ({width}x{height})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
