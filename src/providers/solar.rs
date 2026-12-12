use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::model::{Snapshot, sanitize};
use serde_json::Value;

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
        "kp",
        "https://services.swpc.noaa.gov/products/noaa-planetary-k-index.json",
    ),
    (
        "flare",
        "https://services.swpc.noaa.gov/json/goes/primary/xray-flares-latest.json",
    ),
];

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    let mut snap = snapshot("solar", "NOAA SWPC", 0);
    let mut failure = FeedError::new("No solar measurements in response");
    for (key, url) in PRODUCTS {
        if let Err(error) =
            get(agent, url, 512 * 1024).and_then(|(raw, _, _)| ingest(&mut snap, key, &raw))
        {
            failure = error;
        }
    }
    if snap.lines.is_empty() {
        return Err(failure);
    }
    Ok(acquired(snap))
}

fn ingest(snap: &mut Snapshot, key: &str, raw: &str) -> Result<(), FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let rows = json
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(&json));
    let mut readings = Vec::new();
    for row in rows {
        if key == "flare" {
            if let Some(class) = row["max_class"]
                .as_str()
                .or_else(|| row["current_class"].as_str())
            {
                snap.lines.push(format!("FLARE  {}", sanitize(class)));
                snap.observed = snap.observed.max(timestamp(&row["time_tag"]));
            }
        } else if let Some(value) = reading(key, row) {
            readings.push(value);
            snap.observed = snap.observed.max(timestamp(&row["time_tag"]));
        }
    }
    if let Some(last) = readings.last() {
        let line = match key {
            "xray" => format!("X-RAY  {last:.2e} W/m²"),
            "wind" => format!("WIND   {last:.0} km/s"),
            _ => format!("Kp     {last:.2}"),
        };
        snap.lines.push(line);
        snap.histories.insert(key.into(), readings);
    }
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
