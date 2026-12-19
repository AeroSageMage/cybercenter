//! HOLOCORE v3 COSMIC RAY AIR-SHOWER & NMDB NEUTRON MONITOR:
//! Drag-orbit 3D Translucent Pierre Auger Air-Shower Cascade Front over a 19-tank
//! hexagonal Cherenkov water-detector array, NMDB multi-rigidity Geiger tube bank,
//! and 25 ns wavefront isochrone analyzer.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, heat_rgb, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::cosmic::CosmicSnapshot,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::TAU;

const PILLS: [&str; 3] = [" 3D AIR SHOWER ", " GEIGER BANK ", " 25ns WAVEFRONT "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> CosmicSnapshot {
    st.snapshots
        .get("cosmic_impact")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Cosmic(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::cosmic::demo_cosmic)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("cosmic_impact")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Cosmic(v) => Some(v.stations.len()),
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
    let sel = c.resolved_item(snap.stations.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] OULU NMDB + AUGER "
    } else {
        " [DEMO] COSMIC IMPACT "
    };
    ext_ui::draw_header(
        buf,
        r,
        " COSMIC RAYS / AIR SHOWER",
        PILLS,
        c.view % 3,
        badge,
        AMBER,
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &CosmicSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.stations.get(sel).map_or_else(
        || "-".into(),
        |s| {
            format!(
                "{} Rc={:.2}GV Δ={:+.1}%",
                s.code, s.rigidity_gv, s.delta_pct
            )
        },
    );
    let txt = format!(
        " AUGER E={:.1} EeV (10^19.8 eV) | ZENITH {:.1}° | TANKS {} | {}",
        snap.shower_energy_eev,
        snap.zenith_deg,
        snap.tanks.len(),
        cur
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
    snap: &CosmicSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 108);
    let sig = holo::sig_hash(&[
        450,
        u64::from(view),
        sel as u64,
        c.zoom as u64,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, 108),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        450,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_air_shower_3d(fb, p, st, snap, phase, c),
            1 => draw_geiger_bank(fb, p, snap, sel, phase),
            _ => draw_wavefront_2d(fb, p, snap, phase),
        },
    ) {
        if let Some(s) = snap.stations.get(sel) {
            let txt = format!(
                " NMDB {} ({}) | CUTOFF {:.2} GV | FLUX {:.0} c/min | FORBUSH {:+.1}% ",
                s.code, s.name, s.rigidity_gv, s.count_rate, s.delta_pct
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &txt,
                bold(if s.delta_pct < -2.0 { CORAL } else { MINT }),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_air_shower_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &CosmicSnapshot,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.58 + st.camera.yaw_off;
    let pitch = (0.38 + st.camera.pitch_off).clamp(0.12, 1.15);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        12.0,
        Box3D::new(-2.9 / zoom, 2.9 / zoom, 0.0, 2.95, -2.9 / zoom, 2.9 / zoom),
        [24.0, 18.0, 24.0, 22.0],
        fb.w as f32,
        fb.h as f32,
    );
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    // Primary cosmic-ray shower core axis plunging into (0.35, 0, -0.25)
    let apex = (-0.95f32, 2.85f32, -1.10f32);
    let core = (0.35f32, 0.0f32, -0.25f32);
    let (p_apex, _) = stage.pt(apex);
    let (p_core, _) = stage.pt(core);
    stage25d::draw_conduit_pulse(fb, &[p_apex, p_core], text, alert, phase * 2.2, 5, 2.2);
    // Translucent cascading Cherenkov shower cone rays.
    for spoke in 0..16 {
        let a = TAU * spoke as f32 / 16.0;
        let rim = (core.0 + 2.55 * a.cos(), 0.05, core.2 + 2.55 * a.sin());
        let (p_rim, _) = stage.pt(rim);
        fb.line_aa(p_apex, p_rim, secondary, 0.85, 2.0, 0.42, true);
    }
    // Descending translucent wavefront ring sweeping down the shower cone.
    let wf = phase;
    let wy = apex.1 * (1.0 - wf);
    let wr = 0.14 + wf * 2.55;
    let wx = apex.0 + (core.0 - apex.0) * wf;
    let wz = apex.2 + (core.2 - apex.2) * wf;
    let mut prev = stage.pt((wx + wr, wy, wz)).0;
    for s in 1..=32 {
        let a = TAU * s as f32 / 32.0;
        let next = stage.pt((wx + wr * a.cos(), wy, wz + wr * a.sin())).0;
        fb.line_aa(prev, next, warn, 1.6, 4.0, 0.90, true);
        prev = next;
    }
    // 19 hexagonal Pierre Auger water-Cherenkov surface detector tanks + light-yield pillars!
    for t in &snap.tanks {
        let log_v = (t.vem_signal.ln() / 7.8).clamp(0.08, 1.0);
        let h = 0.14 + log_v * 1.45;
        let col = if log_v > 0.72 {
            alert
        } else if log_v > 0.45 {
            warn
        } else {
            primary
        };
        stage25d::draw_glass_prism(
            fb,
            &stage,
            Box3D::new(
                t.x_km - 0.22,
                t.x_km + 0.22,
                0.0,
                h,
                t.z_km - 0.22,
                t.z_km + 0.22,
            ),
            col,
            text,
            (72.0 + log_v * 68.0) as u32,
            false,
        );
        let (top, _) = stage.pt((t.x_km, h + 0.08, t.z_km));
        fb.dot_glow(top.0, top.1, col, 2.2 + log_v * 2.4, 8.0, 0.92, true);
    }
}

fn draw_geiger_bank(fb: &mut PixelFb, pal: Palette, snap: &CosmicSnapshot, sel: usize, phase: f32) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let edge = color_rgb(pal.edge);
    let n = snap.stations.len().clamp(1, 8);
    let pad = 38.0;
    let slot_w = (fb.w as f32 - pad * 2.0) / n as f32;
    let h = (fb.h as f32 - 96.0).max(48.0);
    for (i, st) in snap.stations.iter().take(n).enumerate() {
        let x0 = pad + i as f32 * slot_w + slot_w * 0.14;
        let bw = (slot_w * 0.72).max(18.0);
        let norm = (st.count_rate / 12_500.0).clamp(0.1, 1.0);
        let col = if st.delta_pct <= -2.0 {
            alert
        } else if st.delta_pct <= -1.0 {
            warn
        } else {
            primary
        };
        fill_rect_f(fb, x0, 40.0, bw, h, stage25d::scale_rgb(edge, 0.35), 0.45);
        let fh = h * norm;
        fill_rect_f(
            fb,
            x0 + 4.0,
            40.0 + h - fh,
            bw - 8.0,
            fh,
            col,
            if i == sel { 0.88 } else { 0.58 },
        );
        // Stochastic Geiger discharge pulse spark inside tube.
        let sy = 40.0 + h - fh * ((phase * 3.0 + i as f32 * 0.31).fract());
        fb.dot_glow(x0 + bw * 0.5, sy, col, 3.2, 11.0, 0.94, true);
    }
}

fn draw_wavefront_2d(fb: &mut PixelFb, pal: Palette, snap: &CosmicSnapshot, phase: f32) {
    let grid = color_rgb(pal.grid);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.51);
    let scale = (fb.w.min(fb.h) as f32 * 0.42) / 3.4;
    for k in 1..=4 {
        fb.ring_aa(cx, cy, k as f32 * 0.85 * scale, grid, 0.8, 0.0, 0.45, false);
    }
    let pulse_r = phase * 3.4 * scale;
    fb.ring_aa(cx, cy, pulse_r, color_rgb(pal.warn), 1.4, 3.5, 0.78, true);
    for t in &snap.tanks {
        let px = cx + t.x_km * scale;
        let py = cy + t.z_km * scale;
        let norm = (t.vem_signal.ln() / 7.8).clamp(0.08, 1.0);
        let col = heat_rgb(pal, norm);
        let rr = 6.0 + norm * 22.0;
        stage25d::fill_hex_glass(fb, (px, py), rr, 0.0, col, 0.35);
        stage25d::draw_hex_ring(fb, (px, py), rr, 0.0, col, 1.2, 2.5, 0.92, true);
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &CosmicSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " NMDB NEUTRON STATIONS", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Station  [A/D] View", fg(MUTED));
    let mut y = 4u16;
    for (i, s) in snap.stations.iter().take(8).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!(
            "{mark}{} Rc={:>4.1}GV {:>+5.1}%",
            s.code, s.rigidity_gv, s.delta_pct
        );
        let l2 = format!(
            "  {:<18} {:>6.0}",
            &s.name[..s.name.len().min(18)],
            s.count_rate
        );
        let sty = if s.delta_pct <= -2.0 {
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &CosmicSnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        &format!(
            " COSMIC IMPACT (ASCII) AUGER {:.1} EeV",
            snap.shower_energy_eev
        ),
        bold(TEAL),
    );
    for (i, s) in snap
        .stations
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let txt = format!(
            "{} {} {:<20} Rc={:>5.2}GV flux={:>7.0} Δ={:>+5.1}%",
            if i == sel { ">" } else { " " },
            s.code,
            s.name,
            s.rigidity_gv,
            s.count_rate,
            s.delta_pct
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &txt,
            fg(if s.delta_pct <= -2.0 { CORAL } else { MINT }),
        );
    }
}
