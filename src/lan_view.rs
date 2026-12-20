//! HOLOCORE v3 LAN REEF (PASSIVE L2/ARP NEIGHBOR CENSUS):
//! Drag-orbit 3D tilted hexagonal subnet floor with extruded device pylons,
//! gateway monolith, orbiting service glyphs & new-MAC sonar ping rings,
//! plus polar neighbor radar and IEEE OUI vendor ledger.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, render_holo_pane, split_body},
    focus::{self, FocusEntity},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::lan::{LanDevice, LanSnapshot},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::{
    collections::BTreeMap,
    f32::consts::{FRAC_PI_2, TAU},
};

const PILLS: [&str; 3] = [" 3D SUBNET FLOOR ", " NEIGHBOR RADAR ", " OUI LEDGER "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> LanSnapshot {
    st.snapshots
        .get("lan_reef")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::LanReef(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::lan::demo_lan)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("lan_reef")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::LanReef(v) => Some(v.devices.len()),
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
        .get("lan_reef")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::LanReef(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::lan::demo_lan);
    let d = snap
        .devices
        .get(c.resolved_item(snap.devices.len(), tick, 90))?;
    Some(FocusEntity::Ip(d.ip.clone()))
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 12)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.devices.len(), st.tick, 90);
    let unseen = snap.devices.iter().filter(|d| d.newly_seen).count();
    let badge = if snap.live {
        " [LIVE] /proc/net/arp "
    } else {
        " [DEMO] LAN REEF "
    };
    ext_ui::draw_header(
        buf,
        r,
        " LAN REEF / L2 TOPOLOGY",
        PILLS,
        c.view % 3,
        badge,
        if unseen > 0 { CORAL } else { MINT },
    );
    draw_subbar(buf, r, &snap, sel, unseen, c);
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

fn draw_subbar(
    buf: &mut Buffer,
    r: Rect,
    snap: &LanSnapshot,
    sel: usize,
    unseen: usize,
    c: ExtCtrl,
) {
    if r.height < 3 {
        return;
    }
    let cur = snap.devices.get(sel).map_or_else(
        || "-".into(),
        |d| format!("{} [{}] {}", d.ip, d.vendor, d.mac),
    );
    let txt = format!(
        " HOSTS {} | NEW MACS {} | {}",
        snap.devices.len(),
        unseen,
        cur
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if unseen > 0 { CORAL } else { MINT }),
    );
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" PASSIVE ARP / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &LanSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        439,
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
        439,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_subnet_3d(fb, p, st, snap, sel, phase, c),
            1 => draw_neighbor_radar(fb, p, snap, sel, phase),
            _ => draw_oui_ledger(fb, p, snap, phase),
        },
    ) {
        overlay_labels(buf, r, snap, sel);
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn device_color(d: &LanDevice, pal: Palette) -> [u8; 3] {
    if d.newly_seen {
        color_rgb(pal.alert)
    } else if d.is_gateway {
        color_rgb(pal.warn)
    } else if d.iface.starts_with("wl") {
        color_rgb(pal.secondary)
    } else {
        color_rgb(pal.primary)
    }
}

fn device_xz(d: &LanDevice, i: usize, n: usize) -> (f32, f32) {
    if d.is_gateway {
        return (0.0, 0.0);
    }
    let ring = if d.iface.starts_with("wl") {
        1.85
    } else if d.iface.starts_with("vir") {
        1.45
    } else {
        1.15
    };
    let a = TAU * i as f32 / n as f32;
    (ring * a.cos(), ring * a.sin())
}

fn pylon_dims(d: &LanDevice, i: usize) -> (f32, f32) {
    let h = if d.is_gateway {
        1.35
    } else if d.newly_seen {
        1.05
    } else {
        0.55 + (i % 3) as f32 * 0.16
    };
    let half = if d.is_gateway { 0.24 } else { 0.16 };
    (h, half)
}

fn draw_subnet_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &LanSnapshot,
    sel: usize,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.56 + st.camera.yaw_off;
    let pitch = (0.48 + st.camera.pitch_off).clamp(0.15, 1.25);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.2,
        Box3D::new(-2.4 / zoom, 2.4 / zoom, -0.2, 1.7, -2.4 / zoom, 2.4 / zoom),
        [24.0, 22.0, 24.0, 22.0],
        fb.w as f32,
        fb.h as f32,
    );
    let text = color_rgb(pal.text);
    draw_hex_floor_3d(fb, &stage, color_rgb(pal.grid), color_rgb(pal.edge));
    let n = snap.devices.len().clamp(1, 14);
    let (gw_xy, _) = stage.pt((0.0, 0.25, 0.0));
    for (i, d) in snap.devices.iter().take(n).enumerate() {
        let (x, z) = device_xz(d, i, n);
        let col = device_color(d, pal);
        let focused = i == sel || focus::active_matches_ip(&d.ip);
        if !d.is_gateway {
            let (p_xy, _) = stage.pt((x, 0.06, z));
            let hw = if focused { 1.4 } else { 0.8 };
            stage25d::draw_conduit_pulse(
                fb,
                &[gw_xy, p_xy],
                col,
                text,
                phase + i as f32 * 0.14,
                2,
                hw,
            );
        }
        let (h, half) = pylon_dims(d, i);
        let rim = if focused { text } else { col };
        let alpha = if focused { 130 } else { 88 };
        stage25d::draw_glass_prism(
            fb,
            &stage,
            Box3D::new(x - half, x + half, 0.0, h, z - half, z + half),
            col,
            rim,
            alpha,
            false,
        );
        let (top_xy, _) = stage.pt((x, h + 0.14, z));
        fb.dot_glow(
            top_xy.0,
            top_xy.1,
            col,
            if focused { 3.2 } else { 2.0 },
            7.0,
            0.95,
            true,
        );
        if d.newly_seen {
            draw_sonar_ring_3d(fb, &stage, x, z, col, phase);
        }
    }
}

fn draw_hex_floor_3d(fb: &mut PixelFb, stage: &StageBox25, grid: [u8; 3], edge: [u8; 3]) {
    for r in [0.75f32, 1.45, 2.15] {
        let mut prev = stage.pt((r, 0.0, 0.0)).0;
        for k in 1..=6 {
            let a = TAU * k as f32 / 6.0;
            let next = stage.pt((r * a.cos(), 0.0, r * a.sin())).0;
            fb.line_aa(
                prev,
                next,
                if r > 2.0 { edge } else { grid },
                0.75,
                0.0,
                0.55,
                false,
            );
            prev = next;
        }
    }
    for k in 0..6 {
        let a = TAU * k as f32 / 6.0;
        let (a_pt, _) = stage.pt((0.0, 0.0, 0.0));
        let (b_pt, _) = stage.pt((2.15 * a.cos(), 0.0, 2.15 * a.sin()));
        fb.line_aa(a_pt, b_pt, grid, 0.6, 0.0, 0.35, false);
    }
}

fn draw_sonar_ring_3d(
    fb: &mut PixelFb,
    stage: &StageBox25,
    x: f32,
    z: f32,
    col: [u8; 3],
    phase: f32,
) {
    let rad = 0.25 + (phase * 1.5).fract() * 0.65;
    let alpha = (1.0 - (phase * 1.5).fract()).clamp(0.15, 0.95);
    let mut prev = stage.pt((x + rad, 0.04, z)).0;
    for k in 1..=16 {
        let a = TAU * k as f32 / 16.0;
        let next = stage.pt((x + rad * a.cos(), 0.04, z + rad * a.sin())).0;
        fb.line_aa(prev, next, col, 1.3, 3.2, alpha, true);
        prev = next;
    }
}

fn draw_neighbor_radar(fb: &mut PixelFb, pal: Palette, snap: &LanSnapshot, sel: usize, phase: f32) {
    let primary = color_rgb(pal.primary);
    let grid = color_rgb(pal.grid);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.52);
    let rad = (fb.w.min(fb.h) as f32) * 0.40;
    for f in [0.33, 0.66, 1.0] {
        fb.ring_aa(cx, cy, rad * f, grid, 0.8, 0.0, 0.5, false);
    }
    stage25d::draw_sweep_wedge(fb, (cx, cy), rad, rad, phase * TAU, 0.65, primary, 0.35);
    let n = snap.devices.len().clamp(1, 16);
    for (i, d) in snap.devices.iter().take(n).enumerate() {
        let rr = if d.is_gateway {
            0.0
        } else if d.iface.starts_with("wl") {
            rad * 0.86
        } else if d.iface.starts_with("vir") {
            rad * 0.62
        } else {
            rad * 0.38
        };
        let a = -FRAC_PI_2 + TAU * i as f32 / n as f32;
        let px = cx + rr * a.cos();
        let py = cy + rr * a.sin();
        let col = device_color(d, pal);
        fb.dot_glow(
            px,
            py,
            col,
            if i == sel { 4.0 } else { 2.4 },
            9.0,
            0.95,
            true,
        );
        if d.newly_seen {
            fb.ring_aa(
                px,
                py,
                9.0 + (phase * TAU).sin().abs() * 7.0,
                col,
                1.2,
                3.0,
                0.9,
                true,
            );
        }
    }
}

fn draw_oui_ledger(fb: &mut PixelFb, pal: Palette, snap: &LanSnapshot, _phase: f32) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for d in &snap.devices {
        *counts.entry(d.vendor).or_insert(0) += 1;
    }
    let stage = StageBox25::fit(
        0.5,
        0.35,
        6.0,
        Box3D::new(-2.0, 2.0, 0.0, 1.5, -1.0, 1.0),
        [30.0, 26.0, 30.0, 26.0],
        fb.w as f32,
        fb.h as f32,
    );
    let total = counts.values().copied().max().unwrap_or(1) as f32;
    let n = counts.len().clamp(1, 8);
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let text = color_rgb(pal.text);
    for (i, (_, cnt)) in counts.into_iter().take(n).enumerate() {
        let x = -1.6 + 3.2 * (i as f32 / (n - 1).max(1) as f32);
        let h = 0.25 + (cnt as f32 / total) * 1.1;
        let col = [primary, secondary, warn][i % 3];
        stage25d::draw_glass_prism(
            fb,
            &stage,
            Box3D::new(x - 0.16, x + 0.16, 0.0, h, -0.35, 0.35),
            col,
            text,
            105,
            false,
        );
    }
}

fn overlay_labels(buf: &mut Buffer, r: Rect, snap: &LanSnapshot, sel: usize) {
    if r.height < 6 || r.width < 32 {
        return;
    }
    if let Some(d) = snap.devices.get(sel) {
        let s = format!(
            " HOST {} | MAC {} | OUI {} | IF {} | {} ",
            d.ip, d.mac, d.vendor, d.iface, d.service
        );
        write(
            buf,
            Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
            &s,
            bold(if d.newly_seen { CORAL } else { MINT }),
        );
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &LanSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " L2 ARP NEIGHBORS", bold(TEAL));
    write(
        buf,
        row(r, 1),
        " [W/S] Host  [A/D] View  [T] Lock",
        fg(MUTED),
    );
    let mut y = 4u16;
    for (i, d) in snap.devices.iter().take(11).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let flag = if d.newly_seen {
            "NEW!"
        } else if d.is_gateway {
            "GW  "
        } else {
            "    "
        };
        let l1 = format!("{mark}{:<15} {:<6} {}", d.ip, d.iface, flag);
        let l2 = format!(
            "  {:<13} {}",
            d.vendor.chars().take(13).collect::<String>(),
            d.service
        );
        let sty = if d.newly_seen {
            bold(CORAL)
        } else if d.is_gateway {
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &LanSnapshot, sel: usize) {
    write(buf, row(r, 0), " LAN REEF (ASCII FALLBACK)", bold(TEAL));
    for (i, d) in snap
        .devices
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<15} {:<17} {:<14} {:<6} {}",
            if i == sel { ">" } else { " " },
            d.ip,
            d.mac,
            d.vendor,
            d.iface,
            d.service
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if d.newly_seen { CORAL } else { MINT }),
        );
    }
}
