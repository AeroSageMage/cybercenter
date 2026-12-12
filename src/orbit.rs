//! Osculating two-body orbit in an Earth-fixed frame at the observation instant.
//! TEME position and velocity are both rotated as inertial vectors into the same axes.
use crate::model::{Orbit, Point};
pub const EARTH_KM: f64 = 6371.0;
const MU: f64 = 398600.4418;
pub type Vec3 = [f64; 3];
pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn scale(a: Vec3, k: f64) -> Vec3 {
    a.map(|x| x * k)
}
pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}
pub fn norm(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}
pub fn direction(lat: f64, lon: f64) -> Vec3 {
    let (s, c) = lat.to_radians().sin_cos();
    let (y, x) = lon.to_radians().sin_cos();
    [x * c, y * c, s]
}
pub fn position(r: Vec3, v: Vec3, norad: u64, label: String) -> Point {
    let radius = norm(r);
    let h = cross(r, v);
    let axis = 1.0 / (2.0 / radius - dot(v, v) / MU);
    let orbit = Orbit {
        norad,
        normal: scale(h, 1.0 / norm(h)),
        eccentricity: add(scale(cross(v, h), 1.0 / MU), scale(r, -1.0 / radius)),
        semilatus_km: dot(h, h) / MU,
        period_min: std::f64::consts::TAU * (axis.powi(3) / MU).sqrt() / 60.0,
    };
    Point {
        lat: (r[2] / radius).clamp(-1.0, 1.0).asin().to_degrees(),
        lon: r[1].atan2(r[0]).to_degrees(),
        label,
        value: radius - EARTH_KM,
        orbit: Some(orbit.into()),
        ..Point::default()
    }
}
pub fn demo(index: usize, seed: u64, tick: u64) -> Point {
    let altitude = [421., 550., 830., 1360., 710., 2030.][index % 6];
    let radius = EARTH_KM + altitude;
    let inclination = [51.64_f64, 97.4, 74., 55., 34.2, 82.5][index % 6].to_radians();
    let node = (index as f64 * 83. + (seed % 360) as f64).to_radians() - tick as f64 * 0.00004;
    let phase = tick as f64 * 0.0018 + index as f64 * 1.37;
    let a = [node.cos(), node.sin(), 0.0];
    let b = [
        -node.sin() * inclination.cos(),
        node.cos() * inclination.cos(),
        inclination.sin(),
    ];
    let r = add(scale(a, phase.cos()), scale(b, phase.sin()));
    let v = add(scale(a, -phase.sin()), scale(b, phase.cos()));
    let name = ["KESTREL", "POLARIS", "RELAY", "VECTOR", "MERIDIAN", "ION"][index % 6];
    position(
        scale(r, radius),
        scale(v, (MU / radius).sqrt()),
        90000 + index as u64,
        format!("{name}-{:02}", index + 1),
    )
}
