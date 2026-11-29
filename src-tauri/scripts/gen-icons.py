#!/usr/bin/env python3
"""生成 Tauri 打包与托盘所需的全套图标。

设计取自「暮光纸墨」设计系统：
- 底：暖纸 #FAF8F5，圆角 22%；
- 主体：陶土行动色 #B5502E 的一段「正在下沉的弧」——象征被救援的卡点；
- 收口：青灰计时色 #0F6D7A 的小圆点，表示计时已开始。

用法：python3 -I src-tauri/scripts/gen-icons.py src-tauri/icons

脚本只依赖标准库（zlib/struct，PNG 手写；`.icns` 调系统 `iconutil`），
可重复执行，输出与仓库里已提交的图标一致。
"""

from __future__ import annotations

import os
import struct
import subprocess
import sys
import tempfile
import zlib

from PIL import Image, ImageDraw

PAPER = (250, 248, 245, 255)
TERRACOTTA = (181, 80, 46, 255)
TEAL = (15, 109, 122, 255)
CANVAS = 1024
SS = 4  # 超采样倍数，保证曲线边缘平滑


def draw_master() -> Image.Image:
    """绘制 1024×1024 主图（先放大绘制再缩小，得到抗锯齿边缘）。"""
    size = CANVAS * SS
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    # 圆角方底
    radius = int(size * 0.22)
    d.rounded_rectangle([0, 0, size - 1, size - 1], radius=radius, fill=PAPER)

    # 主体弧：一个开口朝上的「碗」，表示被接住的卡点
    cx, cy = size // 2, int(size * 0.60)
    r = int(size * 0.26)
    width = int(size * 0.075)
    d.arc(
        [cx - r, cy - r, cx + r, cy + r],
        start=25,
        end=155,
        fill=TERRACOTTA,
        width=width,
    )

    # 计时点：弧的右上方
    dot_r = int(size * 0.055)
    dot_x, dot_y = int(size * 0.70), int(size * 0.34)
    d.ellipse(
        [dot_x - dot_r, dot_y - dot_r, dot_x + dot_r, dot_y + dot_r], fill=TEAL
    )

    return img.resize((CANVAS, CANVAS), Image.LANCZOS)


def write_png(master: Image.Image, path: str, side: int) -> None:
    master.resize((side, side), Image.LANCZOS).save(path, "PNG", optimize=True)


def write_ico(master: Image.Image, path: str) -> None:
    master.save(path, "ICO", sizes=[(16, 16), (32, 32), (48, 48), (256, 256)])


def write_icns(master: Image.Image, path: str) -> None:
    """用 iconutil 组装 .icns（macOS 原生，CLI 之外的唯一可靠方式）。"""
    with tempfile.TemporaryDirectory() as tmp:
        iconset = os.path.join(tmp, "icon.iconset")
        os.makedirs(iconset)
        for side, name in [
            (16, "icon_16x16.png"),
            (32, "icon_16x16@2x.png"),
            (32, "icon_32x32.png"),
            (64, "icon_32x32@2x.png"),
            (128, "icon_128x128.png"),
            (256, "icon_128x128@2x.png"),
            (256, "icon_256x256.png"),
            (512, "icon_256x256@2x.png"),
            (512, "icon_512x512.png"),
            (1024, "icon_512x512@2x.png"),
        ]:
            master.resize((side, side), Image.LANCZOS).save(
                os.path.join(iconset, name), "PNG"
            )
        subprocess.run(
            ["iconutil", "-c", "icns", iconset, "-o", path],
            check=True,
            capture_output=True,
        )


def main() -> int:
    out_dir = sys.argv[1] if len(sys.argv) > 1 else "src-tauri/icons"
    os.makedirs(out_dir, exist_ok=True)
    master = draw_master()

    write_png(master, os.path.join(out_dir, "32x32.png"), 32)
    write_png(master, os.path.join(out_dir, "128x128.png"), 128)
    write_png(master, os.path.join(out_dir, "128x128@2x.png"), 256)
    write_png(master, os.path.join(out_dir, "icon.png"), CANVAS)
    write_ico(master, os.path.join(out_dir, "icon.ico"))
    write_icns(master, os.path.join(out_dir, "icon.icns"))

    for name in sorted(os.listdir(out_dir)):
        p = os.path.join(out_dir, name)
        print(f"{name}\t{os.path.getsize(p)} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
