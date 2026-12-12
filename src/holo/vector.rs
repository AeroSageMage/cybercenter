//! Anti-aliased Gupta-Sproull vector lines, phosphor glow splats, rings, and HDR area fills.
use super::{BlendMode, HdrPx, HoloCanvas, ONE, color_to_hdr};
use ratatui::style::Color;
use std::sync::OnceLock;

/// 64-entry dual-lobe CRT phosphor kernel: crisp Gaussian core + subtle holographic halo.
pub(crate) fn beam_lut() -> &'static [u16; 64] {
    static LUT: OnceLock<[u16; 64]> = OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|i| {
            let d = i as f64 / 63.0;
            let core = (-3.4 * d * d).exp();
            let halo = 0.16 * (-0.95 * d * d).exp();
            let v = ((core + halo) / 1.16).clamp(0.0, 1.0);
            (v * f64::from(ONE)).round() as u16
        })
    })
}

#[inline(always)]
fn sample_beam(lut: &[u16; 64], dist_norm: f64, gain: f32) -> u16 {
    if dist_norm >= 1.0 {
        return 0;
    }
    let idx = (dist_norm * 63.0) as usize;
    let w = f32::from(lut[idx.min(63)]) * gain;
    (w as u32).min(u32::from(ONE)) as u16
}

/// Anti-aliased line in square virtual coords `(2W, 4H)`, resolving `Color` once.
pub fn line_aa(
    canvas: &mut HoloCanvas,
    a: (f64, f64),
    b: (f64, f64),
    color: Color,
    radius: f32,
    intensity: f32,
    mode: BlendMode,
) {
    line_aa_hdr(canvas, a, b, color_to_hdr(color), radius, intensity, mode);
}

/// Zero-TLS anti-aliased line taking pre-resolved `HdrPx` (for high-density coastlines/orbits).
pub fn line_aa_hdr(
    canvas: &mut HoloCanvas,
    a: (f64, f64),
    b: (f64, f64),
    src: HdrPx,
    radius: f32,
    intensity: f32,
    mode: BlendMode,
) {
    if canvas.area.is_empty() {
        return;
    }
    let (w, h) = (canvas.width(), canvas.height());
    let pad = f64::from(radius) + 2.0;
    if a.0.max(b.0) < -pad
        || a.1.max(b.1) < -pad
        || a.0.min(b.0) >= w + pad
        || a.1.min(b.1) >= h + pad
    {
        return;
    }
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-8 {
        dot_glow_hdr(canvas, a.0, a.1, src, radius, intensity, mode);
        return;
    }
    let lut = canvas.beam_lut;
    let (ax, ay) = (a.0, a.1 * 0.5);
    let (bx, by) = (b.0, b.1 * 0.5);
    let inv_len = len2.sqrt().recip();
    let (nx, ny) = (-dy * inv_len, dx * inv_len);
    let r_base = f64::from(radius.max(0.95));
    let rx_term = r_base * nx;
    let ry_term = r_base.max(2.05) * ny;
    let r_eff = (rx_term * rx_term + ry_term * ry_term).sqrt().max(r_base);
    let inv_rad = r_eff.recip();
    let norm_gain = (f64::from(intensity) * (r_base * inv_rad)) as f32;
    if (bx - ax).abs() >= (by - ay).abs() {
        trace_x_major(
            canvas,
            (ax, ay),
            (bx, by),
            (nx, ny),
            inv_rad,
            src,
            norm_gain,
            mode,
            lut,
        );
    } else {
        trace_y_major(
            canvas,
            (ax, ay),
            (bx, by),
            (nx, ny),
            inv_rad,
            src,
            norm_gain,
            mode,
            lut,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn trace_x_major(
    canvas: &mut HoloCanvas,
    a: (f64, f64),
    b: (f64, f64),
    n: (f64, f64),
    inv_rad: f64,
    src: HdrPx,
    intensity: f32,
    mode: BlendMode,
    lut: &[u16; 64],
) {
    let (p0, p1) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    let dx = (p1.0 - p0.0).max(1e-6);
    let slope = (p1.1 - p0.1) / dx;
    let x_start = p0.0.floor().max(0.0) as isize;
    let x_end = (p1.0.ceil() as isize).min(canvas.sub_w as isize - 1);
    let step_y = 2.0 * n.1;
    let sh = canvas.sub_h as isize;
    for xi in x_start..=x_end {
        let fx = xi as f64;
        let fy = p0.1 + (fx - p0.0) * slope;
        let yc = fy.round() as isize;
        let base_x = (fx - p0.0) * n.0;
        let mut signed = base_x + ((yc - 1) as f64 - p0.1) * step_y;
        for yi in (yc - 1)..=(yc + 1) {
            if yi >= 0 && yi < sh {
                let w = sample_beam(lut, signed.abs() * inv_rad, intensity);
                if w > 0 {
                    canvas.blend_sub(xi as usize, yi as usize, src, w, mode);
                }
            }
            signed += step_y;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn trace_y_major(
    canvas: &mut HoloCanvas,
    a: (f64, f64),
    b: (f64, f64),
    n: (f64, f64),
    inv_rad: f64,
    src: HdrPx,
    intensity: f32,
    mode: BlendMode,
    lut: &[u16; 64],
) {
    let (p0, p1) = if a.1 <= b.1 { (a, b) } else { (b, a) };
    let dy = (p1.1 - p0.1).max(1e-6);
    let slope = (p1.0 - p0.0) / dy;
    let y_start = p0.1.floor().max(0.0) as isize;
    let y_end = (p1.1.ceil() as isize).min(canvas.sub_h as isize - 1);
    let sw = canvas.sub_w as isize;
    for yi in y_start..=y_end {
        let fy = yi as f64;
        let fx = p0.0 + (fy - p0.1) * slope;
        let xc = fx.round() as isize;
        let base_y = (fy - p0.1) * 2.0 * n.1;
        let mut signed = ((xc - 2) as f64 - p0.0) * n.0 + base_y;
        for xi in (xc - 2)..=(xc + 2) {
            if xi >= 0 && xi < sw {
                let w = sample_beam(lut, signed.abs() * inv_rad, intensity);
                if w > 0 {
                    canvas.blend_sub(xi as usize, yi as usize, src, w, mode);
                }
            }
            signed += n.0;
        }
    }
}

/// Smooth radial phosphor dot/bloom splat in square virtual coords `(2W, 4H)`.
pub fn dot_glow(
    canvas: &mut HoloCanvas,
    x: f64,
    y: f64,
    color: Color,
    radius: f32,
    intensity: f32,
    mode: BlendMode,
) {
    dot_glow_hdr(canvas, x, y, color_to_hdr(color), radius, intensity, mode);
}

pub fn dot_glow_hdr(
    canvas: &mut HoloCanvas,
    x: f64,
    y: f64,
    src: HdrPx,
    radius: f32,
    intensity: f32,
    mode: BlendMode,
) {
    if canvas.area.is_empty() {
        return;
    }
    let lut = canvas.beam_lut;
    let r = f64::from(radius.max(0.6));
    let r2 = r * r;
    let inv_r = r.recip();
    let sy_center = y * 0.5;
    let x0 = (x - r).floor().max(0.0) as isize;
    let x1 = ((x + r).ceil() as isize).min(canvas.sub_w as isize - 1);
    let y0 = (sy_center - r * 0.5).floor().max(0.0) as isize;
    let y1 = ((sy_center + r * 0.5).ceil() as isize).min(canvas.sub_h as isize - 1);
    for yi in y0..=y1 {
        let dy = (yi as f64 - sy_center) * 2.0;
        let dy2 = dy * dy;
        for xi in x0..=x1 {
            let dx = xi as f64 - x;
            let d2 = dx * dx + dy2;
            if d2 >= r2 {
                continue;
            }
            let w = sample_beam(lut, d2.sqrt() * inv_r, intensity);
            if w > 0 {
                canvas.blend_sub(xi as usize, yi as usize, src, w, mode);
            }
        }
    }
}

/// Crisp single-subpixel splat in square virtual coords `(2W, 4H)`.
pub fn dot_exact(
    canvas: &mut HoloCanvas,
    x: f64,
    y: f64,
    color: Color,
    alpha: u16,
    mode: BlendMode,
) {
    dot_exact_hdr(canvas, x, y, color_to_hdr(color), alpha, mode);
}

#[inline(always)]
pub fn dot_exact_hdr(
    canvas: &mut HoloCanvas,
    x: f64,
    y: f64,
    src: HdrPx,
    alpha: u16,
    mode: BlendMode,
) {
    let sx = x.round() as isize;
    let sy = (y * 0.5).round() as isize;
    if sx < 0 || sy < 0 || sx >= canvas.sub_w as isize || sy >= canvas.sub_h as isize {
        return;
    }
    canvas.blend_sub(sx as usize, sy as usize, src, alpha, mode);
}

/// Signed-distance anti-aliased circle/ring in square virtual coords `(2W, 4H)`.
pub fn ring_aa(
    canvas: &mut HoloCanvas,
    center: (f64, f64),
    radius: f64,
    color: Color,
    thickness: f32,
    intensity: f32,
    mode: BlendMode,
) {
    let (cx, cy) = center;
    if canvas.area.is_empty() || radius <= 0.5 {
        return;
    }
    let lut = canvas.beam_lut;
    let src = color_to_hdr(color);
    let pad = f64::from(thickness.max(0.9));
    let inv_t = 1.0 / pad;
    let r_out = radius + pad;
    let r_in = (radius - pad).max(0.0);
    let sy_c = cy * 0.5;
    let x0 = (cx - r_out).floor().max(0.0) as isize;
    let x1 = ((cx + r_out).ceil() as isize).min(canvas.sub_w as isize - 1);
    let y0 = (sy_c - r_out * 0.5).floor().max(0.0) as isize;
    let y1 = ((sy_c + r_out * 0.5).ceil() as isize).min(canvas.sub_h as isize - 1);
    let r_out2 = r_out * r_out;
    let r_in2 = r_in * r_in;
    for yi in y0..=y1 {
        let dy = (yi as f64 - sy_c) * 2.0;
        let dy2 = dy * dy;
        for xi in x0..=x1 {
            let dx = xi as f64 - cx;
            let d2 = dx * dx + dy2;
            if d2 > r_out2 || d2 < r_in2 {
                continue;
            }
            let dist = (d2.sqrt() - radius).abs() * inv_t;
            let w = sample_beam(lut, dist, intensity);
            if w > 0 {
                canvas.blend_sub(xi as usize, yi as usize, src, w, mode);
            }
        }
    }
}

/// Smooth vertical HDR translucent gradient fill under a curve segment toward `baseline_y`.
pub fn area_fill_vertical(
    canvas: &mut HoloCanvas,
    a: (f64, f64),
    b: (f64, f64),
    baseline_y: f64,
    color: Color,
    top_alpha: f32,
) {
    area_fill_vertical_hdr(canvas, a, b, baseline_y, color_to_hdr(color), top_alpha);
}

/// Zero-TLS vertical HDR gradient fill taking pre-resolved `HdrPx`.
pub fn area_fill_vertical_hdr(
    canvas: &mut HoloCanvas,
    a: (f64, f64),
    b: (f64, f64),
    baseline_y: f64,
    src: HdrPx,
    top_alpha: f32,
) {
    let dx = b.0 - a.0;
    if canvas.area.is_empty() || dx.abs() < 1e-4 {
        return;
    }
    let (p0, p1) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    let span_x = (p1.0 - p0.0).max(1e-6);
    let base_sy = (baseline_y * 0.5).clamp(0.0, canvas.sub_h.saturating_sub(1) as f64);
    let x0 = p0.0.ceil().max(0.0) as usize;
    let x1 = (p1.0.floor().max(0.0) as usize).min(canvas.sub_w.saturating_sub(1));
    for sx in x0..=x1 {
        let t = ((sx as f64 - p0.0) / span_x).clamp(0.0, 1.0);
        let curve_sy =
            ((p0.1 + (p1.1 - p0.1) * t) * 0.5).clamp(0.0, canvas.sub_h.saturating_sub(1) as f64);
        fill_column(canvas, sx, curve_sy, base_sy, src, top_alpha);
    }
}

fn fill_column(
    canvas: &mut HoloCanvas,
    sx: usize,
    curve_sy: f64,
    base_sy: f64,
    src: HdrPx,
    top_alpha: f32,
) {
    let lo = curve_sy.min(base_sy).ceil() as usize;
    let hi = curve_sy.max(base_sy).floor() as usize;
    let height = (base_sy - curve_sy).abs().max(1.0);
    for sy in lo..=hi.min(canvas.sub_h.saturating_sub(1)) {
        let frac = 1.0 - ((sy as f64 - curve_sy).abs() / height).clamp(0.0, 1.0);
        let alpha = (frac * frac * f64::from(top_alpha) * f64::from(ONE)) as u16;
        if alpha > 24 {
            canvas.blend_sub(sx, sy, src, alpha, BlendMode::AlphaOver);
        }
    }
}

/// Subtle tactical dashed gridline in square virtual coordinates `(2W, 4H)`.
pub fn grid_hline(canvas: &mut HoloCanvas, y: f64, color: Color, step: usize, alpha: u16) {
    let sy = (y * 0.5).round() as isize;
    if sy < 0 || sy >= canvas.sub_h as isize {
        return;
    }
    let src = color_to_hdr(color);
    for sx in (0..canvas.sub_w).step_by(step.max(1)) {
        canvas.blend_sub(sx, sy as usize, src, alpha, BlendMode::AlphaOver);
    }
}

pub fn grid_vline(canvas: &mut HoloCanvas, x: f64, color: Color, step: usize, alpha: u16) {
    let sx = x.round() as isize;
    if sx < 0 || sx >= canvas.sub_w as isize {
        return;
    }
    let src = color_to_hdr(color);
    for sy in (0..canvas.sub_h).step_by(step.max(1)) {
        canvas.blend_sub(sx as usize, sy, src, alpha, BlendMode::AlphaOver);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        holo::{PresentMode, encode, with_canvas},
        theme,
    };
    use ratatui::{buffer::Buffer, layout::Rect};

    #[test]
    fn rotating_aa_line_conserves_integrated_luminance_without_shimmer() {
        let area = Rect::new(0, 0, 48, 20);
        let mut lumas = Vec::new();
        for step in 0..24 {
            let mut buf = Buffer::empty(area);
            let angle = f64::from(step) * 0.13;
            let (s, c) = angle.sin_cos();
            let (cx, cy, r) = (48.0, 40.0, 28.0);
            with_canvas(area, &mut buf, PresentMode::HdrQuadrant, |canvas| {
                line_aa(
                    canvas,
                    (cx - c * r, cy - s * r),
                    (cx + c * r, cy + s * r),
                    theme::MINT,
                    1.35,
                    1.0,
                    BlendMode::Additive,
                );
                let total: u64 = canvas
                    .px
                    .iter()
                    .map(|p| u64::from(p.r) + u64::from(p.g) + u64::from(p.b))
                    .sum();
                lumas.push(total);
            });
        }
        let min = *lumas.iter().min().unwrap() as f64;
        let max = *lumas.iter().max().unwrap() as f64;
        assert!(
            (max - min) / max < 0.08,
            "excessive rotational shimmer: min={min} max={max}"
        );
    }

    #[test]
    fn crossing_lines_do_not_bleed_into_adjacent_non_intersecting_cells() {
        let area = Rect::new(0, 0, 32, 14);
        let mut buf = Buffer::empty(area);
        with_canvas(area, &mut buf, PresentMode::HdrQuadrant, |canvas| {
            line_aa(
                canvas,
                (4.0, 28.0),
                (60.0, 28.0),
                theme::TEAL,
                1.0,
                1.0,
                BlendMode::AlphaOver,
            );
            line_aa(
                canvas,
                (32.0, 4.0),
                (32.0, 52.0),
                theme::CORAL,
                1.0,
                1.0,
                BlendMode::AlphaOver,
            );
        });
        // Far from intersection on the horizontal TEAL line must stay TEAL (no CORAL bleed!)
        let cell = &buf[(4, 7)];
        if let Color::Rgb(r, g, b) = cell.fg {
            assert!(g > r && b > r, "expected teal, got rgb({r},{g},{b})");
            let _ = encode::luma([r, g, b]);
        }
    }
}
