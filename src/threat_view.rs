//! Network threats tactical wall with aspect-locked ingress flow arcs
//! targeting the host observer position, plus SANS ISC and Feodo C2 intel.
use crate::{
    maps::ThreatFlow,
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
    theater_header(buf, row(r, 0), state.observer.0);
    let body = Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(1));
    if body.is_empty() {
        return;
    }
    let side_w = side_width(body.width);
    let map_box = Rect::new(
        body.x,
        body.y,
        body.width.saturating_sub(side_w + 1),
        body.height,
    );
    let flows =
        crate::maps::threat_attack_map(buf, map_box, s, state.observer, state.tick, state.ascii);
    let side_x = map_box.right().saturating_add(1).min(body.right());
    let side = Rect::new(
        side_x,
        body.y,
        side_w.min(body.right().saturating_sub(side_x)),
        body.height,
    );
    telemetry_panel(buf, side, &flows, state.ascii);
}

fn theater_header(buf: &mut Buffer, head: Rect, host: &str) {
    theme::fill(buf, head, BAR);
    let title = format!(
        " GLOBAL THREAT FLOWS  /  INGRESS TO {}",
        host.to_uppercase()
    );
    let show_label = head.width >= 68;
    let left_w = if show_label {
        head.width.saturating_sub(24)
    } else {
        head.width
    };
    theme::ellipsize(
        buf,
        Rect {
            width: left_w,
            ..head
        },
        &title,
        bold(CORAL),
    );
    if show_label {
        theme::right(buf, head, "LIVE PACKET TELEMETRY ", fg(MUTED));
    }
}

fn side_width(width: u16) -> u16 {
    if width >= 110 {
        42
    } else if width >= 96 {
        32
    } else {
        18
    }
}

fn telemetry_panel(buf: &mut Buffer, side: Rect, flows: &[ThreatFlow], ascii: bool) {
    if side.is_empty() {
        return;
    }
    let capture = side.width >= 34 && side.height >= 11 && !flows.is_empty();
    let table_h = if capture {
        side.height.saturating_sub(3)
    } else {
        side.height
    };
    flow_table(
        buf,
        Rect::new(side.x, side.y, side.width, table_h),
        flows,
        ascii,
    );
    if capture {
        packet_capture(
            buf,
            Rect::new(side.x, side.bottom().saturating_sub(3), side.width, 3),
            flows,
            ascii,
        );
    }
}

fn flow_table(buf: &mut Buffer, side: Rect, flows: &[ThreatFlow], ascii: bool) {
    if side.is_empty() {
        return;
    }
    let wide = side.width >= 30;
    flow_header(buf, row(side, 0), wide);
    for (i, flow) in flows
        .iter()
        .take(side.height.saturating_sub(1) as usize)
        .enumerate()
    {
        let line = row(side, 1 + i as u16);
        if wide {
            wide_flow_row(buf, line, flow, ascii);
        } else {
            compact_flow_row(buf, line, flow);
        }
    }
}

fn flow_header(buf: &mut Buffer, line: Rect, wide: bool) {
    if !wide {
        write(buf, line, "CC   IPS  ST", fg(MUTED));
        return;
    }
    for (x, name, w) in [
        (0, "CC", 3),
        (4, "IPS", 5),
        (10, "PROTO", 8),
        (19, "STATE", 7),
        (27, "FLOW", 5),
    ] {
        write(buf, table_cell(line, x, w), name, fg(MUTED));
    }
}

fn table_cell(line: Rect, x: u16, width: u16) -> Rect {
    Rect::new(
        line.x.saturating_add(x),
        line.y,
        width.min(line.width.saturating_sub(x)),
        1,
    )
}

fn wide_flow_row(buf: &mut Buffer, line: Rect, flow: &ThreatFlow, ascii: bool) {
    let color = state_color(flow.status);
    theme::ellipsize(buf, table_cell(line, 0, 3), &flow.code, fg(TEXT));
    theme::right(
        buf,
        table_cell(line, 4, 5),
        &compact_count(flow.count),
        fg(TEXT),
    );
    theme::ellipsize(buf, table_cell(line, 10, 8), flow.proto, fg(TEXT));
    write(buf, table_cell(line, 19, 7), flow.status, bold(color));
    bar(
        buf,
        Rect::new(
            line.x.saturating_add(27),
            line.y,
            line.width.saturating_sub(27),
            1,
        ),
        flow.phase,
        color,
        ascii,
    );
}

fn compact_flow_row(buf: &mut Buffer, line: Rect, flow: &ThreatFlow) {
    let short = &flow.status[..flow.status.len().min(3)];
    write(
        buf,
        line,
        &format!("{:<3} {:>5} {short}", flow.code, compact_count(flow.count)),
        fg(state_color(flow.status)),
    );
}

fn compact_count(n: usize) -> String {
    if n >= 10_000_000 {
        format!("{}M", n / 1_000_000)
    } else if n >= 100_000 {
        format!("{}k", n / 1_000)
    } else {
        n.to_string()
    }
}

fn state_color(status: &str) -> Color {
    match status {
        "DROP!" => CORAL,
        "INSPECT" => AMBER,
        "TRANSIT" => TEAL,
        _ => MINT,
    }
}

fn packet_capture(buf: &mut Buffer, r: Rect, flows: &[ThreatFlow], ascii: bool) {
    if r.is_empty() {
        return;
    }
    let Some(flow) = inspected_flow(flows) else {
        return;
    };
    let ip = capture_text(&flow.src_ip, ascii);
    let vector = capture_text(&flow.vector, ascii);
    let asn = if flow.asn == 0 {
        "AS-".into()
    } else {
        format!("AS{}", flow.asn)
    };
    let tag = if ascii { "PCAP" } else { "PCAP ▸" };
    let first = format!("{tag} {ip} {asn}");
    let second = format!(
        "{} {} {}B",
        destination_label(flow.proto),
        flow_flags(flow),
        flow.pkt_bytes
    );
    let sensors = format!("{} SENSORS", flow.sensors);
    let line2 = row(r, 2);
    let vec_w = line2.width.saturating_sub(sensors.len() as u16 + 1);
    write(buf, row(r, 0), &first, bold(MINT));
    write(buf, row(r, 1), &second, fg(state_color(flow.status)));
    write(
        buf,
        Rect {
            width: vec_w,
            ..line2
        },
        &vector,
        fg(TEXT),
    );
    theme::right(buf, line2, &sensors, fg(MUTED));
}

fn inspected_flow(flows: &[ThreatFlow]) -> Option<&ThreatFlow> {
    if let Some(flow) = flows
        .iter()
        .find(|flow| flow.status == "DROP!" && flow.phase >= 1.0)
    {
        return Some(flow);
    }
    flows.iter().max_by(|a, b| a.phase.total_cmp(&b.phase))
}

fn capture_text(text: &str, ascii: bool) -> String {
    if ascii {
        text.chars()
            .map(|ch| if ch.is_ascii() { ch } else { '?' })
            .collect()
    } else {
        text.into()
    }
}

fn destination_label(proto: &str) -> String {
    let Some((l4, port)) = proto.split_once('/') else {
        return proto.into();
    };
    if port.bytes().all(|b| b.is_ascii_digit()) {
        format!("{port}/{l4}")
    } else {
        format!("*/{l4}")
    }
}

fn flow_flags(flow: &ThreatFlow) -> &'static str {
    if flow.proto.starts_with("UDP/") {
        udp_flags(flow.status)
    } else {
        tcp_flags(flow.status)
    }
}

fn tcp_flags(status: &str) -> &'static str {
    match status {
        "DROP!" => "[RST,DROP]",
        "INSPECT" => "[PSH,ACK]",
        "TRANSIT" => "[SYN,ACK]",
        _ => "[SYN]",
    }
}

fn udp_flags(status: &str) -> &'static str {
    match status {
        "DROP!" => "[UDP,DROP]",
        "INSPECT" => "[UDP,DPI]",
        "TRANSIT" => "[UDP,TX]",
        _ => "[DGRAM]",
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

#[cfg(test)]
mod tests {
    use super::*;

    fn text(buf: &Buffer) -> String {
        buf.content
            .chunks(buf.area.width.max(1) as usize)
            .map(|line| line.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn flow(status: &'static str, phase: f64, proto: &'static str) -> ThreatFlow {
        ThreatFlow {
            code: "RU".into(),
            count: 14,
            phase,
            status,
            proto,
            src_ip: "203.0.113.7".into(),
            vector: "ms17-010-exploit".into(),
            asn: 12389,
            sensors: 5,
            pkt_bytes: 1024,
        }
    }

    #[test]
    fn header_reserves_live_label_space_on_narrow_and_wide_layouts() {
        for width in [68, 80, 110] {
            let mut buf = Buffer::empty(Rect::new(0, 0, width, 1));
            theater_header(&mut buf, Rect::new(0, 0, width, 1), "Denver");
            let row_text = text(&buf);
            assert!(row_text.contains("LIVE PACKET TELEMETRY"));
            assert_eq!(buf[(width - 24, 0)].symbol(), " ");
            assert_eq!(buf[(width - 23, 0)].symbol(), " ");
        }
        let mut wide = Buffer::empty(Rect::new(0, 0, 160, 1));
        theater_header(&mut wide, Rect::new(0, 0, 160, 1), "Denver");
        assert!(text(&wide).contains(" GLOBAL THREAT FLOWS  /  INGRESS TO DENVER"));
        let mut narrow = Buffer::empty(Rect::new(0, 0, 67, 1));
        theater_header(&mut narrow, Rect::new(0, 0, 67, 1), "Denver");
        assert!(!text(&narrow).contains("LIVE PACKET TELEMETRY"));
    }

    #[test]
    fn telemetry_table_uses_network_columns_and_state_colors() {
        assert_eq!(side_width(110), 42);
        assert_eq!(side_width(96), 32);
        assert_eq!(side_width(95), 18);
        let flows = [
            flow("SYN", 0.1, "TCP/445"),
            flow("TRANSIT", 0.4, "TCP/22"),
            flow("INSPECT", 0.7, "UDP/500"),
            flow("DROP!", 1.0, "TCP/443"),
        ];
        let mut buf = Buffer::empty(Rect::new(0, 0, 42, 6));
        flow_table(&mut buf, Rect::new(0, 0, 42, 6), &flows, true);
        let shown = text(&buf);
        for heading in ["CC", "IPS", "PROTO", "STATE", "FLOW"] {
            assert!(shown.contains(heading));
        }
        for (y, color) in [(1, MINT), (2, TEAL), (3, AMBER), (4, CORAL)] {
            assert_eq!(buf[(19, y)].fg, color);
        }
    }

    #[test]
    fn packet_capture_shows_real_flow_fields_and_stays_ascii() {
        let mut arriving = flow("INSPECT", 0.8, "TCP/445");
        arriving.src_ip = "198.51.100.24".into();
        arriving.asn = 24940;
        arriving.sensors = 8;
        let flows = [flow("SYN", 0.1, "TCP/22"), arriving];
        let mut buf = Buffer::empty(Rect::new(0, 0, 42, 12));
        telemetry_panel(&mut buf, Rect::new(0, 0, 42, 12), &flows, true);
        let shown = text(&buf);
        assert!(shown.contains("PCAP 198.51.100.24 AS24940"));
        assert!(shown.contains("445/TCP [PSH,ACK] 1024B"));
        assert!(shown.contains("ms17-010-exploit"));
        assert!(shown.contains("8 SENSORS"));
        assert!(shown.is_ascii());
        assert!(capture_text("målware-download", true).is_ascii());
    }

    #[test]
    fn packet_flags_follow_transport_and_flow_state() {
        for (status, expected) in [
            ("SYN", "[SYN]"),
            ("TRANSIT", "[SYN,ACK]"),
            ("INSPECT", "[PSH,ACK]"),
            ("DROP!", "[RST,DROP]"),
        ] {
            assert_eq!(flow_flags(&flow(status, 0.5, "TCP/443")), expected);
        }
        for (status, expected) in [
            ("SYN", "[DGRAM]"),
            ("TRANSIT", "[UDP,TX]"),
            ("INSPECT", "[UDP,DPI]"),
            ("DROP!", "[UDP,DROP]"),
        ] {
            assert_eq!(flow_flags(&flow(status, 0.5, "UDP/53")), expected);
        }
    }

    #[test]
    fn view_strings_stay_operational() {
        let lower = include_str!("threat_view.rs").to_ascii_lowercase();
        let retired = [
            concat!("ball", "istic"),
            concat!("apo", "gee"),
            concat!("term", "inal"),
            concat!("imp", "act!"),
            concat!("bo", "ost"),
            concat!("war", "head"),
            concat!("ic", "bm"),
        ];
        for word in retired {
            assert!(!lower.contains(word), "retired term present: {word}");
        }
    }
}
