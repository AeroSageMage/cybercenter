//! Observed annual AIS track traversals from NOAA/BOEM/USCG, not live routes.
use std::sync::OnceLock;

use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
    },
    ocean_cargo_ctrl::CargoCtrl,
    ocean_cargo_gpu::MAP,
    palette::Palette,
};

pub(crate) const WIDTH: usize = 160;
pub(crate) const HEIGHT: usize = 100;
pub(crate) const YEARS: [u16; 2] = [2023, 2024];
const DATA_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ocean-lanes.bin.zlib"));

fn lanes() -> &'static [u8] {
    static DATA: OnceLock<Vec<u8>> = OnceLock::new();
    DATA.get_or_init(|| crate::asset_codec::inflate_zlib(DATA_ZLIB))
}
const HEADER: usize = 12;
const SCALE_MAX: f32 = 100_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cell(pub usize, pub usize);

fn count_in(data: &[u8], zone: usize, year: usize, Cell(x, y): Cell) -> Option<u32> {
    if !(3..5).contains(&zone) || year >= YEARS.len() || x >= WIDTH || y >= HEIGHT {
        return None;
    }
    let plate = year * 2 + zone.checked_sub(3)?;
    let i = HEADER + ((plate * HEIGHT + y) * WIDTH + x) * 4;
    let count = u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?);
    (count > 0).then_some(count)
}

pub(crate) fn count(zone: usize, year: usize, cell: Cell) -> Option<u32> {
    count_in(lanes(), zone, year, cell)
}

pub(crate) fn at(x: f32, y: f32) -> Option<Cell> {
    let [l, t, r, b] = MAP;
    ((l..r).contains(&x) && (t..b).contains(&y)).then(|| {
        Cell(
            ((x - l) / (r - l) * WIDTH as f32) as usize,
            ((y - t) / (b - t) * HEIGHT as f32) as usize,
        )
    })
}

fn stepped(index: usize, d: i8, span: usize) -> usize {
    index.saturating_add_signed(d as isize).min(span - 1)
}

impl Cell {
    pub(crate) fn jog(&mut self, x: i8, y: i8) {
        self.0 = stepped(self.0, x, WIDTH);
        self.1 = stepped(self.1, y, HEIGHT);
    }
}

pub(crate) fn coordinates(zone: usize, Cell(x, y): Cell) -> (f32, f32) {
    let s = super::ocean_cargo_ctrl::SECTORS[zone];
    let lon = s.west + (s.east - s.west) * (x as f32 + 0.5) / WIDTH as f32;
    let lat = s.north - (s.north - s.south) * (y as f32 + 0.5) / HEIGHT as f32;
    (lat, lon)
}

pub(crate) fn archive_focus(zone: usize) -> Cell {
    // Geographic anchors for the two archive sectors: San Pedro Bay and Lower Bay.
    if zone == 3 {
        Cell(69, 42)
    } else {
        Cell(39, 52)
    }
}

fn log_scale(n: u32) -> f32 {
    ((n as f32).ln_1p() / SCALE_MAX.ln_1p()).min(1.)
}

fn heat(p: &Palette, n: u32) -> ([u8; 3], u32) {
    let t = log_scale(n);
    let low = color_rgb(p.secondary);
    let high = color_rgb(p.warn);
    let ink =
        std::array::from_fn(|i| (f32::from(low[i]) * (1. - t) + f32::from(high[i]) * t) as u8);
    (ink, (36. + 213. * t) as u32)
}

fn layer(f: &mut PixelFb, p: &Palette, c: CargoCtrl) {
    let [l, t, r, b] = MAP;
    let (w, h) = (f.w as f32, f.h as f32);
    let x = |x: usize| (w * (l + (r - l) * x as f32 / WIDTH as f32)) as usize;
    let y = |y: usize| (h * (t + (b - t) * y as f32 / HEIGHT as f32)) as usize;
    let data = lanes();
    for j in 0..HEIGHT {
        for i in 0..WIDTH {
            let Some(n) = count_in(data, c.zone, c.lane_year, Cell(i, j)) else {
                continue;
            };
            let (ink, alpha) = heat(p, n);
            for row in y(j)..y(j + 1) {
                f.blend_span_u8(row, x(i), x(i + 1), ink, alpha);
            }
        }
    }
}

fn compare_bars(f: &mut PixelFb, p: &Palette, c: CargoCtrl) {
    let start = (f.w as f32 * 0.734) as usize;
    let full = (f.w as f32 * 0.216) as usize;
    let largest = (0..YEARS.len())
        .filter_map(|year| count(c.zone, year, c.lane_cell))
        .max()
        .unwrap_or(1) as f32;
    for (year, y) in [0.284, 0.356].into_iter().enumerate() {
        let y = (f.h as f32 * y) as usize;
        f.fill_rect_over(start, y, full, 5, color_rgb(p.edge), 0.60);
        if let Some(n) = count(c.zone, year, c.lane_cell) {
            let (ink, _) = heat(p, n);
            f.fill_rect_over(
                start,
                y,
                (full as f32 * n as f32 / largest) as usize,
                5,
                ink,
                0.99,
            );
        }
    }
}

fn legend(f: &mut PixelFb, p: &Palette) {
    let start = (f.w as f32 * 0.074) as usize;
    let length = (f.w as f32 * 0.36) as usize;
    let top = (f.h as f32 * 0.885) as usize;
    for i in 0..length {
        let n = 10_f32.powf(5. * i as f32 / length as f32) as u32;
        let (ink, alpha) = heat(p, n);
        for y in top..top + 7 {
            f.blend_span_u8(y, start + i, start + i + 1, ink, alpha);
        }
    }
}

fn transect(f: &mut PixelFb, p: &Palette, c: CargoCtrl) {
    let [left, top, right, bottom] = [0.734, 0.62, 0.95, 0.80];
    for v in [0., 0.5, 1.] {
        let y = f.h as f32 * (top + v * (bottom - top));
        f.line_aa(
            (left * f.w as f32, y),
            (right * f.w as f32, y),
            color_rgb(p.edge),
            0.65,
            1.0,
            0.63,
            false,
        );
    }
    for (year, color) in [p.secondary, p.warn].into_iter().enumerate() {
        trace(f, c, year, color_rgb(color), [left, top, right, bottom]);
    }
    let x = (left + right) * f.w as f32 * 0.5;
    f.line_aa(
        (x, top * f.h as f32),
        (x, bottom * f.h as f32),
        color_rgb(p.reticle),
        0.6,
        1.3,
        0.63,
        false,
    );
}

fn trace(f: &mut PixelFb, c: CargoCtrl, year: usize, ink: [u8; 3], bounds: [f32; 4]) {
    let [l, t, r, b] = bounds;
    let w = f.w as f32;
    let h = f.h as f32;
    let points = (0..21).map(|i| {
        let x = c.lane_cell.0.checked_add_signed(i as isize - 10)?;
        let value = count(c.zone, year, Cell(x, c.lane_cell.1))?;
        Some((
            (l + (r - l) * i as f32 / 20.) * w,
            (b - (b - t) * log_scale(value)) * h,
        ))
    });
    let mut previous = None;
    for point in points {
        if let (Some(a), Some(b)) = (previous, point) {
            f.line_aa(a, b, ink, 1.1, 1.8, 0.96, false);
        }
        previous = point;
    }
}

pub(crate) fn draw(f: &mut PixelFb, p: &Palette, c: CargoCtrl) {
    let key = BackdropKey {
        tag: 996,
        w: f.w as u16,
        h: f.h as u16,
        pal_hash: holo::palette_hash(*p),
        params: 100 + c.zone as u64 * 2 + c.lane_year as u64,
    };
    cache::get_or_render(f, key, false, |f| {
        super::ocean_cargo_gpu::plot_back(f, p, super::ocean_cargo_ctrl::SECTORS[c.zone], c.zone);
        layer(f, p, c);
        legend(f, p);
    });
    let [l, t, r, b] = MAP;
    let Cell(a, b0) = c.lane_cell;
    let x = f.w as f32 * (l + (r - l) * (a as f32 + 0.5) / WIDTH as f32);
    let y = f.h as f32 * (t + (b - t) * (b0 as f32 + 0.5) / HEIGHT as f32);
    let ink = color_rgb(p.reticle);
    f.ring_aa(x, y, 9., ink, 0.9, 2.8, 0.94, false);
    f.dot_glow(x, y, ink, 1.8, 5., 0.96, true);
    compare_bars(f, p, c);
    transect(f, p, c);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_and_archives_match() {
        assert_eq!(lanes().len(), HEADER + 4 * WIDTH * HEIGHT * 4);
        assert_eq!(&lanes()[..HEADER], b"AIS1\xa0\x00\x64\x00\x02\x00\x02\x00");
        for year in 0..YEARS.len() {
            for zone in 3..5 {
                assert!((0..WIDTH).any(|i| {
                    (0..HEIGHT).any(|j| count(zone, year, Cell(i, j)).is_some_and(|n| n > 1000))
                }));
            }
        }
        assert_eq!(count(2, 0, Cell(0, 0)), None);
        assert_eq!(count(3, 0, Cell(WIDTH, 0)), None);
    }

    #[test]
    fn pick_and_jog_keep_cells_inside_map() {
        assert_eq!(at(MAP[0], MAP[1]), Some(Cell(0, 0)));
        assert_eq!(at(MAP[2], MAP[3]), None);
        let mut c = Cell(0, HEIGHT - 1);
        c.jog(-1, 1);
        assert_eq!(c, Cell(0, HEIGHT - 1));
        c.jog(1, -1);
        assert_eq!(c, Cell(1, HEIGHT - 2));
    }
}
