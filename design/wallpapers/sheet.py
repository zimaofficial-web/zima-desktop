#!/usr/bin/env python3
"""Contact sheet of a rendered collection: python3 sheet.py OUT/desktop sheet.jpg [columns]"""

import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

files = sorted(Path(sys.argv[1]).glob("*.jpg"))
cols = int(sys.argv[3]) if len(sys.argv) > 3 else 5
first = Image.open(files[0])
tw = 480 if first.width > first.height else 270
th = round(tw * first.height / first.width)
gap, label = 12, 26
rows = -(-len(files) // cols)
sheet = Image.new("RGB", (cols * (tw + gap) + gap, rows * (th + label + gap) + gap), (12, 12, 14))
draw = ImageDraw.Draw(sheet)
font = ImageFont.load_default(15)
for i, f in enumerate(files):
    x = gap + (i % cols) * (tw + gap)
    y = gap + (i // cols) * (th + label + gap)
    sheet.paste(Image.open(f).resize((tw, th), Image.LANCZOS), (x, y))
    title = f.stem.removeprefix("zima-").rsplit("-", 1)[0]
    draw.text((x + 2, y + th + 5), title, fill=(205, 205, 210), font=font)
sheet.save(sys.argv[2], quality=90)
