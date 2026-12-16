//! Offshore buoy observations, not forecasts.
use crate::{
    coastal_view::plot,
    config::{WAVE_DEFAULT_STATION, Widget},
    holo::{
        self,
        braille::with_braille,
        color_rgb,
        fb::{self, PixelFb},
        kitty,
    },
    model::{Snapshot, WaveReport, WaveSample},
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MINT, MUTED, TEXT, bold, fg, fill, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::sync::Arc;

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let snap = state.snapshots.get("wave");
    let Some(report) = snap.and_then(|s| s.wave.as_deref()) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for NOAA buoy");
        write(
            buf,
            row(area, 0),
            &plot::source(note, state.ascii),
            fg(MUTED),
        );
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
        &format!(
            "{source} / {}{name}",
            plot::source(&report.station, state.ascii)
        ),
        bold(MINT),
    );
    let Some(latest) = report.hours.iter().flatten().next_back() else {
        return;
    };
    let cached = snap.is_some_and(|s| s.error.is_some());
    readout(buf, area, state, latest, cached);
    if area.width < 24 || area.height < 9 {
        return;
    }
    let top = header(buf, area);
    let mut body = Rect::new(area.x, area.y + top, area.width, area.height - top);
    if area.width >= 48 && area.height >= 10 {
        let width = (u32::from(area.width) * 34 / 100).max(18) as u16;
        compass(buf, Rect { width, ..body }, state, latest);
        body.x += width;
        body.width -= width;
    }
    heights(buf, body, state, report);
}

fn readout(buf: &mut Buffer, area: Rect, state: &SceneState, latest: &WaveSample, cached: bool) {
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
}

fn header(buf: &mut Buffer, area: Rect) -> u16 {
    let title = "SIGNIFICANT HEIGHT / m";
    let note = "OBSERVED / NOT A FORECAST";
    let header = row(area, 4);
    fill(buf, header, BAR);
    write(buf, header, title, bold(MINT));
    if usize::from(area.width) > title.len() + note.len() {
        right(buf, header, note, fg(MUTED));
        5
    } else {
        let note = if area.width >= 25 {
            note
        } else {
            "OBSERVED / NO FORECAST"
        };
        write(buf, row(area, 5), note, fg(MUTED));
        6
    }
}

fn heights(buf: &mut Buffer, area: Rect, state: &SceneState, report: &WaveReport) {
    let peak = report
        .hours
        .iter()
        .flatten()
        .map(|s| s.meters)
        .fold(0.0f32, f32::max);
    let scale = f64::from((peak.max(0.5) * 2.0).ceil() / 2.0);
    let label = |y| Rect {
        width: 5,
        ..row(area, y)
    };
    write(buf, label(0), &format!("{scale:.1}"), fg(MUTED));
    write(buf, label(area.height - 2), "0", fg(MUTED));
    let axis = row(area, area.height - 1);
    write(buf, axis, "23h before poll", fg(MUTED));
    right(buf, axis, "Last poll", fg(MUTED));
    let chart = Rect::new(area.x + 5, area.y, area.width - 5, area.height - 1);
    let axes = plot::Axes {
        start: 0,
        end: 23 * 3600,
        min: 0.0,
        scale,
    };
    if !state.ascii
        && !state.reduced_color
        && kitty::is_active()
        && kitty::render_panel_raw(chart, height_signature(report), |pix| {
            draw_heights(pix, axes, report, f64::from(peak));
        })
    {
        holo::register_rect(chart);
        return;
    }
    with_braille(chart, buf, state.ascii, state.reduced_color, |g| {
        g.grid_hline((g.height() - 1.0) / 2.0, GRID, 4);
        axes.braille(g, readings(report), 3600, MINT);
    });
}

// Use the hourly slot, not the minute of the observation within it.
fn readings(report: &WaveReport) -> impl Iterator<Item = (u64, f64)> + '_ {
    report
        .hours
        .iter()
        .enumerate()
        .filter_map(|(i, s)| Some((i as u64 * 3600, f64::from(s.as_ref()?.meters))))
}

fn draw_heights(pix: &mut PixelFb, axes: plot::Axes, report: &WaveReport, peak: f64) {
    let grid = axes.backdrop(pix);
    grid.peak(pix, peak);
    grid.trace(
        pix,
        readings(report),
        3600,
        color_rgb(theme::pal().primary),
        true,
    );
}

fn fingerprint(data: &mut holo::Signature, sample: &WaveSample) {
    data.push(sample.time);
    data.push(u64::from(sample.meters.to_bits()));
    data.push(
        sample
            .dom_period
            .map_or(u64::MAX, |v| u64::from(v.to_bits())),
    );
    data.push(sample.from_deg.map_or(u64::MAX, u64::from));
}

fn height_signature(report: &WaveReport) -> u64 {
    let mut data = holo::Signature::new();
    for sample in &report.hours {
        data.push(u64::from(sample.is_some()));
        if let Some(s) = sample {
            fingerprint(&mut data, s);
        }
    }
    holo::sig_hash(&[813, data.finish(), holo::palette_hash(theme::pal()) as u64])
}

fn compass_signature(latest: &WaveSample, tick: u64) -> u64 {
    let mut data = holo::Signature::new();
    fingerprint(&mut data, latest);
    let phase = if latest.from_deg.is_some() {
        tick % CYCLE
    } else {
        0
    };
    holo::sig_hash(&[
        812,
        data.finish(),
        phase,
        holo::palette_hash(theme::pal()) as u64,
    ])
}

fn compass(buf: &mut Buffer, area: Rect, state: &SceneState, latest: &WaveSample) {
    let middle = area.x + area.width / 2;
    let label = |y| Rect::new(middle, y, 1, 1);
    write(buf, label(area.y), "N", bold(AMBER));
    write(buf, label(area.bottom() - 1), "S", bold(MINT));
    let sides = row(area, area.height / 2);
    write(buf, sides, "W", bold(MINT));
    right(buf, sides, "E", bold(MINT));
    let rose = theme::inset(area, 1, 1);
    if !state.ascii
        && !state.reduced_color
        && kitty::is_active()
        && kitty::render_panel_raw(rose, compass_signature(latest, state.tick), |pix| {
            draw_compass(pix, latest, state.tick);
        })
    {
        holo::register_rect(rose);
        return;
    }
    with_braille(rose, buf, state.ascii, state.reduced_color, |g| {
        let center = ((g.width() - 1.0) * 0.5, (g.height() - 1.0) * 0.5);
        let radius = center.0.min(center.1);
        g.grid_hline(center.1, GRID, 3);
        g.grid_vline(center.0, GRID, 3);
        g.ring(center, radius, theme::TEAL, 2);
        g.ring(center, radius * 0.5, GRID, 1);
        g.dot(center.0, center.1, MINT, 4);
        if let Some(deg) = latest.from_deg {
            let point = |(x, y): Point| {
                (
                    center.0 + f64::from(x) * radius,
                    center.1 + f64::from(y) * radius,
                )
            };
            for (a, b) in arrow(deg) {
                g.line(point(a), point(b), AMBER, 4);
            }
        }
    });
}

type Point = (f32, f32);
const CYCLE: u64 = 80;

// Local +Y points toward the reported source, clockwise from true north.
fn bearing(deg: u16) -> impl Fn(f32, f32) -> Point {
    let (sin, cos) = f32::from(deg).to_radians().sin_cos();
    move |side, along| (cos * side + sin * along, sin * side - cos * along)
}

fn arrow(deg: u16) -> [(Point, Point); 3] {
    let at = bearing(deg);
    let tip = at(0.0, 0.24);
    [
        (at(0.0, 0.95), tip),
        (at(-0.12, 0.45), tip),
        (at(0.12, 0.45), tip),
    ]
}

fn draw_compass(pix: &mut PixelFb, latest: &WaveSample, tick: u64) {
    fb::draw_cockpit_backdrop(pix);
    let pal = theme::pal();
    let ink = color_rgb(pal.primary);
    let edge = color_rgb(pal.secondary);
    let amber = color_rgb(pal.warn);
    let (cx, cy) = ((pix.w as f32 - 1.0) * 0.5, (pix.h as f32 - 1.0) * 0.5);
    let radius = cx.min(cy) * 0.92;
    let point = |(x, y): Point| (cx + x * radius, cy + y * radius);
    for i in 1..=4 {
        pix.ring_aa(cx, cy, radius * i as f32 * 0.25, edge, 0.6, 1.0, 0.62, true);
    }
    for deg in (0..360).step_by(30) {
        let at = bearing(deg);
        let cardinal = deg.is_multiple_of(90);
        if cardinal {
            pix.line_aa((cx, cy), point(at(0.0, 1.0)), edge, 0.5, 0.0, 0.5, true);
        }
        let len = if cardinal { 0.88 } else { 0.94 };
        pix.line_aa(
            point(at(0.0, len)),
            point(at(0.0, 1.03)),
            ink,
            0.8,
            1.3,
            0.95,
            true,
        );
    }
    if let Some(deg) = latest.from_deg {
        wavefronts(pix, deg, latest.dom_period, tick, point);
        for (a, b) in arrow(deg) {
            pix.line_aa(point(a), point(b), amber, 1.35, 3.2, 1.0, true);
        }
    }
    pix.draw_target_reticle(
        cx,
        cy,
        ink,
        amber,
        (radius * 0.12).clamp(4.0, 14.0),
        latest.from_deg.is_some(),
    );
    pix.draw_hud_ticks(edge);
}

fn wavefronts(
    pix: &mut PixelFb,
    deg: u16,
    period: Option<f32>,
    tick: u64,
    point: impl Fn(Point) -> Point,
) {
    let ink = color_rgb(theme::pal().primary);
    let at = bearing(deg);
    let spacing = period.map_or(0.32, |p| (p * 0.027).clamp(0.18, 0.56));
    let phase = (tick % CYCLE) as f32 / CYCLE as f32;
    // Crests travel inward from the source. Taper them at the rim to avoid a jump on wrap.
    let mut distance = 1.0 - phase * spacing;
    while distance > -1.0 {
        let span = (1.0 - distance * distance).sqrt() * 0.8;
        let alpha = (1.0 - distance.abs()).min(0.3) * 2.6;
        let vertex = |i: i32| {
            let side = span * i as f32 / 16.0;
            point(at(side, distance + side * side * 0.21))
        };
        let mut prev = vertex(-16);
        for i in -15..=16 {
            let next = vertex(i);
            pix.line_aa(prev, next, ink, 0.8, 2.4, alpha, true);
            prev = next;
        }
        distance -= spacing;
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coastal_view::tests::{check_modes, pixels};

    fn report() -> WaveReport {
        WaveReport {
            station: WAVE_DEFAULT_STATION.into(),
            hours: std::array::from_fn(|i| {
                (i != 12).then_some(WaveSample {
                    time: i as u64 * 3600,
                    meters: 1.5,
                    dom_period: Some(13.0),
                    from_deg: Some(282),
                })
            }),
        }
    }

    #[test]
    fn compass_moves_only_with_reported_direction() {
        let mut latest = report().hours[23].unwrap();
        let rose = |sample: &WaveSample, tick| pixels(|pix| draw_compass(pix, sample, tick));
        assert!(rose(&latest, 0) != rose(&latest, 20));
        assert_ne!(
            compass_signature(&latest, 0),
            compass_signature(&latest, 20)
        );
        latest.from_deg = None;
        assert!(rose(&latest, 0) == rose(&latest, 20));
        assert_eq!(
            compass_signature(&latest, 0),
            compass_signature(&latest, 20)
        );
    }

    #[test]
    fn missing_hour_breaks_height_trace() {
        let mut r = report();
        let axes = plot::Axes {
            start: 0,
            end: 23 * 3600,
            min: 0.0,
            scale: 3.0,
        };
        let chart = |r: &WaveReport| pixels(|pix| draw_heights(pix, axes, r, 1.5));
        let gap = chart(&r);
        let sig = height_signature(&r);
        r.hours[12] = Some(WaveSample {
            time: 12 * 3600,
            ..r.hours[11].unwrap()
        });
        assert_ne!(sig, height_signature(&r));
        let full = chart(&r);
        let center = (60 * 289 + 150) * 4;
        assert_ne!(&gap[center..center + 4], &full[center..center + 4]);
    }

    #[test]
    fn wave_ascii_tiny_and_gpu() {
        let snap = Snapshot {
            wave: Some(Arc::new(report())),
            ..Default::default()
        };
        check_modes("wave", snap, render, 2, "OBSERVED / NOT A FORECAST");
    }
}
