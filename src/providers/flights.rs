use super::{Acquired, FeedError, get, post, snapshot};
use crate::model::{Aircraft, Point, sanitize};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};

const VECTOR_LIMIT: usize = 4000;
const FEET_TO_METERS: f64 = 0.3048;
const KNOTS_TO_METERS_PER_SECOND: f64 = 0.514_444;

struct Token {
    value: String,
    expires: u64,
    identity: String,
}
static TOKEN: OnceLock<Mutex<Option<Token>>> = OnceLock::new();
static ACTIVE_IDENTITY: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static TOKEN_EPOCH: AtomicU64 = AtomicU64::new(0);

pub(super) fn fetch(
    agent: &ureq::Agent,
    credentials: Option<(&str, &str)>,
    observer: Option<(f64, f64)>,
) -> Result<Acquired, FeedError> {
    let bbox = regional_bbox(observer);
    // Without OpenSky credentials, anonymous OpenSky is throttled hard. Prefer
    // keyless adsb.lol around the observer, keeping anonymous OpenSky (with the
    // optional regional box) as the fallback.
    if credentials.is_none() {
        return match adsb(agent, observer) {
            Ok(acquired) => Ok(acquired),
            Err(adsb_error) => opensky(agent, None, bbox)
                .and_then(|(raw, remaining, retry)| {
                    opensky_acquired(&raw, remaining, retry, false, bbox.is_some(), observer)
                })
                .map_err(|opensky_error| FeedError {
                    message: format!(
                        "adsb.lol failed: {}; OpenSky fallback failed: {}",
                        adsb_error.message, opensky_error.message
                    ),
                    retry_after: opensky_error.retry_after,
                }),
        };
    }
    let error = match opensky(agent, credentials, bbox) {
        Ok((raw, remaining, retry)) => {
            let regional = bbox.is_some();
            match opensky_acquired(
                &raw,
                remaining,
                retry,
                credentials.is_some(),
                regional,
                observer,
            ) {
                Ok(acquired) => return Ok(acquired),
                Err(error) => error,
            }
        }
        Err(error) => error,
    };
    adsb_fallback(agent, observer, error)
}

/// Optional regional OpenSky query box around the widget's first city.
///
/// Set `CYBERCENTER_OPENSKY_BBOX_DEG` to a half-height in degrees of latitude
/// (for example `1.5`) to request only aircraft near the observer instead of the
/// whole world. The longitude half-width is scaled so the box stays roughly
/// square on the ground. A box of at most 25 square degrees costs one OpenSky
/// credit per request instead of four for a global query.
#[derive(Clone, Copy, Debug, PartialEq)]
struct BBox {
    lamin: f64,
    lomin: f64,
    lamax: f64,
    lomax: f64,
}

fn regional_bbox(observer: Option<(f64, f64)>) -> Option<BBox> {
    let half = std::env::var("CYBERCENTER_OPENSKY_BBOX_DEG")
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()?;
    bbox_around(observer?, half)
}

fn bbox_around((lat, lon): (f64, f64), half_lat: f64) -> Option<BBox> {
    if !half_lat.is_finite() || half_lat <= 0.0 || !lat.is_finite() || !lon.is_finite() {
        return None;
    }
    let half_lat = half_lat.min(45.0);
    let half_lon = (half_lat / lat.to_radians().cos().max(0.2)).min(180.0);
    Some(BBox {
        lamin: (lat - half_lat).max(-90.0),
        lamax: (lat + half_lat).min(90.0),
        lomin: (lon - half_lon).max(-180.0),
        lomax: (lon + half_lon).min(180.0),
    })
}

fn opensky(
    agent: &ureq::Agent,
    credentials: Option<(&str, &str)>,
    bbox: Option<BBox>,
) -> Result<(String, Option<u64>, Option<u64>), FeedError> {
    let token = credentials
        .as_ref()
        .map(|(id, secret)| access_token(agent, id, secret))
        .transpose()?;
    let response = states(agent, token.as_deref(), bbox);
    match response {
        Err(error) if token.is_some() && error.message.contains("authentication expired") => {
            retry_authenticated(agent, credentials, bbox)
        }
        other => other,
    }
}

fn opensky_acquired(
    raw: &str,
    remaining: Option<u64>,
    retry: Option<u64>,
    authenticated: bool,
    regional: bool,
    observer: Option<(f64, f64)>,
) -> Result<Acquired, FeedError> {
    let mut snap = parse_with_observer(raw, observer)?;
    // A regional box costs 1 credit instead of 4, so anonymous users can poll
    // about every 5 minutes and still stay under 400 credits per day.
    let delay = match (authenticated, regional) {
        (true, _) => 120,
        (false, true) => 300,
        (false, false) => 900,
    };
    let delay = if remaining.is_some_and(|n| n < 20) {
        3600
    } else {
        delay
    };
    snap.fetched = crate::model::now();
    Ok(Acquired {
        snapshot: snap,
        satellite_json: None,
        min_delay: Some(delay.max(retry.unwrap_or(0))),
        retry_after: None,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LookupKind {
    Hex,
    Squawk,
    Aircraft,
}

/// Looks up one flight, registration, transponder id, or squawk through adsb.lol.
pub(crate) fn lookup_flight(query: &str) -> Result<Vec<Point>, String> {
    let query = lookup_query(query)?;
    let agent = super::http::shared_agent();
    match lookup_kind(&query) {
        LookupKind::Hex => lookup_endpoint(agent, "hex", &query),
        LookupKind::Squawk => lookup_endpoint(agent, "squawk", &query),
        LookupKind::Aircraft => {
            let callsign = lookup_endpoint(agent, "callsign", &query);
            if matches!(&callsign, Ok(points) if !points.is_empty()) {
                callsign
            } else {
                lookup_endpoint(agent, "reg", &query)
            }
        }
    }
}

fn lookup_query(query: &str) -> Result<String, String> {
    let query: String = query
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if !(2..=12).contains(&query.len()) || !query.bytes().any(|b| b.is_ascii_alphanumeric()) {
        return Err("flight lookup needs 2-12 letters, digits, or hyphens".into());
    }
    Ok(query)
}

fn lookup_kind(query: &str) -> LookupKind {
    if query.len() == 6 && query.bytes().all(|b| b.is_ascii_hexdigit()) {
        LookupKind::Hex
    } else if query.len() == 4 && query.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        LookupKind::Squawk
    } else {
        LookupKind::Aircraft
    }
}

fn lookup_endpoint(agent: &ureq::Agent, kind: &str, query: &str) -> Result<Vec<Point>, String> {
    let url = format!("https://api.adsb.lol/v2/{kind}/{query}");
    let raw =
        super::http::get_text_bounded(agent, &url, 1024 * 1024).map_err(|error| error.message)?;
    parse_adsb(&raw)
        .map(|(points, _)| points)
        .map_err(|error| error.message)
}

fn adsb_fallback(
    agent: &ureq::Agent,
    observer: Option<(f64, f64)>,
    opensky_error: FeedError,
) -> Result<Acquired, FeedError> {
    match adsb(agent, observer) {
        Ok(mut acquired) => {
            let retry = opensky_error.retry_after.unwrap_or(0);
            acquired.min_delay = Some(acquired.min_delay.unwrap_or(0).max(retry));
            Ok(acquired)
        }
        Err(fallback_error) => Err(FeedError {
            message: format!(
                "OpenSky failed: {}; adsb.lol fallback failed: {}",
                opensky_error.message, fallback_error.message
            ),
            retry_after: opensky_error.retry_after,
        }),
    }
}

fn adsb(agent: &ureq::Agent, observer: Option<(f64, f64)>) -> Result<Acquired, FeedError> {
    let observer = observer.unwrap_or((39.74, -104.99));
    let fetch =
        |url: String| get(agent, &url, 4 * 1024 * 1024).and_then(|(raw, _, _)| parse_adsb(&raw));
    let mut urls: Vec<String> = adsb_tiles(observer, adsb_radius_nm())
        .into_iter()
        .map(|(lat, lon)| {
            format!("https://api.adsb.lol/v2/lat/{lat:.4}/lon/{lon:.4}/dist/{ADSB_MAX_DIST_NM}")
        })
        .collect();
    urls.push("https://api.adsb.lol/v2/mil".to_string());
    let responses: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = urls
            .into_iter()
            .map(|url| scope.spawn(move || fetch(url)))
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(FeedError::new("adsb.lol worker panicked")))
            })
            .collect()
    });
    if let Some(Err(error)) = responses.first()
        && responses.iter().all(Result::is_err)
    {
        return Err(FeedError::new(&error.message));
    }
    let mut points = Vec::new();
    let mut observed = 0;
    for response in responses.into_iter().flatten() {
        let (extra, time) = response;
        observed = observed.max(time);
        merge_points(&mut points, extra);
    }
    let mut snap = snapshot("flights", "adsb.lol", observed);
    snap.lines
        .push(format!("TRACKING {:>5} AIRCRAFT", points.len()));
    snap.points = points;
    Ok(Acquired {
        snapshot: snap,
        satellite_json: None,
        min_delay: Some(15),
        retry_after: None,
    })
}

/// adsb.lol rejects point queries wider than this.
const ADSB_MAX_DIST_NM: f64 = 250.0;
/// Default Air Traffic coverage radius around the panel's first city.
const ADSB_DEFAULT_RADIUS_NM: f64 = 500.0;
const ADSB_LIMIT_RADIUS_NM: f64 = 750.0;
const EARTH_RADIUS_NM: f64 = 3440.065;

/// Coverage radius in nautical miles: `CYBERCENTER_ADSB_RADIUS_NM`
/// (250 to 750), else 500. Above 250 nm the area is tiled with several
/// 250 nm adsb.lol queries, so larger radii cost more requests per refresh.
fn adsb_radius_nm() -> f64 {
    std::env::var("CYBERCENTER_ADSB_RADIUS_NM")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|r| r.is_finite())
        .unwrap_or(ADSB_DEFAULT_RADIUS_NM)
        .clamp(ADSB_MAX_DIST_NM, ADSB_LIMIT_RADIUS_NM)
}

/// Centers of 250 nm circles that together cover `radius_nm` around `center`:
/// the center itself plus rings of overlapping circles.
fn adsb_tiles(center: (f64, f64), radius_nm: f64) -> Vec<(f64, f64)> {
    let mut tiles = vec![center];
    // Rings of circles 1.4 circle radii apart, the last one pulled in so its
    // circles still reach the edge; neighbours on a ring are at most 1.4 circle
    // radii apart so consecutive circles overlap.
    let step = ADSB_MAX_DIST_NM * 1.4;
    let rings = ((radius_nm - ADSB_MAX_DIST_NM) / step).ceil().max(0.0) as usize;
    for i in 1..=rings {
        let ring_nm = (step * i as f64).min(radius_nm - ADSB_MAX_DIST_NM * 0.45);
        let n = ((std::f64::consts::TAU * ring_nm) / step).ceil().max(3.0) as usize;
        for k in 0..n {
            let bearing = std::f64::consts::TAU * k as f64 / n as f64;
            tiles.push(destination(center, bearing, ring_nm));
        }
    }
    tiles
}

/// Great-circle destination from `(lat, lon)` along `bearing` (radians) for `nm`.
fn destination((lat, lon): (f64, f64), bearing: f64, nm: f64) -> (f64, f64) {
    let d = nm / EARTH_RADIUS_NM;
    let (p1, l1) = (lat.to_radians(), lon.to_radians());
    let p2 = (p1.sin() * d.cos() + p1.cos() * d.sin() * bearing.cos()).asin();
    let l2 = l1 + (bearing.sin() * d.sin() * p1.cos()).atan2(d.cos() - p1.sin() * p2.sin());
    (
        p2.to_degrees(),
        (l2.to_degrees() + 540.0).rem_euclid(360.0) - 180.0,
    )
}

fn merge_points(points: &mut Vec<Point>, extra: Vec<Point>) {
    let mut seen: HashSet<String> = points.iter().map(point_key).collect();
    for point in extra {
        if points.len() >= VECTOR_LIMIT {
            break;
        }
        if seen.insert(point_key(&point)) {
            points.push(point);
        }
    }
}

fn point_key(point: &Point) -> String {
    point
        .aircraft
        .as_ref()
        .map(|aircraft| aircraft.icao.clone())
        .filter(|icao| !icao.is_empty())
        .unwrap_or_else(|| point.label.clone())
}

fn parse_adsb(raw: &str) -> Result<(Vec<Point>, u64), FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let rows = json["ac"]
        .as_array()
        .ok_or_else(|| FeedError::new("adsb.lol aircraft missing"))?;
    let observed = (json["now"].as_f64().unwrap_or(0.0) / 1000.0).max(0.0) as u64;
    Ok((
        rows.iter()
            .filter_map(adsb_point)
            .take(VECTOR_LIMIT)
            .collect(),
        observed,
    ))
}

fn adsb_point(row: &Value) -> Option<Point> {
    let lat = row["lat"].as_f64()?;
    let lon = row["lon"].as_f64()?;
    let icao = sanitize(row["hex"].as_str().unwrap_or("").trim());
    let flight = row["flight"].as_str().map(str::trim).unwrap_or("");
    let registration = sanitize(row["r"].as_str().unwrap_or("").trim());
    let aircraft_type = sanitize(row["t"].as_str().unwrap_or("").trim());
    let label = if flight.is_empty() {
        if registration.is_empty() {
            icao.clone()
        } else {
            registration.clone()
        }
    } else {
        sanitize(flight)
    };
    let speed_ms = row["gs"]
        .as_f64()
        .map(|knots| knots * KNOTS_TO_METERS_PER_SECOND);
    let on_ground = row["alt_baro"].as_str() == Some("ground");
    Some(Point {
        lat,
        lon,
        label,
        value: speed_ms.unwrap_or_default(),
        aircraft: Some(std::sync::Arc::new(Aircraft {
            icao,
            country: aircraft_details(&registration, &aircraft_type),
            altitude_m: adsb_altitude(row),
            heading: row["track"].as_f64(),
            speed_ms,
            on_ground: Some(on_ground),
            registration,
            aircraft_type,
            description: sanitize(row["desc"].as_str().unwrap_or("").trim()),
            operator: sanitize(row["ownOp"].as_str().unwrap_or("").trim()),
            squawk: sanitize(row["squawk"].as_str().unwrap_or("").trim()),
            baro_rate_fpm: row["baro_rate"].as_f64(),
            category: sanitize(row["category"].as_str().unwrap_or("").trim()),
            emergency: adsb_emergency(row),
        })),
        ..Point::default()
    })
}

fn adsb_emergency(row: &Value) -> String {
    let emergency = sanitize(row["emergency"].as_str().unwrap_or("").trim());
    if emergency.eq_ignore_ascii_case("none") {
        String::new()
    } else {
        emergency
    }
}

fn aircraft_details(registration: &str, aircraft_type: &str) -> String {
    match (registration.is_empty(), aircraft_type.is_empty()) {
        (false, false) => format!("{registration} {aircraft_type}"),
        (false, true) => registration.into(),
        (true, false) => aircraft_type.into(),
        (true, true) => String::new(),
    }
}

fn adsb_altitude(row: &Value) -> Option<f64> {
    row["alt_baro"]
        .as_f64()
        .or_else(|| row["alt_geom"].as_f64())
        .map(|feet| feet * FEET_TO_METERS)
}

fn access_token(agent: &ureq::Agent, id: &str, secret: &str) -> Result<String, FeedError> {
    let expected = identity(id, secret);
    if !identity_is_active(&expected)? {
        return Err(FeedError::new("OpenSky credentials changed"));
    }
    let epoch = TOKEN_EPOCH.load(Ordering::Acquire);
    let lock = TOKEN.get_or_init(|| Mutex::new(None));
    if let Some(cached) = cached_token(lock, &expected)? {
        return Ok(cached);
    }
    let mut fresh = obtain_token(agent, id, secret)?;
    if TOKEN_EPOCH.load(Ordering::Acquire) != epoch || !identity_is_active(&expected)? {
        return Err(FeedError::new("OpenSky credentials changed"));
    }
    fresh.identity = expected;
    install_token(lock, fresh, epoch)
}

fn cached_token(lock: &Mutex<Option<Token>>, identity: &str) -> Result<Option<String>, FeedError> {
    let token = lock
        .lock()
        .map_err(|_| FeedError::new("OpenSky token lock poisoned"))?;
    Ok(token
        .as_ref()
        .filter(|t| t.expires > crate::model::now() + 30 && t.identity == identity)
        .map(|t| t.value.clone()))
}

fn install_token(
    lock: &Mutex<Option<Token>>,
    fresh: Token,
    epoch: u64,
) -> Result<String, FeedError> {
    let value = fresh.value.clone();
    let mut token = lock
        .lock()
        .map_err(|_| FeedError::new("OpenSky token lock poisoned"))?;
    if TOKEN_EPOCH.load(Ordering::Acquire) != epoch {
        return Err(FeedError::new("OpenSky credentials changed"));
    }
    *token = Some(fresh);
    Ok(value)
}

fn retry_authenticated(
    agent: &ureq::Agent,
    credentials: Option<(&str, &str)>,
    bbox: Option<BBox>,
) -> Result<(String, Option<u64>, Option<u64>), FeedError> {
    let (id, secret) = credentials.ok_or_else(|| FeedError::new("OpenSky credentials missing"))?;
    if let Some(lock) = TOKEN.get() {
        let mut token = lock
            .lock()
            .map_err(|_| FeedError::new("OpenSky token lock poisoned"))?;
        if token
            .as_ref()
            .is_some_and(|t| t.identity == identity(id, secret))
        {
            *token = None;
        }
    }
    let token = access_token(agent, id, secret)?;
    states(agent, Some(&token), bbox)
}

fn obtain_token(agent: &ureq::Agent, id: &str, secret: &str) -> Result<Token, FeedError> {
    let body = format!(
        "grant_type=client_credentials&client_id={}&client_secret={}",
        encode(id),
        encode(secret)
    );
    let (raw, _, _) = post(
        agent,
        "https://auth.opensky-network.org/auth/realms/opensky-network/protocol/openid-connect/token",
        "application/x-www-form-urlencoded",
        body,
        16384,
    )?;
    let json: Value = serde_json::from_str(&raw).map_err(|e| FeedError::new(e.to_string()))?;
    let value = json["access_token"]
        .as_str()
        .ok_or_else(|| FeedError::new("OpenSky token missing"))?
        .to_owned();
    let expires = crate::model::now().saturating_add(json["expires_in"].as_u64().unwrap_or(1800));
    Ok(Token {
        value,
        expires,
        identity: String::new(),
    })
}

fn identity(id: &str, secret: &str) -> String {
    format!("{id}\0{secret}")
}

fn identity_is_active(expected: &str) -> Result<bool, FeedError> {
    let lock = ACTIVE_IDENTITY.get_or_init(|| Mutex::new(None));
    let active = lock
        .lock()
        .map_err(|_| FeedError::new("OpenSky identity lock poisoned"))?;
    Ok(active.as_deref() == Some(expected))
}

pub(super) fn invalidate_token(credentials: Option<(&str, &str)>) {
    TOKEN_EPOCH.fetch_add(1, Ordering::AcqRel);
    let active = credentials.map(|(id, secret)| identity(id, secret));
    if let Ok(mut current) = ACTIVE_IDENTITY.get_or_init(|| Mutex::new(None)).lock() {
        *current = active;
    }
    if let Some(lock) = TOKEN.get()
        && let Ok(mut token) = lock.lock()
    {
        *token = None;
    }
}

fn states(
    agent: &ureq::Agent,
    token: Option<&str>,
    bbox: Option<BBox>,
) -> Result<(String, Option<u64>, Option<u64>), FeedError> {
    let url = states_url(bbox);
    let url = url.as_str();
    if let Some(token) = token {
        let response = agent
            .get(url)
            .header("Authorization", &format!("Bearer {token}"))
            .config()
            .http_status_as_error(false)
            .build()
            .call()
            .map_err(|error| super::http_error(error, None))?;
        super::finish_response(response, 8 * 1024 * 1024)
    } else {
        get(agent, url, 8 * 1024 * 1024)
    }
}

fn states_url(bbox: Option<BBox>) -> String {
    const BASE: &str = "https://opensky-network.org/api/states/all";
    match bbox {
        Some(b) => format!(
            "{BASE}?lamin={:.4}&lomin={:.4}&lamax={:.4}&lomax={:.4}",
            b.lamin, b.lomin, b.lamax, b.lomax
        ),
        None => BASE.to_string(),
    }
}

#[cfg(test)]
fn parse(raw: &str) -> Result<crate::model::Snapshot, FeedError> {
    parse_with_observer(raw, None)
}

fn parse_with_observer(
    raw: &str,
    observer: Option<(f64, f64)>,
) -> Result<crate::model::Snapshot, FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let rows = json["states"]
        .as_array()
        .ok_or_else(|| FeedError::new("OpenSky states missing"))?;
    let mut snap = snapshot(
        "flights",
        "OpenSky state vectors",
        json["time"].as_u64().unwrap_or(0),
    );
    for row in prioritized_rows(rows, observer) {
        if let Some(point) = opensky_point(row) {
            snap.points.push(point);
        }
    }
    snap.lines
        .push(format!("TRACKING {:>5} AIRCRAFT", snap.points.len()));
    Ok(snap)
}

fn prioritized_rows(rows: &[Value], observer: Option<(f64, f64)>) -> Vec<&Value> {
    let mut rows: Vec<_> = rows
        .iter()
        .filter(|row| opensky_position(row).is_some())
        .collect();
    rows.sort_by_key(|row| priority(row, observer));
    rows.truncate(VECTOR_LIMIT);
    rows
}

fn priority(row: &Value, observer: Option<(f64, f64)>) -> (u8, u64) {
    let airborne_rank = match row[8].as_bool() {
        Some(false) => 0,
        None => 1,
        Some(true) => 2,
    };
    let distance = observer
        .zip(opensky_position(row))
        .map(|(observer, position)| distance(observer, position))
        .unwrap_or(f64::MAX);
    (airborne_rank, distance.max(0.0).to_bits())
}

fn opensky_position(row: &Value) -> Option<(f64, f64)> {
    row.get(6)
        .and_then(Value::as_f64)
        .zip(row.get(5).and_then(Value::as_f64))
}

fn distance((lat_a, lon_a): (f64, f64), (lat_b, lon_b): (f64, f64)) -> f64 {
    let lat_a = lat_a.to_radians();
    let lat_b = lat_b.to_radians();
    let delta_lat = lat_b - lat_a;
    let delta_lon = (lon_b - lon_a + 180.0).rem_euclid(360.0) - 180.0;
    let delta_lon = delta_lon.to_radians();
    let a = (delta_lat / 2.0).sin().powi(2)
        + lat_a.cos() * lat_b.cos() * (delta_lon / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.sqrt().atan2((1.0 - a).max(0.0).sqrt())
}

fn opensky_point(row: &Value) -> Option<Point> {
    let (lat, lon) = opensky_position(row)?;
    let icao = row[0].as_str().unwrap_or("").trim();
    let label = row[1]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(icao);
    let speed_ms = row[9].as_f64();
    Some(Point {
        lat,
        lon,
        label: sanitize(label),
        value: speed_ms.unwrap_or_default(),
        aircraft: Some(std::sync::Arc::new(Aircraft {
            icao: sanitize(icao),
            country: sanitize(row[2].as_str().unwrap_or("")),
            altitude_m: row[13].as_f64().or_else(|| row[7].as_f64()),
            heading: row[10].as_f64(),
            speed_ms,
            on_ground: row[8].as_bool(),
            squawk: sanitize(row[14].as_str().unwrap_or("").trim()),
            baro_rate_fpm: row[11].as_f64().map(|ms| ms * 196.8504),
            ..Aircraft::default()
        })),
        ..Point::default()
    })
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_fixture() {
        let snap = parse(r#"{"time":1700000000,"states":[["abc","TEST",null,null,null,-122.3,37.8,null,null,220.0],["def",null,null,null,null,null,null]]}"#).unwrap();
        assert_eq!(snap.points.len(), 1);
        assert_eq!(snap.points[0].lat, 37.8);
    }

    #[test]
    fn blank_callsign_and_missing_speed_keep_identity_and_units() {
        let snap=parse(r#"{"time":1,"states":[["42aa10","  ","France",null,null,2.3,48.8,9900,false,null,135,5.1,null,10075,"4520"]]}"#).unwrap();
        let p = &snap.points[0];
        let a = p.aircraft.as_ref().unwrap();
        assert_eq!(p.label, "42aa10");
        assert_eq!(a.speed_ms, None);
        assert_eq!(a.altitude_m, Some(10075.));
        assert_eq!(a.heading, Some(135.));
        assert_eq!(a.squawk, "4520");
        assert!((a.baro_rate_fpm.unwrap() - 5.1 * 196.8504).abs() < 0.001);
    }

    #[test]
    fn observer_priority_prefers_airborne_then_proximity() {
        let raw = r#"{"time":1,"states":[
            ["aaa","FAR AIR",null,null,null,0.0,0.0,null,false,200],
            ["bbb","NEAR GROUND",null,null,null,-104.0,39.7,null,true,220],
            ["ccc","NEAR AIR",null,null,null,-105.0,39.8,null,false,230]
        ]}"#;
        let snap = parse_with_observer(raw, Some((39.74, -104.99))).unwrap();
        assert_eq!(snap.points[0].label, "NEAR AIR");
        assert_eq!(snap.points[1].label, "FAR AIR");
        assert_eq!(snap.points[2].label, "NEAR GROUND");
    }

    #[test]
    fn adsb_fixture_converts_units_and_preserves_aircraft_details() {
        let raw = r#"{"now":1700000000000,"ac":[{
            "hex":"abc123","flight":"UAL123  ","r":"N123UA","t":"B738",
            "desc":"Boeing 737-824","ownOp":"United Airlines","squawk":"2411",
            "baro_rate":-768.0,"category":"A3","emergency":"none",
            "lat":39.8,"lon":-104.8,"alt_baro":33000,"gs":450.0,"track":270.5
        },{
            "hex":"ground","flight":"GND","lat":39.7,"lon":-104.9,"alt_baro":"ground","gs":2.0
        }]}"#;
        let (points, observed) = parse_adsb(raw).unwrap();
        assert_eq!(observed, 1700000000);
        assert_eq!(points.len(), 2);
        let first = &points[0];
        let aircraft = first.aircraft.as_ref().unwrap();
        assert_eq!(first.label, "UAL123");
        assert_eq!(aircraft.icao, "abc123");
        assert_eq!(aircraft.country, "N123UA B738");
        assert!((aircraft.altitude_m.unwrap() - 10058.4).abs() < 0.01);
        assert!((aircraft.speed_ms.unwrap() - 231.5).abs() < 0.1);
        assert_eq!(aircraft.heading, Some(270.5));
        assert_eq!(aircraft.on_ground, Some(false));
        assert_eq!(aircraft.registration, "N123UA");
        assert_eq!(aircraft.aircraft_type, "B738");
        assert_eq!(aircraft.description, "Boeing 737-824");
        assert_eq!(aircraft.operator, "United Airlines");
        assert_eq!(aircraft.squawk, "2411");
        assert_eq!(aircraft.baro_rate_fpm, Some(-768.0));
        assert_eq!(aircraft.category, "A3");
        assert_eq!(aircraft.emergency, "");
        assert_eq!(points[1].aircraft.as_ref().unwrap().on_ground, Some(true));
    }

    #[test]
    fn adsb_emergency_is_preserved_unless_none() {
        let raw = r#"{"now":1,"ac":[{"hex":"abc123","flight":"MEDEVAC1","lat":1.0,"lon":2.0,"emergency":"general"}]}"#;
        let (points, _) = parse_adsb(raw).unwrap();
        assert_eq!(points[0].aircraft.as_ref().unwrap().emergency, "general");
    }

    #[test]
    fn lookup_query_is_sanitized_and_classified() {
        assert_eq!(lookup_query(" n738cc ").unwrap(), "N738CC");
        assert_eq!(lookup_kind("ABC123"), LookupKind::Hex);
        assert_eq!(lookup_kind("1200"), LookupKind::Squawk);
        assert_eq!(lookup_kind("1290"), LookupKind::Aircraft);
        assert_eq!(lookup_kind("UAL123"), LookupKind::Aircraft);
        assert_eq!(lookup_kind("G-NEXA"), LookupKind::Aircraft);
        assert!(lookup_query("a").is_err());
        assert!(lookup_query("ABCDEF1234567").is_err());
    }

    #[test]
    fn adsb_merge_deduplicates_transponder_ids() {
        let raw = r#"{"now":1,"ac":[{"hex":"abc","flight":"ONE","lat":1.0,"lon":2.0}]}"#;
        let (first, _) = parse_adsb(raw).unwrap();
        let (second, _) = parse_adsb(raw).unwrap();
        let mut points = first;
        merge_points(&mut points, second);
        assert_eq!(points.len(), 1);
    }

    #[test]
    fn credential_change_invalidates_cached_token() {
        invalidate_token(Some(("old-client", "old-secret")));
        let lock = TOKEN.get_or_init(|| Mutex::new(None));
        *lock.lock().unwrap() = Some(Token {
            value: "cached".into(),
            expires: crate::model::now() + 600,
            identity: identity("old-client", "old-secret"),
        });
        let before = TOKEN_EPOCH.load(Ordering::Acquire);
        invalidate_token(Some(("new-client", "new-secret")));
        assert!(TOKEN_EPOCH.load(Ordering::Acquire) > before);
        assert!(lock.lock().unwrap().is_none());
    }

    #[test]
    fn adsb_tiles_cover_the_requested_radius_around_graz() {
        let graz = (47.07, 15.44);
        assert_eq!(adsb_tiles(graz, 250.0), vec![graz]);
        for radius in [400.0, 500.0, 750.0] {
            let tiles = adsb_tiles(graz, radius);
            for r_step in 0..=30 {
                let r = radius * f64::from(r_step) / 30.0;
                for b_step in 0..180 {
                    let p = destination(graz, std::f64::consts::TAU * f64::from(b_step) / 180.0, r);
                    let best = tiles
                        .iter()
                        .map(|&t| distance(t, p) / 1.852)
                        .fold(f64::INFINITY, f64::min);
                    assert!(
                        best <= ADSB_MAX_DIST_NM,
                        "{radius} nm: gap at {p:?} ({best:.0} nm)"
                    );
                }
            }
        }
        assert!(adsb_tiles(graz, 500.0).len() <= 9);
    }

    #[test]
    fn graz_bbox_is_one_credit_and_url_has_bounds() {
        let b = bbox_around((47.07, 15.44), 1.5).unwrap();
        assert!((b.lamin - 45.57).abs() < 1e-9 && (b.lamax - 48.57).abs() < 1e-9);
        let area = (b.lamax - b.lamin) * (b.lomax - b.lomin);
        assert!(area <= 25.0, "area {area}");
        let url = states_url(Some(b));
        assert!(url.starts_with("https://opensky-network.org/api/states/all?lamin=45.5700&lomin="));
        assert_eq!(
            states_url(None),
            "https://opensky-network.org/api/states/all"
        );
    }

    #[test]
    fn bbox_rejects_bad_sizes_and_clamps_poles() {
        assert!(bbox_around((47.0, 15.0), 0.0).is_none());
        assert!(bbox_around((47.0, 15.0), f64::NAN).is_none());
        let b = bbox_around((89.0, 179.0), 2.0).unwrap();
        assert_eq!(b.lamax, 90.0);
        assert_eq!(b.lomax, 180.0);
    }
}
