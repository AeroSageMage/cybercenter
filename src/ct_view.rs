//! HOLOCORE v3 CT FRONTIER (CERTIFICATE TRANSPARENCY MERKLE PYRAMID & HOMOGLYPH WATCH):
//! Drag-orbit 3D Illuminated Binary Merkle Hash Pyramid with animated leaf-to-STH
//! inclusion audit beams, 2.5D Rotary CA Issuance Press, and `xn--` Homoglyph Watch.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, render_holo_pane, split_body},
    focus::FocusEntity,
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::ct_logs::CtFrontierSnapshot,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" 3D MERKLE TREE ", " ISSUANCE PRESS ", " HOMOGLYPH WATCH "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> CtFrontierSnapshot {
    st.snapshots
        .get("ct_frontier")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::CtFrontier(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::ct_logs::demo_ct)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("ct_frontier")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::CtFrontier(v) => Some(v.certs.len()),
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
        .get("ct_frontier")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::CtFrontier(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::ct_logs::demo_ct);
    let cert = snap
        .certs
        .get(c.resolved_item(snap.certs.len(), tick, 90))?;
    Some(FocusEntity::Domain(cert.domain.clone()))
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 10)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.certs.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] RFC 6962 STH "
    } else {
        " [DEMO] CT FRONTIER "
    };
    ext_ui::draw_header(
        buf,
        r,
        " CT FRONTIER / MERKLE STH",
        PILLS,
        c.view % 3,
        badge,
        if snap.homoglyph_hits > 0 { CORAL } else { MINT },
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &CtFrontierSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap
        .certs
        .get(sel)
        .map_or_else(|| "-".into(), |ct| format!("{} [{}]", ct.domain, ct.issuer));
    let txt = format!(
        " TREE LEAVES {:.2}B | LOGS {} | WATCH HITS {} | {}",
        snap.total_trees as f64 / 1e9,
        snap.logs.len(),
        snap.homoglyph_hits,
        cur
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if snap.homoglyph_hits > 0 { AMBER } else { MINT }),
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
    snap: &CtFrontierSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 108);
    let sig = holo::sig_hash(&[
        445,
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
        445,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_merkle_pyramid(fb, p, st, snap, sel, phase, c),
            1 => draw_issuance_press(fb, p, snap, phase),
            _ => draw_homoglyph_chamber(fb, p, snap, sel),
        },
    ) {
        if let Some(ct) = snap.certs.get(sel) {
            let tag = if ct.watch_hit {
                "HOMOGLYPH ALERT!"
            } else {
                "VERIFIED LEAF"
            };
            let s = format!(
                " {} | ISSUER {} | SANs {} | LOG {} | {} ",
                ct.domain, ct.issuer, ct.san_count, ct.log_name, tag
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(if ct.watch_hit { CORAL } else { MINT }),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_merkle_pyramid(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &CtFrontierSnapshot,
    sel: usize,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.55 + st.camera.yaw_off + phase * 0.25;
    let pitch = (0.36 + st.camera.pitch_off).clamp(0.10, 1.15);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.2,
        Box3D::new(-2.1 / zoom, 2.1 / zoom, 0.0, 2.5, -2.1 / zoom, 2.1 / zoom),
        [26.0, 22.0, 26.0, 26.0],
        fb.w as f32,
        fb.h as f32,
    );
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let hot = snap.certs.get(sel).is_some_and(|x| x.watch_hit);
    // 6 tiered glowing glass Merkle tree slabs converging to the STH Apex Crystal.
    for tier in 0..6 {
        let frac = tier as f32 / 5.0;
        let half = 1.85 * (1.0 - frac * 0.84);
        let y0 = tier as f32 * 0.39;
        let col = if hot && tier >= 4 {
            alert
        } else {
            stage25d::lerp_rgb(secondary, primary, frac)
        };
        stage25d::draw_glass_prism(
            fb,
            &stage,
            Box3D::new(-half, half, y0, y0 + 0.24, -half, half),
            col,
            text,
            (58.0 + frac * 64.0) as u32,
            false,
        );
    }
    // Illuminated inclusion-proof audit path climbing from leaf corner to STH apex!
    let mut path = Vec::with_capacity(6);
    for tier in 0..6 {
        let frac = tier as f32 / 5.0;
        let half = 1.85 * (1.0 - frac * 0.84) * 0.72;
        let sign = if (sel + tier).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        let (pt, _) = stage.pt((half * sign, tier as f32 * 0.39 + 0.12, half * 0.5));
        path.push(pt);
    }
    let beam_col = if hot { alert } else { warn };
    stage25d::draw_conduit_pulse(fb, &path, beam_col, text, phase * 1.8, 4, 1.8);
    if let Some(&(ax, ay)) = path.last() {
        fb.dot_glow(ax, ay, beam_col, 6.0, 22.0, 0.96, true);
    }
}

fn draw_issuance_press(fb: &mut PixelFb, pal: Palette, snap: &CtFrontierSnapshot, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.40;
    let total_rate: f32 = snap
        .logs
        .iter()
        .map(|l| l.rate_per_sec)
        .sum::<f32>()
        .max(1.0);
    let cols = [primary, secondary, warn, primary, alert];
    let mut a = -FRAC_PI_2 + phase * TAU * 0.12;
    for (i, log) in snap.logs.iter().enumerate() {
        let span = TAU * (log.rate_per_sec / total_rate);
        stage25d::draw_arc_band(
            fb,
            (cx, cy),
            rad * 0.62,
            rad * 0.96,
            a,
            a + span - 0.04,
            cols[i % cols.len()],
            0.85,
        );
        a += span;
    }
    stage25d::draw_sweep_wedge(
        fb,
        (cx, cy),
        rad * 0.58,
        rad * 0.58,
        phase * TAU,
        0.65,
        primary,
        0.38,
    );
    stage25d::fill_hex_glass(fb, (cx, cy), rad * 0.28, -phase * TAU * 0.2, primary, 0.25);
    stage25d::draw_hex_ring(
        fb,
        (cx, cy),
        rad * 0.28,
        -phase * TAU * 0.2,
        primary,
        1.4,
        3.5,
        0.95,
        true,
    );
}

fn draw_homoglyph_chamber(fb: &mut PixelFb, pal: Palette, snap: &CtFrontierSnapshot, sel: usize) {
    let primary = color_rgb(pal.primary);
    let alert = color_rgb(pal.alert);
    let warn = color_rgb(pal.warn);
    let n = snap.certs.len().clamp(1, 10);
    let rh = ((fb.h as f32 - 70.0) / n as f32).clamp(24.0, 80.0);
    for (i, ct) in snap.certs.iter().take(n).enumerate() {
        let y = 32.0 + i as f32 * rh;
        let risk = if ct.watch_hit {
            0.92
        } else if ct.san_count >= 8 {
            0.52
        } else {
            0.22
        };
        let col = if ct.watch_hit {
            alert
        } else if risk > 0.4 {
            warn
        } else {
            primary
        };
        let bw = (fb.w as f32 - 80.0) * risk;
        fill_rect_f(
            fb,
            36.0,
            y + 6.0,
            bw,
            rh * 0.56,
            col,
            if i == sel { 0.88 } else { 0.48 },
        );
        fb.dot_glow(36.0 + bw, y + 6.0 + rh * 0.28, col, 3.0, 9.0, 0.92, true);
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &CtFrontierSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " CT ISSUANCE & WATCHLIST", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Cert  [A/D] View", fg(MUTED));
    let mut y = 4u16;
    for (i, ct) in snap.certs.iter().take(10).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let tag = if ct.watch_hit { "ALERT" } else { "OK   " };
        let l1 = format!("{mark}{:<22} {tag}", &ct.domain[..ct.domain.len().min(22)]);
        let l2 = format!(
            "  {:<17} SAN:{}",
            &ct.issuer[..ct.issuer.len().min(17)],
            ct.san_count
        );
        let sty = if ct.watch_hit {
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &CtFrontierSnapshot, sel: usize) {
    write(buf, row(r, 0), " CT FRONTIER (ASCII FALLBACK)", bold(TEAL));
    for (i, ct) in snap
        .certs
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<30} {:<18} SAN={:<2} {}",
            if i == sel { ">" } else { " " },
            ct.domain,
            ct.issuer,
            ct.san_count,
            if ct.watch_hit { "[HOMOGLYPH]" } else { "" }
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if ct.watch_hit { CORAL } else { MINT }),
        );
    }
}
