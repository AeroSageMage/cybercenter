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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<SeismicCoverage>,
    pub events: Vec<SeismicEvent>,
    pub quake_count: usize,
    pub volcano_count: usize,
    pub submarine_count: usize,
    pub plate_shift_count: usize,
    pub max_magnitude: f64,
    pub tsunami_alerts: usize,
}

/// Which network responses contributed to this composite seismic snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeismicCoverage {
    pub quake_week: bool,
    pub quake_day: bool,
    pub eonet: bool,
    pub hans: bool,
    pub gdacs: bool,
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
pub struct CoastalReport {
    pub station: String,
    pub start: u64,
    pub end: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forecast_from: Option<u64>,
    pub samples: Vec<CoastalSample>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct CoastalSample {
    pub time: u64,
    pub observed: Option<f64>,
    pub predicted: Option<f64>,
    pub preliminary: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GridReport {
    pub periods: Vec<GridPeriod>,
    pub mix: Option<GridMix>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intensity_fetched: Option<u64>,
    #[serde(default)]
    pub intensity_cached: bool,
    #[serde(default)]
    pub mix_cached: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct GridPeriod {
    pub start: u64,
    pub actual: Option<u16>,
    pub forecast: Option<u16>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GridMix {
    pub start: u64,
    pub fuels: Vec<GridFuel>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GridFuel {
    pub name: String,
    pub percent: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RiverReport {
    pub site: String,
    pub start: u64,
    pub end: u64,
    pub flow: Vec<RiverSample>,
    pub height: Vec<RiverSample>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RiverSample {
    pub time: u64,
    pub value: f64,
    pub provisional: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct AirSample {
    pub time: u64,
    pub us_aqi: Option<u16>,
    pub pm25: Option<f64>,
    pub pm10: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AirCity {
    pub name: String,
    pub current: Option<AirSample>,
    pub hourly: Vec<AirSample>,
}

/// An upstream provider's own declaration, not a connectivity measurement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServiceId {
    GitHub,
    Cloudflare,
    Npm,
    Docker,
    OpenAi,
}

impl ServiceId {
    pub(crate) const DEFAULT: [Self; 5] = Self::ALL;
    pub(crate) const ALL: [Self; 5] = [
        Self::GitHub,
        Self::Cloudflare,
        Self::Npm,
        Self::Docker,
        Self::OpenAi,
    ];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::Cloudflare => "cloudflare",
            Self::Npm => "npm",
            Self::Docker => "docker",
            Self::OpenAi => "openai",
        }
    }

    pub(crate) fn parse(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|id| key.trim().eq_ignore_ascii_case(id.key()))
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::Cloudflare => "Cloudflare",
            Self::Npm => "npm",
            Self::Docker => "Docker",
            Self::OpenAi => "OpenAI",
        }
    }

    pub(crate) fn homepage(self) -> &'static str {
        match self {
            Self::GitHub => "https://www.githubstatus.com",
            Self::Cloudflare => "https://www.cloudflarestatus.com",
            Self::Npm => "https://status.npmjs.org",
            Self::Docker => "https://www.dockerstatus.com",
            Self::OpenAi => "https://status.openai.com",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeclaredStatus {
    Operational,
    Degraded,
    MajorImpact,
    Maintenance,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServiceReading {
    pub id: ServiceId,
    pub state: DeclaredStatus,
    pub description: String,
    pub checked: u64,
    pub cached: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct WaveSample {
    pub time: u64,
    pub meters: f32,
    pub dom_period: Option<f32>,
    pub from_deg: Option<u16>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WaveReport {
    pub station: String,
    pub hours: [Option<WaveSample>; 24],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TreasuryYield {
    pub date: String,
    pub basis_points: [Option<i16>; 7],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TreasuryCurve {
    pub latest: TreasuryYield,
    pub prior: Option<TreasuryYield>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseReading {
    pub repo: String,
    pub tag: String,
    pub link: String,
    pub published: u64,
    pub checked: u64,
    pub cached: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseRadar {
    pub repos: Vec<String>,
    pub releases: Vec<ReleaseReading>,
}

/// A three-hour NOAA SWPC Kp period. Phase is reported by the source,
/// not inferred from the timestamp.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KpPhase {
    Predicted,
    Estimated,
    Observed,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct KpPeriod {
    pub start: u64,
    pub index: f64,
    pub phase: KpPhase,
}

/// One minute of upstream L1 solar-wind observations from NOAA SWPC Geospace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SolarWindMinute {
    pub bz_nt: Option<f64>,
    pub pressure_npa: Option<f64>,
}

/// 60 one-minute upstream solar-wind bins, oldest first; missing readings stay `None`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SolarWind {
    pub start: u64,
    pub minutes: Vec<SolarWindMinute>,
}

impl SolarWind {
    pub const BINS: usize = 60;

    pub fn end(&self) -> u64 {
        self.start
            .saturating_add(self.minutes.len().saturating_sub(1) as u64 * 60)
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coastal: Option<Arc<CoastalReport>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<Arc<GridReport>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub river: Option<Arc<RiverReport>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub air: Option<Arc<Vec<AirCity>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_status: Option<Arc<Vec<ServiceReading>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_status_targets: Option<Arc<Vec<ServiceId>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wave: Option<Arc<WaveReport>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub treasury: Option<Arc<TreasuryCurve>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_radar: Option<Arc<ReleaseRadar>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solar_kp: Option<Arc<Vec<KpPeriod>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solar_wind: Option<Arc<SolarWind>>,
    /// Local host observations are shared between panes and kept in memory.
    #[serde(skip)]
    pub host: Option<Arc<crate::metrics::Host>>,
    pub error: Option<String>,
}

/// Read-only snapshots available to a terminal scene.
pub trait SnapshotLookup {
    fn get(&self, key: &str) -> Option<&Snapshot>;
    fn visit(&self, visitor: &mut dyn FnMut(&str, &Snapshot));
}

impl SnapshotLookup for std::collections::BTreeMap<String, Snapshot> {
    fn get(&self, key: &str) -> Option<&Snapshot> {
        std::collections::BTreeMap::get(self, key)
    }
    fn visit(&self, visitor: &mut dyn FnMut(&str, &Snapshot)) {
        for (key, snapshot) in self {
            visitor(key, snapshot);
        }
    }
}

impl Snapshot {
    pub(crate) fn has_observations(&self) -> bool {
        self.has_surface_observations()
            || self.has_report_observations()
            || self.has_system_series()
    }

    fn has_surface_observations(&self) -> bool {
        !self.lines.is_empty()
            || !self.points.is_empty()
            || self.host.is_some()
            || !self.weather.is_empty()
            || !self.histories.is_empty()
    }

    fn has_report_observations(&self) -> bool {
        self.has_geo_reports() || self.has_infra_reports()
    }

    fn has_geo_reports(&self) -> bool {
        self.threats.is_some()
            || self.seismic.is_some()
            || self.radar.is_some()
            || self.coastal.is_some()
            || self.grid.is_some()
            || self.river.is_some()
    }

    fn has_infra_reports(&self) -> bool {
        self.air.is_some()
            || self.service_status.is_some()
            || self.wave.is_some()
            || self.treasury.is_some()
            || self.release_radar.is_some()
            || self.solar_kp.is_some()
            || self.solar_wind.is_some()
    }

    fn has_system_series(&self) -> bool {
        self.id == "system" && !self.values.is_empty()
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
    fn legacy_coastal_cache_has_no_forecast_boundary() {
        let report: CoastalReport =
            serde_json::from_str(r#"{"station":"San Francisco","start":0,"end":360,"samples":[]}"#)
                .unwrap();
        assert_eq!(report.forecast_from, None);
        assert_eq!(report.end, 360);
    }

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
