//! TOR MESH — Live keyless Tor Project Onionoo relay consensus & ASN centralization collector.

use std::{collections::HashMap, time::Duration};

#[derive(Clone, Debug)]
pub struct TorRelay {
    pub nickname: String,
    pub ip: String,
    pub country: String,
    pub asn: u32,
    pub as_name: String,
    pub role: &'static str, // "GUARD" | "MIDDLE" | "EXIT"
    pub weight_frac: f32,
    pub bw_mbps: f32,
}

#[derive(Clone, Debug)]
pub struct AsnShare {
    pub asn: u32,
    pub name: String,
    pub share_pct: f32,
}

#[derive(Clone, Debug)]
pub struct TorMeshSnapshot {
    pub live: bool,
    pub relays: Vec<TorRelay>,
    pub asn_shares: Vec<AsnShare>,
    pub guard_count: usize,
    pub exit_count: usize,
    pub nakamoto_asn: usize,
}

pub fn fetch_live(agent: &ureq::Agent) -> TorMeshSnapshot {
    let url =
        "https://onionoo.torproject.org/details?running=true&order=-consensus_weight&limit=36";
    let Ok(mut resp) = agent
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .call()
    else {
        return demo_tor_mesh();
    };
    let Ok(val) = resp.body_mut().read_json::<serde_json::Value>() else {
        return demo_tor_mesh();
    };
    parse_onionoo(&val, true).unwrap_or_else(demo_tor_mesh)
}

pub fn parse_onionoo(val: &serde_json::Value, live: bool) -> Option<TorMeshSnapshot> {
    let arr = val["relays"].as_array()?;
    let mut relays = Vec::new();
    for r in arr.iter().take(36) {
        let flags: Vec<&str> = r["flags"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let role = if flags.contains(&"Exit") {
            "EXIT"
        } else if flags.contains(&"Guard") {
            "GUARD"
        } else {
            "MIDDLE"
        };
        let ip = r["or_addresses"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|s| s.as_str())
            .unwrap_or("0.0.0.0:9001")
            .split(':')
            .next()
            .unwrap_or("0.0.0.0")
            .to_string();
        let asn = r["as"]
            .as_str()
            .and_then(|s| s.trim_start_matches("AS").parse::<u32>().ok())
            .unwrap_or(0);
        relays.push(TorRelay {
            nickname: r["nickname"].as_str().unwrap_or("relay").into(),
            ip,
            country: r["country"].as_str().unwrap_or("??").to_ascii_uppercase(),
            asn,
            as_name: r["as_name"].as_str().unwrap_or("Transit").into(),
            role,
            weight_frac: r["consensus_weight_fraction"].as_f64().unwrap_or(0.002) as f32,
            bw_mbps: (r["observed_bandwidth"].as_f64().unwrap_or(0.0) / 125_000.0) as f32,
        });
    }
    (!relays.is_empty()).then(|| summarize(relays, live))
}

fn summarize(relays: Vec<TorRelay>, live: bool) -> TorMeshSnapshot {
    let guard_count = relays.iter().filter(|r| r.role == "GUARD").count();
    let exit_count = relays.iter().filter(|r| r.role == "EXIT").count();
    let total_w: f32 = relays.iter().map(|r| r.weight_frac).sum::<f32>().max(1e-5);
    let mut by_asn: HashMap<u32, (String, f32)> = HashMap::new();
    for r in &relays {
        let e = by_asn
            .entry(r.asn)
            .or_insert_with(|| (r.as_name.clone(), 0.0));
        e.1 += r.weight_frac;
    }
    let mut asn_shares: Vec<AsnShare> = by_asn
        .into_iter()
        .map(|(asn, (name, w))| AsnShare {
            asn,
            name,
            share_pct: (w / total_w) * 100.0,
        })
        .collect();
    asn_shares.sort_by(|a, b| b.share_pct.total_cmp(&a.share_pct));
    let mut acc = 0.0f32;
    let mut nakamoto = 0usize;
    for s in &asn_shares {
        acc += s.share_pct;
        nakamoto += 1;
        if acc >= 33.3 {
            break;
        }
    }
    asn_shares.truncate(8);
    TorMeshSnapshot {
        live,
        relays,
        asn_shares,
        guard_count,
        exit_count,
        nakamoto_asn: nakamoto.max(1),
    }
}

pub fn demo_tor_mesh() -> TorMeshSnapshot {
    let rows = [
        (
            "forprivacy01",
            "185.220.101.4",
            "DE",
            205100,
            "F3 Netze",
            "EXIT",
            0.018,
            920.0,
        ),
        (
            "quintex-ex1",
            "199.249.230.65",
            "US",
            53667,
            "FranTech",
            "EXIT",
            0.015,
            810.0,
        ),
        (
            "emerald-exit",
            "192.42.116.16",
            "NL",
            49981,
            "WorldStream",
            "EXIT",
            0.013,
            740.0,
        ),
        (
            "baltic-exit",
            "185.100.87.202",
            "SE",
            44592,
            "Bahnhof",
            "EXIT",
            0.011,
            610.0,
        ),
        (
            "hetzner-grd1",
            "95.216.144.20",
            "FI",
            24940,
            "Hetzner",
            "GUARD",
            0.022,
            1140.0,
        ),
        (
            "hetzner-grd2",
            "116.203.112.9",
            "DE",
            24940,
            "Hetzner",
            "GUARD",
            0.019,
            980.0,
        ),
        (
            "ovh-guard-04",
            "51.75.144.82",
            "FR",
            16276,
            "OVHcloud",
            "GUARD",
            0.016,
            860.0,
        ),
        (
            "leaseweb-g7",
            "85.17.190.44",
            "NL",
            60781,
            "LeaseWeb",
            "GUARD",
            0.014,
            790.0,
        ),
        (
            "m247-mid-01",
            "185.220.100.240",
            "RO",
            9009,
            "M247",
            "MIDDLE",
            0.012,
            670.0,
        ),
        (
            "digital-mid2",
            "138.197.14.92",
            "CA",
            14061,
            "DigitalOcean",
            "MIDDLE",
            0.010,
            540.0,
        ),
        (
            "scaleway-m3",
            "51.15.43.205",
            "FR",
            12876,
            "Scaleway",
            "MIDDLE",
            0.009,
            490.0,
        ),
        (
            "linode-mid4",
            "172.104.22.18",
            "JP",
            63949,
            "Akamai Linode",
            "MIDDLE",
            0.008,
            420.0,
        ),
    ];
    let relays = rows
        .into_iter()
        .map(|(n, ip, cc, asn, as_n, role, wf, bw)| TorRelay {
            nickname: n.into(),
            ip: ip.into(),
            country: cc.into(),
            asn,
            as_name: as_n.into(),
            role,
            weight_frac: wf,
            bw_mbps: bw,
        })
        .collect();
    summarize(relays, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_onionoo_and_computes_nakamoto_asn() {
        let j = serde_json::json!({
            "relays": [
                {"nickname":"g1","or_addresses":["1.2.3.4:443"],"country":"de","as":"AS24940","as_name":"Hetzner","flags":["Guard"],"consensus_weight_fraction":0.05,"observed_bandwidth":125000000},
                {"nickname":"e1","or_addresses":["5.6.7.8:443"],"country":"nl","as":"AS49981","as_name":"WorldStream","flags":["Exit"],"consensus_weight_fraction":0.05,"observed_bandwidth":100000000}
            ]
        });
        let snap = parse_onionoo(&j, true).unwrap();
        assert_eq!(snap.guard_count, 1);
        assert_eq!(snap.exit_count, 1);
        assert_eq!(snap.nakamoto_asn, 1);
    }
}
