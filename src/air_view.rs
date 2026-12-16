//! Air Quality: modeled urban pollution from CAMS ENSEMBLE / Open-Meteo.
use crate::{
    config::City,
    holo::braille::with_braille,
    model::{AirCity, AirSample, Snapshot},
    scenes::SceneState,
    theme::{AMBER, BAR, GRID, MINT, MUTED, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::sync::Arc;

const HOUR: u64 = 3600;

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let snap = state.snapshots.get("air");
    write(
        buf,
        row(area, 0),
        if state.demo {
            "DEMO / MODELED AIR"
        } else {
            "CAMS ENSEMBLE / OPEN-METEO"
        },
        bold(MINT),
    );
    let Some((snap, cities)) = snap.and_then(|s| Some((s, s.air.as_deref()?))) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for air quality model");
        write(buf, row(area, 1), note, fg(MUTED));
        return;
    };
    let failed = snap.error.is_some();
    let caption = if failed {
        "Cached model / refresh failed"
    } else if state.ascii {
        "US AQI / particles in ug/m3"
    } else {
        "US AQI / particles in µg/m³"
    };
    write(
        buf,
        row(area, 1),
        caption,
        fg(if failed { AMBER } else { MUTED }),
    );
    for (i, city) in cities.iter().take(3).enumerate() {
        reading(
            buf,
            row(area, i as u16 + 2),
            city,
            state.clock,
            state.demo,
            failed,
        );
    }
    let start_row = cities.len().min(3) as u16 + 3;
    if area.height < start_row + 4 || area.width < 30 {
        return;
    }
    let start = state.clock / HOUR * HOUR;
    let end = start.saturating_add(24 * HOUR);
    if let Some(city) = cities.iter().find(|c| {
        c.hourly
            .iter()
            .any(|p| (start..end).contains(&p.time) && p.us_aqi.is_some())
    }) {
        let chart_area = Rect::new(
            area.x,
            area.y + start_row,
            area.width,
            area.height - start_row,
        );
        forecast(buf, chart_area, state, city, start, end);
    }
}

fn reading(buf: &mut Buffer, r: Rect, city: &AirCity, clock: u64, demo: bool, failed: bool) {
    let wide = r.width >= 55;
    let label_width = r.width.min(if wide { 16 } else { 11 });
    crate::theme::ellipsize(
        buf,
        Rect {
            width: label_width,
            ..r
        },
        &city.name,
        fg(TEXT),
    );
    if r.width <= label_width {
        return;
    }
    let Some(current) = city.current else {
        write(
            buf,
            Rect::new(
                r.x + label_width + 1,
                r.y,
                r.width.saturating_sub(label_width + 1),
                r.height,
            ),
            "unavailable",
            fg(MUTED),
        );
        return;
    };
    let stale = !demo && (failed || clock.saturating_sub(current.time) > 2 * HOUR);
    let us = current
        .us_aqi
        .map_or_else(|| "--".into(), |n| n.to_string());
    let pm25 = current
        .pm25
        .map_or_else(|| "--".into(), |n| format!("{n:.1}"));
    let suffix = if wide {
        current
            .pm10
            .map_or_else(|| " / PM10 --".into(), |n| format!(" / PM10 {n:.1}"))
    } else {
        String::new()
    };
    let prefix = if stale { "* " } else { "" };
    let span = Rect::new(
        r.x + label_width + 1,
        r.y,
        r.width.saturating_sub(label_width + 1),
        r.height,
    );
    write(
        buf,
        span,
        &format!("{prefix}AQI {us} / PM2.5 {pm25}{suffix}"),
        fg(if stale { AMBER } else { MINT }),
    );
    if wide && stale && r.width >= 65 {
        right(buf, r, "stale", fg(AMBER));
    }
}

fn forecast(buf: &mut Buffer, r: Rect, state: &SceneState, city: &AirCity, start: u64, end: u64) {
    let rows: &[AirSample] = &city.hourly;
    let peak = rows
        .iter()
        .filter(|p| (start..end).contains(&p.time))
        .filter_map(|p| p.us_aqi)
        .max()
        .unwrap_or(0);
    let scale = peak.div_ceil(50).saturating_mul(50).max(50);
    crate::theme::fill(buf, row(r, 0), BAR);
    crate::theme::ellipsize(
        buf,
        row(r, 0),
        &format!("US AQI FORECAST / {}", city.name),
        bold(MINT),
    );
    let inset = 6;
    write(buf, row(r, 1), &format!("{scale}"), fg(MUTED));
    write(buf, row(r, r.height - 2), "0", fg(MUTED));
    let axis = row(r, r.height - 1);
    write(buf, axis, "Current hour (UTC)", fg(MUTED));
    right(buf, axis, "+24h", fg(MUTED));
    let plot = Rect::new(r.x + inset, r.y + 1, r.width - inset, r.height - 2);
    with_braille(plot, buf, state.ascii, state.reduced_color, |g| {
        let w = g.width() - 1.0;
        let h = g.height() - 1.0;
        g.grid_hline(h / 2.0, GRID, 4);
        let mut previous = None;
        for p in rows.iter().filter(|p| (start..end).contains(&p.time)) {
            let Some(v) = p.us_aqi else {
                previous = None;
                continue;
            };
            let x = (p.time - start) as f64 * w / (end - start) as f64;
            let y = h * (1.0 - f64::from(v) / f64::from(scale));
            if let Some((time, pt)) = previous
                && p.time == time + HOUR
            {
                g.line(pt, (x, y), MINT, 4);
            } else {
                g.dot(x, y, MINT, 4);
            }
            previous = Some((p.time, (x, y)));
        }
    });
}

pub(crate) fn demo(snap: &mut Snapshot, cities: &[City]) {
    let t = 1_791_072_000 / HOUR * HOUR;
    let air: Vec<_> = cities
        .iter()
        .take(3)
        .enumerate()
        .map(|(i, c)| {
            let current = AirSample {
                time: t,
                us_aqi: Some(44 + i as u16 * 21),
                pm25: Some(9.0 + i as f64 * 4.0),
                pm10: Some(14.0 + i as f64 * 10.0),
            };
            let hourly = (0..48)
                .map(|h| {
                    let curve =
                        14.0 * (h as f64 * 0.37 + i as f64).sin() + 8.0 * (h as f64 / 5.0).cos();
                    AirSample {
                        time: t + h * HOUR,
                        us_aqi: (h != 9).then_some((45.0 + i as f64 * 20.0 + curve) as u16),
                        ..current
                    }
                })
                .collect();
            AirCity {
                name: c.name.clone(),
                current: Some(current),
                hourly,
            }
        })
        .collect();
    if !air.is_empty() {
        snap.lines.push(format!("{} model locations", air.len()));
        snap.air = Some(Arc::new(air));
    }
}
