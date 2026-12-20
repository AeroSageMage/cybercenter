//! Native HiDPI RGBA32 pixel framebuffer and razor-sharp SDF / vector primitives.
//! Core strokes stay 1.0-1.35 physical pixels wide with subtle low-alpha glow:
//! razor-crisp edges, zero color bleed, zero rotational shimmer.
#[path = "simd_fb.rs"]
mod simd_fb;

use super::{
    cache::{self, BackdropKey},
    pool,
};
use crate::theme;
use ratatui::style::Color;

/// Maximum per-pane pixel dimensions (1:1 physical pixels on 1080p/1440p; fast cap on 4K).
pub const MAX_FB_W: u32 = 1440;
pub const MAX_FB_H: u32 = 900;

/// Linear RGB tint in `[0.0, 1.0]` for sharp vector/shader operations.
#[derive(Clone, Copy, Debug, Default)]
pub struct RgbF {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl RgbF {
    #[inline(always)]
    pub const fn new(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b }
    }

    #[inline(always)]
    pub fn from_rgb(rgb: [u8; 3]) -> Self {
        Self {
            r: f32::from(rgb[0]) * (1.0 / 255.0),
            g: f32::from(rgb[1]) * (1.0 / 255.0),
            b: f32::from(rgb[2]) * (1.0 / 255.0),
        }
    }

    #[inline(always)]
    pub fn from_color(color: Color) -> Self {
        Self::from_rgb(super::resolve_rgb(color))
    }

    #[inline(always)]
    pub fn to_u8(self) -> [u8; 3] {
        [
            (self.r.clamp(0.0, 1.0) * 255.0) as u8,
            (self.g.clamp(0.0, 1.0) * 255.0) as u8,
            (self.b.clamp(0.0, 1.0) * 255.0) as u8,
        ]
    }
}

/// Reusable native-DPI RGBA8888 pixel framebuffer with L2-resident half-res depth buffer.
#[derive(Default)]
pub struct PixelFb {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    pub zbuf: Vec<f32>,
    pub zbuf_w: usize,
    pub zbuf_h: usize,
    pub zbuf_used: bool,
}

#[derive(Clone, Copy)]
struct FillColumn {
    x: usize,
    cy: f32,
    inv_h: f32,
    lo: usize,
    hi: usize,
}

#[inline(always)]
pub(crate) fn blend_px_over(px: &mut [u8; 4], rgb: [u8; 3], a: u32) {
    simd_fb::blend::<false>(px, rgb, a.min(256));
}

/// Additive phosphor energy in 1/256 units, up to 4x. The laser blend
/// (simd_fb::blend::<true>) instead takes a maximum after interpolation.
#[inline(always)]
pub(crate) fn blend_px_add(px: &mut [u8; 4], rgb: [u8; 3], a: u32) {
    let r = u32::from(px[0]) + ((u32::from(rgb[0]) * a) >> 8);
    let g = u32::from(px[1]) + ((u32::from(rgb[1]) * a) >> 8);
    let b = u32::from(px[2]) + ((u32::from(rgb[2]) * a) >> 8);
    let peak = r.max(g).max(b);
    let overflow = (peak.saturating_sub(255) * 107) >> 8;
    px[0] = (r + overflow).min(255) as u8;
    px[1] = (g + overflow).min(255) as u8;
    px[2] = (b + overflow).min(255) as u8;
    px[3] = 255;
}

#[inline(always)]
pub(crate) fn blend_px_glow(px: &mut [u8; 4], rgb: [u8; 3], energy: f32) {
    if energy <= 0.002 {
        return;
    }
    blend_px_add(px, rgb, (energy.clamp(0.0, 4.0) * 256.0) as u32);
}

/// Blend a clipped square starting at x on the first row of the slice.
#[inline]
pub(crate) fn blend_block_rows(
    rows: &mut [u8],
    stride: usize,
    x: usize,
    size: usize,
    rgb: [u8; 3],
    a: u32,
) {
    if x >= stride / 4 || a == 0 {
        return;
    }
    let end = (x + size).min(stride / 4);
    for row in rows.chunks_exact_mut(stride).take(size) {
        for px in row[x * 4..end * 4].as_chunks_mut::<4>().0 {
            blend_px_over(px, rgb, a);
        }
    }
}

impl PixelFb {
    /// Resizes `rgba` without clearing (for full-frame shaders or cached-backdrop copies).
    pub fn resize_no_clear(&mut self, w: usize, h: usize) {
        self.w = w.min(MAX_FB_W as usize);
        self.h = h.min(MAX_FB_H as usize);
        self.zbuf_used = false;
        let bytes = self.w * self.h * 4;
        if self.rgba.len() != bytes {
            self.rgba.resize(bytes, 255);
        }
    }

    pub fn resize_clear(&mut self, w: usize, h: usize) {
        self.w = w.min(MAX_FB_W as usize);
        self.h = h.min(MAX_FB_H as usize);
        self.zbuf_used = false;
        let bytes = self.w * self.h * 4;
        self.rgba.resize(bytes, 0);
        self.rgba[..bytes].fill(0);
    }

    /// Single-pass tiled background clear (eliminates double-touching the framebuffer).
    pub fn resize_fill_bg(&mut self, w: usize, h: usize, rgb: [u8; 3]) {
        self.w = w.min(MAX_FB_W as usize);
        self.h = h.min(MAX_FB_H as usize);
        self.zbuf_used = false;
        let bytes = self.w * self.h * 4;
        if self.rgba.len() != bytes {
            self.rgba.resize(bytes, 255);
        }
        let mut tile = [0u8; 256];
        for px in tile.as_chunks_mut::<4>().0 {
            *px = [rgb[0], rgb[1], rgb[2], 255];
        }
        let (chunks, rem) = self.rgba[..bytes].as_chunks_mut::<256>();
        for c in chunks {
            *c = tile;
        }
        rem.copy_from_slice(&tile[..rem.len()]);
    }

    pub fn fill_bg(&mut self, rgb: [u8; 3]) {
        let (w, h) = (self.w, self.h);
        self.resize_fill_bg(w, h, rgb);
    }

    /// Writes a crisp `size x size` pixel block (hacker micro-pixelation primitive).
    #[inline(always)]
    pub fn set_block(&mut self, x0: usize, y0: usize, size: usize, rgb: [u8; 3]) {
        let y1 = (y0 + size).min(self.h);
        let x1 = (x0 + size).min(self.w);
        for y in y0..y1 {
            let row = y * self.w * 4;
            for x in x0..x1 {
                let i = row + x * 4;
                self.rgba[i] = rgb[0];
                self.rgba[i + 1] = rgb[1];
                self.rgba[i + 2] = rgb[2];
                self.rgba[i + 3] = 255;
            }
        }
    }

    /// Blends a crisp `size x size` pixel block with fixed-point Porter-Duff over.
    #[inline(always)]
    pub fn blend_block(&mut self, x0: usize, y0: usize, size: usize, rgb: [u8; 3], alpha: f32) {
        let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if a == 0 {
            return;
        }
        self.blend_block_u8(x0, y0, size, rgb, a);
    }

    #[inline(always)]
    pub fn blend_block_u8(&mut self, x0: usize, y0: usize, size: usize, rgb: [u8; 3], a: u32) {
        let y1 = (y0 + size).min(self.h);
        let x1 = (x0 + size).min(self.w);
        if x0 >= x1 || y0 >= y1 || a == 0 {
            return;
        }
        let stride = self.w * 4;
        for y in y0..y1 {
            let row = y * stride;
            simd_fb::blend_span_over(&mut self.rgba[row + x0 * 4..row + x1 * 4], rgb, a);
        }
    }

    /// Present pairs of RGB rows at the area's origin, clipping to both surfaces.
    pub fn present_halfblock(
        &self,
        buf: &mut ratatui::buffer::Buffer,
        area: ratatui::layout::Rect,
    ) {
        let clip = area.intersection(buf.area);
        if clip.is_empty() || self.w == 0 {
            return;
        }
        let x0 = usize::from(clip.x - area.x).min(self.w);
        let y0 = usize::from(clip.y - area.y);
        let width = usize::from(clip.width).min(self.w - x0);
        let pixels = self.rgba.as_chunks::<4>().0;
        let rows = pixels
            .chunks_exact(2 * self.w)
            .skip(y0)
            .take(usize::from(clip.height));
        for (y, pair) in rows.enumerate() {
            let (upper, lower) = pair.split_at(self.w);
            let dst = (usize::from(clip.y - buf.area.y) + y) * usize::from(buf.area.width)
                + usize::from(clip.x - buf.area.x);
            for (cell, (t, b)) in buf.content[dst..dst + width]
                .iter_mut()
                .zip(upper[x0..].iter().zip(&lower[x0..]))
            {
                cell.set_symbol("▀")
                    .set_fg(Color::Rgb(t[0], t[1], t[2]))
                    .set_bg(Color::Rgb(b[0], b[1], b[2]));
            }
        }
    }

    #[inline]
    pub(crate) fn blip_visible(&self, x: isize, y: isize, rad: isize) -> bool {
        // Include the two glints, one pixel beyond the horizontal tips.
        (-rad - 1..self.w as isize + rad + 1).contains(&x)
            && (-rad..self.h as isize + rad).contains(&y)
    }

    /// Crisp pixel-art diamond/square target blip with bright core and 1px chromatic glint.
    pub fn pixel_blip(&mut self, cx: f32, cy: f32, rgb: [u8; 3], core: [u8; 3], rad: isize) {
        let icx = cx.round() as isize;
        let icy = cy.round() as isize;
        if self.blip_visible(icx, icy, rad) {
            self.stamp_blip(icx, icy, rgb, core, rad);
        }
    }

    #[inline]
    pub(crate) fn stamp_blip(
        &mut self,
        icx: isize,
        icy: isize,
        rgb: [u8; 3],
        core: [u8; 3],
        rad: isize,
    ) {
        for dy in -rad..=rad {
            let Some(uy) = usize::try_from(icy + dy).ok().filter(|&y| y < self.h) else {
                continue;
            };
            let span = rad - dy.abs();
            for dx in -span..=span {
                if let Ok(ux) = usize::try_from(icx + dx) {
                    let col = if dx.abs() + dy.abs() <= 1 { core } else { rgb };
                    self.set_px(ux, uy, col[0], col[1], col[2], 255);
                }
            }
        }
        self.blip_glints(icx, icy, rgb, rad);
    }

    #[inline]
    pub(crate) fn blip_glints(&mut self, icx: isize, icy: isize, rgb: [u8; 3], rad: isize) {
        if let Ok(uy) = usize::try_from(icy) {
            for s in [-1isize, 1] {
                if let Ok(ux) = usize::try_from(icx + s * (rad + 1)) {
                    self.blend_add(ux, uy, rgb, 0.55);
                }
            }
        }
    }

    /// Exact sub-pixel centered Gundam/hacker tactical targeting reticle (`0.00 px` center error).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_target_reticle(
        &mut self,
        cx: f32,
        cy: f32,
        rgb: [u8; 3],
        accent: [u8; 3],
        gap: f32,
        locked: bool,
    ) {
        let arm = (gap * 0.48).clamp(5.0, 14.0);
        let ext = gap + arm + 5.0;
        let inner = (gap * 0.42).max(4.0);
        // 4 crisp segmented crosshair hairs with open center aperture.
        for (dx, dy) in [(-1.0f32, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            self.line_aa(
                (cx + dx * inner, cy + dy * inner),
                (cx + dx * ext, cy + dy * ext),
                rgb,
                0.55,
                0.8,
                if locked { 0.92 } else { 0.68 },
                true,
            );
        }
        // 4 crisp pixel-art corner brackets around (cx, cy).
        let bcol = if locked { accent } else { rgb };
        for sx in [-1.0f32, 1.0] {
            for sy in [-1.0f32, 1.0] {
                let corner = (cx + sx * gap, cy + sy * gap);
                self.line_aa(
                    corner,
                    (corner.0 - sx * arm, corner.1),
                    bcol,
                    0.65,
                    0.9,
                    0.96,
                    true,
                );
                self.line_aa(
                    corner,
                    (corner.0, corner.1 - sy * arm),
                    bcol,
                    0.65,
                    0.9,
                    0.96,
                    true,
                );
            }
        }
        // Crisp 1px hollow target center diamond when locked.
        if locked {
            let d = 3.5f32;
            let pts = [(cx, cy - d), (cx + d, cy), (cx, cy + d), (cx - d, cy)];
            for k in 0..4 {
                self.line_aa(pts[k], pts[(k + 1) & 3], accent, 0.5, 0.0, 0.85, true);
            }
        }
    }

    /// Subtle corner HUD brackets and edge telemetry tick rulers along viewport edges.
    pub fn draw_hud_ticks(&mut self, edge: [u8; 3]) {
        if self.w < 64 || self.h < 40 {
            return;
        }
        let len = 8usize;
        for (cx, cy, dx, dy) in [
            (2usize, 2usize, 1isize, 1isize),
            (self.w - 3, 2, -1, 1),
            (2, self.h - 3, 1, -1),
            (self.w - 3, self.h - 3, -1, -1),
        ] {
            for k in 0..len {
                let x = (cx as isize + dx * k as isize) as usize;
                let y = (cy as isize + dy * k as isize) as usize;
                self.blend_over(x, cy, edge, 0.55);
                self.blend_over(cx, y, edge, 0.55);
            }
        }
        let step = (self.w / 16).clamp(24, 72);
        for x in (step..self.w.saturating_sub(step / 2)).step_by(step) {
            for y in 0..3 {
                self.blend_over(x, y, edge, 0.30);
            }
        }
    }

    pub fn clear_zbuf(&mut self) {
        self.zbuf_used = true;
        self.zbuf_w = self.w.div_ceil(2);
        self.zbuf_h = self.h.div_ceil(2);
        let n = self.zbuf_w * self.zbuf_h;
        self.zbuf.resize(n, f32::NEG_INFINITY);
        self.zbuf[..n].fill(f32::NEG_INFINITY);
    }

    #[inline(always)]
    pub fn z_at(&self, x: usize, y: usize) -> f32 {
        self.zbuf[(y >> 1) * self.zbuf_w + (x >> 1)]
    }

    #[inline(always)]
    pub fn z_update(&mut self, x: usize, y: usize, z: f32) -> bool {
        let idx = (y >> 1) * self.zbuf_w + (x >> 1);
        if z > self.zbuf[idx] {
            self.zbuf[idx] = z;
            true
        } else {
            false
        }
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    #[inline(always)]
    pub fn set_px(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8, a: u8) {
        if x >= self.w || y >= self.h {
            return;
        }
        let i = (y * self.w + x) * 4;
        self.rgba[i] = r;
        self.rgba[i + 1] = g;
        self.rgba[i + 2] = b;
        self.rgba[i + 3] = a;
    }

    /// Fixed-point Porter-Duff alpha-over (`a` in `0..=256`, zero per-pixel float math).
    #[inline(always)]
    pub fn blend_over_u8(&mut self, x: usize, y: usize, rgb: [u8; 3], a: u32) {
        if x >= self.w || y >= self.h {
            return;
        }
        let px = &mut self.rgba.as_chunks_mut::<4>().0[y * self.w + x];
        blend_px_over(px, rgb, a);
    }

    /// Standard Porter-Duff alpha-over blend onto opaque panel buffer (output alpha stays 255).
    #[inline(always)]
    pub fn blend_over(&mut self, x: usize, y: usize, rgb: [u8; 3], alpha: f32) {
        let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if a > 0 {
            self.blend_over_u8(x, y, rgb, a);
        }
    }

    /// Luminous additive phosphor blend with soft white-hot highlight bloom above 1.0.
    #[inline(always)]
    pub fn blend_add(&mut self, x: usize, y: usize, rgb: [u8; 3], energy: f32) {
        if x < self.w && y < self.h {
            let px = &mut self.rgba.as_chunks_mut::<4>().0[y * self.w + x];
            blend_px_glow(px, rgb, energy);
        }
    }

    /// Razor-sharp anti-aliased line segment (analytical distance to segment, 1px crisp core + optional subtle glow).
    #[allow(clippy::too_many_arguments)]
    pub fn line_aa(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        rgb: [u8; 3],
        half_width: f32,
        glow_radius: f32,
        alpha: f32,
        additive: bool,
    ) {
        line_aa_stripe(
            &mut self.rgba,
            self.w,
            self.h,
            0,
            a,
            b,
            rgb,
            half_width,
            glow_radius,
            alpha,
            additive,
        );
    }

    /// Razor-sharp depth-tested 3D anti-aliased line (incremental Z + half-res L2 zbuf, 3x faster).
    #[allow(clippy::too_many_arguments)]
    pub fn line_aa_z(
        &mut self,
        a: (f32, f32, f32),
        b: (f32, f32, f32),
        rgb: [u8; 3],
        half_width: f32,
        alpha: f32,
        z_bias: f32,
        back_alpha: f32,
    ) {
        line_aa_z_stripe(
            &mut self.rgba,
            self.w,
            0,
            &self.zbuf,
            self.zbuf_w,
            a,
            b,
            rgb,
            half_width,
            alpha,
            z_bias,
            back_alpha,
        );
    }

    /// Crisp circular glowing beacon / star / node with sharp core + controlled radial halo.
    #[allow(clippy::too_many_arguments)]
    pub fn dot_glow(
        &mut self,
        cx: f32,
        cy: f32,
        rgb: [u8; 3],
        core_r: f32,
        glow_r: f32,
        alpha: f32,
        additive: bool,
    ) {
        LineStripe::new(&mut self.rgba, self.w, 0)
            .dot_glow(cx, cy, rgb, core_r, glow_r, alpha, additive);
    }
}

#[inline]
pub(super) fn line_bounds(
    a: (f32, f32),
    b: (f32, f32),
    pad: f32,
    w: usize,
    h: usize,
) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let x0 = (a.0.min(b.0) - pad).floor() as usize;
    let x1 = ((a.0.max(b.0) + pad).ceil() as usize).min(w);
    let y0 = (a.1.min(b.1) - pad).floor() as usize;
    let y1 = ((a.1.max(b.1) + pad).ceil() as usize).min(h);
    (x0 < x1 && y0 < y1).then_some((x0..x1, y0..y1))
}

/// Keep endpoints and the classification box in full-frame coordinates.
/// Clipping the box to the stripe would change the short-line distance rule.
#[allow(clippy::too_many_arguments)]
pub(crate) fn line_aa_stripe(
    stripe: &mut [u8],
    w: usize,
    h: usize,
    y_off: usize,
    a: (f32, f32),
    b: (f32, f32),
    rgb: [u8; 3],
    half_width: f32,
    glow_radius: f32,
    alpha: f32,
    additive: bool,
) {
    let Some((xs, ys)) = line_bounds(a, b, half_width + glow_radius + 1.5, w, h) else {
        return;
    };
    let mut image = LineStripe::new(stripe, w, y_off);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-4 {
        image.dot_glow(
            a.0,
            a.1,
            rgb,
            half_width + 0.4,
            glow_radius,
            alpha,
            additive,
        );
        return;
    }
    if glow_radius <= 0.1 && half_width <= 0.65 {
        image.line_hairline(a, b, rgb, alpha, additive);
        return;
    }
    let area = xs.len() * ys.len();
    if area > 24 {
        let band = LineBand::new(a, b, len2, half_width, glow_radius, alpha, area <= 256);
        image.line_aa_banded(&band, rgb, additive);
        return;
    }
    let inv_len2 = len2.recip();
    let max_d = half_width + glow_radius + 1.0;
    let max_d2 = max_d * max_d;
    for y in ys.start.max(y_off)..ys.end.min(image.y_end) {
        let py = y as f32 + 0.5;
        for x in xs.clone() {
            let px = x as f32 + 0.5;
            let t = (((px - a.0) * dx + (py - a.1) * dy) * inv_len2).clamp(0.0, 1.0);
            let ex = px - (a.0 + dx * t);
            let ey = py - (a.1 + dy * t);
            let d2 = ex * ex + ey * ey;
            if d2 < max_d2 {
                let w = stroke_weight(d2.sqrt(), half_width, glow_radius) * alpha;
                let gain = (w.clamp(0.0, 1.0) * 256.0) as u32;
                let px = &mut image.rgba.as_chunks_mut::<4>().0[(y - y_off) * image.w + x];
                if additive {
                    simd_fb::blend::<true>(px, rgb, gain);
                } else {
                    blend_px_over(px, rgb, gain);
                }
            }
        }
    }
}

/// The first half-resolution depth row corresponds to full-frame row y_off / 2.
#[allow(clippy::too_many_arguments)]
pub(crate) fn line_aa_z_stripe(
    stripe: &mut [u8],
    w: usize,
    y_off: usize,
    zbuf: &[f32],
    zbuf_w: usize,
    a: (f32, f32, f32),
    b: (f32, f32, f32),
    rgb: [u8; 3],
    half_width: f32,
    alpha: f32,
    z_bias: f32,
    back_alpha: f32,
) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-4 {
        return;
    }
    let mut image = LineStripe::new(stripe, w, y_off);
    let inv_len = len2.sqrt().recip();
    let n = (-dy * inv_len, dx * inv_len);
    let reach = (half_width + 0.65).ceil().max(1.0) as isize;
    let a_front = alpha.clamp(0.0, 1.0) * 256.0;
    let a_back = back_alpha.clamp(0.0, 1.0) * 256.0;
    if dx.abs() >= dy.abs() {
        image.line_aa_z_x(
            zbuf, zbuf_w, a, b, n, reach, rgb, half_width, a_front, a_back, z_bias,
        );
    } else {
        image.line_aa_z_y(
            zbuf, zbuf_w, a, b, n, reach, rgb, half_width, a_front, a_back, z_bias,
        );
    }
}

// Start at the full-frame clip and replay any skipped increments. Computing
// the dot product at the stripe edge instead can change the last coverage bit.
#[inline]
fn stripe_distance(fx: f32, a: (f32, f32), n: (f32, f32), first: isize, y0: isize) -> f32 {
    let mut d = (fx - a.0) * n.0 + (first as f32 + 0.5 - a.1) * n.1;
    for _ in first..y0 {
        d += n.1;
    }
    d
}

struct LineStripe<'a> {
    rgba: &'a mut [u8],
    w: usize,
    y_off: usize,
    y_end: usize,
}

impl<'a> LineStripe<'a> {
    #[inline]
    fn new(rgba: &'a mut [u8], w: usize, y_off: usize) -> Self {
        let y_end = y_off + rgba.len().checked_div(w * 4).unwrap_or(0);
        Self {
            rgba,
            w,
            y_off,
            y_end,
        }
    }

    /// Zero-sqrt Xiaolin-Wu hairline rasterizer (2 pixels/step, 4-6x faster for coastlines & grids).
    fn line_hairline(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        rgb: [u8; 3],
        alpha: f32,
        additive: bool,
    ) {
        let a_base = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if a_base == 0 {
            return;
        }
        match ((b.0 - a.0).abs() >= (b.1 - a.1).abs(), additive) {
            (true, true) => self.line_hairline_x::<true>(a, b, rgb, a_base),
            (true, false) => self.line_hairline_x::<false>(a, b, rgb, a_base),
            (false, true) => self.line_hairline_y::<true>(a, b, rgb, a_base),
            (false, false) => self.line_hairline_y::<false>(a, b, rgb, a_base),
        }
    }

    fn line_hairline_x<const ADD: bool>(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        rgb: [u8; 3],
        a_base: u32,
    ) {
        let (p0, p1) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let slope = (p1.1 - p0.1) / (p1.0 - p0.0).max(1e-5);
        let xs = p0.0.floor().max(0.0) as usize;
        let xe = (p1.0.ceil().max(0.0) as usize).min(self.w.saturating_sub(1));
        let pixels = self.rgba.as_chunks_mut::<4>().0;
        let y_at = |x: usize| p0.1 + (x as f32 + 0.5 - p0.0) * slope - 0.5;
        // The affine y is monotone. Both Wu samples must fit at each end.
        let inside = self.y_off as f32..self.y_end as f32 - 1.0;
        if inside.contains(&y_at(xs)) && inside.contains(&y_at(xe)) {
            for x in xs..=xe {
                let y = y_at(x);
                let yi = y as usize;
                let frac = ((y - yi as f32) * 256.0) as u32;
                let i = (yi - self.y_off) * self.w + x;
                simd_fb::blend::<ADD>(&mut pixels[i], rgb, ((256 - frac) * a_base) >> 8);
                simd_fb::blend::<ADD>(&mut pixels[i + self.w], rgb, (frac * a_base) >> 8);
            }
            return;
        }
        for x in xs..=xe {
            let y = y_at(x);
            let yi = y.floor() as isize;
            let frac = ((y - yi as f32) * 256.0) as u32;
            if (self.y_off..self.y_end).contains(&(yi as usize)) {
                let i = (yi as usize - self.y_off) * self.w + x;
                simd_fb::blend::<ADD>(&mut pixels[i], rgb, ((256 - frac) * a_base) >> 8);
            }
            if (self.y_off..self.y_end).contains(&((yi + 1) as usize)) {
                let i = ((yi + 1) as usize - self.y_off) * self.w + x;
                simd_fb::blend::<ADD>(&mut pixels[i], rgb, (frac * a_base) >> 8);
            }
        }
    }

    fn line_hairline_y<const ADD: bool>(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        rgb: [u8; 3],
        a_base: u32,
    ) {
        let (p0, p1) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        let slope = (p1.0 - p0.0) / (p1.1 - p0.1).max(1e-5);
        let ys = (p0.1.floor().max(0.0) as usize).max(self.y_off);
        let ye = (p1.1.ceil() as usize).saturating_add(1).min(self.y_end);
        for y in ys..ye {
            let x = p0.0 + (y as f32 + 0.5 - p0.1) * slope - 0.5;
            let xi = x.floor() as isize;
            let frac = ((x - xi as f32) * 256.0) as u32;
            let start = (y - self.y_off) * self.w;
            let row = &mut self.rgba.as_chunks_mut::<4>().0[start..start + self.w];
            if let Some(px) = row.get_mut(xi as usize) {
                simd_fb::blend::<ADD>(px, rgb, ((256 - frac) * a_base) >> 8);
            }
            if let Some(px) = row.get_mut((xi + 1) as usize) {
                simd_fb::blend::<ADD>(px, rgb, (frac * a_base) >> 8);
            }
        }
    }

    fn line_aa_banded(&mut self, band: &LineBand, rgb: [u8; 3], additive: bool) {
        match (band.dxy.0.abs() >= band.dxy.1.abs(), additive) {
            (true, true) => self.line_aa_x::<true>(band, rgb),
            (true, false) => self.line_aa_x::<false>(band, rgb),
            (false, true) => self.line_aa_y::<true>(band, rgb),
            (false, false) => self.line_aa_y::<false>(band, rgb),
        }
    }

    fn line_aa_x<const ADD: bool>(&mut self, band: &LineBand, rgb: [u8; 3]) {
        let (a, b, n) = (band.a, band.b, band.n);
        let (p0, p1) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let slope = (p1.1 - p0.1) / (p1.0 - p0.0).max(1e-5);
        let xs = (p0.0 - band.pad).floor().max(0.0) as isize;
        let xe = ((p1.0 + band.pad).ceil() as isize).min(self.w as isize - 1);
        let pixels = self.rgba.as_chunks_mut::<4>().0;
        for x in xs..=xe {
            let fx = x as f32 + 0.5;
            let interior = fx >= p0.0 && fx <= p1.0;
            let center = if band.short { fx.clamp(p0.0, p1.0) } else { fx };
            let yc = (p0.1 + (center - p0.0) * slope).floor() as isize;
            let first = (yc - band.reach).max(0);
            let y0 = first.max(self.y_off as isize);
            let y1 = (yc + band.reach).min(self.y_end as isize - 1);
            if y0 > y1 {
                continue;
            }
            let mut d = stripe_distance(fx, a, n, first, y0);
            let start = (y0 as usize - self.y_off) * self.w + x as usize;
            let end = (y1 as usize + 1 - self.y_off) * self.w;
            let column = &mut pixels[start..end];
            for (y, px) in (y0..=y1).zip(column.iter_mut().step_by(self.w)) {
                let fy = y as f32 + 0.5;
                let w = band.weight((fx, fy), interior, d.abs());
                simd_fb::blend::<ADD>(px, rgb, w);
                d += n.1;
            }
        }
    }

    fn line_aa_y<const ADD: bool>(&mut self, band: &LineBand, rgb: [u8; 3]) {
        let (a, b, n) = (band.a, band.b, band.n);
        let (p0, p1) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        let slope = (p1.0 - p0.0) / (p1.1 - p0.1).max(1e-5);
        let ys = ((p0.1 - band.pad).floor() as isize).max(self.y_off as isize);
        let ye = ((p1.1 + band.pad).ceil() as isize).min(self.y_end as isize - 1);
        let pixels = self.rgba.as_chunks_mut::<4>().0;
        for y in ys..=ye {
            let fy = y as f32 + 0.5;
            let interior = fy >= p0.1 && fy <= p1.1;
            let center = if band.short { fy.clamp(p0.1, p1.1) } else { fy };
            let xc = (p0.0 + (center - p0.1) * slope).floor() as isize;
            let x0 = (xc - band.reach).max(0);
            let x1 = (xc + band.reach).min(self.w as isize - 1);
            if x0 > x1 {
                continue;
            }
            let mut d = (x0 as f32 + 0.5 - a.0) * n.0 + (fy - a.1) * n.1;
            let row = (y as usize - self.y_off) * self.w;
            for (x, px) in (x0..=x1).zip(&mut pixels[row + x0 as usize..=row + x1 as usize]) {
                let fx = x as f32 + 0.5;
                let w = band.weight((fx, fy), interior, d.abs());
                simd_fb::blend::<ADD>(px, rgb, w);
                d += n.0;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_aa_z_x(
        &mut self,
        zbuf: &[f32],
        zbuf_w: usize,
        a: (f32, f32, f32),
        b: (f32, f32, f32),
        n: (f32, f32),
        reach: isize,
        rgb: [u8; 3],
        hw: f32,
        a_front: f32,
        a_back: f32,
        z_bias: f32,
    ) {
        let (p0, p1) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let inv_dx = (p1.0 - p0.0).max(1e-5).recip();
        let slope = (p1.1 - p0.1) * inv_dx;
        let dz_dx = (p1.2 - p0.2) * inv_dx;
        let xs = (p0.0 - 1.0).floor().max(0.0) as isize;
        let xe = ((p1.0 + 1.0).ceil() as isize).min(self.w as isize - 1);
        let max_d = hw + 0.645;
        let lim_h = self.y_end as isize - 1;
        for xi in xs..=xe {
            let fx = xi as f32 + 0.5;
            let dt = (fx - p0.0).clamp(0.0, p1.0 - p0.0);
            let z = p0.2 + dt * dz_dx + z_bias;
            let yc = (p0.1 + (fx - p0.0) * slope).floor() as isize;
            let first = (yc - reach).max(0);
            let y0 = first.max(self.y_off as isize);
            let y1 = (yc + reach).min(lim_h);
            if y0 > y1 {
                continue;
            }
            let mut d = stripe_distance(fx, (a.0, a.1), n, first, y0);
            let (x, y) = (xi as usize, y0 as usize);
            let start = (y - self.y_off) * self.w + x;
            let end = (y1 as usize + 1 - self.y_off) * self.w;
            let pixels = &mut self.rgba.as_chunks_mut::<4>().0[start..end];
            let depth = &zbuf[((y >> 1) - (self.y_off >> 1)) * zbuf_w + (x >> 1)..];
            for (i, px) in pixels.iter_mut().step_by(self.w).enumerate() {
                let ad = d.abs();
                if ad < max_d {
                    let cov = (hw + 0.65 - ad).min(1.0);
                    let z_row = ((i + (y & 1)) >> 1) * zbuf_w;
                    let gain = if z >= depth[z_row] { a_front } else { a_back };
                    simd_fb::blend::<false>(px, rgb, (cov * gain) as u32);
                }
                d += n.1;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_aa_z_y(
        &mut self,
        zbuf: &[f32],
        zbuf_w: usize,
        a: (f32, f32, f32),
        b: (f32, f32, f32),
        n: (f32, f32),
        reach: isize,
        rgb: [u8; 3],
        hw: f32,
        a_front: f32,
        a_back: f32,
        z_bias: f32,
    ) {
        let (p0, p1) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        let inv_dy = (p1.1 - p0.1).max(1e-5).recip();
        let slope = (p1.0 - p0.0) * inv_dy;
        let dz_dy = (p1.2 - p0.2) * inv_dy;
        let ys = ((p0.1 - 1.0).floor() as isize).max(self.y_off as isize);
        let ye = ((p1.1 + 1.0).ceil() as isize).min(self.y_end as isize - 1);
        let max_d = hw + 0.645;
        let lim_w = self.w as isize - 1;
        for yi in ys..=ye {
            let fy = yi as f32 + 0.5;
            let dt = (fy - p0.1).clamp(0.0, p1.1 - p0.1);
            let z = p0.2 + dt * dz_dy + z_bias;
            let xc = (p0.0 + (fy - p0.1) * slope).floor() as isize;
            let x0 = (xc - reach).max(0);
            let x1 = (xc + reach).min(lim_w);
            let mut d = (x0 as f32 + 0.5 - a.0) * n.0 + (fy - a.1) * n.1;
            if x0 > x1 {
                continue;
            }
            let (x, y) = (x0 as usize, yi as usize);
            let offset = (y - self.y_off) * self.w;
            let row = &mut self.rgba.as_chunks_mut::<4>().0[offset + x..=offset + x1 as usize];
            let depth = &zbuf[((y >> 1) - (self.y_off >> 1)) * zbuf_w..];
            for (i, px) in row.iter_mut().enumerate() {
                let ad = d.abs();
                if ad < max_d {
                    let cov = (hw + 0.65 - ad).min(1.0);
                    let gain = if z >= depth[(x + i) >> 1] {
                        a_front
                    } else {
                        a_back
                    };
                    simd_fb::blend::<false>(px, rgb, (cov * gain) as u32);
                }
                d += n.0;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dot_glow(
        &mut self,
        cx: f32,
        cy: f32,
        rgb: [u8; 3],
        core_r: f32,
        glow_r: f32,
        alpha: f32,
        additive: bool,
    ) {
        if additive {
            self.draw_dot::<true>(cx, cy, rgb, core_r, glow_r, alpha);
        } else {
            self.draw_dot::<false>(cx, cy, rgb, core_r, glow_r, alpha);
        }
    }

    fn draw_dot<const ADD: bool>(
        &mut self,
        cx: f32,
        cy: f32,
        rgb: [u8; 3],
        core_r: f32,
        glow_r: f32,
        alpha: f32,
    ) {
        let scale = alpha.clamp(0.0, 1.0) * 256.0;
        if scale < 1.0 {
            return;
        }
        let inv_gr = if glow_r > 0.1 { glow_r.recip() } else { 0.0 };
        let r_eff = glow_extent(core_r, inv_gr, scale);
        if r_eff <= 0.0 {
            return;
        }
        let r_eff2 = r_eff * r_eff;
        let y0 = ((cy - r_eff).floor() as usize).max(self.y_off);
        let y1 = ((cy + r_eff).ceil() as usize).min(self.y_end);
        let stride = self.w * 4;
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            let dy2 = dy * dy;
            let Some((lx, rx)) = glow_chord(cx, dy2, r_eff2, self.w) else {
                continue;
            };
            let offset = (y - self.y_off) * stride;
            let row = &mut self.rgba[offset + lx * 4..offset + rx * 4];
            if core_r <= 0.0 && glow_r > 2.0 {
                if core_r == 0.0 {
                    simd_fb::dot_glow_halo_row(row, lx, cx, dy2, inv_gr, scale, rgb, ADD);
                } else {
                    simd_fb::offset_halo_row::<ADD>(row, lx, cx, dy2, core_r, inv_gr, scale, rgb);
                }
                continue;
            }
            for (i, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let dx = (lx + i) as f32 + 0.5 - cx;
                let d = (dx * dx + dy2).sqrt();
                let w = (stroke_weight_fast(d, core_r, inv_gr) * scale) as u32;
                simd_fb::blend::<ADD>(px, rgb, w);
            }
        }
    }
}

impl PixelFb {
    /// Razor-sharp SDF anti-aliased ring (exact horizontal arc-span scan: 60x fewer pixels than bbox!).
    #[allow(clippy::too_many_arguments)]
    pub fn ring_aa(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        rgb: [u8; 3],
        half_width: f32,
        glow_r: f32,
        alpha: f32,
        additive: bool,
    ) {
        if additive {
            self.draw_ring::<true>(cx, cy, radius, rgb, half_width, glow_r, alpha);
        } else {
            self.draw_ring::<false>(cx, cy, radius, rgb, half_width, glow_r, alpha);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_ring<const ADD: bool>(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        rgb: [u8; 3],
        half_width: f32,
        glow_r: f32,
        alpha: f32,
    ) {
        if radius <= 0.5 {
            return;
        }
        let pad = half_width + glow_r + 1.0;
        let r_out = radius + pad;
        let r_in = (radius - pad).max(0.0);
        let y0 = (cy - r_out).floor().max(0.0) as usize;
        let y1 = ((cy + r_out).ceil().max(0.0) as usize).min(self.h);
        if y0 >= y1 {
            return;
        }
        let (r_out2, r_in2) = (r_out * r_out, r_in * r_in);
        let inv_gr = if glow_r > 0.1 { glow_r.recip() } else { 0.0 };
        let a_scale = alpha.clamp(0.0, 1.0) * 256.0;
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            let dy2 = dy * dy;
            if dy2 >= r_out2 {
                continue;
            }
            let ox = (r_out2 - dy2).sqrt();
            let lx0 = (cx - ox).floor().max(0.0) as usize;
            let rx1 = ((cx + ox).ceil().max(0.0) as usize).min(self.w);
            if dy2 < r_in2 {
                let ix = (r_in2 - dy2).sqrt();
                let lx1 = ((cx - ix).ceil().max(0.0) as usize).min(self.w);
                let rx0 = (cx + ix).floor().max(0.0) as usize;
                self.ring_span::<ADD>(
                    y,
                    lx0..lx1,
                    cx,
                    dy2,
                    radius,
                    rgb,
                    half_width,
                    inv_gr,
                    a_scale,
                );
                self.ring_span::<ADD>(
                    y,
                    rx0..rx1,
                    cx,
                    dy2,
                    radius,
                    rgb,
                    half_width,
                    inv_gr,
                    a_scale,
                );
            } else {
                self.ring_span::<ADD>(
                    y,
                    lx0..rx1,
                    cx,
                    dy2,
                    radius,
                    rgb,
                    half_width,
                    inv_gr,
                    a_scale,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ring_span<const ADD: bool>(
        &mut self,
        y: usize,
        xs: std::ops::Range<usize>,
        cx: f32,
        dy2: f32,
        radius: f32,
        rgb: [u8; 3],
        hw: f32,
        inv_gr: f32,
        a_scale: f32,
    ) {
        if xs.is_empty() {
            return;
        }
        let row = &mut self.rgba.as_chunks_mut::<4>().0[y * self.w + xs.start..y * self.w + xs.end];
        for (px, x) in row.iter_mut().zip(xs) {
            let dx = x as f32 + 0.5 - cx;
            let dist = ((dx * dx + dy2).sqrt() - radius).abs();
            let w = (stroke_weight_fast(dist, hw, inv_gr) * a_scale) as u32;
            simd_fb::blend::<ADD>(px, rgb, w);
        }
    }

    /// Crisp Bayer-dithered cyber-pixel matrix fill under a chart segment down to `baseline_y`.
    pub fn area_fill_grad(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        baseline_y: f32,
        rgb: [u8; 3],
        top_alpha: f32,
    ) {
        self.area_fill_polyline_grad(&[a, b], baseline_y, rgb, top_alpha);
    }

    /// Fill the area between a monotonic-X polyline and the baseline.
    /// Keep 2x2 cells aligned to the full frame, including across stripe boundaries.
    pub fn area_fill_polyline_grad(
        &mut self,
        pts: &[(f32, f32)],
        baseline_y: f32,
        rgb: [u8; 3],
        top_alpha: f32,
    ) {
        if self.is_empty() {
            return;
        }
        thread_local! {
            static COLUMNS: std::cell::RefCell<Vec<FillColumn>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        COLUMNS.with_borrow_mut(|cols| {
            let (y_min, y_max) = self.fill_columns(pts, baseline_y, cols);
            if y_min > y_max {
                return;
            }
            let fill_a = (top_alpha * 1.15).clamp(0.18, 0.52) * 256.0;
            let stride = self.w * 4;
            let rows = &mut self.rgba[y_min * stride..(y_max + 2).min(self.h) * stride];
            let paint = |rel_y, stripe: &mut [u8]| {
                for (i, pair) in stripe.chunks_mut(2 * stride).enumerate() {
                    area_fill_row_stripe(pair, stride, y_min + rel_y + 2 * i, cols, rgb, fill_a);
                }
            };
            if y_max - y_min >= 32 && cols.len() >= 32 {
                pool::par_rows_mut(rows, stride, 2, 24, paint);
            } else {
                paint(0, rows);
            }
        });
    }

    fn fill_columns(
        &self,
        pts: &[(f32, f32)],
        baseline_y: f32,
        cols: &mut Vec<FillColumn>,
    ) -> (usize, usize) {
        let max_y = (self.h - 1) as f32;
        let base = baseline_y.clamp(0.0, max_y);
        let (mut y_min, mut y_max) = (self.h, 0);
        cols.clear();
        for &[a, b] in pts.array_windows::<2>() {
            let (p0, p1) = if a.0 <= b.0 { (a, b) } else { (b, a) };
            let span = p1.0 - p0.0;
            if span < 0.01 {
                continue;
            }
            let x0 = (p0.0.ceil() as usize).min(self.w).next_multiple_of(2);
            let x1 = (p1.0.ceil() as usize).min(self.w);
            let inv_span = span.recip();
            for x in (x0..x1).step_by(2) {
                let t = ((x as f32 - p0.0) * inv_span).clamp(0.0, 1.0);
                let cy = (p0.1 + (p1.1 - p0.1) * t).clamp(0.0, max_y);
                let col = FillColumn {
                    x,
                    cy,
                    inv_h: (base - cy).abs().max(1.0).recip(),
                    lo: (cy.min(base).ceil() as usize) & !1,
                    hi: cy.max(base).floor().min(max_y) as usize,
                };
                y_min = y_min.min(col.lo);
                y_max = y_max.max(col.hi);
                cols.push(col);
            }
        }
        (y_min, y_max)
    }

    /// Surgical 1-pixel horizontal hairline grid (solid or crisp dashed).
    pub fn hline_1px(&mut self, y: usize, rgb: [u8; 3], alpha: f32, dash: usize) {
        if y >= self.h {
            return;
        }
        let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if a == 0 {
            return;
        }
        let step = dash.max(1);
        for x in (0..self.w).step_by(step) {
            self.blend_over_u8(x, y, rgb, a);
        }
    }

    /// Surgical 1-pixel vertical hairline grid (solid or crisp dashed).
    pub fn vline_1px(&mut self, x: usize, rgb: [u8; 3], alpha: f32, dash: usize) {
        if x >= self.w {
            return;
        }
        let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if a == 0 {
            return;
        }
        let step = dash.max(1);
        for y in (0..self.h).step_by(step) {
            self.blend_over_u8(x, y, rgb, a);
        }
    }

    /// Crisp phosphor pixel-matrix scanline finish (preserves untouched panel pixels).
    pub fn apply_micro_scanlines(&mut self, strong: bool, bg: [u8; 3]) {
        let (step, mul) = if strong {
            (2usize, 204u16)
        } else {
            (3usize, 232u16)
        };
        let bg_u32 = u32::from_ne_bytes([bg[0], bg[1], bg[2], 255]);
        let stride = self.w * 4;
        for y in (1..self.h).step_by(step) {
            let row = y * stride;
            simd_fb::apply_micro_scanlines_row(&mut self.rgba[row..row + stride], bg_u32, mul);
        }
    }

    /// Fixed-point seamless luminous laser blend (`a` in `0..=256`).
    #[inline(always)]
    pub fn blend_laser_u8(&mut self, x: usize, y: usize, rgb: [u8; 3], a: u32) {
        if x >= self.w || y >= self.h || a == 0 {
            return;
        }
        let px = &mut self.rgba.as_chunks_mut::<4>().0[y * self.w + x];
        simd_fb::blend::<true>(px, rgb, a.min(256));
    }

    /// Seamless luminous laser blend: white-hot core at peak coverage without beading at polyline joints.
    #[inline(always)]
    pub fn blend_laser(&mut self, x: usize, y: usize, rgb: [u8; 3], w: f32) {
        let a = (w.clamp(0.0, 1.0) * 256.0) as u32;
        if a > 0 {
            self.blend_laser_u8(x, y, rgb, a);
        }
    }

    #[cfg(test)]
    #[inline(always)]
    fn apply_px_u8(&mut self, x: usize, y: usize, rgb: [u8; 3], a: u32, additive: bool) {
        if a == 0 {
            return;
        }
        if additive {
            self.blend_laser_u8(x, y, rgb, a);
        } else {
            self.blend_over_u8(x, y, rgb, a);
        }
    }

    #[cfg(test)]
    #[inline(always)]
    fn apply_px(&mut self, x: usize, y: usize, rgb: [u8; 3], w: f32, additive: bool) {
        let a = (w.clamp(0.0, 1.0) * 256.0) as u32;
        if a == 0 {
            return;
        }
        self.apply_px_u8(x, y, rgb, a, additive);
    }

    /// Fast fixed-point horizontal alpha-over span fill (`x0..x1` on scanline `y`).
    #[inline(always)]
    pub fn blend_span_u8(&mut self, y: usize, x0: usize, x1: usize, rgb: [u8; 3], a: u32) {
        if y >= self.h || a == 0 {
            return;
        }
        let lo = x0.min(self.w);
        let hi = x1.min(self.w);
        if lo >= hi {
            return;
        }
        let row = (y * self.w + lo) * 4;
        let len = (hi - lo) * 4;
        simd_fb::blend_span_over(&mut self.rgba[row..row + len], rgb, a);
    }

    /// Fast fixed-point rectangle alpha-over fill.
    pub fn fill_rect_over(
        &mut self,
        x0: usize,
        y0: usize,
        w: usize,
        h: usize,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if a == 0 || w == 0 || h == 0 {
            return;
        }
        let x1 = x0.saturating_add(w).min(self.w);
        let y1 = y0.saturating_add(h).min(self.h);
        for y in y0.min(self.h)..y1 {
            self.blend_span_u8(y, x0, x1, rgb, a);
        }
    }

    /// Fast fixed-point scanline triangle fill (alpha-over, zero allocations).
    pub fn fill_tri_over(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        c: (f32, f32),
        rgb: [u8; 3],
        alpha: f32,
    ) {
        let al = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if al == 0 || self.is_empty() {
            return;
        }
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
        let y0 = (v0.1.ceil().max(0.0) as usize).min(self.h);
        let y1 = (v2.1.floor().max(0.0) as usize + 1).min(self.h);
        let inv_total = 1.0 / total_dy;
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let xa = v0.0 + (v2.0 - v0.0) * ((py - v0.1) * inv_total).clamp(0.0, 1.0);
            let xb = tri_short_edge_x(v0, v1, v2, py);
            let lo = xa.min(xb).ceil().max(0.0) as usize;
            let hi = (xa.max(xb).floor().max(0.0) as usize + 1).min(self.w);
            self.blend_span_u8(y, lo, hi, rgb, al);
        }
    }

    /// Fast fixed-point convex quad fill (alpha-over, zero allocations).
    pub fn fill_quad_over(&mut self, q: [(f32, f32); 4], rgb: [u8; 3], alpha: f32) {
        self.fill_tri_over(q[0], q[1], q[2], rgb, alpha);
        self.fill_tri_over(q[0], q[2], q[3], rgb, alpha);
    }

    /// Copies a sub-framebuffer cleanly into `self` at `(dst_x, dst_y)`.
    pub fn blit_fb(&mut self, dst_x: usize, dst_y: usize, src: &Self) {
        if src.is_empty() || dst_x >= self.w || dst_y >= self.h {
            return;
        }
        let copy_w = src.w.min(self.w - dst_x);
        let copy_h = src.h.min(self.h - dst_y);
        let row_bytes = copy_w * 4;
        for y in 0..copy_h {
            let src_off = y * src.w * 4;
            let dst_off = ((dst_y + y) * self.w + dst_x) * 4;
            self.rgba[dst_off..dst_off + row_bytes]
                .copy_from_slice(&src.rgba[src_off..src_off + row_bytes]);
        }
    }

    /// Zero-allocation even-odd scanline polygon filler (supports concave multi-rings & holes).
    pub fn fill_poly_even_odd(
        &mut self,
        rings: &[&[(f32, f32)]],
        y_lo: usize,
        y_hi: usize,
        mut span_fn: impl FnMut(&mut Self, usize, usize, usize),
    ) {
        thread_local! {
            static XS: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let y0 = y_lo.min(self.h);
        let y1 = y_hi.min(self.h);
        if y0 >= y1 || rings.is_empty() {
            return;
        }
        XS.with(|cell| {
            let mut xs = cell.borrow_mut();
            for y in y0..y1 {
                let py = y as f32 + 0.5;
                xs.clear();
                collect_poly_intersections(rings, py, &mut xs);
                xs.sort_by(|a, b| a.total_cmp(b));
                for pair in xs.as_chunks::<2>().0 {
                    let lo = pair[0].ceil().max(0.0) as usize;
                    let hi = (pair[1].floor().max(0.0) as usize + 1).min(self.w);
                    if lo < hi {
                        span_fn(self, y, lo, hi);
                    }
                }
            }
        });
    }
}

#[inline(always)]
fn tri_short_edge_x(v0: (f32, f32), v1: (f32, f32), v2: (f32, f32), py: f32) -> f32 {
    if py < v1.1 && (v1.1 - v0.1) > 0.25 {
        v0.0 + (v1.0 - v0.0) * ((py - v0.1) / (v1.1 - v0.1)).clamp(0.0, 1.0)
    } else if (v2.1 - v1.1) > 0.25 {
        v1.0 + (v2.0 - v1.0) * ((py - v1.1) / (v2.1 - v1.1)).clamp(0.0, 1.0)
    } else {
        v1.0
    }
}

fn collect_poly_intersections(rings: &[&[(f32, f32)]], py: f32, xs: &mut Vec<f32>) {
    for ring in rings {
        if ring.len() < 3 {
            continue;
        }
        let mut prev = ring[ring.len() - 1];
        for &cur in *ring {
            let crosses = (prev.1 <= py && cur.1 > py) || (cur.1 <= py && prev.1 > py);
            if crosses {
                let t = (py - prev.1) / (cur.1 - prev.1);
                xs.push(prev.0 + (cur.0 - prev.0) * t);
            }
            prev = cur;
        }
    }
}

struct LineBand {
    a: (f32, f32),
    b: (f32, f32),
    dxy: (f32, f32),
    n: (f32, f32),
    inv_len2: f32,
    reach: isize,
    pad: f32,
    hw: f32,
    inv_gr: f32,
    scale: f32,
    short: bool,
    error: f32,
    gain_error: f32,
    cutoff: f32,
}

impl LineBand {
    fn new(
        a: (f32, f32),
        b: (f32, f32),
        len2: f32,
        hw: f32,
        gr: f32,
        alpha: f32,
        short: bool,
    ) -> Self {
        let dxy = (b.0 - a.0, b.1 - a.1);
        let len = len2.sqrt();
        let inv_len = len.recip();
        let n = (-dxy.1 * inv_len, dxy.0 * inv_len);
        let inv_gr = if gr > 0.1 { gr.recip() } else { 0.0 };
        let scale = if short {
            alpha * 256.0
        } else {
            alpha.clamp(0.0, 1.0) * 256.0
        };
        let cutoff = if short {
            glow_extent(hw, inv_gr, scale)
        } else {
            hw + gr.max(0.9)
        };
        let pad = (hw + gr + 1.0).ceil();
        // A perpendicular distance of r can span r / |n_minor| pixels
        // along the minor axis. The original long band was narrower.
        let reach = if short {
            (cutoff / n.0.abs().max(n.1.abs())).ceil()
        } else {
            pad
        };
        let coord = a.0.abs().max(a.1.abs()).max(b.0.abs()).max(b.1.abs());
        // Allow for rounding the projected point at framebuffer coordinates,
        // normalizing the direction and accumulating up to 2*reach additions.
        let error = f32::EPSILON * (2.0 * coord + 16.0 * len + 4.0 * (reach + 2.0).powi(2));
        Self {
            a,
            b,
            dxy,
            n,
            inv_len2: len2.recip(),
            reach: reach as isize,
            pad,
            hw,
            inv_gr,
            scale,
            cutoff,
            short,
            error,
            // Edge slope is one, halo slope is bounded by 0.44 / radius.
            gain_error: scale * (error * (0.44 * inv_gr).max(1.0) + 8.0 * f32::EPSILON),
        }
    }

    #[inline(always)]
    fn coverage(&self, d: f32) -> u32 {
        if d >= self.cutoff {
            return 0;
        }
        ((stroke_weight_fast(d, self.hw, self.inv_gr) * self.scale) as u32).min(256)
    }

    #[inline(always)]
    fn weight(&self, p: (f32, f32), interior: bool, d: f32) -> u32 {
        // A finite segment cannot be closer than its infinite line.
        if d >= self.cutoff + self.error {
            return 0;
        }
        if !self.short && interior {
            return self.interior_weight(p, d, 0.0);
        }
        let (dx, dy) = (p.0 - self.a.0, p.1 - self.a.1);
        let t = (dx * self.dxy.0 + dy * self.dxy.1) * self.inv_len2;
        if !(0.0..=1.0).contains(&t) {
            return self.coverage(self.seg_dist(p, t.clamp(0.0, 1.0)));
        }
        self.interior_weight(p, d, t)
    }

    #[inline(always)]
    fn interior_weight(&self, p: (f32, f32), d: f32, t: f32) -> u32 {
        if d <= self.hw - self.error {
            return (self.scale as u32).min(256);
        }
        // Only recompute the original distance near the discontinuous core
        // edge or when accumulated roundoff could change integer coverage.
        if d > self.hw + self.error && self.gain_error < 0.5 {
            let gain = stroke_weight_fast(d, self.hw, self.inv_gr) * self.scale;
            let lo = (gain - self.gain_error) as u32;
            if lo == (gain + self.gain_error) as u32 {
                return lo.min(256);
            }
        }
        let exact = if self.short {
            self.seg_dist(p, t)
        } else {
            ((p.0 - self.a.0) * self.n.0 + (p.1 - self.a.1) * self.n.1).abs()
        };
        self.coverage(exact)
    }

    #[inline(always)]
    fn seg_dist(&self, p: (f32, f32), t: f32) -> f32 {
        let ex = p.0 - (self.a.0 + self.dxy.0 * t);
        let ey = p.1 - (self.a.1 + self.dxy.1 * t);
        let d2 = ex * ex + ey * ey;
        if d2 >= self.cutoff * self.cutoff {
            self.cutoff
        } else {
            d2.sqrt()
        }
    }
}

#[inline]
fn glow_chord(cx: f32, dy2: f32, r_eff2: f32, width: usize) -> Option<(usize, usize)> {
    if dy2 >= r_eff2 {
        return None;
    }
    let hx = (r_eff2 - dy2).sqrt();
    let lx = (cx - hx).floor() as usize;
    let rx = ((cx + hx).ceil() as usize).min(width);
    (lx < rx).then_some((lx, rx))
}

// Invert the halo at the first integer alpha. Check the actual f32
// expression too: rounding at the cutoff can still produce exactly one.
// Round the bound outward before squaring it for the chord calculation.
#[inline]
fn glow_extent(core: f32, inv_gr: f32, scale: f32) -> f32 {
    let edge = core + 0.9;
    if inv_gr == 0.0 || 0.22 * scale < 1.0 {
        return edge;
    }
    let u = 1.0 - (0.22 * scale).recip().sqrt();
    let radius = (core + u / inv_gr).max(edge);
    if stroke_weight_fast(radius, core, inv_gr) * scale >= 1.0 {
        (core + (u + 4.0 * f32::EPSILON) / inv_gr)
            .next_up()
            .max(edge)
    } else {
        radius.next_up()
    }
}

/// Crisp core coverage + controlled low-alpha halo using pre-inverted `inv_gr` (zero division!).
#[inline(always)]
fn stroke_weight_fast(dist: f32, half_width: f32, inv_gr: f32) -> f32 {
    if dist <= half_width {
        return 1.0;
    }
    let edge = (half_width + 0.9 - dist).clamp(0.0, 1.0);
    if inv_gr == 0.0 {
        return edge;
    }
    let u = ((dist - half_width) * inv_gr).clamp(0.0, 1.0);
    let halo = (1.0 - u) * (1.0 - u) * 0.22;
    edge.max(halo)
}

/// Crisp core coverage + controlled low-alpha halo: never fuzzy!
#[inline(always)]
fn stroke_weight(dist: f32, half_width: f32, glow_radius: f32) -> f32 {
    stroke_weight_fast(
        dist,
        half_width,
        if glow_radius > 0.1 {
            glow_radius.recip()
        } else {
            0.0
        },
    )
}

/// Computes exact panel pixel dimensions preserving cell aspect ratio within `MAX_FB_W x MAX_FB_H`.
pub fn fit_fb_size(cols: u16, rows: u16, cell_w: u16, cell_h: u16) -> (usize, usize) {
    fit_fb_size_max(cols, rows, cell_w, cell_h, MAX_FB_W, MAX_FB_H)
}

pub fn fit_fb_size_max(
    cols: u16,
    rows: u16,
    cell_w: u16,
    cell_h: u16,
    max_w: u32,
    max_h: u32,
) -> (usize, usize) {
    let raw_w = f32::from(cols) * f32::from(cell_w.max(6));
    let raw_h = f32::from(rows) * f32::from(cell_h.max(12));
    if raw_w <= 0.0 || raw_h <= 0.0 {
        return (0, 0);
    }
    let scale = (max_w as f32 / raw_w).min(max_h as f32 / raw_h).min(1.0);
    (
        (raw_w * scale).round().max(1.0) as usize,
        (raw_h * scale).round().max(1.0) as usize,
    )
}

/// 4x4 ordered Bayer dithering matrix normalized to `(0.0, 1.0)` for crisp cyber-pixel shading.
#[inline(always)]
pub fn bayer4(x: usize, y: usize) -> f32 {
    const M: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    (f32::from(M[((y & 3) << 2) | (x & 3)]) + 0.5) * (1.0 / 16.0)
}

/// Cached Gundam cockpit drafting grid + exact centered targeting reticle + HUD corner brackets.
pub fn draw_cockpit_backdrop(fb: &mut PixelFb) {
    let pal = theme::pal();
    let pal_h = super::palette_hash(pal);
    let key = BackdropKey {
        tag: 101,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: pal_h,
        params: 0,
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(super::color_rgb(pal.panel));
        render_cockpit_backdrop_fresh(fb);
    });
}

fn render_cockpit_backdrop_fresh(fb: &mut PixelFb) {
    let pal = theme::pal();
    let grid = super::color_rgb(pal.grid);
    let edge = super::color_rgb(pal.edge);
    let step = (fb.w / 10).clamp(36, 96);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.5);
    let (icx, icy) = (fb.w / 2, fb.h / 2);
    for x in (icx % step..fb.w).step_by(step) {
        fb.vline_1px(x, grid, 0.16, 4);
    }
    for y in (icy % step..fb.h).step_by(step) {
        fb.hline_1px(y, grid, 0.16, 4);
    }
    draw_grid_crosses(fb, icx % step, icy % step, step, edge);
    draw_cockpit_reticle(fb, cx, cy, edge);
    fb.draw_hud_ticks(edge);
}

fn draw_grid_crosses(fb: &mut PixelFb, x0: usize, y0: usize, step: usize, edge: [u8; 3]) {
    for y in (y0..fb.h).step_by(step) {
        for x in (x0..fb.w).step_by(step) {
            for d in -3isize..=3 {
                let (xi, yi) = (x as isize + d, y as isize + d);
                if xi >= 0 && (xi as usize) < fb.w {
                    fb.blend_over(xi as usize, y, edge, 0.36);
                }
                if yi >= 0 && (yi as usize) < fb.h {
                    fb.blend_over(x, yi as usize, edge, 0.36);
                }
            }
        }
    }
}

fn draw_cockpit_reticle(fb: &mut PixelFb, cx: f32, cy: f32, edge: [u8; 3]) {
    let rad = (fb.w.min(fb.h) as f32) * 0.43;
    if rad <= 32.0 {
        return;
    }
    fb.ring_aa(cx, cy, rad, edge, 0.55, 0.0, 0.24, false);
    for k in 0..24 {
        let ang = k as f32 * std::f32::consts::TAU / 24.0;
        let (s, c) = ang.sin_cos();
        let tick = if k % 6 == 0 { 8.0 } else { 4.0 };
        fb.line_aa(
            (cx + c * (rad - tick), cy + s * (rad - tick)),
            (cx + c * (rad + 2.0), cy + s * (rad + 2.0)),
            edge,
            0.55,
            0.0,
            0.35,
            false,
        );
    }
}

/// High-DPI glowing vertical spectrum / bar-chart renderer with peak-hold LED caps.
/// Single-pass row-major traversal computes gradient once per row and streams L1-sequentially.
pub fn draw_bars_gpu(fb: &mut PixelFb, levels: &[f32], peaks: Option<&[f32]>) {
    if fb.is_empty() || levels.is_empty() {
        return;
    }
    let pal = theme::pal();
    let grid = super::color_rgb(pal.grid);
    for frac in [0.25f32, 0.50, 0.75] {
        fb.hline_1px((fb.h as f32 * frac) as usize, grid, 0.18, 4);
    }
    let colors = [
        super::color_rgb(pal.secondary),
        super::color_rgb(pal.primary),
        super::color_rgb(pal.warn),
        super::color_rgb(pal.alert),
        super::color_rgb(pal.text),
    ];
    let count = levels.len().min(fb.w / 3).clamp(1, 256);
    let slot_w = fb.w as f32 / count as f32;
    let gap = (slot_w * 0.18).clamp(1.0, 3.0);
    let mut bars = [(0usize, 0usize, fb.h, usize::MAX); 256];
    let mut min_top = fb.h;
    let max_y = fb.h.saturating_sub(1) as f32;
    let max_py = fb.h.saturating_sub(2) as f32;
    for (b, slot) in bars[..count].iter_mut().enumerate() {
        let bin = (b * levels.len() / count).min(levels.len() - 1);
        let x0 = (b as f32 * slot_w + gap * 0.5).floor() as usize;
        let x1 = (((b + 1) as f32 * slot_w - gap * 0.5).ceil() as usize)
            .max(x0 + 1)
            .min(fb.w);
        let mag = levels[bin].clamp(0.0, 1.0);
        let top_y = ((1.0 - mag) * max_y).round() as usize;
        min_top = min_top.min(top_y);
        let pk = peaks
            .and_then(|p| p.get(bin).copied())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let py = if pk > 0.02 {
            ((1.0 - pk) * max_py).round() as usize
        } else {
            usize::MAX
        };
        *slot = (x0, x1, top_y, py);
    }
    paint_bars_rows(fb, &bars[..count], min_top, &colors);
}

fn paint_bars_rows(
    fb: &mut PixelFb,
    bars: &[(usize, usize, usize, usize)],
    min_top: usize,
    c: &[[u8; 3]; 5],
) {
    let stride = fb.w * 4;
    let inv_h = (fb.h.max(1) as f32).recip();
    for y in min_top..fb.h {
        if (fb.h - 1 - y).is_multiple_of(5) {
            continue;
        }
        let ratio = 1.0 - y as f32 * inv_h;
        let rgb = bar_grad_rgb(ratio, c[0], c[1], c[2], c[3]);
        let a = ((0.76 + 0.22 * ratio) * 256.0) as u32;
        let inv = 256 - a;
        let (sr, sg, sb) = (
            u32::from(rgb[0]) * a,
            u32::from(rgb[1]) * a,
            u32::from(rgb[2]) * a,
        );
        let row = &mut fb.rgba[y * stride..(y + 1) * stride];
        for &(x0, x1, top_y, _) in bars {
            if y >= top_y {
                for px in row[x0 * 4..x1 * 4].as_chunks_mut::<4>().0 {
                    px[0] = ((u32::from(px[0]) * inv + sr) >> 8) as u8;
                    px[1] = ((u32::from(px[1]) * inv + sg) >> 8) as u8;
                    px[2] = ((u32::from(px[2]) * inv + sb) >> 8) as u8;
                    px[3] = 255;
                }
            }
        }
    }
    for &(x0, x1, _, py) in bars {
        if py < fb.h {
            for y in py..(py + 2).min(fb.h) {
                for x in x0..x1 {
                    fb.blend_add(x, y, c[4], 0.94);
                }
            }
        }
    }
}

fn area_fill_row_stripe(
    rows: &mut [u8],
    stride: usize,
    y: usize,
    cols: &[FillColumn],
    rgb: [u8; 3],
    fill_a: f32,
) {
    let by = y >> 1;
    for &FillColumn {
        x,
        cy,
        inv_h,
        lo,
        hi,
    } in cols
    {
        if y < lo || y > hi {
            continue;
        }
        let frac = 1.0 - ((y as f32 - cy).abs() * inv_h).clamp(0.0, 1.0);
        let bx = x >> 1;
        if frac * frac * 0.92 > bayer4(bx, by) || ((bx + by) & 3 == 0 && frac > 0.25) {
            let a = ((fill_a * (0.45 + 0.55 * frac)) as u32).min(256);
            blend_block_rows(rows, stride, x, 2, rgb, a);
        }
    }
}

/// Crisp horizontal bidirectional segmented LED bars for Market Tape relative performance.
pub fn draw_signed_bars_gpu(fb: &mut PixelFb, ratios: &[f32], active: usize) {
    if fb.is_empty() || ratios.is_empty() {
        return;
    }
    let pal = theme::pal();
    let edge = super::color_rgb(pal.edge);
    let up = super::color_rgb(pal.primary);
    let down = super::color_rgb(pal.alert);
    let hi = super::color_rgb(pal.warn);
    let mid = fb.w / 2;
    fb.vline_1px(mid, edge, 0.65, 1);
    let row_h = (fb.h as f32 / ratios.len() as f32).max(1.0);
    let half = mid.saturating_sub(4) as f32;
    for (idx, &ratio) in ratios.iter().enumerate() {
        let y0 = (idx as f32 * row_h + row_h * 0.24).round() as usize;
        let y1 = (((idx + 1) as f32 * row_h - row_h * 0.24).round() as usize)
            .max(y0 + 2)
            .min(fb.h);
        let col = if idx == active {
            hi
        } else if ratio >= 0.0 {
            up
        } else {
            down
        };
        draw_signed_bar_row(fb, mid, half, y0..y1, ratio, col);
    }
}

fn draw_signed_bar_row(
    fb: &mut PixelFb,
    mid: usize,
    half: f32,
    ys: std::ops::Range<usize>,
    ratio: f32,
    col: [u8; 3],
) {
    let len = (ratio.abs().clamp(0.0, 1.0) * half).round() as usize;
    let (x0, x1) = if ratio >= 0.0 {
        (mid + 2, (mid + 2 + len).min(fb.w))
    } else {
        (mid.saturating_sub(2 + len), mid.saturating_sub(2))
    };
    for x in x0..x1 {
        if x.abs_diff(mid).is_multiple_of(6) {
            continue;
        }
        for y in ys.clone() {
            fb.set_px(x, y, col[0], col[1], col[2], 255);
        }
    }
}

#[inline(always)]
fn bar_grad_rgb(ratio: f32, sec: [u8; 3], pri: [u8; 3], warn: [u8; 3], alert: [u8; 3]) -> [u8; 3] {
    let (a, b, t) = if ratio < 0.45 {
        (sec, pri, ratio / 0.45)
    } else if ratio < 0.78 {
        (pri, warn, (ratio - 0.45) / 0.33)
    } else {
        (warn, alert, ((ratio - 0.78) / 0.22).clamp(0.0, 1.0))
    };
    let mix = |u: u8, v: u8| (f32::from(u) + (f32::from(v) - f32::from(u)) * t) as u8;
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])]
}

#[cfg(test)]
mod tests {
    use super::*;

    const RGB: [u8; 3] = [235, 13, 176];

    fn seeded(w: usize, h: usize) -> PixelFb {
        let mut fb = PixelFb::default();
        fb.resize_no_clear(w, h);
        for (i, c) in fb.rgba.iter_mut().enumerate() {
            *c = (i * 137 + i / 11) as u8;
        }
        fb
    }

    #[test]
    fn halfblock_clips_to_buffer_origin_and_complete_pairs() {
        use ratatui::{buffer::Buffer, layout::Rect};
        let mut buf = Buffer::empty(Rect::new(4, 3, 3, 2));
        let mut fb = PixelFb::default();
        fb.resize_fill_bg(3, 5, [1, 2, 3]);
        fb.set_px(1, 2, 4, 5, 6, 255);
        fb.set_px(1, 3, 7, 8, 9, 255);
        fb.present_halfblock(&mut buf, Rect::new(3, 2, 5, 4));
        assert_eq!(buf.content[0].symbol(), "▀");
        assert_eq!(buf.content[0].fg, Color::Rgb(4, 5, 6));
        assert_eq!(buf.content[0].bg, Color::Rgb(7, 8, 9));
        assert_eq!(buf.content[2].symbol(), " ");
        assert_eq!(buf.content[3].symbol(), " ");
    }

    fn assert_pixels(got: &PixelFb, expected: &PixelFb) {
        if let Some(i) = got
            .rgba
            .iter()
            .zip(&expected.rgba)
            .position(|(a, b)| a != b)
        {
            let p = i / 4;
            assert_eq!(
                got.rgba[i],
                expected.rgba[i],
                "pixel ({}, {}), channel {}",
                p % got.w,
                p / got.w,
                i % 4
            );
        }
    }

    fn check_dot(center: (f32, f32), core: f32, glow: f32, alpha: f32, add: bool) {
        let (cx, cy) = center;
        let mut got = seeded(257, 239);
        let mut expected = seeded(257, 239);
        got.dot_glow(cx, cy, RGB, core, glow, alpha, add);
        let total = core + glow + 1.0;
        for y in 0..expected.h {
            let dy = y as f32 + 0.5 - cy;
            for x in 0..expected.w {
                let dx = x as f32 + 0.5 - cx;
                let d2 = dx * dx + dy * dy;
                if d2 < total * total {
                    let w = stroke_weight(d2.sqrt(), core, glow) * (alpha * 256.0);
                    expected.apply_px_u8(x, y, RGB, w as u32, add);
                }
            }
        }
        assert_pixels(&got, &expected);
    }

    #[test]
    fn clipped_and_vector_glows_match_full_scalar_disk() {
        for add in [false, true] {
            for core in [0.0, 2.0] {
                for glow in [1.5, 12.0, 120.0] {
                    check_dot((127.5, 118.5), core, glow, 1.0, add);
                    check_dot((5.125, 210.86), core, glow, 0.31, add);
                }
            }
            check_dot((105.5, 77.25), -0.4, 120.0, 0.55, add);
            check_dot((-3.75, 0.6), 0.0, 317.0, 0.1, add);
            check_dot((126.3, 105.7), 0.0, 120.0, 0.01776, add);
        }
    }

    #[test]
    fn parallel_polyline_matches_inline_segments() {
        // Each segment is below the 32-column cutoff. Together they cover
        // multiple stripes, including the last unpaired row and column.
        let mut points = [
            (-19.3, 120.0),
            (7.25, 8.3),
            (7.25, 17.0),
            (48.0, 43.8),
            (48.005, 1.1),
            (95.0, 21.3),
            (137.5, -5.2),
            (176.2, 31.0),
            (225.4, 5.0),
            (263.4, 62.4),
            (300.1, 35.6),
            (380.0, 109.0),
        ];
        for baseline in [-1.0, 49.5, 204.0] {
            let mut got = seeded(319, 111);
            let mut expected = seeded(319, 111);
            got.area_fill_polyline_grad(&points, baseline, RGB, 0.44);
            for &[a, b] in points.array_windows::<2>() {
                expected.area_fill_grad(a, b, baseline, RGB, 0.44);
            }
            assert_pixels(&got, &expected);
            points.reverse();
        }
    }

    type Point = (f32, f32);

    fn orient<T>((x, y): (T, T), transpose: bool) -> (T, T) {
        if transpose { (y, x) } else { (x, y) }
    }

    fn reference_hairline(fb: &mut PixelFb, a: Point, b: Point, transpose: bool, add: bool) {
        let (p, q) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let slope = (q.1 - p.1) / (q.0 - p.0);
        let base = (0.93_f32 * 256.0) as u32;
        // Let the checked pixel methods clip both axes independently.
        for x in p.0.floor() as isize..=q.0.ceil() as isize {
            let y = p.1 + (x as f32 + 0.5 - p.0) * slope - 0.5;
            let frac = ((y - y.floor()) * 256.0) as u32;
            let i = y.floor() as isize;
            for (j, weight) in [(i, 256 - frac), (i + 1, frac)] {
                let (u, v) = orient((x as usize, j as usize), transpose);
                fb.apply_px_u8(u, v, RGB, (weight * base) >> 8, add);
            }
        }
    }

    #[test]
    fn hairlines_match_reference_on_both_axes_and_clipped_edges() {
        for (a, b) in [
            ((3.5, 6.5), (21.5, 6.5)),
            ((36.2, 20.6), (-4.1, -3.2)),
            ((-2.5, 27.1), (32.4, -4.7)),
        ] {
            for transpose in [false, true] {
                for add in [false, true] {
                    let mut got = seeded(29, 23);
                    let mut expected = seeded(29, 23);
                    let (p, q) = (orient(a, transpose), orient(b, transpose));
                    got.line_aa(p, q, RGB, 0.5, 0.0, 0.93, add);
                    reference_hairline(&mut expected, a, b, transpose, add);
                    assert_pixels(&got, &expected);
                }
            }
        }
    }

    // The original small bounding box path projects onto the finite segment.
    fn reference_short(fb: &mut PixelFb, a: Point, b: Point, add: bool) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let inv = (dx * dx + dy * dy).recip();
        for y in 0..fb.h {
            for x in 0..fb.w {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = (((fx - a.0) * dx + (fy - a.1) * dy) * inv).clamp(0.0, 1.0);
                let ex = fx - (a.0 + dx * t);
                let ey = fy - (a.1 + dy * t);
                let dist = (ex * ex + ey * ey).sqrt();
                fb.apply_px(x, y, RGB, stroke_weight(dist, 0.72, 1.6) * 0.93, add);
            }
        }
    }

    // Reference in major/minor coordinates. Preserve the old long-line
    // interior test, extrapolated band center, and independent dot products.
    fn reference_long(fb: &mut PixelFb, a: Point, b: Point, add: bool, transpose: bool) {
        let (width, height) = orient((fb.w, fb.h), transpose);
        let (p, q) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let slope = (q.1 - p.1) / (q.0 - p.0);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        let inv = len2.sqrt().recip();
        let n = (-dy * inv, dx * inv);
        for x in (p.0 - 4.0).floor() as usize..=((q.0 + 4.0).ceil() as usize).min(width - 1) {
            let fx = x as f32 + 0.5;
            let center = (p.1 + (fx - p.0) * slope).floor() as isize;
            for y in (center - 4).max(0)..=(center + 4).min(height as isize - 1) {
                let fy = y as f32 + 0.5;
                let t = ((fx - a.0) * dx + (fy - a.1) * dy) * len2.recip();
                let d = if (p.0..=q.0).contains(&fx) || (0.0..=1.0).contains(&t) {
                    ((fx - a.0) * n.0 + (fy - a.1) * n.1).abs()
                } else {
                    let t = t.clamp(0.0, 1.0);
                    let ex = fx - (a.0 + dx * t);
                    let ey = fy - (a.1 + dy * t);
                    (ex * ex + ey * ey).sqrt()
                };
                let (u, v) = orient((x, y as usize), transpose);
                fb.apply_px(u, v, RGB, stroke_weight(d, 0.72, 1.6) * 0.93, add);
            }
        }
    }

    fn reference_depth(fb: &mut PixelFb, a: Point, b: Point, transpose: bool) {
        let (width, height) = orient((fb.w, fb.h), transpose);
        let (p, q, z0, z1) = if a.0 <= b.0 {
            (a, b, -0.42, 0.83)
        } else {
            (b, a, 0.83, -0.42)
        };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let inv = (dx * dx + dy * dy).sqrt().recip();
        let n = (-dy * inv, dx * inv);
        let step = (q.0 - p.0).recip();
        let slope = (q.1 - p.1) * step;
        let dz = (z1 - z0) * step;
        for x in (p.0 - 1.0).floor() as usize..=((q.0 + 1.0).ceil() as usize).min(width - 1) {
            let fx = x as f32 + 0.5;
            let z = z0 + (fx - p.0).clamp(0.0, q.0 - p.0) * dz + 0.06;
            let yc = (p.1 + (fx - p.0) * slope).floor() as isize;
            let y0 = (yc - 2).max(0);
            let mut d = (fx - a.0) * n.0 + (y0 as f32 + 0.5 - a.1) * n.1;
            for y in y0..=(yc + 2).min(height as isize - 1) {
                let (u, v) = orient((x, y as usize), transpose);
                if d.abs() < 0.6 + 0.645 {
                    let gain = if z >= fb.z_at(u, v) { 0.88 } else { 0.12 };
                    let cov = (0.6 + 0.65 - d.abs()).min(1.0);
                    fb.blend_over_u8(u, v, RGB, (cov * (gain * 256.0)) as u32);
                }
                d += n.1;
            }
        }
    }

    const SEGMENTS: [(Point, Point, bool); 6] = [
        ((7.23, 9.52), (11.1, 6.4), true),
        ((5.5, 4.5), (4.5, 3.5), true),
        ((-4.2, -2.6), (3.8, 2.9), true),
        ((-2.5, -1.99), (0.05, 0.1), true),
        ((76.24, 51.34), (9.19, 4.55), false),
        ((-20.5, 5.7), (130.89, 82.4), false),
    ];

    #[test]
    fn short_long_and_clipped_lines_match_reference() {
        for (a, b, short) in SEGMENTS {
            for transpose in [false, true] {
                for add in [false, true] {
                    let mut got = seeded(97, 91);
                    let mut expected = seeded(97, 91);
                    let (p, q) = (orient(a, transpose), orient(b, transpose));
                    got.line_aa(p, q, RGB, 0.72, 1.6, 0.93, add);
                    if short {
                        reference_short(&mut expected, p, q, add);
                    } else {
                        reference_long(&mut expected, a, b, add, transpose);
                    }
                    assert_pixels(&got, &expected);
                }
            }
        }
    }

    #[test]
    fn line_stripes_match_full_frame_at_odd_boundaries() {
        let (w, h) = (97, 91);
        for (a, b) in SEGMENTS
            .iter()
            .map(|&(a, b, _)| (a, b))
            .chain([((12.1, 5.0), (12.1, 5.0))])
        {
            for (hw, glow, add) in [(0.5, 0.0, false), (0.72, 1.6, true), (0.8, 2.2, false)] {
                let mut full = seeded(w, h);
                let mut split = seeded(w, h);
                full.line_aa(a, b, RGB, hw, glow, 0.93, add);
                for (i, stripe) in split.rgba.chunks_mut(5 * w * 4).enumerate() {
                    line_aa_stripe(stripe, w, h, i * 5, a, b, RGB, hw, glow, 0.93, add);
                }
                assert_pixels(&split, &full);
            }
        }
    }

    #[test]
    fn depth_lines_match_reference_at_odd_and_even_offsets() {
        for (a, b, _) in SEGMENTS {
            for transpose in [false, true] {
                let mut got = seeded(97, 91);
                got.clear_zbuf();
                for (i, z) in got.zbuf.iter_mut().enumerate() {
                    *z = (i % 17) as f32 * 0.09 - 0.4;
                }
                let mut expected = seeded(97, 91);
                expected.clear_zbuf();
                expected.zbuf.copy_from_slice(&got.zbuf);
                let (p, q) = (orient(a, transpose), orient(b, transpose));
                got.line_aa_z(
                    (p.0, p.1, -0.42),
                    (q.0, q.1, 0.83),
                    RGB,
                    0.6,
                    0.88,
                    0.06,
                    0.12,
                );
                if (p.0 - q.0).abs() >= (p.1 - q.1).abs() {
                    reference_depth(&mut expected, p, q, false);
                } else {
                    reference_depth(&mut expected, a, b, true);
                }
                assert_pixels(&got, &expected);
                assert_eq!(got.zbuf, expected.zbuf);
                let mut split = seeded(got.w, got.h);
                for (i, stripe) in split.rgba.chunks_mut(5 * got.w * 4).enumerate() {
                    let y = i * 5;
                    let depth = &got.zbuf[(y >> 1) * got.zbuf_w..];
                    line_aa_z_stripe(
                        stripe,
                        got.w,
                        y,
                        depth,
                        got.zbuf_w,
                        (p.0, p.1, -0.42),
                        (q.0, q.1, 0.83),
                        RGB,
                        0.6,
                        0.88,
                        0.06,
                        0.12,
                    );
                }
                assert_pixels(&split, &expected);
            }
        }
    }
}
