//! Modeled air quality from Open-Meteo / CAMS ENSEMBLE.
use super::{Acquired, FeedError, acquired, get, indexed_locations, snapshot};
use crate::{
    config::City,
    model::{AirCity, AirSample, sanitize},
};
use serde::Deserialize;
use std::sync::Arc;

const URL: &str = "https://air-quality-api.open-meteo.com/v1/air-quality";
pub(super) const MAX_CITIES: usize = 3;

pub(super) fn fetch(agent: &ureq::Agent, cities: &[City]) -> Result<Acquired, FeedError> {
    let cities = &cities[..cities.len().min(MAX_CITIES)];
    if cities.is_empty() {
        return Err(FeedError::new("No air quality cities configured"));
    }
    let lat = cities
        .iter()
        .map(|c| c.lat.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let lon = cities
        .iter()
        .map(|c| c.lon.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let query = format!(
        "latitude={lat}&longitude={lon}&current=us_aqi,pm2_5,pm10&hourly=us_aqi,pm2_5,pm10&forecast_days=2&timezone=GMT&timeformat=unixtime"
    );
    let (raw, _, _) = get(agent, &format!("{URL}?{query}"), 128 * 1024)?;
    let air = normalize(&raw, cities)?;
    let observed = air
        .iter()
        .filter_map(|city| city.current.map(|p| p.time))
        .max()
        .unwrap_or(0);
    let mut snap = snapshot("air", "Open-Meteo / CAMS ENSEMBLE (model)", observed);
    snap.lines.push(format!("{} model locations", air.len()));
    snap.air = Some(Arc::new(air));
    Ok(acquired(snap))
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Responses {
    One(Box<SiteResponse>),
    Many(Vec<SiteResponse>),
}

#[derive(Deserialize)]
struct SiteResponse {
    location_id: Option<usize>,
    current: Option<Current>,
    hourly: Option<Hourly>,
}

#[derive(Deserialize)]
struct Current {
    time: u64,
    us_aqi: Option<u16>,
    pm2_5: Option<f64>,
    pm10: Option<f64>,
}

#[derive(Deserialize)]
struct Hourly {
    time: Vec<u64>,
    #[serde(default)]
    us_aqi: Vec<Option<u16>>,
    #[serde(default)]
    pm2_5: Vec<Option<f64>>,
    #[serde(default)]
    pm10: Vec<Option<f64>>,
}

fn valid_pm(p: Option<f64>) -> Option<f64> {
    p.filter(|v| v.is_finite() && *v >= 0.0)
}

fn sample(time: u64, aqi: Option<u16>, pm25: Option<f64>, pm10: Option<f64>) -> AirSample {
    AirSample {
        time,
        us_aqi: aqi,
        pm25: valid_pm(pm25),
        pm10: valid_pm(pm10),
    }
}

fn has_value(sample: &AirSample) -> bool {
    sample.us_aqi.is_some() || sample.pm25.is_some() || sample.pm10.is_some()
}

fn normalize(raw: &str, cities: &[City]) -> Result<Vec<AirCity>, FeedError> {
    let rows = match serde_json::from_str::<Responses>(raw)
        .map_err(|_| FeedError::new("Open-Meteo air quality response unavailable"))?
    {
        Responses::One(row) => vec![*row],
        Responses::Many(rows) => rows,
    };
    if rows.len() != cities.len() {
        return Err(FeedError::new(
            "Open-Meteo did not return the requested city count",
        ));
    }
    let indexed = indexed_locations(rows, cities.len(), |row| Some(row.location_id.unwrap_or(0)))?;
    let air: Vec<_> = indexed
        .into_iter()
        .flatten()
        .zip(cities)
        .map(|(row, city)| {
            let current = row
                .current
                .map(|p| sample(p.time, p.us_aqi, p.pm2_5, p.pm10))
                .filter(has_value);
            let mut hourly: Vec<_> = row.hourly.map_or_else(Vec::new, |h| {
                h.time
                    .into_iter()
                    .take(48)
                    .enumerate()
                    .map(|(i, t)| {
                        sample(
                            t,
                            h.us_aqi.get(i).copied().flatten(),
                            h.pm2_5.get(i).copied().flatten(),
                            h.pm10.get(i).copied().flatten(),
                        )
                    })
                    .collect()
            });
            hourly.sort_by_key(|p| p.time);
            hourly.dedup_by_key(|p| p.time);
            AirCity {
                name: sanitize(&city.name),
                current,
                hourly,
            }
        })
        .collect();
    if air
        .iter()
        .all(|city| city.current.is_none() && !city.hourly.iter().any(has_value))
    {
        return Err(FeedError::new("No air quality model readings"));
    }
    Ok(air)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cities() -> Vec<City> {
        vec![
            City {
                name: "First".into(),
                lat: 0.0,
                lon: 0.0,
            },
            City {
                name: "Second".into(),
                lat: 1.0,
                lon: 1.0,
            },
        ]
    }

    #[test]
    fn location_indexes_and_unavailable_measurements_are_preserved() {
        let raw = r#"[
            {"location_id":1,"current":{"time":1800000000,"us_aqi":0,"pm2_5":-7,"pm10":2.4}},
            {"current":{"time":1800000000,"us_aqi":31,"pm2_5":8.2,"pm10":null},
             "hourly":{"time":[1800003600,1800000000],"us_aqi":[null,33],"pm2_5":[7]}}
        ]"#;
        let rows = normalize(raw, &cities()).unwrap();
        assert_eq!(rows[0].name, "First");
        assert_eq!(rows[0].current.unwrap().us_aqi, Some(31));
        assert_eq!(rows[0].hourly[0].us_aqi, Some(33));
        assert_eq!(rows[0].hourly[1].us_aqi, None);
        assert_eq!(rows[0].hourly[1].pm25, Some(7.0));
        assert_eq!(rows[1].current.unwrap().us_aqi, Some(0));
        assert_eq!(rows[1].current.unwrap().pm25, None);
    }

    #[test]
    fn mismatched_location_counts_and_duplicate_ids_are_rejected() {
        assert!(normalize(r#"{"current":{"time":1800000000,"us_aqi":22}}"#, &cities()).is_err());
        assert!(normalize(r#"[{"current":{"time":1800000000,"us_aqi":22}},{"location_id":0,"current":{"time":1800000000,"us_aqi":12}}]"#,&cities()).is_err());
    }
}
