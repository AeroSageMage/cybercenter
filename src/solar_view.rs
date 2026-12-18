//! Solar Observatory: volumetric HDR solar disc, coronal magnetic arches, GOES X-ray & Kp bars.
use crate::{
    holo::{self, braille, color_rgb, encode, fb, kitty},
    model::{KpPeriod, KpPhase, Snapshot},
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

pub(crate) fn render(buf: &mut Buffer, r: Rect, state: &SceneState, s: &Snapshot) {
    if r.is_empty() {
        return;
    }
    let top_h = (r.height / 2).clamp(4, 15).min(r.height);
    let w = (r.width * 2 / 5).max(1);
    let image = Rect::new(r.x, r.y, w, top_h);
    holo::geo::render_solar_disc(
        buf,
        Rect {
            height: top_h.saturating_sub(1),
            ..image
        },
        state.tick,
        state.ascii,
        state.reduced_color,
    );
    let label = if w >= 21 {
        "SOLAR DISC / HDR"
    } else {
        "DISC / HDR"
    };
    write(buf, row(image, top_h - 1), label, fg(MUTED));
    let readout = Rect::new(r.x + w + 1, r.y, r.width.saturating_sub(w + 1), top_h);
    if readout.width >= 66 && readout.height >= 12 {
        let metrics_w = 34;
        metrics(
            buf,
            Rect {
                width: metrics_w,
                ..readout
            },
            state,
            s,
        );
        let scope = Rect::new(
            readout.x + metrics_w + 1,
            readout.y,
            readout.width - metrics_w - 1,
            readout.height,
        );
        crate::solar_wind_view::render(buf, scope, state, s);
    } else {
        metrics(buf, readout, state, s);
    }
    let h = r.height - top_h;
    if h < 2 {
        return;
    }
    let body = Rect::new(r.x, r.y + top_h, r.width, h);
    if r.width >= 72 && h >= 5 {
        let half = body.width / 2;
        chart(
            buf,
            Rect {
                width: half - 1,
                ..body
            },
            s,
            "xray",
            state.ascii,
            state.reduced_color,
        );
        chart(
            buf,
            Rect::new(body.x + half, body.y, body.width - half, h),
            s,
            "kp",
            state.ascii,
            state.reduced_color,
        );
    } else {
        let h1 = if h >= 7 { h.div_ceil(2) } else { h };
        chart(
            buf,
            Rect { height: h1, ..body },
            s,
            "xray",
            state.ascii,
            state.reduced_color,
        );
        if h > h1 {
            chart(
                buf,
                Rect::new(body.x, body.y + h1, body.width, h - h1),
                s,
                "kp",
                state.ascii,
                state.reduced_color,
            );
        }
    }
}

fn metrics(buf: &mut Buffer, r: Rect, state: &SceneState, s: &Snapshot) {
    let stride = if r.height >= 10 { 2 } else { 1 };
    if s.histories.is_empty() {
        for (i, line) in s.lines.iter().enumerate() {
            write(buf, row(r, i as u16), line, fg(TEXT));
        }
        return;
    }
    let last = |k: &str| s.histories.get(k).and_then(|v| v.last()).copied();
    let flux = last("xray")
        .map(|v| format!("{v:.2e} W/m²"))
        .unwrap_or_else(|| "—".into());
    let mut kp = crate::maps::number(last("kp"), 2);
    if r.width >= 32
        && let Some(periods) = &s.solar_kp
        && let Some(peak) = kp_predicted_peak(periods, crate::model::now())
    {
        use std::fmt::Write;
        let _ = write!(kp, " | 48h pred max {peak:.1}");
    }
    let vals = [
        ("X-RAY", flux),
        (
            "WIND",
            format!("{} km/s", crate::maps::number(last("wind"), 0)),
        ),
        ("Kp", kp),
        (
            "FLARE",
            s.lines
                .iter()
                .find_map(|s| s.strip_prefix("FLARE  "))
                .unwrap_or("—")
                .to_owned(),
        ),
    ];
    for (i, (key, value)) in vals.iter().enumerate() {
        let l = row(r, (i * stride) as u16);
        write(
            buf,
            l,
            &format!("{key:<6} {value}"),
            bold(if i == 0 { AMBER } else { TEXT }),
        );
        write(buf, l, key, fg(MUTED));
    }
    draw_aurora_metric(buf, r, stride, state);
}

fn draw_aurora_metric(buf: &mut Buffer, r: Rect, stride: usize, state: &SceneState) {
    if r.height < 10 {
        return;
    }
    let Some(aurora) = state
        .snapshots
        .get("aurora")
        .and_then(|snap| snap.aurora.as_deref())
    else {
        return;
    };
    let summary = crate::aurora_view::summary_line(aurora);
    let value = if usize::from(r.width) >= 11 + summary.chars().count() {
        format!("{summary} [V]")
    } else {
        summary
    };
    let line = row(r, (4 * stride) as u16);
    write(buf, line, &format!("AURORA {value}"), bold(TEAL));
    write(buf, line, "AURORA", fg(MUTED));
}

const KP_BIN: u64 = 3 * 3600;
const KP_COLUMNS: usize = 32;
const KP_PAST: usize = KP_COLUMNS / 2;

fn kp_predicted_peak(periods: &[KpPeriod], now: u64) -> Option<f64> {
    let first = now / KP_BIN * KP_BIN;
    periods
        .iter()
        .filter(|p| {
            p.phase == KpPhase::Predicted && p.start >= first && p.start < first + 48 * 3600
        })
        .map(|p| p.index)
        .max_by(f64::total_cmp)
}

fn kp_bins(periods: &[KpPeriod], now: u64) -> [Option<KpPeriod>; KP_COLUMNS] {
    let first = (now / KP_BIN * KP_BIN).saturating_sub(KP_PAST as u64 * KP_BIN);
    let mut bins = [None; KP_COLUMNS];
    for &sample in periods {
        if let Some(bin) = sample.start.checked_sub(first).map(|t| t / KP_BIN)
            && let Some(slot) = bins.get_mut(bin as usize)
        {
            *slot = Some(sample);
        }
    }
    bins
}

fn kp_display_columns(width: usize) -> impl Iterator<Item = (usize, usize, usize)> {
    let count = width.min(KP_COLUMNS);
    (0..count).map(move |i| {
        let x = i * width / count;
        (x, i * KP_COLUMNS / count, (i + 1) * KP_COLUMNS / count)
    })
}

fn kp_timeline(buf: &mut Buffer, r: Rect, periods: &[KpPeriod], now: u64) {
    theme::fill(buf, row(r, 0), BAR);
    let legend = if r.width >= 26 {
        "Kp o=Obs e=Est p=Pred UTC"
    } else {
        "Kp o/e/p UTC"
    };
    write(buf, row(r, 0), legend, bold(TEAL));
    if r.height < 2 || r.width < 6 {
        return;
    }
    let bins = kp_bins(periods, now);
    let plot_height = if r.height >= 4 {
        r.height - 2
    } else {
        r.height - 1
    };
    write(buf, row(r, 1), "9", fg(MUTED));
    if plot_height > 1 {
        write(buf, row(r, plot_height), "0", fg(MUTED));
    }
    if bins.iter().all(Option::is_none) {
        write(
            buf,
            row(Rect::new(r.x + 2, r.y, r.width - 2, r.height), 1),
            "No recent Kp periods",
            fg(MUTED),
        );
        return;
    }
    kp_footer(buf, r);
    let width = usize::from(r.width - 2);
    for (offset, start, end) in kp_display_columns(width) {
        draw_kp_column(buf, r, &bins, plot_height, offset, start, end);
    }
}

fn kp_footer(buf: &mut Buffer, r: Rect) {
    if r.width < 28 || r.height < 4 {
        return;
    }
    let footer = r.y + r.height - 1;
    write(buf, Rect::new(r.x + 2, footer, 4, 1), "-48h", fg(MUTED));
    write(
        buf,
        Rect::new(r.right() - 4, footer, 4, 1),
        "+48h",
        fg(MUTED),
    );
}

fn kp_peak(bins: &[Option<KpPeriod>], start: usize, end: usize) -> Option<&KpPeriod> {
    bins[start..end]
        .iter()
        .flatten()
        .max_by(|a, b| a.index.total_cmp(&b.index).then(a.phase.cmp(&b.phase)))
}

fn kp_glyph(peak: &KpPeriod) -> (&str, Color) {
    match peak.phase {
        KpPhase::Observed => ("o", TEAL),
        KpPhase::Estimated => ("e", TEXT),
        KpPhase::Predicted => ("p", MUTED),
    }
}

fn draw_kp_now(buf: &mut Buffer, r: Rect, x: u16, start: usize, end: usize) {
    if !(start..end).contains(&KP_PAST) || r.height < 4 {
        return;
    }
    let label = Rect::new(x, r.y + r.height - 1, r.right().saturating_sub(x), 1);
    write(buf, label, "^ NOW", fg(MUTED));
}

fn draw_kp_column(
    buf: &mut Buffer,
    r: Rect,
    bins: &[Option<KpPeriod>],
    plot_height: u16,
    offset: usize,
    start: usize,
    end: usize,
) {
    let x = r.x + 2 + offset as u16;
    draw_kp_now(buf, r, x, start, end);
    let Some(peak) = kp_peak(bins, start, end) else {
        return;
    };
    let (sym, color) = kp_glyph(peak);
    let style = fg(if peak.index >= 5.0 { AMBER } else { color });
    let height = ((peak.index * f64::from(plot_height) / 9.0).ceil() as u16).clamp(1, plot_height);
    for y in r.y + plot_height + 1 - height..=r.y + plot_height {
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_symbol(sym).set_style(style);
        }
    }
}

fn chart(buf: &mut Buffer, r: Rect, s: &Snapshot, key: &str, ascii: bool, reduced_color: bool) {
    let flux = key == "xray";
    if !flux && let Some(periods) = &s.solar_kp {
        kp_timeline(buf, r, periods, crate::model::now());
        return;
    }
    theme::fill(buf, row(r, 0), BAR);
    write(buf, row(r, 0), chart_title(flux), bold(chart_color(flux)));
    let Some(data) = s.histories.get(key).filter(|v| !v.is_empty()) else {
        write(buf, row(r, 1), "History unavailable", fg(MUTED));
        return;
    };
    let h = r.height.saturating_sub(1);
    if h == 0 {
        return;
    }
    let x = r.width.min(3);
    let area = Rect::new(r.x + x, r.y + 1, r.width - x, h);
    chart_axes(buf, r, h, flux);
    if flux {
        draw_xray(buf, area, data, s.fetched, ascii, reduced_color);
    } else {
        draw_kp_bars(buf, area, data, s.fetched, ascii, reduced_color);
    }
}

fn chart_title(flux: bool) -> &'static str {
    if flux {
        "GOES X-RAY  /  6h"
    } else {
        "PLANETARY Kp  /  3h bins"
    }
}

fn chart_color(flux: bool) -> Color {
    if flux { AMBER } else { TEAL }
}

fn chart_axes(buf: &mut Buffer, r: Rect, h: u16, flux: bool) {
    write(buf, row(r, 1), if flux { "X" } else { "9" }, fg(MUTED));
    if h > 1 {
        write(buf, row(r, h), if flux { "A" } else { "0" }, fg(MUTED));
    }
}

fn draw_kp_bars(
    buf: &mut Buffer,
    area: Rect,
    data: &[f64],
    fetched: u64,
    ascii: bool,
    reduced_color: bool,
) {
    let sig = holo::sig_hash(&[
        601,
        fetched,
        data.len() as u64,
        data.first().copied().unwrap_or(0.0).to_bits(),
        data.last().copied().unwrap_or(0.0).to_bits(),
        data[data.len() / 2].to_bits(),
        holo::palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |pix| {
        let levels: Vec<f32> = data
            .iter()
            .map(|&v| (v / 9.0).clamp(0.0, 1.0) as f32)
            .collect();
        fb::draw_bars_gpu(pix, &levels, None);
    });
    if gpu_drawn {
        holo::register_rect(area);
    } else {
        let levels: Vec<f32> = data
            .iter()
            .map(|&v| (v / 9.0).clamp(0.0, 1.0) as f32)
            .collect();
        encode::draw_bars(buf, area, &levels, None, ascii, reduced_color);
    }
}

fn sample_indices(len: usize, columns: usize) -> impl Iterator<Item = usize> {
    let stride = (len / columns.max(1)).max(1);
    (0..len).step_by(stride).chain(
        len.checked_sub(1)
            .filter(|last| !last.is_multiple_of(stride)),
    )
}

fn draw_xray(
    buf: &mut Buffer,
    area: Rect,
    data: &[f64],
    fetched: u64,
    ascii: bool,
    reduced_color: bool,
) {
    let denom = (data.len().saturating_sub(1)).max(1) as f64;
    let sig = holo::sig_hash(&[
        602,
        fetched,
        data.len() as u64,
        data.first().copied().unwrap_or(0.0).to_bits(),
        data.last().copied().unwrap_or(0.0).to_bits(),
        data[data.len() / 2].to_bits(),
        holo::palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |pix| {
        let pal = theme::pal();
        let grid = color_rgb(pal.grid);
        let amber = color_rgb(pal.warn);
        let w = (pix.w.saturating_sub(1)).max(1) as f32;
        let h = (pix.h.saturating_sub(1)).max(1) as f32;
        for n in [0.25f32, 0.5, 0.75] {
            pix.hline_1px((h * n) as usize, grid, 0.22, 4);
        }
        let mut prev: Option<(f32, f32)> = None;
        for i in sample_indices(data.len(), pix.w) {
            let level = ((data[i].max(1e-8).log10() + 8.0) / 4.0).clamp(0.0, 1.0) as f32;
            let p = ((i as f64 / denom) as f32 * w, h * (1.0 - level));
            if let Some(a) = prev {
                pix.area_fill_grad(a, p, h, amber, 0.34);
                pix.line_aa(a, p, amber, 0.85, 2.2, 0.95, true);
            }
            prev = Some(p);
        }
    });
    if gpu_drawn {
        holo::register_rect(area);
        return;
    }
    braille::with_braille(area, buf, ascii, reduced_color, |grid| {
        let w = (grid.width() - 1.0).max(1.0);
        let h = (grid.height() - 1.0).max(1.0);
        for n in [0.25, 0.5, 0.75] {
            grid.grid_hline(h * n, GRID, 4);
        }
        let mut prev: Option<(f64, f64)> = None;
        for i in sample_indices(data.len(), grid.width() as usize) {
            let level = ((data[i].max(1e-8).log10() + 8.0) / 4.0).clamp(0.0, 1.0);
            let p = (i as f64 * w / denom, h * (1.0 - level));
            if let Some(a) = prev {
                grid.area_fill(a, p, h, GRID);
                grid.line(a, p, AMBER, 4);
            }
            prev = Some(p);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::sample_indices;

    #[test]
    fn xray_plot_always_reaches_latest_reading() {
        assert_eq!(sample_indices(12, 4).collect::<Vec<_>>(), [0, 3, 6, 9, 11]);
        assert_eq!(sample_indices(10, 3).collect::<Vec<_>>(), [0, 3, 6, 9]);
        assert_eq!(sample_indices(3, 4).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(sample_indices(1, 0).collect::<Vec<_>>(), [0]);
        assert_eq!(sample_indices(0, 4).count(), 0);
    }
}

#[cfg(test)]
mod kp_tests {
    use super::*;

    #[test]
    fn kp_chart_places_each_phase_on_a_fixed_time_grid() {
        let r = Rect::new(0, 0, 34, 6);
        let now = 80 * KP_BIN;
        let periods = [
            KpPeriod {
                start: now - 2 * KP_BIN,
                index: 3.67,
                phase: KpPhase::Observed,
            },
            KpPeriod {
                start: now,
                index: 4.67,
                phase: KpPhase::Estimated,
            },
            KpPeriod {
                start: now + KP_BIN,
                index: 6.67,
                phase: KpPhase::Predicted,
            },
        ];
        let mut buf = Buffer::empty(r);
        kp_timeline(&mut buf, r, &periods, now);
        for (x, expected) in [(16, "o"), (17, " "), (18, "e"), (19, "p")] {
            assert_eq!(buf[(x, 4)].symbol(), expected);
        }
        assert_eq!(buf[(18, 5)].symbol(), "^");
        assert_eq!(kp_predicted_peak(&periods, now), Some(6.67));
        assert_eq!(kp_predicted_peak(&periods, now + 2 * KP_BIN), None);
    }
}
