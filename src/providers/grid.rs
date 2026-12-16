//! Great Britain national carbon intensity and electricity mix from NESO.
use super::{Acquired, FeedError, acquired, fetch_pair, get, snapshot};
use crate::model::{GridFuel, GridMix, GridPeriod, GridReport, Snapshot, now, sanitize};
use serde::Deserialize;
use sgp4::chrono::DateTime;
use std::{collections::BTreeMap, sync::Arc};

pub(crate) const PERIOD: u64 = 1800;
const LIMIT: usize = 64 * 1024;
const URL: &str = "https://api.carbonintensity.org.uk";

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    fetch_from(agent, URL, now())
}

fn fetch_from(agent: &ureq::Agent, endpoint: &str, clock: u64) -> Result<Acquired, FeedError> {
    let current = clock / PERIOD * PERIOD;
    let stamp = DateTime::from_timestamp(current as i64, 0)
        .ok_or_else(|| FeedError::new("Clock out of range"))?
        .format("%Y-%m-%dT%H:%MZ");
    let pair = fetch_pair(
        || {
            get(agent, &format!("{endpoint}/intensity/{stamp}/fw48h"), LIMIT)
                .and_then(|(body, _, _)| periods(&body, current))
        },
        || get(agent, &format!("{endpoint}/generation"), LIMIT).and_then(|(body, _, _)| mix(&body)),
    )?;
    let periods = pair.left.unwrap_or_default();
    let mix = pair.right;
    let observed = periods
        .iter()
        .rev()
        .find(|p| p.actual.is_some() && p.start <= current)
        .map_or(0, |p| p.start)
        .max(mix.as_ref().map_or(0, |m| m.start));
    let mut snap = snapshot(
        "grid",
        "NESO Carbon Intensity API (Great Britain)",
        observed,
    );
    snap.grid = Some(Arc::new(GridReport {
        intensity_fetched: (!periods.is_empty()).then_some(snap.fetched),
        periods,
        mix,
        ..GridReport::default()
    }));
    Ok(acquired(snap).respecting_retry_after(pair.retry_after))
}

/// Join only the missing half of a partial refresh, without advancing its age.
pub(super) fn retain_partial(previous: &Snapshot, fresh: &mut Snapshot) {
    let (Some(old), Some(current)) = (previous.grid.as_deref(), fresh.grid.as_mut()) else {
        return;
    };
    let current = Arc::make_mut(current);
    let fetched = old.intensity_fetched.unwrap_or(previous.fetched);
    if current.periods.is_empty()
        && !old.periods.is_empty()
        && fresh.fetched.saturating_sub(fetched) <= 6 * 3600
    {
        current.periods.clone_from(&old.periods);
        current.intensity_fetched = Some(fetched);
        current.intensity_cached = true;
    }
    if current.mix.is_none()
        && let Some(mix) = &old.mix
        && fresh.fetched.saturating_sub(mix.start) <= 2 * 3600
    {
        current.mix = Some(mix.clone());
        current.mix_cached = true;
    }
}

#[derive(Deserialize)]
struct Response<T> {
    data: T,
}

#[derive(Deserialize)]
struct PeriodRow {
    from: String,
    to: String,
    intensity: Intensity,
}

#[derive(Deserialize)]
struct Intensity {
    actual: Option<i64>,
    forecast: Option<i64>,
}

#[derive(Deserialize)]
struct MixRow {
    from: String,
    to: String,
    generationmix: Vec<FuelRow>,
}

#[derive(Deserialize)]
struct FuelRow {
    fuel: String,
    perc: f64,
}

fn timestamp(value: &str) -> Option<u64> {
    // NESO uses minute-precision UTC strings (e.g. 12:30Z).
    let dt = sgp4::chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%MZ").ok()?;
    let t = u64::try_from(dt.and_utc().timestamp()).ok()?;
    t.is_multiple_of(PERIOD).then_some(t)
}

fn half_hour(from: &str, to: &str) -> Option<u64> {
    let start = timestamp(from)?;
    let end = timestamp(to)?;
    (start.checked_add(PERIOD)? == end).then_some(start)
}

fn intensity(value: Option<i64>) -> Option<u16> {
    let value = value?;
    (0..=2000).contains(&value).then_some(value as u16)
}

fn periods(raw: &str, current: u64) -> Result<Vec<GridPeriod>, FeedError> {
    let response: Response<Vec<PeriodRow>> =
        serde_json::from_str(raw).map_err(|_| FeedError::new("NESO intensity unavailable"))?;
    let periods: BTreeMap<_, _> = response
        .data
        .into_iter()
        .filter_map(|row| {
            let start = half_hour(&row.from, &row.to)?;
            if !(current.saturating_sub(PERIOD)..current.saturating_add(48 * 3600)).contains(&start)
            {
                return None;
            }
            let actual = intensity(row.intensity.actual).filter(|_| start <= current);
            let forecast = intensity(row.intensity.forecast);
            (actual.is_some() || forecast.is_some()).then_some((
                start,
                GridPeriod {
                    start,
                    actual,
                    forecast,
                },
            ))
        })
        .collect();
    if periods.is_empty() {
        return Err(FeedError::new("No usable NESO intensity periods"));
    }
    Ok(periods.into_values().collect())
}

fn mix(raw: &str) -> Result<GridMix, FeedError> {
    let response: Response<MixRow> =
        serde_json::from_str(raw).map_err(|_| FeedError::new("NESO generation mix unavailable"))?;
    let start = half_hour(&response.data.from, &response.data.to)
        .ok_or_else(|| FeedError::new("Invalid generation mix period"))?;
    let mut fuels: Vec<_> = response
        .data
        .generationmix
        .into_iter()
        .filter_map(|r| {
            if !(0.0..=100.0).contains(&r.perc) {
                return None;
            }
            let name: String = sanitize(&r.fuel).chars().take(16).collect();
            (!name.trim().is_empty()).then_some(GridFuel {
                name,
                percent: r.perc,
            })
        })
        .collect();
    if fuels.is_empty() {
        return Err(FeedError::new("No usable NESO generation shares"));
    }
    fuels.sort_by(|a, b| b.percent.total_cmp(&a.percent));
    fuels.truncate(16);
    Ok(GridMix { start, fuels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_refresh_retains_independent_sources_without_resetting_their_age() {
        let t = 1_800_000_000;
        let mix = GridMix {
            start: t - PERIOD,
            fuels: vec![],
        };
        let periods = vec![GridPeriod {
            start: t,
            actual: None,
            forecast: Some(145),
        }];
        let old = Snapshot {
            fetched: t,
            grid: Some(Arc::new(GridReport {
                periods: periods.clone(),
                mix: Some(mix.clone()),
                ..GridReport::default()
            })),
            ..Snapshot::default()
        };

        let mut with_mix = Snapshot {
            fetched: t + 3600,
            grid: Some(Arc::new(GridReport {
                mix: Some(mix),
                ..GridReport::default()
            })),
            ..Snapshot::default()
        };
        retain_partial(&old, &mut with_mix);
        let grid = with_mix.grid.as_ref().unwrap();
        assert!(grid.intensity_cached);
        assert_eq!(grid.intensity_fetched, Some(t));
        assert_eq!(grid.periods[0].forecast, Some(145));
        assert!(!grid.mix_cached);

        let mut expired = Snapshot {
            fetched: t + 6 * 3600 + 1,
            grid: Some(Arc::new(GridReport::default())),
            ..Snapshot::default()
        };
        retain_partial(&with_mix, &mut expired);
        let grid = expired.grid.unwrap();
        assert!(grid.periods.is_empty());
        assert!(grid.mix.is_none());

        let mut with_intensity = Snapshot {
            fetched: t + 60,
            grid: Some(Arc::new(GridReport {
                periods,
                intensity_fetched: Some(t + 60),
                ..GridReport::default()
            })),
            ..Snapshot::default()
        };
        retain_partial(&old, &mut with_intensity);
        let grid = with_intensity.grid.unwrap();
        assert!(!grid.intensity_cached);
        assert!(grid.mix_cached);
        assert_eq!(grid.mix.as_ref().unwrap().start, t - PERIOD);
    }

    #[test]
    fn http_feed_keeps_intensity_and_cooldown_if_generation_is_throttled() {
        use crate::providers::tests::accept_deadline;
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let endpoint = TcpListener::bind("127.0.0.1:0").unwrap();
        let generation = endpoint.try_clone().unwrap();
        let url = format!("http://{}", endpoint.local_addr().unwrap());
        let server = thread::spawn(move || {
            let fixtures = [
                (
                    endpoint,
                    "/intensity/2026-12-16T12:00Z/fw48h",
                    r#"{"data":[{"from":"2026-12-16T12:00Z","to":"2026-12-16T12:30Z","intensity":{"actual":null,"forecast":123}}]}"#,
                ),
                (generation, "/generation", r#"{"error":"unavailable"}"#),
            ];
            for (listener, path, response) in fixtures {
                let mut stream = accept_deadline(listener).expect("request");
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.contains(path), "{line}");
                while !line.trim_end().is_empty() {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                }
                let status = if path == "/generation" {
                    "503 Service Unavailable\r\nRetry-After: 250"
                } else {
                    "200 OK"
                };
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                    response.len()
                )
                .unwrap();
            }
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let result = fetch_from(&agent, &url, timestamp("2026-12-16T12:00Z").unwrap() + 91);
        server.join().unwrap();
        let partial = result.unwrap();
        assert_eq!(partial.retry_after, Some(250));
        let report = partial.snapshot.grid.unwrap();
        assert_eq!(report.periods[0].forecast, Some(123));
        assert_eq!(report.periods[0].actual, None);
        assert!(report.mix.is_none());
    }

    #[test]
    fn periods_validate_utc_duration_and_preserve_gaps_and_unknowns() {
        let now = timestamp("2026-12-16T12:00Z").unwrap();
        let raw = r#"{"data":[
            {"from":"2026-12-16T13:30Z","to":"2026-12-16T14:00Z","intensity":{"actual":99,"forecast":83}},
            {"from":"2026-12-16T11:30Z","to":"2026-12-16T12:00Z","intensity":{"actual":115,"forecast":110}},
            {"from":"2026-12-16T12:30Z","to":"2026-12-16T13:30Z","intensity":{"actual":101,"forecast":99}},
            {"from":"2026-12-16T13:00Z","to":"2026-12-16T13:30Z","intensity":{"actual":null,"forecast":-1}}]}"#;
        let periods = periods(raw, now).unwrap();
        assert_eq!(periods.len(), 2);
        assert_eq!(periods[0].start, now - PERIOD);
        assert_eq!(periods[0].actual, Some(115));
        assert_eq!(periods[1].start, now + 3 * PERIOD);
        assert_eq!(periods[1].actual, None);
        assert_eq!(periods[1].forecast, Some(83));
    }

    #[test]
    fn mix_orders_supplied_percentages_without_inventing_missing_share() {
        let raw = r#"{"data":{"from":"2026-12-16T12:00Z","to":"2026-12-16T12:30Z","generationmix":[
            {"fuel":"gas","perc":32.3},{"fuel":"wind","perc":52.2},
            {"fuel":"too-large","perc":104},{"fuel":"negative","perc":-4}]}}"#;
        let mix = mix(raw).unwrap();
        assert_eq!(mix.fuels.len(), 2);
        assert_eq!(mix.fuels[0].name, "wind");
        assert_eq!(mix.fuels[0].percent, 52.2);
        assert_eq!(mix.fuels[1].name, "gas");
    }
}
