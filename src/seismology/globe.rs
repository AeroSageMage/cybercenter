//! 3D Holographic Tectonic Earth engine for the Seismology channel.
//! Renders the cached translucent sphere, PB2002 tectonic plate boundaries,
//! 3D tangent-plane P/S seismic waves, holographic volcano caldera cones,
//! submarine hydrothermal vents, kinetic plate-motion slip pulses, and Braille fallback.
use super::{
    SeismicView,
    plates::{self, BoundaryClass, PlateChain},
};
use crate::{
    holo::{
        braille::BrailleGrid,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        palette_hash, pool, sig_hash,
    },
    maps::{Globe, coasts_lod, globe_graticule_rings, gpu},
    model::{SeismicEvent, SeismicKind},
    orbit::{Vec3, add, cross, direction, dot, norm, scale},
    palette::Palette,
    theme::{self, AMBER, CORAL, EDGE, MINT, TEAL},
};
use ratatui::style::Color;
use std::f64::consts::TAU;

pub(super) type Pixel = (f32, f32);
pub(super) type Dot = (f64, f64);

#[derive(Clone, Copy)]
pub(super) struct CamPose {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
}

#[derive(Clone, Copy)]
pub(super) struct RenderCtx<'a> {
    pub view: SeismicView,
    pub events: &'a [&'a SeismicEvent],
    pub active: Option<&'a SeismicEvent>,
    pub cam: CamPose,
    pub tick: u64,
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

    fn geo_ring_pt(self, theta_trig: (f64, f64), ang: f64, lift: f64) -> Vec3 {
        let (sa, ca) = ang.sin_cos();
        let (st, ct) = theta_trig;
        let tang = add(scale(self.east, ca), scale(self.north, sa));
        let unit = add(scale(self.n, ct), scale(tang, st));
        scale(unit, 1.0 + lift)
    }

    fn local_pt(self, ex: f64, ny: f64, alt: f64) -> Vec3 {
        add(
            add(scale(self.east, ex), scale(self.north, ny)),
            scale(self.n, 1.0 + alt),
        )
    }
}

#[inline]
pub(super) fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let k = t.clamp(0.0, 1.0);
    let inv = 1.0 - k;
    [
        (f32::from(a[0]) * inv + f32::from(b[0]) * k) as u8,
        (f32::from(a[1]) * inv + f32::from(b[1]) * k) as u8,
        (f32::from(a[2]) * inv + f32::from(b[2]) * k) as u8,
    ]
}

#[inline]
pub(super) fn event_hash(ev: &SeismicEvent) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in ev.id.bytes().chain(ev.name.bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^ (ev.lat.to_bits() >> 16) ^ (ev.lon.to_bits() >> 24)
}

#[inline]
pub(super) fn snap_pixel((x, y): Dot) -> Pixel {
    ((x as f32).floor() + 0.5, (y as f32).floor() + 0.5)
}

pub(super) fn build_globe(w: f64, h: f64, cam: CamPose) -> Globe {
    let mut g = Globe::centered(w, h, cam.lat, cam.lon, 1.0);
    let extent = w.min(h).max(1.0);
    g.radius = (extent * 0.395 * cam.zoom).max(4.0);
    g
}

pub(super) fn render_gpu(fb: &mut PixelFb, safe_w: usize, ctx: &RenderCtx<'_>) -> Option<Pixel> {
    let globe = build_globe(safe_w as f64, fb.h as f64, ctx.cam);
    paint_geo_backdrop(fb, &globe, ctx);
    draw_scan_meridian(fb, &globe, ctx.tick, theme::pal());
    draw_plate_boundaries_gpu(fb, &globe, ctx);
    if ctx.view == SeismicView::Plates {
        draw_strain_halos_gpu(fb, &globe, ctx);
    }
    draw_events_gpu(fb, &globe, ctx);
    draw_active_beacon_gpu(fb, &globe, ctx)
}

pub(super) fn render_braille(grid: &mut BrailleGrid, ctx: &RenderCtx<'_>) -> Option<Dot> {
    let globe = build_globe(grid.width(), grid.height(), ctx.cam);
    globe.earth(grid, None, 0.0);
    draw_plates_braille(grid, &globe, ctx.view);
    draw_events_braille(grid, &globe, ctx);
    let active = ctx.active?;
    let v = direction(active.lat, active.lon);
    let pt = globe.project(v)?;
    let ink = event_braille_color(active);
    grid.ring(pt, 2.8, ink, 5);
    grid.dot(pt.0, pt.1, ink, 5);
    Some(pt)
}

fn sphere_backdrop_key(fb: &PixelFb, g: &Globe) -> BackdropKey {
    BackdropKey {
        tag: 307,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: palette_hash(theme::pal()),
        params: sig_hash(&[
            (g.center.0 * 4.0).round() as i64 as u64,
            (g.center.1 * 4.0).round() as i64 as u64,
            (g.radius * 4.0).round() as u64,
        ]),
    }
}

fn geo_backdrop_key(fb: &PixelFb, g: &Globe, ctx: &RenderCtx<'_>) -> BackdropKey {
    BackdropKey {
        tag: 308,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: palette_hash(theme::pal()),
        params: sig_hash(&[
            g.center.0.to_bits(),
            g.center.1.to_bits(),
            g.radius.to_bits(),
            ctx.cam.lat.to_bits(),
            ctx.cam.lon.to_bits(),
            ctx.cam.zoom.to_bits(),
            u64::from(ctx.view == SeismicView::Plates),
        ]),
    }
}

fn paint_sphere_backdrop(fb: &mut PixelFb, g: &Globe) {
    let key = sphere_backdrop_key(fb, g);
    cache::get_or_render(fb, key, false, |fb| {
        shade_holo_sphere(fb, g);
    });
}

fn paint_geo_backdrop(fb: &mut PixelFb, g: &Globe, ctx: &RenderCtx<'_>) {
    let key = geo_backdrop_key(fb, g, ctx);
    cache::get_or_render(fb, key, true, |fb| {
        paint_sphere_backdrop(fb, g);
        draw_geography_gpu(fb, g, ctx);
    });
}

fn shade_holo_sphere(fb: &mut PixelFb, g: &Globe) {
    let pal = theme::pal();
    fb.fill_bg(color_rgb(pal.panel));
    let (cx, cy, r) = (g.center.0 as f32, g.center.1 as f32, g.radius as f32);
    let core = color_rgb(pal.night_bg);
    let rim = color_rgb(pal.secondary);
    let prim = color_rgb(pal.primary);
    fill_sphere_disc(fb, (cx, cy), r, core, rim, prim);
    draw_sphere_rings_and_ticks(fb, (cx, cy), r, pal);
}

fn fill_sphere_disc(
    fb: &mut PixelFb,
    center: (f32, f32),
    r: f32,
    core: [u8; 3],
    rim: [u8; 3],
    prim: [u8; 3],
) {
    let (cx, cy) = center;
    let inv = 1.0 / r.max(1.0);
    let y0 = (cy - r).floor().max(0.0) as usize;
    let y1 = ((cy + r).ceil() as usize).min(fb.h);
    let stride = fb.w * 4;
    let width = fb.w;
    if y0 >= y1 {
        return;
    }
    pool::par_rows_mut(
        &mut fb.rgba[y0 * stride..y1 * stride],
        stride,
        1,
        24,
        |stripe_y0, stripe| {
            for (local_y, row) in stripe.chunks_mut(stride).enumerate() {
                let j = y0 + stripe_y0 + local_y;
                let dy = (j as f32 + 0.5 - cy) * inv;
                let half = r * (1.0 - dy * dy).max(0.0).sqrt();
                let x0 = (cx - half).floor().max(0.0) as usize;
                let x1 = ((cx + half).ceil() as usize).min(width);
                let scan = if (j & 3) == 0 { 0.94 } else { 1.0 };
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
                    let dx = (i as f32 + 0.5 - cx) * inv;
                    let d2 = (dx * dx + dy * dy).min(1.0);
                    let col = sphere_texel(d2, dy, scan, core, rim, prim);
                    *px = [col[0], col[1], col[2], 255];
                }
            }
        },
    );
}

#[inline(always)]
fn sphere_texel(
    d2: f32,
    dy: f32,
    scan: f32,
    core: [u8; 3],
    rim: [u8; 3],
    prim: [u8; 3],
) -> [u8; 3] {
    let d4 = d2 * d2;
    let rim_glow = (0.04 + 0.34 * d4 * d2 + 0.05 * (1.0 - dy)).clamp(0.0, 0.72);
    let spec = (d4 * d4 * 0.24).clamp(0.0, 0.28);
    let inv = 1.0 - rim_glow;
    [
        ((f32::from(core[0]) * inv + f32::from(rim[0]) * rim_glow + f32::from(prim[0]) * spec)
            * scan)
            .min(255.0) as u8,
        ((f32::from(core[1]) * inv + f32::from(rim[1]) * rim_glow + f32::from(prim[1]) * spec)
            * scan)
            .min(255.0) as u8,
        ((f32::from(core[2]) * inv + f32::from(rim[2]) * rim_glow + f32::from(prim[2]) * spec)
            * scan)
            .min(255.0) as u8,
    ]
}

fn sphere_tick_trig() -> &'static [(f32, f32); 72] {
    static LUT: std::sync::OnceLock<[(f32, f32); 72]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|k| {
            let (s, c) = (k as f64 * TAU / 72.0).sin_cos();
            (c as f32, s as f32)
        })
    })
}

fn draw_sphere_rings_and_ticks(fb: &mut PixelFb, center: (f32, f32), r: f32, pal: Palette) {
    let (cx, cy) = center;
    let rim = color_rgb(pal.secondary);
    let prim = color_rgb(pal.primary);
    let edge = color_rgb(pal.edge);
    fb.ring_aa(cx, cy, r, rim, 0.72, 2.0, 0.92, true);
    fb.ring_aa(cx, cy, r * 1.062, edge, 0.50, 0.0, 0.58, false);
    if r < 24.0 {
        return;
    }
    for (k, &(cf, sf)) in sphere_tick_trig().iter().enumerate() {
        let major = k.is_multiple_of(6);
        let cardinal = k.is_multiple_of(18);
        let outer = if cardinal {
            1.145
        } else if major {
            1.120
        } else {
            1.084
        };
        let col = if cardinal { prim } else { rim };
        let alpha = if cardinal { 0.80 } else { 0.48 };
        fb.line_aa(
            (cx + cf * r * 1.048, cy + sf * r * 1.048),
            (cx + cf * r * outer, cy + sf * r * outer),
            col,
            0.50,
            0.0,
            alpha,
            false,
        );
    }
}

fn draw_geography_gpu(fb: &mut PixelFb, g: &Globe, ctx: &RenderCtx<'_>) {
    let pal = theme::pal();
    let grid_col = color_rgb(pal.grid);
    for ring in globe_graticule_rings() {
        gpu::draw_globe_path(
            fb,
            g,
            ring.iter().copied(),
            grid_col,
            0.45,
            0.0,
            0.48,
            false,
        );
    }
    let coast_alpha = if ctx.view == SeismicView::Plates {
        0.52
    } else {
        0.78
    };
    let coast_col = color_rgb(pal.secondary);
    for coast in coasts_lod((g.center.0 * 2.0) as usize, ctx.cam.zoom) {
        if dot(coast.center, g.front) >= -coast.sin_rad - 0.02 {
            gpu::draw_globe_path(
                fb,
                g,
                coast.verts.iter().map(|v| v.xyz),
                coast_col,
                0.50,
                0.0,
                coast_alpha,
                false,
            );
        }
    }
}

fn draw_scan_meridian(fb: &mut PixelFb, g: &Globe, tick: u64, pal: Palette) {
    let lon = (tick % 360) as f64 - 180.0;
    let lead = (-82..=82)
        .step_by(4)
        .map(|lat| direction(f64::from(lat), lon));
    gpu::draw_globe_path(fb, g, lead, color_rgb(pal.primary), 0.42, 0.0, 0.24, false);
}

fn draw_plate_boundaries_gpu(fb: &mut PixelFb, g: &Globe, ctx: &RenderCtx<'_>) {
    let pal = theme::pal();
    let boost = matches!(ctx.view, SeismicView::Plates | SeismicView::All);
    let plates_only = ctx.view == SeismicView::Plates;
    let r_scale = (g.radius as f32 / 260.0).clamp(0.42, 1.15);
    for chain in plates::chains() {
        if dot(chain.center, g.front) < -chain.sin_rad - 0.03 {
            continue;
        }
        draw_plate_chain_gpu(fb, g, chain, pal, boost, plates_only, r_scale);
        if plates_only && chain.velocity_mm_yr >= 35.0 {
            draw_kinetic_slip_pulses(fb, g, chain, ctx.tick, pal, r_scale);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_plate_chain_gpu(
    fb: &mut PixelFb,
    g: &Globe,
    chain: &PlateChain,
    pal: Palette,
    boost: bool,
    plates_only: bool,
    r_scale: f32,
) {
    let mut prev: Option<(Pixel, f64)> = None;
    let mut arc_acc = 0.0_f32;
    let mut seg_idx = 0usize;
    let tick_step = (14.5 * r_scale).max(8.0);
    for v in &chain.verts {
        let z = dot(v.xyz, g.front);
        if z <= 0.02 {
            prev = None;
            continue;
        }
        let Some(p) = g.project(v.xyz) else {
            prev = None;
            continue;
        };
        let pf = (p.0 as f32, p.1 as f32);
        if let Some((a, za)) = prev {
            let dist = (pf.0 - a.0).hypot(pf.1 - a.1);
            if dist < 1.35 {
                continue;
            }
            if dist > g.radius as f32 * 0.45 {
                prev = Some((pf, z));
                continue;
            }
            let depth = (0.34 + 0.66 * ((za + z) * 0.5).clamp(0.0, 1.0)) as f32;
            arc_acc += dist;
            let tick_due = arc_acc >= tick_step;
            if tick_due {
                arc_acc = 0.0;
            }
            draw_plate_seg(
                fb,
                (a, pf),
                chain,
                pal,
                depth,
                boost,
                plates_only,
                tick_due,
                seg_idx,
                r_scale,
            );
            seg_idx += 1;
        }
        prev = Some((pf, z));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_plate_seg(
    fb: &mut PixelFb,
    seg: (Pixel, Pixel),
    chain: &PlateChain,
    pal: Palette,
    depth: f32,
    boost: bool,
    plates_only: bool,
    tick_due: bool,
    seg_idx: usize,
    r_scale: f32,
) {
    match chain.class {
        BoundaryClass::Subduction => {
            draw_subduction_seg(
                fb,
                seg,
                chain,
                pal,
                depth,
                boost,
                plates_only,
                tick_due,
                r_scale,
            );
        }
        BoundaryClass::Divergent => {
            draw_divergent_seg(fb, seg, pal, depth, boost, tick_due, r_scale);
        }
        BoundaryClass::Transform => {
            draw_transform_seg(fb, seg, pal, depth, boost, seg_idx);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_subduction_seg(
    fb: &mut PixelFb,
    (a, b): (Pixel, Pixel),
    chain: &PlateChain,
    pal: Palette,
    depth: f32,
    boost: bool,
    plates_only: bool,
    tick_due: bool,
    r_scale: f32,
) {
    let fast = chain.velocity_mm_yr >= 55.0;
    let col = if fast && plates_only {
        color_rgb(pal.alert)
    } else {
        lerp_rgb(color_rgb(pal.warn), color_rgb(pal.alert), 0.48)
    };
    let (hw, glow, alpha) = if plates_only {
        (0.68 * r_scale.max(0.68), 1.5 * r_scale, 0.94 * depth)
    } else if boost {
        (0.58 * r_scale.max(0.72), 1.0 * r_scale, 0.84 * depth)
    } else {
        (0.48, 0.0, 0.50 * depth)
    };
    fb.line_aa(a, b, col, hw, glow, alpha, boost);
    if tick_due && boost && r_scale > 0.55 {
        draw_subduction_chevron(fb, a, b, col, alpha, r_scale);
    }
}

fn draw_subduction_chevron(
    fb: &mut PixelFb,
    a: Pixel,
    b: Pixel,
    col: [u8; 3],
    alpha: f32,
    r_scale: f32,
) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy).max(1e-3);
    let (tx, ty) = (dx / len, dy / len);
    let (nx, ny) = (-ty, tx);
    let mid = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
    let h = 4.2 * r_scale;
    let w = 2.1 * r_scale;
    let tip = (mid.0 + nx * h, mid.1 + ny * h);
    let p0 = (mid.0 - tx * w, mid.1 - ty * w);
    let p1 = (mid.0 + tx * w, mid.1 + ty * w);
    fb.line_aa(p0, tip, col, 0.46, 0.0, alpha * 0.88, false);
    fb.line_aa(p1, tip, col, 0.46, 0.0, alpha * 0.88, false);
}

#[allow(clippy::too_many_arguments)]
fn draw_divergent_seg(
    fb: &mut PixelFb,
    (a, b): (Pixel, Pixel),
    pal: Palette,
    depth: f32,
    boost: bool,
    tick_due: bool,
    r_scale: f32,
) {
    let col = lerp_rgb(color_rgb(pal.primary), color_rgb(pal.secondary), 0.45);
    let alpha = (if boost { 0.84 } else { 0.45 }) * depth;
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy).max(1e-3);
    let sep = (1.30 * r_scale).clamp(0.6, 1.45);
    let (nx, ny) = (-dy / len * sep, dx / len * sep);
    fb.line_aa(
        (a.0 + nx, a.1 + ny),
        (b.0 + nx, b.1 + ny),
        col,
        0.46,
        0.0,
        alpha,
        false,
    );
    fb.line_aa(
        (a.0 - nx, a.1 - ny),
        (b.0 - nx, b.1 - ny),
        col,
        0.46,
        0.0,
        alpha,
        false,
    );
    if tick_due && boost && r_scale > 0.55 {
        let mid = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
        fb.line_aa(
            (mid.0 - nx * 2.1, mid.1 - ny * 2.1),
            (mid.0 + nx * 2.1, mid.1 + ny * 2.1),
            col,
            0.45,
            0.0,
            alpha * 0.85,
            false,
        );
    }
}

fn draw_transform_seg(
    fb: &mut PixelFb,
    (a, b): (Pixel, Pixel),
    pal: Palette,
    depth: f32,
    boost: bool,
    seg_idx: usize,
) {
    if !boost && seg_idx.is_multiple_of(2) {
        return;
    }
    let col = lerp_rgb(color_rgb(pal.reticle), color_rgb(pal.kernel), 0.42);
    let alpha = (if boost { 0.72 } else { 0.38 }) * depth;
    let mid = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
    let end = if seg_idx.is_multiple_of(2) { b } else { mid };
    fb.line_aa(a, end, col, 0.48, 0.0, alpha, false);
}

fn draw_kinetic_slip_pulses(
    fb: &mut PixelFb,
    g: &Globe,
    chain: &PlateChain,
    tick: u64,
    pal: Palette,
    r_scale: f32,
) {
    let n = chain.verts.len();
    if n < 2 {
        return;
    }
    let speed = 0.008 + chain.velocity_mm_yr * 0.00038;
    let seed = (chain.pair.bytes().fold(0usize, |a, b| a + usize::from(b)) % 17) as f64 * 0.058;
    let col = match chain.class {
        BoundaryClass::Subduction => color_rgb(pal.warn),
        BoundaryClass::Divergent => color_rgb(pal.primary),
        BoundaryClass::Transform => color_rgb(pal.reticle),
    };
    let white = color_rgb(pal.text);
    for slot in 0..2 {
        let phase = (tick as f64 * speed + seed + slot as f64 * 0.5).fract();
        let pos = phase * (n - 1) as f64;
        let idx = (pos.floor() as usize).min(n - 2);
        let frac = pos - idx as f64;
        let cur = norm_lerp(chain.verts[idx].xyz, chain.verts[idx + 1].xyz, frac);
        if dot(cur, g.front) <= 0.05 {
            continue;
        }
        if let Some(p) = g.project(cur) {
            let pf = (p.0 as f32, p.1 as f32);
            fb.dot_glow(pf.0, pf.1, col, 1.0 * r_scale, 2.8 * r_scale, 0.88, true);
            fb.dot_glow(pf.0, pf.1, white, 0.65, 1.1, 0.94, true);
        }
    }
}

fn norm_lerp(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    let raw = [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ];
    let len = norm(raw).max(1e-6);
    scale(raw, 1.0 / len)
}

fn draw_strain_halos_gpu(fb: &mut PixelFb, g: &Globe, ctx: &RenderCtx<'_>) {
    let pal = theme::pal();
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    for ev in ctx.events.iter().take(48) {
        let v = direction(ev.lat, ev.lon);
        let z = dot(v, g.front);
        if z <= 0.08 {
            continue;
        }
        if let Some(p) = g.project(v) {
            let mag = (ev.magnitude.max(3.0) / 7.5).clamp(0.35, 1.2) as f32;
            let glow = (12.0 + mag * 18.0) * (g.radius as f32 / 240.0).clamp(0.45, 1.45);
            let col = if ev.magnitude >= 5.5 || ev.slip_mm_yr >= 65.0 {
                alert
            } else {
                warn
            };
            fb.dot_glow(
                p.0 as f32,
                p.1 as f32,
                col,
                2.2,
                glow,
                0.32 * z as f32,
                true,
            );
        }
    }
}

fn draw_events_gpu(fb: &mut PixelFb, g: &Globe, ctx: &RenderCtx<'_>) {
    let pal = theme::pal();
    for ev in ctx.events.iter().take(120) {
        let frame = TangentFrame::from_lat_lon(ev.lat, ev.lon);
        let z = dot(frame.n, g.front);
        if z <= 0.04 {
            continue;
        }
        let is_active = ctx
            .active
            .is_some_and(|a| a.id == ev.id && a.name == ev.name);
        match ev.kind {
            SeismicKind::Earthquake => {
                draw_earthquake_gpu(fb, g, ev, frame, z as f32, ctx.tick, pal, is_active);
            }
            SeismicKind::Volcano => {
                draw_volcano_gpu(fb, g, ev, frame, z as f32, ctx.tick, pal, is_active);
            }
            SeismicKind::SubmarineVolcano => {
                draw_submarine_gpu(fb, g, ev, frame, z as f32, ctx.tick, pal, is_active);
            }
            SeismicKind::PlateShift => {
                draw_plate_shift_gpu(fb, g, ev, frame, z as f32, ctx.tick, pal, is_active);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_earthquake_gpu(
    fb: &mut PixelFb,
    g: &Globe,
    ev: &SeismicEvent,
    frame: TangentFrame,
    z: f32,
    tick: u64,
    pal: Palette,
    is_active: bool,
) {
    let mag_n = ((ev.magnitude - 3.0) / 4.5).clamp(0.18, 1.25);
    let seed = (event_hash(ev) % 100) as f64 * 0.01;
    let hyp_col = depth_color(ev.depth_km, pal);
    let p_col = lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.text), 0.42);
    let s_col = lerp_rgb(hyp_col, color_rgb(pal.warn), 0.30);
    let phase_p = (tick as f64 * 0.024 + seed).fract();
    let phase_s = (tick as f64 * 0.015 + seed).fract();
    let r_p = 0.018 + phase_p * (0.068 + 0.082 * mag_n);
    let r_s = 0.012 + phase_s * (0.045 + 0.060 * mag_n);
    let boost = if is_active { 1.15 } else { 0.88 };
    draw_geodesic_ring_gpu(
        fb,
        g,
        frame,
        r_p,
        0.0,
        p_col,
        0.55,
        0.8,
        ((1.0 - phase_p as f32).powf(1.2) * 0.85 * z * boost).min(1.0),
        true,
    );
    draw_geodesic_ring_gpu(
        fb,
        g,
        frame,
        r_s,
        0.0,
        s_col,
        0.74,
        1.8,
        ((1.0 - phase_s as f32) * 0.92 * z * boost).min(1.0),
        true,
    );
    if ev.magnitude >= 6.0 {
        let p2 = (phase_p + 0.5).fract();
        draw_geodesic_ring_gpu(
            fb,
            g,
            frame,
            0.018 + p2 * (0.068 + 0.082 * mag_n),
            0.0,
            p_col,
            0.48,
            0.5,
            ((1.0 - p2 as f32).powf(1.3) * 0.65 * z).min(1.0),
            true,
        );
    }
    draw_quake_spike_and_core(fb, g, frame, mag_n, hyp_col, pal);
    if ev.tsunami {
        draw_tsunami_beacon(fb, g, frame, tick, pal, z);
    }
}

fn draw_quake_spike_and_core(
    fb: &mut PixelFb,
    g: &Globe,
    frame: TangentFrame,
    mag_n: f64,
    hyp_col: [u8; 3],
    pal: Palette,
) {
    let white = color_rgb(pal.text);
    let Some(base) = g.project(frame.n) else {
        return;
    };
    let spike = scale(frame.n, 1.028 + 0.082 * mag_n);
    if let Some(top) = g.project(spike) {
        fb.line_aa(
            (base.0 as f32, base.1 as f32),
            (top.0 as f32, top.1 as f32),
            hyp_col,
            0.75,
            1.8,
            0.95,
            true,
        );
        fb.dot_glow(top.0 as f32, top.1 as f32, white, 1.1, 2.6, 0.96, true);
    }
    let core_r = (1.4 + mag_n as f32 * 1.4).clamp(1.2, 3.3);
    fb.dot_glow(
        base.0 as f32,
        base.1 as f32,
        hyp_col,
        core_r,
        core_r * 2.2,
        0.92,
        true,
    );
    fb.pixel_blip(base.0 as f32, base.1 as f32, hyp_col, white, 2);
}

fn draw_tsunami_beacon(
    fb: &mut PixelFb,
    g: &Globe,
    frame: TangentFrame,
    tick: u64,
    pal: Palette,
    z: f32,
) {
    let alert = color_rgb(pal.alert);
    let white = color_rgb(pal.text);
    let p0 = ((tick as f64) * 0.026).fract();
    let p1 = (p0 + 0.5).fract();
    for (idx, p) in [p0, p1].into_iter().enumerate() {
        let col = if idx == 0 && (tick / 6).is_multiple_of(2) {
            white
        } else {
            alert
        };
        draw_geodesic_ring_gpu(
            fb,
            g,
            frame,
            0.040 + p * 0.135,
            0.0,
            col,
            0.90,
            2.4,
            (1.0 - p as f32) * 0.95 * z,
            true,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_volcano_gpu(
    fb: &mut PixelFb,
    g: &Globe,
    ev: &SeismicEvent,
    frame: TangentFrame,
    z: f32,
    tick: u64,
    pal: Palette,
    is_active: bool,
) {
    let halo = volcano_alert_color(&ev.alert, pal);
    let molten = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    let base_r = if is_active { 0.044 } else { 0.032 };
    let rim_r = base_r * 0.34;
    let cone_h = 0.068 + ev.magnitude.clamp(0.0, 6.0) * 0.012;
    draw_geodesic_ring_gpu(
        fb,
        g,
        frame,
        base_r * 1.55,
        0.0,
        halo,
        0.58,
        1.4,
        0.78 * z,
        true,
    );
    draw_caldera_cone_3d(fb, g, frame, base_r, rim_r, cone_h, halo, molten, z);
    draw_volcano_plume(fb, g, frame, cone_h, tick, event_hash(ev), halo, white, z);
}

#[allow(clippy::too_many_arguments)]
fn draw_caldera_cone_3d(
    fb: &mut PixelFb,
    g: &Globe,
    frame: TangentFrame,
    base_r: f64,
    rim_r: f64,
    cone_h: f64,
    halo: [u8; 3],
    molten: [u8; 3],
    z: f32,
) {
    let mut base_pts = [(0.0f32, 0.0f32); 6];
    let mut rim_pts = [(0.0f32, 0.0f32); 6];
    let base_trig = base_r.sin_cos();
    let rim_trig = rim_r.sin_cos();
    for k in 0..6 {
        let ang = k as f64 * (TAU / 6.0) + 0.35;
        let (Some(bp), Some(rp)) = (
            g.project(frame.geo_ring_pt(base_trig, ang, 0.0)),
            g.project(frame.geo_ring_pt(rim_trig, ang, cone_h)),
        ) else {
            return;
        };
        base_pts[k] = (bp.0 as f32, bp.1 as f32);
        rim_pts[k] = (rp.0 as f32, rp.1 as f32);
    }
    for k in 0..6 {
        let nxt = (k + 1) % 6;
        fb.fill_tri_over(base_pts[k], base_pts[nxt], rim_pts[k], halo, 0.14 * z);
        fb.line_aa(base_pts[k], base_pts[nxt], halo, 0.58, 0.9, 0.82 * z, true);
        fb.line_aa(base_pts[k], rim_pts[k], halo, 0.62, 1.1, 0.88 * z, true);
        fb.line_aa(rim_pts[k], rim_pts[nxt], molten, 0.72, 1.6, 0.96 * z, true);
    }
    if let Some(tip) = g.project(scale(frame.n, 1.0 + cone_h)) {
        fb.dot_glow(tip.0 as f32, tip.1 as f32, molten, 2.0, 5.4, 0.96 * z, true);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_volcano_plume(
    fb: &mut PixelFb,
    g: &Globe,
    frame: TangentFrame,
    cone_h: f64,
    tick: u64,
    seed: u64,
    halo: [u8; 3],
    white: [u8; 3],
    z: f32,
) {
    for k in 0..8u64 {
        let phase = ((tick as f64) * 0.022 + k as f64 / 8.0 + (seed % 19) as f64 * 0.05).fract();
        let alt = cone_h + phase * 0.115;
        let swirl = phase * 5.0 + k as f64 * 0.95;
        let spread = 0.005 + phase * 0.024;
        let pt3 = frame.local_pt(swirl.cos() * spread, swirl.sin() * spread, alt);
        if let Some(p) = g.project(pt3) {
            let col = lerp_rgb(halo, white, (phase as f32) * 0.65);
            let alpha = (1.0 - phase as f32).powf(1.1) * 0.92 * z;
            fb.dot_glow(
                p.0 as f32,
                p.1 as f32,
                col,
                0.95 + (1.0 - phase as f32) * 0.9,
                2.6,
                alpha,
                true,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_submarine_gpu(
    fb: &mut PixelFb,
    g: &Globe,
    ev: &SeismicEvent,
    frame: TangentFrame,
    z: f32,
    tick: u64,
    pal: Palette,
    is_active: bool,
) {
    let swarm = is_swarm_alert(&ev.alert);
    let sec = color_rgb(pal.secondary);
    let bio = lerp_rgb(sec, color_rgb(pal.reticle), 0.48);
    let accent = if swarm && (tick / 5).is_multiple_of(2) {
        color_rgb(pal.warn)
    } else if swarm {
        lerp_rgb(color_rgb(pal.warn), sec, 0.45)
    } else {
        bio
    };
    let seed = (event_hash(ev) % 97) as f64 * 0.01;
    let p0 = (tick as f64 * 0.018 + seed).fract();
    let p1 = (p0 + 0.5).fract();
    let reach = if is_active || swarm { 0.125 } else { 0.085 };
    for p in [p0, p1] {
        draw_geodesic_ring_gpu(
            fb,
            g,
            frame,
            0.016 + p * reach,
            0.0,
            accent,
            0.60,
            1.4,
            (1.0 - p as f32) * 0.88 * z,
            true,
        );
    }
    draw_hydrothermal_vent_3d(fb, g, frame, accent, color_rgb(pal.text), tick, seed, z);
}

#[allow(clippy::too_many_arguments)]
fn draw_hydrothermal_vent_3d(
    fb: &mut PixelFb,
    g: &Globe,
    frame: TangentFrame,
    col: [u8; 3],
    white: [u8; 3],
    tick: u64,
    seed: f64,
    z: f32,
) {
    let h_vent = 0.085;
    if let (Some(b), Some(t)) = (g.project(frame.n), g.project(scale(frame.n, 1.0 + h_vent))) {
        fb.line_aa(
            (b.0 as f32, b.1 as f32),
            (t.0 as f32, t.1 as f32),
            col,
            1.0,
            2.6,
            0.94 * z,
            true,
        );
        fb.dot_glow(t.0 as f32, t.1 as f32, col, 1.8, 4.8, 0.94 * z, true);
        fb.pixel_blip(b.0 as f32, b.1 as f32, col, white, 2);
    }
    for s in [-0.014, 0.014] {
        if let (Some(bl), Some(tl)) = (
            g.project(frame.local_pt(s, 0.0, 0.0)),
            g.project(frame.local_pt(s * 0.35, 0.0, h_vent * 0.88)),
        ) {
            fb.line_aa(
                (bl.0 as f32, bl.1 as f32),
                (tl.0 as f32, tl.1 as f32),
                col,
                0.52,
                0.8,
                0.74 * z,
                true,
            );
        }
    }
    for k in 0..6u64 {
        let ph = (tick as f64 * 0.025 + seed + k as f64 * 0.166).fract();
        let w = (ph * TAU * 1.5 + k as f64).sin() * 0.010;
        let pt3 = frame.local_pt(w, w * 0.5, h_vent * 0.4 + ph * 0.105);
        if let Some(p) = g.project(pt3) {
            fb.dot_glow(
                p.0 as f32,
                p.1 as f32,
                lerp_rgb(col, white, 0.55),
                0.85,
                2.2,
                (1.0 - ph as f32) * 0.88 * z,
                true,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_plate_shift_gpu(
    fb: &mut PixelFb,
    g: &Globe,
    ev: &SeismicEvent,
    frame: TangentFrame,
    z: f32,
    tick: u64,
    pal: Palette,
    is_active: bool,
) {
    let col = if ev.slip_mm_yr >= 65.0 {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.primary)
    };
    let white = color_rgb(pal.text);
    let speed = 0.016 + ev.slip_mm_yr.clamp(5.0, 120.0) * 0.00025;
    let ph = (tick as f64 * speed + (event_hash(ev) % 53) as f64 * 0.02).fract();
    let rad = if is_active { 0.068 } else { 0.045 };
    draw_geodesic_ring_gpu(
        fb,
        g,
        frame,
        0.018 + ph * rad,
        0.0,
        col,
        0.58,
        1.4,
        (1.0 - ph as f32) * 0.84 * z,
        true,
    );
    let span = 0.030 + ph * 0.022;
    for dir in [-1.0, 1.0] {
        let p0 = frame.local_pt(dir * 0.007, 0.0, 0.004);
        let p1 = frame.local_pt(dir * span, dir * 0.008, 0.006);
        if let (Some(a), Some(b)) = (g.project(p0), g.project(p1)) {
            fb.line_aa(
                (a.0 as f32, a.1 as f32),
                (b.0 as f32, b.1 as f32),
                col,
                0.72,
                1.6,
                0.92 * z,
                true,
            );
        }
    }
    if let Some(c) = g.project(frame.n) {
        fb.pixel_blip(c.0 as f32, c.1 as f32, col, white, 2);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_geodesic_ring_gpu(
    fb: &mut PixelFb,
    g: &Globe,
    frame: TangentFrame,
    theta: f64,
    lift: f64,
    rgb: [u8; 3],
    hw: f32,
    glow: f32,
    alpha: f32,
    additive: bool,
) {
    if alpha <= 0.02 || theta <= 0.001 {
        return;
    }
    let steps = 28usize;
    let theta_trig = theta.sin_cos();
    let mut prev: Option<Pixel> = None;
    for k in 0..=steps {
        let ang = k as f64 * (TAU / steps as f64);
        let v = frame.geo_ring_pt(theta_trig, ang, lift);
        if dot(v, g.front) <= 0.0 {
            prev = None;
            continue;
        }
        let Some(p) = g.project(v) else {
            prev = None;
            continue;
        };
        let pf = (p.0 as f32, p.1 as f32);
        if let Some(a) = prev {
            fb.line_aa(a, pf, rgb, hw, glow, alpha, additive);
        }
        prev = Some(pf);
    }
}

fn draw_active_beacon_gpu(fb: &mut PixelFb, g: &Globe, ctx: &RenderCtx<'_>) -> Option<Pixel> {
    let ev = ctx.active?;
    let v = direction(ev.lat, ev.lon);
    let p = g.project(v)?;
    let tip = snap_pixel(p);
    let pal = theme::pal();
    let accent = event_accent_rgb(ev, pal);
    let white = color_rgb(pal.text);
    let pulse = (ctx.tick % 48) as f32 / 48.0;
    fb.ring_aa(
        tip.0,
        tip.1,
        5.5 + pulse * 14.0,
        accent,
        0.55,
        0.9,
        (1.0 - pulse) * 0.90,
        true,
    );
    fb.dot_glow(tip.0, tip.1, white, 1.4, 2.8, 1.0, true);
    Some(tip)
}

pub(super) fn depth_color(depth_km: f64, pal: Palette) -> [u8; 3] {
    if depth_km < 70.0 {
        color_rgb(pal.alert)
    } else if depth_km < 300.0 {
        color_rgb(pal.warn)
    } else {
        lerp_rgb(color_rgb(pal.reticle), color_rgb(pal.secondary), 0.45)
    }
}

fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

pub(super) fn volcano_alert_color(alert: &str, pal: Palette) -> [u8; 3] {
    if contains_ascii_case_insensitive(alert, "RED")
        || contains_ascii_case_insensitive(alert, "ERUPT")
    {
        color_rgb(pal.alert)
    } else if contains_ascii_case_insensitive(alert, "ORANGE")
        || contains_ascii_case_insensitive(alert, "WATCH")
    {
        color_rgb(pal.warn)
    } else if contains_ascii_case_insensitive(alert, "YELLOW")
        || contains_ascii_case_insensitive(alert, "ADVISORY")
    {
        lerp_rgb(color_rgb(pal.warn), color_rgb(pal.primary), 0.35)
    } else {
        color_rgb(pal.secondary)
    }
}

pub(super) fn is_swarm_alert(alert: &str) -> bool {
    contains_ascii_case_insensitive(alert, "SWARM")
}

pub(super) fn event_accent_rgb(ev: &SeismicEvent, pal: Palette) -> [u8; 3] {
    if ev.tsunami {
        return color_rgb(pal.alert);
    }
    match ev.kind {
        SeismicKind::Earthquake => depth_color(ev.depth_km, pal),
        SeismicKind::Volcano => volcano_alert_color(&ev.alert, pal),
        SeismicKind::SubmarineVolcano => {
            if is_swarm_alert(&ev.alert) {
                color_rgb(pal.warn)
            } else {
                lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.reticle), 0.45)
            }
        }
        SeismicKind::PlateShift => color_rgb(pal.primary),
    }
}

fn draw_plates_braille(grid: &mut BrailleGrid, g: &Globe, view: SeismicView) {
    let pri = if view == SeismicView::Plates { 3 } else { 1 };
    for chain in plates::chains() {
        if dot(chain.center, g.front) < -chain.sin_rad - 0.02 {
            continue;
        }
        let col = match chain.class {
            BoundaryClass::Subduction => CORAL,
            BoundaryClass::Divergent => MINT,
            BoundaryClass::Transform => EDGE,
        };
        globe_chain_braille(grid, g, chain, col, pri);
    }
}

fn globe_chain_braille(
    grid: &mut BrailleGrid,
    g: &Globe,
    chain: &PlateChain,
    color: Color,
    pri: u8,
) {
    g.path(grid, chain.verts.iter().map(|v| v.xyz), color, pri);
}

fn draw_events_braille(grid: &mut BrailleGrid, g: &Globe, ctx: &RenderCtx<'_>) {
    for ev in ctx.events.iter().take(80) {
        let v = direction(ev.lat, ev.lon);
        if dot(v, g.front) <= 0.04 {
            continue;
        }
        if let Some(p) = g.project(v) {
            let ink = event_braille_color(ev);
            grid.dot(p.0, p.1, ink, 4);
            if ev.magnitude >= 5.5 || ev.tsunami {
                grid.ring(p, 2.0, ink, 3);
            }
        }
    }
}

pub(super) fn event_braille_color(ev: &SeismicEvent) -> Color {
    if ev.tsunami {
        return CORAL;
    }
    match ev.kind {
        SeismicKind::Earthquake => {
            if ev.depth_km < 70.0 {
                CORAL
            } else {
                AMBER
            }
        }
        SeismicKind::Volcano => AMBER,
        SeismicKind::SubmarineVolcano => TEAL,
        SeismicKind::PlateShift => MINT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn fill_sphere_disc_reference(
        fb: &mut PixelFb,
        center: (f32, f32),
        r: f32,
        core: [u8; 3],
        rim: [u8; 3],
        prim: [u8; 3],
    ) {
        let (cx, cy) = center;
        let inv = 1.0 / r.max(1.0);
        let y0 = (cy - r).floor().max(0.0) as usize;
        let y1 = ((cy + r).ceil() as usize).min(fb.h);
        for j in y0..y1 {
            let dy = (j as f32 + 0.5 - cy) * inv;
            let half = r * (1.0 - dy * dy).max(0.0).sqrt();
            let x0 = (cx - half).floor().max(0.0) as usize;
            let x1 = ((cx + half).ceil() as usize).min(fb.w);
            let scan = if (j & 3) == 0 { 0.94 } else { 1.0 };
            for i in x0..x1 {
                let dx = (i as f32 + 0.5 - cx) * inv;
                let d2 = (dx * dx + dy * dy).min(1.0);
                let col = sphere_texel(d2, dy, scan, core, rim, prim);
                fb.set_px(i, j, col[0], col[1], col[2], 255);
            }
        }
    }

    #[test]
    fn seismic_disc_parallel_matches_serial_reference_bit_exactly() {
        for (w, h) in [(321usize, 181usize), (722, 240)] {
            let center = (w as f32 * 0.5, h as f32 * 0.5);
            let radius = h as f32 * 0.39;
            let mut actual = PixelFb::default();
            let mut expected = PixelFb::default();
            actual.resize_fill_bg(w, h, [3, 6, 9]);
            expected.resize_fill_bg(w, h, [3, 6, 9]);
            let colors = ([4, 14, 24], [70, 180, 150], [140, 240, 180]);
            fill_sphere_disc(&mut actual, center, radius, colors.0, colors.1, colors.2);
            fill_sphere_disc_reference(&mut expected, center, radius, colors.0, colors.1, colors.2);
            assert_eq!(actual.rgba, expected.rgba, "{w}x{h}");
        }
    }

    #[test]
    fn ascii_alert_matching_does_not_allocate_or_change_semantics() {
        for alert in [
            "red alert",
            "Orange Watch",
            "swarm activity",
            "yellow advisory",
        ] {
            assert_eq!(
                contains_ascii_case_insensitive(alert, "SWARM"),
                alert.to_ascii_uppercase().contains("SWARM")
            );
        }
    }
}
