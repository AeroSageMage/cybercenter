//! NOAA CO-OPS water levels. All samples share UTC and MLLW in metres.
use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::{
    config::{COASTAL_DEFAULT_STATION, Config},
    model::{CoastalReport, CoastalSample, now, sanitize},
};
use serde::Deserialize;
use sgp4::chrono::{DateTime, NaiveDateTime};
use std::{collections::BTreeMap, sync::Arc};

const STEP: u64 = 360;
const WINDOW: u64 = 86_400;
const FORECAST: u64 = 43_200;
const LIMIT: usize = 64 * 1024;
const ENDPOINT: &str = "https://api.tidesandcurrents.noaa.gov/api/prod/datagetter";

pub(super) fn station(config: &Config) -> &str {
    config
        .coastal_station
        .as_deref()
        .unwrap_or(COASTAL_DEFAULT_STATION)
}

pub(super) fn fetch(agent: &ureq::Agent, station: &str) -> Result<Acquired, FeedError> {
    if station.len() != 7 || !station.bytes().all(|b| b.is_ascii_digit()) {
        return Err(FeedError::new("Invalid NOAA tide station ID"));
    }
    fetch_from(agent, ENDPOINT, station, now() / STEP * STEP)
}

fn fetch_from(
    agent: &ureq::Agent,
    endpoint: &str,
    station: &str,
    end: u64,
) -> Result<Acquired, FeedError> {
    let start = end.saturating_sub(WINDOW);
    let common = format!(
        "station={station}&datum=MLLW&time_zone=gmt&units=metric&application=cybercenter&format=json&begin_date={}",
        query_date(start),
    );
    let prediction_end = end.saturating_add(FORECAST);
    let (observed, _, _) = get(
        agent,
        &format!(
            "{endpoint}?{common}&end_date={}&product=water_level",
            query_date(end)
        ),
        LIMIT,
    )?;
    let (predicted, _, _) = get(
        agent,
        &format!(
            "{endpoint}?{common}&end_date={}&product=predictions&interval=6",
            query_date(prediction_end)
        ),
        LIMIT,
    )?;
    let report = normalize(&observed, &predicted, station, start, end, prediction_end)?;
    let last = report
        .samples
        .iter()
        .rev()
        .find(|s| s.observed.is_some())
        .map_or(0, |s| s.time);
    let mut snap = snapshot("coastal", "NOAA CO-OPS", last);
    snap.lines.push(report.station.clone());
    snap.coastal = Some(Arc::new(report));
    Ok(acquired(snap))
}

fn query_date(time: u64) -> String {
    DateTime::from_timestamp(time as i64, 0)
        .map_or_else(String::new, |d| d.format("%Y%m%d%%20%H:%M").to_string())
}

#[derive(Deserialize)]
struct Row {
    t: String,
    v: String,
    #[serde(default)]
    q: String,
}

#[derive(Deserialize)]
struct Metadata {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Observations {
    metadata: Metadata,
    data: Vec<Row>,
}

#[derive(Deserialize)]
struct Predictions {
    predictions: Vec<Row>,
}

fn sample(row: &Row, start: u64, end: u64) -> Option<(u64, f64)> {
    let time = NaiveDateTime::parse_from_str(&row.t, "%Y-%m-%d %H:%M")
        .ok()?
        .and_utc()
        .timestamp()
        .try_into()
        .ok()?;
    let height = row.v.parse::<f64>().ok()?;
    ((start..=end).contains(&time)
        && time % STEP == 0
        && height.is_finite()
        && height.abs() <= 100.0)
        .then_some((time, height))
}

fn normalize(
    observed: &str,
    predicted: &str,
    station: &str,
    start: u64,
    end: u64,
    prediction_end: u64,
) -> Result<CoastalReport, FeedError> {
    let obs: Observations = serde_json::from_str(observed)
        .map_err(|_| FeedError::new("No water levels for this NOAA station"))?;
    let pred: Predictions = serde_json::from_str(predicted)
        .map_err(|_| FeedError::new("No six-minute tide predictions for this NOAA station"))?;
    if obs.metadata.id != station {
        return Err(FeedError::new("NOAA station ID did not match"));
    }
    let station_name = sanitize(&obs.metadata.name);
    let obs: BTreeMap<_, _> = obs
        .data
        .iter()
        .filter_map(|r| sample(r, start, end).map(|(t, v)| (t, (v, r.q != "v"))))
        .collect();
    let pred: BTreeMap<_, _> = pred
        .predictions
        .iter()
        .filter_map(|r| sample(r, start, prediction_end))
        .collect();
    if obs.is_empty() || pred.is_empty() {
        return Err(FeedError::new("NOAA returned no usable samples"));
    }
    let plot_end = pred
        .last_key_value()
        .map_or(end, |(&last, _)| end.max(last));
    let samples = (start..=plot_end)
        .step_by(STEP as usize)
        .map(|time| {
            let obs = obs.get(&time).copied();
            CoastalSample {
                time,
                observed: obs.map(|(v, _)| v),
                predicted: pred.get(&time).copied(),
                preliminary: obs.is_some_and(|(_, flag)| flag),
            }
        })
        .collect();
    Ok(CoastalReport {
        station: station_name,
        start,
        end: plot_end,
        forecast_from: (plot_end > end).then_some(end),
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_feed_keeps_forecast_separate_from_observations() {
        use crate::providers::tests::accept_deadline;
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let predictions = listener.try_clone().unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for (listener, product, response) in [
                (
                    listener,
                    "water_level",
                    r#"{"metadata":{"id":"9414290","name":"San Francisco"},"data":[{"t":"2027-01-15 08:00","v":"0.35","q":"p"},{"t":"2027-01-15 08:12","v":"0.8","q":"p"}]}"#,
                ),
                (
                    predictions,
                    "predictions&interval=6",
                    r#"{"predictions":[{"t":"2027-01-15 08:00","v":"0.3"},{"t":"2027-01-15 08:06","v":"0.12"},{"t":"2027-01-15 08:12","v":"0.1"},{"t":"2027-01-15 20:06","v":"0.6"}]}"#,
                ),
            ] {
                let mut stream = accept_deadline(listener).expect("request");
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.contains("station=9414290&datum=MLLW&time_zone=gmt&units=metric"));
                if product == "water_level" {
                    assert!(line.contains("end_date=20270115%2008:06"));
                } else {
                    assert!(line.contains("end_date=20270115%2020:06"));
                }
                assert!(line.contains(&format!("product={product}")));
                while !line.trim_end().is_empty() {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                }
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                    response.len()
                )
                .unwrap();
            }
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let end = 1_800_000_360;
        let result = fetch_from(&agent, &endpoint, "9414290", end);
        server.join().unwrap();
        let snap = result.unwrap().snapshot;
        assert_eq!(snap.observed, end - STEP);
        let report = snap.coastal.unwrap();
        assert_eq!(report.samples.len(), 361);
        assert_eq!(report.forecast_from, Some(end));
        assert_eq!(report.end, end + FORECAST);
        assert_eq!(report.samples[241].predicted, Some(0.1));
        assert_eq!(report.samples[241].observed, None);
        assert_eq!(report.samples[239].observed, Some(0.35));
        assert_eq!(report.samples[239].predicted, Some(0.3));
        assert_eq!(report.samples[240].observed, None);
        assert_eq!(report.samples.last().unwrap().predicted, Some(0.6));
    }

    #[test]
    fn uses_utc_window_and_matches_samples_by_time_not_position() {
        let start = 1_800_000_000;
        assert_eq!(query_date(start), "20270115%2008:00");
        let observations = r#"{"metadata":{"id":"9414290","name":"San Francisco"},"data":[
            {"t":"2027-01-15 08:12","v":"-0.38","q":"p"},
            {"t":"2027-01-15 08:00","v":"0.32","q":"v"},
            {"t":"2027-01-15 08:06","v":"NaN","q":"p"}]}"#;
        let predictions = r#"{"predictions":[{"t":"2027-01-15 08:12","v":"-0.4"},
            {"t":"2027-01-15 08:00","v":"0.3"},{"t":"2027-01-15 08:06","v":"0.1"}]}"#;
        let report = normalize(
            observations,
            predictions,
            "9414290",
            start,
            start + 720,
            start + 720,
        )
        .unwrap();
        assert_eq!(report.samples.len(), 3);
        assert_eq!(report.forecast_from, None);
        assert_eq!(report.samples[0].observed, Some(0.32));
        assert!(!report.samples[0].preliminary);
        assert_eq!(report.samples[1].observed, None);
        assert_eq!(report.samples[1].predicted, Some(0.1));
        assert_eq!(report.samples[2].observed, Some(-0.38));
        assert_eq!(report.samples[2].predicted, Some(-0.4));
        assert!(report.samples[2].preliminary);
        assert!(
            normalize(
                observations,
                predictions,
                "8518750",
                start,
                start + 720,
                start + 720
            )
            .is_err()
        );
        assert!(
            normalize(
                observations,
                r#"{"error":{"message":"No data"}}"#,
                "9414290",
                start,
                start + 720,
                start + 720,
            )
            .is_err()
        );
    }
}
