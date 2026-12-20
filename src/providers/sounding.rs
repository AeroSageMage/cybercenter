//! Global upper-air radiosonde soundings via Iowa Environmental Mesonet RAOB (`00Z`/`12Z` live JSON)
//! paired with authentic NOAA IGRA 2.2 Quillayute WA June 2021 Pacific NW Heat Dome flights.
use serde::{Deserialize, Serialize};
use sgp4::chrono::{DateTime, Duration, Timelike, Utc};
use std::sync::{Arc, OnceLock};

const RAOB_URL: &str = "https://mesonet.agron.iastate.edu/json/raob.py";
const LIMIT: usize = 512 * 1024;
const BEFORE_IGRA_ZLIB: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/2021-06-24T12.igra.zlib"));
const HEAT_IGRA_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/2021-06-28T12.igra.zlib"));

pub const STATIONS: [(&str, &str, f64, f64); 4] = [
    ("KUIL", "QUILLAYUTE WA", 47.95, -124.55),
    ("KOAK", "OAKLAND CA", 37.73, -122.22),
    ("KDNR", "DENVER CO", 39.77, -104.87),
    ("KOKX", "UPTON NY", 40.87, -72.87),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub pres_hpa: f64,
    pub height_m: Option<f64>,
    pub temp_c: Option<f64>,
    pub dew_c: Option<f64>,
    pub wind_dir_deg: Option<f64>,
    pub wind_ms: Option<f64>,
    pub qc_removed: bool,
}

impl Level {
    /// Meteorological wind vector `(u east, v north)` in `m/s`.
    pub fn wind_uv(&self) -> Option<(f64, f64)> {
        let spd = self.wind_ms?;
        if spd <= 0.0 {
            return Some((0.0, 0.0));
        }
        let rad = self.wind_dir_deg?.to_radians();
        let (s, c) = rad.sin_cos();
        Some((-spd * s, -spd * c))
    }

    /// Potential temperature theta (K) via Poisson's equation.
    pub fn theta_k(&self) -> Option<f64> {
        let t = self.temp_c? + 273.15;
        Some(t * (1000.0 / self.pres_hpa.max(1.0)).powf(0.286))
    }

    /// Approximate relative humidity (%) via Magnus formula.
    pub fn rh_pct(&self) -> Option<f64> {
        let (t, td) = (self.temp_c?, self.dew_c?);
        let es = (17.625 * t / (243.04 + t)).exp();
        let e = (17.625 * td / (243.04 + td)).exp();
        Some((100.0 * e / es).clamp(0.0, 100.0))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sounding {
    pub station: String,
    pub name: String,
    pub valid_utc: String,
    pub live: bool,
    pub levels: Vec<Level>,
    pub compare_label: Option<String>,
    pub compare_levels: Vec<Level>,
}

impl Sounding {
    pub fn temp_at_hpa(&self, target: f64) -> Option<f64> {
        self.levels
            .iter()
            .filter(|l| l.temp_c.is_some())
            .min_by(|a, b| {
                (a.pres_hpa - target)
                    .abs()
                    .total_cmp(&(b.pres_hpa - target).abs())
            })
            .filter(|l| (l.pres_hpa - target).abs() <= 20.0)
            .and_then(|l| l.temp_c)
    }

    pub fn freezing_level_m(&self) -> Option<f64> {
        for pair in self.levels.windows(2) {
            let (Some(t0), Some(t1)) = (pair[0].temp_c, pair[1].temp_c) else {
                continue;
            };
            if t0 >= 0.0 && t1 <= 0.0 {
                let (Some(h0), Some(h1)) = (pair[0].height_m, pair[1].height_m) else {
                    continue;
                };
                let frac = if (t0 - t1).abs() < 1e-6 {
                    0.0
                } else {
                    t0 / (t0 - t1)
                };
                return Some(h0 + frac * (h1 - h0));
            }
        }
        None
    }

    pub fn tropopause(&self) -> Option<(f64, f64, f64)> {
        self.levels
            .iter()
            .filter(|l| (70.0..=350.0).contains(&l.pres_hpa) && l.temp_c.is_some())
            .min_by(|a, b| a.temp_c.unwrap().total_cmp(&b.temp_c.unwrap()))
            .map(|l| (l.pres_hpa, l.height_m.unwrap_or(0.0), l.temp_c.unwrap()))
    }

    pub fn jet_max(&self) -> Option<(f64, f64, f64)> {
        let tropo = self
            .levels
            .iter()
            .filter(|l| (100.0..=500.0).contains(&l.pres_hpa) && l.wind_ms.is_some())
            .max_by(|a, b| a.wind_ms.unwrap().total_cmp(&b.wind_ms.unwrap()));
        let best = tropo.or_else(|| {
            self.levels
                .iter()
                .filter(|l| l.wind_ms.is_some())
                .max_by(|a, b| a.wind_ms.unwrap().total_cmp(&b.wind_ms.unwrap()))
        });
        best.map(|l| {
            (
                l.pres_hpa,
                l.wind_ms.unwrap(),
                l.wind_dir_deg.unwrap_or(0.0),
            )
        })
    }

    pub fn shear_0_6km_ms(&self) -> Option<f64> {
        let low = self.levels.iter().find(|l| l.wind_uv().is_some())?;
        let mid = self
            .levels
            .iter()
            .filter(|l| l.wind_uv().is_some() && l.height_m.is_some())
            .min_by(|a, b| {
                (a.height_m.unwrap() - 6000.0)
                    .abs()
                    .total_cmp(&(b.height_m.unwrap() - 6000.0).abs())
            })?;
        let (u0, v0) = low.wind_uv()?;
        let (u1, v1) = mid.wind_uv()?;
        Some((u1 - u0).hypot(v1 - v0))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    pub live: bool,
    pub soundings: Vec<Sounding>,
}

fn bad() -> super::FeedError {
    super::FeedError::new("Invalid atmospheric radiosonde sounding")
}

#[derive(Deserialize)]
struct RaobEnvelope {
    profiles: Vec<RaobProfile>,
}

#[derive(Deserialize)]
struct RaobProfile {
    station: String,
    valid: String,
    profile: Vec<RaobRow>,
}

#[derive(Deserialize)]
struct RaobRow {
    pres: Option<f64>,
    hght: Option<f64>,
    tmpc: Option<f64>,
    dwpc: Option<f64>,
    drct: Option<f64>,
    sknt: Option<f64>,
}

pub(super) fn parse_raob(body: &str, name: &str) -> Result<Sounding, super::FeedError> {
    let doc: RaobEnvelope = serde_json::from_str(body).map_err(|_| bad())?;
    let prof = doc.profiles.into_iter().next().ok_or_else(bad)?;
    let mut levels: Vec<Level> = prof
        .profile
        .into_iter()
        .filter_map(|r| {
            let p = r.pres?;
            if !(5.0..=1100.0).contains(&p) {
                return None;
            }
            Some(Level {
                pres_hpa: p,
                height_m: r.hght.filter(|h| (-500.0..=45_000.0).contains(h)),
                temp_c: r.tmpc.filter(|t| (-110.0..=65.0).contains(t)),
                dew_c: r.dwpc.filter(|d| (-130.0..=45.0).contains(d)),
                wind_dir_deg: r.drct.filter(|d| (0.0..=360.0).contains(d)),
                wind_ms: r
                    .sknt
                    .filter(|s| (0.0..=350.0).contains(s))
                    .map(|k| k * 0.514_444),
                qc_removed: false,
            })
        })
        .collect();
    if levels.len() < 8 {
        return Err(bad());
    }
    levels.sort_by(|a, b| b.pres_hpa.total_cmp(&a.pres_hpa));
    Ok(Sounding {
        station: prof.station,
        name: name.into(),
        valid_utc: prof.valid,
        live: true,
        levels,
        compare_label: None,
        compare_levels: Vec::new(),
    })
}

fn candidate_synoptic_times(now: DateTime<Utc>) -> [String; 3] {
    let hr = if now.hour() >= 12 { 12 } else { 0 };
    let base = now
        .date_naive()
        .and_hms_opt(hr, 0, 0)
        .expect("valid synoptic hour")
        .and_utc();
    [
        base.format("%Y%m%d%H%M").to_string(),
        (base - Duration::hours(12))
            .format("%Y%m%d%H%M")
            .to_string(),
        (base - Duration::hours(24))
            .format("%Y%m%d%H%M")
            .to_string(),
    ]
}

fn fetch_station(
    agent: &ureq::Agent,
    code: &str,
    name: &str,
    times: &[String; 3],
) -> Result<Sounding, super::FeedError> {
    let mut last_err = bad();
    for ts in times {
        let url = format!("{RAOB_URL}?station={code}&ts={ts}");
        match super::get(agent, &url, LIMIT).and_then(|(b, ..)| parse_raob(&b, name)) {
            Ok(s) => return Ok(s),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Arc<Catalog>, super::FeedError> {
    let now = DateTime::from_timestamp(super::now() as i64, 0).ok_or_else(bad)?;
    let times = candidate_synoptic_times(now);
    let mut soundings = Vec::new();
    let mut last_err = None;
    for &(code, name, _, _) in &STATIONS {
        match fetch_station(agent, code, name, &times) {
            Ok(s) => soundings.push(s),
            Err(e) => last_err = Some(e),
        }
    }
    if soundings.is_empty() {
        return Err(last_err.unwrap_or_else(bad));
    }
    Ok(Arc::new(Catalog {
        live: true,
        soundings,
    }))
}

fn igra_item(line: &str, a: usize, b: usize) -> Option<i32> {
    line.get(a..b)?.trim().parse().ok()
}

fn igra_opt(v: i32) -> Option<i32> {
    if v == -8888 || v == -9999 {
        None
    } else {
        Some(v)
    }
}

fn parse_igra_line(line: &str) -> Option<Level> {
    let p = igra_opt(igra_item(line, 9, 15)?)?;
    if !(500..=110_000).contains(&p) {
        return None;
    }
    let h = igra_opt(igra_item(line, 16, 21)?).map(f64::from);
    let t_raw = igra_item(line, 22, 27)?;
    let dp_raw = igra_item(line, 34, 39)?;
    let dir = igra_opt(igra_item(line, 40, 45)?).map(f64::from);
    let spd = igra_opt(igra_item(line, 46, 51)?).map(|v| f64::from(v) * 0.1);
    let temp = igra_opt(t_raw).map(|v| f64::from(v) * 0.1);
    let dew = temp
        .zip(igra_opt(dp_raw))
        .map(|(t, d)| t - f64::from(d) * 0.1);
    Some(Level {
        pres_hpa: f64::from(p) / 100.0,
        height_m: h,
        temp_c: temp,
        dew_c: dew,
        wind_dir_deg: dir,
        wind_ms: spd,
        qc_removed: t_raw == -8888,
    })
}

fn parse_igra(raw: &str) -> Vec<Level> {
    let mut levels: Vec<Level> = raw.lines().skip(1).filter_map(parse_igra_line).collect();
    levels.sort_by(|a, b| b.pres_hpa.total_cmp(&a.pres_hpa));
    levels
}

fn build_heat_dome_ref() -> Arc<Catalog> {
    let before_raw = crate::asset_codec::inflate_zlib_str(BEFORE_IGRA_ZLIB);
    let before = parse_igra(&before_raw);
    drop(before_raw);
    let heat_raw = crate::asset_codec::inflate_zlib_str(HEAT_IGRA_ZLIB);
    let heat = parse_igra(&heat_raw);
    drop(heat_raw);
    Arc::new(Catalog {
        live: false,
        soundings: vec![
            Sounding {
                station: "KUIL".into(),
                name: "QUILLAYUTE WA (PNW HEAT DOME)".into(),
                valid_utc: "2021-06-28T12:00Z".into(),
                live: false,
                levels: heat.clone(),
                compare_label: Some("2021-06-24 BASELINE".into()),
                compare_levels: before.clone(),
            },
            Sounding {
                station: "KUIL".into(),
                name: "QUILLAYUTE WA (PRE-EVENT)".into(),
                valid_utc: "2021-06-24T12:00Z".into(),
                live: false,
                levels: before,
                compare_label: Some("2021-06-28 HEAT DOME".into()),
                compare_levels: heat,
            },
        ],
    })
}

pub fn reference_heat_dome() -> Arc<Catalog> {
    static REF: OnceLock<Arc<Catalog>> = OnceLock::new();
    Arc::clone(REF.get_or_init(build_heat_dome_ref))
}

pub(crate) fn demo(snapshot: &mut crate::model::Snapshot) {
    snapshot.source = "IEM RAOB / NOAA IGRA 2.2 (demo: 2021 PNW Heat Dome)".into();
    snapshot.sounding = Some(reference_heat_dome());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heat_dome_igra_fixture_shows_29c_850hpa_and_qc_removed_layer() {
        let cat = reference_heat_dome();
        assert_eq!(cat.soundings.len(), 2);
        let heat = &cat.soundings[0];
        let base = &cat.soundings[1];
        let t_heat = heat.temp_at_hpa(850.0).unwrap();
        let t_base = base.temp_at_hpa(850.0).unwrap();
        assert!((t_heat - 29.3).abs() < 0.2, "got {t_heat}");
        assert!((t_base - 14.9).abs() < 0.2, "got {t_base}");
        assert!(heat.levels.iter().filter(|l| l.qc_removed).count() >= 10);
    }

    #[test]
    fn raob_json_parser_handles_live_payload() {
        let raw = r#"{"profiles":[{"station":"KUIL","valid":"2026-12-18T12:00:00Z","profile":[
            {"pres":1010.0,"hght":62.0,"tmpc":9.8,"dwpc":7.1,"drct":240.0,"sknt":5.0},
            {"pres":925.0,"hght":780.0,"tmpc":5.2,"dwpc":3.1,"drct":250.0,"sknt":18.0},
            {"pres":850.0,"hght":1460.0,"tmpc":0.5,"dwpc":-1.2,"drct":260.0,"sknt":26.0},
            {"pres":700.0,"hght":3010.0,"tmpc":-7.4,"dwpc":-12.0,"drct":265.0,"sknt":42.0},
            {"pres":500.0,"hght":5540.0,"tmpc":-24.1,"dwpc":-31.5,"drct":270.0,"sknt":68.0},
            {"pres":300.0,"hght":9120.0,"tmpc":-49.5,"dwpc":-58.0,"drct":272.0,"sknt":112.0},
            {"pres":250.0,"hght":10350.0,"tmpc":-56.8,"dwpc":null,"drct":270.0,"sknt":124.0},
            {"pres":200.0,"hght":11780.0,"tmpc":-54.2,"dwpc":null,"drct":268.0,"sknt":95.0}
        ]}]}"#;
        let s = parse_raob(raw, "QUILLAYUTE WA").unwrap();
        assert_eq!(s.levels.len(), 8);
        assert!(s.freezing_level_m().is_some());
        assert_eq!(s.tropopause().unwrap().0, 250.0);
        assert!(s.jet_max().unwrap().1 > 60.0);
    }
}
