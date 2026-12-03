"""Generate every resource needed for the program icon from rufdir.png (idempotent; safe to re-run).

Source artwork: resources/icons/rufdir.png. Overwrite it with a new image to change the icon, or pass
a path as a command-line argument. The script reads that image, writes the 256x256 PNG8 window icon
back to rufdir.png itself, then derives rufdir.ico and rufdir.res from it. Re-running is safe: a PNG8
image with alpha is reused as-is, so the light background is only cut out once.

If the artwork already has an alpha channel (RGBA / palette tRNS), use it as-is; for an RGB image
without alpha (e.g. a transparent background flattened to near-white during export), first cut out
the light background with four-edge near-white flood-fill, then feather only the transition pixels
touching the background: this avoids jagged white fringes without damaging light details inside the icon.

Steps:
  1. Scale the artwork to 256x256 and quantize to 256-color PNG8, overwriting rufdir.png
     (the window / taskbar icon is embedded by src/main.rs and does not depend on the resources directory).
  2. Generate multi-size rufdir.ico (used as the exe file icon).
  3. Call the Windows SDK rc.exe to generate resources/rufdir.res (linked by build.rs).

To change the icon: overwrite resources/icons/rufdir.png with the new image (or pass a path argument),
run
    python tools/make_icon.py
then cargo build --release.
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
ICON_PNG = ICON_DIR / "rufdir.png"
ICON_ICO = ICON_DIR / "rufdir.ico"
RES_RC = ROOT / "resources" / "rufdir.rc"
RES_OUT = ROOT / "resources" / "rufdir.res"
SIZES = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]


def has_alpha(img):
    """Whether the artwork already has an alpha channel."""
    return img.mode in ("RGBA", "LA", "PA") or (
        img.mode == "P" and "transparency" in img.info
    )


def near_background(c):
    """Light gray-white / near-white background: high brightness, low saturation."""
    return min(c) >= 232 and max(c) - min(c) <= 16


def cut_out_background(img):
    """Scale artwork without alpha to 256px, cut out the light background and soften the edges."""
    img = img.convert("RGB")
    if img.size != (256, 256):
        img = img.resize((256, 256), Image.LANCZOS)
    w, h = img.size
    px = img.load()

    # Use the median brightness of near-white pixels on the four edges as the background baseline to derive the feathering range.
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

    # Flood-fill connected regions from the four edges; light details inside the icon are separated by dark borders,
    # so they are not mistaken for background.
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
            # Feather only the ring of pixels touching the background; light areas inside the body stay fully opaque.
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
    print(f"  Removed background pixels {sum(seen)} / {w * h}, background luminance {bg_lum:.1f}")
    return rgba


def build_png(src):
    img = Image.open(src)
    if has_alpha(img):
        rgba = img.convert("RGBA")
        if rgba.size != (256, 256):
            rgba = rgba.resize((256, 256), Image.LANCZOS)
        how = "source has alpha channel; reused as-is"
    else:
        rgba = cut_out_background(img)
        how = "source has no alpha; light background removed and edges feathered"
    print(f"Source {src.name} ({img.size[0]}x{img.size[1]} {img.mode}): {how}")
    # 256-color PNG8: visually almost lossless, about 1/5 the size of an RGBA PNG.
    rgba.quantize(
        colors=256, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE
    ).save(ICON_PNG, optimize=True)
    print(f"rufdir.png  -> {Image.open(ICON_PNG).size} {ICON_PNG.stat().st_size} bytes")
    return Image.open(ICON_PNG).convert("RGBA")


def find_rc():
    found = sorted(glob.glob(r"C:\Program Files (x86)\Windows Kits\10\bin\*\x64\rc.exe"))
    if not found:
        raise SystemExit("Windows SDK rc.exe not found; cannot build rufdir.res")
    return found[-1]


def main():
    if len(sys.argv) > 1:
        given = Path(sys.argv[1])
        src = given if given.is_absolute() else (ROOT / given)
    else:
        src = ICON_PNG
    if not src.exists():
        raise SystemExit(f"Icon source not found: {src}")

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
        raise SystemExit(f"rc.exe failed:\n{result.stdout}\n{result.stderr}")
    print(f"rufdir.res  -> {RES_OUT.stat().st_size} bytes")


if __name__ == "__main__":
    main()
