//! HOLOCORE v3 EHT 2017 M87* VLBI APERTURE SYNTHESIS LAB:
//! Interactive `(u, v)` Earth-rotation spatial-frequency plane, real-time 2D
//! synthesized Dirty Beam PSF heatmap (toggling ALMA/APEX/LMT/SMT/SMA/JCMT/PV
//! dynamically reshapes sidelobes!), and drag-orbit 3D Earth VLBI chord baselines.

use crate::{
    eht_data::{self, STATIONS},
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, heat_rgb, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" (u,v) APERTURE ", " DIRTY BEAM PSF ", " 3D VLBI CHORDS "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn item_count() -> usize {
    STATIONS.len()
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    if let Some(click) = ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, STATIONS.len()) {
        return Some(match click {
            ExtClick::Item(idx) => ExtClick::ToggleBit(idx as u8),
            other => other,
        });
    }
    None
}

fn active_mask(c: ExtCtrl) -> u16 {
    let mut m = c.active_mask(STATIONS.len() as u8);
    if c.flag > 0 {
        let drop_bit = (c.flag as usize - 1) % (STATIONS.len() + 1);
        if drop_bit < STATIONS.len() {
            m &= !(1u16 << drop_bit);
        }
    }
    if m.count_ones() < 2 { 0b111_1111 } else { m }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let mask = active_mask(c);
    let sel = c.resolved_item(STATIONS.len(), st.tick, 90);
    let max_b = eht_data::max_baseline_glam(mask);
    let beam_uas = if max_b > 0.1 { 206.265 / max_b } else { 999.0 };
    ext_ui::draw_header(
        buf,
        r,
        " EHT VLBI / M87* APERTURE",
        PILLS,
        c.view % 3,
        " [ARCH] 230 GHz 1.3mm ",
        MINT,
    );
    draw_subbar(buf, r, mask, max_b, beam_uas, c);
    if r.height < 8 || r.width < 24 {
        return;
    }
    let (main_r, rail_r) = split_body(r);
    if st.ascii || st.reduced_color {
        render_ascii(buf, main_r, mask, max_b, beam_uas);
    } else {
        render_holo(buf, main_r, st, mask, sel, beam_uas, c);
    }
    if let Some(rail) = rail_r {
        draw_rail(buf, rail, mask, sel);
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, mask: u16, max_b: f32, beam_uas: f32, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let n_on = mask.count_ones();
    let pairs = n_on * n_on.saturating_sub(1) / 2;
    let txt = format!(
        " STATIONS {n_on}/7 | BASELINES {pairs} | MAX {max_b:.2} Gλ | SYNTH BEAM {beam_uas:.1} μas | [F]/Click toggle dish"
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if n_on >= 5 { MINT } else { AMBER }),
    );
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" M87* VLBI / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    mask: u16,
    sel: usize,
    beam_uas: f32,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 120);
    let sig = holo::sig_hash(&[
        449,
        u64::from(view),
        u64::from(mask),
        sel as u64,
        c.zoom as u64,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, 120),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        449,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_uv_plane(fb, p, mask, phase),
            1 => draw_psf_beam(fb, p, mask, phase),
            _ => draw_vlbi_globe_3d(fb, p, st, mask, phase, c),
        },
    ) {
        let s = format!(
            " M87* SHADOW ~42 μas | SYNTHESIZED BEAM {beam_uas:.1} μas | ACTIVE MASK 0b{mask:07b} "
        );
        write(
            buf,
            Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
            &s,
            bold(if beam_uas <= 28.0 { MINT } else { CORAL }),
        );
    } else {
        render_ascii(buf, r, mask, eht_data::max_baseline_glam(mask), beam_uas);
    }
}

fn draw_uv_plane(fb: &mut PixelFb, pal: Palette, mask: u16, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let grid = color_rgb(pal.grid);
    let text = color_rgb(pal.text);
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.42;
    let scale = rad / 10.5;
    for g in [2.5f32, 5.0, 7.5, 10.0] {
        fb.ring_aa(cx, cy, g * scale, grid, 0.75, 0.0, 0.48, false);
    }
    fb.line_aa((cx - rad, cy), (cx + rad, cy), grid, 0.7, 0.0, 0.42, false);
    fb.line_aa((cx, cy - rad), (cx, cy + rad), grid, 0.7, 0.0, 0.42, false);
    let cols = [primary, secondary, warn];
    for i in 0..STATIONS.len() {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        for j in (i + 1)..STATIONS.len() {
            if (mask & (1 << j)) == 0 {
                continue;
            }
            let col = cols[(i + j) % 3];
            draw_baseline_track(
                fb,
                (cx, cy),
                scale,
                STATIONS[i].xyz_m,
                STATIONS[j].xyz_m,
                col,
                text,
                phase,
            );
        }
    }
    fb.dot_glow(cx, cy, text, 3.0, 10.0, 0.9, true);
}

#[allow(clippy::too_many_arguments)]
fn draw_baseline_track(
    fb: &mut PixelFb,
    center: (f32, f32),
    scale: f32,
    a: [f32; 3],
    b: [f32; 3],
    col: [u8; 3],
    core: [u8; 3],
    phase: f32,
) {
    let mut pos = Vec::with_capacity(25);
    let mut neg = Vec::with_capacity(25);
    for step in -12..=12 {
        let ha = (step as f32 * 0.35) * (TAU / 24.0);
        let (u, v) = eht_data::baseline_uv_glambda(a, b, ha);
        pos.push((center.0 + u * scale, center.1 - v * scale));
        neg.push((center.0 - u * scale, center.1 + v * scale));
    }
    stage25d::draw_conduit_pulse(fb, &pos, col, core, phase, 1, 1.15);
    stage25d::draw_conduit_pulse(
        fb,
        &neg,
        stage25d::scale_rgb(col, 0.78),
        core,
        phase + 0.5,
        1,
        1.0,
    );
}

fn draw_psf_beam(fb: &mut PixelFb, pal: Palette, mask: u16, phase: f32) {
    const N: usize = 44;
    let psf = eht_data::synthesize_psf(mask, N);
    let side = (fb.w.min(fb.h) as f32 * 0.84).max(88.0);
    let ox = (fb.w as f32 - side) * 0.5;
    let oy = (fb.h as f32 - side) * 0.5;
    let cell = side / N as f32;
    for py in 0..N {
        for px in 0..N {
            let val = psf[py * N + px].powf(0.65);
            if val < 0.04 {
                continue;
            }
            let col = heat_rgb(pal, val);
            fill_rect_f(
                fb,
                ox + px as f32 * cell,
                oy + py as f32 * cell,
                cell + 0.8,
                cell + 0.8,
                col,
                0.25 + val * 0.72,
            );
        }
    }
    // Reference M87* 42 μas photon ring overlay (radius = 21 μas out of ±60 μas field).
    let ring_r = (21.0 / 60.0) * (side * 0.5);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.5);
    fb.ring_aa(
        cx,
        cy,
        ring_r,
        color_rgb(pal.text),
        1.2,
        3.0,
        0.78 + 0.15 * (phase * TAU).sin(),
        true,
    );
}

fn draw_vlbi_globe_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    mask: u16,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.65 + st.camera.yaw_off + phase * TAU * 0.12;
    let pitch = (0.32 + st.camera.pitch_off).clamp(-0.7, 1.15);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.0,
        Box3D::new(
            -1.35 / zoom,
            1.35 / zoom,
            -1.35 / zoom,
            1.35 / zoom,
            -1.35 / zoom,
            1.35 / zoom,
        ),
        [24.0, 22.0, 24.0, 24.0],
        fb.w as f32,
        fb.h as f32,
    );
    let grid = color_rgb(pal.grid);
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let text = color_rgb(pal.text);
    // Wireframe Earth latitude parallels.
    for lat in [-60i32, -30, 0, 30, 60] {
        let lr = (lat as f32).to_radians();
        let (y, r) = (lr.sin(), lr.cos());
        let mut prev = stage.pt((r, y, 0.0)).0;
        for s in 1..=36 {
            let a = TAU * s as f32 / 36.0;
            let next = stage.pt((r * a.cos(), y, r * a.sin())).0;
            fb.line_aa(prev, next, grid, 0.65, 0.0, 0.42, false);
            prev = next;
        }
    }
    let pts: Vec<(f32, f32)> = STATIONS
        .iter()
        .map(|s| {
            let la = s.lat_deg.to_radians();
            let lo = s.lon_deg.to_radians();
            stage
                .pt((la.cos() * lo.cos(), la.sin(), la.cos() * lo.sin()))
                .0
        })
        .collect();
    for i in 0..STATIONS.len() {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        fb.dot_glow(pts[i].0, pts[i].1, warn, 4.2, 11.0, 0.96, true);
        for j in (i + 1)..STATIONS.len() {
            if (mask & (1 << j)) == 0 {
                continue;
            }
            stage25d::draw_conduit_pulse(
                fb,
                &[pts[i], pts[j]],
                primary,
                text,
                phase + (i + j) as f32 * 0.11,
                2,
                1.15,
            );
        }
    }
    let _ = FRAC_PI_2;
}

fn draw_rail(buf: &mut Buffer, r: Rect, mask: u16, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " EHT 2017 M87* STATIONS", bold(TEAL));
    write(buf, row(r, 1), " Click station or [F] to toggle", fg(MUTED));
    let mut y = 4u16;
    for (i, st) in STATIONS.iter().enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let on = (mask & (1 << i)) != 0;
        let mark = if i == sel { "▸" } else { " " };
        let flag = if on { "[ON ]" } else { "[OFF]" };
        let l1 = format!("{mark}{} {} {:>4.0}m", st.code, flag, st.diam_m);
        let l2 = format!("  {} ({})", st.name, st.location);
        let sty = if !on {
            fg(MUTED)
        } else if i == sel {
            theme::selected()
        } else {
            bold(MINT)
        };
        write(buf, row(r, y), &l1, sty);
        write(buf, row(r, y + 1), &l2, fg(MUTED));
        y += 2;
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, mask: u16, max_b: f32, beam_uas: f32) {
    write(
        buf,
        row(r, 0),
        &format!(" EHT M87* VLBI (ASCII) MAX={max_b:.2}Gλ BEAM={beam_uas:.1}μas"),
        bold(TEAL),
    );
    for (i, st) in STATIONS.iter().enumerate() {
        let on = (mask & (1 << i)) != 0;
        let s = format!(
            " {} {} {:<18} {:<16} {:.1}m",
            if on { "[ON ]" } else { "[OFF]" },
            st.code,
            st.name,
            st.location,
            st.diam_m
        );
        write(
            buf,
            row(r, i as u16 + 2),
            &s,
            fg(if on { MINT } else { MUTED }),
        );
    }
}
