//! Dual-tier Geo/Astro Engine (HoloGeo):
//! Tier 1 (GPU PixelFb): razor-sharp vector planetary globe, photorealistic cratered 3D Moon,
//! volumetric HDR Solar disc with arched magnetic coronal loops.
//! Tier 2 (Unicode): lossless `▀` half-block spheres (zero fuzzy 2x2 blocks).
use super::{
    Signature, SphereLutCache, SphereTexel, braille,
    cache::{self, BackdropKey},
    color_rgb,
    fb::{PixelFb, bayer4, blend_block_rows},
    kitty, palette_hash, pool, sig_hash,
};
use crate::{
    orbit::{direction, dot},
    scenes::{Kind, SceneState},
    theme,
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};
use std::{
    f64::consts::{PI, TAU},
    sync::OnceLock,
};

const MASK_W: usize = 360;
const MASK_H: usize = 180;
const MASK_WORDS: usize = (MASK_W * MASK_H).div_ceil(64);

/// 8.1 KiB L1-resident world continent bitmask (`360 x 180`, 1 degree per bit).
pub fn land_mask() -> &'static [u64; MASK_WORDS] {
    static MASK: OnceLock<[u64; MASK_WORDS]> = OnceLock::new();
    MASK.get_or_init(|| {
        let mut bits = [0u64; MASK_WORDS];
        for lat_i in 0..MASK_H {
            let lat = 89.5 - lat_i as f64;
            for lon_i in 0..MASK_W {
                let lon = lon_i as f64 - 179.5;
                if is_continent(lat, lon) {
                    let idx = lat_i * MASK_W + lon_i;
                    bits[idx >> 6] |= 1u64 << (idx & 63);
                }
            }
        }
        bits
    })
}

#[inline(always)]
pub fn mask_is_land(mask: &[u64; MASK_WORDS], lat_idx: usize, lon_idx: usize) -> bool {
    let idx = lat_idx.min(MASK_H - 1) * MASK_W + (lon_idx % MASK_W);
    ((mask[idx >> 6] >> (idx & 63)) & 1) != 0
}

fn is_continent(lat: f64, lon: f64) -> bool {
    const NA: &[(f64, f64)] = &[
        (-168., 66.),
        (-140., 70.),
        (-95., 71.),
        (-55., 53.),
        (-67., 44.),
        (-81., 25.),
        (-97., 26.),
        (-87., 15.),
        (-78., 8.),
        (-105., 19.),
        (-117., 32.),
        (-125., 49.),
        (-145., 60.),
    ];
    const SA: &[(f64, f64)] = &[
        (-81., 12.),
        (-61., 10.),
        (-48., -2.),
        (-34., -9.),
        (-51., -36.),
        (-70., -55.),
        (-78., -28.),
    ];
    const EUR: &[(f64, f64)] = &[
        (-12., 36.),
        (-9., 58.),
        (8., 71.),
        (32., 70.),
        (61., 58.),
        (98., 68.),
        (164., 61.),
        (151., 45.),
        (118., 20.),
        (100., 3.),
        (74., 8.),
        (51., 30.),
        (32., 35.),
        (23., 42.),
    ];
    const AFR: &[(f64, f64)] = &[
        (-17., 35.),
        (10., 37.),
        (34., 30.),
        (51., 11.),
        (41., -12.),
        (18., -35.),
        (2., -33.),
        (-17., 14.),
    ];
    const AUS: &[(f64, f64)] = &[
        (113., -13.),
        (137., -10.),
        (153., -25.),
        (146., -39.),
        (116., -34.),
    ];
    const GREEN: &[(f64, f64)] = &[(-54., 83.), (-18., 80.), (-40., 59.), (-61., 63.)];
    [NA, SA, EUR, AFR, AUS, GREEN]
        .iter()
        .any(|p| point_in_poly(lon, lat, p))
        || lat < -70.0
}

fn point_in_poly(x: f64, y: f64, poly: &[(f64, f64)]) -> bool {
    let mut inside = false;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[(i + poly.len() - 1) % poly.len()];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
    }
    inside
}

const GLOBE_GPU_CONTACT_LIMIT: usize = 180;
const GLOBE_CONTACT_FEEDS: [&str; 3] = ["satellites", "flights", "threats"];

fn globe_contact_key(state: &SceneState) -> u64 {
    let mut sig = Signature::new();
    for feed in GLOBE_CONTACT_FEEDS {
        let points = state
            .snapshots
            .get(feed)
            .map_or(&[][..], |snap| &snap.points);
        let displayed = &points[..points.len().min(GLOBE_GPU_CONTACT_LIMIT)];
        // Delimit sources: identical coordinates in another feed use different ink.
        sig.push(displayed.len() as u64);
        for point in displayed {
            sig.push(point.lat.to_bits());
            sig.push(point.lon.to_bits());
        }
    }
    sig.finish()
}

/// Holographic planetary globe for `Kind::Globe` (native HiDPI vector globe or lossless `▀` fallback).
pub fn render_globe(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    if rect.is_empty() {
        return;
    }
    let phase_step = (state.tick / 3 + state.rotation * 120) % 2400;
    let phase_deg = phase_step as f64 * 360.0 / 2400.0;
    let sweep_rad = ((state.tick % 120) as f64 * TAU) / 120.0;
    let gpu_drawn = kitty::is_active() && {
        let sig = sig_hash(&[
            201,
            state.tick,
            state.rotation,
            globe_contact_key(state),
            palette_hash(theme::pal()) as u64,
        ]);
        kitty::render_panel_raw(rect, sig, |fb| {
            render_globe_gpu(fb, state, phase_step, sweep_rad);
        })
    };
    if gpu_drawn {
        super::register_rect(rect);
    } else {
        render_globe_halfblock(buf, rect, state, phase_deg, sweep_rad);
    }
    draw_globe_legend(buf, rect, state);
}

fn render_globe_gpu(fb: &mut PixelFb, state: &SceneState, phase_step: u64, sweep_rad: f64) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let (cx, cy) = (w * 0.5, h * 0.5);
    let rad = (w.min(h) * 0.43).max(8.0);
    let pal = theme::pal();
    let rim = color_rgb(pal.primary);
    let phase_rad = (phase_step as f64 * 360.0 / 2400.0).to_radians();
    globe_backdrop(fb, (cx, cy), rad, phase_step, phase_rad, sweep_rad as f32);
    fb.ring_aa(cx, cy, rad, rim, 0.9, 2.8, 0.92, true);
    draw_globe_contacts_gpu(fb, state, (cx, cy), rad, phase_rad);
    fb.draw_hud_ticks(color_rgb(pal.edge));
}

// The sweep is behind the map lines. Bake the rows outside all three
// sweep positions and replay only the projected segments in the swept rows.
fn globe_backdrop(
    fb: &mut PixelFb,
    center: (f32, f32),
    rad: f32,
    phase_step: u64,
    phase_rad: f64,
    sweep_rad: f32,
) {
    let pal = theme::pal();
    let rim = color_rgb(pal.primary);
    let grid = color_rgb(pal.grid);
    let coast = color_rgb(pal.secondary);
    let key = BackdropKey {
        tag: 201,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: palette_hash(pal),
        params: phase_step,
    };
    let lines = cache::get_or_render_with_segs(fb, key, false, |fb, lines| {
        let sphere = BackdropKey {
            tag: 204,
            params: 0,
            ..key
        };
        cache::get_or_render(fb, sphere, false, |fb| {
            fb.fill_bg(color_rgb(pal.panel));
            bake_globe_sphere(fb, center, rad, color_rgb(pal.night_bg), rim);
        });
        let rows = sweep_rows(fb, center, rad, phase_step);
        // Header holds the replay range and the split between the two inks.
        lines.push([rows.0 as f32, rows.1 as f32, 0.0, 0.0]);
        globe_graticule(center, rad, phase_rad, |line| {
            cache_globe_line(fb, rows, line, grid, false, lines);
        });
        lines[0][2] = lines.len() as f32;
        globe_coasts(center, rad, phase_rad, |line| {
            cache_globe_line(fb, rows, line, coast, true, lines);
        });
    });
    paint_globe_sweep_gpu(fb, center, rad, rim, sweep_rad);
    let [start, end, split, _] = lines[0];
    let rows = (start as usize, end as usize);
    for &line in &lines[1..split as usize] {
        globe_line(fb, rows, line, grid, false);
    }
    for &line in &lines[split as usize..] {
        globe_line(fb, rows, line, coast, true);
    }
}

fn sweep_rows(fb: &PixelFb, center: (f32, f32), rad: f32, phase_step: u64) -> (usize, usize) {
    let mut rows = (fb.h, 0);
    // Rotation adds multiples of 120 steps, leaving the sweep unchanged.
    for offset in 0..3 {
        let angle = ((phase_step * 3 + offset) % 120) as f64 * TAU / 120.0;
        let (_, _, lo, hi) = wedge_bounds(center, rad, angle as f32, fb.w, fb.h);
        // Include the leading line's extrapolated AA band and 2x2 blocks.
        rows.0 = rows.0.min(lo.saturating_sub(8));
        rows.1 = rows.1.max((hi + 8).min(fb.h));
    }
    rows
}

fn cache_globe_line(
    fb: &mut PixelFb,
    rows: (usize, usize),
    line: [f32; 4],
    rgb: [u8; 3],
    coast: bool,
    lines: &mut Vec<[f32; 4]>,
) {
    let [_, y, _, v] = line;
    let lo = y.min(v) - 3.0;
    let hi = y.max(v) + 3.0;
    if lo < rows.0 as f32 && rows.0 > 0 {
        globe_line(fb, (0, rows.0), line, rgb, coast);
    }
    if hi >= rows.1 as f32 && rows.1 < fb.h {
        globe_line(fb, (rows.1, fb.h), line, rgb, coast);
    }
    if hi >= rows.0 as f32 && lo < rows.1 as f32 {
        lines.push(line);
    }
}

#[inline]
fn globe_line(
    fb: &mut PixelFb,
    rows: (usize, usize),
    [x, y, u, v]: [f32; 4],
    rgb: [u8; 3],
    coast: bool,
) {
    let stride = fb.w * 4;
    let (width, alpha) = if coast { (0.62, 0.94) } else { (0.45, 0.42) };
    super::fb::line_aa_stripe(
        &mut fb.rgba[rows.0 * stride..rows.1 * stride],
        fb.w,
        fb.h,
        rows.0,
        (x, y),
        (u, v),
        rgb,
        width,
        0.0,
        alpha,
        coast,
    );
}

fn write_block_rows(
    stripe: &mut [u8],
    stride: usize,
    width: usize,
    x0: usize,
    y0: usize,
    size: usize,
    rgb: [u8; 3],
) {
    let rows = stripe.len() / stride;
    let y1 = (y0 + size).min(rows);
    let x1 = (x0 + size).min(width);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for y in y0..y1 {
        let row = y * stride;
        for px in stripe[row + x0 * 4..row + x1 * 4].as_chunks_mut::<4>().0 {
            *px = [rgb[0], rgb[1], rgb[2], 255];
        }
    }
}

fn bake_globe_sphere(fb: &mut PixelFb, center: (f32, f32), rad: f32, ocean: [u8; 3], rim: [u8; 3]) {
    let (cx, cy) = center;
    let x0 = ((cx - rad - 1.0).floor().max(0.0) as usize) & !1;
    let x1 = ((cx + rad + 1.0).ceil() as usize).min(fb.w);
    let y0 = ((cy - rad - 1.0).floor().max(0.0) as usize) & !1;
    let y1 = ((cy + rad + 1.0).ceil() as usize).min(fb.h);
    let inv_r = rad.recip();
    let stride = fb.w * 4;
    let width = fb.w;
    let slice_y1 = (y1 + 1).min(fb.h);
    if y0 >= y1 {
        return;
    }
    pool::par_rows_mut(
        &mut fb.rgba[y0 * stride..slice_y1 * stride],
        stride,
        2,
        24,
        |stripe_y0, stripe| {
            let stripe_rows = stripe.len() / stride;
            for local_y in (0..stripe_rows).step_by(2) {
                let y = y0 + stripe_y0 + local_y;
                if y >= y1 {
                    break;
                }
                let ny = (cy - (y as f32 + 1.0)) * inv_r;
                let ny2 = ny * ny;
                if ny2 >= 1.0 {
                    continue;
                }
                let by = y >> 1;
                for x in (x0..x1).step_by(2) {
                    let nx = (x as f32 + 1.0 - cx) * inv_r;
                    let r2 = nx * nx + ny2;
                    if r2 >= 1.0 {
                        continue;
                    }
                    let nz = (1.0 - r2).sqrt();
                    let f = 1.0 - nz;
                    let fres = f * f * f.sqrt() * 0.56;
                    let lit = if fres > bayer4(x >> 1, by) * 0.48 {
                        fres
                    } else {
                        fres * 0.35
                    };
                    let k = 0.65 + 0.35 * nz;
                    let col = [
                        (f32::from(ocean[0]) * k + f32::from(rim[0]) * lit).min(255.0) as u8,
                        (f32::from(ocean[1]) * k + f32::from(rim[1]) * lit).min(255.0) as u8,
                        (f32::from(ocean[2]) * k + f32::from(rim[2]) * lit).min(255.0) as u8,
                    ];
                    write_block_rows(stripe, stride, width, x, local_y, 2, col);
                }
            }
        },
    );
}

#[inline(always)]
fn fast_inv_sqrt(x: f32) -> f32 {
    let half = 0.5 * x;
    let y = f32::from_bits(0x5f37_59df - (x.to_bits() >> 1));
    y * (1.5 - half * y * y)
}

#[inline(always)]
fn fast_sin(x: f32) -> f32 {
    const INV_TAU: f32 = 1.0 / std::f32::consts::TAU;
    let t = x * INV_TAU;
    let r = (if t >= 0.0 { t + 0.5 } else { t - 0.5 }) as i32 as f32;
    let f = t - r;
    let y = f * (8.0 - 16.0 * f.abs());
    y * (0.775 + 0.225 * y.abs())
}

#[inline(always)]
fn fast_cos(x: f32) -> f32 {
    fast_sin(x + std::f32::consts::FRAC_PI_2)
}

fn wedge_bounds(
    center: (f32, f32),
    rad: f32,
    sweep_rad: f32,
    w: usize,
    h: usize,
) -> (usize, usize, usize, usize) {
    let (cx, cy) = center;
    let (mut min_x, mut max_x) = (cx, cx);
    let (mut min_y, mut max_y) = (cy, cy);
    for a in [sweep_rad, sweep_rad - 0.36, sweep_rad - 0.72] {
        let (s, c) = a.sin_cos();
        let px = cx + c * rad;
        let py = cy - s * rad;
        min_x = min_x.min(px);
        max_x = max_x.max(px);
        min_y = min_y.min(py);
        max_y = max_y.max(py);
    }
    let x0 = ((min_x - 4.0).floor().max(0.0) as usize) & !1;
    let x1 = ((max_x + 4.0).ceil() as usize).min(w);
    let y0 = ((min_y - 4.0).floor().max(0.0) as usize) & !1;
    let y1 = ((max_y + 4.0).ceil() as usize).min(h);
    (x0, x1, y0, y1)
}

fn paint_globe_sweep_gpu(
    fb: &mut PixelFb,
    center: (f32, f32),
    rad: f32,
    rim: [u8; 3],
    sweep_rad: f32,
) {
    let (cx, cy) = center;
    let (ss, cc) = sweep_rad.sin_cos();
    // Trailing edge of 0.72 rad radar sweep wedge (tight wedge bbox, zero atan2, fast_inv_sqrt!).
    let (ts, tc) = (sweep_rad - 0.72).sin_cos();
    let (x0, x1, y0, y1) = wedge_bounds(center, rad, sweep_rad, fb.w, fb.h);
    let inv_r = rad.recip();
    for y in (y0..y1).step_by(2) {
        let ny = (cy - (y as f32 + 1.0)) * inv_r;
        let ny2 = ny * ny;
        if ny2 >= 1.0 {
            continue;
        }
        let by = y >> 1;
        for x in (x0..x1).step_by(2) {
            let nx = (x as f32 + 1.0 - cx) * inv_r;
            let r2 = nx * nx + ny2;
            if r2 >= 1.0 || r2 < 1e-4 {
                continue;
            }
            let c_lead = cc * ny - ss * nx;
            let c_trail = tc * ny - ts * nx;
            if c_lead <= 0.0 && c_trail >= 0.0 {
                let d_lead = (cc * nx + ss * ny) * fast_inv_sqrt(r2);
                let u = ((d_lead - 0.75) * 4.0).clamp(0.0, 1.0);
                let alpha = u * u * 0.36;
                if alpha > bayer4(x >> 1, by) * 0.30 {
                    fb.blend_block(x, y, 2, rim, alpha);
                }
            }
        }
    }
    fb.line_aa(
        (cx, cy),
        (cx + cc * rad, cy - ss * rad),
        rim,
        0.75,
        1.8,
        0.82,
        true,
    );
}

fn globe_graticule(center: (f32, f32), rad: f32, phase_rad: f64, mut emit: impl FnMut([f32; 4])) {
    let front = direction(0.0, phase_rad.to_degrees());
    let east = direction(0.0, phase_rad.to_degrees() + 90.0);
    let north = [0.0, 0.0, 1.0];
    for ring in crate::maps::globe_graticule_rings() {
        let mut prev: Option<(f32, f32)> = None;
        for &v in ring {
            if dot(v, front) <= 0.0 {
                prev = None;
                continue;
            }
            let p = (
                center.0 + (dot(v, east) as f32) * rad,
                center.1 - (dot(v, north) as f32) * rad,
            );
            if let Some(a) = prev {
                emit([a.0, a.1, p.0, p.1]);
            }
            prev = Some(p);
        }
    }
}

fn globe_coasts(center: (f32, f32), rad: f32, phase_rad: f64, mut emit: impl FnMut([f32; 4])) {
    let front = direction(0.0, phase_rad.to_degrees());
    let east = direction(0.0, phase_rad.to_degrees() + 90.0);
    let north = [0.0, 0.0, 1.0];
    for ring in crate::maps::globe_coast_rings() {
        if dot(ring.0, front) < -ring.1 - 0.02 {
            continue;
        }
        let mut prev: Option<(f32, f32)> = None;
        for &v in &ring.2 {
            if dot(v, front) <= 0.0 {
                prev = None;
                continue;
            }
            let p = (
                center.0 + (dot(v, east) as f32) * rad,
                center.1 - (dot(v, north) as f32) * rad,
            );
            if let Some(a) = prev {
                let d = (p.0 - a.0).abs() + (p.1 - a.1).abs();
                if d < 1.2 {
                    continue;
                }
                if d > rad * 0.35 {
                    prev = Some(p);
                    continue;
                }
                emit([a.0, a.1, p.0, p.1]);
            }
            prev = Some(p);
        }
    }
}

fn draw_globe_contacts_gpu(
    fb: &mut PixelFb,
    state: &SceneState,
    center: (f32, f32),
    rad: f32,
    phase_rad: f64,
) {
    let pal = theme::pal();
    let proj = |lat: f64, lon: f64| -> Option<(f32, f32)> {
        let la = lat.to_radians();
        let lo = lon.to_radians() - phase_rad;
        if la.cos() * lo.cos() <= 0.0 {
            return None;
        }
        Some((
            center.0 + rad * (la.cos() * lo.sin()) as f32,
            center.1 - rad * la.sin() as f32,
        ))
    };
    let alert = color_rgb(pal.alert);
    for (key, rgb) in
        GLOBE_CONTACT_FEEDS
            .into_iter()
            .zip([color_rgb(pal.secondary), color_rgb(pal.warn), alert])
    {
        let Some(snap) = state.snapshots.get(key) else {
            continue;
        };
        if key == "threats" {
            let front = direction(0.0, phase_rad.to_degrees());
            let east = direction(0.0, phase_rad.to_degrees() + 90.0);
            let north = [0.0, 0.0, 1.0];
            for pair in snap.points.windows(2).take(12) {
                draw_globe_arc_gpu(
                    fb,
                    (pair[0].lat, pair[0].lon),
                    (pair[1].lat, pair[1].lon),
                    (front, east, north),
                    center,
                    rad,
                    alert,
                );
            }
        }
        let white = color_rgb(pal.text);
        for (i, pt) in snap.points.iter().take(GLOBE_GPU_CONTACT_LIMIT).enumerate() {
            if let Some((x, y)) = proj(pt.lat, pt.lon) {
                let pulse = (state.tick / 3 + i as u64 * 7) % 30;
                let rad = if pulse < 6 { 3 } else { 2 };
                fb.pixel_blip(x, y, rgb, white, rad);
            }
        }
    }
}

fn draw_globe_arc_gpu(
    fb: &mut PixelFb,
    a: (f64, f64),
    b: (f64, f64),
    basis: ([f64; 3], [f64; 3], [f64; 3]),
    center: (f32, f32),
    rad: f32,
    rgb: [u8; 3],
) {
    let va = direction(a.0, a.1);
    let vb = direction(b.0, b.1);
    let (front, east, north) = basis;
    let mut prev: Option<(f32, f32)> = None;
    for step in 0..=20 {
        let t = step as f64 / 20.0;
        let raw = [
            va[0] * (1.0 - t) + vb[0] * t,
            va[1] * (1.0 - t) + vb[1] * t,
            va[2] * (1.0 - t) + vb[2] * t,
        ];
        let len = (raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2]).sqrt();
        if len < 1e-4 {
            prev = None;
            continue;
        }
        let lift = 1.0 + 0.11 * (PI * t).sin();
        let v = [
            raw[0] / len * lift,
            raw[1] / len * lift,
            raw[2] / len * lift,
        ];
        if dot(v, front) <= 0.02 {
            prev = None;
            continue;
        }
        let p = (
            center.0 + (dot(v, east) as f32) * rad,
            center.1 - (dot(v, north) as f32) * rad,
        );
        if let Some(last) = prev {
            fb.line_aa(last, p, rgb, 0.7, 1.6, 0.80, true);
        }
        prev = Some(p);
    }
}

impl SphereLutCache {
    fn ensure_globe(&mut self, w: usize, h: usize) {
        if (self.sub_w, self.sub_h) == (w, h) {
            return;
        }
        let (cx, cy) = ((w as f64 - 1.0) * 0.5, (h as f64 - 1.0) * 0.5);
        let rad = (cx * 0.90).min(cy * 0.90).max(2.0);
        self.cells.clear();
        self.cells.reserve(w * h);
        for y in 0..h {
            let ny = (cy - y as f64) / rad;
            let lat_idx = (90.0 - ny.clamp(-1.0, 1.0).asin().to_degrees()).clamp(0.0, 179.0) as u16;
            for x in 0..w {
                let nx = (x as f64 - cx) / rad;
                let r2 = nx * nx + ny * ny;
                if r2 > 1.0 {
                    self.cells.push(SphereTexel::default());
                    continue;
                }
                let nz = (1.0 - r2).sqrt();
                self.cells.push(SphereTexel {
                    nz,
                    lat_idx,
                    lon_idx: (nx.atan2(nz).to_degrees() + 180.0).rem_euclid(360.0) as u16,
                    rim: (1.0 - nz).powf(2.4) * 0.65,
                    angle: ny.atan2(nx).rem_euclid(TAU),
                    inside: true,
                });
            }
        }
        self.sub_w = w;
        self.sub_h = h;
    }
}

fn render_globe_halfblock(
    buf: &mut Buffer,
    rect: Rect,
    state: &SceneState,
    phase_deg: f64,
    sweep_rad: f64,
) {
    let mask = land_mask();
    let pal = theme::pal();
    let ocean = color_rgb(pal.night_bg);
    let land = color_rgb(pal.secondary);
    let rim = color_rgb(pal.primary);
    let bg = color_rgb(pal.panel);
    let (w, h) = (usize::from(rect.width), usize::from(rect.height) * 2);
    let shift = phase_deg as usize;
    super::with_context(|ctx| {
        let lut = &mut ctx.sphere_lut;
        lut.ensure_globe(w, h);
        braille::paint_half_blocks(
            buf,
            rect,
            |x, y| {
                let texel = &lut.cells[y * w + x];
                if !texel.inside {
                    return None;
                }
                let is_land = mask_is_land(
                    mask,
                    usize::from(texel.lat_idx),
                    usize::from(texel.lon_idx) + shift,
                );
                let nz = texel.nz;
                let fres = texel.rim;
                let diff = (sweep_rad - texel.angle).rem_euclid(TAU);
                let sw = if diff < 0.7 {
                    (1.0 - diff / 0.7).powi(3) * 0.45
                } else {
                    0.0
                };
                let base = if is_land { land } else { ocean };
                let k = if is_land {
                    0.32 + 0.68 * nz
                } else {
                    0.75 + 0.25 * nz
                };
                let glow = fres + sw;
                Some([
                    (f64::from(base[0]) * k + f64::from(rim[0]) * glow).min(255.0) as u8,
                    (f64::from(base[1]) * k + f64::from(rim[1]) * glow).min(255.0) as u8,
                    (f64::from(base[2]) * k + f64::from(rim[2]) * glow).min(255.0) as u8,
                ])
            },
            bg,
            state.ascii,
            state.reduced_color,
        );
    });
}

fn draw_globe_legend(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    if rect.width < 2 || rect.is_empty() {
        return;
    }
    let total: usize = ["satellites", "flights", "threats"]
        .iter()
        .map(|k| state.snapshots.get(k).map_or(0, |s| s.points.len()))
        .sum();
    let sym = if state.ascii {
        ("*", "o")
    } else {
        ("◆", "◌")
    };
    let legend = format!(
        "{} {}  {} RADAR  {}",
        sym.0,
        Kind::Globe.title(),
        sym.1,
        globe_status(state, total)
    );
    let y = rect.bottom().saturating_sub(1);
    let ink = if state.reduced_color {
        Color::White
    } else {
        theme::pal().text
    };
    buf.set_stringn(
        rect.x.saturating_add(1),
        y,
        &legend,
        rect.width.saturating_sub(1) as usize,
        Style::default().fg(ink),
    );
}

fn globe_status(state: &SceneState, total: usize) -> String {
    if state.demo || total > 0 {
        return format!("{total:03} CONTACTS");
    }
    if let Some((feed, error)) = globe_feed_error(state) {
        return format!("{feed} FEED ERROR: {}", crate::model::sanitize(error));
    }
    "AWAITING LIVE FEEDS".into()
}

fn globe_feed_error<'a>(state: &SceneState<'a>) -> Option<(&'static str, &'a str)> {
    for key in ["satellites", "flights", "threats"] {
        if let Some(error) = state
            .snapshots
            .get(key)
            .and_then(|snapshot| snapshot.error.as_deref())
        {
            return Some((key, error));
        }
    }
    None
}

/// Photorealistic spherical Moon disc (native HiDPI GPU cratered sphere or lossless `▀` fallback).
pub fn render_moon_disc(
    buf: &mut Buffer,
    area: Rect,
    phase: f64,
    ascii: bool,
    reduced_color: bool,
) {
    if area.width < 4 || area.height < 4 {
        return;
    }
    let pal = theme::pal();
    let sig = sig_hash(&[
        202,
        (phase.rem_euclid(1.0) * 1000.0).round() as u64,
        palette_hash(pal) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |fb| {
        render_moon_gpu(fb, phase);
    });
    if gpu_drawn {
        super::register_rect(area);
        return;
    }
    render_moon_halfblock(buf, area, phase, ascii, reduced_color);
}

const MOON_MAP: usize = 256;

#[derive(Clone, Copy, Default)]
struct LunarTexel {
    albedo: f32,
    bnx: f32,
    bnz: f32,
    nz: f32,
    limb: f32,
    earth_rim: f32,
}

fn lunar_surface_map() -> &'static [LunarTexel] {
    static MAP: OnceLock<Box<[LunarTexel]>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut out = vec![LunarTexel::default(); MOON_MAP * MOON_MAP];
        for iy in 0..MOON_MAP {
            let ny = (iy as f32 + 0.5) * (2.0 / MOON_MAP as f32) - 1.0;
            let ny2 = ny * ny;
            for ix in 0..MOON_MAP {
                let nx = (ix as f32 + 0.5) * (2.0 / MOON_MAP as f32) - 1.0;
                let r2 = nx * nx + ny2;
                if r2 >= 1.0 {
                    continue;
                }
                let nz = (1.0 - r2).sqrt();
                let (cgx, cgy, ejecta) = lunar_craters(nx, ny);
                let micro = val_noise2(nx * 18.0, ny * 18.0);
                let micro_x = val_noise2(nx * 18.0 + 0.16, ny * 18.0) - micro;
                let bnx = nx - cgx * 0.22 + micro_x * 0.22;
                let bny = ny - cgy * 0.22;
                let inv = (bnx * bnx + bny * bny + nz * nz).sqrt().recip();
                out[iy * MOON_MAP + ix] = LunarTexel {
                    albedo: (lunar_maria(nx, ny, nz) + ejecta + micro * 0.05).clamp(0.28, 1.12),
                    bnx: bnx * inv,
                    bnz: nz * inv,
                    nz,
                    limb: 0.64 + 0.36 * nz.powf(0.36),
                    earth_rim: 0.12 + 0.22 * (1.0 - nz).powf(2.5),
                };
            }
        }
        out.into_boxed_slice()
    })
}

fn lommel_pow86_lut() -> &'static [f32; 256] {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (i as f32 / 255.0).powf(0.86)))
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn shade_moon_texel_f32(
    tex: LunarTexel,
    lit: f32,
    sx_sun: f32,
    sz_sun: f32,
    bright: [f32; 3],
    warm: [f32; 3],
    earth: [f32; 3],
    pow_lut: &[f32; 256],
) -> [u8; 3] {
    let (nr, ng, nb) = (
        earth[0] * tex.earth_rim,
        earth[1] * tex.earth_rim,
        earth[2] * tex.earth_rim,
    );
    if lit <= -0.06 {
        return [nr as u8, ng as u8, nb as u8];
    }
    let lit_b = (tex.bnx * sx_sun + tex.bnz * sz_sun).max(0.0);
    let term_mask = ((lit + 0.06) * (1.0 / 0.24)).clamp(0.0, 1.0);
    let t = (lit_b * term_mask).clamp(0.0, 1.0);
    let lommel = t / (t + 0.26 * tex.nz.max(0.08));
    let pow86 = pow_lut[((lommel * 255.0) as usize).min(255)];
    let lum = (pow86 * tex.albedo * tex.limb).clamp(0.0, 1.0);
    let hi = (t * 0.70).clamp(0.0, 1.0);
    let inv_hi = 1.0 - hi;
    let inv_lum = 1.0 - lum;
    [
        (nr * inv_lum + (warm[0] * inv_hi + bright[0] * hi) * lum).min(255.0) as u8,
        (ng * inv_lum + (warm[1] * inv_hi + bright[1] * hi) * lum).min(255.0) as u8,
        (nb * inv_lum + (warm[2] * inv_hi + bright[2] * hi) * lum).min(255.0) as u8,
    ]
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn shade_moon_texel(
    tex: LunarTexel,
    lit: f32,
    sx_sun: f32,
    sz_sun: f32,
    bright: [u8; 3],
    warm: [u8; 3],
    earth: [u8; 3],
    pow_lut: &[f32; 256],
) -> [u8; 3] {
    shade_moon_texel_f32(
        tex,
        lit,
        sx_sun,
        sz_sun,
        [
            f32::from(bright[0]),
            f32::from(bright[1]),
            f32::from(bright[2]),
        ],
        [f32::from(warm[0]), f32::from(warm[1]), f32::from(warm[2])],
        [
            f32::from(earth[0]),
            f32::from(earth[1]),
            f32::from(earth[2]),
        ],
        pow_lut,
    )
}

fn render_moon_gpu(fb: &mut PixelFb, phase: f64) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let (cx, cy) = (w * 0.5, h * 0.5);
    let rad = (w.min(h) * 0.43).max(6.0);
    let sun_angle = phase * TAU;
    let (sx_sun, sz_sun) = (sun_angle.sin() as f32, -sun_angle.cos() as f32);
    let pal = theme::pal();
    let bright = color_rgb(pal.text);
    let warm = color_rgb(pal.warn);
    let earth = color_rgb(pal.grid);
    let bright_f = [
        f32::from(bright[0]),
        f32::from(bright[1]),
        f32::from(bright[2]),
    ];
    let warm_f = [f32::from(warm[0]), f32::from(warm[1]), f32::from(warm[2])];
    let earth_f = [
        f32::from(earth[0]),
        f32::from(earth[1]),
        f32::from(earth[2]),
    ];
    let map = lunar_surface_map();
    let pow_lut = lommel_pow86_lut();
    let x0 = ((cx - rad - 1.0).floor().max(0.0) as usize) & !1;
    let x1 = ((cx + rad + 1.0).ceil() as usize).min(fb.w);
    let y0 = ((cy - rad - 1.0).floor().max(0.0) as usize) & !1;
    let y1 = ((cy + rad + 1.0).ceil() as usize).min(fb.h);
    let inv_r = rad.recip();
    let stride = fb.w * 4;
    let width = fb.w;
    let slice_y1 = (y1 + 1).min(fb.h);
    if y0 < y1 {
        pool::par_rows_mut(
            &mut fb.rgba[y0 * stride..slice_y1 * stride],
            stride,
            2,
            24,
            |stripe_y0, stripe| {
                let stripe_rows = stripe.len() / stride;
                for local_y in (0..stripe_rows).step_by(2) {
                    let y = y0 + stripe_y0 + local_y;
                    if y >= y1 {
                        break;
                    }
                    let ny = (y as f32 + 1.0 - cy) * inv_r;
                    let ny2 = ny * ny;
                    if ny2 >= 1.0 {
                        continue;
                    }
                    let iy = (((ny + 1.0) * (MOON_MAP as f32 * 0.5)) as usize).min(MOON_MAP - 1);
                    let row_off = iy * MOON_MAP;
                    let by = y >> 1;
                    for x in (x0..x1).step_by(2) {
                        let nx = (x as f32 + 1.0 - cx) * inv_r;
                        let r2 = nx * nx + ny2;
                        if r2 >= 1.0 {
                            continue;
                        }
                        let ix =
                            (((nx + 1.0) * (MOON_MAP as f32 * 0.5)) as usize).min(MOON_MAP - 1);
                        let tex = map[row_off + ix];
                        let dither = (bayer4(x >> 1, by) - 0.5) * 0.045;
                        let lit = nx * sx_sun + tex.nz * sz_sun + dither;
                        let rgb = shade_moon_texel_f32(
                            tex, lit, sx_sun, sz_sun, bright_f, warm_f, earth_f, pow_lut,
                        );
                        write_block_rows(stripe, stride, width, x, local_y, 2, rgb);
                    }
                }
            },
        );
    }
    fb.ring_aa(cx, cy, rad, color_rgb(pal.edge), 0.7, 1.8, 0.62, false);
    fb.draw_hud_ticks(color_rgb(pal.edge));
}

#[inline(always)]
fn hash2(ix: i32, iy: i32) -> f32 {
    let mut h = (ix.wrapping_mul(374_761_393)).wrapping_add(iy.wrapping_mul(668_265_263)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 * (2.0 / 65535.0) - 1.0
}

#[inline(always)]
fn val_noise2(x: f32, y: f32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy);
    let b = hash2(ix + 1, iy);
    let c = hash2(ix, iy + 1);
    let d = hash2(ix + 1, iy + 1);
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}

/// Zero-trig 3-octave value noise FBM (12x faster than trig FBM, zero periodic waffle).
#[inline(always)]
fn fbm2(x: f32, y: f32) -> f32 {
    0.55 * val_noise2(x, y)
        + 0.30 * val_noise2(x * 2.07 + 3.1, y * 2.03 - 1.7)
        + 0.15 * val_noise2(x * 4.19 - 5.3, y * 4.11 + 2.9)
}

#[inline(always)]
fn lunar_maria(nx: f32, ny: f32, nz: f32) -> f32 {
    let w = fbm2(nx * 3.4 + nz * 1.2, ny * 3.4 - nx * 0.8);
    let (wx, wy) = (nx + 0.085 * w, ny - 0.085 * w);
    const MARIA: [(f32, f32, f32, f32); 7] = [
        (-0.26, -0.32, 0.31, 0.36),
        (0.18, -0.24, 0.22, 0.34),
        (0.34, 0.04, 0.23, 0.32),
        (-0.54, -0.02, 0.34, 0.30),
        (0.56, -0.18, 0.13, 0.32),
        (-0.14, 0.22, 0.21, 0.24),
        (0.42, 0.26, 0.16, 0.25),
    ];
    let fine = fbm2(nx * 10.5, ny * 10.5);
    let mut albedo = 0.90 + 0.10 * fbm2(nx * 4.5, ny * 4.5) + 0.06 * fine;
    for (mx, my, mr, depth) in MARIA {
        let (dx, dy) = (wx - mx, wy - my);
        let d2 = (dx * dx + dy * dy) / (mr * mr);
        if d2 < 1.25 {
            let t = (1.0 - d2 * (0.95 + 0.18 * fine)).clamp(0.0, 1.0);
            albedo -= (t * t * (3.0 - 2.0 * t)) * depth;
        }
    }
    albedo
}

#[inline(always)]
fn lunar_craters(nx: f32, ny: f32) -> (f32, f32, f32) {
    const CRATERS: [(f32, f32, f32); 12] = [
        (-0.14, 0.62, 0.072),
        (-0.26, -0.10, 0.068),
        (-0.46, -0.06, 0.048),
        (-0.10, -0.66, 0.056),
        (0.24, 0.36, 0.060),
        (0.46, 0.26, 0.055),
        (-0.34, 0.42, 0.052),
        (0.06, 0.16, 0.044),
        (0.32, -0.44, 0.046),
        (-0.58, 0.28, 0.042),
        (0.14, -0.04, 0.036),
        (-0.04, -0.34, 0.038),
    ];
    let (mut gx, mut gy, mut ejecta) = (0.0f32, 0.0f32, 0.0f32);
    for (idx, (cx, cy, cr)) in CRATERS.into_iter().enumerate() {
        let (dx, dy) = ((nx - cx) / cr, (ny - cy) / cr);
        let r2 = dx * dx + dy * dy;
        if idx < 2 && r2 < 14.0 && r2 > 0.6 {
            let r = r2.sqrt();
            let ang = dy.atan2(dx);
            let rays = (ang * 7.0 + idx as f32).sin().powi(4);
            ejecta += rays * (1.0 - r / 3.74).clamp(0.0, 1.0) * 0.11;
        }
        if r2 < 1.82 && r2 > 1e-4 {
            let r = r2.sqrt();
            let dh = if r < 0.72 {
                0.55 * r
            } else if r < 0.96 {
                2.4 * (1.0 - ((r - 0.84) / 0.12).abs()).max(0.0)
            } else {
                -0.75 * ((1.35 - r) / 0.39).max(0.0)
            };
            gx += dh * (dx / r);
            gy += dh * (dy / r);
        }
    }
    (gx, gy, ejecta)
}

fn render_moon_halfblock(
    buf: &mut Buffer,
    area: Rect,
    phase: f64,
    ascii: bool,
    reduced_color: bool,
) {
    let pal = theme::pal();
    let bright = color_rgb(pal.text);
    let warm = color_rgb(pal.warn);
    let earth = color_rgb(pal.grid);
    let bg = color_rgb(pal.panel);
    let map = lunar_surface_map();
    let pow_lut = lommel_pow86_lut();
    let (w, h) = (usize::from(area.width), usize::from(area.height) * 2);
    let (cx, cy) = ((w as f32 - 1.0) * 0.5, (h as f32 - 1.0) * 0.5);
    let rad = (cx * 0.88).min(cy * 0.88).max(2.0);
    let sun_angle = phase * TAU;
    let (sx_sun, sz_sun) = (sun_angle.sin() as f32, -sun_angle.cos() as f32);
    braille::paint_half_blocks(
        buf,
        area,
        |x, y| {
            let nx = (x as f32 - cx) / rad;
            let ny = (y as f32 - cy) / rad;
            let r2 = nx * nx + ny * ny;
            if r2 > 1.0 {
                return None;
            }
            let ix = (((nx + 1.0) * (MOON_MAP as f32 * 0.5)) as usize).min(MOON_MAP - 1);
            let iy = (((ny + 1.0) * (MOON_MAP as f32 * 0.5)) as usize).min(MOON_MAP - 1);
            let tex = map[iy * MOON_MAP + ix];
            Some(shade_moon_texel(
                tex,
                nx * sx_sun + tex.nz * sz_sun,
                sx_sun,
                sz_sun,
                bright,
                warm,
                earth,
                pow_lut,
            ))
        },
        bg,
        ascii,
        reduced_color,
    );
}

/// Volumetric HDR Solar Disc with live differential rotation, boiling convection,
/// drifting active regions, shimmering solar-wind streamers, and erupting coronal loops.
pub fn render_solar_disc(
    buf: &mut Buffer,
    area: Rect,
    tick: u64,
    ascii: bool,
    reduced_color: bool,
) {
    if area.width < 4 || area.height < 3 {
        return;
    }
    let pal = theme::pal();
    let phase = (tick % 36_000) as f64 * 0.045;
    let sig = sig_hash(&[203, tick, palette_hash(pal) as u64]);
    let gpu_drawn = kitty::render_panel(area, sig, |fb| {
        render_solar_gpu(fb, phase);
    });
    if gpu_drawn {
        super::register_rect(area);
        return;
    }
    render_solar_halfblock(buf, area, phase, ascii, reduced_color);
}

#[derive(Clone, Copy)]
struct SolarSurfPx {
    x: u16,
    y: u16,
    lon0: f32,
    ny: f32,
    omega: f32,
    base_hot: f32,
}

#[derive(Clone, Copy)]
struct SolarCoronaPx {
    x: u16,
    y: u16,
    ang7: f32,
    ang13: f32,
    halo_e: f32,
    halo_c: f32,
    bayer_thr: f32,
}

#[derive(Default)]
struct SolarLut {
    w: usize,
    h: usize,
    step: usize,
    y0: usize,
    y1: usize,
    surf: Vec<SolarSurfPx>,
    corona: Vec<SolarCoronaPx>,
}

impl SolarLut {
    fn ensure(&mut self, w: usize, h: usize) {
        if self.w == w && self.h == h {
            return;
        }
        self.w = w;
        self.h = h;
        self.step = if w >= 720 { 3 } else { 2 };
        let step = self.step;
        self.surf.clear();
        self.corona.clear();
        let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
        let rad = (w.min(h) as f32 * 0.36).max(5.0);
        let x0 = (cx - rad * 1.72).floor().max(0.0) as usize;
        let x1 = ((cx + rad * 1.72).ceil() as usize).min(w);
        let y0 = (cy - rad * 1.72).floor().max(0.0) as usize;
        let y1 = ((cy + rad * 1.72).ceil() as usize).min(h);
        self.y0 = y0;
        self.y1 = y1;
        let inv_r = rad.recip();
        let half = step as f32 * 0.5;
        for (ri, y) in (y0..y1).step_by(step).enumerate() {
            let ny = (y as f32 + half - cy) * inv_r;
            let ny2 = ny * ny;
            for (ci, x) in (x0..x1).step_by(step).enumerate() {
                let nx = (x as f32 + half - cx) * inv_r;
                let r2 = nx * nx + ny2;
                if r2 > 2.96 {
                    continue;
                }
                let b = bayer4(ci, ri);
                if r2 > 1.0 {
                    let r = r2.sqrt();
                    let halo = ((1.72 - r) * (1.0 / 0.72)).clamp(0.0, 1.0);
                    let ang = ny.atan2(nx);
                    self.corona.push(SolarCoronaPx {
                        x: x as u16,
                        y: y as u16,
                        ang7: ang * 7.0 + r * 1.4,
                        ang13: ang * 13.0 - r * 2.1,
                        halo_e: halo * halo * halo * 0.74,
                        halo_c: halo * halo * 0.62,
                        bayer_thr: b * 0.22,
                    });
                } else {
                    let nz = (1.0 - r2).sqrt();
                    self.surf.push(SolarSurfPx {
                        x: x as u16,
                        y: y as u16,
                        lon0: nx.atan2(nz),
                        ny,
                        omega: 0.52 - 0.16 * ny2,
                        base_hot: 0.26 + 0.68 * nz.powf(0.46) + (b - 0.5) * 0.05,
                    });
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_corona_stripe(
    corona: &[SolarCoronaPx],
    stripe: &mut [u8],
    stride: usize,
    stripe_y0: usize,
    step: usize,
    ph: f32,
    plasma: [u8; 3],
    gold: [u8; 3],
) {
    for c in corona {
        let ray1 = 0.5 + 0.5 * fast_sin(c.ang7 - ph * 0.55);
        let ray2 = 0.5 + 0.5 * fast_cos(c.ang13 + ph * 0.82);
        let stream = 0.62 + 0.38 * (0.65 * ray1 + 0.35 * ray2);
        let energy = c.halo_e * stream;
        if energy > c.bayer_thr {
            let col = mix_rgb(plasma, gold, (c.halo_c + ray1 * 0.18).min(1.0));
            let a = (energy.min(0.92) * 256.0) as u32;
            let y = usize::from(c.y) - stripe_y0;
            blend_block_rows(
                &mut stripe[y * stride..],
                stride,
                usize::from(c.x),
                step,
                col,
                a,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_solar_surf_stripe(
    surf: &[SolarSurfPx],
    stripe: &mut [u8],
    stride: usize,
    width: usize,
    stripe_y0: usize,
    step: usize,
    ph: f32,
    flares: &[f32; 4],
    core: [u8; 3],
    gold: [u8; 3],
    plasma: [u8; 3],
) {
    for s in surf {
        let rgb = shade_solar_surf_px(*s, ph, flares, core, gold, plasma);
        let y = usize::from(s.y) - stripe_y0;
        write_block_rows(stripe, stride, width, usize::from(s.x), y, step, rgb);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_solar_field(
    fb: &mut PixelFb,
    ph: f32,
    flares: &[f32; 4],
    core: [u8; 3],
    gold: [u8; 3],
    plasma: [u8; 3],
) {
    thread_local! {
        static SOLAR_LUT: std::cell::RefCell<SolarLut> =
            std::cell::RefCell::new(SolarLut::default());
    }
    SOLAR_LUT.with(|cell| {
        let mut lut = cell.borrow_mut();
        lut.ensure(fb.w, fb.h);
        let step = lut.step;
        let lut_y0 = lut.y0;
        let lut_y1 = lut.y1;
        let stride = fb.w * 4;
        let width = fb.w;
        let slice_y1 = (lut_y1 + step - 1).min(fb.h);
        if lut_y0 >= lut_y1 || lut_y0 >= slice_y1 {
            return;
        }
        let corona = lut.corona.as_slice();
        let surf = lut.surf.as_slice();
        pool::par_rows_mut(
            &mut fb.rgba[lut_y0 * stride..slice_y1 * stride],
            stride,
            step,
            24,
            |local_y0, stripe| {
                let stripe_y0 = lut_y0 + local_y0;
                let stripe_rows = stripe.len() / stride;
                let stripe_y1 = stripe_y0 + stripe_rows;
                let c0 = corona.partition_point(|p| usize::from(p.y) < stripe_y0);
                let c1 = corona.partition_point(|p| usize::from(p.y) < stripe_y1);
                paint_corona_stripe(
                    &corona[c0..c1],
                    stripe,
                    stride,
                    stripe_y0,
                    step,
                    ph,
                    plasma,
                    gold,
                );
                let s0 = surf.partition_point(|p| usize::from(p.y) < stripe_y0);
                let s1 = surf.partition_point(|p| usize::from(p.y) < stripe_y1);
                paint_solar_surf_stripe(
                    &surf[s0..s1],
                    stripe,
                    stride,
                    width,
                    stripe_y0,
                    step,
                    ph,
                    flares,
                    core,
                    gold,
                    plasma,
                );
            },
        );
    });
}

fn render_solar_gpu(fb: &mut PixelFb, phase: f64) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let (cx, cy) = (w * 0.5, h * 0.5);
    let rad = (w.min(h) * 0.36).max(5.0);
    let pal = theme::pal();
    let core = color_rgb(pal.text);
    let gold = color_rgb(pal.warn);
    let plasma = color_rgb(pal.alert);
    let ph = phase as f32;
    let flares: [f32; 4] =
        std::array::from_fn(|i| 0.24 + 0.18 * fast_sin(ph * 1.65 + i as f32 * 1.7).max(0.0));
    paint_solar_field(fb, ph, &flares, core, gold, plasma);
    let rim_pulse = 0.72 + 0.16 * fast_sin(ph * 1.8);
    fb.ring_aa(cx, cy, rad, gold, 0.85, 4.0, rim_pulse, true);
    draw_coronal_loops_gpu(fb, (cx, cy), rad, phase, core, plasma, gold);
    fb.draw_hud_ticks(color_rgb(pal.edge));
}

#[inline(always)]
fn fbm2_fast(x: f32, y: f32) -> f32 {
    0.66 * val_noise2(x, y) + 0.34 * val_noise2(x * 2.09 + 3.1, y * 2.05 - 1.7)
}

#[inline(always)]
fn shade_solar_surf_px(
    s: SolarSurfPx,
    ph: f32,
    flares: &[f32; 4],
    core: [u8; 3],
    gold: [u8; 3],
    plasma: [u8; 3],
) -> [u8; 3] {
    let lon_rot = s.lon0 - ph * s.omega;
    let lat = s.ny;
    let warp_x = val_noise2(lon_rot * 2.6 + ph * 0.48, lat * 4.2 - ph * 0.32);
    let warp_y = val_noise2(lon_rot * 2.4 - ph * 0.36, lat * 4.0 + ph * 0.44);
    let f1 = fbm2_fast(
        lon_rot * 3.4 + warp_x * 0.45 + ph * 0.30,
        lat * 4.8 + warp_y * 0.45 - ph * 0.24,
    );
    let f2 = val_noise2(lon_rot * 10.5 - ph * 1.05, lat * 12.0 + ph * 0.88);
    let cells = (1.0 - (f1 * 1.65).abs()).clamp(0.0, 1.0) * 0.19 + f1 * 0.24 + f2 * 0.14;
    let region = solar_active_regions_fast(lon_rot + 0.05 * warp_x, lat - 0.04 * warp_y, flares);
    let hot = (s.base_hot + cells + region).clamp(0.05, 1.18);
    shade_solar_rgb(hot, core, gold, plasma)
}

#[inline(always)]
fn solar_active_regions_fast(wl: f32, wy: f32, flares: &[f32; 4]) -> f32 {
    const REGIONS: [(f32, f32, f32); 4] = [
        (0.35, -0.18, 1.0 / 0.115),
        (2.15, 0.22, 1.0 / 0.098),
        (-1.40, 0.28, 1.0 / 0.088),
        (-2.65, -0.26, 1.0 / 0.095),
    ];
    let mut delta = 0.0f32;
    for (idx, &(slon, slat, inv_sr)) in REGIONS.iter().enumerate() {
        let dl = wrap_pi(wl - slon) * inv_sr;
        let dy = (wy - slat) * inv_sr;
        let d2 = dl * dl + dy * dy;
        if d2 < 3.0 {
            if d2 < 0.92 {
                let u = 1.0 - d2 * (1.0 / 0.92);
                delta -= u * u * 0.58;
            } else {
                let p = 1.0 - (d2 - 0.92) * (1.0 / 2.08);
                delta += p * p * flares[idx];
            }
        }
    }
    delta
}

#[inline(always)]
fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) * (1.0 - k) + f32::from(b[0]) * k) as u8,
        (f32::from(a[1]) * (1.0 - k) + f32::from(b[1]) * k) as u8,
        (f32::from(a[2]) * (1.0 - k) + f32::from(b[2]) * k) as u8,
    ]
}

#[inline(always)]
fn wrap_pi(mut a: f32) -> f32 {
    const PI_F: f32 = std::f32::consts::PI;
    const TAU_F: f32 = std::f32::consts::TAU;
    a = (a + PI_F).rem_euclid(TAU_F) - PI_F;
    a
}

fn draw_coronal_loops_gpu(
    fb: &mut PixelFb,
    center: (f32, f32),
    rad: f32,
    phase: f64,
    core: [u8; 3],
    plasma: [u8; 3],
    gold: [u8; 3],
) {
    // 4 breathing, erupting magnetic prominence arches with animated plasma beads.
    for (idx, (base_deg, span_deg, lift)) in [
        (28.0f64, 32.0f64, 0.34f64),
        (134.0, 26.0, 0.26),
        (212.0, 38.0, 0.39),
        (312.0, 28.0, 0.29),
    ]
    .into_iter()
    .enumerate()
    {
        let fi = idx as f64;
        let breathe = 0.78 + 0.34 * (phase * 0.95 + fi * 1.65).sin();
        let surge = (phase * 0.65 + fi * 2.1).sin().max(0.0).powi(3);
        let center_a = base_deg.to_radians() + 0.14 * (phase * 0.38 + fi).sin();
        draw_single_loop_gpu(
            fb,
            center,
            rad,
            center_a,
            span_deg.to_radians(),
            lift * breathe * (1.0 + 0.28 * surge),
            phase,
            fi,
            surge as f32,
            core,
            plasma,
            gold,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_single_loop_gpu(
    fb: &mut PixelFb,
    center: (f32, f32),
    rad: f32,
    center_a: f64,
    span: f64,
    lift: f64,
    phase: f64,
    fi: f64,
    surge: f32,
    core: [u8; 3],
    plasma: [u8; 3],
    gold: [u8; 3],
) {
    for strand in 0..3 {
        let s_off = (strand as f64 - 1.0) * 0.055;
        let s_lift = lift * (0.76 + 0.22 * strand as f64);
        let half_span = span * (0.42 + 0.08 * strand as f64);
        let mut prev: Option<(f32, f32)> = None;
        for j in 0..=28 {
            let t = j as f64 / 28.0;
            let p = loop_point(
                center,
                rad,
                center_a + s_off,
                half_span,
                s_lift,
                t,
                phase,
                fi,
            );
            if let Some(last) = prev {
                let arch = (PI * t).sin();
                let mut col = mix_rgb(plasma, gold, (arch * 0.85) as f32);
                col = mix_rgb(col, core, surge * 0.55);
                let alpha = (0.16 + 0.46 * arch.powf(0.72) + f64::from(surge) * 0.22) as f32
                    * (0.78 - 0.14 * strand as f32);
                fb.line_aa(last, p, col, 0.95, 4.4, alpha.min(0.95), true);
            }
            prev = Some(p);
        }
    }
    // Two incandescent plasma beads racing continuously along the prominence arch.
    for b_idx in 0..2 {
        let bt = ((phase * 0.42 + fi * 0.37 + b_idx as f64 * 0.5) % 1.0).clamp(0.04, 0.96);
        let bp = loop_point(center, rad, center_a, span * 0.48, lift, bt, phase, fi);
        let env = (PI * bt).sin() as f32;
        fb.dot_glow(
            bp.0,
            bp.1,
            core,
            1.3 + surge,
            4.8 + surge * 2.5,
            0.88 * env,
            true,
        );
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn loop_point(
    center: (f32, f32),
    rad: f32,
    center_a: f64,
    half_span: f64,
    lift: f64,
    t: f64,
    phase: f64,
    fi: f64,
) -> (f32, f32) {
    let a = center_a - half_span + t * 2.0 * half_span;
    let arch = (PI * t).sin();
    let ripple = 1.0 + 0.16 * (TAU * t - phase * 1.35 + fi).sin();
    let d = f64::from(rad) * (0.97 + lift * arch * arch.sqrt() * ripple);
    (
        center.0 + (d * a.cos()) as f32,
        center.1 + (d * a.sin()) as f32,
    )
}

#[inline(always)]
fn shade_solar_rgb(hot: f32, core: [u8; 3], gold: [u8; 3], plasma: [u8; 3]) -> [u8; 3] {
    if hot > 0.78 {
        let t = ((hot - 0.78) / 0.37).clamp(0.0, 1.0);
        [
            (f32::from(gold[0]) * (1.0 - t) + f32::from(core[0]) * t) as u8,
            (f32::from(gold[1]) * (1.0 - t) + f32::from(core[1]) * t) as u8,
            (f32::from(gold[2]) * (1.0 - t) + f32::from(core[2]) * t) as u8,
        ]
    } else {
        let t = ((hot - 0.15) / 0.63).clamp(0.0, 1.0);
        [
            (f32::from(plasma[0]) * (1.0 - t) + f32::from(gold[0]) * t) as u8,
            (f32::from(plasma[1]) * (1.0 - t) + f32::from(gold[1]) * t) as u8,
            (f32::from(plasma[2]) * (1.0 - t) + f32::from(gold[2]) * t) as u8,
        ]
    }
}

fn render_solar_halfblock(
    buf: &mut Buffer,
    area: Rect,
    phase: f64,
    ascii: bool,
    reduced_color: bool,
) {
    let pal = theme::pal();
    let core = color_rgb(pal.text);
    let gold = color_rgb(pal.warn);
    let plasma = color_rgb(pal.alert);
    let bg = color_rgb(pal.panel);
    let (w, h) = (usize::from(area.width), usize::from(area.height) * 2);
    let (cx, cy) = ((w as f32 - 1.0) * 0.5, (h as f32 - 1.0) * 0.5);
    let rad = (cx * 0.78).min(cy * 0.78).max(2.0);
    let ph = phase as f32;
    braille::paint_half_blocks(
        buf,
        area,
        |x, y| {
            let nx = (x as f32 - cx) / rad;
            let ny = (y as f32 - cy) / rad;
            let r2 = nx * nx + ny * ny;
            if r2 > 1.38 {
                return None;
            }
            if r2 > 1.0 {
                let ang = ny.atan2(nx);
                let ray = 0.68 + 0.32 * (ang * 6.0 - ph * 0.7).sin();
                let t = ((1.38 - r2) / 0.38).clamp(0.0, 1.0);
                let k = t * t * 0.52 * ray;
                return Some([
                    (f32::from(bg[0]) + f32::from(plasma[0]) * k).min(255.0) as u8,
                    (f32::from(bg[1]) + f32::from(plasma[1]) * k).min(255.0) as u8,
                    (f32::from(bg[2]) + f32::from(plasma[2]) * k).min(255.0) as u8,
                ]);
            }
            let nz = (1.0 - r2).sqrt();
            let lon_rot = nx.atan2(nz) - ph * 0.45;
            let boil = (lon_rot * 6.5 + ph * 0.6).sin() * (ny * 8.0 - ph * 0.5).cos() * 0.22;
            let hot = (0.34 + 0.66 * nz.sqrt() + boil).clamp(0.15, 1.15);
            Some(shade_solar_rgb(hot, core, gold, plasma))
        },
        bg,
        ascii,
        reduced_color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_globe_preserves_sweep_under_map_across_themes() {
        for id in crate::palette::ThemeId::ALL {
            theme::with_palette(id.palette(), || {
                for step in [0, 10, 23, 39, 123] {
                    for offset in 0..3 {
                        check_globe_backdrop(step, offset);
                    }
                }
            });
        }
    }

    fn check_globe_backdrop(step: u64, offset: u64) {
        let (w, h) = (171, 137);
        let center = (w as f32 * 0.5, h as f32 * 0.5);
        let rad = h as f32 * 0.43;
        let phase = (step as f64 * 360.0 / 2400.0).to_radians();
        let sweep = (((step * 3 + offset) % 120) as f64 * TAU / 120.0) as f32;
        let pal = theme::pal();
        let rim = color_rgb(pal.primary);
        let mut actual = PixelFb::default();
        let mut expected = PixelFb::default();
        actual.resize_no_clear(w, h);
        globe_backdrop(&mut actual, center, rad, step, phase, sweep);
        expected.resize_fill_bg(w, h, color_rgb(pal.panel));
        bake_globe_reference(&mut expected, center, rad, color_rgb(pal.night_bg), rim);
        paint_globe_sweep_gpu(&mut expected, center, rad, rim, sweep);
        globe_graticule(center, rad, phase, |[x, y, u, v]| {
            expected.line_aa((x, y), (u, v), color_rgb(pal.grid), 0.45, 0.0, 0.42, false);
        });
        globe_coasts(center, rad, phase, |[x, y, u, v]| {
            expected.line_aa(
                (x, y),
                (u, v),
                color_rgb(pal.secondary),
                0.62,
                0.0,
                0.94,
                true,
            );
        });
        let mismatch = actual
            .rgba
            .iter()
            .zip(&expected.rgba)
            .position(|(a, b)| a != b);
        assert_eq!(mismatch, None, "step {step}, offset {offset}");
    }

    fn bake_globe_reference(
        fb: &mut PixelFb,
        center: (f32, f32),
        rad: f32,
        ocean: [u8; 3],
        rim: [u8; 3],
    ) {
        let (cx, cy) = center;
        let x0 = ((cx - rad - 1.0).floor().max(0.0) as usize) & !1;
        let x1 = ((cx + rad + 1.0).ceil() as usize).min(fb.w);
        let y0 = ((cy - rad - 1.0).floor().max(0.0) as usize) & !1;
        let y1 = ((cy + rad + 1.0).ceil() as usize).min(fb.h);
        let inv_r = rad.recip();
        for y in (y0..y1).step_by(2) {
            let ny = (cy - (y as f32 + 1.0)) * inv_r;
            let ny2 = ny * ny;
            if ny2 >= 1.0 {
                continue;
            }
            let by = y >> 1;
            for x in (x0..x1).step_by(2) {
                let nx = (x as f32 + 1.0 - cx) * inv_r;
                let r2 = nx * nx + ny2;
                if r2 >= 1.0 {
                    continue;
                }
                let nz = (1.0 - r2).sqrt();
                let f = 1.0 - nz;
                let fres = f * f * f.sqrt() * 0.56;
                let lit = if fres > bayer4(x >> 1, by) * 0.48 {
                    fres
                } else {
                    fres * 0.35
                };
                let k = 0.65 + 0.35 * nz;
                let col = [
                    (f32::from(ocean[0]) * k + f32::from(rim[0]) * lit).min(255.0) as u8,
                    (f32::from(ocean[1]) * k + f32::from(rim[1]) * lit).min(255.0) as u8,
                    (f32::from(ocean[2]) * k + f32::from(rim[2]) * lit).min(255.0) as u8,
                ];
                fb.set_block(x, y, 2, col);
            }
        }
    }

    #[test]
    fn globe_sphere_parallel_matches_serial_reference_bit_exactly() {
        for (w, h) in [(321usize, 181usize), (722, 240)] {
            let center = (w as f32 * 0.5, h as f32 * 0.5);
            let rad = (w.min(h) as f32 * 0.43).max(8.0);
            let mut actual = PixelFb::default();
            let mut expected = PixelFb::default();
            actual.resize_fill_bg(w, h, [4, 8, 12]);
            expected.resize_fill_bg(w, h, [4, 8, 12]);
            bake_globe_sphere(&mut actual, center, rad, [8, 20, 30], [120, 220, 180]);
            bake_globe_reference(&mut expected, center, rad, [8, 20, 30], [120, 220, 180]);
            assert_eq!(actual.rgba, expected.rgba, "{w}x{h}");
        }
    }

    fn paint_solar_reference(
        fb: &mut PixelFb,
        ph: f32,
        flares: &[f32; 4],
        core: [u8; 3],
        gold: [u8; 3],
        plasma: [u8; 3],
    ) {
        let mut lut = SolarLut::default();
        lut.ensure(fb.w, fb.h);
        for c in &lut.corona {
            let ray1 = 0.5 + 0.5 * fast_sin(c.ang7 - ph * 0.55);
            let ray2 = 0.5 + 0.5 * fast_cos(c.ang13 + ph * 0.82);
            let stream = 0.62 + 0.38 * (0.65 * ray1 + 0.35 * ray2);
            let energy = c.halo_e * stream;
            if energy > c.bayer_thr {
                let col = mix_rgb(plasma, gold, (c.halo_c + ray1 * 0.18).min(1.0));
                let a = (energy.min(0.92) * 256.0) as u32;
                fb.blend_block_u8(usize::from(c.x), usize::from(c.y), lut.step, col, a);
            }
        }
        for s in &lut.surf {
            let rgb = shade_solar_surf_px(*s, ph, flares, core, gold, plasma);
            fb.set_block(usize::from(s.x), usize::from(s.y), lut.step, rgb);
        }
    }

    #[test]
    fn solar_parallel_matches_serial_reference_bit_exactly() {
        for (w, h) in [(321usize, 181usize), (722, 240)] {
            let ph = 2.35;
            let flares: [f32; 4] = std::array::from_fn(|i| {
                0.24 + 0.18 * fast_sin(ph * 1.65 + i as f32 * 1.7).max(0.0)
            });
            let mut actual = PixelFb::default();
            let mut expected = PixelFb::default();
            actual.resize_fill_bg(w, h, [12, 5, 3]);
            expected.resize_fill_bg(w, h, [12, 5, 3]);
            paint_solar_field(
                &mut actual,
                ph,
                &flares,
                [250, 240, 210],
                [250, 160, 60],
                [230, 70, 50],
            );
            paint_solar_reference(
                &mut expected,
                ph,
                &flares,
                [250, 240, 210],
                [250, 160, 60],
                [230, 70, 50],
            );
            assert_eq!(actual.rgba, expected.rgba, "{w}x{h}");
        }
    }
}
