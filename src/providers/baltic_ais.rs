//! Fintraffic Digitraffic Class A reports; observed in-session tracks only.
use super::ocean_ais::{Fix, OceanSnapshot, Vessel, class, fix, vessel_name};
use serde::Deserialize;
use sgp4::chrono::DateTime;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Mutex, OnceLock},
    time::Duration,
};

pub const URL: &str = "https://www.digitraffic.fi/en/marine-traffic/";
pub const SOURCE: &str = "FINTRAFFIC DIGITRAFFIC / FINNISH AIS";
const POSITIONS: &str = "https://meri.digitraffic.fi/api/ais/v1/locations";
const VESSELS: &str = "https://meri.digitraffic.fi/api/ais/v1/vessels";
const MEMORY: i64 = 30 * 60;
const FRESH: i64 = 12 * 60;
const BREAK: i64 = 5 * 60;
const MAX_DIM: u16 = 500;

#[derive(Deserialize)]
struct Packet {
    #[serde(rename = "type")]
    shape: String,
    #[serde(rename = "dataUpdatedTime")]
    updated: String,
    features: Vec<serde_json::Value>,
}
#[derive(Deserialize)]
struct Feature {
    geometry: Point,
    properties: Report,
}
#[derive(Deserialize)]
struct Point {
    #[serde(rename = "type")]
    shape: String,
    coordinates: serde_json::Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    mmsi: u32,
    timestamp_external: i64,
    sog: Option<f32>,
    cog: Option<f32>,
    heading: Option<f32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    mmsi: u32,
    ship_type: u8,
    name: Option<String>,
    reference_point_a: Option<u16>,
    reference_point_b: Option<u16>,
}
impl Metadata {
    fn length(&self) -> Option<u16> {
        let sum = self
            .reference_point_a?
            .checked_add(self.reference_point_b?)?;
        (1..=MAX_DIM).contains(&sum).then_some(sum)
    }
}
fn metadata(bytes: &[u8]) -> Option<BTreeMap<u32, Metadata>> {
    let raw = serde_json::from_slice::<Vec<serde_json::Value>>(bytes).ok()?;
    let table: BTreeMap<_, _> = raw
        .into_iter()
        .filter_map(|v| serde_json::from_value::<Metadata>(v).ok())
        .filter(|m| class(m.ship_type).is_some())
        .map(|m| (m.mmsi, m))
        .collect();
    (!table.is_empty()).then_some(table)
}
fn ais_position(
    value: serde_json::Value,
    table: &BTreeMap<u32, Metadata>,
    now: i64,
) -> Option<Vessel> {
    let f = serde_json::from_value::<Feature>(value).ok()?;
    let p = f.properties;
    let m = table.get(&p.mmsi)?;
    let report = p.timestamp_external.div_euclid(1000);
    if f.geometry.shape != "Point"
        || !(100_000_000..=999_999_999).contains(&p.mmsi)
        || !(-60..=FRESH).contains(&now.saturating_sub(report))
    {
        return None;
    }
    Some(Vessel {
        mmsi: p.mmsi,
        name: vessel_name(m.name.as_deref(), p.mmsi),
        class: class(m.ship_type)?,
        reported_at: report,
        speed_kt: p.sog.filter(|v| (0. ..102.3).contains(v)),
        course_deg: p.cog.filter(|v| (0. ..360.).contains(v)),
        heading_deg: p.heading.filter(|v| (0. ..360.).contains(v)),
        length_m: m.length(),
        trail: Vec::new(),
        latest: fix(&f.geometry.coordinates)?,
    })
}
type Tracks = BTreeMap<u32, VecDeque<(i64, Fix)>>;
fn history(tracks: &mut Tracks, v: &mut Vessel) -> bool {
    let points = tracks.entry(v.mmsi).or_default();
    if points.back().is_some_and(|&(time, _)| time > v.reported_at) {
        return false;
    }
    if points.back().is_none_or(|&(time, _)| v.reported_at > time) {
        points.push_back((v.reported_at, v.latest));
    } else if let Some(&(_, last)) = points.back() {
        v.latest = last;
    }
    if points.len() > 32 {
        points.pop_front();
    }
    let mut last = None;
    for &(time, fix) in points.iter() {
        if last.is_some_and(|previous| time - previous > BREAK) {
            v.trail.push(None);
        }
        v.trail.push(Some(fix));
        last = Some(time);
    }
    true
}
fn prune(tracks: &mut Tracks, now: i64) {
    tracks.retain(|_, points| {
        while points.front().is_some_and(|&(time, _)| now - time > MEMORY) {
            points.pop_front();
        }
        !points.is_empty()
    });
}
fn apply(
    bytes: &[u8],
    table: &BTreeMap<u32, Metadata>,
    tracks: &mut Tracks,
    now: i64,
) -> Option<OceanSnapshot> {
    let p: Packet = serde_json::from_slice(bytes).ok()?;
    let update = DateTime::parse_from_rfc3339(&p.updated).ok()?.timestamp();
    if p.shape != "FeatureCollection" || !(-60..=FRESH).contains(&now.saturating_sub(update)) {
        return None;
    }
    prune(tracks, now);
    let mut vessels = BTreeMap::<u32, Vessel>::new();
    for value in p.features {
        if let Some(v) = ais_position(value, table, now)
            && vessels
                .get(&v.mmsi)
                .is_none_or(|old| v.reported_at > old.reported_at)
        {
            vessels.insert(v.mmsi, v);
        }
    }
    let vessels = vessels
        .into_values()
        .filter_map(|mut v| history(tracks, &mut v).then_some(v))
        .collect();
    Some(OceanSnapshot {
        as_of: update,
        archive: false,
        vessels,
    })
}
#[derive(Default)]
struct Session {
    meta_time: i64,
    meta: BTreeMap<u32, Metadata>,
    tracks: Tracks,
}
fn read(agent: &ureq::Agent, url: &str) -> Option<Vec<u8>> {
    agent
        .get(url)
        .header("Digitraffic-User", "Cybercenter/1.10")
        .config()
        .timeout_global(Some(Duration::from_secs(18)))
        .build()
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(3 * 1024 * 1024)
        .read_to_vec()
        .ok()
}
pub fn fetch(agent: &ureq::Agent) -> Option<OceanSnapshot> {
    static SESSION: OnceLock<Mutex<Session>> = OnceLock::new();
    let mut session = SESSION.get_or_init(Mutex::default).lock().ok()?;
    let now = super::now() as i64;
    if now.saturating_sub(session.meta_time) >= 900
        && let Some(table) = read(agent, VESSELS).and_then(|b| metadata(&b))
    {
        session.meta = table;
        session.meta_time = now;
    }
    if session.meta.is_empty() || now.saturating_sub(session.meta_time) > 3600 {
        return None;
    }
    let bytes = read(agent, POSITIONS)?;
    let Session { meta, tracks, .. } = &mut *session;
    apply(&bytes, meta, tracks, super::now() as i64)
}
const FIXTURE: &[u8] = include_bytes!("fixtures/ocean_ais/baltic-capture.json");
pub fn demo() -> &'static OceanSnapshot {
    static DEMO: OnceLock<OceanSnapshot> = OnceLock::new();
    DEMO.get_or_init(|| {
        let data: serde_json::Value =
            serde_json::from_slice(FIXTURE).expect("Baltic replay fixture");
        let meta = metadata(&serde_json::to_vec(&data["vessels"]).unwrap()).unwrap();
        let mut tracks = Tracks::new();
        let mut latest = None;
        for packet in data["packets"].as_array().unwrap() {
            let as_of = DateTime::parse_from_rfc3339(packet["dataUpdatedTime"].as_str().unwrap())
                .unwrap()
                .timestamp();
            latest = apply(
                &serde_json::to_vec(packet).unwrap(),
                &meta,
                &mut tracks,
                as_of,
            );
        }
        let mut latest = latest.expect("Baltic replay requires a production packet");
        latest.archive = true;
        latest
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixture_has_real_multifix_commercial_tracks() {
        let d = demo();
        assert!(d.archive);
        assert!(d.vessels.len() >= 20);
        assert!(d.vessels.iter().filter(|v| v.trail.len() > 1).count() >= 8);
        assert!(
            d.vessels
                .iter()
                .all(|v| v.trail.last() == Some(&Some(v.latest)))
        );
    }
    #[test]
    fn tracks_reject_regression_and_do_not_connect_missing_minutes() {
        let mut v = demo().vessels[0].clone();
        let mut tracks = Tracks::new();
        v.trail.clear();
        assert!(history(&mut tracks, &mut v));
        assert_eq!(v.trail.len(), 1);
        v.trail.clear();
        v.reported_at += BREAK + 1;
        assert!(history(&mut tracks, &mut v));
        assert_eq!(v.trail.len(), 3);
        assert!(v.trail[1].is_none());
        v.trail.clear();
        v.reported_at -= 1;
        assert!(!history(&mut tracks, &mut v));
        assert!(v.trail.is_empty());
    }
}
