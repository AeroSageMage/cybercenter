//! Zero-allocation fixed-point terminal transition FX and CRT scanline processor.
use crate::palette::Palette;
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::FRAC_PI_2;

#[derive(Clone, Copy)]
enum Ease {
    SineOut,
    QuadOut,
}

impl Ease {
    #[inline(always)]
    fn apply(self, t: f32) -> f32 {
        let u = t.clamp(0.0, 1.0);
        match self {
            Self::SineOut => (u * FRAC_PI_2).sin(),
            Self::QuadOut => 1.0 - (1.0 - u) * (1.0 - u),
        }
    }
}

#[derive(Clone, Copy)]
struct SweepFx {
    area: Rect,
    vertical: bool,
    grad: u16,
    rand: u16,
    base: [u8; 3],
    seed: u32,
    elapsed_ms: u32,
    duration_ms: u32,
    ease: Ease,
}

#[derive(Clone, Copy)]
struct FadeFx {
    area: Rect,
    base: [u8; 3],
    elapsed_ms: u32,
    duration_ms: u32,
}

#[derive(Clone, Copy)]
struct PulseFx {
    area: Rect,
    target: [u8; 3],
    strength: u16,
    elapsed_ms: u32,
    duration_ms: u32,
}

#[derive(Default)]
pub struct FxEngine {
    boot: Option<SweepFx>,
    switch: Option<SweepFx>,
    focus: Option<FadeFx>,
    pulse: Option<PulseFx>,
}

impl FxEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn trigger_boot(&mut self, area: Rect, palette: Palette, seed: u32) {
        self.boot = Some(SweepFx {
            area,
            vertical: true,
            grad: 16,
            rand: 4,
            base: color_to_rgb(palette.base),
            seed,
            elapsed_ms: 0,
            duration_ms: 560,
            ease: Ease::SineOut,
        });
    }

    pub fn trigger_theme(&mut self, area: Rect, palette: Palette, seed: u32) {
        self.switch = Some(SweepFx {
            area,
            vertical: false,
            grad: 26,
            rand: 6,
            base: color_to_rgb(palette.base),
            seed,
            elapsed_ms: 0,
            duration_ms: 680,
            ease: Ease::SineOut,
        });
    }

    pub fn trigger_switch(&mut self, area: Rect, palette: Palette, seed: u32) {
        self.switch = Some(SweepFx {
            area,
            vertical: false,
            grad: 18,
            rand: 4,
            base: color_to_rgb(palette.base),
            seed,
            elapsed_ms: 0,
            duration_ms: 440,
            ease: Ease::QuadOut,
        });
    }

    pub fn trigger_focus(&mut self, area: Rect, palette: Palette) {
        self.focus = Some(FadeFx {
            area,
            base: color_to_rgb(palette.base),
            elapsed_ms: 0,
            duration_ms: 260,
        });
    }

    pub fn trigger_pulse(&mut self, area: Rect, critical: bool) {
        self.pulse = Some(PulseFx {
            area,
            target: if critical {
                [255, 160, 130]
            } else {
                [210, 255, 220]
            },
            strength: if critical { 92 } else { 54 },
            elapsed_ms: 0,
            duration_ms: 220,
        });
    }

    pub fn is_active(&self) -> bool {
        self.boot.is_some() || self.switch.is_some() || self.focus.is_some() || self.pulse.is_some()
    }

    pub fn clear(&mut self) {
        self.boot = None;
        self.switch = None;
        self.focus = None;
        self.pulse = None;
    }

    pub fn process(
        &mut self,
        dt_ms: u32,
        buf: &mut Buffer,
        area: Rect,
        enabled: bool,
        reduced_color: bool,
    ) {
        if !enabled || reduced_color {
            if self.is_active() {
                self.clear();
            }
            return;
        }
        if !self.is_active() {
            return;
        }
        step_sweep(&mut self.boot, dt_ms, buf, area);
        step_sweep(&mut self.switch, dt_ms, buf, area);
        step_fade(&mut self.focus, dt_ms, buf, area);
        step_pulse(&mut self.pulse, dt_ms, buf, area);
    }
}

fn step_sweep(slot: &mut Option<SweepFx>, dt_ms: u32, buf: &mut Buffer, fallback: Rect) {
    let Some(fx) = slot.as_mut() else {
        return;
    };
    fx.elapsed_ms = fx.elapsed_ms.saturating_add(dt_ms);
    if fx.elapsed_ms >= fx.duration_ms {
        *slot = None;
        return;
    }
    let progress = fx.ease.apply(fx.elapsed_ms as f32 / fx.duration_ms as f32);
    let target = if fx.area.is_empty() {
        fallback
    } else {
        fx.area
    };
    apply_sweep(buf, target, *fx, progress);
}

#[inline(always)]
fn cell_jitter(seed: u32, x: u16, y: u16, span: u16) -> i32 {
    if span == 0 {
        return 0;
    }
    let mut h =
        seed ^ (u32::from(x).wrapping_mul(0x9e37_79b1)) ^ (u32::from(y).wrapping_mul(0x85eb_ca77));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h % u32::from(span + 1)) as i32
}

fn apply_sweep(buf: &mut Buffer, area: Rect, fx: SweepFx, progress: f32) {
    let clipped = area.intersection(buf.area);
    if clipped.is_empty() {
        return;
    }
    let axis_len = i32::from(if fx.vertical {
        clipped.height
    } else {
        clipped.width
    });
    let grad = i32::from(fx.grad.max(1));
    let rand = i32::from(fx.rand);
    let front = (progress * (axis_len + grad + rand) as f32) as i32;
    let buf_w = usize::from(buf.area.width);
    let x0 = usize::from(clipped.left() - buf.area.x);
    let x1 = x0 + usize::from(clipped.width);
    for y in clipped.top()..clipped.bottom() {
        let row = usize::from(y - buf.area.y) * buf_w;
        let ry = i32::from(y - clipped.top());
        for (off, cell) in buf.content[row + x0..row + x1].iter_mut().enumerate() {
            let pos = if fx.vertical { ry } else { off as i32 };
            let jitter = cell_jitter(fx.seed, off as u16, y, fx.rand);
            let dist = pos + jitter - (front - grad);
            if dist <= 0 {
                continue;
            }
            let mask = if dist >= grad {
                256u16
            } else {
                ((dist as u32 * 256) / grad as u32) as u16
            };
            blend_cell_to(cell, fx.base, mask);
        }
    }
}

fn step_fade(slot: &mut Option<FadeFx>, dt_ms: u32, buf: &mut Buffer, fallback: Rect) {
    let Some(fx) = slot.as_mut() else {
        return;
    };
    fx.elapsed_ms = fx.elapsed_ms.saturating_add(dt_ms);
    if fx.elapsed_ms >= fx.duration_ms {
        *slot = None;
        return;
    }
    let progress = Ease::SineOut.apply(fx.elapsed_ms as f32 / fx.duration_ms as f32);
    let mask = ((1.0 - progress) * 256.0).round() as u16;
    if mask == 0 {
        return;
    }
    let clipped = (if fx.area.is_empty() {
        fallback
    } else {
        fx.area
    })
    .intersection(buf.area);
    let buf_w = usize::from(buf.area.width);
    let x0 = usize::from(clipped.left() - buf.area.x);
    let x1 = x0 + usize::from(clipped.width);
    for y in clipped.top()..clipped.bottom() {
        let row = usize::from(y - buf.area.y) * buf_w;
        for cell in &mut buf.content[row + x0..row + x1] {
            cell.fg = mix_color_u8(cell.fg, fx.base, mask);
        }
    }
}

fn step_pulse(slot: &mut Option<PulseFx>, dt_ms: u32, buf: &mut Buffer, fallback: Rect) {
    let Some(fx) = slot.as_mut() else {
        return;
    };
    fx.elapsed_ms = fx.elapsed_ms.saturating_add(dt_ms);
    if fx.elapsed_ms >= fx.duration_ms {
        *slot = None;
        return;
    }
    let u = fx.elapsed_ms as f32 / fx.duration_ms as f32;
    let wave = (u * std::f32::consts::PI).sin().clamp(0.0, 1.0);
    let mask = (wave * f32::from(fx.strength)).round() as u16;
    if mask == 0 {
        return;
    }
    let clipped = (if fx.area.is_empty() {
        fallback
    } else {
        fx.area
    })
    .intersection(buf.area);
    let buf_w = usize::from(buf.area.width);
    let x0 = usize::from(clipped.left() - buf.area.x);
    let x1 = x0 + usize::from(clipped.width);
    for y in clipped.top()..clipped.bottom() {
        let row = usize::from(y - buf.area.y) * buf_w;
        for cell in &mut buf.content[row + x0..row + x1] {
            cell.fg = mix_color_u8(cell.fg, fx.target, mask);
        }
    }
}

#[inline(always)]
fn blend_cell_to(cell: &mut ratatui::buffer::Cell, base: [u8; 3], mask: u16) {
    if mask >= 256 {
        let c = Color::Rgb(base[0], base[1], base[2]);
        cell.fg = c;
        cell.bg = c;
        return;
    }
    cell.fg = mix_color_u8(cell.fg, base, mask);
    cell.bg = mix_color_u8(cell.bg, base, mask);
}

#[inline(always)]
fn mix_color_u8(color: Color, target: [u8; 3], alpha_256: u16) -> Color {
    let [r, g, b] = color_to_rgb(color);
    let inv = 256u16.saturating_sub(alpha_256);
    Color::Rgb(
        ((u16::from(r) * inv + u16::from(target[0]) * alpha_256 + 128) >> 8) as u8,
        ((u16::from(g) * inv + u16::from(target[1]) * alpha_256 + 128) >> 8) as u8,
        ((u16::from(b) * inv + u16::from(target[2]) * alpha_256 + 128) >> 8) as u8,
    )
}

#[inline(always)]
fn color_to_rgb(color: Color) -> [u8; 3] {
    match color {
        Color::Rgb(r, g, b) => [r, g, b],
        Color::Black | Color::Reset => [0, 0, 0],
        Color::Red => [128, 0, 0],
        Color::Green => [0, 128, 0],
        Color::Yellow => [128, 128, 0],
        Color::Blue => [0, 0, 128],
        Color::Magenta => [128, 0, 128],
        Color::Cyan => [0, 128, 128],
        Color::Gray => [192, 192, 192],
        Color::DarkGray => [128, 128, 128],
        Color::LightRed => [255, 0, 0],
        Color::LightGreen => [0, 255, 0],
        Color::LightYellow => [255, 255, 0],
        Color::LightBlue => [0, 0, 255],
        Color::LightMagenta => [255, 0, 255],
        Color::LightCyan => [0, 255, 255],
        Color::White => [255, 255, 255],
        Color::Indexed(i) => indexed_rgb(i),
    }
}

fn indexed_rgb(i: u8) -> [u8; 3] {
    if i < 16 {
        const ANSI16: [[u8; 3]; 16] = [
            [0, 0, 0],
            [128, 0, 0],
            [0, 128, 0],
            [128, 128, 0],
            [0, 0, 128],
            [128, 0, 128],
            [0, 128, 128],
            [192, 192, 192],
            [128, 128, 128],
            [255, 0, 0],
            [0, 255, 0],
            [255, 255, 0],
            [0, 0, 255],
            [255, 0, 255],
            [0, 255, 255],
            [255, 255, 255],
        ];
        ANSI16[usize::from(i)]
    } else if i < 232 {
        let n = i - 16;
        let ch = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
        [ch(n / 36), ch((n / 6) % 6), ch(n % 6)]
    } else {
        let g = 8 + (i - 232) * 10;
        [g, g, g]
    }
}

pub fn apply_scanlines(
    buf: &mut Buffer,
    area: Rect,
    palette: Palette,
    enabled: bool,
    reduced_color: bool,
) {
    apply_scanlines_skip(buf, area, palette, enabled, reduced_color, &[]);
}

#[inline(always)]
fn in_skip_spans(x: u16, spans: &[(u16, u16)]) -> bool {
    spans.iter().any(|&(l, r)| x >= l && x < r)
}

fn collect_row_spans(skip: &[Rect], y: u16, out: &mut [(u16, u16); 16]) -> usize {
    let mut n = 0;
    for r in skip {
        if y >= r.top() && y < r.bottom() && n < out.len() {
            out[n] = (r.left(), r.right());
            n += 1;
        }
    }
    n
}

pub fn apply_scanlines_skip(
    buf: &mut Buffer,
    area: Rect,
    palette: Palette,
    enabled: bool,
    reduced_color: bool,
    skip: &[Rect],
) {
    if !enabled || reduced_color {
        return;
    }
    let clipped = area.intersection(buf.area);
    if clipped.is_empty() {
        return;
    }
    let [br, bg, bb] = color_to_rgb(palette.base);
    let buf_w = usize::from(buf.area.width);
    let x0 = usize::from(clipped.left() - buf.area.x);
    let x1 = x0 + usize::from(clipped.width);
    let mut spans = [(0u16, 0u16); 16];
    let mut y = clipped.top() | 1;
    while y < clipped.bottom() {
        let n = collect_row_spans(skip, y, &mut spans);
        let row = usize::from(y - buf.area.y) * buf_w;
        scanline_row(
            &mut buf.content[row + x0..row + x1],
            clipped.left(),
            &spans[..n],
            [br, bg, bb],
        );
        y = y.saturating_add(2);
    }
}

fn scanline_row(
    slice: &mut [ratatui::buffer::Cell],
    left: u16,
    spans: &[(u16, u16)],
    base: [u8; 3],
) {
    if spans.is_empty() {
        for cell in slice {
            cell.bg = scanline_rgb(cell.bg, base[0], base[1], base[2]);
        }
        return;
    }
    for (off, cell) in slice.iter_mut().enumerate() {
        if !in_skip_spans(left + off as u16, spans) {
            cell.bg = scanline_rgb(cell.bg, base[0], base[1], base[2]);
        }
    }
}

#[inline(always)]
fn scanline_rgb(color: Color, base_r: u8, base_g: u8, base_b: u8) -> Color {
    let [r, g, b] = color_to_rgb(color);
    Color::Rgb(
        blend_channel(r, base_r),
        blend_channel(g, base_g),
        blend_channel(b, base_b),
    )
}

#[cfg(test)]
fn scanline_bg(color: Color, base: Color) -> Color {
    let [br, bg, bb] = color_to_rgb(base);
    scanline_rgb(color, br, bg, bb)
}

#[inline(always)]
fn blend_channel(color: u8, base: u8) -> u8 {
    ((u16::from(color) * 215 + u16::from(base) * 41 + 128) >> 8) as u8
}

#[cfg(test)]
mod tests {
    use ratatui::style::Style;

    use super::*;
    use crate::palette::ThemeId;

    fn area() -> Rect {
        Rect::new(0, 0, 12, 8)
    }

    fn solid_buffer() -> Buffer {
        let mut buf = Buffer::empty(area());
        for cell in &mut buf.content {
            cell.set_symbol("x");
            cell.set_style(
                Style::default()
                    .fg(Color::White)
                    .bg(Color::Rgb(80, 90, 100)),
            );
        }
        buf
    }

    fn palette() -> Palette {
        ThemeId::PhosphorMint.palette()
    }

    #[test]
    fn engine_starts_inactive_and_triggers_activate_it() {
        let mut engine = FxEngine::default();
        assert!(!engine.is_active());
        engine.trigger_boot(area(), palette(), 7);
        assert!(engine.is_active());
    }

    #[test]
    fn boot_transitions_are_deterministic_for_a_seed() {
        let mut left_buffer = solid_buffer();
        let mut right_buffer = left_buffer.clone();
        let mut left = FxEngine::new();
        let mut right = FxEngine::new();
        left.trigger_boot(area(), palette(), 42);
        right.trigger_boot(area(), palette(), 42);
        for _ in 0..4 {
            left.process(33, &mut left_buffer, area(), true, false);
            right.process(33, &mut right_buffer, area(), true, false);
        }
        assert_eq!(left_buffer, right_buffer);
        assert_ne!(left_buffer, solid_buffer());
    }

    #[test]
    fn switch_transitions_are_deterministic_for_a_seed() {
        let mut first_buffer = solid_buffer();
        let mut second_buffer = first_buffer.clone();
        let mut first = FxEngine::new();
        let mut second = FxEngine::new();
        first.trigger_switch(area(), palette(), 99);
        second.trigger_switch(area(), palette(), 99);
        first.process(60, &mut first_buffer, area(), true, false);
        second.process(60, &mut second_buffer, area(), true, false);
        assert_eq!(first_buffer, second_buffer);
        assert_ne!(first_buffer, solid_buffer());
    }

    #[test]
    fn focus_and_pulse_effects_complete_in_bounded_time() {
        let mut buffer = solid_buffer();
        let mut engine = FxEngine::new();
        engine.trigger_focus(area(), palette());
        engine.trigger_pulse(area(), true);
        assert!(engine.is_active());
        engine.process(320, &mut buffer, area(), true, false);
        assert!(!engine.is_active());
    }

    #[test]
    fn disabled_processing_leaves_buffer_unchanged() {
        let mut buffer = solid_buffer();
        let before = buffer.clone();
        let mut engine = FxEngine::new();
        engine.trigger_focus(area(), palette());
        engine.process(130, &mut buffer, area(), false, false);
        assert_eq!(buffer, before);
        assert!(!engine.is_active());
    }

    #[test]
    fn reduced_color_processing_leaves_buffer_unchanged() {
        let mut buffer = solid_buffer();
        let before = buffer.clone();
        let mut engine = FxEngine::new();
        engine.trigger_pulse(area(), false);
        engine.process(220, &mut buffer, area(), true, true);
        assert_eq!(buffer, before);
        assert!(!engine.is_active());
    }

    #[test]
    fn scanlines_darken_only_odd_rows_and_preserve_foreground() {
        let mut palette = palette();
        palette.base = Color::Rgb(0, 0, 0);
        let mut buf = Buffer::empty(Rect::new(0, 0, 3, 3));
        for cell in &mut buf.content {
            cell.fg = Color::Rgb(210, 220, 230);
            cell.bg = Color::Rgb(200, 100, 50);
        }
        apply_scanlines(&mut buf, Rect::new(0, 0, 3, 3), palette, true, false);
        assert_eq!(buf[(0, 0)].bg, Color::Rgb(200, 100, 50));
        assert_eq!(buf[(0, 1)].bg, Color::Rgb(168, 84, 42));
        assert_eq!(buf[(0, 2)].bg, Color::Rgb(200, 100, 50));
        assert_eq!(buf[(0, 1)].fg, Color::Rgb(210, 220, 230));
    }

    #[test]
    fn scanlines_are_inert_when_disabled_or_reduced_color() {
        let mut disabled = solid_buffer();
        let mut reduced = disabled.clone();
        let before = disabled.clone();
        apply_scanlines(&mut disabled, area(), palette(), false, false);
        apply_scanlines(&mut reduced, area(), palette(), true, true);
        assert_eq!(disabled, before);
        assert_eq!(reduced, before);
    }

    #[test]
    fn scanlines_clip_to_buffer_and_requested_area() {
        let mut palette = palette();
        palette.base = Color::Rgb(0, 0, 0);
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 4));
        for cell in &mut buf.content {
            cell.bg = Color::Rgb(100, 100, 100);
        }
        apply_scanlines(&mut buf, Rect::new(2, 1, 8, 8), palette, true, false);
        assert_eq!(buf[(1, 1)].bg, Color::Rgb(100, 100, 100));
        assert_eq!(buf[(2, 1)].bg, Color::Rgb(84, 84, 84));
        assert_eq!(buf[(2, 3)].bg, Color::Rgb(84, 84, 84));
    }

    #[test]
    fn scanline_blend_moves_colors_toward_base() {
        assert_eq!(
            scanline_bg(Color::Rgb(100, 100, 100), Color::Rgb(0, 0, 0)),
            Color::Rgb(84, 84, 84)
        );
        assert_eq!(
            scanline_bg(Color::Black, Color::Rgb(10, 20, 30)),
            Color::Rgb(2, 3, 5)
        );
    }

    #[test]
    fn theme_transition_stays_visible_and_is_deterministic() {
        let mut a = FxEngine::new();
        let mut b = FxEngine::new();
        a.trigger_theme(area(), palette(), 77);
        b.trigger_theme(area(), palette(), 77);
        let mut ba = solid_buffer();
        let mut bb = solid_buffer();
        a.process(300, &mut ba, area(), true, false);
        b.process(300, &mut bb, area(), true, false);
        assert_eq!(ba, bb);
        assert!(a.is_active(), "theme sweep must still be visible at 300ms");
        a.process(500, &mut ba, area(), true, false);
        assert!(!a.is_active(), "theme sweep must complete within 800ms");
    }
}
