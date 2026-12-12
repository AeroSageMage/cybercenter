//! Solar Observatory: volumetric HDR solar disc, coronal magnetic arches, GOES X-ray & Kp bars.
use crate::{
    holo::{self, braille, color_rgb, encode, fb, kitty},
    model::Snapshot,
    scenes::SceneState,
    theme::{self, AMBER, BAR, GRID, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};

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
    metrics(buf, readout, s);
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

fn metrics(buf: &mut Buffer, r: Rect, s: &Snapshot) {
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
    let vals = [
        ("X-RAY", flux),
        (
            "WIND",
            format!("{} km/s", crate::maps::number(last("wind"), 0)),
        ),
        ("Kp", crate::maps::number(last("kp"), 2)),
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
}

fn chart(buf: &mut Buffer, r: Rect, s: &Snapshot, key: &str, ascii: bool, reduced_color: bool) {
    let flux = key == "xray";
    let title = if flux {
        "GOES X-RAY  /  6h"
    } else {
        "PLANETARY Kp  /  3h bins"
    };
    theme::fill(buf, row(r, 0), BAR);
    write(buf, row(r, 0), title, bold(if flux { AMBER } else { TEAL }));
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
    write(buf, row(r, 1), if flux { "X" } else { "9" }, fg(MUTED));
    if h > 1 {
        write(buf, row(r, h), if flux { "A" } else { "0" }, fg(MUTED));
    }
    if flux {
        draw_xray(buf, area, data, ascii, reduced_color);
    } else {
        let sig = holo::sig_hash(&[
            601,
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
}

fn draw_xray(buf: &mut Buffer, area: Rect, data: &[f64], ascii: bool, reduced_color: bool) {
    let denom = (data.len().saturating_sub(1)).max(1) as f64;
    let sig = holo::sig_hash(&[
        602,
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
        let stride = (data.len() / pix.w.max(1)).max(1);
        let mut prev: Option<(f32, f32)> = None;
        let mut i = 0usize;
        while i < data.len() {
            let level = ((data[i].max(1e-8).log10() + 8.0) / 4.0).clamp(0.0, 1.0) as f32;
            let p = ((i as f64 / denom) as f32 * w, h * (1.0 - level));
            if let Some(a) = prev {
                pix.area_fill_grad(a, p, h, amber, 0.34);
                pix.line_aa(a, p, amber, 0.85, 2.2, 0.95, true);
            }
            prev = Some(p);
            i += stride;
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
        let stride = (data.len() / grid.width().max(1.0) as usize).max(1);
        let mut prev: Option<(f64, f64)> = None;
        let mut i = 0usize;
        while i < data.len() {
            let level = ((data[i].max(1e-8).log10() + 8.0) / 4.0).clamp(0.0, 1.0);
            let p = (i as f64 * w / denom, h * (1.0 - level));
            if let Some(a) = prev {
                grid.area_fill(a, p, h, GRID);
                grid.line(a, p, AMBER, 4);
            }
            prev = Some(p);
            i += stride;
        }
    });
}
