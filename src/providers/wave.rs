//! NOAA NDBC five-day station text; one bounded request per buoy.
use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::{
    config::{Config, WAVE_DEFAULT_STATION, valid_wave_station},
    model::{WaveReport, WaveSample, now},
};
use sgp4::chrono::NaiveDate;
use std::sync::Arc;

const URL: &str = "https://www.ndbc.noaa.gov/data/5day2";

pub(super) fn station(config: &Config) -> &str {
    config
        .wave_station
        .as_deref()
        .map(str::trim)
        .filter(|s| valid_wave_station(s))
        .unwrap_or(WAVE_DEFAULT_STATION)
}

pub(super) fn fetch(agent: &ureq::Agent, station: &str) -> Result<Acquired, FeedError> {
    fetch_from(agent, URL, station, now())
}

fn fetch_from(
    agent: &ureq::Agent,
    base: &str,
    station: &str,
    clock: u64,
) -> Result<Acquired, FeedError> {
    let (body, _, _) = get(agent, &format!("{base}/{station}_5day.txt"), 256 * 1024)?;
    let report = parse(&body, station, clock)?;
    let observed = report
        .hours
        .iter()
        .flatten()
        .map(|r| r.time)
        .max()
        .unwrap_or(0);
    let mut snap = snapshot("wave", "NOAA National Data Buoy Center", observed);
    snap.lines
        .push(format!("Buoy {station} / wave observations"));
    snap.wave = Some(Arc::new(report));
    Ok(acquired(snap))
}

fn parse(body: &str, station: &str, clock: u64) -> Result<WaveReport, FeedError> {
    let mut lines = body.lines();
    let header: Vec<_> = lines
        .next()
        .unwrap_or_default()
        .split_ascii_whitespace()
        .collect();
    if header.get(..5) != Some(&["#YY", "MM", "DD", "hh", "mm"]) {
        return Err(FeedError::new("Unexpected NOAA buoy header"));
    }
    let get_col = |name| header.iter().position(|v| *v == name);
    let height = get_col("WVHT").ok_or_else(|| FeedError::new("Buoy has no wave-height column"))?;
    let period = get_col("DPD");
    let direction = get_col("MWD");
    let first_hour = (clock / 3600).saturating_sub(23);
    let mut hours: [Option<WaveSample>; 24] = [None; 24];
    for line in lines.take(1800) {
        let mut fields = line.split_ascii_whitespace();
        let date = (|| {
            let y = fields.next()?.parse().ok()?;
            let m = fields.next()?.parse().ok()?;
            let d = fields.next()?.parse().ok()?;
            let h = fields.next()?.parse().ok()?;
            let min = fields.next()?.parse().ok()?;
            let stamp = NaiveDate::from_ymd_opt(y, m, d)?
                .and_hms_opt(h, min, 0)?
                .and_utc()
                .timestamp();
            u64::try_from(stamp).ok()
        })();
        let Some(time) = date.filter(|&t| t <= clock) else {
            continue;
        };
        let Some(slot) = (time / 3600)
            .checked_sub(first_hour)
            .and_then(|idx| hours.get_mut(idx as usize))
        else {
            continue;
        };
        if slot.is_some_and(|s| s.time >= time) {
            continue;
        }
        let mut value = None;
        let mut dom_period = None;
        let mut from_deg = None;
        for (i, field) in fields.enumerate() {
            let col = i + 5;
            if col == height {
                value = field
                    .parse::<f32>()
                    .ok()
                    .filter(|x| (0.0..=80.0).contains(x));
            }
            if Some(col) == period {
                dom_period = field
                    .parse::<f32>()
                    .ok()
                    .filter(|x| (0.1..=100.0).contains(x));
            }
            if Some(col) == direction {
                from_deg = field.parse::<u16>().ok().filter(|x| *x <= 360);
            }
        }
        if let Some(meters) = value {
            *slot = Some(WaveSample {
                time,
                meters,
                dom_period,
                from_deg,
            });
        }
    }
    if hours.iter().all(Option::is_none) {
        return Err(FeedError::new(
            "No wave measurements in the last 24 hourly bins",
        ));
    }
    Ok(WaveReport {
        station: station.into(),
        hours,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buoy_rows_keep_gaps_and_latest_valid_height_with_optional_period() {
        let data = "#YY MM DD hh mm MWD DPD WVHT\n#yr mo dy hr mn degT sec m\n2026 12 16 12 20 283 MM 2.1\n2026 12 16 12 00 110 14 3.0\n2026 12 16 11 20 MM MM MM\n2026 12 16 10 20 299 13 2.5\n2026 12 16 12 50 50 11 7.0\n";
        let clock = NaiveDate::from_ymd_opt(2026, 12, 16)
            .unwrap()
            .and_hms_opt(12, 30, 0)
            .unwrap()
            .and_utc()
            .timestamp() as u64;
        let report = parse(data, "46026", clock).unwrap();
        assert_eq!(report.hours[23].unwrap().meters, 2.1);
        assert_eq!(report.hours[23].unwrap().dom_period, None);
        assert_eq!(report.hours[23].unwrap().from_deg, Some(283));
        assert!(report.hours[22].is_none());
        assert_eq!(report.hours[21].unwrap().dom_period, Some(13.0));
    }
    #[test]
    fn five_day_observations_travel_through_the_http_entry_point() {
        use crate::providers::tests::accept_deadline;
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::time::Duration;

        const BODY: &str = "#YY MM DD hh mm WDIR WSPD GST WVHT DPD APD MWD PRES ATMP WTMP DEWP VIS PTDY TIDE\n#yr mo dy hr mn degT m/s m/s m sec sec degT hPa degC degC degC nmi hPa ft\n2026 12 16 12 20 80 4.0 5.0 2.1 14 8.4 283 1020.1 MM MM MM MM MM MM\n2026 12 16 12 10 90 4.0 5.0 MM MM MM MM 1020.1 MM 16.8 MM MM MM MM\n2026 12 16 11 50 90 3.0 4.0 2.4 14 9.1 295 1020.2 MM 16.8 MM MM MM MM\n";
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut stream = accept_deadline(listener).expect("request");
            let mut line = String::new();
            BufReader::new(&mut stream).read_line(&mut line).unwrap();
            assert!(line.starts_with("GET /46026_5day.txt "));
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{BODY}",
                BODY.len()
            )
            .unwrap();
        });
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let clock = NaiveDate::from_ymd_opt(2026, 12, 16)
            .unwrap()
            .and_hms_opt(12, 30, 0)
            .unwrap()
            .and_utc()
            .timestamp() as u64;
        let snap = fetch_from(&agent, &base, "46026", clock).unwrap().snapshot;
        let report = snap.wave.unwrap();
        assert_eq!(report.station, "46026");
        assert_eq!(report.hours.iter().flatten().count(), 2);
        assert_eq!(report.hours[23].unwrap().meters, 2.1);
        assert_eq!(report.hours[23].unwrap().dom_period, Some(14.0));
        server.join().unwrap();
    }
}
