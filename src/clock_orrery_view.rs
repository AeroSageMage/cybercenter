//! HOLOCORE v3 ATOMIC CLOCK ORRERY & 13-ROOT ANYCAST HONEYCOMB:
//! Machined 2.5D Horological Escapement Chronometer Dial driven by pure-Rust
//! RFC 5905 UDP/123 SNTP offset/delay probes, Allan Deviation (`ADEV`) phase
//! oscilloscope, and 13-Cell Hexagonal DNS Root Anycast Lattice (`A..M`).

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, render_holo_pane, split_body},
    holo::{self, color_rgb, fb::PixelFb, stage25d},
    model::ExtPayload,
    palette::Palette,
    providers::clock_orrery::ClockOrrerySnapshot,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" HOROLOGY DIAL ", " ALLAN SCOPE ", " 13-ROOT HEX "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> ClockOrrerySnapshot {
    st.snapshots
        .get("clock_orrery")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::ClockOrrery(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::clock_orrery::demo_clock_orrery)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("clock_orrery")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::ClockOrrery(v) => Some(v.peers.len()),
            _ => None,
        })
        .unwrap_or(5)
        .max(1)
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 13)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.peers.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] RFC 5905 SNTP "
    } else {
        " [DEMO] CLOCK ORRERY "
    };
    ext_ui::draw_header(
        buf,
        r,
        " ATOMIC CLOCK / 13-ROOTS",
        PILLS,
        c.view % 3,
        badge,
        if snap.median_offset_ms.abs() > 10.0 {
            AMBER
        } else {
            MINT
        },
    );
    draw_subbar(buf, r, &snap, c);
    if r.height < 8 || r.width < 24 {
        return;
    }
    let (main_r, rail_r) = split_body(r);
    if st.ascii || st.reduced_color {
        render_ascii(buf, main_r, &snap, sel);
    } else {
        render_holo(buf, main_r, st, &snap, sel, c);
    }
    if let Some(rail) = rail_r {
        draw_rail(buf, rail, &snap, sel, c);
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &ClockOrrerySnapshot, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let healthy = snap.roots.iter().filter(|x| x.healthy).count();
    let txt = format!(
        " MEDIAN OFFSET {:+.2}ms | ADEV {:.3}ms | PEERS {} | DNS ROOTS {}/13",
        snap.median_offset_ms,
        snap.allan_dev_ppm,
        snap.peers.len(),
        healthy
    );
    write(buf, row(r, 1), &txt, bold(MINT));
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" STRATUM-1 / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &ClockOrrerySnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 120);
    let sig = holo::sig_hash(&[
        448,
        u64::from(view),
        sel as u64,
        stage25d::anim_step(st.tick, 120),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        448,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_horology_dial(fb, p, snap, sel, phase),
            1 => draw_allan_scope(fb, p, snap, phase),
            _ => draw_root_honeycomb(fb, p, snap, phase),
        },
    ) {
        if let Some(peer) = snap.peers.get(sel) {
            let s = format!(
                " {} | STRATUM {} | REF {} | OFFSET {:+.2}ms | RTT {:.1}ms ",
                peer.host, peer.stratum, peer.ref_id, peer.offset_ms, peer.delay_ms
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(MINT),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_bezel_ticks(fb: &mut PixelFb, cx: f32, cy: f32, rad: f32, primary: [u8; 3], grid: [u8; 3]) {
    fb.ring_aa(cx, cy, rad, primary, 1.3, 3.0, 0.85, true);
    fb.ring_aa(cx, cy, rad * 0.78, grid, 0.8, 0.0, 0.55, false);
    for t in 0..60 {
        let a = -FRAC_PI_2 + TAU * t as f32 / 60.0;
        let major = t % 5 == 0;
        let inner = if major { 0.86 } else { 0.93 };
        let col = if major { primary } else { grid };
        fb.line_aa(
            (cx + rad * inner * a.cos(), cy + rad * inner * a.sin()),
            (cx + rad * 0.98 * a.cos(), cy + rad * 0.98 * a.sin()),
            col,
            if major { 1.2 } else { 0.6 },
            0.0,
            0.78,
            false,
        );
    }
}

fn draw_horology_dial(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &ClockOrrerySnapshot,
    sel: usize,
    phase: f32,
) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let text = color_rgb(pal.text);
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.41;
    draw_bezel_ticks(fb, cx, cy, rad, primary, color_rgb(pal.grid));
    stage25d::draw_hex_ring(
        fb,
        (cx, cy),
        rad * 0.44,
        phase * TAU * 0.25,
        secondary,
        1.3,
        3.0,
        0.85,
        true,
    );
    stage25d::draw_hex_ring(
        fb,
        (cx, cy),
        rad * 0.30,
        -phase * TAU * 0.4,
        primary,
        1.1,
        2.5,
        0.88,
        true,
    );
    let n = snap.peers.len().clamp(1, 8);
    for (i, peer) in snap.peers.iter().take(n).enumerate() {
        let a = -FRAC_PI_2 + (peer.offset_ms * 0.14).clamp(-2.6, 2.6) + i as f32 * 0.35;
        let rr = rad * (0.56 + (peer.delay_ms / 200.0).min(0.28));
        let px = cx + rr * a.cos();
        let py = cy + rr * a.sin();
        let col = if peer.stratum == 1 { primary } else { warn };
        let focused = i == sel;
        fb.line_aa(
            (cx, cy),
            (px, py),
            col,
            if focused { 1.6 } else { 0.8 },
            2.2,
            if focused { 0.95 } else { 0.42 },
            true,
        );
        fb.dot_glow(
            px,
            py,
            if focused { text } else { col },
            if focused { 4.8 } else { 3.0 },
            11.0,
            0.95,
            true,
        );
    }
    let needle_a = -FRAC_PI_2 + (snap.median_offset_ms * 0.35).clamp(-1.4, 1.4);
    let tip = (
        cx + rad * 0.88 * needle_a.cos(),
        cy + rad * 0.88 * needle_a.sin(),
    );
    fb.line_aa((cx, cy), tip, text, 2.0, 4.5, 0.96, true);
    fb.dot_glow(cx, cy, primary, 5.5, 16.0, 0.96, true);
}

fn draw_allan_scope(fb: &mut PixelFb, pal: Palette, snap: &ClockOrrerySnapshot, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let grid = color_rgb(pal.grid);
    let text = color_rgb(pal.text);
    let pad = 40.0;
    let w = (fb.w as f32 - pad * 2.0).max(40.0);
    let h = (fb.h as f32 - pad * 2.0).max(40.0);
    let cy = pad + h * 0.5;
    for k in 0..=4 {
        let y = pad + h * k as f32 / 4.0;
        fb.line_aa((pad, y), (pad + w, y), grid, 0.65, 0.0, 0.45, false);
    }
    let n = snap.history_ms.len().max(2);
    let mut pts = Vec::with_capacity(n);
    for (i, &v) in snap.history_ms.iter().enumerate() {
        let x = pad + w * i as f32 / (n - 1) as f32;
        let y = cy - (v / 2.5).clamp(-0.95, 0.95) * (h * 0.44);
        pts.push((x, y));
    }
    stage25d::draw_conduit_pulse(fb, &pts, primary, text, phase * 1.4, 4, 1.6);
    // Secondary smoothed Allan deviation envelope.
    let mut env = Vec::with_capacity(n);
    for (i, &v) in snap.history_ms.iter().enumerate() {
        let x = pad + w * i as f32 / (n - 1) as f32;
        let y = cy - (v.abs() / 2.5 + 0.12).clamp(0.0, 0.92) * (h * 0.44);
        env.push((x, y));
    }
    for seg in env.windows(2) {
        fb.line_aa(seg[0], seg[1], secondary, 1.0, 2.0, 0.72, true);
    }
}

fn draw_root_honeycomb(fb: &mut PixelFb, pal: Palette, snap: &ClockOrrerySnapshot, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let text = color_rgb(pal.text);
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32 * 0.095).clamp(20.0, 82.0);
    // 1 center root + 6 inner ring + 6 outer ring = 13 DNS Root servers (A..M)!
    for (i, root) in snap.roots.iter().take(13).enumerate() {
        let (px, py) = if i == 0 {
            (cx, cy)
        } else if i <= 6 {
            let a = -FRAC_PI_2 + TAU * (i - 1) as f32 / 6.0;
            (cx + rad * 2.05 * a.cos(), cy + rad * 2.05 * a.sin())
        } else {
            let a = -FRAC_PI_2 + TAU * (i - 7) as f32 / 6.0 + TAU / 12.0;
            (cx + rad * 3.55 * a.cos(), cy + rad * 3.55 * a.sin())
        };
        let col = if root.rtt_ms > 25.0 {
            warn
        } else if root.rtt_ms > 15.0 {
            secondary
        } else {
            primary
        };
        if i > 0 {
            stage25d::draw_conduit_pulse(
                fb,
                &[(cx, cy), (px, py)],
                stage25d::scale_rgb(col, 0.6),
                text,
                phase + i as f32 * 0.07,
                1,
                0.75,
            );
        }
        stage25d::fill_hex_glass(fb, (px, py), rad, 0.0, col, 0.24);
        stage25d::draw_hex_ring(fb, (px, py), rad, 0.0, col, 1.3, 3.0, 0.94, true);
        let arc = (1.0 - root.rtt_ms / 45.0).clamp(0.15, 1.0) * TAU;
        stage25d::draw_arc_band(
            fb,
            (px, py),
            rad * 0.52,
            rad * 0.68,
            -FRAC_PI_2,
            -FRAC_PI_2 + arc,
            col,
            0.85,
        );
    }
}

fn draw_roots_rail(buf: &mut Buffer, r: Rect, snap: &ClockOrrerySnapshot) {
    for (y, rt) in (4u16..).zip(snap.roots.iter().take(13)) {
        if y >= r.height {
            break;
        }
        let line = format!(
            " {}.ROOT {:<11} {:>5.1}ms",
            rt.letter, rt.operator, rt.rtt_ms
        );
        write(
            buf,
            row(r, y),
            &line,
            fg(if rt.rtt_ms > 25.0 { AMBER } else { MINT }),
        );
    }
}

fn draw_peers_rail(buf: &mut Buffer, r: Rect, snap: &ClockOrrerySnapshot, sel: usize) {
    let mut y = 4u16;
    for (i, p) in snap.peers.iter().take(8).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!(
            "{mark}{:<20} S{}",
            &p.host[..p.host.len().min(20)],
            p.stratum
        );
        let l2 = format!(
            "  off {:>+6.2}ms  rtt {:>5.1}ms {}",
            p.offset_ms, p.delay_ms, p.ref_id
        );
        write(
            buf,
            row(r, y),
            &l1,
            if i == sel {
                theme::selected()
            } else {
                fg(TEAL)
            },
        );
        write(
            buf,
            row(r, y + 1),
            &l2,
            fg(if p.offset_ms.abs() > 5.0 {
                CORAL
            } else {
                MUTED
            }),
        );
        y += 2;
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &ClockOrrerySnapshot, sel: usize, c: ExtCtrl) {
    theme::fill(buf, r, theme::PANEL);
    let roots_mode = c.view % 3 == 2;
    let title = if roots_mode {
        " 13 DNS ROOT SERVERS"
    } else {
        " SNTP STRATUM PEERS"
    };
    write(buf, row(r, 0), title, bold(TEAL));
    write(buf, row(r, 1), " [W/S] Peer  [A/D] View", fg(MUTED));
    if roots_mode {
        draw_roots_rail(buf, r, snap);
    } else {
        draw_peers_rail(buf, r, snap, sel);
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &ClockOrrerySnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        &format!(" CLOCK ORRERY (ASCII) MED {:+.2}ms", snap.median_offset_ms),
        bold(TEAL),
    );
    for (i, p) in snap
        .peers
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<22} S{} REF={:<8} off={:>+6.2}ms rtt={:>5.1}ms",
            if i == sel { ">" } else { " " },
            p.host,
            p.stratum,
            p.ref_id,
            p.offset_ms,
            p.delay_ms
        );
        write(buf, row(r, i as u16 + 1), &s, fg(MINT));
    }
}
