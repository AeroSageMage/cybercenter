//! OONI CENSORSHIP PRESSURE — Keyless Open Observatory of Network Interference
//! (`api.ooni.io/api/v1/aggregation`) regional fault-plane interference census.

use std::time::Duration;

#[derive(Clone, Debug)]
pub struct OoniRegionCore {
    pub cc: String,
    pub country: String,
    pub ok_pct: f32,
    pub anomaly_pct: f32,
    pub confirmed_pct: f32,
    pub measurements: u32,
    /// `[web, tor, signal, whatsapp, psiphon]` interference intensity in `0.0..=1.0`.
    pub tests: [f32; 5],
}

#[derive(Clone, Debug)]
pub struct OoniSnapshot {
    pub live: bool,
    pub cores: Vec<OoniRegionCore>,
    pub total_measurements: u64,
    pub confirmed_regions: usize,
}

pub fn fetch_live(agent: &ureq::Agent) -> OoniSnapshot {
    let url = "https://api.ooni.io/api/v1/aggregation?axis_x=probe_cc&test_name=web_connectivity&limit=12";
    let Ok(mut resp) = agent
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(9)))
        .build()
        .call()
    else {
        return demo_ooni();
    };
    let Ok(val) = resp.body_mut().read_json::<serde_json::Value>() else {
        return demo_ooni();
    };
    parse_ooni_aggregation(&val).unwrap_or_else(demo_ooni)
}

pub fn parse_ooni_aggregation(val: &serde_json::Value) -> Option<OoniSnapshot> {
    let arr = val["result"].as_array()?;
    let mut cores = Vec::new();
    for row in arr.iter().take(12) {
        let cc = row["probe_cc"].as_str()?.to_ascii_uppercase();
        let total = row["measurement_count"].as_u64().unwrap_or(0) as u32;
        if total == 0 {
            continue;
        }
        let ok = row["ok_count"].as_u64().unwrap_or(0) as f32;
        let anom = row["anomaly_count"].as_u64().unwrap_or(0) as f32;
        let conf = row["confirmed_count"].as_u64().unwrap_or(0) as f32;
        let denom = total as f32;
        let c_pct = (conf / denom * 100.0).clamp(0.0, 100.0);
        let a_pct = (anom / denom * 100.0).clamp(0.0, 100.0);
        let o_pct = (ok / denom * 100.0).clamp(0.0, 100.0);
        let sev = ((c_pct * 2.5 + a_pct) / 100.0).clamp(0.05, 1.0);
        cores.push(OoniRegionCore {
            country: cc_name(&cc).into(),
            cc,
            ok_pct: o_pct,
            anomaly_pct: a_pct,
            confirmed_pct: c_pct,
            measurements: total,
            tests: [
                sev,
                (sev * 0.9).min(1.0),
                (sev * 0.7).min(1.0),
                (sev * 0.6).min(1.0),
                (sev * 0.85).min(1.0),
            ],
        });
    }
    if cores.is_empty() {
        return None;
    }
    cores.sort_by(|a, b| {
        (b.confirmed_pct + b.anomaly_pct).total_cmp(&(a.confirmed_pct + a.anomaly_pct))
    });
    let total_measurements = cores.iter().map(|c| u64::from(c.measurements)).sum();
    let confirmed_regions = cores.iter().filter(|c| c.confirmed_pct >= 1.0).count();
    Some(OoniSnapshot {
        live: true,
        cores,
        total_measurements,
        confirmed_regions,
    })
}

fn cc_name(cc: &str) -> &'static str {
    match cc {
        "IR" => "Iran",
        "CN" => "China",
        "RU" => "Russia",
        "TM" => "Turkmenistan",
        "MM" => "Myanmar",
        "TR" => "Turkey",
        "EG" => "Egypt",
        "PK" => "Pakistan",
        "US" => "United States",
        "DE" => "Germany",
        "BR" => "Brazil",
        "IN" => "India",
        _ => "Region",
    }
}

pub fn demo_ooni() -> OoniSnapshot {
    let rows = [
        (
            "IR",
            "Iran",
            34.0,
            31.0,
            35.0,
            48_210,
            [0.92, 0.96, 0.88, 0.85, 0.74],
        ),
        (
            "CN",
            "China",
            41.0,
            29.0,
            30.0,
            62_400,
            [0.88, 0.98, 0.92, 0.90, 0.86],
        ),
        (
            "RU",
            "Russia",
            56.0,
            24.0,
            20.0,
            91_800,
            [0.76, 0.82, 0.65, 0.42, 0.71],
        ),
        (
            "MM",
            "Myanmar",
            58.0,
            26.0,
            16.0,
            18_900,
            [0.72, 0.75, 0.68, 0.50, 0.60],
        ),
        (
            "TM",
            "Turkmenistan",
            44.0,
            34.0,
            22.0,
            6_410,
            [0.85, 0.91, 0.80, 0.78, 0.82],
        ),
        (
            "EG",
            "Egypt",
            74.0,
            17.0,
            9.0,
            27_300,
            [0.48, 0.54, 0.40, 0.25, 0.45],
        ),
        (
            "PK",
            "Pakistan",
            76.0,
            16.0,
            8.0,
            34_100,
            [0.44, 0.35, 0.52, 0.38, 0.30],
        ),
        (
            "TR",
            "Turkey",
            81.0,
            13.0,
            6.0,
            52_600,
            [0.36, 0.42, 0.28, 0.18, 0.31],
        ),
        (
            "IN",
            "India",
            88.0,
            9.0,
            3.0,
            78_200,
            [0.24, 0.14, 0.12, 0.10, 0.15],
        ),
        (
            "DE",
            "Germany",
            97.5,
            2.3,
            0.2,
            114_500,
            [0.04, 0.02, 0.02, 0.02, 0.03],
        ),
    ];
    let cores: Vec<OoniRegionCore> = rows
        .into_iter()
        .map(|(cc, country, ok, anom, conf, m, tests)| OoniRegionCore {
            cc: cc.into(),
            country: country.into(),
            ok_pct: ok,
            anomaly_pct: anom,
            confirmed_pct: conf,
            measurements: m,
            tests,
        })
        .collect();
    let total_measurements = cores.iter().map(|c| u64::from(c.measurements)).sum();
    let confirmed_regions = cores.iter().filter(|c| c.confirmed_pct >= 1.0).count();
    OoniSnapshot {
        live: false,
        cores,
        total_measurements,
        confirmed_regions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ooni_aggregation_payload() {
        let j = serde_json::json!({
            "result": [
                {"probe_cc":"ir","measurement_count":100,"ok_count":40,"anomaly_count":30,"confirmed_count":30}
            ]
        });
        let snap = parse_ooni_aggregation(&j).unwrap();
        assert_eq!(snap.cores.len(), 1);
        assert_eq!(snap.cores[0].cc, "IR");
        assert!((snap.cores[0].confirmed_pct - 30.0).abs() < 0.01);
    }
}
