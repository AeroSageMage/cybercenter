//! NOAA/NSIDC Sea Ice Index v4: preserved cells plus independent extent time series.
use std::{io::Read, sync::OnceLock};

const MAPS: [[&[u8]; 2]; 3] = [
    [
        include_bytes!("providers/fixtures/polar_ice/N-20230501.pice"),
        include_bytes!("providers/fixtures/polar_ice/S-20230501.pice"),
    ],
    [
        include_bytes!("providers/fixtures/polar_ice/N-20120916.pice"),
        include_bytes!("providers/fixtures/polar_ice/S-20120916.pice"),
    ],
    [
        include_bytes!("providers/fixtures/polar_ice/N-20230916.pice"),
        include_bytes!("providers/fixtures/polar_ice/S-20230916.pice"),
    ],
];
pub(crate) const DATES: [&str; 3] = ["2023-05-01", "2012-09-16", "2023-09-16"];
const SERIES_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/paired-extent.csv.zlib"));

fn series_csv() -> &'static str {
    static SERIES: OnceLock<String> = OnceLock::new();
    SERIES
        .get_or_init(|| crate::asset_codec::inflate_zlib_str(SERIES_ZLIB))
        .as_str()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IceCell {
    Ocean,
    BelowThreshold,
    Concentration(u16),
    PoleHole,
    Coast,
    Land,
    Missing,
}

pub(crate) struct Map {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) origin_m: (i32, i32),
    pub(crate) epsg: u16,
    cells: Vec<u16>,
}

impl Map {
    pub(crate) fn cell(&self, x: usize, y: usize) -> Option<IceCell> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(match self.cells[y * self.width + x] {
            0 => IceCell::Ocean,
            1..=149 => IceCell::BelowThreshold,
            v @ 150..=1000 => IceCell::Concentration(v),
            2510 => IceCell::PoleHole,
            2530 => IceCell::Coast,
            2540 => IceCell::Land,
            _ => IceCell::Missing,
        })
    }
}

fn read_map(data: &[u8]) -> Map {
    assert_eq!(&data[..5], b"PICE\x01");
    let mut bytes = Vec::new();
    flate2::read::ZlibDecoder::new(&data[5..])
        .take(280_000)
        .read_to_end(&mut bytes)
        .expect("verified NOAA GeoTIFF fixture");
    let u16_at = |i| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let i32_at = |i| i32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let (width, height) = (usize::from(u16_at(0)), usize::from(u16_at(2)));
    assert_eq!(bytes.len(), 14 + width * height * 2);
    let cells = (14..bytes.len()).step_by(2).map(u16_at).collect();
    Map {
        width,
        height,
        origin_m: (i32_at(4), i32_at(8)),
        epsg: u16_at(12),
        cells,
    }
}

pub(crate) fn maps(date: usize) -> &'static [Map; 2] {
    static M: [OnceLock<[Map; 2]>; 3] = [const { OnceLock::new() }; 3];
    M[date].get_or_init(|| MAPS[date].map(read_map))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Day {
    pub(crate) date: &'static str,
    pub(crate) readings: [Extent; 2],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Extent {
    pub(crate) extent_mkm2: Option<f32>,
    pub(crate) missing_mkm2: Option<f32>,
    pub(crate) median_mkm2: Option<f32>,
    pub(crate) p10_mkm2: Option<f32>,
    pub(crate) p90_mkm2: Option<f32>,
    pub(crate) clim_n: u8,
}

fn parse_value(it: &mut impl Iterator<Item = &'static str>) -> Option<f32> {
    let s = it.next().expect("verified extent column");
    (!s.is_empty()).then(|| s.parse().expect("verified extent number"))
}

fn read_day(line: &'static str) -> Day {
    let mut v = line.split(',');
    let date = v.next().expect("verified date");
    let readings = std::array::from_fn(|_| Extent {
        extent_mkm2: parse_value(&mut v),
        missing_mkm2: parse_value(&mut v),
        median_mkm2: parse_value(&mut v),
        p10_mkm2: parse_value(&mut v),
        p90_mkm2: parse_value(&mut v),
        clim_n: v
            .next()
            .expect("verified count")
            .parse()
            .expect("verified count value"),
    });
    assert!(v.next().is_none());
    Day { date, readings }
}

pub(crate) fn series() -> &'static [Day] {
    static D: OnceLock<Vec<Day>> = OnceLock::new();
    D.get_or_init(|| series_csv().lines().skip(1).map(read_day).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_snapshot_extent_and_calendar_bins_match_sources() {
        let all = series();
        assert_eq!(all.len(), 731);
        let d = all.iter().find(|d| d.date == DATES[0]).unwrap();
        assert_eq!(d.readings[0].extent_mkm2, Some(13.407));
        assert_eq!(d.readings[1].extent_mkm2, Some(6.930));
        assert_eq!(d.readings[0].median_mkm2, Some(13.906));
        assert_eq!(d.readings[1].median_mkm2, Some(8.630));
        for p in d.readings {
            assert_eq!(p.missing_mkm2, Some(0.));
            assert!(p.p10_mkm2 < p.median_mkm2 && p.median_mkm2 < p.p90_mkm2);
            assert_eq!(p.clim_n, 27);
        }
        let leap = all.iter().find(|d| d.date == "2012-02-29").unwrap();
        assert!(leap.readings.iter().all(|p| p.clim_n <= 8));
    }
    #[test]
    fn september_maps_share_the_same_native_coordinates_and_exact_extent() {
        for i in 0..2 {
            let [a, b] = [&maps(1)[i], &maps(2)[i]];
            assert_eq!(
                (a.width, a.height, a.origin_m, a.epsg),
                (b.width, b.height, b.origin_m, b.epsg)
            );
            assert_ne!(a.cells, b.cells);
        }
        let samples: Vec<_> = DATES[1..]
            .iter()
            .map(|k| {
                series()
                    .iter()
                    .find(|r| r.date == *k)
                    .unwrap()
                    .readings
                    .map(|r| r.extent_mkm2)
            })
            .collect();
        assert_eq!(
            samples,
            vec![[Some(3.340), Some(19.343)], [Some(4.266), Some(16.920)]]
        );
    }
    #[test]
    fn exact_geotiff_grid_and_distinct_non_concentration_masks() {
        let [n, s] = maps(0);
        assert_eq!(
            (n.width, n.height, n.origin_m, n.epsg),
            (304, 448, (-3850000, 5850000), 3411)
        );
        assert_eq!(
            (s.width, s.height, s.origin_m, s.epsg),
            (316, 332, (-3950000, 4350000), 3412)
        );
        assert_eq!(n.cells.iter().filter(|&&v| v == 2510).count(), 44);
        assert_eq!(n.cell(304, 0), None);
        assert!(s.cells.contains(&1000) && s.cells.contains(&2540));
    }
}
