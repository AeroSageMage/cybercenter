//! Air Quality: modeled urban pollution from CAMS ENSEMBLE / Open-Meteo.
use crate::{
    config::City,
    holo::{self, braille::with_braille, color_rgb, fb, kitty},
    model::{AirCity, AirSample, Snapshot},
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MINT, MUTED, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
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
        reading(buf, row(area, i as u16 + 2), city, state, failed);
    }
    let top = cities.len().min(3) as u16 + 2;
    if area.height >= top + 4 && area.width >= 30 {
        let r = Rect::new(area.x, area.y + top, area.width, area.height - top);
        forecast(buf, r, state, cities);
    }
}

fn severity(v: u16) -> Color {
    let pal = theme::pal();
    match v {
        0..=50 => pal.primary,
        51..=100 => pal.secondary,
        101..=150 => pal.warn,
        _ => pal.alert,
    }
}

fn label(buf: &mut Buffer, r: Rect, name: &str, ascii: bool, ink: Color) {
    if ascii {
        write(buf, r, name, fg(ink));
    } else {
        theme::ellipsize(buf, r, name, fg(ink));
    }
}

fn reading(buf: &mut Buffer, r: Rect, city: &AirCity, state: &SceneState, failed: bool) {
    if r.is_empty() {
        return;
    }
    let wide = r.width >= 55;
    let label_width = r.width.min(if wide { 16 } else { 11 });
    label(
        buf,
        Rect {
            width: label_width,
            ..r
        },
        &city.name,
        state.ascii,
        TEXT,
    );
    if r.width <= label_width {
        return;
    }
    let span = Rect::new(r.x + label_width + 1, r.y, r.width - label_width - 1, 1);
    let Some(current) = city.current else {
        write(buf, span, "unavailable", fg(MUTED));
        return;
    };
    let stale = !state.demo && (failed || state.clock.saturating_sub(current.time) > 2 * HOUR);
    let text = reading_text(current, wide, stale, span.width);
    write(buf, span, &text, fg(if stale { AMBER } else { TEXT }));
    let right_edge = gauge_edge(buf, r, stale);
    let Some(aqi) = current.us_aqi else {
        return;
    };
    let offset = u16::from(stale) * 2;
    if span.width > offset {
        write(
            buf,
            Rect::new(span.x + offset, r.y, span.width - offset, 1),
            &format!("AQI {aqi}"),
            bold(severity(aqi)),
        );
    }
    if wide {
        gauge(
            buf,
            r,
            state,
            aqi,
            span.x.saturating_add(text.len() as u16),
            right_edge,
        );
    }
}

fn reading_text(current: AirSample, wide: bool, stale: bool, width: u16) -> String {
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
    let text = format!("{prefix}AQI {us} / PM2.5 {pm25}{suffix}");
    if wide && text.len() + 5 > usize::from(width) {
        text.replace(" / ", "/")
    } else {
        text
    }
}

fn gauge_edge(buf: &mut Buffer, r: Rect, stale: bool) -> u16 {
    if stale && r.width >= 65 {
        right(buf, r, "stale", fg(AMBER));
        r.right() - 6
    } else {
        r.right()
    }
}

fn gauge(buf: &mut Buffer, r: Rect, state: &SceneState, aqi: u16, end: u16, right_edge: u16) {
    let x = end.saturating_add(1).max(r.x + 49);
    let area = Rect::new(x, r.y, right_edge.saturating_sub(x), 1);
    if area.width < 2 {
        return;
    }
    let sig = holo::sig_hash(&[824, u64::from(aqi), holo::palette_hash(theme::pal()) as u64]);
    if !state.ascii
        && !state.reduced_color
        && kitty::render_panel_raw(area, sig, |pix| draw_gauge(pix, aqi))
    {
        holo::register_rect(area);
        return;
    }
    let active = gauge_steps(aqi, usize::from(area.width));
    let (lit, off) = if state.ascii {
        ("|", ".")
    } else {
        ("▮", "▯")
    };
    write(buf, area, &off.repeat(usize::from(area.width)), fg(GRID));
    write(buf, area, &lit.repeat(active), fg(severity(aqi)));
}

fn gauge_steps(aqi: u16, count: usize) -> usize {
    (usize::from(aqi.min(200)) * count).div_ceil(200)
}

fn draw_gauge(pix: &mut fb::PixelFb, aqi: u16) {
    fb::draw_cockpit_backdrop(pix);
    let pal = theme::pal();
    let rgb = color_rgb(severity(aqi));
    let n = (pix.w / 8).clamp(4, 100);
    let active = gauge_steps(aqi, n);
    let y = pix.h / 4;
    let h = pix.h - 2 * y;
    for i in 0..n {
        let x = i * pix.w / n;
        let width = ((i + 1) * pix.w / n - x).saturating_sub(2);
        pix.fill_rect_over(x, y, width, h, color_rgb(pal.edge), 0.5);
        if i < active {
            pix.fill_rect_over(x, y, width, h, rgb, 0.83);
            pix.fill_rect_over(x, y, width, 1, color_rgb(pal.text), 0.72);
        }
    }
    pix.draw_hud_ticks(color_rgb(pal.edge));
}

const DAY: u64 = 24 * HOUR;

struct Forecast<'a> {
    city: &'a AirCity,
    start: u64,
    peak: u16,
    scale: u32,
}

impl<'a> Forecast<'a> {
    fn new(city: &'a AirCity, start: u64) -> Option<Self> {
        let peak = observations(city, start).map(|(_, v)| v).max()?;
        let scale = u32::from(peak).div_ceil(50).max(4) * 50;
        Some(Self {
            city,
            start,
            peak,
            scale,
        })
    }

    fn signature(&self) -> u64 {
        let mut data = holo::Signature::new();
        data.push(self.city.name.len() as u64);
        for b in self.city.name.bytes() {
            data.push(u64::from(b));
        }
        for sample in &self.city.hourly {
            data.push(sample.time);
            data.push(sample.us_aqi.map_or(u64::MAX, u64::from));
            data.push(sample.pm25.map_or(u64::MAX, f64::to_bits));
            data.push(sample.pm10.map_or(u64::MAX, f64::to_bits));
        }
        holo::sig_hash(&[
            825,
            self.start,
            u64::from(self.scale),
            data.finish(),
            holo::palette_hash(theme::pal()) as u64,
        ])
    }

    fn draw(&self, pix: &mut fb::PixelFb) {
        fb::draw_cockpit_backdrop(pix);
        let pal = theme::pal();
        let edge = color_rgb(pal.edge);
        let (w, h) = (
            pix.w.saturating_sub(11) as f32,
            pix.h.saturating_sub(11) as f32,
        );
        let y = |v: u32| 5.0 + h * (1.0 - v as f32 / self.scale as f32);
        let x = |time: u64| 5.0 + w * (time - self.start) as f32 / DAY as f32;
        zones(pix, y);
        for i in 1..4 {
            pix.vline_1px((5.0 + w * i as f32 / 4.0).round() as usize, edge, 0.74, 3);
        }
        let mut prev = None;
        let mut peak = None;
        let mut current = None;
        for (time, v) in observations(self.city, self.start) {
            let p = (x(time), y(u32::from(v)));
            let rgb = color_rgb(severity(v));
            if let Some((t, a)) = prev
                && time.saturating_sub(t) == HOUR
            {
                pix.area_fill_grad(a, p, h + 5.0, rgb, 0.26);
                pix.line_aa(a, p, rgb, 1.2, 3.8, 0.87, true);
            } else {
                pix.dot_glow(p.0, p.1, rgb, 1.6, 3.2, 0.85, true);
            }
            if time == self.start {
                current = Some((p, rgb));
            }
            if v == self.peak {
                peak.get_or_insert((p, rgb));
            }
            prev = Some((time, p));
        }
        for ((x, y), rgb) in [current, peak].into_iter().flatten() {
            pix.dot_glow(x, y, rgb, 2.0, 8.0, 0.64, true);
            pix.ring_aa(x, y, 5.0, rgb, 0.6, 1.5, 0.70, true);
            pix.pixel_blip(x, y, rgb, color_rgb(pal.text), 3);
        }
        pix.draw_hud_ticks(edge);
    }
}

fn observations(city: &AirCity, start: u64) -> impl Iterator<Item = (u64, u16)> {
    let range = start..start.saturating_add(DAY);
    city.hourly
        .iter()
        .filter(move |s| range.contains(&s.time))
        .filter_map(|s| Some((s.time, s.us_aqi?)))
}

fn zones(pix: &mut fb::PixelFb, y: impl Fn(u32) -> f32) {
    let mut bottom = pix.h;
    for threshold in [50, 100, 150] {
        let top = y(threshold).round() as usize;
        let rgb = color_rgb(severity(threshold as u16));
        pix.fill_rect_over(0, top, pix.w, bottom.saturating_sub(top), rgb, 0.068);
        pix.hline_1px(top, rgb, 0.52, 3);
        bottom = top;
    }
    pix.fill_rect_over(0, 0, pix.w, bottom, color_rgb(theme::pal().alert), 0.08);
}

fn forecast(buf: &mut Buffer, r: Rect, state: &SceneState, cities: &[AirCity]) {
    let start = state.clock / HOUR * HOUR;
    let Some(mut chart) = cities.iter().find_map(|c| Forecast::new(c, start)) else {
        return;
    };
    let plot = Rect::new(r.x + 6, r.y + 1, r.width - 6, r.height - 2);
    if !state.ascii
        && !state.reduced_color
        && kitty::is_active()
        && kitty::render_panel_raw(plot, chart.signature(), |pix| chart.draw(pix))
    {
        holo::register_rect(plot);
        axes(buf, r, &chart, state.ascii);
        return;
    }
    // Text charts need the full dot resolution for low-AQI days.
    chart.scale = u32::from(chart.peak).div_ceil(50).max(1) * 50;
    axes(buf, r, &chart, state.ascii);
    with_braille(plot, buf, state.ascii, state.reduced_color, |g| {
        let w = g.width() - 1.0;
        let h = g.height() - 1.0;
        g.grid_hline(h / 2.0, GRID, 4);
        let mut previous = None;
        for (time, v) in observations(chart.city, start) {
            let x = (time - start) as f64 * w / DAY as f64;
            let y = h * (1.0 - f64::from(v) / f64::from(chart.scale));
            if let Some((t, pt)) = previous
                && time.saturating_sub(t) == HOUR
            {
                g.line(pt, (x, y), severity(v), 4);
            } else {
                g.dot(x, y, severity(v), 4);
            }
            previous = Some((time, (x, y)));
        }
    });
}

fn axes(buf: &mut Buffer, r: Rect, chart: &Forecast, ascii: bool) {
    theme::fill(buf, row(r, 0), BAR);
    let title = format!("US AQI FORECAST / {}", chart.city.name);
    if ascii {
        write(buf, row(r, 0), &title, bold(MINT));
    } else {
        theme::ellipsize(buf, row(r, 0), &title, bold(MINT));
    }
    write(buf, row(r, 1), &format!("{}", chart.scale), fg(MUTED));
    write(buf, row(r, r.height - 2), "0", fg(MUTED));
    let axis = row(r, r.height - 1);
    write(buf, axis, "Current hour (UTC)", fg(MUTED));
    right(buf, axis, "+24h", fg(MUTED));
    if r.width >= 68 {
        for i in 1..4 {
            let x = r.x + 4 + (r.width - 6) / 4 * i;
            write(
                buf,
                Rect::new(x, axis.y, 4, 1),
                &format!("+{}h", i * 6),
                fg(MUTED),
            );
        }
    }
    if r.height >= 10 {
        let mut last = r.height - 2;
        for v in [50, 100, 150].into_iter().take_while(|v| *v < chart.scale) {
            let y = r.height
                - 2
                - ((u32::from(r.height - 3) * v + chart.scale / 2) / chart.scale) as u16;
            if y > 1 && y + 1 < last {
                write(buf, row(r, y), &v.to_string(), fg(severity(v as u16)));
                last = y;
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid_view::tests::{check_modes, pixels};

    fn sample() -> Snapshot {
        let mut snap = Snapshot::default();
        demo(
            &mut snap,
            &[City {
                name: "San Francisco".into(),
                lat: 37.77,
                lon: -122.42,
            }],
        );
        snap
    }

    #[test]
    fn air_ascii_tiny_and_kitty_panels() {
        let text = check_modes("air", sample(), render, 2);
        for label in ["AQI 44", "ug/m3", "PM10 14.0", "US AQI FORECAST", "||"] {
            assert!(text.contains(label));
        }
    }

    #[test]
    fn gpu_gauge_and_waveform_use_the_epa_bands() {
        let snap = sample();
        let city = &snap.air.as_ref().unwrap()[0];
        let chart = Forecast::new(city, city.hourly[0].time).unwrap();
        for id in crate::palette::ThemeId::ALL {
            theme::with_palette(id.palette(), || {
                let pal = theme::pal();
                assert_eq!(
                    [0, 50, 51, 100, 101, 150, 151].map(severity),
                    [
                        pal.primary,
                        pal.primary,
                        pal.secondary,
                        pal.secondary,
                        pal.warn,
                        pal.warn,
                        pal.alert
                    ]
                );
                pixels(142, 20, |pix| draw_gauge(pix, 151));
                pixels(247, 115, |pix| chart.draw(pix));
            });
        }
    }
}
