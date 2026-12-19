//! HOLOCORE v3 HARBOR CLOCKWORK (BALTIC / FINLAND FINTRAFFIC DIGITRAFFIC AIS):
//! 2.5D Admiralty Hydrodynamic Model Basin with physically exact 19.47° Kelvin wave
//! V-wakes trailing every vessel, Isometric Quay Berth Clockwork Timeline, and VTS Rose.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, render_holo_pane, split_body},
    focus::FocusEntity,
    holo::{self, color_rgb, fb::PixelFb, stage25d},
    model::ExtPayload,
    palette::Palette,
    providers::harbor::{HarborSnapshot, VesselFix},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" ADMIRALTY BASIN ", " QUAY TIMELINE ", " VTS ROSE "];
/// Exact Lord Kelvin deep-water ship-wake half-angle: arcsin(1/3) ≈ 19.4712° (0.33984 rad).
const KELVIN_HALF_RAD: f32 = 0.339_837;

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> HarborSnapshot {
    st.snapshots
        .get("harbor")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Harbor(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::harbor::demo_harbor)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("harbor")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Harbor(v) => Some(v.vessels.len()),
            _ => None,
        })
        .unwrap_or(10)
        .max(1)
}

pub(crate) fn focus_for(
    snaps: &dyn crate::model::SnapshotLookup,
    c: ExtCtrl,
    tick: u64,
) -> Option<FocusEntity> {
    let snap = snaps
        .get("harbor")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Harbor(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::harbor::demo_harbor);
    let v = snap
        .vessels
        .get(c.resolved_item(snap.vessels.len(), tick, 90))?;
    Some(FocusEntity::Mmsi(v.mmsi))
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 12)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.vessels.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] BALTIC / FINLAND AIS "
    } else {
        " [DEMO] BALTIC / FINLAND AIS "
    };
    ext_ui::draw_header(
        buf,
        r,
        " HARBOR / KELVIN BASIN",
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &HarborSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.vessels.get(sel).map_or_else(
        || "-".into(),
        |v| {
            format!(
                "{} [{}] {:.1}kt COG {:.0}° -> {}",
                v.name, v.class, v.sog_kt, v.cog_deg, v.port_dest
            )
        },
    );
    let txt = format!(
        " {} | VESSELS {} | {}",
        snap.region_badge,
        snap.vessels.len(),
        cur
    );
    write(buf, row(r, 1), &txt, bold(MINT));
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(
            buf,
            row(r, 1),
            &format!(" 19.47° KELVIN / {mode} "),
            fg(TEAL),
        );
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &HarborSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 108);
    let sig = holo::sig_hash(&[
        451,
        u64::from(view),
        sel as u64,
        stage25d::anim_step(st.tick, 108),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        451,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_admiralty_basin(fb, p, snap, sel, phase),
            1 => draw_quay_timeline(fb, p, snap, phase),
            _ => draw_vts_rose(fb, p, snap, sel, phase),
        },
    ) {
        if let Some(v) = snap.vessels.get(sel) {
            let s = format!(
                " MMSI {} | {} ({}) | {:.2}°N {:.2}°E | SOG {:.1}kt | DEST {} ",
                v.mmsi, v.name, v.class, v.lat, v.lon, v.sog_kt, v.port_dest
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(MINT),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn vessel_rgb(v: &VesselFix, pal: Palette) -> [u8; 3] {
    match v.class {
        "TANKER" => color_rgb(pal.alert),
        "PASSENGER" => color_rgb(pal.primary),
        "CARGO" => color_rgb(pal.secondary),
        _ => color_rgb(pal.warn),
    }
}

fn draw_admiralty_basin(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &HarborSnapshot,
    sel: usize,
    phase: f32,
) {
    let grid = color_rgb(pal.grid);
    let text = color_rgb(pal.text);
    // Bathymetric graticule lines for Gulf of Finland (21..27°E, 59.6..60.6°N).
    for k in 1..6 {
        let x = fb.w as f32 * k as f32 / 6.0;
        let y = fb.h as f32 * k as f32 / 6.0;
        fb.line_aa(
            (x, 20.0),
            (x, fb.h as f32 - 20.0),
            grid,
            0.55,
            0.0,
            0.34,
            false,
        );
        fb.line_aa(
            (20.0, y),
            (fb.w as f32 - 20.0, y),
            grid,
            0.55,
            0.0,
            0.34,
            false,
        );
    }
    let pad = 54.0;
    let w = (fb.w as f32 - pad * 2.0).max(60.0);
    let h = (fb.h as f32 - pad * 2.0).max(60.0);
    for (i, v) in snap.vessels.iter().take(16).enumerate() {
        let nx = ((v.lon - 21.0) / 6.2).clamp(0.05, 0.95);
        let ny = 1.0 - ((v.lat - 59.6) / 0.95).clamp(0.05, 0.95);
        let px = pad + nx * w;
        let py = pad + ny * h;
        let col = vessel_rgb(v, pal);
        let focused = i == sel;
        let hdg = (v.cog_deg - 90.0).to_radians();
        let wake_len = (24.0 + v.sog_kt * 4.5).min(150.0);
        draw_kelvin_wake(fb, (px, py), hdg, wake_len, col, phase + i as f32 * 0.12);
        // Forward bow velocity vector.
        let bow = (
            px + hdg.cos() * (14.0 + v.sog_kt * 1.1),
            py + hdg.sin() * (14.0 + v.sog_kt * 1.1),
        );
        fb.line_aa(
            (px, py),
            bow,
            if focused { text } else { col },
            if focused { 1.8 } else { 1.1 },
            2.4,
            0.95,
            true,
        );
        fb.dot_glow(
            px,
            py,
            if focused { text } else { col },
            if focused { 4.8 } else { 2.8 },
            10.0,
            0.96,
            true,
        );
        if focused {
            fb.ring_aa(
                px,
                py,
                14.0 + (phase * TAU).sin().abs() * 5.0,
                text,
                1.3,
                3.0,
                0.92,
                true,
            );
        }
    }
}

fn draw_kelvin_wake(
    fb: &mut PixelFb,
    pos: (f32, f32),
    hdg: f32,
    len: f32,
    col: [u8; 3],
    phase: f32,
) {
    let astern = hdg + std::f32::consts::PI;
    for side in [-1.0f32, 1.0] {
        let a = astern + side * KELVIN_HALF_RAD;
        let tip = (pos.0 + a.cos() * len, pos.1 + a.sin() * len);
        fb.line_aa(
            pos,
            tip,
            stage25d::scale_rgb(col, 0.85),
            1.1,
            2.6,
            0.72,
            true,
        );
    }
    // Transverse Kelvin wave crests propagating astern inside the 19.47° V-envelope.
    for crest in 1..=5 {
        let t = ((crest as f32 / 5.0) + phase * 0.25).fract().max(0.12);
        let d = t * len;
        let a1 = astern - KELVIN_HALF_RAD;
        let a2 = astern + KELVIN_HALF_RAD;
        let p1 = (pos.0 + a1.cos() * d, pos.1 + a1.sin() * d);
        let p2 = (pos.0 + a2.cos() * d, pos.1 + a2.sin() * d);
        fb.line_aa(p1, p2, col, 0.75, 1.6, (1.0 - t) * 0.65, true);
    }
}

fn draw_quay_timeline(fb: &mut PixelFb, pal: Palette, snap: &HarborSnapshot, phase: f32) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let edge = color_rgb(pal.edge);
    let text = color_rgb(pal.text);
    let n = snap.visits.len().clamp(1, 8);
    let rh = ((fb.h as f32 - 80.0) / n as f32).clamp(32.0, 96.0);
    let x0 = 42.0;
    let bw = (fb.w as f32 - 84.0).max(60.0);
    for (i, q) in snap.visits.iter().take(n).enumerate() {
        let y = 36.0 + i as f32 * rh;
        let frac = (q.progress_pct / 100.0).clamp(0.08, 1.0);
        let col = if q.status == "APPROACH" || q.status == "DEPARTING" {
            warn
        } else {
            primary
        };
        fill_rect_f(
            fb,
            x0,
            y + 6.0,
            bw,
            rh * 0.52,
            stage25d::scale_rgb(edge, 0.35),
            0.48,
        );
        fill_rect_f(fb, x0, y + 6.0, bw * frac, rh * 0.52, col, 0.72);
        fb.dot_glow(
            x0 + bw * frac,
            y + 6.0 + rh * 0.26,
            text,
            3.2,
            9.0 + (phase * TAU).sin().abs() * 3.0,
            0.94,
            true,
        );
    }
}

fn draw_vts_rose(fb: &mut PixelFb, pal: Palette, snap: &HarborSnapshot, sel: usize, phase: f32) {
    let primary = color_rgb(pal.primary);
    let grid = color_rgb(pal.grid);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.41;
    for f in [0.33, 0.66, 1.0] {
        fb.ring_aa(cx, cy, rad * f, grid, 0.8, 0.0, 0.48, false);
    }
    stage25d::draw_sweep_wedge(fb, (cx, cy), rad, rad, phase * TAU, 0.60, primary, 0.34);
    for (i, v) in snap.vessels.iter().take(16).enumerate() {
        let a = -FRAC_PI_2 + v.cog_deg.to_radians();
        let rr = rad * (v.sog_kt / 28.0).clamp(0.14, 0.98);
        let px = cx + rr * a.cos();
        let py = cy + rr * a.sin();
        let col = vessel_rgb(v, pal);
        fb.line_aa(
            (cx, cy),
            (px, py),
            col,
            if i == sel { 1.6 } else { 0.8 },
            1.8,
            0.65,
            true,
        );
        fb.dot_glow(
            px,
            py,
            col,
            if i == sel { 4.8 } else { 2.8 },
            10.0,
            0.95,
            true,
        );
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &HarborSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " BALTIC / FINLAND AIS", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Vessel  [A/D] View", fg(MUTED));
    let mut y = 4u16;
    for (i, v) in snap.vessels.iter().take(11).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!(
            "{mark}{:<16} {:>4.1}kt",
            &v.name[..v.name.len().min(16)],
            v.sog_kt
        );
        let l2 = format!("  {:<9} {:>3.0}° {}", v.class, v.cog_deg, v.port_dest);
        let sty = if v.class == "TANKER" {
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
            fg(if v.class == "TUG" { AMBER } else { MUTED }),
        );
        y += 2;
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &HarborSnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        " HARBOR CLOCKWORK (ASCII) BALTIC / FINLAND AIS",
        bold(TEAL),
    );
    for (i, v) in snap
        .vessels
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<16} {:<9} {:>5.1}kt COG {:>3.0}° -> {}",
            if i == sel { ">" } else { " " },
            v.name,
            v.class,
            v.sog_kt,
            v.cog_deg,
            v.port_dest
        );
        write(buf, row(r, i as u16 + 1), &s, fg(MINT));
    }
}
