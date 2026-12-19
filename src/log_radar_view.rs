//! HOLOCORE v3 LOG RADAR (MULTI-STREAM BURST SPECTROGRAM & EWMA+MAD ANOMALY RADAR):
//! 2.5D split-horizon 4-lane burst heat-ridge terrain (`INFO/WARN/ERR/CRIT`),
//! polar `1σ..5σ` EWMA+MAD deviation radar, and token-redacted stream tail.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::log_radar::{LogRadarSnapshot, LogSev},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" BURST RIDGE ", " Z-SCORE RADAR ", " STREAM TAIL "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> LogRadarSnapshot {
    st.snapshots
        .get("log_radar")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::LogRadar(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::log_radar::demo_log_radar)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("log_radar")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::LogRadar(v) => Some(v.events.len()),
            _ => None,
        })
        .unwrap_or(7)
        .max(1)
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 12)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.events.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] LOG TAIL "
    } else {
        " [DEMO] LOG RADAR "
    };
    ext_ui::draw_header(
        buf,
        r,
        " LOG RADAR / BURST SPEC",
        PILLS,
        c.view % 3,
        badge,
        if snap.z_score >= 3.0 { CORAL } else { MINT },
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
        draw_rail(buf, rail, &snap, sel);
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &LogRadarSnapshot, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let crits: u32 = snap.buckets.iter().map(|b| u32::from(b[3])).sum();
    let errs: u32 = snap.buckets.iter().map(|b| u32::from(b[2])).sum();
    let txt = format!(
        " Z-SCORE {:.2}σ | ERR {} | CRIT {} | SRC {}",
        snap.z_score, errs, crits, snap.source_label
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if snap.z_score >= 3.0 { CORAL } else { MINT }),
    );
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" EWMA+MAD / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &LogRadarSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        441,
        u64::from(view),
        sel as u64,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, 96),
        u64::from(holo::palette_hash(pal)),
    ]);
    if !render_holo_pane(
        r,
        441,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_burst_ridge(fb, p, st, snap, phase),
            1 => draw_z_radar(fb, p, snap, phase),
            _ => draw_stream_bars(fb, p, snap, sel),
        },
    ) {
        render_ascii(buf, r, snap, sel);
        return;
    }
    if view == 2 {
        render_stream_overlay(buf, r, snap, sel);
    } else if let Some(ev) = snap.events.get(sel) {
        let s = format!(
            " [{}] {} {} :: {} ",
            ev.sev.tag(),
            ev.ts_label,
            ev.service,
            ev.message
        );
        write(
            buf,
            Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
            &s,
            bold(sev_color(ev.sev)),
        );
    }
}

fn draw_ridge_floor(fb: &mut PixelFb, stage: &StageBox25, grid: [u8; 3]) {
    for k in 0..=8 {
        let x = -2.2 + 4.4 * k as f32 / 8.0;
        let (a, _) = stage.pt((x, 0.0, -1.1));
        let (b, _) = stage.pt((x, 0.0, 1.1));
        fb.line_aa(a, b, grid, 0.6, 0.0, 0.32, false);
    }
    for lane in 0..4usize {
        let z = -0.95 + lane as f32 * 0.63;
        let (a, _) = stage.pt((-2.2, 0.0, z));
        let (b, _) = stage.pt((2.2, 0.0, z));
        fb.line_aa(a, b, grid, 0.7, 0.0, 0.42, false);
    }
}

fn draw_burst_ridge(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &LogRadarSnapshot,
    phase: f32,
) {
    let yaw = 0.48 + st.camera.yaw_off;
    let pitch = (0.42 + st.camera.pitch_off).clamp(0.15, 1.15);
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.0,
        Box3D::new(-2.4, 2.4, 0.0, 1.6, -1.3, 1.3),
        [24.0, 22.0, 24.0, 26.0],
        fb.w as f32,
        fb.h as f32,
    );
    draw_ridge_floor(fb, &stage, color_rgb(pal.grid));
    let lane_cols = [
        color_rgb(pal.primary),
        color_rgb(pal.secondary),
        color_rgb(pal.warn),
        color_rgb(pal.alert),
    ];
    let n = snap.buckets.len().max(2);
    for lane in 0..4usize {
        let z = -0.95 + lane as f32 * 0.63;
        let col = lane_cols[lane];
        let mut prev: Option<((f32, f32), (f32, f32))> = None;
        for (i, b) in snap.buckets.iter().enumerate() {
            let x = -2.2 + 4.4 * (i as f32 / (n - 1) as f32);
            let h = (f32::from(b[lane]) / 14.0).clamp(0.03, 1.45);
            let (base_xy, _) = stage.pt((x, 0.0, z));
            let (top_xy, dz) = stage.pt((x, h, z));
            let fade = stage.fade(dz);
            if let Some((pb, pt)) = prev {
                stage25d::fill_scan_quad(fb, [pb, base_xy, top_xy, pt], col, (62.0 * fade) as u32);
                fb.line_aa(pt, top_xy, col, 1.45, 2.8, 0.94 * fade, true);
            }
            if lane >= 2 && b[lane] >= 3 {
                fb.dot_glow(
                    top_xy.0,
                    top_xy.1,
                    col,
                    2.5,
                    7.5 + (phase * TAU).sin().abs() * 3.0,
                    0.95,
                    true,
                );
            }
            prev = Some((base_xy, top_xy));
        }
    }
}

fn draw_z_radar(fb: &mut PixelFb, pal: Palette, snap: &LogRadarSnapshot, phase: f32) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let grid = color_rgb(pal.grid);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.52);
    let rad = (fb.w.min(fb.h) as f32) * 0.40;
    for s in 1..=5 {
        let rr = rad * s as f32 / 5.0;
        let col = if s >= 4 {
            alert
        } else if s == 3 {
            warn
        } else {
            grid
        };
        fb.ring_aa(
            cx,
            cy,
            rr,
            col,
            if s == 3 { 1.1 } else { 0.7 },
            0.0,
            0.55,
            s >= 3,
        );
    }
    stage25d::draw_sweep_wedge(fb, (cx, cy), rad, rad, phase * TAU, 0.60, primary, 0.32);
    let n = snap.buckets.len().max(1);
    for (i, b) in snap.buckets.iter().enumerate() {
        let a = -FRAC_PI_2 + TAU * i as f32 / n as f32;
        let mag = (f32::from(b[2] + b[3] * 2) / 16.0).clamp(0.08, 1.0);
        let rr = rad * mag;
        let px = cx + rr * a.cos();
        let py = cy + rr * a.sin();
        let col = if b[3] > 0 {
            alert
        } else if b[2] >= 4 {
            warn
        } else {
            primary
        };
        fb.line_aa((cx, cy), (px, py), col, 0.85, 1.5, 0.55, true);
        fb.dot_glow(
            px,
            py,
            col,
            if b[3] > 0 { 3.2 } else { 1.8 },
            7.0,
            0.92,
            true,
        );
    }
}

fn draw_stream_bars(fb: &mut PixelFb, pal: Palette, snap: &LogRadarSnapshot, _sel: usize) {
    let cols = [
        color_rgb(pal.primary),
        color_rgb(pal.secondary),
        color_rgb(pal.warn),
        color_rgb(pal.alert),
    ];
    let n = snap.buckets.len().max(1);
    let bw = (fb.w as f32 - 36.0) / n as f32;
    for (i, b) in snap.buckets.iter().enumerate() {
        let x = 18.0 + i as f32 * bw;
        let mut y = fb.h as f32 - 14.0;
        for (lane, &cnt) in b.iter().enumerate() {
            let h = (f32::from(cnt) * 4.5).min(fb.h as f32 * 0.22);
            if h > 0.5 {
                fill_rect_f(fb, x, y - h, (bw - 1.0).max(1.5), h, cols[lane], 0.55);
                y -= h;
            }
        }
    }
}

fn render_stream_overlay(buf: &mut Buffer, r: Rect, snap: &LogRadarSnapshot, sel: usize) {
    let max_rows = usize::from(r.height.saturating_sub(3));
    for (i, ev) in snap.events.iter().take(max_rows).enumerate() {
        let s = format!(
            "{} {} [{}] {:<10} {}",
            if i == sel { "▸" } else { " " },
            ev.ts_label,
            ev.sev.tag(),
            &ev.service[..ev.service.len().min(10)],
            ev.message
        );
        write(
            buf,
            Rect::new(r.x + 1, r.y + 1 + i as u16, r.width.saturating_sub(2), 1),
            &s,
            bold(sev_color(ev.sev)),
        );
    }
}

fn sev_color(sev: LogSev) -> ratatui::style::Color {
    match sev {
        LogSev::Info => MINT,
        LogSev::Warn => AMBER,
        LogSev::Err | LogSev::Crit => CORAL,
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &LogRadarSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " RECENT BURST EVENTS", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Event  [A/D] View", fg(MUTED));
    let mut y = 4u16;
    for (i, ev) in snap.events.iter().take(10).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!("{mark}[{}] {} {}", ev.sev.tag(), ev.ts_label, ev.service);
        let l2 = format!("  {}", &ev.message[..ev.message.len().min(29)]);
        write(
            buf,
            row(r, y),
            &l1,
            if i == sel {
                theme::selected()
            } else {
                bold(sev_color(ev.sev))
            },
        );
        write(buf, row(r, y + 1), &l2, fg(MUTED));
        y += 2;
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &LogRadarSnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        &format!(" LOG RADAR (ASCII) Z={:.2}σ", snap.z_score),
        bold(TEAL),
    );
    for (i, ev) in snap
        .events
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {} [{}] {:<10} {}",
            if i == sel { ">" } else { " " },
            ev.ts_label,
            ev.sev.tag(),
            ev.service,
            ev.message
        );
        write(buf, row(r, i as u16 + 1), &s, fg(sev_color(ev.sev)));
    }
}
