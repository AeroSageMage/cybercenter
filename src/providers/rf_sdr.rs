//! RF FOUNDRY — Pure-Rust optional `rtl_tcp` (`CYBERCENTER_RTL_TCP=127.0.0.1:1234`)
//! 8-bit I/Q reader & deterministic multi-carrier wideband RF spectrum + I/Q constellation engine.

use std::{f32::consts::TAU, io::Read, net::TcpStream, time::Duration};

#[derive(Clone, Debug)]
pub struct RfCarrier {
    pub freq_mhz: f32,
    pub label: String,
    pub mod_kind: &'static str,
    pub snr_db: f32,
    pub bw_khz: f32,
    /// A monitored band (range) rather than a single station.
    pub band: bool,
}

#[derive(Clone, Debug)]
pub struct RfFoundrySnapshot {
    pub live: bool,
    pub center_mhz: f32,
    pub sample_rate_msps: f32,
    /// Historical PSD sweeps (oldest first), each a row of bins in `0.0..=1.0`.
    /// Demo / `rtl_tcp` rows have 64 bins; KiwiSDR rows have `kiwisdr::WF_BINS`.
    pub waterfall: Vec<Vec<f32>>,
    /// 96 `(I, Q)` normalized constellation samples in `-1.0..=1.0`.
    pub iq: Vec<(f32, f32)>,
    pub carriers: Vec<RfCarrier>,
    pub noise_floor_dbm: f32,
    /// Short source tag for the header badge.
    pub source: &'static str,
    /// Receiver / connection status line (empty for demo data).
    pub status: String,
    /// Waterfall edges in MHz when known (live sources).
    pub span_mhz: Option<(f32, f32)>,
    /// Signal level at the tuned frequency (KiwiSDR S-meter), dBm.
    pub smeter_dbm: Option<f32>,
    /// Whether demodulated audio is currently playing.
    pub audio: bool,
}

pub fn collect_live() -> RfFoundrySnapshot {
    // KiwiSDR data is streamed straight into the panel (see `kiwisdr`); this
    // periodic poll only serves the optional local `rtl_tcp` dongle.
    if super::kiwisdr::settings().source == super::kiwisdr::Source::RtlTcp
        && let Ok(addr) = std::env::var("CYBERCENTER_RTL_TCP")
        && let Some(snap) = read_rtl_tcp(&addr)
    {
        return snap;
    }
    demo_rf_foundry()
}

fn read_rtl_tcp(addr: &str) -> Option<RfFoundrySnapshot> {
    let parsed = addr.parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&parsed, Duration::from_millis(500)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(450)));
    let mut header = [0u8; 12];
    stream.read_exact(&mut header).ok()?;
    if &header[..4] != b"RTL0" {
        return None;
    }
    let mut raw = [0u8; 512];
    stream.read_exact(&mut raw).ok()?;
    Some(build_from_u8_iq(&raw, true))
}

/// Converts raw unsigned 8-bit I/Q pairs into a 64-bin DFT spectrum + constellation.
pub fn build_from_u8_iq(raw: &[u8], live: bool) -> RfFoundrySnapshot {
    let iq: Vec<(f32, f32)> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .take(96)
        .map(|c| {
            (
                (f32::from(c[0]) - 127.5) / 127.5,
                (f32::from(c[1]) - 127.5) / 127.5,
            )
        })
        .collect();
    let mut sweep = vec![0.0f32; 64];
    let n = iq.len().max(1);
    for (k, bin) in sweep.iter_mut().enumerate() {
        let mut re = 0.0f32;
        let mut im = 0.0f32;
        for (i, &(x, y)) in iq.iter().enumerate() {
            let a = -TAU * (k as f32) * (i as f32) / n as f32;
            let (s, c) = a.sin_cos();
            re += x * c - y * s;
            im += x * s + y * c;
        }
        *bin = ((re.hypot(im) / n as f32) * 3.2).clamp(0.02, 1.0);
    }
    let mut base = demo_rf_foundry();
    base.live = live;
    base.source = "rtl_tcp";
    base.iq = iq;
    base.waterfall = vec![sweep; 8];
    base
}

pub fn demo_rf_foundry() -> RfFoundrySnapshot {
    let mut waterfall = Vec::with_capacity(8);
    for row in 0..8usize {
        let mut bins = vec![0.0f32; 64];
        for (i, b) in bins.iter_mut().enumerate() {
            let x = i as f32;
            let floor = 0.08 + 0.03 * ((x * 0.7 + row as f32 * 1.3).sin().abs());
            let noaa = 0.88 * (-((x - 18.0) / 2.2).powi(2)).exp();
            let lora_pos = 34.0 + (row as f32 * 1.6) % 10.0;
            let lora = 0.68 * (-((x - lora_pos) / 1.4).powi(2)).exp();
            let adsb = 0.76 * (-((x - 51.0) / 1.8).powi(2)).exp();
            let fm = 0.44 * (-((x - 8.0) / 3.5).powi(2)).exp();
            *b = (floor + noaa + lora + adsb + fm).clamp(0.04, 1.0);
        }
        waterfall.push(bins);
    }
    let iq: Vec<(f32, f32)> = (0..96)
        .map(|i| {
            let sym = (i % 4) as f32 * std::f32::consts::FRAC_PI_2 + std::f32::consts::FRAC_PI_4;
            let r = 0.72 + 0.08 * ((i as f32 * 1.7).sin());
            let jit = 0.09 * ((i as f32 * 2.9).cos());
            (r * sym.cos() + jit, r * sym.sin() - jit * 0.7)
        })
        .collect();
    let carriers = vec![
        RfCarrier {
            freq_mhz: 137.100,
            label: "NOAA-19 APT WX".into(),
            mod_kind: "FM-APT",
            snr_db: 28.4,
            bw_khz: 34.0,
            band: false,
        },
        RfCarrier {
            freq_mhz: 137.912,
            label: "METEOR-M2 LRPT".into(),
            mod_kind: "QPSK",
            snr_db: 21.8,
            bw_khz: 72.0,
            band: false,
        },
        RfCarrier {
            freq_mhz: 433.920,
            label: "ISM LoRa SF9".into(),
            mod_kind: "CSS",
            snr_db: 17.5,
            bw_khz: 125.0,
            band: false,
        },
        RfCarrier {
            freq_mhz: 1090.00,
            label: "ADS-B Mode-S".into(),
            mod_kind: "PPM",
            snr_db: 31.2,
            bw_khz: 2000.0,
            band: false,
        },
        RfCarrier {
            freq_mhz: 162.550,
            label: "NOAA WX NWR".into(),
            mod_kind: "NFM",
            snr_db: 36.0,
            bw_khz: 16.0,
            band: false,
        },
        RfCarrier {
            freq_mhz: 145.800,
            label: "ISS APRS Digip".into(),
            mod_kind: "AFSK",
            snr_db: 14.2,
            bw_khz: 12.5,
            band: false,
        },
    ];
    RfFoundrySnapshot {
        live: false,
        center_mhz: 137.500,
        sample_rate_msps: 2.4,
        waterfall,
        iq,
        carriers,
        noise_floor_dbm: -108.4,
        source: "SYN",
        status: String::new(),
        span_mhz: None,
        smeter_dbm: None,
        audio: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_raw_u8_iq_to_normalized_psd() {
        let raw: Vec<u8> = (0..256).map(|i| ((i * 7) % 255) as u8).collect();
        let snap = build_from_u8_iq(&raw, true);
        assert_eq!(snap.waterfall.len(), 8);
        assert!(snap.iq.len() >= 64);
    }
}
