//! NASA DSCOVR EPIC keyless natural-color archive. Metadata and image downloads are bounded.
use super::{Acquired, FeedError, acquired, get, http_error, response_error, snapshot};
use crate::model::{EarthContactSheet, EarthExposure, Snapshot, sanitize};
use jpeg_decoder::{Decoder, PixelFormat};
use serde::Deserialize;
use sgp4::chrono::NaiveDateTime;
use std::{
    io::Cursor,
    sync::{Arc, OnceLock},
};

const BASE: &str = "https://epic.gsfc.nasa.gov";
const MAX_LIVE_FRAMES: usize = 6;
const AU_KM: f64 = 149_597_870.7;
const DEMO_META: &str = include_str!("fixtures/epic/frames.json");
const DEMO_JPEGS: [&[u8]; 3] = [
    include_bytes!("fixtures/epic/morning.jpg"),
    include_bytes!("fixtures/epic/midday.jpg"),
    include_bytes!("fixtures/epic/evening.jpg"),
];

#[derive(Deserialize)]
struct Row {
    identifier: String,
    image: String,
    date: String,
    #[serde(default)]
    caption: String,
    centroid_coordinates: Centroid,
    dscovr_j2000_position: Position,
    #[serde(default)]
    sun_j2000_position: Option<Position>,
    #[serde(default)]
    lunar_j2000_position: Option<Position>,
}

#[derive(Deserialize)]
struct Centroid {
    lat: f64,
    lon: f64,
}

#[derive(Clone, Copy, Deserialize)]
struct Position {
    x: f64,
    y: f64,
    z: f64,
}

impl Position {
    fn mag(self) -> f64 {
        self.x.hypot(self.y).hypot(self.z)
    }

    fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }
}

struct ExposureMeta {
    taken: u64,
    date: String,
    asset: String,
    latitude: f64,
    longitude: f64,
    spacecraft_km: f64,
    sun_au: Option<f64>,
    sev_deg: Option<f64>,
    lunar_km: Option<f64>,
    caption: String,
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    fetch_at(agent, BASE)
}

fn fetch_at(agent: &ureq::Agent, base: &str) -> Result<Acquired, FeedError> {
    let (raw, _, _) = get(agent, &format!("{base}/api/natural"), 256 * 1024)?;
    let exposures = catalog(&raw, MAX_LIVE_FRAMES)?;
    let expected = exposures.len();
    let mut frames = Vec::with_capacity(expected);
    let mut last_error = None;
    for meta in exposures.into_iter().rev() {
        match download(agent, base, &meta).and_then(|bytes| decode(meta, &bytes)) {
            Ok(frame) => frames.push(frame),
            Err(err) => last_error = Some(err),
        }
    }
    let newest = frames.first().ok_or_else(|| {
        last_error.unwrap_or_else(|| FeedError::new("No available NASA EPIC exposures"))
    })?;
    let mut snap = snapshot("earth-epic", "NASA EPIC / NOAA DSCOVR", newest.taken);
    frames.reverse();
    snap.lines
        .push(format!("{} DSCOVR L1 EARTH EXPOSURES", frames.len()));
    snap.earth_epic = Some(Arc::new(EarthContactSheet { frames, expected }));
    Ok(acquired(snap))
}

fn catalog(raw: &str, max_frames: usize) -> Result<Vec<ExposureMeta>, FeedError> {
    let mut list = serde_json::from_str::<Vec<Row>>(raw)
        .map_err(|_| FeedError::new("Invalid NASA EPIC catalog"))?
        .into_iter()
        .filter_map(metadata)
        .collect::<Vec<_>>();
    list.sort_by_key(|e| e.taken);
    list.dedup_by_key(|e| e.taken);
    if list.is_empty() {
        return Err(FeedError::new("NASA EPIC catalog has no valid exposures"));
    }
    let keep = max_frames.max(1);
    if list.len() <= keep {
        return Ok(list);
    }
    let last = list.len() - 1;
    let picked: Vec<usize> = (0..keep).map(|k| (k * last) / (keep - 1)).collect();
    Ok(list
        .into_iter()
        .enumerate()
        .filter_map(|(i, e)| picked.contains(&i).then_some(e))
        .collect())
}

fn valid_id_and_bounds(row: &Row) -> bool {
    let valid_id = row.identifier.len() == 14 && row.identifier.bytes().all(|b| b.is_ascii_digit());
    let valid_img = row.image == format!("epic_1b_{}", row.identifier)
        || row.image == format!("epic_{}", row.identifier);
    let valid_lat = (-90.0..=90.0).contains(&row.centroid_coordinates.lat);
    let valid_lon = (-180.0..=180.0).contains(&row.centroid_coordinates.lon);
    valid_id && valid_img && valid_lat && valid_lon
}

fn metadata(row: Row) -> Option<ExposureMeta> {
    if !valid_id_and_bounds(&row) {
        return None;
    }
    let t = NaiveDateTime::parse_from_str(&row.date, "%Y-%m-%d %H:%M:%S").ok()?;
    let taken = u64::try_from(t.and_utc().timestamp()).ok()?;
    let sc = row.dscovr_j2000_position;
    let spacecraft_km = sc.mag();
    if !(100_000.0..=5_000_000.0).contains(&spacecraft_km) {
        return None;
    }
    let (sun_au, sev_deg) = sun_geometry(sc, spacecraft_km, row.sun_j2000_position);
    let lunar_km = row
        .lunar_j2000_position
        .map(Position::mag)
        .filter(|d| (200_000.0..=600_000.0).contains(d));
    Some(ExposureMeta {
        taken,
        date: t.format("%Y/%m/%d").to_string(),
        asset: row.image,
        latitude: row.centroid_coordinates.lat,
        longitude: row.centroid_coordinates.lon,
        spacecraft_km,
        sun_au,
        sev_deg,
        lunar_km,
        caption: sanitize(&row.caption),
    })
}

fn sun_geometry(sc: Position, sc_mag: f64, sun: Option<Position>) -> (Option<f64>, Option<f64>) {
    let Some(sun) = sun else {
        return (None, None);
    };
    let sun_km = sun.mag();
    if !(1.2e8..=1.8e8).contains(&sun_km) {
        return (None, None);
    }
    let cos_sev = (sc.dot(sun) / (sc_mag * sun_km)).clamp(-1.0, 1.0);
    (Some(sun_km / AU_KM), Some(cos_sev.acos().to_degrees()))
}

fn download(agent: &ureq::Agent, base: &str, meta: &ExposureMeta) -> Result<Vec<u8>, FeedError> {
    let url = format!(
        "{base}/archive/natural/{}/jpg/{}.jpg",
        meta.date, meta.asset
    );
    let mut response = agent
        .get(&url)
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|e| http_error(e, None))?;
    if !response.status().is_success() {
        return Err(response_error(&response));
    }
    response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| FeedError::new("NASA EPIC image exceeded its byte limit or was incomplete"))
}

fn decode(meta: ExposureMeta, bytes: &[u8]) -> Result<EarthExposure, FeedError> {
    let invalid = || FeedError::new("Invalid or oversized NASA EPIC RGB JPEG");
    let mut d = Decoder::new(Cursor::new(bytes));
    d.set_max_decoding_buffer_size(1200 * 1200 * 3);
    d.read_info().map_err(|_| invalid())?;
    let info = d.info().ok_or_else(invalid)?;
    if info.pixel_format != PixelFormat::RGB24
        || info.width != info.height
        || !(64..=1200).contains(&info.width)
    {
        return Err(invalid());
    }
    let rgb = d.decode().map_err(|_| invalid())?;
    let width = usize::from(info.width);
    let height = usize::from(info.height);
    if rgb.len() != width * height * 3 {
        return Err(invalid());
    }
    let fingerprint = bytes.iter().fold(meta.taken, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(1_099_511_628_211)
    });
    Ok(EarthExposure {
        taken: meta.taken,
        latitude: meta.latitude,
        longitude: meta.longitude,
        spacecraft_km: meta.spacecraft_km,
        sun_au: meta.sun_au,
        sev_deg: meta.sev_deg,
        lunar_km: meta.lunar_km,
        caption: meta.caption,
        width,
        height,
        rgb,
        fingerprint,
    })
}

pub(crate) fn demo(s: &mut Snapshot) {
    static DEMO: OnceLock<Arc<EarthContactSheet>> = OnceLock::new();
    let sheet = DEMO.get_or_init(|| {
        let frames = catalog(DEMO_META, 3)
            .expect("embedded EPIC metadata")
            .into_iter()
            .zip(DEMO_JPEGS)
            .map(|(meta, jpeg)| decode(meta, jpeg).expect("embedded EPIC JPEG"))
            .collect();
        Arc::new(EarthContactSheet {
            frames,
            expected: 3,
        })
    });
    s.earth_epic = Some(sheet.clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_sun_distance_and_sev_phase_angle() {
        let sc = Position {
            x: 1_500_000.0,
            y: 0.0,
            z: 0.0,
        };
        let sun = Position {
            x: 149_597_870.7 * 0.996_194_698,
            y: 149_597_870.7 * 0.087_155_743,
            z: 0.0,
        };
        let (au, sev) = sun_geometry(sc, sc.mag(), Some(sun));
        assert!((au.unwrap() - 1.0).abs() < 1e-4);
        assert!((sev.unwrap() - 5.0).abs() < 0.05);
    }

    #[test]
    fn selects_evenly_spaced_exposures_and_validates_bounds() {
        let list = catalog(DEMO_META, 6).unwrap();
        assert_eq!(list.len(), 3);
        assert!(list[0].taken < list[1].taken && list[1].taken < list[2].taken);
        assert!(catalog("[]", 6).is_err());
        assert!(catalog("bad json", 6).is_err());
    }

    #[test]
    fn replays_catalog_and_jpegs_over_http() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let list = catalog(DEMO_META, 3).unwrap();
        let names: Vec<_> = list
            .iter()
            .map(|m| format!("/archive/natural/{}/jpg/{}.jpg", m.date, m.asset))
            .collect();
        let last = list.last().unwrap().taken;
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let handle = thread::spawn(move || {
            for _ in 0..=DEMO_JPEGS.len() {
                let mut stream =
                    super::super::tests::accept_deadline(server.try_clone().unwrap()).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut req = String::new();
                BufReader::new(&mut stream).read_line(&mut req).unwrap();
                let path = req.split_whitespace().nth(1).unwrap_or("");
                let body = if path == "/api/natural" {
                    DEMO_META.as_bytes()
                } else {
                    let i = names.iter().position(|n| n == path).unwrap();
                    DEMO_JPEGS[i]
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                stream.write_all(body).unwrap();
            }
        });
        let mut cfg = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(4)));
        cfg = cfg.proxy(None);
        let snap = fetch_at(&cfg.build().new_agent(), &format!("http://{addr}"))
            .unwrap()
            .snapshot;
        handle.join().unwrap();
        let sheet = snap.earth_epic.unwrap();
        assert_eq!(sheet.frames.len(), 3);
        assert_eq!(sheet.expected, 3);
        assert_eq!(snap.observed, last);
    }
}
