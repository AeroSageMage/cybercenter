//! Seeded readings used only by the labeled demo and fallback data paths.
use crate::{config::City, model::*};
use std::collections::BTreeMap;

pub fn weather(s: &mut Snapshot, cities: &[City], tick: u64) {
    let date = sgp4::chrono::DateTime::from_timestamp(1_791_072_000 + (tick / 30) as i64, 0)
        .unwrap()
        .naive_utc();
    for (i, c) in cities.iter().enumerate() {
        let t = 18.0 + i as f64 * 1.4;
        let days = (0..7)
            .map(|j| {
                let wave = ((i + j) as f64 * 1.7).sin();
                ForecastDay {
                    date: (date.date() + sgp4::chrono::Days::new(j as u64)).to_string(),
                    code: Some([2, 0, 3, 61, 80, 95, 1][(i + j) % 7]),
                    high: Some(t + 3. + wave * 3.),
                    low: Some(t - 4. + wave * 2.),
                    rain_pct: Some([15., 2., 24., 82., 65., 90., 8.][(i + j) % 7]),
                    wind_ms: Some(4. + (wave + 1.) * 3.),
                }
            })
            .collect::<Vec<_>>();
        s.weather.push(CityWeather {
            city: c.name.clone(),
            temperature: t,
            code: days[0].code,
            feels: Some(t - 1.),
            humidity: Some(62.),
            wind_ms: Some(4.2 + i as f64),
            wind_deg: Some(225.),
            local_time: String::new(),
            days,
        });
        s.lines.push(format!("{}  {t:.1}°C", c.name));
    }
}
pub fn solar(s: &mut Snapshot, seed: u64, tick: u64) {
    let phase = (seed % 50) as f64 + (tick / 30) as f64 / 600.;
    let flux = (0..360)
        .map(|i| {
            let t = i as f64 + phase;
            4e-7 * (1. + 0.3 * (t * 0.11).sin()) + 1.2e-5 * (-((t % 183. - 98.) / 9.).powi(2)).exp()
        })
        .collect();
    let kp = (0..56)
        .map(|i| 1.5 + 3.8 * (i as f64 * 0.16 + phase).sin().abs().powi(4))
        .collect();
    s.histories = BTreeMap::from([
        ("xray".into(), flux),
        ("kp".into(), kp),
        ("wind".into(), vec![428.]),
    ]);
    s.lines = vec!["FLARE  C1.3".into(), "SOLAR WIND 428 km/s".into()];
}
pub fn threats(s: &mut Snapshot) {
    let sources = [
        ("192.0.2.10", 142),
        ("198.51.100.8", 87),
        ("203.0.113.7", 53),
        ("192.0.2.21", 24),
        ("203.0.113.19", 18),
        ("198.51.100.4", 9),
    ];
    let reports = sources.map(|(address, reports)| ReportedSource {
        address: address.into(),
        reports,
    });
    let indicators = Indicators {
        countries: BTreeMap::from([
            ("US".into(), 9),
            ("DE".into(), 5),
            ("BR".into(), 3),
            ("JP".into(), 1),
        ]),
        total: 18,
        online: 5,
        families: BTreeMap::from([
            ("Emotet".into(), 9),
            ("QakBot".into(), 6),
            ("Dridex".into(), 3),
        ]),
    };
    s.threats = Some(
        ThreatReport {
            sources: Some(reports.to_vec()),
            indicators: Some(indicators),
        }
        .into(),
    );
}
pub fn aircraft(seed: u64, tick: u64, count: usize) -> Vec<Point> {
    use crate::orbit::{add, direction, dot, scale};
    // Illustrative air corridors keep demo positions and heading vectors consistent.
    let routes = [
        ((37.62, -122.38), (51.47, -0.45), "United States"),
        ((35.55, 139.78), (1.36, 103.99), "Japan"),
        ((-33.94, 151.18), (-36.99, 174.79), "Australia"),
        ((-23.43, -46.47), (38.77, -9.13), "Brazil"),
        ((50.04, 8.56), (25.25, 55.36), "Germany"),
        ((6.58, 3.32), (-26.13, 28.24), "Nigeria"),
        ((40.64, -73.78), (19.44, -99.07), "United States"),
        ((22.31, 113.92), (28.56, 77.10), "China"),
    ];
    (0..count)
        .map(|i| {
            let ((lat, lon), (dest_lat, dest_lon), country) = routes[i % routes.len()];
            let a = direction(lat, lon);
            let b = direction(dest_lat, dest_lon);
            let distance = dot(a, b).clamp(-1., 1.).acos();
            let t = ((seed % 97) as f64 / 97. + i as f64 * 0.618 + tick as f64 / 24000.).fract();
            let xyz = scale(
                add(
                    scale(a, ((1. - t) * distance).sin()),
                    scale(b, (t * distance).sin()),
                ),
                1. / distance.sin(),
            );
            let lat = xyz[2].asin().to_degrees();
            let lon = xyz[1].atan2(xyz[0]).to_degrees();
            let east = direction(0., lon + 90.);
            let north = crate::orbit::cross(xyz, east);
            let heading = dot(b, east)
                .atan2(dot(b, north))
                .to_degrees()
                .rem_euclid(360.);
            let value = 218. + ((seed.wrapping_add(i as u64 * 13)) % 34) as f64;
            let label = ["CC", "NEX", "ARGO", "VTR", "AER", "SKY"][i % 6];
            Point {
                lat,
                lon,
                label: format!("{label}{}", 201 + i * 11),
                value,
                aircraft: Some(
                    Aircraft {
                        icao: format!("{:06X}", 0xF00000 + i),
                        country: country.into(),
                        altitude_m: Some(10100. + i as f64 * 27.),
                        heading: Some(heading),
                        speed_ms: Some(value),
                        on_ground: Some(false),
                    }
                    .into(),
                ),
                ..Point::default()
            }
        })
        .collect()
}
