#!/usr/bin/env python3
"""Generate FreeSync icons in a clean macOS style.

No external deps except Pillow. Uses high-resolution supersampling and pure alpha
for the menu-bar (template) icon so it matches other macOS status-bar apps.

Usage:
  python3 scripts/generate_icons.py --preview --out /path/to/candidates
  python3 scripts/generate_icons.py --scheme aurora --all
"""

from __future__ import annotations

import argparse
import math
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
ICONS_DIR = ROOT / "src-tauri" / "icons"

SUPER = 2048          # supersampled canvas
FINAL = 1024          # exported main icon size
SQUIRCLE = 0.82       # icon body relative to canvas (macOS leaves ~9% inset)
SUPERELLIPSE_N = 5.0  # Apple-style continuous rounded square

SCHEMES = {
    "aurora": {
        "label": "玻璃蓝紫（推荐）",
        "stops": [(0.0, "#38BDF8"), (0.42, "#4F46E5"), (1.0, "#A855F7")],
        "stroke": "#FFFFFF",
        "symbol": "#FFFFFF",
        "glow": None,
        "highlight": 66,
    },
    "midnight": {
        "label": "深色发光",
        "stops": [(0.0, "#1E3A5F"), (0.5, "#111827"), (1.0, "#050B1A")],
        "stroke": "#7DD3FC",
        "symbol": "#67E8F9",
        "glow": "#22D3EE",
        "highlight": 26,
    },
    "porcelain": {
        "label": "浅色极简",
        "stops": [(0.0, "#FFFFFF"), (0.55, "#F1F5F9"), (1.0, "#DDE5EF")],
        "stroke": "#FFFFFF",
        "symbol": "#4F46E5",
        "glow": None,
        "highlight": 46,
    },
}


def hex_rgb(value: str) -> tuple[int, int, int]:
    value = value.lstrip("#")
    return tuple(int(value[i:i + 2], 16) for i in (0, 2, 4))


def mix(a: tuple[int, int, int], b: tuple[int, int, int], t: float) -> tuple[int, int, int]:
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))


def vertical_gradient(size: int, stops: list[tuple[float, str]]) -> Image.Image:
    colors = [(pos, hex_rgb(c)) for pos, c in stops]
    strip = Image.new("RGB", (1, size))
    px = strip.load()
    for y in range(size):
        t = y / max(1, size - 1)
        for i in range(len(colors) - 1):
            p0, c0 = colors[i]
            p1, c1 = colors[i + 1]
            if t <= p1:
                local = (t - p0) / max(1e-6, p1 - p0)
                px[0, y] = mix(c0, c1, max(0.0, min(1.0, local)))
                break
        else:
            px[0, y] = colors[-1][1]
    return strip.resize((size, size), Image.Resampling.BILINEAR)


def squircle_mask(size: int, side: float, exponent: float = SUPERELLIPSE_N) -> Image.Image:
    """Anti-aliased superellipse mask, built scanline-by-scanline (no numpy)."""
    mask = Image.new("L", (size, size), 0)
    draw = ImageDraw.Draw(mask)
    cx = cy = size / 2
    a = b = side / 2
    for y in range(size):
        t = abs(y - cy) / b
        if t >= 1.0:
            continue
        half = a * (1.0 - t ** exponent) ** (1.0 / exponent)
        draw.line((cx - half, y, cx + half, y), fill=255)
    return mask.filter(ImageFilter.GaussianBlur(1.1))


def squircle_outline(size: int, side: float, width: int, color: tuple[int, int, int, int]) -> Image.Image:
    layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)
    cx = cy = size / 2
    a = b = side / 2
    power = 2.0 / SUPERELLIPSE_N
    points = []
    for i in range(720):
        theta = 2 * math.pi * i / 720
        co, si = math.cos(theta), math.sin(theta)
        x = cx + a * math.copysign(abs(co) ** power, co)
        y = cy + b * math.copysign(abs(si) ** power, si)
        points.append((x, y))
    draw.line(points + [points[0]], fill=color, width=width, joint="curve")
    return layer


def draw_sync_symbol(
    draw: ImageDraw.ImageDraw,
    cx: float,
    cy: float,
    radius: float,
    width: int,
    color: tuple[int, int, int, int],
    arrow_spread: float = 21.0,
    arrow_extend: float = 15.0,
    center_dot: bool = True,
) -> None:
    """Two circular arrows forming the sync mark, with tangential arrowheads."""
    bbox = (cx - radius, cy - radius, cx + radius, cy + radius)
    draw.arc(bbox, start=198, end=342, fill=color, width=width)
    draw.arc(bbox, start=18, end=162, fill=color, width=width)

    def at(angle: float, r: float) -> tuple[float, float]:
        a = math.radians(angle)
        return cx + r * math.cos(a), cy + r * math.sin(a)

    for tip_angle in (342.0, 162.0):
        base_angle = tip_angle - arrow_spread * 0.55
        inner = at(base_angle, radius - width * 0.60)
        outer = at(base_angle, radius + width * 0.60)
        tip = at(tip_angle + arrow_extend * 0.85, radius)
        draw.polygon((inner, outer, tip), fill=color)

    if center_dot:
        r = width * 0.30
        draw.ellipse((cx - r, cy - r, cx + r, cy + r), fill=color)


def symbol_layer(
    size: int,
    color: tuple[int, int, int, int],
    radius_ratio: float = 0.205,
    width_ratio: float = 0.052,
    glow_color: str | None = None,
) -> Image.Image:
    layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)
    cx = cy = size / 2
    radius = size * radius_ratio
    width = max(2, round(size * width_ratio))

    if glow_color:
        glow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
        ImageDraw.Draw(glow).ellipse(
            (cx - radius, cy - radius, cx + radius, cy + radius),
            fill=(*hex_rgb(glow_color), 180),
        )
        glow = glow.filter(ImageFilter.GaussianBlur(size * 0.045))
        layer.alpha_composite(glow)

    draw_sync_symbol(draw, cx, cy, radius, width, color)
    return layer


def make_icon(scheme_name: str) -> Image.Image:
    scheme = SCHEMES[scheme_name]
    size = SUPER
    side = size * SQUIRCLE

    body = vertical_gradient(size, scheme["stops"]).convert("RGBA")
    mask = squircle_mask(size, side)
    body.putalpha(mask)

    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))

    # Soft contact shadow.
    shadow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    shadow.paste((8, 15, 40, 96), (0, 0, size, size), mask)
    shadow = ImageChops.offset(shadow, 0, round(size * 0.012))
    canvas.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(size * 0.014)))

    canvas.alpha_composite(body)

    # Glass highlight fading from the top edge, clipped to the squircle.
    highlight = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    hd = ImageDraw.Draw(highlight)
    span = int(size * 0.55)
    for y in range(span):
        alpha = round(scheme["highlight"] * (1.0 - y / span) ** 2.1)
        hd.line((0, y, size, y), fill=(255, 255, 255, alpha))
    highlight.putalpha(ImageChops.multiply(highlight.getchannel("A"), mask))
    canvas.alpha_composite(highlight)

    # Fine inner rim.
    rim = squircle_outline(
        size, side - size * 0.006, max(2, round(size * 0.004)),
        (*hex_rgb(scheme["stroke"]), 120),
    )
    rim.putalpha(ImageChops.multiply(rim.getchannel("A"), mask))
    canvas.alpha_composite(rim)

    # Sync mark with a subtle drop shadow for depth.
    sym = symbol_layer(size, (*hex_rgb(scheme["symbol"]), 255), glow_color=scheme["glow"])
    sym_shadow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    sym_shadow.paste((10, 20, 50, 92), (0, 0, size, size), sym.getchannel("A"))
    sym_shadow = ImageChops.offset(sym_shadow, 0, round(size * 0.006))
    canvas.alpha_composite(sym_shadow.filter(ImageFilter.GaussianBlur(size * 0.006)))
    canvas.alpha_composite(sym)

    return canvas.resize((FINAL, FINAL), Image.Resampling.LANCZOS)


def make_tray(size: int = 128) -> Image.Image:
    """Pure white alpha sync mark for macOS menu bar template icons."""
    scale = 4
    canvas_size = size * scale
    layer = symbol_layer(
        canvas_size,
        (255, 255, 255, 255),
        radius_ratio=0.30,
        width_ratio=0.075,
    )
    return layer.resize((size, size), Image.Resampling.LANCZOS)


def make_dmg_background() -> Image.Image:
    """Soft installation-window backdrop with a subtle drag hint."""
    w, h = 1120, 560
    bg = vertical_gradient(h, [(0.0, "#F9FAFF"), (1.0, "#E6EAF8")]).resize(
        (w, h), Image.Resampling.BILINEAR
    )
    draw = ImageDraw.Draw(bg, "RGBA")
    x0, x1, y = 350, 770, 320
    for x in range(x0, x1, 36):
        draw.line((x, y, min(x + 20, x1), y), fill=(79, 70, 229, 115), width=7)
    draw.polygon(
        ((x1 + 18, y), (x1 - 12, y - 20), (x1 - 12, y + 20)),
        fill=(79, 70, 229, 150),
    )
    return bg


def export_all(icon: Image.Image, icons_dir: Path) -> None:
    icons_dir.mkdir(parents=True, exist_ok=True)

    for side in (16, 32, 64, 128, 256, 512):
        icon.resize((side, side), Image.Resampling.LANCZOS).save(icons_dir / f"icon-{side}.png")

    icon.resize((32, 32), Image.Resampling.LANCZOS).save(icons_dir / "32x32.png")
    icon.resize((128, 128), Image.Resampling.LANCZOS).save(icons_dir / "128x128.png")
    icon.resize((256, 256), Image.Resampling.LANCZOS).save(icons_dir / "128x128@2x.png")
    icon.save(icons_dir / "icon.png")
    icon.resize((256, 256), Image.Resampling.LANCZOS).save(icons_dir / "icon-256.png")

    # Windows ICO: embed multiple resolutions in one file.
    icon.save(
        icons_dir / "icon.ico",
        sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )

    # macOS ICNS via the system iconutil.
    with tempfile.TemporaryDirectory(prefix="freesync-iconset-") as tmp:
        iconset = Path(tmp) / "FreeSync.iconset"
        iconset.mkdir()
        mapping = {
            "icon_16x16.png": 16,
            "icon_16x16@2x.png": 32,
            "icon_32x32.png": 32,
            "icon_32x32@2x.png": 64,
            "icon_128x128.png": 128,
            "icon_128x128@2x.png": 256,
            "icon_256x256.png": 256,
            "icon_256x256@2x.png": 512,
            "icon_512x512.png": 512,
            "icon_512x512@2x.png": 1024,
        }
        for name, side in mapping.items():
            icon.resize((side, side), Image.Resampling.LANCZOS).save(iconset / name)
        subprocess.run(
            ["iconutil", "-c", "icns", str(iconset), "-o", str(icons_dir / "icon.icns")],
            check=True,
        )

    make_tray().save(icons_dir / "tray.png")
    make_dmg_background().save(icons_dir / "dmg-background.png")
    print(f"已生成全套图标到 {icons_dir}")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--scheme", choices=list(SCHEMES), default="aurora")
    parser.add_argument("--preview", action="store_true")
    parser.add_argument("--all", action="store_true")
    parser.add_argument("--out", default=str(ROOT / "generated-images"))
    args = parser.parse_args()

    if args.preview:
        out = Path(args.out)
        out.mkdir(parents=True, exist_ok=True)
        for name in SCHEMES:
            target = out / f"icon-{name}.png"
            make_icon(name).save(target)
            print(f"预览：{target}")
        tray = out / "tray-template-preview.png"
        # Dark backdrop makes the white template glyph visible in preview only.
        bg = Image.new("RGBA", (512, 512), (58, 58, 60, 255))
        bg.alpha_composite(make_tray().resize((256, 256), Image.Resampling.LANCZOS), (128, 128))
        bg.convert("RGB").save(tray)
        print(f"菜单栏模板图标预览：{tray}")
        return

    icon = make_icon(args.scheme)
    if args.all:
        export_all(icon, ICONS_DIR)
    else:
        target = Path(args.out) / f"icon-{args.scheme}.png"
        target.parent.mkdir(parents=True, exist_ok=True)
        icon.save(target)
        print(f"已生成：{target}")


if __name__ == "__main__":
    main()
