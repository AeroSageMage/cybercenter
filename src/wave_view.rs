//! Offshore buoy observations, not forecasts.
use crate::{
    coastal_view::plot,
    config::{WAVE_DEFAULT_STATION, Widget},
    holo::{
        self,
        braille::{BrailleGrid, with_braille},
        color_rgb,
        fb::{self, PixelFb},
        pip,
        stage25d::{self as stage, OrthoCam25},
    },
    model::{Snapshot, WaveReport, WaveSample},
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MINT, MUTED, TEXT, bold, fg, fill, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::{f32::consts::TAU, sync::Arc};

const NOTICE: &str = "OBSERVED / NOT A FORECAST";
const CYCLE: u64 = 96;
type Point = (f32, f32);

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let snap = state.snapshots.get("wave");
    let Some(report) = snap.and_then(|s| s.wave.as_deref()) else {
        // The enclosing channel plate owns the WAIT / ERROR / CACHED badge.
        let message = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for NOAA buoy");
        write(
            buf,
            row(area, 0),
            &plot::source(message, state.ascii),
            fg(MUTED),
        );
        return;
    };
    let Some(last) = report.hours.iter().flatten().next_back() else {
        write(buf, row(area, 0), "No buoy observations in 24h", fg(MUTED));
        return;
    };
    let wide = area.width >= 96 && area.height >= 24;
    let cached = snap.is_some_and(|s| s.error.is_some());
    let mut body = station(buf, area, state, &report.station, last, cached);
    if !wide {
        compact(buf, body, last);
        body.y = body.y.saturating_add(2);
        body.height = body.height.saturating_sub(2);
    }
    if area.width < 24 || area.height < 9 {
        write(buf, row(body, 0), NOTICE, fg(MUTED));
        write(buf, row(body, 1), "Last poll", fg(MUTED));
        return;
    }
    layout(buf, body, state, report, last, wide);
}

fn layout(
    buf: &mut Buffer,
    area: Rect,
    state: &SceneState,
    report: &WaveReport,
    last: &WaveSample,
    wide: bool,
) {
    let label_lines = 1 + u16::from(area.width < 49 && area.height >= 9);
    let available = area.height - label_lines - 1;
    let height = if wide {
        ((area.height + 1) * 3 / 5).clamp(17, 26)
    } else if available >= 6 {
        (available * 3 / 5).min(available - 3)
    } else {
        0
    };
    let width = if wide {
        area.width * 56 / 100
    } else {
        area.width
    };
    let chamber = Rect::new(area.x, area.y, width, height);
    if height > 0 {
        ocean(buf, chamber, state, report, last, wide);
    }
    if wide {
        deck(
            buf,
            Rect::new(
                chamber.right() + 1,
                chamber.y,
                area.width - width - 1,
                height,
            ),
            report,
            last,
            state.ascii,
        );
    }
    let title = row(area, height);
    fill(buf, title, BAR);
    if area.width >= 49 || label_lines == 2 {
        write(buf, title, "SIGNIFICANT HEIGHT / m", bold(MINT));
    }
    let notice = if area.width < 25 {
        "OBSERVED / NO FORECAST"
    } else {
        NOTICE
    };
    let y = height + label_lines;
    right(buf, row(area, y - 1), notice, fg(TEXT));
    heights(
        buf,
        Rect::new(area.x, area.y + y, area.width, area.height - y),
        state,
        report,
    );
}

fn station(
    buf: &mut Buffer,
    bar: Rect,
    state: &SceneState,
    id: &str,
    last: &WaveSample,
    cached: bool,
) -> Rect {
    let name = if id == WAVE_DEFAULT_STATION && bar.width >= 64 {
        " / SAN FRANCISCO"
    } else {
        ""
    };
    let source = if state.demo { "DEMO" } else { "NDBC" };
    let label = format!("{source} / {}{name}", plot::source(id, state.ascii));
    let age = state.clock.saturating_sub(last.time) / 60;
    let (status, ink) = freshness(last, state.demo, cached, age);
    plot::heading(buf, bar, &label, &status, ink)
}

fn freshness(
    last: &WaveSample,
    demo: bool,
    cached: bool,
    age: u64,
) -> (String, ratatui::style::Color) {
    let status = if demo {
        "Simulated observations".into()
    } else {
        let flag = if cached {
            "CACHED / "
        } else if age >= 90 {
            "STALE / "
        } else {
            ""
        };
        format!("{flag}{}Z / {age} min old", plot::utc(last.time))
    };
    (
        status,
        if cached || age >= 90 && !demo {
            AMBER
        } else {
            MUTED
        },
    )
}

fn dominant_period(s: &WaveSample) -> Option<f32> {
    s.dom_period.filter(|&t| t.is_finite() && t > 0.0)
}

fn period(s: &WaveSample) -> String {
    dominant_period(s).map_or_else(|| "unreported".into(), |t| format!("{t:.0}s"))
}

fn direction(s: &WaveSample) -> String {
    const ROSE: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    s.from_deg.map_or_else(
        || "--".into(),
        |deg| {
            let index = ((usize::from(deg) * 2 + 22) / 45) % 16;
            format!("{deg:03} degT  {}", ROSE[index])
        },
    )
}

fn compact(buf: &mut Buffer, area: Rect, last: &WaveSample) {
    write(
        buf,
        row(area, 0),
        &format!("WAVE HEIGHT {:.1} m", last.meters),
        bold(TEXT),
    );
    write(
        buf,
        row(area, 1),
        &format!("PERIOD {}  FROM {}", period(last), direction(last)),
        fg(TEXT),
    );
    if area.width >= 48 {
        right(buf, row(area, 0), "SWELL / SCHEMATIC", fg(theme::TEAL));
    }
}

fn deck(buf: &mut Buffer, area: Rect, report: &WaveReport, last: &WaveSample, ascii: bool) {
    let mut low = f32::INFINITY;
    let mut high = 0.0_f32;
    let mut total = 0.0;
    let mut count = 0;
    for s in report.hours.iter().flatten() {
        low = low.min(s.meters);
        high = high.max(s.meters);
        total += s.meters;
        count += 1;
    }
    let calc = dominant_period(last).map_or_else(
        || "No dominant period".into(),
        |p| {
            let length = 1.56 * p * p;
            format!(
                "CALC L0 {length:.1} m  /  Hs/L0 {:.4}",
                last.meters / length
            )
        },
    );
    let cards = [
        (
            format!("WAVE HEIGHT {:.1} m", last.meters),
            format!("Significant Hs  /  {} UTC", plot::utc(last.time)),
        ),
        (format!("PERIOD {}", period(last)), calc),
        (
            format!("FROM {}", direction(last)),
            "Swell source / true north".into(),
        ),
        (
            "24H PEAK / MIN / MEAN".into(),
            format!(
                "{high:.2} m  /  {low:.2} m  /  {:.2} m",
                total / count as f32
            ),
        ),
    ];
    let extra = area.height - 17;
    let mut y = 0;
    if extra > 0 {
        write(
            buf,
            row(area, 0),
            "SEA STATE  //  BUOY TELEMETRY",
            bold(theme::TEAL),
        );
        right(buf, row(area, 0), &format!("{count}/24"), fg(MUTED));
        y += 1;
    }
    for (i, (label, value)) in cards.iter().enumerate() {
        let bar = row(area, y);
        fill(buf, bar, BAR);
        write(buf, bar, label, bold(if i == 2 { AMBER } else { MINT }));
        right(buf, bar, &format!("[0{}]", i + 1), fg(MUTED));
        write(buf, row(area, y + 1), value, fg(TEXT));
        y += 2 + u16::from(extra > i as u16 + 1);
    }
    if area.height - y >= 12 {
        let coverage = row(area, y);
        write(buf, coverage, "24H COVERAGE", fg(MUTED));
        for (i, sample) in report.hours.iter().enumerate() {
            let x = coverage.right() - 24 + i as u16;
            let mark = if sample.is_some() { "|" } else { "." };
            write(buf, Rect::new(x, coverage.y, 1, 1), mark, fg(theme::TEAL));
        }
        y += 2;
    }
    ledger(buf, area, y, report, ascii);
}

fn ledger(buf: &mut Buffer, area: Rect, mut y: u16, report: &WaveReport, ascii: bool) {
    if area.height - y >= 10 {
        write(
            buf,
            row(area, y),
            "RECENT HOURLY OBSERVATIONS",
            bold(theme::TEAL),
        );
        y += 1;
    }
    fill(buf, row(area, y), BAR);
    write(
        buf,
        row(area, y),
        " UTC     Hs / m    Tp / s    FROM",
        bold(MUTED),
    );
    for (i, s) in report.hours.iter().rev().take(8).enumerate() {
        let r = row(area, y + 1 + i as u16);
        let Some(s) = s else {
            write(buf, r, " --:--     --        --      --", fg(MUTED));
            continue;
        };
        let t = dominant_period(s).map_or_else(|| "--".into(), |v| format!("{v:.1}"));
        write(
            buf,
            r,
            &format!(
                " {}   {:>6.2}    {t:>6}    {}",
                plot::utc(s.time),
                s.meters,
                direction(s)
            ),
            fg(if i == 0 { MINT } else { TEXT }),
        );
        if area.width > 48 {
            let len =
                ((s.meters / 6.0).clamp(0.0, 1.0) * f32::from(area.width - 45)).round() as u16;
            let glyph = if ascii { "=" } else { "█" };
            for x in 0..len {
                buf[(r.x + 44 + x, r.y)]
                    .set_symbol(glyph)
                    .set_fg(theme::TEAL);
            }
        }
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
    fill(buf, axis, BAR);
    write(buf, axis, "23h before poll", fg(MUTED));
    right(buf, axis, "Last poll", fg(MUTED));
    let chart = Rect::new(area.x + 5, area.y, area.width - 5, area.height - 1);
    let axes = plot::Axes {
        start: 0,
        end: 23 * 3600,
        min: 0.0,
        scale,
    };
    if plot::panel(state, chart, height_signature(report), |pix| {
        draw_heights(pix, axes, report, f64::from(peak))
    }) {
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
    // Grid::trace uses the native Bayer gradient separately for each valid interval.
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
        stage::anim_step(tick, CYCLE)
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

fn ocean_signature(report: &WaveReport, last: &WaveSample, tick: u64, wide: bool) -> u64 {
    holo::sig_hash(&[
        compass_signature(last, tick),
        height_signature(report),
        u64::from(wide),
    ])
}

fn ocean(
    buf: &mut Buffer,
    area: Rect,
    state: &SceneState,
    report: &WaveReport,
    last: &WaveSample,
    wide: bool,
) {
    let sig = ocean_signature(report, last, state.tick, wide);
    if plot::panel(state, area, sig, |pix| {
        draw_compass(pix, last, state.tick, wide);
        polar(pix, report, last);
    }) {
        let pal = theme::pal();
        if area.height >= 7 {
            pip::put_pal_text(
                buf,
                row(area, 0),
                " SWELL / 3D",
                pal.secondary,
                true,
                state.ascii,
            );
            pip::put_pal_right(buf, row(area, 0), "24h / N ", pal.text, false, state.ascii);
            pip::put_pal_text(
                buf,
                row(area, area.height - 1),
                " SCHEMATIC",
                pal.muted,
                false,
                state.ascii,
            );
        }
    } else {
        with_braille(area, buf, state.ascii, state.reduced_color, |g| {
            wire(g, last, state.tick)
        });
    }
}

struct Swell {
    cam: OrthoCam25,
    stretch: f32,
    amplitude: f32,
    k: f32,
    d: Option<Point>,
    phase: f32,
}

#[derive(Default, Clone, Copy)]
struct Vertex {
    p: Point,
    crest: f32,
    depth: f32,
}

impl Swell {
    fn new(w: f32, h: f32, last: &WaveSample, tick: u64) -> Self {
        let d = last.from_deg.map(|deg| {
            let (sin, cos) = f32::from(deg).to_radians().sin_cos();
            (-sin, cos)
        });
        // Vertical exaggeration and bounded spatial frequency keep short waves
        // legible on the smaller lattice. Missing bearings get a standing relief.
        let k =
            dominant_period(last).map_or(6.0, |t| (TAU * 300.0 / (1.56 * t * t)).clamp(3.6, 11.0));
        let scale = (w * 0.278).min(h * 0.397);
        Self {
            cam: OrthoCam25::new(-0.52, 0.56, w * 0.46, h * 0.414, scale, 10.0),
            stretch: (w * 0.266 / scale).clamp(1.0, 2.35),
            amplitude: 0.042 + last.meters.clamp(0.15, 6.0) * 0.043,
            k,
            d,
            phase: if d.is_some() {
                TAU * stage::anim_phase(tick, CYCLE)
            } else {
                0.0
            },
        }
    }

    fn project(&self, x: f32, y: f32, z: f32) -> Point {
        let ((u, v), _, _) = self.cam.project((x, y, z));
        (self.cam.cx + (u - self.cam.cx) * self.stretch, v)
    }

    fn sample(&self, x: f32, z: f32) -> (f32, f32) {
        let along = self
            .d
            .map_or_else(|| x.hypot(z), |(dx, dz)| x * dx + z * dz);
        (self.k * along - self.phase).sin_cos()
    }

    fn vertex(&self, x: f32, z: f32) -> Vertex {
        let (crest, slope) = self.sample(x, z);
        let (dx, dz) = self.d.unwrap_or_default();
        let shift = slope * (self.amplitude * 0.44).min(0.65 / self.k);
        let p = self.project(x + dx * shift, crest * self.amplitude, z + dz * shift);
        let depth = self
            .cam
            .depth_fade(x * self.cam.sin_y + z * self.cam.cos_y, -1.55, 1.55);
        Vertex { p, crest, depth }
    }

    fn grid<const X: usize, const Z: usize>(&self) -> [[Vertex; X]; Z] {
        std::array::from_fn(|j| {
            let z = (2.0 * j as f32 / (Z - 1) as f32 - 1.0) * 0.94;
            std::array::from_fn(|i| self.vertex((2.0 * i as f32 / (X - 1) as f32 - 1.0) * 1.28, z))
        })
    }

    fn spar(&self) -> (Point, Point, Point) {
        let (crest, slope) = self.sample(0.0, 0.0);
        let y = crest * self.amplitude;
        let (dx, dz) = self.d.unwrap_or_default();
        let tilt = -0.085 * (self.amplitude * self.k * slope).atan();
        (
            self.project(0.0, -0.52, 0.0),
            self.project(0.0, y, 0.0),
            self.project(dx * tilt, y + 0.53, dz * tilt),
        )
    }
}

fn backdrop(pix: &mut PixelFb) {
    let pal = theme::pal();
    fb::draw_cockpit_backdrop(pix);
    let ink = color_rgb(pal.secondary);
    let horizon = pix.h as f32 * 0.28;
    for y in 0..pix.h {
        let falloff = (1.0 - (y as f32 - horizon).abs() / (horizon * 0.7)).max(0.0);
        pix.blend_span_u8(y, 0, pix.w, ink, (24.0 * falloff * falloff) as u32);
    }
    pix.hline_1px(horizon as usize, ink, 0.28, 4);
    for i in 1..40 {
        let x = (pix.w * i / 40) as f32;
        let dy = if i % 5 == 0 { 4.0 } else { 1.5 };
        pix.line_aa(
            (x, horizon - dy),
            (x, horizon + dy),
            ink,
            0.5,
            0.0,
            0.42,
            false,
        );
    }
    stage::draw_chamber_frame(pix, color_rgb(pal.edge), ink);
}

fn draw_compass(pix: &mut PixelFb, last: &WaveSample, tick: u64, wide: bool) {
    plot::backdrop(pix, 844, 0, backdrop);
    let sea = Swell::new(pix.w as f32, pix.h as f32, last, tick);
    datum(pix, &sea);
    if wide {
        surface(pix, sea.grid::<28, 18>(), last.meters);
    } else {
        surface(pix, sea.grid::<18, 12>(), last.meters);
    }
    if let Some(deg) = last.from_deg {
        let (base, _, _) = sea.spar();
        let source = |p: Point| sea.project(p.0 * 1.32, -0.52, p.1 * 1.32);
        let amber = color_rgb(theme::pal().warn);
        for (a, b) in arrow(deg) {
            let tip = source(b);
            pix.line_aa(source(a), tip, amber, 1.35, 3.4, 1.0, true);
        }
        let tip = source(arrow(deg)[0].1);
        pix.dot_glow(tip.0, tip.1, amber, 1.8, 5.0, 0.95, true);
        pix.ring_aa(base.0, base.1, 4.0, amber, 0.65, 1.0, 0.9, true);
    }
    spar(pix, &sea);
}

fn datum(pix: &mut PixelFb, sea: &Swell) {
    let pal = theme::pal();
    let ink = color_rgb(pal.secondary);
    let center = sea.project(0.0, -0.52, 0.0);
    let radius = sea.cam.scale * 1.26;
    for (f, dash) in [(0.51, 2), (0.91, 1), (1.0, 0)] {
        stage::draw_ellipse_ring(
            pix,
            center,
            radius * f * sea.stretch,
            radius * f * sea.cam.sin_p,
            ink,
            0.74,
            0.85,
            dash,
        );
    }
    for deg in (0..360).step_by(10) {
        let (x, z) = bearing(deg)(0.0, 1.0);
        let at = |r| {
            (
                center.0 + (x * sea.cam.cos_y - z * sea.cam.sin_y) * radius * sea.stretch * r,
                center.1 + (x * sea.cam.sin_y + z * sea.cam.cos_y) * radius * sea.cam.sin_p * r,
            )
        };
        let major = deg.is_multiple_of(90);
        if major {
            pix.line_aa(center, at(1.0), ink, 0.55, 0.0, 0.4, false);
            let p = at(1.06);
            pix.pixel_blip(
                p.0,
                p.1,
                ink,
                color_rgb(if deg == 0 { pal.warn } else { pal.text }),
                2,
            );
        }
        pix.line_aa(
            at(if major { 0.84 } else { 0.95 }),
            at(1.02),
            ink,
            0.75,
            0.7,
            0.9,
            true,
        );
    }
}

fn shade(crest: f32, meters: f32) -> [u8; 3] {
    let pal = theme::pal();
    let mid = color_rgb(pal.secondary);
    let high = color_rgb(pal.primary);
    if crest > 0.82 && meters >= 1.5 {
        stage::lerp_rgb(high, color_rgb(pal.text), (crest - 0.82) / 0.18)
    } else if crest > 0.0 {
        stage::lerp_rgb(mid, high, crest)
    } else {
        stage::lerp_rgb(color_rgb(pal.night_bg), mid, crest + 1.0)
    }
}

fn surface<const X: usize, const Z: usize>(pix: &mut PixelFb, grid: [[Vertex; X]; Z], meters: f32) {
    for &[a, b] in grid[0].array_windows() {
        rib(pix, a, b, meters);
    }
    // Increasing z and decreasing x approach the camera. No depth sort or z-buffer.
    for [back, front] in grid.array_windows() {
        for i in (1..X).rev() {
            let [a, b, c, d] = [back[i], back[i - 1], front[i - 1], front[i]];
            let crest = (a.crest + b.crest + c.crest + d.crest) * 0.25;
            stage::fill_scan_quad(
                pix,
                [a.p, b.p, c.p, d.p],
                stage::scale_rgb(shade(crest, meters), a.depth),
                146,
            );
            rib(pix, b, c, meters);
            rib(pix, d, c, meters);
            if i == X - 1 {
                rib(pix, a, d, meters);
            }
        }
    }
}

fn rib(pix: &mut PixelFb, a: Vertex, b: Vertex, meters: f32) {
    let crest = (a.crest + b.crest) * 0.5;
    let foam = crest > 0.82 && meters >= 1.5;
    let ink = shade(crest.max(-0.54), meters);
    let glow = if foam { 2.6 } else { 0.0 };
    pix.line_aa(
        a.p,
        b.p,
        ink,
        if foam { 0.91 } else { 0.52 },
        glow,
        0.25 + a.depth * 0.69,
        true,
    );
}

fn spar(pix: &mut PixelFb, sea: &Swell) {
    let pal = theme::pal();
    let (datum, foot, head) = sea.spar();
    let (ink, hot, core) = (
        color_rgb(pal.secondary),
        color_rgb(pal.warn),
        color_rgb(pal.text),
    );
    let r = (sea.cam.scale * 0.064).clamp(2.5, 15.0);
    pix.line_aa(datum, foot, ink, 0.75, 1.3, 0.84, true);
    for i in 1..=3 {
        let radius = r * i as f32;
        pix.ring_aa(
            foot.0,
            foot.1,
            radius,
            ink,
            0.65,
            1.2,
            0.84 / i as f32,
            true,
        );
    }
    let collar = (
        foot.0 + (head.0 - foot.0) * 0.23,
        foot.1 + (head.1 - foot.1) * 0.23,
    );
    pix.line_aa(
        foot,
        head,
        color_rgb(pal.night_bg),
        r * 0.44,
        0.0,
        1.0,
        false,
    );
    pix.line_aa(foot, head, core, r * 0.16, 1.0, 0.94, false);
    pix.line_aa(foot, collar, hot, r * 0.54, 1.6, 1.0, false);
    stage::draw_ellipse_ring(pix, foot, r * 1.12, r * 0.44, core, 0.8, 0.91, 0);
    pix.dot_glow(head.0, head.1, hot, r * 0.38, r * 1.8, 0.96, true);
    pix.pixel_blip(head.0, head.1, hot, core, 3);
}

fn polar(pix: &mut PixelFb, report: &WaveReport, last: &WaveSample) {
    let pal = theme::pal();
    let r = (pix.h as f32 * 0.145).min(pix.w as f32 * 0.106);
    let (cx, cy) = (pix.w as f32 - 1.29 * r, 1.68 * r);
    let ink = color_rgb(pal.secondary);
    for f in [0.5, 1.0] {
        pix.ring_aa(cx, cy, r * f, ink, 0.62, 0.55, 0.82, false);
    }
    for deg in (0..360).step_by(45) {
        let (x, y) = bearing(deg)(0.0, r);
        pix.line_aa((cx, cy), (cx + x, cy + y), ink, 0.45, 0.0, 0.54, false);
    }
    let max = report
        .hours
        .iter()
        .flatten()
        .map(|s| s.meters)
        .fold(0.5_f32, f32::max);
    for (i, s) in report.hours.iter().enumerate() {
        let Some(s) = s else { continue };
        let Some(deg) = s.from_deg else { continue };
        let (x, y) = bearing(deg)(0.0, r * s.meters / max);
        let p = (cx + x, cy + y);
        pix.dot_glow(
            p.0,
            p.1,
            color_rgb(pal.primary),
            1.05,
            1.4,
            0.25 + i as f32 / 32.0,
            true,
        );
        if s.time == last.time {
            pix.line_aa((cx, cy), p, color_rgb(pal.warn), 0.74, 1.0, 0.97, true);
            pix.pixel_blip(p.0, p.1, color_rgb(pal.warn), color_rgb(pal.text), 2);
        }
    }
}

fn wire(g: &mut BrailleGrid, last: &WaveSample, tick: u64) {
    let sea = Swell::new(g.width() as f32, g.height() as f32, last, tick);
    let grid = sea.grid::<14, 9>();
    let pt = |(x, y): Point| (f64::from(x), f64::from(y));
    for line in &grid {
        for &[a, b] in line.array_windows() {
            let ink = if b.crest > 0.55 { MINT } else { theme::TEAL };
            g.line(pt(a.p), pt(b.p), ink, 2);
        }
    }
    for [back, front] in grid.array_windows() {
        for (a, b) in back.iter().zip(front) {
            g.line(pt(a.p), pt(b.p), GRID, 1);
        }
    }
    let (base, foot, head) = sea.spar();
    g.line(pt(base), pt(foot), theme::TEAL, 3);
    g.line(pt(foot), pt(head), TEXT, 4);
    g.ring(pt(head), 1.4, AMBER, 5);
    if let Some(deg) = last.from_deg {
        let source = |p: Point| pt(sea.project(p.0 * 1.32, -0.52, p.1 * 1.32));
        for (a, b) in arrow(deg) {
            g.line(source(a), source(b), AMBER, 5);
        }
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
            from_deg: Some((282.0 + 31.0 * ((x - 1.0) * 5.2).sin()).round() as u16),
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
    use crate::coastal_view::tests::{check_modes, frame, pixels, scene};
    use std::collections::BTreeMap;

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
        let rose = |sample: &WaveSample, tick| pixels(|pix| draw_compass(pix, sample, tick, false));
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

    fn snapshots(report: WaveReport) -> BTreeMap<String, Snapshot> {
        BTreeMap::from([(
            "wave".into(),
            Snapshot {
                wave: Some(Arc::new(report)),
                ..Default::default()
            },
        )])
    }

    #[test]
    fn wide_mesh_and_command_deck() {
        let snapshots = snapshots(report());
        let mut state = scene(&snapshots);
        state.ascii = false;
        for (w, h) in [(96, 24), (160, 50)] {
            let (text, panels) = frame(render, &state, w, h);
            assert_eq!(panels.len(), 2);
            assert!(panels[0].width < panels[1].width);
            for label in [
                "SWELL / 3D",
                "CALC L0 263.6 m",
                "Hs/L0 0.0057",
                "24H PEAK / MIN / MEAN",
                "1.50 m  /  1.50 m  /  1.50 m",
                NOTICE,
            ] {
                assert!(text.contains(label), "{label} at {w}x{h}");
            }
            assert_eq!(text.matches("282 degT  WNW").count(), 9);
        }
        state.reduced_color = true;
        assert!(frame(render, &state, 160, 50).0.contains("██"));
        state.ascii = true;
        assert!(frame(render, &state, 160, 50).0.contains("=="));
    }

    #[test]
    fn missing_bearing_freezes_the_entire_wide_ocean() {
        let mut r = report();
        let last = r.hours[23].as_mut().unwrap();
        last.from_deg = None;
        let last = *last;
        let sig = ocean_signature(&r, &last, 0, true);
        assert_eq!(sig, ocean_signature(&r, &last, 27, true));
        assert_ne!(sig, ocean_signature(&r, &last, 0, false));
        let expected = pixels(|pix| {
            backdrop(pix);
            let sea = Swell::new(pix.w as f32, pix.h as f32, &last, 0);
            datum(pix, &sea);
            surface(pix, sea.grid::<28, 18>(), last.meters);
            spar(pix, &sea);
        });
        assert!(expected == pixels(|pix| draw_compass(pix, &last, 27, true)));
        r.hours[0] = None;
        assert_ne!(sig, ocean_signature(&r, &last, 0, true));
    }

    #[test]
    fn polar_track_uses_reported_bearings_and_highlights_latest() {
        let mut r = report();
        let track = |r: &WaveReport| {
            let mut pix = PixelFb::default();
            pix.resize_clear(289, 121);
            polar(&mut pix, r, r.hours[23].as_ref().unwrap());
            pix.rgba
        };
        let latest = track(&r);
        r.hours[23].as_mut().unwrap().from_deg = None;
        let history = track(&r);
        assert!(latest != history);
        for sample in r.hours.iter_mut().flatten() {
            sample.from_deg = None;
        }
        let rings = track(&r);
        assert!(history != rings);
        assert!(rings.iter().any(|&v| v != 0));
    }

    #[test]
    fn whitecaps_and_all_sixteen_bearings() {
        let pal = theme::pal();
        assert_eq!(shade(1.0, 1.49), color_rgb(pal.primary));
        assert_eq!(shade(1.0, 1.5), color_rgb(pal.text));
        assert_eq!(shade(0.8, 1.5), shade(0.8, 1.49));
        let mut s = report().hours[23].unwrap();
        for (i, name) in "N NNE NE ENE E ESE SE SSE S SSW SW WSW W WNW NW NNW"
            .split_whitespace()
            .enumerate()
        {
            let degrees = (i * 45 / 2) as u16;
            s.from_deg = Some(degrees);
            assert_eq!(direction(&s), format!("{degrees:03} degT  {name}"));
        }
    }

    #[test]
    fn unavailable_period_skips_derived_values_and_keeps_mesh_finite() {
        for period in [
            None,
            Some(0.0),
            Some(-1.0),
            Some(f32::INFINITY),
            Some(f32::NAN),
        ] {
            let mut r = report();
            let last = r.hours[23].as_mut().unwrap();
            last.dom_period = period;
            let sea = Swell::new(289.0, 121.0, last, 4);
            assert_eq!(sea.k, 6.0);
            let snapshots = snapshots(r);
            let (text, _) = frame(render, &scene(&snapshots), 96, 24);
            assert!(text.contains("No dominant period"));
            assert!(!text.contains("CALC L0"));
            assert!(!text.contains("Hs/L0"));
        }
    }

    #[test]
    fn empty_hours_do_not_create_panels() {
        let snapshots = snapshots(WaveReport {
            hours: [None; 24],
            ..report()
        });
        let mut state = scene(&snapshots);
        state.ascii = false;
        let (text, panels) = frame(render, &state, 96, 24);
        assert!(text.contains("No buoy observations in 24h"));
        assert!(panels.is_empty());
    }

    #[test]
    fn compact_live_status_and_height_chart_survive_refresh_errors() {
        let mut snapshots = snapshots(report());
        snapshots.get_mut("wave").unwrap().error = Some("timeout".into());
        let mut state = scene(&snapshots);
        state.demo = false;
        state.ascii = false;
        for (w, h) in [(24, 9), (38, 13), (48, 10), (40, 14), (44, 18)] {
            let (text, panels) = frame(render, &state, w, h);
            assert!(!panels.is_empty());
            assert!(text.contains("Last poll"));
            assert!(text.contains("CACHED"));
            assert!(text.contains("WAVE HEIGHT 1.5 m"));
            if w == 40 {
                assert!(
                    text.lines()
                        .nth(1)
                        .unwrap()
                        .contains("CACHED / 23:00Z / 29998620 min old")
                );
                assert!(text.lines().nth(2).unwrap().starts_with("WAVE HEIGHT"));
            }
        }
        snapshots.get_mut("wave").unwrap().error = None;
        let mut state = scene(&snapshots);
        state.demo = false;
        let (text, _) = frame(render, &state, 40, 14);
        assert!(text.contains("STALE / 23:00Z / 29998620 min old"));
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
