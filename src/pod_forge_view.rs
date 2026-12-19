//! HOLOCORE v3 POD FORGE & CGROUP v2 PSI MONITOR:
//! Concentric 2.5D hex-cell container isolation honeycomb with shared-network bridges,
//! Linux kernel PSI 3-lane oscilloscope, and ingress port topology.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, draw_bezier_conduit, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::containers::{ContainerCell, PodForgeSnapshot},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" HEX HONEYCOMB ", " PSI SCOPE ", " PORT TOPO "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> PodForgeSnapshot {
    st.snapshots
        .get("pod_forge")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::PodForge(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::containers::demo_pods)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("pod_forge")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::PodForge(v) => Some(v.cells.len()),
            _ => None,
        })
        .unwrap_or(8)
        .max(1)
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 10)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.cells.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] RUNTIME + PSI "
    } else {
        " [DEMO] POD FORGE "
    };
    let ooms: u32 = snap.cells.iter().map(|x| x.oom_events).sum();
    ext_ui::draw_header(
        buf,
        r,
        " POD FORGE / CGROUP PSI",
        PILLS,
        c.view % 3,
        badge,
        if ooms > 0 { CORAL } else { MINT },
    );
    draw_subbar(buf, r, &snap, ooms, c);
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &PodForgeSnapshot, ooms: u32, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let txt = format!(
        " RUNTIME {} | CELLS {} | PSI CPU {:.1}% MEM {:.1}% IO {:.1}% | OOM {}",
        snap.runtime,
        snap.cells.len(),
        snap.psi.cpu_some,
        snap.psi.mem_some,
        snap.psi.io_some,
        ooms
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if ooms > 0 { CORAL } else { MINT }),
    );
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" CGROUP v2 / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &PodForgeSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        438,
        u64::from(view),
        sel as u64,
        snap.cells.len() as u64,
        stage25d::anim_step(st.tick, 96),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        438,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_honeycomb(fb, p, snap, sel, phase),
            1 => draw_psi_scope(fb, p, snap, phase),
            _ => draw_port_topo(fb, p, snap, sel, phase),
        },
    ) {
        overlay_labels(buf, r, snap, sel, view);
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn hex_positions(w: f32, h: f32, n: usize) -> (f32, Vec<(f32, f32)>) {
    let (cx, cy) = (w * 0.5, h * 0.51);
    let rad = (w.min(h) * 0.142).clamp(26.0, 124.0);
    let ring_r = rad * 2.12;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        if i == 0 {
            out.push((cx, cy));
        } else {
            let ring_i = i - 1;
            let count = (n - 1).clamp(1, 7);
            let a = -FRAC_PI_2 + TAU * ring_i as f32 / count as f32;
            let scale = if ring_i >= 7 { 1.82 } else { 1.0 };
            out.push((cx + ring_r * scale * a.cos(), cy + ring_r * scale * a.sin()));
        }
    }
    (rad, out)
}

fn cell_color(cell: &ContainerCell, pal: Palette) -> [u8; 3] {
    let mem_pct = if cell.mem_limit_mib > 0.0 {
        cell.mem_mib / cell.mem_limit_mib
    } else {
        0.2
    };
    if cell.oom_events > 0 || mem_pct > 0.88 {
        color_rgb(pal.alert)
    } else if cell.cpu_pct > 60.0 || cell.restarts > 0 {
        color_rgb(pal.warn)
    } else if cell.network.contains("data") {
        color_rgb(pal.secondary)
    } else {
        color_rgb(pal.primary)
    }
}

fn draw_honeycomb(fb: &mut PixelFb, pal: Palette, snap: &PodForgeSnapshot, sel: usize, phase: f32) {
    let text = color_rgb(pal.text);
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    let n = snap.cells.len().clamp(1, 12);
    let (rad, pos) = hex_positions(fb.w as f32, fb.h as f32, n);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.51);
    fb.ring_aa(cx, cy, rad * 3.35, edge, 1.0, 2.0, 0.48, false);
    fb.ring_aa(cx, cy, rad * 3.15, grid, 0.65, 0.0, 0.35, false);
    stage25d::draw_hex_ring(
        fb,
        (cx, cy),
        rad * 3.48,
        phase * 0.15,
        grid,
        0.7,
        0.0,
        0.35,
        false,
    );
    // Draw shared-network glowing bridges first.
    for i in 0..n {
        for j in (i + 1)..n {
            if snap.cells[i].network == snap.cells[j].network {
                let col = cell_color(&snap.cells[i], pal);
                stage25d::draw_conduit_pulse(
                    fb,
                    &[pos[i], pos[j]],
                    stage25d::scale_rgb(col, 0.7),
                    text,
                    phase + i as f32 * 0.17,
                    1,
                    0.85,
                );
            }
        }
    }
    // Draw isolation hex cells.
    for (i, cell) in snap.cells.iter().take(n).enumerate() {
        let p = pos[i];
        let col = cell_color(cell, pal);
        let selected = i == sel;
        stage25d::fill_hex_glass(fb, p, rad, 0.0, col, if selected { 0.34 } else { 0.16 });
        stage25d::draw_hex_ring(
            fb,
            p,
            rad,
            0.0,
            if selected { text } else { col },
            if selected { 1.6 } else { 1.0 },
            3.2,
            0.95,
            true,
        );
        stage25d::draw_hex_ring(fb, p, rad * 0.82, 0.0, edge, 0.6, 0.0, 0.45, false);
        let cpu_span = (cell.cpu_pct / 100.0).clamp(0.05, 1.0) * TAU;
        stage25d::draw_arc_band(
            fb,
            p,
            rad * 0.56,
            rad * 0.72,
            -FRAC_PI_2,
            -FRAC_PI_2 + cpu_span,
            col,
            0.88,
        );
        let mem_f = if cell.mem_limit_mib > 0.0 {
            (cell.mem_mib / cell.mem_limit_mib).clamp(0.08, 1.0)
        } else {
            0.25
        };
        fb.dot_glow(p.0, p.1, col, rad * 0.28 * mem_f, rad * 0.46, 0.9, true);
        if cell.oom_events > 0 {
            let shock = rad * (1.05 + (phase * TAU).sin().abs() * 0.26);
            stage25d::draw_hex_ring(
                fb,
                p,
                shock,
                0.0,
                color_rgb(pal.alert),
                1.3,
                4.0,
                0.85,
                true,
            );
        }
    }
}

fn draw_psi_scope(fb: &mut PixelFb, pal: Palette, snap: &PodForgeSnapshot, phase: f32) {
    let stage = StageBox25::fit(
        0.52,
        0.34,
        6.0,
        Box3D::new(-1.8, 1.8, 0.0, 1.6, -1.2, 1.2),
        [36.0, 32.0, 36.0, 32.0],
        fb.w as f32,
        fb.h as f32,
    );
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let lanes = [
        (-1.15f32, snap.psi.cpu_some, primary),
        (-0.35, snap.psi.mem_some, warn),
        (0.45, snap.psi.mem_full, alert),
        (1.25, snap.psi.io_some, secondary),
    ];
    for (idx, (x, val, col)) in lanes.into_iter().enumerate() {
        let h = (0.18 + (val / 15.0).min(1.25) + 0.04 * (phase * TAU + idx as f32).sin())
            .clamp(0.15, 1.5);
        stage25d::draw_glass_prism(
            fb,
            &stage,
            Box3D::new(x - 0.28, x + 0.28, 0.0, h, -0.5, 0.5),
            col,
            text,
            110,
            false,
        );
        let (base_p, _) = stage.pt((x, 0.0, 0.95));
        fb.dot_glow(base_p.0, base_p.1, col, 3.0, 9.0, 0.85, true);
    }
}

fn draw_port_topo(fb: &mut PixelFb, pal: Palette, snap: &PodForgeSnapshot, sel: usize, phase: f32) {
    let primary = color_rgb(pal.primary);
    let text = color_rgb(pal.text);
    let lx = fb.w as f32 * 0.22;
    let rx = fb.w as f32 * 0.74;
    let n = snap.cells.len().clamp(1, 10);
    for (i, cell) in snap.cells.iter().take(n).enumerate() {
        let y = 32.0 + (fb.h as f32 - 64.0) * (i as f32 + 0.5) / n as f32;
        let col = cell_color(cell, pal);
        let focused = i == sel;
        fb.ring_aa(lx, y, 5.0, primary, 1.0, 2.0, 0.85, true);
        stage25d::fill_hex_glass(fb, (rx, y), 14.0, 0.0, col, 0.3);
        stage25d::draw_hex_ring(
            fb,
            (rx, y),
            14.0,
            0.0,
            col,
            if focused { 1.5 } else { 0.9 },
            2.5,
            0.95,
            true,
        );
        draw_bezier_conduit(
            fb,
            (lx + 6.0, y),
            (lx + (rx - lx) * 0.4, y),
            (rx - (rx - lx) * 0.4, y),
            (rx - 15.0, y),
            col,
            text,
            phase + i as f32 * 0.14,
            if focused { 3 } else { 1 },
            if focused { 1.6 } else { 0.9 },
            if focused { 0.95 } else { 0.55 },
        );
    }
}

fn overlay_labels(buf: &mut Buffer, r: Rect, snap: &PodForgeSnapshot, sel: usize, view: u8) {
    if r.height < 6 || r.width < 32 {
        return;
    }
    if view == 0
        && let Some(c) = snap.cells.get(sel)
    {
        let s = format!(
            " CELL {} ({}) | NET {} | CPU {:.1}% | MEM {:.0}/{:.0}MiB | OOM {} ",
            c.name, c.image, c.network, c.cpu_pct, c.mem_mib, c.mem_limit_mib, c.oom_events
        );
        write(
            buf,
            Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
            &s,
            bold(if c.oom_events > 0 { CORAL } else { MINT }),
        );
    } else if view == 1 {
        let s = format!(
            " CGROUP v2 PSI: CPU {:.1}% | MEM SOME {:.1}% FULL {:.1}% | IO {:.1}% ",
            snap.psi.cpu_some, snap.psi.mem_some, snap.psi.mem_full, snap.psi.io_some
        );
        write(
            buf,
            Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
            &s,
            bold(AMBER),
        );
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &PodForgeSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " CONTAINER CELLS", bold(TEAL));
    write(
        buf,
        row(r, 1),
        " [W/S] Cell  [A/D] View  [T] Lock",
        fg(MUTED),
    );
    let mut y = 4u16;
    for (i, c) in snap.cells.iter().take(10).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let oom = if c.oom_events > 0 { "OOM!" } else { "    " };
        let l1 = format!(
            "{mark}{:<15} {:>4.0}% {}",
            &c.name[..c.name.len().min(15)],
            c.cpu_pct,
            oom
        );
        let l2 = format!(
            "  {:<10} {:>4.0}MiB {}",
            &c.network[..c.network.len().min(10)],
            c.mem_mib,
            c.port_map
        );
        let sty = if c.oom_events > 0 {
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

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &PodForgeSnapshot, sel: usize) {
    write(buf, row(r, 0), " POD FORGE (ASCII FALLBACK)", bold(TEAL));
    for (i, c) in snap
        .cells
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<16} {:<10} CPU {:>5.1}% MEM {:>4.0}/{:<4.0}MiB OOM={} {}",
            if i == sel { ">" } else { " " },
            c.name,
            c.network,
            c.cpu_pct,
            c.mem_mib,
            c.mem_limit_mib,
            c.oom_events,
            c.port_map
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if c.oom_events > 0 { CORAL } else { MINT }),
        );
    }
}
