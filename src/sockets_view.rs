//! HOLOCORE v3 SOCKET MATRIX & FD SPINE:
//! 2.5D MDF telecommunications patch-bay with live NetAPI threat cross-join,
//! process FD spine pull-out cartridges, and radial port census.

use crate::{
    ext_ui::{
        self, ExtClick, ExtCtrl, draw_bezier_conduit, fill_rect_f, render_holo_pane, split_body,
    },
    focus::{self, FocusEntity},
    holo::{self, color_rgb, fb::PixelFb, stage25d},
    model::ExtPayload,
    palette::Palette,
    providers::sockets::{SocketFlow, SocketSnapshot},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::{
    collections::{BTreeMap, HashSet},
    f32::consts::{FRAC_PI_2, TAU},
};

const PILLS: [&str; 3] = [" PATCH BAY ", " FD SPINE ", " PORT MATRIX "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> SocketSnapshot {
    let mut snap = st
        .snapshots
        .get("sockets")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Sockets(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::sockets::demo_sockets);
    if let Some(threats) = st
        .snapshots
        .get("threats")
        .and_then(|s| s.threats.as_deref())
    {
        let mut bad: HashSet<String> = HashSet::new();
        if let Some(ind) = &threats.indicators {
            for r in &ind.records {
                bad.insert(r.ip.clone());
            }
        }
        if let Some(srcs) = &threats.sources {
            for src in srcs {
                bad.insert(src.address.clone());
            }
        }
        if !bad.is_empty() {
            snap.mark_threats(&bad);
        }
    }
    snap
}

pub(crate) fn item_count(st_snap: &dyn crate::model::SnapshotLookup) -> usize {
    st_snap
        .get("sockets")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Sockets(v) => Some(v.flows.len()),
            _ => None,
        })
        .unwrap_or(10)
        .max(1)
}

pub(crate) fn focus_for(
    snaps: &dyn crate::model::SnapshotLookup,
    c: ExtCtrl,
    tick: u64,
) -> Option<FocusEntity> {
    let snap = snaps
        .get("sockets")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Sockets(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::sockets::demo_sockets);
    let f = snap
        .flows
        .get(c.resolved_item(snap.flows.len(), tick, 90))?;
    if !f.remote_addr.is_empty() && f.remote_addr != "0.0.0.0" && f.remote_addr != "::" {
        Some(FocusEntity::Ip(f.remote_addr.clone()))
    } else {
        f.pid.map(FocusEntity::Pid)
    }
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 12)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.flows.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] /proc/net "
    } else {
        " [DEMO] MDF BAY "
    };
    ext_ui::draw_header(
        buf,
        r,
        " SOCKET MATRIX / FD SPINE",
        PILLS,
        c.view % 3,
        badge,
        if snap.threat_hits > 0 { CORAL } else { MINT },
    );
    draw_subbar(buf, r, &snap, sel, c);
    if r.height < 8 || r.width < 24 {
        return;
    }
    let (main_r, rail_r) = split_body(r);
    if st.ascii || st.reduced_color {
        render_ascii(buf, main_r, &snap, sel, c);
    } else {
        render_holo(buf, main_r, st, &snap, sel, c);
    }
    if let Some(rail) = rail_r {
        draw_rail(buf, rail, &snap, sel, c);
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &SocketSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let flow = snap.flows.get(sel);
    let sel_s = flow.map_or_else(
        || "NONE".into(),
        |f| format!("{} -> {}:{}", f.process, f.remote_addr, f.remote_port),
    );
    let txt = format!(
        " FLOWS {} | ESTAB {} | LISTEN {} | THREATS {} | {}",
        snap.flows.len(),
        snap.established_count,
        snap.listen_count,
        snap.threat_hits,
        sel_s
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if snap.threat_hits > 0 { CORAL } else { MINT }),
    );
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        let filt = if c.flag % 2 == 1 { "THREATS" } else { "ALL" };
        right(buf, row(r, 1), &format!(" {filt} / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &SocketSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 90);
    let sig = holo::sig_hash(&[
        436,
        u64::from(view),
        sel as u64,
        u64::from(c.flag),
        snap.flows.len() as u64,
        snap.threat_hits as u64,
        stage25d::anim_step(st.tick, 90),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        436,
        sig,
        pal,
        u64::from(view),
        |dst, p| draw_static_grid(dst, p, view),
        |fb, p| match view {
            0 => draw_patch_bay(fb, p, snap, sel, phase, c.flag % 2 == 1),
            1 => draw_fd_spine(fb, p, snap, sel, phase),
            _ => draw_port_matrix(fb, p, snap, sel, phase),
        },
    ) {
        overlay_labels(buf, r, snap, sel, view);
    } else {
        render_ascii(buf, r, snap, sel, c);
    }
}

fn draw_static_grid(fb: &mut PixelFb, pal: Palette, view: u8) {
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    if view == 0 {
        let lx = fb.w as f32 * 0.24;
        let rx = fb.w as f32 * 0.76;
        fb.line_aa(
            (lx, 18.0),
            (lx, fb.h as f32 - 18.0),
            edge,
            0.9,
            1.5,
            0.55,
            false,
        );
        fb.line_aa(
            (rx, 18.0),
            (rx, fb.h as f32 - 18.0),
            edge,
            0.9,
            1.5,
            0.55,
            false,
        );
        for k in 1..6 {
            let y = fb.h as f32 * k as f32 / 6.0;
            fb.line_aa((lx, y), (rx, y), grid, 0.5, 0.0, 0.25, false);
        }
    } else if view == 2 {
        let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.52);
        let rad = (fb.w.min(fb.h) as f32) * 0.40;
        for f in [0.35, 0.68, 1.0] {
            fb.ring_aa(cx, cy, rad * f, grid, 0.7, 0.0, 0.45, false);
        }
    }
}

fn unique_proc_keys(flows: &[SocketFlow]) -> Vec<String> {
    let mut procs = Vec::new();
    for f in flows {
        let key = format!("{}#{}", f.process, f.pid.unwrap_or(0));
        if !procs.contains(&key) {
            procs.push(key);
        }
    }
    procs
}

fn draw_proc_busbars(fb: &mut PixelFb, lx: f32, n_proc: usize, edge: [u8; 3], primary: [u8; 3]) {
    let bh = ((fb.h as f32 - 80.0) / n_proc as f32 * 0.65).clamp(12.0, 32.0);
    for i in 0..n_proc {
        let y = 34.0 + (fb.h as f32 - 68.0) * (i as f32 + 0.5) / n_proc as f32;
        fill_rect_f(
            fb,
            (lx - 118.0).max(12.0),
            y - bh * 0.5,
            106.0,
            bh,
            stage25d::scale_rgb(edge, 0.45),
            0.55,
        );
        fb.line_aa(
            (lx - 12.0, y - bh * 0.5),
            (lx - 12.0, y + bh * 0.5),
            primary,
            1.1,
            2.0,
            0.85,
            true,
        );
        fb.ring_aa(lx, y, 5.5, primary, 1.0, 2.0, 0.9, true);
    }
}

fn draw_patch_bay(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &SocketSnapshot,
    sel: usize,
    phase: f32,
    threat_only: bool,
) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let procs = unique_proc_keys(&snap.flows);
    let lx = fb.w as f32 * 0.24;
    let rx = fb.w as f32 * 0.76;
    let n_proc = procs.len().max(1);
    let n_flow = snap.flows.len().clamp(1, 14);
    draw_proc_busbars(fb, lx, n_proc, color_rgb(pal.edge), primary);
    for (i, flow) in snap.flows.iter().take(n_flow).enumerate() {
        if threat_only && !flow.threat_hit {
            continue;
        }
        let key = format!("{}#{}", flow.process, flow.pid.unwrap_or(0));
        let pi = procs.iter().position(|p| p == &key).unwrap_or(0);
        let ly = 34.0 + (fb.h as f32 - 68.0) * (pi as f32 + 0.5) / n_proc as f32;
        let ry = 30.0 + (fb.h as f32 - 60.0) * (i as f32 + 0.5) / n_flow as f32;
        let focused = is_flow_focused(flow, i == sel);
        let col = flow_color(flow, primary, secondary, warn, alert);
        let span = rx - lx;
        let speed = 1.0 + (flow.kbps / 500.0).min(2.5);
        let beads = jumper_beads(flow, focused);
        let alpha = if focused || flow.threat_hit {
            0.95
        } else {
            0.38
        };
        let hw = if focused || flow.threat_hit {
            1.65
        } else {
            0.78
        };
        draw_bezier_conduit(
            fb,
            (lx + 6.0, ly),
            (lx + span * 0.38, ly),
            (rx - span * 0.38, ry),
            (rx - 6.0, ry),
            col,
            text,
            phase * speed + i as f32 * 0.13,
            beads,
            hw,
            alpha,
        );
        draw_endpoint_jack(fb, rx, ry, col, focused, flow.threat_hit, phase);
    }
}

fn is_flow_focused(flow: &SocketFlow, is_sel: bool) -> bool {
    is_sel
        || focus::active_matches_ip(&flow.remote_addr)
        || flow.pid.is_some_and(focus::active_matches_pid)
}

fn jumper_beads(flow: &SocketFlow, focused: bool) -> usize {
    if flow.state == "LISTEN" {
        0
    } else if focused || flow.threat_hit {
        3
    } else {
        1
    }
}

fn draw_endpoint_jack(
    fb: &mut PixelFb,
    rx: f32,
    ry: f32,
    col: [u8; 3],
    focused: bool,
    threat: bool,
    phase: f32,
) {
    let r_ring = if focused { 6.5 } else { 4.2 };
    fb.ring_aa(rx, ry, r_ring, col, 1.0, 2.5, 0.9, true);
    fill_rect_f(
        fb,
        rx + 10.0,
        ry - 7.0,
        (fb.w as f32 - rx - 22.0).max(16.0),
        14.0,
        stage25d::scale_rgb(col, 0.25),
        0.5,
    );
    if threat {
        let pulse = 8.0 + (phase * TAU).sin().abs() * 10.0;
        fb.ring_aa(rx, ry, pulse, col, 1.1, 3.5, 0.85, true);
    }
}

fn flow_color(
    f: &SocketFlow,
    primary: [u8; 3],
    secondary: [u8; 3],
    warn: [u8; 3],
    alert: [u8; 3],
) -> [u8; 3] {
    if f.threat_hit {
        alert
    } else if f.state == "LISTEN" {
        secondary
    } else if f.state == "SYN_SENT" || f.state == "TIME_WAIT" {
        warn
    } else {
        primary
    }
}

fn draw_fd_spine(fb: &mut PixelFb, pal: Palette, snap: &SocketSnapshot, sel: usize, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let cy = fb.h as f32 * 0.5;
    let x0 = fb.w as f32 * 0.12;
    let x1 = fb.w as f32 * 0.88;
    stage25d::draw_conduit_pulse(fb, &[(x0, cy), (x1, cy)], primary, text, phase, 4, 1.6);
    stage25d::fill_hex_glass(fb, (x0, cy), 28.0, 0.0, primary, 0.28);
    stage25d::draw_hex_ring(fb, (x0, cy), 28.0, 0.0, primary, 1.2, 3.0, 0.95, true);
    let pid = snap.flows.get(sel).and_then(|f| f.pid).unwrap_or(9941);
    let list = snap.fds.get(&pid).or_else(|| snap.fds.values().next());
    let Some(fds) = list else {
        return;
    };
    let n = fds.len().clamp(1, 10);
    for (i, fd) in fds.iter().take(n).enumerate() {
        let frac = (i as f32 + 0.5) / n as f32;
        let cx = x0 + 52.0 + (x1 - x0 - 70.0) * frac;
        let dir = if i % 2 == 0 { -1.0 } else { 1.0 };
        let cy_box = cy + dir * (fb.h as f32 * 0.25);
        let col = match fd.kind {
            "SOCK" => primary,
            "PIPE" => secondary,
            "FILE" if fd.target.contains("REDACTED") => alert,
            "FILE" => warn,
            _ => color_rgb(pal.muted),
        };
        stage25d::draw_conduit_pulse(
            fb,
            &[(cx, cy), (cx, cy_box)],
            col,
            text,
            phase + frac,
            1,
            1.1,
        );
        fill_rect_f(
            fb,
            cx - 34.0,
            cy_box - 18.0,
            68.0,
            36.0,
            stage25d::scale_rgb(col, 0.28),
            0.72,
        );
        fb.line_aa(
            (cx - 34.0, cy_box - 18.0),
            (cx + 34.0, cy_box - 18.0),
            col,
            1.1,
            2.2,
            0.92,
            true,
        );
        fb.dot_glow(cx, cy, col, 2.2, 5.0, 0.9, true);
    }
}

fn draw_port_matrix(fb: &mut PixelFb, pal: Palette, snap: &SocketSnapshot, sel: usize, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.52);
    let rad = (fb.w.min(fb.h) as f32) * 0.40;
    stage25d::draw_sweep_wedge(fb, (cx, cy), rad, rad, phase * TAU, 0.55, primary, 0.35);
    let n = snap.flows.len().clamp(1, 16);
    for (i, f) in snap.flows.iter().take(n).enumerate() {
        let a = -FRAC_PI_2 + TAU * i as f32 / n as f32;
        let r_frac = if f.state == "LISTEN" {
            0.35
        } else if f.state == "ESTABLISHED" {
            0.68
        } else {
            0.94
        };
        let rr = rad * r_frac;
        let px = cx + rr * a.cos();
        let py = cy + rr * a.sin();
        let col = flow_color(f, primary, secondary, warn, alert);
        fb.line_aa(
            (cx, cy),
            (px, py),
            col,
            0.7,
            1.4,
            if i == sel { 0.85 } else { 0.25 },
            true,
        );
        let arc_span = (0.08 + (f.kbps / 1800.0).min(0.28)).min(TAU / n as f32 * 0.8);
        stage25d::draw_arc_band(
            fb,
            (cx, cy),
            rr - 7.0,
            rr + 7.0,
            a - arc_span * 0.5,
            a + arc_span * 0.5,
            col,
            0.65,
        );
        fb.dot_glow(
            px,
            py,
            col,
            if i == sel { 3.5 } else { 2.0 },
            7.0,
            0.95,
            true,
        );
    }
}

fn overlay_labels(buf: &mut Buffer, r: Rect, snap: &SocketSnapshot, sel: usize, view: u8) {
    if r.height < 6 || r.width < 36 {
        return;
    }
    if view == 0 {
        let n = snap.flows.len().clamp(1, 10);
        for (i, f) in snap.flows.iter().take(n).enumerate() {
            let y = r.y + 1 + ((i * usize::from(r.height.saturating_sub(2))) / n) as u16;
            let sty = if f.threat_hit {
                bold(CORAL)
            } else if i == sel {
                bold(MINT)
            } else {
                fg(TEAL)
            };
            let left_s = format!("{:<11}", f.process.chars().take(11).collect::<String>());
            write(buf, Rect::new(r.x + 2, y, 12, 1), &left_s, sty);
            let ep = format!("{}:{}", f.remote_addr, f.remote_port);
            let rx = r.x + (r.width * 77 / 100).min(r.width.saturating_sub(18));
            write(
                buf,
                Rect::new(rx, y, r.width.saturating_sub(rx - r.x), 1),
                &ep,
                sty,
            );
        }
    } else if view == 1
        && let Some(f) = snap.flows.get(sel)
    {
        let label = format!(
            " PID {:?} ({}) FD ARCHITECTURE ",
            f.pid.unwrap_or(0),
            f.process
        );
        write(
            buf,
            Rect::new(r.x + 2, r.y + 1, r.width.saturating_sub(4), 1),
            &label,
            bold(MINT),
        );
    }
}

fn rail_row_style(f: &SocketFlow, is_sel: bool) -> ratatui::style::Style {
    if f.threat_hit {
        bold(CORAL)
    } else if is_sel {
        theme::selected()
    } else {
        fg(TEAL)
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &SocketSnapshot, sel: usize, c: ExtCtrl) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " ACTIVE FLOWS & FD TABLE", bold(TEAL));
    write(
        buf,
        row(r, 1),
        " [W/S] Flow  [F] Threats  [T] Lock",
        fg(MUTED),
    );
    if let Some(f) = snap.flows.get(sel) {
        let hdr = format!(" > {} {} ({:.1}ms)", f.proto.tag(), f.state, f.rtt_ms);
        write(
            buf,
            row(r, 2),
            &hdr,
            bold(if f.threat_hit { CORAL } else { MINT }),
        );
    }
    let mut y = 4u16;
    for (i, f) in snap.flows.iter().take(12).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let alert_tag = if f.threat_hit { "!" } else { " " };
        let l1 = format!(
            "{mark}{alert_tag}{:<10} :{} -> :{}",
            &f.process[..f.process.len().min(10)],
            f.local_port,
            f.remote_port
        );
        let l2 = format!("   {} {:>5.0}KB/s {}", f.remote_addr, f.kbps, f.state);
        write(buf, row(r, y), &l1, rail_row_style(f, i == sel));
        write(
            buf,
            row(r, y + 1),
            &l2,
            fg(if c.pinned && i == sel { AMBER } else { MUTED }),
        );
        y += 2;
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &SocketSnapshot, sel: usize, _c: ExtCtrl) {
    let mut by_state: BTreeMap<&str, usize> = BTreeMap::new();
    for f in &snap.flows {
        *by_state.entry(f.state).or_insert(0) += 1;
    }
    write(
        buf,
        row(r, 0),
        " SOCKET MATRIX (ASCII FALLBACK)",
        bold(TEAL),
    );
    for (i, f) in snap
        .flows
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let tag = if f.threat_hit { "[THREAT]" } else { "        " };
        let line = format!(
            "{} {:<12} {:<5} {:<15}:{:<5} -> {:<15}:{:<5} {}",
            if i == sel { ">" } else { " " },
            f.process,
            f.proto.tag(),
            f.local_addr,
            f.local_port,
            f.remote_addr,
            f.remote_port,
            tag
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &line,
            fg(if f.threat_hit { CORAL } else { MINT }),
        );
    }
}
