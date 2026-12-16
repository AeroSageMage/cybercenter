//! Open-Meteo modeled air, with a schematic lidar chamber and UTC forecast.
use crate::{
    coastal_view::plot::source,
    config::City,
    holo::{
        self,
        braille::with_braille,
        cache, color_rgb,
        fb::{self, PixelFb},
        kitty, pip, stage25d as stage,
    },
    model::{AirCity, AirSample, Snapshot},
    scenes::SceneState,
    theme::{self, BAR, GRID, MUTED, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{
    f32::consts::{PI, TAU},
    sync::Arc,
};

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
type Point = (f32, f32);
type Rgb = [u8; 3];

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let snap = state.snapshots.get("air");
    let title = if state.demo {
        "DEMO / MODELED AIR"
    } else {
        "OPEN-METEO / MODELED AIR"
    };
    theme::fill(buf, row(area, 0), BAR);
    write(buf, row(area, 0), title, bold(theme::pal().primary));
    let Some(cities) = snap
        .and_then(|s| s.air.as_deref())
        .filter(|c| !c.is_empty())
    else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for air quality model");
        write(buf, row(area, 1), &source(note, state.ascii), fg(MUTED));
        return;
    };
    let cities = &cities[..cities.len().min(3)];
    let failed = snap.is_some_and(|s| s.error.is_some());
    let start = state.clock / HOUR * HOUR;
    let deck = Deck {
        cities,
        start,
        failed,
    };
    deck.status(buf, row(area, 0), state, title);
    if area.width < 40 || area.height < 12 {
        deck.compact(buf, area, state);
        return;
    }
    let wide = area.width >= 96 && area.height >= 24;
    let bottom = (area.height * 3 / 10).max(5);
    let middle = area.height - bottom - 1;
    let w = (area.width * if wide { 54 } else { 46 } / 100)
        .max(23)
        .min(area.width - 21);
    let chamber = Rect::new(area.x, area.y + 1, w, middle);
    hero(buf, chamber, state, cities);
    let cards = Rect::new(chamber.right() + 1, chamber.y, area.width - w - 1, middle);
    deck.telemetry(buf, cards, state, wide);
    forecast(
        buf,
        Rect::new(area.x, chamber.bottom(), area.width, bottom),
        state,
        cities,
        start,
    );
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

fn category(v: Option<u16>) -> &'static str {
    match v {
        Some(0..=50) => "GOOD",
        Some(51..=100) => "MOD",
        Some(101..=150) => "USG",
        Some(151..=200) => "UNH",
        Some(201..=300) => "V.UNH",
        Some(_) => "HAZ",
        None => "--",
    }
}

fn trace_ink(index: usize) -> Color {
    let pal = theme::pal();
    [pal.primary, pal.secondary, pal.warn][index]
}

fn number(v: Option<u16>) -> String {
    v.map_or_else(|| "--".into(), |n| n.to_string())
}

fn particle(v: Option<f64>) -> String {
    v.map_or_else(|| "--".into(), |n| format!("{n:.1}"))
}

fn ratio(s: AirSample) -> Option<f64> {
    let total = s.pm10.filter(|v| *v > 0.0)?;
    Some(s.pm25? / total)
}

fn code(city: &AirCity) -> String {
    let mut words = city.name.split_whitespace();
    let first = words.next().unwrap_or("");
    let letters: String = if words.next().is_some() {
        city.name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(3)
            .collect()
    } else {
        first.chars().take(3).collect()
    };
    letters.to_uppercase()
}

fn stale(city: &AirCity, state: &SceneState, failed: bool) -> bool {
    failed
        || (!state.demo
            && city
                .current
                .is_some_and(|s| state.clock.saturating_sub(s.time) > 2 * HOUR))
}

struct Deck<'a> {
    cities: &'a [AirCity],
    start: u64,
    failed: bool,
}

impl Deck<'_> {
    fn status(&self, buf: &mut Buffer, r: Rect, state: &SceneState, title: &str) {
        let old = self.cities.iter().any(|c| stale(c, state, self.failed));
        let status = if self.failed {
            "stale / refresh failed"
        } else if old {
            "stale"
        } else if self.cities.iter().any(|c| c.current.is_none()) {
            "partial"
        } else if state.demo {
            "SIM"
        } else {
            "current"
        };
        let units = if state.ascii { "ug/m3" } else { "µg/m³" };
        let text = if r.width >= 64 {
            format!("US AQI / PM2.5 + PM10 {units} / {status}")
        } else {
            format!("{units} / {status}")
        };
        let reserved = title.chars().count() + 1;
        let short = if self.failed { "stale" } else { status };
        if let Some(label) = [text.as_str(), status, short]
            .into_iter()
            .find(|label| reserved + label.chars().count() <= usize::from(r.width))
        {
            right(
                buf,
                r,
                label,
                fg(if old { theme::pal().warn } else { TEXT }),
            );
        }
    }

    fn compact(&self, buf: &mut Buffer, r: Rect, state: &SceneState) {
        for (i, c) in self.cities.iter().enumerate() {
            let aqi = number(c.current.and_then(|s| s.us_aqi));
            let pm = particle(c.current.and_then(|s| s.pm25));
            let name = source(&c.name, state.ascii);
            let text = format!("{name}  AQI {aqi}  PM2.5 {pm}");
            write(buf, row(r, 1 + i as u16), &text, fg(TEXT));
        }
    }

    fn telemetry(&self, buf: &mut Buffer, r: Rect, state: &SceneState, wide: bool) {
        let n = self.cities.len() as u16;
        let matrix_rows = n + 2;
        let reserve = if wide && r.height >= 4 * n + matrix_rows {
            matrix_rows
        } else {
            0
        };
        let h = ((r.height - reserve) / n).min(6);
        for (i, c) in self.cities.iter().enumerate() {
            let card = Rect::new(r.x, r.y + i as u16 * h, r.width, h);
            let old = stale(c, state, self.failed);
            dossier(buf, card, c, self.start, state.ascii, old);
        }
        let mut rest = Rect::new(r.x, r.y + h * n, r.width, r.height - h * n);
        if rest.height >= matrix_rows {
            let used = self.matrix(buf, rest, state.ascii);
            rest.y += used;
            rest.height -= used;
        }
        self.hourly_table(buf, rest, state.ascii);
    }

    fn matrix(&self, buf: &mut Buffer, r: Rect, ascii: bool) -> u16 {
        let n = self.cities.len() as u16;
        let stacked = r.height >= 3 * n + 2 && r.width >= 40;
        theme::fill(buf, row(r, 0), BAR);
        if stacked {
            write(
                buf,
                row(r, 0),
                "POLLUTANT SPECTRUM / relative to city maximum",
                bold(TEXT),
            );
        }
        for (m, label) in ["AQI", "PM2.5", "PM10"].into_iter().enumerate() {
            let column = r.width / 3;
            let x = r.x + m as u16 * column;
            if !stacked {
                write(buf, Rect::new(x, r.y, column, 1), label, bold(TEXT));
            }
            let peak = self
                .cities
                .iter()
                .filter_map(|c| metric(c, m))
                .map(Reading::value)
                .fold(0.0, f64::max);
            for (i, c) in self.cities.iter().enumerate() {
                let y = 1 + i as u16;
                let (line, tag) = if stacked {
                    (
                        row(r, y + m as u16 * n),
                        format!("{label:<6} {:<3}", source(&code(c), ascii)),
                    )
                } else {
                    (Rect::new(x, r.y + y, column - 1, 1), String::new())
                };
                meter(buf, line, &tag, metric(c, m), peak, trace_ink(i), ascii);
            }
        }
        let last = 1 + if stacked { 3 * n } else { n };
        let key = if r.width >= 47 {
            "0-50 GOOD | 51-100 MOD | 101-150 USG | 151+ UNH"
        } else {
            "EPA 50 / 100 / 150 / 200"
        };
        write(buf, row(r, last), key, fg(MUTED));
        last + 1
    }

    fn hourly_table(&self, buf: &mut Buffer, r: Rect, ascii: bool) {
        if r.height < 2 {
            write(buf, row(r, 0), "RINGS / AQI 0-300 + FINE %", fg(MUTED));
            return;
        }
        let mut title = String::from("UTC ");
        for city in self.cities {
            title.push_str(&format!("  {:>4}", source(&code(city), ascii)));
        }
        write(buf, row(r, 0), &title, bold(TEXT));
        for i in 1..r.height.min(25) {
            let time = self.start.saturating_add(u64::from(i - 1) * HOUR);
            let mut line = format!("{:02}Z ", time / HOUR % 24);
            for city in self.cities {
                let value = city
                    .hourly
                    .iter()
                    .find(|s| s.time == time)
                    .and_then(|s| s.us_aqi);
                line.push_str(&format!("  {:>4}", number(value)));
            }
            write(buf, row(r, i), &line, fg(MUTED));
        }
    }
}

#[derive(Clone, Copy)]
enum Reading {
    Aqi(u16),
    Particle(f64),
}

impl Reading {
    fn value(self) -> f64 {
        match self {
            Self::Aqi(n) => f64::from(n),
            Self::Particle(n) => n,
        }
    }
}

fn metric(city: &AirCity, m: usize) -> Option<Reading> {
    let s = city.current?;
    [
        s.us_aqi.map(Reading::Aqi),
        s.pm25.map(Reading::Particle),
        s.pm10.map(Reading::Particle),
    ][m]
}

fn meter(
    buf: &mut Buffer,
    r: Rect,
    tag: &str,
    value: Option<Reading>,
    peak: f64,
    ink: Color,
    ascii: bool,
) {
    let (start, end) = if tag.is_empty() { (0, 6) } else { (11, 9) };
    write(buf, r, tag, fg(ink));
    let Some(v) = value else {
        right(buf, r, "--", fg(MUTED));
        return;
    };
    let label = match v {
        Reading::Aqi(n) => n.to_string(),
        Reading::Particle(n) => format!("{n:.1}"),
    };
    let end = end.max(label.len() as u16 + 1);
    let bar = Rect::new(
        r.x + start,
        r.y,
        r.width.saturating_sub(start + end),
        r.height,
    );
    let w = usize::from(bar.width);
    let lit = (v.value() / peak.max(f64::EPSILON) * w as f64).ceil() as usize;
    write(buf, bar, &".".repeat(w), fg(GRID));
    write(
        buf,
        bar,
        &(if ascii { "|" } else { "▰" }).repeat(lit.min(w)),
        fg(ink),
    );
    right(buf, r, &label, fg(TEXT));
}

fn dossier(buf: &mut Buffer, r: Rect, city: &AirCity, start: u64, ascii: bool, old: bool) {
    let name = source(&city.name, ascii);
    let aqi = city.current.and_then(|s| s.us_aqi);
    let ink = aqi.map_or(MUTED, severity);
    let badge = if old { "stale" } else { category(aqi) };
    theme::fill(buf, row(r, 0), BAR);
    write(
        buf,
        Rect {
            width: r.width - 7,
            ..row(r, 0)
        },
        &name,
        bold(TEXT),
    );
    right(
        buf,
        row(r, 0),
        &format!("[{badge}]"),
        bold(if old { theme::pal().warn } else { ink }),
    );
    let pm = particle(city.current.and_then(|s| s.pm25));
    let total = particle(city.current.and_then(|s| s.pm10));
    let us = number(aqi);
    let text = if r.width >= 36 {
        format!("US AQI {us}   PM2.5 {pm}   PM10 {total}")
    } else {
        format!("AQI {us} PM2.5 {pm}")
    };
    write(buf, row(r, 1), &text, fg(TEXT));
    if r.height < 3 {
        return;
    }
    let fine = city
        .current
        .and_then(ratio)
        .map_or_else(|| "--".into(), |v| format!("{:.0}%", v * 100.0));
    let prefix = if r.width >= 36 {
        "PM2.5 / PM10"
    } else {
        &format!("PM10 {total}")
    };
    write(buf, row(r, 2), &format!("{prefix} FINE {fine}"), fg(ink));
    if r.height >= 4 {
        summary(buf, r, city, start);
    }
    if r.height >= 6 {
        meter(
            buf,
            row(r, 5),
            "AQI / 300",
            aqi.map(Reading::Aqi),
            300.0,
            ink,
            ascii,
        );
    }
}

fn hours(city: &AirCity, start: u64) -> impl Iterator<Item = &AirSample> + Clone {
    city.hourly
        .iter()
        .filter(move |s| (start..start.saturating_add(DAY)).contains(&s.time))
}

fn summary(buf: &mut Buffer, r: Rect, city: &AirCity, start: u64) {
    let values = hours(city, start).filter_map(|s| s.us_aqi);
    let low = number(values.clone().min());
    let peak = number(values.max());
    let fine = particle(hours(city, start).filter_map(|s| s.pm25).reduce(f64::max));
    write(
        buf,
        row(r, 3),
        &format!("24H MIN {low} PEAK {peak}"),
        fg(TEXT),
    );
    if r.height >= 5 {
        let count = hours(city, start).filter(|s| s.us_aqi.is_some()).count();
        write(buf, row(r, 4), &format!("24H PEAK PM2.5 {fine}"), fg(MUTED));
        if r.width >= 36 {
            right(buf, row(r, 4), &format!("{count}/24 AQI"), fg(MUTED));
        }
    } else if r.width >= 42 {
        right(buf, row(r, 3), &format!("24H PEAK PM2.5 {fine}"), fg(MUTED));
    }
}

fn current_key(cities: &[AirCity]) -> u64 {
    let mut sig = holo::Signature::new();
    for city in cities {
        sig.push(
            city.current
                .and_then(|s| s.us_aqi)
                .map_or(u64::MAX, u64::from),
        );
        sig.push(
            city.current
                .and_then(|s| s.pm25)
                .map_or(u64::MAX, f64::to_bits),
        );
        sig.push(
            city.current
                .and_then(|s| s.pm10)
                .map_or(u64::MAX, f64::to_bits),
        );
    }
    sig.finish()
}

fn hero(buf: &mut Buffer, r: Rect, state: &SceneState, cities: &[AirCity]) {
    let key = current_key(cities);
    let sig = holo::sig_hash(&[
        824,
        key,
        holo::palette_hash(theme::pal()) as u64,
        stage::anim_step(state.tick, 1800),
    ]);
    let scan = Scan::new(cities, state.tick);
    if !state.ascii
        && !state.reduced_color
        && kitty::render_panel_raw(r, sig, |pix| scan.draw(pix, cities, key))
    {
        holo::register_rect(r);
    } else {
        scan.braille(buf, r, state, cities);
    }
    let pal = theme::pal();
    let title = if r.width >= 26 {
        "MODELED AIR / SCHEMATIC"
    } else {
        "SCHEMATIC"
    };
    pip::put_pal_text(buf, row(r, 0), title, pal.text, true, state.ascii);
    if r.width >= 36 {
        pip::put_pal_right(
            buf,
            row(r, 0),
            &format!("{} / LIDAR", source(&code(&cities[0]), state.ascii)),
            pal.primary,
            true,
            state.ascii,
        );
    }
    let n = cities.len() as u16;
    let y = r.y + r.height * if r.height <= 14 { 84 } else { 81 } / 100;
    for (i, c) in cities.iter().enumerate() {
        let x = r.x + (2 * i as u16 + 1) * r.width / (2 * n);
        let label = |len: u16, dy: u16| Rect::new(x.saturating_sub(len / 2), y - dy, len, 1);
        let aqi = number(c.current.and_then(|s| s.us_aqi));
        let initials = source(&code(c), state.ascii).into_owned();
        pip::put_pal_text(
            buf,
            label(initials.chars().count() as u16, 1),
            &initials,
            pal.muted,
            true,
            state.ascii,
        );
        pip::put_pal_text(
            buf,
            label(aqi.len() as u16, 0),
            &aqi,
            pal.text,
            true,
            state.ascii,
        );
    }
}

struct Scan {
    phase: f32,
    sweep: f32,
    fine: usize,
    coarse: usize,
    haze: Color,
}

impl Scan {
    fn new(cities: &[AirCity], tick: u64) -> Self {
        let primary = cities[0].current;
        let pm = primary.and_then(|s| s.pm25);
        let total = primary.and_then(|s| s.pm10);
        let pal = theme::pal();
        let haze = match primary.and_then(|s| s.us_aqi) {
            Some(0..=50) => pal.primary,
            Some(51..=100) => pal.warn,
            Some(_) => pal.alert,
            None => pal.muted,
        };
        Self {
            phase: stage::anim_phase(tick, 1800),
            sweep: 1.0 + 0.78 * (TAU * stage::anim_phase(tick, 180)).sin(),
            fine: pm.map_or(0, |v| (v * 2.4).round().clamp(12.0, 130.0) as usize),
            coarse: total.zip(pm).map_or(0, |(t, v)| {
                ((t - v).max(0.0) * 1.4).round().clamp(6.0, 70.0) as usize
            }),
            haze,
        }
    }

    fn draw(&self, pix: &mut PixelFb, cities: &[AirCity], key: u64) {
        let backdrop = cache::BackdropKey {
            tag: 843,
            w: pix.w as u16,
            h: pix.h as u16,
            pal_hash: holo::palette_hash(theme::pal()),
            params: key,
        };
        cache::get_or_render(pix, backdrop, false, |p| self.backdrop(p, cities));
        let w = pix.w as f32;
        let h = pix.h as f32 * 0.62;
        let origin = (w * 0.055, h * 0.94);
        let project = |(x, y): Point| (origin.0 + x * w * 0.9, origin.1 - y * h * 0.8);
        let laser = color_rgb(theme::pal().secondary);
        for (span, alpha) in [(0.17, 0.13), (0.065, 0.22)] {
            pix.fill_tri_over(
                origin,
                project(ray(self.sweep - span)),
                project(ray(self.sweep + span)),
                laser,
                alpha,
            );
        }
        let tip = project(ray(self.sweep));
        pix.line_aa(origin, tip, laser, 0.85, 5.5, 0.97, true);
        pix.line_aa(
            origin,
            tip,
            color_rgb(theme::pal().text),
            0.35,
            0.75,
            0.85,
            true,
        );
        pix.draw_target_reticle(origin.0, origin.1, laser, color_rgb(self.haze), 6.0, true);
        pix.dot_glow(origin.0, origin.1, laser, 3.0, 12.0, 1.0, true);
        let ink = color_rgb(self.haze);
        self.particles(|pt, size, hit| scatter(pix, project(pt), size, ink, hit));
    }

    fn backdrop(&self, pix: &mut PixelFb, cities: &[AirCity]) {
        fb::draw_cockpit_backdrop(pix);
        let pal = theme::pal();
        let edge = color_rgb(pal.edge);
        let ink = color_rgb(self.haze);
        let h = pix.h * 62 / 100;
        for i in 0..24 {
            let y = i * h / 24;
            stage::fill_bayer_band(pix, y, (i + 1) * h / 24, ink, 0.06 + i as f32 * 0.031, 38);
            if i % 4 == 0 {
                pix.hline_1px(y, edge, 0.72, 3);
            }
            let len = if i % 4 == 0 { 15 } else { 6 };
            pix.fill_rect_over(pix.w.saturating_sub(len), y, len, 1, ink, 0.64);
        }
        pix.hline_1px(h, ink, 0.60, 1);
        stage::draw_chamber_frame(pix, edge, ink);
        let step = pix.w as f32 / cities.len() as f32;
        let radius = step.min((pix.h - h) as f32) * 0.42;
        for (i, c) in cities.iter().enumerate() {
            let center = ((i as f32 + 0.5) * step, pix.h as f32 * 0.81);
            dial(pix, center, radius, c.current);
        }
    }

    fn particles(&self, mut paint: impl FnMut(Point, usize, bool)) {
        for (count, kind) in [(self.fine, 0), (self.coarse, 1)] {
            for i in 0..count {
                let seed = pip::mix64((i + kind * 256 + 1) as u64);
                let y = (seed & 65535) as f32 / 65536.0;
                let x = ((seed >> 16) & 65535) as f32 / 65536.0;
                // Integer turns keep the shear continuous at the animation wrap.
                let drift = (2.0 + (y * 4.0).floor() - kind as f32) * self.phase;
                let point = ((x + drift).fract(), y);
                let size = 1 + kind + ((seed >> 32) & 1) as usize;
                paint(point, size, in_cone(point, self.sweep));
            }
        }
    }

    fn braille(&self, buf: &mut Buffer, r: Rect, state: &SceneState, cities: &[AirCity]) {
        with_braille(r, buf, state.ascii, state.reduced_color, |g| {
            let w = g.width() - 1.0;
            let h = g.height() - 1.0;
            let origin = (0.055 * w, 0.58 * h);
            let project = |(x, y): Point| {
                (
                    origin.0 + f64::from(x) * w * 0.9,
                    origin.1 - f64::from(y) * h * 0.49,
                )
            };
            for i in 1..=4 {
                g.grid_hline(h * 0.155 * i as f64, GRID, 4);
            }
            for offset in [-0.17, 0.0, 0.17] {
                g.line(
                    origin,
                    project(ray(self.sweep + offset)),
                    theme::pal().secondary,
                    3,
                );
            }
            self.particles(|pt, _, hit| {
                let (x, y) = project(pt);
                g.dot(x, y, if hit { TEXT } else { self.haze }, 4);
            });
            let step = w / cities.len() as f64;
            for (i, city) in cities.iter().enumerate() {
                let aqi = city.current.and_then(|s| s.us_aqi);
                let radius = step.min(h * 0.38) * 0.44;
                let center = (step * (i as f64 + 0.5), 0.81 * h);
                g.ring(center, radius, MUTED, 2);
                for j in 0..aqi.unwrap_or(0).min(300) {
                    let (s, c) = angle(j as f32).sin_cos();
                    g.dot(
                        center.0 + radius * f64::from(c),
                        center.1 + radius * f64::from(s),
                        severity(j),
                        4,
                    );
                }
            }
        });
    }
}

// Trace the top and right boundary of the normalized scan field.
fn ray(t: f32) -> Point {
    (t.min(1.0), (2.0 - t).min(1.0))
}

fn in_cone(p: Point, t: f32) -> bool {
    let a = ray(t - 0.17);
    let b = ray(t + 0.17);
    let cross = |(x, y): Point, (u, v): Point| x * v - y * u;
    cross(a, p) <= 0.0
        && cross(p, b) <= 0.0
        && cross((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1)) <= 0.0
}

fn scatter(pix: &mut PixelFb, (x, y): Point, size: usize, ink: Rgb, hit: bool) {
    if hit {
        pix.dot_glow(x, y, ink, size as f32, 3.0 * size as f32, 3.0, true);
        pix.blend_block_u8(
            x as usize,
            y as usize,
            size,
            color_rgb(theme::pal().text),
            256,
        );
    } else {
        if size >= 2 {
            pix.dot_glow(x, y, ink, 0.6, 3.0, 0.32, true);
        }
        pix.blend_block_u8(x as usize, y as usize, size, ink, 172);
    }
}

fn angle(value: f32) -> f32 {
    PI * (0.75 + 1.5 * value / 300.0)
}

fn dial(pix: &mut PixelFb, c: Point, r: f32, current: Option<AirSample>) {
    let pal = theme::pal();
    let dot = |v: f32, k: f32| {
        let (s, cos) = angle(v).sin_cos();
        (c.0 + cos * k * r, c.1 + s * k * r)
    };
    let mut begin = 0.0;
    for stop in [50, 100, 150, 200, 300] {
        let ink = color_rgb(severity(stop));
        stage::draw_arc_band(
            pix,
            c,
            0.83 * r,
            r,
            angle(begin),
            angle(stop as f32),
            ink,
            0.41,
        );
        begin = stop as f32;
    }
    if let Some(aqi) = current.and_then(|s| s.us_aqi) {
        let end = aqi.min(300) as f32;
        let ink = color_rgb(severity(aqi));
        stage::draw_arc_band(pix, c, 0.84 * r, r, angle(0.0), angle(end), ink, 0.98);
        let p = dot(end, 0.92);
        pix.dot_glow(p.0, p.1, ink, 2.2, 8.0, 1.0, true);
        pix.pixel_blip(p.0, p.1, ink, color_rgb(pal.text), 2);
    }
    for i in 1..=4 {
        let v = 50.0 * i as f32;
        pix.line_aa(
            dot(v, 0.98),
            dot(v, 1.04 + i as f32 * 0.03),
            color_rgb(pal.text),
            0.6,
            1.1,
            0.82,
            true,
        );
    }
    if let Some(f) = current.and_then(ratio) {
        stage::draw_arc_band(
            pix,
            c,
            r * 0.68,
            r * 0.74,
            angle(0.0),
            angle(300.0 * f.min(1.0) as f32),
            color_rgb(pal.secondary),
            0.9,
        );
    }
}

struct Forecast<'a> {
    cities: &'a [AirCity],
    start: u64,
    scale: u32,
}

impl<'a> Forecast<'a> {
    fn new(cities: &'a [AirCity], start: u64) -> Self {
        let peak = cities
            .iter()
            .flat_map(|c| hours(c, start))
            .filter_map(|s| s.us_aqi)
            .max()
            .unwrap_or(0);
        Self {
            cities,
            start,
            scale: u32::from(peak).div_ceil(50).max(4) * 50,
        }
    }

    fn signature(&self) -> u64 {
        let mut sig = holo::Signature::new();
        for c in self.cities {
            sig.push(c.hourly.len() as u64);
            for s in hours(c, self.start) {
                sig.push(s.time);
                sig.push(s.us_aqi.map_or(u64::MAX, u64::from));
            }
        }
        holo::sig_hash(&[
            825,
            self.start,
            sig.finish(),
            holo::palette_hash(theme::pal()) as u64,
        ])
    }

    fn segments(&self, i: usize, mut draw: impl FnMut(Option<Point>, Point)) {
        let mut prev = None;
        for s in hours(&self.cities[i], self.start) {
            let Some(v) = s.us_aqi else {
                prev = None;
                continue;
            };
            let pt = (
                (s.time - self.start) as f32 / DAY as f32,
                1.0 - v as f32 / self.scale as f32,
            );
            let from = prev
                .filter(|&(t, _)| s.time.saturating_sub(t) == HOUR)
                .map(|(_, p)| p);
            draw(from, pt);
            prev = Some((s.time, pt));
        }
    }

    fn draw(&self, pix: &mut PixelFb) {
        fb::draw_cockpit_backdrop(pix);
        let w = pix.w.saturating_sub(11) as f32;
        let h = pix.h.saturating_sub(11) as f32;
        let project = |(x, y): Point| (5.0 + x * w, 5.0 + y * h);
        let pal = theme::pal();
        let edge = color_rgb(pal.edge);
        let mut bottom = pix.h;
        for threshold in [50, 100, 150, 200] {
            let top = (5.0 + h * (1.0 - threshold as f32 / self.scale as f32)).round() as usize;
            let ink = color_rgb(severity(threshold));
            pix.fill_rect_over(0, top, pix.w, bottom.saturating_sub(top), ink, 0.065);
            pix.hline_1px(top, ink, 0.55, 3);
            bottom = top;
        }
        for i in 1..4 {
            pix.vline_1px((5.0 + w * i as f32 / 4.0) as usize, edge, 0.8, 2);
        }
        pix.fill_rect_over(0, 0, pix.w, bottom, color_rgb(pal.alert), 0.07);
        for i in 0..self.cities.len() {
            let ink = color_rgb(trace_ink(i));
            self.segments(i, |from, p| {
                let b = project(p);
                if let Some(a) = from.map(project) {
                    trace(pix, a, b, i, h + 5.0, ink);
                } else {
                    pix.dot_glow(b.0, b.1, ink, 1.8, 5.0, 0.94, true);
                }
            });
        }
        pix.draw_hud_ticks(edge);
    }

    fn axes(&self, buf: &mut Buffer, r: Rect, ascii: bool) {
        let title = row(r, 0);
        theme::fill(buf, title, BAR);
        write(buf, title, "US AQI FORECAST", bold(theme::pal().primary));
        for (i, c) in self.cities.iter().enumerate() {
            let symbol = ["==", "--", ".."][i];
            let x = 16 + 8 * i as u16;
            let tag = format!("{symbol} {}", source(&code(c), ascii));
            write(buf, Rect::new(r.x + x, r.y, 7, 1), &tag, bold(trace_ink(i)));
        }
        let axis = row(r, r.height - 1);
        write(buf, axis, "UTC / NOW", fg(MUTED));
        right(buf, axis, "+24h", fg(MUTED));
        for i in 1..4 {
            let x = r.x + 4 + (r.width - 6) * i / 4;
            write(
                buf,
                Rect::new(x, axis.y, 4, 1),
                &format!("+{}h", i * 6),
                fg(MUTED),
            );
        }
        write(buf, row(r, 1), &self.scale.to_string(), fg(MUTED));
        write(buf, row(r, r.height - 2), "0", fg(MUTED));
        if r.height >= 8 {
            let mut last = r.height - 2;
            for v in [50, 100, 150, 200] {
                let y = r.height
                    - 2
                    - ((u32::from(r.height - 3) * v + self.scale / 2) / self.scale) as u16;
                if y > 1 && y < last {
                    write(buf, row(r, y), &v.to_string(), fg(severity(v as u16)));
                    last = y;
                }
            }
        }
    }
}

fn trace(pix: &mut PixelFb, a: Point, b: Point, i: usize, floor: f32, ink: Rgb) {
    let at = |t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    if i == 0 {
        for x in a.0.ceil() as usize..b.0.ceil() as usize {
            let y = at((x as f32 - a.0) / (b.0 - a.0)).1;
            for j in y as usize..floor as usize {
                let density = 0.72 * (floor - j as f32) / (floor - y).max(1.0);
                if fb::bayer4(x, j) < density {
                    pix.blend_over_u8(x, j, ink, 75);
                }
            }
        }
        pix.line_aa(a, b, ink, 1.4, 4.5, 0.96, true);
    } else {
        let length = (b.0 - a.0).hypot(b.1 - a.1);
        let n = (length / if i == 1 { 13.0 } else { 6.0 }).ceil().max(1.0);
        for j in 0..n as usize {
            let end = j as f32 + if i == 1 { 0.66 } else { 0.24 };
            pix.line_aa(at(j as f32 / n), at(end / n), ink, 0.9, 2.0, 0.78, true);
        }
    }
}

fn forecast(buf: &mut Buffer, r: Rect, state: &SceneState, cities: &[AirCity], start: u64) {
    let chart = Forecast::new(cities, start);
    chart.axes(buf, r, state.ascii);
    let plot = Rect::new(r.x + 6, r.y + 1, r.width - 6, r.height - 2);
    if !cities
        .iter()
        .any(|c| hours(c, start).any(|s| s.us_aqi.is_some()))
    {
        write(buf, plot, "No hourly AQI available", fg(MUTED));
        return;
    }
    if !state.ascii
        && !state.reduced_color
        && kitty::render_panel_raw(plot, chart.signature(), |pix| chart.draw(pix))
    {
        holo::register_rect(plot);
        return;
    }
    with_braille(plot, buf, state.ascii, state.reduced_color, |g| {
        let w = g.width() - 1.0;
        let h = g.height() - 1.0;
        let project = |(x, y): Point| (f64::from(x) * w, f64::from(y) * h);
        for i in 1..4 {
            g.grid_vline(w * i as f64 / 4.0, GRID, 3);
        }
        for i in 0..cities.len() {
            chart.segments(i, |from, p| {
                let b = project(p);
                if let Some(a) = from.map(project) {
                    g.line(a, b, trace_ink(i), 4);
                } else {
                    g.dot(b.0, b.1, trace_ink(i), 4);
                }
            });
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid_view::tests::{check_modes, pixels};
    use crate::status_view::test_scene;
    use std::collections::BTreeMap;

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

    fn three_cities() -> Snapshot {
        let mut snap = Snapshot::default();
        demo(&mut snap, &crate::config::Config::default().cities);
        snap
    }

    fn screen(state: &SceneState, w: u16, h: u16, mode: kitty::GpuMode) -> Vec<String> {
        let caps = kitty::GpuCaps {
            mode,
            cell_w: 4,
            cell_h: 8,
        };
        holo::begin_frame(caps, false, false, false);
        let area = Rect::new(2, 3, w, h);
        let mut buf = Buffer::empty(area);
        render(&mut buf, area, state);
        let expected = if caps.enabled() && !state.ascii { 2 } else { 0 };
        holo::skip_rects(|rects| assert_eq!(rects.len(), expected));
        holo::begin_frame(Default::default(), false, false, false);
        buf.content
            .chunks(usize::from(w))
            .map(|line| line.iter().map(|c| c.symbol()).collect())
            .collect()
    }

    #[test]
    fn three_city_tiles_and_cockpit_in_all_render_modes() {
        use kitty::GpuMode::{Disabled, KittyDirect};
        let data = BTreeMap::from([("air".into(), three_cities())]);
        let mut state = test_scene(&data);
        for (w, h) in [(44, 18), (55, 18), (80, 24), (160, 50)] {
            for (ascii, mode) in [(true, KittyDirect), (false, Disabled), (false, KittyDirect)] {
                state.ascii = ascii;
                let lines = screen(&state, w, h, mode);
                let text = lines.join("\n");
                assert_eq!(text.is_ascii(), ascii);
                let braille = text.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c));
                assert_eq!(braille, mode == Disabled);
                for label in [
                    "San Francisco",
                    "London",
                    "Tokyo",
                    "AQI 44",
                    "AQI 65",
                    "AQI 86",
                ] {
                    assert!(text.contains(label), "{w}x{h} missing {label}");
                }
                assert!(text.contains("US AQI FORECAST == SF   -- LON  .. TOK"));
                if w == 160 {
                    assert!(text.contains("POLLUTANT SPECTRUM"));
                    for prefix in ["AQI / 300", "AQI    SF"] {
                        let line = lines.iter().find(|s| s.contains(prefix)).unwrap();
                        assert!(line.ends_with(" 44"), "{line}");
                    }
                    assert!(
                        lines
                            .iter()
                            .any(|s| s.contains("PM10   SF") && s.ends_with(" 14.0"))
                    );
                }
            }
        }
    }

    #[test]
    fn three_city_wide_breakpoint_keeps_daily_stats_and_compact_meter_values() {
        let data = BTreeMap::from([("air".into(), three_cities())]);
        let state = test_scene(&data);
        for h in [24, 25] {
            let lines = screen(&state, 96, h, kitty::GpuMode::Disabled);
            let text = lines.join("\n");
            for label in ["24H MIN", "24H PEAK PM2.5"] {
                assert_eq!(text.matches(label).count(), 3, "96x{h} missing {label}");
            }
            if h == 25 {
                assert!(lines.iter().any(|line| {
                    line.contains(" 44 ")
                        && line.contains(" 9.0 ")
                        && line.trim_end().ends_with(" 14.0")
                }));
            }
        }
    }

    #[test]
    fn live_unicode_status_fits_the_available_cells() {
        let mut data = BTreeMap::from([("air".into(), three_cities())]);
        let mut state = test_scene(&data);
        state.ascii = false;
        for w in [40, 41] {
            let lines = screen(&state, w, 18, kitty::GpuMode::Disabled);
            assert!(lines[0].ends_with(" µg/m³ / current"));
        }
        state.clock += 3 * HOUR;
        assert!(screen(&state, 55, 18, kitty::GpuMode::Disabled)[0].ends_with("µg/m³ / stale"));
        data.get_mut("air").unwrap().error = Some("model offline".into());
        let mut state = test_scene(&data);
        state.ascii = false;
        let lines = screen(&state, 55, 18, kitty::GpuMode::Disabled);
        assert_eq!(
            lines[0],
            "OPEN-METEO / MODELED AIR µg/m³ / stale / refresh failed"
        );
        for w in [40, 41] {
            assert!(screen(&state, w, 18, kitty::GpuMode::Disabled)[0].ends_with(" stale"));
        }
    }

    #[test]
    fn missing_locations_and_missing_hourly_aqi_are_distinct() {
        let mut data = BTreeMap::new();
        let draw = |data: &BTreeMap<String, Snapshot>| {
            screen(&test_scene(data), 55, 18, kitty::GpuMode::Disabled).join("\n")
        };
        assert!(draw(&data).contains("Waiting for air quality model"));
        for air in [None, Some(Arc::new(Vec::new()))] {
            data.insert(
                "air".into(),
                Snapshot {
                    air,
                    ..Default::default()
                },
            );
            assert!(draw(&data).contains("Waiting for air quality model"));
        }
        let mut snap = sample();
        for s in &mut Arc::make_mut(snap.air.as_mut().unwrap())[0].hourly {
            s.us_aqi = None;
        }
        data.insert("air".into(), snap);
        let text = draw(&data);
        assert!(text.contains("AQI 44"));
        assert!(text.contains("No hourly AQI available"));
    }

    #[test]
    fn scan_advances_reproducibly_while_forecast_signature_stays_fixed() {
        let snap = three_cities();
        let cities = snap.air.as_deref().unwrap();
        let start = cities[0].hourly[0].time;
        let frame = |tick| {
            let scan = Scan::new(cities, tick);
            let rgba = pixels(240, 152, |p| scan.draw(p, cities, current_key(cities)));
            (rgba, Forecast::new(cities, start).signature())
        };
        let first = frame(0);
        let later = frame(45);
        assert_ne!(first.0, later.0);
        assert_eq!(first.1, later.1);
        assert_eq!(first, frame(0));
    }

    #[test]
    fn all_forecast_traces_invalidate_the_static_slot() {
        let snap = sample();
        let mut cities = vec![snap.air.as_ref().unwrap()[0].clone(); 3];
        let start = cities[0].hourly[0].time;
        let sig = Forecast::new(&cities, start).signature();
        cities[2].hourly[8].us_aqi = None;
        assert_ne!(sig, Forecast::new(&cities, start).signature());
        cities[0].current = None;
        let scan = Scan::new(&cities, 0);
        assert_eq!((scan.fine, scan.coarse), (0, 0));
        assert!(in_cone((0.5, 0.5), 1.0));
        assert!(!in_cone((0.2, 0.8), 1.0));
        pixels(400, 260, |p| scan.draw(p, &cities, current_key(&cities)));
    }

    #[test]
    fn gpu_gauge_and_waveform_use_the_epa_bands() {
        let snap = sample();
        let city = &snap.air.as_ref().unwrap()[0];
        let cities = std::slice::from_ref(city);
        let chart = Forecast::new(cities, city.hourly[0].time);
        let scan = Scan::new(cities, 42);
        assert_eq!((scan.fine, scan.coarse), (22, 7));
        let mut breaks = 0;
        chart.segments(0, |from, _| breaks += usize::from(from.is_none()));
        assert_eq!(breaks, 2);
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
                pixels(289, 180, |pix| scan.draw(pix, cities, current_key(cities)));
                pixels(247, 115, |pix| chart.draw(pix));
            });
        }
    }
}
