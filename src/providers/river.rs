//! United States Geological Survey continuous river observations.
use super::{Acquired, FeedError, acquired, fetch_pair, get, snapshot};
use crate::{
    config::{Config, RIVER_DEFAULT_STATION, valid_river_station},
    model::{RiverReport, RiverSample, now},
};
use serde::Deserialize;
use sgp4::chrono::DateTime;
use std::{collections::BTreeMap, sync::Arc};

const DAY: u64 = 86_400;
const URL: &str = "https://api.waterdata.usgs.gov/ogcapi/v0/collections/continuous/items";

pub(super) fn station(config: &Config) -> &str {
    config
        .river_station
        .as_deref()
        .unwrap_or(RIVER_DEFAULT_STATION)
}

pub(super) fn fetch(agent: &ureq::Agent, station: &str) -> Result<Acquired, FeedError> {
    if !valid_river_station(station) {
        return Err(FeedError::new("Invalid USGS gauge station ID"));
    }
    let end = now();
    let start = end.saturating_sub(DAY);
    let site = format!("USGS-{station}");
    let query = format!(
        "f=json&monitoring_location_id={site}&sortby=-time&limit=480&datetime={}/{}",
        query_date(start),
        query_date(end),
    );
    let pair = fetch_pair(
        || series(agent, &query, &site, ("00060", "ft^3/s"), start, end),
        || series(agent, &query, &site, ("00065", "ft"), start, end),
    )?;
    let flow = pair.left.unwrap_or_default();
    let height = pair.right.unwrap_or_default();
    let observed = flow
        .last()
        .into_iter()
        .chain(height.last())
        .map(|s| s.time)
        .max()
        .unwrap_or(0);
    let mut snap = snapshot("river", "USGS Water Data", observed);
    snap.lines.push(format!("USGS {station}"));
    snap.river = Some(Arc::new(RiverReport {
        site,
        start,
        end,
        flow,
        height,
    }));
    Ok(acquired(snap).respecting_retry_after(pair.retry_after))
}

fn query_date(time: u64) -> String {
    DateTime::from_timestamp(time as i64, 0)
        .map_or_else(String::new, |d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

fn series(
    agent: &ureq::Agent,
    query: &str,
    site: &str,
    spec: (&str, &str),
    start: u64,
    end: u64,
) -> Result<Vec<RiverSample>, FeedError> {
    let (raw, _, _) = get(
        agent,
        &format!("{URL}?{query}&parameter_code={}", spec.0),
        512 * 1024,
    )?;
    normalize(&raw, site, spec, start, end)
}

#[derive(Deserialize)]
struct Collection {
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    properties: Properties,
}

#[derive(Deserialize)]
struct Properties {
    time_series_id: String,
    monitoring_location_id: String,
    parameter_code: String,
    time: String,
    value: Option<String>,
    unit_of_measure: String,
    approval_status: Option<String>,
}

fn observation(
    p: &Properties,
    site: &str,
    spec: (&str, &str),
    start: u64,
    end: u64,
) -> Option<RiverSample> {
    if p.monitoring_location_id != site || p.parameter_code != spec.0 || p.unit_of_measure != spec.1
    {
        return None;
    }
    let time = u64::try_from(DateTime::parse_from_rfc3339(&p.time).ok()?.timestamp()).ok()?;
    let value = p.value.as_deref()?.parse::<f64>().ok()?;
    ((start..=end).contains(&time) && value.is_finite() && value.abs() < 1.0e9).then_some(
        RiverSample {
            time,
            value,
            provisional: p.approval_status.as_deref() != Some("Approved"),
        },
    )
}

fn normalize(
    raw: &str,
    site: &str,
    spec: (&str, &str),
    start: u64,
    end: u64,
) -> Result<Vec<RiverSample>, FeedError> {
    let doc: Collection =
        serde_json::from_str(raw).map_err(|_| FeedError::new("USGS gauge response unavailable"))?;
    let mut series: BTreeMap<String, BTreeMap<u64, RiverSample>> = BTreeMap::new();
    for f in doc.features {
        if let Some(s) = observation(&f.properties, site, spec, start, end) {
            series
                .entry(f.properties.time_series_id)
                .or_default()
                .entry(s.time)
                .or_insert(s);
        }
    }
    // One instrument/method at a time: prefer the freshest series, then most observations.
    series
        .into_values()
        .max_by_key(|rows| (rows.last_key_value().map(|(time, _)| *time), rows.len()))
        .map(|rows| rows.into_values().collect())
        .ok_or_else(|| FeedError::new("No matching USGS observations in the last 24 h"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chronological_series_never_mix_methods_sites_or_units() {
        let raw = serde_json::json!({"features": [
            f("method-a", "USGS-01646500", "00060", "2026-12-16T12:05:00+00:00", "-27", "ft^3/s", "Provisional"),
            f("method-b", "USGS-01646500", "00060", "2026-12-16T12:01:00+00:00", "9001", "ft^3/s", "Approved"),
            f("method-a", "USGS-01646500", "00060", "2026-12-16T12:00:00+00:00", "-20", "ft^3/s", "Approved"),
            f("method-a", "USGS-06646500", "00060", "2026-12-16T12:06:00+00:00", "123", "ft^3/s", "Approved"),
            f("method-a", "USGS-01646500", "00060", "2026-12-16T12:07:00+00:00", "456", "ft", "Approved"),
            f("method-a", "USGS-01646500", "00065", "2026-12-16T12:08:00+00:00", "789", "ft^3/s", "Approved"),
        ]}).to_string();
        let rows = normalize(&raw, "USGS-01646500", ("00060", "ft^3/s"), 0, u64::MAX).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].value, -20.0);
        assert!(!rows[0].provisional);
        assert_eq!(rows[1].value, -27.0);
        assert!(rows[1].provisional);
        assert!(rows[0].time < rows[1].time);
        assert!(normalize(&raw, "USGS-01646500", ("00060", "ft^3/s"), 0, 200).is_err());
    }

    fn f(
        series: &str,
        site: &str,
        code: &str,
        t: &str,
        value: &str,
        unit: &str,
        status: &str,
    ) -> serde_json::Value {
        serde_json::json!({"properties": {
            "time_series_id":series,"monitoring_location_id":site,"parameter_code":code,
            "time":t,"value":value,"unit_of_measure":unit,"approval_status":status
        }})
    }
}
