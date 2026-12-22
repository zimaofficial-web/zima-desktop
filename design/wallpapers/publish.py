#!/usr/bin/env python3
"""Prepares a rendered collection for the app: python3 publish.py OUT (the folder render.py wrote)

- design/wallpapers/desktop/ID.jpg: the full pictures. Copy them to wallpapers/ in the public zima-downloads repository:
  the app downloads them from there when one is chosen (src-tauri/src/gallery.rs)
- public/wallpapers/ID.webp: the small previews that ship with the app
- src/lib/wallpaperGallery.json: names and checksums, read by both the interface and the backend

Released versions of Zima ask for these exact files. To change a picture, publish it under a new id and keep the old one.
"""

import hashlib
import json
import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
full, small = ROOT / "design/wallpapers/desktop", ROOT / "public/wallpapers"
full.mkdir(parents=True, exist_ok=True)
small.mkdir(parents=True, exist_ok=True)
out = []
for f in sorted((Path(sys.argv[1]) / "desktop").glob("zima-*-desktop.jpg")):
    id = f.stem.removeprefix("zima-").removesuffix("-desktop")
    _, series, name = id.split("-", 2)
    picture = Image.open(f)
    picture.save(full / f"{id}.jpg", quality=86, optimize=True, progressive=True)
    picture.resize((354, 199), Image.LANCZOS).save(small / f"{id}.webp", quality=82, method=6)
    data = (full / f"{id}.jpg").read_bytes()
    out.append({"id": id, "series": series.capitalize(), "name": name.replace("-", " ").capitalize(), "sha256": hashlib.sha256(data).hexdigest()})
(ROOT / "src/lib/wallpaperGallery.json").write_text("[\n" + ",\n".join("  " + json.dumps(o) for o in out) + "\n]\n")
print(len(out), "pictures")
