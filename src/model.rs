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

pub const DRAP_W: usize = 90;
pub const DRAP_H: usize = 90;
pub const DRAP_BANDS: [f32; 7] = [1.8, 3.5, 7.0, 10.1, 14.0, 21.0, 28.0];

/// NOAA SWPC D-RAP global HF absorption grid (`90x90`, 0.1 MHz units); kept in memory only.
#[derive(Clone, Debug)]
pub struct DrapReport {
    pub valid: u64,
    pub cells: Vec<u16>,
    pub peak_idx: usize,
    pub coverage: [f32; 7],
    pub signature: u64,
}

impl DrapReport {
    pub fn new(valid: u64, cells: Vec<u16>) -> Self {
        let mut peak_idx = 0usize;
        let mut weighted = [0.0f64; 7];
        let mut total_w = 0.0f64;
        let mut sig = valid ^ 0x4452_4150_5633;
        for y in 0..DRAP_H {
            let lat = 89.0 - y as f64 * 2.0;
            let w = lat.to_radians().cos().max(0.0);
            total_w += w * DRAP_W as f64;
            for x in 0..DRAP_W {
                let i = y * DRAP_W + x;
                let v = cells.get(i).copied().unwrap_or(0);
                if v > cells.get(peak_idx).copied().unwrap_or(0) {
                    peak_idx = i;
                }
                sig = sig
                    .wrapping_mul(1_099_511_628_211)
                    .wrapping_add(u64::from(v));
                let mhz = f32::from(v) * 0.1;
                for (b, &band) in DRAP_BANDS.iter().enumerate() {
                    if mhz >= band {
                        weighted[b] += w;
                    }
                }
            }
        }
        let inv = if total_w > 0.0 { 100.0 / total_w } else { 0.0 };
        let coverage = std::array::from_fn(|b| (weighted[b] * inv) as f32);
        Self {
            valid,
            cells,
            peak_idx,
            coverage,
            signature: sig,
        }
    }

    pub fn peak_mhz(&self) -> f32 {
        f32::from(self.cells.get(self.peak_idx).copied().unwrap_or(0)) * 0.1
    }

    pub fn peak_location(&self) -> (f32, f32) {
        let x = self.peak_idx % DRAP_W;
        let y = self.peak_idx / DRAP_W;
        (89.0 - y as f32 * 2.0, -178.0 + x as f32 * 4.0)
    }

    pub fn sample(&self, lat: f32, lon: f32) -> f32 {
        if self.cells.len() < DRAP_W * DRAP_H {
            return 0.0;
        }
        let fy = ((89.0 - lat.clamp(-89.0, 89.0)) * 0.5).clamp(0.0, (DRAP_H - 1) as f32);
        let fx = (lon + 178.0).rem_euclid(360.0) * 0.25;
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(DRAP_H - 1);
        let x0 = (fx.floor() as usize) % DRAP_W;
        let x1 = (x0 + 1) % DRAP_W;
        let tx = fx - fx.floor();
        let ty = fy - fy.floor();
        let at = |x, y| f32::from(self.cells[y * DRAP_W + x]) * 0.1;
        let top = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
        let bot = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
        top * (1.0 - ty) + bot * ty
    }
}

/// Confirmed nearby exoplanet systems (`sy_dist <= 15 pc`) from NASA Exoplanet Archive.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExoplanetCatalog {
    pub systems: Vec<ExoplanetSystem>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExoplanetSystem {
    pub name: String,
    pub distance_pc: f64,
    #[serde(default)]
    pub ra_deg: Option<f64>,
    #[serde(default)]
    pub dec_deg: Option<f64>,
    #[serde(default)]
    pub spectype: String,
    #[serde(default)]
    pub teff_k: Option<f64>,
    #[serde(default)]
    pub lum_log10: Option<f64>,
    pub planets: Vec<Exoplanet>,
}

impl ExoplanetSystem {
    /// Conservative Kopparapu et al. (2013/2014) runaway-greenhouse to max-greenhouse
    /// habitable zone bounds in AU, derived strictly from reported stellar luminosity & Teff.
    pub fn habitable_zone_au(&self) -> Option<(f64, f64)> {
        let log_l = self.lum_log10?;
        if !log_l.is_finite() || !(-6.0..=3.0).contains(&log_l) {
            return None;
        }
        let lum = 10.0_f64.powf(log_l);
        let t = (self.teff_k.unwrap_or(3500.0) - 5780.0).clamp(-3200.0, 1420.0);
        let s_in = (1.107 + 1.332e-4 * t + 1.580e-8 * t * t
            - 8.308e-12 * t.powi(3)
            - 1.931e-15 * t.powi(4))
        .clamp(0.4, 2.0);
        let s_out = (0.356 + 6.171e-5 * t + 1.698e-9 * t * t
            - 3.198e-12 * t.powi(3)
            - 5.575e-16 * t.powi(4))
        .clamp(0.15, 0.8);
        Some(((lum / s_in).sqrt(), (lum / s_out).sqrt()))
    }

    /// 3D J2000 equatorial Cartesian position in parsecs (`+Y` = North Celestial Pole).
    pub fn xyz_pc(&self) -> Option<(f32, f32, f32)> {
        let ra = self.ra_deg?.to_radians();
        let dec = self.dec_deg?.to_radians();
        let (sd, cd) = dec.sin_cos();
        let (sr, cr) = ra.sin_cos();
        let d = self.distance_pc;
        Some(((d * cd * cr) as f32, (d * sd) as f32, (d * cd * sr) as f32))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Exoplanet {
    pub name: String,
    pub au: Option<f64>,
    pub period_days: Option<f64>,
    pub radius_earth: Option<f64>,
    #[serde(default)]
    pub mass_earth: Option<f64>,
    #[serde(default)]
    pub eccentricity: Option<f64>,
    pub equilibrium_kelvin: Option<f64>,
    pub method: String,
    pub discovered: Option<u16>,
}

/// Historical NASA/JPL CNEOS fireball & bolide airburst detection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FireballEvent {
    pub utc: u64,
    pub location: Option<(f64, f64)>,
    pub altitude_km: Option<f64>,
    pub radiated_gj: Option<f64>,
    pub impact_kt: Option<f64>,
    pub velocity_kms: Option<f64>,
    pub vel_ecef: Option<[f64; 3]>,
}

/// Natural-color Earth frames from NASA DSCOVR EPIC; kept in memory only.
#[derive(Clone, Debug)]
pub struct EarthContactSheet {
    pub frames: Vec<EarthExposure>,
    pub expected: usize,
}

#[derive(Clone, Debug)]
pub struct EarthExposure {
    pub taken: u64,
    pub latitude: f64,
    pub longitude: f64,
    pub spacecraft_km: f64,
    pub sun_au: Option<f64>,
    pub sev_deg: Option<f64>,
    pub lunar_km: Option<f64>,
    pub caption: String,
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
    pub fingerprint: u64,
}

/// NOAA SWPC OVATION geographic auroral forecast on a 360x181 1-degree grid.
#[derive(Clone, Debug, PartialEq)]
pub struct AuroraForecast {
    pub observed: u64,
    pub valid: u64,
    pub grid: Vec<u8>,
    pub fingerprint: u64,
    pub peaks: [u8; 2],
    pub edge: [[u8; Self::WIDTH]; 2],
    pub edge_min: [u8; 2],
    pub area_mkm2: [f32; 2],
}

impl AuroraForecast {
    pub const WIDTH: usize = 360;
    pub const HEIGHT: usize = 181;
    pub const CELLS: usize = Self::WIDTH * Self::HEIGHT;
    pub const EDGE_THRESHOLD: u8 = 10;
    pub const NO_EDGE: u8 = u8::MAX;

    pub fn new(observed: u64, valid: u64, grid: Vec<u8>) -> Self {
        assert_eq!(grid.len(), Self::CELLS, "OVATION grid must be 360x181");
        let fingerprint = aurora_fingerprint(observed, valid, &grid);
        let metrics = aurora_metrics(&grid);
        Self {
            observed,
            valid,
            grid,
            fingerprint,
            peaks: metrics.peaks,
            edge: metrics.edge,
            edge_min: metrics.edge_min,
            area_mkm2: metrics.area_mkm2,
        }
    }

    pub fn at(&self, lon: i32, lat: i32) -> f32 {
        let x = lon.rem_euclid(Self::WIDTH as i32) as usize;
        let y = (lat.clamp(-90, 90) + 90) as usize;
        self.grid.get(y * Self::WIDTH + x).copied().unwrap_or(0) as f32
    }

    pub fn sample(&self, lon: f32, lat: f32) -> f32 {
        let lon = lon.rem_euclid(Self::WIDTH as f32);
        let lat = lat.clamp(-90.0, 90.0);
        let x0 = lon.floor() as i32;
        let y0 = lat.floor() as i32;
        let tx = lon - x0 as f32;
        let ty = lat - y0 as f32;
        let a = self.at(x0, y0) * (1.0 - tx) + self.at(x0 + 1, y0) * tx;
        let b = self.at(x0, y0 + 1) * (1.0 - tx) + self.at(x0 + 1, y0 + 1) * tx;
        a * (1.0 - ty) + b * ty
    }
}

struct AuroraMetrics {
    peaks: [u8; 2],
    edge: [[u8; AuroraForecast::WIDTH]; 2],
    edge_min: [u8; 2],
    area_mkm2: [f32; 2],
}

fn fnv1a_extend(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn aurora_fingerprint(observed: u64, valid: u64, grid: &[u8]) -> u64 {
    let hash = fnv1a_extend(0xcbf2_9ce4_8422_2325_u64, &observed.to_le_bytes());
    let hash = fnv1a_extend(hash, &valid.to_le_bytes());
    fnv1a_extend(hash, grid)
}

fn aurora_metrics(grid: &[u8]) -> AuroraMetrics {
    let mut peaks = [0u8; 2];
    let mut edge = [[AuroraForecast::NO_EDGE; AuroraForecast::WIDTH]; 2];
    let mut area = [0.0f64; 2];
    let unit_mkm2 = (crate::orbit::EARTH_KM * std::f64::consts::PI / 180.0).powi(2) * 1e-6;
    for (y, row) in grid.chunks(AuroraForecast::WIDTH).enumerate() {
        let lat = y as i32 - 90;
        let hemi = usize::from(lat < 0);
        let abs_lat = lat.unsigned_abs() as u8;
        let cell_area = unit_mkm2 * f64::from(lat).to_radians().cos().max(0.0);
        for (lon, &val) in row.iter().enumerate() {
            peaks[hemi] = peaks[hemi].max(val);
            if val >= AuroraForecast::EDGE_THRESHOLD {
                edge[hemi][lon] = edge[hemi][lon].min(abs_lat);
                area[hemi] += cell_area;
            }
        }
    }
    let no_edge = AuroraForecast::NO_EDGE;
    let edge_min = edge.map(|row| row.into_iter().min().unwrap_or(no_edge));
    AuroraMetrics {
        peaks,
        edge,
        edge_min,
        area_mkm2: [area[0] as f32, area[1] as f32],
    }
}

/// Extensible typed report payload for next-generation observatories and local
/// collectors, keeping `Snapshot::has_observations` flat (`CCN <= 10`).
#[derive(Clone, Debug)]
pub enum ExtPayload {
    Empty,
    Sockets(Arc<crate::providers::sockets::SocketSnapshot>),
    NetRecon(Arc<crate::providers::net_recon::NetReconReport>),
    PodForge(Arc<crate::providers::containers::PodForgeSnapshot>),
    LanReef(Arc<crate::providers::lan::LanSnapshot>),
    TraceLab(Arc<crate::providers::trace_lab::TraceLabSnapshot>),
    LogRadar(Arc<crate::providers::log_radar::LogRadarSnapshot>),
    BgpStorm(Arc<crate::providers::bgp::BgpStormSnapshot>),
    PatchGravity(Arc<crate::providers::kev::PatchGravitySnapshot>),
    TorMesh(Arc<crate::providers::tor_mesh::TorMeshSnapshot>),
    CtFrontier(Arc<crate::providers::ct_logs::CtFrontierSnapshot>),
    Mempool(Arc<crate::providers::mempool::MempoolSnapshot>),
    Ooni(Arc<crate::providers::ooni::OoniSnapshot>),
    ClockOrrery(Arc<crate::providers::clock_orrery::ClockOrrerySnapshot>),
    Cosmic(Arc<crate::providers::cosmic::CosmicSnapshot>),
    Harbor(Arc<crate::providers::harbor::HarborSnapshot>),
    OceanCargo(Arc<crate::providers::ocean_ais::OceanSnapshot>),
    Gamma(Arc<crate::providers::gamma::GammaSnapshot>),
    RfFoundry(Arc<crate::providers::rf_sdr::RfFoundrySnapshot>),
    Dsn(Arc<crate::providers::dsn::DsnSnapshot>),
    Fleet(Arc<crate::providers::fleet::FleetSnapshot>),
    Whodis(Arc<crate::providers::whodis::WhodisDossier>),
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
    /// NOAA SWPC OVATION geographic aurora grid; kept in memory only.
    #[serde(skip)]
    pub aurora: Option<Arc<AuroraForecast>>,
    /// NASA DSCOVR EPIC full-disk Earth photographs; kept in memory only.
    #[serde(skip)]
    pub earth_epic: Option<Arc<EarthContactSheet>>,
    /// NOAA SWPC D-RAP HF absorption grid; kept in memory only.
    #[serde(skip)]
    pub drap: Option<Arc<DrapReport>>,
    /// NASA/JPL CNEOS historical bolide archive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fireballs: Option<Arc<Vec<FireballEvent>>>,
    /// NASA Exoplanet Archive confirmed nearby planetary systems (`<= 15 pc`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exoplanets: Option<Arc<ExoplanetCatalog>>,
    /// NASA/JPL SBDB close-approach catalog (next 21d, `<= 0.05 AU`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flyby: Option<Arc<crate::providers::FlybyCatalog>>,
    /// USGS Geomagnetism 1-minute ground observatory array (`CMO`, `BOU`, `TUC`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magnetometer: Option<Arc<crate::providers::MagnetometerArray>>,
    /// USNO/IERS Bulletin A Earth orientation & polar motion records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earth_rotation: Option<Arc<[crate::providers::EarthRotationDay]>>,
    /// NOAA NDBC/NCEI DART deep-ocean tsunami bottom-pressure array.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dart: Option<Arc<crate::providers::DartArray>>,
    /// Global 00Z/12Z upper-air radiosonde soundings (IEM RAOB / NOAA IGRA 2.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sounding: Option<Arc<crate::providers::SoundingCatalog>>,
    /// NOAA AOML Global Drifter Program hourly ocean drifters (live SBD / 2012 Atlantic).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drifters: Option<Arc<crate::providers::DrifterArray>>,
    /// Extensible typed report payload for Wave 2+ channels (in-memory only).
    #[serde(skip)]
    pub ext: Option<Arc<ExtPayload>>,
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
        self.has_geo_reports()
            || self.has_infra_reports()
            || self.has_space_reports()
            || self.has_geospace_reports()
            || self.ext.is_some()
    }

    fn has_space_reports(&self) -> bool {
        self.aurora.is_some()
            || self.earth_epic.is_some()
            || self.drap.is_some()
            || self.fireballs.is_some()
            || self.exoplanets.is_some()
    }

    fn has_geospace_reports(&self) -> bool {
        self.flyby.is_some()
            || self.magnetometer.is_some()
            || self.earth_rotation.is_some()
            || self.dart.is_some()
            || self.sounding.is_some()
            || self.drifters.is_some()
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

    #[test]
    fn aurora_forecast_derives_metrics_wraps_lon_and_skips_serde() {
        let mut grid = vec![0u8; AuroraForecast::CELLS];
        let idx = |lon: usize, lat: i32| (lat + 90) as usize * AuroraForecast::WIDTH + lon;
        // Below-threshold cell should count for peak only, not edge or area.
        grid[idx(10, 50)] = 9;
        // North: lon=0 lat=60 (val 20) and lat=70 (val 40) -> edge=60, peak=40.
        grid[idx(0, 60)] = 20;
        grid[idx(0, 70)] = 40;
        // North antimeridian neighbor at lon=359 lat=60 (val 30).
        grid[idx(359, 60)] = 30;
        // South: lon=120 lat=-65 (val 55).
        grid[idx(120, -65)] = 55;

        let forecast = AuroraForecast::new(1_700_000_000, 1_700_003_600, grid.clone());
        assert_eq!(forecast.peaks, [40, 55]);
        assert_eq!(forecast.edge[0][10], AuroraForecast::NO_EDGE);
        assert_eq!(forecast.edge[0][0], 60);
        assert_eq!(forecast.edge[0][359], 60);
        assert_eq!(forecast.edge[1][120], 65);
        assert_eq!(forecast.edge_min, [60, 65]);

        let unit = (crate::orbit::EARTH_KM * std::f64::consts::PI / 180.0).powi(2) * 1e-6;
        let cos_deg = |deg: f64| deg.to_radians().cos();
        let expected_n = (unit * (2.0 * cos_deg(60.0) + cos_deg(70.0))) as f32;
        let expected_s = (unit * cos_deg(65.0)) as f32;
        assert!((forecast.area_mkm2[0] - expected_n).abs() < 1e-5);
        assert!((forecast.area_mkm2[1] - expected_s).abs() < 1e-5);

        assert_eq!(forecast.at(-1, 60), 30.0);
        assert_eq!(forecast.at(360, 60), 20.0);
        assert_eq!(forecast.at(0, 120), 0.0);
        assert_eq!(forecast.sample(-0.5, 60.0), 25.0);
        assert_eq!(forecast.sample(359.5, 60.0), 25.0);
        assert_eq!(forecast.sample(120.0, -95.0), 0.0);

        let same = AuroraForecast::new(1_700_000_000, 1_700_003_600, grid.clone());
        assert_eq!(forecast.fingerprint, same.fingerprint);
        let shifted = AuroraForecast::new(1_700_000_000, 1_700_003_660, grid);
        assert_ne!(forecast.fingerprint, shifted.fingerprint);

        let empty = AuroraForecast::new(10, 20, vec![0; AuroraForecast::CELLS]);
        assert_eq!(empty.peaks, [0, 0]);
        assert_eq!(empty.edge_min, [AuroraForecast::NO_EDGE; 2]);
        assert_eq!(empty.area_mkm2, [0.0, 0.0]);

        let snap = Snapshot {
            aurora: Some(Arc::new(forecast)),
            ..Snapshot::default()
        };
        assert!(snap.has_observations());
        let json = serde_json::to_string(&snap).unwrap();
        assert!(!json.contains("aurora"));
        let decoded: Snapshot = serde_json::from_str(&json).unwrap();
        assert!(decoded.aurora.is_none());
    }
}
