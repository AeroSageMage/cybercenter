//! Lossless subset of the Cassini UVIS 2008 day 111 solar ingress.
use std::sync::OnceLock;

const DATA_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/2008-111-ingress.cuv.zlib"));

fn data() -> &'static [u8] {
    static DATA: OnceLock<Vec<u8>> = OnceLock::new();
    DATA.get_or_init(|| crate::asset_codec::inflate_zlib(DATA_ZLIB))
}
const OFFSET: usize = 6;
const STRIDE: usize = 25;
pub(crate) const ROWS: usize = 1811;
pub(crate) const INNER_M: u32 = 83_839_116;
pub(crate) const OUTER_M: u32 = 206_102_455;
pub(crate) const REFERENCE_M: u32 = 119_457_992;
pub(crate) const DETECTABLE_TAU_MAX: i32 = 99_935;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Sample {
    pub(crate) observed_tdb_us: i64,
    pub(crate) radius_m: u32,
    pub(crate) projected_sun_m: u32,
    pub(crate) transparency_milli: i32,
    pub(crate) tau_e5: i32,
    pub(crate) flag: u8,
}

fn get<const N: usize>(row: &[u8], start: usize) -> [u8; N] {
    row[start..start + N]
        .try_into()
        .expect("pinned UVIS record")
}

fn read(index: usize) -> Sample {
    let start = OFFSET + index * STRIDE;
    let r = &data()[start..start + STRIDE];
    Sample {
        observed_tdb_us: i64::from_le_bytes(get(r, 0)),
        radius_m: u32::from_le_bytes(get(r, 8)),
        projected_sun_m: u32::from_le_bytes(get(r, 12)),
        transparency_milli: i32::from_le_bytes(get(r, 16)),
        tau_e5: i32::from_le_bytes(get(r, 20)),
        flag: r[24],
    }
}

pub(crate) fn archive() -> &'static [Sample; ROWS] {
    static STORE: OnceLock<[Sample; ROWS]> = OnceLock::new();
    STORE.get_or_init(|| std::array::from_fn(read))
}

pub(crate) fn nearest(radius_m: u32) -> Option<usize> {
    if !(INNER_M..=OUTER_M).contains(&radius_m) {
        return None;
    }
    let rows = archive();
    let i = rows.partition_point(|s| s.radius_m > radius_m);
    if i == 0 {
        return Some(0);
    }
    let before = rows[i - 1].radius_m.abs_diff(radius_m);
    let after = rows[i].radius_m.abs_diff(radius_m);
    Some(if after <= before { i } else { i - 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_complete_projection_and_time_order() {
        assert_eq!(&data()[..4], b"CUV1");
        assert_eq!(u16::from_le_bytes(get(data(), 4)) as usize, ROWS);
        assert_eq!(data().len(), OFFSET + STRIDE * ROWS);
        let a = archive();
        assert_eq!((a[0].radius_m, a[ROWS - 1].radius_m), (OUTER_M, INNER_M));
        assert!(
            a.windows(2)
                .all(|p| p[0].radius_m > p[1].radius_m
                    && p[0].observed_tdb_us < p[1].observed_tdb_us)
        );
        assert!(a.iter().all(|r| r.flag == 0));
        assert_eq!(a.iter().map(|r| r.projected_sun_m).min(), Some(260_363));
        assert_eq!(a.iter().map(|r| r.projected_sun_m).max(), Some(448_885));
    }

    #[test]
    fn reference_keeps_published_values_without_inventing_area_inside_coverage() {
        assert_eq!(nearest(OUTER_M), Some(0));
        assert_eq!(nearest(INNER_M), Some(ROWS - 1));
        assert!(nearest(INNER_M - 1).is_none() && nearest(OUTER_M + 1).is_none());
        let refrow = archive()[nearest(REFERENCE_M).unwrap()];
        assert_eq!(refrow.radius_m, REFERENCE_M);
        assert_eq!(
            (
                refrow.transparency_milli,
                refrow.tau_e5,
                refrow.projected_sun_m
            ),
            (669, 5143, 345_709)
        );
        let brow = archive()[nearest(109_896_540).unwrap()];
        assert_eq!(
            (brow.transparency_milli, brow.tau_e5),
            (0, DETECTABLE_TAU_MAX)
        );
        let midpoint =
            (refrow.radius_m + archive()[nearest(REFERENCE_M).unwrap() + 1].radius_m) / 2;
        assert!(
            archive()[nearest(midpoint).unwrap()]
                .radius_m
                .abs_diff(midpoint)
                < 40_000
        );
    }

    #[test]
    fn archive_keeps_noise_side_values_and_detectable_bound() {
        let a = archive();
        assert_eq!(
            a.iter().filter(|r| r.transparency_milli > 1000).count(),
            357
        );
        assert_eq!(a.iter().filter(|r| r.transparency_milli == 0).count(), 83);
        assert_eq!(a.iter().filter(|r| r.tau_e5 < 0).count(), 395);
        assert_eq!(
            a.iter().filter(|r| r.tau_e5 == DETECTABLE_TAU_MAX).count(),
            82
        );
    }
}
