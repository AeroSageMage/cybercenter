use super::{BattleSnap, OpsecColors, lerp_rgb, sim};
use crate::{holo::fb::PixelFb, scenes::SceneState, theme};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use std::f32::consts::TAU;

const RAIL_W: u16 = 24;
const RING_NAMES: [&str; 4] = ["PERIM", "DMZ", "RING0", "VAULT"];
const MODULES: [&str; 10] = [
    "SYNCOOKIE-GRID",
    "BPF-DROPCHAIN",
    "HONEYPOT-MESH",
    "HEAP-CANARY",
    "ASLR-SCRAMBLE",
    "ROP-TRACER",
    "SINKHOLE-DNS",
    "PHAGOCYTE-SWARM",
    "ENTROPY-ROTATOR",
    "AEGIS-HOTPATCH",
];

/// Mainframe Breach & Auto-Clicker Siege citadel.
pub fn render(
    buf: &mut Buffer,
    body: Rect,
    state: &SceneState,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    if body.is_empty() {
        return;
    }
    let wide = body.width >= 74 && body.height >= 14;
    let rail_w = if wide { RAIL_W } else { 0 };
    let canvas_w = body.width.saturating_sub(rail_w);
    let canvas = Rect::new(body.x, body.y, canvas_w, body.height);
    if !canvas.is_empty() {
        super::present_pixel_view(buf, canvas, state, snap, cols, 1, |fb| {
            draw_citadel(fb, snap, cols);
        });
    }
    if wide {
        let rail = Rect::new(body.x + canvas_w, body.y, RAIL_W, body.height);
        draw_tactical_rail(buf, rail, snap, cols, state.ascii, state.reduced_color);
    }
}

fn draw_citadel(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    draw_grid_backdrop(fb, snap, cols);
    draw_breach_beams(fb, snap, cols);
    draw_firewall_rings(fb, snap, cols);
    draw_vault_core(fb, snap, cols);
    draw_defense_turrets(fb, snap, cols);
    draw_heal_sweeps(fb, snap, cols);
    fb.apply_micro_scanlines(false, cols.bg);
}

fn center(fb: &PixelFb) -> (f32, f32) {
    (fb.w as f32 * 0.5, fb.h as f32 * 0.5)
}

fn ring_radius(fb: &PixelFb, index: usize) -> f32 {
    let unit = fb.w.min(fb.h) as f32;
    unit * (0.46 - index as f32 * 0.095)
}

fn draw_grid_backdrop(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    if fb.w < 8 || fb.h < 8 {
        return;
    }
    let xstep = (fb.w / 12).clamp(12, 64);
    let ystep = (fb.h / 10).clamp(10, 56);
    for x in (0..fb.w).step_by(xstep) {
        fb.vline_1px(x, cols.grid, 0.11, 5);
    }
    for y in (0..fb.h).step_by(ystep) {
        fb.hline_1px(y, cols.grid, 0.10, 5);
    }
    for i in 0..24 {
        let h = sim::mix64(snap.seed ^ (i as u64 * 0x9e37_79b9));
        let x = (h as usize) % fb.w;
        let y = ((h >> 20) as usize) % fb.h;
        let energy = 0.08 + sim::unit_f32(h >> 32) * 0.16;
        fb.blend_add(x, y, cols.secondary, energy);
    }
}

fn draw_firewall_rings(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    for index in 0..4 {
        draw_octagon_base(fb, snap, index, cols);
        draw_ring_coverage(fb, snap, index, cols);
        draw_ring_fractures(fb, snap, index, cols);
    }
}

fn ring_rgb(hp: f32, cols: &OpsecColors) -> [u8; 3] {
    if hp > 55.0 {
        lerp_rgb(cols.secondary, cols.primary, (hp - 55.0) / 45.0)
    } else if hp > 25.0 {
        lerp_rgb(cols.danger, cols.warn, (hp - 25.0) / 30.0)
    } else {
        cols.danger
    }
}

fn draw_octagon_base(fb: &mut PixelFb, snap: &BattleSnap, index: usize, cols: &OpsecColors) {
    let (cx, cy) = center(fb);
    let radius = ring_radius(fb, index);
    let rot = snap.time * (0.05 + index as f32 * 0.012);
    for point in 0..8 {
        let a0 = rot + point as f32 * TAU / 8.0 + TAU / 16.0;
        let a1 = rot + (point + 1) as f32 * TAU / 8.0 + TAU / 16.0;
        fb.line_aa(
            (cx + a0.cos() * radius, cy + a0.sin() * radius),
            (cx + a1.cos() * radius, cy + a1.sin() * radius),
            cols.grid,
            0.48,
            0.0,
            0.30,
            false,
        );
    }
}

fn draw_ring_coverage(fb: &mut PixelFb, snap: &BattleSnap, index: usize, cols: &OpsecColors) {
    let hp = snap.firewall[index].clamp(0.0, 100.0);
    let health = hp / 100.0;
    let (cx, cy) = center(fb);
    let radius = ring_radius(fb, index);
    let direction = if index.is_multiple_of(2) { 1.0 } else { -1.0 };
    let rot = snap.time * direction * (0.18 + index as f32 * 0.035);
    let rgb = ring_rgb(hp, cols);
    for step in 0..48 {
        let frac = (step as f32 + 0.5) / 48.0;
        if frac > health || fractured_segment(snap, index, step, hp) {
            continue;
        }
        let angle = rot + frac * TAU;
        let span = TAU / 48.0 * 0.39;
        let alpha = 0.30 + health * 0.58;
        fb.line_aa(
            (
                cx + (angle - span).cos() * radius,
                cy + (angle - span).sin() * radius,
            ),
            (
                cx + (angle + span).cos() * radius,
                cy + (angle + span).sin() * radius,
            ),
            rgb,
            0.78,
            1.5,
            alpha,
            true,
        );
    }
}

fn fractured_segment(snap: &BattleSnap, index: usize, step: usize, hp: f32) -> bool {
    if hp >= 72.0 {
        return false;
    }
    let h = sim::mix64(snap.seed ^ ((index as u64) << 32) ^ step as u64);
    h.is_multiple_of(15)
}

fn draw_ring_fractures(fb: &mut PixelFb, snap: &BattleSnap, index: usize, cols: &OpsecColors) {
    let hp = snap.firewall[index].clamp(0.0, 100.0);
    let count = ((100.0 - hp) / 22.0).clamp(0.0, 4.0) as usize;
    let (cx, cy) = center(fb);
    let radius = ring_radius(fb, index);
    for n in 0..count {
        let h = sim::mix64(snap.seed ^ (index as u64 * 0x1f1f) ^ n as u64);
        let angle = sim::unit_f32(h) * TAU + snap.time * 0.04;
        let (ca, sa) = (angle.cos(), angle.sin());
        let inner = (cx + ca * (radius - 3.0), cy + sa * (radius - 3.0));
        let outer = (cx + ca * (radius + 7.0), cy + sa * (radius + 7.0));
        fb.line_aa(inner, outer, cols.danger_hot, 0.55, 1.5, 0.72, true);
        fb.dot_glow(outer.0, outer.1, cols.danger_hot, 0.8, 3.2, 0.55, true);
    }
}

fn outermost_active_ring(snap: &BattleSnap) -> usize {
    for index in 0..4 {
        if snap.firewall[index] > 12.0 {
            return index;
        }
    }
    3
}

fn draw_breach_beams(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let (cx, cy) = center(fb);
    let target = ring_radius(fb, outermost_active_ring(snap));
    let outside = fb.w.max(fb.h) as f32 * 0.72;
    let count = 14 + usize::from(snap.intensity.clamp(1, 5));
    for index in 0..count {
        let h = sim::mix64(snap.seed ^ (index as u64).wrapping_mul(0x517c_c1b7));
        let angle = sim::unit_f32(h) * TAU + snap.time * 0.018;
        let travel =
            (snap.time * (0.20 + sim::unit_f32(h >> 9) * 0.23) + sim::unit_f32(h >> 21)).fract();
        let (ca, sa) = (angle.cos(), angle.sin());
        let impact = (cx + ca * target, cy + sa * target);
        let origin = (cx + ca * outside, cy + sa * outside);
        let head = lerp_point(origin, impact, travel);
        let tail = lerp_point(head, origin, 0.12 + sim::unit_f32(h >> 33) * 0.08);
        let rgb = if index % 3 == 0 {
            cols.danger_hot
        } else {
            cols.danger
        };
        fb.line_aa(tail, head, rgb, 0.48, 2.1, 0.42 + snap.threat * 0.35, true);
        fb.dot_glow(head.0, head.1, rgb, 0.9, 2.8, 0.66, true);
        if travel > 0.91 {
            draw_impact_sparks(fb, impact, angle, snap, cols);
        }
    }
}

fn lerp_point(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn draw_impact_sparks(
    fb: &mut PixelFb,
    impact: (f32, f32),
    angle: f32,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    for spark in 0..3 {
        let h = sim::mix64(snap.seed ^ (snap.tick << 3) ^ spark as u64);
        let spread = (sim::unit_f32(h) - 0.5) * 1.5;
        let a = angle + spread;
        let len = 4.0 + sim::unit_f32(h >> 16) * 8.0;
        let end = (impact.0 + a.cos() * len, impact.1 + a.sin() * len);
        fb.line_aa(impact, end, cols.danger_hot, 0.42, 1.2, 0.72, true);
    }
}

fn draw_vault_core(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let (cx, cy) = center(fb);
    let unit = fb.w.min(fb.h) as f32;
    let base = unit * 0.085;
    let danger_mix = snap.emergency * 0.45;
    let rgb = lerp_rgb(cols.primary, cols.danger_hot, danger_mix);
    crystal_layer(fb, cx, cy, base * 1.18, snap.time * 0.70, 6, rgb, 0.82);
    crystal_layer(
        fb,
        cx,
        cy,
        base * 0.78,
        -snap.time * 1.05,
        4,
        cols.secondary,
        0.76,
    );
    crystal_layer(
        fb,
        cx,
        cy,
        base * 0.42,
        snap.time * 1.60,
        3,
        cols.white,
        0.66,
    );
    for spoke in 0..6 {
        let angle = snap.time * 0.70 + spoke as f32 * TAU / 6.0;
        let end = (
            cx + angle.cos() * base * 1.34,
            cy + angle.sin() * base * 1.34,
        );
        fb.line_aa((cx, cy), end, cols.secondary, 0.38, 1.1, 0.42, true);
    }
    fb.dot_glow(cx, cy, cols.white, base * 0.20, base * 0.58, 0.86, true);
}

#[allow(clippy::too_many_arguments)]
fn crystal_layer(
    fb: &mut PixelFb,
    cx: f32,
    cy: f32,
    radius: f32,
    rot: f32,
    sides: usize,
    rgb: [u8; 3],
    alpha: f32,
) {
    let mut previous = (cx + rot.cos() * radius, cy + rot.sin() * radius);
    for side in 1..=sides {
        let angle = rot + side as f32 * TAU / sides as f32;
        let next = (cx + angle.cos() * radius, cy + angle.sin() * radius);
        fb.line_aa(previous, next, rgb, 0.62, 1.5, alpha, true);
        previous = next;
    }
}

fn draw_defense_turrets(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let (cx, cy) = center(fb);
    let unit = fb.w.min(fb.h) as f32;
    let orbit = ring_radius(fb, 3) + unit * 0.035;
    let reach = ring_radius(fb, 0) + unit * 0.04;
    for index in 0..8 {
        let h = sim::mix64(snap.seed ^ (index as u64 * 0x77aa));
        let angle = index as f32 * TAU / 8.0 - snap.time * 0.11;
        let pos = (cx + angle.cos() * orbit, cy + angle.sin() * orbit);
        let rgb = if index % 2 == 0 {
            cols.patch
        } else {
            cols.secondary
        };
        fb.dot_glow(pos.0, pos.1, rgb, 1.0, 2.5, 0.68, true);
        fb.pixel_blip(pos.0, pos.1, rgb, cols.white, 2);
        let gate = (sim::unit_f32(h) + snap.auto_pulse).fract();
        if gate > 0.34 {
            let aim = angle + (sim::unit_f32(h >> 13) - 0.5) * 0.46;
            let end = (cx + aim.cos() * reach, cy + aim.sin() * reach);
            fb.line_aa(
                pos,
                end,
                rgb,
                0.44,
                1.9,
                0.34 + snap.auto_pulse * 0.42,
                true,
            );
        }
    }
}

fn draw_heal_sweeps(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let (cx, cy) = center(fb);
    let max_r = fb.w.min(fb.h) as f32 * 0.46;
    if snap.auto_pulse > 0.12 {
        let radius = max_r * (0.18 + (1.0 - snap.auto_pulse) * 0.72);
        fb.ring_aa(
            cx,
            cy,
            radius,
            cols.patch,
            0.55,
            2.6,
            snap.auto_pulse * 0.42,
            true,
        );
    }
    if snap.strike_pulse > 0.10 {
        let radius = max_r * (0.10 + (1.0 - snap.strike_pulse) * 0.92);
        fb.ring_aa(
            cx,
            cy,
            radius,
            cols.secondary,
            0.75,
            3.4,
            snap.strike_pulse * 0.58,
            true,
        );
    }
}

fn rgb_color(rgb: [u8; 3]) -> Color {
    Color::Rgb(rgb[0], rgb[1], rgb[2])
}

fn danger_color(cols: &OpsecColors, reduced: bool) -> Color {
    if reduced {
        if cols.red_theme {
            Color::Cyan
        } else {
            Color::Red
        }
    } else {
        cols.danger_color()
    }
}

fn patch_color(cols: &OpsecColors, reduced: bool) -> Color {
    if reduced {
        Color::Green
    } else {
        cols.patch_color()
    }
}

fn put_text(buf: &mut Buffer, area: Rect, x: u16, y: u16, text: &str, style: Style) {
    if x >= area.width || y >= area.height {
        return;
    }
    buf.set_stringn(
        area.x + x,
        area.y + y,
        text,
        usize::from(area.width - x),
        style,
    );
}

fn put_char(buf: &mut Buffer, area: Rect, x: u16, y: u16, ch: char, style: Style) {
    if x >= area.width || y >= area.height {
        return;
    }
    buf[(area.x + x, area.y + y)].set_char(ch).set_style(style);
}

fn write_u64(buf: &mut Buffer, area: Rect, x: u16, y: u16, width: u16, value: u64, style: Style) {
    let mut digits = [0u8; 20];
    let mut len = 0usize;
    let mut n = value;
    if n == 0 {
        digits[0] = b'0';
        len = 1;
    }
    while n > 0 {
        digits[len] = b'0' + (n % 10) as u8;
        len += 1;
        n /= 10;
    }
    digits[..len].reverse();
    let shown = len.min(usize::from(width).min(20));
    let start = width.saturating_sub(shown as u16);
    for (i, &digit) in digits.iter().enumerate().take(shown) {
        put_char(buf, area, x + start + i as u16, y, digit as char, style);
    }
}

fn fill_row(buf: &mut Buffer, area: Rect, y: u16, style: Style) {
    if y >= area.height {
        return;
    }
    for x in 0..area.width {
        put_char(buf, area, x, y, ' ', style);
    }
}

fn centered_text(buf: &mut Buffer, area: Rect, y: u16, text: &str, style: Style) {
    let len = text.len() as u16;
    let x = area.width.saturating_sub(len) / 2;
    put_text(buf, area, x, y, text, style);
}

fn draw_banner(
    buf: &mut Buffer,
    area: Rect,
    y: u16,
    text: &str,
    bg: Color,
    flash: bool,
    reduced: bool,
) {
    if y >= area.height {
        return;
    }
    let style = if flash {
        Style::default()
            .fg(if reduced { Color::Black } else { theme::BASE })
            .bg(bg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(bg).bg(theme::PANEL)
    };
    fill_row(buf, area, y, style);
    centered_text(buf, area, y, text, style);
}

fn draw_tactical_rail(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    ascii: bool,
    reduced: bool,
) {
    theme::fill(buf, area, theme::PANEL);
    draw_rail_border(buf, area, cols, ascii, reduced);
    draw_rail_banner(buf, area, snap, cols, reduced);
    draw_firewall_bars(buf, area, snap, cols, ascii, reduced);
    draw_countermeasure_modules(buf, area, snap, cols, reduced);
    draw_rail_counters(buf, area, snap, cols, reduced);
    draw_lock_banner(buf, area, snap, cols, reduced);
}

fn draw_rail_border(buf: &mut Buffer, area: Rect, cols: &OpsecColors, ascii: bool, reduced: bool) {
    let style = Style::default().fg(if reduced {
        Color::DarkGray
    } else {
        rgb_color(cols.grid)
    });
    let ch = if ascii { '|' } else { '│' };
    for y in 0..area.height {
        put_char(buf, area, 0, y, ch, style);
    }
}

fn draw_rail_banner(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    reduced: bool,
) {
    let alert = snap.emergency > 0.42;
    let text = if alert {
        "!! BREACH ALERT !!"
    } else {
        "CITADEL LINK"
    };
    let color = if alert {
        danger_color(cols, reduced)
    } else {
        patch_color(cols, reduced)
    };
    let flash = alert && ((snap.tick / 3) & 1) == 0;
    draw_banner(buf, area, 0, text, color, flash, reduced);
}

fn draw_firewall_bars(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    ascii: bool,
    reduced: bool,
) {
    let head = Style::default()
        .fg(if reduced {
            Color::White
        } else {
            rgb_color(cols.white)
        })
        .add_modifier(Modifier::BOLD);
    put_text(buf, area, 1, 1, "FIREWALL LAYERS", head);
    for (index, name) in RING_NAMES.iter().enumerate() {
        draw_layer_bar(
            buf,
            area,
            2 + index as u16,
            name,
            snap.firewall[index],
            cols,
            ascii,
            reduced,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_layer_bar(
    buf: &mut Buffer,
    area: Rect,
    y: u16,
    name: &str,
    hp: f32,
    cols: &OpsecColors,
    ascii: bool,
    reduced: bool,
) {
    if y >= area.height {
        return;
    }
    let color = if reduced {
        if hp < 30.0 {
            danger_color(cols, true)
        } else {
            Color::Green
        }
    } else {
        rgb_color(ring_rgb(hp, cols))
    };
    let style = Style::default().fg(color);
    put_text(buf, area, 1, y, name, Style::default().fg(Color::Gray));
    let filled = ((hp.clamp(0.0, 100.0) / 10.0).round() as u16).min(10);
    let (on, off) = if ascii { ('#', '-') } else { ('█', '░') };
    for cell in 0..10 {
        let ch = if cell < filled { on } else { off };
        put_char(buf, area, 7 + cell, y, ch, style);
    }
    write_u64(
        buf,
        area,
        18,
        y,
        3,
        hp.clamp(0.0, 100.0).round() as u64,
        style,
    );
    put_char(buf, area, 21, y, '%', style);
}

fn draw_countermeasure_modules(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    reduced: bool,
) {
    if area.height < 10 {
        return;
    }
    let head = Style::default()
        .fg(patch_color(cols, reduced))
        .add_modifier(Modifier::BOLD);
    put_text(buf, area, 1, 6, "T", head);
    write_u64(buf, area, 2, 6, 1, u64::from(snap.auto_tier), head);
    put_text(buf, area, 4, 6, snap.tier_name, head);
    put_text(
        buf,
        area,
        1,
        7,
        "COUNTERMEASURES",
        Style::default().fg(Color::Gray),
    );
    let rows = if area.height >= 20 { 4 } else { 2 };
    for row in 0..rows {
        let idx = (usize::from(snap.auto_tier) + row * 2 + snap.wave as usize) % MODULES.len();
        let active = (row + snap.tick as usize / 5).is_multiple_of(rows);
        let prefix = if active { ">" } else { "-" };
        let style = if active {
            Style::default()
                .fg(patch_color(cols, reduced))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(if reduced {
                Color::Gray
            } else {
                rgb_color(cols.secondary)
            })
        };
        put_text(buf, area, 1, 8 + row as u16, prefix, style);
        put_text(buf, area, 3, 8 + row as u16, MODULES[idx], style);
    }
}

fn draw_rail_counters(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    reduced: bool,
) {
    if area.height < 13 {
        return;
    }
    let y0 = if area.height >= 20 { 14 } else { 10 };
    let label = Style::default().fg(Color::Gray);
    let value = Style::default()
        .fg(if reduced {
            Color::White
        } else {
            rgb_color(cols.white)
        })
        .add_modifier(Modifier::BOLD);
    draw_counter(buf, area, y0, "BLOCKED", snap.blocked, label, value);
    draw_counter(buf, area, y0 + 1, "PURGED", snap.purged, label, value);
    let patch_style = Style::default()
        .fg(patch_color(cols, reduced))
        .add_modifier(Modifier::BOLD);
    draw_counter(
        buf,
        area,
        y0 + 2,
        "PATCHED",
        snap.patched,
        label,
        patch_style,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_counter(
    buf: &mut Buffer,
    area: Rect,
    y: u16,
    label: &str,
    value: u64,
    label_style: Style,
    value_style: Style,
) {
    if y >= area.height.saturating_sub(1) {
        return;
    }
    put_text(buf, area, 1, y, label, label_style);
    write_u64(buf, area, 12, y, 10, value, value_style);
}

fn draw_lock_banner(
    buf: &mut Buffer,
    area: Rect,
    snap: &BattleSnap,
    cols: &OpsecColors,
    reduced: bool,
) {
    if area.height < 2 {
        return;
    }
    let active = snap.strike_pulse > 0.18 || snap.phase == super::BattlePhase::CounterSurge;
    let text = if active {
        "COUNTERMEASURE LOCK"
    } else {
        "SENTRY LOCK"
    };
    let flash = active && ((snap.tick / 2) & 1) == 0;
    draw_banner(
        buf,
        area,
        area.height - 1,
        text,
        patch_color(cols, reduced),
        flash,
        reduced,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::Snapshot, palette::ThemeId};
    use std::collections::BTreeMap;

    fn state<'a>(
        snapshots: &'a BTreeMap<String, Snapshot>,
        ascii: bool,
        reduced: bool,
    ) -> SceneState<'a> {
        SceneState {
            tick: 128,
            clock: 1_791_072_000,
            seed: 42,
            rotation: 0,
            mesh: Default::default(),
            camera: Default::default(),
            scope_mode: Default::default(),
            plasma_mode: Default::default(),
            plasma_salt: 0,
            starfield_mode: Default::default(),
            starfield_salt: 0,
            matrix_mode: Default::default(),
            matrix_salt: 0,
            air_projection: Default::default(),
            opsec_ctrl: Default::default(),
            accent: theme::MINT,
            ascii,
            reduced_color: reduced,
            reactive: false,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            tracking: None,
            audio: None,
            signals: None,
            probe: None,
            observer: ("San Francisco", 37.77, -122.42),
            demo: true,
            snapshots,
        }
    }

    fn buffer_text(buf: &Buffer, width: u16) -> String {
        buf.content
            .chunks(width as usize)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn renders_all_viewport_sizes_in_ascii_and_reduced_modes() {
        let snapshots = BTreeMap::new();
        let cols = OpsecColors::from_palette(ThemeId::PhosphorMint.palette());
        let snap = sim::sample(42, 128, true, Default::default());
        for (width, height) in [(1, 1), (8, 3), (80, 24), (160, 50)] {
            for reduced in [false, true] {
                let state = state(&snapshots, true, reduced);
                let area = Rect::new(0, 0, width, height);
                let mut buf = Buffer::empty(area);
                render(&mut buf, area, &state, &snap, &cols);
                assert_eq!(buf.content.len(), usize::from(width) * usize::from(height));
                assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
            }
        }
    }

    #[test]
    fn rendering_is_deterministic_for_fixed_seed_and_tick() {
        let snapshots = BTreeMap::new();
        let state = state(&snapshots, true, true);
        let cols = OpsecColors::from_palette(ThemeId::PhosphorMint.palette());
        let snap = sim::sample(99, 444, true, Default::default());
        let area = Rect::new(0, 0, 80, 24);
        let mut first = Buffer::empty(area);
        let mut second = Buffer::empty(area);
        render(&mut first, area, &state, &snap, &cols);
        render(&mut second, area, &state, &snap, &cols);
        assert_eq!(buffer_text(&first, 80), buffer_text(&second, 80));
    }

    #[test]
    fn wide_layout_draws_non_overlapping_tactical_rail() {
        let snapshots = BTreeMap::new();
        let state = state(&snapshots, true, true);
        let cols = OpsecColors::from_palette(ThemeId::PhosphorMint.palette());
        let snap = sim::sample(7, 128, true, Default::default());
        let area = Rect::new(0, 0, 100, 24);
        let mut buf = Buffer::empty(area);
        render(&mut buf, area, &state, &snap, &cols);
        let text = buffer_text(&buf, 100);
        assert!(text.contains("PERIM"));
        assert!(text.contains("VAULT"));
        assert!(text.contains("BLOCKED"));
        assert!(text.contains("PATCHED"));
    }

    #[test]
    fn crimson_ops_uses_contrary_cyan_danger() {
        let cols = OpsecColors::from_palette(ThemeId::CrimsonOps.palette());
        assert!(cols.red_theme);
        assert_eq!(cols.danger_color(), Color::Rgb(0, 245, 255));
        assert_eq!(danger_color(&cols, true), Color::Cyan);
    }
}
