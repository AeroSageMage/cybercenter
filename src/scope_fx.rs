//! Additional Audio Analyzer visualizers:
//! - `Waterfall`: scrolling 2D time × frequency HDR spectrogram
//! - `Radial`: 360° circular beat-reactive frequency mandala
//! - `VuMeters`: twin studio analog VU needle gauges + 16-band LED RTA
//! - `Ribbon3D`: 3D perspective scrolling phosphor frequency-ridge terrain
use crate::{
    audio::Lane,
    dsp::AudioSignals,
    holo::{self, braille, color_rgb, fb::PixelFb, kitty},
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::{cell::RefCell, f32::consts::TAU, sync::Arc};

const SPEC_ROWS: usize = 56;
const BANDS: usize = 64;

struct SpecHistory {
    last_tick: u64,
    rows: [[f32; BANDS]; SPEC_ROWS],
    head: usize,
    ready: bool,
}

impl Default for SpecHistory {
    fn default() -> Self {
        Self {
            last_tick: 0,
            rows: [[0.0; BANDS]; SPEC_ROWS],
            head: 0,
            ready: false,
        }
    }
}

fn synth_spectrum(tick: u64) -> [f32; BANDS] {
    let t = (tick % 54_000) as f32 * 0.08;
    std::array::from_fn(|b| {
        let f = b as f32 / (BANDS - 1) as f32;
        let sub = (-(f - (0.09 + 0.03 * (t * 0.7).sin())).powi(2) * 180.0).exp()
            * (0.55 + 0.32 * (t * 1.4).sin().abs());
        let p1 = (-(f - (0.32 + 0.13 * (t * 0.45).sin())).powi(2) * 110.0).exp() * 0.74;
        let p2 = (-(f - (0.64 + 0.15 * (t * 0.31).cos())).powi(2) * 130.0).exp() * 0.58;
        let hi = (0.06 + 0.14 * (t * 2.1 + f * 22.0).sin().abs()) * (1.0 - f * 0.55);
        (sub + p1 + p2 + hi).clamp(0.0, 0.96)
    })
}

fn effective_spectrum(state: &SceneState) -> [f32; BANDS] {
    if state.demo {
        return synth_spectrum(state.tick);
    }
    state
        .signals
        .map(|sig| sig.audio.spectrum)
        .unwrap_or([0.0; BANDS])
}

pub(crate) fn live_audio_badge(state: &SceneState, ascii: bool) -> Option<&'static str> {
    if state.demo || state.signals.is_some_and(|sig| sig.audio.active) {
        return None;
    }
    Some(if ascii {
        "LIVE - NO AUDIO "
    } else {
        "LIVE · NO AUDIO "
    })
}

fn draw_live_audio_badge(buf: &mut Buffer, r: Rect, state: &SceneState) -> bool {
    let Some(badge) = live_audio_badge(state, state.ascii) else {
        return false;
    };
    theme::right(buf, r, badge, bold(CORAL));
    true
}

fn with_spec_history<R>(
    tick: u64,
    live: &[f32; BANDS],
    demo: bool,
    f: impl FnOnce(&[[f32; BANDS]; SPEC_ROWS], usize) -> R,
) -> R {
    thread_local! {
        static HIST: RefCell<SpecHistory> = RefCell::new(SpecHistory::default());
    }
    HIST.with(|cell| {
        let mut h = cell.borrow_mut();
        if !h.ready || tick == 0 || tick <= h.last_tick || tick.saturating_sub(h.last_tick) > 6 {
            for r in 0..SPEC_ROWS {
                let back = (SPEC_ROWS - 1 - r) as u64;
                h.rows[r] = if demo {
                    synth_spectrum(tick.saturating_sub(back))
                } else {
                    *live
                };
            }
            h.head = SPEC_ROWS - 1;
            h.ready = true;
        } else {
            let next = (h.head + 1) % SPEC_ROWS;
            h.head = next;
            h.rows[next] = *live;
        }
        h.last_tick = tick;
        f(&h.rows, h.head)
    })
}

#[inline(always)]
fn hist_row(rows: &[[f32; BANDS]; SPEC_ROWS], head: usize, age: usize) -> &[f32; BANDS] {
    &rows[(head + SPEC_ROWS - age.min(SPEC_ROWS - 1)) % SPEC_ROWS]
}

#[inline(always)]
fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * k) as u8,
        (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * k) as u8,
        (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * k) as u8,
    ]
}

type HeatLut = [[u8; 3]; 256];

fn build_heat_lut(pal: Palette) -> HeatLut {
    let stops = [
        color_rgb(pal.panel),
        color_rgb(pal.grid),
        color_rgb(pal.secondary),
        color_rgb(pal.primary),
        color_rgb(pal.warn),
        color_rgb(pal.alert),
        color_rgb(pal.text),
    ];
    std::array::from_fn(|idx| {
        let v = (idx as f32 / 255.0).powf(0.85);
        let scaled = v.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
        let i = (scaled as usize).min(stops.len() - 2);
        mix_rgb(stops[i], stops[i + 1], scaled - i as f32)
    })
}

fn cached_heat_lut() -> HeatLut {
    let pal = theme::pal();
    let key = holo::palette_hash(pal);
    thread_local! {
        static HEAT_LUT: RefCell<Option<(u32, HeatLut)>> = const { RefCell::new(None) };
    }
    HEAT_LUT.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.is_none_or(|(cached_key, _)| cached_key != key) {
            *cache = Some((key, build_heat_lut(pal)));
        }
        cache.expect("heat LUT cache initialized").1
    })
}

// ── 1. SPECTROGRAM WATERFALL ─────────────────────────────────────────────────

pub(crate) fn render_waterfall(buf: &mut Buffer, r: Rect, state: &SceneState) {
    if r.height < 2 {
        return;
    }
    let spec = effective_spectrum(state);
    let header = row(r, 0);
    theme::fill(buf, header, BAR);
    write(
        buf,
        header,
        " SPECTROGRAM  TIME x FREQ WATERFALL",
        bold(TEAL),
    );
    if r.width >= 48 && !draw_live_audio_badge(buf, header, state) {
        theme::right(buf, header, "64-BAND HDR  SCROLLING ", fg(MUTED));
    }
    let body = Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(2));
    let sig = holo::sig_hash(&[
        701,
        state.tick,
        spec[0].to_bits() as u64,
        spec[16].to_bits() as u64,
        holo::palette_hash(theme::pal()) as u64,
    ]);
    with_spec_history(state.tick, &spec, state.demo, |rows, head| {
        let gpu_drawn = kitty::render_panel_raw(body, sig, |pix| {
            draw_waterfall_gpu(pix, rows, head);
        });
        if gpu_drawn {
            holo::register_rect(body);
        } else {
            draw_waterfall_text(buf, body, rows, head, state.ascii, state.reduced_color);
        }
    });
    if r.height >= 3 {
        write(
            buf,
            row(r, r.height - 1),
            "20Hz     200Hz     1kHz     4kHz     8kHz",
            fg(MUTED),
        );
    }
}

fn waterfall_row_mix(
    rows: &[[f32; BANDS]; SPEC_ROWS],
    head: usize,
    r0: usize,
    ry: f32,
) -> [f32; BANDS] {
    let row_a = hist_row(rows, head, r0);
    let row_b = hist_row(rows, head, r0 + 1);
    std::array::from_fn(|b| row_a[b] + (row_b[b] - row_a[b]) * ry)
}

fn fill_waterfall_row(
    row_rgba: &mut [u8],
    col_lut: &[(usize, f32)],
    row_mix: &[f32; BANDS],
    scan_dim: f32,
    lut: &HeatLut,
) {
    let pixels = row_rgba.as_chunks_mut::<4>().0;
    let width = pixels.len();
    for (xi, &(b0, bx)) in col_lut.iter().enumerate() {
        let x = xi * 2;
        let v = row_mix[b0] + (row_mix[b0 + 1] - row_mix[b0]) * bx;
        let idx = (v.clamp(0.0, 1.0) * scan_dim) as usize;
        let rgb = lut[idx.min(255)];
        for px in &mut pixels[x..(x + 2).min(width)] {
            *px = [rgb[0], rgb[1], rgb[2], 255];
        }
    }
}

fn copy_waterfall_pair(stripe: &mut [u8], stride: usize, local_y: usize) {
    let row0 = local_y * stride;
    let (head, tail) = stripe.split_at_mut(row0 + stride);
    let src = &head[row0..row0 + stride];
    tail[..stride].copy_from_slice(src);
}

type WaterfallColLut = Arc<[(usize, f32)]>;

fn cached_waterfall_col_lut(w: usize) -> WaterfallColLut {
    thread_local! {
        static COL_LUT: RefCell<Option<(usize, WaterfallColLut)>> = const { RefCell::new(None) };
    }
    COL_LUT.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.as_ref().is_none_or(|(cached_w, _)| *cached_w != w) {
            let inv_w = (BANDS - 1) as f32 / w as f32;
            let lut: WaterfallColLut = (0..w)
                .step_by(2)
                .map(|x| {
                    let bf = x as f32 * inv_w;
                    let b0 = (bf as usize).min(BANDS - 2);
                    (b0, bf - b0 as f32)
                })
                .collect();
            *cache = Some((w, lut));
        }
        Arc::clone(
            &cache
                .as_ref()
                .expect("waterfall column LUT cache initialized")
                .1,
        )
    })
}

fn draw_waterfall_gpu(pix: &mut PixelFb, rows: &[[f32; BANDS]; SPEC_ROWS], head: usize) {
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    let lut = cached_heat_lut();
    let (w, h) = (pix.w, pix.h);
    if w == 0 || h == 0 {
        return;
    }
    let inv_h = (SPEC_ROWS - 1) as f32 / h as f32;
    let col_lut = cached_waterfall_col_lut(w);
    let stride = w * 4;
    holo::pool::par_rows_mut(&mut pix.rgba[..w * h * 4], stride, 2, 24, |y0, stripe| {
        let stripe_rows = stripe.len() / stride;
        for local_y in (0..stripe_rows).step_by(2) {
            let y = y0 + local_y;
            let rf = y as f32 * inv_h;
            let r0 = (rf as usize).min(SPEC_ROWS - 2);
            let ry = rf - r0 as f32;
            let row_mix = waterfall_row_mix(rows, head, r0, ry);
            let scan_dim = if (y & 3) == 0 { 214.2f32 } else { 255.0f32 };
            fill_waterfall_row(
                &mut stripe[local_y * stride..(local_y + 1) * stride],
                &col_lut,
                &row_mix,
                scan_dim,
                &lut,
            );
            if local_y + 1 < stripe_rows {
                copy_waterfall_pair(stripe, stride, local_y);
            }
        }
    });
    for k in 1..6 {
        pix.vline_1px((w * k) / 6, grid, 0.25, 4);
    }
    pix.hline_1px(1, color_rgb(pal.primary), 0.72, 1);
    pix.draw_hud_ticks(edge);
}

fn draw_waterfall_text(
    buf: &mut Buffer,
    area: Rect,
    rows: &[[f32; BANDS]; SPEC_ROWS],
    head: usize,
    ascii: bool,
    reduced: bool,
) {
    let chars: &[char] = if ascii {
        &[' ', '.', ':', '-', '=', '+', '*', '#', '@']
    } else {
        &[' ', '░', '▒', '▓', '█']
    };
    for dy in 0..area.height {
        let r_idx =
            (usize::from(dy) * SPEC_ROWS / usize::from(area.height.max(1))).min(SPEC_ROWS - 1);
        let row_spec = hist_row(rows, head, r_idx);
        for dx in 0..area.width {
            let b_idx = (usize::from(dx) * BANDS / usize::from(area.width.max(1))).min(BANDS - 1);
            let v = row_spec[b_idx].clamp(0.0, 1.0);
            let ch = chars[((v * (chars.len() - 1) as f32).round() as usize).min(chars.len() - 1)];
            let col = if reduced {
                TEXT
            } else if v > 0.75 {
                CORAL
            } else if v > 0.48 {
                AMBER
            } else if v > 0.24 {
                MINT
            } else {
                TEAL
            };
            buf[(area.x + dx, area.y + dy)].set_char(ch).set_fg(col);
        }
    }
}

// ── 2. RADIAL 360° AUDIO MANDALA ─────────────────────────────────────────────

pub(crate) fn render_radial(buf: &mut Buffer, r: Rect, state: &SceneState) {
    if r.height < 2 {
        return;
    }
    let fallback = AudioSignals::default();
    let audio = state.signals.map(|s| &s.audio).unwrap_or(&fallback);
    let spec = effective_spectrum(state);
    let bass = audio.bass.max(spec[0..6].iter().sum::<f32>() / 6.0);
    let beat = audio.beat_env.max((bass - 0.35).max(0.0));
    let header = row(r, 0);
    theme::fill(buf, header, BAR);
    write(buf, header, " RADIAL RING  360 ANALYZER", bold(MINT));
    if r.width >= 48 && !draw_live_audio_badge(buf, header, state) {
        let tag = format!("BASS {:02.0}%  BEAT {:02.0}% ", bass * 100.0, beat * 100.0);
        theme::right(
            buf,
            header,
            &tag,
            fg(if beat > 0.45 { AMBER } else { MUTED }),
        );
    }
    let body = Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(1));
    let sig = holo::sig_hash(&[
        702,
        state.tick,
        bass.to_bits() as u64,
        beat.to_bits() as u64,
        holo::palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(body, sig, |pix| {
        draw_radial_gpu(pix, &spec, &audio.peak_hold, bass, beat, state.tick);
    });
    if gpu_drawn {
        holo::register_rect(body);
    } else {
        draw_radial_braille(buf, body, &spec, bass, state.ascii);
    }
}

fn draw_radial_gpu(
    pix: &mut PixelFb,
    spec: &[f32; BANDS],
    peaks: &[f32; BANDS],
    bass: f32,
    beat: f32,
    tick: u64,
) {
    let pal = theme::pal();
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let prim = color_rgb(pal.primary);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let white = color_rgb(pal.text);
    let (cx, cy) = (pix.w as f32 * 0.5, pix.h as f32 * 0.5);
    let max_r = (cx.min(cy) * 0.90).max(10.0);
    let base_r = max_r * (0.34 + bass * 0.08);
    let span_r = max_r * 0.54;
    // Soft bass energy bloom + concentric HUD reference rings.
    pix.dot_glow(
        cx,
        cy,
        prim,
        0.0,
        base_r * (1.2 + beat * 0.55),
        0.24 + beat * 0.16,
        true,
    );
    pix.ring_aa(cx, cy, max_r, grid, 0.55, 0.0, 0.30, false);
    pix.ring_aa(cx, cy, base_r + span_r * 0.5, grid, 0.5, 0.0, 0.22, false);
    pix.ring_aa(cx, cy, base_r, edge, 0.85, 2.0, 0.72, true);
    pix.ring_aa(cx, cy, base_r * 0.62, sec, 0.55, 1.0, 0.45, true);
    let spin = (tick % 36_000) as f32 * 0.008;
    // 64 mirrored frequency spokes + outer envelope ribbon + peak-hold blips.
    let mut prev_tip: Option<(f32, f32)> = None;
    let mut first_tip = None;
    for i in 0..BANDS {
        let band = if i < 32 { i * 2 } else { (63 - i) * 2 };
        let v = spec[band].clamp(0.0, 1.0);
        let pk = peaks[band].max(v).clamp(0.0, 1.0);
        let ang = spin + TAU * i as f32 / BANDS as f32 - std::f32::consts::FRAC_PI_2;
        let (s, c) = ang.sin_cos();
        let r0 = base_r * (1.0 - v * 0.18);
        let r1 = base_r + v * span_r;
        let p0 = (cx + c * r0, cy + s * r0);
        let p1 = (cx + c * r1, cy + s * r1);
        let col = if v > 0.72 {
            mix_rgb(warn, alert, (v - 0.72) / 0.28)
        } else if v > 0.38 {
            mix_rgb(prim, warn, (v - 0.38) / 0.34)
        } else {
            mix_rgb(sec, prim, v / 0.38)
        };
        pix.line_aa(p0, p1, col, 0.95, 2.4, 0.92, true);
        let rp = base_r + pk * span_r + 3.0;
        pix.dot_glow(cx + c * rp, cy + s * rp, white, 0.85, 2.2, 0.72, true);
        if let Some(a) = prev_tip {
            pix.line_aa(a, p1, prim, 0.55, 1.2, 0.52, true);
        } else {
            first_tip = Some(p1);
        }
        prev_tip = Some(p1);
    }
    if let (Some(a), Some(b)) = (prev_tip, first_tip) {
        pix.line_aa(a, b, prim, 0.55, 1.2, 0.52, true);
    }
    pix.dot_glow(
        cx,
        cy,
        white,
        1.8 + beat * 2.2,
        6.0 + beat * 8.0,
        0.88,
        true,
    );
    pix.draw_hud_ticks(edge);
}

fn draw_radial_braille(buf: &mut Buffer, r: Rect, spec: &[f32; BANDS], bass: f32, ascii: bool) {
    braille::with_braille(r, buf, ascii, holo::reduced_color_flag(), |grid| {
        let (cx, cy) = (grid.width() * 0.5, grid.height() * 0.5);
        let max_r = (cx.min(cy) * 0.88).max(2.0);
        let base_r = max_r * (0.36 + f64::from(bass) * 0.08);
        grid.ring((cx, cy), base_r, GRID, 1);
        grid.ring((cx, cy), max_r, GRID, 0);
        for i in (0..BANDS).step_by(2) {
            let v = f64::from(spec[i].clamp(0.0, 1.0));
            let (s, c) = (std::f64::consts::TAU * i as f64 / BANDS as f64).sin_cos();
            let col = if v > 0.68 {
                CORAL
            } else if v > 0.35 {
                AMBER
            } else {
                MINT
            };
            grid.line(
                (cx + c * base_r, cy + s * base_r),
                (
                    cx + c * (base_r + v * max_r * 0.55),
                    cy + s * (base_r + v * max_r * 0.55),
                ),
                col,
                3,
            );
        }
    });
}

// ── 3. STEREO ANALOG VU NEEDLES + 16-BAND OCTAVE RTA ─────────────────────────

fn lane_levels(state: &SceneState) -> [(f32, f32); 2] {
    if state.demo {
        return [
            Lane::demo(0, state.tick).meters(),
            Lane::demo(1, state.tick).meters(),
        ];
    }
    if let Some(audio) = state.audio {
        return [audio.lanes[0].meters(), audio.lanes[1].meters()];
    }
    [(0.0, 0.0), (0.0, 0.0)]
}

pub(crate) fn render_vu_rta(buf: &mut Buffer, r: Rect, state: &SceneState) {
    if r.height < 2 {
        return;
    }
    let levels = lane_levels(state);
    let spec = effective_spectrum(state);
    let header = row(r, 0);
    theme::fill(buf, header, BAR);
    write(buf, header, " ANALOG VU + 16-BAND RTA", bold(AMBER));
    if r.width >= 48 && !draw_live_audio_badge(buf, header, state) {
        let ldb = 20.0 * levels[0].0.max(1e-4).log10();
        let rdb = 20.0 * levels[1].0.max(1e-4).log10();
        theme::right(
            buf,
            header,
            &format!("MIC {ldb:+.1}dB  SPK {rdb:+.1}dB "),
            fg(TEXT),
        );
    }
    let body = Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(1));
    let sig = holo::sig_hash(&[
        703,
        state.tick,
        levels[0].0.to_bits() as u64,
        levels[1].0.to_bits() as u64,
        holo::palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(body, sig, |pix| {
        draw_vu_rta_gpu(pix, levels, &spec);
    });
    if gpu_drawn {
        holo::register_rect(body);
    } else {
        draw_vu_rta_braille(buf, body, levels, &spec, state.ascii);
    }
}

fn draw_vu_rta_gpu(pix: &mut PixelFb, levels: [(f32, f32); 2], spec: &[f32; BANDS]) {
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    let split_y = (pix.h as f32 * 0.58).max(24.0);
    let dial_w = pix.w as f32 * 0.5;
    for (ch, &(rms, peak)) in levels.iter().enumerate() {
        let cx = dial_w * (ch as f32 + 0.5);
        let cy = split_y * 0.90;
        let rad = (dial_w * 0.42).min(split_y * 0.78).max(12.0);
        let vu = ((20.0 * rms.max(1e-4).log10() + 34.0) / 36.0).clamp(0.0, 1.0);
        let pk_norm = ((20.0 * peak.max(1e-4).log10() + 34.0) / 36.0).clamp(0.0, 1.0);
        draw_single_vu_gpu(pix, cx, cy, rad, vu, pk_norm, ch == 0);
    }
    pix.hline_1px(split_y as usize, edge, 0.45, 2);
    draw_rta_rack_gpu(pix, split_y + 8.0, spec);
    pix.draw_hud_ticks(edge);
}

fn draw_vu_scale_gpu(
    pix: &mut PixelFb,
    cx: f32,
    cy: f32,
    rad: f32,
    a0: f32,
    a1: f32,
    base_col: [u8; 3],
) {
    let pal = theme::pal();
    let grid = color_rgb(pal.grid);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let mut prev = (cx + a0.cos() * rad, cy + a0.sin() * rad);
    for k in 1..=36 {
        let f = k as f32 / 36.0;
        let ang = a0 + (a1 - a0) * f;
        let cur = (cx + ang.cos() * rad, cy + ang.sin() * rad);
        let col = if f > 0.75 {
            alert
        } else if f > 0.55 {
            warn
        } else {
            base_col
        };
        pix.line_aa(
            prev,
            cur,
            col,
            if f > 0.75 { 1.1 } else { 0.8 },
            1.6,
            0.88,
            true,
        );
        prev = cur;
    }
    for k in 0..=12 {
        let f = k as f32 / 12.0;
        let ang = a0 + (a1 - a0) * f;
        let major = k % 3 == 0;
        let r_in = rad * if major { 0.84 } else { 0.91 };
        let col = if f > 0.75 { alert } else { grid };
        pix.line_aa(
            (cx + ang.cos() * r_in, cy + ang.sin() * r_in),
            (cx + ang.cos() * rad, cy + ang.sin() * rad),
            col,
            if major { 0.75 } else { 0.5 },
            0.0,
            if major { 0.85 } else { 0.45 },
            false,
        );
    }
}

fn draw_single_vu_gpu(
    pix: &mut PixelFb,
    cx: f32,
    cy: f32,
    rad: f32,
    vu: f32,
    peak: f32,
    left: bool,
) {
    let pal = theme::pal();
    let prim = color_rgb(pal.primary);
    let base_col = color_rgb(if left { pal.secondary } else { pal.warn });
    let alert = color_rgb(pal.alert);
    let white = color_rgb(pal.text);
    let (a0, a1) = (-2.32f32, -0.82f32);
    draw_vu_scale_gpu(pix, cx, cy, rad, a0, a1, base_col);
    let pk_ang = a0 + (a1 - a0) * peak;
    pix.dot_glow(
        cx + pk_ang.cos() * (rad * 0.95),
        cy + pk_ang.sin() * (rad * 0.95),
        alert,
        1.5,
        4.2,
        if peak > 0.78 { 0.95 } else { 0.45 },
        true,
    );
    let ang = a0 + (a1 - a0) * vu;
    let tip = (cx + ang.cos() * (rad * 0.93), cy + ang.sin() * (rad * 0.93));
    let ncol = if vu > 0.78 { alert } else { prim };
    pix.line_aa((cx, cy), tip, ncol, 1.1, 3.0, 0.96, true);
    pix.line_aa((cx, cy), tip, white, 0.55, 1.0, 0.95, true);
    pix.ring_aa(cx, cy, 5.5, base_col, 0.8, 1.6, 0.85, true);
    pix.dot_glow(cx, cy, white, 1.8, 4.0, 0.95, true);
}

fn draw_rta_rack_gpu(pix: &mut PixelFb, top_y: f32, spec: &[f32; BANDS]) {
    let pal = theme::pal();
    let prim = color_rgb(pal.primary);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let avail_h = (pix.h as f32 - top_y - 8.0).max(4.0);
    let bins = 16usize;
    let pad_x = 14.0f32;
    let slot_w = ((pix.w as f32 - pad_x * 2.0) / bins as f32).max(3.0);
    let bar_w = (slot_w * 0.72).max(2.0) as usize;
    let seg_h = 5usize;
    for b in 0..bins {
        let v = (spec[b * 4..b * 4 + 4].iter().sum::<f32>() * 0.25).clamp(0.0, 1.0);
        let x0 = (pad_x + b as f32 * slot_w + (slot_w - bar_w as f32) * 0.5) as usize;
        let total_segs = ((avail_h as usize) / seg_h).max(1);
        let lit = ((v * total_segs as f32).round() as usize).min(total_segs);
        for s in 0..total_segs {
            let frac = s as f32 / total_segs.max(1) as f32;
            let y1 = (pix.h.saturating_sub(8)).saturating_sub(s * seg_h);
            let y0 = y1.saturating_sub(seg_h - 2);
            let col = if frac > 0.78 {
                alert
            } else if frac > 0.52 {
                warn
            } else if frac > 0.25 {
                prim
            } else {
                sec
            };
            let alpha = if s < lit { 0.92 } else { 0.14 };
            pix.fill_rect_over(x0, y0, bar_w, y1 - y0, col, alpha);
        }
    }
}

fn draw_vu_rta_braille(
    buf: &mut Buffer,
    r: Rect,
    levels: [(f32, f32); 2],
    spec: &[f32; BANDS],
    ascii: bool,
) {
    braille::with_braille(r, buf, ascii, holo::reduced_color_flag(), |grid| {
        let (w, h) = (grid.width(), grid.height());
        let cy = h * 0.55;
        let rad = (w * 0.20).min(cy * 0.85).max(2.0);
        for (ch, &(rms, _)) in levels.iter().enumerate() {
            let cx = w * if ch == 0 { 0.25 } else { 0.75 };
            let vu = ((20.0 * f64::from(rms.max(1e-4)).log10() + 34.0) / 36.0).clamp(0.0, 1.0);
            let ang = -2.32 + 1.50 * vu;
            grid.line(
                (cx, cy),
                (cx + ang.cos() * rad, cy + ang.sin() * rad),
                AMBER,
                4,
            );
            grid.ring((cx, cy), rad * 0.15, TEAL, 2);
        }
        let base_y = h - 1.0;
        for b in 0..16usize {
            let v = f64::from(spec[b * 4..b * 4 + 4].iter().sum::<f32>() * 0.25);
            let x = (b as f64 + 0.5) * w / 16.0;
            grid.line((x, base_y), (x, base_y - v * h * 0.35), MINT, 3);
        }
    });
}

// ── 4. 3D PERSPECTIVE WAVEFORM TERRAIN (RIBBON 3D) ───────────────────────────

pub(crate) fn render_ribbon3d(buf: &mut Buffer, r: Rect, state: &SceneState) {
    if r.height < 2 {
        return;
    }
    let spec = effective_spectrum(state);
    let header = row(r, 0);
    theme::fill(buf, header, BAR);
    write(buf, header, " 3D WAVE TERRAIN  HARMONIC RIDGES", bold(TEAL));
    if r.width >= 48 && !draw_live_audio_badge(buf, header, state) {
        theme::right(buf, header, "18-SLICE PERSPECTIVE ", fg(MUTED));
    }
    let body = Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(1));
    let sig = holo::sig_hash(&[
        704,
        state.tick,
        spec[0].to_bits() as u64,
        spec[16].to_bits() as u64,
        holo::palette_hash(theme::pal()) as u64,
    ]);
    with_spec_history(state.tick, &spec, state.demo, |rows, head| {
        let gpu_drawn = kitty::render_panel(body, sig, |pix| {
            draw_ribbon3d_gpu(pix, rows, head);
        });
        if gpu_drawn {
            holo::register_rect(body);
        } else {
            draw_ribbon3d_braille(buf, body, rows, head, state.ascii);
        }
    });
}

fn draw_ribbon3d_gpu(pix: &mut PixelFb, rows: &[[f32; BANDS]; SPEC_ROWS], head: usize) {
    let pal = theme::pal();
    let bg = color_rgb(pal.panel);
    let sec = color_rgb(pal.secondary);
    let prim = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    let edge = color_rgb(pal.edge);
    let (w, h) = (pix.w as f32, pix.h as f32);
    let slices = 18usize;
    let pts = 48usize;
    // Draw back-to-front so nearer mountain ridges cleanly occlude distant ones.
    for s in (0..slices).rev() {
        let depth = s as f32 / (slices - 1) as f32; // 0 = front, 1 = far horizon
        let row_idx = (s * 3).min(SPEC_ROWS - 1);
        let row_spec = hist_row(rows, head, row_idx);
        let persp = 1.0 - depth * 0.44;
        let base_y = h * (0.90 - depth * 0.68);
        let amp = h * (0.28 * persp);
        let x_left = w * 0.5 - (w * 0.47) * persp;
        let x_span = w * 0.94 * persp;
        let col = if s == 0 {
            mix_rgb(prim, white, 0.35)
        } else if depth < 0.45 {
            mix_rgb(prim, sec, depth / 0.45)
        } else {
            mix_rgb(sec, warn, (depth - 0.45) / 0.55)
        };
        let alpha = (0.96 - depth * 0.62).clamp(0.24, 0.96);
        let mut pts_arr = [(0.0f32, 0.0f32); 48];
        for (k, pt) in pts_arr.iter_mut().enumerate() {
            let f = k as f32 / (pts - 1) as f32;
            let b = (f * (BANDS - 1) as f32) as usize;
            let v = row_spec[b].clamp(0.0, 1.0);
            *pt = (x_left + f * x_span, (base_y - v * amp).max(4.0));
        }
        // Darken occlusion apron directly beneath ridge for crisp 3D depth separation.
        let base_fill = (base_y + 10.0).min(h - 1.0);
        pix.area_fill_polyline_grad(&pts_arr, base_fill, bg, 0.72);
        for k in 1..pts {
            pix.line_aa(
                pts_arr[k - 1],
                pts_arr[k],
                col,
                if s == 0 { 1.0 } else { 0.72 },
                1.6,
                alpha,
                true,
            );
        }
    }
    pix.draw_hud_ticks(edge);
}

fn draw_ribbon3d_braille(
    buf: &mut Buffer,
    r: Rect,
    rows: &[[f32; BANDS]; SPEC_ROWS],
    head: usize,
    ascii: bool,
) {
    braille::with_braille(r, buf, ascii, holo::reduced_color_flag(), |grid| {
        let (w, h) = (grid.width(), grid.height());
        let slices = 10usize;
        for s in (0..slices).rev() {
            let depth = s as f64 / (slices - 1) as f64;
            let row_spec = hist_row(rows, head, (s * 5).min(SPEC_ROWS - 1));
            let base_y = h * (0.90 - depth * 0.68);
            let amp = h * (0.28 * (1.0 - depth * 0.4));
            let col = if s < 3 {
                MINT
            } else if s < 7 {
                TEAL
            } else {
                AMBER
            };
            let mut prev = None;
            for k in 0..24usize {
                let f = k as f64 / 23.0;
                let b = ((f * (BANDS - 1) as f64) as usize).min(BANDS - 1);
                let pt = (
                    w * (0.04 + f * 0.92),
                    (base_y - f64::from(row_spec[b]) * amp).max(0.0),
                );
                if let Some(a) = prev {
                    grid.line(a, pt, col, if s < 3 { 3 } else { 2 });
                }
                prev = Some(pt);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_rows() -> [[f32; BANDS]; SPEC_ROWS] {
        std::array::from_fn(|r| {
            std::array::from_fn(|b| ((r * 37 + b * 19 + (r * b) % 23) % 251) as f32 / 251.0)
        })
    }

    fn draw_serial(
        rows: &[[f32; BANDS]; SPEC_ROWS],
        head: usize,
        width: usize,
        height: usize,
    ) -> PixelFb {
        let serial = std::sync::Mutex::new(PixelFb::default());
        holo::pool::par_for_index(1, 1, |_, _| {
            let mut pix = serial.lock().expect("serial waterfall framebuffer");
            pix.resize_fill_bg(width, height, [0, 0, 0]);
            draw_waterfall_gpu(&mut pix, rows, head);
        });
        serial.into_inner().expect("serial waterfall framebuffer")
    }

    fn assert_waterfall_parallel_matches_serial(width: usize, height: usize) {
        let rows = test_rows();
        let mut parallel = PixelFb::default();
        parallel.resize_fill_bg(width, height, [0, 0, 0]);
        draw_waterfall_gpu(&mut parallel, &rows, 11);
        let serial = draw_serial(&rows, 11, width, height);
        assert_eq!(parallel.rgba, serial.rgba);
    }

    #[test]
    fn waterfall_parallel_rows_match_forced_serial_bit_exactly() {
        for (width, height) in [(160, 64), (161, 65)] {
            assert_waterfall_parallel_matches_serial(width, height);
        }
    }
}
