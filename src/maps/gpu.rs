//! Native HiDPI PixelFb renderers for Orbital Tracking Globe, World Airspace, and network threat ingress radar.
use super::{
    Camera, CoastRing, Globe, Projection, World, arc_point, astro_key, coasts_lod,
    globe_graticules, separate_origin, with_astro_overlays,
};
use crate::{
    holo::{
        cache::{self, BackdropKey},
        color_rgb,
        fb::{PixelFb, bayer4, blend_block_rows},
        palette_hash, pool, sig_hash,
    },
    map_proj::{AirProj, AirProjection},
    model::Point,
    orbit::{EARTH_KM, Vec3, add, cross, direction, dot, scale},
    theme,
};
use std::f64::consts::TAU;

fn apply_cached_backdrop(
    fb: &mut PixelFb,
    slot: usize,
    key: u64,
    render: impl FnOnce(&mut PixelFb),
) {
    let pal = theme::pal();
    let key = BackdropKey {
        tag: 901 + slot as u16,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: palette_hash(pal),
        params: key,
    };
    cache::get_or_render(fb, key, true, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        render(fb);
    });
}

#[inline(always)]
fn quant_deg(deg: f64, fb_w: usize, zoom: f64) -> u64 {
    let step = (90.0 / (fb_w.max(1) as f64 * zoom.max(0.5))).clamp(0.002, 0.15);
    (deg / step).round() as i64 as u64
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_orbital_gpu(
    fb: &mut PixelFb,
    points: &[Point],
    i: usize,
    c: Camera,
    utc: u64,
    kp: f64,
    slew: f32,
) {
    let mut globe = Globe::new_dims(fb.w as f64, fb.h as f64, c);
    if let Some(o) = &points[i].orbit {
        let orbit_ceiling = o.semilatus_km / (1.0 - crate::orbit::norm(o.eccentricity)).max(0.001);
        globe.radius /= (orbit_ceiling / (1.15 * EARTH_KM)).max(1.0);
    }
    globe.focus(scale(
        direction(c.lat, c.lon),
        1.0 + points[i].value / EARTH_KM,
    ));
    let pal = theme::pal();
    let key = sig_hash(&[
        901,
        (globe.center.0 * 4.0).round() as i64 as u64,
        (globe.center.1 * 4.0).round() as i64 as u64,
        (globe.radius * 4.0).round() as u64,
        quant_deg(c.lat, fb.w, c.zoom),
        quant_deg(c.lon, fb.w, c.zoom),
        utc / 60,
        astro_key(kp),
        palette_hash(pal) as u64,
    ]);
    apply_cached_backdrop(fb, 0, key, |fb| {
        render_orbital_backdrop_gpu(fb, &globe, c.zoom, utc, kp);
    });
    draw_orbital_overlays_gpu(fb, &globe, points, i, slew);
}

pub(crate) fn render_orbital_backdrop_gpu(
    fb: &mut PixelFb,
    globe: &Globe,
    zoom: f64,
    utc: u64,
    kp: f64,
) {
    let pal = theme::pal();
    shade_orbital_sphere(
        fb,
        globe,
        utc,
        color_rgb(pal.night_bg),
        color_rgb(pal.primary),
    );
    let grid = color_rgb(pal.grid);
    for ring in globe_graticules() {
        draw_globe_path(
            fb,
            globe,
            ring.iter().copied(),
            grid,
            0.45,
            0.0,
            0.42,
            false,
        );
    }
    let teal = color_rgb(pal.secondary);
    for ring in coasts_lod(fb.w, zoom) {
        if dot(ring.center, globe.front) < -ring.sin_rad - 0.02 {
            continue;
        }
        draw_globe_path(
            fb,
            globe,
            ring.verts.iter().map(|v| v.xyz),
            teal,
            0.62,
            0.0,
            0.94,
            true,
        );
    }
    with_astro_overlays(utc, kp, |ov| {
        draw_globe_path(
            fb,
            globe,
            ov.term_xyz.iter().copied(),
            color_rgb(pal.edge),
            0.6,
            0.6,
            0.65,
            false,
        );
        let aur = color_rgb(if kp >= 5.0 { pal.alert } else { pal.primary });
        for ring in &ov.aurora_xyz {
            draw_globe_path(fb, globe, ring.iter().copied(), aur, 0.75, 2.0, 0.85, true);
        }
    });
    fb.draw_hud_ticks(color_rgb(pal.edge));
}

#[derive(Clone, Copy)]
struct OrbitalShade {
    cx: f32,
    cy: f32,
    inv_r: f32,
    half: f32,
    de: f64,
    dn: f64,
    df: f64,
    night: [u8; 3],
    rim: [u8; 3],
    step: usize,
    stride: usize,
}

impl OrbitalShade {
    fn row(&self, stripe: &mut [u8], y: usize, ri: usize, x0: usize, x1: usize) {
        let ny = (self.cy - (y as f32 + self.half)) * self.inv_r;
        let ny2 = ny * ny;
        if ny2 >= 1.0 {
            return;
        }
        for x in (x0..x1).step_by(self.step) {
            self.block(stripe, x, ri, x0, ny, ny2);
        }
    }

    fn block(&self, stripe: &mut [u8], x: usize, ri: usize, x0: usize, ny: f32, ny2: f32) {
        let ci = (x - x0) / self.step;
        let nx = (x as f32 + self.half - self.cx) * self.inv_r;
        let r2 = nx * nx + ny2;
        if r2 >= 1.0 {
            return;
        }
        let nz = (1.0 - r2).sqrt();
        let sun_dot = f64::from(ny) * self.dn + f64::from(nx) * self.de + f64::from(nz) * self.df;
        let b = bayer4(ci, ri);
        if sun_dot < 0.06 {
            let night_t = ((0.06 - sun_dot) * 6.0).clamp(0.0, 1.0) as f32;
            if night_t > b * 0.85 {
                blend_block_rows(stripe, self.stride, x, self.step, self.night, 215);
            }
        }
        let f = 1.0 - nz;
        let fres = f * f * f.sqrt() * 0.45;
        if fres > b * 0.38 {
            let a = (fres.min(0.42) * 256.0) as u32;
            blend_block_rows(stripe, self.stride, x, self.step, self.rim, a);
        }
    }
}

pub(crate) fn shade_orbital_sphere(
    fb: &mut PixelFb,
    globe: &Globe,
    utc: u64,
    night: [u8; 3],
    rim: [u8; 3],
) {
    let sun = crate::astro::subsolar_vec(utc);
    let (de, dn, df) = (
        dot(globe.east, sun),
        dot(globe.north, sun),
        dot(globe.front, sun),
    );
    let (cx, cy, rad) = (
        globe.center.0 as f32,
        globe.center.1 as f32,
        globe.radius as f32,
    );
    let step = if fb.w >= 720 { 3usize } else { 2usize };
    let x0 = (cx - rad - 1.0).floor().max(0.0) as usize;
    let x1 = ((cx + rad + 1.0).ceil() as usize).min(fb.w);
    let y0 = (cy - rad - 1.0).floor().max(0.0) as usize;
    let y1 = ((cy + rad + 1.0).ceil() as usize).min(fb.h);
    let stride = fb.w * 4;
    let slice_y1 = (y1 + step - 1).min(fb.h);
    let shade = OrbitalShade {
        cx,
        cy,
        inv_r: rad.recip(),
        half: step as f32 * 0.5,
        de,
        dn,
        df,
        night,
        rim,
        step,
        stride,
    };
    if y0 < y1 {
        pool::par_rows_mut(
            &mut fb.rgba[y0 * stride..slice_y1 * stride],
            stride,
            step,
            24,
            |stripe_y0, stripe| {
                let stripe_rows = stripe.len() / stride;
                for local_y in (0..stripe_rows).step_by(step) {
                    let y = y0 + stripe_y0 + local_y;
                    if y >= y1 {
                        break;
                    }
                    shade.row(&mut stripe[local_y * stride..], y, (y - y0) / step, x0, x1);
                }
            },
        );
    }
    fb.ring_aa(cx, cy, rad, rim, 0.85, 2.4, 0.88, true);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_globe_path(
    fb: &mut PixelFb,
    globe: &Globe,
    pts: impl Iterator<Item = Vec3>,
    rgb: [u8; 3],
    hw: f32,
    glow: f32,
    alpha: f32,
    additive: bool,
) {
    let mut prev: Option<(f32, f32)> = None;
    for v in pts {
        let Some(p) = globe.project(v) else {
            prev = None;
            continue;
        };
        let pf = (p.0 as f32, p.1 as f32);
        if let Some(a) = prev {
            if (pf.0 - a.0).abs() + (pf.1 - a.1).abs() < 1.1 {
                continue;
            }
            fb.line_aa(a, pf, rgb, hw, glow, alpha, additive);
        }
        prev = Some(pf);
    }
}

fn draw_orbital_overlays_gpu(
    fb: &mut PixelFb,
    globe: &Globe,
    points: &[Point],
    i: usize,
    slew: f32,
) {
    let pal = theme::pal();
    for j in 1..points.len().min(3) {
        draw_orbit_gpu(fb, globe, &points[(i + j) % points.len()], false);
    }
    draw_orbit_gpu(fb, globe, &points[i], true);
    let mint = color_rgb(pal.primary);
    let white = color_rgb(pal.text);
    let ret = color_rgb(pal.reticle);
    let warn = color_rgb(pal.warn);
    let mut target_xy = None;
    for (idx, p) in points.iter().enumerate() {
        if let Some(xy) = globe.project(scale(direction(p.lat, p.lon), 1.0 + p.value / EARTH_KM)) {
            let pf = (xy.0 as f32, xy.1 as f32);
            if idx == i {
                fb.pixel_blip(pf.0, pf.1, warn, white, 3);
                target_xy = Some(pf);
            } else {
                fb.pixel_blip(pf.0, pf.1, mint, white, 2);
            }
        }
    }
    draw_tracking_sight_gpu(fb, target_xy, ret, warn, slew);
}

fn draw_tracking_sight_gpu(
    fb: &mut PixelFb,
    target_xy: Option<(f32, f32)>,
    ret: [u8; 3],
    warn: [u8; 3],
    slew: f32,
) {
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.5);
    if slew >= 0.99 {
        if let Some((tx, ty)) = target_xy {
            fb.draw_target_reticle(tx, ty, ret, warn, 12.0, true);
        }
        return;
    }
    // During target swap slew: anchor acquisition sight dead-center and tighten smoothly onto target.
    let gap = 12.0 + (1.0 - slew) * 24.0;
    fb.draw_target_reticle(cx, cy, ret, warn, gap, false);
    if let Some((tx, ty)) = target_xy {
        let (dx, dy) = (tx - cx, ty - cy);
        let dist = dx.hypot(dy);
        if dist > gap + 4.0 {
            let max_r = (fb.w.min(fb.h) as f32 * 0.45).max(20.0);
            let scale = (dist.min(max_r)) / dist;
            draw_dashed_line_gpu(fb, (cx, cy), (cx + dx * scale, cy + dy * scale), warn, 8.0);
        }
    }
}

fn draw_dashed_line_gpu(fb: &mut PixelFb, a: (f32, f32), b: (f32, f32), rgb: [u8; 3], seg: f32) {
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    let steps = ((len / seg).ceil() as usize).max(1);
    for k in (0..steps).step_by(2) {
        let t0 = k as f32 / steps as f32;
        let t1 = ((k + 1) as f32 / steps as f32).min(1.0);
        let p0 = (a.0 + (b.0 - a.0) * t0, a.1 + (b.1 - a.1) * t0);
        let p1 = (a.0 + (b.0 - a.0) * t1, a.1 + (b.1 - a.1) * t1);
        fb.line_aa(p0, p1, rgb, 0.55, 0.0, 0.65, true);
    }
}

fn orbit_trig_table() -> &'static [(f64, f64); 141] {
    static LUT: std::sync::OnceLock<[(f64, f64); 141]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|j| (TAU * j as f64 / 140.0).sin_cos()))
}

fn draw_orbit_gpu(fb: &mut PixelFb, globe: &Globe, point: &Point, selected: bool) {
    let Some(o) = &point.orbit else {
        return;
    };
    let pal = theme::pal();
    let u = direction(point.lat, point.lon);
    let v = cross(o.normal, u);
    let (rgb, hw, glow, alpha) = if selected {
        (color_rgb(pal.warn), 0.95, 2.6, 0.96)
    } else {
        (color_rgb(pal.edge), 0.55, 0.5, 0.45)
    };
    let curve = orbit_trig_table().iter().map(|&(s, c)| {
        let d = add(scale(u, c), scale(v, s));
        scale(
            d,
            o.semilatus_km / (EARTH_KM * (1.0 + dot(o.eccentricity, d))),
        )
    });
    draw_globe_path(fb, globe, curve, rgb, hw, glow, alpha, selected);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_air_gpu(
    fb: &mut PixelFb,
    points: &[Point],
    i: usize,
    c: Camera,
    proj_kind: AirProjection,
    utc: u64,
    kp: f64,
    slew: f32,
) {
    let proj = AirProj::new(fb.w as f64, fb.h as f64, c.lat, c.lon, c.zoom, proj_kind);
    let pal = theme::pal();
    let key = sig_hash(&[
        902,
        u64::from(proj_kind.index()),
        quant_deg(c.lat, fb.w, c.zoom),
        quant_deg(c.lon, fb.w, c.zoom),
        (c.zoom * 100.0).round() as u64,
        utc / 60,
        astro_key(kp),
        palette_hash(pal) as u64,
    ]);
    apply_cached_backdrop(fb, 1, key, |fb| {
        render_air_backdrop_gpu(fb, &proj, c.zoom, utc, kp);
    });
    let muted = color_rgb(pal.muted);
    let sec = color_rgb(pal.secondary);
    let white = color_rgb(pal.text);
    let warn = color_rgb(pal.warn);
    let ret = color_rgb(pal.reticle);
    draw_muted_aircraft(fb, &proj, points, i, muted, sec);
    let p = &points[i];
    let target_xy = proj.project(p.lat, p.lon).and_then(|(x, y)| {
        if let Some(deg) = p.aircraft.as_deref().and_then(|a| a.heading) {
            let (s, cs) = deg.to_radians().sin_cos();
            let len = (fb.h as f64 * 0.14).clamp(18.0, 72.0);
            fb.line_aa(
                (x as f32, y as f32),
                ((x + s * len) as f32, (y - cs * len) as f32),
                warn,
                0.9,
                2.0,
                0.95,
                true,
            );
        }
        fb.pixel_blip(x as f32, y as f32, warn, white, 3);
        let on_screen = (0.0..fb.w as f64).contains(&x) && (0.0..fb.h as f64).contains(&y);
        (on_screen || slew < 0.99).then_some((x as f32, y as f32))
    });
    draw_tracking_sight_gpu(fb, target_xy, ret, warn, slew);
}

#[derive(Default)]
struct AirStamps {
    seen: Vec<u64>,
    stamps: Vec<(i16, i16, bool)>,
}

impl AirStamps {
    fn reset(&mut self, fb: &PixelFb) {
        debug_assert!(fb.w <= i16::MAX as usize - 3 && fb.h <= i16::MAX as usize - 2);
        self.stamps.clear();
        // Include clipped blips whose center lies just outside the viewport.
        self.seen.resize(((fb.w + 6) * (fb.h + 4)).div_ceil(64), 0);
        self.seen.fill(0);
    }

    fn push(&mut self, width: usize, x: isize, y: isize) {
        let index = (y + 2) as usize * (width + 6) + (x + 3) as usize;
        let word = &mut self.seen[index >> 6];
        let bit = 1u64 << (index & 63);
        self.stamps.push((x as i16, y as i16, *word & bit == 0));
        *word |= bit;
    }
}

fn draw_muted_aircraft(
    fb: &mut PixelFb,
    proj: &AirProj,
    points: &[Point],
    selected: usize,
    muted: [u8; 3],
    core: [u8; 3],
) {
    let projected = points
        .iter()
        .enumerate()
        .filter(|(idx, _)| *idx != selected)
        .filter_map(|(_, p)| proj.project_dot(p.lat, p.lon));
    if points.len() <= 256 {
        for (x, y) in projected {
            fb.pixel_blip(x as f32, y as f32, muted, core, 2);
        }
        return;
    }
    thread_local! {
        static STAMPS: std::cell::RefCell<AirStamps> = std::cell::RefCell::default();
    }
    STAMPS.with_borrow_mut(|batch| {
        batch.reset(fb);
        // Only the last opaque diamond survives. Preserve draw order for
        // overlapping neighbors and accumulate both glints on every hit.
        for (x, y) in projected.rev() {
            let ix = (x as f32).round() as isize;
            let iy = (y as f32).round() as isize;
            if fb.blip_visible(ix, iy, 2) {
                batch.push(fb.w, ix, iy);
            }
        }
        for &(x, y, last) in batch.stamps.iter().rev() {
            let (x, y) = (isize::from(x), isize::from(y));
            if last {
                fb.stamp_blip(x, y, muted, core, 2);
            } else {
                fb.blip_glints(x, y, muted, 2);
            }
        }
    });
}

fn render_air_backdrop_gpu(fb: &mut PixelFb, proj: &AirProj, zoom: f64, utc: u64, kp: f64) {
    let pal = theme::pal();
    shade_proj_twilight_gpu(fb, proj, utc);
    proj.draw_frame_gpu(fb);
    let teal = color_rgb(pal.secondary);
    for ring in coasts_lod(fb.w, zoom) {
        draw_proj_coast_gpu(fb, proj, ring, teal);
    }
    with_astro_overlays(utc, kp, |ov| {
        draw_proj_poly_gpu(
            fb,
            proj,
            &ov.term_ll,
            color_rgb(pal.edge),
            0.6,
            0.6,
            0.62,
            false,
        );
        let aur = color_rgb(if kp >= 5.0 { pal.alert } else { pal.primary });
        for ring in &ov.aurora_ll {
            draw_proj_poly_gpu(fb, proj, ring, aur, 0.75, 2.0, 0.85, true);
        }
    });
    fb.draw_hud_ticks(color_rgb(pal.edge));
}

fn shade_proj_twilight_gpu(fb: &mut PixelFb, proj: &AirProj, utc: u64) {
    let sun = crate::astro::subsolar_vec(utc);
    let pal = theme::pal();
    let night = color_rgb(pal.night_bg);
    let sec = color_rgb(pal.secondary);
    let dusk = [sec[0] / 3, sec[1] / 2, sec[2] / 2];
    proj.shade_twilight_gpu(fb, sun, night, dusk);
}

fn draw_proj_coast_gpu(fb: &mut PixelFb, proj: &AirProj, ring: &CoastRing, teal: [u8; 3]) {
    if !proj.is_hemisphere_visible(ring.center, ring.sin_rad) {
        return;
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
            if (p.0 - a.0).abs() + (p.1 - a.1).abs() < 1.1 {
                continue;
            }
            fb.line_aa(
                (a.0 as f32, a.1 as f32),
                (p.0 as f32, p.1 as f32),
                teal,
                0.62,
                0.0,
                0.94,
                true,
            );
        }
        prev = Some((p, v.lon));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_proj_poly_gpu(
    fb: &mut PixelFb,
    proj: &AirProj,
    coords: &[(f64, f64)],
    rgb: [u8; 3],
    hw: f32,
    glow: f32,
    alpha: f32,
    additive: bool,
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
            fb.line_aa(
                (a.0 as f32, a.1 as f32),
                (p.0 as f32, p.1 as f32),
                rgb,
                hw,
                glow,
                alpha,
                additive,
            );
        }
        prev = Some((p, lon));
    }
}

fn draw_world_base_gpu(fb: &mut PixelFb, world: &World, zoom: f64) {
    let pal = theme::pal();
    draw_world_grid_gpu(fb, world, color_rgb(pal.grid));
    let teal = color_rgb(pal.secondary);
    let rings: &[CoastRing] = coasts_lod(fb.w, zoom);
    let seam = world.sx * 180.0;
    for ring in rings {
        draw_coast_ring_gpu(fb, world, ring, seam, teal);
    }
}

fn draw_world_grid_gpu(fb: &mut PixelFb, world: &World, grid: [u8; 3]) {
    for lon in (-180..180).step_by(30) {
        let (x, _) = world.xy(0.0, lon as f64);
        if x >= 0.0 && (x as usize) < fb.w {
            fb.vline_1px(x as usize, grid, 0.24, 4);
        }
    }
    for lat in (-60..=60).step_by(30) {
        let (_, y) = world.xy(lat as f64, 0.0);
        if y >= 0.0 && (y as usize) < fb.h {
            fb.hline_1px(y as usize, grid, 0.24, 4);
        }
    }
}

fn draw_coast_ring_gpu(
    fb: &mut PixelFb,
    world: &World,
    ring: &CoastRing,
    seam: f64,
    teal: [u8; 3],
) {
    let mut prev: Option<(f64, f64)> = None;
    for v in &ring.verts {
        let northing = match world.projection {
            Projection::Geographic => v.lat,
            #[cfg(test)]
            Projection::Mercator => v.mercator_y,
        };
        let p = world.project(northing, v.lon);
        if let Some(a) = prev {
            let dx = (p.0 - a.0).abs();
            if dx >= seam {
                prev = Some(p);
                continue;
            }
            if dx + (p.1 - a.1).abs() < 1.1 {
                continue;
            }
            fb.line_aa(
                (a.0 as f32, a.1 as f32),
                (p.0 as f32, p.1 as f32),
                teal,
                0.62,
                0.0,
                0.94,
                true,
            );
        }
        prev = Some(p);
    }
}

pub(super) fn render_threats_gpu(
    fb: &mut PixelFb,
    origins: &[(String, usize, f64, f64)],
    host: (f64, f64),
    tick: u64,
) {
    let cam = Camera {
        lat: 10.0,
        lon: 0.0,
        zoom: 1.0,
    };
    let world = World::new_dims(fb.w as f64, fb.h as f64, cam, Projection::Geographic);
    let pal = theme::pal();
    let host_xy = world.xy(host.0, host.1);
    let mint = color_rgb(pal.primary);
    let key = sig_hash(&[
        903,
        (host.0 * 100.0).round() as i64 as u64,
        (host.1 * 100.0).round() as i64 as u64,
        palette_hash(pal) as u64,
    ]);
    apply_cached_backdrop(fb, 2, key, |fb| {
        draw_world_base_gpu(fb, &world, 1.0);
        for r_mult in [18.0f32, 34.0, 56.0] {
            fb.ring_aa(
                host_xy.0 as f32,
                host_xy.1 as f32,
                r_mult,
                mint,
                0.55,
                0.6,
                0.24,
                true,
            );
        }
        fb.draw_hud_ticks(color_rgb(pal.edge));
    });
    for (idx, (_, _, lat, lon)) in origins.iter().enumerate() {
        let (olat, olon) = separate_origin(*lat, *lon, host.0, host.1);
        let start = world.xy(olat, olon);
        let phase = (tick as f64 * 0.015 + idx as f64 * 0.27) % 1.24;
        draw_ingress_arc_gpu(fb, start, host_xy, phase);
    }
    let white = color_rgb(pal.text);
    fb.pixel_blip(host_xy.0 as f32, host_xy.1 as f32, mint, white, 3);
    fb.draw_target_reticle(
        host_xy.0 as f32,
        host_xy.1 as f32,
        mint,
        color_rgb(pal.reticle),
        12.0,
        true,
    );
}

fn draw_ingress_arc_gpu(fb: &mut PixelFb, start: (f64, f64), target: (f64, f64), phase: f64) {
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    let alert = color_rgb(pal.alert);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    let steps = 40usize;
    let h = fb.h as f64;
    for step in (0..steps).step_by(2) {
        let p0 = arc_point(start, target, step as f64 / steps as f64, h);
        let p1 = arc_point(start, target, (step + 1) as f64 / steps as f64, h);
        fb.line_aa(
            (p0.0 as f32, p0.1 as f32),
            (p1.0 as f32, p1.1 as f32),
            edge,
            0.5,
            0.0,
            0.28,
            false,
        );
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
        let (rgb, hw, glow, alpha) = if age < 0.09 {
            (white, 1.0, 3.2, 0.98)
        } else if age < 0.28 {
            (warn, 0.85, 2.5, 0.90)
        } else if age < 0.60 {
            (alert, 0.72, 1.8, 0.78)
        } else {
            (alert, 0.55, 0.8, 0.36)
        };
        fb.line_aa(
            (prev.0 as f32, prev.1 as f32),
            (next.0 as f32, next.1 as f32),
            rgb,
            hw,
            glow,
            alpha,
            true,
        );
        prev = next;
    }
    fb.pixel_blip(start.0 as f32, start.1 as f32, alert, warn, 3);
    if phase <= 1.0 {
        let packet_head = arc_point(start, target, phase, h);
        fb.dot_glow(
            packet_head.0 as f32,
            packet_head.1 as f32,
            warn,
            1.4,
            5.2,
            0.78,
            true,
        );
        fb.pixel_blip(packet_head.0 as f32, packet_head.1 as f32, warn, white, 2);
    }
    if phase > 0.90 {
        let u = ((phase - 0.90) / 0.34).clamp(0.0, 1.0) as f32;
        let ring_r = 6.0 + u * 36.0;
        let col = if phase < 1.06 { alert } else { warn };
        fb.ring_aa(
            target.0 as f32,
            target.1 as f32,
            ring_r,
            col,
            0.95,
            3.2,
            (1.0 - u) * 0.95,
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_aircraft_match_ordered_blips_including_glints_and_clipping() {
        let proj = AirProj::new(90.0, 45.0, 0.0, 0.0, 2.0, AirProjection::Mercator);
        let points: Vec<_> = (0..4000)
            .map(|i| Point {
                lat: f64::from(i % 7) * 1.3,
                lon: [-96.0, -92.0, -2.0, 0.0, 4.0, 5.0, 92.0, 120.0][i as usize % 8],
                ..Point::default()
            })
            .collect();
        let mut expected = PixelFb::default();
        let mut actual = PixelFb::default();
        let (muted, core) = ([18, 52, 30], [100, 125, 240]);
        for count in [256, 257, 4000] {
            expected.resize_fill_bg(90, 45, [14, 22, 31]);
            actual.resize_fill_bg(90, 45, [14, 22, 31]);
            for p in &points[1..count] {
                let (x, y) = proj.project(p.lat, p.lon).unwrap();
                expected.pixel_blip(x as f32, y as f32, muted, core, 2);
            }
            draw_muted_aircraft(&mut actual, &proj, &points[..count], 0, muted, core);
            assert_eq!(actual.rgba, expected.rgba);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn shade_orbital_reference(
        fb: &mut PixelFb,
        globe: &Globe,
        utc: u64,
        night: [u8; 3],
        rim: [u8; 3],
    ) {
        let sun = crate::astro::subsolar_vec(utc);
        let (de, dn, df) = (
            dot(globe.east, sun),
            dot(globe.north, sun),
            dot(globe.front, sun),
        );
        let (cx, cy, rad) = (
            globe.center.0 as f32,
            globe.center.1 as f32,
            globe.radius as f32,
        );
        let step = if fb.w >= 720 { 3usize } else { 2usize };
        let half = step as f32 * 0.5;
        let x0 = (cx - rad - 1.0).floor().max(0.0) as usize;
        let x1 = ((cx + rad + 1.0).ceil() as usize).min(fb.w);
        let y0 = (cy - rad - 1.0).floor().max(0.0) as usize;
        let y1 = ((cy + rad + 1.0).ceil() as usize).min(fb.h);
        let inv_r = rad.recip();
        for (ri, y) in (y0..y1).step_by(step).enumerate() {
            let ny = (cy - (y as f32 + half)) * inv_r;
            let ny2 = ny * ny;
            if ny2 >= 1.0 {
                continue;
            }
            for (ci, x) in (x0..x1).step_by(step).enumerate() {
                let nx = (x as f32 + half - cx) * inv_r;
                let r2 = nx * nx + ny2;
                if r2 >= 1.0 {
                    continue;
                }
                let nz = (1.0 - r2).sqrt();
                let sun_dot = f64::from(ny) * dn + f64::from(nx) * de + f64::from(nz) * df;
                let b = bayer4(ci, ri);
                if sun_dot < 0.06 {
                    let night_t = ((0.06 - sun_dot) * 6.0).clamp(0.0, 1.0) as f32;
                    if night_t > b * 0.85 {
                        fb.blend_block_u8(x, y, step, night, 215);
                    }
                }
                let f = 1.0 - nz;
                let fres = f * f * f.sqrt() * 0.45;
                if fres > b * 0.38 {
                    let a = (fres.min(0.42) * 256.0) as u32;
                    fb.blend_block_u8(x, y, step, rim, a);
                }
            }
        }
        fb.ring_aa(cx, cy, rad, rim, 0.85, 2.4, 0.88, true);
    }

    #[test]
    fn orbital_sphere_parallel_matches_serial_reference_bit_exactly() {
        for (w, h) in [(321usize, 181usize), (722, 240)] {
            let globe = Globe::centered(w as f64, h as f64, 18.0, -42.0, 1.0);
            let mut actual = PixelFb::default();
            let mut expected = PixelFb::default();
            actual.resize_fill_bg(w, h, [9, 10, 11]);
            expected.resize_fill_bg(w, h, [9, 10, 11]);
            shade_orbital_sphere(
                &mut actual,
                &globe,
                1_700_000_000,
                [2, 8, 16],
                [90, 180, 160],
            );
            shade_orbital_reference(
                &mut expected,
                &globe,
                1_700_000_000,
                [2, 8, 16],
                [90, 180, 160],
            );
            assert_eq!(actual.rgba, expected.rgba, "{w}x{h}");
        }
    }
}
