//! Multi-mode Audio Analyzer instrument:
//! Waveform, 64-band FFT Spectrum, XY Phase Goniometer, Spectrogram Waterfall,
//! 360° Radial Audio Ring, Stereo Analog VU + 16-Band RTA, and 3D Wave Terrain.
use crate::{
    audio::{Lane, N},
    dsp::AudioSignals,
    holo::{self, braille, color_rgb, encode, fb, kitty, resolve_rgb},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScopeMode {
    #[default]
    Waveform,
    Spectrum,
    Lissajous,
    Waterfall,
    Radial,
    VuMeters,
    Ribbon3D,
}

impl ScopeMode {
    pub const ALL: [Self; 7] = [
        Self::Waveform,
        Self::Spectrum,
        Self::Lissajous,
        Self::Waterfall,
        Self::Radial,
        Self::VuMeters,
        Self::Ribbon3D,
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
        self as u8
    }

    pub const fn from_index(index: u8) -> Self {
        Self::ALL[(index as usize) % Self::ALL.len()]
    }

    pub const fn label(self) -> &'static str {
        const LABELS: [&str; 7] = [
            "Wave",
            "FFT",
            "XY Phase",
            "Waterfall",
            "Radial",
            "VU/RTA",
            "3D Wave",
        ];
        LABELS[self as usize]
    }
}

pub fn render(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let r = theme::inset(rect, u16::from(rect.width > 8), 0);
    if r.is_empty() {
        return;
    }
    let show_tabs = r.height >= 8 && r.width >= 30;
    let body = if show_tabs {
        draw_tabs(buf, row(r, 0), state.scope_mode, state.ascii);
        Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(1))
    } else {
        r
    };
    match state.scope_mode {
        ScopeMode::Waveform => render_waveform(buf, body, state),
        ScopeMode::Spectrum => render_spectrum(buf, body, state),
        ScopeMode::Lissajous => render_lissajous(buf, body, state),
        ScopeMode::Waterfall => crate::scope_fx::render_waterfall(buf, body, state),
        ScopeMode::Radial => crate::scope_fx::render_radial(buf, body, state),
        ScopeMode::VuMeters => crate::scope_fx::render_vu_rta(buf, body, state),
        ScopeMode::Ribbon3D => crate::scope_fx::render_ribbon3d(buf, body, state),
    }
}

pub fn tab_rects(area: Rect, active: ScopeMode) -> [(Rect, u8); 7] {
    let r = theme::inset(area, u16::from(area.width > 8), 0);
    let mut out = [(Rect::default(), 0); 7];
    if r.height < 8 || r.width < 30 {
        return out;
    }
    let start = tab_window_start(r.width, active.index() as usize);
    let mut x = r.x;
    for (idx, slot) in out.iter_mut().enumerate().skip(start) {
        let w = ScopeMode::ALL[idx].label().len() as u16 + 2;
        if x + w > r.right() {
            break;
        }
        *slot = (Rect::new(x, r.y, w, 1), idx as u8);
        x = x.saturating_add(w + 1);
    }
    out
}

fn tab_window_start(width: u16, active: usize) -> usize {
    let total: u16 = ScopeMode::ALL
        .iter()
        .map(|m| m.label().len() as u16 + 3)
        .sum();
    if width >= total {
        return 0;
    }
    let mut start = active;
    let mut used = ScopeMode::ALL[active].label().len() as u16 + 3;
    while start > 0 {
        let prev = ScopeMode::ALL[start - 1].label().len() as u16 + 3;
        if used + prev + 2 > width {
            break;
        }
        used += prev;
        start -= 1;
    }
    start
}

fn draw_tabs(buf: &mut Buffer, r: Rect, active: ScopeMode, ascii: bool) {
    let mut x = r.x;
    let start = tab_window_start(r.width, active.index() as usize);
    for mode in &ScopeMode::ALL[start..] {
        let text = format!(" {} ", mode.label());
        let w = text.len() as u16;
        if x + w > r.right() {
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
    let free = r.right().saturating_sub(x);
    if free >= 12 {
        let hint = if ascii {
            "</> D Mode"
        } else {
            "←/→ D Mode"
        };
        theme::right(buf, r, hint, fg(MUTED));
    }
}

fn render_waveform(buf: &mut Buffer, r: Rect, state: &SceneState) {
    let h = r.height / 2;
    for (i, (y, height)) in [(r.y, h), (r.y + h, r.height - h)].into_iter().enumerate() {
        let demo;
        let lane = if state.demo {
            demo = Lane::demo(i, state.tick);
            &demo
        } else if let Some(audio) = state.audio {
            &audio.lanes[i]
        } else {
            continue;
        };
        draw_lane(
            buf,
            Rect::new(r.x, y, r.width, height),
            i,
            lane,
            state.ascii,
        );
    }
}

fn render_spectrum(buf: &mut Buffer, r: Rect, state: &SceneState) {
    if r.height < 2 {
        return;
    }
    let sig = state.signals.map(|s| &s.audio);
    let fallback = AudioSignals::default();
    let audio = sig.unwrap_or(&fallback);
    let header = row(r, 0);
    theme::fill(buf, header, BAR);
    write(buf, header, " FFT SPECTRUM  512-PT / 8 kHz", bold(TEAL));
    if r.width >= 44 {
        if let Some(badge) = crate::scope_fx::live_audio_badge(state, state.ascii) {
            theme::right(buf, header, badge, bold(CORAL));
        } else {
            let beat = if audio.beat_env > 0.45 {
                if state.ascii { "* BEAT " } else { "● BEAT " }
            } else {
                "  LOCK "
            };
            let style = if audio.beat_env > 0.45 {
                bold(MINT)
            } else {
                fg(MUTED)
            };
            theme::right(buf, header, beat, style);
        }
    }
    let chart_h = r.height.saturating_sub(2);
    let chart = Rect::new(r.x, r.y + 1, r.width, chart_h);
    let sig = holo::sig_hash(&[
        700,
        state.tick,
        audio.bass.to_bits() as u64,
        audio.mid.to_bits() as u64,
        audio.treble.to_bits() as u64,
        holo::palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(chart, sig, |pix| {
        fb::draw_bars_gpu(pix, &audio.spectrum, Some(&audio.peak_hold));
    });
    if gpu_drawn {
        holo::register_rect(chart);
    } else {
        encode::draw_bars(
            buf,
            chart,
            &audio.spectrum,
            Some(&audio.peak_hold),
            state.ascii,
            state.reduced_color,
        );
    }
    if r.height >= 3 {
        draw_spectrum_axis(buf, row(r, r.height - 1), audio);
    }
}

fn draw_spectrum_axis(buf: &mut Buffer, r: Rect, audio: &AudioSignals) {
    let summary = format!(
        "60Hz   500Hz   2kHz   8kHz    B:{:02.0}% M:{:02.0}% T:{:02.0}%",
        audio.bass * 100.0,
        audio.mid * 100.0,
        audio.treble * 100.0
    );
    write(buf, r, &summary, fg(MUTED));
}

fn render_lissajous(buf: &mut Buffer, r: Rect, state: &SceneState) {
    if r.height < 2 {
        return;
    }
    let (left, right, xy_status) = lissajous_lanes(state);
    let corr = xy_correlation(&left, &right);
    let header = row(r, 0);
    theme::fill(buf, header, BAR);
    let title = if state.demo {
        if state.ascii {
            " XY PHASE  L x R GONIOMETER"
        } else {
            " XY PHASE  L × R GONIOMETER"
        }
    } else if state.ascii {
        " XY PHASE  MIC x SPK"
    } else {
        " XY PHASE  MIC × SPK"
    };
    write(buf, header, title, bold(AMBER));
    if r.width >= 48 {
        let note = format!("{}  CORR {corr:+.2} ", xy_status.label());
        theme::right(buf, header, &note, fg(phase_color(corr)));
    }
    let show_meter = r.height >= 6 && r.width >= 26;
    let body = Rect::new(
        r.x,
        r.y + 1,
        r.width,
        r.height.saturating_sub(1 + u16::from(show_meter)),
    );
    draw_xy(buf, body, &left, &right, state.tick, state.ascii);
    if show_meter {
        draw_phase_meter(buf, row(r, r.height - 1), corr, state.ascii);
    }
}

fn xy_correlation(xs: &[f32; N], ys: &[f32; N]) -> f32 {
    let mut dot = 0.0f64;
    let mut ex = 0.0f64;
    let mut ey = 0.0f64;
    for i in 0..N {
        let x = f64::from(xs[i]);
        let y = f64::from(ys[i]);
        dot += x * y;
        ex += x * x;
        ey += y * y;
    }
    let denom = (ex * ey).sqrt();
    if denom > 1e-6 {
        (dot / denom).clamp(-1.0, 1.0) as f32
    } else {
        0.0
    }
}

fn phase_color(corr: f32) -> Color {
    if corr >= 0.35 {
        MINT
    } else if corr >= -0.25 {
        AMBER
    } else {
        CORAL
    }
}

fn draw_phase_meter(buf: &mut Buffer, r: Rect, corr: f32, ascii: bool) {
    let tag = format!("PHASE {corr:+.2}");
    let bar_w = r.width.saturating_sub(tag.len() as u16 + 9).min(46);
    if bar_w < 7 {
        write(buf, r, &tag, fg(phase_color(corr)));
        return;
    }
    write(buf, r, " -1 ", fg(CORAL));
    let bx = r.x + 4;
    let mid = bar_w / 2;
    let pos = (((corr + 1.0) * 0.5) * f32::from(bar_w.saturating_sub(1))).round() as u16;
    let col = phase_color(corr);
    for x in 0..bar_w {
        let (ch, ink) = if x == pos {
            (if ascii { '@' } else { '◆' }, TEXT)
        } else if (x >= mid && x < pos) || (x <= mid && x > pos) {
            (if ascii { '=' } else { '━' }, col)
        } else if x == mid {
            ('|', MUTED)
        } else {
            (if ascii { '-' } else { '─' }, GRID)
        };
        buf[(bx + x, r.y)].set_char(ch).set_fg(ink);
    }
    let rx = bx + bar_w;
    if rx + 3 <= r.right() {
        write(buf, Rect::new(rx, r.y, 4, 1), " +1 ", fg(MINT));
    }
    theme::right(buf, r, &tag, bold(col));
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum XyStatus {
    Demo,
    DualLive,
    SingleLane,
    NoSignal,
}

impl XyStatus {
    const fn label(self) -> &'static str {
        match self {
            Self::Demo => "QUADRATURE",
            Self::DualLive => "DUAL LIVE",
            Self::SingleLane => "SINGLE LANE",
            Self::NoSignal => "NO SIGNAL",
        }
    }
}

fn lissajous_lanes(state: &SceneState) -> ([f32; N], [f32; N], XyStatus) {
    if state.demo {
        return (
            Lane::demo(0, state.tick).samples,
            Lane::demo(1, state.tick).samples,
            XyStatus::Demo,
        );
    }
    let Some(audio) = state.audio else {
        return ([0.0; N], [0.0; N], XyStatus::NoSignal);
    };
    let a = audio.lanes[0].samples;
    let b = audio.lanes[1].samples;
    let (_, pk_a) = audio.lanes[0].meters();
    let (_, pk_b) = audio.lanes[1].meters();
    let status = match (pk_a > 0.002, pk_b > 0.002) {
        (true, true) => XyStatus::DualLive,
        (true, false) | (false, true) => XyStatus::SingleLane,
        (false, false) => XyStatus::NoSignal,
    };
    (a, b, status)
}

struct XyPersistence {
    last_tick: u64,
    ring: Vec<([f32; N], [f32; N])>,
}

fn with_xy_persistence(
    tick: u64,
    xs: &[f32; N],
    ys: &[f32; N],
    f: impl FnOnce(&[([f32; N], [f32; N])]),
) {
    thread_local! {
        static HIST: std::cell::RefCell<XyPersistence> = const {
            std::cell::RefCell::new(XyPersistence { last_tick: 0, ring: Vec::new() })
        };
    }
    HIST.with(|cell| {
        let mut h = cell.borrow_mut();
        if tick == 0 || tick < h.last_tick || tick.saturating_sub(h.last_tick) > 4 {
            h.ring.clear();
        }
        let changed = tick != h.last_tick || h.ring.is_empty();
        f(&h.ring);
        if changed {
            h.last_tick = tick;
            h.ring.push((*xs, *ys));
            if h.ring.len() > 3 {
                h.ring.remove(0);
            }
        }
    });
}

fn draw_xy(buf: &mut Buffer, r: Rect, xs: &[f32; N], ys: &[f32; N], tick: u64, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let gain = xy_gain(xs, ys);
    let sig = holo::sig_hash(&[
        701,
        tick,
        xs[0].to_bits() as u64,
        xs[N / 2].to_bits() as u64,
        ys[0].to_bits() as u64,
        ys[N / 2].to_bits() as u64,
        holo::palette_hash(theme::pal()) as u64,
    ]);
    let mut gpu_drawn = false;
    with_xy_persistence(tick, xs, ys, |trails| {
        gpu_drawn = kitty::render_panel(r, sig, |pix| {
            draw_xy_gpu(pix, xs, ys, trails, gain);
        });
    });
    if gpu_drawn {
        holo::register_rect(r);
        return;
    }
    draw_xy_braille(buf, r, xs, ys, gain, ascii);
}

fn draw_xy_gpu(
    pix: &mut fb::PixelFb,
    xs: &[f32; N],
    ys: &[f32; N],
    trails: &[([f32; N], [f32; N])],
    gain: f32,
) {
    let pal = theme::pal();
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let mint = color_rgb(pal.primary);
    let teal = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    let (cx, cy) = (pix.w as f32 * 0.5, pix.h as f32 * 0.5);
    let rad = (cx.min(cy) * 0.88).max(4.0);
    draw_xy_graticule_gpu(pix, cx, cy, rad, grid, edge, teal);
    // Fading multi-frame CRT phosphor persistence trails behind live beam.
    for (age, (txs, tys)) in trails.iter().enumerate() {
        let fade = 0.14 + 0.10 * age as f32;
        stroke_xy_beam(
            pix, txs, tys, cx, cy, rad, gain, teal, teal, fade, 0.55, 1.4,
        );
    }
    // Live glowing phosphor beam: teal -> mint -> bright amber-white leading head.
    stroke_xy_beam(pix, xs, ys, cx, cy, rad, gain, teal, mint, 0.94, 0.85, 2.8);
    // Blazing incandescent phosphor beam head at newest sample.
    let hx = cx + (xs[N - 1] * gain).clamp(-1.0, 1.0) * rad;
    let hy = cy - (ys[N - 1] * gain).clamp(-1.0, 1.0) * rad;
    pix.dot_glow(hx, hy, warn, 1.8, 5.8, 0.92, true);
    pix.dot_glow(hx, hy, white, 1.1, 2.6, 1.0, true);
    pix.draw_hud_ticks(edge);
}

fn draw_xy_graticule_gpu(
    pix: &mut fb::PixelFb,
    cx: f32,
    cy: f32,
    rad: f32,
    grid: [u8; 3],
    edge: [u8; 3],
    teal: [u8; 3],
) {
    // Subtle phosphor ambient glow at scope center (core_r = 0.0 for seamless gradient).
    pix.dot_glow(cx, cy, teal, 0.0, rad * 0.95, 0.11, true);
    pix.ring_aa(cx, cy, rad, edge, 0.85, 1.6, 0.55, true);
    pix.ring_aa(cx, cy, rad * 0.66, grid, 0.5, 0.0, 0.28, false);
    pix.ring_aa(cx, cy, rad * 0.33, grid, 0.5, 0.0, 0.22, false);
    pix.hline_1px(cy.round() as usize, grid, 0.28, 3);
    pix.vline_1px(cx.round() as usize, grid, 0.28, 3);
    // 45-degree L / R stereo reference diagonals.
    let d = rad * std::f32::consts::FRAC_1_SQRT_2;
    pix.line_aa(
        (cx - d, cy - d),
        (cx + d, cy + d),
        grid,
        0.5,
        0.0,
        0.26,
        false,
    );
    pix.line_aa(
        (cx - d, cy + d),
        (cx + d, cy - d),
        grid,
        0.5,
        0.0,
        0.26,
        false,
    );
    // 24 perimeter degree calibration ticks (15-degree steps, bolder at 45-degree marks).
    static TICK_UNIT: std::sync::OnceLock<[(f32, f32); 24]> = std::sync::OnceLock::new();
    let ticks = TICK_UNIT.get_or_init(|| {
        std::array::from_fn(|k| (k as f32 * std::f32::consts::TAU / 24.0).sin_cos())
    });
    for (k, &(s, c)) in ticks.iter().enumerate() {
        let major = k % 3 == 0;
        let inner = rad * if major { 0.91 } else { 0.95 };
        let col = if major { edge } else { grid };
        pix.line_aa(
            (cx + c * inner, cy + s * inner),
            (cx + c * rad, cy + s * rad),
            col,
            if major { 0.7 } else { 0.5 },
            0.0,
            if major { 0.65 } else { 0.38 },
            false,
        );
    }
}

#[inline(always)]
fn catmull(p0: f32, p1: f32, p2: f32, p3: f32, u: f32) -> f32 {
    let u2 = u * u;
    let u3 = u2 * u;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * u
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * u2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * u3)
}

#[allow(clippy::too_many_arguments)]
fn stroke_xy_beam(
    pix: &mut fb::PixelFb,
    xs: &[f32; N],
    ys: &[f32; N],
    cx: f32,
    cy: f32,
    rad: f32,
    gain: f32,
    col_a: [u8; 3],
    col_b: [u8; 3],
    peak_alpha: f32,
    hw: f32,
    glow: f32,
) {
    let pt = |idx: usize| -> (f32, f32) {
        (
            cx + (xs[idx] * gain).clamp(-1.0, 1.0) * rad,
            cy - (ys[idx] * gain).clamp(-1.0, 1.0) * rad,
        )
    };
    let inv_n = 1.0 / N as f32;
    let inv_scale = 1.0 / 3.0;
    let mut prev = pt(0);
    for i in 0..(N - 1) {
        let p0 = pt(i.saturating_sub(1));
        let p1 = pt(i);
        let p2 = pt(i + 1);
        let p3 = pt((i + 2).min(N - 1));
        let t = (i + 1) as f32 * inv_n;
        let rgb = [
            (f32::from(col_a[0]) + (f32::from(col_b[0]) - f32::from(col_a[0])) * t) as u8,
            (f32::from(col_a[1]) + (f32::from(col_b[1]) - f32::from(col_a[1])) * t) as u8,
            (f32::from(col_a[2]) + (f32::from(col_b[2]) - f32::from(col_a[2])) * t) as u8,
        ];
        let alpha = (0.14 + 0.86 * t * t) * peak_alpha;
        for step in 1..=3u8 {
            let u = f32::from(step) * inv_scale;
            let cur = (
                catmull(p0.0, p1.0, p2.0, p3.0, u),
                catmull(p0.1, p1.1, p2.1, p3.1, u),
            );
            pix.line_aa(prev, cur, rgb, hw, glow, alpha, true);
            prev = cur;
        }
    }
}

fn draw_xy_braille(
    buf: &mut Buffer,
    r: Rect,
    xs: &[f32; N],
    ys: &[f32; N],
    gain: f32,
    ascii: bool,
) {
    braille::with_braille(r, buf, ascii, holo::reduced_color_flag(), |grid| {
        let cx = (grid.width() - 1.0) * 0.5;
        let cy = (grid.height() - 1.0) * 0.5;
        let rad = (cx.min(cy) * 0.88).max(1.0);
        grid.ring((cx, cy), rad, GRID, 0);
        grid.ring((cx, cy), rad * 0.5, GRID, 0);
        grid.grid_hline(cy, GRID, 3);
        grid.grid_vline(cx, GRID, 3);
        let d = rad * std::f64::consts::FRAC_1_SQRT_2;
        grid.line((cx - d, cy - d), (cx + d, cy + d), GRID, 0);
        grid.line((cx - d, cy + d), (cx + d, cy - d), GRID, 0);
        let mut prev: Option<(f64, f64)> = None;
        for i in (0..N).step_by(2) {
            let px = cx + f64::from((xs[i] * gain).clamp(-1.0, 1.0)) * rad;
            let py = cy - f64::from((ys[i] * gain).clamp(-1.0, 1.0)) * rad;
            let t = i as f32 / N as f32;
            let (ink, pri) = if t > 0.82 {
                (AMBER, 4)
            } else if t > 0.55 {
                (MINT, 3)
            } else {
                (TEAL, 2)
            };
            if let Some(a) = prev {
                grid.line(a, (px, py), ink, pri);
            }
            prev = Some((px, py));
        }
    });
}

fn xy_gain(xs: &[f32; N], ys: &[f32; N]) -> f32 {
    let pk = xs
        .iter()
        .chain(ys.iter())
        .fold(0.0_f32, |m, v| m.max(v.abs()));
    if pk > 0.001 {
        (0.92 / pk).clamp(1.0, 16.0)
    } else {
        1.0
    }
}

fn db(v: f32) -> String {
    if v <= 0.00001 {
        "-inf".into()
    } else {
        format!("{:.1}", 20. * v.log10())
    }
}
fn draw_lane(buf: &mut Buffer, r: Rect, i: usize, lane: &Lane, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let color = [TEAL, AMBER][i];
    let label = ["MICROPHONE", "SPEAKERS"][i];
    let header = row(r, 0);
    theme::fill(buf, header, BAR);
    write(buf, header, &format!(" {label}"), bold(color));
    let active = matches!(lane.status, "LIVE" | "DEMO");
    let (rms, peak) = lane.meters();
    let gain = if peak > 0. {
        2.0_f32.powf((-peak.log2()).floor().clamp(0., 5.))
    } else {
        1.
    };
    let scale = if gain > 1. && r.width >= 49 {
        format!("  TRACE {gain:.0}x")
    } else {
        String::new()
    };
    let status = if active && r.width >= 36 {
        format!("{}{scale}  PK {} dBFS ", lane.status, db(peak))
    } else {
        format!("{} ", lane.status)
    };
    if r.width as usize > label.len() + status.len() + 2 {
        theme::right(buf, header, &status, fg(TEXT));
    }
    if !active {
        write(buf, row(r, 1), lane.status, fg(MUTED));
        return;
    }
    let wave = Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(2));
    trace(buf, wave, lane, gain, color, ascii);
    if r.height >= 3 {
        meter(buf, row(r, r.height - 1), rms, peak, color, ascii);
    }
}
fn trace(buf: &mut Buffer, r: Rect, lane: &Lane, gain: f32, color: Color, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let rgb = resolve_rgb(color);
    let sig = holo::sig_hash(&[
        702,
        lane.samples[0].to_bits() as u64,
        lane.samples[N / 3].to_bits() as u64,
        lane.samples[2 * N / 3].to_bits() as u64,
        lane.samples[N - 1].to_bits() as u64,
        gain.to_bits() as u64,
        u64::from(u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0])),
        holo::palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(r, sig, |pix| {
        let pal = theme::pal();
        let grid = color_rgb(pal.grid);
        let mid = (pix.h as f32 - 1.0) * 0.5;
        pix.hline_1px(mid as usize, grid, 0.32, 3);
        let w = (pix.w as f32 - 1.0).max(1.0);
        for step in 1..6 {
            pix.vline_1px((w * step as f32 / 6.0) as usize, grid, 0.18, 4);
        }
        let x_scale = (N - 1) as f32;
        let xy = |i: usize| {
            (
                i as f32 * w / x_scale,
                mid * (1.0 - (lane.samples[i] * gain).clamp(-1.0, 1.0)),
            )
        };
        let mut prev = xy(0);
        for i in 1..N {
            let next = xy(i);
            pix.line_aa(prev, next, rgb, 0.85, 2.2, 0.96, true);
            prev = next;
        }
        pix.draw_hud_ticks(color_rgb(pal.edge));
    });
    if gpu_drawn {
        holo::register_rect(r);
        return;
    }
    braille::with_braille(r, buf, ascii, holo::reduced_color_flag(), |grid| {
        let mid = (grid.height() - 1.0) * 0.5;
        grid.grid_hline(mid, GRID, 4);
        let w = (grid.width() - 1.0).max(1.0);
        for step in 1..6 {
            grid.grid_vline(w * step as f64 / 6.0, GRID, 4);
        }
        let x_scale = (N - 1) as f64;
        let xy = |i: usize| {
            (
                i as f64 * w / x_scale,
                mid * (1.0 - f64::from((lane.samples[i] * gain).clamp(-1.0, 1.0))),
            )
        };
        let stride = (N / (grid.width().max(1.0) as usize * 2)).max(1);
        let mut prev = xy(0);
        let mut i = stride;
        while i < N {
            let next = xy(i);
            grid.line(prev, next, color, 4);
            prev = next;
            i += stride;
        }
        grid.line(prev, xy(N - 1), color, 4);
    });
}
fn meter(buf: &mut Buffer, r: Rect, rms: f32, peak: f32, color: Color, ascii: bool) {
    let label = format!("RMS {} dBFS", db(rms));
    let w = r.width.saturating_sub(label.len() as u16 + 2).min(58);
    let level = |v: f32| ((20. * v.max(0.001).log10() + 60.) / 60.).clamp(0., 1.) * f32::from(w);
    let n = level(rms).round() as u16;
    let pk = level(peak).round() as u16;
    let buf_w = usize::from(buf.area.width);
    let bx = usize::from(r.x.saturating_sub(buf.area.x));
    let by = usize::from(r.y.saturating_sub(buf.area.y));
    let row0 = by * buf_w + bx;
    for x in 0..w {
        let (c, ink) = if peak > 0. && x == pk.saturating_sub(1) {
            ('|', MINT)
        } else if x < n {
            (if ascii { '#' } else { '▰' }, color)
        } else {
            (if ascii { '-' } else { '·' }, GRID)
        };
        buf.content[row0 + usize::from(x)].set_char(c).set_fg(ink);
    }
    theme::right(buf, r, &label, fg(MUTED));
}
