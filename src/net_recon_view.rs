//! HOLOCORE v3 PATH PRISM, SPLIT-HORIZON DNS LATTICE & TLS/RDAP RECON BENCH:
//! Drag-orbit 3D optical range-gate latency tunnel with ECMP braids and loss fractures,
//! refracting twin-prism DNS comparator, and concentric TLS/RDAP certificate chamber.

use crate::{
    ext_ui::{
        self, ExtClick, ExtCtrl, draw_bezier_conduit, fill_rect_f, render_holo_pane, split_body,
    },
    focus::FocusEntity,
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::net_recon::{HopStat, NetReconReport},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" 3D PATH TUNNEL ", " DNS PRISM ", " TLS / RDAP "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn report_for(st: &SceneState) -> NetReconReport {
    st.snapshots
        .get("net_recon")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::NetRecon(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::net_recon::demo_net_recon)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("net_recon")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::NetRecon(v) => Some(v.hops.len()),
            _ => None,
        })
        .unwrap_or(8)
        .max(1)
}

pub(crate) fn focus_for(
    snaps: &dyn crate::model::SnapshotLookup,
    c: ExtCtrl,
    tick: u64,
) -> Option<FocusEntity> {
    let rep = snaps
        .get("net_recon")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::NetRecon(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::net_recon::demo_net_recon);
    if c.view % 3 == 1 {
        return Some(FocusEntity::Domain(rep.target));
    }
    let hop = rep.hops.get(c.resolved_item(rep.hops.len(), tick, 90))?;
    if hop.asn.starts_with("AS") {
        hop.asn[2..].parse::<u32>().ok().map(FocusEntity::Asn)
    } else {
        Some(FocusEntity::Domain(hop.host.clone()))
    }
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 12)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let rep = report_for(st);
    let sel = c.resolved_item(rep.hops.len(), st.tick, 90);
    let badge = if rep.live {
        " [LIVE] UDP/53 + L4 "
    } else {
        " [DEMO] PATH PRISM "
    };
    ext_ui::draw_header(
        buf,
        r,
        " PATH PRISM / DNS + TLS",
        PILLS,
        c.view % 3,
        badge,
        if rep.split_horizon { AMBER } else { MINT },
    );
    draw_subbar(buf, r, &rep, sel, c);
    if r.height < 8 || r.width < 24 {
        return;
    }
    let (main_r, rail_r) = split_body(r);
    if st.ascii || st.reduced_color {
        render_ascii(buf, main_r, &rep, sel);
    } else {
        render_holo(buf, main_r, st, &rep, sel, c);
    }
    if let Some(rail) = rail_r {
        draw_rail(buf, rail, &rep, sel);
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, rep: &NetReconReport, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let split = if rep.split_horizon {
        "SPLIT-HORIZON!"
    } else {
        "DNS COHERENT"
    };
    let hop_s = rep.hops.get(sel).map_or_else(
        || "-".into(),
        |h| {
            format!(
                "TTL{} {} p50={:.1}ms loss={:.1}%",
                h.ttl, h.host, h.p50_ms, h.loss_pct
            )
        },
    );
    let txt = format!(" TARGET {} | {} | {}", rep.target, split, hop_s);
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if rep.split_horizon { AMBER } else { MINT }),
    );
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" DRAG 3D / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    rep: &NetReconReport,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        437,
        u64::from(view),
        sel as u64,
        c.zoom as u64,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, 96),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        437,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_tunnel_3d(fb, p, st, rep, sel, phase, c),
            1 => draw_dns_prism(fb, p, rep, phase),
            _ => draw_tls_chamber(fb, p, rep, phase),
        },
    ) {
        overlay_text(buf, r, rep, sel, view);
    } else {
        render_ascii(buf, r, rep, sel);
    }
}

fn draw_tunnel_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    rep: &NetReconReport,
    sel: usize,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.44 + st.camera.yaw_off;
    let pitch = (0.28 + st.camera.pitch_off).clamp(-0.6, 1.15);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        5.5,
        Box3D::new(-1.6 / zoom, 1.6 / zoom, -1.1, 1.2, -2.6, 2.6),
        [24.0, 24.0, 24.0, 24.0],
        fb.w as f32,
        fb.h as f32,
    );
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let grid = color_rgb(pal.grid);
    let text = color_rgb(pal.text);
    // Floor guide rails along Z tunnel axis.
    for x in [-1.2, -0.6, 0.0, 0.6, 1.2] {
        let (a, _) = stage.pt((x, -0.9, -2.4));
        let (b, _) = stage.pt((x, -0.9, 2.4));
        fb.line_aa(a, b, grid, 0.65, 0.0, 0.42, false);
    }
    let n = rep.hops.len().max(1);
    let mut spine_pts = Vec::with_capacity(n);
    for (i, hop) in rep.hops.iter().enumerate() {
        let z = -2.2 + 4.4 * (i as f32 / (n - 1).max(1) as f32);
        let jitter = (hop.p95_ms - hop.p50_ms).max(1.0);
        let rad = (0.48 + (jitter / 60.0).min(0.55)).clamp(0.42, 1.05);
        let col = hop_color(hop, primary, warn, alert);
        draw_gate_hoop(fb, &stage, z, rad, col, i == sel, hop.loss_pct > 0.0, phase);
        let (center, _) = stage.pt((0.0, 0.0, z));
        spine_pts.push(center);
        if hop.ecmp_split && i + 1 < n {
            let zn = -2.2 + 4.4 * ((i + 1) as f32 / (n - 1).max(1) as f32);
            draw_ecmp_braid(fb, &stage, z, zn, secondary, text, phase);
        }
    }
    stage25d::draw_conduit_pulse(fb, &spine_pts, primary, text, phase * 1.4, 5, 1.4);
    // Destination origin monolith at z = +2.35
    stage25d::draw_glass_prism(
        fb,
        &stage,
        Box3D::new(-0.32, 0.32, -0.85, 0.85, 2.15, 2.55),
        primary,
        text,
        96,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_gate_hoop(
    fb: &mut PixelFb,
    stage: &StageBox25,
    z: f32,
    rad: f32,
    col: [u8; 3],
    selected: bool,
    has_loss: bool,
    phase: f32,
) {
    const SIDES: usize = 8;
    let mut pts = [(0.0f32, 0.0f32); SIDES];
    let mut dz_sum = 0.0f32;
    for (k, slot) in pts.iter_mut().enumerate() {
        let a = TAU * k as f32 / SIDES as f32 + std::f32::consts::FRAC_PI_8;
        let (xy, dz) = stage.pt((rad * a.cos(), rad * a.sin(), z));
        *slot = xy;
        dz_sum += dz;
    }
    let fade = stage.fade(dz_sum / SIDES as f32);
    let hw = if selected { 1.8 } else { 1.0 };
    let alpha = if selected { 0.96 } else { 0.68 * fade };
    for k in 0..SIDES {
        let a = pts[k];
        let b = pts[(k + 1) % SIDES];
        fb.line_aa(a, b, col, hw, hw * 2.2, alpha, true);
    }
    if has_loss {
        let (c, _) = stage.pt((0.0, 0.0, z));
        let idx = ((phase * 8.0) as usize) % SIDES;
        fb.line_aa(c, pts[idx], col, 1.4, 3.8, 0.95, true);
        fb.dot_glow(pts[idx].0, pts[idx].1, col, 2.6, 8.0, 0.95, true);
    }
}

fn draw_ecmp_braid(
    fb: &mut PixelFb,
    stage: &StageBox25,
    z0: f32,
    z1: f32,
    col: [u8; 3],
    core: [u8; 3],
    phase: f32,
) {
    for side in [-1.0f32, 1.0] {
        let (a, _) = stage.pt((0.0, 0.0, z0));
        let (m, _) = stage.pt((side * 0.85, side * 0.28, (z0 + z1) * 0.5));
        let (b, _) = stage.pt((0.0, 0.0, z1));
        stage25d::draw_conduit_pulse(fb, &[a, m, b], col, core, phase + side * 0.25, 2, 1.15);
    }
}

fn hop_color(h: &HopStat, primary: [u8; 3], warn: [u8; 3], alert: [u8; 3]) -> [u8; 3] {
    if h.loss_pct >= 2.0 {
        alert
    } else if h.loss_pct > 0.0 || h.p95_ms > 150.0 {
        warn
    } else {
        primary
    }
}

fn draw_dns_prism(fb: &mut PixelFb, pal: Palette, rep: &NetReconReport, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let (cx, cy) = (fb.w as f32 * 0.36, fb.h as f32 * 0.50);
    let sz = (fb.w.min(fb.h) as f32 * 0.22).clamp(32.0, 110.0);
    // Incident query laser entering prism from left.
    stage25d::draw_conduit_pulse(
        fb,
        &[(22.0, cy), (cx - sz * 0.45, cy)],
        text,
        primary,
        phase * 1.5,
        3,
        1.8,
    );
    // Faceted optical prism triangle.
    let top = (cx, cy - sz);
    let bl = (cx - sz * 0.9, cy + sz * 0.78);
    let br = (cx + sz * 0.9, cy + sz * 0.78);
    stage25d::fill_scan_tri(fb, top, bl, br, primary, 64);
    for (a, b) in [(top, bl), (bl, br), (br, top)] {
        fb.line_aa(a, b, primary, 1.5, 4.0, 0.95, true);
    }
    let rx = fb.w as f32 * 0.80;
    let colors = [
        if rep.split_horizon { alert } else { primary },
        secondary,
        warn,
    ];
    let n = rep.dns.len().clamp(1, 3);
    for (i, ans) in rep.dns.iter().take(n).enumerate() {
        let ry = fb.h as f32 * (0.24 + i as f32 * 0.26);
        let col = colors[i % 3];
        let exit = (cx + sz * 0.42, cy - sz * 0.15 + i as f32 * sz * 0.22);
        draw_bezier_conduit(
            fb,
            exit,
            (cx + sz * 1.2, exit.1),
            (rx - 90.0, ry),
            (rx, ry),
            col,
            text,
            phase + i as f32 * 0.2,
            3,
            1.6,
            0.9,
        );
        fill_rect_f(
            fb,
            rx,
            ry - 20.0,
            (fb.w as f32 - rx - 18.0).max(30.0),
            40.0,
            stage25d::scale_rgb(col, 0.25),
            0.75,
        );
        fb.line_aa((rx, ry - 20.0), (rx, ry + 20.0), col, 2.0, 3.5, 0.95, true);
        let ttl_frac = (ans.ttl_secs as f32 / 300.0).clamp(0.05, 1.0);
        stage25d::draw_arc_band(
            fb,
            (rx - 22.0, ry),
            9.0,
            14.0,
            -FRAC_PI_2,
            -FRAC_PI_2 + TAU * ttl_frac,
            col,
            0.85,
        );
    }
    if rep.split_horizon {
        let y0 = fb.h as f32 * 0.24;
        let y1 = fb.h as f32 * 0.50;
        fb.line_aa(
            (rx - 44.0, y0),
            (rx - 44.0, y1),
            alert,
            1.6,
            4.5,
            0.92,
            true,
        );
        fb.dot_glow(rx - 44.0, (y0 + y1) * 0.5, alert, 4.0, 14.0, 0.95, true);
    }
}

fn draw_tls_chamber(fb: &mut PixelFb, pal: Palette, rep: &NetReconReport, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.52);
    let rad = (fb.w.min(fb.h) as f32) * 0.38;
    let d = &rep.tls_rdap;
    let exp_col = if d.expiry_days <= 14 {
        alert
    } else if d.expiry_days <= 30 {
        warn
    } else {
        primary
    };
    let exp_frac = (d.expiry_days.max(0) as f32 / 90.0).clamp(0.08, 1.0);
    stage25d::draw_arc_band(
        fb,
        (cx, cy),
        rad * 0.80,
        rad * 0.96,
        -FRAC_PI_2,
        -FRAC_PI_2 + TAU * exp_frac,
        exp_col,
        0.88,
    );
    let tls_frac = (d.tls_ms / 500.0).clamp(0.12, 1.0);
    stage25d::draw_arc_band(
        fb,
        (cx, cy),
        rad * 0.58,
        rad * 0.72,
        -FRAC_PI_2,
        -FRAC_PI_2 + TAU * tls_frac,
        secondary,
        0.82,
    );
    let tcp_frac = (d.tcp_ms / 500.0).clamp(0.10, 1.0);
    stage25d::draw_arc_band(
        fb,
        (cx, cy),
        rad * 0.36,
        rad * 0.50,
        -FRAC_PI_2,
        -FRAC_PI_2 + TAU * tcp_frac,
        primary,
        0.85,
    );
    stage25d::fill_hex_glass(fb, (cx, cy), rad * 0.28, phase * TAU * 0.25, exp_col, 0.28);
    stage25d::draw_hex_ring(
        fb,
        (cx, cy),
        rad * 0.28,
        phase * TAU * 0.25,
        exp_col,
        1.4,
        4.0,
        0.95,
        true,
    );
}

fn overlay_text(buf: &mut Buffer, r: Rect, rep: &NetReconReport, sel: usize, view: u8) {
    if r.height < 6 || r.width < 32 {
        return;
    }
    if view == 1 {
        for (i, ans) in rep.dns.iter().take(3).enumerate() {
            let y = r.y + ((r.height as f32) * (0.22 + i as f32 * 0.26)) as u16;
            let x = r.x + (r.width * 79 / 100).min(r.width.saturating_sub(20));
            let ip = ans.answers.first().map_or("-", String::as_str);
            let txt = format!("{} {:.1}ms", ans.resolver, ans.rtt_ms);
            write(
                buf,
                Rect::new(x, y, r.width.saturating_sub(x - r.x), 1),
                &txt,
                bold(TEAL),
            );
            write(
                buf,
                Rect::new(
                    x,
                    (y + 1).min(r.y + r.height - 1),
                    r.width.saturating_sub(x - r.x),
                    1,
                ),
                ip,
                fg(MINT),
            );
        }
    } else if view == 2 {
        let d = &rep.tls_rdap;
        let line = format!(
            " CERT EXPIRY: {}d | TCP {:.1}ms | TLS {:.1}ms | HTTP {} ",
            d.expiry_days, d.tcp_ms, d.tls_ms, d.http_status
        );
        write(
            buf,
            Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
            &line,
            bold(if d.expiry_days <= 14 { CORAL } else { MINT }),
        );
    } else if let Some(h) = rep.hops.get(sel) {
        let line = format!(
            " GATE TTL {} | {} ({}) | p50 {:.1}ms p95 {:.1}ms ",
            h.ttl, h.host, h.asn, h.p50_ms, h.p95_ms
        );
        write(
            buf,
            Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
            &line,
            bold(MINT),
        );
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, rep: &NetReconReport, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " HOP LATENCY & DNS MATRIX", bold(TEAL));
    write(
        buf,
        row(r, 1),
        " [W/S] Hop  [A/D] View  [T] Lock",
        fg(MUTED),
    );
    let mut y = 4u16;
    for (i, h) in rep.hops.iter().take(8).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let ecmp = if h.ecmp_split { "ECMP" } else { "    " };
        let l1 = format!(
            "{mark}T{:02} {:<16} {}",
            h.ttl,
            &h.host[..h.host.len().min(16)],
            ecmp
        );
        let l2 = format!("    {:<7} {:>5.1}ms L:{:.1}%", h.asn, h.p50_ms, h.loss_pct);
        let sty = if h.loss_pct >= 2.0 {
            bold(CORAL)
        } else if i == sel {
            theme::selected()
        } else {
            fg(TEAL)
        };
        write(buf, row(r, y), &l1, sty);
        write(buf, row(r, y + 1), &l2, fg(MUTED));
        y += 2;
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, rep: &NetReconReport, sel: usize) {
    write(buf, row(r, 0), " PATH PRISM (ASCII FALLBACK)", bold(TEAL));
    for (i, h) in rep
        .hops
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} TTL {:02} {:<22} {:<8} p50={:>5.1}ms p95={:>5.1}ms loss={:.1}%",
            if i == sel { ">" } else { " " },
            h.ttl,
            h.host,
            h.asn,
            h.p50_ms,
            h.p95_ms,
            h.loss_pct
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if h.loss_pct > 0.0 { CORAL } else { MINT }),
        );
    }
}
