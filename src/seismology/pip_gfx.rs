//! Category-specific live mini GPU and Braille visualizers for the right-docked
//! Seismology Orbital PIP viewport:
//! - `Earthquake`: Live scrolling 3-axis broadband seismograph (`Z / N-S / E-W`)
//! - `Volcano`: Rotating 3D holographic caldera wireframe & glowing magma conduit
//! - `SubmarineVolcano`: Abyssal bathymetry sonar cross-section & vent chimney
//! - `PlateShift`: Animated subduction / spreading ridge / transform fault mechanics
use super::{
    globe::{event_hash, is_swarm_alert, lerp_rgb, volcano_alert_color},
    plates::{self, BoundaryClass},
};
use crate::{
    holo::{
        braille::BrailleGrid,
        color_rgb,
        fb::{PixelFb, bayer4},
    },
    model::{SeismicEvent, SeismicKind},
    palette::Palette,
    theme::{self, AMBER, CORAL, EDGE, MINT, TEAL},
};
use std::f32::consts::{PI, TAU};

pub(super) fn render_gpu(fb: &mut PixelFb, ev: &SeismicEvent, tick: u64) {
    let pal = theme::pal();
    match ev.kind {
        SeismicKind::Earthquake => draw_seismograph_gpu(fb, ev, tick, pal),
        SeismicKind::Volcano => draw_caldera_gpu(fb, ev, tick, pal),
        SeismicKind::SubmarineVolcano => draw_bathymetry_gpu(fb, ev, tick, pal),
        SeismicKind::PlateShift => draw_plate_mechanics_gpu(fb, ev, tick, pal),
    }
}

pub(super) fn render_braille(grid: &mut BrailleGrid, ev: &SeismicEvent, tick: u64) {
    match ev.kind {
        SeismicKind::Earthquake => draw_seismograph_braille(grid, ev, tick),
        SeismicKind::Volcano => draw_caldera_braille(grid, tick),
        SeismicKind::SubmarineVolcano => draw_bathymetry_braille(grid, tick),
        SeismicKind::PlateShift => draw_plate_mechanics_braille(grid, ev, tick),
    }
}

// ---------------------------------------------------------------------------
// 1. EARTHQUAKE — 3-Axis Broadband Seismograph (Z / N-S / E-W)
// ---------------------------------------------------------------------------

fn draw_seismograph_gpu(fb: &mut PixelFb, ev: &SeismicEvent, tick: u64, pal: Palette) {
    if fb.w < 16 || fb.h < 12 {
        return;
    }
    let mag_gain = ((ev.magnitude - 2.2) / 5.2).clamp(0.32, 1.05) as f32;
    let seed = event_hash(ev);
    let scroll = (tick as f32) * 0.022;
    let lanes = [
        (
            fb.h as f32 * 0.21,
            color_rgb(pal.primary),
            0.0_f32,
            0.88_f32,
        ),
        (
            fb.h as f32 * 0.50,
            color_rgb(pal.secondary),
            1.9_f32,
            0.98_f32,
        ),
        (
            fb.h as f32 * 0.79,
            if ev.magnitude >= 6.0 || ev.tsunami {
                color_rgb(pal.alert)
            } else {
                color_rgb(pal.warn)
            },
            3.4_f32,
            1.12_f32,
        ),
    ];
    let lane_amp = (fb.h as f32 * 0.145) * mag_gain;
    draw_seismo_arrival_markers(fb, scroll, pal);
    for (cy, col, phase_off, gain) in lanes {
        draw_seismo_lane_gpu(fb, cy, lane_amp * gain, col, scroll, phase_off, seed, pal);
    }
    if ev.tsunami && (tick / 6).is_multiple_of(2) {
        let y = fb.h.saturating_sub(2);
        fb.hline_1px(y, color_rgb(pal.alert), 0.94, 1);
    }
}

fn draw_seismo_arrival_markers(fb: &mut PixelFb, scroll: f32, pal: Palette) {
    let w = fb.w as f32;
    // Keep P-wave onset (~24%) and S-wave burst (~44%) cleanly visible with smooth subtle drift.
    let drift = (scroll * 0.06).sin() * 0.06;
    let px = ((0.24 + drift) * w) as usize;
    let sx = ((0.44 + drift) * w) as usize;
    fb.vline_1px(px, color_rgb(pal.secondary), 0.52, 3);
    fb.vline_1px(sx, color_rgb(pal.alert), 0.65, 2);
}

#[allow(clippy::too_many_arguments)]
fn draw_seismo_lane_gpu(
    fb: &mut PixelFb,
    cy: f32,
    amp: f32,
    col: [u8; 3],
    scroll: f32,
    phase_off: f32,
    seed: u64,
    pal: Palette,
) {
    fb.hline_1px(cy.round() as usize, color_rgb(pal.grid), 0.36, 4);
    // Crisp left channel indicator tick bar
    let y0 = (cy - 4.0).max(1.0) as usize;
    fb.fill_rect_over(2, y0, 2, 9, col, 0.85);
    let white = color_rgb(pal.text);
    let steps = (fb.w / 2).clamp(32, 180);
    let step_x = fb.w as f32 / steps as f32;
    let drift = (scroll * 0.06).sin() * 0.06;
    let mut prev: Option<(f32, f32)> = None;
    for i in 0..=steps {
        let u = i as f32 / steps as f32;
        let val = seismo_wave_sample(u - drift, scroll, phase_off, seed);
        let y = (cy - val * amp).clamp(1.0, fb.h.saturating_sub(2) as f32);
        let cur = (i as f32 * step_x, y);
        if let Some(a) = prev {
            let energy = (cur.1 - cy).abs() / amp.max(1.0);
            if energy > 0.32 {
                fb.area_fill_grad(a, cur, cy, col, 0.28);
            }
            let peak = energy > 0.62;
            let seg_col = if peak {
                lerp_rgb(col, white, 0.55)
            } else {
                col
            };
            fb.line_aa(
                a,
                cur,
                seg_col,
                if peak { 0.82 } else { 0.58 },
                1.2,
                0.94,
                true,
            );
        }
        prev = Some(cur);
    }
}

fn seismo_wave_sample(u: f32, scroll: f32, phase_off: f32, seed: u64) -> f32 {
    let env = seismo_envelope(u);
    let f_seed = 1.0 + ((seed % 11) as f32) * 0.04;
    let x = (u * 1.15 - scroll * 0.28) * TAU;
    let p_hf = (x * 27.0 * f_seed + phase_off).sin() * 0.52;
    let s_mid = (x * 13.0 + phase_off * 1.9).sin() * 0.42;
    let surf = (x * 5.8 + phase_off * 0.7).cos() * 0.24;
    let micro = (x * 39.0 + phase_off * 2.3).sin() * 0.04;
    (p_hf + s_mid + surf) * env + micro
}

fn seismo_envelope(u: f32) -> f32 {
    if u < 0.24 {
        0.04
    } else if u < 0.44 {
        let k = (u - 0.24) / 0.20;
        let onset = (k * 16.0).min(1.0);
        onset * (0.28 + 0.30 * (-k * 2.5).exp())
    } else {
        let k = (u - 0.44) / 0.56;
        let onset = (k * 18.0).min(1.0);
        onset * 1.08 * (-k * 2.6).exp() + 0.06
    }
}

// ---------------------------------------------------------------------------
// 2. VOLCANO — Rotating 3D Holographic Caldera Wireframe & Magma Conduit
// ---------------------------------------------------------------------------

fn draw_caldera_gpu(fb: &mut PixelFb, ev: &SeismicEvent, tick: u64, pal: Palette) {
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.66);
    let sx = fb.w as f32 * 0.39;
    let sy = fb.h as f32 * 0.46;
    let yaw = (tick as f32) * 0.025;
    let wire = color_rgb(pal.secondary);
    let hot = volcano_alert_color(&ev.alert, pal);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    draw_magma_conduit_gpu(fb, (cx, cy), (sx, sy), tick, hot, warn);
    let tiers = [
        (1.00_f32, -0.04_f32, wire),
        (0.72_f32, 0.24_f32, lerp_rgb(wire, warn, 0.22)),
        (0.48_f32, 0.52_f32, lerp_rgb(wire, hot, 0.52)),
        (0.28_f32, 0.78_f32, hot),
    ];
    let rings: [[(f32, f32); 12]; 4] = std::array::from_fn(|t| {
        project_caldera_ring((cx, cy), (sx, sy), tiers[t].0, tiers[t].1, yaw)
    });
    for t in 0..4 {
        draw_closed_wire_ring(fb, &rings[t], tiers[t].2, if t == 3 { 0.80 } else { 0.54 });
    }
    draw_caldera_flanks(fb, &rings, wire, hot);
    draw_pip_volcano_plume(fb, (cx, cy - sy * 0.78), sy, tick, hot, warn, white);
}

fn draw_caldera_flanks(
    fb: &mut PixelFb,
    rings: &[[(f32, f32); 12]; 4],
    wire: [u8; 3],
    hot: [u8; 3],
) {
    let mid = lerp_rgb(wire, hot, 0.35);
    for k in 0..12 {
        let nxt = (k + 1) % 12;
        fb.fill_tri_over(rings[2][k], rings[2][nxt], rings[3][k], hot, 0.12);
        fb.line_aa(rings[0][k], rings[1][k], wire, 0.48, 0.4, 0.65, true);
        fb.line_aa(rings[1][k], rings[2][k], mid, 0.52, 0.6, 0.78, true);
        fb.line_aa(rings[2][k], rings[3][k], hot, 0.60, 1.0, 0.90, true);
    }
}

fn project_caldera_ring(
    center: (f32, f32),
    scale: (f32, f32),
    rad: f32,
    elev: f32,
    yaw: f32,
) -> [(f32, f32); 12] {
    std::array::from_fn(|k| {
        let a = yaw + (k as f32) * (TAU / 12.0);
        let (s, c) = a.sin_cos();
        let px = center.0 + c * rad * scale.0;
        let py = center.1 - elev * scale.1 + s * rad * scale.0 * 0.28;
        (px, py)
    })
}

fn draw_closed_wire_ring(fb: &mut PixelFb, pts: &[(f32, f32)], col: [u8; 3], hw: f32) {
    let n = pts.len();
    for k in 0..n {
        fb.line_aa(pts[k], pts[(k + 1) % n], col, hw, 1.0, 0.88, true);
    }
}

fn draw_magma_conduit_gpu(
    fb: &mut PixelFb,
    center: (f32, f32),
    scale: (f32, f32),
    tick: u64,
    hot: [u8; 3],
    warn: [u8; 3],
) {
    let (cx, cy) = center;
    let chamber_y = (cy + scale.1 * 0.34).min(fb.h.saturating_sub(5) as f32);
    let crater_y = cy - scale.1 * 0.78;
    let pulse = 0.78 + 0.22 * ((tick as f32) * 0.12).sin();
    // Glowing subterranean magma chamber ellipse + hot core
    fb.dot_glow(cx, chamber_y, hot, 6.0, 16.0 * pulse, 0.70, true);
    fb.dot_glow(cx, crater_y, warn, 2.8, 8.0 * pulse, 0.95, true);
    for dx in [-2.8_f32, 0.0, 2.8] {
        let col = if dx == 0.0 { warn } else { hot };
        fb.line_aa(
            (cx + dx, chamber_y),
            (cx + dx * 0.52, crater_y),
            col,
            if dx == 0.0 { 1.25 } else { 0.60 },
            2.4,
            if dx == 0.0 { 0.94 } else { 0.58 },
            true,
        );
    }
    // Rising magma pulse beads inside conduit
    for k in 0..3 {
        let ph = ((tick as f32) * 0.03 + k as f32 / 3.0).fract();
        let py = chamber_y + (crater_y - chamber_y) * ph;
        fb.dot_glow(cx, py, warn, 1.5, 4.0, 0.92, true);
    }
}

fn draw_pip_volcano_plume(
    fb: &mut PixelFb,
    crater: (f32, f32),
    sy: f32,
    tick: u64,
    hot: [u8; 3],
    warn: [u8; 3],
    white: [u8; 3],
) {
    let rise = (crater.1 - 3.0).max(sy * 0.55);
    for k in 0..14u32 {
        let ph = ((tick as f32) * 0.025 + k as f32 / 14.0).fract();
        let py = crater.1 - ph * rise;
        let sway = (ph * 7.5 + k as f32 * 1.4).sin() * (3.5 + ph * 18.0);
        let px = crater.0 + sway;
        let col = if ph < 0.35 {
            lerp_rgb(warn, hot, ph / 0.35)
        } else {
            lerp_rgb(hot, white, (ph - 0.35) / 0.65)
        };
        fb.dot_glow(px, py, col, 1.1 + ph * 1.3, 3.2, (1.0 - ph) * 0.90, true);
    }
}

// ---------------------------------------------------------------------------
// 3. SUBMARINE VOLCANO — Abyssal Bathymetry Sonar Cross-Section
// ---------------------------------------------------------------------------

fn draw_bathymetry_gpu(fb: &mut PixelFb, ev: &SeismicEvent, tick: u64, pal: Palette) {
    if fb.w < 16 || fb.h < 12 {
        return;
    }
    let swarm = is_swarm_alert(&ev.alert);
    let sec = color_rgb(pal.secondary);
    let bio = lerp_rgb(sec, color_rgb(pal.reticle), 0.50);
    let vent_col = if swarm && (tick / 5).is_multiple_of(2) {
        color_rgb(pal.warn)
    } else {
        bio
    };
    shade_abyssal_water(fb, color_rgb(pal.night_bg), sec);
    let surf_y = (fb.h as f32 * 0.14).max(3.0);
    draw_ocean_surface(fb, surf_y, tick, sec);
    let (peak_x, peak_y) =
        draw_seafloor_ridge(fb, color_rgb(pal.primary), sec, color_rgb(pal.edge));
    draw_sonar_sweep_fan(fb, (peak_x, peak_y), tick, sec, vent_col);
    draw_sonar_sweep_arcs(fb, (peak_x, peak_y), tick, vent_col);
    draw_vent_chimney_pip(
        fb,
        (peak_x, peak_y),
        surf_y,
        tick,
        vent_col,
        color_rgb(pal.text),
    );
}

fn draw_sonar_sweep_fan(
    fb: &mut PixelFb,
    origin: (f32, f32),
    tick: u64,
    sec: [u8; 3],
    vent_col: [u8; 3],
) {
    let sweep = -PI * 0.5 + ((tick as f32) * 0.045).sin() * (PI * 0.38);
    let len = (fb.w.min(fb.h) as f32) * 0.62;
    for k in 0..4 {
        let a = sweep - (k as f32) * 0.055;
        let end = (
            origin.0 + a.cos() * len,
            (origin.1 + a.sin() * len).max(2.0),
        );
        let col = if k == 0 { vent_col } else { sec };
        fb.line_aa(
            origin,
            end,
            col,
            if k == 0 { 0.65 } else { 0.45 },
            1.2,
            0.52 - k as f32 * 0.11,
            true,
        );
    }
}

fn shade_abyssal_water(fb: &mut PixelFb, night: [u8; 3], sec: [u8; 3]) {
    let start_y = (fb.h / 7).max(2);
    let span = fb.h.saturating_sub(start_y).max(1) as f32;
    for y in (start_y..fb.h).step_by(2) {
        let depth = (y - start_y) as f32 / span;
        let tint = lerp_rgb(sec, night, (0.55 + 0.40 * depth).min(1.0));
        for x in (0..fb.w).step_by(2) {
            if depth * 0.48 > bayer4(x >> 1, y >> 1) * 0.55 {
                fb.blend_block(x, y, 2, tint, 0.24);
            }
        }
    }
}

fn draw_ocean_surface(fb: &mut PixelFb, surf_y: f32, tick: u64, sec: [u8; 3]) {
    let mut prev: Option<(f32, f32)> = None;
    let phase = (tick as f32) * 0.08;
    for x in (0..fb.w).step_by(4) {
        let fx = x as f32;
        let wy = surf_y + (fx * 0.09 + phase).sin() * 1.5;
        if let Some(a) = prev {
            fb.line_aa(a, (fx, wy), sec, 0.55, 0.8, 0.72, true);
        }
        prev = Some((fx, wy));
    }
}

fn draw_seafloor_ridge(fb: &mut PixelFb, prim: [u8; 3], sec: [u8; 3], edge: [u8; 3]) -> (f32, f32) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let peak_x = w * 0.52;
    let mut peak_y = h * 0.72;
    let mut prev: Option<(f32, f32)> = None;
    let steps = (fb.w / 3).clamp(24, 96);
    for i in 0..=steps {
        let u = i as f32 / steps as f32;
        let x = u * w;
        let y = seafloor_y(u, h);
        if (x - peak_x).abs() < w / steps as f32 {
            peak_y = y;
        }
        if let Some(a) = prev {
            fb.line_aa(a, (x, y), prim, 0.75, 1.4, 0.92, true);
            fb.line_aa((a.0, a.1 + 5.0), (x, y + 5.0), sec, 0.48, 0.0, 0.44, false);
            fb.line_aa(
                (a.0, a.1 + 10.0),
                (x, y + 10.0),
                edge,
                0.45,
                0.0,
                0.28,
                false,
            );
        }
        prev = Some((x, y));
    }
    (peak_x, peak_y)
}

fn seafloor_y(u: f32, h: f32) -> f32 {
    let base = h * 0.84;
    let d = (u - 0.52) / 0.18;
    let seamount = (-d * d).exp() * h * 0.28;
    let shoulder = (-((u - 0.22) / 0.14).powi(2)).exp() * h * 0.10
        + (-((u - 0.82) / 0.15).powi(2)).exp() * h * 0.08;
    let crag = (u * 29.0).sin() * 1.8 + (u * 61.0).cos() * 0.9;
    (base - seamount - shoulder + crag).clamp(h * 0.42, h - 3.0)
}

fn draw_sonar_sweep_arcs(fb: &mut PixelFb, origin: (f32, f32), tick: u64, col: [u8; 3]) {
    let max_r = (fb.w.min(fb.h) as f32) * 0.58;
    for k in 0..3 {
        let ph = ((tick as f32) * 0.022 + k as f32 / 3.0).fract();
        let rad = 5.0 + ph * max_r;
        let alpha = (1.0 - ph) * 0.76;
        draw_upper_sonar_arc(fb, origin, rad, col, alpha);
    }
}

fn draw_upper_sonar_arc(fb: &mut PixelFb, c: (f32, f32), rad: f32, col: [u8; 3], alpha: f32) {
    let mut prev: Option<(f32, f32)> = None;
    for i in 0..=18 {
        let a = PI + (i as f32 / 18.0) * PI;
        let pt = (c.0 + a.cos() * rad, c.1 + a.sin() * rad);
        if let Some(p) = prev {
            fb.line_aa(p, pt, col, 0.55, 1.0, alpha, true);
        }
        prev = Some(pt);
    }
}

fn draw_vent_chimney_pip(
    fb: &mut PixelFb,
    peak: (f32, f32),
    surf_y: f32,
    tick: u64,
    col: [u8; 3],
    white: [u8; 3],
) {
    let nozzle_y = (peak.1 - 10.0).max(surf_y + 8.0);
    fb.line_aa(
        (peak.0 - 4.0, peak.1 + 1.0),
        (peak.0 - 1.8, nozzle_y),
        col,
        0.85,
        1.6,
        0.94,
        true,
    );
    fb.line_aa(
        (peak.0 + 4.0, peak.1 + 1.0),
        (peak.0 + 1.8, nozzle_y),
        col,
        0.85,
        1.6,
        0.94,
        true,
    );
    fb.dot_glow(peak.0, nozzle_y, white, 1.6, 4.4, 0.96, true);
    let travel = (nozzle_y - surf_y - 3.0).max(6.0);
    for k in 0..10u32 {
        let ph = ((tick as f32) * 0.028 + k as f32 * 0.10).fract();
        let by = nozzle_y - ph * travel;
        let bx = peak.0 + (ph * 9.5 + k as f32 * 1.3).sin() * (3.0 + ph * 10.0);
        fb.dot_glow(
            bx,
            by,
            lerp_rgb(col, white, 0.5),
            1.0,
            2.5,
            (1.0 - ph) * 0.92,
            true,
        );
    }
}

// ---------------------------------------------------------------------------
// 4. PLATE SHIFT — Tectonic Fault Mechanics Diagram (SUB / DIV / TRF)
// ---------------------------------------------------------------------------

fn has_any(hay: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| hay.contains(n))
}

fn detect_fault_class(ev: &SeismicEvent) -> BoundaryClass {
    let tag = format!("{} {}", ev.plate, ev.detail).to_ascii_uppercase();
    if has_any(&tag, &["SUB", "TRENCH", "CONVERG"]) {
        return BoundaryClass::Subduction;
    }
    if has_any(&tag, &["DIV", "RIDGE", "SPREAD", "RIFT"]) {
        return BoundaryClass::Divergent;
    }
    if has_any(&tag, &["TRF", "TRANSFORM", "SHEAR", "STRIKE"]) {
        return BoundaryClass::Transform;
    }
    plates::nearest_boundary(ev.lat, ev.lon, 10.0).map_or(BoundaryClass::Subduction, |(_, _, c)| c)
}

fn draw_plate_mechanics_gpu(fb: &mut PixelFb, ev: &SeismicEvent, tick: u64, pal: Palette) {
    let speed = (0.015 + ev.slip_mm_yr.clamp(10.0, 120.0) as f32 * 0.00035).min(0.06);
    match detect_fault_class(ev) {
        BoundaryClass::Subduction => draw_subduction_diagram(fb, tick, speed, pal),
        BoundaryClass::Divergent => draw_divergent_diagram(fb, tick, speed, pal),
        BoundaryClass::Transform => draw_transform_diagram(fb, tick, speed, pal),
    }
}

fn draw_subduction_diagram(fb: &mut PixelFb, tick: u64, speed: f32, pal: Palette) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let sec = color_rgb(pal.secondary);
    let prim = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    // Faint glowing asthenosphere mantle under the wedge
    fb.dot_glow(w * 0.62, h * 0.80, alert, 8.0, 26.0, 0.22, true);
    // Overriding continental plate wedge (right) with subtle lithospheric strata
    let cont = [
        (w * 0.44, h * 0.36),
        (w * 0.94, h * 0.30),
        (w * 0.94, h * 0.56),
        (w * 0.58, h * 0.56),
    ];
    fb.fill_quad_over(cont, color_rgb(pal.fill_a), 0.34);
    fb.line_aa(
        (w * 0.50, h * 0.45),
        (w * 0.93, h * 0.43),
        color_rgb(pal.edge),
        0.45,
        0.0,
        0.55,
        false,
    );
    draw_poly_edges(fb, &cont, prim, 0.68);
    // Subducting oceanic slab diving left -> down-right
    let slab = [
        (w * 0.06, h * 0.38),
        (w * 0.42, h * 0.40),
        (w * 0.78, h * 0.86),
        (w * 0.68, h * 0.92),
        (w * 0.36, h * 0.54),
        (w * 0.06, h * 0.52),
    ];
    draw_poly_edges(fb, &slab, sec, 0.70);
    draw_subduction_benioff_fx(fb, (w, h), tick, speed, warn, alert);
    draw_motion_arrow(fb, (w * 0.12, h * 0.24), (w * 0.34, h * 0.24), warn);
    draw_motion_arrow(fb, (w * 0.86, h * 0.18), (w * 0.62, h * 0.18), prim);
}

fn draw_subduction_benioff_fx(
    fb: &mut PixelFb,
    (w, h): (f32, f32),
    tick: u64,
    speed: f32,
    warn: [u8; 3],
    alert: [u8; 3],
) {
    // Benioff interface focal bursts & seismic rings
    for k in 0..4 {
        let ph = ((tick as f32) * speed + k as f32 * 0.25).fract();
        let fx = w * (0.42 + ph * 0.34);
        let fy = h * (0.41 + ph * 0.45);
        let col = if k % 2 == 0 { alert } else { warn };
        fb.dot_glow(fx, fy, col, 1.6, 4.5, 0.94, true);
        if k == 1 {
            fb.ring_aa(
                fx,
                fy,
                3.0 + ph * 9.0,
                alert,
                0.50,
                0.8,
                (1.0 - ph) * 0.75,
                true,
            );
        }
    }
    // Rising volcanic-arc magma droplets from slab dehydration zone
    for k in 0..3 {
        let ph = ((tick as f32) * speed * 1.1 + k as f32 / 3.0).fract();
        let my = h * (0.64 - ph * 0.32);
        fb.dot_glow(w * 0.68, my, warn, 1.2, 3.2, (1.0 - ph * 0.5) * 0.88, true);
    }
}

fn draw_divergent_diagram(fb: &mut PixelFb, tick: u64, speed: f32, pal: Palette) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let prim = color_rgb(pal.primary);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    // Glowing arched asthenosphere upwelling dome beneath central rift
    fb.fill_tri_over(
        (w * 0.32, h * 0.92),
        (w * 0.50, h * 0.34),
        (w * 0.68, h * 0.92),
        alert,
        0.22,
    );
    fb.dot_glow(w * 0.50, h * 0.76, alert, 6.0, 18.0, 0.72, true);
    // Separating crust slabs with symmetric seafloor magnetic stripes
    let left = [
        (w * 0.06, h * 0.38),
        (w * 0.44, h * 0.34),
        (w * 0.40, h * 0.56),
        (w * 0.06, h * 0.56),
    ];
    let right = [
        (w * 0.56, h * 0.34),
        (w * 0.94, h * 0.38),
        (w * 0.94, h * 0.56),
        (w * 0.60, h * 0.56),
    ];
    fb.fill_quad_over(left, color_rgb(pal.fill_a), 0.34);
    fb.fill_quad_over(right, color_rgb(pal.fill_a), 0.34);
    for frac in [0.18_f32, 0.28, 0.36] {
        let lx = w * frac;
        let rx = w * (1.0 - frac);
        fb.line_aa((lx, h * 0.38), (lx, h * 0.54), prim, 0.48, 0.0, 0.45, false);
        fb.line_aa((rx, h * 0.38), (rx, h * 0.54), prim, 0.48, 0.0, 0.45, false);
    }
    draw_poly_edges(fb, &left, sec, 0.68);
    draw_poly_edges(fb, &right, sec, 0.68);
    fb.line_aa(
        (w * 0.50, h * 0.88),
        (w * 0.50, h * 0.36),
        warn,
        1.1,
        2.5,
        0.85,
        true,
    );
    for k in 0..6 {
        let ph = ((tick as f32) * speed * 1.2 + k as f32 / 6.0).fract();
        let py = h * (0.88 - ph * 0.56);
        let spread = (k as f32 - 2.5) * 2.8 * ph;
        fb.dot_glow(w * 0.50 + spread, py, warn, 1.4, 3.8, 1.0 - ph * 0.55, true);
    }
    draw_motion_arrow(fb, (w * 0.38, h * 0.20), (w * 0.14, h * 0.20), prim);
    draw_motion_arrow(fb, (w * 0.62, h * 0.20), (w * 0.86, h * 0.20), prim);
}

fn draw_transform_diagram(fb: &mut PixelFb, tick: u64, speed: f32, pal: Palette) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let ret = color_rgb(pal.reticle);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let mid_y = h * 0.50;
    let shift = ((tick as f32) * speed * 18.0).sin() * (w * 0.06);
    let top = [
        (w * 0.12 + shift, h * 0.16),
        (w * 0.88 + shift, h * 0.16),
        (w * 0.88 + shift, mid_y - 3.5),
        (w * 0.12 + shift, mid_y - 3.5),
    ];
    let bot = [
        (w * 0.12 - shift, mid_y + 3.5),
        (w * 0.88 - shift, mid_y + 3.5),
        (w * 0.88 - shift, h * 0.84),
        (w * 0.12 - shift, h * 0.84),
    ];
    fb.fill_quad_over(top, color_rgb(pal.fill_a), 0.32);
    fb.fill_quad_over(bot, color_rgb(pal.fill_b), 0.25);
    // Offset geological markers that slide with each lithospheric block
    for frac in [0.30_f32, 0.50, 0.70] {
        fb.line_aa(
            (w * frac + shift, h * 0.17),
            (w * frac + shift, mid_y - 4.0),
            sec,
            0.45,
            0.0,
            0.42,
            false,
        );
        fb.line_aa(
            (w * frac - shift, mid_y + 4.0),
            (w * frac - shift, h * 0.83),
            ret,
            0.45,
            0.0,
            0.42,
            false,
        );
    }
    draw_poly_edges(fb, &top, sec, 0.65);
    draw_poly_edges(fb, &bot, ret, 0.65);
    fb.line_aa(
        (w * 0.05, mid_y),
        (w * 0.95, mid_y),
        warn,
        0.90,
        2.2,
        0.95,
        true,
    );
    let ph = ((tick as f32) * speed * 1.4).fract();
    fb.ring_aa(
        w * 0.50,
        mid_y,
        3.0 + ph * 18.0,
        warn,
        0.58,
        1.2,
        (1.0 - ph) * 0.88,
        true,
    );
    fb.dot_glow(w * 0.50, mid_y, color_rgb(pal.text), 1.4, 3.6, 0.92, true);
    draw_motion_arrow(fb, (w * 0.24, h * 0.32), (w * 0.74, h * 0.32), sec);
    draw_motion_arrow(fb, (w * 0.76, h * 0.68), (w * 0.26, h * 0.68), ret);
}

fn draw_poly_edges(fb: &mut PixelFb, pts: &[(f32, f32)], col: [u8; 3], hw: f32) {
    for k in 0..pts.len() {
        fb.line_aa(pts[k], pts[(k + 1) % pts.len()], col, hw, 0.9, 0.88, true);
    }
}

fn draw_motion_arrow(fb: &mut PixelFb, a: (f32, f32), b: (f32, f32), col: [u8; 3]) {
    fb.line_aa(a, b, col, 0.78, 1.5, 0.95, true);
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = dx.hypot(dy).max(1e-3);
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy, ux);
    let h0 = (b.0 - ux * 5.0 + nx * 3.0, b.1 - uy * 5.0 + ny * 3.0);
    let h1 = (b.0 - ux * 5.0 - nx * 3.0, b.1 - uy * 5.0 - ny * 3.0);
    fb.line_aa(b, h0, col, 0.72, 1.0, 0.95, true);
    fb.line_aa(b, h1, col, 0.72, 1.0, 0.95, true);
}

// ---------------------------------------------------------------------------
// Braille Fallback PIP Renderers
// ---------------------------------------------------------------------------

fn draw_seismograph_braille(grid: &mut BrailleGrid, ev: &SeismicEvent, tick: u64) {
    let (w, h) = (grid.width(), grid.height());
    let scroll = (tick as f32) * 0.022;
    let seed = event_hash(ev);
    let lanes = [
        (h * 0.22, MINT, 0.0f32),
        (h * 0.50, TEAL, 1.9),
        (h * 0.78, CORAL, 3.4),
    ];
    for (cy, col, ph) in lanes {
        let mut prev: Option<(f64, f64)> = None;
        for i in 0..=28 {
            let u = i as f32 / 28.0;
            let val = f64::from(seismo_wave_sample(u, scroll, ph, seed));
            let pt = (f64::from(u) * w, (cy - val * h * 0.14).clamp(0.0, h - 1.0));
            if let Some(a) = prev {
                grid.line(a, pt, col, 4);
            }
            prev = Some(pt);
        }
    }
}

fn draw_caldera_braille(grid: &mut BrailleGrid, tick: u64) {
    let (w, h) = (grid.width(), grid.height());
    let (cx, cy) = (w * 0.5, h * 0.76);
    grid.line((cx - w * 0.35, cy), (cx - w * 0.10, h * 0.34), AMBER, 4);
    grid.line((cx + w * 0.35, cy), (cx + w * 0.10, h * 0.34), AMBER, 4);
    grid.line(
        (cx - w * 0.10, h * 0.34),
        (cx + w * 0.10, h * 0.34),
        CORAL,
        5,
    );
    let ph = (tick % 20) as f64 / 20.0;
    grid.dot(cx, h * (0.30 - ph * 0.22), CORAL, 5);
}

fn draw_bathymetry_braille(grid: &mut BrailleGrid, tick: u64) {
    let (w, h) = (grid.width(), grid.height());
    grid.grid_hline(h * 0.18, TEAL, 2);
    let mut prev: Option<(f64, f64)> = None;
    for i in 0..=24 {
        let u = i as f32 / 24.0;
        let pt = (f64::from(u) * w, f64::from(seafloor_y(u, h as f32)));
        if let Some(a) = prev {
            grid.line(a, pt, MINT, 4);
        }
        prev = Some(pt);
    }
    let rad = 2.0 + ((tick % 24) as f64 / 24.0) * h * 0.4;
    grid.ring((w * 0.52, h * 0.56), rad, TEAL, 3);
}

fn draw_plate_mechanics_braille(grid: &mut BrailleGrid, ev: &SeismicEvent, tick: u64) {
    let (w, h) = (grid.width(), grid.height());
    match detect_fault_class(ev) {
        BoundaryClass::Subduction => {
            grid.line((w * 0.1, h * 0.4), (w * 0.45, h * 0.4), TEAL, 4);
            grid.line((w * 0.45, h * 0.4), (w * 0.8, h * 0.85), CORAL, 5);
            grid.line((w * 0.45, h * 0.35), (w * 0.9, h * 0.35), MINT, 4);
        }
        BoundaryClass::Divergent => {
            grid.line((w * 0.08, h * 0.45), (w * 0.42, h * 0.40), TEAL, 4);
            grid.line((w * 0.58, h * 0.40), (w * 0.92, h * 0.45), TEAL, 4);
            grid.line((w * 0.50, h * 0.85), (w * 0.50, h * 0.35), AMBER, 5);
        }
        BoundaryClass::Transform => {
            grid.line((w * 0.1, h * 0.5), (w * 0.9, h * 0.5), AMBER, 5);
            let off = ((tick % 24) as f64 / 24.0) * w * 0.3;
            grid.dot(w * 0.2 + off, h * 0.32, MINT, 4);
            grid.dot(w * 0.8 - off, h * 0.68, EDGE, 4);
        }
    }
}
