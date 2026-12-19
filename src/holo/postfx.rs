//! HOLOCORE Optical Post-FX:
//! 1. Opt-in SIMD/SWAR P31 CRT Phosphor Afterglow (`max(cur, bg + decay*(prev - bg))`)
//!    applied to RGBA32 panels before text overlay (auto-disabled in KittyDirect/SSH).
//! 2. Opt-in Optical Focus Loupe (2.5x circular magnifying glass reticle with machined bezel).

use super::fb::PixelFb;
use crate::theme;
use ratatui::layout::Rect;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PostFxConfig {
    pub afterglow: bool,
    pub decay_q8: u8,
    pub loupe: bool,
    pub loupe_cell: Option<(u16, u16)>,
}

impl Default for PostFxConfig {
    fn default() -> Self {
        Self {
            afterglow: false,
            decay_q8: 196,
            loupe: false,
            loupe_cell: None,
        }
    }
}

/// Blends previous frame persistence into `curr` decaying cleanly toward `bg`.
/// Resets persistence cleanly whenever dimensions change or persistence was cleared.
pub fn apply_afterglow(curr: &mut [u8], prev: &mut Vec<u8>, bg: [u8; 3], decay_q8: u8) {
    if curr.is_empty() {
        return;
    }
    if prev.len() != curr.len() {
        prev.resize(curr.len(), 0);
        prev.copy_from_slice(curr);
        return;
    }
    blend_afterglow_impl(curr, prev, bg, decay_q8);
}

fn blend_afterglow_impl(curr: &mut [u8], prev: &mut [u8], bg: [u8; 3], decay_q8: u8) {
    let decay = u16::from(decay_q8);
    let bg_r = u16::from(bg[0]);
    let bg_g = u16::from(bg[1]);
    let bg_b = u16::from(bg[2]);
    for (c, p) in curr
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(prev.as_chunks_mut::<4>().0.iter_mut())
    {
        let nr = decay_chan(c[0], p[0], bg_r, decay);
        let ng = decay_chan(c[1], p[1], bg_g, decay);
        let nb = decay_chan(c[2], p[2], bg_b, decay);
        c[0] = nr;
        c[1] = ng;
        c[2] = nb;
        p[0] = nr;
        p[1] = ng;
        p[2] = nb;
        p[3] = 255;
    }
}

#[inline(always)]
fn decay_chan(cur: u8, prv: u8, bg: u16, decay: u16) -> u8 {
    let p = u16::from(prv);
    let faded = if p > bg {
        bg + (((p - bg) * decay) >> 8)
    } else {
        p
    };
    cur.max(faded as u8)
}

/// Draws a circular 2.5x optical magnifying loupe centered at `cursor_cell` if inside `area`.
pub fn apply_loupe(
    fb: &mut PixelFb,
    area: Rect,
    cell_w: u16,
    cell_h: u16,
    cursor_cell: (u16, u16),
) {
    if fb.w < 48 || fb.h < 48 || area.width == 0 || area.height == 0 {
        return;
    }
    let (cx_cell, cy_cell) = cursor_cell;
    if cx_cell < area.x
        || cy_cell < area.y
        || cx_cell >= area.x + area.width
        || cy_cell >= area.y + area.height
    {
        return;
    }
    let rel_x = f32::from(cx_cell - area.x) + 0.5;
    let rel_y = f32::from(cy_cell - area.y) + 0.5;
    let cx = ((rel_x * f32::from(cell_w)) as i32).clamp(0, fb.w as i32 - 1);
    let cy = ((rel_y * f32::from(cell_h)) as i32).clamp(0, fb.h as i32 - 1);
    let radius = ((fb.w.min(fb.h) as i32) / 5).clamp(28, 86);
    render_loupe_circle(fb, cx, cy, radius);
}

fn render_loupe_circle(fb: &mut PixelFb, cx: i32, cy: i32, radius: i32) {
    let x0 = (cx - radius - 2).max(0);
    let y0 = (cy - radius - 2).max(0);
    let x1 = (cx + radius + 2).min(fb.w as i32 - 1);
    let y1 = (cy + radius + 2).min(fb.h as i32 - 1);
    let snap = capture_patch(fb, cx, cy, radius);
    let pal = theme::pal();
    let rim_rgb = super::color_rgb(pal.primary);
    let hi_rgb = super::color_rgb(pal.text);
    let r_f = radius as f32;
    for py in y0..=y1 {
        for px in x0..=x1 {
            paint_loupe_pixel(fb, &snap, (cx, cy, px, py), r_f, rim_rgb, hi_rgb);
        }
    }
}

struct PatchSnap {
    x0: i32,
    y0: i32,
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

fn capture_patch(fb: &PixelFb, cx: i32, cy: i32, radius: i32) -> PatchSnap {
    let half = (radius / 2) + 4;
    let x0 = (cx - half).max(0);
    let y0 = (cy - half).max(0);
    let x1 = (cx + half).min(fb.w as i32 - 1);
    let y1 = (cy + half).min(fb.h as i32 - 1);
    let w = (x1 - x0 + 1).max(1) as usize;
    let h = (y1 - y0 + 1).max(1) as usize;
    let mut rgba = vec![0u8; w * h * 4];
    for row in 0..h {
        let sy = (y0 as usize + row) * fb.w;
        let src_start = (sy + x0 as usize) * 4;
        let dst_start = row * w * 4;
        rgba[dst_start..dst_start + w * 4].copy_from_slice(&fb.rgba[src_start..src_start + w * 4]);
    }
    PatchSnap { x0, y0, w, h, rgba }
}

fn paint_loupe_pixel(
    fb: &mut PixelFb,
    snap: &PatchSnap,
    coords: (i32, i32, i32, i32),
    r_f: f32,
    rim_rgb: [u8; 3],
    hi_rgb: [u8; 3],
) {
    let (cx, cy, px, py) = coords;
    let dx = (px - cx) as f32;
    let dy = (py - cy) as f32;
    let dist = dx.hypot(dy);
    if dist > r_f + 2.0 {
        return;
    }
    let idx = (py as usize * fb.w + px as usize) * 4;
    if dist >= r_f - 1.6 {
        let edge = if dist >= r_f - 0.3 { rim_rgb } else { hi_rgb };
        fb.rgba[idx..idx + 3].copy_from_slice(&edge);
        fb.rgba[idx + 3] = 255;
        return;
    }
    let sx = (cx as f32 + dx * 0.40).round() as i32;
    let sy = (cy as f32 + dy * 0.40).round() as i32;
    let lx = (sx - snap.x0).clamp(0, snap.w as i32 - 1) as usize;
    let ly = (sy - snap.y0).clamp(0, snap.h as i32 - 1) as usize;
    let sidx = (ly * snap.w + lx) * 4;
    let crosshair = ((px == cx && dy.abs() > 5.0 && dy.abs() < 16.0)
        || (py == cy && dx.abs() > 5.0 && dx.abs() < 16.0)) as u8;
    if crosshair != 0 {
        fb.rgba[idx] = snap.rgba[sidx].saturating_add(rim_rgb[0] / 2);
        fb.rgba[idx + 1] = snap.rgba[sidx + 1].saturating_add(rim_rgb[1] / 2);
        fb.rgba[idx + 2] = snap.rgba[sidx + 2].saturating_add(rim_rgb[2] / 2);
    } else {
        fb.rgba[idx..idx + 3].copy_from_slice(&snap.rgba[sidx..sidx + 3]);
    }
    fb.rgba[idx + 3] = 255;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn afterglow_decays_cleanly_toward_background() {
        let bg = [10, 20, 24];
        let mut prev = Vec::new();
        let mut bright = vec![200, 240, 220, 255];
        apply_afterglow(&mut bright, &mut prev, bg, 180);
        assert_eq!(prev, vec![200, 240, 220, 255]);

        let mut dark = vec![10, 20, 24, 255];
        apply_afterglow(&mut dark, &mut prev, bg, 180);
        assert!(dark[0] > bg[0] && dark[0] < 200);
        assert!(dark[1] > bg[1] && dark[1] < 240);
    }

    #[test]
    fn loupe_runs_safely_within_panel_bounds() {
        let mut fb = PixelFb::default();
        fb.resize_fill_bg(120, 120, [10, 20, 24]);
        let area = Rect::new(0, 0, 12, 6);
        apply_loupe(&mut fb, area, 10, 20, (6, 3));
        assert_eq!(fb.rgba.len(), 120 * 120 * 4);
    }
}
