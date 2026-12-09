# Builds the Zima app icon for every app-icon theme from the brand mark (design/logo/new/zima-icon*.svg):
# the slanted Z, the link line under it and the blue device dot, on a tile in the theme's colours.
# Usage: python3 scripts/icons/make.py <out folder>   (then node scripts/icons/render.cjs <out folder>)
import os, sys

out = sys.argv[1]
# theme: (tile top, tile bottom, mark, dot)
LIGHT_MARK, CREAM, WHITE = "#1d1b19", "#f3eee7", "#ffffff"
BLUE, SKY = "#0a84ff", "#3d9bff"
T = {
    "beige":    ("#f8f5f1", "#ece5dd", LIGHT_MARK, BLUE),
    "frost":    ("#f6f6f6", "#dcdcdc", LIGHT_MARK, BLUE),
    "obsidian": ("#3a3a3a", "#171717", CREAM, SKY),
    "black":    ("#000000", "#000000", CREAM, SKY),
    "cobalt":   ("#3f5bb8", "#27409d", WHITE, SKY),
    "purple":   ("#5f3a8f", "#4a2177", WHITE, SKY),
    "teal":     ("#3f8a88", "#317271", WHITE, SKY),
    "rose":     ("#e06b90", "#c5517a", WHITE, SKY),
    "orange":   ("#f08454", "#de6a39", WHITE, SKY),
    "cerulean": ("#3a9ac0", "#1c86af", WHITE, SKY),
}

def mark(fill, dot, ring):
    # The brand mark, drawn in its 512 px box. The dot keeps a ring in the mark colour so it reads on blue tiles.
    return f'''<g transform="translate(70 0) skewX(-16)">
      <path d="M150 122 H340 L160 290 H352" fill="none" stroke="{fill}" stroke-width="46" stroke-linejoin="miter" stroke-miterlimit="10" stroke-linecap="square"/>
      <path d="M151 267 L58 313 L200 313 Z" fill="{fill}"/>
    </g>
    <path d="M60 408 Q258 362 452 318 Q258 376 60 412 Z" fill="{fill}"/>
    <circle cx="256" cy="398" r="36" fill="{ring}"/>
    <circle cx="256" cy="398" r="30" fill="{dot}"/>'''

def svg(t, tile=True):
    a, b, fill, dot = T[t]
    ring = fill if tile else "none"
    tile_el = f'''<rect width="1024" height="1024" rx="224" fill="url(#tile)"/>
  <rect x="1.5" y="1.5" width="1021" height="1021" rx="222.5" fill="none" stroke="#000" stroke-opacity="0.07" stroke-width="3"/>''' if tile else ""
    # Tile: the mark fills about 72 % of it, like the brand icon. Capsule (no tile): the mark alone, larger.
    scale, shift = (2.0, 0) if tile else (2.0, 0)
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <title>Zima</title>
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="0.15" y2="1"><stop offset="0" stop-color="{a}"/><stop offset="1" stop-color="{b}"/></linearGradient>
  </defs>
  {tile_el}
  <g transform="translate({shift} {shift}) scale({scale})">
    {mark(fill, dot, ring)}
  </g>
</svg>'''

os.makedirs(out, exist_ok=True)
for t in T:
    open(f"{out}/{t}.svg", "w").write(svg(t))
    open(f"{out}/{t}-mark.svg", "w").write(svg(t, False))
