//! Encrypted outbound traffic and the return trace from a honeypot to its source.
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
const HONEYPOT: usize = 11;
const SINKHOLE: usize = 12;
const ORIGIN: usize = 13;
const HOPS: usize = 6;
const STRIP: u16 = 22;
type Point = (f32, f32);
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
        draw_strip(buf, strip, &trace, snap.wave, cols, state.reduced_color);
    }
    super::present_pixel_view(buf, canvas, state, snap, cols, 5, |fb| {
        draw(fb, &trace, snap, cols);
    });
}

struct Trace {
    route: [usize; HOPS],
    progress: f32,
    rotating: bool,
}

impl Trace {
    fn new(snap: &BattleSnap) -> Self {
        // The eleven transit nodes form a prime-sized pool. Every nonzero
        // stride gives distinct hops, and the first relay changes every wave.
        let start = (snap.seed % HONEYPOT as u64) as usize + snap.wave as usize % HONEYPOT;
        let key = sim::mix64(snap.seed ^ u64::from(snap.wave));
        let stride = 1 + (key % (HONEYPOT - 1) as u64) as usize;
        let mut route = [ORIGIN; HOPS];
        for (i, relay) in route[1..HOPS - 1].iter_mut().enumerate() {
            *relay = (start + i * stride) % HONEYPOT;
        }
        route[HOPS - 1] = HONEYPOT;
        let progress = match snap.phase {
            BattlePhase::GlitchAlert => 2.0 * snap.phase_t,
            BattlePhase::CounterSurge => 2.0 + 4.0 * snap.phase_t,
            BattlePhase::Patched => HOPS as f32,
            _ => 0.0,
        };
        Self {
            route,
            progress,
            rotating: snap.phase == BattlePhase::Patched && snap.phase_t >= 0.65,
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

// Distribute the relays on a Fibonacci sphere, with C2 and the honeypot
// at opposite poles and the sinkhole orbiting close to the center.
fn orbit(i: usize, time: f32) -> (f32, f32, f32) {
    if i == SINKHOLE {
        let (s, c) = (time * 0.65).sin_cos();
        return (0.07 * c, 0.0, 0.07 * s);
    }
    let slot = (i + 1) % NAMES.len();
    let phase = slot as f32 * 2.399_963 + time * 0.37;
    let height = (slot as f32 - 6.0) / 6.5;
    let radius = (1.0 - height * height).sqrt();
    let (s, c) = phase.sin_cos();
    let bob = 0.045 * (time * 1.5 + phase).sin();
    (radius * c, height + bob, radius * s)
}

fn constellation(w: usize, h: usize, time: f32) -> [Node; NAMES.len()] {
    let (sin, cos) = (0.55 + 0.3 * (time * 0.38).sin()).sin_cos();
    std::array::from_fn(|i| {
        let (x, y, z) = orbit(i, time);
        let depth = y * sin + z * cos;
        let scale = 3.0 / (3.0 - depth);
        Node {
            xy: (
                w as f32 * (0.5 + x * scale * 0.395),
                h as f32 * (0.5 + (y * cos - z * sin) * scale * 0.395),
            ),
            depth,
            scale,
        }
    })
}

fn draw(fb: &mut PixelFb, trace: &Trace, snap: &BattleSnap, cols: &OpsecColors) {
    let nodes = constellation(fb.w, fb.h, snap.time);
    let path = trace.route.map(|i| nodes[i].xy);
    let hub = nodes[SINKHOLE].xy;
    let unit = (fb.w.min(fb.h) as f32 * 0.009).clamp(0.55, 5.0);
    radar(fb, hub, snap.time, cols);
    for (i, node) in nodes.iter().enumerate() {
        for step in [3, 5] {
            let other = nodes[(i + step) % nodes.len()];
            fb.line_aa(
                node.xy,
                other.xy,
                cols.secondary,
                0.4,
                0.0,
                0.16 * node.scale,
                true,
            );
        }
    }
    traffic(fb, &path, trace, snap.time, unit, cols);
    counter_trace(fb, &path, trace, hub, unit, cols);
    let mut order: [usize; NAMES.len()] = std::array::from_fn(|i| i);
    order.sort_unstable_by(|&a, &b| nodes[a].depth.total_cmp(&nodes[b].depth));
    for i in order {
        relay(fb, nodes[i], i, trace, snap.time, unit, cols);
    }
    if trace.progress >= 1.0 {
        let (x, y) = path[HOPS.saturating_sub(trace.progress as usize)];
        let tighten = if trace.progress >= HOPS as f32 {
            0.0
        } else {
            1.0 - trace.progress.fract()
        };
        let gap = (unit * (5.0 + 3.0 * tighten)).max(4.0);
        fb.draw_target_reticle(x, y, cols.primary, cols.secondary, gap, true);
    }
    if trace.locked(0) {
        fb.line_aa(path[0], hub, cols.patch, unit * 0.6, unit, 0.9, true);
        shockwave(fb, path[0], 1.0 - snap.phase_t, cols.patch);
    }
    if snap.strike_pulse > 0.0 {
        shockwave(fb, hub, snap.strike_pulse, cols.patch);
    }
    fb.draw_hud_ticks(lerp_rgb(cols.grid, cols.primary, 0.5));
}

fn polar((x, y): Point, r: f32, angle: f32) -> Point {
    let (s, c) = angle.sin_cos();
    (x + c * r, y + s * r)
}

fn radar(fb: &mut PixelFb, center: Point, time: f32, cols: &OpsecColors) {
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
        let bearing = TAU * i as f32 / 48.0;
        let len = if i % 6 == 0 { 0.93 } else { 0.975 };
        let a = polar(center, radius * len, bearing);
        let b = polar(center, radius, bearing);
        fb.line_aa(a, b, cols.primary, 0.5, 0.0, 0.38, true);
    }
    for i in (0..16).rev() {
        let end = polar(center, radius, time * 2.45 - i as f32 * 0.032);
        let power = if i == 0 {
            0.85
        } else {
            (16 - i) as f32 * 0.007
        };
        fb.line_aa(center, end, cols.primary, 0.52, 0.75, power, true);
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
        fb.line_aa(a, b, cols.danger, unit * 0.42, unit, 0.55, false);
        let clock = (time * 4.5 - hop as f32).rem_euclid(2.5);
        for offset in [0.0, 0.18, 0.36] {
            let t = clock - offset;
            if (0.0..1.0).contains(&t) {
                let head = along(a, b, t);
                let tail = along(a, b, (t - 0.16).max(0.0));
                let power = 1.0 - offset * 1.45;
                fb.line_aa(tail, head, cols.danger, unit * 0.65, unit, power, true);
                fb.dot_glow(
                    head.0,
                    head.1,
                    cols.danger_hot,
                    unit,
                    2.0 * unit,
                    power,
                    true,
                );
            }
        }
    }
}

fn counter_trace(
    fb: &mut PixelFb,
    path: &[Point; HOPS],
    trace: &Trace,
    hub: Point,
    unit: f32,
    cols: &OpsecColors,
) {
    let mut source = hub;
    for (step, &target) in path.iter().rev().enumerate() {
        let t = (trace.progress - step as f32).min(1.0);
        if t <= 0.0 {
            break;
        }
        let bend = (target.1 - source.1, source.0 - target.0);
        let mut prev = source;
        for i in 1..=16 {
            let u = t * i as f32 / 16.0;
            let mid = along(source, target, u);
            let lift = 0.68 * u * (1.0 - u);
            let p = (mid.0 + bend.0 * lift, mid.1 + bend.1 * lift);
            fb.line_aa(
                prev,
                p,
                cols.secondary,
                unit * 0.46,
                unit * 0.8,
                0.78,
                false,
            );
            prev = p;
        }
        if t < 1.0 {
            fb.line_aa(hub, prev, cols.primary, 0.55, 0.6, 0.7, true);
            fb.line_aa(hub, target, cols.primary, 0.42, 0.0, 0.42, true);
            fb.dot_glow(prev.0, prev.1, cols.primary, unit, 3.0 * unit, 1.0, true);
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
            shells(fb, node.xy, layers(hop), time + i as f32, r, cols);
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
            r * (3.0 + 5.0 * pulse),
            cols.patch,
            0.62,
            r,
            1.0 - pulse,
            true,
        );
    }
    fb.dot_glow(x, y, color, r * 1.45, r * 2.8, 0.96, false);
    fb.dot_glow(x, y, cols.white, r * 0.52, r * 0.5, 0.82, true);
}

fn shells(fb: &mut PixelFb, center: Point, count: usize, time: f32, r: f32, cols: &OpsecColors) {
    for (layer, speed) in [3.4, -2.6, 2.1].into_iter().take(count).enumerate() {
        let radius = r * (3.6 + layer as f32 * 2.25);
        let angle = time * speed;
        fb.ring_aa(
            center.0,
            center.1,
            radius,
            cols.danger,
            0.48,
            0.42,
            0.52,
            false,
        );
        let dir = speed.signum();
        let mut tip = polar(center, radius, angle);
        for k in 1..=6 {
            let next = polar(center, radius, angle + dir * k as f32 * 0.18);
            fb.line_aa(tip, next, cols.danger, 0.55, r * 0.7, 0.72, true);
            tip = next;
        }
        fb.dot_glow(tip.0, tip.1, cols.danger_hot, r * 0.54, r, 0.96, true);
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
        if n == 0 {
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
    wave: u32,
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
    counter(buf, area, "CIRCUIT #", wave, accent);
    let spacing = ((area.height - 2) / HOPS as u16).min(3);
    let offset = 1 + u16::from(area.height >= 21);
    for (hop, &id) in trace.route.iter().enumerate() {
        let y = area.y + offset + spacing * hop as u16;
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
        buf.set_string(area.x + 4, y + 1, status, style);
    }
    let footer = theme::row(area, area.height - 1);
    counter(buf, footer, "KEY ROTATE", wave.saturating_sub(1), accent);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{opsec::OpsecMode, palette::ThemeId};

    fn frame(area: Rect, tick: u64, ascii: bool, reduced_color: bool) -> Buffer {
        crate::holo::kitty::suppress_frame();
        let snapshots = Default::default();
        let state = SceneState {
            tick,
            clock: 0,
            seed: 42,
            rotation: 0,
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
            accent: theme::MINT,
            ascii,
            reduced_color,
            reactive: false,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            tracking: None,
            audio: None,
            signals: None,
            probe: None,
            observer: ("", 0.0, 0.0),
            demo: true,
            snapshots: &snapshots,
        };
        let snap = sim::sample(state.seed, tick, true, state.opsec_ctrl);
        let mut buf = Buffer::empty(area);
        render(
            &mut buf,
            area,
            &state,
            &snap,
            &OpsecColors::from_palette(theme::pal()),
        );
        buf
    }

    #[test]
    fn deterministic_viewports_and_fallbacks() {
        for (w, h) in [(1, 1), (8, 3), (80, 24), (160, 50)] {
            let area = Rect::new(2, 3, w, h);
            for (ascii, reduced) in [(false, false), (true, false), (false, true), (true, true)] {
                let buf = frame(area, 145, ascii, reduced);
                assert_eq!(buf, frame(area, 145, ascii, reduced));
                if ascii {
                    assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
                }
                if reduced {
                    assert!(buf.content.iter().all(|c| !matches!(c.fg, Color::Rgb(..))));
                }
                if w >= 80 {
                    assert_ne!(buf, frame(area, 146, ascii, reduced));
                }
            }
        }
    }

    #[test]
    fn strip_respects_both_thresholds_and_canvas_boundary() {
        for (w, h, wide) in [(75, 14, false), (76, 13, false), (76, 14, true)] {
            let area = Rect::new(4, 2, w, h);
            let buf = frame(area, 174, false, false);
            let canvas_w = if wide { w - STRIP } else { w };
            for row in buf.content.chunks_exact(w as usize) {
                let (canvas, strip) = row.split_at(canvas_w as usize);
                assert!(canvas.iter().all(|c| c.symbol() == "▀"));
                assert!(strip.iter().all(|c| c.symbol().is_ascii()));
            }
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert_eq!(
                text.matches("SINKHOLED").count(),
                if wide { HOPS } else { 0 }
            );
            assert_eq!(text.contains("KEY ROTATE"), wide);
        }
    }

    #[test]
    fn orbital_projections_stay_finite_and_in_frame() {
        for step in 0..120 {
            for node in constellation(640, 360, step as f32 * 0.29) {
                assert!((0.0..640.0).contains(&node.xy.0));
                assert!((0.0..360.0).contains(&node.xy.1));
                assert!(node.depth.is_finite());
                assert!((0.7..1.6).contains(&node.scale));
            }
        }
    }

    #[test]
    fn traces_back_to_origin_and_rekeys_between_waves() {
        let cols = OpsecColors::from_palette(theme::pal());
        let at = |tick| Trace::new(&sim::sample(42, tick, true, Default::default()));
        let first = at(0);
        for (i, id) in first.route.iter().enumerate() {
            assert!(!first.route[..i].contains(id));
        }
        assert_eq!(first.route[0], ORIGIN);
        assert_eq!(first.route[5], HONEYPOT);
        let partial = at(150);
        assert_eq!(partial.route, first.route);
        assert_eq!(partial.status(5, &cols).0, "TRACED");
        assert_eq!(partial.status(2, &cols).0, "CORRELATING");
        assert_eq!(partial.status(0, &cols).0, "OBFUSCATED");
        assert_eq!(at(174).status(0, &cols).0, "SINKHOLED");
        assert_eq!(at(193).status(0, &cols).0, "ROTATING");
        assert_ne!(at(195).route[1], first.route[1]);
    }

    #[test]
    fn manual_strike_lights_the_sinkhole_without_rerouting_mid_wave() {
        let cols = OpsecColors::from_palette(theme::pal());
        let mut ctrl = crate::opsec::OpsecCtrl::default();
        let before = sim::sample(42, 40, true, ctrl);
        ctrl.trigger_strike(36);
        let after = sim::sample(42, 40, true, ctrl);
        let trace = Trace::new(&before);
        assert_eq!(trace.route, Trace::new(&after).route);
        let mut fb = PixelFb::default();
        fb.resize_fill_bg(320, 180, cols.bg);
        draw(&mut fb, &trace, &before, &cols);
        let baseline = fb.rgba.clone();
        fb.fill_bg(cols.bg);
        draw(&mut fb, &trace, &after, &cols);
        assert_ne!(baseline, fb.rgba);
    }

    #[test]
    fn crimson_ops_separates_attack_trace_and_sinkhole() {
        let cols = OpsecColors::from_palette(ThemeId::CrimsonOps.palette());
        let trace = Trace::new(&sim::sample(42, 145, true, Default::default()));
        assert!(cols.red_theme);
        assert_eq!(trace.status(0, &cols).1, cols.danger);
        assert_eq!(trace.status(5, &cols).1, cols.primary);
        assert_ne!(cols.danger, cols.primary);
        assert_ne!(cols.danger, cols.patch);
        let mut fb = PixelFb::default();
        fb.resize_fill_bg(320, 180, cols.bg);
        radar(&mut fb, (160.0, 90.0), 1.0, &cols);
        let pixels = fb.rgba.as_chunks::<4>().0;
        assert!(pixels.iter().all(|p| p[0] >= p[2]));
        assert!(pixels.iter().any(|p| p[0] > 160));
    }
}
