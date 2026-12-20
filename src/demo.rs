//! Seeded readings used only by the labeled demo and fallback data paths.
use crate::{config::City, model::*};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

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
    s.solar_wind = Some(std::sync::Arc::new(SolarWind {
        start: demo_epoch(tick) / 60 * 60 - (SolarWind::BINS as u64 - 1) * 60,
        minutes: (0..SolarWind::BINS)
            .map(|i| {
                let x = i as f64;
                let front = (-((x - 40.) / 10.).powi(2)).exp();
                SolarWindMinute {
                    bz_nt: (i != 19).then_some(
                        3.4 * (x * 0.18 + phase).sin() + 1.7 * (x * 0.71).sin() - 9.0 * front,
                    ),
                    pressure_npa: (i != 19)
                        .then_some(1.3 + 0.28 * (x * 0.51 + phase).cos() + 6.4 * front),
                }
            })
            .collect(),
    }));
    s.lines = vec!["FLARE  C1.3".into(), "SOLAR WIND 428 km/s".into()];
}
pub fn threats(s: &mut Snapshot) {
    static REPORT: OnceLock<Arc<ThreatReport>> = OnceLock::new();
    s.threats = Some(Arc::clone(
        REPORT.get_or_init(|| Arc::new(threat_fixture())),
    ));
}

fn threat_fixture() -> ThreatReport {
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
    let records = demo_threat_records();
    let indicators = Indicators {
        countries: BTreeMap::from([
            ("US".into(), 4759),
            ("UA".into(), 3197),
            ("CN".into(), 2519),
            ("AR".into(), 1801),
            ("IN".into(), 1692),
            ("RU".into(), 1497),
            ("GB".into(), 1066),
            ("BR".into(), 994),
            ("ID".into(), 978),
            ("KR".into(), 936),
            ("DE".into(), 625),
            ("NL".into(), 547),
            ("JP".into(), 482),
            ("FR".into(), 418),
        ]),
        total: 33_849,
        online: 33_849,
        families: BTreeMap::from([
            ("ms17-010-exploit".into(), 6284),
            ("vpn-bruteforce".into(), 6128),
            ("router-rce".into(), 3553),
            ("ssh-bruteforce".into(), 2767),
            ("ssh-tunnel-abuse".into(), 1742),
            ("telnet-bruteforce".into(), 1569),
            ("shell-recon".into(), 1464),
            ("malware-download".into(), 1441),
        ]),
        categories: BTreeMap::from([
            ("A".into(), 1708),
            ("B".into(), 19_633),
            ("C".into(), 12_500),
            ("D".into(), 8),
        ]),
        records,
    };
    ThreatReport {
        sources: Some(reports.to_vec()),
        indicators: Some(indicators),
    }
}

fn demo_threat_records() -> Vec<ThreatIp> {
    const PROFILES: &[(&str, u64, &str, &str)] = &[
        ("US", 14061, "DigitalOcean LLC", "198.51.100"),
        ("UA", 15895, "Kyivstar PJSC", "203.0.113"),
        ("CN", 45090, "Shenzhen Tencent Computer Systems", "192.0.2"),
        ("AR", 7303, "Telecom Argentina S.A.", "198.51.100"),
        ("IN", 55836, "Reliance Jio Infocomm Ltd", "203.0.113"),
        ("RU", 12389, "PJSC Rostelecom", "192.0.2"),
        ("GB", 5089, "Virgin Media Limited", "198.51.100"),
        ("BR", 28573, "Claro S.A. Broadband", "203.0.113"),
        ("ID", 7713, "PT Telekomunikasi Indonesia", "192.0.2"),
        ("KR", 4766, "Korea Telecom Corp", "198.51.100"),
        ("DE", 24940, "Hetzner Online GmbH", "203.0.113"),
        ("NL", 20473, "The Constant Company LLC", "192.0.2"),
        ("JP", 4713, "NTT Communications Corp", "198.51.100"),
        ("FR", 16276, "OVH SAS Infrastructure", "203.0.113"),
    ];
    const VECTORS: &[(&str, &str, &str)] = &[
        ("ms17-010-exploit", "ms17-010-exploit|smb-bruteforce", "C"),
        ("vpn-bruteforce", "vpn-bruteforce|ike-probe", "B"),
        ("router-rce", "router-rce|http-exploit|mirai-loader", "A"),
        ("ssh-bruteforce", "ssh-bruteforce|shell-recon", "B"),
        ("ssh-tunnel-abuse", "ssh-tunnel-abuse|socks-proxy", "B"),
        ("malware-download", "malware-download|c2-beacon", "A"),
        ("telnet-bruteforce", "telnet-bruteforce|mirai-loader", "C"),
        ("rdp-bruteforce", "rdp-bruteforce|smb-bruteforce", "B"),
    ];
    let mut out = Vec::with_capacity(PROFILES.len() * 8);
    for (ci, &(cc, asn, org, prefix)) in PROFILES.iter().enumerate() {
        for j in 0..8usize {
            let (top, all, cat) = VECTORS[(ci * 3 + j) % VECTORS.len()];
            let host = 10 + ((ci * 17 + j * 29) % 235);
            let sensors = 1 + ((ci + j * 3) % 9) as u32;
            let day = 1 + ((ci * 2 + j) % 14);
            out.push(ThreatIp {
                ip: format!("{prefix}.{host}"),
                country: cc.into(),
                category: cat.into(),
                top_threat: top.into(),
                threats: all.split('|').map(String::from).collect(),
                asn: asn + (j as u64) * 13,
                as_name: org.into(),
                sensors,
                first_seen: format!("2026-12-{day:02}T{:02}:14:09Z", (ci + j * 3) % 24),
                last_seen: format!(
                    "2026-12-15T{:02}:{:02}:42Z",
                    (j * 2 + ci) % 24,
                    (j * 7) % 60
                ),
            });
        }
    }
    out
}
pub fn aircraft(seed: u64, tick: u64, count: usize) -> Vec<Point> {
    flights(seed, tick, count)
}

type AircraftProfile = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    f64,
);

const AIRCRAFT_PROFILES: &[AircraftProfile] = &[
    (
        "N738CC",
        "B738",
        "Boeing 737-824",
        "Cobalt Airways",
        "1200",
        "A3",
        -1152.0,
    ),
    (
        "G-NEXA",
        "A359",
        "Airbus A350-941",
        "Nexus Atlantic",
        "2411",
        "A5",
        896.0,
    ),
    (
        "JA809A",
        "B789",
        "Boeing 787-9 Dreamliner",
        "Aurora Japan Airlines",
        "4520",
        "A5",
        -640.0,
    ),
    (
        "VH-VTR",
        "A321",
        "Airbus A321-231",
        "Vortex Air",
        "3124",
        "A3",
        512.0,
    ),
    (
        "PP-ARG",
        "B77W",
        "Boeing 777-300ER",
        "Argos Brasil",
        "2201",
        "A5",
        1280.0,
    ),
    (
        "D-AERX",
        "A359",
        "Airbus A350-941",
        "Aeris Europa",
        "2053",
        "A5",
        -896.0,
    ),
    (
        "N217AF",
        "C17",
        "Boeing C-17A Globemaster III",
        "United States Air Force",
        "4671",
        "A5",
        -1536.0,
    ),
    (
        "B-789SK",
        "B789",
        "Boeing 787-9 Dreamliner",
        "Sky Meridian",
        "3260",
        "A5",
        704.0,
    ),
];

type FlightRouteSeed = ((f64, f64), (f64, f64), &'static str);

const FLIGHT_ROUTES: [FlightRouteSeed; 8] = [
    ((37.62, -122.38), (51.47, -0.45), "United States"),
    ((35.55, 139.78), (1.36, 103.99), "Japan"),
    ((-33.94, 151.18), (-36.99, 174.79), "Australia"),
    ((-23.43, -46.47), (38.77, -9.13), "Brazil"),
    ((50.04, 8.56), (25.25, 55.36), "Germany"),
    ((6.58, 3.32), (-26.13, 28.24), "Nigeria"),
    ((40.64, -73.78), (19.44, -99.07), "United States"),
    ((22.31, 113.92), (28.56, 77.10), "China"),
];

#[derive(Clone, Copy)]
struct FlightRoute {
    start: crate::orbit::Vec3,
    end: crate::orbit::Vec3,
    angle: f64,
    inv_sine: f64,
    country: &'static str,
}

impl FlightRoute {
    fn from_seed(((lat, lon), (dest_lat, dest_lon), country): FlightRouteSeed) -> Self {
        use crate::orbit::{direction, dot};
        let start = direction(lat, lon);
        let end = direction(dest_lat, dest_lon);
        let angle = dot(start, end).clamp(-1., 1.).acos();
        Self {
            start,
            end,
            angle,
            inv_sine: 1. / angle.sin(),
            country,
        }
    }

    fn position(self, fraction: f64) -> crate::orbit::Vec3 {
        use crate::orbit::{add, scale};
        scale(
            add(
                scale(self.start, ((1. - fraction) * self.angle).sin()),
                scale(self.end, (fraction * self.angle).sin()),
            ),
            self.inv_sine,
        )
    }
}

fn flight_routes() -> &'static [FlightRoute; 8] {
    static ROUTES: std::sync::OnceLock<[FlightRoute; 8]> = std::sync::OnceLock::new();
    ROUTES.get_or_init(|| FLIGHT_ROUTES.map(FlightRoute::from_seed))
}

fn aircraft_template(i: usize) -> Aircraft {
    let (registration, aircraft_type, description, operator, squawk, category, baro_rate) =
        AIRCRAFT_PROFILES[i % AIRCRAFT_PROFILES.len()];
    Aircraft {
        icao: format!("{:06X}", 0xF00000 + i),
        country: flight_routes()[i % FLIGHT_ROUTES.len()].country.into(),
        altitude_m: Some(10100. + i as f64 * 27.),
        on_ground: Some(false),
        registration: registration.into(),
        aircraft_type: aircraft_type.into(),
        description: description.into(),
        operator: operator.into(),
        squawk: squawk.into(),
        baro_rate_fpm: Some(baro_rate),
        category: category.into(),
        ..Aircraft::default()
    }
}

// Recycle strings only after all snapshots release a profile. Extra held
// frames own their profiles without growing the pool.
const DEMO_FLEET: usize = 36;
const PROFILES_PER_AIRCRAFT: usize = 8;
type Profiles = [Vec<Arc<Aircraft>>; DEMO_FLEET];

fn flight_profile(profiles: &mut Profiles, i: usize, heading: f64, speed: f64) -> Arc<Aircraft> {
    if let Some(pool) = profiles.get_mut(i) {
        for profile in pool.iter_mut() {
            if profile.heading == Some(heading) && profile.speed_ms == Some(speed) {
                return Arc::clone(profile);
            }
            if let Some(aircraft) = Arc::get_mut(profile) {
                aircraft.heading = Some(heading);
                aircraft.speed_ms = Some(speed);
                return Arc::clone(profile);
            }
        }
    }
    let profile = Arc::new(Aircraft {
        heading: Some(heading),
        speed_ms: Some(speed),
        ..aircraft_template(i)
    });
    if let Some(pool) = profiles.get_mut(i)
        && pool.len() < PROFILES_PER_AIRCRAFT
    {
        pool.push(Arc::clone(&profile));
    }
    profile
}

pub fn flights(seed: u64, tick: u64, count: usize) -> Vec<Point> {
    use crate::orbit::{direction, dot};
    // The fixed route endpoints, angles and divisors are shared across ticks.
    let routes = flight_routes();
    static PROFILES: OnceLock<Mutex<Profiles>> = OnceLock::new();
    let mut profiles = PROFILES
        .get_or_init(|| Mutex::new(std::array::from_fn(|_| Vec::new())))
        .lock()
        .expect("demo aircraft profiles");
    (0..count)
        .map(|i| {
            let route = routes[i % routes.len()];
            let t = ((seed % 97) as f64 / 97. + i as f64 * 0.618 + tick as f64 / 24000.).fract();
            let xyz = route.position(t);
            let lat = xyz[2].asin().to_degrees();
            let lon = xyz[1].atan2(xyz[0]).to_degrees();
            let east = direction(0., lon + 90.);
            let north = crate::orbit::cross(xyz, east);
            let heading = dot(route.end, east)
                .atan2(dot(route.end, north))
                .to_degrees()
                .rem_euclid(360.);
            let value = 218. + ((seed.wrapping_add(i as u64 * 13)) % 34) as f64;
            let label = ["CCA", "NEX", "ARG", "VTR", "AER", "SKY"][i % 6];
            Point {
                lat,
                lon,
                label: format!("{label}{}", 201 + i * 11),
                value,
                aircraft: Some(flight_profile(&mut profiles, i, heading, value)),
                ..Point::default()
            }
        })
        .collect()
}

type QuakeSeed = (
    &'static str,
    &'static str,
    &'static str,
    f64,
    f64,
    f64,
    f64,
    &'static str,
    bool,
);
type VolcanoSeed = (
    &'static str,
    &'static str,
    f64,
    f64,
    f64,
    &'static str,
    &'static str,
    &'static str,
);
type SubmarineSeed = (
    &'static str,
    &'static str,
    f64,
    f64,
    f64,
    bool,
    &'static str,
);
type PlateSeed = (
    &'static str,
    &'static str,
    f64,
    f64,
    &'static str,
    f64,
    &'static str,
);

const DEMO_QUAKES: &[QuakeSeed] = &[
    (
        "DEMO-Q01",
        "Alaska Peninsula",
        "North Pacific rim",
        56.1,
        -158.4,
        6.8,
        32.0,
        "Pacific Plate / North American Plate",
        true,
    ),
    (
        "DEMO-Q02",
        "Kuril Islands",
        "Northwest Pacific rim",
        46.2,
        151.7,
        7.2,
        48.0,
        "Pacific Plate / Okhotsk Plate",
        true,
    ),
    (
        "DEMO-Q03",
        "Offshore Honshu",
        "Japan trench",
        38.4,
        142.1,
        6.9,
        29.0,
        "Pacific Plate / Okhotsk Plate",
        true,
    ),
    (
        "DEMO-Q04",
        "Eastern Taiwan",
        "Philippine Sea boundary",
        23.8,
        121.6,
        5.8,
        18.0,
        "Philippine Sea Plate / Eurasian Plate",
        false,
    ),
    (
        "DEMO-Q05",
        "Luzon",
        "Manila trench",
        15.2,
        120.6,
        5.4,
        64.0,
        "Sunda Plate / Philippine Sea Plate",
        false,
    ),
    (
        "DEMO-Q06",
        "Solomon Islands",
        "Southwest Pacific rim",
        -8.1,
        157.4,
        6.4,
        35.0,
        "Pacific Plate / Australian Plate",
        true,
    ),
    (
        "DEMO-Q07",
        "Central Chile",
        "Peru-Chile trench",
        -31.7,
        -71.5,
        6.7,
        23.0,
        "Nazca Plate / South American Plate",
        true,
    ),
    (
        "DEMO-Q08",
        "Southern Peru",
        "Peru-Chile trench",
        -15.7,
        -74.8,
        5.9,
        55.0,
        "Nazca Plate / South American Plate",
        false,
    ),
    (
        "DEMO-Q09",
        "Guerrero Mexico",
        "Middle America trench",
        16.4,
        -98.7,
        5.6,
        32.0,
        "Cocos Plate / North American Plate",
        false,
    ),
    (
        "DEMO-Q10",
        "Cascadia margin",
        "Pacific Northwest",
        44.5,
        -126.8,
        4.8,
        18.0,
        "Juan de Fuca Plate / North American Plate",
        false,
    ),
    (
        "DEMO-Q11",
        "Tonga deep slab",
        "Southwest Pacific rim",
        -21.4,
        -174.9,
        6.1,
        520.0,
        "Pacific Plate / Australian Plate",
        false,
    ),
    (
        "DEMO-Q12",
        "Kermadec Islands",
        "Southwest Pacific rim",
        -29.5,
        -177.2,
        6.0,
        92.0,
        "Pacific Plate / Australian Plate",
        false,
    ),
    (
        "DEMO-Q13",
        "Central Nepal",
        "Himalayan front",
        28.2,
        84.7,
        5.7,
        18.0,
        "Indian Plate / Eurasian Plate",
        false,
    ),
    (
        "DEMO-Q14",
        "Pamir Mountains",
        "Alpine-Himalayan belt",
        38.4,
        73.2,
        5.1,
        112.0,
        "Indian Plate / Eurasian Plate",
        false,
    ),
    (
        "DEMO-Q15",
        "Eastern Anatolia",
        "Alpine-Himalayan belt",
        38.7,
        43.3,
        4.9,
        14.0,
        "Arabian Plate / Eurasian Plate",
        false,
    ),
    (
        "DEMO-Q16",
        "Central Apennines",
        "Alpine belt",
        42.7,
        13.1,
        3.9,
        10.0,
        "African Plate / Eurasian Plate",
        false,
    ),
    (
        "DEMO-Q17",
        "Azores triple junction",
        "Mid-Atlantic Ridge",
        37.1,
        -32.4,
        4.6,
        12.0,
        "North American Plate / Eurasian Plate / African Plate",
        false,
    ),
    (
        "DEMO-Q18",
        "Equatorial Atlantic",
        "Mid-Atlantic Ridge",
        0.8,
        -25.6,
        3.4,
        8.0,
        "South American Plate / African Plate",
        false,
    ),
];

const DEMO_VOLCANOES: &[VolcanoSeed] = &[
    (
        "Kilauea",
        "Hawaii United States",
        19.406,
        -155.283,
        2.5,
        "ORANGE",
        "Pacific Plate",
        "summit lava lake and sustained sulfur dioxide emissions",
    ),
    (
        "Etna",
        "Sicily Italy",
        37.748,
        14.999,
        3.0,
        "ORANGE",
        "African Plate / Eurasian Plate",
        "Strombolian bursts at southeast crater",
    ),
    (
        "Sakurajima",
        "Kyushu Japan",
        31.585,
        130.657,
        2.2,
        "ORANGE",
        "Philippine Sea Plate / Eurasian Plate",
        "vulcanian ash plumes from Showa crater",
    ),
    (
        "Stromboli",
        "Aeolian Islands Italy",
        38.789,
        15.213,
        1.4,
        "YELLOW",
        "African Plate / Eurasian Plate",
        "persistent Strombolian explosions",
    ),
    (
        "Popocatepetl",
        "Central Mexico",
        19.023,
        -98.622,
        4.5,
        "YELLOW",
        "Cocos Plate / North American Plate",
        "steam and ash exhalations with crater incandescence",
    ),
    (
        "Krakatau",
        "Sunda Strait Indonesia",
        -6.102,
        105.423,
        2.8,
        "ORANGE",
        "Sunda Plate / Australian Plate",
        "intermittent ash plumes and thermal anomaly",
    ),
    (
        "Yasur",
        "Tanna Island Vanuatu",
        -19.532,
        169.447,
        1.5,
        "ORANGE",
        "Australian Plate / Pacific Plate",
        "continuous Strombolian activity",
    ),
    (
        "Great Sitkin",
        "Aleutian Islands Alaska",
        52.076,
        -176.111,
        3.5,
        "YELLOW",
        "Pacific Plate / North American Plate",
        "slow lava dome growth",
    ),
    (
        "Merapi",
        "Java Indonesia",
        -7.541,
        110.446,
        2.0,
        "ORANGE",
        "Sunda Plate / Australian Plate",
        "dome collapse pyroclastic flows",
    ),
    (
        "Mount Erebus",
        "Ross Island Antarctica",
        -77.530,
        167.170,
        1.2,
        "GREEN",
        "Antarctic Plate",
        "persistent phonolite lava lake",
    ),
];

const DEMO_SUBMARINE: &[SubmarineSeed] = &[
    (
        "Axial Seamount",
        "Juan de Fuca Ridge",
        45.950,
        -130.000,
        1.4,
        true,
        "hydrothermal vents and an inflationary earthquake swarm",
    ),
    (
        "Hunga Tonga",
        "Tonga arc",
        -20.536,
        -175.382,
        0.15,
        true,
        "post-eruption acoustic swarm near the caldera rim",
    ),
    (
        "Pelorus Reef",
        "Coral Sea",
        -18.500,
        147.800,
        0.70,
        false,
        "isolated hydroacoustic detections along the reef slope",
    ),
    (
        "Kamaehuakanaloa",
        "Hawaiian hotspot",
        18.920,
        -155.270,
        0.97,
        true,
        "deep summit swarm and active hydrothermal plumes",
    ),
    (
        "Kick 'em Jenny",
        "Lesser Antilles arc",
        12.300,
        -61.640,
        0.18,
        true,
        "repeating submarine explosions and gas plumes",
    ),
    (
        "Kavachi",
        "Solomon Islands arc",
        -8.990,
        157.970,
        0.02,
        false,
        "ephemeral island eruptions and discolored water",
    ),
    (
        "Marsili",
        "Tyrrhenian Sea",
        39.250,
        14.400,
        0.45,
        false,
        "broad hydrothermal field on the seamount crest",
    ),
    (
        "Brothers Volcano",
        "Kermadec arc",
        -34.875,
        179.075,
        1.20,
        true,
        "caldera floor vents with an intermittent microearthquake swarm",
    ),
];

const DEMO_PLATE_SHIFTS: &[PlateSeed] = &[
    (
        "San Andreas Fault",
        "California",
        35.7,
        -120.4,
        "Pacific Plate / North American Plate",
        34.0,
        "locked transform segment accumulating right-lateral strain",
    ),
    (
        "Cascadia Subduction Zone",
        "Pacific Northwest",
        44.8,
        -125.5,
        "Juan de Fuca Plate / North American Plate",
        35.0,
        "megathrust convergence with geodetic coupling",
    ),
    (
        "Alpine Fault",
        "South Island New Zealand",
        -43.5,
        170.2,
        "Pacific Plate / Australian Plate",
        30.0,
        "fast oblique transform loading",
    ),
    (
        "North Anatolian Fault",
        "Türkiye",
        40.8,
        35.8,
        "Anatolian Plate / Eurasian Plate",
        20.0,
        "right-lateral strain transfer",
    ),
    (
        "Dead Sea Transform",
        "Levant",
        31.5,
        35.5,
        "Arabian Plate / African Plate",
        5.0,
        "slow left-lateral strain accumulation",
    ),
    (
        "Mid-Atlantic Ridge",
        "Equatorial Atlantic",
        0.7,
        -27.0,
        "South American Plate / African Plate",
        25.0,
        "seafloor spreading and normal-fault strain release",
    ),
    (
        "East African Rift",
        "Kenya Rift",
        -2.8,
        36.1,
        "Nubian Plate / Somalian Plate",
        6.0,
        "continental extension measured by geodesy",
    ),
    (
        "Himalayan Front",
        "Nepal Himalaya",
        27.9,
        86.7,
        "Indian Plate / Eurasian Plate",
        18.0,
        "convergence partitioned onto the Main Himalayan Thrust",
    ),
];

pub fn seismology(s: &mut Snapshot, seed: u64, tick: u64) {
    let report = seismic_report(seed, tick);
    s.lines.push(format!(
        "SEISMIC {} EVENTS / {} TSUNAMI ALERTS",
        report.events.len(),
        report.tsunami_alerts
    ));
    s.seismic = Some(report.into());
}

fn seismic_report(seed: u64, tick: u64) -> SeismicReport {
    let phase = ((seed % 360) as f64 + tick as f64 / 30.0).to_radians();
    let observed = demo_epoch(tick);
    let mut events = Vec::with_capacity(
        DEMO_QUAKES.len() + DEMO_VOLCANOES.len() + DEMO_SUBMARINE.len() + DEMO_PLATE_SHIFTS.len(),
    );
    events.extend(
        DEMO_QUAKES
            .iter()
            .enumerate()
            .map(|(i, q)| quake_event(q, i, phase, observed)),
    );
    events.extend(
        DEMO_VOLCANOES
            .iter()
            .enumerate()
            .map(|(i, v)| volcano_event(v, i, phase, observed)),
    );
    events.extend(
        DEMO_SUBMARINE
            .iter()
            .enumerate()
            .map(|(i, v)| submarine_event(v, i, phase, observed)),
    );
    events.extend(
        DEMO_PLATE_SHIFTS
            .iter()
            .enumerate()
            .map(|(i, p)| plate_event(p, i, phase, observed)),
    );
    summarize_seismic(events)
}

fn demo_plate(lat: f64, lon: f64, fallback: &str) -> (String, f64) {
    crate::seismology::plates::nearest_boundary(lat, lon, 9.0)
        .map(|(tag, vel, _)| (tag, vel))
        .unwrap_or_else(|| (fallback.into(), 0.0))
}

fn quake_event(seed: &QuakeSeed, index: usize, phase: f64, observed: u64) -> SeismicEvent {
    let &(id, name, region, lat, lon, magnitude, depth_km, plate, tsunami) = seed;
    let wave = (phase + index as f64 * 0.73).sin();
    let magnitude = (magnitude + wave * 0.08).clamp(3.4, 7.2);
    let (plate, slip_mm_yr) = demo_plate(lat, lon, plate);
    let alert = if tsunami {
        "TSUNAMI"
    } else if magnitude >= 6.0 {
        "RED"
    } else if magnitude >= 5.0 {
        "ORANGE"
    } else {
        "YELLOW"
    };
    SeismicEvent {
        id: id.into(),
        kind: SeismicKind::Earthquake,
        name: name.into(),
        region: region.into(),
        lat: lat + wave * 0.03,
        lon: lon - wave * 0.04,
        magnitude,
        depth_km: (depth_km + wave * 1.5).clamp(8.0, 520.0),
        plate,
        slip_mm_yr,
        alert: alert.into(),
        tsunami,
        detail: format!("rupture within the {region} seismic belt"),
        observed: observed.saturating_sub(index as u64 * 97),
        source: "DEMO USGS".into(),
    }
}

fn volcano_event(seed: &VolcanoSeed, index: usize, phase: f64, observed: u64) -> SeismicEvent {
    let &(name, region, lat, lon, depth_km, alert, plate, detail) = seed;
    let wave = (phase * 0.7 + index as f64).cos();
    let (plate, slip_mm_yr) = demo_plate(lat, lon, plate);
    SeismicEvent {
        id: format!("DEMO-V{index:02}"),
        kind: SeismicKind::Volcano,
        name: name.into(),
        region: region.into(),
        lat: lat + wave * 0.01,
        lon,
        magnitude: (1.4 + depth_km * 0.35 + wave * 0.15).clamp(0.8, 3.2),
        depth_km,
        plate,
        slip_mm_yr,
        alert: alert.into(),
        tsunami: false,
        detail: detail.into(),
        observed: observed.saturating_sub(index as u64 * 41),
        source: "DEMO GVP".into(),
    }
}

fn submarine_event(seed: &SubmarineSeed, index: usize, phase: f64, observed: u64) -> SeismicEvent {
    let &(name, region, lat, lon, depth_km, swarm, detail) = seed;
    let wave = (phase + index as f64 * 1.31).sin();
    let state = if swarm { "swarm active" } else { "swarm quiet" };
    let (plate, slip_mm_yr) = demo_plate(lat, lon, region);
    SeismicEvent {
        id: format!("DEMO-U{index:02}"),
        kind: SeismicKind::SubmarineVolcano,
        name: name.into(),
        region: region.into(),
        lat,
        lon: lon + wave * 0.02,
        magnitude: (2.6 + index as f64 * 0.13 + wave * 0.2).clamp(2.2, 4.1),
        depth_km,
        plate,
        slip_mm_yr,
        alert: if swarm {
            "SWARM".into()
        } else {
            "VENTING".into()
        },
        tsunami: false,
        detail: format!("seafloor depth {depth_km:.2} km; {detail}; {state}"),
        observed: observed.saturating_sub(index as u64 * 53),
        source: "DEMO OOI".into(),
    }
}

fn plate_event(seed: &PlateSeed, index: usize, phase: f64, observed: u64) -> SeismicEvent {
    let &(name, region, lat, lon, plate, slip_mm_yr, detail) = seed;
    let wave = (phase * 0.4 + index as f64).cos();
    let (plate, _) = demo_plate(lat, lon, plate);
    let slip = slip_mm_yr + wave * 0.3;
    SeismicEvent {
        id: format!("DEMO-P{index:02}"),
        kind: SeismicKind::PlateShift,
        name: name.into(),
        region: region.into(),
        lat,
        lon,
        magnitude: (wave.abs() * 0.4).clamp(0.0, 0.4),
        depth_km: 12.0 + index as f64,
        plate,
        slip_mm_yr: slip,
        alert: "STRAIN".into(),
        tsunami: false,
        detail: format!("{detail}; modeled velocity {slip:.1} mm/yr"),
        observed: observed.saturating_sub(index as u64 * 29),
        source: "DEMO PB2002".into(),
    }
}

fn summarize_seismic(events: Vec<SeismicEvent>) -> SeismicReport {
    let mut report = SeismicReport::default();
    for event in events {
        match event.kind {
            SeismicKind::Earthquake => report.quake_count += 1,
            SeismicKind::Volcano => report.volcano_count += 1,
            SeismicKind::SubmarineVolcano => report.submarine_count += 1,
            SeismicKind::PlateShift => report.plate_shift_count += 1,
        }
        report.max_magnitude = report.max_magnitude.max(event.magnitude);
        report.tsunami_alerts += usize::from(event.tsunami);
        report.events.push(event);
    }
    report
}

struct CycloneSeed {
    id: &'static str,
    name: &'static str,
    basin: &'static str,
    category: &'static str,
    saffir_level: u8,
    lat: f64,
    lon: f64,
    wind_kt: f64,
    gust_kt: f64,
    pressure_mb: f64,
    heading_deg: f64,
    speed_kt: f64,
    region: &'static str,
    precip_mm_h: f64,
    curve: f64,
    steps: usize,
}

const DEMO_CYCLONES: &[CycloneSeed] = &[
    CycloneSeed {
        id: "AL092026",
        name: "Hurricane Vesper",
        basin: "Atlantic",
        category: "Category 4",
        saffir_level: 4,
        lat: 24.8,
        lon: -72.4,
        wind_kt: 125.0,
        gust_kt: 150.0,
        pressure_mb: 944.0,
        heading_deg: 315.0,
        speed_kt: 12.0,
        region: "Bahamas and western Atlantic",
        precip_mm_h: 18.0,
        curve: -7.0,
        steps: 13,
    },
    CycloneSeed {
        id: "EP112026",
        name: "Hurricane Solis",
        basin: "East Pacific",
        category: "Category 3",
        saffir_level: 3,
        lat: 18.4,
        lon: -108.2,
        wind_kt: 105.0,
        gust_kt: 125.0,
        pressure_mb: 960.0,
        heading_deg: 300.0,
        speed_kt: 11.0,
        region: "offshore Colima and Baja California",
        precip_mm_h: 15.0,
        curve: 6.0,
        steps: 12,
    },
    CycloneSeed {
        id: "WP172026",
        name: "Super Typhoon Kuroshio",
        basin: "West Pacific",
        category: "Category 5",
        saffir_level: 5,
        lat: 17.2,
        lon: 132.6,
        wind_kt: 145.0,
        gust_kt: 175.0,
        pressure_mb: 918.0,
        heading_deg: 285.0,
        speed_kt: 10.0,
        region: "Philippine Sea",
        precip_mm_h: 24.0,
        curve: 8.0,
        steps: 14,
    },
    CycloneSeed {
        id: "SH052026",
        name: "Tropical Cyclone Yani",
        basin: "South Pacific",
        category: "Category 2",
        saffir_level: 2,
        lat: -18.6,
        lon: -170.0,
        wind_kt: 90.0,
        gust_kt: 110.0,
        pressure_mb: 972.0,
        heading_deg: 135.0,
        speed_kt: 14.0,
        region: "Samoa and northern Tonga",
        precip_mm_h: 12.0,
        curve: -6.0,
        steps: 11,
    },
    CycloneSeed {
        id: "SI032026",
        name: "Cyclone Bertrand",
        basin: "South Indian",
        category: "Category 1",
        saffir_level: 1,
        lat: -15.2,
        lon: 74.8,
        wind_kt: 70.0,
        gust_kt: 85.0,
        pressure_mb: 984.0,
        heading_deg: 145.0,
        speed_kt: 9.0,
        region: "central South Indian Ocean",
        precip_mm_h: 10.0,
        curve: 5.0,
        steps: 10,
    },
    CycloneSeed {
        id: "NI022026",
        name: "Cyclone Arnab",
        basin: "North Indian",
        category: "Category 2",
        saffir_level: 2,
        lat: 16.8,
        lon: 87.5,
        wind_kt: 85.0,
        gust_kt: 105.0,
        pressure_mb: 976.0,
        heading_deg: 340.0,
        speed_kt: 8.0,
        region: "Bay of Bengal",
        precip_mm_h: 16.0,
        curve: -5.0,
        steps: 12,
    },
];

pub fn radar(s: &mut Snapshot, seed: u64, tick: u64) {
    let epoch = demo_epoch(tick);
    let phase = ((seed % 360) as f64 + tick as f64 / 30.0).to_radians();
    let cyclones: Vec<_> = DEMO_CYCLONES
        .iter()
        .enumerate()
        .map(|(i, c)| cyclone(c, i, phase, epoch))
        .collect();
    let global_grid = reflectivity_grid(&cyclones, seed, tick);
    let active_count = cyclones.len();
    s.lines
        .push(format!("RADAR {active_count} ACTIVE TROPICAL CYCLONES"));
    s.radar = Some(
        RadarReport {
            cyclones,
            active_count,
            global_grid,
            global_w: 64,
            global_h: 32,
            radar_stamp: epoch,
            radar_source: "DEMO GLOBAL DOPPLER COMPOSITE".into(),
        }
        .into(),
    );
}

fn cyclone(seed: &CycloneSeed, index: usize, phase: f64, epoch: u64) -> Cyclone {
    let wave = (phase + index as f64 * 0.67).sin();
    let lat = seed.lat + wave * 0.05;
    let lon = seed.lon - wave * 0.04;
    let heading = (seed.heading_deg + wave * 2.0).rem_euclid(360.0);
    let positions = storm_positions(seed, lat, lon, heading);
    let track = storm_track(seed, &positions, epoch);
    Cyclone {
        id: seed.id.into(),
        name: seed.name.into(),
        basin: seed.basin.into(),
        category: seed.category.into(),
        saffir_level: seed.saffir_level,
        lat,
        lon,
        wind_kt: seed.wind_kt,
        gust_kt: Some(seed.gust_kt),
        pressure_mb: Some(seed.pressure_mb),
        heading_deg: Some(heading),
        speed_kt: Some(seed.speed_kt),
        status: "ACTIVE".into(),
        alert: match seed.saffir_level {
            3..=5 => "RED",
            1..=2 => "ORANGE",
            _ => "YELLOW",
        }
        .into(),
        region: seed.region.into(),
        precip_mm_h: Some(seed.precip_mm_h),
        source: "DEMO NHC/EONET".into(),
        updated: demo_time(epoch),
        track,
        radar_grid: Vec::new(),
    }
}

fn storm_positions(seed: &CycloneSeed, lat: f64, lon: f64, heading: f64) -> Vec<(f64, f64)> {
    let mut positions = vec![(lat, lon)];
    let mut lat = lat;
    let mut lon = lon;
    let mut back_heading = heading;
    for _ in 1..seed.steps {
        back_heading += seed.curve;
        let travel_deg = seed.speed_kt * 0.1;
        lat -= back_heading.to_radians().cos() * travel_deg;
        let scale = lat.to_radians().cos().abs().clamp(0.35, 1.0);
        lon -= back_heading.to_radians().sin() * travel_deg / scale;
        lon = (lon + 180.0).rem_euclid(360.0) - 180.0;
        positions.push((lat, lon));
    }
    positions.reverse();
    positions
}

fn storm_track(seed: &CycloneSeed, positions: &[(f64, f64)], epoch: u64) -> Vec<StormPoint> {
    let len = positions.len();
    positions
        .iter()
        .enumerate()
        .map(|(i, &(lat, lon))| {
            let age = (len - 1 - i) as u64;
            let growth = (1.0 - age as f64 * 0.025).clamp(0.72, 1.0);
            StormPoint {
                lat,
                lon,
                wind_kt: (seed.wind_kt * growth / 5.0).round() * 5.0,
                pressure_mb: Some((seed.pressure_mb + age as f64 * 2.5).min(1010.0)),
                time: demo_time(epoch.saturating_sub(age * 6 * 3600)),
            }
        })
        .collect()
}

fn reflectivity_grid(cyclones: &[Cyclone], seed: u64, tick: u64) -> Vec<u8> {
    let phase = tick as f64 / 180.0;
    let mut grid = Vec::with_capacity(64 * 32);
    for y in 0..32 {
        let lat = 90.0 - (y as f64 + 0.5) * 180.0 / 32.0;
        for x in 0..64 {
            let lon = -180.0 + (x as f64 + 0.5) * 360.0 / 64.0;
            let noise = grid_noise(x, y, seed ^ (tick / 30)) * 18.0;
            let itcz = 22.0 * (-((lat + 4.0) / 13.0).powi(2)).exp();
            let mut value = 8.0 + noise + itcz;
            for cyclone in cyclones {
                value += storm_echo(cyclone, lat, lon, phase);
            }
            grid.push(value.round().clamp(0.0, 255.0) as u8);
        }
    }
    grid
}

fn storm_echo(cyclone: &Cyclone, lat: f64, lon: f64, phase: f64) -> f64 {
    let dx = lon_delta(lon, cyclone.lon) * lat.to_radians().cos().abs().max(0.35);
    let dy = lat - cyclone.lat;
    let distance = (dx * dx + dy * dy).sqrt();
    if distance > 18.0 {
        return 0.0;
    }
    let core = (1.0 - distance / 18.0).max(0.0);
    let angle = dy.atan2(dx) + distance * 0.48 - phase;
    let bands = 0.5 + 0.5 * (angle * 2.0).sin();
    let intensity = cyclone.wind_kt / 145.0;
    intensity * (core.powi(2) * 145.0 + core * bands * 58.0)
}

fn lon_delta(a: f64, b: f64) -> f64 {
    (a - b + 180.0).rem_euclid(360.0) - 180.0
}

fn grid_noise(x: usize, y: usize, seed: u64) -> f64 {
    let mut z = seed
        .wrapping_add((x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add((y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) % 1000) as f64 / 1000.0
}

fn demo_epoch(tick: u64) -> u64 {
    1_797_292_800u64.saturating_add(tick / 30)
}

fn demo_time(timestamp: u64) -> String {
    sgp4::chrono::DateTime::from_timestamp(timestamp as i64, 0)
        .map(|time| time.format("%Y-%m-%dT%H:%MZ").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_frames_cannot_expand_the_profile_pool_past_eight() {
        let mut profiles: Profiles = std::array::from_fn(|_| Vec::new());
        let held: Vec<_> = (0..12)
            .map(|i| flight_profile(&mut profiles, 0, f64::from(i), 225.))
            .collect();
        assert_eq!(profiles[0].len(), 8);
        assert_eq!(held[0].heading, Some(0.));
        assert_eq!(held[11].heading, Some(11.));
    }

    #[test]
    fn released_flight_profiles_reuse_strings_without_changing_held_frames() {
        let mut profiles: Profiles = std::array::from_fn(|_| Vec::new());
        let held = flight_profile(&mut profiles, 0, 45., 225.);
        let other = flight_profile(&mut profiles, 0, 90., 227.);
        let registration = other.registration.as_ptr();
        drop(other);
        let next = flight_profile(&mut profiles, 0, 180., 228.);
        assert_eq!(next.registration.as_ptr(), registration);
        assert_eq!(held.heading, Some(45.));
        assert_eq!(next.heading, Some(180.));
        assert_eq!(next.speed_ms, Some(228.));
    }

    #[test]
    fn demo_flights_include_realistic_aircraft_details() {
        let points = flights(7, 300, 8);
        assert_eq!(points.len(), 8);
        let aircraft: Vec<_> = points
            .iter()
            .map(|point| point.aircraft.as_ref().unwrap())
            .collect();
        for required in ["N738CC", "G-NEXA", "JA809A"] {
            assert!(aircraft.iter().any(|a| a.registration == required));
        }
        for required in ["B738", "A359", "B77W", "A321", "C17", "B789"] {
            assert!(aircraft.iter().any(|a| a.aircraft_type == required));
        }
        for required in ["1200", "2411", "4520"] {
            assert!(aircraft.iter().any(|a| a.squawk == required));
        }
        assert!(aircraft.iter().all(|a| !a.operator.is_empty()));
        assert!(aircraft.iter().all(|a| !a.category.is_empty()));
        assert!(aircraft.iter().any(|a| a.baro_rate_fpm.unwrap() > 0.0));
        assert!(aircraft.iter().any(|a| a.baro_rate_fpm.unwrap() < 0.0));
    }

    #[test]
    fn seismic_demo_is_deterministic_and_covers_all_categories() {
        let mut first = Snapshot::default();
        let mut second = Snapshot::default();
        seismology(&mut first, 42, 300);
        seismology(&mut second, 42, 300);
        let first = first.seismic.unwrap();
        let second = second.seismic.unwrap();
        assert_eq!(
            serde_json::to_value(first.as_ref()).unwrap(),
            serde_json::to_value(second.as_ref()).unwrap()
        );
        assert_eq!(first.quake_count, 18);
        assert_eq!(first.volcano_count, 10);
        assert_eq!(first.submarine_count, 8);
        assert_eq!(first.plate_shift_count, 8);
        assert_eq!(first.events.len(), 44);
        assert!(first.max_magnitude >= 7.1 && first.max_magnitude <= 7.2);
        assert!(first.tsunami_alerts >= 4);
        assert!(first.events.iter().any(|e| e.name == "Kilauea"));
        assert!(first.events.iter().any(|e| e.name == "Mount Erebus"));
        assert!(first.events.iter().any(|e| e.name == "Axial Seamount"));
        assert!(
            first
                .events
                .iter()
                .any(|e| e.kind == SeismicKind::SubmarineVolcano
                    && e.detail.contains("swarm active"))
        );
        assert!(
            first
                .events
                .iter()
                .any(|e| e.kind == SeismicKind::PlateShift
                    && (e.plate.contains("PA") || e.plate.contains("NA"))
                    && (e.plate.contains("SUB")
                        || e.plate.contains("DIV")
                        || e.plate.contains("TRF")))
        );
    }

    #[test]
    fn radar_demo_is_deterministic_with_curved_tracks_and_grid() {
        let mut first = Snapshot::default();
        let mut second = Snapshot::default();
        radar(&mut first, 42, 300);
        radar(&mut second, 42, 300);
        let first = first.radar.unwrap();
        let second = second.radar.unwrap();
        assert_eq!(
            serde_json::to_value(first.as_ref()).unwrap(),
            serde_json::to_value(second.as_ref()).unwrap()
        );
        assert_eq!(first.active_count, 6);
        assert_eq!(first.cyclones.len(), 6);
        assert_eq!(first.global_w, 64);
        assert_eq!(first.global_h, 32);
        assert_eq!(first.global_grid.len(), 64 * 32);
        assert!(first.global_grid.iter().any(|value| *value > 100));
        for required in [
            ("Hurricane Vesper", 125.0, 944.0),
            ("Super Typhoon Kuroshio", 145.0, 918.0),
            ("Tropical Cyclone Yani", 90.0, 972.0),
            ("Cyclone Bertrand", 70.0, 984.0),
            ("Hurricane Solis", 105.0, 960.0),
            ("Cyclone Arnab", 85.0, 976.0),
        ] {
            let cyclone = first
                .cyclones
                .iter()
                .find(|cyclone| cyclone.name == required.0)
                .unwrap();
            assert_eq!(cyclone.wind_kt, required.1);
            assert_eq!(cyclone.pressure_mb, Some(required.2));
            assert!((10..=14).contains(&cyclone.track.len()));
            assert!(cyclone.heading_deg.is_some());
            assert!(cyclone.speed_kt.is_some());
        }
    }
}

#[cfg(test)]
mod shared_report_tests {
    use super::*;

    #[test]
    fn synthetic_snapshots_share_the_same_report_without_changing_data() {
        let mut a = Snapshot::default();
        let mut b = Snapshot::default();
        threats(&mut a);
        threats(&mut b);
        let (a, b) = (a.threats.unwrap(), b.threats.unwrap());
        assert!(std::sync::Arc::ptr_eq(&a, &b));
        let original = serde_json::to_value(threat_fixture()).unwrap();
        assert_eq!(serde_json::to_value(&*a).unwrap(), original);
    }
}

#[cfg(test)]
mod flight_route_tests {
    use super::*;

    #[test]
    fn cached_route_positions_match_the_previous_geometry() {
        use crate::orbit::{add, direction, dot, scale};
        for (i, ((lat, lon), (dest_lat, dest_lon), country)) in
            FLIGHT_ROUTES.into_iter().enumerate()
        {
            let a = direction(lat, lon);
            let b = direction(dest_lat, dest_lon);
            let distance = dot(a, b).clamp(-1., 1.).acos();
            let route = flight_routes()[i];
            assert_eq!(route.country, country);
            for t in [0.0, 0.125, 0.5, 0.875, 1.0] {
                let expected = scale(
                    add(
                        scale(a, ((1. - t) * distance).sin()),
                        scale(b, (t * distance).sin()),
                    ),
                    1. / distance.sin(),
                );
                assert_eq!(route.position(t), expected);
            }
        }
    }

    #[test]
    #[ignore = "local route-geometry microbenchmark"]
    fn compare_static_route_basis() {
        use std::{hint::black_box, time::Instant};
        let routes = flight_routes();
        for old in [true, false, false, true, false, true, true, false] {
            let start = Instant::now();
            for i in 0..200_000 {
                let route_index = black_box(i % FLIGHT_ROUTES.len());
                let seeded = if old {
                    FlightRoute::from_seed(black_box(FLIGHT_ROUTES[route_index]))
                } else {
                    routes[route_index]
                };
                black_box(seeded.position(black_box((i % 1000) as f64 / 1000.)));
            }
            println!(
                "old={old}, {} ns/point",
                start.elapsed().as_nanos() / 200_000
            );
        }
    }
}
