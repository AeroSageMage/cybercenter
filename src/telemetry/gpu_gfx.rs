//! Bespoke Kitty GPU PixelFb telemetry instruments:
//! - Multi-mode Per-Core Telemetry Matrix (`Blades`, `SparkGrid`, `HD ThermalMap`)
//! - Segmented Memory Architecture Ribbon
//! - 270° Aerospace Cockpit Radial Arc Gauges (GPU Load / VRAM / Power)
use crate::{
    holo::{self, braille, color_rgb, fb::PixelFb, kitty, palette_hash, resolve_rgb, sig_hash},
    metrics::{CoreLoad, Host, Memory, WINDOW_SECONDS},
    theme::{self, AMBER, CORAL, EDGE, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, right, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::PI;

#[inline(always)]
fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * k) as u8,
        (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * k) as u8,
        (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * k) as u8,
    ]
}

fn load_rgb(pct: f64) -> [u8; 3] {
    let pal = theme::pal();
    let p = (pct / 100.0).clamp(0.0, 1.0) as f32;
    let sec = color_rgb(pal.secondary);
    let prim = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    if p < 0.45 {
        mix_rgb(sec, prim, p / 0.45)
    } else if p < 0.78 {
        mix_rgb(prim, warn, (p - 0.45) / 0.33)
    } else {
        mix_rgb(warn, alert, (p - 0.78) / 0.22)
    }
}

// ── 1. MULTI-MODE PER-CORE TELEMETRY MATRIX ──────────────────────────────────

pub(super) fn core_matrix(buf: &mut Buffer, r: Rect, h: &Host, style: u8, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let Some(latest) = h.latest().filter(|s| !s.cores.is_empty()) else {
        write(buf, r, "Core telemetry unavailable", fg(MUTED));
        return;
    };
    match style % 3 {
        1 => core_spark_grid(buf, r, h, &latest.cores, ascii),
        2 => core_hd_thermal(buf, r, h, &latest.cores, ascii),
        _ => core_blades(buf, r, h, &latest.cores, ascii),
    }
}

fn grid_cols(cores: usize, width: u16, min_col_w: u16) -> usize {
    let max_cols = (width / min_col_w.max(1)).clamp(1, 4) as usize;
    if cores <= 12 {
        max_cols.clamp(1, 2)
    } else if cores <= 24 {
        max_cols.clamp(1, 3)
    } else {
        max_cols
    }
}

fn core_ink(busy: f64) -> Color {
    if busy >= 85.0 {
        CORAL
    } else if busy >= 60.0 {
        AMBER
    } else {
        MINT
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_blade_row_text(
    buf: &mut Buffer,
    x0: u16,
    y: u16,
    col_w: u16,
    bar_w: u16,
    core: &CoreLoad,
    gpu_ok: bool,
    show_freq: bool,
    ascii: bool,
) {
    let busy = core.busy.unwrap_or(0.0);
    write(
        buf,
        Rect::new(x0, y, 4, 1),
        &format!("C{:02}", core.id),
        fg(MUTED),
    );
    if !gpu_ok && bar_w >= 3 {
        draw_blade_text(buf, Rect::new(x0 + 4, y, bar_w, 1), core, ascii);
    }
    let tail_r = Rect::new(x0 + 4 + bar_w + 1, y, col_w.saturating_sub(5 + bar_w), 1);
    write(buf, tail_r, &format!("{busy:>3.0}%"), bold(core_ink(busy)));
    if show_freq && let Some(ghz) = core.freq_ghz {
        right(buf, tail_r, &format!("{ghz:.1}G"), fg(TEAL));
    }
}

fn blade_cols(cores: usize, width: u16, height: u16) -> usize {
    if cores <= usize::from(height) && width >= 44 && height >= 12 {
        return 1;
    }
    let min_w = if width >= 60 { 29 } else { 19 };
    grid_cols(cores, width, min_w)
}

fn core_blades(buf: &mut Buffer, r: Rect, h: &Host, cores: &[CoreLoad], ascii: bool) {
    let cols = blade_cols(cores.len(), r.width, r.height);
    let gap = if cols > 1 { 2u16 } else { 0 };
    let col_w = (r.width.saturating_sub(gap * (cols as u16 - 1)) / cols as u16).max(10);
    let rows_per_col = cores.len().div_ceil(cols).min(usize::from(r.height));
    if rows_per_col == 0 {
        return;
    }
    let show_freq = col_w >= 26;
    let bar_w = col_w.saturating_sub(if show_freq { 16 } else { 9 });
    for c_idx in 0..cols {
        let slice_start = c_idx * rows_per_col;
        let slice_end = (slice_start + rows_per_col).min(cores.len());
        if slice_start >= slice_end {
            break;
        }
        let x0 = r.x + c_idx as u16 * (col_w + gap);
        let sub = &cores[slice_start..slice_end];
        let bar_rect = Rect::new(x0 + 4, r.y, bar_w, sub.len() as u16);
        let gpu_ok = !ascii
            && !holo::reduced_color_flag()
            && bar_w >= 6
            && draw_blade_column_gpu(bar_rect, sub, h, c_idx);
        for (ri, core) in sub.iter().enumerate() {
            draw_blade_row_text(
                buf,
                x0,
                r.y + ri as u16,
                col_w,
                bar_w,
                core,
                gpu_ok,
                show_freq,
                ascii,
            );
        }
    }
}

fn draw_blade_column_gpu(area: Rect, cores: &[CoreLoad], h: &Host, col_idx: usize) -> bool {
    let pal = theme::pal();
    let end = h.latest().map_or(0.0, |s| s.at);
    let sig = sig_hash(&[
        620,
        col_idx as u64,
        cores.len() as u64,
        end.to_bits(),
        cores.first().and_then(|c| c.busy).unwrap_or(0.0).to_bits(),
        palette_hash(pal) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |pix| {
        render_blades_fb(pix, cores, h);
    });
    if gpu_drawn {
        holo::register_rect(area);
    }
    gpu_drawn
}

fn blade_pixel_style(d: usize, widths: [usize; 3], top_col: [u8; 3]) -> ([u8; 3], f32) {
    let pal = theme::pal();
    if d < widths[0] {
        (top_col, 0.90)
    } else if d < widths[0] + widths[1] {
        (color_rgb(pal.secondary), 0.88)
    } else if d < widths[0] + widths[1] + widths[2] {
        (color_rgb(pal.warn), 0.82)
    } else {
        (color_rgb(pal.grid), 0.22)
    }
}

fn draw_single_blade_fb(
    pix: &mut PixelFb,
    y0: usize,
    y1: usize,
    bar_px: usize,
    core: &CoreLoad,
) -> [u8; 3] {
    let pal = theme::pal();
    let white = color_rgb(pal.text);
    let busy = core.busy.unwrap_or(0.0).clamp(0.0, 100.0);
    let kern = core.kernel.unwrap_or(busy * 0.2).clamp(0.0, busy);
    let wait = core.wait.unwrap_or(0.0).clamp(0.0, 100.0 - busy);
    let widths = [
        (((busy - kern).max(0.0) / 100.0) * bar_px as f64).round() as usize,
        ((kern / 100.0) * bar_px as f64).round() as usize,
        ((wait / 100.0) * bar_px as f64).round() as usize,
    ];
    let top_col = load_rgb(busy);
    for x in 2..bar_px {
        if x.is_multiple_of(6) {
            continue;
        }
        let (col, alpha) = blade_pixel_style(x - 2, widths, top_col);
        let sheen = if alpha > 0.5 {
            mix_rgb(col, white, 0.28)
        } else {
            col
        };
        for y in y0..y1 {
            pix.blend_over(x, y, if y == y0 { sheen } else { col }, alpha);
        }
    }
    let tip_x = (2 + widths[0] + widths[1]).min(bar_px.saturating_sub(1));
    for y in y0..y1 {
        pix.set_px(tip_x, y, white[0], white[1], white[2], 255);
    }
    top_col
}

fn render_blades_fb(pix: &mut PixelFb, cores: &[CoreLoad], h: &Host) {
    let edge = color_rgb(theme::pal().edge);
    let row_h = pix.h as f32 / cores.len().max(1) as f32;
    let show_spark = pix.w >= 120;
    let bar_px = if show_spark {
        (pix.w * 64) / 100
    } else {
        pix.w.saturating_sub(4)
    };
    for (idx, core) in cores.iter().enumerate() {
        let y0 = (idx as f32 * row_h + 3.0) as usize;
        let y1 = (((idx + 1) as f32 * row_h - 3.0) as usize)
            .max(y0 + 3)
            .min(pix.h);
        let top_col = draw_single_blade_fb(pix, y0, y1, bar_px, core);
        if show_spark {
            draw_core_mini_spark(
                pix,
                bar_px + 6,
                pix.w.saturating_sub(3),
                y0,
                y1,
                core.id,
                h,
                top_col,
                edge,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_core_mini_spark(
    pix: &mut PixelFb,
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
    core_id: u32,
    h: &Host,
    col: [u8; 3],
    edge: [u8; 3],
) {
    if x1 <= x0 + 6 || y1 <= y0 + 2 || h.history.len() < 2 {
        return;
    }
    pix.hline_1px(y1.saturating_sub(1), edge, 0.24, 3);
    let n = h.history.len();
    let span_x = (x1 - x0) as f32;
    let span_y = (y1 - y0).max(2) as f32;
    let mut prev: Option<(f32, f32)> = None;
    for (i, s) in h.history.iter().enumerate() {
        let fast_idx = core_id as usize;
        let Some(v) = s
            .cores
            .get(fast_idx)
            .filter(|c| c.id == core_id)
            .or_else(|| s.cores.iter().find(|c| c.id == core_id))
            .and_then(|c| c.busy)
        else {
            prev = None;
            continue;
        };
        let px = x0 as f32 + (i as f32 / (n - 1) as f32) * span_x;
        let py = y1 as f32 - ((v.clamp(0.0, 100.0) / 100.0) as f32) * span_y;
        if let Some(a) = prev {
            pix.area_fill_grad(a, (px, py), y1 as f32, col, 0.26);
            pix.line_aa(a, (px, py), col, 0.72, 1.2, 0.90, true);
        }
        prev = Some((px, py));
    }
}

fn draw_blade_text(buf: &mut Buffer, r: Rect, core: &CoreLoad, ascii: bool) {
    let busy = core.busy.unwrap_or(0.0).clamp(0.0, 100.0);
    let kern = core.kernel.unwrap_or(busy * 0.2).clamp(0.0, busy);
    let w = f64::from(r.width);
    let u_n = (((busy - kern).max(0.0) / 100.0) * w).round() as u16;
    let k_n = ((kern / 100.0) * w).round() as u16;
    let (on, k_ch, off) = if ascii {
        ('#', '+', '-')
    } else {
        ('▰', '▰', '·')
    };
    let u_col = if busy >= 85.0 {
        CORAL
    } else if busy >= 60.0 {
        AMBER
    } else {
        MINT
    };
    for dx in 0..r.width {
        let (ch, col) = if dx < u_n {
            (on, u_col)
        } else if dx < u_n + k_n {
            (k_ch, TEAL)
        } else {
            (off, EDGE)
        };
        buf[(r.x + dx, r.y)].set_char(ch).set_fg(col);
    }
}

// ── Style 1: Per-Core Individual GPU Sparkline Tile Grid ─────────────────────

fn core_spark_grid(buf: &mut Buffer, r: Rect, h: &Host, cores: &[CoreLoad], ascii: bool) {
    let cols = grid_cols(cores.len(), r.width, 16);
    let rows = cores.len().div_ceil(cols);
    let cell_w = (r.width / cols as u16).max(8);
    let cell_h = (r.height / rows.max(1) as u16).max(2);
    if ascii || holo::reduced_color_flag() || cell_h < 2 {
        core_blades(buf, r, h, cores, ascii);
        return;
    }
    let pal = theme::pal();
    let end = h.latest().map_or(0.0, |s| s.at);
    let sig = sig_hash(&[
        621,
        cores.len() as u64,
        end.to_bits(),
        palette_hash(pal) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(r, sig, |pix| {
        render_spark_grid_fb(pix, h, cores, cols, rows);
    });
    if gpu_drawn {
        holo::register_rect(r);
        for (idx, core) in cores.iter().enumerate() {
            let cx = idx % cols;
            let cy = idx / cols;
            let tx = r.x + cx as u16 * cell_w + 1;
            let ty = r.y + cy as u16 * cell_h;
            if ty >= r.bottom() || tx >= r.right() {
                continue;
            }
            let busy = core.busy.unwrap_or(0.0);
            let col = if busy >= 85.0 {
                CORAL
            } else if busy >= 60.0 {
                AMBER
            } else {
                MINT
            };
            let txt = format!("C{:02} {:>2.0}%", core.id, busy);
            write(
                buf,
                Rect::new(tx, ty, cell_w.saturating_sub(2), 1),
                &txt,
                bold(col),
            );
        }
    } else {
        core_blades(buf, r, h, cores, ascii);
    }
}

fn render_spark_grid_fb(pix: &mut PixelFb, h: &Host, cores: &[CoreLoad], cols: usize, rows: usize) {
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    let tile_w = (pix.w / cols.max(1)).max(16);
    let tile_h = (pix.h / rows.max(1)).max(16);
    for (idx, core) in cores.iter().enumerate() {
        let x0 = (idx % cols) * tile_w + 3;
        let x1 = ((idx % cols + 1) * tile_w).saturating_sub(3).min(pix.w);
        let y0 = (idx / cols) * tile_h + 18;
        let y1 = ((idx / cols + 1) * tile_h).saturating_sub(3).min(pix.h);
        if x1 <= x0 + 6 || y1 <= y0 + 4 {
            continue;
        }
        let col = load_rgb(core.busy.unwrap_or(0.0));
        pix.line_aa(
            (x0 as f32, y1 as f32),
            (x1 as f32, y1 as f32),
            edge,
            0.5,
            0.0,
            0.35,
            false,
        );
        pix.line_aa(
            (x0 as f32, y0 as f32),
            (x0 as f32, y1 as f32),
            grid,
            0.5,
            0.0,
            0.25,
            false,
        );
        draw_core_mini_spark(pix, x0, x1, y0, y1, core.id, h, col, edge);
    }
}

// ── Style 2: High-Resolution Smooth GPU Thermal Matrix ───────────────────────

fn core_hd_thermal(buf: &mut Buffer, r: Rect, h: &Host, cores: &[CoreLoad], ascii: bool) {
    if ascii || holo::reduced_color_flag() || r.width < 12 {
        super::charts::heatmap(buf, r, h, true);
        return;
    }
    let label_w: u16 = 5;
    let plot = Rect::new(
        r.x + label_w,
        r.y,
        r.width.saturating_sub(label_w),
        r.height,
    );
    let rows = cores.len().min(usize::from(r.height));
    for ri in 0..rows {
        let c = &cores[ri * cores.len() / rows];
        write(
            buf,
            Rect::new(r.x, r.y + ri as u16, label_w, 1),
            &format!("C{:02}", c.id),
            fg(MUTED),
        );
    }
    let pal = theme::pal();
    let end = h.latest().map_or(0.0, |s| s.at);
    let sig = sig_hash(&[
        622,
        cores.len() as u64,
        end.to_bits(),
        palette_hash(pal) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(plot, sig, |pix| {
        render_thermal_fb(pix, h, cores, end);
    });
    if gpu_drawn {
        holo::register_rect(plot);
    } else {
        super::charts::heatmap(buf, r, h, false);
    }
}

fn render_thermal_fb(pix: &mut PixelFb, h: &Host, cores: &[CoreLoad], end: f64) {
    let pal = theme::pal();
    let bg = color_rgb(pal.panel);
    let n_cores = cores.len().max(1);
    let row_h = (pix.h as f32 / n_cores as f32).max(2.0);
    let step_x = 3usize;
    for x in (0..pix.w).step_by(step_x) {
        let t = end - WINDOW_SECONDS + (x as f64 / pix.w.max(1) as f64) * WINDOW_SECONDS;
        let idx = h.history.partition_point(|s| s.at < t);
        let Some(sample) = h.history.get(idx).filter(|s| (s.at - t).abs() <= 1.8) else {
            continue;
        };
        for (ci, core) in cores.iter().enumerate() {
            let fast_idx = core.id as usize;
            let v = sample
                .cores
                .get(fast_idx)
                .filter(|c| c.id == core.id)
                .or_else(|| sample.cores.iter().find(|c| c.id == core.id))
                .and_then(|c| c.busy)
                .unwrap_or(0.0);
            let y0 = (ci as f32 * row_h) as usize;
            let y1 = (((ci + 1) as f32 * row_h).round() as usize)
                .saturating_sub(1)
                .max(y0 + 1)
                .min(pix.h);
            let rgb = mix_rgb(bg, load_rgb(v), (0.14 + (v / 100.0) * 0.86) as f32);
            let x1 = (x + step_x).min(pix.w);
            let stride = pix.w * 4;
            for y in y0..y1 {
                let row = y * stride;
                for px_x in x..x1 {
                    let p = row + px_x * 4;
                    pix.rgba[p] = rgb[0];
                    pix.rgba[p + 1] = rgb[1];
                    pix.rgba[p + 2] = rgb[2];
                    pix.rgba[p + 3] = 255;
                }
            }
        }
    }
    pix.draw_hud_ticks(color_rgb(pal.edge));
}

// ── 2. SEGMENTED MEMORY ARCHITECTURE RIBBON ──────────────────────────────────

fn memory_ribbon_text(buf: &mut Buffer, area: Rect, fracs: [f64; 5], ascii: bool) {
    let cols = [MINT, TEAL, Color::Rgb(92, 178, 232), AMBER, CORAL];
    let mut x = 0u16;
    for (idx, &f) in fracs.iter().enumerate() {
        let w = (f * f64::from(area.width)).round() as u16;
        let ch = if ascii { b"#=+*:"[idx] as char } else { '▰' };
        for dx in 0..w.min(area.width.saturating_sub(x)) {
            buf[(area.x + x + dx, area.y)]
                .set_char(ch)
                .set_fg(cols[idx]);
        }
        x = x.saturating_add(w);
    }
    let off = if ascii { '-' } else { '·' };
    for dx in x..area.width {
        buf[(area.x + dx, area.y)].set_char(off).set_fg(EDGE);
    }
}

pub(super) fn memory_ribbon(buf: &mut Buffer, area: Rect, m: Memory, ascii: bool) {
    if area.is_empty() {
        return;
    }
    let total = m.total.unwrap_or(0).max(1) as f64;
    let active = m.active.unwrap_or(m.used().unwrap_or(0) / 2) as f64;
    let anon_inact = m
        .anon
        .unwrap_or(m.used().unwrap_or(0))
        .saturating_sub(active as u64) as f64;
    let fracs = [
        (active / total).clamp(0.0, 1.0),
        (anon_inact / total).clamp(0.0, 1.0),
        (m.cached.unwrap_or(0) as f64 / total).clamp(0.0, 1.0),
        (m.shmem.unwrap_or(0) as f64 / total).clamp(0.0, 1.0),
        (m.slab.unwrap_or(0) as f64 / total).clamp(0.0, 1.0),
    ];
    if !ascii && !holo::reduced_color_flag() {
        let sig = sig_hash(&[
            630,
            m.total.unwrap_or(0),
            m.available.unwrap_or(0),
            m.cached.unwrap_or(0),
            m.slab.unwrap_or(0),
            palette_hash(theme::pal()) as u64,
        ]);
        if kitty::render_panel(area, sig, |pix| render_memory_ribbon_fb(pix, fracs)) {
            holo::register_rect(area);
            return;
        }
    }
    memory_ribbon_text(buf, area, fracs, ascii);
}

fn render_memory_ribbon_fb(pix: &mut PixelFb, fracs: [f64; 5]) {
    let pal = theme::pal();
    let seg_cols = [
        color_rgb(pal.primary),
        color_rgb(pal.secondary),
        [92, 178, 232],
        color_rgb(pal.warn),
        color_rgb(pal.alert),
    ];
    let grid = color_rgb(pal.grid);
    let white = color_rgb(pal.text);
    let y0 = 2usize.min(pix.h.saturating_sub(1));
    let y1 = pix.h.saturating_sub(2).max(y0 + 1);
    for y in y0..y1 {
        for x in 2..pix.w.saturating_sub(2) {
            pix.blend_over(x, y, grid, 0.24);
        }
    }
    let avail_w = pix.w.saturating_sub(4) as f64;
    let mut cx = 2usize;
    for (idx, &f) in fracs.iter().enumerate() {
        let w = (f * avail_w).round() as usize;
        let x1 = (cx + w).min(pix.w.saturating_sub(2));
        let col = seg_cols[idx];
        for x in cx..x1 {
            if x + 1 == x1 {
                continue;
            }
            for y in y0..y1 {
                let hatch = if ((x + y) & 3) == 0 { 0.72 } else { 0.92 };
                let c = if y == y0 {
                    mix_rgb(col, white, 0.35)
                } else {
                    col
                };
                pix.blend_over(x, y, c, hatch);
            }
        }
        cx = x1;
    }
    pix.draw_hud_ticks(color_rgb(pal.edge));
}

// ── 3. 270° AEROSPACE COCKPIT RADIAL ARC GAUGE ───────────────────────────────

#[allow(clippy::too_many_arguments)]
pub(super) fn radial_gauge(
    buf: &mut Buffer,
    area: Rect,
    label: &str,
    ratio: f64,
    value_text: &str,
    sub_text: &str,
    accent: Color,
    ascii: bool,
) {
    if area.width < 8 || area.height < 4 {
        return;
    }
    let ratio = ratio.clamp(0.0, 1.0);
    let pal = theme::pal();
    let gpu_drawn = if !ascii && !holo::reduced_color_flag() {
        let sig = sig_hash(&[
            640,
            (ratio * 1000.0).round() as u64,
            resolve_rgb(accent)[0] as u64,
            resolve_rgb(accent)[1] as u64,
            palette_hash(pal) as u64,
        ]);
        kitty::render_panel(area, sig, |pix| {
            render_radial_gauge_fb(pix, ratio as f32, resolve_rgb(accent));
        })
    } else {
        false
    };
    if gpu_drawn {
        holo::register_rect(area);
    } else {
        braille::with_braille(area, buf, ascii, holo::reduced_color_flag(), |grid| {
            let (cx, cy) = (grid.width() * 0.5, grid.height() * 0.54);
            let rad = (cx.min(cy) * 0.84).max(2.0);
            let a0 = 0.75 * std::f64::consts::PI;
            let span = 1.50 * std::f64::consts::PI;
            let steps = 36usize;
            for k in 0..steps {
                let f0 = k as f64 / steps as f64;
                let f1 = (k + 1) as f64 / steps as f64;
                let col = if f0 <= ratio { accent } else { GRID };
                let p0 = (
                    cx + (a0 + f0 * span).cos() * rad,
                    cy + (a0 + f0 * span).sin() * rad,
                );
                let p1 = (
                    cx + (a0 + f1 * span).cos() * rad,
                    cy + (a0 + f1 * span).sin() * rad,
                );
                grid.line(p0, p1, col, if f0 <= ratio { 4 } else { 1 });
            }
        });
    }
    // Crisp centered readout overlay inside the cockpit dial.
    let mid_y = area.y + area.height / 2;
    let center_put = |b: &mut Buffer, y: u16, txt: &str, st: ratatui::style::Style| {
        if y < area.bottom() {
            let w = txt.chars().count() as u16;
            let x = area.x + area.width.saturating_sub(w) / 2;
            write(
                b,
                Rect::new(x, y, area.right().saturating_sub(x), 1),
                txt,
                st,
            );
        }
    };
    center_put(buf, mid_y.saturating_sub(1), label, fg(MUTED));
    center_put(buf, mid_y, value_text, bold(accent));
    center_put(buf, mid_y + 1, sub_text, fg(TEXT));
}

fn gauge_zone_color(f: f32, base: [u8; 3]) -> [u8; 3] {
    let pal = theme::pal();
    if f > 0.88 {
        color_rgb(pal.alert)
    } else if f > 0.72 {
        color_rgb(pal.warn)
    } else {
        base
    }
}

fn draw_gauge_ticks_fb(pix: &mut PixelFb, cx: f32, cy: f32, rad: f32, a0: f32, span: f32) {
    let grid = color_rgb(theme::pal().grid);
    for k in 0..=24usize {
        let f = k as f32 / 24.0;
        let ang = a0 + f * span;
        let major = k.is_multiple_of(4);
        let r_in = rad * if major { 0.86 } else { 0.92 };
        let col = gauge_zone_color(f, grid);
        pix.line_aa(
            (cx + ang.cos() * r_in, cy + ang.sin() * r_in),
            (cx + ang.cos() * (rad * 1.06), cy + ang.sin() * (rad * 1.06)),
            col,
            if major { 0.75 } else { 0.45 },
            0.0,
            if major { 0.65 } else { 0.35 },
            false,
        );
    }
}

fn render_radial_gauge_fb(pix: &mut PixelFb, ratio: f32, accent: [u8; 3]) {
    let pal = theme::pal();
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let white = color_rgb(pal.text);
    let (cx, cy) = (pix.w as f32 * 0.5, pix.h as f32 * 0.54);
    let rad = (cx.min(cy) * 0.80).max(16.0);
    let (a0, span) = (0.75 * PI, 1.50 * PI);
    pix.dot_glow(cx, cy, accent, 0.0, rad * 0.92, 0.14, true);
    pix.ring_aa(cx, cy, rad * 0.68, edge, 0.5, 0.0, 0.28, false);
    draw_gauge_ticks_fb(pix, cx, cy, rad, a0, span);
    let segs = 48usize;
    let lit_segs = (ratio * segs as f32).round() as usize;
    let r_mid = rad * 0.95;
    for s in 0..segs {
        let f0 = (s as f32 + 0.12) / segs as f32;
        let f1 = (s as f32 + 0.82) / segs as f32;
        let (ang0, ang1) = (a0 + f0 * span, a0 + f1 * span);
        let active = s < lit_segs;
        let col = if active {
            gauge_zone_color(f0, accent)
        } else {
            grid
        };
        pix.line_aa(
            (cx + ang0.cos() * r_mid, cy + ang0.sin() * r_mid),
            (cx + ang1.cos() * r_mid, cy + ang1.sin() * r_mid),
            col,
            if active { 2.4 } else { 1.4 },
            if active { 3.2 } else { 0.0 },
            if active { 0.94 } else { 0.24 },
            active,
        );
    }
    let tip_a = a0 + ratio * span;
    pix.dot_glow(
        cx + tip_a.cos() * r_mid,
        cy + tip_a.sin() * r_mid,
        white,
        1.8,
        5.8,
        0.96,
        true,
    );
    pix.draw_hud_ticks(edge);
}
