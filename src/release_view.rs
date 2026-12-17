//! Release vault. Depth and height encode publication age. Registry checks have a separate dock.
use crate::{
    config::{
        RELEASE_MAX_REPOS, Widget, npm_release_name, pypi_release_name, release_repositories,
    },
    holo::{
        self, braille, cache, color_rgb,
        fb::{self, PixelFb},
        kitty,
        stage25d::{self as stage, Box3D, StageBox25},
    },
    model::{ReleaseRadar, ReleaseReading, Snapshot},
    scenes::SceneState,
    status_view::lanes::{self, Point, Rgb, field, meter, rows, safe_text},
    theme::{self, AMBER, BAR, BASE, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color, text::Span};
use sgp4::chrono::DateTime;
use std::{f32::consts::TAU, sync::Arc};

const DAY: u64 = 86_400;
const RULINGS: [u64; 5] = [1, 7, 30, 90, 365];
const BINS: [&str; 6] = ["<1d", "1-7d", "7-30d", "30-90d", ">90d", "CHK"];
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
    checked: u64,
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
            checked: 0,
            timestamp: 0,
            age: 0,
        };
        if let Some(item) = report.releases.iter().find(|r| r.repo == repo) {
            target.checked = item.checked;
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
        let fmt = if self.source == Source::Npm && !wide {
            "chk %m-%d"
        } else if wide {
            "%Y-%m-%d %H:%M UTC"
        } else {
            "%Y-%m-%d"
        };
        timestamp(self.timestamp, fmt)
    }

    fn detail(&self) -> String {
        if self.tag.is_none() {
            return "NO REPORT".into();
        }
        if self.source == Source::Npm {
            return "REGISTRY CHECK".into();
        }
        format!(
            "{:02}d {:02}h {:02}m {:02}s",
            self.age / DAY,
            self.age / 3600 % 24,
            self.age / 60 % 60,
            self.age % 60
        )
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

    // Minute resolution keeps the glass stationary between clock updates.
    // Retain the exact one-year boundary for the overflow marker.
    fn plotted_age(&self) -> u64 {
        if self.source == Source::Npm || self.tag.is_none() {
            0
        } else if self.age > 365 * DAY {
            365 * DAY + 1
        } else {
            self.age / 60 * 60
        }
    }

    fn recency(&self) -> f32 {
        if self.source == Source::Npm || self.tag.is_none() {
            0.
        } else {
            1. - log_age(self.plotted_age())
        }
    }
}

fn log_age(age: u64) -> f32 {
    (1. + (age as f32 / DAY as f32).min(365.)).ln() / 366.0_f32.ln()
}

fn timestamp(seconds: u64, fmt: &str) -> String {
    DateTime::from_timestamp(seconds as i64, 0)
        .map_or_else(|| "--".into(), |d| d.format(fmt).to_string())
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
                _ if t.age <= 90 * DAY => 3,
                _ => 4,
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
    let vault = Vault::new(&targets, state.tick);
    let active = vault.active;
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
    let footer = footer(buf, area, n, state.demo);
    let body = rows(area, 1, area.height - 1 - footer);
    let (plot, hud) = layout(body, n);
    vault.render(buf, plot, state);
    readout(buf, hud, &targets, active, state);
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
    let room = usize::from(top.width).saturating_sub(label.len() + 1);
    for note in [
        format!("{count} REPOS | FRESHEST {age} | VAULT LOCK"),
        format!("{count} REPOS | FRESHEST {age}"),
        format!("{count} REPOS"),
    ] {
        if note.len() <= room {
            theme::right(buf, top, &note, bold(TEAL));
            break;
        }
    }
}

fn layout(body: Rect, n: u16) -> (Rect, Rect) {
    if body.width >= 60 {
        let percent = if body.width >= 96 && body.height >= 22 {
            52
        } else {
            42
        };
        let width = (u32::from(body.width) * percent / 100) as u16;
        return lanes::columns(body, width.min(body.width - 37));
    }
    // Reserve a line per repository before expanding the lock card.
    let spare = body.height.saturating_sub(n);
    let lock = match spare {
        0..12 => 0,
        12..15 => 2,
        _ => 4,
    };
    let h = spare.saturating_sub(1 + lock).min(12);
    (rows(body, 0, h), rows(body, h, body.height - h))
}

fn manifest_layout(hud: Rect, n: u16) -> (u16, u16, u16, u16) {
    let extra = hud.height.saturating_sub(n);
    let chart = if hud.width >= HISTOGRAM_WIDTH && extra >= HISTOGRAM_HEIGHT + 3 {
        HISTOGRAM_HEIGHT
    } else {
        0
    };
    let lock = match extra - chart {
        0..3 => 0,
        3..5 => 2,
        _ => 4,
    };
    let heading = u16::from(extra > lock);
    let room = hud.height - lock - heading;
    let stride = match (room - chart) / n {
        slots @ 4.. if n <= 4 && hud.width >= 60 => slots.min(5),
        2.. => 2,
        _ => 1,
    };
    (lock, heading, stride, chart)
}

fn readout(buf: &mut Buffer, hud: Rect, targets: &[Target], active: usize, state: &SceneState) {
    let n = targets.len() as u16;
    let (lock, heading, stride, chart) = manifest_layout(hud, n);
    let room = hud.height - lock - heading;
    if lock > 0 {
        if let Some(t) = targets.get(active) {
            spotlight(buf, rows(hud, 0, lock), t, active, state.ascii);
        } else {
            write(
                buf,
                row(hud, 0),
                "NO REPORT / WAITING FOR STABLE TAGS",
                bold(MUTED),
            );
        }
    }
    let cols = CompactColumns::new(hud.width, targets);
    if heading > 0 {
        columns(buf, row(hud, lock), stride, cols);
    }
    let table_h = (n * stride).max(cols.height(targets)).min(room - chart);
    table(
        buf,
        rows(hud, lock + heading, table_h),
        targets,
        active,
        stride,
        cols,
        state.ascii,
    );
    let tail = rows(hud, lock + heading + table_h, room - table_h);
    if chart > 0 {
        histogram(buf, tail, distribution(targets), state);
    } else {
        age_key(buf, tail, targets);
    }
}

fn age_key(buf: &mut Buffer, area: Rect, targets: &[Target]) {
    let counts = distribution(targets);
    let mut y = 0;
    for (present, text) in [
        (true, "DEPTH / LOG AGE    HEIGHT / RECENCY"),
        (
            targets.iter().any(|t| t.plotted_age() > 365 * DAY),
            ">> / PUBLISHED OVER 365d AGO",
        ),
        (counts[5] > 0, "CHK / REGISTRY CHECK ONLY"),
    ] {
        if present {
            write(buf, row(area, y), text, fg(MUTED));
            y += 1;
        }
    }
    if area.height > y {
        write(
            buf,
            row(area, y),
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
        theme::right(buf, row(area, 2), &t.detail(), fg(TEAL));
        meter(buf, row(area, 3), t.recency(), t.hue(), ascii);
    }
}

fn columns(buf: &mut Buffer, line: Rect, stride: u16, cols: CompactColumns) {
    theme::fill(buf, line, BAR);
    if stride == 1 {
        field(
            buf,
            line,
            cols.name,
            cols.tag - cols.name,
            "REPOSITORY",
            fg(MUTED),
        );
        field(buf, line, cols.tag, 10, "LATEST TAG", fg(MUTED));
        if cols.age {
            theme::right(buf, line, "AGE", fg(MUTED));
        }
    } else {
        write(buf, line, "MANIFEST / SOURCE & REPOSITORY", fg(MUTED));
        if line.width >= 60 {
            theme::right(buf, line, "LATEST TAG / AGE", fg(MUTED));
        }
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
        let badge = targets
            .iter()
            .map(|t| t.source.badge().0.len() + 1)
            .max()
            .unwrap_or(0);
        let name = if width >= 18 && w > names + tags + badge {
            badge
        } else {
            0
        };
        let split = (name + names + 1).min(w - tags.min(w / 3));
        Self {
            name: name as u16,
            tag: split as u16,
            age: w >= split + tags + 4,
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
        match stride {
            1 => compact_row(buf, block, t, cols, ascii),
            2 => double_row(buf, block, t, i, ascii),
            _ => dossier(buf, block, t, i, ascii),
        }
        spare -= u16::from(wrap);
        y += height;
    }
}

fn manifest_head(buf: &mut Buffer, head: Rect, t: &Target, i: usize, ascii: bool) {
    let (badge, hue) = t.source.badge();
    write(buf, head, &format!("{:02}", i + 1), fg(MUTED));
    field(buf, head, 3, 6, badge, bold(hue));
    let tag = t.tag(ascii);
    let pill = (Span::raw(&tag).width().min(usize::from(head.width / 2)) as u16).max(14);
    let offset = head.width - pill;
    field(
        buf,
        head,
        10,
        offset - 11,
        &safe_text(t.repo, ascii),
        bold(TEXT),
    );
    field(buf, head, offset, pill, &tag, bold(BASE).bg(t.hue()));
}

fn dossier(buf: &mut Buffer, block: Rect, t: &Target, i: usize, ascii: bool) {
    manifest_head(buf, row(block, 0), t, i, ascii);
    let date = row(block, 1);
    let kind = if t.source == Source::Npm {
        "CHECKED"
    } else {
        "PUBLISHED"
    };
    field(
        buf,
        date,
        3,
        35,
        &format!("{kind} {}", t.date(true)),
        fg(TEXT),
    );
    theme::right(buf, date, &t.detail(), bold(t.hue()));
    let note = match t.source {
        Source::Github => "GITHUB / STABLE RELEASE",
        Source::Pypi => "PYPI / STABLE UPLOAD",
        Source::Npm => "NPM / LATEST TAG",
    };
    let info = row(block, 2);
    field(buf, info, 3, 26, note, fg(MUTED));
    if t.tag.is_some() {
        let checked = timestamp(t.checked, "%Y-%m-%d %H:%M UTC");
        theme::right(buf, info, &format!("LAST CHECK {checked}"), fg(MUTED));
    }
    let bar = row(block, 3);
    if t.source == Source::Npm || t.tag.is_none() {
        field(buf, bar, 3, 44, "NO PUBLICATION AGE", fg(MUTED));
    } else {
        field(buf, bar, 3, 12, "LOG RECENCY", fg(TEAL));
        meter(
            buf,
            Rect::new(bar.x + 16, bar.y, bar.width - 16, 1),
            t.recency(),
            t.hue(),
            ascii,
        );
    }
}

fn double_row(buf: &mut Buffer, block: Rect, t: &Target, i: usize, ascii: bool) {
    let head = row(block, 0);
    let detail = row(block, 1);
    if block.width >= 68 {
        manifest_head(buf, head, t, i, ascii);
        field(buf, detail, block.width - 17, 10, &t.date(false), fg(TEXT));
        meter(
            buf,
            Rect::new(detail.x + 3, detail.y, detail.width - 22, 1),
            t.recency(),
            t.hue(),
            ascii,
        );
    } else {
        let (badge, hue) = t.source.badge();
        write(buf, head, &format!("{:02}", i + 1), fg(MUTED));
        field(buf, head, 3, 6, badge, bold(hue));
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
            &t.tag(ascii),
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
    let tag = t.tag(ascii);
    field(
        buf,
        line,
        cols.tag,
        line.width - cols.tag,
        &tag,
        bold(t.hue()),
    );
    if cols.age {
        let age = t.age_label();
        if Span::raw(&tag).width() + age.len() < usize::from(line.width - cols.tag) {
            theme::right(buf, line, &age, fg(MUTED))
        }
    }
}

const FLOOR: f32 = -0.62;
const NOW: f32 = 0.92;
const REAR: f32 = -1.;
const DOCK: f32 = -1.16;
const EXTENT: f32 = 1.36;
type World = (f32, f32, f32);

fn depth(age: u64) -> f32 {
    if age >= 365 * DAY {
        REAR
    } else {
        NOW - 1.92 * log_age(age)
    }
}

fn camera(w: f32, h: f32) -> StageBox25 {
    let margins = [0.025 * w, 0.10 * h, 0.025 * w, 0.04 * h];
    StageBox25::fit(
        -0.40,
        0.36,
        9.0,
        Box3D::new(-1.38, 1.38, -0.64, 0.88, -1.24, 1.08),
        margins,
        w,
        h,
    )
}

#[derive(Clone, Copy)]
struct Monolith {
    x: f32,
    z: f32,
    wx: f32,
    wz: f32,
    h: f32,
}

impl Monolith {
    fn new(i: usize, n: usize, t: &Target) -> Self {
        let x = if n == 1 {
            0.
        } else {
            -1.12 + 2.24 * i as f32 / (n - 1) as f32
        };
        let wx = (0.80 / n.max(3) as f32).clamp(0.075, 0.22);
        let (z, h, wz) = match (t.tag, t.source) {
            (None, _) => (0., 0., wx.min(0.14)),
            (_, Source::Npm) => (DOCK, 0.42, wx.min(0.08)),
            _ => (
                depth(t.plotted_age()),
                0.28 + 0.96 * t.recency(),
                wx.min(0.14),
            ),
        };
        Self { x, z, wx, wz, h }
    }

    fn bounds(self) -> Box3D {
        Box3D::new(
            self.x - self.wx,
            self.x + self.wx,
            FLOOR,
            FLOOR + self.h,
            self.z - self.wz,
            self.z + self.wz,
        )
    }

    fn center(self, fraction: f32) -> World {
        (self.x, FLOOR + fraction * self.h, self.z)
    }

    fn crown(self) -> World {
        let (x, y, z) = self.center(1.);
        (x, y + if z == DOCK { 0. } else { self.wx * 0.64 }, z)
    }

    fn lane(self, cam: &StageBox25) -> [Point; 2] {
        [cam.pt((self.x, FLOOR, NOW)).0, cam.pt(self.center(0.)).0]
    }

    fn plane(self, cam: &StageBox25, fraction: f32) -> [Point; 4] {
        let y = FLOOR + self.h * fraction;
        let b = self.bounds();
        [(b.x0, b.z0), (b.x1, b.z0), (b.x1, b.z1), (b.x0, b.z1)].map(|(x, z)| cam.pt((x, y, z)).0)
    }

    fn chevrons(self, cam: &StageBox25) -> [[Point; 3]; 2] {
        [-1.04, -1.12].map(|z| {
            let dx = self.wx * 0.65;
            [
                (self.x - dx, FLOOR, z),
                (self.x, FLOOR, z - 0.08),
                (self.x + dx, FLOOR, z),
            ]
            .map(|p| cam.pt(p).0)
        })
    }
}

struct Vault<'a> {
    targets: &'a [Target<'a>],
    has_npm: bool,
    geometry: u64,
    active: usize,
    phase: f32,
}

impl<'a> Vault<'a> {
    fn new(targets: &'a [Target], tick: u64) -> Self {
        let mut key = holo::Signature::new();
        for t in targets {
            key.push(t.source as u64);
            key.push(t.tag.is_some() as u64);
            key.push(t.cached as u64);
            key.push(t.plotted_age());
        }
        let mut tagged = targets.iter().enumerate().filter(|(_, t)| t.tag.is_some());
        let count = tagged.clone().count();
        let slot = (tick / 180) as usize % count.max(1);
        let active = tagged.nth(slot).map_or(targets.len(), |(i, _)| i);
        Self {
            targets,
            has_npm: targets.iter().any(|t| t.source == Source::Npm),
            geometry: key.finish(),
            active,
            phase: if count == 0 {
                0.
            } else {
                stage::anim_phase(tick, 180)
            },
        }
    }

    fn lane(&self, i: usize) -> Monolith {
        Monolith::new(i, self.targets.len(), &self.targets[i])
    }

    fn scan_height(&self) -> f32 {
        0.5 - 0.5 * (TAU * self.phase).cos()
    }

    fn render(&self, buf: &mut Buffer, area: Rect, state: &SceneState) {
        if area.is_empty() {
            return;
        }
        let sig = holo::sig_hash(&[
            832,
            holo::palette_hash(theme::pal()) as u64,
            self.geometry,
            self.active as u64,
            self.phase.to_bits().into(),
        ]);
        let gpu = lanes::panel(area, state, sig, |pix| self.draw(pix));
        let (w, h) = if gpu {
            let caps = kitty::runtime_caps();
            let (w, h) = fb::fit_fb_size(area.width, area.height, caps.cell_w, caps.cell_h);
            (w as f32, h as f32)
        } else {
            (f32::from(area.width) * 2., f32::from(area.height) * 4.)
        };
        let cam = camera(w, h);
        if !gpu {
            braille::with_braille(area, buf, state.ascii, state.reduced_color, |grid| {
                self.wire(grid, &cam)
            });
        }
        let cell = (w / f32::from(area.width), h / f32::from(area.height));
        self.labels(buf, area, &cam, cell, gpu, state.ascii);
    }

    fn backdrop(&self, pix: &PixelFb) -> cache::BackdropKey {
        cache::BackdropKey {
            tag: 842,
            w: pix.w as u16,
            h: pix.h as u16,
            pal_hash: holo::palette_hash(theme::pal()),
            params: holo::sig_hash(&[
                self.targets.len() as u64,
                self.has_npm as u64,
                self.geometry,
                pix.w as u64,
                pix.h as u64,
            ]),
        }
    }

    fn draw(&self, pix: &mut PixelFb) {
        let cam = camera(pix.w as f32, pix.h as f32);
        cache::get_or_render(pix, self.backdrop(pix), false, |pix| {
            self.architecture(pix, &cam)
        });
        if let Some(t) = self.targets.get(self.active) {
            self.scan(
                pix,
                &cam,
                self.lane(self.active),
                holo::resolve_rgb(t.hue()),
            );
        }
    }

    fn architecture(&self, pix: &mut PixelFb, cam: &StageBox25) {
        fb::draw_cockpit_backdrop(pix);
        let pal = theme::pal();
        let edge = color_rgb(pal.edge);
        let secondary = color_rgb(pal.secondary);
        stage::draw_chamber_frame(pix, edge, secondary);
        floor(pix, cam, self.has_npm);
        let mut order = [(0usize, 0f32); RELEASE_MAX_REPOS];
        let order = &mut order[..self.targets.len()];
        for (i, slot) in order.iter_mut().enumerate() {
            let m = self.lane(i);
            *slot = (i, m.z);
            let a = cam.pt((m.x, FLOOR, NOW)).0;
            let b = cam.pt((m.x, FLOOR, REAR)).0;
            pix.line_aa(a, b, secondary, 0.55, 0., 0.46, false);
            pix.pixel_blip(a.0, a.1, secondary, edge, 1);
            let t = &self.targets[i];
            if t.tag.is_some() {
                let [start, end] = m.lane(cam);
                pix.line_aa(start, end, holo::resolve_rgb(t.hue()), 0.6, 0., 0.8, false);
            }
        }
        // Increasing lane index means increasing x, so ties paint right to left.
        order.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        for &(i, _) in order.iter() {
            artifact(pix, cam, self.lane(i), &self.targets[i]);
        }
    }

    fn scan(&self, pix: &mut PixelFb, cam: &StageBox25, m: Monolith, ink: Rgb) {
        let core = color_rgb(theme::pal().text);
        let plane = m.plane(cam, self.scan_height());
        for j in 0..4 {
            pix.line_aa(plane[j], plane[(j + 1) % 4], ink, 0.85, 3.2, 0.94, true);
        }
        stage::draw_conduit_pulse(pix, &m.lane(cam), ink, core, self.phase, 2, 0.65);
        let ((x, y), _) = cam.pt(m.crown());
        let gap = (cam.cam.scale * m.wx * 0.52).clamp(5., 19.);
        pix.draw_target_reticle(x, y, ink, core, gap, true);
    }
}

fn floor(pix: &mut PixelFb, cam: &StageBox25, has_npm: bool) {
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    let accent = color_rgb(pal.secondary);
    let front = color_rgb(pal.primary);
    let at = |x, z| cam.pt((x, FLOOR, z)).0;
    stage::draw_floor_grid(
        pix,
        cam,
        (-EXTENT, EXTENT),
        (REAR, NOW),
        FLOOR,
        16,
        12,
        edge,
        0.72,
    );
    for day in RULINGS {
        let z = depth(day * DAY);
        pix.line_aa(at(-EXTENT, z), at(EXTENT, z), accent, 0.55, 1.4, 0.56, true);
        for side in [-EXTENT, EXTENT] {
            let (x, y) = at(side, z);
            pix.pixel_blip(x, y, accent, front, 1);
        }
    }
    pix.line_aa(
        at(-EXTENT, NOW),
        at(EXTENT, NOW),
        front,
        0.8,
        2.2,
        0.85,
        true,
    );
    if has_npm {
        for z in [DOCK - 0.06, DOCK + 0.06] {
            for k in (0..48).step_by(2) {
                let x = |i: usize| EXTENT * (i as f32 / 24. - 1.);
                pix.line_aa(at(x(k), z), at(x(k + 1), z), accent, 0.6, 0., 0.9, false);
            }
        }
    }
    gantries(cam, pix.w as f32, pix.h as f32, |a, b| {
        pix.line_aa(a, b, accent, 0.55, 0., 0.44, false);
    });
    for side in [-EXTENT, EXTENT] {
        for j in 0..=8 {
            let y = FLOOR + j as f32 * 0.18;
            let a = cam.pt((side, y, REAR)).0;
            let b = cam.pt((side * 0.97, y, REAR)).0;
            pix.line_aa(a, b, accent, 0.55, 0., 0.7, false);
        }
    }
}

// Tie the rear lintel and front bus into the chamber corners. The outer
// supports absorb the spare space around the aspect-preserving projection.
fn gantries(cam: &StageBox25, w: f32, h: f32, mut line: impl FnMut(Point, Point)) {
    let top = |x| cam.pt((x, 0.84, REAR)).0;
    line(top(-EXTENT), top(EXTENT));
    for (side, edge) in [(-EXTENT, 0.04 * w), (EXTENT, 0.96 * w)] {
        let foot = cam.pt((side, FLOOR, REAR)).0;
        let front = cam.pt((side, FLOOR, NOW)).0;
        line(foot, top(side));
        line(foot, front);
        for (start, end) in [(top(side), 0.10 * h), (front, 0.95 * h)] {
            let dx = edge - start.0;
            let dy = end - start.1;
            let bevel = dx.abs().min(dy.abs());
            let elbow = (start.0 + bevel * dx.signum(), start.1 + bevel * dy.signum());
            line(start, elbow);
            line(elbow, (edge, end));
        }
    }
}

fn artifact(pix: &mut PixelFb, cam: &StageBox25, m: Monolith, t: &Target) {
    let ink = holo::resolve_rgb(t.hue());
    let core = color_rgb(theme::pal().text);
    if t.tag.is_none() {
        stage::draw_plane_ring(pix, cam, m.center(0.), m.wx, m.wz, ink, 0.6, 0.9, 2);
        return;
    }
    if t.source == Source::Npm {
        stage::draw_glass_prism(pix, cam, m.bounds(), ink, core, 0, true);
        return;
    }
    if t.age > 365 * DAY {
        for [left, tip, right] in m.chevrons(cam) {
            for base in [left, right] {
                pix.line_aa(base, tip, ink, 0.82, 2., 1., true);
            }
        }
    }
    stage::draw_plane_ring(
        pix,
        cam,
        m.center(0.),
        m.wx * 1.17,
        m.wz * 1.12,
        ink,
        0.6,
        0.95,
        0,
    );
    stage::draw_drop_pillar(pix, cam, m.center(1.), FLOOR, ink, 0.7);
    stage::draw_glass_prism(pix, cam, m.bounds(), ink, core, 146, false);
    for dx in [-0.62, -0.3, 0.3, 0.62] {
        let rib = |f| {
            cam.pt((m.x + dx * m.wx, FLOOR + m.h * f, m.z + 0.4 * m.wz))
                .0
        };
        pix.line_aa(rib(0.04), rib(0.96), ink, 0.52, 0., 0.48, true);
    }
    if t.source == Source::Pypi {
        stage::draw_plane_ring(
            pix,
            cam,
            m.center(0.5),
            m.wx * 1.17,
            m.wz * 1.18,
            ink,
            0.76,
            1.,
            0,
        );
    }
    if t.cached {
        let v = m.bounds().corners().map(|p| cam.pt(p).0);
        for (a, b) in [(3, 6), (2, 7)] {
            pix.line_aa(v[a], v[b], holo::resolve_rgb(AMBER), 0.65, 0., 0.98, false);
        }
    }
    diamond(pix, cam, m, ink, core);
}

fn diamond(pix: &mut PixelFb, cam: &StageBox25, m: Monolith, ink: Rgb, core: Rgb) {
    let (x, y) = cam.pt(m.crown()).0;
    let r = (cam.cam.scale * m.wx * 0.34).clamp(2., 14.);
    let v = [(x, y - r), (x + 0.78 * r, y), (x, y + r), (x - 0.78 * r, y)];
    pix.dot_glow(x, y, ink, r * 0.25, 1.7 * r, 0.68, true);
    for j in 0..4 {
        let (a, b) = (v[j], v[(j + 1) % 4]);
        pix.fill_tri_over(a, b, (x, y), ink, [0.92, 0.32, 0.58, 0.74][j]);
        pix.line_aa(a, b, ink, 0.55, 0., 0.84, true);
    }
    pix.pixel_blip(x, y, ink, core, 1);
}

impl Vault<'_> {
    fn labels(
        &self,
        buf: &mut Buffer,
        area: Rect,
        cam: &StageBox25,
        cell: Point,
        gpu: bool,
        ascii: bool,
    ) {
        if area.height < 3 {
            return;
        }
        let legend = match area.width {
            0..28 => "1d 7d 30d 90d 365d",
            28..32 => "LOG AGE / 1d 7d 30d 90d 365d",
            _ => "LOG AGE / 1d  7d  30d  90d  365d",
        };
        let inset = u16::from(usize::from(area.width) > legend.len());
        let line = |y| Rect::new(area.x + inset, y, area.width - inset, 1);
        lanes::overlay(buf, line(area.y), legend, TEAL, gpu);
        if self.has_npm {
            lanes::overlay(buf, line(area.bottom() - 1), "CHK BAY / chk", TEAL, gpu);
        }
        let mut used = [Rect::default(); RELEASE_MAX_REPOS];
        for (i, t) in self.targets.iter().enumerate() {
            if t.tag.is_none()
                || (self.targets.len() > 6 && i != self.active && t.source != Source::Npm)
            {
                continue;
            }
            let name = safe_text(t.repo.rsplit(['/', ':']).next().unwrap_or(t.repo), ascii);
            let width = Span::raw(name.as_ref())
                .width()
                .min(14)
                .min(usize::from(area.width / 3)) as u16;
            let (x, y) = cam.pt(self.lane(i).crown()).0;
            let anchor = (area.x + (x / cell.0) as u16, area.y + (y / cell.1) as u16);
            if let Some(label) = label_position(area, anchor, width, &used[..i]) {
                used[i] = label;
                let hue = if i == self.active { TEXT } else { t.hue() };
                lanes::overlay(buf, label, &name, hue, gpu);
            }
        }
    }

    fn wire(&self, grid: &mut braille::BrailleGrid, cam: &StageBox25) {
        let at = |x, z| dots(cam.pt((x, FLOOR, z)).0);
        for day in RULINGS {
            let z = depth(day * DAY);
            grid.line(at(-EXTENT, z), at(EXTENT, z), TEAL, 1);
        }
        grid.line(at(-EXTENT, NOW), at(EXTENT, NOW), MINT, 2);
        gantries(cam, grid.width() as f32, grid.height() as f32, |a, b| {
            grid.line(dots(a), dots(b), EDGE, 1);
        });
        if self.has_npm {
            for k in 0..32 {
                let x = EXTENT * (k as f32 / 16. - 1.);
                let (u, v) = at(x, DOCK);
                grid.dot(u, v, TEAL, 1);
            }
        }
        for (i, t) in self.targets.iter().enumerate() {
            let m = self.lane(i);
            grid.line(at(m.x, NOW), at(m.x, REAR), EDGE, 1);
            wire_artifact(grid, cam, m, t);
            if i == self.active {
                wire_plane(grid, m.plane(cam, self.scan_height()), TEXT, 5);
            }
        }
    }
}

// Search above each crown first. Reserve one cell between adjacent names,
// and keep the two legend rows free even when the vault is only a few rows tall.
fn label_position(area: Rect, (x, y): (u16, u16), width: u16, used: &[Rect]) -> Option<Rect> {
    let left = x
        .saturating_sub(width / 2)
        .clamp(area.x, area.right() - width);
    let top = area.y + 1;
    let bottom = y.saturating_sub(1).clamp(top, area.bottom() - 2);
    // Every nearest free interval starts at the anchor or touches an existing label.
    let mut best = None;
    let mut distance = u32::MAX;
    for row in (top..=bottom).rev() {
        let neighbors = used.iter().filter(|r| r.y == row);
        let edges = neighbors
            .clone()
            .flat_map(|r| [r.x.saturating_sub(width + 1), r.right().saturating_add(1)]);
        for col in std::iter::once(left).chain(edges) {
            let label = Rect::new(col, row, width, 1);
            let cost = u32::from(col.abs_diff(left)) + 2 * u32::from(bottom - row);
            if cost < distance
                && col >= area.x
                && col <= area.right() - width
                && neighbors
                    .clone()
                    .all(|other| other.right() < col || label.right() < other.x)
            {
                best = Some(label);
                distance = cost;
            }
        }
        if distance <= 2 * u32::from(bottom - row) {
            break;
        }
    }
    best
}

fn dots((x, y): Point) -> (f64, f64) {
    (f64::from(x), f64::from(y))
}

fn wire_plane(grid: &mut braille::BrailleGrid, v: [Point; 4], hue: Color, priority: u8) {
    for j in 0..4 {
        grid.line(dots(v[j]), dots(v[(j + 1) % 4]), hue, priority);
    }
}

fn wire_artifact(grid: &mut braille::BrailleGrid, cam: &StageBox25, m: Monolith, t: &Target) {
    let base = m.plane(cam, 0.);
    let top = m.plane(cam, 1.);
    let hue = t.hue();
    if t.tag.is_none() {
        for (x, y) in base.map(dots) {
            grid.dot(x, y, hue, 2);
        }
        return;
    }
    wire_plane(grid, base, hue, 3);
    wire_plane(grid, top, hue, 3);
    for j in 0..4 {
        grid.line(dots(base[j]), dots(top[j]), hue, 3);
    }
    if t.source == Source::Npm {
        return;
    }
    if t.source == Source::Pypi {
        wire_plane(grid, m.plane(cam, 0.5), hue, 4);
    }
    if t.cached {
        grid.line(dots(base[3]), dots(top[2]), AMBER, 4);
        grid.line(dots(base[2]), dots(top[3]), AMBER, 4);
    }
    let (x, y) = dots(cam.pt(m.crown()).0);
    for corner in top {
        grid.line(dots(corner), (x, y), hue, 3);
    }
    grid.dot(x, y, TEXT, 4);
    if t.age > 365 * DAY {
        for [a, b, c] in m.chevrons(cam) {
            grid.line(dots(a), dots(b), hue, 4);
            grid.line(dots(b), dots(c), hue, 4);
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
        let center = ((i as u32 * 2 + 1) * u32::from(area.width) / 12) as u16;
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
        let x = (i as f32 + 0.5) * unit;
        let height = h * 0.82 * count as f32 / peak(bins) as f32;
        let ink = stage::lerp_rgb(
            color_rgb(pal.primary),
            color_rgb(pal.secondary),
            i as f32 / 5.,
        );
        glass_column(pix, (x, base), unit, height, ink);
    }
    stage::draw_chamber_frame(pix, color_rgb(pal.edge), color_rgb(pal.secondary));
}

fn glass_column(pix: &mut PixelFb, (x, base): Point, unit: f32, height: f32, ink: Rgb) {
    let dx = unit * 0.31;
    let dy = (unit * 0.085).min(pix.h as f32 * 0.05);
    let y = base - height;
    let cap = [
        (x - dx, y),
        (x + dx * 0.36, y + dy),
        (x + dx, y),
        (x - dx * 0.36, y - dy),
    ];
    if height == 0. {
        for j in 0..4 {
            pix.line_aa(cap[j], cap[(j + 1) % 4], ink, 0.55, 0., 0.42, false);
        }
        return;
    }
    let foot = |(u, v): Point| (u, v + height);
    for j in 0..2 {
        let (a, b) = (cap[j], cap[j + 1]);
        let facet = [a, b, foot(b), foot(a)];
        let tone = if j == 0 {
            ink
        } else {
            stage::scale_rgb(ink, 0.55)
        };
        pix.fill_tri_over(a, b, foot(b), tone, 0.16);
        pix.fill_tri_over(a, foot(b), foot(a), tone, 0.16);
        stage::fill_scan_quad(pix, facet, tone, 112);
        pix.line_aa(foot(a), foot(b), ink, 0.55, 0., 0.6, false);
    }
    for &p in &cap[..3] {
        pix.line_aa(p, foot(p), ink, 0.6, 0., 0.84, false);
    }
    pix.fill_tri_over(cap[0], cap[1], cap[2], ink, 0.72);
    pix.fill_tri_over(cap[0], cap[2], cap[3], ink, 0.42);
    for j in 0..4 {
        pix.line_aa(cap[j], cap[(j + 1) % 4], ink, 0.65, 1.6, 0.82, true);
    }
    pix.pixel_blip(cap[1].0, cap[1].1, ink, color_rgb(theme::pal().text), 1);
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
    fn kitty_registers_only_the_compact_vault() {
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
    fn fullscreen_kitty_reuses_the_histogram_across_locks() {
        let data = BTreeMap::from([("releases".into(), demo_snapshot(vec![]))]);
        let mut scene = test_scene(&data);
        scene.ascii = false;
        let (buf, rects, first) = kitty_frame(&scene, 160, 50);
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0], Rect::new(0, 1, 83, 48));
        assert_eq!(rects[1], Rect::new(84, 28, 76, 20));
        assert!(first.contains(",i=4200,") && first.contains(",i=4201,"));
        let text: String = buf.content.iter().map(|c| c.symbol()).collect();
        assert!(text.contains("4 REPOS | FRESHEST 3h | VAULT LOCK"));
        assert_eq!(text.matches("PUBLISHED ").count(), 4);
        assert!(text.contains("00d 03h 00m 00s"));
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
        assert!(!text.contains("CHK BAY"));
        assert!(!text.contains("AGE DISTRIBUTION"));
        for width in [77, 80] {
            let (buf, plots, _) = kitty_frame(&scene, width, 24);
            assert_eq!(plots.len(), 2);
            let legend: String = (0..plots[0].width)
                .map(|x| buf[(x, plots[0].y)].symbol())
                .collect();
            assert!(legend.ends_with("365d"), "{legend}");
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
        for (w, h) in [(44, 18), (52, 21), (80, 24), (160, 50)] {
            let (buf, plots, _) = kitty_frame(&scene, w, h);
            assert_eq!(plots.len(), if w >= 80 { 2 } else { 1 });
            assert!(plots.iter().all(|plot| plot.height >= 3));
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(text.contains("12 REPOS"));
            for (tag, _) in SAMPLES {
                assert!(text.contains(tag), "{w}x{h} missing {tag}");
            }
            assert!(text.contains("CHK BAY / chk"));
        }
    }

    fn targets(report: &ReleaseRadar) -> Vec<Target<'_>> {
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        report
            .repos
            .iter()
            .map(|repo| Target::read(repo, report, &scene, false))
            .collect()
    }

    fn pixels(vault: &Vault) -> PixelFb {
        let mut pix = PixelFb::default();
        pix.resize_clear(360, 240);
        vault.draw(&mut pix);
        pix
    }

    #[test]
    fn npm_is_a_hollow_check_on_a_fixed_shelf_at_every_age() {
        let report = report();
        let mut list = targets(&report);
        let npm = &list[1];
        assert_eq!(npm.age_label(), "chk");
        assert_eq!(npm.date(false), "chk 10-03");
        assert_eq!(npm.detail(), "REGISTRY CHECK");
        let vault = Vault::new(&list, 225);
        let m = vault.lane(1);
        assert_eq!((m.z, m.h), (DOCK, 0.42));
        let cam = camera(480., 320.);
        let mut actual = PixelFb::default();
        actual.resize_clear(480, 320);
        artifact(&mut actual, &cam, m, npm);
        let mut expected = PixelFb::default();
        expected.resize_clear(480, 320);
        stage::draw_glass_prism(
            &mut expected,
            &cam,
            m.bounds(),
            holo::resolve_rgb(npm.hue()),
            color_rgb(theme::pal().text),
            0,
            true,
        );
        assert!(actual.rgba == expected.rgba);
        assert!(
            actual
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[..3] != [0; 3])
        );
        let frame = pixels(&vault);
        let key = vault.backdrop(&frame);
        list[1].age = 800 * DAY;
        let older = Vault::new(&list, 225);
        assert_eq!(key, older.backdrop(&frame));
        let mut fresh = PixelFb::default();
        fresh.resize_clear(360, 240);
        older.architecture(&mut fresh, &camera(360., 240.));
        older.scan(
            &mut fresh,
            &camera(360., 240.),
            older.lane(1),
            holo::resolve_rgb(list[1].hue()),
        );
        assert!(frame.rgba == fresh.rgba);
        assert_eq!(distribution(&list), [0, 0, 1, 1, 0, 1]);
    }

    #[test]
    fn overflow_adds_two_rear_chevrons_without_moving_the_prism() {
        let report = report();
        let mut list = targets(&report);
        let cam = camera(800., 560.);
        let draw = |t: &Target| {
            let mut pix = PixelFb::default();
            pix.resize_clear(800, 560);
            let m = Monolith::new(0, 1, t);
            assert_eq!(m.z, REAR);
            artifact(&mut pix, &cam, m, t);
            pix
        };
        list[0].age = 365 * DAY;
        let limit = draw(&list[0]);
        list[0].age += 1;
        let old = draw(&list[0]);
        let m = Monolith::new(0, 1, &list[0]);
        for [_, (x, y), _] in m.chevrons(&cam) {
            let index = y.floor() as usize * old.w + x.floor() as usize;
            assert_ne!(
                limit.rgba.as_chunks::<4>().0[index],
                old.rgba.as_chunks::<4>().0[index]
            );
        }
        list[0].age = 800 * DAY;
        assert!(old.rgba == draw(&list[0]).rgba);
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
    fn focus_moves_only_on_tagged_lanes_and_reuses_the_same_architecture() {
        let report = report();
        let mut list = targets(&report);
        let first = Vault::new(&list, 0);
        let frame = pixels(&first);
        let key = first.backdrop(&frame);
        assert!(frame.rgba == pixels(&first).rgba);
        assert_eq!(first.scan_height(), 0.);
        let high = Vault::new(&list, 90);
        assert_eq!(high.scan_height(), 1.);
        assert!(frame.rgba != pixels(&high).rgba);
        for (tick, i) in [(0, 0), (180, 1), (360, 2), (540, 0)] {
            let view = Vault::new(&list, tick);
            assert_eq!(view.active, i);
            assert_eq!(key, view.backdrop(&frame));
        }
        assert_eq!(first.lane(3).z, 0.);
        assert_eq!(first.lane(3).h, 0.);
        list[0].cached = true;
        assert_ne!(key, Vault::new(&list, 0).backdrop(&frame));
        for t in &mut list {
            t.tag = None;
        }
        let empty = Vault::new(&list, 721);
        assert_eq!(empty.phase, 0.);
        assert!(empty.targets.get(empty.active).is_none());
        assert!(pixels(&empty).rgba == pixels(&Vault::new(&list, 0)).rgba);
    }

    #[test]
    fn tiled_crown_labels_are_intact_and_manifests_align() {
        let data = BTreeMap::from([("releases".into(), demo_snapshot(vec![]))]);
        let mut scene = test_scene(&data);
        scene.ascii = false;
        for (w, h) in [(44, 18), (45, 20), (52, 21), (160, 50)] {
            let (buf, plots, _) = kitty_frame(&scene, w, h);
            let plot = plots[0];
            let labels: String = (plot.y..plot.bottom())
                .flat_map(|y| (plot.x..plot.right()).map(move |x| (x, y)))
                .map(|p| buf[p].symbol())
                .collect();
            assert!(labels.contains("LOG AGE / 1d  7d  30d  90d  365d"));
            for name in ["whodis", "stratacat", "cybercenter", "aeris"] {
                assert!(labels.contains(name), "{w}x{h} missing {name}: {labels}");
            }
            if w < 60 {
                assert!((9..=11).contains(&plot.height));
                let tags: Vec<_> = buf
                    .content
                    .chunks_exact(w as usize)
                    .rev()
                    .skip(1)
                    .take(4)
                    .map(|line| {
                        line.iter()
                            .map(|c| c.symbol())
                            .collect::<String>()
                            .find("sample-v")
                    })
                    .collect();
                assert!(tags[0].is_some() && tags.iter().all(|x| *x == tags[0]));
            }
        }
    }

    #[test]
    fn braille_projects_the_floor_and_glass() {
        let data = BTreeMap::from([("releases".into(), demo_snapshot(vec![]))]);
        let mut scene = test_scene(&data);
        scene.ascii = false;
        scene.reduced_color = true;
        let area = Rect::new(2, 3, 52, 21);
        let mut buf = Buffer::empty(area);
        render(&mut buf, area, &scene);
        let text: String = buf.content[52..52 * 11]
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(
            text.chars()
                .filter(|c| ('\u{2801}'..='\u{28ff}').contains(c))
                .count()
                > 35
        );
        assert!(
            text.chars()
                .all(|c| c.is_ascii() || ('\u{2801}'..='\u{28ff}').contains(&c))
        );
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
        for (w, h) in [
            (42, 13),
            (44, 18),
            (45, 20),
            (52, 21),
            (80, 24),
            (160, 50),
            (240, 65),
        ] {
            let area = Rect::new(2, 3, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &scene);
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            for label in crate::config::RELEASE_DEFAULT_REPOS
                .into_iter()
                .chain(SAMPLES[..4].iter().map(|s| s.0))
            {
                assert!(text.contains(label), "{w}x{h} missing {label}");
            }
        }
    }

    #[test]
    fn ascii_manifest_and_vault_fit_tiny_and_wide_rects() {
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
