//! Procedural 3D & 4D holographic models for `HoloMesh3D`:
//! `Tesseract` (4D hypercube), `DoubleHelix` (DNA spiral), `DysonCore` (gyroscopic reactor),
//! `BlackHole` (Kerr gravity well + accretion + jets), and `HopfFibration` (S3 Villarceau fibers).
use super::{braille::BrailleGrid, color_rgb, fb::PixelFb, resolve_rgb};
use crate::{mesh::Mesh, scenes::SceneState, theme};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy)]
struct V3(f32, f32, f32);

struct Proj {
    cx: f32,
    cy: f32,
    scale: f32,
    yaw: (f32, f32),
    pitch: (f32, f32),
}

impl Proj {
    fn new(w: f32, h: f32, angle: f32, pitch_rad: f32, zoom: f32) -> Self {
        Self {
            cx: w * 0.5,
            cy: h * 0.5,
            scale: (w / 3.35).min(h / 3.15) * zoom,
            yaw: angle.sin_cos(),
            pitch: pitch_rad.sin_cos(),
        }
    }

    #[inline(always)]
    fn map(&self, p: V3) -> (f32, f32, f32) {
        let rx = self.yaw.1 * p.0 + self.yaw.0 * p.2;
        let rz0 = self.yaw.1 * p.2 - self.yaw.0 * p.0;
        let ry = self.pitch.1 * p.1 - self.pitch.0 * rz0;
        let rz = self.pitch.0 * p.1 + self.pitch.1 * rz0;
        let z = self.scale * 4.5 / (4.5 - rz * 0.52).max(1.2);
        (self.cx + rx * z, self.cy - ry * z, rz)
    }
}

#[inline(always)]
fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * k) as u8,
        (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * k) as u8,
        (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * k) as u8,
    ]
}

pub(super) fn is_special(mesh: Mesh) -> bool {
    matches!(
        mesh,
        Mesh::Tesseract
            | Mesh::DoubleHelix
            | Mesh::DysonCore
            | Mesh::BlackHole
            | Mesh::HopfFibration
    )
}

pub(super) fn render_gpu(fb: &mut PixelFb, state: &SceneState, angle: f32, pitch_rad: f32) {
    let p = Proj::new(
        fb.w as f32,
        fb.h as f32,
        angle,
        pitch_rad,
        state.camera.zoom,
    );
    let t = (state.tick % 36_000) as f32 * 0.032;
    match state.mesh {
        Mesh::Tesseract => tesseract_gpu(fb, &p, state, t),
        Mesh::DoubleHelix => double_helix_gpu(fb, &p, state, t),
        Mesh::DysonCore => dyson_core_gpu(fb, &p, state, t),
        Mesh::BlackHole => black_hole_gpu(fb, &p, state, t),
        Mesh::HopfFibration => hopf_gpu(fb, &p, state, t),
        _ => {}
    }
}

pub(super) fn render_braille(
    grid: &mut BrailleGrid,
    state: &SceneState,
    angle: f32,
    pitch_rad: f32,
) {
    let p = Proj::new(
        grid.width() as f32,
        grid.height() as f32,
        angle,
        pitch_rad,
        state.camera.zoom,
    );
    let t = (state.tick % 36_000) as f32 * 0.032;
    match state.mesh {
        Mesh::Tesseract => tesseract_braille(grid, &p, state, t),
        Mesh::DoubleHelix => double_helix_braille(grid, &p, state, t),
        Mesh::DysonCore => dyson_core_braille(grid, &p, state, t),
        Mesh::BlackHole => black_hole_braille(grid, &p, state, t),
        Mesh::HopfFibration => hopf_braille(grid, &p, state, t),
        _ => {}
    }
}

// ── 1. 4D TESSERACT (HYPERCUBE) ──────────────────────────────────────────────

fn tesseract_vertices(t: f32) -> ([f32; 16], [V3; 16]) {
    let (sxw, cxw) = (t * 0.72).sin_cos();
    let (syz, cyz) = (t * 0.41).sin_cos();
    let mut ws = [0.0f32; 16];
    let mut out = [V3(0.0, 0.0, 0.0); 16];
    for idx in 0..16usize {
        let mut x = if (idx & 1) != 0 { 1.0 } else { -1.0 };
        let mut y = if (idx & 2) != 0 { 1.0 } else { -1.0 };
        let mut z = if (idx & 4) != 0 { 1.0 } else { -1.0 };
        let mut w = if (idx & 8) != 0 { 1.0 } else { -1.0 };
        // Smooth 4D rotation in XW and YZ planes.
        let nx = x * cxw - w * sxw;
        let nw = x * sxw + w * cxw;
        x = nx;
        w = nw;
        let ny = y * cyz - z * syz;
        let nz = y * syz + z * cyz;
        y = ny;
        z = nz;
        ws[idx] = w;
        let d4 = 2.65 / (3.15 - w);
        out[idx] = V3(x * d4 * 0.64, y * d4 * 0.64, z * d4 * 0.64);
    }
    (ws, out)
}

fn tesseract_gpu(fb: &mut PixelFb, p: &Proj, state: &SceneState, t: f32) {
    let pal = theme::pal();
    let acc = resolve_rgb(state.accent);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    let (ws, verts3) = tesseract_vertices(t);
    let scr: [(f32, f32, f32); 16] = std::array::from_fn(|i| p.map(verts3[i]));
    // Draw all 32 hypercube edges (Hamming distance 1).
    for a in 0..16usize {
        for bit in 0..4usize {
            let b = a ^ (1 << bit);
            if b <= a {
                continue;
            }
            let w_avg = (ws[a] + ws[b]) * 0.5;
            let k = ((w_avg + 1.1) / 2.2).clamp(0.0, 1.0);
            let is_w_strut = bit == 3;
            let rgb = if is_w_strut {
                mix_rgb(sec, warn, k)
            } else if (a & 8) != 0 {
                mix_rgb(acc, white, k * 0.35)
            } else {
                mix_rgb(warn, acc, k * 0.4)
            };
            let alpha = (0.38 + 0.56 * k).clamp(0.28, 0.96);
            let hw = if is_w_strut { 0.65 } else { 0.85 };
            let glow = if is_w_strut { 1.8 } else { 2.6 };
            fb.line_aa(
                (scr[a].0, scr[a].1),
                (scr[b].0, scr[b].1),
                rgb,
                hw,
                glow,
                alpha,
                true,
            );
        }
    }
    // Draw glowing 4D vertices.
    for i in 0..16usize {
        let k = ((ws[i] + 1.1) / 2.2).clamp(0.0, 1.0);
        let col = if (i & 8) != 0 { acc } else { warn };
        fb.dot_glow(
            scr[i].0,
            scr[i].1,
            col,
            1.3 + k * 1.4,
            4.0 + k * 3.2,
            0.72 + k * 0.25,
            true,
        );
        fb.pixel_blip(scr[i].0, scr[i].1, col, white, 1);
    }
}

fn tesseract_braille(grid: &mut BrailleGrid, p: &Proj, state: &SceneState, t: f32) {
    let pal = theme::pal();
    let (_, verts3) = tesseract_vertices(t);
    let scr: [(f32, f32, f32); 16] = std::array::from_fn(|i| p.map(verts3[i]));
    for a in 0..16usize {
        for bit in 0..4usize {
            let b = a ^ (1 << bit);
            if b <= a {
                continue;
            }
            let (col, pri) = if bit == 3 {
                (pal.warn, 2)
            } else if (a & 8) != 0 {
                (state.accent, 3)
            } else {
                (pal.secondary, 2)
            };
            grid.line(
                (f64::from(scr[a].0), f64::from(scr[a].1)),
                (f64::from(scr[b].0), f64::from(scr[b].1)),
                col,
                pri,
            );
        }
    }
}

// ── 2. DNA DOUBLE HELIX ──────────────────────────────────────────────────────

fn helix_pt(frac: f32, strand: f32, spin: f32) -> V3 {
    let ang = frac * TAU * 2.2 + strand * PI + spin;
    let r = 0.72;
    let y = (frac - 0.5) * 2.30;
    V3(r * ang.cos(), y, r * ang.sin())
}

fn double_helix_gpu(fb: &mut PixelFb, p: &Proj, state: &SceneState, t: f32) {
    let pal = theme::pal();
    let prim = resolve_rgb(state.accent);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let white = color_rgb(pal.text);
    // Twin helical sugar-phosphate backbone ribbons (72 smooth segments each).
    for (s_idx, col) in [(0.0f32, prim), (1.0f32, sec)] {
        let mut prev = p.map(helix_pt(0.0, s_idx, t * 0.5));
        for k in 1..=72 {
            let f = k as f32 / 72.0;
            let cur = p.map(helix_pt(f, s_idx, t * 0.5));
            let depth = (0.48 + cur.2 * 0.30).clamp(0.24, 0.96);
            fb.line_aa(
                (prev.0, prev.1),
                (cur.0, cur.1),
                col,
                1.05,
                3.0,
                depth,
                true,
            );
            prev = cur;
        }
    }
    // 18 color-coded base-pair rungs (A-T / G-C split at hydrogen-bond midpoint).
    for i in 0..18usize {
        let f = (i as f32 + 0.5) / 18.0;
        let a = helix_pt(f, 0.0, t * 0.5);
        let b = helix_pt(f, 1.0, t * 0.5);
        let mid = V3((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5, (a.2 + b.2) * 0.5);
        let pa = p.map(a);
        let pm = p.map(mid);
        let pb = p.map(b);
        let (c1, c2) = if i.is_multiple_of(2) {
            (warn, alert)
        } else {
            (prim, sec)
        };
        let depth = (0.50 + pm.2 * 0.28).clamp(0.26, 0.94);
        fb.line_aa((pa.0, pa.1), (pm.0, pm.1), c1, 0.72, 1.8, depth, true);
        fb.line_aa((pm.0, pm.1), (pb.0, pb.1), c2, 0.72, 1.8, depth, true);
        fb.dot_glow(pa.0, pa.1, prim, 1.6, 4.4, depth, true);
        fb.dot_glow(pb.0, pb.1, sec, 1.6, 4.4, depth, true);
        fb.pixel_blip(pm.0, pm.1, white, white, 1);
    }
}

fn double_helix_braille(grid: &mut BrailleGrid, p: &Proj, state: &SceneState, t: f32) {
    let pal = theme::pal();
    for (s_idx, col) in [(0.0f32, state.accent), (1.0f32, pal.secondary)] {
        let mut prev = p.map(helix_pt(0.0, s_idx, t * 0.5));
        for k in 1..=48 {
            let cur = p.map(helix_pt(k as f32 / 48.0, s_idx, t * 0.5));
            grid.line(
                (f64::from(prev.0), f64::from(prev.1)),
                (f64::from(cur.0), f64::from(cur.1)),
                col,
                3,
            );
            prev = cur;
        }
    }
    for i in 0..16usize {
        let f = (i as f32 + 0.5) / 16.0;
        let pa = p.map(helix_pt(f, 0.0, t * 0.5));
        let pb = p.map(helix_pt(f, 1.0, t * 0.5));
        grid.line(
            (f64::from(pa.0), f64::from(pa.1)),
            (f64::from(pb.0), f64::from(pb.1)),
            pal.warn,
            2,
        );
    }
}

// ── 3. DYSON CORE (COUNTER-ROTATING GIMBAL REACTOR) ──────────────────────────

fn rot_xyz(v: V3, rx: f32, ry: f32, rz: f32) -> V3 {
    let (sx, cx) = rx.sin_cos();
    let (sy, cy) = ry.sin_cos();
    let (sz, cz) = rz.sin_cos();
    let (y1, z1) = (v.1 * cx - v.2 * sx, v.1 * sx + v.2 * cx);
    let (x2, z2) = (v.0 * cy + z1 * sy, -v.0 * sy + z1 * cy);
    V3(x2 * cz - y1 * sz, x2 * sz + y1 * cz, z2)
}

fn draw_gimbal_ring_gpu(
    fb: &mut PixelFb,
    p: &Proj,
    rad: f32,
    angles: (f32, f32, f32),
    rgb: [u8; 3],
    ticks: bool,
) {
    let steps = 64usize;
    let pt = |k: usize, r: f32| {
        let (s, c) = (TAU * k as f32 / steps as f32).sin_cos();
        p.map(rot_xyz(V3(c * r, 0.0, s * r), angles.0, angles.1, angles.2))
    };
    let mut prev_o = pt(0, rad);
    let mut prev_i = pt(0, rad * 0.90);
    for k in 1..=steps {
        let cur_o = pt(k, rad);
        let cur_i = pt(k, rad * 0.90);
        let alpha = (0.50 + cur_o.2 * 0.28).clamp(0.24, 0.96);
        fb.line_aa(
            (prev_o.0, prev_o.1),
            (cur_o.0, cur_o.1),
            rgb,
            0.85,
            2.2,
            alpha,
            true,
        );
        fb.line_aa(
            (prev_i.0, prev_i.1),
            (cur_i.0, cur_i.1),
            rgb,
            0.55,
            1.0,
            alpha * 0.65,
            true,
        );
        if ticks && k.is_multiple_of(4) {
            fb.line_aa(
                (cur_i.0, cur_i.1),
                (cur_o.0, cur_o.1),
                rgb,
                0.65,
                1.2,
                alpha * 0.85,
                true,
            );
        }
        prev_o = cur_o;
        prev_i = cur_i;
    }
}

fn dyson_core_gpu(fb: &mut PixelFb, p: &Proj, state: &SceneState, t: f32) {
    let pal = theme::pal();
    let prim = resolve_rgb(state.accent);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let white = color_rgb(pal.text);
    // 3 counter-rotating concentric geodesic containment rings.
    draw_gimbal_ring_gpu(fb, p, 1.38, (t * 0.55, t * 0.30, 0.25), sec, true);
    draw_gimbal_ring_gpu(
        fb,
        p,
        1.08,
        (-t * 0.78, 0.9 + t * 0.4, -t * 0.35),
        prim,
        true,
    );
    draw_gimbal_ring_gpu(
        fb,
        p,
        0.78,
        (FRAC_PI_2 + t * 1.1, -t * 0.6, t * 0.7),
        warn,
        false,
    );
    // Spinning faceted energy octahedron core.
    let raw = [
        V3(0.0, 0.48, 0.0),
        V3(0.0, -0.48, 0.0),
        V3(0.46, 0.0, 0.0),
        V3(-0.46, 0.0, 0.0),
        V3(0.0, 0.0, 0.46),
        V3(0.0, 0.0, -0.46),
    ];
    let scr: [(f32, f32, f32); 6] =
        std::array::from_fn(|i| p.map(rot_xyz(raw[i], t * 1.3, -t * 0.9, t * 0.5)));
    const EDGES: [(usize, usize); 12] = [
        (0, 2),
        (0, 3),
        (0, 4),
        (0, 5),
        (1, 2),
        (1, 3),
        (1, 4),
        (1, 5),
        (2, 4),
        (4, 3),
        (3, 5),
        (5, 2),
    ];
    for (a, b) in EDGES {
        fb.line_aa(
            (scr[a].0, scr[a].1),
            (scr[b].0, scr[b].1),
            alert,
            0.9,
            2.8,
            0.92,
            true,
        );
    }
    let c = p.map(V3(0.0, 0.0, 0.0));
    let pulse = 1.0 + 0.16 * (t * 3.5).sin();
    fb.dot_glow(c.0, c.1, warn, 0.0, 24.0 * pulse, 0.55, true);
    fb.dot_glow(c.0, c.1, white, 2.2 * pulse, 7.5 * pulse, 0.96, true);
}

fn dyson_core_braille(grid: &mut BrailleGrid, p: &Proj, state: &SceneState, t: f32) {
    let pal = theme::pal();
    for (rad, angs, col) in [
        (1.38f32, (t * 0.55, t * 0.30, 0.25), pal.secondary),
        (1.08, (-t * 0.78, 0.9 + t * 0.4, -t * 0.35), state.accent),
        (0.78, (FRAC_PI_2 + t * 1.1, -t * 0.6, t * 0.7), pal.warn),
    ] {
        let pt = |k: usize| {
            let (s, c) = (TAU * k as f32 / 40.0).sin_cos();
            p.map(rot_xyz(V3(c * rad, 0.0, s * rad), angs.0, angs.1, angs.2))
        };
        let mut prev = pt(0);
        for k in 1..=40 {
            let cur = pt(k);
            grid.line(
                (f64::from(prev.0), f64::from(prev.1)),
                (f64::from(cur.0), f64::from(cur.1)),
                col,
                3,
            );
            prev = cur;
        }
    }
}

// ── 4. KERR BLACK HOLE (GRAVITY WELL + ACCRETION + POLAR JETS) ───────────────

fn funnel_pt(r: f32, ang: f32) -> V3 {
    let dip = -0.82 / (r + 0.22) + 0.44;
    V3(r * ang.cos(), dip, r * ang.sin())
}

fn black_hole_gpu(fb: &mut PixelFb, p: &Proj, state: &SceneState, t: f32) {
    let pal = theme::pal();
    let sec = color_rgb(pal.secondary);
    let prim = resolve_rgb(state.accent);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let white = color_rgb(pal.text);
    // Warped spacetime funnel rings & radial geodesics.
    for ring in 0..8usize {
        let r = 0.38 + ring as f32 * 0.16;
        let col = mix_rgb(warn, sec, ring as f32 / 7.0);
        let mut prev = p.map(funnel_pt(r, 0.0));
        for k in 1..=48 {
            let cur = p.map(funnel_pt(r, TAU * k as f32 / 48.0));
            let a = (0.34 + cur.2 * 0.20).clamp(0.16, 0.72);
            fb.line_aa((prev.0, prev.1), (cur.0, cur.1), col, 0.55, 1.0, a, true);
            prev = cur;
        }
    }
    for m in 0..16usize {
        let ang = TAU * m as f32 / 16.0;
        let mut prev = p.map(funnel_pt(0.36, ang));
        for k in 1..=12 {
            let cur = p.map(funnel_pt(0.36 + k as f32 * 0.10, ang));
            fb.line_aa((prev.0, prev.1), (cur.0, cur.1), sec, 0.45, 0.6, 0.30, true);
            prev = cur;
        }
    }
    draw_black_hole_accretion_gpu(fb, p, t, prim, warn, alert, white);
}

fn draw_black_hole_accretion_gpu(
    fb: &mut PixelFb,
    p: &Proj,
    t: f32,
    prim: [u8; 3],
    warn: [u8; 3],
    alert: [u8; 3],
    white: [u8; 3],
) {
    // Swirling relativistic accretion disk arcs around the photon sphere.
    for band in 0..5usize {
        let r = 0.44 + band as f32 * 0.13;
        let spin = t * (2.6 - band as f32 * 0.32);
        let col = if band < 2 {
            warn
        } else {
            mix_rgb(warn, alert, (band - 1) as f32 / 4.0)
        };
        for arc in 0..3usize {
            let a0 = spin + arc as f32 * (TAU / 3.0);
            let mut prev = p.map(V3(r * a0.cos(), 0.16, r * a0.sin()));
            for s in 1..=16 {
                let a = a0 + s as f32 * 0.085;
                let cur = p.map(V3(r * a.cos(), 0.16, r * a.sin()));
                let frac = s as f32 / 16.0;
                fb.line_aa(
                    (prev.0, prev.1),
                    (cur.0, cur.1),
                    col,
                    0.85,
                    2.4,
                    frac * 0.88,
                    true,
                );
                prev = cur;
            }
        }
    }
    // Event horizon dark core + blazing photon ring + twin relativistic polar jets.
    let ctr = p.map(V3(0.0, 0.16, 0.0));
    let eh_r = (p.scale * 0.29).max(6.0);
    fb.ring_aa(ctr.0, ctr.1, eh_r, white, 1.0, 3.8, 0.95, true);
    fb.ring_aa(ctr.0, ctr.1, eh_r * 1.18, warn, 0.8, 3.0, 0.72, true);
    for sign in [-1.0f32, 1.0] {
        let tip = p.map(V3(0.0, 0.16 + sign * 1.38, 0.0));
        fb.line_aa((ctr.0, ctr.1), (tip.0, tip.1), prim, 1.0, 4.2, 0.78, true);
        fb.line_aa((ctr.0, ctr.1), (tip.0, tip.1), white, 0.55, 1.8, 0.88, true);
        let knot_d = ((t * 1.1 + if sign > 0.0 { 0.0 } else { 0.5 }).fract()) * 1.30;
        let knot = p.map(V3(0.0, 0.16 + sign * (0.25 + knot_d), 0.0));
        fb.dot_glow(knot.0, knot.1, white, 1.5, 5.2, 0.92, true);
    }
}

fn black_hole_braille(grid: &mut BrailleGrid, p: &Proj, _state: &SceneState, _t: f32) {
    let pal = theme::pal();
    for ring in 0..6usize {
        let r = 0.40 + ring as f32 * 0.20;
        let mut prev = p.map(funnel_pt(r, 0.0));
        for k in 1..=32 {
            let cur = p.map(funnel_pt(r, TAU * k as f32 / 32.0));
            grid.line(
                (f64::from(prev.0), f64::from(prev.1)),
                (f64::from(cur.0), f64::from(cur.1)),
                if ring < 2 { pal.warn } else { pal.secondary },
                2,
            );
            prev = cur;
        }
    }
    let a = p.map(V3(0.0, -1.2, 0.0));
    let b = p.map(V3(0.0, 1.5, 0.0));
    grid.line(
        (f64::from(a.0), f64::from(a.1)),
        (f64::from(b.0), f64::from(b.1)),
        pal.primary,
        3,
    );
}

// ── 5. 4D HOPF FIBRATION (24 INTERLOCKING VILLARCEAU FIBERS) ─────────────────

fn hopf_pt(eta: f32, xi1: f32, xi2: f32) -> V3 {
    let (se, ce) = eta.sin_cos();
    let (s1, c1) = xi1.sin_cos();
    let (s2, c2) = xi2.sin_cos();
    let x1 = c1 * se;
    let x2 = s1 * se;
    let x3 = c2 * ce;
    let x4 = s2 * ce;
    let denom = (1.35 - x4).max(0.28);
    let s = 1.04 / denom;
    V3(x1 * s, x3 * s, x2 * s)
}

fn hopf_gpu(fb: &mut PixelFb, p: &Proj, state: &SceneState, t: f32) {
    let pal = theme::pal();
    let cols = [
        resolve_rgb(state.accent),
        color_rgb(pal.secondary),
        color_rgb(pal.warn),
        color_rgb(pal.alert),
    ];
    let fibers = 24usize;
    let steps = 40usize;
    for f in 0..fibers {
        let layer = f % 3;
        let eta = 0.44 + layer as f32 * 0.30;
        let phase = TAU * f as f32 / fibers as f32 + t * 0.28;
        let c0 = cols[f % cols.len()];
        let c1 = cols[(f + 1) % cols.len()];
        let rgb = mix_rgb(c0, c1, (f as f32 / fibers as f32).fract());
        let mut prev = p.map(hopf_pt(eta, phase, 0.0));
        for s in 1..=steps {
            let psi = TAU * s as f32 / steps as f32;
            let cur = p.map(hopf_pt(eta, phase + psi, psi));
            let a = (0.34 + cur.2 * 0.26).clamp(0.18, 0.88);
            fb.line_aa((prev.0, prev.1), (cur.0, cur.1), rgb, 0.65, 1.5, a, true);
            prev = cur;
        }
    }
}

fn hopf_braille(grid: &mut BrailleGrid, p: &Proj, state: &SceneState, t: f32) {
    let pal = theme::pal();
    let inks = [state.accent, pal.secondary, pal.warn];
    for f in 0..15usize {
        let eta = 0.48 + (f % 3) as f32 * 0.28;
        let phase = TAU * f as f32 / 15.0 + t * 0.28;
        let mut prev = p.map(hopf_pt(eta, phase, 0.0));
        for s in 1..=28 {
            let psi = TAU * s as f32 / 28.0;
            let cur = p.map(hopf_pt(eta, phase + psi, psi));
            grid.line(
                (f64::from(prev.0), f64::from(prev.1)),
                (f64::from(cur.0), f64::from(cur.1)),
                inks[f % inks.len()],
                2,
            );
            prev = cur;
        }
    }
}
