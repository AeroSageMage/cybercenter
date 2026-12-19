//! Kepler Q2 PDCSAP photometry, arranged by published transit ephemerides.
use std::sync::OnceLock;

use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty, stage25d,
    },
    keymap::WidgetOp,
    scenes::SceneState,
    theme::{self, BAR, MINT, MUTED, TEAL, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};

pub(crate) const URL: &str = "https://archive.stsci.edu/missions-and-data/kepler";
const DATA: &[u8] = include_bytes!("providers/fixtures/transit/kepler-q2.bin");
const N: usize = 24;
const PLOT: Bounds = Bounds([0.098, 0.135, 0.681, 0.491]);
const STACK: Bounds = Bounds([0.098, 0.638, 0.681, 0.939]);
const TARGETS: [Target; 2] = [
    Target {
        name: "TrES-2 b",
        kic: "11446443",
        lo: -16000.,
        hi: 2500.,
        radius: 0.124,
        impact: 0.818,
        duration: 104.6,
    },
    Target {
        name: "Kepler-10 b",
        kic: "11904151",
        lo: -310.,
        hi: 120.,
        radius: 0.012,
        impact: 0.022,
        duration: 107.8,
    },
];
#[derive(Clone, Copy)]
struct TransitInks {
    cyan: [u8; 3],
    gold: [u8; 3],
    plot_bg: [u8; 3],
    stack_bg: [u8; 3],
    dip_lo: [u8; 3],
    rise_lo: [u8; 3],
    cursor: [u8; 3],
    planet: [u8; 3],
    star_edge: [u8; 3],
    star_core: [u8; 3],
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    std::array::from_fn(|i| (f32::from(a[i]) * (1. - t) + f32::from(b[i]) * t) as u8)
}

impl TransitInks {
    fn from_pal(p: crate::palette::Palette) -> Self {
        let bg = color_rgb(p.night_bg);
        let edge = color_rgb(p.edge);
        let primary = color_rgb(p.primary);
        let warn = color_rgb(p.warn);
        let alert = color_rgb(p.alert);
        let text = color_rgb(p.text);
        Self {
            cyan: primary,
            gold: warn,
            plot_bg: mix_rgb(bg, edge, 0.16),
            stack_bg: mix_rgb(bg, edge, 0.06),
            dip_lo: mix_rgb(bg, edge, 0.28),
            rise_lo: mix_rgb(bg, color_rgb(p.secondary), 0.25),
            cursor: text,
            planet: bg,
            star_edge: mix_rgb(alert, warn, 0.35),
            star_core: mix_rgb(warn, text, 0.55),
        }
    }
}
type Pt = (f32, f32);
type Bins = [Option<Stat>; N];

#[derive(Clone, Copy)]
struct Target {
    name: &'static str,
    kic: &'static str,
    lo: f32,
    hi: f32,
    radius: f32,
    impact: f32,
    duration: f32,
}
#[derive(Clone, Copy, Debug)]
struct Sample {
    minute: f32,
    ppm: f32,
}
#[derive(Clone, Copy, Debug)]
struct Stat {
    ppm: f32,
    count: usize,
}
#[derive(Debug)]
struct Event {
    epoch: f32,
    samples: Vec<Sample>,
    bins: Bins,
}
#[derive(Debug)]
struct Capture {
    events: Vec<Event>,
    folded: Bins,
}

fn number<const N: usize>(s: &mut &[u8]) -> [u8; N] {
    let (a, b) = s.split_at(N);
    *s = b;
    a.try_into().unwrap()
}
fn bin(m: f32) -> usize {
    ((m + 240.) / 20.).floor().clamp(0., (N - 1) as f32) as usize
}
fn mid(i: usize) -> f32 {
    -230. + i as f32 * 20.
}
fn summarize(samples: impl Iterator<Item = Sample>) -> Bins {
    let mut grouped: [Vec<f32>; N] = std::array::from_fn(|_| Vec::new());
    for s in samples {
        grouped[bin(s.minute)].push(s.ppm);
    }
    grouped.map(|mut g| {
        let n = g.len();
        if n == 0 {
            return None;
        }
        g.sort_unstable_by(f32::total_cmp);
        Some(Stat {
            ppm: (g[n / 2] + g[(n - 1) / 2]) / 2.,
            count: n,
        })
    })
}
fn decode(s: &mut &[u8]) -> Capture {
    let len = u32::from_le_bytes(number(s)) as usize;
    let (mut body, rest) = s.split_at(len);
    *s = rest;
    let mut events = Vec::new();
    while !body.is_empty() {
        let epoch = f32::from_le_bytes(number(&mut body));
        let n = u16::from_le_bytes(number(&mut body));
        let samples: Vec<_> = (0..n)
            .map(|_| Sample {
                minute: f32::from(i16::from_le_bytes(number(&mut body))) / 100.,
                ppm: i32::from_le_bytes(number(&mut body)) as f32,
            })
            .collect();
        let bins = summarize(samples.iter().copied());
        events.push(Event {
            epoch,
            samples,
            bins,
        });
    }
    let folded = summarize(events.iter().flat_map(|e| e.samples.iter().copied()));
    Capture { events, folded }
}
fn capture(target: usize) -> &'static Capture {
    static ALL: OnceLock<[Capture; 2]> = OnceLock::new();
    &ALL.get_or_init(|| {
        let mut bytes = &DATA[4..];
        [decode(&mut bytes), decode(&mut bytes)]
    })[target]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pick {
    bin: usize,
    event: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ctrl {
    target: usize,
    event: usize,
    bin: usize,
    single: bool,
    tour: Option<u64>,
}
impl Default for Ctrl {
    fn default() -> Self {
        Self {
            target: 0,
            event: 0,
            bin: 12,
            single: false,
            tour: None,
        }
    }
}
impl Ctrl {
    fn selected(self, tick: u64) -> usize {
        let n = capture(self.target).events.len();
        let advance = self.tour.map_or(0, |start| tick.saturating_sub(start) / 75);
        (self.event + (advance % n as u64) as usize) % n
    }
    pub fn action(&mut self, op: WidgetOp, tick: u64) {
        let event = self.selected(tick);
        let n = capture(self.target).events.len();
        match op {
            WidgetOp::Tab(_) => {
                self.target = 1 - self.target;
                self.event = 0;
                self.tour = None;
            }
            WidgetOp::Item(d) => self.set(
                Pick {
                    bin: self.bin.saturating_add_signed(d.into()).min(N - 1),
                    event: None,
                },
                tick,
            ),
            WidgetOp::Zoom(d) => {
                self.event = event.saturating_add_signed(d.into()).min(n - 1);
                self.tour = None;
                self.single = true;
            }
            WidgetOp::View => self.single = !self.single,
            WidgetOp::Verb => self.set(
                Pick {
                    bin: 12,
                    event: None,
                },
                tick,
            ),
            WidgetOp::Tour => {
                self.event = event;
                self.tour = if self.tour.is_some() {
                    None
                } else {
                    Some(tick)
                };
                self.single = true;
            }
            _ => {}
        }
    }
    pub fn set(&mut self, p: Pick, tick: u64) {
        self.event = p.event.unwrap_or_else(|| self.selected(tick));
        self.bin = p.bin;
        self.single |= p.event.is_some();
        self.tour = None;
    }
    fn stats(self, event: usize) -> &'static Bins {
        let data = capture(self.target);
        if self.single {
            &data.events[event].bins
        } else {
            &data.folded
        }
    }
}
#[derive(Clone, Copy)]
struct Bounds([f32; 4]);
impl Bounds {
    fn pt(self, u: f32, v: f32) -> Pt {
        let [l, t, r, b] = self.0;
        (l + u * (r - l), t + v * (b - t))
    }
    fn norm(self, (x, y): Pt) -> Option<Pt> {
        let [l, t, r, b] = self.0;
        ((l..r).contains(&x) && (t..b).contains(&y))
            .then_some(((x - l) / (r - l), (y - t) / (b - t)))
    }
}
fn px(f: &PixelFb, (x, y): Pt) -> Pt {
    (x * f.w as f32, y * f.h as f32)
}
fn line(f: &mut PixelFb, a: Pt, b: Pt, ink: [u8; 3], opacity: f32) {
    f.line_aa(px(f, a), px(f, b), ink, 0.8, 2.3, opacity, false);
}
fn rect(f: &mut PixelFb, b: Bounds, ink: [u8; 3], opacity: f32) {
    let (x0, y0) = px(f, b.pt(0., 0.));
    let (x1, y1) = px(f, b.pt(1., 1.));
    let x = x0.round() as usize;
    let y = y0.round() as usize;
    f.fill_rect_over(
        x,
        y,
        (x1.round() as usize).saturating_sub(x),
        (y1.round() as usize).saturating_sub(y),
        ink,
        opacity,
    );
}
fn pos(m: f32) -> f32 {
    (m + 240.) / 480.
}
fn flux_y(t: Target, p: f32) -> f32 {
    ((t.hi - p) / (t.hi - t.lo)).clamp(0., 1.)
}
fn point(t: Target, m: f32, p: f32) -> Pt {
    PLOT.pt(pos(m), flux_y(t, p))
}
fn tint(t: Target, ppm: f32, k: TransitInks) -> [u8; 3] {
    let strength = (ppm.abs() / t.lo.abs()).sqrt().clamp(0., 1.);
    let (low, high) = if ppm < 0. {
        (k.dip_lo, k.gold)
    } else {
        (k.rise_lo, k.cyan)
    };
    mix_rgb(low, high, strength)
}
fn grid(f: &mut PixelFb, t: Target, k: TransitInks) {
    rect(f, PLOT, k.plot_bg, 0.62);
    rect(f, STACK, k.stack_bg, 0.85);
    for i in 0..=8 {
        let u = i as f32 / 8.;
        line(
            f,
            PLOT.pt(u, 0.),
            PLOT.pt(u, 1.),
            k.cyan,
            if i == 4 { 0.54 } else { 0.19 },
        );
    }
    let y = flux_y(t, 0.);
    line(f, PLOT.pt(0., y), PLOT.pt(1., y), k.cyan, 0.50);
    for v in [0., 0.25, 0.5, 0.75, 1.] {
        line(f, PLOT.pt(0., v), PLOT.pt(1., v), k.cyan, 0.16);
    }
}
fn raster(f: &mut PixelFb, target: usize, k: TransitInks) {
    let c = capture(target);
    let count = c.events.len() as f32;
    for (j, e) in c.events.iter().enumerate() {
        let v = j as f32 / count;
        let v2 = (j + 1) as f32 / count;
        for (i, s) in e.bins.iter().enumerate() {
            let Some(s) = s else {
                continue;
            };
            let (x, y) = STACK.pt(i as f32 / N as f32, v);
            let (r, b) = STACK.pt((i + 1) as f32 / N as f32, v2);
            rect(
                f,
                Bounds([x, y, r, b]),
                tint(TARGETS[target], s.ppm, k),
                0.86,
            );
        }
    }
    for u in [0., 0.25, 0.5, 0.75, 1.] {
        line(
            f,
            STACK.pt(u, 0.),
            STACK.pt(u, 1.),
            k.cyan,
            if u == 0.5 { 0.67 } else { 0.30 },
        );
    }
}
fn optic(f: &PixelFb) -> (Pt, f32) {
    (
        px(f, (0.824, 0.335)),
        (f.h as f32 * 0.199).min(f.w as f32 * 0.104),
    )
}
fn stellar_disk(f: &mut PixelFb, k: TransitInks) {
    let ((x, y), r) = optic(f);
    for j in ((y - r) as usize)..=((y + r) as usize) {
        for i in ((x - r) as usize)..=((x + r) as usize) {
            let u = (i as f32 + 0.5 - x) / r;
            let v = (j as f32 + 0.5 - y) / r;
            let d = u * u + v * v;
            if d >= 1. {
                continue;
            }
            let z = (1. - d).sqrt();
            let gran = (u * 123. + (v * 80.).sin()).sin() * (v * 107. - u * 26.).cos();
            let heat = (0.35 + 0.60 * z + 0.05 * gran + 0.045 * (v + u)).clamp(0., 1.);
            f.blend_over(
                i,
                j,
                mix_rgb(k.star_edge, k.star_core, heat),
                ((1. - d) * r * 0.65).min(1.),
            );
        }
    }
    f.ring_aa(x, y, r + 0.4, k.gold, 0.9, 8., 0.75, true);
    for rr in [1.10, 1.17] {
        f.ring_aa(x, y, r * rr, k.gold, 0.50, 2.1, 0.22, false);
    }
}
fn silhouette(f: &mut PixelFb, c: Ctrl, k: TransitInks) {
    let ((x, y), r) = optic(f);
    let t = TARGETS[c.target];
    let limb = ((1. + t.radius).powi(2) - t.impact.powi(2)).sqrt();
    let u = (mid(c.bin) * 2. / t.duration * limb).clamp(-1.32, 1.32);
    let x = x + u * r;
    let y = y + t.impact * r;
    let radius = (r * t.radius).max(2.4);
    f.dot_glow(x, y, k.planet, radius, radius + 1., 1., false);
    f.ring_aa(x, y, radius + 2.5, k.cyan, 0.8, 2.2, 0.89, false);
}
fn scatter(f: &mut PixelFb, t: Target, s: Sample, single: bool, k: TransitInks) {
    if !(t.lo..=t.hi).contains(&s.ppm) {
        return;
    }
    let (x, y) = px(f, point(t, s.minute, s.ppm));
    f.dot_glow(
        x,
        y,
        k.cyan,
        if single { 1.65 } else { 0.8 },
        2.4,
        if single { 0.75 } else { 0.35 },
        true,
    );
}
fn curve(f: &mut PixelFb, c: Ctrl, event: usize, k: TransitInks) {
    let t = TARGETS[c.target];
    let data = capture(c.target);
    if c.single {
        for &s in &data.events[event].samples {
            scatter(f, t, s, true, k);
        }
    } else {
        for &s in data.events.iter().flat_map(|e| &e.samples) {
            scatter(f, t, s, false, k);
        }
    }
    let stats = c.stats(event);
    for (i, s) in stats.iter().enumerate() {
        let Some(s) = s else {
            continue;
        };
        let p = point(t, mid(i), s.ppm);
        if i > 0
            && let Some(prev) = stats[i - 1]
        {
            let q = point(t, mid(i - 1), prev.ppm);
            let yz = flux_y(t, 0.);
            f.fill_quad_over(
                [q, p, (p.0, PLOT.pt(0., yz).1), (q.0, PLOT.pt(0., yz).1)].map(|p| px(f, p)),
                k.gold,
                0.17,
            );
            line(f, q, p, k.gold, 0.86);
        }
        let (x, y) = px(f, p);
        f.dot_glow(x, y, k.gold, 1.35, 4.4, 0.93, true);
    }
}
fn cursors(f: &mut PixelFb, c: Ctrl, event: usize, k: TransitInks) {
    let t = TARGETS[c.target];
    let u = pos(mid(c.bin));
    line(f, PLOT.pt(u, 0.), PLOT.pt(u, 1.), k.cursor, 0.58);
    line(f, STACK.pt(u, 0.), STACK.pt(u, 1.), k.cursor, 0.58);
    let count = capture(c.target).events.len() as f32;
    for v in [event as f32 / count, (event + 1) as f32 / count] {
        line(f, STACK.pt(0., v), STACK.pt(1., v), k.cyan, 0.81);
    }
    if let Some(s) = c.stats(event)[c.bin] {
        let (x, y) = px(f, point(t, mid(c.bin), s.ppm));
        f.ring_aa(x, y, 7., k.cyan, 1., 3., 1., false);
    }
}
fn draw(f: &mut PixelFb, c: Ctrl, event: usize) {
    let p = theme::pal();
    let k = TransitInks::from_pal(p);
    let key = BackdropKey {
        tag: 1000,
        w: f.w as u16,
        h: f.h as u16,
        pal_hash: holo::palette_hash(p),
        params: c.target as u64,
    };
    cache::get_or_render(f, key, false, |f| {
        f.fill_bg(color_rgb(p.night_bg));
        grid(f, TARGETS[c.target], k);
        raster(f, c.target, k);
        stellar_disk(f, k);
        stage25d::draw_chamber_frame(f, color_rgb(p.edge), color_rgb(p.primary));
    });
    silhouette(f, c, k);
    curve(f, c, event, k);
    cursors(f, c, event, k);
}
fn area(r: Rect) -> Option<Rect> {
    (r.width >= 90 && r.height >= 26).then(|| Rect::new(r.x, r.y + 2, r.width, r.height - 3))
}
fn label(buf: &mut Buffer, r: Rect, x: f32, y: f32, s: &str, style: Style) {
    let dx = (x * f32::from(r.width)) as u16;
    write(
        buf,
        Rect::new(
            r.x + dx,
            r.y + (y * f32::from(r.height)) as u16,
            r.width - dx,
            1,
        ),
        s,
        style,
    );
}
fn value(c: Ctrl, event: usize) -> String {
    let lo = -240 + 20 * c.bin as i32;
    (match c.stats(event)[c.bin] {
        Some(s) => format!("{:+.0} ppm / n={}", s.ppm, s.count),
        None => "NO CADENCE IN BIN".into(),
    }) + &format!("  [{lo:+}..{:+} min]", lo + 20)
}
fn scope_labels(buf: &mut Buffer, a: Rect, c: Ctrl) {
    let t = TARGETS[c.target];
    let view = if c.single {
        "ONE TRANSIT"
    } else {
        "FOLDED TRANSITS"
    };
    label(
        buf,
        a,
        0.10,
        0.040,
        &format!("{view} / RELATIVE FLUX (ppm)"),
        bold(TEAL),
    );
    label(buf, a, 0.023, 0.125, &format!("{:+.0}", t.hi), fg(MUTED));
    label(buf, a, 0.027, PLOT.pt(0., flux_y(t, 0.)).1, "0", fg(MUTED));
    label(buf, a, 0.016, 0.470, &format!("{:+.0}", t.lo), fg(MUTED));
    label(buf, a, 0.098, 0.516, "-4h", fg(MUTED));
    label(buf, a, 0.353, 0.516, "MIDPOINT", fg(MUTED));
    label(buf, a, 0.651, 0.516, "+4h", fg(MUTED));
    label(
        buf,
        a,
        0.10,
        0.587,
        "EVENT WATERFALL / OLDEST AT TOP",
        bold(TEAL),
    );
    label(buf, a, 0.71, 0.040, "TRANSIT GEOMETRY", bold(TEAL));
    label(buf, a, 0.71, 0.087, "SCHEMATIC / NOT TO SCALE", fg(MUTED));
}
fn reading_labels(buf: &mut Buffer, a: Rect, c: Ctrl, event: usize) {
    let d = capture(c.target);
    let mode = if c.tour.is_some() { "TOUR" } else { "LOCK" };
    label(
        buf,
        a,
        0.71,
        0.560,
        &format!("[{mode}] EVENT {:02}/{:02}", event + 1, d.events.len()),
        bold(TEAL),
    );
    label(
        buf,
        a,
        0.71,
        0.624,
        &format!("MID BKJD {:.4}", d.events[event].epoch),
        fg(MUTED),
    );
    label(
        buf,
        a,
        0.71,
        0.691,
        value(c, event).split("  [").next().unwrap_or_default(),
        bold(MINT),
    );
    label(
        buf,
        a,
        0.71,
        0.759,
        &format!("{:+.0} min bin center", mid(c.bin)),
        fg(MUTED),
    );
    label(buf, a, 0.71, 0.845, "CYAN: CADENCE", fg(MUTED));
    label(buf, a, 0.71, 0.891, "AMBER: BIN MEDIAN", fg(MUTED));
    label(buf, a, 0.71, 0.937, "GAPS: NO CADENCE", fg(MUTED));
}
fn gpu(buf: &mut Buffer, r: Rect, st: &SceneState, c: Ctrl, event: usize) -> bool {
    let Some(a) = area(r).filter(|_| !st.ascii && !st.reduced_color) else {
        return false;
    };
    let sig = holo::sig_hash(&[
        1000,
        c.target as u64,
        event as u64,
        c.bin as u64,
        c.single as u64,
        holo::palette_hash(theme::pal()) as u64,
    ]);
    if !kitty::render_panel_raw(a, sig, |f| draw(f, c, event)) {
        return false;
    }
    holo::register_rect(a);
    scope_labels(buf, a, c);
    reading_labels(buf, a, c, event);
    true
}
fn compact(buf: &mut Buffer, r: Rect, c: Ctrl, event: usize) {
    let d = capture(c.target);
    write(
        buf,
        row(r, 3),
        &format!(
            " {} / EVENT {:02}/{} / BKJD {:.4}",
            if c.single { "SINGLE" } else { "FOLDED" },
            event + 1,
            d.events.len(),
            d.events[event].epoch
        ),
        fg(MUTED),
    );
    write(buf, row(r, 4), &format!(" {}", value(c, event)), bold(MINT));
    write(
        buf,
        row(r, 5),
        " PDCSAP / 20-MIN BIN / VS OUT-OF-TRANSIT MEDIAN",
        fg(MUTED),
    );
}
pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = st.tracking.map(|s| s.transit_lab).unwrap_or_default();
    let event = c.selected(st.tick);
    let t = TARGETS[c.target];
    theme::fill(buf, row(r, 0), BAR);
    write(buf, row(r, 0), " KEPLER TRANSIT LAB", bold(TEAL));
    write(
        buf,
        row(r, 1),
        &format!(" {} / KIC {} / KEPLER Q2 ARCHIVE", t.name, t.kic),
        fg(MUTED),
    );
    if !gpu(buf, r, st, c, event) {
        compact(buf, r, c, event);
    }
    write(
        buf,
        row(r, r.height.saturating_sub(1)),
        " A/D Target  W/S Bin  +/- Event  V Folded/Single  F Center  T Tour",
        fg(MUTED),
    );
}
fn pick_at(c: Ctrl, p: Pt) -> Option<Pick> {
    if let Some((u, v)) = STACK.norm(p) {
        let n = capture(c.target).events.len();
        return Some(Pick {
            bin: (u * N as f32) as usize,
            event: Some((v * n as f32) as usize),
        });
    }
    PLOT.norm(p).map(|(u, _)| Pick {
        bin: (u * N as f32) as usize,
        event: None,
    })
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
    pick_at(st.tracking.map(|s| s.transit_lab).unwrap_or_default(), p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_has_measured_unequal_dips_and_no_invented_cadences() {
        assert_eq!(&DATA[..4], b"KTR1");
        for (target, limit) in [(0, -10000.), (1, -75.)] {
            let d = capture(target);
            assert!(d.events.len() > 20);
            assert!(d.events.windows(2).all(|e| e[0].epoch < e[1].epoch));
            assert!(d.folded[12].unwrap().ppm < limit);
            assert!(d.events.iter().any(|e| e.bins.iter().any(Option::is_none)));
            for e in &d.events {
                assert_eq!(
                    e.samples.len(),
                    e.bins.iter().flatten().map(|b| b.count).sum::<usize>()
                );
            }
        }
    }
    #[test]
    fn chart_and_waterfall_lock_the_selected_measurement() {
        let mut c = Ctrl::default();
        c.action(WidgetOp::Tour, 75);
        assert_eq!(c.selected(150), 1);
        let p = pick_at(c, STACK.pt(0.71, 0.71)).unwrap();
        c.set(p, 150);
        assert!(c.single);
        assert_eq!(c.selected(500), p.event.unwrap());
        assert_eq!(c.bin, 17);
        assert!(c.tour.is_none());
        let q = pick_at(c, PLOT.pt(0.1, 0.9)).unwrap();
        c.set(q, 500);
        assert_eq!(c.bin, 2);
        assert_eq!(c.event, p.event.unwrap());
    }
}
