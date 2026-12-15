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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Aircraft {
    pub icao: String,
    pub country: String,
    pub altitude_m: Option<f64>,
    pub heading: Option<f64>,
    pub speed_ms: Option<f64>,
    pub on_ground: Option<bool>,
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
