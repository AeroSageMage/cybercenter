//! Cinema-grade HOLOCORE v3 cosmic VFX for Meteor Shower, Pulsar Array, and Warp Tunnel.
//! Combines multi-threaded `par_rows_mut` volumetric HDR phosphor shaders (with 4x4 Bayer
//! anti-banding dither) and razor-sharp vector/particle overlays. Zero hardcoded RGB
//! (100% `theme::pal()`), strictly monotonic infinite motion, zero per-frame allocations,
//! and strict Lizard `CCN <= 10`.
use crate::{
    holo::{
        cache::{self, BackdropKey},
        color_rgb,
        fb::{self, PixelFb},
        palette_hash, pool, stage25d,
    },
    palette::Palette,
};
use std::{
    cell::RefCell,
    f32::consts::{PI as PI_F32, TAU as TAU_F32},
    f64::consts::TAU,
    sync::OnceLock,
};

const LUT_N: usize = 512;
const LUT_SCALE: f32 = LUT_N as f32 / TAU_F32;

#[derive(Clone, Copy)]
pub(super) struct CosmicPal {
    pub night: [u8; 3],
    pub white: [u8; 3],
    pub primary: [u8; 3],
    pub secondary: [u8; 3],
    pub warn: [u8; 3],
    pub alert: [u8; 3],
    pub f_white: [f32; 3],
    pub f_primary: [f32; 3],
    pub f_secondary: [f32; 3],
    pub f_warn: [f32; 3],
    pub f_alert: [f32; 3],
}

impl CosmicPal {
    pub(super) fn from_palette(pal: Palette) -> Self {
        let night = color_rgb(pal.night_bg);
        let white = color_rgb(pal.text);
        let primary = color_rgb(pal.primary);
        let secondary = color_rgb(pal.secondary);
        let warn = color_rgb(pal.warn);
        let alert = color_rgb(pal.alert);
        Self {
            night,
            white,
            primary,
            secondary,
            warn,
            alert,
            f_white: rgb_f32(white),
            f_primary: rgb_f32(primary),
            f_secondary: rgb_f32(secondary),
            f_warn: rgb_f32(warn),
            f_alert: rgb_f32(alert),
        }
    }

    pub(super) fn star(&self, s: u64) -> [u8; 3] {
        match s & 15 {
            0..=5 => self.white,
            6..=10 => self.secondary,
            11..=13 => self.primary,
            _ => self.warn,
        }
    }
}

#[inline(always)]
fn rgb_f32(c: [u8; 3]) -> [f32; 3] {
    [f32::from(c[0]), f32::from(c[1]), f32::from(c[2])]
}

#[inline(always)]
fn add_tint(acc: &mut [f32; 3], c: [f32; 3], w: f32) {
    acc[0] += c[0] * w;
    acc[1] += c[1] * w;
    acc[2] += c[2] * w;
}

#[inline(always)]
fn mix_f32(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let f = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ]
}

#[inline(always)]
fn add_rgb_hdr(px: &mut [u8; 4], acc: [f32; 3], x: usize, y: usize) {
    let dither = (fb::bayer4(x, y) - 0.5) * 1.2;
    let nr = f32::from(px[0]) + acc[0] + dither;
    let ng = f32::from(px[1]) + acc[1] + dither;
    let nb = f32::from(px[2]) + acc[2] + dither;
    let peak = nr.max(ng).max(nb);
    let over = (peak - 255.0).max(0.0) * 0.42;
    px[0] = (nr + over).clamp(0.0, 255.0) as u8;
    px[1] = (ng + over).clamp(0.0, 255.0) as u8;
    px[2] = (nb + over).clamp(0.0, 255.0) as u8;
    px[3] = 255;
}

/// Evaluates a smooth volumetric HDR shader on a coarse `step`-pixel grid in parallel
/// (zero steady-state allocations) and bilinearly upsamples additively onto `fb.rgba`.
fn add_volumetric_bilinear(
    fb: &mut PixelFb,
    rect: (usize, usize, usize, usize),
    step: usize,
    eval: impl Fn(f32, f32) -> [f32; 3] + Sync,
) {
    let (x0, x1, y0, y1) = rect;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let step = step.max(1);
    let (rw, rh) = (x1 - x0, y1 - y0);
    let gw = rw.div_ceil(step) + 1;
    let gh = rh.div_ceil(step) + 1;
    thread_local! {
        static VOL_GRID: RefCell<Vec<Vec<[f32; 3]>>> = const { RefCell::new(Vec::new()) };
    }
    VOL_GRID.with(|cell| {
        let mut grid = cell.borrow_mut();
        if grid.len() < gh {
            grid.resize_with(gh, Vec::new);
        }
        for row in grid.iter_mut().take(gh) {
            if row.len() < gw {
                row.resize(gw, [0.0; 3]);
            }
        }
        let rows = &mut grid[..gh];
        pool::par_slices_mut(rows, |gy, row| {
            let py = (y0 + gy * step) as f32 + 0.5;
            for (gx, slot) in row[..gw].iter_mut().enumerate() {
                let px = (x0 + gx * step) as f32 + 0.5;
                *slot = eval(px, py);
            }
        });
        upsample_volumetric_rows(fb, (x0, x1, y0, y1), step, gw, rows);
    });
}

fn upsample_volumetric_rows(
    fb: &mut PixelFb,
    rect: (usize, usize, usize, usize),
    step: usize,
    gw: usize,
    grid: &[Vec<[f32; 3]>],
) {
    let (x0, x1, y0, y1) = rect;
    let stride = fb.w * 4;
    let slice = &mut fb.rgba[y0 * stride..y1 * stride];
    let inv_s = (step as f32).recip();
    let rw = x1 - x0;
    pool::par_rows_mut(slice, stride, 1, 20, |ry0, stripe| {
        for (ry, row) in stripe.chunks_exact_mut(stride).enumerate() {
            let local_y = ry0 + ry;
            let gy = local_y / step;
            let wy = (local_y - gy * step) as f32 * inv_s;
            let ra = &grid[gy];
            let rb = &grid[gy + 1];
            let pixels = &mut row.as_chunks_mut::<4>().0[x0..x1];
            upsample_volumetric_span(pixels, x0, y0 + local_y, rw, step, inv_s, gw, wy, ra, rb);
        }
    });
}

/// 4x4 Bayer dither table in Q8 fixed-point (`[-144, +144]` = `[-0.56, +0.56]` LSB).
const BAYER_Q8: [i32; 16] = [
    -144, 0, -108, 36, 72, -72, 108, -36, -90, 54, -126, 18, 126, -18, 90, -54,
];

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn upsample_volumetric_span(
    pixels: &mut [[u8; 4]],
    x0: usize,
    y: usize,
    rw: usize,
    step: usize,
    inv_s: f32,
    gw: usize,
    wy: f32,
    ra: &[[f32; 3]],
    rb: &[[f32; 3]],
) {
    let by = (y & 3) << 2;
    for gx in 0..(gw - 1) {
        let left = mix_f32(ra[gx], rb[gx], wy);
        let right = mix_f32(ra[gx + 1], rb[gx + 1], wy);
        if left[0] + left[1] + left[2] + right[0] + right[1] + right[2] <= 1.2 {
            continue;
        }
        let mut r = (left[0] * 256.0) as i32;
        let mut g = (left[1] * 256.0) as i32;
        let mut b = (left[2] * 256.0) as i32;
        let dr = ((right[0] - left[0]) * inv_s * 256.0) as i32;
        let dg = ((right[1] - left[1]) * inv_s * 256.0) as i32;
        let db = ((right[2] - left[2]) * inv_s * 256.0) as i32;
        let rx0 = gx * step;
        let rx1 = (rx0 + step).min(rw);
        for (k, px) in pixels[rx0..rx1].iter_mut().enumerate() {
            let d = BAYER_Q8[by | ((x0 + rx0 + k) & 3)];
            let nr = i32::from(px[0]) + ((r + d) >> 8);
            let ng = i32::from(px[1]) + ((g + d) >> 8);
            let nb = i32::from(px[2]) + ((b + d) >> 8);
            let peak = nr.max(ng).max(nb);
            let over = ((peak - 255).max(0) * 107) >> 8;
            px[0] = (nr + over).clamp(0, 255) as u8;
            px[1] = (ng + over).clamp(0, 255) as u8;
            px[2] = (nb + over).clamp(0, 255) as u8;
            px[3] = 255;
            r += dr;
            g += dg;
            b += db;
        }
    }
}

fn sin_table() -> &'static [f32; LUT_N] {
    static LUT: OnceLock<[f32; LUT_N]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (TAU_F32 * i as f32 / LUT_N as f32).sin()))
}

#[inline(always)]
fn sin_lut(lut: &[f32; LUT_N], rad: f32) -> f32 {
    let i = (rad * LUT_SCALE).floor() as i32;
    lut[(i & (LUT_N as i32 - 1)) as usize]
}

#[inline(always)]
fn cos_lut(lut: &[f32; LUT_N], rad: f32) -> f32 {
    let i = (rad * LUT_SCALE).floor() as i32;
    lut[((i + (LUT_N as i32 / 4)) & (LUT_N as i32 - 1)) as usize]
}

/// Smooth fast approximation to `exp(-x)` for `x >= 0` (~2% error, zero transcendentals).
#[inline(always)]
fn fast_neg_exp(x: f32) -> f32 {
    let xc = x.max(0.0);
    let b = 1.0 + xc * (0.25 + xc * 0.04);
    let b2 = b * b;
    (b2 * b2).recip()
}

/// Fast continuous four-quadrant `atan2(y, x)` accurate to `< 0.005 rad`.
#[inline(always)]
fn fast_atan2(y: f32, x: f32) -> f32 {
    let ay = y.abs() + 1e-7;
    let (r, base) = if x >= 0.0 {
        ((x - ay) / (x + ay), std::f32::consts::FRAC_PI_4)
    } else {
        ((x + ay) / (ay - x), 3.0 * std::f32::consts::FRAC_PI_4)
    };
    let ang = base + (0.1963 * r * r - 0.9817) * r;
    if y < 0.0 { -ang } else { ang }
}

#[inline(always)]
fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[inline(always)]
fn unit(x: u64) -> f64 {
    ((x & 0x00ff_ffff) as f64) * (1.0 / 16_777_216.0)
}

/// Smooth 3-segment tapered lens-flare diffraction spikes (bright core tapering to gossamer tips).
fn draw_tapered_spikes(fb: &mut PixelFb, cx: f32, cy: f32, len: f32, rgb: [u8; 3], alpha: f32) {
    if len < 3.0 || alpha <= 0.02 {
        return;
    }
    const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
    const AXES: [(f32, f32, f32); 4] = [
        (1.0, 0.0, 1.0),
        (0.0, 1.0, 0.88),
        (D, D, 0.42),
        (D, -D, 0.42),
    ];
    for (dx, dy, scale) in AXES {
        let arm = len * scale;
        let a0 = alpha * scale;
        draw_tapered_ray(fb, (cx, cy), (dx, dy), arm, rgb, a0);
        draw_tapered_ray(fb, (cx, cy), (-dx, -dy), arm, rgb, a0);
    }
}

fn draw_tapered_ray(
    fb: &mut PixelFb,
    c: (f32, f32),
    dir: (f32, f32),
    len: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    const STOPS: [(f32, f32, f32, f32); 3] = [
        (0.0, 0.34, 0.72, 1.0),
        (0.32, 0.68, 0.48, 0.50),
        (0.66, 1.00, 0.30, 0.20),
    ];
    for (t0, t1, hw, w) in STOPS {
        let p0 = (c.0 + dir.0 * len * t0, c.1 + dir.1 * len * t0);
        let p1 = (c.0 + dir.0 * len * t1, c.1 + dir.1 * len * t1);
        fb.line_aa(p0, p1, rgb, hw, hw * 2.1, (alpha * w).min(0.95), true);
    }
}

fn deep_cosmos_stars(
    fb: &mut PixelFb,
    seed: u64,
    tick: u64,
    cp: &CosmicPal,
    count: usize,
    limb: Option<EarthLimb>,
) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let t = tick as f64 * 0.036;
    for i in 0..count {
        let s = mix(seed ^ 0x55aa_0101 ^ (i as u64 + 1).wrapping_mul(0x517c_c1b7));
        let bx = unit(s) as f32 * w;
        let by = unit(mix(s ^ 0x33cc)) as f32 * h;
        if limb.is_some_and(|l| by > l.y_at(bx) - 2.0) {
            continue;
        }
        draw_cosmos_star(fb, bx, by, s, t, cp);
    }
}

fn draw_cosmos_star(fb: &mut PixelFb, bx: f32, by: f32, s: u64, t: f64, cp: &CosmicPal) {
    let tw = 0.48 + 0.52 * (t * (0.7 + unit(s >> 8) * 2.0) + unit(s >> 16) * TAU).sin();
    let rgb = cp.star(s);
    let tier = s & 63;
    let (cr, hr, a) = if tier == 0 {
        (1.15, 3.4, (0.62 + 0.34 * tw) as f32)
    } else if tier < 9 {
        (0.75, 1.9, (0.34 + 0.34 * tw) as f32)
    } else {
        (0.45, 1.0, (0.14 + 0.24 * tw) as f32)
    };
    fb.dot_glow(bx, by, rgb, cr, hr, a, true);
    if tier == 0 {
        draw_tapered_spikes(fb, bx, by, 7.5 + 3.5 * tw as f32, cp.white, 0.48 * a);
    }
}

// ============================================================================
// 1. METEOR SHOWER — ISS-Orbit Perseid Bolide Storm
// ============================================================================

#[derive(Clone, Copy)]
struct EarthLimb {
    cx: f32,
    cy: f32,
    rad: f32,
    airglow_alt: f32,
    h: f32,
}

impl EarthLimb {
    fn new(w: f32, h: f32) -> Self {
        let rad = w.max(h * 1.4) * 1.62;
        Self {
            cx: w * 0.51,
            cy: h + rad - h * 0.115,
            rad,
            airglow_alt: (h * 0.032).clamp(10.0, 32.0),
            h,
        }
    }

    #[inline(always)]
    fn y_at(self, x: f32) -> f32 {
        let dx = x - self.cx;
        self.cy - (self.rad * self.rad - dx * dx).max(1.0).sqrt()
    }
}

pub(super) fn gpu_meteor_shower(fb: &mut PixelFb, pal: Palette, seed: u64, tick: u64) {
    let cp = CosmicPal::from_palette(pal);
    let (w, h) = (fb.w as f32, fb.h as f32);
    let limb = EarthLimb::new(w, h);
    let key = BackdropKey {
        tag: 413,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: palette_hash(pal),
        params: seed,
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_meteor_sky_volumetric(fb, limb, seed, &cp);
    });
    let star_count = ((fb.w * fb.h) / 3000).clamp(180, 440);
    deep_cosmos_stars(fb, seed ^ 0x2222, tick, &cp, star_count, Some(limb));
    draw_milky_way_stars(fb, limb, seed, tick, &cp);
    draw_earth_city_lights(fb, limb, seed, tick, &cp);

    // Off-screen upper-left radiant fans meteors dramatically across the entire 16:9 sky.
    let rad_x = w * (-0.06 + (unit(mix(seed ^ 0x7711)) as f32 - 0.5) * 0.08);
    let rad_y = h * (-0.09 + (unit(mix(seed ^ 0x7722)) as f32 - 0.5) * 0.08);
    let diag = w.hypot(h);
    for i in 0..26usize {
        draw_radiant_meteor(fb, (rad_x, rad_y), diag, limb, seed, i, tick, false, &cp);
    }
    for i in 0..5usize {
        draw_radiant_meteor(
            fb,
            (rad_x, rad_y),
            diag,
            limb,
            seed ^ 0x9911,
            i,
            tick,
            true,
            &cp,
        );
    }
}

/// Silky-smooth volumetric diagonal Milky Way dust lane + ISS Earth airglow limb.
fn draw_meteor_sky_volumetric(fb: &mut PixelFb, limb: EarthLimb, seed: u64, cp: &CosmicPal) {
    let (w, h) = (fb.w, fb.h);
    if w < 16 || h < 16 {
        return;
    }
    let lut = sin_table();
    let inv_w = (w as f32).recip();
    let inv_h = (h as f32).recip();
    let phase = (unit(mix(seed ^ 0x1a2b)) * TAU) as f32;
    let stride = w * 4;
    pool::par_rows_mut(&mut fb.rgba, stride, 1, 24, |y0, stripe| {
        for (ry, row) in stripe.chunks_exact_mut(stride).enumerate() {
            let y = y0 + ry;
            let yf = y as f32 + 0.5;
            let yn = yf * inv_h;
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let xf = x as f32 + 0.5;
                shade_meteor_sky_px(px, (x, y), (xf, yf), (xf * inv_w, yn), limb, phase, lut, cp);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn shade_meteor_sky_px(
    px: &mut [u8; 4],
    ixy: (usize, usize),
    xy: (f32, f32),
    uv: (f32, f32),
    limb: EarthLimb,
    phase: f32,
    lut: &[f32; LUT_N],
    cp: &CosmicPal,
) {
    let dx_e = xy.0 - limb.cx;
    let dy_e = xy.1 - limb.cy;
    let alt = (dx_e * dx_e + dy_e * dy_e).sqrt() - limb.rad;
    if alt < -1.8 {
        *px = [cp.night[0], cp.night[1], cp.night[2], 255];
        return;
    }
    let mut acc = milky_way_glow(uv, phase, lut, cp);
    if alt < limb.h * 0.24 {
        add_earth_airglow(&mut acc, alt, limb, cp);
    }
    if alt < 2.2 {
        // Sub-pixel smoothstep AA across Earth's horizon curvature (zero stair-stepping).
        let u = ((alt + 1.8) * 0.25).clamp(0.0, 1.0);
        let aa = u * u * (3.0 - 2.0 * u);
        let mut sky = *px;
        add_rgb_hdr(&mut sky, acc, ixy.0, ixy.1);
        px[0] = (cp.night[0] as f32 * (1.0 - aa) + sky[0] as f32 * aa) as u8;
        px[1] = (cp.night[1] as f32 * (1.0 - aa) + sky[1] as f32 * aa) as u8;
        px[2] = (cp.night[2] as f32 * (1.0 - aa) + sky[2] as f32 * aa) as u8;
        px[3] = 255;
        return;
    }
    add_rgb_hdr(px, acc, ixy.0, ixy.1);
}

#[inline(always)]
fn milky_way_glow(uv: (f32, f32), phase: f32, lut: &[f32; LUT_N], cp: &CosmicPal) -> [f32; 3] {
    // Diagonal galactic plane sweeping bottom-left -> top-right (perpendicular to meteors).
    let (u, v) = (
        uv.0 * 0.84 - (uv.1 - 0.5) * 0.54,
        (uv.1 - 0.82) * 0.84 + uv.0 * 0.54,
    );
    let band = fast_neg_exp(v * v * 28.0);
    if band < 0.015 {
        return [0.0; 3];
    }
    let c1 = 0.5 + 0.5 * sin_lut(lut, u * 7.5 + phase + sin_lut(lut, v * 11.0) * 1.1);
    let c2 = 0.5 + 0.5 * cos_lut(lut, u * 16.0 - v * 14.0 + phase * 1.7);
    let rift =
        1.0 - 0.52 * fast_neg_exp((v + 0.018 * sin_lut(lut, u * 9.0 + phase)).powi(2) * 260.0);
    let density = band * (0.45 + 0.42 * c1 + 0.28 * c2) * rift;
    let core_warm = fast_neg_exp((u - 0.36).powi(2) * 9.0 + v * v * 48.0);
    let mut acc = [0.0f32; 3];
    add_tint(&mut acc, cp.f_secondary, density * 0.14);
    add_tint(&mut acc, cp.f_primary, density * c1 * 0.10);
    add_tint(&mut acc, cp.f_warn, core_warm * rift * 0.09);
    acc
}

#[inline(always)]
fn add_earth_airglow(acc: &mut [f32; 3], alt: f32, limb: EarthLimb, cp: &CosmicPal) {
    let a = alt.max(0.0);
    let thin = fast_neg_exp(a / (limb.airglow_alt * 0.32));
    let o557 = fast_neg_exp(((a - limb.airglow_alt) / (limb.airglow_alt * 0.56)).powi(2));
    let scatter = fast_neg_exp(a / (limb.airglow_alt * 2.6));
    add_tint(acc, cp.f_white, thin * 0.24);
    add_tint(acc, cp.f_secondary, thin * 0.34 + scatter * 0.13);
    add_tint(acc, cp.f_primary, o557 * 0.34 + thin * 0.18);
}

fn draw_milky_way_stars(fb: &mut PixelFb, limb: EarthLimb, seed: u64, tick: u64, cp: &CosmicPal) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let count = ((fb.w * fb.h) / 4200).clamp(140, 280);
    let t = tick as f64 * 0.025;
    for i in 0..count {
        let s = mix(seed ^ 0x3b8c ^ (i as u64 + 13).wrapping_mul(0x9e37_79b9));
        let u = unit(s) as f32;
        // Triangular-Gaussian offset tightly clustered along the diagonal Milky Way band.
        let v = ((unit(s >> 12) + unit(s >> 24) - 1.0) as f32) * 0.17;
        let x = (u * 1.06 - 0.03) * w;
        let y = (0.82 - u * 0.68 + v) * h;
        if x < 1.0 || x >= w - 1.0 || y < 1.0 || y > limb.y_at(x) - 3.0 {
            continue;
        }
        let tw = 0.55 + 0.45 * (t + unit(s >> 6) * TAU).sin() as f32;
        let col = if (s & 7) == 0 {
            cp.warn
        } else if (s & 1) == 0 {
            cp.white
        } else {
            cp.secondary
        };
        fb.dot_glow(x, y, col, 0.38, 0.95, 0.16 + 0.24 * tw, true);
    }
}

/// Tiny golden metropolitan night-light clusters shimmering on Earth's dark curved nightside.
fn draw_earth_city_lights(fb: &mut PixelFb, limb: EarthLimb, seed: u64, tick: u64, cp: &CosmicPal) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let t = tick as f32 * 0.04;
    for cluster in 0..5usize {
        let cs = mix(seed ^ 0x88cc ^ (cluster as u64 + 3).wrapping_mul(0x517c_c1b7));
        let cx = w * (0.14 + cluster as f32 * 0.18 + (unit(cs) as f32 - 0.5) * 0.08);
        let top_y = limb.y_at(cx) + 10.0;
        if top_y >= h - 4.0 {
            continue;
        }
        let cy = top_y + (h - top_y) * (0.24 + unit(cs >> 12) as f32 * 0.52);
        fb.dot_glow(cx, cy, cp.warn, 0.0, 14.0, 0.14, true);
        for k in 0..7usize {
            let ks = mix(cs ^ (k as u64 + 1).wrapping_mul(0x2545_f491));
            let px = cx + (unit(ks) as f32 - 0.5) * 32.0;
            let py = cy + (unit(ks >> 16) as f32 - 0.5) * 12.0;
            if py <= limb.y_at(px) + 4.0 || py >= h - 1.0 {
                continue;
            }
            let flick = 0.72 + 0.28 * (t + k as f32 * 1.9 + cluster as f32).sin();
            fb.dot_glow(px, py, cp.warn, 0.65, 2.0, 0.58 * flick, true);
            if k == 0 {
                fb.dot_glow(px, py, cp.white, 0.55, 1.3, 0.72 * flick, true);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_radiant_meteor(
    fb: &mut PixelFb,
    radiant: (f32, f32),
    diag: f32,
    limb: EarthLimb,
    seed: u64,
    idx: usize,
    tick: u64,
    bolide: bool,
    cp: &CosmicPal,
) {
    let s = mix(seed ^ (idx as u64 + 31).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let s2 = mix(s ^ 0x517c_c1b7);
    let speed = if bolide {
        0.0050 + unit(s) * 0.0028
    } else {
        0.0082 + unit(s) * 0.0135
    };
    // Stagger the 5 hero bolides evenly so 2-3 dramatic bolides & 1 flaring airburst always shine.
    let base_p = if bolide {
        (idx as f64 * 0.20 + 0.14 + unit(s2) * 0.07).fract()
    } else {
        unit(s2)
    };
    let phase = (base_p + tick as f64 * speed).fract();
    let ang = 0.20 + unit(s >> 14) * 0.86;
    let (dy, dx) = (ang.sin() as f32, ang.cos() as f32);
    let start_r = diag * (0.08 + unit(s2 >> 12) as f32 * 0.16);
    let run_len = diag
        * if bolide {
            0.86
        } else {
            0.56 + unit(s >> 22) as f32 * 0.36
        };
    let dist = start_r + (phase as f32).powf(1.16) * run_len;
    let head = (radiant.0 + dx * dist, radiant.1 + dy * dist);
    let limb_fade = ((limb.y_at(head.0) + 8.0 - head.1) / 36.0).clamp(0.0, 1.0);
    let env = meteor_envelope(phase as f32, bolide) * limb_fade;
    if env < 0.03 {
        return;
    }
    let persp = (dist / (diag * 0.45)).clamp(0.45, 1.40);
    let tail_len = (diag
        * (if bolide {
            0.25
        } else {
            0.08 + unit(s2 >> 18) as f32 * 0.12
        })
        * persp)
        .clamp(28.0, if bolide { 420.0 } else { 220.0 });
    let wake_col = meteor_wake_col(s, bolide, cp);
    draw_tapered_wake(fb, head, (dx, dy), tail_len, env, bolide, wake_col, cp);
    draw_meteor_head(fb, head, env, bolide, wake_col, cp);
    if bolide {
        draw_bolide_sparks(fb, head, (dx, dy), tail_len, s, phase as f32, env, cp);
        draw_bolide_airburst(fb, head, phase as f32, s, env, cp);
    }
}

fn meteor_wake_col(s: u64, bolide: bool, cp: &CosmicPal) -> [u8; 3] {
    if bolide {
        cp.warn
    } else if (s & 3) == 0 {
        cp.alert
    } else if (s & 1) == 0 {
        cp.primary
    } else {
        cp.secondary
    }
}

fn meteor_envelope(p: f32, bolide: bool) -> f32 {
    let rise = (p / 0.16).clamp(0.0, 1.0);
    let fade_start = if bolide { 0.80 } else { 0.72 };
    let fall = ((1.0 - p) / (1.0 - fade_start)).clamp(0.0, 1.0);
    rise.sqrt() * fall.powf(1.35)
}

#[allow(clippy::too_many_arguments)]
fn draw_tapered_wake(
    fb: &mut PixelFb,
    head: (f32, f32),
    dir: (f32, f32),
    len: f32,
    env: f32,
    bolide: bool,
    wake_col: [u8; 3],
    cp: &CosmicPal,
) {
    // 7 overlapping temperature-graded segments + wide luminous plasma sheath on bolides.
    const N: usize = 7;
    let base_w = if bolide { 2.55 } else { 1.18 };
    for k in 0..N {
        let t0 = k as f32 / N as f32;
        let t1 = (k + 1) as f32 / N as f32;
        let tm = (t0 + t1) * 0.5;
        let p0 = (head.0 - dir.0 * len * t0, head.1 - dir.1 * len * t0);
        let p1 = (head.0 - dir.0 * len * t1, head.1 - dir.1 * len * t1);
        let taper = (1.0 - tm).powf(1.55);
        let col = wake_segment_color(tm, bolide, wake_col, cp);
        let hw = (base_w * taper).max(0.34);
        let glow = if bolide {
            5.8 * (0.35 + 0.65 * taper)
        } else if k < 4 {
            2.2 * taper
        } else {
            0.0
        };
        let alpha = (0.96 * taper * env).clamp(0.02, 0.98);
        if bolide && k < 5 {
            let ion_a = 0.28 * (1.0 - tm).powf(1.2) * env;
            fb.line_aa(
                p0,
                p1,
                cp.primary,
                hw * 1.6,
                7.2 * (1.0 - tm * 0.45),
                ion_a,
                true,
            );
        }
        fb.line_aa(p0, p1, col, hw, glow, alpha, true);
    }
}

fn wake_segment_color(tm: f32, bolide: bool, wake_col: [u8; 3], cp: &CosmicPal) -> [u8; 3] {
    if tm < 0.22 {
        stage25d::lerp_rgb(cp.white, cp.warn, tm / 0.22)
    } else if tm < 0.54 {
        let mid = if bolide { cp.alert } else { wake_col };
        stage25d::lerp_rgb(cp.warn, mid, (tm - 0.22) / 0.32)
    } else {
        let tail = if bolide { cp.primary } else { cp.secondary };
        stage25d::lerp_rgb(wake_col, tail, (tm - 0.54) / 0.46)
    }
}

fn draw_meteor_head(
    fb: &mut PixelFb,
    head: (f32, f32),
    env: f32,
    bolide: bool,
    wake_col: [u8; 3],
    cp: &CosmicPal,
) {
    if bolide {
        fb.dot_glow(head.0, head.1, cp.primary, 0.0, 26.0, 0.36 * env, true);
        fb.dot_glow(head.0, head.1, wake_col, 2.8, 13.5, 0.90 * env, true);
        fb.dot_glow(head.0, head.1, cp.white, 2.0, 5.2, 1.0 * env, true);
        draw_tapered_spikes(fb, head.0, head.1, 20.0 * env, cp.white, 0.78 * env);
    } else {
        fb.dot_glow(head.0, head.1, wake_col, 1.2, 4.8, 0.74 * env, true);
        fb.dot_glow(head.0, head.1, cp.white, 0.95, 2.4, 0.96 * env, true);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_bolide_sparks(
    fb: &mut PixelFb,
    head: (f32, f32),
    dir: (f32, f32),
    len: f32,
    s: u64,
    phase: f32,
    env: f32,
    cp: &CosmicPal,
) {
    let perp = (-dir.1, dir.0);
    for k in 0..14usize {
        let ks = mix(s ^ (k as u64 + 7).wrapping_mul(0x2545_f491));
        let frac = ((unit(ks) as f32 + phase * (1.9 + unit(ks >> 8) as f32)) % 1.0).max(0.05);
        let back = len * (0.04 + frac * 0.80);
        let drift = (unit(ks >> 16) as f32 - 0.5) * 24.0 * frac;
        let sx = head.0 - dir.0 * back + perp.0 * drift;
        let sy = head.1 - dir.1 * back + perp.1 * drift;
        let flick = 0.55 + 0.45 * (phase * 40.0 + k as f32 * 2.3).sin().abs();
        let sa = (1.0 - frac).powf(1.25) * env * flick * 0.92;
        let col = if k.is_multiple_of(3) {
            cp.alert
        } else {
            cp.warn
        };
        fb.dot_glow(sx, sy, col, 0.85, 2.8, sa, true);
    }
}

fn draw_bolide_airburst(
    fb: &mut PixelFb,
    head: (f32, f32),
    phase: f32,
    s: u64,
    env: f32,
    cp: &CosmicPal,
) {
    let peak = 0.62 + (unit(s >> 20) as f32 - 0.5) * 0.10;
    let d = ((phase - peak) / 0.12).abs();
    if d >= 1.0 {
        return;
    }
    let burst = (1.0 - d * d).powi(2) * env;
    // Organic incandescent plasma flash + scattering fragmentation splinters (no rigid ring).
    fb.dot_glow(
        head.0,
        head.1,
        cp.primary,
        0.0,
        44.0 * burst + 10.0,
        0.34 * burst,
        true,
    );
    fb.dot_glow(
        head.0,
        head.1,
        cp.warn,
        0.0,
        28.0 * burst + 7.0,
        0.58 * burst,
        true,
    );
    fb.dot_glow(
        head.0,
        head.1,
        cp.white,
        2.2 * burst,
        10.0 * burst + 3.0,
        0.94 * burst,
        true,
    );
    draw_tapered_spikes(fb, head.0, head.1, 34.0 * burst, cp.white, 0.92 * burst);
    let spread = 6.0 + (1.0 - burst) * 28.0;
    for k in 0..6usize {
        let ks = mix(s ^ (k as u64 + 19).wrapping_mul(0x517c_c1b7));
        let a = (unit(ks) * TAU) as f32;
        let dist = spread * (0.45 + unit(ks >> 12) as f32 * 0.75);
        let px = head.0 + a.cos() * dist;
        let py = head.1 + a.sin() * dist;
        let col = if k.is_multiple_of(2) {
            cp.warn
        } else {
            cp.alert
        };
        fb.dot_glow(px, py, col, 0.9, 3.2, 0.85 * burst, true);
    }
}

// ============================================================================
// 2. PULSAR ARRAY — Crab-Nebula Relativistic Magnetar Observatory
// ============================================================================

#[derive(Clone, Copy)]
struct PulsarSpec {
    cx: f32,
    cy: f32,
    rad: f32,
    tilt: f32,
    spin: f32,
    jet_ang: f32,
    flare: f32,
    jet_col: [u8; 3],
    disk_col: [u8; 3],
    f_jet: [f32; 3],
    f_disk: [f32; 3],
}

pub(super) fn gpu_pulsar_array(fb: &mut PixelFb, pal: Palette, seed: u64, tick: u64) {
    let cp = CosmicPal::from_palette(pal);
    let (w, h) = (fb.w as f32, fb.h as f32);
    let t = tick as f64 * 0.026;
    let star_count = ((fb.w * fb.h) / 3400).clamp(170, 400);
    deep_cosmos_stars(fb, seed ^ 0x4444, tick, &cp, star_count, None);

    // Distant background sister pulsar (upper-left) + towering hero magnetar (right-center).
    let bg_s = mix(seed ^ 0x44aa_1001);
    let bg_spec = build_pulsar_spec(
        w * (0.17 + (unit(bg_s) as f32 - 0.5) * 0.05),
        h * (0.27 + (unit(bg_s >> 16) as f32 - 0.5) * 0.07),
        w.min(h) * 0.165,
        bg_s,
        t * 1.35,
        -0.50,
        cp.secondary,
        cp.alert,
    );
    draw_pulsar_complete(fb, &bg_spec, bg_s, t as f32, false, &cp);

    let hero_s = mix(seed ^ 0x44bb_2002);
    let hero_spec = build_pulsar_spec(
        w * (0.56 + (unit(hero_s) as f32 - 0.5) * 0.04),
        h * (0.52 + (unit(hero_s >> 16) as f32 - 0.5) * 0.04),
        w.min(h) * 0.39,
        hero_s,
        t,
        0.42,
        cp.primary,
        cp.warn,
    );
    draw_pulsar_complete(fb, &hero_spec, hero_s, t as f32, true, &cp);
}

#[allow(clippy::too_many_arguments)]
fn build_pulsar_spec(
    cx: f32,
    cy: f32,
    rad: f32,
    s: u64,
    t: f64,
    base_tilt: f32,
    jet_col: [u8; 3],
    disk_col: [u8; 3],
) -> PulsarSpec {
    let rate = 0.72 + unit(s >> 8) * 0.42;
    let spin = (t * rate + unit(s >> 20) * TAU) as f32;
    let tilt = base_tilt + (spin * 0.25).sin() * 0.12;
    let jet_ang = tilt + spin.sin() * 0.22;
    let beam_sweep = (0.5 + 0.5 * spin.cos()).powf(3.0);
    PulsarSpec {
        cx,
        cy,
        rad,
        tilt,
        spin,
        jet_ang,
        flare: 0.84 + 0.44 * beam_sweep,
        jet_col,
        disk_col,
        f_jet: rgb_f32(jet_col),
        f_disk: rgb_f32(disk_col),
    }
}

fn draw_pulsar_complete(
    fb: &mut PixelFb,
    ps: &PulsarSpec,
    s: u64,
    t: f32,
    hero: bool,
    cp: &CosmicPal,
) {
    draw_3d_dipole_cage(fb, ps, t, false, hero, cp);
    draw_pulsar_volumetric(fb, ps, t, hero, cp);
    if hero {
        draw_wind_ripples(fb, ps, t, cp);
    }
    draw_pulsar_jet_overlay(fb, ps, t, hero, cp);
    draw_3d_dipole_cage(fb, ps, t, true, hero, cp);
    draw_neutron_core(fb, ps, hero, cp);
    if hero {
        draw_companion_orbit(fb, ps, s, t, cp);
    }
}

/// Coarse-2px bilinear HDR shader for Crab-Nebula synchrotron halo, continuous swirling
/// Doppler-beamed accretion plasma torus, and blazing Gaussian relativistic jet plumes.
fn draw_pulsar_volumetric(fb: &mut PixelFb, ps: &PulsarSpec, t: f32, hero: bool, cp: &CosmicPal) {
    let reach = ps.rad * if hero { 1.65 } else { 1.45 };
    let x0 = (ps.cx - reach).floor().max(0.0) as usize;
    let x1 = ((ps.cx + reach).ceil().max(0.0) as usize).min(fb.w);
    let y0 = (ps.cy - reach).floor().max(0.0) as usize;
    let y1 = ((ps.cy + reach).ceil().max(0.0) as usize).min(fb.h);
    let lut = sin_table();
    let (st, ct) = ps.tilt.sin_cos();
    let (sa, ca) = ps.jet_ang.sin_cos();
    let jet_len = ps.rad * if hero { 1.62 } else { 1.38 };
    let scales = (
        ps.rad.recip(),
        jet_len.recip(),
        if hero { 1.0 } else { 0.72 },
    );
    add_volumetric_bilinear(fb, (x0, x1, y0, y1), 2, |px, py| {
        pulsar_pixel_hdr(
            (px - ps.cx, py - ps.cy),
            (st, ct),
            (sa, ca),
            ps,
            scales,
            t,
            lut,
            cp,
        )
    });
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn pulsar_pixel_hdr(
    d: (f32, f32),
    disk_rot: (f32, f32),
    jet_rot: (f32, f32),
    ps: &PulsarSpec,
    scales: (f32, f32, f32),
    t: f32,
    lut: &[f32; LUT_N],
    cp: &CosmicPal,
) -> [f32; 3] {
    let (inv_rad, inv_jlen, boost) = scales;
    let r_raw = (d.0 * d.0 + d.1 * d.1).sqrt() * inv_rad;
    let mut acc = [0.0f32; 3];
    // 1. Ethereal Crab-Nebula synchrotron halo filaments (feathered smoothly to exact 0.0).
    if r_raw < 1.55 {
        let ang = fast_atan2(d.1, d.0);
        let edge_fade = ((1.55 - r_raw) * 2.5).clamp(0.0, 1.0);
        let wisp = 0.62
            + 0.38
                * sin_lut(lut, ang * 3.0 + r_raw * 4.5 - t * 0.45)
                * cos_lut(lut, ang * 5.0 - r_raw * 3.5);
        let env = fast_neg_exp(r_raw * r_raw * 2.6) * edge_fade * edge_fade * boost;
        add_tint(&mut acc, ps.f_jet, env * wisp * 0.24);
        add_tint(&mut acc, cp.f_secondary, env * (1.0 - wisp * 0.4) * 0.14);
        // Subtle gravitational Einstein photon-ring halo hugging the neutron star cavity.
        let photon = fast_neg_exp(((r_raw - 0.13) / 0.045).powi(2)) * 0.30 * boost;
        add_tint(&mut acc, cp.f_white, photon);
    }
    // 2. Continuous swirling relativistic Doppler-beamed accretion plasma torus.
    let lx = d.0 * disk_rot.1 + d.1 * disk_rot.0;
    let ly = -d.0 * disk_rot.0 + d.1 * disk_rot.1;
    let ey = ly * (1.0 / 0.27);
    let r_ell = (lx * lx + ey * ey).sqrt() * inv_rad;
    if r_ell > 0.14 && r_ell < 0.96 {
        add_accretion_energy(&mut acc, lx, ey, r_ell, ps, boost, t, lut, cp);
    }
    // 3. Blazing volumetric collimated relativistic jet plume + inner spine.
    let along = (d.0 * jet_rot.0 - d.1 * jet_rot.1).abs();
    let fm = along * inv_jlen;
    if fm < 1.0 && fm > 0.02 {
        let across = (d.0 * jet_rot.1 + d.1 * jet_rot.0).abs();
        add_jet_energy(&mut acc, fm, across, ps, boost, t, lut, cp);
    }
    acc
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn add_accretion_energy(
    acc: &mut [f32; 3],
    lx: f32,
    ey: f32,
    r_ell: f32,
    ps: &PulsarSpec,
    boost: f32,
    t: f32,
    lut: &[f32; LUT_N],
    cp: &CosmicPal,
) {
    let inner = ((r_ell - 0.15) * 11.0).clamp(0.0, 1.0);
    let radial = inner * inner * fast_neg_exp(((r_ell - 0.24).max(0.0) * 3.1).powi(2) * 1.15);
    let th = fast_atan2(ey, lx);
    let s1 = 0.5 + 0.5 * sin_lut(lut, th * 3.0 - r_ell * 17.0 - t * 3.1);
    let s2 = 0.5 + 0.5 * sin_lut(lut, th * 6.0 - r_ell * 27.0 - t * 4.8 + 1.2);
    let swirl = 0.34 + 0.42 * s1 + 0.32 * s2 * s2;
    let doppler = (0.5 + 0.5 * (lx / (r_ell * ps.rad + 1e-4))).clamp(0.0, 1.0);
    let beam = 0.26 + 1.05 * doppler * doppler;
    let e = radial * swirl * beam * boost;
    let base = if doppler > 0.58 {
        mix_f32(
            ps.f_disk,
            cp.f_white,
            (doppler - 0.58) / 0.42 * (1.0 - r_ell * 0.65),
        )
    } else {
        mix_f32(cp.f_alert, ps.f_disk, doppler / 0.58)
    };
    let tinted = mix_f32(
        base,
        cp.f_secondary,
        ((r_ell - 0.48) * 1.6).clamp(0.0, 0.55),
    );
    add_tint(acc, tinted, e * 0.92);
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn add_jet_energy(
    acc: &mut [f32; 3],
    fm: f32,
    across: f32,
    ps: &PulsarSpec,
    boost: f32,
    t: f32,
    lut: &[f32; LUT_N],
    cp: &CosmicPal,
) {
    let w_cone = ps.rad * (0.022 + fm * fm.sqrt().sqrt() * 0.13);
    let nx = across / w_cone;
    if nx > 2.6 {
        return;
    }
    let fade = (1.0 - fm).max(0.0);
    let wave = 0.80 + 0.20 * sin_lut(lut, fm * 20.0 - t * 6.4);
    let sheath = fast_neg_exp(nx * nx * 1.75) * fade * fade.sqrt().sqrt() * 0.46 * ps.flare * boost;
    let spine_nx = nx * 4.2;
    let spine = fast_neg_exp(spine_nx * spine_nx * 1.6) * fade * 0.96 * ps.flare * boost;
    add_tint(acc, ps.f_jet, sheath * wave);
    let core_c = mix_f32(cp.f_white, ps.f_jet, (fm * 1.15).min(1.0));
    add_tint(acc, core_c, spine * wave);
}

fn draw_wind_ripples(fb: &mut PixelFb, ps: &PulsarSpec, t: f32, cp: &CosmicPal) {
    let (st, ct) = ps.tilt.sin_cos();
    for k in 0..3usize {
        let phase = ((t * 0.15 + k as f32 / 3.0) % 1.0).max(0.01);
        let rx = ps.rad * (0.34 + phase * 0.96);
        let ry = rx * 0.38;
        let a = (1.0 - phase).powi(2) * 0.28;
        let col = if k == 0 { ps.jet_col } else { cp.secondary };
        draw_tilted_ellipse(fb, (ps.cx, ps.cy), (rx, ry), (st, ct), col, 0.45, a, 48);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tilted_ellipse(
    fb: &mut PixelFb,
    c: (f32, f32),
    r: (f32, f32),
    rot: (f32, f32),
    col: [u8; 3],
    hw: f32,
    alpha: f32,
    segs: usize,
) {
    let (st, ct) = rot;
    let mut prev = (c.0 + r.0 * ct, c.1 + r.0 * st);
    for k in 1..=segs {
        let (s, cs) = (TAU_F32 * k as f32 / segs as f32).sin_cos();
        let pt = rot2(c.0, c.1, r.0 * cs, r.1 * s, st, ct);
        fb.line_aa(prev, pt, col, hw, 0.0, alpha, true);
        prev = pt;
    }
}

#[inline(always)]
fn rot2(cx: f32, cy: f32, lx: f32, ly: f32, st: f32, ct: f32) -> (f32, f32) {
    (cx + lx * ct - ly * st, cy + lx * st + ly * ct)
}

fn draw_3d_dipole_cage(
    fb: &mut PixelFb,
    ps: &PulsarSpec,
    t: f32,
    front: bool,
    hero: bool,
    cp: &CosmicPal,
) {
    let (st, ct) = ps.jet_ang.sin_cos();
    let lobes = if hero { 6usize } else { 4usize };
    for lobe in 0..lobes {
        let az = ps.spin + TAU_F32 * lobe as f32 / lobes as f32;
        let depth = az.sin();
        if (depth >= 0.0) != front {
            continue;
        }
        let scale = if lobe.is_multiple_of(2) { 0.72 } else { 0.48 };
        let col = if lobe.is_multiple_of(2) {
            ps.jet_col
        } else {
            cp.secondary
        };
        let depth_fade = if front {
            0.46 + 0.34 * depth
        } else {
            0.18 + 0.14 * (1.0 + depth)
        };
        draw_dipole_lobe(fb, ps, scale, az.cos(), (st, ct), col, depth_fade);
        if hero && front {
            draw_dipole_bead(fb, ps, scale, az.cos(), (st, ct), t, lobe, col, cp.white);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_dipole_lobe(
    fb: &mut PixelFb,
    ps: &PulsarSpec,
    scale: f32,
    cos_az: f32,
    rot: (f32, f32),
    col: [u8; 3],
    depth_fade: f32,
) {
    let mut prev = (ps.cx, ps.cy);
    const STEPS: usize = 24;
    for k in 1..=STEPS {
        let th = PI_F32 * k as f32 / STEPS as f32;
        let s = th.sin();
        let r = ps.rad * scale * s * s;
        let pt = rot2(ps.cx, ps.cy, r * s * cos_az, -r * th.cos(), rot.0, rot.1);
        fb.line_aa(prev, pt, col, 0.46, 0.0, 0.48 * s * depth_fade, true);
        prev = pt;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_dipole_bead(
    fb: &mut PixelFb,
    ps: &PulsarSpec,
    scale: f32,
    cos_az: f32,
    rot: (f32, f32),
    t: f32,
    lobe: usize,
    col: [u8; 3],
    white: [u8; 3],
) {
    let f = (t * 0.48 + lobe as f32 * 0.31) % 1.0;
    let th = PI_F32 * (0.08 + f * 0.84);
    let s = th.sin();
    let r = ps.rad * scale * s * s;
    let pt = rot2(ps.cx, ps.cy, r * s * cos_az, -r * th.cos(), rot.0, rot.1);
    fb.dot_glow(pt.0, pt.1, col, 1.1, 3.8, 0.88 * s, true);
    fb.pixel_blip(pt.0, pt.1, col, white, 1);
}

fn draw_pulsar_jet_overlay(fb: &mut PixelFb, ps: &PulsarSpec, t: f32, hero: bool, cp: &CosmicPal) {
    let (sa, ca) = ps.jet_ang.sin_cos();
    let axis = (sa, -ca);
    let perp = (ca, sa);
    let len = ps.rad * if hero { 1.56 } else { 1.32 };
    for dir in [-1.0_f32, 1.0] {
        draw_helical_jet_filaments(fb, ps, axis, perp, len, dir, t, hero, cp);
        draw_jet_mach_knots(fb, ps, axis, len, dir, t, hero, cp);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_helical_jet_filaments(
    fb: &mut PixelFb,
    ps: &PulsarSpec,
    axis: (f32, f32),
    perp: (f32, f32),
    len: f32,
    dir: f32,
    t: f32,
    hero: bool,
    cp: &CosmicPal,
) {
    let segs = if hero { 32usize } else { 16usize };
    for strand in 0..2usize {
        let phase_off = strand as f32 * PI_F32;
        let col = if strand == 0 {
            cp.secondary
        } else {
            ps.jet_col
        };
        let mut prev: Option<(f32, f32)> = None;
        for k in 0..=segs {
            let f = 0.05 + 0.90 * (k as f32 / segs as f32);
            let w_rad = ps.rad * (0.016 + f.powf(1.15) * 0.095);
            let ang = f * 15.5 - t * 6.4 + phase_off;
            let off = ang.sin() * w_rad;
            let pt = (
                ps.cx + axis.0 * len * f * dir + perp.0 * off,
                ps.cy + axis.1 * len * f * dir + perp.1 * off,
            );
            if let Some(a) = prev {
                let front_boost = 0.48 + 0.52 * ang.cos().max(0.0);
                let alpha = (1.0 - f).powf(1.25) * 0.66 * front_boost * ps.flare;
                fb.line_aa(a, pt, col, 0.55, 1.8, alpha.min(0.86), true);
            }
            prev = Some(pt);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_jet_mach_knots(
    fb: &mut PixelFb,
    ps: &PulsarSpec,
    axis: (f32, f32),
    len: f32,
    dir: f32,
    t: f32,
    hero: bool,
    cp: &CosmicPal,
) {
    let knots = if hero { 4usize } else { 2usize };
    for k in 0..knots {
        let shift = if dir < 0.0 { 0.19 } else { 0.0 };
        let p = ((t * 0.48 + k as f32 / knots as f32 + shift) % 1.0).max(0.08);
        let kx = ps.cx + axis.0 * len * p * dir;
        let ky = ps.cy + axis.1 * len * p * dir;
        let ka = (1.0 - p).powf(1.2) * 0.96;
        let kr = if hero { 2.1 } else { 1.25 } * (1.0 - p * 0.35);
        fb.dot_glow(kx, ky, ps.jet_col, kr, kr * 4.4, ka, true);
        fb.dot_glow(kx, ky, cp.white, kr * 0.65, kr * 1.8, ka, true);
    }
}

fn draw_neutron_core(fb: &mut PixelFb, ps: &PulsarSpec, hero: bool, cp: &CosmicPal) {
    let f = ps.flare;
    let r = if hero { 3.4 } else { 2.0 } * f;
    fb.dot_glow(ps.cx, ps.cy, ps.jet_col, 0.0, ps.rad * 0.38 * f, 0.42, true);
    fb.dot_glow(ps.cx, ps.cy, ps.disk_col, r * 1.2, r * 5.2, 0.86, true);
    fb.dot_glow(ps.cx, ps.cy, cp.white, r * 0.80, r * 2.4, 1.0, true);
    let spike_len = (ps.rad * (if hero { 0.34 } else { 0.24 }) * f).clamp(12.0, 56.0);
    draw_tapered_spikes(fb, ps.cx, ps.cy, spike_len, cp.white, 0.88);
    if hero {
        // Subtle horizontal anamorphic lens flare glint across the magnetar core.
        draw_tapered_ray(
            fb,
            (ps.cx, ps.cy),
            (1.0, 0.0),
            spike_len * 1.45,
            ps.jet_col,
            0.45,
        );
        draw_tapered_ray(
            fb,
            (ps.cx, ps.cy),
            (-1.0, 0.0),
            spike_len * 1.45,
            ps.jet_col,
            0.45,
        );
    }
}

fn draw_companion_orbit(fb: &mut PixelFb, ps: &PulsarSpec, s: u64, t: f32, cp: &CosmicPal) {
    let (st, ct) = ps.tilt.sin_cos();
    let orb_r = ps.rad * 0.80;
    let ang = t * 0.62 + (unit(s >> 4) * TAU) as f32;
    let pt = rot2(
        ps.cx,
        ps.cy,
        orb_r * ang.cos(),
        orb_r * 0.30 * ang.sin(),
        st,
        ct,
    );
    let ctrl = (
        (ps.cx + pt.0) * 0.5 + (pt.1 - ps.cy) * 0.22,
        (ps.cy + pt.1) * 0.5 - (pt.0 - ps.cx) * 0.22,
    );
    // Smooth 6-segment curved Roche-lobe tidal plasma stream feeding the magnetar disk.
    let mut prev = pt;
    for k in 1..=6usize {
        let u = k as f32 / 6.0;
        let inv = 1.0 - u;
        let cur = (
            inv * inv * pt.0 + 2.0 * inv * u * ctrl.0 + u * u * ps.cx,
            inv * inv * pt.1 + 2.0 * inv * u * ctrl.1 + u * u * ps.cy,
        );
        let col = stage25d::lerp_rgb(cp.alert, ps.disk_col, u);
        fb.line_aa(
            prev,
            cur,
            col,
            0.65 * (1.0 - u * 0.4),
            2.2,
            0.38 * (1.0 - u * 0.35),
            true,
        );
        prev = cur;
    }
    fb.dot_glow(pt.0, pt.1, cp.alert, 1.7, 6.2, 0.92, true);
    fb.dot_glow(pt.0, pt.1, cp.white, 0.95, 2.3, 0.98, true);
}

// ============================================================================
// 3. WARP TUNNEL — Infinite-Res Curving Relativistic Hyperspace Vortex
// ============================================================================

#[derive(Clone, Copy)]
struct WarpField {
    w: f32,
    h: f32,
    vx: f32,
    vy: f32,
    inv_rx: f32,
    inv_ry: f32,
    t: f32,
}

impl WarpField {
    fn new(w: f32, h: f32, t: f32, seed: u64) -> Self {
        let p0 = (unit(seed) * TAU) as f32;
        let vx = w * (0.50 + (t * 0.68 + p0).sin() * 0.085);
        let vy = h * (0.50 + (t * 0.50 + p0 * 1.65).cos() * 0.075);
        Self {
            w,
            h,
            vx,
            vy,
            inv_rx: (w * 0.50).max(1.0).recip(),
            inv_ry: (h * 0.54).max(1.0).recip(),
            t,
        }
    }

    /// Maps normalized depth radius `r` and azimuth `ang` onto the curved 3D tunnel wall.
    #[inline(always)]
    fn project(&self, r: f32, ang: f32) -> (f32, f32) {
        let bend = (1.0 + r * 2.15).recip();
        let cx = self.w * 0.5 + (self.vx - self.w * 0.5) * bend;
        let cy = self.h * 0.5 + (self.vy - self.h * 0.5) * bend;
        let (sa, ca) = ang.sin_cos();
        (cx + ca * r * self.w * 0.50, cy + sa * r * self.h * 0.54)
    }
}

pub(super) fn gpu_warp_tunnel(fb: &mut PixelFb, pal: Palette, seed: u64, tick: u64) {
    let cp = CosmicPal::from_palette(pal);
    let (w, h) = (fb.w as f32, fb.h as f32);
    let t = tick as f32 * 0.024;
    let wf = WarpField::new(w, h, t, seed);
    draw_warp_volumetric(fb, &wf, &cp);
    draw_warp_arc_slivers(fb, &wf, &cp);
    draw_warp_streaks(fb, &wf, seed, tick, &cp);
    let flare = w.min(h) * 0.14;
    draw_tapered_spikes(fb, wf.vx, wf.vy, flare, cp.white, 0.72);
    draw_tapered_ray(
        fb,
        (wf.vx, wf.vy),
        (1.0, 0.0),
        flare * 1.8,
        cp.primary,
        0.42,
    );
    draw_tapered_ray(
        fb,
        (wf.vx, wf.vy),
        (-1.0, 0.0),
        flare * 1.8,
        cp.primary,
        0.42,
    );
}

/// Multi-threaded 3px-bilinear infinite-resolution curving hyperspace plasma vortex shader.
fn draw_warp_volumetric(fb: &mut PixelFb, wf: &WarpField, cp: &CosmicPal) {
    let (w, h) = (fb.w, fb.h);
    if w < 8 || h < 8 {
        return;
    }
    let lut = sin_table();
    let half_w = wf.w * 0.5;
    let half_h = wf.h * 0.5;
    let bend_x = wf.vx - half_w;
    let bend_y = wf.vy - half_h;
    add_volumetric_bilinear(fb, (0, w, 0, h), 4, |xf, yf| {
        let dx0 = (xf - half_w) * wf.inv_rx;
        let dy0 = (yf - half_h) * wf.inv_ry;
        let r0 = (dx0 * dx0 + dy0 * dy0).sqrt();
        let bend = (1.0 + r0 * 2.15).recip();
        let dx = (xf - (half_w + bend_x * bend)) * wf.inv_rx;
        let dy = (yf - (half_h + bend_y * bend)) * wf.inv_ry;
        warp_pixel_hdr(dx, dy, wf.t, lut, cp)
    });
}

#[inline(always)]
fn warp_pixel_hdr(dx: f32, dy: f32, t: f32, lut: &[f32; LUT_N], cp: &CosmicPal) -> [f32; 3] {
    let r2 = dx * dx + dy * dy;
    let r = r2.sqrt();
    let ang = fast_atan2(dy, dx);
    // Logarithmic infinite-depth tunnel coordinate spaces receding waves evenly from throat to corners.
    let log_z = -(r + 0.045).ln();
    let a_twist = ang + log_z * 1.05 - t * 0.56;
    let flow = log_z * 3.4 - t * 5.4;

    // Multi-scale helical hyperspace plasma vortex currents with deep dark inter-ribbon contrast.
    let w1 = 0.5 + 0.5 * sin_lut(lut, a_twist * 4.0 + sin_lut(lut, flow * 0.65) * 1.15);
    let w2 = 0.5 + 0.5 * sin_lut(lut, a_twist * 9.0 - flow * 0.95);
    let w3 = 0.5 + 0.5 * cos_lut(lut, a_twist * 2.0 - flow * 0.45 + 1.3);
    let fine = 0.5 + 0.5 * sin_lut(lut, (ang + log_z * 0.55) * 18.0 - flow * 1.4);
    let rib_base = w1 * (0.45 + 0.55 * w3);
    let ribbons = rib_base * rib_base * 0.46 + w2 * w2 * w2 * 0.34 + fine * fine * fine * 0.24;

    // Geometrically spaced silky-smooth relativistic compression waves zooming from throat to edges.
    let rs = 0.5
        + 0.5
            * sin_lut(
                lut,
                log_z * 7.8 - t * 6.2 + sin_lut(lut, a_twist * 3.0) * 0.35,
            );
    let rs2 = rs * rs;
    let ring = rs2 * rs2 * rs2 * (0.48 + 0.52 * w1);

    let wall_mask = ((r - 0.035) * 9.5).clamp(0.0, 1.0);
    let depth_env = (0.34 + 0.66 * r.min(1.25)) * wall_mask;
    let mut acc = [0.0f32; 3];
    let plasma_c = warp_radial_tint(r, w2, cp);
    add_tint(&mut acc, plasma_c, ribbons * depth_env * 0.68);
    let ring_c = mix_f32(cp.f_primary, cp.f_white, (1.0 - r * 0.78).clamp(0.15, 0.75));
    add_tint(
        &mut acc,
        ring_c,
        ring * wall_mask * (0.42 + 0.18 * (1.0 - r.min(1.0))),
    );

    // Crisp luminous singularity pinhole + smooth graded plasma corona (no flat clipped oval).
    let outer_halo = fast_neg_exp(r2 * 24.0) * 0.48;
    let inner_corona = fast_neg_exp(r2 * 85.0) * 0.55;
    let pinhole = fast_neg_exp(r2 * 320.0) * 1.25;
    add_tint(&mut acc, cp.f_secondary, outer_halo * 0.70);
    add_tint(
        &mut acc,
        cp.f_primary,
        outer_halo * 0.55 + inner_corona * 0.65,
    );
    add_tint(&mut acc, cp.f_white, pinhole + inner_corona * 0.35);
    acc
}

#[inline(always)]
fn warp_radial_tint(r: f32, fine: f32, cp: &CosmicPal) -> [f32; 3] {
    if r < 0.36 {
        mix_f32(cp.f_white, cp.f_secondary, (r / 0.36).clamp(0.0, 1.0))
    } else if r < 0.78 {
        mix_f32(cp.f_secondary, cp.f_primary, (r - 0.36) / 0.42)
    } else {
        let outer = mix_f32(cp.f_alert, cp.f_warn, fine);
        mix_f32(cp.f_primary, outer, ((r - 0.78) / 0.48).clamp(0.0, 0.85))
    }
}

/// Delicate high-resolution curved holographic arc slivers riding along the compression rings.
fn draw_warp_arc_slivers(fb: &mut PixelFb, wf: &WarpField, cp: &CosmicPal) {
    let phase = (wf.t * 0.46) % 1.0;
    for k in 0..8usize {
        let u = (k as f32 * 0.125 + phase) % 1.0;
        let r = 0.11 + u * u * 1.18;
        let fade = ((u - 0.06) / 0.20).clamp(0.0, 1.0) * ((1.0 - u) / 0.18).clamp(0.0, 1.0);
        if fade <= 0.04 {
            continue;
        }
        let col = if u < 0.45 {
            cp.secondary
        } else if k.is_multiple_of(2) {
            cp.primary
        } else {
            cp.warn
        };
        let a0 = wf.t * (0.45 + (k % 3) as f32 * 0.15) + k as f32 * 1.9;
        let span = 0.72 + (k % 2) as f32 * 0.36;
        draw_smooth_warp_arc(fb, wf, r, a0, span, col, 0.42 * fade);
    }
}

fn draw_smooth_warp_arc(
    fb: &mut PixelFb,
    wf: &WarpField,
    r: f32,
    a0: f32,
    span: f32,
    col: [u8; 3],
    alpha: f32,
) {
    const SUBS: usize = 16;
    let mut prev = wf.project(r, a0);
    for s in 1..=SUBS {
        let f = s as f32 / SUBS as f32;
        let pt = wf.project(r, a0 + span * f);
        let tip = (f * (1.0 - f) * 4.0).sqrt();
        fb.line_aa(prev, pt, col, 0.48, 0.0, alpha * tip, true);
        prev = pt;
    }
}

/// 190 razor-sharp 4-segment tapered radial lightspeed needles emerging cleanly outside the throat.
fn draw_warp_streaks(fb: &mut PixelFb, wf: &WarpField, seed: u64, tick: u64, cp: &CosmicPal) {
    let count = ((fb.w * fb.h) / 6000).clamp(130, 210);
    for i in 0..count {
        let s = mix(seed ^ (i as u64 + 101).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let s2 = mix(s ^ 0x517c_c1b7);
        let base_ang = (unit(s) * TAU) as f32;
        let lane_r = (0.28 + unit(s2).powf(0.85) * 0.96) as f32;
        let rate = 0.011 + unit(s2 >> 16) * 0.013;
        let frac = (unit(s >> 14) + tick as f64 * rate).fract() as f32;
        // Strict throat clearance: streaks emerge smoothly outside the blinding singularity core.
        let entry = ((frac - 0.09) / 0.25).clamp(0.0, 1.0);
        let entry_a = entry * entry;
        if entry_a <= 0.02 {
            continue;
        }
        draw_single_warp_needle(fb, wf, base_ang, lane_r, frac, entry_a, s, cp);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_single_warp_needle(
    fb: &mut PixelFb,
    wf: &WarpField,
    base_ang: f32,
    lane_r: f32,
    frac: f32,
    entry_a: f32,
    s: u64,
    cp: &CosmicPal,
) {
    // Sleek sweeping lightspeed hyper-needles aligned cleanly with the curving vortex flow.
    let r_head = 0.09 + frac.powf(2.15) * 1.55 * lane_r;
    let streak_len = (0.075 + frac.powf(1.65) * 0.52) * lane_r;
    let r_tail = (r_head - streak_len).max(0.065);
    let ang_h = base_ang + wf.t * 0.18 + frac * 0.14;
    let ang_t = ang_h - 0.065 * frac;
    let tail_col = match s & 7 {
        0 => cp.alert,
        1..=2 => cp.warn,
        3..=5 => cp.primary,
        _ => cp.secondary,
    };
    const SEGS: usize = 4;
    let mut p0 = wf.project(r_tail, ang_t);
    for seg in 1..=SEGS {
        let u = seg as f32 / SEGS as f32;
        let r = r_tail + (r_head - r_tail) * u;
        let a = ang_t + (ang_h - ang_t) * u;
        let p1 = wf.project(r, a);
        let col = stage25d::lerp_rgb(tail_col, cp.white, (u * u * 1.05).min(1.0));
        let hw = (0.20 + u * (0.42 + frac * 0.44)).min(1.05);
        let glow = if seg <= 2 { 0.0 } else { 0.9 + u * 1.1 };
        let alpha = (0.12 + u * u * 0.86) * entry_a;
        fb.line_aa(p0, p1, col, hw, glow, alpha.min(0.96), true);
        p0 = p1;
    }
    if frac > 0.48 && !out_of_bounds(p0, wf.w, wf.h) {
        fb.dot_glow(
            p0.0,
            p0.1,
            cp.white,
            0.85 + frac * 0.65,
            3.2,
            0.92 * entry_a,
            true,
        );
    }
}

#[inline(always)]
fn out_of_bounds(p: (f32, f32), w: f32, h: f32) -> bool {
    p.0 < -20.0 || p.0 > w + 20.0 || p.1 < -20.0 || p.1 > h + 20.0
}
