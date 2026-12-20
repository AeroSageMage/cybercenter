//! USNO / IERS Bulletin A fixed-width Earth orientation records (`finals2000A.daily`).
//! Reference: https://maia.usno.navy.mil/ser7/readme.finals2000A
use std::sync::{Arc, OnceLock};

const URL: &str = "https://maia.usno.navy.mil/ser7/finals2000A.daily";
const DEMO_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/finals2000A.daily.zlib"));

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Status {
    Iers,
    Prediction,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PolarMotion {
    pub x_arcsec: f64,
    pub y_arcsec: f64,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RotationOffset {
    pub ut1_utc_seconds: f64,
    pub status: Status,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Day {
    pub mjd: u32,
    pub polar: Option<PolarMotion>,
    pub rotation: Option<RotationOffset>,
    pub lod_millis: Option<f64>,
}

impl Day {
    pub fn unix_midnight(&self) -> Option<u64> {
        u64::from(self.mjd.checked_sub(40_587)?).checked_mul(86_400)
    }
}

fn status(c: Option<&u8>) -> Option<Status> {
    match c? {
        b'I' => Some(Status::Iers),
        b'P' => Some(Status::Prediction),
        _ => None,
    }
}

fn fixed_f64(line: &str, start: usize, end: usize, bound: f64) -> Option<f64> {
    line.get(start..end)?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() <= bound)
}

fn row(line: &str) -> Option<Day> {
    if !line.is_ascii() {
        return None;
    }
    let mjd: f64 = line.get(7..15)?.trim().parse().ok()?;
    if !(41_000.0..=90_000.0).contains(&mjd) || mjd.fract() != 0.0 {
        return None;
    }
    let polar = status(line.as_bytes().get(16)).and_then(|st| {
        Some(PolarMotion {
            x_arcsec: fixed_f64(line, 18, 27, 5.0)?,
            y_arcsec: fixed_f64(line, 37, 46, 5.0)?,
            status: st,
        })
    });
    let rotation = status(line.as_bytes().get(57)).and_then(|st| {
        Some(RotationOffset {
            ut1_utc_seconds: fixed_f64(line, 58, 68, 2.0)?,
            status: st,
        })
    });
    Some(Day {
        mjd: mjd as u32,
        polar,
        rotation,
        lod_millis: fixed_f64(line, 79, 86, 100.0),
    })
}

pub(super) fn parse(raw: &str) -> Result<Vec<Day>, super::FeedError> {
    let mut out = Vec::with_capacity(200);
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let sample =
            row(line).ok_or_else(|| super::FeedError::new("Invalid IERS fixed-width record"))?;
        if out.len() >= 512 || out.last().is_some_and(|v: &Day| v.mjd >= sample.mjd) {
            return Err(super::FeedError::new("Oversized or unordered IERS records"));
        }
        if sample.polar.is_some() || sample.rotation.is_some() || sample.lod_millis.is_some() {
            out.push(sample);
        }
    }
    if !out
        .iter()
        .any(|d| d.rotation.is_some_and(|r| r.status == Status::Iers))
    {
        return Err(super::FeedError::new(
            "USNO returned no measured IERS rotation records",
        ));
    }
    Ok(out)
}

pub(super) fn fetch_rows(agent: &ureq::Agent) -> Result<Vec<Day>, super::FeedError> {
    let (raw, ..) = super::get(agent, URL, 128 * 1024)?;
    parse(&raw)
}

pub(crate) fn demo_snapshot(snap: &mut crate::model::Snapshot) {
    static DATA: OnceLock<Arc<[Day]>> = OnceLock::new();
    let days = DATA
        .get_or_init(|| {
            let demo = crate::asset_codec::inflate_zlib_str(DEMO_ZLIB);
            parse(&demo)
                .expect("bundled USNO Bulletin A fixture")
                .into()
        })
        .clone();
    snap.lines
        .push(format!("USNO / IERS BULLETIN A ({} DAYS)", days.len()));
    snap.earth_rotation = Some(days);
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<super::Acquired, super::FeedError> {
    let days = fetch_rows(agent)?;
    let stamp = days
        .iter()
        .rev()
        .find(|d| d.rotation.is_some_and(|r| r.status == Status::Iers))
        .and_then(Day::unix_midnight)
        .unwrap_or(0);
    let mut snap = super::snapshot("earth_rotation", "USNO / IERS BULLETIN A", stamp);
    snap.lines
        .push(format!("USNO / IERS BULLETIN A ({} DAYS)", days.len()));
    snap.earth_rotation = Some(days.into());
    Ok(super::acquired(snap))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_iers_vs_prediction_flags_and_missing_lod() {
        let demo = crate::asset_codec::inflate_zlib_str(DEMO_ZLIB);
        let data = parse(&demo).unwrap();
        let first = &data[0];
        assert_eq!(first.mjd, 61302);
        assert_eq!(first.polar.unwrap().status, Status::Iers);
        assert!((first.polar.unwrap().x_arcsec - 0.187653).abs() < 1e-6);
        assert!((first.rotation.unwrap().ut1_utc_seconds + 0.0094531).abs() < 1e-7);
        assert_eq!(first.lod_millis, Some(0.5155));
        assert!(
            data.iter()
                .any(|d| d.rotation.is_some_and(|r| r.status == Status::Prediction))
        );
        assert!(data.iter().any(|d| d.lod_millis.is_none()));
        assert_eq!(first.unix_midnight(), Some((61302 - 40587) * 86_400));
        assert!(parse("<html>not a bulletin</html>").is_err());
    }
}
