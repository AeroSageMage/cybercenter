//! Public version tags, not downloads, update recommendations or security details.
use crate::{
    config::{Widget, npm_release_name, pypi_release_name, release_repositories},
    model::{ReleaseRadar, ReleaseReading, Snapshot},
    scenes::SceneState,
    theme::{AMBER, MINT, MUTED, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use sgp4::chrono::DateTime;
use std::sync::Arc;

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    if area.is_empty() {
        return;
    }
    let snap = state.snapshots.get("releases");
    let Some(report) = snap.and_then(|s| s.release_radar.as_deref()) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for GitHub releases");
        write(buf, row(area, 0), note, fg(MUTED));
        return;
    };
    let all_cached = snap.is_some_and(|s| s.error.is_some());
    let includes_npm = report
        .repos
        .iter()
        .any(|repo| npm_release_name(repo).is_some());
    let includes_pypi = report
        .repos
        .iter()
        .any(|repo| pypi_release_name(repo).is_some());
    let includes_registry = includes_npm || includes_pypi;
    let label = if state.demo {
        "DEMO / STABLE RELEASES"
    } else if all_cached {
        if includes_registry {
            "REGISTRIES / CACHED TAGS"
        } else {
            "GITHUB / CACHED RELEASES"
        }
    } else if includes_registry {
        "REGISTRIES / PUBLISHED TAGS"
    } else {
        "GITHUB / STABLE RELEASES"
    };
    write(
        buf,
        row(area, 0),
        label,
        bold(if all_cached { AMBER } else { MINT }),
    );
    let wide = area.width >= 60;
    let roomy = area.height >= 9;
    let stride = if roomy && !wide { 2 } else { 1 };
    if roomy && wide {
        write(
            buf,
            row(area, 1),
            if includes_npm {
                "TARGET                 TAG                     DATE UTC"
            } else {
                "REPOSITORY             TAG                     PUBLISHED UTC"
            },
            fg(MUTED),
        );
    }
    let first = if roomy && wide { 2 } else { 1 };
    for (i, repo) in report.repos.iter().enumerate() {
        let y = first + stride * i as u16;
        if y >= area.height {
            break;
        }
        let line = row(area, y);
        let item = report.releases.iter().find(|r| r.repo == *repo);
        if wide {
            field(buf, line, 0, 22, repo, bold(TEXT));
            let Some(item) = item else {
                field(buf, line, 23, 19, "NO REPORT", fg(MUTED));
                continue;
            };
            let cached = old(item, state, all_cached);
            let style = if cached { bold(AMBER) } else { bold(MINT) };
            let date = if npm_release_name(repo).is_some() {
                DateTime::from_timestamp(item.checked as i64, 0)
                    .map_or_else(|| "--".into(), |d| format!("chk {}", d.format("%m-%d")))
            } else {
                DateTime::from_timestamp(item.published as i64, 0)
                    .map_or_else(|| "--".into(), |d| d.format("%Y-%m-%d").to_string())
            };
            let tag = if cached {
                format!("[OLD] {}", item.tag)
            } else {
                item.tag.clone()
            };
            field(buf, line, 23, 23, &tag, style);
            field(buf, line, 47, 12, &date, fg(TEXT));
        } else if stride == 2 {
            write(buf, line, repo, bold(TEXT));
            let text = item.map_or_else(
                || "NO REPORT".into(),
                |r| {
                    let date = if npm_release_name(repo).is_some() {
                        "latest tag".into()
                    } else {
                        DateTime::from_timestamp(r.published as i64, 0)
                            .map_or_else(|| "--".into(), |d| d.format("%Y-%m-%d").to_string())
                    };
                    let flag = if old(r, state, all_cached) {
                        "[OLD] "
                    } else {
                        ""
                    };
                    format!("{flag}{} {date}", r.tag)
                },
            );
            field(buf, row(area, y + 1), 1, area.width - 1, &text, fg(MUTED));
        } else {
            let at = area.width / 2;
            field(buf, line, 0, at, repo, bold(TEXT));
            let tag = item.map_or_else(
                || "NO REPORT".into(),
                |r| {
                    if old(r, state, all_cached) {
                        format!("[OLD] {}", r.tag)
                    } else {
                        r.tag.clone()
                    }
                },
            );
            field(buf, line, at, area.width - at, &tag, fg(MINT));
        }
    }
    if area.height > first + stride * report.repos.len() as u16 {
        write(
            buf,
            row(area, area.height - 1),
            if state.demo {
                "Simulated releases"
            } else if includes_npm && includes_pypi {
                "npm: tag / PyPI: upload   X Links"
            } else if includes_npm {
                "npm: latest tag  |  X  Source links"
            } else if includes_pypi {
                "PyPI: recent upload  |  X Links"
            } else {
                "X  Official release links"
            },
            fg(MUTED),
        );
    }
}

fn old(item: &ReleaseReading, state: &SceneState, failed: bool) -> bool {
    item.cached || failed || (!state.demo && state.clock.saturating_sub(item.checked) > 3 * 3600)
}

fn field(buf: &mut Buffer, line: Rect, offset: u16, width: u16, s: &str, style: Style) {
    if offset < line.width {
        write(
            buf,
            Rect::new(
                line.x + offset,
                line.y,
                width.min(line.width - offset),
                line.height,
            ),
            s,
            style,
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
            published: 1_791_072_000 - i as u64 * 86_400,
            checked: 1_791_072_000,
            cached: false,
        })
        .collect();
    snap.lines.push("Simulated public release tags".into());
    snap.release_radar = Some(Arc::new(ReleaseRadar { repos, releases }));
}
