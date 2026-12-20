//! Shared zero-allocation UI, camera, click hit-testing, and HOLOCORE v3 spline
//! utilities powering Wave 2–4 operator, cyber-infrastructure, and physical observatories.

use crate::{
    holo::{color_rgb, fb::PixelFb, stage25d},
    keymap::WidgetOp,
    palette::Palette,
    theme::{self, BAR, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

pub(crate) const RAIL_W: u16 = 34;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ExtCtrl {
    pub view: u8,
    pub item: usize,
    pub pinned: bool,
    pub flag: u8,
    pub zoom: i8,
    pub mask: u16,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExtClick {
    View(u8),
    Item(usize),
    ToggleTour,
    Verb,
    ToggleBit(u8),
}

impl ExtCtrl {
    pub fn zoom_factor(self) -> f32 {
        match self.zoom {
            ..=-2 => 0.72,
            -1 => 0.85,
            0 => 1.0,
            1 => 1.25,
            2 => 1.55,
            3 => 1.9,
            _ => 2.3,
        }
    }

    pub fn resolved_item(self, len: usize, tick: u64, dwell: u64) -> usize {
        if len == 0 {
            return 0;
        }
        if self.pinned {
            return self.item % len;
        }
        ((tick / dwell.max(1)) as usize) % len
    }

    pub fn active_mask(self, bits: u8) -> u16 {
        let all = (1u16 << bits.min(15)) - 1;
        if self.mask == 0 { all } else { self.mask & all }
    }

    pub fn action(&mut self, op: WidgetOp, len: usize, tick: u64) {
        match op {
            WidgetOp::Tab(d) => self.step_view(d),
            WidgetOp::View => self.view = (self.view + 1) % 3,
            WidgetOp::Item(d) => self.step_item(d, len, tick),
            WidgetOp::Tour => self.toggle_tour(len, tick),
            WidgetOp::Verb => self.flag = self.flag.wrapping_add(1),
            WidgetOp::Zoom(d) => self.zoom = (self.zoom + d).clamp(-2, 4),
            WidgetOp::Orbit(_, _) => {}
        }
    }

    pub(crate) fn apply_click(&mut self, click: ExtClick, len: usize, tick: u64) {
        match click {
            ExtClick::View(v) => self.view = v % 3,
            ExtClick::Item(idx) if len > 0 => {
                self.item = idx % len;
                self.pinned = true;
            }
            ExtClick::ToggleTour => self.toggle_tour(len, tick),
            ExtClick::Verb => self.flag = self.flag.wrapping_add(1),
            ExtClick::ToggleBit(b) => self.toggle_bit(b),
            ExtClick::Item(_) => {}
        }
    }

    fn step_view(&mut self, delta: i8) {
        self.view = if delta < 0 {
            (self.view + 2) % 3
        } else {
            (self.view + 1) % 3
        };
    }

    fn step_item(&mut self, delta: i8, len: usize, tick: u64) {
        if len == 0 {
            return;
        }
        let cur = self.resolved_item(len, tick, 90);
        let step = if delta >= 0 { 1 } else { len - 1 };
        self.item = (cur + step) % len;
        self.pinned = true;
    }

    fn toggle_tour(&mut self, len: usize, tick: u64) {
        if self.pinned {
            self.pinned = false;
        } else {
            self.item = self.resolved_item(len, tick, 90);
            self.pinned = true;
        }
    }

    fn toggle_bit(&mut self, bit: u8) {
        let m = self.active_mask(8);
        let next = m ^ (1u16 << bit.min(14));
        if next != 0 {
            self.mask = next;
        }
    }
}

pub(crate) fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

#[allow(dead_code)]
pub(crate) fn heat_rgb(pal: Palette, norm: f32) -> [u8; 3] {
    let idx = ((norm.clamp(0.0, 1.0) * 6.0).round() as usize).min(6);
    color_rgb(pal.heat[idx])
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    title: &str,
    pills: [&str; 3],
    active: u8,
    badge: &str,
    badge_color: Color,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, title, bold(TEAL));
    if r.width >= 76 {
        let mut x = head.x + 28;
        for (i, label) in pills.iter().enumerate() {
            let w = label.len() as u16;
            if x + w >= head.x + head.width.saturating_sub(14) {
                break;
            }
            write(
                buf,
                Rect::new(x, head.y, w, 1),
                label,
                pill_style(active == i as u8),
            );
            x += w + 1;
        }
    }
    if r.width >= 104 {
        right(buf, head, badge, bold(badge_color));
    }
}

pub(crate) fn split_body(r: Rect) -> (Rect, Option<Rect>) {
    let body = Rect::new(r.x, r.y + 2, r.width, r.height.saturating_sub(2));
    if body.width >= 78 {
        let main_w = body.width.saturating_sub(RAIL_W);
        (
            Rect::new(body.x, body.y, main_w, body.height),
            Some(Rect::new(body.x + main_w, body.y, RAIL_W, body.height)),
        )
    } else {
        (body, None)
    }
}

pub(crate) fn pick_standard(
    r: Rect,
    col: u16,
    row_y: u16,
    pills: [&str; 3],
    rail_item_y0: u16,
    rail_stride: u16,
    max_items: usize,
) -> Option<ExtClick> {
    if row_y == r.y {
        return pick_header_pill(r, col, pills);
    }
    if row_y == r.y + 1 && col >= r.x + r.width.saturating_sub(18) {
        return Some(ExtClick::ToggleTour);
    }
    let (_, rail) = split_body(r);
    let rail = rail?;
    if col >= rail.x && col < rail.x + rail.width && row_y >= rail.y + rail_item_y0 {
        let idx = ((row_y - (rail.y + rail_item_y0)) / rail_stride.max(1)) as usize;
        if idx < max_items {
            return Some(ExtClick::Item(idx));
        }
    }
    None
}

fn pick_header_pill(r: Rect, col: u16, pills: [&str; 3]) -> Option<ExtClick> {
    let mut x = r.x + 28;
    for (i, label) in pills.iter().enumerate() {
        let w = label.len() as u16;
        if col >= x && col < x + w {
            return Some(ExtClick::View(i as u8));
        }
        x += w + 1;
    }
    None
}

/// Evaluates and strokes a cubic Bezier glowing optical conduit with moving packet beads.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_bezier_conduit(
    fb: &mut PixelFb,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    rgb: [u8; 3],
    core: [u8; 3],
    phase: f32,
    beads: usize,
    hw: f32,
    alpha: f32,
) {
    const STEPS: usize = 20;
    let mut pts = [(0.0f32, 0.0f32); STEPS + 1];
    for (i, slot) in pts.iter_mut().enumerate() {
        let t = i as f32 / STEPS as f32;
        *slot = cubic_bezier(p0, p1, p2, p3, t);
    }
    for seg in pts.windows(2) {
        fb.line_aa(seg[0], seg[1], rgb, hw, hw * 2.1, alpha, true);
    }
    if beads == 0 {
        return;
    }
    for k in 0..beads {
        let t = (phase + k as f32 / beads as f32).rem_euclid(1.0);
        let (bx, by) = cubic_bezier(p0, p1, p2, p3, t);
        fb.dot_glow(bx, by, rgb, 1.5, 4.5, 0.92, true);
        fb.pixel_blip(bx, by, rgb, core, 1);
    }
}

#[inline]
pub(crate) fn cubic_bezier(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    let b0 = uu * u;
    let b1 = 3.0 * uu * t;
    let b2 = 3.0 * u * tt;
    let b3 = tt * t;
    (
        b0 * p0.0 + b1 * p1.0 + b2 * p2.0 + b3 * p3.0,
        b0 * p0.1 + b1 * p1.1 + b2 * p2.1 + b3 * p3.1,
    )
}

/// Draws a standard dark holographic chamber backdrop with subtle horizon vignette & calibration rails.
pub(crate) fn draw_chamber_backdrop(fb: &mut PixelFb, pal: Palette) {
    let base = color_rgb(pal.base);
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let primary = color_rgb(pal.primary);
    fb.fill_bg(base);
    stage25d::fill_bayer_band(fb, 0, fb.h / 4, grid, 0.22, 24);
    stage25d::fill_bayer_band(fb, fb.h * 3 / 4, fb.h, grid, 0.28, 30);
    stage25d::draw_chamber_frame(fb, edge, primary);
}

/// Safe `f32` wrapper around `PixelFb::fill_rect_over`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_rect_f(
    fb: &mut PixelFb,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    let x0 = x.max(0.0) as usize;
    let y0 = y.max(0.0) as usize;
    let wi = w.max(0.0) as usize;
    let hi = h.max(0.0) as usize;
    if wi > 0 && hi > 0 {
        fb.fill_rect_over(x0, y0, wi, hi, rgb, alpha);
    }
}

/// Shared zero-allocation Kitty/HOLOCORE v3 panel renderer with cached chamber backdrop.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn render_holo_pane(
    area: Rect,
    tag: u16,
    sig: u64,
    pal: Palette,
    backdrop_params: u64,
    bg_extra: impl FnOnce(&mut PixelFb, Palette),
    draw: impl FnOnce(&mut PixelFb, Palette),
) -> bool {
    let mut bg_extra = Some(bg_extra);
    let mut draw = Some(draw);
    render_holo_pane_in(
        area,
        tag,
        sig,
        pal,
        backdrop_params,
        &mut |fb, pal| {
            bg_extra.take().expect("pane backdrop closure consumed")(fb, pal);
        },
        &mut |fb, pal| {
            draw.take().expect("pane draw closure consumed")(fb, pal);
        },
    )
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn render_holo_pane_in(
    area: Rect,
    tag: u16,
    sig: u64,
    pal: Palette,
    backdrop_params: u64,
    bg_extra: &mut dyn FnMut(&mut PixelFb, Palette),
    draw: &mut dyn FnMut(&mut PixelFb, Palette),
) -> bool {
    let key_base = (tag, crate::holo::palette_hash(pal), backdrop_params);
    if crate::holo::kitty::render_panel(area, sig, |fb| {
        let key = crate::holo::cache::BackdropKey {
            tag: key_base.0,
            w: fb.w as u16,
            h: fb.h as u16,
            pal_hash: key_base.1,
            params: key_base.2,
        };
        crate::holo::cache::get_or_render(fb, key, false, |dst| {
            draw_chamber_backdrop(dst, pal);
            bg_extra(dst, pal);
        });
        draw(fb, pal);
    }) {
        crate::holo::register_rect(area);
        true
    } else {
        false
    }
}
