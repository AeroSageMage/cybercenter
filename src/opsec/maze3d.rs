//! First-person worm pursuit. Rays and sprites share camera-forward depth.
use super::{BattlePhase, BattleSnap, OpsecColors, lerp_rgb, sim};
use crate::{
    holo::fb::{PixelFb, blend_px_add, blend_px_over},
    scenes::SceneState,
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::cell::RefCell;

const SIZE: usize = 16;
type Point = (f32, f32);
type Grid = [[bool; SIZE]; SIZE];

struct Maze {
    seed: u64,
    open: Grid,
    route: [Point; 56],
}

impl Maze {
    fn new(seed: u64) -> Self {
        let mut open = [[false; SIZE]; SIZE];
        // Every odd room connects north or west towards (1,1). Extra
        // connections braid the tree without opening isolated pockets.
        for y in (1..15).step_by(2) {
            for x in (1..15).step_by(2) {
                let hash = sim::mix64(seed ^ (y * SIZE + x) as u64);
                open[y][x] = true;
                open[y][x - 1] = x > 1 && (y == 1 || hash & 7 <= 4);
                open[y - 1][x] = y > 1 && (x == 1 || hash & 7 >= 4);
            }
        }
        let mut route = [(0., 0.); 56];
        let mut index = 0;
        let (mut x, mut y) = (1_i32, 1_i32);
        for (tx, ty) in [
            (13, 1),
            (13, 7),
            (9, 7),
            (9, 13),
            (1, 13),
            (1, 9),
            (5, 9),
            (5, 5),
            (1, 5),
            (1, 1),
        ] {
            while (x, y) != (tx, ty) {
                open[y as usize][x as usize] = true;
                route[index] = (x as f32 + 0.5, y as f32 + 0.5);
                index += 1;
                x += (tx - x).signum();
                y += (ty - y).signum();
            }
        }
        debug_assert_eq!(index, route.len());
        Self { seed, open, route }
    }

    // A quadratic B-spline rounds each bend inside its open tile. Its
    // normalized derivative supplies continuous yaw across the loop seam.
    fn pose(&self, distance: f32) -> (Point, Point) {
        let n = self.route.len();
        let s = (distance + 0.5).rem_euclid(n as f32);
        let i = s as usize % n;
        let t = s.fract();
        let a = self.route[(i + n - 1) % n];
        let b = self.route[i];
        let c = self.route[(i + 1) % n];
        let u = 1.0 - t;
        let pos = (
            b.0 + 0.5 * (u * u * (a.0 - b.0) + t * t * (c.0 - b.0)),
            b.1 + 0.5 * (u * u * (a.1 - b.1) + t * t * (c.1 - b.1)),
        );
        let dx = u * (b.0 - a.0) + t * (c.0 - b.0);
        let dy = u * (b.1 - a.1) + t * (c.1 - b.1);
        let inv = (dx * dx + dy * dy).sqrt().recip();
        (pos, (dx * inv, dy * inv))
    }
}

thread_local! {
    static CACHE: RefCell<Option<Maze>> = const { RefCell::new(None) };
    static HITS: RefCell<Vec<ColHit>> = const { RefCell::new(Vec::new()) };
    static DEPTH: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

struct Axis {
    cell: usize,
    step: isize,
    next: f32,
    delta: f32,
}

impl Axis {
    fn new(p: f32, d: f32) -> Self {
        let delta = d.abs().max(1e-8).recip();
        let (step, gap) = if d < 0.0 {
            (-1, p.fract())
        } else {
            (1, 1.0 - p.fract())
        };
        Self {
            cell: p as usize,
            step,
            next: gap * delta,
            delta,
        }
    }

    fn advance(&mut self) -> f32 {
        self.cell = self.cell.wrapping_add_signed(self.step);
        let distance = self.next;
        self.next += self.delta;
        distance
    }
}

struct Hit {
    ray: Point,
    depth: f32,
    u: f32,
    side: bool,
    gate: bool,
}

fn cast(open: &Grid, pos: Point, ray: Point) -> Hit {
    let mut x = Axis::new(pos.0, ray.0);
    let mut y = Axis::new(pos.1, ray.1);
    // The closed outer border terminates every ray from the patrol path.
    loop {
        let side = y.next < x.next;
        let depth = if side { y.advance() } else { x.advance() };
        if !open[y.cell][x.cell] {
            let u = if side {
                pos.0 + ray.0 * depth
            } else {
                pos.1 + ray.1 * depth
            };
            return Hit {
                ray,
                depth,
                u: u.fract(),
                side,
                gate: (x.cell + 3 * y.cell).is_multiple_of(4),
            };
        }
    }
}

struct Camera {
    pos: Point,
    dir: Point,
    center: Point,
    focal: f32,
}

impl Camera {
    fn new(fb: &PixelFb, maze: &Maze, distance: f32) -> Self {
        let (pos, dir) = maze.pose(distance);
        let (w, h) = (fb.w as f32, fb.h as f32);
        Self {
            pos,
            dir,
            center: (w * 0.5, h * (0.5 + 0.014 * (distance * 4.0).sin())),
            focal: (w * 0.68).min(h * 1.4),
        }
    }

    fn ray(&self, x: f32) -> Point {
        let k = (x - self.center.0) / self.focal;
        (self.dir.0 - self.dir.1 * k, self.dir.1 + self.dir.0 * k)
    }

    fn project(&self, p: Point, height: f32, radius: f32) -> Option<Orb> {
        let (dx, dy) = (p.0 - self.pos.0, p.1 - self.pos.1);
        let z = dx * self.dir.0 + dy * self.dir.1;
        if z < 0.1 {
            return None;
        }
        let scale = self.focal / z;
        Some(Orb {
            x: self.center.0 + (dy * self.dir.0 - dx * self.dir.1) * scale,
            y: self.center.1 - height * scale,
            r: (radius * scale).max(0.6),
            z,
        })
    }
}

// Sample the repeating wall texture once. The dashed LED and plain
// sections share the same perspective coordinates and color ramp.
const fn wall_texture(trace: bool) -> [usize; 128] {
    let mut bands = [0; 128];
    let mut i = 0;
    while i < 128 {
        let edge = (i + 32) % 64;
        bands[i] = match (i, edge) {
            (107..=110, _) => 7,
            (104..=113, _) => 3,
            (75..=79, _) if trace => 7,
            (_, 31..=32) => 4,
            (_, 29..=34) => 2,
            _ => 0,
        };
        i += 1;
    }
    bands
}

const PANELS: [[usize; 128]; 2] = [wall_texture(false), wall_texture(true)];

struct Panel {
    ramp: [[u8; 3]; 8],
    bands: &'static [usize; 128],
}

impl Panel {
    fn new(hit: &Hit, cols: &OpsecColors, alarm: [u8; 3], pulse: f32) -> Self {
        let tint = if hit.side {
            cols.secondary
        } else {
            cols.primary
        };
        let fog = (if hit.side { 0.78 } else { 1.0 }) / (1.0 + hit.depth * 0.24);
        let seam = (hit.u - 0.5).abs();
        let gate = hit.gate && seam > 0.39;
        let strip = if gate {
            pulse
        } else if seam > 0.478 {
            0.86
        } else {
            0.0
        };
        let base = lerp_rgb(cols.bg, tint, fog * (0.09 + seam * 0.16));
        let light = if gate { alarm } else { tint };
        let ramp = std::array::from_fn(|i| lerp_rgb(base, light, fog * strip.max(i as f32 / 7.0)));
        let trace = (hit.u * 8.0).fract() < 0.46;
        Self {
            ramp,
            bands: &PANELS[usize::from(trace)],
        }
    }

    #[inline]
    fn shade(&self, v: f32) -> [u8; 3] {
        self.ramp[self.bands[((v * 256.0) as usize).min(127)]]
    }
}

struct ColHit {
    ray: Point,
    inv_height: f32,
    panel: Panel,
}

fn corridor(
    fb: &mut PixelFb,
    cam: &Camera,
    open: &Grid,
    depths: &mut [f32],
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    let step = if fb.w > 320 { 2 } else { 1 };
    let alarm = lerp_rgb(cols.warn, cols.danger, (snap.emergency * 2.2).min(1.0));
    let pulse = 0.77 + 0.23 * (snap.time * 7.0).sin();
    HITS.with_borrow_mut(|hits| {
        hits.clear();
        hits.reserve(fb.w.div_ceil(step));
        for (i, depth) in depths[..fb.w].chunks_mut(step).enumerate() {
            let ray = cam.ray((i * step) as f32 + step as f32 * 0.5);
            let hit = cast(open, cam.pos, ray);
            depth.fill(hit.depth);
            hits.push(ColHit {
                ray: hit.ray,
                inv_height: hit.depth / cam.focal,
                panel: Panel::new(&hit, cols, alarm, pulse),
            });
        }
        let stride = fb.w * 4;
        let horizon = (cam.center.1 / step as f32).round() as usize;
        crate::holo::pool::par_rows_mut(
            &mut fb.rgba[..fb.h * stride],
            stride,
            step,
            16,
            |y0, stripe| {
                for (i, block) in stripe.chunks_mut(step * stride).enumerate() {
                    let (first, second) = block.split_at_mut(stride);
                    paint_row(first, y0 / step + i, horizon, step, hits, cam, cols);
                    if !second.is_empty() {
                        second.copy_from_slice(first);
                    }
                }
            },
        );
    });
}

fn paint_row(
    row: &mut [u8],
    by: usize,
    horizon: usize,
    step: usize,
    hits: &[ColHit],
    cam: &Camera,
    cols: &OpsecColors,
) {
    // The longer half extends past the mirrored sample range on the other side.
    let upper = by < horizon;
    let dr = if upper {
        horizon - 1 - by
    } else {
        by - horizon
    };
    let dy = (dr as f32 + 0.5) * step as f32;
    let floor_depth = 0.5 * cam.focal / dy;
    // Keep enough guard bits to round like the original f32 division.
    let inv_floor_fog = f64::from(1.0 + floor_depth * 0.25).recip();
    let tint = if upper { cols.secondary } else { cols.primary };
    let scale = if upper { 0.62 } else { 1.0 };
    for (pixels, hit) in row.as_chunks_mut::<4>().0.chunks_mut(step).zip(hits) {
        let v = dy * hit.inv_height;
        let [r, g, b] = if v <= 0.5 {
            hit.panel.shade(v)
        } else {
            let x = (cam.pos.0 + hit.ray.0 * floor_depth).fract();
            let y = (cam.pos.1 + hit.ray.1 * floor_depth).fract();
            let edge = (x - 0.5).abs().max((y - 0.5).abs());
            let glow = (1.0 - (0.5 - edge) * 28.0).max(0.0);
            let light = (f64::from(0.035 + 0.70 * glow * glow) * inv_floor_fog) as f32;
            lerp_rgb(cols.bg, tint, light * scale)
        };
        pixels.fill([r, g, b, 255]);
    }
}

#[derive(Clone, Copy)]
struct Orb {
    x: f32,
    y: f32,
    r: f32,
    z: f32,
}

impl Orb {
    fn locked(self, depths: &[f32], h: usize) -> bool {
        self.x >= 0.0
            && self.x < depths.len() as f32
            && self.y >= 0.0
            && self.y < h as f32
            && self.z < depths[self.x as usize]
    }

    fn paint(self, fb: &mut PixelFb, depths: &[f32], head: bool, cols: &OpsecColors) {
        let span = self.r * 1.85;
        let left = (self.x - span) as usize;
        let right = ((self.x + span).ceil() as usize).min(fb.w);
        let top = (self.y - span) as usize;
        let bottom = ((self.y + span).ceil() as usize).min(fb.h);
        if left >= right || top >= bottom {
            return;
        }
        let stride = fb.w * 4;
        let rows = &mut fb.rgba[top * stride..bottom * stride];
        let inv = self.r.recip();
        let paint = |rel_y: usize, stripe: &mut [u8]| {
            for (i, row) in stripe.chunks_exact_mut(stride).enumerate() {
                let dy = ((top + rel_y + i) as f32 + 0.5 - self.y) * inv;
                let pixels = &mut row.as_chunks_mut::<4>().0[left..right];
                for (offset, (px, &wall)) in pixels.iter_mut().zip(&depths[left..right]).enumerate()
                {
                    if self.z < wall {
                        let dx = ((left + offset) as f32 + 0.5 - self.x) * inv;
                        orb_pixel(px, (dx, dy), head, cols);
                    }
                }
            }
        };
        if bottom - top >= 32 && right - left >= 32 {
            crate::holo::pool::par_rows_mut(rows, stride, 1, 16, paint);
        } else {
            paint(0, rows);
        }
    }
}

#[inline]
fn orb_pixel(px: &mut [u8; 4], (dx, dy): Point, head: bool, cols: &OpsecColors) {
    let d2 = dx * dx + dy * dy;
    let axis = dx
        .abs()
        .min(dy.abs())
        .min((dx.abs() - dy.abs()).abs() * 0.71);
    if head && (dx.abs() - 0.4).abs() < 0.18 && (dy + 0.16).abs() < 0.15 {
        let [r, g, b] = cols.white;
        *px = [r, g, b, 255];
    } else if d2 < 1.0 || (head && d2 + axis * 13.0 < 2.9) {
        let shine = (1.0 - (dx + 0.28) * (dx + 0.28) - (dy + 0.32) * (dy + 0.32)).max(0.0);
        let rgb = lerp_rgb(cols.danger, cols.danger_hot, shine * shine);
        // Fixed 0.98 opacity truncates to 250/256 in PixelFb::blend_over.
        blend_px_over(px, rgb, 250);
    } else {
        let glow = (1.0 - d2 * 0.3).max(0.0);
        let energy = glow * glow;
        if energy > 0.002 {
            blend_px_add(px, cols.danger, (energy * 256.0) as u32);
        }
    }
}

fn purge(fb: &mut PixelFb, head: Orb, snap: &BattleSnap, cols: &OpsecColors) {
    let target = (head.x, head.y);
    let power = snap.strike_pulse.max(snap.auto_pulse);
    for side in [0.09, 0.91] {
        let mount = (fb.w as f32 * side, fb.h as f32 * 0.97);
        fb.dot_glow(mount.0, mount.1, cols.patch, 2.0, 4.0, 0.9, true);
        fb.line_aa(mount, target, cols.patch, 1.0, 2.4, 0.58 * power, true);
        fb.line_aa(mount, target, cols.white, 0.48, 0.4, 0.94, true);
    }
    for i in 0..10 {
        let hash = sim::mix64(snap.seed ^ (snap.tick << 4) ^ i);
        let (s, c) = (sim::unit_f32(hash) * std::f32::consts::TAU).sin_cos();
        let r = (head.r + 3.0) * (0.8 + sim::unit_f32(hash >> 24));
        let p = (head.x + c * r, head.y + s * r);
        fb.line_aa(
            p,
            (p.0 + c * r * 0.3, p.1 + s * r * 0.3),
            cols.white,
            0.5,
            0.6,
            0.9,
            true,
        );
    }
}

fn worm(
    fb: &mut PixelFb,
    maze: &Maze,
    cam: &Camera,
    depths: &[f32],
    distance: f32,
    snap: &BattleSnap,
    cols: &OpsecColors,
) -> Point {
    let lead = distance + 2.05 + 0.55 * (snap.time * 2.5).sin();
    let mut blip = cam.pos;
    for i in (0..=10).rev() {
        let k = i as f32;
        let (p, d) = maze.pose(lead + k * 0.27);
        let (s, c) = (snap.time * 4.5 - k * 0.88).sin_cos();
        blip = (p.0 - d.1 * s * 0.23, p.1 + d.0 * s * 0.23);
        let radius = if i == 0 { 0.205 } else { 0.145 - k * 0.008 };
        let Some(orb) = cam.project(blip, 0.12 * c, radius) else {
            continue;
        };
        orb.paint(fb, depths, i == 0, cols);
        if i == 0 && orb.locked(depths, fb.h) {
            if snap.phase == BattlePhase::CounterSurge
                || snap.auto_pulse > 0.76
                || snap.strike_pulse > 0.05
            {
                purge(fb, orb, snap, cols);
            }
            fb.draw_target_reticle(
                orb.x,
                orb.y,
                cols.patch,
                cols.white,
                (orb.r * 1.65).max(5.0),
                true,
            );
        }
    }
    blip
}

fn minimap(
    fb: &mut PixelFb,
    open: &Grid,
    cam: &Camera,
    blip: Point,
    time: f32,
    cols: &OpsecColors,
) {
    if fb.w < 48 || fb.h < 24 {
        return;
    }
    let scale = (fb.w / 80).min(fb.h / 48).clamp(1, 7);
    let left = fb.w - SIZE * scale - 2;
    let unit = scale as f32;
    let map = |p: Point| (left as f32 + p.0 * unit, 2.0 + p.1 * unit);
    let wall = lerp_rgb(cols.bg, cols.secondary, 0.38);
    for (y, row) in open.iter().enumerate() {
        for (x, &floor) in row.iter().enumerate() {
            let tile = if floor { cols.bg } else { wall };
            fb.set_block(left + x * scale, 2 + y * scale, scale, tile);
        }
    }
    let hunter = map(cam.pos);
    for i in 0..=12 {
        let ray = cam.ray(cam.center.0 * i as f32 / 6.0);
        let len = cast(open, cam.pos, ray).depth.min(4.0);
        let end = map((cam.pos.0 + len * ray.0, cam.pos.1 + len * ray.1));
        let alpha = if matches!(i, 0 | 6 | 12) { 0.92 } else { 0.36 };
        fb.line_aa(hunter, end, cols.primary, 0.5, 0.0, alpha, true);
    }
    fb.dot_glow(hunter.0, hunter.1, cols.white, unit * 0.5, 0.5, 1.0, true);
    let (x, y) = map(blip);
    fb.dot_glow(x, y, cols.danger, unit * 0.7, 1.0, 1.0, false);
    fb.ring_aa(
        x,
        y,
        unit * (1.2 + 0.42 * (time * 6.0).sin()),
        cols.danger_hot,
        0.45,
        0.0,
        0.85,
        true,
    );
}

pub fn render(
    buf: &mut Buffer,
    body: Rect,
    state: &SceneState,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    super::present_pixel_view(buf, body, state, snap, cols, 2, |fb| {
        CACHE.with_borrow_mut(|cache| {
            if cache.as_ref().is_some_and(|m| m.seed != snap.seed) {
                *cache = None;
            }
            let maze = cache.get_or_insert_with(|| Maze::new(snap.seed));
            let distance = 1.5 + snap.time * 1.86;
            let cam = Camera::new(fb, maze, distance);
            DEPTH.with_borrow_mut(|depths| {
                depths.resize(fb.w, 0.0);
                corridor(fb, &cam, &maze.open, depths, snap, cols);
                let blip = worm(fb, maze, &cam, depths, distance, snap, cols);
                minimap(fb, &maze.open, &cam, blip, snap.time, cols);
            });
        });
    });
}

// Both pixel views use the same terminal fallback and scene fixture.
#[cfg(test)]
pub(super) fn check_frames(view: fn(&mut Buffer, Rect, &SceneState, &BattleSnap, &OpsecColors)) {
    let cols = OpsecColors::from_palette(crate::theme::pal());
    let snapshots = std::collections::BTreeMap::new();
    let frame = |area, ascii, seed, tick| {
        crate::holo::kitty::suppress_frame();
        let state = SceneState {
            tick,
            clock: 0,
            seed,
            rotation: 0,
            tracking: None,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            audio: None,
            signals: None,
            probe: None,
            observer: ("", 0.0, 0.0),
            demo: true,
            mesh: Default::default(),
            camera: Default::default(),
            scope_mode: Default::default(),
            plasma_mode: Default::default(),
            plasma_salt: 0,
            starfield_mode: Default::default(),
            starfield_salt: 0,
            matrix_mode: Default::default(),
            matrix_salt: 0,
            air_projection: Default::default(),
            opsec_ctrl: Default::default(),
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
            accent: crate::theme::MINT,
            ascii,
            reduced_color: false,
            reactive: false,
            snapshots: &snapshots,
        };
        let mut buf = Buffer::empty(area);
        let snap = sim::sample(seed, tick, true, state.opsec_ctrl);
        view(&mut buf, area, &state, &snap, &cols);
        buf
    };
    for (w, h) in [(1, 1), (8, 3), (80, 24), (160, 50)] {
        let area = Rect::new(2, 3, w, h);
        for ascii in [true, false] {
            let first = frame(area, ascii, 42, 15);
            let later = frame(area, ascii, 17, 145);
            assert_eq!(first, frame(area, ascii, 42, 15));
            assert!(
                first
                    .content
                    .iter()
                    .all(|cell| cell.symbol().is_ascii() == ascii)
            );
            if w >= 80 {
                assert_ne!(first, later);
                assert_ne!(first, frame(area, ascii, 42, 20));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[inline]
    fn grid_energy(cam: &Camera, ray: Point, depth: f32) -> f32 {
        let x = (cam.pos.0 + ray.0 * depth).fract();
        let y = (cam.pos.1 + ray.1 * depth).fract();
        let edge = (x - 0.5).abs().max((y - 0.5).abs());
        let glow = (1.0 - (0.5 - edge) * 28.0).max(0.0);
        (0.035 + 0.70 * glow * glow) / (1.0 + depth * 0.25)
    }

    fn paint_column(
        fb: &mut PixelFb,
        cam: &Camera,
        x: usize,
        step: usize,
        hit: &Hit,
        panel: &Panel,
        cols: &OpsecColors,
    ) {
        // Mirror samples around the bobbing horizon. The ceiling and floor
        // share one world-space intersection but have different phosphors.
        let horizon = (cam.center.1 / step as f32).round() as usize;
        let rows = fb.h.div_ceil(step);
        let inv_height = hit.depth / cam.focal;
        for row in 0..horizon.max(rows - horizon) {
            let dy = (row as f32 + 0.5) * step as f32;
            let v = dy * inv_height;
            let (upper, lower) = if v <= 0.5 {
                let wall = panel.shade(v);
                (wall, wall)
            } else {
                let light = grid_energy(cam, hit.ray, 0.5 * cam.focal / dy);
                (
                    lerp_rgb(cols.bg, cols.secondary, light * 0.62),
                    lerp_rgb(cols.bg, cols.primary, light),
                )
            };
            if row < horizon {
                fb.set_block(x, (horizon - 1 - row) * step, step, upper);
            }
            fb.set_block(x, (horizon + row) * step, step, lower);
        }
    }

    fn reference_corridor(
        fb: &mut PixelFb,
        cam: &Camera,
        open: &Grid,
        depths: &mut [f32],
        snap: &BattleSnap,
        cols: &OpsecColors,
    ) {
        let step = if fb.w > 320 { 2 } else { 1 };
        let alarm = lerp_rgb(cols.warn, cols.danger, (snap.emergency * 2.2).min(1.0));
        let pulse = 0.77 + 0.23 * (snap.time * 7.0).sin();
        for x in (0..fb.w).step_by(step) {
            let ray = cam.ray(x as f32 + step as f32 * 0.5);
            let hit = cast(open, cam.pos, ray);
            depths[x..(x + step).min(fb.w)].fill(hit.depth);
            let panel = Panel::new(&hit, cols, alarm, pulse);
            paint_column(fb, cam, x, step, &hit, &panel, cols);
        }
    }

    #[test]
    fn parallel_corridor_matches_serial_columns() {
        let maze = Maze::new(71);
        let snap = sim::sample(71, 120, true, Default::default());
        let cols = OpsecColors::from_palette(crate::theme::pal());
        for (w, h) in [(1, 1), (321, 1), (320, 139), (321, 181), (642, 240)] {
            let mut expected = PixelFb::default();
            let mut actual = PixelFb::default();
            for distance in [0.35, 1.15, 11.97] {
                expected.resize_clear(w, h);
                actual.resize_clear(w, h);
                let cam = Camera::new(&actual, &maze, distance);
                let mut depths = vec![0.0; w];
                let mut reference = vec![0.0; w];
                reference_corridor(
                    &mut expected,
                    &cam,
                    &maze.open,
                    &mut reference,
                    &snap,
                    &cols,
                );
                corridor(&mut actual, &cam, &maze.open, &mut depths, &snap, &cols);
                assert_eq!(depths, reference);
                assert!(actual.rgba == expected.rgba, "{w}x{h} at {distance}");
            }
        }
    }

    #[test]
    fn maze_is_connected_and_has_multiple_loops() {
        for seed in [0, 7, 99, u64::MAX] {
            let maze = Maze::new(seed);
            let mut reached = [[false; SIZE]; SIZE];
            let mut todo = vec![(1_usize, 1_usize)];
            let (mut cells, mut edges) = (0, 0);
            while let Some((x, y)) = todo.pop() {
                if reached[y][x] {
                    continue;
                }
                reached[y][x] = true;
                cells += 1;
                for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                    if maze.open[ny][nx] {
                        edges += 1;
                        todo.push((nx, ny));
                    }
                }
            }
            assert_eq!(reached, maze.open);
            assert!(edges / 2 > cells);
        }
    }

    #[test]
    fn full_patrol_stays_open_and_rays_are_finite() {
        let maze = Maze::new(71);
        let mut fb = PixelFb::default();
        fb.resize_clear(321, 180);
        for i in 0..maze.route.len() * 8 {
            let cam = Camera::new(&fb, &maze, i as f32 / 8.0);
            assert!(maze.open[cam.pos.1 as usize][cam.pos.0 as usize]);
            for x in [0.0, 80.0, 160.5, 240.0, 321.0] {
                let hit = cast(&maze.open, cam.pos, cam.ray(x));
                assert!(hit.depth.is_finite() && hit.depth > 0.0);
                assert!(hit.u.is_finite());
            }
        }
    }

    #[test]
    fn parallel_orb_matches_serial_pixels() {
        let cols = OpsecColors::from_palette(crate::theme::pal());
        let depths: [f32; 321] = std::array::from_fn(|x| if x % 7 == 0 { 1.0 } else { 3.0 });
        for (x, y, r, head) in [
            (166.3, 92.5, 41.1, true),
            (3.7, 156.1, 57.5, false),
            (318.5, 2.6, 26.7, true),
        ] {
            let orb = Orb { x, y, r, z: 2.0 };
            let mut actual = PixelFb::default();
            actual.resize_fill_bg(depths.len(), 181, [233, 52, 91]);
            let mut expected = actual.rgba.clone();
            let inv = r.recip();
            for (i, px) in expected.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (u, v) = (i % actual.w, i / actual.w);
                if orb.z < depths[u] {
                    let dx = (u as f32 + 0.5 - x) * inv;
                    let dy = (v as f32 + 0.5 - y) * inv;
                    orb_pixel(px, (dx, dy), head, &cols);
                }
            }
            orb.paint(&mut actual, &depths, head, &cols);
            assert!(actual.rgba == expected, "orb at ({x}, {y})");
        }
    }

    #[test]
    fn wall_clips_head_and_glow_per_column() {
        let mut fb = PixelFb::default();
        fb.resize_clear(16, 16);
        let mut depths = [3.0; 16];
        depths[..8].fill(1.0);
        let orb = Orb {
            x: 7.5,
            y: 8.0,
            r: 4.0,
            z: 2.0,
        };
        assert!(!orb.locked(&depths, fb.h));
        orb.paint(
            &mut fb,
            &depths,
            true,
            &OpsecColors::from_palette(crate::theme::pal()),
        );
        let (rows, remainder) = fb.rgba.as_chunks::<64>();
        assert!(remainder.is_empty());
        assert!(rows.iter().all(|row| row[..32].iter().all(|b| *b == 0)));
        assert!(fb.rgba.iter().any(|b| *b != 0));
    }

    #[test]
    fn hidpi_step_two_corridor_worm_and_minimap_render_cleanly() {
        let maze = Maze::new(71);
        let mut fb = PixelFb::default();
        fb.resize_clear(321, 181);
        let snap = sim::sample(71, 120, true, Default::default());
        let cols = OpsecColors::from_palette(crate::theme::pal());
        let cam = Camera::new(&fb, &maze, 3.25);
        let mut depths = vec![0.0_f32; fb.w];
        corridor(&mut fb, &cam, &maze.open, &mut depths, &snap, &cols);
        let blip = worm(&mut fb, &maze, &cam, &depths, 3.25, &snap, &cols);
        minimap(&mut fb, &maze.open, &cam, blip, snap.time, &cols);
        assert!(depths.iter().all(|d| d.is_finite() && *d > 0.0));
        assert!(fb.rgba.iter().any(|&b| b != 0));
    }

    #[test]
    fn terminal_sizes_ascii_and_repeatability() {
        check_frames(render);
    }
}
