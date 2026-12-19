//! HOLOCORE v3 GAMMA BACKGROUND LAB (BfS ODL / EURDEP):
//! 3D NaI(Tl) Scintillation Crystal Chamber with stochastic gamma photon flashes
//! scaled by live ambient `μSv/h`, Darkroom Autoradiograph plate, and Multi-Decade Caliper.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, heat_rgb, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::gamma::GammaSnapshot,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" 3D SCINTILLATOR ", " AUTORADIOGRAPH ", " DECADE CALIPER "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> GammaSnapshot {
    st.snapshots
        .get("gamma_lab")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Gamma(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::gamma::demo_gamma)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("gamma_lab")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Gamma(v) => Some(v.stations.len()),
            _ => None,
        })
        .unwrap_or(9)
        .max(1)
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 12)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.stations.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] BfS ODL / EURDEP "
    } else {
        " [DEMO] GAMMA LAB "
    };
    ext_ui::draw_header(
        buf,
        r,
        " GAMMA LAB / SCINTILLATOR",
        PILLS,
        c.view % 3,
        badge,
        if snap.peak_usvh >= 0.20 { AMBER } else { MINT },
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &GammaSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.stations.get(sel).map_or_else(
        || "-".into(),
        |s| {
            format!(
                "{} {:.3} μSv/h (cos {:.3} + terr {:.3})",
                s.name, s.total_usvh, s.cosmic_usvh, s.terrestrial_usvh
            )
        },
    );
    let txt = format!(
        " MEAN {:.3} μSv/h | PEAK {:.3} μSv/h | {}",
        snap.mean_usvh, snap.peak_usvh, cur
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if snap.peak_usvh >= 0.20 { AMBER } else { MINT }),
    );
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" NaI(Tl) / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &GammaSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 90);
    let sig = holo::sig_hash(&[
        453,
        u64::from(view),
        sel as u64,
        c.zoom as u64,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, 90),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        453,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_scintillator_3d(fb, p, st, snap, sel, phase, c),
            1 => draw_autoradiograph(fb, p, snap, sel, phase),
            _ => draw_decade_caliper(fb, p, snap, sel),
        },
    ) {
        if let Some(s) = snap.stations.get(sel) {
            let txt = format!(
                " {} [{}] | ALT {:.0}m | TOTAL {:.3} μSv/h | COSMIC {:.3} | TERRESTRIAL {:.3} ",
                s.name, s.id, s.altitude_m, s.total_usvh, s.cosmic_usvh, s.terrestrial_usvh
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &txt,
                bold(if s.elevated { CORAL } else { MINT }),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_scintillator_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &GammaSnapshot,
    sel: usize,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.55 + st.camera.yaw_off + phase * 0.3;
    let pitch = (0.34 + st.camera.pitch_off).clamp(0.10, 1.15);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.0,
        Box3D::new(-2.1 / zoom, 2.1 / zoom, -1.4, 1.4, -2.1 / zoom, 2.1 / zoom),
        [24.0, 20.0, 24.0, 24.0],
        fb.w as f32,
        fb.h as f32,
    );
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let dose = snap.stations.get(sel).map_or(0.10, |s| s.total_usvh);
    let norm = ((dose.log10() + 1.5) / 1.5).clamp(0.1, 1.0);
    let col = if dose >= 0.20 {
        alert
    } else if dose >= 0.14 {
        warn
    } else {
        primary
    };
    // Logarithmic decade containment rings around the NaI(Tl) crystal core.
    for (k, r_ring) in [0.95f32, 1.45, 1.95].into_iter().enumerate() {
        let mut prev = stage.pt((r_ring, 0.0, 0.0)).0;
        for s in 1..=36 {
            let a = TAU * s as f32 / 36.0;
            let next = stage.pt((r_ring * a.cos(), 0.0, r_ring * a.sin())).0;
            fb.line_aa(
                prev,
                next,
                if k == 2 { col } else { secondary },
                0.85,
                1.8,
                0.52,
                true,
            );
            prev = next;
        }
    }
    // Translucent 3D NaI(Tl) crystal monolith + inner photomultiplier tube core.
    stage25d::draw_glass_prism(
        fb,
        &stage,
        Box3D::new(-0.55, 0.55, -0.95, 0.95, -0.55, 0.55),
        col,
        text,
        92,
        false,
    );
    stage25d::draw_glass_prism(
        fb,
        &stage,
        Box3D::new(-0.28, 0.28, -0.65, 0.65, -0.28, 0.28),
        text,
        col,
        64,
        false,
    );
    // Stochastic gamma scintillation flashes inside and radiating from crystal!
    let flashes = (6 + (norm * 14.0) as usize).min(20);
    let seed = (phase * 30.0) as u32;
    for k in 0..flashes {
        let h = (k as u32).wrapping_mul(2_654_435_761) ^ seed.wrapping_mul(224_682_251);
        let fx = (((h & 0xFF) as f32 / 255.0) - 0.5) * 1.1;
        let fy = ((((h >> 8) & 0xFF) as f32 / 255.0) - 0.5) * 1.7;
        let fz = ((((h >> 16) & 0xFF) as f32 / 255.0) - 0.5) * 1.1;
        let (pt, _) = stage.pt((fx, fy, fz));
        let (outer, _) = stage.pt((fx * 2.1, fy * 1.3, fz * 2.1));
        fb.line_aa(pt, outer, col, 0.9, 2.5, 0.72, true);
        fb.dot_glow(pt.0, pt.1, text, 2.8, 9.5, 0.95, true);
    }
}

fn draw_autoradiograph(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &GammaSnapshot,
    sel: usize,
    phase: f32,
) {
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.42;
    let dose = snap.stations.get(sel).map_or(0.10, |s| s.total_usvh);
    let grains = (80 + (dose * 650.0) as usize).min(260);
    for k in 0..grains {
        let h = (k as u32).wrapping_mul(1_597_334_677) ^ 0xA5A5_1234;
        let a = ((h & 0xFFFF) as f32 / 65535.0) * TAU + phase * 0.15;
        let r = (((h >> 16) as f32 / 65535.0).powf(0.65)) * rad;
        let px = cx + r * a.cos();
        let py = cy + r * a.sin();
        let col = heat_rgb(pal, (1.0 - r / rad).clamp(0.0, 1.0));
        fb.dot_glow(px, py, col, 1.4, 4.5, 0.78, true);
    }
    fb.ring_aa(cx, cy, rad, color_rgb(pal.edge), 1.1, 2.0, 0.65, false);
}

fn draw_decade_caliper(fb: &mut PixelFb, pal: Palette, snap: &GammaSnapshot, sel: usize) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let alert = color_rgb(pal.alert);
    let n = snap.stations.len().clamp(1, 10);
    let pad = 38.0;
    let w = (fb.w as f32 - pad * 2.0).max(40.0);
    let rh = ((fb.h as f32 - 76.0) / n as f32).clamp(24.0, 76.0);
    for (i, s) in snap.stations.iter().take(n).enumerate() {
        let y = 34.0 + i as f32 * rh;
        let cos_w = ((s.cosmic_usvh / 0.25) * w).clamp(6.0, w * 0.6);
        let ter_w = ((s.terrestrial_usvh / 0.25) * w).clamp(6.0, w * 0.6);
        let alpha = if i == sel { 0.90 } else { 0.62 };
        fill_rect_f(fb, pad, y + 6.0, cos_w, rh * 0.56, secondary, alpha);
        fill_rect_f(
            fb,
            pad + cos_w,
            y + 6.0,
            ter_w,
            rh * 0.56,
            if s.elevated { alert } else { primary },
            alpha,
        );
    }
    let _ = FRAC_PI_2;
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &GammaSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " BfS ODL GAMMA STATIONS", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Station  [A/D] View", fg(MUTED));
    let mut y = 4u16;
    for (i, s) in snap.stations.iter().take(10).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!(
            "{mark}{:<16} {:.3} μSv/h",
            &s.name[..s.name.len().min(16)],
            s.total_usvh
        );
        let l2 = format!(
            "  {}  cos:{:.3} ter:{:.3}",
            s.id, s.cosmic_usvh, s.terrestrial_usvh
        );
        let sty = if s.elevated {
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &GammaSnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        &format!(" GAMMA LAB (ASCII) PEAK {:.3} μSv/h", snap.peak_usvh),
        bold(TEAL),
    );
    for (i, s) in snap
        .stations
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let txt = format!(
            "{} {:<22} TOT {:.3} (COS {:.3} + TER {:.3}) μSv/h",
            if i == sel { ">" } else { " " },
            s.name,
            s.total_usvh,
            s.cosmic_usvh,
            s.terrestrial_usvh
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &txt,
            fg(if s.elevated { CORAL } else { MINT }),
        );
    }
}
