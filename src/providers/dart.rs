//! NOAA NDBC real-time DART deep-ocean tsunami bottom-pressure array (`46404`, `46407`, `46411`)
//! paired with the authentic March 11, 2011 Tohoku M9.1 NOAA NCEI 3-buoy benchmark (`21418`, `21401`, `21413`).
use serde::{Deserialize, Serialize};
use sgp4::chrono::{NaiveDate, NaiveTime};
use std::sync::{Arc, OnceLock};

const LIVE_URL: &str = "https://www.ndbc.noaa.gov/data/realtime2/";
const LIMIT: usize = 512 * 1024;
const TOHOKU_START_UTC: u64 = 1_299_819_600; // 2011-03-11 05:00:00 UTC

pub const LIVE_BUOYS: [(&str, &str, f64, f64, u32); 3] = [
    ("46404", "ASTORIA CANYON", 45.85, -128.77, 2738),
    ("46407", "NEWPORT OR", 42.68, -128.83, 3267),
    ("46411", "MENDOCINO CA", 39.34, -127.07, 4265),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub utc: u64,
    pub observed_m: Option<f64>,
    pub fitted_m: f64,
    pub residual_m: Option<f64>,
    pub event_mode: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Buoy {
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub depth_m: u32,
    pub samples: Vec<Sample>,
}

impl Buoy {
    pub fn max_abs_residual(&self) -> f64 {
        self.samples
            .iter()
            .filter_map(|s| s.residual_m.map(f64::abs))
            .fold(0.0_f64, f64::max)
    }

    pub fn peak_crest_m(&self) -> Option<(u64, f64)> {
        self.samples
            .iter()
            .filter_map(|s| s.residual_m.map(|r| (s.utc, r)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub fn any_event_mode(&self) -> bool {
        self.samples.iter().any(|s| s.event_mode)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Array {
    pub live: bool,
    pub title: String,
    pub epicenter: Option<(f64, f64)>,
    pub buoys: [Option<Buoy>; 3],
}

impl Array {
    pub fn common_times(&self) -> Vec<u64> {
        let mut ts = Vec::new();
        for b in self.buoys.iter().flatten() {
            for s in &b.samples {
                ts.push(s.utc);
            }
        }
        ts.sort_unstable();
        ts.dedup();
        ts
    }

    pub fn max_abs_residual(&self) -> f64 {
        self.buoys
            .iter()
            .flatten()
            .map(Buoy::max_abs_residual)
            .fold(0.05_f64, f64::max)
    }
}

fn bad() -> super::FeedError {
    super::FeedError::new("Invalid NOAA NDBC DART water-column feed")
}

fn parse_ndbc_utc(cols: &[&str]) -> Option<u64> {
    let yr: i32 = cols[0].parse().ok()?;
    let mo: u32 = cols[1].parse().ok()?;
    let dy: u32 = cols[2].parse().ok()?;
    let hr: u32 = cols[3].parse().ok()?;
    let mn: u32 = cols[4].parse().ok()?;
    let sc: u32 = cols[5].parse().ok()?;
    let dt = NaiveDate::from_ymd_opt(yr, mo, dy)?.and_time(NaiveTime::from_hms_opt(hr, mn, sc)?);
    u64::try_from(dt.and_utc().timestamp()).ok()
}

fn parse_ndbc_row(line: &str) -> Option<(u64, f64, bool)> {
    if line.starts_with('#') || line.trim().is_empty() {
        return None;
    }
    let cols: Vec<&str> = line.split_whitespace().take(8).collect();
    if cols.len() < 8 {
        return None;
    }
    let mode: u8 = cols[6].parse().ok()?;
    let h: f64 = cols[7].parse().ok()?;
    if !h.is_finite() || !(100.0..=9000.0).contains(&h) {
        return None;
    }
    Some((parse_ndbc_utc(&cols)?, h, mode >= 2))
}

fn basis(t_hr: f64) -> [f64; 6] {
    let w_m2 = std::f64::consts::TAU * t_hr / 12.420_601_2;
    let w_k1 = std::f64::consts::TAU * t_hr / 23.934_469_6;
    [
        1.0,
        t_hr / 24.0,
        w_m2.cos(),
        w_m2.sin(),
        w_k1.cos(),
        w_k1.sin(),
    ]
}

fn solve_6x6(mut a: [[f64; 7]; 6]) -> Option<[f64; 6]> {
    for col in 0..6 {
        let mut pivot = col;
        for row in (col + 1)..6 {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        let div = a[col][col];
        for entry in a[col].iter_mut().skip(col) {
            *entry /= div;
        }
        let pivot_row = a[col];
        for (row, target) in a.iter_mut().enumerate() {
            if row == col {
                continue;
            }
            let factor = target[col];
            for (dst, &src) in target[col..].iter_mut().zip(&pivot_row[col..]) {
                *dst -= factor * src;
            }
        }
    }
    Some([a[0][6], a[1][6], a[2][6], a[3][6], a[4][6], a[5][6]])
}

fn fit_harmonic_tide(raw: &[(u64, f64, bool)]) -> [f64; 6] {
    let mean = raw.iter().map(|r| r.1).sum::<f64>() / raw.len().max(1) as f64;
    if raw.len() < 12 {
        return [mean, 0.0, 0.0, 0.0, 0.0, 0.0];
    }
    let t0 = raw[0].0;
    let mut mat = [[0.0_f64; 7]; 6];
    for &(utc, h, _) in raw {
        let b = basis(utc.saturating_sub(t0) as f64 / 3600.0);
        for r in 0..6 {
            for c in 0..6 {
                mat[r][c] += b[r] * b[c];
            }
            mat[r][6] += b[r] * (h - mean);
        }
    }
    for (i, row) in mat.iter_mut().enumerate() {
        row[i] += 1e-6;
    }
    let mut coeff = solve_6x6(mat).unwrap_or([0.0; 6]);
    coeff[0] += mean;
    coeff
}

pub(super) fn parse_ndbc(
    body: &str,
    id: &str,
    name: &str,
    lat: f64,
    lon: f64,
    depth_m: u32,
) -> Result<Buoy, super::FeedError> {
    let mut rows: Vec<(u64, f64, bool)> = body.lines().filter_map(parse_ndbc_row).collect();
    if rows.is_empty() {
        return Err(bad());
    }
    rows.sort_by_key(|r| r.0);
    rows.dedup_by_key(|r| r.0);
    let newest = rows.last().map_or(0, |r| r.0);
    let cutoff = newest.saturating_sub(24 * 3600);
    rows.retain(|r| r.0 >= cutoff);
    if rows.len() > 600 {
        let step = rows.len().div_ceil(600);
        rows = rows.into_iter().step_by(step).collect();
    }
    let coeff = fit_harmonic_tide(&rows);
    let t0 = rows[0].0;
    let samples = rows
        .into_iter()
        .map(|(utc, obs, event_mode)| {
            let b = basis(utc.saturating_sub(t0) as f64 / 3600.0);
            let fitted = (0..6).map(|k| coeff[k] * b[k]).sum::<f64>();
            Sample {
                utc,
                observed_m: Some(obs),
                fitted_m: fitted,
                residual_m: Some(obs - fitted),
                event_mode,
            }
        })
        .collect();
    Ok(Buoy {
        id: id.into(),
        name: name.into(),
        lat,
        lon,
        depth_m,
        samples,
    })
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Arc<Array>, super::FeedError> {
    let mut buoys: [Option<Buoy>; 3] = [None, None, None];
    let mut last_err = None;
    for (i, &(id, name, lat, lon, depth_m)) in LIVE_BUOYS.iter().enumerate() {
        let url = format!("{LIVE_URL}{id}.dart");
        match super::get(agent, &url, LIMIT)
            .and_then(|(body, ..)| parse_ndbc(&body, id, name, lat, lon, depth_m))
        {
            Ok(buoy) => buoys[i] = Some(buoy),
            Err(e) => last_err = Some(e),
        }
    }
    if buoys.iter().all(Option::is_none) {
        return Err(last_err.unwrap_or_else(bad));
    }
    Ok(Arc::new(Array {
        live: true,
        title: "NE PACIFIC CASCADIA DART ARRAY (24H LIVE)".into(),
        epicenter: None,
        buoys,
    }))
}

#[derive(Deserialize)]
struct FixtureDoc {
    stations: [FixtureStation; 3],
}

#[derive(Deserialize)]
struct FixtureStation {
    id: u32,
    lat: f64,
    lon: f64,
    station_depth_m: u32,
    samples: Vec<(u64, Option<i64>, i64, Option<i64>)>,
}

fn fixture_station_name(id: &str) -> String {
    match id {
        "21418" => "NE JAPAN (TOHOKU)".into(),
        "21401" => "KURIL TRENCH".into(),
        "21413" => "SE TOKYO (BONIN)".into(),
        _ => format!("DART {id}"),
    }
}

const TOHOKU_WINDOW_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/window.json.zlib"));

fn parse_tohoku_fixture() -> Arc<Array> {
    let raw = crate::asset_codec::inflate_zlib_str(TOHOKU_WINDOW_ZLIB);
    let doc: FixtureDoc = serde_json::from_str(&raw).expect("valid DART JSON");
    let mut buoys: [Option<Buoy>; 3] = [None, None, None];
    for (i, st) in doc.stations.into_iter().enumerate() {
        let samples = st
            .samples
            .into_iter()
            .map(|(sec, obs, fit, res)| Sample {
                utc: TOHOKU_START_UTC + sec,
                observed_m: obs.map(|v| v as f64 * 1e-5),
                fitted_m: fit as f64 * 1e-5,
                residual_m: res.map(|v| v as f64 * 1e-5),
                event_mode: res.is_some_and(|r| r.abs() >= 15_000),
            })
            .collect();
        let id_str = st.id.to_string();
        buoys[i] = Some(Buoy {
            name: fixture_station_name(&id_str),
            id: id_str,
            lat: st.lat,
            lon: st.lon,
            depth_m: st.station_depth_m,
            samples,
        });
    }
    Arc::new(Array {
        live: false,
        title: "2011-03-11 TOHOKU M9.1 TSUNAMI (NOAA NCEI)".into(),
        epicenter: Some((38.297, 142.373)),
        buoys,
    })
}

pub fn reference_tohoku() -> Arc<Array> {
    static REF: OnceLock<Arc<Array>> = OnceLock::new();
    Arc::clone(REF.get_or_init(parse_tohoku_fixture))
}

pub(crate) fn demo(snapshot: &mut crate::model::Snapshot) {
    snapshot.source = "NOAA NDBC / NCEI DART (demo: 2011 Tohoku M9.1)".into();
    snapshot.dart = Some(reference_tohoku());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tohoku_fixture_loads_all_three_tsunami_buoys_with_expected_peaks() {
        let arr = reference_tohoku();
        assert!(!arr.live);
        assert_eq!(arr.buoys.iter().flatten().count(), 3);
        let b0 = arr.buoys[0].as_ref().unwrap();
        assert_eq!(b0.id, "21418");
        assert_eq!(b0.samples.len(), 433);
        assert!(b0.max_abs_residual() > 1.80 && b0.max_abs_residual() < 1.90);
    }

    #[test]
    fn ndbc_parser_detrends_tidal_wave_and_detects_tsunami_pulse() {
        let mut text = String::from("#YY MM DD hh mm ss T HEIGHT\n#yr mo dy hr mn s - m\n");
        for m in 0..96 {
            let hr = m / 4;
            let mn = (m % 4) * 15;
            let t_hr = m as f64 * 0.25;
            let tide = 2738.0 + 0.65 * (std::f64::consts::TAU * t_hr / 12.4206).sin();
            let pulse = if m == 60 { 0.42 } else { 0.0 };
            let mode = if m == 60 { 3 } else { 1 };
            text.push_str(&format!(
                "2026 12 18 {hr:02} {mn:02} 00 {mode} {:.3}\n",
                tide + pulse
            ));
        }
        let buoy = parse_ndbc(&text, "46404", "ASTORIA", 45.85, -128.77, 2738).unwrap();
        assert_eq!(buoy.samples.len(), 96);
        assert!(buoy.any_event_mode());
        let (_, peak) = buoy.peak_crest_m().unwrap();
        assert!(
            peak > 0.35 && peak < 0.48,
            "expected ~0.42m pulse, got {peak}"
        );
    }
}
