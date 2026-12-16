//! World Threat Grid. The sphere is stationary in screen space. Only the
//! geographic layers and their great-circle traffic rotate with the camera.
use super::{Dot, Pixel, Target, ThreatPane, atlas, borders, pixel};
use crate::{
    holo::{
        braille::BrailleGrid,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        palette_hash,
        pip::PipId,
        pool, sig_hash,
    },
    maps::{Globe, coasts_lod, country_position, globe_graticule_rings, gpu},
    model::Indicators,
    orbit::{Vec3, add, cross, direction, dot, norm, scale},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, EDGE, MINT, bold, row},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f64::consts::{PI, TAU};

const WINDOW: u64 = 150;
const MAX_LIFT: f64 = 0.11;

pub(super) fn ranked_countries(ind: &Indicators) -> [(&str, usize); 20] {
    let mut top = [("", 0); 20];
    // The BTreeMap already visits equal counts in country-code order.
    for (cc, &count) in &ind.countries {
        if count == 0 || cc.len() != 2 || !cc.bytes().all(|b| b.is_ascii_alphabetic()) {
            continue;
        }
        let i = top.partition_point(|&(_, n)| n >= count);
        if i < top.len() {
            top[i..].rotate_right(1);
            top[i] = (cc, count);
        }
    }
    top
}

fn camera(tick: u64) -> (f64, f64) {
    let lat = 18.0 + 9.0 * (tick as f64 * 0.0055).sin();
    let lon = (83.0 + (tick % 9000) as f64 * 0.28).rem_euclid(360.0) - 180.0;
    (lat, lon)
}

fn front(tick: u64) -> Vec3 {
    let (lat, lon) = camera(tick);
    direction(lat, lon)
}

pub(super) fn sphere(w: f64, h: f64, tick: u64) -> Globe {
    let (lat, lon) = camera(tick);
    let mut globe = Globe::centered(w, h, lat, lon, 1.0);
    let extent = w.min(h);
    // Keep even the outermost moving arc bead inside a tiny framebuffer.
    globe.radius = (extent * 0.385).min((extent * 0.5 - 5.0).max(0.0) / (1.0 + MAX_LIFT));
    globe
}

fn position(cc: &str) -> Option<Vec3> {
    country_position(cc).map(|(lat, lon)| direction(lat, lon))
}

fn lock(ind: &Indicators, tick: u64) -> Option<(&str, Vec3)> {
    let start = tick - tick % WINDOW;
    // Sample the entire dwell, including both ends. With angular speed below
    // 0.006 rad/tick, 0.03 extra depth covers the five ticks between samples.
    let views: [Vec3; 16] = std::array::from_fn(|i| front(start.saturating_add(i as u64 * 10)));
    let now = front(tick);
    let mut stable = None;
    let mut fallback = None;
    let mut rank = 0;
    let mut depth = 0.14;
    for (cc, &count) in &ind.countries {
        let Some(v) = position(cc) else { continue };
        if count == 0 {
            continue;
        }
        if count > rank && views.iter().all(|&axis| dot(v, axis) >= 0.31) {
            stable = Some((cc.as_str(), v));
            rank = count;
        }
        let d = dot(v, now);
        if d > depth {
            fallback = Some((cc.as_str(), v));
            depth = d;
        }
    }
    stable.or(fallback)
}

pub(super) fn render_world_threat_grid(
    buf: &mut Buffer,
    area: Rect,
    ind: &Indicators,
    state: &SceneState,
) {
    if area.width < 10 || area.height < 5 {
        return;
    }
    let tick = state.tick;
    let selection = lock(ind, tick);
    let target = selection.map(|(cc, _)| {
        let spec = atlas::cached(cc);
        let record = ind.records.iter().find(|rec| rec.country == cc);
        let region = record.map_or(0, |rec| atlas::assign_region(spec, rec).0);
        Target {
            spec,
            count: ind.countries[cc],
            record,
            region,
        }
    });
    let head = row(area, 0);
    theme::fill(buf, head, BAR);
    let label = selection.map_or("SCANNING", |s| s.0);
    super::clip_write(
        buf,
        head,
        &format!(" WORLD THREAT GRID {} {label}", super::sep(state.ascii)),
        bold(CORAL),
        state.ascii,
    );
    let pane = ThreatPane::new(area, PipId::GlobeThreat, target, state);
    let grid = World {
        ind,
        tick,
        selection,
        ranked: ranked_countries(ind),
    };
    pane.render(buf, state, |fb, w| grid.gpu(fb, w), |g| grid.braille(g));
}

struct World<'a> {
    ind: &'a Indicators,
    tick: u64,
    selection: Option<(&'a str, Vec3)>,
    ranked: [(&'a str, usize); 20],
}

impl World<'_> {
    fn gpu(&self, fb: &mut PixelFb, w: usize) -> Option<Pixel> {
        let globe = sphere(w as f64, fb.h as f64, self.tick);
        backdrop(fb, &globe);
        geography(fb, &globe, self.tick);
        let pal = theme::pal();
        self.arcs(|arc, phase, hot| {
            let ink = color_rgb(if hot { pal.alert } else { pal.warn });
            gpu::draw_globe_path(fb, &globe, arc.samples(), ink, 0.5, 0.0, 0.64, false);
            if let Some(p) = globe.project(arc.point(phase)) {
                fb.dot_glow(
                    p.0 as f32,
                    p.1 as f32,
                    color_rgb(pal.text),
                    1.0,
                    2.5,
                    0.98,
                    true,
                );
            }
        });
        self.hotspots(&globe, |p, strength| {
            let c = if strength > 0.7 { pal.alert } else { pal.warn };
            let r = 1.0 + strength * 2.3;
            let (x, y) = pixel(p);
            fb.dot_glow(x, y, color_rgb(c), r, 1.8 * r, 0.91, true);
        });
        let tip = pixel(globe.project(self.selection?.1)?);
        let phase = (self.tick % 42) as f32 / 42.0;
        let ink = color_rgb(pal.alert);
        fb.ring_aa(
            tip.0,
            tip.1,
            5.0 + phase * 13.0,
            ink,
            0.5,
            0.0,
            1.0 - phase,
            false,
        );
        fb.dot_glow(tip.0, tip.1, color_rgb(pal.text), 1.5, 2.0, 1.0, true);
        Some(tip)
    }

    fn braille(&self, g: &mut BrailleGrid) -> Option<Dot> {
        let globe = sphere(g.width(), g.height(), self.tick);
        globe.earth(g, None, 0.0);
        for ring in visible_borders(&globe) {
            globe.path(g, ring.xyz.iter().copied(), EDGE, 1);
        }
        globe.path(g, meridian(self.tick), MINT, 2);
        self.arcs(|arc, phase, hot| {
            globe.path(g, arc.samples(), if hot { CORAL } else { AMBER }, 3);
            if let Some((x, y)) = globe.project(arc.point(phase)) {
                g.dot(x, y, MINT, 4);
            }
        });
        self.hotspots(&globe, |(x, y), s| {
            g.dot(x, y, if s > 0.7 { CORAL } else { AMBER }, 4)
        });
        let p = globe.project(self.selection?.1)?;
        g.ring(p, 2.5, CORAL, 5);
        g.dot(p.0, p.1, CORAL, 5);
        Some(p)
    }

    fn hotspots(&self, globe: &Globe, mut draw: impl FnMut(Dot, f32)) {
        let max = self
            .ind
            .countries
            .values()
            .copied()
            .max()
            .unwrap_or(1)
            .max(1);
        for (cc, &n) in &self.ind.countries {
            if n > 0
                && let Some(p) = position(cc).and_then(|v| globe.project(v))
            {
                draw(p, (n as f32).ln_1p() / (max as f32).ln_1p());
            }
        }
    }

    fn arcs(&self, mut draw: impl FnMut(&ArcPath, f64, bool)) {
        let Some((_, dst)) = self.selection else {
            return;
        };
        for (i, (cc, _)) in self.ranked.into_iter().take(10).enumerate() {
            let Some(src) = position(cc) else { continue };
            if let Some(arc) = ArcPath::new(src, dst) {
                let phase = ((self.tick % 500) as f64 * 0.022 + i as f64 * 0.23).fract();
                draw(&arc, phase, i < 3);
            }
        }
    }
}

// Orthonormal-basis SLERP avoids division by sin(omega) near antipodes.
struct ArcPath {
    src: Vec3,
    tangent: Vec3,
    omega: f64,
    lift: f64,
}

impl ArcPath {
    fn new(src: Vec3, dst: Vec3) -> Option<Self> {
        let cosine = dot(src, dst).clamp(-1.0, 1.0);
        let omega = cosine.acos();
        if omega < 1e-5 {
            return None;
        }
        let mut side = add(dst, scale(src, -cosine));
        if norm(side) < 1e-8 {
            let axis = if src[2].abs() < 0.9 {
                [0., 0., 1.]
            } else {
                [1., 0., 0.]
            };
            side = cross(src, axis);
        }
        let tangent = scale(side, 1.0 / norm(side));
        Some(Self {
            src,
            tangent,
            omega,
            lift: (0.03 + 0.065 * omega / PI).min(MAX_LIFT),
        })
    }

    fn point(&self, t: f64) -> Vec3 {
        let (sin, cos) = (t * self.omega).sin_cos();
        let unit = add(scale(self.src, cos), scale(self.tangent, sin));
        scale(unit, 1.0 + self.lift * (PI * t).sin())
    }

    fn samples(&self) -> impl Iterator<Item = Vec3> + '_ {
        (0..=48).map(|k| self.point(f64::from(k) / 48.0))
    }
}

fn backdrop_key(fb: &PixelFb, g: &Globe) -> BackdropKey {
    BackdropKey {
        tag: 507,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: palette_hash(theme::pal()),
        params: sig_hash(&[
            g.center.0.to_bits(),
            g.center.1.to_bits(),
            g.radius.to_bits(),
        ]),
    }
}

fn backdrop(fb: &mut PixelFb, g: &Globe) {
    cache::get_or_render(fb, backdrop_key(fb, g), false, |fb| {
        shade_sphere(fb, g);
    });
}

fn shade_sphere(fb: &mut PixelFb, g: &Globe) {
    let pal = theme::pal();
    fb.fill_bg(color_rgb(pal.panel));
    let (x, y, r) = (g.center.0 as f32, g.center.1 as f32, g.radius as f32);
    let core = color_rgb(pal.night_bg);
    let rim = color_rgb(pal.secondary);
    let inv = 1.0 / r.max(1.0);
    let y0 = (y - r) as usize;
    let y1 = ((y + r).ceil() as usize).min(fb.h);
    let stride = fb.w * 4;
    let width = fb.w;
    if y0 < y1 {
        pool::par_rows_mut(
            &mut fb.rgba[y0 * stride..y1 * stride],
            stride,
            1,
            24,
            |stripe_y0, stripe| {
                for (local_y, row) in stripe.chunks_mut(stride).enumerate() {
                    let j = y0 + stripe_y0 + local_y;
                    let dy = (j as f32 + 0.5 - y) * inv;
                    let half = r * (1.0 - dy * dy).max(0.0).sqrt();
                    let x0 = (x - half) as usize;
                    let x1 = ((x + half) as usize).min(width);
                    if x0 >= x1 {
                        continue;
                    }
                    for (xi, px) in row[x0 * 4..x1 * 4]
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .enumerate()
                    {
                        let i = x0 + xi;
                        let dx = (i as f32 + 0.5 - x) * inv;
                        let d = dx * dx + dy * dy;
                        let light = 0.05 + 0.37 * d.powi(5) + 0.055 * (1.0 - dy);
                        let [red, green, blue] = std::array::from_fn(|k| {
                            (f32::from(core[k]) * (1.0 - light) + f32::from(rim[k]) * light) as u8
                        });
                        *px = [red, green, blue, 255];
                    }
                }
            },
        );
    }
    fb.ring_aa(x, y, r, rim, 0.65, 1.5, 0.9, false);
    fb.ring_aa(x, y, r * 1.07, color_rgb(pal.edge), 0.5, 0.0, 0.65, false);
    for k in 0_u32..72 {
        let (s, c) = (f64::from(k) * TAU / 72.0).sin_cos();
        let p = |d: f32| (x + c as f32 * r * d, y + s as f32 * r * d);
        fb.line_aa(
            p(1.055),
            p(if k.is_multiple_of(6) { 1.14 } else { 1.09 }),
            rim,
            0.5,
            0.0,
            0.54,
            false,
        );
    }
}

fn visible_borders(g: &Globe) -> impl Iterator<Item = &'static borders::BorderRing> + '_ {
    borders::all()
        .iter()
        .filter(move |r| dot(r.center, g.front) >= -r.sin_rad - 0.02)
}

fn meridian(tick: u64) -> impl Iterator<Item = Vec3> {
    let lon = (tick % 225) as f64 * 1.6 - 180.0;
    (-84..=84)
        .step_by(4)
        .map(move |lat| direction(f64::from(lat), lon))
}

fn geography(fb: &mut PixelFb, g: &Globe, tick: u64) {
    let pal = theme::pal();
    for ring in globe_graticule_rings() {
        gpu::draw_globe_path(
            fb,
            g,
            ring.iter().copied(),
            color_rgb(pal.grid),
            0.5,
            0.0,
            0.8,
            false,
        );
    }
    for ring in visible_borders(g) {
        gpu::draw_globe_path(
            fb,
            g,
            ring.xyz.iter().copied(),
            color_rgb(pal.edge),
            0.5,
            0.0,
            0.42,
            false,
        );
    }
    for coast in coasts_lod((g.center.0 * 2.0) as usize, 1.0) {
        if dot(coast.center, g.front) >= -coast.sin_rad - 0.02 {
            gpu::draw_globe_path(
                fb,
                g,
                coast.verts.iter().map(|v| v.xyz),
                color_rgb(pal.secondary),
                0.5,
                0.0,
                0.93,
                false,
            );
        }
    }
    gpu::draw_globe_path(
        fb,
        g,
        meridian(tick),
        color_rgb(pal.primary),
        0.5,
        0.0,
        0.82,
        false,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::holo::{braille, pip};

    #[test]
    fn camera_rotates_through_wrap_without_invalidating_sphere() {
        let mut fb = PixelFb::default();
        fb.resize_clear(320, 180);
        let key = backdrop_key(&fb, &sphere(240., 180., 0));
        for tick in 0..=9000 {
            let delta = (camera(tick + 1).1 - camera(tick).1).rem_euclid(360.);
            assert!((delta - 0.28).abs() < 1e-9);
            assert_eq!(key, backdrop_key(&fb, &sphere(240., 180., tick)));
        }
    }

    #[test]
    fn slerp_and_bead_stay_inside_undocked_and_docked_viewports() {
        for w in [38, 46, 102, 180] {
            let map = Rect::new(7, 3, w, 18);
            let dock = pip::compute_right_dock(map, true);
            let safe = dock.map_or(map, |d| d.safe_map);
            let width = f64::from(safe.width) * 8.0;
            let height = f64::from(map.height) * 16.0;
            for tick in (0..1300).step_by(37) {
                let g = sphere(width, height, tick);
                assert!(g.radius <= 0.385 * width.min(height));
                for lon in [50., 130., 179.999, 180.] {
                    let arc = ArcPath::new(direction(0., 0.), direction(0., lon)).unwrap();
                    for v in arc.samples() {
                        assert!(norm(v) <= 1.11);
                        if let Some((x, y)) = g.project(v) {
                            assert!((5.0..=width - 5.0).contains(&x));
                            assert!((5.0..=height - 5.0).contains(&y));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn lock_is_stateless_and_always_front_facing() {
        let mut ind = Indicators::default();
        ind.countries.insert("CN".into(), 99);
        assert!(lock(&ind, 0).is_none());
        ind.countries.insert("US".into(), 10);
        ind.countries.insert("DE".into(), 20);
        for tick in 0..WINDOW {
            assert_eq!(lock(&ind, tick).unwrap().0, "US");
        }
        for tick in 0..2600 {
            if let Some((cc, v)) = lock(&ind, tick) {
                assert!(dot(v, front(tick)) > 0.14);
                assert_eq!(lock(&ind, tick).unwrap().0, cc);
            }
        }
    }

    #[test]
    fn rotating_hotspot_is_the_pointer_pixel_and_fallback_is_ascii() {
        let mut ind = Indicators::default();
        ind.countries.insert("US".into(), 100);
        ind.countries.insert("DE".into(), 50);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 210);
        let area = Rect::new(0, 0, 60, 16);
        let mut buf = Buffer::empty(area);
        for tick in [0, 23, 59] {
            let world = World {
                ind: &ind,
                tick,
                selection: lock(&ind, tick),
                ranked: ranked_countries(&ind),
            };
            let point = sphere(320., 210., tick)
                .project(position("US").unwrap())
                .unwrap();
            assert_eq!(world.gpu(&mut fb, 320), Some(pixel(point)));
            braille::with_braille(area, &mut buf, true, false, |g| {
                world.braille(g);
            });
        }
        assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
    }
}
