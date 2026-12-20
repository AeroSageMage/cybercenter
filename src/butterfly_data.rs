//! Facts-only replay of NASA Marshall's published Carrington rotation table.
use std::sync::OnceLock;

const SOURCE_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/solar-butterfly.cbf.zlib"));

fn source() -> &'static [u8] {
    static SOURCE: OnceLock<Vec<u8>> = OnceLock::new();
    SOURCE.get_or_init(|| crate::asset_codec::inflate_zlib(SOURCE_ZLIB))
}
pub(crate) const FIRST: u16 = 275;
pub(crate) const LAST: u16 = 2181;
pub(crate) const BINS: usize = 50;
pub(crate) const ROWS: usize = (LAST - FIRST + 1) as usize;
pub(crate) const MAX_AREA: u16 = 2580;
const HEADER: usize = 10;

pub(crate) fn areas(rotation: u16) -> Option<[u16; BINS]> {
    let index = usize::from(rotation.checked_sub(FIRST)?);
    let start = HEADER + index * BINS * 2;
    let row = source().get(start..start + BINS * 2)?;
    Some(std::array::from_fn(|bin| {
        u16::from_le_bytes([row[bin * 2], row[bin * 2 + 1]])
    }))
}

pub(crate) fn area_at(rotation: u16, bin: usize) -> Option<u16> {
    let index = usize::from(rotation.checked_sub(FIRST)?);
    if index >= ROWS || bin >= BINS {
        return None;
    }
    let raw = source();
    let i = HEADER + 2 * (index * BINS + bin);
    Some(u16::from_le_bytes([raw[i], raw[i + 1]]))
}

pub(crate) fn sine_edge(i: usize) -> f32 {
    -1. + 2. * i.min(BINS) as f32 / BINS as f32
}

pub(crate) fn latitude_bounds(bin: usize) -> Option<(f32, f32)> {
    if bin >= BINS {
        return None;
    }
    Some((
        sine_edge(bin).asin().to_degrees(),
        sine_edge(bin + 1).asin().to_degrees(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_header_and_all_rows_round_trip() {
        assert_eq!(&source()[..4], b"CBF1");
        assert_eq!(u16::from_le_bytes([source()[4], source()[5]]), FIRST);
        assert_eq!(
            usize::from(u16::from_le_bytes([source()[6], source()[7]])),
            ROWS
        );
        assert_eq!(
            usize::from(u16::from_le_bytes([source()[8], source()[9]])),
            BINS
        );
        assert_eq!(source().len(), HEADER + ROWS * BINS * 2);
        let mut observed_max = 0;
        let mut zero_rows = 0;
        for rotation in FIRST..=LAST {
            let row = areas(rotation).unwrap();
            zero_rows += usize::from(row.iter().all(|&cell| cell == 0));
            for (bin, cell) in row.into_iter().enumerate() {
                assert_eq!(area_at(rotation, bin), Some(cell));
                observed_max = observed_max.max(cell);
            }
        }
        assert_eq!(observed_max, MAX_AREA);
        assert_eq!(zero_rows, 24);
    }

    #[test]
    fn archive_zero_is_not_an_unavailable_record() {
        let historical = areas(1400).unwrap();
        assert_eq!(historical.iter().map(|&a| u32::from(a)).sum::<u32>(), 2670);
        assert_eq!(area_at(1400, 18), Some(407));
        assert_eq!(area_at(2086, 18), Some(0));
        assert_eq!(area_at(LAST + 1, 18), None);
        assert_eq!(area_at(FIRST - 1, 18), None);
        assert_eq!(area_at(1400, BINS), None);
        assert!(areas(LAST + 1).is_none());
    }

    #[test]
    fn bins_are_equal_in_sine_latitude_and_order_south_to_north() {
        assert_eq!(latitude_bounds(0).unwrap().0, -90.);
        assert_eq!(latitude_bounds(BINS - 1).unwrap().1, 90.);
        let (lo, hi) = latitude_bounds(18).unwrap();
        assert!(lo < hi && hi < 0.);
        assert_eq!(latitude_bounds(24).unwrap().1, 0.);
        assert_eq!(latitude_bounds(25).unwrap().0, 0.);
        for i in 0..BINS {
            assert!((sine_edge(i + 1) - sine_edge(i) - 0.04).abs() < 1e-6);
        }
        assert!(latitude_bounds(BINS).is_none());
    }
}
