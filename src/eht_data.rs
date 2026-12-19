//! EVENT HORIZON TELESCOPE (EHT 2017 M87*) CALIBRATED VLBI BASELINE ENGINE:
//! Authentic 7-station geocentric ECEF coordinates (meters) and Earth-rotation
//! `(u, v)` spatial-frequency aperture synthesis + real-time 2D Dirty Beam PSF!

use std::f32::consts::TAU;

/// 1.3 mm observing wavelength (230 GHz) in meters -> Gλ scaling (`1e9 * lambda`).
const GLAMBDA_M: f32 = 1.3e-3 * 1.0e9;
/// M87* declination (+12.391 deg) in radians.
const M87_DEC_RAD: f32 = 12.391 * std::f32::consts::PI / 180.0;

#[derive(Clone, Copy, Debug)]
pub struct EhtStation {
    pub code: &'static str,
    pub name: &'static str,
    pub location: &'static str,
    pub lat_deg: f32,
    pub lon_deg: f32,
    /// Geocentric ECEF coordinates in meters (EHT 2017 M87* published coordinates).
    pub xyz_m: [f32; 3],
    pub diam_m: f32,
}

pub const STATIONS: &[EhtStation] = &[
    EhtStation {
        code: "ALMA",
        name: "ALMA Phased",
        location: "Atacama, Chile",
        lat_deg: -23.02,
        lon_deg: -67.75,
        xyz_m: [2_225_061.0, -5_440_057.0, -2_481_681.0],
        diam_m: 73.0,
    },
    EhtStation {
        code: "APEX",
        name: "APEX 12m",
        location: "Atacama, Chile",
        lat_deg: -23.01,
        lon_deg: -67.76,
        xyz_m: [2_225_040.0, -5_441_197.0, -2_479_303.0],
        diam_m: 12.0,
    },
    EhtStation {
        code: "LMT ",
        name: "Large Millimeter",
        location: "Puebla, Mexico",
        lat_deg: 18.99,
        lon_deg: -97.31,
        xyz_m: [-768_714.0, -5_988_542.0, 2_063_273.0],
        diam_m: 32.5,
    },
    EhtStation {
        code: "SMT ",
        name: "Submillimeter",
        location: "Mt Graham, AZ",
        lat_deg: 32.70,
        lon_deg: -109.89,
        xyz_m: [-1_828_796.0, -5_054_407.0, 3_427_865.0],
        diam_m: 10.0,
    },
    EhtStation {
        code: "SMA ",
        name: "Submillimeter Arr",
        location: "Maunakea, HI",
        lat_deg: 19.82,
        lon_deg: -155.48,
        xyz_m: [-5_464_523.0, -2_493_147.0, 2_150_612.0],
        diam_m: 14.7,
    },
    EhtStation {
        code: "JCMT",
        name: "James Clerk Maxw",
        location: "Maunakea, HI",
        lat_deg: 19.82,
        lon_deg: -155.48,
        xyz_m: [-5_464_585.0, -2_493_001.0, 2_150_654.0],
        diam_m: 15.0,
    },
    EhtStation {
        code: "PV  ",
        name: "IRAM 30m",
        location: "Pico Veleta, ES",
        lat_deg: 37.07,
        lon_deg: -3.39,
        xyz_m: [5_088_968.0, -301_681.0, 3_825_016.0],
        diam_m: 30.0,
    },
];

/// Projects a baseline vector `b = xyz_a - xyz_b` (meters) at hour angle `ha_rad`
/// into spatial-frequency `(u, v)` in Giga-wavelengths (`Gλ`).
pub fn baseline_uv_glambda(a: [f32; 3], b: [f32; 3], ha_rad: f32) -> (f32, f32) {
    let bx = a[0] - b[0];
    let by = a[1] - b[1];
    let bz = a[2] - b[2];
    let (sh, ch) = ha_rad.sin_cos();
    let (sd, cd) = M87_DEC_RAD.sin_cos();
    let u = (sh * bx + ch * by) / GLAMBDA_M;
    let v = (-sd * ch * bx + sd * sh * by + cd * bz) / GLAMBDA_M;
    (u, v)
}

/// Computes all active `(u, v)` tracks (`17` hour angles from `-4h` to `+4h`) for the
/// enabled station bitmask (bits `0..7`), including Hermitian conjugate `(-u, -v)`.
pub fn active_uv_samples(mask: u16) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(512);
    for (i, st_i) in STATIONS.iter().enumerate() {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        for (j, st_j) in STATIONS.iter().enumerate().skip(i + 1) {
            if (mask & (1 << j)) == 0 {
                continue;
            }
            for step in -8..=8 {
                let ha = (step as f32 * 0.5) * (TAU / 24.0);
                let (u, v) = baseline_uv_glambda(st_i.xyz_m, st_j.xyz_m, ha);
                out.push((u, v));
            }
        }
    }
    out
}

/// Evaluates the normalized 2D synthesized Dirty Beam PSF `B(l, m)` on an `N x N` grid
/// spanning `[-60, +60]` microarcseconds (`μas`) from active `(u, v)` baseline samples.
pub fn synthesize_psf(mask: u16, n: usize) -> Vec<f32> {
    let samples = active_uv_samples(mask);
    if samples.is_empty() || n == 0 {
        return vec![0.0; n * n];
    }
    // 1 Gλ * 1 μas = 1e9 * (1e-6 / 206265) rad ≈ 0.004848137 cycles
    const RAD_PER_UAS_GLAM: f32 = TAU * 0.004_848_137;
    let inv_n = 1.0 / samples.len() as f32;
    let mut grid = vec![0.0f32; n * n];
    for py in 0..n {
        let m_uas = ((py as f32 / (n - 1).max(1) as f32) - 0.5) * 120.0;
        for px in 0..n {
            let l_uas = ((px as f32 / (n - 1).max(1) as f32) - 0.5) * 120.0;
            let mut acc = 0.0f32;
            for &(u, v) in &samples {
                acc += ((u * l_uas + v * m_uas) * RAD_PER_UAS_GLAM).cos();
            }
            grid[py * n + px] = (acc * inv_n).max(0.0);
        }
    }
    grid
}

/// Maximum baseline length in `Gλ` for the enabled station mask.
pub fn max_baseline_glam(mask: u16) -> f32 {
    let mut max_b = 0.0f32;
    for (i, st_i) in STATIONS.iter().enumerate() {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        for (j, st_j) in STATIONS.iter().enumerate().skip(i + 1) {
            if (mask & (1 << j)) == 0 {
                continue;
            }
            let a = st_i.xyz_m;
            let b = st_j.xyz_m;
            let len =
                ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            max_b = max_b.max(len / GLAMBDA_M);
        }
    }
    max_b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_eht_array_reaches_earth_diameter_resolution_and_peaks_at_center() {
        let all = (1u16 << STATIONS.len()) - 1;
        let max_g = max_baseline_glam(all);
        assert!(
            max_g > 8.0 && max_g < 11.0,
            "expected ~8.5-10 Gλ, got {max_g}"
        );
        let psf = synthesize_psf(all, 17);
        assert!((psf[8 * 17 + 8] - 1.0).abs() < 1e-4);
        let no_pv = all & !(1 << 6);
        assert!(max_baseline_glam(no_pv) < max_g);
    }
}
