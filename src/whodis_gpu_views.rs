//! HOLOCORE v3 VFX for Whodis View 2 (`DNS & STACK`) and View 3 (`PIVOT GRAPH`).

use super::{RenderArgs, WhodisInk, curved_conduit};
use crate::{
    holo::{
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    providers::whodis::{PivotKind, WhodisDossier},
};
use std::f32::consts::{FRAC_PI_2, TAU};

// ============================================================================
// VIEW 2: 3D DNS TTL CATHEDRAL + DUAL LIFESPAN CHRONOMETER + STACK STRATA
// ============================================================================

pub(super) fn draw_dns_stack(
    fb: &mut PixelFb,
    ink: WhodisInk,
    d: &WhodisDossier,
    args: RenderArgs,
) {
    draw_dns_cathedral(fb, ink, d, args);
    draw_lifespan_chronometer(fb, ink, d, args.phase);
    draw_stack_strata(fb, ink, d, args.phase);
}

fn draw_dns_cathedral(fb: &mut PixelFb, ink: WhodisInk, d: &WhodisDossier, args: RenderArgs) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let yaw = 0.54 + args.yaw + (args.phase * TAU).sin() * 0.08;
    let pitch = (0.40 + args.pitch).clamp(0.14, 1.0);
    let bounds = Box3D::new(-1.42, 1.42, -0.04, 1.15, -0.68, 0.68);
    let stage = StageBox25::fit(
        yaw,
        pitch,
        3.25 / args.zoom.clamp(0.75, 1.7),
        bounds,
        [w * 0.04, h * 0.05, w * 0.04, h * 0.44],
        w,
        h,
    );
    stage25d::draw_floor_grid(
        fb,
        &stage,
        (-1.36, 1.36),
        (-0.58, 0.58),
        0.0,
        10,
        4,
        ink.edge,
        0.25,
    );
    let count = d.dns_records.len().clamp(1, 12);
    for i in 0..count {
        let rec = d.dns_records.get(i);
        let t = if count > 1 {
            (i as f32 / (count - 1) as f32) * 2.0 - 1.0
        } else {
            0.0
        };
        let x = t * 1.16;
        let z = if i % 2 == 0 { -0.22 } else { 0.22 };
        let (ttl, rtype) = rec.map_or((300, "A"), |r| (r.ttl.max(10), r.rtype.as_str()));
        let height = (((ttl as f32).log10() - 0.8) / 4.4).clamp(0.18, 1.04);
        let rgb = dns_type_rgb(ink, rtype);
        let selected = i == args.sel % count;
        let b = Box3D::new(x - 0.075, x + 0.075, 0.0, height, z - 0.075, z + 0.075);
        stage25d::draw_glass_prism(
            fb,
            &stage,
            b,
            rgb,
            ink.bright,
            if selected { 172 } else { 104 },
            false,
        );
        let (top, _) = stage.pt((x, height, z));
        fb.dot_glow(
            top.0,
            top.1,
            rgb,
            if selected { 2.4 } else { 1.4 },
            if selected { 8.5 } else { 4.2 },
            if selected { 0.92 } else { 0.58 },
            true,
        );
        if selected {
            fb.draw_target_reticle(top.0, top.1, ink.bright, ink.accent, 11.0, true);
        }
    }
}

fn dns_type_rgb(ink: WhodisInk, rtype: &str) -> [u8; 3] {
    match rtype {
        "A" | "AAAA" => ink.mint,
        "NS" | "SOA" => ink.teal,
        "MX" => ink.amber,
        "DS" | "DNSKEY" | "CAA" => ink.accent,
        _ => ink.bright,
    }
}

fn draw_lifespan_chronometer(fb: &mut PixelFb, ink: WhodisInk, d: &WhodisDossier, phase: f32) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let cx = w * 0.25;
    let cy = h * 0.78;
    let r_out = (w * 0.15).min(h * 0.16);
    let r_in = r_out * 0.64;

    fb.ring_aa(cx, cy, r_out, ink.edge, 0.6, 0.8, 0.40, false);
    fb.ring_aa(cx, cy, r_in, ink.edge, 0.55, 0.8, 0.34, false);
    let reg_left = d.registration.days_to_expiry.unwrap_or(365).max(0) as f32;
    let reg_total = (d.registration.age_days.max(30) as f32 + reg_left).max(365.0);
    let reg_frac = (1.0 - (reg_left / reg_total)).clamp(0.12, 0.96);
    let reg_rgb = if reg_left < 45.0 {
        ink.coral
    } else if reg_left < 120.0 {
        ink.amber
    } else {
        ink.mint
    };
    stage25d::draw_arc_band(
        fb,
        (cx, cy),
        r_out * 0.82,
        r_out,
        -FRAC_PI_2,
        -FRAC_PI_2 + TAU * reg_frac,
        reg_rgb,
        0.82,
    );

    let tls_left = d.tls.days_left.unwrap_or(60).clamp(0, 365) as f32;
    let tls_frac = (tls_left / 90.0).clamp(0.08, 1.0);
    let tls_rgb = if tls_left < 18.0 {
        ink.coral
    } else if tls_left < 35.0 {
        ink.amber
    } else {
        ink.teal
    };
    stage25d::draw_arc_band(
        fb,
        (cx, cy),
        r_in * 0.70,
        r_in,
        -FRAC_PI_2,
        -FRAC_PI_2 + TAU * tls_frac,
        tls_rgb,
        0.86,
    );
    let a = -FRAC_PI_2 + phase * TAU;
    fb.dot_glow(
        cx + a.cos() * r_out * 0.91,
        cy + a.sin() * r_out * 0.91,
        ink.bright,
        1.6,
        4.8,
        0.84,
        true,
    );
}

fn draw_stack_strata(fb: &mut PixelFb, ink: WhodisInk, d: &WhodisDossier, phase: f32) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let x0 = w * 0.53;
    let bw = w * 0.43;
    let y_top = h * 0.62;
    let y_bot = h * 0.94;
    let layers = d.stack.len().clamp(1, 6);
    let step = (y_bot - y_top) / layers as f32;
    for i in 0..layers {
        let y0 = y_top + i as f32 * step + 2.0;
        let y1 = y0 + (step - 5.0).max(10.0);
        let skew = 14.0;
        let inset = (layers - 1 - i) as f32 * 3.0;
        let quad = [
            (x0 + inset + skew, y0),
            (x0 + bw - inset, y0),
            (x0 + bw - inset - skew, y1),
            (x0 + inset, y1),
        ];
        let rgb = match i % 3 {
            0 => ink.teal,
            1 => ink.mint,
            _ => ink.accent,
        };
        stage25d::fill_scan_quad(fb, quad, rgb, 60);
        for k in 0..4 {
            fb.line_aa(quad[k], quad[(k + 1) % 4], rgb, 0.75, 1.3, 0.84, true);
        }
        let pips = d
            .stack
            .get(i)
            .map_or(2, |s| if s.confidence == "HIGH" { 3 } else { 2 });
        for p in 0..pips {
            let px = quad[1].0 - 12.0 - p as f32 * 8.0;
            let py = (y0 + y1) * 0.5;
            fb.pixel_blip(px, py, ink.bright, ink.bright, 2);
        }
    }
    let spine = [(x0 + 6.0, y_bot), (x0 + 6.0 + layers as f32 * 3.0, y_top)];
    stage25d::draw_conduit_pulse(fb, &spine, ink.mint, ink.bright, phase, 2, 0.75);
}

// ============================================================================
// VIEW 3: INTERACTIVE ORBITAL ATTRIBUTION & PIVOT GRAPH
// ============================================================================

pub(super) fn draw_pivot_graph(
    fb: &mut PixelFb,
    ink: WhodisInk,
    d: &WhodisDossier,
    args: RenderArgs,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let cx = w * 0.50;
    let cy = h * 0.50;
    let rx = w * 0.35 * args.zoom.clamp(0.8, 1.25);
    let ry = h * 0.35 * args.zoom.clamp(0.8, 1.25);

    draw_pivot_rings(fb, ink, cx, cy, rx, ry, args.phase);
    let nodes = pivot_positions(d, cx, cy, rx, ry);
    draw_pivot_edges(fb, ink, (cx, cy), &nodes, args.sel, args.phase);
    draw_pivot_hub(fb, ink, (cx, cy), args.phase);
    draw_pivot_nodes(fb, ink, &nodes, args.sel, args.phase);
}

fn draw_pivot_rings(
    fb: &mut PixelFb,
    ink: WhodisInk,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    phase: f32,
) {
    stage25d::draw_ellipse_ring(fb, (cx, cy), rx * 0.54, ry * 0.54, ink.edge, 0.6, 0.36, 0);
    stage25d::draw_ellipse_ring(fb, (cx, cy), rx * 0.84, ry * 0.84, ink.teal, 0.7, 0.42, 0);
    stage25d::draw_ellipse_ring(fb, (cx, cy), rx * 1.02, ry * 1.02, ink.edge, 0.5, 0.28, 3);
    let sweep = phase * TAU;
    stage25d::draw_sweep_wedge(
        fb,
        (cx, cy),
        rx * 0.98,
        ry * 0.98,
        sweep,
        0.42,
        ink.teal,
        0.16,
    );
}

fn pivot_positions(
    d: &WhodisDossier,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
) -> Vec<((f32, f32), PivotKind, usize)> {
    let total = d.pivots.len().min(16);
    let mut out = Vec::with_capacity(total);
    for (i, piv) in d.pivots.iter().take(16).enumerate() {
        let a = -FRAC_PI_2 + (i as f32 / total.max(1) as f32) * TAU;
        let ring = match piv.kind {
            PivotKind::Nameserver | PivotKind::Mail => 0.56,
            PivotKind::Ip => 0.84,
            PivotKind::Asn | PivotKind::San | PivotKind::Related => 1.0,
        };
        out.push((
            (cx + a.cos() * rx * ring, cy + a.sin() * ry * ring),
            piv.kind,
            i,
        ));
    }
    out
}

fn pivot_rgb(ink: WhodisInk, kind: PivotKind) -> [u8; 3] {
    match kind {
        PivotKind::Nameserver => ink.teal,
        PivotKind::Ip => ink.mint,
        PivotKind::Asn => ink.accent,
        PivotKind::Mail => ink.amber,
        PivotKind::San | PivotKind::Related => ink.bright,
    }
}

fn draw_pivot_edges(
    fb: &mut PixelFb,
    ink: WhodisInk,
    hub: (f32, f32),
    nodes: &[((f32, f32), PivotKind, usize)],
    sel: usize,
    phase: f32,
) {
    let asn_pt = nodes
        .iter()
        .find(|(_, k, _)| *k == PivotKind::Asn)
        .map(|(p, _, _)| *p);
    for (pt, kind, idx) in nodes {
        let rgb = pivot_rgb(ink, *kind);
        let selected = *idx == sel;
        curved_conduit(
            fb,
            hub,
            *pt,
            16.0,
            rgb,
            ink.bright,
            (phase + *idx as f32 * 0.13) % 1.0,
            if selected { 2 } else { 1 },
            if selected { 0.95 } else { 0.55 },
            if selected { 0.94 } else { 0.46 },
        );
        if *kind == PivotKind::Ip
            && let Some(ap) = asn_pt
        {
            fb.line_aa(*pt, ap, ink.accent, 0.55, 1.0, 0.34, true);
        }
    }
}

fn draw_pivot_hub(fb: &mut PixelFb, ink: WhodisInk, hub: (f32, f32), phase: f32) {
    let pulse = 1.0 + 0.08 * (phase * TAU).sin();
    stage25d::fill_hex_glass(fb, hub, 26.0 * pulse, -FRAC_PI_2, ink.mint, 0.36);
    stage25d::draw_hex_ring(
        fb,
        hub,
        26.0 * pulse,
        -FRAC_PI_2,
        ink.bright,
        1.1,
        2.5,
        0.92,
        true,
    );
    stage25d::draw_hex_ring(
        fb,
        hub,
        36.0,
        phase * TAU * 0.25,
        ink.teal,
        0.65,
        1.4,
        0.52,
        true,
    );
    fb.dot_glow(hub.0, hub.1, ink.mint, 3.0, 11.0, 0.80, true);
}

fn draw_pivot_nodes(
    fb: &mut PixelFb,
    ink: WhodisInk,
    nodes: &[((f32, f32), PivotKind, usize)],
    sel: usize,
    phase: f32,
) {
    for (pt, kind, idx) in nodes {
        let rgb = pivot_rgb(ink, *kind);
        let selected = *idx == sel;
        let r = if selected { 13.0 } else { 8.5 };
        match kind {
            PivotKind::Asn => {
                stage25d::fill_hex_glass(fb, *pt, r, -FRAC_PI_2, rgb, 0.38);
                stage25d::draw_hex_ring(fb, *pt, r, -FRAC_PI_2, rgb, 0.95, 2.0, 0.92, true);
            }
            PivotKind::Nameserver => {
                fb.ring_aa(pt.0, pt.1, r, rgb, 0.85, 2.0, 0.88, true);
                fb.ring_aa(pt.0, pt.1, r * 0.55, ink.bright, 0.6, 1.2, 0.72, true);
            }
            _ => {
                fb.dot_glow(
                    pt.0,
                    pt.1,
                    rgb,
                    2.4,
                    r * 1.1,
                    if selected { 0.92 } else { 0.66 },
                    true,
                );
                fb.pixel_blip(pt.0, pt.1, rgb, ink.bright, if selected { 3 } else { 2 });
            }
        }
        if selected {
            let rr = 14.0 + 2.0 * (phase * TAU).sin().abs();
            fb.draw_target_reticle(pt.0, pt.1, ink.bright, ink.accent, rr, true);
        }
    }
}
