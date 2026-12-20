//! Explore observed Texas and California grid generation during April 2024.
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, lerp_rgb as mix},
    },
    input::OrbitCamera,
    keymap::WidgetOp,
    scenes::SceneState,
    theme::{self, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use std::{cell::RefCell, sync::OnceLock};

pub(crate) const URL: &str = "https://www.eia.gov/electricity/930-content/about.html";
const TAG: u16 = 1006;
const REPORTED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/reported.csv.zlib"));
const HOURS: usize = 24;
const FUELS: usize = 8;

struct Region {
    ba: &'static str,
    name: &'static str,
    time_zone: &'static str,
    reference: usize,
    window: (usize, usize),
}
const REGIONS: [Region; 2] = [
    Region {
        ba: "ERCO",
        name: "ERCOT / TEXAS",
        time_zone: "CDT",
        reference: 13,
        window: (12, 16),
    },
    Region {
        ba: "CISO",
        name: "CAISO / CALIFORNIA",
        time_zone: "PDT",
        reference: 12,
        window: (10, 13),
    },
];

type Ink = [u8; 3];
type Pt = (f32, f32);
const NAMES: [&str; FUELS] = [
    "Solar",
    "Natural gas",
    "Wind",
    "Coal",
    "Nuclear",
    "Hydro/pumped",
    "Other",
    "Petroleum",
];
const SHORT: [&str; FUELS] = ["SOL", "GAS", "WND", "COL", "NUC", "HYD", "OTH", "PET"];
#[derive(Clone, Copy)]
struct Inks {
    night: Ink,
    pane: Ink,
    grid: Ink,
    datum: Ink,
    event: Ink,
    comparison: Ink,
    well: Ink,
    corona: Ink,
    target: Ink,
    glint: Ink,
}

impl Inks {
    fn from_pal(p: crate::palette::Palette) -> Self {
        let night = color_rgb(p.night_bg);
        let edge = color_rgb(p.edge);
        let primary = color_rgb(p.primary);
        let secondary = color_rgb(p.secondary);
        let text = color_rgb(p.text);
        Self {
            night,
            pane: mix(night, edge, 0.24),
            grid: mix(edge, secondary, 0.36),
            datum: secondary,
            event: primary,
            comparison: mix(color_rgb(p.kernel), color_rgb(p.muted), 0.38),
            well: color_rgb(p.alert),
            corona: color_rgb(p.warn),
            target: color_rgb(p.reticle),
            glint: mix(text, primary, 0.2),
        }
    }

    fn reading(self, day: usize, mw: i32) -> Ink {
        match (day, mw < 0) {
            (0, true) => self.well,
            (_, true) => mix(self.well, self.comparison, 0.42),
            (0, false) => self.event,
            _ => self.comparison,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Report {
    utc: [u8; 17],
    fuel: [Option<i32>; FUELS],
    demand: Option<i32>,
    net: Option<i32>,
    interchange: Option<i32>,
    unknown: Option<i32>,
}

impl Report {
    fn utc(&self) -> &str {
        std::str::from_utf8(&self.utc).expect("UTF-8 fixture timestamp")
    }
}

fn records() -> &'static [[[Report; HOURS]; 2]; 2] {
    static ARCHIVE: OnceLock<[[[Report; HOURS]; 2]; 2]> = OnceLock::new();
    ARCHIVE.get_or_init(|| {
        let mut grid = [[[None; HOURS]; 2]; 2];
        let csv = crate::asset_codec::inflate_zlib_str(REPORTED);
        for line in csv.lines().skip(1) {
            let c: [&str; 16] = line.split(',').collect::<Vec<_>>().try_into().unwrap();
            let r = REGIONS.iter().position(|r| r.ba == c[0]).unwrap();
            let d = match c[1] {
                "2024-04-08" => 0,
                "2024-04-01" => 1,
                _ => unreachable!("invalid date"),
            };
            let h = c[2].parse::<usize>().unwrap() - 1;
            let read = |v: &str| (!v.is_empty()).then(|| v.parse::<i32>().unwrap());
            assert!(
                grid[r][d][h]
                    .replace(Report {
                        utc: c[3].as_bytes().try_into().expect("UTC end timestamp"),
                        fuel: std::array::from_fn(|j| read(c[j + 4])),
                        demand: read(c[12]),
                        net: read(c[13]),
                        interchange: read(c[14]),
                        unknown: read(c[15]),
                    })
                    .is_none(),
                "duplicate fixture row"
            );
        }
        drop(csv);
        grid.map(|region| region.map(|day| day.map(|r| r.expect("missing fixture row"))))
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pick {
    Region(usize),
    Hour(usize),
    Fuel(usize),
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ctrl {
    region: usize,
    hour: usize,
    fuel: usize,
    delta: bool,
    tour: Option<u64>,
}
impl Default for Ctrl {
    fn default() -> Self {
        Self {
            region: 0,
            hour: REGIONS[0].reference,
            fuel: 0,
            delta: false,
            tour: None,
        }
    }
}
impl Ctrl {
    pub(crate) fn is_3d(self) -> bool {
        true
    }
    fn readings(self, hour: usize, fuel: usize) -> [Option<i32>; 2] {
        if self.delta {
            [self.diff(hour, fuel), None]
        } else {
            self.pair(hour, fuel)
        }
    }
    fn region(self) -> &'static Region {
        &REGIONS[self.region]
    }
    fn day(self, date: usize, hour: usize) -> &'static Report {
        &records()[self.region][date][hour]
    }
    fn pair(self, h: usize, j: usize) -> [Option<i32>; 2] {
        [self.day(0, h).fuel[j], self.day(1, h).fuel[j]]
    }
    fn diff(self, h: usize, j: usize) -> Option<i32> {
        let [a, b] = self.pair(h, j);
        Some(a? - b?)
    }
    fn resolved(self, tick: u64) -> Self {
        self.tour.map_or(self, |t| Self {
            hour: (self.hour + ((tick.saturating_sub(t) / 12) % HOURS as u64) as usize) % HOURS,
            ..self
        })
    }
    pub(crate) fn set(&mut self, pick: Pick, tick: u64) {
        *self = self.resolved(tick);
        self.tour = None;
        match pick {
            Pick::Region(i) => {
                self.region = i.min(REGIONS.len() - 1);
                self.hour = self.region().reference;
            }
            Pick::Hour(i) => self.hour = i.min(HOURS - 1),
            Pick::Fuel(j) => self.fuel = j.min(FUELS - 1),
        }
    }
    pub(crate) fn action(&mut self, op: WidgetOp, tick: u64) {
        let c = self.resolved(tick);
        match op {
            WidgetOp::Tab(d) => self.set(
                Pick::Region((c.region as i8 + d).rem_euclid(REGIONS.len() as i8) as usize),
                tick,
            ),
            WidgetOp::Item(d) => self.set(Pick::Hour(c.hour.saturating_add_signed(d.into())), tick),
            WidgetOp::Zoom(d) => self.set(Pick::Fuel(c.fuel.saturating_add_signed(d.into())), tick),
            WidgetOp::View => self.delta = !self.delta,
            WidgetOp::Verb => self.set(Pick::Hour(c.region().reference), tick),
            WidgetOp::Tour => {
                *self = c;
                self.tour = self.tour.is_none().then_some(tick);
            }
            _ => {}
        }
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
const BANK: Pane = Pane(0.083, 0.142, 0.700, 0.515);
const SLOTS: Pane = Pane(BANK.0, BANK.3, BANK.2, 0.603);
const TIMELINE: Pane = Pane(0.100, 0.700, 0.700, 0.896);
const RAIL: Pane = Pane(0.724, 0.160, 0.976, 0.946);
const TABS: Pane = Pane(0.724, 0.066, 0.976, 0.136);

fn pixels(f: &PixelFb, p: Pt) -> Pt {
    (p.0 * f.w as f32, p.1 * f.h as f32)
}
fn line(f: &mut PixelFb, a: Pt, b: Pt, col: Ink, gain: f32) {
    let width = (f.h as f32 / 340.).clamp(0.36, 0.95);
    f.line_aa(
        pixels(f, a),
        pixels(f, b),
        col,
        width,
        width * 2.6,
        gain,
        false,
    );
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
fn poly(f: &mut PixelFb, q: [Pt; 4], col: Ink, gain: f32) {
    f.fill_quad_over(q.map(|p| pixels(f, p)), col, gain);
}
fn rim(f: &mut PixelFb, q: [Pt; 4], col: Ink, gain: f32) {
    for i in 0..4 {
        line(f, q[i], q[(i + 1) % 4], col, gain);
    }
}
fn at(i: usize, count: usize) -> f32 {
    (i as f32 + 0.5) / count as f32
}
fn idx(x: f32, n: usize) -> usize {
    ((x * n as f32) as usize).min(n - 1)
}
#[derive(Clone, Copy)]
struct Scale(i32, i32);
impl Scale {
    fn y(self, mw: i32) -> f32 {
        1. - ((mw - self.0) as f32 / (self.1 - self.0) as f32).clamp(0., 1.)
    }
}
fn bank_scale(c: Ctrl) -> Scale {
    if c.delta {
        Scale(-10_000, 10_000)
    } else {
        Scale(-5_000, 30_000)
    }
}
fn history_scale(c: Ctrl) -> Scale {
    let (mut low, mut high) = (0, 0);
    for h in 0..HOURS {
        for x in c.readings(h, c.fuel).into_iter().flatten() {
            low = low.min(x);
            high = high.max(x);
        }
    }
    let tick = if (high - low) > 6_000 { 5_000 } else { 1_000 };
    Scale(
        low.div_euclid(tick) * tick,
        ((high + tick - 1) / tick).max(1) * tick,
    )
}
fn inset(p: Pane, a: f32, b: f32) -> Pane {
    Pane(p.pt(a, 0.).0, p.1, p.pt(b, 0.).0, p.3)
}
// Quantize once for both geometry and cache identity so a cached datum can
// never drift away from the live prism edges as the camera slows down.
fn angles(cam: OrbitCamera) -> (i16, i16) {
    let yaw = (-0.23 + cam.yaw_off).clamp(-0.95, 0.95);
    let pitch = (0.32 + cam.pitch_off).clamp(0.12, 0.72);
    ((yaw * 128.).round() as i16, (pitch * 128.).round() as i16)
}
fn cam_key(cam: OrbitCamera) -> u64 {
    let (yaw, pitch) = angles(cam);
    (u64::from(yaw as u16) << 16) | u64::from(pitch as u16)
}

// Fit the entire signed MW range, including the void under the glass.
// Normalized coordinates keep the projection identical for pixels and clicks.
#[derive(Clone, Copy)]
struct Deck {
    eye: stage25d::OrthoCam25,
    bounds: Pane,
    per_mw: f32,
}
impl Deck {
    fn new(c: Ctrl, camera: OrbitCamera) -> Self {
        let (yaw, pitch) = angles(camera);
        let eye = stage25d::OrthoCam25::new(
            f32::from(yaw) / 128.,
            f32::from(pitch) / 128.,
            0.,
            0.,
            1.,
            36.,
        );
        let Scale(low, high) = bank_scale(c);
        let per_mw = 2.35 / (high - low) as f32;
        let volume = stage25d::Box3D::new(
            -4.,
            4.,
            low as f32 * per_mw,
            high as f32 * per_mw,
            -0.65,
            0.65,
        );
        let mut bounds = Pane(f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for vertex in volume.corners() {
            let ((x, y), _, _) = eye.project(vertex);
            bounds.0 = bounds.0.min(x);
            bounds.1 = bounds.1.min(y);
            bounds.2 = bounds.2.max(x);
            bounds.3 = bounds.3.max(y);
        }
        Self {
            eye,
            bounds,
            per_mw,
        }
    }

    fn point(self, (x, y, z): (f32, f32, f32)) -> Pt {
        let ((u, v), _, _) = self.eye.project((x, y, z));
        let Pane(l, t, r, b) = self.bounds;
        BANK.pt((u - l) / (r - l), (v - t) / (b - t))
    }

    fn floor(self, x: f32, z: f32) -> Pt {
        self.point((x, 0., z))
    }

    fn pad(self, x: f32, w: f32, z: f32) -> [Pt; 4] {
        [
            self.floor(x - w, -z),
            self.floor(x + w, -z),
            self.floor(x + w, z),
            self.floor(x - w, z),
        ]
    }

    fn prisms(self, c: Ctrl) -> Vec<Prism> {
        let count = if c.delta { 1 } else { 2 };
        let mut bank = Vec::with_capacity(FUELS * count);
        for fuel in 0..FUELS {
            let pair = c.readings(c.hour, fuel);
            for (day, value) in pair.into_iter().take(count).enumerate() {
                let (offset, w) = if c.delta {
                    (0., 0.30)
                } else {
                    (0.21 - day as f32 * 0.42, 0.155)
                };
                let x = fuel as f32 - 3.5 + offset;
                let height = value.unwrap_or_default() as f32 * self.per_mw;
                let body = stage25d::Box3D::new(x - w, x + w, 0., height, -0.24, 0.24);
                bank.push(Prism {
                    fuel,
                    day,
                    value,
                    vertices: body.corners().map(|p| self.point(p)),
                    depth: self.eye.project((x, 0., 0.)).1,
                });
            }
        }
        bank.sort_by(|a, b| a.depth.total_cmp(&b.depth));
        bank
    }
}

struct Prism {
    fuel: usize,
    day: usize,
    value: Option<i32>,
    vertices: [Pt; 8],
    depth: f32,
}

impl Prism {
    fn well(&self) -> bool {
        self.value.is_some_and(|mw| mw < 0)
    }
    fn faces(&self) -> [[Pt; 4]; 3] {
        let [a, b, c, d, e, f, g, h] = self.vertices;
        let side = if c.0 < b.0 {
            [b, c, g, f]
        } else {
            [a, d, h, e]
        };
        [side, [d, c, g, h], [e, f, g, h]]
    }
    fn paint(&self, fb: &mut PixelFb, k: Inks, selected: bool) {
        let [side, front, cap] = self.faces();
        let Some(mw) = self.value else {
            line(fb, cap[0], cap[2], k.comparison, 0.95);
            line(fb, cap[1], cap[3], k.comparison, 0.95);
            return;
        };
        let ink = k.reading(self.day, mw);
        let shine = mix(ink, k.glint, 0.42);
        let opacity = if selected { 0.82 } else { 0.64 };
        let well = self.well();
        // The recessed floor shows through both walls of a negative prism.
        if well {
            poly(fb, cap, shine, opacity);
            rim(fb, cap, shine, opacity);
        }
        poly(fb, side, mix(ink, k.pane, 0.50), opacity);
        poly(fb, front, ink, opacity * 0.82);
        rim(fb, side, ink, 0.48);
        rim(fb, front, ink, opacity);
        let surface = if well {
            let [a, b, c, d, ..] = self.vertices;
            [a, b, c, d]
        } else {
            poly(fb, cap, shine, opacity);
            cap
        };
        if selected {
            rim(fb, surface, k.target, opacity);
            let (x, y) = pixels(fb, surface[2]);
            fb.dot_glow(x, y, k.glint, 1., 4., 0.96, true);
        } else if !well {
            rim(fb, cap, shine, opacity);
        }
    }
}

fn datum(f: &mut PixelFb, deck: Deck, k: Inks, fuel: usize) {
    let slab = deck.pad(0., 4., 0.65);
    poly(f, slab, k.datum, 0.13);
    rim(f, slab, k.datum, 0.84);
    for i in -4..=4 {
        let x = i as f32;
        line(f, deck.floor(x, -0.65), deck.floor(x, 0.65), k.datum, 0.41);
    }
    for z in [-0.5, 0., 0.5] {
        line(f, deck.floor(-4., z), deck.floor(4., z), k.datum, 0.46);
    }
    let x = fuel as f32 - 3.5;
    let focus = deck.pad(x, 0.46, 0.58);
    poly(f, focus, k.target, 0.16);
    rim(f, focus, k.target, 0.95);
    let (cx, cy) = pixels(f, deck.floor(x, 0.65));
    f.ring_aa(
        cx,
        cy,
        (f.h as f32 * 0.012).max(1.),
        k.target,
        0.8,
        2.,
        0.96,
        true,
    );
}

fn columns(f: &mut PixelFb, c: Ctrl, deck: Deck, k: Inks) {
    let bank = deck.prisms(c);
    for prism in bank.iter().filter(|p| p.well()) {
        prism.paint(f, k, prism.fuel == c.fuel);
    }
    datum(f, deck, k, c.fuel);
    for prism in bank.iter().filter(|p| !p.well()) {
        prism.paint(f, k, prism.fuel == c.fuel);
    }
}

fn corona(f: &mut PixelFb, c: Ctrl, k: Inks) {
    // A symbolic phase indicator for the local event window, not a measurement
    // of obscuration or an estimate of generation lost to the eclipse.
    let (a, b) = c.region().window;
    let offset = c.hour.abs_diff(c.region().reference) as f32;
    let phase = if (a..b).contains(&c.hour) {
        1. - offset / (b - a) as f32
    } else {
        0.
    };
    let (x, y) = pixels(f, (0.59, 0.196));
    let r = (f.h as f32 * 0.057).min(f.w as f32 * 0.042);
    let glow = 0.88 - phase * 0.55;
    f.dot_glow(x, y, k.corona, r, r * 1.55, glow, false);
    f.dot_glow(x, y, k.night, r * 0.96, 1., phase, false);
    f.ring_aa(x, y, r, k.corona, 0.9, r * 0.42, 0.95, true);
    f.ring_aa(x, y, r * 1.32, k.corona, 0.55, 1.6, 0.24, false);
}

fn history_grid(f: &mut PixelFb, c: Ctrl, k: Inks) {
    let p = TIMELINE;
    fill(f, p, k.pane, 0.80);
    for j in 0..=4 {
        let t = j as f32 / 4.;
        line(f, p.pt(0., t), p.pt(1., t), k.grid, 0.34);
    }
    let zero = history_scale(c).y(0);
    line(f, p.pt(0., zero), p.pt(1., zero), k.datum, 0.55);
    for h in (0..=HOURS).step_by(4) {
        let u = h as f32 / HOURS as f32;
        line(f, p.pt(u, 0.), p.pt(u, 1.), k.grid, 0.51);
    }
    let (a, b) = c.region().window;
    let curtain = inset(p, a as f32 / HOURS as f32, b as f32 / HOURS as f32);
    fill(f, curtain, k.corona, 0.13);
    for u in [0., 1.] {
        let a = pixels(f, curtain.pt(u, 0.));
        let b = pixels(f, curtain.pt(u, 1.));
        f.line_aa(
            a,
            b,
            k.corona,
            0.65,
            (f.w as f32 * 0.009).max(1.),
            0.66,
            true,
        );
    }
}

fn backdrop(f: &mut PixelFb, c: Ctrl, deck: Deck, k: Inks) {
    f.fill_bg(k.night);
    let slab = deck.pad(0., 4., 0.65);
    let bottom = slab.map(|(x, y)| (x, y + 0.009));
    poly(f, bottom, k.grid, 0.24);
    rim(f, bottom, k.grid, 0.68);
    for i in -4..=4 {
        let x = i as f32;
        let y = bank_scale(c).1 as f32 * deck.per_mw;
        line(
            f,
            deck.floor(x, -0.65),
            deck.point((x, y, -0.65)),
            k.grid,
            0.23,
        );
    }
    for j in 0..=4 {
        let y = j as f32 * bank_scale(c).1 as f32 * deck.per_mw / 4.;
        line(
            f,
            deck.point((-4., y, -0.65)),
            deck.point((4., y, -0.65)),
            k.grid,
            0.25,
        );
    }
    history_grid(f, c, k);
    fill(f, RAIL, k.pane, 0.88);
    for (top, bottom, ink) in [
        (0.184, 0.266, k.datum),
        (0.443, 0.685, k.comparison),
        (0.696, 0.790, k.corona),
    ] {
        let p = Pane(RAIL.0, top, RAIL.2, bottom);
        fill(f, p, ink, 0.095);
        line(f, p.pt(0.0, 0.), p.pt(0.0, 1.), ink, 0.49);
    }
    for i in 0..2 {
        let tab = inset(TABS, i as f32 / 2., (i as f32 + 0.95) / 2.);
        fill(f, tab, k.datum, if i == c.region { 0.44 } else { 0.15 });
    }
    stage25d::draw_chamber_frame(f, k.grid, k.event);
}
fn history_steps(f: &mut PixelFb, c: Ctrl, s: Scale, day: usize, k: Inks) {
    let mut prev = None;
    let alpha = if day == 0 { 0.96 } else { 0.77 };
    for i in 0..HOURS {
        let Some(mw) = c.readings(i, c.fuel)[day] else {
            prev = None;
            continue;
        };
        let ink = k.reading(day, mw);
        let y = s.y(mw);
        let a = TIMELINE.pt(i as f32 / HOURS as f32, y);
        let b = TIMELINE.pt((i + 1) as f32 / HOURS as f32, y);
        line(f, a, b, ink, alpha);
        if let Some(last) = prev {
            line(f, last, a, ink, alpha * 0.8);
        }
        if i == c.hour {
            let (x, y) = pixels(f, TIMELINE.pt(at(i, HOURS), y));
            let radius = (f.h as f32 * 0.013).clamp(1., 6.);
            f.ring_aa(x, y, radius, k.target, 0.72, 1.6, 0.96, false);
            f.dot_glow(x, y, ink, radius * 0.4, radius, 0.97, true);
        }
        prev = Some(b);
    }
}

fn trace(f: &mut PixelFb, c: Ctrl, k: Inks) {
    let s = history_scale(c);
    let u = at(c.hour, HOURS);
    // Shade the exact same-hour gap only where both reported days exist.
    for i in 0..HOURS {
        if let [Some(a), Some(b)] = c.pair(i, c.fuel) {
            let (x, y) = TIMELINE.pt(
                i as f32 / HOURS as f32,
                s.y(if c.delta { a - b } else { a }),
            );
            let (r, z) = TIMELINE.pt(
                (i + 1) as f32 / HOURS as f32,
                s.y(if c.delta { 0 } else { b }),
            );
            fill(f, Pane(x, y.min(z), r, y.max(z)), k.reading(0, a - b), 0.22);
        }
    }
    line(f, TIMELINE.pt(u, 0.), TIMELINE.pt(u, 1.), k.target, 0.82);
    if !c.delta {
        history_steps(f, c, s, 1, k);
    }
    history_steps(f, c, s, 0, k);
}

fn draw(f: &mut PixelFb, c: Ctrl, camera: OrbitCamera) {
    let k = Inks::from_pal(theme::pal());
    let deck = Deck::new(c, camera);
    cache::get_or_render(
        f,
        BackdropKey {
            tag: TAG,
            w: f.w as u16,
            h: f.h as u16,
            pal_hash: holo::palette_hash(theme::pal()),
            params: (cam_key(camera) << 8)
                | (c.region * 2 * FUELS + c.fuel * 2 + usize::from(c.delta)) as u64,
        },
        camera.moving(),
        |f| backdrop(f, c, deck, k),
    );
    corona(f, c, k);
    columns(f, c, deck, k);
    trace(f, c, k);
}

fn number(x: Option<i32>, signed: bool) -> String {
    x.map_or_else(
        || "NO REPORT".into(),
        |v| {
            let mag = v.unsigned_abs();
            let n = if mag >= 1000 {
                format!("{},{:03}", mag / 1000, mag % 1000)
            } else {
                mag.to_string()
            };
            let sign = if v < 0 {
                "-"
            } else if signed {
                "+"
            } else {
                ""
            };
            format!("{sign}{n} MW")
        },
    )
}
fn summary(c: Ctrl) -> String {
    let [event, reference] = c.pair(c.hour, c.fuel);
    format!(
        " {}  APR 08 {}  |  APR 01 {}",
        NAMES[c.fuel],
        number(event, false),
        number(reference, false)
    )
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
fn labels(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let pal = theme::pal();
    label(
        buf,
        r,
        (0.083, 0.028),
        if c.delta {
            "01 / NET GENERATION CHANGE"
        } else {
            "01 / GENERATION BY FUEL / 0 MW DATUM"
        },
        bold(pal.secondary),
    );
    label(
        buf,
        r,
        (0.083, 0.081),
        if c.delta {
            "APR 08 MINUS APR 01 / 0 MW DATUM"
        } else {
            "LEFT APR 01 / RIGHT APR 08"
        },
        fg(pal.muted),
    );
    label(
        buf,
        r,
        (0.121, 0.626),
        "02 / SELECTED FUEL BY LOCAL HOUR",
        bold(pal.secondary),
    );
    scale_labels(buf, r, c);
    for (j, name) in SHORT.iter().enumerate() {
        let x = SLOTS.pt(at(j, FUELS), 0.).0 - 1.5 / f32::from(r.width);
        label(
            buf,
            r,
            (x, 0.554),
            name,
            bold(if j == c.fuel { pal.primary } else { pal.muted }),
        );
    }
    for hour in [1, 5, 9, 13, 17, 21, 24] {
        let x = TIMELINE.pt(at(hour - 1, HOURS), 1.).0 - 0.006;
        label(buf, r, (x, 0.944), &format!("{hour:02}"), fg(pal.muted));
    }
    for (i, name) in ["ERCOT", "CAISO"].into_iter().enumerate() {
        label(
            buf,
            r,
            TABS.pt((i as f32 + 0.1) / 2., 0.32),
            name,
            bold(if i == c.region {
                pal.primary
            } else {
                pal.muted
            }),
        );
    }
    rail(buf, r, c);
}
fn scale_labels(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let pal = theme::pal();
    for (p, scale) in [(BANK, bank_scale(c)), (TIMELINE, history_scale(c))] {
        let signed = c.delta;
        for (y, mw) in [(0.0, scale.1), (1.0, scale.0)] {
            let value = if signed {
                format!("{:+}", mw / 1000)
            } else {
                format!("{}", mw / 1000)
            };
            label(
                buf,
                r,
                (0.029, p.pt(0., y).1 - 0.021),
                &value,
                fg(pal.muted),
            );
        }
        label(buf, r, (0.029, p.1 + 0.052), "GW", fg(pal.muted));
    }
}
fn rail(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let pal = theme::pal();
    let event = c.day(0, c.hour);
    let report = [
        ("EIA-930 / REPORTED".into(), 0.207, bold(pal.secondary)),
        (
            format!("{} / HE {:02}", c.region().time_zone, c.hour + 1),
            0.300,
            bold(pal.primary),
        ),
        (
            format!("{} UTC", &event.utc()[11..16]),
            0.379,
            fg(pal.muted),
        ),
        (
            format!("DEMAND {}", number(event.demand, false)),
            0.483,
            fg(pal.muted),
        ),
        (
            format!("NET GEN {}", number(event.net, false)),
            0.551,
            fg(pal.muted),
        ),
        (
            match event.interchange {
                Some(x) if x < 0 => format!("NET IMPORT {}", number(Some(-x), false)),
                Some(x) if x > 0 => format!("NET EXPORT {}", number(Some(x), false)),
                other => format!("NET INT {}", number(other, false)),
            },
            0.629,
            fg(pal.muted),
        ),
        (
            format!("DIFF {}", number(c.diff(c.hour, c.fuel), true)),
            0.734,
            bold(pal.warn),
        ),
        (
            format!("UNKNOWN {}", number(event.unknown, false)),
            0.817,
            fg(pal.muted),
        ),
        ("BAND / ECLIPSE HOURS".into(), 0.898, fg(pal.warn)),
    ];
    for (text, y, style) in report {
        label(buf, r, (0.735, y), &text, style);
    }
}
fn pick_norm(p: Pt) -> Option<Pick> {
    if let Some((x, _)) = TABS.hit(p) {
        return Some(Pick::Region(idx(x, REGIONS.len())));
    }
    if let Some((x, _)) = SLOTS.hit(p) {
        return Some(Pick::Fuel(idx(x, FUELS)));
    }
    TIMELINE.hit(p).map(|(x, _)| Pick::Hour(idx(x, HOURS)))
}
fn compact(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let rep = c.day(0, c.hour);
    let p = theme::pal();
    let diff = format!(" DIFF {}", number(c.diff(c.hour, c.fuel), true));
    if r.width < 57 && r.height >= 6 {
        let [a, b] = c.pair(c.hour, c.fuel);
        write(
            buf,
            row(r, 2),
            &format!(" APR 08 {}", number(a, false)),
            bold(p.primary),
        );
        write(
            buf,
            row(r, 3),
            &format!(" APR 01 {}", number(b, false)),
            fg(p.text),
        );
        write(buf, row(r, 4), &diff, bold(p.warn));
        write(
            buf,
            row(r, 5),
            &format!(" {}", NAMES[c.fuel]),
            fg(p.secondary),
        );
        return;
    }
    write(buf, row(r, 2), &summary(c), bold(p.primary));
    write(
        buf,
        row(r, 3),
        &format!("{diff}  |  UTC END {}", rep.utc()),
        bold(p.warn),
    );
    write(
        buf,
        row(r, 4),
        &format!(
            " APR 08 DEMAND {}  |  NET {}",
            number(rep.demand, false),
            number(rep.net, false)
        ),
        fg(p.muted),
    );
    write(
        buf,
        row(r, 5),
        " HE = hour ending / April 01 is a weekday comparison",
        fg(p.muted),
    );
}

fn panel(buf: &mut Buffer, a: Rect, c: Ctrl, camera: OrbitCamera) {
    let sig = holo::sig_hash(&[
        u64::from(TAG),
        c.region as u64,
        c.hour as u64,
        c.fuel as u64,
        u64::from(c.delta),
        cam_key(camera),
        u64::from(holo::palette_hash(theme::pal())),
    ]);
    if !kitty::render_panel_raw(a, sig, |f| draw(f, c, camera)) {
        thread_local! {
            static SCRATCH: RefCell<PixelFb> = RefCell::new(PixelFb::default());
        }
        SCRATCH.with_borrow_mut(|f| {
            f.resize_no_clear(usize::from(a.width), usize::from(a.height) * 2);
            draw(f, c, camera);
            f.present_halfblock(buf, a);
        });
    }
    holo::register_rect(a);
    labels(buf, a, c);
}

pub fn render_with_ctrl(buf: &mut Buffer, r: Rect, state: &SceneState, ctrl: Ctrl) {
    if r.is_empty() {
        return;
    }
    let c = ctrl.resolved(state.tick);
    let reg = c.region();
    let p = theme::pal();
    theme::fill(buf, row(r, 0), p.bar);
    write(
        buf,
        row(r, 0),
        " ECLIPSE GRID REPLAY / EIA-930",
        bold(p.secondary),
    );
    write(
        buf,
        row(r, 1),
        &format!(
            " HE {:02} {} / {} / {} / {}",
            c.hour + 1,
            reg.time_zone,
            reg.name,
            if c.tour.is_some() { "TOUR" } else { "LOCK" },
            if c.delta { "DIFF" } else { "PAIR" }
        ),
        fg(p.text),
    );
    if let Some(a) = canvas(r).filter(|_| !state.ascii && !state.reduced_color) {
        write(buf, row(r, 2), &summary(c), bold(p.primary));
        panel(buf, a, c, state.camera);
    } else {
        compact(buf, r, c);
    }
    if r.height >= 8 {
        write(
            buf,
            row(r, r.height - 1),
            " A/D Grid   W/S Hour   +/- Fuel   F Event   V Pair/Diff   T Tour   Drag 3D / Click",
            fg(p.muted),
        );
    }
}
pub fn render(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let ctrl = state.tracking.map(|t| t.grid_eclipse).unwrap_or_default();
    render_with_ctrl(buf, rect, state, ctrl);
}

fn inside(face: [Pt; 4], (x, y): Pt) -> bool {
    let mut low = f32::MAX;
    let mut high = f32::MIN;
    for i in 0..4 {
        let (a, b) = face[i];
        let (c, d) = face[(i + 1) % 4];
        let cross = (c - a) * (y - b) - (d - b) * (x - a);
        low = low.min(cross);
        high = high.max(cross);
    }
    (low >= 0. || high <= 0.) && (low != 0. || high != 0.)
}

pub(crate) fn pick_with_camera(
    r: Rect,
    x: u16,
    y: u16,
    c: Ctrl,
    camera: OrbitCamera,
) -> Option<Pick> {
    let a = canvas(r)?;
    if !a.contains((x, y).into()) {
        return None;
    }
    let p = (
        at((x - a.x).into(), a.width.into()),
        at((y - a.y).into(), a.height.into()),
    );
    if BANK.hit(p).is_some() {
        let deck = Deck::new(c, camera);
        let bank = deck.prisms(c);
        // Reverse the two paint passes so foreground faces win at overlaps.
        for well in [false, true] {
            for prism in bank.iter().rev().filter(|prism| prism.well() == well) {
                if prism.faces().into_iter().any(|q| inside(q, p)) {
                    return Some(Pick::Fuel(prism.fuel));
                }
            }
        }
        return (0..FUELS)
            .find(|&fuel| inside(deck.pad(fuel as f32 - 3.5, 0.5, 0.65), p))
            .map(Pick::Fuel);
    }
    pick_norm(p)
}

#[cfg(test)]
pub fn pick_with_ctrl(rect: Rect, col: u16, row_y: u16, ctrl: Ctrl, tick: u64) -> Option<Pick> {
    pick_with_camera(
        rect,
        col,
        row_y,
        ctrl.resolved(tick),
        OrbitCamera::default(),
    )
}
pub fn pick(rect: Rect, col: u16, row_y: u16, state: &SceneState) -> Option<Pick> {
    if state.ascii || state.reduced_color {
        return None;
    }
    let ctrl = state
        .tracking
        .map(|t| t.grid_eclipse)
        .unwrap_or_default()
        .resolved(state.tick);
    pick_with_camera(rect, col, row_y, ctrl, state.camera)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::Snapshot, palette::ThemeId, tracking::Tracking};
    use std::collections::BTreeMap;

    #[test]
    fn archived_pairs_are_local_hour_ending_and_never_impute_absent_fuel() {
        let c = Ctrl::default();
        assert_eq!(c.day(0, 13).utc(), "2024-04-08T19:00Z");
        assert_eq!(c.day(0, 23).utc(), "2024-04-09T05:00Z");
        assert_eq!(c.pair(13, 0), [Some(3_397), Some(9_926)]);
        assert_eq!(c.diff(13, 0), Some(-6_529));
        assert_eq!(
            c.day(0, 13).fuel[0].unwrap() - c.day(0, 12).fuel[0].unwrap(),
            -8_892
        );
        assert_eq!(
            c.day(0, 13).fuel[1].unwrap() - c.day(0, 12).fuel[1].unwrap(),
            6_255
        );
        assert_eq!(c.pair(13, 7), [None, None]);
        assert_eq!(c.diff(13, 7), None);
        let ca = Ctrl { region: 1, ..c };
        assert_eq!(ca.day(0, 12).utc(), "2024-04-08T20:00Z");
        assert_eq!(ca.pair(12, 0), [Some(9_276), Some(11_816)]);
        assert_eq!(ca.pair(12, 3), [Some(0), Some(0)]);
        // Negative reported values and absent reported values are not equivalent.
        assert_eq!(ca.pair(0, 0)[1], Some(-14));
        assert!(ca.day(0, 12).unknown.is_none());
    }

    #[test]
    fn replay_tunes_steps_and_clicks_against_a_single_local_clock() {
        let mut c = Ctrl::default();
        let h = c.hour;
        assert_eq!(
            pick_norm(TIMELINE.pt(at(h, HOURS), 0.6)),
            Some(Pick::Hour(h))
        );
        assert_eq!(pick_norm(SLOTS.pt(at(7, FUELS), 0.5)), Some(Pick::Fuel(7)));
        assert_eq!(pick_norm(TABS.pt(0.75, 0.5)), Some(Pick::Region(1)));
        c.action(WidgetOp::Tour, 12);
        assert_eq!(c.resolved(24).hour, h + 1);
        c.set(Pick::Fuel(5), 24);
        assert_eq!((c.hour, c.fuel, c.tour), (h + 1, 5, None));
        c.action(WidgetOp::Tab(1), 25);
        assert_eq!((c.region, c.hour, c.fuel), (1, 12, 5));
        c.action(WidgetOp::Item(1), 25);
        assert_eq!(c.hour, 13);
        c.action(WidgetOp::Verb, 25);
        assert_eq!(c.hour, 12);
        c.action(WidgetOp::View, 25);
        assert!(c.delta);
    }

    #[test]
    fn equal_inputs_render_equal_frames_and_tour_advances() {
        let mut c = Ctrl::default();
        let mut f = PixelFb::default();
        f.resize_no_clear(420, 280);
        draw(&mut f, c, OrbitCamera::default());
        let still = f.rgba.clone();
        draw(&mut f, c.resolved(77), OrbitCamera::default());
        assert_eq!(f.rgba, still);
        c.action(WidgetOp::Tour, 12);
        draw(&mut f, c.resolved(24), OrbitCamera::default());
        assert_ne!(f.rgba, still);
        c.set(Pick::Hour(13), 24);
        draw(&mut f, c, OrbitCamera::default());
        assert_eq!(f.rgba, still);
        c.action(WidgetOp::View, 24);
        draw(&mut f, c, OrbitCamera::default());
        assert_ne!(f.rgba, still);
    }
    #[test]
    fn signed_prisms_keep_the_datum_and_absent_readings_distinct() {
        let tx = Ctrl {
            delta: true,
            ..Ctrl::default()
        };
        let ca = Ctrl {
            region: 1,
            ..Ctrl::default()
        };
        let cam = OrbitCamera::default();
        for (c, fuel, expected) in [(tx, 0, -6529), (tx, 1, 5802), (ca, 6, -2838), (ca, 3, 0)] {
            let bank = Deck::new(c, cam).prisms(c);
            let p = bank.iter().find(|p| p.fuel == fuel && p.day == 0).unwrap();
            assert_eq!(p.value, Some(expected));
            assert_eq!(p.well(), expected < 0);
            let dy = p.vertices[0].1 - p.vertices[4].1;
            assert_eq!(dy.partial_cmp(&0.), expected.partial_cmp(&0));
        }
        let bank = Deck::new(tx, cam).prisms(tx);
        assert_eq!(bank.iter().find(|p| p.fuel == 7).unwrap().value, None);
        assert_eq!(number(None, true), "NO REPORT");
        assert_eq!(number(Some(0), false), "0 MW");
    }

    #[test]
    fn halfblock_replays_texas_solar_delta_and_california_pair() {
        let snaps = BTreeMap::<String, Snapshot>::new();
        let tracking = Tracking::default();
        let state = SceneState::demo_for_test(&snaps, &tracking);
        let r = Rect::new(0, 0, 140, 48);
        let frame = |c| {
            holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
            let mut buf = Buffer::empty(r);
            render_with_ctrl(&mut buf, r, &state, c);
            holo::skip_rects(|areas| assert_eq!(areas, &[canvas(r).unwrap()]));
            let text: String = buf.content.iter().map(|cell| cell.symbol()).collect();
            (buf, text)
        };
        let mut c = Ctrl {
            delta: true,
            ..Ctrl::default()
        };
        let (tx, text) = frame(c);
        assert!(text.contains("HE 14 CDT / ERCOT / TEXAS / LOCK / DIFF"));
        assert!(text.contains("DIFF -6,529 MW"));
        let deck = Deck::new(c, state.camera);
        let (x, y) = deck.point((-3.5, -3_000. * deck.per_mw, 0.24));
        let a = canvas(r).unwrap();
        let well = (
            a.x + (x * f32::from(a.width)) as u16,
            a.y + (y * f32::from(a.height)) as u16,
        );
        assert_eq!(tx[well].symbol(), "▀");
        c.set(Pick::Region(1), 0);
        c.action(WidgetOp::View, 0);
        let (ca, text) = frame(c);
        assert!(text.contains("HE 13 PDT / CAISO / CALIFORNIA / LOCK / PAIR"));
        assert!(text.contains("Solar  APR 08 9,276 MW  |  APR 01 11,816 MW"));
        assert!(text.contains("UNKNOWN NO REPORT"));
        assert_ne!(tx[well], ca[well]);
    }

    #[test]
    fn orbit_moves_the_deck_and_preserves_history_and_projected_picks() {
        let snaps = BTreeMap::<String, Snapshot>::new();
        let tracking = Tracking::default();
        let mut state = SceneState::demo_for_test(&snaps, &tracking);
        let c = Ctrl::default();
        assert!(c.is_3d());
        let r = Rect::new(3, 4, 140, 48);
        let a = canvas(r).unwrap();
        let mut still = Buffer::empty(r);
        holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
        render(&mut still, r, &state);
        state.camera.drag(-36, 6);
        let mut moved = Buffer::empty(r);
        holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
        render(&mut moved, r, &state);
        let band = |buf: &Buffer, p: Pane| {
            let rows = buf.content.chunks_exact(usize::from(r.width));
            let start = (p.1 * f32::from(a.height)).ceil() as usize;
            let end = (p.3 * f32::from(a.height)).floor() as usize;
            rows.skip(start + 3)
                .take(end - start)
                .flatten()
                .map(|cell| (cell.fg, cell.bg))
                .collect::<Vec<_>>()
        };
        assert_ne!(band(&still, BANK), band(&moved, BANK));
        assert_eq!(band(&still, TIMELINE), band(&moved, TIMELINE));
        let deck = Deck::new(c, state.camera);
        let cell = |(x, y): Pt| {
            (
                a.x + (x * f32::from(a.width)) as u16,
                a.y + (y * f32::from(a.height)) as u16,
            )
        };
        // At this yaw the gas front and its exposed pad both project over WIND.
        let (x, y) = cell(deck.point((-2.29, 21_000. * deck.per_mw, 0.24)));
        let (_, label_y) = cell(SLOTS.pt(0., 0.5));
        assert_eq!(pick(r, x, label_y, &state), Some(Pick::Fuel(2)));
        assert_eq!(pick(r, x, y, &state), Some(Pick::Fuel(1)));
        let (x, y) = cell(deck.floor(-2.5, 0.5));
        assert_eq!(pick(r, x, label_y, &state), Some(Pick::Fuel(2)));
        assert_eq!(pick(r, x, y, &state), Some(Pick::Fuel(1)));
        let (x, y) = cell(TIMELINE.pt(at(16, HOURS), 0.5));
        assert_eq!(pick_with_ctrl(r, x, y, c, 0), Some(Pick::Hour(16)));
        assert_eq!(pick(r, x, y, &state), Some(Pick::Hour(16)));
    }

    #[test]
    fn all_palettes_produce_distinct_kitty_and_halfblock_frames() {
        let snaps = BTreeMap::<String, Snapshot>::new();
        let tracking = Tracking::default();
        let state = SceneState::demo_for_test(&snaps, &tracking);
        let r = Rect::new(1, 2, 88, 25);
        let a = canvas(r).unwrap();
        let caps = kitty::GpuCaps {
            mode: kitty::GpuMode::KittyDirect,
            cell_w: 4,
            cell_h: 8,
        };
        let mut gpu = Vec::new();
        let mut fallback = Vec::new();
        for theme in ThemeId::ALL {
            theme::with_palette(theme.palette(), || {
                holo::begin_frame(caps, false, false, false);
                let mut buf = Buffer::empty(r);
                render(&mut buf, r, &state);
                holo::skip_rects(|areas| assert_eq!(areas, &[a]));
                let mut payload = Vec::new();
                kitty::flush_pending(&mut payload).unwrap();
                assert!(payload.len() > 1000);
                assert!(!gpu.contains(&payload));
                gpu.push(payload);

                holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
                let mut buf = Buffer::empty(r);
                render(&mut buf, r, &state);
                holo::skip_rects(|areas| assert_eq!(areas, &[a]));
                let colors: Vec<_> = buf
                    .content
                    .iter()
                    .filter(|cell| cell.symbol() == "▀")
                    .map(|cell| cell.fg)
                    .collect();
                assert!(colors.windows(2).any(|pair| pair[0] != pair[1]));
                assert!(!fallback.contains(&colors));
                fallback.push(colors);
            });
        }
    }

    #[test]
    fn compact_receipts_are_ascii_and_tiny_views_are_safe() {
        let snaps = BTreeMap::<String, Snapshot>::new();
        let tracking = Tracking::default();
        let mut state = SceneState::demo_for_test(&snaps, &tracking);
        for (w, h, ascii, reduced) in [
            (0, 0, false, false),
            (10, 5, false, false),
            (38, 8, false, false),
            (80, 22, false, false),
            (100, 32, true, false),
            (100, 32, false, true),
        ] {
            state.ascii = ascii;
            state.reduced_color = reduced;
            let r = Rect::new(2, 3, w, h);
            let mut buf = Buffer::empty(r);
            render(&mut buf, r, &state);
            let text: String = buf.content.iter().map(|cell| cell.symbol()).collect();
            assert!(text.is_ascii());
            assert_eq!(pick(r, r.x + 5, r.y + 8, &state), None);
            if w == 38 {
                assert!(text[5 * usize::from(w)..].starts_with(" Solar"));
            }
            if w >= 38 {
                for receipt in [
                    "HE 14 CDT",
                    "APR 08 3,397 MW",
                    "APR 01 9,926 MW",
                    "DIFF -6,529 MW",
                ] {
                    assert!(text.contains(receipt), "{receipt} missing at {w}x{h}");
                }
            }
        }
    }
}
