//! Daily reference curve comparison; no trading signals.
use crate::{
    holo::braille::{BrailleGrid, with_braille},
    model::{Snapshot, TreasuryCurve, TreasuryYield},
    scenes::SceneState,
    theme::{AMBER, BAR, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, fill, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::sync::Arc;

pub(crate) fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    let snap = state.snapshots.get("treasury");
    let Some(report) = snap.and_then(|s| s.treasury.as_deref()) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("Waiting for U.S. Treasury");
        write(buf, row(area, 0), note, fg(MUTED));
        return;
    };
    let latest = &report.latest;
    let label = if state.demo { "DEMO" } else { "U.S. TREASURY" };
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
    let spread = y10
        .zip(y2)
        .map_or_else(|| "--".into(), |(a, b)| format!("{:+} bp", a - b));
    write(buf, row(area, 2), &format!("10Y - 2Y  {spread}"), fg(TEAL));
    let cached = snap.is_some_and(|s| s.error.is_some());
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
    if area.height < 9 || area.width < 32 {
        return;
    }
    let mut lo = i16::MAX;
    let mut hi = i16::MIN;
    for v in latest
        .basis_points
        .iter()
        .chain(report.prior.iter().flat_map(|p| &p.basis_points))
        .flatten()
    {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    if lo > hi {
        return;
    }
    let lo = lo.div_euclid(25) * 25;
    let hi = ((hi + 24).div_euclid(25) * 25).max(lo + 25);
    let header = row(area, 4);
    fill(buf, header, BAR);
    write(buf, header, "PAR YIELD (%)", bold(MINT));
    if area.width >= 38 && report.prior.is_some() {
        right(buf, header, "LATEST LINE / PRIOR DOTS", fg(MUTED));
    }
    let y_axis = |y| Rect {
        width: 6,
        ..row(area, y)
    };
    write(
        buf,
        y_axis(5),
        &format!("{:.2}", f32::from(hi) / 100.0),
        fg(MUTED),
    );
    write(
        buf,
        y_axis(area.height - 2),
        &format!("{:.2}", f32::from(lo) / 100.0),
        fg(MUTED),
    );
    let plot = Rect::new(area.x + 6, area.y + 5, area.width - 6, area.height - 6);
    with_braille(plot, buf, state.ascii, state.reduced_color, |g| {
        g.grid_hline((g.height() - 1.0) / 2.0, GRID, 2);
        if let Some(p) = &report.prior {
            draw_curve(g, p, lo, hi, false);
        }
        draw_curve(g, latest, lo, hi, true);
    });
    let axis = row(area, area.height - 1);
    for (i, text) in [(0, "3M"), (3, "2Y"), (5, "10Y"), (6, "30Y")] {
        if area.width < 38 && i == 5 {
            continue;
        }
        let offset = if i == 6 {
            area.width - 3
        } else {
            (6 + (area.width - 8) * i / 6).min(area.width - 3)
        };
        write(
            buf,
            Rect::new(area.x + offset, axis.y, area.width - offset, axis.height),
            text,
            fg(MUTED),
        );
    }
}

fn pct(rate: Option<i16>) -> String {
    rate.map_or_else(|| "--".into(), |v| format!("{:.2}%", f32::from(v) / 100.0))
}

fn draw_curve(g: &mut BrailleGrid, data: &TreasuryYield, lo: i16, hi: i16, latest: bool) {
    let (w, h) = (g.width() - 1.0, g.height() - 1.0);
    let mut prev = None::<(f64, f64)>;
    let ink = if latest { MINT } else { TEAL };
    let priority = if latest { 4 } else { 3 };
    for (i, value) in data.basis_points.iter().enumerate() {
        let Some(value) = *value else {
            prev = None;
            continue;
        };
        let p = (
            w * i as f64 / 6.0,
            h * f64::from(hi - value) / f64::from(hi - lo),
        );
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
