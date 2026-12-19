//! HOLOCORE v3 GRID HUM (ZERO-NETWORK PURE-RUST GOERTZEL 50/60 Hz ENF RESONATOR):
//! Runs live on `st.audio` samples when audio capture is active (or deterministic
//! continental synchronous-grid frequency drift in `--demo`), rendered as a machined
//! Phasor Synchroscope & Deviation Spiral, Narrowband ENF Spectrogram, and Inertia Pendulum.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, heat_rgb, render_holo_pane, split_body},
    holo::{self, color_rgb, fb::PixelFb, stage25d},
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" PHASOR SPIRAL ", " ENF SPECTRUM ", " LOAD INERTIA "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 6)
}

/// Exact single-bin Goertzel DFT magnitude at `target_hz` over `samples` sampled at `sr`.
pub fn goertzel_mag(samples: &[f32], sr: f32, target_hz: f32) -> f32 {
    if samples.is_empty() || sr <= 1.0 {
        return 0.0;
    }
    let omega = TAU * target_hz / sr;
    let coeff = 2.0 * omega.cos();
    let (mut s1, mut s2) = (0.0f32, 0.0f32);
    for &x in samples {
        let s0 = x + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
    power.sqrt() / samples.len() as f32
}

struct EnfState {
    nominal_hz: f32,
    live_audio: bool,
    freq_hz: f32,
    dev_mhz: f32,
    history_mhz: [f32; 48],
    harmonics: [f32; 5],
}

fn measure_enf(st: &SceneState, c: ExtCtrl) -> EnfState {
    let nominal_hz = if c.flag % 2 == 1 { 50.0 } else { 60.0 };
    let live_audio = st
        .audio
        .is_some_and(|a| a.lanes[0].status == "LIVE" && a.lanes[0].meters().1 > 0.005);
    let mut history_mhz = [0.0f32; 48];
    let t = st.tick as f32 * 0.04;
    for (i, slot) in history_mhz.iter_mut().enumerate() {
        let x = t - (47 - i) as f32 * 0.14;
        *slot = 18.0 * (x * 0.35).sin() + 9.5 * (x * 0.87).cos() - 6.0 * (x * 0.19).sin();
    }
    let mut dev_mhz = history_mhz[47];
    let mut harmonics = [0.92, 0.18, 0.36, 0.09, 0.14];
    if live_audio && let Some(audio) = st.audio {
        let samples = &audio.lanes[0].samples;
        let sr = 16_000.0;
        let mut best_df = 0.0f32;
        let mut best_m = 0.0f32;
        for step in -10..=10 {
            let df = step as f32 * 0.005;
            let m = goertzel_mag(samples, sr, nominal_hz + df);
            if m > best_m {
                best_m = m;
                best_df = df;
            }
        }
        if best_m > 1e-4 {
            dev_mhz = best_df * 1000.0;
            history_mhz[47] = dev_mhz;
            for (h_idx, slot) in harmonics.iter_mut().enumerate() {
                let m = goertzel_mag(samples, sr, nominal_hz * (h_idx + 1) as f32);
                *slot = (m / best_m).clamp(0.04, 1.0);
            }
        }
    }
    EnfState {
        nominal_hz,
        live_audio,
        freq_hz: nominal_hz + dev_mhz / 1000.0,
        dev_mhz,
        history_mhz,
        harmonics,
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let enf = measure_enf(st, c);
    let badge = if enf.live_audio {
        " [LIVE] MIC GOERTZEL "
    } else {
        " [SYN] ENF RESONATOR "
    };
    ext_ui::draw_header(
        buf,
        r,
        " GRID HUM / 50-60Hz ENF",
        PILLS,
        c.view % 3,
        badge,
        if enf.dev_mhz.abs() > 28.0 {
            CORAL
        } else {
            MINT
        },
    );
    draw_subbar(buf, r, &enf);
    if r.height < 8 || r.width < 24 {
        return;
    }
    let (main_r, rail_r) = split_body(r);
    if st.ascii || st.reduced_color {
        render_ascii(buf, main_r, &enf);
    } else {
        render_holo(buf, main_r, st, &enf, c);
    }
    if let Some(rail) = rail_r {
        draw_rail(buf, rail, &enf);
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, enf: &EnfState) {
    if r.height < 3 {
        return;
    }
    let grid_name = if enf.nominal_hz < 55.0 {
        "EU 50Hz"
    } else {
        "US 60Hz"
    };
    let txt = format!(
        " NOMINAL {grid_name} | MEASURED {:.4} Hz | Δ {:+.1} mHz | [F] Toggle 50/60Hz",
        enf.freq_hz, enf.dev_mhz
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if enf.dev_mhz.abs() > 28.0 {
            CORAL
        } else {
            MINT
        }),
    );
    if r.width >= 96 {
        right(buf, row(r, 1), " ZERO-NET GOERTZEL ", fg(TEAL));
    }
}

fn render_holo(buf: &mut Buffer, r: Rect, st: &SceneState, enf: &EnfState, c: ExtCtrl) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        452,
        u64::from(view),
        u64::from(c.flag),
        stage25d::anim_step(st.tick, 96),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        452,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_phasor_spiral(fb, p, enf, phase),
            1 => draw_enf_spectrum(fb, p, enf, phase),
            _ => draw_inertia_pendulum(fb, p, enf, phase),
        },
    ) {
        let s = format!(
            " ENF {:.4} Hz ({:+.1} mHz) | THD 3f {:.0}% | SYNC LOCK ±50 mHz BAND ",
            enf.freq_hz,
            enf.dev_mhz,
            enf.harmonics[2] * 100.0
        );
        write(
            buf,
            Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
            &s,
            bold(MINT),
        );
    } else {
        render_ascii(buf, r, enf);
    }
}

fn draw_phasor_spiral(fb: &mut PixelFb, pal: Palette, enf: &EnfState, phase: f32) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let grid = color_rgb(pal.grid);
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.42;
    // Concentric deadband rings: inner (-50mHz), nominal (0mHz), outer (+50mHz).
    fb.ring_aa(cx, cy, rad * 0.45, grid, 0.8, 0.0, 0.48, false);
    fb.ring_aa(cx, cy, rad * 0.72, primary, 1.3, 2.5, 0.72, true);
    fb.ring_aa(cx, cy, rad * 0.98, alert, 0.9, 2.0, 0.52, true);
    // Deviation spiral tracing the 48-sample ENF history around nominal ring.
    let mut pts = Vec::with_capacity(48);
    for (i, &df) in enf.history_mhz.iter().enumerate() {
        let frac = i as f32 / 47.0;
        let a = -FRAC_PI_2 + frac * TAU * 1.35 + phase * TAU * 0.15;
        let rr = rad * (0.72 + (df / 65.0).clamp(-0.26, 0.26));
        pts.push((cx + rr * a.cos(), cy + rr * a.sin()));
    }
    let col = if enf.dev_mhz.abs() > 28.0 {
        alert
    } else if enf.dev_mhz.abs() > 16.0 {
        warn
    } else {
        primary
    };
    stage25d::draw_conduit_pulse(fb, &pts, col, text, phase * 1.4, 4, 1.5);
    // Live synchroscope phase-angle phasor vector.
    let pa = -FRAC_PI_2 + (enf.dev_mhz * 0.055).clamp(-1.8, 1.8) + phase * 0.12;
    let tip = (cx + rad * 0.88 * pa.cos(), cy + rad * 0.88 * pa.sin());
    fb.line_aa((cx, cy), tip, text, 2.0, 4.5, 0.96, true);
    fb.dot_glow(tip.0, tip.1, col, 5.0, 14.0, 0.96, true);
    fb.dot_glow(cx, cy, primary, 5.5, 16.0, 0.95, true);
}

fn draw_enf_spectrum(fb: &mut PixelFb, pal: Palette, enf: &EnfState, phase: f32) {
    let pad = 42.0;
    let w = (fb.w as f32 - pad * 2.0).max(40.0);
    let h = (fb.h as f32 - pad * 2.0).max(40.0);
    let n = enf.history_mhz.len();
    let bw = w / n as f32;
    for (i, &df) in enf.history_mhz.iter().enumerate() {
        let norm = ((df + 40.0) / 80.0).clamp(0.04, 1.0);
        let col = heat_rgb(pal, (df.abs() / 40.0).clamp(0.0, 1.0));
        let bh = h * 0.72 * norm;
        fill_rect_f(
            fb,
            pad + i as f32 * bw + 1.0,
            pad + h - bh,
            (bw - 2.0).max(2.0),
            bh,
            col,
            0.72,
        );
    }
    // Harmonic THD bars along top band.
    let h_w = w / 5.0;
    for (i, &mag) in enf.harmonics.iter().enumerate() {
        let x = pad + i as f32 * h_w + 10.0;
        let bar = (h_w - 20.0) * mag;
        fill_rect_f(fb, x, 24.0, bar, 16.0, color_rgb(pal.secondary), 0.78);
        fb.dot_glow(
            x + bar,
            32.0,
            color_rgb(pal.text),
            2.5,
            7.0 + (phase * TAU).sin().abs() * 2.0,
            0.9,
            true,
        );
    }
}

fn draw_inertia_pendulum(fb: &mut PixelFb, pal: Palette, enf: &EnfState, phase: f32) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.22);
    let len = (fb.h as f32 * 0.62).max(80.0);
    let ang = (enf.dev_mhz / 50.0).clamp(-0.9, 0.9) * 0.85 + (phase * TAU).sin() * 0.04;
    stage25d::draw_arc_band(
        fb,
        (cx, cy),
        len * 0.88,
        len * 0.96,
        FRAC_PI_2 - 0.85,
        FRAC_PI_2 + 0.85,
        primary,
        0.45,
    );
    let bob = (cx + len * ang.sin(), cy + len * ang.cos());
    let col = if enf.dev_mhz.abs() > 28.0 {
        alert
    } else if enf.dev_mhz.abs() > 16.0 {
        warn
    } else {
        primary
    };
    fb.line_aa((cx, cy), bob, text, 2.2, 4.0, 0.92, true);
    stage25d::fill_hex_glass(fb, bob, 28.0, phase * TAU * 0.2, col, 0.35);
    stage25d::draw_hex_ring(fb, bob, 28.0, phase * TAU * 0.2, col, 1.6, 4.0, 0.96, true);
}

fn draw_rail(buf: &mut Buffer, r: Rect, enf: &EnfState) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " GOERTZEL ENF TELEMETRY", bold(TEAL));
    write(buf, row(r, 1), " [F] Switch 50/60Hz  [A/D] View", fg(MUTED));
    let lines = [
        format!(" NOMINAL  : {:.1} Hz", enf.nominal_hz),
        format!(" MEASURED : {:.4} Hz", enf.freq_hz),
        format!(" DELTA    : {:+.2} mHz", enf.dev_mhz),
        format!(
            " SOURCE   : {}",
            if enf.live_audio {
                "LIVE AUDIO"
            } else {
                "SYN MODEL"
            }
        ),
        " HARMONIC SPECTRUM:".into(),
        format!(
            "   1f ({:.0}Hz)  {:>5.1}%",
            enf.nominal_hz,
            enf.harmonics[0] * 100.0
        ),
        format!(
            "   2f ({:.0}Hz)  {:>5.1}%",
            enf.nominal_hz * 2.0,
            enf.harmonics[1] * 100.0
        ),
        format!(
            "   3f ({:.0}Hz)  {:>5.1}%",
            enf.nominal_hz * 3.0,
            enf.harmonics[2] * 100.0
        ),
        format!(
            "   5f ({:.0}Hz)  {:>5.1}%",
            enf.nominal_hz * 5.0,
            enf.harmonics[4] * 100.0
        ),
    ];
    for (i, line) in lines.iter().enumerate() {
        let y = 3 + i as u16;
        if y >= r.height {
            break;
        }
        write(
            buf,
            row(r, y),
            line,
            fg(if i == 2 && enf.dev_mhz.abs() > 25.0 {
                CORAL
            } else if i == 1 {
                MINT
            } else {
                AMBER
            }),
        );
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, enf: &EnfState) {
    write(
        buf,
        row(r, 0),
        &format!(
            " GRID HUM ENF (ASCII) {:.4} Hz ({:+.1} mHz)",
            enf.freq_hz, enf.dev_mhz
        ),
        bold(TEAL),
    );
    let pos = (((enf.dev_mhz + 50.0) / 100.0).clamp(0.0, 1.0) * 40.0) as usize;
    let mut bar = vec![b'-'; 41];
    bar[20] = b'|';
    bar[pos.min(40)] = b'#';
    let s = format!(" -50mHz [{}] +50mHz", String::from_utf8_lossy(&bar));
    write(buf, row(r, 2), &s, bold(MINT));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goertzel_resonator_peaks_sharply_at_60hz() {
        let sr = 4800.0f32;
        let samples: Vec<f32> = (0..480)
            .map(|i| (TAU * 60.0 * i as f32 / sr).sin())
            .collect();
        let m60 = goertzel_mag(&samples, sr, 60.0);
        let m50 = goertzel_mag(&samples, sr, 50.0);
        assert!(m60 > m50 * 8.0);
    }
}
