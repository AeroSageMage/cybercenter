//! Allocation-free 512-point radix-2 FFT, 64-band log spectrum, gravity
//! peak-hold ballistics, and spectral-flux beat envelope follower.
use crate::audio::N;
use std::{f32::consts::TAU, sync::OnceLock};

const BINS: usize = 64;
const HALF: usize = N / 2;
const FLUX_WINDOW: usize = 43;
const PEAK_HOLD_TICKS: u8 = 10;

struct Tables {
    hann: [f32; N],
    bitrev: [u16; N],
    twiddle: [(f32, f32); HALF],
    bands: [(usize, usize); BINS],
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| Tables {
        hann: build_hann(),
        bitrev: build_bitrev(),
        twiddle: build_twiddles(),
        bands: build_log_bands(),
    })
}

fn build_hann() -> [f32; N] {
    std::array::from_fn(|i| 0.5 * (1.0 - (TAU * i as f32 / (N - 1) as f32).cos()))
}

fn build_bitrev() -> [u16; N] {
    let bits = N.trailing_zeros();
    std::array::from_fn(|i| (i.reverse_bits() >> (usize::BITS - bits)) as u16)
}

fn build_twiddles() -> [(f32, f32); HALF] {
    std::array::from_fn(|k| {
        let angle = -TAU * k as f32 / N as f32;
        (angle.cos(), angle.sin())
    })
}

fn build_log_bands() -> [(usize, usize); BINS] {
    let min_bin = 1.0_f32;
    let max_bin = (HALF - 1) as f32;
    let ratio = (max_bin / min_bin).powf(1.0 / BINS as f32);
    std::array::from_fn(|b| {
        let lo = (min_bin * ratio.powi(b as i32)).floor() as usize;
        let hi = (min_bin * ratio.powi(b as i32 + 1)).ceil() as usize;
        let lo = lo.clamp(1, HALF - 1);
        let hi = hi.max(lo + 1).min(HALF);
        (lo, hi)
    })
}

#[derive(Clone, Debug)]
pub struct AudioSignals {
    pub active: bool,
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    pub rms: f32,
    pub peak: f32,
    pub beat_pulse: bool,
    pub beat_env: f32,
    pub spectrum: [f32; BINS],
    pub peak_hold: [f32; BINS],
}

impl Default for AudioSignals {
    fn default() -> Self {
        Self {
            active: false,
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            rms: 0.0,
            peak: 0.0,
            beat_pulse: false,
            beat_env: 0.0,
            spectrum: [0.0; BINS],
            peak_hold: [0.0; BINS],
        }
    }
}

pub struct DspScratch {
    re: [f32; N],
    im: [f32; N],
    mag: [f32; HALF],
    prev_spec: [f32; BINS],
    flux_ring: [f32; FLUX_WINDOW],
    flux_idx: usize,
    flux_filled: usize,
    peak_hold: [f32; BINS],
    peak_age: [u8; BINS],
    peak_vel: [f32; BINS],
    cooldown_s: f32,
    bass_env: f32,
    mid_env: f32,
    treble_env: f32,
    beat_env: f32,
}

impl Default for DspScratch {
    fn default() -> Self {
        Self {
            re: [0.0; N],
            im: [0.0; N],
            mag: [0.0; HALF],
            prev_spec: [0.0; BINS],
            flux_ring: [0.0; FLUX_WINDOW],
            flux_idx: 0,
            flux_filled: 0,
            peak_hold: [0.0; BINS],
            peak_age: [0; BINS],
            peak_vel: [0.0; BINS],
            cooldown_s: 0.0,
            bass_env: 0.0,
            mid_env: 0.0,
            treble_env: 0.0,
            beat_env: 0.0,
        }
    }
}

pub fn analyze(
    scratch: &mut DspScratch,
    samples: &[f32; N],
    active: bool,
    dt_ms: u32,
) -> AudioSignals {
    let dt = (dt_ms.max(1) as f32) * 0.001;
    if !active {
        return decay_idle(scratch, dt);
    }
    let (rms, peak) = meters(samples);
    run_fft(scratch, samples);
    let spectrum = pack_spectrum(&scratch.mag);
    update_peaks(scratch, &spectrum, dt);
    let (bass_raw, mid_raw, treble_raw) = band_energies(&scratch.mag);
    scratch.bass_env = envelope(scratch.bass_env, bass_raw, dt);
    scratch.mid_env = envelope(scratch.mid_env, mid_raw, dt);
    scratch.treble_env = envelope(scratch.treble_env, treble_raw, dt);
    let beat_pulse = detect_beat(scratch, &spectrum, dt);
    let beat_target = if beat_pulse { 1.0 } else { 0.0 };
    scratch.beat_env = envelope(scratch.beat_env, beat_target, dt);
    AudioSignals {
        active: true,
        bass: scratch.bass_env,
        mid: scratch.mid_env,
        treble: scratch.treble_env,
        rms,
        peak,
        beat_pulse,
        beat_env: scratch.beat_env,
        spectrum,
        peak_hold: scratch.peak_hold,
    }
}

fn decay_idle(scratch: &mut DspScratch, dt: f32) -> AudioSignals {
    let zeros = [0.0; BINS];
    update_peaks(scratch, &zeros, dt);
    scratch.bass_env = envelope(scratch.bass_env, 0.0, dt);
    scratch.mid_env = envelope(scratch.mid_env, 0.0, dt);
    scratch.treble_env = envelope(scratch.treble_env, 0.0, dt);
    scratch.beat_env = envelope(scratch.beat_env, 0.0, dt);
    scratch.cooldown_s = (scratch.cooldown_s - dt).max(0.0);
    AudioSignals {
        active: false,
        bass: scratch.bass_env,
        mid: scratch.mid_env,
        treble: scratch.treble_env,
        beat_env: scratch.beat_env,
        peak_hold: scratch.peak_hold,
        ..AudioSignals::default()
    }
}

fn meters(samples: &[f32; N]) -> (f32, f32) {
    let mut power = 0.0_f32;
    let mut peak = 0.0_f32;
    for &s in samples {
        power += s * s;
        peak = peak.max(s.abs());
    }
    ((power / N as f32).sqrt(), peak)
}

fn run_fft(scratch: &mut DspScratch, samples: &[f32; N]) {
    let t = tables();
    for (i, &sample) in samples.iter().enumerate() {
        let rev = usize::from(t.bitrev[i]);
        scratch.re[rev] = sample * t.hann[i];
        scratch.im[rev] = 0.0;
    }
    let mut size = 2;
    while size <= N {
        fft_stage(scratch, &t.twiddle, size);
        size <<= 1;
    }
    let norm = 4.0 / N as f32;
    for k in 0..HALF {
        scratch.mag[k] = scratch.re[k].hypot(scratch.im[k]) * norm;
    }
}

fn fft_stage(scratch: &mut DspScratch, twiddles: &[(f32, f32); HALF], size: usize) {
    let half = size >> 1;
    let step = N / size;
    let mut base = 0;
    while base < N {
        for j in 0..half {
            let (wr, wi) = twiddles[j * step];
            let a = base + j;
            let b = a + half;
            let tr = wr * scratch.re[b] - wi * scratch.im[b];
            let ti = wr * scratch.im[b] + wi * scratch.re[b];
            scratch.re[b] = scratch.re[a] - tr;
            scratch.im[b] = scratch.im[a] - ti;
            scratch.re[a] += tr;
            scratch.im[a] += ti;
        }
        base += size;
    }
}

fn pack_spectrum(mag: &[f32; HALF]) -> [f32; BINS] {
    let bands = &tables().bands;
    std::array::from_fn(|i| {
        let (lo, hi) = bands[i];
        let mut peak = 0.0_f32;
        for &v in &mag[lo..hi] {
            peak = peak.max(v);
        }
        db_norm(peak)
    })
}

fn db_norm(mag: f32) -> f32 {
    let db = 20.0 * mag.max(1e-4).log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

fn band_energies(mag: &[f32; HALF]) -> (f32, f32, f32) {
    (
        band_rms(&mag[1..=8]),
        band_rms(&mag[9..=64]),
        band_rms(&mag[65..HALF]),
    )
}

fn band_rms(slice: &[f32]) -> f32 {
    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f32;
    for &v in slice {
        peak = peak.max(v);
        sum_sq += v * v;
    }
    let rms = (sum_sq / slice.len().max(1) as f32).sqrt();
    (0.65 * db_norm(peak) + 0.35 * db_norm(rms * 2.5)).clamp(0.0, 1.0)
}

fn envelope(current: f32, target: f32, dt: f32) -> f32 {
    let tau = if target > current { 0.015 } else { 0.180 };
    let alpha = 1.0 - (-dt / tau).exp();
    (current + alpha * (target - current)).clamp(0.0, 1.0)
}

fn update_peaks(scratch: &mut DspScratch, spec: &[f32; BINS], dt: f32) {
    for (i, &val) in spec.iter().enumerate() {
        if val >= scratch.peak_hold[i] {
            scratch.peak_hold[i] = val;
            scratch.peak_age[i] = PEAK_HOLD_TICKS;
            scratch.peak_vel[i] = 0.0;
        } else if scratch.peak_age[i] > 0 {
            scratch.peak_age[i] -= 1;
        } else {
            scratch.peak_vel[i] += 1.8 * dt;
            scratch.peak_hold[i] = (scratch.peak_hold[i] - scratch.peak_vel[i] * dt).max(val);
        }
    }
}

fn detect_beat(scratch: &mut DspScratch, spec: &[f32; BINS], dt: f32) -> bool {
    let mut flux = 0.0_f32;
    for (i, &val) in spec.iter().enumerate() {
        flux += (val - scratch.prev_spec[i]).max(0.0);
        scratch.prev_spec[i] = val;
    }
    let (mean, std) = flux_stats(scratch);
    scratch.flux_ring[scratch.flux_idx] = flux;
    scratch.flux_idx = (scratch.flux_idx + 1) % FLUX_WINDOW;
    scratch.flux_filled = (scratch.flux_filled + 1).min(FLUX_WINDOW);
    scratch.cooldown_s = (scratch.cooldown_s - dt).max(0.0);
    let threshold = (mean + 1.6 * std).max(1.2);
    if scratch.cooldown_s <= 0.0 && flux > threshold {
        scratch.cooldown_s = 0.18;
        true
    } else {
        false
    }
}

fn flux_stats(scratch: &DspScratch) -> (f32, f32) {
    let n = scratch.flux_filled;
    if n == 0 {
        return (0.0, 0.0);
    }
    let mean = scratch.flux_ring[..n].iter().sum::<f32>() / n as f32;
    let var = scratch.flux_ring[..n]
        .iter()
        .map(|v| (v - mean).powi(2))
        .sum::<f32>()
        / n as f32;
    (mean, var.sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq_hz: f32, amp: f32) -> [f32; N] {
        std::array::from_fn(|i| amp * (TAU * freq_hz * i as f32 / 16_000.0).sin())
    }

    #[test]
    fn sine_tones_separate_into_bass_mid_and_treble() {
        let mut s_bass = DspScratch::default();
        let mut s_mid = DspScratch::default();
        let mut s_treble = DspScratch::default();
        let mut out_bass = AudioSignals::default();
        let mut out_mid = AudioSignals::default();
        let mut out_treble = AudioSignals::default();
        let w_bass = sine(174.0, 0.8);
        let w_mid = sine(1000.0, 0.8);
        let w_treble = sine(4000.0, 0.8);
        for _ in 0..8 {
            out_bass = analyze(&mut s_bass, &w_bass, true, 33);
            out_mid = analyze(&mut s_mid, &w_mid, true, 33);
            out_treble = analyze(&mut s_treble, &w_treble, true, 33);
        }
        assert!(out_bass.bass > out_bass.mid && out_bass.bass > out_bass.treble);
        assert!(out_mid.mid > out_mid.bass && out_mid.mid > out_mid.treble);
        assert!(out_treble.treble > out_treble.bass && out_treble.treble > out_treble.mid);
    }

    #[test]
    fn sudden_transient_triggers_beat_and_respects_refractory() {
        let mut scratch = DspScratch::default();
        let silence = [0.0; N];
        let hit = sine(120.0, 0.95);
        for _ in 0..10 {
            analyze(&mut scratch, &silence, true, 33);
        }
        let first = analyze(&mut scratch, &hit, true, 33);
        assert!(first.beat_pulse);
        let second = analyze(&mut scratch, &hit, true, 33);
        assert!(!second.beat_pulse);
    }

    #[test]
    fn peak_hold_decays_after_hold_window() {
        let mut scratch = DspScratch::default();
        let tone = sine(500.0, 0.9);
        let silence = [0.0; N];
        let initial = analyze(&mut scratch, &tone, true, 33);
        let max_before = initial.peak_hold.into_iter().fold(0.0_f32, f32::max);
        assert!(max_before > 0.5);
        let mut latest = initial;
        for _ in 0..30 {
            latest = analyze(&mut scratch, &silence, true, 33);
        }
        let max_after = latest.peak_hold.into_iter().fold(0.0_f32, f32::max);
        assert!(max_after < max_before);
    }
}
