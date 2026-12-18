//! View 6: 3D Darknet Multi-Hop Onion Trace with continuously varying morphing loop animation.
//!
//! Smoothly morphs the 3D relay constellation across 4 evolving orbital topologies (Sphere,
//! Dual-Ring Torus, Double Helix, Nested Star Cluster), runs dynamic primary + decoy circuits,
//! and cycles 3 distinct white-hat counter-trace visual modes on every loop wave.
use super::{BattlePhase, BattleSnap, OpsecColors, lerp_rgb, sim};
use crate::{holo::fb::PixelFb, scenes::SceneState, theme};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::TAU;

const NAMES: [&str; 14] = [
    "TOR-IS",
    "EXIT-CH",
    "VPN-JP",
    "PROXY-RO",
    "MIX-NL",
    "RELAY-SE",
    "DARK-07",
    "NODE-SG",
    "JUMP-DE",
    "ENTRY-CA",
    "GUARD-FI",
    "HONEYPOT",
    "SINKHOLE",
    "C2-ORIGIN",
];
const TOPO_NAMES: [&str; 4] = ["SPHERE", "TORUS", "HELIX", "CLUSTER"];
const HONEYPOT: usize = 11;
const SINKHOLE: usize = 12;
const ORIGIN: usize = 13;
const HOPS: usize = 6;
const STRIP: u16 = 22;
const MORPH_PERIOD: f32 = 6.5; // smoothly morph topology every 6.5s
type Point = (f32, f32);
type P3 = (f32, f32, f32);
type Rgb = [u8; 3];

pub fn render(
    buf: &mut Buffer,
    body: Rect,
    state: &SceneState,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    let trace = Trace::new(snap);
    let mut canvas = body;
    if body.width >= 76 && body.height >= 14 {
        canvas.width -= STRIP;
        let strip = Rect::new(canvas.right(), body.y, STRIP, body.height);
        draw_strip(buf, strip, &trace, snap, cols, state.reduced_color);
    }
    super::present_pixel_view(buf, canvas, state, snap, cols, 5, |fb| {
        draw(fb, &trace, snap, cols);
    });
}

struct Trace {
    route: [usize; HOPS],
    decoy_a: [usize; 4],
    decoy_b: [usize; 4],
    progress: f32,
    rotating: bool,
    variant: usize,
    topo_idx: usize,
}

impl Trace {
    fn new(snap: &BattleSnap) -> Self {
        let start = (snap.seed % HONEYPOT as u64) as usize + snap.wave as usize % HONEYPOT;
        let key = sim::mix64(snap.seed ^ u64::from(snap.wave));
        let stride = 1 + (key % (HONEYPOT - 1) as u64) as usize;
        let mut route = [ORIGIN; HOPS];
        for (i, relay) in route[1..HOPS - 1].iter_mut().enumerate() {
            *relay = (start + i * stride) % HONEYPOT;
        }
        route[HOPS - 1] = HONEYPOT;
        let decoy_a = [
            ORIGIN,
            (start + 2) % HONEYPOT,
            (start + 5) % HONEYPOT,
            (start + 8) % HONEYPOT,
        ];
        let decoy_b = [
            route[2],
            (start + 4) % HONEYPOT,
            (start + 7) % HONEYPOT,
            HONEYPOT,
        ];
        let progress = match snap.phase {
            BattlePhase::FirewallDrill => 0.7 * snap.phase_t,
            BattlePhase::BreachSpike => 0.7 + 0.9 * snap.phase_t,
            BattlePhase::GlitchAlert => 1.6 + 1.4 * snap.phase_t,
            BattlePhase::CounterSurge => 3.0 + 3.0 * snap.phase_t,
            BattlePhase::Patched => HOPS as f32,
            BattlePhase::Recon => 0.25 * snap.phase_t,
        };
        let topo_idx = ((snap.time / MORPH_PERIOD) as usize + snap.wave as usize) % 4;
        Self {
            route,
            decoy_a,
            decoy_b,
            progress,
            rotating: snap.phase == BattlePhase::Patched && snap.phase_t >= 0.62,
            variant: (snap.wave as usize + (snap.seed as usize & 3)) % 3,
            topo_idx,
        }
    }

    fn locked(&self, hop: usize) -> bool {
        self.progress >= (HOPS - hop) as f32
    }

    fn status(&self, hop: usize, cols: &OpsecColors) -> (&'static str, Rgb) {
        if self.rotating {
            ("ROTATING", cols.warn)
        } else if self.locked(0) {
            ("SINKHOLED", cols.patch)
        } else if self.locked(hop) {
            ("TRACED", cols.primary)
        } else if self.progress > (HOPS - hop - 1) as f32 {
            ("CORRELATING", cols.secondary)
        } else {
            ("OBFUSCATED", cols.danger)
        }
    }
}

fn layers(hop: usize) -> usize {
    (HOPS - hop).div_ceil(2)
}

#[derive(Clone, Copy)]
struct Node {
    xy: Point,
    depth: f32,
    scale: f32,
}

fn topology_pos(topo: usize, i: usize, time: f32) -> P3 {
    if i == SINKHOLE {
        let (s, c) = (time * 0.75).sin_cos();
        return (0.08 * c, 0.04 * (time * 1.1).sin(), 0.08 * s);
    }
    let slot = (i + 1) % NAMES.len();
    match topo % 4 {
        0 => sphere_pos(slot, time),
        1 => torus_pos(slot, time),
        2 => helix_pos(slot, time),
        _ => cluster_pos(slot, time),
    }
}

fn sphere_pos(slot: usize, time: f32) -> P3 {
    let phase = slot as f32 * 2.399_963 + time * 0.42;
    let height = (slot as f32 - 6.5) / 6.8;
    let radius = (1.0 - height * height).max(0.04).sqrt();
    let (s, c) = phase.sin_cos();
    let bob = 0.05 * (time * 1.6 + phase).sin();
    (radius * c, height + bob, radius * s)
}

fn torus_pos(slot: usize, time: f32) -> P3 {
    let outer = slot.is_multiple_of(2);
    let r = if outer { 0.96 } else { 0.56 };
    let dir = if outer { 0.52 } else { -0.78 };
    let ang = (slot as f32 / NAMES.len() as f32) * TAU + time * dir;
    let (s, c) = ang.sin_cos();
    let y = if outer {
        0.24 * (ang * 2.0 + time).sin()
    } else {
        -0.28 * (ang * 2.0 - time).cos()
    };
    (r * c, y, r * s)
}

fn helix_pos(slot: usize, time: f32) -> P3 {
    let strand = if slot.is_multiple_of(2) {
        0.0
    } else {
        std::f32::consts::PI
    };
    let u = slot as f32 / (NAMES.len() - 1) as f32;
    let ang = u * TAU * 1.75 + time * 0.68 + strand;
    let r = 0.76 + 0.14 * (u * std::f32::consts::PI).sin();
    let y = (u - 0.5) * 1.65;
    (r * ang.cos(), y, r * ang.sin())
}

fn cluster_pos(slot: usize, time: f32) -> P3 {
    let ring = slot % 3;
    let r = [0.46, 0.82, 1.02][ring];
    let speed = [0.85, -0.50, 0.36][ring];
    let ang = slot as f32 * 1.37 + time * speed;
    let elev = [-0.55, 0.0, 0.55][ring] + 0.18 * (time * 1.2 + slot as f32).sin();
    (r * ang.cos(), elev, r * ang.sin())
}

fn smoothstep(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

fn lerp3(a: P3, b: P3, t: f32) -> P3 {
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

fn morphed_orbit(i: usize, time: f32, seed: u64) -> P3 {
    let offset = (seed % 4) as usize;
    let phase = time / MORPH_PERIOD;
    let cur = (phase.floor() as usize + offset) % 4;
    let next = (cur + 1) % 4;
    // Dwell 65% in current topology, then smoothly morph over the remaining 35%
    let frac = phase.fract();
    let blend = if frac > 0.65 {
        smoothstep((frac - 0.65) / 0.35)
    } else {
        0.0
    };
    let a = topology_pos(cur, i, time);
    if blend <= 0.001 {
        a
    } else {
        lerp3(a, topology_pos(next, i, time), blend)
    }
}

fn constellation(w: usize, h: usize, time: f32, seed: u64) -> [Node; NAMES.len()] {
    let tilt = 0.48 + 0.34 * (time * 0.31).sin();
    let roll = 0.22 * (time * 0.23).cos();
    let (st, ct) = tilt.sin_cos();
    let (sr, cr) = roll.sin_cos();
    let breath = 0.385 + 0.025 * (time * 0.55).sin();
    std::array::from_fn(|i| {
        let (x0, y0, z0) = morphed_orbit(i, time, seed);
        let x = x0 * cr - y0 * sr;
        let y = x0 * sr + y0 * cr;
        let depth = y * st + z0 * ct;
        let scale = 3.0 / (3.0 - depth).max(0.8);
        Node {
            xy: (
                w as f32 * (0.5 + x * scale * breath),
                h as f32 * (0.5 + (y * ct - z0 * st) * scale * breath),
            ),
            depth,
            scale,
        }
    })
}

fn draw(fb: &mut PixelFb, trace: &Trace, snap: &BattleSnap, cols: &OpsecColors) {
    let nodes = constellation(fb.w, fb.h, snap.time, snap.seed);
    let path = trace.route.map(|i| nodes[i].xy);
    let hub = nodes[SINKHOLE].xy;
    let unit = (fb.w.min(fb.h) as f32 * 0.009).clamp(0.55, 5.0);
    radar(fb, hub, snap.time, trace.variant, cols);
    draw_mesh_links(fb, &nodes, snap.time, cols);
    draw_decoy_circuit(fb, &nodes, &trace.decoy_a, snap.time, unit, cols);
    draw_decoy_circuit(fb, &nodes, &trace.decoy_b, snap.time + 1.3, unit, cols);
    traffic(fb, &path, trace, snap.time, unit, cols);
    counter_trace(fb, &path, trace, hub, snap.time, unit, cols);
    let mut order: [usize; NAMES.len()] = std::array::from_fn(|i| i);
    order.sort_unstable_by(|&a, &b| nodes[a].depth.total_cmp(&nodes[b].depth));
    for i in order {
        relay(fb, nodes[i], i, trace, snap.time, unit, cols);
    }
    draw_locks_and_waves(fb, &path, hub, trace, snap, unit, cols);
    fb.draw_hud_ticks(lerp_rgb(cols.grid, cols.primary, 0.5));
}

fn draw_mesh_links(fb: &mut PixelFb, nodes: &[Node; NAMES.len()], time: f32, cols: &OpsecColors) {
    for (i, node) in nodes.iter().enumerate() {
        for step in [3, 5] {
            let other = nodes[(i + step) % nodes.len()];
            let shimmer = 0.14 + 0.06 * (time * 1.8 + i as f32).sin();
            fb.line_aa(
                node.xy,
                other.xy,
                cols.secondary,
                0.42,
                0.0,
                shimmer * node.scale,
                true,
            );
        }
    }
}

fn draw_decoy_circuit(
    fb: &mut PixelFb,
    nodes: &[Node; NAMES.len()],
    hops: &[usize; 4],
    time: f32,
    unit: f32,
    cols: &OpsecColors,
) {
    let col = lerp_rgb(cols.danger_dim, cols.warn, 0.55);
    for (seg, &[a_i, b_i]) in hops.array_windows().enumerate() {
        let a = nodes[a_i].xy;
        let b = nodes[b_i].xy;
        fb.line_aa(a, b, col, unit * 0.28, 0.4, 0.34, true);
        let t = (time * 2.2 - seg as f32 * 0.45).rem_euclid(1.8);
        if (0.0..1.0).contains(&t) {
            let p = along(a, b, t);
            fb.dot_glow(p.0, p.1, cols.warn, unit * 0.75, unit * 1.8, 0.72, true);
        }
    }
}

fn draw_locks_and_waves(
    fb: &mut PixelFb,
    path: &[Point; HOPS],
    hub: Point,
    trace: &Trace,
    snap: &BattleSnap,
    unit: f32,
    cols: &OpsecColors,
) {
    if trace.progress >= 1.0 {
        let idx = HOPS.saturating_sub(trace.progress as usize).min(HOPS - 1);
        let (x, y) = path[idx];
        let tighten = if trace.progress >= HOPS as f32 {
            0.0
        } else {
            1.0 - trace.progress.fract()
        };
        let gap = (unit * (5.0 + 3.0 * tighten)).max(4.0);
        fb.draw_target_reticle(x, y, cols.primary, cols.secondary, gap, true);
    }
    if trace.locked(0) {
        fb.line_aa(
            path[0],
            hub,
            cols.patch,
            unit * 0.65,
            unit * 1.2,
            0.92,
            true,
        );
        shockwave(fb, path[0], 1.0 - snap.phase_t, cols.patch);
    }
    if trace.rotating {
        let burst = ((snap.phase_t - 0.62) / 0.38).clamp(0.0, 1.0);
        shockwave(fb, hub, 1.0 - burst, cols.warn);
    }
    if snap.strike_pulse > 0.0 {
        shockwave(fb, hub, snap.strike_pulse, cols.patch);
    }
}

fn polar((x, y): Point, r: f32, angle: f32) -> Point {
    let (s, c) = angle.sin_cos();
    (x + c * r, y + s * r)
}

fn radar(fb: &mut PixelFb, center: Point, time: f32, variant: usize, cols: &OpsecColors) {
    let radius = fb.w.min(fb.h) as f32 * 0.46;
    for k in 1..=4 {
        fb.ring_aa(
            center.0,
            center.1,
            radius * k as f32 * 0.25,
            cols.secondary,
            0.4,
            0.2,
            0.18,
            true,
        );
    }
    for i in 0..48 {
        let bearing = TAU * i as f32 / 48.0 + time * 0.08;
        let len = if i % 6 == 0 { 0.92 } else { 0.975 };
        let a = polar(center, radius * len, bearing);
        let b = polar(center, radius, bearing);
        fb.line_aa(a, b, cols.primary, 0.5, 0.0, 0.38, true);
    }
    let sweeps: &[f32] = match variant {
        1 => &[0.0, std::f32::consts::PI],
        2 => &[0.0, TAU / 3.0, 2.0 * TAU / 3.0],
        _ => &[0.0],
    };
    let dir = if variant == 1 { -2.2 } else { 2.45 };
    for &off in sweeps {
        for i in (0..14).rev() {
            let end = polar(
                center,
                radius,
                time * dir + off - i as f32 * 0.032 * dir.signum(),
            );
            let power = if i == 0 {
                0.85
            } else {
                (14 - i) as f32 * 0.008
            };
            fb.line_aa(center, end, cols.primary, 0.52, 0.75, power, true);
        }
    }
}

fn shockwave(fb: &mut PixelFb, (x, y): Point, power: f32, color: Rgb) {
    let extent = fb.w.min(fb.h) as f32;
    let radius = extent * (0.04 + 0.68 * (1.0 - power));
    let width = (0.005 * extent).clamp(0.7, 3.0);
    fb.ring_aa(x, y, radius, color, width, width * 4.0, power, true);
    fb.ring_aa(x, y, radius * 0.84, color, 0.5, width, power * 0.7, true);
}

fn along(a: Point, b: Point, t: f32) -> Point {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn traffic(
    fb: &mut PixelFb,
    path: &[Point; HOPS],
    trace: &Trace,
    time: f32,
    unit: f32,
    cols: &OpsecColors,
) {
    for (hop, &[a, b]) in path.array_windows().enumerate() {
        if trace.locked(hop) {
            continue;
        }
        fb.line_aa(a, b, cols.danger, unit * 0.48, unit * 1.1, 0.62, false);
        let speed = 4.2 + (trace.variant as f32) * 0.85;
        let clock = (time * speed - hop as f32 * 0.85).rem_euclid(2.2);
        for offset in [0.0, 0.18, 0.36] {
            let t = clock - offset;
            if (0.0..1.0).contains(&t) {
                let head = along(a, b, t);
                let tail = along(a, b, (t - 0.17).max(0.0));
                let power = 1.0 - offset * 1.4;
                fb.line_aa(
                    tail,
                    head,
                    cols.danger,
                    unit * 0.72,
                    unit * 1.2,
                    power,
                    true,
                );
                fb.dot_glow(
                    head.0,
                    head.1,
                    cols.danger_hot,
                    unit * 1.1,
                    2.2 * unit,
                    power,
                    true,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn counter_trace(
    fb: &mut PixelFb,
    path: &[Point; HOPS],
    trace: &Trace,
    hub: Point,
    time: f32,
    unit: f32,
    cols: &OpsecColors,
) {
    let mut source = hub;
    let sign = if trace.variant == 1 { -1.0 } else { 1.0 };
    for (step, &target) in path.iter().rev().enumerate() {
        let t = (trace.progress - step as f32).min(1.0);
        if t <= 0.0 {
            break;
        }
        let bend = ((target.1 - source.1) * sign, (source.0 - target.0) * sign);
        let mut prev = source;
        for i in 1..=16 {
            let u = t * i as f32 / 16.0;
            let mid = along(source, target, u);
            let lift = 0.62 * u * (1.0 - u);
            let p = (mid.0 + bend.0 * lift, mid.1 + bend.1 * lift);
            fb.line_aa(
                prev,
                p,
                cols.secondary,
                unit * 0.48,
                unit * 0.9,
                0.80,
                false,
            );
            prev = p;
        }
        if trace.variant == 1 {
            // Dual-pincer triangulation vector from Sinkhole directly onto active node
            fb.line_aa(hub, target, cols.patch, 0.55, 1.2, 0.45, true);
        } else if trace.variant == 2 && t >= 0.98 {
            // Sonar correlation pulse on traced relays
            let pulse = (time * 2.1 + step as f32 * 0.25).fract();
            fb.ring_aa(
                target.0,
                target.1,
                unit * (4.0 + pulse * 14.0),
                cols.primary,
                0.55,
                1.2,
                (1.0 - pulse) * 0.65,
                true,
            );
        }
        if t < 1.0 {
            fb.line_aa(hub, prev, cols.primary, 0.58, 0.8, 0.74, true);
            fb.dot_glow(
                prev.0,
                prev.1,
                cols.primary,
                unit * 1.1,
                3.2 * unit,
                1.0,
                true,
            );
        }
        source = target;
    }
}

fn relay(
    fb: &mut PixelFb,
    node: Node,
    i: usize,
    trace: &Trace,
    time: f32,
    unit: f32,
    cols: &OpsecColors,
) {
    let (x, y) = node.xy;
    let r = unit * node.scale;
    let color = if let Some(hop) = trace.route.iter().position(|&id| id == i) {
        if !trace.locked(hop) {
            shells(fb, node.xy, layers(hop), time + i as f32, r, 1.0, cols);
        } else if trace.progress - ((HOPS - hop) as f32) < 0.75 {
            // Peeling burst animation right as the onion layer decrypts!
            let peel = (trace.progress - (HOPS - hop) as f32) / 0.75;
            shells(
                fb,
                node.xy,
                1,
                time * 2.0 + i as f32,
                r * (1.0 + peel * 1.8),
                1.0 - peel,
                cols,
            );
        }
        trace.status(hop, cols).1
    } else if i == SINKHOLE {
        cols.patch
    } else {
        lerp_rgb(cols.grid, cols.secondary, 0.55 + node.depth * 0.33)
    };
    if i == HONEYPOT || i == SINKHOLE {
        let pulse = (time * 1.6).fract();
        fb.ring_aa(
            x,
            y,
            r * (3.0 + 5.5 * pulse),
            cols.patch,
            0.62,
            r,
            1.0 - pulse,
            true,
        );
    }
    fb.dot_glow(x, y, color, r * 1.5, r * 3.0, 0.96, false);
    fb.dot_glow(x, y, cols.white, r * 0.54, r * 0.5, 0.84, true);
}

#[allow(clippy::too_many_arguments)]
fn shells(
    fb: &mut PixelFb,
    center: Point,
    count: usize,
    time: f32,
    r: f32,
    fade: f32,
    cols: &OpsecColors,
) {
    for (layer, speed) in [3.6, -2.7, 2.2].into_iter().take(count).enumerate() {
        let radius = r * (3.6 + layer as f32 * 2.25);
        let angle = time * speed;
        fb.ring_aa(
            center.0,
            center.1,
            radius,
            cols.danger,
            0.48,
            0.42,
            0.52 * fade,
            false,
        );
        let dir = speed.signum();
        let mut tip = polar(center, radius, angle);
        for k in 1..=6 {
            let next = polar(center, radius, angle + dir * k as f32 * 0.18);
            fb.line_aa(tip, next, cols.danger, 0.55, r * 0.7, 0.74 * fade, true);
            tip = next;
        }
        fb.dot_glow(
            tip.0,
            tip.1,
            cols.danger_hot,
            r * 0.56,
            r,
            0.96 * fade,
            true,
        );
    }
}

fn counter(buf: &mut Buffer, area: Rect, label: &str, mut n: u32, color: Color) {
    buf.set_string(area.x + 1, area.y, label, theme::bold(color));
    let mut x = area.right() - 2;
    loop {
        buf[(x, area.y)]
            .set_char(char::from(b'0' + (n % 10) as u8))
            .set_style(theme::bold(color));
        n /= 10;
        if n == 0 || x <= area.x + 1 {
            break;
        }
        x -= 1;
    }
}

fn strip_color(rgb: Rgb, cols: &OpsecColors, reduced: bool) -> Color {
    if !reduced {
        Color::Rgb(rgb[0], rgb[1], rgb[2])
    } else if rgb == cols.danger {
        Color::Yellow
    } else if rgb == cols.patch || rgb == cols.primary {
        Color::Green
    } else {
        Color::White
    }
}

fn draw_strip(
    buf: &mut Buffer,
    area: Rect,
    trace: &Trace,
    snap: &BattleSnap,
    cols: &OpsecColors,
    reduced: bool,
) {
    let pal = theme::pal();
    let bg = if reduced { Color::Black } else { pal.bar };
    let text = if reduced { Color::White } else { pal.text };
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            buf[(x, y)].set_char(' ').set_fg(text).set_bg(bg);
        }
    }
    let accent = strip_color(cols.primary, cols, reduced);
    counter(buf, area, "CIRCUIT #", snap.wave, accent);
    if area.height >= 18 {
        let topo = TOPO_NAMES[trace.topo_idx % TOPO_NAMES.len()];
        let mode = ["REV-TRACE", "PINCER", "SONAR"][trace.variant % 3];
        buf.set_string(
            area.x + 1,
            area.y + 1,
            format!("{topo:<7} {mode}"),
            theme::fg(strip_color(cols.secondary, cols, reduced)),
        );
    }
    let top_off = if area.height >= 20 { 3 } else { 1 };
    let spacing = ((area.height.saturating_sub(top_off + 1)) / HOPS as u16).clamp(1, 3);
    for (hop, &id) in trace.route.iter().enumerate() {
        let y = area.y + top_off + spacing * hop as u16;
        if y + 1 >= area.bottom() {
            break;
        }
        let (status, rgb) = trace.status(hop, cols);
        let style = theme::fg(strip_color(rgb, cols, reduced));
        buf.set_string(
            area.x + 1,
            y,
            ["01", "02", "03", "04", "05", "06"][hop],
            style,
        );
        buf.set_string(area.x + 4, y, NAMES[id], theme::bold(text));
        buf.set_string(area.x + 18, y, ["L1", "L2", "L3"][layers(hop) - 1], style);
        if spacing >= 2 {
            buf.set_string(area.x + 4, y + 1, status, style);
        }
    }
    let footer = theme::row(area, area.height - 1);
    counter(
        buf,
        footer,
        "KEY ROTATE",
        snap.wave.saturating_sub(1),
        accent,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{opsec::OpsecMode, palette::ThemeId};

    fn frame(area: Rect, tick: u64, ascii: bool, reduced_color: bool) -> Buffer {
        crate::holo::kitty::suppress_frame();
        let snapshots = std::collections::BTreeMap::new();
        let state = SceneState {
            tick,
            clock: 0,
            seed: 42,
            rotation: 0,
            tracking: None,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            audio: None,
            signals: None,
            probe: None,
            observer: ("", 0.0, 0.0),
            demo: true,
            mesh: Default::default(),
            camera: Default::default(),
            scope_mode: Default::default(),
            plasma_mode: Default::default(),
            plasma_salt: 0,
            starfield_mode: Default::default(),
            starfield_salt: 0,
            matrix_mode: Default::default(),
            matrix_salt: 0,
            air_projection: Default::default(),
            opsec_ctrl: crate::opsec::OpsecCtrl {
                mode: OpsecMode::Onion,
                ..Default::default()
            },
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
            accent: theme::MINT,
            ascii,
            reduced_color,
            reactive: false,
            snapshots: &snapshots,
        };
        let mut buf = Buffer::empty(area);
        let snap = sim::sample(state.seed, tick, true, state.opsec_ctrl);
        let cols = OpsecColors::from_palette(ThemeId::PhosphorMint.palette());
        render(&mut buf, area, &state, &snap, &cols);
        buf
    }

    #[test]
    fn morphing_topologies_vary_continuously_over_loop() {
        let a = morphed_orbit(3, 1.0, 42);
        let b = morphed_orbit(3, MORPH_PERIOD + 1.0, 42);
        let c = morphed_orbit(3, MORPH_PERIOD * 2.0 + 1.0, 42);
        let dist =
            |p: P3, q: P3| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2) + (p.2 - q.2).powi(2)).sqrt();
        assert!(dist(a, b) > 0.15);
        assert!(dist(b, c) > 0.15);
    }

    #[test]
    fn renders_cleanly_across_sizes_and_modes() {
        for (w, h) in [(1, 1), (12, 4), (80, 24), (140, 40)] {
            for (ascii, reduced) in [(false, false), (true, false), (false, true)] {
                let buf = frame(Rect::new(0, 0, w, h), 140, ascii, reduced);
                if ascii {
                    assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
                }
            }
        }
    }
}
