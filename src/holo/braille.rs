//! Razor-sharp 2x4 binary Braille vector fallback + lossless 1x2 half-block (`▀`) presenter.
//! Used on non-Kitty terminals, tmux, TestBackend, `--ascii`, and `--reduced-color`:
//! zero fuzzy 2x2 blocks, zero smeared backgrounds, strict layer-priority zero-bleed ink.
use crate::theme;
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::Color,
};
use std::cell::RefCell;

const BRAILLE_BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
const ASCII_RAMP: &[u8; 9] = b" .:-=+*#@";

#[derive(Clone, Copy)]
struct BrailleCell {
    mask: u8,
    priority: u8,
    ink: Color,
}

impl Default for BrailleCell {
    fn default() -> Self {
        Self {
            mask: 0,
            priority: 0,
            ink: theme::TEXT,
        }
    }
}

/// Reusable zero-allocation razor-sharp 2x4 Braille vector canvas.
#[derive(Default)]
pub struct BrailleGrid {
    pub area: Rect,
    cells: Vec<BrailleCell>,
}

thread_local! {
    static BRAILLE_SCRATCH: RefCell<BrailleGrid> = RefCell::new(BrailleGrid::default());
}

pub fn with_braille<R>(
    area: Rect,
    buf: &mut Buffer,
    ascii: bool,
    reduced_color: bool,
    draw: impl FnOnce(&mut BrailleGrid) -> R,
) -> R {
    BRAILLE_SCRATCH.with(|cell| {
        let mut grid = cell.borrow_mut();
        grid.begin(area);
        let out = draw(&mut grid);
        grid.paint(buf, ascii, reduced_color);
        out
    })
}

impl BrailleGrid {
    pub fn begin(&mut self, area: Rect) {
        self.area = area;
        let len = usize::from(area.width) * usize::from(area.height);
        self.cells.resize(len, BrailleCell::default());
        self.cells[..len].fill(BrailleCell::default());
    }

    #[inline(always)]
    pub fn width(&self) -> f64 {
        f64::from(self.area.width) * 2.0
    }

    #[inline(always)]
    pub fn height(&self) -> f64 {
        f64::from(self.area.height) * 4.0
    }

    pub fn cell_at(&self, (x, y): (f64, f64)) -> Option<Position> {
        let (x, y) = (x.round(), y.round());
        if !(0.0..self.width()).contains(&x) || !(0.0..self.height()).contains(&y) {
            return None;
        }
        Some(Position::new(
            self.area.x + (x as u16) / 2,
            self.area.y + (y as u16) / 4,
        ))
    }

    #[inline(always)]
    fn plot_xy(&mut self, xi: usize, yi: usize, ink: Color, priority: u8) {
        let idx = (yi >> 2) * usize::from(self.area.width) + (xi >> 1);
        let bit = BRAILLE_BITS[yi & 3][xi & 1];
        let cell = &mut self.cells[idx];
        if cell.mask == 0 || priority > cell.priority {
            cell.mask = bit;
            cell.priority = priority;
            cell.ink = ink;
        } else if priority == cell.priority {
            cell.mask |= bit;
            cell.ink = ink;
        }
    }

    /// Strict-priority single-dot plot: higher priority cleanly owns cell color (zero bleed!).
    #[inline(always)]
    pub fn dot(&mut self, x: f64, y: f64, ink: Color, priority: u8) {
        let (rx, ry) = (x.round(), y.round());
        if !(0.0..self.width()).contains(&rx) || !(0.0..self.height()).contains(&ry) {
            return;
        }
        self.plot_xy(rx as usize, ry as usize, ink, priority);
    }

    /// Crisp 1-dot vector line (zero Gaussian blur, zero cell background smear, fast DDA).
    pub fn line(&mut self, a: (f64, f64), b: (f64, f64), ink: Color, priority: u8) {
        let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil() as usize;
        if steps == 0 {
            self.dot(a.0, a.1, ink, priority);
            return;
        }
        let inv = 1.0 / steps as f64;
        let dx = (b.0 - a.0) * inv;
        let dy = (b.1 - a.1) * inv;
        let (max_x, max_y) = (self.width(), self.height());
        let (mut x, mut y) = (a.0, a.1);
        for _ in 0..=steps {
            let (rx, ry) = (x.round(), y.round());
            if rx >= 0.0 && rx < max_x && ry >= 0.0 && ry < max_y {
                self.plot_xy(rx as usize, ry as usize, ink, priority);
            }
            x += dx;
            y += dy;
        }
    }

    /// Crisp 1-dot circle outline.
    pub fn ring(&mut self, center: (f64, f64), radius: f64, ink: Color, priority: u8) {
        if radius <= 0.5 {
            return;
        }
        let steps = ((radius * std::f64::consts::TAU).ceil() as usize).clamp(16, 360);
        let inv = std::f64::consts::TAU / steps as f64;
        for i in 0..steps {
            let (s, c) = (i as f64 * inv).sin_cos();
            self.dot(center.0 + c * radius, center.1 + s * radius, ink, priority);
        }
    }

    /// Subtle low-priority dashed horizontal gridline (priority 0, never overpowers vectors).
    pub fn grid_hline(&mut self, y: f64, ink: Color, step: usize) {
        let w = self.width() as usize;
        for x in (0..w).step_by(step.max(2)) {
            self.dot(x as f64, y, ink, 0);
        }
    }

    /// Subtle low-priority dashed vertical gridline (priority 0).
    pub fn grid_vline(&mut self, x: f64, ink: Color, step: usize) {
        let h = self.height() as usize;
        for y in (0..h).step_by(step.max(2)) {
            self.dot(x, y as f64, ink, 0);
        }
    }

    /// Clean stippled vertical fill underneath a curve segment (priority 1, below curve priority 4).
    pub fn area_fill(&mut self, a: (f64, f64), b: (f64, f64), baseline_y: f64, ink: Color) {
        let (p0, p1) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let span = p1.0 - p0.0;
        if span < 0.25 {
            return;
        }
        let x0 = p0.0.ceil().max(0.0) as usize;
        let x1 = (p1.0.floor().max(0.0) as usize).min(self.width().max(1.0) as usize - 1);
        for x in x0..=x1 {
            let t = ((x as f64 - p0.0) / span).clamp(0.0, 1.0);
            let cy = p0.1 + (p1.1 - p0.1) * t;
            let lo = cy.min(baseline_y).ceil() as usize;
            let hi = cy.max(baseline_y).floor() as usize;
            for y in (lo..=hi).step_by(2) {
                if ((x + y) & 1) == 0 {
                    self.dot(x as f64, y as f64, ink, 1);
                }
            }
        }
    }

    pub fn paint(&self, buf: &mut Buffer, ascii: bool, reduced_color: bool) {
        if self.area.is_empty() || self.area.x < buf.area.x || self.area.y < buf.area.y {
            return;
        }
        let w = usize::from(buf.area.right().saturating_sub(self.area.x))
            .min(usize::from(self.area.width));
        let h = usize::from(buf.area.bottom().saturating_sub(self.area.y))
            .min(usize::from(self.area.height));
        let stride = usize::from(self.area.width);
        let buf_w = usize::from(buf.area.width);
        let bx = usize::from(self.area.x - buf.area.x);
        let by = usize::from(self.area.y - buf.area.y);
        for cy in 0..h {
            let src_row = cy * stride;
            let dst_row = (by + cy) * buf_w + bx;
            for cx in 0..w {
                let c = self.cells[src_row + cx];
                if c.mask == 0 {
                    continue;
                }
                let ch = if ascii {
                    ASCII_RAMP[c.mask.count_ones() as usize] as char
                } else {
                    char::from_u32(0x2800 + u32::from(c.mask)).unwrap_or(' ')
                };
                let fg = if reduced_color { Color::White } else { c.ink };
                buf.content[dst_row + cx].set_char(ch).set_fg(fg);
            }
        }
    }
}

/// Lossless `▀` half-block (`W x 2H`) continuous-field presenter (exact 2 RGB pixels per cell).
pub fn paint_half_blocks(
    buf: &mut Buffer,
    area: Rect,
    sample: impl Fn(usize, usize) -> Option<[u8; 3]>,
    bg_rgb: [u8; 3],
    ascii: bool,
    reduced_color: bool,
) {
    if area.is_empty() || area.x < buf.area.x || area.y < buf.area.y {
        return;
    }
    let w = usize::from(buf.area.right().saturating_sub(area.x)).min(usize::from(area.width));
    let h = usize::from(buf.area.bottom().saturating_sub(area.y)).min(usize::from(area.height));
    let buf_w = usize::from(buf.area.width);
    let bx = usize::from(area.x - buf.area.x);
    let by = usize::from(area.y - buf.area.y);
    let plain = ascii || reduced_color;
    for y in 0..h {
        let row_flat = (by + y) * buf_w + bx;
        for x in 0..w {
            paint_half_cell(
                &mut buf.content[row_flat + x],
                sample(x, y * 2),
                sample(x, y * 2 + 1),
                bg_rgb,
                plain,
                ascii,
            );
        }
    }
    if !plain {
        super::register_rect(area);
    }
}

#[inline(always)]
fn paint_half_cell(
    dst: &mut ratatui::buffer::Cell,
    top: Option<[u8; 3]>,
    bot: Option<[u8; 3]>,
    bg_rgb: [u8; 3],
    plain: bool,
    ascii: bool,
) {
    if top.is_none() && bot.is_none() {
        return;
    }
    if plain {
        paint_half_plain(dst, top, bot, bg_rgb, ascii);
        return;
    }
    let t = top.unwrap_or(bg_rgb);
    let b = bot.unwrap_or(bg_rgb);
    dst.set_symbol("▀")
        .set_fg(Color::Rgb(t[0], t[1], t[2]))
        .set_bg(Color::Rgb(b[0], b[1], b[2]));
}

fn paint_half_plain(
    dst: &mut ratatui::buffer::Cell,
    top: Option<[u8; 3]>,
    bot: Option<[u8; 3]>,
    bg: [u8; 3],
    ascii: bool,
) {
    let t = top.unwrap_or(bg);
    let b = bot.unwrap_or(bg);
    let lum = |c: [u8; 3]| (2 * u32::from(c[0]) + 4 * u32::from(c[1]) + u32::from(c[2])) / 7;
    let avg = (lum(t) + lum(b)) / 2;
    let bg_l = lum(bg);
    if avg <= bg_l + 6 {
        return;
    }
    let idx = (((avg - bg_l) * 8) / 220).clamp(1, 8) as usize;
    let ch = if ascii {
        ASCII_RAMP[idx] as char
    } else if top.is_some() && bot.is_none() {
        '▀'
    } else if top.is_none() && bot.is_some() {
        '▄'
    } else {
        '█'
    };
    dst.set_char(ch).set_fg(Color::White);
}
