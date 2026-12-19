//! FLEET RACK & LOCAL NDJSON HOLO FORGE (`CYBERCENTER_FLEET_FILE`) + `--emit-host-json`.
//! Zero-agent 42U chassis collector reading user-supplied NDJSON lines (produced by
//! `ssh host "cybercenter --emit-host-json"`) or falling back to a 16-blade rack fixture.

#[derive(Clone, Debug)]
pub struct FleetBlade {
    pub unit_u: u8,
    pub height_u: u8,
    pub host: String,
    pub role: String,
    pub os: String,
    pub cpu_pct: f32,
    pub mem_pct: f32,
    pub temp_c: f32,
    pub net_gbps: f32,
    pub fault: bool,
}

#[derive(Clone, Debug)]
pub struct FleetSnapshot {
    pub live: bool,
    pub source_label: String,
    pub blades: Vec<FleetBlade>,
    pub total_gbps: f32,
    pub fault_count: usize,
}

/// Emits one compact NDJSON host-telemetry line for `--emit-host-json` CLI piping.
pub fn emit_local_host_json() -> String {
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()))
        .unwrap_or_else(|_| "workstation".into());
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let load = read_linux_load1();
    let mem_pct = read_linux_mem_pct();
    serde_json::json!({
        "host": host,
        "role": "node",
        "os": format!("{os}/{arch}"),
        "cpu_pct": (load * 12.5).clamp(2.0, 100.0),
        "mem_pct": mem_pct,
        "temp_c": 46.0 + (load * 2.5).min(38.0),
        "net_gbps": 0.42
    })
    .to_string()
}

fn read_linux_load1() -> f32 {
    std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
        .unwrap_or(0.6)
}

fn read_linux_mem_pct() -> f32 {
    let Ok(txt) = std::fs::read_to_string("/proc/meminfo") else {
        return 42.0;
    };
    let (mut total, mut avail) = (0.0f32, 0.0f32);
    for line in txt.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
        }
    }
    if total > 0.0 {
        ((total - avail) / total * 100.0).clamp(0.0, 100.0)
    } else {
        42.0
    }
}

pub fn collect_live() -> FleetSnapshot {
    if let Ok(path) = std::env::var("CYBERCENTER_FLEET_FILE")
        && let Ok(text) = std::fs::read_to_string(&path)
        && let Some(snap) = parse_fleet_ndjson(&path, &text)
    {
        return snap;
    }
    let mut base = demo_fleet();
    base.source_label = "Set CYBERCENTER_FLEET_FILE=fleet.ndjson (demo rack)".into();
    base
}

pub fn parse_fleet_ndjson(source: &str, text: &str) -> Option<FleetSnapshot> {
    let mut blades = Vec::new();
    let mut u = 42u8;
    for line in text.lines().take(16) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue;
        };
        let cpu = v["cpu_pct"].as_f64().unwrap_or(0.0) as f32;
        let mem = v["mem_pct"].as_f64().unwrap_or(0.0) as f32;
        let temp = v["temp_c"].as_f64().unwrap_or(45.0) as f32;
        let net = v["net_gbps"].as_f64().unwrap_or(0.5) as f32;
        blades.push(FleetBlade {
            unit_u: u,
            height_u: 2,
            host: v["host"].as_str().unwrap_or("node").into(),
            role: v["role"].as_str().unwrap_or("worker").into(),
            os: v["os"].as_str().unwrap_or("linux").into(),
            cpu_pct: cpu,
            mem_pct: mem,
            temp_c: temp,
            net_gbps: net,
            fault: temp >= 82.0 || cpu >= 92.0 || mem >= 94.0,
        });
        u = u.saturating_sub(2);
    }
    (!blades.is_empty()).then(|| summarize(blades, true, source.into()))
}

fn summarize(blades: Vec<FleetBlade>, live: bool, source_label: String) -> FleetSnapshot {
    let total_gbps = blades.iter().map(|b| b.net_gbps).sum();
    let fault_count = blades.iter().filter(|b| b.fault).count();
    FleetSnapshot {
        live,
        source_label,
        blades,
        total_gbps,
        fault_count,
    }
}

pub fn demo_fleet() -> FleetSnapshot {
    let rows = [
        (
            42,
            1,
            "tor-sw-01",
            "ToR 100GbE",
            "SONiC",
            14.0,
            28.0,
            41.0,
            24.8,
            false,
        ),
        (
            40,
            2,
            "edge-gw-01",
            "BGP/Envoy",
            "Linux",
            36.0,
            42.0,
            48.0,
            8.4,
            false,
        ),
        (
            38,
            2,
            "api-core-01",
            "Rust API",
            "Linux",
            54.0,
            58.0,
            56.0,
            4.2,
            false,
        ),
        (
            36,
            2,
            "api-core-02",
            "Rust API",
            "Linux",
            49.0,
            55.0,
            54.0,
            3.9,
            false,
        ),
        (
            34,
            4,
            "gpu-infer-01",
            "2xRTX/CUDA",
            "Linux",
            94.5,
            88.0,
            84.2,
            6.8,
            true,
        ),
        (
            30,
            4,
            "gpu-infer-02",
            "2xRTX/CUDA",
            "Linux",
            78.2,
            74.0,
            72.5,
            5.1,
            false,
        ),
        (
            26,
            2,
            "build-mac-m4",
            "ARM64 Lab",
            "macOS",
            42.0,
            51.0,
            47.0,
            1.8,
            false,
        ),
        (
            24,
            2,
            "build-win-11",
            "x64 Lab",
            "Win11",
            31.0,
            46.0,
            49.0,
            1.4,
            false,
        ),
        (
            22,
            2,
            "pg-primary",
            "Postgres17",
            "Linux",
            38.5,
            79.0,
            55.0,
            3.4,
            false,
        ),
        (
            20,
            2,
            "pg-replica",
            "Standby",
            "Linux",
            22.0,
            71.0,
            48.0,
            2.6,
            false,
        ),
        (
            18,
            2,
            "nvme-ceph-01",
            "Storage",
            "Linux",
            28.0,
            64.0,
            46.0,
            9.2,
            false,
        ),
        (
            16,
            2,
            "nvme-ceph-02",
            "Storage",
            "Linux",
            26.0,
            62.0,
            45.0,
            8.8,
            false,
        ),
    ];
    let blades = rows
        .into_iter()
        .map(
            |(unit_u, height_u, host, role, os, cpu_pct, mem_pct, temp_c, net_gbps, fault)| {
                FleetBlade {
                    unit_u,
                    height_u,
                    host: host.into(),
                    role: role.into(),
                    os: os.into(),
                    cpu_pct,
                    mem_pct,
                    temp_c,
                    net_gbps,
                    fault,
                }
            },
        )
        .collect();
    summarize(blades, false, "42U Datacenter Rack Fixture".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_and_parses_ndjson_fleet_telemetry() {
        let line = emit_local_host_json();
        let snap = parse_fleet_ndjson("test.ndjson", &line).unwrap();
        assert_eq!(snap.blades.len(), 1);
        assert!(!snap.blades[0].host.is_empty());
    }
}
