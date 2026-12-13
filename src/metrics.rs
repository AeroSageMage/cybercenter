//! Host metrics from Linux procfs/sysfs, macOS Mach or Windows Win32, and lunar phase helpers.
//!
//! Moon phase and illumination formulas are based on SunCalc by Volodymyr
//! Agafonkin, licensed under BSD-2-Clause; see the full notice in NOTICE:
//! https://github.com/mourner/suncalc. They are based on Jean Meeus,
//! *Astronomical Algorithms*, chapter 48.

use crate::model::{Point, Snapshot};
pub(crate) mod demo;
pub mod gpu;
mod host;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "windows"))]
mod macos;
mod tasks;
mod types;
mod windows;
pub use gpu::{GpuInfo, GpuSample};
pub use host::*;

/// Return a longitude in the conventional half-open interval [-180, 180).
pub fn wrap_longitude(longitude: f64) -> f64 {
    if !longitude.is_finite() {
        return 0.0;
    }
    (longitude + 180.0).rem_euclid(360.0) - 180.0
}

#[derive(Clone, Copy)]
struct Equatorial {
    ra: f64,
    dec: f64,
    distance: f64,
}

fn solar_coords(days: f64) -> Equatorial {
    let rad = std::f64::consts::PI / 180.0;
    let anomaly = rad * (357.5291 + 0.98560028 * days);
    let longitude =
        anomaly + rad * (1.9148 * anomaly.sin() + 0.0200 * (2.0 * anomaly).sin() + 282.9372);
    equatorial(longitude, 0.0, 149_598_000.0)
}

fn lunar_coords(days: f64) -> Equatorial {
    let rad = std::f64::consts::PI / 180.0;
    let longitude = rad * (218.316 + 13.176396 * days);
    let anomaly = rad * (134.963 + 13.064993 * days);
    let argument = rad * (93.272 + 13.229350 * days);
    let ecliptic_lon = longitude + rad * 6.289 * anomaly.sin();
    let ecliptic_lat = rad * 5.128 * argument.sin();
    let distance = 385_001.0 - 20_905.0 * anomaly.cos();
    equatorial(ecliptic_lon, ecliptic_lat, distance)
}

fn equatorial(longitude: f64, latitude: f64, distance: f64) -> Equatorial {
    let obliquity = std::f64::consts::PI / 180.0 * 23.4397;
    let ra = (longitude.sin() * obliquity.cos() - latitude.tan() * obliquity.sin())
        .atan2(longitude.cos());
    let dec = (latitude.sin() * obliquity.cos()
        + latitude.cos() * obliquity.sin() * longitude.sin())
    .asin();
    Equatorial { ra, dec, distance }
}

fn illumination(unix_seconds: u64) -> (f64, f64) {
    let days = (unix_seconds as f64 - 946_728_000.0) / 86_400.0;
    let sun = solar_coords(days);
    let moon = lunar_coords(days);
    let elongation = (sun.dec.sin() * moon.dec.sin()
        + sun.dec.cos() * moon.dec.cos() * (sun.ra - moon.ra).cos())
    .clamp(-1.0, 1.0)
    .acos();
    let incidence =
        (sun.distance * elongation.sin()).atan2(moon.distance - sun.distance * elongation.cos());
    let angle = (sun.dec.cos() * (sun.ra - moon.ra).sin()).atan2(
        sun.dec.sin() * moon.dec.cos() - sun.dec.cos() * moon.dec.sin() * (sun.ra - moon.ra).cos(),
    );
    let waxing = angle < 0.0;
    let phase = (0.5 + 0.5 * incidence * if waxing { -1.0 } else { 1.0 } / std::f64::consts::PI)
        .rem_euclid(1.0);
    ((1.0 + incidence.cos()) / 2.0, phase)
}

/// Build a moon phase snapshot. `values[0]` is phase (0=new, .5=full), and
/// `values[1]` is illuminated fraction. Time is interpreted as Unix seconds.
pub fn moon(unix_seconds: u64) -> Snapshot {
    let (illumination, phase) = illumination(unix_seconds);
    let label = if phase < 0.0625 || phase > 0.9375 {
        "New moon"
    } else if (phase - 0.5).abs() < 0.0625 {
        "Full moon"
    } else if phase < 0.5 {
        "Waxing moon"
    } else {
        "Waning moon"
    };
    Snapshot {
        id: "moon".into(),
        source: "suncalc-lunar-phase".into(),
        observed: unix_seconds,
        fetched: unix_seconds,
        lines: vec![format!("{label}: {:.1}% illuminated", illumination * 100.0)],
        points: vec![Point {
            lat: 0.0,
            lon: 0.0,
            label: label.into(),
            value: illumination,
            ..Point::default()
        }],
        values: vec![phase, illumination],
        ..Snapshot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lunar_phase_matches_independently_published_2024_conjunctions() {
        // USNO dates: new moon 2024-04-08 18:21 UTC; full moon 2024-04-23 23:49 UTC.
        let new = moon(1_712_600_460);
        let full = moon(1_713_916_140);
        assert!(
            new.values[0] < 0.02 || new.values[0] > 0.98,
            "phase {} fraction {}",
            new.values[0],
            new.values[1]
        );
        assert!(new.values[1] < 0.01);
        assert!(
            (full.values[0] - 0.5).abs() < 0.02,
            "phase {} fraction {}",
            full.values[0],
            full.values[1]
        );
        assert!(full.values[1] > 0.99);
    }

    #[test]
    fn longitude_wraps_across_map_seam() {
        assert_eq!(wrap_longitude(181.0), -179.0);
        assert_eq!(wrap_longitude(-181.0), 179.0);
        assert_eq!(wrap_longitude(540.0), -180.0);
    }
}
