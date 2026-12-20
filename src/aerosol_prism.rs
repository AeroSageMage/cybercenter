//! NASA AERONET V3 direct-sun point observations, not a surface exposure product.
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, Box3D, OrthoCam25, lerp_rgb as mix},
    },
    input::OrbitCamera,
    keymap::WidgetOp,
    scenes::SceneState,
    theme::{self, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use std::{cell::Cell, sync::OnceLock};

pub(crate) const URL: &str = "https://aeronet.gsfc.nasa.gov/print_web_data_help_v3.html";
const TAG: u16 = 1005;
const BANDS: [u16; 5] = [440, 500, 675, 870, 1020];
type Ink = [u8; 3];
type Pt = (f32, f32);
type World = (f32, f32, f32);
const CSV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/direct-sun.csv.zlib"));
const BEGIN: u32 = 10 * 3600;
const END: u32 = 24 * 3600;

struct Site {
    key: &'static str,
    label: &'static str,
    tab: &'static str,
    day: &'static str,
    context: &'static str,
    reference: &'static str,
}
const SITES: [Site; 3] = [
    Site {
        key: "GSFC",
        label: "GODDARD / MARYLAND",
        tab: "GSFC",
        day: "2023-06-06",
        context: "CANADIAN SMOKE EPISODE",
        reference: "14:31:43",
    },
    Site {
        key: "Wallops",
        label: "WALLOPS / VIRGINIA",
        tab: "WAL",
        day: "2023-06-06",
        context: "CANADIAN SMOKE EPISODE",
        reference: "17:46:16",
    },
    Site {
        key: "Cape_San_Juan",
        label: "CAPE SAN JUAN / PR",
        tab: "CSJ",
        day: "2020-06-22",
        context: "SAHARAN DUST EPISODE",
        reference: "13:15:06",
    },
];

#[derive(Clone, Copy)]
struct Sample {
    second: u32,
    aod: [Option<f32>; 5],
    alpha: Option<f32>,
}
impl Sample {
    fn utc(self) -> String {
        utc(self.second)
    }

    fn value(self, i: usize, ratio: bool) -> Option<f32> {
        let x = self.aod[i]?;
        if !ratio {
            return Some(x);
        }
        let reference = self.aod[1].filter(|a| *a > 0.)?;
        Some(x / reference)
    }
}
fn seconds(s: &str) -> u32 {
    s.split(':')
        .fold(0, |t, n| t * 60 + n.parse::<u32>().unwrap())
}
fn samples(site: usize) -> &'static [Sample] {
    static ARCHIVE: OnceLock<[Vec<Sample>; 3]> = OnceLock::new();
    &ARCHIVE.get_or_init(|| {
        let mut data = std::array::from_fn(|_| Vec::new());
        let csv = crate::asset_codec::inflate_zlib_str(CSV);
        for row in csv.lines().skip(1) {
            let mut fields = row.split(',');
            let c: [&str; 8] = std::array::from_fn(|_| fields.next().unwrap());
            assert!(fields.next().is_none());
            let i = SITES.iter().position(|s| s.key == c[0]).unwrap();
            let option = |j: usize| (!c[j].is_empty()).then(|| c[j].parse::<f32>().unwrap());
            data[i].push(Sample {
                second: seconds(c[1]),
                aod: std::array::from_fn(|j| option(j + 2)),
                alpha: option(7),
            });
        }
        drop(csv);
        data
    })[site]
}
fn reference(site: usize) -> usize {
    let second = seconds(SITES[site].reference);
    samples(site)
        .iter()
        .position(|s| s.second == second)
        .unwrap()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pick {
    Site(usize),
    Report(usize),
    Band(usize),
    Gap(u32),
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ctrl {
    site: usize,
    index: usize,
    band: usize,
    ratio: bool,
    tour: Option<u64>,
    gap: Option<u32>,
}
impl Default for Ctrl {
    fn default() -> Self {
        Self {
            site: 0,
            index: reference(0),
            band: 1,
            ratio: false,
            tour: None,
            gap: None,
        }
    }
}
impl Ctrl {
    pub(crate) fn is_3d(self) -> bool {
        true
    }
    fn step(self, d: i8) -> usize {
        self.gap.map_or_else(
            || self.index.saturating_add_signed(d.into()),
            |s| {
                let p = samples(self.site).partition_point(|r| r.second < s);
                if d < 0 { p.saturating_sub(1) } else { p }
            },
        )
    }

    fn report(self) -> Option<Sample> {
        self.gap.is_none().then(|| samples(self.site)[self.index])
    }
    fn peer(self) -> (usize, Sample) {
        let i = if self.site == 2 { 0 } else { 2 };
        (i, samples(i)[reference(i)])
    }
    fn resolved(self, tick: u64) -> Self {
        self.tour.map_or(self, |anchor| Self {
            index: (self.index
                + ((tick.saturating_sub(anchor) / 12) % samples(self.site).len() as u64) as usize)
                % samples(self.site).len(),
            ..self
        })
    }
    pub fn set(&mut self, pick: Pick, tick: u64) {
        *self = self.resolved(tick);
        self.tour = None;
        match pick {
            Pick::Site(i) => {
                self.site = i.min(SITES.len() - 1);
                self.index = reference(self.site);
                self.gap = None;
            }
            Pick::Report(i) => {
                self.index = i.min(samples(self.site).len() - 1);
                self.gap = None;
            }
            Pick::Band(i) => self.band = i.min(BANDS.len() - 1),
            Pick::Gap(s) => self.gap = Some(s),
        }
    }
    pub fn action(&mut self, op: WidgetOp, tick: u64) {
        let c = self.resolved(tick);
        match op {
            WidgetOp::Tab(d) => {
                self.set(Pick::Site((c.site as i8 + d).rem_euclid(3) as usize), tick)
            }
            WidgetOp::Item(d) => self.set(Pick::Report(c.step(d)), tick),
            WidgetOp::Zoom(d) => self.set(Pick::Band(c.band.saturating_add_signed(d.into())), tick),
            WidgetOp::View => self.ratio = !self.ratio,
            WidgetOp::Verb => self.set(Pick::Report(reference(c.site)), tick),
            WidgetOp::Tour => {
                *self = c;
                if let Some(s) = self.gap.take() {
                    self.index = nearest(self.site, s).0;
                }
                self.tour = self.tour.is_none().then_some(tick);
            }
            _ => {}
        }
    }
    fn scale(self) -> f32 {
        if self.ratio { 1.5 } else { 3. }
    }
}

#[derive(Clone, Copy)]
struct Pane(f32, f32, f32, f32);
impl Pane {
    fn pt(self, u: f32, v: f32) -> Pt {
        (
            self.0 + u * (self.2 - self.0),
            self.1 + v * (self.3 - self.1),
        )
    }
    fn hit(self, (x, y): Pt) -> Option<Pt> {
        ((self.0..self.2).contains(&x) && (self.1..self.3).contains(&y)).then_some((
            (x - self.0) / (self.2 - self.0),
            (y - self.1) / (self.3 - self.1),
        ))
    }
}
const BANK: Pane = Pane(0.035, 0.076, 0.667, 0.551);
const BANDS_ROW: Pane = Pane(0.220, 0.555, 0.670, 0.616);
const TRACE: Pane = Pane(0.080, 0.714, 0.658, 0.898);
const TABS: Pane = Pane(0.703, 0.048, 0.984, 0.140);
const RAIL: Pane = Pane(0.698, 0.159, 0.986, 0.954);

fn pixels(f: &PixelFb, p: Pt) -> Pt {
    (p.0 * f.w as f32, p.1 * f.h as f32)
}
fn line(f: &mut PixelFb, a: Pt, b: Pt, col: Ink, gain: f32) {
    f.line_aa(pixels(f, a), pixels(f, b), col, 0.77, 2.65, gain, false);
}
fn fill(f: &mut PixelFb, p: Pane, col: Ink, gain: f32) {
    let (x, y) = pixels(f, p.pt(0., 0.));
    let (r, b) = pixels(f, p.pt(1., 1.));
    let (x, y, r, b) = (
        x.round() as usize,
        y.round() as usize,
        r.round() as usize,
        b.round() as usize,
    );
    f.fill_rect_over(x, y, r - x, b - y, col, gain);
}
fn ring(f: &mut PixelFb, p: Pt, r: f32, col: Ink, a: f32) {
    let (x, y) = pixels(f, p);
    f.ring_aa(x, y, r, col, 0.95, 2.65, a, false);
}
fn canvas(r: Rect) -> Option<Rect> {
    (r.width >= 88 && r.height >= 25).then(|| Rect::new(r.x, r.y + 3, r.width, r.height - 4))
}
fn label(buf: &mut Buffer, r: Rect, (x, y): Pt, s: &str, style: Style) {
    let dx = (x * f32::from(r.width)) as u16;
    let dy = (y * f32::from(r.height)) as u16;
    write(
        buf,
        Rect::new(r.x + dx, r.y + dy, r.width - dx, 1),
        s,
        style,
    )
}

fn sub(p: Pane, x: f32, w: f32) -> Pane {
    let (a, b) = p.pt(x, 0.);
    let (c, d) = p.pt(x + w, 1.);
    Pane(a, b, c, d)
}
fn xpos(s: u32) -> f32 {
    (s.saturating_sub(BEGIN) as f32 / (END - BEGIN) as f32).clamp(0., 1.)
}
fn nearest(site: usize, s: u32) -> (usize, u32) {
    let data = samples(site);
    let i = data.partition_point(|r| r.second < s);
    [i.saturating_sub(1), i.min(data.len() - 1)]
        .map(|j| (j, data[j].second.abs_diff(s)))
        .into_iter()
        .min_by_key(|x| x.1)
        .unwrap()
}
fn utc(s: u32) -> String {
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

#[derive(Clone, Copy)]
struct Inks {
    bg: Ink,
    panel: Ink,
    slab: Ink,
    grid: Ink,
    edge: Ink,
    glass: Ink,
    sun: Ink,
    bands: [Ink; 5],
    peer: Ink,
    lock: Ink,
}

impl Inks {
    fn from_pal(p: crate::palette::Palette) -> Self {
        let bg = color_rgb(p.night_bg);
        let edge = color_rgb(p.edge);
        let primary = color_rgb(p.primary);
        let secondary = color_rgb(p.secondary);
        let text = color_rgb(p.text);
        let peer = color_rgb(p.warn);
        let lock = color_rgb(p.reticle);
        // Separate luminances also distinguish the channels on monochrome palettes.
        let bands = [
            color_rgb(p.kernel),
            primary,
            secondary,
            color_rgb(p.alert),
            lock,
        ];
        Self {
            bg,
            edge,
            peer,
            lock,
            panel: mix(bg, edge, 0.18),
            slab: mix(bg, secondary, 0.17),
            grid: mix(edge, secondary, 0.56),
            glass: mix(secondary, text, 0.38),
            sun: mix(text, peer, 0.38),
            bands: std::array::from_fn(|i| mix(bands[i], bg, [0.23, 0., 0.11, 0.18, 0.32][i])),
        }
    }
}

const FLOOR: Box3D = Box3D::new(-6., 6., -0.18, 0., -1.55, 1.55);
const HEIGHT: f32 = 3.15;

fn angles(cam: OrbitCamera) -> (f32, f32) {
    let yaw = ((cam.yaw_off - 0.22).clamp(-0.88, 0.88) * 120.).round();
    let pitch = ((cam.pitch_off + 0.34).clamp(0.11, 0.82) * 120.).round();
    (yaw, pitch)
}
fn cam_key(cam: OrbitCamera) -> u64 {
    let (yaw, pitch) = angles(cam);
    ((yaw + 120.) as u64) << 16 | pitch as u64
}

// Normalize the projected volume once, so both pixel tiers and hit testing
// use the same perspective even when the terminal's cell aspect changes.
struct Bench {
    eye: OrthoCam25,
    bounds: Pane,
}
impl Bench {
    fn new(cam: OrbitCamera) -> Self {
        let (yaw, pitch) = angles(cam);
        let eye = OrthoCam25::new(yaw / 120., pitch / 120., 0., 0., 1., 32.);
        let mut bounds = Pane(f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for corner in (Box3D {
            y1: HEIGHT,
            ..FLOOR
        })
        .corners()
        {
            let ((x, y), _, _) = eye.project(corner);
            bounds.0 = bounds.0.min(x);
            bounds.1 = bounds.1.min(y);
            bounds.2 = bounds.2.max(x);
            bounds.3 = bounds.3.max(y);
        }
        Self { eye, bounds }
    }
    fn pt(&self, p: World) -> Pt {
        let ((x, y), _, _) = self.eye.project(p);
        let Pane(l, t, r, b) = self.bounds;
        BANK.pt((x - l) / (r - l), (y - t) / (b - t))
    }
    fn depth(&self, p: World) -> f32 {
        self.eye.project(p).1
    }
    fn grid(&self, f: &mut PixelFb, k: Inks) {
        let [a, b, c, d, e, g, h, j] = FLOOR.corners();
        self.facets(
            f,
            [
                ([a, b, g, e], k.edge, 0.62),
                ([d, c, h, j], k.grid, 0.52),
                ([a, d, j, e], k.edge, 0.74),
                ([b, c, h, g], k.edge, 0.74),
            ],
        );
        f.fill_quad_over([e, g, h, j].map(|v| pixels(f, self.pt(v))), k.slab, 0.96);
        for i in -12..=12 {
            let x = i as f32 * 0.5;
            line(
                f,
                self.pt((x, 0., FLOOR.z0)),
                self.pt((x, 0., FLOOR.z1)),
                k.grid,
                if i % 2 == 0 { 0.40 } else { 0.18 },
            );
        }
        for i in -3..=3 {
            let z = i as f32 * FLOOR.z1 / 3.;
            line(
                f,
                self.pt((FLOOR.x0, 0., z)),
                self.pt((FLOOR.x1, 0., z)),
                k.grid,
                0.4,
            );
        }
    }
    // Back-to-front compositing, including the far walls visible through glass.
    fn facets<const N: usize>(&self, f: &mut PixelFb, facets: [([World; 4], Ink, f32); N]) {
        let mut faces = facets.map(|(q, ink, gain)| {
            let depth = q.iter().map(|&v| self.depth(v)).sum::<f32>();
            (depth, q.map(|v| pixels(f, self.pt(v))), ink, gain)
        });
        faces.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (_, q, ink, gain) in faces {
            f.fill_quad_over(q, ink, gain);
            stage25d::fill_scan_quad(f, q, ink, (gain * 80.) as u32);
            for i in 0..4 {
                f.line_aa(q[i], q[(i + 1) % 4], ink, 0.48, 1.3, gain + 0.19, false);
            }
        }
    }
    fn halo(&self, f: &mut PixelFb, (x, y, z): World, r: f32, ink: Ink) {
        let point = |i: usize| {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 24.).sin_cos();
            self.pt((x + r * c, y, z + r * s))
        };
        let mut prev = pixels(f, point(0));
        for i in 0..24 {
            let next = pixels(f, point(i + 1));
            f.line_aa(prev, next, ink, 0.52, 1.2, 0.66, false);
            prev = next;
        }
    }
    fn prism(&self, f: &mut PixelFb, k: Inks) {
        let end = |z| [(-4.8, 0., z), (-2.4, 0., z), (-3.6, 3., z)];
        let [a, b, c] = end(-0.72);
        let [d, e, g] = end(0.72);
        self.halo(f, (-3.6, 0., 0.), 1.32, k.glass);
        self.facets(
            f,
            [
                ([a, b, c, c], k.lock, 0.19),
                ([d, e, g, g], k.glass, 0.24),
                ([a, b, e, d], k.grid, 0.35),
                ([a, c, g, d], k.glass, 0.43),
                ([b, c, g, e], k.bands[0], 0.41),
            ],
        );
        // The schematic beam bends at both glass interfaces. Its landing
        // pads are fixed optics, independent of whether AOD was reported.
        let entry = self.pt((-4.08, 1.8, 0.));
        let source = self.pt((-5.94, 2.26, 0.));
        let (x, y) = pixels(f, source);
        f.dot_glow(x, y, k.sun, 2.3, 12., 1., true);
        f.line_aa((x, y), pixels(f, entry), k.sun, 1.45, 6., 0.96, true);
        for (i, ink) in k.bands.into_iter().enumerate() {
            let height = 1.52 + i as f32 * 0.125;
            let exit = self.pt((-2.4 - 0.4 * height, height, 0.));
            let pad = socket(i, false);
            line(f, entry, exit, ink, 0.82);
            f.line_aa(
                pixels(f, exit),
                pixels(f, self.pt(pad)),
                ink,
                0.86,
                3.5,
                0.84,
                true,
            );
            self.halo(f, pad, 0.34, ink);
        }
        for point in [entry, self.pt(g)] {
            let (x, y) = pixels(f, point);
            f.dot_glow(x, y, k.sun, 1.35, 6., 0.9, true);
        }
    }
}

fn socket(band: usize, peer: bool) -> World {
    let i = band as f32;
    (
        -1.54 + i * 1.64 + if peer { 0.62 } else { 0. },
        0.,
        0.62 - 0.31 * i,
    )
}

#[derive(Clone, Copy)]
struct Pillar {
    base: World,
    height: Option<f32>,
    ink: Ink,
}
impl Pillar {
    fn new(c: Ctrl, i: usize, peer: bool, k: Inks) -> Self {
        let sample = if peer { Some(c.peer().1) } else { c.report() };
        Self {
            base: socket(i, peer),
            height: sample
                .and_then(|s| s.value(i, c.ratio))
                .map(|v| HEIGHT * v / c.scale()),
            ink: if peer { k.peer } else { k.bands[i] },
        }
    }
    fn cap(self) -> World {
        (self.base.0, self.height.unwrap_or_default(), self.base.2)
    }
    fn draw(self, f: &mut PixelFb, bench: &Bench, k: Inks) {
        let (x, _, z) = self.base;
        let ink = self.ink;
        let Some(y) = self.height else {
            line(
                f,
                bench.pt((x - 0.2, 0., z)),
                bench.pt((x + 0.2, 0., z)),
                k.peer,
                0.65,
            );
            return;
        };
        let square = |y, r: f32| {
            [
                (x - r, y, z - r),
                (x + r, y, z - r),
                (x + r, y, z + r),
                (x - r, y, z + r),
            ]
        };
        let foot = square(0., 0.215);
        let rim = square((y - 0.095).max(0.), 0.215);
        let top = square(y, 0.152);
        let shine = mix(ink, k.sun, 0.40);
        let faces: [_; 9] = std::array::from_fn(|i| {
            let a = i % 4;
            let b = (a + 1) % 4;
            match i {
                0..4 => (
                    [foot[a], foot[b], rim[b], rim[a]],
                    ink,
                    [0.16, 0.29, 0.48, 0.24][a],
                ),
                4..8 => ([rim[a], rim[b], top[b], top[a]], shine, 0.51),
                _ => (top, shine, 0.82),
            }
        });
        bench.facets(f, faces);
        bench.halo(f, self.cap(), 0.30, ink);
    }
}
fn pillars(f: &mut PixelFb, bench: &Bench, c: Ctrl, k: Inks) {
    let mut rack: [_; 10] = std::array::from_fn(|i| Pillar::new(c, i / 2, i % 2 == 1, k));
    let active = rack[c.band * 2];
    rack.sort_unstable_by(|a, b| bench.depth(a.base).total_cmp(&bench.depth(b.base)));
    for pillar in rack {
        pillar.draw(f, bench, k);
    }
    let (x, y) = pixels(f, bench.pt(active.cap()));
    if f.h >= 160 {
        f.draw_target_reticle(
            x,
            y,
            k.lock,
            k.sun,
            (f.w as f32 * 0.014).clamp(6., 16.),
            active.height.is_some(),
        );
    } else {
        f.ring_aa(x, y, 2.2, k.lock, 0.6, 1., 1., false);
    }
}
fn backdrop(f: &mut PixelFb, bench: &Bench, k: Inks) {
    f.fill_bg(k.bg);
    stage25d::draw_chamber_frame(f, k.edge, k.glass);
    fill(f, RAIL, k.panel, 1.);
    for y in [RAIL.1, 0.468, 0.778, RAIL.3] {
        line(f, (RAIL.0, y), (RAIL.2, y), k.grid, 0.42);
        line(f, (RAIL.0, y), (RAIL.0 + 0.025, y), k.glass, 0.9);
    }
    bench.grid(f, k);
    bench.prism(f, k);
    fill(f, TRACE, k.panel, 1.);
    for hour in (10..=24).step_by(2) {
        let u = xpos(hour * 3600);
        line(f, TRACE.pt(u, 0.), TRACE.pt(u, 1.), k.grid, 0.28);
    }
    for v in [0., 0.5, 1.] {
        line(f, TRACE.pt(0., v), TRACE.pt(1., v), k.grid, 0.39);
    }
}

fn trace(f: &mut PixelFb, c: Ctrl, k: Inks) {
    let ink = k.bands[c.band];
    let y = |v: f32| 1. - v / c.scale();
    let u = xpos(c.gap.unwrap_or(samples(c.site)[c.index].second));
    line(f, TRACE.pt(u, 0.), TRACE.pt(u, 1.), k.lock, 0.64);
    // Exactly one mark per observation. Empty fields get a tick, never a zero.
    for s in samples(c.site) {
        let x = xpos(s.second);
        if let Some(v) = s.value(c.band, c.ratio) {
            let (px, py) = pixels(f, TRACE.pt(x, y(v)));
            f.pixel_blip(
                px,
                py,
                ink,
                mix(ink, k.sun, 0.29),
                if f.w < 450 { 1 } else { 2 },
            );
        } else {
            line(f, TRACE.pt(x, 0.9), TRACE.pt(x, 1.), k.peer, 0.84);
        }
    }
    if let Some(v) = c.report().and_then(|s| s.value(c.band, c.ratio)) {
        ring(
            f,
            TRACE.pt(u, y(v)),
            (f.w as f32 * 0.007).clamp(2., 6.),
            k.lock,
            0.98,
        );
    }
}

fn draw(f: &mut PixelFb, c: Ctrl, cam: OrbitCamera) {
    let k = Inks::from_pal(theme::pal());
    let bench = Bench::new(cam);
    let key = BackdropKey {
        tag: TAG,
        w: f.w as u16,
        h: f.h as u16,
        pal_hash: holo::palette_hash(theme::pal()),
        params: cam_key(cam),
    };
    cache::get_or_render(f, key, true, |f| backdrop(f, &bench, k));
    for (i, ink) in k.bands.into_iter().enumerate() {
        let lane = sub(BANDS_ROW, i as f32 / 5., 0.188);
        let pad = bench.pt(socket(i, false));
        line(f, pad, lane.pt(0.5, 0.), ink, 0.38);
        fill(f, lane, ink, if c.band == i { 0.30 } else { 0.10 });
    }
    pillars(f, &bench, c, k);
    trace(f, c, k);
    for i in 0..3 {
        fill(
            f,
            sub(TABS, i as f32 / 3., 0.31),
            k.glass,
            if c.site == i { 0.31 } else { 0.10 },
        );
    }
}

fn reading(value: Option<f32>) -> String {
    value.map_or_else(|| "NO REPORT".into(), |v| format!("{v:.3}"))
}
fn rail(buf: &mut Buffer, a: Rect, c: Ctrl) {
    let pal = theme::pal();
    for (i, s) in SITES.iter().enumerate() {
        label(
            buf,
            a,
            TABS.pt((i as f32 + 0.2) / 3., 0.4),
            s.tab,
            if i == c.site {
                bold(pal.primary)
            } else {
                fg(pal.text)
            },
        );
    }
    let (p, peer) = c.peer();
    let site = &SITES[p];
    let active = c.report();
    let lines = [
        (0.185, SITES[c.site].context.to_owned(), bold(pal.primary)),
        (
            0.255,
            format!("AOD 500 {}", reading(active.and_then(|s| s.aod[1]))),
            fg(pal.text),
        ),
        (
            0.325,
            format!("AE 440-870 {}", reading(active.and_then(|s| s.alpha))),
            fg(pal.text),
        ),
        (
            0.395,
            format!("N={} POINT REPORTS", samples(c.site).len()),
            fg(pal.muted),
        ),
        (0.5, format!("FIXED REF / {}", site.tab), bold(pal.warn)),
        (
            0.57,
            format!("{} {} UTC", site.day, peer.utc()),
            fg(pal.text),
        ),
        (
            0.64,
            format!("AOD 500 {}", reading(peer.aod[1])),
            fg(pal.warn),
        ),
        (
            0.71,
            format!("AE 440-870 {}", reading(peer.alpha)),
            fg(pal.warn),
        ),
        (0.815, "NOT SURFACE PM".into(), fg(pal.muted)),
        (0.885, "GAPS NOT FILLED".into(), fg(pal.muted)),
    ];
    for (y, s, style) in lines {
        label(buf, a, (0.71, y), &s, style);
    }
}

fn labels(buf: &mut Buffer, a: Rect, c: Ctrl) {
    let p = theme::pal();
    let mode = if c.ratio {
        "AOD / 500 NM"
    } else {
        "COLUMN AOD"
    };
    label(
        buf,
        a,
        (0.038, 0.018),
        &format!("DIRECT SUN  /  {mode}  /  LEFT SAMPLE + RIGHT REF"),
        bold(p.secondary),
    );
    label(buf, a, (0.035, 0.577), "BAND NM", fg(p.muted));
    for (i, band) in BANDS.into_iter().enumerate() {
        let style = if i == c.band {
            bold(p.primary)
        } else {
            fg(p.text)
        };
        label(
            buf,
            a,
            BANDS_ROW.pt((i as f32 + 0.25) / 5., 0.36),
            &band.to_string(),
            style,
        );
    }
    label(
        buf,
        a,
        (TRACE.0, 0.637),
        &format!("{} NM   UTC POINTS  /  TICK = UNAVAILABLE", BANDS[c.band]),
        bold(p.secondary),
    );
    label(
        buf,
        a,
        (0.025, TRACE.1),
        &format!("{:.1}", c.scale()),
        fg(p.muted),
    );
    label(buf, a, (0.025, TRACE.3), "0.0", fg(p.muted));
    for h in (10..=24).step_by(2) {
        let x = TRACE.pt(xpos(h * 3600), 1.).0;
        label(buf, a, (x, 0.94), &format!("{h:02}"), fg(p.muted));
    }
    rail(buf, a, c);
}

fn header(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let p = theme::pal();
    theme::fill(buf, row(r, 0), p.bar);
    write(
        buf,
        row(r, 0),
        " AEROSOL PRISM / NASA AERONET V3 L2.0",
        bold(p.secondary),
    );
    let site = &SITES[c.site];
    let name = if r.width >= 59 { site.label } else { site.tab };
    let time = utc(c.gap.unwrap_or(samples(c.site)[c.index].second));
    let lock = if c.gap.is_some() {
        "GAP"
    } else if c.tour.is_some() {
        "TOUR"
    } else {
        "LOCK"
    };
    write(
        buf,
        row(r, 1),
        &format!(" {time} UTC / {} / {name} / {lock}", site.day),
        fg(p.text),
    );
    let mode = if c.ratio { "AOD/500" } else { "AOD" };
    let value = reading(c.report().and_then(|s| s.value(c.band, c.ratio)));
    let peer = reading(c.peer().1.value(c.band, c.ratio));
    write(
        buf,
        row(r, 2),
        &format!(" {} NM {mode} {value}  |  REF {peer}", BANDS[c.band]),
        bold(p.primary),
    );
}
fn compact(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let (p, peer) = c.peer();
    let r500 = reading(c.report().and_then(|s| s.aod[1]));
    let alpha = reading(c.report().and_then(|s| s.alpha));
    for (i, s) in [
        format!(" AE 440-870 {alpha} / AOD 500 {r500}"),
        format!(
            " REF {} {} {} UTC / AE {}",
            SITES[p].tab,
            SITES[p].day,
            peer.utc(),
            reading(peer.alpha)
        ),
        " Column optical depth, not surface PM. Gaps not filled.".to_owned(),
        format!(" {}", SITES[c.site].context),
    ]
    .into_iter()
    .enumerate()
    {
        write(buf, row(r, i as u16 + 3), &s, fg(theme::pal().muted));
    }
}

fn panel(buf: &mut Buffer, a: Rect, c: Ctrl, cam: OrbitCamera) {
    let sig = holo::sig_hash(&[
        u64::from(TAG),
        c.site as u64,
        c.index as u64,
        c.band as u64,
        u64::from(c.gap.unwrap_or(0)),
        u64::from(c.ratio),
        cam_key(cam),
        u64::from(holo::palette_hash(theme::pal())),
    ]);
    if kitty::render_panel_raw(a, sig, |f| draw(f, c, cam)) {
        holo::register_rect(a);
    } else {
        thread_local! {
            static FALLBACK_FB: std::cell::RefCell<PixelFb> =
                std::cell::RefCell::new(PixelFb::default());
        }
        // Sample four pixels per half cell to keep glass edges legible.
        FALLBACK_FB.with_borrow_mut(|f| {
            f.resize_no_clear(usize::from(a.width) * 2, usize::from(a.height) * 4);
            draw(f, c, cam);
            let sample = |x: usize, y: usize| {
                let sx = x * f.w / usize::from(a.width);
                let sy = y * f.h / (2 * usize::from(a.height));
                let start = (sy.min(f.h - 2) * f.w + sx.min(f.w - 2)) * 4;
                Some(std::array::from_fn(|i| {
                    let offsets = [0, 4, f.w * 4, f.w * 4 + 4];
                    (offsets
                        .iter()
                        .map(|d| u16::from(f.rgba[start + d + i]))
                        .sum::<u16>()
                        / 4) as u8
                }))
            };
            holo::braille::paint_half_blocks(
                buf,
                a,
                sample,
                color_rgb(theme::pal().night_bg),
                false,
                false,
            );
        });
    }
    labels(buf, a, c);
}

// The control-only picker receives no SceneState. Retain the last rendered
// camera for this panel on the UI thread, never a copy of the archive or frame.
thread_local! {
    static LAST_VIEW: Cell<Option<(Rect,Option<OrbitCamera>)>> = const { Cell::new(None) };
}

pub fn render_with_ctrl(buf: &mut Buffer, r: Rect, st: &SceneState, ctrl: Ctrl) {
    if r.is_empty() {
        return;
    }
    let c = ctrl.resolved(st.tick);
    header(buf, r, c);
    let area = canvas(r).filter(|_| !st.ascii && !st.reduced_color);
    LAST_VIEW.set(Some((r, area.map(|_| st.camera))));
    if let Some(a) = area {
        panel(buf, a, c, st.camera);
    } else {
        compact(buf, r, c);
    }
    if r.height >= 8 {
        let help = if area.is_some() {
            " A/D Site  W/S Report  +/- Band  F Example  V Ratio  T Tour/Lock  Drag 3D"
        } else {
            " A/D Site  W/S Report  +/- Band  F Example  V Ratio  T Tour/Lock"
        };
        write(buf, row(r, r.height - 1), help, fg(theme::pal().muted));
    }
}
pub fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let ctrl = st.tracking.map(|t| t.aerosol_prism).unwrap_or_default();
    render_with_ctrl(buf, r, st, ctrl);
}
fn pick_normal(c: Ctrl, point: Pt) -> Option<Pick> {
    if let Some((x, _)) = TABS.hit(point) {
        return Some(Pick::Site((x * 3.) as usize));
    }
    if let Some((x, _)) = BANDS_ROW.hit(point) {
        return Some(Pick::Band((x * 5.) as usize));
    }
    TRACE.hit(point).map(|(u, _)| {
        let s = BEGIN + (u * (END - BEGIN) as f32).round() as u32;
        let (idx, dist) = nearest(c.site, s);
        if dist <= 360 {
            Pick::Report(idx)
        } else {
            Pick::Gap(s)
        }
    })
}

fn pillar_pick(c: Ctrl, point: Pt, cam: OrbitCamera) -> Option<Pick> {
    BANK.hit(point)?;
    let bench = Bench::new(cam);
    let k = Inks::from_pal(theme::pal());
    (0..10)
        .map(|i| {
            let pillar = Pillar::new(c, i / 2, i % 2 == 1, k);
            let (x, y) = bench.pt(pillar.base);
            let (u, v) = bench.pt(pillar.cap());
            let t = ((point.1 - y) / (v - y).min(-0.0001)).clamp(0., 1.);
            let distance = (point.0 - x - t * (u - x)).hypot((point.1 - y - t * (v - y)) * 0.55);
            (i / 2, distance)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|(_, d)| *d < 0.024)
        .map(|(i, _)| Pick::Band(i))
}

fn pick_at(r: Rect, x: u16, y: u16, c: Ctrl, cam: OrbitCamera) -> Option<Pick> {
    let a = canvas(r).filter(|a| a.contains((x, y).into()))?;
    let point = (
        (f32::from(x - a.x) + 0.5) / f32::from(a.width),
        (f32::from(y - a.y) + 0.5) / f32::from(a.height),
    );
    pick_normal(c, point).or_else(|| pillar_pick(c, point, cam))
}
#[cfg(test)]
pub fn pick_with_ctrl(r: Rect, col: u16, row_y: u16, ctrl: Ctrl, tick: u64) -> Option<Pick> {
    let cam = match LAST_VIEW.get() {
        Some((area, cam)) if area == r => cam?,
        _ => OrbitCamera::default(),
    };
    pick_at(r, col, row_y, ctrl.resolved(tick), cam)
}
pub fn pick(r: Rect, col: u16, row_y: u16, st: &SceneState) -> Option<Pick> {
    if st.ascii || st.reduced_color {
        return None;
    }
    let ctrl = st
        .tracking
        .map(|t| t.aerosol_prism)
        .unwrap_or_default()
        .resolved(st.tick);
    pick_at(r, col, row_y, ctrl, st.camera)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{palette::ThemeId, tracking::Tracking};
    use std::collections::{BTreeMap, HashSet};
    #[test]
    fn three_archived_days_and_exact_reference_contrast() {
        for (i, n) in [71, 105, 77].into_iter().enumerate() {
            assert_eq!(samples(i).len(), n);
            assert!(samples(i).windows(2).all(|p| p[0].second < p[1].second));
        }
        let c = Ctrl::default();
        let a = c.report().unwrap();
        let (_, b) = c.peer();
        assert_eq!(a.utc(), "14:31:43");
        assert_eq!(b.utc(), "13:15:06");
        assert_eq!(a.aod[1], Some(1.800_01));
        assert_eq!(b.aod[1], Some(1.818018));
        assert_eq!(a.alpha, Some(1.726318));
        assert_eq!(b.alpha, Some(0.080074));
        assert!(a.value(4, true).unwrap() < 0.26 && b.value(4, true).unwrap() > 0.90);
    }
    #[test]
    fn spectral_gaps_keep_available_bands_and_prevent_ratios() {
        let a = samples(0)[0];
        assert_eq!(a.utc(), "10:36:41");
        assert_eq!(a.aod[1], None);
        assert!(a.value(4, false).is_some());
        assert_eq!(a.value(4, true), None);
    }
    #[test]
    fn clicks_lock_and_no_report_gaps_are_not_nearest_faraway() {
        let mut c = Ctrl::default();
        c.action(WidgetOp::Tour, 2);
        let a = c.resolved(38);
        assert_ne!(a.index, c.index);
        c.set(Pick::Band(4), 38);
        assert_eq!(c.index, a.index);
        assert_eq!(c.resolved(900).index, a.index);
        let gap = pick_normal(c, TRACE.pt(0., 0.5)).unwrap();
        assert_eq!(gap, Pick::Gap(BEGIN));
        c.set(gap, 100);
        assert!(c.report().is_none());
        c.action(WidgetOp::Item(1), 100);
        assert_eq!(c.report().unwrap().utc(), "10:36:41");
        c.action(WidgetOp::Verb, 100);
        assert_eq!(c.report().unwrap().utc(), SITES[0].reference);
    }

    fn receipt(buf: &Buffer) -> String {
        buf.content.iter().map(|c| c.symbol()).collect()
    }
    fn check_receipt(buf: &Buffer) {
        let text = receipt(buf);
        for field in [
            "14:31:43 UTC",
            "500 NM AOD 1.800",
            "REF 1.818",
            "AE 440-870 1.726",
        ] {
            assert!(text.contains(field), "missing {field}");
        }
    }
    #[test]
    fn every_theme_draws_distinct_kitty_and_halfblock_chambers() {
        let map = BTreeMap::new();
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let r = Rect::new(3, 2, 88, 25);
        let mut gpu = HashSet::new();
        let mut fallback = HashSet::new();
        for theme in ThemeId::ALL {
            theme::with_palette(theme.palette(), || {
                let k = Inks::from_pal(theme::pal());
                assert_eq!(HashSet::from(k.bands).len(), 5);
                let mut buf = Buffer::empty(r);
                holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
                render(&mut buf, r, &st);
                check_receipt(&buf);
                let colors: Vec<_> = buf
                    .content
                    .iter()
                    .filter(|c| c.symbol() == "▀")
                    .map(|c| (c.fg, c.bg))
                    .collect();
                assert!(colors.len() > 500);
                assert!(colors.iter().any(|(top, bot)| top != bot));
                assert!(fallback.insert(colors));

                let caps = kitty::GpuCaps {
                    mode: kitty::GpuMode::KittyDirect,
                    cell_w: 6,
                    cell_h: 12,
                };
                holo::begin_frame(caps, false, false, false);
                let mut buf = Buffer::empty(r);
                render(&mut buf, r, &st);
                check_receipt(&buf);
                assert!(!receipt(&buf).contains('▀'));
                let mut bytes = Vec::new();
                kitty::flush_pending(&mut bytes).unwrap();
                assert!(bytes.len() > 1000);
                assert!(gpu.insert(bytes));
            });
        }
        holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
    }
    #[test]
    fn monochrome_preserves_distinct_bands() {
        let mut p = theme::pal();
        let bright = ratatui::style::Color::White;
        p.night_bg = ratatui::style::Color::Rgb(0, 0, 0);
        p.primary = bright;
        p.secondary = bright;
        p.kernel = bright;
        p.alert = bright;
        p.reticle = bright;
        assert_eq!(HashSet::from(Inks::from_pal(p).bands).len(), 5);
    }
    #[test]
    fn compact_and_plain_receipts_are_safe() {
        let map = BTreeMap::new();
        let track = Tracking::default();
        let mut st = SceneState::demo_for_test(&map, &track);
        assert!(URL.contains("aeronet.gsfc.nasa.gov"));
        for (w, h, ascii, reduced) in [
            (0, 0, false, false),
            (10, 5, false, false),
            (56, 8, false, false),
            (120, 32, true, false),
            (120, 32, false, true),
        ] {
            st.ascii = ascii;
            st.reduced_color = reduced;
            let r = Rect::new(2, 1, w, h);
            let mut buf = Buffer::empty(r);
            render(&mut buf, r, &st);
            assert!(receipt(&buf).is_ascii());
            assert_eq!(pick(r, 35, 10, &st), None);
            assert_eq!(pick_with_ctrl(r, 35, 10, Ctrl::default(), st.tick), None);
            if w >= 56 {
                check_receipt(&buf);
            }
        }
    }
    #[test]
    fn orbit_moves_glass_and_picks_but_keeps_utc_fixed() {
        holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
        let map = BTreeMap::new();
        let track = Tracking::default();
        let mut st = SceneState::demo_for_test(&map, &track);
        let ctrl = Ctrl::default();
        assert!(ctrl.is_3d());
        let r = Rect::new(3, 2, 144, 42);
        let a = canvas(r).unwrap();
        let cell = |(x, y): Pt| {
            (
                a.x + (x * f32::from(a.width)) as u16,
                a.y + (y * f32::from(a.height)) as u16,
            )
        };
        let mut before = Buffer::empty(r);
        render(&mut before, r, &st);
        st.camera.yaw_off = 0.82;
        st.camera.pitch_off = 0.24;
        let mut after = Buffer::empty(r);
        render_with_ctrl(&mut after, r, &st, ctrl);
        let changed = before
            .content
            .iter()
            .zip(&after.content)
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 100);
        let trace_start = (usize::from(r.height) * 3 / 4) * usize::from(r.width);
        assert_eq!(before.content[trace_start..], after.content[trace_start..]);
        let bench = Bench::new(st.camera);
        for i in 0..5 {
            for peer in [true, false] {
                let pillar = Pillar::new(ctrl, i, peer, Inks::from_pal(theme::pal()));
                let (x, h, z) = pillar.cap();
                let (col, row) = cell(bench.pt((x, h * 0.5, z)));
                assert_eq!(pick(r, col, row, &st), Some(Pick::Band(i)));
                assert_eq!(
                    pick_with_ctrl(r, col, row, ctrl, st.tick),
                    Some(Pick::Band(i))
                );
            }
        }
        let (x, y) = cell(TABS.pt(0.84, 0.5));
        assert_eq!(pick(r, x, y, &st), Some(Pick::Site(2)));
        let (x, y) = cell(TRACE.pt(xpos(seconds("21:00:00")), 0.5));
        assert!(matches!(pick(r, x, y, &st), Some(Pick::Gap(_))));
    }
    #[test]
    fn raw_trace_leaves_unobserved_times_blank() {
        let c = Ctrl::default();
        let mut f = PixelFb::default();
        f.resize_clear(960, 420);
        trace(&mut f, c, Inks::from_pal(theme::pal()));
        let marked = |s| {
            let x = (TRACE.pt(xpos(seconds(s)), 0.).0 * f.w as f32).round() as usize;
            f.rgba
                .chunks_exact(f.w * 4)
                .any(|row| row[4 * x..4 * x + 3] != [0; 3])
        };
        assert!(marked("10:36:41"));
        assert!(marked("15:26:43"));
        assert!(!marked("14:56:43"));
        assert!(!marked("21:00:00"));
    }
    #[test]
    fn controls_preserve_same_sample_ratios_and_reference() {
        let mut c = Ctrl::default();
        c.action(WidgetOp::Tab(-1), 0);
        assert_eq!(c.site, 2);
        c.action(WidgetOp::Zoom(2), 0);
        c.action(WidgetOp::View, 0);
        assert_eq!(c.band, 3);
        assert!(c.ratio);
        let peer = c.peer().1;
        c.action(WidgetOp::Item(-1), 1);
        assert_eq!(c.peer().1.second, peer.second);
        let sample = c.report().unwrap();
        assert_eq!(
            sample.value(c.band, c.ratio),
            Some(sample.aod[3].unwrap() / sample.aod[1].unwrap())
        );
        assert_eq!(
            pick_normal(c, TRACE.pt(xpos(sample.second), 0.5)),
            Some(Pick::Report(c.index))
        );
    }
}
