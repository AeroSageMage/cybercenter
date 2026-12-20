//! Inspect observed offshore buoy spectra in an opt-in archive deck.

use crate::wave_spectrum_data as data;
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty, stage25d,
    },
    input::OrbitCamera,
    keymap::WidgetOp,
    palette::Palette,
    scenes::SceneState,
    theme::{self, bold, fg, row, write},
};
use data::{N, bins, captures, edges};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use stage25d::lerp_rgb;

#[allow(dead_code)] // Station link for the scene host.
pub(crate) const URL: &str = "https://www.ndbc.noaa.gov/station_page.php?station=46026";
const TAG: u16 = 1007;
type Pt = (f32, f32);
type Ink = [u8; 3];
#[derive(Clone, Copy)]
struct Inks {
    night: Ink,
    glass: Ink,
    floor: Ink,
    edge: Ink,
    grid: Ink,
    active: Ink,
    swell: Ink,
    wind: Ink,
    cut: Ink,
    ramp: [Ink; 5],
}

impl Inks {
    fn from_pal(p: Palette) -> Self {
        let night = color_rgb(p.night_bg);
        let edge = color_rgb(p.edge);
        let primary = color_rgb(p.primary);
        let secondary = color_rgb(p.secondary);
        let warn = color_rgb(p.warn);
        let text = color_rgb(p.text);
        Self {
            night,
            glass: lerp_rgb(night, edge, 0.16),
            floor: lerp_rgb(night, secondary, 0.16),
            edge,
            grid: lerp_rgb(edge, secondary, 0.65),
            active: lerp_rgb(primary, text, 0.65),
            swell: secondary,
            wind: warn,
            cut: color_rgb(p.alert),
            ramp: [
                night,
                secondary,
                primary,
                warn,
                lerp_rgb(color_rgb(p.alert), text, 0.72),
            ],
        }
    }

    fn heat(self, q: f32) -> Ink {
        let t = q.clamp(0., 1.) * 4.;
        let i = (t as usize).min(3);
        lerp_rgb(self.ramp[i], self.ramp[i + 1], t - i as f32)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pick {
    Capture(usize),
    Bin(usize),
    Sample(usize, usize),
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ctrl {
    capture: usize,
    index: usize,
    bin: usize,
    linear: bool,
    flat: bool,
    tour: Option<u64>,
}
impl Default for Ctrl {
    fn default() -> Self {
        let (i, j) = Self::reference(1);
        Self {
            capture: 1,
            index: i,
            bin: j,
            linear: false,
            flat: false,
            tour: None,
        }
    }
}
impl Ctrl {
    pub(crate) fn is_3d(self) -> bool {
        !self.flat
    }

    fn params(self, cam: OrbitCamera) -> u64 {
        let angles = if self.is_3d() { cam_key(cam) } else { 0 };
        (angles << 3)
            | ((self.flat as u64) << 2)
            | ((self.linear as u64) << 1)
            | self.capture as u64
    }

    fn time(self) -> f32 {
        f32::from(self.frame().minute) / f32::from(self.cap().span)
    }

    fn cap(self) -> &'static data::Capture {
        &captures()[self.capture]
    }
    fn frame(self) -> &'static data::Frame {
        &self.cap().frames[self.index]
    }
    fn reference(i: usize) -> (usize, usize) {
        let c = &captures()[i];
        (c.reference, c.frames[c.reference].peak_bin().unwrap_or(0))
    }
    fn resolved(self, tick: u64) -> Self {
        self.tour.map_or(self, |start| Self {
            index: (self.index
                + ((tick.saturating_sub(start) / 9) % self.cap().frames.len() as u64) as usize)
                % self.cap().frames.len(),
            ..self
        })
    }
    pub fn set(&mut self, pick: Pick, tick: u64) {
        *self = self.resolved(tick);
        self.tour = None;
        match pick {
            Pick::Capture(i) => {
                self.capture = i.min(1);
                (self.index, self.bin) = Self::reference(self.capture);
            }
            Pick::Bin(i) => self.bin = i.min(N - 1),
            Pick::Sample(i, bin) => {
                self.index = i.min(self.cap().frames.len() - 1);
                self.bin = bin.min(N - 1);
            }
        }
    }
    #[allow(dead_code)] // Called by the host input dispatcher.
    pub fn action(&mut self, op: WidgetOp, tick: u64) {
        let c = self.resolved(tick);
        match op {
            WidgetOp::Tab(d) => self.set(
                Pick::Capture((c.capture as i16 + i16::from(d)).rem_euclid(2) as usize),
                tick,
            ),
            WidgetOp::Item(d) => self.set(
                Pick::Sample(c.index.saturating_add_signed(d.into()), c.bin),
                tick,
            ),
            WidgetOp::Zoom(d) => self.set(Pick::Bin(c.bin.saturating_add_signed(d.into())), tick),
            WidgetOp::View => {
                self.flat ^= self.linear;
                self.linear = !self.linear;
            }
            WidgetOp::Tour => {
                *self = c;
                self.tour = self.tour.is_none().then_some(tick);
            }
            WidgetOp::Verb => {
                self.set(Pick::Bin(c.frame().peak_bin().unwrap_or(c.bin)), tick);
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

fn px(f: &PixelFb, p: Pt) -> Pt {
    (p.0 * f.w as f32, p.1 * f.h as f32)
}

fn scale(f: &PixelFb) -> f32 {
    (f.h as f32 / 400.).clamp(0.22, 1.4)
}

fn line(f: &mut PixelFb, a: Pt, b: Pt, color: Ink, alpha: f32) {
    let s = scale(f);
    f.line_aa(px(f, a), px(f, b), color, 0.78 * s, 2.65 * s, alpha, false);
}

fn fill(f: &mut PixelFb, p: Pane, color: Ink, alpha: f32) {
    let (x, y) = px(f, p.pt(0., 0.));
    let (r, b) = px(f, p.pt(1., 1.));
    let x = x.round() as usize;
    let y = y.round() as usize;
    f.fill_rect_over(
        x,
        y,
        (r.round() as usize).saturating_sub(x),
        (b.round() as usize).saturating_sub(y),
        color,
        alpha,
    );
}

fn glow(f: &mut PixelFb, p: Pt, color: Ink, radius: f32) {
    let (x, y) = px(f, p);
    let r = radius * scale(f);
    f.dot_glow(x, y, color, r, 3.5 * r, 0.95, false);
}

fn beacon(f: &mut PixelFb, p: Pt, color: Ink) {
    glow(f, p, color, 2.);
    let (x, y) = px(f, p);
    let s = scale(f);
    f.ring_aa(x, y, 6. * s, color, s, 2.65 * s, 0.92, false);
}

fn canvas(r: Rect) -> Option<Rect> {
    (r.width >= 88 && r.height >= 25).then(|| Rect::new(r.x, r.y + 2, r.width, r.height - 3))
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

const MAP: Pane = Pane(0.083, 0.106, 0.704, 0.45);
const STAGE: Pane = Pane(0.036, 0.096, 0.711, 0.45);
const TIME: Pane = Pane(0.083, 0.456, 0.704, 0.503);
const PLOT: Pane = Pane(0.083, 0.636, 0.704, 0.884);
const RAIL: Pane = Pane(0.73, 0.05, 0.984, 0.95);
const CHIPS: Pane = Pane(0.745, 0.848, 0.969, 0.927);
const MAX_DENSITY: f32 = 90.;

fn hz_u(hz: f32) -> f32 {
    let e = edges();
    (hz / e[0]).ln() / (e[N] / e[0]).ln()
}
fn u_hz(u: f32) -> f32 {
    let e = edges();
    e[0] * (e[N] / e[0]).powf(u)
}
fn strength(v: f32, linear: bool) -> f32 {
    if linear {
        v / MAX_DENSITY
    } else {
        v.ln_1p() / MAX_DENSITY.ln_1p()
    }
}
fn readout(c: Ctrl) -> Vec<String> {
    let f = c.frame();
    let hz = bins()[c.bin];
    let d = f.density[c.bin].map_or_else(|| "DENSITY  NO BIN".into(), |v| format!("{v:.3} m^2/Hz"));
    let bin = format!("{hz:.3} Hz / {:.2} s", 1. / hz);
    let convert = |a: Option<f32>, b: Option<f32>, name: &str| match (a, b) {
        (Some(m), Some(s)) => format!("{name} {m:.1} m / {s:.1}s"),
        _ => format!("{name} NO OBS"),
    };
    let mut rows = vec![bin, d];
    if let Some(s) = f.summary {
        rows.push(
            s.total_m
                .map_or_else(|| "TOTAL NO OBS".into(), |v| format!("TOTAL {v:.1} m")),
        );
        rows.push(convert(s.swell_m, s.swell_s, "SWELL"));
        rows.push(convert(s.wind_m, s.wind_s, "WIND"));
    } else {
        rows.push("NO EXACT SUMMARY".into());
        rows.push("SWELL / WIND n/a".into());
    }
    rows.push(
        f.separation
            .map_or_else(|| "CUT   NO OBS".into(), |v| format!("CUT   {v:.3} Hz")),
    );
    rows
}

// Quantize the projection itself so the cached ridges and live cursor always coincide.
fn angles(cam: OrbitCamera) -> (i16, i16) {
    let quantize = |v: f32| (v * 96.).round() as i16;
    (
        quantize((cam.yaw_off - 0.38).clamp(-1.14, 1.14)),
        quantize((cam.pitch_off + 0.49).clamp(0.18, 0.97)),
    )
}

fn cam_key(cam: OrbitCamera) -> u64 {
    let (yaw, pitch) = angles(cam);
    (u64::from(yaw as u16) << 16) | u64::from(pitch as u16)
}

struct Stage {
    cam: stage25d::OrthoCam25,
    bounds: Pane,
}

impl Stage {
    fn new(camera: OrbitCamera) -> Self {
        let (yaw, pitch) = angles(camera);
        let cam =
            stage25d::OrthoCam25::new(f32::from(yaw) / 96., f32::from(pitch) / 96., 0., 0., 1., 5.);
        let mut bounds = Pane(f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for corner in stage25d::Box3D::new(-1., 1., 0., 0.53, -0.6, 0.6).corners() {
            let ((x, y), _, _) = cam.project(corner);
            bounds.0 = bounds.0.min(x);
            bounds.1 = bounds.1.min(y);
            bounds.2 = bounds.2.max(x);
            bounds.3 = bounds.3.max(y);
        }
        Self { cam, bounds }
    }

    fn pt(&self, freq: f32, time: f32, energy: f32) -> Pt {
        let ((x, y), _, _) = self
            .cam
            .project((2. * freq - 1., 0.53 * energy, 1.2 * time - 0.6));
        let Pane(l, t, r, b) = self.bounds;
        STAGE.pt((x - l) / (r - l), (y - t) / (b - t))
    }

    fn floor(&self, f: &mut PixelFb, c: Ctrl, k: Inks) {
        for i in 0..c.cap().frames.len() {
            let (l, r) = c.cap().absolute_band(i);
            let span = f32::from(c.cap().span);
            let band = [(0., l), (1., l), (1., r), (0., r)];
            let quad = band.map(|(u, t)| px(f, self.pt(u, t / span, 0.)));
            f.fill_quad_over(quad, k.floor, 0.85);
        }
        for period in [3., 5., 10., 20.] {
            let u = hz_u(1. / period);
            line(f, self.pt(u, 0., 0.), self.pt(u, 1., 0.), k.grid, 0.42);
        }
        for j in 0..=8 {
            let t = j as f32 / 8.;
            line(f, self.pt(0., t, 0.), self.pt(1., t, 0.), k.grid, 0.34);
        }
    }

    fn ridge(&self, f: &mut PixelFb, c: Ctrl, k: Inks, active: bool) {
        let t = c.time();
        let peak = c.frame().peak_bin();
        let mut previous = None;
        for (i, &value) in c.frame().density.iter().enumerate() {
            let Some(value) = value else {
                previous = None;
                continue;
            };
            let u = hz_u(bins()[i]);
            let z = strength(value, c.linear);
            let base = self.pt(u, t, 0.);
            let top = self.pt(u, t, z);
            if let Some((foot, tip, h)) = previous {
                curtain(f, [foot, base, top, tip], (h + z) * 0.5, k, active, t);
            }
            if peak == Some(i) && value > 0. {
                glow(
                    f,
                    top,
                    if active { k.active } else { k.wind },
                    if active { 2.5 } else { 1.15 },
                );
            }
            previous = Some((base, top, z));
        }
    }

    fn waterfall(&self, f: &mut PixelFb, c: Ctrl, k: Inks) {
        self.floor(f, c, k);
        // The camera stays on the positive time side. Parallel curtains are
        // therefore back-to-front in archive order, even after a yaw change.
        for index in 0..c.cap().frames.len() {
            self.ridge(f, Ctrl { index, ..c }, k, false);
        }
    }

    fn selection(&self, f: &mut PixelFb, c: Ctrl, k: Inks) {
        self.ridge(f, c, k, true);
        let u = hz_u(bins()[c.bin]);
        let t = c.time();
        if let Some(d) = c.frame().density[c.bin] {
            let z = strength(d, c.linear);
            let top = self.pt(u, t, z);
            line(
                f,
                self.pt(u, t, 0.),
                self.pt(u, t, (z + 0.18).min(1.)),
                k.active,
                1.,
            );
            beacon(f, top, k.active);
        }
    }
}

fn curtain(f: &mut PixelFb, quad: [Pt; 4], z: f32, k: Inks, active: bool, t: f32) {
    let spectral = k.heat(z.max(0.075));
    let (ink, opacity) = if active {
        (lerp_rgb(spectral, k.active, 0.48), 0.58)
    } else {
        (lerp_rgb(k.floor, spectral, 0.78), 0.14 + 0.12 * t)
    };
    if z > 0. {
        f.fill_quad_over(quad.map(|p| px(f, p)), ink, opacity);
    }
    if active {
        line(f, quad[0], quad[1], k.active, 0.6);
        line(f, quad[2], quad[3], k.active, 1.);
    } else if z > 0. {
        line(f, quad[2], quad[3], spectral, 0.38 + 0.35 * z);
    }
}

fn wall(f: &mut PixelFb, c: Ctrl, k: Inks) {
    fill(f, MAP, k.night, 1.);
    let cap = c.cap();
    let span = f32::from(cap.span);
    for (i, frame) in cap.frames.iter().enumerate() {
        let (left, right) = cap.absolute_band(i);
        for (j, &v) in frame.density.iter().enumerate() {
            let Some(v) = v else {
                continue;
            };
            let (l, t) = MAP.pt(left / span, 1. - hz_u(edges()[j + 1]));
            let (r, b) = MAP.pt(right / span, 1. - hz_u(edges()[j]));
            fill(f, Pane(l, t, r, b), k.heat(strength(v, c.linear)), 1.);
        }
    }
    for period in [3., 5., 10., 20.] {
        let v = 1. - hz_u(1. / period);
        line(f, MAP.pt(0., v), MAP.pt(1., v), k.grid, 0.22);
    }
    for i in 0..=8 {
        let u = i as f32 / 8.;
        line(f, MAP.pt(u, 0.), MAP.pt(u, 1.), k.grid, 0.22);
    }
}

fn timeline(f: &mut PixelFb, c: Ctrl, k: Inks) {
    let span = f32::from(c.cap().span);
    for (i, frame) in c.cap().frames.iter().enumerate() {
        let (l, r) = c.cap().absolute_band(i);
        let (x, y) = TIME.pt(l / span, 0.25);
        let (x2, y2) = TIME.pt(r / span, 0.75);
        fill(f, Pane(x, y, x2, y2), k.grid, 0.45);
        if frame.summary.is_some() {
            let u = f32::from(frame.minute) / span;
            line(f, TIME.pt(u, 0.), TIME.pt(u, 1.), k.wind, 0.94);
        }
    }
}

fn profile_grid(f: &mut PixelFb, k: Inks) {
    fill(f, PLOT, k.glass, 0.96);
    for p in [3., 5., 10., 20.] {
        let u = hz_u(1. / p);
        line(f, PLOT.pt(u, 0.), PLOT.pt(u, 1.), k.grid, 0.35);
    }
    for i in 0..=4 {
        let v = i as f32 / 4.;
        line(f, PLOT.pt(0., v), PLOT.pt(1., v), k.grid, 0.24);
    }
}

fn partition_markers(f: &mut PixelFb, frame: &data::Frame, k: Inks) {
    if let Some(cut) = frame.separation.filter(|&hz| data::bin_at(hz).is_some()) {
        let u = hz_u(cut);
        for i in 0..8 {
            line(
                f,
                PLOT.pt(u, i as f32 / 8.),
                PLOT.pt(u, (i as f32 + 0.56) / 8.),
                k.cut,
                0.8,
            );
        }
    }
    let Some(summary) = frame.summary else { return };
    // Official periods are independent of the density maximum and bin centers.
    for (period, ink) in [(summary.swell_s, k.swell), (summary.wind_s, k.wind)] {
        if let Some(hz) = period
            .map(f32::recip)
            .filter(|&hz| data::bin_at(hz).is_some())
        {
            let u = hz_u(hz);
            line(f, PLOT.pt(u, 0.), PLOT.pt(u, 1.), ink, 0.77);
            glow(f, PLOT.pt(u, 0.), ink, 2.5);
        }
    }
}

fn slice(f: &mut PixelFb, c: Ctrl, k: Inks) {
    let frame = c.frame();
    let mut previous = None;
    for (i, &d) in frame.density.iter().enumerate() {
        let Some(v) = d else {
            previous = None;
            continue;
        };
        let z = strength(v, c.linear);
        let (x, y) = PLOT.pt(hz_u(edges()[i]), 1. - z);
        let (x2, y2) = PLOT.pt(hz_u(edges()[i + 1]), 1.);
        fill(
            f,
            Pane(x, y, x2, y2),
            k.heat(z.max(0.18)),
            if i == c.bin { 0.78 } else { 0.37 },
        );
        let top = PLOT.pt(hz_u(bins()[i]), 1. - z);
        if let Some(prev) = previous {
            line(f, prev, top, k.ramp[2], 0.93);
        }
        previous = Some(top);
    }
    partition_markers(f, frame, k);
    let u = hz_u(bins()[c.bin]);
    line(f, PLOT.pt(u, 0.), PLOT.pt(u, 1.), k.active, 0.48);
    if let Some(d) = frame.density[c.bin] {
        beacon(f, PLOT.pt(u, 1. - strength(d, c.linear)), k.active);
    }
}

fn rail(f: &mut PixelFb, c: Ctrl, k: Inks) {
    fill(f, RAIL, k.glass, 1.);
    line(f, RAIL.pt(0., 0.), RAIL.pt(0., 1.), k.grid, 0.65);
    for i in 0..64 {
        let u = i as f32 / 64.;
        let (l, t) = RAIL.pt(0.08 + u * 0.84, 0.12);
        let (r, b) = RAIL.pt(0.08 + (u + 1. / 64.) * 0.84, 0.158);
        fill(f, Pane(l, t, r, b), k.heat(u), 1.);
    }
    for (i, ink) in [k.wind, k.swell].into_iter().enumerate() {
        let (l, t) = CHIPS.pt(i as f32 / 2., 0.);
        let (r, b) = CHIPS.pt((i + 1) as f32 / 2., 1.);
        fill(
            f,
            Pane(l, t, r - 0.003, b),
            ink,
            if i == c.capture { 0.35 } else { 0.1 },
        );
    }
}

fn draw(f: &mut PixelFb, c: Ctrl, cam: OrbitCamera) {
    let pal = theme::pal();
    let k = Inks::from_pal(pal);
    let key = BackdropKey {
        tag: TAG,
        w: f.w as u16,
        h: f.h as u16,
        pal_hash: holo::palette_hash(pal),
        params: c.params(cam),
    };
    let stage = c.is_3d().then(|| Stage::new(cam));
    cache::get_or_render(f, key, false, |f| {
        f.fill_bg(k.night);
        if let Some(stage) = &stage {
            stage.waterfall(f, c, k);
        } else {
            wall(f, c, k);
        }
        timeline(f, c, k);
        profile_grid(f, k);
        rail(f, c, k);
        stage25d::draw_chamber_frame(f, k.edge, k.ramp[2]);
    });
    if let Some(stage) = stage {
        stage.selection(f, c, k);
    } else {
        let u = c.time();
        let v = 1. - hz_u(bins()[c.bin]);
        line(f, MAP.pt(u, 0.), MAP.pt(u, 1.), k.active, 0.76);
        line(f, MAP.pt(0., v), MAP.pt(1., v), k.active, 0.46);
        if c.frame().density[c.bin].is_some() {
            beacon(f, MAP.pt(u, v), k.active);
        }
    }
    line(
        f,
        TIME.pt(c.time(), 0.),
        TIME.pt(c.time(), 1.),
        k.active,
        1.,
    );
    glow(f, TIME.pt(c.time(), 0.5), k.active, 2.);
    slice(f, c, k);
}

fn receipt_style(s: &str, p: Palette) -> Style {
    bold(match s.split_whitespace().next() {
        Some("SWELL") => p.secondary,
        Some("WIND") => p.warn,
        Some("CUT") => p.alert,
        _ if s.ends_with("m^2/Hz") => p.text,
        _ => p.primary,
    })
}

fn labels(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let p = theme::pal();
    let title = format!("01 / {} / {} UTC", c.cap().label, c.cap().first_date);
    label(buf, r, (0.05, 0.046), &title, bold(p.secondary));
    label(
        buf,
        r,
        (0.05, 0.57),
        "02 / SELECTED SPECTRUM   m^2/Hz   /   PERIOD",
        bold(p.secondary),
    );
    for period in [3., 5., 10., 20.] {
        let u = hz_u(1. / period);
        let text = format!("{period:.0}s");
        if c.flat {
            label(buf, r, (0.027, MAP.pt(0., 1. - u).1), &text, fg(p.muted));
        }
        label(buf, r, (PLOT.pt(u, 0.).0, 0.913), &text, fg(p.muted));
    }
    for hour in [0, 12, 24, 36] {
        let u = (hour * 60) as f32 / f32::from(c.cap().span);
        label(
            buf,
            r,
            (TIME.pt(u, 0.).0, 0.511),
            &format!("+{hour:02}h"),
            fg(p.muted),
        );
    }
    for (v, text) in [(0., "90"), (1., "0")] {
        label(buf, r, (0.036, PLOT.pt(0., v).1), text, fg(p.muted));
    }
    label(buf, r, (0.75, 0.079), "NDBC 46026", bold(p.secondary));
    label(buf, r, (0.75, 0.206), "0 .. 90 m^2/Hz", fg(p.muted));
    for (i, s) in readout(c).iter().enumerate() {
        label(
            buf,
            r,
            (0.75, 0.295 + i as f32 * 0.078),
            s,
            receipt_style(s, p),
        );
    }
    label(buf, r, (0.75, 0.777), "TICK = EXACT UTC", fg(p.muted));
    for (i, name) in ["WIND", "SWELL"].into_iter().enumerate() {
        label(
            buf,
            r,
            CHIPS.pt((i as f32 + 0.18) / 2., 0.3),
            name,
            bold(if i == c.capture { p.text } else { p.muted }),
        );
    }
}

fn panel(buf: &mut Buffer, a: Rect, c: Ctrl, cam: OrbitCamera) {
    let sig = holo::sig_hash(&[
        u64::from(TAG),
        c.params(cam),
        c.index as u64,
        c.bin as u64,
        u64::from(holo::palette_hash(theme::pal())),
    ]);
    if !kitty::render_panel_raw(a, sig, |f| draw(f, c, cam)) {
        thread_local! {
            static FALLBACK_FB: std::cell::RefCell<PixelFb> =
                std::cell::RefCell::new(PixelFb::default());
        }
        FALLBACK_FB.with_borrow_mut(|f| {
            f.resize_no_clear(usize::from(a.width), 2 * usize::from(a.height));
            draw(f, c, cam);
            f.present_halfblock(buf, a);
        });
    }
    holo::register_rect(a);
    labels(buf, a, c);
}

fn compact(buf: &mut Buffer, r: Rect, c: Ctrl) {
    let p = theme::pal();
    for (i, s) in readout(c).iter().enumerate() {
        write(buf, row(r, i as u16 + 2), s, receipt_style(s, p));
    }
}

pub fn render_with_ctrl(buf: &mut Buffer, r: Rect, state: &SceneState, ctrl: Ctrl) {
    if r.is_empty() {
        return;
    }
    let c = ctrl.resolved(state.tick);
    let p = theme::pal();
    theme::fill(buf, row(r, 0), p.bar);
    write(
        buf,
        row(r, 0),
        " WAVE SPECTRUM REPLAY / NOAA 46026",
        bold(p.secondary),
    );
    let stamp = c.frame().utc.format("%Y-%m-%d %H:%M");
    let capture = if c.capture == 0 { "WIND" } else { "SWELL" };
    let lock = if c.tour.is_some() { "TOUR" } else { "LOCK" };
    let view = if c.flat { "2D" } else { "3D" };
    let gain = if c.linear { "LINEAR" } else { "LOG" };
    write(
        buf,
        row(r, 1),
        &format!(" {stamp} UTC / {capture} [{lock}] / {view} {gain}"),
        fg(p.muted),
    );
    if let Some(a) = canvas(r).filter(|_| !state.ascii && !state.reduced_color) {
        panel(buf, a, c, state.camera);
    } else {
        compact(buf, r, c);
    }
    if r.height >= 9 {
        write(
            buf,
            row(r, r.height - 1),
            " A/D Capture  W/S Time  +/- Bin  F Peak  V View/Gain  T Tour/Lock  Drag 3D",
            fg(p.muted),
        );
    }
}

pub fn render(buf: &mut Buffer, r: Rect, state: &SceneState) {
    let ctrl = state.tracking.map(|t| t.wave_spectrum).unwrap_or_default();
    render_with_ctrl(buf, r, state, ctrl);
}

fn pick_norm(p: Pt, c: Ctrl) -> Option<Pick> {
    if let Some((x, _)) = CHIPS.hit(p) {
        return Some(Pick::Capture(usize::from(x >= 0.5)));
    }
    if let Some((x, _)) = TIME.hit(p) {
        let i = c.cap().frame_at(x * f32::from(c.cap().span))?;
        return Some(Pick::Sample(i, c.bin));
    }
    if let Some((x, _)) = PLOT.hit(p) {
        return data::bin_at(u_hz(x)).map(Pick::Bin);
    }
    // In orbit mode the upper pane is reserved for drag, with time picks
    // on the shared ribbon. Only the flat map has Cartesian sample hits.
    if c.flat {
        let (x, y) = MAP.hit(p)?;
        let i = c.cap().frame_at(x * f32::from(c.cap().span))?;
        return Some(Pick::Sample(i, data::bin_at(u_hz(1. - y))?));
    }
    None
}

pub fn pick_with_ctrl(r: Rect, col: u16, row_y: u16, ctrl: Ctrl, tick: u64) -> Option<Pick> {
    let a = canvas(r)?;
    if !a.contains((col, row_y).into()) {
        return None;
    }
    pick_norm(
        (
            (f32::from(col - a.x) + 0.5) / f32::from(a.width),
            (f32::from(row_y - a.y) + 0.5) / f32::from(a.height),
        ),
        ctrl.resolved(tick),
    )
}

pub fn pick(r: Rect, col: u16, row_y: u16, state: &SceneState) -> Option<Pick> {
    if state.ascii || state.reduced_color {
        return None;
    }
    let ctrl = state.tracking.map(|t| t.wave_spectrum).unwrap_or_default();
    pick_with_ctrl(r, col, row_y, ctrl, state.tick)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_and_slice_picks_share_render_coordinates() {
        let mut c = Ctrl::default();
        let u = f32::from(c.frame().minute) / f32::from(c.cap().span);
        let v = 1. - hz_u(bins()[c.bin]);
        assert_eq!(
            pick_norm(MAP.pt(u, v), Ctrl { flat: true, ..c }),
            Some(Pick::Sample(c.index, c.bin))
        );
        assert_eq!(
            pick_norm(PLOT.pt(hz_u(bins()[c.bin]), 0.5), c),
            Some(Pick::Bin(c.bin))
        );
        let idx = c.index;
        c.action(WidgetOp::Tour, 9);
        assert_eq!(c.resolved(18).index, idx + 1);
        c.action(WidgetOp::Verb, 18);
        assert!(c.tour.is_none());
        assert_eq!(c.bin, c.frame().peak_bin().unwrap());
        c.action(WidgetOp::View, 18);
        assert!(c.linear);
    }

    #[test]
    fn views_and_steps_preserve_selection() {
        let mut c = Ctrl::default();
        for mode in [(true, false), (true, true), (false, false), (false, true)] {
            assert_eq!((c.is_3d(), c.linear), mode);
            c.action(WidgetOp::View, 0);
        }
        assert!(c.is_3d() && !c.linear);
        c.action(WidgetOp::Tab(1), 0);
        assert_eq!(c.capture, 0);
        let (index, bin) = Ctrl::reference(0);
        assert_eq!((c.index, c.bin), (index, bin));
        c.action(WidgetOp::Item(-1), 0);
        c.action(WidgetOp::Zoom(1), 0);
        assert_eq!((c.index, c.bin), (index - 1, bin + 1));
        c.action(WidgetOp::Tour, 10);
        c.action(WidgetOp::Tour, 28);
        assert_eq!(c.resolved(100).index, index + 1);
    }

    #[test]
    fn reporting_gaps_are_not_selectable() {
        for capture in 0..2 {
            let c = Ctrl {
                capture,
                flat: true,
                ..Ctrl::default()
            };
            let cap = c.cap();
            for pair in cap
                .frames
                .windows(2)
                .filter(|f| f[1].minute - f[0].minute > 30)
            {
                let t = f32::from(pair[0].minute + pair[1].minute) / (2. * f32::from(cap.span));
                assert_eq!(pick_norm(MAP.pt(t, 0.5), c), None);
                assert_eq!(pick_norm(TIME.pt(t, 0.5), c), None);
            }
        }
    }

    #[test]
    fn official_periods_only_appear_on_exact_rows() {
        let c = Ctrl::default();
        let mut f = PixelFb::default();
        f.resize_clear(520, 240);
        let k = Inks::from_pal(theme::pal());
        let mut frame = c.frame().clone();
        frame.separation = None;
        let blank = f.rgba.clone();
        partition_markers(&mut f, &frame, k);
        assert!(f.rgba != blank);
        frame.summary = None;
        f.resize_clear(520, 240);
        partition_markers(&mut f, &frame, k);
        assert!(f.rgba == blank);
        let absent = Ctrl {
            index: c.cap().frames.len() - 1,
            ..c
        };
        assert!(readout(absent).contains(&"NO EXACT SUMMARY".to_string()));
    }

    fn pixels(c: Ctrl, cam: OrbitCamera) -> Vec<u8> {
        let mut f = PixelFb::default();
        f.resize_no_clear(360, 180);
        draw(&mut f, c, cam);
        f.rgba
    }

    #[test]
    fn drag_changes_ridges_only_in_3d() {
        let c = Ctrl::default();
        let base = OrbitCamera::default();
        let mut cam = base;
        cam.drag(24, -10);
        let a = pixels(c, base);
        let b = pixels(c, cam);
        let changes = a
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .take(360 * 82)
            .filter(|(x, y)| x != y)
            .count();
        assert!(changes > 500);
        assert_eq!(a[360 * 90 * 4..], b[360 * 90 * 4..]);
        let flat = Ctrl { flat: true, ..c };
        assert!(pixels(flat, base) == pixels(flat, cam));
    }

    fn text(buf: &Buffer) -> String {
        buf.content.iter().map(|c| c.symbol()).collect()
    }

    #[test]
    fn all_palettes_have_distinct_kitty_and_halfblock_frames() {
        let snapshots = std::collections::BTreeMap::new();
        let tracking = crate::tracking::Tracking::default();
        let state = SceneState::demo_for_test(&snapshots, &tracking);
        let r = Rect::new(2, 1, 88, 25);
        let mut frames = std::collections::HashSet::new();
        let mut fallback = std::collections::HashSet::new();
        for id in crate::palette::ThemeId::ALL {
            theme::with_palette(id.palette(), || {
                let caps = kitty::GpuCaps {
                    mode: kitty::GpuMode::KittyDirect,
                    cell_w: 4,
                    cell_h: 8,
                };
                holo::begin_frame(caps, false, false, false);
                let mut buf = Buffer::empty(r);
                render(&mut buf, r, &state);
                holo::skip_rects(|rects| assert_eq!(rects, &[canvas(r).unwrap()]));
                assert!(text(&buf).contains("SWELL 3.3 m / 17.4s"));
                let image = pixels(Ctrl::default(), state.camera);
                assert!(image.as_chunks::<4>().0.iter().any(|px| *px != image[..4]));
                assert!(frames.insert(image));
                holo::begin_frame(Default::default(), false, false, false);
                let mut buf = Buffer::empty(r);
                render(&mut buf, r, &state);
                assert!(text(&buf).contains('▀'));
                assert!(
                    fallback.insert(
                        buf.content
                            .iter()
                            .filter(|c| c.symbol() == "▀")
                            .map(|c| (c.fg, c.bg))
                            .collect::<Vec<_>>()
                    )
                );
            });
        }
    }

    #[test]
    fn compact_receipts_and_tiny_areas_are_safe() {
        let snapshots = std::collections::BTreeMap::new();
        let tracking = crate::tracking::Tracking::default();
        let mut state = SceneState::demo_for_test(&snapshots, &tracking);
        for (w, h, ascii, reduced) in [
            (0, 0, false, false),
            (10, 5, true, true),
            (64, 12, false, false),
            (120, 32, true, false),
            (120, 32, false, true),
        ] {
            let r = Rect::new(1, 2, w, h);
            state.ascii = ascii;
            state.reduced_color = reduced;
            let mut buf = Buffer::empty(r);
            render(&mut buf, r, &state);
            let s = text(&buf);
            assert!(s.is_ascii());
            assert_eq!(pick(r, 20, 20, &state), None);
            if w >= 64 {
                for receipt in ["17.800 m^2/Hz", "0.058 Hz / 17.24 s", "SWELL 3.3 m / 17.4s"] {
                    assert!(s.contains(receipt), "{receipt}");
                }
            }
        }
    }
}
