//! NOAA SWPC D-RAP global HF absorption grid (`4 deg lon x 2 deg lat`, `90x90` cells).
use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::{
    astro,
    model::{DRAP_H, DRAP_W, DrapReport, Snapshot},
};
use std::sync::{Arc, OnceLock};

const URL: &str = "https://services.swpc.noaa.gov/text/drap_global_frequencies.txt";
const INVALID: &str = "Invalid NOAA D-RAP timestamp or geographic grid";

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    fetch_url(agent, URL)
}

fn fetch_url(agent: &ureq::Agent, url: &str) -> Result<Acquired, FeedError> {
    let (raw, ..) = get(agent, url, 160 * 1024)?;
    let data = parse(&raw).ok_or_else(|| FeedError::new(INVALID))?;
    let mut snap = snapshot("drap", "NOAA SWPC / D-RAP", data.valid);
    snap.lines
        .push(format!("PEAK {:.1} MHz HF ABSORPTION", data.peak_mhz()));
    snap.drap = Some(Arc::new(data));
    Ok(acquired(snap))
}

fn parse(raw: &str) -> Option<DrapReport> {
    use sgp4::chrono::NaiveDateTime;
    let valid_str = raw
        .lines()
        .find_map(|line| line.strip_prefix("# Product Valid At :"))?;
    let valid = NaiveDateTime::parse_from_str(valid_str.trim(), "%Y-%m-%d %H:%M UTC").ok()?;
    let valid = u64::try_from(valid.and_utc().timestamp())
        .ok()
        .filter(|v| *v > 0)?;
    let header = raw
        .lines()
        .find(|line| line.trim_start().starts_with("-178 "))?;
    if !header
        .split_whitespace()
        .eq((0..DRAP_W).map(|x| (-178 + x as i32 * 4).to_string()))
    {
        return None;
    }
    let cells = parse_rows(raw)?;
    Some(DrapReport::new(valid, cells))
}

fn parse_rows(raw: &str) -> Option<Vec<u16>> {
    let mut cells = Vec::with_capacity(DRAP_W * DRAP_H);
    let mut rows = raw.lines().filter_map(|line| line.split_once('|'));
    for y in 0..DRAP_H {
        let (lat, row) = rows.next()?;
        if lat.trim().parse::<i32>().ok()? != 89 - y as i32 * 2 {
            return None;
        }
        let mut entries = row.split_whitespace();
        for _ in 0..DRAP_W {
            let value = entries.next()?.parse::<f32>().ok()?;
            if !(0.0..=100.0).contains(&value) {
                return None;
            }
            cells.push((value * 10.0).round() as u16);
        }
        if entries.next().is_some() {
            return None;
        }
    }
    rows.next().is_none().then_some(cells)
}

/// Deterministic offline D-RAP model anchored cleanly to the astronomical subsolar point
/// plus spherical geomagnetic polar-cap proton absorption ovals (M-class / R2-R3 simulated event).
pub(crate) fn demo(snap: &mut Snapshot, seed: u64) {
    static REPORTS: [OnceLock<Arc<DrapReport>>; 12] = [const { OnceLock::new() }; 12];
    let hour = seed % 12;
    let valid = 1_791_072_000 + hour * 3600;
    let report = REPORTS[hour as usize].get_or_init(|| Arc::new(demo_report(valid)));
    snap.observed = valid;
    snap.fetched = valid;
    snap.lines
        .push("SIMULATED R3 SOLAR FLARE & POLAR CAP HF ABSORPTION".into());
    snap.drap = Some(Arc::clone(report));
}

fn demo_report(valid: u64) -> DrapReport {
    use crate::orbit::{direction, dot};
    let sun = astro::subsolar_vec(valid);
    let north_pole = direction(astro::MAG_NORTH.0, astro::MAG_NORTH.1);
    let south_pole = direction(astro::MAG_SOUTH.0, astro::MAG_SOUTH.1);
    let mut cells = Vec::with_capacity(DRAP_W * DRAP_H);
    for y in 0..DRAP_H {
        let lat = 89.0 - y as f64 * 2.0;
        for x in 0..DRAP_W {
            let lon = -178.0 + x as f64 * 4.0;
            let p = direction(lat, lon);
            let flare = dot(p, sun).max(0.0).powf(1.45) * 26.5;
            let mag = dot(p, north_pole).max(dot(p, south_pole));
            let polar = ((mag - 0.88) / 0.12).clamp(0.0, 1.0).powf(1.6) * 16.0;
            let mhz = flare.max(polar).clamp(0.0, 35.0);
            cells.push((mhz * 10.0).round() as u16);
        }
    }
    DrapReport::new(valid, cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        let mut text = String::from("# Product Valid At : 2026-12-18 10:21 UTC\n");
        for x in 0..DRAP_W {
            text.push_str(&format!(" {:4}", -178 + x as i32 * 4));
        }
        text.push('\n');
        for y in 0..DRAP_H {
            text.push_str(&format!("{} |", 89 - y as i32 * 2));
            for x in 0..DRAP_W {
                text.push_str(if (x, y) == (0, 89) { " 23.6" } else { " 0.0" });
            }
            text.push('\n');
        }
        text
    }

    #[test]
    fn validates_axes_units_time_and_shape() {
        let raw = sample();
        let data = parse(&raw).unwrap();
        assert_eq!(data.valid, 1_797_589_260);
        assert!((data.sample(-89.0, -178.0) - 23.6).abs() < 0.01);
        assert!(parse(&raw.replace("23.6", "NaN")).is_none());
        assert!(parse(&raw.replace("23.6", "-1.0")).is_none());
        assert!(parse(&raw.replace("23.6", "")).is_none());
        assert!(parse(&raw.replace("87 |", "89 |")).is_none());
        assert!(parse(&raw.replace("-174", "-173")).is_none());
        assert!(parse(&raw.replace("10:21 UTC", "10:61 UTC")).is_none());
    }

    #[test]
    fn replays_tabular_product_over_http() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let raw = sample();
        let expected = parse(&raw).unwrap().valid;
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut stream = super::super::tests::accept_deadline(server).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let _ = stream.read(&mut [0; 512]);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                raw.len()
            )
            .unwrap();
            stream.write_all(raw.as_bytes()).unwrap();
        });
        let mut cfg = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(3)));
        cfg = cfg.proxy(None);
        let snap = fetch_url(&cfg.build().new_agent(), &format!("http://{addr}"))
            .unwrap()
            .snapshot;
        handle.join().unwrap();
        assert_eq!(snap.observed, expected);
        assert!(snap.drap.is_some());
    }
}
