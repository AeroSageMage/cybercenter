//! Grid Pulse: half-hour national intensity and generation mix from NESO.
use crate::{
    holo::{self, braille::with_braille, color_rgb, fb, kitty},
    model::{GridFuel, GridMix, GridPeriod, GridReport, Snapshot},
    providers::GRID_PERIOD,
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{f32::consts::TAU, sync::Arc};

const HORIZON: u64 = 48 * 3600;

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let live = state.snapshots.get("grid");
    write(
        buf,
        row(area, 0),
        if state.demo {
            "GREAT BRITAIN / DEMO"
        } else {
            "GREAT BRITAIN / NESO"
        },
        bold(TEAL),
    );
    let Some((snapshot, report)) = live.and_then(|s| Some((s, s.grid.as_deref()?))) else {
        let reason = live
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for NESO");
        write(buf, row(area, 1), reason, fg(MUTED));
        return;
    };

    let clock = state.clock;
    let stale = intensity_is_stale(snapshot, report, clock, state.demo);
    let headline = current_label(&report.periods, clock, stale);
    write(
        buf,
        row(area, 1),
        &headline,
        bold(if stale { AMBER } else { MINT }),
    );
    write(
        buf,
        row(area, 2),
        &window_label(report, clock, stale),
        fg(if stale { AMBER } else { TEXT }),
    );
    let header = if snapshot.error.is_some() {
        write(buf, row(area, 3), "Cached data / refresh failed", fg(AMBER));
        4
    } else if report.mix_cached {
        write(buf, row(area, 3), "Cached generation mix", fg(AMBER));
        4
    } else {
        3
    };
    if area.height >= header + 3 && area.width >= 22 {
        let content = Rect::new(area.x, area.y + header, area.width, area.height - header);
        panels(buf, content, state, report, stale);
    }
}

fn panels(buf: &mut Buffer, r: Rect, state: &SceneState, report: &GridReport, stale: bool) {
    let (mix, plot) = if r.width >= 62 && r.height >= 6 && report.mix.is_some() {
        let split = (r.width / 5 * 2).max(27);
        (
            Rect {
                width: split - 1,
                ..r
            },
            Rect::new(r.x + split, r.y, r.width - split, r.height),
        )
    } else {
        let height = match (report.mix.is_some(), r.height) {
            (false, 6..) => 2,
            (_, 10..) => r.height.div_ceil(2),
            _ => r.height,
        };
        (
            Rect { height, ..r },
            Rect::new(r.x, r.y + height, r.width, r.height - height),
        )
    };
    mix_view(buf, mix, report.mix.as_ref(), state);
    if !plot.is_empty() {
        chart(buf, plot, state, &report.periods, stale);
    }
}

fn intensity_is_stale(snap: &Snapshot, report: &GridReport, clock: u64, demo: bool) -> bool {
    !demo
        && !report.periods.is_empty()
        && (snap.error.is_some()
            || report.intensity_cached
            || clock.saturating_sub(report.intensity_fetched.unwrap_or(snap.fetched)) > 3600)
}

fn recommended(rows: &[GridPeriod], clock: u64, stale: bool) -> Option<(u64, u32)> {
    if stale {
        return None;
    }
    lowest_window(
        rows,
        clock.div_ceil(GRID_PERIOD).saturating_mul(GRID_PERIOD),
    )
}

fn window_label(report: &GridReport, clock: u64, stale: bool) -> String {
    if stale {
        return "Forecast stale / low window hidden".into();
    }
    recommended(&report.periods, clock, stale).map_or_else(
        || "NEXT 12h: no complete 2h forecast".into(),
        |(start, mean)| {
            let day = if start / 86_400 > clock / 86_400 {
                "+1d "
            } else {
                ""
            };
            let end = start + 4 * GRID_PERIOD;
            let next_date = if end / 86_400 > start / 86_400 {
                "+1d"
            } else {
                ""
            };
            format!(
                "LOW 2h {day}{}-{}Z{next_date} / {mean} gCO2/kWh",
                utc(start),
                utc(end)
            )
        },
    )
}

fn utc(t: u64) -> String {
    let minute = t / 60;
    format!("{:02}:{:02}", minute / 60 % 24, minute % 60)
}

fn current_label(rows: &[GridPeriod], now: u64, stale: bool) -> String {
    let Some(row) = rows.iter().rev().find(|row| row.start <= now) else {
        return "Intensity unavailable".into();
    };
    let status = if stale {
        "CACHED"
    } else if now.saturating_sub(row.start) >= GRID_PERIOD {
        "PAST"
    } else {
        "NOW"
    };
    match (row.actual, row.forecast) {
        (Some(v), _) => format!("{status} {v} gCO2/kWh / reported"),
        (None, Some(v)) => format!("{status} {v} gCO2/kWh / forecast"),
        _ => "Intensity unavailable".into(),
    }
}

fn lowest_window(rows: &[GridPeriod], start: u64) -> Option<(u64, u32)> {
    rows.windows(4)
        .filter_map(|window| {
            let first = window[0].start;
            if first < start
                || first.saturating_add(4 * GRID_PERIOD) > start.saturating_add(12 * 3600)
            {
                return None;
            }
            let sum = window.iter().enumerate().try_fold(0, |sum, (i, p)| {
                (p.start == first + i as u64 * GRID_PERIOD).then_some(sum + u32::from(p.forecast?))
            })?;
            Some((first, sum))
        })
        .min_by_key(|&(time, sum)| (sum, time))
        .map(|(time, sum)| (time, (sum + 2) / 4))
}

fn fuel_ink(name: &str) -> Color {
    let pal = theme::pal();
    match name {
        "wind" | "solar" | "hydro" => pal.primary,
        "nuclear" => pal.secondary,
        "gas" => pal.warn,
        "coal" => pal.alert,
        _ => pal.muted,
    }
}

fn zero_carbon(mix: &GridMix) -> f64 {
    mix.fuels
        .iter()
        .filter(|f| matches!(f.name.as_str(), "wind" | "solar" | "hydro" | "nuclear"))
        .map(|f| f.percent)
        .sum()
}

fn mix_view(buf: &mut Buffer, area: Rect, mix: Option<&GridMix>, state: &SceneState) {
    theme::fill(buf, row(area, 0), BAR);
    write(buf, row(area, 0), "GENERATION MIX", bold(TEAL));
    let Some(mix) = mix else {
        write(buf, row(area, 1), "No generation data", fg(MUTED));
        return;
    };
    let age = state.clock.saturating_sub(mix.start) / 60;
    let stamp = format!(
        "{}Z{}",
        utc(mix.start),
        if age > 60 { " / stale" } else { "" }
    );
    write(
        buf,
        row(area, 1),
        &stamp,
        fg(if age > 60 { AMBER } else { MUTED }),
    );
    let mut bars = Rect::new(area.x, area.y + 2, area.width, area.height - 2);
    if area.height >= 12 && area.width >= 26 {
        let spare = bars.height.saturating_sub(mix.fuels.len() as u16);
        let dial = if spare >= 4 {
            bars.y += spare;
            bars.height -= spare;
            Rect::new(area.x, area.y + 2, area.width, spare)
        } else {
            bars.width = (area.width / 2).max(20);
            Rect::new(bars.right(), bars.y, area.width - bars.width, bars.height)
        };
        right(
            buf,
            row(area, 0),
            &format!("ZERO {:.0}%", zero_carbon(mix)),
            bold(MINT),
        );
        donut(buf, dial, state, mix);
    }
    for (i, fuel) in mix.fuels.iter().take(usize::from(bars.height)).enumerate() {
        fuel_bar(buf, row(bars, i as u16), fuel, state.ascii);
    }
}

fn fuel_bar(buf: &mut Buffer, r: Rect, fuel: &GridFuel, ascii: bool) {
    let label: String = fuel.name.chars().take(9).collect();
    let ink = fuel_ink(&fuel.name);
    write(
        buf,
        r,
        &format!("{label:<9} {:>5.1}%", fuel.percent),
        fg(ink),
    );
    let width = r.width.saturating_sub(17);
    let filled = (f64::from(width) * fuel.percent / 100.0).round() as u16;
    let active = filled.max(u16::from(fuel.percent > 0.0)).min(width);
    let track = Rect::new(r.x + 17, r.y, width, 1);
    write(
        buf,
        track,
        &if ascii { "-" } else { "░" }.repeat(usize::from(width)),
        fg(GRID),
    );
    write(
        buf,
        track,
        &if ascii { "=" } else { "█" }.repeat(usize::from(active)),
        fg(ink),
    );
}

fn mix_signature(mix: &GridMix) -> u64 {
    let mut data = holo::Signature::new();
    for fuel in &mix.fuels {
        data.push(fuel.name.len() as u64);
        for b in fuel.name.bytes() {
            data.push(u64::from(b));
        }
        data.push(fuel.percent.to_bits());
    }
    holo::sig_hash(&[
        821,
        mix.start,
        data.finish(),
        holo::palette_hash(theme::pal()) as u64,
    ])
}

fn arcs(mix: &GridMix) -> impl Iterator<Item = (f32, f32, Color)> + '_ {
    let mut start = -TAU / 4.0;
    mix.fuels.iter().filter(|f| f.percent > 0.0).map(move |f| {
        let span = TAU * f.percent as f32 / 100.0;
        let gap = 0.024_f32.min(span * 0.2);
        let arc = (start + gap, start + span - gap, fuel_ink(&f.name));
        start += span;
        arc
    })
}

fn gpu_enabled(state: &SceneState) -> bool {
    !state.ascii && !state.reduced_color && kitty::is_active()
}

fn donut(buf: &mut Buffer, area: Rect, state: &SceneState, mix: &GridMix) {
    if gpu_enabled(state)
        && kitty::render_panel_raw(area, mix_signature(mix), |pix| draw_donut(pix, mix))
    {
        holo::register_rect(area);
    } else {
        with_braille(area, buf, state.ascii, state.reduced_color, |grid| {
            let (x, y) = ((grid.width() - 1.0) / 2.0, (grid.height() - 1.0) / 2.0);
            let radius = x.min(y);
            grid.ring((x, y), radius, GRID, 1);
            for (from, to, ink) in arcs(mix) {
                let steps = ((to - from) * radius as f32).ceil() as usize;
                for k in 0..=steps {
                    let a = f64::from(from + (to - from) * k as f32 / steps.max(1) as f32);
                    for r in [radius * 0.72, radius * 0.84] {
                        grid.dot(x + r * a.cos(), y + r * a.sin(), ink, 4);
                    }
                }
            }
        });
    }
    if area.width >= 14 && area.height >= 8 {
        let mid = area.y + area.height / 2;
        let x = area.x + (area.width - 4) / 2;
        write(
            buf,
            Rect::new(x, mid - 1, 4, 1),
            "ZERO",
            fg(theme::pal().muted),
        );
        write(
            buf,
            Rect::new(x, mid, 4, 1),
            &format!("{:>3.0}%", zero_carbon(mix)),
            bold(theme::pal().primary),
        );
    }
}

fn draw_donut(pix: &mut fb::PixelFb, mix: &GridMix) {
    fb::draw_cockpit_backdrop(pix);
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    let (x, y) = (pix.w as f32 * 0.5, pix.h as f32 * 0.5);
    let radius = x.min(y) * 0.93;
    let point = |r: f32, a: f32| (x + radius * r * a.cos(), y + radius * r * a.sin());
    for r in [0.60, 0.96] {
        pix.ring_aa(x, y, radius * r, edge, 0.85, 1.8, 0.9, true);
    }
    for i in 0..60 {
        let a = TAU * i as f32 / 60.0;
        let inner = if i % 5 == 0 { 0.94 } else { 0.97 };
        pix.line_aa(
            point(inner, a),
            point(1.02, a),
            color_rgb(pal.muted),
            0.5,
            0.0,
            0.7,
            false,
        );
    }
    for (from, to, ink) in arcs(mix) {
        fill_donut_arc(pix, (x, y), radius, from, to, color_rgb(ink));
    }
    let clean = zero_carbon(mix).round() as usize;
    for i in 0..100 {
        let a = TAU * (i as f32 / 100.0 - 0.25);
        let ink = if i < clean { pal.primary } else { pal.grid };
        pix.line_aa(
            point(0.51, a),
            point(0.56, a),
            color_rgb(ink),
            0.75,
            0.8,
            0.9,
            false,
        );
    }
    pix.draw_hud_ticks(edge);
}

fn fill_donut_arc(
    pix: &mut fb::PixelFb,
    center: (f32, f32),
    radius: f32,
    from: f32,
    to: f32,
    rgb: [u8; 3],
) {
    let (cx, cy) = center;
    let r_in = radius * 0.65;
    let r_out = radius * 0.91;
    let span = (to - from).max(0.0);
    if span <= 1e-4 || r_out <= r_in {
        return;
    }
    let pad = (1.6 / r_out).min(span * 0.18);
    let x0 = (cx - r_out - 2.0).max(0.0) as usize;
    let x1 = ((cx + r_out + 2.0) as usize).min(pix.w);
    let y0 = (cy - r_out - 2.0).max(0.0) as usize;
    let y1 = ((cy + r_out + 2.0) as usize).min(pix.h);
    for py in y0..y1 {
        let dy = py as f32 - cy;
        for px in x0..x1 {
            let dx = px as f32 - cx;
            let dist = dx.hypot(dy);
            if dist < r_in - 1.2 || dist > r_out + 1.2 {
                continue;
            }
            let rel = (dy.atan2(dx) - from).rem_euclid(TAU);
            let cov = arc_coverage(dist, r_in, r_out, rel, span, pad);
            if cov > 0.01 {
                let t = ((dist - r_in) / (r_out - r_in)).clamp(0.0, 1.0);
                let rim = if t > 0.91 { 1.0 } else { 0.62 + 0.34 * t };
                pix.blend_over(px, py, rgb, cov * rim);
            }
        }
    }
}

fn arc_coverage(dist: f32, r_in: f32, r_out: f32, rel: f32, span: f32, pad: f32) -> f32 {
    let aa_r = (dist - r_in + 0.5)
        .clamp(0.0, 1.0)
        .min((r_out - dist + 0.5).clamp(0.0, 1.0));
    let aa_a = ((rel - pad) * dist + 0.5)
        .clamp(0.0, 1.0)
        .min(((span - pad - rel) * dist + 0.5).clamp(0.0, 1.0));
    aa_r * aa_a
}

fn carbon_ink(v: u16) -> Color {
    let pal = theme::pal();
    match v {
        0..100 => pal.primary,
        100..200 => pal.warn,
        _ => pal.alert,
    }
}

struct Forecast<'a> {
    rows: &'a [GridPeriod],
    start: u64,
    units: u32,
    low: Option<u64>,
}

impl Forecast<'_> {
    fn signature(&self) -> u64 {
        let mut data = holo::Signature::new();
        for p in self.rows {
            data.push(p.start);
            data.push(p.forecast.map_or(u64::MAX, u64::from));
            data.push(p.actual.map_or(u64::MAX, u64::from));
        }
        holo::sig_hash(&[
            822,
            self.start,
            self.low.unwrap_or(u64::MAX),
            u64::from(self.units),
            data.finish(),
            holo::palette_hash(theme::pal()) as u64,
        ])
    }

    fn points(&self) -> impl Iterator<Item = (u64, u16)> {
        let range = self.start..self.start.saturating_add(HORIZON);
        self.rows
            .iter()
            .filter(move |p| range.contains(&p.start))
            .filter_map(|p| Some((p.start, p.forecast?)))
    }

    fn draw(&self, pix: &mut fb::PixelFb) {
        fb::draw_cockpit_backdrop(pix);
        let pal = theme::pal();
        let edge = color_rgb(pal.edge);
        let (w, h) = (
            pix.w.saturating_sub(9) as f32,
            pix.h.saturating_sub(9) as f32,
        );
        let x = |time: u64| 4.0 + (time - self.start) as f32 / HORIZON as f32 * w;
        let y = |v: u16| 4.0 + h * (1.0 - f32::from(v) / self.units as f32);
        for v in [100, 200] {
            pix.hline_1px(y(v).round() as usize, color_rgb(carbon_ink(v)), 0.55, 3);
        }
        for k in 1..4 {
            pix.vline_1px(
                x(self.start + k * HORIZON / 4).round() as usize,
                edge,
                0.7,
                3,
            );
        }
        if let Some(low) = self.low {
            clean_band(pix, x(low), x(low + 4 * GRID_PERIOD));
        }
        let mut prev = None;
        for (time, v) in self.points() {
            let p = (x(time), y(v));
            let rgb = color_rgb(carbon_ink(v));
            if let Some((t, a)) = prev
                && time.saturating_sub(t) == GRID_PERIOD
            {
                pix.area_fill_grad(a, p, h + 4.0, rgb, 0.28);
                pix.line_aa(a, p, rgb, 1.05, 3.5, 0.88, true);
            } else {
                pix.dot_glow(p.0, p.1, rgb, 1.4, 3.0, 0.95, true);
            }
            prev = Some((time, p));
        }
        if let Some((_, v)) = self.points().find(|&(t, _)| t == self.start) {
            let rgb = color_rgb(carbon_ink(v));
            pix.dot_glow(x(self.start), y(v), rgb, 2.0, 8.0, 0.65, true);
            pix.pixel_blip(x(self.start), y(v), rgb, color_rgb(pal.text), 4);
        }
        pix.draw_hud_ticks(edge);
    }
}

fn clean_band(pix: &mut fb::PixelFb, left: f32, right: f32) {
    let accent = color_rgb(theme::pal().primary);
    pix.fill_rect_over(
        left as usize,
        0,
        (right - left).ceil() as usize,
        pix.h,
        accent,
        0.18,
    );
    let bottom = pix.h.saturating_sub(3) as f32;
    for (x, dir) in [(left, 1.0), (right, -1.0)] {
        pix.line_aa((x, 2.0), (x, bottom), accent, 0.9, 4.0, 0.85, true);
        for y in [2.0, bottom] {
            pix.line_aa(
                (x, y),
                (x + dir * (right - left) * 0.32, y),
                accent,
                1.3,
                3.0,
                1.0,
                true,
            );
        }
    }
}

fn chart(buf: &mut Buffer, area: Rect, state: &SceneState, rows: &[GridPeriod], stale: bool) {
    theme::fill(buf, row(area, 0), BAR);
    write(buf, row(area, 0), "CARBON FORECAST / 48h", bold(TEAL));
    let start = state.clock / GRID_PERIOD * GRID_PERIOD;
    let peak = rows
        .iter()
        .filter(|p| (start..start.saturating_add(HORIZON)).contains(&p.start))
        .filter_map(|p| p.forecast)
        .max();
    let Some(peak) = peak else {
        write(buf, row(area, 1), "No forecast", fg(MUTED));
        return;
    };
    if area.height < 4 {
        return;
    }
    let units = u32::from(peak).div_ceil(50).max(1) * 50;
    let units = if gpu_enabled(state) {
        units.max(200)
    } else {
        units
    };
    let low = recommended(rows, state.clock, stale).map(|(start, _)| start);
    let forecast = Forecast {
        rows,
        start,
        units,
        low,
    };
    let inset = if units >= 1000 { 6 } else { 4 };
    let body = Rect::new(
        area.x + inset,
        area.y + 1,
        area.width - inset,
        area.height - 2,
    );
    write(buf, row(area, 1), &format!("{units}"), fg(MUTED));
    write(buf, row(area, area.height - 2), "0", fg(MUTED));
    let axis = row(area, area.height - 1);
    write(buf, axis, "NOW", fg(MUTED));
    right(buf, axis, "+48h", fg(MUTED));
    if body.width >= 28 {
        for k in 1..4 {
            write(
                buf,
                Rect::new(body.x + body.width / 4 * k - 2, axis.y, 4, 1),
                &format!("+{}h", k * 12),
                fg(MUTED),
            );
        }
    }
    plot_forecast(buf, body, state, &forecast);
}

fn plot_forecast(buf: &mut Buffer, body: Rect, state: &SceneState, forecast: &Forecast) {
    let Forecast {
        start, units, low, ..
    } = *forecast;
    if gpu_enabled(state)
        && kitty::render_panel_raw(body, forecast.signature(), |pix| forecast.draw(pix))
    {
        holo::register_rect(body);
        return;
    }
    with_braille(body, buf, state.ascii, state.reduced_color, |grid| {
        let w = grid.width() - 1.0;
        let h = grid.height() - 1.0;
        grid.grid_hline(h * 0.5, GRID, 4);
        if let Some(t) = low {
            for time in [t, t + 4 * GRID_PERIOD] {
                grid.grid_vline((time - start) as f64 * w / HORIZON as f64, TEAL, 3);
            }
        }
        let mut prev = None;
        for (time, v) in forecast.points() {
            let x = (time - start) as f64 * w / HORIZON as f64;
            let y = h * (1.0 - f64::from(v) / f64::from(units));
            if let Some((t, a)) = prev
                && time.saturating_sub(t) == GRID_PERIOD
            {
                grid.line(a, (x, y), carbon_ink(v), 4);
            } else {
                grid.dot(x, y, carbon_ink(v), 4);
            }
            prev = Some((time, (x, y)));
        }
    });
}

pub(crate) fn demo(snap: &mut Snapshot) {
    const START: u64 = 1_791_072_000 / GRID_PERIOD * GRID_PERIOD;
    let periods = (0..96)
        .map(|i| GridPeriod {
            start: START + i * GRID_PERIOD,
            actual: (i == 0).then_some(143),
            forecast: Some(
                (111.0 + 52.0 * (i as f64 / 7.5).cos() + 21.0 * (i as f64 / 3.0).sin()) as u16,
            ),
        })
        .collect();
    let fuels = [
        ("wind", 41.0),
        ("gas", 22.0),
        ("nuclear", 16.0),
        ("imports", 11.0),
        ("hydro", 6.0),
        ("solar", 4.0),
    ]
    .into_iter()
    .map(|(name, percent)| GridFuel {
        name: name.into(),
        percent,
    })
    .collect();
    snap.grid = Some(Arc::new(GridReport {
        periods,
        mix: Some(GridMix {
            start: START,
            fuels,
        }),
        ..GridReport::default()
    }));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // Shared view fixture exercises the actual Kitty dispatch and clipped cell paths.
    pub(crate) fn check_modes(
        key: &str,
        snap: Snapshot,
        draw: fn(&mut Buffer, Rect, &SceneState),
        panels: usize,
    ) -> String {
        let snapshots = std::collections::BTreeMap::from([(key.to_owned(), snap)]);
        let mut state = SceneState {
            tick: 0,
            clock: 1_791_072_000,
            seed: 1,
            rotation: 0,
            tracking: None,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            audio: None,
            signals: None,
            probe: None,
            observer: ("", 0.0, 0.0),
            demo: true,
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
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            accent: MINT,
            ascii: true,
            reduced_color: false,
            reactive: false,
            snapshots: &snapshots,
        };
        let caps = kitty::GpuCaps {
            mode: kitty::GpuMode::KittyDirect,
            ..Default::default()
        };
        let mut text = String::new();
        for (w, h) in [
            (0, 0),
            (1, 1),
            (55, 2),
            (44, 18),
            (55, 18),
            (160, 50),
            (80, 24),
        ] {
            holo::begin_frame(caps, false, false, false);
            let area = Rect::new(2, 3, w, h);
            let mut buf = Buffer::empty(area);
            draw(&mut buf, area, &state);
            holo::skip_rects(|rects| assert!(rects.is_empty()));
            text = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(text.is_ascii());
        }
        state.ascii = false;
        let area = Rect::new(2, 3, 80, 24);
        for reduced in [true, false] {
            state.reduced_color = reduced;
            holo::begin_frame(caps, false, false, false);
            let mut buf = Buffer::empty(area);
            draw(&mut buf, area, &state);
            let expected = if reduced { 0 } else { panels };
            holo::skip_rects(|rects| assert_eq!(rects.len(), expected));
        }
        holo::begin_frame(Default::default(), false, false, false);
        text
    }

    pub(crate) fn pixels(w: usize, h: usize, draw: impl Fn(&mut fb::PixelFb)) -> Vec<u8> {
        let mut pix = fb::PixelFb::default();
        pix.resize_clear(w, h);
        fb::draw_cockpit_backdrop(&mut pix);
        let base = pix.rgba.clone();
        draw(&mut pix);
        let (pixels, remainder) = pix.rgba.as_chunks::<4>();
        assert!(remainder.is_empty());
        assert_eq!(pixels.len(), w * h);
        assert!(pixels.iter().all(|p| p[3] == 255));
        assert!(pix.rgba.iter().zip(base).filter(|(a, b)| **a != *b).count() > w);
        let first = pix.rgba.clone();
        pix.resize_clear(w, h);
        draw(&mut pix);
        assert_eq!(first, pix.rgba);
        first
    }

    #[test]
    fn grid_ascii_tiny_and_kitty_panels() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let text = check_modes("grid", snap, render, 2);
        assert!(text.contains("ZERO 67%"));
        assert!(text.contains("LOW 2h"));
    }

    #[test]
    fn gpu_mix_and_forecast_remove_the_clean_band_when_stale() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = snap.grid.unwrap();
        let mix = report.mix.as_ref().unwrap();
        pixels(180, 152, |pix| draw_donut(pix, mix));
        let rows = &report.periods;
        let start = rows[0].start;
        let mut forecast = Forecast {
            rows,
            start,
            units: 200,
            low: recommended(rows, start, false).map(|p| p.0),
        };
        let sig = forecast.signature();
        let live = pixels(401, 120, |pix| forecast.draw(pix));
        forecast.low = recommended(rows, start, true).map(|p| p.0);
        assert_eq!(forecast.low, None);
        assert_ne!(forecast.signature(), sig);
        let stale = pixels(401, 120, |pix| forecast.draw(pix));
        assert_ne!(live, stale);
    }

    #[test]
    fn stale_forecast_never_suggests_a_low_window() {
        let t = 1_791_072_000;
        let mut snap = Snapshot {
            fetched: t,
            ..Snapshot::default()
        };
        demo(&mut snap);
        let mut report = snap.grid.as_deref().unwrap().clone();
        assert!(!intensity_is_stale(&snap, &report, t + 3600, false));
        assert!(intensity_is_stale(&snap, &report, t + 3601, false));
        assert!(window_label(&report, t, false).starts_with("LOW 2h"));
        report.intensity_cached = true;
        assert!(intensity_is_stale(&snap, &report, t, false));
        assert!(!window_label(&report, t, true).contains("LOW 2h"));
        assert!(!intensity_is_stale(&snap, &report, t + 7200, true));
    }

    #[test]
    fn overnight_window_marks_the_end_on_the_next_utc_date() {
        let midnight = (1_800_000_000 / 86_400 + 1) * 86_400;
        let start = midnight - 3 * GRID_PERIOD;
        let report = GridReport {
            periods: (0..4)
                .map(|i| GridPeriod {
                    start: start + i * GRID_PERIOD,
                    actual: None,
                    forecast: Some(90),
                })
                .collect(),
            ..GridReport::default()
        };
        assert!(window_label(&report, start, false).contains("22:30-00:30Z+1d"));
    }

    #[test]
    fn lowest_forecast_requires_complete_uninterrupted_future_periods() {
        let start = 1_800_000_000;
        let rows: Vec<_> = [12, 12, 12, 12, 3, 3, 3, 3, 8, 8, 8, 8]
            .into_iter()
            .enumerate()
            .map(|(i, v)| GridPeriod {
                start: start + (if i > 5 { i + 1 } else { i }) as u64 * GRID_PERIOD,
                actual: None,
                forecast: Some(v),
            })
            .collect();
        assert_eq!(
            lowest_window(&rows, start),
            Some((start + 7 * GRID_PERIOD, 6))
        );
        assert_eq!(lowest_window(&rows[5..8], start), None);
        assert_eq!(lowest_window(&rows[8..], start + 24 * GRID_PERIOD), None);
    }
}
