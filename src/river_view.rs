//! USGS observations, a relative-flow schematic and synchronized hydrographs.
use crate::{
    coastal_view::plot,
    config::RIVER_DEFAULT_STATION,
    holo::{
        self,
        braille::with_braille,
        cache, color_rgb,
        fb::{self, PixelFb},
        kitty, pip, stage25d as stage,
    },
    model::{RiverReport, RiverSample, Snapshot},
    scenes::SceneState,
    theme::{self, BAR, GRID, MUTED, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{cell::RefCell, sync::Arc};

type Point = (f32, f32);
const CHANNELS: [Channel; 2] = [Channel::Flow, Channel::Height];

pub(crate) fn render(buf: &mut Buffer, area: Rect, ctx: &SceneState) {
    let source = ctx.snapshots.get("river");
    let Some(report) = source
        .and_then(|s| s.river.as_deref())
        .filter(|r| !r.flow.is_empty() || !r.height.is_empty())
    else {
        let note = source
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for USGS gauge");
        write(buf, row(area, 0), &plot::source(note, ctx.ascii), fg(MUTED));
        return;
    };
    let failed = source.is_some_and(|s| s.error.is_some());
    header(buf, row(area, 0), ctx, report, failed);
    if area.width < 40 || area.height < 12 {
        indicators(
            buf,
            Rect::new(
                area.x,
                area.y.saturating_add(1),
                area.width,
                area.height.saturating_sub(1),
            ),
            ctx,
            report,
            failed,
        );
        return;
    }
    let sig = signature(report);
    if area.width >= 96 && area.height >= 24 {
        cockpit(buf, area, ctx, report, sig, failed);
    } else {
        tile(buf, area, ctx, report, sig);
    }
}

#[derive(Clone, Copy)]
enum Channel {
    Flow,
    Height,
}

impl Channel {
    fn series(self, r: &RiverReport) -> &[RiverSample] {
        match self {
            Self::Flow => &r.flow,
            Self::Height => &r.height,
        }
    }
    fn label(self) -> (&'static str, Color) {
        let pal = theme::pal();
        match self {
            Self::Flow => ("STREAMFLOW (cfs)", pal.primary),
            Self::Height => ("GAUGE HEIGHT (ft)", pal.secondary),
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Flow => "FLOW",
            Self::Height => "HEIGHT",
        }
    }
    fn unit(self) -> &'static str {
        match self {
            Self::Flow => "cfs",
            Self::Height => "ft",
        }
    }
    fn current(self, r: &RiverReport) -> String {
        let key = self.key();
        self.series(r).last().map_or_else(
            || format!("{key} unavailable"),
            |s| format!("{key} {:.2} {}", s.value, self.unit()),
        )
    }
    fn signature(self, r: &RiverReport) -> u64 {
        let mut data = holo::Signature::new();
        data.push(self.series(r).len() as u64);
        for s in self.series(r) {
            data.push(s.time);
            data.push(s.value.to_bits());
            data.push(u64::from(s.provisional));
        }
        data.finish()
    }
}

fn signature(r: &RiverReport) -> u64 {
    holo::sig_hash(&[
        814,
        r.start,
        r.end,
        Channel::Flow.signature(r),
        Channel::Height.signature(r),
        holo::palette_hash(theme::pal()) as u64,
    ])
}

#[derive(Clone, Copy)]
struct Stats {
    min: f64,
    avg: f64,
    peak: f64,
}

impl Stats {
    fn of(data: &[RiverSample]) -> Option<Self> {
        let first = data.first()?.value;
        let mut stats = Self {
            min: first,
            peak: first,
            avg: 0.0,
        };
        for item in data {
            stats.min = stats.min.min(item.value);
            stats.peak = stats.peak.max(item.value);
            stats.avg += item.value;
        }
        stats.avg /= data.len() as f64;
        Some(stats)
    }
    fn fraction(self, value: f64) -> f32 {
        if self.peak == self.min {
            0.5
        } else {
            ((value - self.min) / (self.peak - self.min)) as f32
        }
    }
    fn axes(self, r: &RiverReport) -> plot::Axes {
        let range = self.peak - self.min;
        let scale = if range == 0.0 { 1.0 } else { range };
        plot::Axes {
            start: r.start,
            end: r.end,
            min: self.min - (scale - range) / 2.0,
            scale,
        }
    }
}

fn clock(s: &RiverSample) -> String {
    format!("{:02}:{:02}Z", s.time / 3600 % 24, s.time / 60 % 60)
}

fn quality(s: &RiverSample, ctx: &SceneState, failed: bool) -> &'static str {
    if failed {
        "stale"
    } else if ctx.demo {
        "simulated"
    } else if ctx.clock.saturating_sub(s.time) > 5400 {
        "stale"
    } else if s.provisional {
        "provisional"
    } else {
        "approved"
    }
}

fn header_status(
    ctx: &SceneState,
    report: &RiverReport,
    failed: bool,
    room: usize,
) -> &'static str {
    let status = CHANNELS
        .into_iter()
        .filter_map(|c| c.series(report).last())
        .map(|s| quality(s, ctx, failed))
        .max_by_key(|q| match *q {
            "stale" => 2,
            "provisional" => 1,
            _ => 0,
        })
        .unwrap_or("");
    let failure = "stale / refresh failed";
    if failed && failure.chars().count() <= room {
        failure
    } else if status == "provisional" && status.chars().count() > room {
        "prov"
    } else {
        status
    }
}

fn header(buf: &mut Buffer, r: Rect, ctx: &SceneState, report: &RiverReport, failed: bool) {
    let name = if report.site.strip_prefix("USGS-") == Some(RIVER_DEFAULT_STATION) {
        "POTOMAC / LITTLE FALLS"
    } else {
        &report.site
    };
    let title = format!("{name} / {}", if ctx.demo { "DEMO" } else { "USGS" });
    let room = usize::from(r.width).saturating_sub(title.chars().count() + 1);
    let status = header_status(ctx, report, failed, room);
    let status_width = status.chars().count();
    let show_status = status_width <= room || (failed && r.width >= 40);
    let mut title_area = r;
    if show_status {
        title_area.width = r.width.saturating_sub(status_width as u16 + 1);
    }
    theme::fill(buf, r, BAR);
    write(
        buf,
        title_area,
        &plot::source(&title, ctx.ascii),
        bold(theme::pal().secondary),
    );
    if show_status {
        let color = if status.starts_with("stale") {
            theme::pal().warn
        } else {
            TEXT
        };
        right(buf, r, status, fg(color));
    }
}

fn indicators(buf: &mut Buffer, r: Rect, ctx: &SceneState, report: &RiverReport, failed: bool) {
    for (i, c) in CHANNELS.into_iter().enumerate() {
        let line = row(r, i as u16);
        let (_, ink) = c.label();
        let data = c.series(report);
        write(buf, line, &c.current(report), bold(ink));
        if let Some(s) = data.last()
            && r.width >= 40
        {
            let label = format!("{} / {}", clock(s), quality(s, ctx, failed));
            right(buf, line, &label, fg(MUTED));
        }
        if let Some(stats) = Stats::of(data) {
            let name = if i == 0 { "FLOW" } else { "STAGE" };
            let label = format!(
                "24H {name}  MIN {:.2}  AVG {:.2}  PEAK {:.2}",
                stats.min, stats.avg, stats.peak
            );
            write(buf, row(r, i as u16 + 2), &label, fg(TEXT));
        }
    }
    if r.height > 4 {
        recent(buf, Rect::new(r.x, r.y + 4, r.width, r.height - 4), report);
    }
}

fn cockpit(
    buf: &mut Buffer,
    r: Rect,
    ctx: &SceneState,
    report: &RiverReport,
    sig: u64,
    failed: bool,
) {
    let w = r.width * 42 / 100;
    let left = Rect::new(r.x, r.y + 1, w, r.height - 1);
    hero(buf, left, ctx, report, sig, true);
    let x = left.right() + 1;
    let width = r.width - w - 1;
    let log = (r.height / 5).clamp(5, 10);
    indicators(buf, Rect::new(x, left.y, width, 4), ctx, report, failed);
    let chart = Rect::new(x, left.y + 4, width, r.height - 5 - log);
    charts(buf, chart, ctx, report, sig);
    recent(buf, Rect::new(x, chart.bottom(), width, log), report);
}

fn tile(buf: &mut Buffer, r: Rect, ctx: &SceneState, report: &RiverReport, sig: u64) {
    let line = row(r, 1);
    write(
        buf,
        line,
        &Channel::Flow.current(report),
        bold(theme::pal().primary),
    );
    right(
        buf,
        line,
        &Channel::Height.current(report),
        bold(theme::pal().secondary),
    );
    let h = (r.height - 2) * 53 / 100;
    let upper = Rect::new(r.x, r.y + 2, r.width, h);
    hero(buf, upper, ctx, report, sig, upper.height >= 16);
    charts(
        buf,
        Rect::new(r.x, upper.bottom(), r.width, r.height - h - 2),
        ctx,
        report,
        sig,
    );
}

fn recent(buf: &mut Buffer, r: Rect, report: &RiverReport) {
    theme::fill(buf, row(r, 0), BAR);
    let title = if r.width >= 56 {
        "RECENT GAUGING SAMPLES / UTC     P = provisional"
    } else {
        "RECENT / UTC   P = provisional"
    };
    write(buf, row(r, 0), title, bold(TEXT));
    for (i, channel) in CHANNELS.into_iter().enumerate() {
        let width = r.width / 2;
        let col = Rect::new(r.x + i as u16 * width, r.y, width, r.height);
        let series = channel.series(report);
        let (label, ink) = channel.label();
        write(buf, row(col, 1), label, fg(ink));
        for (j, s) in series
            .iter()
            .rev()
            .take(r.height.saturating_sub(3) as usize)
            .enumerate()
        {
            let flag = if s.provisional { "P" } else { " " };
            let text = format!("{} {:>10.2} {flag}", clock(s), s.value);
            write(buf, row(col, j as u16 + 2), &text, fg(TEXT));
        }
        if r.height >= 3 {
            let limit = gap_limit(series);
            let gaps = series
                .windows(2)
                .filter(|p| p[1].time.saturating_sub(p[0].time) > limit)
                .count();
            let unit = if gaps == 1 { "gap" } else { "gaps" };
            let integrity = format!("{} samples / {gaps} {unit}", series.len());
            write(buf, row(col, r.height - 1), &integrity, fg(MUTED));
        }
    }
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

fn readings(series: &[RiverSample]) -> impl Iterator<Item = (u64, f64)> + '_ {
    series.iter().map(|s| (s.time, s.value))
}

fn charts(buf: &mut Buffer, r: Rect, ctx: &SceneState, report: &RiverReport, sig: u64) {
    let gutter = 19;
    let panel = Rect::new(r.x + gutter, r.y, r.width - gutter, r.height - 1);
    if !ctx.ascii && !ctx.reduced_color && kitty::render_panel_raw(panel, sig, |p| dual(p, report))
    {
        holo::register_rect(panel);
    } else {
        text_charts(buf, panel, ctx, report);
    }
    for (i, c) in CHANNELS.into_iter().enumerate() {
        let half = panel.height / 2;
        let labels = Rect::new(
            r.x,
            r.y + i as u16 * half,
            gutter,
            half + if i == 1 { panel.height % 2 } else { 0 },
        );
        chart_scale(buf, labels, c, report);
    }
    let axis = row(r, r.height - 1);
    write(buf, axis, "24h back", fg(MUTED));
    right(buf, axis, "Window end", fg(MUTED));
    if panel.width >= 48 {
        for i in 1..4 {
            let x = panel.x + panel.width * i / 4 - 2;
            write(
                buf,
                Rect::new(x, axis.y, 4, 1),
                &format!("-{}h", 24 - 6 * i),
                fg(MUTED),
            );
        }
    }
}

fn chart_scale(buf: &mut Buffer, r: Rect, c: Channel, report: &RiverReport) {
    let (label, ink) = c.label();
    write(buf, row(r, 0), label, bold(ink));
    let Some(stats) = Stats::of(c.series(report)) else {
        write(buf, row(r, 1), "unavailable", fg(MUTED));
        return;
    };
    let mut tick = |y, name: &str, v: f64, color| {
        write(buf, row(r, y), &format!("{name:<4} {v:.2}"), fg(color));
    };
    tick(1, "PEAK", stats.peak, TEXT);
    if r.height >= 3 {
        tick(r.height - 1, "MIN", stats.min, TEXT);
    }
    if r.height >= 5 {
        tick(r.height / 2, "50%", (stats.peak + stats.min) * 0.5, TEXT);
    }
    if r.height >= 9 {
        let quarter = (stats.peak - stats.min) * 0.25;
        tick(r.height / 4, "75%", stats.peak - quarter, MUTED);
        tick(3 * r.height / 4, "25%", stats.min + quarter, MUTED);
    }
}

fn text_charts(buf: &mut Buffer, panel: Rect, ctx: &SceneState, report: &RiverReport) {
    for (i, c) in CHANNELS.into_iter().enumerate() {
        let data = c.series(report);
        let Some(stats) = Stats::of(data) else {
            continue;
        };
        let top = panel.y + panel.height * i as u16 / 2;
        let bottom = panel.y + panel.height * (i as u16 + 1) / 2;
        let area = Rect::new(panel.x, top, panel.width, bottom - top);
        with_braille(area, buf, ctx.ascii, ctx.reduced_color, |g| {
            for tick in 1..4 {
                g.grid_vline((g.width() - 1.0) * tick as f64 / 4.0, GRID, 3);
            }
            g.grid_hline(0.0, GRID, 3);
            stats
                .axes(report)
                .braille(g, readings(data), gap_limit(data), c.label().1);
        });
    }
}

// Reuse the shared gap-aware chart renderer, compositing both panes in one Kitty slot.
fn dual(pix: &mut PixelFb, r: &RiverReport) {
    thread_local! {static PANE:RefCell<PixelFb>=RefCell::new(PixelFb::default());}
    PANE.with_borrow_mut(|pane| {
        for (i, c) in CHANNELS.into_iter().enumerate() {
            let top = pix.h * i / 2;
            let bottom = pix.h * (i + 1) / 2;
            pane.resize_no_clear(pix.w, bottom - top);
            let data = c.series(r);
            if let Some(stats) = Stats::of(data) {
                hydrograph(pane, stats.axes(r), c, data, stats.peak);
            } else {
                fb::draw_cockpit_backdrop(pane);
            }
            pix.blit_fb(0, top, pane);
        }
    });
    pix.hline_1px(pix.h / 2, color_rgb(theme::pal().edge), 0.95, 1);
}

fn hydrograph(
    pix: &mut PixelFb,
    axes: plot::Axes,
    channel: Channel,
    series: &[RiverSample],
    peak: f64,
) {
    let grid = axes.backdrop(pix);
    grid.peak(pix, peak);
    grid.trace(
        pix,
        readings(series),
        gap_limit(series),
        color_rgb(channel.label().1),
        false,
    );
}

const PERIOD: u64 = 3600;
const LENGTH: f32 = 1.52;
const BED: f32 = -0.58;
const BANK: f32 = 0.46;

struct Flume<'a> {
    report: &'a RiverReport,
    stage: Option<Stats>,
    flow: Option<Stats>,
    rating: bool,
    speed: f32,
}

impl<'a> Flume<'a> {
    fn new(r: &'a RiverReport, rating: bool) -> Self {
        Self {
            report: r,
            stage: Stats::of(&r.height),
            flow: Stats::of(&r.flow),
            rating,
            speed: r
                .flow
                .last()
                .filter(|s| s.value > 0.0)
                .map_or(0.0, |s| s.value.log10().max(0.1) as f32),
        }
    }
    fn fraction(&self) -> Option<f32> {
        Some(self.stage?.fraction(self.report.height.last()?.value))
    }
    fn level(&self) -> f32 {
        // Relative stage is mapped into the channel interior, never a flood datum.
        -0.28 + 0.61 * self.fraction().unwrap_or(0.5)
    }
    fn top(&self) -> f32 {
        if self.rating { 0.62 } else { 1.0 }
    }
    fn phase(&self, tick: u64) -> f32 {
        if self.speed > 0.0 {
            stage::anim_phase(tick, PERIOD)
        } else {
            0.0
        }
    }

    fn draw(&self, pix: &mut PixelFb, signature: u64, phase: f32) {
        let key = cache::BackdropKey {
            tag: 846,
            w: pix.w as u16,
            h: pix.h as u16,
            pal_hash: holo::palette_hash(theme::pal()),
            params: holo::sig_hash(&[signature, u64::from(self.rating)]),
        };
        let view = ChannelView::new(pix.w as f32, pix.h as f32 * self.top(), self.level());
        cache::get_or_render(pix, key, false, |p| {
            fb::draw_cockpit_backdrop(p);
            view.banks(p);
            view.water(p);
            self.staff(p, &view);
            if self.rating {
                self.scatter(p);
            }
            let pal = theme::pal();
            stage::draw_chamber_frame(p, color_rgb(pal.edge), color_rgb(pal.primary));
        });
        let pal = theme::pal();
        let primary = color_rgb(pal.primary);
        let secondary = color_rgb(pal.secondary);
        self.streams(&view, phase, |a, b, tip, shear| {
            let ink = stage::lerp_rgb(secondary, primary, shear);
            pix.line_aa(a, b, ink, 0.52, 1.9, 0.33 + 0.37 * shear, true);
            if self.speed > 0.0 {
                pix.dot_glow(tip.0, tip.1, ink, 1.1, 5.0, 0.9, true);
                pix.pixel_blip(tip.0, tip.1, ink, color_rgb(pal.text), 2);
            }
        });
    }

    fn streams(&self, v: &ChannelView, phase: f32, mut line: impl FnMut(Point, Point, Point, f32)) {
        for i in 0..20 {
            let u = 0.9 * ((i as f32 + 0.5) / 10.0 - 1.0);
            let shear = 1.0 - (u / 0.9).powi(2);
            let x = u * bank_x(v.level) / 0.9;
            let p = |t: f32| v.point(x, v.level, LENGTH * (2.0 * t - 1.0));
            // Whole traversals per phase prevent a position jump at wrap.
            let turns = (self.speed * 10.0 * shear).round();
            let offset = (pip::mix64(i + 1) & 65535) as f32 / 65536.0;
            line(p(0.0), p(1.0), p((offset + turns * phase).fract()), shear);
        }
    }

    fn staff(&self, pix: &mut PixelFb, v: &ChannelView) {
        let (Some(stats), Some(level)) = (self.stage, self.fraction()) else {
            return;
        };
        let pal = theme::pal();
        let ink = color_rgb(pal.primary);
        let x = v.w * 0.745;
        let y = |fraction: f32| v.h * (0.855 - 0.68 * fraction);
        let edge = color_rgb(pal.edge);
        if stats.peak > stats.min {
            pix.line_aa((x, y(0.0)), (x, y(1.0)), edge, 1.1, 1.6, 0.98, true);
            for step in 0..=20 {
                let len = if step % 5 == 0 { 11.0 } else { 5.0 };
                let py = y(step as f32 / 20.0);
                pix.line_aa((x - len, py), (x, py), edge, 0.5, 1.0, 0.95, true);
            }
            let avg = y(stats.fraction(stats.avg));
            pix.line_aa(
                (x - 8.0, avg),
                (x + 8.0, avg),
                color_rgb(pal.secondary),
                1.0,
                2.0,
                0.95,
                true,
            );
        }
        let bank = v.point(bank_x(v.level), v.level, LENGTH);
        let current = (x, y(level));
        pix.line_aa(bank, current, ink, 0.6, 1.4, 0.72, true);
        pix.pixel_blip(x, current.1, ink, color_rgb(pal.text), 3);
    }

    fn labels(&self, buf: &mut Buffer, r: Rect, ascii: bool) {
        let pal = theme::pal();
        let top = (f32::from(r.height) * self.top()).floor() as u16;
        pip::put_pal_text(
            buf,
            row(r, 0),
            "SCHEMATIC CHANNEL / RELATIVE FLOW",
            pal.text,
            true,
            ascii,
        );
        self.staff_labels(buf, Rect { height: top, ..r }, ascii);
        if self.rating {
            let title = match (self.flow, self.stage) {
                (Some(_), Some(_)) if pairs(self.report).next().is_some() => {
                    "24H RATING / STAGE ft x FLOW cfs"
                }
                (Some(_), Some(_)) => "NO PAIRS WITHIN 300s",
                (Some(_), None) => "24H FLOW DISTRIBUTION / cfs",
                _ => "24H STAGE DISTRIBUTION / ft",
            };
            pip::put_pal_text(buf, row(r, top), title, pal.secondary, true, ascii);
        }
    }

    fn staff_labels(&self, buf: &mut Buffer, r: Rect, ascii: bool) {
        let top = r.height;
        let pal = theme::pal();
        let width = (r.width / 4).max(13);
        let staff = Rect::new(r.right() - width, r.y, width, top);
        let label = |buf: &mut Buffer, y, text: &str| {
            pip::put_pal_right(buf, row(staff, y), text, pal.text, true, ascii)
        };
        if let (Some(stats), Some(s)) = (self.stage, self.report.height.last()) {
            if stats.peak > stats.min && top >= 7 {
                label(buf, top / 6, &format!("PEAK {:.2}", stats.peak));
                label(buf, top * 5 / 6, &format!("24H MIN {:.2}", stats.min));
                if top >= 10 {
                    let avg = (f32::from(top) * (0.855 - 0.68 * stats.fraction(stats.avg))) as u16;
                    label(
                        buf,
                        avg.clamp(top / 6 + 1, top * 5 / 6 - 1),
                        &format!("AVG {:.2}", stats.avg),
                    );
                }
            }
            label(buf, top - 1, &format!("NOW {:.2} ft", s.value));
        } else {
            label(buf, top - 1, "NO STAGE");
        }
        if self.flow.is_none() {
            pip::put_pal_text(
                buf,
                row(r, top - 1),
                "FLOW unavailable",
                pal.muted,
                false,
                ascii,
            );
        }
    }
}

fn hero(buf: &mut Buffer, r: Rect, ctx: &SceneState, report: &RiverReport, sig: u64, rating: bool) {
    let flume = Flume::new(report, rating);
    let phase = flume.phase(ctx.tick);
    let key = holo::sig_hash(&[816, sig, u64::from(phase.to_bits()), u64::from(rating)]);
    if !ctx.ascii
        && !ctx.reduced_color
        && kitty::render_panel_raw(r, key, |p| flume.draw(p, sig, phase))
    {
        holo::register_rect(r);
    } else {
        flume.braille(buf, r, ctx, phase);
    }
    flume.labels(buf, r, ctx.ascii);
}

fn bank_x(y: f32) -> f32 {
    0.55 + 0.39 * (y - BED)
}

struct ChannelView {
    cam: stage::OrthoCam25,
    w: f32,
    h: f32,
    level: f32,
}

impl ChannelView {
    fn new(w: f32, h: f32, level: f32) -> Self {
        Self {
            cam: stage::OrthoCam25::new(-0.58, 0.44, 0.0, 0.0, 1.0, 11.0),
            w,
            h,
            level,
        }
    }
    fn point(&self, x: f32, y: f32, z: f32) -> Point {
        let ((u, v), _, _) = self.cam.project((x, y, z));
        (self.w * (0.376 + 0.18 * u), self.h * (0.46 + 0.29 * v))
    }
    fn surface(&self, x: f32, y: f32) -> [Point; 2] {
        [self.point(x, y, -LENGTH), self.point(x, y, LENGTH)]
    }

    fn banks(&self, pix: &mut PixelFb) {
        let pal = theme::pal();
        let edge = color_rgb(pal.edge);
        let accent = color_rgb(pal.secondary);
        for side in [-1.0, 1.0] {
            let profile = [
                (0.0, BED),
                (bank_x(BED), BED),
                (bank_x(BANK), BANK),
                (1.08, BANK),
                (1.08, 0.59),
                (1.24, 0.59),
            ];
            for pair in profile.windows(2) {
                let (x, y) = pair[0];
                let (u, v) = pair[1];
                let [a, b] = self.surface(x * side, y);
                let [c, d] = self.surface(u * side, v);
                stage::fill_scan_tri(pix, a, b, c, edge, 128);
                stage::fill_scan_tri(pix, b, c, d, edge, 128);
                pix.line_aa(a, c, edge, 0.8, 1.5, 0.9, true);
                pix.line_aa(b, d, accent, 1.0, 2.8, 0.75, true);
                pix.line_aa(c, d, edge, 0.95, 1.5, 0.9, true);
            }
            for i in 1..12 {
                let z = LENGTH * (i as f32 / 6.0 - 1.0);
                let p = |y| self.point(side * bank_x(y), y, z);
                pix.line_aa(p(BED), p(BANK), edge, 0.45, 0.8, 0.7, true);
                pix.line_aa(p(BED), self.point(0.0, BED, z), edge, 0.45, 0.8, 0.7, true);
            }
        }
    }

    fn water(&self, pix: &mut PixelFb) {
        let pal = theme::pal();
        let base = color_rgb(pal.secondary);
        let light = color_rgb(pal.primary);
        let half = bank_x(self.level);
        let [a, b] = self.surface(-half, self.level);
        let [c, d] = self.surface(half, self.level);
        pix.fill_quad_over([a, b, d, c], base, 0.17);
        for (s, e) in [(a, b), (c, d), (a, c), (b, d)] {
            pix.line_aa(s, e, light, 1.05, 3.0, 0.96, true);
        }
        let face = [
            b,
            d,
            self.point(bank_x(BED), BED, LENGTH),
            self.point(-bank_x(BED), BED, LENGTH),
        ];
        pix.fill_poly_even_odd(&[&face], 0, pix.h, |p, y, x0, x1| {
            p.blend_span_u8(y, x0, x1, base, if y % 3 == 0 { 94 } else { 61 });
        });
        for i in 1..=6 {
            let t = i as f32 / 7.0;
            let contour = |j: i32| {
                let u = j as f32 / 20.0;
                let depth = t * (1.0 - u * u);
                self.point(
                    u * half * t.sqrt(),
                    self.level - depth * (self.level - BED),
                    LENGTH,
                )
            };
            let ink = stage::lerp_rgb(light, base, t);
            for j in -20..20 {
                pix.line_aa(contour(j), contour(j + 1), ink, 0.65, 1.6, 0.62, true);
            }
        }
    }
}

// Both series arrive sorted by UTC. Consume each sample at most once, preferring
// the nearer neighbor so a missing observation doesn't shift subsequent pairs.
fn pairs(r: &RiverReport) -> impl Iterator<Item = (RiverSample, RiverSample)> + '_ {
    let (mut flow, mut stage) = (r.flow.as_slice(), r.height.as_slice());
    std::iter::from_fn(move || {
        while let (Some(f), Some(s)) = (flow.first(), stage.first()) {
            let dt = f.time.abs_diff(s.time);
            if f.time < s.time
                && (dt > 300 || flow.get(1).is_some_and(|n| n.time.abs_diff(s.time) < dt))
            {
                flow = &flow[1..];
                continue;
            }
            if s.time < f.time
                && (dt > 300 || stage.get(1).is_some_and(|n| n.time.abs_diff(f.time) < dt))
            {
                stage = &stage[1..];
                continue;
            }
            flow = &flow[1..];
            stage = &stage[1..];
            return Some((*f, *s));
        }
        None
    })
}

impl Flume<'_> {
    fn trajectory(&self, mut plot: impl FnMut(Option<Point>, Point, f32)) -> Option<Point> {
        let (stage, flow) = (self.stage?, self.flow?);
        let r = self.report;
        let limits = (gap_limit(&r.flow), gap_limit(&r.height));
        let mut prev = None;
        for (f, s) in pairs(r) {
            let p = (stage.fraction(s.value), 1.0 - flow.fraction(f.value));
            let t =
                f.time.saturating_sub(r.start) as f32 / r.end.saturating_sub(r.start).max(1) as f32;
            let from = prev.filter(|&(a, b, _)| {
                f.time.saturating_sub(a) <= limits.0 && s.time.saturating_sub(b) <= limits.1
            });
            plot(from.map(|(_, _, pt)| pt), p, t);
            prev = Some((f.time, s.time, p));
        }
        prev.map(|(_, _, p)| p)
    }

    fn distribution(&self, mut bar: impl FnMut(f32, f32)) {
        let (series, stats) = match (self.flow, self.stage) {
            (Some(stats), None) => (&self.report.flow, stats),
            (None, Some(stats)) => (&self.report.height, stats),
            _ => return,
        };
        let mut bins = [0usize; 20];
        for s in series {
            let i = (stats.fraction(s.value) * 20.0) as usize;
            bins[i.min(19)] += 1;
        }
        let max = bins.iter().copied().max().unwrap_or(1).max(1) as f32;
        for (i, count) in bins.into_iter().enumerate().filter(|(_, n)| *n > 0) {
            bar((i as f32 + 0.5) / 20.0, count as f32 / max);
        }
    }

    fn scatter(&self, pix: &mut PixelFb) {
        let pal = theme::pal();
        let edge = color_rgb(pal.edge);
        let primary = color_rgb(pal.primary);
        let secondary = color_rgb(pal.secondary);
        let w = pix.w as f32;
        let h = pix.h as f32;
        let project = |(x, y): Point| (w * (0.08 + 0.84 * x), h * (0.71 + 0.24 * y));
        pix.hline_1px((h * 0.62) as usize, edge, 0.95, 1);
        for i in 0..=4 {
            let u = i as f32 / 4.0;
            pix.line_aa(
                project((u, 0.0)),
                project((u, 1.0)),
                edge,
                0.5,
                0.9,
                0.55,
                true,
            );
            pix.line_aa(
                project((0.0, u)),
                project((1.0, u)),
                edge,
                0.5,
                0.9,
                0.55,
                true,
            );
        }
        let latest = self.trajectory(|from, p, t| {
            let ink = stage::lerp_rgb(secondary, primary, t);
            let b = project(p);
            if let Some(a) = from.map(project) {
                pix.line_aa(a, b, ink, 0.85, 2.6, 0.65, true);
            }
            pix.dot_glow(b.0, b.1, ink, 0.75, 1.8, 0.62, true);
        });
        if let Some((x, y)) = latest.map(project) {
            pix.draw_target_reticle(x, y, primary, color_rgb(pal.text), 7.0, true);
            pix.pixel_blip(x, y, primary, color_rgb(pal.text), 3);
        }
        self.distribution(|x, height| {
            let a = project((x, 1.0));
            let b = project((x, 1.0 - height));
            pix.line_aa(a, b, secondary, w * 0.014, 1.0, 0.8, true);
            pix.pixel_blip(b.0, b.1, primary, color_rgb(pal.text), 2);
        });
    }

    fn braille(&self, buf: &mut Buffer, r: Rect, ctx: &SceneState, phase: f32) {
        with_braille(r, buf, ctx.ascii, ctx.reduced_color, |g| {
            let (w, h) = ((g.width() - 1.0) as f32, (g.height() - 1.0) as f32);
            let v = ChannelView::new(w, h * self.top(), self.level());
            let pt = |(x, y): Point| (f64::from(x), f64::from(y));
            let pal = theme::pal();
            for side in [-1.0, 1.0] {
                for y in [BED, BANK, self.level()] {
                    let [a, b] = v.surface(bank_x(y) * side, y);
                    g.line(pt(a), pt(b), MUTED, 2);
                    g.line(pt(b), pt(v.point(-side * bank_x(y), y, LENGTH)), MUTED, 2);
                }
                g.line(
                    pt(v.point(side * bank_x(BED), BED, LENGTH)),
                    pt(v.point(side * bank_x(BANK), BANK, LENGTH)),
                    pal.secondary,
                    3,
                );
            }
            self.streams(&v, phase, |a, b, p, _| {
                g.line(pt(a), pt(b), pal.secondary, 3);
                if self.speed > 0.0 {
                    g.dot(p.0.into(), p.1.into(), pal.primary, 4);
                }
            });
            if !self.rating {
                return;
            }
            let project = |(x, y): Point| pt((w * (0.08 + 0.84 * x), h * (0.73 + 0.23 * y)));
            for i in 0..=3 {
                g.grid_hline(project((0.0, i as f32 / 3.0)).1, GRID, 4);
            }
            self.trajectory(|from, p, _| {
                let b = project(p);
                if let Some(a) = from.map(project) {
                    g.line(a, b, pal.primary, 4);
                } else {
                    g.dot(b.0, b.1, pal.primary, 4);
                }
            });
            self.distribution(|x, level| {
                g.line(
                    project((x, 1.0)),
                    project((x, 1.0 - level)),
                    pal.secondary,
                    4,
                )
            });
        });
    }
}

pub(crate) fn demo(snap: &mut Snapshot) {
    const END: u64 = 1_791_072_000;
    const START: u64 = END - 86_400;
    // A small lag in the simulated stage exposes the rising and falling limbs.
    let stream = |scale: f64, base: f64, lag: f64| {
        (0..=288)
            .filter(|i| !(123..140).contains(i))
            .map(|i| {
                let t = i as f64 - lag;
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
        flow: stream(6400.0, 9600.0, 0.0),
        height: stream(2.2, 4.1, 9.0),
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coastal_view::tests::{check_modes, pixels};
    use crate::status_view::test_scene;
    use std::collections::BTreeMap;

    fn sample() -> Snapshot {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        snap
    }

    fn screen(snap: Snapshot, w: u16, h: u16, gpu: bool) -> String {
        let data = BTreeMap::from([("river".into(), snap)]);
        let mut state = test_scene(&data);
        state.ascii = !gpu;
        let caps = kitty::GpuCaps {
            mode: kitty::GpuMode::KittyDirect,
            cell_w: 4,
            cell_h: 8,
        };
        holo::begin_frame(caps, false, false, false);
        let area = Rect::new(2, 3, w, h);
        let mut buf = Buffer::empty(area);
        render(&mut buf, area, &state);
        holo::skip_rects(|rects| assert_eq!(rects.len(), if gpu { 2 } else { 0 }));
        holo::begin_frame(Default::default(), false, false, false);
        buf.content.iter().map(|c| c.symbol()).collect()
    }

    #[test]
    fn first_fetch_failure_replaces_waiting_message_on_row_zero() {
        let snap = Snapshot {
            error: Some("USGS request failed".into()),
            ..Default::default()
        };
        assert_eq!(screen(snap, 55, 1, false).trim(), "USGS request failed");
        assert_eq!(
            screen(Snapshot::default(), 55, 1, false).trim(),
            "Waiting for USGS gauge"
        );
    }

    #[test]
    fn failed_live_refresh_marks_cached_readings_stale() {
        let mut snap = sample();
        let report = Arc::make_mut(snap.river.as_mut().unwrap());
        report.flow.last_mut().unwrap().provisional = false;
        report.height.last_mut().unwrap().provisional = false;
        assert!(screen(snap.clone(), 96, 24, false).contains("approved"));
        snap.error = Some("USGS offline".into());
        for (w, h) in [(40, 18), (48, 24), (96, 24)] {
            let text = screen(snap.clone(), w, h, false);
            assert!(text[..usize::from(w)].contains("stale"), "{w}x{h}");
            assert!(!text.contains("approved"), "{w}x{h}");
            if w == 96 {
                assert!(text.contains("stale / refresh failed"));
                assert_eq!(text.matches("Z / stale").count(), 2);
            }
        }
    }

    #[test]
    fn cockpit_shows_rating_while_tile_keeps_the_stage_staff() {
        let wide = screen(sample(), 160, 50, true);
        assert!(wide.contains("24H RATING / STAGE ft x FLOW cfs"));
        assert!(wide.contains("STREAMFLOW (cfs)"));
        assert!(wide.contains("GAUGE HEIGHT (ft)"));
        assert_eq!(wide.matches(" / 1 gap ").count(), 2);
        let tile = screen(sample(), 80, 24, true);
        assert!(!tile.contains("24H RATING"));
        assert!(tile.contains("24H MIN"));
        assert!(tile.contains("AVG "));
    }

    #[test]
    fn single_series_uses_its_own_distribution() {
        for (missing, title, absent) in [
            (Channel::Height, "24H FLOW DISTRIBUTION / cfs", "NO STAGE"),
            (
                Channel::Flow,
                "24H STAGE DISTRIBUTION / ft",
                "FLOW unavailable",
            ),
        ] {
            let mut snap = sample();
            let r = Arc::make_mut(snap.river.as_mut().unwrap());
            match missing {
                Channel::Height => r.height.clear(),
                Channel::Flow => r.flow.clear(),
            }
            let mut bars = 0;
            Flume::new(r, true).distribution(|_, height| {
                assert!(height > 0.0 && height <= 1.0);
                bars += 1;
            });
            assert!(bars > 1);
            let text = screen(snap, 160, 50, true);
            assert!(text.contains(title));
            assert!(text.contains(absent));
            assert!(text.contains("0 samples / 0 gaps"));
            assert!(!text.contains("24H RATING"));
        }
    }

    #[test]
    fn disjoint_observations_have_no_rating_or_distribution() {
        let mut snap = sample();
        let r = Arc::make_mut(snap.river.as_mut().unwrap());
        r.flow.truncate(2);
        r.height.drain(..4);
        let flume = Flume::new(r, true);
        assert!(
            flume
                .trajectory(|_, _, _| panic!("unmatched point"))
                .is_none()
        );
        flume.distribution(|_, _| panic!("unexpected distribution"));
        let text = screen(snap, 160, 50, true);
        assert!(text.contains("NO PAIRS WITHIN 300s"));
        assert!(!text.contains("24H RATING"));
    }

    #[test]
    fn flood_spike_keeps_scale_linear_and_descending() {
        let mut snap = sample();
        let r = Arc::make_mut(snap.river.as_mut().unwrap());
        for s in &mut r.flow {
            s.value = 10.0;
        }
        r.flow[5].value = 1010.0;
        let area = Rect::new(0, 0, 19, 16);
        let mut buf = Buffer::empty(area);
        chart_scale(&mut buf, area, Channel::Flow, r);
        let ticks = [1, 4, 8, 12, 15].map(|y| {
            let line: String = (0..area.width).map(|x| buf[(x, y)].symbol()).collect();
            line.split_whitespace()
                .last()
                .unwrap()
                .parse::<f64>()
                .unwrap()
        });
        assert_eq!(ticks, [1010.0, 760.0, 510.0, 260.0, 10.0]);
    }

    #[test]
    fn small_positive_flows_move_but_zero_stays_still() {
        let mut snap = sample();
        let r = Arc::make_mut(snap.river.as_mut().unwrap());
        let frame = |r: &RiverReport, tick| {
            let f = Flume::new(r, false);
            pixels(|p| f.draw(p, signature(r), f.phase(tick)))
        };
        for value in [0.0, 0.01, 1.0] {
            r.flow.last_mut().unwrap().value = value;
            assert_eq!(frame(r, 0) != frame(r, PERIOD / 4), value > 0.0);
        }
    }

    #[test]
    fn flume_and_dual_hydrographs_follow_every_palette() {
        let snap = sample();
        let r = snap.river.as_deref().unwrap();
        let mut keys = std::collections::HashSet::new();
        for id in crate::palette::ThemeId::ALL {
            theme::with_palette(id.palette(), || {
                assert!(keys.insert(signature(r)));
                assert_eq!(Channel::Flow.label().1, id.palette().primary);
                assert_eq!(Channel::Height.label().1, id.palette().secondary);
                pixels(|p| Flume::new(r, true).draw(p, signature(r), 0.0));
                pixels(|p| dual(p, r));
            });
        }
    }

    #[test]
    fn both_channels_draw_and_cache_independently() {
        let mut snap = sample();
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
    fn animated_flume_and_static_hydrographs_are_repeatable() {
        let snap = sample();
        let report = snap.river.as_deref().unwrap();
        let f = Flume::new(report, true);
        let frame = |t| pixels(|p| f.draw(p, signature(report), f.phase(t)));
        assert_eq!(frame(30), frame(30));
        assert_ne!(frame(30), frame(75));
        assert_eq!(pixels(|p| dual(p, report)), pixels(|p| dual(p, report)));
    }

    #[test]
    fn matching_and_missing_flow() {
        let mut snap = sample();
        let r = Arc::make_mut(snap.river.as_mut().unwrap());
        r.height.remove(5);
        assert_eq!(pairs(r).count(), r.height.len());
        assert!(pairs(r).all(|(f, s)| f.time == s.time));
        r.height.truncate(1);
        r.flow.truncate(1);
        r.height[0].time += 300;
        assert_eq!(pairs(r).count(), 1);
        r.height[0].time += 1;
        assert_eq!(pairs(r).count(), 0);
        r.flow.clear();
        let flume = Flume::new(r, true);
        let frame = |tick| pixels(|p| flume.draw(p, signature(r), flume.phase(tick)));
        assert_eq!(frame(0), frame(97));
        assert_eq!(flume.fraction(), Some(0.5));
    }

    #[test]
    fn river_ascii_tiny_and_gpu() {
        check_modes("river", sample(), render, 2, "PEAK");
    }
}
