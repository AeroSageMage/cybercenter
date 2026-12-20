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

const fn build_braille_chars() -> [char; 256] {
    let mut chars = [' '; 256];
    let mut i = 0;
    while i < 256 {
        chars[i] = match char::from_u32(0x2800 + i as u32) {
            Some(ch) => ch,
            None => ' ',
        };
        i += 1;
    }
    chars
}

static BRAILLE_CHARS: [char; 256] = build_braille_chars();

#[inline(always)]
fn point_inside(p: (f64, f64), bound_x: f64, bound_y: f64) -> bool {
    p.0 >= 0.0 && p.0 < bound_x && p.1 >= 0.0 && p.1 < bound_y
}

fn line_bbox_misses(a: (f64, f64), b: (f64, f64), bound_x: f64, bound_y: f64) -> bool {
    if bound_x <= 0.0 || bound_y <= 0.0 {
        return true;
    }
    let lo_x = a.0.min(b.0);
    let hi_x = a.0.max(b.0);
    let lo_y = a.1.min(b.1);
    let hi_y = a.1.max(b.1);
    lo_x > bound_x || hi_x < -0.5 || lo_y > bound_y || hi_y < -0.5
}

fn clip_axis(p: f64, q: f64, u0: f64, u1: f64) -> Option<(f64, f64)> {
    if p == 0.0 {
        return (q >= 0.0).then_some((u0, u1));
    }
    let r = q / p;
    if p < 0.0 {
        if r > u1 {
            return None;
        }
        Some((u0.max(r), u1))
    } else {
        if r < u0 {
            return None;
        }
        Some((u0, u1.min(r)))
    }
}

fn clip_line_params(
    a: (f64, f64),
    b: (f64, f64),
    bound_x: f64,
    bound_y: f64,
) -> Option<(f64, f64)> {
    let max_x = bound_x - 0.5;
    let max_y = bound_y - 0.5;
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut u0 = 0.0;
    let mut u1 = 1.0;
    for (p, q) in [
        (-dx, a.0 + 0.5),
        (dx, max_x - a.0),
        (-dy, a.1 + 0.5),
        (dy, max_y - a.1),
    ] {
        let next = clip_axis(p, q, u0, u1)?;
        u0 = next.0;
        u1 = next.1;
    }
    (u0 <= u1).then_some((u0, u1))
}

fn clipped_sample_range(t0: f64, t1: f64, steps: usize) -> Option<(usize, usize)> {
    let scale = steps as f64;
    let first = ((t0 * scale).floor() as isize - 2).max(0) as usize;
    let last = ((t1 * scale).ceil() as isize + 2).min(steps as isize) as usize;
    (first <= last).then_some((first, last))
}

#[derive(Clone, Copy)]
struct DdaLine {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
    steps: usize,
}

fn clipped_run(
    a: (f64, f64),
    b: (f64, f64),
    line: DdaLine,
    bound_x: f64,
    bound_y: f64,
) -> Option<DdaLine> {
    let (t0, t1) = clip_line_params(a, b, bound_x, bound_y)?;
    let (first, last) = clipped_sample_range(t0, t1, line.steps)?;
    Some(DdaLine {
        x: a.0 + line.dx * first as f64,
        y: a.1 + line.dy * first as f64,
        dx: line.dx,
        dy: line.dy,
        steps: last - first,
    })
}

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

#[inline]
pub fn with_braille<R>(
    area: Rect,
    buf: &mut Buffer,
    ascii: bool,
    reduced_color: bool,
    draw: impl FnOnce(&mut BrailleGrid) -> R,
) -> R {
    let mut draw = Some(draw);
    let mut out = None;
    with_braille_in(area, buf, ascii, reduced_color, &mut |grid| {
        out = Some(draw.take().expect("Braille draw closure consumed")(grid));
    });
    out.expect("Braille draw closure must run")
}

#[inline(never)]
fn with_braille_in(
    area: Rect,
    buf: &mut Buffer,
    ascii: bool,
    reduced_color: bool,
    draw: &mut dyn FnMut(&mut BrailleGrid),
) {
    BRAILLE_SCRATCH.with(|cell| {
        let mut grid = cell.borrow_mut();
        grid.begin(area);
        draw(&mut grid);
        grid.paint(buf, ascii, reduced_color);
    });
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

    fn plot_dda(&mut self, line: DdaLine, ink: Color, priority: u8) {
        let DdaLine {
            mut x,
            mut y,
            dx,
            dy,
            steps,
        } = line;
        let (max_x, max_y) = (self.width(), self.height());
        for _ in 0..=steps {
            let (rx, ry) = (x.round(), y.round());
            if rx >= 0.0 && rx < max_x && ry >= 0.0 && ry < max_y {
                self.plot_xy(rx as usize, ry as usize, ink, priority);
            }
            x += dx;
            y += dy;
        }
    }

    fn clipped_line(
        &mut self,
        a: (f64, f64),
        b: (f64, f64),
        line: DdaLine,
        ink: Color,
        priority: u8,
    ) {
        if let Some(run) = clipped_run(a, b, line, self.width(), self.height()) {
            self.plot_dda(run, ink, priority);
        }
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
        if point_inside(a, max_x, max_y) && point_inside(b, max_x, max_y) {
            self.plot_dda(
                DdaLine {
                    x: a.0,
                    y: a.1,
                    dx,
                    dy,
                    steps,
                },
                ink,
                priority,
            );
            return;
        }
        if line_bbox_misses(a, b, max_x, max_y) {
            return;
        }
        self.clipped_line(
            a,
            b,
            DdaLine {
                x: a.0,
                y: a.1,
                dx,
                dy,
                steps,
            },
            ink,
            priority,
        );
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
                    BRAILLE_CHARS[usize::from(c.mask)]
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

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_line(
        grid: &mut BrailleGrid,
        a: (f64, f64),
        b: (f64, f64),
        ink: Color,
        priority: u8,
    ) {
        let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil() as usize;
        if steps == 0 {
            grid.dot(a.0, a.1, ink, priority);
            return;
        }
        let inv = 1.0 / steps as f64;
        let dx = (b.0 - a.0) * inv;
        let dy = (b.1 - a.1) * inv;
        let (max_x, max_y) = (grid.width(), grid.height());
        let (mut x, mut y) = (a.0, a.1);
        for _ in 0..=steps {
            let (rx, ry) = (x.round(), y.round());
            if rx >= 0.0 && rx < max_x && ry >= 0.0 && ry < max_y {
                grid.plot_xy(rx as usize, ry as usize, ink, priority);
            }
            x += dx;
            y += dy;
        }
    }

    fn reference_paint(grid: &BrailleGrid, buf: &mut Buffer, ascii: bool, reduced_color: bool) {
        if grid.area.is_empty() || grid.area.x < buf.area.x || grid.area.y < buf.area.y {
            return;
        }
        let w = usize::from(buf.area.right().saturating_sub(grid.area.x))
            .min(usize::from(grid.area.width));
        let h = usize::from(buf.area.bottom().saturating_sub(grid.area.y))
            .min(usize::from(grid.area.height));
        let stride = usize::from(grid.area.width);
        let buf_w = usize::from(buf.area.width);
        let bx = usize::from(grid.area.x - buf.area.x);
        let by = usize::from(grid.area.y - buf.area.y);
        for cy in 0..h {
            let src_row = cy * stride;
            let dst_row = (by + cy) * buf_w + bx;
            for cx in 0..w {
                let c = grid.cells[src_row + cx];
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

    fn assert_same_grid(actual: &BrailleGrid, reference: &BrailleGrid) {
        assert_eq!(actual.cells.len(), reference.cells.len());
        for (a, r) in actual.cells.iter().zip(&reference.cells) {
            assert_eq!((a.mask, a.priority, a.ink), (r.mask, r.priority, r.ink));
        }
    }

    #[test]
    fn braille_lut_matches_unicode_scalar_range() {
        for (mask, ch) in BRAILLE_CHARS.iter().enumerate() {
            assert_eq!(*ch, char::from_u32(0x2800 + mask as u32).unwrap());
        }
    }

    #[test]
    fn line_matches_reference_in_bounds_clipped_and_outside() {
        let area = Rect::new(0, 0, 16, 8);
        let cases = [
            ((1.2, 3.4), (23.4, 11.5)),
            ((-100.0, 5.0), (100.0, 5.0)),
            ((-100.0, -100.0), (100.0, 100.0)),
            ((-20.3, -4.7), (25.8, 20.2)),
            ((2.5, 3.5), (200.0, 20.0)),
            ((-100.0, -100.0), (-50.0, -80.0)),
            ((8.0, -50.0), (8.0, 50.0)),
        ];
        for (a, b) in cases {
            let mut actual = BrailleGrid::default();
            let mut reference = BrailleGrid::default();
            actual.begin(area);
            reference.begin(area);
            actual.line(a, b, Color::Rgb(10, 20, 30), 4);
            reference_line(&mut reference, a, b, Color::Rgb(10, 20, 30), 4);
            assert_same_grid(&actual, &reference);
        }
    }

    #[test]
    fn clipped_lines_match_reference_across_deterministic_sweep() {
        let area = Rect::new(0, 0, 16, 8);
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..128 {
            let mut unit = || {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ((seed >> 11) as f64) / 9_007_199_254_740_992.0
            };
            let a = (unit() * 400.0 - 200.0, unit() * 400.0 - 200.0);
            let b = (unit() * 400.0 - 200.0, unit() * 400.0 - 200.0);
            let mut actual = BrailleGrid::default();
            let mut reference = BrailleGrid::default();
            actual.begin(area);
            reference.begin(area);
            actual.line(a, b, Color::Rgb(10, 20, 30), 4);
            reference_line(&mut reference, a, b, Color::Rgb(10, 20, 30), 4);
            assert_same_grid(&actual, &reference);
        }
    }

    #[test]
    fn paint_matches_reference_for_all_masks_and_ascii() {
        let area = Rect::new(0, 0, 16, 16);
        let mut grid = BrailleGrid::default();
        grid.begin(area);
        for (i, cell) in grid.cells.iter_mut().enumerate() {
            cell.mask = i as u8;
            cell.priority = 4;
            cell.ink = Color::Rgb(i as u8, 20, 30);
        }
        for ascii in [false, true] {
            for reduced_color in [false, true] {
                let mut actual = Buffer::empty(area);
                let mut reference = Buffer::empty(area);
                grid.paint(&mut actual, ascii, reduced_color);
                reference_paint(&grid, &mut reference, ascii, reduced_color);
                assert_eq!(actual, reference);
            }
        }
    }

    #[test]
    fn far_offscreen_line_fast_forwards_to_only_clipped_steps() {
        let area = Rect::new(0, 0, 16, 8);
        let a: (f64, f64) = (-1000.3, 5.1);
        let b: (f64, f64) = (10.4, 15.7);
        let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil() as usize;
        let inv = 1.0 / steps as f64;
        let line = DdaLine {
            x: a.0,
            y: a.1,
            dx: (b.0 - a.0) * inv,
            dy: (b.1 - a.1) * inv,
            steps,
        };
        let run = clipped_run(a, b, line, 32.0, 32.0).unwrap();
        assert!(line.steps >= 1000);
        assert!(run.steps <= 20, "clipped run used {} steps", run.steps);

        let mut actual = BrailleGrid::default();
        let mut reference = BrailleGrid::default();
        actual.begin(area);
        reference.begin(area);
        actual.line(a, b, Color::Rgb(10, 20, 30), 4);
        reference_line(&mut reference, a, b, Color::Rgb(10, 20, 30), 4);
        assert_same_grid(&actual, &reference);
    }

    #[test]
    fn painted_lines_match_reference_for_clipped_and_outside_cases() {
        let area = Rect::new(0, 0, 16, 8);
        let cases = [
            ((1.2, 3.4), (23.4, 11.5)),
            ((-100.0, 5.0), (100.0, 5.0)),
            ((-20.3, -4.7), (25.8, 20.2)),
            ((-100.0, -100.0), (-50.0, -80.0)),
        ];
        for (a, b) in cases {
            let mut actual_grid = BrailleGrid::default();
            let mut reference_grid = BrailleGrid::default();
            actual_grid.begin(area);
            reference_grid.begin(area);
            actual_grid.line(a, b, Color::Rgb(10, 20, 30), 4);
            reference_line(&mut reference_grid, a, b, Color::Rgb(10, 20, 30), 4);
            for reduced_color in [false, true] {
                let mut actual = Buffer::empty(area);
                let mut reference = Buffer::empty(area);
                actual_grid.paint(&mut actual, false, reduced_color);
                reference_paint(&reference_grid, &mut reference, false, reduced_color);
                assert_eq!(actual, reference);
            }
        }
    }
}
