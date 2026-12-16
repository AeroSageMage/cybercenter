use super::{Acquired, FeedError, acquired, get, indexed_locations, snapshot};
use crate::{
    config::{City, Config},
    model::{CityWeather, ForecastDay, Point, Snapshot, sanitize},
};
use serde_json::Value;

const FORECAST: &str = "https://api.open-meteo.com/v1/forecast";

pub(super) fn fetch(agent: &ureq::Agent, config: &Config) -> Result<Acquired, FeedError> {
    fetch_from(agent, FORECAST, config)
}

fn fetch_from(agent: &ureq::Agent, endpoint: &str, config: &Config) -> Result<Acquired, FeedError> {
    let cities = &config.cities[..config.cities.len().min(16)];
    if cities.is_empty() {
        return Ok(acquired(snapshot("weather", "Open-Meteo", 0)));
    }
    let lat = cities
        .iter()
        .map(|city| city.lat.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let lon = cities
        .iter()
        .map(|city| city.lon.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let url = format!(
        "{endpoint}?latitude={lat}&longitude={lon}&current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m,wind_direction_10m&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,wind_speed_10m_max&forecast_days=7&wind_speed_unit=ms&timezone=auto"
    );
    let (raw, _, _) = get(agent, &url, 128 * 1024)?;
    parse_batch(&raw, cities).map(acquired)
}

fn parse_batch(raw: &str, cities: &[City]) -> Result<Snapshot, FeedError> {
    let json: Value = serde_json::from_str(raw)
        .map_err(|_| FeedError::new("Invalid Open-Meteo forecast response"))?;
    let rows = forecast_rows(json, cities.len())?;
    let indexed = indexed_locations(rows, cities.len(), location_index)?;
    let mut snap = snapshot("weather", "Open-Meteo", 0);
    add_forecast_cities(&mut snap, cities, indexed);
    if snap.weather.is_empty() {
        return Err(FeedError::new(
            "No requested city had a usable weather forecast",
        ));
    }
    Ok(snap)
}

fn forecast_rows(json: Value, city_count: usize) -> Result<Vec<Value>, FeedError> {
    match json {
        Value::Array(rows) => Ok(rows),
        Value::Object(_) if city_count == 1 => Ok(vec![json]),
        _ => Err(FeedError::new("Open-Meteo did not return a forecast batch")),
    }
}

fn location_index(row: &Value) -> Option<usize> {
    let fields = row.as_object()?;
    match fields.get("location_id") {
        None => Some(0),
        Some(id) => usize::try_from(id.as_u64()?).ok(),
    }
}

fn add_forecast_cities(snap: &mut Snapshot, cities: &[City], indexed: Vec<Option<Value>>) {
    for (city, row) in cities.iter().zip(indexed) {
        add_forecast_city(snap, city, row);
    }
}

fn add_forecast_city(snap: &mut Snapshot, city: &City, row: Option<Value>) {
    let Some(row) = row else {
        return;
    };
    if let Ok((weather, observed)) = parse(&row, &city.name) {
        add_city(snap, city, weather, observed);
    }
}

fn add_city(snap: &mut Snapshot, city: &City, weather: CityWeather, observed: u64) {
    snap.observed = snap.observed.max(observed);
    snap.lines
        .push(format!("{}  {:.1}°C", weather.city, weather.temperature));
    snap.points.push(Point {
        lat: city.lat,
        lon: city.lon,
        label: weather.city.clone(),
        value: weather.temperature,
        ..Point::default()
    });
    snap.values.push(weather.temperature);
    snap.weather.push(weather);
}

fn parse(json: &Value, name: &str) -> Result<(CityWeather, u64), FeedError> {
    let c = &json["current"];
    let local_time = c["time"].as_str().unwrap_or("");
    let offset = json["utc_offset_seconds"].as_i64().unwrap_or(0);
    let observed = sgp4::chrono::NaiveDateTime::parse_from_str(local_time, "%Y-%m-%dT%H:%M")
        .map(|dt| dt.and_utc().timestamp().saturating_sub(offset).max(0) as u64)
        .unwrap_or(0);
    let weather = CityWeather {
        city: sanitize(name),
        temperature: c["temperature_2m"]
            .as_f64()
            .ok_or_else(|| FeedError::new("weather missing temperature"))?,
        code: c["weather_code"].as_u64(),
        feels: c["apparent_temperature"].as_f64(),
        humidity: c["relative_humidity_2m"].as_f64(),
        wind_ms: c["wind_speed_10m"].as_f64(),
        wind_deg: c["wind_direction_10m"].as_f64(),
        local_time: sanitize(local_time),
        days: forecast(&json["daily"]),
    };
    Ok((weather, observed))
}

fn forecast(d: &Value) -> Vec<ForecastDay> {
    let Some(dates) = d["time"].as_array() else {
        return Vec::new();
    };
    dates
        .iter()
        .enumerate()
        .take(7)
        .filter_map(|(i, date)| {
            Some(ForecastDay {
                date: sanitize(date.as_str()?),
                code: d["weather_code"][i].as_u64(),
                high: d["temperature_2m_max"][i].as_f64(),
                low: d["temperature_2m_min"][i].as_f64(),
                rain_pct: d["precipitation_probability_max"][i].as_f64(),
                wind_ms: d["wind_speed_10m_max"][i].as_f64(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn city(name: &str, lat: f64) -> City {
        City {
            name: name.into(),
            lat,
            lon: 0.0,
        }
    }

    #[test]
    fn local_observation_and_partial_forecast() {
        let raw = r#"{"utc_offset_seconds":7200,"current":{"time":"1970-01-02T02:00","temperature_2m":12.5},"daily":{"time":["2026-10-01","2026-10-02"],"weather_code":[61,null],"temperature_2m_max":[17],"precipitation_probability_max":[80]}}"#;
        let snap = parse_batch(raw, &[city("Oslo", 1.0)]).unwrap();
        let weather = &snap.weather[0];
        assert_eq!(snap.observed, 86400);
        assert_eq!(weather.days.len(), 2);
        assert_eq!(weather.days[0].rain_pct, Some(80.0));
        assert!(weather.days[1].high.is_none() && weather.wind_ms.is_none());
        assert!(parse_batch("{}", &[city("Oslo", 1.0)]).is_err());
    }

    #[test]
    fn batch_orders_valid_cities_and_uses_each_locations_utc_offset() {
        let cities = [city("West", 1.0), city("Missing", 2.0), city("East", 3.0)];
        let raw = r#"[
          {"location_id":2,"utc_offset_seconds":32400,"current":{"time":"1970-01-02T09:00","temperature_2m":27}},
          {"utc_offset_seconds":-28800,"current":{"time":"1970-01-01T16:00","temperature_2m":13}},
          {"location_id":1,"current":{"temperature_2m":null}}
        ]"#;
        let snap = parse_batch(raw, &cities).unwrap();
        assert_eq!(snap.observed, 86400);
        assert_eq!(
            snap.weather
                .iter()
                .map(|w| w.city.as_str())
                .collect::<Vec<_>>(),
            ["West", "East"]
        );
        assert_eq!(snap.weather[0].local_time, "1970-01-01T16:00");
        assert_eq!(snap.weather[1].local_time, "1970-01-02T09:00");
        assert_eq!(snap.points[1].lat, 3.0);
    }

    #[test]
    fn http_weather_sends_one_request_for_the_batch_and_never_fans_out() {
        use crate::providers::tests::accept_deadline;
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let config = Config {
            cities: vec![city("West", 1.0), city("Mid", 2.0), city("East", 3.0)],
            ..Config::default()
        };
        for (status, raw) in [
            (
                "200 OK",
                r#"[{"current":{"temperature_2m":12}},{"location_id":1,"current":{"temperature_2m":9}},{"location_id":2,"current":{"temperature_2m":22}}]"#,
            ),
            ("429 Too Many Requests\r\nRetry-After: 75", ""),
        ] {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let watch = server.try_clone().unwrap();
            let endpoint = format!("http://{}/forecast", server.local_addr().unwrap());
            let thread = thread::spawn(move || {
                let mut stream = accept_deadline(server).expect("batch request");
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                for q in [
                    "latitude=1,2,3",
                    "longitude=0,0,0",
                    "timezone=auto",
                    "forecast_days=7",
                    "wind_speed_unit=ms",
                ] {
                    assert!(line.contains(q), "{line}");
                }
                while !line.trim_end().is_empty() {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                }
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{raw}",
                    raw.len()
                )
                .unwrap();
            });
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(1)))
                .build()
                .into();
            let result = fetch_from(&agent, &endpoint, &config);
            thread.join().unwrap();
            watch.set_nonblocking(true).unwrap();
            assert!(
                matches!(watch.accept(),Err(err) if err.kind() == std::io::ErrorKind::WouldBlock)
            );
            if status == "200 OK" {
                let weather = result.unwrap().snapshot.weather;
                assert_eq!(
                    weather.iter().map(|w| w.temperature).collect::<Vec<_>>(),
                    [12.0, 9.0, 22.0]
                );
            } else {
                assert_eq!(result.err().unwrap().retry_after, Some(75));
            }
        }
    }

    #[test]
    fn ambiguous_indexes_and_wholly_unavailable_batches_fail_closed() {
        let cities = [city("One", 1.0), city("Two", 2.0)];
        for bad in [
            r#"[{"location_id":1},{"location_id":1}]"#,
            r#"[{"location_id":5,"current":{"temperature_2m":22}}]"#,
            r#"[{},{"location_id":1,"error":true}]"#,
            r#"[{"location_id":null,"current":{"temperature_2m":22}}]"#,
        ] {
            assert!(parse_batch(bad, &cities).is_err(), "{bad}");
        }
    }
}
