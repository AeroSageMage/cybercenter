//! Network threats tactical wall with aspect-locked ICBM ballistic attack map
//! targeting the host observer position, plus SANS ISC and Feodo C2 intel.
use crate::{
    maps::ThreatTrajectory,
    model::{Indicators, ReportedSource, ThreatReport},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

pub(crate) fn render(buf: &mut Buffer, r: Rect, report: &ThreatReport, state: &SceneState) {
    if r.is_empty() {
        return;
    }
    summary_strip(buf, r, report, state.observer);
    let gap = if r.height >= 13 { 3 } else { 2 };
    let area = Rect::new(r.x, r.y + gap, r.width, r.height.saturating_sub(gap));
    if area.is_empty() {
        return;
    }
    if r.width >= 96 && area.height >= 20 && has_countries(report) {
        fullscreen_layout(buf, area, report, state);
    } else {
        compact_layout(buf, area, report, state);
    }
}

fn has_countries(report: &ThreatReport) -> bool {
    report
        .indicators
        .as_ref()
        .is_some_and(|s| !s.countries.is_empty())
}

fn summary_strip(buf: &mut Buffer, r: Rect, report: &ThreatReport, observer: (&str, f64, f64)) {
    let total = report
        .sources
        .as_ref()
        .map(|rows| rows.iter().map(|s| u128::from(s.reports)).sum::<u128>());
    let host = format!("{} ({:+.1}°, {:+.1}°)", observer.0, observer.1, observer.2);
    let wide = r.width >= 96;
    let cols = if wide { 4 } else { 3 };
    let cells = [
        (
            "SOURCES",
            report.sources.as_ref().map(|s| s.len().to_string()),
            TEXT,
        ),
        ("REPORTS", total.map(grouped), AMBER),
        (
            "ACTIVE IPS",
            report
                .indicators
                .as_ref()
                .map(|s| grouped(s.online as u128)),
            CORAL,
        ),
        ("HOST TARGET", Some(host), MINT),
    ];
    for (i, (name, value, color)) in cells.iter().take(cols).enumerate() {
        let x = r.width as usize * i / cols;
        let end = r.width as usize * (i + 1) / cols;
        let cell = Rect::new(r.x + x as u16, r.y, (end - x) as u16, r.height.min(2));
        theme::fill(buf, cell, BAR);
        write(buf, row(cell, 0), name, fg(MUTED));
        theme::ellipsize(
            buf,
            row(cell, 1),
            value.as_deref().unwrap_or("—"),
            bold(*color),
        );
    }
}

fn fullscreen_layout(buf: &mut Buffer, area: Rect, report: &ThreatReport, state: &SceneState) {
    let Some(ind) = report.indicators.as_ref() else {
        leaderboard(buf, area, report.sources.as_deref(), state.ascii);
        return;
    };
    let src_rows = report.sources.as_ref().map_or(0, Vec::len);
    let fam_rows = ind.families.len() * 2 + 1;
    let bot_need = (src_rows.max(fam_rows) + 2).clamp(7, 12) as u16;
    let map_h = area.height.saturating_sub(bot_need + 1).clamp(12, 32);
    let top = Rect::new(area.x, area.y, area.width, map_h);
    attack_theater(buf, top, ind, state);
    let bot_y = area.y + map_h + 1;
    let bot_h = area.bottom().saturating_sub(bot_y);
    if bot_h < 3 {
        return;
    }
    let bottom = Rect::new(area.x, bot_y, area.width, bot_h);
    let left_w = (u32::from(bottom.width) * 58 / 100) as u16;
    leaderboard(
        buf,
        Rect {
            width: left_w,
            ..bottom
        },
        report.sources.as_deref(),
        state.ascii,
    );
    families(
        buf,
        Rect::new(
            bottom.x + left_w + 2,
            bottom.y,
            bottom.width.saturating_sub(left_w + 2),
            bottom.height,
        ),
        report.indicators.as_ref(),
        state.ascii,
    );
}

fn compact_layout(buf: &mut Buffer, area: Rect, report: &ThreatReport, state: &SceneState) {
    let geo = report
        .indicators
        .as_ref()
        .filter(|s| !s.countries.is_empty() && area.height >= 13 && area.width >= 54);
    let area = if let Some(s) = geo {
        let h = (area.height / 2).min(19);
        let map = Rect::new(area.x, area.bottom() - h, area.width, h);
        attack_theater(buf, map, s, state);
        Rect {
            height: area.height - h,
            ..area
        }
    } else {
        area
    };
    if area.width >= 72 {
        let w = (u32::from(area.width) * 61 / 100) as u16;
        leaderboard(
            buf,
            Rect { width: w, ..area },
            report.sources.as_deref(),
            state.ascii,
        );
        families(
            buf,
            Rect::new(area.x + w + 2, area.y, area.width - w - 2, area.height),
            report.indicators.as_ref(),
            state.ascii,
        );
    } else {
        let bottom = if area.height >= 8 {
            (area.height / 3).clamp(4, 9)
        } else {
            0
        };
        leaderboard(
            buf,
            Rect {
                height: area.height - bottom,
                ..area
            },
            report.sources.as_deref(),
            state.ascii,
        );
        if bottom > 0 {
            families(
                buf,
                Rect::new(area.x, area.bottom() - bottom, area.width, bottom),
                report.indicators.as_ref(),
                state.ascii,
            );
        }
    }
}

fn attack_theater(buf: &mut Buffer, r: Rect, s: &Indicators, state: &SceneState) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    let title = format!(
        " GLOBAL THREAT VECTORS  /  INCOMING TO {}",
        state.observer.0.to_uppercase()
    );
    theme::ellipsize(buf, head, &title, bold(CORAL));
    if r.width >= 56 {
        theme::right(buf, head, "BALLISTIC INTERCEPT VIEW ", fg(MUTED));
    }
    let body = Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(1));
    if body.is_empty() {
        return;
    }
    let side_w = if body.width >= 96 { 32 } else { 18 };
    let map_box = Rect::new(
        body.x,
        body.y,
        body.width.saturating_sub(side_w + 1),
        body.height,
    );
    let tracks = crate::maps::threat_attack_map(
        buf,
        map_box,
        &s.countries,
        state.observer,
        state.tick,
        state.ascii,
    );
    let side_x = map_box.right().saturating_add(1).min(body.right());
    let side = Rect::new(
        side_x,
        body.y,
        side_w.min(body.right().saturating_sub(side_x)),
        body.height,
    );
    trajectory_table(buf, side, &tracks, state.ascii);
}

fn trajectory_table(buf: &mut Buffer, side: Rect, tracks: &[ThreatTrajectory], ascii: bool) {
    if side.is_empty() {
        return;
    }
    let wide = side.width >= 28;
    let heading = if wide {
        "ORIGIN  HITS  PHASE     PROG"
    } else {
        "ORIGIN  HITS  ST"
    };
    write(buf, row(side, 0), heading, fg(MUTED));
    for (i, tr) in tracks
        .iter()
        .take(side.height.saturating_sub(1) as usize)
        .enumerate()
    {
        let line = row(side, 1 + i as u16);
        let color = if tr.status == "IMPACT!" {
            CORAL
        } else if tr.status == "TERMINAL" {
            AMBER
        } else {
            TEAL
        };
        if wide {
            let text = format!("{:<6} {:>5}  {:<8}", tr.code, tr.count, tr.status);
            write(buf, line, &text, fg(TEXT));
            write(
                buf,
                Rect::new(line.x + 14, line.y, 8.min(line.width.saturating_sub(14)), 1),
                tr.status,
                bold(color),
            );
            let bar_r = Rect::new(line.x + 23, line.y, line.width.saturating_sub(23), 1);
            bar(buf, bar_r, tr.phase, color, ascii);
        } else {
            let short = &tr.status[..tr.status.len().min(3)];
            write(
                buf,
                line,
                &format!("{:<6} {:>5}  {short}", tr.code, tr.count),
                fg(color),
            );
        }
    }
}

fn grouped(n: u128) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn bar(buf: &mut Buffer, r: Rect, ratio: f64, ink: Color, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let n = (f64::from(r.width) * ratio.clamp(0.0, 1.0)).round() as u16;
    for x in 0..r.width {
        let (symbol, col) = if x < n {
            (if ascii { '#' } else { '━' }, ink)
        } else {
            (if ascii { '.' } else { '·' }, EDGE)
        };
        buf[(r.x + x, r.y)].set_char(symbol).set_fg(col);
    }
}

fn leaderboard(buf: &mut Buffer, r: Rect, rows: Option<&[ReportedSource]>, ascii: bool) {
    write(buf, row(r, 0), "SANS ISC  /  REPORT VOLUME", bold(AMBER));
    let Some(rows) = rows else {
        write(buf, row(r, 1), "Feed unavailable", fg(MUTED));
        return;
    };
    if rows.is_empty() {
        write(buf, row(r, 1), "No reported sources", fg(MUTED));
        return;
    }
    let max = rows.iter().map(|s| s.reports).max().unwrap_or(0).max(1);
    for (i, s) in rows
        .iter()
        .take(r.height.saturating_sub(1) as usize)
        .enumerate()
    {
        let line = row(r, i as u16 + 1);
        let value = grouped(u128::from(s.reports));
        let label = format!("{:02}  {}", i + 1, s.address);
        let right = (value.len() as u16).min(line.width);
        let left = (line.width.saturating_sub(right + 2)).min(21);
        theme::ellipsize(
            buf,
            Rect {
                width: left,
                ..line
            },
            &label,
            fg(if i == 0 { MINT } else { TEXT }),
        );
        let cells = Rect::new(
            line.x + left + 1,
            line.y,
            line.width.saturating_sub(left + right + 2),
            1,
        );
        bar(buf, cells, s.reports as f64 / max as f64, AMBER, ascii);
        theme::right(buf, line, &value, bold(TEXT));
    }
}

fn families(buf: &mut Buffer, r: Rect, s: Option<&Indicators>, ascii: bool) {
    let title = if s.is_some_and(|i| !i.records.is_empty()) {
        "NETAPI  /  ATTACK VECTORS"
    } else {
        "THREAT  /  INDICATORS"
    };
    write(buf, row(r, 0), title, bold(CORAL));
    let Some(s) = s else {
        write(buf, row(r, 1), "Feed unavailable", fg(MUTED));
        return;
    };
    let count = format!(
        "{} IPs   {} countries",
        grouped(s.total as u128),
        s.countries.len()
    );
    write(buf, row(r, 1), &count, fg(TEXT));
    let mut items: Vec<_> = s.families.iter().collect();
    items.sort_by_key(|(k, n)| (std::cmp::Reverse(**n), *k));
    let stride = if r.height >= 10 { 2 } else { 1 };
    for (i, (name, &num)) in items.iter().enumerate().map(|(i, item)| (i, *item)) {
        let y = 2 + i as u16 * stride;
        let line = row(r, y);
        if line.is_empty() {
            break;
        }
        let val = num.to_string();
        let label = Rect {
            width: (line.width / 2).min(20),
            ..line
        };
        theme::ellipsize(buf, label, name, fg(TEXT));
        let end = line.right().saturating_sub(val.len() as u16 + 1);
        bar(
            buf,
            Rect::new(
                label.right() + 1,
                line.y,
                end.saturating_sub(label.right() + 1),
                1,
            ),
            num as f64 / s.total.max(1) as f64,
            TEAL,
            ascii,
        );
        theme::right(buf, line, &val, fg(TEXT));
    }
}
