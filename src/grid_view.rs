//! Grid Pulse: half-hour national intensity and generation mix from NESO.
use crate::{
    holo::{
        self,
        braille::{BrailleGrid, with_braille},
        cache, color_rgb,
        fb::{self, PixelFb},
        kitty, pip, stage25d as stage,
    },
    model::{GridFuel, GridMix, GridPeriod, GridReport, Snapshot},
    providers::GRID_PERIOD,
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{
    f32::consts::{FRAC_PI_2, TAU},
    sync::Arc,
};

const HORIZON: u64 = 48 * 3600;
const TURN: u64 = 360;
type Point = (f32, f32);

fn rows(area: Rect, offset: u16, height: u16) -> Rect {
    Rect::new(area.x, area.y + offset, area.width, height)
}

fn columns(area: Rect, left: u16) -> (Rect, Rect) {
    (
        Rect {
            width: left,
            ..area
        },
        Rect {
            x: area.x + left + 1,
            width: area.width - left - 1,
            ..area
        },
    )
}

fn bar(buf: &mut Buffer, r: Rect, label: &str, detail: &str) -> bool {
    theme::fill(buf, r, BAR);
    write(buf, r, label, bold(TEAL));
    let fits = usize::from(r.width) > label.len() + detail.len();
    if fits {
        right(buf, r, detail, fg(TEXT));
    }
    fits
}

fn footer(buf: &mut Buffer, r: Rect, demo: bool) {
    let source = if demo {
        "DEMO / GREAT BRITAIN"
    } else {
        "NESO / GREAT BRITAIN"
    };
    if r.width >= 80 {
        bar(
            buf,
            r,
            &format!("{source}   |   30 MIN PERIODS   |   UTC"),
            "ACTUAL  /  DASHED FORECAST",
        );
    } else {
        bar(buf, r, source, "30 MIN / UTC");
    }
}

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let live = state.snapshots.get("grid");
    let title = if state.demo {
        "GREAT BRITAIN / DEMO"
    } else {
        "GREAT BRITAIN / NESO"
    };
    let Some((snap, report)) = live.and_then(|s| Some((s, s.grid.as_deref()?))) else {
        write(buf, row(area, 0), title, bold(TEAL));
        let reason = live
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for NESO");
        write(buf, row(area, 1), reason, fg(MUTED));
        return;
    };
    let stale =
        report.intensity_cached || intensity_is_stale(snap, report, state.clock, state.demo);
    let note = if snap.error.is_some() {
        "Cached data / refresh failed"
    } else if report.mix_cached {
        "Cached generation mix"
    } else {
        ""
    };
    let shown = bar(buf, row(area, 0), title, note);
    let grid = Grid {
        report,
        stale,
        clock: state.clock,
    };
    if area.width >= 96 && area.height >= 24 {
        grid.wide(buf, area, state);
    } else {
        grid.compact(buf, area, state, if shown { "" } else { note });
    }
}

struct Grid<'a> {
    report: &'a GridReport,
    stale: bool,
    clock: u64,
}

impl Grid<'_> {
    fn cards(&self, buf: &mut Buffer, r: Rect) {
        let now = current_label(&self.report.periods, self.clock, self.stale);
        let low = window_label(self.report, self.clock, self.stale);
        let ink = if self.stale {
            AMBER
        } else {
            theme::pal().primary
        };
        write(buf, row(r, 0), &now, bold(ink));
        write(
            buf,
            row(r, 1),
            &low,
            fg(if self.stale { AMBER } else { TEXT }),
        );
    }

    fn compact(&self, buf: &mut Buffer, mut r: Rect, state: &SceneState, note: &str) {
        self.cards(buf, rows(r, 1, r.height.saturating_sub(1)));
        let mut start = 3;
        if !note.is_empty() {
            write(buf, row(r, 3), note, fg(AMBER));
            start += 1;
        }
        if r.width < 40 || r.height < 12 {
            return;
        }
        // Leave at least three rows for the core and five for the forecast.
        if r.height - start > 8 {
            footer(buf, row(r, r.height - 1), state.demo);
            r.height -= 1;
        }
        let h = r.height - start;
        let Some(mix) = &self.report.mix else {
            bar(buf, row(r, start), "GENERATION MIX", "Unavailable");
            self.chart(buf, rows(r, start + 1, h - 1), state);
            return;
        };
        let plot_h = if self.report.periods.is_empty() {
            2
        } else {
            ((u32::from(h) * 2 / 5) as u16).max(5)
        };
        let (hero, matrix) = columns(
            rows(r, start, h - plot_h),
            (u32::from(r.width) * 46 / 100) as u16,
        );
        self.core(buf, hero, state, mix);
        matrix_view(buf, matrix, state, mix, false);
        self.chart(buf, rows(r, r.height - plot_h, plot_h), state);
    }

    fn wide(&self, buf: &mut Buffer, r: Rect, state: &SceneState) {
        let content = rows(r, 1, r.height - 2);
        let (left, mut right) = columns(content, (u32::from(r.width) * 46 / 100) as u16);
        if let Some(mix) = &self.report.mix {
            let count = mix.fuels.iter().filter(|f| f.percent > 0.0).count() as u16;
            let deck =
                ((u32::from(left.height) * 35 / 100) as u16).clamp(9, (count + 8).clamp(9, 16));
            let hero = Rect {
                height: left.height - deck,
                ..left
            };
            self.core(buf, hero, state, mix);
            matrix_view(buf, rows(left, hero.height, deck), state, mix, true);
        } else {
            bar(buf, row(content, 0), "GENERATION MIX", "Unavailable");
            right = rows(content, 1, content.height - 1);
        }
        bar(buf, row(right, 0), "CARBON INTENSITY", "GB / gCO2/kWh");
        self.cards(buf, rows(right, 1, 2));
        bar(buf, row(right, 3), "48H MIN / MEAN / PEAK", &self.stats());
        let strip = (right.height / 6).clamp(4, 8);
        self.chart(buf, rows(right, 4, right.height - 4 - strip), state);
        self.ribbon(buf, rows(right, right.height - strip, strip), state.ascii);
        footer(buf, row(r, r.height - 1), state.demo);
    }

    fn start(&self) -> u64 {
        self.clock / GRID_PERIOD * GRID_PERIOD
    }

    fn stats(&self) -> String {
        let start = self.start();
        let values = self
            .report
            .periods
            .iter()
            .filter(|p| (start..start.saturating_add(HORIZON)).contains(&p.start))
            .filter_map(|p| p.forecast);
        let (lo, hi, sum, n) = values.fold((u16::MAX, 0, 0u64, 0u64), |(lo, hi, sum, n), v| {
            (lo.min(v), hi.max(v), sum + u64::from(v), n + 1)
        });
        if n == 0 {
            return "No forecast".into();
        }
        format!("{lo} / {} / {hi}", (sum + n / 2) / n)
    }

    fn ribbon(&self, buf: &mut Buffer, r: Rect, ascii: bool) {
        let start = self.clock.div_ceil(GRID_PERIOD) * GRID_PERIOD;
        bar(
            buf,
            row(r, 0),
            "NEXT 12H / 30 MIN",
            &format!("{}Z  +12h", utc(start)),
        );
        let mut values = [None; 24];
        for p in self.report.periods.iter().filter(|p| p.start >= start) {
            let i = (p.start - start) / GRID_PERIOD;
            if i < 24 {
                values[i as usize] = p.forecast;
            }
        }
        let peak = values.iter().flatten().copied().max().unwrap_or(1).max(1);
        for (i, v) in values.into_iter().enumerate() {
            let x = |k: usize| r.x + (usize::from(r.width) * k / 24) as u16;
            let cell = Rect::new(x(i), r.y + 1, x(i + 1) - x(i), r.height - 1);
            strip_bar(buf, cell, v, peak, ascii);
        }
    }
}

fn strip_bar(buf: &mut Buffer, r: Rect, value: Option<u16>, peak: u16, ascii: bool) {
    let Some(v) = value else {
        write(buf, row(r, r.height - 1), "-", fg(MUTED));
        return;
    };
    let h = r.height - 1;
    let lit = (u32::from(v) * u32::from(h)).div_ceil(u32::from(peak)) as u16;
    let block = if ascii { "#" } else { "⣿" };
    let ink = carbon_ink(v);
    for i in 0..h {
        let (ch, c) = if i + lit >= h {
            (block, ink)
        } else {
            (".", GRID)
        };
        write(buf, row(r, i), &ch.repeat(usize::from(r.width - 1)), fg(c));
    }
    let label = v.to_string();
    if label.len() < usize::from(r.width) {
        write(buf, row(r, h), &label, fg(ink));
    } else {
        write(buf, row(r, h), block, fg(ink));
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

const BUSES: [&str; 4] = ["RENEWABLES", "NUCLEAR", "FOSSIL", "IMPORTS/OTH"];
const SHORT: [&str; 4] = ["REN", "NUC", "FOS", "OTH"];

fn bus_index(name: &str) -> usize {
    match name {
        "wind" | "solar" | "hydro" => 0,
        "nuclear" => 1,
        "gas" | "coal" => 2,
        _ => 3,
    }
}

fn bus_ink(i: usize) -> Color {
    let pal = theme::pal();
    [pal.primary, pal.secondary, pal.warn, pal.reticle][i]
}

fn fuel_ink(name: &str) -> Color {
    let p = theme::pal();
    match name {
        "solar" => p.heat[4],
        "hydro" => p.kernel,
        "coal" => p.alert,
        "biomass" => p.heat[2],
        "other" => p.muted,
        _ => bus_ink(bus_index(name)),
    }
}

fn shares(mix: &GridMix) -> [f64; 4] {
    let mut groups = [0.0; 4];
    for f in mix.fuels.iter().filter(|f| f.percent > 0.0) {
        groups[bus_index(&f.name)] += f.percent;
    }
    groups
}

fn matrix_view(buf: &mut Buffer, r: Rect, state: &SceneState, mix: &GridMix, wide: bool) {
    let groups = shares(mix);
    let clean = format!("ZERO {:.0}%", groups[0] + groups[1]);
    bar(buf, row(r, 0), "GENERATION MIX", &clean);
    let stamp = if state.clock.saturating_sub(mix.start) > 3600 {
        "stale"
    } else {
        "UTC"
    };
    let info = format!("{}Z / {stamp}", utc(mix.start));
    if r.width < 24 {
        write(buf, row(r, 1), &clean, bold(theme::pal().primary));
    } else {
        write(
            buf,
            row(r, 1),
            &info,
            fg(if stamp == "stale" { AMBER } else { MUTED }),
        );
    }
    let n = mix.fuels.iter().filter(|f| f.percent > 0.0).count();
    let totals = matrix_totals(wide, r.height, n as u16);
    let fuels = rows(r, 2, r.height.saturating_sub(2 + totals));
    let cols = n
        .div_ceil(usize::from(fuels.height.max(1)))
        .clamp(1, usize::from(r.width / 11).max(1));
    for (i, f) in mix.fuels.iter().filter(|f| f.percent > 0.0).enumerate() {
        let cell = matrix_cell(fuels, i, cols);
        if !cell.is_empty() {
            let label: String = f
                .name
                .chars()
                .filter(|c| !state.ascii || c.is_ascii())
                .take(11)
                .collect();
            share_bar(buf, cell, &label, f.percent, fuel_ink(&f.name), state.ascii);
        }
    }
    if totals > 0 {
        bus_totals(buf, rows(r, r.height - totals, totals), groups, state.ascii);
    }
}

fn matrix_totals(wide: bool, h: u16, n: u16) -> u16 {
    match h.saturating_sub(2 + n) {
        5.. => 5,
        2.. => 2,
        _ if wide => 2,
        _ => 0,
    }
}

fn matrix_cell(r: Rect, i: usize, cols: usize) -> Rect {
    let h = usize::from(r.height.max(1));
    let w = r.width / cols as u16;
    if i >= h * cols {
        return Rect::default();
    }
    Rect {
        x: r.x + (i / h) as u16 * w,
        width: w - u16::from(cols > 1),
        ..row(r, (i % h) as u16)
    }
}

fn bus_totals(buf: &mut Buffer, mut r: Rect, groups: [f64; 4], ascii: bool) {
    if r.height == 5 {
        bar(buf, row(r, 0), "SOURCE BUSES", "SHARE");
        r = rows(r, 1, 4);
    }
    for (i, v) in groups.into_iter().enumerate() {
        let cell = matrix_cell(r, i, 4 / usize::from(r.height));
        let name = if cell.width >= 18 { BUSES[i] } else { SHORT[i] };
        share_bar(buf, cell, name, v, bus_ink(i), ascii);
    }
}

fn share_bar(buf: &mut Buffer, r: Rect, name: &str, value: f64, ink: Color, ascii: bool) {
    let label = r.width.saturating_sub(6).min(11);
    write(buf, Rect { width: label, ..r }, name, fg(ink));
    let number = Rect::new(r.x + label, r.y, 6, 1);
    right(buf, number, &format!("{value:.1}%"), bold(ink));
    let width = r.width.saturating_sub(label + 8);
    let active = (f64::from(width) * value / 100.0).round() as usize;
    let track = Rect::new(r.x + label + 8, r.y, width, 1);
    write(
        buf,
        track,
        &if ascii { "-" } else { "⠤" }.repeat(width as usize),
        fg(GRID),
    );
    write(
        buf,
        track,
        &if ascii { "=" } else { "⣿" }.repeat(active.max(usize::from(value > 0.0))),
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
        let arc = (start, start + span, fuel_ink(&f.name));
        start += span;
        arc
    })
}

fn gpu_enabled(state: &SceneState) -> bool {
    !state.ascii && !state.reduced_color && kitty::is_active()
}

impl Grid<'_> {
    fn core(&self, buf: &mut Buffer, r: Rect, state: &SceneState, mix: &GridMix) {
        let sig = holo::sig_hash(&[821, mix_signature(mix), stage::anim_step(state.tick, TURN)]);
        if r.height >= 3
            && gpu_enabled(state)
            && kitty::render_panel_raw(r, sig, |pix| draw_core(pix, mix, state.tick))
        {
            holo::register_rect(r);
        } else {
            with_braille(r, buf, state.ascii, state.reduced_color, |g| {
                braille_core(g, mix, state.tick)
            });
        }
        let current = self
            .report
            .periods
            .iter()
            .rev()
            .find(|p| p.start <= self.clock)
            .and_then(|p| p.actual.or(p.forecast));
        core_labels(buf, r, shares(mix), current, state.ascii);
    }
}

fn center_text(buf: &mut Buffer, r: Rect, x: u16, label: &str, ink: Color, ascii: bool) {
    let len = label.len() as u16;
    let left = x.saturating_sub(len / 2).min(r.width.saturating_sub(len));
    pip::put_pal_text(
        buf,
        Rect {
            x: r.x + left,
            width: len.min(r.width),
            ..r
        },
        label,
        ink,
        true,
        ascii,
    );
}

fn core_labels(buf: &mut Buffer, r: Rect, groups: [f64; 4], current: Option<u16>, ascii: bool) {
    let pal = theme::pal();
    let y = r.height.saturating_sub(1) / 2;
    let compact = r.width < 32;
    let clean = if compact {
        format!("{:.0}%", groups[0] + groups[1])
    } else {
        format!("ZERO {:.0}%", groups[0] + groups[1])
    };
    center_text(buf, row(r, y), r.width / 2, &clean, pal.primary, ascii);
    if r.height >= 6
        && let Some(v) = current
    {
        let label = if compact {
            format!("{v}")
        } else {
            format!("{v} gCO2")
        };
        center_text(buf, row(r, y + 1), r.width / 2, &label, pal.text, ascii);
    }
    if r.height < 6 {
        return;
    }
    for (i, v) in groups.into_iter().enumerate() {
        let x = if i.is_multiple_of(2) {
            r.width / 7
        } else {
            r.width - r.width / 7
        };
        let top = (r.height / 6).max(1);
        let y = if i < 2 { top } else { r.height - top };
        let tag = if r.width >= 48 { BUSES[i] } else { SHORT[i] };
        let pct = if compact {
            format!("{v:.0}%")
        } else {
            format!("{v:.1}%")
        };
        center_text(buf, row(r, y - 1), x, tag, bus_ink(i), ascii);
        center_text(buf, row(r, y), x, &pct, pal.text, ascii);
    }
}

#[derive(Clone, Copy)]
struct Rotor {
    center: Point,
    radius: f32,
}

impl Rotor {
    fn new(w: f32, h: f32) -> Self {
        Self {
            center: (w * 0.5, h * 0.5),
            radius: (h * 0.46).min(w * 0.305),
        }
    }

    fn polar(self, r: f32, a: f32) -> Point {
        (
            self.center.0 + self.radius * r * a.cos(),
            self.center.1 + self.radius * r * a.sin(),
        )
    }

    fn bus(self, i: usize) -> (Point, Point, f32) {
        let (x, y) = self.center;
        let sx = if i.is_multiple_of(2) { -1.0 } else { 1.0 };
        let sy = if i < 2 { -1.0 } else { 1.0 };
        let hub = (x + sx * x * 0.715, y + sy * y * 0.665);
        let socket = (x + sx * self.radius * 0.95, y + sy * self.radius * 0.34);
        (hub, socket, (x * 0.215).min(y * 0.27))
    }
}

fn draw_core(pix: &mut PixelFb, mix: &GridMix, tick: u64) {
    let key = cache::BackdropKey {
        tag: 847,
        w: pix.w as u16,
        h: pix.h as u16,
        pal_hash: holo::palette_hash(theme::pal()),
        params: mix_signature(mix),
    };
    let rotor = Rotor::new(pix.w as f32, pix.h as f32);
    let groups = shares(mix);
    // Both calibrated rings change only with the source report. Bake their coverage once.
    cache::get_or_render(pix, key, false, |pix| {
        core_backdrop(pix, rotor, mix, groups)
    });
    let phase = stage::anim_phase(tick, TURN);
    turbine(pix, rotor, phase * TAU);
    for (i, v) in groups.into_iter().enumerate() {
        conduit(pix, rotor, i, v as f32, phase * 5.0);
    }
}

fn core_backdrop(pix: &mut PixelFb, rotor: Rotor, mix: &GridMix, groups: [f64; 4]) {
    fb::draw_cockpit_backdrop(pix);
    let p = theme::pal();
    let edge = color_rgb(p.edge);
    let (x, y) = rotor.center;
    let r = rotor.radius;
    for i in 0..48 {
        let a = i as f32 * TAU / 48.0;
        pix.line_aa(
            rotor.polar(1.01, a),
            rotor.polar(2.5, a),
            edge,
            0.45,
            0.0,
            0.32,
            false,
        );
        pix.line_aa(
            rotor.polar(0.991, a),
            rotor.polar(1.03, a),
            color_rgb(p.muted),
            0.7,
            0.0,
            0.7,
            false,
        );
    }
    for s in [0.395, 0.43, 0.685, 0.81, 0.99, 1.12, 1.38] {
        pix.ring_aa(x, y, r * s, edge, 0.9, 2.0, 0.8, true);
    }
    for (a, b, ink) in arcs(mix) {
        stage::draw_arc_band(
            pix,
            rotor.center,
            r * 0.83,
            r * 0.97,
            a,
            b,
            color_rgb(ink),
            0.96,
        );
    }
    collar(pix, rotor, (groups[0] + groups[1]) as f32);
    pix.dot_glow(x, y, color_rgb(p.night_bg), r * 0.37, 1.0, 1.0, false);
    for (i, v) in groups.into_iter().enumerate() {
        let (hub, _, size) = rotor.bus(i);
        let rgb = color_rgb(if v > 0.0 { bus_ink(i) } else { p.edge });
        stage::fill_hex_glass(pix, hub, size, 0.0, rgb, 0.26);
        stage::draw_hex_ring(pix, hub, size, 0.0, rgb, 1.0, 3.0, 0.87, true);
        stage::draw_hex_ring(pix, hub, size * 0.86, 0.0, rgb, 0.55, 0.0, 0.65, false);
    }
    stage::draw_chamber_frame(pix, edge, color_rgb(p.primary));
}

fn collar(pix: &mut PixelFb, rotor: Rotor, pct: f32) {
    let p = theme::pal();
    let r = rotor.radius;
    let end = -FRAC_PI_2 + TAU * pct.clamp(0.0, 100.0) / 100.0;
    for (from, to, ink) in [(-FRAC_PI_2, end, p.primary), (end, TAU - FRAC_PI_2, p.edge)] {
        stage::draw_arc_band(
            pix,
            rotor.center,
            r * 0.715,
            r * 0.782,
            from,
            to,
            color_rgb(ink),
            1.0,
        );
    }
    for i in 0..100 {
        let a = -FRAC_PI_2 + TAU * i as f32 / 100.0;
        let start = if i % 10 == 0 { 0.693 } else { 0.712 };
        pix.line_aa(
            rotor.polar(start, a),
            rotor.polar(0.79, a),
            color_rgb(p.base),
            0.62,
            0.0,
            1.0,
            false,
        );
    }
}

// Route from the nearest face, leaving the manifold readout unobstructed.
fn bus_path(hub: Point, socket: Point, size: f32) -> ([Point; 4], usize) {
    let dx = socket.0 - hub.0;
    let dy = socket.1 - hub.1;
    let port = if dx.abs() > dy.abs() {
        (hub.0 + dx.signum() * size, hub.1)
    } else {
        (hub.0, hub.1 + dy.signum() * size * 0.866)
    };
    pip::chamfer_path(port, socket, 0.0)
}

fn conduit(pix: &mut PixelFb, rotor: Rotor, i: usize, pct: f32, phase: f32) {
    let (hub, socket, size) = rotor.bus(i);
    let (path, n) = bus_path(hub, socket, size);
    let pct = pct.clamp(0.0, 100.0);
    let strength = (pct / 100.0).sqrt();
    let rgb = stage::scale_rgb(color_rgb(bus_ink(i)), 0.18 + strength);
    let count = (pct / 10.0).ceil() as usize;
    stage::draw_conduit_pulse(
        pix,
        &path[..n],
        rgb,
        color_rgb(theme::pal().text),
        phase,
        count,
        0.56 + strength * 1.6,
    );
    pix.ring_aa(socket.0, socket.1, 3.3, rgb, 0.85, 2.0, 0.95, true);
}

fn turbine(pix: &mut PixelFb, rotor: Rotor, angle: f32) {
    let p = theme::pal();
    for i in 0..12 {
        let theta = TAU * i as f32 / 12.0;
        let a = theta + angle;
        let face = [
            rotor.polar(0.44, a),
            rotor.polar(0.66, a + 0.20),
            rotor.polar(0.66, a + 0.47),
            rotor.polar(0.44, a + 0.12),
        ];
        let rgb = stage::lerp_rgb(
            color_rgb(p.secondary),
            color_rgb(p.primary),
            0.5 + 0.5 * a.sin(),
        );
        stage::fill_scan_quad(pix, face, rgb, 137);
        pix.line_aa(face[0], face[1], rgb, 1.1, 3.5, 0.9, true);
        pix.line_aa(face[1], face[2], color_rgb(p.text), 0.65, 1.7, 0.76, true);
        pix.line_aa(
            rotor.polar(0.392, theta),
            rotor.polar(0.427, theta),
            rgb,
            1.3,
            1.0,
            0.75,
            true,
        );
        let b = theta - angle;
        pix.line_aa(
            rotor.polar(0.384, b),
            rotor.polar(0.384, b + 0.31),
            color_rgb(p.secondary),
            1.35,
            3.0,
            0.92,
            true,
        );
    }
}

fn braille_core(g: &mut BrailleGrid, mix: &GridMix, tick: u64) {
    let rotor = Rotor::new(g.width() as f32, g.height() as f32);
    let pt = |(x, y): Point| (f64::from(x), f64::from(y));
    let angle = stage::anim_phase(tick, TURN) * TAU;
    g.ring(pt(rotor.center), f64::from(rotor.radius * 0.73), GRID, 1);
    for (a, b, ink) in arcs(mix) {
        let steps = ((b - a) * rotor.radius).ceil().max(1.0) as usize;
        for k in 0..steps {
            let t = a + (b - a) * k as f32 / steps as f32;
            g.line(pt(rotor.polar(0.84, t)), pt(rotor.polar(0.97, t)), ink, 4);
        }
    }
    for i in 0..12 {
        let a = angle + TAU * i as f32 / 12.0;
        g.line(
            pt(rotor.polar(0.45, a)),
            pt(rotor.polar(0.68, a + 0.23)),
            TEAL,
            3,
        );
    }
    for (i, v) in shares(mix).into_iter().enumerate() {
        let (hub, socket, size) = rotor.bus(i);
        let ink = if v > 0.0 { bus_ink(i) } else { GRID };
        let (path, n) = bus_path(hub, socket, size);
        for pair in path[..n].windows(2) {
            g.line(pt(pair[0]), pt(pair[1]), ink, 2);
        }
        let hex = stage::hex_vertices(hub, size, 0.0);
        for j in 0..6 {
            g.line(pt(hex[j]), pt(hex[(j + 1) % 6]), ink, 3);
        }
    }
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

    fn points(&self, actual: bool) -> impl Iterator<Item = (u64, u16)> {
        let from = if actual {
            self.start.saturating_sub(GRID_PERIOD)
        } else {
            self.start
        };
        let range = from..self.start.saturating_add(HORIZON);
        self.rows
            .iter()
            .filter(move |p| range.contains(&p.start))
            .filter_map(move |p| {
                let v = if actual { p.actual } else { p.forecast };
                Some((p.start, v?))
            })
    }

    fn x(&self, t: u64) -> f32 {
        (1.0 + (t as i128 - self.start as i128) as f32 / GRID_PERIOD as f32)
            / (1.0 + HORIZON as f32 / GRID_PERIOD as f32)
    }

    fn draw(&self, pix: &mut PixelFb) {
        fb::draw_cockpit_backdrop(pix);
        let p = theme::pal();
        let edge = color_rgb(p.edge);
        let w = pix.w.saturating_sub(9) as f32;
        let h = pix.h.saturating_sub(9) as f32;
        let x = |t| 4.0 + w * self.x(t);
        let y = |v: u16| 4.0 + h * (1.0 - f32::from(v) / self.units as f32);
        let mut bottom = pix.h;
        for (top, ink) in [(y(100), p.primary), (y(200), p.warn), (0.0, p.alert)] {
            stage::fill_bayer_band(pix, top as usize, bottom, color_rgb(ink), 0.32, 26);
            bottom = top as usize;
        }
        for v in [100, 200] {
            pix.hline_1px(y(v).round() as usize, color_rgb(carbon_ink(v)), 0.68, 3);
        }
        for k in 1..4 {
            pix.vline_1px(
                x(self.start + k * HORIZON / 4).round() as usize,
                edge,
                0.75,
                3,
            );
        }
        if let Some(t) = self.low {
            clean_band(pix, x(t), x(t + 4 * GRID_PERIOD));
        }
        pix.line_aa(
            (x(self.start), 3.0),
            (x(self.start), h + 4.0),
            color_rgb(p.text),
            0.75,
            2.4,
            0.78,
            true,
        );
        for actual in [false, true] {
            let mut prev = None;
            for (t, v) in self.points(actual) {
                let b = (x(t), y(v));
                if let Some((time, a)) = prev
                    && t.saturating_sub(time) == GRID_PERIOD
                {
                    trace_segment(pix, a, b, h + 4.0, v, actual);
                } else {
                    pix.dot_glow(b.0, b.1, color_rgb(carbon_ink(v)), 1.6, 3.0, 0.95, true);
                }
                if actual {
                    let rgb = color_rgb(p.secondary);
                    pix.dot_glow(b.0, b.1, rgb, 2.4, 7.0, 0.92, true);
                    pix.pixel_blip(b.0, b.1, rgb, color_rgb(p.text), 3);
                }
                prev = Some((t, b));
            }
        }
        stage::draw_chamber_frame(pix, edge, color_rgb(p.secondary));
    }
}

fn trace_segment(pix: &mut PixelFb, a: Point, b: Point, bottom: f32, v: u16, actual: bool) {
    if actual {
        pix.line_aa(
            a,
            b,
            color_rgb(theme::pal().secondary),
            1.5,
            5.0,
            0.98,
            true,
        );
        return;
    }
    let rgb = color_rgb(carbon_ink(v));
    pix.area_fill_grad(a, b, bottom, rgb, 0.27);
    let dx = (b.0 - a.0).max(0.01);
    let even = |v: usize| v + (v & 1);
    for x in (even(a.0.ceil() as usize)..b.0.ceil() as usize).step_by(2) {
        let top = a.1 + (b.1 - a.1) * (x as f32 - a.0) / dx;
        for y in (even(top as usize)..bottom as usize).step_by(2) {
            if fb::bayer4(x / 2, y / 2) < 0.45 {
                pix.blend_block_u8(x, y, 2, rgb, 40);
            }
        }
    }
    // Preserve visible dash gaps even when a half-hour spans only a few pixels.
    let along = |x: f32| (x, a.1 + (b.1 - a.1) * (x - a.0) / dx);
    let mut start = (a.0 / 11.0).floor() * 11.0;
    while start < b.0 {
        let end = (start + 6.5).min(b.0);
        if end > a.0 {
            pix.line_aa(
                along(start.max(a.0)),
                along(end),
                rgb,
                0.95,
                3.0,
                0.92,
                true,
            );
        }
        start += 11.0;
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

impl Grid<'_> {
    fn chart(&self, buf: &mut Buffer, r: Rect, state: &SceneState) {
        bar(
            buf,
            row(r, 0),
            "CARBON FORECAST / 48h",
            "100 / 200 gCO2/kWh",
        );
        let start = self.start();
        let mut f = Forecast {
            rows: &self.report.periods,
            start,
            units: 250,
            low: recommended(&self.report.periods, self.clock, self.stale).map(|p| p.0),
        };
        let Some(peak) = f.points(false).map(|p| p.1).max() else {
            write(buf, row(r, 1), "No forecast", fg(MUTED));
            return;
        };
        if r.height < 5 {
            return;
        }
        let peak = f.points(true).map(|p| p.1).max().unwrap_or(0).max(peak);
        f.units = (u32::from(peak).div_ceil(50) * 50).max(250);
        let inset = if f.units >= 1000 { 6 } else { 4 };
        let body = Rect::new(r.x + inset, r.y + 1, r.width - inset, r.height - 2);
        write(buf, row(r, 1), &f.units.to_string(), fg(MUTED));
        write(buf, row(r, r.height - 2), "0", fg(MUTED));
        if body.height >= 7 {
            for v in [100, 200] {
                let y = 1
                    + ((body.height - 1) as f32 * (1.0 - v as f32 / f.units as f32)).round() as u16;
                if y > 1 && y < body.height {
                    write(buf, row(r, y), &v.to_string(), fg(carbon_ink(v)));
                }
            }
        }
        let axis = row(r, r.height - 1);
        write(buf, axis, "NOW", fg(TEXT));
        right(buf, axis, "+48h", fg(MUTED));
        for k in 1..4 {
            let offset = (f.x(start + k * HORIZON / 4) * f32::from(body.width)).round() as u16;
            write(
                buf,
                Rect::new(body.x + offset - 2, axis.y, 4, 1),
                &format!("+{}h", k * 12),
                fg(MUTED),
            );
        }
        plot_forecast(buf, body, state, &f);
    }
}

fn plot_forecast(buf: &mut Buffer, r: Rect, state: &SceneState, f: &Forecast) {
    if gpu_enabled(state) && kitty::render_panel_raw(r, f.signature(), |pix| f.draw(pix)) {
        holo::register_rect(r);
        return;
    }
    with_braille(r, buf, state.ascii, state.reduced_color, |g| {
        braille_forecast(g, f);
    });
}

fn braille_forecast(g: &mut BrailleGrid, f: &Forecast) {
    let w = g.width() - 1.0;
    let h = g.height() - 1.0;
    let x = |t| f64::from(f.x(t)) * w;
    let y = |v| h * (1.0 - f64::from(v) / f64::from(f.units));
    for v in [100, 200] {
        g.grid_hline(y(v), GRID, 4);
    }
    g.grid_vline(x(f.start), TEXT, 3);
    if let Some(t) = f.low {
        for edge in [t, t + 4 * GRID_PERIOD] {
            g.grid_vline(x(edge), theme::pal().primary, 2);
        }
    }
    for actual in [false, true] {
        braille_trace(g, f, actual);
    }
}

fn braille_trace(g: &mut BrailleGrid, f: &Forecast, actual: bool) {
    let w = g.width() - 1.0;
    let h = g.height() - 1.0;
    let mut prev = None;
    for (t, v) in f.points(actual) {
        let point = (
            f64::from(f.x(t)) * w,
            h * (1.0 - f64::from(v) / f64::from(f.units)),
        );
        let ink = if actual { TEAL } else { carbon_ink(v) };
        if let Some((time, a)) = prev
            && t.saturating_sub(time) == GRID_PERIOD
            && (actual || !(t / GRID_PERIOD).is_multiple_of(3))
        {
            g.line(a, point, ink, 4);
        }
        g.dot(point.0, point.1, ink, 4);
        prev = Some((t, point));
    }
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

    pub(crate) fn test_state(snapshots: &dyn crate::model::SnapshotLookup) -> SceneState<'_> {
        SceneState {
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
            accent: theme::MINT,
            ascii: true,
            reduced_color: false,
            reactive: false,
            snapshots,
        }
    }

    pub(crate) fn ascii_text(
        key: &str,
        snap: &Snapshot,
        draw: fn(&mut Buffer, Rect, &SceneState),
        w: u16,
        h: u16,
        demo: bool,
    ) -> String {
        let snapshots = std::collections::BTreeMap::from([(key.to_owned(), snap.clone())]);
        let mut state = test_state(&snapshots);
        state.demo = demo;
        let area = Rect::new(2, 3, w, h);
        let mut buf = Buffer::empty(area);
        draw(&mut buf, area, &state);
        buf.content.iter().map(|c| c.symbol()).collect()
    }

    // Shared view fixture exercises the actual Kitty dispatch and clipped cell paths.
    pub(crate) fn check_modes(
        key: &str,
        snap: Snapshot,
        draw: fn(&mut Buffer, Rect, &SceneState),
        panels: usize,
    ) -> String {
        let snapshots = std::collections::BTreeMap::from([(key.to_owned(), snap)]);
        let mut state = test_state(&snapshots);
        let caps = kitty::GpuCaps {
            mode: kitty::GpuMode::KittyDirect,
            ..Default::default()
        };
        let mut text = String::new();
        for (w, h) in [
            (0, 0),
            (1, 1),
            (55, 2),
            (39, 11),
            (40, 12),
            (52, 21),
            (96, 24),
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
        if matches!(key, "grid" | "treasury") {
            for (w, h, count) in [(39, 11, 0), (52, 21, panels), (96, 24, 2), (160, 50, 2)] {
                holo::begin_frame(caps, false, false, false);
                let area = Rect::new(2, 3, w, h);
                draw(&mut Buffer::empty(area), area, &state);
                holo::skip_rects(|rects| assert_eq!(rects.len(), count));
            }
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
    fn fuel_sweeps_and_standby_follow_source_shares() {
        let fuels = [
            "wind", "solar", "hydro", "nuclear", "gas", "coal", "imports", "biomass", "other",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, name)| GridFuel {
            name: name.into(),
            percent: if i == 0 { 20.0 } else { 10.0 },
        })
        .collect();
        let mut mix = GridMix { start: 0, fuels };
        assert_eq!(shares(&mix), [40.0, 10.0, 20.0, 30.0]);
        for ((a, b, _), fuel) in arcs(&mix).zip(&mix.fuels) {
            assert!((b - a - TAU * fuel.percent as f32 / 100.0).abs() < 1e-6);
        }
        mix.fuels[0].percent = -20.0;
        assert_eq!(shares(&mix), [20.0, 10.0, 20.0, 30.0]);
        let render = |pct, phase| {
            let mut pix = PixelFb::default();
            pix.resize_clear(360, 220);
            fb::draw_cockpit_backdrop(&mut pix);
            conduit(&mut pix, Rotor::new(360.0, 220.0), 0, pct, phase);
            pix.rgba
        };
        assert_eq!(render(0.0, 0.0), render(0.0, 0.43));
        assert_eq!(render(100.0, 0.0), render(120.0, 0.0));
    }

    #[test]
    fn grid_ascii_tiny_and_kitty_panels() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let text = check_modes("grid", snap, render, 2);
        assert!(text.contains("ZERO 67%"));
        assert!(text.contains("LOW 2h"));
        assert!(text.ends_with("ACTUAL  /  DASHED FORECAST"));
        assert!(text.contains("DEMO / GREAT BRITAIN"));
    }

    #[test]
    fn stale_fullscreen_keeps_chart_but_hides_low_window() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        Arc::make_mut(snap.grid.as_mut().unwrap()).intensity_cached = true;
        let text = ascii_text("grid", &snap, render, 160, 50, true);
        assert!(text.contains("Forecast stale"));
        assert!(!text.contains("LOW 2h"));
        assert!(text.contains("CARBON FORECAST"));
        assert!(text.contains("DEMO / GREAT BRITAIN"));
    }

    #[test]
    fn missing_mix_preserves_live_forecast() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = Arc::make_mut(snap.grid.as_mut().unwrap());
        report.mix = None;
        snap.fetched = report.periods[0].start;
        for (w, h) in [(80, 24), (160, 50)] {
            let text = ascii_text("grid", &snap, render, w, h, false);
            for label in [
                "GENERATION MIX",
                "Unavailable",
                "LOW 2h",
                "CARBON FORECAST",
                "NESO / GREAT BRITAIN",
            ] {
                assert!(text.contains(label), "{label} at {w}x{h}");
            }
            assert!(!text.contains("ZERO"));
        }
    }

    #[test]
    fn cache_notes_appear_once_across_header_boundary() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        Arc::make_mut(snap.grid.as_mut().unwrap()).mix_cached = true;
        for (width, note, error) in [
            (42, "Cached generation mix", None),
            (49, "Cached data / refresh failed", Some("offline".into())),
        ] {
            snap.error = error;
            for w in [width - 1, width] {
                let text = ascii_text("grid", &snap, render, w, 18, false);
                assert_eq!(text.matches(note).count(), 1, "width {w}");
            }
        }
    }

    #[test]
    fn ribbon_leaves_a_gutter_after_each_value() {
        let area = Rect::new(0, 0, 7, 3);
        let mut buf = Buffer::empty(area);
        strip_bar(&mut buf, Rect::new(0, 0, 3, 3), Some(143), 143, true);
        strip_bar(&mut buf, Rect::new(3, 0, 4, 3), Some(139), 143, true);
        let text: String = buf.content.iter().map(|c| c.symbol()).collect();
        assert!(text.ends_with("#  139 "));
    }

    #[test]
    fn gpu_core_and_forecast_render_in_every_theme() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = snap.grid.unwrap();
        let mix = report.mix.as_ref().unwrap();
        let forecast = Forecast {
            rows: &report.periods,
            start: mix.start,
            units: 250,
            low: Some(mix.start),
        };
        for id in crate::palette::ThemeId::ALL {
            theme::with_palette(id.palette(), || {
                pixels(180, 152, |pix| draw_core(pix, mix, 0));
                pixels(401, 120, |pix| forecast.draw(pix));
            });
        }
    }

    #[test]
    fn gpu_mix_and_forecast_remove_the_clean_band_when_stale() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = snap.grid.unwrap();
        let mix = report.mix.as_ref().unwrap();
        let still = pixels(180, 152, |pix| draw_core(pix, mix, 0));
        assert_ne!(still, pixels(180, 152, |pix| draw_core(pix, mix, 33)));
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
