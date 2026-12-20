//! NASA Mars Global Surveyor MOLA MEGDR 16-ppd laser altimetry tiles (`Olympus Mons`, `Hebes Chasma`).
//! Rows run north-to-south; longitudes are east-positive; elevations are metres relative to the Mars areoid.
use std::sync::{Arc, OnceLock};

const OLYMPUS_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/olympus.mola.zlib"));
const HEBES_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hebes.mola.zlib"));
const HEADER: usize = 13;
pub const PPD: f64 = 16.0;
pub const MARS_RADIUS_KM: f64 = 3396.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub metres: i16,
    pub observations: u16,
}

#[derive(Clone, Debug)]
pub struct Landmark {
    pub name: String,
    pub row: usize,
    pub col: usize,
}

#[derive(Clone, Debug)]
pub struct Site {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub row0: usize,
    pub col0: usize,
    pub rows: usize,
    pub cols: usize,
    pub min_m: i16,
    pub max_m: i16,
    pub landmarks: Vec<Landmark>,
    cells: Vec<Cell>,
}

impl Site {
    pub fn get(&self, row: usize, col: usize) -> Option<Cell> {
        if row >= self.rows || col >= self.cols {
            return None;
        }
        self.cells.get(row * self.cols + col).copied()
    }

    pub fn lat_lon(&self, row: usize, col: usize) -> (f64, f64) {
        let lat = 90.0 - ((self.row0 + row) as f64 + 0.5) / PPD;
        let lon = ((self.col0 + col) as f64 + 0.5) / PPD;
        (lat, lon)
    }

    pub fn row_step_km(&self) -> f64 {
        MARS_RADIUS_KM * (1.0 / PPD).to_radians()
    }

    pub fn col_step_km(&self, row: usize) -> f64 {
        let (lat, _) = self.lat_lon(row, 0);
        self.row_step_km() * lat.to_radians().cos()
    }

    /// Local terrain slope magnitude in degrees using centered finite differences.
    pub fn slope_deg(&self, row: usize, col: usize) -> f64 {
        let r0 = row.saturating_sub(1);
        let r1 = (row + 1).min(self.rows - 1);
        let c0 = col.saturating_sub(1);
        let c1 = (col + 1).min(self.cols - 1);
        let dz_r = f64::from(self.get(r1, col).unwrap().metres)
            - f64::from(self.get(r0, col).unwrap().metres);
        let dz_c = f64::from(self.get(row, c1).unwrap().metres)
            - f64::from(self.get(row, c0).unwrap().metres);
        let dy_m = ((r1 - r0).max(1) as f64) * self.row_step_km() * 1000.0;
        let dx_m = ((c1 - c0).max(1) as f64) * self.col_step_km(row).max(0.1) * 1000.0;
        (dz_r / dy_m).hypot(dz_c / dx_m).atan().to_degrees()
    }

    pub fn interpolated_cells(&self) -> usize {
        self.cells.iter().filter(|c| c.observations == 0).count()
    }
}

fn read_u16(raw: &[u8], off: usize) -> usize {
    usize::from(u16::from_be_bytes([raw[off], raw[off + 1]]))
}

fn parse_site(raw: &[u8], id: &str, name: &str, subtitle: &str, landmarks: Vec<Landmark>) -> Site {
    assert!(raw.len() >= HEADER && &raw[..4] == b"MOL1" && raw[4] == PPD as u8);
    let row0 = read_u16(raw, 5);
    let col0 = read_u16(raw, 7);
    let rows = read_u16(raw, 9);
    let cols = read_u16(raw, 11);
    assert_eq!(raw.len(), HEADER + rows * cols * 4);
    let mut cells = Vec::with_capacity(rows * cols);
    let (mut min_m, mut max_m) = (i16::MAX, i16::MIN);
    for chunk in raw[HEADER..].as_chunks::<4>().0 {
        let metres = i16::from_be_bytes([chunk[0], chunk[1]]);
        let observations = u16::from_be_bytes([chunk[2], chunk[3]]);
        min_m = min_m.min(metres);
        max_m = max_m.max(metres);
        cells.push(Cell {
            metres,
            observations,
        });
    }
    Site {
        id: id.into(),
        name: name.into(),
        subtitle: subtitle.into(),
        row0,
        col0,
        rows,
        cols,
        min_m,
        max_m,
        landmarks,
        cells,
    }
}

fn load_sites() -> Arc<Vec<Site>> {
    let olympus_raw = crate::asset_codec::inflate_zlib(OLYMPUS_ZLIB);
    let olympus = parse_site(
        &olympus_raw,
        "olympus",
        "OLYMPUS MONS",
        "THARSIS SHIELD VOLCANO (+21.2 km)",
        vec![
            Landmark {
                name: "SUMMIT CALDERA".into(),
                row: 105,
                col: 112,
            },
            Landmark {
                name: "NORTH BASAL SCARP".into(),
                row: 58,
                col: 112,
            },
            Landmark {
                name: "EAST FLANK SLOPE".into(),
                row: 105,
                col: 158,
            },
            Landmark {
                name: "WEST AUREOLE RIM".into(),
                row: 112,
                col: 54,
            },
        ],
    );
    drop(olympus_raw);
    let hebes_raw = crate::asset_codec::inflate_zlib(HEBES_ZLIB);
    let hebes = parse_site(
        &hebes_raw,
        "hebes",
        "HEBES CHASMA",
        "VALLES MARINERIS CLOSED TROUGH (-5.1 km)",
        vec![
            Landmark {
                name: "HEBES MENSA MESA".into(),
                row: 48,
                col: 64,
            },
            Landmark {
                name: "NORTH CANYON RIM".into(),
                row: 22,
                col: 64,
            },
            Landmark {
                name: "DEEP FLOOR TRENCH".into(),
                row: 64,
                col: 48,
            },
            Landmark {
                name: "EAST WALL SCARP".into(),
                row: 48,
                col: 96,
            },
        ],
    );
    Arc::new(vec![olympus, hebes])
}

pub fn sites() -> Arc<Vec<Site>> {
    static SITES: OnceLock<Arc<Vec<Site>>> = OnceLock::new();
    Arc::clone(SITES.get_or_init(load_sites))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mola_tiles_decode_verified_olympus_and_hebes_extremes() {
        let list = sites();
        assert_eq!(list.len(), 2);
        let oly = &list[0];
        let heb = &list[1];
        assert_eq!((oly.rows, oly.cols), (208, 224));
        assert!(oly.max_m > 21_000 && oly.min_m < -2_000);
        assert_eq!((heb.rows, heb.cols), (96, 128));
        assert!(heb.min_m < -4_000 && heb.max_m > 3_500);
        assert!(oly.slope_deg(58, 112).is_finite());
    }
}
