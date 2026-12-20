//! Holographic Kernel Memory Manifold, Ring-0 Privilege Torus & Polymorphic ROP-Chain Cascades.
use super::{BattlePhase, BattleSnap, OpsecColors, breach::spinning_ring, lerp_rgb, sim};
use crate::{
    holo::{
        fb::{PixelFb, bayer4},
        stage25d::fill_scan_quad,
    },
    scenes::SceneState,
    theme::{self, BAR, MUTED, TEXT, write},
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use std::f32::consts::{PI, TAU};

const GRID_COLS: usize = 16;
const GRID_ROWS: usize = 10;
const VERT_COLS: usize = GRID_COLS + 1;
const VERT_ROWS: usize = GRID_ROWS + 1;
const VERTS: usize = VERT_COLS * VERT_ROWS;
const CANARY_ROW: usize = 3;
const STRIP_W: u16 = 24;
const MANIFOLD_W: f32 = 3.55;
const MANIFOLD_Z_FAR: f32 = 1.05;
const MANIFOLD_Z_NEAR: f32 = -1.15;
const ASLR_TOP_Y: f32 = 0.96;
const TORUS_CTR: P3 = (0.0, 1.38, 0.24);
const TORUS_MAJ: f32 = 0.56;
const TORUS_MIN: f32 = 0.15;
const GATE_ORBIT: f32 = 0.80;
const MITIGATIONS: [&str; 8] = [
    "ASLR", "CANARY", "DEP", "SMEP", "SMAP", "KPTI", "CFI", "PAC",
];

type P2 = (f32, f32);
type P3 = (f32, f32, f32);
type Rgb = [u8; 3];

#[inline(always)]
fn hi_res(fb: &PixelFb) -> bool {
    fb.w >= 180 && fb.h >= 110
}

fn fill_holo_quad(fb: &mut PixelFb, q: [P2; 4], rgb: Rgb, alpha: f32) {
    if !hi_res(fb) {
        fb.fill_quad_over(q, rgb, alpha);
        return;
    }
    let al = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    fill_scan_quad(fb, q, rgb, al);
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
    let wide = body.width >= 78 && body.height >= 14;
    let canvas_w = if wide {
        body.width.saturating_sub(STRIP_W)
    } else {
        body.width
    };
    let canvas = Rect::new(body.x, body.y, canvas_w, body.height);
    super::present_pixel_view(buf, canvas, state, snap, cols, 4, |fb| {
        draw_scene(fb, snap, cols);
    });
    if wide {
        let strip = Rect::new(body.x + canvas_w, body.y, STRIP_W, body.height);
        draw_strip(buf, strip, snap, cols, state.ascii, state.reduced_color);
    }
}

#[derive(Clone, Copy)]
struct Cam3D {
    cx: f32,
    cy: f32,
    focal: f32,
    sin_y: f32,
    cos_y: f32,
    sin_p: f32,
    cos_p: f32,
    unit: f32,
}

impl Cam3D {
    fn new(w: f32, h: f32, time: f32) -> Self {
        let yaw = (time * 0.24).sin() * 0.14;
        let pitch = 0.44 + (time * 0.17).cos() * 0.025;
        let (sin_y, cos_y) = yaw.sin_cos();
        let (sin_p, cos_p) = pitch.sin_cos();
        Self {
            cx: w * 0.5,
            cy: h * 0.54,
            focal: (w * 0.67).min(h * 1.16),
            sin_y,
            cos_y,
            sin_p,
            cos_p,
            unit: (w.min(h) / 420.0).clamp(0.45, 1.65),
        }
    }

    #[inline(always)]
    fn project(&self, p: P3) -> (P2, f32) {
        let dy = p.1 - 0.36;
        let x1 = p.0 * self.cos_y + p.2 * self.sin_y;
        let z1 = p.2 * self.cos_y - p.0 * self.sin_y;
        let y2 = dy * self.cos_p + z1 * self.sin_p;
        let z2 = z1 * self.cos_p - dy * self.sin_p;
        let depth = (3.85 + z2).max(0.65);
        let persp = self.focal / depth;
        ((self.cx + x1 * persp, self.cy - y2 * persp), depth)
    }

    #[inline(always)]
    fn scale_at(&self, depth: f32) -> f32 {
        (self.focal / depth.max(0.65)) * 0.0052
    }
}

struct SceneParams {
    corruption: [[f32; GRID_COLS]; GRID_ROWS],
    roll: P2,
    tilt: P2,
    gadget_ticks: [P2; 4],
    aslr_u: f32,
    aslr_x: f32,
    wave_prog: f32,
    wave_r: f32,
    wave_active: bool,
    breach_stress: f32,
    exposure: f32,
    wave_seed: u64,
    aslr_col: Rgb,
    hotspots: [(f32, f32); 4],
}

impl SceneParams {
    fn new(snap: &BattleSnap, cols: &OpsecColors) -> Self {
        let travel = ((snap.tick % 180) as f32) / 90.0;
        let aslr_u = 0.06 + 0.88 * (1.0 - (travel - 1.0).abs());
        let (wave_active, wave_prog) = containment_wave(snap);
        let wave_r = if wave_active {
            0.22 + wave_prog * 2.55
        } else {
            -1.0
        };
        let aslr_col = if cols.red_theme {
            lerp_rgb(cols.patch, cols.white, 0.34)
        } else {
            lerp_rgb(cols.secondary, [88, 246, 255], 0.52)
        };
        let wave_seed = sim::mix64(snap.seed ^ u64::from(snap.wave));
        let hotspots = build_hotspots(wave_seed);
        let mut params = Self {
            corruption: [[0.0; GRID_COLS]; GRID_ROWS],
            roll: (0.14 * (snap.time * 0.45).cos()).sin_cos(),
            tilt: (0.44 + 0.06 * (snap.time * 0.65).sin()).sin_cos(),
            gadget_ticks: spinning_ring(snap.time * 1.4),
            aslr_u,
            aslr_x: (aslr_u - 0.5) * MANIFOLD_W,
            wave_prog,
            wave_r,
            wave_active,
            breach_stress: ring0_stress(snap),
            exposure: heap_exposure(snap),
            wave_seed,
            aslr_col,
            hotspots,
        };
        params.corruption = std::array::from_fn(|row| {
            std::array::from_fn(|col| cell_corruption(col, row, &params))
        });
        params
    }
}

fn build_hotspots(wave_seed: u64) -> [(f32, f32); 4] {
    std::array::from_fn(|bank| {
        let h = sim::mix64(wave_seed ^ (bank as u64 * 0x9e37_79b9));
        let u = (bank as f32 + 0.25 + 0.50 * sim::unit_f32(h)) * 0.25;
        let v = 0.42 + 0.46 * sim::unit_f32(h >> 24);
        (u, v)
    })
}

#[derive(Clone, Copy)]
struct ApexSpire {
    tip: P3,
    hot: f32,
    active: bool,
}

impl Default for ApexSpire {
    fn default() -> Self {
        Self {
            tip: (0.0, 0.0, 0.0),
            hot: 0.0,
            active: false,
        }
    }
}

fn containment_wave(snap: &BattleSnap) -> (bool, f32) {
    if snap.phase == BattlePhase::CounterSurge {
        (true, snap.phase_t.clamp(0.0, 1.0))
    } else if snap.strike_pulse > 0.01 {
        (true, (1.0 - snap.strike_pulse).clamp(0.0, 1.0))
    } else if snap.phase == BattlePhase::Patched && snap.phase_t < 0.25 {
        (true, 0.78 + snap.phase_t * 0.88)
    } else {
        (false, 0.0)
    }
}

fn ring0_stress(snap: &BattleSnap) -> f32 {
    if snap.strike_pulse > 0.15 {
        return (1.0 - snap.strike_pulse) * 0.16;
    }
    match snap.phase {
        BattlePhase::Recon => 0.0,
        BattlePhase::FirewallDrill => 0.16 + 0.30 * snap.phase_t,
        BattlePhase::BreachSpike => 0.58 + 0.38 * snap.phase_t,
        BattlePhase::GlitchAlert => 0.96,
        BattlePhase::CounterSurge => (0.50 * (1.0 - snap.phase_t)).max(0.0),
        BattlePhase::Patched => 0.0,
    }
}

fn heap_exposure(snap: &BattleSnap) -> f32 {
    match snap.phase {
        BattlePhase::Recon => 0.08,
        BattlePhase::FirewallDrill => 0.28 + 0.40 * snap.phase_t,
        BattlePhase::BreachSpike => 0.68 + 0.32 * snap.phase_t,
        BattlePhase::GlitchAlert | BattlePhase::CounterSurge => 1.0,
        BattlePhase::Patched => 0.0,
    }
}

fn dep_lock(snap: &BattleSnap) -> f32 {
    match snap.phase {
        BattlePhase::CounterSurge | BattlePhase::Patched => 1.0,
        _ => snap.strike_pulse,
    }
}

fn compromised(snap: &BattleSnap, i: usize) -> bool {
    let sector = (i + snap.wave as usize) % MITIGATIONS.len();
    snap.phase.is_danger()
        && snap.strike_pulse <= 0.15
        && (sector.is_multiple_of(3) || snap.firewall[i % 4] < 36.0)
}

#[inline(always)]
fn manifold_xz(u: f32, v: f32) -> (f32, f32) {
    (
        (u - 0.5) * MANIFOLD_W,
        MANIFOLD_Z_FAR + (MANIFOLD_Z_NEAR - MANIFOLD_Z_FAR) * v,
    )
}

fn manifold_y(u: f32, v: f32, p: &SceneParams, time: f32) -> f32 {
    let (x, z) = manifold_xz(u, v);
    let ripple = 0.036 * (u * 7.2 + time * 1.15).sin() * (v * 5.4 - time * 0.85).cos();
    ripple + wave_lift(x, z, p)
}

fn wave_lift(x: f32, z: f32, p: &SceneParams) -> f32 {
    if p.wave_active {
        let dist = x.hypot(z - 0.24);
        let band = (1.0 - ((dist - p.wave_r).abs() / 0.24)).clamp(0.0, 1.0);
        band * band * 0.075 * (1.0 - p.wave_prog * 0.6)
    } else {
        0.0
    }
}

fn hotspot_proximity(u: f32, v: f32, hotspots: &[(f32, f32); 4]) -> f32 {
    let mut best = 0.0_f32;
    for &(hu, hv) in hotspots {
        let d = ((u - hu) * 1.45).hypot(v - hv);
        let influence = (1.0 - d / 0.30).clamp(0.0, 1.0);
        best = best.max(influence);
    }
    best
}

fn cell_corruption(col: usize, row: usize, p: &SceneParams) -> f32 {
    if row < CANARY_ROW || p.exposure <= 0.01 {
        return 0.0;
    }
    let u = (col as f32 + 0.5) / GRID_COLS as f32;
    let v = (row as f32 + 0.5) / GRID_ROWS as f32;
    let noise = sim::unit_f32(sim::mix64(p.wave_seed ^ (row * GRID_COLS + col) as u64));
    let cluster = hotspot_proximity(u, v, &p.hotspots);
    let score = cluster * 0.80 + (1.0 - noise) * 0.46;
    let threshold = 1.06 - p.exposure * 0.48;
    let raw = ((score - threshold) * 2.55).clamp(0.0, 1.0);
    if raw <= 0.02 {
        return 0.0;
    }
    let (x, z) = manifold_xz(u, v);
    raw * containment_suppress(x, z, p)
}

fn containment_suppress(x: f32, z: f32, p: &SceneParams) -> f32 {
    if !p.wave_active {
        return 1.0;
    }
    let dist = x.hypot(z - 0.24);
    ((dist - p.wave_r) * 4.5 + 0.5).clamp(0.0, 1.0)
}

fn draw_scene(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    if fb.w < 6 || fb.h < 6 {
        return;
    }
    let cam = Cam3D::new(fb.w as f32, fb.h as f32, snap.time);
    let params = SceneParams::new(snap, cols);
    draw_backdrop(fb, &cam, snap, cols);
    let verts = build_manifold_verts(&cam, &params, snap.time);
    draw_manifold_cells(fb, &verts, &params, snap, cols);
    draw_manifold_wireframe(fb, &verts, cols);
    draw_kernel_pins(fb, &cam, &params, snap, cols);
    draw_canary_fence(fb, &cam, &params, snap, cols);
    let apexes = draw_heap_spires(fb, &cam, &params, snap, cols);
    draw_containment_floor_wave(fb, &cam, &params, snap, cols);
    draw_ring0_torus(fb, &cam, &params, snap, cols);
    draw_aslr_curtain(fb, &cam, &params, snap, cols);
    draw_rop_cascades(fb, &cam, &params, &apexes, snap, cols);
    fb.draw_hud_ticks(lerp_rgb(cols.grid, cols.primary, 0.5));
}

// ── 1. CYBERSPACE VOID BACKDROP & TACTICAL COMPASS HALO ──────────────────────

fn draw_backdrop(fb: &mut PixelFb, cam: &Cam3D, snap: &BattleSnap, cols: &OpsecColors) {
    let cross_col = lerp_rgb(cols.grid, cols.secondary, 0.35);
    let step = (fb.w / 11).clamp(26, 84);
    if fb.w >= 48 && fb.h >= 24 {
        draw_void_crosses(fb, step, cross_col);
    }
    let (tc, tdepth) = cam.project(TORUS_CTR);
    let rad = (cam.focal * 0.96 / tdepth).min(fb.h as f32 * 0.34);
    let ring_col = lerp_rgb(cols.grid, cols.primary, 0.45);
    if rad > 10.0 {
        fb.ring_aa(tc.0, tc.1, rad, ring_col, 0.45, 0.0, 0.22, false);
        fb.ring_aa(tc.0, tc.1, rad * 1.18, cols.grid, 0.4, 0.0, 0.14, false);
        draw_compass_ticks(fb, tc, rad, snap.time, ring_col);
    }
    let horizon_col = lerp_rgb(cols.grid, cols.secondary, 0.32);
    for k in 0..=4 {
        let u = k as f32 * 0.25;
        let (x, z) = manifold_xz(u, 0.0);
        let (a, _) = cam.project((x, 0.0, z));
        let (b, _) = cam.project((x * 1.18, 0.06, z + 0.95));
        fb.line_aa(a, b, horizon_col, 0.45, 0.0, 0.14, false);
    }
}

fn draw_void_crosses(fb: &mut PixelFb, step: usize, col: Rgb) {
    let max_y = (fb.h * 56) / 100;
    for y in (step / 2..max_y).step_by(step) {
        for x in (step / 2..fb.w).step_by(step) {
            let alpha = (0.22 * 256.0) as u32;
            fb.blend_span_u8(y, x.saturating_sub(2), x + 3, col, alpha);
            // The center pixel gets both strokes.
            for uy in y.saturating_sub(2)..y + 3 {
                fb.blend_over_u8(x, uy, col, alpha);
            }
        }
    }
}

fn draw_compass_ticks(fb: &mut PixelFb, ctr: P2, rad: f32, time: f32, col: Rgb) {
    for (i, (s, c)) in spinning_ring::<24>(time * 0.05).into_iter().enumerate() {
        let len = if i % 6 == 0 { 7.0 } else { 3.5 };
        let a = (ctr.0 + c * (rad - len), ctr.1 + s * (rad - len));
        let b = (ctr.0 + c * (rad + 2.0), ctr.1 + s * (rad + 2.0));
        fb.line_aa(a, b, col, 0.45, 0.0, 0.30, false);
    }
}

// ── 2. SWEEPING 16×10 TRANSLUCENT HOLOGRAPHIC VIRTUAL MEMORY MANIFOLD ────────

#[derive(Clone, Copy, Default)]
struct ManifoldVertex {
    top: P2,
    bottom: P2,
}

fn build_manifold_verts(cam: &Cam3D, p: &SceneParams, time: f32) -> [ManifoldVertex; VERTS] {
    let mut out = [ManifoldVertex::default(); VERTS];
    let columns: [(f32, f32); VERT_COLS] = std::array::from_fn(|c| {
        let u = c as f32 / GRID_COLS as f32;
        (manifold_xz(u, 0.0).0, 0.036 * (u * 7.2 + time * 1.15).sin())
    });
    for r in 0..VERT_ROWS {
        let v = r as f32 / GRID_ROWS as f32;
        let z = manifold_xz(0.0, v).1;
        let row_wave = (v * 5.4 - time * 0.85).cos();
        for (c, &(x, col_wave)) in columns.iter().enumerate() {
            let y = col_wave * row_wave + wave_lift(x, z, p);
            let vertex = &mut out[r * VERT_COLS + c];
            vertex.top = cam.project((x, y, z)).0;
            if r == GRID_ROWS || c == 0 || c == GRID_COLS {
                vertex.bottom = cam.project((x, y - 0.11, z)).0;
            }
        }
    }
    out
}

fn draw_manifold_cells(
    fb: &mut PixelFb,
    verts: &[ManifoldVertex; VERTS],
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    for row in 0..GRID_ROWS {
        let base = if row < CANARY_ROW {
            lerp_rgb(cols.secondary, cols.primary, 0.48)
        } else if snap.phase == BattlePhase::Patched {
            cols.patch
        } else {
            lerp_rgb(cols.grid, cols.secondary, 0.55)
        };
        for col in 0..GRID_COLS {
            let quad = cell_quad(verts, col, row);
            let hot = p.corruption[row][col];
            let (tint, alpha) = cell_tint(col, row, hot, p, base, cols);
            fill_holo_quad(fb, quad, tint, alpha);
            if hot > 0.22 || row < CANARY_ROW {
                draw_cell_hatch(fb, quad, tint, alpha * 1.05);
            }
        }
    }
}

#[inline(always)]
fn cell_quad(verts: &[ManifoldVertex; VERTS], col: usize, row: usize) -> [P2; 4] {
    let i0 = row * VERT_COLS + col;
    let i1 = (row + 1) * VERT_COLS + col;
    [
        verts[i0].top,
        verts[i0 + 1].top,
        verts[i1 + 1].top,
        verts[i1].top,
    ]
}

fn cell_tint(
    col: usize,
    row: usize,
    hot: f32,
    p: &SceneParams,
    base: Rgb,
    cols: &OpsecColors,
) -> (Rgb, f32) {
    let bayer = bayer4(col, row);
    if hot > 0.06 {
        let col_rgb = lerp_rgb(cols.danger_dim, cols.danger, (hot * 1.15).min(1.0));
        return (col_rgb, 0.11 + 0.16 * hot + 0.03 * bayer);
    }
    let (x, z) = manifold_xz(
        (col as f32 + 0.5) / GRID_COLS as f32,
        (row as f32 + 0.5) / GRID_ROWS as f32,
    );
    let swept = p.wave_active && x.hypot(z - 0.24) < p.wave_r;
    if swept {
        let fade = (1.0 - p.wave_prog * 0.52).max(0.28);
        return (cols.patch, (0.12 + 0.08 * bayer) * fade);
    }
    let kernel = row < CANARY_ROW;
    let alpha = if kernel {
        0.10 + 0.06 * bayer
    } else {
        0.06 + 0.05 * bayer
    };
    (base, alpha)
}

fn draw_cell_hatch(fb: &mut PixelFb, q: [P2; 4], col: Rgb, alpha: f32) {
    let m0 = mid2(q[0], q[3]);
    let m1 = mid2(q[1], q[2]);
    fb.line_aa(m0, m1, col, 0.45, 0.0, alpha.clamp(0.06, 0.28), false);
}

fn draw_manifold_wireframe(fb: &mut PixelFb, verts: &[ManifoldVertex; VERTS], cols: &OpsecColors) {
    let grid_col = lerp_rgb(cols.grid, cols.secondary, 0.65);
    let edge_col = lerp_rgb(cols.secondary, cols.primary, 0.70);
    draw_manifold_rows(fb, verts, grid_col, edge_col);
    draw_manifold_cols(fb, verts, grid_col, edge_col);
    draw_manifold_skirt_front(fb, verts, edge_col);
    draw_manifold_skirt_sides(fb, verts, edge_col);
}

fn draw_manifold_rows(
    fb: &mut PixelFb,
    verts: &[ManifoldVertex; VERTS],
    grid_col: Rgb,
    edge_col: Rgb,
) {
    for r in 0..VERT_ROWS {
        let border = r == 0 || r == GRID_ROWS;
        let col = if border { edge_col } else { grid_col };
        let alpha = if border {
            0.82
        } else {
            0.28 + 0.24 * (r as f32 / GRID_ROWS as f32)
        };
        for c in 0..GRID_COLS {
            let a = verts[r * VERT_COLS + c].top;
            let b = verts[r * VERT_COLS + c + 1].top;
            fb.line_aa(a, b, col, 0.5, 0.0, alpha, border);
        }
    }
}

fn draw_manifold_cols(
    fb: &mut PixelFb,
    verts: &[ManifoldVertex; VERTS],
    grid_col: Rgb,
    edge_col: Rgb,
) {
    for c in 0..VERT_COLS {
        let border = c == 0 || c == GRID_COLS;
        let col = if border { edge_col } else { grid_col };
        let alpha = if border { 0.76 } else { 0.36 };
        for r in 0..GRID_ROWS {
            let a = verts[r * VERT_COLS + c].top;
            let b = verts[(r + 1) * VERT_COLS + c].top;
            fb.line_aa(a, b, col, 0.5, 0.0, alpha, border);
        }
    }
}

fn draw_manifold_skirt_front(fb: &mut PixelFb, verts: &[ManifoldVertex; VERTS], edge_col: Rgb) {
    let front = &verts[GRID_ROWS * VERT_COLS..];
    draw_skirt(fb, front.iter(), edge_col, 0.38, 0.30);
}

fn draw_manifold_skirt_sides(fb: &mut PixelFb, verts: &[ManifoldVertex; VERTS], edge_col: Rgb) {
    for c in [0, GRID_COLS] {
        draw_skirt(
            fb,
            verts[c..].iter().step_by(VERT_COLS),
            edge_col,
            0.24,
            0.22,
        );
    }
}

fn draw_skirt<'a>(
    fb: &mut PixelFb,
    vertices: impl Iterator<Item = &'a ManifoldVertex>,
    edge_col: Rgb,
    vertical: f32,
    horizontal: f32,
) {
    let mut prev = None;
    for &ManifoldVertex { top, bottom } in vertices {
        fb.line_aa(top, bottom, edge_col, 0.45, 0.0, vertical, false);
        if let Some(last) = prev {
            fb.line_aa(last, bottom, edge_col, 0.45, 0.0, horizontal, false);
        }
        prev = Some(bottom);
    }
}

fn draw_kernel_pins(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    for row in 0..CANARY_ROW {
        for col in (row % 2..GRID_COLS).step_by(2) {
            let u = (col as f32 + 0.5) / GRID_COLS as f32;
            let v = (row as f32 + 0.5) / GRID_ROWS as f32;
            let (x, z) = manifold_xz(u, v);
            let y0 = manifold_y(u, v, p, snap.time);
            let pulse = 0.5 + 0.5 * (snap.time * 2.6 + (col * 3 + row) as f32).sin();
            let h = 0.05 + 0.06 * pulse;
            let (a, _) = cam.project((x, y0, z));
            let (b, _) = cam.project((x, y0 + h, z));
            let tint = lerp_rgb(cols.secondary, cols.primary, pulse);
            fb.line_aa(a, b, tint, 0.45, 0.6, 0.52, true);
            fb.pixel_blip(b.0, b.1, tint, cols.white, 0);
        }
    }
}

// ── 3. STACK CANARY CRYPTOGRAPHIC LASER FENCE ────────────────────────────────

fn draw_canary_fence(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    let v = CANARY_ROW as f32 / GRID_ROWS as f32;
    let base_h = 0.15 + 0.11 * (snap.integrity * 0.01);
    let tint = lerp_rgb(
        cols.warn,
        cols.danger_hot,
        (p.breach_stress * 0.42).min(0.42),
    );
    let samples = if hi_res(fb) { 36usize } else { 18 };
    let mut prev_b = (0.0, 0.0);
    let mut prev_t = (0.0, 0.0);
    let mut prev_w = (0.0, 0.0);
    for i in 0..=samples {
        let u = i as f32 / samples as f32;
        let (x, z) = manifold_xz(u, v);
        let y0 = manifold_y(u, v, p, snap.time);
        let strain = canary_strain(u, p, snap);
        let crest = y0 + base_h + strain;
        let wave = y0 + base_h * (0.52 + 0.32 * (u * 20.0 + snap.time * 4.4).sin());
        let (pb, _) = cam.project((x, y0, z));
        let (pt, _) = cam.project((x, crest, z));
        let (pw, _) = cam.project((x, wave, z));
        if i > 0 {
            fill_holo_quad(
                fb,
                [prev_t, pt, pb, prev_b],
                tint,
                0.11 + 0.06 * snap.auto_pulse,
            );
            fb.line_aa(prev_b, pb, cols.warn, 0.5, 0.9, 0.60, true);
            fb.line_aa(prev_t, pt, tint, 0.65, 1.5, 0.88, true);
            fb.line_aa(prev_w, pw, cols.white, 0.45, 0.7, 0.48, true);
        }
        prev_b = pb;
        prev_t = pt;
        prev_w = pw;
    }
    draw_canary_nodes(fb, cam, p, snap, cols, v, base_h);
}

fn canary_strain(u: f32, p: &SceneParams, snap: &BattleSnap) -> f32 {
    let harmonic = 0.026 * (u * TAU * 4.0 - snap.time * 3.2).sin();
    let ripple = if p.breach_stress > 0.22 {
        0.045 * p.breach_stress * (u * TAU * 11.0 + snap.time * 12.0).sin()
    } else {
        0.0
    };
    harmonic + ripple
}

fn draw_canary_nodes(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
    v: f32,
    base_h: f32,
) {
    for k in 0..=8 {
        let u = k as f32 / 8.0;
        let (x, z) = manifold_xz(u, v);
        let y0 = manifold_y(u, v, p, snap.time);
        let strain = canary_strain(u, p, snap);
        let (pb, _) = cam.project((x, y0, z));
        let (pt, d) = cam.project((x, y0 + base_h + strain, z));
        let s = cam.scale_at(d);
        fb.line_aa(pb, pt, cols.warn, 0.45, 0.6, 0.58, true);
        fb.dot_glow(pt.0, pt.1, cols.warn, 1.15 * s, 3.4 * s, 0.94, true);
        fb.pixel_blip(pt.0, pt.1, cols.warn, cols.white, 0);
        let near_col = (k * (GRID_COLS - 1)) / 8;
        if p.corruption[CANARY_ROW][near_col] > 0.30 || p.breach_stress > 0.72 && k % 2 == 1 {
            draw_micro_sparks(
                fb,
                pt,
                10.5 * cam.unit,
                snap.seed ^ k as u64,
                snap.tick,
                cols.danger_hot,
            );
        }
    }
}

// ── 4. HEAP-SPRAY TRANSLUCENT HOLOGRAPHIC ENERGY SPIRES & DATA NEEDLES ───────

fn draw_heap_spires(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) -> [ApexSpire; 4] {
    let mut apexes = [ApexSpire::default(); 4];
    for row in CANARY_ROW..GRID_ROWS {
        for col in 0..GRID_COLS {
            let hot = p.corruption[row][col];
            if hot <= 0.05 && !(col + row).is_multiple_of(2) {
                continue;
            }
            let u = (col as f32 + 0.5) / GRID_COLS as f32;
            let v = (row as f32 + 0.5) / GRID_ROWS as f32;
            let (x, z) = manifold_xz(u, v);
            let y0 = manifold_y(u, v, p, snap.time);
            if hot > 0.05 {
                let height = 0.12 + hot * hot * 0.56 + hot * 0.16 * v;
                let base = (x, y0, z);
                let tip = (x, y0 + height, z);
                let phase = (snap.time * 1.55 + (row * GRID_COLS + col) as f32 * 0.27).fract();
                draw_energy_spire(fb, cam, base, tip, hot, phase, cols);
                record_apex(&mut apexes, col * 4 / GRID_COLS, tip, hot);
            } else {
                draw_calm_lattice_node(fb, cam, (x, y0, z), p, snap, cols);
            }
        }
    }
    apexes
}

fn record_apex(apexes: &mut [ApexSpire; 4], bank: usize, tip: P3, hot: f32) {
    let slot = &mut apexes[bank.min(3)];
    if hot > 0.28 && (!slot.active || hot > slot.hot) {
        *slot = ApexSpire {
            tip,
            hot,
            active: true,
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_energy_spire(
    fb: &mut PixelFb,
    cam: &Cam3D,
    base: P3,
    tip: P3,
    hot: f32,
    phase: f32,
    cols: &OpsecColors,
) {
    let (pb, _) = cam.project(base);
    let (pt, dt) = cam.project(tip);
    let ink = lerp_rgb(cols.warn, cols.danger, (hot * 1.35).min(1.0));
    let core = lerp_rgb(cols.danger_hot, cols.white, 0.58);
    let half_w = ((pb.1 - pt.1) * 0.055).clamp(1.2, 5.4) * cam.unit;
    draw_ground_ellipse(fb, cam, base, 0.052 + 0.036 * hot, ink, 0.65);
    if hot > 0.55 {
        draw_ground_ellipse(fb, cam, base, 0.095 + 0.03 * hot, cols.danger_hot, 0.36);
    }
    // Ultra-slender translucent glow sheath (ZERO opaque blocky bricks!).
    fb.fill_tri_over((pb.0 - half_w, pb.1), pb, pt, ink, 0.17 + 0.08 * hot);
    fb.fill_tri_over(
        (pb.0 + half_w, pb.1),
        pb,
        pt,
        cols.danger_hot,
        0.10 + 0.06 * hot,
    );
    // Razor-crisp vertical data-needle core filament + white-hot inner spine.
    fb.line_aa(pb, pt, ink, 0.65 * cam.unit, 2.2 * cam.unit, 0.88, true);
    fb.line_aa(pb, pt, core, 0.42, 0.6, 0.94, true);
    draw_spire_strata(fb, pb, pt, half_w, phase, cols.white);
    let st = cam.scale_at(dt);
    fb.dot_glow(pt.0, pt.1, cols.danger, 1.35 * st, 4.5 * st, 0.96, true);
    fb.pixel_blip(pt.0, pt.1, cols.danger_hot, cols.white, 1);
    if hot > 0.55 {
        fb.ring_aa(pt.0, pt.1, 4.0 * st, cols.danger_hot, 0.45, 0.7, 0.60, true);
    }
}

fn draw_spire_strata(fb: &mut PixelFb, pb: P2, pt: P2, half_w: f32, phase: f32, white: Rgb) {
    for k in 0..2 {
        let frac = (phase + k as f32 * 0.5).fract();
        let px = pb.0 + (pt.0 - pb.0) * frac;
        let py = pb.1 + (pt.1 - pb.1) * frac;
        let tw = half_w * (1.15 - frac * 0.55);
        fb.line_aa((px - tw, py), (px + tw, py), white, 0.45, 0.5, 0.66, true);
    }
}

fn draw_ground_ellipse(fb: &mut PixelFb, cam: &Cam3D, center: P3, rad: f32, col: Rgb, alpha: f32) {
    let (mut prev, _) = cam.project((center.0 + rad, center.1, center.2));
    for &(s, c) in &unit_circle!(12)[1..] {
        let (cur, _) = cam.project((center.0 + c * rad, center.1, center.2 + s * rad));
        fb.line_aa(prev, cur, col, 0.45, 0.0, alpha, true);
        prev = cur;
    }
}

fn draw_calm_lattice_node(
    fb: &mut PixelFb,
    cam: &Cam3D,
    pos: P3,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    let (pt, _) = cam.project(pos);
    let fresh_collapse = p.wave_active && (pos.0.hypot(pos.2 - 0.24) - p.wave_r).abs() < 0.24;
    if fresh_collapse {
        let (top, _) = cam.project((pos.0, pos.1 + 0.16, pos.2));
        fb.line_aa(pt, top, cols.patch, 0.52, 1.5, 0.88, true);
        fb.dot_glow(top.0, top.1, cols.white, 1.1, 3.0, 0.92, true);
        return;
    }
    let tone = if snap.phase == BattlePhase::Patched || p.wave_active {
        cols.patch
    } else {
        cols.secondary
    };
    fb.blend_laser(pt.0 as usize, pt.1 as usize, tone, 0.72);
}

// ── 5. DEP/NX HOLOGRAPHIC CONTAINMENT WAVE ON THE MANIFOLD ───────────────────

fn draw_containment_floor_wave(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    if !p.wave_active {
        return;
    }
    let fade = (1.0 - p.wave_prog * 0.80).clamp(0.16, 1.0);
    let r_outer = p.wave_r;
    let r_inner = (p.wave_r - 0.28).max(0.05);
    let mut prev_o = (0.0, 0.0);
    let mut prev_i = (0.0, 0.0);
    let mut prev_in = false;
    let circle: &[P2] = if hi_res(fb) {
        unit_circle!(40)
    } else {
        unit_circle!(20)
    };
    for (k, &dir) in circle.iter().enumerate() {
        let (po, pi, inside) = wave_ring_pts(cam, dir, r_outer, r_inner, p, snap.time);
        if k > 0 && (inside || prev_in) {
            fb.fill_quad_over([prev_o, po, pi, prev_i], cols.patch, 0.24 * fade);
            fb.line_aa(
                prev_o,
                po,
                cols.patch,
                1.0 * cam.unit,
                2.8 * cam.unit,
                0.92 * fade,
                true,
            );
            fb.line_aa(prev_o, po, cols.white, 0.48, 0.8, 0.96 * fade, true);
        }
        prev_o = po;
        prev_i = pi;
        prev_in = inside;
    }
}

fn wave_ring_pts(
    cam: &Cam3D,
    (s, c): P2,
    r_out: f32,
    r_in: f32,
    p: &SceneParams,
    time: f32,
) -> (P2, P2, bool) {
    let rx = c * r_out;
    let rz = 0.24 + s * r_out;
    let half_w = MANIFOLD_W * 0.52;
    let inside =
        rx.abs() <= half_w + 0.14 && (MANIFOLD_Z_NEAR - 0.12..=MANIFOLD_Z_FAR + 0.12).contains(&rz);
    let xo = rx.clamp(-half_w, half_w);
    let zo = rz.clamp(MANIFOLD_Z_NEAR, MANIFOLD_Z_FAR);
    let xi = (c * r_in).clamp(-half_w, half_w);
    let zi = (0.24 + s * r_in).clamp(MANIFOLD_Z_NEAR, MANIFOLD_Z_FAR);
    let uo = xo / MANIFOLD_W + 0.5;
    let vo = (zo - MANIFOLD_Z_FAR) / (MANIFOLD_Z_NEAR - MANIFOLD_Z_FAR);
    let yo = manifold_y(uo, vo, p, time) + 0.02;
    (
        cam.project((xo, yo, zo)).0,
        cam.project((xi, yo, zi)).0,
        inside,
    )
}

// ── 6. RING-0 KERNEL PRIVILEGE TORUS / TWISTED PHASE-RIBBON MANIFOLD ─────────

const ZERO_ANGLE: P2 = (0.0, 1.0);

fn torus_world((su, cu): P2, (sv, cv): P2, r_maj: f32, r_min: f32, p: &SceneParams) -> P3 {
    let ring = r_maj + r_min * cv;
    let lx = ring * cu;
    let ly = r_min * sv;
    let lz = ring * su;
    let (sr, cr) = p.roll;
    let (st, ct) = p.tilt;
    let rx = lx * cr - ly * sr;
    let ry = lx * sr + ly * cr;
    let ty = ry * ct + lz * st;
    let tz = lz * ct - ry * st;
    (TORUS_CTR.0 + rx, TORUS_CTR.1 + ty, TORUS_CTR.2 + tz)
}

fn draw_ring0_torus(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    draw_torus_meridians(fb, cam, p, snap.time, cols);
    draw_torus_phase_ribbons(fb, cam, p, snap, cols);
    if p.breach_stress > 0.30 {
        draw_torus_breach_arcs(fb, cam, p, snap, cols);
    }
    draw_torus_packets(fb, cam, p, snap, cols);
    draw_mitigation_gates(fb, cam, p, snap, cols);
    if p.wave_active {
        draw_torus_shockwave(fb, cam, p, cols);
    }
}

fn draw_torus_meridians(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    time: f32,
    cols: &OpsecColors,
) {
    let ring_col = lerp_rgb(cols.secondary, cols.danger, p.breach_stress * 0.42);
    let r_min = TORUS_MIN * (1.0 + p.breach_stress * 0.14);
    for u in spinning_ring::<16>(time * 0.22) {
        let (mut prev, mut pd) = cam.project(torus_world(u, ZERO_ANGLE, TORUS_MAJ, r_min, p));
        for &v in &unit_circle!(16)[1..] {
            let (cur, cd) = cam.project(torus_world(u, v, TORUS_MAJ, r_min, p));
            let depth_fade = ((4.6 - (pd + cd) * 0.5) * 0.22).clamp(0.09, 0.30);
            fb.line_aa(prev, cur, ring_col, 0.45, 0.0, depth_fade, true);
            prev = cur;
            pd = cd;
        }
    }
    draw_torus_guide_rings(fb, cam, p, ring_col);
}

fn draw_torus_guide_rings(fb: &mut PixelFb, cam: &Cam3D, p: &SceneParams, col: Rgb) {
    for r in [TORUS_MAJ - TORUS_MIN * 0.78, TORUS_MAJ + TORUS_MIN * 0.78] {
        let (mut prev, _) = cam.project(torus_world(ZERO_ANGLE, ZERO_ANGLE, r, 0.0, p));
        for &u in &unit_circle!(48)[1..] {
            let (cur, _) = cam.project(torus_world(u, ZERO_ANGLE, r, 0.0, p));
            fb.line_aa(prev, cur, col, 0.45, 0.0, 0.34, true);
            prev = cur;
        }
    }
}

fn draw_torus_phase_ribbons(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    let steps = if hi_res(fb) { 84usize } else { 42 };
    let (s18, c18) = 0.18_f32.sin_cos();
    for strand in 0..4usize {
        let split = if strand % 2 == 1 {
            p.breach_stress * 0.105
        } else {
            -p.breach_stress * 0.032
        };
        let r_maj = TORUS_MAJ + split;
        let r_min = TORUS_MIN * (1.0 + p.breach_stress * 0.22 * (strand % 2) as f32);
        let col = strand_color(strand, p, snap, cols);
        let highlight = lerp_rgb(col, cols.white, 0.50);
        let mut prev_a = (0.0, 0.0);
        let mut prev_b = (0.0, 0.0);
        for s in 0..=steps {
            let f = s as f32 / steps as f32;
            let u = f * TAU + snap.time * (0.46 + strand as f32 * 0.04);
            let harmonic = strand_harmonic(strand, u, p, snap.time);
            let v = f * TAU * 2.0 + strand as f32 * (TAU * 0.25) + snap.time * 1.35 + harmonic;
            let u = u.sin_cos();
            let (sv, cv) = v.sin_cos();
            let v_next = (sv * c18 + cv * s18, cv * c18 - sv * s18);
            let (pa, da) = cam.project(torus_world(u, (sv, cv), r_maj, r_min, p));
            let (pb, _) = cam.project(torus_world(u, v_next, r_maj, r_min, p));
            if s > 0 {
                let front = ((4.5 - da) * 0.52).clamp(0.24, 0.96);
                fill_holo_quad(fb, [prev_a, pa, pb, prev_b], col, 0.13 * front);
                fb.line_aa(
                    prev_a,
                    pa,
                    col,
                    0.62 * cam.unit,
                    1.5 * cam.unit,
                    0.88 * front,
                    true,
                );
                fb.line_aa(prev_b, pb, highlight, 0.42, 0.5, 0.62 * front, true);
            }
            prev_a = pa;
            prev_b = pb;
        }
    }
}

fn strand_color(strand: usize, p: &SceneParams, snap: &BattleSnap, cols: &OpsecColors) -> Rgb {
    if p.wave_active {
        return lerp_rgb(cols.patch, cols.white, 0.28 * (strand % 2) as f32);
    }
    let base = match strand {
        0 => cols.primary,
        1 => cols.secondary,
        2 => lerp_rgb(cols.primary, cols.white, 0.30),
        _ => cols.patch,
    };
    if strand % 2 == 1 && p.breach_stress > 0.2 {
        lerp_rgb(base, cols.danger, (p.breach_stress * 1.15).min(1.0))
    } else if snap.phase == BattlePhase::GlitchAlert && strand == 2 {
        lerp_rgb(base, cols.danger_hot, 0.72)
    } else {
        base
    }
}

fn strand_harmonic(strand: usize, u: f32, p: &SceneParams, time: f32) -> f32 {
    if p.breach_stress < 0.18 || strand.is_multiple_of(2) {
        return 0.0;
    }
    let w1 = (u * 7.0 + time * 9.5 + strand as f32).sin() * 0.36;
    let w2 = (u * 13.0 - time * 6.2).cos() * 0.18;
    (w1 + w2) * p.breach_stress
}

fn draw_torus_breach_arcs(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    let arcs = 2 + (p.breach_stress * 3.0) as usize;
    for k in 0..arcs {
        let seed = sim::mix64(snap.seed ^ (snap.tick / 2) ^ (k as u64 * 0x9e37));
        let u0 = sim::unit_f32(seed) * TAU;
        let u1 = u0 + PI + (sim::unit_f32(seed >> 16) - 0.5) * 1.1;
        let a3 = torus_world(u0.sin_cos(), ZERO_ANGLE, TORUS_MAJ - TORUS_MIN, 0.0, p);
        let b3 = torus_world(u1.sin_cos(), ZERO_ANGLE, TORUS_MAJ - TORUS_MIN, 0.0, p);
        draw_jagged_arc3d(fb, cam, a3, b3, seed, cols.danger, cols.danger_hot);
    }
}

fn draw_jagged_arc3d(fb: &mut PixelFb, cam: &Cam3D, a: P3, b: P3, seed: u64, col: Rgb, hot: Rgb) {
    let segs = 7usize;
    let (mut prev, _) = cam.project(a);
    for i in 1..=segs {
        let t = i as f32 / segs as f32;
        let env = (t * PI).sin();
        let h = sim::mix64(seed ^ (i as u64 * 0x517c));
        let jx = (sim::unit_f32(h) - 0.5) * 0.22 * env;
        let jy = (sim::unit_f32(h >> 20) - 0.5) * 0.22 * env;
        let jz = (sim::unit_f32(h >> 40) - 0.5) * 0.18 * env;
        let pt3 = (
            a.0 + (b.0 - a.0) * t + jx,
            a.1 + (b.1 - a.1) * t + jy,
            a.2 + (b.2 - a.2) * t + jz,
        );
        let (cur, _) = cam.project(pt3);
        fb.line_aa(prev, cur, col, 0.65 * cam.unit, 2.2 * cam.unit, 0.84, true);
        fb.line_aa(prev, cur, hot, 0.40, 0.4, 0.92, true);
        prev = cur;
    }
}

fn draw_torus_packets(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    for i in 0..8usize {
        let strand = i % 4;
        let speed = 0.55 + (strand as f32) * 0.12;
        let f = (snap.time * speed + i as f32 * 0.137).fract();
        let tainted = p.breach_stress > 0.35 && strand % 2 == 1;
        let col = if tainted { cols.danger_hot } else { cols.white };
        let halo = if tainted { cols.danger } else { cols.primary };
        let u_head = f * TAU + snap.time * (0.46 + strand as f32 * 0.04);
        let v_head = f * TAU * 2.0 + strand as f32 * (TAU * 0.25) + snap.time * 1.35;
        let mut prev = cam
            .project(torus_world(
                (u_head - 0.18).sin_cos(),
                (v_head - 0.36).sin_cos(),
                TORUS_MAJ,
                TORUS_MIN,
                p,
            ))
            .0;
        let mut head = prev;
        let mut hd = 3.5;
        for step in 1..=3 {
            let back = (3 - step) as f32 * 0.06;
            let (cur, d) = cam.project(torus_world(
                (u_head - back).sin_cos(),
                (v_head - back * 2.0).sin_cos(),
                TORUS_MAJ,
                TORUS_MIN,
                p,
            ));
            fb.line_aa(
                prev,
                cur,
                halo,
                0.68 * cam.unit,
                1.5 * cam.unit,
                0.32 * step as f32,
                true,
            );
            prev = cur;
            head = cur;
            hd = d;
        }
        let s = cam.scale_at(hd);
        fb.dot_glow(head.0, head.1, halo, 1.4 * s, 3.8 * s, 0.96, true);
        fb.pixel_blip(head.0, head.1, halo, col, 1);
    }
}

fn draw_mitigation_gates(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    let mut prev = (0.0, 0.0);
    let ring_col = lerp_rgb(cols.grid, cols.primary, 0.55);
    for (k, &u) in unit_circle!(48).iter().enumerate() {
        let (pt, _) = cam.project(torus_world(u, ZERO_ANGLE, GATE_ORBIT, 0.0, p));
        if k > 0 && k % 2 == 0 {
            fb.line_aa(prev, pt, ring_col, 0.45, 0.0, 0.34, true);
        }
        prev = pt;
    }
    let ticks = spinning_ring::<4>(snap.time * 0.6);
    let gates = spinning_ring::<{ MITIGATIONS.len() }>(snap.time * 0.16);
    for (i, u) in gates.into_iter().enumerate() {
        let pos3 = torus_world(u, ZERO_ANGLE, GATE_ORBIT, 0.0, p);
        let (pt, d) = cam.project(pos3);
        let s = cam.scale_at(d);
        let bad = compromised(snap, i);
        draw_gate_node(fb, pt, s, i, bad, p.wave_active, snap.time, &ticks, cols);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_gate_node(
    fb: &mut PixelFb,
    pt: P2,
    s: f32,
    idx: usize,
    bad: bool,
    surge: bool,
    time: f32,
    ticks: &[P2; 4],
    cols: &OpsecColors,
) {
    let col = if bad {
        cols.danger
    } else if surge {
        cols.patch
    } else {
        cols.primary
    };
    let r1 = (4.2 * s).max(2.0);
    fb.ring_aa(pt.0, pt.1, r1, col, 0.5, 0.7, 0.84, true);
    if bad {
        let pulse = (time * 2.8 + idx as f32 * 0.31).fract();
        fb.ring_aa(
            pt.0,
            pt.1,
            r1 * (1.55 + pulse * 1.15),
            cols.danger,
            0.55,
            1.0,
            (1.0 - pulse) * 0.86,
            true,
        );
        fb.dot_glow(pt.0, pt.1, cols.danger_hot, 1.6 * s, 4.4 * s, 0.98, true);
    } else {
        fb.dot_glow(pt.0, pt.1, col, 1.3 * s, 3.2 * s, 0.92, true);
    }
    fb.pixel_blip(pt.0, pt.1, col, cols.white, 1);
    for &(st, ct) in ticks {
        let a = (pt.0 + ct * (r1 + 1.0), pt.1 + st * (r1 + 1.0));
        let b = (pt.0 + ct * (r1 + 3.6 * s), pt.1 + st * (r1 + 3.6 * s));
        fb.line_aa(a, b, col, 0.45, 0.0, 0.68, true);
    }
}

fn draw_torus_shockwave(fb: &mut PixelFb, cam: &Cam3D, p: &SceneParams, cols: &OpsecColors) {
    let fade = (1.0 - p.wave_prog).clamp(0.14, 1.0);
    let r = TORUS_MAJ * 0.85 + p.wave_prog * 1.35;
    let mut prev_o = (0.0, 0.0);
    let mut prev_i = (0.0, 0.0);
    for (k, &u) in unit_circle!(36).iter().enumerate() {
        let (po, _) = cam.project(torus_world(u, ZERO_ANGLE, r, 0.0, p));
        let (pi, _) = cam.project(torus_world(u, ZERO_ANGLE, r * 0.86, 0.0, p));
        if k > 0 {
            fb.line_aa(
                prev_o,
                po,
                cols.patch,
                1.1 * cam.unit,
                3.2 * cam.unit,
                0.88 * fade,
                true,
            );
            fb.line_aa(prev_o, po, cols.white, 0.5, 0.8, 0.94 * fade, true);
            fb.line_aa(prev_i, pi, cols.patch, 0.55, 1.4, 0.52 * fade, true);
        }
        prev_o = po;
        prev_i = pi;
    }
}

// ── 7. SWEEPING TRANSLUCENT ASLR ENTROPY LASER CURTAIN ───────────────────────

fn draw_aslr_curtain(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    let y_far = manifold_y(p.aslr_u, 0.0, p, snap.time);
    let y_near = manifold_y(p.aslr_u, 1.0, p, snap.time);
    let boost = 0.03 * snap.auto_pulse;
    let bands = [
        (0.24, 0.14 + boost),
        (0.50, 0.085),
        (0.76, 0.042),
        (1.0, 0.016),
    ];
    let (near_b, _) = cam.project((p.aslr_x, y_near, MANIFOLD_Z_NEAR));
    let (mut fb0, _) = cam.project((p.aslr_x, y_far, MANIFOLD_Z_FAR));
    let mut nb0 = near_b;
    for (hi_f, a) in bands {
        let (fb1, _) = cam.project((p.aslr_x, y_far + hi_f * ASLR_TOP_Y, MANIFOLD_Z_FAR));
        let (nb1, _) = cam.project((p.aslr_x, y_near + hi_f * ASLR_TOP_Y, MANIFOLD_Z_NEAR));
        fill_holo_quad(fb, [fb1, nb1, nb0, fb0], p.aslr_col, a);
        (fb0, nb0) = (fb1, nb1);
    }
    let (near_t, _) = cam.project((p.aslr_x, y_near + ASLR_TOP_Y * 0.65, MANIFOLD_Z_NEAR));
    fb.line_aa(near_b, near_t, p.aslr_col, 0.55, 1.3, 0.44, true);
    draw_aslr_floor_beam(fb, cam, p, snap.time, cols);
    draw_aslr_hash_streaks(fb, cam, p, snap, cols);
}

fn draw_aslr_floor_beam(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    time: f32,
    cols: &OpsecColors,
) {
    let steps = 12usize;
    let mut prev = (0.0, 0.0);
    for i in 0..=steps {
        let v = i as f32 / steps as f32;
        let (x, z) = manifold_xz(p.aslr_u, v);
        let y = manifold_y(p.aslr_u, v, p, time) + 0.008;
        let (cur, _) = cam.project((x, y, z));
        if i > 0 {
            fb.line_aa(
                prev,
                cur,
                p.aslr_col,
                1.0 * cam.unit,
                2.8 * cam.unit,
                0.90,
                true,
            );
            fb.line_aa(prev, cur, cols.white, 0.45, 0.4, 0.94, true);
        }
        prev = cur;
    }
}

fn draw_aslr_hash_streaks(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    for k in 0..9usize {
        let h = sim::mix64(snap.seed ^ (snap.tick / 2) ^ (k as u64 * 0x7f4a));
        let v = sim::unit_f32(h);
        let (x, z) = manifold_xz(p.aslr_u, v);
        let y0 = manifold_y(p.aslr_u, v, p, snap.time);
        let lo = y0 + sim::unit_f32(h >> 16) * (ASLR_TOP_Y - 0.28);
        let hi = (lo + 0.10 + sim::unit_f32(h >> 32) * 0.18).min(y0 + ASLR_TOP_Y);
        let (a, _) = cam.project((x, lo, z));
        let (b, _) = cam.project((x, hi, z));
        let col = if k.is_multiple_of(3) {
            cols.white
        } else {
            p.aslr_col
        };
        fb.line_aa(a, b, col, 0.48, 0.8, 0.56, true);
    }
}

// ── 8. 3D POLYMORPHIC ROP-CHAIN LASER CASCADES & GADGET WAYPOINTS ────────────

fn draw_rop_cascades(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    apexes: &[ApexSpire; 4],
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    for (bank, spire) in apexes.iter().enumerate() {
        if !spire.active {
            continue;
        }
        let waypoints = rop_waypoints(spire.tip, bank, snap, p);
        draw_rop_chain(fb, cam, p, &waypoints, bank, snap, cols);
    }
}

fn rop_waypoints(origin: P3, bank: usize, snap: &BattleSnap, p: &SceneParams) -> [P3; 4] {
    let gate_ang = (bank as f32 * 0.25 + 0.12) * TAU + snap.time * 0.16;
    let target = torus_world(gate_ang.sin_cos(), ZERO_ANGLE, TORUS_MAJ, 0.0, p);
    let bob = 0.055 * (snap.time * 2.1 + bank as f32 * 1.7).sin();
    let sway = (bank as f32 - 1.5) * 0.22;
    let g1 = (
        origin.0 * 0.62 + sway * 0.35,
        (origin.1 + 0.32 + bob).min(0.95),
        origin.2 * 0.55 - 0.06,
    );
    let g2 = (
        target.0 * 0.68 + origin.0 * 0.24,
        1.06 - bob * 0.7,
        target.2 * 0.65 + origin.2 * 0.18,
    );
    [origin, g1, g2, target]
}

fn draw_rop_chain(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    pts: &[P3; 4],
    bank: usize,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    let mut severed = false;
    for hop in 0..3 {
        if severed {
            break;
        }
        severed = draw_rop_arc_hop(fb, cam, p, pts[hop], pts[hop + 1], bank, hop, snap, cols);
        if !severed && hop < 2 {
            draw_gadget_reticle(fb, cam, pts[hop + 1], bank * 2 + hop, &p.gadget_ticks, cols);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rop_arc_hop(
    fb: &mut PixelFb,
    cam: &Cam3D,
    p: &SceneParams,
    a: P3,
    b: P3,
    bank: usize,
    hop: usize,
    snap: &BattleSnap,
    cols: &OpsecColors,
) -> bool {
    let segs = if hi_res(fb) { 14usize } else { 7 };
    let mut prev3 = a;
    let (mut prev2, _) = cam.project(a);
    let pulse = (snap.time * 2.4 + bank as f32 * 0.31 - hop as f32 * 0.32).rem_euclid(1.3);
    for s in 1..=segs {
        let t = s as f32 / segs as f32;
        let cur3 = arc3d_point(a, b, t, bank);
        if let Some((pcut, flare_col)) = check_rop_intercept(cam, p, prev3, cur3, cols) {
            draw_rop_segment(fb, prev2, pcut, cam.unit, cols);
            draw_sever_flare(fb, pcut, cam.unit, flare_col, snap, bank + hop, cols.white);
            return true;
        }
        let (cur2, d) = cam.project(cur3);
        draw_rop_segment(fb, prev2, cur2, cam.unit, cols);
        if (t - pulse).abs() < 0.08 {
            draw_rop_packet(fb, prev2, cur2, cam.scale_at(d), cols);
        }
        prev3 = cur3;
        prev2 = cur2;
    }
    false
}

fn check_rop_intercept(
    cam: &Cam3D,
    p: &SceneParams,
    prev3: P3,
    cur3: P3,
    cols: &OpsecColors,
) -> Option<(P2, Rgb)> {
    if p.wave_active {
        let d = (cur3.0 - TORUS_CTR.0)
            .hypot(cur3.1 - TORUS_CTR.1)
            .hypot(cur3.2 - TORUS_CTR.2);
        let shield_r = TORUS_MAJ * 0.85 + p.wave_prog * 1.35;
        if d <= shield_r {
            return Some((cam.project(cur3).0, cols.patch));
        }
    }
    if cur3.1 <= ASLR_TOP_Y + 0.18 && crosses_aslr(prev3.0, cur3.0, p.aslr_x) {
        let cut = lerp_x_hit(prev3, cur3, p.aslr_x);
        return Some((cam.project(cut).0, p.aslr_col));
    }
    None
}

fn draw_rop_packet(fb: &mut PixelFb, prev: P2, cur: P2, sc: f32, cols: &OpsecColors) {
    fb.line_aa(prev, cur, cols.white, 0.85, 1.8, 0.96, true);
    fb.dot_glow(
        cur.0,
        cur.1,
        cols.danger_hot,
        1.6 * sc,
        4.8 * sc,
        0.98,
        true,
    );
    fb.pixel_blip(cur.0, cur.1, cols.danger_hot, cols.white, 1);
}

fn arc3d_point(a: P3, b: P3, t: f32, bank: usize) -> P3 {
    let bow = 4.0 * t * (1.0 - t);
    let side = if bank.is_multiple_of(2) { -0.09 } else { 0.09 };
    (
        a.0 + (b.0 - a.0) * t + side * bow,
        a.1 + (b.1 - a.1) * t + 0.08 * bow,
        a.2 + (b.2 - a.2) * t,
    )
}

#[inline(always)]
fn crosses_aslr(x0: f32, x1: f32, aslr_x: f32) -> bool {
    (x0 - aslr_x) * (x1 - aslr_x) <= 0.0 || (x1 - aslr_x).abs() < 0.055
}

fn lerp_x_hit(a: P3, b: P3, x: f32) -> P3 {
    let dx = b.0 - a.0;
    let t = if dx.abs() > 1e-4 {
        ((x - a.0) / dx).clamp(0.0, 1.0)
    } else {
        0.5
    };
    (a.0 + dx * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

fn draw_rop_segment(fb: &mut PixelFb, a: P2, b: P2, unit: f32, cols: &OpsecColors) {
    fb.line_aa(a, b, cols.danger, 0.85 * unit, 2.6 * unit, 0.64, true);
    fb.line_aa(a, b, cols.danger_hot, 0.48, 0.7, 0.95, true);
}

fn draw_gadget_reticle(
    fb: &mut PixelFb,
    cam: &Cam3D,
    pos: P3,
    idx: usize,
    ticks: &[P2; 4],
    cols: &OpsecColors,
) {
    let (pt, d) = cam.project(pos);
    let s = cam.scale_at(d);
    let rad = (5.0 * s).max(2.2);
    let accent = if idx.is_multiple_of(2) {
        cols.warn
    } else {
        cols.danger_hot
    };
    fb.ring_aa(pt.0, pt.1, rad, accent, 0.48, 0.8, 0.88, true);
    fb.ring_aa(pt.0, pt.1, rad * 1.55, accent, 0.42, 0.0, 0.34, true);
    fb.dot_glow(pt.0, pt.1, cols.danger, 1.2 * s, 3.0 * s, 0.94, true);
    fb.pixel_blip(pt.0, pt.1, accent, cols.white, 1);
    for &(st, ct) in ticks {
        let a = (pt.0 + ct * (rad * 0.65), pt.1 + st * (rad * 0.65));
        let b = (pt.0 + ct * (rad + 3.4 * s), pt.1 + st * (rad + 3.4 * s));
        fb.line_aa(a, b, accent, 0.45, 0.0, 0.74, true);
    }
    let tx = pt.0 + rad + 3.0 * s;
    let ty = pt.1 - 2.2 * s;
    fb.line_aa(
        (tx, ty),
        (tx + 9.5 * s, ty),
        cols.white,
        0.45,
        0.0,
        0.62,
        true,
    );
    fb.line_aa(
        (tx, ty + 2.6 * s),
        (tx + 5.5 * s, ty + 2.6 * s),
        accent,
        0.45,
        0.0,
        0.50,
        true,
    );
}

fn draw_sever_flare(
    fb: &mut PixelFb,
    pt: P2,
    unit: f32,
    flare_col: Rgb,
    snap: &BattleSnap,
    salt: usize,
    white: Rgb,
) {
    fb.dot_glow(pt.0, pt.1, flare_col, 2.4 * unit, 8.5 * unit, 0.98, true);
    fb.dot_glow(pt.0, pt.1, white, 1.2 * unit, 2.8 * unit, 1.0, true);
    let arm = 9.5 * unit;
    fb.line_aa(
        (pt.0 - arm, pt.1),
        (pt.0 + arm, pt.1),
        white,
        0.5,
        1.2,
        0.94,
        true,
    );
    fb.line_aa(
        (pt.0, pt.1 - arm * 0.7),
        (pt.0, pt.1 + arm * 0.7),
        flare_col,
        0.5,
        1.0,
        0.88,
        true,
    );
    draw_micro_sparks(
        fb,
        pt,
        17.0 * unit,
        snap.seed ^ salt as u64,
        snap.tick,
        flare_col,
    );
}

fn draw_micro_sparks(fb: &mut PixelFb, origin: P2, reach: f32, seed_in: u64, tick: u64, col: Rgb) {
    for k in 0..7u64 {
        let h = sim::mix64(seed_in ^ (tick / 2) ^ (k * 0x9e37));
        let (s, c) = (TAU * sim::unit_f32(h)).sin_cos();
        let len = reach * (0.28 + 0.72 * sim::unit_f32(h >> 24));
        let a = (origin.0 + c * len * 0.25, origin.1 + s * len * 0.25);
        let b = (origin.0 + c * len, origin.1 + s * len);
        fb.line_aa(a, b, col, 0.48, 0.7, 0.88, true);
    }
}

#[inline(always)]
fn mid2(a: P2, b: P2) -> P2 {
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
}

// ── 9. RIGHT 24-COLUMN `0-DAY KERNEL MATRIX` TELEMETRY STRIP ─────────────────

fn readout(buf: &mut Buffer, line: Rect, color: Color, value: std::fmt::Arguments<'_>) {
    use std::io::Write;
    let mut bytes = [0; STRIP_W as usize];
    let mut out = bytes.as_mut_slice();
    if out.write_fmt(value).is_ok() {
        let len = STRIP_W as usize - out.len();
        if let Ok(text) = std::str::from_utf8(&bytes[..len]) {
            write(buf, line, text, Style::default().fg(color));
        }
    }
}

fn strip_colors(cols: &OpsecColors, reduced: bool) -> (Color, Color, Color) {
    if reduced {
        let danger = if cols.red_theme {
            Color::Cyan
        } else {
            Color::Red
        };
        (Color::Green, danger, Color::Green)
    } else {
        (
            Color::Rgb(cols.primary[0], cols.primary[1], cols.primary[2]),
            cols.danger_color(),
            cols.patch_color(),
        )
    }
}

fn draw_strip(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    ascii: bool,
    reduced: bool,
) {
    theme::fill(buf, area, BAR);
    let (primary, danger, patch) = strip_colors(cols, reduced);
    write(
        buf,
        theme::row(area, 0),
        " 0-DAY KERNEL MATRIX",
        Style::default().fg(primary).add_modifier(Modifier::BOLD),
    );
    let rip = 0xffff_8800_0000u64 | (sim::mix64(snap.seed ^ (snap.tick / 3)) & 0x00ff_fff0);
    readout(
        buf,
        theme::row(area, 1),
        MUTED,
        format_args!(" RIP 0x{rip:012X}"),
    );
    let lock_pct = ((1.0 - ring0_stress(snap)) * 100.0).clamp(0.0, 100.0);
    let lock_col = if lock_pct < 45.0 { danger } else { primary };
    readout(
        buf,
        theme::row(area, 2),
        lock_col,
        format_args!(" RING-0 LOCK    {:>3.0}%", lock_pct),
    );
    draw_strip_bars(buf, area, snap, primary, danger, patch, ascii);
    draw_kill_chain(buf, area, snap, danger, patch);
    draw_mitigations(buf, area, snap, danger, patch);
}

fn draw_strip_bars(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    primary: Color,
    danger: Color,
    patch: Color,
    ascii: bool,
) {
    let bars = [
        (
            " ASLR ENTROPY",
            (42 + (snap.tick / 3 % 22) as u32).min(64),
            64,
            primary,
        ),
        (
            " CANARY WALL",
            (snap.integrity.round() as u32).min(100),
            100,
            patch,
        ),
        (
            " DEP/NX LOCK",
            (62 + (dep_lock(snap) * 38.0) as u32).min(100),
            100,
            patch,
        ),
        (
            " HEAP CLEAN",
            (100.0 - snap.threat * 65.0).clamp(12.0, 100.0) as u32,
            100,
            if snap.emergency > 0.5 { danger } else { patch },
        ),
    ];
    for (i, &(label, val, max, col)) in bars.iter().enumerate() {
        let y = 3 + i as u16 * 2;
        if y + 1 >= area.height {
            break;
        }
        write(buf, theme::row(area, y), label, Style::default().fg(TEXT));
        draw_bar_row(buf, theme::row(area, y + 1), val, max, col, ascii);
    }
}

fn draw_bar_row(buf: &mut Buffer, line: Rect, val: u32, max: u32, col: Color, ascii: bool) {
    let w = 13usize;
    let fill = ((val as usize * w) / max.max(1) as usize).min(w);
    let on = if ascii { '#' } else { '█' };
    let off = if ascii { '.' } else { '░' };
    for k in 0..w {
        buf[(line.x + 1 + k as u16, line.y)]
            .set_char(if k < fill { on } else { off })
            .set_fg(col);
    }
    readout(
        buf,
        Rect::new(line.x + 14, line.y, 10, 1),
        col,
        format_args!(" {val:>3}/{max}"),
    );
}

fn draw_kill_chain(buf: &mut Buffer, area: Rect, snap: &BattleSnap, danger: Color, patch: Color) {
    if area.height < 17 {
        return;
    }
    write(
        buf,
        theme::row(area, 12),
        " EXPLOIT KILL-CHAIN",
        Style::default().fg(MUTED),
    );
    let stages = [
        (" HEAP SPRAY", snap.threat > 0.45, "ACTIVE!", "PURGED "),
        (" ROP CHAIN ", snap.emergency > 0.35, "LINKING", "SEVERED"),
        (" PRIV ESC  ", snap.emergency > 0.65, "ALERT!!", "BLOCKED"),
        (
            " RING-0    ",
            ring0_stress(snap) > 0.55,
            "BREACH!",
            "LOCKED ",
        ),
    ];
    for (i, &(name, hot, bad, good)) in stages.iter().enumerate() {
        let y = 13 + i as u16;
        if y >= area.height {
            break;
        }
        let line = theme::row(area, y);
        write(buf, line, name, Style::default().fg(TEXT));
        let (tag, col) = if hot { (bad, danger) } else { (good, patch) };
        theme::right(
            buf,
            Rect {
                width: line.width - 1,
                ..line
            },
            tag,
            Style::default().fg(col).add_modifier(Modifier::BOLD),
        );
    }
}

fn draw_mitigations(buf: &mut Buffer, area: Rect, snap: &BattleSnap, danger: Color, patch: Color) {
    if area.height < 23 {
        return;
    }
    write(
        buf,
        theme::row(area, 18),
        " MITIGATION GATES",
        Style::default().fg(MUTED),
    );
    for (i, name) in MITIGATIONS.iter().enumerate() {
        let x = area.x + (i % 2) as u16 * 12;
        let y = area.y + 19 + (i / 2) as u16;
        let (mark, color) = if compromised(snap, i) {
            ("!", danger)
        } else {
            ("+", patch)
        };
        readout(
            buf,
            Rect::new(x, y, 12, 1),
            color,
            format_args!(" {mark} {name}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opsec::OpsecMode;
    use std::collections::BTreeMap;

    fn test_state(ascii: bool, reduced: bool, tick: u64) -> SceneState<'static> {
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
            opsec_ctrl: crate::opsec::OpsecCtrl {
                mode: OpsecMode::ZeroDay,
                ..Default::default()
            },
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
            accent: Color::Green,
            ascii,
            reduced_color: reduced,
            reactive: false,
            snapshots: EMPTY.get_or_init(BTreeMap::new),
        }
    }

    fn frame(snap: &BattleSnap, theme: crate::palette::ThemeId, w: usize, h: usize) -> PixelFb {
        let cols = OpsecColors::from_palette(theme.palette());
        let mut fb = PixelFb::default();
        fb.resize_fill_bg(w, h, cols.bg);
        draw_scene(&mut fb, snap, &cols);
        fb
    }

    #[test]
    fn crosses_and_compass_match_scalar_strokes() {
        let mut actual = PixelFb::default();
        let mut expected = PixelFb::default();
        let col = [227, 193, 53];
        let (ctr, rad, time) = ((92.2, 53.7), 41.3, 3.51);
        actual.resize_fill_bg(196, 111, [4, 7, 16]);
        expected.resize_fill_bg(196, 111, [4, 7, 16]);
        draw_void_crosses(&mut actual, 26, col);
        draw_compass_ticks(&mut actual, ctr, rad, time, col);
        for y in (13..expected.h * 56 / 100).step_by(26) {
            for x in (13..expected.w).step_by(26) {
                for d in 0..5 {
                    expected.blend_over(x + d - 2, y, col, 0.22);
                    expected.blend_over(x, y + d - 2, col, 0.22);
                }
            }
        }
        for i in 0..24 {
            let (s, c) = (i as f32 * TAU / 24.0 + time * 0.05).sin_cos();
            let len = if i % 6 == 0 { 7.0 } else { 3.5 };
            let point = |r: f32| (ctr.0 + c * r, ctr.1 + s * r);
            expected.line_aa(
                point(rad - len),
                point(rad + 2.0),
                col,
                0.45,
                0.0,
                0.30,
                false,
            );
        }
        assert!(actual.rgba == expected.rgba);
    }

    #[test]
    fn projected_skirts_match_independent_edge_projections() {
        let cols = OpsecColors::from_palette(crate::palette::ThemeId::PhosphorMint.palette());
        for tick in [96, 150] {
            let snap = sim::sample(42, tick, true, Default::default());
            let p = SceneParams::new(&snap, &cols);
            let cam = Cam3D::new(403.0, 243.0, snap.time);
            let verts = build_manifold_verts(&cam, &p, snap.time);
            let mut actual = PixelFb::default();
            let mut expected = PixelFb::default();
            actual.resize_fill_bg(403, 243, cols.bg);
            expected.resize_fill_bg(403, 243, cols.bg);
            draw_manifold_skirt_front(&mut actual, &verts, cols.primary);
            draw_manifold_skirt_sides(&mut actual, &verts, cols.primary);
            for (edge, count, vertical, horizontal) in [
                (0, GRID_COLS, 0.38, 0.30),
                (1, GRID_ROWS, 0.24, 0.22),
                (2, GRID_ROWS, 0.24, 0.22),
            ] {
                let mut prev = None;
                for i in 0..=count {
                    let t = i as f32 / count as f32;
                    let (u, v) = if edge == 0 {
                        (t, 1.0)
                    } else {
                        ((edge - 1) as f32, t)
                    };
                    let (x, z) = manifold_xz(u, v);
                    let y = manifold_y(u, v, &p, snap.time);
                    let top = cam.project((x, y, z)).0;
                    let bottom = cam.project((x, y - 0.11, z)).0;
                    expected.line_aa(top, bottom, cols.primary, 0.45, 0.0, vertical, false);
                    if let Some(last) = prev {
                        expected.line_aa(last, bottom, cols.primary, 0.45, 0.0, horizontal, false);
                    }
                    prev = Some(bottom);
                }
            }
            assert!(actual.rgba == expected.rgba);
            for (k, &dir) in p.gadget_ticks.iter().enumerate() {
                assert_eq!(dir, (k as f32 * PI * 0.5 + snap.time * 1.4).sin_cos());
            }
        }
    }

    #[test]
    fn renders_safely_across_viewports_and_color_modes() {
        let cols = OpsecColors::from_palette(crate::palette::ThemeId::PhosphorMint.palette());
        for (w, h) in [
            (0, 0),
            (1, 1),
            (6, 3),
            (10, 4),
            (70, 20),
            (77, 14),
            (78, 13),
            (78, 14),
            (130, 38),
            (360, 72),
        ] {
            for (ascii, reduced) in [(false, false), (true, false), (false, true), (true, true)] {
                crate::holo::kitty::suppress_frame();
                let area = Rect::new(3, 5, w, h);
                let mut buf = Buffer::empty(area);
                let state = test_state(ascii, reduced, 110);
                let snap = sim::sample(42, 110, true, state.opsec_ctrl);
                render(&mut buf, area, &state, &snap, &cols);
                if ascii {
                    assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
                }
            }
        }
    }

    #[test]
    fn phase_visuals_differ_across_recon_breach_and_counter() {
        let mut snap = sim::sample(42, 96, true, Default::default());
        snap.phase_t = 0.55;
        let [recon, breach, counter] = [
            BattlePhase::Recon,
            BattlePhase::BreachSpike,
            BattlePhase::CounterSurge,
        ]
        .map(|phase| {
            snap.phase = phase;
            frame(&snap, crate::palette::ThemeId::PhosphorMint, 400, 240)
        });
        for (name, a, b) in [
            ("recon-breach", &recon, &breach),
            ("breach-counter", &breach, &counter),
            ("counter-recon", &counter, &recon),
        ] {
            let delta = a
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .zip(b.rgba.as_chunks::<4>().0)
                .filter(|(x, y)| {
                    x[0].abs_diff(y[0]) > 18 || x[1].abs_diff(y[1]) > 18 || x[2].abs_diff(y[2]) > 18
                })
                .count();
            assert!(
                delta > a.w * a.h / 20,
                "{name}: only {delta} pixels differed meaningfully"
            );
        }
    }

    #[test]
    fn manual_strike_triggers_containment_delta_and_locks_ring0() {
        let mut snap = sim::sample(42, 96, true, Default::default());
        assert!(ring0_stress(&snap) > 0.6);
        let before = frame(&snap, crate::palette::ThemeId::CrimsonOps, 400, 240);
        assert_eq!(
            before.rgba,
            frame(&snap, crate::palette::ThemeId::CrimsonOps, 400, 240).rgba
        );
        snap.strike_pulse = 0.72;
        assert!(ring0_stress(&snap) < 0.2);
        let after = frame(&snap, crate::palette::ThemeId::CrimsonOps, 400, 240);
        let changed = before
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(after.rgba.as_chunks::<4>().0)
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            changed > before.w * before.h / 16,
            "only {changed} pixels changed"
        );
    }

    #[test]
    fn all_five_palettes_render_luminous_hologram_on_dark_void() {
        let snap = sim::sample(42, 110, true, Default::default());
        for theme in crate::palette::ThemeId::ALL {
            let cols = OpsecColors::from_palette(theme.palette());
            let fb = frame(&snap, theme, 360, 220);
            let lit = fb
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| {
                    px[0].abs_diff(cols.bg[0]) > 24
                        || px[1].abs_diff(cols.bg[1]) > 24
                        || px[2].abs_diff(cols.bg[2]) > 24
                })
                .count();
            assert!(lit > fb.w * fb.h / 12, "{theme:?}: only {lit} lit pixels");
            assert!(
                lit < fb.w * fb.h * 8 / 10,
                "{theme:?}: over-saturated ({lit} px)"
            );
        }
    }

    #[test]
    fn containment_wave_collapses_cells_behind_front() {
        let mut snap = sim::sample(42, 150, true, Default::default());
        assert_eq!(snap.phase, BattlePhase::CounterSurge);
        snap.phase_t = 0.45;
        let cols = OpsecColors::from_palette(crate::palette::ThemeId::PhosphorMint.palette());
        let p = SceneParams::new(&snap, &cols);
        assert!(p.wave_active);
        let near_torus = containment_suppress(0.0, 0.24, &p);
        let far_corner = containment_suppress(1.65, -1.10, &p);
        assert_eq!(near_torus, 0.0);
        assert!(far_corner > 0.9);
    }

    #[test]
    fn telemetry_strip_displays_kernel_matrix_and_mitigation_gates() {
        let cols = OpsecColors::from_palette(crate::palette::ThemeId::PhosphorMint.palette());
        let area = Rect::new(0, 0, 110, 30);
        let mut buf = Buffer::empty(area);
        let state = test_state(false, false, 110);
        let snap = sim::sample(42, 110, true, state.opsec_ctrl);
        crate::holo::kitty::suppress_frame();
        render(&mut buf, area, &state, &snap, &cols);
        let mut text = String::new();
        for y in 0..area.height {
            for x in (area.width - STRIP_W)..area.width {
                text.push_str(buf[(x, y)].symbol());
            }
            text.push('\n');
        }
        for needle in [
            "0-DAY KERNEL MATRIX",
            "RIP 0xFFFF88",
            "ASLR ENTROPY",
            "CANARY WALL",
            "DEP/NX LOCK",
            "HEAP CLEAN",
            "EXPLOIT KILL-CHAIN",
            "MITIGATION GATES",
            "SMEP",
            "KPTI",
        ] {
            assert!(text.contains(needle), "strip missing {needle:?}:\n{text}");
        }
    }
}
