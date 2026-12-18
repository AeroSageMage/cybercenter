//! NASA Exoplanet Archive confirmed nearby planetary systems (`pscomppars`, `sy_dist <= 15 pc`).
use super::{Acquired, FeedError, acquired, get, snapshot};
use crate::model::{Exoplanet, ExoplanetCatalog, ExoplanetSystem, Snapshot};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, OnceLock},
};

const ENDPOINT: &str = "https://exoplanetarchive.ipac.caltech.edu/TAP/sync";
const QUERY: &str = "SELECT pl_name,hostname,sy_dist,ra,dec,st_spectype,st_teff,st_lum,pl_orbsmax,pl_orbper,pl_rade,pl_bmasse,pl_orbeccen,pl_eqt,discoverymethod,disc_year FROM pscomppars WHERE sy_dist <= 15 AND sy_dist > 0 ORDER BY sy_dist,hostname,pl_name";
const DEMO: &str = include_str!("fixtures/exoplanets-demo.json");

#[derive(Deserialize)]
struct Row {
    pl_name: String,
    hostname: String,
    sy_dist: f64,
    #[serde(default)]
    ra: Option<f64>,
    #[serde(default)]
    dec: Option<f64>,
    #[serde(default)]
    st_spectype: Option<String>,
    #[serde(default)]
    st_teff: Option<f64>,
    #[serde(default)]
    st_lum: Option<f64>,
    pl_orbsmax: Option<f64>,
    pl_orbper: Option<f64>,
    pl_rade: Option<f64>,
    #[serde(default)]
    pl_bmasse: Option<f64>,
    #[serde(default)]
    pl_orbeccen: Option<f64>,
    pl_eqt: Option<f64>,
    discoverymethod: Option<String>,
    disc_year: Option<u16>,
}

pub(super) fn fetch(agent: &ureq::Agent) -> Result<Acquired, FeedError> {
    fetch_at(agent, ENDPOINT)
}

fn url(endpoint: &str) -> String {
    use std::fmt::Write;
    let mut url = format!("{endpoint}?query=");
    for b in QUERY.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.') {
            url.push(char::from(b));
        } else {
            write!(&mut url, "%{b:02X}").expect("string write");
        }
    }
    url.push_str("&format=json");
    url
}

fn fetch_at(agent: &ureq::Agent, endpoint: &str) -> Result<Acquired, FeedError> {
    let (raw, _, _) = get(agent, &url(endpoint), 768 * 1024)?;
    let cat = parse(&raw)?;
    let mut out = snapshot("exoplanets", "NASA EXOPLANET ARCHIVE / PSCOMPPARS", 0);
    out.lines.push(format!(
        "{} CONFIRMED NEARBY SYSTEMS (<= 15 pc)",
        cat.systems.len()
    ));
    out.exoplanets = Some(Arc::new(cat));
    Ok(acquired(out))
}

pub(crate) fn demo(snapshot: &mut Snapshot) {
    static CATALOG: OnceLock<Arc<ExoplanetCatalog>> = OnceLock::new();
    let cat = CATALOG
        .get_or_init(|| Arc::new(parse(DEMO).expect("embedded NASA exoplanet subset")))
        .clone();
    snapshot.lines.push(format!(
        "{} NEARBY SYSTEMS (NASA ARCHIVE SUBSET)",
        cat.systems.len()
    ));
    snapshot.exoplanets = Some(cat);
}

fn parse(raw: &str) -> Result<ExoplanetCatalog, FeedError> {
    let rows: Vec<Row> = serde_json::from_str(raw)
        .map_err(|_| FeedError::new("Invalid NASA Exoplanet Archive JSON"))?;
    if rows.is_empty() || rows.len() > 2_000 {
        return Err(FeedError::new("Empty or oversized exoplanet catalog"));
    }
    let mut systems = BTreeMap::<String, ExoplanetSystem>::new();
    let mut seen = BTreeSet::new();
    for row in rows {
        insert_row(&mut systems, &mut seen, row)?;
    }
    Ok(ExoplanetCatalog {
        systems: finalize_systems(systems),
    })
}

fn finite_in(v: Option<f64>, lo: f64, hi: f64) -> Option<f64> {
    v.filter(|x| x.is_finite() && (lo..=hi).contains(x))
}

fn merge_host_meta(sys: &mut ExoplanetSystem, row: &Row) {
    sys.distance_pc = sys.distance_pc.min(row.sy_dist);
    sys.ra_deg = sys.ra_deg.or_else(|| finite_in(row.ra, 0.0, 360.0));
    sys.dec_deg = sys.dec_deg.or_else(|| finite_in(row.dec, -90.0, 90.0));
    sys.teff_k = sys
        .teff_k
        .or_else(|| finite_in(row.st_teff, 500.0, 50_000.0));
    sys.lum_log10 = sys.lum_log10.or_else(|| finite_in(row.st_lum, -6.0, 4.0));
    if sys.spectype.is_empty()
        && let Some(raw) = row.st_spectype.as_deref()
    {
        sys.spectype = crate::model::sanitize(raw);
    }
}

fn insert_row(
    systems: &mut BTreeMap<String, ExoplanetSystem>,
    seen: &mut BTreeSet<String>,
    row: Row,
) -> Result<(), FeedError> {
    let name = crate::model::sanitize(&row.pl_name);
    let host = crate::model::sanitize(&row.hostname);
    if name.trim().is_empty()
        || host.trim().is_empty()
        || !(0.0 < row.sy_dist && row.sy_dist <= 15.0)
        || !seen.insert(name.clone())
    {
        return Err(FeedError::new("Invalid or duplicate exoplanet archive row"));
    }
    let sys = systems
        .entry(host.clone())
        .or_insert_with(|| ExoplanetSystem {
            name: host,
            distance_pc: row.sy_dist,
            ra_deg: None,
            dec_deg: None,
            spectype: String::new(),
            teff_k: None,
            lum_log10: None,
            planets: Vec::new(),
        });
    merge_host_meta(sys, &row);
    sys.planets.push(build_planet(&row, name));
    Ok(())
}

fn finalize_systems(systems: BTreeMap<String, ExoplanetSystem>) -> Vec<ExoplanetSystem> {
    let mut out: Vec<_> = systems.into_values().collect();
    for sys in &mut out {
        sys.planets.sort_by(|a, b| {
            a.au.unwrap_or(f64::INFINITY)
                .total_cmp(&b.au.unwrap_or(f64::INFINITY))
                .then_with(|| a.name.cmp(&b.name))
        });
    }
    out.sort_by(|a, b| {
        a.distance_pc
            .total_cmp(&b.distance_pc)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn build_planet(row: &Row, name: String) -> Exoplanet {
    let pos = |v: Option<f64>| v.filter(|x| x.is_finite() && *x > 0.0);
    Exoplanet {
        name,
        au: pos(row.pl_orbsmax),
        period_days: pos(row.pl_orbper),
        radius_earth: pos(row.pl_rade),
        mass_earth: pos(row.pl_bmasse),
        eccentricity: row
            .pl_orbeccen
            .filter(|e| e.is_finite() && (0.0..0.99).contains(e)),
        equilibrium_kelvin: pos(row.pl_eqt),
        method: row
            .discoverymethod
            .as_deref()
            .map(crate::model::sanitize)
            .unwrap_or_default(),
        discovered: row.disc_year,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_catalog_computes_kopparapu_habitable_zones_and_3d_coords() {
        let mut snap = Snapshot::default();
        demo(&mut snap);
        let cat = snap.exoplanets.as_deref().unwrap();
        assert_eq!(cat.systems.len(), 8);
        assert_eq!(cat.systems[0].name, "Proxima Cen");
        let trap = cat.systems.iter().find(|s| s.name == "TRAPPIST-1").unwrap();
        let (hz_in, hz_out) = trap.habitable_zone_au().unwrap();
        assert!(hz_in > 0.015 && hz_out < 0.065, "hz=({hz_in}, {hz_out})");
        assert!(trap.xyz_pc().is_some());
    }

    #[test]
    fn replays_tap_query_and_decodes_json() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let expect = parse(DEMO).unwrap().systems.len();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut stream = super::super::tests::accept_deadline(server).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).unwrap();
            assert!(request.contains("WHERE%20sy_dist%20%3C%3D%2015"));
            assert!(request.contains("st_spectype"));
            assert!(request.contains("&format=json"));
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{DEMO}",
                DEMO.len()
            )
            .unwrap();
        });
        let mut cfg = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(3)));
        cfg = cfg.proxy(None);
        let snap = fetch_at(&cfg.build().new_agent(), &format!("http://{addr}/TAP/sync"))
            .unwrap()
            .snapshot;
        handle.join().unwrap();
        assert_eq!(snap.exoplanets.as_deref().unwrap().systems.len(), expect);
    }
}
