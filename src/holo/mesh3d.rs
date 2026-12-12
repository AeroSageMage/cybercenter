//! Dual-tier Holographic 3D Mesh Engine (HoloMesh3D):
//! Tier 1 (GPU PixelFb): translucent Z-buffered Fresnel glass hull + razor-sharp depth-tested
//! anti-aliased 3D vector wireframe lattice + glowing nodes + drafting reticle + 3D gimbal.
//! Tier 2 (Unicode): razor-sharp 2x4 binary Braille wireframe (zero fuzzy 2x2 blocks).
use super::{
    braille, color_rgb,
    fb::{self, PixelFb},
    kitty, palette_hash, sig_hash,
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

fn render_lorenz_gpu(fb: &mut PixelFb, state: &SceneState, angle: f32) {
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
    let mut prev = proj(curve[0].pos);
    for (idx, pt) in curve.iter().enumerate().skip(1) {
        let next = proj(pt.pos);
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
        fb.line_aa(
            (prev.0, prev.1),
            (next.0, next.1),
            rgb,
            hw,
            glow,
            alpha,
            true,
        );
        prev = next;
    }
    for h_idx in heads {
        let comet = proj(curve[h_idx].pos);
        fb.dot_glow(comet.0, comet.1, warn, 2.2, 7.2, 0.92, true);
        fb.dot_glow(comet.0, comet.1, white, 1.3, 3.0, 1.0, true);
    }
}

fn render_surface_gpu(fb: &mut PixelFb, state: &SceneState, angle: f32) {
    let data = baked_mesh(state.mesh);
    thread_local! {
        static PROJ_SCRATCH: std::cell::RefCell<Vec<ProjVert>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    PROJ_SCRATCH.with(|cell| {
        let mut verts = cell.borrow_mut();
        project_verts_into(data, fb.w as f32, fb.h as f32, state, angle, &mut verts);
        fb.clear_zbuf();
        let pal = theme::pal();
        let hull_rgb = color_rgb(pal.secondary);
        let rim_rgb = super::resolve_rgb(state.accent);
        let core_rgb = color_rgb(pal.text);
        for i in 0..RINGS {
            for j in 0..SIDES {
                let a = i * STRIDE + j;
                let b = a + STRIDE;
                for tri in [
                    [verts[a], verts[b], verts[b + 1]],
                    [verts[a], verts[b + 1], verts[a + 1]],
                ] {
                    raster_glass_tri(fb, tri, data, hull_rgb, rim_rgb);
                }
            }
        }
        draw_lattice_gpu(fb, &verts, rim_rgb, hull_rgb, core_rgb);
    });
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

fn raster_glass_tri(
    fb: &mut PixelFb,
    tri: [ProjVert; 3],
    data: &MeshData,
    hull: [u8; 3],
    rim: [u8; 3],
) {
    let [a, b, c] = tri;
    let det = (b.sx - a.sx) * (c.sy - a.sy) - (b.sy - a.sy) * (c.sx - a.sx);
    if det.abs() < 1e-3 || (data.cull_backfaces && det * data.front_sign < 0.0) {
        return;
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
        return;
    }
    for y in y0..y1 {
        raster_glass_row(fb, tri, ds, dt, (dz_dx, df_dx, dl_dx), hull, rim, y, x0..x1);
    }
}

#[inline(always)]
fn clip_edge(val: f32, slope: f32, lo: &mut f32, hi: &mut f32) {
    if slope > 1e-8 {
        *lo = lo.max(-val / slope);
    } else if slope < -1e-8 {
        *hi = hi.min(-val / slope);
    } else if val < 0.0 {
        *lo = *hi + 1.0;
    }
}

#[allow(clippy::too_many_arguments)]
fn raster_glass_row(
    fb: &mut PixelFb,
    tri: [ProjVert; 3],
    ds: [f32; 2],
    dt: [f32; 2],
    grads: (f32, f32, f32),
    hull: [u8; 3],
    rim: [u8; 3],
    y: usize,
    xs: std::ops::Range<usize>,
) {
    let [a, b, c] = tri;
    let dy = y as f32 + 0.5 - a.sy;
    let dx0 = xs.start as f32 + 0.5 - a.sx;
    let s0 = dx0 * ds[0] + dy * ds[1];
    let t0 = dx0 * dt[0] + dy * dt[1];
    let mut lo = 0.0f32;
    let mut hi = (xs.end - xs.start - 1) as f32;
    clip_edge(s0 + 0.001, ds[0], &mut lo, &mut hi);
    clip_edge(t0 + 0.001, dt[0], &mut lo, &mut hi);
    clip_edge(1.001 - s0 - t0, -(ds[0] + dt[0]), &mut lo, &mut hi);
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
    let z_off = by * fb.zbuf_w;
    let r_off = y * fb.w * 4;
    if row_even {
        for x in x_start..=x_end {
            let zi = z_off + (x >> 1);
            if z > fb.zbuf[zi] {
                fb.zbuf[zi] = z;
                shade_glass_px(
                    &mut fb.rgba[r_off + x * 4..r_off + x * 4 + 4],
                    x,
                    by,
                    z,
                    fr,
                    lm,
                    hull,
                    rim,
                );
            }
            z += grads.0;
            fr += grads.1;
            lm += grads.2;
        }
    } else {
        // Odd rows only shade even x pixels; step by 2 to halve iterations with bit-exact output.
        let mut x = (x_start + 1) & !1;
        if x > x_start {
            z += grads.0;
            fr += grads.1;
            lm += grads.2;
        }
        let (dz2, df2, dl2) = (grads.0 * 2.0, grads.1 * 2.0, grads.2 * 2.0);
        while x <= x_end {
            let zi = z_off + (x >> 1);
            if z > fb.zbuf[zi] {
                fb.zbuf[zi] = z;
                shade_glass_px(
                    &mut fb.rgba[r_off + x * 4..r_off + x * 4 + 4],
                    x,
                    by,
                    z,
                    fr,
                    lm,
                    hull,
                    rim,
                );
            }
            x += 2;
            z += dz2;
            fr += df2;
            lm += dl2;
        }
    }
}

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
    if total > fb::bayer4(x >> 1, by) * 0.68 {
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

fn draw_lattice_gpu(
    fb: &mut PixelFb,
    verts: &[ProjVert],
    rim: [u8; 3],
    hull: [u8; 3],
    core: [u8; 3],
) {
    let ring_step = if fb.h < 220 { 4 } else { 2 };
    for i in (0..RINGS).step_by(ring_step) {
        for j in 0..SIDES {
            let p0 = verts[i * STRIDE + j];
            let p1 = verts[i * STRIDE + j + 1];
            fb.line_aa_z(
                (p0.sx, p0.sy, p0.sz),
                (p1.sx, p1.sy, p1.sz),
                rim,
                0.6,
                0.88,
                0.06,
                0.12,
            );
        }
    }
    for j in (0..SIDES).step_by(2) {
        for i in 0..RINGS {
            let p0 = verts[i * STRIDE + j];
            let p1 = verts[(i + 1) * STRIDE + j];
            fb.line_aa_z(
                (p0.sx, p0.sy, p0.sz),
                (p1.sx, p1.sy, p1.sz),
                hull,
                0.5,
                0.68,
                0.06,
                0.08,
            );
        }
    }
    draw_lattice_nodes(fb, verts, ring_step * 2, core);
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
