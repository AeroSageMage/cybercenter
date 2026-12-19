//! GAMMA BACKGROUND LAB — Keyless German BfS ODL / EURDEP ambient gamma dose-rate
//! (`μSv/h`) WFS GeoJSON monitor with calibrated alpine/granite/coastal baseline cassette.

use std::time::Duration;

#[derive(Clone, Debug)]
pub struct GammaStation {
    pub id: String,
    pub name: String,
    pub altitude_m: f32,
    pub total_usvh: f32,
    pub cosmic_usvh: f32,
    pub terrestrial_usvh: f32,
    pub elevated: bool,
}

#[derive(Clone, Debug)]
pub struct GammaSnapshot {
    pub live: bool,
    pub stations: Vec<GammaStation>,
    pub mean_usvh: f32,
    pub peak_usvh: f32,
}

pub fn fetch_live(agent: &ureq::Agent) -> GammaSnapshot {
    let url = "https://www.imis.bfs.de/ogc/opendata/ows?service=WFS&version=1.1.0&request=GetFeature&typeName=opendata:odlinfo_odl_1h_latest&outputFormat=application/json&maxFeatures=16";
    let Ok(mut resp) = agent
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(9)))
        .build()
        .call()
    else {
        return demo_gamma();
    };
    let Ok(val) = resp.body_mut().read_json::<serde_json::Value>() else {
        return demo_gamma();
    };
    parse_bfs_odl(&val).unwrap_or_else(demo_gamma)
}

pub fn parse_bfs_odl(val: &serde_json::Value) -> Option<GammaSnapshot> {
    let arr = val["features"].as_array()?;
    let mut stations = Vec::new();
    for f in arr.iter().take(16) {
        let p = &f["properties"];
        let total = p["value"].as_f64()? as f32;
        if !(0.01..50.0).contains(&total) {
            continue;
        }
        let cosmic = p["value_cosmic"].as_f64().unwrap_or(0.038) as f32;
        let terr = p["value_terrestrial"]
            .as_f64()
            .map_or((total - cosmic).max(0.01), |v| v as f32);
        stations.push(GammaStation {
            id: p["id"].as_str().unwrap_or("DE").into(),
            name: p["name"].as_str().unwrap_or("BfS ODL").into(),
            altitude_m: p["site_status"].as_f64().unwrap_or(200.0) as f32,
            total_usvh: total,
            cosmic_usvh: cosmic,
            terrestrial_usvh: terr,
            elevated: total >= 0.20,
        });
    }
    (!stations.is_empty()).then(|| summarize(stations, true))
}

fn summarize(mut stations: Vec<GammaStation>, live: bool) -> GammaSnapshot {
    stations.sort_by(|a, b| b.total_usvh.total_cmp(&a.total_usvh));
    let mean_usvh =
        stations.iter().map(|s| s.total_usvh).sum::<f32>() / stations.len().max(1) as f32;
    let peak_usvh = stations.first().map_or(0.0, |s| s.total_usvh);
    GammaSnapshot {
        live,
        stations,
        mean_usvh,
        peak_usvh,
    }
}

pub fn demo_gamma() -> GammaSnapshot {
    let rows = [
        ("DE-ZUG", "Zugspitze Summit", 2962.0, 0.218, 0.142, 0.076),
        ("DE-ERZ", "Fichtelberg Granite", 1214.0, 0.184, 0.064, 0.120),
        ("DE-BAY", "Bavarian Forest", 840.0, 0.162, 0.052, 0.110),
        (
            "DE-SCH",
            "Black Forest Feldberg",
            1493.0,
            0.148,
            0.072,
            0.076,
        ),
        ("DE-MUC", "Munich Oberschleiss", 489.0, 0.098, 0.044, 0.054),
        ("DE-FRA", "Frankfurt Main", 112.0, 0.086, 0.036, 0.050),
        ("DE-BER", "Berlin Dahlem", 55.0, 0.074, 0.035, 0.039),
        ("DE-HAM", "Hamburg Coastal", 14.0, 0.062, 0.034, 0.028),
        ("DE-SYL", "Sylt North Sea", 6.0, 0.054, 0.034, 0.020),
    ];
    let stations = rows
        .into_iter()
        .map(|(id, name, alt, tot, cos, terr)| GammaStation {
            id: id.into(),
            name: name.into(),
            altitude_m: alt,
            total_usvh: tot,
            cosmic_usvh: cos,
            terrestrial_usvh: terr,
            elevated: tot >= 0.20,
        })
        .collect();
    summarize(stations, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bfs_odl_geojson() {
        let j = serde_json::json!({
            "features": [{"properties": {"id": "09180", "name": "Zugspitze", "value": 0.21, "value_cosmic": 0.14, "value_terrestrial": 0.07}}]
        });
        let snap = parse_bfs_odl(&j).unwrap();
        assert_eq!(snap.stations.len(), 1);
        assert!(snap.stations[0].elevated);
    }
}
