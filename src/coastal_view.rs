//! Coastal Signal: UTC-aligned observed and predicted water levels.
use crate::{
    holo::{
        self,
        braille::{BrailleGrid, with_braille},
        color_rgb,
        fb::PixelFb,
        kitty,
    },
    model::{CoastalReport, CoastalSample, Snapshot},
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MINT, MUTED, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::sync::Arc;

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let snap = state.snapshots.get("coastal");
    let Some((snap, report)) = snap.and_then(|s| Some((s, s.coastal.as_deref()?))) else {
        let message = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for NOAA CO-OPS");
        write(
            buf,
            row(area, 0),
            &plot::source(message, state.ascii),
            fg(MUTED),
        );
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
    readout(buf, area, state, snap, report, last);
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
    let strip = area.width >= 90 && area.height >= 20;
    let axis_y = area.height - 1 - u16::from(strip);
    let bounds = Rect::new(area.x, area.y + 5, area.width, axis_y - 5);
    chart(buf, bounds, state, report.start, end, forecast, samples);
    axis(buf, row(area, axis_y), report.start, end, forecast);
    if strip {
        telemetry(buf, row(area, axis_y + 1), &report.samples[..history_len]);
    }
}

fn readout(
    buf: &mut Buffer,
    area: Rect,
    state: &SceneState,
    snap: &Snapshot,
    report: &CoastalReport,
    last: &CoastalSample,
) {
    let observed = last.observed.unwrap_or_default();
    let title = format!(
        "{} / {}",
        plot::source(&report.station, state.ascii),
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
        right(buf, axis, "Window end", fg(MUTED));
    }
}

fn telemetry(buf: &mut Buffer, area: Rect, samples: &[CoastalSample]) {
    let mut high = f64::NEG_INFINITY;
    let mut low = f64::INFINITY;
    let mut peak = None;
    for s in samples {
        if let Some(level) = s.observed {
            high = high.max(level);
            low = low.min(level);
            if let Some(tide) = s.predicted {
                peak = Some(peak.map_or(level - tide, |p: f64| p.max(level - tide)));
            }
        }
    }
    let surge = peak.map_or_else(|| "--".into(), |p| format!("{p:+.2} m"));
    theme::fill(buf, area, BAR);
    let field = area.width / 4;
    for (i, (label, ink)) in [
        (format!("24h HIGH {high:.2} m"), MINT),
        (format!("24h LOW {low:.2} m"), theme::TEAL),
        (format!("PEAK SURGE {surge}"), AMBER),
        ("DATUM MLLW".to_owned(), TEXT),
    ]
    .into_iter()
    .enumerate()
    {
        write(
            buf,
            Rect::new(area.x + i as u16 * field, area.y, field, 1),
            &label,
            bold(ink),
        );
    }
}

// NOAA CO-OPS normalizes both series onto six-minute slots.
const STEP: u64 = 360;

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
    let axes = plot::Axes {
        start,
        end,
        min,
        scale,
    };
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
    if !state.ascii
        && !state.reduced_color
        && kitty::is_active()
        && kitty::render_panel_raw(graph, signature(axes, forecast, samples), |pix| {
            draw_tides(pix, axes, forecast, samples);
        })
    {
        holo::register_rect(graph);
        return;
    }
    with_braille(graph, buf, state.ascii, state.reduced_color, |grid| {
        tide_braille(grid, axes, forecast, samples);
    });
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
    if axes.contains_zero() {
        pix.hline_1px(
            grid.y(0.0).round() as usize,
            color_rgb(pal.secondary),
            0.8,
            1,
        );
    }
    if let Some(cut) = forecast {
        let x = grid.x(cut);
        let left = x.round() as usize;
        pix.fill_rect_over(left, 0, pix.w.saturating_sub(left), pix.h, amber, 0.10);
        pix.line_aa((x, 0.0), (x, pix.h as f32), amber, 0.8, 4.0, 0.95, true);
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
            braille::BrailleGrid,
            color_rgb,
            fb::{self, PixelFb},
        },
        theme,
    };
    use ratatui::style::Color;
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
            let pad = (pix.w.min(pix.h) as f32 * 0.12).min(7.0);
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

    pub fn check_modes(
        key: &str,
        snapshot: Snapshot,
        draw: fn(&mut Buffer, Rect, &SceneState),
        panels: usize,
        label: &str,
    ) {
        let snapshots = BTreeMap::from([(key.to_owned(), snapshot)]);
        let mut state = SceneState {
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
            accent: MINT,
            ascii: true,
            reduced_color: false,
            reactive: false,
            snapshots: &snapshots,
        };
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
    fn coastal_ascii_tiny_and_gpu() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        check_modes("coastal", snap, render, 1, "PEAK SURGE");
    }
}
