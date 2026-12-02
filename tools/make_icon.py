"""从图标原始素材生成程序图标所需的全部资源（幂等，可反复运行）。

原始素材：resources/icons/rufdir4.png（更换图标时覆盖它，或把路径作为
命令行参数传给本脚本）。若素材文件不存在，则退回把 rufdir.png 同时
当作素材，兼容早期「直接覆盖 rufdir.png」的用法，且不会二次量化。

素材若自带 alpha 通道（RGBA / 调色板 tRNS），直接使用；若是没有 alpha
的 RGB 图（例如导出时把透明背景合并成了近白色），则先用「四边近白色
flood-fill」抠掉浅色背景，并只对紧贴背景的过渡像素做 alpha 羽化：
既避免锯齿白边，也不误伤图标内部的浅色细节。

流程：
  1. 素材统一缩放到 256x256、量化为 256 色 PNG8，覆盖写回 rufdir.png
     （窗口 / 任务栏图标由 src/main.rs 内嵌，不依赖 resources 目录）。
  2. 生成多尺寸 rufdir.ico（exe 文件图标用）。
  3. 调用 Windows SDK 的 rc.exe 生成 resources/rufdir.res（build.rs 会链接）。

更换图标：把新图存为 resources/icons/rufdir4.png（或传路径参数），运行
    python tools/make_icon.py
然后 cargo build --release。
"""

import glob
import subprocess
import sys
from collections import deque
from pathlib import Path
from statistics import median

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
ICON_DIR = ROOT / "resources" / "icons"
SOURCE_PNG = ICON_DIR / "rufdir4.png"
ICON_PNG = ICON_DIR / "rufdir.png"
ICON_ICO = ICON_DIR / "rufdir.ico"
RES_RC = ROOT / "resources" / "rufdir.rc"
RES_OUT = ROOT / "resources" / "rufdir.res"
SIZES = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]


def has_alpha(img):
    """素材是否已经带透明通道。"""
    return img.mode in ("RGBA", "LA", "PA") or (
        img.mode == "P" and "transparency" in img.info
    )


def near_background(c):
    """浅灰白 / 近白背景：亮度高、饱和度低。"""
    return min(c) >= 232 and max(c) - min(c) <= 16


def cut_out_background(img):
    """把没有 alpha 的素材缩到 256px 后抠掉浅色背景，边缘做软过渡。"""
    img = img.convert("RGB")
    if img.size != (256, 256):
        img = img.resize((256, 256), Image.LANCZOS)
    w, h = img.size
    px = img.load()

    # 用四边近白像素的亮度中位数作为背景基准，推导羽化区间。
    edge_lums = []
    for x in range(w):
        for y in (0, 1, h - 2, h - 1):
            c = px[x, y]
            if near_background(c):
                edge_lums.append(min(c))
    for y in range(h):
        for x in (0, 1, w - 2, w - 1):
            c = px[x, y]
            if near_background(c):
                edge_lums.append(min(c))
    bg_lum = median(edge_lums) if edge_lums else 244.0
    dark = bg_lum - 39.0

    # 从四边出发做连通域 flood-fill；图标内部的浅色细节被深色边框隔开，
    # 不会被误判成背景。
    seen = bytearray(w * h)
    queue = deque()

    def seed(x, y):
        if not seen[y * w + x] and near_background(px[x, y]):
            seen[y * w + x] = 1
            queue.append((x, y))

    for x in range(w):
        seed(x, 0)
        seed(x, h - 1)
    for y in range(h):
        seed(0, y)
        seed(w - 1, y)
    while queue:
        x, y = queue.popleft()
        for nx, ny in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)):
            if 0 <= nx < w and 0 <= ny < h and not seen[ny * w + nx] and near_background(px[nx, ny]):
                seen[ny * w + nx] = 1
                queue.append((nx, ny))

    rgba = Image.new("RGBA", (w, h))
    out = rgba.load()
    for y in range(h):
        for x in range(w):
            if seen[y * w + x]:
                out[x, y] = (0, 0, 0, 0)
                continue
            r, g, b = px[x, y]
            # 只对紧贴背景的一圈像素做羽化，主体内部浅色区域保持不透明。
            edge = (
                (x > 0 and seen[y * w + x - 1])
                or (x < w - 1 and seen[y * w + x + 1])
                or (y > 0 and seen[(y - 1) * w + x])
                or (y < h - 1 and seen[(y + 1) * w + x])
            )
            if edge:
                t = (bg_lum - min(r, g, b)) / (bg_lum - dark)
                t = 0.0 if t < 0 else (1.0 if t > 1 else t)
                out[x, y] = (r, g, b, int(255 * t))
            else:
                out[x, y] = (r, g, b, 255)
    print(f"  抠除背景像素 {sum(seen)} / {w * h}，背景基准亮度 {bg_lum:.1f}")
    return rgba


def build_png(src):
    img = Image.open(src)
    if has_alpha(img):
        rgba = img.convert("RGBA")
        if rgba.size != (256, 256):
            rgba = rgba.resize((256, 256), Image.LANCZOS)
        how = "素材自带透明通道，直接复用"
    else:
        rgba = cut_out_background(img)
        how = "素材无 alpha，已抠除浅色背景并做边缘羽化"
    print(f"源图 {src.name} ({img.size[0]}x{img.size[1]} {img.mode}): {how}")
    # 256 色 PNG8：视觉几乎无损，体积约为 RGBA PNG 的 1/5。
    rgba.quantize(
        colors=256, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE
    ).save(ICON_PNG, optimize=True)
    print(f"rufdir.png  -> {Image.open(ICON_PNG).size} {ICON_PNG.stat().st_size} bytes")
    return Image.open(ICON_PNG).convert("RGBA")


def find_rc():
    found = sorted(glob.glob(r"C:\Program Files (x86)\Windows Kits\10\bin\*\x64\rc.exe"))
    if not found:
        raise SystemExit("找不到 Windows SDK 的 rc.exe，无法生成 rufdir.res")
    return found[-1]


def main():
    if len(sys.argv) > 1:
        given = Path(sys.argv[1])
        src = given if given.is_absolute() else (ROOT / given)
    else:
        src = SOURCE_PNG if SOURCE_PNG.exists() else ICON_PNG
    if not src.exists():
        raise SystemExit(f"找不到图标素材: {src}")

    rgba = build_png(src)
    rgba.save(ICON_ICO, sizes=SIZES)
    print(f"rufdir.ico  -> {ICON_ICO.stat().st_size} bytes")

    if not RES_RC.exists():
        RES_RC.write_text('1 ICON "resources/icons/rufdir.ico"\n', encoding="ascii")
    result = subprocess.run(
        [find_rc(), "/nologo", "/fo", str(RES_OUT), str(RES_RC)],
        cwd=str(ROOT),
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise SystemExit(f"rc.exe 失败:\n{result.stdout}\n{result.stderr}")
    print(f"rufdir.res  -> {RES_OUT.stat().st_size} bytes")


if __name__ == "__main__":
    main()
