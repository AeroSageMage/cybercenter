use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::model::{
    Point, SeismicCoverage, SeismicEvent, SeismicKind, SeismicReport, Snapshot, sanitize,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

const USGS_WEEK_URL: &str =
    "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/4.5_week.geojson";
const USGS_DAY_URL: &str =
    "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/2.5_day.geojson";
const EONET_URL: &str =
    "https://eonet.gsfc.nasa.gov/api/v3/events?status=open&category=volcanoes&limit=40";
const HANS_URL: &str = "https://volcanoes.usgs.gov/hans-public/api/volcano/getElevatedVolcanoes";
const GDACS_URL: &str =
    "https://www.gdacs.org/gdacsapi/api/events/geteventlist/SEARCH?eventlist=VO";
const USGS_LIMIT: usize = 8 * 1024 * 1024;
const SUBMARINE_RADIUS_KM: f64 = 180.0;
const POINT_CAP: usize = 180;
const POINT_CATEGORY_RESERVE: usize = 24;
const PLATE_CELL_DEG: f64 = 12.0;
const PLATE_SHIFT_CAP: usize = 12;
const LATIN_FOLDS: &[(&str, char)] = &[
    ("āăąáàâãäå", 'a'),
    ("çćč", 'c'),
    ("ēĕėęěéèêë", 'e'),
    ("īĭįıíìîï", 'i'),
    ("ñńň", 'n'),
    ("ōŏőóòôõöø", 'o'),
    ("ūŭůűųúùûü", 'u'),
    ("ýÿ", 'y'),
];

const LIVE_SUBMARINE_ALIASES: &[&str] = &[
    "pelorus reef",
    "home reef",
    "hunga",
    "kavachi",
    "fukutoku",
    "bogoslof",
    "havre",
    "monowai",
    "west mata",
    "nishinoshima",
    "ahyi",
    "metis shoal",
];

struct SubmarineSite {
    id: &'static str,
    name: &'static str,
    aliases: &'static [&'static str],
    region: &'static str,
    lat: f64,
    lon: f64,
    depth_km: f64,
    detail: &'static str,
}

const SUBMARINE_SITES: &[SubmarineSite] = &[
    SubmarineSite {
        id: "axial-seamount",
        name: "Axial Seamount",
        aliases: &["axial seamount"],
        region: "Juan de Fuca Ridge, northeast Pacific",
        lat: 45.95,
        lon: -130.0,
        depth_km: 1.4,
        detail: "eruption-caldera and hydrothermal vent field",
    },
    SubmarineSite {
        id: "kamaehuakanaloa",
        name: "Kamaʻehuakanaloa (Loihi)",
        aliases: &["kamaehuakanaloa", "loihi"],
        region: "Hawaiian hotspot, Pacific",
        lat: 18.92,
        lon: -155.27,
        depth_km: 0.98,
        detail: "active Hawaiian seamount and hydrothermal vents",
    },
    SubmarineSite {
        id: "kick-em-jenny",
        name: "Kick 'em Jenny",
        aliases: &["kick 'em jenny", "kick em jenny"],
        region: "Lesser Antilles arc, Caribbean",
        lat: 12.3,
        lon: -61.64,
        depth_km: 0.18,
        detail: "active Lesser Antilles submarine volcano",
    },
    SubmarineSite {
        id: "marsili",
        name: "Marsili",
        aliases: &["marsili"],
        region: "Tyrrhenian Sea, Italy",
        lat: 39.25,
        lon: 14.4,
        depth_km: 0.45,
        detail: "Tyrrhenian back-arc seamount volcano",
    },
    SubmarineSite {
        id: "kolumbo",
        name: "Kolumbo",
        aliases: &["kolumbo", "colombo"],
        region: "Hellenic arc, Aegean Sea",
        lat: 36.52,
        lon: 25.49,
        depth_km: 0.5,
        detail: "submarine crater and hydrothermal system",
    },
    SubmarineSite {
        id: "brothers",
        name: "Brothers Volcano",
        aliases: &["brothers volcano", "brothers"],
        region: "Kermadec arc, southwest Pacific",
        lat: -34.87,
        lon: 179.08,
        depth_km: 1.2,
        detail: "Kermadec arc caldera and hydrothermal vents",
    },
    SubmarineSite {
        id: "macdonald",
        name: "Macdonald Seamount",
        aliases: &["macdonald seamount", "macdonald"],
        region: "Austral hotspot, south Pacific",
        lat: -28.98,
        lon: -140.25,
        depth_km: 0.1,
        detail: "active Austral hotspot seamount",
    },
    SubmarineSite {
        id: "brimstone-pit",
        name: "Brimstone Pit (NW Rota-1)",
        aliases: &["brimstone pit", "nw rota"],
        region: "Mariana arc, western Pacific",
        lat: 14.6,
        lon: 144.78,
        depth_km: 0.52,
        detail: "Mariana arc hydrothermal vent field",
    },
    SubmarineSite {
        id: "rumble-iii",
        name: "Rumble III",
        aliases: &["rumble iii"],
        region: "Kermadec arc, New Zealand",
        lat: -35.75,
        lon: 178.48,
        depth_km: 0.2,
        detail: "Kermadec arc submarine volcano",
    },
];

struct HansAlert {
    name: String,
    alert_level: String,
    color_code: String,
    observatory: String,
    lat: Option<f64>,
    lon: Option<f64>,
}

#[derive(Default)]
struct PlateBin {
    key: String,
    pair: String,
    class: String,
    slip_mm_yr: f64,
    count: usize,
    energy: f64,
    max_mag: f64,
    lat_sum: f64,
    lon_sum: f64,
    depth_sum: f64,
    latest: u64,
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    let week = get(agent, USGS_WEEK_URL, USGS_LIMIT).and_then(|(raw, _, _)| parse_usgs(&raw));
    let day = get(agent, USGS_DAY_URL, USGS_LIMIT).and_then(|(raw, _, _)| parse_usgs(&raw));
    let eonet = get(agent, EONET_URL, 1024 * 1024).and_then(|(raw, _, _)| parse_eonet(&raw));
    let hans = get(agent, HANS_URL, 512 * 1024).and_then(|(raw, _, _)| parse_hans(&raw));
    let gdacs = get(agent, GDACS_URL, 1024 * 1024).and_then(|(raw, _, _)| parse_gdacs(&raw));
    assemble_seismology(week, day, eonet, hans, gdacs)
}

fn assemble_seismology(
    week: Result<Vec<SeismicEvent>, FeedError>,
    day: Result<Vec<SeismicEvent>, FeedError>,
    eonet: Result<Vec<SeismicEvent>, FeedError>,
    hans: Result<Vec<HansAlert>, FeedError>,
    gdacs: Result<Vec<SeismicEvent>, FeedError>,
) -> Result<Acquired, FeedError> {
    let coverage = SeismicCoverage {
        quake_week: week.is_ok(),
        quake_day: day.is_ok(),
        eonet: eonet.is_ok(),
        hans: hans.is_ok(),
        gdacs: gdacs.is_ok(),
    };
    let successes = [
        coverage.quake_week,
        coverage.quake_day,
        coverage.eonet,
        coverage.hans,
        coverage.gdacs,
    ]
    .into_iter()
    .filter(|&ok| ok)
    .count();
    if successes == 0 {
        return Err(FeedError::new("all seismology upstream feeds failed"));
    }
    let quakes = merge_quakes(week.ok().unwrap_or_default(), day.ok().unwrap_or_default());
    let volcanoes = merge_volcanoes(
        eonet.ok().unwrap_or_default(),
        hans.ok().unwrap_or_default(),
        gdacs.ok().unwrap_or_default(),
    );
    let (live_submarine, subaerial) = split_submarine(volcanoes);
    let submarine = assemble_submarine(live_submarine, &quakes);
    let plate_shifts = derive_plate_shifts(&quakes);
    let mut report = build_report(quakes, subaerial, submarine, plate_shifts);
    report.coverage = Some(coverage);
    let observed = report
        .events
        .iter()
        .map(|event| event.observed)
        .max()
        .unwrap_or(0);
    let label = source_label(
        coverage.quake_week || coverage.quake_day,
        coverage.eonet,
        coverage.hans,
        coverage.gdacs,
    );
    let mut snap = snapshot("seismology", &label, observed);
    add_summary_lines(&mut snap, &report);
    add_points(&mut snap, &report);
    snap.seismic = Some(Arc::new(report));
    Ok(acquired(snap))
}

fn source_label(usgs: bool, eonet: bool, hans: bool, gdacs: bool) -> String {
    let mut parts = Vec::new();
    if usgs {
        parts.push("USGS earthquakes");
    }
    if eonet {
        parts.push("NASA EONET");
    }
    if hans {
        parts.push("USGS HANS");
    }
    if gdacs {
        parts.push("GDACS");
    }
    parts.push("PB2002");
    parts.join(" / ")
}

fn parse_usgs(raw: &str) -> Result<Vec<SeismicEvent>, FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let rows = json["features"]
        .as_array()
        .ok_or_else(|| FeedError::new("USGS GeoJSON features missing"))?;
    let events: Vec<_> = rows.iter().filter_map(parse_usgs_feature).collect();
    if events.is_empty() && !rows.is_empty() {
        return Err(FeedError::new(
            "USGS GeoJSON earthquake rows were malformed",
        ));
    }
    Ok(events)
}

fn parse_usgs_feature(row: &Value) -> Option<SeismicEvent> {
    let coords = row["geometry"]["coordinates"].as_array()?;
    let lon = value_f64(coords.first()?)?;
    let lat = value_f64(coords.get(1)?)?;
    let depth_km = coords.get(2).and_then(value_f64).unwrap_or(0.0);
    let props = &row["properties"];
    let observed = props["time"].as_u64().unwrap_or(0) / 1000;
    let place = sanitize(first_str(props, &["place", "title"]).unwrap_or("Unlocated earthquake"));
    let id = row["id"]
        .as_str()
        .map(sanitize)
        .unwrap_or_else(|| format!("usgs-{observed}-{lat:.4}-{lon:.4}"));
    let (plate, slip_mm_yr) = crate::seismology::plates::nearest_boundary(lat, lon, 7.0)
        .map(|(tag, velocity, _)| (tag, velocity))
        .unwrap_or_default();
    Some(SeismicEvent {
        id,
        kind: SeismicKind::Earthquake,
        region: region_from_place(&place),
        name: place,
        lat,
        lon,
        magnitude: first_f64(props, &["mag"]).unwrap_or(0.0),
        depth_km,
        plate,
        slip_mm_yr,
        alert: first_str(props, &["alert"])
            .map_or_else(String::new, |s| sanitize(s).to_uppercase()),
        tsunami: props["tsunami"].as_i64().unwrap_or(0) != 0,
        detail: usgs_detail(props),
        observed,
        source: "USGS".into(),
    })
}

fn usgs_detail(props: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(kind) = first_str(props, &["magType", "mag_type"]) {
        parts.push(format!("magType {kind}"));
    }
    if let Some(mmi) = first_f64(props, &["mmi"]) {
        parts.push(format!("MMI {mmi:.1}"));
    }
    if let Some(sig) = first_f64(props, &["sig"]) {
        parts.push(format!("sig {sig:.0}"));
    }
    parts.join(" / ")
}

fn merge_quakes(week: Vec<SeismicEvent>, day: Vec<SeismicEvent>) -> Vec<SeismicEvent> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for quake in week.into_iter().chain(day) {
        if seen.insert(quake.id.clone()) {
            out.push(quake);
        }
    }
    out.sort_by(|a, b| {
        b.magnitude
            .total_cmp(&a.magnitude)
            .then_with(|| b.observed.cmp(&a.observed))
    });
    out
}

fn parse_eonet(raw: &str) -> Result<Vec<SeismicEvent>, FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let rows = json["events"]
        .as_array()
        .ok_or_else(|| FeedError::new("EONET events missing"))?;
    Ok(rows.iter().filter_map(parse_eonet_event).collect())
}

fn parse_eonet_event(row: &Value) -> Option<SeismicEvent> {
    let title = sanitize(first_str(row, &["title", "name"])?);
    let geometries = row["geometry"].as_array()?;
    let geometry = latest_geometry(geometries)?;
    let coords = geometry["coordinates"].as_array()?;
    let lon = value_f64(coords.first()?)?;
    let lat = value_f64(coords.get(1)?)?;
    let observed = timestamp(&geometry["date"]);
    let kind = volcano_kind(&title);
    let upstream_id = first_str(row, &["id"])
        .map(str::to_string)
        .unwrap_or_else(|| volcano_key(&title));
    Some(SeismicEvent {
        id: format!("eonet-{upstream_id}"),
        kind,
        name: title.clone(),
        region: region_after_comma(&title),
        lat,
        lon,
        magnitude: 0.0,
        depth_km: 0.0,
        plate: String::new(),
        slip_mm_yr: 0.0,
        alert: String::new(),
        tsunami: false,
        detail: format!(
            "open EONET event; latest geometry {}",
            geometry["date"].as_str().unwrap_or("undated")
        ),
        observed,
        source: "NASA EONET".into(),
    })
}

fn latest_geometry(rows: &[Value]) -> Option<&Value> {
    rows.iter()
        .filter(|row| row["type"].as_str().is_none_or(|kind| kind == "Point"))
        .max_by_key(|row| timestamp(&row["date"]))
}

fn parse_hans(raw: &str) -> Result<Vec<HansAlert>, FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let rows = rows_from(&json, &["volcanoes", "data", "results"])
        .ok_or_else(|| FeedError::new("HANS volcano rows missing"))?;
    Ok(rows.iter().filter_map(parse_hans_row).collect())
}

fn parse_hans_row(row: &Value) -> Option<HansAlert> {
    let name = first_str(
        row,
        &["volcano_name", "volcanoName", "volcano", "name", "title"],
    )?;
    Some(HansAlert {
        name: sanitize(name),
        alert_level: first_str(row, &["alert_level", "alertLevel", "alert"])
            .map_or_else(String::new, |s| sanitize(s).to_uppercase()),
        color_code: first_str(row, &["color_code", "colorCode", "color"])
            .map_or_else(String::new, |s| sanitize(s).to_uppercase()),
        observatory: first_str(row, &["obs_abbrev", "observatory", "obs"])
            .map_or_else(String::new, sanitize),
        lat: first_f64(row, &["lat", "latitude"]),
        lon: first_f64(row, &["lon", "lng", "longitude"]),
    })
}

fn parse_gdacs(raw: &str) -> Result<Vec<SeismicEvent>, FeedError> {
    let json: Value = serde_json::from_str(raw).map_err(|e| FeedError::new(e.to_string()))?;
    let rows = rows_from(&json, &["features", "events", "results"])
        .ok_or_else(|| FeedError::new("GDACS volcano rows missing"))?;
    Ok(rows.iter().filter_map(parse_gdacs_feature).collect())
}

fn parse_gdacs_feature(row: &Value) -> Option<SeismicEvent> {
    let props = if row["properties"].is_object() {
        &row["properties"]
    } else {
        row
    };
    let coords = row["geometry"]["coordinates"].as_array()?;
    let lon = value_f64(coords.first()?)?;
    let lat = value_f64(coords.get(1)?)?;
    let name = sanitize(first_str(
        props,
        &["eventname", "name", "title", "volcano"],
    )?);
    let country =
        first_str(props, &["country", "countryname", "iso3"]).map_or_else(String::new, sanitize);
    let alert = first_str(props, &["alertlevel", "alert", "severitylevel"])
        .map_or_else(String::new, |s| sanitize(s).to_uppercase());
    let observed = first_time(props, &["fromdate", "dateadded", "date", "updated"]);
    let id = first_f64(props, &["eventid", "episodeid"]).map_or_else(
        || format!("gdacs-vo-{}", volcano_key(&name)),
        |n| format!("gdacs-vo-{n:.0}"),
    );
    Some(SeismicEvent {
        id,
        kind: volcano_kind(&name),
        name: name.clone(),
        region: country.clone(),
        lat,
        lon,
        magnitude: 0.0,
        depth_km: 0.0,
        plate: String::new(),
        slip_mm_yr: 0.0,
        alert,
        tsunami: false,
        detail: gdacs_detail(props, &country),
        observed,
        source: "GDACS".into(),
    })
}

fn gdacs_detail(props: &Value, country: &str) -> String {
    let severity = first_f64(props, &["severity", "severity_value"])
        .or_else(|| value_f64(&props["severitydata"]["severity"]))
        .map(|n| format!("severity {n:.1}"))
        .unwrap_or_else(|| "severity n/a".into());
    if country.is_empty() {
        severity
    } else {
        format!("{country}; {severity}")
    }
}

fn merge_volcanoes(
    eonet: Vec<SeismicEvent>,
    hans: Vec<HansAlert>,
    gdacs: Vec<SeismicEvent>,
) -> Vec<SeismicEvent> {
    let mut by_name = BTreeMap::new();
    for event in eonet.into_iter().chain(gdacs) {
        upsert_volcano(&mut by_name, event);
    }
    for alert in &hans {
        apply_hans(&mut by_name, alert);
    }
    by_name.into_values().collect()
}

fn upsert_volcano(map: &mut BTreeMap<String, SeismicEvent>, event: SeismicEvent) {
    let key = volcano_key(&event.name);
    if let Some(existing) = map.get_mut(&key) {
        merge_volcano_event(existing, &event);
    } else {
        map.insert(key, event);
    }
}

fn merge_volcano_event(existing: &mut SeismicEvent, incoming: &SeismicEvent) {
    if incoming.kind == SeismicKind::SubmarineVolcano {
        existing.kind = SeismicKind::SubmarineVolcano;
    }
    if existing.region.is_empty() {
        existing.region = incoming.region.clone();
    }
    if existing.alert.is_empty() {
        existing.alert = incoming.alert.clone();
    }
    if existing.observed < incoming.observed {
        existing.observed = incoming.observed;
    }
    if existing.depth_km == 0.0 {
        existing.depth_km = incoming.depth_km;
    }
    append_detail(existing, &incoming.detail);
    append_source(existing, &incoming.source);
}

fn apply_hans(map: &mut BTreeMap<String, SeismicEvent>, alert: &HansAlert) {
    let key = volcano_key(&alert.name);
    if let Some(event) = map.get_mut(&key) {
        enrich_hans(event, alert);
        return;
    }
    if let (Some(lat), Some(lon)) = (alert.lat, alert.lon) {
        map.insert(key, hans_event(alert, lat, lon));
    }
}

fn enrich_hans(event: &mut SeismicEvent, alert: &HansAlert) {
    let label = hans_alert_label(alert);
    if !label.is_empty() {
        event.alert = label.clone();
    }
    let obs = if alert.observatory.is_empty() {
        "HANS".into()
    } else {
        alert.observatory.clone()
    };
    append_detail(event, &format!("{obs} elevated volcano notice {label}"));
    append_source(event, "USGS HANS");
}

fn hans_event(alert: &HansAlert, lat: f64, lon: f64) -> SeismicEvent {
    SeismicEvent {
        id: format!("hans-{}", volcano_key(&alert.name)),
        kind: volcano_kind(&alert.name),
        name: alert.name.clone(),
        region: alert.observatory.clone(),
        lat,
        lon,
        magnitude: 0.0,
        depth_km: 0.0,
        plate: String::new(),
        slip_mm_yr: 0.0,
        alert: hans_alert_label(alert),
        tsunami: false,
        detail: "USGS HANS elevated volcano".into(),
        observed: crate::model::now(),
        source: "USGS HANS".into(),
    }
}

fn hans_alert_label(alert: &HansAlert) -> String {
    match (alert.alert_level.is_empty(), alert.color_code.is_empty()) {
        (true, true) => String::new(),
        (true, false) => alert.color_code.clone(),
        (false, true) => alert.alert_level.clone(),
        (false, false) => format!("{}/{}", alert.alert_level, alert.color_code),
    }
}

fn split_submarine(events: Vec<SeismicEvent>) -> (Vec<SeismicEvent>, Vec<SeismicEvent>) {
    events
        .into_iter()
        .partition(|event| event.kind == SeismicKind::SubmarineVolcano)
}

fn assemble_submarine(live: Vec<SeismicEvent>, quakes: &[SeismicEvent]) -> Vec<SeismicEvent> {
    let mut by_key = BTreeMap::new();
    for site in SUBMARINE_SITES {
        upsert_submarine(&mut by_key, curated_submarine_event(site, quakes));
    }
    for mut event in live {
        enrich_submarine(&mut event, quakes);
        upsert_submarine(&mut by_key, event);
    }
    let mut events: Vec<_> = by_key.into_values().collect();
    events.sort_by(|a, b| {
        tremor_rank(&b.alert)
            .cmp(&tremor_rank(&a.alert))
            .then_with(|| b.magnitude.total_cmp(&a.magnitude))
    });
    events
}

fn curated_submarine_event(site: &SubmarineSite, quakes: &[SeismicEvent]) -> SeismicEvent {
    let (count, max_mag, latest) = tremor_stats(site.lat, site.lon, quakes);
    let (plate, slip_mm_yr) = crate::seismology::plates::nearest_boundary(site.lat, site.lon, 7.0)
        .map(|(tag, velocity, _)| (tag, velocity))
        .unwrap_or_default();
    SeismicEvent {
        id: format!("submarine-{}", site.id),
        kind: SeismicKind::SubmarineVolcano,
        name: site.name.into(),
        region: site.region.into(),
        lat: site.lat,
        lon: site.lon,
        magnitude: max_mag,
        depth_km: site.depth_km,
        plate,
        slip_mm_yr,
        alert: tremor_alert(count, max_mag).into(),
        tsunami: false,
        detail: tremor_detail(site.detail, count, max_mag),
        observed: latest,
        source: "curated submarine catalog / USGS".into(),
    }
}

fn enrich_submarine(event: &mut SeismicEvent, quakes: &[SeismicEvent]) {
    let (count, max_mag, latest) = tremor_stats(event.lat, event.lon, quakes);
    let (plate, slip_mm_yr) =
        crate::seismology::plates::nearest_boundary(event.lat, event.lon, 7.0)
            .map(|(tag, velocity, _)| (tag, velocity))
            .unwrap_or_default();
    event.alert = tremor_alert(count, max_mag).into();
    event.magnitude = event.magnitude.max(max_mag);
    event.observed = event.observed.max(latest);
    if event.plate.is_empty() {
        event.plate = plate;
        event.slip_mm_yr = slip_mm_yr;
    }
    append_detail(
        event,
        &tremor_detail("live eruption signal", count, max_mag),
    );
    append_source(event, "USGS");
}

fn upsert_submarine(map: &mut BTreeMap<String, SeismicEvent>, event: SeismicEvent) {
    let key = submarine_key(&event.name);
    if let Some(existing) = map.get_mut(&key) {
        merge_submarine_event(existing, &event);
    } else {
        map.insert(key, event);
    }
}

fn merge_submarine_event(existing: &mut SeismicEvent, incoming: &SeismicEvent) {
    merge_volcano_event(existing, incoming);
    existing.magnitude = existing.magnitude.max(incoming.magnitude);
    if tremor_rank(&incoming.alert) > tremor_rank(&existing.alert) {
        existing.alert = incoming.alert.clone();
    }
}

fn tremor_stats(lat: f64, lon: f64, quakes: &[SeismicEvent]) -> (usize, f64, u64) {
    let mut count = 0;
    let mut max_mag = 0.0_f64;
    let mut latest = 0;
    for quake in quakes {
        if distance_km(lat, lon, quake.lat, quake.lon) <= SUBMARINE_RADIUS_KM {
            count += 1;
            max_mag = max_mag.max(quake.magnitude);
            latest = latest.max(quake.observed);
        }
    }
    (count, max_mag, latest)
}

fn tremor_alert(count: usize, max_mag: f64) -> &'static str {
    if count >= 4 || max_mag >= 5.0 {
        "SWARM"
    } else if count > 0 {
        "ACTIVE"
    } else {
        "VENTING"
    }
}

fn tremor_detail(base: &str, count: usize, max_mag: f64) -> String {
    if count == 0 {
        format!("{base}; no USGS tremors within {SUBMARINE_RADIUS_KM:.0} km")
    } else {
        format!(
            "{base}; {count} USGS tremors within {SUBMARINE_RADIUS_KM:.0} km (max M{max_mag:.1})"
        )
    }
}

fn derive_plate_shifts(quakes: &[SeismicEvent]) -> Vec<SeismicEvent> {
    let mut bins = BTreeMap::new();
    for quake in quakes {
        if quake.plate.is_empty() {
            continue;
        }
        let key = plate_bin_key(quake);
        let bin = bins
            .entry(key.clone())
            .or_insert_with(|| empty_plate_bin(quake, key));
        accumulate_plate_bin(bin, quake);
    }
    let mut bins: Vec<PlateBin> = bins.into_values().filter(plate_bin_significant).collect();
    bins.sort_by(|a, b| plate_bin_score(b).total_cmp(&plate_bin_score(a)));
    bins.into_iter()
        .take(PLATE_SHIFT_CAP)
        .map(plate_shift_event)
        .collect()
}

fn plate_bin_key(quake: &SeismicEvent) -> String {
    let (pair, _) = split_plate_tag(&quake.plate);
    format!(
        "{}|{}|{}",
        pair,
        (quake.lat / PLATE_CELL_DEG).floor() as i32,
        (quake.lon / PLATE_CELL_DEG).floor() as i32
    )
}

fn empty_plate_bin(quake: &SeismicEvent, key: String) -> PlateBin {
    let (pair, class) = split_plate_tag(&quake.plate);
    PlateBin {
        key,
        pair,
        class,
        slip_mm_yr: quake.slip_mm_yr,
        ..PlateBin::default()
    }
}

fn accumulate_plate_bin(bin: &mut PlateBin, quake: &SeismicEvent) {
    bin.count += 1;
    bin.energy += 10_f64.powf((quake.magnitude - 4.5).max(0.0) * 1.5);
    bin.max_mag = bin.max_mag.max(quake.magnitude);
    bin.lat_sum += quake.lat;
    bin.lon_sum += quake.lon;
    bin.depth_sum += quake.depth_km;
    bin.latest = bin.latest.max(quake.observed);
    if bin.slip_mm_yr == 0.0 {
        bin.slip_mm_yr = quake.slip_mm_yr;
    }
}

fn plate_bin_significant(bin: &PlateBin) -> bool {
    bin.count >= 2 || bin.max_mag >= 5.5
}

fn plate_bin_score(bin: &PlateBin) -> f64 {
    bin.energy + bin.max_mag.powi(3) + bin.count as f64
}

fn plate_shift_event(bin: PlateBin) -> SeismicEvent {
    let count = bin.count.max(1) as f64;
    let strain = strain_index(&bin);
    let class = boundary_label(&bin.class);
    SeismicEvent {
        id: format!("plate-shift-{}", bin.key.replace('|', "-")),
        kind: SeismicKind::PlateShift,
        name: format!("{} strain hotspot", bin.pair),
        region: class.into(),
        lat: bin.lat_sum / count,
        lon: bin.lon_sum / count,
        magnitude: bin.max_mag,
        depth_km: bin.depth_sum / count,
        plate: format!("{} {}", bin.pair, bin.class),
        slip_mm_yr: bin.slip_mm_yr,
        alert: plate_shift_alert(strain).into(),
        tsunami: false,
        detail: format!(
            "{} quakes in {PLATE_CELL_DEG:.0}° cell; slip {:.0} mm/yr; relative strain {:.1}",
            bin.count, bin.slip_mm_yr, strain
        ),
        observed: bin.latest,
        source: "USGS + PB2002".into(),
    }
}

fn strain_index(bin: &PlateBin) -> f64 {
    bin.energy.max(1.0).log10() + bin.slip_mm_yr / 25.0 + bin.count as f64 / 10.0
}

fn plate_shift_alert(strain: f64) -> &'static str {
    if strain >= 7.0 {
        "SEVERE"
    } else if strain >= 4.5 {
        "ELEVATED"
    } else {
        "STRAIN"
    }
}

fn build_report(
    quakes: Vec<SeismicEvent>,
    volcanoes: Vec<SeismicEvent>,
    submarine: Vec<SeismicEvent>,
    plate_shifts: Vec<SeismicEvent>,
) -> SeismicReport {
    let quake_count = quakes.len();
    let volcano_count = volcanoes.len();
    let submarine_count = submarine.len();
    let plate_shift_count = plate_shifts.len();
    let max_magnitude = quakes
        .iter()
        .map(|quake| quake.magnitude)
        .fold(0.0, f64::max);
    let tsunami_alerts = quakes.iter().filter(|quake| quake.tsunami).count();
    let events = quakes
        .into_iter()
        .chain(volcanoes)
        .chain(submarine)
        .chain(plate_shifts)
        .collect();
    SeismicReport {
        coverage: None,
        events,
        quake_count,
        volcano_count,
        submarine_count,
        plate_shift_count,
        max_magnitude,
        tsunami_alerts,
    }
}

fn add_summary_lines(snap: &mut Snapshot, report: &SeismicReport) {
    snap.lines.push(format!(
        "QUAKES {:>4}  MAX M{:.1}  TSUNAMI {}",
        report.quake_count, report.max_magnitude, report.tsunami_alerts
    ));
    snap.lines.push(format!(
        "VOLCANOES {:>3}  SUBSEA {:>3}  PLATE SHIFTS {:>3}",
        report.volcano_count, report.submarine_count, report.plate_shift_count
    ));
    for event in report.events.iter().take(7) {
        snap.lines.push(event_line(event));
    }
}

fn event_line(event: &SeismicEvent) -> String {
    match event.kind {
        SeismicKind::Earthquake => format!(
            "M{:.1} {:>5.1} KM  {}",
            event.magnitude, event.depth_km, event.name
        ),
        SeismicKind::Volcano => format!("VOLCANO {}  {}", alert_or(event, "UNREST"), event.name),
        SeismicKind::SubmarineVolcano => format!(
            "SUBSEA {} {}  {}",
            alert_or(event, "VENTING"),
            event.name,
            event.region
        ),
        SeismicKind::PlateShift => format!(
            "PLATE {} M{:.1}  {} MM/YR",
            event.plate, event.magnitude, event.slip_mm_yr
        ),
    }
}

fn add_points(snap: &mut Snapshot, report: &SeismicReport) {
    let mut points = Vec::new();
    for kind in [
        SeismicKind::Volcano,
        SeismicKind::SubmarineVolcano,
        SeismicKind::PlateShift,
    ] {
        let reserved = POINT_CATEGORY_RESERVE.min(POINT_CAP.saturating_sub(points.len()));
        points.extend(
            report
                .events
                .iter()
                .filter(|event| event.kind == kind && valid_point(event))
                .take(reserved)
                .map(point_for_event),
        );
    }
    points.extend(
        report
            .events
            .iter()
            .filter(|event| event.kind == SeismicKind::Earthquake && valid_point(event))
            .take(POINT_CAP.saturating_sub(points.len()))
            .map(point_for_event),
    );
    snap.points.extend(points);
}

fn valid_point(event: &SeismicEvent) -> bool {
    event.lat.is_finite()
        && event.lon.is_finite()
        && event.lat.abs() <= 90.0
        && event.lon.abs() <= 180.0
}

fn point_for_event(event: &SeismicEvent) -> Point {
    Point {
        lat: event.lat,
        lon: event.lon,
        label: sanitize(&format!("{} {}", kind_tag(event.kind), event.name).to_uppercase()),
        value: point_value(event),
        ..Point::default()
    }
}

fn point_value(event: &SeismicEvent) -> f64 {
    let alert = alert_value(&event.alert);
    if event.magnitude > 0.0 {
        event.magnitude.max(alert)
    } else {
        alert
    }
}

fn alert_value(alert: &str) -> f64 {
    let upper = alert.to_uppercase();
    if contains_any(&upper, &["RED", "SWARM", "SEVERE"]) {
        8.0
    } else if contains_any(&upper, &["ORANGE", "WATCH", "ELEVATED"]) {
        6.5
    } else if contains_any(&upper, &["YELLOW", "ADVISORY", "ACTIVE", "STRAIN"]) {
        5.0
    } else if upper.contains("VENTING") {
        3.5
    } else {
        4.0
    }
}

fn kind_tag(kind: SeismicKind) -> &'static str {
    match kind {
        SeismicKind::Earthquake => "QUAKE",
        SeismicKind::Volcano => "VOLCANO",
        SeismicKind::SubmarineVolcano => "SUBSEA VOLCANO",
        SeismicKind::PlateShift => "PLATE SHIFT",
    }
}

fn volcano_kind(name: &str) -> SeismicKind {
    if is_submarine_name(name) {
        SeismicKind::SubmarineVolcano
    } else {
        SeismicKind::Volcano
    }
}

fn is_submarine_name(name: &str) -> bool {
    let key = compact_key(name);
    has_alias(&key, LIVE_SUBMARINE_ALIASES)
        || SUBMARINE_SITES
            .iter()
            .any(|site| has_alias(&key, site.aliases))
}

fn submarine_key(name: &str) -> String {
    let key = compact_key(name);
    for site in SUBMARINE_SITES {
        if has_alias(&key, site.aliases) {
            return site.id.into();
        }
    }
    format!("live-{}", volcano_key(name))
}

fn has_alias(name_key: &str, aliases: &[&str]) -> bool {
    aliases.iter().any(|alias| {
        let alias_key = compact_key(alias);
        !alias_key.is_empty() && name_key.contains(alias_key.as_str())
    })
}

fn volcano_key(name: &str) -> String {
    let head = name
        .split(is_key_split_char)
        .next()
        .unwrap_or(name)
        .to_lowercase();
    let words: Vec<_> = head
        .split_whitespace()
        .filter(|word| !is_volcano_noise_word(word))
        .collect();
    let key = compact_key(&words.join(" "));
    if key.is_empty() {
        compact_key(&head)
    } else {
        key
    }
}

fn is_key_split_char(c: char) -> bool {
    matches!(c, ',' | ';' | '(')
}

fn is_volcano_noise_word(word: &str) -> bool {
    matches!(
        word,
        "volcano" | "volcanic" | "eruption" | "activity" | "the" | "mount" | "mt"
    )
}

fn compact_key(text: &str) -> String {
    text.chars().filter_map(fold_latin).collect()
}

fn fold_latin(c: char) -> Option<char> {
    let lower = c.to_lowercase().next()?;
    if lower.is_ascii_alphanumeric() {
        return Some(lower);
    }
    LATIN_FOLDS
        .iter()
        .find(|entry| entry.0.contains(lower))
        .map(|entry| entry.1)
}

fn split_plate_tag(tag: &str) -> (String, String) {
    let (pair, class) = tag.rsplit_once(' ').unwrap_or((tag, ""));
    (normalize_pair(pair), class.into())
}

fn normalize_pair(pair: &str) -> String {
    let cleaned = pair.replace(['/', '\\'], "-");
    let mut parts: Vec<_> = cleaned.split('-').filter(|part| !part.is_empty()).collect();
    parts.sort_unstable();
    parts.join("-")
}

fn boundary_label(code: &str) -> &'static str {
    match code {
        "SUB" => "subduction trench",
        "DIV" => "spreading ridge",
        "TRF" => "transform fault",
        _ => "plate boundary",
    }
}

fn distance_km(a_lat: f64, a_lon: f64, b_lat: f64, b_lon: f64) -> f64 {
    let dlat = (b_lat - a_lat).to_radians();
    let dlon = (b_lon - a_lon).to_radians();
    let lat1 = a_lat.to_radians();
    let lat2 = b_lat.to_radians();
    let h = ((dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2))
        .clamp(0.0, 1.0);
    6371.0 * 2.0 * h.sqrt().asin()
}

fn tremor_rank(alert: &str) -> u8 {
    match alert {
        "SWARM" => 3,
        "ACTIVE" => 2,
        "VENTING" => 1,
        _ => 0,
    }
}

fn alert_or<'a>(event: &'a SeismicEvent, fallback: &'static str) -> &'a str {
    if event.alert.is_empty() {
        fallback
    } else {
        &event.alert
    }
}

fn region_from_place(place: &str) -> String {
    place
        .rsplit(" of ")
        .next()
        .unwrap_or(place)
        .rsplit(',')
        .next()
        .unwrap_or(place)
        .trim()
        .into()
}

fn region_after_comma(title: &str) -> String {
    title
        .rsplit_once(',')
        .map(|(_, region)| sanitize(region.trim()))
        .unwrap_or_default()
}

fn rows_from<'a>(json: &'a Value, keys: &[&str]) -> Option<&'a [Value]> {
    if let Some(rows) = json.as_array() {
        return Some(rows.as_slice());
    }
    keys.iter()
        .find_map(|key| json[*key].as_array())
        .map(Vec::as_slice)
}

fn first_str<'a>(row: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| row[*key].as_str().filter(|s| !s.is_empty()))
}

fn first_f64(row: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| value_f64(&row[*key]))
}

fn value_f64(value: &Value) -> Option<f64> {
    if let Some(number) = value.as_f64() {
        return number.is_finite().then_some(number);
    }
    let number: f64 = value.as_str()?.parse().ok()?;
    number.is_finite().then_some(number)
}

fn first_time(row: &Value, keys: &[&str]) -> u64 {
    keys.iter()
        .find_map(|key| row[*key].as_str())
        .map(|tag| timestamp(&Value::String(tag.into())))
        .unwrap_or(0)
}

fn timestamp(value: &Value) -> u64 {
    let tag = value.as_str().unwrap_or("");
    sgp4::chrono::DateTime::parse_from_rfc3339(tag)
        .map(|time| time.timestamp())
        .or_else(|_| {
            sgp4::chrono::NaiveDateTime::parse_from_str(tag, "%Y-%m-%dT%H:%M:%S%.f")
                .map(|time| time.and_utc().timestamp())
        })
        .unwrap_or(0)
        .max(0) as u64
}

fn append_detail(event: &mut SeismicEvent, detail: &str) {
    if detail.is_empty() || event.detail.contains(detail) {
        return;
    }
    if !event.detail.is_empty() {
        event.detail.push_str("; ");
    }
    event.detail.push_str(detail);
}

fn append_source(event: &mut SeismicEvent, source: &str) {
    if source.is_empty() || event.source.contains(source) {
        return;
    }
    if !event.source.is_empty() {
        event.source.push_str(" / ");
    }
    event.source.push_str(source);
}

fn contains_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| text.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usgs_fixture() -> &'static str {
        r#"{
            "type":"FeatureCollection",
            "features":[{
                "type":"Feature",
                "id":"us7000test",
                "properties":{
                    "mag":5.8,
                    "place":"42 km ESE of Ofunato, Japan",
                    "time":1700000000000,
                    "tsunami":1,
                    "alert":"yellow",
                    "magType":"mb",
                    "mmi":4.2,
                    "sig":500
                },
                "geometry":{"type":"Point","coordinates":[142.8,38.1,35.0]}
            }]
        }"#
    }

    fn quake(id: &str, lat: f64, lon: f64, magnitude: f64) -> SeismicEvent {
        SeismicEvent {
            id: id.into(),
            kind: SeismicKind::Earthquake,
            name: format!("test quake {id}"),
            region: "test".into(),
            lat,
            lon,
            magnitude,
            depth_km: 12.0,
            observed: 1_700_000_000,
            source: "test".into(),
            ..SeismicEvent::default()
        }
    }

    fn plate_quake(id: &str, lat: f64, lon: f64, magnitude: f64) -> SeismicEvent {
        SeismicEvent {
            plate: "NA-PA SUB".into(),
            slip_mm_yr: 78.0,
            ..quake(id, lat, lon, magnitude)
        }
    }

    fn missing<T>() -> Result<Vec<T>, FeedError> {
        Err(FeedError::new("offline"))
    }

    #[test]
    fn usgs_geojson_extracts_physics_and_plate_context() {
        let events = parse_usgs(usgs_fixture()).unwrap();
        let event = &events[0];
        assert_eq!(event.id, "us7000test");
        assert_eq!(event.magnitude, 5.8);
        assert_eq!(event.depth_km, 35.0);
        assert_eq!(event.lat, 38.1);
        assert_eq!(event.lon, 142.8);
        assert_eq!(event.observed, 1_700_000_000);
        assert!(event.tsunami);
        assert_eq!(event.alert, "YELLOW");
        assert!(event.detail.contains("magType mb"));
        assert!(event.detail.contains("MMI 4.2"));
        assert!(event.detail.contains("sig 500"));
        assert!(!event.plate.is_empty());
        assert!(event.slip_mm_yr > 0.0);
    }

    #[test]
    fn usgs_week_and_day_dedupe_by_feature_id() {
        let week = parse_usgs(usgs_fixture()).unwrap();
        let day = parse_usgs(usgs_fixture()).unwrap();
        let merged = merge_quakes(week, day);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].id, "us7000test");
    }

    #[test]
    fn eonet_hans_and_gdacs_merge_volcano_alert_context() {
        let eonet = parse_eonet(
            r#"{"events":[{
                "id":"EONET_ETNA","title":"Etna, Italy",
                "geometry":[{"date":"2024-01-01T00:00:00Z","type":"Point","coordinates":[15.0,37.7]}]
            },{
                "id":"EONET_KAVACHI","title":"Kavachi",
                "geometry":[{"date":"2024-01-02T00:00:00Z","type":"Point","coordinates":[157.9,-9.0]}]
            }]}"#,
        )
        .unwrap();
        let gdacs = parse_gdacs(
            r#"{"type":"FeatureCollection","features":[{
                "type":"Feature",
                "geometry":{"type":"Point","coordinates":[15.01,37.71]},
                "properties":{"eventid":42,"eventname":"Etna","country":"Italy","alertlevel":"Orange","severity":2.7,"fromdate":"2024-01-03T00:00:00Z"}
            }]}"#,
        )
        .unwrap();
        let hans = parse_hans(
            r#"[{"volcano_name":"Etna","alert_level":"WATCH","color_code":"ORANGE","obs_abbrev":"INGV"}]"#,
        )
        .unwrap();
        let merged = merge_volcanoes(eonet, hans, gdacs);
        let etna = merged
            .iter()
            .find(|event| event.name.starts_with("Etna"))
            .unwrap();
        assert_eq!(etna.kind, SeismicKind::Volcano);
        assert_eq!(etna.alert, "WATCH/ORANGE");
        assert_eq!(etna.region, "Italy");
        assert!(etna.source.contains("NASA EONET"));
        assert!(etna.source.contains("GDACS"));
        assert!(etna.source.contains("USGS HANS"));
        assert!(etna.detail.contains("INGV"));
        let kavachi = merged.iter().find(|event| event.name == "Kavachi").unwrap();
        assert_eq!(kavachi.kind, SeismicKind::SubmarineVolcano);
    }

    #[test]
    fn submarine_catalog_couples_live_tremors_and_marks_alert_state() {
        let quakes: Vec<_> = (0..4)
            .map(|n| {
                quake(
                    &format!("near{n}"),
                    45.95 + f64::from(n) * 0.01,
                    -130.02,
                    3.1,
                )
            })
            .chain(std::iter::once(quake("far", 0.0, 0.0, 6.0)))
            .collect();
        let submarine = assemble_submarine(Vec::new(), &quakes);
        let axial = submarine
            .iter()
            .find(|event| event.name == "Axial Seamount")
            .unwrap();
        assert_eq!(axial.kind, SeismicKind::SubmarineVolcano);
        assert_eq!(axial.alert, "SWARM");
        assert!(axial.detail.contains("4 USGS tremors"));
        assert_eq!(axial.observed, 1_700_000_000);
        let kick = submarine
            .iter()
            .find(|event| event.name == "Kick 'em Jenny")
            .unwrap();
        assert_eq!(kick.alert, "VENTING");
        assert!(kick.detail.contains("no USGS tremors"));
    }

    #[test]
    fn live_submarine_event_is_classified_and_tremor_enriched() {
        let mut event = SeismicEvent {
            id: "live-home-reef".into(),
            kind: volcano_kind("Home Reef"),
            name: "Home Reef".into(),
            lat: -18.99,
            lon: -174.78,
            ..SeismicEvent::default()
        };
        assert_eq!(event.kind, SeismicKind::SubmarineVolcano);
        enrich_submarine(&mut event, &[quake("tongan", -18.99, -174.79, 3.4)]);
        assert_eq!(event.alert, "ACTIVE");
        assert!(event.detail.contains("1 USGS tremors"));
    }

    #[test]
    fn plate_shift_hotspots_aggregate_boundary_quakes() {
        let quakes = vec![
            plate_quake("a", 38.1, 142.2, 5.8),
            plate_quake("b", 38.3, 142.4, 5.1),
            plate_quake("c", 38.4, 142.6, 4.8),
        ];
        let shifts = derive_plate_shifts(&quakes);
        assert_eq!(shifts.len(), 1);
        let shift = &shifts[0];
        assert_eq!(shift.kind, SeismicKind::PlateShift);
        assert_eq!(shift.plate, "NA-PA SUB");
        assert_eq!(shift.slip_mm_yr, 78.0);
        assert_eq!(shift.magnitude, 5.8);
        assert!(shift.detail.contains("3 quakes"));
        assert!(shift.detail.contains("relative strain"));
    }

    #[test]
    fn plate_pairs_normalize_pb2002_separators() {
        let mut event = plate_quake("slash", -20.0, 170.0, 6.1);
        event.plate = "AU/PA DIV".into();
        let shifts = derive_plate_shifts(&[event]);
        assert_eq!(shifts[0].plate, "AU-PA DIV");
    }

    #[test]
    fn valid_empty_earthquake_response_is_not_an_upstream_failure() {
        assert!(parse_usgs(r#"{"features":[]}"#).unwrap().is_empty());
        assert!(parse_usgs(r#"{"features":[{}]}"#).is_err());
        assert!(parse_usgs(r#"{"message":"upstream error"}"#).is_err());
    }

    #[test]
    fn all_upstream_failures_fail_but_one_success_is_enough() {
        assert!(
            assemble_seismology(missing(), missing(), missing(), missing(), missing()).is_err()
        );
        let empty: Result<Vec<SeismicEvent>, FeedError> = Ok(Vec::new());
        let acquired =
            assemble_seismology(empty, missing(), missing(), missing(), missing()).unwrap();
        assert!(acquired.snapshot.seismic.is_some());
        let report = acquired.snapshot.seismic.as_ref().unwrap();
        assert!(report.submarine_count >= SUBMARINE_SITES.len());
        let expected = SeismicCoverage {
            quake_week: true,
            ..Default::default()
        };
        assert_eq!(report.coverage, Some(expected));
        let mut json = serde_json::to_value(report.as_ref()).unwrap();
        let cached: SeismicReport = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(cached.coverage, Some(expected));
        json.as_object_mut().unwrap().remove("coverage");
        let older_cache: SeismicReport = serde_json::from_value(json).unwrap();
        assert_eq!(older_cache.coverage, None);
        assert!(acquired.snapshot.source.contains("USGS"));
        assert!(acquired.snapshot.source.contains("PB2002"));
    }

    #[test]
    fn snapshot_contains_report_points_and_category_lines() {
        let week: Result<Vec<SeismicEvent>, FeedError> = parse_usgs(usgs_fixture());
        let acquired =
            assemble_seismology(week, missing(), missing(), missing(), missing()).unwrap();
        let report = acquired.snapshot.seismic.as_ref().unwrap();
        assert_eq!(report.quake_count, 1);
        assert_eq!(report.tsunami_alerts, 1);
        assert!(!acquired.snapshot.points.is_empty());
        assert!(
            acquired
                .snapshot
                .lines
                .iter()
                .any(|line| line.contains("QUAKES"))
        );
        assert!(
            acquired
                .snapshot
                .lines
                .iter()
                .any(|line| line.contains("VOLCANOES"))
        );
    }

    #[test]
    fn points_reserve_category_slots_before_top_quakes_fill_remainder() {
        fn category_event(id: &str, kind: SeismicKind, name: &str) -> SeismicEvent {
            SeismicEvent {
                id: id.into(),
                kind,
                name: name.into(),
                lat: 1.0,
                lon: 1.0,
                ..SeismicEvent::default()
            }
        }

        let mut events: Vec<_> = (0..POINT_CAP)
            .map(|n| quake(&format!("q{n}"), 20.0, 20.0, 5.0))
            .collect();
        events.push(category_event("v", SeismicKind::Volcano, "Alpha Peak"));
        events.push(category_event(
            "s",
            SeismicKind::SubmarineVolcano,
            "Deep Vent",
        ));
        events.push(category_event(
            "p",
            SeismicKind::PlateShift,
            "Boundary Cell",
        ));
        let report = SeismicReport {
            events,
            ..SeismicReport::default()
        };
        let mut snap = Snapshot::default();
        add_points(&mut snap, &report);
        assert_eq!(snap.points.len(), POINT_CAP);
        assert!(
            snap.points
                .iter()
                .any(|point| point.label.contains("VOLCANO ALPHA PEAK"))
        );
        assert!(
            snap.points
                .iter()
                .any(|point| point.label.contains("SUBSEA VOLCANO DEEP VENT"))
        );
        assert!(
            snap.points
                .iter()
                .any(|point| point.label.contains("PLATE SHIFT BOUNDARY CELL"))
        );
        assert!(
            snap.points
                .iter()
                .skip(3)
                .all(|point| point.label.starts_with("QUAKE"))
        );
    }

    #[test]
    fn latin_diacritics_and_okina_fold_into_canonical_names() {
        assert_eq!(compact_key("Kīlauea"), "kilauea");
        assert_eq!(compact_key("éèê"), "eee");
        assert_eq!(compact_key("áàâã"), "aaaa");
        assert_eq!(compact_key("óòô"), "ooo");
        assert_eq!(compact_key("úü"), "uu");
        assert_eq!(compact_key("ñ"), "n");
        assert_eq!(volcano_key("Kīlauea"), volcano_key("Kilauea"));
        assert!(is_submarine_name("Kamaʻehuakanaloa"));
        assert!(is_submarine_name("Kama'ehuakanaloa"));
        assert_eq!(submarine_key("Kamaʻehuakanaloa"), "kamaehuakanaloa");
    }

    #[test]
    fn gdacs_nested_severitydata_is_used_as_fallback() {
        let events = parse_gdacs(
            r#"{"features":[{
                "type":"Feature",
                "geometry":{"type":"Point","coordinates":[15.0,37.7]},
                "properties":{
                    "eventid":77,
                    "eventname":"Etna",
                    "country":"Italy",
                    "alertlevel":"Orange",
                    "severitydata":{"severity":3.4}
                }
            }]}"#,
        )
        .unwrap();
        assert!(events[0].detail.contains("severity 3.4"));
    }

    #[test]
    fn reversed_pb2002_plate_pairs_merge_into_one_hotspot() {
        let mut forward = plate_quake("forward", 10.0, 10.0, 5.6);
        forward.plate = "AF-AN SUB".into();
        let mut reversed = plate_quake("reversed", 10.2, 10.2, 5.1);
        reversed.plate = "AN-AF SUB".into();
        let shifts = derive_plate_shifts(&[forward, reversed]);
        assert_eq!(shifts.len(), 1);
        assert_eq!(shifts[0].plate, "AF-AN SUB");
        assert!(shifts[0].detail.contains("2 quakes"));
    }

    #[test]
    fn submarine_merge_keeps_the_maximum_magnitude() {
        let mut existing = SeismicEvent {
            magnitude: 4.5,
            ..SeismicEvent::default()
        };
        let incoming = SeismicEvent {
            magnitude: 5.2,
            ..SeismicEvent::default()
        };
        merge_submarine_event(&mut existing, &incoming);
        assert_eq!(existing.magnitude, 5.2);
        let weaker = SeismicEvent {
            magnitude: 3.1,
            ..SeismicEvent::default()
        };
        merge_submarine_event(&mut existing, &weaker);
        assert_eq!(existing.magnitude, 5.2);
    }

    #[test]
    fn numeric_helpers_reject_non_finite_values_and_clamp_haversine() {
        assert_eq!(value_f64(&Value::from("NaN")), None);
        assert_eq!(value_f64(&Value::from("Infinity")), None);
        assert_eq!(value_f64(&Value::from("1e309")), None);
        assert_eq!(value_f64(&Value::from("-2.5")), Some(-2.5));
        let antipodal = distance_km(90.0, 0.0, -90.0, 180.0);
        assert!(antipodal.is_finite());
        assert!((19_900.0..=20_020.0).contains(&antipodal));
        assert_eq!(distance_km(10.0, 10.0, 10.0, 10.0), 0.0);
    }
}
