//! Public version tags, not downloads, update recommendations or security details.
use crate::{
    config::{Widget, npm_release_name, pypi_release_name, release_repositories},
    holo::{self, braille, color_rgb, fb, kitty},
    model::{ReleaseRadar, ReleaseReading, Snapshot},
    scenes::SceneState,
    status_view::lanes::{band, field, safe_text, split},
    theme::{self, AMBER, BAR, BASE, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use sgp4::chrono::DateTime;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

const DAY: u64 = 86_400;
const WINDOW: u64 = 30 * DAY;
const MARKS: [(u64, &str); 5] = [
    (30, "-30d"),
    (21, "-21d"),
    (14, "-14d"),
    (7, "-7d"),
    (0, "NOW"),
];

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
        if !wide && self.source == Source::Npm {
            return "latest tag".into();
        }
        let fmt = if self.source == Source::Npm {
            "chk %m-%d"
        } else {
            "%Y-%m-%d"
        };
        DateTime::from_timestamp(self.timestamp as i64, 0)
            .map_or_else(|| "--".into(), |d| d.format(fmt).to_string())
    }

    fn age_label(&self) -> String {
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
}

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    if area.is_empty() {
        return;
    }
    let snap = state.snapshots.get("releases");
    let Some(report) = snap.and_then(|s| s.release_radar.as_deref()) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for GitHub releases");
        write(buf, row(area, 0), &safe_text(note, state.ascii), fg(MUTED));
        return;
    };
    let failed = snap.is_some_and(|s| s.error.is_some());
    let targets: Vec<_> = report
        .repos
        .iter()
        .map(|repo| Target::read(repo, report, state, failed))
        .collect();
    let npm = targets.iter().any(|t| t.source == Source::Npm);
    let pypi = targets.iter().any(|t| t.source == Source::Pypi);
    let (label, hint) = captions(state.demo, failed, npm, pypi);
    let top = row(area, 0);
    theme::fill(buf, top, BAR);
    write(buf, top, label, bold(if failed { AMBER } else { MINT }));
    if targets.is_empty() {
        return;
    }
    let wide = area.width >= 60;
    let roomy = area.height >= 9;
    let n = targets.len() as u16;
    let rows = if !roomy {
        n
    } else if wide {
        1 + n
    } else {
        2 * n
    };
    let footer = u16::from(area.height > 1 + rows);
    if footer > 0 {
        write(buf, row(area, area.height - 1), hint, fg(MUTED));
    }
    let body = Rect::new(area.x, area.y + 1, area.width, area.height - 1 - footer);
    let (table, scope) = split(body, (area.width / 2).clamp(66, 88), rows, n + 2);
    ledger(buf, table, &targets, roomy, npm, state.ascii);
    if !scope.is_empty() {
        cadence(buf, scope, &targets, npm, state);
    }
}

fn captions(demo: bool, failed: bool, npm: bool, pypi: bool) -> (&'static str, &'static str) {
    if demo {
        return ("DEMO / STABLE RELEASES", "Simulated releases");
    }
    let label = match (failed, npm || pypi) {
        (true, true) => "REGISTRIES / CACHED TAGS",
        (true, false) => "GITHUB / CACHED RELEASES",
        (false, true) => "REGISTRIES / PUBLISHED TAGS",
        (false, false) => "GITHUB / STABLE RELEASES",
    };
    let hint = match (npm, pypi) {
        (true, true) => "npm: tag / PyPI: upload   X Links",
        (true, false) => "npm: latest tag  |  X  Source links",
        (false, true) => "PyPI: recent upload  |  X Links",
        (false, false) => "X  Official release links",
    };
    (label, hint)
}

fn ledger(buf: &mut Buffer, area: Rect, targets: &[Target], roomy: bool, npm: bool, ascii: bool) {
    let wide = area.width >= 60;
    let header = u16::from(wide && roomy);
    if header > 0 {
        columns(buf, row(area, 0), npm);
    }
    let body = Rect::new(area.x, area.y + header, area.width, area.height - header);
    let count = targets.len().min(body.height.into());
    for (i, target) in targets.iter().take(count).enumerate() {
        let block = band(body, i, count);
        let shade = i % 2 == 1;
        if wide {
            let line = row(block, block.height / 2);
            if shade {
                theme::fill(buf, line, BAR);
            }
            wide_row(buf, line, target, ascii);
        } else {
            if shade {
                let rows = 2u16.min(block.height);
                let y = block.height.saturating_sub(rows) / 2;
                theme::fill(buf, Rect::new(block.x, block.y + y, block.width, rows), BAR);
            }
            compact_row(buf, block, target, ascii);
        }
    }
}

// Keep the tag and date anchored when the repository column expands.
fn offsets(width: u16) -> (u16, u16) {
    let date = width - if width >= 66 { 17 } else { 10 };
    let tag = (date - 24).max(30);
    (tag, date)
}

fn columns(buf: &mut Buffer, line: Rect, npm: bool) {
    let (tag, date) = offsets(line.width);
    theme::fill(buf, line, BAR);
    field(
        buf,
        line,
        7,
        13,
        if npm { "TARGET" } else { "REPOSITORY" },
        fg(MUTED),
    );
    field(buf, line, tag, 9, "TAG", fg(MUTED));
    let heading = if npm { "DATE UTC" } else { "PUBLISHED UTC" };
    let len = heading.len() as u16;
    field(
        buf,
        line,
        date.min(line.width - len),
        len,
        heading,
        fg(MUTED),
    );
    if line.width >= 66 {
        theme::right(buf, line, "AGE", fg(MUTED));
    }
}

fn wide_row(buf: &mut Buffer, block: Rect, t: &Target, ascii: bool) {
    let line = row(block, block.height / 2);
    let (tag, date) = offsets(line.width);
    let (badge, color) = t.source.badge();
    write(buf, line, badge, bold(color));
    field(buf, line, 7, tag - 8, t.repo, bold(TEXT));
    field(
        buf,
        line,
        tag,
        date - tag - 1,
        &t.tag(ascii),
        bold(BASE).bg(t.hue()),
    );
    if t.tag.is_some() {
        field(buf, line, date, 10, &t.date(true), fg(TEXT));
        if line.width >= 66 {
            theme::right(buf, line, &t.age_label(), bold(t.hue()));
        }
    }
}

fn compact_row(buf: &mut Buffer, block: Rect, t: &Target, ascii: bool) {
    let (badge, color) = t.source.badge();
    let tag = t.tag(ascii);
    if block.height == 1 {
        let start = if block.width >= 40 { 7 } else { 0 };
        field(buf, block, 0, start, badge, bold(color));
        let at = block.width / 2 + start;
        field(
            buf,
            block,
            start,
            at.saturating_sub(start),
            t.repo,
            bold(TEXT),
        );
        field(buf, block, at, block.width - at, &tag, bold(t.hue()));
        return;
    }
    let y = block.height.saturating_sub(2) / 2;
    let line = row(block, y);
    write(buf, line, badge, bold(color));
    field(buf, line, 7, line.width, t.repo, bold(TEXT));
    let detail = row(block, y + 1);
    let date = if t.tag.is_some() {
        t.date(false)
    } else {
        String::new()
    };
    let start = if line.width >= 32 { 7 } else { 1 };
    let space = line.width.saturating_sub(start + date.len() as u16 + 1);
    field(
        buf,
        detail,
        start,
        space.max(12),
        &tag,
        bold(BASE).bg(t.hue()),
    );
    if space >= 12 {
        theme::right(buf, detail, &date, fg(MUTED));
    }
}

fn position(age: u64) -> f32 {
    // Match the minute resolution used by the Kitty panel cache.
    let minutes = age.min(WINDOW) / 60;
    0.04 + 0.92 * (1.0 - minutes as f32 / (WINDOW / 60) as f32)
}

fn column(plot: Rect, age: u64) -> u16 {
    (position(age) * f32::from(plot.width - 1)).round() as u16
}

fn cadence(buf: &mut Buffer, area: Rect, targets: &[Target], npm: bool, state: &SceneState) {
    let title = row(area, 0);
    theme::fill(buf, title, BAR);
    write(buf, title, "30D RELEASE CADENCE", bold(TEAL));
    if npm {
        theme::right(
            buf,
            title,
            if area.width >= 31 {
                "npm = check"
            } else if area.width >= 27 {
                "npm chk"
            } else {
                ""
            },
            fg(MUTED),
        );
    }
    let labels = if area.width >= 34 {
        area.width.saturating_sub(26).min(20)
    } else {
        0
    };
    let body = Rect::new(area.x, area.y + 2, area.width, area.height - 2);
    let plot = Rect::new(body.x + labels, body.y, body.width - labels, body.height);
    let axis = Rect::new(plot.x, area.y + 1, plot.width, 1);
    for (day, text) in MARKS {
        let center = column(plot, day * DAY);
        let len = text.len() as u16;
        let at = center.saturating_sub(len / 2).min(plot.width - len);
        field(buf, axis, at, len, text, fg(MUTED));
    }
    lane_labels(buf, body, targets, labels);
    if !state.ascii && !state.reduced_color && gpu(plot, targets) {
        return;
    }
    fallback(buf, plot, targets, state);
}

fn lane_labels(buf: &mut Buffer, body: Rect, targets: &[Target], labels: u16) {
    if labels < 3 {
        return;
    }
    for (i, t) in targets.iter().enumerate() {
        let stripe = band(body, i, targets.len());
        let line = row(stripe, stripe.height / 2);
        let max = usize::from(labels.saturating_sub(2));
        let name = if t.repo.len() <= max {
            t.repo
        } else {
            t.repo.rsplit('/').next().unwrap_or(t.repo)
        };
        field(buf, line, 1, labels.saturating_sub(2), name, bold(t.hue()));
    }
}

fn gpu(area: Rect, targets: &[Target]) -> bool {
    let mut key = DefaultHasher::new();
    for t in targets {
        (
            t.repo,
            t.tag,
            t.cached,
            t.timestamp,
            t.age.min(WINDOW) / 60,
            t.age > WINDOW,
        )
            .hash(&mut key);
    }
    let sig = holo::sig_hash(&[832, holo::palette_hash(theme::pal()) as u64, key.finish()]);
    if kitty::render_panel_raw(area, sig, |pix| draw_timeline(pix, targets)) {
        holo::register_rect(area);
        return true;
    }
    false
}

fn draw_timeline(pix: &mut fb::PixelFb, targets: &[Target]) {
    fb::draw_cockpit_backdrop(pix);
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    let w = pix.w.saturating_sub(1) as f32;
    let h = pix.h as f32 / targets.len() as f32;
    for (day, _) in MARKS {
        let x = (position(day * DAY) * w).round() as usize;
        pix.vline_1px(x, edge, 0.88, 1);
    }
    for (i, t) in targets.iter().enumerate() {
        let y = (i as f32 + 0.5) * h;
        pix.hline_1px((i as f32 * h) as usize, edge, 0.44, 2);
        pix.hline_1px(y as usize, color_rgb(pal.muted), 0.42, 3);
        if t.tag.is_none() {
            continue;
        }
        let rgb = holo::resolve_rgb(t.source.badge().1);
        let x = w * position(t.age);
        let alpha = if t.cached { 0.52 } else { 0.92 };
        let now = w * position(0);
        let segments = ((now - x) / 4.0).ceil().min(24.0) as usize;
        let at = |n: usize| (x + (now - x) * n as f32 / segments as f32, y);
        for k in 0..segments {
            pix.line_aa(
                at(k),
                at(k + 1),
                rgb,
                0.95,
                2.8,
                alpha * (1.0 - 0.8 * k as f32 / segments as f32),
                false,
            );
        }
        pix.line_aa((x, y), (x, y + h * 0.36), rgb, 0.5, 1.2, alpha * 0.72, true);
        let r = (h * 0.14).clamp(3.0, 12.0);
        pix.ring_aa(x, y, r, rgb, 0.85, 3.2, alpha, true);
        pix.pixel_blip(x, y, rgb, color_rgb(pal.text), (r * 0.55) as isize);
        if t.age > WINDOW {
            for sign in [-1.0, 1.0] {
                pix.line_aa((1.0, y), (x, y + sign * r), rgb, 1.1, 1.8, 0.95, true);
            }
        }
    }
    pix.draw_hud_ticks(edge);
}

fn fallback(buf: &mut Buffer, plot: Rect, targets: &[Target], state: &SceneState) {
    braille::with_braille(plot, buf, state.ascii, state.reduced_color, |grid| {
        let dot = |age| 2.0 * f64::from(column(plot, age));
        for (day, _) in MARKS {
            grid.grid_vline(dot(day * DAY), EDGE, 3);
        }
        for (i, t) in targets.iter().enumerate() {
            let stripe = band(plot, i, targets.len());
            let y = 4.0 * f64::from(stripe.y - plot.y + stripe.height / 2) + 1.0;
            grid.grid_hline(y, EDGE, 3);
            if t.tag.is_some() {
                let x = dot(t.age);
                let hue = t.source.badge().1;
                grid.line((x, y), (dot(0), y), hue, 2);
                let bottom = 4.0 * f64::from(stripe.bottom() - plot.y) - 1.0;
                grid.line((x, y), (x, bottom), hue, 2);
            }
        }
    });
    for (i, t) in targets.iter().enumerate() {
        if t.tag.is_none() {
            continue;
        }
        let stripe = band(plot, i, targets.len());
        let x = column(plot, t.age);
        let marker = if t.age > WINDOW {
            "<"
        } else if state.ascii {
            "*"
        } else {
            "◆"
        };
        field(
            buf,
            row(stripe, stripe.height / 2),
            x,
            1,
            marker,
            bold(t.source.badge().1),
        );
    }
}

pub(crate) fn demo(snap: &mut Snapshot, widget: &Widget) {
    let repos = release_repositories(&widget.release_repos);
    let releases = repos
        .iter()
        .enumerate()
        .map(|(i, repo)| ReleaseReading {
            repo: repo.clone(),
            tag: format!("sample-v1.{i}"),
            link: String::new(),
            published: 1_791_072_000 - (i as u64 * 7 + 2) * 86_400,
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
    fn kitty_registers_only_the_cadence_plot() {
        let snap = Snapshot {
            release_radar: Some(Arc::new(report())),
            ..Snapshot::default()
        };
        let data = BTreeMap::from([("releases".to_owned(), snap)]);
        assert_kitty_plot(test_scene(&data), render, Rect::new(67, 3, 29, 8));
    }

    #[test]
    fn npm_check_date_aligns_and_age_never_implies_publication() {
        let report = report();
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        let npm = Target::read(&report.repos[1], &report, &scene, false);
        let github = Target::read(&report.repos[0], &report, &scene, false);
        for width in 60..=66 {
            let area = Rect::new(0, 0, width, 3);
            let mut buf = Buffer::empty(area);
            columns(&mut buf, row(area, 0), true);
            wide_row(&mut buf, row(area, 1), &npm, true);
            wide_row(&mut buf, row(area, 2), &github, true);
            let line = |y| -> String { (0..width).map(|x| buf[(x, y)].symbol()).collect() };
            let date = line(0).find("DATE UTC").unwrap();
            assert_eq!(line(1).find("chk 10-03"), Some(date));
            if width >= 66 {
                assert!(line(0).ends_with("AGE"));
                assert!(line(1).ends_with("chk"));
                assert!(line(2).ends_with("31d"));
            }
        }
    }

    #[test]
    fn timeline_beacons_are_repeatable_and_npm_uses_check_time() {
        let report = report();
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        let targets: Vec<_> = report
            .repos
            .iter()
            .map(|r| Target::read(r, &report, &scene, false))
            .collect();
        assert_eq!(targets[1].age, 60);
        assert_eq!(position(targets[0].age), position(WINDOW));
        let mut pix = fb::PixelFb::default();
        pix.resize_clear(320, 160);
        draw_timeline(&mut pix, &targets);
        let frame = pix.rgba.clone();
        let core = color_rgb(theme::pal().text);
        for (i, t) in targets.iter().enumerate() {
            let x = (319.0 * position(t.age)).round() as usize;
            let at = ((40 * i + 20) * pix.w + x) * 4;
            assert_eq!(
                frame[at..at + 3] == core && frame[at + 3] == 255,
                t.tag.is_some()
            );
        }
        draw_timeline(&mut pix, &targets);
        assert_eq!(frame, pix.rgba);
    }

    #[test]
    fn ascii_ledger_and_cadence_fit_tiny_and_wide_rects() {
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
                    "30D RELEASE CADENCE",
                    "-30d",
                    "NOW",
                    "<",
                ] {
                    assert!(text.contains(label), "{w}x{h} missing {label}");
                }
            }
        }
    }
}
