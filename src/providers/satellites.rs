use super::{Acquired, FeedError, get, snapshot};
use crate::config::Config;
use crate::model::{Point, sanitize};
use sgp4::{Constants, Elements};
use std::collections::HashSet;

pub(super) fn fetch(agent: &ureq::Agent, config: &Config) -> Result<Acquired, FeedError> {
    let url = "https://celestrak.org/NORAD/elements/gp.php?GROUP=VISUAL&FORMAT=JSON";
    let (raw, _, _) = get(agent, url, 4 * 1024 * 1024)?;
    let mut elements = elements(&raw)?;
    add_targeted(agent, &config.satellites, &mut elements);
    let merged_json = serde_json::to_string(&elements).unwrap_or(raw);
    let points = element_positions(&elements, crate::model::now(), &config.satellites)?;
    let observed = elements
        .iter()
        .map(|element| element.datetime.and_utc().timestamp().max(0) as u64)
        .max()
        .unwrap_or(0);
    let mut snap = snapshot("satellites", "CelesTrak OMM / SGP4", observed);
    snap.lines
        .push(format!("{:>4} OBJECTS / VISUAL ORBITS", points.len()));
    snap.points = points;
    Ok(Acquired {
        snapshot: snap,
        satellite_json: Some(merged_json),
        min_delay: Some(21600),
        retry_after: None,
    })
}

fn add_targeted(agent: &ureq::Agent, selection: &[String], elements: &mut Vec<Elements>) {
    for target in missing_selections(elements, selection).into_iter().take(6) {
        let url = target_url(&target);
        let Ok((raw, _, _)) = get(agent, &url, 1024 * 1024) else {
            continue;
        };
        if let Ok(extra) = elements_from_json(&raw) {
            merge_unique(elements, extra);
        }
    }
}

fn missing_selections(elements: &[Elements], selection: &[String]) -> Vec<String> {
    selection
        .iter()
        .filter(|item| {
            let choice = std::slice::from_ref(*item);
            !elements.iter().any(|element| selected(element, choice))
        })
        .cloned()
        .collect()
}

fn target_url(selection: &str) -> String {
    if !selection.is_empty() && selection.bytes().all(|byte| byte.is_ascii_digit()) {
        format!(
            "https://celestrak.org/NORAD/elements/gp.php?CATNR={}&FORMAT=JSON",
            encode(selection)
        )
    } else {
        format!(
            "https://celestrak.org/NORAD/elements/gp.php?NAME={}&FORMAT=JSON",
            encode(selection)
        )
    }
}

fn merge_unique(base: &mut Vec<Elements>, extra: Vec<Elements>) -> usize {
    let mut seen: HashSet<u64> = base.iter().map(|element| element.norad_id).collect();
    let before = base.len();
    for element in extra {
        if seen.insert(element.norad_id) {
            base.push(element);
        }
    }
    base.len() - before
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._".contains(&byte) {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
pub(super) fn positions(
    raw: &str,
    timestamp: u64,
    selection: &[String],
) -> Result<Vec<Point>, FeedError> {
    let elements = elements(raw)?;
    element_positions(&elements, timestamp, selection)
}

pub(super) fn elements(raw: &str) -> Result<Vec<Elements>, FeedError> {
    elements_from_json(raw)
}

fn elements_from_json(raw: &str) -> Result<Vec<Elements>, FeedError> {
    serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))
}

pub(super) fn element_positions(
    elements: &[Elements],
    timestamp: u64,
    selection: &[String],
) -> Result<Vec<Point>, FeedError> {
    let time = sgp4::chrono::DateTime::from_timestamp(timestamp as i64, 0)
        .ok_or_else(|| FeedError::new("invalid orbit time"))?
        .naive_utc();
    let points = elements
        .iter()
        .filter(|e| selected(e, selection))
        .take(300)
        .filter_map(|e| location(e, &time, timestamp))
        .collect();
    Ok(points)
}

/// Filter and initialize the propagators when an element set changes, not each second.
pub(super) struct PreparedOrbit {
    element: Elements,
    constants: Constants,
}

pub(super) fn prepare_json(
    raw: &str,
    selection: &[String],
) -> Result<Vec<PreparedOrbit>, FeedError> {
    Ok(prepare(elements(raw)?, selection))
}

fn prepare(elements: Vec<Elements>, selection: &[String]) -> Vec<PreparedOrbit> {
    elements
        .into_iter()
        .filter(|e| selected(e, selection))
        .take(300)
        .filter_map(|element| {
            let constants = Constants::from_elements(&element).ok()?;
            Some(PreparedOrbit { element, constants })
        })
        .collect()
}

pub(super) fn prepared_positions(
    orbits: &[PreparedOrbit],
    timestamp: u64,
) -> Result<Vec<Point>, FeedError> {
    let time = sgp4::chrono::DateTime::from_timestamp(timestamp as i64, 0)
        .ok_or_else(|| FeedError::new("invalid orbit time"))?
        .naive_utc();
    let rotation = sidereal(timestamp).sin_cos();
    Ok(orbits
        .iter()
        .filter_map(|orbit| location_from(&orbit.element, &orbit.constants, &time, rotation))
        .collect())
}

fn selected(element: &Elements, selection: &[String]) -> bool {
    if selection.is_empty() {
        return true;
    }
    let name = element.object_name.as_deref().unwrap_or("");
    selection.iter().any(|item| {
        item == &element.norad_id.to_string() || name.to_uppercase().contains(&item.to_uppercase())
    })
}

fn location(
    element: &Elements,
    time: &sgp4::chrono::NaiveDateTime,
    timestamp: u64,
) -> Option<Point> {
    let constants = Constants::from_elements(element).ok()?;
    location_from(element, &constants, time, sidereal(timestamp).sin_cos())
}

fn location_from(
    element: &Elements,
    constants: &Constants,
    time: &sgp4::chrono::NaiveDateTime,
    (s, c): (f64, f64),
) -> Option<Point> {
    let minutes = element.datetime_to_minutes_since_epoch(time).ok()?;
    let prediction = constants.propagate(minutes).ok()?;
    let rotate = |[x, y, z]: [f64; 3]| [x * c + y * s, -x * s + y * c, z];
    Some(crate::orbit::position(
        rotate(prediction.position),
        rotate(prediction.velocity),
        element.norad_id,
        sanitize(element.object_name.as_deref().unwrap_or("SAT")),
    ))
}

fn sidereal(timestamp: u64) -> f64 {
    let jd = timestamp as f64 / 86400.0 + 2440587.5;
    let t = (jd - 2451545.0) / 36525.0;
    let degrees = 280.46061837 + 360.98564736629 * (jd - 2451545.0) + 0.000387933 * t * t
        - t * t * t / 38710000.0;
    degrees.rem_euclid(360.0).to_radians()
}

#[cfg(test)]
pub(super) const TEST_OMM: &str = r#"[{"OBJECT_NAME":"ISS (ZARYA)","OBJECT_ID":"1998-067A","EPOCH":"2020-07-12T01:19:07.402656","MEAN_MOTION":15.49560532,"ECCENTRICITY":0.0001771,"INCLINATION":51.6435,"RA_OF_ASC_NODE":225.4004,"ARG_OF_PERICENTER":44.9625,"MEAN_ANOMALY":5.1087,"EPHEMERIS_TYPE":0,"CLASSIFICATION_TYPE":"U","NORAD_CAT_ID":25544,"ELEMENT_SET_NO":999,"REV_AT_EPOCH":23587,"BSTAR":0.0049645,"MEAN_MOTION_DOT":0.00289036,"MEAN_MOTION_DDOT":0}]"#;

#[cfg(test)]
mod tests {
    use super::TEST_OMM as OMM;
    use super::*;

    fn custom_omm() -> String {
        OMM.replace("ISS (ZARYA)", "TARGET SAT")
            .replace("25544", "12345")
    }

    #[test]
    fn prepared_orbits_match_reference_for_filter_choices_and_time_jumps() {
        let mut elements = elements(OMM).unwrap();
        elements.extend(super::elements(&custom_omm()).unwrap());
        for selection in [
            vec![],
            vec!["12345".into()],
            vec!["iss".into()],
            vec!["missing".into()],
        ] {
            let prepared = prepare(elements.clone(), &selection);
            for t in [1_594_516_747, 1_594_516_748, 1_594_517_207, 1_594_516_700] {
                let expected = element_positions(&elements, t, &selection).unwrap();
                let actual = prepared_positions(&prepared, t).unwrap();
                assert_eq!(
                    serde_json::to_vec(&expected).unwrap(),
                    serde_json::to_vec(&actual).unwrap()
                );
            }
        }
    }

    #[test]
    #[ignore = "manual offline prepared-orbit benchmark"]
    fn compare_prepared_and_uncached_orbit_constants() {
        use std::{hint::black_box, time::Instant};
        let base = elements(OMM).unwrap().remove(0);
        let elements: Vec<_> = (0..128)
            .map(|i| {
                let mut elt = base.clone();
                elt.norad_id += i;
                elt
            })
            .collect();
        let prepared = prepare(elements.clone(), &[]);
        assert_eq!(prepared.len(), 128);
        for round in 0..6 {
            for cached in if round % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            } {
                let at = Instant::now();
                for t in 1_594_516_747..1_594_516_927 {
                    let points = if cached {
                        prepared_positions(&prepared, t)
                    } else {
                        element_positions(&elements, t, &[])
                    }
                    .unwrap();
                    assert_eq!(black_box(points).len(), 128);
                }
                println!(
                    "{} {:.2} us/tick",
                    if cached { "prepared" } else { "uncached" },
                    at.elapsed().as_secs_f64() * 1e6 / 180.0
                );
            }
        }
    }

    #[test]
    fn orbit_fixture() {
        let points = positions(OMM, 1594516747, &[]).unwrap();
        assert_eq!(points.len(), 1);
        assert!(points[0].lat.abs() <= 52.0);
        assert!(points[0].lon.abs() <= 180.0);
        assert!(points[0].value > 300.0);
    }

    #[test]
    fn targeted_queries_are_formed_and_unique_elements_merge() {
        assert!(target_url("12345").contains("CATNR=12345"));
        assert!(target_url("COSMOS 2551").contains("NAME=COSMOS%202551"));
        let mut base = elements(OMM).unwrap();
        let selection = vec!["12345".to_string(), "ISS".to_string()];
        assert_eq!(missing_selections(&base, &selection), vec!["12345"]);
        let extra = elements(&custom_omm()).unwrap();
        assert_eq!(merge_unique(&mut base, extra), 1);
        assert_eq!(base.len(), 2);
        assert!(missing_selections(&base, &selection).is_empty());
        let duplicate = elements(&custom_omm()).unwrap();
        assert_eq!(merge_unique(&mut base, duplicate), 0);
        let serialized = serde_json::to_string(&base).unwrap();
        assert_eq!(elements(&serialized).unwrap().len(), 2);
    }

    #[test]
    fn upstream_teme_reference_maps_to_subpoint() {
        // Vallado satellite 00005 case from sgp4 2.4.0 test_cases.toml.
        let element = Elements::from_tle(
            Some("VANGUARD 1".into()),
            b"1 00005U 58002B   00179.78495062  .00000023  00000-0  28098-4 0  4753",
            b"2 00005  34.2682 348.7242 1859667 331.7664  19.3264 10.82419157413667",
        )
        .unwrap();
        let instant = element.datetime;
        let point = location(&element, &instant, instant.and_utc().timestamp() as u64).unwrap();
        assert!((point.lat - 0.00032).abs() < 0.02);
        assert!((point.lon - 149.9557).abs() < 0.02);
        assert!((point.value - 789.674).abs() < 0.1);
    }
}
