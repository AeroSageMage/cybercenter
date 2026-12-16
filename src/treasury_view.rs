//! Daily Treasury par yields, consecutive reports and term spreads.
use crate::{
    holo::{
        self,
        braille::{BrailleGrid, with_braille},
        cache, color_rgb,
        fb::{self, PixelFb},
        kitty, pip, stage25d as stage,
    },
    model::{Snapshot, TreasuryCurve, TreasuryYield},
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MUTED, TEAL, TEXT, bold, fg, fill, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{
    f32::consts::{PI, TAU},
    sync::Arc,
};

const TENORS: [&str; 7] = ["3M", "6M", "1Y", "2Y", "5Y", "10Y", "30Y"];
const SPREADS: [&str; 3] = ["10Y-2Y", "10Y-3M", "30Y-3M"];
const FRONT: f32 = 0.42;
const BACK: f32 = -0.42;
const PULSE: u64 = 90;
type Point = (f32, f32);
type Nodes = [Option<Point>; 7];
type Spreads = [Option<i32>; 3];

pub(crate) fn render(buf: &mut Buffer, r: Rect, state: &SceneState) {
    let snap = state.snapshots.get("treasury");
    let Some(report) = snap.and_then(|s| s.treasury.as_deref()) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for U.S. Treasury");
        write(buf, row(r, 0), note, fg(MUTED));
        return;
    };
    let wide = r.width >= 96 && r.height >= 24;
    let cached = snap.is_some_and(|s| s.error.is_some());
    headline(buf, r, state.demo, report, cached, wide);
    if r.width < 40 || r.height < 12 {
        write(buf, row(r, 3), &prior_date(report), fg(MUTED));
        write(buf, row(r, 4), "No trading signals", fg(MUTED));
        return;
    }
    if wide {
        cockpit(buf, r, state, report);
    } else {
        compact(buf, r, state, report);
    }
}

fn difference(a: Option<i16>, b: Option<i16>) -> Option<i32> {
    Some(i32::from(a?) - i32::from(b?))
}

fn spreads(report: &TreasuryCurve) -> Spreads {
    let bp = report.latest.basis_points;
    [(5, 3), (5, 0), (6, 0)].map(|(a, b)| difference(bp[a], bp[b]))
}

fn inverted(s: Spreads) -> bool {
    s[..2].iter().flatten().any(|&bp| bp < 0)
}

fn change(report: &TreasuryCurve, i: usize) -> Option<i32> {
    difference(
        report.latest.basis_points[i],
        report.prior.as_ref()?.basis_points[i],
    )
}

fn tint(delta: Option<i32>) -> Color {
    let pal = theme::pal();
    match delta {
        Some(bp) if bp > 0 => pal.warn,
        Some(bp) if bp < 0 => pal.secondary,
        Some(_) => pal.primary,
        None => pal.muted,
    }
}

fn bp_text(v: Option<i32>) -> String {
    v.map_or_else(|| "-- bp".into(), |bp| format!("{bp:+} bp"))
}

fn prior_date(report: &TreasuryCurve) -> String {
    report.prior.as_ref().map_or_else(
        || "Prior report unavailable".into(),
        |p| format!("Prior report {}", p.date),
    )
}

fn regime(s: Spreads) -> (&'static str, Color) {
    let p = theme::pal();
    if inverted(s) {
        ("! INVERTED", p.alert)
    } else if s[..2].contains(&None) {
        ("PARTIAL", p.muted)
    } else if s[..2].contains(&Some(0)) {
        ("FLAT", p.warn)
    } else {
        ("NORMAL", p.primary)
    }
}

fn source(demo: bool) -> &'static str {
    if demo { "DEMO" } else { "U.S. TREASURY" }
}

fn headline(
    buf: &mut Buffer,
    r: Rect,
    demo: bool,
    report: &TreasuryCurve,
    cached: bool,
    wide: bool,
) {
    let date = format!("{} / {}", source(demo), report.latest.date);
    let data = report.latest.basis_points;
    let yields = format!("2Y {}    10Y {}", pct(data[3]), pct(data[5]));
    let s = spreads(report);
    let slope = format!("10Y - 2Y  {}", bp_text(s[0]));
    let (badge, ink) = regime(s);
    let top = row(r, 0);
    fill(buf, top, BAR);
    write(buf, top, &date, bold(theme::pal().primary));
    if wide {
        write(
            buf,
            Rect::new(r.x + 28, r.y, r.width - 28, 1),
            &format!("{yields}    {slope}"),
            bold(TEXT),
        );
    } else {
        write(buf, row(r, 1), &yields, fg(TEXT));
        write(buf, row(r, 2), &slope, bold(TEAL));
    }
    if r.width >= 33 {
        let status = if wide { top } else { row(r, 2) };
        right(buf, status, badge, bold(theme::pal().base).bg(ink));
    }
    if cached {
        let w = if wide { r.width - 12 } else { r.width };
        right(buf, Rect { width: w, ..top }, "[CACHED]", bold(AMBER));
    }
}

fn compact(buf: &mut Buffer, r: Rect, state: &SceneState, report: &TreasuryCurve) {
    let header = row(r, 3);
    fill(buf, header, BAR);
    write(buf, header, "PAR YIELD (%)", bold(TEAL));
    right(buf, header, "LATEST / PRIOR", fg(MUTED));
    let plot = Rect {
        y: r.y + 4,
        height: r.height - 8,
        ..r
    };
    surface(buf, plot, state, report, false);
    let strip = Rect {
        y: plot.bottom(),
        height: 2,
        ..r
    };
    tenor_strip(buf, strip, report, state.ascii);
    write(buf, row(r, r.height - 2), &prior_date(report), fg(MUTED));
    right(buf, row(r, r.height - 1), "No trading signals", fg(MUTED));
    write(buf, row(r, r.height - 1), source(state.demo), fg(TEAL));
}

fn column(r: Rect, i: usize, count: usize) -> Rect {
    let x = |k| r.x + (usize::from(r.width) * k / count) as u16;
    Rect::new(x(i), r.y, x(i + 1) - x(i), r.height)
}

fn tenor_strip(buf: &mut Buffer, r: Rect, report: &TreasuryCurve, ascii: bool) {
    fill(buf, row(r, 0), BAR);
    for (i, name) in TENORS.iter().enumerate() {
        let cell = column(r, i, TENORS.len());
        let value = pct(report.latest.basis_points[i]);
        let delta = change(report, i);
        let (label, detail, ink) = if r.width >= 76 {
            (format!("{name} {value}"), bp_text(delta), tint(delta))
        } else {
            (name.to_string(), value, TEXT)
        };
        centered(buf, row(cell, 0), &label, theme::pal().primary, ascii);
        centered(buf, row(cell, 1), &detail, ink, ascii);
    }
}

fn centered(buf: &mut Buffer, r: Rect, label: &str, ink: Color, ascii: bool) {
    let pad = r.width.saturating_sub(label.len() as u16) / 2;
    pip::put_pal_text(
        buf,
        Rect {
            x: r.x + pad,
            width: r.width - pad,
            ..r
        },
        label,
        ink,
        true,
        ascii,
    );
}

fn cockpit(buf: &mut Buffer, r: Rect, state: &SceneState, report: &TreasuryCurve) {
    let w = (u32::from(r.width) * 58 / 100) as u16;
    let left = Rect::new(r.x, r.y + 1, w, r.height - 2);
    let deck = Rect::new(left.right() + 1, left.y, r.width - w - 1, left.height);
    let top = row(left, 0);
    fill(buf, top, BAR);
    write(buf, top, "PAR YIELD (%)", bold(TEAL));
    right(buf, top, "PRIOR  o  /  LATEST  +   |   25 bp", fg(TEXT));
    surface(
        buf,
        Rect {
            y: left.y + 1,
            height: left.height - 1,
            ..left
        },
        state,
        report,
        true,
    );
    let table_h = if deck.height >= 36 { 16 } else { 9 };
    let dossier_h = if deck.height >= 30 { 7 } else { 5 };
    let gauges = Rect {
        height: deck.height - table_h - dossier_h,
        ..deck
    };
    dial_cluster(buf, gauges, state, report);
    let table = Rect {
        y: gauges.bottom(),
        height: table_h,
        ..deck
    };
    analytics(buf, table, report, state.ascii);
    dossier(
        buf,
        Rect {
            y: table.bottom(),
            height: dossier_h,
            ..deck
        },
        report,
    );
    let footer = row(r, r.height - 1);
    fill(buf, footer, BAR);
    write(
        buf,
        footer,
        &format!(
            "{}   /   DAILY PAR YIELDS   /   CHANGE IN BASIS POINTS",
            source(state.demo)
        ),
        fg(TEAL),
    );
    right(buf, footer, "No trading signals", bold(TEXT));
}

fn analytics(buf: &mut Buffer, r: Rect, report: &TreasuryCurve, ascii: bool) {
    fill(buf, row(r, 0), BAR);
    write(
        buf,
        row(r, 0),
        "TENOR   LATEST   PRIOR  CHG BP SHIFT BAR",
        bold(TEAL),
    );
    let max = (0..7)
        .filter_map(|i| change(report, i))
        .map(i32::unsigned_abs)
        .max()
        .unwrap_or(0)
        .max(1);
    let stride = if r.height == 16 { 2 } else { 1 };
    for (i, name) in TENORS.iter().enumerate() {
        let line = row(r, 1 + stride * i as u16);
        let now = pct(report.latest.basis_points[i]);
        let old = pct(report.prior.as_ref().and_then(|p| p.basis_points[i]));
        let delta = change(report, i);
        let txt = delta.map_or_else(|| "--".into(), |v| format!("{v:+}"));
        write(buf, line, &format!("{name:<6}{now:>8}{old:>8}"), fg(TEXT));
        right(buf, Rect { width: 30, ..line }, &txt, bold(tint(delta)));
        let track = if stride == 2 {
            row(r, 2 + stride * i as u16)
        } else {
            Rect {
                x: r.x + 32,
                width: r.width - 32,
                ..line
            }
        };
        shift_bar(buf, track, delta, max, ascii);
    }
    let last = row(r, r.height - 1);
    let scale = if stride == 2 {
        last
    } else {
        Rect {
            x: r.x + 32,
            width: r.width - 32,
            ..last
        }
    };
    write(buf, scale, &format!("-{max}"), fg(theme::pal().secondary));
    right(buf, scale, &format!("+{max}"), fg(AMBER));
}

fn shift_bar(buf: &mut Buffer, r: Rect, v: Option<i32>, max: u32, ascii: bool) {
    let half = (r.width - 1) / 2;
    write(
        buf,
        r,
        &if ascii { "-" } else { "⠤" }.repeat(usize::from(r.width)),
        fg(GRID),
    );
    let mid = r.x + half;
    write(
        buf,
        Rect::new(mid, r.y, 1, 1),
        if v.is_some() { "|" } else { "?" },
        fg(MUTED),
    );
    let Some(bp) = v else {
        return;
    };
    let n = (u32::from(half) * bp.unsigned_abs()).div_ceil(max) as u16;
    let x = if bp < 0 { mid - n } else { mid + 1 };
    write(
        buf,
        Rect::new(x, r.y, n, 1),
        &if ascii { "=" } else { "⣿" }.repeat(usize::from(n)),
        bold(tint(v)),
    );
}

fn dossier(buf: &mut Buffer, r: Rect, report: &TreasuryCurve) {
    let rates = report.latest.basis_points;
    fill(buf, row(r, 0), BAR);
    write(buf, row(r, 0), "CURVE SHAPE", bold(TEAL));
    right(buf, row(r, 0), "TERM SPREADS", fg(MUTED));
    for (i, (label, a, b)) in [
        ("SHORT 2Y-3M", 0, 3),
        ("BELLY 10Y-2Y", 3, 5),
        ("LONG 30Y-10Y", 5, 6),
    ]
    .into_iter()
    .enumerate()
    {
        let line = row(r, 1 + i as u16);
        let bp = difference(rates[b], rates[a]);
        write(buf, line, label, fg(TEXT));
        right(buf, line, &bp_text(bp), bold(tint(bp)));
    }
    if r.height > 5 {
        write(buf, row(r, 4), "REFERENCE DATES", bold(TEAL));
        write(
            buf,
            row(r, 5),
            &format!("Latest report {}", report.latest.date),
            fg(TEXT),
        );
    }
    write(buf, row(r, r.height - 1), &prior_date(report), fg(MUTED));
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

fn gpu_enabled(state: &SceneState) -> bool {
    !state.ascii && !state.reduced_color && kitty::is_active()
}

fn surface(
    buf: &mut Buffer,
    r: Rect,
    state: &SceneState,
    report: &TreasuryCurve,
    show_yields: bool,
) {
    let Some(scale) = Scale::new(report) else {
        write(buf, row(r, 0), "Par yields unavailable", fg(MUTED));
        return;
    };
    if gpu_enabled(state)
        && kitty::render_panel_raw(r, signature(report, state.tick), |pix| {
            draw_gpu(pix, report, scale, state.tick)
        })
    {
        holo::register_rect(r);
    } else {
        with_braille(r, buf, state.ascii, state.reduced_color, |g| {
            braille_surface(g, report, scale)
        });
    }
    let latest = (show_yields && r.width >= 62).then_some(&report.latest);
    callouts(buf, r, latest, scale, state.ascii);
}

fn signature(report: &TreasuryCurve, tick: u64) -> u64 {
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

    let hash = holo::sig_hash(&[
        823,
        data.finish(),
        u64::from(holo::palette_hash(theme::pal())),
    ]);
    if inverted(spreads(report)) {
        holo::sig_hash(&[hash, stage::anim_step(tick, PULSE)])
    } else {
        hash
    }
}

// Fit the projected cuboid to the panel. World-space depth is shared by the
// glass, the grid and cell callouts even when terminal cell proportions vary.
#[derive(Clone, Copy)]
struct Stage {
    cam: stage::OrthoCam25,
    origin: Point,
    factor: Point,
    scale: Scale,
}

impl Stage {
    fn new(w: f32, h: f32, scale: Scale) -> Self {
        let cam = stage::OrthoCam25::new(-0.34, 0.42, 0.0, 0.0, 1.0, 8.0);
        let mut lo = (f32::INFINITY, f32::INFINITY);
        let mut hi = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for x in [-1.5, 1.5] {
            for y in [-0.65, 0.65] {
                for z in [BACK, FRONT] {
                    let (p, _, _) = cam.project((x, y, z));
                    lo = (lo.0.min(p.0), lo.1.min(p.1));
                    hi = (hi.0.max(p.0), hi.1.max(p.1));
                }
            }
        }
        let factor = (w * 0.84 / (hi.0 - lo.0), h * 0.76 / (hi.1 - lo.1));
        let origin = (w * 0.095 - lo.0 * factor.0, h * 0.065 - lo.1 * factor.1);
        Self {
            cam,
            origin,
            factor,
            scale,
        }
    }

    fn point(self, i: usize, level: f32, z: f32) -> Point {
        let (p, _, _) = self
            .cam
            .project((i as f32 * 0.5 - 1.5, 0.65 - level * 1.3, z));
        (
            self.origin.0 + p.0 * self.factor.0,
            self.origin.1 + p.1 * self.factor.1,
        )
    }

    fn nodes(self, data: &TreasuryYield, z: f32) -> Nodes {
        std::array::from_fn(|i| Some(self.point(i, self.scale.level(data.basis_points[i]?), z)))
    }

    fn levels(self) -> impl Iterator<Item = (i32, f32)> {
        let Scale { lo, hi } = self.scale;
        (lo..=hi)
            .step_by(25)
            .map(move |bp| (bp, (hi - bp) as f32 / (hi - lo) as f32))
    }

    fn grid(self, mut line: impl FnMut(Point, Point, bool)) {
        for i in 0..7 {
            let corner = self.point(i, 1.0, BACK);
            line(self.point(i, 0.0, BACK), corner, false);
            line(corner, self.point(i, 1.0, FRONT), true);
        }
        for k in 0..=6 {
            let z = BACK + (FRONT - BACK) * k as f32 / 6.0;
            line(self.point(0, 1.0, z), self.point(6, 1.0, z), k == 6);
        }
        for (_, v) in self.levels() {
            line(self.point(0, v, BACK), self.point(6, v, BACK), true);
        }
    }

    fn backdrop(self, pix: &mut PixelFb) {
        let pal = theme::pal();
        fb::draw_cockpit_backdrop(pix);
        let wall = [
            self.point(0, 0.0, BACK),
            self.point(6, 0.0, BACK),
            self.point(6, 1.0, BACK),
            self.point(0, 1.0, BACK),
        ];
        stage::fill_scan_quad(pix, wall, color_rgb(pal.secondary), 30);
        let edge = color_rgb(pal.edge);
        self.grid(|a, b, major| {
            let (rgb, opacity) = if major {
                (color_rgb(pal.secondary), 0.40)
            } else {
                (edge, 0.82)
            };
            pix.line_aa(a, b, rgb, 0.58, 0.0, opacity, false);
        });
        stage::draw_chamber_frame(pix, edge, color_rgb(pal.primary));
    }
}

fn callouts(buf: &mut Buffer, r: Rect, latest: Option<&TreasuryYield>, scale: Scale, ascii: bool) {
    let scene = Stage::new(f32::from(r.width), f32::from(r.height), scale);
    let pal = theme::pal();
    for (i, name) in TENORS.iter().enumerate() {
        let (x, y) = scene.point(i, 1.0, FRONT);
        let width = if r.width >= 62 { 7 } else { 4 };
        let left = (x as u16).saturating_sub(width / 2).min(r.width - width);
        let top = (y as u16 + 1).min(r.height - 2);
        let line = Rect::new(r.x + left, r.y + top, width, 1);
        centered(buf, line, name, pal.secondary, ascii);
        if let Some(latest) = latest {
            centered(
                buf,
                Rect {
                    y: line.y + 1,
                    ..line
                },
                &pct(latest.basis_points[i]),
                pal.text,
                ascii,
            );
        }
    }
    let mut last = r.height;
    for (bp, level) in scene.levels() {
        let y = scene.point(0, level, BACK).1 as u16;
        if y >= last {
            continue;
        }
        last = y;
        let text = format!("{:.2}", bp as f32 / 100.0);
        pip::put_pal_text(buf, row(r, y), &text, pal.muted, false, ascii);
    }
}

fn draw_gpu(pix: &mut PixelFb, report: &TreasuryCurve, scale: Scale, tick: u64) {
    let scene = Stage::new(pix.w as f32, pix.h as f32, scale);
    let key = cache::BackdropKey {
        tag: 848,
        w: pix.w as u16,
        h: pix.h as u16,
        pal_hash: holo::palette_hash(theme::pal()),
        params: holo::sig_hash(&[scale.lo as u64, scale.hi as u64]),
    };
    cache::get_or_render(pix, key, false, |pix| scene.backdrop(pix));
    let latest = scene.nodes(&report.latest, FRONT);
    let old = report
        .prior
        .as_ref()
        .map_or([None; 7], |data| scene.nodes(data, BACK));
    let pal = theme::pal();
    let rgb = color_rgb(pal.primary);
    let s = spreads(report);
    if inverted(s) {
        warning_plane(pix, scene, s, stage::anim_phase(tick, PULSE));
    }
    for (i, node) in latest.iter().enumerate() {
        if let Some(a) = node {
            let foot = scene.point(i, 1.0, FRONT);
            pix.line_aa(*a, foot, rgb, 0.95, 4.0, 0.57, true);
            stage::draw_ellipse_ring(pix, foot, 6.0, 2.6, rgb, 0.9, 0.95, 0);
        }
    }
    glass(pix, report, &old, &latest);
    draw_prior(pix, report, &old, &latest);
    spline(&latest, |a, b, _| {
        pix.line_aa(a, b, rgb, 1.35, 4.2, 0.94, true)
    });
    for (x, y) in latest.into_iter().flatten() {
        pix.dot_glow(x, y, rgb, 2.7, 11.0, 0.82, true);
        pix.ring_aa(x, y, 6.3, rgb, 0.98, 2.2, 0.94, true);
        pix.pixel_blip(x, y, rgb, color_rgb(pal.text), 3);
    }
}

fn warning_plane(pix: &mut PixelFb, scene: Stage, s: Spreads, phase: f32) {
    let p = theme::pal();
    let alpha = 0.5 + 0.5 * (TAU * phase).sin();
    let rgb = stage::lerp_rgb(color_rgb(p.alert), color_rgb(p.warn), alpha * 0.45);
    for (bp, i, z) in [(s[0], 3, 0.15), (s[1], 0, -0.15)] {
        if !bp.is_some_and(|v| v < 0) {
            continue;
        }
        let q = [
            scene.point(i, 1.0, z),
            scene.point(i, 0.0, z),
            scene.point(5, 0.0, z),
            scene.point(5, 1.0, z),
        ];
        stage::fill_scan_quad(pix, q, rgb, 40 + (22.0 * alpha) as u32);
        for k in 0..4 {
            pix.line_aa(
                q[k],
                q[(k + 1) % 4],
                rgb,
                0.9,
                2.5,
                0.52 + 0.24 * alpha,
                true,
            );
        }
    }
}

fn draw_prior(pix: &mut PixelFb, report: &TreasuryCurve, old: &Nodes, latest: &Nodes) {
    let prior = color_rgb(theme::pal().secondary);
    spline(old, |a, b, k| {
        if k % 3 != 2 {
            pix.line_aa(a, b, prior, 0.85, 1.2, 0.95, true);
        }
    });
    for (i, node) in old.iter().enumerate() {
        let Some(a) = *node else {
            continue;
        };
        if let Some(b) = latest[i] {
            arrow(pix, a, b, color_rgb(tint(change(report, i))));
        }
        pix.ring_aa(a.0, a.1, 4.3, prior, 0.95, 1.8, 0.97, true);
    }
}

fn arrow(pix: &mut PixelFb, a: Point, b: Point, rgb: [u8; 3]) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let d = dx.hypot(dy).max(1.0);
    let (u, v) = (dx / d, dy / d);
    let tip = (a.0 + dx * 0.69, a.1 + dy * 0.69);
    pix.line_aa(a, b, rgb, 0.85, 2.7, 0.84, true);
    for side in [-1.0, 1.0] {
        let tail = (
            tip.0 - 6.0 * u - side * 3.5 * v,
            tip.1 - 6.0 * v + side * 3.5 * u,
        );
        pix.line_aa(tail, tip, rgb, 1.0, 1.8, 0.98, true);
    }
}

#[derive(Clone, Copy)]
struct Span {
    a: Point,
    b: Point,
    before: f32,
    after: f32,
}

impl Span {
    fn new(nodes: &Nodes, i: usize) -> Option<Self> {
        let (a, b) = (nodes[i]?, nodes[i + 1]?);
        Some(Self {
            a,
            b,
            before: nodes[i.saturating_sub(1)].unwrap_or(a).1,
            after: nodes[(i + 2).min(6)].unwrap_or(b).1,
        })
    }

    fn sample(self, t: f32) -> Point {
        if t == 1.0 {
            return self.b;
        }
        (
            self.a.0 + (self.b.0 - self.a.0) * t,
            catmull(self.before, self.a.1, self.b.1, self.after, t),
        )
    }
}

// Sample the same two clamped splines at matched tenor fractions. Neither
// edge can contribute a quad unless both endpoints of both reports exist.
fn glass(pix: &mut PixelFb, report: &TreasuryCurve, old: &Nodes, latest: &Nodes) {
    for i in 0..6 {
        let (Some(back), Some(front)) = (Span::new(old, i), Span::new(latest, i)) else {
            continue;
        };
        let mut prev = (back.a, front.a);
        let colors = [i, i + 1].map(|j| color_rgb(tint(change(report, j))));
        for k in 1..=24 {
            let t = k as f32 / 24.0;
            let pair = (back.sample(t), front.sample(t));
            let rgb = colors[usize::from(k > 12)];
            stage::fill_scan_quad(pix, [prev.0, pair.0, pair.1, prev.1], rgb, 126);
            if k % 4 == 0 {
                pix.line_aa(pair.0, pair.1, rgb, 0.52, 0.0, 0.36, true);
            }
            prev = pair;
        }
    }
}

fn spline(nodes: &Nodes, mut segment: impl FnMut(Point, Point, usize)) {
    for i in 0..6 {
        let Some(span) = Span::new(nodes, i) else {
            continue;
        };
        let steps = ((span.b.0 - span.a.0) / 4.0).ceil().max(4.0) as usize;
        let mut prev = span.a;
        for k in 1..=steps {
            let next = span.sample(k as f32 / steps as f32);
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

fn pt(p: Point) -> (f64, f64) {
    (f64::from(p.0), f64::from(p.1))
}

fn braille_surface(g: &mut BrailleGrid, report: &TreasuryCurve, scale: Scale) {
    let scene = Stage::new(g.width() as f32, g.height() as f32, scale);
    scene.grid(|a, b, _| g.line(pt(a), pt(b), GRID, 1));
    let latest = scene.nodes(&report.latest, FRONT);
    if let Some(prior) = &report.prior {
        let old = scene.nodes(prior, BACK);
        spline(&old, |a, _, _| g.dot(a.0.into(), a.1.into(), TEAL, 3));
        for (i, node) in old.iter().enumerate() {
            if let Some(a) = node {
                g.ring(pt(*a), 1.3, TEAL, 3);
                if let Some(b) = latest[i] {
                    g.line(pt(*a), pt(b), tint(change(report, i)), 2);
                }
            }
        }
    }
    let ink = regime(spreads(report)).1;
    spline(&latest, |a, b, _| g.line(pt(a), pt(b), ink, 4));
    for (i, node) in latest.iter().enumerate() {
        if let Some(a) = node {
            g.line(pt(*a), pt(scene.point(i, 1.0, FRONT)), TEAL, 2);
            g.ring(pt(*a), 1.5, ink, 4);
            g.dot(a.0.into(), a.1.into(), TEXT, 5);
        }
    }
}

#[derive(Clone, Copy)]
struct Dial {
    pivot: Point,
    radius: f32,
}

impl Dial {
    fn new(w: f32, h: f32, i: usize) -> Self {
        let radius = (w * 0.138).min(h * 0.63);
        Self {
            pivot: (w * (i as f32 + 0.5) / 3.0, h * 0.47 + radius * 0.5),
            radius,
        }
    }
    fn point(self, fraction: f32, r: f32) -> Point {
        let a = PI * (1.0 + fraction);
        (
            self.pivot.0 + self.radius * r * a.cos(),
            self.pivot.1 + self.radius * r * a.sin(),
        )
    }
    fn needle(self, bp: i32, limit: i32) -> Point {
        let fraction = 0.5 + bp as f32 / (2.0 * limit as f32);
        self.point(fraction.clamp(0.0, 1.0), 0.92)
    }
    fn draw(self, pix: &mut PixelFb, v: Option<i32>, limit: i32) {
        let pal = theme::pal();
        let (x, y) = self.pivot;
        let r = self.radius;
        for (a, b, ink) in [(PI, 1.5 * PI, pal.alert), (1.5 * PI, TAU, pal.primary)] {
            stage::draw_arc_band(pix, self.pivot, r * 0.80, r, a, b, color_rgb(ink), 0.76);
        }
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            let inner = if i % 5 == 0 { 0.70 } else { 0.77 };
            pix.line_aa(
                self.point(t, inner),
                self.point(t, 0.98),
                color_rgb(pal.text),
                0.63,
                0.0,
                0.82,
                false,
            );
        }
        let core = color_rgb(pal.text);
        pix.line_aa(
            self.point(0.5, 0.60),
            self.point(0.5, 1.07),
            core,
            1.1,
            2.0,
            0.95,
            true,
        );
        pix.line_aa(
            self.point(0.0, 1.0),
            self.point(1.0, 1.0),
            color_rgb(pal.edge),
            0.7,
            0.0,
            0.9,
            false,
        );
        if let Some(bp) = v {
            let rgb = color_rgb(if bp < 0 { pal.warn } else { pal.primary });
            let tip = self.needle(bp, limit);
            pix.line_aa(self.pivot, tip, rgb, 1.55, 4.4, 1.0, true);
            pix.pixel_blip(tip.0, tip.1, rgb, core, 2);
            pix.ring_aa(x, y, 5.0, rgb, 1.3, 3.0, 0.9, true);
            pix.dot_glow(x, y, core, 1.8, 4.6, 0.94, true);
        }
    }

    fn braille(self, g: &mut BrailleGrid, v: Option<i32>, limit: i32) {
        let p = theme::pal();
        for i in 0..60 {
            let a = self.point(i as f32 / 60.0, 1.0);
            let b = self.point((i + 1) as f32 / 60.0, 1.0);
            g.line(pt(a), pt(b), if i < 30 { p.alert } else { p.primary }, 2);
        }
        g.line(
            pt(self.point(0.5, 0.65)),
            pt(self.point(0.5, 1.08)),
            TEXT,
            3,
        );
        if let Some(bp) = v {
            g.line(pt(self.pivot), pt(self.needle(bp, limit)), TEXT, 4);
        }
    }
}

fn dial_cluster(buf: &mut Buffer, r: Rect, state: &SceneState, report: &TreasuryCurve) {
    let s = spreads(report);
    let max = s.into_iter().flatten().map(i32::abs).max().unwrap_or(0);
    let limit = (max.max(100) + 49) / 50 * 50;
    let head = row(r, 0);
    fill(buf, head, BAR);
    write(buf, head, "SPREAD REGIME", bold(TEAL));
    right(buf, head, &format!("-{limit} / 0 / +{limit} bp"), fg(TEXT));
    let comparison = if r.height >= 15 { 5 } else { 0 };
    let body = Rect {
        y: r.y + 1,
        height: r.height - 1 - comparison,
        ..r
    };
    let sig = holo::sig_hash(&[
        826,
        u64::from(holo::palette_hash(theme::pal())),
        s[0].map_or(u64::MAX, |v| v as u32 as u64),
        s[1].map_or(u64::MAX, |v| v as u32 as u64),
        s[2].map_or(u64::MAX, |v| v as u32 as u64),
    ]);
    if gpu_enabled(state) && kitty::render_panel_raw(body, sig, |pix| draw_dials(pix, s, limit)) {
        holo::register_rect(body);
    } else {
        with_braille(body, buf, state.ascii, state.reduced_color, |g| {
            for (i, v) in s.into_iter().enumerate() {
                Dial::new(g.width() as f32, g.height() as f32, i).braille(g, v, limit);
            }
        });
    }
    for (i, v) in s.into_iter().enumerate() {
        let cell = column(body, i, SPREADS.len());
        centered(
            buf,
            row(cell, 0),
            SPREADS[i],
            theme::pal().text,
            state.ascii,
        );
        dial_readout(buf, cell, v, limit, state.ascii);
    }
    if comparison > 0 {
        spread_history(
            buf,
            Rect {
                y: body.bottom(),
                height: comparison,
                ..r
            },
            report,
            s,
        );
    }
}

fn dial_readout(buf: &mut Buffer, cell: Rect, v: Option<i32>, limit: i32, ascii: bool) {
    let p = theme::pal();
    let (status, ink) = match v {
        Some(bp) if bp < 0 => ("INVERTED", p.alert),
        Some(0) => ("FLAT", p.warn),
        Some(_) => ("POSITIVE", p.primary),
        None => ("N/A", p.muted),
    };
    let last = cell.height - 1;
    centered(buf, row(cell, last), &bp_text(v), ink, ascii);
    if cell.height >= 12 {
        centered(buf, row(cell, last - 2), status, ink, ascii);
        centered(buf, row(cell, 2), "0 bp", p.muted, ascii);
    }
    if cell.height >= 16 {
        let labels = row(cell, 4);
        pip::put_pal_text(buf, labels, &format!("-{limit}"), p.muted, false, ascii);
        pip::put_pal_right(buf, labels, &format!("+{limit}"), p.muted, false, ascii);
    }
}

fn spread_history(buf: &mut Buffer, r: Rect, report: &TreasuryCurve, s: Spreads) {
    fill(buf, row(r, 0), BAR);
    write(buf, row(r, 0), "SPREAD    PRIOR     NOW", bold(TEAL));
    right(buf, row(r, 0), "CHANGE", bold(TEAL));
    for (i, (a, b)) in [(5, 3), (5, 0), (6, 0)].into_iter().enumerate() {
        let old = report
            .prior
            .as_ref()
            .and_then(|p| difference(p.basis_points[a], p.basis_points[b]));
        let change = s[i].zip(old).map(|(v, p)| v - p);
        let line = row(r, 1 + i as u16);
        write(
            buf,
            line,
            &format!("{:<7}{:>9}{:>9}", SPREADS[i], bp_text(old), bp_text(s[i])),
            fg(TEXT),
        );
        right(buf, line, &bp_text(change), bold(tint(change)));
    }
    write(buf, row(r, 4), "Negative spread = inversion", fg(MUTED));
}

fn draw_dials(pix: &mut PixelFb, s: Spreads, limit: i32) {
    fb::draw_cockpit_backdrop(pix);
    let pal = theme::pal();
    for (i, v) in s.into_iter().enumerate() {
        let dial = Dial::new(pix.w as f32, pix.h as f32, i);
        dial.draw(pix, v, limit);
        let x = dial.pivot.0;
        for offset in [-0.85, 0.85] {
            let a = x + offset * dial.radius;
            let edge = color_rgb(pal.edge);
            pix.line_aa(
                (a, dial.pivot.1 + 6.0),
                (a, pix.h as f32 * 0.93),
                edge,
                0.6,
                1.0,
                0.65,
                false,
            );
        }
    }
    stage::draw_chamber_frame(pix, color_rgb(pal.edge), color_rgb(pal.secondary));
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
    use crate::grid_view::tests::{ascii_text, check_modes, pixels, test_state};

    #[test]
    fn treasury_ascii_tiny_and_kitty_panels() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let text = check_modes("treasury", snap, render, 1);
        for s in ["NORMAL", "3M 3.90%", "30Y 4.46%", "-11 bp", "+3 bp"] {
            assert!(text.contains(s));
        }
        for value in ["3.90%", "3.51%", "3.40%", "3.70%", "4.46%"] {
            assert_eq!(text.matches(value).count(), 1);
        }
    }

    #[test]
    fn curve_shape_rows_match_signed_term_spreads() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let text = ascii_text("treasury", &snap, render, 160, 50, true);
        let header = text.find("CURVE SHAPE").unwrap();
        let width = 160 - header % 160;
        for (i, (label, value)) in [
            ("SHORT 2Y-3M", "-42 bp"),
            ("BELLY 10Y-2Y", "+54 bp"),
            ("LONG 30Y-10Y", "+44 bp"),
        ]
        .into_iter()
        .enumerate()
        {
            let start = header + (i + 1) * 160;
            let row = &text[start..start + width];
            assert_eq!(row.strip_prefix(label).unwrap().trim(), value);
        }
    }

    #[test]
    fn narrow_tenor_values_clip_to_ascii() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        for bp in [1000, -125] {
            Arc::make_mut(snap.treasury.as_mut().unwrap())
                .latest
                .basis_points[0] = Some(bp);
            let text = ascii_text("treasury", &snap, render, 40, 12, true);
            assert!(text.is_ascii(), "{text}");
            assert!(text.contains(&pct(Some(bp))[..5]));
        }
    }

    #[test]
    fn cached_curve_without_prior_keeps_latest_and_marks_missing_changes() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        snap.error = Some("offline".into());
        Arc::make_mut(snap.treasury.as_mut().unwrap()).prior = None;
        for (w, h) in [(80, 24), (160, 50)] {
            let text = ascii_text("treasury", &snap, render, w, h, false);
            for label in ["[CACHED]", "Prior report unavailable", "10Y 4.02%", "-- bp"] {
                assert!(text.contains(label), "{label} at {w}x{h}");
            }
            assert!(text[text.len() - usize::from(w)..].starts_with("U.S. TREASURY"));
        }
    }

    #[test]
    fn empty_yields_have_no_curve_or_spreads() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = Arc::make_mut(snap.treasury.as_mut().unwrap());
        report.latest.basis_points = [None; 7];
        report.prior.as_mut().unwrap().basis_points = [None; 7];
        for (w, h) in [(40, 12), (160, 50)] {
            let text = ascii_text("treasury", &snap, render, w, h, true);
            assert!(text.contains("Par yields unavailable"));
            assert!(text.contains("PARTIAL"));
            assert!(text.contains("10Y - 2Y  -- bp"));
            assert!(!text.contains("0.00%"));
        }
    }

    #[test]
    fn demo_footer_and_shift_header_fit_at_fullscreen_boundary() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        for w in [80, 96, 97, 160] {
            let text = ascii_text("treasury", &snap, render, w, 24, true);
            assert!(text[text.len() - usize::from(w)..].starts_with("DEMO"));
            assert_eq!(text.contains("SHIFT BAR"), w >= 96);
        }
    }

    #[test]
    fn dial_cluster_reuses_kitty_slot_across_ticks_until_spreads_change() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let mut report = snap.treasury.unwrap().as_ref().clone();
        let snapshots = std::collections::BTreeMap::new();
        let mut state = test_state(&snapshots);
        state.ascii = false;
        let area = Rect::new(0, 0, 41, 10);
        let caps = kitty::GpuCaps {
            mode: kitty::GpuMode::KittyDirect,
            ..Default::default()
        };
        for (tick, bp, dirty) in [(0, 335, true), (30, 335, false), (30, 340, true)] {
            state.tick = tick;
            report.latest.basis_points[5] = Some(bp);
            holo::begin_frame(caps, false, false, false);
            dial_cluster(&mut Buffer::empty(area), area, &state, &report);
            holo::skip_rects(|rects| assert_eq!(rects.len(), 1));
            assert_eq!(kitty::has_pending_work(), dirty);
            kitty::flush_pending(&mut std::io::sink()).unwrap();
        }
        holo::begin_frame(Default::default(), false, false, false);
    }

    #[test]
    fn gpu_surface_and_dials_render_in_every_theme() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let report = snap.treasury.unwrap();
        let scale = Scale::new(&report).unwrap();
        for id in crate::palette::ThemeId::ALL {
            theme::with_palette(id.palette(), || {
                pixels(375, 175, |pix| draw_gpu(pix, &report, scale, 0));
                pixels(246, 91, |pix| draw_dials(pix, spreads(&report), 100));
            });
        }
    }

    #[test]
    fn gpu_curve_hits_every_node_and_tracks_prior_changes() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let mut report = snap.treasury.unwrap().as_ref().clone();
        let scale = Scale::new(&report).unwrap();
        let pal = theme::pal();
        let rgba = pixels(375, 175, |pix| draw_gpu(pix, &report, scale, 0));
        for (i, v) in report.latest.basis_points.iter().enumerate() {
            let (x, y) = Stage::new(375.0, 175.0, scale).point(i, scale.level(v.unwrap()), FRONT);
            let offset = (y.round() as usize * 375 + x.round() as usize) * 4;
            assert_eq!(rgba[offset..offset + 3], color_rgb(pal.text));
        }
        let sig = signature(&report, 0);
        assert_eq!(sig, signature(&report, 30));
        pixels(492, 182, |pix| draw_dials(pix, spreads(&report), 100));
        report.prior.as_mut().unwrap().basis_points[2] = None;
        assert_ne!(signature(&report, 0), sig);
        report.latest.basis_points[5] = Some(335);
        let inverted = pixels(375, 175, |pix| draw_gpu(pix, &report, scale, 0));
        assert_ne!(rgba, inverted);
        assert_ne!(signature(&report, 0), signature(&report, 30));
        assert_ne!(
            inverted,
            pixels(375, 175, |pix| draw_gpu(pix, &report, scale, 30))
        );
    }

    #[test]
    fn isolated_three_month_inversion_animates_and_gaps_break_glass() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let mut curve = snap.treasury.unwrap().as_ref().clone();
        curve.latest.basis_points[0] = Some(420);
        assert_eq!(spreads(&curve), [Some(54), Some(-18), Some(26)]);
        assert_ne!(signature(&curve, 0), signature(&curve, 30));
        curve.latest.basis_points[0] = None;
        assert_eq!(signature(&curve, 0), signature(&curve, 30));
        let a = Some((2.0, 3.0));
        let b = Some((30.0, 20.0));
        let broken = [a, None, b, None, None, None, None];
        let mut pix = PixelFb::default();
        pix.resize_clear(40, 32);
        fb::draw_cockpit_backdrop(&mut pix);
        let before = pix.rgba.clone();
        glass(&mut pix, &curve, &broken, &[b; 7]);
        glass(&mut pix, &curve, &[a; 7], &broken);
        assert_eq!(pix.rgba, before);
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
