//! Offshore buoy observations, not forecasts.
use crate::{
    config::{WAVE_DEFAULT_STATION, Widget},
    holo::braille::with_braille,
    model::{Snapshot, WaveReport, WaveSample},
    scenes::SceneState,
    theme::{AMBER, BAR, GRID, MINT, MUTED, TEXT, bold, fg, fill, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::sync::Arc;

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let snap = state.snapshots.get("wave");
    let Some(report) = snap.and_then(|s| s.wave.as_deref()) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for NOAA buoy");
        write(buf, row(area, 0), note, fg(MUTED));
        return;
    };
    let name = if report.station == WAVE_DEFAULT_STATION && area.width >= 38 {
        " / SAN FRANCISCO"
    } else {
        ""
    };
    let source = if state.demo { "DEMO" } else { "NOAA NDBC" };
    write(
        buf,
        row(area, 0),
        &format!("{source} / {}{name}", report.station),
        bold(MINT),
    );
    let Some(latest) = report.hours.iter().flatten().next_back() else {
        return;
    };
    write(
        buf,
        row(area, 1),
        &format!("WAVE HEIGHT {:.1} m", latest.meters),
        bold(TEXT),
    );
    let period = latest
        .dom_period
        .map_or_else(|| "unreported".into(), |sec| format!("{sec:.0}s"));
    let from = latest
        .from_deg
        .map_or_else(|| "--".into(), |deg| format!("{deg:03} degT"));
    write(
        buf,
        row(area, 2),
        &format!("PERIOD {period}  FROM {from}"),
        fg(TEXT),
    );
    let age = state.clock.saturating_sub(latest.time) / 60;
    let min = latest.time / 60;
    let cached = snap.is_some_and(|s| s.error.is_some());
    let status = if state.demo {
        "Simulated observations".into()
    } else {
        let state = if cached {
            "CACHED / "
        } else if age >= 90 {
            "OLD / "
        } else {
            ""
        };
        format!(
            "{state}{:02}:{:02}Z / {age} min old",
            min / 60 % 24,
            min % 60
        )
    };
    write(
        buf,
        row(area, 3),
        &status,
        fg(if !state.demo && (age >= 90 || cached) {
            AMBER
        } else {
            MUTED
        }),
    );
    if area.width < 24 || area.height < 9 {
        return;
    }
    let header = row(area, 4);
    fill(buf, header, BAR);
    write(buf, header, "SIGNIFICANT HEIGHT / m", bold(MINT));
    if area.width >= 50 {
        right(buf, header, "OBSERVED / NOT A FORECAST", fg(MUTED));
    }
    let peak = report
        .hours
        .iter()
        .flatten()
        .map(|s| s.meters)
        .fold(0.5f32, f32::max);
    let peak = f64::from((peak * 2.0).ceil() / 2.0);
    let label = |y| Rect {
        width: 5,
        ..row(area, y)
    };
    write(buf, label(5), &format!("{peak:.1}"), fg(MUTED));
    write(buf, label(area.height - 2), "0", fg(MUTED));
    let chart = Rect::new(area.x + 5, area.y + 5, area.width - 5, area.height - 6);
    with_braille(chart, buf, state.ascii, state.reduced_color, |g| {
        let (w, h) = (g.width() - 1.0, g.height() - 1.0);
        g.grid_hline(h / 2.0, GRID, 1);
        let mut previous = None;
        for (i, sample) in report.hours.iter().enumerate() {
            let Some(sample) = sample else {
                previous = None;
                continue;
            };
            let xy = (
                i as f64 / 23.0 * w,
                (1.0 - f64::from(sample.meters) / peak) * h,
            );
            if let Some(prev) = previous {
                g.line(prev, xy, MINT, 3);
            } else {
                g.dot(xy.0, xy.1, MINT, 3);
            }
            previous = Some(xy);
        }
    });
    let axis = row(area, area.height - 1);
    write(buf, axis, "23h before poll", fg(MUTED));
    right(buf, axis, "Last poll", fg(MUTED));
}

pub(crate) fn demo(snap: &mut Snapshot, widget: &Widget) {
    const END: u64 = 1_791_072_000;
    let hours = std::array::from_fn(|i| {
        if matches!(i, 8 | 9) {
            return None;
        }
        let x = i as f32 / 23.0;
        Some(WaveSample {
            time: END - (23 - i as u64) * 3600,
            meters: 0.9 + (x * 4.3).sin().abs() * 1.5 + x * 0.5,
            dom_period: Some(13.0),
            from_deg: Some(282),
        })
    });
    snap.lines.push("Simulated wave observations".into());
    snap.wave = Some(Arc::new(WaveReport {
        station: widget
            .wave_station
            .as_deref()
            .map(str::trim)
            .unwrap_or(WAVE_DEFAULT_STATION)
            .into(),
        hours,
    }));
}
