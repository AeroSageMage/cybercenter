//! Zero-allocation, layer-isolated 2x4 Braille plot buffer (no cross-layer color bleed).
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::cell::RefCell;

#[derive(Clone, Copy)]
struct Cell {
    mask: u8,
    ink: Color,
    layer: u8,
}

const EMPTY_CELL: Cell = Cell {
    mask: 0,
    ink: Color::Reset,
    layer: 0,
};

thread_local! {
    static PLOT_SCRATCH: RefCell<Vec<Cell>> = const { RefCell::new(Vec::new()) };
}

pub struct Plot {
    area: Rect,
    cells: Vec<Cell>,
}

impl Plot {
    pub fn new(area: Rect) -> Self {
        let len = usize::from(area.width) * usize::from(area.height);
        let mut cells = PLOT_SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut()));
        cells.resize(len, EMPTY_CELL);
        cells[..len].fill(EMPTY_CELL);
        Self { area, cells }
    }
    pub fn width(&self) -> f64 {
        f64::from(self.area.width) * 2.0
    }
    pub fn height(&self) -> f64 {
        f64::from(self.area.height) * 4.0
    }
    fn pixel(&self, x: f64, y: f64) -> Option<(usize, usize)> {
        let (x, y) = (x.round(), y.round());
        if !(0.0..self.width()).contains(&x) || !(0.0..self.height()).contains(&y) {
            return None;
        }
        Some((x as usize, y as usize))
    }
    /// The terminal cell containing the same Braille dot that `dot` would draw.
    #[cfg(test)]
    pub(crate) fn cell_at(&self, (x, y): (f64, f64)) -> Option<ratatui::layout::Position> {
        let (x, y) = self.pixel(x, y)?;
        Some(ratatui::layout::Position::new(
            self.area.x + (x / 2) as u16,
            self.area.y + (y / 4) as u16,
        ))
    }
    pub fn dot(&mut self, x: f64, y: f64, ink: Color, layer: u8) {
        let Some((x, y)) = self.pixel(x, y) else {
            return;
        };
        const BITS: [[u8; 2]; 4] = [[1, 8], [2, 16], [4, 32], [64, 128]];
        let bit = BITS[y & 3][x & 1];
        let cell = &mut self.cells[(y >> 2) * usize::from(self.area.width) + (x >> 1)];
        if cell.mask == 0 || layer > cell.layer {
            cell.mask = bit;
            cell.ink = ink;
            cell.layer = layer;
        } else if layer == cell.layer {
            cell.mask |= bit;
            cell.ink = ink;
        }
    }
    pub fn line(&mut self, a: (f64, f64), b: (f64, f64), ink: Color, layer: u8) {
        if a.0.max(b.0) < 0.0
            || a.1.max(b.1) < 0.0
            || a.0.min(b.0) >= self.width()
            || a.1.min(b.1) >= self.height()
        {
            return;
        }
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let n = dx.abs().max(dy.abs()).ceil().clamp(1.0, 4096.0) as usize;
        for i in 0..=n {
            let t = i as f64 / n as f64;
            self.dot(a.0 + dx * t, a.1 + dy * t, ink, layer);
        }
    }
    pub fn paint(mut self, buf: &mut Buffer, ascii: bool) {
        let w = usize::from(self.area.width);
        let len = w * usize::from(self.area.height);
        for (i, c) in self.cells[..len].iter().enumerate() {
            if c.mask == 0 {
                continue;
            }
            let ch = if ascii {
                b" ..:+*#%@@"[c.mask.count_ones() as usize] as char
            } else {
                char::from_u32(0x2800 + u32::from(c.mask)).unwrap_or(' ')
            };
            buf[(self.area.x + (i % w) as u16, self.area.y + (i / w) as u16)]
                .set_char(ch)
                .set_fg(c.ink);
        }
        let recycled = std::mem::take(&mut self.cells);
        PLOT_SCRATCH.with(|s| *s.borrow_mut() = recycled);
    }
}
