//! Public, commercial AIS reports from Kystverket / Kystdatahuset.
//! A receiver footprint, not a registry, global inventory, or navigation aid.

use serde::Deserialize;
use sgp4::chrono::{DateTime, NaiveDateTime};
use std::{collections::BTreeMap, time::Duration};

pub const URL: &str = "https://kystdatahuset.kystverket.no/ws/api/ais/realtime/geojson";
pub const SOURCE: &str = "KYSTVERKET / NORWEGIAN AIS NETWORK";
const MAX_REPORT_AGE: i64 = 12 * 60;
const BODY_LIMIT: u64 = 12 * 1024 * 1024;
const DEMO_AS_OF: i64 = 1_797_672_690;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Class {
    Cargo,
    Tanker,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fix {
    pub lat: f32,
    pub lon: f32,
}

#[derive(Clone, Debug)]
pub struct Vessel {
    pub mmsi: u32,
    pub name: String,
    pub class: Class,
    pub reported_at: i64,
    pub speed_kt: Option<f32>,
    pub course_deg: Option<f32>,
    pub heading_deg: Option<f32>,
    pub length_m: Option<u16>,
    // Provider's recent fixes, oldest to latest; gaps remain explicit.
    pub trail: Vec<Option<Fix>>,
    pub latest: Fix,
}

#[derive(Clone, Debug)]
pub struct OceanSnapshot {
    pub as_of: i64,
    pub archive: bool,
    pub vessels: Vec<Vessel>,
}

#[derive(Deserialize)]
struct Collection {
    #[serde(rename = "type")]
    kind: String,
    features: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct Feature {
    geometry: Geometry,
    properties: Properties,
}

#[derive(Deserialize)]
struct Geometry {
    #[serde(rename = "type")]
    kind: String,
    coordinates: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct Properties {
    mmsi: u32,
    ship_type: u8,
    date_time_utc: String,
    #[serde(default)]
    ship_name: Option<String>,
    #[serde(default)]
    speed: Option<f32>,
    #[serde(default)]
    cog: Option<f32>,
    #[serde(default)]
    true_heading: Option<f32>,
    #[serde(default)]
    length: Option<f32>,
}

pub(super) fn fix(v: &serde_json::Value) -> Option<Fix> {
    let a = v.as_array()?;
    let lon = a.first()?.as_f64()?;
    let lat = a.get(1)?.as_f64()?;
    ((-180. ..=180.).contains(&lon) && (-90. ..=90.).contains(&lat)).then_some(Fix {
        lon: lon as f32,
        lat: lat as f32,
    })
}

fn utc(input: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(input)
        .map(|x| x.timestamp())
        .ok()
        .or_else(|| {
            NaiveDateTime::parse_from_str(input, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|x| x.and_utc().timestamp())
        })
}

pub(super) fn vessel_name(name: Option<&str>, mmsi: u32) -> String {
    let s: String = name
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || " .-_'".contains(*c))
        .take(35)
        .collect();
    if s.is_empty() {
        format!("MMSI {mmsi}")
    } else {
        s
    }
}

pub(super) fn class(n: u8) -> Option<Class> {
    match n {
        70..=79 => Some(Class::Cargo),
        80..=89 => Some(Class::Tanker),
        _ => None,
    }
}

fn normalized(p: Properties, coordinates: &[serde_json::Value], clock: i64) -> Option<Vessel> {
    let class = class(p.ship_type)?;
    if !(100_000_000..=999_999_999).contains(&p.mmsi) {
        return None;
    }
    let reported_at = utc(&p.date_time_utc)?;
    if !(-60..=MAX_REPORT_AGE).contains(&clock.saturating_sub(reported_at)) {
        return None;
    }
    let latest = fix(coordinates.last()?)?;
    let trail = coordinates[coordinates.len().saturating_sub(160)..]
        .iter()
        .map(fix)
        .collect();
    Some(Vessel {
        name: vessel_name(p.ship_name.as_deref(), p.mmsi),
        mmsi: p.mmsi,
        class,
        reported_at,
        latest,
        trail,
        speed_kt: p.speed.filter(|x| (0. ..102.3).contains(x)),
        course_deg: p.cog.filter(|x| (0. ..360.).contains(x)),
        heading_deg: p.true_heading.filter(|x| (0. ..360.).contains(x)),
        length_m: p
            .length
            .filter(|x| (1. ..=500.).contains(x))
            .map(|x| x.round() as u16),
    })
}

pub fn parse(bytes: &[u8], as_of: i64, archive: bool) -> Option<OceanSnapshot> {
    let c: Collection = serde_json::from_slice(bytes).ok()?;
    if c.kind != "FeatureCollection" {
        return None;
    }
    let rows = c.features.into_iter().filter_map(|v| {
        let f: Feature = serde_json::from_value(v).ok()?;
        if f.geometry.kind != "LineString" {
            return None;
        }
        normalized(f.properties, &f.geometry.coordinates, as_of)
    });
    let mut by_id = BTreeMap::<u32, Vessel>::new();
    for v in rows {
        if by_id
            .get(&v.mmsi)
            .is_none_or(|old| old.reported_at < v.reported_at)
        {
            by_id.insert(v.mmsi, v);
        }
    }
    Some(OceanSnapshot {
        as_of,
        archive,
        vessels: by_id.into_values().collect(),
    })
}

pub fn fetch(agent: &ureq::Agent, as_of: i64) -> Option<OceanSnapshot> {
    fetch_from(agent, URL, as_of)
}

fn fetch_from(agent: &ureq::Agent, url: &str, as_of: i64) -> Option<OceanSnapshot> {
    let mut response = agent
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(18)))
        .build()
        .call()
        .ok()?;
    let data = response
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_to_vec()
        .ok()?;
    parse(&data, as_of, false)
}

pub fn demo() -> &'static OceanSnapshot {
    static DEMO: std::sync::OnceLock<OceanSnapshot> = std::sync::OnceLock::new();
    DEMO.get_or_init(|| {
        parse(
            include_bytes!("fixtures/ocean_ais/kystverket-cargo.json"),
            DEMO_AS_OF,
            true,
        )
        .expect("pinned Kystverket commercial snapshot")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commercial_geojson_enters_the_live_http_path() {
        use crate::providers::tests::accept_deadline;
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/positions", listener.local_addr().unwrap());
        let body = include_str!("fixtures/ocean_ais/kystverket-cargo.json");
        let worker = std::thread::spawn(move || {
            let mut stream = accept_deadline(listener).expect("request");
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let result = fetch_from(&agent, &url, DEMO_AS_OF).unwrap();
        assert!(!result.archive);
        assert_eq!(result.vessels.len(), demo().vessels.len());
        worker.join().unwrap();
    }

    #[test]
    fn source_fixture_is_not_simulated_and_has_both_classes() {
        let d = demo();
        assert!(d.archive && d.vessels.len() >= 12);
        assert!(d.vessels.iter().any(|v| v.class == Class::Cargo));
        assert!(d.vessels.iter().any(|v| v.class == Class::Tanker));
        assert!(
            d.vessels
                .iter()
                .all(|v| v.trail.last().copied().flatten() == Some(v.latest))
        );
    }

    #[test]
    fn drops_noncommercial_and_bad_latest_skips_missing_units() {
        let mut v = serde_json::json!({
            "geometry":{"type":"LineString","coordinates":[[10.0,60.0],null,[10.4,60.4]]},
            "properties":{"mmsi":123456789,"ship_type":70,"date_time_utc":"2026-12-19T09:30:00.000","ship_name":"A\u{001b}B","speed":102.3,"cog":360.0,"true_heading":511.0,"length":0}
        });
        let clock = utc("2026-12-19T09:31:00Z").unwrap();
        let convert = |v: &serde_json::Value, t| {
            parse(
                &serde_json::to_vec(
                    &serde_json::json!({"type":"FeatureCollection","features":[v]}),
                )
                .unwrap(),
                t,
                false,
            )
            .unwrap()
        };
        let snap = convert(&v, clock);
        let report = &snap.vessels[0];
        assert_eq!(
            ("AB", None, None, None, None),
            (
                report.name.as_str(),
                report.speed_kt,
                report.course_deg,
                report.heading_deg,
                report.trail[1]
            )
        );
        assert!(convert(&v, clock + 900).vessels.is_empty());
        v["properties"]["ship_type"] = 35.into();
        assert!(convert(&v, clock).vessels.is_empty());
        v["properties"]["ship_type"] = 80.into();
        v["geometry"]["coordinates"][2][0] = 181.into();
        assert!(convert(&v, clock).vessels.is_empty());
    }
}

pub const NOAA_START: i64 = 1_736_899_200;
pub const REPLAY_MINUTES: usize = 21;

#[derive(Deserialize)]
struct UsRecord {
    region: usize,
    name: String,
    mmsi: u32,
    ship_type: u8,
    fixes: Vec<(String, f32, f32, f32, f32)>,
}

fn us_fix(text: &str, lon: f32, lat: f32, start: i64) -> Option<(i64, Fix)> {
    let t = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
        .ok()?
        .and_utc()
        .timestamp();
    ((start..=start + 1200).contains(&t)
        && (-180. ..=180.).contains(&lon)
        && (-90. ..=90.).contains(&lat))
    .then_some((t, Fix { lat, lon }))
}

fn us_vessel(r: &UsRecord, end: i64) -> Option<Vessel> {
    let start = NOAA_START;
    let fixes: Vec<_> = r
        .fixes
        .iter()
        .filter_map(|(s, x, y, sog, cog)| {
            let (t, p) = us_fix(s, *x, *y, start)?;
            (t <= end).then_some((t, p, *sog, *cog))
        })
        .collect();
    let &(reported_at, latest, sog, cog) = fixes.last()?;
    if end - reported_at > 180 {
        return None;
    }
    let p = Properties {
        mmsi: r.mmsi,
        ship_type: r.ship_type,
        date_time_utc: String::new(),
        ship_name: Some(r.name.clone()),
        speed: None,
        cog: None,
        true_heading: None,
        length: None,
    };
    let mut trail = Vec::with_capacity(fixes.len() * 2);
    let mut last = reported_at;
    for (t, p, _, _) in fixes {
        if t - last > 180 {
            trail.push(None);
        }
        trail.push(Some(p));
        last = t;
    }
    Some(Vessel {
        mmsi: r.mmsi,
        name: vessel_name(p.ship_name.as_deref(), p.mmsi),
        class: class(r.ship_type)?,
        reported_at,
        latest,
        trail,
        speed_kt: (0. ..102.3).contains(&sog).then_some(sog),
        course_deg: (0. ..360.).contains(&cog).then_some(cog),
        heading_deg: None,
        length_m: None,
    })
}

pub fn noaa(region: usize, minute: usize) -> &'static OceanSnapshot {
    static DATA: std::sync::OnceLock<[[OceanSnapshot; REPLAY_MINUTES]; 2]> =
        std::sync::OnceLock::new();
    let d = DATA.get_or_init(|| {
        let rows: Vec<UsRecord> =
            serde_json::from_str(include_str!("fixtures/ocean_ais/noaa-20250115.json"))
                .expect("pinned NOAA slice");
        std::array::from_fn(|region| {
            std::array::from_fn(|minute| {
                let as_of = NOAA_START + minute as i64 * 60;
                OceanSnapshot {
                    as_of,
                    archive: true,
                    vessels: rows
                        .iter()
                        .filter(|r| r.region == region)
                        .filter_map(|r| us_vessel(r, as_of))
                        .collect(),
                }
            })
        })
    });
    &d[region.min(1)][minute.min(REPLAY_MINUTES - 1)]
}

#[cfg(test)]
mod replay_tests {
    use super::*;
    #[test]
    fn archive_uses_only_fixes_already_observed_and_has_both_regions() {
        assert_eq!(utc("2025-01-15T00:00:00Z"), Some(NOAA_START));
        for region in 0..2 {
            let s = noaa(region, 20);
            assert!(s.vessels.len() >= 8);
            assert!(
                s.vessels
                    .iter()
                    .all(|v| v.reported_at <= s.as_of && v.speed_kt.is_some())
            );
            assert!(s.vessels.iter().any(|v| v.trail.len() > 5));
        }
    }
}
