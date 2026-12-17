//! Latest stable tags. The dashed registry orbit carries checks without publication dates.
use crate::{
    config::{
        RELEASE_MAX_REPOS, Widget, npm_release_name, pypi_release_name, release_repositories,
    },
    holo::{
        self, braille, color_rgb,
        fb::{self, PixelFb},
        stage25d as stage,
    },
    model::{ReleaseRadar, ReleaseReading, Snapshot},
    scenes::SceneState,
    status_view::lanes::{self, Point, Rgb, field, meter, rows, safe_text},
    theme::{self, AMBER, BAR, BASE, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color, text::Span};
use sgp4::chrono::DateTime;
use std::{
    f32::consts::{FRAC_PI_2, TAU},
    sync::Arc,
};

const DAY: u64 = 86_400;
const RINGS: [u64; 5] = [1, 7, 30, 90, 365];
const BINS: [&str; 6] = ["<1d", "1-7d", "7-30d", "30-90d", "90d-1y", ">1y/CHK"];
const HISTOGRAM_WIDTH: u16 = 44;
const HISTOGRAM_HEIGHT: u16 = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Github,
    Npm,
    Pypi,
}

impl Source {
    fn of(repo: &str) -> Self {
        if npm_release_name(repo).is_some() {
            Self::Npm
        } else if pypi_release_name(repo).is_some() {
            Self::Pypi
        } else {
            Self::Github
        }
    }

    fn badge(self) -> (&'static str, Color) {
        match self {
            Self::Github => ("[GH]", MINT),
            Self::Npm => ("[NPM]", TEAL),
            Self::Pypi => ("[PYPI]", AMBER),
        }
    }
}

struct Target<'a> {
    repo: &'a str,
    source: Source,
    tag: Option<&'a str>,
    cached: bool,
    timestamp: u64,
    age: u64,
}

impl<'a> Target<'a> {
    fn read(repo: &'a str, report: &'a ReleaseRadar, state: &SceneState, failed: bool) -> Self {
        let source = Source::of(repo);
        let mut target = Self {
            repo,
            source,
            tag: None,
            cached: false,
            timestamp: 0,
            age: 0,
        };
        if let Some(item) = report.releases.iter().find(|r| r.repo == repo) {
            target.tag = Some(&item.tag);
            target.cached = item.cached
                || failed
                || (!state.demo && state.clock.saturating_sub(item.checked) > 3 * 3600);
            // npm /latest provides a check time only. Never imply a publication date.
            target.timestamp = if source == Source::Npm {
                item.checked
            } else {
                item.published
            };
            let now = if state.demo {
                item.checked
            } else {
                state.clock
            };
            target.age = now.saturating_sub(target.timestamp);
        }
        target
    }

    fn date(&self, wide: bool) -> String {
        if self.tag.is_none() {
            return "--".into();
        }
        let fmt = if self.source == Source::Npm {
            "chk %m-%d"
        } else if wide {
            "%Y-%m-%d %H:%M UTC"
        } else {
            "%Y-%m-%d"
        };
        DateTime::from_timestamp(self.timestamp as i64, 0)
            .map_or_else(|| "--".into(), |d| d.format(fmt).to_string())
    }

    fn age_label(&self) -> String {
        if self.tag.is_none() {
            return "--".into();
        }
        if self.source == Source::Npm {
            return "chk".into();
        }
        match self.age {
            0..60 => "<1m".into(),
            60..3600 => format!("{}m", self.age / 60),
            3600..DAY => format!("{}h", self.age / 3600),
            age => format!("{}d", age / DAY),
        }
    }

    fn tag(&self, ascii: bool) -> String {
        let Some(tag) = self.tag else {
            return "NO REPORT".into();
        };
        let flag = if self.cached { "[OLD] " } else { "" };
        format!("{flag}{}", safe_text(tag, ascii))
    }

    fn hue(&self) -> Color {
        if self.tag.is_none() {
            MUTED
        } else if self.cached {
            AMBER
        } else {
            self.source.badge().1
        }
    }

    fn orbit(&self) -> f32 {
        if self.source == Source::Npm {
            REGISTRY
        } else {
            radius(self.age)
        }
    }
    fn recency(&self) -> f32 {
        if self.source == Source::Npm || self.tag.is_none() {
            0.
        } else {
            1. - log_age(self.age)
        }
    }
}

fn log_age(age: u64) -> f32 {
    (1. + (age as f32 / DAY as f32).min(365.)).ln() / 366.0_f32.ln()
}

fn radius(age: u64) -> f32 {
    0.16 + 0.84 * log_age(age)
}

fn distribution(targets: &[Target]) -> [u64; 6] {
    let mut bins = [0; 6];
    for t in targets.iter().filter(|t| t.tag.is_some()) {
        let i = if t.source == Source::Npm {
            5
        } else {
            match t.age / DAY {
                0 => 0,
                1..7 => 1,
                7..30 => 2,
                30..90 => 3,
                _ if t.age <= 365 * DAY => 4,
                _ => 5,
            }
        };
        bins[i] += 1;
    }
    bins
}

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    if area.is_empty() {
        return;
    }
    let snap = state.snapshots.get("releases");
    let Some(report) = snap.and_then(|s| s.release_radar.as_deref()) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for release reports");
        write(buf, row(area, 0), &safe_text(note, state.ascii), fg(MUTED));
        return;
    };
    let failed = snap.is_some_and(|s| s.error.is_some());
    let targets: Vec<_> = report
        .repos
        .iter()
        .take(RELEASE_MAX_REPOS)
        .map(|repo| Target::read(repo, report, state, failed))
        .collect();
    if targets.is_empty() {
        return;
    }
    let index = (state.tick / 180) as usize % targets.len();
    let active = (index..targets.len())
        .chain(0..index)
        .find(|&i| targets[i].tag.is_some())
        .unwrap_or(index);
    header(buf, row(area, 0), &targets, state.demo, failed);
    let n = targets.len() as u16;
    if area.width < 40 || area.height < 12 {
        let cols = CompactColumns::new(area.width, &targets);
        table(
            buf,
            rows(area, 1, n),
            &targets,
            active,
            1,
            cols,
            state.ascii,
        );
        return;
    }
    let wide = area.width >= 96 && area.height >= 24;
    let footer = footer(buf, area, n, state.demo);
    let body = rows(area, 1, area.height - 1 - footer);
    let (plot, hud, cols) = layout(body, &targets, wide);
    radar(buf, plot, &targets, active, state);
    readout(buf, hud, &targets, active, state, wide, cols);
}

fn footer(buf: &mut Buffer, area: Rect, n: u16, demo: bool) -> u16 {
    let footer = u16::from(area.height >= n + 5 || area.width >= 60 && area.height >= n + 2);
    if footer > 0 {
        let foot = row(area, area.height - 1);
        write(buf, foot, "X Official release links", bold(TEAL));
        if area.width >= 56 {
            theme::right(
                buf,
                foot,
                if demo {
                    "Simulated releases"
                } else {
                    "[OLD] cached tag"
                },
                fg(MUTED),
            );
        }
    }
    footer
}

fn header(buf: &mut Buffer, top: Rect, targets: &[Target], demo: bool, failed: bool) {
    let label = if demo {
        "DEMO / STABLE RELEASES"
    } else {
        "UPSTREAM / STABLE RELEASES"
    };
    theme::fill(buf, top, BAR);
    write(buf, top, label, bold(if failed { AMBER } else { MINT }));
    let best = targets
        .iter()
        .filter(|t| t.source != Source::Npm && t.tag.is_some())
        .min_by_key(|t| t.age);
    let age = best.map_or_else(|| "--".into(), Target::age_label);
    let count = targets.len();
    let note = if top.width >= 68 {
        format!("{count} REPOS | FRESHEST {age} | SWEEP LOCK")
    } else {
        format!("{count} REPOS")
    };
    if usize::from(top.width) > label.len() + note.len() {
        theme::right(buf, top, &note, bold(TEAL));
    }
}

fn layout(body: Rect, targets: &[Target], wide: bool) -> (Rect, Rect, CompactColumns) {
    if body.width >= 60 {
        let width = if wide {
            body.width * 52 / 100
        } else {
            (body.width * 42 / 100).min(body.width - 37)
        };
        let (plot, hud) = lanes::columns(body, width);
        return (plot, hud, CompactColumns::new(hud.width, targets));
    }
    let n = targets.len() as u16;
    let cols = CompactColumns::new(body.width, targets);
    let height = cols.height(targets);
    let reserved = height.min(body.height.saturating_sub(2)).max(n);
    let h = body
        .height
        .saturating_sub(reserved)
        .min(body.height * 3 / 5);
    (rows(body, 0, h), rows(body, h, body.height - h), cols)
}

fn chart_height(width: u16, extra: u16, wide: bool) -> u16 {
    // Leave space for at least a two-line spotlight and the table heading.
    if width < HISTOGRAM_WIDTH || extra < HISTOGRAM_HEIGHT + 3 {
        0
    } else if wide {
        (extra / 2).clamp(HISTOGRAM_HEIGHT, 13)
    } else {
        HISTOGRAM_HEIGHT
    }
}

fn readout(
    buf: &mut Buffer,
    hud: Rect,
    targets: &[Target],
    active: usize,
    state: &SceneState,
    wide: bool,
    cols: CompactColumns,
) {
    let n = targets.len() as u16;
    let extra = hud.height.saturating_sub(n);
    let chart = chart_height(hud.width, extra, wide);
    let compact = cols.height(targets).min(hud.height - chart);
    let spare = hud.height - chart - compact;
    let lock = match spare {
        0..3 => 0,
        3..5 => 2,
        _ => 4,
    };
    let heading = u16::from(spare > lock);
    let room = hud.height - lock - heading;
    let stride = if room >= n * 2 + chart { 2 } else { 1 };
    let table_h = if stride == 2 { n * stride } else { compact };
    if lock > 0 {
        spotlight(
            buf,
            rows(hud, 0, lock),
            &targets[active],
            active,
            state.ascii,
        )
    }
    if heading > 0 {
        columns(buf, row(hud, lock), stride)
    }
    table(
        buf,
        rows(hud, lock + heading, table_h),
        targets,
        active,
        stride,
        cols,
        state.ascii,
    );
    let tail = room.saturating_sub(table_h);
    if tail >= HISTOGRAM_HEIGHT && hud.width >= HISTOGRAM_WIDTH {
        histogram(
            buf,
            rows(hud, hud.height - tail, tail),
            distribution(targets),
            state,
        );
    } else {
        age_key(buf, rows(hud, hud.height - tail, tail), targets);
    }
}

fn age_key(buf: &mut Buffer, area: Rect, targets: &[Target]) {
    let counts = distribution(targets);
    for (i, line) in [
        "LOG AGE / 1d  7d  30d  90d  365d",
        "OUTWARD MARK / OVER 365d",
        "CHK / REGISTRY CHECK ONLY",
    ]
    .iter()
    .enumerate()
    {
        write(buf, row(area, i as u16), line, fg(MUTED));
    }
    if area.height >= 4 {
        write(
            buf,
            row(area, 3),
            &format!(
                "{} under 1d  |  {} under 7d",
                counts[0],
                counts[0] + counts[1]
            ),
            bold(TEAL),
        );
    }
}

fn spotlight(buf: &mut Buffer, area: Rect, t: &Target, i: usize, ascii: bool) {
    let top = row(area, 0);
    theme::fill(buf, top, BAR);
    write(buf, top, &format!("LOCK {:02}", i + 1), bold(MINT));
    let (badge, hue) = t.source.badge();
    field(buf, top, 9, 6, badge, bold(hue));
    field(
        buf,
        top,
        16,
        top.width,
        &safe_text(t.repo, ascii),
        bold(TEXT),
    );
    let info = row(area, 1);
    let age = t.age_label();
    field(
        buf,
        info,
        0,
        info.width.saturating_sub(age.len() as u16 + 1),
        &t.tag(ascii),
        bold(BASE).bg(t.hue()),
    );
    theme::right(buf, info, &age, bold(t.hue()));
    if area.height >= 4 {
        write(buf, row(area, 2), &t.date(true), fg(TEXT));
        if t.source == Source::Npm {
            theme::right(buf, row(area, 2), "REGISTRY CHECK", fg(TEAL));
        } else if t.tag.is_some() {
            let detail = format!(
                "{}d {:02}h {:02}m {:02}s",
                t.age / DAY,
                t.age / 3600 % 24,
                t.age / 60 % 60,
                t.age % 60
            );
            theme::right(buf, row(area, 2), &detail, fg(TEAL));
        }
        meter(buf, row(area, 3), t.recency(), t.hue(), ascii);
    }
}

fn columns(buf: &mut Buffer, line: Rect, stride: u16) {
    theme::fill(buf, line, BAR);
    let title = if stride == 2 {
        "#  SOURCE / REPOSITORY"
    } else {
        "REPOSITORY"
    };
    write(buf, line, title, fg(MUTED));
    if line.width >= 72 && stride == 2 {
        field(buf, line, 44, 15, "LATEST TAG", fg(MUTED));
        field(buf, line, line.width - 17, 10, "DATE UTC", fg(MUTED));
        theme::right(buf, line, "AGE", fg(MUTED));
    } else if line.width >= 30 {
        theme::right(buf, line, "TAG / AGE", fg(MUTED));
    }
}

#[derive(Clone, Copy)]
struct CompactColumns {
    name: u16,
    tag: u16,
    age: bool,
}

impl CompactColumns {
    fn new(width: u16, targets: &[Target]) -> Self {
        let names = targets
            .iter()
            .map(|t| t.repo.len())
            .max()
            .unwrap_or_default();
        let tags = targets
            .iter()
            .map(|t| {
                t.tag.map_or("NO REPORT".len(), |tag| {
                    Span::raw(tag).width() + usize::from(t.cached) * "[OLD] ".len()
                })
            })
            .max()
            .unwrap_or_default();
        let w = usize::from(width);
        let name = if width >= 18 && w >= names + tags + 8 {
            7
        } else {
            0
        };
        let split = (name + names + 1).min(w - tags.min(w / 3));
        Self {
            name: name as u16,
            tag: split as u16,
            age: w >= split + tags + 6,
        }
    }

    fn wraps(self, t: &Target) -> bool {
        t.repo.len() >= usize::from(self.tag - self.name)
    }

    fn height(self, targets: &[Target]) -> u16 {
        (targets.len() + targets.iter().filter(|t| self.wraps(t)).count()) as u16
    }
}

fn table(
    buf: &mut Buffer,
    area: Rect,
    targets: &[Target],
    active: usize,
    stride: u16,
    cols: CompactColumns,
    ascii: bool,
) {
    let mut y = 0;
    let mut spare = area.height.saturating_sub(targets.len() as u16);
    for (i, t) in targets.iter().enumerate() {
        if y >= area.height {
            break;
        }
        let wrap = stride == 1 && spare > 0 && cols.wraps(t);
        let height = stride + u16::from(wrap);
        let block = rows(area, y, height);
        if i == active {
            theme::fill(buf, block, BAR)
        }
        if stride == 2 {
            double_row(buf, block, t, i, ascii);
        } else {
            compact_row(buf, block, t, cols, ascii);
        }
        spare -= u16::from(wrap);
        y += height;
    }
}

fn double_row(buf: &mut Buffer, block: Rect, t: &Target, i: usize, ascii: bool) {
    let head = row(block, 0);
    let (badge, hue) = t.source.badge();
    write(buf, head, &format!("{:02}", i + 1), fg(MUTED));
    field(buf, head, 3, 6, badge, bold(hue));
    let detail = row(block, 1);
    let tag = t.tag(ascii);
    if block.width >= 68 {
        field(buf, head, 10, 33, &safe_text(t.repo, ascii), bold(TEXT));
        field(
            buf,
            head,
            44,
            block.width - 45,
            &tag,
            bold(BASE).bg(t.hue()),
        );
        field(buf, detail, block.width - 17, 10, &t.date(false), fg(TEXT));
        meter(
            buf,
            Rect::new(detail.x + 3, detail.y, detail.width - 22, 1),
            t.recency(),
            t.hue(),
            ascii,
        );
    } else {
        field(
            buf,
            head,
            10,
            block.width,
            &safe_text(t.repo, ascii),
            bold(TEXT),
        );
        field(
            buf,
            detail,
            3,
            block.width - 21,
            &tag,
            bold(BASE).bg(t.hue()),
        );
        field(buf, detail, block.width - 17, 10, &t.date(false), fg(MUTED));
    }
    theme::right(buf, detail, &t.age_label(), bold(t.hue()));
}

fn compact_row(buf: &mut Buffer, block: Rect, t: &Target, cols: CompactColumns, ascii: bool) {
    let head = row(block, 0);
    let (badge, hue) = t.source.badge();
    field(buf, head, 0, cols.name, badge, bold(hue));
    let end = if block.height > 1 {
        block.width
    } else {
        cols.tag.saturating_sub(1)
    };
    field(
        buf,
        head,
        cols.name,
        end - cols.name,
        &safe_text(t.repo, ascii),
        bold(TEXT),
    );
    let line = row(block, block.height - 1);
    field(
        buf,
        line,
        cols.tag,
        line.width - cols.tag,
        &t.tag(ascii),
        bold(t.hue()),
    );
    if cols.age {
        let age = t.age_label();
        if age.len() <= 5 {
            theme::right(buf, line, &age, fg(MUTED))
        }
    }
}

// Normalized coordinates keep the sweep, blips, check orbit and terminal labels aligned.
const CENTER: Point = (0.5, 0.54);
const AXES: Point = (0.405, 0.325);
const REGISTRY: f32 = 1.12;

fn polar(angle: f32, r: f32) -> Point {
    (
        CENTER.0 + AXES.0 * r * angle.cos(),
        CENTER.1 + AXES.1 * r * angle.sin(),
    )
}

fn azimuth(i: usize, n: usize) -> f32 {
    -FRAC_PI_2 + TAU * i as f32 / n as f32
}

fn project(p: Point, w: f32, h: f32) -> Point {
    (p.0 * w, p.1 * h)
}

struct Beacon {
    angle: f32,
    foot: Point,
    top: Point,
}

impl Beacon {
    fn new(i: usize, n: usize, t: &Target) -> Self {
        let angle = azimuth(i, n);
        let foot = polar(angle, t.orbit());
        let top = (foot.0, foot.1 - 0.043 - t.recency() * 0.106);
        Self { angle, foot, top }
    }

    fn flare(&self, sweep: f32) -> f32 {
        let diff = (sweep - self.angle).rem_euclid(TAU);
        (1. - diff.min(TAU - diff) / 0.35).max(0.)
    }
}

fn radar(buf: &mut Buffer, area: Rect, targets: &[Target], active: usize, state: &SceneState) {
    if area.is_empty() {
        return;
    }
    let sweep = stage::anim_phase(state.tick, 180) * TAU - FRAC_PI_2;
    let mut key = holo::Signature::new();
    for t in targets {
        key.push(t.source as u64);
        key.push(t.age.min(DAY * 365 + 1));
        key.push(t.tag.is_some() as u64);
        key.push(t.cached as u64);
    }
    let sig = holo::sig_hash(&[
        832,
        holo::palette_hash(theme::pal()) as u64,
        key.finish(),
        active as u64,
        sweep.to_bits().into(),
    ]);
    let gpu = lanes::panel(area, state, sig, |pix| {
        draw_radar(pix, targets, active, sweep)
    });
    if !gpu {
        braille::with_braille(area, buf, state.ascii, state.reduced_color, |grid| {
            wire_radar(grid, targets, active, sweep)
        });
    }
    radar_labels(buf, area, targets, active, gpu, state.ascii);
}

fn radar_labels(
    buf: &mut Buffer,
    area: Rect,
    targets: &[Target],
    active: usize,
    gpu: bool,
    ascii: bool,
) {
    if area.height >= 10 {
        let top = Rect::new(area.x + 1, area.y, area.width - 2, 1);
        lanes::overlay(buf, top, "LOG AGE / 1  7  30  90  365d", TEAL, gpu);
        if targets.iter().any(|t| t.source == Source::Npm) {
            let foot = Rect::new(area.x + 1, area.bottom() - 1, area.width - 2, 1);
            lanes::overlay(buf, foot, "REGISTRY ORBIT / chk", TEAL, gpu);
        }
    }
    for (i, t) in targets.iter().enumerate() {
        if t.tag.is_none() || (i != active && t.source != Source::Npm) {
            continue;
        }
        let p = Beacon::new(i, targets.len(), t).top;
        let name = t.repo.rsplit('/').next().unwrap_or(t.repo);
        let label = match (i == active, t.source) {
            (true, Source::Npm) => format!("chk {name}"),
            (true, _) => name.into(),
            _ => "chk".into(),
        };
        let w = (area.width / 3).min(label.len() as u16);
        let (x, y) = project(p, area.width.into(), area.height.into());
        let left = if p.0 > 0.5 {
            (x as u16).saturating_sub(w + 2)
        } else {
            x as u16 + 2
        };
        let r = Rect::new(
            area.x + left.min(area.width - w),
            area.y + (y as u16).min(area.height - 1),
            w,
            1,
        );
        lanes::overlay(buf, r, &safe_text(&label, ascii), t.hue(), gpu);
    }
}

fn radar_floor(pix: &mut PixelFb) {
    fb::draw_cockpit_backdrop(pix);
    let pal = theme::pal();
    let ink = color_rgb(pal.secondary);
    let edge = color_rgb(pal.edge);
    let (w, h) = (pix.w as f32, pix.h as f32);
    let c = project(CENTER, w, h);
    let (rx, ry) = project(AXES, w, h);
    // Recessed outer rim, with ribs on the near face of the dial.
    for i in 0..=48 {
        let a = TAU * i as f32 / 96.;
        let p = project(polar(a, 1.), w, h);
        let q = (p.0, p.1 + 0.048 * h);
        pix.line_aa(p, q, ink, 0.65, 0., 0.3, false);
    }
    for i in 1..=3 {
        let depth = i as f32 * 0.016 * h;
        stage::draw_ellipse_ring(pix, (c.0, c.1 + depth), rx, ry, edge, 0.75, 0.55, 0);
    }
    for day in RINGS {
        let r = radius(day * DAY);
        stage::draw_ellipse_ring(pix, c, rx * r, ry * r, ink, 0.85, 0.68, 0);
    }
    for k in 0..12 {
        let a = azimuth(k, 12);
        pix.line_aa(c, project(polar(a, 1.), w, h), ink, 0.6, 0., 0.3, false);
    }
    for k in 0..120 {
        let a = azimuth(k, 120);
        let r = if k % 5 == 0 { 1.065 } else { 1.025 };
        pix.line_aa(
            project(polar(a, 1.), w, h),
            project(polar(a, r), w, h),
            ink,
            0.6,
            0.6,
            0.7,
            false,
        );
    }
    stage::draw_ellipse_ring(
        pix,
        c,
        rx * REGISTRY,
        ry * REGISTRY,
        color_rgb(pal.muted),
        0.85,
        0.8,
        1,
    );
    stage::draw_chamber_frame(pix, edge, ink);
}

fn draw_radar(pix: &mut PixelFb, targets: &[Target], active: usize, sweep: f32) {
    lanes::backdrop(pix, 842, radar_floor);
    let pal = theme::pal();
    let (w, h) = (pix.w as f32, pix.h as f32);
    let c = project(CENTER, w, h);
    let (rx, ry) = project(AXES, w, h);
    let ink = color_rgb(pal.primary);
    stage::draw_sweep_wedge(pix, c, rx * REGISTRY, ry * REGISTRY, sweep, 1.18, ink, 0.56);
    let tip = project(polar(sweep, REGISTRY), w, h);
    pix.dot_glow(tip.0, tip.1, ink, 2., 7., 0.93, true);
    pix.ring_aa(c.0, c.1, rx.min(ry) * 0.1, ink, 0.9, 3., 0.9, true);
    pix.pixel_blip(c.0, c.1, ink, color_rgb(pal.text), 2);
    for (i, t) in targets.iter().enumerate() {
        if t.tag.is_some() {
            beacon(pix, Beacon::new(i, targets.len(), t), t, i == active, sweep);
        }
    }
}

fn beacon(pix: &mut PixelFb, b: Beacon, t: &Target, lock: bool, sweep: f32) {
    let (w, h) = (pix.w as f32, pix.h as f32);
    let r = (w.min(h) * 0.017).clamp(3., 14.);
    let foot = project(b.foot, w, h);
    let top = project(b.top, w, h);
    let (x, y) = top;
    let flare = b.flare(sweep);
    let white = color_rgb(theme::pal().text);
    let ink = stage::lerp_rgb(holo::resolve_rgb(t.hue()), white, flare);
    stage::draw_ellipse_ring(pix, foot, r * 1.4, r * 0.63, ink, 0.8, 0.94, 0);
    pix.line_aa(foot, top, ink, 0.9, 3., 0.9, true);
    let npm = t.source == Source::Npm;
    pix.ring_aa(
        x,
        y,
        r * (1.45 + flare * 0.8),
        ink,
        0.75,
        r * 0.65,
        0.35 + 0.65 * flare,
        true,
    );
    if !npm {
        pix.dot_glow(
            x,
            y,
            ink,
            r * 0.38,
            r * (1.8 + flare),
            0.58 + 0.4 * flare,
            true,
        );
    }
    diamond(pix, top, r, ink, npm);
    if !npm {
        pix.pixel_blip(x, y, ink, white, (r * 0.26) as isize)
    }
    if lock {
        pix.draw_target_reticle(x, y, ink, white, r * 2.1, true)
    }
    if !npm && t.age > 365 * DAY {
        chevron(pix, b.angle, foot, r, ink)
    }
}

fn diamond(pix: &mut PixelFb, (x, y): Point, r: f32, ink: Rgb, hollow: bool) {
    let v = [(x, y - r), (x + r * 0.82, y), (x, y + r), (x - r * 0.82, y)];
    if hollow {
        // Knock out the stem, sweep and graticule underneath the registry mark.
        let panel = color_rgb(theme::pal().panel);
        pix.fill_tri_over(v[0], v[1], v[2], panel, 1.);
        pix.fill_tri_over(v[2], v[3], v[0], panel, 1.);
    }
    for i in 0..4 {
        let (a, b) = (v[i], v[(i + 1) % 4]);
        if !hollow {
            pix.fill_tri_over(a, b, (x, y), ink, [0.9, 0.3, 0.55, 0.7][i])
        }
        pix.line_aa(a, b, ink, 0.95, 1.4, 0.95, true);
    }
}

fn chevron(pix: &mut PixelFb, angle: f32, foot: Point, r: f32, ink: Rgb) {
    let (s, c) = angle.sin_cos();
    let tip = (foot.0 + 2.8 * r * c, foot.1 + 2.8 * r * s);
    for side in [-1., 1.] {
        let base = (
            foot.0 + r * (1.6 * c - side * s),
            foot.1 + r * (1.6 * s + side * c),
        );
        pix.line_aa(base, tip, ink, 1., 2., 0.95, true);
    }
}

fn wire_radar(grid: &mut braille::BrailleGrid, targets: &[Target], active: usize, sweep: f32) {
    let (w, h) = (grid.width(), grid.height());
    let at = |(x, y): Point| (w * f64::from(x), h * f64::from(y));
    for k in 0..12 {
        grid.line(at(CENTER), at(polar(azimuth(k, 12), 1.)), EDGE, 1)
    }
    for r in RINGS.map(|d| radius(d * DAY)).into_iter().chain([REGISTRY]) {
        for k in 0..96 {
            if r != REGISTRY || k % 2 == 0 {
                grid.line(
                    at(polar(azimuth(k, 96), r)),
                    at(polar(azimuth(k + 1, 96), r)),
                    TEAL,
                    1,
                );
            }
        }
    }
    grid.line(at(CENTER), at(polar(sweep, REGISTRY)), MINT, 2);
    for (i, t) in targets.iter().enumerate() {
        if t.tag.is_none() {
            continue;
        }
        let b = Beacon::new(i, targets.len(), t);
        grid.line(at(b.foot), at(b.top), t.hue(), 2);
        grid.ring(at(b.top), if active == i { 2.7 } else { 1.5 }, t.hue(), 3);
        if t.source != Source::Npm {
            let (x, y) = at(b.top);
            grid.dot(x, y, TEXT, 4);
        }
    }
}

fn histogram(buf: &mut Buffer, area: Rect, bins: [u64; 6], state: &SceneState) {
    let top = row(area, 0);
    theme::fill(buf, top, BAR);
    write(buf, top, "LATEST-TAG AGE DISTRIBUTION", bold(TEAL));
    let plot = rows(area, 2, area.height - 3);
    let mut key = holo::Signature::new();
    for value in bins {
        key.push(value)
    }
    let sig = holo::sig_hash(&[833, holo::palette_hash(theme::pal()) as u64, key.finish()]);
    if !lanes::panel(plot, state, sig, |pix| bars(pix, bins)) {
        braille::with_braille(plot, buf, state.ascii, state.reduced_color, |grid| {
            let dx = grid.width() / 6.;
            let scale = grid.height() / peak(bins);
            for (i, count) in bins.into_iter().enumerate() {
                let x = (i as f64 + 0.5) * dx;
                let base = grid.height() - 1.;
                for k in 0..(dx * 0.6) as usize {
                    let u = x - 0.3 * dx + k as f64;
                    let color = if count == 0 { EDGE } else { TEAL };
                    grid.line(
                        (u, base),
                        (u, (base - scale * count as f64).max(0.)),
                        color,
                        1,
                    );
                }
            }
        });
    }
    for (i, label) in BINS.iter().enumerate() {
        let center = (i as u16 * 2 + 1) * area.width / 12;
        let count = bins[i].to_string();
        let x = center
            .saturating_sub(label.len() as u16 / 2)
            .min(area.width - label.len() as u16);
        field(buf, row(area, area.height - 1), x, 8, label, fg(MUTED));
        field(
            buf,
            row(area, 1),
            center - count.len() as u16 / 2,
            3,
            &count,
            bold(TEXT),
        );
    }
}

fn peak(bins: [u64; 6]) -> f64 {
    bins.into_iter().max().unwrap_or_default().max(1) as f64
}

fn bars(pix: &mut PixelFb, bins: [u64; 6]) {
    fb::draw_cockpit_backdrop(pix);
    let pal = theme::pal();
    let (w, h) = (pix.w as f32, pix.h as f32);
    let unit = w / 6.;
    let base = h * 0.94;
    for i in 1..=4 {
        pix.hline_1px(
            (base * i as f32 / 4.) as usize,
            color_rgb(pal.edge),
            0.55,
            3,
        )
    }
    for (i, count) in bins.into_iter().enumerate() {
        if count == 0 {
            continue;
        }
        let x = (i as f32 + 0.5) * unit;
        let y = base - h * 0.84 * count as f32 / peak(bins) as f32;
        let ink = stage::lerp_rgb(
            color_rgb(pal.primary),
            color_rgb(pal.secondary),
            i as f32 / 5.,
        );
        let left = x - unit * 0.29;
        let right = x + unit * 0.29;
        pix.fill_rect_over(
            left as usize,
            y as usize,
            (right - left) as usize,
            (base - y) as usize,
            ink,
            0.16,
        );
        stage::fill_scan_quad(
            pix,
            [(left, y), (right, y), (right, base), (left, base)],
            ink,
            96,
        );
        for side in [left, right] {
            pix.line_aa((side, y), (side, base), ink, 0.9, 2., 0.7, true);
        }
        pix.line_aa((left, y), (right, y), ink, 1.3, 5., 1., true);
        pix.dot_glow(x, y, color_rgb(pal.text), 1.2, 5., 0.88, true);
    }
    stage::draw_chamber_frame(pix, color_rgb(pal.edge), color_rgb(pal.secondary));
}

const SAMPLES: [(&str, u64); RELEASE_MAX_REPOS] = [
    ("sample-v1.6.0", 3 * 3600),
    ("sample-v1.5.1", 2 * DAY),
    ("sample-v2.5.7", 6 * DAY),
    ("sample-v1.0.4", 11 * DAY),
    ("sample-v8.1.3", 19 * DAY),
    ("sample-v2.4.2", 34 * DAY),
    ("sample-v0.1.5", 58 * DAY),
    ("sample-v1.1.0", 112 * DAY),
    ("sample-v0.1.0", 205 * DAY),
    ("sample-v3.7.1", 284 * DAY),
    ("sample-v0.9.8", 337 * DAY),
    ("sample-v4.2.1", 402 * DAY),
];

pub(crate) fn demo(snap: &mut Snapshot, widget: &Widget) {
    let repos = release_repositories(&widget.release_repos);
    let releases = repos
        .iter()
        .enumerate()
        .map(|(i, repo)| ReleaseReading {
            repo: repo.clone(),
            tag: SAMPLES[i].0.into(),
            link: String::new(),
            published: if Source::of(repo) == Source::Npm {
                0
            } else {
                1_791_072_000 - SAMPLES[i].1
            },
            checked: 1_791_072_000,
            cached: false,
        })
        .collect();
    snap.lines.push("Simulated public release tags".into());
    snap.release_radar = Some(Arc::new(ReleaseRadar { repos, releases }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::holo::kitty;
    use crate::status_view::{assert_kitty_plot, test_scene};
    use std::collections::BTreeMap;

    fn report() -> ReleaseRadar {
        let repos = vec![
            "owner/tool".to_owned(),
            "npm:package".to_owned(),
            "pypi:lib".to_owned(),
            "other/missing".to_owned(),
        ];
        let releases = repos
            .iter()
            .zip([31 * DAY, 0, 7 * DAY])
            .map(|(repo, age)| ReleaseReading {
                repo: repo.clone(),
                tag: "v1.0–rc".to_owned(),
                link: String::new(),
                published: if age == 0 { 0 } else { 1_791_072_000 - age },
                checked: 1_791_072_000 - 60,
                cached: false,
            })
            .collect();
        ReleaseRadar { repos, releases }
    }

    #[test]
    fn kitty_registers_only_the_compact_sweep() {
        let snap = Snapshot {
            release_radar: Some(Arc::new(report())),
            ..Default::default()
        };
        let data = BTreeMap::from([("releases".into(), snap)]);
        assert_kitty_plot(test_scene(&data), render, Rect::new(0, 1, 40, 10));
    }

    fn demo_snapshot(repos: Vec<String>) -> Snapshot {
        let mut widget = Widget::new(
            crate::scenes::Kind::ReleaseRadar,
            &crate::config::Config::default(),
        );
        widget.release_repos = repos;
        let mut snap = Snapshot::default();
        demo(&mut snap, &widget);
        snap
    }

    fn kitty_frame(scene: &SceneState, w: u16, h: u16) -> (Buffer, Vec<Rect>, String) {
        let caps = kitty::GpuCaps {
            mode: kitty::GpuMode::KittyDirect,
            cell_w: 6,
            cell_h: 12,
        };
        holo::begin_frame(caps, false, false, false);
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        render(&mut buf, area, scene);
        let rects = holo::skip_rects(<[Rect]>::to_vec);
        let mut out = Vec::new();
        kitty::flush_pending(&mut out).unwrap();
        holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
        (buf, rects, String::from_utf8(out).unwrap())
    }

    #[test]
    fn fullscreen_kitty_reuses_the_histogram_across_sweeps() {
        let data = BTreeMap::from([("releases".into(), demo_snapshot(vec![]))]);
        let mut scene = test_scene(&data);
        scene.ascii = false;
        let (_, rects, first) = kitty_frame(&scene, 160, 50);
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0], Rect::new(0, 1, 83, 48));
        assert_eq!(rects[1], Rect::new(84, 16, 76, 32));
        assert!(first.contains(",i=4200,") && first.contains(",i=4201,"));
        scene.tick += 195;
        let (_, next, second) = kitty_frame(&scene, 160, 50);
        assert_eq!(next, rects);
        assert!(second.contains(",i=4200,"));
        assert!(!second.contains(",i=4201,"));
    }

    #[test]
    fn tiled_histogram_has_room_for_all_labels_and_a_kitty_plot() {
        let data = BTreeMap::from([("releases".into(), demo_snapshot(vec![]))]);
        let mut scene = test_scene(&data);
        scene.ascii = false;
        let (buf, plots, _) = kitty_frame(&scene, 60, 24);
        assert_eq!(plots.len(), 1);
        let text: String = buf.content.iter().map(|c| c.symbol()).collect();
        assert!(text.contains("CHK / REGISTRY CHECK ONLY"));
        assert!(!text.contains("AGE DISTRIBUTION"));
        for width in [77, 80] {
            let (buf, plots, _) = kitty_frame(&scene, width, 24);
            assert_eq!(plots.len(), 2);
            let chart = plots[1];
            assert!(chart.height >= 3);
            let labels: String = (chart.x..chart.right())
                .map(|x| buf[(x, chart.bottom())].symbol())
                .collect();
            assert!(labels.split_whitespace().eq(BINS), "{labels}");
        }
    }

    #[test]
    fn twelve_repos_keep_registry_checks_and_over_year_tags_visible() {
        let mut repos = crate::config::RELEASE_DEFAULT_REPOS
            .map(str::to_owned)
            .to_vec();
        repos.extend([
            "owner/alpha".into(),
            "owner/beta".into(),
            "owner/gamma".into(),
            "owner/delta".into(),
            "owner/epsilon".into(),
            "npm:package".into(),
            "pypi:library".into(),
            "owner/older".into(),
        ]);
        let data = BTreeMap::from([("releases".into(), demo_snapshot(repos))]);
        let mut scene = test_scene(&data);
        scene.ascii = false;
        for (w, h) in [(80, 24), (160, 50)] {
            let (buf, plots, _) = kitty_frame(&scene, w, h);
            assert_eq!(plots.len(), 2);
            assert!(plots[1].height >= 3);
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(text.contains("12 REPOS"));
            for (tag, _) in SAMPLES {
                assert!(text.contains(tag), "{w}x{h} missing {tag}");
            }
            assert!(text.contains("REGISTRY ORBIT / chk"));
        }
    }

    #[test]
    fn beacon_marks_over_year_tags_and_leaves_npm_diamonds_hollow() {
        let report = report();
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        let draw = |target: &Target| {
            let mut pix = PixelFb::default();
            pix.resize_clear(400, 400);
            beacon(&mut pix, Beacon::new(3, 12, target), target, false, 1.);
            pix
        };
        let mut github = Target::read(&report.repos[0], &report, &scene, false);
        github.age = 365 * DAY;
        let limit = draw(&github);
        github.age += 1;
        let old = draw(&github);
        // The east spoke ends at x=362. Only the outward chevron reaches x=380.
        let rgb = |pix: &PixelFb, x: usize, y: usize| {
            let [r, g, b, _] = pix.rgba.as_chunks::<4>().0[y * pix.w + x];
            [r, g, b]
        };
        assert_eq!(rgb(&limit, 380, 216), [0; 3]);
        assert_ne!(rgb(&old, 380, 216), [0; 3]);
        let mut npm = Target::read(&report.repos[1], &report, &scene, false);
        npm.age = github.age;
        let registry = draw(&npm);
        let (x, y) = project(Beacon::new(3, 12, &npm).top, 400., 400.);
        let (x, y) = (x.round() as usize, y.round() as usize);
        assert_eq!(rgb(&registry, x, y), color_rgb(theme::pal().panel));
        assert_ne!(rgb(&registry, x, y - 7), color_rgb(theme::pal().panel));
        npm.age = 0;
        assert!(registry.rgba == draw(&npm).rgba);
    }

    #[test]
    fn compact_columns_align_mixed_sources_and_keep_short_names() {
        let mut report = report();
        report.repos[0] = "a/b".into();
        report.releases[0].repo = "a/b".into();
        report.releases[0].tag = "v1".into();
        let data = BTreeMap::from([(
            "releases".into(),
            Snapshot {
                release_radar: Some(Arc::new(report)),
                ..Default::default()
            },
        )]);
        let scene = test_scene(&data);
        for w in [14, 15, 16, 17, 26, 38] {
            let area = Rect::new(0, 0, w, 5);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &scene);
            let line = |y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>();
            assert!(line(1).contains("a/b"));
            let tag = line(1).find("v1").unwrap();
            for y in 1..=3 {
                assert_eq!(line(y).starts_with('['), w == 38);
                assert_eq!(line(y).find("v1"), Some(tag));
            }
        }
    }

    #[test]
    fn check_orbit_is_independent_of_age_and_missing_reports_are_excluded() {
        let report = report();
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        let mut targets: Vec<_> = report
            .repos
            .iter()
            .map(|repo| Target::read(repo, &report, &scene, false))
            .collect();
        assert_eq!(targets[1].age, 60);
        assert_eq!(targets[1].age_label(), "chk");
        assert_eq!(targets[1].date(false), "chk 10-03");
        assert_eq!(targets[1].orbit(), REGISTRY);
        targets[1].age = 800 * DAY;
        assert_eq!(targets[1].orbit(), REGISTRY);
        assert_eq!(distribution(&targets), [0, 0, 1, 1, 0, 1]);
        assert_eq!(radius(365 * DAY), radius(800 * DAY));
        assert!(radius(31 * DAY) > radius(30 * DAY));
        let b = Beacon::new(0, targets.len(), &targets[0]);
        assert_eq!(b.flare(b.angle), 1.);
        assert_eq!(b.flare(b.angle + 0.36), 0.);
    }

    #[test]
    fn radar_repeats_then_sweeps_and_histogram_is_static() {
        let report = report();
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        let targets: Vec<_> = report
            .repos
            .iter()
            .map(|repo| Target::read(repo, &report, &scene, false))
            .collect();
        let mut pix = PixelFb::default();
        pix.resize_clear(320, 160);
        draw_radar(&mut pix, &targets, 0, 0.);
        let frame = pix.rgba.clone();
        draw_radar(&mut pix, &targets, 0, 0.);
        assert_eq!(frame, pix.rgba);
        draw_radar(&mut pix, &targets, 0, 1.);
        assert_ne!(frame, pix.rgba);
        let bins = distribution(&targets);
        bars(&mut pix, bins);
        let chart = pix.rgba.clone();
        bars(&mut pix, bins);
        assert_eq!(chart, pix.rgba);
    }

    #[test]
    fn all_demo_targets_survive_tiled_and_wide_layouts() {
        let snap = demo_snapshot(vec![]);
        let demo = snap.release_radar.as_ref().unwrap();
        assert_eq!(demo.releases.len(), 4);
        for (r, (tag, age)) in demo.releases.iter().zip(SAMPLES) {
            assert_eq!(r.tag, tag);
            assert_eq!(r.checked - r.published, age);
        }
        let data = BTreeMap::from([("releases".into(), snap)]);
        let mut scene = test_scene(&data);
        scene.demo = true;
        for (w, h) in [(42, 13), (44, 18), (52, 21), (80, 24), (160, 50), (240, 65)] {
            let area = Rect::new(2, 3, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &scene);
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            for label in crate::config::RELEASE_DEFAULT_REPOS
                .into_iter()
                .chain(["sample-v1.0"])
            {
                assert!(text.contains(label), "{w}x{h} missing {label}");
            }
        }
    }

    #[test]
    fn ascii_table_and_orbits_fit_tiny_and_wide_rects() {
        let snap = Snapshot {
            release_radar: Some(Arc::new(report())),
            ..Snapshot::default()
        };
        let data = BTreeMap::from([("releases".to_owned(), snap)]);
        let scene = test_scene(&data);
        for (w, h) in [
            (0, 0),
            (1, 1),
            (20, 4),
            (44, 18),
            (45, 20),
            (80, 24),
            (96, 12),
            (160, 50),
            (240, 65),
        ] {
            let area = Rect::new(2, 3, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &scene);
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(text.is_ascii());
            if w >= 44 {
                for label in [
                    "[GH]",
                    "[NPM]",
                    "[PYPI]",
                    "v1.0?rc",
                    "NO REPORT",
                    "UPSTREAM / STABLE RELEASES",
                ] {
                    assert!(text.contains(label), "{w}x{h} missing {label}");
                }
            }
        }
    }
}
