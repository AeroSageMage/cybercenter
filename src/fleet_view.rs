//! HOLOCORE v3 FLEET RACK (AGENTLESS 42U DATACENTER CHASSIS ELEVATION + NDJSON FORGE):
//! Drag-orbit 3D Isometric 42U Server Rack with thermally shaded server blades,
//! animated front-panel activity LEDs, 4×4 Thermal Matrix, and ToR 100GbE Switching Fabric.

use crate::{
    ext_ui::{
        self, ExtClick, ExtCtrl, draw_bezier_conduit, fill_rect_f, heat_rgb, render_holo_pane,
        split_body,
    },
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::fleet::{FleetBlade, FleetSnapshot},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::TAU;

const PILLS: [&str; 3] = [" 3D 42U RACK ", " THERMAL GRID ", " FABRIC BUS "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> FleetSnapshot {
    st.snapshots
        .get("fleet_rack")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Fleet(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::fleet::demo_fleet)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("fleet_rack")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Fleet(v) => Some(v.blades.len()),
            _ => None,
        })
        .unwrap_or(12)
        .max(1)
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 14)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.blades.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] FLEET NDJSON "
    } else {
        " [DEMO] 42U RACK "
    };
    ext_ui::draw_header(
        buf,
        r,
        " FLEET RACK / 42U CHASSIS",
        PILLS,
        c.view % 3,
        badge,
        if snap.fault_count > 0 { CORAL } else { MINT },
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &FleetSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.blades.get(sel).map_or_else(
        || "-".into(),
        |b| {
            format!(
                "U{:02} {} CPU {:.0}% {:.1}°C",
                b.unit_u, b.host, b.cpu_pct, b.temp_c
            )
        },
    );
    let txt = format!(
        " NODES {} | FABRIC {:.1} Gbps | FAULTS {} | {}",
        snap.blades.len(),
        snap.total_gbps,
        snap.fault_count,
        cur
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if snap.fault_count > 0 { CORAL } else { MINT }),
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
    snap: &FleetSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        456,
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
        456,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_rack_42u_3d(fb, p, st, snap, sel, phase, c),
            1 => draw_thermal_grid(fb, p, snap, sel),
            _ => draw_fabric_bus(fb, p, snap, sel, phase),
        },
    ) {
        if let Some(b) = snap.blades.get(sel) {
            let s = format!(
                " U{:02} ({}U) {} [{}] {} | CPU {:.1}% MEM {:.1}% TEMP {:.1}°C NET {:.1}Gbps ",
                b.unit_u,
                b.height_u,
                b.host,
                b.os,
                b.role,
                b.cpu_pct,
                b.mem_pct,
                b.temp_c,
                b.net_gbps
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(if b.fault { CORAL } else { MINT }),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn blade_rgb(b: &FleetBlade, pal: Palette) -> [u8; 3] {
    if b.fault {
        color_rgb(pal.alert)
    } else {
        heat_rgb(pal, ((b.temp_c - 35.0) / 52.0).clamp(0.05, 0.95))
    }
}

fn draw_rack_42u_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &FleetSnapshot,
    sel: usize,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.54 + st.camera.yaw_off;
    let pitch = (0.22 + st.camera.pitch_off).clamp(-0.35, 0.95);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.8,
        Box3D::new(
            -1.35 / zoom,
            1.35 / zoom,
            0.0,
            3.6,
            -1.25 / zoom,
            1.25 / zoom,
        ),
        [28.0, 18.0, 28.0, 24.0],
        fb.w as f32,
        fb.h as f32,
    );
    let edge = color_rgb(pal.edge);
    let text = color_rgb(pal.text);
    // Outer 42U hollow cabinet rails.
    stage25d::draw_glass_prism(
        fb,
        &stage,
        Box3D::new(-0.92, 0.92, 0.0, 3.55, -0.82, 0.82),
        edge,
        edge,
        0,
        true,
    );
    let n = snap.blades.len().clamp(1, 14);
    let step = 3.35 / n as f32;
    for (i, b) in snap.blades.iter().take(n).enumerate() {
        let y_top = 3.45 - i as f32 * step;
        let bh = (step * 0.78).min(0.42);
        let col = blade_rgb(b, pal);
        let focused = i == sel;
        let pull_z = if focused { 0.24 } else { 0.0 };
        stage25d::draw_glass_prism(
            fb,
            &stage,
            Box3D::new(
                -0.84,
                0.84,
                y_top - bh,
                y_top,
                -0.74 + pull_z,
                0.74 + pull_z,
            ),
            col,
            if focused { text } else { col },
            if focused { 136 } else { 88 },
            false,
        );
        // Animated front-panel drive & link activity LEDs.
        for led in 0..4 {
            let lx = -0.62 + led as f32 * 0.16;
            let (pt, _) = stage.pt((lx, y_top - bh * 0.5, 0.76 + pull_z));
            let blink = ((phase * TAU * 2.0 + i as f32 + led as f32 * 1.3).sin() > 0.0) || b.fault;
            if blink {
                fb.dot_glow(
                    pt.0,
                    pt.1,
                    if b.fault { col } else { text },
                    1.8,
                    5.0,
                    0.92,
                    true,
                );
            }
        }
    }
}

fn draw_thermal_grid(fb: &mut PixelFb, pal: Palette, snap: &FleetSnapshot, sel: usize) {
    let text = color_rgb(pal.text);
    let pad = 34.0;
    let cols = 4usize;
    let rows = snap.blades.len().div_ceil(cols).clamp(1, 4);
    let cw = (fb.w as f32 - pad * 2.0) / cols as f32;
    let rh = (fb.h as f32 - pad * 2.0) / rows as f32;
    for (i, b) in snap.blades.iter().take(16).enumerate() {
        let gx = i % cols;
        let gy = i / cols;
        let x0 = pad + gx as f32 * cw + 6.0;
        let y0 = pad + gy as f32 * rh + 6.0;
        let col = blade_rgb(b, pal);
        let bw = (cw - 12.0).max(20.0);
        let bh = (rh - 12.0).max(20.0);
        fill_rect_f(fb, x0, y0, bw, bh, stage25d::scale_rgb(col, 0.32), 0.65);
        fill_rect_f(
            fb,
            x0 + 6.0,
            y0 + bh * 0.62,
            (bw - 12.0) * (b.cpu_pct / 100.0).clamp(0.05, 1.0),
            bh * 0.24,
            col,
            0.88,
        );
        if i == sel {
            fb.line_aa((x0, y0), (x0 + bw, y0), text, 1.5, 3.0, 0.95, true);
        }
    }
}

fn draw_fabric_bus(fb: &mut PixelFb, pal: Palette, snap: &FleetSnapshot, sel: usize, phase: f32) {
    let primary = color_rgb(pal.primary);
    let text = color_rgb(pal.text);
    let tor = (fb.w as f32 * 0.50, 44.0);
    stage25d::fill_hex_glass(fb, tor, 26.0, 0.0, primary, 0.32);
    stage25d::draw_hex_ring(fb, tor, 26.0, 0.0, primary, 1.5, 3.5, 0.95, true);
    let n = snap.blades.len().clamp(1, 14);
    let bot_y = fb.h as f32 - 44.0;
    for (i, b) in snap.blades.iter().take(n).enumerate() {
        let bx = 40.0 + (fb.w as f32 - 80.0) * (i as f32 + 0.5) / n as f32;
        let col = blade_rgb(b, pal);
        let focused = i == sel || b.fault;
        draw_bezier_conduit(
            fb,
            tor,
            (tor.0, fb.h as f32 * 0.42),
            (bx, fb.h as f32 * 0.62),
            (bx, bot_y),
            col,
            text,
            phase * (0.8 + b.net_gbps / 10.0) + i as f32 * 0.09,
            if focused { 3 } else { 1 },
            if focused { 1.6 } else { 0.9 },
            if focused { 0.94 } else { 0.48 },
        );
        fb.dot_glow(
            bx,
            bot_y,
            col,
            if focused { 4.5 } else { 2.6 },
            9.0,
            0.95,
            true,
        );
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &FleetSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " 42U FLEET CHASSIS", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Blade  --emit-host-json", fg(MUTED));
    let mut y = 4u16;
    for (i, b) in snap.blades.iter().take(12).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!(
            "{mark}U{:02} {:<14} {:>4.0}%",
            b.unit_u,
            &b.host[..b.host.len().min(14)],
            b.cpu_pct
        );
        let l2 = format!(
            "  {:<6} {:>4.0}°C {:>4.1}G {}",
            b.os,
            b.temp_c,
            b.net_gbps,
            &b.role[..b.role.len().min(9)]
        );
        let sty = if b.fault {
            bold(CORAL)
        } else if i == sel {
            theme::selected()
        } else {
            fg(TEAL)
        };
        write(buf, row(r, y), &l1, sty);
        write(
            buf,
            row(r, y + 1),
            &l2,
            fg(if b.temp_c >= 70.0 { AMBER } else { MUTED }),
        );
        y += 2;
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &FleetSnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        &format!(" FLEET RACK (ASCII) {:.1} Gbps", snap.total_gbps),
        bold(TEAL),
    );
    for (i, b) in snap
        .blades
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} U{:02} {:<14} {:<6} CPU {:>4.0}% MEM {:>4.0}% {:>4.1}°C {:>4.1}G",
            if i == sel { ">" } else { " " },
            b.unit_u,
            b.host,
            b.os,
            b.cpu_pct,
            b.mem_pct,
            b.temp_c,
            b.net_gbps
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if b.fault { CORAL } else { MINT }),
        );
    }
}
