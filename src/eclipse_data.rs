//! Fred Espenak / NASA GSFC solar eclipse central-path ephemeris tables
//! (`2027-08-02 Total`, `2027-02-06 Annular`, `2024-04-08 Total`).
use serde::Deserialize;
use sgp4::chrono::NaiveDate;
use std::sync::{Arc, OnceLock};

const RAW_JSON_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/paths.json.zlib"));

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub ut_secs: Option<f64>,
    pub center: (f64, f64),
    pub north: Option<(f64, f64)>,
    pub south: Option<(f64, f64)>,
    pub ratio: f64,
    pub solar_alt_deg: f64,
    pub solar_az_deg: Option<f64>,
    pub width_km: f64,
    pub duration_s: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Marker {
    pub ut_secs: f64,
    pub center: (f64, f64),
    pub solar_alt_deg: f64,
    pub solar_az_deg: f64,
    pub width_km: f64,
    pub duration_s: f64,
}

#[derive(Clone, Debug)]
pub struct Eclipse {
    pub code: String,
    pub date_iso: String,
    pub title: String,
    pub region: String,
    pub annular: bool,
    pub date_unix: i64,
    pub samples: Vec<Sample>,
    pub greatest_eclipse: Marker,
    pub greatest_duration: Marker,
}

impl Eclipse {
    pub fn timed_samples(&self) -> &[Sample] {
        if self.samples.len() >= 3 {
            &self.samples[1..self.samples.len() - 1]
        } else {
            &self.samples
        }
    }

    pub fn countdown_days(&self, demo: bool) -> i64 {
        let now_unix = if demo {
            // Deterministic reference date matching 2026-12-18 12:00 UTC in demo mode.
            NaiveDate::from_ymd_opt(2026, 12, 18)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        } else {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64)
        };
        (self.date_unix - now_unix) / 86_400
    }

    pub fn format_ut(secs: f64) -> String {
        let s = secs.round().max(0.0) as u32;
        let h = (s / 3600) % 24;
        let m = (s % 3600) / 60;
        let sec = s % 60;
        format!("{h:02}:{m:02}:{sec:02} UT")
    }

    pub fn format_dur(secs: f64) -> String {
        let total = secs.round().max(0.0) as u32;
        format!("{}m {:02}s", total / 60, total % 60)
    }
}

#[derive(Deserialize)]
struct RawArchive {
    #[serde(rename = "2027Aug02T")]
    aug27: RawEclipse,
    #[serde(rename = "2027Feb06A")]
    feb27: RawEclipse,
    #[serde(rename = "2024Apr08T")]
    apr24: RawEclipse,
}

#[derive(Deserialize)]
struct RawEclipse {
    samples: Vec<RawSample>,
    markers: RawMarkers,
}

#[derive(Deserialize)]
struct RawSample {
    ut_dsec: Option<u32>,
    north: Option<[i32; 2]>,
    south: Option<[i32; 2]>,
    center: [i32; 2],
    ratio_milli: u16,
    solar_alt_deg: u16,
    solar_az_deg: Option<u16>,
    width_dkm: u16,
    duration_dsec: u16,
}

#[derive(Deserialize)]
struct RawMarkers {
    #[serde(rename = "Greatest Eclipse")]
    ge: RawMarker,
    #[serde(rename = "Greatest Duration")]
    gd: RawMarker,
}

#[derive(Deserialize)]
struct RawMarker {
    ut_dsec: u32,
    center: [i32; 2],
    solar_alt_ddeg: u16,
    solar_az_ddeg: u16,
    width_dkm: u16,
    duration_dsec: u16,
}

fn deg_pair(p: [i32; 2]) -> (f64, f64) {
    (f64::from(p[0]) / 600.0, f64::from(p[1]) / 600.0)
}

fn convert_marker(m: RawMarker) -> Marker {
    Marker {
        ut_secs: f64::from(m.ut_dsec) * 0.1,
        center: deg_pair(m.center),
        solar_alt_deg: f64::from(m.solar_alt_ddeg) * 0.1,
        solar_az_deg: f64::from(m.solar_az_ddeg) * 0.1,
        width_km: f64::from(m.width_dkm) * 0.1,
        duration_s: f64::from(m.duration_dsec) * 0.1,
    }
}

fn convert_eclipse(
    raw: RawEclipse,
    code: &str,
    date_iso: &str,
    title: &str,
    region: &str,
    annular: bool,
    ymd: (i32, u32, u32),
) -> Eclipse {
    let samples = raw
        .samples
        .into_iter()
        .map(|s| Sample {
            ut_secs: s.ut_dsec.map(|v| f64::from(v) * 0.1),
            center: deg_pair(s.center),
            north: s.north.map(deg_pair),
            south: s.south.map(deg_pair),
            ratio: f64::from(s.ratio_milli) * 0.001,
            solar_alt_deg: f64::from(s.solar_alt_deg),
            solar_az_deg: s.solar_az_deg.map(f64::from),
            width_km: f64::from(s.width_dkm) * 0.1,
            duration_s: f64::from(s.duration_dsec) * 0.1,
        })
        .collect();
    let date_unix = NaiveDate::from_ymd_opt(ymd.0, ymd.1, ymd.2)
        .unwrap()
        .and_hms_opt(12, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    Eclipse {
        code: code.into(),
        date_iso: date_iso.into(),
        title: title.into(),
        region: region.into(),
        annular,
        date_unix,
        samples,
        greatest_eclipse: convert_marker(raw.markers.ge),
        greatest_duration: convert_marker(raw.markers.gd),
    }
}

fn load_eclipses() -> Arc<Vec<Eclipse>> {
    let raw_json = crate::asset_codec::inflate_zlib_str(RAW_JSON_ZLIB);
    let arch: RawArchive = serde_json::from_str(&raw_json).expect("valid NASA eclipse JSON");
    Arc::new(vec![
        convert_eclipse(
            arch.aug27,
            "2027Aug02T",
            "2027-08-02",
            "2027 AUG 02 TOTAL",
            "SPAIN -> EGYPT -> ARABIA",
            false,
            (2027, 8, 2),
        ),
        convert_eclipse(
            arch.feb27,
            "2027Feb06A",
            "2027-02-06",
            "2027 FEB 06 ANNULAR",
            "CHILE -> S.ATL -> W.AFRICA",
            true,
            (2027, 2, 6),
        ),
        convert_eclipse(
            arch.apr24,
            "2024Apr08T",
            "2024-04-08",
            "2024 APR 08 TOTAL",
            "MEXICO -> USA -> CANADA",
            false,
            (2024, 4, 8),
        ),
    ])
}

pub fn catalog() -> Arc<Vec<Eclipse>> {
    static CAT: OnceLock<Arc<Vec<Eclipse>>> = OnceLock::new();
    Arc::clone(CAT.get_or_init(load_eclipses))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nasa_eclipse_catalog_decodes_all_three_paths() {
        let list = catalog();
        assert_eq!(list.len(), 3);
        let aug = &list[0];
        assert!(!aug.annular);
        assert!(aug.greatest_eclipse.duration_s > 380.0);
        assert!(aug.countdown_days(true) > 200);
        let feb = &list[1];
        assert!(feb.annular);
        assert!(feb.timed_samples()[0].ratio < 1.0);
    }
}
