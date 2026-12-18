//! Bounded NASA/JPL CNEOS Fireball & Bolide Data API archive, normalized by column names.
use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::model::{FireballEvent, Snapshot};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;

const URL: &str = "https://ssd-api.jpl.nasa.gov/fireball.api?limit=80&sort=-date&vel-comp=true";
const MAX_EVENTS: usize = 80;

#[derive(Deserialize)]
struct Response {
    count: Value,
    #[serde(default)]
    fields: Vec<String>,
    #[serde(default)]
    data: Vec<Vec<Value>>,
}

#[derive(Clone, Copy)]
struct Columns {
    date: Option<usize>,
    lat: Option<usize>,
    ns: Option<usize>,
    lon: Option<usize>,
    ew: Option<usize>,
    alt: Option<usize>,
    energy: Option<usize>,
    impact_e: Option<usize>,
    vel: Option<usize>,
    vx: Option<usize>,
    vy: Option<usize>,
    vz: Option<usize>,
}

impl Columns {
    fn from_fields(fields: &[String]) -> Self {
        let pos = |k: &str| fields.iter().position(|f| f == k);
        Self {
            date: pos("date"),
            lat: pos("lat"),
            ns: pos("lat-dir"),
            lon: pos("lon"),
            ew: pos("lon-dir"),
            alt: pos("alt"),
            energy: pos("energy"),
            impact_e: pos("impact-e"),
            vel: pos("vel"),
            vx: pos("vx"),
            vy: pos("vy"),
            vz: pos("vz"),
        }
    }
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    fetch_url(agent, URL)
}

fn fetch_url(agent: &ureq::Agent, url: &str) -> Result<Acquired, FeedError> {
    let (raw, ..) = get(agent, url, 160 * 1024)?;
    let events = parse(&raw)?;
    let mut snap = snapshot(
        "fireballs",
        "NASA / JPL CNEOS",
        events.first().map_or(0, |e| e.utc),
    );
    snap.lines
        .push(format!("{} HISTORICAL CNEOS BOLIDE REPORTS", events.len()));
    snap.fireballs = Some(Arc::new(events));
    Ok(acquired(snap))
}

fn parse(raw: &str) -> Result<Vec<FireballEvent>, FeedError> {
    let p: Response =
        serde_json::from_str(raw).map_err(|_| FeedError::new("Invalid JPL CNEOS archive"))?;
    let count = p.count.as_u64().or_else(|| p.count.as_str()?.parse().ok());
    if count != Some(p.data.len() as u64) || p.data.len() > MAX_EVENTS {
        return Err(FeedError::new("Invalid JPL CNEOS archive record count"));
    }
    if p.data.is_empty() {
        return Ok(Vec::new());
    }
    let cols = Columns::from_fields(&p.fields);
    let mut events: Vec<_> = p
        .data
        .iter()
        .filter_map(|row| parse_event(row, cols))
        .collect();
    if events.is_empty() {
        return Err(FeedError::new(
            "JPL CNEOS archive has no valid event timestamps",
        ));
    }
    events.sort_by_key(|e| std::cmp::Reverse(e.utc));
    Ok(events)
}

fn parse_event(row: &[Value], c: Columns) -> Option<FireballEvent> {
    let val = |k: Option<usize>| row.get(k?);
    let time = val(c.date)?.as_str()?;
    let utc = sgp4::chrono::NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M:%S").ok()?;
    let lat = signed(val(c.lat), val(c.ns), "N", "S", 90.0);
    let lon = signed(val(c.lon), val(c.ew), "E", "W", 180.0);
    Some(FireballEvent {
        utc: u64::try_from(utc.and_utc().timestamp()).ok()?,
        location: lat.zip(lon),
        altitude_km: numeric(val(c.alt)).filter(|n| (0.0..=500.0).contains(n)),
        radiated_gj: numeric(val(c.energy))
            .filter(|n| *n > 0.0 && *n <= 1e9)
            .map(|e| e * 10.0),
        impact_kt: numeric(val(c.impact_e)).filter(|n| *n > 0.0 && *n <= 1e7),
        velocity_kms: numeric(val(c.vel)).filter(|n| *n > 0.0 && *n <= 120.0),
        vel_ecef: parse_ecef_vel(val(c.vx), val(c.vy), val(c.vz)),
    })
}

fn parse_ecef_vel(vx: Option<&Value>, vy: Option<&Value>, vz: Option<&Value>) -> Option<[f64; 3]> {
    let v = [numeric(vx)?, numeric(vy)?, numeric(vz)?];
    let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (speed > 0.5 && speed <= 120.0).then_some(v)
}

fn numeric(v: Option<&Value>) -> Option<f64> {
    let v = v?;
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n: &f64| n.is_finite())
}

fn signed(v: Option<&Value>, dir: Option<&Value>, pos: &str, neg: &str, max: f64) -> Option<f64> {
    let n = numeric(v).filter(|n| (0.0..=max).contains(n))?;
    match dir.and_then(Value::as_str)? {
        d if d == pos => Some(n),
        d if d == neg => Some(-n),
        _ => None,
    }
}

type DemoRow = (
    u64,
    Option<(f64, f64)>,
    Option<f64>,
    f64,
    f64,
    Option<f64>,
    Option<[f64; 3]>,
);

/// Deterministic offline demonstration archive modeled after CNEOS bolide observations,
/// explicitly including unlocated and missing-altitude reports so all edge cases render honestly.
pub(crate) fn demo(snap: &mut Snapshot, seed: u64) {
    let shift = (seed % 7) * 86_400;
    let base = 1_797_400_000u64.saturating_sub(shift);
    let raw: &[DemoRow] = &[
        (
            0,
            Some((56.9, 172.4)),
            Some(25.6),
            4900.0,
            173.0,
            Some(32.0),
            Some([6.3, -3.0, -31.2]),
        ),
        (
            5 * 86_400,
            Some((-34.2, -58.4)),
            Some(31.4),
            148.0,
            3.8,
            Some(19.4),
            Some([-14.2, 8.9, 9.7]),
        ),
        (
            11 * 86_400,
            Some((41.8, -173.1)),
            Some(26.9),
            54.0,
            1.5,
            Some(17.1),
            Some([11.8, 9.2, -8.3]),
        ),
        (
            17 * 86_400,
            Some((35.2, 139.8)),
            Some(38.2),
            36.0,
            1.05,
            Some(22.6),
            Some([-15.1, -13.9, -9.5]),
        ),
        (23 * 86_400, None, None, 22.0, 0.68, None, None),
        (
            29 * 86_400,
            Some((18.4, -66.1)),
            Some(22.8),
            112.0,
            2.9,
            Some(15.2),
            Some([9.4, -10.3, -6.1]),
        ),
        (
            36 * 86_400,
            Some((-12.7, 130.9)),
            Some(44.5),
            18.5,
            0.58,
            Some(24.8),
            None,
        ),
        (
            44 * 86_400,
            Some((51.5, -0.1)),
            Some(34.0),
            9.4,
            0.31,
            Some(14.6),
            Some([-8.7, 6.2, -10.0]),
        ),
        (
            52 * 86_400,
            Some((-45.1, 168.7)),
            Some(28.3),
            78.0,
            2.1,
            Some(18.7),
            Some([13.2, -8.1, 10.5]),
        ),
        (
            61 * 86_400,
            Some((27.9, -15.4)),
            Some(49.2),
            14.2,
            0.46,
            Some(28.4),
            None,
        ),
        (
            69 * 86_400,
            Some((-23.5, 14.5)),
            Some(33.1),
            41.0,
            1.18,
            Some(16.9),
            Some([-11.5, -10.2, 7.1]),
        ),
        (77 * 86_400, None, Some(41.0), 8.2, 0.28, None, None),
        (
            86 * 86_400,
            Some((64.1, -21.9)),
            Some(29.7),
            62.0,
            1.72,
            Some(20.1),
            Some([7.8, 12.1, -14.0]),
        ),
        (
            95 * 86_400,
            Some((3.1, 101.7)),
            Some(53.4),
            6.5,
            0.23,
            Some(31.2),
            None,
        ),
        (
            104 * 86_400,
            Some((-54.8, -68.3)),
            Some(21.5),
            240.0,
            5.9,
            Some(15.8),
            Some([10.4, 8.8, 8.0]),
        ),
        (
            113 * 86_400,
            Some((37.8, -122.4)),
            Some(36.6),
            27.5,
            0.83,
            Some(18.0),
            Some([-12.3, 9.7, -8.9]),
        ),
        (
            124 * 86_400,
            Some((48.2, 16.4)),
            None,
            4.8,
            0.17,
            None,
            None,
        ),
        (
            135 * 86_400,
            Some((-17.8, -149.6)),
            Some(46.8),
            16.0,
            0.51,
            Some(26.2),
            None,
        ),
    ];
    let events: Vec<FireballEvent> = raw
        .iter()
        .map(
            |&(dt, location, altitude_km, radiated_gj, impact_kt, velocity_kms, vel_ecef)| {
                FireballEvent {
                    utc: base.saturating_sub(dt),
                    location,
                    altitude_km,
                    radiated_gj: Some(radiated_gj),
                    impact_kt: Some(impact_kt),
                    velocity_kms,
                    vel_ecef,
                }
            },
        )
        .collect();
    snap.observed = events[0].utc;
    snap.fetched = events[0].utc;
    snap.lines
        .push(format!("{} SIMULATED CNEOS BOLIDE REPORTS", events.len()));
    snap.fireballs = Some(Arc::new(events));
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = r#"{"count":"2","fields":["lat-dir","lat","lon-dir","lon","alt","date","energy","impact-e","vel","vx","vy","vz"],
      "data":[["S","41.8","W","173.1","26.9","2026-10-04 03:14:45","5.4","1.5","17.1","11.8","9.2","-8.3"],
      [null,null,"E","7.1",null,"2026-09-15 11:26:13","2.2","0.68",null,null,null,null]]}"#;

    #[test]
    fn normalizes_bearings_energy_impact_velocity_and_missing_fields() {
        let events = parse(SAMPLE).unwrap();
        assert_eq!(events[0].location, Some((-41.8, -173.1)));
        assert_eq!(events[0].altitude_km, Some(26.9));
        assert_eq!(events[0].radiated_gj, Some(54.0));
        assert_eq!(events[0].impact_kt, Some(1.5));
        assert_eq!(events[0].velocity_kms, Some(17.1));
        assert_eq!(events[0].vel_ecef, Some([11.8, 9.2, -8.3]));
        assert_eq!(events[1].location, None);
        assert_eq!(events[1].altitude_km, None);
        assert_eq!(events[1].vel_ecef, None);
        assert!(events[0].utc > events[1].utc);
    }

    #[test]
    fn rejects_truncated_or_malformed_archives() {
        assert!(parse(r#"{"count":0}"#).unwrap().is_empty());
        assert!(parse(r#"{"count":"1"}"#).is_err());
        assert!(parse(r#"{"count":"1","fields":["date"],"data":[["bad"]]}"#).is_err());
    }

    #[test]
    fn replays_nasa_fireball_archive_over_http() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            time::Duration,
        };
        let srv = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/fireball.api", srv.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut s = super::super::tests::accept_deadline(srv).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            assert!(s.read(&mut [0; 4096]).unwrap() > 0);
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{SAMPLE}",
                SAMPLE.len()
            )
            .unwrap();
        });
        let mut cfg = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(3)));
        cfg = cfg.proxy(None);
        let snap = fetch_url(&cfg.build().new_agent(), &url).unwrap().snapshot;
        handle.join().unwrap();
        assert_eq!(snap.fireballs.as_deref().map(Vec::len), Some(2));
    }
}
