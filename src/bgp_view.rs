//! HOLOCORE v3 BGP STORM, RPKI & GEORGIA TECH IODA v2 OUTAGES:
//! 16×16 `/8` IPv4 Hilbert Churn Matrix & Prefix-Length Canyon, Jacquard AS-Path Ribbon Loom,
//! and multi-signal Georgia Tech IODA Outage Fault-Bar Scope.

use crate::{
    ext_ui::{
        self, ExtClick, ExtCtrl, draw_bezier_conduit, fill_rect_f, heat_rgb, render_holo_pane,
        split_body,
    },
    focus::FocusEntity,
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::bgp::{BgpPrefixEvent, BgpStormSnapshot, hilbert_d2xy},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};

const PILLS: [&str; 3] = [" HILBERT /8 ", " AS-PATH LOOM ", " IODA OUTAGES "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> BgpStormSnapshot {
    st.snapshots
        .get("bgp_storm")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::BgpStorm(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::bgp::demo_bgp)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("bgp_storm")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::BgpStorm(v) => Some(v.events.len()),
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
    let snap = snaps
        .get("bgp_storm")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::BgpStorm(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::bgp::demo_bgp);
    let ev = snap
        .events
        .get(c.resolved_item(snap.events.len(), tick, 90))?;
    if c.flag % 2 == 1 {
        Some(FocusEntity::Asn(ev.asn))
    } else {
        Some(FocusEntity::Prefix(ev.prefix.clone()))
    }
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 10)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.events.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] RIPEstat + RPKI "
    } else {
        " [DEMO] BGP STORM "
    };
    ext_ui::draw_header(
        buf,
        r,
        " BGP STORM / RPKI + IODA",
        PILLS,
        c.view % 3,
        badge,
        if snap.rpki_invalid_count > 0 {
            CORAL
        } else {
            MINT
        },
    );
    draw_subbar(buf, r, &snap, sel, c);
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
        draw_rail(buf, rail, &snap, sel);
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &BgpStormSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.events.get(sel).map_or_else(
        || "-".into(),
        |e| format!("{} AS{} [{}]", e.prefix, e.asn, e.rpki),
    );
    let txt = format!(
        " WITHDRAWALS {} | RPKI INVALID {} | IODA ALERTS {} | {}",
        snap.total_withdrawals,
        snap.rpki_invalid_count,
        snap.outages.len(),
        cur
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if snap.rpki_invalid_count > 0 {
            CORAL
        } else {
            MINT
        }),
    );
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" HILBERT /8 / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &BgpStormSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        442,
        u64::from(view),
        sel as u64,
        stage25d::anim_step(st.tick, 96),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        442,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_hilbert_canyon(fb, p, snap, sel, phase),
            1 => draw_as_loom(fb, p, snap, sel, phase),
            _ => draw_ioda_scope(fb, p, snap, phase),
        },
    ) {
        if let Some(ev) = snap.events.get(sel) {
            let s = format!(
                " {} | AS{} {} | +{} ANN / -{} WDR | RPKI {} ",
                ev.prefix, ev.asn, ev.org, ev.announcements, ev.withdrawals, ev.rpki
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(if ev.rpki == "INVALID" { CORAL } else { MINT }),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_hilbert_canyon(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &BgpStormSnapshot,
    sel: usize,
    phase: f32,
) {
    let edge = color_rgb(pal.edge);
    let text = color_rgb(pal.text);
    let alert = color_rgb(pal.alert);
    // Left 58%: 16x16 Hilbert /8 IPv4 space-filling churn matrix
    let side = ((fb.w as f32 * 0.52).min(fb.h as f32 - 56.0)).max(96.0);
    let ox = 28.0;
    let oy = (fb.h as f32 - side) * 0.5;
    let cell = side / 16.0;
    let sel_s8 = snap.events.get(sel).map(|e| usize::from(e.slash8));
    let mut prev_center: Option<(f32, f32)> = None;
    for d in 0..256usize {
        let (gx, gy) = hilbert_d2xy(16, d);
        let cx = ox + (gx as f32 + 0.5) * cell;
        let cy = oy + (gy as f32 + 0.5) * cell;
        let heat = f32::from(snap.slash8_heat.get(d).copied().unwrap_or(0));
        let norm = (heat / 280.0).clamp(0.0, 1.0);
        let col = if norm > 0.65 {
            alert
        } else {
            heat_rgb(pal, norm)
        };
        fill_rect_f(
            fb,
            ox + gx as f32 * cell + 1.5,
            oy + gy as f32 * cell + 1.5,
            (cell - 3.0).max(2.0),
            (cell - 3.0).max(2.0),
            col,
            0.18 + norm * 0.72,
        );
        if let Some(p) = prev_center {
            fb.line_aa(
                p,
                (cx, cy),
                stage25d::scale_rgb(edge, 0.75),
                0.55,
                0.0,
                0.30,
                false,
            );
        }
        if sel_s8 == Some(d) {
            let pulse = cell * (0.55 + (phase * std::f32::consts::TAU).sin().abs() * 0.25);
            fb.ring_aa(cx, cy, pulse, text, 1.5, 3.5, 0.95, true);
        }
        prev_center = Some((cx, cy));
    }
    // Right 40%: Prefix-length churn canyon bars with RPKI seals
    let rx = ox + side + 34.0;
    let rw = (fb.w as f32 - rx - 24.0).max(80.0);
    let n = snap.events.len().clamp(1, 8);
    let bh = ((fb.h as f32 - 72.0) / n as f32).clamp(24.0, 84.0);
    for (i, ev) in snap.events.iter().take(n).enumerate() {
        let y = 34.0 + i as f32 * bh;
        let col = rpki_rgb(ev, pal);
        let ann_w = ((ev.announcements as f32 / 320.0) * rw * 0.78).clamp(8.0, rw * 0.82);
        let wdr_w = ((ev.withdrawals as f32 / 160.0) * rw * 0.55).clamp(4.0, rw * 0.55);
        fill_rect_f(
            fb,
            rx,
            y + 6.0,
            ann_w,
            bh * 0.30,
            col,
            if i == sel { 0.85 } else { 0.55 },
        );
        fill_rect_f(fb, rx, y + 6.0 + bh * 0.36, wdr_w, bh * 0.24, alert, 0.75);
        fb.dot_glow(rx + ann_w, y + 6.0 + bh * 0.15, col, 2.2, 6.0, 0.9, true);
    }
}

fn rpki_rgb(ev: &BgpPrefixEvent, pal: Palette) -> [u8; 3] {
    match ev.rpki {
        "INVALID" => color_rgb(pal.alert),
        "UNKNOWN" => color_rgb(pal.warn),
        _ => color_rgb(pal.primary),
    }
}

fn draw_as_loom(fb: &mut PixelFb, pal: Palette, snap: &BgpStormSnapshot, sel: usize, phase: f32) {
    let edge = color_rgb(pal.edge);
    let text = color_rgb(pal.text);
    let cols_x = [fb.w as f32 * 0.16, fb.w as f32 * 0.48, fb.w as f32 * 0.82];
    for x in cols_x {
        fb.line_aa(
            (x, 22.0),
            (x, fb.h as f32 - 22.0),
            edge,
            1.0,
            2.0,
            0.55,
            false,
        );
    }
    let n = snap.events.len().clamp(1, 8);
    for (i, ev) in snap.events.iter().take(n).enumerate() {
        let col = rpki_rgb(ev, pal);
        let focused = i == sel || ev.rpki == "INVALID";
        let y0 = 38.0
            + (fb.h as f32 - 76.0)
                * (((ev.as_path.first().copied().unwrap_or(1) % 7) as f32 + 0.5) / 7.0);
        let y1 = 38.0
            + (fb.h as f32 - 76.0)
                * (((ev.as_path.get(1).copied().unwrap_or(3) % 7) as f32 + 0.5) / 7.0);
        let y2 = 38.0 + (fb.h as f32 - 76.0) * (i as f32 + 0.5) / n as f32;
        let hw = if focused { 1.7 } else { 0.85 };
        let alpha = if focused { 0.94 } else { 0.42 };
        let mid01 = (cols_x[0] + cols_x[1]) * 0.5;
        let mid12 = (cols_x[1] + cols_x[2]) * 0.5;
        draw_bezier_conduit(
            fb,
            (cols_x[0], y0),
            (mid01, y0),
            (mid01, y1),
            (cols_x[1], y1),
            col,
            text,
            phase + i as f32 * 0.12,
            2,
            hw,
            alpha,
        );
        draw_bezier_conduit(
            fb,
            (cols_x[1], y1),
            (mid12, y1),
            (mid12, y2),
            (cols_x[2], y2),
            col,
            text,
            phase + 0.5 + i as f32 * 0.12,
            2,
            hw,
            alpha,
        );
        for (px, py) in [(cols_x[0], y0), (cols_x[1], y1), (cols_x[2], y2)] {
            fb.ring_aa(
                px,
                py,
                if focused { 7.0 } else { 4.5 },
                col,
                1.1,
                2.5,
                0.9,
                true,
            );
        }
    }
}

fn draw_ioda_scope(fb: &mut PixelFb, pal: Palette, snap: &BgpStormSnapshot, _phase: f32) {
    let stage = StageBox25::fit(
        0.52,
        0.36,
        6.2,
        Box3D::new(-2.2, 2.2, 0.0, 1.5, -1.2, 1.2),
        [30.0, 26.0, 30.0, 26.0],
        fb.w as f32,
        fb.h as f32,
    );
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let n = snap.outages.len().clamp(1, 6);
    for (i, out) in snap.outages.iter().take(n).enumerate() {
        let x = -1.6 + 3.2 * (i as f32 / (n - 1).max(1) as f32);
        let vals = [
            (-0.6f32, out.bgp_drop_pct / 70.0, primary),
            (0.0, out.probe_drop_pct / 70.0, alert),
            (0.6, out.darknet_drop_pct / 70.0, warn),
        ];
        for (z, h_raw, col) in vals {
            let h = h_raw.clamp(0.10, 1.42);
            stage25d::draw_glass_prism(
                fb,
                &stage,
                Box3D::new(x - 0.18, x + 0.18, 0.0, h, z - 0.18, z + 0.18),
                col,
                text,
                112,
                false,
            );
        }
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &BgpStormSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " BGP PREFIXES & RPKI", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Prefix  [F] Pfx/ASN", fg(MUTED));
    let mut y = 4u16;
    for (i, ev) in snap.events.iter().take(10).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!("{mark}{:<16} {:<7}", ev.prefix, ev.rpki);
        let l2 = format!(
            "  AS{:<6} +{:>3} -{:>3} {}",
            ev.asn,
            ev.announcements,
            ev.withdrawals,
            &ev.org[..ev.org.len().min(10)]
        );
        let sty = if ev.rpki == "INVALID" {
            bold(CORAL)
        } else if ev.rpki == "UNKNOWN" {
            bold(AMBER)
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &BgpStormSnapshot, sel: usize) {
    write(buf, row(r, 0), " BGP STORM (ASCII FALLBACK)", bold(TEAL));
    for (i, ev) in snap
        .events
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<18} AS{:<6} [{:<7}] +{:>3} -{:>3} {}",
            if i == sel { ">" } else { " " },
            ev.prefix,
            ev.asn,
            ev.rpki,
            ev.announcements,
            ev.withdrawals,
            ev.org
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if ev.rpki == "INVALID" { CORAL } else { MINT }),
        );
    }
}
