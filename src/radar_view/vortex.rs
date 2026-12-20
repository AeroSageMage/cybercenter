//! Shared NEXRAD dBZ reflectivity palette, Coriolis logarithmic spiral vortex
//! physics, RainViewer grid samplers, and cached Natural Earth land bitmask.
use super::storm::{heading_and_speed, saffir_rank, storm_key, wrap_lon};
use crate::{
    global_threats::borders,
    holo::fb::PixelFb,
    model::{Cyclone, RadarReport},
};
use std::{f32::consts::TAU, sync::OnceLock};

const LAND_W: usize = 1080;
const LAND_H: usize = 540;

/// Same opaque fixed-point blend as PixelFb, for disjoint worker stripes.
#[inline(always)]
pub(super) fn blend_pixel(px: &mut [u8; 4], rgb: [u8; 3], a: u32) {
    crate::holo::fb::blend_px_over(px, rgb, a);
}

/// The last precipitation block may be clipped on either framebuffer edge.
#[inline]
pub(super) fn blend_precip_block(rows: &mut [u8], stride: usize, x: usize, rgb: [u8; 3], a: u32) {
    crate::holo::fb::blend_block_rows(rows, stride, x, 3, rgb, a);
}

/// Precomputed 256-entry NEXRAD dBZ reflectivity color + alpha LUT (`0..=75 dBZ`).
pub(crate) fn dbz_lut() -> &'static [([u8; 3], u16); 256] {
    static LUT: OnceLock<[([u8; 3], u16); 256]> = OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|i| {
            let dbz = (i as f32 / 255.0) * 75.0;
            let (rgb, a) = eval_nexrad_ramp(dbz);
            (rgb, (a.clamp(0.0, 1.0) * 256.0) as u16)
        })
    })
}

fn eval_nexrad_ramp(dbz: f32) -> ([u8; 3], f32) {
    const STOPS: &[(f32, [u8; 3], f32)] = &[
        (0.0, [10, 68, 92], 0.00),
        (11.0, [14, 108, 138], 0.00),
        (18.0, [22, 168, 198], 0.40),
        (28.0, [34, 212, 126], 0.66),
        (38.0, [142, 236, 68], 0.78),
        (46.0, [252, 196, 48], 0.87),
        (53.0, [252, 92, 46], 0.93),
        (60.0, [232, 32, 72], 0.96),
        (66.5, [218, 46, 206], 0.98),
        (72.0, [246, 152, 248], 0.99),
        (76.0, [255, 236, 255], 1.00),
    ];
    for w in STOPS.windows(2) {
        if dbz <= w[1].0 {
            let t = ((dbz - w[0].0) / (w[1].0 - w[0].0).max(1e-4)).clamp(0.0, 1.0);
            return (lerp_rgb(w[0].1, w[1].1, t), w[0].2 + (w[1].2 - w[0].2) * t);
        }
    }
    ([255, 236, 255], 1.0)
}

#[inline(always)]
pub(crate) fn lookup_dbz(dbz: f32) -> ([u8; 3], u16) {
    let idx = ((dbz * (255.0 / 75.0)) as usize).min(255);
    dbz_lut()[idx]
}

#[inline(always)]
pub(crate) fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * k) as u8,
        (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * k) as u8,
        (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * k) as u8,
    ]
}

#[inline(always)]
pub(crate) fn scale_rgb(rgb: [u8; 3], k: f32) -> [u8; 3] {
    [
        (f32::from(rgb[0]) * k).min(255.0) as u8,
        (f32::from(rgb[1]) * k).min(255.0) as u8,
        (f32::from(rgb[2]) * k).min(255.0) as u8,
    ]
}

#[inline(always)]
fn hash2(ix: i32, iy: i32, seed: u32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(0x27d4_eb2d)
        ^ (iy as u32).wrapping_mul(0x1656_67b1)
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    (h & 0xffff) as f32 * (1.0 / 65535.0)
}

#[inline(always)]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn pow185_table() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (i as f32 / 255.0).powf(1.85)))
}

fn pow245_table() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (i as f32 / 255.0).powf(2.45)))
}

fn pow045_table() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (i as f32 / 255.0).powf(0.45)))
}

fn pow150_table() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (i as f32 / 255.0).powf(1.5)))
}

fn pow075_table() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (i as f32 / 255.0).powf(0.75)))
}

#[inline(always)]
fn interp_pow01(lut: &[f32; 256], x: f32) -> f32 {
    let pos = x.clamp(0.0, 1.0) * 255.0;
    let i = (pos as usize).min(254);
    let frac = pos - i as f32;
    lut[i] + (lut[i + 1] - lut[i]) * frac
}

#[inline(always)]
pub(super) fn pow185_lut(x: f32) -> f32 {
    interp_pow01(pow185_table(), x)
}

#[inline(always)]
pub(super) fn pow245_lut(x: f32) -> f32 {
    interp_pow01(pow245_table(), x)
}

#[inline(always)]
pub(super) fn pow045_lut(x: f32) -> f32 {
    interp_pow01(pow045_table(), x)
}

#[inline(always)]
pub(super) fn pow150_lut(x: f32) -> f32 {
    interp_pow01(pow150_table(), x)
}

#[inline(always)]
pub(super) fn pow075_lut(x: f32) -> f32 {
    interp_pow01(pow075_table(), x)
}

fn exp_neg_frac_lut() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (-(i as f32 / 255.0)).exp()))
}

fn exp_neg_int_lut() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (-(i as f32)).exp()))
}

/// Fast `exp(-x)` for the bounded nonnegative vortex exponents used in the inner raster loops.
#[inline(always)]
pub(super) fn exp_neg_lut(x: f32) -> f32 {
    if x >= 88.0 {
        return 0.0;
    }
    let x = x.max(0.0);
    let whole = x as usize;
    let pos = (x - whole as f32) * 255.0;
    let i = (pos as usize).min(254);
    let frac = pos - i as f32;
    let lut = exp_neg_frac_lut();
    let frac_exp = lut[i] + (lut[i + 1] - lut[i]) * frac;
    frac_exp * exp_neg_int_lut()[whole]
}

#[inline(always)]
fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0);
    let uy = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0);
    let a = hash2(ix, iy, seed);
    let b = hash2(ix + 1, iy, seed);
    let c = hash2(ix, iy + 1, seed);
    let d = hash2(ix + 1, iy + 1, seed);
    let top = a + (b - a) * ux;
    let bot = c + (d - c) * ux;
    top + (bot - top) * uy
}

/// 3-octave rotated smooth FBM (zero axis-aligned grid bias).
#[inline(always)]
pub(crate) fn fbm3(x: f32, y: f32, seed: u32) -> f32 {
    let n1 = value_noise(x, y, seed);
    let x2 = (x * 0.8 - y * 0.6) * 2.05 + 13.7;
    let y2 = (x * 0.6 + y * 0.8) * 2.05 - 9.2;
    let n2 = value_noise(x2, y2, seed.wrapping_add(17));
    let x3 = (x2 * 0.8 - y2 * 0.6) * 2.12 - 5.4;
    let y3 = (x2 * 0.6 + y2 * 0.8) * 2.12 + 11.3;
    let n3 = value_noise(x3, y3, seed.wrapping_add(53));
    0.55 * n1 + 0.30 * n2 + 0.15 * n3
}

/// Precomputed per-cyclone physical vortex parameters (computed once per frame).
#[derive(Clone, Copy)]
pub(crate) struct VortexParams {
    pub storm_r_nm: f32,
    pub hemi: f32,
    pub eye_r: f32,
    eye_cut_r2: f32,
    inv_r: f32,
    inv_wall_w: f64,
    inv_outer_w: f64,
    core_scale: f32,
    shield_scale: f32,
    band_scale: f32,
    pub has_eye: bool,
    pub major_moat: bool,
    pub quad_ang: f32,
    pub seed_ang: f32,
    pub seed: u32,
    pub rot_sin: f32,
    pub rot_cos: f32,
    pub phase: f32,
    pub grid_side: usize,
}

impl VortexParams {
    pub(crate) fn from_cyclone(c: &Cyclone, tick: u64) -> Self {
        let rank = saffir_rank(c);
        let intensity = ((c.wind_kt as f32) / 145.0).clamp(0.22, 1.15);
        let storm_r_nm = (205.0 + intensity * 175.0).clamp(195.0, 385.0);
        let hemi = if c.lat >= 0.0 { 1.0_f32 } else { -1.0_f32 };
        let key = storm_key(c);
        let seed = (key ^ (key >> 32)) as u32;
        let phase = ((tick as f32) * 0.032) % TAU;
        let (rot_sin, rot_cos) = (-hemi * phase).sin_cos();
        let (hdg, _) = heading_and_speed(c);
        let mv_ang = (90.0 - hdg as f32).to_radians();
        let has_eye = rank >= 1 || c.wind_kt >= 64.0;
        let eye_r = (0.122 - 0.008 * f32::from(rank)).clamp(0.082, 0.122);
        let wall_w = 0.056 + 0.012 * f32::from(5u8.saturating_sub(rank));
        Self {
            storm_r_nm,
            hemi,
            eye_r,
            eye_cut_r2: (eye_r * 0.78) * (eye_r * 0.78),
            inv_r: 1.0 / storm_r_nm,
            // Round once to f32 after multiplication, as in the original f32 division.
            inv_wall_w: f64::from(wall_w).recip(),
            inv_outer_w: f64::from(wall_w * 1.35).recip(),
            core_scale: 32.0 + 30.0 * intensity,
            shield_scale: 20.0 + 16.0 * intensity,
            band_scale: 24.0 + 28.0 * intensity,
            has_eye,
            major_moat: rank >= 4,
            quad_ang: mv_ang - hemi * 0.72,
            seed_ang: ((seed & 1023) as f32 / 1024.0) * TAU,
            seed,
            rot_sin,
            rot_cos,
            phase,
            grid_side: infer_square_side(c.radar_grid.len()),
        }
    }
}

fn infer_square_side(len: usize) -> usize {
    if len == 1024 {
        return 32;
    }
    let s = (len as f64).sqrt().round() as usize;
    if s >= 4 && s * s == len { s } else { 0 }
}

/// Evaluates Coriolis-accurate spiral hurricane reflectivity (dBZ) at `(dx_nm, dy_nm)`
/// where `+dx_nm` is East and `+dy_nm` is North.
/// Northern Hemisphere (`lat >= 0`) spirals counter-clockwise; Southern (`lat < 0`) clockwise.
pub(crate) fn sample_vortex_dbz(p: &VortexParams, dx_nm: f32, dy_nm: f32) -> f32 {
    let nx = dx_nm * p.inv_r;
    let ny = dy_nm * p.inv_r;
    let r2 = nx * nx + ny * ny;
    if r2 > 1.85 || (p.has_eye && r2 <= p.eye_cut_r2) {
        return 0.0;
    }
    let r = r2.sqrt();
    let theta = ny.atan2(nx);
    let rx = nx * p.rot_cos - ny * p.rot_sin;
    let ry = nx * p.rot_sin + ny * p.rot_cos;
    let n_warp = fbm3(rx * 2.8 + 3.1, ry * 2.8 - 1.7, p.seed);
    let n_cell = fbm3(rx * 6.2 - 4.3, ry * 6.2 + 2.9, p.seed.wrapping_add(97));
    let arm_ang =
        theta + p.hemi * (3.65 * (r + 0.055).ln() - p.phase) + p.seed_ang + 0.72 * (n_warp - 0.5);
    let b2 = pow185_lut(0.5 + 0.5 * (2.0 * arm_ang).cos());
    let b3 = pow245_lut(0.5 + 0.5 * (3.0 * arm_ang + 1.25 + 1.45 * r).cos());
    let outer = smoothstep(1.24 + 0.24 * (n_warp - 0.5), 0.16, r);
    let bands = (0.66 * b2 + 0.42 * b3) * outer * (0.40 + 0.80 * n_cell);
    let shield = exp_neg_lut(r2 * 5.8) * (0.64 + 0.44 * n_cell);
    let (eye_cut, wall) = eval_eye_structure(p, r, theta, n_cell);
    let core_dbz = wall * p.core_scale;
    let rain_dbz = shield * p.shield_scale + bands * p.band_scale;
    ((core_dbz + rain_dbz) * eye_cut).clamp(0.0, 73.0)
}

#[inline(always)]
fn wall_weight(d: f32) -> f32 {
    let d2 = d * d;
    if d2 > 22.0 { 0.0 } else { exp_neg_lut(d2) }
}

#[inline(always)]
fn eval_eye_structure(p: &VortexParams, r: f32, theta: f32, n_cell: f32) -> (f32, f32) {
    let asym = 0.80 + 0.26 * (theta - p.quad_ang).cos() + 0.14 * (n_cell - 0.5);
    if !p.has_eye {
        let d = (r - 0.15) / 0.16;
        return (1.0, wall_weight(d) * 0.55 * asym);
    }
    let cut = smoothstep(p.eye_r * 0.78, p.eye_r * 1.18, r);
    let d = (f64::from(r - p.eye_r * 1.48) * p.inv_wall_w) as f32;
    let primary_wall = wall_weight(d) * asym;
    let outer_ring = if p.major_moat {
        let d2 = (f64::from(r - p.eye_r * 3.15) * p.inv_outer_w) as f32;
        wall_weight(d2) * 0.42 * asym
    } else {
        0.0
    };
    (cut, (primary_wall + outer_ring).min(1.22))
}

/// Bilinear sampler on a row-major `u8` reflectivity grid (`0..=255`).
pub(crate) fn sample_grid_bilinear(
    grid: &[u8],
    w: usize,
    h: usize,
    u: f32,
    v: f32,
    wrap_x: bool,
) -> f32 {
    if w < 2 || h < 2 || grid.len() < w * h {
        return 0.0;
    }
    let gx = if wrap_x {
        u.rem_euclid(1.0) * w as f32
    } else {
        (u * (w - 1) as f32).clamp(0.0, (w - 1) as f32)
    };
    let gy = (v * (h - 1) as f32).clamp(0.0, (h - 1) as f32);
    let x0 = gx.floor() as usize;
    let y0 = gy.floor() as usize;
    let x1 = if wrap_x {
        (x0 + 1) % w
    } else {
        (x0 + 1).min(w - 1)
    };
    let y1 = (y0 + 1).min(h - 1);
    let fx = gx - x0 as f32;
    let fy = gy - y0 as f32;
    let at = |x: usize, y: usize| f32::from(grid[y * w + (x % w)]) * (1.0 / 255.0);
    let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
    let bot = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
    top + (bot - top) * fy
}

/// Samples a cyclone's live `32x32` RainViewer Doppler grid in local NM coordinates.
pub(crate) fn sample_local_radar_dbz(c: &Cyclone, side: usize, dx_nm: f32, dy_nm: f32) -> f32 {
    if side < 4 {
        return 0.0;
    }
    let u = 0.5 + dx_nm * (1.0 / 560.0);
    let v = 0.5 - dy_nm * (1.0 / 560.0);
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return 0.0;
    }
    let val = sample_grid_bilinear(&c.radar_grid, side, side, u, v, false);
    if val > 0.02 { 11.0 + val * 58.0 } else { 0.0 }
}

/// Samples `report.global_grid` live global RainViewer precipitation at `(lat, lon)`.
pub(crate) fn sample_global_radar_dbz(report: Option<&RadarReport>, lat: f64, lon: f64) -> f32 {
    let Some(rep) = report else {
        return 0.0;
    };
    let (w, h) = (usize::from(rep.global_w), usize::from(rep.global_h));
    if w < 2 || h < 2 || rep.global_grid.len() < w * h {
        return 0.0;
    }
    let u = ((wrap_lon(lon) + 180.0) / 360.0) as f32;
    let v = ((90.0 - lat.clamp(-85.0, 85.0)) / 180.0) as f32;
    let val = sample_grid_bilinear(&rep.global_grid, w, h, u, v, true);
    if val > 0.02 { 11.0 + val * 56.0 } else { 0.0 }
}

/// Stable O(1) grid identity. Zero-stamp synthetic/test grids fall back to a
/// content hash because they may be mutated in place without a timestamp.
pub(super) fn report_grid_sig(report: Option<&RadarReport>) -> u64 {
    let Some(r) = report else { return 0 };
    let content = if r.radar_stamp == 0 {
        r.global_grid
            .iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |h, &byte| {
                (h ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
            })
    } else {
        r.radar_stamp ^ (r.global_grid.as_ptr() as usize as u64)
    };
    crate::holo::sig_hash(&[
        u64::from(r.global_w),
        u64::from(r.global_h),
        r.global_grid.len() as u64,
        content,
    ])
}

#[inline(always)]
pub(crate) fn fuse_dbz(vortex: f32, live: f32) -> f32 {
    if live <= 11.0 {
        return vortex;
    }
    let hi = vortex.max(live * 0.96);
    let boost = if vortex > 14.0 {
        0.18 * vortex.min(live)
    } else {
        0.0
    };
    (hi + boost).min(74.0)
}

pub(crate) fn draw_dashed_line(
    fb: &mut PixelFb,
    a: (f32, f32),
    b: (f32, f32),
    col: [u8; 3],
    dash: f32,
    gap: f32,
    alpha: f32,
) {
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    if len < 1.0 {
        return;
    }
    let step = (dash + gap).max(2.0);
    let mut d = 0.0_f32;
    while d < len {
        let t0 = d / len;
        let t1 = (d + dash).min(len) / len;
        fb.line_aa(
            (a.0 + (b.0 - a.0) * t0, a.1 + (b.1 - a.1) * t0),
            (a.0 + (b.0 - a.0) * t1, a.1 + (b.1 - a.1) * t1),
            col,
            0.55,
            0.0,
            alpha,
            false,
        );
        d += step;
    }
}

/// Fast O(1) landmass lookup backed by a cached `0.33 deg` raster of Natural Earth polygons.
#[inline(always)]
pub(crate) fn is_land(lat: f64, lon: f64) -> bool {
    let mask = land_bitmask();
    let ix = (((wrap_lon(lon) + 180.0) * (LAND_W as f64 / 360.0)).floor() as isize)
        .rem_euclid(LAND_W as isize) as usize;
    let iy = (((90.0 - lat.clamp(-89.9, 89.9)) * (LAND_H as f64 / 180.0)).floor() as isize)
        .clamp(0, LAND_H as isize - 1) as usize;
    let bit = iy * LAND_W + ix;
    ((mask[bit >> 6] >> (bit & 63)) & 1) != 0
}

fn land_bitmask() -> &'static [u64] {
    static MASK: OnceLock<Vec<u64>> = OnceLock::new();
    MASK.get_or_init(rasterize_land_bitmask)
}

fn rasterize_land_bitmask() -> Vec<u64> {
    let mut mask = vec![0u64; (LAND_W * LAND_H).div_ceil(64)];
    let mut xs = Vec::with_capacity(64);
    for ring in borders::all() {
        rasterize_ring(&mut mask, ring, &mut xs);
    }
    mask
}

fn rasterize_ring(mask: &mut [u64], ring: &borders::BorderRing, xs: &mut Vec<f64>) {
    let y0 = (((90.0 - ring.lat_max) * (LAND_H as f64 / 180.0)).floor() as isize)
        .clamp(0, LAND_H as isize - 1) as usize;
    let y1 = (((90.0 - ring.lat_min) * (LAND_H as f64 / 180.0)).ceil() as isize)
        .clamp(0, LAND_H as isize - 1) as usize;
    for iy in y0..=y1 {
        let lat = 90.0 - (iy as f64 + 0.5) * (180.0 / LAND_H as f64);
        collect_row_crossings(&ring.verts, lat, xs);
        fill_mask_spans(mask, iy, xs);
    }
}

fn collect_row_crossings(verts: &[(f64, f64)], lat: f64, xs: &mut Vec<f64>) {
    xs.clear();
    let Some(&(mut prev_lat, mut prev_lon)) = verts.last() else {
        return;
    };
    for &(cur_lat, cur_lon) in verts {
        let crosses = (prev_lat <= lat) != (cur_lat <= lat);
        if crosses && (cur_lon - prev_lon).abs() < 180.0 {
            let t = (lat - prev_lat) / (cur_lat - prev_lat);
            xs.push(prev_lon + (cur_lon - prev_lon) * t);
        }
        prev_lat = cur_lat;
        prev_lon = cur_lon;
    }
    xs.sort_by(f64::total_cmp);
}

fn fill_mask_spans(mask: &mut [u64], iy: usize, xs: &[f64]) {
    let row = iy * LAND_W;
    for pair in xs.as_chunks::<2>().0 {
        let x0 = (((pair[0] + 180.0) * (LAND_W as f64 / 360.0)).ceil() as isize)
            .clamp(0, LAND_W as isize) as usize;
        let x1 = (((pair[1] + 180.0) * (LAND_W as f64 / 360.0)).floor() as isize)
            .clamp(0, LAND_W as isize) as usize;
        for ix in x0..x1 {
            let bit = row + ix;
            mask[bit >> 6] |= 1u64 << (bit & 63);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eye_cut_matches_original_radius_check_at_rounding_boundaries() {
        for wind_kt in [50.0, 65.0, 85.0, 100.0, 120.0, 150.0] {
            let c = Cyclone {
                wind_kt,
                ..Default::default()
            };
            let params = VortexParams::from_cyclone(&c, 37);
            let uncut = VortexParams {
                eye_cut_r2: -1.0,
                ..params
            };
            let cutoff = params.eye_r * 0.78;
            let center = (cutoff / params.inv_r).to_bits();
            for bits in center - 4..=center + 4 {
                let dx = f32::from_bits(bits);
                let nx = dx * params.inv_r;
                let expected = if params.has_eye && (nx * nx).sqrt() <= cutoff {
                    0.0
                } else {
                    sample_vortex_dbz(&uncut, dx, 0.0)
                };
                assert_eq!(
                    sample_vortex_dbz(&params, dx, 0.0).to_bits(),
                    expected.to_bits()
                );
            }
        }
    }

    #[test]
    fn packed_blend_matches_scalar_channels() {
        for a in 0..=257_u32 {
            let src = [255, 0, 171];
            let mut actual = [17, 255, 244, 37];
            let mut expected = actual;
            blend_pixel(&mut actual, src, a);
            let a = a.min(256);
            if a > 0 {
                for (dst, s) in expected.iter_mut().zip(src) {
                    *dst = ((u32::from(*dst) * (256 - a) + u32::from(s) * a) >> 8) as u8;
                }
                expected[3] = 255;
            }
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn stripe_blends_match_pixel_fb_including_clipped_blocks() {
        let mut fb = PixelFb::default();
        fb.resize_no_clear(7, 5);
        for (i, byte) in fb.rgba.iter_mut().enumerate() {
            *byte = (i * 53) as u8;
        }
        let mut pixels = fb.rgba.clone();
        let stride = fb.w * 4;
        for a in [0, 1, 79, 167, 238, 255, 256] {
            let rgb = [237, 61, 145];
            for (i, rows) in pixels.chunks_mut(3 * stride).enumerate() {
                for x in (0..fb.w).step_by(3) {
                    fb.blend_block_u8(x, i * 3, 3, rgb, a);
                    blend_precip_block(rows, stride, x, rgb, a);
                }
            }
            assert_eq!(pixels, fb.rgba);
        }
    }
}
