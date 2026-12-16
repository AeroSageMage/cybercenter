//! Storm tour scheduler, forecast track math, and telemetry formatters.
use super::RadarCtrl;
use crate::{
    holo::color_rgb,
    model::{Cyclone, RadarReport},
    palette::Palette,
};
use ratatui::style::Color;

/// Automatic tour dwell per cyclone (~5.0s at 30 FPS).
pub(crate) const STORM_DWELL: u64 = 150;
/// Smoothstep camera slew duration between consecutive storms (~0.93s).
pub(crate) const SLEW_TICKS: u64 = 28;

#[derive(Clone, Copy)]
pub(crate) struct Focus {
    pub has_cyclone: bool,
    pub idx: usize,
    pub total: usize,
    pub cam_lat: f64,
    pub cam_lon: f64,
    pub slew: f32,
    pub locked: bool,
    pub lock_key: u64,
}

impl Focus {
    pub(crate) fn cyclone<'a>(&self, report: Option<&'a RadarReport>) -> Option<&'a Cyclone> {
        if !self.has_cyclone {
            return None;
        }
        report?.cyclones.get(self.idx)
    }
}

pub(crate) fn wrap_lon(deg: f64) -> f64 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

/// Stable identity hash for permanent storm tracking across live feed refreshes.
pub(crate) fn storm_identity(c: &Cyclone) -> Option<u64> {
    let src = if !c.id.is_empty() {
        c.id.as_bytes()
    } else if !c.name.is_empty() {
        c.name.as_bytes()
    } else {
        return None;
    };
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in src {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Some(h)
}

pub(crate) fn storm_key(c: &Cyclone) -> u64 {
    storm_identity(c).unwrap_or(0xcbf2_9ce4_8422_2325)
        ^ ((c.lat * 100.0).round() as i64 as u64).rotate_left(17)
        ^ u64::from(c.saffir_level)
}

pub(crate) fn select_focus(
    report: Option<&RadarReport>,
    ctrl: RadarCtrl,
    tick: u64,
    observer: (&str, f64, f64),
) -> Focus {
    let cyclones = report.map_or(&[][..], |r| r.cyclones.as_slice());
    let total = cyclones.len();
    if total == 0 {
        return Focus {
            has_cyclone: false,
            idx: 0,
            total: 0,
            cam_lat: observer.1,
            cam_lon: observer.2,
            slew: 1.0,
            locked: ctrl.locked,
            lock_key: 0,
        };
    }
    let idx = ctrl.resolved_index(cyclones, tick);
    let target = &cyclones[idx];
    let (cam_lat, cam_lon, slew) = compute_slew(cyclones, idx, tick, ctrl.locked);
    Focus {
        has_cyclone: true,
        idx,
        total,
        cam_lat,
        cam_lon,
        slew,
        locked: ctrl.locked,
        lock_key: storm_key(target),
    }
}

fn compute_slew(cyclones: &[Cyclone], idx: usize, tick: u64, locked: bool) -> (f64, f64, f32) {
    let target = &cyclones[idx];
    let elapsed = tick % STORM_DWELL;
    if locked || cyclones.len() < 2 || tick < STORM_DWELL || elapsed >= SLEW_TICKS {
        return (target.lat, target.lon, 1.0);
    }
    let prev = &cyclones[(idx + cyclones.len() - 1) % cyclones.len()];
    let u = elapsed as f64 / SLEW_TICKS as f64;
    let t = u * u * (3.0 - 2.0 * u);
    let dlat = target.lat - prev.lat;
    let dlon = wrap_lon(target.lon - prev.lon);
    let dist = dlat.hypot(dlon);
    let scale = if dist > 14.0 { 3.5 / dist } else { 1.0 };
    let lat = (target.lat - dlat * scale * (1.0 - t)).clamp(-80.0, 80.0);
    let lon = wrap_lon(target.lon - dlon * scale * (1.0 - t));
    (lat, lon, t as f32)
}

/// Resolves storm forward heading (deg CW from North) and translational speed (kt).
pub(crate) fn heading_and_speed(c: &Cyclone) -> (f64, f64) {
    let heading = c.heading_deg.unwrap_or_else(|| infer_heading(c));
    let speed = c.speed_kt.unwrap_or(12.0).clamp(3.0, 45.0);
    (heading.rem_euclid(360.0), speed)
}

fn infer_heading(c: &Cyclone) -> f64 {
    if c.track.len() >= 2 {
        let a = &c.track[c.track.len() - 2];
        let b = &c.track[c.track.len() - 1];
        let dlat = b.lat - a.lat;
        let dlon = wrap_lon(b.lon - a.lon) * b.lat.to_radians().cos().max(0.25);
        if dlat.hypot(dlon) > 0.05 {
            return dlon.atan2(dlat).to_degrees().rem_euclid(360.0);
        }
    }
    if c.lat >= 0.0 { 295.0 } else { 245.0 }
}

/// Projects 24h, 48h, and 72h forecast center `(lat, lon, cone_radius_nm)`.
pub(crate) fn forecast_points(c: &Cyclone) -> [(f64, f64, f64); 3] {
    let (hdg, spd) = heading_and_speed(c);
    let rad = hdg.to_radians();
    let (sin_h, cos_h) = rad.sin_cos();
    let cos_lat = c.lat.to_radians().cos().abs().max(0.25);
    let steps = [(24.0, 44.0), (48.0, 84.0), (72.0, 130.0)];
    std::array::from_fn(|i| {
        let (hours, err_nm) = steps[i];
        let dist_deg = (spd * hours) / 60.0;
        let lat = (c.lat + dist_deg * cos_h).clamp(-82.0, 82.0);
        let lon = wrap_lon(c.lon + (dist_deg * sin_h) / cos_lat);
        (lat, lon, err_nm)
    })
}

pub(crate) fn saffir_rank(c: &Cyclone) -> u8 {
    if c.saffir_level > 0 {
        return c.saffir_level.min(5);
    }
    wind_to_saffir(c.wind_kt)
}

pub(crate) fn wind_to_saffir(wind_kt: f64) -> u8 {
    if wind_kt >= 137.0 {
        5
    } else if wind_kt >= 113.0 {
        4
    } else if wind_kt >= 96.0 {
        3
    } else if wind_kt >= 83.0 {
        2
    } else if wind_kt >= 64.0 {
        1
    } else {
        0
    }
}

pub(crate) fn category_short(c: &Cyclone) -> &'static str {
    match saffir_rank(c) {
        5 => "CAT 5",
        4 => "CAT 4",
        3 => "CAT 3",
        2 => "CAT 2",
        1 => "CAT 1",
        _ if c.wind_kt >= 34.0 => "TS",
        _ => "TD",
    }
}

pub(crate) fn category_pill(c: &Cyclone) -> &'static str {
    match saffir_rank(c) {
        5 => "C5",
        4 => "C4",
        3 => "C3",
        2 => "C2",
        1 => "C1",
        _ if c.wind_kt >= 34.0 => "TS",
        _ => "TD",
    }
}

pub(crate) fn wind_rgb(wind_kt: f64, pal: Palette) -> [u8; 3] {
    if wind_kt >= 137.0 {
        [244, 96, 232]
    } else if wind_kt >= 113.0 {
        [248, 72, 92]
    } else if wind_kt >= 96.0 {
        color_rgb(pal.alert)
    } else if wind_kt >= 64.0 {
        color_rgb(pal.warn)
    } else if wind_kt >= 34.0 {
        color_rgb(pal.primary)
    } else {
        color_rgb(pal.secondary)
    }
}

pub(crate) fn storm_accent_rgb(c: &Cyclone, pal: Palette) -> [u8; 3] {
    let rank = saffir_rank(c);
    if rank >= 4 {
        [248, 78, 102]
    } else if rank >= 2 {
        color_rgb(pal.alert)
    } else if rank == 1 {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.primary)
    }
}

pub(crate) fn storm_accent_color(c: &Cyclone, pal: Palette, reduced: bool) -> Color {
    if reduced {
        return Color::White;
    }
    let rank = saffir_rank(c);
    if rank >= 3 {
        pal.alert
    } else if rank >= 1 {
        pal.warn
    } else {
        pal.primary
    }
}

pub(crate) fn wind_color(wind_kt: f64, pal: Palette, reduced: bool) -> Color {
    if reduced {
        return Color::White;
    }
    if wind_kt >= 96.0 {
        pal.alert
    } else if wind_kt >= 64.0 {
        pal.warn
    } else if wind_kt >= 34.0 {
        pal.primary
    } else {
        pal.secondary
    }
}

pub(crate) fn cardinal(deg: f64) -> &'static str {
    const DIRS: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    let idx = ((deg.rem_euclid(360.0) + 11.25) / 22.5) as usize % 16;
    DIRS[idx]
}

pub(crate) fn fmt_coords(lat: f64, lon: f64, ascii: bool) -> String {
    let ns = if lat >= 0.0 { 'N' } else { 'S' };
    let ew = if lon >= 0.0 { 'E' } else { 'W' };
    if ascii {
        format!("{:.1}{ns} {:.1}{ew}", lat.abs(), lon.abs())
    } else {
        format!("{:.1}°{ns} {:.1}°{ew}", lat.abs(), lon.abs())
    }
}

pub(crate) fn short_basin(basin: &str) -> String {
    let up = basin.trim().to_ascii_uppercase();
    const MAP: &[(&str, &str)] = &[
        ("ATL", "ATL"),
        ("WEST PAC", "WPAC"),
        ("EAST PAC", "EPAC"),
        ("SOUTH PAC", "SPAC"),
        ("SOUTH IND", "SIND"),
        ("NORTH IND", "NIND"),
        ("IND", "NIND"),
        ("PAC", "PAC"),
    ];
    for &(needle, code) in MAP {
        if needle.split(' ').all(|tok| up.contains(tok)) {
            return code.into();
        }
    }
    up.chars().take(5).collect()
}

pub(crate) fn short_name(name: &str) -> String {
    let trimmed = name.trim();
    for prefix in [
        "Super Typhoon ",
        "Hurricane ",
        "Typhoon ",
        "Tropical Cyclone ",
        "Tropical Storm ",
        "Tropical Depression ",
        "Cyclone ",
        "Storm ",
    ] {
        if let Some(rest) = strip_prefix_ci(trimmed, prefix)
            && !rest.is_empty()
        {
            return rest.to_ascii_uppercase();
        }
    }
    trimmed.to_ascii_uppercase()
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() < prefix.len() || !s.is_char_boundary(prefix.len()) {
        return None;
    }
    if s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(s[prefix.len()..].trim())
    } else {
        None
    }
}

pub(crate) fn kt_to_mph(kt: f64) -> u32 {
    (kt * 1.150_78).round().max(0.0) as u32
}

pub(crate) const fn sep(ascii: bool) -> &'static str {
    if ascii { "|" } else { "·" }
}

pub(crate) fn sanitize_text(s: &str, ascii: bool) -> String {
    if !ascii || s.is_ascii() {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            c if c.is_ascii() => out.push(c),
            '°' => {}
            '·' => out.push('|'),
            '…' => out.push('.'),
            '–' | '—' => out.push('-'),
            _ => out.push('?'),
        }
    }
    out
}

pub(crate) fn active_count(report: Option<&RadarReport>) -> usize {
    let Some(rep) = report else {
        return 0;
    };
    if rep.active_count > 0 {
        return rep.active_count;
    }
    rep.cyclones
        .iter()
        .filter(|c| c.status.eq_ignore_ascii_case("active") || c.status.is_empty())
        .count()
}
