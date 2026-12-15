//! Section 3: Flowing real-time IP analysis stream + periodic random deep-inspection dossier.
use super::atlas;
use crate::{
    model::{Indicators, ThreatIp},
    opsec::sim::mix64,
    scenes::SceneState,
    theme::{
        self, AMBER, BAR, BASE, CORAL, EDGE, MINT, MUTED, PANEL, TEAL, TEXT, bold, fg, right, row,
        write,
    },
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

const INSPECT_PERIOD: u64 = 135; // ~4.5s per random IP deep inspection @ 30fps
const LOCK_SWEEP_TICKS: u64 = 12; // ~0.4s scan-lock animation on new IP selection

pub(crate) fn render_analysis_section(
    buf: &mut Buffer,
    area: Rect,
    ind: &Indicators,
    inspect_salt: u64,
    state: &SceneState,
) {
    if area.width < 16 || area.height < 4 {
        return;
    }
    if ind.records.is_empty() {
        theme::fill(buf, area, PANEL);
        let s = super::sep(state.ascii);
        write(
            buf,
            row(area, 0),
            &format!(" IP ANALYSIS STREAM {s} AWAITING NETAPI RECORDS"),
            fg(MUTED),
        );
        return;
    }
    let (inspected_idx, sweep) = pick_inspected_ip(ind.records.len(), inspect_salt, state);
    if area.width >= 82 && area.height >= 8 {
        let log_w = (u32::from(area.width) * 57 / 100) as u16;
        let log_r = Rect::new(area.x, area.y, log_w, area.height);
        let sep_x = area.x + log_w;
        draw_divider(buf, sep_x, area.y, area.height, state.ascii);
        let ins_r = Rect::new(
            sep_x + 1,
            area.y,
            area.width.saturating_sub(log_w + 1),
            area.height,
        );
        draw_flowing_log(buf, log_r, &ind.records, inspected_idx, state);
        draw_inspector_panel(buf, ins_r, &ind.records[inspected_idx], sweep, state);
    } else if area.height >= 12 {
        let top_h = area.height / 2;
        let log_r = Rect::new(area.x, area.y, area.width, top_h);
        let ins_r = Rect::new(area.x, area.y + top_h, area.width, area.height - top_h);
        draw_flowing_log(buf, log_r, &ind.records, inspected_idx, state);
        draw_inspector_panel(buf, ins_r, &ind.records[inspected_idx], sweep, state);
    } else {
        draw_flowing_log(buf, area, &ind.records, inspected_idx, state);
    }
}

fn draw_divider(buf: &mut Buffer, x: u16, y0: u16, h: u16, ascii: bool) {
    let ch = if ascii { '|' } else { '│' };
    let st = fg(EDGE);
    for y in y0..y0.saturating_add(h) {
        buf[(x, y)].set_char(ch).set_style(st);
    }
}

fn pick_inspected_ip(len: usize, salt: u64, state: &SceneState) -> (usize, f32) {
    let epoch = state.tick / INSPECT_PERIOD;
    let entropy = crate::opsec::sim::session_entropy(state.demo);
    let h = mix64(
        state.seed
            ^ entropy
            ^ epoch.wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ salt.wrapping_mul(0x517c_c1b7_2722_0a95),
    );
    let idx = (h as usize) % len.max(1);
    let age = state.tick % INSPECT_PERIOD;
    let sweep = (age as f32 / LOCK_SWEEP_TICKS as f32).clamp(0.0, 1.0);
    (idx, sweep)
}

fn draw_flowing_log(
    buf: &mut Buffer,
    r: Rect,
    records: &[ThreatIp],
    inspected_idx: usize,
    state: &SceneState,
) {
    theme::fill(buf, r, PANEL);
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    let s = super::sep(state.ascii);
    write(
        buf,
        head,
        &format!(" IP ANALYSIS STREAM {s} LIVE FEED"),
        bold(TEAL),
    );
    if r.width >= 44 {
        right(buf, head, &format!("{} SAMPLES ", records.len()), fg(MUTED));
    }
    if r.height < 3 {
        return;
    }
    let cols_hdr = if r.width >= 62 {
        " CAT CC IP ADDRESS       ASN      THREAT VECTOR        SEN  ST"
    } else {
        " CAT CC IP ADDRESS      VECTOR"
    };
    write(buf, row(r, 1), cols_hdr, fg(MUTED));
    let rows_avail = r.height.saturating_sub(2) as usize;
    let step = (state.tick / 10) as usize;
    let n = records.len();
    for i in 0..rows_avail {
        let rec_idx = if i == 0 && rows_avail >= 4 {
            inspected_idx
        } else {
            (step + i) % n
        };
        let is_target = rec_idx == inspected_idx;
        draw_log_row(
            buf,
            row(r, 2 + i as u16),
            &records[rec_idx],
            is_target,
            state.ascii,
            state.reduced_color,
        );
    }
}

fn row_marker(is_target: bool, ascii: bool) -> char {
    if !is_target {
        ' '
    } else if ascii {
        '>'
    } else {
        '▸'
    }
}

fn row_status(rec: &ThreatIp, is_target: bool) -> &'static str {
    if is_target {
        "INSP"
    } else if rec.category == "A" || rec.category == "C" {
        "DROP"
    } else {
        "FLAG"
    }
}

fn target_row_style(is_target: bool, reduced: bool) -> ratatui::style::Style {
    if !is_target {
        return fg(TEXT);
    }
    let bg = if reduced { Color::DarkGray } else { BAR };
    let ink = if reduced { Color::White } else { MINT };
    bold(ink).bg(bg)
}

fn format_log_text(width: u16, mark: char, status: &str, rec: &ThreatIp) -> String {
    if width >= 62 {
        format!(
            "{mark} {:<1}  {:<2} {:<15} AS{:<6} {:<20} {:>2}S  {status}",
            rec.category,
            rec.country,
            rec.ip,
            rec.asn % 1_000_000,
            truncate(&rec.top_threat, 20),
            rec.sensors.min(99),
        )
    } else {
        format!(
            "{mark} {:<1} {:<2} {:<15} {}",
            rec.category, rec.country, rec.ip, rec.top_threat
        )
    }
}

fn draw_log_row(
    buf: &mut Buffer,
    line: Rect,
    rec: &ThreatIp,
    is_target: bool,
    ascii: bool,
    reduced: bool,
) {
    let sev = severity_color(&rec.category, reduced);
    if is_target {
        theme::fill(buf, line, if reduced { Color::DarkGray } else { BAR });
    }
    let text = format_log_text(
        line.width,
        row_marker(is_target, ascii),
        row_status(rec, is_target),
        rec,
    );
    super::clip_write(
        buf,
        line,
        &text,
        target_row_style(is_target, reduced),
        ascii,
    );
    if !is_target && line.width >= 6 {
        write(
            buf,
            Rect::new(line.x + 2, line.y, 1, 1),
            &rec.category,
            bold(sev),
        );
    }
}

fn draw_inspector_header(buf: &mut Buffer, head: Rect, rec: &ThreatIp, sweep: f32, ascii: bool) {
    theme::fill(buf, head, BAR);
    if sweep < 0.99 {
        draw_scan_lock_header(buf, head, rec, sweep, ascii);
        return;
    }
    let s = super::sep(ascii);
    write(
        buf,
        head,
        &format!(" IP DEEP INSPECTION {s} TARGET LOCK"),
        bold(AMBER),
    );
    if head.width >= 44 {
        right(buf, head, "[F] NEXT ", fg(MUTED));
    }
}

fn inspector_rows(
    rec: &ThreatIp,
    risk: u32,
    sev: Color,
    ascii: bool,
) -> [(&'static str, String, Color); 7] {
    let s = super::sep(ascii);
    let (country_name, region_label, lat, lon) = atlas::record_region_label(rec);
    let ns = if lat >= 0.0 { 'N' } else { 'S' };
    let ew = if lon >= 0.0 { 'E' } else { 'W' };
    let joiner = if ascii { " | " } else { " · " };
    let org = if rec.as_name.is_empty() {
        "Unattributed Autonomous System"
    } else {
        &rec.as_name
    };
    [
        ("GEO", format!("{} {s} {country_name}", rec.country), TEXT),
        (
            "REGION",
            format!("{region_label} ({:.1}{ns} {:.1}{ew})", lat.abs(), lon.abs()),
            TEAL,
        ),
        ("ASN", format!("AS{} {s} {org}", rec.asn), TEXT),
        (
            "VECTOR",
            format!(
                "{} (CAT {} {s} {} SENSORS)",
                rec.top_threat, rec.category, rec.sensors
            ),
            sev,
        ),
        ("TAGS", rec.threats.join(joiner), AMBER),
        (
            "WINDOW",
            format!(
                "FIRST {}  LAST {}",
                short_date(&rec.first_seen),
                short_date(&rec.last_seen)
            ),
            MUTED,
        ),
        (
            "VERDICT",
            verdict_text(rec, risk, ascii),
            if risk >= 75 { CORAL } else { MINT },
        ),
    ]
}

fn draw_inspector_panel(buf: &mut Buffer, r: Rect, rec: &ThreatIp, sweep: f32, state: &SceneState) {
    theme::fill(buf, r, PANEL);
    draw_inspector_header(buf, row(r, 0), rec, sweep, state.ascii);
    if r.height < 4 {
        return;
    }
    let risk = risk_score(rec);
    let sev = severity_color(&rec.category, state.reduced_color);
    draw_target_banner(buf, row(r, 1), rec, risk, sev, state.ascii);
    for (i, (label, val, col)) in inspector_rows(rec, risk, sev, state.ascii)
        .iter()
        .enumerate()
    {
        let y = 2 + i as u16;
        if y >= r.height {
            break;
        }
        draw_kv_row(buf, row(r, y), label, val, *col, state.ascii);
    }
}

fn draw_scan_lock_header(buf: &mut Buffer, head: Rect, rec: &ThreatIp, sweep: f32, ascii: bool) {
    let bars = (sweep * 8.0).round() as usize;
    let on = if ascii { '=' } else { '▓' };
    let off = if ascii { '.' } else { '░' };
    let mut gauge = String::with_capacity(8);
    for i in 0..8 {
        gauge.push(if i < bars { on } else { off });
    }
    let text = format!(" LOCKING {} [{gauge}]", rec.ip);
    super::clip_write(buf, head, &text, bold(MINT), ascii);
}

fn draw_target_banner(
    buf: &mut Buffer,
    line: Rect,
    rec: &ThreatIp,
    risk: u32,
    sev: Color,
    ascii: bool,
) {
    theme::fill(buf, line, BASE);
    let title = format!(" {} ", rec.ip);
    write(buf, line, &title, bold(sev).bg(BASE));
    if line.width < 32 {
        return;
    }
    let slots = if line.width >= 44 { 8usize } else { 4 };
    let fill = ((risk as usize) * slots / 100).min(slots);
    let on = if ascii { '#' } else { '█' };
    let off = if ascii { '.' } else { '░' };
    let mut bar = String::with_capacity(slots);
    for i in 0..slots {
        bar.push(if i < fill { on } else { off });
    }
    let tag = if risk >= 80 {
        "CRIT"
    } else if risk >= 55 {
        "HIGH"
    } else {
        "MED"
    };
    right(
        buf,
        line,
        &format!(" RISK {risk:>2}/100 {bar} {tag} "),
        bold(sev).bg(BASE),
    );
}

fn draw_kv_row(buf: &mut Buffer, line: Rect, label: &str, value: &str, color: Color, ascii: bool) {
    if line.width < 12 {
        return;
    }
    let key = format!(" {:<7} ", label);
    write(
        buf,
        Rect::new(line.x, line.y, 9.min(line.width), 1),
        &key,
        fg(MUTED),
    );
    let val_r = Rect::new(line.x + 9, line.y, line.width.saturating_sub(9), 1);
    super::clip_write(buf, val_r, value, fg(color), ascii);
}

fn risk_score(rec: &ThreatIp) -> u32 {
    let base: u32 = match rec.category.as_str() {
        "A" => 78,
        "C" => 66,
        "B" => 48,
        _ => 32,
    };
    let sensor_pts = rec.sensors.min(10) * 2;
    let vector_pts = (rec.threats.len().min(5) as u32) * 3;
    (base + sensor_pts + vector_pts).min(99)
}

fn verdict_text(rec: &ThreatIp, risk: u32, ascii: bool) -> String {
    let s = super::sep(ascii);
    if risk >= 82 {
        format!("CRITICAL EXPLOIT HOST {s} ACTIVE DROP RECOMMENDED")
    } else if rec.threats.len() >= 2 {
        format!("MULTI-VECTOR ATTACKER {s} MONITOR & RATE-LIMIT")
    } else if rec.sensors >= 3 {
        format!("DISTRIBUTED SCANNER {s} CORRELATED ACROSS SENSORS")
    } else {
        format!("COMPROMISED NODE {s} OBSERVED IN 48H SENSOR WINDOW")
    }
}

fn short_date(ts: &str) -> &str {
    if ts.len() >= 16 {
        &ts[..16]
    } else if ts.is_empty() {
        "unknown"
    } else {
        ts
    }
}

fn truncate(s: &str, max: usize) -> &str {
    if s.len() <= max {
        s
    } else {
        let mut end = max;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        &s[..end]
    }
}

fn severity_color(cat: &str, reduced: bool) -> Color {
    if reduced {
        return match cat {
            "A" | "C" => Color::LightRed,
            "B" => Color::Yellow,
            _ => Color::Cyan,
        };
    }
    match cat {
        "A" | "C" => CORAL,
        "B" => AMBER,
        _ => TEAL,
    }
}
