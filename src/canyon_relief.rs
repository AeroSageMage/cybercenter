//! NOAA ETOPO 2022 terrain plates and measured-coordinate elevation sections.
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty, stage25d,
    },
    keymap::WidgetOp,
    palette::Palette,
    scenes::SceneState,
    theme::{self, BAR, MINT, MUTED, TEAL, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use std::sync::OnceLock;

pub(crate) const URL: &str = "https://www.ncei.noaa.gov/products/etopo-global-relief-model";
const W: usize = 144;
const H: usize = 112;
const GRID_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/etopo.bin.zlib"));

fn grid_bytes() -> &'static [u8] {
    static GRID: OnceLock<Vec<u8>> = OnceLock::new();
    GRID.get_or_init(|| crate::asset_codec::inflate_zlib(GRID_ZLIB))
}
const MAP: [f32; 4] = [0.054, 0.124, 0.671, 0.652];
const SECTION: [f32; 4] = [0.086, 0.759, 0.931, 0.922];
const ZMIN: f32 = -4500.;
const ZMAX: f32 = 1800.;
type Pt = (f32, f32);
type Ink = [u8; 3];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Pick(usize, usize);

#[derive(Clone, Copy)]
struct Region {
    name: &'static str,
    bounds: [f32; 4],
    focus: Pick,
}

const REGIONS: [Region; 2] = [
    Region {
        name: "MONTEREY CANYON",
        bounds: [-122.8, 36.28, -121.68, 37.08],
        focus: Pick(89, 53),
    },
    Region {
        name: "HUDSON CANYON",
        bounds: [-74.15, 38.65, -71.65, 40.60],
        focus: Pick(117, 70),
    },
];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Ctrl {
    region: usize,
    plan: bool,
    north_south: bool,
    point: Pick,
}
impl Default for Ctrl {
    fn default() -> Self {
        Self {
            region: 0,
            plan: false,
            north_south: false,
            point: REGIONS[0].focus,
        }
    }
}
fn step(n: usize, d: i8, limit: usize) -> usize {
    n.saturating_add_signed(isize::from(d)).min(limit - 1)
}
impl Ctrl {
    pub fn action(&mut self, op: WidgetOp) {
        match op {
            WidgetOp::Tab(_) => {
                self.region = 1 - self.region;
                self.point = REGIONS[self.region].focus;
            }
            WidgetOp::View => self.plan = !self.plan,
            WidgetOp::Verb => self.north_south = !self.north_south,
            WidgetOp::Item(d) => self.jog(d, false),
            WidgetOp::Zoom(d) => self.jog(d, true),
            _ => {}
        }
    }
    fn jog(&mut self, d: i8, along: bool) {
        if along != self.north_south {
            self.point.0 = step(self.point.0, d, W);
        } else {
            self.point.1 = step(self.point.1, d, H);
        }
    }
    pub fn pick(&mut self, p: Pick) {
        self.point = p;
    }
    pub(crate) fn is_3d(self) -> bool {
        !self.plan
    }
    fn track(self, i: usize) -> Pick {
        if self.north_south {
            Pick(self.point.0, i)
        } else {
            Pick(i, self.point.1)
        }
    }
    fn len(self) -> usize {
        if self.north_south { H } else { W }
    }
    fn index(self) -> usize {
        if self.north_south {
            self.point.1
        } else {
            self.point.0
        }
    }
}
fn elevation(region: usize, Pick(x, y): Pick) -> f32 {
    let raw = grid_bytes();
    let i = 8 + 2 * ((region * H + y) * W + x);
    f32::from(i16::from_le_bytes([raw[i], raw[i + 1]]))
}
fn geo(region: usize, Pick(x, y): Pick) -> Pt {
    let [l, b, r, t] = REGIONS[region].bounds;
    (
        l + (r - l) * (x as f32 + 0.5) / W as f32,
        t - (t - b) * (y as f32 + 0.5) / H as f32,
    )
}
fn rect_point([l, t, r, b]: [f32; 4], u: f32, v: f32) -> Pt {
    (l + u * (r - l), t + v * (b - t))
}
fn cam_angles(cam: crate::input::OrbitCamera) -> (f32, f32) {
    (
        cam.yaw_off.clamp(-0.95, 0.95),
        cam.pitch_off.clamp(-0.38, 0.48),
    )
}
fn cam_key(cam: crate::input::OrbitCamera) -> u64 {
    let (yaw, pitch) = cam_angles(cam);
    let yq = ((yaw + 1.5) * 60.0).round() as u64;
    let pq = ((pitch + 1.0) * 60.0).round() as u64;
    (yq << 16) ^ pq
}
fn world_cam(u: f32, v: f32, z: f32, cam: crate::input::OrbitCamera) -> (Pt, f32) {
    let (yaw, pitch) = cam_angles(cam);
    let (sy, cy) = yaw.sin_cos();
    let du = u - 0.5;
    let dv = v - 0.5;
    let ru = du * cy - dv * sy + 0.5;
    let rv = du * sy + dv * cy + 0.5;
    let tilt = (1.0 + pitch * 0.72).clamp(0.62, 1.42);
    let z_scale = 0.000052 * (1.0 - pitch * 0.45).clamp(0.68, 1.35);
    let x = 0.055 + ru * 0.505 + rv * 0.116;
    let y = 0.213 + (rv - 0.5) * 0.235 * tilt + 0.1175 - (ru - 0.5) * 0.05 - 0.025 - z * z_scale;
    let depth = rv + z * 0.00012;
    ((x, y), depth)
}
fn position(c: Ctrl, p: Pick, z: f32, cam: crate::input::OrbitCamera) -> (Pt, f32) {
    let (u, v) = (p.0 as f32 / (W - 1) as f32, p.1 as f32 / (H - 1) as f32);
    if c.plan {
        (rect_point(MAP, u, v), v)
    } else {
        world_cam(u, v, z, cam)
    }
}
fn terrain(c: Ctrl, p: Pick, cam: crate::input::OrbitCamera) -> Pt {
    position(c, p, elevation(c.region, p), cam).0
}
fn pixel(f: &PixelFb, (x, y): Pt) -> Pt {
    (x * f.w as f32, y * f.h as f32)
}
fn line(f: &mut PixelFb, a: Pt, b: Pt, ink: Ink, alpha: f32) {
    f.line_aa(pixel(f, a), pixel(f, b), ink, 0.78, 2.1, alpha, false);
}
fn lerp(a: Ink, b: Ink, t: f32) -> Ink {
    std::array::from_fn(|i| (f32::from(a[i]) * (1. - t) + f32::from(b[i]) * t) as u8)
}
fn tint(p: &Palette, z: f32) -> Ink {
    let deep = lerp(color_rgb(p.night_bg), color_rgb(p.edge), 0.32);
    let mid = lerp(color_rgb(p.edge), color_rgb(p.secondary), 0.72);
    let shelf = color_rgb(p.primary);
    let coast = lerp(color_rgb(p.primary), color_rgb(p.warn), 0.52);
    let peak = lerp(color_rgb(p.warn), color_rgb(p.text), 0.35);
    if z >= 0. {
        return lerp(coast, peak, (z / 1100.).min(1.));
    }
    let v = (1. + z / 3800.).clamp(0., 1.);
    if v < 0.56 {
        lerp(deep, mid, v / 0.56)
    } else {
        lerp(mid, shelf, (v - 0.56) / 0.44)
    }
}
fn shade(p: &Palette, c: Ctrl, Pick(x, y): Pick) -> Ink {
    let z = elevation(c.region, Pick(x, y));
    let dx = elevation(c.region, Pick((x + 1).min(W - 1), y))
        - elevation(c.region, Pick(x.saturating_sub(1), y));
    let dy = elevation(c.region, Pick(x, (y + 1).min(H - 1)))
        - elevation(c.region, Pick(x, y.saturating_sub(1)));
    let k = (0.83 + (dx * 0.0008 + dy * 0.0012).clamp(-0.45, 0.38)).max(0.3);
    tint(p, z).map(|v| (f32::from(v) * k).min(255.) as u8)
}
fn grid(f: &mut PixelFb, p: &Palette, cam: crate::input::OrbitCamera) {
    let edge = color_rgb(p.edge);
    for i in 0..=8 {
        let v = i as f32 / 8.;
        line(
            f,
            world_cam(0., v, -4200., cam).0,
            world_cam(1., v, -4200., cam).0,
            edge,
            0.59,
        );
        line(
            f,
            world_cam(v, 0., -4200., cam).0,
            world_cam(v, 1., -4200., cam).0,
            edge,
            0.59,
        );
    }
}
fn flat(f: &mut PixelFb, p: &Palette, c: Ctrl) {
    let [l, t, r, b] = MAP;
    let (w, h) = (f.w as f32, f.h as f32);
    let x = |i| (w * (l + (r - l) * i as f32 / W as f32)) as usize;
    let y = |j| (h * (t + (b - t) * j as f32 / H as f32)) as usize;
    for j in 0..H {
        for i in 0..W {
            let ink = shade(p, c, Pick(i, j));
            for n in y(j)..y(j + 1) {
                f.blend_span_u8(n, x(i), x(i + 1), ink, 256);
            }
        }
    }
}
#[derive(Clone, Copy)]
struct Vertex {
    at: Pt,
    depth: f32,
}

impl Vertex {
    fn new(c: Ctrl, p: Pick, cam: crate::input::OrbitCamera) -> Self {
        let (at, depth) = position(c, p, elevation(c.region, p), cam);
        Self { at, depth }
    }
}

fn face(Pick(x, y): Pick) -> [Pick; 4] {
    let xr = (x + 2).min(W - 1);
    let yd = (y + 2).min(H - 1);
    [Pick(x, y), Pick(xr, y), Pick(xr, yd), Pick(x, yd)]
}

fn faces() -> impl Iterator<Item = Pick> {
    (0..H - 1)
        .step_by(2)
        .flat_map(|y| (0..W - 1).step_by(2).map(move |x| Pick(x, y)))
}

fn edge((ax, ay): Pt, (bx, by): Pt, (px, py): Pt) -> f32 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}

fn weights([a, b, c]: [Pt; 3], at: Pt) -> Option<[f32; 3]> {
    let d = edge(a, b, c);
    if d.abs() < 1e-10 {
        return None;
    }
    let u = edge(b, c, at) / d;
    let v = edge(c, a, at) / d;
    let w = 1. - u - v;
    (u.min(v).min(w) >= -1e-4).then_some([u, v, w])
}

fn inv_depth(tri: [Vertex; 3], uvw: [f32; 3]) -> f32 {
    tri.into_iter().zip(uvw).map(|(v, q)| v.depth * q).sum()
}

fn scan_face(f: &mut PixelFb, zbuf: &mut [f32], tri: [Vertex; 3], color: Ink) {
    let at = tri.map(|v| pixel(f, v.at));
    let extent = |axis: fn(Pt) -> f32, cap: usize| {
        let a = at.map(axis);
        let low = a.into_iter().fold(f32::INFINITY, f32::min);
        let high = a.into_iter().fold(f32::NEG_INFINITY, f32::max);
        (low.floor().max(0.) as usize)..((high.ceil() as usize).min(cap))
    };
    let cols = extent(|p| p.0, f.w);
    for y in extent(|p| p.1, f.h) {
        for x in cols.clone() {
            let Some(uvw) = weights(at, (x as f32 + 0.5, y as f32 + 0.5)) else {
                continue;
            };
            let depth = inv_depth(tri, uvw);
            let slot = &mut zbuf[y * f.w + x];
            if depth >= *slot {
                *slot = depth;
                f.blend_over(x, y, color, 1.);
            }
        }
    }
}

fn relief(f: &mut PixelFb, p: &Palette, c: Ctrl, cam: crate::input::OrbitCamera) {
    grid(f, p, cam);
    let mut zbuf = vec![f32::NEG_INFINITY; f.w * f.h];
    for q @ Pick(x, y) in faces() {
        let [a, b, d, e] = face(q).map(|pt| Vertex::new(c, pt, cam));
        let color = shade(p, c, Pick(x + 1, y + 1));
        scan_face(f, &mut zbuf, [a, b, e], color);
        scan_face(f, &mut zbuf, [b, d, e], color);
    }
    let a = terrain(c, Pick(0, H - 1), cam);
    let b = terrain(c, Pick(W - 1, H - 1), cam);
    let edge = color_rgb(p.edge);
    line(f, a, world_cam(0., 1., -4200., cam).0, edge, 0.7);
    line(f, b, world_cam(1., 1., -4200., cam).0, edge, 0.7);
    line(
        f,
        world_cam(0., 1., -4200., cam).0,
        world_cam(1., 1., -4200., cam).0,
        edge,
        0.7,
    );
}

fn plot(f: &mut PixelFb, p: &Palette) {
    let edge = color_rgb(p.edge);
    for i in 0..=5 {
        let q = i as f32 / 5.;
        line(
            f,
            rect_point(SECTION, q, 0.),
            rect_point(SECTION, q, 1.),
            edge,
            0.66,
        );
        line(
            f,
            rect_point(SECTION, 0., q),
            rect_point(SECTION, 1., q),
            edge,
            0.66,
        );
    }
    let sea = ZMAX / (ZMAX - ZMIN);
    line(
        f,
        rect_point(SECTION, 0., sea),
        rect_point(SECTION, 1., sea),
        color_rgb(p.warn),
        0.65,
    );
}
fn depth_key(f: &mut PixelFb, p: &Palette) {
    let (x, y) = pixel(f, (0.717, 0.653));
    let n = (f.w as f32 * 0.24) as usize;
    for i in 0..n {
        let ink = tint(p, -3800. + i as f32 / n as f32 * 3800.);
        for j in y as usize..y as usize + 6 {
            f.blend_span_u8(j, x as usize + i, x as usize + i + 1, ink, 256);
        }
    }
}

fn paint(f: &mut PixelFb, p: &Palette, c: Ctrl, cam: crate::input::OrbitCamera) {
    f.fill_bg(color_rgb(p.night_bg));
    if c.plan {
        flat(f, p, c);
    } else {
        relief(f, p, c, cam);
    }
    plot(f, p);
    depth_key(f, p);
    stage25d::draw_chamber_frame(f, color_rgb(p.edge), color_rgb(p.primary));
}
fn plot_point(c: Ctrl, i: usize) -> Pt {
    let z = elevation(c.region, c.track(i));
    rect_point(
        SECTION,
        i as f32 / (c.len() - 1) as f32,
        ((ZMAX - z) / (ZMAX - ZMIN)).clamp(0., 1.),
    )
}
fn section(f: &mut PixelFb, p: &Palette, c: Ctrl, cam: crate::input::OrbitCamera) {
    let ink = color_rgb(p.reticle);
    let count = c.len();
    for i in 1..count {
        let a = plot_point(c, i - 1);
        let b = plot_point(c, i);
        let z = elevation(c.region, c.track(i));
        let [_, _, _, bottom] = SECTION;
        let pts = [a, b, (b.0, bottom), (a.0, bottom)].map(|pt| pixel(f, pt));
        f.fill_quad_over(pts, tint(p, z), 0.34);
        line(f, a, b, ink, 0.93);
        let k = terrain(c, c.track(i - 1), cam);
        let l = terrain(c, c.track(i), cam);
        line(f, k, l, ink, 0.87);
    }
    let dot = |f: &mut PixelFb, pt| {
        let (x, y) = pixel(f, pt);
        f.ring_aa(x, y, 7.5, ink, 0.83, 2.5, 0.95, false);
        f.dot_glow(x, y, ink, 2.1, 5.6, 0.94, true);
    };
    dot(f, plot_point(c, c.index()));
    dot(f, terrain(c, c.point, cam));
}
fn draw(f: &mut PixelFb, p: &Palette, c: Ctrl, cam: crate::input::OrbitCamera) {
    let ck = if c.plan { 0 } else { cam_key(cam) };
    let key = BackdropKey {
        tag: 999,
        w: f.w as u16,
        h: f.h as u16,
        pal_hash: holo::palette_hash(*p),
        params: ((c.region * 2 + usize::from(c.plan)) as u64) ^ (ck.rotate_left(7)),
    };
    cache::get_or_render(f, key, false, |f| paint(f, p, c, cam));
    section(f, p, c, cam);
}
fn area(r: Rect) -> Option<Rect> {
    (r.width >= 89 && r.height >= 26).then(|| Rect::new(r.x, r.y + 2, r.width, r.height - 3))
}
fn text(buf: &mut Buffer, a: Rect, x: f32, y: f32, s: &str, style: Style) {
    let col = (x * f32::from(a.width)) as u16;
    write(
        buf,
        Rect::new(
            a.x + col,
            a.y + (y * f32::from(a.height)) as u16,
            a.width - col,
            1,
        ),
        s,
        style,
    );
}
fn read(c: Ctrl) -> String {
    let z = elevation(c.region, c.point);
    if z < 0. {
        format!("{:.0} m BELOW DATUM", -z)
    } else {
        format!("{z:.0} m ABOVE DATUM")
    }
}
fn section_name(c: Ctrl) -> &'static str {
    if c.north_south {
        "NORTH–SOUTH SECTION"
    } else {
        "WEST–EAST SECTION"
    }
}
fn canvas(buf: &mut Buffer, a: Rect, c: Ctrl) {
    let mode = if c.plan {
        "NORTH-UP / PLAN"
    } else {
        "OBLIQUE / Z EXAGGERATED"
    };
    text(buf, a, 0.048, 0.047, mode, bold(TEAL));
    let (lon, lat) = geo(c.region, c.point);
    text(buf, a, 0.715, 0.107, "SELECTED CELL", bold(TEAL));
    text(
        buf,
        a,
        0.715,
        0.175,
        &format!("{lat:.3} N / {:.3} W", -lon),
        fg(MUTED),
    );
    text(buf, a, 0.715, 0.253, &read(c), bold(MINT));
    text(buf, a, 0.715, 0.378, section_name(c), fg(MUTED));
    let range = format!("{} / {} CELLS", c.index() + 1, c.len());
    text(buf, a, 0.715, 0.45, &range, fg(MUTED));
    text(buf, a, 0.715, 0.552, "ETOPO 2022 / EGM2008", fg(MUTED));
    text(buf, a, 0.715, 0.611, "NOT FOR NAVIGATION", fg(MUTED));
    text(buf, a, 0.716, 0.692, "-3800 m", fg(MUTED));
    text(buf, a, 0.914, 0.692, "0 m", fg(MUTED));
    text(buf, a, 0.085, 0.702, "SECTION / ELEVATION (m)", bold(TEAL));
    text(buf, a, 0.025, 0.756, "1800", fg(MUTED));
    text(buf, a, 0.052, 0.808, "0", fg(MUTED));
    text(buf, a, 0.017, 0.901, "-4500", fg(MUTED));
    text(
        buf,
        a,
        0.084,
        0.943,
        if c.north_south { "NORTH" } else { "WEST" },
        fg(MUTED),
    );
    text(
        buf,
        a,
        0.888,
        0.943,
        if c.north_south { "SOUTH" } else { "EAST" },
        fg(MUTED),
    );
}
fn compact(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let (lon, lat) = geo(c.region, c.point);
    write(
        buf,
        row(r, 3),
        &format!(" {lat:.3} N / {:.3} W", -lon),
        fg(MUTED),
    );
    write(buf, row(r, 4), &read(c), bold(MINT));
    let axis = if c.north_south {
        "NORTH-SOUTH SECTION"
    } else {
        "WEST-EAST SECTION"
    };
    write(buf, row(r, 5), axis, bold(TEAL));
    write(
        buf,
        row(r, 7),
        " A/D Canyon  W/S Section  +/- Point  F Axis",
        fg(MUTED),
    );
}
fn gpu(buf: &mut Buffer, r: Rect, st: &SceneState, c: Ctrl) -> bool {
    let Some(a) = area(r).filter(|_| !st.ascii && !st.reduced_color) else {
        return false;
    };
    let p = theme::pal();
    let cam = st.camera;
    let sig = holo::sig_hash(&[
        999,
        c.region as u64,
        c.plan as u64,
        c.north_south as u64,
        c.point.0 as u64,
        c.point.1 as u64,
        if c.plan { 0 } else { cam_key(cam) },
        holo::palette_hash(p) as u64,
    ]);
    if !kitty::render_panel_raw(a, sig, |f| draw(f, &p, c, cam)) {
        return false;
    }
    holo::register_rect(a);
    canvas(buf, a, c);
    write(
        buf,
        row(r, r.height - 1),
        " A/D Canyon  W/S Section  +/- Point  V Plan/Relief  F Axis  Drag 3D / Click",
        fg(MUTED),
    );
    true
}
pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = st.tracking.map(|s| s.canyon_relief).unwrap_or_default();
    theme::fill(buf, row(r, 0), BAR);
    write(buf, row(r, 0), " SEAFLOOR CANYON ATLAS", bold(TEAL));
    write(
        buf,
        row(r, 1),
        &format!(" {} / NOAA NCEI ETOPO 2022", REGIONS[c.region].name),
        fg(MUTED),
    );
    if !gpu(buf, r, st, c) {
        compact(buf, r, c);
    }
}
fn point_in([l, t, r, b]: [f32; 4], (x, y): Pt) -> Option<Pt> {
    ((l..r).contains(&x) && (t..b).contains(&y)).then(|| ((x - l) / (r - l), (y - t) / (b - t)))
}
fn hit_face(
    c: Ctrl,
    pts: [Pick; 3],
    at: Pt,
    cam: crate::input::OrbitCamera,
) -> Option<(f32, Pick)> {
    let tri = pts.map(|p| Vertex::new(c, p, cam));
    let uvw = weights(tri.map(|v| v.at), at)?;
    let (x, y) = pts.into_iter().zip(uvw).fold((0., 0.), |(x, y), (p, w)| {
        (x + p.0 as f32 * w, y + p.1 as f32 * w)
    });
    Some((
        inv_depth(tri, uvw),
        Pick(x.round() as usize, y.round() as usize),
    ))
}

fn pick_mesh(c: Ctrl, at: Pt, cam: crate::input::OrbitCamera) -> Option<Pick> {
    faces()
        .flat_map(|q| {
            let [a, b, d, e] = face(q);
            [
                hit_face(c, [a, b, e], at, cam),
                hit_face(c, [b, d, e], at, cam),
            ]
        })
        .flatten()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| p)
}

pub(crate) fn pick(r: Rect, x: u16, y: u16, st: &SceneState) -> Option<Pick> {
    let a = area(r)?;
    if st.ascii
        || st.reduced_color
        || !kitty::runtime_caps().enabled()
        || !a.contains((x, y).into())
    {
        return None;
    }
    let p = (
        (f32::from(x - a.x) + 0.5) / f32::from(a.width),
        (f32::from(y - a.y) + 0.5) / f32::from(a.height),
    );
    let c = st.tracking.map(|s| s.canyon_relief).unwrap_or_default();
    if let Some((u, _)) = point_in(SECTION, p) {
        return Some(c.track((u * (c.len() - 1) as f32).round() as usize));
    }
    if c.plan {
        point_in(MAP, p).map(|(u, v)| {
            Pick(
                (u * (W - 1) as f32).round() as usize,
                (v * (H - 1) as f32).round() as usize,
            )
        })
    } else {
        pick_mesh(c, p, st.camera)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_real_relief_domains_have_signed_vertical_samples() {
        assert_eq!(&grid_bytes()[..8], b"ET01\x90\x00\x70\x00");
        assert_eq!(grid_bytes().len(), 8 + W * H * 4);
        for r in 0..2 {
            assert!((0..W).any(|x| (0..H).any(|y| elevation(r, Pick(x, y)) < -1000.)));
        }
        assert!(elevation(0, Pick(W - 1, H - 1)) > 0.);
    }
    #[test]
    fn axis_change_keeps_the_same_cell_and_changes_future_steps() {
        let mut c = Ctrl::default();
        assert_eq!(c.track(c.index()), c.point);
        let original = c.point;
        c.action(WidgetOp::Verb);
        assert_eq!(c.point, original);
        assert_eq!(c.track(c.index()), c.point);
        c.action(WidgetOp::Item(1));
        assert_eq!(c.point, Pick(original.0 + 1, original.1));
        c.action(WidgetOp::Zoom(-1));
        assert_eq!(c.point, Pick(original.0 + 1, original.1 - 1));
    }
}
