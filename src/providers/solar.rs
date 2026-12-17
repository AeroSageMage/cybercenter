use super::{Acquired, FeedError, acquired, finish_response, get, http_error, snapshot};
use crate::model::{KpPeriod, KpPhase, Snapshot, SolarWind, SolarWindMinute, sanitize};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

const GEOSPACE: &str =
    "https://services.swpc.noaa.gov/products/geospace/propagated-solar-wind-1-hour.json";

const PRODUCTS: [(&str, &str); 4] = [
    (
        "xray",
        "https://services.swpc.noaa.gov/json/goes/primary/xrays-6-hour.json",
    ),
    (
        "wind",
        "https://services.swpc.noaa.gov/products/summary/solar-wind-speed.json",
    ),
    (
        "kp_outlook",
        "https://services.swpc.noaa.gov/products/noaa-planetary-k-index-forecast.json",
    ),
    (
        "flare",
        "https://services.swpc.noaa.gov/json/goes/primary/xray-flares-latest.json",
    ),
];

const KP_HISTORY: &str = "https://services.swpc.noaa.gov/products/noaa-planetary-k-index.json";

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    fetch_products(agent, &PRODUCTS, KP_HISTORY, Some(GEOSPACE))
}

fn fetch_products(
    agent: &ureq::Agent,
    products: &[(&str, &str)],
    kp_history: &str,
    geospace_url: Option<&str>,
) -> Result<Acquired, FeedError> {
    let mut snap = snapshot("solar", "NOAA SWPC", 0);
    let mut failure = FeedError::new("No solar measurements in response");
    for &(key, url) in products {
        let mut read = |key, url| {
            get(agent, url, 512 * 1024).and_then(|(raw, _, _)| ingest(&mut snap, key, &raw))
        };
        let result = read(key, url).or_else(|error| {
            if key == "kp_outlook" && error.retry_after.is_none() {
                read("kp", kp_history)
            } else {
                Err(error)
            }
        });
        if let Err(error) = result {
            failure = error;
            if failure.retry_after.is_some() {
                break;
            }
        }
    }
    if failure.retry_after.is_none()
        && let Some(url) = geospace_url
    {
        attach_geospace(agent, url, &mut snap, &mut failure);
    }
    if snap.lines.is_empty() {
        return Err(failure);
    }
    Ok(acquired(snap).respecting_retry_after(failure.retry_after))
}

fn attach_geospace(agent: &ureq::Agent, url: &str, snap: &mut Snapshot, failure: &mut FeedError) {
    // Optional small product: never let a slow or malformed upstream wind payload drop core solar data.
    match fetch_geospace(agent, url) {
        Ok(wind) => {
            if snap.lines.is_empty() {
                snap.observed = wind.end();
                snap.lines.push("SOLAR WIND / NOAA GEOSPACE".into());
            }
            snap.solar_wind = Some(Arc::new(wind));
        }
        Err(error) => {
            if snap.lines.is_empty() || error.retry_after.is_some() {
                *failure = error;
            }
        }
    }
}

fn fetch_geospace(agent: &ureq::Agent, url: &str) -> Result<SolarWind, FeedError> {
    let response = agent
        .get(url)
        .config()
        .timeout_global(Some(std::time::Duration::from_secs(5)))
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|error| http_error(error, None))?;
    let (raw, _, _) = finish_response(response, 64 * 1024)?;
    geospace(&raw)
}

fn geospace(raw: &str) -> Result<SolarWind, FeedError> {
    let invalid = || FeedError::new("No usable NOAA geospace solar wind");
    let rows: Vec<Vec<Value>> =
        serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let (header, rows) = rows.split_first().ok_or_else(invalid)?;
    let column = |key: &str| header.iter().position(|v| v.as_str() == Some(key));
    let time = column("time_tag").ok_or_else(invalid)?;
    let cols = ["bz", "density", "speed"].map(column);
    let mut bins = merge_wind_minutes(rows, time, cols);
    let end = *bins.last_key_value().ok_or_else(invalid)?.0;
    let start = end.saturating_sub((SolarWind::BINS as u64 - 1) * 60);
    let minutes: Vec<_> = (0..SolarWind::BINS)
        .map(|i| bins.remove(&(start + i as u64 * 60)).unwrap_or_default())
        .collect();
    if !minutes
        .iter()
        .any(|m| m.bz_nt.is_some() || m.pressure_npa.is_some())
    {
        return Err(invalid());
    }
    Ok(SolarWind { start, minutes })
}

fn wind_minute(row: &[Value], [bz, density, speed]: [Option<usize>; 3]) -> SolarWindMinute {
    let field = |i: Option<usize>, lo: f64, hi: f64| {
        let v = row.get(i?)?;
        let n = v.as_f64().or_else(|| v.as_str()?.parse().ok())?;
        (lo..=hi).contains(&n).then_some(n)
    };
    let pressure_npa = field(density, 0.0, 300.0)
        .zip(field(speed, 100.0, 3_000.0))
        // Proton dynamic pressure in nPa: m_p * n(cm^-3) * v(km/s)^2.
        .map(|(n, v)| 1.672_621_9e-6 * n * v * v);
    SolarWindMinute {
        bz_nt: field(bz, -500.0, 500.0),
        pressure_npa,
    }
}

fn merge_wind_minutes(
    rows: &[Vec<Value>],
    time: usize,
    cols: [Option<usize>; 3],
) -> BTreeMap<u64, SolarWindMinute> {
    let mut bins = BTreeMap::<u64, SolarWindMinute>::new();
    for row in rows {
        let stamp = row.get(time).map_or(0, timestamp);
        if stamp == 0 {
            continue;
        }
        let next = wind_minute(row, cols);
        let slot = bins.entry(stamp / 60 * 60).or_default();
        slot.bz_nt = next.bz_nt.or(slot.bz_nt);
        slot.pressure_npa = next.pressure_npa.or(slot.pressure_npa);
    }
    bins
}

fn ingest(snap: &mut Snapshot, key: &str, raw: &str) -> Result<(), FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    if key == "kp_outlook" {
        return ingest_kp_outlook(snap, &json);
    }
    let rows = json
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(&json));
    let readings = ingest_rows(snap, key, rows);
    if let Some(last) = readings.last() {
        snap.lines.push(measurement_line(key, *last));
        snap.histories.insert(key.into(), readings);
    }
    Ok(())
}

fn ingest_rows(snap: &mut Snapshot, key: &str, rows: &[Value]) -> Vec<f64> {
    let mut readings = Vec::new();
    for row in rows {
        ingest_row(snap, key, row, &mut readings);
    }
    readings
}

fn ingest_row(snap: &mut Snapshot, key: &str, row: &Value, readings: &mut Vec<f64>) {
    if key == "flare" {
        record_flare(snap, row);
        return;
    }
    if let Some(value) = reading(key, row) {
        readings.push(value);
        snap.observed = snap.observed.max(timestamp(row_time(row)));
    }
}

fn record_flare(snap: &mut Snapshot, row: &Value) {
    let Some(class) = flare_class(row) else {
        return;
    };
    snap.lines.push(format!("FLARE  {}", sanitize(class)));
    snap.observed = snap.observed.max(timestamp(&row["time_tag"]));
}

fn flare_class(row: &Value) -> Option<&str> {
    row["max_class"]
        .as_str()
        .or_else(|| row["current_class"].as_str())
}

fn row_time(row: &Value) -> &Value {
    if row.is_array() {
        &row[0]
    } else {
        &row["time_tag"]
    }
}

fn measurement_line(key: &str, last: f64) -> String {
    if key == "xray" {
        return format!("X-RAY  {last:.2e} W/m²");
    }
    if key == "wind" {
        return format!("WIND   {last:.0} km/s");
    }
    format!("Kp     {last:.2}")
}

fn ingest_kp_outlook(snap: &mut Snapshot, json: &Value) -> Result<(), FeedError> {
    let mut periods: BTreeMap<u64, KpPeriod> = BTreeMap::new();
    for row in json.as_array().into_iter().flatten() {
        let phase = match row["observed"].as_str() {
            Some("observed") => KpPhase::Observed,
            Some("estimated") => KpPhase::Estimated,
            Some("predicted") => KpPhase::Predicted,
            _ => continue,
        };
        let start = timestamp(&row["time_tag"]);
        let Some(index) = row["kp"].as_f64().filter(|n| (0.0..=9.0).contains(n)) else {
            continue;
        };
        if start == 0 || !start.is_multiple_of(3 * 3600) {
            continue;
        }
        let entry = periods.entry(start).or_insert(KpPeriod {
            start,
            index,
            phase,
        });
        if phase > entry.phase {
            *entry = KpPeriod {
                start,
                index,
                phase,
            };
        }
    }
    if periods.is_empty() {
        return Err(FeedError::new("No valid SWPC Kp periods"));
    }
    let observed: Vec<_> = periods
        .values()
        .filter(|p| p.phase == KpPhase::Observed)
        .collect();
    if let Some(last) = observed.last() {
        snap.observed = snap.observed.max(last.start);
        snap.histories
            .insert("kp".into(), observed.iter().map(|p| p.index).collect());
        snap.lines.push(format!("Kp     {:.2}", last.index));
    } else {
        snap.lines.push("Kp     no observations".into());
    }
    snap.solar_kp = Some(Arc::new(periods.into_values().collect()));
    Ok(())
}

fn reading(key: &str, row: &Value) -> Option<f64> {
    let value = match key {
        "xray" if row["energy"].as_str().is_none_or(|s| s == "0.1-0.8nm") => &row["flux"],
        "wind" => &row["proton_speed"],
        "kp" if row.is_array() => &row[1],
        "kp" => &row["Kp"],
        _ => return None,
    };
    let n = value.as_f64().or_else(|| value.as_str()?.parse().ok())?;
    (n.is_finite() && n >= 0.0).then_some(n)
}

fn timestamp(value: &Value) -> u64 {
    let tag = value.as_str().unwrap_or("");
    sgp4::chrono::DateTime::parse_from_rfc3339(tag)
        .map(|t| t.timestamp())
        .or_else(|_| {
            sgp4::chrono::NaiveDateTime::parse_from_str(tag, "%Y-%m-%dT%H:%M:%S%.f")
                .map(|t| t.and_utc().timestamp())
        })
        .unwrap_or(0)
        .max(0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn http_products_do_not_continue_after_a_rate_limit() {
        use crate::providers::tests::accept_deadline;
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", server.local_addr().unwrap());
        let check = server.try_clone().unwrap();
        let first = server.try_clone().unwrap();
        let worker = thread::spawn(move || {
            let body = r#"[{"energy":"0.1-0.8nm","flux":0.001}]"#;
            for (listener, status, content) in [
                (first, "200 OK", body),
                (server, "429 Too Many Requests\r\nRetry-After: 900", ""),
            ] {
                let mut stream = accept_deadline(listener).expect("request");
                let mut request = [0; 1024];
                assert!(stream.read(&mut request).unwrap() > 0);
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{content}",
                    content.len()
                )
                .unwrap();
            }
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(1)))
            .build()
            .into();
        let data = fetch_products(
            &agent,
            &[
                ("xray", &address),
                ("kp_outlook", &address),
                ("wind", &address),
            ],
            &address,
            None,
        )
        .unwrap();
        worker.join().unwrap();
        check.set_nonblocking(true).unwrap();
        assert!(matches!(check.accept(), Err(err) if err.kind() == std::io::ErrorKind::WouldBlock));
        assert_eq!(data.retry_after, Some(900));
        assert_eq!(data.snapshot.histories["xray"], [0.001]);
        assert!(!data.snapshot.histories.contains_key("kp"));
    }

    #[test]
    fn unavailable_outlook_falls_back_to_observed_history() {
        use crate::providers::tests::accept_deadline;
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };

        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let history = r#"[{"time_tag":"2026-01-01T00:00:00","Kp":1.33}]"#;
            for (path, body) in [("/outlook", "[]"), ("/history", history)] {
                let mut stream = accept_deadline(server.try_clone().unwrap()).expect("request");
                let mut request = [0; 1024];
                let n = stream.read(&mut request).unwrap();
                assert!(
                    String::from_utf8_lossy(&request[..n]).starts_with(&format!("GET {path} "))
                );
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(1)))
            .build()
            .into();
        let data = fetch_products(
            &agent,
            &[("kp_outlook", &format!("{base}/outlook"))],
            &format!("{base}/history"),
            None,
        )
        .unwrap();
        worker.join().unwrap();
        assert_eq!(data.snapshot.histories["kp"], [1.33]);
        assert!(data.snapshot.solar_kp.is_none());
        assert!(data.snapshot.observed > 0);
    }

    #[test]
    fn kp_outlook_preserves_phases_gaps_and_observation_age() {
        let raw = r#"[
          {"time_tag":"2026-01-01T12:00:00","kp":6.33,"observed":"predicted"},
          {"time_tag":"2026-01-01T06:00:00","kp":4.67,"observed":"estimated"},
          {"time_tag":"2026-01-01T00:00:00","kp":1.0,"observed":"estimated"},
          {"time_tag":"2026-01-01T00:00:00","kp":2.0,"observed":"observed"},
          {"time_tag":"2026-01-01T09:00:00","kp":10.0,"observed":"observed"},
          {"time_tag":"2026-01-01T06:01:00","kp":5.0,"observed":"observed"},
          {"time_tag":"2026-01-01T15:00:00","kp":5.0,"observed":"invalid"}
        ]"#;
        let mut snap = Snapshot::default();
        ingest(&mut snap, "kp_outlook", raw).unwrap();
        let periods = snap.solar_kp.unwrap();
        assert_eq!(
            periods.iter().map(|r| r.phase).collect::<Vec<_>>(),
            [KpPhase::Observed, KpPhase::Estimated, KpPhase::Predicted]
        );
        assert_eq!(periods[1].start - periods[0].start, 6 * 3600);
        assert_eq!(snap.observed, periods[0].start);
        assert_eq!(snap.histories["kp"], [2.0]);
    }

    #[test]
    fn kp_prediction_only_is_not_a_measurement() {
        let raw = r#"[{"time_tag":"2026-01-01T12:00:00","kp":6.33,"observed":"predicted"}]"#;
        let mut snap = Snapshot::default();
        ingest(&mut snap, "kp_outlook", raw).unwrap();
        assert_eq!(snap.observed, 0);
        assert!(!snap.histories.contains_key("kp"));
        assert!(snap.solar_kp.is_some());
    }

    #[test]
    fn geospace_keeps_signed_bz_partial_rows_and_real_gaps() {
        let wind = geospace(
            r#"[
            ["speed","bz","density","time_tag","propagated_time_tag"],
            [400,-6.5,"5","2026-12-16T19:02:00Z","2026-12-16T19:30:00Z"],
            [390,0,2,"2026-12-16T18:02:00Z","2026-12-16T19:30:00Z"],
            [400,-999,-999,"2026-12-16T19:05:00Z","2026-12-16T19:45:00Z"],
            [400,8,null,"2026-12-16T19:04:00Z","2026-12-16T19:45:00Z"],
            [400,null,3,"2026-12-16T19:04:00Z","2026-12-16T19:46:00Z"]
        ]"#,
        )
        .unwrap();
        assert_eq!(wind.minutes.len(), SolarWind::BINS);
        assert_eq!(wind.end(), timestamp(&Value::from("2026-12-16T19:05:00Z")));
        assert_eq!(wind.minutes[56].bz_nt, Some(-6.5));
        assert!((wind.minutes[56].pressure_npa.unwrap() - 1.3381).abs() < 1e-4);
        assert_eq!(wind.minutes[57], SolarWindMinute::default());
        assert_eq!(wind.minutes[58].bz_nt, Some(8.));
        assert!(wind.minutes[58].pressure_npa.is_some());
        assert_eq!(wind.minutes[59], SolarWindMinute::default());
    }

    #[test]
    fn geospace_rejects_empty_headers_and_wholly_missing_measurements() {
        assert!(geospace(r#"[]"#).is_err());
        assert!(geospace(r#"[["bz"],[1]]"#).is_err());
        assert!(geospace(r#"[["bz","time_tag"],[null,"2026-12-16T19:05:00Z"]]"#).is_err());
        assert!(geospace(r#"[["bz","time_tag"],[0,"2026-12-16T19:05:00Z"]]"#).is_ok());
    }

    #[test]
    fn products_keep_long_band_and_kp_windows() {
        let mut snap = Snapshot::default();
        ingest(&mut snap, "xray", r#"[{"energy":"0.05-0.4nm","flux":1},{"energy":"0.1-0.8nm","flux":0.0001,"time_tag":"2026-01-01T01:00:00Z"}]"#).unwrap();
        ingest(
            &mut snap,
            "kp",
            r#"[["time_tag","Kp"],["2026-01-01","3.67"],{"Kp":4.3}]"#,
        )
        .unwrap();
        ingest(&mut snap, "wind", r#"{"proton_speed":"427"}"#).unwrap();
        assert_eq!(snap.histories["xray"], [0.0001]);
        assert_eq!(snap.histories["kp"], [3.67, 4.3]);
        assert_eq!(snap.histories["wind"], [427.0]);
        assert!(snap.observed > 0);
    }
}
