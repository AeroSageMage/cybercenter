//! Lunar Observatory: high-resolution Braille illuminated lunar sphere,
//! orbital phase geometry, and 29.53-day synodic illumination curve.
use crate::{
    holo::{self, braille, color_rgb, kitty, palette_hash, sig_hash},
    model::Snapshot,
    scenes::SceneState,
    theme::{self, AMBER, BAR, EDGE, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f64::consts::{PI, TAU};

const SYNODIC_DAYS: f64 = 29.530_588;

pub(crate) fn render(buf: &mut Buffer, area: Rect, snap: &Snapshot, state: &SceneState) {
    if area.is_empty() {
        return;
    }
    let illum = snap.values.last().copied().unwrap_or(0.5).clamp(0.0, 1.0);
    let phase_frac = phase_fraction(snap, illum);
    if area.width >= 68 && area.height >= 16 {
        fullscreen(buf, area, snap, phase_frac, illum, state);
    } else {
        compact(buf, area, snap, phase_frac, illum, state.ascii);
    }
}

fn phase_fraction(snap: &Snapshot, illum: f64) -> f64 {
    if snap.values.len() >= 2 {
        return snap.values[0].clamp(0.0, 1.0);
    }
    infer_phase_fraction(snap, illum)
}

fn infer_phase_fraction(snap: &Snapshot, illum: f64) -> f64 {
    let text = snap.lines.join(" ").to_ascii_uppercase();
    let angle = (1.0 - 2.0 * illum).clamp(-1.0, 1.0).acos();
    let half = angle / TAU;
    if text.contains("WANING") || text.contains("LAST") {
        (1.0 - half).rem_euclid(1.0)
    } else {
        half
    }
}

fn fullscreen(
    buf: &mut Buffer,
    area: Rect,
    snap: &Snapshot,
    phase: f64,
    illum: f64,
    state: &SceneState,
) {
    let inner = theme::inset(area, 1, 0);
    if inner.is_empty() {
        return;
    }
    let head = row(inner, 0);
    theme::fill(buf, head, BAR);
    write(
        buf,
        head,
        " LUNAR OBSERVATORY  /  SYNODIC PHASE",
        bold(TEAL),
    );
    right(
        buf,
        head,
        &format!("{:.1}% ILLUMINATED ", illum * 100.0),
        bold(AMBER),
    );
    let body = Rect::new(
        inner.x,
        inner.y + 2,
        inner.width,
        inner.height.saturating_sub(2),
    );
    let left_w = ((u32::from(body.width) * 52 / 100) as u16).max(24);
    let disc = Rect::new(body.x, body.y, left_w, body.height);
    draw_moon_disc(buf, disc, phase, state.ascii);
    let side = Rect::new(
        body.x + left_w + 2,
        body.y,
        body.width.saturating_sub(left_w + 2),
        body.height,
    );
    draw_telemetry(buf, side, snap, phase, illum, state);
}

fn compact(buf: &mut Buffer, area: Rect, snap: &Snapshot, phase: f64, illum: f64, ascii: bool) {
    let inner = theme::inset(area, 1, 0);
    for (i, line) in snap.lines.iter().take(inner.height as usize).enumerate() {
        write(buf, row(inner, i as u16), line, fg(TEXT));
    }
    let disc_y = (snap.lines.len() as u16 + 1).min(inner.height);
    let disc_h = inner.height.saturating_sub(disc_y);
    if disc_h >= 4 && inner.width >= 12 {
        draw_moon_disc(
            buf,
            Rect::new(inner.x, inner.y + disc_y, inner.width, disc_h),
            phase,
            ascii,
        );
    } else if inner.height >= 1 {
        right(
            buf,
            row(inner, 0),
            &format!("{:.0}%", illum * 100.0),
            bold(AMBER),
        );
    }
}

fn draw_moon_disc(buf: &mut Buffer, area: Rect, phase: f64, ascii: bool) {
    holo::geo::render_moon_disc(buf, area, phase, ascii, holo::reduced_color_flag());
}

fn draw_telemetry(
    buf: &mut Buffer,
    area: Rect,
    snap: &Snapshot,
    phase: f64,
    illum: f64,
    state: &SceneState,
) {
    if area.is_empty() {
        return;
    }
    let age_days = phase * SYNODIC_DAYS;
    let to_full = ((0.5 - phase).rem_euclid(1.0)) * SYNODIC_DAYS;
    let to_new = ((1.0 - phase).rem_euclid(1.0)) * SYNODIC_DAYS;
    for (i, line) in snap.lines.iter().take(4).enumerate() {
        write(
            buf,
            row(area, i as u16),
            line,
            bold(if i == 0 { MINT } else { TEXT }),
        );
    }
    let y0 = (snap.lines.len().min(4) + 1) as u16;
    draw_illum_bar(buf, row(area, y0), illum, state.ascii);
    let deg = if state.ascii { " deg" } else { "°" };
    let epoch = if snap.observed > 0 {
        snap.observed
    } else {
        state.clock
    };
    let (lunar_alt, lunar_az) =
        crate::astro::lunar_look_angles(epoch, state.observer.1, state.observer.2);
    let mut pairs = vec![
        ("Lunar age", format!("{age_days:.1} / {SYNODIC_DAYS:.1} d")),
        ("Next Full Moon", format!("{to_full:.1} days")),
        ("Next New Moon", format!("{to_new:.1} days")),
        ("Phase angle", format!("{:.0}{deg}", phase * 360.0)),
    ];
    if area.height >= y0 + 13 {
        pairs.push(("Lunar altitude", format!("{lunar_alt:+.1}{deg}")));
        pairs.push(("Lunar azimuth", format!("{lunar_az:.1}{deg}")));
    }
    for (i, (k, v)) in pairs.iter().enumerate() {
        let r = row(area, y0 + 2 + i as u16);
        if r.is_empty() {
            break;
        }
        write(buf, r, k, fg(MUTED));
        right(buf, r, v, fg(TEXT));
    }
    let curve_y = y0 + 3 + pairs.len() as u16;
    if area.height > curve_y + 3 {
        let curve = Rect::new(area.x, area.y + curve_y, area.width, area.height - curve_y);
        draw_cycle_curve(buf, curve, phase, state.ascii);
    }
}

fn draw_illum_bar(buf: &mut Buffer, r: Rect, illum: f64, ascii: bool) {
    if r.is_empty() || r.width < 12 {
        return;
    }
    let label = format!(" {:>3.0}%", illum * 100.0);
    let w = r.width.saturating_sub(label.len() as u16 + 1);
    let filled = (illum * f64::from(w)).round() as u16;
    let on = if ascii { '#' } else { '▰' };
    let off = if ascii { '-' } else { '·' };
    for dx in 0..w {
        let (ch, ink) = if dx < filled {
            (on, AMBER)
        } else {
            (off, GRID)
        };
        buf[(r.x + dx, r.y)].set_char(ch).set_fg(ink);
    }
    right(buf, r, &label, bold(AMBER));
}

fn draw_cycle_curve(buf: &mut Buffer, area: Rect, phase: f64, ascii: bool) {
    theme::fill(buf, row(area, 0), BAR);
    write(buf, row(area, 0), " SYNODIC ILLUMINATION CYCLE", bold(TEAL));
    let chart = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(2),
    );
    if chart.is_empty() {
        return;
    }
    let pal = theme::pal();
    let sig = sig_hash(&[
        501,
        (phase.rem_euclid(1.0) * 1000.0).round() as u64,
        palette_hash(pal) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(chart, sig, |pix| {
        let grid = color_rgb(pal.grid);
        let edge = color_rgb(pal.edge);
        let teal = color_rgb(pal.secondary);
        let mint = color_rgb(pal.primary);
        let white = color_rgb(pal.text);
        let w = (pix.w.saturating_sub(1)).max(1) as f32;
        let h = (pix.h.saturating_sub(1)).max(1) as f32;
        pix.hline_1px((h * 0.5) as usize, grid, 0.22, 4);
        let mut prev: Option<(f32, f32)> = None;
        for step in 0..=40 {
            let t = step as f64 / 40.0;
            let y_val = 0.5 * (1.0 - (t * TAU).cos());
            let p = ((t * f64::from(w)) as f32, h * (1.0 - y_val as f32));
            if let Some(a) = prev {
                pix.area_fill_grad(a, p, h, teal, 0.28);
                pix.line_aa(a, p, teal, 0.85, 2.0, 0.94, true);
            }
            prev = Some(p);
        }
        let mx = (phase * f64::from(w)) as f32;
        let my = h * (1.0 - 0.5 * (1.0 - (phase * PI * 2.0).cos()) as f32);
        pix.vline_1px(mx as usize, edge, 0.55, 2);
        pix.dot_glow(mx, my, mint, 2.4, 5.5, 1.0, true);
        pix.dot_glow(mx, my, white, 1.2, 2.0, 1.0, true);
    });
    if gpu_drawn {
        holo::register_rect(chart);
    } else {
        braille::with_braille(chart, buf, ascii, holo::reduced_color_flag(), |grid| {
            let w = (grid.width() - 1.0).max(1.0);
            let h = (grid.height() - 1.0).max(1.0);
            grid.grid_hline(h * 0.5, GRID, 4);
            let mut prev: Option<(f64, f64)> = None;
            for step in 0..=48 {
                let t = step as f64 / 48.0;
                let y_val = 0.5 * (1.0 - (t * TAU).cos());
                let p = (t * w, h * (1.0 - y_val));
                if let Some(a) = prev {
                    grid.area_fill(a, p, h, GRID);
                    grid.line(a, p, TEAL, 3);
                }
                prev = Some(p);
            }
            let mx = phase * w;
            let my = h * (1.0 - 0.5 * (1.0 - (phase * PI * 2.0).cos()));
            grid.line((mx, 0.0), (mx, h), EDGE, 2);
            grid.dot(mx, my, MINT, 5);
        });
    }
    let foot = row(area, area.height - 1);
    for (frac, label) in [(0.0, "NEW"), (0.25, "1Q"), (0.50, "FULL"), (0.75, "3Q")] {
        let x = foot.x + ((f64::from(foot.width.saturating_sub(4)) * frac).round() as u16);
        write(
            buf,
            Rect::new(x, foot.y, foot.right().saturating_sub(x), 1),
            label,
            fg(MUTED),
        );
    }
    right(buf, foot, "NEW", fg(MUTED));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moon_view_renders_compact_fullscreen_and_ascii() {
        let snap = Snapshot {
            values: vec![0.38, 0.86],
            lines: vec![
                "WAXING GIBBOUS".into(),
                "86% ILLUMINATED".into(),
                "AGE 11.2 DAYS".into(),
            ],
            ..Snapshot::default()
        };
        let snaps = std::collections::BTreeMap::new();
        for (w, h, ascii) in [
            (1, 1, false),
            (32, 8, true),
            (160, 44, false),
            (160, 44, true),
        ] {
            let state = SceneState {
                tick: 15,
                clock: 1_791_072_000,
                seed: 42,
                rotation: 0,
                mesh: crate::mesh::Mesh::Trefoil,
                camera: crate::input::OrbitCamera::default(),
                scope_mode: crate::scope::ScopeMode::Waveform,
                plasma_mode: crate::plasma::PlasmaMode::Lava,
                plasma_salt: 0,
                starfield_mode: Default::default(),
                starfield_salt: 0,
                matrix_mode: Default::default(),
                matrix_salt: 0,
                air_projection: Default::default(),
                opsec_ctrl: Default::default(),
                global_threat_ctrl: Default::default(),
                seismic_ctrl: Default::default(),
                radar_ctrl: Default::default(),
                aurora_ctrl: Default::default(),
                accent: MINT,
                ascii,
                reduced_color: false,
                reactive: true,
                telemetry_page: crate::telemetry::Page::Overview,
                telemetry_ctrl: Default::default(),
                tracking: None,
                audio: None,
                signals: None,
                probe: None,
                observer: ("Denver", 39.74, -104.99),
                demo: true,
                snapshots: &snaps,
            };
            let area = Rect::new(0, 0, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &snap, &state);
            if ascii {
                assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
            }
        }
    }
}
