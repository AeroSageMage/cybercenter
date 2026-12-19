//! HOLOCORE v3 PATCH GRAVITY (CISA KEV + FIRST EPSS):
//! Drag-orbit 3D Stepped Exploitation Gravity Well descending into a Zero-Day
//! Singularity, Machined Vulnerability Munitions Rack, and EPSS Pareto Matrix.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::kev::{KevEntry, PatchGravitySnapshot},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::TAU;

const PILLS: [&str; 3] = [" 3D GRAVITY WELL ", " MUNITIONS RACK ", " EPSS MATRIX "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> PatchGravitySnapshot {
    st.snapshots
        .get("patch_gravity")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::PatchGravity(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::kev::demo_kev)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("patch_gravity")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::PatchGravity(v) => Some(v.items.len()),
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
    let sel = c.resolved_item(snap.items.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] CISA KEV + EPSS "
    } else {
        " [DEMO] PATCH GRAVITY "
    };
    ext_ui::draw_header(
        buf,
        r,
        " PATCH GRAVITY / KEV+EPSS",
        PILLS,
        c.view % 3,
        badge,
        if snap.ransomware_count > 0 {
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &PatchGravitySnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.items.get(sel).map_or_else(
        || "-".into(),
        |k| format!("{} {} EPSS={:.1}%", k.cve, k.vendor, k.epss * 100.0),
    );
    let txt = format!(
        " CATALOG {} | RANSOMWARE {} | {}",
        snap.catalog_total, snap.ransomware_count, cur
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
    snap: &PatchGravitySnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 120);
    let sig = holo::sig_hash(&[
        443,
        u64::from(view),
        sel as u64,
        c.zoom as u64,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, 120),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        443,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_gravity_well(fb, p, st, snap, sel, phase, c),
            1 => draw_munitions_rack(fb, p, snap, sel, phase),
            _ => draw_epss_matrix(fb, p, snap, sel, phase),
        },
    ) {
        if let Some(k) = snap.items.get(sel) {
            let rw = if k.ransomware {
                "RANSOMWARE KNOWN"
            } else {
                "ACTIVE EXPLOIT"
            };
            let s = format!(
                " {} | {} {} | EPSS {:.1}% (P{:.1}) | DUE {} | {} ",
                k.cve,
                k.vendor,
                k.product,
                k.epss * 100.0,
                k.percentile * 100.0,
                k.due_date,
                rw
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(if k.ransomware { CORAL } else { AMBER }),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_funnel_grid(fb: &mut PixelFb, stage: &StageBox25, primary: [u8; 3], alert: [u8; 3]) {
    for k in 0..10 {
        let t = k as f32 / 9.0;
        let rad = 0.28 + t * 2.02;
        let y = 1.35 - 3.35 * (1.0 - t).powf(1.65);
        let col = stage25d::lerp_rgb(alert, primary, t);
        let hw = if k == 0 { 1.6 } else { 0.9 };
        draw_ring_3d(fb, stage, y, rad, col, hw, 0.38 + (1.0 - t) * 0.54);
    }
    for spoke in 0..10 {
        let a = TAU * spoke as f32 / 10.0;
        let mut prev = stage.pt((2.30 * a.cos(), 1.35, 2.30 * a.sin())).0;
        for k in 1..=9 {
            let t = 1.0 - k as f32 / 9.0;
            let rad = 0.28 + t * 2.02;
            let y = 1.35 - 3.35 * (1.0 - t).powf(1.65);
            let next = stage.pt((rad * a.cos(), y, rad * a.sin())).0;
            fb.line_aa(
                prev,
                next,
                stage25d::scale_rgb(primary, 0.55),
                0.7,
                0.0,
                0.38,
                false,
            );
            prev = next;
        }
    }
}

fn draw_gravity_well(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &PatchGravitySnapshot,
    sel: usize,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.45 + st.camera.yaw_off;
    let pitch = (0.28 + st.camera.pitch_off).clamp(0.08, 1.15);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.2,
        Box3D::new(
            -2.3 / zoom,
            2.3 / zoom,
            -2.05,
            1.45,
            -2.3 / zoom,
            2.3 / zoom,
        ),
        [24.0, 18.0, 24.0, 22.0],
        fb.w as f32,
        fb.h as f32,
    );
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    draw_funnel_grid(fb, &stage, primary, alert);
    let (core, _) = stage.pt((0.0, -2.00, 0.0));
    fb.dot_glow(
        core.0,
        core.1,
        alert,
        8.0,
        32.0 + (phase * TAU).sin().abs() * 12.0,
        0.96,
        true,
    );
    let n = snap.items.len().clamp(1, 14);
    for (i, item) in snap.items.iter().take(n).enumerate() {
        let t = (1.0 - item.epss).clamp(0.02, 0.96).powf(0.42);
        let rad = 0.34 + t * 1.92;
        let y = 1.35 - 3.35 * (1.0 - t).powf(1.65) + 0.14;
        let a = phase * TAU * (0.35 + item.epss * 0.5) + i as f32 * TAU / n as f32;
        let (pt, _) = stage.pt((rad * a.cos(), y, rad * a.sin()));
        let col = kev_rgb(item, primary, warn, alert);
        let focused = i == sel;
        fb.line_aa(
            pt,
            core,
            col,
            if focused { 1.4 } else { 0.7 },
            2.2,
            if focused { 0.85 } else { 0.28 },
            true,
        );
        fb.dot_glow(
            pt.0,
            pt.1,
            if focused { text } else { col },
            if focused { 5.6 } else { 3.5 },
            13.0,
            0.96,
            true,
        );
        if item.ransomware || focused {
            fb.ring_aa(
                pt.0,
                pt.1,
                if focused { 16.0 } else { 10.5 },
                col,
                1.2,
                3.2,
                0.92,
                true,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_ring_3d(
    fb: &mut PixelFb,
    stage: &StageBox25,
    y: f32,
    rad: f32,
    col: [u8; 3],
    hw: f32,
    alpha: f32,
) {
    const SEGS: usize = 36;
    let mut prev = stage.pt((rad, y, 0.0)).0;
    for s in 1..=SEGS {
        let a = TAU * s as f32 / SEGS as f32;
        let next = stage.pt((rad * a.cos(), y, rad * a.sin())).0;
        fb.line_aa(prev, next, col, hw, hw * 2.0, alpha, true);
        prev = next;
    }
}

fn kev_rgb(k: &KevEntry, p: [u8; 3], w: [u8; 3], a: [u8; 3]) -> [u8; 3] {
    if k.ransomware {
        a
    } else if k.epss >= 0.80 {
        w
    } else {
        p
    }
}

fn draw_munitions_rack(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &PatchGravitySnapshot,
    sel: usize,
    _phase: f32,
) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let edge = color_rgb(pal.edge);
    let n = snap.items.len().clamp(1, 10);
    let margin = 36.0;
    let slot_w = (fb.w as f32 - margin * 2.0) / n as f32;
    let top_y = 44.0;
    let bot_y = fb.h as f32 - 52.0;
    let full_h = (bot_y - top_y).max(40.0);
    for (i, item) in snap.items.iter().take(n).enumerate() {
        let x0 = margin + i as f32 * slot_w + slot_w * 0.14;
        let cw = (slot_w * 0.72).max(16.0);
        let col = kev_rgb(item, primary, warn, alert);
        let fill_h = (full_h * item.epss.clamp(0.08, 1.0)).max(12.0);
        // Cartridge glass casing
        fill_rect_f(
            fb,
            x0,
            top_y,
            cw,
            full_h,
            stage25d::scale_rgb(edge, 0.35),
            0.45,
        );
        // Glowing EPSS charge fill
        fill_rect_f(
            fb,
            x0 + 3.0,
            bot_y - fill_h,
            cw - 6.0,
            fill_h,
            col,
            if i == sel { 0.88 } else { 0.62 },
        );
        let rim = if i == sel { text } else { col };
        fb.line_aa((x0, top_y), (x0 + cw, top_y), rim, 1.4, 2.5, 0.9, true);
        fb.line_aa(
            (x0, bot_y - fill_h),
            (x0 + cw, bot_y - fill_h),
            text,
            1.2,
            3.0,
            0.92,
            true,
        );
        if item.ransomware {
            fb.dot_glow(x0 + cw * 0.5, top_y - 12.0, alert, 3.5, 10.0, 0.95, true);
        }
    }
}

fn draw_epss_matrix(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &PatchGravitySnapshot,
    sel: usize,
    _phase: f32,
) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let grid = color_rgb(pal.grid);
    let pad = 44.0;
    let w = (fb.w as f32 - pad * 2.0).max(40.0);
    let h = (fb.h as f32 - pad * 2.0).max(40.0);
    for k in 0..=4 {
        let x = pad + w * k as f32 / 4.0;
        let y = pad + h * k as f32 / 4.0;
        fb.line_aa((x, pad), (x, pad + h), grid, 0.6, 0.0, 0.4, false);
        fb.line_aa((pad, y), (pad + w, y), grid, 0.6, 0.0, 0.4, false);
    }
    let n = snap.items.len().clamp(1, 16);
    for (i, it) in snap.items.iter().take(n).enumerate() {
        let px = pad + w * (i as f32 + 0.5) / n as f32;
        let py = pad + h * (1.0 - it.epss.clamp(0.02, 0.99));
        let col = kev_rgb(it, primary, warn, alert);
        fb.dot_glow(
            px,
            py,
            col,
            if i == sel { 6.0 } else { 3.5 },
            14.0,
            0.95,
            true,
        );
        if i == sel {
            fb.line_aa((pad, py), (pad + w, py), col, 0.9, 2.0, 0.65, true);
            fb.line_aa((px, pad), (px, pad + h), col, 0.9, 2.0, 0.65, true);
        }
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &PatchGravitySnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " CISA KEV + FIRST EPSS", bold(TEAL));
    write(
        buf,
        row(r, 1),
        " [W/S] CVE  [A/D] View  [T] Lock",
        fg(MUTED),
    );
    let mut y = 4u16;
    for (i, k) in snap.items.iter().take(10).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let rw = if k.ransomware { "RW!" } else { "   " };
        let l1 = format!("{mark}{:<14} {:>4.0}% {rw}", k.cve, k.epss * 100.0);
        let l2 = format!(
            "  {} {}",
            &k.vendor[..k.vendor.len().min(12)],
            &k.product[..k.product.len().min(14)]
        );
        let sty = if k.ransomware {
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &PatchGravitySnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        " PATCH GRAVITY (ASCII FALLBACK)",
        bold(TEAL),
    );
    for (i, k) in snap
        .items
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<15} {:<12} EPSS {:>5.1}% DUE {} {}",
            if i == sel { ">" } else { " " },
            k.cve,
            k.vendor,
            k.epss * 100.0,
            k.due_date,
            if k.ransomware { "[RANSOMWARE]" } else { "" }
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if k.ransomware { CORAL } else { MINT }),
        );
    }
}
