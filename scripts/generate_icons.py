"""生成 FreeSync 应用图标（无需外部设计工具）。"""

import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
ICON_DIR = ROOT / "src-tauri" / "icons"
ICON_DIR.mkdir(parents=True, exist_ok=True)

SIZE = 1024


def lerp(a, b, t):
    return int(a + (b - a) * t)


def make_base():
    # 对角渐变底
    grad = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    px = grad.load()
    c1 = (79, 70, 229)   # indigo
    c2 = (14, 165, 233)  # sky
    for y in range(SIZE):
        for x in range(SIZE):
            t = (x + y) / (2 * SIZE)
            px[x, y] = (lerp(c1[0], c2[0], t), lerp(c1[1], c2[1], t), lerp(c1[2], c2[2], t), 255)

    mask = Image.new("L", (SIZE, SIZE), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, SIZE - 1, SIZE - 1), radius=224, fill=255)

    canvas = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    canvas.paste(grad, (0, 0), mask)

    # 顶部柔光
    glow = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse((120, -260, 900, 420), fill=(255, 255, 255, 46))
    glow = glow.filter(ImageFilter.GaussianBlur(90))
    canvas.alpha_composite(glow, (0, 0))
    canvas.putalpha(mask)
    return canvas


def arrow_head(draw, cx, cy, radius, angle, size=104):
    a = math.radians(angle)
    x = cx + radius * math.cos(a)
    y = cy + radius * math.sin(a)
    tx, ty = -math.sin(a), math.cos(a)
    px, py = ty, -tx
    tip = (x + tx * size * 0.62, y + ty * size * 0.62)
    b1 = (x - tx * size * 0.38 + px * size * 0.44, y - ty * size * 0.38 + py * size * 0.44)
    b2 = (x - tx * size * 0.38 - px * size * 0.44, y - ty * size * 0.38 - py * size * 0.44)
    draw.polygon([tip, b1, b2], fill=(255, 255, 255, 255))


def make_icon():
    canvas = make_base()
    d = ImageDraw.Draw(canvas)
    cx = cy = SIZE // 2
    r = 250
    box = (cx - r, cy - r, cx + r, cy + r)
    white = (255, 255, 255, 255)
    d.arc(box, start=35, end=158, fill=white, width=66)
    d.arc(box, start=215, end=338, fill=white, width=66)
    arrow_head(d, cx, cy, r, 158)
    arrow_head(d, cx, cy, r, 338)
    # 中心小点，让图形更有识别度
    d.ellipse((cx - 26, cy - 26, cx + 26, cy + 26), fill=(255, 255, 255, 210))
    return canvas


def main():
    icon = make_icon()
    icon.save(ICON_DIR / "icon.png")

    for name, size in [
        ("32x32.png", 32),
        ("128x128.png", 128),
        ("128x128@2x.png", 256),
        ("icon-256.png", 256),
        ("icon-512.png", 512),
    ]:
        icon.resize((size, size), Image.Resampling.LANCZOS).save(ICON_DIR / name)

    icon.save(
        ICON_DIR / "icon.ico",
        format="ICO",
        sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )

    try:
        icon.save(
            ICON_DIR / "icon.icns",
            format="ICNS",
            sizes=[(32, 32), (128, 128), (256, 256), (512, 512), (1024, 1024)],
        )
    except Exception as exc:  # pragma: no cover - Tauri CLI 会重新生成
        print(f"ICNS generation skipped: {exc}")

    print(f"Icons written to {ICON_DIR}")


if __name__ == "__main__":
    main()
