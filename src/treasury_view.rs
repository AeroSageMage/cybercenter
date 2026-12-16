//! Daily reference curve comparison; no trading signals.
use crate::{
    holo::{
        self,
        braille::{BrailleGrid, with_braille},
        color_rgb, fb, kitty,
    },
    model::{Snapshot, TreasuryCurve, TreasuryYield},
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, fill, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::sync::Arc;

const TENORS: [&str; 7] = ["3M", "6M", "1Y", "2Y", "5Y", "10Y", "30Y"];

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let snap = state.snapshots.get("treasury");
    let Some(report) = snap.and_then(|s| s.treasury.as_deref()) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for U.S. Treasury");
        write(buf, row(area, 0), note, fg(MUTED));
        return;
    };
    let cached = snap.is_some_and(|s| s.error.is_some());
    let spread = difference(report.latest.basis_points[5], report.latest.basis_points[3]);
    let ink = if spread.is_some_and(|bp| bp < 0) {
        theme::pal().warn
    } else {
        theme::pal().primary
    };
    headline(buf, area, state.demo, report, cached, spread, ink);
    if area.height >= 9
        && area.width >= 32
        && let Some(scale) = Scale::new(report)
    {
        plot(buf, area, state, report, scale, ink);
    }
}

fn difference(a: Option<i16>, b: Option<i16>) -> Option<i32> {
    Some(i32::from(a?) - i32::from(b?))
}

fn headline(
    buf: &mut Buffer,
    area: Rect,
    demo: bool,
    report: &TreasuryCurve,
    cached: bool,
    spread: Option<i32>,
    ink: Color,
) {
    if area.width >= 44
        && let Some(bp) = spread
    {
        let badge = if bp < 0 { " INVERTED " } else { " NORMAL " };
        right(buf, row(area, 2), badge, bold(theme::pal().base).bg(ink));
    }
    let latest = &report.latest;
    let label = if demo { "DEMO" } else { "U.S. TREASURY" };
    write(
        buf,
        row(area, 0),
        &format!("{label} / {}", latest.date),
        bold(MINT),
    );
    let y2 = latest.basis_points[3];
    let y10 = latest.basis_points[5];
    write(
        buf,
        row(area, 1),
        &format!("2Y {}    10Y {}", pct(y2), pct(y10)),
        fg(TEXT),
    );
    let spread = spread.map_or_else(|| "--".into(), |bp| format!("{bp:+} bp"));
    write(buf, row(area, 2), &format!("10Y - 2Y  {spread}"), fg(TEAL));
    let detail = if cached {
        "Cached reference data".into()
    } else if let Some(prior) = &report.prior {
        format!("Prior report {}", prior.date)
    } else {
        "Prior report unavailable".into()
    };
    write(
        buf,
        row(area, 3),
        &detail,
        fg(if cached { AMBER } else { MUTED }),
    );
}

#[derive(Clone, Copy)]
struct Scale {
    lo: i32,
    hi: i32,
}

impl Scale {
    fn new(report: &TreasuryCurve) -> Option<Self> {
        let mut rates = std::iter::once(&report.latest)
            .chain(&report.prior)
            .flat_map(|r| r.basis_points)
            .flatten()
            .map(i32::from);
        let first = rates.next()?;
        let (min, max) = rates.fold((first, first), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let lo = min.div_euclid(25) * 25;
        let hi = ((max + 24).div_euclid(25) * 25).max(lo + 25);
        Some(Self { lo, hi })
    }

    fn level(self, value: i16) -> f32 {
        (self.hi - i32::from(value)) as f32 / (self.hi - self.lo) as f32
    }
}

fn plot(
    buf: &mut Buffer,
    area: Rect,
    state: &SceneState,
    report: &TreasuryCurve,
    scale: Scale,
    ink: Color,
) {
    let strip = area.width >= 76 && area.height >= 16;
    let footer = if strip { 2 } else { 1 };
    let plot = Rect::new(
        area.x + 6,
        area.y + 5,
        area.width - 6,
        area.height - 5 - footer,
    );
    let header = row(area, 4);
    fill(buf, header, BAR);
    write(buf, header, "PAR YIELD (%)", bold(ink));
    if area.width >= 38 && report.prior.is_some() {
        right(buf, header, "LATEST LINE / PRIOR DOTS", fg(MUTED));
    }
    for (y, bp) in [(plot.y, scale.hi), (plot.bottom() - 1, scale.lo)] {
        write(
            buf,
            Rect::new(area.x, y, 6, 1),
            &format!("{:.2}", bp as f64 / 100.0),
            fg(MUTED),
        );
    }
    if strip {
        tenor_strip(buf, area, report, ink);
    } else {
        tenor_axis(buf, area);
    }
    draw_plot(buf, plot, state, report, scale, ink);
}

fn draw_plot(
    buf: &mut Buffer,
    plot: Rect,
    state: &SceneState,
    report: &TreasuryCurve,
    scale: Scale,
    ink: Color,
) {
    if !state.ascii
        && !state.reduced_color
        && kitty::is_active()
        && kitty::render_panel_raw(plot, signature(report), |pix| {
            draw_gpu(pix, report, scale, ink)
        })
    {
        holo::register_rect(plot);
        return;
    }
    with_braille(plot, buf, state.ascii, state.reduced_color, |g| {
        g.grid_hline((g.height() - 1.0) / 2.0, GRID, 2);
        if let Some(p) = &report.prior {
            draw_curve(g, p, scale, theme::pal().secondary, false);
        }
        draw_curve(g, &report.latest, scale, ink, true);
    });
}

fn tenor_strip(buf: &mut Buffer, area: Rect, report: &TreasuryCurve, ink: Color) {
    let top = row(area, area.height - 2);
    fill(buf, top, BAR);
    for (i, name) in TENORS.iter().enumerate() {
        let x = |i: usize| area.x + (usize::from(area.width) * i / TENORS.len()) as u16;
        let cell = Rect::new(x(i), top.y, x(i + 1) - x(i), 1);
        let rate = report.latest.basis_points[i];
        let prior = report.prior.as_ref().and_then(|r| r.basis_points[i]);
        let delta = difference(rate, prior);
        let value = format!("{name} {}", pct(rate));
        let shift = delta.map_or_else(|| "-- bp".into(), |bp| format!("{bp:+} bp"));
        let color = match delta {
            Some(bp) if bp > 0 => AMBER,
            Some(bp) if bp < 0 => TEAL,
            _ => MUTED,
        };
        let center = |text: &str, y| {
            Rect::new(
                cell.x + cell.width.saturating_sub(text.len() as u16) / 2,
                y,
                cell.width,
                1,
            )
        };
        write(buf, center(&value, top.y), &value, bold(ink));
        write(buf, center(&shift, top.y + 1), &shift, fg(color));
    }
}

fn tenor_axis(buf: &mut Buffer, area: Rect) {
    let axis = row(area, area.height - 1);
    for (i, text) in TENORS.iter().enumerate() {
        if area.width < 38 && !matches!(i, 0 | 3 | 6) {
            continue;
        }
        let x = (6 + usize::from(area.width - 7) * i / 6).saturating_sub(text.len() / 2);
        let offset = x.min(usize::from(area.width) - text.len()) as u16;
        write(
            buf,
            Rect::new(area.x + offset, axis.y, area.width - offset, 1),
            text,
            fg(MUTED),
        );
    }
}

fn signature(report: &TreasuryCurve) -> u64 {
    let mut data = holo::Signature::new();
    for r in std::iter::once(&report.latest).chain(&report.prior) {
        data.push(r.date.len() as u64);
        for b in r.date.bytes() {
            data.push(u64::from(b));
        }
        for value in r.basis_points {
            data.push(value.map_or(u64::MAX, |bp| u64::from(bp as u16)));
        }
    }
    holo::sig_hash(&[823, data.finish(), holo::palette_hash(theme::pal()) as u64])
}

type Point = (f32, f32);
type Nodes = [Option<Point>; 7];

fn draw_gpu(pix: &mut fb::PixelFb, report: &TreasuryCurve, scale: Scale, ink: Color) {
    fb::draw_cockpit_backdrop(pix);
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    let (w, h) = (
        pix.w.saturating_sub(15) as f32,
        pix.h.saturating_sub(15) as f32,
    );
    let x = |i: usize| 7.0 + w * i as f32 / 6.0;
    for i in 0..=4 {
        pix.hline_1px((7.0 + h * i as f32 / 4.0).round() as usize, edge, 0.62, 3);
    }
    for i in 0..7 {
        pix.vline_1px(x(i).round() as usize, edge, 0.64, 2);
    }
    let project = |r: &TreasuryYield| -> Nodes {
        std::array::from_fn(|i| Some((x(i), 7.0 + h * scale.level(r.basis_points[i]?))))
    };
    let latest = project(&report.latest);
    let prior = report.prior.as_ref().map(project);
    let rgb = color_rgb(ink);
    let under = color_rgb(if ink == pal.warn { pal.alert } else { ink });
    spline(&latest, |a, b, _| {
        pix.area_fill_grad(a, b, h + 7.0, under, 0.27)
    });
    if let Some(nodes) = prior {
        draw_prior(pix, &nodes, &latest);
    }
    spline(&latest, |a, b, _| {
        pix.line_aa(a, b, rgb, 1.1, 3.5, 0.86, true)
    });
    for (x, y) in latest.into_iter().flatten() {
        pix.ring_aa(x, y, 5.2, rgb, 0.85, 2.2, 0.94, true);
        pix.pixel_blip(x, y, rgb, color_rgb(pal.text), 3);
    }
    pix.draw_hud_ticks(edge);
}

fn draw_prior(pix: &mut fb::PixelFb, nodes: &Nodes, latest: &Nodes) {
    let pal = theme::pal();
    let rgb = color_rgb(pal.secondary);
    spline(nodes, |a, b, i| {
        if i % 3 != 2 {
            pix.line_aa(a, b, rgb, 0.7, 0.9, 0.80, false);
        }
    });
    for (old, new) in nodes.iter().zip(latest) {
        let Some(p) = *old else { continue };
        if let Some(q) = *new {
            let color = if q.1 < p.1 { pal.warn } else { pal.secondary };
            pix.line_aa(p, q, color_rgb(color), 0.55, 0.7, 0.78, false);
        }
        pix.ring_aa(p.0, p.1, 2.6, rgb, 0.7, 1.0, 0.88, false);
        pix.dot_glow(p.0, p.1, rgb, 0.8, 1.4, 0.8, false);
    }
}

// Uniform tenor spacing. Missing nodes break the path and clamp its end tangents.
fn spline(nodes: &Nodes, mut segment: impl FnMut(Point, Point, usize)) {
    for (i, pair) in nodes.windows(2).enumerate() {
        let (Some(a), Some(b)) = (pair[0], pair[1]) else {
            continue;
        };
        let before = nodes[i.saturating_sub(1)].unwrap_or(a);
        let after = nodes[(i + 2).min(6)].unwrap_or(b);
        let steps = ((b.0 - a.0) / 4.0).ceil().max(4.0) as usize;
        let mut prev = a;
        for k in 1..=steps {
            let t = k as f32 / steps as f32;
            let y = catmull(before.1, a.1, b.1, after.1, t);
            let next = if k == steps {
                b
            } else {
                (a.0 + (b.0 - a.0) * t, y)
            };
            segment(prev, next, k - 1);
            prev = next;
        }
    }
}

fn catmull(p: f32, a: f32, b: f32, q: f32, t: f32) -> f32 {
    let m0 = (b - p) * 0.5;
    let m1 = (q - a) * 0.5;
    let delta = b - a;
    let y = a + t * (m0 + t * (3.0 * delta - 2.0 * m0 - m1 + t * (m0 + m1 - 2.0 * delta)));
    y.clamp(a.min(b), a.max(b))
}

fn pct(rate: Option<i16>) -> String {
    rate.map_or_else(|| "--".into(), |v| format!("{:.2}%", f32::from(v) / 100.0))
}

fn draw_curve(g: &mut BrailleGrid, data: &TreasuryYield, scale: Scale, ink: Color, latest: bool) {
    let (w, h) = (g.width() - 1.0, g.height() - 1.0);
    let mut prev = None::<(f64, f64)>;
    let priority = if latest { 4 } else { 3 };
    for (i, value) in data.basis_points.iter().enumerate() {
        let Some(value) = *value else {
            prev = None;
            continue;
        };
        let p = (w * i as f64 / 6.0, h * f64::from(scale.level(value)));
        if let Some((x, y)) = prev {
            if latest {
                g.line((x, y), p, ink, priority);
            } else {
                let steps = ((p.0 - x).max((p.1 - y).abs()) / 4.0).ceil().max(1.0) as usize;
                for n in 1..steps {
                    let f = n as f64 / steps as f64;
                    g.dot(x + (p.0 - x) * f, y + (p.1 - y) * f, ink, priority);
                }
            }
        }
        g.dot(p.0, p.1, ink, priority);
        prev = Some(p);
    }
}

pub(crate) fn demo(snap: &mut Snapshot) {
    let curve = TreasuryCurve {
        latest: TreasuryYield {
            date: "2026-10-01".into(),
            basis_points: [
                Some(390),
                Some(351),
                Some(340),
                Some(348),
                Some(370),
                Some(402),
                Some(446),
            ],
        },
        prior: Some(TreasuryYield {
            date: "2026-09-30".into(),
            basis_points: [
                Some(387),
                Some(356),
                Some(344),
                Some(359),
                Some(379),
                Some(409),
                Some(450),
            ],
        }),
    };
    snap.lines.push("Simulated par yield curve".into());
    snap.treasury = Some(Arc::new(curve));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid_view::tests::{check_modes, pixels};

    #[test]
    fn treasury_ascii_tiny_and_kitty_panels() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let text = check_modes("treasury", snap, render, 1);
        for s in ["NORMAL", "3M 3.90%", "30Y 4.46%", "-11 bp", "+3 bp"] {
            assert!(text.contains(s));
        }
    }

    #[test]
    fn gpu_curve_hits_every_node_and_tracks_prior_changes() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let mut report = snap.treasury.unwrap().as_ref().clone();
        let scale = Scale::new(&report).unwrap();
        let pal = theme::pal();
        let rgba = pixels(375, 175, |pix| draw_gpu(pix, &report, scale, pal.primary));
        for (i, v) in report.latest.basis_points.iter().enumerate() {
            let x = 7 + 60 * i;
            let y = (7.0 + 160.0 * scale.level(v.unwrap())).round() as usize;
            let offset = (y * 375 + x) * 4;
            assert_eq!(rgba[offset..offset + 3], color_rgb(pal.text));
        }
        let sig = signature(&report);
        report.prior.as_mut().unwrap().basis_points[2] = None;
        assert_ne!(signature(&report), sig);
        report.latest.basis_points[5] = Some(335);
        let inverted = pixels(375, 175, |pix| draw_gpu(pix, &report, scale, pal.warn));
        assert_ne!(rgba, inverted);
    }

    #[test]
    fn clamped_spline_never_bridges_a_missing_tenor() {
        let nodes = [
            Some((0.0, 9.0)),
            Some((10.0, 8.0)),
            None,
            Some((30.0, 2.0)),
            None,
            None,
            None,
        ];
        let mut points = Vec::new();
        spline(&nodes, |_, p, _| points.push(p));
        assert_eq!(points.last(), nodes[1].as_ref());
        assert!(points.iter().all(|p| (8.0..=9.0).contains(&p.1)));
    }
}
