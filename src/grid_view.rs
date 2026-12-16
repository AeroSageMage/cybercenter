//! Grid Pulse: half-hour national intensity and generation mix from NESO.
use crate::{
    holo::braille::with_braille,
    model::{GridFuel, GridMix, GridPeriod, GridReport, Snapshot},
    providers::GRID_PERIOD,
    scenes::SceneState,
    theme::{AMBER, BAR, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::sync::Arc;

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
    if snapshot.error.is_some() {
        write(buf, row(area, 3), "Cached data / refresh failed", fg(AMBER));
    } else if report.mix_cached {
        write(buf, row(area, 3), "Cached generation mix", fg(AMBER));
    }
    if area.height < 7 || area.width < 22 {
        return;
    }
    let content = Rect::new(area.x, area.y + 4, area.width, area.height - 4);
    if content.width >= 62 && content.height >= 6 {
        let left = (content.width * 2 / 5).max(25);
        mix_view(
            buf,
            Rect {
                width: left - 1,
                ..content
            },
            report.mix.as_ref(),
            clock,
            state.ascii,
        );
        chart(
            buf,
            Rect::new(
                content.x + left,
                content.y,
                content.width - left,
                content.height,
            ),
            state,
            &report.periods,
            clock,
        );
    } else {
        let mix_height = if content.height >= 10 {
            content.height / 2
        } else {
            content.height
        };
        mix_view(
            buf,
            Rect {
                height: mix_height,
                ..content
            },
            report.mix.as_ref(),
            clock,
            state.ascii,
        );
        if content.height > mix_height {
            chart(
                buf,
                Rect::new(
                    content.x,
                    content.y + mix_height,
                    content.width,
                    content.height - mix_height,
                ),
                state,
                &report.periods,
                clock,
            );
        }
    }
}

fn intensity_is_stale(snap: &Snapshot, report: &GridReport, clock: u64, demo: bool) -> bool {
    !demo
        && !report.periods.is_empty()
        && (snap.error.is_some()
            || report.intensity_cached
            || clock.saturating_sub(report.intensity_fetched.unwrap_or(snap.fetched)) > 3600)
}

fn window_label(report: &GridReport, clock: u64, stale: bool) -> String {
    if stale {
        return "Forecast stale / low window hidden".into();
    }
    let earliest_start = clock.div_ceil(GRID_PERIOD) * GRID_PERIOD;
    lowest_window(&report.periods, earliest_start).map_or_else(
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

fn mix_view(buf: &mut Buffer, area: Rect, mix: Option<&GridMix>, now: u64, ascii: bool) {
    crate::theme::fill(buf, row(area, 0), BAR);
    write(buf, row(area, 0), "GENERATION MIX", bold(TEAL));
    let Some(mix) = mix else {
        write(buf, row(area, 1), "No generation data", fg(MUTED));
        return;
    };
    let age = now.saturating_sub(mix.start) / 60;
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
    let bar_width = usize::from(area.width.saturating_sub(17).min(32));
    for (i, fuel) in mix
        .fuels
        .iter()
        .take(area.height.saturating_sub(2) as usize)
        .enumerate()
    {
        let y = row(area, i as u16 + 2);
        let label: String = fuel.name.chars().take(9).collect();
        write(
            buf,
            y,
            &format!("{label:<9} {:>5.1}%", fuel.percent),
            fg(TEXT),
        );
        let filled = (f64::from(bar_width as u16) * fuel.percent / 100.0).round() as usize;
        if filled > 0 {
            let offset = u16::try_from(filled).unwrap_or(0);
            write(
                buf,
                Rect::new(y.x + 17, y.y, offset, 1),
                &if ascii { "=" } else { "█" }.repeat(filled),
                fg(MINT),
            );
        }
    }
}

fn chart(buf: &mut Buffer, area: Rect, state: &SceneState, rows: &[GridPeriod], now: u64) {
    crate::theme::fill(buf, row(area, 0), BAR);
    write(buf, row(area, 0), "CARBON FORECAST / 48h", bold(TEAL));
    let start = now / GRID_PERIOD * GRID_PERIOD;
    let horizon = 48 * 3600;
    let peak = rows
        .iter()
        .filter(|p| p.start >= start)
        .filter_map(|p| p.forecast)
        .max();
    let Some(peak) = peak else {
        write(buf, row(area, 1), "No forecast", fg(MUTED));
        return;
    };
    let units = peak.div_ceil(50).max(1) * 50;
    if area.height < 4 {
        return;
    }
    let body = Rect::new(
        area.x + 4,
        area.y + 1,
        area.width.saturating_sub(4),
        area.height - 2,
    );
    write(buf, row(area, 1), &format!("{units}"), fg(MUTED));
    write(buf, row(area, area.height - 2), "0", fg(MUTED));
    let axis = row(area, area.height - 1);
    write(buf, axis, "NOW", fg(MUTED));
    right(buf, axis, "+48h", fg(MUTED));
    with_braille(body, buf, state.ascii, state.reduced_color, |grid| {
        let w = grid.width() - 1.0;
        let h = grid.height() - 1.0;
        grid.grid_hline(h * 0.5, GRID, 4);
        let mut prev = None;
        for p in rows
            .iter()
            .filter(|p| p.start >= start && p.start < start.saturating_add(horizon))
        {
            let Some(v) = p.forecast else {
                prev = None;
                continue;
            };
            let x = p.start.saturating_sub(start) as f64 * w / horizon as f64;
            let y = h * (1.0 - f64::from(v) / f64::from(units));
            if let Some((t, a)) = prev
                && p.start == t + GRID_PERIOD
            {
                grid.line(a, (x, y), MINT, 4);
            } else {
                grid.dot(x, y, MINT, 4);
            }
            prev = Some((p.start, (x, y)));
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
mod tests {
    use super::*;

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
