use crate::{
    holo::{
        self, color_rgb,
        fb::{PixelFb, bayer4},
        kitty, palette_hash, sig_hash,
    },
    maps::number,
    model::{CityWeather, ForecastDay, Snapshot},
    plot::Plot,
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f64::consts::TAU;

#[derive(Clone, Copy, PartialEq)]
enum Sky {
    Sun,
    Partly,
    Cloud,
    Fog,
    Rain,
    Snow,
    Storm,
    Unknown,
}
impl Sky {
    fn from(code: Option<u64>) -> Self {
        match code {
            Some(0) => Self::Sun,
            Some(1 | 2) => Self::Partly,
            Some(3) => Self::Cloud,
            Some(45 | 48) => Self::Fog,
            Some(51..=67 | 80..=82) => Self::Rain,
            Some(71..=77 | 85 | 86) => Self::Snow,
            Some(95..=99) => Self::Storm,
            _ => Self::Unknown,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Sun => "Clear",
            Self::Partly => "Partly cloudy",
            Self::Cloud => "Overcast",
            Self::Fog => "Fog",
            Self::Rain => "Rain",
            Self::Snow => "Snow",
            Self::Storm => "Thunderstorm",
            Self::Unknown => "Unknown",
        }
    }
    fn icon(self, ascii: bool) -> &'static str {
        match (self, ascii) {
            (Self::Sun, true) => "*",
            (Self::Sun, false) => "☼",
            (Self::Partly, _) => "~*",
            (Self::Cloud, _) => "~~",
            (Self::Fog, _) => "=",
            (Self::Rain, _) => "//",
            (Self::Snow, _) => "**",
            (Self::Storm, _) => "!/",
            (Self::Unknown, _) => "?",
        }
    }
}
fn describe(code: Option<u64>) -> &'static str {
    match code {
        Some(1) => "Mostly clear",
        Some(51..=55) => "Drizzle",
        Some(56 | 57 | 66 | 67) => "Freezing rain",
        Some(80..=82) => "Showers",
        Some(85 | 86) => "Snow showers",
        Some(96 | 99) => "Storm / hail",
        v => Sky::from(v).name(),
    }
}
fn drawing(plot: &mut Plot, sky: Sky) {
    let k = (plot.width() / 32.).min(plot.height() / 22.);
    let ox = (plot.width() - 32. * k) / 2.;
    let oy = (plot.height() - 22. * k) / 2.;
    let mut line = |a: (f64, f64), b: (f64, f64), ink| {
        plot.line(
            (ox + a.0 * k, oy + a.1 * k),
            (ox + b.0 * k, oy + b.1 * k),
            ink,
            2,
        )
    };
    if sky == Sky::Unknown {
        return;
    }
    if matches!(sky, Sky::Sun | Sky::Partly) {
        let (cx, cy, r) = if sky == Sky::Sun {
            (16., 11., 5.)
        } else {
            (22., 7., 3.5)
        };
        for i in 0..40 {
            let a = i as f64 * TAU / 40.;
            let b = a + TAU / 40.;
            line(
                (cx + r * a.cos(), cy + r * a.sin()),
                (cx + r * b.cos(), cy + r * b.sin()),
                AMBER,
            );
        }
        for i in 0..8 {
            let (s, c) = (i as f64 * TAU / 8.).sin_cos();
            line(
                (cx + c * (r + 2.), cy + s * (r + 2.)),
                (cx + c * (r + 4.), cy + s * (r + 4.)),
                AMBER,
            );
        }
    }
    if sky == Sky::Sun {
        return;
    }
    let cloud = [
        (4., 14.),
        (3., 12.),
        (4., 9.),
        (7., 8.),
        (9., 8.),
        (10., 5.),
        (13., 3.),
        (16., 3.),
        (19., 5.),
        (20., 8.),
        (23., 7.),
        (26., 9.),
        (27., 12.),
        (25., 14.),
        (4., 14.),
    ];
    for pair in cloud.windows(2) {
        line(pair[0], pair[1], TEXT);
    }
    match sky {
        Sky::Rain => {
            for x in [8., 15., 22.] {
                line((x, 16.), (x - 2., 20.), TEAL);
            }
        }
        Sky::Snow => {
            for x in [8., 15., 22.] {
                line((x - 1., 18.), (x + 1., 18.), MINT);
                line((x, 17.), (x, 19.), MINT);
            }
        }
        Sky::Storm => {
            for pair in [(18., 14.), (13., 18.), (18., 18.), (13., 22.)].windows(2) {
                line(pair[0], pair[1], AMBER);
            }
        }
        Sky::Fog => {
            for y in [17., 20.] {
                line((6., y), (24., y), MUTED);
            }
        }
        _ => {}
    }
}
pub(crate) fn render(buf: &mut Buffer, r: Rect, state: &SceneState, s: &Snapshot) {
    let track = state.tracking.cloned().unwrap_or_default();
    let (i, locked) = track.selection(s, state.tick);
    let Some(c) = s.weather.get(i) else {
        return;
    };
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    let pos = format!(" {} / {} ", i + 1, s.weather.len());
    let show_pill = s.weather.len() > 1 && r.width >= 30;
    let right_reserved = pos.len() as u16 + if show_pill { 7 } else { 0 };
    theme::ellipsize(
        buf,
        Rect {
            width: r.width.saturating_sub(right_reserved),
            ..head
        },
        &format!(" {}", c.city),
        bold(MINT),
    );
    if show_pill {
        let pill = tour_pill_rect(r, s.weather.len());
        let (tag, st) = if locked {
            ("[LOCK]", bold(theme::BASE).bg(AMBER))
        } else {
            ("[TOUR]", bold(TEAL).bg(BAR))
        };
        buf.set_style(pill, st);
        write(buf, pill, tag, st);
    }
    theme::right(buf, head, &pos, fg(MUTED));
    let wide = r.width >= 96 && r.height >= 20 && s.weather.len() > 1;
    let current_h = conditions_height(r.height, wide);
    let current = Rect::new(
        r.x,
        r.y + 1,
        r.width,
        current_h.min(r.height.saturating_sub(1)),
    );
    draw_current_band(buf, current, &s.weather, i, wide, state.tick, state.ascii);
    let y = 1 + current.height;
    let hint = r.height >= 12 && s.weather.len() > 1;
    let forecast = Rect::new(
        r.x,
        r.y + y,
        r.width,
        r.height.saturating_sub(y + u16::from(hint)),
    );
    outlook(buf, forecast, &c.days, state.tick, state.ascii);
    if hint {
        let text = if state.ascii {
            "</>/Click City   T Lock/Tour"
        } else {
            "W/S/Click City   T Lock/Tour"
        };
        write(buf, row(r, r.height - 1), text, fg(MUTED));
    }
}

pub(crate) fn tour_pill_rect(r: Rect, count: usize) -> Rect {
    if count <= 1 || r.width < 30 || r.is_empty() {
        return Rect::default();
    }
    let pos_len = format!(" {count} / {count} ").len() as u16;
    let x = r.right().saturating_sub(pos_len + 6);
    Rect::new(x, r.y, 6, 1)
}

pub(crate) fn interactive_rects(r: Rect, s: &Snapshot) -> (Option<Rect>, Vec<(Rect, u16)>) {
    let count = s.weather.len();
    if count == 0 || r.is_empty() {
        return (None, Vec::new());
    }
    let pill = tour_pill_rect(r, count);
    let tour = (!pill.is_empty()).then_some(pill);
    let wide = r.width >= 96 && r.height >= 20 && count > 1;
    if !wide {
        return (tour, Vec::new());
    }
    let current_h = conditions_height(r.height, wide).min(r.height.saturating_sub(1));
    let left_w = (u32::from(r.width) * 48 / 100) as u16;
    let right = Rect::new(
        r.x + left_w + 1,
        r.y + 1,
        r.width.saturating_sub(left_w + 1),
        current_h,
    );
    if right.width < 28 || right.height < 3 {
        return (tour, Vec::new());
    }
    let rows = right.height.saturating_sub(1) as usize;
    let mut hits = Vec::with_capacity(rows.min(count));
    for idx in 0..rows.min(count) {
        hits.push((row(right, 1 + idx as u16), idx as u16));
    }
    (tour, hits)
}

fn conditions_height(height: u16, wide: bool) -> u16 {
    if wide && height >= 24 {
        8
    } else if height >= 18 {
        6
    } else if height >= 11 {
        4
    } else {
        2
    }
}

fn draw_current_band(
    buf: &mut Buffer,
    current: Rect,
    weather: &[CityWeather],
    selected: usize,
    wide: bool,
    tick: u64,
    ascii: bool,
) {
    let c = &weather[selected];
    if !wide {
        conditions(buf, current, c, tick, ascii);
        return;
    }
    let left_w = (u32::from(current.width) * 48 / 100) as u16;
    let left = Rect::new(current.x, current.y, left_w, current.height);
    let right = Rect::new(
        current.x + left_w + 1,
        current.y,
        current.width.saturating_sub(left_w + 1),
        current.height,
    );
    conditions(buf, left, c, tick, ascii);
    city_compare(buf, right, weather, selected, ascii);
}

fn city_compare(buf: &mut Buffer, r: Rect, weather: &[CityWeather], selected: usize, ascii: bool) {
    if r.width < 28 || r.height < 3 {
        return;
    }
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " ALL STATIONS", bold(TEAL));
    theme::right(buf, head, "TEMP    WIND    RH ", fg(MUTED));
    let rows = r.height.saturating_sub(1) as usize;
    let deg = if ascii { "C" } else { "°C" };
    for (idx, city) in weather.iter().take(rows).enumerate() {
        let marker = if idx == selected {
            if ascii { ">" } else { "▸" }
        } else {
            " "
        };
        let sky = Sky::from(city.code).icon(ascii);
        let name = clip_city(&city.city, 16);
        let line_r = row(r, 1 + idx as u16);
        let left_text = if r.width >= 56 {
            format!("{marker} {name:<16} {sky:<2} {}", describe(city.code))
        } else {
            format!("{marker} {name:<16} {sky:<2}")
        };
        let metrics = format!(
            "{:>5.1}{deg}  {:>3} m/s {:>3}% ",
            city.temperature,
            number(city.wind_ms, 0),
            number(city.humidity, 0),
        );
        let style = if idx == selected {
            bold(MINT)
        } else {
            fg(TEXT)
        };
        let left_w = r.width.saturating_sub(metrics.chars().count() as u16 + 1);
        write(
            buf,
            Rect {
                width: left_w,
                ..line_r
            },
            &left_text,
            style,
        );
        theme::right(buf, line_r, &metrics, style);
    }
}

fn clip_city(name: &str, max: usize) -> String {
    name.chars().take(max).collect()
}
fn conditions(buf: &mut Buffer, r: Rect, c: &CityWeather, tick: u64, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let w = if r.width >= 32 {
        ((r.height * 5).min(r.width / 3)).min(32)
    } else {
        0
    };
    let icon_area = Rect { width: w, ..r };
    let sky = Sky::from(c.code);
    let sig = sig_hash(&[521, sky as u64, tick / 4, palette_hash(theme::pal()) as u64]);
    let gpu_drawn = w >= 4
        && kitty::render_panel(icon_area, sig, |fb| {
            let phase = (tick / 4) as f32 * 0.14;
            draw_sky_gpu(fb, (0.0, 0.0, fb.w as f32, fb.h as f32), sky, phase, true);
        });
    if gpu_drawn {
        holo::register_rect(icon_area);
    } else if w > 0 {
        let mut plot = Plot::new(icon_area);
        drawing(&mut plot, sky);
        plot.paint(buf, ascii);
    }
    let col = Rect::new(r.x + w, r.y, r.width - w, r.height);
    let y = u16::from(r.height >= 5);
    let temp = format!("{:.1}°C  {}", c.temperature, describe(c.code));
    write(buf, row(col, y), &temp, bold(TEXT));
    let wind = number(c.wind_ms, 1);
    let rh = number(c.humidity, 0);
    let feels = number(c.feels, 0);
    write(
        buf,
        row(col, y + 1),
        &format!("Feels {feels}°   RH {rh}%"),
        fg(MUTED),
    );
    let direction = c
        .wind_deg
        .map(|d| ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][(d / 45.).round() as usize % 8])
        .unwrap_or("");
    write(
        buf,
        row(col, y + 2),
        &format!("Wind {wind} m/s {direction}"),
        fg(TEAL),
    );
    if let Some((_, time)) = c.local_time.split_once('T') {
        write(
            buf,
            row(col, y + 3),
            &format!("Observed {time} local"),
            fg(MUTED),
        );
    }
}
fn weekday(day: &ForecastDay) -> String {
    sgp4::chrono::NaiveDate::parse_from_str(&day.date, "%Y-%m-%d")
        .map(|d| d.format("%a").to_string().to_uppercase())
        .unwrap_or_else(|_| day.date.clone())
}
fn outlook(buf: &mut Buffer, r: Rect, days: &[ForecastDay], tick: u64, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(
        buf,
        head,
        &format!(" {}-DAY FORECAST", days.len()),
        bold(TEAL),
    );
    if !days.is_empty() && r.width >= 65 && r.height >= 8 {
        theme::right(buf, head, "HIGH / LOW °C  ", fg(MUTED));
    }
    if days.is_empty() {
        write(buf, row(r, 1), "Forecast unavailable", fg(MUTED));
        return;
    }
    if r.width >= 65 && r.height >= 8 {
        draw_forecast_cards(buf, r, days, tick, ascii);
    } else {
        forecast_rows(buf, r, days, ascii);
    }
}

fn draw_forecast_cards(buf: &mut Buffer, r: Rect, days: &[ForecastDay], tick: u64, ascii: bool) {
    let strip = Rect::new(r.x, r.y + 2, r.width, 3);
    let strip_gpu = render_forecast_strip_gpu(strip, days, tick);
    if strip_gpu {
        holo::register_rect(strip);
    }
    for (i, day) in days.iter().enumerate() {
        let x = r.width as usize * i / days.len();
        let end = r.width as usize * (i + 1) / days.len();
        let card = Rect::new(r.x + x as u16, r.y + 1, (end - x) as u16, r.height - 1);
        day_card(buf, card, day, strip_gpu, ascii);
    }
    if r.height >= 13 {
        temperatures(
            buf,
            Rect::new(r.x, r.y + 9, r.width, r.height - 9),
            days,
            ascii,
        );
    }
}

fn render_forecast_strip_gpu(strip: Rect, days: &[ForecastDay], tick: u64) -> bool {
    if strip.is_empty() || days.is_empty() {
        return false;
    }
    let codes = days.iter().fold(0u64, |acc, d| {
        acc.wrapping_mul(31)
            .wrapping_add(Sky::from(d.code) as u64 + 1)
    });
    let sig = sig_hash(&[
        522,
        days.len() as u64,
        codes,
        tick / 4,
        palette_hash(theme::pal()) as u64,
    ]);
    kitty::render_panel(strip, sig, |fb| {
        let phase = (tick / 4) as f32 * 0.14;
        let n = days.len() as f32;
        let edge = color_rgb(theme::pal().grid);
        for (i, d) in days.iter().enumerate() {
            let x0 = (i as f32 * fb.w as f32) / n;
            let x1 = ((i + 1) as f32 * fb.w as f32) / n;
            if i > 0 {
                fb.vline_1px(x0.round() as usize, edge, 0.25, 3);
            }
            draw_sky_gpu(
                fb,
                (x0, 0.0, (x1 - x0).max(1.0), fb.h as f32),
                Sky::from(d.code),
                phase + i as f32 * 0.7,
                false,
            );
        }
    })
}

fn day_card(buf: &mut Buffer, r: Rect, d: &ForecastDay, skip_art: bool, ascii: bool) {
    let label = weekday(d);
    write(buf, row(r, 0), &label, bold(TEXT));
    if !skip_art {
        let art = Rect::new(r.x, r.y + 1, r.width.saturating_sub(1), 3);
        let mut plot = Plot::new(art);
        drawing(&mut plot, Sky::from(d.code));
        plot.paint(buf, ascii);
    }
    write(
        buf,
        row(r, 4),
        &format!("{}/{}°", number(d.high, 0), number(d.low, 0)),
        bold(AMBER),
    );
    write(
        buf,
        row(r, 5),
        &format!("{}% rain", number(d.rain_pct, 0)),
        fg(TEAL),
    );
    write(
        buf,
        row(r, 6),
        &format!("{} m/s", number(d.wind_ms, 0)),
        fg(MUTED),
    );
    if r.width >= 13 {
        write(buf, row(r, 7), describe(d.code), fg(TEXT));
    }
}
fn forecast_rows(buf: &mut Buffer, r: Rect, days: &[ForecastDay], ascii: bool) {
    let detail = r.width >= 44;
    let heading = if detail {
        " DAY  SKY              HI/LO °C   RAIN   WIND m/s"
    } else {
        " DAY  SKY    HI/LO °C   RAIN"
    };
    write(buf, row(r, 1), heading, fg(MUTED));
    for (i, d) in days
        .iter()
        .take(r.height.saturating_sub(2) as usize)
        .enumerate()
    {
        let sky = Sky::from(d.code);
        let hi = number(d.high, 0);
        let lo = number(d.low, 0);
        let rain = number(d.rain_pct, 0);
        let name = weekday(d);
        let line = if detail {
            format!(
                " {name:<4} {:<2} {:<12} {hi:>3}/{lo:<3}  {rain:>3}%   {:>3}",
                sky.icon(ascii),
                describe(d.code),
                number(d.wind_ms, 0)
            )
        } else {
            format!(
                " {name:<4} {:<3}   {hi:>3}/{lo:<3}   {rain:>3}%",
                sky.icon(ascii)
            )
        };
        write(
            buf,
            row(r, 2 + i as u16),
            &line,
            fg(if i == 0 { MINT } else { TEXT }),
        );
    }
}
fn temperatures(buf: &mut Buffer, r: Rect, days: &[ForecastDay], ascii: bool) {
    use crate::holo::{self, braille, kitty};
    write(
        buf,
        row(r, 0),
        "DAILY TEMPERATURE   HIGH / LOW °C",
        fg(MUTED),
    );
    let chart = Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(1));
    if chart.is_empty() || days.is_empty() {
        return;
    }
    let all: Vec<_> = days
        .iter()
        .flat_map(|d| [d.low, d.high])
        .flatten()
        .collect();
    let min = all.iter().copied().fold(f64::INFINITY, f64::min);
    let max = all.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = (max - min).max(1.0);
    let sig = holo::sig_hash(&[
        520,
        days.len() as u64,
        min.to_bits(),
        max.to_bits(),
        days.first().and_then(|d| d.high).unwrap_or(0.0).to_bits(),
        days.last().and_then(|d| d.low).unwrap_or(0.0).to_bits(),
        holo::palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(chart, sig, |pix| {
        temperatures_gpu(pix, days, max, span);
    });
    if gpu_drawn {
        holo::register_rect(chart);
        return;
    }
    braille::with_braille(chart, buf, ascii, holo::reduced_color_flag(), |grid| {
        temperatures_braille(grid, days, max, span);
    });
}

fn temperatures_gpu(pix: &mut PixelFb, days: &[ForecastDay], max: f64, span: f64) {
    let pal = theme::pal();
    let w = pix.w as f64;
    let h = pix.h as f64;
    let warn = color_rgb(pal.warn);
    let sec = color_rgb(pal.secondary);
    let white = color_rgb(pal.text);
    let grid = color_rgb(pal.grid);
    for frac in [0.25f32, 0.5, 0.75] {
        pix.hline_1px((pix.h as f32 * frac) as usize, grid, 0.22, 4);
    }
    let pt_y = |v: f64| (6.0 + (max - v) / span * (h - 13.0).max(1.0)) as f32;
    for i in 0..days.len().saturating_sub(1) {
        if let (Some(h0), Some(h1), Some(l0), Some(l1)) =
            (days[i].high, days[i + 1].high, days[i].low, days[i + 1].low)
        {
            let x0 = ((i as f64 + 0.5) * w / days.len() as f64) as f32;
            let x1 = ((i as f64 + 1.5) * w / days.len() as f64) as f32;
            pix.area_fill_grad(
                (x0, pt_y(h0)),
                (x1, pt_y(h1)),
                pt_y(l0).max(pt_y(l1)),
                warn,
                0.22,
            );
        }
    }
    for (high, rgb) in [(true, warn), (false, sec)] {
        let mut prev: Option<(f32, f32)> = None;
        for (i, d) in days.iter().enumerate() {
            let x = ((i as f64 + 0.5) * w / days.len() as f64) as f32;
            let pt = (if high { d.high } else { d.low }).map(|v| (x, pt_y(v)));
            if let (Some(a), Some(b)) = (prev, pt) {
                pix.line_aa(a, b, rgb, 0.9, 1.8, 0.96, true);
            }
            if let Some((px, py)) = pt {
                pix.pixel_blip(px, py, rgb, white, 3);
            }
            prev = pt;
        }
    }
    pix.draw_hud_ticks(color_rgb(pal.edge));
}

/// HiDPI volumetric cyberpunk holographic weather icon renderer (Sun, Partly, Cloud, Rain, Snow, Storm, Fog).
fn draw_sky_gpu(
    fb: &mut PixelFb,
    box_xywh: (f32, f32, f32, f32),
    sky: Sky,
    phase: f32,
    hero: bool,
) {
    let (bx, by, bw, bh) = box_xywh;
    let cx = bx + bw * 0.5;
    let cy = by + bh * 0.5;
    let unit = (bw.min(bh) * 0.44).max(6.0);
    let pal = theme::pal();
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let white = color_rgb(pal.text);
    let sec = color_rgb(pal.secondary);
    let pri = color_rgb(pal.primary);
    let edge = color_rgb(pal.edge);
    if hero {
        fb.ring_aa(
            cx,
            cy,
            unit * 1.05,
            color_rgb(pal.grid),
            0.5,
            0.0,
            0.28,
            false,
        );
        fb.draw_hud_ticks(edge);
    }
    match sky {
        Sky::Sun => draw_sun_orb_gpu(fb, (cx, cy), unit * 0.46, phase, warn, alert, white),
        Sky::Partly => {
            draw_sun_orb_gpu(
                fb,
                (cx + unit * 0.34, cy - unit * 0.24),
                unit * 0.34,
                phase,
                warn,
                alert,
                white,
            );
            draw_volumetric_cloud_gpu(
                fb,
                (cx - unit * 0.12, cy + unit * 0.16),
                unit * 0.86,
                sec,
                white,
                edge,
            );
        }
        Sky::Cloud => {
            draw_volumetric_cloud_gpu(
                fb,
                (cx + unit * 0.22, cy - unit * 0.16),
                unit * 0.68,
                edge,
                sec,
                color_rgb(pal.grid),
            );
            draw_volumetric_cloud_gpu(
                fb,
                (cx - unit * 0.08, cy + unit * 0.14),
                unit * 0.90,
                sec,
                white,
                edge,
            );
        }
        Sky::Fog => {
            draw_sun_orb_gpu(
                fb,
                (cx, cy - unit * 0.18),
                unit * 0.30,
                phase,
                warn,
                edge,
                warn,
            );
            draw_fog_bands_gpu(fb, (cx, cy), unit, sec, edge);
        }
        Sky::Rain => {
            draw_volumetric_cloud_gpu(
                fb,
                (cx, cy - unit * 0.18),
                unit * 0.84,
                edge,
                sec,
                color_rgb(pal.grid),
            );
            draw_rain_streaks_gpu(fb, (cx, cy + unit * 0.20), unit, phase, pri, sec);
        }
        Sky::Snow => {
            draw_volumetric_cloud_gpu(fb, (cx, cy - unit * 0.20), unit * 0.84, sec, white, edge);
            draw_snowflakes_gpu(fb, (cx, cy + unit * 0.36), unit, phase, white, pri);
        }
        Sky::Storm => {
            draw_volumetric_cloud_gpu(
                fb,
                (cx, cy - unit * 0.22),
                unit * 0.86,
                edge,
                alert,
                color_rgb(pal.grid),
            );
            draw_lightning_gpu(fb, (cx, cy + unit * 0.04), unit, warn, white, alert);
            draw_rain_streaks_gpu(
                fb,
                (cx + unit * 0.26, cy + unit * 0.22),
                unit * 0.72,
                phase,
                sec,
                edge,
            );
        }
        Sky::Unknown => fb.draw_target_reticle(cx, cy, edge, warn, unit * 0.45, false),
    }
}

fn draw_sun_orb_gpu(
    fb: &mut PixelFb,
    center: (f32, f32),
    r: f32,
    phase: f32,
    gold: [u8; 3],
    plasma: [u8; 3],
    white: [u8; 3],
) {
    let (cx, cy) = center;
    let outer = r * 1.9;
    let x0 = ((cx - outer).floor().max(0.0) as usize) & !1;
    let x1 = ((cx + outer).ceil() as usize).min(fb.w);
    let y0 = ((cy - outer).floor().max(0.0) as usize) & !1;
    let y1 = ((cy + outer).ceil() as usize).min(fb.h);
    let inv_r = r.max(1.0).recip();
    for y in (y0..y1).step_by(2) {
        let dy = (y as f32 + 1.0 - cy) * inv_r;
        let dy2 = dy * dy;
        let by = y >> 1;
        for x in (x0..x1).step_by(2) {
            let dx = (x as f32 + 1.0 - cx) * inv_r;
            let d2 = dx * dx + dy2;
            if d2 > 3.6 {
                continue;
            }
            let b = bayer4(x >> 1, by);
            if d2 <= 1.0 {
                let nz = (1.0 - d2).sqrt();
                let col = if nz > 0.68 + (b - 0.5) * 0.15 {
                    white
                } else {
                    gold
                };
                fb.set_block(x, y, 2, col);
            } else {
                let halo = ((1.9 - d2.sqrt()) / 0.9).clamp(0.0, 1.0);
                if halo * halo > b * 0.65 {
                    fb.blend_block(x, y, 2, plasma, halo * halo * 0.72);
                }
            }
        }
    }
    for k in 0..12 {
        let a = k as f32 * std::f32::consts::TAU / 12.0 + phase * 0.22;
        let (s, c) = a.sin_cos();
        let len = if k % 2 == 0 { r * 1.85 } else { r * 1.48 };
        let col = if k % 2 == 0 { gold } else { plasma };
        fb.line_aa(
            (cx + c * (r * 1.15), cy + s * (r * 1.15)),
            (cx + c * len, cy + s * len),
            col,
            0.65,
            1.2,
            0.90,
            true,
        );
    }
    fb.ring_aa(cx, cy, r, white, 0.6, 1.4, 0.85, true);
}

fn draw_volumetric_cloud_gpu(
    fb: &mut PixelFb,
    center: (f32, f32),
    scale: f32,
    body: [u8; 3],
    rim: [u8; 3],
    shadow: [u8; 3],
) {
    let (cx, cy) = center;
    let puffs = [
        (cx - scale * 0.54, cy + scale * 0.14, scale * 0.34),
        (cx - scale * 0.18, cy - scale * 0.16, scale * 0.44),
        (cx + scale * 0.24, cy - scale * 0.08, scale * 0.39),
        (cx + scale * 0.56, cy + scale * 0.16, scale * 0.31),
        (cx, cy + scale * 0.20, scale * 0.38),
    ];
    let x0 = ((cx - scale * 0.98).floor().max(0.0) as usize) & !1;
    let x1 = ((cx + scale * 0.98).ceil() as usize).min(fb.w);
    let y0 = ((cy - scale * 0.68).floor().max(0.0) as usize) & !1;
    let y1 = ((cy + scale * 0.56).ceil() as usize).min(fb.h);
    for y in (y0..y1).step_by(2) {
        let py = y as f32 + 1.0;
        let by = y >> 1;
        for x in (x0..x1).step_by(2) {
            let px = x as f32 + 1.0;
            let best = cloud_sdf(px, py, &puffs, cy + scale * 0.42);
            if best <= 0.0 {
                continue;
            }
            let top_lit = ((cy + scale * 0.35 - py) / (scale * 0.95)).clamp(0.0, 1.0);
            let b = bayer4(x >> 1, by);
            let col = if best < 0.22 && top_lit > 0.45 {
                rim
            } else if top_lit + (b - 0.5) * 0.24 > 0.52 {
                body
            } else {
                shadow
            };
            fb.set_block(x, y, 2, col);
        }
    }
    fb.line_aa(
        (cx - scale * 0.62, cy + scale * 0.42),
        (cx + scale * 0.62, cy + scale * 0.42),
        rim,
        0.55,
        0.0,
        0.72,
        true,
    );
}

#[inline(always)]
fn cloud_sdf(px: f32, py: f32, puffs: &[(f32, f32, f32); 5], flat_y: f32) -> f32 {
    if py > flat_y {
        return 0.0;
    }
    let mut best = 0.0f32;
    for &(ux, uy, ur) in puffs {
        let d2 = ((px - ux) * (px - ux) + (py - uy) * (py - uy)) / (ur * ur).max(1.0);
        if d2 < 1.0 {
            best = best.max(1.0 - d2);
        }
    }
    best
}

fn draw_rain_streaks_gpu(
    fb: &mut PixelFb,
    origin: (f32, f32),
    scale: f32,
    phase: f32,
    pri: [u8; 3],
    sec: [u8; 3],
) {
    let (cx, cy) = origin;
    for k in 0..5 {
        let u = (k as f32 - 2.0) * scale * 0.32;
        let drop = (phase * 0.65 + k as f32 * 0.37).fract();
        let x0 = cx + u - drop * scale * 0.16;
        let y0 = cy + drop * scale * 0.28;
        let col = if k % 2 == 0 { pri } else { sec };
        fb.line_aa(
            (x0, y0),
            (x0 - scale * 0.18, y0 + scale * 0.46),
            col,
            0.7,
            1.4,
            0.92,
            true,
        );
    }
}

fn draw_snowflakes_gpu(
    fb: &mut PixelFb,
    origin: (f32, f32),
    scale: f32,
    phase: f32,
    white: [u8; 3],
    pri: [u8; 3],
) {
    let (cx, cy) = origin;
    for (idx, (ox, oy, sr)) in [
        (-0.46f32, 0.04f32, 0.17f32),
        (0.02, 0.18, 0.21),
        (0.46, 0.02, 0.16),
    ]
    .into_iter()
    .enumerate()
    {
        let drift = (phase + idx as f32 * 1.4).sin() * scale * 0.06;
        let fx = cx + ox * scale + drift;
        let fy = cy + oy * scale;
        let r = (sr * scale).max(3.5);
        for arm in 0..3 {
            let a = arm as f32 * std::f32::consts::PI / 3.0 + phase * 0.15;
            let (s, c) = a.sin_cos();
            fb.line_aa(
                (fx - c * r, fy - s * r),
                (fx + c * r, fy + s * r),
                pri,
                0.55,
                0.8,
                0.90,
                true,
            );
        }
        fb.pixel_blip(fx, fy, pri, white, 1);
    }
}

fn draw_lightning_gpu(
    fb: &mut PixelFb,
    origin: (f32, f32),
    scale: f32,
    gold: [u8; 3],
    white: [u8; 3],
    alert: [u8; 3],
) {
    let (cx, cy) = origin;
    let pts = [
        (cx + scale * 0.06, cy - scale * 0.10),
        (cx - scale * 0.18, cy + scale * 0.24),
        (cx + scale * 0.04, cy + scale * 0.24),
        (cx - scale * 0.14, cy + scale * 0.68),
    ];
    for seg in pts.windows(2) {
        fb.line_aa(seg[0], seg[1], alert, 1.2, 3.6, 0.72, true);
        fb.line_aa(seg[0], seg[1], gold, 0.85, 1.8, 0.96, true);
        fb.line_aa(seg[0], seg[1], white, 0.5, 0.0, 0.98, true);
    }
    fb.line_aa(
        pts[1],
        (pts[1].0 - scale * 0.20, pts[1].1 + scale * 0.24),
        gold,
        0.55,
        1.0,
        0.80,
        true,
    );
}

fn draw_fog_bands_gpu(
    fb: &mut PixelFb,
    center: (f32, f32),
    scale: f32,
    sec: [u8; 3],
    edge: [u8; 3],
) {
    let (cx, cy) = center;
    for (idx, (yo, half)) in [
        (-0.08f32, 0.72f32),
        (0.14, 0.88),
        (0.34, 0.76),
        (0.52, 0.56),
    ]
    .into_iter()
    .enumerate()
    {
        let y = cy + yo * scale;
        let col = if idx % 2 == 0 { sec } else { edge };
        fb.line_aa(
            (cx - half * scale, y),
            (cx + half * scale, y),
            col,
            0.95,
            1.8,
            0.78,
            true,
        );
    }
}

fn temperatures_braille(
    grid: &mut crate::holo::braille::BrailleGrid,
    days: &[ForecastDay],
    max: f64,
    span: f64,
) {
    let (w, h) = (grid.width(), grid.height());
    grid.grid_hline(h * 0.5, GRID, 4);
    for (high, color, pri) in [(true, AMBER, 4), (false, TEAL, 3)] {
        let mut prev = None;
        for (i, d) in days.iter().enumerate() {
            let value = if high { d.high } else { d.low };
            let x = (i as f64 + 0.5) * w / days.len() as f64;
            let point = value.map(|v| (x, 2.0 + (max - v) / span * (h - 5.0).max(1.0)));
            if let (Some(a), Some(b)) = (prev, point) {
                grid.line(a, b, color, pri);
            }
            if let Some((px, py)) = point {
                grid.dot(px, py, color, pri + 1);
            }
            prev = point;
        }
    }
}
