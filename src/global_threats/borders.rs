//! Embedded public-domain Natural Earth 110m country political border polygons.
use crate::orbit::{Vec3, direction, dot, norm, scale};
use std::sync::OnceLock;

const BORDERS_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/borders.txt.zlib"));

pub struct BorderRing {
    pub code: [u8; 2],
    pub verts: Vec<(f64, f64)>, // (lat, lon)
    pub xyz: Vec<Vec3>,
    pub center: Vec3,
    pub sin_rad: f64,
    pub lat_min: f64,
    pub lat_max: f64,
    pub lon_min: f64,
    pub lon_max: f64,
    pub area_score: f64,
}

impl BorderRing {
    pub fn matches(&self, cc: &str) -> bool {
        let b = cc.as_bytes();
        b.len() == 2
            && b[0].eq_ignore_ascii_case(&self.code[0])
            && b[1].eq_ignore_ascii_case(&self.code[1])
    }

    pub fn overlaps(&self, lat_min: f64, lat_max: f64, lon_min: f64, lon_max: f64) -> bool {
        self.lat_max >= lat_min
            && self.lat_min <= lat_max
            && self.lon_max >= lon_min
            && self.lon_min <= lon_max
    }

    fn in_bbox(&self, lat: f64, lon: f64) -> bool {
        (self.lat_min..=self.lat_max).contains(&lat) && (self.lon_min..=self.lon_max).contains(&lon)
    }

    /// Even-odd point-in-polygon check in `(lat, lon)` degrees.
    pub fn contains_ll(&self, lat: f64, lon: f64) -> bool {
        if !self.in_bbox(lat, lon) {
            return false;
        }
        let mut inside = false;
        let mut prev = *self.verts.last().unwrap_or(&(0.0, 0.0));
        for &cur in &self.verts {
            let crosses = (prev.0 <= lat) != (cur.0 <= lat);
            if crosses {
                let t = (lat - prev.0) / (cur.0 - prev.0);
                if lon < prev.1 + (cur.1 - prev.1) * t {
                    inside = !inside;
                }
            }
            prev = cur;
        }
        inside
    }
}

fn ring_sphere_bounds(xyz: &[Vec3]) -> (Vec3, f64) {
    let mut sum = [0.0; 3];
    for v in xyz {
        sum[0] += v[0];
        sum[1] += v[1];
        sum[2] += v[2];
    }
    let len = norm(sum);
    if len < 1e-6 {
        return ([1.0, 0.0, 0.0], 1.0);
    }
    let center = scale(sum, 1.0 / len);
    let min_dot = xyz
        .iter()
        .map(|&v| dot(v, center))
        .fold(1.0_f64, f64::min)
        .clamp(-1.0, 1.0);
    let sin_rad = if min_dot <= 0.0 {
        1.0
    } else {
        (1.0 - min_dot * min_dot).sqrt()
    };
    (center, sin_rad)
}

fn parse_border_line(line: &str) -> Option<BorderRing> {
    let mut parts = line.split_whitespace();
    let cc = parts.next()?.as_bytes();
    if cc.len() != 2 {
        return None;
    }
    let code = [cc[0].to_ascii_uppercase(), cc[1].to_ascii_uppercase()];
    let mut verts = Vec::new();
    let mut xyz = Vec::new();
    let (mut lat_min, mut lat_max) = (90.0_f64, -90.0_f64);
    let (mut lon_min, mut lon_max) = (180.0_f64, -180.0_f64);
    for pair in parts {
        let (a, b) = pair.split_once(',')?;
        let lon = a.parse::<f64>().ok()? / 10.0;
        let lat = b.parse::<f64>().ok()? / 10.0;
        lat_min = lat_min.min(lat);
        lat_max = lat_max.max(lat);
        lon_min = lon_min.min(lon);
        lon_max = lon_max.max(lon);
        verts.push((lat, lon));
        xyz.push(direction(lat, lon));
    }
    if verts.len() < 4 {
        return None;
    }
    let (center, sin_rad) = ring_sphere_bounds(&xyz);
    let area_score = (lat_max - lat_min).max(0.1) * (lon_max - lon_min).max(0.1);
    Some(BorderRing {
        code,
        verts,
        xyz,
        center,
        sin_rad,
        lat_min,
        lat_max,
        lon_min,
        lon_max,
        area_score,
    })
}

pub fn all() -> &'static [BorderRing] {
    static BORDERS: OnceLock<Vec<BorderRing>> = OnceLock::new();
    BORDERS.get_or_init(|| {
        let text = crate::asset_codec::inflate_zlib_str(BORDERS_ZLIB);
        text.lines().filter_map(parse_border_line).collect()
    })
}

pub fn for_country(cc: &str) -> impl Iterator<Item = &'static BorderRing> {
    let b = cc.as_bytes();
    let code = if b.len() == 2 {
        [b[0].to_ascii_uppercase(), b[1].to_ascii_uppercase()]
    } else {
        [0, 0]
    };
    all().iter().filter(move |r| r.code == code)
}

pub fn main_bbox(cc: &str) -> Option<(f64, f64, f64, f64)> {
    for_country(cc)
        .max_by(|a, b| a.area_score.total_cmp(&b.area_score))
        .map(|r| (r.lat_min, r.lat_max, r.lon_min, r.lon_max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_major_and_micro_countries_with_valid_rings() {
        let rings = all();
        assert!(rings.len() >= 250, "expected >=250 border rings");
        for cc in [
            "US", "UA", "DE", "FR", "RU", "CN", "IN", "BR", "JP", "GB", "NO", "NL", "SG", "HK",
        ] {
            let count = for_country(cc).count();
            assert!(count >= 1, "missing country border polygon for {cc}");
            let bbox = main_bbox(cc).expect("main bbox");
            assert!(bbox.1 > bbox.0 && bbox.3 > bbox.2);
        }
        // Kyiv lies inside Ukraine's border polygon.
        assert!(for_country("UA").any(|r| r.contains_ll(50.45, 30.52)));
    }
}
