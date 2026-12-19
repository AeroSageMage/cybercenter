//! NASA PDS Apollo heat-flow probe 1 temperatures, aggregated by UTC date.
use std::sync::OnceLock;

const SOURCE: &str = include_str!("providers/fixtures/apollo_hfe/daily-probe-1-1973.csv");
pub(crate) const DAYS: usize = 60;
pub(crate) const DEPTH_CM: [[u16; 4]; 2] = [[35, 84, 91, 139], [130, 177, 185, 233]];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Day {
    pub(crate) date: &'static str,
    pub(crate) kelvin: [[f64; 4]; 2],
    pub(crate) accepted: [[u8; 2]; 2],
    pub(crate) excluded: [[u8; 2]; 2],
}

fn value<T: std::str::FromStr>(it: &mut impl Iterator<Item = &'static str>) -> T {
    it.next()
        .and_then(|s| s.parse().ok())
        .expect("pinned Apollo fixture cell")
}

fn read(line: &'static str) -> Day {
    let mut columns = line.split(',');
    let date = columns.next().expect("pinned date");
    let mut day = Day {
        date,
        kelvin: [[0.; 4]; 2],
        accepted: [[0; 2]; 2],
        excluded: [[0; 2]; 2],
    };
    for site in 0..2 {
        for b in 0..2 {
            day.kelvin[site][b * 2] = value(&mut columns);
            day.kelvin[site][b * 2 + 1] = value(&mut columns);
            day.accepted[site][b] = value(&mut columns);
            day.excluded[site][b] = value(&mut columns);
        }
    }
    assert!(columns.next().is_none(), "unexpected Apollo columns");
    day
}

pub(crate) fn daily() -> &'static [Day; DAYS] {
    static STORE: OnceLock<[Day; DAYS]> = OnceLock::new();
    STORE.get_or_init(|| {
        let mut rows = SOURCE.lines().skip(1);
        let days = std::array::from_fn(|_| read(rows.next().expect("pinned Apollo day")));
        assert!(rows.next().is_none(), "unexpected additional Apollo day");
        days
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sgp4::chrono::{Days, NaiveDate};

    #[test]
    fn keeps_all_sixty_utc_dates_and_actual_depths() {
        let rows = daily();
        let start = NaiveDate::from_ymd_opt(1973, 4, 1).unwrap();
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(
                row.date,
                start
                    .checked_add_days(Days::new(i as u64))
                    .unwrap()
                    .to_string()
            );
            assert!(
                row.kelvin
                    .iter()
                    .flatten()
                    .all(|&v| (245. ..260.).contains(&v))
            );
            assert!(row.accepted.iter().flatten().all(|&n| n >= 21));
        }
        assert_eq!(DEPTH_CM, [[35, 84, 91, 139], [130, 177, 185, 233]]);
        assert_eq!(rows[59].date, "1973-05-30");
        assert_eq!(
            rows[0].kelvin,
            [
                [251.96199, 252.73448, 252.79148, 253.22848],
                [255.08147, 255.79797, 255.97249, 256.50699]
            ]
        );
    }

    #[test]
    fn flags_and_counts_stay_tied_to_their_bridge_and_day() {
        let mut counts = [[0usize; 2]; 2];
        let mut flags = Vec::new();
        for row in daily() {
            for (site, bridge) in counts.iter_mut().enumerate() {
                for (b, n) in bridge.iter_mut().enumerate() {
                    *n += usize::from(row.accepted[site][b]);
                    let drop = row.excluded[site][b];
                    if drop != 0 {
                        flags.push((row.date, site, b, drop));
                    }
                }
            }
        }
        assert_eq!(counts, [[1638, 1646], [1584, 1583]]);
        assert_eq!(
            flags,
            vec![
                ("1973-04-12", 0, 0, 1),
                ("1973-04-28", 0, 0, 2),
                ("1973-05-12", 0, 0, 2),
                ("1973-05-27", 0, 0, 3)
            ]
        );
    }
}
