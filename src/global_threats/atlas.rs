//! Country bounding boxes and internal geo-region atlas for Geo-Relief.
//!
//! Covers top high-volume NetAPI countries with real regional coordinates and falls back
//! cleanly to dynamic cardinal regions around any ISO-3166 centroid from `assets/countries.txt`.
use super::borders::{self, BorderRing};
use crate::{model::ThreatIp, opsec::sim::mix64};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct GeoRegion {
    pub code: &'static str,
    pub name: &'static str,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Debug)]
pub struct CountrySpec {
    pub code: String,
    pub name: String,
    pub lat_min: f64,
    pub lat_max: f64,
    pub lon_min: f64,
    pub lon_max: f64,
    pub regions: Vec<GeoRegion>,
}

struct StaticCountry {
    code: &'static str,
    name: &'static str,
    bbox: [f64; 4], // [lat_min, lat_max, lon_min, lon_max]
    regions: &'static [GeoRegion],
}

const fn reg(code: &'static str, name: &'static str, lat: f64, lon: f64) -> GeoRegion {
    GeoRegion {
        code,
        name,
        lat,
        lon,
    }
}

const ATLAS: &[StaticCountry] = &[
    StaticCountry {
        code: "US",
        name: "UNITED STATES",
        bbox: [24.0, 50.0, -126.0, -66.0],
        regions: &[
            reg("US-WEST", "California / Bay", 36.8, -120.4),
            reg("US-NW", "Pacific Northwest", 46.8, -121.5),
            reg("US-MTN", "Mountain West", 39.7, -105.0),
            reg("US-CENT", "Central / Dallas", 33.4, -96.8),
            reg("US-MW", "Midwest / Chicago", 41.9, -87.6),
            reg("US-EAST", "East / Ashburn-NY", 39.4, -76.6),
            reg("US-SE", "Southeast / Miami", 28.5, -81.4),
        ],
    },
    StaticCountry {
        code: "UA",
        name: "UKRAINE",
        bbox: [44.2, 52.5, 22.0, 40.5],
        regions: &[
            reg("UA-KYIV", "Kyiv Metro", 50.45, 30.52),
            reg("UA-WEST", "Lviv / West", 49.84, 24.03),
            reg("UA-EAST", "Kharkiv / East", 49.99, 36.23),
            reg("UA-SOUTH", "Odesa / Black Sea", 46.48, 30.72),
            reg("UA-CENT", "Dnipro / Central", 48.46, 35.04),
        ],
    },
    StaticCountry {
        code: "CN",
        name: "CHINA",
        bbox: [18.0, 53.5, 73.5, 135.0],
        regions: &[
            reg("CN-NORTH", "Beijing / Tianjin", 39.90, 116.40),
            reg("CN-EAST", "Shanghai / Yangtze", 31.23, 121.47),
            reg("CN-SOUTH", "Shenzhen / Pearl", 22.54, 114.06),
            reg("CN-SW", "Chengdu / Sichuan", 30.57, 104.06),
            reg("CN-CENT", "Wuhan / Central", 30.59, 114.30),
            reg("CN-NE", "Shenyang / NE", 41.80, 123.43),
        ],
    },
    StaticCountry {
        code: "AR",
        name: "ARGENTINA",
        bbox: [-55.2, -21.8, -73.5, -53.6],
        regions: &[
            reg("AR-BA", "Buenos Aires", -34.60, -58.38),
            reg("AR-CENT", "Cordoba / Central", -31.42, -64.18),
            reg("AR-EAST", "Rosario / Parana", -32.95, -60.64),
            reg("AR-WEST", "Mendoza / Andes", -32.89, -68.84),
            reg("AR-SOUTH", "Patagonia / South", -45.86, -67.50),
        ],
    },
    StaticCountry {
        code: "IN",
        name: "INDIA",
        bbox: [7.5, 35.5, 68.0, 97.5],
        regions: &[
            reg("IN-NORTH", "Delhi NCR / North", 28.61, 77.21),
            reg("IN-WEST", "Mumbai / Pune", 19.08, 72.88),
            reg("IN-SOUTH", "Bengaluru / Deccan", 12.97, 77.59),
            reg("IN-SE", "Chennai / Hyd", 15.20, 79.40),
            reg("IN-EAST", "Kolkata / Bengal", 22.57, 88.36),
        ],
    },
    StaticCountry {
        code: "RU",
        name: "RUSSIA",
        bbox: [41.5, 73.0, 28.0, 165.0],
        regions: &[
            reg("RU-MSK", "Moscow / Central", 55.75, 37.62),
            reg("RU-NW", "St Petersburg / NW", 59.93, 30.33),
            reg("RU-URAL", "Yekaterinburg", 56.84, 60.61),
            reg("RU-SIB", "Novosibirsk / Sib", 55.01, 82.93),
            reg("RU-FE", "Vladivostok / FE", 43.12, 131.89),
        ],
    },
    StaticCountry {
        code: "GB",
        name: "UNITED KINGDOM",
        bbox: [49.8, 59.2, -8.2, 2.0],
        regions: &[
            reg("GB-LON", "London / SE", 51.51, -0.13),
            reg("GB-NW", "Manchester / NW", 53.48, -2.24),
            reg("GB-SCOT", "Edinburgh / Scot", 55.95, -3.19),
            reg("GB-MID", "Birmingham / Mid", 52.49, -1.89),
            reg("GB-SW", "Bristol / SW", 51.45, -2.59),
        ],
    },
    StaticCountry {
        code: "BR",
        name: "BRAZIL",
        bbox: [-34.0, 5.5, -74.0, -34.5],
        regions: &[
            reg("BR-SP", "Sao Paulo / SE", -23.55, -46.63),
            reg("BR-RJ", "Rio / Coast", -22.91, -43.17),
            reg("BR-CENT", "Brasilia / Cent", -15.79, -47.88),
            reg("BR-NE", "Recife / Fortaleza", -7.10, -36.50),
            reg("BR-SOUTH", "Porto Alegre / S", -30.03, -51.23),
        ],
    },
    StaticCountry {
        code: "ID",
        name: "INDONESIA",
        bbox: [-11.0, 6.2, 95.0, 141.0],
        regions: &[
            reg("ID-JKT", "Jakarta / W-Java", -6.21, 106.85),
            reg("ID-SUB", "Surabaya / E-Java", -7.25, 112.75),
            reg("ID-SUM", "Medan / Sumatra", 3.59, 98.67),
            reg("ID-SUL", "Makassar / Sulaw", -5.14, 119.43),
            reg("ID-BALI", "Denpasar / Bali", -8.65, 115.22),
        ],
    },
    StaticCountry {
        code: "KR",
        name: "SOUTH KOREA",
        bbox: [33.0, 38.8, 124.5, 130.5],
        regions: &[
            reg("KR-SEL", "Seoul / Gyeonggi", 37.56, 126.98),
            reg("KR-PUS", "Busan / SE Coast", 35.18, 129.08),
            reg("KR-ICN", "Incheon / West", 37.46, 126.71),
            reg("KR-TAE", "Daegu / Gyeongsang", 35.87, 128.60),
            reg("KR-CJJ", "Daejeon / Central", 36.35, 127.38),
        ],
    },
    StaticCountry {
        code: "VN",
        name: "VIETNAM",
        bbox: [8.4, 23.5, 102.0, 109.8],
        regions: &[
            reg("VN-HAN", "Hanoi / Red River", 21.03, 105.85),
            reg("VN-SGN", "Ho Chi Minh / S", 10.82, 106.63),
            reg("VN-DAD", "Da Nang / Central", 16.05, 108.20),
            reg("VN-HPH", "Hai Phong / NE", 20.84, 106.69),
            reg("VN-VCA", "Can Tho / Mekong", 10.04, 105.75),
        ],
    },
    StaticCountry {
        code: "DE",
        name: "GERMANY",
        bbox: [47.2, 55.2, 5.8, 15.2],
        regions: &[
            reg("DE-FRA", "Frankfurt / Hesse", 50.11, 8.68),
            reg("DE-BER", "Berlin / NE", 52.52, 13.40),
            reg("DE-MUC", "Munich / Bavaria", 48.14, 11.58),
            reg("DE-HAM", "Hamburg / North", 53.55, 9.99),
            reg("DE-NRW", "Dusseldorf / NRW", 51.23, 6.77),
        ],
    },
    StaticCountry {
        code: "PK",
        name: "PAKISTAN",
        bbox: [23.6, 37.1, 60.8, 77.2],
        regions: &[
            reg("PK-KHI", "Karachi / Sindh", 24.86, 67.01),
            reg("PK-LHE", "Lahore / Punjab", 31.55, 74.36),
            reg("PK-ISB", "Islamabad / North", 33.68, 73.05),
            reg("PK-PEW", "Peshawar / KPK", 34.01, 71.52),
            reg("PK-UET", "Quetta / West", 30.18, 66.97),
        ],
    },
    StaticCountry {
        code: "VE",
        name: "VENEZUELA",
        bbox: [0.6, 12.4, -73.4, -59.8],
        regions: &[
            reg("VE-CCS", "Caracas / Capital", 10.48, -66.90),
            reg("VE-MAR", "Maracaibo / West", 10.65, -71.61),
            reg("VE-VLN", "Valencia / Cent", 10.16, -68.00),
            reg("VE-BRM", "Barquisimeto", 10.07, -69.32),
            reg("VE-PZO", "Guayana / East", 8.29, -62.74),
        ],
    },
    StaticCountry {
        code: "BG",
        name: "BULGARIA",
        bbox: [41.2, 44.3, 22.3, 28.7],
        regions: &[
            reg("BG-SOF", "Sofia / West", 42.70, 23.32),
            reg("BG-PDV", "Plovdiv / South", 42.14, 24.75),
            reg("BG-VAR", "Varna / Black Sea", 43.21, 27.92),
            reg("BG-BOJ", "Burgas / SE", 42.50, 27.47),
            reg("BG-ROU", "Ruse / Danube", 43.84, 25.95),
        ],
    },
    StaticCountry {
        code: "NO",
        name: "NORWAY",
        bbox: [57.8, 71.3, 4.4, 31.3],
        regions: &[
            reg("NO-OSL", "Oslo / East", 59.91, 10.75),
            reg("NO-BGO", "Bergen / West", 60.39, 5.32),
            reg("NO-TRD", "Trondheim / Central", 63.43, 10.40),
            reg("NO-TOS", "Tromso / North", 69.65, 18.96),
            reg("NO-SVG", "Stavanger / South", 58.97, 5.73),
        ],
    },
    StaticCountry {
        code: "NL",
        name: "NETHERLANDS",
        bbox: [50.7, 53.6, 3.3, 7.3],
        regions: &[
            reg("NL-AMS", "Amsterdam / NH", 52.37, 4.90),
            reg("NL-RTM", "Rotterdam / ZH", 51.92, 4.48),
            reg("NL-EIN", "Eindhoven / NB", 51.44, 5.47),
            reg("NL-UTR", "Utrecht / Cent", 52.09, 5.12),
            reg("NL-GRQ", "Groningen / N", 53.22, 6.57),
        ],
    },
    StaticCountry {
        code: "BE",
        name: "BELGIUM",
        bbox: [49.4, 51.6, 2.5, 6.5],
        regions: &[
            reg("BE-BRU", "Brussels / Cap", 50.85, 4.35),
            reg("BE-ANR", "Antwerp / North", 51.22, 4.40),
            reg("BE-GNT", "Ghent / Flanders", 51.05, 3.72),
            reg("BE-LGG", "Liege / East", 50.63, 5.57),
            reg("BE-CRL", "Charleroi / S", 50.41, 4.44),
        ],
    },
    StaticCountry {
        code: "TW",
        name: "TAIWAN",
        bbox: [21.8, 25.5, 119.8, 122.3],
        regions: &[
            reg("TW-TPE", "Taipei / North", 25.03, 121.56),
            reg("TW-TXG", "Taichung / Cent", 24.15, 120.67),
            reg("TW-KHH", "Kaohsiung / S", 22.62, 120.30),
            reg("TW-HSZ", "Hsinchu / Tech", 24.81, 120.97),
            reg("TW-HUN", "Hualien / East", 23.99, 121.60),
        ],
    },
    StaticCountry {
        code: "JP",
        name: "JAPAN",
        bbox: [30.5, 45.8, 129.0, 146.0],
        regions: &[
            reg("JP-TYO", "Tokyo / Kanto", 35.68, 139.69),
            reg("JP-OSA", "Osaka / Kansai", 34.69, 135.50),
            reg("JP-NGO", "Nagoya / Chubu", 35.18, 136.91),
            reg("JP-FUK", "Fukuoka / Kyushu", 33.59, 130.40),
            reg("JP-SPK", "Sapporo / Hokk", 43.06, 141.35),
        ],
    },
    StaticCountry {
        code: "FR",
        name: "FRANCE",
        bbox: [42.0, 51.3, -5.2, 8.5],
        regions: &[
            reg("FR-PAR", "Paris / IDF", 48.86, 2.35),
            reg("FR-MRS", "Marseille / Med", 43.30, 5.37),
            reg("FR-LYS", "Lyon / Rhone", 45.76, 4.83),
            reg("FR-BOD", "Bordeaux / SW", 44.84, -0.58),
            reg("FR-LIL", "Lille / North", 50.63, 3.06),
        ],
    },
    StaticCountry {
        code: "AU",
        name: "AUSTRALIA",
        bbox: [-44.0, -10.5, 112.5, 154.5],
        regions: &[
            reg("AU-SYD", "Sydney / NSW", -33.87, 151.21),
            reg("AU-MEL", "Melbourne / VIC", -37.81, 144.96),
            reg("AU-BNE", "Brisbane / QLD", -27.47, 153.03),
            reg("AU-PER", "Perth / WA", -31.95, 115.86),
            reg("AU-ADL", "Adelaide / SA", -34.93, 138.60),
        ],
    },
    StaticCountry {
        code: "CA",
        name: "CANADA",
        bbox: [41.5, 70.0, -141.0, -52.5],
        regions: &[
            reg("CA-TOR", "Toronto / ON", 43.65, -79.38),
            reg("CA-MTL", "Montreal / QC", 45.50, -73.57),
            reg("CA-YVR", "Vancouver / BC", 49.28, -123.12),
            reg("CA-YYC", "Calgary / AB", 51.05, -114.07),
            reg("CA-YOW", "Ottawa / NCR", 45.42, -75.70),
        ],
    },
    StaticCountry {
        code: "IT",
        name: "ITALY",
        bbox: [36.5, 47.2, 6.5, 18.8],
        regions: &[
            reg("IT-MIL", "Milan / Lombardy", 45.46, 9.19),
            reg("IT-ROM", "Rome / Lazio", 41.90, 12.50),
            reg("IT-NAP", "Naples / South", 40.85, 14.27),
            reg("IT-BLQ", "Bologna / Emilia", 44.49, 11.34),
            reg("IT-TRN", "Turin / NW", 45.07, 7.69),
        ],
    },
    StaticCountry {
        code: "MX",
        name: "MEXICO",
        bbox: [14.4, 32.8, -117.5, -86.5],
        regions: &[
            reg("MX-CDMX", "Mexico City / Cent", 19.43, -99.13),
            reg("MX-MTY", "Monterrey / NE", 25.69, -100.32),
            reg("MX-GDL", "Guadalajara / W", 20.66, -103.35),
            reg("MX-TIJ", "Tijuana / Baja", 32.51, -117.04),
            reg("MX-MID", "Merida / Yucatan", 20.97, -89.59),
        ],
    },
    StaticCountry {
        code: "PL",
        name: "POLAND",
        bbox: [49.0, 55.0, 14.0, 24.3],
        regions: &[
            reg("PL-WAW", "Warsaw / Masovia", 52.23, 21.01),
            reg("PL-KRK", "Krakow / South", 50.06, 19.94),
            reg("PL-GDN", "Gdansk / Baltic", 54.35, 18.65),
            reg("PL-WRO", "Wroclaw / West", 51.11, 17.04),
            reg("PL-POZ", "Poznan / Central", 52.41, 16.93),
        ],
    },
    StaticCountry {
        code: "TH",
        name: "THAILAND",
        bbox: [5.5, 20.6, 97.2, 105.8],
        regions: &[
            reg("TH-BKK", "Bangkok / Central", 13.76, 100.50),
            reg("TH-CNX", "Chiang Mai / N", 18.79, 98.98),
            reg("TH-HKT", "Phuket / South", 7.88, 98.39),
            reg("TH-KKC", "Khon Kaen / NE", 16.44, 102.83),
            reg("TH-UTP", "Chonburi / East", 13.36, 100.98),
        ],
    },
    StaticCountry {
        code: "TR",
        name: "TURKEY",
        bbox: [35.8, 42.3, 25.6, 44.9],
        regions: &[
            reg("TR-IST", "Istanbul / NW", 41.01, 28.98),
            reg("TR-ANK", "Ankara / Central", 39.93, 32.86),
            reg("TR-IZM", "Izmir / Aegean", 38.42, 27.14),
            reg("TR-AYT", "Antalya / South", 36.90, 30.71),
            reg("TR-ADA", "Adana / SE", 37.00, 35.32),
        ],
    },
    StaticCountry {
        code: "IR",
        name: "IRAN",
        bbox: [25.0, 40.0, 44.0, 63.5],
        regions: &[
            reg("IR-THR", "Tehran / North", 35.69, 51.39),
            reg("IR-MHD", "Mashhad / NE", 36.26, 59.62),
            reg("IR-IFN", "Isfahan / Central", 32.65, 51.67),
            reg("IR-SYZ", "Shiraz / South", 29.59, 52.58),
            reg("IR-TBZ", "Tabriz / NW", 38.08, 46.29),
        ],
    },
];

// Only two-letter feed keys enter the renderer. Keep the owned public lookup
// for callers that need to modify a spec, and build each display spec once.
pub(super) fn cached(code: &str) -> &'static CountrySpec {
    static SPECS: [OnceLock<CountrySpec>; 26 * 26] = [const { OnceLock::new() }; 26 * 26];
    let index = code.bytes().fold(0, |n, b| {
        n * 26 + usize::from(b.to_ascii_uppercase() - b'A')
    });
    SPECS[index].get_or_init(|| {
        let mut spec = lookup(code);
        let mut regions = std::mem::take(&mut spec.regions);
        for region in &mut regions {
            if let Some((lat, lon)) = interior_site(&spec, region.lat, region.lon) {
                region.lat = lat;
                region.lon = lon;
            }
        }
        spec.regions = regions;
        spec
    })
}

impl CountrySpec {
    fn curated(&self) -> bool {
        matches!(self.code.as_str(), "US" | "FR" | "RU" | "NL" | "NO")
    }

    pub(super) fn frame(&self) -> (f64, f64, f64, f64) {
        if !self.curated()
            && let Some(bbox) = borders::main_bbox(&self.code)
        {
            return bbox;
        }
        (self.lat_min, self.lat_max, self.lon_min, self.lon_max)
    }

    pub(super) fn rings(&self) -> impl Iterator<Item = &'static BorderRing> {
        borders::for_country(&self.code).filter(move |r| {
            !self.curated()
                || r.overlaps(self.lat_min, self.lat_max, self.lon_min, self.lon_max)
                || (self.code == "RU" && r.lon_min <= -179.9)
        })
    }

    pub(super) fn contains(&self, lat: f64, lon: f64) -> bool {
        self.rings().any(|r| r.contains_ll(lat, lon))
    }
}

// Coastal cities can fall just outside the simplified 110m polygon. Search
// inward once when caching a spec, leaving already valid sites untouched.
fn interior_site(spec: &CountrySpec, lat: f64, lon: f64) -> Option<(f64, f64)> {
    if spec.contains(lat, lon) {
        return Some((lat, lon));
    }
    let ring = spec.rings().min_by(|a, b| {
        let dist = |r: &BorderRing| {
            (lat - lat.clamp(r.lat_min, r.lat_max)).abs()
                + (lon - lon.clamp(r.lon_min, r.lon_max)).abs()
        };
        dist(a).total_cmp(&dist(b))
    })?;
    let mut best = None;
    let mut distance = f64::INFINITY;
    for y in 0..24 {
        for x in 0..24 {
            let a = ring.lat_min + (ring.lat_max - ring.lat_min) * (f64::from(y) + 0.5) / 24.0;
            let b = ring.lon_min + (ring.lon_max - ring.lon_min) * (f64::from(x) + 0.5) / 24.0;
            let d = (a - lat).powi(2) + (b - lon).powi(2);
            if d < distance && ring.contains_ll(a, b) {
                distance = d;
                best = Some((a, b));
            }
        }
    }
    best
}

pub fn lookup(code: &str) -> CountrySpec {
    let upper = code.to_ascii_uppercase();
    if let Some(found) = ATLAS.iter().find(|entry| entry.code == upper) {
        return CountrySpec {
            code: found.code.into(),
            name: found.name.into(),
            lat_min: found.bbox[0],
            lat_max: found.bbox[1],
            lon_min: found.bbox[2],
            lon_max: found.bbox[3],
            regions: found.regions.to_vec(),
        };
    }
    fallback_country(&upper)
}

fn fallback_country(code: &str) -> CountrySpec {
    let (lat, lon) = crate::maps::country_position(code).unwrap_or((20.0, 0.0));
    let dlat = 5.5;
    let dlon = (6.8 / lat.to_radians().cos().abs().max(0.35)).min(16.0);
    let regions = vec![
        reg("CENTER", "Central Sector", lat, lon),
        reg(
            "NORTH",
            "Northern Sector",
            (lat + dlat * 0.45).min(82.0),
            lon,
        ),
        reg(
            "SOUTH",
            "Southern Sector",
            (lat - dlat * 0.45).max(-72.0),
            lon,
        ),
        reg("WEST", "Western Sector", lat, wrap_lon(lon - dlon * 0.45)),
        reg("EAST", "Eastern Sector", lat, wrap_lon(lon + dlon * 0.45)),
    ];
    CountrySpec {
        code: code.into(),
        name: format!("SECTOR {code}"),
        lat_min: (lat - dlat).max(-78.0),
        lat_max: (lat + dlat).min(84.0),
        lon_min: (lon - dlon).max(-180.0),
        lon_max: (lon + dlon).min(180.0),
        regions,
    }
}

fn wrap_lon(lon: f64) -> f64 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

pub fn ip_hash(ip: &str, asn: u64) -> u64 {
    let acc = ip.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x1000_0000_01b3)
    });
    mix64(acc ^ asn.wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

pub fn assign_region(spec: &CountrySpec, rec: &ThreatIp) -> (usize, f64, f64) {
    let n = spec.regions.len().max(1);
    let h = ip_hash(&rec.ip, rec.asn);
    let idx = (h as usize) % n;
    let base = spec.regions[idx];
    let span_lat = (spec.lat_max - spec.lat_min).max(1.0);
    let span_lon = (spec.lon_max - spec.lon_min).max(1.0);
    let jlat = (((h >> 16) & 0xff) as f64 / 255.0 - 0.5) * span_lat * 0.14;
    let jlon = (((h >> 24) & 0xff) as f64 / 255.0 - 0.5) * span_lon * 0.14;
    let lat = (base.lat + jlat).clamp(spec.lat_min + 0.2, spec.lat_max - 0.2);
    let lon = (base.lon + jlon).clamp(spec.lon_min + 0.2, spec.lon_max - 0.2);
    if spec.contains(lat, lon) {
        (idx, lat, lon)
    } else {
        (idx, base.lat, base.lon)
    }
}

pub fn record_region_label(rec: &ThreatIp) -> (String, String, f64, f64) {
    let fallback;
    let spec = if rec.country.len() == 2 && rec.country.bytes().all(|b| b.is_ascii_alphabetic()) {
        cached(&rec.country)
    } else {
        fallback = lookup(&rec.country);
        &fallback
    };
    let (idx, lat, lon) = assign_region(spec, rec);
    let reg = spec.regions[idx];
    (
        spec.name.clone(),
        format!("{} ({})", reg.code, reg.name),
        lat,
        lon,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_and_fallback_countries_yield_valid_regions() {
        let us = lookup("us");
        assert_eq!(us.code, "US");
        assert_eq!(us.name, "UNITED STATES");
        assert!(us.regions.len() >= 5);
        assert!(us.lat_min < us.lat_max && us.lon_min < us.lon_max);

        let fallback = lookup("IS");
        assert_eq!(fallback.code, "IS");
        assert_eq!(fallback.regions.len(), 5);
        assert!(fallback.lat_min < fallback.lat_max);
    }

    #[test]
    fn ip_region_assignment_stays_inside_country_bounds() {
        let spec = lookup("DE");
        let rec = ThreatIp {
            ip: "203.0.113.42".into(),
            country: "DE".into(),
            asn: 24940,
            ..ThreatIp::default()
        };
        let (idx, lat, lon) = assign_region(&spec, &rec);
        assert!(idx < spec.regions.len());
        assert!((spec.lat_min..=spec.lat_max).contains(&lat));
        assert!((spec.lon_min..=spec.lon_max).contains(&lon));
    }
}
