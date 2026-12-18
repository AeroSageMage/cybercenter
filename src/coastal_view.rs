//! Coastal Signal: UTC-aligned observed and predicted water levels.
use crate::{
    holo::{
        self,
        braille::{BrailleGrid, with_braille},
        color_rgb,
        fb::{self, PixelFb},
        pip, stage25d as stage,
    },
    model::{CoastalReport, CoastalSample, Snapshot},
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MINT, MUTED, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::{
    f32::consts::{FRAC_PI_2, PI, TAU},
    sync::Arc,
};

// Both views of the water use exactly the same data window and vertical transform.
const STEP: u64 = 360;
const CYCLE: u64 = 84;
const STAFF_X: f32 = 0.36;

struct Hydro<'a> {
    axes: plot::Axes,
    forecast: Option<u64>,
    samples: &'a [CoastalSample],
    history: &'a [CoastalSample],
    last: CoastalSample,
    phase: Option<Phase>,
}

impl<'a> Hydro<'a> {
    fn new(report: &'a CoastalReport, width: u16) -> Option<Self> {
        let cut = report.forecast_from.unwrap_or(report.end);
        let history = &report.samples[..report.samples.partition_point(|s| s.time <= cut)];
        let last = *history.iter().rev().find(|s| s.observed.is_some())?;
        let forecast = report.forecast_from.filter(|_| width >= 52);
        let (end, samples) = if forecast.is_some() {
            (report.end, report.samples.as_slice())
        } else {
            (cut, history)
        };
        let (min, max) = range(
            samples
                .iter()
                .flat_map(|s| [s.observed, s.predicted])
                .flatten(),
        );
        if !min.is_finite() || !max.is_finite() || !(max - min).is_finite() {
            return None;
        }
        let axes = plot::Axes {
            start: report.start,
            end,
            min,
            scale: (max - min).max(0.25),
        };
        Some(Self {
            axes,
            forecast,
            samples,
            history,
            last,
            phase: Phase::at_end(history),
        })
    }

    fn next_turn(&self) -> Option<(&'static str, u64)> {
        let cut = self.forecast?;
        for &[a, b, c] in self.samples.array_windows() {
            if b.time <= cut {
                continue;
            }
            let (Some(before), Some(after)) = (rate(a, b), rate(b, c)) else {
                continue;
            };
            if before > 0.0 && after <= 0.0 {
                return Some(("HW", b.time));
            }
            if before < 0.0 && after >= 0.0 {
                return Some(("LW", b.time));
            }
        }
        None
    }

    fn observed(&self) -> f64 {
        self.last.observed.expect("history contains an observation")
    }

    fn comparison(&self) -> String {
        self.last.predicted.map_or_else(
            || "TIDE unavailable  DELTA --".into(),
            |p| format!("TIDE {p:.2} m  DELTA {:+.2} m", self.observed() - p),
        )
    }
}

fn range(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
        (lo.min(v), hi.max(v))
    })
}

fn rate(a: CoastalSample, b: CoastalSample) -> Option<f64> {
    if b.time.checked_sub(a.time)? != STEP {
        return None;
    }
    Some((b.predicted? - a.predicted?) * 3600.0 / STEP as f64)
}

#[derive(Clone, Copy)]
struct Phase {
    angle: f32,
    rate: f64,
}

impl Phase {
    fn at_end(history: &[CoastalSample]) -> Option<Self> {
        let &[.., a, b] = history else {
            return None;
        };
        let rate = rate(a, b)?;
        let (lo, hi) = range(history.iter().filter_map(|s| s.predicted));
        // Rising tide on the right, falling on the left. Noon is high water,
        // six o'clock is low water. Infer the quadrature scale from this window.
        let max_rate = history
            .array_windows()
            .filter_map(|&[a, b]| self::rate(a, b))
            .map(f64::abs)
            .fold(0.0, f64::max);
        let level = (2.0 * b.predicted? - lo - hi) / (hi - lo).max(1e-6);
        let angle = (rate / max_rate.max(1e-6)).atan2(level) as f32 - FRAC_PI_2;
        Some(Self { angle, rate })
    }
    fn label(self) -> &'static str {
        if self.rate.abs() < 0.005 {
            "SLACK"
        } else if self.rate > 0.0 {
            "FLOOD"
        } else {
            "EBB"
        }
    }
}

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let snap = state.snapshots.get("coastal");
    let Some((snap, report)) = snap.and_then(|s| Some((s, s.coastal.as_deref()?))) else {
        let msg = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for NOAA CO-OPS");
        write(
            buf,
            row(area, 0),
            &plot::source(msg, state.ascii),
            fg(MUTED),
        );
        return;
    };
    let Some(data) = Hydro::new(report, area.width) else {
        write(buf, row(area, 0), "No observed water levels", fg(MUTED));
        return;
    };
    let wide = area.width >= 96 && area.height >= 24;
    let left = if area.width >= 52 {
        area.width * 34 / 100
    } else {
        0
    };
    let (body, live) = header(buf, area, state, snap, report, &data);
    if wide {
        cards(buf, body, left, &data, state.ascii);
    } else {
        write(
            buf,
            row(body, 0),
            &format!("OBS {:.2} m MLLW", data.observed()),
            bold(MINT),
        );
        write(buf, row(body, 1), &data.comparison(), fg(TEXT));
    }
    if area.width < 25 || area.height < 8 {
        return;
    }
    instruments(buf, body, state, &data, left, wide, live);
}

fn header(
    buf: &mut Buffer,
    area: Rect,
    state: &SceneState,
    snap: &Snapshot,
    report: &CoastalReport,
    data: &Hydro,
) -> (Rect, bool) {
    let title = format!(
        "{} / {}",
        plot::source(&report.station, state.ascii),
        if state.demo { "DEMO" } else { "NOAA" }
    );
    let seconds = state.clock.saturating_sub(data.last.time);
    let live = state.demo || (seconds <= 18 * 60 && snap.error.is_none());
    let status = freshness(state, snap, data, seconds / 60, live);
    let ink = if live { MUTED } else { AMBER };
    (plot::heading(buf, area, &title, &status, ink), live)
}

fn freshness(state: &SceneState, snap: &Snapshot, data: &Hydro, age: u64, live: bool) -> String {
    if state.demo {
        "Simulated data".into()
    } else if snap.error.is_some() {
        format!("NOAA refresh failed / {age} min old")
    } else if !live {
        format!("STALE / {age} min old")
    } else {
        format!(
            "{age} min old{}",
            if data.last.preliminary {
                " / preliminary"
            } else {
                ""
            }
        )
    }
}

fn divider(ascii: bool) -> &'static str {
    if ascii { "|" } else { "│" }
}

fn cards(buf: &mut Buffer, area: Rect, left: u16, data: &Hydro, ascii: bool) {
    write(
        buf,
        row(area, 0),
        "WATER COLUMN / SCHEMATIC",
        bold(theme::TEAL),
    );
    write(buf, row(area, 1), "STAFF  0.1 m  /  MLLW", fg(MUTED));
    let turn = data.next_turn().map_or_else(
        || "NEXT --".into(),
        |(kind, t)| format!("NEXT {kind} {}Z", plot::utc(t)),
    );
    let rate = data
        .phase
        .map_or_else(|| "RATE --".into(), |p| format!("RATE {:+.2} m/h", p.rate));
    let delta = data.last.predicted.map_or_else(
        || "DELTA --".into(),
        |v| format!("DELTA {:+.2} m", data.observed() - v),
    );
    let tide = data
        .last
        .predicted
        .map_or_else(|| "TIDE --".into(), |v| format!("TIDE {v:.2} m"));
    let items = [
        (
            format!("OBS {:.2} m MLLW", data.observed()),
            format!("{} UTC", plot::utc(data.last.time)),
            MINT,
        ),
        (tide, "ASTRONOMICAL".into(), AMBER),
        (delta, "OBS - TIDE".into(), theme::TEAL),
        (rate, turn, TEXT),
    ];
    let width = area.width - left - 3;
    for (i, (value, note, ink)) in items.iter().enumerate() {
        let i = i as u16;
        let x = area.x + left + i * width / 4 + i;
        let w = (i + 1) * width / 4 - i * width / 4;
        let card = Rect::new(x, area.y, w, 2);
        if i > 0 {
            for y in area.y..card.bottom() {
                write(
                    buf,
                    Rect::new(x - 1, y, 1, 1),
                    divider(ascii),
                    fg(theme::TEAL),
                );
            }
        }
        theme::fill(buf, row(card, 0), BAR);
        write(buf, row(card, 0), value, bold(*ink));
        write(buf, row(card, 1), note, fg(MUTED));
    }
}

fn instruments(
    buf: &mut Buffer,
    area: Rect,
    state: &SceneState,
    data: &Hydro,
    left: u16,
    wide: bool,
    live: bool,
) {
    let x = if wide { left } else { 0 };
    let legend = Rect::new(area.x + x, area.y + 2, area.width - x, 1);
    write(buf, legend, "OBS solid / TIDE dotted", fg(MUTED));
    if data.forecast.is_some() {
        right(buf, legend, "FORECAST >", bold(AMBER));
    }
    let body = area.height - 3;
    let lower_rows = if wide {
        ((body * 28 + 50) / 100).max(6)
    } else {
        match (area.width, body) {
            (80.., 5..) => 2,
            (36.., 6..) => 3,
            _ => 1,
        }
    };
    let dial = if wide { lower_rows } else { 0 };
    let height = body - lower_rows;
    let scope = Rect::new(area.x + left, legend.bottom(), area.width - left, height);
    let sig = signature(data.axes, data.forecast, data.samples);
    if left > 0 {
        let hero = Rect::new(area.x, scope.y, left, height + dial);
        column(buf, hero, state, data, dial, sig, live);
    }
    chart(buf, scope, state, data, sig);
    let axis_bar = Rect::new(scope.x, scope.bottom(), scope.width, 1);
    axis(buf, axis_bar, data.axes.start, data.axes.end, data.forecast);
    if lower_rows == 1 {
        return;
    }
    let lower = Rect::new(
        area.x + x,
        axis_bar.bottom(),
        area.width - x,
        lower_rows - 1,
    );
    telemetry(buf, lower, data.history);
    if wide {
        ledger(buf, lower, data, state.ascii);
    }
}

fn axis(buf: &mut Buffer, axis: Rect, start: u64, end: u64, forecast: Option<u64>) {
    write(buf, axis, "24h ago", fg(MUTED));
    if let Some(cut) = forecast {
        let minutes = end.saturating_sub(cut) / 60;
        let label = if minutes.is_multiple_of(60) {
            format!("+{}h", minutes / 60)
        } else {
            format!("+{}h{:02}m", minutes / 60, minutes % 60)
        };
        let frac = (cut.saturating_sub(start) as f64 / end.saturating_sub(start).max(1) as f64)
            .clamp(0.0, 1.0);
        let x = 7 + (frac * f64::from(axis.width.saturating_sub(8))).round() as u16;
        if x >= 9 && x.saturating_add(2) < axis.width.saturating_sub(label.len() as u16) {
            write(
                buf,
                Rect::new(axis.x + x - 1, axis.y, 3, 1),
                "NOW",
                bold(AMBER),
            );
        }
        right(buf, axis, &label, fg(AMBER));
    } else {
        right(buf, axis, "NOW", fg(MUTED));
    }
}

fn telemetry(buf: &mut Buffer, area: Rect, samples: &[CoastalSample]) {
    let (low, high) = range(samples.iter().filter_map(|s| s.observed));
    let peak = samples
        .iter()
        .filter_map(|s| Some(s.observed? - s.predicted?))
        .reduce(f64::max);
    let surge = peak.map_or_else(|| "--".into(), |p| format!("{p:+.2} m"));
    let columns = if area.width < 80 && area.height == 2 {
        2
    } else {
        4
    };
    theme::fill(
        buf,
        Rect {
            height: 4 / columns,
            ..area
        },
        BAR,
    );
    let width = area.width / columns;
    let surge_label = if width < 19 {
        format!("PEAK SURGE {}", surge.trim_end_matches(" m"))
    } else {
        format!("PEAK SURGE {surge}")
    };
    for (i, (label, ink)) in [
        (format!("24h HIGH {high:.2} m"), MINT),
        (format!("24h LOW {low:.2} m"), theme::TEAL),
        (surge_label, AMBER),
        ("DATUM MLLW".into(), TEXT),
    ]
    .into_iter()
    .enumerate()
    {
        let i = i as u16;
        let field = Rect::new(area.x + i % columns * width, area.y + i / columns, width, 1);
        write(buf, field, &label, bold(ink));
    }
}

fn ledger_row(buf: &mut Buffer, line: Rect, fields: [&str; 5], ascii: bool, heading: bool) {
    let style = if heading { bold(MUTED) } else { fg(TEXT) };
    let mut left = line.x;
    for (value, pct) in fields.into_iter().zip([15u16, 35, 55, 75, 100]) {
        let end = line.x + (u32::from(line.width) * u32::from(pct) / 100) as u16;
        if left > line.x {
            write(buf, Rect::new(left, line.y, 1, 1), divider(ascii), fg(GRID));
        }
        write(
            buf,
            Rect::new(left + 1, line.y, end.saturating_sub(left + 1), 1),
            value,
            style,
        );
        left = end;
    }
}

fn sample_row(buf: &mut Buffer, line: Rect, s: &CoastalSample, ascii: bool) {
    let obs = s.observed.unwrap_or_default();
    let pred = s
        .predicted
        .map_or_else(|| "--".into(), |v| format!("{v:.2}"));
    let delta = s
        .predicted
        .map_or_else(|| "--".into(), |v| format!("{:+.2}", obs - v));
    let quality = if s.preliminary { "preliminary" } else { "--" };
    ledger_row(
        buf,
        line,
        [
            &plot::utc(s.time),
            &format!("{obs:.2}"),
            &pred,
            &delta,
            quality,
        ],
        ascii,
        false,
    );
}

fn ledger(buf: &mut Buffer, area: Rect, data: &Hydro, ascii: bool) {
    let mut y = 1;
    if area.height >= 9 {
        write(buf, row(area, y), &data.comparison(), bold(TEXT));
        right(buf, row(area, y), "RATE / PREDICTED TIDE", fg(theme::TEAL));
        y += 1;
    }
    if area.height >= 10 {
        let (lo, hi) = range(data.history.iter().filter_map(|s| s.observed));
        let n = observations(data.history).count();
        write(
            buf,
            row(area, y),
            &format!("24h RANGE {:.2} m   /   {n} OBSERVATIONS", hi - lo),
            fg(theme::TEAL),
        );
        y += 1;
    }
    if area.height - y >= 5 {
        ledger_row(
            buf,
            row(area, y),
            ["UTC", "OBS / m", "TIDE / m", "DELTA / m", "QUALITY"],
            ascii,
            true,
        );
        y += 1;
    }
    for s in data
        .history
        .iter()
        .rev()
        .filter(|s| s.observed.is_some())
        .take(4)
    {
        sample_row(buf, row(area, y), s, ascii);
        y += 1;
    }
    if area.height - y >= 2 {
        residual_meter(buf, row(area, y), data.history, ascii);
        y += 2;
    }
    if area.height - y >= 2 {
        write(buf, row(area, y), "RESIDUAL = OBS - TIDE", fg(MUTED));
        right(buf, row(area, y), "ZERO CENTRED  /  METRES", fg(MUTED));
    }
    if y < area.height {
        let footer = row(area, area.height - 1);
        theme::fill(buf, footer, BAR);
        write(buf, footer, "UTC  /  6 MIN SAMPLES", bold(theme::TEAL));
        right(buf, footer, "MLLW  /  METRES", fg(MUTED));
    }
}

fn residual_meter(buf: &mut Buffer, title: Rect, samples: &[CoastalSample], ascii: bool) {
    let (lo, hi) = range(
        samples
            .iter()
            .filter_map(|s| Some(s.observed? - s.predicted?)),
    );
    write(
        buf,
        title,
        "24H SURGE RESIDUAL RANGE METER",
        bold(theme::TEAL),
    );
    let line = Rect {
        y: title.y + 1,
        ..title
    };
    if !lo.is_finite() || !hi.is_finite() {
        write(buf, line, "NO PAIRED SAMPLES", fg(MUTED));
        return;
    }
    right(buf, title, &format!("SPAN {:.2} m", hi - lo), fg(TEXT));
    write(buf, line, &format!("MIN {lo:+.2} m"), fg(TEXT));
    right(buf, line, &format!("MAX {hi:+.2} m"), fg(TEXT));
    let half = line.width.saturating_sub(29) / 2;
    let center = line.x + line.width / 2;
    let scale = lo.abs().max(hi.abs()).max(0.001);
    let position = |v: f64| (f64::from(center) + (v / scale) * f64::from(half)).round() as u16;
    let span = position(lo)..=position(hi);
    let (track, bar) = if ascii { ("-", "=") } else { ("⠤", "⣿") };
    for x in center - half..=center + half {
        let (glyph, ink) = if x == center {
            ("0", TEXT)
        } else if span.contains(&x) {
            (bar, if x < center { theme::TEAL } else { AMBER })
        } else {
            (track, MUTED)
        };
        write(buf, Rect::new(x, line.y, 1, 1), glyph, bold(ink));
    }
}

fn chart(buf: &mut Buffer, area: Rect, state: &SceneState, data: &Hydro, sig: u64) {
    let Hydro {
        axes,
        forecast,
        samples,
        ..
    } = *data;
    let min = axes.min;
    let scale = axes.scale;
    let label_width = 7;
    write(
        buf,
        Rect {
            width: label_width,
            ..row(area, 0)
        },
        &format!("{:.1}m", min + scale),
        fg(MUTED),
    );
    write(
        buf,
        Rect {
            width: label_width,
            ..row(area, area.height - 1)
        },
        &format!("{min:.1}m"),
        fg(MUTED),
    );
    let zero = (axes.y(0.0) * f64::from(area.height - 1)).round() as u16;
    if (1..area.height - 1).contains(&zero) {
        write(
            buf,
            Rect {
                width: label_width,
                ..row(area, zero)
            },
            "0.0m",
            fg(theme::TEAL),
        );
    }
    let graph = Rect::new(
        area.x + label_width,
        area.y,
        area.width - label_width,
        area.height,
    );
    if plot::panel(state, graph, sig, |pix| {
        draw_tides(pix, axes, forecast, samples)
    }) {
        return;
    }
    with_braille(graph, buf, state.ascii, state.reduced_color, |grid| {
        tide_braille(grid, axes, forecast, samples);
    });
}

fn column(
    buf: &mut Buffer,
    area: Rect,
    state: &SceneState,
    data: &Hydro,
    dial: u16,
    source: u64,
    live: bool,
) {
    let tick = if live { state.tick } else { 0 };
    let sig = holo::sig_hash(&[810, source, stage::anim_step(tick, CYCLE), u64::from(dial)]);
    let scale = Rect {
        height: area.height - dial,
        ..area
    };
    let gpu = plot::panel(state, area, sig, |pix| {
        let height = (pix.h * usize::from(scale.height) + usize::from(area.height / 2))
            / usize::from(area.height);
        cutaway(pix, data, height, tick);
    });
    if !gpu {
        with_braille(scale, buf, state.ascii, state.reduced_color, |g| {
            section_wire(g, data)
        });
    }
    staff_labels(buf, scale, data.axes, state.ascii);
    if dial > 0 {
        let footer = Rect::new(area.x, scale.bottom(), area.width, dial);
        phase_labels(buf, footer, data, state, gpu);
    }
}

fn staff_labels(buf: &mut Buffer, area: Rect, axes: plot::Axes, ascii: bool) {
    let pal = theme::pal();
    let last_row = f64::from(area.height.saturating_sub(1));
    let zero = axes
        .contains_zero()
        .then(|| (axes.y(0.0) * last_row).round() as u16);
    let mut next = 0;
    for n in marks(axes).rev().filter(|n| n % 5 == 0) {
        let y = (axes.y(f64::from(n) / 10.0) * last_row).round() as u16;
        if y < next || (n != 0 && zero.is_some_and(|z| y.abs_diff(z) < 2)) {
            continue;
        }
        let label = if n == 0 && area.width >= 32 {
            "MLLW 0.0m".into()
        } else {
            format!("{:.1}m", f64::from(n) / 10.0)
        };
        let r = Rect {
            width: area.width * 32 / 100,
            ..row(area, y)
        };
        pip::put_pal_right(
            buf,
            r,
            &label,
            if n == 0 { pal.secondary } else { pal.text },
            true,
            ascii,
        );
        next = y + 2;
    }
}

fn phase_labels(buf: &mut Buffer, area: Rect, data: &Hydro, state: &SceneState, gpu: bool) {
    let phase = data.phase;
    let pal = theme::pal();
    let w = area.width * 43 / 100;
    if !gpu {
        with_braille(
            Rect { width: w, ..area },
            buf,
            state.ascii,
            state.reduced_color,
            |g| {
                let c = (g.width() * 0.5, g.height() * 0.5);
                let r = c.0.min(c.1) * 0.78;
                g.ring(c, r, theme::TEAL, 1);
                if let Some(p) = phase {
                    let (s, t) = f64::from(p.angle).sin_cos();
                    g.line(c, (c.0 + t * r, c.1 + s * r), AMBER, 4);
                }
            },
        );
    }
    let text = Rect::new(area.x + w, area.y, area.width - w, area.height);
    let y = (area.height - 6) / 2;
    let name = phase.map_or("UNAVAILABLE", Phase::label);
    let rate = phase.map_or_else(|| "RATE --".into(), |p| format!("{:+.3} m/h", p.rate));
    let (next, countdown) = data.next_turn().map_or_else(
        || ("NEXT --".into(), String::new()),
        |(kind, t)| {
            let minutes = t.saturating_sub(data.last.time) / 60;
            (
                format!("NEXT {kind} {}Z", plot::utc(t)),
                format!("IN {}h{:02}m", minutes / 60, minutes % 60),
            )
        },
    );
    for (line, s, c) in [
        (y, "TIDAL PHASE", pal.secondary),
        (y + 1, "HW 12h / LW 6h", pal.muted),
        (y + 2, name, pal.warn),
        (y + 3, &rate, pal.text),
        (y + 4, &next, pal.primary),
        (y + 5, &countdown, pal.text),
    ] {
        pip::put_pal_text(buf, row(text, line), s, c, true, state.ascii);
    }
}

// Decimetres, coarsened to multiples of the half-metre ticks for large ranges.
// Keep the grid anchored at zero even when the lower bound is negative.
fn marks(axes: plot::Axes) -> impl DoubleEndedIterator<Item = i32> {
    let lo = (axes.min * 10.0).ceil() as i32;
    let hi = ((axes.min + axes.scale) * 10.0).floor() as i32;
    let span = hi.abs_diff(lo);
    let step = if span <= 40 {
        1
    } else {
        span.div_ceil(40).next_multiple_of(5) as i32
    };
    let first = lo.div_euclid(step) + i32::from(lo.rem_euclid(step) != 0);
    (first..=hi.div_euclid(step)).map(move |i| i * step)
}

fn elevation(axes: plot::Axes, height: usize, v: f64) -> f32 {
    let pad = plot::padding(height);
    pad + axes.y(v) as f32 * (height as f32 - 1.0 - 2.0 * pad)
}

fn cutaway(pix: &mut PixelFb, data: &Hydro, height: usize, tick: u64) {
    let axes = data.axes;
    plot::backdrop(pix, 845, height as u64, |pix| {
        fb::draw_cockpit_backdrop(pix);
        seawall(pix, height);
        let pal = theme::pal();
        stage::draw_chamber_frame(pix, color_rgb(pal.edge), color_rgb(pal.secondary));
        if height < pix.h {
            clock_face(pix, height);
        }
    });
    // Clip the complete strokes, including their halos and the surface blip,
    // to the same staff and seabed boundary as the water volume.
    thread_local! {
        static WATER: std::cell::RefCell<PixelFb> = std::cell::RefCell::default();
    }
    WATER.with_borrow_mut(|layer| {
        layer.resize_no_clear(pix.w, height);
        let len = layer.rgba.len();
        layer.rgba.copy_from_slice(&pix.rgba[..len]);
        water_column(layer, data, tick);
        basin_spans(pix, height, 0, |pix, y, start, end| {
            let row = y * pix.w;
            let bytes = (row + start) * 4..(row + end) * 4;
            pix.rgba[bytes.clone()].copy_from_slice(&layer.rgba[bytes]);
        });
    });
    staff(pix, axes, height);
    if height < pix.h
        && let Some(p) = data.phase
    {
        needle(pix, height, p);
    }
}

fn water_column(pix: &mut PixelFb, data: &Hydro, tick: u64) {
    let axes = data.axes;
    let height = pix.h;
    let y = |v| elevation(axes, height, v);
    let obs = y(data.observed());
    let phase = stage::anim_phase(tick, CYCLE);
    let water = color_rgb(theme::pal().secondary);
    basin(pix, obs.ceil() as usize, phase);
    if axes.contains_zero() {
        pix.line_aa(
            (pix.w as f32 * STAFF_X, y(0.0)),
            (pix.w as f32, y(0.0)),
            water,
            0.72,
            3.5,
            0.86,
            true,
        );
    }
    ribbon(pix, obs, phase);
    if let Some(pred) = data.last.predicted {
        residual(pix, obs, y(pred), phase);
    }
}

// Close the same contour against the top for water and the bottom for rock.
fn contour(w: f32, h: f32, close_y: f32) -> [(f32, f32); 11] {
    [
        (0.0, 0.07 * h),
        (w * 0.17, 0.07 * h),
        (w * 0.18, h * 0.2),
        (w * 0.23, h * 0.2),
        (w * 0.33, h * 0.69),
        (w * 0.46, h * 0.83),
        (w * 0.64, h * 0.89),
        (w * 0.84, h * 0.9),
        (w, h * 0.96),
        (w, close_y),
        (0.0, close_y),
    ]
}

fn basin_spans(
    pix: &mut PixelFb,
    height: usize,
    top: usize,
    mut draw: impl FnMut(&mut PixelFb, usize, usize, usize),
) {
    let rim = contour(pix.w as f32, height as f32, 0.0);
    let staff = (pix.w as f32 * STAFF_X).ceil() as usize;
    pix.fill_poly_even_odd(&[&rim], top, height, |pix, y, start, end| {
        if end > staff {
            draw(pix, y, start.max(staff), end);
        }
    });
}

type Point = (f32, f32);

fn depth(w: f32, h: f32) -> Point {
    ((0.05 * w).min(14.0), -(0.045 * h).min(10.0))
}

fn extrude(p: Point, d: Point, t: f32) -> Point {
    (p.0 + d.0 * t, p.1 + d.1 * t)
}

fn bed_at(rim: &[Point], x: f32) -> f32 {
    let i = rim[..9].partition_point(|p| p.0 < x).clamp(1, 8);
    let (a, b) = (rim[i - 1], rim[i]);
    a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0)
}

fn basin(pix: &mut PixelFb, top: usize, phase: f32) {
    let pal = theme::pal();
    let (w, h) = (pix.w as f32, pix.h as f32);
    let rim = contour(w, h, 0.0);
    let depth = (rim[8].1 - top as f32).max(1.0);
    let light = color_rgb(pal.primary);
    let water = color_rgb(pal.secondary);
    let dark = color_rgb(pal.night_bg);
    // Sample optical transmission at six boundaries, then interpolate across
    // five bands. Spans keep both tint and opacity continuous without stipple.
    let transmission = [0., 0.2, 0.4, 0.6, 0.8, 1.].map(|z: f32| (-2.6 * z).exp());
    let shafts = [0.46, 0.65, 0.83].map(|u| {
        let x = w * u + 3.0 * (TAU * (phase + u)).sin();
        let reach = (bed_at(&rim, x - w * 0.04) - top as f32) * 0.45;
        (x, reach)
    });
    basin_spans(pix, pix.h, top, |pix, y, start, end| {
        let dy = (y - top) as f32;
        let z = (5.0 * dy / depth).min(5.0);
        let i = (z as usize).min(4);
        let density = transmission[i] + (transmission[i + 1] - transmission[i]) * (z - i as f32);
        let tint = stage::lerp_rgb(water, light, 0.42 * density);
        let ink = stage::lerp_rgb(dark, tint, 0.24 + 0.76 * density);
        pix.blend_span_u8(y, start, end, ink, (46.0 + 69.0 * density).round() as u32);
        for (x, reach) in shafts {
            if dy < reach {
                let t = dy / reach;
                let center = x + 0.08 * w * t;
                let alpha = (7.0 * (1.0 - t)).round() as u32;
                for fraction in [0.25, 0.5, 0.75, 1.0] {
                    let r = w * (0.04 + 0.02 * t) * fraction;
                    let left = start.max((center - r) as usize);
                    let right = end.min((center + r) as usize);
                    pix.blend_span_u8(y, left, right, light, alpha);
                }
            }
        }
    });
}

// The fast line rasterizers derive their last row from the slice length.
fn section_line(
    pix: &mut PixelFb,
    height: usize,
    a: (f32, f32),
    b: (f32, f32),
    ink: [u8; 3],
    (width, glow, alpha): (f32, f32, f32),
    additive: bool,
) {
    let rows = &mut pix.rgba[..height * pix.w * 4];
    fb::line_aa_stripe(
        rows, pix.w, height, 0, a, b, ink, width, glow, alpha, additive,
    );
}

fn masonry(pix: &mut PixelFb, height: usize, rim: &[Point]) {
    let pal = theme::pal();
    let rock = color_rgb(pal.night_bg);
    let stone = color_rgb(pal.edge);
    let course = (height / 18).max(5);
    let block = course * 2;
    let face = rim[4].0 as usize;
    pix.fill_poly_even_odd(&[rim], 0, height, |pix, y, start, end| {
        pix.blend_span_u8(y, start, end, rock, 225);
        let end = end.min(face);
        if y > (height * 3 / 4) || end <= start {
            return;
        }
        let row = y / course;
        let bevel = match y % course {
            0 => 0,
            1 => 155,
            _ => 64 + (row % 3) as u32 * 9,
        };
        pix.blend_span_u8(y, start, end, stone, bevel);
        for joint in ((row % 2) * course..end).step_by(block) {
            pix.blend_span_u8(y, joint, joint + 1, rock, 228);
            pix.blend_span_u8(y, joint + 1, (joint + 2).min(end), stone, bevel);
        }
    });
}

fn bulkhead(pix: &mut PixelFb, height: usize, rim: &[Point]) {
    let pal = theme::pal();
    let steel = color_rgb(pal.muted);
    let shadow = color_rgb(pal.night_bg);
    let radius = (pix.w as f32 * 0.009).clamp(1.0, 5.0);
    for i in 0..=4 {
        let x = pix.w as f32 * (0.22 + i as f32 * 0.0275);
        let head = bed_at(rim, x + radius);
        let toe = height as f32 * 0.75;
        for (dx, hw, ink, alpha) in [
            (0.0, radius, shadow, 0.96),
            (-radius * 0.6, 0.55, steel, 0.75),
            (radius * 0.6, 0.55, steel, 0.34),
        ] {
            section_line(
                pix,
                height,
                (x + dx, head),
                (x + dx, toe),
                ink,
                (hw, 0.0, alpha),
                false,
            );
        }
        for y in [head, toe - 2.0] {
            section_line(
                pix,
                height,
                (x - radius, y),
                (x + radius, y),
                steel,
                (0.6, 0.0, 0.8),
                false,
            );
        }
    }
    // The lip casts a narrow shadow onto the first block course.
    for (a, b) in [(rim[0], rim[1]), (rim[2], rim[3])] {
        for (dy, hw, ink, alpha) in [
            (4.0, 1.5, shadow, 0.94),
            (2.0, 1.25, steel, 0.58),
            (0.0, 0.55, color_rgb(pal.text), 0.86),
        ] {
            section_line(
                pix,
                height,
                (a.0, a.1 + dy),
                (b.0, b.1 + dy),
                ink,
                (hw, 0.0, alpha),
                false,
            );
        }
    }
}

fn strata(pix: &mut PixelFb, height: usize, rim: &[Point], ink: [u8; 3]) {
    // Offset in screen y at each rock column. Both AA samples stay below the rim.
    for x in rim[4].0.ceil() as usize..pix.w {
        let bed = bed_at(rim, x as f32);
        for (offset, alpha) in [(5.0, 0.54), (12.0, 0.30), (21.0, 0.14)] {
            let y = bed + offset;
            let row = y as usize;
            if row < height {
                pix.blend_over(x, row, ink, alpha * (1.0 - y.fract()));
            }
            if row + 1 < height {
                pix.blend_over(x, row + 1, ink, alpha * y.fract());
            }
        }
    }
}

fn seawall(pix: &mut PixelFb, height: usize) {
    let pal = theme::pal();
    let (w, h) = (pix.w as f32, height as f32);
    let rim = contour(w, h, h);
    let d = depth(w, h);
    let edge = color_rgb(pal.secondary);
    let steel = color_rgb(pal.muted);
    masonry(pix, height, &rim);
    strata(pix, height, &rim, edge);
    for (i, &[a, b]) in rim[..9].array_windows().enumerate() {
        let (c, e) = (extrude(b, d, 1.0), extrude(a, d, 1.0));
        let (ink, alpha) = match i {
            0 | 2 => (steel, 124),
            1 | 3 => (edge, 48),
            _ => (edge, 72),
        };
        stage::fill_scan_quad(pix, [a, b, c, e], ink, alpha);
        section_line(pix, height, e, c, edge, (0.55, 0.0, 0.53), true);
        section_line(pix, height, a, e, steel, (0.55, 0.0, 0.72), true);
        section_line(pix, height, a, b, edge, (0.78, 1.1, 0.80), true);
    }
    bulkhead(pix, height, &rim);
}

fn staff(pix: &mut PixelFb, axes: plot::Axes, height: usize) {
    let pal = theme::pal();
    let x = pix.w as f32 * STAFF_X;
    let h = height as f32;
    let ink = color_rgb(pal.text);
    let rail = x.ceil() as usize;
    pix.fill_rect_over(
        rail.saturating_sub(3),
        0,
        3,
        height,
        color_rgb(pal.night_bg),
        0.98,
    );
    section_line(
        pix,
        height,
        (x - 2.5, 0.0),
        (x - 2.5, h),
        color_rgb(pal.muted),
        (0.5, 0.0, 0.67),
        false,
    );
    section_line(pix, height, (x, 0.0), (x, h), ink, (0.78, 0.8, 0.98), false);
    for i in marks(axes) {
        let y = elevation(axes, height, f64::from(i) / 10.0);
        let (len, alpha) = if i == 0 {
            (x * 0.38, 1.0)
        } else if i % 5 == 0 {
            (x * 0.31, 1.0)
        } else {
            (x * 0.14, 0.68)
        };
        section_line(
            pix,
            height,
            (x - 1.0, y),
            (x + len, y),
            if i == 0 {
                color_rgb(pal.secondary)
            } else {
                ink
            },
            if i == 0 {
                (1.0, 1.5, alpha)
            } else {
                (0.56, 0.0, alpha)
            },
            true,
        );
    }
}

fn ribbon(pix: &mut PixelFb, obs: f32, phase: f32) {
    let pal = theme::pal();
    let front = color_rgb(pal.primary);
    let back = color_rgb(pal.secondary);
    let specular = color_rgb(pal.text);
    let w = pix.w as f32;
    let d = depth(w, pix.h as f32);
    let x0 = w * STAFF_X;
    let crest = |t: f32| {
        let ripple = 1.5 * (TAU * (3.5 * t - phase)).sin() * (t * 12.0).min(1.0);
        (x0 + (w - 1.0 - x0) * t, obs + ripple)
    };
    let mut a = crest(0.0);
    for i in 1..=48 {
        let b = crest(i as f32 / 48.0);
        let rear = extrude(b, d, 1.0);
        pix.fill_quad_over([a, b, rear, extrude(a, d, 1.0)], back, 0.27);
        for (z, alpha) in [(0.32, 0.40), (0.58, 0.31), (0.79, 0.22), (1.0, 0.56)] {
            pix.line_aa(
                extrude(a, d, z),
                extrude(b, d, z),
                back,
                0.55,
                0.0,
                alpha,
                true,
            );
        }
        if i % 4 == 0 {
            let mid = extrude(b, d, 0.5);
            pix.line_aa(b, mid, front, 0.5, 0.0, 0.46, true);
            pix.line_aa(mid, rear, front, 0.5, 0.0, 0.22, true);
        }
        pix.line_aa(a, b, front, 0.83, 2.2, 0.92, true);
        a = b;
    }
    // Deterministic glints follow the crest without reseeding at cycle wrap.
    for i in 0..(pix.w / 18).min(35) {
        let seed = i as f32 * 0.618_034;
        let pulse = (TAU * (phase + seed)).sin();
        let t = (seed + 0.43).fract() + 0.003 * pulse;
        let (x, y) = extrude(crest(t), d, (seed * 2.3).fract());
        pix.pixel_blip(
            x,
            y,
            front,
            stage::lerp_rgb(back, specular, 0.54 + 0.38 * pulse),
            0,
        );
    }
    let foot = (x0, obs);
    let crown = extrude(foot, d, 1.0);
    pix.line_aa(foot, crown, front, 1.0, 2.8, 0.9, true);
    pix.line_aa(foot, crown, specular, 0.55, 0.0, 0.98, false);
    pix.dot_glow(x0, obs, front, 1.4, 4.0, 0.85, true);
    pix.pixel_blip(x0, obs, front, specular, 3);
}

fn residual(pix: &mut PixelFb, obs: f32, pred: f32, phase: f32) {
    let pal = theme::pal();
    let x = pix.w as f32 * 0.86;
    let x0 = pix.w as f32 * STAFF_X;
    let amber = color_rgb(pal.warn);
    let steel = color_rgb(pal.text);
    for u in (x0.ceil() as usize..pix.w).step_by(10) {
        pix.line_aa(
            (u as f32, pred),
            ((u + 5) as f32, pred),
            amber,
            0.66,
            1.0,
            0.9,
            true,
        );
    }
    let dy = obs - pred;
    let radius = (x * 0.05).clamp(3.0, 13.0);
    if dy.abs() < 1.0 {
        pix.line_aa(
            (x - radius, obs),
            (x + radius, obs),
            steel,
            0.55,
            0.0,
            1.0,
            false,
        );
        return;
    }
    let ink = if dy < 0.0 {
        amber
    } else {
        color_rgb(pal.secondary)
    };
    pix.line_aa((x0, obs), (x, obs), steel, 0.5, 0.0, 0.36, true);
    pix.fill_quad_over(
        [
            (x - radius, pred),
            (x + radius, pred),
            (x + radius, obs),
            (x - radius, obs),
        ],
        ink,
        0.2,
    );
    pix.line_aa((x, pred), (x, obs), ink, 0.72, 1.6, 0.85, true);
    for i in (3..dy.abs() as usize).step_by(3) {
        let y = pred + i as f32 * dy.signum();
        let length = if i % 15 == 0 { 0.7 } else { 0.34 };
        pix.line_aa(
            (x, y),
            (x + radius * length, y),
            steel,
            0.5,
            0.0,
            0.72,
            true,
        );
    }
    flow_chevrons(pix, (x, pred), dy, radius, phase);
    for (y, sign, color) in [
        (obs, -dy.signum(), color_rgb(pal.primary)),
        (pred, dy.signum(), amber),
    ] {
        let left = x - radius * 1.24;
        let right = x + radius * 1.24;
        let bevel = y + sign * (0.25 * dy.abs()).min(1.8);
        pix.line_aa((left, bevel), (right, bevel), color, 0.8, 1.4, 0.82, true);
        pix.line_aa((left, y), (right, y), steel, 0.62, 0.0, 0.96, false);
    }
}

fn flow_chevrons(pix: &mut PixelFb, (x, pred): Point, dy: f32, radius: f32, phase: f32) {
    let depth = dy.abs().min(radius * 0.69);
    let count = (dy.abs() / (2.5 * radius)).ceil() as usize;
    let ink = color_rgb(theme::pal().text);
    for i in 0..count {
        let offset = (i as f32 + (phase + 0.5).fract()) / count as f32;
        let y = pred + (dy.abs() - depth) * offset * dy.signum();
        let tip = (x, y + depth * dy.signum());
        let alpha = 0.96 * (PI * offset).sin();
        for d in [-radius, radius] {
            pix.line_aa((x + d * 0.82, y), tip, ink, 0.72, 0.8, alpha, true);
        }
    }
}

fn clock_geometry(pix: &PixelFb, top: usize) -> ((f32, f32), f32) {
    let cx = pix.w as f32 * 0.215;
    let cy = (pix.h - top) as f32 * 0.5;
    ((cx, top as f32 + cy), (cx.min(cy) * 0.86).min(cy - 6.0))
}

fn polar((x, y): Point, r: f32, angle: f32) -> Point {
    let (s, c) = angle.sin_cos();
    (x + r * c, y + r * s)
}

fn clock_face(pix: &mut PixelFb, top: usize) {
    let pal = theme::pal();
    let (center @ (x, y), r) = clock_geometry(pix, top);
    let ebb = color_rgb(pal.secondary);
    let flood = color_rgb(pal.primary);
    let steel = color_rgb(pal.text);
    pix.hline_1px(top, ebb, 0.9, 1);
    if r < 6.0 {
        return;
    }
    pix.dot_glow(x, y, color_rgb(pal.night_bg), r, 1.0, 0.86, false);
    pix.ring_aa(x, y, r, color_rgb(pal.muted), 1.1, 0.8, 0.83, false);
    pix.ring_aa(x, y, 0.90 * r, steel, 0.55, 0.0, 0.58, false);
    for (start, ink) in [(-FRAC_PI_2, flood), (FRAC_PI_2, ebb)] {
        let guide = |i: usize| polar(center, 0.95 * r, start + PI * i as f32 / 16.0);
        for i in 0..16 {
            pix.line_aa(guide(i), guide(i + 1), ink, 0.62, 0.0, 0.66, true);
        }
    }
    for i in 0..24 {
        let at = |f| polar(center, r * f, TAU * i as f32 / 24.0);
        pix.line_aa(at(0.81), at(0.89), steel, 0.5, 0.0, 0.73, true);
    }
    for (i, ink) in [flood, steel, ebb, steel].into_iter().enumerate() {
        let at = |f| polar(center, r * f, FRAC_PI_2 * i as f32);
        pix.line_aa(at(0.68), at(0.97), ink, 1.05, 0.6, 0.96, true);
    }
}

fn needle(pix: &mut PixelFb, top: usize, phase: Phase) {
    let pal = theme::pal();
    let (center @ (x, y), r) = clock_geometry(pix, top);
    if r < 6.0 {
        return;
    }
    let hot = color_rgb(pal.warn);
    let steel = color_rgb(pal.text);
    // Flood runs counterclockwise from LW to HW, so earlier phases have larger angles.
    let trail = |i: usize| {
        polar(
            center,
            0.84 * r,
            phase.angle + 28_f32.to_radians() * i as f32 / 3.0,
        )
    };
    for (i, alpha) in [76, 44, 18].into_iter().enumerate() {
        stage::fill_scan_tri(pix, center, trail(i), trail(i + 1), hot, alpha);
    }
    let tip = trail(0);
    let shoulder = |sign| polar(center, (r * 0.06).max(1.6), phase.angle + sign * FRAC_PI_2);
    pix.fill_tri_over(shoulder(-1.0), shoulder(1.0), tip, hot, 0.92);
    pix.line_aa(center, tip, hot, 0.73, 2.7, 0.97, true);
    pix.dot_glow(tip.0, tip.1, steel, 0.8, 1.5, 0.82, true);
    pix.ring_aa(x, y, 4.1, steel, 0.6, 0.0, 0.84, false);
    pix.pixel_blip(x, y, hot, steel, 3);
}

fn section_wire(g: &mut BrailleGrid, data: &Hydro) {
    let (w, h) = (g.width() - 1.0, g.height() - 1.0);
    let y = |v| data.axes.y(v) * h;
    let x = w * f64::from(STAFF_X);
    let obs = y(data.observed());
    let rim = contour(w as f32, h as f32, h as f32);
    let bed = |x: f64| f64::from(bed_at(&rim, x as f32)).floor();
    for &[a, b] in rim[..9].array_windows() {
        g.line(
            (a.0.into(), a.1.into()),
            (b.0.into(), b.1.into()),
            theme::TEAL,
            1,
        );
    }
    g.line((x, 0.0), (x, h), TEXT, 2);
    for i in marks(data.axes) {
        let at = y(f64::from(i) / 10.0);
        g.line(
            (x, at),
            (x + if i % 5 == 0 { 4.0 } else { 2.0 }, at),
            TEXT,
            2,
        );
    }
    let mut level = |at: f64, ink, step| {
        for u in (x.ceil() as usize..=w as usize).step_by(step) {
            if at.round() <= bed(u as f64) {
                g.dot(u as f64, at, ink, 0);
            }
        }
    };
    if data.axes.contains_zero() {
        level(y(0.0), theme::TEAL, 2);
    }
    if let Some(pred) = data.last.predicted {
        level(y(pred), AMBER, 3);
        let ink = if data.observed() < pred {
            theme::TEAL
        } else {
            AMBER
        };
        let u = (w * 0.86).round();
        let bottom = obs.max(y(pred)).min(bed(u));
        let top = obs.min(y(pred));
        if top <= bottom {
            g.line((u, top), (u, bottom), ink, 4);
        }
    }
    wire_fill(g, x, obs, &rim);
}

fn wire_fill(g: &mut BrailleGrid, x: f64, obs: f64, rim: &[Point]) {
    let w = g.width() - 1.0;
    for u in x.ceil() as usize..=w as usize {
        let floor = f64::from(bed_at(rim, u as f32)).floor();
        if obs.round() <= floor {
            g.dot(u as f64, obs, MINT, 5);
            for v in (obs.ceil() as usize + u % 2..=floor as usize).step_by(4) {
                g.dot(u as f64, v as f64, GRID, 0);
            }
        }
    }
}

fn tide_braille(
    grid: &mut BrailleGrid,
    axes: plot::Axes,
    forecast: Option<u64>,
    samples: &[CoastalSample],
) {
    let width = grid.width() - 1.0;
    let height = grid.height() - 1.0;
    grid.grid_hline(height * 0.5, GRID, 4);
    if axes.contains_zero() {
        grid.grid_hline(axes.y(0.0) * height, theme::TEAL, 3);
    }
    if let Some(cut) = forecast {
        grid.grid_vline(axes.x(cut) * width, AMBER, 3);
    }
    let mut next_dot = 0.0;
    for s in samples {
        let x = axes.x(s.time) * width;
        if let Some(v) = s.predicted
            && x >= next_dot
        {
            grid.dot(x, axes.y(v) * height, AMBER, 2);
            next_dot = x + 4.0;
        }
    }
    axes.braille(grid, observations(samples), STEP, MINT);
}

fn observations(samples: &[CoastalSample]) -> impl Iterator<Item = (u64, f64)> + '_ {
    samples.iter().filter_map(|s| Some((s.time, s.observed?)))
}

fn signature(axes: plot::Axes, forecast: Option<u64>, samples: &[CoastalSample]) -> u64 {
    let mut data = holo::Signature::new();
    for s in samples {
        data.push(s.time);
        data.push(s.observed.map_or(u64::MAX, f64::to_bits));
        data.push(s.predicted.map_or(u64::MAX, f64::to_bits));
        data.push(u64::from(s.preliminary));
    }
    holo::sig_hash(&[
        811,
        axes.start,
        axes.end,
        forecast.unwrap_or(u64::MAX),
        data.finish(),
        holo::palette_hash(theme::pal()) as u64,
    ])
}

fn draw_tides(
    pix: &mut PixelFb,
    axes: plot::Axes,
    forecast: Option<u64>,
    samples: &[CoastalSample],
) {
    let pal = theme::pal();
    let amber = color_rgb(pal.warn);
    let grid = axes.backdrop(pix);
    let (lo, hi) = range(observations(samples).map(|(_, v)| v));
    if lo.is_finite() {
        grid.peak(pix, hi);
        grid.peak(pix, lo);
    }
    if axes.contains_zero() {
        pix.hline_1px(
            grid.y(0.0).round() as usize,
            color_rgb(pal.secondary),
            0.8,
            1,
        );
    }
    if let Some(cut) = forecast {
        forecast_region(pix, grid.x(cut), amber);
    }
    for &[a, b] in samples.array_windows() {
        if b.time.saturating_sub(a.time) <= STEP {
            anomaly(pix, &grid, a, b);
        }
    }
    predicted(pix, &grid, samples, amber);
    grid.trace(
        pix,
        observations(samples),
        STEP,
        color_rgb(pal.primary),
        false,
    );
    if let Some(cut) = forecast {
        comparison_whisker(pix, &grid, cut, samples);
    }
    stage::draw_chamber_frame(pix, color_rgb(pal.edge), color_rgb(pal.secondary));
}

fn forecast_region(pix: &mut PixelFb, x: f32, amber: [u8; 3]) {
    let left = x.round() as usize;
    pix.fill_rect_over(left, 0, pix.w.saturating_sub(left), pix.h, amber, 0.06);
    pix.line_aa((x, 0.0), (x, pix.h as f32), amber, 0.65, 2.0, 0.66, true);
    let right = pix.w as f32 - 2.0;
    let arm = ((right - x) * 0.2).clamp(2.0, 12.0);
    for (y, dy) in [(2.0, arm), (pix.h as f32 - 2.0, -arm)] {
        for (u, dx) in [(x, arm), (right, -arm)] {
            pix.line_aa((u, y), (u + dx, y), amber, 0.75, 0.8, 0.86, true);
            pix.line_aa((u, y), (u, y + dy), amber, 0.75, 0.8, 0.86, true);
        }
    }
}

fn comparison_whisker(pix: &mut PixelFb, grid: &plot::Grid, cut: u64, samples: &[CoastalSample]) {
    let Some(last) = samples
        .iter()
        .rev()
        .find(|s| s.time <= cut && s.observed.is_some())
    else {
        return;
    };
    let (Some(obs), Some(pred)) = (last.observed, last.predicted) else {
        return;
    };
    let pal = theme::pal();
    let amber = color_rgb(pal.warn);
    let now = grid.x(cut);
    let x = grid.x(last.time);
    let (a, b) = (grid.y(obs), grid.y(pred));
    // Keep the ring at the observation's timestamp. Dashed leaders project
    // the pair onto NOW without extending the solid trace across missing data.
    pix.line_aa(
        (now, a),
        (now, b),
        color_rgb(pal.text),
        0.86,
        2.3,
        0.92,
        true,
    );
    for (y, ink) in [(a, color_rgb(pal.primary)), (b, amber)] {
        for u in (x.ceil() as usize..now as usize).step_by(6) {
            pix.line_aa(
                (u as f32, y),
                ((u as f32 + 3.0).min(now), y),
                ink,
                0.5,
                0.0,
                0.54,
                true,
            );
        }
        pix.line_aa((now - 4.0, y), (now + 4.0, y), ink, 0.84, 1.2, 0.96, true);
    }
    pix.ring_aa(x, b, 4.0, amber, 0.84, 1.0, 0.98, false);
}

// Split at a crossing so each translucent quad stays convex and has the right sign.
fn anomaly(pix: &mut PixelFb, grid: &plot::Grid, a: CoastalSample, b: CoastalSample) {
    let (Some(oa), Some(pa), Some(ob), Some(pb)) =
        (a.observed, a.predicted, b.observed, b.predicted)
    else {
        return;
    };
    let pal = theme::pal();
    let ink = |delta: f64| color_rgb(if delta > 0.0 { pal.warn } else { pal.secondary });
    let (da, db) = (oa - pa, ob - pb);
    let p = (grid.x(a.time), grid.y(oa));
    let q = (grid.x(b.time), grid.y(ob));
    let r = (q.0, grid.y(pb));
    let s = (p.0, grid.y(pa));
    if da * db < 0.0 {
        let t = (da / (da - db)) as f32;
        let cross = (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
        pix.fill_tri_over(p, cross, s, ink(da), 0.34);
        pix.fill_tri_over(cross, q, r, ink(db), 0.34);
    } else {
        pix.fill_quad_over([p, q, r, s], ink(da + db), 0.34);
    }
}

// Space the dots by arc length, independent of sample density and display DPI.
fn predicted(pix: &mut PixelFb, grid: &plot::Grid, samples: &[CoastalSample], amber: [u8; 3]) {
    let mut previous: Option<(u64, f32, f32)> = None;
    let mut offset = 0.0;
    for s in samples {
        let Some(level) = s.predicted else {
            previous = None;
            continue;
        };
        let (x, y) = (grid.x(s.time), grid.y(level));
        if let Some((time, px, py)) = previous
            && s.time.saturating_sub(time) <= STEP
        {
            let length = (x - px).hypot(y - py);
            while offset < length {
                let t = offset / length;
                pix.dot_glow(
                    px + t * (x - px),
                    py + t * (y - py),
                    amber,
                    1.0,
                    1.1,
                    0.96,
                    true,
                );
                offset += 5.0;
            }
            offset -= length;
        } else {
            pix.dot_glow(x, y, amber, 1.0, 1.1, 0.96, true);
            offset = 5.0;
        }
        previous = Some((s.time, x, y));
    }
}

pub(crate) fn demo(snap: &mut Snapshot) {
    const END: u64 = 1_800_000_000;
    const START: u64 = END - 86_400;
    let samples = (0..=360)
        .map(|i| {
            let wave = 0.95 + 0.7 * (i as f64 / 19.0).sin() + 0.18 * (i as f64 / 37.0).cos();
            CoastalSample {
                time: START + i * 360,
                observed: (i < 232 && !(100..=107).contains(&i))
                    .then_some(wave + 0.12 + 0.08 * (i as f64 / 43.0).sin()),
                predicted: Some(wave),
                preliminary: true,
            }
        })
        .collect();
    snap.coastal = Some(Arc::new(CoastalReport {
        station: "San Francisco".into(),
        start: START,
        end: END + 43_200,
        forecast_from: Some(END),
        samples,
    }));
}

// Shared by the three water views so both renderers use the same time and gap rules.
pub(crate) mod plot {
    use crate::{
        holo::{
            self,
            braille::BrailleGrid,
            cache, color_rgb,
            fb::{self, PixelFb},
            kitty,
        },
        scenes::SceneState,
        theme,
    };
    use ratatui::{layout::Rect, style::Color};

    pub fn utc(time: u64) -> String {
        format!("{:02}:{:02}", time / 3600 % 24, time / 60 % 60)
    }

    // Return only the rows still available for readouts and plots.
    pub fn heading(
        buf: &mut ratatui::buffer::Buffer,
        area: Rect,
        title: &str,
        status: &str,
        ink: Color,
    ) -> Rect {
        let bar = theme::row(area, 0);
        theme::fill(buf, bar, theme::BAR);
        theme::write(buf, bar, title, theme::bold(theme::MINT));
        let rows = if title.chars().count() + status.chars().count() < usize::from(area.width) {
            theme::right(buf, bar, status, theme::fg(ink));
            1
        } else {
            theme::write(buf, theme::row(area, 1), status, theme::fg(ink));
            2
        };
        Rect::new(
            area.x,
            area.y.saturating_add(rows),
            area.width,
            area.height.saturating_sub(rows),
        )
    }

    pub fn panel(
        state: &SceneState,
        area: Rect,
        sig: u64,
        draw: impl FnOnce(&mut PixelFb),
    ) -> bool {
        if state.ascii || state.reduced_color || area.width < 4 || area.height < 3 {
            return false;
        }
        if !kitty::render_panel_raw(area, sig, draw) {
            return false;
        }
        holo::register_rect(area);
        true
    }

    pub fn backdrop(pix: &mut PixelFb, tag: u16, params: u64, draw: impl FnOnce(&mut PixelFb)) {
        let key = cache::BackdropKey {
            tag,
            w: pix.w as u16,
            h: pix.h as u16,
            pal_hash: holo::palette_hash(theme::pal()),
            params,
        };
        cache::get_or_render(pix, key, false, draw);
    }
    use std::borrow::Cow;

    pub fn source(text: &str, ascii: bool) -> Cow<'_, str> {
        if ascii && !text.is_ascii() {
            return Cow::Owned(text.replace(|c: char| !c.is_ascii(), "?"));
        }
        Cow::Borrowed(text)
    }

    #[derive(Clone, Copy)]
    pub struct Axes {
        pub start: u64,
        pub end: u64,
        pub min: f64,
        pub scale: f64,
    }

    impl Axes {
        pub fn x(self, time: u64) -> f64 {
            time.saturating_sub(self.start) as f64
                / self.end.saturating_sub(self.start).max(1) as f64
        }

        pub fn y(self, value: f64) -> f64 {
            1.0 - (value - self.min) / self.scale
        }

        pub fn contains_zero(self) -> bool {
            (0.0..=1.0).contains(&self.y(0.0))
        }

        pub fn backdrop(self, pix: &mut PixelFb) -> Grid {
            let pal = theme::pal();
            fb::draw_cockpit_backdrop(pix);
            let pad = padding(pix.h.min(pix.w));
            let grid = Grid {
                axes: self,
                pad,
                width: (pix.w as f32 - 1.0 - 2.0 * pad).max(0.0),
                height: (pix.h as f32 - 1.0 - 2.0 * pad).max(0.0),
            };
            for i in 0..=4 {
                let y = pad + grid.height * i as f32 / 4.0;
                pix.hline_1px(y.round() as usize, color_rgb(pal.edge), 0.44, 3);
            }
            for i in 1..=6 {
                let time = self.start.saturating_add(i * 6 * 3600);
                if time >= self.end {
                    break;
                }
                pix.vline_1px(grid.x(time).round() as usize, color_rgb(pal.edge), 0.48, 3);
            }
            grid
        }

        pub fn braille(
            self,
            grid: &mut BrailleGrid,
            readings: impl Iterator<Item = (u64, f64)>,
            gap: u64,
            ink: Color,
        ) {
            let (w, h) = (grid.width() - 1.0, grid.height() - 1.0);
            let mut previous = None;
            for (time, value) in readings {
                let p = (self.x(time) * w, self.y(value) * h);
                if let Some((t, a)) = previous
                    && time.saturating_sub(t) <= gap
                {
                    grid.line(a, p, ink, 4);
                } else {
                    grid.dot(p.0, p.1, ink, 4);
                }
                previous = Some((time, p));
            }
        }
    }

    pub fn padding(height: usize) -> f32 {
        (height as f32 * 0.12).min(7.0)
    }

    pub struct Grid {
        axes: Axes,
        pad: f32,
        width: f32,
        height: f32,
    }

    impl Grid {
        pub fn x(&self, time: u64) -> f32 {
            self.pad + self.axes.x(time) as f32 * self.width
        }

        pub fn y(&self, value: f64) -> f32 {
            self.pad + self.axes.y(value) as f32 * self.height
        }

        pub fn peak(&self, pix: &mut PixelFb, value: f64) {
            pix.hline_1px(
                self.y(value).round() as usize,
                color_rgb(theme::pal().warn),
                0.72,
                2,
            );
        }

        pub fn trace(
            &self,
            pix: &mut PixelFb,
            readings: impl Iterator<Item = (u64, f64)>,
            gap: u64,
            ink: [u8; 3],
            nodes: bool,
        ) {
            let mut previous = None;
            for (time, value) in readings {
                let p = (self.x(time), self.y(value));
                if let Some((t, a)) = previous
                    && time.saturating_sub(t) <= gap
                {
                    pix.area_fill_grad(a, p, self.pad + self.height, ink, 0.25);
                    pix.line_aa(a, p, ink, 0.9, 2.8, 0.98, true);
                } else if !nodes {
                    pix.dot_glow(p.0, p.1, ink, 1.0, 2.0, 0.94, true);
                }
                if nodes {
                    pix.dot_glow(p.0, p.1, ink, 1.8, 4.0, 0.98, true);
                }
                previous = Some((time, p));
            }
            if let Some((_, (x, y))) = previous {
                pix.dot_glow(x, y, ink, 2.0, 7.0, 0.9, true);
                pix.ring_aa(x, y, 6.0, ink, 0.65, 1.6, 0.85, true);
                pix.pixel_blip(x, y, ink, color_rgb(theme::pal().text), 3);
            }
            pix.draw_hud_ticks(ink);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::holo::kitty;
    use std::collections::BTreeMap;

    pub fn pixels(draw: impl FnOnce(&mut PixelFb)) -> Vec<u8> {
        let mut pix = PixelFb::default();
        pix.resize_clear(289, 121);
        draw(&mut pix);
        assert_eq!(pix.rgba.len(), 289 * 121 * 4);
        assert!(
            pix.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|&[r, g, b, a]| a == 255 && r.max(g).max(b) > 150)
        );
        pix.rgba
    }

    pub fn scene(snapshots: &BTreeMap<String, Snapshot>) -> SceneState<'_> {
        SceneState {
            tick: 14,
            clock: 1_800_000_000,
            seed: 1,
            rotation: 0,
            tracking: None,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            audio: None,
            signals: None,
            probe: None,
            observer: ("San Francisco", 37.77, -122.42),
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
            accent: MINT,
            ascii: true,
            reduced_color: false,
            reactive: false,
            snapshots,
        }
    }

    pub fn frame(
        draw: fn(&mut Buffer, Rect, &SceneState),
        state: &SceneState,
        width: u16,
        height: u16,
    ) -> (String, Vec<Rect>) {
        let area = Rect::new(2, 1, width, height);
        let mut buf = Buffer::empty(area);
        let caps = kitty::GpuCaps {
            mode: kitty::GpuMode::KittyDirect,
            cell_w: 4,
            cell_h: 8,
        };
        holo::begin_frame(caps, state.ascii, state.reduced_color, false);
        draw(&mut buf, area, state);
        let text = buf
            .content
            .chunks(usize::from(width))
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        (text, holo::skip_rects(|rects| rects.to_vec()))
    }

    pub fn check_modes(
        key: &str,
        snapshot: Snapshot,
        draw: fn(&mut Buffer, Rect, &SceneState),
        panels: usize,
        label: &str,
    ) {
        let snapshots = BTreeMap::from([(key.to_owned(), snapshot)]);
        let mut state = scene(&snapshots);
        let caps = kitty::GpuCaps {
            mode: kitty::GpuMode::KittyShm,
            cell_w: 4,
            cell_h: 8,
        };
        for (w, h) in [
            (0, 0),
            (1, 1),
            (24, 9),
            (44, 18),
            (48, 10),
            (70, 8),
            (90, 20),
            (160, 50),
        ] {
            let area = Rect::new(3, 2, w, h);
            let mut buf = Buffer::empty(area);
            holo::begin_frame(caps, false, false, false);
            draw(&mut buf, area, &state);
            assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
            holo::skip_rects(|rects| assert!(rects.is_empty()));
            if w >= 90 {
                let text: String = buf.content.iter().map(|c| c.symbol()).collect();
                assert!(text.contains(label), "{text}");
            }
        }
        let area = Rect::new(2, 1, 90, 20);
        state.ascii = false;
        for reduced in [true, false] {
            state.reduced_color = reduced;
            let mut buf = Buffer::empty(area);
            holo::begin_frame(caps, false, false, false);
            draw(&mut buf, area, &state);
            holo::skip_rects(|rects| assert_eq!(rects.len(), if reduced { 0 } else { panels }));
            let has_braille = buf.content.iter().any(|c| {
                c.symbol()
                    .chars()
                    .any(|ch| ('\u{2800}'..='\u{28FF}').contains(&ch))
            });
            assert_eq!(has_braille, reduced);
        }
        holo::begin_frame(Default::default(), false, false, false);
    }

    #[test]
    fn tides_render_measured_and_forecast_layers() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = snap.coastal.as_deref().unwrap();
        let axes = plot::Axes {
            start: report.start,
            end: report.end,
            min: -0.2,
            scale: 2.5,
        };
        let render = |cut| pixels(|pix| draw_tides(pix, axes, cut, &report.samples));
        let forecast = render(report.forecast_from);
        assert!(forecast != render(None));
        let mut changed = report.samples.clone();
        changed[50].observed = Some(-0.1);
        assert_ne!(
            signature(axes, None, &report.samples),
            signature(axes, None, &changed)
        );
        assert!(forecast != pixels(|pix| draw_tides(pix, axes, report.forecast_from, &changed)));
    }

    #[test]
    fn phase_requires_adjacent_predictions() {
        let mut a = CoastalSample {
            time: 0,
            observed: None,
            predicted: Some(0.5),
            preliminary: false,
        };
        let mut b = CoastalSample {
            time: STEP,
            predicted: Some(0.6),
            ..a
        };
        let flood = Phase::at_end(&[a, b]).unwrap();
        assert_eq!(flood.label(), "FLOOD");
        assert!(flood.angle.cos() > 0.0);
        a.predicted = Some(0.7);
        let ebb = Phase::at_end(&[a, b]).unwrap();
        assert_eq!(ebb.label(), "EBB");
        assert!(ebb.angle.cos() < 0.0);
        a.predicted = b.predicted;
        assert_eq!(Phase::at_end(&[a, b]).unwrap().label(), "SLACK");
        b.time = STEP * 2;
        assert!(Phase::at_end(&[a, b]).is_none());
        b.time = STEP;
        b.predicted = None;
        assert!(Phase::at_end(&[a, b]).is_none());
    }

    #[test]
    fn cutaway_and_scope_share_elevations() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = snap.coastal.as_deref().unwrap();
        let data = Hydro::new(report, 52).unwrap();
        assert!(data.forecast.is_some());
        assert!(Hydro::new(report, 51).unwrap().forecast.is_none());
        let hero = |tick| pixels(|pix| cutaway(pix, &data, 87, tick));
        assert!(hero(0) == hero(CYCLE));
        assert!(hero(0) != hero(21));
        let mut pix = PixelFb::default();
        pix.resize_clear(289, 87);
        let scope = data.axes.backdrop(&mut pix);
        for v in [0.0, data.observed(), data.last.predicted.unwrap()] {
            assert_eq!(scope.y(v), elevation(data.axes, 87, v));
        }
    }

    fn coastal() -> BTreeMap<String, Snapshot> {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        BTreeMap::from([("coastal".into(), snap)])
    }

    #[test]
    fn wide_phase_cards_scope_and_four_observations() {
        let snapshots = coastal();
        let report = snapshots["coastal"].coastal.as_ref().unwrap();
        let mut state = scene(&snapshots);
        state.ascii = false;
        for (w, h) in [(96, 24), (160, 50)] {
            let (text, panels) = frame(render, &state, w, h);
            assert_eq!(panels.len(), 2);
            assert!(panels[0].height > panels[1].height);
            let data = Hydro::new(report, w).unwrap();
            for label in [
                "TIDAL PHASE",
                data.phase.unwrap().label(),
                "OBS ",
                "TIDE ",
                "DELTA ",
                "RATE ",
                "NEXT ",
                "PEAK SURGE",
                "+12h",
            ] {
                assert!(text.contains(label), "{label} at {w}x{h}");
            }
            let legend = text.lines().nth(3).unwrap();
            assert_eq!(
                legend.find("OBS solid / TIDE dotted"),
                Some(usize::from(panels[0].width))
            );
            assert_eq!(text.matches("preliminary").count(), 4);
        }
    }

    #[test]
    fn phase_countdown_and_signed_range_use_paired_history() {
        let snapshots = coastal();
        let mut state = scene(&snapshots);
        for ascii in [true, false] {
            state.ascii = ascii;
            let (text, _) = frame(render, &state, 160, 50);
            // Last observation trails the forecast seam by 54 minutes.
            for label in [
                "NEXT HW 10:42Z",
                "IN 3h36m",
                "HW 12h / LW 6h",
                "24H SURGE RESIDUAL RANGE METER",
            ] {
                assert!(text.contains(label), "{label}");
            }
            let bar = text.lines().find(|s| s.contains("MIN +0.04 m")).unwrap();
            assert!(bar.contains("MAX +0.20 m"));
            assert_eq!(bar.chars().nth(107), Some('0'));
            let glyph = if ascii { '=' } else { '⣿' };
            assert!(bar.chars().skip(108).any(|c| c == glyph));
            assert!(!bar.chars().take(107).any(|c| c == glyph));
            assert_eq!(text.is_ascii(), ascii);
        }
    }

    #[test]
    fn stale_and_failed_frames_freeze_while_demo_and_fresh_animate() {
        for (age, failed, demo, animates) in [
            (1080, false, false, true),
            (1081, false, false, false),
            (60, true, false, false),
            (3600, false, true, true),
        ] {
            let mut snapshots = coastal();
            let snap = snapshots.get_mut("coastal").unwrap();
            snap.error = failed.then(|| "timeout".to_owned());
            let last = Hydro::new(snap.coastal.as_ref().unwrap(), 52)
                .unwrap()
                .last
                .time;
            let mut state = scene(&snapshots);
            state.clock = last + age;
            state.demo = demo;
            state.ascii = false;
            frame(render, &state, 52, 21);
            kitty::flush_pending(&mut std::io::sink()).unwrap();
            state.tick += 23;
            frame(render, &state, 52, 21);
            assert_eq!(kitty::has_pending_work(), animates, "age {age}");
        }
    }

    #[test]
    fn narrow_live_chart_keeps_status_and_reuses_static_slot() {
        let mut snapshots = coastal();
        snapshots.get_mut("coastal").unwrap().error = Some("timeout".into());
        let mut state = scene(&snapshots);
        state.demo = false;
        state.ascii = false;
        for (w, h) in [(38, 13), (48, 10), (40, 14), (44, 18), (45, 20)] {
            let (text, panels) = frame(render, &state, w, h);
            assert_eq!(panels.len(), 1);
            assert!(!text.contains("FORECAST"));
            assert!(text.contains("24h ago"));
            assert!(
                text.lines()
                    .nth(1)
                    .unwrap()
                    .starts_with("NOAA refresh failed / 54 min old")
            );
            assert!(text.lines().nth(2).unwrap().starts_with("OBS "));
        }
        kitty::flush_pending(&mut std::io::sink()).unwrap();
        state.tick += 23;
        frame(render, &state, 45, 20);
        assert!(!kitty::has_pending_work(), "static chart signature changed");
        state.ascii = true;
        let (text, _) = frame(render, &state, 25, 8);
        assert!(text.contains("24h ago"));
        assert!(
            text.lines()
                .nth(5)
                .unwrap()
                .chars()
                .skip(7)
                .any(|c| c != ' ')
        );
    }

    #[test]
    fn next_turn_requires_an_adjacent_forecast_reversal() {
        let mut report = CoastalReport {
            end: 3 * STEP,
            forecast_from: Some(STEP),
            samples: [0.0, 1.0, 2.0, 1.5]
                .into_iter()
                .enumerate()
                .map(|(i, level)| CoastalSample {
                    time: i as u64 * STEP,
                    observed: (i <= 1).then_some(level),
                    predicted: Some(level),
                    preliminary: false,
                })
                .collect(),
            ..Default::default()
        };
        let turn = |report: &CoastalReport, width| Hydro::new(report, width).unwrap().next_turn();
        assert_eq!(turn(&report, 51), None);
        assert_eq!(turn(&report, 52), Some(("HW", 2 * STEP)));
        report.samples[2].predicted = Some(0.5);
        assert_eq!(turn(&report, 52), Some(("LW", 2 * STEP)));
        report.samples[3].time += STEP;
        assert_eq!(turn(&report, 52), None);
        report.samples[0].observed = Some(f64::INFINITY);
        assert!(Hydro::new(&report, 52).is_none());
    }

    #[test]
    fn staff_caps_outliers_and_prioritizes_datum() {
        let mut axes = plot::Axes {
            start: 0,
            end: STEP,
            min: -1.0,
            scale: 2.0,
        };
        assert_eq!(marks(axes).count(), 21);
        axes.min = -1e12;
        axes.scale = 2e12;
        assert!(marks(axes).count() <= 41);
        let area = Rect::new(0, 0, 32, 1);
        let mut buf = Buffer::empty(area);
        staff_labels(&mut buf, area, axes, true);
        let label: String = buf.content.iter().map(|cell| cell.symbol()).collect();
        assert_eq!(label.trim(), "MLLW 0.0m");
    }

    #[test]
    fn water_attenuates_smoothly_and_only_shallow_shafts_drift() {
        let draw = |phase| {
            let mut pix = PixelFb::default();
            pix.resize_clear(289, 121);
            basin(&mut pix, 12, phase);
            pix.rgba
        };
        let still = draw(0.0);
        let moving = draw(0.25);
        let deep = 60 * 289 * 4;
        assert!(still[..deep] != moving[..deep]);
        assert!(still[deep..] == moving[deep..]);
        let cells = still.as_chunks::<4>().0;
        let light = |y: usize| {
            let [r, g, b, _] = cells[y * 289 + 285];
            u32::from(r) + u32::from(g) + u32::from(b)
        };
        let levels = [12, 32, 52, 72, 92, 112].map(light);
        assert!(levels.array_windows().all(|[a, b]| a > b), "{levels:?}");
        assert!(levels[0] - levels[1] > levels[3] - levels[4]);
        assert!((13..113).all(|y| light(y).abs_diff(light(y - 1)) < 12));
    }

    #[test]
    fn water_stays_inside_the_staff_and_seabed() {
        let mut pix = PixelFb::default();
        pix.resize_clear(289, 121);
        let height = 87;
        pix.h = height;
        basin(&mut pix, 12, 0.0);
        let cells = pix.rgba.as_chunks::<4>().0;
        let wet = |x: usize, y: usize| cells[y * pix.w + x] != [0; 4];
        assert!((110..280).any(|x| wet(x, 40)));
        for y in 0..121 {
            for x in 0..pix.w {
                if wet(x, y) {
                    assert!(x >= 105 && (12..height).contains(&y));
                    let rim = contour(pix.w as f32, height as f32, 0.0);
                    let &[a, b] = rim[..9]
                        .array_windows()
                        .find(|[_, b]| b.0 >= x as f32)
                        .unwrap();
                    let bed = a.1 + (b.1 - a.1) * (x as f32 - a.0) / (b.0 - a.0);
                    assert!(y as f32 + 0.5 <= bed + 0.001);
                }
            }
        }
    }

    #[test]
    fn zero_crossing_tides_leave_the_wall_and_dial_unchanged() {
        let report = CoastalReport {
            end: 2 * STEP,
            samples: [-0.4, 1.2, -0.3]
                .into_iter()
                .enumerate()
                .map(|(i, level)| CoastalSample {
                    time: i as u64 * STEP,
                    observed: Some(if i == 2 { 0.6 } else { level }),
                    predicted: Some(level),
                    preliminary: false,
                })
                .collect(),
            ..Default::default()
        };
        let data = Hydro::new(&report, 96).unwrap();
        let height = 87;
        let actual = pixels(|pix| cutaway(pix, &data, height, 7));
        let reference = |wall| {
            pixels(|pix| {
                fb::draw_cockpit_backdrop(pix);
                if wall {
                    seawall(pix, height);
                }
                let pal = theme::pal();
                stage::draw_chamber_frame(pix, color_rgb(pal.edge), color_rgb(pal.secondary));
                clock_face(pix, height);
                if wall {
                    staff(pix, data.axes, height);
                }
                needle(pix, height, data.phase.unwrap());
            })
        };
        let dry = reference(true);
        let dial = reference(false);
        let stride = 289 * 4;
        let left = (289.0 * STAFF_X).ceil() as usize * 4;
        for y in 0..height {
            let wall = y * stride..y * stride + left;
            assert_eq!(actual[wall.clone()], dry[wall], "wall row {y}");
        }
        assert_eq!(actual[height * stride..], dial[height * stride..]);
        // The predicted line passes below the shallow part of the seabed.
        let bed = elevation(data.axes, height, -0.3) as usize * stride + 130 * 4;
        assert_eq!(actual[bed..bed + 4], dry[bed..bed + 4]);
        for v in [0.0, -0.3] {
            let row = elevation(data.axes, height, v) as usize * stride;
            let water = row + 175 * 4..row + 225 * 4;
            assert_ne!(actual[water.clone()], dry[water]);
        }
    }

    #[test]
    fn surge_changes_the_basin_but_not_the_wall_or_dial() {
        let snapshots = coastal();
        let report = snapshots["coastal"].coastal.as_ref().unwrap();
        let mut data = Hydro::new(report, 96).unwrap();
        data.last.predicted = Some(1.0);
        let mut draw = |v| {
            data.last.observed = Some(v);
            pixels(|pix| cutaway(pix, &data, 87, 7))
        };
        let positive = draw(1.4);
        let negative = draw(0.6);
        let stride = 289 * 4;
        for y in 0..87 {
            let wall = y * stride..y * stride + 95 * 4;
            assert_eq!(positive[wall.clone()], negative[wall]);
        }
        assert!(positive[87 * stride..] == negative[87 * stride..]);
        let column = 39 * stride + 244 * 4..39 * stride + 254 * 4;
        assert_ne!(positive[column.clone()], negative[column]);
    }

    #[test]
    fn coastal_ascii_tiny_and_gpu() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        check_modes("coastal", snap, render, 2, "PEAK SURGE");
    }
}
