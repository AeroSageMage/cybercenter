//! Orbital-style Right-Docked Hurricane Telemetry PIP card.
//! Renders a live 3D-feel Eye-Wall Convective Cross-Section, central Barometric
//! Pressure trough profile, Radial Wind Velocity bars, and crisp dossier rows.
use super::{
    storm::{
        cardinal, category_short, fmt_coords, heading_and_speed, kt_to_mph, saffir_rank,
        sanitize_text, sep, short_basin, storm_accent_color, storm_accent_rgb, wind_rgb,
    },
    vortex::{exp_neg_lut, fbm3, lerp_rgb, lookup_dbz, pow045_lut, pow075_lut, pow150_lut},
};
use crate::{
    holo::{
        braille::BrailleGrid,
        color_rgb,
        fb::PixelFb,
        pip::{self, LoadEffect, PipLayout},
    },
    model::Cyclone,
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, EDGE, MINT, TEAL, row},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{cell::RefCell, f32::consts::TAU};

/// Draws the GPU Hurricane Eye-Wall Cross-Section & Barometric Vortex Scope inside `sub`.
pub(crate) fn draw_viewport_gpu(sub: &mut PixelFb, c: &Cyclone, tick: u64) {
    if sub.w < 16 || sub.h < 16 {
        return;
    }
    let pal = theme::pal();
    let split_y = ((sub.h as f32) * 0.65).round() as usize;
    let rank = saffir_rank(c);
    let intensity = ((c.wind_kt as f32) / 145.0).clamp(0.24, 1.15);
    let eye_u = if rank >= 1 || c.wind_kt >= 64.0 {
        (0.20 - 0.014 * f32::from(rank)).clamp(0.11, 0.21)
    } else {
        0.04
    };
    draw_cloud_cross_section_gpu(sub, split_y, eye_u, intensity, tick);
    draw_pressure_curve_gpu(sub, split_y, eye_u, c, pal);
    draw_wind_profile_bars_gpu(sub, split_y, eye_u, intensity, c.wind_kt, tick, pal);
    draw_mini_heading_rose_gpu(sub, c, tick, pal);
}

fn cloud_top_profile(u: f32, au: f32, eye_u: f32, intensity: f32) -> f32 {
    let asym = if u >= 0.0 { 1.04 } else { 0.96 };
    let wall_peak = (0.62 + 0.28 * intensity).min(0.90) * asym;
    if au < eye_u * 0.85 {
        return 0.08 + 0.04 * (au / eye_u.max(0.01));
    }
    let wall_u = eye_u * 1.48 + 0.05;
    let d_wall = (au - wall_u) / 0.22;
    let tower = exp_neg_lut(d_wall * d_wall) * wall_peak;
    let anvil = pow045_lut(1.0 - ((au - eye_u) / 0.95).clamp(0.0, 1.0)) * wall_peak * 0.88;
    let ramp = ((au - eye_u * 0.82) / (eye_u * 0.58).max(0.04)).clamp(0.0, 1.0);
    tower.max(anvil) * ramp
}

#[derive(Clone, Copy)]
struct CloudRow {
    alt: f32,
    eff_eye: f32,
    d_a: f32,
    band_alt_sq: f32,
}

fn draw_cloud_cross_section_gpu(
    sub: &mut PixelFb,
    split_y: usize,
    eye_u: f32,
    intensity: f32,
    tick: u64,
) {
    let pal = theme::pal();
    let w = sub.w as f32;
    let h = split_y.max(1) as f32;
    let rise = (tick as f32) * 0.055;
    let anvil_col = lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.text), 0.55);
    let tropo_y = ((split_y as f32) * 0.14).round() as usize;
    sub.hline_1px(tropo_y.min(sub.h - 1), color_rgb(pal.grid), 0.34, 4);
    thread_local! {
        static COLUMNS: RefCell<Vec<(f32, f32)>> = const { RefCell::new(Vec::new()) };
    }
    COLUMNS.with_borrow_mut(|columns| {
        columns.clear();
        columns.extend((2..sub.w.saturating_sub(2)).map(|x| {
            let u = (x as f32 / w) * 2.0 - 1.0;
            (u, u.abs())
        }));
        for y in 2..split_y {
            let alt = 1.0 - (y as f32 / h);
            let row = CloudRow {
                alt,
                // Stadium effect: eye widens cleanly with altitude.
                eff_eye: eye_u * (1.0 + 0.42 * alt),
                d_a: (alt - 0.34) / 0.30,
                band_alt_sq: ((alt - 0.24) / 0.22).powi(2),
            };
            for (i, &(u, au)) in columns.iter().enumerate() {
                let top = cloud_top_profile(u, au, row.eff_eye, intensity);
                if alt > top || top < 0.14 {
                    continue;
                }
                paint_column_pixel(sub, i + 2, y, (u, au, top), row, intensity, rise, anvil_col);
            }
        }
    });
    sub.hline_1px(split_y.min(sub.h - 1), color_rgb(pal.secondary), 0.72, 1);
    draw_eye_subsidence_hint(sub, split_y, tick, pal);
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn paint_column_pixel(
    sub: &mut PixelFb,
    x: usize,
    y: usize,
    geom: (f32, f32, f32),
    row: CloudRow,
    intensity: f32,
    rise: f32,
    anvil_col: [u8; 3],
) {
    let (u, au, top) = geom;
    let CloudRow { alt, eff_eye, .. } = row;
    // Upper cirrus outflow anvil canopy spreading horizontally near tropopause.
    let anvil_band = alt > top * 0.68 && au > eff_eye * 1.15;
    let dbz = eval_column_dbz(u, au, top, row, intensity, rise);
    if dbz >= 11.5 {
        let (base_rgb, a_u8) = lookup_dbz(dbz);
        let cap_t = ((alt - top * 0.72) / (top * 0.28).max(0.05)).clamp(0.0, 1.0);
        let col = lerp_rgb(base_rgb, anvil_col, cap_t * 0.52);
        sub.blend_over_u8(x, y, col, (u32::from(a_u8) * 210) >> 8);
    } else if anvil_band {
        let fade = (1.0 - ((au - eff_eye) / 0.90).clamp(0.0, 1.0)) * 0.46;
        sub.blend_over(x, y, anvil_col, fade);
    }
}

#[inline]
fn eval_column_dbz(u: f32, au: f32, top: f32, row: CloudRow, intensity: f32, rise: f32) -> f32 {
    let CloudRow {
        alt,
        eff_eye,
        d_a,
        band_alt_sq,
    } = row;
    let wall_u = eff_eye * 1.44 + 0.04;
    let d_u = (au - wall_u) / 0.14;
    let core = exp_neg_lut(d_u * d_u + d_a * d_a);
    let band2 = exp_neg_lut(((au - wall_u - 0.26) / 0.12).powi(2) + band_alt_sq);
    let n = fbm3(u * 8.5, alt * 6.5 - rise, 733);
    let edge_fade = ((top - alt) / 0.18).clamp(0.18, 1.0);
    let stratiform = (1.0 - au * 0.85).max(0.10) * (1.0 - alt * 0.55).max(0.15) * (0.45 + 0.55 * n);
    let raw = core * (32.0 + 30.0 * intensity) * (0.85 + 0.28 * n)
        + band2 * (20.0 + 18.0 * intensity)
        + stratiform * (16.0 + 14.0 * intensity);
    (raw * edge_fade).clamp(0.0, 68.5)
}

fn draw_eye_subsidence_hint(sub: &mut PixelFb, split_y: usize, tick: u64, pal: Palette) {
    let cx = sub.w / 2;
    let col = color_rgb(pal.secondary);
    let phase = (tick % 24) as usize;
    for y in (6..split_y.saturating_sub(4)).step_by(4) {
        let shift = (y + phase / 3) % split_y.max(1);
        if shift >= 6 && shift + 2 < split_y {
            sub.blend_over(cx, shift, col, 0.35);
        }
    }
}

fn draw_pressure_curve_gpu(
    sub: &mut PixelFb,
    split_y: usize,
    eye_u: f32,
    c: &Cyclone,
    pal: Palette,
) {
    let mb = c.pressure_mb.unwrap_or(982.0).clamp(870.0, 1014.0) as f32;
    let dip = ((1013.0 - mb) / 118.0).clamp(0.12, 0.92);
    let top_y = (split_y as f32) * 0.18;
    let bot_y = (split_y as f32) * 0.88;
    let span = (bot_y - top_y).max(4.0);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    let steps = 40usize;
    let width_u = eye_u.max(0.14) * 1.45;
    let mut prev: Option<(f32, f32)> = None;
    for i in 0..=steps {
        let frac = i as f32 / steps as f32;
        let u = frac * 2.0 - 1.0;
        let trough = exp_neg_lut((u / width_u).powi(2) * 1.4);
        let py = top_y + span * dip * trough;
        let px = 3.0 + frac * (sub.w.saturating_sub(6) as f32);
        if let Some(a) = prev {
            sub.line_aa(a, (px, py), warn, 0.60, 1.0, 0.92, true);
        }
        prev = Some((px, py));
    }
    let nadir = (sub.w as f32 * 0.5, top_y + span * dip);
    sub.dot_glow(nadir.0, nadir.1, white, 1.2, 2.6, 0.95, true);
}

#[allow(clippy::too_many_arguments)]
fn draw_wind_profile_bars_gpu(
    sub: &mut PixelFb,
    split_y: usize,
    eye_u: f32,
    intensity: f32,
    wind_kt: f64,
    tick: u64,
    pal: Palette,
) {
    let y_top = (split_y + 3).min(sub.h);
    let y_bot = sub.h.saturating_sub(2);
    if y_bot <= y_top + 2 {
        return;
    }
    let bar_h = (y_bot - y_top) as f32;
    let cols = (sub.w.saturating_sub(8) / 5).clamp(8, 36);
    let slot_w = (sub.w.saturating_sub(8) as f32) / (cols as f32);
    let white = color_rgb(pal.text);
    let peak_u = (eye_u * 1.55 + 0.07).clamp(0.16, 0.40);
    for i in 0..cols {
        let u = ((i as f32 + 0.5) / cols as f32) * 2.0 - 1.0;
        let mag = radial_wind_mag(u, peak_u, intensity, tick, i);
        let h_px = (mag * bar_h).round().max(1.0) as usize;
        let x0 = 4 + (i as f32 * slot_w).floor() as usize;
        let bw = (slot_w * 0.68).floor().max(2.0) as usize;
        let col = wind_rgb(wind_kt * f64::from(mag / intensity.max(0.25)), pal);
        let top = y_bot.saturating_sub(h_px);
        sub.fill_rect_over(x0, top, bw, h_px, col, 0.86);
        sub.fill_rect_over(x0, top, bw, 1, white, 0.92);
    }
}

fn radial_wind_mag(u: f32, peak_u: f32, intensity: f32, tick: u64, i: usize) -> f32 {
    let au = u.abs();
    let profile = if au < peak_u {
        pow150_lut(au / peak_u.max(0.05))
    } else {
        pow075_lut(peak_u / au.max(0.05))
    };
    let asym = if u >= 0.0 { 1.0 } else { 0.90 };
    let shimmer = 0.94 + 0.06 * ((tick as f32) * 0.14 + (i as f32) * 0.9).sin();
    (profile * asym * shimmer * (0.55 + 0.45 * intensity)).clamp(0.08, 1.0)
}

fn draw_mini_heading_rose_gpu(sub: &mut PixelFb, c: &Cyclone, tick: u64, pal: Palette) {
    if sub.w < 70 || sub.h < 46 {
        return;
    }
    let (cx, cy, r) = (13.0_f32, 13.0_f32, 8.5_f32);
    let sec = color_rgb(pal.secondary);
    let accent = storm_accent_rgb(c, pal);
    sub.ring_aa(cx, cy, r, sec, 0.50, 0.0, 0.62, false);
    let (hdg, _) = heading_and_speed(c);
    let rad = hdg.to_radians() as f32;
    let tip = (cx + rad.sin() * (r - 1.5), cy - rad.cos() * (r - 1.5));
    sub.line_aa((cx, cy), tip, accent, 0.65, 0.8, 0.95, true);
    sub.dot_glow(tip.0, tip.1, color_rgb(pal.text), 0.8, 1.2, 0.9, true);
    // Rotating Coriolis indicator dot on bezel rim.
    let dir = if c.lat >= 0.0 { -1.0_f32 } else { 1.0_f32 };
    let ang = dir * ((tick as f32) * 0.08) % TAU;
    sub.dot_glow(
        cx + ang.cos() * r,
        cy + ang.sin() * r,
        color_rgb(pal.primary),
        0.7,
        1.0,
        0.85,
        true,
    );
}

/// Braille / ASCII fallback for the PIP Eye-Wall Cross-Section & Barometric Curve.
pub(crate) fn draw_viewport_braille(grid: &mut BrailleGrid, c: &Cyclone, tick: u64) {
    let w = grid.width();
    let h = grid.height();
    if w < 6.0 || h < 6.0 {
        return;
    }
    let split = h * 0.66;
    let rank = saffir_rank(c);
    let intensity = ((c.wind_kt as f32) / 145.0).clamp(0.24, 1.15);
    let eye_u = if rank >= 1 { 0.16 } else { 0.04 };
    grid.grid_hline(split, EDGE, 2);
    let steps = (w as usize).clamp(10, 48);
    let mut prev_cloud: Option<(f64, f64)> = None;
    let mut prev_mb: Option<(f64, f64)> = None;
    let mb = c.pressure_mb.unwrap_or(982.0).clamp(870.0, 1014.0);
    let dip = ((1013.0 - mb) / 118.0).clamp(0.15, 0.90);
    for i in 0..=steps {
        let f = i as f64 / steps as f64;
        let u = (f * 2.0 - 1.0) as f32;
        let top = f64::from(cloud_top_profile(u, u.abs(), eye_u, intensity));
        let px = f * (w - 1.0);
        let cy = split * (1.0 - top);
        if let Some(a) = prev_cloud {
            grid.line(
                a,
                (px, cy),
                if u.abs() < eye_u * 2.4 { CORAL } else { TEAL },
                3,
            );
        }
        prev_cloud = Some((px, cy));
        let trough = f64::from(exp_neg_lut((u / 0.28).powi(2) * 1.4));
        let py = split * (0.16 + 0.72 * dip * trough);
        if let Some(a) = prev_mb {
            grid.line(a, (px, py), AMBER, 4);
        }
        prev_mb = Some((px, py));
        let bar_t = f64::from(radial_wind_mag(u, 0.24, intensity, tick, i));
        let by = h - 1.0 - bar_t * (h - split - 2.0).max(1.0);
        if i % 2 == 0 {
            grid.line((px, h - 1.0), (px, by), MINT, 2);
        }
    }
}

/// Renders the Orbital PIP header bar and high-contrast tactical dossier telemetry rows.
pub(crate) fn draw_pip_text(
    buf: &mut Buffer,
    layout: &PipLayout,
    cyclone: Option<&Cyclone>,
    effect: LoadEffect,
    progress: f32,
    state: &SceneState,
) {
    let pal = theme::pal();
    let ascii = state.ascii;
    let reduced = state.reduced_color;
    let bar = theme::inset(layout.bar, 1, 0);
    let Some(c) = cyclone else {
        let col = if reduced { Color::White } else { pal.secondary };
        pip::put_pal_text(buf, bar, "DOPPLER STANDBY", col, true, ascii);
        let info = theme::inset(layout.telem, 1, 0);
        pip::put_pal_text(buf, row(info, 0), "NO ACTIVE CYCLONES", col, false, ascii);
        return;
    };
    let accent = storm_accent_color(c, pal, reduced);
    let prim = if reduced { Color::White } else { pal.primary };
    let head_l = format!(
        "{} {} {}",
        category_short(c),
        sep(ascii),
        short_basin(&c.basin)
    );
    let status = if progress < 0.99 {
        effect.status()
    } else {
        "LOCK"
    };
    pip::put_pal_text(
        buf,
        bar,
        &sanitize_text(&head_l, ascii),
        accent,
        true,
        ascii,
    );
    if head_l.len() + status.len() < usize::from(bar.width) {
        pip::put_pal_right(buf, bar, status, prim, true, ascii);
    }
    draw_dossier_rows(buf, layout.telem, c, pal, ascii, reduced);
}

fn draw_dossier_rows(
    buf: &mut Buffer,
    telem: Rect,
    c: &Cyclone,
    pal: Palette,
    ascii: bool,
    reduced: bool,
) {
    let info = theme::inset(telem, 1, 0);
    if info.is_empty() {
        return;
    }
    let col = |norm: Color| if reduced { Color::White } else { norm };
    let name = sanitize_text(&c.name.to_uppercase(), ascii);
    pip::put_pal_text(buf, row(info, 0), &name, col(pal.text), true, ascii);
    draw_wind_pressure_row(buf, info, c, pal, ascii, reduced);
    draw_motion_row(buf, info, c, pal, ascii, reduced);
    draw_status_coords_row(buf, info, c, pal, ascii, reduced);
    if info.height >= 5 {
        let tail = format_region_source(c, ascii);
        pip::put_pal_text(buf, row(info, 4), &tail, col(pal.muted), false, ascii);
    }
}

fn draw_wind_pressure_row(
    buf: &mut Buffer,
    info: Rect,
    c: &Cyclone,
    pal: Palette,
    ascii: bool,
    reduced: bool,
) {
    if info.height < 2 {
        return;
    }
    let wind = format!("{:.0}KT {}MPH", c.wind_kt, kt_to_mph(c.wind_kt));
    let pres = format!("{:.0} MB", c.pressure_mb.unwrap_or(990.0));
    let r1 = row(info, 1);
    pip::put_pal_text(
        buf,
        r1,
        &wind,
        storm_accent_color(c, pal, reduced),
        true,
        ascii,
    );
    if wind.len() + pres.len() < usize::from(info.width) {
        let pcol = if reduced { Color::White } else { pal.primary };
        pip::put_pal_right(buf, r1, &pres, pcol, true, ascii);
    }
}

fn draw_motion_row(
    buf: &mut Buffer,
    info: Rect,
    c: &Cyclone,
    pal: Palette,
    ascii: bool,
    reduced: bool,
) {
    if info.height < 3 {
        return;
    }
    let (hdg, spd) = heading_and_speed(c);
    let deg = if ascii { "" } else { "°" };
    let gust = c.gust_kt.unwrap_or(c.wind_kt * 1.2);
    let motion = format!(
        "G{gust:.0} {} {} {hdg:.0}{deg}@{spd:.0}KT",
        sep(ascii),
        cardinal(hdg)
    );
    let wcol = if reduced { Color::White } else { pal.warn };
    pip::put_pal_text(
        buf,
        row(info, 2),
        &sanitize_text(&motion, ascii),
        wcol,
        false,
        ascii,
    );
}

fn draw_status_coords_row(
    buf: &mut Buffer,
    info: Rect,
    c: &Cyclone,
    pal: Palette,
    ascii: bool,
    reduced: bool,
) {
    if info.height < 4 {
        return;
    }
    let st = format_status_alert(c, ascii);
    let coords = fmt_coords(c.lat, c.lon, ascii);
    let r3 = row(info, 3);
    let acol = if reduced { Color::White } else { pal.alert };
    pip::put_pal_text(buf, r3, &st, acol, true, ascii);
    if st.len() + coords.len() < usize::from(info.width) {
        let scol = if reduced { Color::White } else { pal.secondary };
        pip::put_pal_right(buf, r3, &coords, scol, false, ascii);
    }
}

fn format_status_alert(c: &Cyclone, ascii: bool) -> String {
    let st = if c.status.is_empty() {
        "ACTIVE"
    } else {
        c.status.as_str()
    };
    let s = sep(ascii);
    if c.alert.is_empty() {
        sanitize_text(&st.to_uppercase(), ascii)
    } else {
        let al = c.alert.split_whitespace().next().unwrap_or(&c.alert);
        sanitize_text(
            &format!("{} {s} {}", st.to_uppercase(), al.to_uppercase()),
            ascii,
        )
    }
}

fn format_region_source(c: &Cyclone, ascii: bool) -> String {
    let s = sep(ascii);
    let text = match (c.region.is_empty(), c.source.is_empty()) {
        (false, false) => format!("{} {s} {}", c.region, c.source),
        (false, true) => c.region.clone(),
        (true, false) => c.source.clone(),
        (true, true) => format!("{} BASIN", c.basin),
    };
    sanitize_text(&text.to_uppercase(), ascii)
}
