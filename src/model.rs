use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Default,
    Demo,
    Live,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Point {
    pub lat: f64,
    pub lon: f64,
    pub label: String,
    pub value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orbit: Option<Arc<Orbit>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aircraft: Option<Arc<Aircraft>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Orbit {
    pub norad: u64,
    pub normal: [f64; 3],
    pub eccentricity: [f64; 3],
    pub semilatus_km: f64,
    pub period_min: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Aircraft {
    pub icao: String,
    pub country: String,
    pub altitude_m: Option<f64>,
    pub heading: Option<f64>,
    pub speed_ms: Option<f64>,
    pub on_ground: Option<bool>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub registration: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub aircraft_type: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub operator: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub squawk: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baro_rate_fpm: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub emergency: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ForecastDay {
    pub date: String,
    pub code: Option<u64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub rain_pct: Option<f64>,
    pub wind_ms: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CityWeather {
    pub city: String,
    pub temperature: f64,
    pub code: Option<u64>,
    pub feels: Option<f64>,
    pub humidity: Option<f64>,
    pub wind_ms: Option<f64>,
    pub wind_deg: Option<f64>,
    pub local_time: String,
    pub days: Vec<ForecastDay>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportedSource {
    pub address: String,
    pub reports: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ThreatIp {
    pub ip: String,
    pub country: String,
    pub category: String,
    pub top_threat: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threats: Vec<String>,
    #[serde(default)]
    pub asn: u64,
    #[serde(default)]
    pub as_name: String,
    #[serde(default)]
    pub sensors: u32,
    #[serde(default)]
    pub first_seen: String,
    #[serde(default)]
    pub last_seen: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Indicators {
    pub total: usize,
    pub online: usize,
    pub families: std::collections::BTreeMap<String, usize>,
    #[serde(default)]
    pub countries: std::collections::BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub categories: std::collections::BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<ThreatIp>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ThreatReport {
    pub sources: Option<Vec<ReportedSource>>,
    pub indicators: Option<Indicators>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeismicKind {
    #[default]
    Earthquake,
    Volcano,
    SubmarineVolcano,
    PlateShift,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SeismicEvent {
    pub id: String,
    pub kind: SeismicKind,
    pub name: String,
    pub region: String,
    pub lat: f64,
    pub lon: f64,
    pub magnitude: f64,
    pub depth_km: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plate: String,
    #[serde(default)]
    pub slip_mm_yr: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub alert: String,
    #[serde(default)]
    pub tsunami: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(default)]
    pub observed: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SeismicReport {
    pub events: Vec<SeismicEvent>,
    pub quake_count: usize,
    pub volcano_count: usize,
    pub submarine_count: usize,
    pub plate_shift_count: usize,
    pub max_magnitude: f64,
    pub tsunami_alerts: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StormPoint {
    pub lat: f64,
    pub lon: f64,
    pub wind_kt: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure_mb: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub time: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cyclone {
    pub id: String,
    pub name: String,
    pub basin: String,
    pub category: String,
    pub saffir_level: u8,
    pub lat: f64,
    pub lon: f64,
    pub wind_kt: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gust_kt: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure_mb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_kt: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub alert: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub region: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precip_mm_h: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub updated: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub track: Vec<StormPoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub radar_grid: Vec<u8>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RadarReport {
    pub cyclones: Vec<Cyclone>,
    pub active_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub global_grid: Vec<u8>,
    #[serde(default)]
    pub global_w: u16,
    #[serde(default)]
    pub global_h: u16,
    #[serde(default)]
    pub radar_stamp: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub radar_source: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: String,
    pub source: String,
    pub observed: u64,
    pub fetched: u64,
    pub lines: Vec<String>,
    pub points: Vec<Point>,
    pub values: Vec<f64>,
    #[serde(default)]
    pub histories: std::collections::BTreeMap<String, Vec<f64>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weather: Vec<CityWeather>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threats: Option<Arc<ThreatReport>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seismic: Option<Arc<SeismicReport>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radar: Option<Arc<RadarReport>>,
    /// Local host observations are shared between panes and kept in memory.
    #[serde(skip)]
    pub host: Option<Arc<crate::metrics::Host>>,
    pub error: Option<String>,
}

impl Snapshot {
    pub(crate) fn has_observations(&self) -> bool {
        !self.lines.is_empty()
            || !self.points.is_empty()
            || self.host.is_some()
            || !self.weather.is_empty()
            || self.threats.is_some()
            || self.seismic.is_some()
            || self.radar.is_some()
            || !self.histories.is_empty()
            || (self.id == "system" && !self.values.is_empty())
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn sanitize(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(240).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previous_cache_still_opens_with_position_only_records() {
        let raw = r#"{"id":"satellites","source":"CelesTrak","observed":1,"fetched":2,"lines":["1 OBJECT"],"points":[{"lat":1,"lon":2,"label":"ISS","value":400}],"values":[],"error":null}"#;
        let s: Snapshot = serde_json::from_str(raw).unwrap();
        assert_eq!(s.points[0].label, "ISS");
        assert!(s.points[0].orbit.is_none());
        assert!(s.weather.is_empty() && s.threats.is_none());
    }

    #[test]
    fn typed_observations_count_as_live_data() {
        let weather = Snapshot {
            weather: vec![CityWeather::default()],
            ..Snapshot::default()
        };
        let threats = Snapshot {
            threats: Some(Arc::new(ThreatReport::default())),
            ..Snapshot::default()
        };
        let mut histories = Snapshot::default();
        histories.histories.insert("kp".into(), vec![4.0]);
        assert!(weather.has_observations());
        assert!(threats.has_observations());
        assert!(histories.has_observations());
        assert!(!Snapshot::default().has_observations());
    }
}
