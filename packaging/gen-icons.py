"""Genere les icones RustNav (meme dessin partout).
Sortie : installer/assets/setup.ico (16/32/48/256) et packaging/icon-256.png.
Usage : python packaging/gen-icons.py   (necessite Pillow)
"""
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
S = 1024  # rendu en haute resolution puis reduction (anticrenelage)


def lerp(a, b, t):
    return tuple(int(round(a[i] + (b[i] - a[i]) * t)) for i in range(3))


def render(size=S):
    c1, c2 = (0xF9, 0x73, 0x16), (0xB9, 0x1C, 0x1C)
    grad = Image.new("RGBA", (size, size))
    px = grad.load()
    for y in range(size):
        for x in range(size):
            t = (x + y) / (2 * (size - 1))
            px[x, y] = lerp(c1, c2, t) + (255,)
    mask = Image.new("L", (size, size), 0)
    m = int(size * 0.03)
    ImageDraw.Draw(mask).ellipse((m, m, size - m, size - m), fill=255)
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    img.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(img)
    r = size * 0.27
    cx = cy = size / 2
    d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=(255, 255, 255, 255))
    r2 = size * 0.10
    d.ellipse((cx - r2, cy - r2, cx + r2, cy + r2), fill=(0x9A, 0x34, 0x12, 255))
    return img


def main():
    big = render()
    sizes = [16, 32, 48, 256]
    imgs = [big.resize((s, s), Image.LANCZOS) for s in sizes]
    ico = ROOT / "installer" / "assets" / "setup.ico"
    ico.parent.mkdir(parents=True, exist_ok=True)
    imgs[-1].save(ico, format="ICO", sizes=[(s, s) for s in sizes], append_images=imgs[:-1])
    png = ROOT / "packaging" / "icon-256.png"
    imgs[-1].save(png, format="PNG", optimize=True)
    print("ok:", ico, png)


if __name__ == "__main__":
    main()
