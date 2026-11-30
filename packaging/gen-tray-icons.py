#!/usr/bin/env python3
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "icon" / "glassveil-gaming.png"
SIZES = (24, 48, 96)

image = Image.open(SOURCE).convert("RGBA")

core = image.getchannel("A").point(lambda v: 255 if v > 60 else 0)
left, top, right, bottom = core.getbbox()
side = max(right - left, bottom - top)
pad = round(side * 0.06)
side += pad * 2
cx, cy = (left + right) // 2, (top + bottom) // 2
box = (cx - side // 2, cy - side // 2, cx - side // 2 + side, cy - side // 2 + side)
square = Image.new("RGBA", (side, side), (0, 0, 0, 0))
square.paste(image.crop(box), (0, 0))

for size in SIZES:
    pixels = square.resize((size, size), Image.LANCZOS)
    rgba = pixels.tobytes()
    data = bytearray(len(rgba))
    data[0::4] = rgba[3::4]  # A
    data[1::4] = rgba[0::4]  # R
    data[2::4] = rgba[1::4]  # G
    data[3::4] = rgba[2::4]  # B
    out = ROOT / "assets" / f"tray-{size}.argb"
    out.write_bytes(bytes(data))
    print(f"wrote {out.relative_to(ROOT)} ({len(data)} bytes)")
