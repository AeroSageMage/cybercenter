//! Shared Orbital-style holographic PIP engine, zero-alloc 6-effect signal-lock
//! glitch shaders, and razor-thin 1.0px 45-degree chamfered cyber callout pointers.
//!
//! Used uniformly by `sat_card` (Orbital Objects), `global_threats::globe`
//! (World Threat Grid), and `global_threats::country_map` (2.5D Geo-Relief).
use crate::{
    holo::{braille::BrailleGrid, color_rgb, fb::PixelFb},
    theme,
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use std::{cell::RefCell, f32::consts::TAU, sync::OnceLock};

pub const TRANSITION_FRAMES: u64 = 24;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PipId {
    SatRecon = 0,
    GlobeThreat = 1,
    GeoRelief = 2,
    Seismology = 3,
    WeatherRadar = 4,
    FlightDossier = 5,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoadEffect {
    RfSnow,
    SyncTear,
    RadarWipe,
    HexDecrypt,
    InterlaceBuild,
    BlockDecompress,
}

impl LoadEffect {
    pub const ALL: [Self; 6] = [
        Self::RfSnow,
        Self::SyncTear,
        Self::RadarWipe,
        Self::HexDecrypt,
        Self::InterlaceBuild,
        Self::BlockDecompress,
    ];

    pub const fn status(self) -> &'static str {
        match self {
            Self::RfSnow => "RF STATIC",
            Self::SyncTear => "SYNC ROLL",
            Self::RadarWipe => "SCAN WIPE",
            Self::HexDecrypt => "DECRYPT",
            Self::InterlaceBuild => "INTERLACE",
            Self::BlockDecompress => "DECOMP",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PipLayout {
    pub card: Rect,
    pub bar: Rect,
    pub viewport: Rect,
    pub telem: Rect,
    pub safe_map: Rect,
}

#[derive(Clone, Copy, Debug)]
pub struct CyberPointer {
    pub target: (f32, f32),
    pub anchor: (f32, f32),
    pub progress: f32,
    pub accent: [u8; 3],
    pub seed: u64,
    pub tick: u64,
}

#[derive(Default)]
struct PipLock {
    last_key: u64,
    start_tick: u64,
    last_tick: u64,
    effect_idx: usize,
    initialized: bool,
}

thread_local! {
    static LOCKS: RefCell<[PipLock; 6]> = RefCell::new(Default::default());
    static SCRATCH_FB: RefCell<PixelFb> = RefCell::new(PixelFb::default());
}

#[inline]
pub fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn session_entropy(demo: bool) -> u64 {
    if demo {
        return 0;
    }
    static SALT: OnceLock<u64> = OnceLock::new();
    *SALT.get_or_init(|| {
        let ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9e37_79b9, |d| d.as_nanos() as u64);
        mix64(ns ^ (u64::from(std::process::id()) << 32))
    })
}

fn pick_non_repeating(prev: usize, seed: u64) -> usize {
    let n = LoadEffect::ALL.len();
    let step = 1 + (mix64(seed) as usize % (n - 1));
    (prev + step) % n
}

/// Per-instance signal-lock transition tracker (non-repeating random effect per key change).
pub fn acquire(id: PipId, key: u64, tick: u64, seed: u64, demo: bool) -> (LoadEffect, f32) {
    let entropy = session_entropy(demo);
    let slot = id as usize;
    LOCKS.with(|cell| {
        let mut locks = cell.borrow_mut();
        let st = &mut locks[slot];
        let changed = !st.initialized || st.last_key != key;
        if changed {
            let h = seed ^ entropy ^ key.wrapping_mul(0x9e37_79b9) ^ tick ^ (slot as u64 * 17);
            st.effect_idx = if st.initialized {
                pick_non_repeating(st.effect_idx, h)
            } else {
                (mix64(h) as usize) % LoadEffect::ALL.len()
            };
            st.last_key = key;
            st.start_tick = tick;
            st.initialized = true;
        } else if tick < st.last_tick {
            st.start_tick = tick;
        }
        st.last_tick = tick;
        let elapsed = tick.saturating_sub(st.start_tick);
        let progress = (elapsed as f32 / TRANSITION_FRAMES as f32).clamp(0.0, 1.0);
        (LoadEffect::ALL[st.effect_idx], progress)
    })
}

/// Reserves a non-blocking right-docked Orbital PIP bay BEFORE projecting geography.
/// Returns `None` on compact panels so the map/globe is never obscured.
pub fn compute_right_dock(map: Rect, standalone: bool) -> Option<PipLayout> {
    if map.width < 46 || map.height < 9 {
        return None;
    }
    let (pip_w, pip_h, gutter) = if standalone && map.width >= 96 && map.height >= 14 {
        let w = ((u32::from(map.width) * 19) / 100).clamp(22, 28) as u16;
        let h = ((u32::from(map.height) * 44) / 100).clamp(11, 16) as u16;
        (w, h.min(map.height.saturating_sub(2)), 2u16)
    } else {
        let w = ((u32::from(map.width) * 24) / 100).clamp(16, 20) as u16;
        let h = ((u32::from(map.height) * 46) / 100).clamp(8, 10) as u16;
        (w, h.min(map.height.saturating_sub(1)), 1u16)
    };
    let card_x = map.right().saturating_sub(pip_w + 1);
    let card_y = map.y + u16::from(map.height >= pip_h + 2);
    let card = Rect::new(card_x, card_y, pip_w, pip_h);
    let bar = Rect::new(card.x, card.y, card.width, 1);
    let telem_h = if card.height >= 13 {
        5
    } else if card.height >= 10 {
        4
    } else {
        3
    };
    let vp_h = card.height.saturating_sub(1 + telem_h).max(3);
    let viewport = Rect::new(card.x, card.y + 1, card.width, vp_h);
    let telem_y = viewport.bottom();
    let telem = Rect::new(
        card.x,
        telem_y,
        card.width,
        card.bottom().saturating_sub(telem_y),
    );
    let safe_w = card.x.saturating_sub(map.x + gutter).max(12);
    let safe_map = Rect::new(map.x, map.y, safe_w, map.height);
    Some(PipLayout {
        card,
        bar,
        viewport,
        telem,
        safe_map,
    })
}

/// Converts a cell sub-rect inside `map` into exact pixel coordinates `(x, y, w, h)` in `fb`.
pub fn cell_rect_px(fb: &PixelFb, map: Rect, sub: Rect) -> (usize, usize, usize, usize) {
    let cw = fb.w as f32 / f32::from(map.width.max(1));
    let ch = fb.h as f32 / f32::from(map.height.max(1));
    let x0 = ((f32::from(sub.x.saturating_sub(map.x)) * cw).round() as usize).min(fb.w);
    let y0 = ((f32::from(sub.y.saturating_sub(map.y)) * ch).round() as usize).min(fb.h);
    let x1 = ((f32::from(sub.right().saturating_sub(map.x)) * cw).round() as usize).min(fb.w);
    let y1 = ((f32::from(sub.bottom().saturating_sub(map.y)) * ch).round() as usize).min(fb.h);
    (x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0))
}

/// Computes the exact pixel anchor socket on the left border of the PIP viewport.
/// Biases near the viewport center so off-axis targets produce crisp 45-deg chamfered leaders.
pub fn pip_anchor_px(fb: &PixelFb, map: Rect, layout: &PipLayout, target_y: f32) -> (f32, f32) {
    let (cx, _, _, _) = cell_rect_px(fb, map, layout.card);
    let (_, vy, _, vh) = cell_rect_px(fb, map, layout.viewport);
    let mid = (vy + vh / 2) as f32;
    let slack = (vh as f32 * 0.14).max(3.0);
    let ay = target_y.clamp(mid - slack, mid + slack);
    ((cx as f32 - 1.5).max(1.5), ay.floor() + 0.5)
}

/// Draws the Orbital-style PIP frame, BAR strip, and glitch-transition miniature viewport
/// directly into `host` (zero overlapping Kitty slots, 0.00px seam error).
#[allow(clippy::too_many_arguments)]
pub fn draw_pip_card_gpu(
    host: &mut PixelFb,
    map: Rect,
    layout: &PipLayout,
    effect: LoadEffect,
    progress: f32,
    seed: u64,
    tick: u64,
    accent: [u8; 3],
    draw_vp: impl FnOnce(&mut PixelFb),
) {
    let pal = theme::pal();
    let base = color_rgb(pal.base);
    let bar_bg = color_rgb(pal.bar);
    let edge = color_rgb(pal.edge);
    let (cx, cy, cw, ch) = cell_rect_px(host, map, layout.card);
    if cw < 16 || ch < 16 {
        return;
    }
    host.fill_rect_over(cx, cy, cw, ch, base, 0.94);
    let (_, _, _, bar_h) = cell_rect_px(host, map, layout.bar);
    host.fill_rect_over(cx, cy, cw, bar_h.max(1), bar_bg, 0.98);
    let (vx, vy, vw, vh) = cell_rect_px(host, map, layout.viewport);
    blit_pip_viewport(
        host,
        (vx + 2, vy + 1, vw.saturating_sub(4), vh.saturating_sub(2)),
        effect,
        progress,
        seed,
        tick,
        draw_vp,
    );
    draw_chamfered_bezel(host, cx, cy, cw, ch, edge, accent);
    let sep_y = (vy + vh).min(host.h.saturating_sub(1));
    host.blend_span_u8(sep_y, cx + 2, (cx + cw).saturating_sub(2), edge, 140);
}

fn blit_pip_viewport(
    host: &mut PixelFb,
    rect: (usize, usize, usize, usize),
    effect: LoadEffect,
    progress: f32,
    seed: u64,
    tick: u64,
    draw_vp: impl FnOnce(&mut PixelFb),
) {
    let (vx, vy, vw, vh) = rect;
    if vw < 8 || vh < 8 {
        return;
    }
    let pal = theme::pal();
    let bg = color_rgb(pal.panel);
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let prim = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    SCRATCH_FB.with(|cell| {
        let mut sub = cell.borrow_mut();
        sub.resize_fill_bg(vw.min(360), vh.min(240), bg);
        draw_blueprint_grid(&mut sub, grid, edge);
        draw_vp(&mut sub);
        if progress >= 0.99 {
            let sy = ((tick as usize * 3) % sub.h.max(1)).min(sub.h.saturating_sub(1));
            sub.hline_1px(sy, prim, 0.24, 2);
        } else {
            apply_load_effect_gpu(&mut sub, effect, progress, seed ^ tick, prim, warn, white);
        }
        sub.draw_hud_ticks(edge);
        host.blit_fb(vx, vy, &sub);
    });
}

fn draw_chamfered_bezel(
    fb: &mut PixelFb,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    edge: [u8; 3],
    accent: [u8; 3],
) {
    let (x0, y0) = (x as f32 + 0.5, y as f32 + 0.5);
    let (x1, y1) = (
        (x + w).saturating_sub(1) as f32 + 0.5,
        (y + h).saturating_sub(1) as f32 + 0.5,
    );
    let cut = 5.0_f32.min(w as f32 * 0.15).min(h as f32 * 0.15);
    let pts = [
        (x0 + cut, y0),
        (x1, y0),
        (x1, y1 - cut),
        (x1 - cut, y1),
        (x0, y1),
        (x0, y0 + cut),
    ];
    for i in 0..pts.len() {
        let col = if i == 0 || i == 5 { accent } else { edge };
        let alpha = if i == 0 || i == 5 { 0.92 } else { 0.72 };
        fb.line_aa(
            pts[i],
            pts[(i + 1) % pts.len()],
            col,
            0.50,
            0.0,
            alpha,
            false,
        );
    }
}

pub fn draw_blueprint_grid(fb: &mut PixelFb, grid: [u8; 3], edge: [u8; 3]) {
    for k in 1..4 {
        fb.hline_1px((fb.h * k) / 4, grid, 0.18, 3);
        fb.vline_1px((fb.w * k) / 4, grid, 0.18, 3);
    }
    let (w, h) = (fb.w.saturating_sub(1) as f32, fb.h.saturating_sub(1) as f32);
    fb.line_aa((1.0, 1.0), (w - 1.0, 1.0), edge, 0.5, 0.0, 0.42, false);
    fb.line_aa(
        (1.0, h - 1.0),
        (w - 1.0, h - 1.0),
        edge,
        0.5,
        0.0,
        0.42,
        false,
    );
}

pub fn apply_load_effect_gpu(
    fb: &mut PixelFb,
    effect: LoadEffect,
    progress: f32,
    seed: u64,
    prim: [u8; 3],
    warn: [u8; 3],
    white: [u8; 3],
) {
    match effect {
        LoadEffect::RfSnow => effect_rf_snow(fb, progress, seed, prim, white),
        LoadEffect::SyncTear => effect_sync_tear(fb, progress, seed, prim, white),
        LoadEffect::RadarWipe => effect_radar_wipe(fb, progress, seed, prim, warn),
        LoadEffect::HexDecrypt => effect_hex_decrypt(fb, progress, seed, prim, warn),
        LoadEffect::InterlaceBuild => effect_interlace(fb, progress, prim, white),
        LoadEffect::BlockDecompress => effect_block_decomp(fb, progress, warn),
    }
}

fn effect_rf_snow(fb: &mut PixelFb, progress: f32, seed: u64, prim: [u8; 3], white: [u8; 3]) {
    let snow = (1.0 - progress).powf(1.25);
    let step = 2usize;
    for y in (0..fb.h).step_by(step) {
        for x in (0..fb.w).step_by(step) {
            let h = mix64(seed ^ ((y as u64) << 16) ^ (x as u64));
            let r = (h & 0xff) as f32 / 255.0;
            if r < snow * 0.92 {
                let col = if (h & 512) != 0 { white } else { prim };
                fb.blend_block(
                    x,
                    y,
                    step,
                    col,
                    (0.25 + 0.65 * (r / snow.max(0.01)).min(1.0)) * snow,
                );
            }
        }
    }
}

/// Zero-allocation in-place horizontal band tear using slice rotation.
fn effect_sync_tear(fb: &mut PixelFb, progress: f32, seed: u64, prim: [u8; 3], white: [u8; 3]) {
    if fb.is_empty() {
        return;
    }
    let amp = ((1.0 - progress) * fb.w as f32 * 0.35) as isize;
    let stride = fb.w * 4;
    for y in 0..fb.h {
        let band = y / 5;
        let h = mix64(seed ^ (band as u64).wrapping_mul(0x517c_c1b7));
        let shift = (((h % 21) as isize - 10) * amp) / 10;
        let row = &mut fb.rgba[y * stride..(y + 1) * stride];
        let px_shift = (shift.unsigned_abs() % fb.w) * 4;
        if shift > 0 {
            row.rotate_left(px_shift);
        } else if shift < 0 {
            row.rotate_right(px_shift);
        }
    }
    let bar_y = ((progress * 2.5).fract() * fb.h as f32) as usize;
    fb.hline_1px(
        bar_y.min(fb.h.saturating_sub(1)),
        white,
        0.85 * (1.0 - progress),
        1,
    );
    fb.hline_1px(
        bar_y.saturating_add(2).min(fb.h.saturating_sub(1)),
        prim,
        0.6 * (1.0 - progress),
        1,
    );
}

fn effect_radar_wipe(fb: &mut PixelFb, progress: f32, seed: u64, prim: [u8; 3], warn: [u8; 3]) {
    let cut = (progress * fb.h as f32) as usize;
    for y in (cut..fb.h).step_by(2) {
        for x in (0..fb.w).step_by(2) {
            let h = mix64(seed ^ ((y as u64) << 12) ^ x as u64);
            let lum = ((h & 63) as u8).saturating_add(14);
            fb.set_block(x, y, 2, [lum / 2, lum, lum]);
        }
    }
    if cut < fb.h {
        fb.hline_1px(cut, warn, 0.95, 1);
        if cut > 1 {
            fb.hline_1px(cut - 1, prim, 0.72, 1);
        }
    }
}

fn effect_hex_decrypt(fb: &mut PixelFb, progress: f32, seed: u64, prim: [u8; 3], warn: [u8; 3]) {
    let cols = (fb.w / 6).max(1);
    for c in 0..cols {
        let h = mix64(seed ^ (c as u64).wrapping_mul(0x9e37_79b9));
        let col_done = (h & 255) as f32 / 255.0;
        if progress > col_done {
            continue;
        }
        let x0 = c * 6;
        let head = ((progress * 3.0 + col_done) % 1.0 * fb.h as f32) as usize;
        for dy in (0..fb.h).step_by(4) {
            let near = dy.abs_diff(head) < 6;
            let col = if near { warn } else { prim };
            let alpha = if near { 0.85 } else { 0.38 * (1.0 - progress) };
            fb.blend_block(x0, dy, 4, col, alpha);
        }
    }
}

fn effect_interlace(fb: &mut PixelFb, progress: f32, prim: [u8; 3], white: [u8; 3]) {
    let stride = fb.w * 4;
    let dim = (progress * 255.0) as u16;
    for y in 0..fb.h {
        let keep = if progress < 0.5 {
            y.is_multiple_of(4)
        } else {
            y.is_multiple_of(2)
        };
        if !keep {
            let row_off = y * stride;
            for px in fb.rgba[row_off..row_off + stride].as_chunks_mut::<4>().0 {
                px[0] = ((u16::from(px[0]) * dim) >> 8) as u8;
                px[1] = ((u16::from(px[1]) * dim) >> 8) as u8;
                px[2] = ((u16::from(px[2]) * dim) >> 8) as u8;
            }
        }
    }
    let rad = (fb.w.min(fb.h) as f32 * (0.15 + progress * 0.55)).max(4.0);
    fb.ring_aa(
        fb.w as f32 * 0.5,
        fb.h as f32 * 0.5,
        rad,
        if progress < 0.5 { white } else { prim },
        0.8,
        2.0,
        (1.0 - progress) * 0.75,
        true,
    );
}

fn effect_block_decomp(fb: &mut PixelFb, progress: f32, warn: [u8; 3]) {
    let block = if progress < 0.25 {
        16usize
    } else if progress < 0.55 {
        8
    } else if progress < 0.82 {
        4
    } else {
        2
    };
    for y in (0..fb.h).step_by(block) {
        let sy = (y + block / 2).min(fb.h.saturating_sub(1));
        for x in (0..fb.w).step_by(block) {
            let sx = (x + block / 2).min(fb.w.saturating_sub(1));
            let i = (sy * fb.w + sx) * 4;
            let col = [fb.rgba[i], fb.rgba[i + 1], fb.rgba[i + 2]];
            fb.set_block(x, y, block, col);
        }
    }
    if progress < 0.85 {
        fb.hline_1px(
            (fb.h / 2).min(fb.h.saturating_sub(1)),
            warn,
            0.35 * (1.0 - progress),
            4,
        );
    }
}

pub fn draw_static_text(
    buf: &mut Buffer,
    area: Rect,
    effect: LoadEffect,
    progress: f32,
    seed: u64,
    ascii: bool,
    reduced: bool,
) {
    let glyphs: &[char] = if ascii {
        &['.', ':', '-', '=', '+', '*', '#', '%']
    } else {
        match effect {
            LoadEffect::HexDecrypt => &['0', '1', 'A', 'F', '7', '9', ':', '+'],
            LoadEffect::InterlaceBuild | LoadEffect::SyncTear => &['─', '═', '·', '░', '▒', '▓'],
            _ => &['░', '▒', '▓', '·', ':', '+', '*'],
        }
    };
    let fg_col = if reduced {
        Color::White
    } else {
        theme::pal().secondary
    };
    let cut = (progress * f32::from(area.height)) as u16;
    for dy in 0..area.height {
        if effect == LoadEffect::RadarWipe && dy < cut {
            continue;
        }
        for dx in 0..area.width {
            let h = mix64(seed ^ (u64::from(dy) << 12) ^ u64::from(dx));
            if ((h & 255) as f32 / 255.0) > (1.0 - progress * 0.85) {
                continue;
            }
            let ch = glyphs[(h as usize) % glyphs.len()];
            buf[(area.x + dx, area.y + dy)].set_char(ch).set_fg(fg_col);
        }
    }
}

#[inline]
fn snap_px(p: (f32, f32)) -> (f32, f32) {
    (p.0.floor() + 0.5, p.1.floor() + 0.5)
}

/// Exact 0/45/90-degree chamfered polyline from target reticle clearance to PIP anchor socket.
pub fn chamfer_path(target: (f32, f32), anchor: (f32, f32), r0: f32) -> ([(f32, f32); 4], usize) {
    let t = snap_px(target);
    let a = snap_px(anchor);
    let dx = a.0 - t.0;
    let dy = a.1 - t.1;
    let sx = if dx >= 0.0 { 1.0 } else { -1.0 };
    let sy = if dy >= 0.0 { 1.0 } else { -1.0 };
    let min_run = 10.0_f32;
    if dy.abs() <= 1.0 {
        let start = snap_px((t.0 + sx * r0, a.1));
        return ([start, a, a, a], 2);
    }
    if dy.abs() <= dx.abs() - min_run {
        let k = snap_px((t.0 + sx * dy.abs(), a.1));
        let d = r0 * 0.707_106_77;
        let start = snap_px((t.0 + sx * d, t.1 + sy * d));
        ([start, k, a, a], 3)
    } else {
        let diag = (dx.abs() - min_run).max(4.0).min(dy.abs());
        let k1 = snap_px((t.0, a.1 - sy * diag));
        let k2 = snap_px((t.0 + sx * diag, a.1));
        let start = snap_px((t.0, t.1 + sy * r0));
        ([start, k1, k2, a], 4)
    }
}

/// Draws a razor-thin 1.0px chamfered cyber pointer, concentric locking reticle, tick notches,
/// socket pad, and animated white data-pulse bead onto `fb`.
pub fn draw_cyber_pointer_gpu(fb: &mut PixelFb, ptr: &CyberPointer) {
    let pal = theme::pal();
    let white = color_rgb(pal.text);
    let warn = color_rgb(pal.warn);
    let p = ptr.progress.clamp(0.0, 1.0);
    let col = if p < 0.55 && ptr.tick.is_multiple_of(2) {
        warn
    } else {
        ptr.accent
    };
    let jitter = if p < 0.55 {
        ((mix64(ptr.seed ^ ptr.tick) % 3) as f32 - 1.0) * (1.0 - p)
    } else {
        0.0
    };
    let t = (ptr.target.0 + jitter, ptr.target.1);
    let (pts, count) = chamfer_path(t, ptr.anchor, 6.5);
    draw_target_reticle_cyber(fb, snap_px(t), p, col, white, ptr.tick);
    let total_len = polyline_len(&pts[..count]);
    let reach = (p / 0.76).min(1.0).sqrt();
    let drawn_len = total_len * reach;
    draw_chamfer_segments(fb, &pts[..count], drawn_len, col);
    if reach < 0.99
        && let Some((lx, ly)) = sample_polyline(&pts[..count], drawn_len)
    {
        fb.dot_glow(lx, ly, white, 0.9, 2.2, 0.95, true);
    }
    if reach >= 0.98 {
        if count >= 3 {
            draw_elbow_mark(fb, pts[1], col);
        }
        draw_pointer_notches(fb, pts[count - 2], pts[count - 1], col);
        draw_anchor_socket(fb, pts[count - 1], col, white);
        draw_pulse_bead(fb, &pts[..count], total_len, ptr.tick, col, white);
    }
}

fn draw_elbow_mark(fb: &mut PixelFb, k: (f32, f32), col: [u8; 3]) {
    let kx = k.0.round() as usize;
    let ky = k.1.round() as usize;
    if kx >= 1 && kx + 1 < fb.w && ky >= 1 && ky + 1 < fb.h {
        fb.blend_over_u8(kx, ky - 1, col, 210);
        fb.blend_over_u8(kx, ky + 1, col, 210);
        fb.blend_over_u8(kx - 1, ky, col, 210);
        fb.blend_over_u8(kx + 1, ky, col, 210);
    }
}

fn draw_target_reticle_cyber(
    fb: &mut PixelFb,
    t: (f32, f32),
    progress: f32,
    accent: [u8; 3],
    white: [u8; 3],
    tick: u64,
) {
    let ease = 1.0 - (1.0 - progress).powi(3);
    let flash = (0.94..=1.0).contains(&progress) && progress < 0.995;
    let ring_col = if flash { white } else { accent };
    fb.pixel_blip(t.0, t.1, accent, white, 2);
    fb.ring_aa(t.0, t.1, 4.5, white, 0.50, 0.0, 0.92, false);
    let outer_r = 8.5 + (1.0 - ease) * 14.0;
    let rot = (tick as f32) * 0.035;
    draw_segmented_ring(fb, t, outer_r, rot, ring_col);
    let tick_in = outer_r + 1.5;
    let tick_out = outer_r + 4.5;
    for &(dx, dy) in &[(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        fb.line_aa(
            (t.0 + dx * tick_in, t.1 + dy * tick_in),
            (t.0 + dx * tick_out, t.1 + dy * tick_out),
            ring_col,
            0.50,
            0.0,
            0.88,
            false,
        );
    }
}

fn draw_segmented_ring(fb: &mut PixelFb, c: (f32, f32), r: f32, rot: f32, rgb: [u8; 3]) {
    let arc_span = TAU / 6.0;
    for k in 0..4 {
        let a0 = rot + (k as f32) * (TAU * 0.25);
        let mut prev = (c.0 + r * a0.cos(), c.1 + r * a0.sin());
        for s in 1..=6 {
            let a = a0 + arc_span * (s as f32 / 6.0);
            let cur = (c.0 + r * a.cos(), c.1 + r * a.sin());
            fb.line_aa(prev, cur, rgb, 0.50, 0.0, 0.84, false);
            prev = cur;
        }
    }
}

fn polyline_len(pts: &[(f32, f32)]) -> f32 {
    pts.windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum()
}

fn draw_chamfer_segments(fb: &mut PixelFb, pts: &[(f32, f32)], max_len: f32, col: [u8; 3]) {
    let mut rem = max_len;
    for seg in pts.windows(2) {
        if rem <= 0.5 {
            break;
        }
        let d = (seg[1].0 - seg[0].0).hypot(seg[1].1 - seg[0].1);
        if d < 0.5 {
            continue;
        }
        let frac = (rem / d).clamp(0.0, 1.0);
        let end = (
            seg[0].0 + (seg[1].0 - seg[0].0) * frac,
            seg[0].1 + (seg[1].1 - seg[0].1) * frac,
        );
        fb.line_aa(seg[0], end, col, 0.50, 0.0, 0.88, false);
        rem -= d;
    }
}

fn draw_pointer_notches(fb: &mut PixelFb, k: (f32, f32), a: (f32, f32), col: [u8; 3]) {
    let dx = a.0 - k.0;
    let steps = (dx.abs() as usize) / 10;
    let dir = if dx >= 0.0 { 1.0 } else { -1.0 };
    for i in 1..steps {
        let nx = (k.0 + dir * (i * 10) as f32).round() as usize;
        let ny = k.1.round() as usize;
        if nx < fb.w && ny >= 2 && ny < fb.h {
            fb.blend_over_u8(nx, ny - 1, col, 165);
            fb.blend_over_u8(nx, ny - 2, col, 105);
        }
    }
}

fn draw_anchor_socket(fb: &mut PixelFb, a: (f32, f32), col: [u8; 3], white: [u8; 3]) {
    let ax = (a.0.round() as usize).saturating_sub(1);
    let ay = (a.1.round() as usize).saturating_sub(1);
    fb.set_block(ax, ay, 3, col);
    if ax + 1 < fb.w && ay + 1 < fb.h {
        fb.set_px(ax + 1, ay + 1, white[0], white[1], white[2], 255);
    }
}

fn draw_pulse_bead(
    fb: &mut PixelFb,
    pts: &[(f32, f32)],
    total_len: f32,
    tick: u64,
    col: [u8; 3],
    white: [u8; 3],
) {
    if total_len < 6.0 {
        return;
    }
    let s = ((tick as f32) * 3.2) % total_len;
    if let Some((bx, by)) = sample_polyline(pts, s) {
        fb.dot_glow(bx, by, white, 0.9, 2.2, 0.95, true);
    }
    if s > 3.5
        && let Some((wx, wy)) = sample_polyline(pts, s - 3.5)
    {
        fb.dot_glow(wx, wy, col, 0.6, 1.4, 0.65, true);
    }
}

fn sample_polyline(pts: &[(f32, f32)], mut dist: f32) -> Option<(f32, f32)> {
    for seg in pts.windows(2) {
        let d = (seg[1].0 - seg[0].0).hypot(seg[1].1 - seg[0].1);
        if d < 1e-4 {
            continue;
        }
        if dist <= d {
            let t = dist / d;
            return Some((
                seg[0].0 + (seg[1].0 - seg[0].0) * t,
                seg[0].1 + (seg[1].1 - seg[0].1) * t,
            ));
        }
        dist -= d;
    }
    pts.last().copied()
}

/// Braille fallback for the exact same chamfered cyber pointer & target reticle.
pub fn draw_cyber_pointer_braille(
    grid: &mut BrailleGrid,
    target: (f64, f64),
    anchor: (f64, f64),
    ink: Color,
) {
    let (pts, count) = chamfer_path(
        (target.0 as f32, target.1 as f32),
        (anchor.0 as f32, anchor.1 as f32),
        3.0,
    );
    for seg in pts[..count].windows(2) {
        grid.line(
            (f64::from(seg[0].0), f64::from(seg[0].1)),
            (f64::from(seg[1].0), f64::from(seg[1].1)),
            ink,
            4,
        );
    }
    grid.ring(target, 2.6, ink, 5);
    grid.dot(target.0, target.1, ink, 5);
}

/// Theme-safe text writer for cells overlapping a Kitty-registered panel (`theme::pal()` colors).
pub fn put_pal_text(
    buf: &mut Buffer,
    r: Rect,
    text: &str,
    color: Color,
    is_bold: bool,
    ascii: bool,
) {
    if r.is_empty() {
        return;
    }
    let style = if is_bold {
        Style::default().fg(color).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color)
    };
    let clipped = fit_ascii_or_utf8(text, usize::from(r.width), ascii);
    theme::write(buf, r, &clipped, style);
}

pub fn put_pal_right(
    buf: &mut Buffer,
    r: Rect,
    text: &str,
    color: Color,
    is_bold: bool,
    ascii: bool,
) {
    if r.is_empty() {
        return;
    }
    let style = if is_bold {
        Style::default().fg(color).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color)
    };
    let clipped = fit_ascii_or_utf8(text, usize::from(r.width), ascii);
    theme::right(buf, r, &clipped, style);
}

fn fit_ascii_or_utf8(text: &str, max: usize, ascii: bool) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    if ascii {
        text.chars().take(max).collect()
    } else {
        let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_pip_slots_both_reach_lock() {
        let mut p_globe = 0.0;
        let mut p_geo = 0.0;
        for tick in 0..30 {
            let (_, g) = acquire(PipId::GlobeThreat, 101, tick, 42, true);
            let (_, c) = acquire(PipId::GeoRelief, 202, tick, 42, true);
            p_globe = g;
            p_geo = c;
        }
        assert!(p_globe >= 0.99, "globe pip must lock: {p_globe}");
        assert!(p_geo >= 0.99, "geo pip must lock: {p_geo}");
    }

    #[test]
    fn chamfer_segments_are_exact_cardinal_or_45_deg() {
        for &(tx, ty) in &[(40.3, 90.7), (120.2, 20.4), (80.8, 195.1), (55.0, 100.0)] {
            let (pts, count) = chamfer_path((tx, ty), (260.0, 100.0), 6.5);
            assert!((2..=4).contains(&count));
            for seg in pts[..count].windows(2) {
                let dx = (seg[1].0 - seg[0].0).abs();
                let dy = (seg[1].1 - seg[0].1).abs();
                let valid = dx < 0.6 || dy < 0.6 || (dx - dy).abs() < 1.1;
                assert!(valid, "non-chamfer segment dx={dx} dy={dy}");
            }
        }
    }

    #[test]
    fn right_dock_reserves_clean_non_overlapping_safe_zone() {
        let map = Rect::new(0, 0, 77, 22);
        let dock = compute_right_dock(map, false).expect("tier 1 dock");
        assert!(dock.safe_map.right() <= dock.card.x);
        let share = (u32::from(dock.card.width) * u32::from(dock.card.height)) as f32
            / (u32::from(map.width) * u32::from(map.height)) as f32;
        assert!(share <= 0.14, "dock share too large: {share}");
        assert!(compute_right_dock(Rect::new(0, 0, 40, 12), false).is_none());
    }
}
