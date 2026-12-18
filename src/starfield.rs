//! Multi-mode HD starfield engine with 6 distinct cosmic views.
//!
//! Modes: `DeepSpace`, `SpiralGalaxy`, `MeteorShower`, `NebulaCluster`, `PulsarArray`,
//! `WarpTunnel`. All motion uses strictly monotonic `state.tick` so nothing ever stalls
//! or reverses, and `--demo` stays 100% deterministic.

use crate::{
    holo::{self, braille, color_rgb, fb::PixelFb, kitty, palette_hash, sig_hash},
    palette::Palette,
    scenes::SceneState,
    theme::{self, BAR, MUTED, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{
    cell::RefCell,
    f64::consts::{FRAC_PI_4, TAU},
    rc::Rc,
    sync::OnceLock,
};

const LIMIT: usize = 320;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum StarfieldMode {
    #[default]
    DeepSpace,
    SpiralGalaxy,
    MeteorShower,
    NebulaCluster,
    PulsarArray,
    WarpTunnel,
}

impl StarfieldMode {
    pub const ALL: [Self; 6] = [
        Self::DeepSpace,
        Self::SpiralGalaxy,
        Self::MeteorShower,
        Self::NebulaCluster,
        Self::PulsarArray,
        Self::WarpTunnel,
    ];

    pub const fn step(self, forward: bool) -> Self {
        let n = Self::ALL.len();
        let i = self.index() as usize;
        let next = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        Self::ALL[next]
    }

    pub const fn index(self) -> u8 {
        match self {
            Self::DeepSpace => 0,
            Self::SpiralGalaxy => 1,
            Self::MeteorShower => 2,
            Self::NebulaCluster => 3,
            Self::PulsarArray => 4,
            Self::WarpTunnel => 5,
        }
    }

    pub const fn from_index(index: u8) -> Self {
        Self::ALL[(index as usize) % Self::ALL.len()]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::DeepSpace => "Deep",
            Self::SpiralGalaxy => "Galaxy",
            Self::MeteorShower => "Meteors",
            Self::NebulaCluster => "Cluster",
            Self::PulsarArray => "Pulsars",
            Self::WarpTunnel => "Warp",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::DeepSpace => "Deep Space",
            Self::SpiralGalaxy => "Spiral Galaxy",
            Self::MeteorShower => "Meteor Shower",
            Self::NebulaCluster => "Nebula Cluster",
            Self::PulsarArray => "Pulsar Array",
            Self::WarpTunnel => "Warp Tunnel",
        }
    }
}

fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[inline(always)]
fn unit(x: u64) -> f64 {
    ((x & 0x00ff_ffff) as f64) * (1.0 / 16_777_216.0)
}

fn session_entropy(demo: bool) -> u64 {
    if demo {
        return 0;
    }
    static SALT: OnceLock<u64> = OnceLock::new();
    *SALT.get_or_init(|| {
        let ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9e37_79b9, |d| d.as_nanos() as u64);
        mix(ns ^ (u64::from(std::process::id()) << 32))
    })
}

fn effective_seed(state: &SceneState, salt: u64) -> u64 {
    mix(state.seed ^ session_entropy(state.demo) ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

pub fn render(buf: &mut Buffer, rect: Rect, state: &SceneState, mode: StarfieldMode, salt: u64) {
    if rect.is_empty() {
        return;
    }
    let show_tabs = rect.height >= 8 && rect.width >= 30;
    let body = if show_tabs {
        draw_tabs(buf, row(rect, 0), mode, state.ascii);
        Rect::new(
            rect.x,
            rect.y + 1,
            rect.width,
            rect.height.saturating_sub(1),
        )
    } else {
        rect
    };
    if body.is_empty() {
        return;
    }
    let seed = effective_seed(state, salt);
    if state.ascii || state.reduced_color {
        render_ascii(buf, body, state, mode, seed);
        return;
    }
    let area = Rect::new(
        body.x,
        body.y,
        body.width.min(LIMIT as u16),
        body.height.min(LIMIT as u16),
    );
    let pal = theme::pal();
    let sig = sig_hash(&[
        411,
        u64::from(mode.index()),
        seed,
        state.tick,
        u64::from(palette_hash(pal)),
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |fb| {
        render_gpu(fb, mode, pal, seed, state.tick);
    });
    if gpu_drawn {
        holo::register_rect(area);
        return;
    }
    render_braille(buf, area, mode, pal, seed, state.tick);
}

pub fn tab_rects(area: Rect, active: StarfieldMode) -> [(Rect, u8); 6] {
    let mut out = [(Rect::default(), 0u8); 6];
    if area.height < 8 || area.width < 30 {
        return out;
    }
    let bar = row(area, 0);
    let start = tab_window_start(bar.width, active.index() as usize);
    let mut x = bar.x + 1;
    let max_x = bar.right();
    for (idx, slot) in out.iter_mut().enumerate().skip(start) {
        let mode = StarfieldMode::ALL[idx];
        let w = (mode.label().len() as u16 + 2).min(max_x.saturating_sub(x));
        if w < 3 {
            break;
        }
        *slot = (Rect::new(x, bar.y, w, 1), idx as u8);
        x = x.saturating_add(w + 1);
    }
    out
}

fn tab_window_start(width: u16, active: usize) -> usize {
    let total: u16 = StarfieldMode::ALL
        .iter()
        .map(|m| m.label().len() as u16 + 3)
        .sum::<u16>()
        + 1;
    if width >= total {
        return 0;
    }
    let mut start = active;
    let mut used = StarfieldMode::ALL[active].label().len() as u16 + 3;
    while start > 0 {
        let prev = StarfieldMode::ALL[start - 1].label().len() as u16 + 3;
        if used + prev + 2 > width {
            break;
        }
        used += prev;
        start -= 1;
    }
    start
}

fn draw_tabs(buf: &mut Buffer, r: Rect, active: StarfieldMode, ascii: bool) {
    theme::fill(buf, r, BAR);
    let mut x = r.x + 1;
    let start = tab_window_start(r.width, active.index() as usize);
    for mode in &StarfieldMode::ALL[start..] {
        let text = format!(" {} ", mode.label());
        let w = (text.len() as u16).min(r.right().saturating_sub(x));
        if w < 3 {
            break;
        }
        let style = if *mode == active {
            theme::selected()
        } else {
            fg(MUTED).bg(BAR)
        };
        write(buf, Rect::new(x, r.y, w, 1), &text, style);
        x = x.saturating_add(w + 1);
    }
    draw_tab_hint(buf, r, x, ascii);
}

fn draw_tab_hint(buf: &mut Buffer, r: Rect, used_right: u16, ascii: bool) {
    let hint = if ascii {
        "</> D Mode - T Shuffle"
    } else {
        "A/D Mode · T Shuffle"
    };
    let short = if ascii { "A/D  T" } else { "A/D · T" };
    let free = r.right().saturating_sub(used_right);
    let label = if free as usize >= hint.chars().count() + 2 {
        hint
    } else if free as usize >= short.chars().count() + 2 {
        short
    } else {
        return;
    };
    let w = label.chars().count() as u16;
    let hx = r.right().saturating_sub(w + 1);
    write(buf, Rect::new(hx, r.y, w, 1), label, fg(MUTED).bg(BAR));
}

pub fn render_gpu(fb: &mut PixelFb, mode: StarfieldMode, pal: Palette, seed: u64, tick: u64) {
    match mode {
        StarfieldMode::DeepSpace => gpu_deep_space(fb, pal, seed, tick),
        StarfieldMode::SpiralGalaxy => gpu_spiral_galaxy(fb, pal, seed, tick),
        StarfieldMode::MeteorShower => gpu_meteor_shower(fb, pal, seed, tick),
        StarfieldMode::NebulaCluster => gpu_nebula_cluster(fb, pal, seed, tick),
        StarfieldMode::PulsarArray => gpu_pulsar_array(fb, pal, seed, tick),
        StarfieldMode::WarpTunnel => gpu_warp_tunnel(fb, pal, seed, tick),
    }
    fb.draw_hud_ticks(color_rgb(pal.edge));
}

fn star_palette(pal: Palette) -> [[u8; 3]; 4] {
    [
        color_rgb(pal.text),
        color_rgb(pal.primary),
        color_rgb(pal.secondary),
        color_rgb(pal.warn),
    ]
}

fn star_color(seed: u64, cols: &[[u8; 3]; 4]) -> [u8; 3] {
    match seed & 15 {
        0..=5 => cols[0],
        6..=10 => cols[2],
        11..=13 => cols[1],
        _ => cols[3],
    }
}

type StarCacheKey = (u64, usize, u32);

#[derive(Clone, Copy)]
struct DeepStar {
    ca_spread: f64,
    sa_spread: f64,
    base: f64,
    rate: f64,
    rgb: [u8; 3],
}

#[derive(Clone, Copy)]
struct GalaxyStar {
    r_norm: f64,
    base_ang: f64,
    speed: f64,
    y_jit: f64,
    rgb: [u8; 3],
    core_r: f32,
    halo_r: f32,
    alpha: f32,
}

fn build_deep_stars(seed: u64, count: usize, cols: &[[u8; 3]; 4]) -> Vec<DeepStar> {
    (0..count)
        .map(|i| {
            let s = mix(seed ^ (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let s2 = mix(s ^ 0x2545_f491);
            let s3 = mix(s2 ^ 0x517c_c1b7);
            let (sa, ca) = (unit(s) * TAU).sin_cos();
            let spread = 0.04 + unit(s2).powf(1.22) * 1.12;
            DeepStar {
                ca_spread: ca * spread,
                sa_spread: sa * spread,
                base: unit(s3),
                rate: 0.0036 + unit(s3 >> 12) * 0.0068,
                rgb: star_color(s, cols),
            }
        })
        .collect()
}

fn cached_deep_stars(
    seed: u64,
    count: usize,
    pal: Palette,
    cols: &[[u8; 3]; 4],
) -> Rc<Vec<DeepStar>> {
    let key: StarCacheKey = (seed, count, palette_hash(pal));
    thread_local! {
        static DEEP_STARS: RefCell<Vec<(StarCacheKey, Rc<Vec<DeepStar>>)>> =
            const { RefCell::new(Vec::new()) };
    }
    DEEP_STARS.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some((_, stars)) = cache.iter().find(|(k, _)| *k == key) {
            return Rc::clone(stars);
        }
        let stars = Rc::new(build_deep_stars(seed, count, cols));
        if cache.len() >= 4 {
            cache.remove(0);
        }
        cache.push((key, Rc::clone(&stars)));
        stars
    })
}

fn build_galaxy_stars(
    seed: u64,
    count: usize,
    cols: &[[u8; 3]; 4],
    alert: [u8; 3],
) -> Vec<GalaxyStar> {
    let arms = 2.0 + ((seed & 1) as f64);
    (0..count)
        .map(|i| {
            let s = mix(seed ^ (i as u64 + 17).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let s2 = mix(s ^ 0xbf58_476d);
            let r_norm = unit(s).powf(1.50);
            let arm = (i as f64 % arms) * (TAU / arms);
            let scatter = (unit(s2) - 0.5) * (0.45 + 0.95 * r_norm);
            let rgb = if r_norm < 0.22 {
                cols[3]
            } else if (s & 7) == 0 {
                alert
            } else if (s & 3) == 0 {
                cols[1]
            } else {
                cols[2]
            };
            let bright = (1.0 - r_norm * 0.55) as f32;
            let core_r = 0.55 + (1.0 - r_norm as f32) * 1.15;
            GalaxyStar {
                r_norm,
                base_ang: arm + r_norm * 4.4 + scatter,
                speed: 1.25 - 0.45 * r_norm,
                y_jit: (unit(s2 >> 16) - 0.5) * 0.08 * (1.0 - r_norm * 0.5),
                rgb,
                core_r,
                halo_r: core_r * 2.6,
                alpha: 0.30 + 0.62 * bright,
            }
        })
        .collect()
}

fn cached_galaxy_stars(
    seed: u64,
    count: usize,
    pal: Palette,
    cols: &[[u8; 3]; 4],
    alert: [u8; 3],
) -> Rc<Vec<GalaxyStar>> {
    let key: StarCacheKey = (seed, count, palette_hash(pal));
    thread_local! {
        static GALAXY_STARS: RefCell<Vec<(StarCacheKey, Rc<Vec<GalaxyStar>>)>> =
            const { RefCell::new(Vec::new()) };
    }
    GALAXY_STARS.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some((_, stars)) = cache.iter().find(|(k, _)| *k == key) {
            return Rc::clone(stars);
        }
        let stars = Rc::new(build_galaxy_stars(seed, count, cols, alert));
        if cache.len() >= 4 {
            cache.remove(0);
        }
        cache.push((key, Rc::clone(&stars)));
        stars
    })
}

fn bg_sky_pinpoints(fb: &mut PixelFb, seed: u64, tick: u64, cols: &[[u8; 3]; 4], count: usize) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let t = tick as f64 * 0.04;
    for i in 0..count {
        let s = mix(seed ^ 0x55aa_0101 ^ (i as u64).wrapping_mul(0x517c_c1b7));
        let bx = unit(s) as f32 * w;
        let by = unit(mix(s ^ 0x33cc)) as f32 * h;
        let tw = 0.45 + 0.55 * (t * (0.8 + unit(s >> 8) * 2.2) + unit(s >> 16) * TAU).sin();
        let rgb = star_color(s, cols);
        fb.dot_glow(bx, by, rgb, 0.55, 1.3, (0.20 + 0.36 * tw) as f32, true);
    }
}

/// 1. Endless 3D perspective star dots rushing continuously in a rock-steady seamless loop.
fn gpu_deep_space(fb: &mut PixelFb, pal: Palette, seed: u64, tick: u64) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let (cx, cy) = (w * 0.5, h * 0.5);
    let focal = cx.max(cy) * 0.74;
    let cols = star_palette(pal);
    let count = ((fb.w * fb.h) / 1500).clamp(240, 760);
    bg_sky_pinpoints(fb, seed, tick, &cols, count / 3);
    let stars = cached_deep_stars(seed, count, pal, &cols);
    for star in stars.iter() {
        let z = 1.0 - (star.base + tick as f64 * star.rate).fract() * 0.96;
        let px = cx + (star.ca_spread / z) as f32 * focal;
        let py = cy + (star.sa_spread / z) as f32 * focal;
        if px < -8.0 || px > w + 8.0 || py < -8.0 || py > h + 8.0 {
            continue;
        }
        let close = ((1.0 - z) / 0.96).clamp(0.0, 1.0) as f32;
        let core_r = 0.60 + close * close * 2.25;
        let halo_r = core_r * (2.0 + close * 1.2);
        let alpha = (0.24 + 0.76 * close.sqrt()).clamp(0.18, 1.0);
        fb.dot_glow(px, py, star.rgb, core_r, halo_r, alpha, true);
        if close > 0.78 {
            fb.dot_glow(px, py, cols[0], core_r * 0.52, core_r * 1.05, 0.95, true);
        }
    }
}

/// 2. Tilted 3D rotating barred spiral Milky Way with golden core and cyan/violet spiral arms.
fn gpu_spiral_galaxy(fb: &mut PixelFb, pal: Palette, seed: u64, tick: u64) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let (cx, cy) = (w * 0.5, h * 0.5);
    let rad = w.min(h * 1.65) * 0.46;
    let cols = star_palette(pal);
    let alert = color_rgb(pal.alert);
    bg_sky_pinpoints(fb, seed ^ 0x1111, tick, &cols, 140);
    // Soft organic galactic bulge glow (core_r = 0.0 avoids stepped bullseye rings).
    fb.dot_glow(cx, cy, cols[3], 0.0, rad * 0.48, 0.30, true);
    fb.dot_glow(cx, cy, alert, 0.0, rad * 0.24, 0.22, true);
    fb.dot_glow(cx, cy, cols[0], 0.0, rad * 0.10, 0.72, true);
    let rot = tick as f64 * 0.0085;
    let tilt = 0.50_f64;
    let count = ((fb.w * fb.h) / 900).clamp(480, 1300);
    let stars = cached_galaxy_stars(seed, count, pal, &cols, alert);
    for star in stars.iter() {
        let spiral = star.base_ang - rot * star.speed;
        let (sa, ca) = spiral.sin_cos();
        let gx = ca * star.r_norm;
        let gy = sa * star.r_norm * tilt + star.y_jit;
        let px = cx + gx as f32 * rad * 1.18;
        let py = cy + gy as f32 * rad;
        if px < -4.0 || px > w + 4.0 || py < -4.0 || py > h + 4.0 {
            continue;
        }
        fb.dot_glow(px, py, star.rgb, star.core_r, star.halo_r, star.alpha, true);
    }
}

/// 3. Deep twinkling night sky swept by diagonal incandescent meteors and comet trails.
fn gpu_meteor_shower(fb: &mut PixelFb, pal: Palette, seed: u64, tick: u64) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let cols = star_palette(pal);
    let alert = color_rgb(pal.alert);
    bg_sky_pinpoints(fb, seed ^ 0x2222, tick, &cols, 360);
    let angle = FRAC_PI_4 * (0.85 + 0.30 * unit(mix(seed ^ 0x7711)));
    let (dy_d, dx_d) = angle.sin_cos();
    let diag = w.hypot(h);
    let meteors = 26usize;
    for i in 0..meteors {
        let s = mix(seed ^ (i as u64 + 31).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let s2 = mix(s ^ 0x517c_c1b7);
        let speed = 0.008 + unit(s) * 0.011;
        let phase = (unit(s2) + tick as f64 * speed).fract();
        let lane = (unit(s >> 14) - 0.5) * 1.75;
        let travel = (phase - 0.15) * 1.35;
        let hx = w * 0.5 + (travel * dx_d - lane * dy_d) as f32 * diag * 0.55;
        let hy = h * 0.5 + (travel * dy_d + lane * dx_d) as f32 * diag * 0.55;
        let len = (diag * (0.08 + unit(s2 >> 16) as f32 * 0.14)).clamp(24.0, 210.0);
        let tx = hx - dx_d as f32 * len;
        let ty = hy - dy_d as f32 * len;
        let env = (phase * std::f64::consts::PI).sin().clamp(0.0, 1.0) as f32;
        if env < 0.05 {
            continue;
        }
        let tail_col = if (s & 3) == 0 {
            alert
        } else if (s & 1) == 0 {
            cols[1]
        } else {
            cols[3]
        };
        let mid = (hx - dx_d as f32 * len * 0.35, hy - dy_d as f32 * len * 0.35);
        fb.line_aa((tx, ty), mid, tail_col, 0.55, 2.2, 0.32 * env, true);
        fb.line_aa(mid, (hx, hy), cols[0], 0.95, 3.4, 0.92 * env, true);
        fb.dot_glow(hx, hy, cols[0], 1.6, 5.4, 0.98 * env, true);
    }
}

/// 4. Luminous open star cluster embedded in drifting translucent neon nebula clouds.
fn gpu_nebula_cluster(fb: &mut PixelFb, pal: Palette, seed: u64, tick: u64) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let cols = star_palette(pal);
    let alert = color_rgb(pal.alert);
    let t = tick as f64 * 0.012;
    let span = w.min(h);
    // Layered drifting cosmic gas clouds.
    for i in 0..18usize {
        let s = mix(seed ^ (i as u64 + 51).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let s2 = mix(s ^ 0xbf58_476d);
        let px = ((unit(s) + t * 0.015 * (0.5 + unit(s2))).fract() * 1.2 - 0.1) as f32 * w;
        let py = (0.12 + unit(s >> 16) * 0.76 + (t * 0.4 + unit(s2) * TAU).sin() * 0.04) as f32 * h;
        let rad = span * (0.16 + unit(s2 >> 12) as f32 * 0.24);
        let col = match i % 4 {
            0 => cols[1],
            1 => alert,
            2 => cols[2],
            _ => cols[3],
        };
        fb.dot_glow(px, py, col, 0.0, rad, 0.22, true);
    }
    bg_sky_pinpoints(fb, seed ^ 0x3333, tick, &cols, 280);
    // Bright foreground jewel-toned cluster stars drifting slowly with parallax.
    for i in 0..95usize {
        let s = mix(seed ^ (i as u64 + 97).wrapping_mul(0x517c_c1b7_2722_0a95));
        let drift = t * (0.008 + unit(s >> 12) * 0.016);
        let px = ((unit(s) + drift).fract()) as f32 * w;
        let py = unit(mix(s ^ 0x99cc)) as f32 * h;
        let tw = 0.72 + 0.28 * (t * (2.5 + unit(s >> 20) * 3.0) + unit(s >> 8) * TAU).sin() as f32;
        let rgb = star_color(s, &cols);
        let r = 0.9 + unit(s >> 24) as f32 * 1.8;
        fb.dot_glow(px, py, rgb, r, r * 3.4, 0.85 * tw, true);
        if (s & 7) == 0 {
            draw_star_spikes(fb, px, py, r * 4.5 * tw, cols[0], 0.52 * tw);
        }
    }
}

/// 5. Relativistic magnetar & pulsar observatory: sweeping twin synchrotron jet beams,
///    3D magnetic dipole field loops, tilted accretion rings, and harmonic pulse shockwaves.
fn gpu_pulsar_array(fb: &mut PixelFb, pal: Palette, seed: u64, tick: u64) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let cols = star_palette(pal);
    let alert = color_rgb(pal.alert);
    let t = tick as f64 * 0.028;
    // Soft deep-space nebula backdrop wisps + rich distant twinkling cosmos.
    for k in 0..6usize {
        let s = mix(seed ^ 0x4455 ^ (k as u64).wrapping_mul(0x517c_c1b7));
        let nx = (0.10 + unit(s) * 0.80) as f32 * w;
        let ny = (0.12 + unit(s >> 16) * 0.76) as f32 * h;
        let col = if k.is_multiple_of(2) { cols[2] } else { alert };
        fb.dot_glow(nx, ny, col, 0.0, w.min(h) * 0.34, 0.10, true);
    }
    bg_sky_pinpoints(fb, seed ^ 0x4444, tick, &cols, 340);
    // 3 sculpted relativistic pulsars: 1 dramatic hero foreground magnetar + 2 mid-ground pulsars.
    let layout = [
        (0.50f32, 0.50f32, 1.00f32, 0usize),
        (0.19f32, 0.30f32, 0.56f32, 1usize),
        (0.82f32, 0.70f32, 0.52f32, 2usize),
    ];
    for (fx, fy, scale, idx) in layout {
        let s = mix(seed ^ (idx as u64 + 73).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let jx = (unit(s) as f32 - 0.5) * 0.08 * scale;
        let jy = (unit(s >> 16) as f32 - 0.5) * 0.08 * scale;
        let cx = (fx + jx) * w;
        let cy = (fy + jy) * h;
        let r_base = w.min(h) * 0.30 * scale;
        let jet_col = match idx {
            0 => cols[1],
            1 => cols[2],
            _ => cols[3],
        };
        let accent = if idx == 0 { cols[3] } else { alert };
        draw_hero_pulsar_gpu(fb, cx, cy, r_base, s, t, jet_col, accent, cols[0]);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_hero_pulsar_gpu(
    fb: &mut PixelFb,
    cx: f32,
    cy: f32,
    rad: f32,
    s: u64,
    t: f64,
    jet_col: [u8; 3],
    accent: [u8; 3],
    white: [u8; 3],
) {
    let spin_rate = 0.65 + unit(s >> 8) * 0.55;
    let spin = t * spin_rate + unit(s >> 20) * TAU;
    let tilt = (unit(s >> 12) - 0.5) * 0.95 + (spin * 0.35).sin() * 0.38;
    // Soft magnetosphere glow aura (core_r = 0.0 for organic falloff).
    fb.dot_glow(cx, cy, jet_col, 0.0, rad * 0.92, 0.22, true);
    // 3 staggered concentric electromagnetic pulse shockwaves.
    for w_idx in 0..3usize {
        let phase = (unit(s >> 24) + t * 0.22 + w_idx as f64 / 3.0).fract() as f32;
        let wr = rad * (0.14 + phase * 1.12);
        let wa = (1.0 - phase).powi(2) * 0.56;
        let wcol = if w_idx == 0 { jet_col } else { accent };
        fb.ring_aa(cx, cy, wr, wcol, 0.75, 2.2, wa, true);
    }
    draw_pulsar_dipole_loops(fb, cx, cy, rad, tilt as f32, spin as f32, jet_col, accent);
    draw_pulsar_accretion(fb, cx, cy, rad, tilt as f32, accent, white);
    draw_pulsar_jets(
        fb,
        cx,
        cy,
        rad,
        tilt as f32,
        spin as f32,
        t as f32,
        jet_col,
        white,
    );
    // Orbiting companion star + faint tidal plasma bridge.
    let orb_r = rad * 0.62;
    let oang = t * 0.75 + unit(s >> 4) * TAU;
    let bx = cx + oang.cos() as f32 * orb_r;
    let by = cy + oang.sin() as f32 * orb_r * 0.42;
    fb.line_aa((cx, cy), (bx, by), accent, 0.5, 1.4, 0.22, true);
    fb.dot_glow(bx, by, accent, 1.3, 4.4, 0.90, true);
    fb.dot_glow(bx, by, white, 0.8, 1.8, 0.95, true);
    // Incandescent neutron-star core + razor diffraction spikes.
    let flare = 0.88 + 0.24 * (spin * 2.0).sin().abs() as f32;
    fb.dot_glow(cx, cy, jet_col, 2.2 * flare, 10.5 * flare, 0.95, true);
    fb.dot_glow(cx, cy, white, 1.4 * flare, 4.0 * flare, 1.0, true);
    draw_star_spikes(
        fb,
        cx,
        cy,
        (rad * 0.24 * flare).clamp(10.0, 32.0),
        white,
        0.88,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_pulsar_dipole_loops(
    fb: &mut PixelFb,
    cx: f32,
    cy: f32,
    rad: f32,
    tilt: f32,
    spin: f32,
    col_a: [u8; 3],
    col_b: [u8; 3],
) {
    let (st, ct) = tilt.sin_cos();
    for lobe in 0..4usize {
        let side = if lobe < 2 { 1.0f32 } else { -1.0 };
        let scale = if lobe.is_multiple_of(2) { 0.58 } else { 0.38 };
        let col = if lobe.is_multiple_of(2) { col_a } else { col_b };
        let squash = 0.55 + 0.42 * (spin + lobe as f32 * 0.8).cos().abs();
        let mut prev = (cx, cy);
        for k in 1..=22 {
            let th = std::f32::consts::PI * k as f32 / 22.0;
            let s = th.sin();
            let r = rad * scale * s * s;
            let lx = side * r * s * squash;
            let ly = -r * th.cos();
            let px = cx + lx * ct - ly * st;
            let py = cy + lx * st + ly * ct;
            fb.line_aa(prev, (px, py), col, 0.55, 1.2, 0.36 * s, true);
            prev = (px, py);
        }
    }
}

fn draw_pulsar_accretion(
    fb: &mut PixelFb,
    cx: f32,
    cy: f32,
    rad: f32,
    tilt: f32,
    col: [u8; 3],
    white: [u8; 3],
) {
    let (st, ct) = tilt.sin_cos();
    for band in 0..2usize {
        let rx = rad * (0.34 + band as f32 * 0.12);
        let ry = rx * 0.24;
        let mut prev: Option<(f32, f32)> = None;
        for k in 0..=36 {
            let (s, c) = (std::f32::consts::TAU * k as f32 / 36.0).sin_cos();
            let lx = rx * c;
            let ly = ry * s;
            let pt = (cx + lx * ct - ly * st, cy + lx * st + ly * ct);
            if let Some(a) = prev {
                let doppler = 0.32 + 0.55 * (0.5 + 0.5 * c);
                let c_use = if c > 0.55 && band == 0 { white } else { col };
                fb.line_aa(a, pt, c_use, 0.72, 1.6, doppler, true);
            }
            prev = Some(pt);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pulsar_jets(
    fb: &mut PixelFb,
    cx: f32,
    cy: f32,
    rad: f32,
    tilt: f32,
    spin: f32,
    t: f32,
    jet_col: [u8; 3],
    white: [u8; 3],
) {
    let beam_ang = tilt + spin.sin() * 0.26;
    let (sa, ca) = beam_ang.sin_cos();
    let len = rad * 1.48;
    let pulse = 0.78 + 0.22 * (spin * 2.0).cos().abs();
    // Smooth tapered volumetric relativistic synchrotron jet cones out both poles.
    for dir in [-1.0f32, 1.0] {
        for fan in -6..=6i32 {
            let off = fan as f32 * 0.015;
            let (sf, cf) = (beam_ang + off).sin_cos();
            let gauss = (-(fan * fan) as f32 * 0.14).exp();
            let is_core = fan.abs() <= 1;
            let col = if fan == 0 { white } else { jet_col };
            let segs = [
                (0.0f32, 0.38f32, 0.44f32),
                (0.38, 0.74, 0.24),
                (0.74, 1.06, 0.09),
            ];
            for (s0, s1, falloff) in segs {
                let p0 = (cx + sf * len * s0 * dir, cy - cf * len * s0 * dir);
                let p1 = (cx + sf * len * s1 * dir, cy - cf * len * s1 * dir);
                let a = (if is_core {
                    falloff * 1.65
                } else {
                    falloff * 0.95
                }) * gauss
                    * pulse;
                fb.line_aa(
                    p0,
                    p1,
                    col,
                    if fan == 0 { 1.0 } else { 1.8 },
                    3.2,
                    a.min(0.92),
                    true,
                );
            }
        }
        // Racing relativistic plasma knots streaming outward along each pole.
        for k in 0..3usize {
            let p =
                ((t * 0.55 + k as f32 / 3.0 + if dir < 0.0 { 0.17 } else { 0.0 }) % 1.0).max(0.08);
            let kx = cx + sa * len * p * dir;
            let ky = cy - ca * len * p * dir;
            let ka = (1.0 - p).powf(1.2) * 0.92;
            fb.dot_glow(kx, ky, jet_col, 1.4, 5.4, ka, true);
            fb.dot_glow(kx, ky, white, 0.8, 2.2, ka, true);
        }
    }
}

/// 6. Hyperdrive radial star-streaks accelerating seamlessly out of a central hyperspace lane.
fn gpu_warp_tunnel(fb: &mut PixelFb, pal: Palette, seed: u64, tick: u64) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let (cx, cy) = (w * 0.5, h * 0.5);
    let focal = cx.max(cy) * 0.72;
    let cols = star_palette(pal);
    let max_r = cx.hypot(cy);
    // Faint expanding hyperspace ring pulses.
    for k in 0..4usize {
        let p = ((tick as f32 * 0.011 + k as f32 * 0.25) % 1.0).powf(1.65);
        let r = 8.0 + p * max_r;
        fb.ring_aa(cx, cy, r, cols[2], 0.55, 1.4, (1.0 - p) * 0.20, true);
    }
    let count = ((fb.w * fb.h) / 2400).clamp(180, 460);
    for i in 0..count {
        let s = mix(seed ^ (i as u64 + 101).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let s2 = mix(s ^ 0x517c_c1b7);
        let (sa, ca) = (unit(s) * TAU).sin_cos();
        let spread = 0.05 + unit(s2).powf(1.15) * 0.88;
        let rate = 0.0085 + unit(s2 >> 16) * 0.0095;
        let frac = (unit(s >> 14) + tick as f64 * rate).fract();
        let z_now = (1.0 - frac * 0.94).max(0.05);
        let z_tail = (z_now + 0.07 + 0.14 * frac).min(1.0);
        let x0 = cx + (ca * spread / z_tail) as f32 * focal;
        let y0 = cy + (sa * spread / z_tail) as f32 * focal;
        let x1 = cx + (ca * spread / z_now) as f32 * focal;
        let y1 = cy + (sa * spread / z_now) as f32 * focal;
        let close = frac as f32;
        let rgb = star_color(s, &cols);
        fb.line_aa(
            (x0, y0),
            (x1, y1),
            rgb,
            0.55 + close * 0.65,
            1.6 + close * 1.4,
            0.28 + close * 0.70,
            true,
        );
        if close > 0.55 {
            fb.dot_glow(x1, y1, cols[0], 0.9 + close * 0.8, 3.0, 0.92, true);
        }
    }
}

fn draw_star_spikes(fb: &mut PixelFb, cx: f32, cy: f32, len: f32, rgb: [u8; 3], alpha: f32) {
    fb.line_aa((cx - len, cy), (cx + len, cy), rgb, 0.6, 1.4, alpha, true);
    fb.line_aa((cx, cy - len), (cx, cy + len), rgb, 0.6, 1.4, alpha, true);
    let d = len * 0.45;
    fb.line_aa(
        (cx - d, cy - d),
        (cx + d, cy + d),
        rgb,
        0.45,
        1.0,
        alpha * 0.5,
        true,
    );
    fb.line_aa(
        (cx - d, cy + d),
        (cx + d, cy - d),
        rgb,
        0.45,
        1.0,
        alpha * 0.5,
        true,
    );
}

fn render_braille(
    buf: &mut Buffer,
    area: Rect,
    mode: StarfieldMode,
    pal: Palette,
    seed: u64,
    tick: u64,
) {
    let inks = [pal.secondary, pal.primary, pal.warn, pal.text];
    braille::with_braille(area, buf, false, false, |grid| {
        let (w, h) = (grid.width(), grid.height());
        let (cx, cy) = (w * 0.5, h * 0.5);
        let focal = cx.max(cy) * 0.58;
        let count = ((w * h) / 14.0).clamp(80.0, 260.0) as usize;
        for i in 0..count {
            let s = mix(seed ^ (i as u64 + 1).wrapping_mul(0x9e37_79b9));
            let (px, py, ink, pri) = braille_star(mode, i, s, tick, cx, cy, w, h, focal, &inks);
            grid.dot(px, py, ink, pri);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn braille_star(
    mode: StarfieldMode,
    i: usize,
    s: u64,
    tick: u64,
    cx: f64,
    cy: f64,
    w: f64,
    h: f64,
    focal: f64,
    inks: &[Color; 4],
) -> (f64, f64, Color, u8) {
    let ink = inks[(s as usize) % inks.len()];
    match mode {
        StarfieldMode::SpiralGalaxy => {
            let r = unit(s).powf(1.3);
            let a = (i % 2) as f64 * std::f64::consts::PI + r * 4.2 - tick as f64 * 0.009;
            let px = cx + a.cos() * r * cx * 0.9;
            let py = cy + a.sin() * r * cy * 0.55;
            (px, py, ink, if r < 0.25 { 4 } else { 2 })
        }
        StarfieldMode::MeteorShower => {
            let p = (unit(s) + tick as f64 * (0.008 + unit(s >> 8) * 0.01)).fract();
            let lane = unit(s >> 16);
            (p * w, ((lane + p * 0.5).fract()) * h, ink, 3)
        }
        _ => {
            let (sa, ca) = (unit(s) * TAU).sin_cos();
            let sp = 0.04 + unit(mix(s ^ 0x2545_f491)).powf(1.3) * 0.72;
            let rate = 0.0042 + unit(s >> 8) * 0.0078;
            let z = 1.0 - (unit(s >> 16) + tick as f64 * rate).fract() * 0.96;
            let pri = if z < 0.35 { 4 } else { 2 };
            (cx + ca * sp * focal / z, cy + sa * sp * focal / z, ink, pri)
        }
    }
}

fn render_ascii(buf: &mut Buffer, rect: Rect, state: &SceneState, mode: StarfieldMode, seed: u64) {
    let w = f64::from(rect.width.max(1));
    let h = f64::from(rect.height.max(1));
    let count = ((rect.width as usize * rect.height as usize) / 8).clamp(8, 180);
    let fg_col = if state.reduced_color {
        Color::White
    } else {
        theme::ink(Color::Cyan)
    };
    for i in 0..count {
        let s = mix(seed ^ (i as u64 + 1).wrapping_mul(0x9e37_79b9));
        let (x, y, depth) = ascii_star_pos(mode, i, s, state.tick, w, h);
        if x < 0.0 || y < 0.0 || x >= w || y >= h {
            continue;
        }
        let ch = b".+*@"[((depth * 4.0) as usize).min(3)] as char;
        buf[(rect.x + x as u16, rect.y + y as u16)]
            .set_char(ch)
            .set_fg(fg_col);
    }
}

fn ascii_star_pos(
    mode: StarfieldMode,
    i: usize,
    s: u64,
    tick: u64,
    w: f64,
    h: f64,
) -> (f64, f64, f64) {
    match mode {
        StarfieldMode::SpiralGalaxy => {
            let r = unit(s).powf(1.2);
            let a = (i % 2) as f64 * std::f64::consts::PI + r * 4.0 - tick as f64 * 0.01;
            (
                w * 0.5 + a.cos() * r * w * 0.45,
                h * 0.5 + a.sin() * r * h * 0.38,
                1.0 - r * 0.7,
            )
        }
        StarfieldMode::MeteorShower => {
            let p = (unit(s) + tick as f64 * (0.012 + unit(s >> 8) * 0.012)).fract();
            (p * w, ((unit(s >> 16) + p * 0.5).fract()) * h, p)
        }
        _ => {
            let rate = 0.005 + unit(s >> 8) * 0.008;
            let depth = (unit(s >> 16) + tick as f64 * rate).fract();
            let x = ((unit(s) - 0.5) * (0.2 + depth * 1.6) + 0.5) * w;
            let y = ((unit(s >> 24) - 0.5) * (0.2 + depth * 1.6) + 0.5) * h;
            (x, y, depth)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn test_state(tick: u64, ascii: bool, reduced: bool) -> SceneState<'static> {
        static EMPTY: OnceLock<BTreeMap<String, crate::model::Snapshot>> = OnceLock::new();
        SceneState {
            tick,
            clock: 1_791_072_000,
            seed: 42,
            rotation: 0,
            mesh: crate::mesh::Mesh::Torus,
            camera: Default::default(),
            scope_mode: Default::default(),
            plasma_mode: Default::default(),
            plasma_salt: 0,
            starfield_mode: Default::default(),
            starfield_salt: 0,
            matrix_mode: Default::default(),
            matrix_salt: 0,
            air_projection: Default::default(),
            opsec_ctrl: Default::default(),
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
            accent: Color::Cyan,
            ascii,
            reduced_color: reduced,
            reactive: false,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            tracking: None,
            audio: None,
            signals: None,
            probe: None,
            observer: ("San Francisco", 37.77, -122.42),
            demo: true,
            snapshots: EMPTY.get_or_init(BTreeMap::new),
        }
    }

    #[test]
    fn all_six_starfields_are_distinct_and_animate() {
        let pal = crate::palette::ThemeId::default().palette();
        let mut hashes = Vec::new();
        for mode in StarfieldMode::ALL {
            let mut fb1 = PixelFb::default();
            fb1.resize_fill_bg(120, 80, [0, 0, 0]);
            render_gpu(&mut fb1, mode, pal, 42, 30);
            let mut fb2 = PixelFb::default();
            fb2.resize_fill_bg(120, 80, [0, 0, 0]);
            render_gpu(&mut fb2, mode, pal, 42, 48);
            assert_ne!(fb1.rgba, fb2.rgba, "mode {:?} did not animate", mode);
            let h = fb1.rgba.iter().fold(0xcbf2_9ce4_8422_2325u64, |acc, &b| {
                (acc ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
            });
            assert!(!hashes.contains(&h), "duplicate frame for {:?}", mode);
            hashes.push(h);
        }
    }

    #[test]
    fn starfields_tolerate_tiny_rects_and_strict_ascii() {
        for mode in StarfieldMode::ALL {
            for (w, h) in [(1, 1), (12, 4), (40, 14), (100, 30)] {
                let rect = Rect::new(0, 0, w, h);
                let mut buf = Buffer::empty(rect);
                render(&mut buf, rect, &test_state(45, false, false), mode, 0);
                let mut ascii_buf = Buffer::empty(rect);
                render(&mut ascii_buf, rect, &test_state(45, true, true), mode, 0);
                assert!(ascii_buf.content.iter().all(|c| c.symbol().is_ascii()));
            }
        }
    }

    #[test]
    fn stepping_and_tabs_round_trip() {
        let mut m = StarfieldMode::DeepSpace;
        for _ in 0..StarfieldMode::ALL.len() {
            m = m.step(true);
        }
        assert_eq!(m, StarfieldMode::DeepSpace);
        assert_eq!(
            StarfieldMode::DeepSpace.step(false),
            StarfieldMode::WarpTunnel
        );
        let rects = tab_rects(Rect::new(0, 0, 120, 20), StarfieldMode::PulsarArray);
        assert!(rects.iter().all(|(r, _)| !r.is_empty()));
    }
}
