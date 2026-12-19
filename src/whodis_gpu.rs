//! HOLOCORE v3 high-DPI GPU framebuffer VFX for `WHODIS DOMAIN INTEL`.
//! 100% pure `theme::pal()` phosphor rendering across all 5 palettes (Y-up 3D stage).

#[path = "whodis_gpu_views.rs"]
mod extra;

use crate::{
    ext_ui::draw_bezier_conduit,
    holo::{
        color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    palette::Palette,
    providers::whodis::WhodisDossier,
    whodis_ctrl::WhodisView,
};
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Clone, Copy)]
pub(crate) struct WhodisInk {
    pub bg: [u8; 3],
    pub edge: [u8; 3],
    pub dim: [u8; 3],
    pub teal: [u8; 3],
    pub mint: [u8; 3],
    pub amber: [u8; 3],
    pub coral: [u8; 3],
    pub bright: [u8; 3],
    pub accent: [u8; 3],
}

impl WhodisInk {
    pub fn from_pal(pal: Palette) -> Self {
        Self {
            bg: color_rgb(pal.base),
            edge: color_rgb(pal.edge),
            dim: color_rgb(pal.muted),
            teal: color_rgb(pal.secondary),
            mint: color_rgb(pal.primary),
            amber: color_rgb(pal.warn),
            coral: color_rgb(pal.alert),
            bright: color_rgb(pal.text),
            accent: color_rgb(pal.reticle),
        }
    }
}

/// Parameters shared by all 4 HOLOCORE v3 Whodis visualizers.
#[derive(Clone, Copy)]
pub(crate) struct RenderArgs {
    pub view: WhodisView,
    pub sel: usize,
    pub zoom: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub phase: f32,
    pub scanning: bool,
}

pub(crate) fn render_fb(fb: &mut PixelFb, pal: Palette, d: &WhodisDossier, args: RenderArgs) {
    let ink = WhodisInk::from_pal(pal);
    match args.view {
        WhodisView::Citadel3D => draw_citadel_3d(fb, ink, d, args),
        WhodisView::DiagRadar => draw_diag_radar(fb, ink, d, args),
        WhodisView::DnsStack => extra::draw_dns_stack(fb, ink, d, args),
        WhodisView::PivotGraph => extra::draw_pivot_graph(fb, ink, d, args),
    }
    fb.apply_micro_scanlines(false, ink.bg);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn curved_conduit(
    fb: &mut PixelFb,
    a: (f32, f32),
    b: (f32, f32),
    lift: f32,
    rgb: [u8; 3],
    core: [u8; 3],
    phase: f32,
    beads: usize,
    hw: f32,
    alpha: f32,
) {
    let mx = (a.0 + b.0) * 0.5;
    let my = (a.1 + b.1) * 0.5 - lift;
    let c1 = ((a.0 + mx) * 0.5, (a.1 + my) * 0.5);
    let c2 = ((b.0 + mx) * 0.5, (b.1 + my) * 0.5);
    draw_bezier_conduit(fb, a, c1, c2, b, rgb, core, phase, beads, hw, alpha);
}

// ============================================================================
// VIEW 0: 3D HOLOGRAPHIC DOMAIN CITADEL (Drag-Orbit + 4 Orbital Layers, Y-up)
// ============================================================================

fn draw_citadel_3d(fb: &mut PixelFb, ink: WhodisInk, d: &WhodisDossier, args: RenderArgs) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let yaw = 0.42 + args.yaw + args.phase * TAU * 0.25;
    let pitch = (0.36 + args.pitch).clamp(0.12, 1.05);
    let bounds = Box3D::new(-1.32, 1.32, -0.64, 0.78, -1.32, 1.32);
    let stage = StageBox25::fit(
        yaw,
        pitch,
        3.15 / args.zoom.clamp(0.72, 1.75),
        bounds,
        [w * 0.03, h * 0.05, w * 0.03, h * 0.05],
        w,
        h,
    );
    draw_citadel_floor(fb, &stage, ink, d, args.phase);
    draw_citadel_rings(fb, &stage, ink, args.phase);
    draw_citadel_core(fb, &stage, ink, d, args.phase);
    draw_citadel_satellites(fb, &stage, ink, d, args);
    if args.scanning {
        draw_scan_helix(fb, &stage, ink, args.phase);
    }
}

fn draw_citadel_floor(
    fb: &mut PixelFb,
    stage: &StageBox25,
    ink: WhodisInk,
    d: &WhodisDossier,
    phase: f32,
) {
    let y = -0.58;
    stage25d::draw_floor_grid(
        fb,
        stage,
        (-1.22, 1.22),
        (-1.22, 1.22),
        y,
        8,
        8,
        ink.edge,
        0.22,
    );
    stage25d::draw_plane_ring(
        fb,
        stage,
        (0.0, y, 0.0),
        1.16,
        1.16,
        ink.teal,
        0.65,
        0.42,
        0,
    );
    stage25d::draw_plane_ring(
        fb,
        stage,
        (0.0, y, 0.0),
        0.76,
        0.76,
        ink.edge,
        0.55,
        0.34,
        4,
    );
    stage25d::draw_plane_ring(
        fb,
        stage,
        (0.0, y, 0.0),
        0.42,
        0.42,
        ink.mint,
        0.70,
        0.50,
        0,
    );
    draw_lifecycle_halo(fb, stage, ink, d, y + 0.02, phase);
    for k in 0..8 {
        let a = k as f32 * TAU / 8.0;
        let (p0, _) = stage.pt((a.cos() * 1.10, y, a.sin() * 1.10));
        let (p1, _) = stage.pt((a.cos() * 1.24, y, a.sin() * 1.24));
        fb.line_aa(p0, p1, ink.teal, 0.6, 0.8, 0.52, true);
    }
}

fn draw_lifecycle_halo(
    fb: &mut PixelFb,
    stage: &StageBox25,
    ink: WhodisInk,
    d: &WhodisDossier,
    y: f32,
    phase: f32,
) {
    let left = d.registration.days_to_expiry.unwrap_or(365).max(0) as f32;
    let total = (d.registration.age_days.max(30) as f32 + left).max(365.0);
    let frac = (1.0 - (left / total).clamp(0.0, 0.92)).clamp(0.18, 0.96);
    let halo_rgb = if left < 45.0 {
        ink.coral
    } else if left < 120.0 {
        ink.amber
    } else {
        ink.mint
    };
    let steps = 40usize;
    let limit = ((steps as f32) * frac) as usize;
    let mut prev = stage.pt((0.48, y, 0.0)).0;
    for i in 1..=limit {
        let a = (i as f32 / steps as f32) * TAU;
        let (pt, dz) = stage.pt((a.cos() * 0.48, y, a.sin() * 0.48));
        fb.line_aa(prev, pt, halo_rgb, 1.0, 2.0, 0.78 * stage.fade(dz), true);
        prev = pt;
    }
    let pa = phase * TAU;
    let (pulse, _) = stage.pt((pa.cos() * 0.48, y, pa.sin() * 0.48));
    fb.dot_glow(pulse.0, pulse.1, halo_rgb, 1.8, 5.5, 0.85, true);
}

fn draw_citadel_rings(fb: &mut PixelFb, stage: &StageBox25, ink: WhodisInk, phase: f32) {
    stage25d::draw_plane_ring(
        fb,
        stage,
        (0.0, -0.18, 0.0),
        0.74,
        0.74,
        ink.teal,
        0.7,
        0.52,
        0,
    );
    stage25d::draw_plane_ring(
        fb,
        stage,
        (0.0, 0.16, 0.0),
        1.04,
        1.04,
        ink.mint,
        0.75,
        0.54,
        0,
    );
    stage25d::draw_plane_ring(
        fb,
        stage,
        (0.0, 0.52, 0.0),
        0.54,
        0.54,
        ink.accent,
        0.75,
        0.58,
        0,
    );
    // Counter-tilted cryptographic gimbal ring above the citadel crown.
    let tilt_a = phase * TAU;
    let mut prev = stage
        .pt((
            tilt_a.cos() * 0.58,
            0.54 + 0.10 * tilt_a.cos(),
            tilt_a.sin() * 0.58,
        ))
        .0;
    for i in 1..=36 {
        let a = tilt_a + i as f32 * TAU / 36.0;
        let y = 0.54 + 0.10 * a.cos();
        let (p, dz) = stage.pt((a.cos() * 0.58, y, a.sin() * 0.58));
        fb.line_aa(prev, p, ink.teal, 0.65, 1.4, 0.44 * stage.fade(dz), true);
        prev = p;
    }
}

fn draw_citadel_core(
    fb: &mut PixelFb,
    stage: &StageBox25,
    ink: WhodisInk,
    d: &WhodisDossier,
    phase: f32,
) {
    let core_rgb = if d.scores.error > 0 {
        ink.coral
    } else if d.scores.warn > 1 {
        ink.amber
    } else {
        ink.mint
    };
    let plinth = Box3D::new(-0.27, 0.27, -0.58, -0.34, -0.27, 0.27);
    let tower = Box3D::new(-0.17, 0.17, -0.34, 0.30, -0.17, 0.17);
    let crown = Box3D::new(-0.10, 0.10, 0.30, 0.50, -0.10, 0.10);
    stage25d::draw_glass_prism(fb, stage, plinth, ink.teal, ink.bright, 76, false);
    stage25d::draw_glass_prism(fb, stage, tower, core_rgb, ink.bright, 118, false);
    stage25d::draw_glass_prism(fb, stage, crown, ink.bright, ink.mint, 140, false);
    // Internal rising holographic scan ring around the glass monolith.
    let scan_y = -0.30 + ((phase * 2.0) % 1.0) * 0.58;
    stage25d::draw_plane_ring(
        fb,
        stage,
        (0.0, scan_y, 0.0),
        0.23,
        0.23,
        ink.bright,
        0.85,
        0.74,
        0,
    );
    let (bot, _) = stage.pt((0.0, -0.58, 0.0));
    let (top, _) = stage.pt((0.0, 0.66, 0.0));
    fb.line_aa(bot, top, ink.bright, 0.7, 2.0, 0.42, true);
    fb.dot_glow(top.0, top.1, core_rgb, 2.8, 10.5, 0.90, true);
    fb.pixel_blip(top.0, top.1, core_rgb, ink.bright, 3);
}

struct SatNode {
    pos: (f32, f32, f32),
    rgb: [u8; 3],
    drop_floor: bool,
    size: f32,
    idx: usize,
}

fn draw_citadel_satellites(
    fb: &mut PixelFb,
    stage: &StageBox25,
    ink: WhodisInk,
    d: &WhodisDossier,
    args: RenderArgs,
) {
    let nodes = build_citadel_nodes(ink, d, args.phase);
    let (core_mid, _) = stage.pt((0.0, 0.04, 0.0));
    let mut order: Vec<(usize, f32)> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (i, stage.pt(n.pos).1))
        .collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1));

    for (ord_i, _) in order {
        draw_one_satellite(fb, stage, ink, core_mid, &nodes[ord_i], args);
    }
}

fn draw_one_satellite(
    fb: &mut PixelFb,
    stage: &StageBox25,
    ink: WhodisInk,
    core_mid: (f32, f32),
    n: &SatNode,
    args: RenderArgs,
) {
    let (pt, dz) = stage.pt(n.pos);
    let fade = stage.fade(dz);
    let selected = n.idx == args.sel;
    if n.drop_floor {
        stage25d::draw_drop_pillar(fb, stage, n.pos, -0.58, n.rgb, 0.48 * fade);
    }
    let (beads, hw, alpha) = if selected {
        (2, 0.95, 0.92)
    } else {
        (1, 0.55, 0.42 * fade)
    };
    curved_conduit(
        fb,
        core_mid,
        pt,
        18.0,
        n.rgb,
        ink.bright,
        (args.phase + n.idx as f32 * 0.17) % 1.0,
        beads,
        hw,
        alpha,
    );
    let hs = n.size * if selected { 1.38 } else { 1.0 };
    let b = Box3D::new(
        n.pos.0 - hs,
        n.pos.0 + hs,
        n.pos.1 - hs * 1.15,
        n.pos.1 + hs * 1.15,
        n.pos.2 - hs,
        n.pos.2 + hs,
    );
    let alpha_u8 = if selected { 165 } else { (105.0 * fade) as u32 };
    stage25d::draw_glass_prism(fb, stage, b, n.rgb, ink.bright, alpha_u8, false);
    let (cr, gr, ga) = if selected {
        (2.5, 10.0, 0.92)
    } else {
        (1.5, 5.2, 0.60 * fade)
    };
    fb.dot_glow(pt.0, pt.1, n.rgb, cr, gr, ga, true);
    if selected {
        fb.draw_target_reticle(pt.0, pt.1, ink.bright, ink.accent, 12.0, true);
    }
}

fn build_citadel_nodes(ink: WhodisInk, d: &WhodisDossier, phase: f32) -> Vec<SatNode> {
    let mut nodes = Vec::new();
    let mut idx = 0usize;
    let ns_n = d.registration.nameservers.len().clamp(1, 6);
    for i in 0..d.registration.nameservers.len().min(6) {
        let a = (i as f32 / ns_n as f32) * TAU + phase * 0.6;
        nodes.push(SatNode {
            pos: (a.cos() * 0.74, -0.18, a.sin() * 0.74),
            rgb: ink.teal,
            drop_floor: false,
            size: 0.058,
            idx,
        });
        idx += 1;
    }
    let net_n = d.networks.len().clamp(1, 6);
    for (i, net) in d.networks.iter().take(6).enumerate() {
        let a = (i as f32 / net_n as f32) * TAU + 0.52 - phase * 0.35;
        let rgb = if net.rpki_status.eq_ignore_ascii_case("invalid") {
            ink.coral
        } else if net.rpki_status.eq_ignore_ascii_case("valid") {
            ink.mint
        } else {
            ink.amber
        };
        nodes.push(SatNode {
            pos: (a.cos() * 1.04, 0.16, a.sin() * 1.04),
            rgb,
            drop_floor: true,
            size: 0.070,
            idx,
        });
        idx += 1;
    }
    let st_n = d.stack.len().clamp(1, 6);
    for i in 0..d.stack.len().min(6) {
        let a = (i as f32 / st_n as f32) * TAU + 0.25 + phase * 0.85;
        nodes.push(SatNode {
            pos: (a.cos() * 0.54, 0.52, a.sin() * 0.54),
            rgb: ink.accent,
            drop_floor: false,
            size: 0.050,
            idx,
        });
        idx += 1;
    }
    nodes
}

fn draw_scan_helix(fb: &mut PixelFb, stage: &StageBox25, ink: WhodisInk, phase: f32) {
    let y = -0.58 + ((phase * 3.0) % 1.0) * 1.24;
    stage25d::draw_plane_ring(
        fb,
        stage,
        (0.0, y, 0.0),
        1.12,
        1.12,
        ink.bright,
        1.2,
        0.88,
        0,
    );
    stage25d::draw_plane_ring(
        fb,
        stage,
        (0.0, y, 0.0),
        0.78,
        0.78,
        ink.mint,
        0.85,
        0.68,
        0,
    );
    for arm in 0..2 {
        let off = arm as f32 * std::f32::consts::PI;
        let mut prev: Option<(f32, f32)> = None;
        for step in 0..=28 {
            let t = step as f32 / 28.0;
            let a = off + t * TAU * 1.6 + phase * TAU * 2.0;
            let r = 0.88 - t * 0.34;
            let (pt, _) = stage.pt((a.cos() * r, -0.56 + t * 1.18, a.sin() * r));
            if let Some(p0) = prev {
                fb.line_aa(p0, pt, ink.mint, 0.8, 2.0, 0.72, true);
            }
            prev = Some(pt);
        }
    }
}

// ============================================================================
// VIEW 1: 6-AXIS TACTICAL DIAGNOSTICS RADAR & DELEGATION CASCADE
// ============================================================================

fn draw_diag_radar(fb: &mut PixelFb, ink: WhodisInk, d: &WhodisDossier, args: RenderArgs) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let cx = w * 0.30;
    let cy = h * 0.52;
    let rad = (w * 0.22).min(h * 0.38) * args.zoom.clamp(0.8, 1.25);
    draw_radar_chamber(fb, ink, cx, cy, rad, args.phase);
    draw_radar_polygon(fb, ink, d, cx, cy, rad, args.phase);
    draw_delegation_cascade(fb, ink, d, w, h, args.phase);
    draw_hardening_matrix(fb, ink, d, w, h);
}

fn draw_radar_chamber(fb: &mut PixelFb, ink: WhodisInk, cx: f32, cy: f32, rad: f32, phase: f32) {
    for ring in 1..=4 {
        let r = rad * (ring as f32 * 0.25);
        fb.ring_aa(
            cx,
            cy,
            r,
            ink.edge,
            0.6,
            0.8,
            if ring == 4 { 0.58 } else { 0.30 },
            false,
        );
        stage25d::draw_hex_ring(fb, (cx, cy), r, -FRAC_PI_2, ink.teal, 0.5, 0.0, 0.22, false);
    }
    let sweep = -FRAC_PI_2 + phase * TAU;
    stage25d::draw_sweep_wedge(
        fb,
        (cx, cy),
        rad * 0.99,
        rad * 0.99,
        sweep,
        0.56,
        ink.teal,
        0.26,
    );
    for i in 0..6 {
        let a = -FRAC_PI_2 + i as f32 * TAU / 6.0;
        let p1 = (cx + a.cos() * rad, cy + a.sin() * rad);
        let p2 = (cx + a.cos() * (rad + 8.0), cy + a.sin() * (rad + 8.0));
        fb.line_aa((cx, cy), p1, ink.edge, 0.55, 0.0, 0.38, false);
        fb.line_aa(p1, p2, ink.teal, 0.8, 1.4, 0.72, true);
    }
}

fn draw_radar_polygon(
    fb: &mut PixelFb,
    ink: WhodisInk,
    d: &WhodisDossier,
    cx: f32,
    cy: f32,
    rad: f32,
    phase: f32,
) {
    let mut pts = [(0.0f32, 0.0f32); 6];
    for (i, slot) in pts.iter_mut().enumerate() {
        let a = -FRAC_PI_2 + i as f32 * TAU / 6.0;
        let v = d.scores.values[i].clamp(0.14, 1.0);
        *slot = (cx + a.cos() * rad * v, cy + a.sin() * rad * v);
    }
    let fill_rgb = if d.scores.error > 0 {
        ink.coral
    } else if d.scores.warn > 1 {
        ink.amber
    } else {
        ink.mint
    };
    for i in 0..6 {
        let nxt = (i + 1) % 6;
        stage25d::fill_scan_tri(fb, (cx, cy), pts[i], pts[nxt], fill_rgb, 62);
        fb.line_aa(pts[i], pts[nxt], fill_rgb, 1.15, 2.6, 0.92, true);
    }
    for (i, pt) in pts.iter().enumerate() {
        let v = d.scores.values[i];
        let v_rgb = if v >= 0.72 {
            ink.mint
        } else if v >= 0.48 {
            ink.amber
        } else {
            ink.coral
        };
        let pulse = 4.5 + 2.4 * (phase * TAU + i as f32).sin().abs();
        fb.dot_glow(pt.0, pt.1, v_rgb, 2.0, pulse, 0.88, true);
        fb.pixel_blip(pt.0, pt.1, v_rgb, ink.bright, 2);
    }
    let avg = d.scores.values.iter().sum::<f32>() / 6.0;
    stage25d::draw_arc_band(
        fb,
        (cx, cy),
        rad * 0.16,
        rad * 0.24,
        -FRAC_PI_2,
        -FRAC_PI_2 + TAU * avg.clamp(0.08, 0.99),
        fill_rgb,
        0.82,
    );
}

fn draw_delegation_cascade(
    fb: &mut PixelFb,
    ink: WhodisInk,
    d: &WhodisDossier,
    w: f32,
    h: f32,
    phase: f32,
) {
    let x0 = w * 0.61;
    let x1 = w * 0.97;
    let y0 = h * 0.10;
    let y1 = h * 0.47;
    fb.fill_rect_over(
        x0 as usize,
        y0 as usize,
        (x1 - x0) as usize,
        (y1 - y0) as usize,
        ink.bg,
        0.38,
    );
    let hops = d.delegation.len().clamp(1, 4);
    let slot_h = (y1 - y0) / hops as f32;
    for i in 0..hops {
        let hy = y0 + (i as f32 + 0.56) * slot_h;
        let hop = d.delegation.get(i);
        let (rtt_norm, rgb) = match hop {
            Some(hp) => {
                let c = if hp.lame || hp.rcode != "NOERROR" {
                    ink.coral
                } else if hp.dnssec == "secure" {
                    ink.mint
                } else {
                    ink.teal
                };
                ((hp.rtt_ms / 36.0).clamp(0.20, 1.0), c)
            }
            None => (0.35, ink.teal),
        };
        let bx = x0 + 10.0;
        let bw = (x1 - x0 - 22.0) * rtt_norm;
        let bh = (slot_h * 0.24).clamp(6.0, 13.0);
        fb.fill_rect_over(
            bx as usize,
            hy as usize,
            bw as usize,
            bh as usize,
            rgb,
            0.42,
        );
        fb.line_aa((bx, hy + bh), (bx + bw, hy + bh), rgb, 0.9, 1.8, 0.92, true);
        fb.dot_glow(bx + bw, hy + bh * 0.5, rgb, 1.8, 5.5, 0.85, true);
        if i + 1 < hops {
            let pts = [
                (bx + 5.0, hy + bh),
                (bx + 5.0, y0 + ((i + 1) as f32 + 0.56) * slot_h),
            ];
            stage25d::draw_conduit_pulse(
                fb,
                &pts,
                ink.teal,
                ink.bright,
                (phase + i as f32 * 0.25) % 1.0,
                1,
                0.7,
            );
        }
    }
}

pub(crate) fn hardening_flags(d: &WhodisDossier) -> [(&'static str, bool); 12] {
    [
        ("HTTPS", d.web.status > 0 && d.web.status < 400),
        ("TLS1.3", d.tls.version.contains("1.3")),
        ("OCSP", d.tls.ocsp_stapled),
        ("HSTS", d.web.hsts),
        ("CSP", d.web.csp),
        ("XFO", d.web.frame_protection),
        ("NOSNIF", d.web.no_sniff),
        ("HTTP/3", d.web.http3),
        ("DNSSEC", d.registration.dnssec_signed),
        ("SPF", d.mail.spf_present),
        ("DMARC", d.mail.dmarc_present),
        (
            "RPKI",
            d.networks
                .iter()
                .any(|n| n.rpki_status.eq_ignore_ascii_case("valid")),
        ),
    ]
}

fn draw_hardening_matrix(fb: &mut PixelFb, ink: WhodisInk, d: &WhodisDossier, w: f32, h: f32) {
    let flags = hardening_flags(d);
    let x0 = w * 0.61;
    let y0 = h * 0.56;
    let cell_w = (w * 0.35) / 3.0;
    let cell_h = (h * 0.36) / 4.0;
    for (idx, (_, on)) in flags.iter().enumerate() {
        let col = (idx % 3) as f32;
        let row_i = (idx / 3) as f32;
        let rx = x0 + col * cell_w + 3.0;
        let ry = y0 + row_i * cell_h + 3.0;
        let rw = (cell_w - 6.0).max(8.0);
        let rh = (cell_h - 6.0).max(6.0);
        let rgb = if *on { ink.mint } else { ink.dim };
        fb.fill_rect_over(
            rx as usize,
            ry as usize,
            rw as usize,
            rh as usize,
            rgb,
            if *on { 0.28 } else { 0.08 },
        );
        let stroke = if *on { ink.mint } else { ink.edge };
        let alpha = if *on { 0.85 } else { 0.42 };
        fb.line_aa((rx, ry), (rx + rw, ry), stroke, 0.6, 0.8, alpha, *on);
        fb.line_aa(
            (rx, ry + rh),
            (rx + rw, ry + rh),
            stroke,
            0.6,
            0.8,
            alpha,
            *on,
        );
        fb.line_aa((rx, ry), (rx, ry + rh), stroke, 0.6, 0.8, alpha, *on);
        fb.line_aa(
            (rx + rw, ry),
            (rx + rw, ry + rh),
            stroke,
            0.6,
            0.8,
            alpha,
            *on,
        );
        if *on {
            fb.pixel_blip(rx + rw - 5.0, ry + 5.0, ink.mint, ink.bright, 2);
        }
    }
}
