"""Render rust-colored, flat icon candidates dominated by a bold letter R.

Produces a comparison sheet with each candidate at display size and at a
nearest-neighbor 32x32 zoom so legibility at taskbar size can be judged.
This is a design aid only; it does not touch the shipped icon resources.
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

OUT = Path(__file__).resolve().parent
FONT = Path(r"C:\Windows\Fonts\arialbd.ttf")
S = 4  # supersample factor for smooth edges
BASE = 256

# (name, base color, R color, accent color)
CANDIDATES = [
    ("V1 Deep Rust", "#A23E24", "#F5E6D2", "#7A2B18"),
    ("V2 Bright Rust", "#C25530", "#3A170E", "#8C3A1E"),
    ("V3 Copper", "#8E3B25", "#EBA96B", "#5E2416"),
    ("V4 Rust+White", "#C25530", "#FFF3E2", "#8C3A1E"),
]


def hexrgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i : i + 2], 16) for i in (0, 2, 4))


def render(base, letter, accent):
    n = BASE * S
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    # Rounded-square tile with a thin inner accent outline for depth, kept flat.
    m = int(12 * S)
    rad = int(54 * S)
    d.rounded_rectangle([m, m, n - m, n - m], radius=rad, fill=hexrgb(base))
    im = int(26 * S)
    d.rounded_rectangle(
        [im, im, n - im, n - im],
        radius=int(42 * S),
        outline=hexrgb(accent),
        width=int(3 * S),
    )

    # Bold R, sized to dominate the tile.
    font = ImageFont.truetype(str(FONT), int(168 * S))
    text = "R"
    box = d.textbbox((0, 0), text, font=font)
    tw, th = box[2] - box[0], box[3] - box[1]
    x = (n - tw) / 2 - box[0]
    y = (n - th) / 2 - box[1] + int(2 * S)
    d.text((x, y), text, font=font, fill=hexrgb(letter))
    return img.resize((BASE, BASE), Image.LANCZOS)


def main():
    big = []
    small = []
    for name, base, letter, accent in CANDIDATES:
        im = render(base, letter, accent)
        im.save(OUT / f"icon_candidate_{name.split()[0].lower()}.png")
        big.append((name, im))
        small_im = im.resize((32, 32), Image.LANCZOS)
        bg = Image.new("RGBA", (32, 32), (255, 255, 255, 255))
        bg.alpha_composite(small_im)
        small.append((name, bg.convert("RGB")))

    cell = 300
    header = 44
    zoom = 160
    sheet = Image.new("RGB", (cell * len(big), header + cell + zoom + 20), "#EFEAE4")
    d = ImageDraw.Draw(sheet)
    label_font = ImageFont.truetype(str(FONT), 22)
    for i, (name, im) in enumerate(big):
        ox = i * cell
        d.text((ox + 16, 12), name, font=label_font, fill="#3A2A20")
        sheet.paste(im, (ox + (cell - BASE) // 2, header), im)
        z = small[i][1].resize((zoom, zoom), Image.NEAREST)
        d.text((ox + 16, header + cell + 6), "32x32 (nearest zoom)", font=ImageFont.truetype(str(FONT), 15), fill="#6A5548")
        sheet.paste(z, (ox + (cell - zoom) // 2, header + cell + 28))
    out = OUT / "icon_candidates.png"
    sheet.save(out)
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
