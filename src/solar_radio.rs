//! Inspect minute-binned, measured Wind/WAVES receiver power.
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, lerp_rgb, scale_rgb},
    },
    input::OrbitCamera,
    keymap::WidgetOp,
    palette::Palette,
    scenes::SceneState,
    theme::{self, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use std::{cell::RefCell, sync::OnceLock};

pub(crate) const URL: &str =
    "https://spase-metadata.org/NASA/NumericalData/Wind/WAVES/RAD2/L2/PT16S";
const TAG: u16 = 1004;
const MINUTES: usize = 111;
const CHANNELS: usize = 256;
const HEADER: usize = 16;
const BACKGROUND: usize = HEADER + CHANNELS * 4;
const CELLS: usize = BACKGROUND + CHANNELS * 4;
const SIZE: usize = CELLS + MINUTES * CHANNELS * 5;

struct Capture {
    compressed: &'static [u8],
    bytes: OnceLock<Box<[u8; SIZE]>>,
    date: &'static str,
    start: usize,
    catalog_on: usize,
    catalog_off: usize,
    reference: (usize, usize),
}

static CAPTURES: [Capture; 2] = [
    Capture {
        compressed: include_bytes!(concat!(env!("OUT_DIR"), "/rad2-20240515.bin.zlib")),
        bytes: OnceLock::new(),
        date: "2024-05-15",
        start: 10 * 60 + 15,
        catalog_on: 22,
        catalog_off: 83,
        reference: (60, 51),
    },
    Capture {
        compressed: include_bytes!(concat!(env!("OUT_DIR"), "/rad2-20240511.bin.zlib")),
        bytes: OnceLock::new(),
        date: "2024-05-11",
        start: 60,
        catalog_on: 33,
        catalog_off: 329,
        reference: (16, 11),
    },
];

#[derive(Clone, Copy)]
struct Sample {
    psd: f32,
    count: u8,
}

impl Capture {
    fn bytes(&self) -> &[u8; SIZE] {
        self.bytes.get_or_init(|| {
            crate::asset_codec::inflate_zlib(self.compressed)
                .into_boxed_slice()
                .try_into()
                .expect("RAD2 fixture length")
        })
    }

    fn float(&self, at: usize) -> f32 {
        f32::from_le_bytes(self.bytes()[at..at + 4].try_into().unwrap())
    }
    fn mhz(&self, j: usize) -> f32 {
        self.float(HEADER + j * 4) / 1e6
    }
    fn background(&self, j: usize) -> f32 {
        self.float(BACKGROUND + j * 4)
    }
    fn cell(&self, i: usize, j: usize) -> Option<Sample> {
        let at = CELLS + 5 * (i * CHANNELS + j);
        let count = self.bytes()[at + 4];
        (count != 0).then(|| Sample {
            psd: self.float(at),
            count,
        })
    }
    fn utc(&self, i: usize) -> String {
        let slot = self.start + i;
        format!("{:02}:{:02}", slot / 60, slot % 60)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pick {
    Capture(usize),
    Tune(usize),
    Minute(usize),
    Cell(usize, usize),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Ctrl {
    capture: usize,
    minute: usize,
    tune: usize,
    raw: bool,
    flat: bool,
    tour: Option<u64>,
}
impl Default for Ctrl {
    fn default() -> Self {
        let (minute, tune) = CAPTURES[0].reference;
        Self {
            capture: 0,
            minute,
            tune,
            raw: false,
            flat: false,
            tour: None,
        }
    }
}
impl Ctrl {
    pub(crate) fn is_3d(self) -> bool {
        !self.flat
    }
    fn cap(&self) -> &Capture {
        &CAPTURES[self.capture]
    }
    fn resolved(self, tick: u64) -> Self {
        self.tour.map_or(self, |start| Self {
            minute: (self.minute + ((tick.saturating_sub(start) / 8) % MINUTES as u64) as usize)
                % MINUTES,
            ..self
        })
    }
    pub fn set(&mut self, pick: Pick, tick: u64) {
        *self = self.resolved(tick);
        self.tour = None;
        match pick {
            Pick::Capture(i) => {
                self.capture = i.min(CAPTURES.len() - 1);
                (self.minute, self.tune) = self.cap().reference;
            }
            Pick::Tune(j) => self.tune = j.min(CHANNELS - 1),
            Pick::Minute(i) => self.minute = i.min(MINUTES - 1),
            Pick::Cell(i, j) => {
                self.minute = i.min(MINUTES - 1);
                self.tune = j.min(CHANNELS - 1);
            }
        }
    }
    pub fn action(&mut self, op: WidgetOp, tick: u64) {
        let c = self.resolved(tick);
        match op {
            WidgetOp::Tab(d) => self.set(
                Pick::Capture(
                    (c.capture as isize + isize::from(d)).rem_euclid(CAPTURES.len() as isize)
                        as usize,
                ),
                tick,
            ),
            WidgetOp::Item(d) => {
                self.set(Pick::Minute(c.minute.saturating_add_signed(d.into())), tick)
            }
            WidgetOp::Zoom(d) => self.set(Pick::Tune(c.tune.saturating_add_signed(d.into())), tick),
            WidgetOp::View => {
                self.flat ^= self.raw;
                self.raw = !self.raw;
            }
            WidgetOp::Tour => {
                *self = c;
                self.tour = self.tour.is_none().then_some(tick);
            }
            WidgetOp::Verb => self.set(Pick::Minute(c.cap().catalog_on), tick),
            _ => {}
        }
    }
    fn db(self, s: Sample, j: usize) -> f32 {
        10. * (s.psd / self.cap().background(j)).log10()
    }
    fn gain(self, s: Sample, j: usize) -> f32 {
        if self.raw {
            ((s.psd.log10() + 15.) / 4.).clamp(0., 1.)
        } else {
            (self.db(s, j) / 18.).clamp(0., 1.)
        }
    }
}

type Pt = (f32, f32);
type Ink = [u8; 3];
#[derive(Clone, Copy)]
struct Inks {
    night: Ink,
    slab: Ink,
    grid: Ink,
    gap: Ink,
    ramp: [Ink; 5],
    catalog: Ink,
    cursor: Ink,
    highlight: Ink,
}
impl Inks {
    fn from_pal(pal: Palette) -> Self {
        let night = color_rgb(pal.night_bg);
        let edge = color_rgb(pal.edge);
        let primary = color_rgb(pal.primary);
        let secondary = color_rgb(pal.secondary);
        let catalog = color_rgb(pal.warn);
        let text = color_rgb(pal.text);
        Self {
            night,
            slab: lerp_rgb(night, edge, 0.18),
            grid: lerp_rgb(edge, secondary, 0.34),
            gap: scale_rgb(night, 0.24),
            ramp: [
                night,
                lerp_rgb(night, secondary, 0.56),
                primary,
                catalog,
                lerp_rgb(color_rgb(pal.alert), text, 0.68),
            ],
            catalog,
            cursor: color_rgb(pal.reticle),
            highlight: lerp_rgb(primary, text, 0.66),
        }
    }

    fn heat(self, q: f32) -> Ink {
        let g = q.powf(0.74) * 4.;
        let i = (g as usize).min(3);
        lerp_rgb(self.ramp[i], self.ramp[i + 1], g - i as f32)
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
    fn inside(self, f: &PixelFb) -> [usize; 4] {
        let to = |c: f32, n: usize| (c * n as f32).round() as usize;
        [
            to(self.0, f.w),
            to(self.1, f.h),
            to(self.2, f.w),
            to(self.3, f.h),
        ]
    }
}

const WATERFALL: Pane = Pane(0.104, 0.137, 0.714, 0.623);
const SPECTRUM: Pane = Pane(0.735, 0.137, 0.943, 0.623);
const HISTORY: Pane = Pane(0.104, 0.755, 0.714, 0.918);
const READOUT: Pane = Pane(0.735, 0.703, 0.943, 0.947);
const CHIPS: Pane = Pane(0.735, 0.048, 0.943, 0.118);

fn xy(f: &PixelFb, p: Pt) -> Pt {
    (p.0 * f.w as f32, p.1 * f.h as f32)
}
fn line(f: &mut PixelFb, a: Pt, b: Pt, ink: Ink, alpha: f32) {
    f.line_aa(xy(f, a), xy(f, b), ink, 0.73, 2.45, alpha, false);
}
fn fill(f: &mut PixelFb, pane: Pane, ink: Ink, alpha: f32) {
    let [x, y, r, b] = pane.inside(f);
    f.fill_rect_over(x, y, r - x, b - y, ink, alpha);
}
fn ring(f: &mut PixelFb, p: Pt, radius: f32, ink: Ink, alpha: f32) {
    let (x, y) = xy(f, p);
    f.ring_aa(x, y, radius, ink, 0.95, 2.8, alpha, false);
}
fn axis(i: usize, n: usize) -> f32 {
    (i as f32 + 0.5) / n as f32
}
fn index(p: f32, n: usize) -> usize {
    ((p * n as f32) as usize).min(n - 1)
}
// Use the same quantized angles for the cached geometry, cursor and hit tests.
fn angles(cam: OrbitCamera) -> (i32, i32) {
    let yaw = (0.28 + cam.yaw_off).clamp(-1.05, 1.05);
    let pitch = (0.53 + cam.pitch_off).clamp(0.20, 1.18);
    ((yaw * 100.).round() as i32, (pitch * 100.).round() as i32)
}

fn cam_key(cam: OrbitCamera) -> u64 {
    let (yaw, pitch) = angles(cam);
    (((yaw + 128) as u64) << 8) | pitch as u64
}

fn params(c: Ctrl, cam: OrbitCamera) -> u64 {
    let orbit = if c.is_3d() { cam_key(cam) } else { 0 };
    (orbit << 8) | ((c.capture as u64) << 2) | (u64::from(c.flat) << 1) | u64::from(c.raw)
}

#[derive(Clone, Copy)]
struct Stage {
    time: Pt,
    freq: Pt,
    lift: f32,
}

impl Stage {
    // Orthographic projection of a 2 x 1 receiver plane. Keep its bounding
    // box inside the chart at every angle, with high frequencies at the rear.
    fn new(cam: OrbitCamera) -> Self {
        let (yaw, pitch) = angles(cam);
        let (sy, cy) = (yaw as f32 / 100.).sin_cos();
        let (sp, cp) = (pitch as f32 / 100.).sin_cos();
        let sx = 0.64 / (2. * cy + sy.abs());
        let sy_scale = 0.52 / ((2. * sy.abs() + cy) * sp + 0.68 * cp);
        Self {
            time: (2. * cy * sx, 2. * sy * sp * sy_scale),
            freq: (sy * sx, -cy * sp * sy_scale),
            lift: 0.68 * cp * sy_scale,
        }
    }

    fn point(self, u: f32, v: f32, gain: f32) -> Pt {
        (
            0.38 + (u - 0.5) * self.time.0 + (v - 0.5) * self.freq.0,
            0.38 + (u - 0.5) * self.time.1 + (v - 0.5) * self.freq.1 + (0.5 - gain) * self.lift,
        )
    }

    // Vertical displacement leaves x unchanged. At a given x each channel
    // has just one candidate minute. Prefer a visible crest to the floor.
    fn pick(self, c: Ctrl, p: Pt, height: u16) -> Option<Pick> {
        let mut best = None;
        let mut distance = 0.5 / f32::from(height);
        for j in 0..CHANNELS {
            let v = axis(j, CHANNELS);
            let u = (p.0 - self.point(0., v, 0.).0) / self.time.0;
            if !(0. ..1.).contains(&u) {
                continue;
            }
            let i = index(u, MINUTES);
            let Some(s) = c.cap().cell(i, j) else {
                continue;
            };
            let crest = self.point(axis(i, MINUTES), v, c.gain(s, j));
            let delta = (p.1 - crest.1).abs();
            if delta < distance {
                best = Some(Pick::Cell(i, j));
                distance = delta;
            }
        }
        best.or_else(|| self.floor_pick(p))
    }

    fn floor_pick(self, (x, y): Pt) -> Option<Pick> {
        let origin = self.point(0., 0., 0.);
        let (x, y) = (x - origin.0, y - origin.1);
        let det = self.time.0 * self.freq.1 - self.time.1 * self.freq.0;
        let u = (x * self.freq.1 - y * self.freq.0) / det;
        let v = (y * self.time.0 - x * self.time.1) / det;
        ((0. ..1.).contains(&u) && (0. ..1.).contains(&v))
            .then(|| Pick::Cell(index(u, MINUTES), index(v, CHANNELS)))
    }
}

fn quad(f: &mut PixelFb, points: [Pt; 4], ink: Ink, alpha: f32) {
    f.fill_quad_over(points.map(|p| xy(f, p)), ink, alpha);
}

fn catalog_window(cap: &Capture) -> (f32, f32) {
    (
        cap.catalog_on as f32 / MINUTES as f32,
        cap.catalog_off.min(MINUTES) as f32 / MINUTES as f32,
    )
}

fn chamber(f: &mut PixelFb, stage: Stage, cap: &Capture, k: Inks) {
    let floor = |u, v| stage.point(u, v, 0.);
    let base = [floor(0., 0.), floor(1., 0.), floor(1., 1.), floor(0., 1.)];
    quad(f, base, k.gap, 1.);
    for i in 0..4 {
        line(f, base[i], base[(i + 1) % 4], k.grid, 0.75);
    }
    for i in (15..MINUTES).step_by(15) {
        let u = i as f32 / MINUTES as f32;
        line(f, floor(u, 0.), floor(u, 1.), k.grid, 0.26);
    }
    for j in 1..8 {
        let v = j as f32 / 8.;
        line(f, floor(0., v), floor(1., v), k.grid, 0.19);
    }

    // The catalog interval is independent of measured power. Only its
    // visible portion is drawn, even when the end lies beyond this capture.
    let (a, b) = catalog_window(cap);
    let top = |v| stage.point(a, v, 0.96);
    let curtain = [floor(a, 0.), floor(a, 1.), top(1.), top(0.)];
    stage25d::fill_scan_quad(f, curtain.map(|p| xy(f, p)), k.catalog, 52);
    line(f, top(0.), top(1.), k.catalog, 0.58);
    line(f, floor(a, 0.), top(0.), k.catalog, 0.8);
    line(f, floor(a, 0.), floor(b, 0.), k.catalog, 0.86);
}

#[derive(Clone, Copy)]
struct Crest {
    foot: Pt,
    top: Pt,
    gain: f32,
}

fn ribbon(f: &mut PixelFb, a: Crest, b: Crest, rib: bool, k: Inks) {
    let q = (a.gain + b.gain) * 0.5;
    let color = k.heat(q);
    if rib {
        let shade = (0.58 + (b.gain - a.gain) * 0.45).clamp(0.32, 0.88);
        f.fill_quad_over(
            [a.foot, b.foot, b.top, a.top],
            scale_rgb(color, shade),
            0.14 + 0.22 * q,
        );
    }
    let glow = if rib && q > 0.55 { 2.2 } else { 0. };
    let alpha = if rib { 0.76 } else { 0.12 + 0.26 * q };
    f.line_aa(a.top, b.top, color, 0.52, glow, alpha, false);
}

fn terrain(f: &mut PixelFb, c: Ctrl, stage: Stage, k: Inks) {
    chamber(f, stage, c.cap(), k);
    // Back to front. Trace every native channel, with translucent vertical
    // faces on every eighth trace so fine structure remains visible behind it.
    for j in (0..CHANNELS).rev() {
        let v = axis(j, CHANNELS);
        let mut prev = None;
        for i in 0..MINUTES {
            let next = c.cap().cell(i, j).map(|s| {
                let gain = c.gain(s, j);
                let u = axis(i, MINUTES);
                Crest {
                    foot: xy(f, stage.point(u, v, 0.)),
                    top: xy(f, stage.point(u, v, gain)),
                    gain,
                }
            });
            if let (Some(a), Some(b)) = (prev, next) {
                ribbon(f, a, b, j % 8 == 0, k);
            }
            prev = next;
        }
    }
}

fn waterfall(f: &mut PixelFb, c: Ctrl, k: Inks) {
    // Each pixel takes exactly one native bin. A blackout never borrows
    // adjacent power, including when the chart is smaller than the archive.
    let [x0, y0, x1, y1] = WATERFALL.inside(f);
    for y in y0..y1 {
        let j = index(1. - axis(y - y0, y1 - y0), CHANNELS);
        let mut left = x0;
        for i in 0..MINUTES {
            let right = x0 + ((i + 1) * (x1 - x0) + MINUTES / 2) / MINUTES;
            if right > left {
                let ink = c.cap().cell(i, j).map_or(k.gap, |s| k.heat(c.gain(s, j)));
                f.blend_span_u8(y, left, right, ink, 256);
                left = right;
            }
        }
    }
    let (a, b) = catalog_window(c.cap());
    for u in [a, b] {
        line(
            f,
            WATERFALL.pt(u, -0.024),
            WATERFALL.pt(u, 0.),
            k.catalog,
            0.93,
        );
    }
    line(
        f,
        WATERFALL.pt(a, -0.024),
        WATERFALL.pt(b, -0.024),
        k.catalog,
        0.76,
    );
}

fn panes(f: &mut PixelFb, c: Ctrl, k: Inks) {
    for pane in [SPECTRUM, HISTORY, READOUT] {
        fill(f, pane, k.slab, 1.);
    }
    let (a, b) = catalog_window(c.cap());
    let (x, y) = HISTORY.pt(a, 0.);
    let (r, bottom) = HISTORY.pt(b, 1.);
    fill(f, Pane(x, y, r, bottom), k.catalog, 0.09);
    line(f, (x, y), (x, bottom), k.catalog, 0.78);
    for i in (0..MINUTES).step_by(15) {
        let x = i as f32 / MINUTES as f32;
        line(f, HISTORY.pt(x, 0.), HISTORY.pt(x, 1.), k.grid, 0.4);
    }
    for i in 0..=4 {
        let t = i as f32 / 4.;
        line(f, HISTORY.pt(0., t), HISTORY.pt(1., t), k.grid, 0.28);
        line(f, SPECTRUM.pt(t, 0.), SPECTRUM.pt(t, 1.), k.grid, 0.34);
        line(f, SPECTRUM.pt(0., t), SPECTRUM.pt(1., t), k.grid, 0.28);
    }
    for i in 0..48 {
        let (x, y) = READOUT.pt(i as f32 / 48., 0.);
        let (r, bottom) = READOUT.pt((i + 1) as f32 / 48., 0.084);
        fill(f, Pane(x, y, r, bottom), k.heat(i as f32 / 47.), 1.);
    }
    for i in 0..2 {
        let a = CHIPS.pt(i as f32 / 2., 0.);
        let b = CHIPS.pt((i + 1) as f32 / 2. - 0.012, 1.);
        fill(
            f,
            Pane(a.0, a.1, b.0, b.1),
            k.ramp[2],
            if i == c.capture { 0.26 } else { 0.08 },
        );
    }
}

fn cursor(f: &mut PixelFb, c: Ctrl, stage: Stage, k: Inks) {
    let u = axis(c.minute, MINUTES);
    let v = axis(c.tune, CHANNELS);
    let base = if c.flat {
        line(f, WATERFALL.pt(u, 0.), WATERFALL.pt(u, 1.), k.cursor, 0.59);
        line(
            f,
            WATERFALL.pt(0., 1. - v),
            WATERFALL.pt(1., 1. - v),
            k.cursor,
            0.49,
        );
        WATERFALL.pt(u, 1. - v)
    } else {
        line(
            f,
            stage.point(u, 0., 0.),
            stage.point(u, 1., 0.),
            k.cursor,
            0.38,
        );
        line(
            f,
            stage.point(0., v, 0.),
            stage.point(1., v, 0.),
            k.cursor,
            0.38,
        );
        stage.point(u, v, 0.)
    };
    let Some(s) = c.cap().cell(c.minute, c.tune) else {
        for d in [-0.007, 0.007] {
            line(
                f,
                (base.0 - d, base.1 - 0.012),
                (base.0 + d, base.1 + 0.012),
                k.catalog,
                0.94,
            );
        }
        return;
    };
    let q = c.gain(s, c.tune);
    let mut focus = base;
    if c.is_3d() {
        focus = stage.point(u, v, q);
        line(f, base, stage.point(u, v, 1.), k.cursor, 0.82);
        line(f, base, focus, k.highlight, 0.95);
        let (x, y) = xy(f, focus);
        f.dot_glow(x, y, k.highlight, 1.5, 5., 0.86, true);
    }
    let radius = (f.h as f32 * 0.016).clamp(1., 6.);
    ring(f, focus, radius, k.highlight, 0.96);
    ring(f, SPECTRUM.pt(q, 1. - v), radius * 0.76, k.highlight, 0.9);
    ring(f, HISTORY.pt(u, 1. - q), radius * 0.76, k.highlight, 0.9);
}

fn traces(f: &mut PixelFb, c: Ctrl, k: Inks) {
    let cap = c.cap();
    let u = axis(c.minute, MINUTES);
    let v = 1. - axis(c.tune, CHANNELS);
    line(f, HISTORY.pt(u, 0.), HISTORY.pt(u, 1.), k.cursor, 0.69);
    line(f, SPECTRUM.pt(0., v), SPECTRUM.pt(1., v), k.cursor, 0.53);
    let mut prev = None;
    for j in 0..CHANNELS {
        let y = 1. - axis(j, CHANNELS);
        let point = cap.cell(c.minute, j).map(|s| SPECTRUM.pt(c.gain(s, j), y));
        if let (Some(a), Some(b)) = (prev, point) {
            line(f, a, b, k.ramp[2], 0.85);
        }
        prev = point;
    }
    let mut prev = None;
    for i in 0..MINUTES {
        let x = axis(i, MINUTES);
        let point = cap
            .cell(i, c.tune)
            .map(|s| HISTORY.pt(x, 1. - c.gain(s, c.tune)));
        if let (Some(a), Some(b)) = (prev, point) {
            line(f, a, (a.0, HISTORY.3), k.ramp[2], 0.19);
            line(f, a, b, k.highlight, 0.85);
        }
        prev = point;
    }
}
fn draw(f: &mut PixelFb, c: Ctrl, cam: OrbitCamera) {
    let pal = theme::pal();
    let k = Inks::from_pal(pal);
    let stage = Stage::new(cam);
    let key = BackdropKey {
        tag: TAG,
        w: f.w as u16,
        h: f.h as u16,
        pal_hash: holo::palette_hash(pal),
        params: params(c, cam),
    };
    cache::get_or_render(f, key, false, |f| {
        f.fill_bg(k.night);
        if c.flat {
            waterfall(f, c, k);
        } else {
            terrain(f, c, stage, k);
        }
        panes(f, c, k);
        stage25d::draw_chamber_frame(f, k.grid, k.ramp[2]);
    });
    traces(f, c, k);
    cursor(f, c, stage, k);
}

fn canvas(r: Rect) -> Option<Rect> {
    (r.width >= 88 && r.height >= 25).then(|| Rect::new(r.x, r.y + 3, r.width, r.height - 4))
}
fn label(buf: &mut Buffer, r: Rect, (x, y): Pt, text: &str, style: Style) {
    let dx = (x * f32::from(r.width)) as u16;
    write(
        buf,
        Rect::new(
            r.x + dx,
            r.y + (y * f32::from(r.height)) as u16,
            r.width - dx,
            1,
        ),
        text,
        style,
    );
}
fn receipt(c: Ctrl) -> String {
    let cap = c.cap();
    let reading = cap.cell(c.minute, c.tune).map_or_else(
        || "NO SAMPLES".to_owned(),
        |s| {
            format!(
                "{:.3e} V^2/Hz   {:+.1} dB   n={}",
                s.psd,
                c.db(s, c.tune),
                s.count
            )
        },
    );
    format!(" {:.3} MHz   {reading}", cap.mhz(c.tune))
}
fn catalog(cap: &Capture) -> String {
    format!(
        "CDAW CATALOG {}-{} UTC",
        cap.utc(cap.catalog_on),
        cap.utc(cap.catalog_off)
    )
}

fn labels(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let cap = c.cap();
    let pal = theme::pal();
    let title = if c.flat {
        "01 / WATERFALL"
    } else {
        "01 / RF TERRAIN"
    };
    label(buf, r, (0.054, 0.035), title, bold(pal.secondary));
    label(buf, r, (0.30, 0.035), &catalog(cap), fg(pal.warn));
    label(
        buf,
        r,
        (0.104, 0.695),
        "03 / TUNED CHANNEL HISTORY",
        bold(pal.secondary),
    );
    label(
        buf,
        r,
        (0.738, 0.65),
        "02 / 1 MIN SPECTRUM",
        bold(pal.secondary),
    );
    if c.flat {
        for (j, y) in [(255, 0.), (192, 0.25), (128, 0.5), (64, 0.75), (0, 1.)] {
            label(
                buf,
                r,
                (0.04, WATERFALL.pt(0., y).1 - 0.019),
                &format!("{:.1}", cap.mhz(j)),
                fg(pal.muted),
            );
        }
        label(buf, r, (0.04, 0.645), "MHz", fg(pal.muted));
    }
    for i in [0, 30, 60, 90, 110] {
        let x = HISTORY.pt(axis(i, MINUTES), 1.).0;
        let x = if i == 110 {
            HISTORY.2 - 5. / f32::from(r.width)
        } else {
            x
        };
        label(buf, r, (x, 0.645), &cap.utc(i), fg(pal.muted));
    }
    for (i, name) in ["MAY 15", "MAY 11"].into_iter().enumerate() {
        label(
            buf,
            r,
            CHIPS.pt((i as f32 + 0.12) / 2., 0.34),
            name,
            bold(if i == c.capture {
                pal.primary
            } else {
                pal.muted
            }),
        );
    }
    let scale = if c.raw {
        "1e-15..1e-11 V^2/Hz"
    } else {
        "0..+18 dB / day BG"
    };
    label(buf, r, (0.742, 0.746), scale, fg(pal.muted));
    label(
        buf,
        r,
        (0.742, 0.82),
        &format!("{} UTC", cap.utc(c.minute)),
        bold(pal.primary),
    );
    label(
        buf,
        r,
        (0.742, 0.89),
        &format!("{:.3} MHz / RAD2", cap.mhz(c.tune)),
        bold(pal.secondary),
    );
    label(
        buf,
        r,
        (0.104, 0.954),
        "UTC / 1 MIN MEDIANS    GAPS = NO SAMPLES",
        fg(pal.muted),
    );
}

thread_local! {
    static FALLBACK_FB: RefCell<PixelFb> = RefCell::new(PixelFb::default());
}

fn panel(buf: &mut Buffer, a: Rect, c: Ctrl, cam: OrbitCamera) {
    let sig = holo::sig_hash(&[
        u64::from(TAG),
        params(c, cam),
        c.minute as u64,
        c.tune as u64,
        u64::from(holo::palette_hash(theme::pal())),
    ]);
    if !kitty::render_panel_raw(a, sig, |f| draw(f, c, cam)) {
        FALLBACK_FB.with_borrow_mut(|fb| {
            fb.resize_no_clear(usize::from(a.width), usize::from(a.height) * 2);
            draw(fb, c, cam);
            fb.present_halfblock(buf, a);
        });
    }
    holo::register_rect(a);
    labels(buf, a, c);
}

fn compact(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let pal = theme::pal();
    write(
        buf,
        row(r, 3),
        &format!(" {}", catalog(c.cap())),
        fg(pal.warn),
    );
    write(
        buf,
        row(r, 4),
        " RAD2 S antenna / before antenna calibration",
        fg(pal.muted),
    );
    write(
        buf,
        row(r, 5),
        " Minute medians / dB relative to daily receiver BG",
        fg(pal.muted),
    );
}

pub fn render_with_ctrl(buf: &mut Buffer, r: Rect, st: &SceneState, ctrl: Ctrl) {
    if r.is_empty() {
        return;
    }
    let c = ctrl.resolved(st.tick);
    let cap = c.cap();
    let pal = theme::pal();
    theme::fill(buf, row(r, 0), pal.bar);
    write(
        buf,
        row(r, 0),
        " SOLAR RADIO REPLAY / NASA WIND/WAVES RAD2",
        bold(pal.secondary),
    );
    let lock = if c.tour.is_some() { "TOUR" } else { "LOCK" };
    let scale = if c.raw {
        "ABSOLUTE PSD"
    } else {
        "RELATIVE TO DAILY BG"
    };
    let view = if c.flat { "2D" } else { "3D" };
    write(
        buf,
        row(r, 1),
        &format!(
            " {} {} UTC / {lock} / {view} / {scale}",
            cap.date,
            cap.utc(c.minute)
        ),
        fg(pal.muted),
    );
    write(buf, row(r, 2), &receipt(c), bold(pal.primary));
    if let Some(a) = canvas(r).filter(|_| !st.ascii && !st.reduced_color) {
        panel(buf, a, c, st.camera);
    } else {
        compact(buf, r, c);
    }
    if r.height >= 8 {
        write(
            buf,
            row(r, r.height - 1),
            " A/D Date  W/S Minute  +/- Tune  F Catalog  V dB/Raw + 3D/2D  T Tour/Lock  Drag 3D",
            fg(pal.muted),
        );
    }
}

pub fn render(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let ctrl = state.tracking.map(|t| t.solar_radio).unwrap_or_default();
    render_with_ctrl(buf, rect, state, ctrl);
}

fn pick_norm(p: Pt) -> Option<Pick> {
    if let Some((x, _)) = CHIPS.hit(p) {
        return Some(Pick::Capture(index(x, CAPTURES.len())));
    }
    if let Some((x, y)) = WATERFALL.hit(p) {
        return Some(Pick::Cell(index(x, MINUTES), index(1. - y, CHANNELS)));
    }
    if let Some((_, y)) = SPECTRUM.hit(p) {
        return Some(Pick::Tune(index(1. - y, CHANNELS)));
    }
    HISTORY.hit(p).map(|(x, _)| Pick::Minute(index(x, MINUTES)))
}
pub(crate) fn pick_at(r: Rect, x: u16, y: u16, c: Ctrl, cam: OrbitCamera) -> Option<Pick> {
    let a = canvas(r)?;
    if !a.contains((x, y).into()) {
        return None;
    }
    let p = (
        axis((x - a.x).into(), a.width.into()),
        axis((y - a.y).into(), a.height.into()),
    );
    if c.is_3d() && p.0 < SPECTRUM.0 && p.1 < HISTORY.1 {
        return Stage::new(cam).pick(c, p, a.height);
    }
    pick_norm(p)
}

/// Controlled hit test at the home orbit. A dragged scene also needs its camera.
#[cfg(test)]
pub fn pick_with_ctrl(rect: Rect, col: u16, row_y: u16, ctrl: Ctrl, tick: u64) -> Option<Pick> {
    pick_at(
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
        .map(|t| t.solar_radio)
        .unwrap_or_default()
        .resolved(state.tick);
    pick_at(rect, col, row_y, ctrl, state.camera)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_counts_channels_and_blackout_are_exact() {
        for (cap, start, samples, missing) in [
            (&CAPTURES[0], 28_596_135, 104_016, 0),
            (&CAPTURES[1], 28_589_820, 96_301, 2_043),
        ] {
            assert_eq!(&cap.bytes()[..4], b"RAD2");
            assert_eq!(
                u16::from_le_bytes(cap.bytes()[4..6].try_into().unwrap()),
                MINUTES as u16
            );
            assert_eq!(
                u16::from_le_bytes(cap.bytes()[6..8].try_into().unwrap()),
                CHANNELS as u16
            );
            assert_eq!(
                i64::from_le_bytes(cap.bytes()[8..16].try_into().unwrap()),
                start
            );
            assert!((cap.mhz(0) - 1.075).abs() < 1e-4);
            assert!((cap.mhz(255) - 13.825).abs() < 1e-4);
            let cells = (0..MINUTES).flat_map(|i| (0..CHANNELS).map(move |j| cap.cell(i, j)));
            assert_eq!(
                cells
                    .clone()
                    .flatten()
                    .map(|s| usize::from(s.count))
                    .sum::<usize>(),
                samples
            );
            assert_eq!(cells.filter(Option::is_none).count(), missing);
        }
        let may11 = &CAPTURES[1];
        assert!((0..CHANNELS).all(|j| may11.cell(10, j).is_none()));
        assert!(may11.cell(14, 0).is_some());
        assert!(may11.cell(14, 255).is_none());
        let may15 = &CAPTURES[0];
        let s = may15.cell(60, 51).unwrap();
        assert_eq!(s.count, 3);
        assert!((s.psd - 7.592774e-14).abs() < 1e-20);
        assert!((may15.cell(68, 43).unwrap().psd - 2.7892585e-14).abs() < 1e-20);
    }

    #[test]
    fn linked_panes_select_actual_bins_and_cancel_tour() {
        let mut c = Ctrl::default();
        let (i, j) = (c.minute, c.tune);
        let (u, v) = (axis(i, MINUTES), 1. - axis(j, CHANNELS));
        assert_eq!(pick_norm(WATERFALL.pt(u, v)), Some(Pick::Cell(i, j)));
        assert_eq!(pick_norm(SPECTRUM.pt(0.5, v)), Some(Pick::Tune(j)));
        assert_eq!(pick_norm(HISTORY.pt(u, 0.5)), Some(Pick::Minute(i)));
        assert_eq!(pick_norm(CHIPS.pt(0.75, 0.5)), Some(Pick::Capture(1)));
        c.action(WidgetOp::Tour, 5);
        assert_eq!(c.resolved(13).minute, i + 1);
        c.action(WidgetOp::Zoom(1), 13);
        assert_eq!((c.minute, c.tune, c.tour), (i + 1, j + 1, None));
        c.action(WidgetOp::View, 13);
        assert!(c.raw);
        c.action(WidgetOp::Verb, 13);
        assert_eq!(c.minute, 22);
    }

    #[test]
    fn cached_draw_changes_with_tour_and_stays_quiet_when_locked() {
        let mut c = Ctrl::default();
        let mut f = PixelFb::default();
        f.resize_no_clear(400, 280);
        draw(&mut f, c, OrbitCamera::default());
        let a = f.rgba.clone();
        draw(&mut f, c.resolved(100), OrbitCamera::default());
        assert_eq!(a, f.rgba);
        c.action(WidgetOp::Tour, 20);
        draw(&mut f, c.resolved(36), OrbitCamera::default());
        assert_ne!(a, f.rgba);
        c.set(Pick::Cell(60, 51), 36);
        draw(&mut f, c, OrbitCamera::default());
        assert_eq!(a, f.rgba);
    }

    #[test]
    fn view_cycles_both_scales_in_each_projection_and_keeps_selection() {
        let mut c = Ctrl::default();
        for (orbit, raw) in [(true, false), (true, true), (false, false), (false, true)] {
            assert_eq!((c.is_3d(), c.raw), (orbit, raw));
            assert_eq!((c.minute, c.tune), (60, 51));
            c.action(WidgetOp::View, 0);
        }
        assert!(c.is_3d() && !c.raw);
        assert_eq!(catalog(c.cap()), "CDAW CATALOG 10:37-11:38 UTC");
        c.action(WidgetOp::Tab(1), 0);
        assert_eq!(catalog(c.cap()), "CDAW CATALOG 01:33-06:29 UTC");
        assert_eq!(catalog_window(c.cap()).1, 1.);
        c.action(WidgetOp::Verb, 0);
        assert_eq!(c.minute, 33);
        c.action(WidgetOp::Item(-1), 0);
        assert_eq!(c.minute, 32);
    }

    #[test]
    fn blackout_stays_dark_in_both_projections() {
        let mut c = Ctrl::default();
        c.set(Pick::Capture(1), 0);
        c.set(Pick::Minute(10), 0);
        assert!(receipt(c).contains("NO SAMPLES"));
        let mut f = PixelFb::default();
        f.resize_clear(600, 320);
        let k = Inks::from_pal(theme::pal());
        let stage = Stage::new(OrbitCamera {
            yaw_off: -0.28,
            ..Default::default()
        });
        chamber(&mut f, stage, c.cap(), k);
        let base = f.rgba.clone();
        f.resize_clear(600, 320);
        terrain(&mut f, c, stage, k);
        let u = axis(c.minute, MINUTES);
        let x = xy(&f, stage.point(u, 0., 0.)).0 as usize;
        for y in 0..f.h {
            let offset = (y * f.w + x) * 4;
            assert_eq!(base[offset..offset + 4], f.rgba[offset..offset + 4]);
        }
        waterfall(&mut f, c, k);
        let (x, y) = xy(&f, WATERFALL.pt(u, 0.5));
        let offset = (y as usize * f.w + x as usize) * 4;
        assert_eq!(f.rgba[offset..offset + 3], k.gap);
    }

    #[test]
    fn orbit_moves_terrain_and_preserves_flat_pixels() {
        let mut c = Ctrl::default();
        let mut f = PixelFb::default();
        f.resize_no_clear(400, 220);
        let home = OrbitCamera::default();
        draw(&mut f, c, home);
        let initial = f.rgba.clone();
        for cam in [
            OrbitCamera {
                yaw_off: -0.60,
                ..home
            },
            OrbitCamera {
                pitch_off: 0.35,
                ..home
            },
        ] {
            draw(&mut f, c, cam);
            assert_ne!(initial, f.rgba);
            let stage = Stage::new(cam);
            let u = axis(c.minute, MINUTES);
            let v = axis(c.tune, CHANNELS);
            let sample = c.cap().cell(c.minute, c.tune).unwrap();
            let crest = stage.point(u, v, c.gain(sample, c.tune));
            assert_eq!(stage.pick(c, crest, 30), Some(Pick::Cell(c.minute, c.tune)));
            assert_eq!(
                stage.floor_pick(stage.point(u, v, 0.)),
                Some(Pick::Cell(c.minute, c.tune))
            );
        }
        c.flat = true;
        draw(&mut f, c, home);
        let flat = f.rgba.clone();
        assert_ne!(initial, flat);
        let mut cam = home;
        cam.drag(9, 8);
        draw(&mut f, c, cam);
        assert_eq!(flat, f.rgba);
    }

    fn text(buf: &Buffer) -> String {
        buf.content.iter().map(|cell| cell.symbol()).collect()
    }

    #[test]
    fn compact_ascii_and_reduced_receipts_are_exact_and_tiny_areas_safe() {
        let snapshots = std::collections::BTreeMap::new();
        let tracking = crate::tracking::Tracking::default();
        let mut state = SceneState::demo_for_test(&snapshots, &tracking);
        for (ascii, reduced, w, h) in [
            (true, false, 110, 30),
            (false, true, 110, 30),
            (false, false, 64, 8),
            (false, false, 10, 5),
            (false, false, 0, 0),
        ] {
            state.ascii = ascii;
            state.reduced_color = reduced;
            let r = Rect::new(2, 3, w, h);
            let mut buf = Buffer::empty(r);
            render(&mut buf, r, &state);
            let output = text(&buf);
            assert!(output.is_ascii());
            assert_eq!(pick(r, 40, 10, &state), None);
            if w >= 64 {
                for reading in [
                    "11:15 UTC",
                    "3.625 MHz",
                    "7.593e-14 V^2/Hz",
                    "+13.3 dB",
                    "n=3",
                ] {
                    assert!(output.contains(reading), "{reading}");
                }
            }
        }
    }

    #[test]
    fn raw_waterfall_renders_above_footer_at_minimum_height() {
        let snapshots = std::collections::BTreeMap::new();
        let tracking = crate::tracking::Tracking::default();
        let state = SceneState::demo_for_test(&snapshots, &tracking);
        let r = Rect::new(1, 2, 88, 25);
        let mut buf = Buffer::empty(r);
        let c = Ctrl {
            flat: true,
            raw: true,
            ..Ctrl::default()
        };
        holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
        render_with_ctrl(&mut buf, r, &state, c);
        let output = text(&buf);
        assert!(output.contains("2D / ABSOLUTE PSD"));
        assert!(output.contains("01 / WATERFALL"));
        assert!(output.contains("1e-15..1e-11 V^2/Hz"));
        assert!(output.contains('▀'));
        let a = canvas(r).unwrap();
        let caption: String = (a.x..a.right())
            .map(|x| buf[(x, a.bottom() - 1)].symbol())
            .collect();
        assert!(caption.contains("UTC / 1 MIN MEDIANS    GAPS = NO SAMPLES"));
    }

    #[test]
    fn controlled_picks_follow_projection_and_linked_panes() {
        let r = Rect::new(2, 3, 120, 29);
        let a = canvas(r).unwrap();
        for flat in [false, true] {
            let c = Ctrl {
                flat,
                raw: true,
                ..Ctrl::default()
            };
            let hit = |x: u16, y: u16| pick_with_ctrl(r, a.x + x, a.y + y, c, 0);
            assert_eq!(hit(94, 1), Some(Pick::Capture(0)));
            assert_eq!(hit(106, 1), Some(Pick::Capture(1)));
            assert_eq!(hit(100, 10), Some(Pick::Tune(106)));
            assert_eq!(hit(48, 20), Some(Pick::Minute(54)));
            assert_eq!(hit(100, 20), None);
            let cell = hit(48, 10);
            assert!(matches!(cell, Some(Pick::Cell(..))));
            assert_eq!(cell == Some(Pick::Cell(54, 106)), flat);
        }
    }

    #[test]
    fn each_theme_has_distinct_kitty_and_halfblock_frames() {
        let snapshots = std::collections::BTreeMap::new();
        let tracking = crate::tracking::Tracking::default();
        let state = SceneState::demo_for_test(&snapshots, &tracking);
        let r = Rect::new(1, 2, 88, 25);
        let mut gpu = Vec::new();
        let mut fallback = Vec::new();
        for id in crate::palette::ThemeId::ALL {
            theme::with_palette(id.palette(), || {
                let mut buf = Buffer::empty(r);
                let caps = kitty::GpuCaps {
                    mode: kitty::GpuMode::KittyDirect,
                    cell_w: 4,
                    cell_h: 8,
                };
                holo::begin_frame(caps, false, false, false);
                render(&mut buf, r, &state);
                holo::skip_rects(|rects| assert_eq!(rects, &[canvas(r).unwrap()]));
                assert!(kitty::has_pending_work());
                let mut bytes = Vec::new();
                kitty::flush_pending(&mut bytes).unwrap();
                assert!(bytes.len() > 1000);
                assert!(!gpu.contains(&bytes));
                gpu.push(bytes);
                holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
                render(&mut buf, r, &state);
                holo::skip_rects(|rects| assert_eq!(rects, &[canvas(r).unwrap()]));
                let pixels: Vec<_> = buf
                    .content
                    .iter()
                    .filter(|cell| cell.symbol() == "▀")
                    .map(|cell| (cell.fg, cell.bg))
                    .collect();
                assert!(pixels.iter().any(|(a, b)| a != b));
                assert!(!fallback.contains(&pixels));
                fallback.push(pixels);
                let output = text(&buf);
                assert!(output.contains("CDAW CATALOG 10:37-11:38 UTC"));
                assert!(output.contains("02 / 1 MIN SPECTRUM"));
            });
        }
    }
}
