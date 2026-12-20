//! Ultra-HD multi-mode psychedelic plasma engine.
//!
//! Renders 8 distinct fluid/psychedelic shaders at true 1:1 native physical pixel
//! resolution via a coarse continuous scalar field + centered-gradient bilinear
//! scanline upsampler, with 512-entry float LUTs and glossy 3D specular shading.
//! Falls back cleanly to 24-bit `▀` half-blocks and pure ASCII density glyphs.

use crate::{
    holo::{self, color_rgb, fb::PixelFb, kitty},
    palette::Palette,
    scenes::SceneState,
    theme::{self, BAR, MUTED, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{
    cell::RefCell,
    f32::consts::{FRAC_PI_2, TAU},
    rc::Rc,
    sync::OnceLock,
};

const LIMIT: usize = 320;
const LUT_LEN: usize = 512;
const INV_TAU: f32 = 1.0 / TAU;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum PlasmaMode {
    #[default]
    Lava,
    TieDye,
    Vortex,
    Aurora,
    Chrome,
    Mandala,
    Caustics,
    Nebula,
}

impl PlasmaMode {
    pub const ALL: [Self; 8] = [
        Self::Lava,
        Self::TieDye,
        Self::Vortex,
        Self::Aurora,
        Self::Chrome,
        Self::Mandala,
        Self::Caustics,
        Self::Nebula,
    ];

    pub const fn step(self, forward: bool) -> Self {
        let n = Self::ALL.len();
        let i = self.index() as usize;
        let next = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        Self::ALL[next]
    }

    pub const fn index(self) -> u8 {
        match self {
            Self::Lava => 0,
            Self::TieDye => 1,
            Self::Vortex => 2,
            Self::Aurora => 3,
            Self::Chrome => 4,
            Self::Mandala => 5,
            Self::Caustics => 6,
            Self::Nebula => 7,
        }
    }

    pub const fn from_index(index: u8) -> Self {
        let i = (index as usize) % Self::ALL.len();
        Self::ALL[i]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Lava => "Lava",
            Self::TieDye => "TieDye",
            Self::Vortex => "Vortex",
            Self::Aurora => "Aurora",
            Self::Chrome => "Chrome",
            Self::Mandala => "Mandala",
            Self::Caustics => "Caustics",
            Self::Nebula => "Nebula",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Lava => "Lava Lamp",
            Self::TieDye => "Acid Tie-Dye",
            Self::Vortex => "Warp Vortex",
            Self::Aurora => "Solar Aurora",
            Self::Chrome => "Liquid Chrome",
            Self::Mandala => "Kaleidoscope",
            Self::Caustics => "Prism Caustics",
            Self::Nebula => "Plasma Nebula",
        }
    }
}

#[derive(Default)]
struct FieldGrid {
    w: usize,
    h: usize,
    step: usize,
    /// Per coarse node: `[a, b, da/dx, da/dy]` with normalized height-invariant gradients.
    data: Vec<[f32; 4]>,
    base: Vec<f32>,
    col_data: Vec<[(f32, f32); 4]>,
}

impl FieldGrid {
    fn resize(&mut self, w: usize, h: usize, step: usize) {
        let len = w * h;
        if self.data.len() < len {
            self.data.resize(len, [0.0; 4]);
        }
        if self.base.len() < len {
            self.base.resize(len, 0.0);
        }
        if self.col_data.len() < w {
            self.col_data.resize(w, [(0.0, 0.0); 4]);
        }
        self.w = w;
        self.h = h;
        self.step = step;
    }
}

type ColorLut = [[f32; 3]; LUT_LEN];
type LutKey = (u8, u32, u64);

#[derive(Default)]
struct ModeLuts {
    cosine: Option<Rc<ColorLut>>,
    stops: Option<Rc<ColorLut>>,
    metal: Option<Rc<ColorLut>>,
}

thread_local! {
    static FIELD: RefCell<FieldGrid> = RefCell::new(FieldGrid::default());
    static FALLBACK_FB: RefCell<PixelFb> = RefCell::new(PixelFb::default());
    static LUT_CACHE: RefCell<Vec<(LutKey, Rc<ModeLuts>)>> = const { RefCell::new(Vec::new()) };
}

fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[inline(always)]
fn unit(x: u64) -> f32 {
    ((x & 0x00ff_ffff) as f32) * (1.0 / 16_777_216.0)
}

/// Smooth periodic sine approximation (max error < 0.0011, zero libm calls).
#[inline(always)]
fn fast_sin(x: f32) -> f32 {
    let t = x * INV_TAU;
    let r = t.round_ties_even();
    let f = t - r;
    let y = f * (8.0 - 16.0 * f.abs());
    y * (0.775 + 0.225 * y.abs())
}

#[inline(always)]
fn fast_cos(x: f32) -> f32 {
    fast_sin(x + FRAC_PI_2)
}

/// Fast smooth decay matching `exp(-x)` for `x >= 0` without libm `exp`.
#[inline(always)]
fn fast_exp_neg(x: f32) -> f32 {
    let u = x.max(0.0);
    (1.0 + u + 0.48 * u * u + 0.235 * u * u * u).recip()
}

/// Fast single-Newton-step inverse square root (~0.0017 max error, zero `sqrt`/`div`).
#[inline(always)]
fn fast_inv_sqrt(x: f32) -> f32 {
    let half = 0.5 * x;
    let y = f32::from_bits(0x5f37_59df - (x.to_bits() >> 1));
    y * (1.5 - half * y * y)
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

fn effective_seed(state: &SceneState) -> u64 {
    let salt = state.plasma_salt.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    mix64(state.seed ^ session_entropy(state.demo) ^ salt)
}

fn palette_hash(pal: Palette) -> u32 {
    let [r0, g0, b0] = color_rgb(pal.reticle);
    let [r1, g1, b1] = color_rgb(pal.alert);
    let [r2, g2, b2] = color_rgb(pal.warn);
    u32::from_le_bytes([r0 ^ r1, g0 ^ g2, b0 ^ b1, r2 ^ g1 ^ b2])
}

fn cached_mode_luts(
    mode: PlasmaMode,
    pal: Palette,
    seed: u64,
    build: impl FnOnce() -> ModeLuts,
) -> Rc<ModeLuts> {
    let key = (mode.index(), palette_hash(pal), seed);
    LUT_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some((_, luts)) = cache.iter().find(|(k, _)| *k == key) {
            return Rc::clone(luts);
        }
        let luts = Rc::new(build());
        if cache.len() >= PlasmaMode::ALL.len() {
            cache.remove(0);
        }
        cache.push((key, Rc::clone(&luts)));
        luts
    })
}

fn sig_hash(parts: &[u64]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &p in parts {
        h ^= p;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if h == 0 { 1 } else { h }
}

pub fn render(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    if rect.is_empty() {
        return;
    }
    let show_tabs = rect.height >= 8 && rect.width >= 30;
    let body = if show_tabs {
        draw_tabs(buf, row(rect, 0), state.plasma_mode, state.ascii);
        Rect::new(
            rect.x,
            rect.y + 1,
            rect.width,
            rect.height.saturating_sub(1),
        )
    } else {
        rect
    };
    if body.is_empty() {
        return;
    }
    let seed = effective_seed(state);
    let time = state.tick as f32 * 0.032;
    if state.ascii || state.reduced_color {
        render_ascii(buf, body, state.plasma_mode, seed, time, state);
        return;
    }
    let pal = theme::pal();
    let area = Rect::new(
        body.x,
        body.y,
        body.width.min(LIMIT as u16),
        body.height.min(LIMIT as u16),
    );
    let sig = sig_hash(&[
        408,
        u64::from(state.plasma_mode.index()),
        seed,
        state.tick,
        u64::from(palette_hash(pal)),
    ]);
    let gpu_drawn = kitty::render_panel_smooth(area, sig, |fb| {
        render_hd(fb, state.plasma_mode, pal, seed, time);
    });
    if gpu_drawn {
        holo::register_rect(area);
        return;
    }
    render_halfblock(buf, area, state.plasma_mode, pal, seed, time);
}

pub fn tab_rects(area: Rect, active: PlasmaMode) -> [(Rect, u8); 8] {
    let mut out = [(Rect::default(), 0u8); 8];
    if area.height < 8 || area.width < 30 {
        return out;
    }
    let bar = row(area, 0);
    let start = tab_window_start(bar.width, active.index() as usize);
    let mut x = bar.x + 1;
    let max_x = bar.right();
    for (idx, slot) in out.iter_mut().enumerate().skip(start) {
        let mode = PlasmaMode::ALL[idx];
        let w = (mode.label().len() as u16 + 2).min(max_x.saturating_sub(x));
        if w < 3 {
            break;
        }
        *slot = (Rect::new(x, bar.y, w, 1), idx as u8);
        x = x.saturating_add(w + 1);
    }
    out
}

fn tab_window_start(width: u16, active: usize) -> usize {
    let total: u16 = PlasmaMode::ALL
        .iter()
        .map(|m| m.label().len() as u16 + 3)
        .sum::<u16>()
        + 1;
    if width >= total {
        return 0;
    }
    let mut start = active;
    let mut used = PlasmaMode::ALL[active].label().len() as u16 + 3;
    while start > 0 {
        let prev = PlasmaMode::ALL[start - 1].label().len() as u16 + 3;
        if used + prev + 2 > width {
            break;
        }
        used += prev;
        start -= 1;
    }
    start
}

fn draw_tabs(buf: &mut Buffer, r: Rect, active: PlasmaMode, ascii: bool) {
    theme::fill(buf, r, BAR);
    let mut x = r.x + 1;
    let start = tab_window_start(r.width, active.index() as usize);
    for mode in &PlasmaMode::ALL[start..] {
        let text = format!(" {} ", mode.label());
        let w = (text.len() as u16).min(r.right().saturating_sub(x));
        if w < 3 {
            break;
        }
        let style = if *mode == active {
            theme::selected()
        } else {
            fg(MUTED).bg(BAR)
        };
        write(buf, Rect::new(x, r.y, w, 1), &text, style);
        x = x.saturating_add(w + 1);
    }
    draw_tab_hint(buf, r, x, ascii);
}

fn draw_tab_hint(buf: &mut Buffer, r: Rect, used_right: u16, ascii: bool) {
    let hint = if ascii {
        "</> D Effect - T Shuffle"
    } else {
        "A/D Effect · T Shuffle"
    };
    let short = if ascii { "A/D  T" } else { "A/D · T" };
    let free = r.right().saturating_sub(used_right);
    let label = if free as usize >= hint.chars().count() + 2 {
        hint
    } else if free as usize >= short.chars().count() + 2 {
        short
    } else {
        return;
    };
    let w = label.chars().count() as u16;
    let hx = r.right().saturating_sub(w + 1);
    write(buf, Rect::new(hx, r.y, w, 1), label, fg(MUTED).bg(BAR));
}

#[inline(always)]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline(always)]
fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline(always)]
fn pack_rgba(c: [f32; 3]) -> [u8; 4] {
    [
        c[0].clamp(0.0, 255.0) as u8,
        c[1].clamp(0.0, 255.0) as u8,
        c[2].clamp(0.0, 255.0) as u8,
        255,
    ]
}

#[inline(always)]
fn lut_wrap(lut: &[[f32; 3]; LUT_LEN], phase: f32) -> [f32; 3] {
    let idx = ((phase + 16384.0) * (LUT_LEN as f32)) as i32 as usize;
    lut[idx & (LUT_LEN - 1)]
}

#[inline(always)]
fn lut_clamp(lut: &[[f32; 3]; LUT_LEN], t: f32) -> [f32; 3] {
    let idx = (t.clamp(0.0, 1.0) * ((LUT_LEN - 1) as f32)) as usize;
    lut[idx]
}

fn cosine_lut(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [[f32; 3]; LUT_LEN] {
    std::array::from_fn(|i| {
        let u = i as f32 / LUT_LEN as f32;
        [
            (a[0] + b[0] * (TAU * (c[0] * u + d[0])).cos()).clamp(0.0, 1.0) * 255.0,
            (a[1] + b[1] * (TAU * (c[1] * u + d[1])).cos()).clamp(0.0, 1.0) * 255.0,
            (a[2] + b[2] * (TAU * (c[2] * u + d[2])).cos()).clamp(0.0, 1.0) * 255.0,
        ]
    })
}

fn stops_lut(stops: &[[f32; 3]]) -> [[f32; 3]; LUT_LEN] {
    let segs = (stops.len() - 1) as f32;
    std::array::from_fn(|i| {
        let u = (i as f32 / (LUT_LEN - 1) as f32) * segs;
        let idx = (u.floor() as usize).min(stops.len() - 2);
        mix3(stops[idx], stops[idx + 1], u - idx as f32)
    })
}

fn metal_lut() -> ColorLut {
    std::array::from_fn(|i| {
        let u = i as f32 / LUT_LEN as f32;
        let b_raw = 0.5 + 0.5 * (u * TAU).sin();
        mix3([10.0, 12.0, 22.0], [228.0, 238.0, 252.0], b_raw * b_raw)
    })
}

fn theme_phase_offset(pal: Palette, seed: u64) -> f32 {
    let [r, g, b] = color_rgb(pal.reticle);
    let pal_shift = (f32::from(r) * 0.0005 + f32::from(g) * 0.0008 + f32::from(b) * 0.0003) % 1.0;
    let seed_shift = unit(mix64(seed ^ 0x4a1f_92d7)) * 0.35;
    (pal_shift * 0.25 + seed_shift) % 1.0
}

fn par_data_rows(
    data: &mut [[f32; 4]],
    gw: usize,
    serial: bool,
    f: impl Fn(usize, &mut [[f32; 4]]) + Sync,
) {
    if gw == 0 {
        return;
    }
    let gh = data.len() / gw;
    if gh == 0 {
        return;
    }
    assert!(data.len() >= gw * gh);
    let ptr = data.as_mut_ptr() as usize;
    let min_chunk = if serial { gh } else { 4 };
    holo::pool::par_for_index(gh, min_chunk, |start, end| {
        for gy in start..end {
            let row =
                unsafe { std::slice::from_raw_parts_mut((ptr as *mut [f32; 4]).add(gy * gw), gw) };
            f(gy, row);
        }
    });
}

fn par_field_rows_with_base(
    grid: &mut FieldGrid,
    serial: bool,
    f: impl Fn(usize, &mut [[f32; 4]], &mut [f32]) + Sync,
) {
    let (gw, gh) = (grid.w, grid.h);
    if gw == 0 || gh == 0 {
        return;
    }
    assert!(grid.data.len() >= gw * gh && grid.base.len() >= gw * gh);
    let data_ptr = grid.data.as_mut_ptr() as usize;
    let base_ptr = grid.base.as_mut_ptr() as usize;
    let min_chunk = if serial { gh } else { 4 };
    holo::pool::par_for_index(gh, min_chunk, |start, end| {
        for gy in start..end {
            let row = unsafe {
                std::slice::from_raw_parts_mut((data_ptr as *mut [f32; 4]).add(gy * gw), gw)
            };
            let base =
                unsafe { std::slice::from_raw_parts_mut((base_ptr as *mut f32).add(gy * gw), gw) };
            f(gy, row, base);
        }
    });
}

const SERIAL_PIXELS: usize = 4_096;

fn fill_grid(
    grid: &mut FieldGrid,
    fb_w: usize,
    fb_h: usize,
    step: usize,
    with_grad: bool,
    eval: impl Fn(f32, f32) -> [f32; 2] + Sync,
) {
    let s = step.max(1);
    let gw = fb_w.div_ceil(s) + 3;
    let gh = fb_h.div_ceil(s) + 3;
    grid.resize(gw, gh, s);
    let inv_h = 2.0 / fb_h.max(1) as f32;
    let cx = fb_w as f32 * 0.5;
    let cy = fb_h as f32 * 0.5;
    let sf = s as f32;
    let serial = fb_w * fb_h < SERIAL_PIXELS;
    par_field_rows_with_base(grid, serial, |gy, row, base_row| {
        let ny = ((gy as f32 - 1.0) * sf - cy) * inv_h;
        for (gx, cell) in row.iter_mut().enumerate() {
            let nx = ((gx as f32 - 1.0) * sf - cx) * inv_h;
            let [a, b] = eval(nx, ny);
            *cell = [a, b, 0.0, 0.0];
            base_row[gx] = a;
        }
    });
    if with_grad {
        compute_grid_gradients(grid, fb_h, serial);
    }
}

fn compute_grid_gradients(grid: &mut FieldGrid, fb_h: usize, serial: bool) {
    let (gw, gh) = (grid.w, grid.h);
    // Central difference over `2 * step` pixels normalized by half-height `fb_h * 0.5`.
    let scale = (fb_h.max(1) as f32 * 0.25) / (grid.step as f32);
    let len = gw * gh;
    assert!(grid.data.len() >= len);
    let base = &grid.base[..len];
    let ptr = grid.data.as_mut_ptr() as usize;
    let min_chunk = if serial { gh.max(1) } else { 4 };
    holo::pool::par_for_index(gh, min_chunk, |start, end| {
        for gy in start..end {
            if gy == 0 || gy + 1 >= gh {
                continue;
            }
            let row =
                unsafe { std::slice::from_raw_parts_mut((ptr as *mut [f32; 4]).add(gy * gw), gw) };
            let rp = (gy - 1) * gw;
            let r0 = gy * gw;
            let rn = (gy + 1) * gw;
            for gx in 1..(gw - 1) {
                let dx = (base[r0 + gx + 1] - base[r0 + gx - 1]) * scale;
                let dy = (base[rn + gx] - base[rp + gx]) * scale;
                row[gx][2] = dx;
                row[gx][3] = dy;
            }
        }
    });
}

#[inline(always)]
fn grid_step(w: usize) -> usize {
    if w >= 560 {
        4
    } else if w >= 320 {
        3
    } else {
        2
    }
}

/// Linear scanline 1:1 upsampler with per-row hoisted context for shaders needing `(a, b)`.
fn upsample_ab_row<C: Copy>(
    fb: &mut PixelFb,
    grid: &FieldGrid,
    row_ctx: impl Fn(f32) -> C + Sync,
    shade: impl Fn(f32, f32, C) -> [u8; 4] + Sync,
) {
    let (w, h, gw, step) = (fb.w, fb.h, grid.w, grid.step);
    if w == 0 || h == 0 {
        return;
    }
    let inv_h = 2.0 / h as f32;
    let inv_s = 1.0 / step as f32;
    let data = &grid.data;
    let qx_max = w.div_ceil(step);
    let stride = w * 4;
    let min_rows = if w * h < SERIAL_PIXELS { h } else { 12 };
    holo::pool::par_rows_mut(
        &mut fb.rgba[..w * h * 4],
        stride,
        1,
        min_rows,
        |y0, stripe| {
            for (local_y, row_rgba) in stripe.chunks_exact_mut(stride).enumerate() {
                let y = y0 + local_y;
                let ny = (y as f32 + 0.5) * inv_h - 1.0;
                let ctx = row_ctx(ny);
                let gy = y / step + 1;
                let ty = (y % step) as f32 * inv_s;
                let r0 = &data[gy * gw..];
                let r1 = &data[(gy + 1) * gw..];
                let pixels = row_rgba.as_chunks_mut::<4>().0;
                for qx in 0..qx_max {
                    let gx = qx + 1;
                    let x0 = qx * step;
                    let span = step.min(w - x0);
                    let (c00, c10, c01, c11) = (r0[gx], r0[gx + 1], r1[gx], r1[gx + 1]);
                    let mut a = c00[0] + (c01[0] - c00[0]) * ty;
                    let mut b = c00[1] + (c01[1] - c00[1]) * ty;
                    let a_r = c10[0] + (c11[0] - c10[0]) * ty;
                    let b_r = c10[1] + (c11[1] - c10[1]) * ty;
                    let da = (a_r - a) * inv_s;
                    let db = (b_r - b) * inv_s;
                    for px in &mut pixels[x0..x0 + span] {
                        *px = shade(a, b, ctx);
                        a += da;
                        b += db;
                    }
                }
            }
        },
    );
}

/// Linear scanline 1:1 upsampler for shaders that only need `(a, b, ny)`.
fn upsample_ab(
    fb: &mut PixelFb,
    grid: &FieldGrid,
    shade: impl Fn(f32, f32, f32) -> [u8; 4] + Sync,
) {
    upsample_ab_row(fb, grid, |ny| ny, shade);
}

/// Linear scanline 1:1 upsampler with smooth $C^1$ `(gx, gy)` normals and per-row hoisted context.
fn upsample_grad_row<C: Copy>(
    fb: &mut PixelFb,
    grid: &FieldGrid,
    row_ctx: impl Fn(f32) -> C + Sync,
    shade: impl Fn(f32, f32, f32, f32, C) -> [u8; 4] + Sync,
) {
    let (w, h, gw, step) = (fb.w, fb.h, grid.w, grid.step);
    if w == 0 || h == 0 {
        return;
    }
    let inv_h = 2.0 / h as f32;
    let inv_s = 1.0 / step as f32;
    let data = &grid.data;
    let qx_max = w.div_ceil(step);
    let stride = w * 4;
    let min_rows = if w * h < SERIAL_PIXELS { h } else { 12 };
    holo::pool::par_rows_mut(
        &mut fb.rgba[..w * h * 4],
        stride,
        1,
        min_rows,
        |y0, stripe| {
            for (local_y, row_rgba) in stripe.chunks_exact_mut(stride).enumerate() {
                let y = y0 + local_y;
                let ny = (y as f32 + 0.5) * inv_h - 1.0;
                let ctx = row_ctx(ny);
                let gy = y / step + 1;
                let ty = (y % step) as f32 * inv_s;
                let r0 = &data[gy * gw..];
                let r1 = &data[(gy + 1) * gw..];
                let pixels = row_rgba.as_chunks_mut::<4>().0;
                for qx in 0..qx_max {
                    let gx_i = qx + 1;
                    let x0 = qx * step;
                    let span = step.min(w - x0);
                    let (c00, c10, c01, c11) = (r0[gx_i], r0[gx_i + 1], r1[gx_i], r1[gx_i + 1]);
                    let mut v = [
                        c00[0] + (c01[0] - c00[0]) * ty,
                        c00[1] + (c01[1] - c00[1]) * ty,
                        c00[2] + (c01[2] - c00[2]) * ty,
                        c00[3] + (c01[3] - c00[3]) * ty,
                    ];
                    let vr = [
                        c10[0] + (c11[0] - c10[0]) * ty,
                        c10[1] + (c11[1] - c10[1]) * ty,
                        c10[2] + (c11[2] - c10[2]) * ty,
                        c10[3] + (c11[3] - c10[3]) * ty,
                    ];
                    let dv = [
                        (vr[0] - v[0]) * inv_s,
                        (vr[1] - v[1]) * inv_s,
                        (vr[2] - v[2]) * inv_s,
                        (vr[3] - v[3]) * inv_s,
                    ];
                    for px in &mut pixels[x0..x0 + span] {
                        *px = shade(v[0], v[1], v[2], v[3], ctx);
                        v[0] += dv[0];
                        v[1] += dv[1];
                        v[2] += dv[2];
                        v[3] += dv[3];
                    }
                }
            }
        },
    );
}

/// Linear scanline 1:1 upsampler with smooth $C^1$ interpolated `(gx, gy)` normals.
fn upsample_grad(
    fb: &mut PixelFb,
    grid: &FieldGrid,
    shade: impl Fn(f32, f32, f32, f32, f32) -> [u8; 4] + Sync,
) {
    upsample_grad_row(fb, grid, |ny| ny, shade);
}

pub fn render_hd(fb: &mut PixelFb, mode: PlasmaMode, pal: Palette, seed: u64, t: f32) {
    FIELD.with(|cell| {
        let mut grid = cell.borrow_mut();
        match mode {
            PlasmaMode::Lava => render_lava_hd(fb, &mut grid, pal, seed, t),
            PlasmaMode::TieDye => render_tiedye_hd(fb, &mut grid, pal, seed, t),
            PlasmaMode::Vortex => render_vortex_hd(fb, &mut grid, pal, seed, t),
            PlasmaMode::Aurora => render_aurora_hd(fb, &mut grid, pal, seed, t),
            PlasmaMode::Chrome => render_chrome_hd(fb, &mut grid, pal, seed, t),
            PlasmaMode::Mandala => render_mandala_hd(fb, &mut grid, pal, seed, t),
            PlasmaMode::Caustics => render_caustics_hd(fb, &mut grid, pal, seed, t),
            PlasmaMode::Nebula => render_nebula_hd(fb, &mut grid, pal, seed, t),
        }
    });
}

// ============================================================================
// 1. ULTRA-HD GLOSSY LAVA LAMP (16 buoyant molten metaballs + 3D glass domes)
// ============================================================================

/// SIMD-friendly Structure-of-Arrays for 16 lava metaballs (auto-vectorizes to AVX2/SSE).
struct LavaBlobsSoA {
    x: [f32; 16],
    y: [f32; 16],
    r2: [f32; 16],
    heat: [f32; 16],
}

fn build_lava_blobs(seed: u64, t: f32, aspect: f32) -> LavaBlobsSoA {
    let mut out = LavaBlobsSoA {
        x: [0.0; 16],
        y: [0.0; 16],
        r2: [0.0; 16],
        heat: [0.0; 16],
    };
    let spread = (aspect * 0.88).max(0.74);
    for i in 0..16 {
        let s1 = mix64(seed ^ (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let s2 = mix64(s1 ^ 0x517c_c1b7_2722_0a95);
        let s3 = mix64(s2 ^ 0xbf58_476d_1ce4_e5b9);
        let fx1 = 0.21 + unit(s1) * 0.34;
        let fx2 = 0.35 + unit(s1 >> 20) * 0.31;
        let fy1 = 0.16 + unit(s2) * 0.28;
        let fy2 = 0.27 + unit(s2 >> 20) * 0.24;
        let ph1 = unit(s1 >> 40) * TAU;
        let ph2 = unit(s2 >> 40) * TAU;
        let ph3 = unit(s3) * TAU;
        let x = (fast_sin(t * fx1 + ph1) * 0.58 + fast_cos(t * fx2 + ph2) * 0.42) * spread;
        let y =
            (fast_sin(t * fy1 + ph2) * 0.72 + fast_cos(t * fy2 + ph3) * 0.34).clamp(-0.88, 0.96);
        let base_r = 0.135 + unit(s3 >> 20) * 0.125;
        let pulse = 1.0 + 0.16 * fast_sin(t * (0.40 + unit(s3 >> 40) * 0.34) + ph1);
        let r = base_r * pulse;
        out.x[i] = x;
        out.y[i] = y;
        out.r2[i] = r * r;
        out.heat[i] = ((y + 1.0) * 0.5).clamp(0.0, 1.0);
    }
    out
}

fn lava_scheme(seed: u64) -> [[f32; 3]; 6] {
    const SCHEMES: [[[f32; 3]; 6]; 5] = [
        [
            [10.0, 5.0, 24.0],
            [44.0, 10.0, 62.0],
            [196.0, 20.0, 126.0],
            [255.0, 74.0, 42.0],
            [255.0, 202.0, 54.0],
            [255.0, 248.0, 224.0],
        ],
        [
            [6.0, 11.0, 28.0],
            [14.0, 42.0, 72.0],
            [16.0, 152.0, 238.0],
            [42.0, 238.0, 198.0],
            [198.0, 255.0, 118.0],
            [242.0, 255.0, 248.0],
        ],
        [
            [15.0, 5.0, 28.0],
            [56.0, 12.0, 78.0],
            [146.0, 36.0, 250.0],
            [250.0, 54.0, 178.0],
            [255.0, 178.0, 86.0],
            [255.0, 240.0, 250.0],
        ],
        [
            [7.0, 15.0, 18.0],
            [14.0, 52.0, 36.0],
            [18.0, 184.0, 108.0],
            [132.0, 244.0, 62.0],
            [250.0, 238.0, 76.0],
            [250.0, 255.0, 226.0],
        ],
        [
            [18.0, 6.0, 16.0],
            [66.0, 14.0, 34.0],
            [234.0, 28.0, 74.0],
            [255.0, 112.0, 22.0],
            [255.0, 228.0, 74.0],
            [255.0, 252.0, 228.0],
        ],
    ];
    let idx = (mix64(seed ^ 0x1a7a_501e) as usize) % SCHEMES.len();
    SCHEMES[idx]
}

#[derive(Clone, Copy)]
struct LavaRowCtx {
    lamp: f32,
    back_base: [f32; 3],
    pure_bg: [u8; 4],
}

#[inline(always)]
fn shade_lava_px(
    f: f32,
    temp: f32,
    gx: f32,
    gy: f32,
    row: LavaRowCtx,
    c: [[f32; 3]; 6],
) -> [u8; 4] {
    let [_, _, cool, mid, hot, spec_col] = c;
    if f <= 0.45 {
        return row.pure_bg;
    }
    if f <= 1.02 {
        let aura = smoothstep(0.45, 1.12, f);
        return pack_rgba(mix3(
            row.back_base,
            mid,
            aura * aura * 0.34 + row.lamp * 0.22,
        ));
    }
    let depth = ((f - 1.06) * 0.44).clamp(0.0, 1.0);
    let outer = mix3(cool, mid, (0.18 + 0.82 * temp).clamp(0.0, 1.0));
    let mut wax = mix3(outer, hot, (depth * 0.64 + temp * 0.40).clamp(0.0, 1.0));
    let denom = 1.0 + 0.55 * f;
    let g_fac = -0.82 / (denom * denom);
    let (nx_n, ny_n) = (gx * g_fac, gy * g_fac);
    let inv_len = fast_inv_sqrt(nx_n * nx_n + ny_n * ny_n + 1.0);
    let (nnx, nny, nnz) = (nx_n * inv_len, ny_n * inv_len, inv_len);
    let hdot = (nnx * -0.40 + nny * -0.50 + nnz * 0.76).max(0.0);
    let h2 = hdot * hdot;
    let h4 = h2 * h2;
    let spec = h4 * h4 * 0.68;
    let bounce = (nny * 0.78 + nnz * 0.45).max(0.0);
    let bottom_bounce = (bounce * bounce * (0.20 + 0.42 * row.lamp)).min(0.55);
    let fresnel = (1.0 - nnz).clamp(0.0, 1.0);
    let rim = fresnel * fresnel * 0.62;
    wax = mix3(wax, hot, bottom_bounce);
    wax = mix3(wax, spec_col, (spec + rim * 0.52).min(0.88));
    if f >= 1.16 {
        return pack_rgba(wax);
    }
    let aura = smoothstep(0.45, 1.12, f);
    let backdrop = mix3(row.back_base, mid, aura * aura * 0.34 + row.lamp * 0.22);
    let mask = smoothstep(1.02, 1.16, f);
    pack_rgba(mix3(backdrop, wax, mask))
}

fn fill_lava_grid(
    grid: &mut FieldGrid,
    fb_w: usize,
    fb_h: usize,
    step: usize,
    t: f32,
    blobs: &LavaBlobsSoA,
) {
    let s = step.max(1);
    let gw = fb_w.div_ceil(s) + 3;
    let gh = fb_h.div_ceil(s) + 3;
    grid.resize(gw, gh, s);
    let inv_h = 2.0 / fb_h.max(1) as f32;
    let (cx, cy, sf) = (fb_w as f32 * 0.5, fb_h as f32 * 0.5, s as f32);
    let serial = fb_w * fb_h < SERIAL_PIXELS;
    par_field_rows_with_base(grid, serial, |gy, row, base_row| {
        let ny = ((gy as f32 - 1.0) * sf - cy) * inv_h;
        let top_cap = ((-ny - 0.89) * 3.8).clamp(0.0, 0.85);
        let top_field = top_cap * top_cap * 0.40;
        let ny_warm = 0.76 + 0.24 * ((ny + 1.0) * 0.5).clamp(0.0, 1.0);
        let swirl_y = 0.14 * fast_cos(ny * 2.7 - t * 0.65);
        let mut dy2 = [0.0f32; 16];
        for (d, &by) in dy2.iter_mut().zip(&blobs.y) {
            let dy = ny - by;
            *d = dy * dy + 0.020;
        }
        for (gx, cell) in row.iter_mut().enumerate() {
            let nx = ((gx as f32 - 1.0) * sf - cx) * inv_h;
            let bottom_wave =
                0.045 * fast_sin(nx * 2.5 + t * 0.7) + 0.03 * fast_cos(nx * 4.0 - t * 0.5);
            let pool = ((ny + bottom_wave - 0.80) * 5.0).clamp(0.0, 1.45);
            let mut field = pool * pool * 0.88 + top_field;
            let mut warm_acc = field * ny_warm;
            for (((&bx, &d2), &r2), &heat) in
                blobs.x.iter().zip(&dy2).zip(&blobs.r2).zip(&blobs.heat)
            {
                let dx = nx - bx;
                let contrib = r2 / (dx * dx + d2);
                field += contrib;
                warm_acc += contrib * heat;
            }
            let swirl = swirl_y * fast_sin(nx * 3.1 + t * 0.85);
            let temp = (warm_acc / (field + 0.02) + swirl).clamp(0.0, 1.0);
            *cell = [field, temp, 0.0, 0.0];
            base_row[gx] = field;
        }
    });
    compute_grid_gradients(grid, fb_h, serial);
}

fn render_lava_hd(fb: &mut PixelFb, grid: &mut FieldGrid, _pal: Palette, seed: u64, t: f32) {
    let aspect = (fb.w as f32 / fb.h.max(1) as f32).clamp(0.6, 3.4);
    let blobs = build_lava_blobs(seed, t, aspect);
    let cols = lava_scheme(seed);
    let step = grid_step(fb.w);
    fill_lava_grid(grid, fb.w, fb.h, step, t, &blobs);
    upsample_grad_row(
        fb,
        grid,
        |ny| {
            let bottom = ((ny + 1.0) * 0.5).clamp(0.0, 1.0);
            let lamp = bottom * bottom * bottom;
            let back_base = mix3(cols[0], cols[1], 0.20 + lamp * 0.65);
            let pure_bg = pack_rgba(mix3(back_base, cols[3], lamp * 0.22));
            LavaRowCtx {
                lamp,
                back_base,
                pure_bg,
            }
        },
        |f, temp, gx, gy, row| shade_lava_px(f, temp, gx, gy, row, cols),
    );
}

// ============================================================================
// 2. ACID TIE-DYE (1969 liquid oil-projector crisp marbled psychedelic swirls)
// ============================================================================

static TIEDYE_CONTRAST_LUT: OnceLock<[f32; 512]> = OnceLock::new();
static TIEDYE_FOLD_LUT: OnceLock<[f32; 256]> = OnceLock::new();

fn tiedye_contrast_lut() -> &'static [f32; 512] {
    TIEDYE_CONTRAST_LUT.get_or_init(|| {
        std::array::from_fn(|i| {
            let vein = 0.5 + 0.5 * fast_sin(i as f32 * (TAU / 512.0));
            0.42 + 0.68 * smoothstep(0.08, 0.82, vein)
        })
    })
}

fn tiedye_fold_lut() -> &'static [f32; 256] {
    TIEDYE_FOLD_LUT.get_or_init(|| {
        std::array::from_fn(|i| {
            let curl = (i as f32 / 255.0) * 0.95;
            0.72 + 0.36 * smoothstep(0.12, 0.95, curl)
        })
    })
}

#[inline(always)]
fn tiedye_contrast(phase: f32, lut: &[f32; 512]) -> f32 {
    let turns = phase * 1.85;
    let pos = (turns - turns.floor()) * 512.0;
    let i = pos as usize;
    let frac = pos - i as f32;
    let a = lut[i & 511];
    let b = lut[(i + 1) & 511];
    a + (b - a) * frac
}

#[inline(always)]
fn tiedye_fold(curl: f32, lut: &[f32; 256]) -> f32 {
    let pos = (curl * (1.0 / 0.95)).clamp(0.0, 1.0) * 255.0;
    let i = (pos as usize).min(254);
    let frac = pos - i as f32;
    lut[i] + (lut[i + 1] - lut[i]) * frac
}

struct WarpParams {
    ph: [f32; 6],
    f_mul: f32,
}

fn build_warp_params(seed: u64) -> WarpParams {
    let ph = std::array::from_fn(|i| unit(mix64(seed ^ ((i as u64 + 11) * 0x517c_c1b7))) * TAU);
    let f_mul = 1.32 + unit(mix64(seed ^ 0x77aa)) * 0.28;
    WarpParams { ph, f_mul }
}

#[inline(always)]
fn eval_tiedye_point(nx: f32, ny: f32, t: f32, p: &WarpParams) -> [f32; 2] {
    let s = p.f_mul;
    let x0 = nx * s;
    let y0 = ny * s;
    let x1 = x0 + 0.62 * fast_sin(y0 * 2.15 + t * 0.58 + p.ph[0]);
    let y1 = y0 + 0.62 * fast_cos(x0 * 2.05 - t * 0.52 + p.ph[1]);
    let x2 = x1 + 0.52 * fast_sin(y1 * 3.10 - x1 * 1.65 + t * 0.74 + p.ph[2]);
    let y2 = y1 + 0.52 * fast_cos(x1 * 2.95 + y1 * 1.75 - t * 0.66 + p.ph[3]);
    let x3 = x2 + 0.34 * fast_sin(y2 * 4.35 + t * 0.88 + p.ph[4]);
    let y3 = y2 + 0.34 * fast_cos(x2 * 4.10 - t * 0.80 + p.ph[5]);
    let radial = (x3 * x3 + y3 * y3).sqrt() * 0.48;
    let phase = radial + (x3 * 0.42 + y3 * 0.36) + 0.38 * fast_sin(x3 * 2.2 - y3 * 2.0 + t * 0.4);
    let dx = x2 - x1;
    let dy = y2 - y1;
    let curl = (dx * dx + dy * dy).sqrt() * 1.15;
    [phase, curl]
}

fn render_tiedye_hd(fb: &mut PixelFb, grid: &mut FieldGrid, pal: Palette, seed: u64, t: f32) {
    let shift = theme_phase_offset(pal, seed);
    let luts = cached_mode_luts(PlasmaMode::TieDye, pal, seed, || ModeLuts {
        cosine: Some(Rc::new(cosine_lut(
            [0.48, 0.44, 0.52],
            [0.50, 0.48, 0.48],
            [1.0, 1.0, 1.0],
            [shift, shift + 0.33, shift + 0.67],
        ))),
        ..ModeLuts::default()
    });
    let lut = luts.cosine.as_deref().unwrap();
    let p = build_warp_params(seed);
    let color_drift = t * 0.06;
    let step = grid_step(fb.w);
    fill_grid(grid, fb.w, fb.h, step, true, |nx, ny| {
        eval_tiedye_point(nx, ny, t, &p)
    });
    let contrast_lut = tiedye_contrast_lut();
    let fold_lut = tiedye_fold_lut();
    upsample_grad(fb, grid, |phase, curl, gx, gy, _ny| {
        let base = lut_wrap(lut, phase * 0.92 + color_drift);
        let contrast = tiedye_contrast(phase, contrast_lut);
        let fold = tiedye_fold(curl, fold_lut);
        let s_raw = ((gx * -0.45 + gy * -0.55) * fast_inv_sqrt(gx * gx + gy * gy + 0.35)).max(0.0);
        let sheen = s_raw * s_raw * s_raw * 0.72;
        let k = contrast * fold;
        pack_rgba([
            base[0] * k + sheen * 165.0,
            base[1] * k + sheen * 155.0,
            base[2] * k + sheen * 185.0,
        ])
    });
}

// ============================================================================
// 3. WARP VORTEX (Full-viewport infinite twisting electric hyperspace tunnel)
// ============================================================================

struct VortexParams {
    arms: f32,
    cx: f32,
    cy: f32,
    ph: f32,
}

fn build_vortex_params(seed: u64, t: f32) -> VortexParams {
    let arms = [6.0, 8.0, 10.0, 12.0][(mix64(seed ^ 0x3311) as usize) % 4];
    let p0 = unit(mix64(seed ^ 0x9911)) * TAU;
    let p1 = unit(mix64(seed ^ 0xaa22)) * TAU;
    VortexParams {
        arms,
        cx: 0.14 * fast_sin(t * 0.50 + p0),
        cy: 0.11 * fast_cos(t * 0.39 + p1),
        ph: p0,
    }
}

#[inline(always)]
fn eval_vortex_point(nx: f32, ny: f32, t: f32, v: &VortexParams) -> [f32; 2] {
    let dx = nx - v.cx;
    let dy = ny - v.cy;
    let r = (dx * dx + dy * dy).sqrt();
    let ang = dy.atan2(dx);
    let depth = 0.85 / (r + 0.065) - 0.95 * r.max(0.025).ln();
    let twist = depth * 1.35 + 0.45 * fast_sin(depth * 0.9 - t * 1.15 + v.ph);
    let spiral = fast_sin(v.arms * ang + twist * 2.0 - t * 1.65);
    let rings = fast_sin(depth * 5.8 - t * 3.8 + 0.65 * fast_cos(v.arms * ang - twist));
    let fade = smoothstep(0.015, 0.14, r);
    let phase = (depth * 0.28 - t * 0.36) + 0.18 * spiral * fade + 0.14 * rings * fade;
    let rib_wave = (0.50 * spiral + 0.50 * rings) * fade;
    [phase, rib_wave + (1.0 - fade) * 1.55]
}

fn render_vortex_hd(fb: &mut PixelFb, grid: &mut FieldGrid, pal: Palette, seed: u64, t: f32) {
    let shift = theme_phase_offset(pal, seed) * 0.4;
    let luts = cached_mode_luts(PlasmaMode::Vortex, pal, seed, || ModeLuts {
        stops: Some(Rc::new(stops_lut(&[
            [18.0, 8.0, 58.0],
            [44.0, 24.0, 178.0],
            [16.0, 198.0, 255.0],
            [142.0, 42.0, 255.0],
            [255.0, 36.0, 168.0],
            [255.0, 164.0, 52.0],
            [18.0, 8.0, 58.0],
        ]))),
        ..ModeLuts::default()
    });
    let base_lut = luts.stops.as_deref().unwrap();
    let v = build_vortex_params(seed, t);
    let step = grid_step(fb.w);
    fill_grid(grid, fb.w, fb.h, step, false, |nx, ny| {
        eval_vortex_point(nx, ny, t, &v)
    });
    upsample_ab(fb, grid, |phase, wave, _ny| {
        let col = lut_wrap(base_lut, phase + shift);
        let crest = smoothstep(0.18, 0.88, wave);
        let edge = 1.0 - smoothstep(0.0, 0.18, wave.abs());
        let core = smoothstep(0.95, 1.48, wave);
        let k = 0.34 + 0.86 * crest;
        pack_rgba([
            col[0] * k + core * 235.0 + edge * 95.0,
            col[1] * k + core * 245.0 + edge * 165.0,
            col[2] * k + core * 255.0 + edge * 215.0,
        ])
    });
}

// ============================================================================
// 4. SOLAR AURORA (Sweeping striated geomagnetic silk curtains + stars)
// ============================================================================

struct AuroraParams {
    ph: [f32; 4],
    tilt: [f32; 4],
    base_y: [f32; 4],
}

fn build_aurora_params(seed: u64) -> AuroraParams {
    let ph = std::array::from_fn(|i| unit(mix64(seed ^ ((i as u64 + 41) * 0x9e37_79b9))) * TAU);
    let tilt = [-0.22, 0.16, -0.14, 0.24];
    let base_y = [-0.14, 0.08, 0.28, 0.48];
    AuroraParams { ph, tilt, base_y }
}

fn aurora_column(nx: f32, t: f32, a: &AuroraParams) -> [(f32, f32); 4] {
    std::array::from_fn(|k| {
        let kf = k as f32;
        let fold = 0.28 * fast_sin(nx * (1.25 + kf * 0.42) + t * (0.38 + kf * 0.08) + a.ph[k])
            + 0.14 * fast_cos(nx * (2.6 + kf * 0.55) - t * (0.29 + kf * 0.07) + a.ph[k] * 1.6);
        let ribbon_y = a.base_y[k] + nx * a.tilt[k] + fold;
        let ray_warp = fast_sin(nx * 2.2 + t * 0.48 + a.ph[k]) * 2.0;
        let fine_rays = 0.64
            + 0.24 * fast_sin(nx * (13.0 + kf * 5.0) + ray_warp - t * (1.0 + kf * 0.20))
            + 0.12 * fast_cos(nx * (25.0 + kf * 7.0) - ray_warp + t * 0.82);
        (ribbon_y, fine_rays)
    })
}

#[inline(always)]
fn eval_aurora_hoisted(ny: f32, col: &[(f32, f32); 4]) -> [f32; 2] {
    let mut glow = 0.0f32;
    let mut alt_sum = 0.0f32;
    for (k, &(ribbon_y, fine_rays)) in col.iter().enumerate() {
        let kf = k as f32;
        let dy = ribbon_y - ny;
        let v_env = if dy >= 0.0 {
            fast_exp_neg(dy * (2.3 + kf * 0.35))
        } else {
            fast_exp_neg(dy * dy * (58.0 + kf * 10.0))
        };
        let contrib = v_env * fine_rays * (0.72 - kf * 0.08);
        let alt = (dy * 1.25 + kf * 0.16).clamp(0.0, 1.0);
        glow += contrib;
        alt_sum += contrib * alt;
    }
    let spectral = (alt_sum / (glow + 0.02)).clamp(0.0, 1.0);
    [glow, spectral]
}

fn fill_aurora_grid(
    grid: &mut FieldGrid,
    fb_w: usize,
    fb_h: usize,
    step: usize,
    t: f32,
    params: &AuroraParams,
) {
    let s = step.max(1);
    let gw = fb_w.div_ceil(s) + 3;
    let gh = fb_h.div_ceil(s) + 3;
    grid.resize(gw, gh, s);
    let inv_h = 2.0 / fb_h.max(1) as f32;
    let (cx, cy, sf) = (fb_w as f32 * 0.5, fb_h as f32 * 0.5, s as f32);
    for (gx, col) in grid.col_data[..gw].iter_mut().enumerate() {
        let nx = ((gx as f32 - 1.0) * sf - cx) * inv_h;
        *col = aurora_column(nx, t, params);
    }
    let len = gw * gh;
    let col_data = &grid.col_data[..gw];
    let serial = fb_w * fb_h < SERIAL_PIXELS;
    par_data_rows(&mut grid.data[..len], gw, serial, |gy, row| {
        let ny = ((gy as f32 - 1.0) * sf - cy) * inv_h;
        for (gx, cell) in row.iter_mut().enumerate() {
            let [glow, spectral] = eval_aurora_hoisted(ny, &col_data[gx]);
            *cell = [glow, spectral, 0.0, 0.0];
        }
    });
}

fn render_aurora_hd(fb: &mut PixelFb, grid: &mut FieldGrid, pal: Palette, seed: u64, t: f32) {
    let luts = cached_mode_luts(PlasmaMode::Aurora, pal, seed, || ModeLuts {
        stops: Some(Rc::new(stops_lut(&[
            [28.0, 255.0, 162.0],
            [20.0, 232.0, 248.0],
            [72.0, 132.0, 255.0],
            [176.0, 62.0, 255.0],
            [255.0, 58.0, 178.0],
        ]))),
        ..ModeLuts::default()
    });
    let lut = luts.stops.as_deref().unwrap();
    let params = build_aurora_params(seed);
    let step = grid_step(fb.w);
    fill_aurora_grid(grid, fb.w, fb.h, step, t, &params);
    upsample_ab_row(
        fb,
        grid,
        |ny| {
            let horizon = ((ny + 1.0) * 0.5).clamp(0.0, 1.0);
            mix3([3.0, 6.0, 18.0], [9.0, 28.0, 46.0], horizon * horizon)
        },
        |glow, spectral, sky| {
            let band = lut_clamp(lut, spectral);
            let strength = (glow * 1.32).clamp(0.0, 1.55);
            let rim = smoothstep(0.85, 1.48, strength) * 115.0;
            let out = mix3(sky, band, strength.min(1.0));
            pack_rgba([out[0] + rim * 0.55, out[1] + rim, out[2] + rim * 0.88])
        },
    );
    sprinkle_stars(fb, seed, t, 240);
}

// ============================================================================
// 5. LIQUID CHROME (3D ferrofluid magnetic interference + holographic mirror)
// ============================================================================

struct Pole {
    x: f32,
    y: f32,
    freq: f32,
    speed: f32,
}

fn build_poles(seed: u64, t: f32, aspect: f32) -> [Pole; 8] {
    std::array::from_fn(|i| {
        let s1 = mix64(seed ^ ((i as u64 + 71) * 0x9e37_79b9));
        let s2 = mix64(s1 ^ 0xbf58_476d);
        let ang =
            t * (0.28 + unit(s1) * 0.34) * if i % 2 == 0 { 1.0 } else { -1.0 } + unit(s2) * TAU;
        let rad = 0.28 + unit(s1 >> 20) * 0.68;
        Pole {
            x: fast_cos(ang) * rad * aspect.clamp(0.8, 2.2),
            y: fast_sin(ang) * rad,
            freq: 7.5 + unit(s2 >> 20) * 6.5,
            speed: 1.8 + unit(s2 >> 40) * 1.6,
        }
    })
}

#[inline(always)]
fn eval_chrome_point(nx: f32, ny: f32, t: f32, poles: &[Pole; 8]) -> [f32; 2] {
    let mut h = 0.28 * fast_sin(nx * 2.2 + ny * 1.8 - t * 0.9);
    for p in poles {
        let dx = nx - p.x;
        let dy = ny - p.y;
        let d = (dx * dx + dy * dy + 0.015).sqrt();
        h += fast_sin(d * p.freq - t * p.speed) / (1.0 + d * 1.45);
    }
    let iridescence = 0.5 + 0.5 * fast_cos(nx * 1.6 - ny * 1.4 + h * 1.35 + t * 0.45);
    [h * 0.42, iridescence]
}

fn render_chrome_hd(fb: &mut PixelFb, grid: &mut FieldGrid, pal: Palette, seed: u64, t: f32) {
    let aspect = (fb.w as f32 / fb.h.max(1) as f32).clamp(0.6, 3.2);
    let poles = build_poles(seed, t, aspect);
    let shift = theme_phase_offset(pal, seed);
    let luts = cached_mode_luts(PlasmaMode::Chrome, pal, seed, || ModeLuts {
        cosine: Some(Rc::new(cosine_lut(
            [0.52, 0.52, 0.56],
            [0.46, 0.44, 0.44],
            [1.0, 1.0, 1.0],
            [shift, shift + 0.28, shift + 0.62],
        ))),
        metal: Some(Rc::new(metal_lut())),
        ..ModeLuts::default()
    });
    let irid = luts.cosine.as_deref().unwrap();
    let metal = luts.metal.as_deref().unwrap();
    let step = grid_step(fb.w);
    fill_grid(grid, fb.w, fb.h, step, true, |nx, ny| {
        eval_chrome_point(nx, ny, t, &poles)
    });
    upsample_grad(fb, grid, |h, irid_t, gx, gy, _ny| {
        let (nx_n, ny_n) = (-gx * 0.52, -gy * 0.52);
        let inv_l = fast_inv_sqrt(nx_n * nx_n + ny_n * ny_n + 1.0);
        let (nnx, nny, nnz) = (nx_n * inv_l, ny_n * inv_l, inv_l);
        let refl_y = (2.0 * nny * nnz).clamp(-1.0, 1.0);
        let refl_x = (2.0 * nnx * nnz).clamp(-1.0, 1.0);
        let metal = lut_wrap(metal, refl_y * 0.828 + refl_x * 0.382 + h * 0.350);
        let tint = lut_wrap(irid, irid_t * 0.7 + (1.0 - nnz) * 1.2 + refl_x * 0.25);
        let f0 = (1.0 - nnz).clamp(0.0, 1.0);
        let fresnel = f0 * (0.40 + 0.60 * f0);
        let chrome = mix3(metal, tint, (0.28 + fresnel * 0.68).min(0.88));
        let s1 = (nnx * -0.45 + nny * -0.55 + nnz * 0.70).max(0.0);
        let s1_2 = s1 * s1;
        let s1_4 = s1_2 * s1_2;
        let s1_8 = s1_4 * s1_4;
        let spec1 = s1_8 * s1_8 * s1_4;
        let s2 = (nnx * 0.52 + nny * 0.38 + nnz * 0.76).max(0.0);
        let s2_2 = s2 * s2;
        let s2_4 = s2_2 * s2_2;
        let spec2 = s2_4 * s2_4 * 0.55;
        pack_rgba([
            chrome[0] + spec1 * 255.0 + spec2 * 165.0,
            chrome[1] + spec1 * 255.0 + spec2 * 210.0,
            chrome[2] + spec1 * 255.0 + spec2 * 255.0,
        ])
    });
}

// ============================================================================
// 6. SACRED KALEIDOSCOPE MANDALA (1:1 anti-aliased stained-glass neon lotus)
// ============================================================================

struct MandalaParams {
    folds: f32,
    ph: f32,
}

fn build_mandala_params(seed: u64) -> MandalaParams {
    let folds = [6.0, 8.0, 10.0, 12.0][(mix64(seed ^ 0x66aa) as usize) % 4];
    MandalaParams {
        folds,
        ph: unit(mix64(seed ^ 0x1234_5678)) * TAU,
    }
}

#[inline(always)]
fn eval_mandala_point(nx: f32, ny: f32, t: f32, m: &MandalaParams) -> [f32; 2] {
    let r = (nx * nx + ny * ny).sqrt();
    let ang = ny.atan2(nx);
    let u = fast_cos(m.folds * (ang + t * 0.22 + m.ph));
    let v = fast_sin(m.folds * (ang - t * 0.16));
    let p1 = fast_sin(r * 9.5 - t * 1.85 + u * 2.3);
    let p2 = fast_cos(r * 5.8 + t * 1.25 - v * 2.6);
    let q = r * 4.2 + u * 1.15;
    let p3 = fast_sin(q * q * 0.42 - t * 1.45);
    let petal = 0.45 * p1 + 0.35 * p2 + 0.20 * p3;
    let center_fade = smoothstep(0.015, 0.11, r);
    let phase = r * 0.78 + petal * 0.36 * center_fade - t * 0.24 + 0.18 * u * center_fade;
    [phase, petal * center_fade]
}

fn render_mandala_hd(fb: &mut PixelFb, grid: &mut FieldGrid, pal: Palette, seed: u64, t: f32) {
    let shift = theme_phase_offset(pal, seed);
    let luts = cached_mode_luts(PlasmaMode::Mandala, pal, seed, || ModeLuts {
        cosine: Some(Rc::new(cosine_lut(
            [0.45, 0.38, 0.52],
            [0.49, 0.47, 0.46],
            [1.0, 1.0, 1.0],
            [shift + 0.08, shift + 0.38, shift + 0.72],
        ))),
        ..ModeLuts::default()
    });
    let lut = luts.cosine.as_deref().unwrap();
    let m = build_mandala_params(seed);
    let step = grid_step(fb.w);
    fill_grid(grid, fb.w, fb.h, step, false, |nx, ny| {
        eval_mandala_point(nx, ny, t, &m)
    });
    upsample_ab(fb, grid, |phase, petal, _ny| {
        let jewel = lut_wrap(lut, phase);
        let ap = petal.abs();
        let filigree = 1.0 - smoothstep(0.015, 0.16, ap);
        let halo = 1.0 - smoothstep(0.0, 0.48, ap);
        let k = 0.42 + 0.68 * (0.5 + 0.5 * petal) + halo * 0.32;
        let glow = filigree * filigree;
        pack_rgba([
            jewel[0] * k + glow * 235.0,
            jewel[1] * k + glow * 228.0,
            jewel[2] * k + glow * 255.0,
        ])
    });
}

// ============================================================================
// 7. PRISM CAUSTICS (Full-viewport liquid diamond webs + chromatic dispersion)
// ============================================================================

struct CausticParams {
    ph: [f32; 8],
}

fn build_caustic_params(seed: u64) -> CausticParams {
    let ph = std::array::from_fn(|i| unit(mix64(seed ^ ((i as u64 + 91) * 0x517c_c1b7))) * TAU);
    CausticParams { ph }
}

#[inline(always)]
fn eval_caustics_point(nx: f32, ny: f32, t: f32, c: &CausticParams) -> [f32; 2] {
    let mut px = nx * 3.55;
    let mut py = ny * 3.55;
    let mut acc = 0.0f32;
    for i in 0..4 {
        let fi = i as f32 * 0.13;
        let nx_p = px
            + fast_cos(t * (0.55 + fi) + py * 1.42 + c.ph[i]) * 0.54
            + fast_sin(t * (0.38 + fi) - px * 1.18) * 0.42;
        let ny_p = py
            + fast_sin(t * (0.51 + fi) - px * 1.46 + c.ph[i + 4]) * 0.54
            + fast_cos(t * (0.34 + fi) + py * 1.22) * 0.42;
        px = nx_p;
        py = ny_p;
        let wave = (fast_sin(px + t * 0.46) * 0.5 + fast_cos(py - t * 0.42) * 0.5).abs();
        acc += 1.0 / (wave * 5.2 + 0.34);
    }
    let web = (acc * 0.195).min(2.0);
    let hue = px * 0.09 + py * 0.08 + t * 0.08;
    [web, hue]
}

fn render_caustics_hd(fb: &mut PixelFb, grid: &mut FieldGrid, pal: Palette, seed: u64, t: f32) {
    let shift = theme_phase_offset(pal, seed);
    let luts = cached_mode_luts(PlasmaMode::Caustics, pal, seed, || ModeLuts {
        cosine: Some(Rc::new(cosine_lut(
            [0.44, 0.56, 0.68],
            [0.44, 0.40, 0.32],
            [1.0, 1.0, 1.0],
            [shift + 0.54, shift + 0.14, shift + 0.86],
        ))),
        ..ModeLuts::default()
    });
    let lut = luts.cosine.as_deref().unwrap();
    let c = build_caustic_params(seed);
    let step = if fb.w >= 480 { 3 } else { 2 };
    fill_grid(grid, fb.w, fb.h, step, true, |nx, ny| {
        eval_caustics_point(nx, ny, t, &c)
    });
    upsample_grad_row(
        fb,
        grid,
        |ny| {
            let depth_t = ((ny + 1.0) * 0.5).clamp(0.0, 1.0);
            mix3([6.0, 16.0, 40.0], [14.0, 38.0, 72.0], depth_t)
        },
        |web, hue, gx, gy, abyss| {
            let filament = (web * web * web * 0.42).clamp(0.0, 1.55);
            let disp = ((gx - gy) * 0.045).clamp(-0.14, 0.14);
            let prism = [
                lut_wrap(lut, hue + disp)[0],
                lut_wrap(lut, hue)[1],
                lut_wrap(lut, hue - disp)[2],
            ];
            let spark = smoothstep(0.86, 1.48, filament) * 235.0;
            let lit = mix3(abyss, prism, filament.min(1.0));
            pack_rgba([lit[0] + spark * 0.92, lit[1] + spark * 0.98, lit[2] + spark])
        },
    );
}

// ============================================================================
// 8. COSMIC PLASMA NEBULA (Full-sky swirling ionized gas clouds + starfield)
// ============================================================================

struct NebulaParams {
    ph: [f32; 6],
    spin: f32,
}

fn build_nebula_params(seed: u64) -> NebulaParams {
    let ph = std::array::from_fn(|i| unit(mix64(seed ^ ((i as u64 + 131) * 0xbf58_476d))) * TAU);
    let spin = if (seed & 1) == 0 { 1.0 } else { -1.0 };
    NebulaParams { ph, spin }
}

#[inline(always)]
fn eval_nebula_point(nx: f32, ny: f32, t: f32, n: &NebulaParams) -> [f32; 2] {
    let r = (nx * nx + ny * ny).sqrt();
    let ang = ny.atan2(nx);
    let swirl = n.spin * (1.85 / (r + 0.55) - t * 0.28);
    let sx = r * fast_cos(ang + swirl);
    let sy = r * fast_sin(ang + swirl);
    let wx = sx + 0.55 * fast_sin(sy * 2.1 + t * 0.42 + n.ph[0]);
    let wy = sy + 0.55 * fast_cos(sx * 1.9 - t * 0.36 + n.ph[1]);
    let w1 = fast_sin(wx * 2.3 + fast_cos(wy * 2.6 + t * 0.34 + n.ph[2]) * 1.35);
    let w2 = fast_cos(wy * 3.0 - fast_sin(wx * 2.8 - t * 0.30 + n.ph[3]) * 1.25);
    let w3 = fast_sin((wx - wy) * 4.4 + t * 0.48 + n.ph[4]) * 0.45;
    let arm = 0.55 + 0.45 * fast_cos(2.0 * (ang + swirl * 0.95) + n.ph[5]);
    let v_rib = w1 * 0.55 + w2 * 0.45;
    let ribbon = (1.0 + 3.8 * v_rib * v_rib).recip();
    let dust = (0.48 + 0.32 * w1 + 0.26 * w2 + 0.16 * w3).clamp(0.0, 1.3);
    let radial = 0.45 + 0.72 / (1.0 + r * r * 0.42);
    let heart = 0.48 / (r * r * 4.8 + 0.38);
    let cloud = ((dust * arm + ribbon * 0.46) * radial + heart).clamp(0.0, 2.2);
    let ion = (0.44 + 0.32 * w1 - 0.28 * w2 + 0.25 * ribbon + heart * 0.45).clamp(0.0, 1.0);
    [cloud, ion]
}

fn render_nebula_hd(fb: &mut PixelFb, grid: &mut FieldGrid, pal: Palette, seed: u64, t: f32) {
    let luts = cached_mode_luts(PlasmaMode::Nebula, pal, seed, || ModeLuts {
        stops: Some(Rc::new(stops_lut(&[
            [8.0, 6.0, 24.0],
            [48.0, 16.0, 128.0],
            [18.0, 186.0, 242.0],
            [226.0, 38.0, 176.0],
            [255.0, 162.0, 64.0],
            [255.0, 246.0, 218.0],
        ]))),
        ..ModeLuts::default()
    });
    let lut = luts.stops.as_deref().unwrap();
    let params = build_nebula_params(seed);
    let step = grid_step(fb.w);
    fill_grid(grid, fb.w, fb.h, step, true, |nx, ny| {
        eval_nebula_point(nx, ny, t, &params)
    });
    upsample_grad(fb, grid, |cloud, ion, gx, gy, _ny| {
        let mapped = 1.0 - fast_exp_neg(cloud * 1.15);
        let col = lut_clamp(lut, (ion * 0.65 + mapped * 0.35).clamp(0.0, 1.0));
        let dust = smoothstep(0.14, 0.88, mapped);
        let fil = ((gx * gx + gy * gy) * 0.032).clamp(0.0, 0.42);
        let core = smoothstep(0.76, 0.96, mapped) * 165.0;
        let neb = mix3([4.0, 4.0, 14.0], col, dust);
        pack_rgba([
            neb[0] + core + fil * 110.0,
            neb[1] + core * 0.90 + fil * 145.0,
            neb[2] + core * 0.78 + fil * 195.0,
        ])
    });
    sprinkle_stars(fb, seed ^ 0x55aa, t, 280);
}

fn sprinkle_stars(fb: &mut PixelFb, seed: u64, t: f32, count: usize) {
    let (w, h) = (fb.w, fb.h);
    if w < 8 || h < 8 {
        return;
    }
    for i in 0..count {
        let s = mix64(seed ^ (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let s2 = mix64(s ^ 0x517c_c1b7_2722_0a95);
        let sx = (s as usize) % (w - 2) + 1;
        let sy = ((s >> 24) as usize) % (h - 2) + 1;
        let tw = 0.58 + 0.42 * fast_sin(t * (1.2 + unit(s2) * 2.2) + unit(s2 >> 24) * TAU);
        let lum = (150.0 + unit(s2 >> 40) * 105.0) * tw;
        let tint = if (s & 3) == 0 {
            [lum * 0.78, lum * 0.94, lum]
        } else if (s & 3) == 1 {
            [lum, lum * 0.90, lum * 0.72]
        } else {
            [lum, lum, lum]
        };
        let idx = (sy * w + sx) * 4;
        fb.rgba[idx] = fb.rgba[idx].max(tint[0].min(255.0) as u8);
        fb.rgba[idx + 1] = fb.rgba[idx + 1].max(tint[1].min(255.0) as u8);
        fb.rgba[idx + 2] = fb.rgba[idx + 2].max(tint[2].min(255.0) as u8);
        if (s & 7) == 0 {
            for (ox, oy) in [(sx - 1, sy), (sx + 1, sy), (sx, sy - 1), (sx, sy + 1)] {
                let k = (oy * w + ox) * 4;
                fb.rgba[k] = fb.rgba[k].max((tint[0] * 0.48) as u8);
                fb.rgba[k + 1] = fb.rgba[k + 1].max((tint[1] * 0.48) as u8);
                fb.rgba[k + 2] = fb.rgba[k + 2].max((tint[2] * 0.48) as u8);
            }
        }
    }
}

// ============================================================================
// NON-KITTY `▀` HALF-BLOCK & PURE ASCII FALLBACKS (ALL 8 MODES)
// ============================================================================

fn render_halfblock(
    buf: &mut Buffer,
    rect: Rect,
    mode: PlasmaMode,
    pal: Palette,
    seed: u64,
    t: f32,
) {
    let w = usize::from(rect.width);
    let h = usize::from(rect.height);
    let buf_w = usize::from(buf.area.width);
    let bx = usize::from(rect.x.saturating_sub(buf.area.x));
    let by = usize::from(rect.y.saturating_sub(buf.area.y));
    FALLBACK_FB.with(|cell| {
        let mut fb = cell.borrow_mut();
        fb.resize_no_clear(w, h * 2);
        render_hd(&mut fb, mode, pal, seed, t);
        let pixels = fb.rgba.as_chunks::<4>().0;
        for y in 0..h {
            let top = &pixels[(y * 2) * w..(y * 2) * w + w];
            let bot = &pixels[(y * 2 + 1) * w..(y * 2 + 1) * w + w];
            let dst_row = (by + y) * buf_w + bx;
            let dst = &mut buf.content[dst_row..dst_row + w];
            for (x, cell) in dst.iter_mut().enumerate() {
                cell.set_symbol("▀");
                cell.fg = Color::Rgb(top[x][0], top[x][1], top[x][2]);
                cell.bg = Color::Rgb(bot[x][0], bot[x][1], bot[x][2]);
            }
        }
    });
    holo::register_rect(rect);
}

fn render_ascii(
    buf: &mut Buffer,
    rect: Rect,
    mode: PlasmaMode,
    seed: u64,
    t: f32,
    state: &SceneState,
) {
    const RAMP: &[u8] = b" .:-=+*#%@";
    let w = usize::from(rect.width);
    let h = usize::from(rect.height);
    let buf_w = usize::from(buf.area.width);
    let bx = usize::from(rect.x.saturating_sub(buf.area.x));
    let by = usize::from(rect.y.saturating_sub(buf.area.y));
    FALLBACK_FB.with(|cell| {
        let mut fb = cell.borrow_mut();
        fb.resize_no_clear(w, h);
        render_hd(&mut fb, mode, theme::pal(), seed, t);
        for y in 0..h {
            let src_row = y * w * 4;
            let dst_row = (by + y) * buf_w + bx;
            for x in 0..w {
                let si = src_row + x * 4;
                let luma = (u16::from(fb.rgba[si]) * 3
                    + u16::from(fb.rgba[si + 1]) * 6
                    + u16::from(fb.rgba[si + 2]))
                    / 10;
                let idx = (usize::from(luma) * (RAMP.len() - 1)) / 255;
                let glyph = std::str::from_utf8(&RAMP[idx..=idx]).unwrap_or(" ");
                let cell = &mut buf.content[dst_row + x];
                cell.set_symbol(glyph);
                cell.fg = if state.reduced_color {
                    Color::White
                } else {
                    Color::Rgb(fb.rgba[si], fb.rgba[si + 1], fb.rgba[si + 2])
                };
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn test_state(mode: PlasmaMode, ascii: bool, reduced: bool) -> SceneState<'static> {
        static EMPTY: OnceLock<BTreeMap<String, crate::model::Snapshot>> = OnceLock::new();
        SceneState {
            tick: 45,
            clock: 1_791_072_000,
            seed: 42,
            rotation: 0,
            mesh: crate::mesh::Mesh::Torus,
            camera: Default::default(),
            scope_mode: Default::default(),
            plasma_mode: mode,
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
            accent: Color::Magenta,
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

    #[test]
    fn all_eight_modes_produce_distinct_hd_frames() {
        let pal = crate::palette::ThemeId::default().palette();
        let mut hashes = Vec::new();
        for mode in PlasmaMode::ALL {
            let mut fb = PixelFb::default();
            fb.resize_fill_bg(96, 64, [0, 0, 0]);
            render_hd(&mut fb, mode, pal, 42, 1.5);
            let h = fb.rgba.iter().fold(0xcbf2_9ce4_8422_2325u64, |acc, &b| {
                (acc ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
            });
            assert!(!hashes.contains(&h), "duplicate output for {:?}", mode);
            hashes.push(h);
        }
    }

    const PARITY_W: usize = 240;
    const PARITY_H: usize = 120;
    const _: () = assert!(PARITY_W * PARITY_H > SERIAL_PIXELS);

    fn render_serial_hd(mode: PlasmaMode, pal: Palette) -> PixelFb {
        let serial = std::sync::Mutex::new(PixelFb::default());
        holo::pool::par_for_index(1, 1, |_, _| {
            let mut fb = serial.lock().expect("serial plasma framebuffer");
            fb.resize_fill_bg(PARITY_W, PARITY_H, [0, 0, 0]);
            render_hd(&mut fb, mode, pal, 42, 1.5);
        });
        serial.into_inner().expect("serial plasma framebuffer")
    }

    #[test]
    fn parallel_rows_match_forced_serial_execution_bit_exactly() {
        let pal = crate::palette::ThemeId::default().palette();
        for mode in PlasmaMode::ALL {
            let mut parallel = PixelFb::default();
            parallel.resize_fill_bg(PARITY_W, PARITY_H, [0, 0, 0]);
            render_hd(&mut parallel, mode, pal, 42, 1.5);
            let serial = render_serial_hd(mode, pal);
            assert_eq!(
                parallel.rgba, serial.rgba,
                "parallel divergence in {mode:?}"
            );
        }
    }

    #[test]
    fn modes_render_safely_across_sizes_and_ascii() {
        for mode in PlasmaMode::ALL {
            for (w, h) in [(1, 1), (12, 4), (40, 14), (100, 30)] {
                let rect = Rect::new(0, 0, w, h);
                let mut buf = Buffer::empty(rect);
                render(&mut buf, rect, &test_state(mode, false, false));
                let mut ascii_buf = Buffer::empty(rect);
                render(&mut ascii_buf, rect, &test_state(mode, true, true));
                assert!(ascii_buf.content.iter().all(|c| c.symbol().is_ascii()));
            }
        }
    }

    #[test]
    fn mode_stepping_and_tabs_round_trip() {
        let mut m = PlasmaMode::Lava;
        for _ in 0..PlasmaMode::ALL.len() {
            m = m.step(true);
        }
        assert_eq!(m, PlasmaMode::Lava);
        assert_eq!(PlasmaMode::Lava.step(false), PlasmaMode::Nebula);
        let rects = tab_rects(Rect::new(0, 0, 120, 20), PlasmaMode::Vortex);
        assert!(rects.iter().all(|(r, _)| !r.is_empty()));
    }
}
