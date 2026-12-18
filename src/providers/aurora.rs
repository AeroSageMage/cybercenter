//! NOAA SWPC OVATION geographic grid. The two timestamps are never interchangeable.
use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::model::AuroraForecast;
use serde::Deserialize;
use std::sync::Arc;

const URL: &str = "https://services.swpc.noaa.gov/json/ovation_aurora_latest.json";

#[derive(Deserialize)]
struct Product {
    #[serde(rename = "Observation Time")]
    observed: String,
    #[serde(rename = "Forecast Time")]
    valid: String,
    coordinates: Vec<[i16; 3]>,
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    fetch_url(agent, URL)
}

fn fetch_url(agent: &ureq::Agent, url: &str) -> Result<Acquired, FeedError> {
    let (raw, ..) = get(agent, url, 2 * 1024 * 1024)?;
    let forecast = parse(&raw)?;
    let mut snap = snapshot("aurora", "NOAA SWPC / OVATION", forecast.observed);
    snap.lines
        .push("OVATION / GEOGRAPHIC AURORAL FORECAST".into());
    snap.aurora = Some(Arc::new(forecast));
    Ok(acquired(snap))
}

fn parse(raw: &str) -> Result<AuroraForecast, FeedError> {
    let p: Product =
        serde_json::from_str(raw).map_err(|_| FeedError::new("Invalid NOAA OVATION product"))?;
    let observed = epoch(&p.observed)?;
    let valid = epoch(&p.valid)?;
    if valid < observed {
        return Err(FeedError::new("OVATION forecast precedes observation"));
    }
    Ok(AuroraForecast::new(observed, valid, grid(p.coordinates)?))
}

fn epoch(s: &str) -> Result<u64, FeedError> {
    sgp4::chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .and_then(|t| u64::try_from(t.timestamp()).ok())
        .filter(|&t| t > 0)
        .ok_or_else(|| FeedError::new("Invalid OVATION timestamp"))
}

fn cell_in_range(lon: i16, lat: i16, value: i16) -> bool {
    (0..360).contains(&lon) && (-90..=90).contains(&lat) && (0..=100).contains(&value)
}

fn grid(rows: Vec<[i16; 3]>) -> Result<Vec<u8>, FeedError> {
    if rows.len() != AuroraForecast::CELLS {
        return Err(FeedError::new("Incomplete OVATION grid"));
    }
    let mut grid = vec![u8::MAX; AuroraForecast::CELLS];
    for [lon, lat, value] in rows {
        if !cell_in_range(lon, lat, value) {
            return Err(FeedError::new("Out-of-range OVATION grid cell"));
        }
        let i = (lat + 90) as usize * AuroraForecast::WIDTH + lon as usize;
        if grid[i] != u8::MAX {
            return Err(FeedError::new("Duplicate OVATION grid cell"));
        }
        grid[i] = value as u8;
    }
    Ok(grid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coordinates() -> Vec<[i16; 3]> {
        (0..360)
            .rev()
            .flat_map(|x| (-90..=90).map(move |y| [x, y, 0]))
            .collect()
    }

    fn set_cell(rows: &mut [[i16; 3]], lon: i16, lat: i16, value: i16) {
        let idx = (359 - lon) as usize * AuroraForecast::HEIGHT + (lat + 90) as usize;
        assert_eq!(rows[idx][0], lon);
        assert_eq!(rows[idx][1], lat);
        rows[idx][2] = value;
    }

    #[test]
    fn valid_grid_orders_by_coordinate_and_interpolates_across_antimeridian() {
        let mut rows = coordinates();
        let p = rows.len() - 1;
        rows[p][2] = 20; // (0, +90)
        rows[180][2] = 40; // (359, +90)
        let raw = serde_json::json!({
            "Observation Time": "2026-12-17T19:37:00Z",
            "Forecast Time": "2026-12-17T20:52:00Z",
            "coordinates": rows
        });
        let f = parse(&raw.to_string()).unwrap();
        assert_eq!(f.valid - f.observed, 75 * 60);
        assert_eq!(f.peaks, [40, 0]);
        assert_eq!(f.sample(-0.5, 90.0), 30.0);
        assert_eq!(f.sample(359.5, 90.0), 30.0);
    }

    #[test]
    fn derived_edge_edge_min_and_area_track_both_hemispheres() {
        let mut rows = coordinates();
        set_cell(&mut rows, 15, 58, 9);
        set_cell(&mut rows, 15, 62, 10);
        set_cell(&mut rows, 15, 68, 45);
        set_cell(&mut rows, 200, -64, 30);
        set_cell(&mut rows, 200, -72, 60);
        let raw = serde_json::json!({
            "Observation Time": "2026-12-17T19:37:00Z",
            "Forecast Time": "2026-12-17T20:07:00Z",
            "coordinates": rows
        });
        let f = parse(&raw.to_string()).unwrap();
        assert_eq!(f.peaks, [45, 60]);
        assert_eq!(f.edge[0][15], 62);
        assert_eq!(f.edge[0][16], AuroraForecast::NO_EDGE);
        assert_eq!(f.edge[1][200], 64);
        assert_eq!(f.edge_min, [62, 64]);
        let unit = (crate::orbit::EARTH_KM * std::f64::consts::PI / 180.0).powi(2) * 1e-6;
        let cos_deg = |deg: f64| deg.to_radians().cos();
        let north_expected = (unit * (cos_deg(62.0) + cos_deg(68.0))) as f32;
        let south_expected = (unit * (cos_deg(64.0) + cos_deg(72.0))) as f32;
        assert!((f.area_mkm2[0] - north_expected).abs() < 1e-5);
        assert!((f.area_mkm2[1] - south_expected).abs() < 1e-5);
    }

    #[test]
    fn worker_transport_decodes_and_normalizes_a_noaa_response() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            time::Duration,
        };
        let body = std::env::var_os("CYBERCENTER_TEST_OVATION_PAYLOAD")
            .map(|p| std::fs::read_to_string(p).expect("recorded NOAA payload"))
            .unwrap_or_else(|| {
                serde_json::json!({
                    "Observation Time": "2026-12-17T19:37:00Z",
                    "Forecast Time": "2026-12-17T20:52:00Z",
                    "coordinates": coordinates()
                })
                .to_string()
            });
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/ovation.json", server.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut socket = super::super::tests::accept_deadline(server).expect("local request");
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = [0; 4096];
            assert!(socket.read(&mut request).unwrap() > 0);
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let config = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(4)))
            .build();
        let got = fetch_url(&config.into(), &url).unwrap().snapshot;
        worker.join().unwrap();
        let m = got.aurora.as_deref().unwrap();
        assert_eq!(got.observed, m.observed);
        assert!(m.valid >= m.observed);
        assert_eq!(m.grid.len(), AuroraForecast::CELLS);
        assert_eq!(got.source, "NOAA SWPC / OVATION");
    }

    #[test]
    fn rejects_partial_duplicate_and_out_of_range_grids() {
        let mut rows = coordinates();
        rows[0][2] = 101;
        assert!(grid(rows.clone()).is_err());
        rows[0] = [360, 0, 10];
        assert!(grid(rows.clone()).is_err());
        rows[0] = [0, 91, 10];
        assert!(grid(rows.clone()).is_err());
        rows[0] = [0, -90, -1];
        assert!(grid(rows.clone()).is_err());
        rows[0] = rows[1];
        assert!(grid(rows.clone()).is_err());
        rows.pop();
        assert!(grid(rows).is_err());
    }

    #[test]
    fn rejects_invalid_payloads_and_reversed_timestamps() {
        assert!(parse("not-json").is_err());
        let rows = coordinates();
        let reversed = serde_json::json!({
            "Observation Time": "2026-12-17T20:52:00Z",
            "Forecast Time": "2026-12-17T19:37:00Z",
            "coordinates": rows
        });
        assert!(parse(&reversed.to_string()).is_err());
        let bad_time = serde_json::json!({
            "Observation Time": "1970-01-01T00:00:00Z",
            "Forecast Time": "2026-12-17T20:52:00Z",
            "coordinates": coordinates()
        });
        assert!(parse(&bad_time.to_string()).is_err());
    }
}
