//! Fintraffic Digitraffic Class A reports; observed in-session tracks only.
use super::ocean_ais::{
    Collection, Coordinate, Fix, OceanSnapshot, Row, Vessel, class, collection, vessel_name,
};
use serde::Deserialize;
use sgp4::chrono::DateTime;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Mutex, OnceLock},
    time::Duration,
};

pub const URL: &str = "https://www.digitraffic.fi/en/marine-traffic/";
pub const SOURCE: &str = "FINTRAFFIC DIGITRAFFIC / FINNISH AIS";
pub(super) const POSITIONS: &str = "https://meri.digitraffic.fi/api/ais/v1/locations";
pub(super) const VESSELS: &str = "https://meri.digitraffic.fi/api/ais/v1/vessels";
const MEMORY: i64 = 30 * 60;
const FRESH: i64 = 12 * 60;
const BREAK: i64 = 5 * 60;
const MAX_DIM: u16 = 500;

type Packet = Collection<Feature>;
#[derive(Deserialize)]
struct Feature {
    geometry: Point,
    properties: Report,
}
#[derive(Deserialize)]
struct Point {
    #[serde(rename = "type")]
    shape: String,
    coordinates: Coordinate,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    mmsi: u32,
    timestamp_external: Option<i64>,
    sog: Option<f32>,
    cog: Option<f32>,
    heading: Option<f32>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Metadata {
    mmsi: u32,
    pub(super) ship_type: Option<u8>,
    pub(super) name: Option<String>,
    pub(super) destination: Option<String>,
    pub(super) timestamp: Option<i64>,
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

fn metadata_stamp(m: &Metadata) -> i64 {
    m.timestamp.unwrap_or(i64::MIN)
}

pub(super) fn raw_metadata_table(
    rows: impl IntoIterator<Item = Metadata>,
) -> Option<BTreeMap<u32, Metadata>> {
    let mut table = BTreeMap::new();
    for row in rows {
        if !(100_000_000..=999_999_999).contains(&row.mmsi) {
            continue;
        }
        let newer = table
            .get(&row.mmsi)
            .is_none_or(|old| metadata_stamp(old) <= metadata_stamp(&row));
        if newer {
            table.insert(row.mmsi, row);
        }
    }
    (!table.is_empty()).then_some(table)
}

pub(super) fn raw_metadata(bytes: &[u8]) -> Option<BTreeMap<u32, Metadata>> {
    if let Ok(rows) = serde_json::from_slice::<Vec<Metadata>>(bytes) {
        return raw_metadata_table(rows);
    }
    let rows: Vec<Row<Metadata>> = serde_json::from_slice(bytes).ok()?;
    raw_metadata_table(rows.into_iter().filter_map(Row::valid))
}

fn classified(mut table: BTreeMap<u32, Metadata>) -> Option<BTreeMap<u32, Metadata>> {
    table.retain(|_, m| m.ship_type.and_then(class).is_some());
    (!table.is_empty()).then_some(table)
}

fn metadata(bytes: &[u8]) -> Option<BTreeMap<u32, Metadata>> {
    classified(raw_metadata(bytes)?)
}

fn metadata_table(rows: impl IntoIterator<Item = Metadata>) -> Option<BTreeMap<u32, Metadata>> {
    classified(raw_metadata_table(rows)?)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Position {
    pub(super) mmsi: u32,
    pub(super) reported_at: i64,
    pub(super) speed_kt: Option<f32>,
    pub(super) course_deg: Option<f32>,
    pub(super) heading_deg: Option<f32>,
    pub(super) latest: Fix,
}

pub(super) fn is_fresh(now: i64, time: i64) -> bool {
    (-60..=FRESH).contains(&now.saturating_sub(time))
}

fn position_report(f: Feature, now: i64) -> Option<Position> {
    let p = f.properties;
    let report = p.timestamp_external?.div_euclid(1000);
    if f.geometry.shape != "Point"
        || !(100_000_000..=999_999_999).contains(&p.mmsi)
        || !is_fresh(now, report)
    {
        return None;
    }
    Some(Position {
        mmsi: p.mmsi,
        reported_at: report,
        speed_kt: p.sog.filter(|v| (0. ..102.3).contains(v)),
        course_deg: p.cog.filter(|v| (0. ..360.).contains(v)),
        heading_deg: p.heading.filter(|v| (0. ..360.).contains(v)),
        latest: f.geometry.coordinates.0?,
    })
}

fn packet_positions(p: Packet, now: i64) -> Option<(i64, Vec<Position>)> {
    let update = DateTime::parse_from_rfc3339(p.updated.as_deref()?)
        .ok()?
        .timestamp();
    if p.kind != "FeatureCollection" || !is_fresh(now, update) {
        return None;
    }
    let reports = p
        .features
        .into_iter()
        .filter_map(|feature| position_report(feature, now))
        .collect();
    Some((update, reports))
}

pub(super) fn positions(bytes: &[u8], now: i64) -> Option<(i64, Vec<Position>)> {
    packet_positions(collection(bytes)?, now)
}

fn ais_position(p: Position, table: &BTreeMap<u32, Metadata>) -> Option<Vessel> {
    let m = table.get(&p.mmsi)?;
    Some(Vessel {
        mmsi: p.mmsi,
        name: vessel_name(m.name.as_deref(), p.mmsi),
        class: class(m.ship_type?)?,
        reported_at: p.reported_at,
        speed_kt: p.speed_kt,
        course_deg: p.course_deg,
        heading_deg: p.heading_deg,
        length_m: m.length(),
        trail: Vec::new(),
        latest: p.latest,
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
    p: Packet,
    table: &BTreeMap<u32, Metadata>,
    tracks: &mut Tracks,
    now: i64,
) -> Option<OceanSnapshot> {
    let (update, reports) = packet_positions(p, now)?;
    prune(tracks, now);
    let mut vessels = BTreeMap::<u32, Vessel>::new();
    for report in reports {
        if let Some(v) = ais_position(report, table)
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
pub(super) fn read(agent: &ureq::Agent, url: &str) -> Option<Vec<u8>> {
    agent
        .get(url)
        .header("Digitraffic-User", "Cybercenter/1.11")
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
    apply(collection(&bytes)?, meta, tracks, super::now() as i64)
}
const FIXTURE_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/baltic-capture.json.zlib"));
pub fn demo() -> &'static OceanSnapshot {
    static DEMO: OnceLock<OceanSnapshot> = OnceLock::new();
    DEMO.get_or_init(|| {
        #[derive(Deserialize)]
        struct Capture {
            vessels: Vec<Metadata>,
            packets: Vec<Packet>,
        }
        let raw = crate::asset_codec::inflate_zlib(FIXTURE_ZLIB);
        let data: Capture = serde_json::from_slice(&raw).expect("Baltic replay fixture");
        let meta = metadata_table(data.vessels).unwrap();
        let mut tracks = Tracks::new();
        let mut latest = None;
        for packet in data.packets {
            let as_of = DateTime::parse_from_rfc3339(packet.updated.as_deref().unwrap())
                .unwrap()
                .timestamp();
            latest = apply(packet, &meta, &mut tracks, as_of);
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
    fn nullable_fields_decode_without_row_recovery() {
        let rows = br#"[{"mmsi":123456789,"shipType":null},{"mmsi":123456790}]"#;
        let meta: Vec<Metadata> = serde_json::from_slice(rows).unwrap();
        assert!(metadata_table(meta).is_none());
        let row = br#"{"geometry":{"type":"Point","coordinates":null},
                      "properties":{"mmsi":123456789,"timestampExternal":null}}"#;
        let feature: Feature = serde_json::from_slice(row).unwrap();
        assert!(feature.geometry.coordinates.0.is_none());
        assert!(feature.properties.timestamp_external.is_none());
    }

    #[test]
    fn malformed_rows_keep_valid_vessels_and_positions() {
        let table = metadata(
            br#"[
            {"mmsi":"bad","shipType":80},
            {"mmsi":123456789,"shipType":70,"name":"Test"}
        ]"#,
        )
        .unwrap();
        let packet = collection(
            br#"{
            "type":"FeatureCollection","dataUpdatedTime":"2025-01-15T00:00:00Z",
            "features":[null, {},
                {"geometry":{"type":"Point","coordinates":[24,60,5]},
                 "properties":{"mmsi":123456789,"timestampExternal":1736899200000}},
                {"geometry":{"type":"Point","coordinates":["bad",60]},
                 "properties":{"mmsi":123456789,"timestampExternal":1736899201000}}
            ]
        }"#,
        )
        .unwrap();
        let snap = apply(packet, &table, &mut Tracks::new(), 1_736_899_201).unwrap();
        assert_eq!(snap.vessels.len(), 1);
        assert_eq!(snap.vessels[0].name, "Test");
        assert_eq!(snap.vessels[0].latest, Fix { lon: 24., lat: 60. });
    }

    #[test]
    fn raw_metadata_keeps_valid_mmsi_and_latest_timestamp() {
        let table = raw_metadata(
            br#"[
            {"mmsi":99,"shipType":70,"timestamp":1000},
            {"mmsi":123456789,"shipType":36,"name":"Old","timestamp":1000},
            {"mmsi":123456789,"shipType":36,"name":"New","destination":"FIHEL","timestamp":2000}
        ]"#,
        )
        .unwrap();
        assert_eq!(table.len(), 1);
        let row = table.get(&123_456_789).unwrap();
        assert_eq!(row.name.as_deref(), Some("New"));
        assert_eq!(row.destination.as_deref(), Some("FIHEL"));
        assert!(metadata(br#"[{"mmsi":123456789,"shipType":36}]"#).is_none());
    }

    #[test]
    fn positions_require_fresh_collection_and_reports() {
        let bytes = br#"{
            "type":"FeatureCollection","dataUpdatedTime":"2025-01-15T00:00:00Z",
            "features":[
                {"geometry":{"type":"Point","coordinates":[24,60]},
                 "properties":{"mmsi":123456789,"timestampExternal":1736899200000,"sog":8.0,"cog":90.0}},
                {"geometry":{"type":"Point","coordinates":[24,60]},
                 "properties":{"mmsi":123456790,"timestampExternal":1736890000000}}
            ]
        }"#;
        let (as_of, rows) = positions(bytes, 1_736_899_200).unwrap();
        assert_eq!(as_of, 1_736_899_200);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].mmsi, 123_456_789);
        assert!(positions(bytes, 1_736_899_200 + FRESH + 61).is_none());
    }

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
