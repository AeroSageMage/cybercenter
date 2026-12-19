//! HOLOCORE v3 TOR MESH & ASN CENTRALIZATION CONCENTRATOR:
//! Drag-orbit 3D Counter-Rotating Guard/Middle/Exit Torus with live 3-hop circuit
//! chords, circular family chord wheel, and 3D Nakamoto ASN Sybil-threshold monoliths.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, draw_bezier_conduit, render_holo_pane, split_body},
    focus::FocusEntity,
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::tor_mesh::TorMeshSnapshot,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" 3D ONION TORUS ", " CHORD WHEEL ", " ASN GAUGE "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> TorMeshSnapshot {
    st.snapshots
        .get("tor_mesh")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::TorMesh(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::tor_mesh::demo_tor_mesh)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("tor_mesh")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::TorMesh(v) => Some(v.relays.len()),
            _ => None,
        })
        .unwrap_or(12)
        .max(1)
}

pub(crate) fn focus_for(
    snaps: &dyn crate::model::SnapshotLookup,
    c: ExtCtrl,
    tick: u64,
) -> Option<FocusEntity> {
    let snap = snaps
        .get("tor_mesh")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::TorMesh(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::tor_mesh::demo_tor_mesh);
    let r = snap
        .relays
        .get(c.resolved_item(snap.relays.len(), tick, 90))?;
    if c.flag % 2 == 1 {
        Some(FocusEntity::Asn(r.asn))
    } else {
        Some(FocusEntity::Ip(r.ip.clone()))
    }
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 12)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.relays.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] TOR ONIONOO "
    } else {
        " [DEMO] TOR MESH "
    };
    ext_ui::draw_header(
        buf,
        r,
        " TOR MESH / ASN CONSENSUS",
        PILLS,
        c.view % 3,
        badge,
        if snap.nakamoto_asn <= 2 { AMBER } else { MINT },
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &TorMeshSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.relays.get(sel).map_or_else(
        || "-".into(),
        |rl| {
            format!(
                "{} [{}] AS{} {:.0}Mbps",
                rl.nickname, rl.role, rl.asn, rl.bw_mbps
            )
        },
    );
    let txt = format!(
        " GUARDS {} | EXITS {} | NAKAMOTO-ASN {} | {}",
        snap.guard_count, snap.exit_count, snap.nakamoto_asn, cur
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
    snap: &TorMeshSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 120);
    let sig = holo::sig_hash(&[
        444,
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
        444,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_onion_torus_3d(fb, p, st, snap, sel, phase, c),
            1 => draw_chord_wheel(fb, p, snap, sel, phase),
            _ => draw_asn_gauge(fb, p, snap, phase),
        },
    ) {
        if let Some(rl) = snap.relays.get(sel) {
            let s = format!(
                " {} [{}] | {} ({}) | AS{} {} | {:.0} Mbps ",
                rl.nickname, rl.role, rl.ip, rl.country, rl.asn, rl.as_name, rl.bw_mbps
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(if rl.role == "EXIT" { CORAL } else { MINT }),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn role_rgb(role: &str, pal: Palette) -> [u8; 3] {
    match role {
        "EXIT" => color_rgb(pal.alert),
        "MIDDLE" => color_rgb(pal.secondary),
        _ => color_rgb(pal.primary),
    }
}

fn relay_pos_3d(role: &str, role_idx: usize, role_total: usize, phase: f32) -> (f32, f32, f32) {
    let (rad, tilt, dir) = match role {
        "GUARD" => (2.15f32, -0.18f32, 1.0f32),
        "MIDDLE" => (1.50, 0.72, -1.2),
        _ => (0.90, -0.62, 1.6),
    };
    let a = phase * TAU * 0.25 * dir + TAU * role_idx as f32 / role_total.max(1) as f32;
    let x = rad * a.cos();
    let z = rad * a.sin();
    let y = z * tilt.sin();
    (x, y, z * tilt.cos())
}

fn draw_onion_torus_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &TorMeshSnapshot,
    sel: usize,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.42 + st.camera.yaw_off;
    let pitch = (0.32 + st.camera.pitch_off).clamp(-0.6, 1.25);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.2,
        Box3D::new(
            -2.25 / zoom,
            2.25 / zoom,
            -1.55,
            1.55,
            -2.25 / zoom,
            2.25 / zoom,
        ),
        [24.0, 20.0, 24.0, 24.0],
        fb.w as f32,
        fb.h as f32,
    );
    let text = color_rgb(pal.text);
    for (rad, tilt, role) in [
        (2.15, -0.18, "GUARD"),
        (1.50, 0.72, "MIDDLE"),
        (0.90, -0.62, "EXIT"),
    ] {
        let col = role_rgb(role, pal);
        draw_tilted_ring_3d(fb, &stage, rad, tilt, col);
        draw_tilted_ring_3d(fb, &stage, rad * 0.94, tilt, stage25d::scale_rgb(col, 0.45));
    }
    let slice = &snap.relays[..snap.relays.len().min(18)];
    let g_tot = slice.iter().filter(|r| r.role == "GUARD").count().max(1);
    let m_tot = slice.iter().filter(|r| r.role == "MIDDLE").count().max(1);
    let e_tot = slice.iter().filter(|r| r.role == "EXIT").count().max(1);
    let (mut gi, mut mi, mut ei) = (0usize, 0usize, 0usize);
    let (mut guards, mut mids, mut exits) = (Vec::new(), Vec::new(), Vec::new());
    for (i, rl) in slice.iter().enumerate() {
        let (r_idx, r_tot) = match rl.role {
            "GUARD" => {
                gi += 1;
                (gi - 1, g_tot)
            }
            "MIDDLE" => {
                mi += 1;
                (mi - 1, m_tot)
            }
            _ => {
                ei += 1;
                (ei - 1, e_tot)
            }
        };
        let (pt, _) = stage.pt(relay_pos_3d(rl.role, r_idx, r_tot, phase));
        let col = role_rgb(rl.role, pal);
        let focused = i == sel;
        fb.dot_glow(
            pt.0,
            pt.1,
            if focused { text } else { col },
            if focused { 5.5 } else { 3.4 },
            12.0,
            0.96,
            true,
        );
        if focused {
            fb.ring_aa(pt.0, pt.1, 14.0, text, 1.3, 3.2, 0.94, true);
        }
        match rl.role {
            "GUARD" => guards.push(pt),
            "MIDDLE" => mids.push(pt),
            _ => exits.push(pt),
        }
    }
    let circuits = guards.len().min(mids.len()).min(exits.len()).min(5);
    for k in 0..circuits {
        let g = guards[k];
        let m = mids[(k + 1) % mids.len()];
        let e = exits[(k + 2) % exits.len()];
        stage25d::draw_conduit_pulse(
            fb,
            &[g, m, e],
            color_rgb(pal.primary),
            text,
            phase * 1.6 + k as f32 * 0.2,
            3,
            1.35,
        );
    }
}

fn draw_tilted_ring_3d(fb: &mut PixelFb, stage: &StageBox25, rad: f32, tilt: f32, col: [u8; 3]) {
    const SEGS: usize = 48;
    let pt_at = |s: usize| {
        let a = TAU * s as f32 / SEGS as f32;
        let z = rad * a.sin();
        stage.pt((rad * a.cos(), z * tilt.sin(), z * tilt.cos()))
    };
    let (mut prev, _) = pt_at(0);
    for s in 1..=SEGS {
        let (next, dz) = pt_at(s);
        let fade = stage.fade(dz);
        fb.line_aa(prev, next, col, 1.15, 2.4, 0.72 * fade, true);
        prev = next;
    }
}

fn draw_chord_wheel(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &TorMeshSnapshot,
    sel: usize,
    phase: f32,
) {
    let text = color_rgb(pal.text);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.40;
    let n = snap.relays.len().clamp(2, 16);
    let mut pts = Vec::with_capacity(n);
    for (i, rl) in snap.relays.iter().take(n).enumerate() {
        let a = -FRAC_PI_2 + TAU * i as f32 / n as f32;
        let col = role_rgb(rl.role, pal);
        let span = (TAU / n as f32 * 0.78).min(0.45);
        stage25d::draw_arc_band(
            fb,
            (cx, cy),
            rad * 0.88,
            rad,
            a - span * 0.5,
            a + span * 0.5,
            col,
            if i == sel { 0.95 } else { 0.65 },
        );
        pts.push((cx + rad * 0.86 * a.cos(), cy + rad * 0.86 * a.sin()));
    }
    for i in 0..n {
        let j = (i + n / 3 + 1) % n;
        let col = role_rgb(snap.relays[i].role, pal);
        let focused = i == sel || j == sel;
        draw_bezier_conduit(
            fb,
            pts[i],
            (cx, cy),
            (cx, cy),
            pts[j],
            col,
            text,
            phase + i as f32 * 0.08,
            if focused { 3 } else { 1 },
            if focused { 1.6 } else { 0.8 },
            if focused { 0.92 } else { 0.35 },
        );
    }
}

fn draw_asn_gauge(fb: &mut PixelFb, pal: Palette, snap: &TorMeshSnapshot, _phase: f32) {
    let stage = StageBox25::fit(
        0.52,
        0.36,
        6.0,
        Box3D::new(-2.2, 2.2, 0.0, 1.6, -1.0, 1.0),
        [30.0, 24.0, 30.0, 26.0],
        fb.w as f32,
        fb.h as f32,
    );
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    // 33% Sybil threshold reference line across the stage.
    let (ta, _) = stage.pt((-2.1, 0.99, 0.0));
    let (tb, _) = stage.pt((2.1, 0.99, 0.0));
    fb.line_aa(ta, tb, alert, 1.3, 3.5, 0.85, true);
    let n = snap.asn_shares.len().clamp(1, 8);
    for (i, a) in snap.asn_shares.iter().take(n).enumerate() {
        let x = -1.7 + 3.4 * (i as f32 / (n - 1).max(1) as f32);
        let h = (a.share_pct / 33.3).clamp(0.12, 1.5);
        let col = if a.share_pct >= 20.0 {
            alert
        } else if a.share_pct >= 12.0 {
            warn
        } else {
            primary
        };
        stage25d::draw_glass_prism(
            fb,
            &stage,
            Box3D::new(x - 0.16, x + 0.16, 0.0, h, -0.32, 0.32),
            col,
            text,
            114,
            false,
        );
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &TorMeshSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " TOR RELAYS & ASN SHARE", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Relay  [F] IP/ASN", fg(MUTED));
    let mut y = 4u16;
    for (i, rl) in snap.relays.iter().take(11).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!(
            "{mark}{:<14} {:<6} {}",
            &rl.nickname[..rl.nickname.len().min(14)],
            rl.role,
            rl.country
        );
        let l2 = format!("  AS{:<6} {:>5.0}Mbps {}", rl.asn, rl.bw_mbps, rl.ip);
        let sty = if rl.role == "EXIT" {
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &TorMeshSnapshot, sel: usize) {
    write(buf, row(r, 0), " TOR MESH (ASCII FALLBACK)", bold(TEAL));
    for (i, rl) in snap
        .relays
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<15} {:<6} {} AS{:<6} {:>6.0}Mbps {}",
            if i == sel { ">" } else { " " },
            rl.nickname,
            rl.role,
            rl.country,
            rl.asn,
            rl.bw_mbps,
            rl.ip
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if rl.role == "EXIT" { CORAL } else { MINT }),
        );
    }
}
