pub(crate) mod gpu;
mod reticle;

use crate::{
    holo::{
        self, Signature,
        braille::{self, BrailleGrid},
        kitty, palette_hash, sig_hash,
    },
    model::{Indicators, Point, Snapshot, ThreatIp},
    orbit::{EARTH_KM, Vec3, add, cross, direction, dot, scale},
    scenes::{Kind, SceneState},
    theme::{self, AMBER, BAR, CORAL, EDGE, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
    tracking::{DWELL, Tracking},
};
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::Color,
};
use std::{f64::consts::TAU, sync::OnceLock};

pub(crate) struct Vertex {
    pub(crate) lat: f64,
    pub(crate) lon: f64,
    pub(super) mercator_y: f64,
    pub(crate) xyz: Vec3,
}
pub(crate) struct CoastRing {
    pub(crate) verts: Vec<Vertex>,
    pub(crate) center: Vec3,
    pub(crate) sin_rad: f64,
}

fn build_ring(verts: Vec<Vertex>) -> CoastRing {
    let mut sum = [0.0; 3];
    for v in &verts {
        sum[0] += v.xyz[0];
        sum[1] += v.xyz[1];
        sum[2] += v.xyz[2];
    }
    let len = crate::orbit::norm(sum);
    if len < 1e-6 {
        return CoastRing {
            verts,
            center: [1.0, 0.0, 0.0],
            sin_rad: 1.0,
        };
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
    CoastRing {
        verts,
        center,
        sin_rad,
    }
}

fn decimate_coasts(min_step_deg: f64) -> Vec<CoastRing> {
    coasts()
        .iter()
        .filter(|ring| ring.verts.len() >= 4)
        .map(|ring| {
            let mut out = Vec::with_capacity(ring.verts.len() / 2 + 2);
            let mut last: Option<&Vertex> = None;
            for v in &ring.verts {
                if last
                    .is_none_or(|p| (v.lat - p.lat).abs() + (v.lon - p.lon).abs() >= min_step_deg)
                {
                    out.push(Vertex {
                        lat: v.lat,
                        lon: v.lon,
                        mercator_y: v.mercator_y,
                        xyz: v.xyz,
                    });
                    last = Some(v);
                }
            }
            if let (Some(first), Some(end)) = (out.first(), out.last())
                && (first.lat - end.lat).abs() + (first.lon - end.lon).abs() < 8.0
            {
                out.push(Vertex {
                    lat: first.lat,
                    lon: first.lon,
                    mercator_y: first.mercator_y,
                    xyz: first.xyz,
                });
            }
            build_ring(out)
        })
        .collect()
}

const COASTLINES_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/coastlines.txt.zlib"));

pub(crate) fn coasts() -> &'static [CoastRing] {
    static COASTS: OnceLock<Vec<CoastRing>> = OnceLock::new();
    COASTS.get_or_init(|| {
        let raw = crate::asset_codec::inflate_zlib_str(COASTLINES_ZLIB);
        raw.lines()
            .map(|ring| {
                let verts = ring
                    .split_whitespace()
                    .filter_map(|pair| {
                        let (a, b) = pair.split_once(',')?;
                        let lon = a.parse::<f64>().ok()? / 10.;
                        let lat = b.parse::<f64>().ok()? / 10.;
                        Some(Vertex {
                            lat,
                            lon,
                            mercator_y: mercator_y(lat),
                            xyz: direction(lat, lon),
                        })
                    })
                    .collect();
                build_ring(verts)
            })
            .collect()
    })
}

pub(crate) fn coasts_lod(sub_w: usize, zoom: f64) -> &'static [CoastRing] {
    static FINE: OnceLock<Vec<CoastRing>> = OnceLock::new();
    static MEDIUM: OnceLock<Vec<CoastRing>> = OnceLock::new();
    static COARSE: OnceLock<Vec<CoastRing>> = OnceLock::new();
    if sub_w < 160 && zoom < 1.6 {
        COARSE.get_or_init(|| decimate_coasts(2.2))
    } else if zoom <= 2.2 && sub_w < 600 {
        MEDIUM.get_or_init(|| decimate_coasts(1.1))
    } else if zoom <= 1.8 {
        FINE.get_or_init(|| decimate_coasts(0.65))
    } else {
        coasts()
    }
}

/// Exposes bounding-sphere culled coastline `Vec3` rings for `holo::geo` planetary globe.
pub(crate) fn globe_coast_rings() -> &'static [(Vec3, f64, Vec<Vec3>)] {
    static RINGS: OnceLock<Vec<(Vec3, f64, Vec<Vec3>)>> = OnceLock::new();
    RINGS.get_or_init(|| {
        decimate_coasts(0.85)
            .into_iter()
            .map(|r| {
                let pts = r.verts.into_iter().map(|v| v.xyz).collect();
                (r.center, r.sin_rad, pts)
            })
            .collect()
    })
}

pub(crate) fn globe_graticule_rings() -> &'static [Vec<Vec3>] {
    globe_graticules()
}

pub(super) struct AstroOverlayCache {
    utc_min: u32,
    kp_key: u64,
    pub(super) term_ll: Vec<(f64, f64)>,
    pub(super) term_xyz: Vec<Vec3>,
    pub(super) aurora_ll: Vec<Vec<(f64, f64)>>,
    pub(super) aurora_xyz: Vec<Vec<Vec3>>,
}

// Geometry uses half-step buckets; visibility and alert color have their own thresholds.
fn astro_key(kp: f64) -> u64 {
    let bucket = (kp.clamp(0.0, 9.0) * 2.0).round() as u64;
    (bucket << 2) | (u64::from(kp > 0.1) << 1) | u64::from(kp >= 5.0)
}

pub(super) fn with_astro_overlays<R>(
    utc: u64,
    kp: f64,
    f: impl FnOnce(&AstroOverlayCache) -> R,
) -> R {
    thread_local! {
        static CACHE: std::cell::RefCell<Option<AstroOverlayCache>> = const { std::cell::RefCell::new(None) };
    }
    let utc_min = (utc / 60) as u32;
    let kp_key = astro_key(kp);
    CACHE.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let stale = borrow
            .as_ref()
            .is_none_or(|c| c.utc_min != utc_min || c.kp_key != kp_key);
        if stale {
            let term_ll = crate::astro::terminator_points(utc, 72);
            let term_xyz = term_ll.iter().map(|&(la, lo)| direction(la, lo)).collect();
            let aurora_ll = if kp > 0.1 {
                crate::astro::aurora_ovals(kp, utc, 48).to_vec()
            } else {
                Vec::new()
            };
            let aurora_xyz = aurora_ll
                .iter()
                .map(|ring| ring.iter().map(|&(la, lo)| direction(la, lo)).collect())
                .collect();
            *borrow = Some(AstroOverlayCache {
                utc_min,
                kp_key,
                term_ll,
                term_xyz,
                aurora_ll,
                aurora_xyz,
            });
        }
        f(borrow.as_ref().unwrap())
    })
}
fn longitude(deg: f64) -> f64 {
    (deg + 180.).rem_euclid(360.) - 180.
}

#[derive(Clone, Copy)]
pub(crate) struct Camera {
    pub(crate) lat: f64,
    pub(crate) lon: f64,
    pub(crate) zoom: f64,
}
fn camera(
    points: &[Point],
    i: usize,
    tick: u64,
    track: &Tracking,
    locked: bool,
    mercator: bool,
) -> (Camera, f32) {
    let target = &points[i];
    let zoom = track.scale(tick, locked);
    let elapsed = tick % DWELL;
    if locked || tick < DWELL || elapsed >= 48 {
        return (
            Camera {
                lat: target.lat,
                lon: target.lon,
                zoom,
            },
            1.0,
        );
    }
    let previous = &points[(i + points.len() - 1) % points.len()];
    let u = elapsed as f64 / 48.;
    let t = u * u * (3. - 2. * u);
    let lat = if mercator {
        let y0 = mercator_y(previous.lat);
        let y1 = mercator_y(target.lat);
        (y0 + (y1 - y0) * t).sinh().atan().to_degrees()
    } else {
        previous.lat + (target.lat - previous.lat) * t
    };
    (
        Camera {
            lat,
            lon: longitude(previous.lon + longitude(target.lon - previous.lon) * t),
            zoom,
        },
        t as f32,
    )
}
pub(super) fn globe_graticules() -> &'static [Vec<Vec3>] {
    static GRAT: OnceLock<Vec<Vec<Vec3>>> = OnceLock::new();
    GRAT.get_or_init(|| {
        let mut rings = Vec::new();
        for lat in [-60., -30., 0., 30., 60.] {
            rings.push(
                (-90..=90)
                    .step_by(3)
                    .map(|i| direction(lat, i as f64 * 2.))
                    .collect(),
            );
        }
        for k in 0..12 {
            rings.push(
                (-45..=45)
                    .step_by(3)
                    .map(|i| direction(i as f64 * 2., k as f64 * 30.))
                    .collect(),
            );
        }
        rings
    })
}

pub(crate) struct Globe {
    pub(crate) east: Vec3,
    pub(crate) north: Vec3,
    pub(crate) front: Vec3,
    pub(crate) center: (f64, f64),
    pub(crate) radius: f64,
}
impl Globe {
    pub(crate) fn new_dims(width: f64, height: f64, camera: Camera) -> Self {
        let lat = (camera.lat + 8. / camera.zoom).clamp(-89., 89.);
        let lon = camera.lon - 22. / camera.zoom;
        let front = direction(lat, lon);
        let east = direction(0., lon + 90.);
        Self {
            east,
            north: cross(front, east),
            front,
            center: (width / 2., height / 2.),
            radius: width.min(height).max(1.) * 0.365 * camera.zoom,
        }
    }
    pub(crate) fn centered(width: f64, height: f64, lat: f64, lon: f64, zoom: f64) -> Self {
        let lat = lat.clamp(-85., 85.);
        let front = direction(lat, lon);
        let east = direction(0., lon + 90.);
        Self {
            east,
            north: cross(front, east),
            front,
            center: (width / 2., height / 2.),
            radius: width.min(height).max(1.) * 0.43 * zoom,
        }
    }
    fn new(grid: &BrailleGrid, camera: Camera) -> Self {
        Self::new_dims(grid.width(), grid.height(), camera)
    }
    pub(super) fn focus(&mut self, position: Vec3) {
        self.center.0 -= dot(position, self.east) * self.radius;
        self.center.1 += dot(position, self.north) * self.radius;
    }
    pub(crate) fn project(&self, v: Vec3) -> Option<(f64, f64)> {
        let x = dot(v, self.east);
        let y = dot(v, self.north);
        if dot(v, self.front) < 0. && x * x + y * y <= 1.000001 {
            return None;
        }
        Some((
            self.center.0 + x * self.radius,
            self.center.1 - y * self.radius,
        ))
    }
    pub(crate) fn path(
        &self,
        grid: &mut BrailleGrid,
        points: impl Iterator<Item = Vec3>,
        color: Color,
        priority: u8,
    ) {
        let mut prev: Option<(f64, f64)> = None;
        for v in points {
            let Some(p) = self.project(v) else {
                prev = None;
                continue;
            };
            if let Some(a) = prev {
                if (p.0 - a.0).abs() + (p.1 - a.1).abs() < 1.2 {
                    continue;
                }
                grid.line(a, p, color, priority);
            }
            prev = Some(p);
        }
    }
    pub(crate) fn earth(&self, grid: &mut BrailleGrid, utc: Option<u64>, kp: f64) {
        grid.ring(self.center, self.radius, TEAL, 2);
        for ring in globe_graticules() {
            self.path(grid, ring.iter().copied(), GRID, 0);
        }
        let rings = coasts_lod(
            grid.width() as usize,
            self.radius / grid.width().min(grid.height()).max(1.) / 0.365,
        );
        for ring in rings {
            if dot(ring.center, self.front) < -ring.sin_rad - 0.02 {
                continue;
            }
            self.path(grid, ring.verts.iter().map(|v| v.xyz), TEAL, 2);
        }
        if let Some(clock) = utc {
            self.overlays(grid, clock, kp);
        }
    }

    fn overlays(&self, grid: &mut BrailleGrid, utc: u64, kp: f64) {
        with_astro_overlays(utc, kp, |ov| {
            self.path(grid, ov.term_xyz.iter().copied(), EDGE, 1);
            if !ov.aurora_xyz.is_empty() {
                let color = if kp >= 5.0 { CORAL } else { MINT };
                for ring in &ov.aurora_xyz {
                    self.path(grid, ring.iter().copied(), color, 3);
                }
            }
        });
    }

    fn orbit(&self, grid: &mut BrailleGrid, point: &Point, selected: bool) {
        let Some(o) = &point.orbit else {
            return;
        };
        let u = direction(point.lat, point.lon);
        let v = cross(o.normal, u);
        let (ink, pri) = if selected { (AMBER, 4) } else { (EDGE, 1) };
        let curve = (0..=120).map(|j| {
            let (s, c) = (TAU * j as f64 / 120.).sin_cos();
            let d = add(scale(u, c), scale(v, s));
            scale(
                d,
                o.semilatus_km / (EARTH_KM * (1. + dot(o.eccentricity, d))),
            )
        });
        self.path(grid, curve, ink, pri);
    }
}
#[cfg(test)]
fn orbital(grid: &mut BrailleGrid, points: &[Point], i: usize, c: Camera) -> Option<Position> {
    let globe = make_globe(grid, points, i, c);
    globe.earth(grid, None, 0.0);
    orbital_overlays(grid, &globe, points, i)
}

fn make_globe(grid: &BrailleGrid, points: &[Point], i: usize, c: Camera) -> Globe {
    let mut globe = Globe::new(grid, c);
    if let Some(o) = &points[i].orbit {
        let orbit_ceiling = o.semilatus_km / (1. - crate::orbit::norm(o.eccentricity)).max(0.001);
        globe.radius /= (orbit_ceiling / (1.15 * EARTH_KM)).max(1.);
    }
    globe.focus(scale(
        direction(c.lat, c.lon),
        1. + points[i].value / EARTH_KM,
    ));
    globe
}

fn orbital_overlays(
    grid: &mut BrailleGrid,
    globe: &Globe,
    points: &[Point],
    i: usize,
) -> Option<Position> {
    if grid.height() > 32. {
        for j in 1..points.len().min(3) {
            globe.orbit(grid, &points[(i + j) % points.len()], false);
        }
    }
    globe.orbit(grid, &points[i], true);
    let project =
        |p: &Point| globe.project(scale(direction(p.lat, p.lon), 1. + p.value / EARTH_KM));
    for p in points {
        if let Some((x, y)) = project(p) {
            grid.dot(x, y, MINT, 4);
        }
    }
    project(&points[i]).and_then(|xy| grid.cell_at(xy))
}
fn mercator_y(lat: f64) -> f64 {
    lat.clamp(-89.9, 89.9).to_radians().tan().asinh()
}

#[derive(Clone, Copy)]
pub(super) enum Projection {
    Geographic,
    #[cfg(test)]
    Mercator,
}
impl Projection {
    fn northing(self, lat: f64) -> f64 {
        match self {
            Self::Geographic => lat,
            #[cfg(test)]
            Self::Mercator => mercator_y(lat),
        }
    }
}
pub(super) struct World {
    pub(super) projection: Projection,
    pub(super) lon: f64,
    pub(super) northing: f64,
    pub(super) sx: f64,
    pub(super) sy: f64,
    pub(super) w: f64,
    pub(super) h: f64,
}
impl World {
    pub(super) fn new_dims(width: f64, height: f64, c: Camera, projection: Projection) -> Self {
        let zoom = c.zoom;
        let h = (height - 1.).max(1.);
        let w = (width - 1.).max(1.);
        let span_y = match projection {
            Projection::Geographic => 180.,
            #[cfg(test)]
            Projection::Mercator => TAU,
        };
        Self {
            projection,
            lon: c.lon,
            northing: projection.northing(c.lat),
            sx: w * zoom / 360.,
            sy: h * zoom / span_y,
            w,
            h,
        }
    }
    #[cfg(test)]
    fn new(grid: &BrailleGrid, c: Camera, projection: Projection) -> Self {
        Self::new_dims(grid.width(), grid.height(), c, projection)
    }
    pub(super) fn xy(&self, lat: f64, lon: f64) -> (f64, f64) {
        self.project(self.projection.northing(lat), lon)
    }
    pub(super) fn project(&self, northing: f64, lon: f64) -> (f64, f64) {
        (
            self.w / 2. + longitude(lon - self.lon) * self.sx,
            self.h / 2. - (northing - self.northing) * self.sy,
        )
    }
    fn base(&self, grid: &mut BrailleGrid) {
        for lon in (-180..180).step_by(30) {
            let (x, _) = self.xy(0., lon as f64);
            grid.grid_vline(x, GRID, 4);
        }
        for lat in (-60..=60).step_by(30) {
            let (_, y) = self.xy(lat as f64, 0.);
            grid.grid_hline(y, GRID, 4);
        }
        let zoom = (self.sx * 360. / self.w.max(1.)).max(0.1);
        let rings = coasts_lod(grid.width() as usize, zoom);
        let seam = self.sx * 180.;
        for ring in rings {
            let mut prev: Option<(f64, f64)> = None;
            for v in &ring.verts {
                let northing = match self.projection {
                    Projection::Geographic => v.lat,
                    #[cfg(test)]
                    Projection::Mercator => v.mercator_y,
                };
                let p = self.project(northing, v.lon);
                if let Some(a) = prev {
                    let dx = (p.0 - a.0).abs();
                    if dx >= seam {
                        prev = Some(p);
                        continue;
                    }
                    if dx + (p.1 - a.1).abs() < 1.2 {
                        continue;
                    }
                    grid.line(a, p, TEAL, 2);
                }
                prev = Some(p);
            }
        }
    }
}
#[cfg(test)]
fn air(grid: &mut BrailleGrid, points: &[Point], i: usize, c: Camera) -> Option<Position> {
    let world = World::new(grid, c, Projection::Mercator);
    world.base(grid);
    air_overlays(grid, &world, points, i)
}

#[cfg(test)]
fn air_overlays(
    grid: &mut BrailleGrid,
    world: &World,
    points: &[Point],
    i: usize,
) -> Option<Position> {
    for p in points {
        let (x, y) = world.xy(p.lat, p.lon);
        grid.dot(x, y, MUTED, 3);
    }
    let p = &points[i];
    let xy = world.xy(p.lat, p.lon);
    let anchor = grid.cell_at(xy)?;
    if let Some(deg) = p.aircraft.as_deref().and_then(|a| a.heading) {
        let (s, c) = deg.to_radians().sin_cos();
        let length = (grid.height() / 3.).clamp(6., 15.);
        grid.line(xy, (xy.0 + s * length, xy.1 - c * length), AMBER, 4);
    }
    Some(anchor)
}

fn map_layout(r: Rect, top_rows: u16, orbital_view: bool) -> (Rect, u16, bool, bool) {
    let side = if orbital_view {
        r.width >= 90 && r.height >= 12
    } else {
        r.width >= 74 && r.height >= 15
    };
    let hint = r.width >= 38 && r.height >= 10;
    let bottom = if side { 0 } else { 2 };
    let body = Rect::new(
        r.x,
        r.y + top_rows,
        r.width,
        r.height.saturating_sub(top_rows + bottom + u16::from(hint)),
    );
    let abridged = orbital_view && !side && body.width >= 34 && body.height >= 6;
    let side_w = detail_width(side, abridged, orbital_view, body);
    (body, side_w, side, hint)
}

fn detail_width(side: bool, abridged: bool, orbital_view: bool, body: Rect) -> u16 {
    if side {
        if !orbital_view {
            37
        } else if body.width >= 96 {
            32
        } else {
            30
        }
    } else if abridged {
        ((u32::from(body.width) * 38) / 100).clamp(14, 19) as u16
    } else {
        0
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, kind: Kind, state: &SceneState, s: &Snapshot) {
    let track = state.tracking.cloned().unwrap_or_default();
    let (i, locked) = track.selection(s, state.tick);
    let Some(p) = s.points.get(i) else {
        write(buf, r, "No matching objects in response", fg(MUTED));
        return;
    };
    let orbital_view = kind == Kind::Satellites;
    let use_mercator_slew =
        !orbital_view && state.air_projection == crate::map_proj::AirProjection::Mercator;
    let (camera, slew) = camera(&s.points, i, state.tick, &track, locked, use_mercator_slew);
    header(buf, r, kind, i, s.points.len(), locked, camera.zoom);
    let show_proj_tabs = !orbital_view && r.width >= 34 && r.height >= 10;
    if show_proj_tabs {
        crate::map_proj::draw_tabs(buf, row(r, 1), state.air_projection, state.ascii);
    }
    let top_rows = 1 + u16::from(show_proj_tabs);
    let (body, side_w, side, hint) = map_layout(r, top_rows, orbital_view);
    let map = Rect {
        width: body.width.saturating_sub(side_w),
        ..body
    };
    draw_map_plot(buf, map, orbital_view, state, &s.points, i, camera, slew);
    if side_w > 0 {
        let side_r = Rect::new(
            map.right() + 1,
            body.y,
            side_w.saturating_sub(1),
            body.height,
        );
        match (orbital_view, side) {
            (false, _) => details(buf, side_r, p, state.observer),
            (true, true) => crate::sat_card::render(buf, side_r, p, state),
            (true, false) => crate::sat_card::render_abridged(buf, side_r, p, state),
        }
    }
    if !side {
        let comp_r = Rect::new(
            r.x,
            body.bottom(),
            r.width,
            2.min(r.height.saturating_sub(top_rows)),
        );
        compact(buf, comp_r, p, kind);
    }
    if hint {
        draw_map_hint(buf, r, orbital_view, state.ascii);
    }
}

/// Only pixel-relevant data belongs here: text labels are drawn separately.
/// This runs only in Kitty mode, and the hash streams without a heap buffer.
fn map_overlay_key(points: &[Point], selected: usize, orbital: bool) -> u64 {
    let mut sig = Signature::new();
    sig.push(points.len() as u64);
    if orbital {
        for p in points {
            sig.push(p.lat.to_bits());
            sig.push(p.lon.to_bits());
            sig.push(p.value.to_bits());
        }
        for offset in 0..points.len().min(3) {
            if let Some(o) = &points[(selected + offset) % points.len()].orbit {
                sig.push(1);
                for component in o.normal.into_iter().chain(o.eccentricity) {
                    sig.push(component.to_bits());
                }
                sig.push(o.semilatus_km.to_bits());
            } else {
                sig.push(0);
            }
        }
    } else {
        for p in points {
            sig.push(p.lat.to_bits());
            sig.push(p.lon.to_bits());
        }
        let heading = points[selected].aircraft.as_deref().and_then(|a| a.heading);
        sig.push(u64::from(heading.is_some()));
        sig.push(heading.unwrap_or(0.0).to_bits());
    }
    sig.finish()
}

#[allow(clippy::too_many_arguments)]
fn draw_map_plot(
    buf: &mut Buffer,
    map: Rect,
    orbital_view: bool,
    state: &SceneState,
    points: &[Point],
    i: usize,
    camera: Camera,
    slew: f32,
) {
    if map.is_empty() {
        return;
    }
    let kp = state.signals.map_or(0.0, |sig| f64::from(sig.space.kp));
    let p = &points[i];
    if kitty::is_active() {
        let sig = sig_hash(&[
            if orbital_view { 301 } else { 302 },
            if orbital_view {
                0
            } else {
                u64::from(state.air_projection.index())
            },
            i as u64,
            (camera.lat * 10000.0).round() as i64 as u64,
            (camera.lon * 10000.0).round() as i64 as u64,
            (camera.zoom * 10000.0).round() as u64,
            map_overlay_key(points, i, orbital_view),
            astro_key(kp),
            (slew * 1000.0).round() as u64,
            state.clock / 60,
            palette_hash(theme::pal()) as u64,
        ]);
        let gpu_drawn = kitty::render_panel_raw(map, sig, |fb| {
            if orbital_view {
                gpu::render_orbital_gpu(fb, points, i, camera, state.clock, kp, slew);
            } else {
                gpu::render_air_gpu(
                    fb,
                    points,
                    i,
                    camera,
                    state.air_projection,
                    state.clock,
                    kp,
                    slew,
                );
            }
        });
        if gpu_drawn {
            holo::register_rect(map);
            if slew >= 0.98
                && let Some(anchor) =
                    compute_anchor_only(map, orbital_view, state.air_projection, points, i, camera)
            {
                reticle::draw_label_only(buf, map, anchor, p);
            }
            return;
        }
    }
    let target = if orbital_view {
        braille::with_braille(map, buf, state.ascii, state.reduced_color, |grid| {
            let globe = make_globe(grid, points, i, camera);
            let utc_opt = (!state.reduced_color).then_some(state.clock);
            globe.earth(grid, utc_opt, kp);
            orbital_overlays(grid, &globe, points, i)
        })
    } else {
        air_braille_plot(buf, map, state, points, i, camera, kp)
    };
    if let Some(anchor) = target {
        reticle::draw(buf, map, anchor, p, state.ascii);
    }
}

fn air_braille_plot(
    buf: &mut Buffer,
    map: Rect,
    state: &SceneState,
    points: &[Point],
    i: usize,
    camera: Camera,
    kp: f64,
) -> Option<Position> {
    let proj = crate::map_proj::AirProj::new(
        f64::from(map.width) * 2.0,
        f64::from(map.height) * 4.0,
        camera.lat,
        camera.lon,
        camera.zoom,
        state.air_projection,
    );
    draw_air_braille(buf, map, &proj, state, kp);
    braille::with_braille(map, buf, state.ascii, state.reduced_color, |grid| {
        // Aurora and tracks share priority 3 and combine their dot masks.
        if !state.reduced_color && kp > 0.1 {
            with_astro_overlays(state.clock, kp, |ov| {
                let color = if kp >= 5.0 { CORAL } else { MINT };
                for ring in &ov.aurora_ll {
                    draw_proj_poly_braille(grid, &proj, ring, color, 3);
                }
            });
        }
        air_proj_overlays(grid, &proj, points, i)
    })
}

#[derive(PartialEq, Eq)]
struct AirBackdropKey {
    kind: crate::map_proj::AirProjection,
    size: (u16, u16),
    camera: [u64; 3],
    sky: Option<u64>,
}

#[derive(Default)]
struct AirBackdrop {
    key: Option<AirBackdropKey>,
    grid: BrailleGrid,
}

fn draw_air_braille(
    buf: &mut Buffer,
    area: Rect,
    proj: &crate::map_proj::AirProj,
    state: &SceneState,
    kp: f64,
) {
    thread_local! {
        static BACKDROP: std::cell::RefCell<AirBackdrop> = std::cell::RefCell::default();
    }
    let key = AirBackdropKey {
        kind: proj.kind(),
        size: (area.width, area.height),
        // A sub-dot pan can still change which cells a coastline crosses.
        camera: [proj.lat.to_bits(), proj.lon.to_bits(), proj.zoom.to_bits()],
        sky: (!state.reduced_color).then_some(state.clock / 60),
    };
    BACKDROP.with_borrow_mut(|cache| {
        if cache.key.as_ref() != Some(&key) {
            cache.grid.begin(area);
            draw_air_base(&mut cache.grid, proj);
            if !state.reduced_color {
                with_astro_overlays(state.clock, kp, |ov| {
                    draw_proj_poly_braille(&mut cache.grid, proj, &ov.term_ll, EDGE, 1);
                });
            }
            cache.key = Some(key);
        }
        // All cached priorities are below every dynamic dot. Painting the
        // two layers separately preserves ownership even in ASCII mode.
        cache.grid.area = area;
        cache.grid.paint(buf, state.ascii, state.reduced_color);
    });
}

fn draw_air_base(grid: &mut BrailleGrid, proj: &crate::map_proj::AirProj) {
    proj.draw_frame_braille(grid);
    for ring in coasts_lod(grid.width() as usize, proj.zoom) {
        if !proj.is_hemisphere_visible(ring.center, ring.sin_rad) {
            continue;
        }
        let mut prev: Option<((f64, f64), f64)> = None;
        for v in &ring.verts {
            let Some(p) = proj.project_vertex(v.lat, v.lon, v.mercator_y, v.xyz) else {
                prev = None;
                continue;
            };
            if let Some((a, prev_lon)) = prev {
                if proj.crosses_seam(prev_lon, v.lon) || proj.seam_jump(a, p) {
                    prev = Some((p, v.lon));
                    continue;
                }
                if (p.0 - a.0).abs() + (p.1 - a.1).abs() < 1.2 {
                    continue;
                }
                grid.line(a, p, TEAL, 2);
            }
            prev = Some((p, v.lon));
        }
    }
}

fn draw_proj_poly_braille(
    grid: &mut BrailleGrid,
    proj: &crate::map_proj::AirProj,
    coords: &[(f64, f64)],
    color: Color,
    priority: u8,
) {
    let mut prev: Option<((f64, f64), f64)> = None;
    for &(lat, lon) in coords {
        let Some(p) = proj.project(lat.clamp(-85.0, 85.0), lon) else {
            prev = None;
            continue;
        };
        if let Some((a, prev_lon)) = prev
            && !proj.crosses_seam(prev_lon, lon)
            && !proj.seam_jump(a, p)
        {
            grid.line(a, p, color, priority);
        }
        prev = Some((p, lon));
    }
}

fn air_proj_overlays(
    grid: &mut BrailleGrid,
    proj: &crate::map_proj::AirProj,
    points: &[Point],
    i: usize,
) -> Option<Position> {
    for p in points {
        if let Some((x, y)) = proj.project_dot(p.lat, p.lon) {
            grid.dot(x, y, MUTED, 3);
        }
    }
    let p = &points[i];
    let xy = proj.project(p.lat, p.lon)?;
    let anchor = grid.cell_at(xy)?;
    if let Some(deg) = p.aircraft.as_deref().and_then(|a| a.heading) {
        let (s, c) = deg.to_radians().sin_cos();
        let length = (grid.height() / 3.).clamp(6., 15.);
        grid.line(xy, (xy.0 + s * length, xy.1 - c * length), AMBER, 4);
    }
    Some(anchor)
}

fn compute_anchor_only(
    map: Rect,
    orbital_view: bool,
    air_proj: crate::map_proj::AirProjection,
    points: &[Point],
    i: usize,
    camera: Camera,
) -> Option<Position> {
    let w = f64::from(map.width) * 2.0;
    let h = f64::from(map.height) * 4.0;
    let xy = if orbital_view {
        let mut globe = Globe::new_dims(w, h, camera);
        if let Some(o) = &points[i].orbit {
            let orbit_ceiling =
                o.semilatus_km / (1. - crate::orbit::norm(o.eccentricity)).max(0.001);
            globe.radius /= (orbit_ceiling / (1.15 * EARTH_KM)).max(1.);
        }
        globe.focus(scale(
            direction(camera.lat, camera.lon),
            1. + points[i].value / EARTH_KM,
        ));
        globe.project(scale(
            direction(points[i].lat, points[i].lon),
            1. + points[i].value / EARTH_KM,
        ))?
    } else {
        let proj =
            crate::map_proj::AirProj::new(w, h, camera.lat, camera.lon, camera.zoom, air_proj);
        proj.project(points[i].lat, points[i].lon)?
    };
    let (rx, ry) = (xy.0.round(), xy.1.round());
    if !(0.0..w).contains(&rx) || !(0.0..h).contains(&ry) {
        return None;
    }
    Some(Position::new(
        map.x + (rx as u16) / 2,
        map.y + (ry as u16) / 4,
    ))
}

fn draw_map_hint(buf: &mut Buffer, r: Rect, orbital_view: bool, _ascii: bool) {
    let guide = if r.width >= 66 {
        if orbital_view {
            "W/S/Click Target   +/- Zoom   V Radar/List   T Lock/Tour"
        } else {
            "W/S/Click Flight  +/- Zoom  F Search  A/D Proj  V List  T Lock/Tour"
        }
    } else if orbital_view {
        "W/S Pick  +/- Zoom  V View  T Lock/Tour"
    } else {
        "W/S Pick  F Search  A/D Proj  V List  T Lock/Tour"
    };
    write(buf, row(r, r.height - 1), guide, fg(MUTED));
}

pub(crate) fn tour_pill_rect(r: Rect) -> Rect {
    if r.is_empty() || r.width < 37 {
        return Rect::default();
    }
    let line = theme::row(r, 0);
    Rect::new(line.right().saturating_sub(12), line.y, 6, 1)
}

pub(crate) fn pick_point_at(
    col: u16,
    row_y: u16,
    r: Rect,
    kind: Kind,
    state: &SceneState,
    s: &Snapshot,
) -> Option<usize> {
    if s.points.is_empty() || r.is_empty() {
        return None;
    }
    let track = state.tracking.cloned().unwrap_or_default();
    if track.table || track.radar {
        return None;
    }
    let (i, locked) = track.selection(s, state.tick);
    let orbital_view = kind == Kind::Satellites;
    let use_mercator_slew =
        !orbital_view && state.air_projection == crate::map_proj::AirProjection::Mercator;
    let (cam, _) = camera(&s.points, i, state.tick, &track, locked, use_mercator_slew);
    let show_proj_tabs = !orbital_view && r.width >= 34 && r.height >= 10;
    let top_rows = 1 + u16::from(show_proj_tabs);
    let (body, side_w, _, _) = map_layout(r, top_rows, orbital_view);
    let map = Rect {
        width: body.width.saturating_sub(side_w),
        ..body
    };
    if col < map.x || col >= map.right() || row_y < map.y || row_y >= map.bottom() {
        return None;
    }
    let w = f64::from(map.width) * 2.0;
    let h = f64::from(map.height) * 4.0;
    if orbital_view {
        pick_orbital_point((col, row_y), map, (w, h), &s.points, i, cam)
    } else {
        pick_air_point(
            (col, row_y),
            map,
            (w, h),
            &s.points,
            cam,
            state.air_projection,
        )
    }
}

fn pick_orbital_point(
    click: (u16, u16),
    map: Rect,
    dims: (f64, f64),
    points: &[Point],
    i: usize,
    cam: Camera,
) -> Option<usize> {
    let mut globe = Globe::new_dims(dims.0, dims.1, cam);
    if let Some(o) = &points[i].orbit {
        let orbit_ceiling = o.semilatus_km / (1. - crate::orbit::norm(o.eccentricity)).max(0.001);
        globe.radius /= (orbit_ceiling / (1.15 * EARTH_KM)).max(1.);
    }
    globe.focus(scale(
        direction(cam.lat, cam.lon),
        1. + points[i].value / EARTH_KM,
    ));
    let mut best: Option<(usize, f64)> = None;
    for (idx, p) in points.iter().enumerate() {
        let pos = scale(direction(p.lat, p.lon), 1. + p.value / EARTH_KM);
        let Some((px, py)) = globe.project(pos) else {
            continue;
        };
        let d = (f64::from(map.x) + px / 2.0 - f64::from(click.0))
            .hypot(f64::from(map.y) + py / 4.0 - f64::from(click.1));
        if d <= 4.5 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((idx, d));
        }
    }
    best.map(|(idx, _)| idx)
}

fn pick_air_point(
    click: (u16, u16),
    map: Rect,
    dims: (f64, f64),
    points: &[Point],
    cam: Camera,
    air_proj: crate::map_proj::AirProjection,
) -> Option<usize> {
    let proj = crate::map_proj::AirProj::new(dims.0, dims.1, cam.lat, cam.lon, cam.zoom, air_proj);
    let mut best: Option<(usize, f64)> = None;
    for (idx, p) in points.iter().enumerate() {
        let Some((px, py)) = proj.project(p.lat, p.lon) else {
            continue;
        };
        let d = (f64::from(map.x) + px / 2.0 - f64::from(click.0))
            .hypot(f64::from(map.y) + py / 4.0 - f64::from(click.1));
        if d <= 4.5 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((idx, d));
        }
    }
    best.map(|(idx, _)| idx)
}
pub(crate) struct ThreatFlow {
    pub code: String,
    pub count: usize,
    pub phase: f64,
    pub status: &'static str,
    pub proto: &'static str,
    pub src_ip: String,
    pub vector: String,
    pub asn: u64,
    pub sensors: u32,
    pub pkt_bytes: u16,
}

struct FlowTelemetry {
    proto: &'static str,
    src_ip: String,
    vector: String,
    asn: u64,
    sensors: u32,
    pkt_bytes: u16,
}

const PROTOCOL_RULES: &[(&str, &str, u16)] = &[
    ("ms17", "TCP/445", 1024),
    ("smb", "TCP/445", 1024),
    ("vpn", "UDP/500", 496),
    ("ike", "UDP/500", 496),
    ("router", "TCP/80", 736),
    ("http", "TCP/80", 736),
    ("ssh", "TCP/22", 312),
    ("shell", "TCP/22", 288),
    ("malware", "TCP/443", 1380),
    ("c2", "TCP/443", 1024),
    ("telnet", "TCP/23", 160),
    ("rdp", "TCP/3389", 916),
    ("dns", "UDP/53", 1232),
];

pub(crate) fn aspect_locked_map_rect(area: Rect) -> Rect {
    if area.width < 8 || area.height < 4 {
        return area;
    }
    let max_w = ((f64::from(area.height) * 4.2).round() as u16).max(8);
    let max_h = ((f64::from(area.width) / 3.6).ceil() as u16).max(4);
    let w = area.width.min(max_w);
    let h = area.height.min(max_h);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

pub(crate) fn threat_attack_map(
    buf: &mut Buffer,
    area: Rect,
    s: &Indicators,
    host: (&str, f64, f64),
    tick: u64,
    ascii: bool,
) -> Vec<ThreatFlow> {
    if area.is_empty() {
        return Vec::new();
    }
    let map_rect = aspect_locked_map_rect(area);
    let cam = Camera {
        lat: 10.0,
        lon: 0.0,
        zoom: 1.0,
    };
    let origins = sorted_origins(&s.countries);
    let sig = sig_hash(&[
        303,
        tick,
        origins.len() as u64,
        (host.1 * 100.0).round() as i64 as u64,
        (host.2 * 100.0).round() as i64 as u64,
        palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel_raw(map_rect, sig, |fb| {
        gpu::render_threats_gpu(fb, &origins, (host.1, host.2), tick);
    });
    let vw = f64::from(map_rect.width) * 2.0;
    let vh = f64::from(map_rect.height) * 4.0;
    let world = World::new_dims(vw, vh, cam, Projection::Geographic);
    let host_xy = world.xy(host.1, host.2);
    let mut flows = Vec::with_capacity(origins.len());
    let mut packet_heads = Vec::new();
    let mut origin_pins = Vec::new();
    for (idx, (code, count, lat, lon)) in origins.iter().enumerate() {
        let (olat, olon) = separate_origin(*lat, *lon, host.1, host.2);
        let start = world.xy(olat, olon);
        let phase = (tick as f64 * 0.015 + idx as f64 * 0.27) % 1.24;
        if phase <= 1.0 {
            packet_heads.push(arc_point(start, host_xy, phase, vh));
        }
        origin_pins.push((start, code.clone()));
        let telemetry = flow_telemetry(s, code, idx, tick);
        flows.push(ThreatFlow {
            code: code.clone(),
            count: *count,
            phase: phase.min(1.0),
            status: flow_status(phase),
            proto: telemetry.proto,
            src_ip: telemetry.src_ip,
            vector: telemetry.vector,
            asn: telemetry.asn,
            sensors: telemetry.sensors,
            pkt_bytes: telemetry.pkt_bytes,
        });
    }
    if gpu_drawn {
        holo::register_rect(map_rect);
        stamp_threat_labels_gpu(buf, map_rect, host_xy, host.0, &origin_pins);
    } else {
        braille::with_braille(map_rect, buf, ascii, holo::reduced_color_flag(), |grid| {
            world.base(grid);
            for (idx, (start, _)) in origin_pins.iter().enumerate() {
                let phase = (tick as f64 * 0.015 + idx as f64 * 0.27) % 1.24;
                draw_ingress_arc_braille(grid, *start, host_xy, phase);
            }
            grid.ring(host_xy, 3.0, MINT, 3);
        });
        stamp_threat_markers(
            buf,
            map_rect,
            host_xy,
            host.0,
            &origin_pins,
            &packet_heads,
            ascii,
        );
    }
    flows
}

fn flow_telemetry(s: &Indicators, code: &str, idx: usize, tick: u64) -> FlowTelemetry {
    if let Some(rec) = pick_record(&s.records, code, tick, idx) {
        return record_telemetry(rec);
    }
    fallback_telemetry(s, idx)
}

fn pick_record<'a>(
    records: &'a [ThreatIp],
    code: &str,
    tick: u64,
    idx: usize,
) -> Option<&'a ThreatIp> {
    let matches: Vec<_> = records
        .iter()
        .filter(|rec| rec.country.eq_ignore_ascii_case(code))
        .collect();
    if matches.is_empty() {
        return None;
    }
    let cycle = ((tick as f64 * 0.015 + idx as f64 * 0.27) / 1.24).floor() as usize;
    Some(matches[cycle % matches.len()])
}

fn record_telemetry(rec: &ThreatIp) -> FlowTelemetry {
    let (proto, pkt_bytes) = protocol_for(&rec.top_threat, &rec.category);
    FlowTelemetry {
        proto,
        src_ip: rec.ip.clone(),
        vector: rec.top_threat.clone(),
        asn: rec.asn,
        sensors: rec.sensors,
        pkt_bytes,
    }
}

fn fallback_telemetry(s: &Indicators, idx: usize) -> FlowTelemetry {
    let vector = fallback_vector(s, idx);
    let (proto, pkt_bytes) = protocol_for(&vector, "");
    FlowTelemetry {
        proto,
        src_ip: "-".into(),
        vector,
        asn: 0,
        sensors: 0,
        pkt_bytes,
    }
}

fn fallback_vector(s: &Indicators, idx: usize) -> String {
    let mut items: Vec<_> = s.families.iter().collect();
    items.sort_by_key(|(name, count)| (std::cmp::Reverse(**count), *name));
    if items.is_empty() {
        return "unclassified-scan".into();
    }
    items[idx % items.len()].0.clone()
}

fn protocol_for(vector: &str, category: &str) -> (&'static str, u16) {
    let text = vector.to_ascii_lowercase();
    for &(keyword, proto, pkt_bytes) in PROTOCOL_RULES {
        if text.contains(keyword) {
            return (proto, pkt_bytes);
        }
    }
    category_protocol(category)
}

fn category_protocol(category: &str) -> (&'static str, u16) {
    match category.as_bytes().first() {
        Some(b'A') => ("TCP/SYN", 64),
        Some(b'B') => ("TCP/80", 512),
        Some(b'C') => ("TCP/445", 640),
        _ => ("TCP/SYN", 64),
    }
}

fn flow_status(phase: f64) -> &'static str {
    if phase >= 0.92 {
        "DROP!"
    } else if phase >= 0.65 {
        "INSPECT"
    } else if phase >= 0.28 {
        "TRANSIT"
    } else {
        "SYN"
    }
}

fn sorted_origins(
    countries: &std::collections::BTreeMap<String, usize>,
) -> Vec<(String, usize, f64, f64)> {
    let mut list: Vec<_> = countries
        .iter()
        .filter_map(|(code, &count)| {
            let (lat, lon) = country_position(code)?;
            Some((code.clone(), count, lat, lon))
        })
        .collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.truncate(12);
    list
}

pub(super) fn separate_origin(lat: f64, lon: f64, hlat: f64, hlon: f64) -> (f64, f64) {
    if (lat - hlat).hypot(longitude(lon - hlon)) < 10.0 {
        ((lat + 8.0).clamp(-70.0, 75.0), longitude(lon + 22.0))
    } else {
        (lat, lon)
    }
}

pub(super) fn arc_point(a: (f64, f64), b: (f64, f64), t: f64, max_h: f64) -> (f64, f64) {
    let dist = (b.0 - a.0).hypot(b.1 - a.1);
    let mid_y = 0.5 * (a.1 + b.1);
    let headroom = (mid_y - max_h * 0.04).max(4.0);
    let max_lift = (max_h * 0.42).min(headroom).max(1.0);
    let lift = (dist * 0.30).clamp(max_lift.min(6.0), max_lift);
    let x = a.0 + (b.0 - a.0) * t;
    let y = a.1 + (b.1 - a.1) * t - 4.0 * lift * t * (1.0 - t);
    (x, y)
}

fn draw_ingress_arc_braille(
    grid: &mut BrailleGrid,
    start: (f64, f64),
    target: (f64, f64),
    phase: f64,
) {
    let steps = 28usize;
    let h = grid.height();
    for step in (0..=steps).step_by(2) {
        let p = arc_point(start, target, step as f64 / steps as f64, h);
        grid.dot(p.0, p.1, EDGE, 1);
    }
    let head = phase.min(1.0);
    let mut prev = start;
    for step in 1..=steps {
        let t = step as f64 / steps as f64;
        if t > head {
            break;
        }
        let next = arc_point(start, target, t, h);
        let age = head - t;
        let (ink, pri) = if age < 0.14 {
            (AMBER, 4)
        } else if age < 0.42 {
            (CORAL, 3)
        } else {
            (EDGE, 2)
        };
        grid.line(prev, next, ink, pri);
        prev = next;
    }
    if phase > 0.90 {
        let ring_r = 2.0 + ((phase - 0.90) / 0.34).clamp(0.0, 1.0) * 8.0;
        grid.ring(target, ring_r, if phase < 1.06 { CORAL } else { AMBER }, 4);
    }
}

fn plot_to_cell(r: Rect, xy: (f64, f64)) -> Option<(u16, u16)> {
    let (x, y) = xy;
    if r.is_empty()
        || !(0.0..2.0 * f64::from(r.width)).contains(&x)
        || !(0.0..4.0 * f64::from(r.height)).contains(&y)
    {
        return None;
    }
    Some((r.x + (x as u16) / 2, r.y + (y as u16) / 4))
}

fn stamp_threat_labels_gpu(
    buf: &mut Buffer,
    r: Rect,
    host_xy: (f64, f64),
    host_name: &str,
    origins: &[((f64, f64), String)],
) {
    let pal = theme::pal();
    for (xy, code) in origins {
        if let Some((cx, cy)) = plot_to_cell(r, *xy)
            && r.width >= 50
            && cx + 3 < r.right()
        {
            write(buf, Rect::new(cx + 1, cy, 3, 1), code, fg(pal.muted));
        }
    }
    if let Some((hx, hy)) = plot_to_cell(r, host_xy)
        && r.width >= 44
        && hx + 3 < r.right()
    {
        let tag = format!("HOST {}", host_name.chars().take(18).collect::<String>());
        let w = (tag.len() as u16).min(r.right().saturating_sub(hx + 3));
        write(buf, Rect::new(hx + 3, hy, w, 1), &tag, bold(pal.primary));
    }
}

fn stamp_threat_markers(
    buf: &mut Buffer,
    r: Rect,
    host_xy: (f64, f64),
    host_name: &str,
    origins: &[((f64, f64), String)],
    packet_heads: &[(f64, f64)],
    ascii: bool,
) {
    stamp_threat_origins(buf, r, origins, ascii);
    stamp_threat_packet_heads(buf, r, packet_heads, ascii);
    stamp_threat_host(buf, r, host_xy, host_name, ascii);
}

fn stamp_threat_origins(buf: &mut Buffer, r: Rect, origins: &[((f64, f64), String)], ascii: bool) {
    let glyph = if ascii { '^' } else { '▲' };
    let pal = theme::pal();
    for (xy, code) in origins {
        let Some((cx, cy)) = plot_to_cell(r, *xy) else {
            continue;
        };
        buf[(cx, cy)].set_char(glyph).set_style(bold(pal.alert));
        if r.width >= 50 && cx + 3 < r.right() {
            write(buf, Rect::new(cx + 1, cy, 3, 1), code, fg(pal.muted));
        }
    }
}

fn stamp_threat_packet_heads(buf: &mut Buffer, r: Rect, packet_heads: &[(f64, f64)], ascii: bool) {
    let glyph = if ascii { '*' } else { '◆' };
    let warn = theme::pal().warn;
    for &xy in packet_heads {
        if let Some((cx, cy)) = plot_to_cell(r, xy) {
            buf[(cx, cy)].set_char(glyph).set_style(bold(warn));
        }
    }
}

fn stamp_threat_host(buf: &mut Buffer, r: Rect, host_xy: (f64, f64), host_name: &str, ascii: bool) {
    let Some((hx, hy)) = plot_to_cell(r, host_xy) else {
        return;
    };
    let primary = theme::pal().primary;
    buf[(hx, hy)]
        .set_char(if ascii { '+' } else { '⊕' })
        .set_style(bold(primary));
    let tag = format!(" HOST {}", host_name.chars().take(18).collect::<String>());
    if r.width >= 44 && hx + 1 < r.right() {
        let w = (tag.len() as u16).min(r.right().saturating_sub(hx + 1));
        write(buf, Rect::new(hx + 1, hy, w, 1), &tag, bold(primary));
    }
}

fn header(buf: &mut Buffer, r: Rect, kind: Kind, i: usize, total: usize, locked: bool, zoom: f64) {
    let orbital_view = kind == Kind::Satellites;
    let name = if orbital_view {
        "ORBITAL VIEW"
    } else {
        "WORLD AIRSPACE"
    };
    let line = theme::row(r, 0);
    theme::fill(buf, line, BAR);
    write(
        buf,
        line,
        &format!(" {name}   {}/{}", i + 1, total),
        bold(TEAL),
    );
    if r.width >= 37 {
        let pill = tour_pill_rect(r);
        let (tag, style) = if locked {
            ("[LOCK]", bold(theme::BASE).bg(AMBER))
        } else {
            ("[TOUR]", bold(TEAL).bg(BAR))
        };
        buf.set_style(pill, style);
        write(buf, pill, tag, style);
        theme::right(buf, line, &format!(" {:.1}x ", zoom), fg(TEXT));
    }
}
fn compact(buf: &mut Buffer, r: Rect, p: &Point, kind: Kind) {
    let value = if kind == Kind::Satellites {
        format!("ALT {:.1} km", p.value)
    } else {
        format!("{} m/s", speed(p))
    };
    let w = r.width.saturating_sub(value.len() as u16 + 2);
    theme::ellipsize(
        buf,
        Rect {
            width: w,
            ..row(r, 0)
        },
        &p.label,
        bold(AMBER),
    );
    theme::right(buf, row(r, 0), &value, fg(TEXT));
    let second = if let Some(o) = &p.orbit {
        format!(
            "#{}   {:.1} min   {:.1}° inc",
            o.norad,
            o.period_min,
            o.normal[2].clamp(-1., 1.).acos().to_degrees()
        )
    } else {
        let coord = format!("{:+.2}°   {:+.2}°", p.lat, p.lon);
        if let Some(a) = &p.aircraft
            && r.width >= 45
        {
            format!(
                "{coord}   ALT {} m   HDG {}°",
                number(a.altitude_m, 0),
                number(a.heading, 0)
            )
        } else {
            coord
        }
    };
    write(buf, row(r, 1), &second, fg(MUTED));
}
pub(crate) fn speed(p: &Point) -> String {
    match &p.aircraft {
        Some(a) => number(a.speed_ms, 1),
        None => format!("{:.1}", p.value),
    }
}
pub(crate) fn number(value: Option<f64>, digits: usize) -> String {
    value
        .map(|v| format!("{v:.digits$}"))
        .unwrap_or_else(|| "—".into())
}
fn observer_range(p: &Point, lat: f64, lon: f64) -> (f64, f64) {
    let observer = direction(lat, lon);
    let target = direction(p.lat, p.lon);
    let east = direction(0., lon + 90.);
    let north = cross(observer, east);
    let distance = EARTH_KM * dot(observer, target).clamp(-1., 1.).acos();
    let bearing = dot(target, east)
        .atan2(dot(target, north))
        .to_degrees()
        .rem_euclid(360.);
    (distance, bearing)
}

fn known(text: &str) -> &str {
    if text.trim().is_empty() {
        "—"
    } else {
        text.trim()
    }
}

fn details(buf: &mut Buffer, r: Rect, p: &Point, observer: (&str, f64, f64)) {
    let fallback = crate::model::Aircraft {
        speed_ms: Some(p.value),
        ..Default::default()
    };
    let a = p.aircraft.as_deref().unwrap_or(&fallback);
    let (distance, bearing) = observer_range(p, observer.1, observer.2);
    let emergency = matches!(a.squawk.trim(), "7500" | "7600" | "7700");
    let status = match a.on_ground {
        Some(true) => "ON GROUND",
        Some(false) => "AIRBORNE",
        None => "UNKNOWN",
    };
    let rate = a
        .baro_rate_fpm
        .map_or_else(|| "—".into(), |v| format!("{v:+.0} fpm"));
    let squawk = if emergency {
        format!("{} EMERGENCY", a.squawk)
    } else {
        known(&a.squawk).to_string()
    };
    // Combine shorter fields before sacrificing coordinates or observer range.
    let callsign = if r.height < 13 {
        format!("{}  {status}", known(&p.label))
    } else {
        known(&p.label).to_string()
    };
    let mut fields = vec![
        ("CALLSIGN", callsign),
        ("ICAO24 HEX", known(&a.icao).to_uppercase()),
        ("SQUAWK", squawk),
        (
            "TYPE / REG",
            format!("{} / {}", known(&a.aircraft_type), known(&a.registration)),
        ),
    ];
    if r.height < 14 {
        fields.push((
            "OP / CTY",
            format!("{} / {}", known(&a.operator), known(&a.country)),
        ));
    } else {
        fields.push(("OPERATOR", known(&a.operator).into()));
        fields.push(("COUNTRY", known(&a.country).into()));
    }
    fields.extend([
        (
            "BARO ALT",
            format!(
                "{} ft / {} m",
                number(a.altitude_m.map(|v| v / 0.3048), 0),
                number(a.altitude_m, 0)
            ),
        ),
        ("CLIMB/DESC", rate),
        (
            "GND SPEED",
            format!(
                "{} kt / {} km/h",
                number(a.speed_ms.map(|v| v * 3.6 / 1.852), 0),
                number(a.speed_ms.map(|v| v * 3.6), 0)
            ),
        ),
        ("HEADING", format!("{}°", number(a.heading, 0))),
    ]);
    if r.height >= 13 {
        fields.push(("STATUS", status.into()));
    }
    fields.extend([
        ("LAT / LON", format!("{:+.4}° {:+.4}°", p.lat, p.lon)),
        ("DIST / BRG", format!("{distance:.1} km / {bearing:05.1}°")),
        ("OBSERVER", observer.0.into()),
    ]);
    draw_dossier(buf, r, &fields, emergency);
}

fn draw_dossier(buf: &mut Buffer, r: Rect, fields: &[(&str, String)], emergency: bool) {
    write(buf, row(r, 0), "FLIGHT TELEMETRY DOSSIER", bold(MINT));
    let step = if r.height >= 32 { 2 } else { 1 };
    for (i, (label, value)) in fields.iter().enumerate() {
        let line = row(r, (i as u16 + 1) * step);
        let ink = match *label {
            "SQUAWK" if emergency => bold(CORAL),
            "CALLSIGN" => bold(AMBER),
            "STATUS" => bold(TEAL),
            _ => fg(TEXT),
        };
        write(buf, line, label, fg(MUTED));
        let value_area = Rect::new(
            line.x + 11,
            line.y,
            line.width.saturating_sub(11),
            line.height,
        );
        theme::ellipsize(buf, value_area, value, ink);
    }
}

pub(crate) fn country_position(country: &str) -> Option<(f64, f64)> {
    static POSITIONS: OnceLock<std::collections::BTreeMap<&str, (f64, f64)>> = OnceLock::new();
    POSITIONS
        .get_or_init(|| {
            include_str!("../assets/countries.txt")
                .lines()
                .filter_map(|line| {
                    let mut fields = line.split_ascii_whitespace();
                    Some((
                        fields.next()?,
                        (fields.next()?.parse().ok()?, fields.next()?.parse().ok()?),
                    ))
                })
                .collect()
        })
        .get(country)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_air_braille_matches_single_grid_with_moving_tracks() {
        let snapshots = std::collections::BTreeMap::new();
        let tracking = Tracking::default();
        let mut state = SceneState::demo_for_test(&snapshots, &tracking);
        let camera = Camera {
            lat: 52.0,
            lon: -70.0,
            zoom: 2.0,
        };
        let mut points = [Point::default(), Point::default()];
        let kp = 5.5;
        for kind in crate::map_proj::AirProjection::ALL {
            state.air_projection = kind;
            for step in 0..4 {
                let area = Rect::new(step, 2, 49, 18);
                state.ascii = step == 1;
                state.reduced_color = step == 3;
                points[0].lat = 52.0 + f64::from(step);
                points[0].lon = -70.0;
                let mut actual = Buffer::empty(area);
                let mut expected = Buffer::empty(area);
                air_braille_plot(&mut actual, area, &state, &points, 0, camera, kp);
                let mut grid = BrailleGrid::default();
                grid.begin(area);
                let proj = crate::map_proj::AirProj::new(
                    grid.width(),
                    grid.height(),
                    camera.lat,
                    camera.lon,
                    camera.zoom,
                    kind,
                );
                draw_air_base(&mut grid, &proj);
                if !state.reduced_color {
                    with_astro_overlays(state.clock, kp, |ov| {
                        draw_proj_poly_braille(&mut grid, &proj, &ov.term_ll, EDGE, 1);
                        for ring in &ov.aurora_ll {
                            draw_proj_poly_braille(&mut grid, &proj, ring, CORAL, 3);
                        }
                    });
                }
                air_proj_overlays(&mut grid, &proj, &points, 0);
                grid.paint(&mut expected, state.ascii, state.reduced_color);
                assert_eq!(actual, expected);
            }
        }
    }

    #[test]
    fn kitty_air_map_refreshes_moving_neighbors_without_retransmitting_an_unchanged_frame() {
        let caps = kitty::GpuCaps {
            mode: kitty::GpuMode::KittyDirect,
            cell_w: 10,
            cell_h: 20,
        };
        let area = Rect::new(0, 0, 32, 17);
        let mut points = vec![
            Point {
                lat: 37.6,
                lon: -122.3,
                ..Point::default()
            },
            Point {
                lat: 38.0,
                lon: -121.0,
                ..Point::default()
            },
        ];
        let camera = Camera {
            lat: 37.6,
            lon: -122.3,
            zoom: 1.4,
        };
        let frame = |points: &[Point]| {
            kitty::begin_frame(caps, false, false, false);
            let sig = map_overlay_key(points, 0, false);
            assert!(kitty::render_panel_raw(area, sig, |fb| {
                gpu::render_air_gpu(
                    fb,
                    points,
                    0,
                    camera,
                    crate::map_proj::AirProjection::Mercator,
                    1_791_072_000,
                    2.0,
                    1.0,
                );
            }));
            let mut wire = Vec::new();
            kitty::flush_pending(&mut wire).unwrap();
            wire
        };
        assert!(!frame(&points).is_empty());
        assert!(frame(&points).is_empty());
        points[1].lon -= 2.0;
        assert!(!frame(&points).is_empty());
        assert!(frame(&points).is_empty());
        let stable = map_overlay_key(&points, 0, false);
        points[0].aircraft = Some(std::sync::Arc::new(crate::model::Aircraft {
            heading: Some(0.0),
            ..Default::default()
        }));
        assert_ne!(stable, map_overlay_key(&points, 0, false));
        assert!(!frame(&points).is_empty());
        kitty::cleanup_on_exit(&mut std::io::sink());
    }

    #[test]
    fn orbit_cache_tracks_visible_geometry_and_space_weather_thresholds() {
        let orbit = crate::model::Orbit {
            norad: 1,
            normal: [0.0, 1.0, 0.0],
            eccentricity: [0.0; 3],
            semilatus_km: 6800.0,
            period_min: 94.0,
        };
        let mut points = vec![
            Point::default(),
            Point {
                orbit: Some(std::sync::Arc::new(orbit)),
                ..Point::default()
            },
        ];
        let a = map_overlay_key(&points, 0, true);
        points[1].value = 400.0;
        let b = map_overlay_key(&points, 0, true);
        assert_ne!(a, b);
        std::sync::Arc::make_mut(points[1].orbit.as_mut().unwrap()).normal = [1.0, 0.0, 0.0];
        assert_ne!(b, map_overlay_key(&points, 0, true));
        assert_ne!(astro_key(4.9), astro_key(5.0));
        assert_ne!(astro_key(0.0), astro_key(0.2));
    }

    #[test]
    #[ignore = "isolated map cache-key microbenchmark"]
    fn measure_map_overlay_signature_at_flight_feed_cap() {
        let points: Vec<_> = (0..4_000)
            .map(|i| Point {
                lat: 37.77 + f64::from(i % 80) * 0.02,
                lon: -122.42 + f64::from(i / 80) * 0.02,
                ..Point::default()
            })
            .collect();
        for _ in 0..5 {
            let start = std::time::Instant::now();
            for _ in 0..3_000 {
                std::hint::black_box(map_overlay_key(std::hint::black_box(&points), 0, false));
            }
            println!("{} ns/signature", start.elapsed().as_nanos() / 3_000);
        }
    }

    #[test]
    fn short_dossier_keeps_status_coordinates_and_observer_range() {
        let r = Rect::new(0, 0, 36, 12);
        let mut buf = Buffer::empty(r);
        let point = Point {
            label: "JET123".into(),
            aircraft: Some(
                crate::model::Aircraft {
                    on_ground: Some(false),
                    ..Default::default()
                }
                .into(),
            ),
            ..Default::default()
        };
        details(&mut buf, r, &point, ("Origin", 1.0, 0.0));
        let text: String = buf.content.iter().map(|c| c.symbol()).collect();
        for field in ["JET123", "AIRBORNE", "LAT / LON", "DIST / BRG"] {
            assert!(text.contains(field));
        }
    }

    #[test]
    fn dossier_highlights_emergency_and_converts_units() {
        let r = Rect::new(0, 0, 36, 18);
        for code in ["7500", "7600", "7700"] {
            let mut buf = Buffer::empty(r);
            let point = Point {
                lon: 1.0,
                aircraft: Some(
                    crate::model::Aircraft {
                        squawk: code.into(),
                        altitude_m: Some(3048.0),
                        speed_ms: Some(100.0),
                        baro_rate_fpm: Some(-250.0),
                        ..Default::default()
                    }
                    .into(),
                ),
                ..Default::default()
            };
            details(&mut buf, r, &point, ("Origin", 0.0, 0.0));
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(text.contains("EMERGENCY"));
            assert_eq!(buf[(11, 3)].fg, CORAL);
            assert!(text.contains("10000 ft / 3048 m"));
            assert!(text.contains("-250 fpm"));
            assert!(text.contains("194 kt / 360 km/h"));
            assert!(text.contains("111.2 km / 090.0°"));
        }
    }

    #[test]
    fn tracking_keeps_the_object_at_map_center_across_zoom_and_resize() {
        let points = [Point {
            lat: 78.2,
            lon: 179.8,
            value: 35_786.,
            ..Point::default()
        }];
        for area in [Rect::new(7, 3, 47, 15), Rect::new(11, 4, 76, 20)] {
            let center = Position::new(area.x + area.width / 2, area.y + area.height / 2);
            for zoom in [1., 2., 4., 8.] {
                let c = Camera {
                    lat: points[0].lat,
                    lon: points[0].lon,
                    zoom,
                };
                let mut grid = BrailleGrid::default();
                grid.begin(area);
                assert_eq!(air(&mut grid, &points, 0, c), Some(center));
                grid.begin(area);
                assert_eq!(orbital(&mut grid, &points, 0, c), Some(center));
            }
        }
    }

    #[test]
    fn zoom_wraps_date_line_and_orbit_plane_contains_target() {
        let mut grid = BrailleGrid::default();
        grid.begin(Rect::new(0, 0, 80, 20));
        let world = World::new(
            &grid,
            Camera {
                lat: 0.,
                lon: 179.,
                zoom: 4.,
            },
            Projection::Mercator,
        );
        assert!((world.xy(2., -179.).0 - world.xy(2., 179.).0 - 2. * world.sx).abs() < 1e-8);
        let p = crate::orbit::demo(1, 42, 70);
        let o = p.orbit.as_ref().unwrap();
        let d = direction(p.lat, p.lon);
        assert!(dot(d, o.normal).abs() < 1e-8);
        assert!((o.semilatus_km / (1. + dot(o.eccentricity, d)) - EARTH_KM - p.value).abs() < 1e-6);
    }

    fn threat_fixture(records: Vec<ThreatIp>) -> Indicators {
        Indicators {
            countries: std::collections::BTreeMap::from([
                ("RU".into(), 14usize),
                ("CN".into(), 9),
                ("DE".into(), 6),
                ("BR".into(), 4),
            ]),
            families: std::collections::BTreeMap::from([
                ("dns-amplification".into(), 30usize),
                ("ssh-bruteforce".into(), 20),
            ]),
            total: 50,
            online: 50,
            records,
            ..Indicators::default()
        }
    }

    fn threat_record(ip: &str, country: &str, vector: &str, asn: u64, sensors: u32) -> ThreatIp {
        ThreatIp {
            ip: ip.into(),
            country: country.into(),
            category: "B".into(),
            top_threat: vector.into(),
            asn,
            sensors,
            ..ThreatIp::default()
        }
    }

    fn flows_at(indicators: &Indicators, tick: u64) -> Vec<ThreatFlow> {
        let area = Rect::new(0, 0, 80, 20);
        let mut buf = Buffer::empty(area);
        threat_attack_map(
            &mut buf,
            area,
            indicators,
            ("Denver", 39.74, -104.99),
            tick,
            true,
        )
    }

    #[test]
    fn threat_attack_map_locks_ultrawide_aspect_and_animates_flows() {
        let locked = aspect_locked_map_rect(Rect::new(0, 0, 280, 30));
        assert!(locked.width < 140, "ultrawide map must stay aspect-locked");
        assert!(locked.x > 60, "locked map must be horizontally centered");
        let indicators = threat_fixture(Vec::new());
        for (w, h, ascii) in [(1, 1, false), (80, 20, true), (240, 40, false)] {
            let area = Rect::new(0, 0, w, h);
            let mut buf = Buffer::empty(area);
            let a = threat_attack_map(
                &mut buf,
                area,
                &indicators,
                ("Denver", 39.74, -104.99),
                20,
                ascii,
            );
            let b = threat_attack_map(
                &mut buf,
                area,
                &indicators,
                ("Denver", 39.74, -104.99),
                50,
                ascii,
            );
            if ascii {
                assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
            }
            if w >= 40 {
                assert_eq!(a.len(), 4);
                assert_ne!(a[0].phase, b[0].phase);
                assert!(a.iter().all(|flow| (0.0..=1.0).contains(&flow.phase)));
                assert!(a.iter().all(|flow| {
                    matches!(flow.status, "SYN" | "TRANSIT" | "INSPECT" | "DROP!")
                }));
            }
        }
    }

    #[test]
    fn threat_flows_extract_packet_metadata_and_rotate_sources() {
        let indicators = threat_fixture(vec![
            threat_record("203.0.113.7", "RU", "ms17-010-exploit", 12389, 5),
            threat_record("198.51.100.24", "RU", "ssh-bruteforce", 45090, 2),
        ]);
        let first = flows_at(&indicators, 20);
        let second = flows_at(&indicators, 100);
        assert_eq!(first[0].code, "RU");
        assert_eq!(first[0].src_ip, "203.0.113.7");
        assert_eq!(first[0].proto, "TCP/445");
        assert_eq!(first[0].pkt_bytes, 1024);
        assert_eq!(first[0].vector, "ms17-010-exploit");
        assert_eq!(first[0].asn, 12389);
        assert_eq!(first[0].sensors, 5);
        assert_eq!(second[0].src_ip, "198.51.100.24");
        assert_eq!(second[0].proto, "TCP/22");
        assert_eq!(second[0].pkt_bytes, 312);
    }

    #[test]
    fn threat_flows_fall_back_to_family_vectors_without_records() {
        let indicators = threat_fixture(Vec::new());
        let flows = flows_at(&indicators, 20);
        assert_eq!(flows[0].vector, "dns-amplification");
        assert_eq!(flows[0].proto, "UDP/53");
        assert_eq!(flows[0].pkt_bytes, 1232);
        assert_eq!(flows[0].src_ip, "-");
        assert_eq!(flows[0].asn, 0);
        assert_eq!(flows[0].sensors, 0);
        assert_eq!(flows[1].vector, "ssh-bruteforce");
        assert_eq!(flows[1].proto, "TCP/22");
    }

    #[test]
    fn network_flow_names_stay_operational() {
        let sources = [
            include_str!("maps.rs"),
            include_str!("maps/gpu.rs"),
            include_str!("threat_view.rs"),
        ];
        let retired = [
            concat!("ball", "istic"),
            concat!("apo", "gee"),
            concat!("term", "inal"),
            concat!("imp", "act!"),
            concat!("bo", "ost"),
            concat!("war", "head"),
            concat!("ic", "bm"),
        ];
        for source in sources {
            let lower = source.to_ascii_lowercase();
            for word in retired {
                assert!(!lower.contains(word), "retired term present: {word}");
            }
        }
    }
}
