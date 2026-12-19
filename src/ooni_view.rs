//! HOLOCORE v3 OONI CENSORSHIP PRESSURE (FAULT-PLANE CORE SAMPLES):
//! Drag-orbit 3D Geological Censorship Core Samples showing stratified OK / Anomaly /
//! Confirmed-Block fault bands with crimson shear lasers, Protocol Interference Matrix,
//! and Regional Signal Arcs.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, heat_rgb, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::ooni::OoniSnapshot,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" 3D FAULT CORES ", " TEST MATRIX ", " SIGNAL ARCS "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> OoniSnapshot {
    st.snapshots
        .get("ooni_pressure")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Ooni(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::ooni::demo_ooni)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("ooni_pressure")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Ooni(v) => Some(v.cores.len()),
            _ => None,
        })
        .unwrap_or(10)
        .max(1)
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 12)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.cores.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] OONI EXPLORER "
    } else {
        " [DEMO] OONI PRESSURE "
    };
    ext_ui::draw_header(
        buf,
        r,
        " OONI / CENSORSHIP CORES",
        PILLS,
        c.view % 3,
        badge,
        if snap.confirmed_regions > 0 {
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &OoniSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.cores.get(sel).map_or_else(
        || "-".into(),
        |x| {
            format!(
                "{} ({}) BLOCK {:.1}% ANOM {:.1}%",
                x.country, x.cc, x.confirmed_pct, x.anomaly_pct
            )
        },
    );
    let txt = format!(
        " PROBES {} | CONFIRMED REGIONS {} | {}",
        snap.total_measurements, snap.confirmed_regions, cur
    );
    write(buf, row(r, 1), &txt, bold(CORAL));
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" DRAG 3D / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &OoniSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        447,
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
        447,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_fault_cores_3d(fb, p, st, snap, sel, phase, c),
            1 => draw_test_matrix(fb, p, snap, sel),
            _ => draw_signal_arcs(fb, p, snap, sel),
        },
    ) {
        if let Some(x) = snap.cores.get(sel) {
            let s = format!(
                " {} [{}] | OK {:.1}% | ANOMALY {:.1}% | CONFIRMED BLOCK {:.1}% ({} probes) ",
                x.country, x.cc, x.ok_pct, x.anomaly_pct, x.confirmed_pct, x.measurements
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(if x.confirmed_pct >= 10.0 {
                    CORAL
                } else {
                    AMBER
                }),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_fault_cores_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &OoniSnapshot,
    sel: usize,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.48 + st.camera.yaw_off;
    let pitch = (0.34 + st.camera.pitch_off).clamp(0.10, 1.15);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.4,
        Box3D::new(-2.8 / zoom, 2.8 / zoom, 0.0, 2.0, -1.0, 1.0),
        [24.0, 22.0, 24.0, 26.0],
        fb.w as f32,
        fb.h as f32,
    );
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let n = snap.cores.len().clamp(1, 10);
    // Horizontal crimson fault-plane shear line slicing across all cores.
    let (fa, _) = stage.pt((-2.7, 1.38, 0.0));
    let (fb_pt, _) = stage.pt((2.7, 1.38, 0.0));
    fb.line_aa(
        fa,
        fb_pt,
        alert,
        1.2,
        3.2,
        0.72 + (phase * TAU).sin().abs() * 0.25,
        true,
    );
    for (i, core) in snap.cores.iter().take(n).enumerate() {
        let x = -2.35 + 4.70 * (i as f32 / (n - 1).max(1) as f32);
        let h_ok = (core.ok_pct / 100.0 * 1.75).max(0.08);
        let h_anom = (core.anomaly_pct / 100.0 * 1.75).max(0.04);
        let h_conf = (core.confirmed_pct / 100.0 * 1.75).max(0.02);
        let rim = if i == sel { text } else { primary };
        let alpha = if i == sel { 126 } else { 88 };
        stage25d::draw_glass_prism(
            fb,
            &stage,
            Box3D::new(x - 0.16, x + 0.16, 0.0, h_ok, -0.22, 0.22),
            primary,
            rim,
            alpha,
            false,
        );
        stage25d::draw_glass_prism(
            fb,
            &stage,
            Box3D::new(x - 0.16, x + 0.16, h_ok, h_ok + h_anom, -0.22, 0.22),
            warn,
            rim,
            alpha,
            false,
        );
        stage25d::draw_glass_prism(
            fb,
            &stage,
            Box3D::new(
                x - 0.16,
                x + 0.16,
                h_ok + h_anom,
                h_ok + h_anom + h_conf,
                -0.22,
                0.22,
            ),
            alert,
            text,
            alpha + 20,
            false,
        );
        if core.confirmed_pct >= 15.0 {
            let (top, _) = stage.pt((x, h_ok + h_anom + h_conf + 0.10, 0.0));
            fb.dot_glow(top.0, top.1, alert, 3.0, 9.0, 0.95, true);
        }
    }
}

fn draw_test_matrix(fb: &mut PixelFb, pal: Palette, snap: &OoniSnapshot, sel: usize) {
    let text = color_rgb(pal.text);
    let pad = 38.0;
    let w = (fb.w as f32 - pad * 2.0).max(40.0);
    let h = (fb.h as f32 - pad * 2.0).max(40.0);
    let rows = snap.cores.len().clamp(1, 10);
    let cw = w / 5.0;
    let rh = h / rows as f32;
    for (r_idx, core) in snap.cores.iter().take(rows).enumerate() {
        for (c_idx, &val) in core.tests.iter().enumerate() {
            let x = pad + c_idx as f32 * cw + 4.0;
            let y = pad + r_idx as f32 * rh + 3.0;
            let col = heat_rgb(pal, val);
            fill_rect_f(
                fb,
                x,
                y,
                (cw - 8.0).max(4.0),
                (rh - 6.0).max(4.0),
                col,
                0.24 + val * 0.68,
            );
        }
        if r_idx == sel {
            let y = pad + r_idx as f32 * rh;
            fb.line_aa((pad, y), (pad + w, y), text, 1.2, 2.5, 0.92, true);
            fb.line_aa((pad, y + rh), (pad + w, y + rh), text, 1.2, 2.5, 0.92, true);
        }
    }
}

fn draw_signal_arcs(fb: &mut PixelFb, pal: Palette, snap: &OoniSnapshot, sel: usize) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.51);
    let max_r = (fb.w.min(fb.h) as f32) * 0.42;
    let n = snap.cores.len().clamp(1, 8);
    let step = (max_r * 0.72) / n as f32;
    for (i, core) in snap.cores.iter().take(n).enumerate() {
        let r_in = max_r * 0.22 + i as f32 * step;
        let r_out = r_in + step * 0.72;
        let frac = ((core.confirmed_pct + core.anomaly_pct) / 100.0).clamp(0.05, 1.0);
        let col = if core.confirmed_pct >= 15.0 {
            alert
        } else if core.anomaly_pct >= 15.0 {
            warn
        } else {
            primary
        };
        stage25d::draw_arc_band(
            fb,
            (cx, cy),
            r_in,
            r_out,
            -FRAC_PI_2,
            -FRAC_PI_2 + TAU * frac,
            col,
            if i == sel { 0.96 } else { 0.65 },
        );
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &OoniSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " REGIONAL INTERFERENCE", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Region  [A/D] View", fg(MUTED));
    let mut y = 4u16;
    for (i, c) in snap.cores.iter().take(10).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!(
            "{mark}{} {:<13} BLK {:>4.1}%",
            c.cc,
            &c.country[..c.country.len().min(13)],
            c.confirmed_pct
        );
        let l2 = format!(
            "  ANOM {:>4.1}%  OK {:>4.1}%  n={}",
            c.anomaly_pct, c.ok_pct, c.measurements
        );
        let sty = if c.confirmed_pct >= 15.0 {
            bold(CORAL)
        } else if c.confirmed_pct >= 5.0 {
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &OoniSnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        " OONI CENSORSHIP PRESSURE (ASCII)",
        bold(TEAL),
    );
    for (i, c) in snap
        .cores
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {} {:<14} OK {:>5.1}%  ANOM {:>5.1}%  BLOCK {:>5.1}%",
            if i == sel { ">" } else { " " },
            c.cc,
            c.country,
            c.ok_pct,
            c.anomaly_pct,
            c.confirmed_pct
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if c.confirmed_pct >= 15.0 { CORAL } else { MINT }),
        );
    }
}
