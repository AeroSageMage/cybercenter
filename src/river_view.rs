//! River Gauge: independent time-aligned flow and height traces.
use crate::{
    coastal_view::plot,
    config::RIVER_DEFAULT_STATION,
    holo::{self, braille::with_braille, color_rgb, fb::PixelFb, kitty},
    model::{RiverReport, RiverSample, Snapshot},
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::sync::Arc;

pub(crate) fn render(buf: &mut Buffer, area: Rect, ctx: &SceneState) {
    let source = ctx.snapshots.get("river");
    let Some((snap, report)) = source.and_then(|s| Some((s, s.river.as_deref()?))) else {
        let note = source
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for USGS gauge");
        write(buf, row(area, 0), &plot::source(note, ctx.ascii), fg(MUTED));
        return;
    };
    let name = if report.site.strip_prefix("USGS-") == Some(RIVER_DEFAULT_STATION) {
        "POTOMAC / LITTLE FALLS"
    } else {
        &report.site
    };
    let title = format!("{name} / {}", if ctx.demo { "DEMO" } else { "USGS" });
    write(
        buf,
        row(area, 0),
        &plot::source(&title, ctx.ascii),
        bold(TEAL),
    );
    readout(buf, row(area, 1), &report.flow, ctx, ("FLOW", "cfs"));
    readout(buf, row(area, 2), &report.height, ctx, ("HEIGHT", "ft"));
    let note = if ctx.demo {
        "Simulated data"
    } else if snap.error.is_some() {
        "Cached readings / refresh failed"
    } else {
        "Measured at the gauge / 24h UTC"
    };
    write(buf, row(area, 3), note, fg(MUTED));
    if area.height < 8 || area.width < 26 {
        return;
    }
    let bounds = Rect::new(area.x, area.y + 4, area.width, area.height - 4);
    charts(buf, bounds, ctx, report);
}

fn readout(
    buf: &mut Buffer,
    area: Rect,
    samples: &[RiverSample],
    ctx: &SceneState,
    labels: (&str, &str),
) {
    let (kind, unit) = labels;
    let Some(s) = samples.last() else {
        write(buf, area, &format!("{kind} unavailable"), fg(MUTED));
        return;
    };
    let age = ctx.clock.saturating_sub(s.time) / 60;
    let status = if ctx.demo {
        ""
    } else if age > 90 {
        " / stale"
    } else if s.provisional {
        " / provisional"
    } else {
        ""
    };
    let time = s.time / 60;
    write(
        buf,
        area,
        &format!(
            "{kind} {:.2} {unit} @ {:02}:{:02}Z{status}",
            s.value,
            time / 60 % 24,
            time % 60
        ),
        fg(if !ctx.demo && age > 90 { AMBER } else { TEXT }),
    );
}

#[derive(Clone, Copy)]
enum Channel {
    Flow,
    Height,
}

impl Channel {
    fn series(self, report: &RiverReport) -> &[RiverSample] {
        match self {
            Self::Flow => &report.flow,
            Self::Height => &report.height,
        }
    }

    fn label(self) -> (&'static str, Color) {
        match self {
            Self::Flow => ("STREAMFLOW (cfs)", MINT),
            Self::Height => ("GAUGE HEIGHT (ft)", TEAL),
        }
    }

    fn signature(self, report: &RiverReport) -> u64 {
        let mut data = holo::Signature::new();
        for s in self.series(report) {
            data.push(s.time);
            data.push(s.value.to_bits());
            data.push(u64::from(s.provisional));
        }
        let domain = match self {
            Self::Flow => 814,
            Self::Height => 815,
        };
        holo::sig_hash(&[
            domain,
            report.start,
            report.end,
            data.finish(),
            holo::palette_hash(theme::pal()) as u64,
        ])
    }
}

fn charts(buf: &mut Buffer, r: Rect, ctx: &SceneState, report: &RiverReport) {
    let wide = r.width >= 70;
    let mut draw = |area, channel| chart(buf, area, ctx, report, channel, wide);
    if report.flow.is_empty() {
        draw(r, Channel::Height);
    } else if report.height.is_empty() {
        draw(r, Channel::Flow);
    } else if wide {
        let w = r.width / 2;
        draw(Rect { width: w - 1, ..r }, Channel::Flow);
        draw(
            Rect::new(r.x + w, r.y, r.width - w, r.height),
            Channel::Height,
        );
    } else if r.height >= 10 {
        let h = r.height / 2;
        draw(Rect { height: h, ..r }, Channel::Flow);
        draw(
            Rect::new(r.x, r.y + h, r.width, r.height - h),
            Channel::Height,
        );
    } else {
        draw(r, Channel::Flow);
    }
}

fn stats_header(
    buf: &mut Buffer,
    r: Rect,
    title: &str,
    series: &[RiverSample],
    min: f64,
    max: f64,
) -> u16 {
    let avg = series.iter().map(|s| s.value).sum::<f64>() / series.len() as f64;
    let width = usize::from(r.width);
    let mut stats = format!("MIN {min:.2}  AVG {avg:.2}  PEAK {max:.2}");
    if title.len() + stats.len() >= width {
        stats = format!("MIN {min:.0} AVG {avg:.0} PEAK {max:.0}");
    }
    if stats.len() > width {
        stats = format!("MIN {min:.1e} AVG {avg:.1e} PEAK {max:.1e}");
    }
    if stats.len() > width {
        return 0;
    }
    let extra = u16::from(title.len() + stats.len() >= width);
    if extra > 0 {
        theme::fill(buf, row(r, 1), BAR);
    }
    right(buf, row(r, extra), &stats, fg(TEXT));
    extra
}

fn chart(
    buf: &mut Buffer,
    mut r: Rect,
    ctx: &SceneState,
    report: &RiverReport,
    channel: Channel,
    wide: bool,
) {
    let series = channel.series(report);
    let (title, color) = channel.label();
    theme::fill(buf, row(r, 0), BAR);
    write(buf, row(r, 0), title, bold(color));
    if series.is_empty() || r.height < 4 {
        return;
    }
    let (min, max) = series
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| {
            (a.min(s.value), b.max(s.value))
        });
    if wide {
        let extra = stats_header(buf, r, title, series, min, max);
        r.y += extra;
        r.height -= extra;
    }
    let scale = (max - min).max(0.05);
    let axes = plot::Axes {
        start: report.start,
        end: report.end,
        min,
        scale,
    };
    let labels = 8;
    write(
        buf,
        Rect {
            width: labels,
            ..row(r, 1)
        },
        &format!("{:.1}", min + scale),
        fg(MUTED),
    );
    if r.height >= 4 {
        write(
            buf,
            Rect {
                width: labels,
                ..row(r, r.height - 2)
            },
            &format!("{min:.1}"),
            fg(MUTED),
        );
    }
    write(buf, row(r, r.height - 1), "24h back", fg(MUTED));
    right(buf, row(r, r.height - 1), "Window end", fg(MUTED));
    let plot = Rect::new(r.x + labels, r.y + 1, r.width - labels, r.height - 2);
    if !ctx.ascii
        && !ctx.reduced_color
        && kitty::is_active()
        && kitty::render_panel_raw(plot, channel.signature(report), |pix| {
            hydrograph(pix, axes, channel, series, max);
        })
    {
        holo::register_rect(plot);
        return;
    }
    with_braille(plot, buf, ctx.ascii, ctx.reduced_color, |g| {
        g.grid_hline((g.height() - 1.0) / 2.0, GRID, 4);
        axes.braille(g, readings(series), gap_limit(series), color);
    });
}

fn readings(series: &[RiverSample]) -> impl Iterator<Item = (u64, f64)> + '_ {
    series.iter().map(|s| (s.time, s.value))
}

fn gap_limit(series: &[RiverSample]) -> u64 {
    series
        .windows(2)
        .map(|pair| pair[1].time.saturating_sub(pair[0].time))
        .filter(|&gap| gap > 0)
        .min()
        .unwrap_or(900)
        .saturating_mul(3)
        .clamp(900, 7200)
}

fn hydrograph(
    pix: &mut PixelFb,
    axes: plot::Axes,
    channel: Channel,
    series: &[RiverSample],
    peak: f64,
) {
    let pal = theme::pal();
    let ink = color_rgb(match channel {
        Channel::Flow => pal.primary,
        Channel::Height => pal.secondary,
    });
    let grid = axes.backdrop(pix);
    grid.peak(pix, peak);
    grid.trace(pix, readings(series), gap_limit(series), ink, false);
}

pub(crate) fn demo(snap: &mut Snapshot) {
    const END: u64 = 1_791_072_000;
    const START: u64 = END - 86_400;
    let stream = |scale: f64, base: f64| {
        (0..=288)
            .filter(|i| !(123..140).contains(i))
            .map(|i| {
                let t = i as f64;
                RiverSample {
                    time: START + i * 300,
                    value: base
                        + scale
                            * (0.70 * (-((t - 202.0) / 69.0).powi(2)).exp()
                                + 0.08 * (t / 14.0).sin()),
                    provisional: true,
                }
            })
            .collect()
    };
    snap.lines.push("Potomac / Little Falls".into());
    snap.river = Some(Arc::new(RiverReport {
        site: format!("USGS-{RIVER_DEFAULT_STATION}"),
        start: START,
        end: END,
        flow: stream(6400.0, 9600.0),
        height: stream(2.2, 4.1),
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coastal_view::tests::{check_modes, pixels};

    #[test]
    fn both_channels_draw_and_cache_independently() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let r = Arc::make_mut(snap.river.as_mut().unwrap());
        let chart = |channel: Channel| {
            let series = channel.series(r);
            let min = series.iter().map(|s| s.value).fold(f64::INFINITY, f64::min);
            let peak = series
                .iter()
                .map(|s| s.value)
                .fold(f64::NEG_INFINITY, f64::max);
            let axes = plot::Axes {
                start: r.start,
                end: r.end,
                min,
                scale: peak - min,
            };
            assert_eq!(gap_limit(series), 900);
            pixels(|pix| hydrograph(pix, axes, channel, series, peak))
        };
        assert!(chart(Channel::Flow) != chart(Channel::Height));
        let flow = Channel::Flow.signature(r);
        let height = Channel::Height.signature(r);
        r.flow[46].value += 1.0;
        assert_ne!(flow, Channel::Flow.signature(r));
        assert_eq!(height, Channel::Height.signature(r));
    }

    #[test]
    fn river_ascii_tiny_and_gpu() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        check_modes("river", snap, render, 2, "PEAK");
    }
}
