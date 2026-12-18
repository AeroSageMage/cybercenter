//! THE GIBSON HOLOGRAPHIC MAINFRAME CORE & LAYERED FIREWALL DATA-CAGE.
//!
//! Translucent Year-3000 holographic vector cyberspace siege: a depth-sorted 3D ring of
//! 14 glass data-monolith blade-stacks encircling a hollow luminous data-well, wrapped in
//! 4 concentric geodesic firewall energy envelopes (`PERIM`, `DMZ`, `RING0`, `VAULT`),
//! besieged by 8 orbital intrusion reticles firing curved 3D Bezier laser tendrils, and
//! defended by autonomous white-hat ICE interceptors and a hyper-luminance EMP purge column.
use super::{BattlePhase, BattleSnap, OpsecColors, lerp_rgb, sim};
use crate::{holo::fb::PixelFb, scenes::SceneState, theme};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use std::f32::consts::{PI, TAU};

const RAIL_W: u16 = 25;
const LAYER_NAMES: [&str; 4] = ["PERIM", "DMZ", "RING0", "VAULT"];
const BLADES: usize = 14;
const SEGMENTS: usize = 12;
const EMITTERS: usize = 8;
const FILAMENTS: usize = 10;
const COMBAT_EVENTS: [&str; 8] = [
    "> BLK SYN.FLOOD",
    "> EMP PURGE +22%",
    "> HIT PERIM CAGE!",
    "> ICE NODE LOCK",
    "> DROP BOTNET C2",
    "> PATCH RING-0",
    "> TRACE BREACH!",
    "> PURGE PAYLOAD",
];
const BLADE_TOPS: [f32; BLADES] = [
    0.84, 0.60, 0.74, 0.54, 0.88, 0.66, 0.80, 0.52, 0.86, 0.62, 0.76, 0.56, 0.82, 0.68,
];

#[derive(Clone, Copy)]
struct LayerSpec {
    radius: f32,
    half_h: f32,
    spin: f32,
    band_y: f32,
}

const LAYERS: [LayerSpec; 4] = [
    LayerSpec {
        radius: 1.44,
        half_h: 0.27,
        spin: 0.11,
        band_y: -0.04,
    },
    LayerSpec {
        radius: 1.14,
        half_h: 0.39,
        spin: -0.15,
        band_y: -0.02,
    },
    LayerSpec {
        radius: 0.86,
        half_h: 0.51,
        spin: 0.20,
        band_y: 0.0,
    },
    LayerSpec {
        radius: 0.62,
        half_h: 0.63,
        spin: -0.26,
        band_y: 0.02,
    },
];

type P2 = (f32, f32);
type P3 = (f32, f32, f32);
type Rgb = [u8; 3];

#[derive(Clone, Copy)]
struct Proj {
    xy: P2,
    z: f32,
    persp: f32,
}

#[derive(Clone, Copy)]
struct Cam {
    sin_y: f32,
    cos_y: f32,
    sin_p: f32,
    cos_p: f32,
    cx: f32,
    cy: f32,
    scale: f32,
    unit: f32,
    hi_res: bool,
    low_boost: f32,
}

impl Cam {
    fn new(fb: &PixelFb, snap: &BattleSnap) -> Self {
        let seed_off = (snap.seed % 180) as f32 * 0.035;
        let yaw = snap.time * 0.23 + seed_off;
        let pitch = 0.43 + 0.055 * (snap.time * 0.36).sin();
        let (sin_y, cos_y) = yaw.sin_cos();
        let (sin_p, cos_p) = pitch.sin_cos();
        let shake = if snap.glitch > 0.25 {
            let h = sim::mix64(snap.seed ^ (snap.tick.wrapping_mul(0x9e37)));
            let sx = (sim::unit_f32(h) - 0.5) * snap.glitch * 4.0;
            let sy = (sim::unit_f32(h >> 24) - 0.5) * snap.glitch * 2.2;
            (sx, sy)
        } else {
            (0.0, 0.0)
        };
        let w = fb.w as f32;
        let h = fb.h as f32;
        let scale = (w * 0.224).min(h * 0.362);
        let unit = (w.min(h) * 0.0082).clamp(0.55, 4.4);
        let hi_res = fb.w >= 180 && fb.h >= 110;
        Self {
            sin_y,
            cos_y,
            sin_p,
            cos_p,
            cx: w * 0.5 + shake.0,
            cy: h * 0.495 + shake.1,
            scale,
            unit,
            hi_res,
            low_boost: if hi_res { 1.0 } else { 1.44 },
        }
    }

    #[inline(always)]
    fn view(&self, (x, y, z): P3) -> P3 {
        let rx = x * self.cos_y - z * self.sin_y;
        let rz0 = x * self.sin_y + z * self.cos_y;
        let ry = y * self.cos_p - rz0 * self.sin_p;
        let rz = rz0 * self.cos_p + y * self.sin_p;
        (rx, ry, rz)
    }

    #[inline(always)]
    fn project(&self, p: P3) -> Proj {
        let (rx, ry, rz) = self.view(p);
        let persp = 4.9 / (4.9 - rz).max(1.3);
        let k = persp * self.scale;
        Proj {
            xy: (self.cx + rx * k, self.cy - ry * k),
            z: rz,
            persp,
        }
    }

    #[inline(always)]
    fn depth_fade(&self, z: f32) -> f32 {
        ((z + 2.2) / 4.4).clamp(0.30, 1.0)
    }
}

#[inline(always)]
fn add3(a: P3, b: P3) -> P3 {
    (a.0 + b.0, a.1 + b.1, a.2 + b.2)
}

#[inline(always)]
fn scale3(a: P3, s: f32) -> P3 {
    (a.0 * s, a.1 * s, a.2 * s)
}

#[inline(always)]
fn lerp3(a: P3, b: P3, t: f32) -> P3 {
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

#[inline(always)]
fn quad_bezier3(a: P3, c: P3, b: P3, t: f32) -> P3 {
    let u = 1.0 - t;
    let w0 = u * u;
    let w1 = 2.0 * u * t;
    let w2 = t * t;
    (
        a.0 * w0 + c.0 * w1 + b.0 * w2,
        a.1 * w0 + c.1 * w1 + b.1 * w2,
        a.2 * w0 + c.2 * w1 + b.2 * w2,
    )
}

#[inline(always)]
fn cyl(r: f32, ang: f32, y: f32) -> P3 {
    radial(r, ang.sin_cos(), y)
}

#[inline]
fn radial(r: f32, (s, c): P2, y: f32) -> P3 {
    (r * c, y, r * s)
}

// Rotating rings must add the phase before sin_cos to preserve f32 rounding.
pub(super) fn spinning_ring<const N: usize>(phase: f32) -> [P2; N] {
    let angles = const {
        let mut out = [0.0; N];
        let mut k = 0;
        while k < N {
            out[k] = TAU * k as f32 / N as f32;
            k += 1;
        }
        out
    };
    angles.map(|a| (phase + a).sin_cos())
}

#[inline(always)]
fn cross2(a: P2, b: P2, c: P2) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

#[inline(always)]
fn along2(a: P2, b: P2, t: f32) -> P2 {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

#[inline(always)]
fn scan_short_x(v0: P2, v1: P2, v2: P2, py: f32) -> f32 {
    if py < v1.1 && (v1.1 - v0.1) > 0.25 {
        v0.0 + (v1.0 - v0.0) * ((py - v0.1) / (v1.1 - v0.1)).clamp(0.0, 1.0)
    } else if (v2.1 - v1.1) > 0.25 {
        v1.0 + (v2.0 - v1.0) * ((py - v1.1) / (v2.1 - v1.1)).clamp(0.0, 1.0)
    } else {
        v1.0
    }
}

/// Even-row holographic scanline triangle fill (halves fill bandwidth & matches Geo-Relief glass).
fn fill_scan_tri(fb: &mut PixelFb, a: P2, b: P2, c: P2, rgb: Rgb, al: u32) {
    let mut pts = [a, b, c];
    if pts[0].1 > pts[1].1 {
        pts.swap(0, 1);
    }
    if pts[1].1 > pts[2].1 {
        pts.swap(1, 2);
    }
    if pts[0].1 > pts[1].1 {
        pts.swap(0, 1);
    }
    let [v0, v1, v2] = pts;
    let total_dy = v2.1 - v0.1;
    if total_dy < 0.25 {
        return;
    }
    let y0 = ((v0.1.ceil().max(0.0) as usize) + 1) & !1;
    let y1 = (v2.1.floor().max(0.0) as usize + 1).min(fb.h);
    let inv_total = total_dy.recip();
    for y in (y0..y1).step_by(2) {
        let py = y as f32 + 0.5;
        let xa = v0.0 + (v2.0 - v0.0) * ((py - v0.1) * inv_total).clamp(0.0, 1.0);
        let xb = scan_short_x(v0, v1, v2, py);
        let lo = xa.min(xb).ceil().max(0.0) as usize;
        let hi = xa.max(xb).floor().max(0.0) as usize + 1;
        // Thin, nearly vertical facets frequently cover no pixel centers.
        if lo < hi {
            fb.blend_span_u8(y, lo, hi, rgb, al);
        }
    }
}

pub fn render(
    buf: &mut Buffer,
    body: Rect,
    state: &SceneState,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    if body.is_empty() {
        return;
    }
    let wide = body.width >= 76 && body.height >= 14;
    let rail_w = if wide { RAIL_W } else { 0 };
    let canvas = Rect::new(body.x, body.y, body.width - rail_w, body.height);
    // Gibson renders its own 3D EMP purge shockwaves and localized holographic scanline flicker.
    let post = BattleSnap {
        strike_pulse: 0.0,
        glitch: 0.0,
        ..*snap
    };
    super::present_pixel_view(buf, canvas, state, &post, cols, 1, |fb| {
        draw_gibson(fb, snap, cols);
    });
    if wide {
        let rail = Rect::new(canvas.right(), body.y, RAIL_W, body.height);
        draw_tactical_rail(buf, rail, snap, cols, state.ascii, state.reduced_color);
    }
}

#[derive(Clone, Copy)]
struct Tendril {
    start: P3,
    ctrl: P3,
    end: P3,
    azimuth: f32,
    layer: usize,
    active: bool,
    probing: bool,
}

struct Gibson<'a> {
    fb: &'a mut PixelFb,
    snap: &'a BattleSnap,
    cols: &'a OpsecColors,
    cam: Cam,
    edge: Rgb,
    glass: Rgb,
    emp: f32,
    emp_prog: f32,
    emp_r: f32,
    patch_y: Option<f32>,
}

#[derive(Clone, Copy)]
struct Facet {
    a0: f32,
    a1: f32,
    mid: P2,
    depth: f32,
}

type Firewall = [[Facet; SEGMENTS]; LAYERS.len()];

fn firewall_geometry(cam: &Cam, time: f32) -> Firewall {
    let step = TAU / SEGMENTS as f32;
    std::array::from_fn(|layer| {
        let spec = LAYERS[layer];
        let base = time * spec.spin + layer as f32 * 0.52;
        std::array::from_fn(|k| {
            let a0 = base + k as f32 * step;
            // Preserve the original rounding of the far edge at each seam.
            let a1 = a0 + step;
            let mid = ((a0 + a1) * 0.5).sin_cos();
            let depth = cam.view(radial(spec.radius, mid, spec.band_y)).2;
            Facet { a0, a1, mid, depth }
        })
    })
}

fn compute_emp(snap: &BattleSnap) -> (f32, f32, f32) {
    let surge = if snap.phase == BattlePhase::CounterSurge {
        (1.0 - snap.phase_t * 0.70).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let emp = snap.strike_pulse.max(surge);
    let prog = if snap.strike_pulse > surge {
        (1.0 - snap.strike_pulse) * 0.85 + 0.15
    } else if snap.phase == BattlePhase::CounterSurge {
        snap.phase_t
    } else {
        0.0
    };
    let radius = 0.28 + prog * 2.15;
    (emp, prog, radius)
}

fn draw_gibson(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    if fb.w < 8 || fb.h < 8 {
        return;
    }
    let mut g = Gibson::new(fb, snap, cols);
    g.datum_field();
    let firewall = firewall_geometry(&g.cam, snap.time);
    g.firewall_hemisphere(&firewall, false);
    let blades = g.sorted_blades();
    g.monolith_ring(&blades, false);
    g.central_well();
    g.monolith_ring(&blades, true);
    g.firewall_hemisphere(&firewall, true);
    let tendrils = g.build_tendrils();
    g.draw_intrusion_siege(&tendrils);
    g.draw_ice_defense(&tendrils);
    g.draw_phase_fx();
    g.apply_local_glitch();
    g.fb.draw_hud_ticks(g.edge);
}

impl<'a> Gibson<'a> {
    fn new(fb: &'a mut PixelFb, snap: &'a BattleSnap, cols: &'a OpsecColors) -> Self {
        let cam = Cam::new(fb, snap);
        let (emp, emp_prog, emp_r) = compute_emp(snap);
        let patch_y = if snap.phase == BattlePhase::Patched {
            Some(-0.84 + snap.phase_t * 1.76)
        } else {
            None
        };
        Gibson {
            edge: lerp_rgb(cols.grid, cols.primary, 0.46),
            glass: lerp_rgb(cols.secondary, cols.primary, 0.34),
            emp,
            emp_prog,
            emp_r,
            patch_y,
            fb,
            snap,
            cols,
            cam,
        }
    }

    fn hairline(&mut self, a: P2, b: P2, rgb: Rgb, alpha: f32, add: bool) {
        let a_eff = (alpha * self.cam.low_boost).min(1.0);
        self.fb.line_aa(a, b, rgb, 0.52, 0.0, a_eff, add);
    }

    fn beam(&mut self, a: P2, b: P2, rgb: Rgb, hw: f32, glow: f32, alpha: f32) {
        let a_eff = (alpha * self.cam.low_boost).min(1.0);
        self.fb.line_aa(a, b, rgb, hw, glow, a_eff, true);
    }

    fn holo_quad(&mut self, q: [P2; 4], rgb: Rgb, alpha: f32) {
        if !self.cam.hi_res {
            self.fb.fill_quad_over(q, rgb, alpha);
            return;
        }
        let al = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if al == 0 {
            return;
        }
        fill_scan_tri(self.fb, q[0], q[1], q[2], rgb, al);
        fill_scan_tri(self.fb, q[0], q[2], q[3], rgb, al);
    }

    fn ring3d(&mut self, r: f32, y: f32, circle: &[P2], rgb: Rgb, alpha: f32, add: bool) {
        let mut prev = self.cam.project(radial(r, circle[0], y));
        for &dir in &circle[1..] {
            let cur = self.cam.project(radial(r, dir, y));
            let fade = self.cam.depth_fade((prev.z + cur.z) * 0.5);
            self.hairline(prev.xy, cur.xy, rgb, alpha * fade, add);
            prev = cur;
        }
    }

    // -------------------------------------------------------------------------
    // 1. DEEP CYBERSPACE DATUM FIELD & POLAR RECON RADAR DECK
    // -------------------------------------------------------------------------

    fn datum_field(&mut self) {
        if self.cam.hi_res {
            self.datum_crosshairs();
        }
        let deck_y = -0.84;
        let circle: &[P2] = if self.cam.hi_res {
            unit_circle!(52)
        } else {
            unit_circle!(26)
        };
        for (i, &r) in [0.74_f32, 1.14, 1.54, 1.94].iter().enumerate() {
            let col = if i == 3 {
                self.edge
            } else {
                self.cols.secondary
            };
            let alpha = if i == 3 { 0.32 } else { 0.22 };
            self.ring3d(r, deck_y, circle, col, alpha, true);
        }
        self.datum_spokes(deck_y);
        self.recon_scan_wedge(deck_y);
    }

    fn datum_crosshairs(&mut self) {
        let step = (self.fb.w / 11).clamp(46, 98);
        let x0 = (self.fb.w / 2) % step;
        let y0 = (self.fb.h / 2) % step;
        let col = self.edge;
        for y in (y0..self.fb.h).step_by(step) {
            for x in (x0..self.fb.w).step_by(step) {
                self.draw_cross_px(x, y, col);
            }
        }
    }

    fn draw_cross_px(&mut self, cx: usize, cy: usize, col: Rgb) {
        let a = (0.30 * 256.0) as u32;
        self.fb
            .blend_span_u8(cy, cx.saturating_sub(2), cx + 3, col, a);
        // The center receives both strokes.
        for y in cy.saturating_sub(2)..(cy + 3).min(self.fb.h) {
            self.fb.blend_over_u8(cx, y, col, a);
        }
    }

    fn datum_spokes(&mut self, y: f32) {
        let spin = self.snap.time * 0.04;
        for (k, dir) in spinning_ring::<24>(spin).into_iter().enumerate() {
            let inner = if k % 3 == 0 { 0.74 } else { 1.84 };
            let alpha = if k % 3 == 0 { 0.16 } else { 0.34 };
            let a = self.cam.project(radial(inner, dir, y));
            let b = self.cam.project(radial(1.94, dir, y));
            let fade = self.cam.depth_fade((a.z + b.z) * 0.5);
            self.hairline(a.xy, b.xy, self.edge, alpha * fade, true);
        }
    }

    fn recon_scan_wedge(&mut self, y: f32) {
        let (speed, col, base_a) = match self.snap.phase {
            BattlePhase::Recon => (0.92, self.cols.primary, 0.68),
            BattlePhase::Patched => (1.20, self.cols.patch, 0.60),
            BattlePhase::BreachSpike | BattlePhase::GlitchAlert => (2.10, self.cols.danger, 0.45),
            _ => (1.42, self.cols.secondary, 0.48),
        };
        let head = self.snap.time * speed;
        let center = self.cam.project((0.0, y, 0.0)).xy;
        let lead = self.cam.project(cyl(1.94, head, y)).xy;
        let mut prev_p = lead;
        for i in 1..=10 {
            let ang = head - i as f32 * 0.048;
            let cur_p = self.cam.project(cyl(1.94, ang, y)).xy;
            let frac = 1.0 - i as f32 / 10.0;
            self.fb
                .fill_tri_over(center, prev_p, cur_p, col, 0.065 * frac * frac);
            self.hairline(center, cur_p, col, base_a * frac * frac * 0.34, true);
            prev_p = cur_p;
        }
        self.hairline(center, lead, col, base_a, true);
    }

    // -------------------------------------------------------------------------
    // 2. TOWERING GIBSON HOLOGRAPHIC DATA-MONOLITH CORE
    // -------------------------------------------------------------------------

    fn sorted_blades(&self) -> [(usize, f32, P2); BLADES] {
        let dirs = spinning_ring::<BLADES>(self.snap.time * 0.18);
        let mut order = std::array::from_fn(|k| {
            let z = self.cam.view(radial(0.39, dirs[k], 0.0)).2;
            (k, z, dirs[k])
        });
        order.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
        order
    }

    fn monolith_ring(&mut self, blades: &[(usize, f32, P2); BLADES], front: bool) {
        for &(k, z, dir) in blades {
            if (z >= 0.0) == front {
                self.draw_monolith_blade(k, dir, z);
            }
        }
    }

    fn blade_damage(&self, k: usize) -> f32 {
        let inner_dmg = (1.0
            - (self.snap.firewall[2] * 0.50 + self.snap.firewall[3] * 0.50) / 100.0)
            .clamp(0.0, 1.0);
        let wave_slot = (k + self.snap.wave as usize) % 3;
        let siege_heat = if self.snap.phase.is_danger() {
            let pulse = 0.55 + 0.45 * (self.snap.time * 3.8 + k as f32 * 1.1).sin();
            if wave_slot == 0 {
                0.78 * pulse
            } else {
                0.42 * self.snap.emergency
            }
        } else {
            0.0
        };
        ((inner_dmg * 1.35 + siege_heat) * (1.0 - self.emp * 0.88)).clamp(0.0, 1.0)
    }

    fn blade_corners(&self, (s, c): P2, y_bot: f32, y_top: f32) -> ([Proj; 4], [Proj; 4]) {
        let (tx, tz) = (-s * 0.068, c * 0.068);
        let (ri, ro) = (0.33, 0.435);
        let ring = |y: f32| {
            [
                self.cam.project((ri * c - tx, y, ri * s - tz)),
                self.cam.project((ri * c + tx, y, ri * s + tz)),
                self.cam.project((ro * c + tx, y, ro * s + tz)),
                self.cam.project((ro * c - tx, y, ro * s - tz)),
            ]
        };
        (ring(y_bot), ring(y_top))
    }

    fn draw_monolith_blade(&mut self, k: usize, dir: P2, z: f32) {
        let y_bot = -0.78;
        let y_top = BLADE_TOPS[k];
        let (bot, top) = self.blade_corners(dir, y_bot, y_top);
        let fade = self.cam.depth_fade(z);
        let dmg = self.blade_damage(k);
        let verified = self.patch_y.is_some_and(|py| py > y_top - 0.10);
        let danger_mix = if dmg > 0.36 {
            ((dmg - 0.36) * 2.2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let base_col = if verified {
            self.cols.patch
        } else if danger_mix > 0.45 {
            self.cols.danger
        } else {
            self.glass
        };
        let rim_col = if verified {
            lerp_rgb(self.cols.patch, self.cols.white, 0.38)
        } else if self.emp > 0.2 {
            lerp_rgb(self.cols.primary, self.cols.patch, self.emp)
        } else if danger_mix > 0.45 {
            lerp_rgb(self.cols.danger, self.cols.danger_hot, danger_mix)
        } else {
            self.cols.primary
        };
        self.shade_blade_glass(&bot, &top, base_col, rim_col, fade);
        self.draw_blade_bars(k, &bot, &top, dmg, fade);
        self.draw_blade_edges(&bot, &top, rim_col, fade);
    }

    fn shade_blade_glass(
        &mut self,
        bot: &[Proj; 4],
        top: &[Proj; 4],
        fill: Rgb,
        rim: Rgb,
        fade: f32,
    ) {
        let boost = self.cam.low_boost;
        let outer_a = (0.125 * fade * boost).min(0.28);
        self.holo_quad([bot[3].xy, bot[2].xy, top[2].xy, top[3].xy], fill, outer_a);
        let left_side = [bot[0].xy, bot[3].xy, top[3].xy, top[0].xy];
        let right_side = [bot[2].xy, bot[1].xy, top[1].xy, top[2].xy];
        let side_a = (0.175 * fade * boost).min(0.34);
        if cross2(left_side[0], left_side[1], left_side[2]).abs()
            > cross2(right_side[0], right_side[1], right_side[2]).abs()
        {
            self.holo_quad(left_side, rim, side_a);
        } else {
            self.holo_quad(right_side, rim, side_a);
        }
        let cap_a = (0.20 * fade * boost).min(0.38);
        self.holo_quad([top[0].xy, top[1].xy, top[2].xy, top[3].xy], rim, cap_a);
    }

    fn draw_blade_bars(&mut self, k: usize, bot: &[Proj; 4], top: &[Proj; 4], dmg: f32, fade: f32) {
        let count = if self.cam.hi_res { 11 } else { 5 };
        let dir = if k.is_multiple_of(2) { 1.0 } else { -1.0 };
        let speed = 0.24 + (k % 3) as f32 * 0.08 + dmg * 0.42;
        let seed = self.snap.seed ^ (k as u64 * 0x517c);
        for b in 0..count {
            let v = (b as f32 / count as f32 + dir * self.snap.time * speed).rem_euclid(1.0);
            let y_world = -0.78 + v * (BLADE_TOPS[k] + 0.78);
            let h = sim::mix64(seed ^ (b as u64 * 17) ^ (self.snap.tick / 5));
            let u0 = 0.08 + sim::unit_f32(h) * 0.22;
            let u1 = (u0 + 0.34 + sim::unit_f32(h >> 20) * 0.46).min(0.92);
            let pl = along2(bot[3].xy, top[3].xy, v);
            let pr = along2(bot[2].xy, top[2].xy, v);
            let a = along2(pl, pr, u0);
            let c = along2(pl, pr, u1);
            let bar_col = self.bar_color(y_world, v, dmg);
            let alpha = (0.58 + 0.38 * fade) * fade;
            self.hairline(a, c, bar_col, alpha, true);
        }
    }

    fn bar_color(&self, y_world: f32, v: f32, dmg: f32) -> Rgb {
        if let Some(py) = self.patch_y {
            return if y_world <= py {
                self.cols.patch
            } else {
                self.cols.secondary
            };
        }
        if dmg > 0.26 && v > (1.0 - dmg * 1.15).max(0.08) {
            lerp_rgb(self.cols.danger, self.cols.danger_hot, v)
        } else if self.emp > 0.28 {
            lerp_rgb(self.cols.patch, self.cols.white, self.emp * 0.55)
        } else {
            lerp_rgb(self.cols.primary, self.cols.white, 0.38 * v)
        }
    }

    fn draw_blade_edges(&mut self, bot: &[Proj; 4], top: &[Proj; 4], rim: Rgb, fade: f32) {
        let a_edge = (0.36 + 0.56 * fade) * fade;
        let a_cap = (0.52 + 0.46 * fade) * fade;
        let hi = lerp_rgb(rim, self.cols.white, 0.44 * fade);
        for &idx in &[2usize, 3] {
            self.hairline(bot[idx].xy, top[idx].xy, rim, a_edge, true);
        }
        self.hairline(top[3].xy, top[2].xy, hi, a_cap, true);
        self.hairline(top[0].xy, top[3].xy, rim, a_cap * 0.74, true);
        self.hairline(top[1].xy, top[2].xy, rim, a_cap * 0.74, true);
        self.hairline(bot[3].xy, bot[2].xy, rim, a_edge * 0.65, true);
    }

    // -------------------------------------------------------------------------
    // 3. HOLLOW CENTRAL LUMINOUS DATA-WELL & EMP PURGE COLUMN
    // -------------------------------------------------------------------------

    fn central_well(&mut self) {
        let core_col = if self.emp > 0.15 {
            lerp_rgb(self.cols.primary, self.cols.patch, self.emp)
        } else if self.snap.emergency > 0.38 {
            lerp_rgb(
                self.cols.primary,
                self.cols.danger,
                self.snap.emergency * 0.7,
            )
        } else {
            self.cols.primary
        };
        let circle: &[P2] = if self.cam.hi_res {
            unit_circle!(36)
        } else {
            unit_circle!(18)
        };
        self.ring3d(0.28, -0.78, circle, core_col, 0.62, true);
        self.ring3d(0.16, -0.78, circle, self.cols.white, 0.44, true);
        self.ring3d(0.30, 0.88, circle, core_col, 0.54, true);
        let floor_c = self.cam.project((0.0, -0.78, 0.0));
        let u = self.cam.unit;
        self.fb.dot_glow(
            floor_c.xy.0,
            floor_c.xy.1,
            core_col,
            u * 1.4,
            u * 5.6,
            0.36 + 0.32 * self.emp,
            true,
        );
        self.draw_well_filaments(core_col);
        if self.emp > 0.02 {
            self.draw_emp_column();
        }
    }

    fn draw_well_filaments(&mut self, core_col: Rgb) {
        let u = self.cam.unit;
        for (f, dir) in spinning_ring::<FILAMENTS>(self.snap.time * 0.35)
            .into_iter()
            .enumerate()
        {
            let r = 0.07 + (f % 3) as f32 * 0.068;
            let bot = self.cam.project(radial(r, dir, -0.76));
            let top = self.cam.project(radial(r, dir, 0.86));
            self.hairline(bot.xy, top.xy, core_col, 0.28, true);
            let dir = if f % 2 == 0 { 1.0 } else { -1.0 };
            let speed = 0.55 + (f % 4) as f32 * 0.18 + self.emp * 1.1;
            let t = (self.snap.time * speed * dir + f as f32 * 0.17).rem_euclid(1.0);
            let head = along2(bot.xy, top.xy, t);
            let tail = along2(bot.xy, top.xy, (t - 0.14 * dir).clamp(0.0, 1.0));
            let pkt_col = if self.emp > 0.25 {
                self.cols.patch
            } else {
                core_col
            };
            self.hairline(tail, head, pkt_col, 0.84, true);
            self.fb.dot_glow(
                head.0,
                head.1,
                self.cols.white,
                u * 0.55,
                u * 1.4,
                0.85,
                true,
            );
        }
    }

    fn draw_emp_column(&mut self) {
        let e = self.emp;
        let u = self.cam.unit;
        let bot_c = self.cam.project((0.0, -0.82, 0.0)).xy;
        let crown_c = self.cam.project((0.0, 0.86, 0.0)).xy;
        let top_c = (crown_c.0, 0.0);
        self.shade_emp_pillar(bot_c, e);
        self.beam(bot_c, top_c, self.cols.patch, u * 0.72, u * 1.85, 0.90 * e);
        self.beam(bot_c, top_c, self.cols.white, u * 0.36, u * 0.72, e);
        self.draw_emp_helices(e);
        self.draw_crown_flare(crown_c, e);
    }

    fn shade_emp_pillar(&mut self, bot_c: P2, e: f32) {
        let max_y = (bot_c.1.ceil().max(0.0) as usize).min(self.fb.h);
        if max_y == 0 {
            return;
        }
        let inv_h = (max_y as f32).recip();
        let base_w = (15.5 * self.cam.unit * (0.45 + 0.55 * e)).max(2.0);
        let cx = bot_c.0;
        // Only the scale changes with height. Reuse exact horizontal distances.
        let max_half = base_w * 1.24;
        let left = (cx - max_half).floor().max(0.0) as usize;
        let right = ((cx + max_half).ceil().max(0.0) as usize).min(self.fb.w);
        if left >= right {
            return;
        }
        let mut distances = [0.0; crate::holo::fb::MAX_FB_W as usize];
        for (x, distance) in (left..right).zip(&mut distances) {
            *distance = (x as f32 + 0.5 - cx).abs();
        }
        let step_y = if self.cam.hi_res { 2 } else { 1 };
        for y in (0..max_y).step_by(step_y) {
            let half = base_w * (1.24 - 0.24 * (y as f32 * inv_h));
            let inv_w = half.recip();
            let x0 = (cx - half).floor().max(0.0) as usize;
            let x1 = ((cx + half).ceil().max(0.0) as usize).min(self.fb.w);
            if x0 >= x1 {
                continue;
            }
            let start = y * self.fb.w;
            let row = &mut self.fb.rgba.as_chunks_mut::<4>().0[start + x0..start + x1];
            for (&distance, px) in distances[x0 - left..].iter().zip(row) {
                let d = (distance * inv_w).min(1.0);
                let g = 1.0 - d * d;
                super::add_glow(px, self.cols.patch, g * g * g * 0.62 * e);
            }
        }
    }

    fn draw_crown_flare(&mut self, c: P2, e: f32) {
        let u = self.cam.unit;
        let span = (self.fb.w as f32 * 0.26) * e;
        // Tapered optical anamorphic flare: wide whisper hairline -> hot focused center.
        self.hairline(
            (c.0 - span, c.1),
            (c.0 + span, c.1),
            self.cols.patch,
            0.42 * e,
            true,
        );
        self.beam(
            (c.0 - span * 0.52, c.1),
            (c.0 + span * 0.52, c.1),
            self.cols.patch,
            u * 0.35,
            u * 1.4,
            0.76 * e,
        );
        self.beam(
            (c.0 - span * 0.22, c.1),
            (c.0 + span * 0.22, c.1),
            self.cols.white,
            u * 0.45,
            u * 1.1,
            0.96 * e,
        );
        self.draw_starburst_flare(c, u * 2.1 * e);
    }

    fn draw_emp_helices(&mut self, e: f32) {
        let segs = if self.cam.hi_res { 44 } else { 20 };
        for strand in 0..2 {
            let phase = strand as f32 * PI + self.snap.time * 7.2;
            let mut prev = self.cam.project(cyl(0.24, phase, -0.78)).xy;
            let col = if strand == 0 {
                self.cols.patch
            } else {
                self.cols.white
            };
            for step in 1..=segs {
                let frac = step as f32 / segs as f32;
                let y = -0.78 + frac * 2.50;
                let ang = phase + frac * TAU * 2.1;
                let r = 0.24 * (1.0 - frac * 0.20);
                let cur = self.cam.project(cyl(r, ang, y)).xy;
                self.hairline(prev, cur, col, 0.84 * e * (1.0 - frac * 0.30), true);
                prev = cur;
            }
        }
    }

    // -------------------------------------------------------------------------
    // 4. FOUR CONCENTRIC GEODESIC FIREWALL ENERGY ENVELOPES
    // -------------------------------------------------------------------------

    fn firewall_hemisphere(&mut self, firewall: &Firewall, front: bool) {
        let order = if front { [3, 2, 1, 0] } else { [0, 1, 2, 3] };
        for layer in order {
            self.draw_firewall_layer(layer, &firewall[layer], front);
        }
    }

    fn facet_breached(&self, layer: usize, seg: usize) -> (bool, f32) {
        let hp = self.snap.firewall[layer].clamp(0.0, 100.0);
        let heal = (self.emp * 0.82).clamp(0.0, 0.92);
        let dmg = ((1.0 - hp / 100.0) * (1.0 - heal)).clamp(0.0, 1.0);
        let h = sim::mix64(
            self.snap.seed ^ (u64::from(self.snap.wave) << 16) ^ ((layer as u64) << 8) ^ seg as u64,
        );
        // Reserve ~30% structural spine facets so concentric cages never dissolve into chaos.
        let thresh = if seg.is_multiple_of(4) {
            0.84 + sim::unit_f32(h) * 0.14
        } else {
            0.18 + sim::unit_f32(h) * 0.62
        };
        (dmg > thresh, dmg)
    }

    fn draw_firewall_layer(&mut self, layer: usize, facets: &[Facet; SEGMENTS], front: bool) {
        let spec = LAYERS[layer];
        for (k, &facet) in facets.iter().enumerate() {
            if (facet.depth >= 0.0) != front {
                continue;
            }
            let (breached, dmg) = self.facet_breached(layer, k);
            let fade = self.cam.depth_fade(facet.depth);
            if breached {
                self.draw_breached_facet(layer, k, facet.a0, facet.a1, fade);
            } else {
                let grazing = (1.0 - (facet.depth.abs() / spec.radius.max(0.1)).min(1.0)).powi(2);
                self.draw_intact_facet(layer, k, facet, dmg, fade, grazing);
            }
        }
    }

    fn draw_intact_facet(
        &mut self,
        layer: usize,
        seg: usize,
        facet: Facet,
        dmg: f32,
        fade: f32,
        grazing: f32,
    ) {
        let spec = LAYERS[layer];
        let (y0, y1) = (spec.band_y - spec.half_h, spec.band_y + spec.half_h);
        let d0 = facet.a0.sin_cos();
        let d1 = facet.a1.sin_cos();
        let b0 = self.cam.project(radial(spec.radius, d0, y0));
        let b1 = self.cam.project(radial(spec.radius, d1, y0));
        let t1 = self.cam.project(radial(spec.radius, d1, y1));
        let t0 = self.cam.project(radial(spec.radius, d0, y1));
        let col = self.layer_color(layer, dmg, spec.band_y);
        let fill_a = ((0.062 + 0.120 * grazing) * fade * self.cam.low_boost).min(0.26);
        if fill_a > 0.036 {
            self.holo_quad([b0.xy, b1.xy, t1.xy, t0.xy], col, fill_a);
        }
        let rail_a = (0.30 + 0.56 * fade + 0.16 * grazing).min(0.95);
        self.hairline(t0.xy, t1.xy, col, rail_a, true);
        self.hairline(b0.xy, b1.xy, col, rail_a * 0.85, true);
        self.hairline(b0.xy, t0.xy, col, rail_a * 0.64, true);
        if seg.is_multiple_of(2) {
            self.hairline(b0.xy, t1.xy, self.cols.secondary, rail_a * 0.28, true);
        }
        self.draw_orbit_tick(spec, [d0, d1, facet.mid], col, rail_a * 0.55);
    }

    fn draw_orbit_tick(&mut self, spec: LayerSpec, [d0, d1, mid]: [P2; 3], col: Rgb, alpha: f32) {
        let m0 = self.cam.project(radial(spec.radius, d0, spec.band_y)).xy;
        let m1 = self.cam.project(radial(spec.radius, d1, spec.band_y)).xy;
        self.hairline(m0, m1, col, alpha * 0.55, true);
        if self.cam.hi_res {
            let p0 = self.cam.project(radial(spec.radius, mid, spec.band_y)).xy;
            let p1 = self
                .cam
                .project(radial(spec.radius + 0.055, mid, spec.band_y))
                .xy;
            self.hairline(p0, p1, col, alpha, true);
        }
    }

    fn layer_color(&self, layer: usize, dmg: f32, band_y: f32) -> Rgb {
        if let Some(py) = self.patch_y {
            return if band_y <= py {
                self.cols.patch
            } else {
                self.cols.secondary
            };
        }
        if self.emp > 0.25 {
            return lerp_rgb(self.cols.primary, self.cols.patch, self.emp);
        }
        let base = if layer.is_multiple_of(2) {
            self.cols.primary
        } else {
            self.cols.secondary
        };
        if dmg > 0.55 {
            lerp_rgb(self.cols.warn, self.cols.danger, (dmg - 0.55) * 2.0)
        } else if dmg > 0.28 {
            lerp_rgb(base, self.cols.warn, (dmg - 0.28) * 2.2)
        } else {
            base
        }
    }

    fn draw_breached_facet(&mut self, layer: usize, seg: usize, a0: f32, a1: f32, fade: f32) {
        let spec = LAYERS[layer];
        let (y0, y1) = (spec.band_y - spec.half_h, spec.band_y + spec.half_h);
        let d_col = self.cols.danger;
        let stub_a = (0.45 + 0.50 * fade) * fade;
        let dirs = [a0, a0 + (a1 - a0) * 0.24, a0 + (a1 - a0) * 0.76, a1].map(f32::sin_cos);
        for &y in &[y0, y1] {
            let [p0, s0, s1, p1] = dirs.map(|dir| self.cam.project(radial(spec.radius, dir, y)).xy);
            self.hairline(p0, s0, d_col, stub_a, true);
            self.hairline(s1, p1, d_col, stub_a, true);
        }
        self.draw_crackling_arc(spec, seg, a0, a1, fade);
        self.draw_breach_shard(spec, seg, (a0 + a1) * 0.5, fade);
    }

    fn draw_crackling_arc(&mut self, spec: LayerSpec, seg: usize, a0: f32, a1: f32, fade: f32) {
        let seed = self.snap.seed ^ (self.snap.tick << 7) ^ (seg as u64 * 31);
        let u = self.cam.unit;
        let mut prev = self.cam.project(cyl(spec.radius, a0, spec.band_y)).xy;
        for step in 1..=5 {
            let frac = step as f32 / 5.0;
            let ang = a0 + (a1 - a0) * frac;
            let jitter = if step < 5 {
                let h = sim::mix64(seed ^ step as u64);
                (
                    (sim::unit_f32(h) - 0.5) * 0.08,
                    (sim::unit_f32(h >> 24) - 0.5) * spec.half_h * 0.72,
                )
            } else {
                (0.0, 0.0)
            };
            let cur = self
                .cam
                .project(cyl(spec.radius + jitter.0, ang, spec.band_y + jitter.1))
                .xy;
            self.beam(prev, cur, self.cols.danger, u * 0.20, u * 0.40, 0.74 * fade);
            self.hairline(prev, cur, self.cols.danger_hot, 0.90 * fade, true);
            prev = cur;
        }
    }

    fn draw_breach_shard(&mut self, spec: LayerSpec, seg: usize, mid_ang: f32, fade: f32) {
        let drift = (self.snap.time * 0.75 + seg as f32 * 0.31).fract();
        let r = spec.radius + 0.05 + drift * 0.19;
        let y = spec.band_y + (drift - 0.5) * spec.half_h * 0.75;
        let p0 = self.cam.project(cyl(r, mid_ang - 0.045, y - 0.035)).xy;
        let p1 = self
            .cam
            .project(cyl(r + 0.035, mid_ang + 0.055, y + 0.02))
            .xy;
        let p2 = self.cam.project(cyl(r - 0.02, mid_ang, y + 0.07)).xy;
        let a = (1.0 - drift) * fade;
        self.fb
            .fill_tri_over(p0, p1, p2, self.cols.danger, 0.22 * a);
        self.hairline(p0, p1, self.cols.danger_hot, 0.72 * a, true);
    }

    // -------------------------------------------------------------------------
    // 5. ORBITAL INTRUSION EMITTERS & CURVED 3D BEZIER LASER TENDRILS
    // -------------------------------------------------------------------------

    fn emitter_pos(&self, i: usize) -> (P3, f32) {
        let dir = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
        let az = TAU * i as f32 / EMITTERS as f32
            + 0.36
            + self.snap.time * (0.12 + (i % 3) as f32 * 0.024) * dir;
        let r = 1.78 + 0.10 * (i as f32 * 1.7 + self.snap.time * 0.65).sin() + self.emp * 0.15;
        let y = 0.08 + 0.28 * (i as f32 * 2.1 + self.snap.time * 0.78).cos();
        (cyl(r, az, y), az)
    }

    fn penetration_layer(&self, i: usize) -> usize {
        if self.snap.phase == BattlePhase::Recon {
            return 0;
        }
        let bias = (i % 3) as f32 * 8.0;
        if self.snap.firewall[0] > 60.0 + bias {
            0
        } else if self.snap.firewall[1] > 54.0 + bias * 0.8 {
            1
        } else if self.snap.firewall[2] > 46.0 + bias * 0.6 {
            2
        } else if self.snap.firewall[3] > 38.0 {
            3
        } else {
            4
        }
    }

    fn emitter_active(&self, i: usize) -> (bool, bool) {
        let slot = (i + (self.snap.tick / 14) as usize) % EMITTERS;
        match self.snap.phase {
            BattlePhase::Recon => (slot < 3, true),
            BattlePhase::FirewallDrill => (slot < 4 + usize::from(self.snap.intensity / 2), false),
            BattlePhase::BreachSpike => (slot < 6 + usize::from(self.snap.intensity / 2), false),
            BattlePhase::GlitchAlert => (true, false),
            BattlePhase::CounterSurge => (self.emp_prog < 0.82 && slot < 5, false),
            BattlePhase::Patched => (false, false),
        }
    }

    fn build_tendrils(&self) -> [Tendril; EMITTERS] {
        std::array::from_fn(|i| {
            let (start, az) = self.emitter_pos(i);
            let (active, probing) = self.emitter_active(i);
            let layer = self.penetration_layer(i);
            let target_r = if layer < 4 {
                LAYERS[layer].radius
            } else {
                0.44
            };
            let target_y = if layer < 4 {
                LAYERS[layer].band_y + 0.16 * (i as f32 * 1.9 + self.snap.time).sin()
            } else {
                0.28 * (i as f32 * 1.4).cos()
            };
            let target_az = az + 0.14 * (self.snap.time * 1.1 + i as f32).sin();
            let end = cyl(target_r, target_az, target_y);
            let mid = lerp3(start, end, 0.5);
            let arch = if i.is_multiple_of(2) { 0.34 } else { -0.22 };
            let sway = 0.14 * (self.snap.time * 2.3 + i as f32 * 1.3).sin();
            let ctrl = (mid.0 + sway, mid.1 + arch, mid.2 - sway);
            Tendril {
                start,
                ctrl,
                end,
                azimuth: target_az,
                layer,
                active,
                probing,
            }
        })
    }

    fn draw_intrusion_siege(&mut self, tendrils: &[Tendril; EMITTERS]) {
        for (i, t) in tendrils.iter().enumerate() {
            if t.active {
                self.draw_tendril(i, t);
            }
        }
        let mut order: [(usize, f32); EMITTERS] =
            std::array::from_fn(|i| (i, self.cam.view(tendrils[i].start).2));
        order.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
        for (i, _) in order {
            self.draw_emitter_reticle(i, &tendrils[i]);
        }
    }

    fn draw_tendril(&mut self, i: usize, t: &Tendril) {
        let max_u = if self.emp > 0.12 {
            ((1.88 - self.emp_r) / 1.42).clamp(0.0, 1.0)
        } else {
            1.0
        };
        if max_u <= 0.04 {
            return;
        }
        let segs = if self.cam.hi_res { 10 } else { 6 };
        let mut prev = self.cam.project(t.start).xy;
        let u = self.cam.unit;
        let depth_gain = 1.0 + (t.layer as f32) * 0.07;
        for s in 1..=segs {
            let p3 = quad_bezier3(t.start, t.ctrl, t.end, max_u * s as f32 / segs as f32);
            let cur = self.cam.project(p3).xy;
            if t.probing {
                self.hairline(prev, cur, self.cols.warn, 0.38, true);
            } else {
                self.beam(
                    prev,
                    cur,
                    self.cols.danger,
                    u * 0.44 * depth_gain,
                    u * 0.78,
                    0.82,
                );
                self.hairline(prev, cur, self.cols.danger_hot, 0.94, true);
            }
            prev = cur;
        }
        if !t.probing {
            self.draw_exploit_beads(i, t, max_u);
            if max_u >= 0.98 {
                self.draw_shield_ripple(i, t);
            } else {
                self.draw_vaporize_sparks(prev, i);
            }
        }
    }

    fn draw_exploit_beads(&mut self, i: usize, t: &Tendril, max_u: f32) {
        let u = self.cam.unit;
        let speed = 1.65 + (i % 3) as f32 * 0.35;
        for b in 0..2 {
            let phase = (self.snap.time * speed + i as f32 * 0.29 + b as f32 * 0.5).fract();
            if phase < max_u {
                let p = self
                    .cam
                    .project(quad_bezier3(t.start, t.ctrl, t.end, phase));
                let r = u * p.persp;
                self.fb.dot_glow(
                    p.xy.0,
                    p.xy.1,
                    self.cols.danger_hot,
                    r * 0.85,
                    r * 2.1,
                    0.92,
                    true,
                );
                self.fb.dot_glow(
                    p.xy.0,
                    p.xy.1,
                    self.cols.white,
                    r * 0.42,
                    r * 0.6,
                    0.96,
                    true,
                );
            }
        }
    }

    fn draw_shield_ripple(&mut self, i: usize, t: &Tendril) {
        let (sa, ca) = t.azimuth.sin_cos();
        let tangent_h = (-sa, 0.0, ca);
        let tangent_v = (0.0, 1.0, 0.0);
        let circle: &[P2] = if self.cam.hi_res {
            unit_circle!(18)
        } else {
            unit_circle!(10)
        };
        let scale = 0.20 + (t.layer as f32) * 0.025;
        for ring in 0..2 {
            let phase = (self.snap.time * 2.4 + i as f32 * 0.37 + ring as f32 * 0.5).fract();
            let rad = 0.04 + phase * scale;
            let col = lerp_rgb(self.cols.danger_hot, self.cols.primary, phase * 0.62);
            let alpha = (1.0 - phase) * 0.88;
            let mut prev = self.cam.project(add3(t.end, scale3(tangent_h, rad))).xy;
            for &(s, c) in &circle[1..] {
                let off = add3(scale3(tangent_h, c * rad), scale3(tangent_v, s * rad));
                let cur = self.cam.project(add3(t.end, off)).xy;
                self.hairline(prev, cur, col, alpha, true);
                prev = cur;
            }
        }
        let hit = self.cam.project(t.end);
        let r = self.cam.unit * hit.persp;
        self.fb.dot_glow(
            hit.xy.0,
            hit.xy.1,
            self.cols.danger_hot,
            r * 0.9,
            r * 2.4,
            0.92,
            true,
        );
    }

    fn draw_vaporize_sparks(&mut self, origin: P2, i: usize) {
        let u = self.cam.unit;
        for k in 0..6 {
            let ang = TAU * k as f32 / 6.0 + self.snap.time * 5.2 + i as f32;
            let (s, c) = ang.sin_cos();
            let len = u * (4.2 + (k % 3) as f32 * 2.6);
            let end = (origin.0 + c * len, origin.1 + s * len);
            self.hairline(origin, end, self.cols.patch, 0.92, true);
        }
        self.fb.dot_glow(
            origin.0,
            origin.1,
            self.cols.white,
            u * 1.1,
            u * 3.2,
            0.96,
            true,
        );
    }

    fn draw_emitter_reticle(&mut self, i: usize, t: &Tendril) {
        let p = self.cam.project(t.start);
        let fade = self.cam.depth_fade(p.z);
        let r = self.cam.unit * p.persp;
        let col = if self.snap.phase == BattlePhase::Patched {
            lerp_rgb(self.cols.grid, self.cols.secondary, 0.6)
        } else if t.probing {
            self.cols.warn
        } else {
            self.cols.danger
        };
        let rings = if t.active && !t.probing { 2 } else { 1 };
        for k in 0..rings {
            let pulse = 1.0 + 0.12 * (self.snap.time * 4.5 + i as f32 + k as f32).sin();
            let rad = r * (2.6 + k as f32 * 2.1) * pulse;
            self.fb
                .ring_aa(p.xy.0, p.xy.1, rad, col, 0.48, 0.5, 0.58 * fade, true);
        }
        self.draw_reticle_arc(p.xy, r * 3.4, i, col, fade);
        self.fb
            .dot_glow(p.xy.0, p.xy.1, col, r * 1.05, r * 2.5, 0.94 * fade, true);
        self.fb.dot_glow(
            p.xy.0,
            p.xy.1,
            self.cols.white,
            r * 0.42,
            r * 0.6,
            0.92 * fade,
            true,
        );
        if self.cam.hi_res && self.snap.phase.is_danger() && i < 2 && t.active {
            self.fb
                .draw_target_reticle(p.xy.0, p.xy.1, col, self.cols.danger_hot, r * 4.4, true);
        }
    }

    fn draw_reticle_arc(&mut self, center: P2, rad: f32, i: usize, col: Rgb, fade: f32) {
        let dir = if i.is_multiple_of(2) { 2.8 } else { -2.4 };
        let base = self.snap.time * dir + i as f32 * 1.1;
        let (s, c) = base.sin_cos();
        let mut prev = (center.0 + c * rad, center.1 + s * rad);
        for step in 1..=5 {
            let ang = base + dir.signum() * step as f32 * 0.20;
            let (s, c) = ang.sin_cos();
            let cur = (center.0 + c * rad, center.1 + s * rad);
            self.hairline(prev, cur, col, 0.82 * fade, true);
            prev = cur;
        }
    }

    // -------------------------------------------------------------------------
    // 6. AUTONOMOUS WHITE-HAT ICE INTERCEPTORS & STARBURST NEUTRALIZATIONS
    // -------------------------------------------------------------------------

    fn draw_ice_defense(&mut self, tendrils: &[Tendril; EMITTERS]) {
        let count = (4 + usize::from(self.snap.auto_tier) / 2).clamp(4, 8);
        let tier = f32::from(self.snap.auto_tier) / 9.0;
        let ops_rate = 1.15 + tier * 0.95 + self.snap.auto_pulse * 0.12;
        for i in 0..count {
            let ang = TAU * i as f32 / count as f32 - self.snap.time * (0.44 + tier * 0.14);
            let elev = if i.is_multiple_of(2) { 0.44 } else { -0.36 };
            let pos = cyl(1.56, ang, elev);
            let proj = self.cam.project(pos);
            self.draw_ice_node(proj, i);
            let target_idx = (i + (self.snap.tick / 19) as usize) % EMITTERS;
            let target = &tendrils[target_idx];
            let cycle = (self.snap.time * ops_rate + i as f32 * 0.37).fract();
            if target.active && !target.probing && cycle < 0.78 {
                self.fire_ice_counter(proj, target, i, cycle, tier);
            } else if self.snap.integrity < 95.0 {
                self.send_repair_packet(pos, i);
            }
        }
    }

    fn draw_ice_node(&mut self, p: Proj, i: usize) {
        let r = self.cam.unit * p.persp;
        let fade = self.cam.depth_fade(p.z);
        let col = if i.is_multiple_of(2) {
            self.cols.patch
        } else {
            self.cols.primary
        };
        let d = r * 2.1;
        let pts = [
            (p.xy.0, p.xy.1 - d),
            (p.xy.0 + d * 0.85, p.xy.1),
            (p.xy.0, p.xy.1 + d),
            (p.xy.0 - d * 0.85, p.xy.1),
        ];
        for k in 0..4 {
            self.hairline(pts[k], pts[(k + 1) & 3], col, 0.90 * fade, true);
        }
        self.fb
            .ring_aa(p.xy.0, p.xy.1, r * 3.1, col, 0.42, 0.4, 0.42 * fade, true);
        self.fb.dot_glow(
            p.xy.0,
            p.xy.1,
            self.cols.white,
            r * 0.55,
            r * 1.6,
            0.92 * fade,
            true,
        );
    }

    fn fire_ice_counter(&mut self, ice: Proj, t: &Tendril, i: usize, cycle: f32, tier: f32) {
        let hit_u = 0.42 + (i % 3) as f32 * 0.12;
        let mid3 = quad_bezier3(t.start, t.ctrl, t.end, hit_u);
        let aim = self.cam.project(mid3);
        let u = self.cam.unit;
        if cycle < 0.52 {
            let travel = (cycle / 0.34).min(1.0);
            let tip = along2(ice.xy, aim.xy, travel);
            let tail = along2(ice.xy, aim.xy, (travel - 0.65).max(0.0));
            let fade = 1.0 - (cycle - 0.34).max(0.0) / 0.18;
            self.beam(tail, tip, self.cols.patch, u * 0.34, u * 0.95, 0.85 * fade);
            self.hairline(
                along2(tail, tip, 0.35),
                tip,
                self.cols.white,
                0.98 * fade,
                true,
            );
        }
        if cycle >= 0.30 {
            let bloom = (1.0 - (cycle - 0.30) / 0.48).clamp(0.0, 1.0);
            self.draw_starburst_flare(aim.xy, u * aim.persp * (1.1 + tier * 0.45) * bloom);
        }
    }

    fn draw_starburst_flare(&mut self, c: P2, scale: f32) {
        if scale < 0.35 {
            return;
        }
        for ray in 0..3 {
            let ang = ray as f32 * (PI / 3.0) + self.snap.time * 0.85;
            let (s, cs) = ang.sin_cos();
            let len = scale * if ray == 0 { 5.4 } else { 3.7 };
            let a = (c.0 - cs * len, c.1 - s * len);
            let b = (c.0 + cs * len, c.1 + s * len);
            self.beam(a, b, self.cols.patch, scale * 0.22, scale * 0.60, 0.78);
            self.hairline(a, b, self.cols.white, 0.94, true);
        }
        self.fb.ring_aa(
            c.0,
            c.1,
            scale * 3.1,
            self.cols.patch,
            0.46,
            0.7,
            0.68,
            true,
        );
        self.fb.dot_glow(
            c.0,
            c.1,
            self.cols.white,
            scale * 0.80,
            scale * 2.4,
            0.98,
            true,
        );
    }

    fn send_repair_packet(&mut self, from: P3, i: usize) {
        let layer = i % 4;
        let spec = LAYERS[layer];
        let ang = self.snap.time * spec.spin + i as f32 * 1.4;
        let dst = cyl(spec.radius, ang, spec.band_y);
        let ctrl = (
            (from.0 + dst.0) * 0.5,
            (from.1 + dst.1) * 0.5 + 0.24,
            (from.2 + dst.2) * 0.5,
        );
        let t = (self.snap.time * 1.35 + i as f32 * 0.27).fract();
        let p = self.cam.project(quad_bezier3(from, ctrl, dst, t));
        let tail = self
            .cam
            .project(quad_bezier3(from, ctrl, dst, (t - 0.14).max(0.0)));
        let col = if i.is_multiple_of(4) {
            self.cols.warn
        } else {
            self.cols.patch
        };
        self.hairline(tail.xy, p.xy, col, 0.74, true);
        let r = self.cam.unit * p.persp;
        self.fb
            .dot_glow(p.xy.0, p.xy.1, col, r * 0.65, r * 1.8, 0.88, true);
    }

    // -------------------------------------------------------------------------
    // 7. PHASE CHOREOGRAPHY: 3D EMP SHOCKWAVES, PATCHED VERIFICATION, GLITCH
    // -------------------------------------------------------------------------

    fn draw_phase_fx(&mut self) {
        if self.emp > 0.02 {
            self.draw_emp_shockwaves();
        }
        if let Some(py) = self.patch_y {
            self.draw_patched_sweep(py);
        }
    }

    fn draw_emp_shockwaves(&mut self) {
        let circle: &[P2] = if self.cam.hi_res {
            unit_circle!(44)
        } else {
            unit_circle!(22)
        };
        let u = self.cam.unit;
        for &(r_mul, y_off, alpha) in &[(1.0_f32, 0.0_f32, 0.94_f32), (0.78, -0.34, 0.64)] {
            let r = self.emp_r * r_mul;
            let r_in = (r - 0.10).max(0.05);
            let mut p_out = self.cam.project(cyl(r, 0.0, y_off)).xy;
            let mut p_in = self.cam.project(cyl(r_in, 0.0, y_off)).xy;
            for &dir in &circle[1..] {
                let c_out = self.cam.project(radial(r, dir, y_off)).xy;
                let c_in = self.cam.project(radial(r_in, dir, y_off)).xy;
                self.holo_quad(
                    [p_out, c_out, c_in, p_in],
                    self.cols.patch,
                    0.16 * alpha * self.emp,
                );
                self.beam(
                    p_out,
                    c_out,
                    self.cols.patch,
                    u * 0.48,
                    u * 1.0,
                    alpha * self.emp,
                );
                self.hairline(p_out, c_out, self.cols.white, alpha * self.emp, true);
                p_out = c_out;
                p_in = c_in;
            }
        }
        for (k, dir) in spinning_ring::<18>(self.snap.time * 1.4)
            .into_iter()
            .enumerate()
        {
            let y = 0.22 * (k as f32 * 1.7 + self.snap.time * 4.0).sin();
            let p = self.cam.project(radial(self.emp_r, dir, y));
            let r = u * p.persp;
            self.fb.dot_glow(
                p.xy.0,
                p.xy.1,
                self.cols.white,
                r * 0.55,
                r * 1.9,
                0.88 * self.emp,
                true,
            );
        }
    }

    fn draw_patched_sweep(&mut self, py: f32) {
        let circle: &[P2] = if self.cam.hi_res {
            unit_circle!(48)
        } else {
            unit_circle!(24)
        };
        let u = self.cam.unit;
        let fade = (1.0 - (self.snap.phase_t - 0.82).max(0.0) / 0.18).clamp(0.2, 1.0);
        for &(r, hw, glow) in &[(0.48_f32, u * 0.44, u * 0.95), (1.46, u * 0.36, u * 0.85)] {
            let mut prev = self.cam.project(cyl(r, 0.0, py)).xy;
            let mut prev_tr = self.cam.project(cyl(r, 0.0, py - 0.14)).xy;
            for &dir in &circle[1..] {
                let cur = self.cam.project(radial(r, dir, py)).xy;
                let cur_tr = self.cam.project(radial(r, dir, py - 0.14)).xy;
                self.holo_quad([prev, cur, cur_tr, prev_tr], self.cols.patch, 0.095 * fade);
                self.beam(prev, cur, self.cols.patch, hw, glow, 0.88 * fade);
                self.hairline(prev, cur, self.cols.white, 0.86 * fade, true);
                prev = cur;
                prev_tr = cur_tr;
            }
        }
        for dir in spinning_ring::<12>(self.snap.time * 1.2) {
            let a = self.cam.project(radial(0.48, dir, py)).xy;
            let b = self.cam.project(radial(1.46, dir, py)).xy;
            self.hairline(a, b, self.cols.patch, 0.30 * fade, true);
            let mote = self.cam.project(radial(0.50, dir, py - 0.12));
            self.fb.dot_glow(
                mote.xy.0,
                mote.xy.1,
                self.cols.patch,
                u * 0.55,
                u * 1.6,
                0.82 * fade,
                true,
            );
        }
    }

    fn apply_local_glitch(&mut self) {
        if self.snap.glitch <= 0.18 || self.fb.w < 40 || self.fb.h < 20 {
            return;
        }
        let slices = (2 + (self.snap.glitch * 4.0) as usize).min(5);
        let x_lo = self.fb.w / 5;
        let x_hi = (self.fb.w * 4) / 5;
        let span = x_hi.saturating_sub(x_lo);
        let shift = ((self.snap.glitch * self.cam.unit * 2.2) as usize).clamp(1, (span / 6).max(1));
        for s in 0..slices {
            let h = sim::mix64(self.snap.seed ^ (self.snap.tick << 9) ^ (s as u64 * 0x517c));
            let y0 = (self.fb.h / 8) + ((h as usize) % ((self.fb.h * 3) / 4).max(1));
            let rows = (1 + ((h >> 16) as usize % 2)).min(self.fb.h.saturating_sub(y0));
            for dy in 0..rows {
                self.shear_chromatic_row(y0 + dy, x_lo, x_hi, shift);
            }
        }
    }

    fn shear_chromatic_row(&mut self, y: usize, x_lo: usize, x_hi: usize, shift: usize) {
        let len = x_hi.saturating_sub(x_lo);
        if y >= self.fb.h || len <= shift {
            return;
        }
        let base = y * self.fb.w;
        let band = &mut self.fb.rgba.as_chunks_mut::<4>().0[base + x_lo..base + x_hi];
        for j in 0..len - shift {
            band[j][0] = band[j + shift][0];
            let k = len - 1 - j;
            band[k][2] = band[k - shift][2];
        }
        for x in (x_lo..x_hi).step_by(3) {
            self.fb
                .blend_add(x, y, self.cols.danger, 0.24 * self.snap.glitch);
        }
    }
}

// =============================================================================
// 25-COLUMN RIGHT TELEMETRY RAIL (ZERO HEAP ALLOCATIONS, STRICT ASCII SAFE)
// =============================================================================

fn rgb_color(rgb: [u8; 3]) -> Color {
    Color::Rgb(rgb[0], rgb[1], rgb[2])
}

fn danger_color(cols: &OpsecColors, reduced: bool) -> Color {
    if reduced {
        if cols.red_theme {
            Color::Cyan
        } else {
            Color::Red
        }
    } else {
        cols.danger_color()
    }
}

fn patch_color(cols: &OpsecColors, reduced: bool) -> Color {
    if reduced {
        Color::Green
    } else {
        cols.patch_color()
    }
}

fn put_text(buf: &mut Buffer, area: Rect, x: u16, y: u16, text: &str, style: Style) {
    if x >= area.width || y >= area.height {
        return;
    }
    buf.set_stringn(
        area.x + x,
        area.y + y,
        text,
        usize::from(area.width - x),
        style,
    );
}

fn put_char(buf: &mut Buffer, area: Rect, x: u16, y: u16, ch: char, style: Style) {
    if x >= area.width || y >= area.height {
        return;
    }
    buf[(area.x + x, area.y + y)].set_char(ch).set_style(style);
}

fn write_u64(buf: &mut Buffer, area: Rect, x: u16, y: u16, width: u16, value: u64, style: Style) {
    let mut digits = [0u8; 20];
    let mut len = 0usize;
    let mut n = value;
    if n == 0 {
        digits[0] = b'0';
        len = 1;
    }
    while n > 0 {
        digits[len] = b'0' + (n % 10) as u8;
        len += 1;
        n /= 10;
    }
    digits[..len].reverse();
    let shown = len.min(usize::from(width).min(20));
    let start = width.saturating_sub(shown as u16);
    for (i, &digit) in digits.iter().enumerate().take(shown) {
        put_char(buf, area, x + start + i as u16, y, digit as char, style);
    }
}

fn fill_row(buf: &mut Buffer, area: Rect, y: u16, style: Style) {
    if y >= area.height {
        return;
    }
    for x in 0..area.width {
        put_char(buf, area, x, y, ' ', style);
    }
}

fn centered_text(buf: &mut Buffer, area: Rect, y: u16, text: &str, style: Style) {
    let x = area.width.saturating_sub(text.len() as u16) / 2;
    put_text(buf, area, x, y, text, style);
}

fn draw_tactical_rail(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    ascii: bool,
    reduced: bool,
) {
    theme::fill(buf, area, theme::PANEL);
    let border_style = Style::default().fg(if reduced {
        Color::DarkGray
    } else {
        rgb_color(cols.grid)
    });
    let ch = if ascii { '|' } else { '│' };
    for y in 0..area.height {
        put_char(buf, area, 0, y, ch, border_style);
    }
    draw_rail_banner(buf, area, snap, cols, reduced);
    draw_firewall_bars(buf, area, snap, cols, ascii, reduced);
    draw_autoclicker_gauge(buf, area, snap, cols, ascii, reduced);
    draw_combat_feed(buf, area, snap, cols, reduced);
    draw_rail_counters(buf, area, snap, cols, reduced);
}

fn draw_rail_banner(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    reduced: bool,
) {
    let alert = snap.emergency > 0.42;
    let text = if alert {
        "!! BREACH ALERT !!"
    } else if snap.strike_pulse > 0.3 {
        "* EMP PURGE *"
    } else {
        "GIBSON MAINFRAME CORE"
    };
    let color = if alert {
        danger_color(cols, reduced)
    } else {
        patch_color(cols, reduced)
    };
    let flash = (alert && ((snap.tick / 3) & 1) == 0) || snap.strike_pulse > 0.35;
    let style = if flash {
        Style::default()
            .fg(if reduced { Color::Black } else { theme::BASE })
            .bg(color)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color).bg(theme::PANEL)
    };
    fill_row(buf, area, 0, style);
    centered_text(buf, area, 0, text, style);
}

fn shield_bar_color(hp: f32, cols: &OpsecColors, reduced: bool) -> Color {
    if hp > 55.0 {
        patch_color(cols, reduced)
    } else if hp > 28.0 {
        if reduced { Color::Yellow } else { theme::AMBER }
    } else {
        danger_color(cols, reduced)
    }
}

fn draw_firewall_bars(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    ascii: bool,
    reduced: bool,
) {
    let hdr = Style::default()
        .fg(if reduced { Color::White } else { theme::TEXT })
        .add_modifier(Modifier::BOLD);
    put_text(buf, area, 2, 2, "FIREWALL SHIELDS", hdr);
    let full = if ascii { '#' } else { '█' };
    let empty = if ascii { '.' } else { '░' };
    for (idx, name) in LAYER_NAMES.iter().enumerate() {
        let y = 3 + idx as u16;
        if y >= area.height {
            break;
        }
        let hp = snap.firewall[idx].clamp(0.0, 100.0);
        let fill = ((hp / 100.0) * 10.0).round() as u16;
        let col = shield_bar_color(hp, cols, reduced);
        put_text(buf, area, 2, y, name, Style::default().fg(theme::MUTED));
        for k in 0..10u16 {
            let (ch, st) = if k < fill {
                (full, Style::default().fg(col))
            } else {
                (empty, Style::default().fg(theme::EDGE))
            };
            put_char(buf, area, 8 + k, y, ch, st);
        }
        write_u64(
            buf,
            area,
            19,
            y,
            3,
            hp.round() as u64,
            Style::default().fg(col),
        );
        put_char(buf, area, 22, y, '%', Style::default().fg(col));
    }
}

fn draw_autoclicker_gauge(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    ascii: bool,
    reduced: bool,
) {
    if area.height < 12 {
        return;
    }
    let col = patch_color(cols, reduced);
    let label = Style::default().fg(col).add_modifier(Modifier::BOLD);
    put_char(buf, area, 2, 8, 'T', label);
    write_u64(buf, area, 3, 8, 1, u64::from(snap.auto_tier), label);
    put_text(buf, area, 5, 8, snap.tier_name, label);
    put_text(
        buf,
        area,
        2,
        9,
        "AUTO OPS/s",
        Style::default().fg(theme::MUTED),
    );
    write_u64(
        buf,
        area,
        15,
        9,
        8,
        snap.ops_per_sec,
        Style::default().fg(col).add_modifier(Modifier::BOLD),
    );
    let on = if ascii { '=' } else { '▓' };
    let off = if ascii { '.' } else { '░' };
    let charge = ((snap.auto_pulse.max(snap.strike_pulse)) * 20.0).round() as u16;
    for k in 0..20u16 {
        let ch = if k < charge { on } else { off };
        put_char(buf, area, 2 + k, 10, ch, Style::default().fg(col));
    }
}

fn draw_combat_feed(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    reduced: bool,
) {
    if area.height < 18 {
        return;
    }
    put_text(
        buf,
        area,
        2,
        12,
        "SIEGE TELEMETRY",
        Style::default().fg(theme::MUTED),
    );
    let base = (snap.tick / 14) as usize;
    for row in 0..usize::from((area.height - 17).min(4)) {
        let y = 13 + row as u16;
        let idx = (base + row) % COMBAT_EVENTS.len();
        let line = COMBAT_EVENTS[idx];
        let st = if line.contains('!') {
            Style::default().fg(danger_color(cols, reduced))
        } else if row == 0 {
            Style::default()
                .fg(patch_color(cols, reduced))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::TEXT)
        };
        put_text(buf, area, 2, y, line, st);
    }
}

fn draw_rail_counters(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    reduced: bool,
) {
    let base_y = area.height.saturating_sub(4);
    if base_y < 14 {
        return;
    }
    let val_st = Style::default()
        .fg(if reduced { Color::White } else { theme::TEXT })
        .add_modifier(Modifier::BOLD);
    let lbl_st = Style::default().fg(theme::MUTED);
    for (i, (label, val)) in [
        ("BLOCKED", snap.blocked),
        ("PURGED", snap.purged),
        ("PATCHED", snap.patched),
    ]
    .iter()
    .enumerate()
    {
        let y = base_y + i as u16;
        put_text(buf, area, 2, y, label, lbl_st);
        write_u64(buf, area, 14, y, 9, *val, val_st);
    }
    let footer_text = if snap.strike_pulse > 0.3 {
        "* EMP PURGE ACTIVE *"
    } else {
        "[F] STRIKE READY"
    };
    let foot_col = if snap.strike_pulse > 0.3 {
        patch_color(cols, reduced)
    } else if reduced {
        Color::Cyan
    } else {
        theme::TEAL
    };
    centered_text(
        buf,
        area,
        area.height - 1,
        footer_text,
        Style::default().fg(foot_col),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::ThemeId;
    use std::collections::BTreeMap;

    fn make_state(ascii: bool, reduced_color: bool, tick: u64) -> SceneState<'static> {
        static EMPTY: std::sync::OnceLock<BTreeMap<String, crate::model::Snapshot>> =
            std::sync::OnceLock::new();
        SceneState {
            tick,
            clock: 0,
            seed: 42,
            rotation: 0,
            tracking: None,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            audio: None,
            signals: None,
            probe: None,
            observer: ("San Francisco", 37.77, -122.42),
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
            accent: theme::MINT,
            ascii,
            reduced_color,
            reactive: false,
            snapshots: EMPTY.get_or_init(BTreeMap::new),
        }
    }

    fn frame(snap: &BattleSnap, theme: ThemeId) -> PixelFb {
        let cols = OpsecColors::from_palette(theme.palette());
        let mut fb = PixelFb::default();
        fb.resize_fill_bg(480, 280, cols.bg);
        draw_gibson(&mut fb, snap, &cols);
        fb
    }

    #[test]
    fn facet_ticks_match_direct_cylinder_projections() {
        let snap = sim::sample(42, 96, true, Default::default());
        let cols = OpsecColors::from_palette(ThemeId::PhosphorMint.palette());
        for (w, h) in [(131, 89), (400, 243)] {
            let mut actual = PixelFb::default();
            let mut expected = PixelFb::default();
            actual.resize_fill_bg(w, h, cols.bg);
            expected.resize_fill_bg(w, h, cols.bg);
            let mut g = Gibson::new(&mut actual, &snap, &cols);
            let mut reference = Gibson::new(&mut expected, &snap, &cols);
            let step = TAU / SEGMENTS as f32;
            for (layer, facets) in firewall_geometry(&g.cam, snap.time).iter().enumerate() {
                let spec = LAYERS[layer];
                for (i, facet) in facets.iter().enumerate() {
                    let a0 = snap.time * spec.spin + layer as f32 * 0.52 + i as f32 * step;
                    let a1 = a0 + step;
                    let mid = (a0 + a1) * 0.5;
                    let point = |r, a| g.cam.project(cyl(r, a, spec.band_y));
                    let center = point(spec.radius, mid);
                    assert_eq!(facet.depth.to_bits(), center.z.to_bits());
                    let m0 = point(spec.radius, a0).xy;
                    let m1 = point(spec.radius, a1).xy;
                    reference.hairline(m0, m1, cols.primary, 0.73 * 0.55, true);
                    if g.cam.hi_res {
                        let outer = point(spec.radius + 0.055, mid).xy;
                        reference.hairline(center.xy, outer, cols.primary, 0.73, true);
                    }
                    g.draw_orbit_tick(
                        spec,
                        [facet.a0.sin_cos(), facet.a1.sin_cos(), facet.mid],
                        cols.primary,
                        0.73,
                    );
                }
            }
            assert!(actual.rgba == expected.rgba);
        }
    }

    #[test]
    fn emp_pillar_matches_scalar_distances() {
        let snap = sim::sample(42, 150, true, Default::default());
        let cols = OpsecColors::from_palette(ThemeId::PhosphorMint.palette());
        for (w, h, cx) in [(109, 73, 3.6), (640, 386, 318.2)] {
            let mut actual = PixelFb::default();
            let mut expected = PixelFb::default();
            actual.resize_fill_bg(w, h, cols.bg);
            expected.resize_fill_bg(w, h, cols.bg);
            let mut g = Gibson::new(&mut actual, &snap, &cols);
            let e = 0.73;
            g.shade_emp_pillar((cx, h as f32 - 0.45), e);
            let base = (15.5 * g.cam.unit * (0.45 + 0.55 * e)).max(2.0);
            for y in (0..h).step_by(if g.cam.hi_res { 2 } else { 1 }) {
                let half = base * (1.24 - 0.24 * (y as f32 * (h as f32).recip()));
                for x in 0..w {
                    let d = ((x as f32 + 0.5 - cx).abs() * half.recip()).min(1.0);
                    let f = 1.0 - d * d;
                    let px = &mut expected.rgba.as_chunks_mut::<4>().0[y * w + x];
                    crate::opsec::add_glow(px, cols.patch, f * f * f * 0.62 * e);
                }
            }
            assert!(actual.rgba == expected.rgba);
        }
    }

    #[test]
    fn scan_fill_matches_even_rows_of_full_triangles() {
        let mut actual = PixelFb::default();
        let mut expected = PixelFb::default();
        let bg = [15, 41, 89];
        actual.resize_fill_bg(59, 51, bg);
        expected.resize_fill_bg(59, 51, bg);
        for [a, b, c] in [
            [(-3.5, 18.4), (60.0, 45.2), (12.2, -0.3)],
            [(20.8, 58.4), (21.3, 2.2), (21.5, 37.4)],
            [(15.2, 8.4), (50.1, 8.5), (4.0, 38.6)],
        ] {
            fill_scan_tri(&mut actual, a, b, c, [218, 150, 24], 71);
            expected.fill_tri_over(a, b, c, [218, 150, 24], 71.0 / 256.0);
        }
        for row in expected.rgba.chunks_mut(59 * 4).skip(1).step_by(2) {
            row.as_chunks_mut::<4>().0.fill([15, 41, 89, 255]);
        }
        assert!(actual.rgba == expected.rgba);
    }

    fn bright(pixel: &[u8]) -> bool {
        u16::from(pixel[0]) + u16::from(pixel[1]) + u16::from(pixel[2]) > 210
    }

    #[test]
    fn recon_breach_and_counter_have_distinct_silhouettes() {
        let [recon, breach, counter] =
            [12, 95, 150].map(|tick| sim::sample(42, tick, true, sim::OpsecCtrl::default()));
        assert_eq!(recon.phase, BattlePhase::Recon);
        assert_eq!(breach.phase, BattlePhase::BreachSpike);
        assert_eq!(counter.phase, BattlePhase::CounterSurge);
        let [a, b, c] = [recon, breach, counter].map(|snap| frame(&snap, ThemeId::PhosphorMint));
        for (left, right) in [(&a, &b), (&b, &c), (&c, &a)] {
            let delta = left
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .zip(right.rgba.as_chunks::<4>().0.iter())
                .filter(|(p, q)| bright(p.as_slice()) != bright(q.as_slice()))
                .count();
            assert!(
                delta > left.w * left.h / 65,
                "changed silhouette pixels {delta}"
            );
        }
        assert_eq!(b.rgba, frame(&breach, ThemeId::PhosphorMint).rgba);
    }

    #[test]
    fn strike_alone_triggers_emp_column_and_shockwave() {
        let mut snap = sim::sample(42, 95, true, sim::OpsecCtrl::default());
        let before = frame(&snap, ThemeId::CrimsonOps);
        snap.strike_pulse = 0.85;
        let after = frame(&snap, ThemeId::CrimsonOps);
        for rows in [0..56, 110..175] {
            let range = rows.start * before.w * 4..rows.end * before.w * 4;
            let delta = before.rgba[range.clone()]
                .as_chunks::<4>()
                .0
                .iter()
                .zip(after.rgba[range].as_chunks::<4>().0.iter())
                .filter(|(p, q)| p != q)
                .count();
            assert!(delta > 450, "strike changed only {delta} pixels");
        }
    }

    #[test]
    fn all_five_palettes_render_translucent_core_and_rings() {
        let snap = sim::sample(42, 12, true, sim::OpsecCtrl::default());
        for theme in ThemeId::ALL {
            let fb = frame(&snap, theme);
            let cols = OpsecColors::from_palette(theme.palette());
            let bg_sum = u16::from(cols.bg[0]) + u16::from(cols.bg[1]) + u16::from(cols.bg[2]);
            let lit = fb
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| {
                    let s = u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2]);
                    s > bg_sum + 24
                })
                .count();
            assert!(lit > fb.w * fb.h / 5, "{theme:?} lit pixels {lit}");
        }
    }

    #[test]
    fn firewall_damage_raises_danger_energy() {
        let mut healthy = sim::sample(42, 12, true, sim::OpsecCtrl::default());
        healthy.firewall = [100.0, 100.0, 100.0, 100.0];
        let mut broken = healthy;
        broken.phase = BattlePhase::BreachSpike;
        broken.firewall = [18.0, 26.0, 42.0, 64.0];
        let fb0 = frame(&healthy, ThemeId::PhosphorMint);
        let fb1 = frame(&broken, ThemeId::PhosphorMint);
        let count_red = |fb: &PixelFb| {
            fb.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] > p[1].saturating_add(45))
                .count()
        };
        assert!(count_red(&fb1) > count_red(&fb0) + 1_200);
    }

    #[test]
    fn patched_phase_sweeps_verification_ring_vertically() {
        let mut early = sim::sample(42, 185, true, sim::OpsecCtrl::default());
        early.phase = BattlePhase::Patched;
        early.phase_t = 0.12;
        let mut late = early;
        late.phase_t = 0.88;
        let a = frame(&early, ThemeId::PhosphorMint);
        let b = frame(&late, ThemeId::PhosphorMint);
        let delta = a
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.rgba.as_chunks::<4>().0.iter())
            .filter(|(p, q)| bright(p.as_slice()) != bright(q.as_slice()))
            .count();
        assert!(delta > 1_200, "patched sweep delta {delta}");
    }

    #[test]
    fn renders_all_viewport_sizes_in_ascii_and_reduced_modes() {
        let cols = OpsecColors::from_palette(ThemeId::PhosphorMint.palette());
        crate::holo::kitty::suppress_frame();
        for (w, h) in [
            (0, 0),
            (1, 1),
            (4, 2),
            (12, 5),
            (60, 18),
            (75, 14),
            (76, 13),
            (76, 14),
            (80, 18),
            (120, 36),
            (240, 60),
        ] {
            for (ascii, reduced) in [(false, false), (true, false), (false, true), (true, true)] {
                let area = Rect::new(3, 2, w, h);
                let mut buf = Buffer::empty(area);
                for tick in [12, 45, 95, 120, 150, 185] {
                    let state = make_state(ascii, reduced, tick);
                    let snap = sim::sample(42, tick, true, state.opsec_ctrl);
                    render(&mut buf, area, &state, &snap, &cols);
                    if ascii {
                        assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
                    }
                }
            }
        }
    }

    #[test]
    fn telemetry_rail_preserves_boundary_and_labels() {
        crate::holo::kitty::suppress_frame();
        let area = Rect::new(2, 3, 98, 24);
        let mut buf = Buffer::empty(area);
        let state = make_state(false, false, 12);
        let snap = sim::sample(42, state.tick, true, state.opsec_ctrl);
        let cols = OpsecColors::from_palette(ThemeId::PhosphorMint.palette());
        render(&mut buf, area, &state, &snap, &cols);
        assert_eq!(buf[(area.right() - RAIL_W, area.y + 2)].symbol(), "│");
        let text: String = buf.content.iter().map(|c| c.symbol()).collect();
        for needle in [
            "FIREWALL SHIELDS",
            "AUTO OPS/s",
            "SIEGE TELEMETRY",
            "BLOCKED",
            "PURGED",
            "PATCHED",
            "[F] STRIKE",
        ] {
            assert!(text.contains(needle), "rail missing {needle}");
        }
    }

    #[test]
    fn crimson_ops_uses_contrary_cyan_danger() {
        let cols = OpsecColors::from_palette(ThemeId::CrimsonOps.palette());
        assert!(cols.red_theme);
        assert_eq!(cols.danger, [0, 245, 255]);
    }
}
