# Builds the Zima mark (a glass "Z") for every app-icon theme.
import json, sys, os
out = sys.argv[1]
# theme: (tile top, tile bottom, mark light, mark dark, rim)
T = {
 "beige":    ("#f8f5f1","#ece5dd","#5b4a3f","#2f2620","#d9b9a6"),
 "obsidian": ("#3a3a3a","#171717","#ffffff","#cfcfd6","#8a8a92"),
 "cobalt":   ("#3f5bb8","#27409d","#ffffff","#d7e0ff","#9fb2ff"),
 "purple":   ("#5f3a8f","#4a2177","#ffffff","#e8dcff","#c4a8ff"),
 "teal":     ("#3f8a88","#317271","#ffffff","#d9f5f2","#a6e3dd"),
 "frost":    ("#f6f6f6","#dcdcdc","#4a4f5c","#22252d","#b7bcc8"),
 "rose":     ("#e06b90","#c5517a","#ffffff","#ffe0ea","#ffb3c9"),
 "orange":   ("#f08454","#de6a39","#ffffff","#ffe6d6","#ffc2a1"),
 "cerulean": ("#3a9ac0","#1c86af","#ffffff","#d6f1ff","#9fdcff"),
 "black":    ("#000000","#000000","#ffffff","#bfbfc6","#6d6d75"),
}
Z = "M330 330 H694 L330 694 H694"
def svg(t, tile=True):
    a,b,m1,m2,rim = T[t]
    tile_el = f'''<rect x="16" y="16" width="992" height="992" rx="218" fill="url(#tile)"/>
  <rect x="17.5" y="17.5" width="989" height="989" rx="216.5" fill="none" stroke="#000" stroke-opacity="0.07" stroke-width="3"/>''' if tile else ""
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <title>Zima</title>
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="0.15" y2="1"><stop offset="0" stop-color="{a}"/><stop offset="1" stop-color="{b}"/></linearGradient>
    <linearGradient id="mark" x1="0" y1="0" x2="0.3" y2="1"><stop offset="0" stop-color="{m1}"/><stop offset="1" stop-color="{m2}"/></linearGradient>
    <linearGradient id="shine" x1="0" y1="0" x2="1" y2="0"><stop offset="0.1" stop-color="#ffb980" stop-opacity="0"/><stop offset="0.5" stop-color="#ffe2a8" stop-opacity="0.9"/><stop offset="0.9" stop-color="#a9dcff" stop-opacity="0"/></linearGradient>
    <filter id="soft" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="24"/></filter>
  </defs>
  {tile_el}
  <path d="{Z}" transform="translate(0 26)" fill="none" stroke="#000" stroke-opacity="0.22" stroke-width="118" stroke-linejoin="round" stroke-linecap="round" filter="url(#soft)"/>
  <path d="{Z}" fill="none" stroke="{rim}" stroke-width="122" stroke-linejoin="round" stroke-linecap="round"/>
  <path d="{Z}" fill="none" stroke="url(#mark)" stroke-width="104" stroke-linejoin="round" stroke-linecap="round"/>
  <path d="M352 318 H672" stroke="#ffffff" stroke-opacity="0.55" stroke-width="14" stroke-linecap="round"/>
  <path d="M380 716 H644" stroke="url(#shine)" stroke-width="12" stroke-linecap="round"/>
</svg>'''
os.makedirs(out, exist_ok=True)
for t in T:
    open(f"{out}/{t}.svg","w").write(svg(t))
    open(f"{out}/{t}-mark.svg","w").write(svg(t, False))
