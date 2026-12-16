use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::model::{KpPeriod, KpPhase, Snapshot, sanitize};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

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
    fetch_products(agent, &PRODUCTS, KP_HISTORY)
}

fn fetch_products(
    agent: &ureq::Agent,
    products: &[(&str, &str)],
    kp_history: &str,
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
    if snap.lines.is_empty() {
        return Err(failure);
    }
    Ok(acquired(snap).respecting_retry_after(failure.retry_after))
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
