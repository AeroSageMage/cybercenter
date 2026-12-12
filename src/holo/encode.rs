//! Closed-form 7-partition 2x2 quadrant encoder, ASCII/Reduced presenters, and HoloBars.
use super::{EncodedCell, HoloCanvas, PresentMode, hdr_to_srgb_lut, resolve_rgb};
use crate::theme;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier},
};

/// Universal Unicode Block Elements (`U+2580..U+259F`) as static `&str` (zero UTF-8 encode per cell).
const QUAD_STRS: [&str; 16] = [
    " ", "▘", "▝", "▀", "▖", "▌", "▞", "▛", "▗", "▚", "▐", "▜", "▄", "▙", "▟", "█",
];

const ASCII_STRS: [&str; 10] = [" ", ".", ":", "-", "=", "+", "*", "#", "%", "@"];
const BAR_STRS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
const ASCII_BAR_STRS: [&str; 9] = [" ", ".", ":", "-", "=", "+", "*", "#", "@"];

const VAR_THRESH: i32 = 96;
const DEADBAND: i32 = 18;

pub fn present(canvas: &HoloCanvas, buf: &mut Buffer, mode: PresentMode) {
    if canvas.area.x < buf.area.x || canvas.area.y < buf.area.y {
        return;
    }
    let w = usize::from(buf.area.right().saturating_sub(canvas.area.x))
        .min(usize::from(canvas.area.width));
    let h = usize::from(buf.area.bottom().saturating_sub(canvas.area.y))
        .min(usize::from(canvas.area.height));
    let rw = canvas.dirty_row_words;
    let buf_w = usize::from(buf.area.width);
    let base_x = usize::from(canvas.area.x - buf.area.x);
    let base_y = usize::from(canvas.area.y - buf.area.y);
    let lut = canvas.lin_lut;
    for cy in 0..h {
        let row_flat = (base_y + cy) * buf_w + base_x;
        let row_words = &canvas.dirty[cy * rw..(cy + 1) * rw];
        for (wi, &bits) in row_words.iter().enumerate() {
            let mut mask = bits;
            while mask != 0 {
                let tz = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let cx = (wi << 6) + tz;
                if cx >= w {
                    break;
                }
                present_cell_flat(canvas, &mut buf.content[row_flat + cx], cx, cy, mode, lut);
            }
        }
    }
}

/// Encodes all dirty HDR cells into a reusable `Vec<EncodedCell>` for 1-pass static blits.
pub fn encode_to_cells(canvas: &HoloCanvas, out: &mut Vec<EncodedCell>) {
    out.clear();
    let w = usize::from(canvas.area.width);
    let h = usize::from(canvas.area.height);
    let rw = canvas.dirty_row_words;
    let lut = canvas.lin_lut;
    for cy in 0..h {
        let row_words = &canvas.dirty[cy * rw..(cy + 1) * rw];
        for (wi, &bits) in row_words.iter().enumerate() {
            let mut mask = bits;
            while mask != 0 {
                let tz = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let cx = (wi << 6) + tz;
                if cx >= w {
                    break;
                }
                let c = load_quad_rgb(canvas, cx, cy, lut);
                if let Some((sym, fg, bg)) = solve_quad_str(c, canvas.base_rgb) {
                    out.push(EncodedCell {
                        x: cx as u16,
                        y: cy as u16,
                        sym,
                        fg,
                        bg,
                    });
                }
            }
        }
    }
}

pub fn blit_encoded(area: Rect, cells: &[EncodedCell], buf: &mut Buffer) {
    let buf_w = usize::from(buf.area.width);
    let bx = usize::from(area.x.saturating_sub(buf.area.x));
    let by = usize::from(area.y.saturating_sub(buf.area.y));
    for cell in cells {
        let flat = (by + usize::from(cell.y)) * buf_w + (bx + usize::from(cell.x));
        if let Some(dst) = buf.content.get_mut(flat) {
            dst.set_symbol(cell.sym).set_fg(cell.fg).set_bg(cell.bg);
        }
    }
}

#[inline(always)]
fn load_quad_rgb(canvas: &HoloCanvas, cx: usize, cy: usize, lut: &[u8; 4097]) -> [[u8; 3]; 4] {
    let sx = cx << 1;
    let sy = cy << 1;
    let row0 = sy * canvas.sub_w + sx;
    let row1 = row0 + canvas.sub_w;
    [
        hdr_to_srgb_lut(canvas.px[row0], lut),
        hdr_to_srgb_lut(canvas.px[row0 + 1], lut),
        hdr_to_srgb_lut(canvas.px[row1], lut),
        hdr_to_srgb_lut(canvas.px[row1 + 1], lut),
    ]
}

#[inline(always)]
fn present_cell_flat(
    canvas: &HoloCanvas,
    dst: &mut ratatui::buffer::Cell,
    cx: usize,
    cy: usize,
    mode: PresentMode,
    lut: &[u8; 4097],
) {
    let c = load_quad_rgb(canvas, cx, cy, lut);
    match mode {
        PresentMode::HdrQuadrant => {
            if let Some((sym, fg, bg)) = solve_quad_str(c, canvas.base_rgb) {
                dst.set_symbol(sym).set_fg(fg).set_bg(bg);
            }
        }
        PresentMode::ReducedColor => emit_reduced_cell(dst, c, canvas.base_rgb),
        PresentMode::Ascii => emit_ascii_cell(dst, c, canvas.base_rgb),
    }
}

/// Optimal closed-form 2-color bipartition of 4 RGB subpixels (zero iterations, CCN <= 6).
#[cfg(test)]
pub fn solve_quad_cell(c: [[u8; 3]; 4], base: [u8; 3]) -> Option<(char, Color, Color)> {
    solve_quad_str(c, base).map(|(s, fg, bg)| (s.chars().next().unwrap_or(' '), fg, bg))
}

#[inline(always)]
pub fn solve_quad_str(c: [[u8; 3]; 4], base: [u8; 3]) -> Option<(&'static str, Color, Color)> {
    if c[0] == c[1] && c[0] == c[2] && c[0] == c[3] {
        if dist_w(c[0], base) < DEADBAND {
            return None;
        }
        let col = Color::Rgb(c[0][0], c[0][1], c[0][2]);
        return Some((" ", col, col));
    }
    let sum = [
        i32::from(c[0][0]) + i32::from(c[1][0]) + i32::from(c[2][0]) + i32::from(c[3][0]),
        i32::from(c[0][1]) + i32::from(c[1][1]) + i32::from(c[2][1]) + i32::from(c[3][1]),
        i32::from(c[0][2]) + i32::from(c[1][2]) + i32::from(c[2][2]) + i32::from(c[3][2]),
    ];
    let (best_mask, best_score) = best_partition(c, sum);
    if best_score < VAR_THRESH {
        let avg = [
            (sum[0] >> 2) as u8,
            (sum[1] >> 2) as u8,
            (sum[2] >> 2) as u8,
        ];
        if dist_w(avg, base) < DEADBAND {
            return None;
        }
        let col = Color::Rgb(avg[0], avg[1], avg[2]);
        return Some((" ", col, col));
    }
    let (mut fg, mut bg) = cluster_means(c, sum, best_mask);
    let mut mask = best_mask;
    if luma(fg) < luma(bg) {
        std::mem::swap(&mut fg, &mut bg);
        mask ^= 0x0F;
    }
    Some((
        QUAD_STRS[usize::from(mask)],
        Color::Rgb(fg[0], fg[1], fg[2]),
        Color::Rgb(bg[0], bg[1], bg[2]),
    ))
}

#[inline(always)]
fn best_partition(c: [[u8; 3]; 4], sum: [i32; 3]) -> (u8, i32) {
    let mut best_mask = 0u8;
    let mut best_score = -1i32;
    for (k, px) in c.iter().enumerate() {
        let d = [
            (i32::from(px[0]) << 2) - sum[0],
            (i32::from(px[1]) << 2) - sum[1],
            (i32::from(px[2]) << 2) - sum[2],
        ];
        let score = norm_w(d);
        if score > best_score {
            best_score = score;
            best_mask = 1u8 << k;
        }
    }
    const PAIRS: [(usize, u8); 3] = [(1, 0x03), (2, 0x05), (3, 0x09)];
    for (j, mask) in PAIRS {
        let d = [
            ((i32::from(c[0][0]) + i32::from(c[j][0])) << 1) - sum[0],
            ((i32::from(c[0][1]) + i32::from(c[j][1])) << 1) - sum[1],
            ((i32::from(c[0][2]) + i32::from(c[j][2])) << 1) - sum[2],
        ];
        let score = 3 * norm_w(d);
        if score > best_score {
            best_score = score;
            best_mask = mask;
        }
    }
    (best_mask, best_score)
}

#[inline(always)]
fn cluster_means(c: [[u8; 3]; 4], sum: [i32; 3], mask: u8) -> ([u8; 3], [u8; 3]) {
    if matches!(mask, 1 | 2 | 4 | 8) {
        let fg = c[mask.trailing_zeros() as usize];
        let bg = [
            ((sum[0] - i32::from(fg[0]) + 1) / 3) as u8,
            ((sum[1] - i32::from(fg[1]) + 1) / 3) as u8,
            ((sum[2] - i32::from(fg[2]) + 1) / 3) as u8,
        ];
        return (fg, bg);
    }
    let j = match mask {
        3 => 1,
        5 => 2,
        _ => 3,
    };
    let sa = [
        i32::from(c[0][0]) + i32::from(c[j][0]),
        i32::from(c[0][1]) + i32::from(c[j][1]),
        i32::from(c[0][2]) + i32::from(c[j][2]),
    ];
    let fg = [
        ((sa[0] + 1) >> 1) as u8,
        ((sa[1] + 1) >> 1) as u8,
        ((sa[2] + 1) >> 1) as u8,
    ];
    let bg = [
        ((sum[0] - sa[0] + 1) >> 1) as u8,
        ((sum[1] - sa[1] + 1) >> 1) as u8,
        ((sum[2] - sa[2] + 1) >> 1) as u8,
    ];
    (fg, bg)
}

#[inline(always)]
fn norm_w(d: [i32; 3]) -> i32 {
    2 * d[0] * d[0] + 4 * d[1] * d[1] + d[2] * d[2]
}

#[inline(always)]
fn dist_w(a: [u8; 3], b: [u8; 3]) -> i32 {
    norm_w([
        i32::from(a[0]) - i32::from(b[0]),
        i32::from(a[1]) - i32::from(b[1]),
        i32::from(a[2]) - i32::from(b[2]),
    ])
}

#[inline(always)]
pub fn luma(rgb: [u8; 3]) -> u32 {
    2 * u32::from(rgb[0]) + 4 * u32::from(rgb[1]) + u32::from(rgb[2])
}

fn emit_reduced_cell(dst: &mut ratatui::buffer::Cell, c: [[u8; 3]; 4], base: [u8; 3]) {
    let base_l = luma(base);
    let mut mask = 0u8;
    let mut peak = 0u32;
    for (k, px) in c.iter().enumerate() {
        let delta = luma(*px).saturating_sub(base_l);
        peak = peak.max(delta);
        if delta > 140 {
            mask |= 1u8 << k;
        }
    }
    if mask == 0 {
        return;
    }
    dst.set_symbol(QUAD_STRS[usize::from(mask)])
        .set_fg(Color::White)
        .set_bg(Color::Black);
    if peak < 480 {
        dst.modifier.insert(Modifier::DIM);
    } else if peak > 920 {
        dst.modifier.insert(Modifier::BOLD);
    }
}

fn emit_ascii_cell(dst: &mut ratatui::buffer::Cell, c: [[u8; 3]; 4], base: [u8; 3]) {
    let base_l = luma(base);
    let mut total = 0u32;
    let mut brightest = base;
    let mut max_l = 0u32;
    for px in c {
        let l = luma(px);
        total += l.saturating_sub(base_l);
        if l > max_l {
            max_l = l;
            brightest = px;
        }
    }
    let avg_delta = total / 4;
    if avg_delta < 40 {
        return;
    }
    let idx = ((avg_delta * 9) / 1400).clamp(1, 9) as usize;
    dst.set_symbol(ASCII_STRS[idx])
        .set_fg(Color::Rgb(brightest[0], brightest[1], brightest[2]));
}

/// 8-level vertical fractional bar renderer (`▁▂▃▄▅▆▇█`) with peak-hold LED caps.
pub fn draw_bars(
    buf: &mut Buffer,
    area: Rect,
    levels: &[f32],
    peaks: Option<&[f32]>,
    ascii: bool,
    reduced_color: bool,
) {
    if area.is_empty() || levels.is_empty() {
        return;
    }
    let cols = usize::from(area.width);
    let rows = usize::from(area.height);
    let glyphs = if ascii { &ASCII_BAR_STRS } else { &BAR_STRS };
    for x in 0..cols {
        let bin = (x * levels.len() / cols.max(1)).min(levels.len() - 1);
        let mag = levels[bin].clamp(0.0, 1.0);
        let peak = peaks
            .and_then(|p| p.get(bin).copied())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        draw_bar_column(
            buf,
            area.x + x as u16,
            area.y,
            rows,
            mag,
            peak,
            glyphs,
            ascii,
            reduced_color,
        );
    }
    if !reduced_color {
        super::register_rect(area);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_bar_column(
    buf: &mut Buffer,
    x: u16,
    y0: u16,
    rows: usize,
    mag: f32,
    peak: f32,
    glyphs: &[&'static str; 9],
    ascii: bool,
    reduced_color: bool,
) {
    let total_eighths = (mag * (rows * 8) as f32).round() as usize;
    let peak_row = if peak > 0.02 {
        let py = ((1.0 - peak) * (rows.saturating_sub(1)) as f32).round() as usize;
        Some(py.min(rows - 1))
    } else {
        None
    };
    for r in 0..rows {
        let from_bot = rows - 1 - r;
        let fill = total_eighths.saturating_sub(from_bot * 8).min(8);
        let y = y0 + r as u16;
        if fill > 0 {
            let ratio = (from_bot as f32 + 0.5) / rows.max(1) as f32;
            let color = bar_gradient_color(ratio, reduced_color);
            buf[(x, y)].set_symbol(glyphs[fill]).set_fg(color);
        }
        if peak_row == Some(r) && fill < 8 {
            let cap = if ascii { "-" } else { "▔" };
            let ink = if reduced_color {
                Color::White
            } else {
                theme::pal().text
            };
            buf[(x, y)].set_symbol(cap).set_fg(ink);
        }
    }
}

fn bar_gradient_color(ratio: f32, reduced_color: bool) -> Color {
    if reduced_color {
        return Color::White;
    }
    let pal = theme::pal();
    let (a, b, t) = if ratio < 0.45 {
        (pal.secondary, pal.primary, ratio / 0.45)
    } else if ratio < 0.78 {
        (pal.primary, pal.warn, (ratio - 0.45) / 0.33)
    } else {
        (pal.warn, pal.alert, ((ratio - 0.78) / 0.22).clamp(0.0, 1.0))
    };
    lerp_rgb(resolve_rgb(a), resolve_rgb(b), t)
}

#[inline(always)]
fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> Color {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color::Rgb(mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_solver_separates_two_colors_with_zero_bleed() {
        let base = [11, 23, 25];
        let amber = [253, 193, 113];
        let teal = [87, 210, 181];
        // Top-left = amber, rest = teal -> exact singleton '▘' with zero bleed!
        let (ch, fg, bg) = solve_quad_cell([amber, teal, teal, teal], base).unwrap();
        assert_eq!(ch, '▘');
        assert_eq!(fg, Color::Rgb(amber[0], amber[1], amber[2]));
        assert_eq!(bg, Color::Rgb(teal[0], teal[1], teal[2]));
    }

    #[test]
    fn quad_solver_canonicalizes_luma_and_skips_deadband() {
        let base = [11, 23, 25];
        assert!(solve_quad_cell([base, base, base, base], base).is_none());
        let hi = [200, 240, 220];
        let lo = [20, 40, 45];
        let (ch, fg, bg) = solve_quad_cell([lo, lo, hi, hi], base).unwrap();
        assert_eq!(ch, '▄');
        assert_eq!(fg, Color::Rgb(hi[0], hi[1], hi[2]));
        assert_eq!(bg, Color::Rgb(lo[0], lo[1], lo[2]));
        let (ch, fg, bg) = solve_quad_cell([hi, lo, lo, hi], base).unwrap();
        assert_eq!(ch, '▚');
        assert_eq!(fg, Color::Rgb(hi[0], hi[1], hi[2]));
        assert_eq!(bg, Color::Rgb(lo[0], lo[1], lo[2]));
        let (ch, fg, bg) = solve_quad_cell([lo, hi, hi, lo], base).unwrap();
        assert_eq!(ch, '▞');
        assert_eq!(fg, Color::Rgb(hi[0], hi[1], hi[2]));
        assert_eq!(bg, Color::Rgb(lo[0], lo[1], lo[2]));
    }

    #[test]
    fn holo_bars_respects_ascii_and_reduced_color() {
        let area = Rect::new(0, 0, 16, 4);
        let mut buf = Buffer::empty(area);
        let levels = [0.1, 0.4, 0.7, 0.95];
        draw_bars(&mut buf, area, &levels, Some(&levels), true, true);
        assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
    }
}
