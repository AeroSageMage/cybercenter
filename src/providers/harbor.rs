//! HARBOR CLOCKWORK — Verified keyless Fintraffic Digitraffic Marine AIS v1,
//! explicitly badged `BALTIC / FINLAND AIS` (zero AISStream.io dependency!).
//! Live vessel positions are never mixed with the demonstration quay schedule.

use super::{baltic_ais as ais, ocean_ais};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, OnceLock},
};

const META_RETRY: i64 = 15 * 60;
const META_CACHE_LIFE: i64 = 60 * 60;
const DEST_LIFE: i64 = 24 * 60 * 60;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HarborSource {
    Demo,
    Live { as_of: i64 },
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct VesselFix {
    pub mmsi: u32,
    pub name: String,
    pub class: &'static str,
    pub lat: f32,
    pub lon: f32,
    pub sog_kt: Option<f32>,
    pub cog_deg: Option<f32>,
    pub port_dest: Option<String>,
}

#[derive(Clone, Debug)]
pub struct QuayVisit {
    pub vessel: String,
    pub port: String,
    pub berth: String,
    pub progress_pct: f32,
    pub status: &'static str,
}

#[derive(Clone, Debug)]
pub struct HarborSnapshot {
    pub source: HarborSource,
    pub region_badge: &'static str,
    pub vessels: Vec<VesselFix>,
    pub visits: Vec<QuayVisit>,
}

impl HarborSnapshot {
    pub fn unavailable() -> Self {
        Self {
            source: HarborSource::Unavailable,
            region_badge: "BALTIC / FINLAND AIS",
            vessels: Vec::new(),
            visits: Vec::new(),
        }
    }

    pub fn current(&self, now: u64) -> bool {
        let now = i64::try_from(now).unwrap_or(i64::MAX);
        match self.source {
            HarborSource::Live { as_of } => ais::is_fresh(now, as_of),
            HarborSource::Demo | HarborSource::Unavailable => false,
        }
    }
}

struct MetaCache {
    attempted_at: i64,
    fetched_at: i64,
    table: Arc<BTreeMap<u32, ais::Metadata>>,
}

impl Default for MetaCache {
    fn default() -> Self {
        Self {
            attempted_at: i64::MIN,
            fetched_at: i64::MIN,
            table: Arc::new(BTreeMap::new()),
        }
    }
}

impl MetaCache {
    fn retry_due(&self, now: i64) -> bool {
        now.saturating_sub(self.attempted_at) >= META_RETRY
    }

    fn current(&self, now: i64) -> bool {
        !self.table.is_empty() && now.saturating_sub(self.fetched_at) <= META_CACHE_LIFE
    }
}

fn empty_metadata() -> Arc<BTreeMap<u32, ais::Metadata>> {
    static EMPTY: OnceLock<Arc<BTreeMap<u32, ais::Metadata>>> = OnceLock::new();
    Arc::clone(EMPTY.get_or_init(|| Arc::new(BTreeMap::new())))
}

fn refresh_metadata(
    cache: &mut MetaCache,
    now: i64,
    fetch: impl FnOnce() -> Option<BTreeMap<u32, ais::Metadata>>,
) {
    if !cache.retry_due(now) {
        return;
    }
    cache.attempted_at = now;
    if let Some(table) = fetch() {
        cache.fetched_at = now;
        cache.table = Arc::new(table);
    }
}

fn cached_metadata(agent: &ureq::Agent, now: i64) -> Arc<BTreeMap<u32, ais::Metadata>> {
    static CACHE: OnceLock<Mutex<MetaCache>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    refresh_metadata(&mut cache, now, || fetch_metadata(agent));
    if cache.current(now) {
        Arc::clone(&cache.table)
    } else {
        empty_metadata()
    }
}

fn fetch_metadata(agent: &ureq::Agent) -> Option<BTreeMap<u32, ais::Metadata>> {
    let bytes = ais::read(agent, ais::VESSELS)?;
    ais::raw_metadata(&bytes)
}

pub fn fetch_live(agent: &ureq::Agent) -> HarborSnapshot {
    let now = super::now() as i64;
    let Some(bytes) = ais::read(agent, ais::POSITIONS) else {
        return HarborSnapshot::unavailable();
    };
    let table = cached_metadata(agent, now);
    assemble(&bytes, &table, now)
}

fn vessel_class(code: Option<u8>) -> &'static str {
    match code {
        Some(31 | 32 | 52) => "TUG",
        Some(36) => "SAILING",
        Some(37) => "PLEASURE",
        Some(50) => "PILOT",
        Some(53) => "PORT TENDER",
        Some(60..=69) => "PASSENGER",
        Some(70..=79) => "CARGO",
        Some(80..=89) => "TANKER",
        None | Some(0) => "UNKNOWN",
        Some(_) => "OTHER",
    }
}

fn invalid_destination(text: &str) -> bool {
    matches!(
        text.to_uppercase().as_str(),
        "N/A" | "NONE" | "UNKNOWN" | "NOT AVAILABLE"
    )
}

fn destination(meta: &ais::Metadata, now: i64) -> Option<String> {
    let reported = meta.timestamp?.div_euclid(1000);
    if !(-60..=DEST_LIFE).contains(&now.saturating_sub(reported)) {
        return None;
    }
    let filtered: String = meta
        .destination
        .as_deref()?
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || " .-_/>'".contains(*c))
        .take(30)
        .collect();
    let clean = filtered.trim();
    if clean.is_empty() || invalid_destination(clean) {
        None
    } else {
        Some(clean.into())
    }
}

fn vessel_fix(p: ais::Position, table: &BTreeMap<u32, ais::Metadata>, now: i64) -> VesselFix {
    let meta = table.get(&p.mmsi);
    VesselFix {
        mmsi: p.mmsi,
        name: ocean_ais::vessel_name(meta.and_then(|m| m.name.as_deref()), p.mmsi),
        class: vessel_class(meta.and_then(|m| m.ship_type)),
        lat: p.latest.lat,
        lon: p.latest.lon,
        sog_kt: p.speed_kt,
        cog_deg: p.course_deg,
        port_dest: meta.and_then(|m| destination(m, now)),
    }
}

fn inside_basin(p: &ais::Position) -> bool {
    (59.6..=60.55).contains(&p.latest.lat) && (21.0..=27.2).contains(&p.latest.lon)
}

fn assemble(bytes: &[u8], table: &BTreeMap<u32, ais::Metadata>, now: i64) -> HarborSnapshot {
    let Some((as_of, reports)) = ais::positions(bytes, now) else {
        return HarborSnapshot::unavailable();
    };
    let mut dedup = BTreeMap::<u32, ais::Position>::new();
    for report in reports.into_iter().filter(inside_basin) {
        if dedup
            .get(&report.mmsi)
            .is_none_or(|old| report.reported_at > old.reported_at)
        {
            dedup.insert(report.mmsi, report);
        }
    }
    let mut latest: Vec<_> = dedup.into_values().collect();
    latest.sort_by_key(|p| std::cmp::Reverse(p.reported_at));
    latest.truncate(16);
    latest.sort_by_key(|p| p.mmsi);
    HarborSnapshot {
        source: HarborSource::Live { as_of },
        region_badge: "BALTIC / FINLAND AIS",
        vessels: latest
            .into_iter()
            .map(|p| vessel_fix(p, table, now))
            .collect(),
        visits: Vec::new(),
    }
}

pub fn demo_harbor() -> HarborSnapshot {
    let rows = [
        (
            230_981_000,
            "SILJA SERENADE",
            "PASSENGER",
            60.11,
            24.98,
            19.4,
            212.0,
            "HELSINKI",
        ),
        (
            230_144_200,
            "MEGASTAR",
            "PASSENGER",
            59.88,
            24.82,
            24.8,
            18.0,
            "TALLINN",
        ),
        (
            276_812_000,
            "BALTIC PRINCESS",
            "PASSENGER",
            60.22,
            21.45,
            18.2,
            276.0,
            "TURKU",
        ),
        (
            230_619_000,
            "NESTE TEMPERA",
            "TANKER",
            60.15,
            25.44,
            12.6,
            84.0,
            "PORVOO",
        ),
        (
            244_710_110,
            "FINNMAID",
            "CARGO",
            59.95,
            25.21,
            16.8,
            242.0,
            "VUOSAARI",
        ),
        (
            219_024_800,
            "ARK FUTURA",
            "CARGO",
            60.34,
            26.82,
            13.4,
            118.0,
            "KOTKA",
        ),
        (
            230_935_400,
            "OTSO ICEBREAKER",
            "TUG",
            60.16,
            25.06,
            6.2,
            315.0,
            "KATAJANOKKA",
        ),
        (
            257_882_000,
            "NORDIC AURORA",
            "TANKER",
            59.76,
            23.85,
            11.4,
            62.0,
            "HANKO",
        ),
        (
            230_004_120,
            "RAUMA FEEDER",
            "CARGO",
            60.41,
            22.10,
            10.8,
            340.0,
            "RAUMA",
        ),
        (
            230_771_900,
            "ALFONS HAKANS",
            "TUG",
            60.14,
            24.94,
            4.5,
            144.0,
            "HELSINKI",
        ),
    ];
    let vessels = rows
        .into_iter()
        .map(
            |(mmsi, name, class, lat, lon, sog_kt, cog_deg, dest)| VesselFix {
                mmsi,
                name: name.into(),
                class,
                lat,
                lon,
                sog_kt: Some(sog_kt),
                cog_deg: Some(cog_deg),
                port_dest: Some(dest.into()),
            },
        )
        .collect();
    let visits = vec![
        QuayVisit {
            vessel: "SILJA SERENADE".into(),
            port: "FIHEL".into(),
            berth: "Olympia Q1".into(),
            progress_pct: 84.0,
            status: "APPROACH",
        },
        QuayVisit {
            vessel: "FINNMAID".into(),
            port: "FIHEL".into(),
            berth: "Vuosaari B4".into(),
            progress_pct: 52.0,
            status: "LOADING",
        },
        QuayVisit {
            vessel: "NESTE TEMPERA".into(),
            port: "FIPRV".into(),
            berth: "Skoldvik Oil-2".into(),
            progress_pct: 71.0,
            status: "BERTHED",
        },
        QuayVisit {
            vessel: "ARK FUTURA".into(),
            port: "FIKTK".into(),
            berth: "Mussalo C7".into(),
            progress_pct: 36.0,
            status: "INBOUND",
        },
        QuayVisit {
            vessel: "BALTIC PRINCESS".into(),
            port: "FITKU".into(),
            berth: "Linnasatama".into(),
            progress_pct: 92.0,
            status: "DEPARTING",
        },
        QuayVisit {
            vessel: "NORDIC AURORA".into(),
            port: "FIHKO".into(),
            berth: "Western Q3".into(),
            progress_pct: 18.0,
            status: "ETA 45m",
        },
    ];
    HarborSnapshot {
        source: HarborSource::Demo,
        region_badge: "BALTIC / FINLAND AIS",
        vessels,
        visits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const NOW: i64 = 1_736_899_200;

    fn metadata_table() -> BTreeMap<u32, ais::Metadata> {
        ais::raw_metadata(
            br#"[
            {"mmsi":230000001,"shipType":60,"name":"LIVE FERRY","destination":"FIHEL","timestamp":1736899200000},
            {"mmsi":230000002,"shipType":80,"name":"LIVE TANKER","destination":"FIPRV","timestamp":1736899200000},
            {"mmsi":230000003,"shipType":31,"name":"LIVE TUG","destination":"NOT AVAILABLE","timestamp":1736899200000},
            {"mmsi":230000004,"shipType":36,"name":"LIVE SAIL","destination":"KOTKA","timestamp":1736899200000}
        ]"#,
        )
        .unwrap()
    }

    fn class_packet() -> Vec<u8> {
        br#"{
            "type":"FeatureCollection","dataUpdatedTime":"2025-01-15T00:00:00Z",
            "features":[
                {"geometry":{"type":"Point","coordinates":[24.90,60.10]},
                 "properties":{"mmsi":230000001,"timestampExternal":1736899200000,"sog":1.0,"cog":90.0}},
                {"geometry":{"type":"Point","coordinates":[25.00,60.20]},
                 "properties":{"mmsi":230000002,"timestampExternal":1736899200000,"sog":22.0,"cog":180.0}},
                {"geometry":{"type":"Point","coordinates":[24.80,60.00]},
                 "properties":{"mmsi":230000003,"timestampExternal":1736899200000,"sog":19.0,"cog":270.0}},
                {"geometry":{"type":"Point","coordinates":[26.00,60.30]},
                 "properties":{"mmsi":230000004,"timestampExternal":1736899200000}}
            ]
        }"#
        .to_vec()
    }

    #[test]
    fn live_roster_keeps_real_classes_and_never_reuses_demo_visits() {
        let snap = assemble(&class_packet(), &metadata_table(), NOW);
        assert_eq!(snap.source, HarborSource::Live { as_of: NOW });
        assert!(snap.visits.is_empty());
        assert_eq!(snap.vessels.len(), 4);
        let classes: Vec<_> = snap.vessels.iter().map(|v| v.class).collect();
        assert_eq!(classes, ["PASSENGER", "TANKER", "TUG", "SAILING"]);
        assert_eq!(snap.vessels[0].name, "LIVE FERRY");
        assert_eq!(snap.vessels[0].port_dest.as_deref(), Some("FIHEL"));
        assert_eq!(snap.vessels[2].port_dest, None);
        assert!(!snap.vessels.iter().any(|v| v.name == "SILJA SERENADE"));
    }

    fn edge_packet() -> Vec<u8> {
        br#"{
            "type":"FeatureCollection","dataUpdatedTime":"2025-01-15T00:00:00Z",
            "features":[
                {"geometry":{"type":"Point","coordinates":[24.10,60.10]},
                 "properties":{"mmsi":230000101,"timestampExternal":1736899140000,"sog":8.0,"cog":90.0}},
                {"geometry":{"type":"Point","coordinates":[24.20,60.20]},
                 "properties":{"mmsi":230000101,"timestampExternal":1736899200000,"sog":9.0,"cog":100.0}},
                {"geometry":{"type":"Point","coordinates":[24.00,61.00]},
                 "properties":{"mmsi":230000102,"timestampExternal":1736899200000}},
                {"geometry":{"type":"Point","coordinates":[20.90,60.00]},
                 "properties":{"mmsi":230000103,"timestampExternal":1736899200000}},
                {"geometry":{"type":"Point","coordinates":[24.00,60.00]},
                 "properties":{"mmsi":230000104,"timestampExternal":1736890000000}},
                {"geometry":{"type":"Point","coordinates":["bad",60.00]},
                 "properties":{"mmsi":230000105,"timestampExternal":1736899200000}},
                {"geometry":{"type":"Point","coordinates":[24.00,60.00]},
                 "properties":{"mmsi":99,"timestampExternal":1736899200000}}
            ]
        }"#
        .to_vec()
    }

    #[test]
    fn live_basin_rejects_wrong_area_stale_invalid_and_older_duplicate_fixes() {
        let empty = BTreeMap::new();
        let snap = assemble(&edge_packet(), &empty, NOW);
        assert_eq!(snap.vessels.len(), 1);
        assert_eq!(snap.vessels[0].mmsi, 230_000_101);
        assert_eq!(snap.vessels[0].lon, 24.20);
        assert_eq!(snap.vessels[0].sog_kt, Some(9.0));

        let stale = String::from_utf8(edge_packet())
            .unwrap()
            .replace("2025-01-15T00:00:00Z", "2025-01-14T22:00:00Z");
        assert_eq!(
            assemble(stale.as_bytes(), &empty, NOW).source,
            HarborSource::Unavailable
        );
    }

    #[test]
    fn temporary_metadata_failure_keeps_positions_and_does_not_retry_every_poll() {
        let mut cache = MetaCache::default();
        let calls = Cell::new(0);
        let failing = || {
            calls.set(calls.get() + 1);
            None
        };
        refresh_metadata(&mut cache, 1_000, failing);
        refresh_metadata(&mut cache, 1_001, failing);
        assert_eq!(calls.get(), 1);
        assert!(!cache.retry_due(1_001));
        assert!(cache.retry_due(1_000 + META_RETRY));
        assert!(!cache.current(1_000 + META_CACHE_LIFE + 1));

        let empty = BTreeMap::new();
        let snap = assemble(&class_packet(), &empty, NOW);
        assert_eq!(snap.vessels.len(), 4);
        assert!(snap.vessels.iter().all(|v| v.class == "UNKNOWN"));
        assert!(snap.vessels.iter().all(|v| v.name.starts_with("MMSI ")));
        assert_eq!(snap.vessels[0].port_dest, None);
    }
}
