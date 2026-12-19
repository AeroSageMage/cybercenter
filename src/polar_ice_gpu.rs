use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        stage25d,
    },
    palette::Palette,
    polar_ice_ctrl::IceCtrl,
    polar_ice_data::{Extent, IceCell, Map, maps, series},
};

type Pt = (f32, f32);
type Rgb = [u8; 3];
pub(crate) const LEFT: f32 = 0.105;
pub(crate) const RIGHT: f32 = 0.965;
pub(crate) const PLOTS: [[f32; 2]; 2] = [[0.745, 0.801], [0.909, 0.973]];
const SHIFT: f32 = 0.050;
const DEPTH: f32 = 0.421;

pub(crate) fn plate(p: usize, u: f32, v: f32) -> Pt {
    (
        0.055 + 0.467 * p as f32 + 0.375 * u + SHIFT * v,
        0.105 + DEPTH * v + 0.03 * u,
    )
}

pub(crate) fn plane(p: usize, (x, y): Pt) -> Pt {
    let (x, y) = (x - 0.055 - 0.467 * p as f32, y - 0.105);
    let d = 0.375 * DEPTH - SHIFT * 0.03;
    ((DEPTH * x - SHIFT * y) / d, (0.375 * y - 0.03 * x) / d)
}

fn mix(a: Rgb, b: Rgb, w: f32) -> Rgb {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * w.clamp(0., 1.)) as u8)
}

fn normal(ice: IceCell, p: &Palette, x: usize, y: usize) -> Rgb {
    let base = color_rgb(p.night_bg);
    let secondary = color_rgb(p.secondary);
    match ice {
        IceCell::Ocean => mix(base, secondary, 0.10),
        IceCell::BelowThreshold => mix(base, secondary, 0.16),
        IceCell::Land => mix(base, color_rgb(p.edge), 0.62),
        IceCell::Coast => mix(base, color_rgb(p.edge), 0.91),
        IceCell::Concentration(v) => {
            let z = (v as f32 / 1000.).powf(0.62);
            mix(
                mix(base, secondary, 0.43),
                mix(color_rgb(p.primary), color_rgb(p.text), 0.60),
                z,
            )
        }
        IceCell::PoleHole => mix(
            base,
            color_rgb(p.warn),
            if (x + y) % 5 < 2 { 0.42 } else { 0.13 },
        ),
        IceCell::Missing => mix(
            base,
            color_rgb(p.alert),
            if (x + y) % 5 < 2 { 0.53 } else { 0.15 },
        ),
    }
}
fn amount(c: IceCell) -> Option<i16> {
    match c {
        IceCell::Ocean => Some(0),
        IceCell::Concentration(v) => Some(v as i16),
        _ => None,
    }
}
fn delta(a: IceCell, b: IceCell, p: &Palette, x: usize, y: usize) -> Rgb {
    let base = color_rgb(p.night_bg);
    match (amount(a), amount(b)) {
        (Some(a), Some(b)) => {
            let d = b - a;
            let accent = if d < 0 { p.warn } else { p.primary };
            mix(
                base,
                color_rgb(accent),
                0.08 + 0.90 * (f32::from(d.abs()) / 1000.).sqrt(),
            )
        }
        _ if matches!(a, IceCell::Coast | IceCell::Land) && a == b => normal(a, p, x, y),
        _ => normal(IceCell::Missing, p, x, y),
    }
}
struct Scale(f32, f32);
impl Scale {
    fn at(&self, p: Pt) -> Pt {
        (p.0 * self.0, p.1 * self.1)
    }
    fn line(&self, f: &mut PixelFb, a: Pt, b: Pt, ink: Rgb, power: f32) {
        f.line_aa(self.at(a), self.at(b), ink, 0.74, 1.8, power, false);
    }
    fn face(&self, f: &mut PixelFb, pts: [Pt; 4], ink: Rgb, power: f32) {
        f.fill_quad_over(pts.map(|p| self.at(p)), ink, power);
    }
}

fn map_sample(m: &Map, u: f32, v: f32) -> (usize, usize) {
    (
        ((u * m.width as f32) as usize).min(m.width - 1),
        ((v * m.height as f32) as usize).min(m.height - 1),
    )
}

fn map_ink(hemi: usize, l: IceCtrl, m: &Map, u: f32, v: f32, p: &Palette) -> Rgb {
    let (x, y) = map_sample(m, u, v);
    if l.delta {
        let a = maps(1)[hemi].cell(x, y).unwrap();
        let b = maps(2)[hemi].cell(x, y).unwrap();
        delta(a, b, p, x, y)
    } else {
        normal(m.cell(x, y).unwrap(), p, x, y)
    }
}

fn map_face(f: &mut PixelFb, s: &Scale, p: &Palette, hemi: usize, l: IceCtrl) {
    let corners = [
        plate(hemi, 0., 0.),
        plate(hemi, 1., 0.),
        plate(hemi, 1., 1.),
        plate(hemi, 0., 1.),
    ];
    let lower = corners.map(|(x, y)| (x, y + 0.022));
    let edge = color_rgb(p.edge);
    s.face(f, [corners[3], corners[2], lower[2], lower[3]], edge, 0.56);
    s.face(
        f,
        [corners[1], corners[2], lower[2], lower[1]],
        color_rgb(p.secondary),
        0.45,
    );
    let m = &maps(l.frame)[hemi];
    let (a, b) = (s.at(corners[0]), s.at(corners[2]));
    for y in (a.1 as usize..(b.1.ceil() as usize).min(f.h)).step_by(2) {
        for x in (a.0 as usize..(b.0.ceil() as usize).min(f.w)).step_by(2) {
            let (u, v) = plane(hemi, ((x as f32 + 0.5) / s.0, (y as f32 + 0.5) / s.1));
            if (0. ..1.).contains(&u) && (0. ..1.).contains(&v) {
                f.set_block(x, y, 2, map_ink(hemi, l, m, u, v, p));
            }
        }
    }
    for j in 0..4 {
        s.line(f, corners[j], corners[(j + 1) % 4], edge, 0.89);
    }
    s.line(f, lower[2], lower[3], color_rgb(p.primary), 0.59);
}

fn convert(r: Extent, v: Option<f32>, l: IceCtrl) -> Option<f32> {
    if l.anomaly {
        Some(v? - r.median_mkm2?)
    } else {
        v
    }
}

pub(crate) fn plot_limits(hemi: usize, anomaly: bool) -> (i32, i32) {
    match (hemi, anomaly) {
        (_, true) => (-6, 6),
        (0, false) => (0, 18),
        (_, false) => (0, 23),
    }
}

fn y_at(y: [f32; 2], hemi: usize, l: IceCtrl, v: f32) -> f32 {
    let (min, max) = plot_limits(hemi, l.anomaly);
    let (min, max) = (min as f32, max as f32);
    y[1] - (y[1] - y[0]) * (0.06 + 0.88 * ((v - min) / (max - min)).clamp(0., 1.))
}

fn plot_x(j: usize, len: usize) -> f32 {
    LEFT + (RIGHT - LEFT) * j as f32 / (len - 1) as f32
}
fn plot(f: &mut PixelFb, s: &Scale, p: &Palette, l: IceCtrl, hemi: usize) {
    let y = PLOTS[hemi];
    let [t, b] = y;
    let q = [(LEFT, t), (RIGHT, t), (RIGHT, b), (LEFT, b)];
    s.face(f, q, color_rgb(p.panel), 0.58);
    let edge = color_rgb(p.edge);
    for j in 0..4 {
        s.line(f, q[j], q[(j + 1) % 4], edge, 0.73);
    }
    let (start, len) = l.year_range();
    let rows = &series()[start..start + len];
    let (lo, hi) = plot_limits(hemi, l.anomaly);
    for v in [lo as f32, (lo + hi) as f32 * 0.5, hi as f32] {
        let yy = y_at(y, hemi, l, v);
        s.line(f, (LEFT - 0.009, yy), (RIGHT, yy), edge, 0.46);
    }
    bands(f, s, p, l, hemi, rows);
    let color = if hemi == 0 {
        color_rgb(p.primary)
    } else {
        color_rgb(p.warn)
    };
    let mut previous = None;
    for (i, day) in rows.iter().enumerate() {
        let r = day.readings[hemi];
        let v = convert(r, r.extent_mkm2, l);
        let current = v.map(|v| (plot_x(i, len), y_at(y, hemi, l, v)));
        if let (Some(a), Some(b)) = (previous, current) {
            s.line(f, a, b, color, 0.89);
        }
        previous = current;
    }
}

fn bands(
    f: &mut PixelFb,
    s: &Scale,
    p: &Palette,
    l: IceCtrl,
    hemi: usize,
    rows: &[crate::polar_ice_data::Day],
) {
    let ink = color_rgb(p.secondary);
    for (j, d) in rows.iter().enumerate() {
        let r = d.readings[hemi];
        let (lo, hi) = (convert(r, r.p10_mkm2, l), convert(r, r.p90_mkm2, l));
        let y = PLOTS[hemi];
        let x = plot_x(j, rows.len());
        if let (Some(a), Some(b)) = (lo, hi) {
            s.line(
                f,
                (x, y_at(y, hemi, l, a)),
                (x, y_at(y, hemi, l, b)),
                ink,
                0.25,
            );
        }
        if let Some(v) = convert(r, r.median_mkm2, l) {
            let y = y_at(y, hemi, l, v);
            if j % 2 == 0 {
                s.line(f, (x - 0.0009, y), (x + 0.0009, y), ink, 0.63);
            }
        }
    }
}

fn cursor(f: &mut PixelFb, s: &Scale, p: &Palette, l: IceCtrl, tick: u64) {
    let (start, len) = l.year_range();
    let x = plot_x(l.day(tick) - start, len);
    let ink = color_rgb(p.reticle);
    for [t, b] in PLOTS {
        s.line(f, (x, t), (x, b), ink, 0.90);
    }
    if let Some((hemi, x, y)) = l.cell {
        let m = &maps(l.frame)[hemi];
        let (px, py) = s.at(plate(
            hemi,
            (x as f32 + 0.5) / m.width as f32,
            (y as f32 + 0.5) / m.height as f32,
        ));
        f.dot_glow(px, py, ink, 3., 12., 0.90, true);
        f.ring_aa(px, py, 9., ink, 0.85, 2., 0.78, false);
    }
}

pub(crate) fn draw(f: &mut PixelFb, p: &Palette, l: IceCtrl, tick: u64) {
    let s = Scale(f.w as f32, f.h as f32);
    let key = BackdropKey {
        tag: 994,
        w: f.w as u16,
        h: f.h as u16,
        pal_hash: holo::palette_hash(*p),
        params: l.frame as u64 * 16
            + u64::from(l.delta) * 8
            + u64::from(l.anomaly) * 4
            + (l.year_range().0 > 0) as u64,
    };
    cache::get_or_render(f, key, false, |f| {
        f.fill_bg(color_rgb(p.night_bg));
        for hemi in 0..2 {
            map_face(f, &s, p, hemi, l);
            plot(f, &s, p, l, hemi);
        }
        stage25d::draw_chamber_frame(f, color_rgb(p.edge), color_rgb(p.primary));
    });
    cursor(f, &s, p, l, tick);
}
