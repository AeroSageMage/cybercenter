//! HOLOCORE: dual-tier bespoke terminal graphics engine.
//! Tier 1 (Ghostty/Kitty/WezTerm): native HiDPI RGBA32 pixel framebuffer via Kitty Graphics Protocol (`z=-1`).
//! Tier 2 (non-Kitty/tmux/SSH/ASCII): razor-sharp 2x4 binary Braille + lossless `▀` half-blocks.
pub mod braille;
pub mod cache;
pub mod encode;
pub mod fb;
pub mod geo;
pub mod hud;
pub mod kitty;
pub mod mesh3d;
mod mesh3d_extra;
pub mod pip;
pub mod pool;
pub mod postfx;
pub mod stage25d;
pub mod vector;

use crate::{palette::Palette, theme};
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::Color,
};
use std::{cell::RefCell, sync::OnceLock};

pub const MAX_CELL_W: u16 = 300;
pub const MAX_CELL_H: u16 = 150;
pub const ONE: u16 = 4096;

/// Q4.12 unsigned linear-light RGB + energy/coverage tag (8 bytes, cache-line aligned).
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HdrPx {
    pub r: u16,
    pub g: u16,
    pub b: u16,
    pub energy: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendMode {
    AlphaOver,
    Additive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentMode {
    HdrQuadrant,
    ReducedColor,
    Ascii,
}

impl PresentMode {
    pub const fn from_flags(ascii: bool, reduced_color: bool) -> Self {
        if ascii {
            Self::Ascii
        } else if reduced_color {
            Self::ReducedColor
        } else {
            Self::HdrQuadrant
        }
    }

    pub fn for_ascii(ascii: bool) -> Self {
        Self::from_flags(ascii, reduced_color_flag())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerKey {
    pub kind: u8,
    pub sub_w: u16,
    pub sub_h: u16,
    pub palette_hash: u32,
    pub q_lat: i32,
    pub q_lon: i32,
    pub q_zoom: u32,
    pub utc_min: u32,
    pub flags: u8,
}

pub struct CachedLayer {
    pub key: LayerKey,
    pub px: Vec<HdrPx>,
    pub dirty: Vec<u64>,
}

/// 32-byte cache-aligned transformed 3D vertex for HoloMesh3D.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct XformVert {
    pub sx: f32,
    pub sy: f32,
    pub sz: f32,
    pub fresnel: f32,
    pub lambert: f32,
    pub u: f32,
    pub v: f32,
    pub _pad: f32,
}

/// Cached unit-sphere lookup entry for fast Globe / Solar rendering.
#[derive(Clone, Copy, Default)]
pub struct SphereTexel {
    pub nz: f32,
    pub lat_idx: u16,
    pub lon_idx: u16,
    pub rim: u16,
    pub angle_u16: u16,
    pub limb_u16: u16,
    pub inside: bool,
}

#[derive(Default)]
pub struct SphereLutCache {
    pub sub_w: u16,
    pub sub_h: u16,
    pub cells: Vec<SphereTexel>,
}

/// Pre-encoded terminal cell strip for 100%-static cached scenes (e.g. Lunar disc).
#[derive(Clone)]
pub struct EncodedCell {
    pub x: u16,
    pub y: u16,
    pub sym: &'static str,
    pub fg: Color,
    pub bg: Color,
}

#[derive(Default)]
pub struct EncodedCache {
    pub key: Option<LayerKey>,
    pub cells: Vec<EncodedCell>,
}

pub struct HoloCanvas {
    pub area: Rect,
    pub sub_w: usize,
    pub sub_h: usize,
    pub dirty_row_words: usize,
    pub base_rgb: [u8; 3],
    pub base_px: HdrPx,
    pub px: Vec<HdrPx>,
    pub dirty: Vec<u64>,
    pub zbuf: Vec<f32>,
    pub srgb_lut: &'static [u16; 256],
    pub lin_lut: &'static [u8; 4097],
    pub beam_lut: &'static [u16; 64],
}

impl Default for HoloCanvas {
    fn default() -> Self {
        Self {
            area: Rect::default(),
            sub_w: 0,
            sub_h: 0,
            dirty_row_words: 0,
            base_rgb: [11, 23, 25],
            base_px: HdrPx::default(),
            px: Vec::new(),
            dirty: Vec::new(),
            zbuf: Vec::new(),
            srgb_lut: srgb_to_lin_lut(),
            lin_lut: lin_to_srgb_lut(),
            beam_lut: vector::beam_lut(),
        }
    }
}

pub struct HoloContext {
    pub canvas: HoloCanvas,
    pub layers: [Option<CachedLayer>; 8],
    pub prev_layer_keys: [Option<LayerKey>; 8],
    pub moon_encoded: EncodedCache,
    pub moon_curve_encoded: EncodedCache,
    pub mesh_xform: Vec<XformVert>,
    pub trig_rows: Vec<(f64, f64)>,
    pub trig_cols: Vec<(f64, f64)>,
    pub sphere_lut: SphereLutCache,
}

impl Default for HoloContext {
    fn default() -> Self {
        Self {
            canvas: HoloCanvas::default(),
            layers: std::array::from_fn(|_| None),
            prev_layer_keys: [None; 8],
            moon_encoded: EncodedCache::default(),
            moon_curve_encoded: EncodedCache::default(),
            mesh_xform: Vec::new(),
            trig_rows: Vec::new(),
            trig_cols: Vec::new(),
            sphere_lut: SphereLutCache::default(),
        }
    }
}

thread_local! {
    static HOLO: RefCell<HoloContext> = RefCell::new(HoloContext::default());
    static HOLO_RECTS: RefCell<Vec<Rect>> = RefCell::new(Vec::with_capacity(16));
    static REDUCED_FLAG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn begin_frame(caps: kitty::GpuCaps, ascii: bool, reduced_color: bool, crt_scanlines: bool) {
    HOLO_RECTS.with(|r| r.borrow_mut().clear());
    REDUCED_FLAG.with(|f| f.set(reduced_color));
    kitty::begin_frame(caps, ascii, reduced_color, crt_scanlines);
}

/// Computes a fast 64-bit FNV-1a signature for GPU static-frame caching.
pub fn sig_hash(parts: &[u64]) -> u64 {
    let mut sig = Signature::new();
    for &part in parts {
        sig.push(part);
    }
    sig.finish()
}

/// Incremental signature so large inputs do not need a temporary allocation.
pub(crate) struct Signature(u64);

impl Signature {
    pub(crate) const fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    #[inline(always)]
    pub(crate) fn push(&mut self, part: u64) {
        self.0 = (self.0 ^ part).wrapping_mul(0x0000_0100_0000_01b3);
    }

    pub(crate) fn finish(self) -> u64 {
        if self.0 == 0 { 1 } else { self.0 }
    }
}

pub fn reduced_color_flag() -> bool {
    REDUCED_FLAG.with(std::cell::Cell::get)
}

pub fn register_rect(area: Rect) {
    if !area.is_empty() {
        HOLO_RECTS.with(|r| r.borrow_mut().push(area));
    }
}

pub fn skip_rects<R>(f: impl FnOnce(&[Rect]) -> R) -> R {
    HOLO_RECTS.with(|r| f(&r.borrow()))
}

pub fn with_context<R>(f: impl FnOnce(&mut HoloContext) -> R) -> R {
    HOLO.with(|ctx| f(&mut ctx.borrow_mut()))
}

pub fn with_canvas<R>(
    area: Rect,
    buf: &mut Buffer,
    mode: PresentMode,
    draw: impl FnOnce(&mut HoloCanvas) -> R,
) -> R {
    with_context(|ctx| {
        ctx.canvas.begin(area, theme::pal().panel);
        let out = draw(&mut ctx.canvas);
        ctx.canvas.present(buf, mode);
        out
    })
}

pub fn palette_hash(pal: Palette) -> u32 {
    let mut h = 0x811c_9dc5u32;
    for color in [
        pal.base,
        pal.panel,
        pal.bar,
        pal.night_bg,
        pal.grid,
        pal.edge,
        pal.primary,
        pal.secondary,
        pal.warn,
        pal.alert,
        pal.text,
    ] {
        let [r, g, b] = color_rgb(color);
        for byte in [r, g, b] {
            h = (h ^ u32::from(byte)).wrapping_mul(0x0100_0193);
        }
    }
    h
}

pub fn resolve_rgb(color: Color) -> [u8; 3] {
    color_rgb(theme::pal().remap_color(color))
}

pub fn color_rgb(color: Color) -> [u8; 3] {
    match color {
        Color::Rgb(r, g, b) => [r, g, b],
        other => match theme::pal().ink(other) {
            Color::Rgb(r, g, b) => [r, g, b],
            _ => [221, 236, 222],
        },
    }
}

/// Exact IEC 61966-2-1 sRGB -> Q4.12 linear LUT (strictly injective on all 0..=255).
fn srgb_to_lin_lut() -> &'static [u16; 256] {
    static LUT: OnceLock<[u16; 256]> = OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|i| {
            let n = i as f64 / 255.0;
            let lin = if n <= 0.04045 {
                n / 12.92
            } else {
                ((n + 0.055) / 1.055).powf(2.4)
            };
            (lin * f64::from(ONE)).round() as u16
        })
    })
}

/// Exact inverse Q4.12 linear -> 8-bit sRGB LUT (4 KiB L1-resident; 0..=255 round-trips bit-exact).
fn lin_to_srgb_lut() -> &'static [u8; 4097] {
    static LUT: OnceLock<[u8; 4097]> = OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|i| {
            let l = i as f64 / f64::from(ONE);
            let s = if l <= 0.003_130_8 {
                l * 12.92
            } else {
                1.055 * l.powf(1.0 / 2.4) - 0.055
            };
            (s * 255.0).round().clamp(0.0, 255.0) as u8
        })
    })
}

#[inline(always)]
pub fn srgb_to_hdr(rgb: [u8; 3], energy: u16) -> HdrPx {
    let lut = srgb_to_lin_lut();
    HdrPx {
        r: lut[usize::from(rgb[0])],
        g: lut[usize::from(rgb[1])],
        b: lut[usize::from(rgb[2])],
        energy,
    }
}

#[inline(always)]
pub fn color_to_hdr(color: Color) -> HdrPx {
    srgb_to_hdr(resolve_rgb(color), ONE)
}

/// Fast HDR Q4.12 -> 8-bit sRGB tone mapper using a hoisted LUT reference (zero OnceLock in loops).
#[inline(always)]
pub fn hdr_to_srgb_lut(px: HdrPx, lut: &[u8; 4097]) -> [u8; 3] {
    let peak = px.r.max(px.g).max(px.b);
    if peak <= ONE {
        return [
            lut[usize::from(px.r)],
            lut[usize::from(px.g)],
            lut[usize::from(px.b)],
        ];
    }
    let scale = (f32::from(ONE) * 1.15) / (f32::from(peak) + f32::from(ONE) * 0.15);
    let over = ((f32::from(peak - ONE)) / f32::from(ONE * 2)).clamp(0.0, 0.72);
    let map = |c: u16| -> u8 {
        let compressed = (f32::from(c) * scale).min(f32::from(ONE));
        let white_mix = compressed + (f32::from(ONE) - compressed) * over;
        lut[(white_mix as usize).min(usize::from(ONE))]
    };
    [map(px.r), map(px.g), map(px.b)]
}

#[inline(always)]
pub fn hdr_to_srgb(px: HdrPx) -> [u8; 3] {
    hdr_to_srgb_lut(px, lin_to_srgb_lut())
}

impl HoloCanvas {
    pub fn begin(&mut self, area: Rect, base_bg: Color) {
        let clamped = Rect::new(
            area.x,
            area.y,
            area.width.min(MAX_CELL_W),
            area.height.min(MAX_CELL_H),
        );
        self.area = clamped;
        self.sub_w = usize::from(clamped.width) * 2;
        self.sub_h = usize::from(clamped.height) * 2;
        self.dirty_row_words = usize::from(clamped.width).div_ceil(64);
        self.base_rgb = color_rgb(base_bg);
        self.base_px = srgb_to_hdr(self.base_rgb, 0);
        let total = self.sub_w * self.sub_h;
        self.px.resize(total, self.base_px);
        self.px[..total].fill(self.base_px);
        let words = usize::from(clamped.height) * self.dirty_row_words;
        self.dirty.resize(words, 0);
        self.dirty[..words].fill(0);
    }

    pub fn clear_zbuf(&mut self) {
        let total = self.sub_w * self.sub_h;
        self.zbuf.resize(total, f32::NEG_INFINITY);
        self.zbuf[..total].fill(f32::NEG_INFINITY);
    }

    /// Square virtual width (matches legacy Plot: 2 * terminal cols).
    #[inline(always)]
    pub fn width(&self) -> f64 {
        f64::from(self.area.width) * 2.0
    }

    /// Square virtual height (matches legacy Plot: 4 * terminal rows).
    #[inline(always)]
    pub fn height(&self) -> f64 {
        f64::from(self.area.height) * 4.0
    }

    /// The terminal cell corresponding to square virtual coordinates `(x, y)`.
    pub fn cell_at(&self, (x, y): (f64, f64)) -> Option<Position> {
        let (x, y) = (x.round(), y.round());
        if !(0.0..self.width()).contains(&x) || !(0.0..self.height()).contains(&y) {
            return None;
        }
        Some(Position::new(
            self.area.x + (x as u16) / 2,
            self.area.y + (y as u16) / 4,
        ))
    }

    #[inline(always)]
    pub fn mark_dirty_sub(&mut self, sx: usize, sy: usize) {
        let cy = sy >> 1;
        let cx = sx >> 1;
        self.dirty[cy * self.dirty_row_words + (cx >> 6)] |= 1u64 << (cx & 63);
    }

    /// Marks an entire horizontal subpixel span `[sx0, sx1_excl)` on row `sy` dirty in O(1) bit ops.
    #[inline(always)]
    pub fn mark_dirty_span(&mut self, sy: usize, sx0: usize, sx1_excl: usize) {
        if sy >= self.sub_h || sx0 >= sx1_excl || sx0 >= self.sub_w {
            return;
        }
        let cy = sy >> 1;
        let cx0 = sx0 >> 1;
        let cx1 = (sx1_excl.min(self.sub_w) - 1) >> 1;
        let row = cy * self.dirty_row_words;
        let w0 = cx0 >> 6;
        let w1 = cx1 >> 6;
        let lo_mask = !0u64 << (cx0 & 63);
        let hi_mask = !0u64 >> (63 - (cx1 & 63));
        if w0 == w1 {
            self.dirty[row + w0] |= lo_mask & hi_mask;
        } else {
            self.dirty[row + w0] |= lo_mask;
            for w in (w0 + 1)..w1 {
                self.dirty[row + w] = !0u64;
            }
            self.dirty[row + w1] |= hi_mask;
        }
    }

    #[inline(always)]
    pub fn blend_sub(&mut self, sx: usize, sy: usize, src: HdrPx, weight: u16, mode: BlendMode) {
        if sx >= self.sub_w || sy >= self.sub_h || weight == 0 {
            return;
        }
        let idx = sy * self.sub_w + sx;
        let dst = &mut self.px[idx];
        let w = u32::from(weight.min(ONE));
        match mode {
            BlendMode::Additive => {
                dst.r = dst.r.saturating_add(((u32::from(src.r) * w) >> 12) as u16);
                dst.g = dst.g.saturating_add(((u32::from(src.g) * w) >> 12) as u16);
                dst.b = dst.b.saturating_add(((u32::from(src.b) * w) >> 12) as u16);
                dst.energy = dst.energy.saturating_add(weight);
            }
            BlendMode::AlphaOver => {
                let inv = u32::from(ONE) - w;
                dst.r = ((u32::from(dst.r) * inv + u32::from(src.r) * w) >> 12) as u16;
                dst.g = ((u32::from(dst.g) * inv + u32::from(src.g) * w) >> 12) as u16;
                dst.b = ((u32::from(dst.b) * inv + u32::from(src.b) * w) >> 12) as u16;
                dst.energy = dst.energy.max(weight);
            }
        }
        self.mark_dirty_sub(sx, sy);
    }

    #[inline(always)]
    pub fn set_sub(&mut self, sx: usize, sy: usize, px: HdrPx) {
        if sx >= self.sub_w || sy >= self.sub_h {
            return;
        }
        self.px[sy * self.sub_w + sx] = px;
        self.mark_dirty_sub(sx, sy);
    }

    pub fn present(&self, buf: &mut Buffer, mode: PresentMode) {
        if self.area.is_empty() {
            return;
        }
        encode::present(self, buf, mode);
        if mode == PresentMode::HdrQuadrant {
            register_rect(self.area);
        }
    }
}

impl HoloContext {
    /// Blits a cached static layer on hit, or builds and stores it (reusing Vec capacity).
    pub fn use_cached_layer(&mut self, key: LayerKey, build: impl FnOnce(&mut HoloCanvas)) {
        let slot = usize::from(key.kind) & 7;
        if self.blit_cached_layer(slot, key) {
            return;
        }
        build(&mut self.canvas);
        self.store_cached_layer(slot, key);
    }

    /// Tries to blit a cached layer; returns `true` on hit.
    pub fn blit_cached_layer(&mut self, slot: usize, key: LayerKey) -> bool {
        let Some(layer) = self.layers[slot].as_ref().filter(|l| l.key == key) else {
            return false;
        };
        let total = self.canvas.sub_w * self.canvas.sub_h;
        if layer.px.len() != total || layer.dirty.len() != self.canvas.dirty.len() {
            return false;
        }
        self.canvas.px[..total].copy_from_slice(&layer.px);
        self.canvas.dirty.copy_from_slice(&layer.dirty);
        true
    }

    /// Stores the current canvas into `layers[slot]`, reusing existing heap allocations.
    pub fn store_cached_layer(&mut self, slot: usize, key: LayerKey) {
        let total = self.canvas.sub_w * self.canvas.sub_h;
        if let Some(layer) = &mut self.layers[slot] {
            layer.key = key;
            layer.px.clear();
            layer.px.extend_from_slice(&self.canvas.px[..total]);
            layer.dirty.clear();
            layer.dirty.extend_from_slice(&self.canvas.dirty);
        } else {
            self.layers[slot] = Some(CachedLayer {
                key,
                px: self.canvas.px[..total].to_vec(),
                dirty: self.canvas.dirty.clone(),
            });
        }
    }

    /// Returns `true` if `key` matches the previous frame for `slot` (2-frame stillness check).
    pub fn should_snapshot_moving(&mut self, slot: usize, key: LayerKey) -> bool {
        let same = self.prev_layer_keys[slot] == Some(key);
        self.prev_layer_keys[slot] = Some(key);
        same
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::ThemeId;

    #[test]
    fn linear_srgb_round_trips_all_theme_palette_colors() {
        for theme in ThemeId::ALL {
            let pal = theme.palette();
            for color in [
                pal.base,
                pal.panel,
                pal.night_bg,
                pal.grid,
                pal.primary,
                pal.secondary,
                pal.warn,
                pal.alert,
                pal.text,
            ] {
                let rgb = color_rgb(color);
                let out = hdr_to_srgb(srgb_to_hdr(rgb, ONE));
                assert_eq!(out, rgb, "round-trip mismatch for {rgb:?}");
            }
        }
    }

    #[test]
    fn hdr_additive_overdrive_desaturates_toward_white_hot() {
        let cyan = srgb_to_hdr([40, 220, 200], ONE);
        let hot = HdrPx {
            r: cyan.r.saturating_mul(4),
            g: cyan.g.saturating_mul(4),
            b: cyan.b.saturating_mul(4),
            energy: ONE * 4,
        };
        let out = hdr_to_srgb(hot);
        assert!(out[0] > 120 && out[1] > 235 && out[2] > 230);
    }

    #[test]
    fn empty_and_tiny_canvas_operations_never_panic() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 1, 1));
        with_canvas(Rect::default(), &mut buf, PresentMode::HdrQuadrant, |c| {
            vector::line_aa(
                c,
                (0.0, 0.0),
                (5.0, 5.0),
                theme::MINT,
                1.0,
                1.0,
                BlendMode::Additive,
            );
        });
        with_canvas(Rect::new(0, 0, 1, 1), &mut buf, PresentMode::Ascii, |c| {
            vector::dot_glow(c, 0.5, 0.5, theme::AMBER, 1.2, 1.0, BlendMode::Additive);
        });
        assert!(buf[(0, 0)].symbol().is_ascii());
    }
}
