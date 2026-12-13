use super::{BattlePhase, BattleSnap, OpsecColors, lerp_rgb, sim};
use crate::{
    holo::fb::PixelFb,
    scenes::SceneState,
    theme::{self, BAR, MUTED, TEXT, write},
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use std::f32::consts::TAU;

const COLS: usize = 18;
const ROWS: usize = 12;
const PAGES: usize = COLS * ROWS;
const STRIP_W: u16 = 22;
const CYAN: [u8; 3] = [72, 238, 255];

type P2 = (f32, f32);
type P3 = (f32, f32, f32);

#[derive(Clone, Copy)]
struct Page {
    quad: [P2; 4],
    center: P2,
    depth: f32,
    corruption: f32,
    nz: f32,
}

impl Page {
    const ZERO: Self = Self {
        quad: [(0.0, 0.0); 4],
        center: (0.0, 0.0),
        depth: 0.0,
        corruption: 0.0,
        nz: 0.0,
    };
}

struct Die {
    pages: [Page; PAGES],
    vault: P2,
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

fn draw_scene(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    if fb.w < 3 || fb.h < 3 {
        return;
    }
    let die = build_die(fb, snap);
    draw_die_base(fb, snap, cols);
    draw_pages(fb, &die, cols);
    draw_vault(fb, &die, snap, cols);
    draw_aslr_scan(fb, snap, cols);
    draw_rop_chains(fb, &die, snap, cols);
    draw_dep_lasers(fb, snap, cols);
    fb.draw_hud_ticks(lerp_rgb(cols.grid, cols.primary, 0.45));
}

fn build_die(fb: &PixelFb, snap: &BattleSnap) -> Die {
    let mut pages = [Page::ZERO; PAGES];
    for row in 0..ROWS {
        for col in 0..COLS {
            pages[row * COLS + col] = make_page(fb, snap, col, row);
        }
    }
    let (vault, _) = project_die(0.0, -2.15, 0.0, fb.w, fb.h, snap.time);
    Die { pages, vault }
}

fn make_page(fb: &PixelFb, snap: &BattleSnap, col: usize, row: usize) -> Page {
    let nx = col as f32 / (COLS - 1) as f32;
    let nz = row as f32 / (ROWS - 1) as f32;
    let x = (col as f32 - (COLS as f32 - 1.0) * 0.5) * 1.22;
    let z = (row as f32 - (ROWS as f32 - 1.0) * 0.5) * 1.22;
    let lift = 0.035 * (snap.time * 2.1 + nx * 5.0 + nz * 3.0).sin();
    let h = 0.49;
    let mut quad = [(0.0, 0.0); 4];
    let corners = [
        (x - h, z - h),
        (x + h, z - h),
        (x + h, z + h),
        (x - h, z + h),
    ];
    let mut depth = 0.0;
    for (i, &(cx, cz)) in corners.iter().enumerate() {
        let (p, d) = project_die(cx, lift, cz, fb.w, fb.h, snap.time);
        quad[i] = p;
        depth += d;
    }
    let (center, cd) = project_die(x, lift, z, fb.w, fb.h, snap.time);
    Page {
        quad,
        center,
        depth: depth * 0.25 + cd * 0.02,
        corruption: corruption_for(col, row, snap),
        nz,
    }
}

fn project_die(x: f32, y: f32, z: f32, w: usize, h: usize, time: f32) -> (P2, f32) {
    let yaw = 0.16 * (time * 0.11).sin();
    let pitch: f32 = 0.94;
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let x1 = x * cy + z * sy;
    let z1 = z * cy - x * sy;
    let y2 = y * cp - z1 * sp;
    let z2 = y * sp + z1 * cp;
    let depth = z2 + 4.0;
    let denom = (34.0 + depth).max(8.0);
    let scale = (w.min(h) as f32) * 1.58 / denom;
    let sx = w as f32 * 0.5 + x1 * scale;
    let sy2 = h as f32 * 0.58 + y2 * scale;
    ((sx, sy2), depth)
}

fn corruption_for(col: usize, row: usize, snap: &BattleSnap) -> f32 {
    let nx = col as f32 / (COLS - 1) as f32 - 0.5;
    let nz = row as f32 / (ROWS - 1) as f32 - 0.5;
    let wave_seed = sim::mix64(snap.seed ^ u64::from(snap.wave).wrapping_mul(0x45d9_f3b3));
    let noise = sim::unit_f32(sim::mix64(wave_seed ^ (row as u64 * 131 + col as u64 * 17)));
    let angle = sim::unit_f32(wave_seed ^ 0x51ab) * TAU;
    let axis = (nx * angle.cos() + nz * angle.sin() + 0.72) / 1.44;
    let front = (snap.time * 0.072 + sim::unit_f32(wave_seed >> 13)).fract() * 1.24;
    let exposed = (front - axis * 0.72 - noise * 0.28) * 3.4;
    let threat = (0.30 + snap.threat * 0.56 + snap.emergency * 0.20).clamp(0.0, 1.0);
    let raw = (exposed * threat).clamp(0.0, 1.0);
    let dep = dep_progress(snap);
    let u = ((nx + 0.5) * 0.68 + (nz + 0.5) * 0.32).clamp(0.0, 1.0);
    let restored = ((dep - u + 0.10) * 5.0).clamp(0.0, 1.0) * dep_alpha(snap);
    (raw * (1.0 - restored)).clamp(0.0, 1.0)
}

fn dep_progress(snap: &BattleSnap) -> f32 {
    if snap.strike_pulse > 0.04 {
        return (1.0 - snap.strike_pulse).clamp(0.0, 1.0);
    }
    if snap.phase == BattlePhase::CounterSurge {
        return snap.phase_t.clamp(0.0, 1.0);
    }
    if snap.phase == BattlePhase::Patched {
        return 1.0;
    }
    0.0
}

fn dep_alpha(snap: &BattleSnap) -> f32 {
    let phase: f32 = match snap.phase {
        BattlePhase::CounterSurge => 0.72,
        BattlePhase::Patched => 0.48,
        _ => 0.0,
    };
    phase.max(snap.strike_pulse.clamp(0.0, 1.0))
}

fn draw_die_base(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let corners = [
        project_die(-11.8, 0.20, -8.3, fb.w, fb.h, snap.time),
        project_die(11.8, 0.20, -8.3, fb.w, fb.h, snap.time),
        project_die(11.8, 0.20, 8.3, fb.w, fb.h, snap.time),
        project_die(-11.8, 0.20, 8.3, fb.w, fb.h, snap.time),
    ];
    let quad = [corners[0].0, corners[1].0, corners[2].0, corners[3].0];
    fill_quad(fb, quad, lerp_rgb(cols.bg, cols.grid, 0.45), 0.72);
    for i in 0..4 {
        let a = quad[i];
        let b = quad[(i + 1) & 3];
        fb.line_aa(a, b, cols.primary, 0.55, 1.4, 0.42, true);
    }
    draw_bus_traces(fb, snap, cols);
}

fn draw_bus_traces(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let trace = lerp_rgb(cols.primary, cols.secondary, 0.35);
    for lane in -2..=2 {
        let x = lane as f32 * 4.4;
        let (a, _) = project_die(x, 0.12, -8.0, fb.w, fb.h, snap.time);
        let (b, _) = project_die(x, 0.12, 8.0, fb.w, fb.h, snap.time);
        fb.line_aa(a, b, trace, 0.32, 1.1, 0.20, true);
    }
    for lane in -1..=1 {
        let z = lane as f32 * 4.2;
        let (a, _) = project_die(-11.0, 0.12, z, fb.w, fb.h, snap.time);
        let (b, _) = project_die(11.0, 0.12, z, fb.w, fb.h, snap.time);
        fb.line_aa(a, b, trace, 0.32, 1.1, 0.18, true);
    }
}

fn fill_quad(fb: &mut PixelFb, pts: [P2; 4], rgb: [u8; 3], alpha: f32) {
    let mut top = pts[0].1;
    let mut bottom = pts[0].1;
    for &p in &pts[1..] {
        top = top.min(p.1);
        bottom = bottom.max(p.1);
    }
    let y0 = (top.floor().max(0.0) as usize).min(fb.h);
    let y1 = (bottom.ceil().max(0.0) as usize).min(fb.h);
    for y in y0..y1 {
        fill_quad_row(fb, pts, y as f32 + 0.5, y, rgb, alpha);
    }
}

fn fill_quad_row(fb: &mut PixelFb, pts: [P2; 4], py: f32, y: usize, rgb: [u8; 3], alpha: f32) {
    let mut hits = [0.0f32; 4];
    let mut n = 0usize;
    for e in 0..4 {
        if let Some(x) = edge_hit(pts[e], pts[(e + 1) & 3], py) {
            hits[n] = x;
            n += 1;
        }
    }
    if n < 2 {
        return;
    }
    let (mut lo, mut hi) = (hits[0], hits[0]);
    for &x in &hits[1..n] {
        lo = lo.min(x);
        hi = hi.max(x);
    }
    let x0 = (lo.floor().max(0.0) as usize).min(fb.w);
    let x1 = (hi.ceil().max(0.0) as usize).min(fb.w);
    for x in x0..x1 {
        fb.blend_over(x, y, rgb, alpha);
    }
}

fn edge_hit(a: P2, b: P2, py: f32) -> Option<f32> {
    if (py < a.1.min(b.1)) || (py >= a.1.max(b.1)) {
        return None;
    }
    let dy = b.1 - a.1;
    if dy.abs() < 1e-6 {
        return None;
    }
    let t = (py - a.1) / dy;
    Some(a.0 + (b.0 - a.0) * t)
}

fn draw_pages(fb: &mut PixelFb, die: &Die, cols: &OpsecColors) {
    let mut order = [0usize; PAGES];
    for (i, slot) in order.iter_mut().enumerate() {
        *slot = i;
    }
    sort_pages(&mut order, &die.pages);
    for &idx in &order {
        draw_page(fb, &die.pages, idx, cols);
    }
}

fn sort_pages(order: &mut [usize; PAGES], pages: &[Page; PAGES]) {
    for i in 1..PAGES {
        let key = order[i];
        let depth = pages[key].depth;
        let mut j = i;
        while j > 0 && pages[order[j - 1]].depth < depth {
            order[j] = order[j - 1];
            j -= 1;
        }
        order[j] = key;
    }
}

fn draw_page(fb: &mut PixelFb, pages: &[Page; PAGES], idx: usize, cols: &OpsecColors) {
    let p = pages[idx];
    let glint = 0.08 + 0.10 * p.nz;
    let clean = lerp_rgb(cols.grid, cols.primary, glint);
    let hot = lerp_rgb(cols.danger, cols.danger_hot, p.corruption * 0.45);
    let color = lerp_rgb(clean, hot, p.corruption);
    fill_quad(fb, p.quad, color, 0.58 + p.corruption * 0.22);
    draw_page_edges(fb, p, color);
    if canary_barrier(pages, idx) {
        draw_canary(fb, p, cols);
    }
}

fn draw_page_edges(fb: &mut PixelFb, p: Page, color: [u8; 3]) {
    for i in 0..4 {
        let a = p.quad[i];
        let b = p.quad[(i + 1) & 3];
        fb.line_aa(a, b, color, 0.25, 0.35, 0.25 + p.corruption * 0.34, true);
    }
}

fn canary_barrier(pages: &[Page; PAGES], idx: usize) -> bool {
    if pages[idx].corruption < 0.18 || pages[idx].corruption > 0.86 {
        return false;
    }
    let row = idx / COLS;
    let col = idx % COLS;
    let neighbors = [
        (row.wrapping_sub(1), col, row > 0),
        (row + 1, col, row + 1 < ROWS),
        (row, col.wrapping_sub(1), col > 0),
        (row, col + 1, col + 1 < COLS),
    ];
    for &(r, c, valid) in &neighbors {
        if valid && pages[r * COLS + c].corruption < 0.08 {
            return true;
        }
    }
    false
}

fn draw_canary(fb: &mut PixelFb, p: Page, cols: &OpsecColors) {
    let color = lerp_rgb(cols.warn, cols.patch, 0.35 + p.corruption * 0.3);
    for i in 0..4 {
        let a = p.quad[i];
        let b = p.quad[(i + 1) & 3];
        fb.line_aa(a, b, color, 0.72, 2.2, 0.72, true);
    }
}

fn draw_vault(fb: &mut PixelFb, die: &Die, snap: &BattleSnap, cols: &OpsecColors) {
    let (cx, cy) = die.vault;
    let pulse = 0.5 + 0.5 * (snap.time * 3.7).sin();
    fb.dot_glow(cx, cy, cols.primary, 2.2, 9.0 + pulse * 3.0, 0.72, true);
    fb.ring_aa(
        cx,
        cy,
        8.0 + pulse * 1.5,
        cols.secondary,
        0.42,
        2.0,
        0.55,
        true,
    );
    fb.ring_aa(
        cx,
        cy,
        13.5 + pulse * 2.0,
        cols.primary,
        0.34,
        2.8,
        0.34,
        true,
    );
    draw_vault_crystal(fb, snap, cols);
}

fn draw_vault_crystal(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let mut pts = [(0.0, 0.0); 6];
    for (i, slot) in pts.iter_mut().enumerate() {
        let v = vault_vertex(i, snap.time);
        let (p, _) = project_die(v.0, v.1 - 1.6, v.2, fb.w, fb.h, snap.time);
        *slot = p;
    }
    let edges = [
        (0, 2),
        (0, 3),
        (0, 4),
        (0, 5),
        (1, 2),
        (1, 3),
        (1, 4),
        (1, 5),
        (2, 3),
        (3, 4),
        (4, 5),
        (5, 2),
    ];
    for &(a, b) in &edges {
        fb.line_aa(pts[a], pts[b], cols.white, 0.42, 1.2, 0.62, true);
    }
}

fn vault_vertex(i: usize, time: f32) -> P3 {
    const BASE: [P3; 6] = [
        (0.0, -1.45, 0.0),
        (0.0, 1.25, 0.0),
        (1.65, 0.0, 0.0),
        (0.0, 0.0, 1.65),
        (-1.65, 0.0, 0.0),
        (0.0, 0.0, -1.65),
    ];
    let (x, y, z) = BASE[i];
    let spin = time * 0.55;
    let (s, c) = spin.sin_cos();
    (x * c + z * s, y, z * c - x * s)
}

fn aslr_pos(snap: &BattleSnap) -> f32 {
    (snap.time * 0.19 + sim::unit_f32(snap.seed ^ 0xa51)).fract()
}

fn aslr_rgb(cols: &OpsecColors) -> [u8; 3] {
    if cols.red_theme { cols.patch } else { CYAN }
}

fn draw_aslr_scan(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let pos = aslr_pos(snap);
    let x = pos * (fb.w as f32 + 36.0) - 18.0;
    let shimmer = 0.55 + 0.35 * (snap.time * 17.0).sin();
    let tint = aslr_rgb(cols);
    for lane in 0..3 {
        let lx = x + lane as f32 * 5.0;
        let a = (lx + fb.h as f32 * 0.13, -2.0);
        let b = (lx - fb.h as f32 * 0.18, fb.h as f32 + 2.0);
        fb.line_aa(
            a,
            b,
            tint,
            0.45,
            2.6,
            shimmer * (0.44 - lane as f32 * 0.09),
            true,
        );
    }
}

fn draw_rop_chains(fb: &mut PixelFb, die: &Die, snap: &BattleSnap, cols: &OpsecColors) {
    for chain in 0..3 {
        draw_rop_chain(fb, die, snap, cols, chain);
    }
}

fn draw_rop_chain(
    fb: &mut PixelFb,
    die: &Die,
    snap: &BattleSnap,
    cols: &OpsecColors,
    chain: usize,
) {
    let start = pick_corrupted_page(&die.pages, snap, chain);
    let pts = rop_points(die.pages[start].center, die.vault, snap, chain);
    let scan_x = aslr_pos(snap) * (fb.w as f32 + 36.0) - 18.0;
    let aslr = aslr_rgb(cols);
    for i in 0..6 {
        draw_rop_segment(fb, pts[i], pts[i + 1], scan_x, snap, cols, chain, i);
    }
    for (i, &p) in pts.iter().enumerate().take(6).skip(1) {
        let broken = p.0 + p.1 * 0.12 < scan_x;
        let color = if broken { aslr } else { cols.danger_hot };
        fb.dot_glow(p.0, p.1, color, 0.8, 2.0, 0.52 - i as f32 * 0.035, true);
    }
}

fn pick_corrupted_page(pages: &[Page; PAGES], snap: &BattleSnap, chain: usize) -> usize {
    let h = sim::mix64(snap.seed ^ u64::from(snap.wave) ^ (chain as u64 * 0x9e37));
    let target = h as usize % PAGES;
    let mut best = target;
    let mut best_c = -1.0f32;
    for k in 0..PAGES {
        let idx = (target + k * 17) % PAGES;
        if pages[idx].corruption > best_c {
            best = idx;
            best_c = pages[idx].corruption;
        }
    }
    best
}

fn rop_points(start: P2, end: P2, snap: &BattleSnap, chain: usize) -> [P2; 7] {
    let mut pts = [(0.0, 0.0); 7];
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let nx = -dy / len;
    let ny = dx / len;
    for (i, slot) in pts.iter_mut().enumerate() {
        let t = i as f32 / 6.0;
        let h = sim::mix64(snap.seed ^ (chain as u64 * 733 + i as u64 * 41));
        let jag = (sim::unit_f32(h) - 0.5) * (1.0 - t) * 18.0;
        let arc = (t * std::f32::consts::PI).sin() * 7.0;
        slot.0 = start.0 + dx * t + nx * (jag + arc);
        slot.1 = start.1 + dy * t + ny * (jag + arc) - (t * std::f32::consts::PI).sin() * 3.0;
    }
    pts[6] = end;
    pts
}

#[allow(clippy::too_many_arguments)]
fn draw_rop_segment(
    fb: &mut PixelFb,
    a: P2,
    b: P2,
    scan_x: f32,
    snap: &BattleSnap,
    cols: &OpsecColors,
    chain: usize,
    seg: usize,
) {
    let mx = (a.0 + b.0) * 0.5;
    let my = (a.1 + b.1) * 0.5;
    let broken = mx + my * 0.12 < scan_x;
    let flicker = 0.66 + 0.34 * (snap.time * 23.0 + chain as f32 + seg as f32).sin();
    let aslr = if cols.red_theme { cols.patch } else { CYAN };
    if broken {
        fb.line_aa(a, b, aslr, 0.24, 0.8, 0.10 * flicker, true);
        fb.dot_glow(mx, my, aslr, 0.45, 1.8, 0.24 * flicker, true);
    } else {
        fb.line_aa(a, b, cols.danger_hot, 0.58, 2.6, 0.72 * flicker, true);
        fb.line_aa(a, b, cols.danger, 1.15, 3.8, 0.20 * flicker, true);
    }
}

fn draw_dep_lasers(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let alpha = dep_alpha(snap);
    if alpha <= 0.03 {
        return;
    }
    let progress = dep_progress(snap);
    let xw = (progress * 2.3 - 1.15) * 10.8;
    for lane in 0..3 {
        let x = xw + (lane as f32 - 1.0) * 0.42;
        let (a, _) = project_die(x, -0.10, -8.5, fb.w, fb.h, snap.time);
        let (b, _) = project_die(x, -0.10, 8.5, fb.w, fb.h, snap.time);
        fb.line_aa(
            a,
            b,
            cols.patch,
            0.52,
            4.2,
            alpha * (0.72 - lane as f32 * 0.14),
            true,
        );
    }
    let mid = a_midpoint(fb, snap, xw);
    fb.dot_glow(mid.0, mid.1, cols.patch, 1.1, 9.0, alpha * 0.42, true);
}

fn a_midpoint(fb: &PixelFb, snap: &BattleSnap, xw: f32) -> P2 {
    let (a, _) = project_die(xw, -0.10, -8.5, fb.w, fb.h, snap.time);
    let (b, _) = project_die(xw, -0.10, 8.5, fb.w, fb.h, snap.time);
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
}

fn strip_accent(cols: &OpsecColors, reduced: bool) -> Color {
    if reduced {
        Color::Green
    } else {
        cols.patch_color()
    }
}

fn draw_strip(
    buf: &mut Buffer,
    strip: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    ascii: bool,
    reduced: bool,
) {
    theme::fill(buf, strip, BAR);
    let accent = strip_accent(cols, reduced);
    title(buf, strip, 0, "KERNEL DEFENSE", accent);
    let entropy = 55 + (sim::mix64(snap.seed ^ snap.tick) % 9);
    meter_row(
        buf,
        strip,
        2,
        "ASLR ENTROPY",
        entropy,
        64,
        entropy as f32 / 64.0,
        accent,
        ascii,
    );
    let canary = snap.firewall[1].clamp(0.0, 100.0) as u64;
    meter_row(
        buf,
        strip,
        5,
        "STACK CANARY",
        canary,
        100,
        canary as f32 / 100.0,
        accent,
        ascii,
    );
    let dep = (94 + (snap.auto_tier as u64).min(5)).min(99);
    meter_row(
        buf,
        strip,
        8,
        "DEP/NX",
        dep,
        100,
        dep as f32 / 100.0,
        accent,
        ascii,
    );
    let quarantine = (snap.purged % 90 + 8).min(99);
    meter_row(
        buf,
        strip,
        11,
        "HEAP QUARANTINE",
        quarantine,
        99,
        quarantine as f32 / 99.0,
        accent,
        ascii,
    );
    if strip.height >= 17 {
        let snapped = (snap.blocked / 13 + snap.patched).min(99);
        write(
            buf,
            Rect::new(strip.x + 1, strip.y + 14, 20, 1),
            "ROP CHAINS",
            text_style(),
        );
        write_u64(
            buf,
            strip.x + 1,
            strip.y + 15,
            4,
            snapped,
            value_style(accent),
        );
        write(
            buf,
            Rect::new(strip.x + 6, strip.y + 15, 15, 1),
            "SNAPPED",
            dim_style(),
        );
    }
}

fn title(buf: &mut Buffer, area: Rect, y: u16, text: &str, color: Color) {
    write(
        buf,
        Rect::new(area.x + 1, area.y + y, area.width.saturating_sub(2), 1),
        text,
        Style::default()
            .fg(color)
            .bg(BAR)
            .add_modifier(Modifier::BOLD),
    );
}

#[allow(clippy::too_many_arguments)]
fn meter_row(
    buf: &mut Buffer,
    area: Rect,
    y: u16,
    label: &str,
    value: u64,
    max: u64,
    frac: f32,
    accent: Color,
    ascii: bool,
) {
    write(
        buf,
        Rect::new(area.x + 1, area.y + y, 20, 1),
        label,
        text_style(),
    );
    draw_meter(
        buf,
        area,
        area.x + 1,
        area.y + y + 1,
        12,
        frac,
        accent,
        ascii,
    );
    write_u64(
        buf,
        area.x + 14,
        area.y + y + 1,
        3,
        value.min(max),
        value_style(accent),
    );
    write(
        buf,
        Rect::new(area.x + 17, area.y + y + 1, 1, 1),
        "/",
        dim_style(),
    );
    write_u64(buf, area.x + 18, area.y + y + 1, 3, max, dim_style());
}

#[allow(clippy::too_many_arguments)]
fn draw_meter(
    buf: &mut Buffer,
    area: Rect,
    x: u16,
    y: u16,
    width: usize,
    frac: f32,
    accent: Color,
    ascii: bool,
) {
    if y >= area.bottom() {
        return;
    }
    let filled = (frac.clamp(0.0, 1.0) * width as f32).round() as usize;
    for i in 0..width {
        let px = x + i as u16;
        if px >= area.right() {
            break;
        }
        let on = i < filled;
        let ch = meter_char(on, ascii);
        let color = if on { accent } else { MUTED };
        buf[(px, y)]
            .set_char(ch)
            .set_style(Style::default().fg(color).bg(BAR));
    }
}

fn meter_char(on: bool, ascii: bool) -> char {
    if ascii {
        if on { '#' } else { '.' }
    } else if on {
        '█'
    } else {
        '░'
    }
}

fn text_style() -> Style {
    Style::default().fg(TEXT).bg(BAR)
}

fn dim_style() -> Style {
    Style::default().fg(MUTED).bg(BAR)
}

fn value_style(accent: Color) -> Style {
    Style::default()
        .fg(accent)
        .bg(BAR)
        .add_modifier(Modifier::BOLD)
}

fn write_u64(buf: &mut Buffer, x: u16, y: u16, width: usize, value: u64, style: Style) {
    let mut tmp = [0u8; 20];
    let mut n = value;
    let mut len = 0usize;
    if n == 0 {
        tmp[0] = b'0';
        len = 1;
    }
    while n > 0 && len < tmp.len() {
        tmp[len] = b'0' + (n % 10) as u8;
        n /= 10;
        len += 1;
    }
    tmp[..len].reverse();
    if let Ok(s) = std::str::from_utf8(&tmp[..len]) {
        buf.set_stringn(x, y, s, width, style);
    }
}

#[cfg(test)]
fn finite_projection(p: P2) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opsec::OpsecMode;
    use ratatui::style::Color;
    use std::{collections::BTreeMap, sync::OnceLock};

    fn test_state(tick: u64, ascii: bool, reduced: bool) -> SceneState<'static> {
        static EMPTY: OnceLock<BTreeMap<String, crate::model::Snapshot>> = OnceLock::new();
        SceneState {
            tick,
            clock: 1_791_072_000,
            seed: 42,
            rotation: 0,
            mesh: crate::mesh::Mesh::Torus,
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
            accent: Color::Green,
            ascii,
            reduced_color: reduced,
            reactive: false,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            tracking: None,
            audio: None,
            signals: None,
            probe: None,
            observer: ("San Francisco", 37.77, -122.42),
            demo: true,
            snapshots: EMPTY.get_or_init(BTreeMap::new),
        }
    }

    fn render_view(w: u16, h: u16, tick: u64, ascii: bool, reduced: bool) -> Buffer {
        let rect = Rect::new(0, 0, w, h);
        let state = test_state(tick, ascii, reduced);
        let snap = sim::sample(42, tick, true, state.opsec_ctrl);
        let cols = OpsecColors::from_palette(crate::palette::ThemeId::PhosphorMint.palette());
        let mut buf = Buffer::empty(rect);
        render(&mut buf, rect, &state, &snap, &cols);
        buf
    }

    #[test]
    fn renders_safely_across_viewports_and_color_modes() {
        for (w, h) in [(1, 1), (8, 3), (80, 24), (160, 50)] {
            let mut normal = render_view(w, h, 90, false, false);
            assert_eq!(normal.area.width, w);
            normal = render_view(w, h, 90, false, true);
            assert_eq!(normal.area.height, h);
            let ascii = render_view(w, h, 90, true, false);
            assert!(ascii.content.iter().all(|c| c.symbol().is_ascii()));
            let ascii_reduced = render_view(w, h, 90, true, true);
            assert!(ascii_reduced.content.iter().all(|c| c.symbol().is_ascii()));
        }
    }

    #[test]
    fn rendering_is_deterministic_for_fixed_seed_and_tick() {
        for (w, h) in [(80, 24), (160, 50)] {
            let a = render_view(w, h, 133, false, false);
            let b = render_view(w, h, 133, false, false);
            assert_eq!(a.content, b.content);
            let c = render_view(w, h, 133, true, true);
            let d = render_view(w, h, 133, true, true);
            assert_eq!(c.content, d.content);
        }
    }

    #[test]
    fn die_projection_is_finite_across_memory_matrix() {
        for row in 0..ROWS {
            for col in 0..COLS {
                let x = (col as f32 - (COLS as f32 - 1.0) * 0.5) * 1.22;
                let z = (row as f32 - (ROWS as f32 - 1.0) * 0.5) * 1.22;
                let (p, depth) = project_die(x, 0.0, z, 320, 100, 4.25);
                assert!(finite_projection(p));
                assert!(depth.is_finite());
            }
        }
        for i in 0..6 {
            let v = vault_vertex(i, 9.5);
            let (p, depth) = project_die(v.0, v.1, v.2, 76, 28, 9.5);
            assert!(finite_projection(p));
            assert!(depth.is_finite());
        }
    }

    #[test]
    fn edge_hit_handles_both_downward_and_upward_edges() {
        let down = edge_hit((10.0, 2.0), (20.0, 12.0), 7.0).unwrap();
        let up = edge_hit((20.0, 12.0), (10.0, 2.0), 7.0).unwrap();
        assert!((down - 15.0).abs() < 1e-4);
        assert!((up - 15.0).abs() < 1e-4);
    }

    #[test]
    fn wide_viewport_has_status_strip_text() {
        let buf = render_view(80, 24, 133, true, true);
        let text: String = buf.content.iter().map(|c| c.symbol()).collect();
        assert!(text.contains("KERNEL DEFENSE"));
        assert!(text.contains("ASLR ENTROPY"));
        assert!(text.contains("ROP CHAINS"));
    }
}
