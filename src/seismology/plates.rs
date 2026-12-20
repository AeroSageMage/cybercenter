//! Embedded PB2002 tectonic plate boundaries (Peter Bird, 2003).
//! Compact quantized polylines classified by fault mechanics (`SUB`, `DIV`, `TRF`)
//! with plate-pair identifiers and relative motion velocities (mm/yr).
use crate::orbit::{Vec3, direction, dot, norm, scale};
use std::sync::OnceLock;

const PLATES_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/plates.txt.zlib"));

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BoundaryClass {
    Subduction,
    Divergent,
    Transform,
}

impl BoundaryClass {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Subduction => "SUB",
            Self::Divergent => "DIV",
            Self::Transform => "TRF",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Subduction => "SUBDUCTION TRENCH",
            Self::Divergent => "SPREADING RIDGE",
            Self::Transform => "TRANSFORM FAULT",
        }
    }
}

pub struct PlateVertex {
    pub lat: f64,
    pub lon: f64,
    pub xyz: Vec3,
}

pub struct PlateChain {
    pub class: BoundaryClass,
    pub pair: String,
    pub velocity_mm_yr: f64,
    pub verts: Vec<PlateVertex>,
    pub center: Vec3,
    pub sin_rad: f64,
}

pub fn chains() -> &'static [PlateChain] {
    static PLATES: OnceLock<Vec<PlateChain>> = OnceLock::new();
    PLATES.get_or_init(|| {
        let text = crate::asset_codec::inflate_zlib_str(PLATES_ZLIB);
        text.lines().filter_map(parse_line).collect()
    })
}

fn parse_line(line: &str) -> Option<PlateChain> {
    let mut parts = line.split_whitespace();
    let class = match parts.next()? {
        "SUB" => BoundaryClass::Subduction,
        "DIV" => BoundaryClass::Divergent,
        _ => BoundaryClass::Transform,
    };
    let pair = parts.next()?.to_string();
    let velocity_mm_yr = parts.next()?.parse::<f64>().ok()?;
    let verts: Vec<PlateVertex> = parts
        .filter_map(|tok| {
            let (a, b) = tok.split_once(',')?;
            let lon = a.parse::<f64>().ok()? / 10.0;
            let lat = b.parse::<f64>().ok()? / 10.0;
            Some(PlateVertex {
                lat,
                lon,
                xyz: direction(lat, lon),
            })
        })
        .collect();
    if verts.len() < 2 {
        return None;
    }
    let (center, sin_rad) = bounding_cone(&verts);
    Some(PlateChain {
        class,
        pair,
        velocity_mm_yr,
        verts,
        center,
        sin_rad,
    })
}

fn bounding_cone(verts: &[PlateVertex]) -> (Vec3, f64) {
    let mut sum = [0.0; 3];
    for v in verts {
        sum[0] += v.xyz[0];
        sum[1] += v.xyz[1];
        sum[2] += v.xyz[2];
    }
    let len = norm(sum);
    if len < 1e-6 {
        return ([1.0, 0.0, 0.0], 1.0);
    }
    let center = scale(sum, 1.0 / len);
    let min_dot = verts
        .iter()
        .map(|v| dot(v.xyz, center))
        .fold(1.0_f64, f64::min)
        .clamp(-1.0, 1.0);
    let sin_rad = if min_dot <= 0.0 {
        1.0
    } else {
        (1.0 - min_dot * min_dot).sqrt()
    };
    (center, sin_rad)
}

/// Finds the nearest tectonic plate boundary to `(lat, lon)` within `max_deg`.
/// Returns `(plate_pair_tag, velocity_mm_yr, class)`.
pub fn nearest_boundary(lat: f64, lon: f64, max_deg: f64) -> Option<(String, f64, BoundaryClass)> {
    let target = direction(lat, lon);
    let min_cos = max_deg.to_radians().cos();
    let mut best_dot = min_cos;
    let mut best: Option<&PlateChain> = None;
    for chain in chains() {
        for v in &chain.verts {
            let d = dot(target, v.xyz);
            if d > best_dot {
                best_dot = d;
                best = Some(chain);
            }
        }
    }
    best.map(|c| {
        (
            format!("{} {}", c.pair, c.class.code()),
            c.velocity_mm_yr,
            c.class,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_pb2002_plates_load_all_three_classes() {
        let all = chains();
        assert!(all.len() > 500);
        assert!(all.iter().any(|c| c.class == BoundaryClass::Subduction));
        assert!(all.iter().any(|c| c.class == BoundaryClass::Divergent));
        assert!(all.iter().any(|c| c.class == BoundaryClass::Transform));
        let japan = nearest_boundary(38.0, 142.5, 6.0);
        assert!(japan.is_some());
    }
}
