//! Grid Pulse: half-hour national intensity and generation mix from NESO.
use crate::{
    holo::{
        self,
        braille::{BrailleGrid, with_braille},
        cache, color_rgb,
        fb::{self, PixelFb},
        kitty, pip,
        stage25d::{self as stage, Box3D, StageBox25},
    },
    model::{GridFuel, GridMix, GridPeriod, GridReport, Snapshot},
    providers::GRID_PERIOD,
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::sync::Arc;

const HORIZON: u64 = 48 * 3600;
const TURN: u64 = 240;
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
    let mix_stale = mix_is_stale(snap, report, state);
    let grid = Grid {
        mix_stale,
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
    mix_stale: bool,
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

fn mix_is_stale(snap: &Snapshot, report: &GridReport, state: &SceneState) -> bool {
    report.mix_cached
        || (!state.demo
            && (snap.error.is_some()
                || report
                    .mix
                    .as_ref()
                    .is_some_and(|m| state.clock.saturating_sub(m.start) > 3600)))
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
    let shown = bar(buf, row(r, 0), "GENERATION MIX", &clean);
    let stamp = if state.clock.saturating_sub(mix.start) > 3600 {
        "stale"
    } else {
        "UTC"
    };
    let info = format!("{}Z / {stamp}", utc(mix.start));
    if !shown {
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

fn gpu_enabled(state: &SceneState) -> bool {
    !state.ascii && !state.reduced_color && kitty::is_active()
}

const BUS_X: [f32; 4] = [-1.10, -0.37, 0.37, 1.10];
const BUSHING_X: [f32; 4] = [-0.39, -0.13, 0.13, 0.39];
const REAR: f32 = -0.56;
const FRONT: f32 = 0.58;
const BASE: f32 = -0.65;
const TITLE: &str = "HV SUBSTATION // BUS MANIFOLD";
type World = (f32, f32, f32);
type Rgb = [u8; 3];

fn crown(i: usize) -> World {
    (BUS_X[i], 0.72, REAR)
}

fn bushing(i: usize) -> World {
    (BUSHING_X[i], 0.28, FRONT)
}

fn cage(i: usize) -> Box3D {
    let x = BUS_X[i];
    Box3D::new(x - 0.26, x + 0.26, BASE, 0.72, REAR - 0.20, REAR + 0.20)
}

fn catenary(stage: &StageBox25, i: usize) -> [Point; 9] {
    let a = crown(i);
    let b = bushing(i);
    std::array::from_fn(|j| {
        let t = j as f32 / 8.0;
        let lerp = |u, v| u + (v - u) * t;
        stage
            .pt((
                lerp(a.0, b.0),
                lerp(a.1, b.1) - 0.18 * 4.0 * t * (1.0 - t),
                lerp(a.2, b.2),
            ))
            .0
    })
}

fn strata(mix: &GridMix, i: usize) -> impl Iterator<Item = (Box3D, Color)> + '_ {
    let mut y = BASE;
    let x = BUS_X[i];
    mix.fuels
        .iter()
        .filter(move |f| f.percent > 0.0 && bus_index(&f.name) == i)
        .map(move |f| {
            let bottom = y;
            let delta = 1.32 * (f.percent.clamp(0.0, 100.0) / 100.0) as f32;
            y = (y + delta).min(BASE + 1.32);
            (
                Box3D::new(x - 0.22, x + 0.22, bottom, y, REAR - 0.16, REAR + 0.16),
                fuel_ink(&f.name),
            )
        })
}

struct Station<'a> {
    mix: &'a GridMix,
    groups: [f64; 4],
    current: Option<u16>,
    stale: bool,
    energized: bool,
    header: u16,
    rows: u16,
}

impl Grid<'_> {
    fn core(&self, buf: &mut Buffer, r: Rect, state: &SceneState, mix: &GridMix) {
        let station = self.station(r, mix);
        let caps = kitty::runtime_caps();
        let (w, h) = fb::fit_fb_size(r.width, r.height, caps.cell_w, caps.cell_h);
        let mut view = station.view(w as f32, h as f32);
        if r.height >= 3
            && gpu_enabled(state)
            && kitty::render_panel_raw(r, station.signature(state.tick), |pix| {
                station.draw(pix, state.tick)
            })
        {
            holo::register_rect(r);
        } else {
            view = with_braille(r, buf, state.ascii, state.reduced_color, |g| {
                station.wireframe(g)
            });
        }
        station.labels(buf, r, view, state.ascii);
    }

    fn station<'a>(&self, r: Rect, mix: &'a GridMix) -> Station<'a> {
        let groups = shares(mix);
        let current = self
            .report
            .periods
            .iter()
            .rev()
            .find(|p| p.start <= self.clock && self.clock - p.start < GRID_PERIOD)
            .and_then(|p| p.actual.or(p.forecast));
        let header = match r.width {
            0..36 => 0,
            36..=38 => 2,
            _ => 1,
        };
        Station {
            mix,
            groups,
            current,
            stale: self.stale,
            energized: !self.mix_stale && groups.iter().any(|&v| v > 0.0),
            header: if r.height >= header + 3 { header } else { 0 },
            rows: r.height,
        }
    }
}

// Map the same projected points to terminal cells even when Kitty reuses a frame.
struct View {
    stage: StageBox25,
    width: f32,
    height: f32,
}

impl View {
    fn cell(&self, r: Rect, point: World) -> (u16, u16) {
        let ((x, y), _) = self.stage.pt(point);
        (
            (x / self.width * f32::from(r.width)) as u16,
            (y / self.height * f32::from(r.height)) as u16,
        )
    }
}

impl Station<'_> {
    fn view(&self, width: f32, height: f32) -> View {
        let top = height * f32::from(self.header + 1) / f32::from(self.rows.max(1));
        let margin = width.min(height) * 0.022;
        let stage = StageBox25::fit(
            -0.44,
            0.36,
            9.2,
            Box3D::new(-1.46, 1.46, -0.70, 0.94, -0.96, 0.96),
            [margin, top, margin, margin],
            width,
            height,
        );
        View {
            stage,
            width,
            height,
        }
    }

    fn ink(&self) -> Color {
        if self.stale {
            theme::pal().warn
        } else {
            self.current.map_or(theme::pal().muted, carbon_ink)
        }
    }

    fn params(&self) -> u64 {
        let band = self
            .current
            .map_or(0, |v| 1 + u64::from(v >= 100) + u64::from(v >= 200));
        holo::sig_hash(&[
            mix_signature(self.mix),
            band,
            u64::from(self.stale),
            u64::from(self.header),
            u64::from(self.rows),
        ])
    }

    fn signature(&self, tick: u64) -> u64 {
        let step = if self.energized {
            stage::anim_step(tick, TURN) + 1
        } else {
            0
        };
        holo::sig_hash(&[821, self.params(), step])
    }

    fn labels(&self, buf: &mut Buffer, r: Rect, view: View, ascii: bool) {
        let pal = theme::pal();
        let clean = format!("{:.0}%", self.groups[0] + self.groups[1]);
        let (x, y) = view.cell(r, (0.0, -0.29, 0.89));
        let y = y.clamp(self.header + 2, r.height - 1);
        if self.header > 0 {
            pip::put_pal_text(buf, row(r, 0), TITLE, pal.secondary, true, ascii);
            let zero = format!("ZERO {clean}");
            center_text(
                buf,
                row(r, self.header - 1),
                r.width,
                &zero,
                pal.primary,
                ascii,
            );
        } else {
            center_text(buf, row(r, y - 1), x, &clean, pal.primary, ascii);
        }
        let mut value = self.current.map_or_else(|| "--".into(), |v| v.to_string());
        if self.header > 0 {
            value.push_str(" gCO2");
        }
        center_text(buf, row(r, y), x, &value, pal.text, ascii);
        self.crown_labels(buf, r, &view, y - 2, ascii);
    }

    fn crown_labels(&self, buf: &mut Buffer, r: Rect, view: &View, last: u16, ascii: bool) {
        // Stagger long tags above closely projected crowns in shallow panels.
        let (x3, y3) = view.cell(r, crown(3));
        let lanes = if self.header > 0 && x3 - view.cell(r, crown(2)).0 < 9 && y3 > self.header + 1
        {
            2
        } else {
            1
        };
        let mut left = [0; 2];
        for (i, tag) in SHORT.iter().enumerate() {
            let label = if self.header > 0 {
                format!("{tag} {:.0}%", self.groups[i])
            } else {
                tag.to_string()
            };
            let lane = i % lanes;
            let reserve = ((3 - i) / lanes) as u16 * if self.header > 0 { 9 } else { 4 };
            let (x, y) = view.cell(r, crown(i));
            let y = if lanes == 2 { y3 - lane as u16 } else { y };
            let y = y.saturating_sub(1).clamp(self.header, last);
            let len = label.len() as u16;
            let start = x
                .saturating_sub(len / 2)
                .max(left[lane])
                .min(r.width.saturating_sub(reserve + len));
            let ink = if self.groups[i] > 0.0 {
                bus_ink(i)
            } else {
                theme::pal().muted
            };
            center_text(buf, row(r, y), start + len / 2, &label, ink, ascii);
            left[lane] = start + len + 1;
        }
    }

    fn draw(&self, pix: &mut PixelFb, tick: u64) {
        let stage = self.view(pix.w as f32, pix.h as f32).stage;
        let key = cache::BackdropKey {
            tag: 847,
            w: pix.w as u16,
            h: pix.h as u16,
            pal_hash: holo::palette_hash(theme::pal()),
            params: self.params(),
        };
        cache::get_or_render(pix, key, false, |pix| self.backdrop(pix, &stage));
        if !self.energized {
            return;
        }
        let phase = stage::anim_phase(tick, TURN);
        for (i, pct) in self.groups.into_iter().enumerate() {
            conduit(pix, &stage, i, pct as f32, phase);
        }
        for k in 0..3 {
            let t = (phase + k as f32 / 3.0).fract();
            // Every other edge of the stage's 32-edge ellipse gives 16 flux segments.
            stage::draw_plane_ring(
                pix,
                &stage,
                (0.0, BASE + 0.74 * t, FRONT),
                0.43,
                0.24,
                color_rgb(self.ink()),
                0.55,
                0.62 * (std::f32::consts::PI * t).sin(),
                2,
            );
        }
    }

    fn backdrop(&self, pix: &mut PixelFb, stage: &StageBox25) {
        let pal = theme::pal();
        fb::draw_cockpit_backdrop(pix);
        stage::draw_chamber_frame(pix, color_rgb(pal.edge), color_rgb(pal.secondary));
        stage::draw_floor_grid(
            pix,
            stage,
            (-1.46, 1.46),
            (-0.96, 0.96),
            -0.70,
            12,
            8,
            color_rgb(pal.muted),
            0.48,
        );
        for i in (0..4).rev() {
            self.tower(pix, stage, i);
        }
        if self.groups[0] + self.groups[1] > 0.0 {
            datum(pix, stage);
        }
        transformer(pix, stage, color_rgb(self.ink()), self.stale);
        for (i, pct) in self.groups.into_iter().enumerate() {
            let ink = if pct > 0.0 { bus_ink(i) } else { pal.muted };
            for &[a, b] in catenary(stage, i).array_windows() {
                pix.line_aa(
                    a,
                    b,
                    color_rgb(ink),
                    0.55,
                    0.0,
                    if pct > 0.0 { 0.54 } else { 0.21 },
                    false,
                );
            }
        }
    }

    fn tower(&self, pix: &mut PixelFb, stage: &StageBox25, i: usize) {
        let pal = theme::pal();
        let frame = cage(i);
        let rim = color_rgb(pal.text);
        if self.groups[i] <= 0.0 {
            stage::draw_glass_prism(pix, stage, frame, color_rgb(pal.muted), rim, 0, true);
            return;
        }
        let ink = color_rgb(bus_ink(i));
        let foot = Box3D::new(
            frame.x0 - 0.04,
            frame.x1 + 0.04,
            -0.70,
            BASE,
            frame.z0 - 0.04,
            frame.z1 + 0.04,
        );
        stage::draw_glass_prism(pix, stage, foot, ink, rim, 116, false);
        stage::draw_glass_prism(
            pix,
            stage,
            frame,
            stage::scale_rgb(ink, 0.75),
            ink,
            0,
            false,
        );
        let mut top = BASE;
        for (slab, color) in strata(self.mix, i) {
            stage::draw_glass_prism(pix, stage, slab, color_rgb(color), rim, 180, false);
            top = slab.y1;
        }
        tower_detail(pix, stage, i, top, ink);
        let tip = stage.pt(crown(i)).0;
        for x in [frame.x0, frame.x1] {
            pix.line_aa(
                stage.pt((x, frame.y1, REAR)).0,
                tip,
                ink,
                0.55,
                0.0,
                0.9,
                false,
            );
        }
        pix.pixel_blip(tip.0, tip.1, ink, rim, 1);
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

fn tower_detail(pix: &mut PixelFb, stage: &StageBox25, i: usize, top: f32, ink: Rgb) {
    let x = BUS_X[i];
    let pt = |dx, y| stage.pt((x + dx, y, REAR + 0.17)).0;
    let mut rail = |a, b| pix.line_aa(a, b, ink, 0.55, 0.0, 0.78, true);
    match i {
        0 => {
            let mut y = BASE + 0.045;
            while y < top {
                rail(pt(-0.25, y), pt(0.25, y));
                y += 0.065;
            }
        }
        1 => {
            let cap = Box3D::new(
                x - 0.25,
                x + 0.25,
                (top - 0.05).max(BASE),
                top,
                REAR - 0.19,
                REAR + 0.19,
            );
            stage::draw_glass_prism(
                pix,
                stage,
                cap,
                ink,
                color_rgb(theme::pal().text),
                255,
                false,
            );
        }
        2 => {
            let mut y = BASE;
            while y < top {
                let end = (y + 0.13).min(top);
                for dx in [-0.21, 0.21] {
                    rail(pt(dx, y), pt(-dx, end));
                }
                y = end;
            }
        }
        _ => {
            for d in [0.0f32, 0.035] {
                let dx = 0.20 - d;
                let dy = d.min((top - BASE) * 0.28);
                let a = pt(-dx, BASE + dy);
                let b = pt(dx, BASE + dy);
                let c = pt(dx, top - dy);
                let e = pt(-dx, top - dy);
                for &[p, q] in [a, b, c, e, a].array_windows() {
                    rail(p, q);
                }
            }
        }
    }
}

fn datum(pix: &mut PixelFb, stage: &StageBox25) {
    let ink = color_rgb(theme::pal().primary);
    let pt = |x, y| stage.pt((x, y, REAR)).0;
    let arch = [
        pt(BUS_X[0], 0.72),
        pt(BUS_X[0], 0.81),
        pt(BUS_X[1], 0.81),
        pt(BUS_X[1], 0.72),
    ];
    for &[a, b] in arch.array_windows() {
        pix.line_aa(a, b, ink, 0.85, 2.8, 0.85, true);
    }
    pix.line_aa(
        pt(BUS_X[0], 0.775),
        pt(BUS_X[1], 0.775),
        ink,
        0.55,
        0.0,
        0.76,
        false,
    );
}

fn housing(stage: &StageBox25, y: f32) -> [Point; 8] {
    [
        (-0.46, -0.31),
        (0.46, -0.31),
        (0.55, -0.22),
        (0.55, 0.22),
        (0.46, 0.31),
        (-0.46, 0.31),
        (-0.55, 0.22),
        (-0.55, -0.22),
    ]
    .map(|(x, z)| stage.pt((x, y, FRONT + z)).0)
}

fn seam(pix: &mut PixelFb, a: Point, b: Point, ink: Rgb, dashed: bool) {
    let steps = if dashed {
        ((a.0 - b.0).hypot(a.1 - b.1) / 4.0).ceil() as usize | 1
    } else {
        1
    };
    let at = |i: usize| {
        let t = i as f32 / steps as f32;
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    };
    for i in (0..steps).step_by(2) {
        pix.line_aa(at(i), at(i + 1), ink, 0.55, 0.0, 0.86, false);
    }
}

fn transformer(pix: &mut PixelFb, stage: &StageBox25, ink: Rgb, stale: bool) {
    let lower = housing(stage, BASE);
    let upper = housing(stage, 0.10);
    let lid = stage.pt((0.0, 0.10, FRONT)).0;
    for i in 0..8 {
        let j = (i + 1) % 8;
        stage::fill_scan_tri(pix, lid, upper[i], upper[j], ink, 92);
    }
    for i in [6, 5, 4, 3] {
        let j = i + 1;
        let face = [lower[i], lower[j], upper[j], upper[i]];
        stage::fill_scan_quad(pix, face, ink, if i == 4 { 64 } else { 106 });
    }
    for i in 0..8 {
        let j = (i + 1) % 8;
        seam(pix, upper[i], upper[j], ink, stale);
        seam(pix, lower[i], lower[j], ink, stale);
        if i >= 3 {
            seam(pix, lower[i], upper[i], ink, stale);
        }
    }
    for y in [BASE + 0.055, 0.045] {
        let band = housing(stage, y);
        for &[a, b] in band[3..].array_windows() {
            seam(pix, a, b, ink, stale);
        }
    }
    for (i, x) in BUSHING_X.into_iter().enumerate() {
        let foot = stage.pt((x, 0.10, FRONT)).0;
        let tip = stage.pt(bushing(i)).0;
        pix.line_aa(foot, tip, ink, 1.15, 0.0, 0.96, false);
        for y in [0.14, 0.18, 0.22, 0.26] {
            stage::draw_plane_ring(pix, stage, (x, y, FRONT), 0.048, 0.048, ink, 0.52, 0.88, 0);
        }
    }
}

fn conduit(pix: &mut PixelFb, stage: &StageBox25, i: usize, pct: f32, phase: f32) {
    let pct = pct.clamp(0.0, 100.0);
    if pct <= 0.0 {
        return;
    }
    let path = catenary(stage, i);
    let count = (pct / 10.0).ceil() as usize;
    let ink = stage::scale_rgb(color_rgb(bus_ink(i)), 0.25 + 0.75 * (pct / 100.0).sqrt());
    let core = color_rgb(theme::pal().text);
    stage::draw_conduit_pulse(pix, &path, ink, core, phase, count, 0.8);
    let (x, y) = path[8];
    pix.dot_glow(x, y, ink, 1.55, 3.5, 0.85, true);
    pix.pixel_blip(x, y, ink, core, 1);
}

fn dot_point((x, y): Point) -> (f64, f64) {
    (f64::from(x), f64::from(y))
}

fn wire_box(
    g: &mut BrailleGrid,
    stage: &StageBox25,
    bounds: Box3D,
    ink: Color,
    priority: u8,
    hollow: bool,
) {
    let pts = bounds.corners().map(|v| dot_point(stage.pt(v).0));
    for i in 0..4 {
        let j = (i + 1) % 4;
        for (a, b) in [
            (pts[i], pts[j]),
            (pts[i + 4], pts[j + 4]),
            (pts[i], pts[i + 4]),
        ] {
            if hollow {
                let at = |t| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                for k in [0.0, 0.4, 0.8] {
                    g.line(at(k), at(k + 0.2), ink, priority);
                }
            } else {
                g.line(a, b, ink, priority);
            }
        }
    }
}

impl Station<'_> {
    fn wireframe(&self, g: &mut BrailleGrid) -> View {
        let view = self.view(g.width() as f32, g.height() as f32);
        let stage = &view.stage;
        for (i, pct) in self.groups.into_iter().enumerate() {
            let ink = if pct > 0.0 {
                bus_ink(i)
            } else {
                theme::pal().muted
            };
            wire_box(g, stage, cage(i), ink, 1, pct <= 0.0);
            for (slab, color) in strata(self.mix, i) {
                wire_box(g, stage, slab, color, 2, false);
            }
            for &[a, b] in catenary(stage, i).array_windows() {
                g.line(dot_point(a), dot_point(b), ink, 3);
            }
            let foot = stage.pt((BUSHING_X[i], 0.10, FRONT)).0;
            g.line(
                dot_point(foot),
                dot_point(stage.pt(bushing(i)).0),
                self.ink(),
                4,
            );
        }
        let bounds = Box3D::new(-0.55, 0.55, BASE, 0.10, FRONT - 0.31, FRONT + 0.31);
        wire_box(g, stage, bounds, self.ink(), 4, self.stale);
        view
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
    depth: bool,
}

enum Trace {
    Depth,
    Forecast,
    Actual,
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
            u64::from(self.depth),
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
        let w = pix.w.saturating_sub(9 + 5 * usize::from(self.depth)) as f32;
        let h = pix.h.saturating_sub(9) as f32;
        let x = |t| 4.0 + w * self.x(t);
        let y = |v: u16| 4.0 + h * (1.0 - f32::from(v) / self.units as f32);
        let point = |t, v| (x(t), y(v));
        self.fill(pix, point, y(0));
        for k in 1..8 {
            pix.vline_1px(
                x(self.start + k * HORIZON / 8).round() as usize,
                edge,
                0.66,
                3,
            );
        }
        for v in [100, 200] {
            pix.hline_1px(y(v).round() as usize, color_rgb(carbon_ink(v)), 0.68, 3);
        }
        if let Some(t) = self.low {
            low_gate(pix, x(t), x(t + 4 * GRID_PERIOD));
        }
        pix.line_aa(
            (x(self.start), 3.0),
            point(self.start, 0),
            color_rgb(p.text),
            0.65,
            2.4,
            0.78,
            true,
        );
        if self.depth {
            self.trace(pix, point, Trace::Depth);
        }
        self.trace(pix, point, Trace::Forecast);
        self.trace(pix, point, Trace::Actual);
        stage::draw_chamber_frame(pix, edge, color_rgb(p.secondary));
    }

    // A missing half-hour ends the entire extrusion, including the gradient below it.
    fn fill(&self, pix: &mut PixelFb, point: impl Fn(u64, u16) -> Point, bottom: f32) {
        let mut run = [(0.0, 0.0); (HORIZON / GRID_PERIOD) as usize];
        let mut n = 0;
        let mut next = self.start;
        let ink = color_rgb(theme::pal().secondary);
        let mut fill_run = |run: &[Point]| {
            if run.len() >= 2 {
                pix.area_fill_polyline_grad(run, bottom, ink, 0.20);
            }
        };
        for (t, v) in self.points(false) {
            if t != next || n == run.len() {
                fill_run(&run[..n]);
                n = 0;
            }
            run[n] = point(t, v);
            n += 1;
            next = t.saturating_add(GRID_PERIOD);
        }
        fill_run(&run[..n]);
    }

    fn trace(&self, pix: &mut PixelFb, point: impl Fn(u64, u16) -> Point, trace: Trace) {
        let p = theme::pal();
        let actual = matches!(trace, Trace::Actual);
        let mut prev = None;
        for (t, v) in self.points(actual) {
            let b = point(t, v);
            let ink = color_rgb(if actual { p.secondary } else { carbon_ink(v) });
            if let Some((time, a)) = prev
                && t.saturating_sub(time) == GRID_PERIOD
            {
                match trace {
                    Trace::Depth => depth_span(
                        pix,
                        a,
                        b,
                        ink,
                        ((t - self.start) / GRID_PERIOD).is_multiple_of(4),
                    ),
                    Trace::Forecast => dashed_trace(pix, a, b, ink),
                    Trace::Actual => pix.line_aa(a, b, ink, 1.25, 3.6, 0.98, true),
                }
            } else if matches!(trace, Trace::Forecast) {
                pix.dot_glow(b.0, b.1, ink, 1.3, 2.8, 0.9, true);
            }
            if actual {
                pix.dot_glow(b.0, b.1, ink, 2.0, 5.0, 0.92, true);
                pix.pixel_blip(b.0, b.1, ink, color_rgb(p.text), 2);
            }
            prev = Some((t, b));
        }
    }
}

fn depth_span(pix: &mut PixelFb, a: Point, b: Point, ink: Rgb, rib: bool) {
    let rear = |(x, y): Point| (x + 5.0, y - 3.5);
    stage::fill_scan_quad(pix, [a, b, rear(b), rear(a)], ink, 72);
    pix.line_aa(rear(a), rear(b), ink, 0.55, 0.0, 0.52, false);
    if rib {
        pix.line_aa(
            b,
            rear(b),
            color_rgb(theme::pal().text),
            0.55,
            0.0,
            0.56,
            true,
        );
    }
}

fn dashed_trace(pix: &mut PixelFb, a: Point, b: Point, rgb: Rgb) {
    let dx = (b.0 - a.0).max(0.01);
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

fn low_gate(pix: &mut PixelFb, left: f32, right: f32) {
    let accent = color_rgb(theme::pal().primary);
    let bottom = pix.h.saturating_sub(3) as f32;
    let bevel = ((right - left) * 0.18).min(5.0);
    for y in (3..bottom as usize).step_by(2) {
        pix.blend_span_u8(y, left.ceil() as usize, right as usize, accent, 56);
    }
    for (x, dir) in [(left, 1.0), (right, -1.0)] {
        pix.line_aa(
            (x, 2.0 + bevel),
            (x, bottom - bevel),
            accent,
            0.66,
            2.4,
            0.74,
            true,
        );
        for (y, dy) in [(2.0, 1.0), (bottom, -1.0)] {
            let bracket = [
                (x, y + dy * bevel * 2.5),
                (x, y + dy * bevel),
                (x + dir * bevel, y),
                (x + dir * (right - left) * 0.40, y),
            ];
            for &[a, b] in bracket.array_windows() {
                pix.line_aa(a, b, accent, 0.95, 3.0, 0.88, true);
            }
        }
    }
}

impl Grid<'_> {
    fn forecast(&self, height: u16) -> Option<Forecast<'_>> {
        let mut f = Forecast {
            rows: &self.report.periods,
            start: self.start(),
            units: 250,
            low: recommended(&self.report.periods, self.clock, self.stale).map(|p| p.0),
            depth: height >= 7,
        };
        let peak = f.points(false).map(|p| p.1).max()?;
        let peak = f.points(true).map(|p| p.1).max().unwrap_or(0).max(peak);
        f.units = (u32::from(peak).div_ceil(50) * 50).max(250);
        Some(f)
    }

    fn chart(&self, buf: &mut Buffer, r: Rect, state: &SceneState) {
        bar(
            buf,
            row(r, 0),
            "CARBON FORECAST / 48h",
            "100 / 200 gCO2/kWh",
        );
        let Some(f) = self.forecast(r.height.saturating_sub(2)) else {
            write(buf, row(r, 1), "No forecast", fg(MUTED));
            return;
        };
        if r.height < 5 {
            return;
        }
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
            let offset = (f.x(f.start + k * HORIZON / 4) * f32::from(body.width)).round() as u16;
            write(
                buf,
                Rect::new(body.x + offset - 2, axis.y, 4, 1),
                &format!("+{}h", k * 12),
                fg(MUTED),
            );
        }
        plot_forecast(buf, body, state, &f);
        if f.depth
            && let Some(t) = f.low
        {
            let x = (f.x(t + 2 * GRID_PERIOD) * f32::from(body.width)) as u16;
            center_text(
                buf,
                row(body, 0),
                x,
                "LOW 2h",
                theme::pal().primary,
                state.ascii,
            );
        }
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
    for k in 1..8 {
        g.grid_vline(x(f.start + k * HORIZON / 8), GRID, 4);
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
            aurora_ctrl: Default::default(),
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
    fn strata_and_standby_follow_source_shares() {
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
        for (i, pct) in shares(&mix).into_iter().enumerate() {
            let height: f32 = strata(&mix, i).map(|(slab, _)| slab.y1 - slab.y0).sum();
            assert!((height - 1.32 * pct as f32 / 100.0).abs() < 1e-6);
        }
        mix.fuels[0].percent = 95.0;
        assert_eq!(strata(&mix, 0).last().unwrap().0.y1, BASE + 1.32);
        mix.fuels[0].percent = -20.0;
        assert_eq!(shares(&mix), [20.0, 10.0, 20.0, 30.0]);
        let report = GridReport::default();
        let grid = fixture(&report);
        let stage = grid
            .station(Rect::new(0, 0, 36, 11), &mix)
            .view(360.0, 220.0)
            .stage;
        let render = |pct, phase| {
            let mut pix = PixelFb::default();
            pix.resize_clear(360, 220);
            fb::draw_cockpit_backdrop(&mut pix);
            conduit(&mut pix, &stage, 0, pct, phase);
            pix.rgba
        };
        assert_eq!(render(0.0, 0.0), render(0.0, 0.43));
        assert_eq!(render(100.0, 0.0), render(120.0, 0.0));
        assert_ne!(render(10.0, 0.0), render(10.0, 0.43));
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

    fn fixture(report: &GridReport) -> Grid<'_> {
        Grid {
            report,
            clock: 1_791_072_000,
            stale: report.intensity_cached,
            mix_stale: report.mix_cached,
        }
    }

    #[test]
    fn stale_panels_keep_chart_but_hide_low_window() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = Arc::make_mut(snap.grid.as_mut().unwrap());
        report.intensity_cached = true;
        report.periods[0].actual = Some(110);
        for (w, h) in [(80, 24), (160, 50)] {
            let text = ascii_text("grid", &snap, render, w, h, true);
            assert!(text.contains("CACHED 110"));
            assert!(text.contains("Forecast stale"));
            assert!(!text.contains("LOW 2h"));
            assert!(text.contains("CARBON FORECAST"));
            assert!(text.contains("DEMO / GREAT BRITAIN"));
            let (labels, _) = kitty_frame(&snap, w, h, 0);
            assert!(!labels.contains("LOW 2h"));
            assert!(labels.contains("Forecast stale"));
        }
        holo::begin_frame(Default::default(), false, false, false);
    }

    fn kitty_frame(snap: &Snapshot, w: u16, h: u16, tick: u64) -> (String, String) {
        let snapshots = std::collections::BTreeMap::from([("grid".to_owned(), snap.clone())]);
        let mut state = test_state(&snapshots);
        state.ascii = false;
        state.tick = tick;
        let caps = kitty::GpuCaps {
            mode: kitty::GpuMode::KittyDirect,
            ..Default::default()
        };
        holo::begin_frame(caps, false, false, false);
        let area = Rect::new(2, 3, w, h);
        let mut buf = Buffer::empty(area);
        render(&mut buf, area, &state);
        let mut bytes = Vec::new();
        kitty::flush_pending(&mut bytes).unwrap();
        (
            buf.content.iter().map(|c| c.symbol()).collect(),
            String::from_utf8(bytes).unwrap(),
        )
    }

    #[test]
    fn kitty_labels_fit_and_only_the_substation_retransmits() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        for (w, h) in [(45, 20), (52, 21), (55, 18), (80, 24), (160, 50)] {
            let (text, first) = kitty_frame(&snap, w, h, 0);
            assert!(first.contains("i=4201,"));
            let tags = if w >= 80 {
                [
                    TITLE, "ZERO 67%", "REN 51%", "NUC 16%", "FOS 22%", "OTH 11%", "143 gCO2",
                ]
            } else {
                ["GENERATION MIX", "67%", "REN", "NUC", "FOS", "OTH", "143"]
            };
            for tag in tags {
                assert!(text.contains(tag), "{tag} at {w}x{h}");
            }
            let (_, next) = kitty_frame(&snap, w, h, 33);
            assert!(next.contains("i=4200,"));
            assert!(!next.contains("i=4201,"));
        }
        holo::begin_frame(Default::default(), false, false, false);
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
    fn cached_station_keeps_title_and_zero_share_separate() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        Arc::make_mut(snap.grid.as_mut().unwrap()).mix_cached = true;
        for h in [13, 14] {
            let text = ascii_text("grid", &snap, render, 80, h, false);
            // Only inspect the 36-column hero, since the matrix repeats ZERO.
            let hero_row = |i: usize| &text[i * 80..i * 80 + 36];
            if h == 13 {
                assert!(!hero_row(3).contains("HV SUBSTATION"));
                assert!(!hero_row(3).contains("ZERO"));
                assert!((4..7).any(|i| hero_row(i).contains("67%")));
            } else {
                assert!(hero_row(3).contains(TITLE));
                assert!(hero_row(4).contains("ZERO 67%"));
            }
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
        let grid = fixture(&report);
        let station = grid.station(Rect::new(0, 0, 23, 11), mix);
        let forecast = grid.forecast(8).unwrap();
        for id in crate::palette::ThemeId::ALL {
            theme::with_palette(id.palette(), || {
                pixels(180, 152, |pix| station.draw(pix, 0));
                pixels(401, 120, |pix| forecast.draw(pix));
            });
        }
    }

    #[test]
    fn substation_animates_only_live_nonzero_generation() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = Arc::make_mut(snap.grid.as_mut().unwrap());
        let render = |report: &GridReport, tick| {
            let grid = fixture(report);
            let station = grid.station(Rect::new(0, 0, 23, 11), report.mix.as_ref().unwrap());
            (
                station.signature(tick),
                pixels(230, 220, |pix| station.draw(pix, tick)),
            )
        };
        let first = render(report, 0);
        assert_ne!(first.1, render(report, 33).1);
        assert_eq!(first, render(report, 240));
        report.mix_cached = true;
        assert_eq!(render(report, 0), render(report, 33));
        report.mix_cached = false;
        for f in &mut report.mix.as_mut().unwrap().fuels {
            f.percent = 0.0;
        }
        assert_eq!(render(report, 0), render(report, 33));
    }

    #[test]
    fn stale_forecast_removes_the_glass_gate_in_both_layouts() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = snap.grid.unwrap();
        let mut grid = fixture(&report);
        for (rows, w, h) in [(6, 401, 120), (34, 820, 680)] {
            grid.stale = false;
            let forecast = grid.forecast(rows).unwrap();
            assert_eq!(forecast.depth, rows >= 7);
            assert!(forecast.low.is_some());
            let sig = forecast.signature();
            let live = pixels(w, h, |pix| forecast.draw(pix));
            grid.stale = true;
            let stale = grid.forecast(rows).unwrap();
            assert_eq!(stale.low, None);
            assert_ne!(stale.signature(), sig);
            assert_ne!(live, pixels(w, h, |pix| stale.draw(pix)));
        }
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
