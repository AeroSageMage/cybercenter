//! HOLOCORE v3 MEMPOOL QUARRY (ISOMETRIC HYDRAULIC FEE-STRATA BLOCK-PRESS):
//! Drag-orbit 3D Isometric Hydraulic Block-Press slicing projected next-blocks
//! into glowing fee-rate strata with an animated forging ram, 2.5D fee band
//! spectrogram, and confirmation ETA pressure dials.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, heat_rgb, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::mempool::MempoolSnapshot,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" 3D BLOCK PRESS ", " FEE STRATA ", " TX QUARRY "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> MempoolSnapshot {
    st.snapshots
        .get("mempool")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Mempool(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::mempool::demo_mempool)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("mempool")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Mempool(v) => Some(v.blocks.len()),
            _ => None,
        })
        .unwrap_or(7)
        .max(1)
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 8)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.blocks.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] mempool.space "
    } else {
        " [DEMO] MEMPOOL QUARRY "
    };
    ext_ui::draw_header(
        buf,
        r,
        " MEMPOOL QUARRY / FEE PRESS",
        PILLS,
        c.view % 3,
        badge,
        if snap.fastest_sat >= 40 { AMBER } else { MINT },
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &MempoolSnapshot, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let txt = format!(
        " TIP #{} | FASTEST {} sat/vB | 30m {} sat/vB | 60m {} sat/vB | QUEUED {} BLKS",
        snap.tip_height,
        snap.fastest_sat,
        snap.half_hour_sat,
        snap.hour_sat,
        snap.blocks.len()
    );
    write(buf, row(r, 1), &txt, bold(AMBER));
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" DRAG 3D / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &MempoolSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        446,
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
        446,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_block_press_3d(fb, p, st, snap, sel, phase, c),
            1 => draw_fee_strata(fb, p, snap, sel),
            _ => draw_tx_quarry(fb, p, snap, phase),
        },
    ) {
        if let Some(b) = snap.blocks.get(sel) {
            let s = format!(
                " NEXT BLOCK +{} | {} TXS | {:.2} vMB | MEDIAN {:.1} sat/vB ({:.1}..{:.1}) ",
                b.index + 1,
                b.tx_count,
                b.vbytes as f32 / 1_000_000.0,
                b.median_fee,
                b.min_fee,
                b.max_fee
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(if b.median_fee >= 40.0 { CORAL } else { MINT }),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_block_press_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &MempoolSnapshot,
    sel: usize,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.56 + st.camera.yaw_off;
    let pitch = (0.38 + st.camera.pitch_off).clamp(0.12, 1.15);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.5,
        Box3D::new(-2.8 / zoom, 2.8 / zoom, 0.0, 2.1, -1.2, 1.2),
        [24.0, 24.0, 24.0, 26.0],
        fb.w as f32,
        fb.h as f32,
    );
    let text = color_rgb(pal.text);
    let edge = color_rgb(pal.edge);
    let warn = color_rgb(pal.warn);
    let n = snap.blocks.len().clamp(1, 7);
    // Floor rail track feeding projected blocks into the press.
    for z in [-0.55f32, 0.55] {
        let (a, _) = stage.pt((-2.7, 0.0, z));
        let (b, _) = stage.pt((2.7, 0.0, z));
        fb.line_aa(a, b, edge, 0.9, 1.6, 0.48, false);
    }
    for (i, blk) in snap.blocks.iter().take(n).enumerate() {
        let x = -2.25 + 4.50 * (i as f32 / (n - 1).max(1) as f32);
        let fill = (blk.vbytes as f32 / 1_000_000.0).clamp(0.25, 1.0);
        let total_h = 1.45 * fill;
        let mut y_cur = 0.0f32;
        for (si, &frac) in blk.strata.iter().enumerate() {
            let sh = (total_h * frac).max(0.06);
            let norm = ((blk.median_fee / 70.0) * 0.5 + si as f32 / 10.0).clamp(0.0, 1.0);
            let col = heat_rgb(pal, norm);
            let rim = if i == sel { text } else { col };
            stage25d::draw_glass_prism(
                fb,
                &stage,
                Box3D::new(x - 0.28, x + 0.28, y_cur, y_cur + sh, -0.42, 0.42),
                col,
                rim,
                if i == sel { 128 } else { 88 },
                false,
            );
            y_cur += sh + 0.012;
        }
        // Descending hydraulic forging piston above Next Block #0!
        if i == 0 {
            let press_y = y_cur + 0.14 + (phase * TAU).sin().abs() * 0.24;
            stage25d::draw_glass_prism(
                fb,
                &stage,
                Box3D::new(x - 0.34, x + 0.34, press_y, press_y + 0.14, -0.48, 0.48),
                warn,
                text,
                140,
                false,
            );
            let (p_top, _) = stage.pt((x, press_y + 0.55, 0.0));
            let (p_ram, _) = stage.pt((x, press_y + 0.14, 0.0));
            fb.line_aa(p_top, p_ram, warn, 2.2, 4.5, 0.92, true);
        }
    }
}

fn draw_fee_strata(fb: &mut PixelFb, pal: Palette, snap: &MempoolSnapshot, sel: usize) {
    let pad = 34.0;
    let w = (fb.w as f32 - pad * 2.0).max(40.0);
    let h = (fb.h as f32 - pad * 2.0).max(40.0);
    let n = snap.blocks.len().clamp(1, 7);
    let col_w = w / n as f32;
    for (i, blk) in snap.blocks.iter().take(n).enumerate() {
        let x0 = pad + i as f32 * col_w + 6.0;
        let bw = (col_w - 12.0).max(12.0);
        let mut y = pad + h;
        for (si, &frac) in blk.strata.iter().enumerate() {
            let sh = h * 0.88 * frac * (blk.vbytes as f32 / 1_000_000.0).clamp(0.3, 1.0);
            let col = heat_rgb(
                pal,
                (si as f32 / 5.0 * 0.65 + blk.median_fee / 120.0).clamp(0.0, 1.0),
            );
            fill_rect_f(
                fb,
                x0,
                y - sh,
                bw,
                (sh - 2.0).max(2.0),
                col,
                if i == sel { 0.88 } else { 0.62 },
            );
            y -= sh;
        }
    }
}

fn draw_tx_quarry(fb: &mut PixelFb, pal: Palette, snap: &MempoolSnapshot, phase: f32) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let dials = [
        (fb.w as f32 * 0.22, snap.fastest_sat as f32 / 100.0, alert),
        (fb.w as f32 * 0.50, snap.half_hour_sat as f32 / 100.0, warn),
        (fb.w as f32 * 0.78, snap.hour_sat as f32 / 100.0, primary),
    ];
    let cy = fb.h as f32 * 0.52;
    let rad = (fb.w as f32 * 0.13)
        .min(fb.h as f32 * 0.34)
        .clamp(32.0, 130.0);
    for (i, (cx, frac, col)) in dials.into_iter().enumerate() {
        let f = frac.clamp(0.10, 1.0);
        stage25d::draw_arc_band(
            fb,
            (cx, cy),
            rad * 0.72,
            rad,
            -FRAC_PI_2,
            -FRAC_PI_2 + TAU * f,
            col,
            0.90,
        );
        stage25d::fill_hex_glass(
            fb,
            (cx, cy),
            rad * 0.52,
            phase * TAU * 0.12 * (i as f32 + 1.0),
            col,
            0.24,
        );
        stage25d::draw_hex_ring(
            fb,
            (cx, cy),
            rad * 0.52,
            phase * TAU * 0.12 * (i as f32 + 1.0),
            col,
            1.2,
            3.0,
            0.9,
            true,
        );
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &MempoolSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " PROJECTED MEMPOOL BLOCKS", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Block  [A/D] View", fg(MUTED));
    let mut y = 4u16;
    for (i, b) in snap.blocks.iter().take(9).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!("{mark}BLK +{}  {:>5.1} sat/vB", b.index + 1, b.median_fee);
        let l2 = format!(
            "  {:>4} txs  {:.2} vMB ({:.0}-{:.0})",
            b.tx_count,
            b.vbytes as f32 / 1e6,
            b.min_fee,
            b.max_fee
        );
        let sty = if b.median_fee >= 40.0 {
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &MempoolSnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        &format!(" MEMPOOL QUARRY (ASCII) TIP #{}", snap.tip_height),
        bold(TEAL),
    );
    for (i, b) in snap
        .blocks
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} +{}  {:>5} tx  {:.2} vMB  med={:>5.1} sat/vB  range={:.1}..{:.1}",
            if i == sel { ">" } else { " " },
            b.index + 1,
            b.tx_count,
            b.vbytes as f32 / 1e6,
            b.median_fee,
            b.min_fee,
            b.max_fee
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if b.median_fee >= 40.0 { AMBER } else { MINT }),
        );
    }
}
