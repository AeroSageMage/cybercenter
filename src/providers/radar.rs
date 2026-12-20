use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::model::{Cyclone, Point, RadarReport, Snapshot, StormPoint, now, sanitize};
use serde_json::Value;
use std::io::Read;
use std::sync::Arc;

const EONET_URL: &str =
    "https://eonet.gsfc.nasa.gov/api/v3/events?status=open&category=severeStorms&limit=40";
const NHC_URL: &str = "https://www.nhc.noaa.gov/CurrentStorms.json";
const GDACS_URL: &str =
    "https://www.gdacs.org/gdacsapi/api/events/geteventlist/SEARCH?eventlist=TC";
const RAINVIEWER_URL: &str = "https://api.rainviewer.com/public/weather-maps.json";
const JSON_LIMIT: usize = 2 * 1024 * 1024;
const TILE_LIMIT: usize = 512 * 1024;
const GLOBAL_W: usize = 64;
const GLOBAL_H: usize = 32;
const STORM_GRID: usize = 32;
const MAX_PNG_DIMENSION: u32 = 1024;
const KMH_TO_KT: f64 = 0.539_956_803;
const MPH_TO_KT: f64 = 0.868_976_242;
const MS_TO_KT: f64 = 1.943_844_492;
const EARTH_RADIUS_NM: f64 = 3440.065;

#[derive(Clone, Debug, Default)]
struct RadarData {
    global_grid: Vec<u8>,
    stamp: u64,
    storm_grid: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug)]
struct Ihdr {
    width: usize,
    height: usize,
    bit_depth: u8,
    color_type: u8,
    compression: u8,
    filter: u8,
    interlace: u8,
}

#[derive(Default)]
struct PngChunks {
    ihdr: Option<Ihdr>,
    palette: Vec<u8>,
    transparency: Vec<u8>,
    idat: Vec<u8>,
    end: bool,
}

struct Chunk<'a> {
    kind: [u8; 4],
    data: &'a [u8],
    next: usize,
}

#[derive(Clone, Debug)]
struct PngImage {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    let eonet = fetch_json(agent, EONET_URL).and_then(|raw| parse_eonet(&raw));
    let nhc = fetch_json(agent, NHC_URL).and_then(|raw| parse_nhc(&raw));
    let gdacs = fetch_json(agent, GDACS_URL).and_then(|raw| parse_gdacs(&raw));
    let failure = eonet
        .as_ref()
        .err()
        .or_else(|| nhc.as_ref().err())
        .or_else(|| gdacs.as_ref().err())
        .map(|error| error.message.clone());
    let sources_ok = eonet.is_ok() || nhc.is_ok() || gdacs.is_ok();
    let mut cyclones = merge_feeds(
        eonet.as_ref().ok().map(Vec::as_slice),
        nhc.as_ref().ok().map(Vec::as_slice),
        gdacs.as_ref().ok().map(Vec::as_slice),
    );
    sort_cyclones(&mut cyclones);
    enrich_pressure(agent, &mut cyclones);
    let top_active = cyclones
        .iter()
        .find(|storm| storm.status == "ACTIVE")
        .cloned();
    let radar = load_rainviewer(agent, top_active.as_ref()).ok();
    if feeds_unavailable(sources_ok, radar.as_ref()) {
        return Err(FeedError::new(
            failure.unwrap_or_else(|| "cyclone and radar feeds unavailable".into()),
        ));
    }
    attach_storm_grid(&mut cyclones, radar.as_ref());
    let label = source_label(eonet.is_ok(), nhc.is_ok(), gdacs.is_ok(), radar.is_some());
    let report = build_report(cyclones, radar);
    let observed = latest_observed(&report).max(report.radar_stamp).max(1);
    Ok(acquired(build_snapshot(report, &label, observed)))
}

fn feeds_unavailable(sources_ok: bool, radar: Option<&RadarData>) -> bool {
    !sources_ok && radar.is_none_or(|data| data.global_grid.is_empty())
}

fn fetch_json(agent: &ureq::Agent, url: &str) -> Result<String, FeedError> {
    get(agent, url, JSON_LIMIT).map(|(raw, _, _)| raw)
}

fn fetch_bytes(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, FeedError> {
    let mut response = agent
        .get(url)
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|error| FeedError::new(error.to_string()))?;
    if response.status().is_client_error() || response.status().is_server_error() {
        return Err(FeedError::new(format!(
            "tile HTTP status {}",
            response.status().as_u16()
        )));
    }
    response
        .body_mut()
        .with_config()
        .limit(TILE_LIMIT as u64)
        .read_to_vec()
        .map_err(|error| FeedError::new(error.to_string()))
}

fn attach_storm_grid(cyclones: &mut [Cyclone], radar: Option<&RadarData>) {
    let Some(grid) = radar.and_then(|data| data.storm_grid.as_ref()) else {
        return;
    };
    if let Some(storm) = cyclones.iter_mut().find(|storm| storm.status == "ACTIVE") {
        storm.radar_grid = grid.clone();
    }
}

fn parse_eonet(raw: &str) -> Result<Vec<Cyclone>, FeedError> {
    let json = parse_json(raw)?;
    let events = json["events"]
        .as_array()
        .ok_or_else(|| FeedError::new("EONET events missing"))?;
    Ok(events.iter().filter_map(eonet_storm).collect())
}

fn eonet_storm(event: &Value) -> Option<Cyclone> {
    let geometry = event["geometry"].as_array()?;
    let mut track: Vec<StormPoint> = geometry.iter().filter_map(eonet_track_point).collect();
    sort_track(&mut track);
    let latest = track.last()?;
    let wind = track
        .iter()
        .rev()
        .find(|point| point.wind_kt > 0.0)
        .map_or(latest.wind_kt, |point| point.wind_kt);
    let id = text(&event["id"]).unwrap_or_else(|| "eonet-storm".into());
    let name = clean_storm_name(event["title"].as_str().unwrap_or("UNNAMED"));
    let mut storm = base_cyclone(&id, &name, latest.lat, latest.lon, wind, "NASA EONET");
    let (heading, speed) = track_motion(&track);
    storm.heading_deg = heading;
    storm.speed_kt = speed;
    storm.status = "ACTIVE".into();
    storm.updated = sanitize(&latest.time);
    storm.track = track;
    Some(storm)
}

fn eonet_track_point(row: &Value) -> Option<StormPoint> {
    let coords = row["coordinates"].as_array()?;
    let lon = numeric(coords.first()?)?;
    let lat = numeric(coords.get(1)?)?;
    let unit = row["magnitudeUnit"].as_str().unwrap_or("kt");
    let wind = numeric(&row["magnitudeValue"])
        .map(|value| wind_to_kt(value, unit))
        .unwrap_or(0.0);
    valid_lat_lon(lat, lon).then(|| StormPoint {
        lat,
        lon,
        wind_kt: wind,
        pressure_mb: None,
        time: sanitize(row["date"].as_str().unwrap_or("")),
    })
}

fn parse_nhc(raw: &str) -> Result<Vec<Cyclone>, FeedError> {
    let json = parse_json(raw)?;
    let rows = json["activeStorms"]
        .as_array()
        .or_else(|| json.as_array())
        .ok_or_else(|| FeedError::new("NHC activeStorms missing"))?;
    Ok(rows.iter().filter_map(nhc_storm).collect())
}

fn nhc_storm(row: &Value) -> Option<Cyclone> {
    let lat = numeric(&row["latitudeNumeric"])?;
    let lon = numeric(&row["longitudeNumeric"])?;
    let wind = numeric(&row["intensity"])
        .or_else(|| classification_wind(row["classification"].as_str().unwrap_or("")))?;
    if !valid_lat_lon(lat, lon) {
        return None;
    }
    let name = clean_storm_name(row["name"].as_str().unwrap_or("UNNAMED"));
    let id = text(&row["id"]).unwrap_or_else(|| format!("nhc-{name}"));
    let mut storm = base_cyclone(&id, &name, lat, lon, wind, "NOAA NHC");
    storm.pressure_mb = numeric(&row["pressure"]);
    storm.heading_deg = movement_degrees(&row["movementDir"]);
    storm.speed_kt = numeric(&row["movementSpeed"]);
    storm.status = "ACTIVE".into();
    storm.updated = sanitize(row["lastUpdate"].as_str().unwrap_or(""));
    Some(storm)
}

fn classification_wind(classification: &str) -> Option<f64> {
    const WINDS: [(&str, f64); 15] = [
        ("TD", 25.0),
        ("TS", 34.0),
        ("HU", 64.0),
        ("TY", 64.0),
        ("TC", 64.0),
        ("H1", 64.0),
        ("H2", 83.0),
        ("H3", 96.0),
        ("H4", 113.0),
        ("H5", 137.0),
        ("C1", 64.0),
        ("C2", 83.0),
        ("C3", 96.0),
        ("C4", 113.0),
        ("C5", 137.0),
    ];
    let key = classification.trim().to_ascii_uppercase();
    WINDS
        .iter()
        .find(|(code, _)| *code == key)
        .map(|(_, wind)| *wind)
}

fn parse_gdacs(raw: &str) -> Result<Vec<Cyclone>, FeedError> {
    let json = parse_json(raw)?;
    let features = json["features"]
        .as_array()
        .or_else(|| json.as_array())
        .ok_or_else(|| FeedError::new("GDACS features missing"))?;
    Ok(features.iter().filter_map(gdacs_storm).collect())
}

fn gdacs_storm(feature: &Value) -> Option<Cyclone> {
    let props = &feature["properties"];
    let coords = feature["geometry"]["coordinates"].as_array()?;
    let (lon, lat) = (numeric(coords.first()?)?, numeric(coords.get(1)?)?);
    if !valid_lat_lon(lat, lon) || props["eventtype"].as_str().is_some_and(|k| k != "TC") {
        return None;
    }
    let name = clean_storm_name(gdacs_raw_name(props));
    let id = text(&props["eventid"]).unwrap_or_else(|| format!("gdacs-{name}"));
    let mut storm = base_cyclone(&id, &name, lat, lon, gdacs_wind_kt(props), "GDACS");
    storm.status = if gdacs_is_active(props) {
        "ACTIVE"
    } else {
        "RECENT"
    }
    .into();
    apply_gdacs_meta(&mut storm, props);
    Some(storm)
}

fn gdacs_raw_name(props: &Value) -> &str {
    props["name"]
        .as_str()
        .or_else(|| props["eventname"].as_str())
        .unwrap_or("UNNAMED")
}

fn apply_gdacs_meta(storm: &mut Cyclone, props: &Value) {
    let level = props["alertlevel"]
        .as_str()
        .or_else(|| props["episodealertlevel"].as_str())
        .unwrap_or("")
        .to_ascii_uppercase();
    storm.alert = sanitize(&level);
    storm.region = sanitize(props["country"].as_str().unwrap_or(""));
    let updated = props["todate"]
        .as_str()
        .or_else(|| props["fromdate"].as_str())
        .unwrap_or("");
    storm.updated = sanitize(updated);
}

fn gdacs_active(props: &Value) -> Option<bool> {
    for key in ["isactive", "active", "iscurrent", "episodeactive"] {
        if let Some(active) = boolish(&props[key]) {
            return Some(active);
        }
    }
    None
}

fn gdacs_is_active(props: &Value) -> bool {
    gdacs_active(props)
        .unwrap_or_else(|| gdacs_epoch(props).is_some_and(|epoch| epoch + 86_400 >= now() as i64))
}

fn gdacs_epoch(props: &Value) -> Option<i64> {
    ["todate", "datemodified", "fromdate"]
        .iter()
        .find_map(|key| parse_epoch(props[*key].as_str()?))
}

fn gdacs_wind_kt(props: &Value) -> f64 {
    let data = &props["severitydata"];
    let value = numeric(&data["severity"]).or_else(|| numeric(&props["severity"]));
    let unit = data["severityunit"]
        .as_str()
        .or_else(|| props["severityunit"].as_str())
        .unwrap_or("km/h");
    value.map_or(0.0, |wind| wind_to_kt(wind, unit))
}

fn merge_feeds(
    eonet: Option<&[Cyclone]>,
    nhc: Option<&[Cyclone]>,
    gdacs: Option<&[Cyclone]>,
) -> Vec<Cyclone> {
    let mut merged = Vec::new();
    append_active(&mut merged, eonet.unwrap_or(&[]));
    append_active(&mut merged, nhc.unwrap_or(&[]));
    append_gdacs(&mut merged, gdacs.unwrap_or(&[]));
    merged
}

fn append_active(merged: &mut Vec<Cyclone>, storms: &[Cyclone]) {
    for storm in storms {
        push_or_merge(merged, storm);
    }
}

fn append_gdacs(merged: &mut Vec<Cyclone>, storms: &[Cyclone]) {
    for storm in storms {
        push_or_merge(merged, storm);
    }
}

fn push_or_merge(merged: &mut Vec<Cyclone>, storm: &Cyclone) {
    if let Some(existing) = merged
        .iter_mut()
        .find(|existing| same_storm(existing, storm))
    {
        merge_into(existing, storm);
    } else {
        merged.push(storm.clone());
    }
}

fn merge_into(base: &mut Cyclone, incoming: &Cyclone) {
    base.wind_kt = base.wind_kt.max(incoming.wind_kt);
    base.saffir_level = saffir_level(base.wind_kt);
    base.category = category_name(base.saffir_level, &base.basin, base.wind_kt).into();
    base.gust_kt = base.gust_kt.or(incoming.gust_kt);
    base.pressure_mb = base.pressure_mb.or(incoming.pressure_mb);
    base.heading_deg = base.heading_deg.or(incoming.heading_deg);
    base.speed_kt = base.speed_kt.or(incoming.speed_kt);
    base.precip_mm_h = base.precip_mm_h.or(incoming.precip_mm_h);
    if incoming.status == "ACTIVE" {
        base.status = "ACTIVE".into();
    }
    adopt_string(&mut base.alert, &incoming.alert);
    adopt_string(&mut base.region, &incoming.region);
    adopt_string(&mut base.updated, &incoming.updated);
    if incoming.track.len() > base.track.len() {
        base.track = incoming.track.clone();
    }
    append_source(&mut base.source, &incoming.source);
}

fn adopt_string(target: &mut String, value: &str) {
    if target.is_empty() && !value.is_empty() {
        *target = value.into();
    }
}

fn append_source(target: &mut String, source: &str) {
    let present = target.split('+').any(|part| part.trim() == source);
    if !source.is_empty() && !present {
        if !target.is_empty() {
            target.push_str(" + ");
        }
        target.push_str(source);
    }
}

fn same_storm(a: &Cyclone, b: &Cyclone) -> bool {
    let a_name = normalize_storm_name(&a.name);
    let b_name = normalize_storm_name(&b.name);
    let dist = distance_nm(a.lat, a.lon, b.lat, b.lon);
    if !a_name.is_empty()
        && a_name != "UNNAMED"
        && a_name == b_name
        && (a.basin == b.basin || dist < 600.0)
    {
        return true;
    }
    let compatible_wind =
        (a.wind_kt - b.wind_kt).abs() < 30.0 || a.wind_kt == 0.0 || b.wind_kt == 0.0;
    dist < 100.0 && compatible_wind
}

fn normalize_storm_name(name: &str) -> String {
    clean_storm_name(name)
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase()
}

fn clean_storm_name(raw: &str) -> String {
    let ignored = [
        "HURRICANE",
        "TYPHOON",
        "CYCLONE",
        "TROPICAL",
        "STORM",
        "DEPRESSION",
        "SUPER",
        "SEVERE",
    ];
    let words: Vec<&str> = raw
        .split_whitespace()
        .filter(|word| !ignored.contains(&word.to_ascii_uppercase().as_str()))
        .collect();
    let joined = words.join(" ");
    let name = strip_year_suffix(&joined);
    if name.is_empty() {
        sanitize(raw.trim())
    } else {
        sanitize(name)
    }
}

fn strip_year_suffix(name: &str) -> &str {
    let Some((head, suffix)) = name.rsplit_once('-') else {
        return name;
    };
    if !head.trim().is_empty() && is_year_suffix(suffix) {
        head.trim()
    } else {
        name
    }
}

fn is_year_suffix(word: &str) -> bool {
    (word.len() == 2 || word.len() == 4) && word.bytes().all(|b| b.is_ascii_digit())
}

fn base_cyclone(id: &str, name: &str, lat: f64, lon: f64, wind_kt: f64, source: &str) -> Cyclone {
    let basin = basin_name(lat, lon);
    let level = saffir_level(wind_kt);
    Cyclone {
        id: sanitize(id),
        name: sanitize(name),
        basin: basin.into(),
        category: category_name(level, basin, wind_kt).into(),
        saffir_level: level,
        lat,
        lon,
        wind_kt,
        source: source.into(),
        ..Cyclone::default()
    }
}

fn saffir_level(wind_kt: f64) -> u8 {
    if wind_kt >= 137.0 {
        5
    } else if wind_kt >= 113.0 {
        4
    } else if wind_kt >= 96.0 {
        3
    } else if wind_kt >= 83.0 {
        2
    } else if wind_kt >= 64.0 {
        1
    } else {
        0
    }
}

fn category_name(level: u8, basin: &str, wind_kt: f64) -> &'static str {
    if level == 0 {
        return if wind_kt >= 34.0 {
            "TROPICAL STORM"
        } else {
            "TROPICAL DEPRESSION"
        };
    }
    match basin {
        "ATLANTIC" | "E PACIFIC" => "HURRICANE",
        "W PACIFIC" => "TYPHOON",
        _ => "CYCLONE",
    }
}

fn basin_name(lat: f64, lon: f64) -> &'static str {
    let lon = (lon + 180.0).rem_euclid(360.0) - 180.0;
    if lat >= 0.0 {
        northern_basin(lon)
    } else {
        southern_basin(lon)
    }
}

fn northern_basin(lon: f64) -> &'static str {
    if (20.0..100.0).contains(&lon) {
        "N INDIAN"
    } else if lon >= 100.0 {
        "W PACIFIC"
    } else if lon < -100.0 {
        "E PACIFIC"
    } else {
        "ATLANTIC"
    }
}

fn southern_basin(lon: f64) -> &'static str {
    if (20.0..135.0).contains(&lon) {
        "S INDIAN"
    } else if lon >= 135.0 || lon < -120.0 {
        "S PACIFIC"
    } else {
        "ATLANTIC"
    }
}

fn sort_track(track: &mut [StormPoint]) {
    track.sort_by_key(|point| parse_epoch(&point.time).unwrap_or(i64::MIN));
}

fn track_motion(track: &[StormPoint]) -> (Option<f64>, Option<f64>) {
    for pair in track.windows(2).rev() {
        let (a, b) = (&pair[0], &pair[1]);
        if distance_nm(a.lat, a.lon, b.lat, b.lon) < 0.05 {
            continue;
        }
        return (Some(bearing_deg(a, b)), pair_speed_kt(a, b));
    }
    (None, None)
}

fn pair_speed_kt(a: &StormPoint, b: &StormPoint) -> Option<f64> {
    let start = parse_epoch(&a.time)?;
    let end = parse_epoch(&b.time)?;
    let hours = (end - start) as f64 / 3600.0;
    (hours > 0.0).then(|| distance_nm(a.lat, a.lon, b.lat, b.lon) / hours)
}

fn bearing_deg(a: &StormPoint, b: &StormPoint) -> f64 {
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let dlon = ((b.lon - a.lon + 180.0).rem_euclid(360.0) - 180.0).to_radians();
    let y = dlon.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

fn distance_nm(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let phi1 = lat1.to_radians();
    let phi2 = lat2.to_radians();
    let dphi = phi2 - phi1;
    let dlambda = ((lon2 - lon1 + 180.0).rem_euclid(360.0) - 180.0).to_radians();
    let h = ((dphi / 2.0).sin().powi(2) + phi1.cos() * phi2.cos() * (dlambda / 2.0).sin().powi(2))
        .clamp(0.0, 1.0);
    2.0 * EARTH_RADIUS_NM * h.sqrt().asin()
}

fn enrich_pressure(agent: &ureq::Agent, cyclones: &mut [Cyclone]) {
    let targets: Vec<usize> = cyclones
        .iter()
        .enumerate()
        .filter(|(_, storm)| storm.status == "ACTIVE" && storm.pressure_mb.is_none())
        .take(4)
        .map(|(index, _)| index)
        .collect();
    if targets.is_empty() {
        return;
    }
    let url = pressure_url(cyclones, &targets);
    if let Ok(json) =
        super::http::get_json_bounded_with_timeout::<Value>(agent, &url, JSON_LIMIT as u64, 20)
    {
        apply_pressure(cyclones, &targets, json);
    }
}

fn pressure_url(cyclones: &[Cyclone], targets: &[usize]) -> String {
    use std::fmt::Write;
    let mut lat = String::new();
    let mut lon = String::new();
    for &index in targets {
        let storm = &cyclones[index];
        let sep = if lat.is_empty() { "" } else { "," };
        let _ = write!(lat, "{sep}{:.2}", storm.lat);
        let _ = write!(lon, "{sep}{:.2}", storm.lon);
    }
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=pressure_msl,wind_gusts_10m,precipitation&wind_speed_unit=kn"
    )
}

fn pressure_location(row: &Value) -> Option<usize> {
    match row.as_object()?.get("location_id") {
        None => Some(0),
        Some(id) => usize::try_from(id.as_u64()?).ok(),
    }
}

fn apply_pressure(cyclones: &mut [Cyclone], targets: &[usize], json: Value) {
    let rows = match json {
        Value::Array(rows) => rows,
        Value::Object(_) if targets.len() == 1 => vec![json],
        _ => return,
    };
    let Ok(reports) = super::indexed_locations(rows, targets.len(), pressure_location) else {
        return;
    };
    for (location, report) in reports.into_iter().enumerate() {
        if let Some(report) = report {
            apply_meteo(&mut cyclones[targets[location]], &report);
        }
    }
}

fn apply_meteo(storm: &mut Cyclone, json: &Value) {
    let current = &json["current"];
    storm.pressure_mb = storm.pressure_mb.or(numeric(&current["pressure_msl"]));
    storm.gust_kt = storm.gust_kt.or(numeric(&current["wind_gusts_10m"]));
    storm.precip_mm_h = storm.precip_mm_h.or(numeric(&current["precipitation"]));
    adopt_string(
        &mut storm.updated,
        &sanitize(current["time"].as_str().unwrap_or_default()),
    );
}

fn load_rainviewer(agent: &ureq::Agent, storm: Option<&Cyclone>) -> Result<RadarData, FeedError> {
    let raw = fetch_json(agent, RAINVIEWER_URL)?;
    let (host, path, stamp) = parse_rainviewer_index(&raw)?;
    let global_grid = collect_global_tiles(agent, &host, &path)?;
    let storm_grid = storm.and_then(|storm| load_storm_grid(agent, &host, &path, storm).ok());
    Ok(RadarData {
        global_grid,
        stamp,
        storm_grid,
    })
}

fn parse_rainviewer_index(raw: &str) -> Result<(String, String, u64), FeedError> {
    let json = parse_json(raw)?;
    let host = json["host"]
        .as_str()
        .ok_or_else(|| FeedError::new("RainViewer host missing"))?;
    let past = json["radar"]["past"]
        .as_array()
        .ok_or_else(|| FeedError::new("RainViewer radar past missing"))?;
    let (stamp, path) = latest_radar_frame(past)?;
    Ok((
        valid_tile_part(host.trim_end_matches('/'), true)?,
        valid_tile_part(path, false)?,
        stamp,
    ))
}

fn latest_radar_frame(past: &[Value]) -> Result<(u64, &str), FeedError> {
    past.iter()
        .filter_map(|frame| Some((numeric(&frame["time"])? as u64, frame["path"].as_str()?)))
        .max_by_key(|(time, _)| *time)
        .ok_or_else(|| FeedError::new("RainViewer radar frame missing"))
}

fn valid_tile_part(value: &str, host: bool) -> Result<String, FeedError> {
    let valid_prefix = if host {
        value.starts_with("https://")
    } else {
        value.starts_with('/')
    };
    let valid_chars = value.bytes().all(|byte| byte > 32 && byte != 127);
    if value.len() > 240 || !valid_prefix || !valid_chars {
        return Err(FeedError::new("RainViewer tile base invalid"));
    }
    Ok(value.into())
}

fn tile_url(host: &str, path: &str, z: u8, x: u32, y: u32) -> String {
    format!("{host}{path}/256/{z}/{x}/{y}/2/1_1.png")
}

fn collect_global_tiles(agent: &ureq::Agent, host: &str, path: &str) -> Result<Vec<u8>, FeedError> {
    let mut grid = vec![0; GLOBAL_W * GLOBAL_H];
    let mut loaded = false;
    let mut streak = 0u8;
    for index in 0..16 {
        if streak >= 3 {
            break;
        }
        let url = tile_url(host, path, 2, (index % 4) as u32, (index / 4) as u32);
        match load_tile(agent, &url) {
            Ok(img) => {
                sample_global_tile(&mut grid, index, &img);
                loaded = true;
                streak = 0;
            }
            Err(_) => streak += 1,
        }
    }
    loaded
        .then_some(grid)
        .ok_or_else(|| FeedError::new("RainViewer tiles unavailable"))
}

fn load_tile(agent: &ureq::Agent, url: &str) -> Result<PngImage, FeedError> {
    decode_png(&fetch_bytes(agent, url)?)
}

fn sample_global_tile(grid: &mut [u8], index: usize, tile: &PngImage) {
    const COLS: usize = GLOBAL_W / 4;
    let start = (index % 4) * COLS;
    // The output has uniform latitude spacing. Mercator tile rows therefore
    // cover unequal numbers of grid rows, especially near the polar cutoff.
    for (gy, row) in grid.as_chunks_mut::<GLOBAL_W>().0.iter_mut().enumerate() {
        let lat = 90.0 - 180.0 * (gy as f64 + 0.5) / GLOBAL_H as f64;
        if lat.abs() > 85.051_128_78 {
            continue;
        }
        let (_, y) = tile_coordinate(lat, 0., 2);
        if y.floor() as usize != index / 4 {
            continue;
        }
        let py = scaled_coord(y.fract(), tile.height);
        for (x, cell) in row[start..start + COLS].iter_mut().enumerate() {
            let px = scaled_coord((x as f64 + 0.5) / COLS as f64, tile.width);
            *cell = reflectivity(pixel_rgba(tile, px, py));
        }
    }
}

fn load_storm_grid(
    agent: &ureq::Agent,
    host: &str,
    path: &str,
    storm: &Cyclone,
) -> Result<Vec<u8>, FeedError> {
    let (x, y) = tile_coordinate(storm.lat, storm.lon, 4);
    let tx = (x.floor() as u32).min(15);
    let ty = (y.floor() as u32).min(15);
    let tile = load_tile(agent, &tile_url(host, path, 4, tx, ty))?;
    Ok(crop_storm_tile(&tile, x - x.floor(), y - y.floor()))
}

fn tile_coordinate(lat: f64, lon: f64, z: u8) -> (f64, f64) {
    let tiles = 2_f64.powi(i32::from(z));
    let lat = lat.clamp(-85.051_128_78, 85.051_128_78).to_radians();
    let x = (lon + 180.0) / 360.0 * tiles;
    let y = (0.5 - (lat.tan() + 1.0 / lat.cos()).ln() / (2.0 * std::f64::consts::PI)) * tiles;
    (x.clamp(0.0, tiles - 1e-12), y.clamp(0.0, tiles - 1e-12))
}

fn scaled_coord(fraction: f64, dimension: usize) -> usize {
    ((fraction.clamp(0.0, 0.999_999) * dimension as f64) as usize).min(dimension - 1)
}

fn crop_storm_tile(tile: &PngImage, fx: f64, fy: f64) -> Vec<u8> {
    let center_x = scaled_coord(fx, tile.width);
    let center_y = scaled_coord(fy, tile.height);
    let start_x = crop_start(center_x, tile.width);
    let start_y = crop_start(center_y, tile.height);
    let mut grid = vec![0; STORM_GRID * STORM_GRID];
    for y in 0..STORM_GRID {
        for x in 0..STORM_GRID {
            grid[y * STORM_GRID + x] = crop_lookup(tile, start_x, start_y, x, y);
        }
    }
    grid
}

fn crop_start(center: usize, dimension: usize) -> usize {
    if dimension >= STORM_GRID {
        center
            .saturating_sub(STORM_GRID / 2)
            .min(dimension - STORM_GRID)
    } else {
        0
    }
}

fn crop_lookup(tile: &PngImage, start_x: usize, start_y: usize, x: usize, y: usize) -> u8 {
    if tile.width >= STORM_GRID && tile.height >= STORM_GRID {
        let sx = start_x.saturating_add(x).min(tile.width - 1);
        let sy = start_y.saturating_add(y).min(tile.height - 1);
        return reflectivity(pixel_rgba(tile, sx, sy));
    }
    let sx = scaled_coord(x as f64 / STORM_GRID as f64, tile.width);
    let sy = scaled_coord(y as f64 / STORM_GRID as f64, tile.height);
    reflectivity(pixel_rgba(tile, sx, sy))
}

fn pixel_rgba(image: &PngImage, x: usize, y: usize) -> [u8; 4] {
    let index = (y * image.width + x) * 4;
    let Some(bytes) = image.rgba.get(index..index + 4) else {
        return [0, 0, 0, 0];
    };
    [bytes[0], bytes[1], bytes[2], bytes[3]]
}

fn reflectivity([r, g, b, a]: [u8; 4]) -> u8 {
    if a < 8 {
        return 0;
    }
    let hi = r.max(g).max(b) as f64;
    let lo = r.min(g).min(b) as f64;
    let alpha = f64::from(a) / 255.0;
    if hi - lo < 20.0 {
        return (hi * alpha).round().min(255.0) as u8;
    }
    let rank = color_rank(r, g, b);
    (rank * (0.25 + 0.75 * alpha)).round().clamp(1.0, 255.0) as u8
}

fn color_rank(r: u8, g: u8, b: u8) -> f64 {
    if r >= g && r >= b {
        red_rank(g, b)
    } else if g >= r && g >= b {
        green_rank(r, b)
    } else if g > 100 {
        75.0
    } else {
        35.0
    }
}

fn red_rank(g: u8, b: u8) -> f64 {
    if b > g.saturating_add(30) {
        235.0
    } else if g > 120 {
        165.0
    } else {
        210.0
    }
}

fn green_rank(r: u8, b: u8) -> f64 {
    if b > r.saturating_add(30) {
        85.0
    } else {
        120.0
    }
}

fn decode_png(bytes: &[u8]) -> Result<PngImage, FeedError> {
    let chunks = scan_chunks(bytes)?;
    let ihdr = chunks
        .ihdr
        .ok_or_else(|| FeedError::new("PNG missing IHDR"))?;
    if chunks.idat.is_empty() {
        return Err(FeedError::new("PNG missing IDAT"));
    }
    decode_image(ihdr, &chunks)
}

fn scan_chunks(bytes: &[u8]) -> Result<PngChunks, FeedError> {
    if bytes.len() < 8 || bytes[..8] != [137, 80, 78, 71, 13, 10, 26, 10] {
        return Err(FeedError::new("invalid PNG signature"));
    }
    let mut chunks = PngChunks::default();
    let mut offset = 8;
    while offset < bytes.len() {
        let Some(chunk) = png_chunk(bytes, offset)? else {
            break;
        };
        let end = chunk.kind == *b"IEND";
        let next = chunk.next;
        collect_chunk(&mut chunks, chunk)?;
        offset = next;
        if end {
            break;
        }
    }
    if !chunks.end {
        return Err(FeedError::new("PNG missing IEND"));
    }
    Ok(chunks)
}

fn png_chunk(bytes: &[u8], offset: usize) -> Result<Option<Chunk<'_>>, FeedError> {
    if offset == bytes.len() {
        return Ok(None);
    }
    let length =
        be_u32(bytes, offset).ok_or_else(|| FeedError::new("truncated PNG chunk"))? as usize;
    let kind_bytes = bytes
        .get(offset + 4..offset + 8)
        .ok_or_else(|| FeedError::new("truncated PNG type"))?;
    let (data_start, data_end, crc_end) = chunk_bounds(bytes.len(), offset, length)?;
    let expected = be_u32(bytes, data_end).unwrap_or(0);
    if crc32(&bytes[offset + 4..data_end]) != expected {
        return Err(FeedError::new("PNG CRC mismatch"));
    }
    let kind: [u8; 4] = kind_bytes
        .try_into()
        .map_err(|_| FeedError::new("invalid PNG chunk type"))?;
    Ok(Some(Chunk {
        kind,
        data: &bytes[data_start..data_end],
        next: crc_end,
    }))
}

fn chunk_bounds(
    byte_len: usize,
    offset: usize,
    length: usize,
) -> Result<(usize, usize, usize), FeedError> {
    let data_start = offset + 8;
    let data_end = data_start
        .checked_add(length)
        .ok_or_else(|| FeedError::new("PNG chunk overflow"))?;
    let crc_end = data_end
        .checked_add(4)
        .ok_or_else(|| FeedError::new("PNG chunk overflow"))?;
    if crc_end > byte_len {
        return Err(FeedError::new("truncated PNG data"));
    }
    Ok((data_start, data_end, crc_end))
}

fn collect_chunk(chunks: &mut PngChunks, chunk: Chunk<'_>) -> Result<(), FeedError> {
    if chunk.kind == *b"IHDR" {
        if chunks.ihdr.is_some() {
            return Err(FeedError::new("duplicate PNG IHDR"));
        }
        chunks.ihdr = Some(parse_ihdr(chunk.data)?);
    } else if chunk.kind == *b"PLTE" {
        chunks.palette.extend_from_slice(chunk.data);
    } else if chunk.kind == *b"tRNS" {
        chunks.transparency.extend_from_slice(chunk.data);
    } else if chunk.kind == *b"IDAT" {
        chunks.idat.extend_from_slice(chunk.data);
    } else if chunk.kind == *b"IEND" {
        chunks.end = true;
    }
    Ok(())
}

fn parse_ihdr(data: &[u8]) -> Result<Ihdr, FeedError> {
    if data.len() != 13 {
        return Err(FeedError::new("invalid PNG IHDR length"));
    }
    let ihdr = Ihdr {
        width: be_u32(data, 0).unwrap_or(0) as usize,
        height: be_u32(data, 4).unwrap_or(0) as usize,
        bit_depth: data[8],
        color_type: data[9],
        compression: data[10],
        filter: data[11],
        interlace: data[12],
    };
    validate_ihdr(&ihdr)?;
    Ok(ihdr)
}

fn valid_png_dimension(dimension: usize) -> bool {
    dimension > 0 && dimension <= MAX_PNG_DIMENSION as usize
}

fn validate_ihdr(ihdr: &Ihdr) -> Result<(), FeedError> {
    if !valid_png_dimension(ihdr.width) || !valid_png_dimension(ihdr.height) {
        return Err(FeedError::new("unsupported PNG dimensions"));
    }
    if ihdr.bit_depth != 8 || ihdr.compression != 0 || ihdr.filter != 0 {
        return Err(FeedError::new("unsupported PNG header"));
    }
    if ihdr.interlace != 0 {
        return Err(FeedError::new("interlaced PNG unsupported"));
    }
    if channels(ihdr.color_type).is_none() {
        return Err(FeedError::new("unsupported PNG color type"));
    }
    Ok(())
}

fn channels(color_type: u8) -> Option<usize> {
    match color_type {
        0 => Some(1),
        2 => Some(3),
        3 => Some(1),
        4 => Some(2),
        6 => Some(4),
        _ => None,
    }
}

fn decode_image(ihdr: Ihdr, chunks: &PngChunks) -> Result<PngImage, FeedError> {
    let channels = channels(ihdr.color_type).unwrap_or(1);
    let row_len = ihdr
        .width
        .checked_mul(channels)
        .ok_or_else(|| FeedError::new("PNG row overflow"))?;
    let expected = row_len
        .checked_add(1)
        .and_then(|row| row.checked_mul(ihdr.height))
        .ok_or_else(|| FeedError::new("PNG size overflow"))?;
    validate_palette(ihdr.color_type, &chunks.palette)?;
    let compressed_size = chunks.idat.len();
    if compressed_size > TILE_LIMIT {
        return Err(FeedError::new("PNG data exceeds tile cap"));
    }
    let inflated = inflate_exact(&chunks.idat, expected)?;
    let rows = unfilter_rows(&inflated, ihdr.width, ihdr.height, channels)?;
    to_rgba(ihdr, &rows, chunks)
}

fn validate_palette(color_type: u8, palette: &[u8]) -> Result<(), FeedError> {
    if color_type == 3 && (palette.len() < 3 || !palette.len().is_multiple_of(3)) {
        return Err(FeedError::new("indexed PNG palette invalid"));
    }
    Ok(())
}

fn inflate_exact(bytes: &[u8], expected: usize) -> Result<Vec<u8>, FeedError> {
    let mut out = Vec::with_capacity(expected);
    let mut reader = flate2::read::ZlibDecoder::new(bytes).take(expected as u64 + 1);
    reader
        .read_to_end(&mut out)
        .map_err(|error| FeedError::new(error.to_string()))?;
    if out.len() != expected {
        return Err(FeedError::new("PNG pixel data length mismatch"));
    }
    Ok(out)
}

fn unfilter_rows(
    data: &[u8],
    width: usize,
    height: usize,
    channels: usize,
) -> Result<Vec<u8>, FeedError> {
    let row_len = width * channels;
    let mut rows = vec![0; row_len * height];
    for y in 0..height {
        let filter = data[y * (row_len + 1)];
        let raw_start = y * (row_len + 1) + 1;
        let raw = &data[raw_start..raw_start + row_len];
        let (before, current) = rows.split_at_mut(y * row_len);
        let prior = prior_row(before, row_len, y);
        unfilter_row(filter, raw, prior, channels, &mut current[..row_len])?;
    }
    Ok(rows)
}

fn prior_row(completed: &[u8], row_len: usize, row: usize) -> &[u8] {
    if row == 0 {
        return &[];
    }
    let start = row_len * (row - 1);
    completed.get(start..start + row_len).unwrap_or(&[])
}

fn unfilter_row(
    filter: u8,
    raw: &[u8],
    prior: &[u8],
    bpp: usize,
    out: &mut [u8],
) -> Result<(), FeedError> {
    match filter {
        0 => out.copy_from_slice(raw),
        1 => sub_row(raw, prior, bpp, out),
        2 => up_row(raw, prior, bpp, out),
        3 => average_row(raw, prior, bpp, out),
        4 => paeth_row(raw, prior, bpp, out),
        _ => return Err(FeedError::new("unknown PNG row filter")),
    }
    Ok(())
}

fn sub_row(raw: &[u8], prior: &[u8], bpp: usize, out: &mut [u8]) {
    for i in 0..raw.len() {
        let left = if i >= bpp { out[i - bpp] } else { 0 };
        let _ = prior;
        out[i] = raw[i].wrapping_add(left);
    }
}

fn up_row(raw: &[u8], prior: &[u8], _bpp: usize, out: &mut [u8]) {
    for i in 0..raw.len() {
        out[i] = raw[i].wrapping_add(prior.get(i).copied().unwrap_or(0));
    }
}

fn average_row(raw: &[u8], prior: &[u8], bpp: usize, out: &mut [u8]) {
    for i in 0..raw.len() {
        let left = if i >= bpp { out[i - bpp] } else { 0 };
        let up = prior.get(i).copied().unwrap_or(0);
        let mean = (u16::from(left) + u16::from(up)) / 2;
        out[i] = raw[i].wrapping_add(mean as u8);
    }
}

fn paeth_row(raw: &[u8], prior: &[u8], bpp: usize, out: &mut [u8]) {
    for i in 0..raw.len() {
        let left = if i >= bpp { out[i - bpp] } else { 0 };
        let up = prior.get(i).copied().unwrap_or(0);
        let upper_left = if i >= bpp {
            prior.get(i - bpp).copied().unwrap_or(0)
        } else {
            0
        };
        out[i] = raw[i].wrapping_add(paeth(left, up, upper_left));
    }
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = i32::from(a);
    let b = i32::from(b);
    let c = i32::from(c);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn to_rgba(ihdr: Ihdr, rows: &[u8], chunks: &PngChunks) -> Result<PngImage, FeedError> {
    let channels = channels(ihdr.color_type).unwrap_or(1);
    let mut rgba = Vec::with_capacity(ihdr.width * ihdr.height * 4);
    for pixel in rows.chunks_exact(channels) {
        rgba.extend_from_slice(&convert_pixel(
            ihdr.color_type,
            pixel,
            &chunks.palette,
            &chunks.transparency,
        )?);
    }
    Ok(PngImage {
        width: ihdr.width,
        height: ihdr.height,
        rgba,
    })
}

fn convert_pixel(
    color_type: u8,
    pixel: &[u8],
    palette: &[u8],
    transparency: &[u8],
) -> Result<[u8; 4], FeedError> {
    match color_type {
        0 => Ok([pixel[0], pixel[0], pixel[0], 255]),
        2 => Ok([pixel[0], pixel[1], pixel[2], 255]),
        3 => indexed_pixel(pixel[0], palette, transparency),
        4 => Ok([pixel[0], pixel[0], pixel[0], pixel[1]]),
        6 => Ok([pixel[0], pixel[1], pixel[2], pixel[3]]),
        _ => Err(FeedError::new("unsupported PNG color type")),
    }
}

fn indexed_pixel(index: u8, palette: &[u8], transparency: &[u8]) -> Result<[u8; 4], FeedError> {
    let offset = usize::from(index) * 3;
    let Some(rgb) = palette.get(offset..offset + 3) else {
        return Err(FeedError::new("PNG palette index out of range"));
    };
    let alpha = transparency.get(usize::from(index)).copied().unwrap_or(255);
    Ok([rgb[0], rgb[1], rgb[2], alpha])
}

fn be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let bytes = bytes.get(offset..offset + 4)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn parse_json(raw: &str) -> Result<Value, FeedError> {
    serde_json::from_str(raw).map_err(|error| FeedError::new(error.to_string()))
}

fn numeric(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        .filter(|number| number.is_finite())
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(sanitize)
        .or_else(|| value.as_u64().map(|number| number.to_string()))
}

fn boolish(value: &Value) -> Option<bool> {
    value.as_bool().or_else(
        || match value.as_str()?.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        },
    )
}

fn movement_degrees(value: &Value) -> Option<f64> {
    numeric(value).or_else(|| value.as_str().and_then(compass_degrees))
}

fn compass_degrees(raw: &str) -> Option<f64> {
    const POINTS: [(&str, f64); 16] = [
        ("N", 0.0),
        ("NNE", 22.5),
        ("NE", 45.0),
        ("ENE", 67.5),
        ("E", 90.0),
        ("ESE", 112.5),
        ("SE", 135.0),
        ("SSE", 157.5),
        ("S", 180.0),
        ("SSW", 202.5),
        ("SW", 225.0),
        ("WSW", 247.5),
        ("W", 270.0),
        ("WNW", 292.5),
        ("NW", 315.0),
        ("NNW", 337.5),
    ];
    let key = raw.trim().to_ascii_uppercase();
    POINTS
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, degrees)| *degrees)
}

fn wind_to_kt(value: f64, unit: &str) -> f64 {
    let normalized = unit.trim().to_ascii_lowercase();
    if normalized.contains("mph") {
        value * MPH_TO_KT
    } else if normalized.contains("km") {
        value * KMH_TO_KT
    } else if normalized.contains("m/s") || normalized.contains("ms") {
        value * MS_TO_KT
    } else {
        value
    }
}

fn parse_epoch(raw: &str) -> Option<i64> {
    if raw.is_empty() {
        return None;
    }
    sgp4::chrono::DateTime::parse_from_rfc3339(raw)
        .map(|time| time.timestamp())
        .ok()
        .or_else(|| parse_naive_epoch(raw))
        .or_else(|| {
            sgp4::chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                .map(|date| {
                    date.and_hms_opt(0, 0, 0)
                        .map(|time| time.and_utc().timestamp())
                })
                .ok()
                .flatten()
        })
}

fn parse_naive_epoch(raw: &str) -> Option<i64> {
    ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M"]
        .iter()
        .find_map(|format| {
            sgp4::chrono::NaiveDateTime::parse_from_str(raw, format)
                .map(|time| time.and_utc().timestamp())
                .ok()
        })
}

fn valid_lat_lon(lat: f64, lon: f64) -> bool {
    lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
}

fn sort_cyclones(cyclones: &mut [Cyclone]) {
    cyclones.sort_by(|a, b| {
        status_rank(a)
            .cmp(&status_rank(b))
            .then_with(|| b.wind_kt.total_cmp(&a.wind_kt))
            .then_with(|| a.name.cmp(&b.name))
    });
}

fn status_rank(storm: &Cyclone) -> u8 {
    if storm.status == "ACTIVE" { 0 } else { 1 }
}

fn build_report(mut cyclones: Vec<Cyclone>, radar: Option<RadarData>) -> RadarReport {
    sort_cyclones(&mut cyclones);
    let active_count = cyclones
        .iter()
        .filter(|storm| storm.status == "ACTIVE")
        .count();
    let radar = radar.unwrap_or_default();
    let has_grid = !radar.global_grid.is_empty();
    RadarReport {
        cyclones,
        active_count,
        global_grid: radar.global_grid,
        global_w: if has_grid { GLOBAL_W as u16 } else { 0 },
        global_h: if has_grid { GLOBAL_H as u16 } else { 0 },
        radar_stamp: radar.stamp,
        radar_source: if has_grid {
            "RainViewer".into()
        } else {
            String::new()
        },
    }
}

fn latest_observed(report: &RadarReport) -> u64 {
    report
        .cyclones
        .iter()
        .filter_map(storm_observed)
        .max()
        .unwrap_or_else(now)
}

fn storm_observed(storm: &Cyclone) -> Option<u64> {
    parse_epoch(&storm.updated)
        .or_else(|| {
            storm
                .track
                .last()
                .and_then(|point| parse_epoch(&point.time))
        })
        .map(|epoch| epoch.max(0) as u64)
}

fn source_label(eonet: bool, nhc: bool, gdacs: bool, radar: bool) -> String {
    let mut parts = Vec::new();
    if eonet {
        parts.push("NASA EONET");
    }
    if nhc {
        parts.push("NOAA NHC");
    }
    if gdacs {
        parts.push("GDACS");
    }
    if radar {
        parts.push("RainViewer");
    }
    if parts.is_empty() {
        "unavailable".into()
    } else {
        parts.join(" / ")
    }
}

fn build_snapshot(report: RadarReport, source: &str, observed: u64) -> Snapshot {
    let mut snap = snapshot("radar", source, observed);
    let recent = report.cyclones.len().saturating_sub(report.active_count);
    snap.lines.push(format!(
        "CYCLONES ACTIVE {:>2}  RECENT {:>2}",
        report.active_count, recent
    ));
    snap.lines
        .extend(report.cyclones.iter().take(12).map(cyclone_line));
    snap.points
        .extend(report.cyclones.iter().take(100).map(cyclone_point));
    snap.values
        .extend(report.cyclones.iter().map(|storm| storm.wind_kt));
    snap.radar = Some(Arc::new(report));
    snap
}

fn cyclone_line(storm: &Cyclone) -> String {
    let pressure = storm
        .pressure_mb
        .map_or("--".into(), |pressure| format!("{pressure:.0}MB"));
    format!(
        "{} {} CAT{} {:.0}KT {} {}",
        storm.name, storm.basin, storm.saffir_level, storm.wind_kt, storm.status, pressure
    )
}

fn cyclone_point(storm: &Cyclone) -> Point {
    Point {
        lat: storm.lat,
        lon: storm.lon,
        label: format!("{} {} {:.0}KT", storm.name, storm.category, storm.wind_kt),
        value: storm.wind_kt,
        ..Point::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::io::Write;

    #[test]
    fn eonet_tracks_latest_wind_motion_and_basin() {
        let raw = r#"{
            "events":[{
                "id":"EONET_1",
                "title":"Hurricane Zella",
                "geometry":[
                    {"date":"2026-10-01T00:00:00Z","type":"Point","coordinates":[-70.0,18.0],"magnitudeValue":65,"magnitudeUnit":"kts"},
                    {"date":"2026-10-01T06:00:00Z","type":"Point","coordinates":[-70.0,18.0],"magnitudeValue":70,"magnitudeUnit":"kts"},
                    {"date":"2026-10-01T12:00:00Z","type":"Point","coordinates":[-69.0,18.6],"magnitudeValue":85,"magnitudeUnit":"kts"}
                ]
            }]
        }"#;
        let storms = parse_eonet(raw).unwrap();
        assert_eq!(storms.len(), 1);
        let storm = &storms[0];
        assert_eq!(storm.name, "Zella");
        assert_eq!(storm.track.len(), 3);
        assert_eq!(storm.lat, 18.6);
        assert_eq!(storm.lon, -69.0);
        assert_eq!(storm.wind_kt, 85.0);
        assert_eq!(storm.status, "ACTIVE");
        assert_eq!(storm.basin, "ATLANTIC");
        assert_eq!(storm.category, "HURRICANE");
        assert_eq!(storm.saffir_level, 2);
        assert!(storm.heading_deg.unwrap() > 20.0 && storm.heading_deg.unwrap() < 70.0);
        assert!(storm.speed_kt.unwrap() > 8.0 && storm.speed_kt.unwrap() < 15.0);
    }

    #[test]
    fn nhc_numeric_strings_compass_and_pressure() {
        let raw = r#"{"activeStorms":[{
            "id":"al012026","name":"Tropical Storm Alpha","classification":"TS",
            "intensity":"55","pressure":"997","movementDir":"NNW","movementSpeed":12,
            "latitudeNumeric":24.5,"longitudeNumeric":-82.25,"lastUpdate":"2026-10-01T12:00:00Z"
        }]}"#;
        let storms = parse_nhc(raw).unwrap();
        assert_eq!(storms.len(), 1);
        let storm = &storms[0];
        assert_eq!(storm.name, "Alpha");
        assert_eq!(storm.wind_kt, 55.0);
        assert_eq!(storm.pressure_mb, Some(997.0));
        assert_eq!(storm.heading_deg, Some(337.5));
        assert_eq!(storm.speed_kt, Some(12.0));
        assert_eq!(storm.category, "TROPICAL STORM");
        assert_eq!(storm.status, "ACTIVE");
        let fallback = parse_nhc(
            r#"{"activeStorms":[{"name":"Bravo","classification":"H2","latitudeNumeric":20.0,"longitudeNumeric":-70.0}]}"#,
        )
        .unwrap();
        assert_eq!(fallback[0].wind_kt, 83.0);
        assert_eq!(fallback[0].saffir_level, 2);
    }

    #[test]
    fn gdacs_merges_duplicate_and_keeps_inactive_recent() {
        let active_raw = r#"{"activeStorms":[{
            "id":"al022026","name":"Beta","classification":"H1","intensity":75,
            "latitudeNumeric":22.0,"longitudeNumeric":-60.0,"movementDir":280,"movementSpeed":10
        }]}"#;
        let gdacs_raw = r#"{"features":[
            {"type":"Feature","geometry":{"coordinates":[-60.1,22.1]},"properties":{
                "eventtype":"TC","eventid":1001,"name":"BETA-26","country":"Leeward Islands",
                "alertlevel":"Red","isactive":"true","todate":"2099-01-01T00:00:00Z",
                "severitydata":{"severity":140,"severityunit":"km/h"}
            }},
            {"type":"Feature","geometry":{"coordinates":[95.0,-12.0]},"properties":{
                "eventtype":"TC","eventid":1002,"name":"Gamma-26","country":"Australia",
                "alertlevel":"Orange","isactive":"false","todate":"2099-01-01T00:00:00Z",
                "severitydata":{"severity":100,"severityunit":"km/h"}
            }}
        ]}"#;
        let nhc = parse_nhc(active_raw).unwrap();
        let gdacs = parse_gdacs(gdacs_raw).unwrap();
        assert_eq!(gdacs.len(), 2);
        let merged = merge_feeds(None, Some(&nhc), Some(&gdacs));
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "Beta");
        assert_eq!(merged[0].alert, "RED");
        assert_eq!(merged[0].region, "Leeward Islands");
        assert!(merged[0].source.contains("GDACS"));
        assert_eq!(merged[1].name, "Gamma");
        assert_eq!(merged[1].status, "RECENT");
        assert!((merged[0].wind_kt - 140.0 * KMH_TO_KT).abs() < 0.01);
    }

    #[test]
    fn basin_and_saffir_classification_cover_all_oceans() {
        assert_eq!(basin_name(25.0, -75.0), "ATLANTIC");
        assert_eq!(basin_name(15.0, -125.0), "E PACIFIC");
        assert_eq!(basin_name(18.0, 145.0), "W PACIFIC");
        assert_eq!(basin_name(15.0, 65.0), "N INDIAN");
        assert_eq!(basin_name(-20.0, 70.0), "S INDIAN");
        assert_eq!(basin_name(-20.0, 160.0), "S PACIFIC");
        assert_eq!(saffir_level(20.0), 0);
        assert_eq!(saffir_level(40.0), 0);
        assert_eq!(saffir_level(64.0), 1);
        assert_eq!(saffir_level(83.0), 2);
        assert_eq!(saffir_level(96.0), 3);
        assert_eq!(saffir_level(113.0), 4);
        assert_eq!(saffir_level(137.0), 5);
        assert_eq!(category_name(5, "W PACIFIC", 140.0), "TYPHOON");
        assert_eq!(category_name(0, "ATLANTIC", 20.0), "TROPICAL DEPRESSION");
    }

    #[test]
    fn meteo_enrichment_is_optional_and_fills_missing_pressure() {
        let mut storm = base_cyclone("x", "Test", 10.0, 20.0, 45.0, "test");
        let json: Value = serde_json::from_str(
            r#"{"current":{"pressure_msl":990.5,"wind_gusts_10m":61.0,"precipitation":2.4,"time":"2026-10-01T12:00"}}"#,
        )
        .unwrap();
        apply_meteo(&mut storm, &json);
        assert_eq!(storm.pressure_mb, Some(990.5));
        assert_eq!(storm.gust_kt, Some(61.0));
        assert_eq!(storm.precip_mm_h, Some(2.4));
    }

    #[test]
    fn batch_pressure_maps_reordered_locations_and_skips_unselected_storms() {
        let mut storms = vec![
            base_cyclone("x", "First", 10., 20., 45., "test"),
            base_cyclone("y", "Second", 11., 21., 45., "test"),
            base_cyclone("z", "Third", -12., 22., 45., "test"),
        ];
        let targets = [0, 2];
        assert!(
            pressure_url(&storms, &targets).contains("latitude=10.00,-12.00&longitude=20.00,22.00")
        );
        let json = serde_json::json!([
            {"location_id":1,"current":{"pressure_msl":997}},
            {"current":{"pressure_msl":990}}
        ]);
        apply_pressure(&mut storms, &targets, json);
        assert_eq!(storms[0].pressure_mb, Some(990.));
        assert_eq!(storms[1].pressure_mb, None);
        assert_eq!(storms[2].pressure_mb, Some(997.));
    }

    #[test]
    fn single_storm_accepts_an_object_without_location_id() {
        let mut storms = [base_cyclone("x", "First", 10., 20., 45., "test")];
        let json = serde_json::json!({"current":{"pressure_msl":987}});
        apply_pressure(&mut storms, &[0], json);
        assert_eq!(storms[0].pressure_mb, Some(987.));
    }

    #[test]
    fn duplicate_or_out_of_range_pressure_locations_reject_the_whole_batch() {
        let mut storms = [
            base_cyclone("x", "First", 10., 20., 45., "test"),
            base_cyclone("y", "Second", 11., 21., 45., "test"),
        ];
        for id in [0, 2, -1] {
            let rows = serde_json::json!([
                {"location_id":0,"current":{"pressure_msl":990}},
                {"location_id":id,"current":{"pressure_msl":997}}
            ]);
            apply_pressure(&mut storms, &[0, 1], rows);
            assert!(storms.iter().all(|s| s.pressure_mb.is_none()));
        }
    }

    #[test]
    fn png_decodes_rgb_grayscale_alpha_and_indexed_pixels() {
        let rgb_pixels = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];
        let rgb = decode_png(&make_png(
            2,
            2,
            2,
            &plain_scanlines(2, 2, 3, &rgb_pixels),
            &[],
            &[],
        ))
        .unwrap();
        assert_eq!(rgb.rgba[..4], [255, 0, 0, 255]);

        let gray = decode_png(&make_png(
            2,
            1,
            0,
            &plain_scanlines(2, 1, 1, &[7, 240]),
            &[],
            &[],
        ))
        .unwrap();
        assert_eq!(gray.rgba, vec![7, 7, 7, 255, 240, 240, 240, 255]);

        let rgba_pixels = [1, 2, 3, 4, 254, 253, 252, 128];
        let rgba = decode_png(&make_png(
            2,
            1,
            6,
            &plain_scanlines(2, 1, 4, &rgba_pixels),
            &[],
            &[],
        ))
        .unwrap();
        assert_eq!(rgba.rgba, rgba_pixels);

        let gray_alpha_pixels = [20, 128, 200, 255];
        let gray_alpha = decode_png(&make_png(
            2,
            1,
            4,
            &plain_scanlines(2, 1, 2, &gray_alpha_pixels),
            &[],
            &[],
        ))
        .unwrap();
        assert_eq!(gray_alpha.rgba, vec![20, 20, 20, 128, 200, 200, 200, 255]);

        let indexed_pixels = [0, 1];
        let palette = [255, 0, 0, 0, 255, 0];
        let transparency = [128, 255];
        let indexed = decode_png(&make_png(
            2,
            1,
            3,
            &plain_scanlines(2, 1, 1, &indexed_pixels),
            &palette,
            &transparency,
        ))
        .unwrap();
        assert_eq!(indexed.rgba, vec![255, 0, 0, 128, 0, 255, 0, 255]);
    }

    #[test]
    fn png_unfilters_sub_up_average_and_paeth_rows() {
        let width = 5;
        let height = 5;
        let channels = 3;
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                pixels.extend_from_slice(&[(x * 17 + y) as u8, (x + y * 11) as u8, 200]);
            }
        }
        let scanlines = filtered_scanlines(width, height, channels, &pixels);
        let decoded = decode_png(&make_png(width, height, 2, &scanlines, &[], &[])).unwrap();
        assert_eq!(decoded.width, width);
        for index in 0..width * height {
            assert_eq!(decoded.rgba[index * 4], pixels[index * 3]);
            assert_eq!(decoded.rgba[index * 4 + 1], pixels[index * 3 + 1]);
            assert_eq!(decoded.rgba[index * 4 + 2], pixels[index * 3 + 2]);
            assert_eq!(decoded.rgba[index * 4 + 3], 255);
        }
    }

    #[test]
    fn rainviewer_index_uses_latest_past_frame_and_rejects_bad_base() {
        let raw = r#"{
            "host":"https://tilecache.rainviewer.com/",
            "radar":{"past":[
                {"time":100,"path":"/v2/radar/100"},
                {"time":300,"path":"/v2/radar/300"},
                {"time":200,"path":"/v2/radar/200"}
            ]}
        }"#;
        let (host, path, stamp) = parse_rainviewer_index(raw).unwrap();
        assert_eq!(host, "https://tilecache.rainviewer.com");
        assert_eq!(path, "/v2/radar/300");
        assert_eq!(stamp, 300);
        assert_eq!(
            tile_url(&host, &path, 2, 1, 3),
            "https://tilecache.rainviewer.com/v2/radar/300/256/2/1/3/2/1_1.png"
        );
        assert!(
            parse_rainviewer_index(
                r#"{"host":"http://bad","radar":{"past":[{"time":1,"path":"/x"}]}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn partial_failure_helpers_keep_successful_side_alive() {
        assert!(feeds_unavailable(false, None));
        assert!(!feeds_unavailable(true, None));
        let radar_only = RadarData {
            global_grid: vec![1; GLOBAL_W * GLOBAL_H],
            stamp: 42,
            storm_grid: None,
        };
        assert!(!feeds_unavailable(false, Some(&radar_only)));
        let report = build_report(Vec::new(), Some(radar_only));
        assert_eq!(report.global_w, GLOBAL_W as u16);
        assert_eq!(report.radar_stamp, 42);
        let snap = build_snapshot(report, "RainViewer", 42);
        assert_eq!(snap.id, "radar");
        assert!(snap.radar.is_some());
    }

    #[test]
    fn invalid_png_and_palette_overflow_are_rejected() {
        assert!(decode_png(b"not a png").is_err());
        let indexed_pixels = [2];
        let palette = [255, 0, 0];
        let png = make_png(
            1,
            1,
            3,
            &plain_scanlines(1, 1, 1, &indexed_pixels),
            &palette,
            &[],
        );
        assert!(decode_png(&png).is_err());
    }

    #[test]
    fn reflectivity_grid_helpers_are_deterministic_and_bounded() {
        let red = reflectivity([255, 20, 20, 255]);
        let blue = reflectivity([20, 20, 255, 255]);
        assert!(red > blue);
        assert_eq!(reflectivity([255, 0, 0, 0]), 0);
        let image = PngImage {
            width: 1,
            height: 1,
            rgba: vec![255, 0, 0, 255],
        };
        let mut grid = vec![0; GLOBAL_W * GLOBAL_H];
        sample_global_tile(&mut grid, 5, &image);
        assert_eq!(grid[15 * GLOBAL_W + 16], reflectivity([255, 0, 0, 255]));
        assert_eq!(grid[15 * GLOBAL_W + 15], 0);
        assert_eq!(grid[16 * GLOBAL_W + 16], 0);
        let crop = crop_storm_tile(&image, 0.5, 0.5);
        assert_eq!(crop.len(), STORM_GRID * STORM_GRID);
        assert!(crop.iter().all(|value| *value == crop[0]));
    }

    #[test]
    fn empty_and_partial_source_results_remain_mergeable() {
        let merged = merge_feeds(Some(&[]), None, None);
        assert!(merged.is_empty());
        let mut cyclone = base_cyclone("id", "Delta", 1.0, 2.0, 35.0, "one");
        cyclone.status = "RECENT".into();
        let active = base_cyclone("id2", "Epsilon", 1.0, 2.0, 90.0, "two");
        let mut ordered = vec![cyclone.clone(), active];
        sort_cyclones(&mut ordered);
        assert_eq!(ordered[0].name, "Epsilon");
        assert_eq!(ordered[1].name, "Delta");
        cyclone.pressure_mb = None;
        assert_eq!(source_label(true, false, true, false), "NASA EONET / GDACS");
    }

    fn plain_scanlines(width: usize, height: usize, channels: usize, pixels: &[u8]) -> Vec<u8> {
        let row_len = width * channels;
        let mut out = Vec::new();
        for y in 0..height {
            out.push(0);
            out.extend_from_slice(&pixels[y * row_len..(y + 1) * row_len]);
        }
        out
    }

    fn filtered_scanlines(width: usize, height: usize, channels: usize, pixels: &[u8]) -> Vec<u8> {
        let row_len = width * channels;
        let mut out = Vec::new();
        let mut prior = vec![0; row_len];
        for y in 0..height {
            let row = &pixels[y * row_len..(y + 1) * row_len];
            let filter = (y % 5) as u8;
            out.push(filter);
            let encoded = encode_filter(row, &prior, channels, filter);
            out.extend_from_slice(&encoded);
            prior = row.to_vec();
        }
        out
    }

    fn encode_filter(row: &[u8], prior: &[u8], bpp: usize, filter: u8) -> Vec<u8> {
        (0..row.len())
            .map(|i| encode_filter_byte(row, prior, bpp, filter, i))
            .collect()
    }

    fn encode_filter_byte(row: &[u8], prior: &[u8], bpp: usize, filter: u8, i: usize) -> u8 {
        let left = if i >= bpp { row[i - bpp] } else { 0 };
        let up = prior[i];
        let upper_left = if i >= bpp { prior[i - bpp] } else { 0 };
        let predictor = match filter {
            0 => 0,
            1 => left,
            2 => up,
            3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
            _ => paeth(left, up, upper_left),
        };
        row[i].wrapping_sub(predictor)
    }

    fn make_png(
        width: usize,
        height: usize,
        color_type: u8,
        scanlines: &[u8],
        palette: &[u8],
        transparency: &[u8],
    ) -> Vec<u8> {
        let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&(width as u32).to_be_bytes());
        ihdr.extend_from_slice(&(height as u32).to_be_bytes());
        ihdr.extend_from_slice(&[8, color_type, 0, 0, 0]);
        append_test_chunk(&mut png, b"IHDR", &ihdr);
        if !palette.is_empty() {
            append_test_chunk(&mut png, b"PLTE", palette);
        }
        if !transparency.is_empty() {
            append_test_chunk(&mut png, b"tRNS", transparency);
        }
        let compressed = zlib_compress(scanlines);
        append_test_chunk(&mut png, b"IDAT", &compressed);
        append_test_chunk(&mut png, b"IEND", &[]);
        png
    }

    fn append_test_chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let checksum = crc32(&png[png.len() - data.len() - 4..]);
        png.extend_from_slice(&checksum.to_be_bytes());
    }

    fn zlib_compress(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }
}
