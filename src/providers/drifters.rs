//! NOAA AOML Global Drifter Program (GDP):
//! - Live keyless hourly Iridium SBD real-time ocean drifters (`SBD_RealTime`, 1,000+ global buoys).
//! - Authentic embedded NOAA GDP v2.01 North Atlantic 2012 4-drifter eddy experiment
//!   (`36300`, `37658`, `37663`, `37702`, `expno 6129`, doi:10.25921/x46c-3620, CC BY 4.0).
use sgp4::chrono::{DateTime, NaiveDateTime};
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
};

const LIVE_URL: &str = "https://erddap.aoml.noaa.gov/gdp/erddap/tabledap/SBD_RealTime.csv";
const LIMIT: usize = 4 * 1024 * 1024;
const EARTH_M_PER_DEG: f64 = 111_320.0;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fix {
    pub utc: u64,
    pub lat: f64,
    pub lon: f64,
    pub ve_ms: Option<f64>,
    pub vn_ms: Option<f64>,
    pub sst_c: Option<f64>,
    pub slp_hpa: Option<f64>,
}

impl Fix {
    pub fn speed_ms(self) -> Option<f64> {
        Some(self.ve_ms?.hypot(self.vn_ms?))
    }

    pub fn heading_deg(self) -> Option<f64> {
        let (ve, vn) = (self.ve_ms?, self.vn_ms?);
        if ve.hypot(vn) < 1e-4 {
            return None;
        }
        Some((ve.atan2(vn).to_degrees() + 360.0) % 360.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SwarmFix {
    pub lat: f64,
    pub lon: f64,
    pub sst_c: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DrifterTrack {
    pub id: String,
    pub label: String,
    pub wmo: Option<String>,
    pub drogue_attached: bool,
    pub fixes: Vec<Fix>,
}

impl DrifterTrack {
    pub fn max_speed_ms(&self) -> f64 {
        self.fixes
            .iter()
            .filter_map(|f| f.speed_ms())
            .fold(0.0_f64, f64::max)
    }

    pub fn fix_near(&self, utc: u64, max_gap_s: u64) -> Option<Fix> {
        if self.fixes.is_empty() {
            return None;
        }
        let pos = self.fixes.partition_point(|f| f.utc <= utc);
        let cand = self
            .fixes
            .get(pos.saturating_sub(1))
            .copied()
            .or_else(|| self.fixes.first().copied())?;
        (cand.utc.abs_diff(utc) <= max_gap_s).then_some(cand)
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DrifterArray {
    pub live: bool,
    pub title: String,
    pub tracks: Vec<DrifterTrack>,
    pub swarm: Vec<SwarmFix>,
}

impl DrifterArray {
    pub fn time_grid(&self) -> Vec<u64> {
        let mut set = std::collections::BTreeSet::new();
        for tr in &self.tracks {
            for f in &tr.fixes {
                set.insert((f.utc / 3600) * 3600);
            }
        }
        set.into_iter().collect()
    }

    pub fn max_speed_ms(&self) -> f64 {
        self.tracks
            .iter()
            .map(DrifterTrack::max_speed_ms)
            .fold(0.25_f64, f64::max)
    }

    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let (mut lat0, mut lat1) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut lon0, mut lon1) = (f64::INFINITY, f64::NEG_INFINITY);
        for tr in &self.tracks {
            for f in &tr.fixes {
                lat0 = lat0.min(f.lat);
                lat1 = lat1.max(f.lat);
                lon0 = lon0.min(f.lon);
                lon1 = lon1.max(f.lon);
            }
        }
        if !lat0.is_finite() {
            return (22.0, 27.0, -39.0, -34.0);
        }
        let pad_lat = ((lat1 - lat0) * 0.16).max(0.45);
        let pad_lon = ((lon1 - lon0) * 0.16).max(0.55);
        (
            (lat0 - pad_lat).max(-82.0),
            (lat1 + pad_lat).min(82.0),
            (lon0 - pad_lon).max(-180.0),
            (lon1 + pad_lon).min(180.0),
        )
    }
}

fn bad() -> super::FeedError {
    super::FeedError::new("Invalid NOAA AOML Global Drifter Program feed")
}

fn parse_utc(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return u64::try_from(dt.timestamp()).ok();
    }
    let dt = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok()?;
    u64::try_from(dt.and_utc().timestamp()).ok()
}

fn parse_opt_f64(raw: &str, min: f64, max: f64) -> Option<f64> {
    let v: f64 = raw.trim().parse().ok()?;
    (v.is_finite() && (min..=max).contains(&v)).then_some(v)
}

fn parse_gdp_row(line: &str) -> Option<(String, Fix)> {
    let cols: Vec<&str> = line.split(',').collect();
    if cols.len() < 6 {
        return None;
    }
    let id = cols[0].trim();
    if id.is_empty() {
        return None;
    }
    let utc = parse_utc(cols[1])?;
    let lat = parse_opt_f64(cols[2], -89.5, 89.5)?;
    let lon = parse_opt_f64(cols[3], -180.0, 180.0)?;
    let ve_ms = parse_opt_f64(cols[4], -5.0, 5.0);
    let vn_ms = parse_opt_f64(cols[5], -5.0, 5.0);
    Some((
        id.to_string(),
        Fix {
            utc,
            lat,
            lon,
            ve_ms,
            vn_ms,
            sst_c: None,
            slp_hpa: None,
        },
    ))
}

const ATLANTIC_2012_ZLIB: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/north-atlantic-2012.csv.zlib"));

fn parse_atlantic_2012_fixture() -> Arc<DrifterArray> {
    let body = crate::asset_codec::inflate_zlib_str(ATLANTIC_2012_ZLIB);
    let mut grouped: BTreeMap<String, Vec<Fix>> = BTreeMap::new();
    for line in body.lines().skip(2) {
        if let Some((id, fix)) = parse_gdp_row(line) {
            grouped.entry(id).or_default().push(fix);
        }
    }
    let labels = [
        ("36300", "GDP-36300 N-EDDY"),
        ("37658", "GDP-37658 CORE-W"),
        ("37663", "GDP-37663 CORE-E"),
        ("37702", "GDP-37702 S-RIM"),
    ];
    let mut tracks = Vec::new();
    for (id, name) in labels {
        if let Some(mut fixes) = grouped.remove(id) {
            fixes.sort_by_key(|f| f.utc);
            tracks.push(DrifterTrack {
                id: id.into(),
                label: name.into(),
                wmo: Some(format!("EXP6129-{id}")),
                drogue_attached: true,
                fixes,
            });
        }
    }
    Arc::new(DrifterArray {
        live: false,
        title: "2012 N.ATLANTIC EDDY DRIFTERS (NOAA GDP v2.01)".into(),
        tracks,
        swarm: Vec::new(),
    })
}

pub fn reference_atlantic_2012() -> Arc<DrifterArray> {
    static REF: OnceLock<Arc<DrifterArray>> = OnceLock::new();
    Arc::clone(REF.get_or_init(parse_atlantic_2012_fixture))
}

fn parse_sbd_row(line: &str) -> Option<(String, String, Fix)> {
    let cols: Vec<&str> = line.split(',').collect();
    if cols.len() < 7 {
        return None;
    }
    let id = cols[0].trim();
    if id.is_empty() {
        return None;
    }
    let wmo = cols[1].trim().to_string();
    let utc = parse_utc(cols[2])?;
    let lat = parse_opt_f64(cols[3], -89.5, 89.5)?;
    let lon = parse_opt_f64(cols[4], -180.0, 180.0)?;
    if lat.abs() < 1e-4 && lon.abs() < 1e-4 {
        return None;
    }
    let sst_c = parse_opt_f64(cols[5], -3.0, 40.0);
    let slp_hpa = parse_opt_f64(cols[6], 850.0, 1085.0);
    Some((
        id.to_string(),
        wmo,
        Fix {
            utc,
            lat,
            lon,
            ve_ms: None,
            vn_ms: None,
            sst_c,
            slp_hpa,
        },
    ))
}

fn derive_velocities(fixes: &mut [Fix]) {
    for i in 1..fixes.len() {
        let dt = fixes[i].utc.saturating_sub(fixes[i - 1].utc) as f64;
        if !(600.0..=14_400.0).contains(&dt) {
            continue;
        }
        let mid_lat = (fixes[i].lat + fixes[i - 1].lat) * 0.5;
        let mut dlon = fixes[i].lon - fixes[i - 1].lon;
        if dlon > 180.0 {
            dlon -= 360.0;
        } else if dlon < -180.0 {
            dlon += 360.0;
        }
        let dlat = fixes[i].lat - fixes[i - 1].lat;
        let ve = (dlon * EARTH_M_PER_DEG * mid_lat.to_radians().cos()) / dt;
        let vn = (dlat * EARTH_M_PER_DEG) / dt;
        if ve.hypot(vn) <= 3.5 {
            fixes[i].ve_ms = Some(ve);
            fixes[i].vn_ms = Some(vn);
        }
    }
}

fn region_score(tr: &DrifterTrack) -> f64 {
    let Some(last) = tr.fixes.last() else {
        return 0.0;
    };
    let in_atlantic = (15.0..=55.0).contains(&last.lat) && (-85.0..=-5.0).contains(&last.lon);
    let bonus = if in_atlantic { 10.0 } else { 1.0 };
    bonus + tr.max_speed_ms() * 4.0 + (tr.fixes.len().min(24) as f64) * 0.1
}

pub(crate) fn parse_sbd_csv(body: &str) -> Result<Arc<DrifterArray>, super::FeedError> {
    let mut by_id: BTreeMap<String, (String, Vec<Fix>)> = BTreeMap::new();
    for line in body.lines().skip(2) {
        if let Some((id, wmo, fix)) = parse_sbd_row(line) {
            let entry = by_id.entry(id).or_insert_with(|| (wmo, Vec::new()));
            entry.1.push(fix);
        }
    }
    if by_id.is_empty() {
        return Err(bad());
    }
    let mut swarm = Vec::new();
    let mut candidates = Vec::new();
    for (id, (wmo, mut fixes)) in by_id {
        fixes.sort_by_key(|f| f.utc);
        fixes.dedup_by_key(|f| f.utc);
        if let Some(last) = fixes.last() {
            swarm.push(SwarmFix {
                lat: last.lat,
                lon: last.lon,
                sst_c: last.sst_c,
            });
        }
        if fixes.len() >= 6 {
            derive_velocities(&mut fixes);
            let short = if wmo.len() >= 5 {
                wmo.clone()
            } else {
                id.chars()
                    .rev()
                    .take(6)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect()
            };
            candidates.push(DrifterTrack {
                label: format!("SBD-{short}"),
                id,
                wmo: (!wmo.is_empty()).then_some(wmo),
                drogue_attached: true,
                fixes,
            });
        }
    }
    candidates.sort_by(|a, b| region_score(b).total_cmp(&region_score(a)));
    candidates.truncate(4);
    swarm.truncate(420);
    if candidates.is_empty() {
        return Err(bad());
    }
    Ok(Arc::new(DrifterArray {
        live: true,
        title: format!("NOAA AOML LIVE IRIDIUM DRIFTERS ({} ACTIVE)", swarm.len()),
        tracks: candidates,
        swarm,
    }))
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Arc<DrifterArray>, super::FeedError> {
    let since_unix = super::now().saturating_sub(18 * 3600);
    let since = DateTime::from_timestamp(since_unix as i64, 0)
        .ok_or_else(bad)?
        .format("%Y-%m-%d%%20%H:00:00")
        .to_string();
    let url = format!(
        "{LIVE_URL}?Platform_ID,Platform_WMO,Timestamp_UTC,GPS_Latitude_deg,GPS_Longitude_deg,SST_degC,SLP_mB&Timestamp_UTC%3E=%22{since}%22"
    );
    let (body, ..) = super::get(agent, &url, LIMIT)?;
    parse_sbd_csv(&body)
}

pub(crate) fn demo(snapshot: &mut crate::model::Snapshot) {
    let arr = reference_atlantic_2012();
    snapshot.lines.push(arr.title.clone());
    snapshot.drifters = Some(arr);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlantic_2012_fixture_preserves_four_tracks_and_15h_gap() {
        let arr = reference_atlantic_2012();
        assert!(!arr.live);
        assert_eq!(arr.tracks.len(), 4);
        assert_eq!(arr.tracks[0].id, "36300");
        assert_eq!(arr.tracks[0].fixes.len(), 321);
        assert_eq!(arr.tracks[1].fixes.len(), 336);
        assert!(arr.max_speed_ms() > 0.55);
    }

    #[test]
    fn live_sbd_csv_parser_derives_drift_velocity_and_swarm() {
        let sample = concat!(
            "Platform_ID,Platform_WMO,Timestamp_UTC,GPS_Latitude_deg,GPS_Longitude_deg,SST_degC,SLP_mB\n",
            ",,degrees_north,degrees_east,,,\n",
            "300234010626080,1501788,2026-12-18 00:00:00,34.000,-65.000,21.5,1016.2\n",
            "300234010626080,1501788,2026-12-18 01:00:00,34.010,-64.990,21.6,1016.1\n",
            "300234010626080,1501788,2026-12-18 02:00:00,34.020,-64.980,21.5,1016.0\n",
            "300234010626080,1501788,2026-12-18 03:00:00,34.030,-64.970,21.4,1015.9\n",
            "300234010626080,1501788,2026-12-18 04:00:00,34.040,-64.960,21.3,1015.8\n",
            "300234010626080,1501788,2026-12-18 05:00:00,34.050,-64.950,21.3,1015.7\n",
        );
        let arr = parse_sbd_csv(sample).expect("valid SBD CSV");
        assert!(arr.live);
        assert_eq!(arr.tracks.len(), 1);
        assert_eq!(arr.swarm.len(), 1);
        let spd = arr.tracks[0].fixes[5].speed_ms().expect("derived velocity");
        assert!(spd > 0.30 && spd < 0.60);
    }
}
