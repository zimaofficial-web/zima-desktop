# Zima icons

`make.py` writes the Zima mark (a glass "Z") as SVG for each app-icon theme, with and without its tile.
`render.cjs` turns them into 1024 px PNGs with Playwright.

```bash
python3 scripts/icons/make.py /tmp/zima-icons
node scripts/icons/render.cjs /tmp/zima-icons
```

Then copy the PNGs into `design/logo/themes/`, `src-tauri/icons/themes/<theme>/` (32, 128, 256, 512 px and `icon.ico`)
and `public/app-icons/` (`<theme>.png` and the tile-less `<theme>-capsule.png`), and run
`npx tauri icon design/logo/zima-icon-1024.png` for the installer icons.
