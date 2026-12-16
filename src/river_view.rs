//! River Gauge: independent time-aligned flow and height traces.
use crate::{
    config::RIVER_DEFAULT_STATION,
    holo::braille::with_braille,
    model::{RiverReport, RiverSample, Snapshot},
    scenes::SceneState,
    theme::{AMBER, BAR, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::sync::Arc;

pub(crate) fn render(buf: &mut Buffer, area: Rect, ctx: &SceneState) {
    let source = ctx.snapshots.get("river");
    let Some((snap, report)) = source.and_then(|s| Some((s, s.river.as_deref()?))) else {
        let note = source
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for USGS gauge");
        write(buf, row(area, 0), note, fg(MUTED));
        return;
    };
    let name = if report.site.strip_prefix("USGS-") == Some(RIVER_DEFAULT_STATION) {
        "POTOMAC / LITTLE FALLS"
    } else {
        &report.site
    };
    let title = format!("{name} / {}", if ctx.demo { "DEMO" } else { "USGS" });
    write(buf, row(area, 0), &title, bold(TEAL));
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

fn charts(buf: &mut Buffer, r: Rect, ctx: &SceneState, report: &RiverReport) {
    let flow = (&report.flow[..], "STREAMFLOW (cfs)", MINT);
    let height = (&report.height[..], "GAUGE HEIGHT (ft)", TEAL);
    if flow.0.is_empty() || height.0.is_empty() {
        chart(
            buf,
            r,
            ctx,
            report,
            if flow.0.is_empty() { height } else { flow },
        );
    } else if r.width >= 70 {
        let w = r.width / 2;
        chart(buf, Rect { width: w - 1, ..r }, ctx, report, flow);
        chart(
            buf,
            Rect::new(r.x + w, r.y, r.width - w, r.height),
            ctx,
            report,
            height,
        );
    } else if r.height >= 10 {
        let h = r.height / 2;
        chart(buf, Rect { height: h, ..r }, ctx, report, flow);
        chart(
            buf,
            Rect::new(r.x, r.y + h, r.width, r.height - h),
            ctx,
            report,
            height,
        );
    } else {
        chart(buf, r, ctx, report, flow);
    }
}

fn chart(
    buf: &mut Buffer,
    r: Rect,
    ctx: &SceneState,
    report: &RiverReport,
    channel: (&[RiverSample], &str, Color),
) {
    let (series, title, color) = channel;
    crate::theme::fill(buf, row(r, 0), BAR);
    write(buf, row(r, 0), title, bold(color));
    if series.is_empty() || r.height < 4 {
        return;
    }
    let (min, max) = series
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| {
            (a.min(s.value), b.max(s.value))
        });
    let scale = (max - min).max(0.05);
    let span = report.end.saturating_sub(report.start).max(1) as f64;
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
    write(
        buf,
        Rect {
            width: labels,
            ..row(r, r.height - 2)
        },
        &format!("{min:.1}"),
        fg(MUTED),
    );
    write(buf, row(r, r.height - 1), "24h back", fg(MUTED));
    right(buf, row(r, r.height - 1), "Window end", fg(MUTED));
    let plot = Rect::new(r.x + labels, r.y + 1, r.width - labels, r.height - 2);
    let gap_limit = series
        .windows(2)
        .map(|pair| pair[1].time.saturating_sub(pair[0].time))
        .filter(|&gap| gap > 0)
        .min()
        .unwrap_or(900)
        .saturating_mul(3)
        .clamp(900, 7200);
    with_braille(plot, buf, ctx.ascii, ctx.reduced_color, |g| {
        let (w, h) = (g.width() - 1.0, g.height() - 1.0);
        g.grid_hline(h / 2.0, GRID, 4);
        let mut previous = None;
        for s in series {
            let xy = (
                s.time.saturating_sub(report.start) as f64 / span * w,
                (1.0 - (s.value - min) / scale) * h,
            );
            if let Some((time, prev)) = previous
                && s.time.saturating_sub(time) <= gap_limit
            {
                g.line(prev, xy, color, 4);
            } else {
                g.dot(xy.0, xy.1, color, 4);
            }
            previous = Some((s.time, xy));
        }
    });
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
