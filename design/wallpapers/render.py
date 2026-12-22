#!/usr/bin/env python3
"""Zima wallpaper collection: 30 original pictures in five series, each composed for desktop and phone.

Everything is computed here (no photographs, no third-party art), so the set is free to ship commercially.

    python3 render.py --out OUT                 # all 30, desktop and mobile
    python3 render.py --out OUT --only 07,12    # some of them
    python3 render.py --out OUT --scale 0.25    # quick proofs
    python3 render.py --out OUT --no-mark       # without the Zima mark
"""

import argparse
import math
import zlib
from multiprocessing import Pool
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SIZES = {"desktop": (3840, 2160), "mobile": (1440, 3200)}


def rgb(h):
    return np.array([int(h[i : i + 2], 16) for i in (1, 3, 5)], np.float32) / 255


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


class Canvas:
    def __init__(self, w, h, seed):
        self.w, self.h = w, h
        self.tall = h > w
        self.rng = np.random.default_rng(seed)
        self.x = np.linspace(0, 1, w, dtype=np.float32)[None, :]
        self.y = np.linspace(0, 1, h, dtype=np.float32)[:, None]
        self.s = min(w, h)
        self.px = 1 / h  # one pixel, in y units
        self.img = np.zeros((h, w, 3), np.float32)

    # ---- compositing -------------------------------------------------------------------------------------------
    def over(self, color, a):
        """Paint `color` (a colour or an image) with coverage `a`."""
        a = np.broadcast_to(a, (self.h, self.w))[..., None]
        self.img += (color - self.img) * a

    def light(self, color, a):
        """Screen-blend light, so glows never clip harshly."""
        a = np.broadcast_to(a, (self.h, self.w))[..., None]
        self.img = 1 - (1 - self.img) * (1 - np.clip(color * a, 0, 1))

    def ramp(self, t, stops):
        pos = [p for p, _ in stops]
        cols = np.array([rgb(c) for _, c in stops])
        return np.stack([np.interp(t, pos, cols[:, i]).astype(np.float32) for i in range(3)], -1)

    def sky(self, stops):
        self.img = np.broadcast_to(self.ramp(self.y, stops), (self.h, self.w, 3)).copy()

    def glow(self, cx, cy, r, color, a=1.0, sx=1.0, sy=1.0):
        dx = (self.x - cx) * self.w / self.s / sx
        dy = (self.y - cy) * self.h / self.s / sy
        self.light(rgb(color), a * np.exp(-(dx * dx + dy * dy) / (r * r)))

    # ---- noise -------------------------------------------------------------------------------------------------
    def noise(self, cells, octaves=4, sx=1.0, sy=1.0):
        """Fractal noise 0..1 over the canvas; `cells` across the short side."""
        out = np.zeros((self.h, self.w), np.float32)
        total, amp = 0.0, 1.0
        for o in range(octaves):
            gw = max(2, int(cells * 2**o * self.w / self.s / sx) + 3)
            gh = max(2, int(cells * 2**o * self.h / self.s / sy) + 3)
            grid = Image.fromarray(self.rng.random((gh, gw)).astype(np.float32), "F")
            out += amp * np.asarray(grid.resize((self.w, self.h), Image.BICUBIC), np.float32)
            total += amp
            amp *= 0.5
        return out / total

    def noise1(self, freq, octaves=6, ridged=False, gain=0.5):
        u = np.linspace(0, 1, self.w)
        out, total, amp = np.zeros(self.w), 0.0, 1.0
        for o in range(octaves):
            n = max(2, int(freq * 2**o) + 2)
            g = self.rng.random(n)
            p = u * (n - 1)
            i = np.minimum(p.astype(int), n - 2)
            f = p - i
            if not ridged:
                f = f * f * (3 - 2 * f)
            v = g[i] * (1 - f) + g[i + 1] * f
            if ridged:
                v = 1 - np.abs(2 * v - 1)
            out += amp * v
            total += amp
            amp *= gain
        return (out / total).astype(np.float32)[None, :]

    def mask(self, pts, blur=0.0):
        """Anti-aliased polygon; points are in 0..1 of width and height."""
        k = 4
        m = Image.new("L", (self.w * k, self.h * k), 0)
        ImageDraw.Draw(m).polygon([(x * self.w * k, y * self.h * k) for x, y in pts], fill=255)
        m = m.resize((self.w, self.h), Image.LANCZOS)
        if blur:
            m = m.filter(ImageFilter.GaussianBlur(blur * self.s))
        return np.asarray(m, np.float32) / 255

    def stars(self, n, a=0.8, below=1.0):
        n = int(n * self.w * self.h / (3840 * 2160))
        layer = np.zeros((self.h, self.w), np.float32)
        ys = (self.rng.random(n) * (self.h * below - 2)).astype(int)
        xs = (self.rng.random(n) * (self.w - 2)).astype(int)
        v = self.rng.random(n) ** 4
        layer[ys, xs] = v
        big = v > 0.55
        for dy, dx in ((0, 1), (1, 0), (1, 1)):
            layer[ys[big] + dy, xs[big] + dx] = v[big] * 0.7
        self.light(rgb("#DCE8FF"), layer * a)


# ---- Shared 3D helpers ----------------------------------------------------------------------------------------
def gradient_noise(lat, X, Z):
    """Smooth noise -1..1 and its two slopes, at any points (arrays of any shape)."""
    n = len(lat)
    xi, zi = np.floor(X).astype(np.int32), np.floor(Z).astype(np.int32)
    fx, fz = (X - xi).astype(np.float32), (Z - zi).astype(np.float32)
    ux, uz = fx * fx * fx * (fx * (fx * 6 - 15) + 10), fz * fz * fz * (fz * (fz * 6 - 15) + 10)
    dux, duz = 30 * fx * fx * (fx * (fx - 2) + 1), 30 * fz * fz * (fz * (fz - 2) + 1)
    a, b = lat[zi % n, xi % n], lat[zi % n, (xi + 1) % n]
    d, e = lat[(zi + 1) % n, xi % n], lat[(zi + 1) % n, (xi + 1) % n]
    k = a - b - d + e
    return a + (b - a) * ux + (d - a) * uz + k * ux * uz, dux * ((b - a) + k * uz), duz * ((d - a) + k * ux)


def fbm(rng, X, Z, octaves, eroded=False, gain=0.5):
    """Fractal noise; `eroded` damps detail on steep ground, which leaves ridges and gullies like real mountains."""
    lats = [rng.random((256, 256), np.float32) * 2 - 1 for _ in range(octaves)]
    X, Z = np.broadcast_arrays(np.asarray(X, np.float32), np.asarray(Z, np.float32))
    out = np.empty(X.shape, np.float32)
    step = max(1, 60000 // max(1, X[0].size)) if X.ndim > 1 else len(X)
    for i in range(0, len(X), step):  # small blocks stay in the processor's cache
        out[i : i + step] = fbm_block(lats, X[i : i + step], Z[i : i + step], eroded, gain)
    return out


def fbm_block(lats, X, Z, eroded, gain):
    out = np.zeros(X.shape, np.float32)
    sx, sz, amp = 0.0, 0.0, 1.0
    for lat in lats:
        v, dx, dz = gradient_noise(lat, X, Z)
        if eroded:
            sx, sz = sx + dx, sz + dz
            out += amp * v / (1 + 0.55 * (sx * sx + sz * sz))
        else:
            out += amp * v
        amp *= gain
        X, Z = 1.6 * X - 1.2 * Z + 7.3, 1.2 * X + 1.6 * Z + 3.1
    return out


def blur(m, sigma):
    """Gaussian blur of a float image (Pillow only blurs 8-bit ones)."""
    n = max(1, int(sigma * 3))
    k = np.exp(-0.5 * (np.arange(-n, n + 1) / sigma) ** 2)
    k = (k / k.sum()).astype(np.float32)
    for axis in (0, 1):
        pad = np.pad(m, [(n, n) if a == axis else (0, 0) for a in (0, 1)], mode="edge")
        size = m.shape[axis]
        m = sum(w * (pad[i : i + size] if axis == 0 else pad[:, i : i + size]) for i, w in enumerate(k))
    return m


def bilinear(m, i, j):
    i, j = np.clip(i, 0, m.shape[0] - 1.001), np.clip(j, 0, m.shape[1] - 1.001)
    a, b = i.astype(np.int32), j.astype(np.int32)
    f, g = (i - a).astype(np.float32), (j - b).astype(np.float32)
    return (m[a, b] * (1 - g) + m[a, b + 1] * g) * (1 - f) + (m[a + 1, b] * (1 - g) + m[a + 1, b + 1] * g) * f


def terrain(c, height, xr, zr, cam, focal, hz, sun, shade, end=1.0, res=(2048, 3072), cx=0.5):
    """Draw a height field in perspective. `height(X, Z)` is the ground, `sun` the direction to the light, `shade(...)`
    turns height, normal, sunlight and distance into colour and haze. Rendered at twice the size for clean ridges."""
    nz, nx = res
    gz = np.linspace(zr[0], zr[1], nz, dtype=np.float32)
    gx = np.linspace(-xr, xr, nx, dtype=np.float32)
    H = height(*np.meshgrid(gx, gz)).astype(np.float32)
    dz, dx = np.gradient(H, gz[1] - gz[0], gx[1] - gx[0])
    # Sunlight: walk from every point toward the sun; ground above that ray casts a shadow (soft with distance).
    lx, ly, lz = np.array(sun) / np.linalg.norm(sun)
    flat = math.hypot(lx, lz)
    lit = np.ones_like(H)
    ii, jj = np.mgrid[0:nz, 0:nx].astype(np.float32)
    reach = 1.6
    for s in np.linspace(0.02, 1, 42) ** 1.6 * reach:
        i = ii + lz / flat * s / (gz[1] - gz[0])
        j = jj + lx / flat * s / (gx[1] - gx[0])
        over = bilinear(H, i, j) - (H + s * ly / flat)
        lit = np.minimum(lit, np.clip(1 - over / (0.012 + 0.05 * s), 0, 1))
    k = 2
    W, bottom = c.w * k, int(end * c.h) * k
    steps = 1100
    z = zr[0] * (zr[1] / zr[0]) ** np.linspace(0, 1, steps, dtype=np.float32)
    ray = (((np.arange(W, dtype=np.float32) + 0.5) / k - cx * c.w) / (focal * c.s)).astype(np.float32)
    zi = (z - zr[0]) / (gz[1] - gz[0])
    xj = (ray[None, :] * z[:, None] + xr) / (gx[1] - gx[0])
    hh = bilinear(H, np.broadcast_to(zi[:, None], xj.shape), xj)
    sy = (hz * c.h + (cam - hh) * focal * c.s / z[:, None]) * k
    run = np.minimum.accumulate(sy, 0)
    ys = np.arange(bottom, dtype=np.float32) + 0.5
    depth = np.empty((bottom, W), np.float32)
    for x in range(W):
        depth[:, x] = np.searchsorted(-run[:, x], -ys)
    cols = np.arange(W)[None, :]
    band = 128
    for top in range(0, bottom, band):  # shaded in bands, to keep memory low at 4K
        D, yb = depth[top : top + band], ys[top : top + band, None]
        hit = D < steps
        if not hit.any():
            continue
        i1 = np.minimum(D, steps - 1).astype(np.int32)
        i0 = np.maximum(i1 - 1, 0)
        # between steps the ray meets the ground where its height crosses the last seen top
        a, b = run[i0, cols], sy[i1, cols]
        f = np.clip((a - yb) / np.maximum(a - b, 1e-3), 0, 1)
        Z = (z[i0] + (z[i1] - z[i0]) * f).astype(np.float32)
        X = (ray[None, :] * Z).astype(np.float32)
        i, j = (Z - zr[0]) / (gz[1] - gz[0]), (X + xr) / (gx[1] - gx[0])
        color, alpha = shade(X, Z, bilinear(H, i, j), bilinear(dx, i, j), bilinear(dz, i, j), bilinear(lit, i, j), (lx, ly, lz))
        rgba = np.dstack([color * (alpha * hit)[..., None], alpha * hit]).astype(np.float32)
        rgba = rgba.reshape(len(rgba) // k, k, c.w, k, 4).mean((1, 3))
        part = c.img[top // k : top // k + len(rgba)]
        part[:] = part * (1 - rgba[..., 3:]) + rgba[..., :3]


# ---- Series 1: Silk -- folded sheets of light -----------------------------------------------------------------
def sheet(c, y0, amp, width, freq, phase, twist, cols, edge, tilt=0.0, gain=1.0, lines=0, solid=0.75):
    """A translucent cloth: thousands of threads are laid side by side and add up, so folds glow where they overlap."""
    f = freq * (0.62 if c.tall else 1.0)
    if c.tall:
        amp, width, tilt = amp * 0.8, width * 0.62, tilt * 0.75
    n = lines or int(c.h * 1.6)
    u = c.x[0]
    acc = np.zeros(c.h * c.w, np.float32)
    hue = np.zeros(c.h * c.w, np.float32)
    base = np.arange(c.w)
    block = 128
    vs = (np.arange(n, dtype=np.float32) + 0.5) / n
    for s in range(0, n, block):
        v = vs[s : s + block, None]
        a = u[None, :] * f * 6.283 + phase
        y = y0 + tilt * (u - 0.5) + amp * (np.sin(a + v * twist) * 0.72 + 0.28 * np.sin(a * 1.83 + 1.3 - v * twist * 0.7))
        y = y + width * (v - 0.5) * (0.35 + 0.65 * np.cos(a * 0.57 + v * 1.4)) + width * 0.16 * np.sin(v * 6.283 + a * 0.8)
        p = y * c.h
        i = np.floor(p).astype(np.int64)
        fr = p - i
        # lines need a second of thickness; cloth is dense enough without
        w = (0.55 + 0.45 * np.sin(v * 9 + a * 0.45)).astype(np.float32)
        for o, k in ((0, 1 - fr), (1, fr)):
            q = i + o
            ok = (q >= 0) & (q < c.h)
            idx = (q * c.w + base)[ok]
            ww = (k * w)[ok]
            acc += np.bincount(idx, ww, c.h * c.w).astype(np.float32)
            hue += np.bincount(idx, ww * np.broadcast_to(v, k.shape)[ok], c.h * c.w).astype(np.float32)
    acc, hue = acc.reshape(c.h, c.w), hue.reshape(c.h, c.w)
    v = hue / np.maximum(acc, 1e-4)
    color = c.ramp(v, [(i / (len(cols) - 1), h) for i, h in enumerate(cols)])
    if lines:
        scale = c.s / 2160
        soft = blur(acc, max(0.4, 1.6 * scale)) * max(1, 4 * scale)
        glow = blur(acc, 14 * scale) * max(1, 4 * scale)
        c.light(rgb(edge), np.clip(soft * 1.1 * gain, 0, 1))
        c.light(rgb(cols[len(cols) // 2]), np.clip(glow * 1.5 * gain, 0, 1))
        return
    dens = acc / (n / c.h) * width  # 1 = the sheet lying flat
    c.over(color * np.clip(0.28 + 0.62 * dens, 0, 1.15)[..., None], (1 - np.exp(-dens * 2.6)) * solid)
    c.light(color, (1 - np.exp(-np.clip(dens - 0.55, 0, None) * 0.55)) * 0.75 * gain)
    c.light(rgb(edge), (1 - np.exp(-np.clip(dens - 1.5, 0, None) * 0.3)) * 0.9 * gain)


def silk(c, bg, sheets, halo):
    c.sky([(0, bg[0]), (0.55, bg[1]), (1, bg[0])])
    for gx, gy, col, a in halo:
        c.glow(gx, gy, 0.6, col, a, sx=1.4)
    for s in sheets:
        s = dict(s)
        s["y0"] += 0.06 if c.tall else 0.0  # phones keep the top calm for the clock
        sheet(c, **s)


def aurora(c, sky, curtains, hill, mirror):
    hz = 0.8
    c.sky(sky)
    c.stars(3400, 0.8, hz)
    u = c.x[0] * (0.55 if c.tall else 1.0)
    for y0, amp, f, ph, reach, low, high, a in curtains:
        n1, n2 = c.noise1(5, 4)[0], c.noise1(70, 5)[0]
        foot = y0 + amp * (np.sin(u * f * 6.283 + ph) + 0.4 * np.sin(u * f * 15 + ph * 2)) + (n1 - 0.5) * 0.05
        d = (foot[None, :] - c.y) / (reach * (0.6 + 0.8 * n1[None, :]))
        rays = (0.35 + 0.65 * smooth(0.25, 0.8, n2))[None, :] * (0.4 + 0.9 * n1[None, :])
        body = np.where(d > 0, np.exp(-d * 2.6), np.exp(d * 26)) * rays
        c.light(c.ramp(np.clip(d, 0, 1), [(0, low), (0.35, low), (1, high)]), np.clip(body * a, 0, 1))
    snowy_range(c, hz, 0.55, sun=(-0.4, 0.5, -0.5), rock=hill[0], snow=hill[1], shadow=hill[2], air=hill[3], sunlit=0.45, line=0.55)
    water(c, hz, mirror[0], amount=0.8, sheen=mirror[1])


# ---- Series 2: Horizon -- quiet landscapes --------------------------------------------------------------------
def water(c, hz, tint, amount=0.62, sheen=None, glitter=None, above=None):
    """Mirror everything above the horizon, with ripples that grow toward the viewer."""
    h0 = int(hz * c.h)
    n = c.h - h0
    depth = np.linspace(0, 1, n, dtype=np.float32)[:, None]
    # ripples in perspective: rows bunch up toward the horizon
    far = 1 / (depth + 0.035)
    X = (c.x - 0.5) * c.w / c.s * far * 3.2
    r1 = fbm(c.rng, X, np.broadcast_to(far * 9, X.shape), 4)
    r2 = fbm(c.rng, X * 2.3 + 40, np.broadcast_to(far * 21, X.shape), 3)
    ripple = r1 * 0.6 + r2 * 0.4
    fade = smooth(0, 0.05, depth)
    ys = np.clip(h0 - 1 - np.arange(n)[:, None] * 0.96 + ripple * (0.15 + depth) * fade * c.h * 0.03, 0, h0 - 1).astype(int)
    xs = np.clip(np.arange(c.w)[None, :] + ripple * depth * c.s * 0.012, 0, c.w - 1).astype(int)
    ref = (c.img if above is None else above)[ys, np.broadcast_to(xs, ys.shape)]
    deep = np.clip(depth * 1.05, 0, 1)[..., None]
    ref = ref * amount * (1 - 0.5 * deep) + rgb(tint) * (0.1 + 0.6 * deep)
    if sheen:
        ref = ref + rgb(sheen) * (np.clip(ripple, 0, 1) * (1 - depth) * 0.16)[..., None]
    c.img[h0:] = np.clip(ref, 0, 1)
    if glitter:
        gx, col = glitter
        spread = 0.018 + 0.1 * depth
        dist = np.abs(c.x - gx) * c.w / c.s / spread
        spark = smooth(-0.15 + 0.35 * np.clip(dist - 0.4, 0, 1), 0.45, ripple)
        full = np.zeros((c.h, c.w), np.float32)
        full[h0:] = np.exp(-dist * dist) * spark * (1 - 0.5 * depth)
        c.light(rgb(col), full)


def snowy_range(c, hz, size, sun, rock, snow, shadow, air, sunlit=1.0, peak=(0.35, 5.2), clouds=None, haze=0.5, line=0.42, seed=None):
    """A mountain range from an eroded height field, lit by a low sun."""
    seed = seed or c.rng.integers(1 << 30)
    if c.tall:
        peak = (0.05, peak[1])

    def height(X, Z):
        rng = np.random.default_rng(seed)
        wx = X + 0.25 * fbm(rng, X * 0.9, Z * 0.9, 3)
        n = fbm(rng, wx * 1.15 + 11, Z * 1.15, 10, eroded=True)
        main = np.exp(-np.sqrt(((X - peak[0]) / 1.0) ** 2 + ((Z - peak[1]) / 1.0) ** 2 + 0.05) * 1.05)
        side = 0.8 * np.exp(-np.sqrt(((X + 2.3) / 1.1) ** 2 + ((Z - 6.4) / 1.1) ** 2 + 0.01)) + 0.85 * np.exp(-np.sqrt(((X - 3.0) / 1.2) ** 2 + ((Z - 6.8) / 1.0) ** 2 + 0.01))
        h = 1.2 * main + 0.95 * side + 0.46 * n * (0.35 + 0.8 * main + 0.8 * side)
        return (h * smooth(3.0, 4.4, Z) - 0.12) * size * 1.35

    def shade(X, Z, H, gx, gz, lit, L):
        rng = np.random.default_rng(seed + 1)
        n1 = fbm(rng, X * 14, Z * 14, 4)
        gx, gz = gx + n1 * 0.22, gz + fbm(rng, X * 15 + 9, Z * 15, 4) * 0.22
        inv = 1 / np.sqrt(1 + gx * gx + gz * gz)
        lam = np.clip((-gx * L[0] + L[1] - gz * L[2]) * inv, 0, 1) * lit
        rel = H / size
        cap = smooth(0.34, 0.62, inv + 0.12 * n1) * smooth(line - 0.22, line + 0.16, rel + 0.12 * n1)
        amb = 0.34 + 0.2 * inv
        ground = rgb(rock)[None, None] * (amb + lam * 1.5 * sunlit)[..., None]
        ice = rgb(shadow) * amb[..., None] * 1.5 + (rgb(snow) - rgb(shadow) * 0.45) * np.clip(lam * 1.55 * sunlit, 0, 1)[..., None]
        col = ground + (ice - ground) * cap[..., None]
        fog = 1 - np.exp(-(np.clip(Z - 3.9, 0, None) * 0.17 + np.exp(-np.clip(rel, 0, None) * 6.5) * 0.75) * haze * 1.5)
        return np.clip(col + (rgb(air) - col) * np.clip(fog, 0, 1)[..., None], 0, 1), smooth(-0.004, 0.004, H)

    terrain(c, height, 6.5, (3.0, 9.5), 0.03, 1.45, hz, sun, shade, end=hz)
    if clouds:
        k = 0.5 if c.tall else 1.0
        for y0, th, a in ((0.11, 0.025, 0.6), (0.055, 0.035, 1.1), (0.01, 0.035, 1.5)):
            mist(c, hz - y0 * k, th * k, clouds, a)


def mist(c, y0, thick, color, a):
    if c.tall:
        a = a * 0.9
    band = np.exp(-(((c.y - y0) / thick) ** 2))
    c.over(rgb(color), np.clip(band * (c.noise(3, 5, sx=2.2, sy=0.6) * 2.2 - 0.55) * a, 0, 1))


def ridge(c, base, height, freq, sharp=True):
    n = c.noise1(freq * (0.55 if c.tall else 1.0), 7, ridged=sharp, gain=0.45)
    n = (n - n.min()) / (np.ptp(n) + 1e-6)
    return base - height * (0.15 + 0.85 * n)


def hills(c, line, top, bottom, end=1.0):
    d = c.y - line
    c.over(c.ramp(np.clip(d / 0.09, 0, 1), [(0, top), (1, bottom)]), smooth(-c.px, c.px, d) * (c.y <= end))


def alpine(c, sky, sunpos, sun, rock, snow, shadow, air, mirror, clouds=None, size=1.0, peak=(0.35, 5.2), seed=None):
    hz = 0.7
    c.sky(sky)
    if sky[0][1] < "#1":
        c.stars(1600, 0.7, 0.4)
    sx, sy, col = sunpos
    c.glow(sx, sy, 0.45, col, 0.7, sx=2.2, sy=0.7)
    snowy_range(c, hz, size * (0.8 if c.tall else 0.78), sun, rock, snow, shadow, air, clouds=clouds, peak=peak, seed=seed)
    water(c, hz, mirror[0], amount=0.78, sheen=mirror[1])


def dunes(c, sky, sunpos, sun, sand, shadow, air):
    hz = 0.5 if not c.tall else 0.52
    c.sky(sky)
    sx, sy, col = sunpos
    c.glow(sx, sy, 0.45, col, 0.8, sx=1.9, sy=0.7)
    seed = c.rng.integers(1 << 30)

    def height(X, Z):
        rng = np.random.default_rng(seed)
        out = 0
        for freq, amp, slant, wob in ((0.42, 0.42, 0.55, 0.75), (1.0, 0.09, 0.3, 0.6)):
            p = (Z + X * slant) * freq + wob * fbm(rng, X * 0.45 + 5, Z * 0.35, 3, gain=0.35)
            t = p - np.floor(p)
            up = np.clip(t / 0.7, 0, 1)
            down = np.clip((1 - t) / 0.3, 0, 1)
            prof = np.where(t < 0.7, up * up * (3 - 2 * up) * 0.5 + up * 0.5, down * down * (3 - 2 * down) * 0.35 + down * 0.65)
            out = out + amp * prof * (0.55 + 0.6 * fbm(rng, X * 0.4, Z * 0.4 + 9, 2))
        return out

    def shade(X, Z, H, gx, gz, lit, L):
        rng = np.random.default_rng(seed + 1)
        near = np.exp(-Z * 0.42)
        wig = fbm(rng, X * 1.7, Z * 1.7, 3) * 5
        rip = np.cos((X * 0.75 - Z * 0.35) * 120 + wig * 3) * 0.13 * near
        gx = gx + rip + fbm(rng, X * 5, Z * 5, 3) * 0.03
        inv = 1 / np.sqrt(1 + gx * gx + gz * gz)
        lam = np.clip((-gx * L[0] + L[1] - gz * L[2]) * inv, 0, 1) * lit
        k = np.clip(lam * 1.55, 0, 1)[..., None]
        colr = rgb(shadow) * (0.75 + 0.35 * inv)[..., None] * (1 - k) + rgb(sand) * k * 1.08
        fog = 1 - np.exp(-np.clip(Z - 2, 0, None) * 0.085)
        return np.clip(colr + (rgb(air) - colr) * fog[..., None], 0, 1), np.ones_like(H)

    terrain(c, height, 14, (1.1, 17), 0.98, 1.15 if not c.tall else 1.5, hz - 0.03, sun, shade, res=(3072, 4096))


def forest(c, sky, tree_far, tree_near, fog, sun):
    c.sky(sky)
    c.glow(0.62, 0.3, 0.45, sun, 0.55, sx=1.7)
    k = 2
    rows = 6
    for i in range(rows):
        t = i / (rows - 1)
        base = 0.46 + 0.66 * t**1.25
        col = rgb(tree_far) * (1 - t) + rgb(tree_near) * t
        m = Image.new("L", (c.w * k, c.h * k), 0)
        dr = ImageDraw.Draw(m)
        # the valley opens in the middle: nearer rows climb at the sides
        line = ridge(c, base, 0.09, 2.2, sharp=False)[0] - 0.2 * t * np.abs(c.x[0] - 0.55) ** 1.4 * 2
        dr.polygon([(0, c.h * k)] + [(x * k, line[x] * c.h * k) for x in range(0, c.w, 8)] + [(c.w * k, line[-1] * c.h * k), (c.w * k, c.h * k)], fill=255)
        size = (0.045 + 0.21 * t**1.5) * c.s * k
        x = -size * 0.1
        while x < c.w * k + size * 0.1:
            th = size * c.rng.uniform(0.55, 1.4)
            foot = line[min(max(int(x / k), 0), c.w - 1)] * c.h * k + th * 0.22
            tiers = int(12 + 16 * t)
            left, right = [], []
            lean = c.rng.normal(0, 0.012) * th
            for j in range(tiers):
                f = (j + 1) / tiers
                yy = foot - th + th * f
                cx = x + lean * (1 - f)
                for pts, sgn in ((left, -1), (right, 1)):
                    half = th * 0.17 * f**0.85 * c.rng.uniform(0.65, 1.2)
                    pts += [(cx + sgn * half * 0.55, yy - th * 0.022), (cx + sgn * half, yy + th * 0.012), (cx + sgn * half * 0.35, yy)]
            dr.polygon([(x + lean, foot - th * 1.03)] + left + right[::-1], fill=255)
            x += th * c.rng.uniform(0.12, 0.3)
        m = np.asarray(m.resize((c.w, c.h), Image.LANCZOS), np.float32) / 255
        depth = np.clip((c.y - (line[None, :] - size / k / c.h)) / 0.2, 0, 1)[..., None]
        c.over(col * (1.12 - 0.3 * depth) + rgb(fog) * depth * 0.3 * (1 - t), m)
        if i < rows - 1:
            mist(c, base + 0.02, 0.06, fog, 1.5 - 0.25 * i)
            mist(c, base - 0.06, 0.09, fog, 0.6)


def lake(c, sky, sunpos, shore, mirror, tree=False, disc=False, moon=False):
    hz = 0.66
    c.sky(sky)
    sx, sy, col = sunpos
    c.glow(sx, sy, 0.3, col, 0.8, sx=2.6, sy=0.8)
    def shores():
        for i, high in enumerate((0.085, 0.045)):
            t = (i + 1) / 2
            far = rgb(shore[0]) * t + c.img[int(hz * c.h) - 2].mean(0) * (1 - t)
            hexes = ["#%02X%02X%02X" % tuple(int(v * 255) for v in np.clip(q, 0, 1)) for q in (far, far * 0.8 + rgb(shore[1]) * 0.2)]
            hills(c, ridge(c, hz, high * (0.5 if c.tall else 1), 3 + 2 * i, sharp=False), hexes[0], hexes[1], end=hz)

    # the water mirrors the scene without the sun or moon: ripples break those into the glitter path instead
    above = None
    if disc or moon:
        sky_only, state = c.img.copy(), c.rng.bit_generator.state
        shores()
        above, c.img = c.img, sky_only
    if moon:
        c.stars(2600, 0.9, hz)
        rock_ball(c, sx, 0.33 if c.tall else 0.24, 0.05, "#E6ECF8", (-0.35, -0.35, 0.87), glow="#9DBDFF")
    if disc:
        dist = np.hypot((c.x - sx) * c.w, (c.y - sy) * c.h) / c.s
        c.glow(sx, sy, 0.13, col, 0.9)
        c.over(rgb("#FFF3D6"), smooth(0.046, 0.044, dist))
    if above is not None:
        c.rng.bit_generator.state = state  # the same hills again
    shores()
    if tree:
        tx = 0.5 if c.tall else 0.66
        spit = hz + 0.004 - 0.017 * np.exp(-(((c.x - tx) * c.w / c.s / 0.2) ** 2))
        hills(c, spit, shore[1], shore[1], end=hz)
        grow_tree(c, tx, hz - 0.01, 0.34 if c.tall else 0.36, shore[1])
    water(c, hz, mirror[0], amount=0.85, sheen=mirror[1], glitter=(sx, mirror[1]) if disc or moon else None, above=above)


def grow_tree(c, x, y, size, color):
    k = 2
    m = Image.new("L", (c.w * k, c.h * k), 0)
    dr = ImageDraw.Draw(m)
    s = size * c.s * k

    def limb(px, py, ang, length, width, depth):
        bend = ang + c.rng.normal(0, 0.12)
        ex, ey = px + math.sin(bend) * length, py - math.cos(bend) * length
        wx, wy = math.cos(bend) * width / 2, math.sin(bend) * width / 2
        dr.polygon([(px - wx, py - wy), (px + wx, py + wy), (ex + wx * 0.65, ey + wy * 0.65), (ex - wx * 0.65, ey - wy * 0.65)], fill=255)
        dr.ellipse([ex - width * 0.33, ey - width * 0.33, ex + width * 0.33, ey + width * 0.33], fill=255)
        if depth <= 2:
            for _ in range(9 if depth else 16):
                lx, ly = ex + c.rng.normal(0, s * 0.024), ey + c.rng.normal(0, s * 0.02)
                r = s * c.rng.uniform(0.002, 0.0058)
                dr.ellipse([lx - r, ly - r * 0.8, lx + r, ly + r * 0.8], fill=255)
        if depth == 0:
            return
        for side in (-1, c.rng.uniform(-0.3, 0.3), 1):
            limb(ex, ey, ang * 0.92 + side * c.rng.uniform(0.35, 0.72), length * c.rng.uniform(0.68, 0.84), width * 0.62, depth - 1)

    limb(x * c.w * k, y * c.h * k, 0.03, s * 0.2, s * 0.045, 6)
    c.over(rgb(color), np.asarray(m.resize((c.w, c.h), Image.LANCZOS), np.float32) / 255)


# ---- Series 3: Glass -- translucent forms ---------------------------------------------------------------------
def orb(c, cx, cy, r, base, rim, key, alpha=1.0):
    dx = (c.x - cx) * c.w / (r * c.s)
    dy = (c.y - cy) * c.h / (r * c.s)
    d = np.sqrt(dx * dx + dy * dy)
    cover = smooth(1 + 1.0 / (r * c.s), 1 - 1.0 / (r * c.s), d)
    nz = np.sqrt(np.clip(1 - d * d, 0, 1))
    body = rgb(base) * (0.2 + 0.8 * np.clip(-dx * 0.4 - dy * 0.6 + nz * 0.5, 0, 1))[..., None]
    fres = (1 - nz) ** 2.4
    body = body + rgb(rim) * (fres * np.clip(0.3 + dx * 0.75 + dy * 0.45, 0, 1))[..., None] * 1.5
    body += rgb(key) * (fres * np.clip(-dx * 0.85 - dy * 0.55, 0, 1))[..., None] * 1.4
    # a studio softbox bent round the upper left, and light pooled at the lower right as in real glass
    ang = np.arctan2(dy, dx)
    box = smooth(0.62, 0.7, d) * smooth(0.88, 0.8, d) * np.exp(-(((ang + 2.25) / 0.42) ** 4))
    body += rgb("#FFFFFF") * (box * 0.5)[..., None]
    pool = np.exp(-(((dx - 0.42) / 0.38) ** 2 + ((dy - 0.55) / 0.26) ** 2))
    body += rgb(rim) * (pool * 0.55)[..., None]
    c.over(np.clip(body, 0, 1), cover * alpha)


def spheres(c, bg, balls, base, rim, key):
    c.sky([(0, bg[0]), (0.6, bg[1]), (1, bg[0])])
    c.glow(0.6, 0.45, 0.7, rim, 0.16)
    for x, y, r, tx, ty, tr in balls:
        x, y, r = (tx, ty, tr) if c.tall else (x, y, r)
        c.glow(x + 0.03, y, r * 1.45, rim, 0.28)
        orb(c, x, y, r, base, rim, key)


def pane(c, pts, c0, c1, edge, alpha, rim=0.0):
    m = c.mask(pts)
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    t = np.clip((c.y - min(ys)) / (max(ys) - min(ys) + 1e-6) * 0.7 + (c.x - min(xs)) / (max(xs) - min(xs) + 1e-6) * 0.3, 0, 1)
    c.over(c.ramp(t, [(0, c0), (1, c1)]), m * alpha * (1 - 0.4 * t))
    if rim:  # light gathers just inside the outline, so the form reads as curved glass
        small = Image.fromarray((m * 255).astype(np.uint8)).resize((max(1, c.w // 4), max(1, c.h // 4)), Image.BILINEAR)
        for rad, k in ((0.012, 0.5), (0.045, 0.5)):
            b = small.filter(ImageFilter.GaussianBlur(rad * c.s / 4)).resize((c.w, c.h), Image.BICUBIC)
            inner = np.clip(1 - np.asarray(b, np.float32) / 255, 0, 1) * 2
            c.light(rgb(edge), np.clip(inner, 0, 1) ** 1.5 * m * rim * k * (1.1 - 0.7 * t))
    k = 4
    lines = Image.new("L", (c.w * k, c.h * k), 0)
    p = [(x * c.w * k, y * c.h * k) for x, y in pts]
    ImageDraw.Draw(lines).line(p + [p[0]], fill=255, width=max(2, int(c.s * 0.0014 * k)), joint="curve")
    e = lines.resize((c.w, c.h), Image.LANCZOS)
    soft = np.asarray(e.filter(ImageFilter.GaussianBlur(c.s * 0.01)), np.float32) / 255
    fade = np.clip(1.15 - t, 0, 1)
    c.light(rgb(edge), np.asarray(e, np.float32) / 255 * fade * 0.8)
    c.light(rgb(edge), soft * fade * 0.9)


def crystals(c, bg, c0, c1, edge, shards):
    hz = 0.8
    c.sky([(0, bg[0]), (0.8, bg[1]), (1, bg[1])])
    cx0 = 0.5 if c.tall else 0.62
    c.glow(cx0, hz, 0.5, c0, 0.75, sx=1.6, sy=0.8)
    for ang, length, width, off in shards:
        L = length * c.s * (1.1 if c.tall else 0.92)
        W = width * c.s
        a = math.radians(ang)
        ux, uy, nx, ny = math.sin(a), -math.cos(a), math.cos(a), math.sin(a)
        bx, by = cx0 * c.w + off * c.s - ux * W * 1.5, hz * c.h - uy * W * 1.5  # rooted under the surface

        def P(along, side):
            return ((bx + ux * along + nx * side) / c.w, (by + uy * along + ny * side) / c.h)

        L += W * 1.5
        shoulder = L - W * c.rng.uniform(1.9, 2.8)
        tip = P(L, W * 0.1)
        cuts = [-1, -0.38, 0.3, 1]
        tops = [shoulder - W * 0.5, shoulder + W * 0.15, shoulder - W * 0.2, shoulder - W * 0.8]
        for (s0, s1), (t0, t1), (a0, a1), al in zip(zip(cuts, cuts[1:]), zip(tops, tops[1:]), ((edge, c0), (c0, c1), (c1, "#080018")), (0.72, 0.8, 0.86)):
            pane(c, [P(0, s0 * W * 0.8), P(t0, s0 * W), P(t1, s1 * W), P(0, s1 * W * 0.8)], a0, a1, edge, al, rim=0.35)
            pane(c, [P(t0, s0 * W), tip, P(t1, s1 * W)], edge if s0 < 0 else c0, a0, edge, 0.8, rim=0.3)
    water(c, hz, bg[0], amount=0.6, sheen=edge)


def petals(c, bg, c0, c1, edge, rows):
    c.sky([(0, bg[0]), (1, bg[1])])
    cx, cy = (0.5, 0.86) if c.tall else (0.6, 1.0)
    c.glow(cx, cy, 0.6, c0, 0.7)
    for count, spread, reach, wide, turn in rows:
        order = sorted(range(count), key=lambda i: -abs(i - (count - 1) / 2))
        for i in order:
            a = math.radians((i - (count - 1) / 2) / max(count - 1, 1) * spread + turn)
            L = c.s * reach * (0.92 - 0.2 * abs(a)) * (0.94 if c.tall else 1.0)
            W = c.s * wide
            left, right = [], []
            for j in range(201):
                t = j / 200
                half = W * math.sin(math.pi * t**0.95) ** 0.72 * (0.55 + 0.6 * t) if 0 < t < 1 else 0
                bend = math.sin(a) * L * 0.26 * t * t
                x = cx * c.w + math.sin(a) * L * t + bend
                y = cy * c.h - math.cos(a) * L * t + abs(math.sin(a)) * L * 0.1 * t * t
                nx, ny = math.cos(a), math.sin(a)
                left.append(((x - nx * half) / c.w, (y - ny * half) / c.h))
                right.append(((x + nx * half) / c.w, (y + ny * half) / c.h))
            pane(c, left + right[::-1], c0, c1, edge, 0.5, rim=0.8)
    c.glow(cx, cy, 0.16, "#FFFFFF", 0.6)
    c.glow(cx, cy, 0.4, edge, 0.35)


def facets(c, bg, colors, edge, cuts):
    """Sheets of cut glass: each is lit along one straight edge and falls off into the dark behind it."""
    c.sky([(0, bg[0]), (1, bg[1])])
    X, Y = (c.x - 0.5) * c.w / c.s, (c.y - 0.5) * c.h / c.s
    for px, py, ang, fall, limit, i, a in cuts:
        if c.tall:
            px, py, ang = py * 0.9, -px * 0.95, ang - 90
        t = math.radians(ang)
        n = (X - px) * math.cos(t) + (Y - py) * math.sin(t)
        along = -(X - px) * math.sin(t) + (Y - py) * math.cos(t)
        inside = smooth(-0.8 / c.s, 0.8 / c.s, n)
        if limit is not None:  # the sheet ends where another cut crosses it
            q = math.radians(ang + limit)
            m = (X - px) * math.cos(q) + (Y - py) * math.sin(q)
            inside = inside * smooth(-0.8 / c.s, 0.8 / c.s, m)
        sweep = 0.35 + 0.65 * np.exp(-((along / 0.7) ** 2))
        c.over(rgb(bg[0]), inside * 0.5)
        c.light(rgb(colors[i]), inside * np.exp(-np.abs(n) / fall) * a * sweep)
        c.light(rgb(edge), inside * np.exp(-np.abs(n) / 0.0016) * 0.8 * a * sweep)
        c.light(rgb(edge), inside * np.exp(-np.abs(n) / 0.03) * 0.3 * a * sweep)


# ---- Series 4: Orbit -- planets, rings, light -----------------------------------------------------------------
def rock_ball(c, cx, cy, r, color, sun, glow=None, craters=70):
    """A cratered moon."""
    dx = (c.x - cx) * c.w / (r * c.s)
    dy = (c.y - cy) * c.h / (r * c.s)
    if glow:
        c.glow(cx, cy, r * 3.2, glow, 0.3)
        c.glow(cx, cy, r * 1.5, glow, 0.35)
    x0, x1 = np.searchsorted(dx[0], (-1.05, 1.05))
    y0, y1 = np.searchsorted(dy[:, 0], (-1.05, 1.05))
    dx, dy = np.broadcast_arrays(dx[:, x0:x1], dy[y0:y1])
    d = np.hypot(dx, dy)
    nz = np.sqrt(np.clip(1 - d * d, 0, 1))
    bump = 0.012 * fbm(c.rng, dx * 5 + 3, dy * 5, 6)
    for _ in range(craters):
        a, q = c.rng.uniform(0, 6.283), c.rng.uniform(0, 0.97) ** 0.5
        size = 0.025 + 0.13 * c.rng.random() ** 4
        px, py = q * math.cos(a), q * math.sin(a)
        squash = max(0.3, math.sqrt(1 - q * q))
        ux, uy = (dx - px) * math.cos(a) + (dy - py) * math.sin(a), -(dx - px) * math.sin(a) + (dy - py) * math.cos(a)
        e = np.hypot(ux / squash, uy) / size
        bump += 0.45 * size * (0.32 * np.exp(-(((e - 1) / 0.22) ** 2)) - 0.4 * smooth(1, 0.35, e))
    gy, gx = np.gradient(bump, 1 / (r * c.s))
    L = np.array(sun) / np.linalg.norm(sun)
    lam = np.clip((dx - gx * 0.7) * L[0] + (dy - gy * 0.7) * L[1] + nz * L[2], 0, 1)
    maria = 0.72 + 0.35 * smooth(-0.35, 0.35, fbm(c.rng, dx * 1.6 + 8, dy * 1.6, 5))
    body = np.clip(rgb(color) * (0.02 + lam**0.8 * maria * 1.08)[..., None], 0, 1)
    a = smooth(1 + 1 / (r * c.s), 1 - 1 / (r * c.s), d)[..., None]
    part = c.img[y0:y1, x0:x1]
    part += (body - part) * a


def planet(c, bg, land, sea, air, place, tall, sun, moon):
    c.sky([(0, bg[0]), (1, bg[1])])
    c.stars(3600, 0.95)
    cx, cy, r = tall if c.tall else place
    mx, my, mr = moon
    rock_ball(c, mx, my if not c.tall else 0.27, mr, "#C9D2E6", (sun[0], sun[1], sun[2] + 0.12), glow=air)
    dx = (c.x - cx) * c.w / (r * c.s)
    dy = (c.y - cy) * c.h / (r * c.s)
    d = np.sqrt(dx * dx + dy * dy)
    L = np.array(sun) / np.linalg.norm(sun)
    side = np.clip(0.35 + 0.75 * (dx * L[0] + dy * L[1]) / np.maximum(d, 1e-3), 0, 1)
    c.over(rgb(bg[0]), smooth(1 + 1.5 / (r * c.s), 1 - 1.5 / (r * c.s), d))
    out = np.clip(d - 1, 0, None) * r
    c.light(rgb(air), (np.exp(-out / 0.012) * 0.7 + np.exp(-out / 0.07) * 0.5) * (d >= 1) * side)
    nz = np.sqrt(np.clip(1 - d * d, 0, 1))
    # texture on the ball itself, so it foreshortens toward the limb
    lon, lat = np.arctan2(dx, nz + 0.02) * 2.4, np.arcsin(np.clip(dy, -1, 1)) * 2.4
    w1 = fbm(c.rng, lon * 1.2, lat * 1.2, 5)
    ground = fbm(c.rng, lon * 1.6 + w1 * 0.5, lat * 1.6, 9, gain=0.55)
    cloud = fbm(c.rng, lon * 2.0 + w1 * 0.9 + 5, lat * 3.4 + w1 * 0.5, 10, gain=0.62)
    lam = np.clip(dx * L[0] + dy * L[1] + nz * L[2], 0, 1)
    body = rgb(sea) + (rgb(land) - rgb(sea)) * smooth(-0.25, 0.45, ground)[..., None]
    body = body * (0.8 + 0.35 * ground)[..., None]
    body = body + (rgb("#F4F6FF") - body) * (smooth(0.0, 1.15, cloud) * 0.85)[..., None]
    body = np.clip(body, 0, 1) * (lam**1.1 * 1.15)[..., None]
    body = body + rgb(air) * ((1 - nz) ** 2.6 * side * 1.15 + lam * 0.07)[..., None]
    c.over(np.clip(body, 0, 1), smooth(1 + 1.0 / (r * c.s), 1 - 1.0 / (r * c.s), d))
    c.light(rgb("#FFFFFF"), np.exp(-(((d - 1) * r / 0.0018) ** 2)) * side**3 * 0.85)


def halo_ring(c, bg, color, core, hill, mirror):
    hz = 0.7
    c.sky([(0, bg[0]), (0.7, bg[1]), (1, bg[0])])
    c.stars(2200, 0.8, hz)
    r = 0.25
    cy = hz - r * c.s / c.h * 1.12
    d = np.hypot((c.x - 0.5) * c.w, (c.y - cy) * c.h) / c.s
    off = np.abs(d - r)
    c.light(rgb(color), np.exp(-off / 0.07) * 0.5)
    c.light(rgb(color), np.exp(-((off / 0.009) ** 2)))
    c.light(rgb(core), np.exp(-((off / 0.0042) ** 2)))
    seed = c.rng.integers(1 << 30)

    def height(X, Z):
        rng = np.random.default_rng(seed)
        n = fbm(rng, X * 1.7, Z * 1.7, 10, eroded=True)
        gap = smooth(0.28 if not c.tall else 0.62, 1.25, np.abs(X) / (Z / 3.4))
        return (0.5 + 0.6 * n) * gap * 0.72 * smooth(2.0, 3.0, Z) - 0.05

    def shade(X, Z, H, gx, gz, lit, L):
        rng = np.random.default_rng(seed + 1)
        gx, gz = gx + fbm(rng, X * 14, Z * 14, 4) * 0.35, gz + fbm(rng, X * 14 + 5, Z * 14, 4) * 0.35
        inv = 1 / np.sqrt(1 + gx * gx + gz * gz)
        # the ring itself is the lamp: it hangs over the gap, ahead of the viewer
        vx, vy, vz = -X, 0.6 - H, 5.2 - Z
        ln = np.sqrt(vx * vx + vy * vy + vz * vz) + 1e-3
        lam = np.clip((-gx * vx + vy - gz * vz) * inv / ln, 0, 1) / (0.45 + 0.22 * ln * ln)
        col = rgb(hill[1]) + rgb(hill[0]) * (0.25 * inv)[..., None] + rgb(color) * (lam * 0.85)[..., None]
        fog = 1 - np.exp(-np.clip(Z - 3, 0, None) * 0.12)
        return np.clip(col + (rgb(bg[1]) - col) * fog[..., None], 0, 1), smooth(-0.004, 0.004, H)

    terrain(c, height, 5.0, (2.0, 7.0), 0.05, 1.25, hz, (0, 0.6, 1), shade, end=hz)
    water(c, hz, mirror, amount=0.85, sheen=color, glitter=(0.5, color))


def eclipse(c, bg, color, core):
    c.sky([(0, bg[0]), (1, bg[1])])
    c.stars(3000, 0.85)
    cx, cy, r = 0.5, 0.52 if c.tall else 0.47, 0.235
    dx = (c.x - cx) * c.w / c.s
    dy = (c.y - cy) * c.h / c.s
    d = np.hypot(dx, dy)
    ang = np.arctan2(dy, dx)
    # corona: streamers that run outward, finer near the limb
    q = np.log(d / r + 0.02)
    fine = fbm(c.rng, np.cos(ang) * 9 + 20 + q * 0.4, np.sin(ang) * 9 + 20, 5)
    broad = fbm(c.rng, np.cos(ang) * 1.7 + 50, np.sin(ang) * 1.7 + 50 + q * 0.2, 3)
    out = np.clip(d - r, 0, None)
    reach = 0.11 * np.clip(1 + 0.9 * broad + 0.55 * fine, 0.25, 3)
    c.light(rgb(color), np.exp(-out / 0.32) * 0.28)
    c.light(rgb(color), np.clip(np.exp(-out / reach), 0, 1) * 0.9)
    c.light(rgb(core), np.exp(-out / (reach * 0.3)) * 0.85)
    c.over(rgb(bg[0]) * 0.4, smooth(r + 1.0 / c.s, r - 1.0 / c.s, d))
    bx, by = cx + r * 0.72 * c.s / c.w, cy - r * 0.69 * c.s / c.h
    c.glow(bx, by, 0.03, "#FFFFFF", 1.0)
    c.glow(bx, by, 0.09, core, 0.75)
    c.glow(bx, by, 0.3, color, 0.45, sy=0.06)


def rings(c, bg, bands, dust, air):
    c.sky([(0, bg[0]), (1, bg[1])])
    c.stars(3000, 0.9)
    cx, cy, r = (0.5, 0.56, 0.24) if c.tall else (0.62, 0.52, 0.25)
    X = (c.x - cx) * c.w / c.s
    Y = (c.y - cy) * c.h / c.s
    a = math.radians(-20)
    u = X * math.cos(a) + Y * math.sin(a)
    w = -X * math.sin(a) + Y * math.cos(a)
    v = w / 0.26
    q = np.hypot(u, v)
    prof = c.rng.random(2048).astype(np.float32)
    fine = np.convolve(prof, np.ones(5) / 5, "same") * 0.5 + np.convolve(prof, np.hanning(60) / np.hanning(60).sum(), "same") * 2.6 - 0.95
    t = (q / r - 1.32) / 1.0
    dens = np.interp(t, np.linspace(0, 1, 2048), np.clip(fine, 0.1, 1)).astype(np.float32)
    ring = smooth(0, 0.03, t) * smooth(1, 0.97, t) * dens * (1 - 0.94 * np.exp(-(((t - 0.62) / 0.022) ** 4)))
    colors = c.ramp(np.clip(t, 0, 1), [(i / (len(dust) - 1), h) for i, h in enumerate(dust)])
    L = np.array((-0.72, -0.42, 0.55)) / np.linalg.norm((-0.72, -0.42, 0.55))
    # the planet's shadow lies across the far side of the rings
    behind = smooth(0.02, -0.02, np.abs(v * 0.82 + u * 0.5 + 0.02) - r * 0.98) * smooth(0, 0.12, u)
    colors = colors * (1 - 0.88 * behind)[..., None]
    c.glow(cx, cy, r * 1.7, air, 0.22)
    c.over(colors, ring * (v < 0) * 0.95)
    d = np.hypot(X, Y) / r
    nz = np.sqrt(np.clip(1 - d * d, 0, 1))
    lat = w / r * 0.96 - nz * 0.26
    lon = np.arctan2(u / r, nz + 0.02)
    turb = fbm(c.rng, lon * 2.2, lat * 11, 6)
    tone = np.clip(0.5 + 0.5 * np.sin(lat * 13 + 1.1 * np.sin(lat * 31)) * 0.72 + turb * 0.13, 0, 1)
    body = c.ramp(tone, [(i / (len(bands) - 1), h) for i, h in enumerate(bands)])
    lam = np.clip(X / r * L[0] + Y / r * L[1] + nz * L[2], 0, 1)
    stripe = np.exp(-(((w / r + nz * 0.42 - 0.12) / 0.09) ** 2)) * 0.45  # ring shadow on the cloud tops
    body = body * (0.02 + lam**0.85 * 1.2 * (1 - stripe))[..., None]
    body = body + rgb(air) * ((1 - nz) ** 3 * np.clip(0.2 - X / r * 0.6 - Y / r * 0.4, 0, 1) * 0.9)[..., None]
    c.over(np.clip(body, 0, 1), smooth(1 + 1 / (r * c.s), 1 - 1 / (r * c.s), d))
    c.over(colors, ring * (v >= 0) * 0.95)


def vortex(c, bg, warm, cool, pale):
    c.sky([(0, bg), (1, bg)])
    cx, cy = (0.5, 0.58) if c.tall else (0.58, 0.5)
    X = (c.x - cx) * c.w / c.s
    Y = (c.y - cy) * c.h / c.s
    Y = Y * 1.25 + X * 0.18
    r = np.hypot(X, Y) + 1e-4
    lr = np.log(r)
    th = np.arctan2(Y, X) + lr * 1.9
    cs, sn = np.cos(th), np.sin(th)
    # filaments: noise that changes fast across the arms and slowly along them
    broad = fbm(c.rng, cs * 1.5 + 30, sn * 1.5 + 30 + lr * 0.25, 3)
    fine = fbm(c.rng, cs * 9 + 60 + lr * 0.5, sn * 9 + 60, 6, gain=0.62)
    arm = np.cos(th * 2 + broad * 1.6)
    body = np.exp(-((r / 0.85) ** 2)) * smooth(0.0, 0.09, r)
    thread = smooth(-0.75, 0.9, fine)
    c.light(rgb(cool), np.clip(smooth(-0.2, 1, -arm) * (0.2 + 1.1 * thread**1.6), 0, 1) * (0.25 + 0.75 * body))
    c.light(rgb(warm), np.clip(smooth(-0.05, 1, arm) * (0.2 + 1.2 * thread**1.6), 0, 1) * (0.2 + 0.8 * body))
    c.light(rgb(pale), smooth(0.35, 1.0, fine) * body * smooth(0.2, 0.9, np.abs(arm)) * 0.75)
    c.glow(cx, cy, 0.035, "#FFFFFF", 0.9)
    c.glow(cx, cy, 0.16, pale, 0.4)


# ---- Series 5: Calm -- soft layers ----------------------------------------------------------------------------
def calm(c, sky, sun, layers):
    c.sky(sky)
    c.glow(sun[0], sun[1], 0.55, sun[2], 0.8, sx=1.6)
    for y0, amp, freq, phase, tilt, lit, mid, dark in layers:
        f = freq * (0.65 if c.tall else 1.0)
        tilt = tilt * (0.6 if c.tall else 1)
        a = c.x * f * 6.283 + phase
        line = y0 + tilt * (c.x - 0.5) + amp * (np.sin(a) * 0.8 + np.sin(a * 1.9 + 1) * 0.2)
        d = c.y - line
        for k, s in ((0.018, 0.2), (0.075, 0.24)):  # contact shadow and a wide soft one on the sheet behind
            c.over(rgb(dark) * 0.55, np.exp(-np.clip(-d, 0, None) / k) * (d < 0) * s)
        # the sheet curves away from its lit rim, and turns toward the light along its length
        turn = 0.5 + 0.5 * np.cos(a - 0.9)
        body = c.ramp(np.clip(d / (0.12 + 0.3 * turn), 0, 1), [(0, lit), (0.35, mid), (1, dark)])
        body = body * (0.9 + 0.12 * turn)[..., None]
        c.over(np.clip(body, 0, 1), smooth(-c.px, c.px, d))
        c.light(rgb("#FFFFFF"), np.exp(-np.clip(d, 0, None) / 0.004) * smooth(-c.px, c.px, d) * turn * 0.7)


def underwater(c, deep, mid, lit):
    c.sky([(0, lit), (0.25, mid), (1, deep)])
    X = (c.x - 0.56) * c.w / c.s
    Y = (c.y + 0.16) * c.h / c.s
    th = np.arctan2(X, Y)
    r = np.hypot(X, Y)
    beams = smooth(-0.1, 0.8, fbm(c.rng, th * 9 + 30, r * 0.35, 5, gain=0.6))
    c.light(rgb("#A9E2FF"), beams * 0.62 * np.exp(-r / 0.8) * smooth(1.25, 0.1, np.abs(th)))
    # the surface seen from below, in perspective
    far = 1 / (c.y + 0.06)
    sx = X * far * 0.55
    net = 0
    for k in (1.0, 1.9):
        n = fbm(c.rng, sx * 3 * k + 12, np.broadcast_to(far * 2.2 * k, sx.shape), 3)
        net = net + np.clip(1 - np.abs(n) * 2.4, 0, 1) ** 5
    c.light(rgb("#D8F6FF"), np.clip(net * smooth(0.24, 0.0, c.y) * 0.65, 0, 1))
    c.glow(0.56, -0.03, 0.34, "#E9FBFF", 0.9, sx=1.5)
    for _ in range(170):
        t = c.rng.random()
        x = 0.5 + c.rng.normal(0, 0.16 + 0.12 * t) + (0.12 if not c.tall else 0)
        y = 1.0 - 0.6 * t
        rad = c.rng.uniform(0.0012, 0.0062) ** 1.0 * c.s
        x0, x1 = max(0, int(x * c.w - rad - 2)), min(c.w, int(x * c.w + rad + 3))
        y0, y1 = max(0, int(y * c.h - rad - 2)), min(c.h, int(y * c.h + rad + 3))
        if x1 <= x0 or y1 <= y0:
            continue
        yy, xx = np.mgrid[y0:y1, x0:x1]
        ex, ey = (xx - x * c.w) / rad, (yy - y * c.h) / rad
        e = np.hypot(ex, ey)
        a = np.exp(-(((e - 0.86) / 0.14) ** 2)) * np.clip(0.55 - 0.5 * ey, 0.1, 1) + np.exp(-(((ex + 0.35) / 0.2) ** 2 + ((ey + 0.4) / 0.2) ** 2)) * 0.8
        a = (np.clip(a, 0, 1) * (0.55 - 0.3 * t))[..., None].astype(np.float32)
        c.img[y0:y1, x0:x1] += (rgb("#D5F2FF") - c.img[y0:y1, x0:x1]) * a


def puffs(rng, X, Y, octaves=5):
    """Billowing noise: rounded heads, like cumulus."""
    out, amp, total = 0, 1.0, 0.0
    for _ in range(octaves):
        pts = rng.random((64, 64, 2)).astype(np.float32)
        xi, yi = np.floor(X).astype(np.int32), np.floor(Y).astype(np.int32)
        best = np.full(X.shape, 9.0, np.float32)
        for oy in (-1, 0, 1):
            for ox in (-1, 0, 1):
                p = pts[(yi + oy) % 64, (xi + ox) % 64]
                best = np.minimum(best, (xi + ox + p[..., 0] - X) ** 2 + (yi + oy + p[..., 1] - Y) ** 2)
        out = out + amp * np.clip(1 - best, 0, 1)
        total += amp
        amp *= 0.5
        X, Y = X * 2.07 + 5.2, Y * 2.07 + 1.7
    return out / total


def cloudscape(c, sky, sunpos, banks, moon=False):
    c.sky(sky)
    sx, sy, col = sunpos
    c.glow(sx, sy, 0.4, col, 0.85, sx=1.8)
    if moon:
        c.stars(2200, 0.9, 0.55)
        crescent(c, 0.7, 0.3 if c.tall else 0.24, 0.042)
    w, h = max(2, c.w // 2), max(2, c.h // 2)  # clouds are soft: half size is plenty
    x = np.linspace(0, 1, w, dtype=np.float32)[None, :]
    y = np.linspace(0, 1, h, dtype=np.float32)[:, None]
    X, Y = np.broadcast_arrays((x - 0.5) * c.w / c.s, (y - 0.5) * c.h / c.s)
    for base, high, scale, lit, mid, dark in banks:
        wx, wy = fbm(c.rng, X * scale * 2, Y * scale * 2, 4) * 0.16, fbm(c.rng, X * scale * 2 + 9, Y * scale * 2, 4) * 0.16
        big = fbm(c.rng, X * scale * 0.55 + 4, np.full_like(X, 0.5), 3)
        puff = puffs(c.rng, X * scale + wx + 20, Y * scale * 1.25 + wy + 20, 6)
        top = base - high * (0.5 + 0.9 * big)
        dens = (y - top) / (high * 0.9) + (puff - 0.62) * 2.1
        a = smooth(0.0, 0.3, dens)
        # light comes from the low sun: march a few steps toward it through the cloud
        dirx, diry = (sx - x) * c.w / c.s, (sy - 0.25 - y) * c.h / c.s
        ln = np.sqrt(dirx**2 + diry**2) + 0.05
        ii, jj = np.mgrid[0:h, 0:w].astype(np.float32)
        px = min(w, h)
        thick = 0
        solid = np.clip(dens, 0, 1.2)
        for s in (0.008, 0.018, 0.034, 0.058, 0.09):
            thick = thick + bilinear(solid, ii + diry / ln * s * px, jj + dirx / ln * s * px)
        light = np.exp(-thick * 0.62)
        light = np.clip(light * 1.5 + 0.22 * (puff - 0.5), 0, 1)
        color = c.ramp(light, [(0, dark), (0.4, mid), (1, lit)])
        near = np.exp(-(((x - sx) / 0.5) ** 2 + ((y - sy) / 0.3) ** 2))
        color = color + rgb(col) * (near * light * 0.35)[..., None]
        rgba = np.dstack([np.clip(color, 0, 1), a]).astype(np.float32)
        up = np.dstack([np.asarray(Image.fromarray(rgba[..., k]).resize((c.w, c.h), Image.BICUBIC)) for k in range(4)])
        c.over(np.clip(up[..., :3], 0, 1), np.clip(up[..., 3], 0, 1))


def crescent(c, cx, cy, r):
    X = (c.x - cx) * c.w / c.s
    Y = (c.y - cy) * c.h / c.s
    m = smooth(r + 1 / c.s, r - 1 / c.s, np.hypot(X, Y)) * smooth(r * 0.92 - 1 / c.s, r * 0.92 + 1 / c.s, np.hypot(X + r * 0.45, Y + r * 0.2))
    c.glow(cx, cy, r * 2.4, "#C9B8FF", 0.3)
    c.over(rgb("#FFF6E8"), m)


# ---- The collection -------------------------------------------------------------------------------------------
NIGHT = ("#02040C", "#071233")


def S(y0, amp, width, freq, phase, twist, cols, edge, **k):
    return dict(y0=y0, amp=amp, width=width, freq=freq, phase=phase, twist=twist, cols=cols, edge=edge, **k)


COLLECTION = [
    # Silk
    ("01-silk-sapphire", silk, dict(bg=NIGHT, halo=[(0.3, 0.55, "#0B3CA8", 0.35)], sheets=[
        S(0.42, 0.12, 0.42, 0.55, 0.4, 1.3, ("#04103C", "#0B3FC0", "#2F7BFF"), "#A9D8FF", tilt=-0.22),
        S(0.7, 0.13, 0.36, 0.7, 2.7, 1.7, ("#0A2A90", "#1C6CF4", "#062060"), "#D6EEFF", tilt=-0.12)])),
    ("02-silk-ember", silk, dict(bg=("#070302", "#1C0C05"), halo=[(0.7, 0.45, "#7A2C00", 0.35)], sheets=[
        S(0.5, 0.2, 0.34, 0.85, 1.2, 2.4, ("#4A0E00", "#E05500", "#FF9A2A"), "#FFE3B0", tilt=-0.1),
        S(0.62, 0.17, 0.22, 0.95, 3.0, 2.0, ("#7A1C00", "#FF7A10", "#5A1000"), "#FFF0D0", tilt=-0.2)])),
    ("03-silk-amethyst", silk, dict(bg=("#06020F", "#140530"), halo=[(0.35, 0.5, "#4A0DA0", 0.35)], sheets=[
        S(0.36, 0.15, 0.4, 0.5, 5.2, 1.2, ("#1C0550", "#6A14E0", "#A04CFF"), "#E2C6FF", tilt=0.3),
        S(0.66, 0.12, 0.3, 0.6, 3.6, 2.2, ("#5A0A8C", "#E0207C", "#FF7A5A"), "#FFD6DE", tilt=-0.38)])),
    ("04-silk-aurora", aurora, dict(sky=[(0, "#01040F"), (0.5, "#04142A"), (0.8, "#0B3040")], curtains=[
        (0.6, 0.05, 0.8, 0.6, 0.42, "#2BE58C", "#5A3CC8", 0.85), (0.5, 0.07, 0.6, 3.4, 0.36, "#5CFFB0", "#8A3CD0", 0.7), (0.68, 0.03, 1.3, 1.9, 0.25, "#18B8A0", "#1C4CA0", 0.6)],
        hill=("#060E18", "#6FC0AE", "#123040", "#0C3038"), mirror=("#020C16", "#5CFFC0"))),
    ("05-silk-lagoon", silk, dict(bg=("#021013", "#05282F"), halo=[(0.3, 0.45, "#0A7480", 0.35)], sheets=[
        S(0.4, 0.22, 0.3, 0.6, 2.2, 3.1, ("#043A42", "#0FA3A8", "#5FE6D8"), "#E6FFFB", tilt=0.12),
        S(0.68, 0.2, 0.44, 0.5, 5.4, 2.6, ("#032A33", "#0B7F8C", "#1CC8BE"), "#CFFFF6", tilt=0.1)])),
    ("06-silk-graphite", silk, dict(bg=("#040404", "#101013"), halo=[(0.65, 0.5, "#3A2A14", 0.4)], sheets=[
        S(0.62, 0.13, 0.5, 0.6, 1.0, 1.5, ("#0A0A0C", "#25262C", "#3A3B44"), "#8A8C98", tilt=-0.2, gain=0.6),
        S(0.52, 0.14, 0.34, 0.65, 2.0, 1.9, ("#6A4414", "#C88A38", "#6A4414"), "#FFD595", tilt=-0.2, lines=64, gain=0.55)])),
    # Horizon
    ("07-horizon-alpenglow", alpine, dict(sky=[(0, "#1C2157"), (0.35, "#56448A"), (0.55, "#C4708C"), (0.7, "#FFB37A")], sunpos=(0.8, 0.62, "#FF9A62"),
        sun=(0.85, 0.34, -0.25), rock="#4A3650", snow="#FFB9A0", shadow="#6C6AB0", air="#C98AA0", mirror=("#141437", "#FFB59A"), seed=2)),
    ("08-horizon-glacier", alpine, dict(sky=[(0, "#06143A"), (0.4, "#1F56A2"), (0.7, "#B5D5F5")], sunpos=(0.2, 0.6, "#BFD9FF"),
        sun=(-0.75, 0.5, -0.4), rock="#26405F", snow="#F4F9FF", shadow="#4F7FBE", air="#9CC2EA", mirror=("#061A3E", "#CFE4FF"), size=1.05, peak=(-0.5, 5.4), seed=3)),
    ("09-horizon-summit", alpine, dict(sky=[(0, "#142452"), (0.4, "#4E6AA8"), (0.58, "#E39A72"), (0.7, "#FFCF8C")], sunpos=(0.25, 0.6, "#FFB060"),
        sun=(-0.85, 0.3, -0.2), rock="#3A3654", snow="#FFD09C", shadow="#6E78B4", air="#D8A898", mirror=("#15183A", "#FFC890"), clouds="#D9C6D4", size=1.2, peak=(0.1, 5.0), seed=14)),
    ("10-horizon-dunes-gold", dunes, dict(sky=[(0, "#5F5A86"), (0.3, "#D08A70"), (0.5, "#FFCB85")], sunpos=(0.75, 0.44, "#FFB45C"),
        sun=(0.88, 0.3, 0.25), sand="#F5973A", shadow="#6E2E22", air="#F6BC80")),
    ("11-horizon-dunes-indigo", dunes, dict(sky=[(0, "#030828"), (0.3, "#1C1F7A"), (0.5, "#9A74E0")], sunpos=(0.25, 0.45, "#B48CFF"),
        sun=(-0.86, 0.32, 0.25), sand="#7A5CF0", shadow="#120A4A", air="#7A5CC8")),
    ("12-horizon-pines", forest, dict(sky=[(0, "#7F98A6"), (0.5, "#DCE5E5"), (1, "#B9C9CC")], tree_far="#93AAAD", tree_near="#071A17", fog="#DCE6E6", sun="#FFF3DC")),
    ("13-horizon-still-tree", lake, dict(sky=[(0, "#2A1A68"), (0.35, "#7A45B0"), (0.55, "#E07CB0"), (0.66, "#FFC2A8")], sunpos=(0.3, 0.63, "#FF9EB0"),
        shore=("#5A3A80", "#140A2C"), mirror=("#1A0C3A", "#FFC0D8"), tree=True)),
    ("14-horizon-sundown", lake, dict(sky=[(0, "#1B1650"), (0.35, "#6E3478"), (0.52, "#E2603C"), (0.66, "#FFB444")], sunpos=(0.5, 0.575, "#FF8A2A"),
        shore=("#4A2038", "#140A1C"), mirror=("#160A20", "#FFC060"), disc=True)),
    ("15-horizon-moonlake", lake, dict(sky=[(0, "#020716"), (0.45, "#0B2050"), (0.66, "#3C66A8")], sunpos=(0.68, 0.62, "#3D6FD0"),
        shore=("#0C1C3C", "#030A1A"), mirror=("#020A1E", "#BCD4FF"), moon=True)),
    # Glass
    ("16-glass-lotus", petals, dict(bg=("#010517", "#06184A"), c0="#0A4FE0", c1="#04206E", edge="#8ED0FF", rows=[(6, 150, 0.98, 0.15, 0), (5, 96, 0.84, 0.14, 0), (3, 50, 0.6, 0.11, 0)])),
    ("17-glass-bloom", petals, dict(bg=("#12031C", "#2C0A3E"), c0="#D02A9A", c1="#4A148C", edge="#FFB8DC", rows=[(9, 172, 0.92, 0.105, 0), (8, 140, 0.74, 0.1, 0), (5, 90, 0.5, 0.085, 0)])),
    ("18-glass-crystal", crystals, dict(bg=("#07021A", "#1A0750"), c0="#7A2BF0", c1="#2A0A80", edge="#DDB4FF", shards=[
        (-62, 0.32, 0.036, -0.15), (-36, 0.55, 0.05, -0.1), (58, 0.36, 0.036, 0.16), (33, 0.5, 0.048, 0.12), (-16, 0.68, 0.056, -0.05), (14, 0.76, 0.06, 0.06), (-2, 0.42, 0.048, 0.0), (46, 0.22, 0.034, 0.05), (-48, 0.22, 0.034, -0.03)])),
    ("19-glass-orbs", spheres, dict(bg=("#03040A", "#141830"), base="#141A36", rim="#7C6CFF", key="#FF9E5C", balls=[
        (0.42, 0.32, 0.14, 0.27, 0.44, 0.19), (0.84, 0.68, 0.12, 0.8, 0.76, 0.16), (0.63, 0.56, 0.27, 0.5, 0.61, 0.33)])),
    ("20-glass-pearls", spheres, dict(bg=("#04141C", "#0E3E4C"), base="#0C4A58", rim="#7FFFE4", key="#FFC4E8", balls=[
        (0.36, 0.7, 0.1, 0.22, 0.74, 0.14), (0.62, 0.5, 0.28, 0.56, 0.58, 0.34), (0.86, 0.3, 0.07, 0.76, 0.38, 0.1), (0.86, 0.7, 0.13, 0.82, 0.77, 0.14)])),
    ("21-glass-prism", facets, dict(bg=("#01040F", "#04102E"), colors=("#1450E0", "#3D9BFF", "#2A2FB8"), edge="#CFE6FF", cuts=[
        (-0.35, 0.0, 28, 0.5, None, 2, 0.55), (0.62, -0.1, 158, 0.55, -96, 0, 0.7), (0.1, 0.02, -38, 0.4, 74, 0, 0.85), (0.1, 0.02, 64, 0.34, 58, 1, 0.75),
        (0.1, 0.02, 196, 0.22, -62, 1, 0.6), (0.1, 0.02, 118, 0.3, 50, 2, 0.7), (0.1, 0.02, 262, 0.26, -40, 1, 0.9)])),
    # Orbit
    ("22-orbit-dawn", planet, dict(bg=("#010208", "#04091C"), land="#4A6A7A", sea="#0E3A86", air="#4DA6FF", place=(0.84, 1.1, 0.95), tall=(0.95, 1.0, 1.05), sun=(-0.62, -0.66, 0.2), moon=(0.22, 0.3, 0.05))),
    ("23-orbit-rust", planet, dict(bg=("#050206", "#12070C"), land="#C0592C", sea="#6A2416", air="#FF9A62", place=(0.14, 1.2, 1.05), tall=(-0.02, 1.0, 1.1), sun=(0.64, -0.66, 0.16), moon=(0.78, 0.27, 0.07))),
    ("24-orbit-halo", halo_ring, dict(bg=("#01030E", "#0A1650"), color="#3457FF", core="#E6EEFF", hill=("#0B1438", "#01030A"), mirror="#030824")),
    ("25-orbit-eclipse", eclipse, dict(bg=("#03030A", "#0A0812"), color="#FF7A30", core="#FFE9C8")),
    ("26-orbit-rings", rings, dict(bg=("#02040E", "#0B1430"), bands=("#8A5A3C", "#D9A066", "#F6DDB0", "#C98A58"), dust=("#6A5444", "#D8B888", "#F2DEB8", "#A88C78", "#C8B4A0"), air="#FFC890")),
    ("27-orbit-vortex", vortex, dict(bg="#020512", warm="#FF7A14", cool="#1460F0", pale="#FFE6C0")),
    # Calm
    ("28-calm-ivory", calm, dict(sky=[(0, "#C4D0E2"), (0.6, "#F6E8D6"), (1, "#F2DCC2")], sun=(0.3, 0.38, "#FFD9A6"), layers=[
        (0.46, 0.11, 0.62, 0.3, -0.24, "#FFF6EA", "#E6DEDA", "#B7B6C2"), (0.6, 0.12, 0.7, 2.5, 0.1, "#FFF1DC", "#DCD5D4", "#A4A7B8"),
        (0.76, 0.1, 0.6, 4.3, -0.22, "#FFFDF8", "#E2DFE2", "#A9AEC0"), (0.93, 0.08, 0.8, 0.6, 0.12, "#FFEFD8", "#D2CFD6", "#9298AE")])),
    ("29-calm-tide", underwater, dict(deep="#010C22", mid="#0750A0", lit="#46B4E8")),
    ("30-calm-reverie", cloudscape, dict(sky=[(0, "#1E1470"), (0.45, "#7A40C0"), (0.75, "#F08CCB"), (1, "#FFC1C0")], sunpos=(0.42, 0.62, "#FFB0C8"), moon=True, banks=[
        (0.72, 0.12, 2.6, "#FFC8DC", "#C878C8", "#7A48B0"), (0.84, 0.17, 1.9, "#FFD0DC", "#B062C0", "#5A309C"), (0.99, 0.2, 1.4, "#FFB8D8", "#8A48B4", "#3A1C80")])),
]


# ---- Finishing ------------------------------------------------------------------------------------------------
def zima_mark(size, ink):
    """The Zima mark from design/logo/new (slanted Z, link line, blue device dot), `size` pixels high."""
    k = 8 * size / 346
    w, h = int(436 * k) + 8, int(346 * k) + 8
    m = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(m)
    slant = math.tan(math.radians(-16))

    def P(x, y):
        return ((x - 28) * k, (y - 92) * k)

    def S(x, y):  # points inside the slanted group
        return P(x + slant * y + 70, y)

    z = [S(127, 99), S(385, 99), S(211, 267), S(375, 267), S(375, 313), S(106, 313), S(106, 301), S(287, 145), S(127, 145)]
    d.polygon(z, fill=ink)
    d.polygon([S(151, 267), S(58, 313), S(200, 313)], fill=ink)

    def quad(p0, p1, p2):
        return [P(*((1 - t) ** 2 * np.array(p0) + 2 * (1 - t) * t * np.array(p1) + t * t * np.array(p2))) for t in np.linspace(0, 1, 40)]

    d.polygon(quad((60, 408), (258, 362), (452, 318)) + quad((452, 318), (258, 376), (60, 412)), fill=ink)
    x, y = P(256, 398)
    d.ellipse([x - 32 * k, y - 32 * k, x + 32 * k, y + 32 * k], fill=(61, 155, 255, ink[3]))
    return m.resize((max(1, w // 8), max(1, h // 8)), Image.LANCZOS)


def finish(c, mark):
    v = np.hypot((c.x - 0.5) * 1.25, c.y - 0.5)
    c.img *= (1 - 0.22 * smooth(0.45, 0.95, v))[..., None]
    c.img += c.rng.normal(0, 0.0065, (c.h, c.w, 1)).astype(np.float32)  # fine grain: no banding on 8-bit panels
    out = Image.fromarray((np.clip(c.img, 0, 1) * 255 + 0.5).astype(np.uint8))
    if mark:
        size = max(12, int(c.s * (0.028 if c.tall else 0.026)))
        # phones: bottom centre, above the home bar; desktop: bottom right, above the taskbar
        cx, cy = (c.w * 0.5, c.h * 0.935) if c.tall else (c.w * 0.955, c.h * 0.9)
        x, y = int(cx - size * 0.63), int(cy - size / 2)
        under = np.asarray(out.crop((x, y, x + int(size * 1.3), y + size)), np.float32).mean() / 255
        ink = (23, 21, 15, 120) if under > 0.6 else (244, 243, 241, 120)
        logo = zima_mark(size, ink)
        out.paste(logo, (x, y), logo)
    return out


def render(job):
    name, fn, args, kind, out, scale, mark = job
    w, h = (int(v * scale) for v in SIZES[kind])
    c = Canvas(w, h, seed=zlib.crc32(name.encode()))
    fn(c, **args)
    path = Path(out) / kind / f"zima-{name}-{kind}.jpg"
    path.parent.mkdir(parents=True, exist_ok=True)
    finish(c, mark).save(path, quality=93, subsampling=0, optimize=True)
    return str(path)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True)
    ap.add_argument("--only", default="", help="comma-separated numbers, e.g. 07,12")
    ap.add_argument("--kind", choices=list(SIZES), help="only desktop or only mobile")
    ap.add_argument("--scale", type=float, default=1.0)
    ap.add_argument("--no-mark", action="store_true")
    a = ap.parse_args()
    only = {n.zfill(2) for n in a.only.split(",") if n}
    jobs = [(n, f, args, k, a.out, a.scale, not a.no_mark) for n, f, args in COLLECTION for k in SIZES if (not only or n[:2] in only) and (not a.kind or k == a.kind)]
    with Pool(4) as pool:
        for p in pool.imap(render, jobs):
            print(p, flush=True)


if __name__ == "__main__":
    main()
