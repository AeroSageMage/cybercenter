use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::{
    config::{City, Config},
    model::{CityWeather, ForecastDay, Point, Snapshot, sanitize},
};
use serde_json::Value;

pub(super) fn fetch(agent: &ureq::Agent, config: &Config) -> Result<Acquired, FeedError> {
    collect(config, |city| load_city(agent, city)).map(acquired)
}

fn load_city(agent: &ureq::Agent, city: &City) -> Result<(CityWeather, u64), FeedError> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m,wind_direction_10m&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,wind_speed_10m_max&forecast_days=7&wind_speed_unit=ms&timezone=auto",
        city.lat, city.lon
    );
    let (raw, _, _) = get(agent, &url, 65536)?;
    parse(&raw, &city.name)
}

fn collect(
    config: &Config,
    mut load: impl FnMut(&City) -> Result<(CityWeather, u64), FeedError>,
) -> Result<Snapshot, FeedError> {
    let mut snap = snapshot("weather", "Open-Meteo", 0);
    let mut successes = 0usize;
    let mut failure = None;
    for city in config.cities.iter().take(16) {
        match load(city) {
            Ok((weather, observed)) => {
                successes += 1;
                add_city(&mut snap, city, weather, observed);
            }
            Err(error) => failure = Some(error),
        }
    }
    if successes == 0 && !config.cities.is_empty() {
        return Err(failure.unwrap_or_else(|| FeedError::new("weather request failed")));
    }
    Ok(snap)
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

fn parse(raw: &str, name: &str) -> Result<(CityWeather, u64), FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let c = &json["current"];
    let local_time = c["time"].as_str().unwrap_or("");
    let offset = json["utc_offset_seconds"].as_i64().unwrap_or(0);
    let observed = sgp4::chrono::NaiveDateTime::parse_from_str(local_time, "%Y-%m-%dT%H:%M")
        .map(|dt| (dt.and_utc().timestamp() - offset).max(0) as u64)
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

    fn weather(name: &str) -> CityWeather {
        CityWeather {
            city: name.into(),
            temperature: 12.0,
            ..CityWeather::default()
        }
    }

    #[test]
    fn local_observation_and_partial_forecast() {
        let raw = r#"{"utc_offset_seconds":7200,"current":{"time":"1970-01-02T02:00","temperature_2m":12.5},"daily":{"time":["2026-10-01","2026-10-02"],"weather_code":[61,null],"temperature_2m_max":[17],"precipitation_probability_max":[80]}}"#;
        let (city, observed) = parse(raw, "Oslo").unwrap();
        assert_eq!(observed, 86400);
        assert_eq!(city.days.len(), 2);
        assert_eq!(city.days[0].rain_pct, Some(80.0));
        assert!(city.days[1].high.is_none() && city.wind_ms.is_none());
        assert!(parse("{}", "Oslo").is_err());
    }

    #[test]
    fn per_city_failures_do_not_discard_successful_cities() {
        let config = Config {
            cities: vec![city("Good", 1.0), city("Bad", 2.0)],
            ..Config::default()
        };
        let snap = collect(&config, |city| {
            if city.name == "Good" {
                Ok((weather(&city.name), 123))
            } else {
                Err(FeedError::new("city unavailable"))
            }
        })
        .unwrap();
        assert_eq!(snap.weather.len(), 1);
        assert_eq!(snap.weather[0].city, "Good");
        assert_eq!(snap.observed, 123);
    }

    #[test]
    fn weather_errors_only_when_every_city_fails() {
        let config = Config {
            cities: vec![city("One", 1.0), city("Two", 2.0)],
            ..Config::default()
        };
        let error = collect(&config, |_| Err(FeedError::new("offline"))).unwrap_err();
        assert!(error.message.contains("offline"));
    }
}
