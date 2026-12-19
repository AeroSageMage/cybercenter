//! NASA JPL DEEP SPACE NETWORK NOW (`eyes.nasa.gov/dsn/data/dsn.xml`) provider.
//! Parses official 5-second XML via `roxmltree` (zero new crates!) covering
//! Goldstone (GDSCC), Madrid (MDSCC), and Canberra (CDSCC) parabolic dish telemetry.

use std::time::Duration;

#[derive(Clone, Debug)]
pub struct DsnDish {
    pub complex: &'static str, // "GOLDSTONE" | "MADRID" | "CANBERRA"
    pub name: String,          // e.g. "DSS14"
    pub spacecraft: String,    // e.g. "VGR1", "JWST", "MRO"
    pub az_deg: f32,
    pub el_deg: f32,
    pub band: String, // "X" | "Ka" | "S"
    pub power_dbm: f32,
    pub data_rate_bps: f32,
    pub rtlt_sec: f32,
    pub uplink: bool,
}

#[derive(Clone, Debug)]
pub struct DsnSnapshot {
    pub live: bool,
    pub dishes: Vec<DsnDish>,
}

pub fn fetch_live(agent: &ureq::Agent) -> DsnSnapshot {
    let url = "https://eyes.nasa.gov/dsn/data/dsn.xml";
    let Ok(mut resp) = agent
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(7)))
        .build()
        .call()
    else {
        return demo_dsn();
    };
    let Ok(xml) = resp.body_mut().read_to_string() else {
        return demo_dsn();
    };
    parse_dsn_xml(&xml).unwrap_or_else(demo_dsn)
}

pub fn parse_dsn_xml(xml: &str) -> Option<DsnSnapshot> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let mut dishes = Vec::new();
    let mut cur_complex = "GOLDSTONE";
    for node in doc.descendants() {
        if node.has_tag_name("station") {
            cur_complex = match node.attribute("name").unwrap_or("") {
                "mdscc" => "MADRID",
                "cdscc" => "CANBERRA",
                _ => "GOLDSTONE",
            };
        } else if node.has_tag_name("dish")
            && let Some(dish) = parse_dish_node(node, cur_complex)
        {
            dishes.push(dish);
        }
    }
    (!dishes.is_empty()).then_some(DsnSnapshot { live: true, dishes })
}

fn parse_dish_node(node: roxmltree::Node<'_, '_>, complex: &'static str) -> Option<DsnDish> {
    let name = node.attribute("name")?.to_string();
    let az_deg = node
        .attribute("azimuthAngle")
        .and_then(|s| s.parse().ok())
        .unwrap_or(180.0);
    let el_deg = node
        .attribute("elevationAngle")
        .and_then(|s| s.parse().ok())
        .unwrap_or(45.0);
    let mut spacecraft = String::new();
    let mut rtlt_sec = 0.0f32;
    let mut band = "X".to_string();
    let mut power_dbm = -152.0f32;
    let mut data_rate_bps = 0.0f32;
    let mut uplink = false;
    for child in node.children() {
        if child.has_tag_name("target") && spacecraft.is_empty() {
            spacecraft = child.attribute("name").unwrap_or("IDLE").into();
            rtlt_sec = child
                .attribute("rtlt")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
        } else if child.has_tag_name("downSignal") {
            band = child.attribute("band").unwrap_or("X").into();
            power_dbm = child
                .attribute("power")
                .and_then(|s| s.parse().ok())
                .unwrap_or(-152.0);
            data_rate_bps = child
                .attribute("dataRate")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
        } else if child.has_tag_name("upSignal") && child.attribute("active") == Some("true") {
            uplink = true;
        }
    }
    if spacecraft.is_empty() {
        return None;
    }
    Some(DsnDish {
        complex,
        name,
        spacecraft,
        az_deg,
        el_deg,
        band,
        power_dbm,
        data_rate_bps,
        rtlt_sec,
        uplink,
    })
}

pub fn demo_dsn() -> DsnSnapshot {
    let rows = [
        (
            "CANBERRA", "DSS43", "VGR1", 118.4, 52.6, "X", -159.4, 160.0, 166_800.0, true,
        ),
        (
            "GOLDSTONE",
            "DSS14",
            "JWST",
            214.2,
            64.1,
            "Ka",
            -118.2,
            28_000_000.0,
            10.2,
            true,
        ),
        (
            "MADRID",
            "DSS63",
            "MRO",
            162.8,
            41.5,
            "X",
            -124.8,
            2_400_000.0,
            1_420.0,
            true,
        ),
        (
            "GOLDSTONE",
            "DSS24",
            "PSYC",
            248.0,
            38.2,
            "X",
            -138.6,
            124_000.0,
            2_180.0,
            false,
        ),
        (
            "MADRID",
            "DSS54",
            "EUCL",
            142.5,
            58.0,
            "Ka",
            -121.4,
            7_200_000.0,
            9.8,
            false,
        ),
        (
            "CANBERRA", "DSS34", "VGR2", 94.2, 47.0, "X", -156.8, 160.0, 138_200.0, false,
        ),
        (
            "GOLDSTONE",
            "DSS26",
            "SPP",
            184.0,
            29.5,
            "Ka",
            -134.2,
            412_000.0,
            820.0,
            true,
        ),
        (
            "MADRID", "DSS53", "TGO", 171.2, 44.8, "X", -129.0, 850_000.0, 1_418.0, false,
        ),
    ];
    let dishes = rows
        .into_iter()
        .map(
            |(complex, name, sc, az, el, band, pwr, rate, rtlt, up)| DsnDish {
                complex,
                name: name.into(),
                spacecraft: sc.into(),
                az_deg: az,
                el_deg: el,
                band: band.into(),
                power_dbm: pwr,
                data_rate_bps: rate,
                rtlt_sec: rtlt,
                uplink: up,
            },
        )
        .collect();
    DsnSnapshot {
        live: false,
        dishes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nasa_dsn_xml_via_roxmltree() {
        let xml = r#"<dsn><station name="cdscc"><dish name="DSS43" azimuthAngle="120.5" elevationAngle="55.2"><downSignal band="X" power="-159.1" dataRate="160.0"/><upSignal active="true"/><target name="VGR1" rtlt="166800"/></dish></station></dsn>"#;
        let snap = parse_dsn_xml(xml).unwrap();
        assert_eq!(snap.dishes.len(), 1);
        assert_eq!(snap.dishes[0].complex, "CANBERRA");
        assert_eq!(snap.dishes[0].spacecraft, "VGR1");
        assert!(snap.dishes[0].uplink);
    }
}
