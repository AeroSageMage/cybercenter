//! Solar ephemeris, UTC day/night terminator, geomagnetic aurora ovals,
//! and spherical-Earth observer ENU look angles for satellite pass radar.
use crate::{
    model::Point,
    orbit::{EARTH_KM, Vec3, add, cross, direction, dot, norm, scale},
};
use std::f64::consts::{FRAC_PI_2, TAU};

const RAD: f64 = std::f64::consts::PI / 180.0;
const OBLIQUITY: f64 = 23.4397 * RAD;
pub const MAG_NORTH: (f64, f64) = (80.65, -72.68);
pub const MAG_SOUTH: (f64, f64) = (-80.65, 107.32);

pub fn gmst_rad(utc: u64) -> f64 {
    let jd = utc as f64 / 86_400.0 + 2_440_587.5;
    let t = (jd - 2_451_545.0) / 36_525.0;
    let deg = 280.460_618_37 + 360.985_647_366_29 * (jd - 2_451_545.0) + 0.000_387_933 * t * t
        - t * t * t / 38_710_000.0;
    deg.rem_euclid(360.0).to_radians()
}

pub fn subsolar(utc: u64) -> (f64, f64) {
    let d = utc as f64 / 86_400.0 - 10_957.5;
    let m = (357.5291 + 0.985_600_28 * d).to_radians();
    let c = (1.9148 * m.sin() + 0.02 * (2.0 * m).sin() + 0.0003 * (3.0 * m).sin()).to_radians();
    let lambda = m + c + 102.9372_f64.to_radians() + std::f64::consts::PI;
    let ra = (lambda.sin() * OBLIQUITY.cos()).atan2(lambda.cos());
    let dec = (OBLIQUITY.sin() * lambda.sin()).asin();
    let lon = (ra - gmst_rad(utc)).to_degrees();
    (dec.to_degrees(), wrap_lon(lon))
}

pub fn subsolar_vec(utc: u64) -> Vec3 {
    let (lat, lon) = subsolar(utc);
    direction(lat, lon)
}

pub fn is_night(lat_deg: f64, lon_deg: f64, sun: Vec3) -> bool {
    dot(direction(lat_deg, lon_deg), sun) < -0.015
}

pub fn solar_elevation_deg(utc: u64, lat_deg: f64, lon_deg: f64) -> f64 {
    dot(direction(lat_deg, lon_deg), subsolar_vec(utc))
        .clamp(-1.0, 1.0)
        .asin()
        .to_degrees()
}

pub fn mag_small_circle(pole_deg: (f64, f64), mag_lat_deg: f64, steps: usize) -> Vec<(f64, f64)> {
    let pole = direction(pole_deg.0, pole_deg.1);
    let colat = (90.0 - mag_lat_deg.abs().clamp(0.0, 90.0)).to_radians();
    let (u, v) = ortho_basis(pole);
    let (s, c) = colat.sin_cos();
    let n = steps.max(12);
    (0..=n)
        .map(|i| {
            let a = TAU * i as f64 / n as f64;
            let ring = add(scale(u, a.cos()), scale(v, a.sin()));
            vec_to_latlon(add(scale(pole, c), scale(ring, s)))
        })
        .collect()
}

pub fn terminator_points(utc: u64, steps: usize) -> Vec<(f64, f64)> {
    let sun = subsolar_vec(utc);
    let basis = ortho_basis(sun);
    let n = steps.max(12);
    (0..=n)
        .map(|i| {
            let a = TAU * i as f64 / n as f64;
            let p = add(scale(basis.0, a.cos()), scale(basis.1, a.sin()));
            vec_to_latlon(p)
        })
        .collect()
}

pub fn aurora_ovals(kp: f64, utc: u64, steps: usize) -> [Vec<(f64, f64)>; 2] {
    let sun = subsolar_vec(utc);
    let anti_sun = scale(sun, -1.0);
    let colat = (23.0 + 1.8 * kp.clamp(0.0, 9.0))
        .clamp(15.0, 42.0)
        .to_radians();
    let shift = 3.5_f64.to_radians();
    [
        oval_ring(MAG_NORTH, anti_sun, colat, shift, steps),
        oval_ring(MAG_SOUTH, anti_sun, colat, shift, steps),
    ]
}

fn oval_ring(
    pole_deg: (f64, f64),
    anti_sun: Vec3,
    colat: f64,
    shift: f64,
    steps: usize,
) -> Vec<(f64, f64)> {
    let pole = direction(pole_deg.0, pole_deg.1);
    let tangent = add(anti_sun, scale(pole, -dot(anti_sun, pole)));
    let tangent_len = norm(tangent);
    let center = if tangent_len > 1e-6 {
        let dir = scale(tangent, 1.0 / tangent_len);
        unit(add(scale(pole, shift.cos()), scale(dir, shift.sin())))
    } else {
        pole
    };
    let (u, v) = ortho_basis(center);
    let (s, c) = colat.sin_cos();
    let n = steps.max(12);
    (0..=n)
        .map(|i| {
            let a = TAU * i as f64 / n as f64;
            let ring = add(scale(u, a.cos()), scale(v, a.sin()));
            vec_to_latlon(add(scale(center, c), scale(ring, s)))
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub struct LookAngle {
    pub az_deg: f64,
    pub el_deg: f64,
    pub range_km: f64,
}

pub fn point_altitude_km(p: &Point) -> f64 {
    p.aircraft
        .as_deref()
        .and_then(|a| a.altitude_m)
        .map(|m| m / 1000.0)
        .unwrap_or(p.value)
}

pub fn look_angle(
    obs_lat: f64,
    obs_lon: f64,
    sat_lat: f64,
    sat_lon: f64,
    alt_km: f64,
) -> LookAngle {
    let obs = scale(direction(obs_lat, obs_lon), EARTH_KM);
    let sat = scale(direction(sat_lat, sat_lon), EARTH_KM + alt_km.max(0.0));
    let delta = add(sat, scale(obs, -1.0));
    let range_km = norm(delta).max(1e-6);
    let up = direction(obs_lat, obs_lon);
    let east = direction(0.0, obs_lon + 90.0);
    let north = cross(up, east);
    let e = dot(delta, east);
    let n = dot(delta, north);
    let u = dot(delta, up);
    let az_deg = e.atan2(n).to_degrees().rem_euclid(360.0);
    let el_deg = (u / range_km).clamp(-1.0, 1.0).asin().to_degrees();
    LookAngle {
        az_deg,
        el_deg,
        range_km,
    }
}

fn lunar_equatorial(unix_seconds: u64) -> (f64, f64) {
    let days = (unix_seconds as f64 - 946_728_000.0) / 86_400.0;
    let longitude = (218.316 + 13.176_396 * days) * RAD;
    let anomaly = (134.963 + 13.064_993 * days) * RAD;
    let argument = (93.272 + 13.229_350 * days) * RAD;
    let ecliptic_lon = longitude + 6.289 * RAD * anomaly.sin();
    let ecliptic_lat = 5.128 * RAD * argument.sin();
    let ra = (ecliptic_lon.sin() * OBLIQUITY.cos() - ecliptic_lat.tan() * OBLIQUITY.sin())
        .atan2(ecliptic_lon.cos());
    let dec = (ecliptic_lat.sin() * OBLIQUITY.cos()
        + ecliptic_lat.cos() * OBLIQUITY.sin() * ecliptic_lon.sin())
    .asin();
    (ra, dec)
}

/// Geocentric lunar horizontal coordinates for an observer, using the Meeus
/// low-precision lunar RA/Dec series and GMST. Azimuth is clockwise from north.
pub fn lunar_look_angles(unix_seconds: u64, obs_lat: f64, obs_lon: f64) -> (f64, f64) {
    let (ra, dec) = lunar_equatorial(unix_seconds);
    let moon_lon = (ra - gmst_rad(unix_seconds)).to_degrees();
    let moon = direction(dec.to_degrees(), moon_lon);
    let up = direction(obs_lat, obs_lon);
    let east = direction(0.0, obs_lon + 90.0);
    let north = cross(up, east);
    let altitude = dot(moon, up).clamp(-1.0, 1.0).asin().to_degrees();
    let azimuth = dot(moon, east)
        .atan2(dot(moon, north))
        .to_degrees()
        .rem_euclid(360.0);
    (altitude, azimuth)
}

#[derive(Clone, Debug)]
pub struct PassSummary {
    pub index: usize,
    pub label: String,
    pub norad: u64,
    pub az_deg: f64,
    pub el_deg: f64,
    pub range_km: f64,
    pub visible: bool,
}

pub fn summarize_passes(points: &[Point], obs_lat: f64, obs_lon: f64) -> Vec<PassSummary> {
    let mut list: Vec<_> = points
        .iter()
        .enumerate()
        .map(|(index, p)| {
            let look = look_angle(obs_lat, obs_lon, p.lat, p.lon, point_altitude_km(p));
            PassSummary {
                index,
                label: p.label.clone(),
                norad: p.orbit.as_deref().map_or(0, |o| o.norad),
                az_deg: look.az_deg,
                el_deg: look.el_deg,
                range_km: look.range_km,
                visible: look.el_deg >= 0.0,
            }
        })
        .collect();
    list.sort_by(|a, b| b.el_deg.total_cmp(&a.el_deg));
    list
}

fn ortho_basis(axis: Vec3) -> (Vec3, Vec3) {
    let ref_v = if axis[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = unit(cross(axis, ref_v));
    let v = unit(cross(axis, u));
    (u, v)
}

fn unit(v: Vec3) -> Vec3 {
    let len = norm(v).max(1e-9);
    scale(v, 1.0 / len)
}

fn vec_to_latlon(v: Vec3) -> (f64, f64) {
    let u = unit(v);
    let lat = u[2].clamp(-1.0, 1.0).asin().to_degrees();
    let lon = wrap_lon(u[1].atan2(u[0]).to_degrees());
    (
        lat.clamp(-FRAC_PI_2.to_degrees(), FRAC_PI_2.to_degrees()),
        lon,
    )
}

pub fn wrap_lon(lon: f64) -> f64 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vernal_equinox_subsolar_latitude_is_near_equator() {
        // 2024-03-20T03:06:00Z
        let (lat, lon) = subsolar(1_710_903_960);
        assert!(lat.abs() < 0.5, "got lat {lat}");
        assert!((-180.0..=180.0).contains(&lon));
    }

    #[test]
    fn overhead_and_antipodal_look_angles_match_geometry() {
        let overhead = look_angle(37.77, -122.42, 37.77, -122.42, 420.0);
        assert!(overhead.el_deg > 89.5);
        assert!((overhead.range_km - 420.0).abs() < 1.0);
        let below = look_angle(37.77, -122.42, -37.77, 57.58, 420.0);
        assert!(below.el_deg < -80.0);
    }

    #[test]
    fn higher_kp_expands_aurora_oval_equatorward() {
        let quiet = aurora_ovals(1.0, 1_710_903_960, 48);
        let storm = aurora_ovals(7.0, 1_710_903_960, 48);
        let min_quiet = quiet[0].iter().map(|p| p.0).fold(90.0_f64, f64::min);
        let min_storm = storm[0].iter().map(|p| p.0).fold(90.0_f64, f64::min);
        assert!(min_storm < min_quiet - 5.0);
    }

    #[test]
    fn terminator_points_stay_orthogonal_to_subsolar_vector() {
        let utc = 1_791_072_000;
        let sun = subsolar_vec(utc);
        for (lat, lon) in terminator_points(utc, 36) {
            assert!(dot(direction(lat, lon), sun).abs() < 1e-6);
        }
    }

    #[test]
    fn lunar_look_angles_match_equatorial_horizontal_transform() {
        let utc = 1_791_072_000;
        for (obs_lat, obs_lon) in [(39.74, -104.99), (0.0, 0.0), (-33.86, 151.21)] {
            let (alt, az) = lunar_look_angles(utc, obs_lat, obs_lon);
            let (ra, dec) = lunar_equatorial(utc);
            let lat = obs_lat.to_radians();
            let hour = gmst_rad(utc) + obs_lon.to_radians() - ra;
            let expected_alt = (dec.sin() * lat.sin() + dec.cos() * lat.cos() * hour.cos())
                .clamp(-1.0, 1.0)
                .asin()
                .to_degrees();
            let expected_az = (hour
                .sin()
                .atan2(hour.cos() * lat.sin() - dec.tan() * lat.cos())
                + std::f64::consts::PI)
                .to_degrees()
                .rem_euclid(360.0);
            let az_diff = (az - expected_az + 180.0).rem_euclid(360.0) - 180.0;
            assert!(
                (alt - expected_alt).abs() < 1e-8,
                "alt {alt} expected {expected_alt}"
            );
            assert!(az_diff.abs() < 1e-8, "az {az} expected {expected_az}");
            assert!((-90.0..=90.0).contains(&alt));
            assert!((0.0..360.0).contains(&az));
        }
    }

    #[test]
    fn aircraft_altitude_is_not_misread_as_speed_value() {
        let point = Point {
            lat: 40.0,
            lon: -105.0,
            value: 246.0,
            aircraft: Some(
                crate::model::Aircraft {
                    icao: "abc123".into(),
                    country: "United States".into(),
                    altitude_m: Some(10_500.0),
                    heading: Some(90.0),
                    speed_ms: Some(246.0),
                    on_ground: Some(false),
                    ..crate::model::Aircraft::default()
                }
                .into(),
            ),
            ..Point::default()
        };
        assert_eq!(point_altitude_km(&point), 10.5);
    }

    #[test]
    fn mag_small_circle_holds_constant_magnetic_latitude_for_both_poles() {
        let cases = [
            (MAG_NORTH, 60.0),
            (MAG_NORTH, 70.0),
            (MAG_SOUTH, 60.0),
            (MAG_SOUTH, -60.0),
        ];
        for (pole, mag_lat) in cases {
            let ring = mag_small_circle(pole, mag_lat, 48);
            assert_eq!(ring.len(), 49);
            let pole_vec = direction(pole.0, pole.1);
            let expected = mag_lat.abs().to_radians().sin();
            for &(lat, lon) in &ring {
                assert!((dot(direction(lat, lon), pole_vec) - expected).abs() < 1e-9);
            }
            assert!((ring[0].0 - ring[48].0).abs() < 1e-9);
        }
        assert_eq!(mag_small_circle(MAG_NORTH, 60.0, 2).len(), 13);
    }

    #[test]
    fn solar_elevation_matches_zenith_nadir_and_terminator() {
        let utc = 1_710_903_960; // 2024-03-20T03:06:00Z vernal equinox
        let (sub_lat, sub_lon) = subsolar(utc);
        assert!((solar_elevation_deg(utc, sub_lat, sub_lon) - 90.0).abs() < 1e-6);
        let anti_lon = wrap_lon(sub_lon + 180.0);
        assert!((solar_elevation_deg(utc, -sub_lat, anti_lon) + 90.0).abs() < 1e-6);
        for (lat, lon) in terminator_points(utc, 36) {
            assert!(solar_elevation_deg(utc, lat, lon).abs() < 1e-4);
        }
        assert!(solar_elevation_deg(utc, 90.0, 0.0).abs() < 0.5);
    }
}
