//! NASA/JPL SBDB Close-Approach Data (CAD) API provider with TDB dates, 3-sigma
//! uncertainty bounds, optional radar/IR diameters, absolute H magnitude, and Apophis 2029 reference.
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock};

const API: &str = "https://ssd-api.jpl.nasa.gov/cad.api";
const UPCOMING: &str =
    "body=Earth&date-max=%2B21&dist-max=0.05&sort=date&limit=120&diameter=true&fullname=true";
const ARCHIVE: &str = include_str!("fixtures/close_approaches/approaches.json");
const APOPHIS: &str = include_str!("fixtures/close_approaches/apophis.json");

pub const AU_KM: f64 = 149_597_870.7;
pub const LD_KM: f64 = 384_400.0;

pub(crate) fn to_ld(au: f64) -> f64 {
    au * AU_KM / LD_KM
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Approach {
    pub designation: String,
    pub fullname: String,
    pub orbit: String,
    pub jd_tdb: f64,
    pub calendar_tdb: String,
    pub nominal_au: f64,
    pub min_au: f64,
    pub max_au: f64,
    pub relative_km_s: f64,
    pub time_sigma: String,
    #[serde(default)]
    pub h_mag: Option<f64>,
    pub diameter_km: Option<f64>,
    pub diameter_sigma_km: Option<f64>,
}

impl Approach {
    pub fn ld(&self) -> f64 {
        to_ld(self.nominal_au)
    }

    pub fn min_ld(&self) -> f64 {
        to_ld(self.min_au)
    }

    pub fn max_ld(&self) -> f64 {
        to_ld(self.max_au)
    }

    /// Standard NASA CNEOS nominal-albedo (`p_v = 0.14`) diameter estimate in meters
    /// when direct diameter is unreported (`None`), used solely for comparative scatter placement.
    pub fn estimated_diameter_m(&self) -> Option<(f64, bool)> {
        if let Some(km) = self.diameter_km {
            return Some((km * 1000.0, true));
        }
        let h = self.h_mag?;
        let km = 1329.0 / 0.14_f64.sqrt() * 10.0_f64.powf(-0.2 * h);
        (km.is_finite() && km > 0.0).then_some((km * 1000.0, false))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    pub approaches: Vec<Approach>,
    pub total: usize,
}

#[derive(Deserialize)]
struct Signature {
    source: String,
    version: String,
}

#[derive(Deserialize)]
struct Envelope {
    signature: Signature,
    count: serde_json::Value,
    total: Option<serde_json::Value>,
    #[serde(default)]
    fields: Vec<String>,
    #[serde(default)]
    data: Vec<Vec<serde_json::Value>>,
}

type Error = super::FeedError;

fn bad() -> Error {
    Error::new("Invalid JPL close-approach response")
}

fn number(v: &serde_json::Value, lo: f64, hi: f64) -> Option<f64> {
    let n = v.as_f64().or_else(|| v.as_str()?.parse().ok())?;
    (n.is_finite() && (lo..=hi).contains(&n)).then_some(n)
}

fn count(v: &serde_json::Value) -> Option<usize> {
    v.as_u64()
        .and_then(|n| n.try_into().ok())
        .or_else(|| v.as_str()?.parse().ok())
}

fn label(v: &serde_json::Value, max: usize) -> Option<String> {
    let s = v.as_str()?.trim();
    (!s.is_empty() && s.len() <= max && !s.chars().any(char::is_control)).then(|| s.to_owned())
}

fn resolve_columns(fields: &[String]) -> Result<([usize; 12], Option<usize>), Error> {
    const REQUIRED: [&str; 12] = [
        "des",
        "fullname",
        "orbit_id",
        "jd",
        "cd",
        "dist",
        "dist_min",
        "dist_max",
        "v_rel",
        "t_sigma_f",
        "diameter",
        "diameter_sigma",
    ];
    let mut cols = [0usize; 12];
    for (i, key) in REQUIRED.into_iter().enumerate() {
        let mut iter = fields.iter().enumerate().filter(|(_, f)| f.as_str() == key);
        cols[i] = iter.next().ok_or_else(bad)?.0;
        if iter.next().is_some() {
            return Err(bad());
        }
    }
    let h_col = fields.iter().position(|f| f == "h");
    Ok((cols, h_col))
}

fn parse_dist_bounds(v: [&serde_json::Value; 12]) -> Result<(f64, f64, f64), Error> {
    let nominal = number(v[5], 0.0, 100.0).ok_or_else(bad)?;
    let min = number(v[6], 0.0, nominal).ok_or_else(bad)?;
    let max = number(v[7], nominal, 100.0).ok_or_else(bad)?;
    Ok((nominal, min, max))
}

fn parse_identity(v: [&serde_json::Value; 12]) -> Result<(String, String, String, String), Error> {
    Ok((
        label(v[0], 48).ok_or_else(bad)?,
        label(v[1], 86).ok_or_else(bad)?,
        label(v[2], 32).ok_or_else(bad)?,
        label(v[9], 32).ok_or_else(bad)?,
    ))
}

fn parse_row(
    row: &[serde_json::Value],
    cols: [usize; 12],
    h_col: Option<usize>,
    expected_len: usize,
) -> Result<Approach, Error> {
    if row.len() != expected_len {
        return Err(bad());
    }
    let v = cols.map(|i| &row[i]);
    let (nominal_au, min_au, max_au) = parse_dist_bounds(v)?;
    let (designation, fullname, orbit, time_sigma) = parse_identity(v)?;
    let calendar_tdb = label(v[4], 32).ok_or_else(bad)?;
    sgp4::chrono::NaiveDateTime::parse_from_str(&calendar_tdb, "%Y-%b-%d %H:%M")
        .map_err(|_| bad())?;
    let diameter_km = opt_number(v[10], 1e-9, 100_000.0)?;
    let diameter_sigma_km = opt_number(v[11], 0.0, 100_000.0)?;
    let h_mag = h_col.and_then(|i| number(&row[i], -5.0, 40.0));
    Ok(Approach {
        designation,
        fullname,
        orbit,
        jd_tdb: number(v[3], 2_000_000.0, 4_000_000.0).ok_or_else(bad)?,
        calendar_tdb,
        nominal_au,
        min_au,
        max_au,
        relative_km_s: number(v[8], 0.0, 1000.0).ok_or_else(bad)?,
        time_sigma,
        h_mag,
        diameter_km,
        diameter_sigma_km,
    })
}

fn opt_number(v: &serde_json::Value, lo: f64, hi: f64) -> Result<Option<f64>, Error> {
    if v.is_null() {
        Ok(None)
    } else {
        number(v, lo, hi).map(Some).ok_or_else(bad)
    }
}

fn validate_envelope(e: &Envelope) -> Result<(usize, usize), Error> {
    if e.signature.version != "1.5" || e.signature.source != "NASA/JPL SBDB Close Approach Data API"
    {
        return Err(bad());
    }
    let n = count(&e.count).ok_or_else(bad)?;
    let total = e.total.as_ref().map_or(Some(n), count).ok_or_else(bad)?;
    if n != e.data.len() || n > 120 || total < n {
        return Err(bad());
    }
    Ok((n, total))
}

pub(super) fn parse(body: &str) -> Result<Catalog, Error> {
    let e: Envelope = serde_json::from_str(body).map_err(|_| bad())?;
    let (n, total) = validate_envelope(&e)?;
    if n == 0 {
        return Ok(Catalog {
            approaches: Vec::new(),
            total,
        });
    }
    let (cols, h_col) = resolve_columns(&e.fields)?;
    let mut approaches = Vec::with_capacity(n);
    for row in &e.data {
        approaches.push(parse_row(row, cols, h_col, e.fields.len())?);
    }
    approaches.sort_by(|a, b| a.jd_tdb.total_cmp(&b.jd_tdb));
    Ok(Catalog { approaches, total })
}

pub(super) fn fetch_catalog(agent: &ureq::Agent) -> Result<(Catalog, Option<u64>), Error> {
    let (json, _, retry_after) = super::get(agent, &format!("{API}?{UPCOMING}"), 256 * 1024)?;
    Ok((parse(&json)?, retry_after))
}

pub(crate) fn reference() -> &'static Approach {
    static REF: OnceLock<Approach> = OnceLock::new();
    REF.get_or_init(|| {
        parse(APOPHIS)
            .expect("checked JPL Apophis fixture")
            .approaches
            .remove(0)
    })
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<super::Acquired, Error> {
    let (catalog, retry_after) = fetch_catalog(agent)?;
    let mut snap = super::snapshot("flyby", "NASA / JPL SBDB CAD", super::now());
    snap.lines.push(format!(
        "{} EARTH CLOSE APPROACHES (21D)",
        catalog.approaches.len()
    ));
    snap.flyby = Some(Arc::new(catalog));
    Ok(super::acquired(snap).respecting_retry_after(retry_after))
}

pub(crate) fn demo(snap: &mut crate::model::Snapshot) {
    static DATA: OnceLock<Arc<Catalog>> = OnceLock::new();
    let cat = DATA
        .get_or_init(|| Arc::new(parse(ARCHIVE).expect("checked JPL CAD fixture")))
        .clone();
    snap.lines.push(format!(
        "{} ARCHIVED JPL CLOSE APPROACHES",
        cat.approaches.len()
    ));
    snap.flyby = Some(cat);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_jpl_cad_and_apophis_reference() {
        let mut snap = crate::model::Snapshot::default();
        demo(&mut snap);
        let c = snap.flyby.as_deref().unwrap();
        assert_eq!(c.approaches.len(), 25);
        assert!(c.approaches.iter().any(|q| q.diameter_km.is_none()));
        assert!(c.approaches.iter().any(|q| q.h_mag.is_some()));
        assert!(
            c.approaches
                .iter()
                .all(|q| q.min_au <= q.nominal_au && q.nominal_au <= q.max_au)
        );
        let ap = reference();
        assert_eq!(ap.designation, "99942");
        assert!(ap.ld() < 0.11 && ap.ld() > 0.09);
    }

    #[test]
    fn rejects_unknown_schema_and_accepts_zero_count() {
        assert!(parse(&ARCHIVE.replace("\"1.5\"", "\"2.0\"")).is_err());
        assert!(
            parse(
                r#"{"signature":{"source":"NASA/JPL SBDB Close Approach Data API","version":"1.5"},"count":0}"#
            )
            .unwrap()
            .approaches
            .is_empty()
        );
    }
}
