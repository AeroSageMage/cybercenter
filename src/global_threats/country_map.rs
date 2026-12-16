//! Geo-Relief. Project the Natural Earth rings onto a tilted local tangent
//! plane, then extrude them in screen space. All heights use the same datum.
use super::{
    Dot, Pixel, Rotation, Target, ThreatPane,
    atlas::{self, CountrySpec},
    borders, pixel,
};
use crate::{
    holo::{
        braille::BrailleGrid,
        color_rgb,
        fb::{PixelFb, bayer4, blend_px_over},
        pip::PipId,
    },
    maps::{Globe, coasts_lod},
    model::Indicators,
    orbit::{Vec3, direction, dot},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, EDGE, GRID, MINT, TEAL, bold, fg, right, row},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::{cell::Cell, f32::consts::TAU};

const CARD_PERIOD: u64 = 78;
const MAX_REGIONS: usize = 8;
// Largest embedded multipolygon is Canada (30 rings, under 820 vertices).
const MAX_RINGS: usize = 32;
const MAX_POINTS: usize = 1024;

pub(super) fn render_country_map(
    buf: &mut Buffer,
    area: Rect,
    ind: &Indicators,
    rotation: &Rotation<'_>,
    state: &SceneState,
) {
    if area.width < 12 || area.height < 6 {
        return;
    }
    let spec = atlas::cached(rotation.focus);
    let tick = state.tick;
    let relief = Relief::new(spec, ind, tick);
    let head = row(area, 0);
    theme::fill(buf, head, BAR);
    let title = format!(
        " GEO-RELIEF {} {}  {} IPS",
        super::sep(state.ascii),
        spec.code,
        relief.target.count
    );
    super::clip_write(buf, head, &title, bold(MINT), state.ascii);
    if head.width >= 54 {
        let mode = if state.global_threat_ctrl.locked {
            "LOCK"
        } else {
            "ROT"
        };
        let status = format!(
            "{}  {mode} {:02}/{:02} ",
            spec.name,
            rotation.idx + 1,
            rotation.total
        );
        if title.len() + status.len() < usize::from(head.width) {
            right(buf, head, &status, fg(AMBER));
        }
    }
    let target =
        (relief.target.count > 0 || relief.target.record.is_some()).then_some(relief.target);
    let pane = ThreatPane::new(area, PipId::GeoRelief, target, state);
    pane.render(buf, state, |fb, w| relief.gpu(fb, w), |g| relief.braille(g));
}

// Keep the slab transition independent of the more frequent record changes.
// Manual country steps and changes in ranking also start a scan.
fn switch_progress(cc: &'static str, tick: u64) -> f32 {
    thread_local! {
        static SWITCH: Cell<(&'static str,u64)> = const { Cell::new(("",0)) };
    }
    SWITCH.with(|cell| {
        let (last, start) = cell.get();
        if last != cc || tick < start {
            cell.set((cc, tick));
            return 0.0;
        }
        ((tick - start) as f32 / 36.0).min(1.0)
    })
}

struct Relief<'a> {
    target: Target<'a>,
    ind: &'a Indicators,
    tick: u64,
    progress: f32,
}

impl<'a> Relief<'a> {
    fn new(spec: &'static CountrySpec, ind: &'a Indicators, tick: u64) -> Self {
        let mut records = ind.records.iter().filter(|rec| rec.country == spec.code);
        let n = records.clone().count();
        let record = records.nth((tick / CARD_PERIOD) as usize % n.max(1));
        let region = record.map_or(0, |r| atlas::assign_region(spec, r).0);
        let count = ind.countries.get(&spec.code).copied().unwrap_or(0);
        let target = Target {
            spec,
            count,
            record,
            region,
        };
        Self {
            target,
            ind,
            tick,
            progress: switch_progress(&spec.code, tick),
        }
    }

    fn map(&self, w: f32, h: f32, slab: f32) -> View {
        let yaw = -0.14 + 0.05 * (self.tick as f64 * 0.014).sin();
        let t = self.progress;
        let zoom = 0.73 + 0.27 * t * t * (3.0 - 2.0 * t);
        View::fit(self.target.spec, (w, h), yaw, slab, zoom)
    }

    fn gpu(&self, fb: &mut PixelFb, w: usize) -> Option<Pixel> {
        let pal = theme::pal();
        let height = fb.h as f32;
        let slab = (0.055 * height).clamp(8.0, 22.0).min(height * 0.10);
        let view = self.map(w as f32, height, slab);
        fb.fill_bg(color_rgb(pal.panel));
        view.floor(self.tick, |a, b, layer| {
            let (ink, alpha) = match layer {
                Layer::Grid => (pal.grid, 0.55),
                Layer::Sweep => (pal.primary, 0.46),
                Layer::Neighbor => (pal.edge, 0.92),
                Layer::Coast => (pal.secondary, 0.54),
            };
            fb.line_aa(a, b, color_rgb(ink), 0.5, 0.0, alpha, false);
        });
        if w < fb.w {
            fb.fill_rect_over(w, 0, fb.w - w, fb.h, color_rgb(pal.panel), 1.0);
        }
        view.polygons(|rings| {
            fb.fill_poly_even_odd(rings, 0, fb.h, |fb, y, l, r| {
                fb.blend_span_u8(
                    y + slab as usize + 4,
                    l + 3,
                    r + 3,
                    color_rgb(pal.base),
                    210,
                );
            });
            view.edges(rings, |a, b| wall(fb, a, b, slab));
            plateau(fb, rings, self.progress);
            view.edges(rings, |a, b| {
                fb.line_aa(a, b, color_rgb(pal.primary), 0.5, 0.0, 1.0, false)
            });
        });
        let counts = self.blips(&view, |p, hot| {
            let ink = if hot { pal.alert } else { pal.warn };
            fb.dot_glow(p.0, p.1, color_rgb(ink), 1.0, 1.6, 0.84, true);
        });
        self.spikes(&view, counts, |base, tip, active| {
            pylon(fb, base, tip, active, self.tick)
        })
    }

    fn braille(&self, g: &mut BrailleGrid) -> Option<Dot> {
        let h = g.height() as f32;
        let view = self.map(g.width() as f32, h, (h * 0.055).clamp(1.0, 5.0));
        view.floor(self.tick, |a, b, layer| {
            let ink = match layer {
                Layer::Grid => GRID,
                Layer::Sweep => TEAL,
                Layer::Neighbor => EDGE,
                Layer::Coast => TEAL,
            };
            g.line(
                to_dot(a),
                to_dot(b),
                ink,
                u8::from(!matches!(layer, Layer::Grid)),
            );
        });
        view.polygons(|rings| {
            view.edges(rings, |a, b| {
                let foot = |p: Pixel| to_dot((p.0, p.1 + view.slab));
                g.line(foot(a), foot(b), TEAL, 2);
                g.line(foot(a), to_dot(a), EDGE, 2);
                g.line(to_dot(a), to_dot(b), MINT, 3);
            });
            // Reuse the span iterator only. It never touches RGBA itself.
            let mut spans = PixelFb {
                w: view.w as usize,
                h: view.h as usize,
                ..Default::default()
            };
            spans.fill_poly_even_odd(rings, 0, spans.h, |_, y, l, r| {
                let scan = y == (self.progress * view.h) as usize;
                if scan || y.is_multiple_of(3) {
                    let ink = if scan { MINT } else { TEAL };
                    g.line((l as f64, y as f64), ((r - 1) as f64, y as f64), ink, 2);
                }
            });
        });
        let counts = self.blips(&view, |p, hot| {
            g.dot(p.0.into(), p.1.into(), if hot { CORAL } else { AMBER }, 4)
        });
        self.spikes(&view, counts, |a, b, active| {
            let ink = if active { CORAL } else { AMBER };
            g.line(to_dot(a), to_dot(b), ink, 4);
            g.ring(to_dot(b), 1.2, ink, 5);
        })
        .map(to_dot)
    }

    fn blips(&self, view: &View, mut draw: impl FnMut(Pixel, bool)) -> [usize; MAX_REGIONS] {
        let spec = self.target.spec;
        let mut counts = [0; MAX_REGIONS];
        for rec in self.ind.records.iter().filter(|r| r.country == spec.code) {
            let (idx, lat, lon) = atlas::assign_region(spec, rec);
            counts[idx] += 1;
            let p = view.project(direction(lat, lon));
            if view.inside(p) {
                draw(p, matches!(rec.category.as_str(), "A" | "C"));
            }
        }
        if self.target.record.is_none() {
            counts[0] = self.target.count;
        }
        counts
    }

    fn spikes(
        &self,
        view: &View,
        counts: [usize; MAX_REGIONS],
        mut draw: impl FnMut(Pixel, Pixel, bool),
    ) -> Option<Pixel> {
        let max = counts.iter().copied().max()?.max(1) as f32;
        let mut active_tip = None;
        for (i, reg) in self.target.spec.regions.iter().enumerate() {
            let base = view.project(direction(reg.lat, reg.lon));
            if counts[i] == 0 || !view.inside(base) {
                continue;
            }
            let active = i == self.target.region;
            let amplitude = (counts[i] as f32 / max).sqrt();
            let pulse = (self.tick as f32 * 0.08 + i as f32).sin() * 0.009;
            let height = view.h * (0.055 + amplitude * 0.105 + pulse);
            let y = (base.1 - height).max((view.h * 0.07).min(15.0));
            let tip = pixel(to_dot((base.0, y)));
            draw((tip.0, base.1), tip, active);
            if active {
                active_tip = Some(tip);
            }
        }
        active_tip
    }
}

fn to_dot((x, y): Pixel) -> Dot {
    (f64::from(x), f64::from(y))
}

enum Layer {
    Grid,
    Sweep,
    Neighbor,
    Coast,
}

struct View {
    spec: &'static CountrySpec,
    basis: Globe,
    yaw: (f64, f64),
    tilt: f64,
    offset: Pixel,
    scale: f32,
    near_rad: f64,
    w: f32,
    h: f32,
    slab: f32,
}

impl View {
    fn fit(spec: &'static CountrySpec, (w, h): Pixel, yaw: f64, slab: f32, zoom: f32) -> Self {
        let (south, north, west, east) = spec.frame();
        let basis = Globe::centered(
            w.into(),
            h.into(),
            (south + north) * 0.5,
            (west + east) * 0.5,
            1.0,
        );
        let mini = slab == 0.0;
        let tilt = if mini { 1.0 } else { 46_f64.to_radians().cos() };
        let mut view = Self {
            spec,
            basis,
            yaw: yaw.sin_cos(),
            tilt,
            offset: (0., 0.),
            scale: 1.,
            near_rad: 0.,
            w,
            h,
            slab,
        };
        let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for &v in spec.rings().flat_map(|r| &r.xyz) {
            let p = view.plane(v);
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        if hi.0 < lo.0 {
            lo = (-4., -4.);
            hi = (4., 4.);
        }
        let fraction = if mini { 0.83 } else { 0.65 };
        let fit = fraction * (w / (hi.0 - lo.0).max(0.01)).min(h / (hi.1 - lo.1).max(0.01));
        let limit = if mini {
            fit
        } else {
            (w / 8.0).min(h / (8.0 * tilt as f32))
        };
        view.scale = zoom * fit.min(limit);
        view.near_rad = (w.max(h) / view.scale).to_radians() as f64;
        view.offset = (
            (w - (hi.0 + lo.0) * view.scale) * 0.5,
            (h - (hi.1 + lo.1) * view.scale) * 0.5,
        );
        view
    }

    fn plane(&self, v: Vec3) -> Pixel {
        let x = dot(v, self.basis.east);
        let y = dot(v, self.basis.north);
        let (s, c) = self.yaw;
        let depth = s * x + c * y;
        let perspective = 1.0 / (1.0 + 0.16 * depth);
        (
            ((c * x - s * y) * perspective).to_degrees() as f32,
            (-depth * self.tilt * perspective).to_degrees() as f32,
        )
    }

    fn project(&self, v: Vec3) -> Pixel {
        let p = self.plane(v);
        (
            self.offset.0 + self.scale * p.0,
            self.offset.1 + self.scale * p.1,
        )
    }

    fn inside(&self, p: Pixel) -> bool {
        (0.0..self.w).contains(&p.0) && (0.0..self.h).contains(&p.1)
    }

    fn polygons(&self, draw: impl FnOnce(&[&[Pixel]])) {
        let mut points = [(0., 0.); MAX_POINTS];
        let mut storage = &mut points[..];
        let mut rings: [&[Pixel]; MAX_RINGS] = [&[]; MAX_RINGS];
        let n = self.spec.rings().count();
        for (slot, ring) in rings[..n].iter_mut().zip(self.spec.rings()) {
            let (current, rest) = storage.split_at_mut(ring.xyz.len());
            for (p, &v) in current.iter_mut().zip(&ring.xyz) {
                *p = self.project(v);
            }
            *slot = current;
            storage = rest;
        }
        draw(&rings[..n]);
    }

    fn edges(&self, rings: &[&[Pixel]], mut draw: impl FnMut(Pixel, Pixel)) {
        for (ring, points) in self.spec.rings().zip(rings) {
            for (ll, p) in ring.verts.windows(2).zip(points.windows(2)) {
                if !seam(ll[0].1, ll[1].1) {
                    draw(p[0], p[1]);
                }
            }
        }
    }

    fn floor(&self, tick: u64, mut draw: impl FnMut(Pixel, Pixel, Layer)) {
        let gap = (self.w.min(self.h) / 8.0).max(4.0);
        let skew = self.yaw.0 as f32 * self.h;
        let mut x = -skew.abs();
        while x < self.w + skew.abs() {
            draw((x - skew, 0.), (x + skew, self.h), Layer::Grid);
            x += gap;
        }
        let mut y = -self.w * 0.1;
        while y < self.h {
            draw((0., y), (self.w, y + self.w * 0.1), Layer::Grid);
            y += gap * self.tilt as f32;
        }
        let sweep = (tick % 180) as f32 / 180.0 * self.w;
        draw((sweep - skew, 0.), (sweep + skew, self.h), Layer::Sweep);
        self.context(&mut draw);
    }

    fn context(&self, draw: &mut impl FnMut(Pixel, Pixel, Layer)) {
        for ring in borders::all() {
            if ring.matches(&self.spec.code) || !self.near(ring.center, ring.sin_rad) {
                continue;
            }
            for (ll, p) in ring.verts.windows(2).zip(ring.xyz.windows(2)) {
                if !seam(ll[0].1, ll[1].1) {
                    self.ground_edge(p[0], p[1], Layer::Neighbor, draw);
                }
            }
        }
        self.coasts(draw);
    }

    fn coasts(&self, draw: &mut impl FnMut(Pixel, Pixel, Layer)) {
        for coast in coasts_lod(self.w as usize, 2.0) {
            if !self.near(coast.center, coast.sin_rad) {
                continue;
            }
            for v in coast.verts.windows(2) {
                if !seam(v[0].lon, v[1].lon) {
                    self.ground_edge(v[0].xyz, v[1].xyz, Layer::Coast, draw);
                }
            }
        }
    }

    fn near(&self, center: Vec3, sin_rad: f64) -> bool {
        dot(center, self.basis.front)
            >= (self.near_rad + sin_rad.asin())
                .min(std::f64::consts::PI)
                .cos()
    }

    fn ground_edge(
        &self,
        a: Vec3,
        b: Vec3,
        layer: Layer,
        draw: &mut impl FnMut(Pixel, Pixel, Layer),
    ) {
        if dot(a, self.basis.front) < 0.0 || dot(b, self.basis.front) < 0.0 {
            return;
        }
        let ground = |v| {
            let p = self.project(v);
            (p.0, p.1 + self.slab)
        };
        let (a, b) = (ground(a), ground(b));
        if a.0.min(b.0) < self.w
            && a.0.max(b.0) >= 0.0
            && a.1.min(b.1) < self.h
            && a.1.max(b.1) >= 0.0
        {
            draw(a, b, layer);
        }
    }
}

fn seam(a: f64, b: f64) -> bool {
    (a - b).abs() > 180.0 || (a.abs() >= 179.9 && b.abs() >= 179.9)
}

fn wall(fb: &mut PixelFb, a: Pixel, b: Pixel, depth: f32) {
    let pal = theme::pal();
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (c, d) = ((b.0, b.1 + depth), (a.0, a.1 + depth));
    let light = 0.34 + 0.18 * (dx - dy) / dx.hypot(dy).max(0.1);
    fb.fill_quad_over([a, b, c, d], color_rgb(pal.base), 0.94);
    fb.fill_quad_over([a, b, c, d], color_rgb(pal.secondary), light);
    fb.line_aa(c, d, color_rgb(pal.secondary), 0.5, 0.0, 0.7, false);
    let ribs = (dx.abs() / 6.0).ceil() as usize;
    for i in 0..ribs {
        let t = i as f32 / ribs as f32;
        let p = (a.0 + t * dx, a.1 + t * dy);
        fb.line_aa(
            p,
            (p.0, p.1 + depth),
            color_rgb(pal.primary),
            0.5,
            0.0,
            0.24,
            false,
        );
    }
}

fn plateau(fb: &mut PixelFb, rings: &[&[Pixel]], progress: f32) {
    let pal = theme::pal();
    let (primary, secondary) = (color_rgb(pal.primary), color_rgb(pal.secondary));
    let base = color_rgb(pal.panel);
    let scan = progress * fb.h as f32;
    let inv = 1.0 / fb.h.max(1) as f32;
    fb.fill_poly_even_odd(rings, 0, fb.h, |fb, y, l, r| {
        let dist = y as f32 - scan;
        let wave = (1.0 - dist.abs() / 9.0).max(0.0);
        let shine = 1.0 - y as f32 * inv;
        let shade = if dist > 0.0 { 0.42 } else { 1.0 };
        let alpha = (shade * (46.0 + shine * 68.0)) as u32;
        let hatch = if y.is_multiple_of(6) { 42 } else { 0 };
        let primary_alpha = hatch + (wave * 158.0) as u32;
        let row = (y * fb.w + l) * 4;
        for (xi, px) in fb.rgba[row..row + (r - l) * 4]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let x = l + xi;
            blend_px_over(px, base, 236);
            blend_px_over(px, secondary, alpha);
            blend_px_over(px, primary, primary_alpha);
            if xi.is_multiple_of(2) {
                blend_px_over(px, primary, (bayer4(x, y) * 32.0) as u32);
            }
        }
    });
}

fn pylon(fb: &mut PixelFb, base: Pixel, tip: Pixel, active: bool, tick: u64) {
    let pal = theme::pal();
    let ink = color_rgb(if active { pal.alert } else { pal.warn });
    let white = color_rgb(pal.text);
    let width = ((base.1 - tip.1) * 0.09).clamp(1.3, 4.5);
    let r = width * 2.15;
    let mut prev = (base.0 + r, base.1);
    for i in 1..=20 {
        let (s, c) = (i as f32 * TAU / 20.0).sin_cos();
        let next = (base.0 + c * r, base.1 + s * r * 0.48);
        fb.line_aa(prev, next, ink, 0.5, 0.0, 0.76, false);
        prev = next;
    }
    let left = (base.0 - width, base.1);
    let right = (base.0 + width, base.1);
    let ridge = (base.0, base.1 + width * 0.6);
    fb.fill_tri_over(left, ridge, tip, ink, 0.98);
    fb.fill_tri_over(right, ridge, tip, ink, 0.53);
    fb.line_aa(ridge, tip, white, 0.5, 0.0, 0.82, false);
    let phase = (tick % 32) as f32 / 32.0;
    let y = base.1 + (tip.1 - base.1) * phase;
    fb.line_aa(
        (base.0 - width, y),
        (base.0 + width, y),
        white,
        0.5,
        0.0,
        0.85,
        false,
    );
    fb.dot_glow(tip.0, tip.1, ink, 1.6, 4.5, 0.98, true);
    fb.dot_glow(tip.0, tip.1, white, 0.8, 0.8, 1.0, false);
}

fn radar(view: &View, target: Target<'_>, tick: u64) -> (Pixel, Pixel) {
    let site = target.spec.regions[target.region];
    let p = view.project(direction(site.lat, site.lon));
    let center = if view.inside(p) {
        p
    } else {
        (view.w * 0.5, view.h * 0.5)
    };
    let (sin, cos) = ((tick % 96) as f32 * TAU / 96.0).sin_cos();
    let r = view.h.min(view.w) * 0.46;
    (center, (center.0 + cos * r, center.1 + sin * r))
}

pub(super) fn cutout_gpu(fb: &mut PixelFb, target: Target<'_>, tick: u64) {
    let view = View::fit(target.spec, (fb.w as f32, fb.h as f32), 0.0, 0.0, 1.0);
    let pal = theme::pal();
    let ink = color_rgb(pal.primary);
    view.polygons(|rings| {
        plateau(fb, rings, 1.0);
        view.edges(rings, |a, b| fb.line_aa(a, b, ink, 0.5, 0.0, 0.95, false));
    });
    let (p, end) = radar(&view, target, tick);
    fb.line_aa(p, end, ink, 0.5, 0.0, 0.86, false);
    fb.ring_aa(p.0, p.1, view.h * 0.25, ink, 0.5, 0.0, 0.45, false);
    let alert = color_rgb(pal.alert);
    fb.ring_aa(p.0, p.1, 4.5, alert, 0.5, 0.0, 1.0, false);
    fb.dot_glow(p.0, p.1, alert, 1.4, 2.6, 1.0, true);
}

pub(super) fn cutout_braille(g: &mut BrailleGrid, target: Target<'_>, tick: u64) {
    let view = View::fit(
        target.spec,
        (g.width() as f32, g.height() as f32),
        0.0,
        0.0,
        1.0,
    );
    view.polygons(|rings| view.edges(rings, |a, b| g.line(to_dot(a), to_dot(b), MINT, 2)));
    let (p, end) = radar(&view, target, tick);
    g.line(to_dot(p), to_dot(end), TEAL, 3);
    g.ring(to_dot(p), 2.0, CORAL, 4);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::holo::{braille, pip};

    #[test]
    fn embedded_geometry_fits_stack_scratch() {
        for ring in borders::all() {
            let cc = std::str::from_utf8(&ring.code).unwrap();
            assert!(borders::for_country(cc).count() <= MAX_RINGS);
            assert!(borders::for_country(cc).map(|r| r.xyz.len()).sum::<usize>() <= MAX_POINTS);
        }
    }

    #[test]
    fn tilted_mainlands_and_cliffs_fit_clear_of_the_dock() {
        let map = Rect::new(7, 3, 108, 27);
        let dock = pip::compute_right_dock(map, true).unwrap();
        assert!(dock.safe_map.right() < dock.card.x);
        let w = f32::from(dock.safe_map.width) * 8.0;
        for cc in ["US", "UA", "DE", "JP", "RU", "NL", "FR", "NO", "PL"] {
            let spec = atlas::cached(cc);
            for yaw in [-0.19, -0.09] {
                let view = View::fit(spec, (w, 432.), yaw, 22., 1.);
                assert!(w / view.scale >= 7.999);
                assert!(spec.rings().next().is_some());
                for &v in spec.rings().flat_map(|r| &r.xyz) {
                    let (x, y) = view.project(v);
                    assert!((0.17 * w..0.83 * w).contains(&x), "{cc} {x}");
                    assert!(y >= 0.17 * view.h && y + view.slab < view.h, "{cc} {y}");
                }
            }
            for site in &spec.regions {
                assert!(spec.contains(site.lat, site.lon), "{cc} {}", site.code);
            }
        }
    }

    #[test]
    fn switch_zoom_and_active_spike_share_the_same_projection() {
        let mut ind = Indicators::default();
        ind.countries.insert("UA".into(), 100);
        let spec = atlas::cached("UA");
        switch_progress("DE", 50);
        let initial = Relief::new(spec, &ind, 51);
        let relief = Relief::new(spec, &ind, 90);
        let view = relief.map(420., 240., 13.2);
        assert!(initial.map(420., 240., 13.2).scale < view.scale);
        let counts = relief.blips(&view, |_, _| {});
        let mut crown = None;
        let lock = relief.spikes(&view, counts, |base, tip, active| {
            assert_eq!(base.0, tip.0);
            assert!(tip.1 < base.1);
            if active {
                crown = Some(tip);
            }
        });
        assert!(lock.is_some());
        assert_eq!(lock, crown);
        let mut fb = PixelFb::default();
        fb.resize_clear(600, 240);
        assert_eq!(relief.gpu(&mut fb, 420), crown);
    }

    fn plateau_reference(fb: &mut PixelFb, rings: &[&[Pixel]], progress: f32) {
        let pal = theme::pal();
        let (primary, secondary) = (color_rgb(pal.primary), color_rgb(pal.secondary));
        let base = color_rgb(pal.panel);
        let scan = progress * fb.h as f32;
        let inv = 1.0 / fb.h.max(1) as f32;
        fb.fill_poly_even_odd(rings, 0, fb.h, |fb, y, l, r| {
            let dist = y as f32 - scan;
            let wave = (1.0 - dist.abs() / 9.0).max(0.0);
            let shine = 1.0 - y as f32 * inv;
            let shade = if dist > 0.0 { 0.42 } else { 1.0 };
            let alpha = (shade * (46.0 + shine * 68.0)) as u32;
            fb.blend_span_u8(y, l, r, base, 236);
            fb.blend_span_u8(y, l, r, secondary, alpha);
            let hatch = if y.is_multiple_of(6) { 42 } else { 0 };
            fb.blend_span_u8(y, l, r, primary, hatch + (wave * 158.0) as u32);
            for x in (l..r).step_by(2) {
                fb.blend_over_u8(x, y, primary, (bayer4(x, y) * 32.0) as u32);
            }
        });
    }

    #[test]
    fn fused_plateau_matches_span_reference_bit_exactly() {
        let outer = [(-8.0, -6.0), (104.0, -4.0), (96.0, 70.0), (-4.0, 62.0)];
        let hole = [(20.0, 12.0), (48.0, 16.0), (44.0, 40.0), (18.0, 34.0)];
        let rings: [&[Pixel]; 2] = [&outer, &hole];
        for progress in [0.0, 0.42, 1.0] {
            let mut actual = PixelFb::default();
            let mut expected = PixelFb::default();
            actual.resize_fill_bg(112, 72, [8, 12, 14]);
            expected.resize_fill_bg(112, 72, [8, 12, 14]);
            plateau(&mut actual, &rings, progress);
            plateau_reference(&mut expected, &rings, progress);
            assert_eq!(actual.rgba, expected.rgba, "progress={progress}");
        }
    }

    #[test]
    fn relief_and_six_acquisition_effects_are_ascii_safe() {
        let area = Rect::new(3, 2, 72, 20);
        let layout = pip::compute_right_dock(area, false).unwrap();
        let mut buf = Buffer::empty(area);
        let mut ind = Indicators::default();
        ind.countries.insert("JP".into(), 40);
        let relief = Relief::new(atlas::cached("JP"), &ind, 0);
        let tip = braille::with_braille(layout.safe_map, &mut buf, true, false, |g| {
            relief.braille(g)
        });
        assert!(tip.is_some());
        for effect in pip::LoadEffect::ALL {
            braille::with_braille(layout.viewport, &mut buf, true, false, |g| {
                cutout_braille(g, relief.target, 9)
            });
            pip::draw_static_text(&mut buf, layout.viewport, effect, 0.35, 42, true, false);
            assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
        }
    }
}
