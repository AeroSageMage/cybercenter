//! Dual-tier Holographic 3D Mesh Engine (HoloMesh3D):
//! Tier 1 (GPU PixelFb): translucent Z-buffered Fresnel glass hull + razor-sharp depth-tested
//! anti-aliased 3D vector wireframe lattice + glowing nodes + drafting reticle + 3D gimbal.
//! Tier 2 (Unicode): razor-sharp 2x4 binary Braille wireframe (zero fuzzy 2x2 blocks).
use super::{
    braille, color_rgb,
    fb::{self, PixelFb},
    kitty, palette_hash, pool, sig_hash,
};
use crate::{mesh::Mesh, scenes::SceneState, theme};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{f32::consts::TAU, sync::OnceLock};

const RINGS: usize = 64;
const SIDES: usize = 14;
const STRIDE: usize = SIDES + 1;

#[derive(Clone, Copy, Default)]
struct Vec3 {
    x: f32,
    y: f32,
    z: f32,
}

impl Vec3 {
    const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    fn add(self, b: Self) -> Self {
        Self::new(self.x + b.x, self.y + b.y, self.z + b.z)
    }
    fn sub(self, b: Self) -> Self {
        Self::new(self.x - b.x, self.y - b.y, self.z - b.z)
    }
    fn scale(self, t: f32) -> Self {
        Self::new(self.x * t, self.y * t, self.z * t)
    }
    fn cross(self, b: Self) -> Self {
        Self::new(
            self.y * b.z - self.z * b.y,
            self.z * b.x - self.x * b.z,
            self.x * b.y - self.y * b.x,
        )
    }
    fn unit(self) -> Self {
        let len = (self.x * self.x + self.y * self.y + self.z * self.z)
            .sqrt()
            .max(1e-4);
        self.scale(len.recip())
    }
}

struct BakedVert {
    pos: Vec3,
    norm: Vec3,
}

struct MeshData {
    verts: Vec<BakedVert>,
    cull_backfaces: bool,
    front_sign: f32,
}

#[derive(Clone, Copy, Default)]
struct ProjVert {
    sx: f32,
    sy: f32,
    sz: f32,
    fresnel: f32,
    lambert: f32,
}

fn baked_mesh(mesh: Mesh) -> &'static MeshData {
    static KNOT: OnceLock<MeshData> = OnceLock::new();
    static TORUS: OnceLock<MeshData> = OnceLock::new();
    static MOBIUS: OnceLock<MeshData> = OnceLock::new();
    static KLEIN: OnceLock<MeshData> = OnceLock::new();
    static HYPER: OnceLock<MeshData> = OnceLock::new();
    static SPHERE: OnceLock<MeshData> = OnceLock::new();
    let slot = match mesh {
        Mesh::Trefoil => &KNOT,
        Mesh::Torus => &TORUS,
        Mesh::Mobius => &MOBIUS,
        Mesh::Klein => &KLEIN,
        Mesh::Hyperboloid => &HYPER,
        _ => &SPHERE,
    };
    slot.get_or_init(|| bake_surface(mesh))
}

fn bake_surface(mesh: Mesh) -> MeshData {
    let mut verts = Vec::with_capacity((RINGS + 1) * STRIDE);
    for i in 0..=RINGS {
        let u_rad = TAU * i as f32 / RINGS as f32;
        for j in 0..=SIDES {
            let v_frac = j as f32 / SIDES as f32;
            let pos = surface_pos(mesh, u_rad, v_frac);
            let du = surface_pos(mesh, u_rad + 0.004, v_frac).sub(surface_pos(
                mesh,
                u_rad - 0.004,
                v_frac,
            ));
            let dv = surface_pos(mesh, u_rad, v_frac + 0.004).sub(surface_pos(
                mesh,
                u_rad,
                v_frac - 0.004,
            ));
            verts.push(BakedVert {
                pos,
                norm: du.cross(dv).unit(),
            });
        }
    }
    let cull_backfaces = matches!(mesh, Mesh::Trefoil | Mesh::Torus | Mesh::HarmonicSphere);
    let front_sign = detect_winding(&verts);
    MeshData {
        verts,
        cull_backfaces,
        front_sign,
    }
}

fn detect_winding(verts: &[BakedVert]) -> f32 {
    let mut vote = 0.0f32;
    for i in (0..RINGS).step_by(4) {
        for j in (0..SIDES).step_by(2) {
            let a = &verts[i * STRIDE + j];
            let b = &verts[(i + 1) * STRIDE + j];
            let c = &verts[(i + 1) * STRIDE + j + 1];
            let det = (b.pos.x - a.pos.x) * (a.pos.y - c.pos.y)
                - (a.pos.y - b.pos.y) * (c.pos.x - a.pos.x);
            if a.norm.z > 0.25 {
                vote += det;
            }
        }
    }
    if vote >= 0.0 { 1.0 } else { -1.0 }
}

fn knot_spine(u: f32) -> Vec3 {
    let r = 0.91 + 0.43 * (3.0 * u).cos();
    Vec3::new(
        r * (2.0 * u).cos(),
        r * (2.0 * u).sin(),
        0.50 * (3.0 * u).sin(),
    )
}

fn surface_pos(mesh: Mesh, u: f32, v: f32) -> Vec3 {
    let (s, c) = u.sin_cos();
    let (sv, cv) = (TAU * v).sin_cos();
    match mesh {
        Mesh::Trefoil => {
            let tan = knot_spine(u + 0.001).sub(knot_spine(u - 0.001)).unit();
            let side = tan.cross(Vec3::new(0.0, 0.0, 1.0)).unit();
            let ring = side.scale(cv).add(tan.cross(side).scale(sv)).scale(0.29);
            knot_spine(u).add(ring)
        }
        Mesh::Torus => Vec3::new((1.0 + 0.47 * cv) * c, (1.0 + 0.47 * cv) * s, 0.47 * sv),
        Mesh::Mobius => {
            let w = (v * 2.0 - 1.0) * 0.64;
            let r = 1.0 + w * (u * 0.5).cos();
            Vec3::new(r * c, r * s, w * (u * 0.5).sin())
        }
        Mesh::Klein => {
            let (sh, ch) = (u * 0.5).sin_cos();
            let s2v = (2.0 * TAU * v).sin();
            let r = 1.15 + ch * sv - sh * s2v * 0.5;
            Vec3::new(
                r * c * 0.72,
                r * s * 0.72,
                (sh * sv + ch * s2v * 0.5) * 0.72,
            )
        }
        Mesh::Hyperboloid => {
            let z = (v * 2.0 - 1.0) * 1.18;
            let r = (0.42 + z * z * 0.62).sqrt();
            let twist = u + z * 0.55;
            let (st, ct) = twist.sin_cos();
            Vec3::new(r * ct * 0.96, z * 0.96, r * st * 0.96)
        }
        _ => {
            let phi = (v - 0.5) * std::f32::consts::PI;
            let (sp, cp) = phi.sin_cos();
            Vec3::new(cp * c * 1.12, sp * 1.12, cp * s * 1.12)
        }
    }
}

#[derive(Clone, Copy)]
struct LorenzPt {
    pos: Vec3,
    vel: f32,
}

fn lorenz_curve() -> &'static [LorenzPt] {
    static CURVE: OnceLock<Vec<LorenzPt>> = OnceLock::new();
    CURVE.get_or_init(|| {
        let mut pts = Vec::with_capacity(4800);
        let (mut x, mut y, mut z) = (1.0_f32, 1.0_f32, 1.0_f32);
        let dt = 0.0062_f32;
        for step in 0..5300 {
            let (dx, dy, dz) = lorenz_rk4(x, y, z, dt);
            x += dx;
            y += dy;
            z += dz;
            if step >= 500 {
                let speed = (dx * dx + dy * dy + dz * dz).sqrt() / dt;
                let vel = ((speed - 18.0) / 105.0).clamp(0.0, 1.0);
                pts.push(LorenzPt {
                    pos: Vec3::new(x * 0.064, (z - 25.0) * 0.064, y * 0.064),
                    vel,
                });
            }
        }
        pts
    })
}

fn lorenz_rk4(x: f32, y: f32, z: f32, dt: f32) -> (f32, f32, f32) {
    let f = |a: f32, b: f32, c: f32| (10.0 * (b - a), a * (28.0 - c) - b, a * b - 2.666_667 * c);
    let k1 = f(x, y, z);
    let k2 = f(
        x + 0.5 * dt * k1.0,
        y + 0.5 * dt * k1.1,
        z + 0.5 * dt * k1.2,
    );
    let k3 = f(
        x + 0.5 * dt * k2.0,
        y + 0.5 * dt * k2.1,
        z + 0.5 * dt * k2.2,
    );
    let k4 = f(x + dt * k3.0, y + dt * k3.1, z + dt * k3.2);
    (
        dt / 6.0 * (k1.0 + 2.0 * k2.0 + 2.0 * k3.0 + k4.0),
        dt / 6.0 * (k1.1 + 2.0 * k2.1 + 2.0 * k3.1 + k4.1),
        dt / 6.0 * (k1.2 + 2.0 * k2.2 + 2.0 * k3.2 + k4.2),
    )
}

#[inline(always)]
fn rotate(p: Vec3, yaw: (f32, f32), pitch: (f32, f32)) -> Vec3 {
    let x = yaw.1 * p.x + yaw.0 * p.z;
    let z = yaw.1 * p.z - yaw.0 * p.x;
    Vec3::new(x, pitch.1 * p.y - pitch.0 * z, pitch.0 * p.y + pitch.1 * z)
}

fn mesh_pitch_rad(mesh: Mesh, angle: f32, pitch_off: f32) -> f32 {
    const BASES: [f32; 12] = [
        0.30, 0.79, 0.60, 0.52, 0.35, 0.42, 0.34, 0.24, 0.38, 0.56, 0.36, 0.44,
    ];
    BASES[mesh as usize] + pitch_off + 0.16 * (angle * 0.6).sin()
}

fn mesh_pitch(mesh: Mesh, angle: f32, pitch_off: f32) -> (f32, f32) {
    mesh_pitch_rad(mesh, angle, pitch_off).sin_cos()
}

fn harmonic_scale(p: Vec3, state: &SceneState, phase: f32) -> f32 {
    let (bass, mid, treb, beat) = match (state.reactive, state.signals) {
        (true, Some(sig)) => (
            sig.audio.bass.max(sig.drive * 0.7),
            sig.audio.mid.max(sig.drive * 0.45),
            sig.audio.treble,
            sig.audio.beat_env,
        ),
        _ => (0.28, 0.18, 0.12, 0.0),
    };
    let h1 = (p.x * 3.0 + phase).sin() * (p.y * 3.0 - phase * 0.7).cos();
    let h2 = (p.z * 5.0 + phase * 1.4).sin() * (p.x * 4.0 + p.y * 4.0).cos();
    1.0 + bass * 0.24 * h1 + mid * 0.14 * h2 + treb * 0.08 * (p.y * 9.0).sin() + beat * 0.11
}

pub fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    if area.is_empty() {
        return;
    }
    let angle = (state.tick % 36_000) as f32 * TAU / 1200.0 + (state.seed % 73) as f32 / 230.0
        - 0.14
        + state.camera.yaw_off;
    if area.width < 9 || area.height < 4 {
        theme::write(
            buf,
            area,
            "MESH",
            theme::fg(if state.reduced_color {
                Color::White
            } else {
                state.accent
            }),
        );
        return;
    }
    let show_labels = area.width >= 27 && area.height >= 9;
    let body = theme::inset(area, 0, u16::from(show_labels));
    let sig = sig_hash(&[
        101,
        state.mesh as u64,
        state.tick,
        state.seed,
        angle.to_bits() as u64,
        state.camera.pitch_off.to_bits() as u64,
        state.camera.zoom.to_bits() as u64,
        palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel_raw(body, sig, |fb| {
        render_gpu(fb, state, angle);
    });
    if !gpu_drawn {
        draw_bg_grid(buf, body, state.ascii);
        render_braille(buf, body, state, angle);
        draw_axes(
            buf,
            body,
            state.mesh,
            angle,
            state.camera.pitch_off,
            state.ascii,
        );
    } else {
        super::register_rect(body);
    }
    if show_labels {
        draw_labels(buf, area, state, angle, gpu_drawn);
    }
}

fn render_gpu(fb: &mut PixelFb, state: &SceneState, angle: f32) {
    fb::draw_cockpit_backdrop(fb);
    if state.mesh == Mesh::Lorenz {
        render_lorenz_gpu(fb, state, angle);
    } else if super::mesh3d_extra::is_special(state.mesh) {
        let pr = mesh_pitch_rad(state.mesh, angle, state.camera.pitch_off);
        super::mesh3d_extra::render_gpu(fb, state, angle, pr);
    } else {
        render_surface_gpu(fb, state, angle);
    }
    draw_gimbal_gpu(fb, state.mesh, angle, state.camera.pitch_off);
}

#[inline(always)]
fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * k) as u8,
        (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * k) as u8,
        (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * k) as u8,
    ]
}

fn lorenz_comet_dist(idx: usize, len: usize, heads: [usize; 3]) -> usize {
    heads
        .into_iter()
        .map(|h| (h + len - idx) % len)
        .min()
        .unwrap_or(len)
}

fn draw_lorenz_attractor_eyes(
    fb: &mut PixelFb,
    proj: &impl Fn(Vec3) -> (f32, f32, f32),
    edge: [u8; 3],
    warn: [u8; 3],
    acc: [u8; 3],
) {
    // Subtle 3D phase-space axes & the two mathematical Lorenz fixed points (+/-sqrt(72), +/-sqrt(72), 27).
    let o = proj(Vec3::new(0.0, 0.0, 0.0));
    for tip in [
        Vec3::new(1.35, 0.0, 0.0),
        Vec3::new(0.0, 1.35, 0.0),
        Vec3::new(0.0, 0.0, 1.35),
    ] {
        let t = proj(tip);
        fb.line_aa((o.0, o.1), (t.0, t.1), edge, 0.5, 0.0, 0.24, false);
    }
    let eq = 8.485_281_f32 * 0.064;
    let ez = (27.0 - 25.0) * 0.064;
    for sign in [-1.0f32, 1.0] {
        let p = proj(Vec3::new(sign * eq, ez, sign * eq));
        fb.ring_aa(p.0, p.1, 7.0, acc, 0.65, 1.6, 0.55, true);
        fb.dot_glow(p.0, p.1, warn, 1.5, 4.5, 0.72, true);
    }
}

type Point = (f32, f32);

struct LorenzSeg {
    p0: Point,
    p1: Point,
    rgb: [u8; 3],
    hw: f32,
    glow: f32,
    alpha: f32,
    y_min: usize,
    y_max: usize,
}

impl LorenzSeg {
    fn visible(
        p0: Point,
        p1: Point,
        style: ([u8; 3], f32, f32, f32),
        w: usize,
        h: usize,
    ) -> Option<Self> {
        let (rgb, hw, glow, alpha) = style;
        let (_, ys) = fb::line_bounds(p0, p1, hw + glow + 1.5, w, h)?;
        Some(Self {
            p0,
            p1,
            rgb,
            hw,
            glow,
            alpha,
            y_min: ys.start,
            y_max: ys.end,
        })
    }
}

fn paint_lorenz(fb: &mut PixelFb, segments: &[LorenzSeg], parallel: bool) {
    if !parallel {
        for s in segments {
            fb.line_aa(s.p0, s.p1, s.rgb, s.hw, s.glow, s.alpha, true);
        }
        return;
    }
    let w = fb.w;
    let stride = w * 4;
    pool::par_rows_mut(
        &mut fb.rgba[..stride * fb.h],
        stride,
        1,
        24,
        |y0, stripe| {
            let y1 = y0 + stripe.len() / stride;
            for seg in segments {
                if seg.y_min < y1 && seg.y_max > y0 {
                    fb::line_aa_stripe(
                        stripe, w, fb.h, y0, seg.p0, seg.p1, seg.rgb, seg.hw, seg.glow, seg.alpha,
                        true,
                    );
                }
            }
        },
    );
}

fn render_lorenz_gpu(fb: &mut PixelFb, state: &SceneState, angle: f32) {
    let parallel = fb.h >= 120 && pool::thread_count() > 0;
    draw_lorenz(fb, state, angle, parallel);
}

fn draw_lorenz(fb: &mut PixelFb, state: &SceneState, angle: f32, parallel: bool) {
    let yaw = angle.sin_cos();
    let pitch = mesh_pitch(Mesh::Lorenz, angle, state.camera.pitch_off);
    let (w, h) = (fb.w as f32, fb.h as f32);
    let scale = (w / 3.25).min(h / 3.05) * state.camera.zoom;
    let curve = lorenz_curve();
    let len = curve.len();
    let h0 = (state.tick as usize * 5) % len;
    let heads = [h0, (h0 + len / 3) % len, (h0 + (len * 2) / 3) % len];
    let pal = theme::pal();
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let acc = super::resolve_rgb(state.accent);
    let sec = color_rgb(pal.secondary);
    let edge = color_rgb(pal.edge);
    let white = color_rgb(pal.text);
    let proj = |p: Vec3| -> (f32, f32, f32) {
        let t = rotate(p, yaw, pitch);
        let z = scale * 4.5 / (4.5 - t.z * 0.55);
        (w * 0.5 + t.x * z, h * 0.5 - t.y * z, t.z)
    };
    draw_lorenz_attractor_eyes(fb, &proj, edge, warn, acc);
    thread_local! {
        static SEGMENTS: std::cell::RefCell<Vec<LorenzSeg>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let mut comets = [(0.0, 0.0); 3];
    SEGMENTS.with_borrow_mut(|segments| {
        segments.clear();
        segments.reserve(len);
        let mut prev = (0.0, 0.0);
        for (idx, pt) in curve.iter().enumerate() {
            let next = proj(pt.pos);
            let point = (next.0, next.1);
            if let Some(slot) = heads.iter().position(|&h| h == idx) {
                comets[slot] = point;
            }
            if idx == 0 {
                prev = point;
                continue;
            }
            if (next.0 - prev.0).abs() + (next.1 - prev.1).abs() < 1.35 {
                continue;
            }
            let behind = lorenz_comet_dist(idx, len, heads);
            let depth_a = (0.34 + next.2 * 0.22).clamp(0.16, 0.72);
            let vel_col = if pt.vel < 0.5 {
                mix_rgb(sec, acc, pt.vel * 2.0)
            } else {
                mix_rgb(acc, alert, (pt.vel - 0.5) * 2.0)
            };
            let (rgb, hw, glow, alpha) = if behind < 22 {
                let f = 1.0 - behind as f32 / 22.0;
                (mix_rgb(warn, white, f), 0.95, 3.0, 0.96)
            } else if behind < 96 {
                let f = 1.0 - (behind - 22) as f32 / 74.0;
                (mix_rgb(vel_col, warn, f * 0.85), 0.80, 2.2, 0.58 + 0.34 * f)
            } else {
                (vel_col, 0.62, 1.15, depth_a)
            };
            if let Some(segment) =
                LorenzSeg::visible(prev, point, (rgb, hw, glow, alpha), fb.w, fb.h)
            {
                segments.push(segment);
            }
            prev = point;
        }
        paint_lorenz(fb, segments, parallel);
    });
    for comet in comets {
        fb.dot_glow(comet.0, comet.1, warn, 2.2, 7.2, 0.92, true);
        fb.dot_glow(comet.0, comet.1, white, 1.3, 3.0, 1.0, true);
    }
}

struct SurfaceBand<'a> {
    rgba: &'a mut [u8],
    w: usize,
    y0: usize,
    y1: usize,
    zbuf: &'a mut [f32],
    zbuf_w: usize,
}

fn render_surface_gpu(fb: &mut PixelFb, state: &SceneState, angle: f32) {
    let parts = (fb.h / 24).clamp(1, pool::thread_count() + 1);
    draw_surface(fb, state, angle, parts);
}

fn draw_surface(fb: &mut PixelFb, state: &SceneState, angle: f32, parts: usize) {
    if fb.is_empty() {
        return;
    }
    let data = baked_mesh(state.mesh);
    thread_local! {
        static SCRATCH: std::cell::RefCell<(Vec<ProjVert>, Vec<GlassTri>)> =
            const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
    }
    SCRATCH.with_borrow_mut(|(verts, triangles)| {
        project_verts_into(data, fb.w as f32, fb.h as f32, state, angle, verts);
        fb.clear_zbuf();
        let pal = theme::pal();
        let hull = color_rgb(pal.secondary);
        let rim = super::resolve_rgb(state.accent);
        let core = color_rgb(pal.text);
        let ring_step = if fb.h < 220 { 4 } else { 2 };
        prepare_glass(fb, verts, data, triangles);
        let mut bands = surface_bands(fb, parts);
        pool::par_slices_mut(&mut bands, |_, band| {
            for tri in triangles.iter() {
                raster_glass_tri(band, tri, hull, rim);
            }
            if parts > 1 {
                draw_lattice_gpu(verts, ring_step, rim, hull, |a, b, ink| {
                    band.line(a, b, ink)
                });
            }
        });
        if parts == 1 {
            draw_lattice_gpu(verts, ring_step, rim, hull, |a, b, ink| {
                fb.line_aa_z(
                    (a.sx, a.sy, a.sz),
                    (b.sx, b.sy, b.sz),
                    ink.rgb,
                    ink.hw,
                    ink.front,
                    0.06,
                    ink.back,
                );
            });
        }
        // A node's depth sample and the pixels of its blip can straddle a band.
        draw_lattice_nodes(fb, verts, ring_step * 2, core);
    });
}

fn surface_bands(fb: &mut PixelFb, parts: usize) -> Vec<SurfaceBand<'_>> {
    // One complete Z row owns two RGBA rows, including a possible odd tail.
    let z_rows = fb.zbuf_h.div_ceil(parts);
    let rows = 2 * z_rows;
    let w = fb.w;
    let zbuf_w = fb.zbuf_w;
    fb.rgba[..fb.h * w * 4]
        .chunks_mut(rows * w * 4)
        .zip(fb.zbuf[..fb.zbuf_h * zbuf_w].chunks_mut(z_rows * zbuf_w))
        .enumerate()
        .map(|(i, (rgba, zbuf))| {
            let y0 = i * rows;
            let y1 = y0 + rgba.len() / (w * 4);
            SurfaceBand {
                rgba,
                w,
                y0,
                y1,
                zbuf,
                zbuf_w,
            }
        })
        .collect()
}

fn prepare_glass(fb: &PixelFb, verts: &[ProjVert], data: &MeshData, triangles: &mut Vec<GlassTri>) {
    triangles.clear();
    triangles.reserve(RINGS * SIDES * 2);
    for i in 0..RINGS {
        for j in 0..SIDES {
            let a = i * STRIDE + j;
            let b = a + STRIDE;
            for tri in [
                [verts[a], verts[b], verts[b + 1]],
                [verts[a], verts[b + 1], verts[a + 1]],
            ] {
                if let Some(t) = glass_triangle(fb, tri, data) {
                    triangles.push(t);
                }
            }
        }
    }
}

fn project_verts_into(
    data: &MeshData,
    w: f32,
    h: f32,
    state: &SceneState,
    angle: f32,
    out: &mut Vec<ProjVert>,
) {
    let yaw = angle.sin_cos();
    let pitch = mesh_pitch(state.mesh, angle, state.camera.pitch_off);
    let phase = (state.tick % 36_000) as f32 * 0.04;
    let pulse = if state.reactive {
        1.0 + state.signals.map_or(0.0, |s| s.audio.beat_env * 0.06)
    } else {
        1.0
    };
    let scale = (w / 3.45).min(h / 3.25) * state.camera.zoom * pulse;
    let harmonic = state.mesh == Mesh::HarmonicSphere;
    out.clear();
    out.reserve(data.verts.len());
    for v in &data.verts {
        let p = if harmonic {
            v.pos.scale(harmonic_scale(v.pos, state, phase))
        } else {
            v.pos
        };
        let rp = rotate(p, yaw, pitch);
        let rn = rotate(v.norm, yaw, pitch);
        let zoom = scale * 4.5 / (4.5 - rp.z * 0.55);
        let fr = (1.0 - rn.z.abs()).clamp(0.0, 1.0);
        let lm = (-0.45 * rn.x + 0.65 * rn.y + 0.60 * rn.z)
            .abs()
            .clamp(0.0, 1.0);
        out.push(ProjVert {
            sx: w * 0.5 + rp.x * zoom,
            sy: h * 0.5 - rp.y * zoom,
            sz: rp.z,
            fresnel: fr * fr * fr,
            lambert: lm,
        });
    }
}

fn project_verts_gpu(
    data: &MeshData,
    w: f32,
    h: f32,
    state: &SceneState,
    angle: f32,
) -> Vec<ProjVert> {
    let mut out = Vec::with_capacity(data.verts.len());
    project_verts_into(data, w, h, state, angle, &mut out);
    out
}

struct GlassTri {
    vertices: [ProjVert; 3],
    ds: [f32; 2],
    dt: [f32; 2],
    inv_edges: [f64; 3],
    grads: (f32, f32, f32),
    xs: std::ops::Range<usize>,
    ys: std::ops::Range<usize>,
}

fn glass_triangle(fb: &PixelFb, tri: [ProjVert; 3], data: &MeshData) -> Option<GlassTri> {
    let [a, b, c] = tri;
    let det = (b.sx - a.sx) * (c.sy - a.sy) - (b.sy - a.sy) * (c.sx - a.sx);
    if det.abs() < 1e-3 || (data.cull_backfaces && det * data.front_sign < 0.0) {
        return None;
    }
    let inv = det.recip();
    let ds = [(c.sy - a.sy) * inv, -(c.sx - a.sx) * inv];
    let dt = [-(b.sy - a.sy) * inv, (b.sx - a.sx) * inv];
    let dz_dx = ds[0] * (b.sz - a.sz) + dt[0] * (c.sz - a.sz);
    let df_dx = ds[0] * (b.fresnel - a.fresnel) + dt[0] * (c.fresnel - a.fresnel);
    let dl_dx = ds[0] * (b.lambert - a.lambert) + dt[0] * (c.lambert - a.lambert);
    let x0 = a.sx.min(b.sx).min(c.sx).floor().max(0.0) as usize;
    let x1 = (a.sx.max(b.sx).max(c.sx).ceil().max(0.0) as usize).min(fb.w);
    let y0 = a.sy.min(b.sy).min(c.sy).floor().max(0.0) as usize;
    let y1 = (a.sy.max(b.sy).max(c.sy).ceil().max(0.0) as usize).min(fb.h);
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    // f64 products retain enough guard bits to round to the exact f32
    // quotient even at integral scanline boundaries.
    let inv_edges = [ds[0], dt[0], -(ds[0] + dt[0])].map(|s| f64::from(s).recip());
    Some(GlassTri {
        vertices: tri,
        ds,
        dt,
        inv_edges,
        grads: (dz_dx, df_dx, dl_dx),
        xs: x0..x1,
        ys: y0..y1,
    })
}

fn raster_glass_tri(band: &mut SurfaceBand, tri: &GlassTri, hull: [u8; 3], rim: [u8; 3]) {
    let start = tri.ys.start.max(band.y0);
    let end = tri.ys.end.min(band.y1);
    for y in start..end {
        raster_glass_row(band, tri, hull, rim, y);
    }
}

#[inline(always)]
fn clip_edge(val: f32, slope: f32, inv: f64, lo: &mut f32, hi: &mut f32) {
    if slope > 1e-8 {
        *lo = lo.max((-f64::from(val) * inv) as f32);
    } else if slope < -1e-8 {
        *hi = hi.min((-f64::from(val) * inv) as f32);
    } else if val < 0.0 {
        *lo = *hi + 1.0;
    }
}

fn raster_glass_row(band: &mut SurfaceBand, tri: &GlassTri, hull: [u8; 3], rim: [u8; 3], y: usize) {
    let [a, b, c] = tri.vertices;
    let (ds, dt, grads, xs) = (tri.ds, tri.dt, tri.grads, &tri.xs);
    let [inv_ds0, inv_dt0, inv_dst0] = tri.inv_edges;
    let dy = y as f32 + 0.5 - a.sy;
    let dx0 = xs.start as f32 + 0.5 - a.sx;
    let s0 = dx0 * ds[0] + dy * ds[1];
    let t0 = dx0 * dt[0] + dy * dt[1];
    let mut lo = 0.0f32;
    let mut hi = (xs.end - xs.start - 1) as f32;
    clip_edge(s0 + 0.001, ds[0], inv_ds0, &mut lo, &mut hi);
    clip_edge(t0 + 0.001, dt[0], inv_dt0, &mut lo, &mut hi);
    clip_edge(
        1.001 - s0 - t0,
        -(ds[0] + dt[0]),
        inv_dst0,
        &mut lo,
        &mut hi,
    );
    if lo > hi || hi < 0.0 {
        return;
    }
    let k0 = lo.ceil().max(0.0) as usize;
    let k1 = (hi.floor() as usize).min(xs.end - xs.start - 1);
    if k0 > k1 {
        return;
    }
    let s = s0 + k0 as f32 * ds[0];
    let t = t0 + k0 as f32 * dt[0];
    let mut z = a.sz + s * (b.sz - a.sz) + t * (c.sz - a.sz);
    let mut fr = a.fresnel + s * (b.fresnel - a.fresnel) + t * (c.fresnel - a.fresnel);
    let mut lm = a.lambert + s * (b.lambert - a.lambert) + t * (c.lambert - a.lambert);
    let by = y >> 1;
    let row_even = (y & 1) == 0;
    let x_start = xs.start + k0;
    let x_end = xs.start + k1;
    let local_y = y - band.y0;
    let z_off = (local_y >> 1) * band.zbuf_w;
    let r_off = local_y * band.w;
    let row = &mut band.rgba.as_chunks_mut::<4>().0[r_off..r_off + band.w];
    let depth = &mut band.zbuf[z_off..z_off + band.zbuf_w];
    let step = if row_even { 1 } else { 2 };
    let mut x = x_start;
    if !row_even && x & 1 != 0 {
        x += 1;
        z += grads.0;
        fr += grads.1;
        lm += grads.2;
    }
    let dz = grads.0 * step as f32;
    let df = grads.1 * step as f32;
    let dl = grads.2 * step as f32;
    while x <= x_end {
        let zi = x >> 1;
        if z > depth[zi] {
            depth[zi] = z;
            shade_glass_px(&mut row[x], x, by, z, fr, lm, hull, rim);
        }
        x += step;
        z += dz;
        fr += df;
        lm += dl;
    }
}

const GLASS_BAYER: [[f32; 4]; 4] = {
    let matrix = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    let mut scaled = [[0.0; 4]; 4];
    let mut i = 0;
    while i < 16 {
        let (y, x) = (i >> 2, i & 3);
        scaled[y][x] = (matrix[y][x] as f32 + 0.5) * (1.0 / 16.0) * 0.68;
        i += 1;
    }
    scaled
};

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn shade_glass_px(
    px: &mut [u8],
    x: usize,
    by: usize,
    z: f32,
    fr: f32,
    lm: f32,
    hull: [u8; 3],
    rim: [u8; 3],
) {
    let depth = (0.68 + z * 0.24).clamp(0.35, 1.15);
    let h_a = (0.10 + 0.18 * lm) * depth;
    let r_a = (0.74 * fr) * depth;
    let total = (h_a + r_a).clamp(0.0, 0.76);
    if total > GLASS_BAYER[by & 3][(x >> 1) & 3] {
        let mix = ((r_a / total.max(1e-4)).clamp(0.0, 1.0) * 256.0) as u32;
        let imix = 256 - mix;
        let r = (u32::from(hull[0]) * imix + u32::from(rim[0]) * mix) >> 8;
        let g = (u32::from(hull[1]) * imix + u32::from(rim[1]) * mix) >> 8;
        let b = (u32::from(hull[2]) * imix + u32::from(rim[2]) * mix) >> 8;
        let a_u8 = ((total * 1.12).min(0.82) * 256.0) as u32;
        let inv = 256 - a_u8;
        px[0] = ((u32::from(px[0]) * inv + r * a_u8) >> 8) as u8;
        px[1] = ((u32::from(px[1]) * inv + g * a_u8) >> 8) as u8;
        px[2] = ((u32::from(px[2]) * inv + b * a_u8) >> 8) as u8;
        px[3] = 255;
    }
}

#[derive(Clone, Copy)]
struct LatticeInk {
    rgb: [u8; 3],
    hw: f32,
    front: f32,
    back: f32,
}

fn draw_lattice_gpu(
    verts: &[ProjVert],
    ring_step: usize,
    rim: [u8; 3],
    hull: [u8; 3],
    mut line: impl FnMut(ProjVert, ProjVert, LatticeInk),
) {
    let rings = LatticeInk {
        rgb: rim,
        hw: 0.6,
        front: 0.88,
        back: 0.12,
    };
    let meridians = LatticeInk {
        rgb: hull,
        hw: 0.5,
        front: 0.68,
        back: 0.08,
    };
    for i in (0..RINGS).step_by(ring_step) {
        for j in 0..SIDES {
            let k = i * STRIDE + j;
            line(verts[k], verts[k + 1], rings);
        }
    }
    for j in (0..SIDES).step_by(2) {
        for i in 0..RINGS {
            let k = i * STRIDE + j;
            line(verts[k], verts[k + STRIDE], meridians);
        }
    }
}

impl SurfaceBand<'_> {
    fn line(&mut self, a: ProjVert, b: ProjVert, ink: LatticeInk) {
        // Two pixels of reach plus the extrapolated end samples.
        if a.sy.max(b.sy) + 5.0 < self.y0 as f32 || a.sy.min(b.sy) - 5.0 >= self.y1 as f32 {
            return;
        }
        fb::line_aa_z_stripe(
            self.rgba,
            self.w,
            self.y0,
            self.zbuf,
            self.zbuf_w,
            (a.sx, a.sy, a.sz),
            (b.sx, b.sy, b.sz),
            ink.rgb,
            ink.hw,
            ink.front,
            0.06,
            ink.back,
        );
    }
}

fn draw_lattice_nodes(fb: &mut PixelFb, verts: &[ProjVert], step: usize, core: [u8; 3]) {
    for i in (0..RINGS).step_by(step) {
        for j in (0..SIDES).step_by(2) {
            let v = verts[i * STRIDE + j];
            let (xi, yi) = (v.sx.round() as isize, v.sy.round() as isize);
            if xi >= 0
                && yi >= 0
                && (xi as usize) < fb.w
                && (yi as usize) < fb.h
                && v.sz + 0.08 >= fb.z_at(xi as usize, yi as usize)
            {
                fb.pixel_blip(v.sx, v.sy, core, core, 1);
            }
        }
    }
}

fn draw_gimbal_gpu(fb: &mut PixelFb, mesh: Mesh, angle: f32, pitch_off: f32) {
    if fb.w < 320 || fb.h < 180 {
        return;
    }
    let pal = theme::pal();
    let (cx, cy) = (44.0f32, fb.h as f32 - 44.0);
    let len = 26.0f32;
    let yaw = angle.sin_cos();
    let pitch = mesh_pitch(mesh, angle, pitch_off);
    fb.ring_aa(
        cx,
        cy,
        len + 4.0,
        color_rgb(pal.edge),
        0.5,
        0.0,
        0.35,
        false,
    );
    for (axis, col) in [
        (Vec3::new(1., 0., 0.), color_rgb(pal.secondary)),
        (Vec3::new(0., 1., 0.), color_rgb(pal.primary)),
        (Vec3::new(0., 0., 1.), color_rgb(pal.warn)),
    ] {
        let p = rotate(axis, yaw, pitch);
        let tip = (cx + p.x * len, cy - p.y * len);
        fb.line_aa((cx, cy), tip, col, 0.85, 1.2, 0.92, true);
        fb.dot_glow(tip.0, tip.1, col, 1.4, 1.8, 0.95, true);
    }
}

fn render_braille(buf: &mut Buffer, body: Rect, state: &SceneState, angle: f32) {
    braille::with_braille(body, buf, state.ascii, state.reduced_color, |grid| {
        if state.mesh == Mesh::Lorenz {
            render_lorenz_braille(grid, state, angle);
            return;
        }
        if super::mesh3d_extra::is_special(state.mesh) {
            let pr = mesh_pitch_rad(state.mesh, angle, state.camera.pitch_off);
            super::mesh3d_extra::render_braille(grid, state, angle, pr);
            return;
        }
        let data = baked_mesh(state.mesh);
        let verts = project_verts_gpu(
            data,
            grid.width() as f32,
            grid.height() as f32,
            state,
            angle,
        );
        let ring_step = if body.height < 18 { 4 } else { 2 };
        draw_braille_rings(grid, &verts, ring_step, state.accent);
        draw_braille_meridians(grid, &verts);
    });
}

fn draw_braille_rings(
    grid: &mut braille::BrailleGrid,
    verts: &[ProjVert],
    ring_step: usize,
    accent: Color,
) {
    let pal = theme::pal();
    for i in (0..RINGS).step_by(ring_step) {
        for j in 0..SIDES {
            let a = verts[i * STRIDE + j];
            let b = verts[i * STRIDE + j + 1];
            let z = (a.sz + b.sz) * 0.5;
            let (ink, pri) = if z > 0.25 {
                (accent, 3)
            } else if z > -0.35 {
                (pal.secondary, 2)
            } else {
                (pal.edge, 1)
            };
            grid.line(
                (f64::from(a.sx), f64::from(a.sy)),
                (f64::from(b.sx), f64::from(b.sy)),
                ink,
                pri,
            );
        }
    }
}

fn draw_braille_meridians(grid: &mut braille::BrailleGrid, verts: &[ProjVert]) {
    let pal = theme::pal();
    for j in (0..SIDES).step_by(2) {
        for i in 0..RINGS {
            let a = verts[i * STRIDE + j];
            let b = verts[(i + 1) * STRIDE + j];
            let z = (a.sz + b.sz) * 0.5;
            if z > -0.1 {
                grid.line(
                    (f64::from(a.sx), f64::from(a.sy)),
                    (f64::from(b.sx), f64::from(b.sy)),
                    if z > 0.35 { pal.primary } else { pal.secondary },
                    2,
                );
            }
        }
    }
}

fn render_lorenz_braille(grid: &mut braille::BrailleGrid, state: &SceneState, angle: f32) {
    let yaw = angle.sin_cos();
    let pitch = mesh_pitch(Mesh::Lorenz, angle, state.camera.pitch_off);
    let (w, h) = (grid.width() as f32, grid.height() as f32);
    let scale = (w / 3.3).min(h / 3.1) * state.camera.zoom;
    let curve = lorenz_curve();
    let len = curve.len();
    let h0 = (state.tick as usize * 5) % len;
    let heads = [h0, (h0 + len / 3) % len, (h0 + (len * 2) / 3) % len];
    let pal = theme::pal();
    let proj = |p: Vec3| -> (f64, f64) {
        let t = rotate(p, yaw, pitch);
        let z = scale * 4.5 / (4.5 - t.z * 0.55);
        (f64::from(w * 0.5 + t.x * z), f64::from(h * 0.5 - t.y * z))
    };
    let mut prev = proj(curve[0].pos);
    for (idx, pt) in curve.iter().enumerate().skip(1) {
        let next = proj(pt.pos);
        if (next.0 - prev.0).abs() + (next.1 - prev.1).abs() < 1.35 {
            continue;
        }
        let behind = lorenz_comet_dist(idx, len, heads);
        let (ink, pri) = if behind < 80 {
            (pal.warn, 4)
        } else if pt.vel > 0.55 {
            (state.accent, 3)
        } else {
            (pal.secondary, 1)
        };
        grid.line(prev, next, ink, pri);
        prev = next;
    }
}

fn draw_bg_grid(buf: &mut Buffer, area: Rect, ascii: bool) {
    let center = area.height / 2;
    let dot = if ascii { '.' } else { '·' };
    let grid = theme::pal().grid;
    for y in (0..area.height).filter(|y| y.abs_diff(center).is_multiple_of(4)) {
        for x in (0..area.width).filter(|x| x.abs_diff(area.width / 2).is_multiple_of(8)) {
            let ch = if y == center { '+' } else { dot };
            buf[(area.x + x, area.y + y)].set_char(ch).set_fg(grid);
        }
    }
}

fn draw_axes(buf: &mut Buffer, area: Rect, mesh: Mesh, angle: f32, pitch_off: f32, ascii: bool) {
    if area.width < 64 || area.height < 17 {
        return;
    }
    let pal = theme::pal();
    let (cx, cy) = (i32::from(area.x) + 7, i32::from(area.bottom()) - 4);
    let dot = if ascii { '.' } else { '·' };
    for (axis, label, tint) in [
        (Vec3::new(1., 0., 0.), 'X', pal.secondary),
        (Vec3::new(0., 1., 0.), 'Y', pal.primary),
        (Vec3::new(0., 0., 1.), 'Z', pal.warn),
    ] {
        let p = rotate(axis, angle.sin_cos(), mesh_pitch(mesh, angle, pitch_off));
        for step in 1..=5 {
            let x = cx + (p.x * step as f32).round() as i32;
            let y = cy - (p.y * step as f32 * 0.5).round() as i32;
            let c = if step == 5 { label } else { dot };
            buf[(x as u16, y as u16)].set_char(c).set_fg(tint);
        }
    }
    buf[(cx as u16, cy as u16)].set_char('+').set_fg(pal.muted);
}

fn draw_labels(buf: &mut Buffer, area: Rect, state: &SceneState, angle: f32, gpu: bool) {
    let labels = theme::inset(area, 1, 0);
    theme::write(
        buf,
        labels,
        &state.mesh.name().to_uppercase(),
        theme::bold(theme::TEXT),
    );
    let deg = if state.ascii { "d" } else { "°" };
    let yaw = format!(
        "YAW {:03.0}{deg}",
        angle.to_degrees().rem_euclid(360.0).round() % 360.0
    );
    theme::right(buf, labels, &yaw, theme::fg(theme::MUTED));
    let last = theme::row(labels, labels.height - 1);
    theme::write(
        buf,
        last,
        if gpu { "HOLOCORE GPU" } else { "HOLOCORE 3D" },
        theme::fg(theme::MUTED),
    );
    theme::right(
        buf,
        last,
        state.mesh.spec_tag(state.ascii),
        theme::fg(theme::MUTED),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn make_state(mesh: Mesh, zoom: f32) -> SceneState<'static> {
        static EMPTY: std::sync::OnceLock<BTreeMap<String, crate::model::Snapshot>> =
            std::sync::OnceLock::new();
        SceneState {
            tick: 317,
            clock: 0,
            seed: 42,
            rotation: 0,
            tracking: None,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            audio: None,
            signals: None,
            probe: None,
            observer: ("", 0.0, 0.0),
            demo: true,
            mesh,
            camera: crate::input::OrbitCamera {
                zoom,
                pitch_off: -0.17,
                ..Default::default()
            },
            scope_mode: Default::default(),
            plasma_mode: Default::default(),
            plasma_salt: 0,
            starfield_mode: Default::default(),
            starfield_salt: 0,
            matrix_mode: Default::default(),
            matrix_salt: 0,
            air_projection: Default::default(),
            opsec_ctrl: Default::default(),
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
            accent: theme::MINT,
            ascii: false,
            reduced_color: false,
            reactive: false,
            snapshots: EMPTY.get_or_init(BTreeMap::new),
        }
    }

    fn frame(w: usize, h: usize) -> PixelFb {
        let mut fb = PixelFb::default();
        fb.resize_fill_bg(w, h, [19, 27, 45]);
        fb
    }

    fn assert_same(a: &PixelFb, b: &PixelFb) {
        assert_eq!(a.rgba.len(), b.rgba.len());
        if let Some(i) = a.rgba.iter().zip(&b.rgba).position(|(x, y)| x != y) {
            panic!(
                "{}x{} at ({}, {}) channel {}: {} vs {}",
                a.w,
                a.h,
                i / 4 % a.w,
                i / 4 / a.w,
                i % 4,
                a.rgba[i],
                b.rgba[i]
            );
        }
        assert_eq!(a.zbuf.len(), b.zbuf.len());
        assert!(
            a.zbuf
                .iter()
                .zip(&b.zbuf)
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
    }

    #[test]
    fn parallel_surface_matches_one_band_and_pixel_fb_depth_lines() {
        for (mesh, w, h, angle, zoom) in [
            (Mesh::Trefoil, 321, 181, 0.27, 1.0),
            (Mesh::Mobius, 496, 300, 1.65, 1.48),
            (Mesh::Klein, 417, 249, -0.73, 2.12),
            (Mesh::HarmonicSphere, 593, 355, 0.53, 1.1),
        ] {
            let state = make_state(mesh, zoom);
            let mut reference = frame(w, h);
            let mut actual = frame(w, h);
            draw_surface(&mut reference, &state, angle, 1);
            draw_surface(&mut actual, &state, angle, 6);
            assert!(reference.zbuf.iter().any(|z| z.is_finite()));
            assert_same(&reference, &actual);
        }
    }

    #[test]
    fn parallel_lorenz_matches_pixel_fb_lines() {
        for (w, h, angle, zoom) in [
            (243, 121, 0.11, 1.0),
            (533, 302, 1.63, 1.47),
            (919, 573, -0.33, 2.05),
            (1440, 900, 0.74, 1.0),
        ] {
            let state = make_state(Mesh::Lorenz, zoom);
            let mut reference = frame(w, h);
            let mut actual = frame(w, h);
            draw_lorenz(&mut reference, &state, angle, false);
            draw_lorenz(&mut actual, &state, angle, true);
            assert_same(&reference, &actual);
        }
    }

    #[test]
    fn glass_thresholds_and_clip_round_like_division() {
        for (y, row) in GLASS_BAYER.iter().enumerate() {
            for (x, &threshold) in row.iter().enumerate() {
                assert_eq!(threshold.to_bits(), (fb::bayer4(x, y) * 0.68).to_bits());
            }
        }
        for slope in [0.000031_f32, 0.13, -0.0067, -0.5, 0.017] {
            let inv = f64::from(slope).recip();
            for x in 0..1440 {
                let v = -(x as f32) * slope;
                for val in [v.next_down(), v, v.next_up()] {
                    let (mut lo, mut hi) = (-1.0, 1500.0);
                    clip_edge(val, slope, inv, &mut lo, &mut hi);
                    let bound = if slope > 0.0 { lo } else { hi };
                    assert_eq!(bound.to_bits(), (-val / slope).to_bits());
                }
            }
        }
    }
}
