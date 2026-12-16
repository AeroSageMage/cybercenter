//! `3D GLOBE` — Translucent Fresnel 3D Holographic Weather Earth engine.
//! Renders a cached Fresnel glass planet with shaded landmasses, solar day/night
//! terminator, ghosted back-hemisphere coastlines, 177 country borders, glowing
//! front coastlines, spherical RainViewer precipitation wrap, 3D tangent-plane
//! Coriolis hurricane spirals, lifted 3D storm tracks & 72h forecast cones, and
//! a rotating planetary meridian Doppler sweep.
use super::{
    RadarCtrl, landmarks,
    storm::{Focus, forecast_points, heading_and_speed, storm_accent_rgb, wind_rgb, wrap_lon},
    vortex::{
        VortexParams, blend_pixel, blend_precip_block, draw_dashed_line, fbm3, fuse_dbz, is_land,
        lerp_rgb, lookup_dbz, report_grid_sig, sample_global_radar_dbz, sample_local_radar_dbz,
        sample_vortex_dbz,
    },
};
use crate::{
    global_threats::borders,
    holo::{
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        palette_hash, pool, sig_hash,
    },
    maps::{Globe, coasts_lod, globe_coast_rings, globe_graticule_rings, gpu},
    model::{Cyclone, RadarReport},
    orbit::{Vec3, add, cross, direction, dot, scale},
    palette::Palette,
    scenes::SceneState,
    theme,
};
use std::{cell::RefCell, f64::consts::TAU, sync::Arc};

const EARTH_NM: f64 = 3440.065;
const TRACK_LIFT: f64 = 1.008;

#[derive(Clone, Copy)]
pub(crate) struct GlobeCam {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
}

#[derive(Clone, Copy)]
struct TangentFrame {
    n: Vec3,
    east: Vec3,
    north: Vec3,
}

impl TangentFrame {
    fn from_lat_lon(lat: f64, lon: f64) -> Self {
        let n = direction(lat, lon);
        let east = direction(0.0, lon + 90.0);
        let north = cross(n, east);
        Self { n, east, north }
    }

    fn ring_pt(self, theta: f64, ang: f64, lift: f64) -> Vec3 {
        let (sa, ca) = ang.sin_cos();
        let (st, ct) = theta.sin_cos();
        let tang = add(scale(self.east, ca), scale(self.north, sa));
        let unit = add(scale(self.n, ct), scale(tang, st));
        scale(unit, lift)
    }
}

/// Computes the 3D Globe camera pose combining storm focus + interactive OrbitCamera drag/zoom.
pub(crate) fn compute_globe_cam(focus: &Focus, ctrl: RadarCtrl, state: &SceneState) -> GlobeCam {
    let (base_lat, base_lon) = if focus.has_cyclone {
        (focus.cam_lat, focus.cam_lon)
    } else {
        (
            16.0 + 10.0 * (state.tick as f64 * 0.008).sin(),
            wrap_lon(focus.cam_lon + (state.tick % 10_800) as f64 * 0.25),
        )
    };
    let lat = (base_lat + f64::from(state.camera.pitch_off).to_degrees()).clamp(-82.0, 82.0);
    let lon = wrap_lon(base_lon - f64::from(state.camera.yaw_off).to_degrees());
    let zoom = (ctrl.zoom_factor() * f64::from(state.camera.zoom)).clamp(0.68, 2.5);
    GlobeCam { lat, lon, zoom }
}

pub(crate) fn build_globe(safe_w: f64, fb_h: f64, cam: GlobeCam) -> Globe {
    let mut g = Globe::centered(safe_w, fb_h, cam.lat, cam.lon, 1.0);
    let extent = safe_w.min(fb_h).max(1.0);
    g.radius = (extent * 0.405 * cam.zoom).max(4.0);
    g
}

/// Renders the `3D GLOBE` Fresnel holographic weather Earth into `fb`.
/// Returns the active cyclone eye pixel (if front-facing) for the Orbital PIP pointer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_globe_gpu(
    fb: &mut PixelFb,
    safe_w: usize,
    report: Option<&RadarReport>,
    focus: &Focus,
    cam: GlobeCam,
    clock: u64,
    tick: u64,
    has_pip: bool,
) -> Option<(f32, f32)> {
    let globe = build_globe(safe_w as f64, fb.h as f64, cam);
    let segs = paint_cached_globe_backdrop(fb, &globe, safe_w, cam, clock);
    let cyclones = report.map_or(&[][..], |r| r.cyclones.as_slice());
    if report.is_some_and(|r| !r.global_grid.is_empty()) {
        composite_globe_precip(fb, &globe, cam, report, tick);
    }
    composite_globe_vortices(fb, &globe, cyclones, tick);
    if !cyclones.is_empty() || report.is_some_and(|r| !r.global_grid.is_empty()) {
        draw_front_coasts(fb, &segs, 0.30, 0.0);
    }
    draw_meridian_sweep(fb, &globe, tick);
    draw_globe_overlays(fb, &globe, cyclones, focus, tick, has_pip)
}

fn paint_cached_globe_backdrop(
    fb: &mut PixelFb,
    g: &Globe,
    safe_w: usize,
    cam: GlobeCam,
    clock: u64,
) -> Arc<[[f32; 4]]> {
    let key = BackdropKey {
        tag: 721,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: palette_hash(theme::pal()),
        params: sig_hash(&[
            safe_w as u64,
            cam.lat.to_bits(),
            cam.lon.to_bits(),
            cam.zoom.to_bits(),
            clock / 60,
        ]),
    };
    cache::get_or_render_with_segs(fb, key, false, |fb, segs| {
        render_globe_backdrop_fresh(fb, g, safe_w, cam.zoom, clock, segs);
    })
}

fn render_globe_backdrop_fresh(
    fb: &mut PixelFb,
    g: &Globe,
    safe_w: usize,
    zoom: f64,
    clock: u64,
    segs: &mut Vec<[f32; 4]>,
) {
    let pal = theme::pal();
    fb.fill_bg(color_rgb(pal.panel));
    fill_weather_sphere(fb, g, clock, pal);
    draw_back_coasts(fb, g, pal);
    draw_globe_graticule(fb, g, pal);
    draw_globe_borders(fb, g, pal);
    project_front_coasts(g, zoom, segs);
    draw_front_coasts(fb, segs, 0.88, 0.75);
    draw_globe_bezel(fb, g, pal);
    landmarks::draw_landmarks_3d_gpu(fb, g, safe_w);
}

#[derive(Clone, Copy)]
struct SphereColors {
    ocean: [u8; 3],
    land: [u8; 3],
    night: [u8; 3],
    dusk: [u8; 3],
    rim: [u8; 3],
    prim: [u8; 3],
}

fn fill_weather_sphere(fb: &mut PixelFb, g: &Globe, clock: u64, pal: Palette) {
    let sun = crate::astro::subsolar_vec(clock);
    let sun_b = (
        dot(g.east, sun) as f32,
        dot(g.north, sun) as f32,
        dot(g.front, sun) as f32,
    );
    let night = color_rgb(pal.night_bg);
    let cols = SphereColors {
        ocean: night,
        land: lerp_rgb(night, color_rgb(pal.edge), 0.42),
        night,
        dusk: lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.warn), 0.28),
        rim: color_rgb(pal.secondary),
        prim: color_rgb(pal.primary),
    };
    let (cx, cy, r) = (g.center.0 as f32, g.center.1 as f32, g.radius as f32);
    let inv = 1.0 / r.max(1.0);
    let y1 = ((cy + r).ceil() as usize).min(fb.h);
    let y0 = ((cy - r).floor().max(0.0) as usize).min(y1);
    let (w, stride) = (fb.w, fb.w * 4);
    pool::par_rows_mut(
        &mut fb.rgba[y0 * stride..y1 * stride],
        stride,
        1,
        24,
        move |start, stripe| {
            for (i, row) in stripe.chunks_mut(stride).enumerate() {
                let j = y0 + start + i;
                let dy = (j as f32 + 0.5 - cy) * inv;
                let half = r * (1.0 - dy * dy).max(0.0).sqrt();
                let x0 = ((cx - half).floor().max(0.0) as usize).min(w);
                let x1 = ((cx + half).ceil() as usize).min(w);
                let scan = if (j & 3) == 0 { 0.94 } else { 1.0 };
                let pixels = &mut row.as_chunks_mut::<4>().0[x0..x1];
                for (k, px) in pixels.iter_mut().enumerate() {
                    let dx = ((x0 + k) as f32 + 0.5 - cx) * inv;
                    let d2 = (dx * dx + dy * dy).min(1.0);
                    let [r, g, b] = eval_sphere_texel(g, dx, dy, d2, scan, sun_b, cols);
                    *px = [r, g, b, 255];
                }
            }
        },
    );
}

#[inline(always)]
fn sphere_vec(g: &Globe, dx: f32, dy: f32, nz: f32) -> Vec3 {
    let (ex, ny, fz) = (f64::from(dx), f64::from(-dy), f64::from(nz));
    [
        g.front[0] * fz + g.east[0] * ex + g.north[0] * ny,
        g.front[1] * fz + g.east[1] * ex + g.north[1] * ny,
        g.front[2] * fz + g.east[2] * ex + g.north[2] * ny,
    ]
}

#[inline(always)]
fn vec3_to_latlon(v: Vec3) -> (f64, f64) {
    (
        v[2].clamp(-1.0, 1.0).asin().to_degrees(),
        v[1].atan2(v[0]).to_degrees(),
    )
}

#[inline(always)]
fn eval_sphere_texel(
    g: &Globe,
    dx: f32,
    dy: f32,
    d2: f32,
    scan: f32,
    sun_b: (f32, f32, f32),
    cols: SphereColors,
) -> [u8; 3] {
    let nz = (1.0 - d2).max(0.0).sqrt();
    let v = sphere_vec(g, dx, dy, nz);
    let (lat, lon) = vec3_to_latlon(v);
    let mut base = if is_land(lat, lon) {
        cols.land
    } else {
        cols.ocean
    };
    let sun_dot = dx * sun_b.0 - dy * sun_b.1 + nz * sun_b.2;
    if sun_dot < 0.08 {
        let t = ((0.08 - sun_dot) * 5.2).clamp(0.0, 1.0);
        let dusk_t = t * (1.0 - t) * 0.60;
        base = lerp_rgb(base, cols.night, t * 0.28);
        base = lerp_rgb(base, cols.dusk, dusk_t);
    }
    let d4 = d2 * d2;
    let rim_glow = (0.04 + 0.35 * d4 * d2 + 0.05 * (1.0 - dy)).clamp(0.0, 0.74);
    let spec = (d4 * d4 * 0.24).clamp(0.0, 0.28);
    let inv = 1.0 - rim_glow;
    [
        ((f32::from(base[0]) * inv
            + f32::from(cols.rim[0]) * rim_glow
            + f32::from(cols.prim[0]) * spec)
            * scan)
            .min(255.0) as u8,
        ((f32::from(base[1]) * inv
            + f32::from(cols.rim[1]) * rim_glow
            + f32::from(cols.prim[1]) * spec)
            * scan)
            .min(255.0) as u8,
        ((f32::from(base[2]) * inv
            + f32::from(cols.rim[2]) * rim_glow
            + f32::from(cols.prim[2]) * spec)
            * scan)
            .min(255.0) as u8,
    ]
}

fn draw_globe_bezel(fb: &mut PixelFb, g: &Globe, pal: Palette) {
    let (cx, cy, r) = (g.center.0 as f32, g.center.1 as f32, g.radius as f32);
    let rim = color_rgb(pal.secondary);
    let prim = color_rgb(pal.primary);
    let edge = color_rgb(pal.edge);
    fb.ring_aa(cx, cy, r, rim, 0.76, 2.2, 0.94, true);
    fb.ring_aa(cx, cy, r * 1.058, edge, 0.50, 0.0, 0.58, false);
    if r < 24.0 {
        return;
    }
    for k in 0_u32..72 {
        let (s, c) = (f64::from(k) * TAU / 72.0).sin_cos();
        let (cf, sf) = (c as f32, s as f32);
        let cardinal = k.is_multiple_of(18);
        let major = k.is_multiple_of(6);
        let outer = if cardinal {
            1.138
        } else if major {
            1.112
        } else {
            1.080
        };
        let col = if cardinal { prim } else { rim };
        let alpha = if cardinal { 0.82 } else { 0.46 };
        fb.line_aa(
            (cx + cf * r * 1.045, cy + sf * r * 1.045),
            (cx + cf * r * outer, cy + sf * r * outer),
            col,
            0.50,
            0.0,
            alpha,
            false,
        );
    }
}

/// Faint translucent back-hemisphere coastlines for glass holographic X-ray depth.
fn draw_back_coasts(fb: &mut PixelFb, g: &Globe, pal: Palette) {
    let col = color_rgb(pal.grid);
    for (center, sin_rad, pts) in globe_coast_rings() {
        if dot(*center, g.front) > *sin_rad + 0.04 {
            continue;
        }
        let mut prev: Option<(f32, f32)> = None;
        for &v in pts {
            if dot(v, g.front) >= 0.0 {
                prev = None;
                continue;
            }
            let p = (
                (g.center.0 + dot(v, g.east) * g.radius) as f32,
                (g.center.1 - dot(v, g.north) * g.radius) as f32,
            );
            if let Some(a) = prev {
                if (p.0 - a.0).abs() + (p.1 - a.1).abs() < 1.8 {
                    continue;
                }
                fb.line_aa(a, p, col, 0.44, 0.0, 0.13, false);
            }
            prev = Some(p);
        }
    }
}

fn draw_globe_graticule(fb: &mut PixelFb, g: &Globe, pal: Palette) {
    let grid_col = color_rgb(pal.grid);
    for ring in globe_graticule_rings() {
        gpu::draw_globe_path(
            fb,
            g,
            ring.iter().copied(),
            grid_col,
            0.45,
            0.0,
            0.44,
            false,
        );
    }
}

fn draw_globe_borders(fb: &mut PixelFb, g: &Globe, pal: Palette) {
    let col = lerp_rgb(color_rgb(pal.edge), color_rgb(pal.secondary), 0.22);
    for ring in borders::all() {
        if dot(ring.center, g.front) < -ring.sin_rad - 0.02 {
            continue;
        }
        gpu::draw_globe_path(fb, g, ring.xyz.iter().copied(), col, 0.45, 0.0, 0.42, false);
    }
}

// Match gpu::draw_globe_path, including retaining the last accepted
// vertex across short edges and breaking the stroke at the horizon.
fn project_front_coasts(g: &Globe, zoom: f64, segs: &mut Vec<[f32; 4]>) {
    for coast in coasts_lod((g.center.0 * 2.0) as usize, zoom) {
        if dot(coast.center, g.front) < -coast.sin_rad - 0.02 {
            continue;
        }
        let mut prev: Option<(f32, f32)> = None;
        for v in &coast.verts {
            let Some(p) = g.project(v.xyz) else {
                prev = None;
                continue;
            };
            let pf = (p.0 as f32, p.1 as f32);
            if let Some(a) = prev {
                if (pf.0 - a.0).abs() + (pf.1 - a.1).abs() < 1.1 {
                    continue;
                }
                segs.push([a.0, a.1, pf.0, pf.1]);
            }
            prev = Some(pf);
        }
    }
}

fn draw_front_coasts(fb: &mut PixelFb, segs: &[[f32; 4]], alpha: f32, glow: f32) {
    let pal = theme::pal();
    let col = lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.primary), 0.14);
    for &[x0, y0, x1, y1] in segs {
        fb.line_aa((x0, y0), (x1, y1), col, 0.55, glow, alpha, false);
    }
}

struct ActiveCell3D {
    x: u16,
    base: f32,
    lat_f: f32,
    lon_f: f32,
    limb: f32,
}

#[derive(Default)]
struct PrecipCache3D {
    key: Option<[u64; 8]>,
    y0: usize,
    end: usize,
    // Separate vectors allow parallel rebuilds when the camera moves.
    rows: Vec<Vec<ActiveCell3D>>,
}

impl PrecipCache3D {
    fn prepare(&mut self, fb: &PixelFb, g: &Globe, cam: GlobeCam, report: Option<&RadarReport>) {
        let key = [
            fb.w as u64,
            fb.h as u64,
            g.center.0.to_bits(),
            g.center.1.to_bits(),
            g.radius.to_bits(),
            cam.lat.to_bits(),
            cam.lon.to_bits(),
            report_grid_sig(report),
        ];
        if self.key == Some(key) {
            return;
        }
        let (cy, r) = (g.center.1 as f32, g.radius as f32);
        let y1 = ((cy + r).ceil() as usize).min(fb.h);
        let y0 = ((cy - r).floor().max(0.0) as usize).min(y1);
        self.y0 = y0;
        // Last block can paint up to two rows beyond the sphere.
        self.end = (y0 + (y1 - y0).next_multiple_of(3)).min(fb.h);
        self.rows.resize_with((y1 - y0).div_ceil(3), Vec::new);
        pool::par_slices_mut(&mut self.rows, |i, row| {
            row.clear();
            cache_globe_row(row, g, fb.w, y0 + i * 3, report);
        });
        self.key = Some(key);
    }
}

fn cache_globe_row(
    row: &mut Vec<ActiveCell3D>,
    g: &Globe,
    w: usize,
    y: usize,
    report: Option<&RadarReport>,
) {
    let (cx, cy, r) = (g.center.0 as f32, g.center.1 as f32, g.radius as f32);
    let inv = 1.0 / r.max(1.0);
    let dy = (y as f32 + 1.5 - cy) * inv;
    let dy2 = dy * dy;
    if dy2 >= 1.0 {
        return;
    }
    let half = r * (1.0 - dy2).sqrt();
    let x0 = (cx - half).floor().max(0.0) as usize;
    let x1 = ((cx + half).ceil() as usize).min(w);
    for x in (x0..x1).step_by(3) {
        let dx = (x as f32 + 1.5 - cx) * inv;
        let d2 = dx * dx + dy2;
        if d2 >= 0.995 {
            continue;
        }
        let nz = (1.0 - d2).sqrt();
        let (lat, lon) = vec3_to_latlon(sphere_vec(g, dx, dy, nz));
        let base = sample_global_radar_dbz(report, lat, lon);
        if base > 11.4 {
            row.push(ActiveCell3D {
                x: x as u16,
                base,
                lat_f: lat as f32,
                lon_f: lon as f32,
                limb: (nz * 1.85).clamp(0.18, 1.0),
            });
        }
    }
}

/// Wraps global RainViewer Doppler precipitation directly onto the 3D sphere.
fn composite_globe_precip(
    fb: &mut PixelFb,
    g: &Globe,
    cam: GlobeCam,
    report: Option<&RadarReport>,
    tick: u64,
) {
    thread_local! {
        static CACHE: RefCell<PrecipCache3D> = RefCell::default();
    }
    let drift = tick as f32 * 0.004;
    let stride = fb.w * 4;
    CACHE.with_borrow_mut(|cache| {
        cache.prepare(fb, g, cam, report);
        pool::par_rows_mut(
            &mut fb.rgba[cache.y0 * stride..cache.end * stride],
            stride,
            3,
            24,
            |start, stripe| {
                for (i, rows) in stripe.chunks_mut(3 * stride).enumerate() {
                    for cell in &cache.rows[start / 3 + i] {
                        let detail = fbm3(cell.lon_f * 0.08 - drift, cell.lat_f * 0.08, 409) - 0.5;
                        let (rgb, a_u8) = lookup_dbz((cell.base + detail * 9.0).clamp(0.0, 72.0));
                        let alpha = ((f32::from(a_u8) * 0.66 * cell.limb) as u32).min(255);
                        blend_precip_block(rows, stride, usize::from(cell.x), rgb, alpha);
                    }
                }
            },
        );
    });
}

/// Evaluates Coriolis-accurate hurricane spirals directly on the curved 3D sphere surface.
fn composite_globe_vortices(fb: &mut PixelFb, g: &Globe, cyclones: &[Cyclone], tick: u64) {
    for c in cyclones {
        let frame = TangentFrame::from_lat_lon(c.lat, c.lon);
        if dot(frame.n, g.front) < -0.15 {
            continue;
        }
        let params = VortexParams::from_cyclone(c, tick);
        render_globe_vortex(fb, g, c, frame, &params);
    }
}

struct TangentProjection<'a> {
    globe: &'a Globe,
    frame: TangentFrame,
    matrix: [Vec3; 3],
}

impl<'a> TangentProjection<'a> {
    fn new(globe: &'a Globe, frame: TangentFrame) -> Self {
        let matrix = [frame.n, frame.east, frame.north].map(|axis| {
            [
                dot(globe.east, axis),
                dot(globe.north, axis),
                dot(globe.front, axis),
            ]
        });
        Self {
            globe,
            frame,
            matrix,
        }
    }

    #[inline(always)]
    fn offsets(&self, (dx, dy, nz): (f32, f32, f32)) -> Option<(f32, f32)> {
        let screen = [f64::from(dx), f64::from(-dy), f64::from(nz)];
        let facing = dot(screen, self.matrix[0]);
        // Regrouping two three-term dot products can move a rounding tie.
        // All input components are bounded by one. Allow 64 ulps at unity
        // for both evaluation orders, including the final distance scaling.
        const ERR: f64 = 64.0 * f64::EPSILON;
        if facing < 0.78 - ERR {
            return None;
        }
        let x = dot(screen, self.matrix[1]) * EARTH_NM;
        let y = dot(screen, self.matrix[2]) * EARTH_NM;
        let ambiguous = |nm: f64| (nm - ERR * EARTH_NM) as f32 != (nm + ERR * EARTH_NM) as f32;
        if facing <= 0.78 + ERR || ambiguous(x) || ambiguous(y) {
            return self.exact_offsets(dx, dy, nz);
        }
        Some((x as f32, y as f32))
    }

    #[cold]
    fn exact_offsets(&self, dx: f32, dy: f32, nz: f32) -> Option<(f32, f32)> {
        let v = sphere_vec(self.globe, dx, dy, nz);
        if dot(v, self.frame.n) < 0.78 {
            return None;
        }
        Some((
            (dot(v, self.frame.east) * EARTH_NM) as f32,
            (dot(v, self.frame.north) * EARTH_NM) as f32,
        ))
    }
}

fn render_globe_vortex(
    fb: &mut PixelFb,
    g: &Globe,
    c: &Cyclone,
    frame: TangentFrame,
    params: &VortexParams,
) {
    let raw_r = (f64::from(params.storm_r_nm) * 1.40 / EARTH_NM) * g.radius;
    let target_r = raw_r.max(24.0);
    let nm_scale = (raw_r / target_r).clamp(0.42, 1.0) as f32;
    let projection = TangentProjection::new(g, frame);
    let cx_px = g.center.0 + projection.matrix[0][0] * g.radius;
    let cy_px = g.center.1 - projection.matrix[0][1] * g.radius;
    let pad = target_r * 1.18 + 3.0;
    let x0 = ((cx_px - pad).floor().max(0.0) as usize).min(fb.w);
    let y0 = ((cy_px - pad).floor().max(0.0) as usize).min(fb.h);
    let x1 = ((cx_px + pad).ceil().max(0.0) as usize).min(fb.w);
    let y1 = ((cy_px + pad).ceil().max(0.0) as usize).min(fb.h);
    let (gcx, gcy, inv_r) = (
        g.center.0 as f32,
        g.center.1 as f32,
        1.0 / (g.radius as f32).max(1.0),
    );
    let stride = fb.w * 4;
    pool::par_rows_mut(
        &mut fb.rgba[y0 * stride..y1 * stride],
        stride,
        1,
        12,
        |start, stripe| {
            for (i, row) in stripe.chunks_mut(stride).enumerate() {
                let y = y0 + start + i;
                let dy = (y as f32 + 0.5 - gcy) * inv_r;
                let dy2 = dy * dy;
                if dy2 >= 1.0 {
                    continue;
                }
                let pixels = &mut row.as_chunks_mut::<4>().0[x0..x1];
                for (k, px) in pixels.iter_mut().enumerate() {
                    let dx = ((x0 + k) as f32 + 0.5 - gcx) * inv_r;
                    let d2 = dx * dx + dy2;
                    if d2 >= 0.996 {
                        continue;
                    }
                    let nz = (1.0 - d2).sqrt();
                    paint_globe_vortex_px(px, &projection, (dx, dy, nz), c, params, nm_scale);
                }
            }
        },
    );
}

#[inline(always)]
fn paint_globe_vortex_px(
    px: &mut [u8; 4],
    projection: &TangentProjection<'_>,
    dn: (f32, f32, f32),
    c: &Cyclone,
    params: &VortexParams,
    nm_scale: f32,
) {
    let Some((x, y)) = projection.offsets(dn) else {
        return;
    };
    let (dx_nm, dy_nm) = (x * nm_scale, y * nm_scale);
    let dbz = fuse_dbz(
        sample_vortex_dbz(params, dx_nm, dy_nm),
        sample_local_radar_dbz(c, params.grid_side, dx_nm, dy_nm),
    );
    if dbz >= 11.5 {
        let (rgb, a_u8) = lookup_dbz(dbz);
        let limb = (dn.2 * 2.1).clamp(0.22, 1.0);
        blend_pixel(px, rgb, (f32::from(a_u8) * 0.92 * limb) as u32);
    }
}

fn draw_meridian_sweep(fb: &mut PixelFb, g: &Globe, tick: u64) {
    let pal = theme::pal();
    let prim = color_rgb(pal.primary);
    let sec = color_rgb(pal.secondary);
    let lead_lon = wrap_lon(((tick * 2) % 360) as f64 - 180.0);
    for &(lag_deg, alpha, hw, glow) in &[
        (18.0_f64, 0.12_f32, 0.44_f32, 0.0_f32),
        (11.0, 0.20, 0.46, 0.0),
        (5.0, 0.34, 0.50, 0.6),
        (0.0, 0.72, 0.60, 1.6),
    ] {
        let lon = wrap_lon(lead_lon - lag_deg);
        let col = if lag_deg == 0.0 { prim } else { sec };
        let pts = (-82..=82)
            .step_by(4)
            .map(|lat| scale(direction(f64::from(lat), lon), 1.003));
        gpu::draw_globe_path(fb, g, pts, col, hw, glow, alpha, lag_deg == 0.0);
    }
}

fn draw_globe_overlays(
    fb: &mut PixelFb,
    g: &Globe,
    cyclones: &[Cyclone],
    focus: &Focus,
    tick: u64,
    has_pip: bool,
) -> Option<(f32, f32)> {
    let pal = theme::pal();
    let mut active_px = None;
    for (idx, c) in cyclones.iter().enumerate() {
        let is_active = focus.has_cyclone && idx == focus.idx;
        draw_globe_track(fb, g, c, is_active);
        if is_active {
            draw_globe_forecast_cone(fb, g, c, tick);
        }
        let v = direction(c.lat, c.lon);
        let z = dot(v, g.front);
        if z <= 0.02 {
            continue;
        }
        if let Some(p) = g.project(scale(v, TRACK_LIFT)) {
            let pf = (p.0 as f32, p.1 as f32);
            let accent = storm_accent_rgb(c, pal);
            fb.pixel_blip(
                pf.0,
                pf.1,
                accent,
                color_rgb(pal.text),
                if is_active { 2 } else { 1 },
            );
            if is_active {
                draw_globe_eye_beacon(fb, g, c, pf, accent, tick, has_pip);
                active_px = Some(pf);
            }
        }
    }
    active_px
}

fn draw_globe_track(fb: &mut PixelFb, g: &Globe, c: &Cyclone, active: bool) {
    if c.track.is_empty() {
        return;
    }
    let pal = theme::pal();
    let (hw, alpha) = if active { (0.80, 0.92) } else { (0.50, 0.48) };
    let mut prev: Option<Vec3> = None;
    for pt in &c.track {
        let cur = scale(direction(pt.lat, pt.lon), TRACK_LIFT);
        let col = wind_rgb(pt.wind_kt, pal);
        if let Some(a) = prev {
            gpu::draw_globe_path(fb, g, [a, cur].into_iter(), col, hw, 0.6, alpha, false);
        }
        if active
            && dot(cur, g.front) > 0.04
            && let Some(p) = g.project(cur)
        {
            fb.pixel_blip(p.0 as f32, p.1 as f32, col, color_rgb(pal.text), 2);
        }
        prev = Some(cur);
    }
    if let Some(last) = prev {
        let eye = scale(direction(c.lat, c.lon), TRACK_LIFT);
        gpu::draw_globe_path(
            fb,
            g,
            [last, eye].into_iter(),
            wind_rgb(c.wind_kt, pal),
            0.85,
            0.7,
            alpha,
            false,
        );
    }
}

fn project_front_lifted(g: &Globe, lat: f64, lon: f64) -> Option<(f32, f32)> {
    let v = scale(direction(lat.clamp(-84.0, 84.0), wrap_lon(lon)), TRACK_LIFT);
    if dot(v, g.front) <= 0.04 {
        return None;
    }
    g.project(v).map(|p| (p.0 as f32, p.1 as f32))
}

fn draw_opt_dashed(
    fb: &mut PixelFb,
    a: Option<(f32, f32)>,
    b: Option<(f32, f32)>,
    col: [u8; 3],
    alpha: f32,
) {
    if let (Some(p0), Some(p1)) = (a, b) {
        draw_dashed_line(fb, p0, p1, col, 4.0, 3.0, alpha);
    }
}

fn draw_globe_forecast_cone(fb: &mut PixelFb, g: &Globe, c: &Cyclone, tick: u64) {
    let pal = theme::pal();
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    let (hdg, _) = heading_and_speed(c);
    let (ps, pc) = (hdg + 90.0).to_radians().sin_cos();
    let fpts = forecast_points(c);
    let nodes = [(c.lat, c.lon, 14.0), fpts[0], fpts[1], fpts[2]];
    let mut prev = (None, None, None);
    let pulse = 0.55 + 0.35 * ((tick as f32) * 0.10).sin();
    for (idx, &(lat, lon, err_nm)) in nodes.iter().enumerate() {
        let cos_lat = lat.to_radians().cos().abs().max(0.22);
        let d_lat = (err_nm / 60.0) * pc;
        let d_lon = ((err_nm / 60.0) * ps) / cos_lat;
        let cp = project_front_lifted(g, lat, lon);
        let lp = project_front_lifted(g, lat + d_lat, lon + d_lon);
        let rp = project_front_lifted(g, lat - d_lat, lon - d_lon);
        draw_opt_dashed(fb, prev.0, cp, white, 0.65);
        draw_opt_dashed(fb, prev.1, lp, warn, 0.72);
        draw_opt_dashed(fb, prev.2, rp, warn, 0.72);
        if idx > 0
            && let Some(p) = cp
        {
            fb.ring_aa(p.0, p.1, 2.8, warn, 0.55, 0.5, pulse, true);
            fb.dot_glow(p.0, p.1, white, 0.85, 1.3, 0.90, true);
        }
        prev = (cp, lp, rp);
    }
}

fn draw_globe_eye_beacon(
    fb: &mut PixelFb,
    g: &Globe,
    c: &Cyclone,
    eye: (f32, f32),
    accent: [u8; 3],
    tick: u64,
    has_pip: bool,
) {
    let pal = theme::pal();
    let frame = TangentFrame::from_lat_lon(c.lat, c.lon);
    let phase = (tick % 48) as f64 / 48.0;
    let ring_theta = 0.028 + phase * 0.095;
    let pts = (0..=36).map(|k| frame.ring_pt(ring_theta, f64::from(k) * TAU / 36.0, TRACK_LIFT));
    gpu::draw_globe_path(
        fb,
        g,
        pts,
        accent,
        0.60,
        0.9,
        (1.0 - phase as f32) * 0.90,
        true,
    );
    let phase2 = ((tick + 24) % 48) as f64 / 48.0;
    let pts2 = (0..=36).map(|k| {
        frame.ring_pt(
            0.024 + phase2 * 0.088,
            f64::from(k) * TAU / 36.0,
            TRACK_LIFT,
        )
    });
    gpu::draw_globe_path(
        fb,
        g,
        pts2,
        color_rgb(pal.warn),
        0.50,
        0.0,
        (1.0 - phase2 as f32) * 0.65,
        false,
    );
    if !has_pip {
        fb.draw_target_reticle(eye.0, eye.1, color_rgb(pal.text), accent, 10.0, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uncached_precip(fb: &mut PixelFb, g: &Globe, report: &RadarReport, tick: u64) {
        let (cx, cy, r) = (g.center.0 as f32, g.center.1 as f32, g.radius as f32);
        let inv = 1.0 / r.max(1.0);
        let drift = tick as f32 * 0.004;
        let y1 = ((cy + r).ceil() as usize).min(fb.h);
        let y0 = (cy - r).floor().max(0.0) as usize;
        for y in (y0..y1).step_by(3) {
            let dy = (y as f32 + 1.5 - cy) * inv;
            if dy * dy >= 1.0 {
                continue;
            }
            let half = r * (1.0 - dy * dy).sqrt();
            let x0 = (cx - half).floor().max(0.0) as usize;
            let x1 = ((cx + half).ceil() as usize).min(fb.w);
            for x in (x0..x1).step_by(3) {
                let dx = (x as f32 + 1.5 - cx) * inv;
                let d2 = dx * dx + dy * dy;
                if d2 >= 0.995 {
                    continue;
                }
                let nz = (1.0 - d2).sqrt();
                let (lat, lon) = vec3_to_latlon(sphere_vec(g, dx, dy, nz));
                let base = sample_global_radar_dbz(Some(report), lat, lon);
                if base <= 11.4 {
                    continue;
                }
                let detail = fbm3(lon as f32 * 0.08 - drift, lat as f32 * 0.08, 409) - 0.5;
                let (rgb, a) = lookup_dbz((base + detail * 9.0).clamp(0.0, 72.0));
                let limb = (nz * 1.85).clamp(0.18, 1.0);
                fb.blend_block_u8(x, y, 3, rgb, (f32::from(a) * 0.66 * limb) as u32);
            }
        }
    }

    #[test]
    fn globe_cache_matches_uncached_across_ticks_pose_and_grid_changes() {
        let mut report = RadarReport {
            global_w: 16,
            global_h: 8,
            global_grid: (0..128)
                .map(|i| if i % 4 == 0 { (i * 17) as u8 } else { 0 })
                .collect(),
            ..Default::default()
        };
        let mut actual = PixelFb::default();
        let mut expected = PixelFb::default();
        for (lon, zoom) in [(179.9, 0.9), (-25.2, 0.9), (-25.2, 1.8)] {
            let cam = GlobeCam {
                lat: 32.4,
                lon,
                zoom,
            };
            let g = build_globe(153.0, 121.0, cam);
            for tick in [5, 41, 87] {
                if tick == 87 {
                    report.global_grid.rotate_left(3);
                }
                actual.resize_fill_bg(161, 121, [32, 55, 81]);
                expected.resize_fill_bg(161, 121, [32, 55, 81]);
                composite_globe_precip(&mut actual, &g, cam, Some(&report), tick);
                uncached_precip(&mut expected, &g, &report, tick);
                assert!(actual.rgba == expected.rgba);
            }
        }
    }

    #[test]
    fn tangent_matrix_preserves_sphere_vector_rounding() {
        let g = Globe::centered(300.0, 200.0, 31.3, 179.91, 1.0);
        for (lat, lon) in [(31.3, 179.91), (21.5, -168.0), (68.0, 176.0)] {
            let projection = TangentProjection::new(&g, TangentFrame::from_lat_lon(lat, lon));
            for y in -60..=60 {
                for x in -60..=60 {
                    let (dx, dy) = (x as f32 / 64.0, y as f32 / 64.0);
                    let d2 = dx * dx + dy * dy;
                    if d2 >= 0.996 {
                        continue;
                    }
                    let nz = (1.0 - d2).sqrt();
                    let bits = |(x, y): (f32, f32)| (x.to_bits(), y.to_bits());
                    assert_eq!(
                        projection.offsets((dx, dy, nz)).map(bits),
                        projection.exact_offsets(dx, dy, nz).map(bits)
                    );
                }
            }
        }
    }
}
