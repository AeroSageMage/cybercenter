//! HOLOCORE v3 RF FOUNDRY (SDR / `rtl_tcp` WIDEBAND SPECTRUM & I/Q LOUPE):
//! Drag-orbit 3D Resonant-Cavity Spectral Occupancy Mesa with volumetric translucent
//! waterfall curtains, Circular I/Q Constellation & Phase-Lock Loupe, and 2D Peak-Hold.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, heat_rgb, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::rf_sdr::RfFoundrySnapshot,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::TAU;

const PILLS: [&str; 3] = [" 3D RF MESA ", " I/Q LOUPE ", " WATERFALL 2D "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> RfFoundrySnapshot {
    st.snapshots
        .get("rf_foundry")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::RfFoundry(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::rf_sdr::demo_rf_foundry)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("rf_foundry")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::RfFoundry(v) => Some(v.carriers.len()),
            _ => None,
        })
        .unwrap_or(6)
        .max(1)
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 8)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.carriers.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] rtl_tcp I/Q "
    } else {
        " [SYN] RF FOUNDRY "
    };
    ext_ui::draw_header(
        buf,
        r,
        " RF FOUNDRY / SDR + I/Q",
        PILLS,
        c.view % 3,
        badge,
        MINT,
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &RfFoundrySnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.carriers.get(sel).map_or_else(
        || "-".into(),
        |ca| {
            format!(
                "{:.3}MHz {} [{}] SNR {:.1}dB",
                ca.freq_mhz, ca.label, ca.mod_kind, ca.snr_db
            )
        },
    );
    let txt = format!(
        " CF {:.3}MHz | {:.1} MSPS | FLOOR {:.1}dBm | {}",
        snap.center_mhz, snap.sample_rate_msps, snap.noise_floor_dbm, cur
    );
    write(buf, row(r, 1), &txt, bold(MINT));
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" DRAG 3D / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &RfFoundrySnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        454,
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
        454,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_rf_mesa_3d(fb, p, st, snap, phase, c),
            1 => draw_iq_loupe(fb, p, snap, phase),
            _ => draw_waterfall_2d(fb, p, snap),
        },
    ) {
        if let Some(ca) = snap.carriers.get(sel) {
            let s = format!(
                " TUNED {:.3} MHz | {} ({}) | BW {:.1} kHz | SNR {:.1} dB ",
                ca.freq_mhz, ca.label, ca.mod_kind, ca.bw_khz, ca.snr_db
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(AMBER),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_rf_mesa_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &RfFoundrySnapshot,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.44 + st.camera.yaw_off;
    let pitch = (0.40 + st.camera.pitch_off).clamp(0.12, 1.15);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.2,
        Box3D::new(-2.5 / zoom, 2.5 / zoom, 0.0, 1.55, -1.5, 1.5),
        [24.0, 20.0, 24.0, 24.0],
        fb.w as f32,
        fb.h as f32,
    );
    let rows = snap.waterfall.len().clamp(1, 8);
    let shift = (phase * rows as f32) as usize;
    for r_idx in 0..rows {
        let sweep = &snap.waterfall[(r_idx + shift) % rows];
        let z = -1.25 + 2.50 * (r_idx as f32 / (rows - 1).max(1) as f32);
        let mut prev: Option<((f32, f32), (f32, f32))> = None;
        for (bi, &amp) in sweep.iter().enumerate() {
            let x = -2.35 + 4.70 * (bi as f32 / 63.0);
            let ripple = (amp + 0.03 * (phase * TAU + bi as f32 * 0.4).sin()).clamp(0.03, 1.0);
            let h = ripple * 1.45;
            let (base_xy, _) = stage.pt((x, 0.0, z));
            let (top_xy, dz) = stage.pt((x, h, z));
            let fade = stage.fade(dz);
            let col = heat_rgb(pal, ripple);
            if let Some((pb, pt)) = prev {
                stage25d::fill_scan_quad(fb, [pb, base_xy, top_xy, pt], col, (60.0 * fade) as u32);
                fb.line_aa(pt, top_xy, col, 1.35, 2.6, 0.92 * fade, true);
            }
            if ripple > 0.78 && r_idx == rows - 1 {
                fb.dot_glow(
                    top_xy.0,
                    top_xy.1,
                    color_rgb(pal.text),
                    2.5,
                    8.0,
                    0.95,
                    true,
                );
            }
            prev = Some((base_xy, top_xy));
        }
    }
}

fn draw_iq_loupe(fb: &mut PixelFb, pal: Palette, snap: &RfFoundrySnapshot, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let grid = color_rgb(pal.grid);
    let text = color_rgb(pal.text);
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.41;
    for f in [0.35, 0.70, 1.0] {
        fb.ring_aa(cx, cy, rad * f, grid, 0.8, 0.0, 0.48, false);
    }
    fb.line_aa((cx - rad, cy), (cx + rad, cy), grid, 0.7, 0.0, 0.45, false);
    fb.line_aa((cx, cy - rad), (cx, cy + rad), grid, 0.7, 0.0, 0.45, false);
    stage25d::draw_sweep_wedge(fb, (cx, cy), rad, rad, phase * TAU, 0.45, secondary, 0.25);
    let (sc, cc) = (phase * 0.35).sin_cos();
    for (idx, &(i_v, q_v)) in snap.iq.iter().enumerate() {
        let ri = i_v * cc - q_v * sc;
        let rq = i_v * sc + q_v * cc;
        let px = cx + ri * rad * 0.92;
        let py = cy - rq * rad * 0.92;
        let col = if idx % 4 == 0 { text } else { primary };
        fb.dot_glow(px, py, col, 2.2, 7.5, 0.90, true);
    }
}

fn draw_waterfall_2d(fb: &mut PixelFb, pal: Palette, snap: &RfFoundrySnapshot) {
    let pad = 34.0;
    let w = (fb.w as f32 - pad * 2.0).max(40.0);
    let h = (fb.h as f32 - pad * 2.0).max(40.0);
    let rows = snap.waterfall.len().max(1);
    let cw = w / 64.0;
    let rh = (h * 0.62) / rows as f32;
    for (ri, sweep) in snap.waterfall.iter().enumerate() {
        for (bi, &amp) in sweep.iter().enumerate() {
            let col = heat_rgb(pal, amp);
            fill_rect_f(
                fb,
                pad + bi as f32 * cw,
                pad + h * 0.36 + ri as f32 * rh,
                cw + 0.5,
                rh + 0.5,
                col,
                0.25 + amp * 0.72,
            );
        }
    }
    if let Some(top) = snap.waterfall.last() {
        let mut pts = Vec::with_capacity(64);
        for (bi, &amp) in top.iter().enumerate() {
            pts.push((pad + (bi as f32 + 0.5) * cw, pad + h * 0.34 * (1.0 - amp)));
        }
        for seg in pts.windows(2) {
            fb.line_aa(seg[0], seg[1], color_rgb(pal.primary), 1.5, 3.0, 0.94, true);
        }
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &RfFoundrySnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " DETECTED RF CARRIERS", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Carrier  [A/D] View", fg(MUTED));
    let mut y = 4u16;
    for (i, ca) in snap.carriers.iter().take(9).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!("{mark}{:>8.3}MHz {:<6}", ca.freq_mhz, ca.mod_kind);
        let l2 = format!(
            "  {:<16} {:>4.1}dB",
            &ca.label[..ca.label.len().min(16)],
            ca.snr_db
        );
        let sty = if ca.snr_db >= 30.0 {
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &RfFoundrySnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        &format!(" RF FOUNDRY (ASCII) CF {:.3}MHz", snap.center_mhz),
        bold(TEAL),
    );
    for (i, ca) in snap
        .carriers
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:>8.3} MHz {:<16} {:<6} SNR={:>4.1}dB BW={:.1}kHz",
            if i == sel { ">" } else { " " },
            ca.freq_mhz,
            ca.label,
            ca.mod_kind,
            ca.snr_db,
            ca.bw_khz
        );
        write(buf, row(r, i as u16 + 1), &s, fg(MINT));
    }
}
