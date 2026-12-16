//! NOAA NDBC five-day station text; one bounded request per buoy.
use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::{
    config::{Config, WAVE_DEFAULT_STATION, valid_wave_station},
    model::{WaveReport, WaveSample, now},
};
use sgp4::chrono::NaiveDate;
use std::{str::SplitAsciiWhitespace, sync::Arc};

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

#[derive(Clone, Copy)]
struct WaveColumns {
    height: usize,
    period: Option<usize>,
    direction: Option<usize>,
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
    let columns = wave_columns(&header)?;
    let first_hour = (clock / 3600).saturating_sub(23);
    let mut hours: [Option<WaveSample>; 24] = [None; 24];
    for line in lines.take(1800) {
        accept_wave_line(&mut hours, line, clock, first_hour, columns);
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

fn wave_columns(header: &[&str]) -> Result<WaveColumns, FeedError> {
    let column = |name| header.iter().position(|value| *value == name);
    let height = column("WVHT").ok_or_else(|| FeedError::new("Buoy has no wave-height column"))?;
    Ok(WaveColumns {
        height,
        period: column("DPD"),
        direction: column("MWD"),
    })
}

fn accept_wave_line(
    hours: &mut [Option<WaveSample>; 24],
    line: &str,
    clock: u64,
    first_hour: u64,
    columns: WaveColumns,
) {
    let mut fields = line.split_ascii_whitespace();
    let Some(time) = wave_timestamp(&mut fields).filter(|&time| time <= clock) else {
        return;
    };
    let Some(slot) = hour_slot(hours, time, first_hour) else {
        return;
    };
    if slot.is_some_and(|sample| sample.time >= time) {
        return;
    }
    if let Some(sample) = wave_sample(fields, time, columns) {
        *slot = Some(sample);
    }
}

fn hour_slot(
    hours: &mut [Option<WaveSample>; 24],
    time: u64,
    first_hour: u64,
) -> Option<&mut Option<WaveSample>> {
    let idx = (time / 3600).checked_sub(first_hour)?;
    hours.get_mut(idx as usize)
}

fn wave_timestamp(fields: &mut SplitAsciiWhitespace<'_>) -> Option<u64> {
    let (year, month, day) = wave_ymd(fields)?;
    let (hour, minute) = wave_hm(fields)?;
    let stamp = NaiveDate::from_ymd_opt(year, month, day)?
        .and_hms_opt(hour, minute, 0)?
        .and_utc()
        .timestamp();
    u64::try_from(stamp).ok()
}

fn wave_ymd(fields: &mut SplitAsciiWhitespace<'_>) -> Option<(i32, u32, u32)> {
    let year = fields.next()?.parse().ok()?;
    let month = fields.next()?.parse().ok()?;
    let day = fields.next()?.parse().ok()?;
    Some((year, month, day))
}

fn wave_hm(fields: &mut SplitAsciiWhitespace<'_>) -> Option<(u32, u32)> {
    let hour = fields.next()?.parse().ok()?;
    let minute = fields.next()?.parse().ok()?;
    Some((hour, minute))
}

fn wave_sample(
    fields: SplitAsciiWhitespace<'_>,
    time: u64,
    columns: WaveColumns,
) -> Option<WaveSample> {
    let mut meters = None;
    let mut dom_period = None;
    let mut from_deg = None;
    for (index, field) in fields.enumerate() {
        assign_wave_field(
            index + 5,
            field,
            columns,
            &mut meters,
            &mut dom_period,
            &mut from_deg,
        );
    }
    meters.map(|meters| WaveSample {
        time,
        meters,
        dom_period,
        from_deg,
    })
}

fn assign_wave_field(
    column: usize,
    field: &str,
    columns: WaveColumns,
    meters: &mut Option<f32>,
    dom_period: &mut Option<f32>,
    from_deg: &mut Option<u16>,
) {
    if column == columns.height {
        *meters = field
            .parse::<f32>()
            .ok()
            .filter(|value| (0.0..=80.0).contains(value));
    }
    if columns.period == Some(column) {
        *dom_period = field
            .parse::<f32>()
            .ok()
            .filter(|value| (0.1..=100.0).contains(value));
    }
    if columns.direction == Some(column) {
        *from_deg = field.parse::<u16>().ok().filter(|value| *value <= 360);
    }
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
