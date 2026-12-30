//! Things that turn to the side of the screen, like a door half open: where each one stands, and drawing it there. Used
//! by the click on the wallpaper (`win32/aside.rs`, `unix/aside.rs`), for the open windows and the desktop icons.
//!
//! A panel turns around its outer edge. Its sides stay upright, so every screen column shows one column of the picture:
//! where it is read and how tall it is are worked out once per column, and the rows are then filled in parallel.
//! Pictures are premultiplied BGRA (`0xAARRGGBB`), rows from the top.
#![cfg_attr(target_os = "macos", allow(dead_code))]

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Area {
    pub fn w(self) -> f32 {
        self.r - self.l
    }
    pub fn h(self) -> f32 {
        self.b - self.t
    }
}

/// How far a panel turns once it stands at the side.
const TURN: f32 = 66.0;
/// At 100 %: the eye's distance, the room at the edge and between two panels, and how wide one looks at most.
const EYE: f32 = 900.0;
const GAP: f32 = 12.0;
const WINDOW_WIDTH: f32 = 205.0;
const ICONS_WIDTH: f32 = 150.0;

/// A panel in space: `w` × `h`, turned by `angle` (radians) around its outer edge, which is at `edge`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub edge: f32,
    pub middle: f32,
    pub w: f32,
    pub h: f32,
    /// It stands on the left side: its outer edge is the left one.
    pub left: bool,
    pub angle: f32,
    pub eye: f32,
}

impl Pose {
    pub fn flat(at: Area, left: bool, eye: f32) -> Pose {
        Pose { edge: if left { at.l } else { at.r }, middle: (at.t + at.b) / 2.0, w: at.w(), h: at.h(), left, angle: 0.0, eye }
    }

    pub fn between(self, to: Pose, p: f32) -> Pose {
        let mix = |a: f32, b: f32| a + (b - a) * p;
        Pose { edge: mix(self.edge, to.edge), middle: mix(self.middle, to.middle), w: mix(self.w, to.w), h: mix(self.h, to.h), left: self.left, angle: mix(self.angle, to.angle), eye: mix(self.eye, to.eye) }
    }

    /// How much smaller the panel looks `d` px in from its outer edge.
    fn shrink(self, d: f32) -> f32 {
        self.eye / (self.eye + d * self.angle.sin())
    }

    /// How wide it looks.
    pub fn width(self) -> f32 {
        self.w - self.w * (1.0 - self.angle.cos()) * self.shrink(self.w)
    }

    /// `x` px in from the outer edge on the screen: how far in on the panel. The eye is in front of its inner edge.
    fn along(self, x: f32) -> f32 {
        let (s, c) = self.angle.sin_cos();
        x * self.eye / (c * self.eye + (self.w - x) * s)
    }

    /// The screen it covers.
    pub fn bounds(self) -> Area {
        let (w, h) = (self.width(), self.h / 2.0);
        let (l, r) = if self.left { (self.edge, self.edge + w) } else { (self.edge - w, self.edge) };
        Area { l, t: self.middle - h, r, b: self.middle + h }
    }
}

/// Where everything stands: the windows (front to back), then the groups of desktop icons, next to each other. The icons take the left side for
/// themselves when they are there; otherwise each window goes to its own side, those in the middle taking turns.
pub fn stand(windows: &[Area], icons: &[Area], free: Area, scale: f32) -> (Vec<(Pose, Pose)>, Vec<(Pose, Pose)>) {
    let sides: Vec<bool> = if !icons.is_empty() { vec![false; windows.len()] } else { own_sides(windows, free) };
    let turned = |at: Area, left: bool, middle: f32, tallest: f32, widest: f32| {
        let one = |k: f32| Pose {
            edge: if left { free.l + GAP * scale } else { free.r - GAP * scale },
            middle,
            w: at.w() * k,
            h: at.h() * k,
            left,
            angle: TURN.to_radians(),
            eye: EYE * scale,
        };
        let mut k = (tallest / at.h()).min(1.0);
        // How wide it looks grows a little less than its size: a few steps get there.
        for _ in 0..8 {
            k *= (widest / one(k).width()).min(1.0);
        }
        // Whole on the screen, also the first and the last of many.
        let (mut end, half) = (one(k), at.h() * k / 2.0 + GAP * scale / 2.0);
        end.middle = middle.min(free.b - half).max(free.t + half);
        (Pose::flat(at, left, EYE * scale), end)
    };
    let mut seen = [0usize; 2];
    let of = [sides.iter().filter(|l| !**l).count(), sides.iter().filter(|l| **l).count()];
    let windows = windows
        .iter()
        .zip(&sides)
        .map(|(at, &left)| {
            let (i, n) = (seen[left as usize] as f32, of[left as usize] as f32);
            seen[left as usize] += 1;
            let room = free.h() / n;
            // Many on one side: they overlap a little rather than get too small to tell apart.
            let tallest = (room - GAP * scale).clamp(free.h() * 0.16, free.h() * 0.42);
            turned(*at, left, free.t + room * (i + 0.5), tallest, WINDOW_WIDTH * scale)
        })
        .collect();
    let (mut taken, widest) = (0.0, ICONS_WIDTH * scale * 2.0 / (icons.len() + 1) as f32);
    let icons = icons
        .iter()
        .map(|at| {
            let (home, mut end) = turned(*at, true, (at.t + at.b) / 2.0, free.h() - 2.0 * GAP * scale, widest);
            end.edge += taken;
            taken += end.width() + GAP * scale;
            (home, end)
        })
        .collect();
    (windows, icons)
}

/// Those whose middle is on the left half go left; the ones in the middle (maximized) take turns.
fn own_sides(windows: &[Area], free: Area) -> Vec<bool> {
    let (middle, slack) = ((free.l + free.r) / 2.0, free.w() * 0.02);
    let mut next = true;
    windows
        .iter()
        .map(|w| {
            let off = (w.l + w.r) / 2.0 - middle;
            if off.abs() > slack {
                return off < 0.0;
            }
            next = !next;
            !next
        })
        .collect()
}

struct Level {
    w: usize,
    h: usize,
    px: Vec<u32>,
}

/// A picture and its smaller copies, so a turned one stays smooth.
pub struct Picture {
    levels: Vec<Level>,
}

impl Picture {
    pub fn new(w: usize, h: usize, px: Vec<u32>) -> Option<Picture> {
        if w == 0 || h == 0 || px.len() != w * h {
            return None;
        }
        let mut levels = vec![Level { w, h, px }];
        while let Some(next) = levels.last().filter(|l| l.w >= 16 && l.h >= 16).map(half) {
            levels.push(next);
        }
        Some(Picture { levels })
    }

    /// An opaque picture of a window, with round corners.
    pub fn of_window(w: usize, h: usize, mut px: Vec<u32>, radius: f32) -> Option<Picture> {
        if px.len() != w * h {
            return None;
        }
        round_corners(&mut px, w, h, radius);
        Picture::new(w, h, px)
    }

    /// The pane of glass the icons stand on.
    pub fn glass(w: usize, h: usize, radius: f32, line: f32) -> Option<Picture> {
        let mut px = vec![0x2929_2929u32; w * h]; // white at 16 %
        let inside = |x: f32, y: f32, by: f32| {
            let r = (radius - by).max(0.0);
            let dx = (r + by - x).max(x - (w as f32 - r - by)).max(0.0);
            let dy = (r + by - y).max(y - (h as f32 - r - by)).max(0.0);
            (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
        };
        let edge = (radius + line).ceil() as usize;
        for y in 0..h {
            for x in 0..w {
                if y < edge || y + edge >= h || x < edge || x + edge >= w {
                    let at = (x as f32 + 0.5, y as f32 + 0.5);
                    let (out, inner) = (inside(at.0, at.1, 0.0), inside(at.0, at.1, line));
                    px[y * w + x] = scale_px(0xFFFF_FFFF, (((0.42 + (0.16 - 0.42) * inner) * out) * 256.0) as u32);
                }
            }
        }
        Picture::new(w, h, px)
    }
}

fn round_corners(px: &mut [u32], w: usize, h: usize, radius: f32) {
    let n = (radius.ceil() as usize).min(w / 2).min(h / 2);
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (radius - x as f32 - 0.5, radius - y as f32 - 0.5);
            let k = ((radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) * 256.0) as u32;
            for (cx, cy) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] {
                px[cy * w + cx] = scale_px(px[cy * w + cx], k);
            }
        }
    }
}

/// Icons on their own: their picture, and where it was (left, top, width, height).
pub type Lifted = (Vec<u32>, (usize, usize, usize, usize));

/// The desktop pictured twice, with and without its icons: the icons alone, one picture for each group that stands
/// apart. Empty when there are none, or when the wallpaper itself changed in between.
pub fn lift(with: &[u32], without: &[u32], w: usize, h: usize, room: usize) -> Vec<Lifted> {
    if with.len() != w * h || without.len() != w * h {
        return Vec::new();
    }
    let differ = |i: usize| (0..3).map(|c| ((with[i] >> (c * 8)) & 0xFF).abs_diff((without[i] >> (c * 8)) & 0xFF)).max().unwrap_or(0);
    // Softly: the shadow of a name and an icon's own edge are mixed with the wallpaper.
    groups(w, h, room, |i| differ(i) > 12, |i| scale_px(with[i] | 0xFF00_0000, (differ(i).saturating_sub(2) * 10).min(256)))
}

/// The same for a desktop drawn on a transparent window: its icons are alone already.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn lift_clear(px: &[u32], w: usize, h: usize, room: usize) -> Vec<Lifted> {
    if px.len() != w * h { Vec::new() } else { groups(w, h, room, |i| px[i] >> 24 > 12, |i| px[i]) }
}

/// Splits what is `there` where nothing is for a wide stretch: one icon far from the others would make them all tiny.
fn groups(w: usize, h: usize, room: usize, there: impl Fn(usize) -> bool, px: impl Fn(usize) -> u32) -> Vec<Lifted> {
    let mut n = 0;
    let mut spans = vec![(h, 0usize); w]; // top and bottom of each column
    for i in (0..w * h).filter(|i| there(*i)) {
        let (s, y) = (&mut spans[i % w], i / w);
        *s = (s.0.min(y), s.1.max(y + 1));
        n += 1;
    }
    if n * 2 > w * h {
        return Vec::new();
    }
    let used: Vec<usize> = (0..w).filter(|x| spans[*x].1 > 0).collect();
    let Some((&first, &last)) = used.first().zip(used.last()) else { return Vec::new() };
    // Three groups at most, apart where they are the farthest.
    let mut gaps: Vec<(usize, usize)> = used.windows(2).map(|p| (p[0] + 1, p[1])).filter(|g| g.1 - g.0 > room * 8).collect();
    gaps.sort_by_key(|g| std::cmp::Reverse(g.1 - g.0));
    gaps.truncate(2);
    gaps.sort();
    let starts = std::iter::once(first).chain(gaps.iter().map(|g| g.1));
    let ends = gaps.iter().map(|g| g.0).chain([last + 1]);
    starts
        .zip(ends)
        .map(|(l, r)| {
            let (t, b) = spans[l..r].iter().filter(|s| s.1 > 0).fold((h, 0), |a, s| (a.0.min(s.0), a.1.max(s.1)));
            let (l, t, r, b) = (l.saturating_sub(room), t.saturating_sub(room), (r + room).min(w), (b + room).min(h));
            ((t..b).flat_map(|y| (l..r).map(move |x| y * w + x)).map(&px).collect(), (l, t, r - l, b - t))
        })
        .collect()
}

fn half(l: &Level) -> Level {
    let (w, h) = (l.w / 2, l.h / 2);
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        let (a, b) = (&l.px[2 * y * l.w..][..l.w], &l.px[(2 * y + 1) * l.w..][..l.w]);
        for x in 0..w {
            let q = [a[2 * x], a[2 * x + 1], b[2 * x], b[2 * x + 1]];
            let lo: u32 = q.iter().map(|p| p & 0x00FF_00FF).sum();
            let hi: u32 = q.iter().map(|p| (p >> 8) & 0x00FF_00FF).sum();
            px.push(((lo >> 2) & 0x00FF_00FF) | (((hi >> 2) & 0x00FF_00FF) << 8));
        }
    }
    Level { w, h, px }
}

/// `p * k / 256` on every channel.
#[inline]
fn scale_px(p: u32, k: u32) -> u32 {
    let lo = ((p & 0x00FF_00FF) * k) >> 8;
    let hi = ((p >> 8) & 0x00FF_00FF) * k;
    (lo & 0x00FF_00FF) | (hi & 0xFF00_FF00)
}

#[inline]
fn mix(a: u32, b: u32, f: u32) -> u32 {
    let g = 256 - f;
    let lo = ((a & 0x00FF_00FF) * g + (b & 0x00FF_00FF) * f) >> 8;
    let hi = ((a >> 8) & 0x00FF_00FF) * g + ((b >> 8) & 0x00FF_00FF) * f;
    (lo & 0x00FF_00FF) | (hi & 0xFF00_FF00)
}

/// What to draw into: `w` px a row, its first pixel at `at` on the screen.
pub struct Canvas<'a> {
    pub px: &'a mut [u32],
    pub w: usize,
    pub at: (f32, f32),
}

impl Canvas<'_> {
    fn h(&self) -> usize {
        self.px.len() / self.w.max(1)
    }

    /// The part of it `area` covers: left, top, right, bottom in its own px, with a px of room for soft edges.
    pub fn part(&self, area: Area) -> (usize, usize, usize, usize) {
        let to = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
        (to(area.l - self.at.0 - 1.0, self.w), to(area.t - self.at.1 - 1.0, self.h()), to((area.r - self.at.0).ceil() + 1.0, self.w), to((area.b - self.at.1).ceil() + 1.0, self.h()))
    }

    pub fn clear(&mut self, (l, t, r, b): (usize, usize, usize, usize)) {
        if l < r {
            for y in t..b {
                self.px[y * self.w + l..y * self.w + r].fill(0);
            }
        }
    }

    /// Draws `picture` over what is there, `opacity` from 0 to 1.
    pub fn draw(&mut self, picture: &Picture, pose: Pose, opacity: f32) {
        struct Column {
            level: usize,
            x0: usize,
            x1: usize,
            fx: u32,
            top: f32,
            bottom: f32,
            /// Source rows per screen row.
            step: f32,
            cover: f32,
        }
        let opacity = opacity.clamp(0.0, 1.0);
        let (l, t, r, b) = self.part(pose.bounds());
        if l >= r || t >= b || opacity <= 0.0 || pose.w < 1.0 || pose.h < 1.0 {
            return;
        }
        let (base, width) = (&picture.levels[0], pose.width());
        let columns: Vec<Option<Column>> = (l..r)
            .map(|x| {
                let on_screen = x as f32 + self.at.0;
                let from = if pose.left { on_screen - pose.edge } else { pose.edge - on_screen - 1.0 };
                let cover = (from + 1.0).min(width) - from.max(0.0);
                if cover <= 0.0 {
                    return None;
                }
                let d = pose.along((from + 0.5).clamp(0.0, width)).clamp(0.0, pose.w);
                let tall = pose.h * pose.shrink(d);
                let slope = (pose.along((from + 1.0).min(width)) - pose.along(from.max(0.0))) / cover.max(1e-3);
                let squeeze = ((slope * base.w as f32 / pose.w) * (base.h as f32 / tall)).sqrt();
                let level = (squeeze.max(1.0).log2().round() as usize).min(picture.levels.len() - 1);
                let lv = &picture.levels[level];
                let u = if pose.left { d / pose.w } else { 1.0 - d / pose.w };
                let sx = (u * lv.w as f32 - 0.5).clamp(0.0, (lv.w - 1) as f32);
                let x0 = sx as usize;
                let top = pose.middle - tall / 2.0 - self.at.1;
                Some(Column { level, x0, x1: (x0 + 1).min(lv.w - 1), fx: ((sx - x0 as f32) * 256.0).round() as u32, top, bottom: top + tall, step: lv.h as f32 / tall, cover: cover * opacity })
            })
            .collect();
        let row = |y: usize, line: &mut [u32]| {
            let y = y as f32;
            for (c, out) in columns.iter().zip(&mut line[l..r]) {
                let Some(c) = c else { continue };
                let cover = ((y + 1.0).min(c.bottom) - y.max(c.top)) * c.cover;
                if cover <= 0.0 {
                    continue;
                }
                let lv = &picture.levels[c.level];
                let sy = ((y + 0.5 - c.top) * c.step - 0.5).clamp(0.0, (lv.h - 1) as f32);
                let y0 = sy as usize;
                let fy = ((sy - y0 as f32) * 256.0).round() as u32;
                let (r0, r1) = (y0 * lv.w, (y0 + 1).min(lv.h - 1) * lv.w);
                let px = mix(mix(lv.px[r0 + c.x0], lv.px[r0 + c.x1], c.fx), mix(lv.px[r1 + c.x0], lv.px[r1 + c.x1], c.fx), fy);
                let k = (cover.min(1.0) * 256.0).round() as u32;
                let px = if k >= 256 { px } else { scale_px(px, k) };
                let a = px >> 24;
                *out = if a == 255 { px } else { px + scale_px(*out, 256 - a - (a >> 7)) };
            }
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).clamp(1, 8)).min((b - t) * (r - l) / 100_000).max(1);
        let w = self.w;
        let band = &mut self.px[t * w..b * w];
        if threads == 1 {
            return band.chunks_exact_mut(w).enumerate().for_each(|(i, line)| row(t + i, line));
        }
        let per = (b - t).div_ceil(threads);
        std::thread::scope(|s| {
            for (k, chunk) in band.chunks_mut(per * w).enumerate() {
                let row = &row;
                s.spawn(move || chunk.chunks_exact_mut(w).enumerate().for_each(|(i, line)| row(t + k * per + i, line)));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: Area = Area { l: 0.0, t: 0.0, r: 1920.0, b: 1040.0 };
    fn at(l: f32, t: f32, r: f32, b: f32) -> Area {
        Area { l, t, r, b }
    }

    #[test]
    fn each_window_goes_to_its_own_side_and_maximized_ones_take_turns() {
        let (a, b) = (at(100.0, 50.0, 900.0, 700.0), at(1000.0, 50.0, 1800.0, 700.0));
        assert_eq!(own_sides(&[a, FREE, b, FREE, FREE], FREE), [true, true, false, false, true]);
        // The icons keep the left side for themselves.
        assert!(stand(&[a, FREE], &[at(0.0, 0.0, 200.0, 500.0)], FREE, 1.0).0.iter().all(|(_, to)| !to.left));
    }

    #[test]
    fn a_turn_starts_as_the_window_and_ends_at_the_side() {
        for n in 1..=9 {
            let windows: Vec<Area> = (0..n).map(|i| at(60.0 * i as f32, 30.0, 60.0 * i as f32 + 900.0, 730.0)).chain([FREE]).collect();
            for scale in [1.0, 1.5] {
                let (all, icons) = stand(&windows, &[at(10.0, 4.0, 190.0, 900.0), at(1700.0, 300.0, 1800.0, 400.0)], FREE, scale);
                for ((from, to), home) in all.iter().zip(&windows) {
                    assert_eq!(from.bounds(), *home);
                    let end = to.bounds();
                    assert!(end.w() > 20.0 && end.w() <= WINDOW_WIDTH * scale + 1.0, "{end:?}");
                    assert!(end.l > FREE.l && end.r < FREE.r && end.t >= 0.0 && end.b <= FREE.b, "{end:?}");
                }
                let (from, to) = icons[0];
                assert!(icons[1].1.bounds().l > to.bounds().r && icons[1].1.bounds().r < 330.0 * scale, "the far group stands beside the first");
                assert_eq!(from.bounds(), at(10.0, 4.0, 190.0, 900.0));
                assert!(to.left && to.bounds().l > 0.0 && to.bounds().r < 200.0 && to.bounds().b < FREE.b);
            }
        }
    }

    #[test]
    fn the_inner_edge_looks_smaller_and_columns_keep_their_order() {
        let (_, to) = stand(&[at(1000.0, 0.0, 1800.0, 600.0)], &[], FREE, 1.0).0[0];
        assert!(to.shrink(to.w) < 0.9 && to.shrink(0.0) == 1.0);
        let w = to.width();
        assert!((to.along(0.0)).abs() < 0.01 && (to.along(w) - to.w).abs() < 0.5);
        assert!((1..100).all(|i| to.along(w * i as f32 / 100.0) > to.along(w * (i - 1) as f32 / 100.0)));
    }

    #[test]
    fn a_flat_panel_is_the_picture_itself() {
        let (w, h) = (40, 30);
        let px: Vec<u32> = (0..w * h).map(|i| 0xFF00_0000 | (i as u32 * 7919) & 0x00FF_FFFF).collect();
        let picture = Picture::new(w, h, px.clone()).unwrap();
        for left in [true, false] {
            let mut out = vec![0; 60 * 50];
            let mut canvas = Canvas { px: &mut out, w: 60, at: (100.0, 200.0) };
            canvas.draw(&picture, Pose::flat(at(110.0, 205.0, 150.0, 235.0), left, 900.0), 1.0);
            for y in 0..50 {
                for x in 0..60 {
                    let inside = (10..50).contains(&x) && (5..35).contains(&y);
                    assert_eq!(out[y * 60 + x], if inside { px[(y - 5) * w + x - 10] } else { 0 }, "{x},{y}");
                }
            }
        }
    }

    #[test]
    fn a_panel_partly_or_wholly_off_the_canvas_is_cut() {
        let picture = Picture::new(64, 64, vec![0xFFFF_FFFF; 64 * 64]).unwrap();
        let mut out = vec![0; 100 * 100];
        for x in [-500.0, -32.0, 80.0, 400.0] {
            Canvas { px: &mut out, w: 100, at: (0.0, 0.0) }.draw(&picture, Pose::flat(at(x, x, x + 64.0, x + 64.0), true, 900.0), 0.5);
        }
        assert_eq!((out[0] >> 24, out[99 * 100 + 99] >> 24, out[50 * 100 + 50]), (127, 127, 0));
    }

    #[test]
    fn icons_are_lifted_off_the_wallpaper() {
        let (w, h) = (100, 80);
        let wall: Vec<u32> = (0..w * h).map(|i| 0xFF20_4060 + (i % 9) as u32).collect();
        let mut with = wall.clone();
        for y in 20..30 {
            with[y * w + 10..y * w + 25].fill(0xFFFF_FFFF);
        }
        let all = lift(&with, &wall, w, h, 4);
        let (px, place) = &all[0];
        assert_eq!(all.len(), 1);
        assert_eq!(*place, (6, 16, 23, 18));
        assert_eq!((px[0], px[8 * 23 + 8]), (0, 0xFFFF_FFFF));
        assert!(lift(&wall, &wall, w, h, 4).is_empty(), "no icons");
        assert!(lift(&vec![0xFFFF_FFFF; w * h], &wall, w, h, 4).is_empty(), "another wallpaper");
        // One icon far to the right of the others is a group of its own.
        with[50 * w + 80..50 * w + 90].fill(0xFFFF_FFFF);
        assert_eq!(lift(&with, &wall, w, h, 4).iter().map(|g| g.1).collect::<Vec<_>>(), [(6, 16, 23, 18), (76, 46, 18, 9)]);
    }

    /// `ZIMA_TILT_OUT=<folder> cargo test --lib tilt_picture -- --ignored`: what it looks like, and how long a frame takes.
    #[test]
    #[ignore = "writes a picture"]
    fn tilt_picture() {
        let out = std::path::PathBuf::from(std::env::var("ZIMA_TILT_OUT").unwrap());
        let read = |name: &str| {
            let i = image::open(out.join(name)).unwrap().to_rgba8();
            (i.width() as usize, i.height() as usize, i.pixels().map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]])).collect::<Vec<u32>>())
        };
        let (w, h, wall) = read("wall.png");
        let (_, _, with) = read("with.png");
        let free = at(0.0, 0.0, w as f32, h as f32);
        let homes = [at(200.0, 100.0, 1100.0, 662.0), at(500.0, 60.0, 1220.0, 510.0)];
        let shots: Vec<Picture> = ["a.png", "b.png"].iter().map(|n| read(n)).map(|(w, h, px)| Picture::of_window(w, h, px, 8.0).unwrap()).collect();
        let (px, (l, t, iw, ih)) = lift(&with, &wall, w, h, 10).remove(0);
        let (icons, glass) = (Picture::new(iw, ih, px).unwrap(), Picture::glass(iw, ih, 18.0, 1.5).unwrap());
        let (windows, turned) = stand(&homes, &[at(l as f32, t as f32, (l + iw) as f32, (t + ih) as f32)], free, 1.0);
        for (i, p) in [0.0, 0.35, 0.7, 1.0].into_iter().enumerate() {
            let mut px = wall.clone();
            let mut canvas = Canvas { px: &mut px, w, at: (0.0, 0.0) };
            let start = std::time::Instant::now();
            let (from, to) = turned[0];
            canvas.draw(&glass, from.between(to, p), p * 0.7);
            canvas.draw(&icons, from.between(to, p), 1.0 - 0.3 * p);
            for (shot, (from, to)) in shots.iter().zip(&windows).rev() {
                canvas.draw(shot, from.between(*to, p), 1.0 - 0.3 * p);
            }
            println!("{p}: {:?}", start.elapsed());
            let rgba = px.iter().flat_map(|p| { let [a, r, g, b] = p.to_be_bytes(); [r, g, b, a] }).collect();
            image::RgbaImage::from_raw(w as u32, h as u32, rgba).unwrap().save(out.join(format!("tilt-{i}.png"))).unwrap();
        }
    }
}
