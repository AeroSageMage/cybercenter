//! Time-matched NOAA SPURS drifters and independent, daily satellite altimetry.
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty, stage25d,
    },
    keymap::WidgetOp,
    providers::{DrifterFix, DrifterTrack, drifters_reference_2012},
    scenes::SceneState,
    theme::{self, AMBER, BAR, MINT, MUTED, TEAL, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use std::{io::Read, sync::OnceLock};

pub(crate) const SOURCE: &str = "https://oceanwatch.pifsc.noaa.gov/erddap/griddap/noaa_sla_dt.html";
const Z: &[u8] = include_bytes!("providers/fixtures/drifters/spurs-grid.zlib");
const DAYS: usize = 14;
const W: usize = 40;
const H: usize = 32;
const START: u64 = 1_348_272_000;
const DAY: u64 = 86_400;
const MAP: Box2 = Box2([0.071, 0.122, 0.595, 0.723]);
const STRIP: Box2 = Box2([0.071, 0.817, 0.938, 0.933]);
#[derive(Clone, Copy)]
struct SpursInks {
    buoy: Ink,
    sat: Ink,
    arrow: Ink,
    box_hi: Ink,
    stops: [Ink; 5],
}

fn mix_ink(a: Ink, b: Ink, t: f32) -> Ink {
    std::array::from_fn(|j| (f32::from(a[j]) * (1. - t) + f32::from(b[j]) * t) as u8)
}

impl SpursInks {
    fn from_pal(p: crate::palette::Palette) -> Self {
        let bg = color_rgb(p.night_bg);
        let edge = color_rgb(p.edge);
        let sec = color_rgb(p.secondary);
        let pri = color_rgb(p.primary);
        let warn = color_rgb(p.warn);
        let text = color_rgb(p.text);
        Self {
            buoy: pri,
            sat: warn,
            arrow: mix_ink(pri, text, 0.55),
            box_hi: text,
            stops: [
                mix_ink(bg, edge, 0.25),
                mix_ink(edge, sec, 0.48),
                sec,
                mix_ink(sec, pri, 0.62),
                mix_ink(pri, warn, 0.72),
            ],
        }
    }
}
const ORDER: &[&str] = &["36300", "37658", "37663", "37702"];
type Pt = (f32, f32);
type Ink = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Cell(usize, usize),
    Day(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ctrl {
    day: usize,
    buoy: usize,
    cell: Option<(usize, usize)>,
    tour: Option<u64>,
}
impl Default for Ctrl {
    fn default() -> Self {
        Self {
            day: 1,
            buoy: 1,
            cell: None,
            tour: None,
        }
    }
}
impl Ctrl {
    fn day(self, tick: u64) -> usize {
        (self.day
            + self
                .tour
                .map_or(0, |s| (tick.saturating_sub(s) / 75 % DAYS as u64) as usize))
            % DAYS
    }
    pub(crate) fn action(&mut self, op: WidgetOp, tick: u64) {
        let d = self.day(tick);
        match op {
            WidgetOp::Tab(n) => {
                self.buoy =
                    (self.buoy as isize + isize::from(n)).rem_euclid(ORDER.len() as isize) as usize;
                self.cell = None;
            }
            WidgetOp::Item(n) => self.pick(
                Pick::Day(d.saturating_add_signed(n.into()).min(DAYS - 1)),
                tick,
            ),
            WidgetOp::Zoom(n) => self.pick(
                Pick::Day(d.saturating_add_signed(isize::from(n) * 7).min(DAYS - 1)),
                tick,
            ),
            WidgetOp::Verb => {
                self.buoy = 1;
                self.cell = None;
                self.pick(Pick::Day(if d == 1 { 12 } else { 1 }), tick);
            }
            WidgetOp::Tour => {
                self.day = d;
                self.tour = self.tour.is_none().then_some(tick);
            }
            _ => {}
        }
    }
    pub(crate) fn pick(&mut self, p: Pick, tick: u64) {
        self.day = self.day(tick);
        self.tour = None;
        match p {
            Pick::Cell(x, y) => self.cell = Some((x, y)),
            Pick::Day(d) => self.day = d.min(DAYS - 1),
        }
    }
}
#[derive(Clone, Copy, Debug)]
struct Sample {
    cm: f32,
    e: f64,
    n: f64,
}
fn grid() -> &'static [u8] {
    static GRID: OnceLock<Box<[u8]>> = OnceLock::new();
    GRID.get_or_init(|| {
        let mut b = Vec::with_capacity(4 + DAYS * W * H * 6);
        flate2::read::ZlibDecoder::new(Z)
            .read_to_end(&mut b)
            .expect("checked archive");
        assert_eq!(b.len(), 4 + DAYS * W * H * 6);
        assert_eq!(&b[..4], b"SLA1");
        b.into_boxed_slice()
    })
}
fn sample(d: usize, x: usize, y: usize) -> Sample {
    let i = 4 + 6 * ((d * H + y) * W + x);
    let raw = &grid()[i..i + 6];
    let at = |j| i16::from_le_bytes([raw[j], raw[j + 1]]);
    Sample {
        cm: f32::from(at(0)) / 100.,
        e: f64::from(at(2)) / 10000.,
        n: f64::from(at(4)) / 10000.,
    }
}
fn cell(f: DrifterFix) -> Option<(usize, usize)> {
    let y = (f.lat - 21.) * 4.;
    let x = (f.lon.rem_euclid(360.) - 319.) * 4.;
    ((0. ..W as f64).contains(&x) && (0. ..H as f64).contains(&y))
        .then_some((x as usize, y as usize))
}
fn on_day(f: DrifterFix, d: usize) -> bool {
    ((START + d as u64 * DAY)..(START + (d + 1) as u64 * DAY)).contains(&f.utc)
}
#[derive(Clone, Copy, Debug, Default)]
struct Pair {
    buoy: [f64; 2],
    sat: [f64; 2],
    hours: u8,
}
impl Pair {
    fn angle(self) -> Option<f64> {
        let [x, y] = self.buoy;
        let [u, v] = self.sat;
        let mag = x.hypot(y) * u.hypot(v);
        if x.hypot(y) < 0.02 || u.hypot(v) < 0.02 {
            return None;
        }
        Some(((x * u + y * v) / mag).clamp(-1., 1.).acos().to_degrees())
    }
}
fn pairs(track: &DrifterTrack, d: usize) -> Pair {
    let mut p = Pair::default();
    for f in track.fixes.iter().filter(|q| on_day(**q, d)) {
        let (Some(e), Some(n), Some((x, y))) = (f.ve_ms, f.vn_ms, cell(*f)) else {
            continue;
        };
        let s = sample(d, x, y);
        p.buoy[0] += e;
        p.buoy[1] += n;
        p.sat[0] += s.e;
        p.sat[1] += s.n;
        p.hours += 1;
    }
    if p.hours > 0 {
        for v in p.buoy.iter_mut().chain(&mut p.sat) {
            *v /= f64::from(p.hours);
        }
    }
    p
}
fn date(d: usize) -> String {
    let s = if d < 9 {
        ("SEP", 22 + d)
    } else {
        ("OCT", d - 8)
    };
    format!("{} {:02}", s.0, s.1)
}
#[derive(Clone, Copy)]
struct Box2([f32; 4]);
impl Box2 {
    fn at(self, u: f32, v: f32) -> Pt {
        let [l, t, r, b] = self.0;
        (l + (r - l) * u, t + (b - t) * v)
    }
    fn within(self, (x, y): Pt) -> Option<Pt> {
        let [l, t, r, b] = self.0;
        ((l..r).contains(&x) && (t..b).contains(&y))
            .then_some(((x - l) / (r - l), (y - t) / (b - t)))
    }
}
fn geo(f: DrifterFix) -> Pt {
    MAP.at(
        ((f.lon.rem_euclid(360.) - 319.) / 10.) as f32,
        ((29. - f.lat) / 8.) as f32,
    )
}
fn px(f: &PixelFb, (x, y): Pt) -> Pt {
    (x * f.w as f32, y * f.h as f32)
}
fn line(f: &mut PixelFb, a: Pt, b: Pt, ink: Ink, opacity: f32) {
    f.line_aa(px(f, a), px(f, b), ink, 0.85, 2.2, opacity, false);
}
fn rect(f: &mut PixelFb, b: Box2, ink: Ink, alpha: f32) {
    let (x, y) = px(f, b.at(0., 0.));
    let (r, b) = px(f, b.at(1., 1.));
    let (x, y, r, b) = (
        x.round() as usize,
        y.round() as usize,
        r.round() as usize,
        b.round() as usize,
    );
    f.fill_rect_over(x, y, r.saturating_sub(x), b.saturating_sub(y), ink, alpha);
}
fn arrow(f: &mut PixelFb, (x, y): Pt, (dx, dy): Pt, color: Ink, alpha: f32) {
    let n = dx.hypot(dy);
    if n < 1.5 {
        return;
    }
    let (u, v) = (dx / n, dy / n);
    let h = (n * 0.32).clamp(1.5, 8.);
    let end = (x + dx, y + dy);
    let head = (end.0 - u * h, end.1 - v * h);
    f.line_aa((x, y), end, color, 0.8, 2.6, alpha, false);
    for k in [-0.55, 0.55] {
        f.line_aa(
            (head.0 - v * h * k, head.1 + u * h * k),
            end,
            color,
            0.8,
            2.3,
            alpha,
            false,
        );
    }
}
fn shades(k: SpursInks, cm: f32) -> Ink {
    let s = ((cm + 2.) / 20. * 4.).clamp(0., 3.999);
    let i = s.floor() as usize;
    let t = s.fract();
    mix_ink(k.stops[i], k.stops[i + 1], t)
}
fn heatmap(f: &mut PixelFb, d: usize, k: SpursInks) {
    for row in 0..H {
        for x in 0..W {
            let a = MAP.at(x as f32 / W as f32, row as f32 / H as f32);
            let b = MAP.at((x + 1) as f32 / W as f32, (row + 1) as f32 / H as f32);
            let s = sample(d, x, H - 1 - row);
            rect(f, Box2([a.0, a.1, b.0, b.1]), shades(k, s.cm), 0.90);
        }
    }
    for i in 0..=8 {
        let t = i as f32 / 8.;
        line(f, MAP.at(t, 0.), MAP.at(t, 1.), k.buoy, 0.18);
        line(f, MAP.at(0., t), MAP.at(1., t), k.buoy, 0.18);
    }
}
fn currents(f: &mut PixelFb, d: usize, k: SpursInks) {
    for y in (2..H).step_by(4) {
        for x in (2..W).step_by(4) {
            let a = sample(d, x, y);
            let p = px(
                f,
                MAP.at(
                    (x as f32 + 0.5) / W as f32,
                    1. - (y as f32 + 0.5) / H as f32,
                ),
            );
            let q = (a.e as f32 * 92., -a.n as f32 * 92.);
            arrow(f, (p.0 - q.0 * 0.5, p.1 - q.1 * 0.5), q, k.arrow, 0.77);
        }
    }
}
fn compass(f: &PixelFb) -> (Pt, f32) {
    (
        px(f, (0.794, 0.361)),
        (f.h as f32 * 0.191).min(f.w as f32 * 0.119),
    )
}
fn compass_back(f: &mut PixelFb, k: SpursInks) {
    let ((x, y), r) = compass(f);
    for a in [0.25, 0.5, 0.75, 1.] {
        f.ring_aa(x, y, r * a, k.buoy, 0.7, 2.8, 0.30, false);
    }
    for (x1, y1, x2, y2) in [(x - r, y, x + r, y), (x, y - r, x, y + r)] {
        f.line_aa((x1, y1), (x2, y2), k.buoy, 0.73, 2., 0.32, false);
    }
    f.dot_glow(x, y, k.arrow, 1.25, 3.0, 0.9, false);
}
fn base(f: &mut PixelFb, d: usize, k: SpursInks) {
    let p = theme::pal();
    f.fill_bg(color_rgb(p.night_bg));
    heatmap(f, d, k);
    currents(f, d, k);
    compass_back(f, k);
    for i in 0..40 {
        let x = 0.43 + i as f32 * 0.0041;
        rect(
            f,
            Box2([x, 0.053, x + 0.0042, 0.064]),
            shades(k, -2. + i as f32 * 0.5),
            1.,
        );
    }
    stage25d::draw_chamber_frame(f, color_rgb(p.edge), color_rgb(p.primary));
}
fn track(f: &mut PixelFb, t: &DrifterTrack, d: usize, k: SpursInks) {
    for w in t.fixes.windows(2) {
        let [a, b] = [w[0], w[1]];
        if b.utc - a.utc != 3600 {
            continue;
        }
        let [p, q] = [geo(a), geo(b)];
        let active = on_day(a, d) && on_day(b, d);
        line(f, p, q, k.buoy, if active { 0.95 } else { 0.28 });
        if active {
            let (x, y) = px(f, q);
            f.dot_glow(x, y, k.buoy, 1.0, 3.0, 0.64, true);
        }
    }
    if let Some(q) = t.fixes.iter().find(|p| on_day(**p, d)) {
        let (x, y) = px(f, geo(*q));
        f.ring_aa(x, y, 6., k.buoy, 0.8, 3.1, 1., false);
    }
}
fn selection(t: &DrifterTrack, c: Ctrl, d: usize) -> Option<(usize, usize)> {
    c.cell.or_else(|| {
        t.fixes
            .iter()
            .find(|p| on_day(**p, d))
            .and_then(|p| cell(*p))
    })
}
fn cell_box(f: &mut PixelFb, (x, y): (usize, usize), k: SpursInks) {
    let (u, v) = (x as f32 / W as f32, 1. - (y + 1) as f32 / H as f32);
    let [a, b, c, d] = [
        MAP.at(u, v),
        MAP.at(u + 1. / W as f32, v),
        MAP.at(u + 1. / W as f32, v + 1. / H as f32),
        MAP.at(u, v + 1. / H as f32),
    ];
    for (from, to) in [(a, b), (b, c), (c, d), (d, a)] {
        line(f, from, to, k.box_hi, 0.96);
    }
}
fn vectors(f: &mut PixelFb, p: Pair, k: SpursInks) {
    let (c, r) = compass(f);
    for (v, color) in [(p.buoy, k.buoy), (p.sat, k.sat)] {
        let q = (v[0] as f32 / 0.25 * r, -v[1] as f32 / 0.25 * r);
        arrow(f, c, q, color, 1.);
        f.dot_glow(c.0 + q.0, c.1 + q.1, color, 2.1, 5., 0.9, true);
    }
}
fn timeline(f: &mut PixelFb, t: &DrifterTrack, day: usize, k: SpursInks) {
    for i in 0..DAYS {
        let (u, v) = (i as f32 / DAYS as f32, (i + 1) as f32 / DAYS as f32);
        let (x, y) = STRIP.at(u, 0.);
        let (r, b) = STRIP.at(v, 1.);
        let alpha = if day == i { 0.59 } else { 0.19 };
        rect(f, Box2([x, y, r, b]), k.buoy, alpha);
        if let Some(deg) = pairs(t, i).angle() {
            let top = b - (b - y) * (deg as f32 / 180.);
            rect(f, Box2([x + 0.002, top, r - 0.002, b]), k.sat, 0.82);
        }
        line(f, (r, y), (r, b), k.buoy, 0.33);
    }
}
fn draw(f: &mut PixelFb, t: &DrifterTrack, c: Ctrl, d: usize, p: Pair) {
    let pal = theme::pal();
    let k = SpursInks::from_pal(pal);
    let key = BackdropKey {
        tag: 1001,
        w: f.w as u16,
        h: f.h as u16,
        pal_hash: holo::palette_hash(pal),
        params: d as u64,
    };
    cache::get_or_render(f, key, false, |f| base(f, d, k));
    track(f, t, d, k);
    if let Some(cell) = selection(t, c, d) {
        cell_box(f, cell, k);
    }
    vectors(f, p, k);
    timeline(f, t, d, k);
}
fn area(r: Rect) -> Option<Rect> {
    (r.width >= 90 && r.height >= 26).then(|| Rect::new(r.x, r.y + 2, r.width, r.height - 3))
}
fn text(buf: &mut Buffer, a: Rect, x: f32, y: f32, s: &str, style: Style) {
    let dx = (x * f32::from(a.width)) as u16;
    write(
        buf,
        Rect::new(
            a.x + dx,
            a.y + (y * f32::from(a.height)) as u16,
            a.width - dx,
            1,
        ),
        s,
        style,
    );
}
fn angle(p: Pair) -> String {
    p.angle()
        .map_or("HEADING UNDEFINED".into(), |v| format!("{v:.0} DEG APART"))
}
fn metric([e, n]: [f64; 2]) -> String {
    format!("{e:+.3}E {n:+.3}N")
}
fn map_labels(buf: &mut Buffer, a: Rect, t: &DrifterTrack, c: Ctrl, d: usize) {
    text(buf, a, 0.071, 0.044, "SEA LEVEL ANOMALY (cm)", bold(TEAL));
    text(
        buf,
        a,
        0.071,
        0.088,
        "ARROWS: DAILY GEOSTROPHIC ESTIMATE",
        fg(MUTED),
    );
    text(buf, a, 0.39, 0.044, "-2", fg(MUTED));
    text(buf, a, 0.603, 0.044, "18", fg(MUTED));
    text(buf, a, 0.019, 0.122, "29N", fg(MUTED));
    text(buf, a, 0.019, 0.721, "21N", fg(MUTED));
    text(buf, a, 0.071, 0.755, "41W", fg(MUTED));
    text(buf, a, 0.563, 0.755, "31W", fg(MUTED));
    if let Some((x, y)) = selection(t, c, d) {
        let s = sample(d, x, y);
        text(
            buf,
            a,
            0.167,
            0.755,
            &format!(
                "CELL {:.3} N {:.3} W  /  {:.1} cm",
                21.125 + y as f32 * 0.25,
                40.875 - x as f32 * 0.25,
                s.cm
            ),
            fg(MUTED),
        );
        text(
            buf,
            a,
            0.647,
            0.723,
            &format!("CELL U/V {} m/s", metric([s.e, s.n])),
            fg(MUTED),
        );
    }
}
fn labels(buf: &mut Buffer, a: Rect, t: &DrifterTrack, c: Ctrl, d: usize, p: Pair) {
    map_labels(buf, a, t, c, d);
    text(buf, a, 0.647, 0.044, "DAILY VECTOR PAIR (m/s)", bold(TEAL));
    text(buf, a, 0.785, 0.115, "N", fg(MUTED));
    text(buf, a, 0.918, 0.341, "E", fg(MUTED));
    text(buf, a, 0.653, 0.566, "RIM = 0.25 m/s", fg(MUTED));
    text(
        buf,
        a,
        0.647,
        0.611,
        &format!("BUOY {} m/s", metric(p.buoy)),
        bold(MINT),
    );
    text(
        buf,
        a,
        0.647,
        0.657,
        &format!("SAT  {} m/s", metric(p.sat)),
        bold(AMBER),
    );
    text(
        buf,
        a,
        0.647,
        0.774,
        &format!("{} / n={}", angle(p), p.hours),
        bold(TEAL),
    );
    text(
        buf,
        a,
        0.071,
        0.800,
        "HEADING DIFFERENCE / 0-180 DEG",
        fg(MUTED),
    );
    text(buf, a, 0.071, 0.949, "SEP 22", fg(MUTED));
    text(buf, a, 0.875, 0.949, "OCT 05", fg(MUTED));
}
fn compact(buf: &mut Buffer, r: Rect, p: Pair) {
    write(
        buf,
        row(r, 3),
        &format!(" BUOY {} m/s", metric(p.buoy)),
        bold(MINT),
    );
    write(
        buf,
        row(r, 4),
        &format!(" SAT  {} m/s", metric(p.sat)),
        bold(AMBER),
    );
    write(
        buf,
        row(r, 5),
        &format!(" {} / {} PAIRED HOURS", angle(p), p.hours),
        bold(TEAL),
    );
    write(
        buf,
        row(r, 6),
        " DAILY GEOSTROPHIC GRID / 0.25 DEG",
        fg(MUTED),
    );
}
pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState, c: Ctrl) {
    let d = c.day(st.tick);
    let arr = drifters_reference_2012();
    let t = &arr.tracks[c.buoy];
    let p = pairs(t, d);
    theme::fill(buf, row(r, 0), BAR);
    write(buf, row(r, 0), " SPURS CURRENT COMPARISON", bold(TEAL));
    let mode = if c.tour.is_some() { "TOUR" } else { "LOCK" };
    write(
        buf,
        row(r, 1),
        &format!(" {} 2012 / BUOY {} / NOAA ARCHIVE [{mode}]", date(d), t.id),
        fg(MUTED),
    );
    if !gpu(buf, r, st, t, c, d, p) {
        compact(buf, r, p);
    }
    write(
        buf,
        row(r, r.height.saturating_sub(1)),
        " A/D Buoy  W/S Day  +/- Week  F Contrast  T Tour  V Exit",
        fg(MUTED),
    );
}
fn gpu(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    t: &DrifterTrack,
    c: Ctrl,
    d: usize,
    p: Pair,
) -> bool {
    let Some(a) = area(r).filter(|_| !st.ascii && !st.reduced_color) else {
        return false;
    };
    let cell = c.cell.map_or(0, |(x, y)| 1 + (x + W * y) as u64);
    let sig = holo::sig_hash(&[
        1001,
        d as u64,
        c.buoy as u64,
        cell,
        holo::palette_hash(theme::pal()) as u64,
    ]);
    if !kitty::render_panel_raw(a, sig, |f| draw(f, t, c, d, p)) {
        return false;
    }
    holo::register_rect(a);
    labels(buf, a, t, c, d, p);
    true
}
fn at(p: Pt) -> Option<Pick> {
    if let Some((u, v)) = MAP.within(p) {
        return Some(Pick::Cell(
            (u * W as f32) as usize,
            H - 1 - (v * H as f32) as usize,
        ));
    }
    STRIP
        .within(p)
        .map(|(u, _)| Pick::Day((u * DAYS as f32) as usize))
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
    at((
        (f32::from(x - a.x) + 0.5) / f32::from(a.width),
        (f32::from(y - a.y) + 0.5) / f32::from(a.height),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_grid_and_matched_angles_follow_exact_observations() {
        let v = sample(0, 0, 0);
        assert!((v.cm - 3.52).abs() < 0.001 && (v.e + 0.0262).abs() < 1e-8);
        let a = drifters_reference_2012();
        assert_eq!(
            a.tracks.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ORDER
        );
        let t = &a.tracks[1];
        assert_eq!(pairs(t, 1).hours, 24);
        assert!((pairs(t, 1).angle().unwrap() - 109.).abs() < 1.);
        assert!((pairs(t, 12).angle().unwrap() - 9.).abs() < 1.);
        let all: u16 = a
            .tracks
            .iter()
            .map(|t| (0..DAYS).map(|d| u16::from(pairs(t, d).hours)).sum::<u16>())
            .sum();
        assert_eq!(all, 1329);
    }
    #[test]
    fn comparison_controls_pin_geography_and_timeline_independently() {
        let mut c = Ctrl::default();
        c.pick(at(MAP.at(0.512, 0.018)).unwrap(), 0);
        assert_eq!(c.cell, Some((20, 31)));
        c.pick(at(STRIP.at(0.9, 0.75)).unwrap(), 0);
        assert_eq!(c.day, 12);
        assert_eq!(c.cell, Some((20, 31)));
        c.action(WidgetOp::Tour, 0);
        assert_eq!(c.day(75), 13);
        c.action(WidgetOp::Verb, 75);
        assert_eq!(c.day(300), 1);
        assert_eq!(c.cell, None);
    }
}
