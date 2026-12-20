//! USGS Geomagnetism 1-minute ground observatory array (`CMO`, `BOU`, `TUC` — X north, Y east, Z down).
use serde::Deserialize;
use sgp4::chrono::DateTime;
use std::sync::{Arc, OnceLock};

const ENDPOINT: &str = "https://geomag.usgs.gov/ws/data/";
const LIMIT: usize = 512 * 1024;
pub const OBSERVATORIES: [&str; 3] = ["CMO", "BOU", "TUC"];

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Sample {
    pub utc: u64,
    pub nt: [Option<f64>; 3],
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Station {
    pub code: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub quality: String,
    pub samples: Vec<Sample>,
}

impl Station {
    /// First valid baseline reading for `axis` (`0=X, 1=Y, 2=Z`).
    pub fn baseline(&self, axis: usize) -> Option<f64> {
        self.samples
            .iter()
            .find_map(|s| s.nt.get(axis).copied().flatten())
    }

    /// Deviation from station baseline at index `i` (nT).
    pub fn delta(&self, i: usize, axis: usize) -> Option<f64> {
        let base = self.baseline(axis)?;
        let val = self.samples.get(i)?.nt.get(axis).copied().flatten()?;
        Some(val - base)
    }

    /// Total 3D vector perturbation magnitude `|ΔB|` (nT) at index `i`.
    pub fn delta_mag(&self, i: usize) -> Option<f64> {
        let dx = self.delta(i, 0)?;
        let dy = self.delta(i, 1)?;
        let dz = self.delta(i, 2)?;
        Some((dx * dx + dy * dy + dz * dz).sqrt())
    }

    /// Difference between adjacent reported 60s minutes (nT/min). Never bridges gaps.
    pub fn change(&self, i: usize, axis: usize) -> Option<f64> {
        let a = self.samples.get(i.checked_sub(1)?)?;
        let b = self.samples.get(i)?;
        if b.utc.checked_sub(a.utc)? != 60 {
            return None;
        }
        Some(b.nt.get(axis).copied().flatten()? - a.nt.get(axis).copied().flatten()?)
    }

    /// 3D vector rate-of-change `|dB/dt|` (nT/min) across adjacent 60s minutes.
    pub fn rate_mag(&self, i: usize) -> Option<f64> {
        let dx = self.change(i, 0)?;
        let dy = self.change(i, 1)?;
        let dz = self.change(i, 2)?;
        Some((dx * dx + dy * dy + dz * dz).sqrt())
    }
}

pub type Array = [Option<Station>; 3];

#[derive(Deserialize)]
struct Response {
    #[serde(rename = "type")]
    kind: String,
    metadata: Metadata,
    times: Vec<String>,
    values: Vec<Field>,
}

#[derive(Deserialize)]
struct Metadata {
    status: u16,
    intermagnet: Intermagnet,
}

#[derive(Deserialize)]
struct Intermagnet {
    imo: Observatory,
    data_type: String,
    sampling_period: f64,
    reported_orientation: String,
}

#[derive(Deserialize)]
struct Observatory {
    iaga_code: String,
    name: String,
    coordinates: [f64; 3],
}

#[derive(Deserialize)]
struct Field {
    id: String,
    values: Vec<Option<f64>>,
}

fn bad() -> super::FeedError {
    super::FeedError::new("Invalid USGS geomagnetic time series")
}

fn valid_station_meta(imo: &Observatory, code: &str) -> bool {
    let [lon, lat, _] = imo.coordinates;
    let name_ok =
        !imo.name.is_empty() && imo.name.len() <= 80 && !imo.name.chars().any(char::is_control);
    let coords_ok = (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon);
    OBSERVATORIES.contains(&code) && imo.iaga_code == code && name_ok && coords_ok
}

fn valid_header(doc: &Response, code: &str, quality: &str) -> bool {
    let m = &doc.metadata.intermagnet;
    doc.kind == "Timeseries"
        && doc.metadata.status == 200
        && m.data_type == quality
        && m.reported_orientation == "XYZ"
        && m.sampling_period == 60.0
        && !doc.times.is_empty()
        && doc.times.len() <= 1500
        && valid_station_meta(&m.imo, code)
}

fn extract_axes(doc: &Response) -> Result<[&Vec<Option<f64>>; 3], super::FeedError> {
    let mut axes: [Option<&Vec<Option<f64>>>; 3] = [None; 3];
    for field in &doc.values {
        let i = match field.id.as_str() {
            "X" => 0,
            "Y" => 1,
            "Z" => 2,
            _ => continue,
        };
        if field.values.len() != doc.times.len() || axes[i].replace(&field.values).is_some() {
            return Err(bad());
        }
    }
    Ok([
        axes[0].ok_or_else(bad)?,
        axes[1].ok_or_else(bad)?,
        axes[2].ok_or_else(bad)?,
    ])
}

fn parse_samples(
    times: &[String],
    axes: [&Vec<Option<f64>>; 3],
) -> Result<Vec<Sample>, super::FeedError> {
    let mut samples = Vec::with_capacity(times.len());
    for (i, t) in times.iter().enumerate() {
        let stamp = DateTime::parse_from_rfc3339(t).map_err(|_| bad())?;
        let utc: u64 = stamp.timestamp().try_into().map_err(|_| bad())?;
        if stamp.timestamp_subsec_nanos() != 0
            || !utc.is_multiple_of(60)
            || samples.last().is_some_and(|v: &Sample| v.utc >= utc)
        {
            return Err(bad());
        }
        let nt = axes.map(|a| a[i].filter(|x| x.is_finite() && x.abs() <= 100_000.0));
        samples.push(Sample { utc, nt });
    }
    if !samples.iter().any(|v| v.nt.iter().any(Option::is_some)) {
        return Err(super::FeedError::new(
            "USGS has no field readings for this station/window",
        ));
    }
    Ok(samples)
}

pub(super) fn parse(body: &str, code: &str, quality: &str) -> Result<Station, super::FeedError> {
    let doc: Response = serde_json::from_str(body).map_err(|_| bad())?;
    if !valid_header(&doc, code, quality) {
        return Err(bad());
    }
    let axes = extract_axes(&doc)?;
    let samples = parse_samples(&doc.times, axes)?;
    let imo = &doc.metadata.intermagnet.imo;
    Ok(Station {
        code: code.into(),
        name: imo.name.clone(),
        lat: imo.coordinates[1],
        lon: imo.coordinates[0],
        quality: doc.metadata.intermagnet.data_type,
        samples,
    })
}

pub(super) fn fetch_station(
    agent: &ureq::Agent,
    code: &str,
    start: u64,
    end: u64,
) -> Result<Station, super::FeedError> {
    if !OBSERVATORIES.contains(&code) || end < start || end - start > 86_400 {
        return Err(super::FeedError::new("Invalid station or request window"));
    }
    let fmt = |t: u64| {
        DateTime::from_timestamp(i64::try_from(t).ok()?, 0)
            .map(|d| d.format("%Y-%m-%dT%H%%3A%M%%3A%SZ").to_string())
    };
    let err = || super::FeedError::new("Invalid USGS request timestamp");
    let url = format!(
        "{ENDPOINT}?id={code}&starttime={}&endtime={}&elements=X%2CY%2CZ&sampling_period=60&type=adjusted&format=json",
        fmt(start).ok_or_else(err)?,
        fmt(end).ok_or_else(err)?
    );
    let (data, ..) = super::get(agent, &url, LIMIT)?;
    parse(&data, code, "adjusted")
}

const DEMO_CMO_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/CMO.json.zlib"));
const DEMO_BOU_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/BOU.json.zlib"));
const DEMO_TUC_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/TUC.json.zlib"));

pub(super) fn demo_stations() -> Vec<Station> {
    [DEMO_CMO_ZLIB, DEMO_BOU_ZLIB, DEMO_TUC_ZLIB]
        .into_iter()
        .zip(OBSERVATORIES)
        .map(|(blob, code)| {
            let body = crate::asset_codec::inflate_zlib_str(blob);
            parse(&body, code, "adjusted").expect("trusted USGS demo fixture")
        })
        .collect()
}

pub(crate) fn demo_snapshot(snap: &mut crate::model::Snapshot) {
    static DATA: OnceLock<Arc<Array>> = OnceLock::new();
    let arr = DATA
        .get_or_init(|| {
            let mut stations = demo_stations().into_iter();
            Arc::new(std::array::from_fn(|_| stations.next()))
        })
        .clone();
    snap.lines
        .push("MAY 2024 G5 STORM — CMO / BOU / TUC ARCHIVE".into());
    snap.magnetometer = Some(arr);
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<super::Acquired, super::FeedError> {
    let end = (super::now() / 60) * 60 - 1200;
    let start = end - 6 * 3600;
    let mut first_error = None;
    let stations = OBSERVATORIES.map(|code| match fetch_station(agent, code, start, end) {
        Ok(station) => Some(station),
        Err(err) => {
            if first_error.is_none() {
                first_error = Some(err);
            }
            None
        }
    });
    let Some(observed) = stations
        .iter()
        .flatten()
        .filter_map(|s| s.samples.iter().rfind(|v| v.nt.iter().any(Option::is_some)))
        .map(|s| s.utc)
        .max()
    else {
        return Err(first_error.unwrap_or_else(|| super::FeedError::new("No observatory data")));
    };
    let mut snap = super::snapshot("magnetometer", "USGS GEOMAGNETISM", observed);
    if let Some(err) = first_error {
        snap.lines.push(format!("PARTIAL ARRAY: {}", err.message));
    } else {
        snap.lines
            .push("USGS 3-STATION XYZ ARRAY (CMO/BOU/TUC)".into());
    }
    snap.magnetometer = Some(Arc::new(stations));
    Ok(super::acquired(snap))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archived_g5_stations_keep_minute_time_and_three_components() {
        let stations = demo_stations();
        assert_eq!(stations.len(), 3);
        for st in stations {
            assert_eq!(st.samples.len(), 361);
            assert!(st.samples.last().unwrap().nt.iter().all(Option::is_some));
            assert!(st.change(1, 0).is_some());
            assert!(st.rate_mag(1).is_some());
            assert!(st.delta_mag(10).is_some());
        }
    }

    #[test]
    fn minute_change_never_bridges_gaps() {
        let mut s = demo_stations().remove(0);
        assert_eq!(s.change(0, 0), None);
        assert_eq!(s.change(1, 7), None);
        s.samples[0].nt[0] = None;
        assert_eq!(s.change(1, 0), None);
        assert!(s.change(1, 1).is_some());
        s.samples.remove(1);
        assert_eq!(s.change(1, 1), None);
    }
}
