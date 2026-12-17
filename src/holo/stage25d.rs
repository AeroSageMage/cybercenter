//! Shared zero-allocation 2.5D holographic stage and VFX primitives atop `PixelFb`.
//! Built strictly from `fb.rs` raster primitives so all Tier-2 instruments achieve
//! flagship Year-3000 HOLOCORE visual depth at `<8 ms/frame` and Lizard `CCN <= 10`.
use super::{
    fb::{self, PixelFb},
    kitty::{self, GpuMode},
};
use std::f32::consts::{FRAC_PI_3, TAU};

/// Perspective-assisted 2.5D camera for fixed-angle isometric/axonometric chambers.
#[derive(Clone, Copy, Debug)]
pub struct OrthoCam25 {
    pub sin_y: f32,
    pub cos_y: f32,
    pub sin_p: f32,
    pub cos_p: f32,
    pub cx: f32,
    pub cy: f32,
    pub scale: f32,
    pub persp_d: f32,
}

impl OrthoCam25 {
    pub fn new(yaw: f32, pitch: f32, cx: f32, cy: f32, scale: f32, persp_d: f32) -> Self {
        let (sin_y, cos_y) = yaw.sin_cos();
        let (sin_p, cos_p) = pitch.sin_cos();
        Self {
            sin_y,
            cos_y,
            sin_p,
            cos_p,
            cx,
            cy,
            scale,
            persp_d: persp_d.max(1.5),
        }
    }

    /// Projects world `(x right, y up, z forward)` to `((sx, sy), depth_z, persp_q)`.
    #[inline]
    pub fn project(&self, p: (f32, f32, f32)) -> ((f32, f32), f32, f32) {
        let (x, y, z) = p;
        let rx = x * self.cos_y - z * self.sin_y;
        let rz = x * self.sin_y + z * self.cos_y;
        let ry = y * self.cos_p - rz * self.sin_p;
        let dz = y * self.sin_p + rz * self.cos_p;
        let denom = (self.persp_d - dz).max(0.45);
        let q = self.persp_d / denom;
        let sx = self.cx + rx * self.scale * q;
        let sy = self.cy - ry * self.scale * q;
        ((sx, sy), dz, q)
    }

    #[inline]
    pub fn depth_fade(&self, dz: f32, z_min: f32, z_max: f32) -> f32 {
        let span = (z_max - z_min).max(1e-3);
        let t = ((dz - z_min) / span).clamp(0.0, 1.0);
        0.35 + 0.65 * t
    }
}

#[inline]
pub fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let f = t.clamp(0.0, 1.0);
    let mix = |u: u8, v: u8| (f32::from(u) + (f32::from(v) - f32::from(u)) * f).round() as u8;
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])]
}

#[inline]
pub fn scale_rgb(rgb: [u8; 3], factor: f32) -> [u8; 3] {
    let f = factor.max(0.0);
    let mul = |u: u8| (f32::from(u) * f).clamp(0.0, 255.0).round() as u8;
    [mul(rgb[0]), mul(rgb[1]), mul(rgb[2])]
}

/// Quantizes animation tick cleanly: full cadence on local `KittyShm`, 3x throttled on `KittyDirect`.
#[inline]
pub fn anim_step(tick: u64, period: u64) -> u64 {
    let p = period.max(1);
    let step = if kitty::runtime_caps().mode == GpuMode::KittyDirect {
        (tick / 3) * 3
    } else {
        tick
    };
    step % p
}

#[inline]
pub fn anim_phase(tick: u64, period: u64) -> f32 {
    anim_step(tick, period) as f32 / period.max(1) as f32
}

/// Even-row holographic glass triangle fill (`alpha_u8` in `0..=256`).
pub fn fill_scan_tri(
    fb: &mut PixelFb,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    rgb: [u8; 3],
    alpha_u8: u32,
) {
    if alpha_u8 == 0 || fb.is_empty() {
        return;
    }
    let mut v = [a, b, c];
    v.sort_by(|p, q| p.1.total_cmp(&q.1));
    let (v0, v1, v2) = (v[0], v[1], v[2]);
    let y0 = (v0.1.ceil() as isize).max(0) as usize;
    let y1 = (v2.1.floor() as isize).min(fb.h as isize - 1);
    if y1 < y0 as isize {
        return;
    }
    let start = y0 + (y0 & 1);
    for y in (start..=y1 as usize).step_by(2) {
        let yf = y as f32 + 0.5;
        let x_long = edge_x(v0, v2, yf);
        let x_short = if yf < v1.1 {
            edge_x(v0, v1, yf)
        } else {
            edge_x(v1, v2, yf)
        };
        let (lo, hi) = if x_long <= x_short {
            (x_long, x_short)
        } else {
            (x_short, x_long)
        };
        let x0 = (lo.ceil() as isize).max(0) as usize;
        let x1 = ((hi.floor() as isize) + 1).clamp(0, fb.w as isize) as usize;
        if x1 > x0 {
            fb.blend_span_u8(y, x0, x1, rgb, alpha_u8.min(256));
        }
    }
}

#[inline]
fn edge_x(a: (f32, f32), b: (f32, f32), y: f32) -> f32 {
    let dy = b.1 - a.1;
    if dy.abs() < 1e-4 {
        a.0
    } else {
        a.0 + (b.0 - a.0) * ((y - a.1) / dy).clamp(0.0, 1.0)
    }
}

/// Even-row holographic glass quad fill.
pub fn fill_scan_quad(fb: &mut PixelFb, q: [(f32, f32); 4], rgb: [u8; 3], alpha_u8: u32) {
    fill_scan_tri(fb, q[0], q[1], q[2], rgb, alpha_u8);
    fill_scan_tri(fb, q[0], q[2], q[3], rgb, alpha_u8);
}

/// Pixel-exact anti-aliased annular arc sector with subtle radial metallic shading and rim.
#[allow(clippy::too_many_arguments)]
pub fn draw_arc_band(
    fb: &mut PixelFb,
    center: (f32, f32),
    r_in: f32,
    r_out: f32,
    a0: f32,
    a1: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    let span = (a1 - a0).clamp(0.0, TAU);
    let invalid = span <= 1e-4 || r_out <= r_in || alpha <= 0.005 || fb.is_empty();
    if invalid {
        return;
    }
    let pad = if span > TAU - 0.02 {
        0.0
    } else {
        (1.4 / r_out).min(span * 0.16)
    };
    let (x0, x1, y0, y1) = arc_bounds(fb, center, r_out);
    for py in y0..y1 {
        let dy = py as f32 - center.1;
        for px in x0..x1 {
            let dx = px as f32 - center.0;
            let cov = arc_shade(dx, dy, r_in, r_out, a0, span, pad);
            if cov > 0.005 {
                fb.blend_over(px, py, rgb, cov * alpha);
            }
        }
    }
}

#[inline]
fn arc_bounds(fb: &PixelFb, center: (f32, f32), r_out: f32) -> (usize, usize, usize, usize) {
    let (cx, cy) = center;
    (
        (cx - r_out - 2.0).max(0.0) as usize,
        ((cx + r_out + 2.0) as usize).min(fb.w),
        (cy - r_out - 2.0).max(0.0) as usize,
        ((cy + r_out + 2.0) as usize).min(fb.h),
    )
}

#[inline]
fn arc_shade(dx: f32, dy: f32, r_in: f32, r_out: f32, a0: f32, span: f32, pad: f32) -> f32 {
    let dist = dx.hypot(dy);
    if dist < r_in - 1.2 || dist > r_out + 1.2 {
        return 0.0;
    }
    let rel = (dy.atan2(dx) - a0).rem_euclid(TAU);
    let cov = arc_cov(dist, r_in, r_out, rel, span, pad);
    if cov <= 0.01 {
        return 0.0;
    }
    let t = ((dist - r_in) / (r_out - r_in)).clamp(0.0, 1.0);
    let rim = if t > 0.90 { 1.0 } else { 0.64 + 0.32 * t };
    cov * rim
}

#[inline]
fn arc_cov(dist: f32, r_in: f32, r_out: f32, rel: f32, span: f32, pad: f32) -> f32 {
    let aa_r = (dist - r_in + 0.5)
        .clamp(0.0, 1.0)
        .min((r_out - dist + 0.5).clamp(0.0, 1.0));
    if span > TAU - 0.02 {
        return aa_r;
    }
    let aa_a = ((rel - pad) * dist + 0.5)
        .clamp(0.0, 1.0)
        .min(((span - pad - rel) * dist + 0.5).clamp(0.0, 1.0));
    aa_r * aa_a
}

/// 64-segment tilted 2.5D ellipse ring with optional dash pattern (`dash_every = 0` for solid).
#[allow(clippy::too_many_arguments)]
pub fn draw_ellipse_ring(
    fb: &mut PixelFb,
    center: (f32, f32),
    rx: f32,
    ry: f32,
    rgb: [u8; 3],
    hw: f32,
    alpha: f32,
    dash_every: usize,
) {
    if rx < 1.0 || ry < 1.0 {
        return;
    }
    const SEGS: usize = 64;
    let (cx, cy) = center;
    let mut prev = (cx + rx, cy);
    for i in 1..=SEGS {
        let a = TAU * i as f32 / SEGS as f32;
        let next = (cx + rx * a.cos(), cy + ry * a.sin());
        if dash_every == 0 || (i / dash_every).is_multiple_of(2) {
            let depth_a = alpha * (0.55 + 0.45 * (0.5 + 0.5 * a.sin()));
            fb.line_aa(prev, next, rgb, hw, 0.0, depth_a, false);
        }
        prev = next;
    }
}

/// Returns the 6 screen vertices of a regular hexagon centered at `center`.
pub fn hex_vertices(center: (f32, f32), radius: f32, rot: f32) -> [(f32, f32); 6] {
    let (cx, cy) = center;
    std::array::from_fn(|i| {
        let a = rot + i as f32 * FRAC_PI_3;
        (cx + radius * a.cos(), cy + radius * a.sin())
    })
}

/// Strokes a glowing hexagonal ring.
#[allow(clippy::too_many_arguments)]
pub fn draw_hex_ring(
    fb: &mut PixelFb,
    center: (f32, f32),
    radius: f32,
    rot: f32,
    rgb: [u8; 3],
    hw: f32,
    glow: f32,
    alpha: f32,
    add: bool,
) {
    let v = hex_vertices(center, radius, rot);
    for i in 0..6 {
        fb.line_aa(v[i], v[(i + 1) % 6], rgb, hw, glow, alpha, add);
    }
}

/// Fills a translucent holographic hexagonal glass cell using even-row scan shading.
pub fn fill_hex_glass(
    fb: &mut PixelFb,
    center: (f32, f32),
    radius: f32,
    rot: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    let v = hex_vertices(center, radius, rot);
    let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    for i in 0..6 {
        fill_scan_tri(fb, center, v[i], v[(i + 1) % 6], rgb, a);
    }
}

/// Draws a multi-segment luminous conduit with `count` animated energy beads moving along it.
#[allow(clippy::too_many_arguments)]
pub fn draw_conduit_pulse(
    fb: &mut PixelFb,
    pts: &[(f32, f32)],
    rgb: [u8; 3],
    core: [u8; 3],
    phase: f32,
    count: usize,
    hw: f32,
) {
    if pts.len() < 2 {
        return;
    }
    let mut total = 0.0f32;
    for seg in pts.windows(2) {
        fb.line_aa(seg[0], seg[1], rgb, hw, hw * 2.2, 0.72, true);
        total += (seg[1].0 - seg[0].0).hypot(seg[1].1 - seg[0].1);
    }
    if total < 1.0 || count == 0 {
        return;
    }
    for k in 0..count {
        let target = ((phase + k as f32 / count as f32).rem_euclid(1.0)) * total;
        if let Some((bx, by)) = sample_polyline(pts, target) {
            fb.dot_glow(bx, by, rgb, 1.4, 4.2, 0.9, true);
            fb.pixel_blip(bx, by, rgb, core, 1);
        }
    }
}

fn sample_polyline(pts: &[(f32, f32)], mut dist: f32) -> Option<(f32, f32)> {
    for seg in pts.windows(2) {
        let len = (seg[1].0 - seg[0].0).hypot(seg[1].1 - seg[0].1);
        if len >= 1e-3 && dist <= len {
            let f = (dist / len).clamp(0.0, 1.0);
            return Some((
                seg[0].0 + (seg[1].0 - seg[0].0) * f,
                seg[0].1 + (seg[1].1 - seg[0].1) * f,
            ));
        }
        dist -= len;
    }
    pts.last().copied()
}

/// Draws a tilted elliptical phosphor radar sweep wedge with quadratic trailing persistence.
#[allow(clippy::too_many_arguments)]
pub fn draw_sweep_wedge(
    fb: &mut PixelFb,
    center: (f32, f32),
    rx: f32,
    ry: f32,
    angle: f32,
    width: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    if rx < 4.0 || ry < 4.0 || width <= 0.01 || fb.is_empty() {
        return;
    }
    let (cx, cy) = center;
    const SLICES: usize = 12;
    for s in 0..SLICES {
        let t0 = s as f32 / SLICES as f32;
        let t1 = (s + 1) as f32 / SLICES as f32;
        let a0 = angle - width * (1.0 - t0);
        let a1 = angle - width * (1.0 - t1);
        let p0 = (cx + rx * a0.cos(), cy + ry * a0.sin());
        let p1 = (cx + rx * a1.cos(), cy + ry * a1.sin());
        let energy = ((t0 + t1) * 0.5).powi(2) * alpha;
        let a_u8 = (energy.clamp(0.0, 1.0) * 256.0) as u32;
        fill_scan_tri(fb, center, p0, p1, rgb, a_u8);
    }
    let tip = (cx + rx * angle.cos(), cy + ry * angle.sin());
    fb.line_aa(center, tip, rgb, 0.95, 3.0, 0.96, true);
}

/// Draws chamfered holographic chamber corner rails and calibrated edge ticks.
pub fn draw_chamber_frame(fb: &mut PixelFb, edge: [u8; 3], accent: [u8; 3]) {
    if fb.w < 16 || fb.h < 16 {
        return;
    }
    fb.draw_hud_ticks(edge);
    let w = (fb.w - 1) as f32;
    let h = (fb.h - 1) as f32;
    let c = (w.min(h) * 0.055).clamp(6.0, 18.0);
    for (a, b) in [
        ((1.0, c), (c, 1.0)),
        ((w - c, 1.0), (w - 1.0, c)),
        ((1.0, h - c), (c, h - 1.0)),
        ((w - c, h - 1.0), (w - 1.0, h - c)),
    ] {
        fb.line_aa(a, b, accent, 0.75, 1.6, 0.72, true);
    }
    for step in 1..4 {
        let y = (fb.h * step / 4).min(fb.h - 1);
        fb.blend_span_u8(y, 1, 5.min(fb.w), edge, 140);
        fb.blend_span_u8(y, fb.w.saturating_sub(5), fb.w - 1, edge, 140);
    }
}

/// Draws a crisp Bayer-dithered subtle vertical haze band (for chamber strata / depth).
pub fn fill_bayer_band(
    fb: &mut PixelFb,
    y0: usize,
    y1: usize,
    rgb: [u8; 3],
    density: f32,
    alpha_u8: u32,
) {
    let top = y0.min(fb.h);
    let bot = y1.min(fb.h);
    if top >= bot || density <= 0.01 || alpha_u8 == 0 {
        return;
    }
    for y in (top..bot).step_by(2) {
        for x in (0..fb.w).step_by(2) {
            if fb::bayer4(x >> 1, y >> 1) < density {
                fb.blend_block_u8(x, y, 2, rgb, alpha_u8);
            }
        }
    }
}

/// Auto-fitted perspective 2.5D stage bounding a canonical 3D world box inside target pixel margins.
#[derive(Clone, Copy, Debug)]
pub struct StageBox25 {
    pub cam: OrthoCam25,
    pub z_min: f32,
    pub z_max: f32,
}

impl StageBox25 {
    /// Fits the 8 corners of `bounds` into `[pad_l..w-pad_r, pad_t..h-pad_b]` using `OrthoCam25`.
    #[allow(clippy::too_many_arguments)]
    pub fn fit(
        yaw: f32,
        pitch: f32,
        persp_d: f32,
        bounds: Box3D,
        margins: [f32; 4],
        w: f32,
        h: f32,
    ) -> Self {
        let probe = OrthoCam25::new(yaw, pitch, 0.0, 0.0, 1.0, persp_d);
        let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut z_min, mut z_max) = (f32::INFINITY, f32::NEG_INFINITY);
        for c in bounds.corners() {
            let ((px, py), dz, _) = probe.project(c);
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
            z_min = z_min.min(dz);
            z_max = z_max.max(dz);
        }
        let avail_w = (w - margins[0] - margins[2]).max(8.0);
        let avail_h = (h - margins[1] - margins[3]).max(8.0);
        let span_x = (max_x - min_x).max(0.25);
        let span_y = (max_y - min_y).max(0.25);
        let scale = (avail_w / span_x).min(avail_h / span_y);
        let cx = margins[0] + avail_w * 0.5 - (min_x + max_x) * 0.5 * scale;
        let cy = margins[1] + avail_h * 0.5 - (min_y + max_y) * 0.5 * scale;
        Self {
            cam: OrthoCam25::new(yaw, pitch, cx, cy, scale, persp_d),
            z_min,
            z_max,
        }
    }

    #[inline]
    pub fn pt(&self, p: (f32, f32, f32)) -> ((f32, f32), f32) {
        let (xy, dz, _) = self.cam.project(p);
        (xy, dz)
    }

    #[inline]
    pub fn fade(&self, dz: f32) -> f32 {
        self.cam.depth_fade(dz, self.z_min, self.z_max)
    }
}

/// Axis-aligned 3D bounding box for architectural monoliths and stage fitting.
#[derive(Clone, Copy, Debug)]
pub struct Box3D {
    pub x0: f32,
    pub x1: f32,
    pub y0: f32,
    pub y1: f32,
    pub z0: f32,
    pub z1: f32,
}

impl Box3D {
    #[inline]
    pub const fn new(x0: f32, x1: f32, y0: f32, y1: f32, z0: f32, z1: f32) -> Self {
        Self {
            x0,
            x1,
            y0,
            y1,
            z0,
            z1,
        }
    }

    /// Returns the 8 vertices: `0..4` bottom `(y0)` and `4..8` top `(y1)`,
    /// ordered `(x0,z0), (x1,z0), (x1,z1), (x0,z1)`.
    #[inline]
    pub const fn corners(self) -> [(f32, f32, f32); 8] {
        [
            (self.x0, self.y0, self.z0),
            (self.x1, self.y0, self.z0),
            (self.x1, self.y0, self.z1),
            (self.x0, self.y0, self.z1),
            (self.x0, self.y1, self.z0),
            (self.x1, self.y1, self.z0),
            (self.x1, self.y1, self.z1),
            (self.x0, self.y1, self.z1),
        ]
    }
}

/// Zero-allocation analytic 3-face translucent holographic glass monolith (top + front + visible side).
#[allow(clippy::too_many_arguments)]
pub fn draw_glass_prism(
    fb: &mut PixelFb,
    stage: &StageBox25,
    b: Box3D,
    ink: [u8; 3],
    rim: [u8; 3],
    alpha_u8: u32,
    hollow: bool,
) {
    let raw = b.corners();
    let mut v = [(0.0f32, 0.0f32); 8];
    let mut dz_sum = 0.0f32;
    for i in 0..8 {
        let (xy, dz) = stage.pt(raw[i]);
        v[i] = xy;
        dz_sum += dz;
    }
    let fade = stage.fade(dz_sum * 0.125);
    let side_right = stage.cam.sin_y > 0.0;
    if !hollow && alpha_u8 > 0 {
        let side = if side_right {
            [v[1], v[2], v[6], v[5]]
        } else {
            [v[0], v[3], v[7], v[4]]
        };
        let front = [v[3], v[2], v[6], v[7]];
        let top = [v[4], v[5], v[6], v[7]];
        fill_scan_quad(fb, side, scale_rgb(ink, 0.62 * fade), alpha_u8);
        fill_scan_quad(fb, front, scale_rgb(ink, 0.82 * fade), alpha_u8);
        fill_scan_quad(fb, top, scale_rgb(ink, 1.0 * fade), alpha_u8);
    }
    draw_prism_edges(fb, &v, ink, rim, fade, side_right, hollow);
}

fn draw_prism_edges(
    fb: &mut PixelFb,
    v: &[(f32, f32); 8],
    ink: [u8; 3],
    rim: [u8; 3],
    fade: f32,
    side_right: bool,
    hollow: bool,
) {
    let back_edges: [(usize, usize); 3] = if side_right {
        [(0, 1), (0, 3), (0, 4)]
    } else {
        [(0, 1), (1, 2), (1, 5)]
    };
    let front_edges: [(usize, usize); 9] = if side_right {
        [
            (3, 2),
            (2, 1),
            (3, 7),
            (2, 6),
            (1, 5),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
        ]
    } else {
        [
            (3, 2),
            (0, 3),
            (0, 4),
            (3, 7),
            (2, 6),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
        ]
    };
    let back_alpha = if hollow { 0.36 } else { 0.22 } * fade;
    for (a, b) in back_edges {
        draw_edge_line(fb, v[a], v[b], ink, back_alpha, hollow);
    }
    let wire_alpha = if hollow { 0.82 } else { 0.90 } * fade;
    for (a, b) in front_edges {
        draw_edge_line(fb, v[a], v[b], ink, wire_alpha, hollow);
    }
    if !hollow {
        for (a, b) in [(4, 5), (5, 6), (6, 7), (7, 4)] {
            fb.line_aa(v[a], v[b], rim, 0.52, 0.0, 0.34 * fade, true);
        }
    }
}

#[inline]
fn draw_edge_line(
    fb: &mut PixelFb,
    a: (f32, f32),
    b: (f32, f32),
    rgb: [u8; 3],
    alpha: f32,
    dashed: bool,
) {
    if !dashed {
        fb.line_aa(a, b, rgb, 0.55, 0.0, alpha, false);
        return;
    }
    for k in (0..6).step_by(2) {
        let t0 = k as f32 / 6.0;
        let t1 = (k + 1) as f32 / 6.0;
        let p0 = (a.0 + (b.0 - a.0) * t0, a.1 + (b.1 - a.1) * t0);
        let p1 = (a.0 + (b.0 - a.0) * t1, a.1 + (b.1 - a.1) * t1);
        fb.line_aa(p0, p1, rgb, 0.55, 0.0, alpha, false);
    }
}

/// 32-segment 3D horizontal plane ring (floor plinths, shockwaves, flux collars) with depth fade.
#[allow(clippy::too_many_arguments)]
pub fn draw_plane_ring(
    fb: &mut PixelFb,
    stage: &StageBox25,
    center: (f32, f32, f32),
    rx: f32,
    rz: f32,
    rgb: [u8; 3],
    hw: f32,
    alpha: f32,
    dash_every: usize,
) {
    if rx <= 1e-4 || rz <= 1e-4 || alpha <= 0.005 {
        return;
    }
    let segs = 32usize;
    let mut prev = stage.pt((center.0 + rx, center.1, center.2));
    for i in 1..=segs {
        let ang = TAU * (i as f32) / (segs as f32);
        let cur = stage.pt((
            center.0 + rx * ang.cos(),
            center.1,
            center.2 + rz * ang.sin(),
        ));
        if dash_every == 0 || (i % dash_every) != 0 {
            let fade = stage.fade((prev.1 + cur.1) * 0.5);
            fb.line_aa(prev.0, cur.0, rgb, hw, 0.0, alpha * fade, true);
        }
        prev = cur;
    }
}

/// Depth-faded 3D perspective floor grid on plane `y`.
#[allow(clippy::too_many_arguments)]
pub fn draw_floor_grid(
    fb: &mut PixelFb,
    stage: &StageBox25,
    x_range: (f32, f32),
    z_range: (f32, f32),
    y: f32,
    nx: usize,
    nz: usize,
    rgb: [u8; 3],
    alpha: f32,
) {
    for ix in 0..=nx {
        let x = x_range.0 + (x_range.1 - x_range.0) * (ix as f32 / nx.max(1) as f32);
        let a = stage.pt((x, y, z_range.0));
        let b = stage.pt((x, y, z_range.1));
        let fade = stage.fade((a.1 + b.1) * 0.5);
        fb.line_aa(a.0, b.0, rgb, 0.50, 0.0, alpha * fade, false);
    }
    for iz in 0..=nz {
        let z = z_range.0 + (z_range.1 - z_range.0) * (iz as f32 / nz.max(1) as f32);
        let a = stage.pt((x_range.0, y, z));
        let b = stage.pt((x_range.1, y, z));
        let fade = stage.fade((a.1 + b.1) * 0.5);
        fb.line_aa(a.0, b.0, rgb, 0.50, 0.0, alpha * fade, false);
    }
}

/// Dashed vertical drop-pillar from a floating 3D point down to `floor_y` with a floor shadow ring.
pub fn draw_drop_pillar(
    fb: &mut PixelFb,
    stage: &StageBox25,
    top: (f32, f32, f32),
    floor_y: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    let a = stage.pt(top);
    let b = stage.pt((top.0, floor_y, top.2));
    let fade = stage.fade((a.1 + b.1) * 0.5);
    draw_edge_line(fb, a.0, b.0, rgb, alpha * fade, true);
    draw_plane_ring(
        fb,
        stage,
        (top.0, floor_y, top.2),
        0.09,
        0.09,
        rgb,
        0.55,
        alpha * 0.7,
        0,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_box_and_glass_prism_render_for_both_yaw_signs() {
        let bounds = Box3D::new(-1.2, 1.2, -0.6, 0.8, -1.0, 1.0);
        let prism = Box3D::new(-0.3, 0.3, -0.6, 0.5, -0.25, 0.25);
        for yaw in [-0.42f32, 0.42f32] {
            let stage = StageBox25::fit(yaw, 0.38, 9.0, bounds, [16.0; 4], 240.0, 180.0);
            for c in bounds.corners() {
                let ((x, y), _) = stage.pt(c);
                assert!((14.0..=226.0).contains(&x), "x={x} out of bounds");
                assert!((14.0..=166.0).contains(&y), "y={y} out of bounds");
            }
            let mut solid = PixelFb::default();
            solid.resize_fill_bg(240, 180, [8, 16, 18]);
            draw_floor_grid(
                &mut solid,
                &stage,
                (-1.2, 1.2),
                (-1.0, 1.0),
                -0.6,
                6,
                6,
                [54, 86, 77],
                0.5,
            );
            draw_drop_pillar(
                &mut solid,
                &stage,
                (0.6, 0.4, 0.2),
                -0.6,
                [87, 210, 181],
                0.8,
            );
            draw_glass_prism(
                &mut solid,
                &stage,
                prism,
                [164, 248, 177],
                [235, 255, 245],
                88,
                false,
            );
            let mut hollow = PixelFb::default();
            hollow.resize_fill_bg(240, 180, [8, 16, 18]);
            draw_glass_prism(
                &mut hollow,
                &stage,
                prism,
                [164, 248, 177],
                [235, 255, 245],
                88,
                true,
            );
            assert_ne!(solid.rgba, hollow.rgba);
            // Verify visible side face (`-x` for yaw < 0, `+x` for yaw > 0) is scanline-filled.
            let sx = if yaw < 0.0 { prism.x0 } else { prism.x1 };
            let ((px, py), _) = stage.pt((sx, (prism.y0 + prism.y1) * 0.5, 0.0));
            let row = (py.round() as usize) & !1;
            let col = px.round() as usize;
            let idx = (row * solid.w + col) * 4;
            assert_ne!(
                &solid.rgba[idx..idx + 4],
                &[8, 16, 18, 255],
                "visible side face unfilled for yaw={yaw}"
            );
            assert!(
                hollow
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|&p| p != [8, 16, 18, 255])
            );
        }
    }

    #[test]
    fn camera_projection_is_finite_and_monotonic_in_depth() {
        let cam = OrthoCam25::new(-0.4, 0.45, 160.0, 90.0, 80.0, 4.0);
        let (near, dz_near, q_near) = cam.project((0.0, 0.0, 1.0));
        let (far, dz_far, q_far) = cam.project((0.0, 0.0, -1.0));
        assert!(near.0.is_finite() && near.1.is_finite());
        assert!(far.0.is_finite() && far.1.is_finite());
        assert!(dz_near > dz_far);
        assert!(q_near > q_far);
        assert!(cam.depth_fade(dz_near, -1.0, 1.0) > cam.depth_fade(dz_far, -1.0, 1.0));
    }

    #[test]
    fn primitives_render_non_blank_and_are_deterministic() {
        let mut a = PixelFb::default();
        let mut b = PixelFb::default();
        for fb in [&mut a, &mut b] {
            fb.resize_fill_bg(240, 160, [8, 16, 18]);
            draw_chamber_frame(fb, [54, 86, 77], [164, 248, 177]);
            fill_bayer_band(fb, 80, 140, [87, 210, 181], 0.35, 36);
            fill_hex_glass(fb, (60.0, 80.0), 28.0, 0.0, [87, 210, 181], 0.35);
            draw_hex_ring(
                fb,
                (60.0, 80.0),
                28.0,
                0.0,
                [164, 248, 177],
                1.0,
                2.0,
                0.9,
                true,
            );
            draw_arc_band(
                fb,
                (120.0, 80.0),
                18.0,
                30.0,
                -1.5,
                1.2,
                [164, 248, 177],
                0.9,
            );
            draw_ellipse_ring(fb, (180.0, 80.0), 34.0, 20.0, [87, 210, 181], 0.7, 0.8, 2);
            draw_sweep_wedge(
                fb,
                (180.0, 80.0),
                34.0,
                20.0,
                0.8,
                0.65,
                [164, 248, 177],
                0.4,
            );
            draw_conduit_pulse(
                fb,
                &[(60.0, 80.0), (120.0, 50.0), (180.0, 80.0)],
                [164, 248, 177],
                [255, 255, 255],
                0.35,
                2,
                0.9,
            );
        }
        assert_eq!(a.rgba, b.rgba);
        assert!(
            a.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|&p| p != [8, 16, 18, 255])
        );
    }
}
