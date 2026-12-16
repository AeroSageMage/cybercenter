//! Coastal Signal: UTC-aligned observed and predicted water levels.
use crate::{
    holo::braille::{BrailleGrid, with_braille},
    model::{CoastalReport, CoastalSample, Snapshot},
    scenes::SceneState,
    theme::{AMBER, GRID, MINT, MUTED, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::sync::Arc;

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let snap = state.snapshots.get("coastal");
    let Some((snap, report)) = snap.and_then(|s| Some((s, s.coastal.as_deref()?))) else {
        let message = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for NOAA CO-OPS");
        write(buf, row(area, 0), message, fg(MUTED));
        return;
    };
    let cutoff = report.forecast_from.unwrap_or(report.end);
    let history_len = report.samples.partition_point(|s| s.time <= cutoff);
    let Some(last) = report.samples[..history_len]
        .iter()
        .rev()
        .find(|s| s.observed.is_some())
    else {
        return;
    };
    let observed = last.observed.unwrap_or_default();
    let title = format!(
        "{} / {}",
        report.station,
        if state.demo { "DEMO" } else { "NOAA" }
    );
    write(buf, row(area, 0), &title, bold(MINT));
    let level = format!("OBS {observed:.2} m MLLW");
    let comparison = last.predicted.map_or_else(
        || "TIDE unavailable".into(),
        |p| format!("TIDE {p:.2} m  DELTA {:+.2} m", observed - p),
    );
    write(buf, row(area, 1), &level, fg(TEXT));
    write(buf, row(area, 2), &comparison, fg(TEXT));
    let age = state.clock.saturating_sub(last.time) / 60;
    let status = if state.demo {
        "Simulated data".to_owned()
    } else if snap.error.is_some() {
        format!("NOAA refresh failed / {age} min old")
    } else if age > 18 {
        format!("STALE / {age} min old")
    } else {
        format!(
            "{age} min old{}",
            if last.preliminary {
                " / preliminary"
            } else {
                ""
            }
        )
    };
    write(
        buf,
        row(area, 3),
        &status,
        fg(if age > 18 && !state.demo {
            AMBER
        } else {
            MUTED
        }),
    );
    if area.width < 25 || area.height < 8 {
        return;
    }
    // On a narrow tile keep all the horizontal room for the observed history.
    let forecast = report.forecast_from.filter(|_| area.width >= 52);
    let (end, samples) = if forecast.is_some() {
        (report.end, report.samples.as_slice())
    } else {
        (cutoff, &report.samples[..history_len])
    };
    let legend = row(area, 4);
    write(buf, legend, "OBS solid / TIDE dotted", fg(MUTED));
    if forecast.is_some() {
        right(buf, legend, "FORECAST >", bold(AMBER));
    }
    let bounds = Rect::new(area.x, area.y + 5, area.width, area.height - 6);
    chart(buf, bounds, state, report.start, end, forecast, samples);
    let axis = row(area, area.height - 1);
    write(buf, axis, "24h ago", fg(MUTED));
    if let Some(cut) = forecast {
        let minutes = end.saturating_sub(cut) / 60;
        let label = if minutes.is_multiple_of(60) {
            format!("+{}h", minutes / 60)
        } else {
            format!("+{}h{:02}m", minutes / 60, minutes % 60)
        };
        right(buf, axis, &label, fg(AMBER));
    } else {
        right(buf, axis, "Window end", fg(MUTED));
    }
}

fn chart(
    buf: &mut Buffer,
    area: Rect,
    state: &SceneState,
    start: u64,
    end: u64,
    forecast: Option<u64>,
    samples: &[CoastalSample],
) {
    let (min, max) = samples
        .iter()
        .flat_map(|s| [s.observed, s.predicted])
        .flatten()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
    if !min.is_finite() || !max.is_finite() {
        return;
    }
    let scale = (max - min).max(0.25);
    let span = end.saturating_sub(start).max(1) as f64;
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
    let graph = Rect::new(
        area.x + label_width,
        area.y,
        area.width - label_width,
        area.height,
    );
    with_braille(graph, buf, state.ascii, state.reduced_color, |grid| {
        let width = grid.width() - 1.0;
        let height = grid.height() - 1.0;
        grid.grid_hline(height * 0.5, GRID, 4);
        let x_at = |time: u64| (time.saturating_sub(start) as f64 / span) * width;
        if let Some(cut) = forecast {
            grid.grid_vline(x_at(cut), MUTED, 3);
        }
        let xy = |time: u64, level: f64| (x_at(time), (1.0 - (level - min) / scale) * height);
        traces(grid, samples, xy);
    });
}

fn traces(grid: &mut BrailleGrid, samples: &[CoastalSample], xy: impl Fn(u64, f64) -> (f64, f64)) {
    let mut prev = None;
    let mut next_dot = 0.0;
    for s in samples {
        if let Some(v) = s.predicted {
            let (x, y) = xy(s.time, v);
            if x >= next_dot {
                grid.dot(x, y, AMBER, 2);
                next_dot = x + 4.0;
            }
        }
        let next = s.observed.map(|v| xy(s.time, v));
        match (prev, next) {
            (Some(a), Some(b)) => grid.line(a, b, MINT, 4),
            (None, Some((x, y))) => grid.dot(x, y, MINT, 4),
            _ => {}
        }
        prev = next;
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
