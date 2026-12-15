//! Native HiDPI RGBA32 pixel framebuffer and razor-sharp SDF / vector primitives.
//! Core strokes stay 1.0-1.35 physical pixels wide with subtle low-alpha glow:
//! razor-crisp edges, zero color bleed, zero rotational shimmer.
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
        let inv = 256u32.saturating_sub(a);
        let sr = u32::from(rgb[0]) * a;
        let sg = u32::from(rgb[1]) * a;
        let sb = u32::from(rgb[2]) * a;
        let stride = self.w * 4;
        for y in y0..y1 {
            let row = y * stride;
            for x in x0..x1 {
                let i = row + x * 4;
                let px = &mut self.rgba[i..i + 4];
                px[0] = ((u32::from(px[0]) * inv + sr) >> 8) as u8;
                px[1] = ((u32::from(px[1]) * inv + sg) >> 8) as u8;
                px[2] = ((u32::from(px[2]) * inv + sb) >> 8) as u8;
                px[3] = 255;
            }
        }
    }

    /// Crisp pixel-art diamond/square target blip with bright core and 1px chromatic glint.
    pub fn pixel_blip(&mut self, cx: f32, cy: f32, rgb: [u8; 3], core: [u8; 3], rad: isize) {
        let icx = cx.round() as isize;
        let icy = cy.round() as isize;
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
        if x >= self.w || y >= self.h || a == 0 {
            return;
        }
        let i = (y * self.w + x) * 4;
        if a >= 256 {
            self.rgba[i] = rgb[0];
            self.rgba[i + 1] = rgb[1];
            self.rgba[i + 2] = rgb[2];
            self.rgba[i + 3] = 255;
            return;
        }
        let inv = 256 - a;
        let px = &mut self.rgba[i..i + 4];
        px[0] = ((u32::from(px[0]) * inv + u32::from(rgb[0]) * a) >> 8) as u8;
        px[1] = ((u32::from(px[1]) * inv + u32::from(rgb[1]) * a) >> 8) as u8;
        px[2] = ((u32::from(px[2]) * inv + u32::from(rgb[2]) * a) >> 8) as u8;
        px[3] = 255;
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
        if x >= self.w || y >= self.h || energy <= 0.002 {
            return;
        }
        let e = (energy.clamp(0.0, 4.0) * 256.0) as u32;
        let i = (y * self.w + x) * 4;
        let px = &mut self.rgba[i..i + 4];
        let r = u32::from(px[0]) + ((u32::from(rgb[0]) * e) >> 8);
        let g = u32::from(px[1]) + ((u32::from(rgb[1]) * e) >> 8);
        let b = u32::from(px[2]) + ((u32::from(rgb[2]) * e) >> 8);
        let peak = r.max(g).max(b);
        let overflow = (peak.saturating_sub(255) * 107) >> 8;
        px[0] = (r + overflow).min(255) as u8;
        px[1] = (g + overflow).min(255) as u8;
        px[2] = (b + overflow).min(255) as u8;
        px[3] = 255;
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
        let pad = half_width + glow_radius + 1.5;
        let x0 = (a.0.min(b.0) - pad).floor().max(0.0) as usize;
        let x1 = ((a.0.max(b.0) + pad).ceil().max(0.0) as usize).min(self.w);
        let y0 = (a.1.min(b.1) - pad).floor().max(0.0) as usize;
        let y1 = ((a.1.max(b.1) + pad).ceil().max(0.0) as usize).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        if len2 < 1e-4 {
            self.dot_glow(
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
            self.line_hairline(a, b, rgb, alpha, additive);
            return;
        }
        if (x1 - x0) * (y1 - y0) > 256 {
            self.line_aa_banded(
                a,
                b,
                dx,
                dy,
                len2,
                rgb,
                half_width,
                glow_radius,
                alpha,
                additive,
            );
            return;
        }
        let inv_len2 = len2.recip();
        let max_d = half_width + glow_radius + 1.0;
        let max_d2 = max_d * max_d;
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let t = (((px - a.0) * dx + (py - a.1) * dy) * inv_len2).clamp(0.0, 1.0);
                let ex = px - (a.0 + dx * t);
                let ey = py - (a.1 + dy * t);
                let d2 = ex * ex + ey * ey;
                if d2 < max_d2 {
                    let w = stroke_weight(d2.sqrt(), half_width, glow_radius) * alpha;
                    self.apply_px(x, y, rgb, w, additive);
                }
            }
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
        if (b.0 - a.0).abs() >= (b.1 - a.1).abs() {
            self.line_hairline_x(a, b, rgb, a_base, additive);
        } else {
            self.line_hairline_y(a, b, rgb, a_base, additive);
        }
    }

    fn line_hairline_x(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        rgb: [u8; 3],
        a_base: u32,
        add: bool,
    ) {
        let (p0, p1) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let slope = (p1.1 - p0.1) / (p1.0 - p0.0).max(1e-5);
        let xs = p0.0.floor().max(0.0) as usize;
        let xe = (p1.0.ceil().max(0.0) as usize).min(self.w.saturating_sub(1));
        for x in xs..=xe {
            let y = p0.1 + (x as f32 + 0.5 - p0.0) * slope - 0.5;
            let yi = y.floor() as isize;
            let frac = ((y - yi as f32) * 256.0) as u32;
            if let Ok(uy) = usize::try_from(yi) {
                self.apply_px_u8(x, uy, rgb, ((256 - frac) * a_base) >> 8, add);
            }
            if let Ok(uy1) = usize::try_from(yi + 1) {
                self.apply_px_u8(x, uy1, rgb, (frac * a_base) >> 8, add);
            }
        }
    }

    fn line_hairline_y(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        rgb: [u8; 3],
        a_base: u32,
        add: bool,
    ) {
        let (p0, p1) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        let slope = (p1.0 - p0.0) / (p1.1 - p0.1).max(1e-5);
        let ys = p0.1.floor().max(0.0) as usize;
        let ye = (p1.1.ceil().max(0.0) as usize).min(self.h.saturating_sub(1));
        for y in ys..=ye {
            let x = p0.0 + (y as f32 + 0.5 - p0.1) * slope - 0.5;
            let xi = x.floor() as isize;
            let frac = ((x - xi as f32) * 256.0) as u32;
            if let Ok(ux) = usize::try_from(xi) {
                self.apply_px_u8(ux, y, rgb, ((256 - frac) * a_base) >> 8, add);
            }
            if let Ok(ux1) = usize::try_from(xi + 1) {
                self.apply_px_u8(ux1, y, rgb, (frac * a_base) >> 8, add);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_aa_banded(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        dx: f32,
        dy: f32,
        len2: f32,
        rgb: [u8; 3],
        half_width: f32,
        glow_radius: f32,
        alpha: f32,
        additive: bool,
    ) {
        let inv_len = len2.sqrt().recip();
        let n = (-dy * inv_len, dx * inv_len);
        let reach = (half_width + glow_radius + 1.0).ceil() as isize;
        let inv_len2 = len2.recip();
        if dx.abs() >= dy.abs() {
            self.line_aa_x(
                a,
                b,
                (dx, dy),
                n,
                inv_len2,
                reach,
                rgb,
                half_width,
                glow_radius,
                alpha,
                additive,
            );
        } else {
            self.line_aa_y(
                a,
                b,
                (dx, dy),
                n,
                inv_len2,
                reach,
                rgb,
                half_width,
                glow_radius,
                alpha,
                additive,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_aa_x(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        dxy: (f32, f32),
        n: (f32, f32),
        inv_len2: f32,
        reach: isize,
        rgb: [u8; 3],
        hw: f32,
        gr: f32,
        alpha: f32,
        additive: bool,
    ) {
        let (p0, p1) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let slope = (p1.1 - p0.1) / (p1.0 - p0.0).max(1e-5);
        let pad = reach as f32;
        let xs = (p0.0 - pad).floor().max(0.0) as isize;
        let xe = ((p1.0 + pad).ceil() as isize).min(self.w as isize - 1);
        let max_d = hw + gr.max(0.9);
        let inv_gr = if gr > 0.1 { gr.recip() } else { 0.0 };
        let a_scale = alpha.clamp(0.0, 1.0) * 256.0;
        for xi in xs..=xe {
            let fx = xi as f32 + 0.5;
            let interior = fx >= p0.0 && fx <= p1.0;
            let yc = (p0.1 + (fx - p0.0) * slope).floor() as isize;
            for yi in (yc - reach).max(0)..=(yc + reach).min(self.h as isize - 1) {
                let fy = yi as f32 + 0.5;
                let d = if interior {
                    ((fx - a.0) * n.0 + (fy - a.1) * n.1).abs()
                } else {
                    seg_dist((fx, fy), a, dxy, n, inv_len2)
                };
                if d < max_d {
                    let w = (stroke_weight_fast(d, hw, inv_gr) * a_scale) as u32;
                    self.apply_px_u8(xi as usize, yi as usize, rgb, w, additive);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_aa_y(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        dxy: (f32, f32),
        n: (f32, f32),
        inv_len2: f32,
        reach: isize,
        rgb: [u8; 3],
        hw: f32,
        gr: f32,
        alpha: f32,
        additive: bool,
    ) {
        let (p0, p1) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        let slope = (p1.0 - p0.0) / (p1.1 - p0.1).max(1e-5);
        let pad = reach as f32;
        let ys = (p0.1 - pad).floor().max(0.0) as isize;
        let ye = ((p1.1 + pad).ceil() as isize).min(self.h as isize - 1);
        let max_d = hw + gr.max(0.9);
        let inv_gr = if gr > 0.1 { gr.recip() } else { 0.0 };
        let a_scale = alpha.clamp(0.0, 1.0) * 256.0;
        for yi in ys..=ye {
            let fy = yi as f32 + 0.5;
            let interior = fy >= p0.1 && fy <= p1.1;
            let xc = (p0.0 + (fy - p0.1) * slope).floor() as isize;
            for xi in (xc - reach).max(0)..=(xc + reach).min(self.w as isize - 1) {
                let fx = xi as f32 + 0.5;
                let d = if interior {
                    ((fx - a.0) * n.0 + (fy - a.1) * n.1).abs()
                } else {
                    seg_dist((fx, fy), a, dxy, n, inv_len2)
                };
                if d < max_d {
                    let w = (stroke_weight_fast(d, hw, inv_gr) * a_scale) as u32;
                    self.apply_px_u8(xi as usize, yi as usize, rgb, w, additive);
                }
            }
        }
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
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        if len2 < 1e-4 {
            return;
        }
        let inv_len = len2.sqrt().recip();
        let n = (-dy * inv_len, dx * inv_len);
        let reach = (half_width + 0.65).ceil().max(1.0) as isize;
        let a_front = alpha.clamp(0.0, 1.0) * 256.0;
        let a_back = back_alpha.clamp(0.0, 1.0) * 256.0;
        if dx.abs() >= dy.abs() {
            self.line_aa_z_x(a, b, n, reach, rgb, half_width, a_front, a_back, z_bias);
        } else {
            self.line_aa_z_y(a, b, n, reach, rgb, half_width, a_front, a_back, z_bias);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_aa_z_x(
        &mut self,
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
        let lim_h = self.h as isize - 1;
        for xi in xs..=xe {
            let fx = xi as f32 + 0.5;
            let dt = (fx - p0.0).clamp(0.0, p1.0 - p0.0);
            let z = p0.2 + dt * dz_dx + z_bias;
            let yc = (p0.1 + (fx - p0.0) * slope).floor() as isize;
            let y0 = (yc - reach).max(0);
            let y1 = (yc + reach).min(lim_h);
            let mut d = (fx - a.0) * n.0 + (y0 as f32 + 0.5 - a.1) * n.1;
            let ux = xi as usize;
            for yi in y0..=y1 {
                let ad = d.abs();
                if ad < max_d {
                    let cov = (hw + 0.65 - ad).min(1.0);
                    let uy = yi as usize;
                    let gain = if z >= self.z_at(ux, uy) {
                        a_front
                    } else {
                        a_back
                    };
                    let a_u8 = (cov * gain) as u32;
                    if a_u8 > 0 {
                        self.blend_over_u8(ux, uy, rgb, a_u8);
                    }
                }
                d += n.1;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_aa_z_y(
        &mut self,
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
        let ys = (p0.1 - 1.0).floor().max(0.0) as isize;
        let ye = ((p1.1 + 1.0).ceil() as isize).min(self.h as isize - 1);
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
            let uy = yi as usize;
            for xi in x0..=x1 {
                let ad = d.abs();
                if ad < max_d {
                    let cov = (hw + 0.65 - ad).min(1.0);
                    let ux = xi as usize;
                    let gain = if z >= self.z_at(ux, uy) {
                        a_front
                    } else {
                        a_back
                    };
                    let a_u8 = (cov * gain) as u32;
                    if a_u8 > 0 {
                        self.blend_over_u8(ux, uy, rgb, a_u8);
                    }
                }
                d += n.0;
            }
        }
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
        let total = core_r + glow_r + 1.0;
        let x0 = (cx - total).floor().max(0.0) as usize;
        let x1 = ((cx + total).ceil().max(0.0) as usize).min(self.w);
        let y0 = (cy - total).floor().max(0.0) as usize;
        let y1 = ((cy + total).ceil().max(0.0) as usize).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let total2 = total * total;
        let inv_gr = if glow_r > 0.1 { glow_r.recip() } else { 0.0 };
        let a_scale = alpha.clamp(0.0, 1.0) * 256.0;
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            let dy2 = dy * dy;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let d2 = dx * dx + dy2;
                if d2 < total2 {
                    let w = (stroke_weight_fast(d2.sqrt(), core_r, inv_gr) * a_scale) as u32;
                    self.apply_px_u8(x, y, rgb, w, additive);
                }
            }
        }
    }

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
                self.ring_span(
                    y,
                    lx0..lx1,
                    cx,
                    dy2,
                    radius,
                    rgb,
                    half_width,
                    inv_gr,
                    a_scale,
                    additive,
                );
                self.ring_span(
                    y,
                    rx0..rx1,
                    cx,
                    dy2,
                    radius,
                    rgb,
                    half_width,
                    inv_gr,
                    a_scale,
                    additive,
                );
            } else {
                self.ring_span(
                    y,
                    lx0..rx1,
                    cx,
                    dy2,
                    radius,
                    rgb,
                    half_width,
                    inv_gr,
                    a_scale,
                    additive,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ring_span(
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
        additive: bool,
    ) {
        for x in xs {
            let dx = x as f32 + 0.5 - cx;
            let dist = ((dx * dx + dy2).sqrt() - radius).abs();
            let w = (stroke_weight_fast(dist, hw, inv_gr) * a_scale) as u32;
            self.apply_px_u8(x, y, rgb, w, additive);
        }
    }

    /// Crisp Bayer-dithered cyber-pixel matrix fill under a chart segment down to `baseline_y`.
    /// Tiled row-major traversal keeps all 2x2 writes L1-resident (zero TLB thrashing).
    pub fn area_fill_grad(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        baseline_y: f32,
        rgb: [u8; 3],
        top_alpha: f32,
    ) {
        let (p0, p1) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let span = p1.0 - p0.0;
        if span < 0.01 || self.w == 0 || self.h == 0 {
            return;
        }
        // Align strictly to global 2px columns (`[x0, x1)`) so adjacent segments never double-blend.
        let x0 = (p0.0.ceil().max(0.0) as usize + 1) & !1;
        let x1 = (p1.0.ceil().max(0.0) as usize).min(self.w);
        if x0 >= x1 {
            return;
        }
        let max_y = self.h.saturating_sub(1) as f32;
        let base = baseline_y.clamp(0.0, max_y);
        let inv_span = span.recip();
        let fill_a = (top_alpha * 1.15).clamp(0.18, 0.52) * 256.0;
        let mut tx = x0;
        while tx < x1 {
            let tx_end = (tx + 128).min(x1);
            self.area_fill_tile(tx, tx_end, p0, p1, inv_span, base, max_y, rgb, fill_a);
            tx = tx_end;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn area_fill_tile(
        &mut self,
        x0: usize,
        x1: usize,
        p0: (f32, f32),
        p1: (f32, f32),
        inv_span: f32,
        base: f32,
        max_y: f32,
        rgb: [u8; 3],
        fill_a: f32,
    ) {
        let mut cols = [(0.0f32, 0.0f32, 0usize, 0usize); 64];
        let mut n = 0usize;
        let mut y_min = self.h;
        let mut y_max = 0usize;
        for x in (x0..x1).step_by(2) {
            let t = ((x as f32 - p0.0) * inv_span).clamp(0.0, 1.0);
            let cy = (p0.1 + (p1.1 - p0.1) * t).clamp(0.0, max_y);
            let lo = (cy.min(base).ceil() as usize) & !1;
            let hi = cy.max(base).floor().min(max_y) as usize;
            let inv_h = (base - cy).abs().max(1.0).recip();
            cols[n] = (cy, inv_h, lo, hi);
            y_min = y_min.min(lo);
            y_max = y_max.max(hi);
            n += 1;
        }
        if n == 0 || y_min > y_max {
            return;
        }
        for y in (y_min..=y_max).step_by(2) {
            self.area_fill_row(y, x0, &cols[..n], rgb, fill_a);
        }
    }

    fn area_fill_row(
        &mut self,
        y: usize,
        x0: usize,
        cols: &[(f32, f32, usize, usize)],
        rgb: [u8; 3],
        fill_a: f32,
    ) {
        let stride = self.w * 4;
        let by = y >> 1;
        let yf = y as f32;
        let has_r1 = y + 1 < self.h;
        let (r0_off, r1_off) = (y * stride, (y + 1) * stride);
        let (sr, sg, sb) = (u32::from(rgb[0]), u32::from(rgb[1]), u32::from(rgb[2]));
        for (k, &(cy, inv_h, lo, hi)) in cols.iter().enumerate() {
            if y < lo || y > hi {
                continue;
            }
            let x = x0 + (k << 1);
            let frac = 1.0 - ((yf - cy).abs() * inv_h).clamp(0.0, 1.0);
            let bx = x >> 1;
            if frac * frac * 0.92 > bayer4(bx, by) || ((bx + by) & 3 == 0 && frac > 0.25) {
                let a = ((fill_a * (0.45 + 0.55 * frac)) as u32).min(256);
                if a > 0 {
                    blend_span2(&mut self.rgba[r0_off..], x, self.w, sr, sg, sb, a);
                    if has_r1 {
                        blend_span2(&mut self.rgba[r1_off..], x, self.w, sr, sg, sb, a);
                    }
                }
            }
        }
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

    /// Crisp phosphor pixel-matrix scanline finish (4-pixel quad-skip on unchanged panel bg).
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
            let (quads, rem) = self.rgba[row..row + stride].as_chunks_mut::<16>();
            for q in quads {
                let p0 = u32::from_ne_bytes([q[0], q[1], q[2], q[3]]);
                let p1 = u32::from_ne_bytes([q[4], q[5], q[6], q[7]]);
                let p2 = u32::from_ne_bytes([q[8], q[9], q[10], q[11]]);
                let p3 = u32::from_ne_bytes([q[12], q[13], q[14], q[15]]);
                if ((p0 ^ bg_u32) | (p1 ^ bg_u32) | (p2 ^ bg_u32) | (p3 ^ bg_u32)) == 0 {
                    continue;
                }
                for px in q.as_chunks_mut::<4>().0 {
                    if u32::from_ne_bytes(*px) != bg_u32 {
                        px[0] = ((u16::from(px[0]) * mul) >> 8) as u8;
                        px[1] = ((u16::from(px[1]) * mul) >> 8) as u8;
                        px[2] = ((u16::from(px[2]) * mul) >> 8) as u8;
                    }
                }
            }
            for px in rem.as_chunks_mut::<4>().0 {
                if u32::from_ne_bytes(*px) != bg_u32 {
                    px[0] = ((u16::from(px[0]) * mul) >> 8) as u8;
                    px[1] = ((u16::from(px[1]) * mul) >> 8) as u8;
                    px[2] = ((u16::from(px[2]) * mul) >> 8) as u8;
                }
            }
        }
    }

    /// Fixed-point seamless luminous laser blend (`a` in `0..=256`).
    #[inline(always)]
    pub fn blend_laser_u8(&mut self, x: usize, y: usize, rgb: [u8; 3], a: u32) {
        if x >= self.w || y >= self.h || a == 0 {
            return;
        }
        let a = a.min(256);
        let (tr, tg, tb) = if a > 225 {
            let hot = ((a - 225) * 313) >> 7;
            let h = hot.min(97);
            (
                u32::from(rgb[0]) + (((255 - u32::from(rgb[0])) * h) >> 8),
                u32::from(rgb[1]) + (((255 - u32::from(rgb[1])) * h) >> 8),
                u32::from(rgb[2]) + (((255 - u32::from(rgb[2])) * h) >> 8),
            )
        } else {
            (u32::from(rgb[0]), u32::from(rgb[1]), u32::from(rgb[2]))
        };
        let inv = 256 - a;
        let i = (y * self.w + x) * 4;
        let px = &mut self.rgba[i..i + 4];
        let nr = ((u32::from(px[0]) * inv + tr * a) >> 8) as u8;
        let ng = ((u32::from(px[1]) * inv + tg * a) >> 8) as u8;
        let nb = ((u32::from(px[2]) * inv + tb * a) >> 8) as u8;
        px[0] = px[0].max(nr);
        px[1] = px[1].max(ng);
        px[2] = px[2].max(nb);
        px[3] = 255;
    }

    /// Seamless luminous laser blend: white-hot core at peak coverage without beading at polyline joints.
    #[inline(always)]
    pub fn blend_laser(&mut self, x: usize, y: usize, rgb: [u8; 3], w: f32) {
        let a = (w.clamp(0.0, 1.0) * 256.0) as u32;
        if a > 0 {
            self.blend_laser_u8(x, y, rgb, a);
        }
    }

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
        let inv = 256 - a.min(256);
        let (sr, sg, sb) = (
            u32::from(rgb[0]) * a,
            u32::from(rgb[1]) * a,
            u32::from(rgb[2]) * a,
        );
        let row = (y * self.w + lo) * 4;
        let len = (hi - lo) * 4;
        for px in self.rgba[row..row + len].as_chunks_mut::<4>().0 {
            px[0] = ((u32::from(px[0]) * inv + sr) >> 8) as u8;
            px[1] = ((u32::from(px[1]) * inv + sg) >> 8) as u8;
            px[2] = ((u32::from(px[2]) * inv + sb) >> 8) as u8;
            px[3] = 255;
        }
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

#[inline(always)]
fn seg_dist(p: (f32, f32), a: (f32, f32), dxy: (f32, f32), n: (f32, f32), inv_len2: f32) -> f32 {
    let t = ((p.0 - a.0) * dxy.0 + (p.1 - a.1) * dxy.1) * inv_len2;
    if (0.0..=1.0).contains(&t) {
        ((p.0 - a.0) * n.0 + (p.1 - a.1) * n.1).abs()
    } else {
        let tc = t.clamp(0.0, 1.0);
        let (ex, ey) = (p.0 - (a.0 + dxy.0 * tc), p.1 - (a.1 + dxy.1 * tc));
        (ex * ex + ey * ey).sqrt()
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
    thread_local! {
        static CACHE: std::cell::RefCell<(usize, usize, u32, Vec<u8>)> =
            const { std::cell::RefCell::new((0, 0, 0, Vec::new())) };
    }
    CACHE.with(|cell| {
        let mut c = cell.borrow_mut();
        let bytes = fb.w * fb.h * 4;
        if c.0 != fb.w || c.1 != fb.h || c.2 != pal_h || c.3.len() != bytes {
            fb.fill_bg(super::color_rgb(pal.panel));
            render_cockpit_backdrop_fresh(fb);
            c.0 = fb.w;
            c.1 = fb.h;
            c.2 = pal_h;
            c.3.clear();
            c.3.extend_from_slice(&fb.rgba[..bytes]);
        } else {
            fb.rgba[..bytes].copy_from_slice(&c.3);
        }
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

#[inline(always)]
fn blend_span2(row: &mut [u8], x: usize, w: usize, sr: u32, sg: u32, sb: u32, a: u32) {
    let inv = 256 - a;
    let (ar, ag, ab) = (sr * a, sg * a, sb * a);
    let end = (x + 2).min(w);
    for px in row[x * 4..end * 4].as_chunks_mut::<4>().0 {
        px[0] = ((u32::from(px[0]) * inv + ar) >> 8) as u8;
        px[1] = ((u32::from(px[1]) * inv + ag) >> 8) as u8;
        px[2] = ((u32::from(px[2]) * inv + ab) >> 8) as u8;
        px[3] = 255;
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
