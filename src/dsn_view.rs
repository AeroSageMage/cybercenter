//! HOLOCORE v3 NASA JPL DEEP SPACE NETWORK NOW (`eyes.nasa.gov/dsn/data/dsn.xml`):
//! Drag-orbit 3D Tri-Complex Steerable Parabolic Cassegrain Dish Gantries steered
//! to real azimuth & elevation firing S/X/Ka-band deep-space carrier lasers,
//! `-170 dBm` Deep-Space Carrier Signal Rack, and Tri-Complex Az/El Polar Skyplot.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::dsn::{DsnDish, DsnSnapshot},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" 3D DISH GANTRY ", " CARRIER RACK ", " SKYPLOT AZ/EL "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> DsnSnapshot {
    st.snapshots
        .get("dsn_now")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Dsn(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::dsn::demo_dsn)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("dsn_now")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Dsn(v) => Some(v.dishes.len()),
            _ => None,
        })
        .unwrap_or(8)
        .max(1)
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 12)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.dishes.len(), st.tick, 90);
    let badge = if snap.live {
        " [LIVE] NASA JPL DSN XML "
    } else {
        " [DEMO] NASA JPL DSN "
    };
    ext_ui::draw_header(
        buf,
        r,
        " NASA JPL / DSN NOW",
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

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &DsnSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.dishes.get(sel).map_or_else(
        || "-".into(),
        |d| {
            format!(
                "{} {} -> {} ({}-band {:.1} dBm RTLT {:.0}s)",
                d.complex, d.name, d.spacecraft, d.band, d.power_dbm, d.rtlt_sec
            )
        },
    );
    let txt = format!(" ACTIVE DISHES {} | {}", snap.dishes.len(), cur);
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
    snap: &DsnSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        455,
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
        455,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_dish_gantries_3d(fb, p, st, snap, sel, phase, c),
            1 => draw_carrier_rack(fb, p, snap, sel),
            _ => draw_skyplot(fb, p, snap, sel, phase),
        },
    ) {
        if let Some(d) = snap.dishes.get(sel) {
            let link = if d.uplink { "TX+RX LOCK" } else { "RX LOCK" };
            let s = format!(
                " {} {} -> {} | AZ {:.1}° EL {:.1}° | {:.1} dBm | {:.0} bps | {} ",
                d.complex,
                d.name,
                d.spacecraft,
                d.az_deg,
                d.el_deg,
                d.power_dbm,
                d.data_rate_bps,
                link
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(if d.uplink { AMBER } else { MINT }),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn band_rgb(band: &str, pal: Palette) -> [u8; 3] {
    if band.eq_ignore_ascii_case("Ka") {
        color_rgb(pal.secondary)
    } else if band.eq_ignore_ascii_case("S") {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.primary)
    }
}

fn draw_dish_gantries_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &DsnSnapshot,
    sel: usize,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.36 + st.camera.yaw_off;
    let pitch = (0.28 + st.camera.pitch_off).clamp(0.05, 1.10);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.5,
        Box3D::new(-3.0 / zoom, 3.0 / zoom, 0.0, 2.4, -1.4, 1.4),
        [22.0, 18.0, 22.0, 24.0],
        fb.w as f32,
        fb.h as f32,
    );
    let grid = color_rgb(pal.grid);
    let text = color_rgb(pal.text);
    // Ground apron grid beneath the 3 DSN complexes.
    for x in [-2.6f32, -1.3, 0.0, 1.3, 2.6] {
        let (a, _) = stage.pt((x, 0.0, -1.1));
        let (b, _) = stage.pt((x, 0.0, 1.1));
        fb.line_aa(a, b, grid, 0.6, 0.0, 0.35, false);
    }
    let slots = [-1.95f32, 0.0, 1.95];
    for (k, &x_pos) in slots.iter().enumerate() {
        let idx = (sel + k) % snap.dishes.len().max(1);
        if let Some(dish) = snap.dishes.get(idx) {
            let col = band_rgb(&dish.band, pal);
            draw_parabolic_dish(
                fb,
                &stage,
                x_pos,
                dish,
                col,
                text,
                k == 0,
                phase + k as f32 * 0.25,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_parabolic_dish(
    fb: &mut PixelFb,
    stage: &StageBox25,
    cx: f32,
    dish: &DsnDish,
    col: [u8; 3],
    text: [u8; 3],
    primary_sel: bool,
    phase: f32,
) {
    // Pedestal base monolith.
    stage25d::draw_glass_prism(
        fb,
        stage,
        Box3D::new(cx - 0.22, cx + 0.22, 0.0, 0.48, -0.22, 0.22),
        col,
        text,
        96,
        false,
    );
    // Aiming unit vector from dish azimuth/elevation.
    let el = dish.el_deg.clamp(15.0, 82.0).to_radians();
    let az = (dish.az_deg * 0.35).to_radians();
    let dir = (
        el.cos() * az.sin() * 0.65,
        el.sin(),
        el.cos() * az.cos() * 0.65,
    );
    let hub = (cx, 0.54f32, 0.0f32);
    // Concentric parabolic dish ribs oriented perpendicular to aiming direction.
    let u = (az.cos(), 0.0f32, -az.sin());
    let v = (-el.sin() * az.sin(), el.cos(), -el.sin() * az.cos());
    for (ri, rad) in [0.28f32, 0.56, 0.78].into_iter().enumerate() {
        let depth = 0.08 + ri as f32 * 0.12;
        let mut prev = (0.0f32, 0.0f32);
        for s in 0..=20 {
            let a = TAU * s as f32 / 20.0;
            let px = hub.0 + dir.0 * depth + rad * (a.cos() * u.0 + a.sin() * v.0);
            let py = hub.1 + dir.1 * depth + rad * (a.cos() * u.1 + a.sin() * v.1);
            let pz = hub.2 + dir.2 * depth + rad * (a.cos() * u.2 + a.sin() * v.2);
            let (xy, _) = stage.pt((px, py, pz));
            if s > 0 {
                fb.line_aa(
                    prev,
                    xy,
                    col,
                    if primary_sel { 1.35 } else { 0.9 },
                    2.2,
                    0.85,
                    true,
                );
            }
            prev = xy;
        }
    }
    // Tripod subreflector feed horn, 8 parabolic truss ribs, and deep-space carrier beam!
    let feed = (
        hub.0 + dir.0 * 0.84,
        hub.1 + dir.1 * 0.84,
        hub.2 + dir.2 * 0.84,
    );
    let far = (
        hub.0 + dir.0 * 2.55,
        hub.1 + dir.1 * 2.55,
        hub.2 + dir.2 * 2.55,
    );
    let (p_hub, _) = stage.pt(hub);
    let (p_feed, _) = stage.pt(feed);
    let (p_far, _) = stage.pt(far);
    for spoke in 0..8 {
        let a = TAU * spoke as f32 / 8.0;
        let rim_p = (
            hub.0 + dir.0 * 0.32 + 0.78 * (a.cos() * u.0 + a.sin() * v.0),
            hub.1 + dir.1 * 0.32 + 0.78 * (a.cos() * u.1 + a.sin() * v.1),
            hub.2 + dir.2 * 0.32 + 0.78 * (a.cos() * u.2 + a.sin() * v.2),
        );
        let (p_rim, _) = stage.pt(rim_p);
        fb.line_aa(
            p_hub,
            p_rim,
            stage25d::scale_rgb(col, 0.75),
            0.75,
            1.2,
            0.65,
            true,
        );
        if spoke % 3 == 0 {
            fb.line_aa(p_rim, p_feed, text, 0.85, 1.5, 0.62, true);
        }
    }
    fb.line_aa(p_hub, p_feed, text, 1.1, 2.2, 0.82, true);
    fb.dot_glow(p_feed.0, p_feed.1, text, 3.5, 10.0, 0.96, true);
    stage25d::draw_conduit_pulse(
        fb,
        &[p_feed, p_far],
        col,
        text,
        phase * 1.8,
        4,
        if primary_sel { 1.8 } else { 1.1 },
    );
}

fn draw_carrier_rack(fb: &mut PixelFb, pal: Palette, snap: &DsnSnapshot, sel: usize) {
    let n = snap.dishes.len().clamp(1, 10);
    let pad = 38.0;
    let w = (fb.w as f32 - pad * 2.0).max(40.0);
    let rh = ((fb.h as f32 - 76.0) / n as f32).clamp(24.0, 74.0);
    for (i, d) in snap.dishes.iter().take(n).enumerate() {
        let y = 34.0 + i as f32 * rh;
        let norm = ((d.power_dbm + 175.0) / 65.0).clamp(0.08, 1.0);
        let col = band_rgb(&d.band, pal);
        fill_rect_f(
            fb,
            pad,
            y + 6.0,
            w * norm,
            rh * 0.56,
            col,
            if i == sel { 0.88 } else { 0.55 },
        );
        fb.dot_glow(
            pad + w * norm,
            y + 6.0 + rh * 0.28,
            color_rgb(pal.text),
            2.8,
            8.5,
            0.94,
            true,
        );
    }
}

fn draw_skyplot(fb: &mut PixelFb, pal: Palette, snap: &DsnSnapshot, sel: usize, phase: f32) {
    let grid = color_rgb(pal.grid);
    let primary = color_rgb(pal.primary);
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.41;
    for f in [0.33, 0.66, 1.0] {
        fb.ring_aa(cx, cy, rad * f, grid, 0.8, 0.0, 0.48, false);
    }
    stage25d::draw_sweep_wedge(fb, (cx, cy), rad, rad, phase * TAU, 0.50, primary, 0.28);
    for (i, d) in snap.dishes.iter().take(12).enumerate() {
        let rr = rad * (1.0 - d.el_deg.clamp(0.0, 90.0) / 90.0);
        let a = -FRAC_PI_2 + d.az_deg.to_radians();
        let px = cx + rr * a.cos();
        let py = cy + rr * a.sin();
        let col = band_rgb(&d.band, pal);
        fb.dot_glow(
            px,
            py,
            col,
            if i == sel { 5.2 } else { 3.0 },
            11.0,
            0.96,
            true,
        );
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &DsnSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " NASA JPL DSN DISHES", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Dish  [A/D] View", fg(MUTED));
    let mut y = 4u16;
    for (i, d) in snap.dishes.iter().take(10).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!("{mark}{:<6} -> {:<6} {}-band", d.name, d.spacecraft, d.band);
        let l2 = format!("  {:<9} {:>6.1}dBm", d.complex, d.power_dbm);
        let sty = if d.uplink {
            bold(AMBER)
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
            fg(if d.power_dbm < -150.0 { CORAL } else { MUTED }),
        );
        y += 2;
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &DsnSnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        " NASA JPL DSN NOW (ASCII FALLBACK)",
        bold(TEAL),
    );
    for (i, d) in snap
        .dishes
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<9} {:<6} -> {:<6} AZ={:>5.1}° EL={:>4.1}° {:>6.1}dBm",
            if i == sel { ">" } else { " " },
            d.complex,
            d.name,
            d.spacecraft,
            d.az_deg,
            d.el_deg,
            d.power_dbm
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if d.uplink { AMBER } else { MINT }),
        );
    }
}
