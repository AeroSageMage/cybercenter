//! PATCH GRAVITY — CISA KEV (Known Exploited Vulnerabilities) + FIRST EPSS API join.
//! Keyless public JSON feeds with deterministic KEV+EPSS demo cassette.

use std::{collections::HashMap, time::Duration};

#[derive(Clone, Debug)]
pub struct KevEntry {
    pub cve: String,
    pub vendor: String,
    pub product: String,
    pub title: String,
    pub date_added: String,
    pub due_date: String,
    pub ransomware: bool,
    pub epss: f32,
    pub percentile: f32,
}

#[derive(Clone, Debug)]
pub struct PatchGravitySnapshot {
    pub live: bool,
    pub catalog_total: usize,
    pub ransomware_count: usize,
    pub items: Vec<KevEntry>,
}

pub fn fetch_live(agent: &ureq::Agent) -> PatchGravitySnapshot {
    let url = "https://www.cisa.gov/sites/default/files/feeds/known_exploited_vulnerabilities.json";
    let Ok(mut resp) = agent
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .call()
    else {
        return demo_kev();
    };
    let Ok(val) = resp.body_mut().read_json::<serde_json::Value>() else {
        return demo_kev();
    };
    let Some(mut items) = parse_cisa_kev(&val) else {
        return demo_kev();
    };
    let total = val["count"].as_u64().unwrap_or(items.len() as u64) as usize;
    enrich_epss(agent, &mut items);
    items.sort_by(|a, b| b.epss.total_cmp(&a.epss));
    let ransomware_count = items.iter().filter(|e| e.ransomware).count();
    PatchGravitySnapshot {
        live: true,
        catalog_total: total,
        ransomware_count,
        items,
    }
}

pub fn parse_cisa_kev(val: &serde_json::Value) -> Option<Vec<KevEntry>> {
    let arr = val["vulnerabilities"].as_array()?;
    let mut out = Vec::new();
    for v in arr.iter().rev().take(18) {
        let cve = v["cveID"].as_str()?.to_string();
        let rw = v["knownRansomwareCampaignUse"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("Known"));
        out.push(KevEntry {
            cve,
            vendor: v["vendorProject"].as_str().unwrap_or("Unknown").into(),
            product: v["product"].as_str().unwrap_or("Component").into(),
            title: v["vulnerabilityName"].as_str().unwrap_or("KEV").into(),
            date_added: v["dateAdded"].as_str().unwrap_or("-").into(),
            due_date: v["dueDate"].as_str().unwrap_or("-").into(),
            ransomware: rw,
            epss: if rw { 0.88 } else { 0.54 },
            percentile: if rw { 0.99 } else { 0.92 },
        });
    }
    (!out.is_empty()).then_some(out)
}

fn enrich_epss(agent: &ureq::Agent, items: &mut [KevEntry]) {
    let list: String = items
        .iter()
        .map(|i| i.cve.as_str())
        .collect::<Vec<_>>()
        .join(",");
    let url = format!("https://api.first.org/data/v1/epss?cve={list}");
    let Ok(mut resp) = agent
        .get(&url)
        .config()
        .timeout_global(Some(Duration::from_secs(6)))
        .build()
        .call()
    else {
        return;
    };
    let Ok(val) = resp.body_mut().read_json::<serde_json::Value>() else {
        return;
    };
    let mut map: HashMap<String, (f32, f32)> = HashMap::new();
    if let Some(arr) = val["data"].as_array() {
        for row in arr {
            if let Some(c) = row["cve"].as_str() {
                let e = row["epss"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0.5);
                let p = row["percentile"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0.9);
                map.insert(c.into(), (e, p));
            }
        }
    }
    for it in items {
        if let Some(&(e, p)) = map.get(&it.cve) {
            it.epss = e;
            it.percentile = p;
        }
    }
}

pub fn demo_kev() -> PatchGravitySnapshot {
    let rows = [
        (
            "CVE-2024-3400",
            "Palo Alto",
            "PAN-OS",
            "Command Injection Zero-Day",
            "2024-04-12",
            "2024-04-19",
            true,
            0.974,
            0.999,
        ),
        (
            "CVE-2024-21887",
            "Ivanti",
            "Connect Secure",
            "Web Component Command Injection",
            "2024-01-10",
            "2024-01-31",
            true,
            0.968,
            0.998,
        ),
        (
            "CVE-2023-4966",
            "Citrix",
            "NetScaler ADC",
            "Citrix Bleed Session Token Leak",
            "2023-10-18",
            "2023-11-08",
            true,
            0.962,
            0.997,
        ),
        (
            "CVE-2024-1709",
            "ConnectWise",
            "ScreenConnect",
            "Authentication Bypass",
            "2024-02-22",
            "2024-02-29",
            true,
            0.951,
            0.996,
        ),
        (
            "CVE-2024-4577",
            "PHP",
            "CGI Engine",
            "Argument Injection RCE",
            "2024-06-12",
            "2024-07-03",
            true,
            0.934,
            0.995,
        ),
        (
            "CVE-2024-38077",
            "Microsoft",
            "Windows RDL",
            "MadLicense Heap Overflow",
            "2024-07-09",
            "2024-07-30",
            false,
            0.864,
            0.988,
        ),
        (
            "CVE-2024-47575",
            "Fortinet",
            "FortiManager",
            "FortiJump Missing Auth",
            "2024-10-23",
            "2024-11-13",
            false,
            0.812,
            0.982,
        ),
        (
            "CVE-2024-27198",
            "JetBrains",
            "TeamCity",
            "Auth Bypass RCE",
            "2024-03-07",
            "2024-03-28",
            true,
            0.919,
            0.994,
        ),
        (
            "CVE-2024-40711",
            "Veeam",
            "Backup & Repl",
            "Deserialization RCE",
            "2024-10-17",
            "2024-11-07",
            true,
            0.785,
            0.979,
        ),
        (
            "CVE-2024-50623",
            "Cleo",
            "Harmony/VLTrader",
            "Unrestricted File Upload RCE",
            "2024-12-13",
            "2025-01-03",
            true,
            0.892,
            0.991,
        ),
    ];
    let items: Vec<KevEntry> = rows
        .into_iter()
        .map(
            |(cve, vendor, product, title, added, due, rw, epss, pct)| KevEntry {
                cve: cve.into(),
                vendor: vendor.into(),
                product: product.into(),
                title: title.into(),
                date_added: added.into(),
                due_date: due.into(),
                ransomware: rw,
                epss,
                percentile: pct,
            },
        )
        .collect();
    PatchGravitySnapshot {
        live: false,
        catalog_total: 1248,
        ransomware_count: items.iter().filter(|i| i.ransomware).count(),
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cisa_kev_json_schema() {
        let j = serde_json::json!({
            "count": 1,
            "vulnerabilities": [{
                "cveID": "CVE-2025-0001",
                "vendorProject": "Acme",
                "product": "EdgeGW",
                "vulnerabilityName": "RCE",
                "dateAdded": "2025-01-01",
                "dueDate": "2025-01-22",
                "knownRansomwareCampaignUse": "Known"
            }]
        });
        let items = parse_cisa_kev(&j).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].ransomware);
    }
}
