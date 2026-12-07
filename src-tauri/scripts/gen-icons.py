#!/usr/bin/env python3
"""生成 Tauri 打包与托盘所需的全套 MONO PULSE（零度脉冲）应用图标。

设计取自 MONO PULSE 工业仪表设计语言：
- 底：曜石黑磨砂圆角方体（#17171C → #070709）+ 顶边银白镜面微倒角 + 顶部微弱信号晕光；
- 表盘：内嵌暗石墨圆盘 + 24 刻度精密计时外环 + 纯白（#FAFAFA）260° 进度圆弧（象征突破惯性）；
- 核心：唯一信号色炽橙（#FF5500）四面棱镜脉冲核 + 中心纯白光点（与破壁庆典徽章呼应）。

用法：python3 -I src-tauri/scripts/gen-icons.py src-tauri/icons

纯 Python 标准库实现（零第三方依赖、零外部子进程：解析 SDF 抗锯齿渲染 +
手写 PNG / ICO / Apple ICNS 容器），全平台可重复执行，跨尺寸边缘锐利。
"""

from __future__ import annotations

import math
import os
import struct
import sys
import zlib
from typing import Iterable

CANVAS = 1024
TAU = math.pi * 2.0


def clamp(v: float, lo: float = 0.0, hi: float = 1.0) -> float:
    return lo if v < lo else (hi if v > hi else v)


def smoothstep(edge0: float, edge1: float, x: float) -> float:
    t = clamp((x - edge0) / (edge1 - edge0))
    return t * t * (3.0 - 2.0 * t)


def blend(
    base: tuple[float, float, float, float],
    over: tuple[float, float, float, float],
) -> tuple[float, float, float, float]:
    """标准 Porter-Duff source-over 预乘友好混合（通道均为 0..1）。"""
    br, bg, bb, ba = base
    or_, og, ob, oa = over
    if oa <= 0.0:
        return base
    if oa >= 1.0:
        return over
    out_a = oa + ba * (1.0 - oa)
    if out_a <= 1e-6:
        return (0.0, 0.0, 0.0, 0.0)
    inv = 1.0 / out_a
    return (
        (or_ * oa + br * ba * (1.0 - oa)) * inv,
        (og * oa + bg * ba * (1.0 - oa)) * inv,
        (ob * oa + bb * ba * (1.0 - oa)) * inv,
        out_a,
    )


def sd_rounded_box(px: float, py: float, bx: float, by: float, r: float) -> float:
    qx = abs(px) - bx + r
    qy = abs(py) - by + r
    return (
        math.hypot(max(qx, 0.0), max(qy, 0.0))
        + min(max(qx, qy), 0.0)
        - r
    )


def sd_segment(
    px: float, py: float, ax: float, ay: float, bx: float, by: float
) -> float:
    pax, pay = px - ax, py - ay
    bax, bay = bx - ax, by - ay
    denom = bax * bax + bay * bay
    h = clamp((pax * bax + pay * bay) / denom) if denom > 0.0 else 0.0
    return math.hypot(pax - bax * h, pay - bay * h)


def sd_arc(
    px: float,
    py: float,
    radius: float,
    half_thickness: float,
    start_deg: float,
    sweep_deg: float,
) -> float:
    """圆角端帽圆弧的精确 SDF（角度按屏幕坐标系：0° 为右，-90° 为正上，顺时针为正）。"""
    ang = math.degrees(math.atan2(py, px))
    rel = (ang - start_deg) % 360.0
    if rel <= sweep_deg:
        dist = abs(math.hypot(px, py) - radius)
    else:
        a0 = math.radians(start_deg)
        a1 = math.radians(start_deg + sweep_deg)
        d0 = math.hypot(px - math.cos(a0) * radius, py - math.sin(a0) * radius)
        d1 = math.hypot(px - math.cos(a1) * radius, py - math.sin(a1) * radius)
        dist = min(d0, d1)
    return dist - half_thickness


def render_rgba(size: int) -> bytearray:
    """使用解析 SDF 逐像素渲染指定尺寸的 MONO PULSE 图标（返回 RGBA bytearray）。"""
    buf = bytearray(size * size * 4)
    inv_half = 2.0 / size
    aa = 2.1 / size  # 约 1px 解析抗锯齿过渡带

    # 预计算 24 条精密刻度线端点（仅每 15° 一条，含 4 条主刻度）
    ticks: list[tuple[float, float, float, float, float, float]] = []
    for i in range(24):
        deg = i * 15.0 - 90.0
        rad = math.radians(deg)
        major = (i % 6) == 0
        r_in = 0.625 if major else 0.655
        r_out = 0.725 if major else 0.710
        half_w = 0.0115 if major else 0.0068
        alpha = 0.36 if major else 0.15
        ca, sa = math.cos(rad), math.sin(rad)
        ticks.append((ca * r_in, sa * r_in, ca * r_out, sa * r_out, half_w, alpha))

    # 主纯白圆弧：从正上 -90° 顺时针扫过 260° 至 170°
    arc_r = 0.465
    arc_half_t = 0.056
    arc_start = -90.0
    arc_sweep = 260.0

    # 弧首指示点（正上 -90° 偏左开口对侧的 12 点位，强化仪表感）
    head_rad = math.radians(arc_start + arc_sweep)
    head_x = math.cos(head_rad) * arc_r
    head_y = math.sin(head_rad) * arc_r

    # 中心破壁棱镜（菱形半径）
    prism_r = 0.245
    sqrt2 = math.sqrt(2.0)

    idx = 0
    for y in range(size):
        ny = (y + 0.5) * inv_half - 1.0  # [-1, +1], 向上为负
        t_vert = (ny + 1.0) * 0.5

        # 背景纵深曜石黑渐变（#17171C → #070709）
        bg_r = 0.090 * (1.0 - t_vert) + 0.028 * t_vert
        bg_g = 0.090 * (1.0 - t_vert) + 0.028 * t_vert
        bg_b = 0.110 * (1.0 - t_vert) + 0.036 * t_vert

        for x in range(size):
            nx = (x + 0.5) * inv_half - 1.0

            # 1. 圆角方底裁剪（22.5% 圆角，贴合 macOS 图标规范）
            d_box = sd_rounded_box(nx, ny, 0.992, 0.992, 0.45)
            box_alpha = 1.0 - smoothstep(-aa, aa, d_box)
            if box_alpha <= 0.0:
                idx += 4
                continue

            col = (bg_r, bg_g, bg_b, 1.0)

            # 2. 顶部微弱信号晕光（#FF5500，极克制环境光）
            d_top_glow = math.hypot(nx, (ny + 0.62) * 1.15)
            if d_top_glow < 1.15:
                glow = (1.0 - smoothstep(0.0, 1.15, d_top_glow)) ** 2 * 0.14
                col = blend(col, (1.0, 0.333, 0.0, glow))

            # 3. 内嵌精密暗石墨表盘（r = 0.77）
            rad_c = math.hypot(nx, ny)
            d_dial = rad_c - 0.775
            if d_dial < aa:
                dial_cov = 1.0 - smoothstep(-aa, aa, d_dial)
                col = blend(col, (0.043, 0.043, 0.052, dial_cov * 0.72))
                # 表盘细镜面边缘
                rim_cov = 1.0 - smoothstep(0.0, aa * 1.6, abs(d_dial))
                if rim_cov > 0.0:
                    rim_a = (0.13 if ny < 0.0 else 0.06) * rim_cov
                    col = blend(col, (1.0, 1.0, 1.0, rim_a))

            # 4. 24 刻度精密表圈（只在刻度环带内评估，极大加速）
            if 0.59 <= rad_c <= 0.76:
                for ax, ay, bx, by, hw, ta in ticks:
                    ds = sd_segment(nx, ny, ax, ay, bx, by) - hw
                    if ds < aa:
                        tc = (1.0 - smoothstep(-aa, aa, ds)) * ta
                        col = blend(col, (1.0, 1.0, 1.0, tc))
                        break

            # 5. 暗底圆轨（完整 360° 极淡轨道，与纯白进度弧形成对比）
            d_track = abs(rad_c - arc_r) - arc_half_t
            if d_track < aa:
                tr_cov = (1.0 - smoothstep(-aa, aa, d_track)) * 0.095
                col = blend(col, (1.0, 1.0, 1.0, tr_cov))

            # 6. 260° 纯白精密圆弧（Chronograph Active Arc）
            if abs(rad_c - arc_r) < arc_half_t + 0.04:
                d_a = sd_arc(nx, ny, arc_r, arc_half_t, arc_start, arc_sweep)
                if d_a < aa:
                    arc_cov = 1.0 - smoothstep(-aa, aa, d_a)
                    # 轻微顶部金属高光层次（#FFFFFF → #E4E4E7）
                    sh = 0.99 - 0.09 * t_vert
                    col = blend(col, (sh, sh, sh + 0.008, arc_cov))

            # 7. 弧首炽橙微标点（强化推进方向感）
            d_head = math.hypot(nx - head_x, ny - head_y) - 0.028
            if d_head < aa:
                hc = 1.0 - smoothstep(-aa, aa, d_head)
                col = blend(col, (1.0, 0.333, 0.0, hc))

            # 8. 中心炽橙光学微晕
            if rad_c < 0.42:
                core_glow = (1.0 - smoothstep(0.0, 0.42, rad_c)) ** 2.2 * 0.34
                col = blend(col, (1.0, 0.333, 0.0, core_glow))

            # 9. 中心四面棱镜脉冲核（唯一信号色 #FF5500，四象限刻面光影）
            d_prism = (abs(nx) + abs(ny) - prism_r) / sqrt2
            if d_prism < aa:
                p_cov = 1.0 - smoothstep(-aa, aa, d_prism)
                if ny <= 0.0 and nx <= 0.0:
                    pr, pg, pb = 1.00, 0.44, 0.14  # 左上受光面
                elif ny <= 0.0 and nx > 0.0:
                    pr, pg, pb = 1.00, 0.333, 0.00  # 右上纯炽橙面
                elif ny > 0.0 and nx <= 0.0:
                    pr, pg, pb = 0.87, 0.27, 0.00  # 左下折光面
                else:
                    pr, pg, pb = 0.72, 0.21, 0.00  # 右下暗面
                col = blend(col, (pr, pg, pb, p_cov))

                # 棱镜上边缘高光线
                if ny < 0.0:
                    edge_cov = (1.0 - smoothstep(0.0, aa * 1.8, abs(d_prism))) * 0.42
                    col = blend(col, (1.0, 0.92, 0.86, edge_cov * p_cov))

            # 10. 中心纯白核点（与破壁庆典徽章完全呼应）
            d_pin = rad_c - 0.056
            if d_pin < aa:
                pin_cov = 1.0 - smoothstep(-aa, aa, d_pin)
                col = blend(col, (0.985, 0.985, 0.992, pin_cov))

            # 11. 外轮廓机械加工银白内倒角（上亮下暗，深浅桌面均清晰立起）
            d_bevel = abs(d_box + 0.011) - 0.0065
            if d_bevel < aa and d_box < 0.0:
                bev_cov = 1.0 - smoothstep(-aa, aa, d_bevel)
                bev_alpha = (0.24 * (1.0 - t_vert) + 0.06 * t_vert) * bev_cov
                col = blend(col, (1.0, 1.0, 1.0, bev_alpha))

            buf[idx] = int(clamp(col[0]) * 255.0 + 0.5)
            buf[idx + 1] = int(clamp(col[1]) * 255.0 + 0.5)
            buf[idx + 2] = int(clamp(col[2]) * 255.0 + 0.5)
            buf[idx + 3] = int(clamp(box_alpha) * 255.0 + 0.5)
            idx += 4

    return buf


def downsample_half(src: bytearray, size: int) -> bytearray:
    """精确 2×2 预乘盒式降采样（幂次尺寸链零锯齿）。"""
    half = size // 2
    out = bytearray(half * half * 4)
    stride = size * 4
    o_idx = 0
    for y in range(half):
        row0 = (y * 2) * stride
        row1 = row0 + stride
        for x in range(half):
            c0 = row0 + x * 8
            c1 = c0 + 4
            c2 = row1 + x * 8
            c3 = c2 + 4
            a0, a1, a2, a3 = src[c0 + 3], src[c1 + 3], src[c2 + 3], src[c3 + 3]
            a_sum = a0 + a1 + a2 + a3
            if a_sum == 0:
                o_idx += 4
                continue
            r = (src[c0] * a0 + src[c1] * a1 + src[c2] * a2 + src[c3] * a3) // a_sum
            g = (
                src[c0 + 1] * a0
                + src[c1 + 1] * a1
                + src[c2 + 1] * a2
                + src[c3 + 1] * a3
            ) // a_sum
            b = (
                src[c0 + 2] * a0
                + src[c1 + 2] * a1
                + src[c2 + 2] * a2
                + src[c3 + 2] * a3
            ) // a_sum
            out[o_idx] = r
            out[o_idx + 1] = g
            out[o_idx + 2] = b
            out[o_idx + 3] = (a_sum + 2) // 4
            o_idx += 4
    return out


def encode_png(rgba: bytes | bytearray, width: int, height: int) -> bytes:
    """纯标准库写入标准 8-bit RGBA PNG。"""
    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)  # Filter type 0 (None)
        start = y * stride
        raw.extend(rgba[start : start + stride])

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), level=9))
        + chunk(b"IEND", b"")
    )


def write_png(path: str, rgba: bytes | bytearray, side: int) -> None:
    with open(path, "wb") as f:
        f.write(encode_png(rgba, side, side))


def write_ico(path: str, entries: Iterable[tuple[int, bytes]]) -> None:
    """写入现代多尺寸 PNG-in-ICO（16 / 32 / 48 / 256，Windows 原生支持）。"""
    items = list(entries)
    header = struct.pack("<HHH", 0, 1, len(items))
    offset = 6 + 16 * len(items)
    dir_entries = bytearray()
    payload = bytearray()
    for side, png_bytes in items:
        dim = 0 if side >= 256 else side
        dir_entries.extend(
            struct.pack(
                "<BBBBHHII",
                dim,
                dim,
                0,
                0,
                1,
                32,
                len(png_bytes),
                offset,
            )
        )
        payload.extend(png_bytes)
        offset += len(png_bytes)
    with open(path, "wb") as f:
        f.write(header + bytes(dir_entries) + bytes(payload))


def write_icns(path: str, mipmaps: dict[int, bytes]) -> None:
    """直接按 Apple ICNS 规范封装全套 PNG 块（兼容 macOS 标准与 Retina 尺寸）。"""
    chunks = bytearray()
    for ostype, side in [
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
    ]:
        data = mipmaps[side]
        chunks.extend(ostype)
        chunks.extend(struct.pack(">I", 8 + len(data)))
        chunks.extend(data)

    with open(path, "wb") as f:
        f.write(b"icns")
        f.write(struct.pack(">I", 8 + len(chunks)))
        f.write(chunks)


def main() -> int:
    out_dir = sys.argv[1] if len(sys.argv) > 1 else "src-tauri/icons"
    os.makedirs(out_dir, exist_ok=True)

    # 渲染 1024×1024 母图并构建 512→16 精确幂次 mipmap 链
    rgba_by_size: dict[int, bytearray] = {CANVAS: render_rgba(CANVAS)}
    cur = CANVAS
    while cur > 16:
        nxt = cur // 2
        rgba_by_size[nxt] = downsample_half(rgba_by_size[cur], cur)
        cur = nxt

    png_by_size: dict[int, bytes] = {
        side: encode_png(buf, side, side) for side, buf in rgba_by_size.items()
    }
    # Windows ICO 需要 48×48，直接用 96→48 精确降采样获得无损锐利度
    rgba_48 = downsample_half(render_rgba(96), 96)
    png_48 = encode_png(rgba_48, 48, 48)

    write_png(os.path.join(out_dir, "32x32.png"), rgba_by_size[32], 32)
    write_png(os.path.join(out_dir, "128x128.png"), rgba_by_size[128], 128)
    write_png(os.path.join(out_dir, "128x128@2x.png"), rgba_by_size[256], 256)
    write_png(os.path.join(out_dir, "icon.png"), rgba_by_size[CANVAS], CANVAS)

    write_ico(
        os.path.join(out_dir, "icon.ico"),
        [
            (16, png_by_size[16]),
            (32, png_by_size[32]),
            (48, png_48),
            (256, png_by_size[256]),
        ],
    )
    write_icns(os.path.join(out_dir, "icon.icns"), png_by_size)

    for name in sorted(os.listdir(out_dir)):
        p = os.path.join(out_dir, name)
        print(f"{name}\t{os.path.getsize(p)} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
