//! `2D RADAR` — Edge-to-edge 6-projection holographic weather radar engine.
//! Supports Mercator, Equirectangular, Orthographic, Azimuthal, Mollweide, and
//! Sinusoidal projections with shaded landmasses, 177 Natural Earth borders,
//! glowing coastlines, named landmark ticks, full-map RainViewer Doppler
//! reflectivity, volumetric Coriolis hurricane spirals, and 72h forecast cones.
use super::{
    RadarCtrl, landmarks,
    storm::{Focus, forecast_points, heading_and_speed, storm_accent_rgb, wind_rgb, wrap_lon},
    vortex::{
        VortexParams, blend_pixel, blend_precip_block, draw_dashed_line, fbm3, fuse_dbz, is_land,
        lerp_rgb, lookup_dbz, report_grid_sig, sample_global_radar_dbz, sample_local_radar_dbz,
        sample_vortex_dbz, scale_rgb,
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
    map_proj::{AirProj, AirProjection},
    maps::coasts_lod,
    model::{Cyclone, RadarReport},
    orbit::{Vec3, direction, dot},
    theme,
};
use std::{
    cell::RefCell,
    f32::consts::{FRAC_PI_2, TAU as TAU_F32},
    f64::consts::TAU,
    sync::Arc,
};

/// Computes projection-appropriate geographic zoom so both the hurricane vortex
/// and surrounding continents/islands/cities are simultaneously recognizable.
pub(crate) fn projection_zoom(kind: AirProjection, ctrl: RadarCtrl) -> f64 {
    let f = ctrl.zoom_factor();
    match kind {
        AirProjection::Mercator => {
            if ctrl.zoom_step < 0 {
                1.35
            } else {
                3.05 * f
            }
        }
        AirProjection::Equirectangular => {
            if ctrl.zoom_step < 0 {
                1.20
            } else {
                2.80 * f
            }
        }
        AirProjection::Orthographic => 0.98 * f,
        AirProjection::Azimuthal | AirProjection::Mollweide | AirProjection::Sinusoidal => 0.96 * f,
    }
}

pub(crate) fn build_proj(safe_w: f64, fb_h: f64, focus: &Focus, ctrl: RadarCtrl) -> AirProj {
    let zoom = projection_zoom(ctrl.projection, ctrl);
    AirProj::new(
        safe_w,
        fb_h,
        focus.cam_lat,
        focus.cam_lon,
        zoom,
        ctrl.projection,
    )
}

/// Renders the full-bleed `2D RADAR` canvas into `fb`.
/// Returns the active cyclone eye pixel (inside `fb`) for the Orbital PIP pointer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_2d_radar_gpu(
    fb: &mut PixelFb,
    safe_w: usize,
    report: Option<&RadarReport>,
    focus: &Focus,
    ctrl: RadarCtrl,
    clock: u64,
    tick: u64,
    has_pip: bool,
) -> Option<(f32, f32)> {
    let proj = build_proj(safe_w as f64, fb.h as f64, focus, ctrl);
    let segs = apply_cached_2d_backdrop(fb, &proj, safe_w, clock);
    let cyclones = report.map_or(&[][..], |r| r.cyclones.as_slice());
    let sweep_u = ((tick as f32) * 0.0055).fract();
    let sweep_ang = ((tick as f32) * 0.048 - FRAC_PI_2).rem_euclid(TAU_F32);
    composite_2d_global_precip(fb, &proj, safe_w, report, sweep_u, sweep_ang, tick);
    composite_2d_vortices(fb, &proj, cyclones, tick);
    if !cyclones.is_empty() || report.is_some_and(|r| !r.global_grid.is_empty()) {
        draw_proj_coasts_gpu(fb, &segs, color_rgb(theme::pal().secondary), 0.34, 0.0);
    }
    draw_sweep_lead_gpu(fb, &proj, safe_w, sweep_u, sweep_ang);
    draw_2d_overlays_gpu(fb, &proj, report, cyclones, focus, tick, has_pip)
}

fn apply_cached_2d_backdrop(
    fb: &mut PixelFb,
    proj: &AirProj,
    safe_w: usize,
    clock: u64,
) -> Arc<[[f32; 4]]> {
    // The overlay used to reproject every frame, so its key needs the exact camera pose.
    let key = BackdropKey {
        tag: 711,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: palette_hash(theme::pal()),
        params: sig_hash(&[
            safe_w as u64,
            u64::from(proj.kind().index()),
            proj.lat.to_bits(),
            proj.lon.to_bits(),
            proj.zoom.to_bits(),
            clock / 60,
        ]),
    };
    cache::get_or_render_with_segs(fb, key, false, |fb, segs| {
        render_2d_backdrop_fresh(fb, proj, safe_w, clock, segs);
    })
}

fn render_2d_backdrop_fresh(
    fb: &mut PixelFb,
    proj: &AirProj,
    safe_w: usize,
    clock: u64,
    segs: &mut Vec<[f32; 4]>,
) {
    let pal = theme::pal();
    fb.fill_bg(color_rgb(pal.panel));
    shade_2d_surface_gpu(fb, proj, clock);
    proj.draw_frame_gpu(fb);
    draw_tropics_gpu(fb, proj);
    let border_col = lerp_rgb(color_rgb(pal.edge), color_rgb(pal.secondary), 0.24);
    draw_proj_borders_gpu(fb, proj, border_col, 0.44);
    let coast_col = lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.primary), 0.16);
    project_coasts(fb.w, proj, segs);
    draw_proj_coasts_gpu(fb, segs, coast_col, 0.90, 0.85);
    landmarks::draw_landmarks_2d_gpu(fb, proj, safe_w, proj.zoom);
}

/// Inverse projection samples on a regular grid. Cylindrical maps need only
/// one longitude per column. Other maps share the row computations instead.
pub(super) struct ProjectionGrid<'a> {
    proj: &'a AirProj,
    origin: (f64, f64),
    step: usize,
    lon_x: Vec<f64>,
    rows: Vec<Option<(f64, f64)>>,
}

impl<'a> ProjectionGrid<'a> {
    pub(super) fn new(
        proj: &'a AirProj,
        origin: (f64, f64),
        step: usize,
        cols: usize,
        height: usize,
    ) -> Self {
        let lon_x = if proj.is_separable() {
            (0..cols)
                .map(|x| proj.unproject_lon_x(origin.0 + (x * step) as f64).unwrap())
                .collect()
        } else {
            Vec::new()
        };
        let rows = (0..height)
            .map(|y| proj.unproject_row_state(origin.1 + (y * step) as f64))
            .collect();
        Self {
            proj,
            origin,
            step,
            lon_x,
            rows,
        }
    }

    pub(super) fn row_lat(&self, y: usize) -> Option<f64> {
        if self.proj.is_spherical() {
            return None;
        }
        self.rows[y].map(|row| row.0)
    }

    #[inline]
    pub(super) fn at(&self, x: usize, y: usize) -> Option<(f64, f64)> {
        let row = self.rows[y]?;
        if self.proj.is_separable() {
            Some((row.0, self.lon_x[x]))
        } else {
            self.proj
                .unproject_with_row(self.origin.0 + (x * self.step) as f64, row)
        }
    }
}

fn shade_2d_surface_gpu(fb: &mut PixelFb, proj: &AirProj, clock: u64) {
    let pal = theme::pal();
    let sun = crate::astro::subsolar_vec(clock);
    let night = color_rgb(pal.night_bg);
    let panel = color_rgb(pal.panel);
    let edge = color_rgb(pal.edge);
    let sec = color_rgb(pal.secondary);
    let ocean = lerp_rgb(night, panel, 0.30);
    let land = lerp_rgb(panel, edge, 0.42);
    let land_hi = lerp_rgb(land, sec, 0.12);
    let dusk = lerp_rgb(sec, color_rgb(pal.warn), 0.24);
    let (w, stride) = (fb.w, fb.w * 4);
    let grid = ProjectionGrid::new(proj, (1.0, 1.0), 2, w.div_ceil(2), fb.h.div_ceil(2));
    pool::par_rows_mut(
        &mut fb.rgba[..fb.h * stride],
        stride,
        2,
        24,
        move |y0, stripe| {
            for (i, rows) in stripe.chunks_mut(2 * stride).enumerate() {
                let y = y0 + i * 2;
                let land_col = if y & 2 == 0 { land_hi } else { land };
                for x in (0..w).step_by(2) {
                    let Some((lat, lon)) = grid.at(x / 2, y / 2) else {
                        continue;
                    };
                    let base = if is_land(lat, lon) { land_col } else { ocean };
                    let [r, g, b] = apply_soft_twilight(base, lat, lon, sun, night, dusk);
                    for row in rows.chunks_mut(stride) {
                        row.as_chunks_mut::<4>().0[x..(x + 2).min(w)].fill([r, g, b, 255]);
                    }
                }
            }
        },
    );
}

#[inline(always)]
fn apply_soft_twilight(
    base: [u8; 3],
    lat: f64,
    lon: f64,
    sun: Vec3,
    night: [u8; 3],
    dusk: [u8; 3],
) -> [u8; 3] {
    let d = dot(direction(lat, lon), sun) as f32;
    if d >= 0.08 {
        return base;
    }
    if d <= -0.09 {
        return lerp_rgb(base, night, 0.26);
    }
    let t = ((0.08 - d) * (1.0 / 0.17)).clamp(0.0, 1.0);
    let band = t * (1.0 - t) * 0.72;
    let shaded = lerp_rgb(base, night, t * 0.26);
    lerp_rgb(shaded, dusk, band)
}

fn draw_tropics_gpu(fb: &mut PixelFb, proj: &AirProj) {
    let edge = color_rgb(theme::pal().edge);
    for &(lat, alpha) in &[(-23.5_f64, 0.22_f32), (0.0, 0.32), (23.5, 0.22)] {
        let mut prev: Option<((f64, f64), f64)> = None;
        for step in (-180..=180).step_by(6) {
            let lon = f64::from(step);
            let Some(p) = proj.project(lat, lon) else {
                prev = None;
                continue;
            };
            if let Some((a, plon)) = prev
                && !proj.crosses_seam(plon, lon)
                && !proj.seam_jump(a, p)
            {
                draw_dashed_line(
                    fb,
                    (a.0 as f32, a.1 as f32),
                    (p.0 as f32, p.1 as f32),
                    edge,
                    3.0,
                    6.0,
                    alpha,
                );
            }
            prev = Some((p, lon));
        }
    }
}

fn flat_wrap_offsets(proj: &AirProj, fb_w: usize) -> [Option<f64>; 2] {
    if !proj.is_separable() {
        return [Some(0.0), None];
    }
    let world_w = proj.w * proj.zoom;
    let right_edge = proj.w * 0.5 + world_w * 0.5;
    if right_edge < fb_w as f64 {
        [Some(0.0), Some(world_w)]
    } else {
        [Some(0.0), None]
    }
}

fn draw_proj_borders_gpu(fb: &mut PixelFb, proj: &AirProj, col: [u8; 3], alpha: f32) {
    let offsets = flat_wrap_offsets(proj, fb.w);
    for ring in borders::all() {
        if !proj.is_hemisphere_visible(ring.center, ring.sin_rad) {
            continue;
        }
        for dx in offsets.into_iter().flatten() {
            stroke_ll_ring_gpu(fb, proj, &ring.verts, dx, col, 0.46, 0.0, alpha);
        }
    }
}

fn draw_proj_coasts_gpu(fb: &mut PixelFb, segs: &[[f32; 4]], col: [u8; 3], alpha: f32, glow: f32) {
    for &[x0, y0, x1, y1] in segs {
        fb.line_aa((x0, y0), (x1, y1), col, 0.58, glow, alpha, false);
    }
}

fn project_coasts(w: usize, proj: &AirProj, segs: &mut Vec<[f32; 4]>) {
    let offsets = flat_wrap_offsets(proj, w);
    for ring in coasts_lod(w, proj.zoom) {
        if !proj.is_hemisphere_visible(ring.center, ring.sin_rad) {
            continue;
        }
        for dx in offsets.into_iter().flatten() {
            project_coast_ring(proj, ring, dx, segs);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke_ll_ring_gpu(
    fb: &mut PixelFb,
    proj: &AirProj,
    verts: &[(f64, f64)],
    x_off: f64,
    col: [u8; 3],
    hw: f32,
    glow: f32,
    alpha: f32,
) {
    let mut prev: Option<((f64, f64), f64)> = None;
    for &(lat, lon) in verts {
        let Some(mut p) = proj.project(lat, lon) else {
            prev = None;
            continue;
        };
        p.0 += x_off;
        if let Some((a, plon)) = prev {
            if proj.crosses_seam(plon, lon) || proj.seam_jump(a, p) {
                prev = Some((p, lon));
                continue;
            }
            if (p.0 - a.0).abs() + (p.1 - a.1).abs() < 1.15 {
                continue;
            }
            fb.line_aa(
                (a.0 as f32, a.1 as f32),
                (p.0 as f32, p.1 as f32),
                col,
                hw,
                glow,
                alpha,
                false,
            );
        }
        prev = Some((p, lon));
    }
}

fn project_coast_ring(
    proj: &AirProj,
    ring: &crate::maps::CoastRing,
    x_off: f64,
    segs: &mut Vec<[f32; 4]>,
) {
    let spherical = proj.is_spherical();
    let mut prev: Option<((f64, f64), f64)> = None;
    for v in &ring.verts {
        let projected = if spherical {
            proj.project_vertex(v.lat, v.lon, 0.0, v.xyz)
        } else {
            proj.project(v.lat, v.lon)
        };
        let Some(mut p) = projected else {
            prev = None;
            continue;
        };
        p.0 += x_off;
        if let Some((a, plon)) = prev {
            if proj.crosses_seam(plon, v.lon) || proj.seam_jump(a, p) {
                prev = Some((p, v.lon));
                continue;
            }
            if (p.0 - a.0).abs() + (p.1 - a.1).abs() < 1.1 {
                continue;
            }
            segs.push([a.0 as f32, a.1 as f32, p.0 as f32, p.1 as f32]);
        }
        prev = Some((p, v.lon));
    }
}

struct ActiveCell2D {
    col: u16,
    x: u16,
    base_dbz: f32,
    lat_f: f32,
    lon_f: f32,
    edge_fade: f32,
}

// Coarse rows per slab. Each worker appends to its own contiguous cell
// storage on misses, without a full-grid staging buffer or a merge pass.
const SLAB_ROWS: usize = 12;

#[derive(Default)]
struct PrecipSlab2D {
    cells: Vec<ActiveCell2D>,
    row_offsets: Vec<usize>,
    valid: Vec<std::ops::Range<usize>>,
}

#[derive(Default)]
struct PrecipCache2D {
    key: Option<[u64; 9]>,
    slabs: Vec<PrecipSlab2D>,
    curtain_x: Vec<f32>,
    wash: Vec<(usize, u32)>,
}

impl PrecipSlab2D {
    fn cache_row(
        &mut self,
        grid: &ProjectionGrid<'_>,
        y: usize,
        cols: usize,
        report: Option<&RadarReport>,
    ) {
        // The inverse projection is defined on a single interval per row.
        let mut valid = 0..0;
        for col in 0..cols {
            let Some((lat, lon)) = grid.at(col, y) else {
                continue;
            };
            if valid.is_empty() {
                valid.start = col;
            }
            valid.end = col + 1;
            let base_dbz = sample_global_radar_dbz(report, lat, lon);
            if base_dbz <= 11.4 {
                continue;
            }
            let x = col * 3;
            let edge_fade = azimuthal_limb_fade(grid.proj, x as f32 + 1.5, (y * 3) as f32 + 1.5);
            if edge_fade > 0.02 {
                self.cells.push(ActiveCell2D {
                    col: col as u16,
                    x: x as u16,
                    base_dbz,
                    lat_f: lat as f32,
                    lon_f: lon as f32,
                    edge_fade,
                });
            }
        }
        self.valid.push(valid);
    }
}

impl PrecipCache2D {
    fn prepare(&mut self, fb: &PixelFb, proj: &AirProj, report: Option<&RadarReport>) {
        let key = [
            fb.w as u64,
            fb.h as u64,
            proj.w.to_bits(),
            proj.h.to_bits(),
            u64::from(proj.kind().index()),
            proj.lat.to_bits(),
            proj.lon.to_bits(),
            proj.zoom.to_bits(),
            report_grid_sig(report),
        ];
        if self.key == Some(key) {
            return;
        }
        let cols = fb.w.div_ceil(3);
        let height = fb.h.div_ceil(3);
        let grid = ProjectionGrid::new(proj, (1.5, 1.5), 3, cols, height);
        self.slabs
            .resize_with(height.div_ceil(SLAB_ROWS), PrecipSlab2D::default);
        pool::par_slices_mut(&mut self.slabs, |i, slab| {
            slab.cells.clear();
            slab.valid.clear();
            slab.row_offsets.clear();
            slab.row_offsets.push(0);
            let start = i * SLAB_ROWS;
            for y in start..(start + SLAB_ROWS).min(height) {
                slab.cache_row(&grid, y, cols, report);
                slab.row_offsets.push(slab.cells.len());
            }
        });
        self.curtain_x.resize(cols, 0.0);
        self.key = Some(key);
    }

    fn prepare_curtain(&mut self, span_w: f32, sweep_u: f32) {
        self.wash.clear();
        for (col, curtain) in self.curtain_x.iter_mut().enumerate() {
            let u = (((col * 3) as f32 + 1.5) / span_w).rem_euclid(1.0);
            let lag = (sweep_u - u).rem_euclid(1.0);
            *curtain = (-lag * 10.5).exp();
            if *curtain > 0.03 {
                self.wash.push((col, (*curtain * 30.0) as u32));
            }
        }
    }

    fn paint_row(&self, rows: &mut [u8], y: usize, sweep: &Sweep2D<'_>) {
        let slab = &self.slabs[y / SLAB_ROWS];
        let local = y % SLAB_ROWS;
        let valid = &slab.valid[local];
        let cells = &slab.cells[slab.row_offsets[local]..slab.row_offsets[local + 1]];
        if sweep.proj.kind() == AirProjection::Azimuthal {
            Self::paint_radial(rows, y, valid.clone(), cells, sweep);
            return;
        }
        // Blocks are disjoint. Painting the row in two passes keeps the wash
        // above the rain, even for cells lit by a sub-threshold curtain.
        for cell in cells {
            let curtain = self.curtain_x[usize::from(cell.col)];
            paint_global_precip_cell(rows, sweep.stride, cell, sweep.drift, curtain);
        }
        let wash = if valid.start == 0 && valid.end == self.curtain_x.len() {
            &self.wash[..]
        } else {
            let lo = self.wash.partition_point(|&(col, _)| col < valid.start);
            let hi = self.wash.partition_point(|&(col, _)| col < valid.end);
            &self.wash[lo..hi]
        };
        for &(col, alpha) in wash {
            blend_precip_block(rows, sweep.stride, col * 3, sweep.color, alpha);
        }
    }

    fn paint_radial(
        rows: &mut [u8],
        y: usize,
        valid: std::ops::Range<usize>,
        mut cells: &[ActiveCell2D],
        sweep: &Sweep2D<'_>,
    ) {
        let py = (y * 3) as f32 + 1.5;
        for col in valid {
            let x = col * 3;
            let px = x as f32 + 1.5;
            let curtain = radial_curtain(px, py, sweep.proj, sweep.angle);
            if let Some((cell, rest)) = cells.split_first()
                && usize::from(cell.col) == col
            {
                paint_global_precip_cell(rows, sweep.stride, cell, sweep.drift, curtain);
                cells = rest;
            }
            if curtain > 0.03 {
                let fade = azimuthal_limb_fade(sweep.proj, px, py);
                blend_precip_block(
                    rows,
                    sweep.stride,
                    x,
                    sweep.color,
                    (curtain * 30.0 * fade) as u32,
                );
            }
        }
    }
}

struct Sweep2D<'a> {
    proj: &'a AirProj,
    stride: usize,
    angle: f32,
    color: [u8; 3],
    drift: f32,
}

fn composite_2d_global_precip(
    fb: &mut PixelFb,
    proj: &AirProj,
    safe_w: usize,
    report: Option<&RadarReport>,
    sweep_u: f32,
    sweep_ang: f32,
    tick: u64,
) {
    let pal = theme::pal();
    let sweep_col = lerp_rgb(color_rgb(pal.primary), color_rgb(pal.secondary), 0.35);
    let report = report.filter(|r| !r.global_grid.is_empty());
    let radial = proj.kind() == AirProjection::Azimuthal;
    let stride = fb.w * 4;
    let sweep = Sweep2D {
        proj,
        stride,
        angle: sweep_ang,
        color: sweep_col,
        drift: tick as f32 * 0.004,
    };
    thread_local! {
        static CACHE: RefCell<PrecipCache2D> = RefCell::default();
    }
    CACHE.with_borrow_mut(|cache| {
        cache.prepare(fb, proj, report);
        if !radial {
            cache.prepare_curtain(sweep_span_w(proj, fb.w, safe_w), sweep_u);
        }
        pool::par_rows_mut(
            &mut fb.rgba[..fb.h * stride],
            stride,
            3,
            24,
            |y0, stripe| {
                for (i, rows) in stripe.chunks_mut(3 * stride).enumerate() {
                    cache.paint_row(rows, y0 / 3 + i, &sweep);
                }
            },
        );
    });
}

#[inline(always)]
fn sweep_span_w(proj: &AirProj, fb_w: usize, safe_w: usize) -> f32 {
    if proj.is_separable() {
        fb_w.max(1) as f32
    } else {
        safe_w.max(1) as f32
    }
}

#[inline(always)]
fn azimuthal_limb_fade(proj: &AirProj, px: f32, py: f32) -> f32 {
    if proj.kind() != AirProjection::Azimuthal {
        return 1.0;
    }
    let max_r = (proj.w.min(proj.h) * 0.45 * proj.zoom) as f32;
    let r = (px - proj.w as f32 * 0.5).hypot(py - proj.h as f32 * 0.5);
    let frac = (r / max_r.max(1.0)).clamp(0.0, 1.0);
    if frac <= 0.80 {
        1.0
    } else {
        ((1.0 - frac) * 5.0).clamp(0.0, 1.0)
    }
}

#[inline(always)]
fn radial_curtain(px: f32, py: f32, proj: &AirProj, sweep_ang: f32) -> f32 {
    let ang = (py - proj.h as f32 * 0.5)
        .atan2(px - proj.w as f32 * 0.5)
        .rem_euclid(TAU_F32);
    let lag = (sweep_ang - ang).rem_euclid(TAU_F32);
    (-lag * 3.4).exp()
}

#[inline(always)]
fn paint_global_precip_cell(
    rows: &mut [u8],
    stride: usize,
    cell: &ActiveCell2D,
    drift: f32,
    curtain: f32,
) {
    let detail = fbm3(cell.lon_f * 0.075 - drift, cell.lat_f * 0.075, 409) - 0.5;
    let dbz = (cell.base_dbz + detail * 10.0).clamp(0.0, 72.0);
    let (rgb, a_u8) = lookup_dbz(dbz);
    let lit = scale_rgb(rgb, 0.80 + 0.26 * curtain);
    let alpha = ((f32::from(a_u8) * 0.66 * cell.edge_fade) as u32).min(255);
    blend_precip_block(rows, stride, usize::from(cell.x), lit, alpha);
}

fn draw_sweep_lead_gpu(
    fb: &mut PixelFb,
    proj: &AirProj,
    safe_w: usize,
    sweep_u: f32,
    sweep_ang: f32,
) {
    let prim = color_rgb(theme::pal().primary);
    if proj.kind() == AirProjection::Azimuthal {
        let (cx, cy) = (proj.w as f32 * 0.5, proj.h as f32 * 0.5);
        let r = (proj.w.min(proj.h) * 0.45 * proj.zoom) as f32;
        let (s, c) = sweep_ang.sin_cos();
        fb.line_aa(
            (cx, cy),
            (cx + c * r, cy + s * r),
            prim,
            0.55,
            1.4,
            0.78,
            true,
        );
        return;
    }
    let sx = sweep_u * sweep_span_w(proj, fb.w, safe_w);
    let mut run_start: Option<f32> = None;
    for y in (0..fb.h).step_by(4) {
        let inside = proj.unproject(f64::from(sx), y as f64).is_some();
        if inside && run_start.is_none() {
            run_start = Some(y as f32);
        } else if !inside && let Some(y0) = run_start.take() {
            fb.line_aa((sx, y0), (sx, y as f32), prim, 0.50, 1.2, 0.62, true);
        }
    }
    if let Some(y0) = run_start {
        fb.line_aa((sx, y0), (sx, fb.h as f32), prim, 0.50, 1.2, 0.62, true);
    }
}

fn composite_2d_vortices(fb: &mut PixelFb, proj: &AirProj, cyclones: &[Cyclone], tick: u64) {
    for c in cyclones {
        let Some(eye) = proj.project(c.lat, c.lon) else {
            continue;
        };
        let params = VortexParams::from_cyclone(c, tick);
        let Some((x0, y0, x1, y1, nm_scale)) = storm_screen_bounds(fb, proj, c, eye, &params)
        else {
            continue;
        };
        render_single_vortex_2d(fb, proj, c, &params, (x0, y0, x1, y1), nm_scale);
    }
}

fn storm_screen_bounds(
    fb: &PixelFb,
    proj: &AirProj,
    c: &Cyclone,
    eye: (f64, f64),
    params: &VortexParams,
) -> Option<(usize, usize, usize, usize, f32)> {
    let cos_lat = c.lat.to_radians().cos().abs().max(0.22);
    let d_lat = f64::from(params.storm_r_nm * 1.38) / 60.0;
    let d_lon = d_lat / cos_lat;
    let mut min_x = eye.0;
    let mut max_x = eye.0;
    let mut min_y = eye.1;
    let mut max_y = eye.1;
    for k in 0..8 {
        let (s, cs) = (f64::from(k) * TAU / 8.0).sin_cos();
        let Some(p) = proj.project((c.lat + d_lat * s).clamp(-84.0, 84.0), c.lon + d_lon * cs)
        else {
            continue;
        };
        if !proj.seam_jump(eye, p) {
            min_x = min_x.min(p.0);
            max_x = max_x.max(p.0);
            min_y = min_y.min(p.1);
            max_y = max_y.max(p.1);
        }
    }
    let raw_r = ((max_x - min_x).max(max_y - min_y) * 0.5).max(1.0);
    let target_r = (raw_r * 1.12).max(22.0);
    let nm_scale = (raw_r / target_r).clamp(0.38, 0.90) as f32;
    let pad = (target_r - raw_r).max(0.0) + 2.0;
    let x0 = ((min_x - pad).floor().max(0.0) as usize).min(fb.w);
    let y0 = ((min_y - pad).floor().max(0.0) as usize).min(fb.h);
    let x1 = ((max_x + pad).ceil().max(0.0) as usize).min(fb.w);
    let y1 = ((max_y + pad).ceil().max(0.0) as usize).min(fb.h);
    (x1 > x0 + 2 && y1 > y0 + 2).then_some((x0, y0, x1, y1, nm_scale))
}

#[derive(Default)]
struct VortexScratch {
    dx_nm: Vec<f32>,
    dy_nm: Vec<Option<f32>>,
    rows: Vec<Option<(f64, f64)>>,
    field: Vec<f32>,
}

fn render_single_vortex_2d(
    fb: &mut PixelFb,
    proj: &AirProj,
    c: &Cyclone,
    params: &VortexParams,
    rect: (usize, usize, usize, usize),
    nm_scale: f32,
) {
    let (x0, y0, x1, y1) = rect;
    let cos_lat = c.lat.to_radians().cos().abs().max(0.22);
    let (w, h) = (x1 - x0, y1 - y0);
    let native = w <= 84 && h <= 84;
    let (step, gw, gh) = if native {
        (1, w, h)
    } else {
        (2, w.div_ceil(2) + 2, h.div_ceil(2) + 2)
    };
    let origin = (x0 as f64 + 0.5, y0 as f64 + 0.5);
    thread_local! {
        static SCRATCH: RefCell<VortexScratch> = RefCell::default();
    }
    SCRATCH.with_borrow_mut(|scratch| {
        let VortexScratch {
            dx_nm,
            dy_nm,
            rows,
            field,
        } = scratch;
        if proj.is_separable() {
            dx_nm.clear();
            dx_nm.extend((0..gw).map(|x| {
                let lon = proj.unproject_lon_x(origin.0 + (x * step) as f64).unwrap();
                (wrap_lon(lon - c.lon) * 60.0 * cos_lat) as f32 * nm_scale
            }));
            dy_nm.clear();
            dy_nm.extend((0..gh).map(|y| {
                proj.unproject_lat_y(origin.1 + (y * step) as f64)
                    .map(|lat| ((lat - c.lat) * 60.0) as f32 * nm_scale)
            }));
            render_vortex_field(fb, rect, field, (gw, gh), native, |x, y| {
                dy_nm[y].map_or(0.0, |dy| vortex_dbz(c, params, dx_nm[x], dy))
            });
        } else {
            rows.clear();
            rows.extend((0..gh).map(|y| proj.unproject_row_state(origin.1 + (y * step) as f64)));
            let grid = ProjectionGrid {
                proj,
                origin,
                step,
                lon_x: Vec::new(),
                rows: std::mem::take(rows),
            };
            render_vortex_field(fb, rect, field, (gw, gh), native, |x, y| {
                eval_vortex_at_px(&grid, x, y, c, params, cos_lat, nm_scale)
            });
            *rows = grid.rows;
        }
    });
}

fn render_vortex_field(
    fb: &mut PixelFb,
    rect: (usize, usize, usize, usize),
    field: &mut Vec<f32>,
    (gw, gh): (usize, usize),
    native: bool,
    sample: impl Fn(usize, usize) -> f32 + Sync,
) {
    if gw == 0 || gh == 0 {
        return;
    }
    if native {
        render_vortex_native(fb, rect, sample);
        return;
    }
    field.resize(gw * gh, 0.0);
    // A bounded stack of stripes keeps the field contiguous without allocating
    // a new list of mutable row references for each storm.
    const STRIPES: usize = 32;
    let height = gh.div_ceil(STRIPES);
    let mut chunks = field.chunks_mut(gw * height);
    let mut stripes: [&mut [f32]; STRIPES] =
        std::array::from_fn(|_| chunks.next().unwrap_or_default());
    pool::par_slices_mut(&mut stripes[..gh.div_ceil(height)], |i, stripe| {
        for (y, row) in stripe.chunks_mut(gw).enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = sample(x, i * height + y);
            }
        }
    });
    paint_vortex_upsampled(fb, field, gw, rect);
}

#[inline]
fn paint_vortex_pixel(px: &mut [u8; 4], dbz: f32) {
    if dbz >= 11.5 {
        let (rgb, a_u8) = lookup_dbz(dbz);
        blend_pixel(px, rgb, (u32::from(a_u8) * 238) >> 8);
    }
}

fn render_vortex_native(
    fb: &mut PixelFb,
    rect: (usize, usize, usize, usize),
    sample: impl Fn(usize, usize) -> f32 + Sync,
) {
    let (x0, y0, x1, y1) = rect;
    let stride = fb.w * 4;
    pool::par_rows_mut(
        &mut fb.rgba[y0 * stride..y1 * stride],
        stride,
        1,
        12,
        |start, stripe| {
            for (i, row) in stripe.chunks_mut(stride).enumerate() {
                let pixels = &mut row.as_chunks_mut::<4>().0[x0..x1];
                for (x, px) in pixels.iter_mut().enumerate() {
                    paint_vortex_pixel(px, sample(x, start + i));
                }
            }
        },
    );
}

fn paint_vortex_upsampled(
    fb: &mut PixelFb,
    field: &[f32],
    gw: usize,
    rect: (usize, usize, usize, usize),
) {
    let (x0, y0, x1, y1) = rect;
    let stride = fb.w * 4;
    pool::par_rows_mut(
        &mut fb.rgba[y0 * stride..y1 * stride],
        stride,
        1,
        12,
        |start, stripe| {
            for (i, row) in stripe.chunks_mut(stride).enumerate() {
                let ly = start + i;
                let gy = ly >> 1;
                let fy = (ly & 1) as f32 * 0.5;
                let r0 = gy * gw;
                let r1 = r0 + gw;
                let pixels = &mut row.as_chunks_mut::<4>().0[x0..x1];
                for (lx, px) in pixels.iter_mut().enumerate() {
                    let gx = lx >> 1;
                    let fx = (lx & 1) as f32 * 0.5;
                    let top = field[r0 + gx] + (field[r0 + gx + 1] - field[r0 + gx]) * fx;
                    let bot = field[r1 + gx] + (field[r1 + gx + 1] - field[r1 + gx]) * fx;
                    paint_vortex_pixel(px, top + (bot - top) * fy);
                }
            }
        },
    );
}

#[inline(always)]
fn eval_vortex_at_px(
    grid: &ProjectionGrid<'_>,
    x: usize,
    y: usize,
    c: &Cyclone,
    params: &VortexParams,
    cos_lat: f64,
    nm_scale: f32,
) -> f32 {
    let Some((lat, lon)) = grid.at(x, y) else {
        return 0.0;
    };
    let px = grid.origin.0 + (x * grid.step) as f64;
    let py = grid.origin.1 + (y * grid.step) as f64;
    let fade = azimuthal_limb_fade(grid.proj, px as f32, py as f32);
    if fade <= 0.02 {
        return 0.0;
    }
    let dy_nm = ((lat - c.lat) * 60.0) as f32 * nm_scale;
    let dx_nm = (wrap_lon(lon - c.lon) * 60.0 * cos_lat) as f32 * nm_scale;
    vortex_dbz(c, params, dx_nm, dy_nm) * fade
}

#[inline(always)]
fn vortex_dbz(c: &Cyclone, params: &VortexParams, dx_nm: f32, dy_nm: f32) -> f32 {
    let v = sample_vortex_dbz(params, dx_nm, dy_nm);
    let live = sample_local_radar_dbz(c, params.grid_side, dx_nm, dy_nm);
    fuse_dbz(v, live)
}

fn draw_2d_overlays_gpu(
    fb: &mut PixelFb,
    proj: &AirProj,
    report: Option<&RadarReport>,
    cyclones: &[Cyclone],
    focus: &Focus,
    tick: u64,
    has_pip: bool,
) -> Option<(f32, f32)> {
    let pal = theme::pal();
    let mut active_px = None;
    for (idx, c) in cyclones.iter().enumerate() {
        let is_active = focus.has_cyclone && idx == focus.idx;
        draw_2d_track_gpu(fb, proj, c, is_active);
        if is_active {
            draw_geodesic_range_rings(fb, proj, c);
            draw_2d_forecast_cone(fb, proj, c, tick);
        }
        if let Some(eye) = draw_2d_storm_eye_gpu(fb, proj, c, is_active, tick, has_pip) {
            active_px = Some(eye);
        }
    }
    if active_px.is_none() && focus.cyclone(report).is_none() {
        fb.dot_glow(
            proj.w as f32 * 0.5,
            proj.h as f32 * 0.5,
            color_rgb(pal.primary),
            1.4,
            2.5,
            0.82,
            true,
        );
    }
    active_px
}

fn draw_2d_storm_eye_gpu(
    fb: &mut PixelFb,
    proj: &AirProj,
    c: &Cyclone,
    is_active: bool,
    tick: u64,
    has_pip: bool,
) -> Option<(f32, f32)> {
    let pal = theme::pal();
    let (ex, ey) = proj.project(c.lat, c.lon)?;
    let pf = (ex as f32, ey as f32);
    let accent = storm_accent_rgb(c, pal);
    fb.pixel_blip(
        pf.0,
        pf.1,
        accent,
        color_rgb(pal.text),
        if is_active { 2 } else { 1 },
    );
    if !is_active {
        return None;
    }
    draw_active_eye_beacon(fb, pf, accent, tick, has_pip);
    let on_screen = (0.0..fb.w as f32).contains(&pf.0) && (0.0..fb.h as f32).contains(&pf.1);
    on_screen.then_some(pf)
}

fn draw_geodesic_range_rings(fb: &mut PixelFb, proj: &AirProj, c: &Cyclone) {
    let pal = theme::pal();
    let col = color_rgb(pal.secondary);
    let cos_lat = c.lat.to_radians().cos().abs().max(0.22);
    for &(nm, alpha) in &[(150.0_f64, 0.36_f32), (300.0, 0.22)] {
        let d_lat = nm / 60.0;
        let d_lon = d_lat / cos_lat;
        let mut prev: Option<((f64, f64), f64)> = None;
        for step in 0..=48 {
            let (s, cs) = (f64::from(step) * TAU / 48.0).sin_cos();
            let lat = (c.lat + d_lat * s).clamp(-84.5, 84.5);
            let lon = wrap_lon(c.lon + d_lon * cs);
            let Some(p) = proj.project(lat, lon) else {
                prev = None;
                continue;
            };
            if let Some((a, plon)) = prev
                && !proj.crosses_seam(plon, lon)
                && !proj.seam_jump(a, p)
            {
                fb.line_aa(
                    (a.0 as f32, a.1 as f32),
                    (p.0 as f32, p.1 as f32),
                    col,
                    0.48,
                    0.0,
                    alpha,
                    false,
                );
            }
            prev = Some((p, lon));
        }
    }
}

fn draw_2d_track_gpu(fb: &mut PixelFb, proj: &AirProj, c: &Cyclone, active: bool) {
    if c.track.is_empty() {
        return;
    }
    let pal = theme::pal();
    let (hw, alpha) = if active { (0.85, 0.92) } else { (0.52, 0.48) };
    let mut prev: Option<((f64, f64), f64)> = None;
    for pt in &c.track {
        let Some(p) = proj.project(pt.lat, pt.lon) else {
            prev = None;
            continue;
        };
        let col = wind_rgb(pt.wind_kt, pal);
        if let Some((a, plon)) = prev {
            stroke_track_seg_gpu(fb, proj, (a, plon), (p, pt.lon), col, hw, 0.7, alpha);
        }
        if active {
            fb.pixel_blip(p.0 as f32, p.1 as f32, col, color_rgb(pal.text), 2);
        }
        prev = Some((p, pt.lon));
    }
    if let (Some(last), Some(eye)) = (prev, proj.project(c.lat, c.lon)) {
        stroke_track_seg_gpu(
            fb,
            proj,
            last,
            (eye, c.lon),
            wind_rgb(c.wind_kt, pal),
            0.90,
            0.8,
            alpha,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke_track_seg_gpu(
    fb: &mut PixelFb,
    proj: &AirProj,
    from: ((f64, f64), f64),
    to: ((f64, f64), f64),
    col: [u8; 3],
    hw: f32,
    glow: f32,
    alpha: f32,
) {
    if !proj.crosses_seam(from.1, to.1) && !proj.seam_jump(from.0, to.0) {
        fb.line_aa(
            (from.0.0 as f32, from.0.1 as f32),
            (to.0.0 as f32, to.0.1 as f32),
            col,
            hw,
            glow,
            alpha,
            false,
        );
    }
}

fn draw_2d_forecast_cone(fb: &mut PixelFb, proj: &AirProj, c: &Cyclone, tick: u64) {
    let Some(eye) = proj.project(c.lat, c.lon) else {
        return;
    };
    let pal = theme::pal();
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    let (hdg, _) = heading_and_speed(c);
    let perp_rad = (hdg + 90.0).to_radians();
    let (p_sin, p_cos) = perp_rad.sin_cos();
    let fpts = forecast_points(c);
    let geo_nodes = [(c.lat, c.lon, 14.0_f64), fpts[0], fpts[1], fpts[2]];
    let mut center = [(0.0_f32, 0.0_f32); 4];
    let mut left = [(0.0_f32, 0.0_f32); 4];
    let mut right = [(0.0_f32, 0.0_f32); 4];
    let mut valid = [false; 4];
    for (i, &(lat, lon, err_nm)) in geo_nodes.iter().enumerate() {
        let Some(cp) = proj.project(lat, lon) else {
            continue;
        };
        let cos_lat = lat.to_radians().cos().abs().max(0.22);
        let d_lat = (err_nm / 60.0) * p_cos;
        let d_lon = ((err_nm / 60.0) * p_sin) / cos_lat;
        let lp = proj
            .project((lat + d_lat).clamp(-84.0, 84.0), wrap_lon(lon + d_lon))
            .unwrap_or(cp);
        let rp = proj
            .project((lat - d_lat).clamp(-84.0, 84.0), wrap_lon(lon - d_lon))
            .unwrap_or(cp);
        center[i] = (cp.0 as f32, cp.1 as f32);
        left[i] = (lp.0 as f32, lp.1 as f32);
        right[i] = (rp.0 as f32, rp.1 as f32);
        valid[i] = !proj.seam_jump(eye, cp);
    }
    paint_cone_geometry(fb, &center, &left, &right, &valid, warn, white, tick);
}

#[allow(clippy::too_many_arguments)]
fn paint_cone_geometry(
    fb: &mut PixelFb,
    center: &[(f32, f32); 4],
    left: &[(f32, f32); 4],
    right: &[(f32, f32); 4],
    valid: &[bool; 4],
    warn: [u8; 3],
    white: [u8; 3],
    tick: u64,
) {
    for i in 0..3 {
        if !(valid[i] && valid[i + 1]) {
            continue;
        }
        fill_tri_screen(fb, left[i], left[i + 1], right[i + 1], warn, 0.12);
        fill_tri_screen(fb, left[i], right[i + 1], right[i], warn, 0.12);
        draw_dashed_line(fb, left[i], left[i + 1], warn, 5.0, 4.0, 0.72);
        draw_dashed_line(fb, right[i], right[i + 1], warn, 5.0, 4.0, 0.72);
        draw_dashed_line(fb, center[i], center[i + 1], white, 5.0, 4.0, 0.62);
    }
    let pulse = 0.55 + 0.35 * ((tick as f32) * 0.10).sin();
    for i in 1..4 {
        if valid[i] {
            fb.ring_aa(center[i].0, center[i].1, 3.0, warn, 0.55, 0.6, pulse, true);
            fb.dot_glow(center[i].0, center[i].1, white, 0.85, 1.4, 0.90, true);
        }
    }
}

fn fill_tri_screen(
    fb: &mut PixelFb,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    col: [u8; 3],
    alpha: f32,
) {
    let al = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    let mut pts = [a, b, c];
    if pts[0].1 > pts[1].1 {
        pts.swap(0, 1);
    }
    if pts[1].1 > pts[2].1 {
        pts.swap(1, 2);
    }
    if pts[0].1 > pts[1].1 {
        pts.swap(0, 1);
    }
    let [v0, v1, v2] = pts;
    let total_dy = v2.1 - v0.1;
    if total_dy < 0.25 {
        return;
    }
    let y0 = (v0.1.ceil().max(0.0) as usize).min(fb.h);
    let y1 = (v2.1.floor().max(0.0) as usize + 1).min(fb.h);
    for y in y0..y1 {
        let py = y as f32 + 0.5;
        let xa = v0.0 + (v2.0 - v0.0) * ((py - v0.1) / total_dy).clamp(0.0, 1.0);
        let xb = short_edge_x(v0, v1, v2, py);
        let lo = (xa.min(xb).ceil().max(0.0) as usize).min(fb.w);
        let hi = (xa.max(xb).floor().max(0.0) as usize + 1).min(fb.w);
        fb.blend_span_u8(y, lo, hi, col, al);
    }
}

#[inline]
fn short_edge_x(v0: (f32, f32), v1: (f32, f32), v2: (f32, f32), py: f32) -> f32 {
    if py < v1.1 && (v1.1 - v0.1) > 0.25 {
        v0.0 + (v1.0 - v0.0) * ((py - v0.1) / (v1.1 - v0.1)).clamp(0.0, 1.0)
    } else if (v2.1 - v1.1) > 0.25 {
        v1.0 + (v2.0 - v1.0) * ((py - v1.1) / (v2.1 - v1.1)).clamp(0.0, 1.0)
    } else {
        v1.0
    }
}

fn draw_active_eye_beacon(
    fb: &mut PixelFb,
    eye: (f32, f32),
    accent: [u8; 3],
    tick: u64,
    has_pip: bool,
) {
    let pal = theme::pal();
    let phase = (tick % 48) as f32 / 48.0;
    fb.ring_aa(
        eye.0,
        eye.1,
        5.5 + phase * 18.0,
        accent,
        0.55,
        0.7,
        (1.0 - phase) * 0.92,
        true,
    );
    let phase2 = ((tick + 24) % 48) as f32 / 48.0;
    fb.ring_aa(
        eye.0,
        eye.1,
        5.5 + phase2 * 18.0,
        color_rgb(pal.warn),
        0.50,
        0.0,
        (1.0 - phase2) * 0.65,
        false,
    );
    if !has_pip {
        fb.draw_target_reticle(eye.0, eye.1, color_rgb(pal.text), accent, 10.0, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        palette::ThemeId,
        radar_view::{
            global_sweep::{GlobeCam, render_globe_gpu},
            storm::select_focus,
        },
    };
    use std::{env, io::Write, process::Command};

    fn uncached_precip(fb: &mut PixelFb, proj: &AirProj, report: Option<&RadarReport>, tick: u64) {
        let pal = theme::pal();
        let color = lerp_rgb(color_rgb(pal.primary), color_rgb(pal.secondary), 0.35);
        let span = sweep_span_w(proj, fb.w, proj.w as usize);
        let sweep = (tick as f32 * 0.0055).fract();
        let angle = (tick as f32 * 0.048 - FRAC_PI_2).rem_euclid(TAU_F32);
        let drift = tick as f32 * 0.004;
        let grid = ProjectionGrid::new(proj, (1.5, 1.5), 3, fb.w.div_ceil(3), fb.h.div_ceil(3));
        for y in (0..fb.h).step_by(3) {
            for x in (0..fb.w).step_by(3) {
                let Some((lat, lon)) = grid.at(x / 3, y / 3) else {
                    continue;
                };
                let (px, py) = (x as f32 + 1.5, y as f32 + 1.5);
                let curtain = if proj.kind() == AirProjection::Azimuthal {
                    radial_curtain(px, py, proj, angle)
                } else {
                    let lag = (sweep - (px / span).rem_euclid(1.0)).rem_euclid(1.0);
                    (-lag * 10.5).exp()
                };
                let fade = azimuthal_limb_fade(proj, px, py);
                let base = sample_global_radar_dbz(report, lat, lon);
                if base > 11.4 && fade > 0.02 {
                    let detail = fbm3(lon as f32 * 0.075 - drift, lat as f32 * 0.075, 409) - 0.5;
                    let (rgb, a) = lookup_dbz((base + detail * 10.0).clamp(0.0, 72.0));
                    let lit = scale_rgb(rgb, 0.80 + 0.26 * curtain);
                    fb.blend_block_u8(x, y, 3, lit, (f32::from(a) * 0.66 * fade) as u32);
                }
                if curtain > 0.03 {
                    fb.blend_block_u8(x, y, 3, color, (curtain * 30.0 * fade) as u32);
                }
            }
        }
    }

    #[test]
    fn cached_precip_matches_uncached_on_all_projections() {
        let mut report = RadarReport {
            global_w: 16,
            global_h: 8,
            global_grid: vec![0; 128],
            ..Default::default()
        };
        let mut actual = PixelFb::default();
        let mut expected = PixelFb::default();
        for kind in AirProjection::ALL {
            let proj = AirProj::new(147.0, 101.0, 32.4, 178.9, 0.94, kind);
            for tick in [0, 53, 181, 182, 227] {
                if tick == 0 || tick == 182 {
                    report.global_grid.fill(0);
                    for (i, byte) in report.global_grid.iter_mut().enumerate().step_by(5) {
                        *byte = (i * 53 + tick) as u8;
                    }
                }
                let data = (tick != 227).then_some(&report);
                actual.resize_fill_bg(167, 101, [12, 61, 173]);
                expected.resize_fill_bg(167, 101, [12, 61, 173]);
                composite_2d_global_precip(
                    &mut actual,
                    &proj,
                    147,
                    data,
                    (tick as f32 * 0.0055).fract(),
                    (tick as f32 * 0.048 - FRAC_PI_2).rem_euclid(TAU_F32),
                    tick as u64,
                );
                uncached_precip(&mut expected, &proj, data, tick as u64);
                assert!(actual.rgba == expected.rgba, "{kind:?} tick {tick}");
            }
        }
    }

    #[test]
    fn separable_vortex_matches_grid_for_native_and_upsampled_fields() {
        let c = Cyclone {
            lat: 24.0,
            lon: 179.97,
            wind_kt: 120.0,
            radar_grid: (0..1024).map(|i| (i * 13) as u8).collect(),
            ..Default::default()
        };
        let params = VortexParams::from_cyclone(&c, 29);
        let mut actual = PixelFb::default();
        let mut expected = PixelFb::default();
        for kind in [AirProjection::Mercator, AirProjection::Equirectangular] {
            for (w, h, step) in [(71, 63, 1), (121, 95, 2)] {
                let proj = AirProj::new(w as f64, h as f64, c.lat, c.lon, 12.0, kind);
                let rect = (0, 0, w, h);
                actual.resize_fill_bg(w, h, [22, 43, 59]);
                expected.resize_fill_bg(w, h, [22, 43, 59]);
                render_single_vortex_2d(&mut actual, &proj, &c, &params, rect, 0.83);
                let (gw, gh) = (w.div_ceil(step) + 2, h.div_ceil(step) + 2);
                let grid = ProjectionGrid::new(&proj, (0.5, 0.5), step, gw, gh);
                let cos = c.lat.to_radians().cos();
                let sample = |x, y| eval_vortex_at_px(&grid, x, y, &c, &params, cos, 0.83);
                if step == 1 {
                    render_vortex_native(&mut expected, rect, sample);
                } else {
                    let field: Vec<_> = (0..gw * gh).map(|i| sample(i % gw, i / gw)).collect();
                    paint_vortex_upsampled(&mut expected, &field, gw, rect);
                }
                assert!(actual.rgba == expected.rgba);
            }
        }
    }

    fn check_replay(fb: &mut PixelFb, frames: &mut Vec<u8>, render: impl Fn(&mut PixelFb)) {
        render(fb);
        let start = frames.len();
        frames.extend_from_slice(&fb.rgba);
        fb.rgba.fill(0);
        render(fb);
        assert!(
            fb.rgba[..] == frames[start..],
            "backdrop cache hit changed the frame"
        );
    }

    fn radar_frames() -> Vec<u8> {
        let report = RadarReport {
            cyclones: vec![Cyclone {
                lat: 21.5,
                lon: 178.25,
                wind_kt: 125.0,
                radar_grid: (0..1024).map(|i| (i * 17) as u8).collect(),
                ..Default::default()
            }],
            global_w: 16,
            global_h: 8,
            global_grid: (0..128).map(|i| (i * 29) as u8).collect(),
            ..Default::default()
        };
        let report = Some(&report);
        let focus = select_focus(report, RadarCtrl::default(), 73, ("", 0.0, 0.0));
        let mut fb = PixelFb::default();
        // Odd dimensions exercise clipped blocks. High zoom exercises the coarse field.
        fb.resize_no_clear(317, 179);
        let mut frames = Vec::new();
        for projection in AirProjection::ALL {
            let ctrl = RadarCtrl {
                projection,
                zoom_step: if projection == AirProjection::Mercator {
                    3
                } else {
                    0
                },
                ..Default::default()
            };
            check_replay(&mut fb, &mut frames, |fb| {
                render_2d_radar_gpu(fb, 293, report, &focus, ctrl, 1_791_072_000, 73, false);
            });
        }
        let cam = GlobeCam {
            lat: focus.cam_lat,
            lon: focus.cam_lon,
            zoom: 1.1,
        };
        check_replay(&mut fb, &mut frames, |fb| {
            render_globe_gpu(fb, 293, report, &focus, cam, 1_791_072_000, 73, false);
        });
        frames
    }

    // The pool is process-wide and initialized once. Isolate both configurations
    // without changing the environment or clearing caches under concurrent tests.
    fn render_in_process(threads: Option<&str>) -> Vec<u8> {
        let mut cmd = Command::new(env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "radar_view::doppler::tests::radar_thread_parity",
            "--nocapture",
        ])
        .env("CYBERCENTER_RADAR_TEST_CHILD", "1")
        .env_remove("CYBERCENTER_THREADS");
        if let Some(n) = threads {
            cmd.env("CYBERCENTER_THREADS", n);
        }
        let output = cmd.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stderr.len(), 317 * 179 * 4 * 7);
        output.stderr
    }

    #[test]
    fn radar_thread_parity() {
        if env::var_os("CYBERCENTER_RADAR_TEST_CHILD").is_some() {
            let frames = theme::with_palette(ThemeId::AmberCrt.palette(), radar_frames);
            // libtest writes its own progress to stdout.
            std::io::stderr().lock().write_all(&frames).unwrap();
            return;
        }
        let serial = render_in_process(Some("1"));
        let parallel = render_in_process(None);
        let max_delta = serial
            .iter()
            .zip(parallel)
            .map(|(&a, b)| a.abs_diff(b))
            .max();
        assert_eq!(max_delta, Some(0));
    }
}
