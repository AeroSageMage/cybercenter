//! OPSEC MAINFRAME — multi-view Hollywood black-hat vs white-hat cyber defense engine.
//!
//! 6 interactive + auto-battling views sharing one zero-allocation simulation core:
//! 1. `Breach`   — Mainframe Firewall Citadel & Auto-Clicker Siege
//! 2. `Maze3d`   — First-Person 3D DDA Raycast Cyber-Maze Worm Hunt
//! 3. `Pipes4d`  — 4D Hyper-Pipes Cyberspace White Blood Cells vs Rogue Virus
//! 4. `Terminal` — Procedural Hacker Breach Terminal (Danger Red, Glitch, Klaxon, Live Patch)
//! 5. `ZeroDay`  — Holographic Kernel Memory Matrix (ROP/Heap Spray vs ASLR/Canary/DEP)
//! 6. `Onion`    — 3D Darknet Multi-Hop Onion Trace vs Honeypot/Sinkhole Counter-Trace

// Include the actual TAU sample. Its sine differs slightly from sin(0).
macro_rules! unit_circle {
    ($n:literal) => {{
        static TABLE: std::sync::OnceLock<[(f32, f32); $n + 1]> = std::sync::OnceLock::new();
        TABLE.get_or_init(|| {
            std::array::from_fn(|i| (i as f32 * std::f32::consts::TAU / $n as f32).sin_cos())
        })
    }};
}

pub mod breach;
pub mod maze3d;
pub mod onion;
pub mod pipes4d;
pub mod sim;
pub mod terminal;
pub mod zeroday;

pub use sim::{BattlePhase, BattleSnap, OpsecCtrl, OpsecMode};

use crate::{
    holo::{
        self, color_rgb,
        fb::{PixelFb, blend_px_glow as add_glow},
        kitty, palette_hash, sig_hash,
    },
    palette::Palette,
    scenes::SceneState,
    theme::{self, BAR, BASE, MUTED, fg, right, row, write},
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use std::cell::RefCell;

const LIMIT: usize = 320;

/// Theme-aware combat palette: danger always screams in high contrast (crimson on
/// non-red themes; scorching electric cyan on Crimson Ops so danger never blends in).
#[derive(Clone, Copy, Debug)]
pub struct OpsecColors {
    pub bg: [u8; 3],
    pub grid: [u8; 3],
    pub primary: [u8; 3],
    pub secondary: [u8; 3],
    pub warn: [u8; 3],
    pub danger: [u8; 3],
    pub danger_hot: [u8; 3],
    pub danger_dim: [u8; 3],
    pub patch: [u8; 3],
    pub white: [u8; 3],
    pub red_theme: bool,
}

impl OpsecColors {
    pub fn from_palette(pal: Palette) -> Self {
        let primary = color_rgb(pal.primary);
        let secondary = color_rgb(pal.secondary);
        let red_theme = primary[0] > primary[1].saturating_add(55)
            && primary[0] > primary[2].saturating_add(55);
        let (danger, danger_hot, danger_dim, patch) = if red_theme {
            ([0, 245, 255], [190, 255, 255], [10, 74, 92], [86, 255, 168])
        } else {
            ([255, 34, 56], [255, 138, 122], [92, 12, 22], primary)
        };
        Self {
            bg: color_rgb(pal.base),
            grid: color_rgb(pal.grid),
            primary,
            secondary,
            warn: color_rgb(pal.warn),
            danger,
            danger_hot,
            danger_dim,
            patch,
            white: [242, 250, 255],
            red_theme,
        }
    }

    #[inline(always)]
    pub fn danger_color(self) -> Color {
        Color::Rgb(self.danger[0], self.danger[1], self.danger[2])
    }

    #[inline(always)]
    pub fn patch_color(self) -> Color {
        Color::Rgb(self.patch[0], self.patch[1], self.patch[2])
    }
}

#[inline(always)]
pub fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let u = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * u) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * u) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * u) as u8,
    ]
}

thread_local! {
    static FALLBACK_FB: RefCell<PixelFb> = RefCell::new(PixelFb::default());
}

/// Top clickable view tabs (same geometry contract as `plasma::tab_rects`).
pub fn tab_rects(area: Rect, _active: OpsecMode) -> [(Rect, u8); 6] {
    let mut out = [(Rect::default(), 0u8); 6];
    if area.height < 8 || area.width < 32 {
        return out;
    }
    let bar = row(area, 0);
    let mut x = bar.x + 1;
    let max_x = bar.right().saturating_sub(1);
    for (i, mode) in OpsecMode::ALL.iter().enumerate() {
        let label = format!(" {} ", mode.label());
        let w = label.len() as u16;
        if x + w > max_x {
            break;
        }
        out[i] = (Rect::new(x, bar.y, w, 1), mode.index());
        x = x.saturating_add(w + 1);
    }
    out
}

/// Bottom clickable `[F] STRIKE` countermeasure action button when HUD bar is visible.
pub fn strike_rect(area: Rect) -> Rect {
    if area.height < 10 || area.width < 38 {
        return Rect::default();
    }
    let bar = row(area, area.height - 1);
    let label = " [F] STRIKE ";
    let w = label.len() as u16;
    let x = bar.right().saturating_sub(w + 1);
    if x <= bar.x + 12 {
        return Rect::default();
    }
    Rect::new(x, bar.y, w, 1)
}

fn draw_tabs(
    buf: &mut Buffer,
    bar: Rect,
    active: OpsecMode,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    theme::fill(buf, bar, BAR);
    let mut x = bar.x + 1;
    let max_x = bar.right().saturating_sub(1);
    for mode in OpsecMode::ALL {
        let label = format!(" {} ", mode.label());
        let w = label.len() as u16;
        if x + w > max_x {
            break;
        }
        let style = if mode == active {
            Style::default()
                .fg(BASE)
                .bg(if snap.emergency > 0.55 {
                    cols.danger_color()
                } else {
                    theme::MINT
                })
                .add_modifier(Modifier::BOLD)
        } else {
            fg(MUTED).bg(BAR)
        };
        write(buf, Rect::new(x, bar.y, w, 1), &label, style);
        x = x.saturating_add(w + 1);
    }
    if bar.width >= 56 {
        let badge = format!(" W{:02} {} ", snap.wave, snap.phase.tag());
        let style = if snap.phase.is_danger() {
            Style::default()
                .fg(BASE)
                .bg(cols.danger_color())
                .add_modifier(Modifier::BOLD)
        } else {
            fg(theme::TEAL).bg(BAR)
        };
        right(buf, bar, &badge, style);
    }
}

fn draw_hud(buf: &mut Buffer, bar: Rect, snap: &BattleSnap, cols: &OpsecColors, ascii: bool) {
    theme::fill(buf, bar, BAR);
    let sep = if ascii { "|" } else { "·" };
    let text = if bar.width >= 82 {
        format!(
            " FW {:>3.0}% {sep} {} OPS/s {sep} T{} {} {sep} x{} {sep} {} ",
            snap.integrity,
            snap.ops_per_sec,
            snap.auto_tier,
            snap.tier_name,
            snap.combo,
            snap.threat_name
        )
    } else {
        format!(
            " FW {:>3.0}% {sep} {} OPS/s {sep} T{} ",
            snap.integrity, snap.ops_per_sec, snap.auto_tier
        )
    };
    let status_style = if snap.emergency > 0.55 {
        Style::default()
            .fg(cols.danger_color())
            .bg(BAR)
            .add_modifier(Modifier::BOLD)
    } else if snap.strike_pulse > 0.3 {
        Style::default()
            .fg(cols.patch_color())
            .bg(BAR)
            .add_modifier(Modifier::BOLD)
    } else {
        fg(theme::TEXT).bg(BAR)
    };
    let btn = strike_rect(Rect::new(bar.x, bar.y.saturating_sub(9), bar.width, 10));
    let left_w = if btn.is_empty() {
        bar.width
    } else {
        btn.x.saturating_sub(bar.x)
    };
    write(buf, Rect::new(bar.x, bar.y, left_w, 1), &text, status_style);
    if !btn.is_empty() {
        let label = if snap.strike_pulse > 0.35 {
            " *COUNTER*  "
        } else {
            " [F] STRIKE "
        };
        let btn_style = Style::default()
            .fg(BASE)
            .bg(if snap.strike_pulse > 0.35 {
                cols.patch_color()
            } else if snap.emergency > 0.55 {
                cols.danger_color()
            } else {
                theme::TEAL
            })
            .add_modifier(Modifier::BOLD);
        write(buf, Rect::new(btn.x, bar.y, btn.width, 1), label, btn_style);
    }
}

/// Shared post-FX pass on `PixelFb`: spinning emergency klaxon beacons, horizontal
/// breach glitch shearing, and expanding EMP countermeasure shockwave rings.
pub fn apply_emergency_fx(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    if fb.w < 8 || fb.h < 6 {
        return;
    }
    if snap.strike_pulse > 0.08 {
        let r = (1.0 - snap.strike_pulse) * (fb.w.max(fb.h) as f32 * 0.62);
        let cx = fb.w as f32 * 0.5;
        let cy = fb.h as f32 * 0.5;
        fb.ring_aa(
            cx,
            cy,
            r,
            cols.patch,
            1.4,
            2.2,
            snap.strike_pulse * 0.85,
            true,
        );
    }
    if snap.emergency > 0.12 {
        paint_emergency_wash(fb, snap, cols);
    }
    if snap.glitch > 0.16 && fb.w >= 24 && fb.h >= 12 {
        apply_glitch_bands(fb, snap, cols);
    }
}

fn paint_emergency_wash(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let pulse = 0.5 + 0.5 * (snap.time * 13.0).sin();
    let strength = (snap.emergency * (0.28 + 0.42 * pulse)).clamp(0.0, 0.72);
    let (w, h) = (fb.w, fb.h);
    let pixels = fb.rgba.as_chunks_mut::<4>().0;
    let band = (h / 16).clamp(1, 5);
    for y in 0..band {
        let a = strength * (1.0 - y as f32 / band as f32);
        for row in [y, h - 1 - y] {
            let offset = row * w;
            for px in &mut pixels[offset..offset + w] {
                add_glow(px, cols.danger, a * 0.65);
            }
        }
    }
    let side = (w / 24).clamp(1, 5);
    debug_assert!(w >= side * 2);
    let beacon = ((snap.tick / 3) & 1) == 0;
    for y in 0..h {
        let active_half = (y < h / 2) == beacon;
        let s = if active_half {
            strength * 0.60
        } else {
            strength * 0.22
        };
        let row = &mut pixels[y * w..(y + 1) * w];
        let (left, rest) = row.split_at_mut(side);
        let right = &mut rest[w - side * 2..];
        for (dx, (pl, pr)) in left.iter_mut().zip(right.iter_mut().rev()).enumerate() {
            let a = s * (1.0 - dx as f32 / side as f32);
            add_glow(pl, cols.danger, a);
            add_glow(pr, cols.danger, a);
        }
    }
}

fn apply_glitch_bands(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let slices = (2 + (snap.glitch * 6.0) as usize).min(8);
    let stride = fb.w * 4;
    for s in 0..slices {
        let h = sim::mix64(snap.seed ^ (snap.tick << 8) ^ (s as u64 * 0x9e37));
        let y0 = (h as usize) % fb.h;
        let rows = (1 + ((h >> 16) as usize % 3)).min(fb.h - y0);
        let shift = (2 + ((h >> 24) as usize % (fb.w / 10).max(3))).min(fb.w / 4);
        let right_dir = ((h >> 40) & 1) == 0;
        for dy in 0..rows {
            let row_start = (y0 + dy) * stride;
            let row_slice = &mut fb.rgba[row_start..row_start + stride];
            if right_dir {
                row_slice.rotate_right(shift * 4);
            } else {
                row_slice.rotate_left(shift * 4);
            }
            for x in (0..fb.w).step_by(3) {
                let i = x * 4;
                row_slice[i] = row_slice[i].saturating_add(cols.danger[0] / 3);
                row_slice[i + 1] = row_slice[i + 1].saturating_add(cols.danger[1] / 5);
                row_slice[i + 2] = row_slice[i + 2].saturating_add(cols.danger[2] / 3);
            }
        }
    }
}

/// Renders a pixel-based OPSEC view onto Kitty Graphics Protocol when available,
/// or onto a zero-allocation cell-scaled `▀` half-block / ASCII framebuffer fallback.
pub fn present_pixel_view<F>(
    buf: &mut Buffer,
    body: Rect,
    state: &SceneState,
    snap: &BattleSnap,
    cols: &OpsecColors,
    tag: u64,
    mut draw_fn: F,
) where
    F: FnMut(&mut PixelFb),
{
    if body.is_empty() {
        return;
    }
    let area = Rect::new(
        body.x,
        body.y,
        body.width.min(LIMIT as u16),
        body.height.min(LIMIT as u16),
    );
    if !state.ascii && !state.reduced_color {
        let pal = theme::pal();
        let sig = sig_hash(&[
            701,
            tag,
            snap.seed,
            snap.tick,
            u64::from(state.opsec_ctrl.strikes),
            u64::from(state.opsec_ctrl.intensity),
            u64::from(palette_hash(pal)),
        ]);
        let gpu_drawn = kitty::render_panel(area, sig, |fb| {
            draw_fn(fb);
            apply_emergency_fx(fb, snap, cols);
        });
        if gpu_drawn {
            holo::register_rect(area);
            return;
        }
    }
    let fw = usize::from(area.width).max(1);
    let fh = (usize::from(area.height) * 2).max(2);
    FALLBACK_FB.with(|cell| {
        let mut fb = cell.borrow_mut();
        fb.resize_fill_bg(fw, fh, cols.bg);
        draw_fn(&mut fb);
        apply_emergency_fx(&mut fb, snap, cols);
        if state.ascii || state.reduced_color {
            blit_ascii(buf, area, &fb, state.ascii, state.reduced_color, cols);
        } else {
            blit_halfblock(buf, area, &fb);
        }
    });
}

fn blit_halfblock(buf: &mut Buffer, area: Rect, fb: &PixelFb) {
    let w = usize::from(area.width).min(fb.w);
    let rows = usize::from(area.height).min(fb.h / 2);
    let pixels = fb.rgba.as_chunks::<4>().0;
    for cy in 0..rows {
        let top_row = (cy * 2) * fb.w;
        let bot_row = (cy * 2 + 1) * fb.w;
        let top = &pixels[top_row..top_row + w];
        let bot = &pixels[bot_row..bot_row + w];
        let y = area.y + cy as u16;
        let row_start = usize::from(y - buf.area.y) * usize::from(buf.area.width)
            + usize::from(area.x - buf.area.x);
        let cells = buf.content[row_start..row_start + w].iter_mut();
        for (cell, (&fg, &bg)) in cells.zip(top.iter().zip(bot.iter())) {
            let fg_c = Color::Rgb(fg[0], fg[1], fg[2]);
            let bg_c = Color::Rgb(bg[0], bg[1], bg[2]);
            cell.set_symbol("▀").set_fg(fg_c).set_bg(bg_c);
        }
    }
}

fn blit_ascii(
    buf: &mut Buffer,
    area: Rect,
    fb: &PixelFb,
    ascii: bool,
    reduced: bool,
    cols: &OpsecColors,
) {
    const RAMP: &[u8] = b" .:-=+*#%@";
    let w = usize::from(area.width).min(fb.w);
    let rows = usize::from(area.height).min(fb.h / 2);
    let stride = fb.w * 4;
    for cy in 0..rows {
        let top_row = (cy * 2) * stride;
        let bot_row = (cy * 2 + 1) * stride;
        let y = area.y + cy as u16;
        let row_start = usize::from(y - buf.area.y) * usize::from(buf.area.width)
            + usize::from(area.x - buf.area.x);
        for (cx, cell) in buf.content[row_start..row_start + w].iter_mut().enumerate() {
            let ti = top_row + cx * 4;
            let bi = bot_row + cx * 4;
            let r = (u16::from(fb.rgba[ti]) + u16::from(fb.rgba[bi])) / 2;
            let g = (u16::from(fb.rgba[ti + 1]) + u16::from(fb.rgba[bi + 1])) / 2;
            let b = (u16::from(fb.rgba[ti + 2]) + u16::from(fb.rgba[bi + 2])) / 2;
            let luma = ((r * 3 + g * 6 + b) / 10).min(255) as usize;
            let ch = if ascii {
                RAMP[(luma * (RAMP.len() - 1)) / 255] as char
            } else {
                [' ', '░', '▒', '▓', '█'][(luma * 4) / 255]
            };
            let color = if reduced {
                if luma > 170 {
                    Color::White
                } else {
                    Color::Cyan
                }
            } else if r > g.saturating_add(70) && !cols.red_theme {
                cols.danger_color()
            } else {
                Color::Rgb(r as u8, g as u8, b as u8)
            };
            cell.set_char(ch).set_fg(color);
        }
    }
}

pub fn render(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    if rect.is_empty() {
        return;
    }
    let ctrl = state.opsec_ctrl;
    let snap = sim::sample(state.seed, state.tick, state.demo, ctrl);
    let cols = OpsecColors::from_palette(theme::pal());
    let show_tabs = rect.height >= 8 && rect.width >= 32;
    let show_hud = rect.height >= 10 && rect.width >= 38;
    let top_y = if show_tabs {
        draw_tabs(buf, row(rect, 0), ctrl.mode, &snap, &cols);
        rect.y + 1
    } else {
        rect.y
    };
    let hud_h = u16::from(show_hud);
    let body_h = rect.bottom().saturating_sub(top_y).saturating_sub(hud_h);
    let body = Rect::new(rect.x, top_y, rect.width, body_h);
    if !body.is_empty() {
        match ctrl.mode {
            OpsecMode::Breach => breach::render(buf, body, state, &snap, &cols),
            OpsecMode::Maze3d => maze3d::render(buf, body, state, &snap, &cols),
            OpsecMode::Pipes4d => pipes4d::render(buf, body, state, &snap, &cols),
            OpsecMode::Terminal => terminal::render(buf, body, state, &snap, &cols),
            OpsecMode::ZeroDay => zeroday::render(buf, body, state, &snap, &cols),
            OpsecMode::Onion => onion::render(buf, body, state, &snap, &cols),
        }
    }
    if show_hud {
        draw_hud(buf, row(rect, rect.height - 1), &snap, &cols, state.ascii);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::ThemeId;

    #[test]
    fn danger_color_contrasts_on_every_theme() {
        let mint = OpsecColors::from_palette(ThemeId::PhosphorMint.palette());
        assert!(!mint.red_theme);
        assert!(mint.danger[0] > 200 && mint.danger[1] < 80);

        let crimson = OpsecColors::from_palette(ThemeId::CrimsonOps.palette());
        assert!(crimson.red_theme);
        assert!(crimson.danger[2] > 200 && crimson.danger[0] < 40);
    }
}
