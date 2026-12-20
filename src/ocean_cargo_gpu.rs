use std::sync::OnceLock;

use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        stage25d,
    },
    ocean_cargo_ctrl::{CargoCtrl, SECTORS, Sector},
    palette::Palette,
    providers::ocean_ais::{Class, Fix, Vessel},
};
type Point = (f32, f32);
type Rgb = [u8; 3];
pub(crate) const MAP: [f32; 4] = [0.035, 0.10, 0.702, 0.794];
pub(crate) const RULER: [f32; 4] = [0.075, 0.875, 0.693, 0.948];
const COASTS_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/coasts.txt.zlib"));

fn coasts() -> &'static str {
    static COASTS: OnceLock<String> = OnceLock::new();
    COASTS
        .get_or_init(|| crate::asset_codec::inflate_zlib_str(COASTS_ZLIB))
        .as_str()
}

pub(crate) fn project(p: Fix, s: Sector) -> Point {
    let [l, t, r, b] = MAP;
    (
        l + (r - l) * (p.lon - s.west) / (s.east - s.west),
        b - (b - t) * (p.lat - s.south) / (s.north - s.south),
    )
}
fn xy(f: &PixelFb, (x, y): Point) -> Point {
    (x * f.w as f32, y * f.h as f32)
}
fn line(f: &mut PixelFb, a: Point, b: Point, c: Rgb, opacity: f32) {
    f.line_aa(a, b, c, 0.77, 2.1, opacity, false);
}
fn blend(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (a[i] as f32 * (1. - t) + b[i] as f32 * t) as u8)
}

fn coast_rings(f: &PixelFb, s: Sector, zone: usize) -> Vec<Vec<Point>> {
    let src = coasts();
    src.split("#\n")
        .nth(zone + 1)
        .unwrap_or("")
        .lines()
        .map(|line| {
            line.split_whitespace()
                .filter_map(|pair| {
                    let (x, y) = pair.split_once(',')?;
                    let p = Fix {
                        lon: x.parse::<f32>().ok()? / 10000.,
                        lat: y.parse::<f32>().ok()? / 10000.,
                    };
                    Some(xy(f, project(p, s)))
                })
                .collect()
        })
        .collect()
}

fn coast_fill(f: &mut PixelFb, p: &Palette, s: Sector, zone: usize) {
    let [l, t, r, b] = MAP;
    let (minx, miny) = xy(f, (l, t));
    let (maxx, maxy) = xy(f, (r, b));
    let base = color_rgb(p.night_bg);
    let edge = color_rgb(p.edge);
    let glow = blend(edge, color_rgb(p.primary), 0.36);
    let rings = coast_rings(f, s, zone);
    let slices: Vec<_> = rings.iter().map(Vec::as_slice).collect();
    f.fill_poly_even_odd(&slices, miny as usize, maxy as usize, |f, y, lo, hi| {
        let lo = lo.max(minx as usize);
        let hi = hi.min(maxx as usize);
        if lo >= hi {
            return;
        }
        let shade = blend(base, edge, 0.29 + 0.38 * (y as f32 - miny) / (maxy - miny));
        f.blend_span_u8(y, lo, hi, shade, 255);
        if lo > minx as usize || hi < maxx as usize {
            coast_edge(f, (y, lo, hi), (minx as usize, maxx as usize), edge, glow);
        }
    });
}
fn coast_edge(
    f: &mut PixelFb,
    (y, lo, hi): (usize, usize, usize),
    (l, r): (usize, usize),
    edge: Rgb,
    glow: Rgb,
) {
    if lo > l {
        f.blend_over(lo, y, glow, 0.92);
        f.blend_over(lo - 1, y, edge, 0.42);
    }
    if hi < r {
        f.blend_over(hi - 1, y, glow, 0.92);
        f.blend_over(hi, y, edge, 0.42);
    }
}

pub(crate) fn plot_back(f: &mut PixelFb, p: &Palette, s: Sector, zone: usize) {
    f.fill_bg(color_rgb(p.night_bg));
    let edge = color_rgb(p.edge);
    let sec = color_rgb(p.secondary);
    let [l, t, r, b] = MAP;
    let ((lx, ty), (rx, by)) = (xy(f, (l, t)), xy(f, (r, b)));
    f.fill_rect_over(
        lx as usize,
        ty as usize,
        (rx - lx) as usize,
        (by - ty) as usize,
        sec,
        0.10,
    );
    coast_fill(f, p, s, zone);
    for j in 0..=8 {
        let v = j as f32 / 8.;
        line(
            f,
            xy(f, (l + (r - l) * v, t)),
            xy(f, (l + (r - l) * v, b)),
            edge,
            if j % 2 == 0 { 0.68 } else { 0.23 },
        );
        line(
            f,
            xy(f, (l, t + (b - t) * v)),
            xy(f, (r, t + (b - t) * v)),
            edge,
            if j % 2 == 0 { 0.68 } else { 0.23 },
        );
    }
    let (cx, cy) = ((lx + rx) * 0.5, (ty + by) * 0.5);
    let rad = (rx - lx).min(by - ty) * 0.44;
    for frac in [0.34, 0.68, 1.0] {
        f.ring_aa(cx, cy, rad * frac, sec, 0.65, 1.8, 0.20, false);
    }
    line(f, (lx, by), (rx, by), sec, 0.72);
    line(f, (lx, by + 4.), (rx, by + 4.), edge, 0.53);
    for y in [0.209, 0.39, 0.49] {
        line(f, xy(f, (0.728, y)), xy(f, (0.962, y)), edge, 0.72);
    }
    stage25d::draw_chamber_frame(f, edge, color_rgb(p.primary));
}

fn marker(f: &mut PixelFb, p: &Palette, s: Sector, v: &Vessel, locked: bool) {
    let at = xy(f, project(v.latest, s));
    let ink = color_rgb(if v.class == Class::Cargo {
        p.primary
    } else {
        p.warn
    });
    if locked {
        let ret = color_rgb(p.reticle);
        f.ring_aa(at.0, at.1, 11.5, ret, 0.9, 3.0, 0.95, false);
        f.ring_aa(at.0, at.1, 6.0, ink, 0.8, 2.0, 0.85, false);
        for (dx, dy) in [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)] {
            line(
                f,
                (at.0 + dx * 12.5, at.1 + dy * 12.5),
                (at.0 + dx * 17.5, at.1 + dy * 17.5),
                ret,
                0.88,
            );
        }
        f.dot_glow(at.0, at.1, ink, 2.4, 11.0, 1., true);
    } else {
        f.dot_glow(at.0, at.1, ink, 1.7, 5.2, 0.86, true);
    }
    if let Some(h) = v.course_deg {
        let h = h.to_radians();
        let (dx, dy) = (h.sin(), -h.cos());
        let len = (6.5 + v.speed_kt.unwrap_or(8.0).clamp(0.0, 22.0) * 0.45).min(16.0);
        let tip = (at.0 + dx * len, at.1 + dy * len);
        line(f, at, tip, ink, if locked { 0.96 } else { 0.88 });
        let (px, py) = (-dy * 2.4, dx * 2.4);
        let back = (tip.0 - dx * 3.8, tip.1 - dy * 3.8);
        line(f, tip, (back.0 + px, back.1 + py), ink, 0.82);
        line(f, tip, (back.0 - px, back.1 - py), ink, 0.82);
    }
}

fn trail(f: &mut PixelFb, p: &Palette, s: Sector, v: &Vessel) {
    let ink = color_rgb(p.reticle);
    let n = v.trail.len().saturating_sub(1).max(1) as f32;
    for (idx, w) in v.trail.windows(2).enumerate() {
        let [Some(a), Some(b)] = w else {
            continue;
        };
        if !s.contains(*a) || !s.contains(*b) {
            continue;
        }
        if (a.lat - b.lat).abs() + (a.lon - b.lon).abs() > 1.0 {
            continue;
        }
        let fade = 0.28 + 0.70 * ((idx + 1) as f32 / n);
        let (aa, bb) = (xy(f, project(*a, s)), xy(f, project(*b, s)));
        f.line_aa(aa, bb, ink, 1.45, 4.2, fade, false);
        f.dot_glow(bb.0, bb.1, ink, 1.1, 3.0, fade * 0.65, true);
    }
}

fn ruler(f: &mut PixelFb, p: &Palette, minute: usize) {
    let [l, t, r, b] = RULER;
    let mid = (t + b) * 0.5;
    let ink = color_rgb(p.secondary);
    line(f, xy(f, (l, mid)), xy(f, (r, mid)), ink, 0.86);
    for j in 0..=20 {
        let x = l + (r - l) * j as f32 / 20.;
        let (xx, yy) = xy(f, (x, mid));
        let d = if j % 5 == 0 { 9. } else { 4. };
        line(f, (xx, yy - d), (xx, yy + d), ink, 0.82);
        if j == minute {
            f.dot_glow(xx, yy, color_rgb(p.reticle), 3.8, 12., 0.99, true);
        }
    }
}

fn close_trail(f: &mut PixelFb, p: &Palette, v: &Vessel) {
    let anchor = v.latest;
    let lat_scale = anchor.lat.to_radians().cos().max(0.12);
    let local = |a: Fix| ((a.lon - anchor.lon) * lat_scale, a.lat - anchor.lat);
    let span = v
        .trail
        .iter()
        .flatten()
        .map(|a| {
            let (x, y) = local(*a);
            x.abs().max(y.abs())
        })
        .fold(0.003_f32, f32::max);
    let ((l, t), (r, b)) = (xy(f, (0.733, 0.849)), xy(f, (0.957, 0.960)));
    let mid = ((l + r) * 0.5, (t + b) * 0.5);
    let k = (b - t) * 0.43 / span;
    let project = |a: Fix| {
        let (x, y) = local(a);
        (mid.0 + x * k, mid.1 - y * k)
    };
    let edge = color_rgb(p.edge);
    for j in 0..=4 {
        let u = j as f32 / 4.;
        line(f, (l, t + (b - t) * u), (r, t + (b - t) * u), edge, 0.55);
        line(f, (l + (r - l) * u, t), (l + (r - l) * u, b), edge, 0.55);
    }
    let ink = color_rgb(p.reticle);
    for w in v.trail.windows(2) {
        if let [Some(a), Some(b)] = w {
            let aa = project(*a);
            let bb = project(*b);
            if (a.lat - b.lat).abs() + (a.lon - b.lon).abs() <= 1. {
                f.line_aa(aa, bb, ink, 1.0, 3.2, 0.95, false);
            }
        }
    }
    f.dot_glow(mid.0, mid.1, ink, 2.8, 8., 0.95, true);
}

pub(crate) fn draw(f: &mut PixelFb, p: &Palette, c: CargoCtrl, rows: &[&Vessel], tick: u64) {
    let s = SECTORS[c.zone];
    let key = BackdropKey {
        tag: 996,
        w: f.w as u16,
        h: f.h as u16,
        pal_hash: holo::palette_hash(*p),
        params: c.zone as u64,
    };
    cache::get_or_render(f, key, false, |f| plot_back(f, p, s, c.zone));
    for &v in rows {
        marker(f, p, s, v, false);
    }
    if let Some(v) = c.focus(rows) {
        trail(f, p, s, v);
        marker(f, p, s, v, true);
        close_trail(f, p, v);
    }
    if c.archive() {
        ruler(f, p, c.minute(tick));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_coasts_decode_all_sectors() {
        let mut fb = PixelFb::default();
        fb.resize_clear(120, 80);
        for (zone, sector) in SECTORS.iter().enumerate() {
            let rings = coast_rings(&fb, *sector, zone);
            assert!(
                rings.iter().any(|r| r.len() >= 2),
                "sector {zone} missing coast polyline"
            );
        }
    }
}
