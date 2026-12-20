//! LAN REEF — Passive OS L2/ARP/NDP neighbor census + compact IEEE OUI vendor lookup.
//! No active scanning unless `CYBERCENTER_LAN_SWEEP=1`; flags newly arrived MAC addresses.

#[derive(Clone, Debug)]
pub struct LanDevice {
    pub ip: String,
    pub mac: String,
    pub vendor: &'static str,
    pub iface: String,
    pub service: String,
    pub is_gateway: bool,
    pub newly_seen: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LanSnapshot {
    pub live: bool,
    pub devices: Vec<LanDevice>,
}

pub fn lookup_oui(mac: &str) -> &'static str {
    let norm: String = mac
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(6)
        .collect::<String>()
        .to_ascii_uppercase();
    match norm.as_str() {
        "B827EB" | "DCA632" | "E45F01" | "28CDC1" => "Raspberry Pi",
        "001B63" | "3C0754" | "A483E7" | "F01898" | "703EAC" => "Apple",
        "00155D" => "Microsoft Hyper-V",
        "525400" => "QEMU / KVM",
        "000C29" | "005056" => "VMware",
        "18E829" | "7483C2" | "F09FC2" | "68D79A" => "Ubiquiti",
        "9C2DCD" | "001B21" | "3C970E" | "A0369F" => "Intel Corp",
        "240AC4" | "30AEA4" | "7C9EBD" => "Espressif IoT",
        "00E04C" | "4C5262" => "Realtek",
        "001132" => "Synology NAS",
        "D8BB01" | "B0BE76" => "TP-Link",
        _ => "Unknown OUI",
    }
}

pub fn collect_live() -> LanSnapshot {
    #[cfg(target_os = "linux")]
    {
        let mut devices = Vec::new();
        let routes = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
        enrich::maybe_sweep(&routes);
        if let Ok(text) = std::fs::read_to_string("/proc/net/arp") {
            parse_proc_arp(&text, &mut devices);
        }
        enrich::apply(&mut devices, &routes);
        LanSnapshot {
            live: true,
            devices,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        LanSnapshot {
            live: true,
            devices: Vec::new(),
        }
    }
}

/// Live-only enrichment: full IEEE vendor names (from nmap's OUI file when
/// installed), real default gateway from the routing table, hostnames from
/// the system resolver (the router's DHCP/DNS usually knows them), and an
/// opt-in ARP sweep (`CYBERCENTER_LAN_SWEEP=1`) of directly attached subnets.
#[cfg(target_os = "linux")]
mod enrich {
    use super::LanDevice;
    use std::{
        collections::HashMap,
        net::{Ipv4Addr, SocketAddrV4, UdpSocket},
        sync::{Mutex, OnceLock},
        time::{Duration, Instant},
    };

    type NameCache = HashMap<String, (Instant, Option<String>)>;

    const NAME_TTL: Duration = Duration::from_secs(600);
    const SWEEP_EVERY: Duration = Duration::from_secs(300);
    const VENDOR_FILES: &[&str] = &[
        "/usr/share/nmap/nmap-mac-prefixes",
        "/usr/share/ieee-data/oui.txt",
    ];

    pub(super) fn apply(devices: &mut [LanDevice], routes: &str) {
        let gateways = default_gateways(routes);
        for d in devices.iter_mut() {
            if d.vendor == "Unknown OUI" {
                d.vendor = vendor(&d.mac);
            }
            if !gateways.is_empty() {
                d.is_gateway = gateways.iter().any(|g| g.to_string() == d.ip);
            }
            let name = hostname(&d.ip);
            d.service = match (name, d.is_gateway) {
                (Some(n), true) => format!("{n} (gateway)"),
                (Some(n), false) => n,
                (None, true) => "_gateway".into(),
                (None, false) => "no hostname".into(),
            };
        }
    }

    fn vendor(mac: &str) -> &'static str {
        let hex: String = mac
            .chars()
            .filter(char::is_ascii_hexdigit)
            .take(6)
            .collect::<String>()
            .to_ascii_uppercase();
        // Locally administered bit: randomized "private" Wi-Fi addresses.
        if u8::from_str_radix(hex.get(..2).unwrap_or("00"), 16).is_ok_and(|b| b & 0x02 != 0) {
            return "Private MAC";
        }
        vendor_db().get(&hex).map_or("Unknown OUI", |v| v.as_ref())
    }

    fn vendor_db() -> &'static HashMap<String, Box<str>> {
        static DB: OnceLock<HashMap<String, Box<str>>> = OnceLock::new();
        DB.get_or_init(|| {
            let mut db = HashMap::new();
            for path in VENDOR_FILES {
                let Ok(text) = std::fs::read_to_string(path) else {
                    continue;
                };
                for line in text.lines() {
                    // nmap: "001D63 Miele & Cie. KG"; IEEE: "00-1D-63   (hex)\t\tMiele"
                    let line = line.trim();
                    let (key, rest) = if let Some((k, v)) = line.split_once("(hex)") {
                        (k.replace('-', "").trim().to_string(), v.trim())
                    } else if let Some((k, v)) = line.split_once(' ') {
                        (k.to_string(), v.trim())
                    } else {
                        continue;
                    };
                    if key.len() == 6
                        && key.chars().all(|c| c.is_ascii_hexdigit())
                        && !rest.is_empty()
                    {
                        db.entry(key.to_ascii_uppercase())
                            .or_insert_with(|| rest.into());
                    }
                }
                if !db.is_empty() {
                    break;
                }
            }
            db
        })
    }

    fn hostname(ip: &str) -> Option<String> {
        static CACHE: OnceLock<Mutex<NameCache>> = OnceLock::new();
        let cache = CACHE.get_or_init(Default::default);
        if let Ok(map) = cache.lock()
            && let Some((at, name)) = map.get(ip)
            && at.elapsed() < NAME_TTL
        {
            return name.clone();
        }
        let name = resolve(ip);
        if let Ok(mut map) = cache.lock() {
            map.insert(ip.to_string(), (Instant::now(), name.clone()));
        }
        name
    }

    /// Reverse lookup through the system resolver (nsswitch: DNS, mDNS, hosts).
    fn resolve(ip: &str) -> Option<String> {
        ip.parse::<Ipv4Addr>().ok()?;
        let out = std::process::Command::new("timeout")
            .args(["2", "getent", "hosts", ip])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let full = text.split_whitespace().nth(1)?;
        let short = full.split('.').next().unwrap_or(full);
        let clean: String = short
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(40)
            .collect();
        (!clean.is_empty()).then_some(clean)
    }

    struct Route {
        iface: String,
        dest: Ipv4Addr,
        gateway: Ipv4Addr,
        mask: Ipv4Addr,
    }

    fn routes(text: &str) -> Vec<Route> {
        let hex = |s: &str| {
            u32::from_str_radix(s, 16)
                .ok()
                .map(|v| Ipv4Addr::from(v.swap_bytes()))
        };
        text.lines()
            .skip(1)
            .filter_map(|line| {
                let c: Vec<&str> = line.split_whitespace().collect();
                Some(Route {
                    iface: (*c.first()?).to_string(),
                    dest: hex(c.get(1)?)?,
                    gateway: hex(c.get(2)?)?,
                    mask: hex(c.get(7)?)?,
                })
            })
            .collect()
    }

    fn default_gateways(text: &str) -> Vec<Ipv4Addr> {
        routes(text)
            .into_iter()
            .filter(|r| r.dest.is_unspecified() && !r.gateway.is_unspecified())
            .map(|r| r.gateway)
            .collect()
    }

    pub(super) fn maybe_sweep(text: &str) {
        let on = std::env::var("CYBERCENTER_LAN_SWEEP")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("on"));
        if !on {
            return;
        }
        static LAST: Mutex<Option<Instant>> = Mutex::new(None);
        {
            let Ok(mut last) = LAST.lock() else { return };
            if last.is_some_and(|t| t.elapsed() < SWEEP_EVERY) {
                return;
            }
            *last = Some(Instant::now());
        }
        // Directly attached private subnets of /22 or smaller only.
        let targets: Vec<Ipv4Addr> = routes(text)
            .into_iter()
            .filter(|r| r.iface != "lo" && r.gateway.is_unspecified() && r.dest.is_private())
            .filter(|r| u32::from(r.mask).leading_ones() >= 22)
            .flat_map(|r| {
                let net = u32::from(r.dest);
                let size = !u32::from(r.mask);
                (1..size).map(move |h| Ipv4Addr::from(net | h))
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        std::thread::spawn(move || {
            let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
                return;
            };
            for ip in targets {
                // One tiny datagram to the discard port makes the kernel ARP the
                // host; replies populate /proc/net/arp. No raw sockets needed.
                let _ = sock.send_to(b"", SocketAddrV4::new(ip, 9));
                std::thread::sleep(Duration::from_millis(4));
            }
        });
    }
}

#[cfg(not(target_os = "linux"))]
mod enrich {}

pub fn parse_proc_arp(text: &str, out: &mut Vec<LanDevice>) {
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 6 {
            continue;
        }
        let ip = cols[0];
        let flags = cols[2];
        let mac = cols[3];
        let iface = cols[5];
        if flags == "0x0" || mac == "00:00:00:00:00:00" {
            continue;
        }
        let is_gateway = ip.ends_with(".1") || ip.ends_with(".254");
        out.push(LanDevice {
            ip: ip.into(),
            mac: mac.to_ascii_uppercase(),
            vendor: lookup_oui(mac),
            iface: iface.into(),
            service: if is_gateway {
                "_gateway".into()
            } else {
                "arp-complete".into()
            },
            is_gateway,
            newly_seen: false,
        });
    }
}

pub fn demo_lan() -> LanSnapshot {
    let rows = [
        (
            "192.168.44.1",
            "74:83:C2:10:4A:01",
            "eth0",
            "_gateway _dns",
            true,
            false,
        ),
        (
            "192.168.44.10",
            "00:11:32:88:2B:9E",
            "eth0",
            "_smb _nfs _ssh",
            false,
            false,
        ),
        (
            "192.168.44.15",
            "A4:83:E7:22:91:C4",
            "eth0",
            "_ssh _airplay (M4)",
            false,
            false,
        ),
        (
            "192.168.44.17",
            "9C:2D:CD:5B:44:24",
            "eth0",
            "_ssh (Win11)",
            false,
            false,
        ),
        (
            "192.168.44.22",
            "DC:A6:32:09:AF:11",
            "eth0",
            "_http _ntp (Pi)",
            false,
            false,
        ),
        (
            "192.168.44.31",
            "52:54:00:B1:00:11",
            "virbr0",
            "_libvirt-vm",
            false,
            false,
        ),
        (
            "192.168.44.44",
            "24:0A:C4:77:12:08",
            "wlan0",
            "_mqtt _esphome",
            false,
            false,
        ),
        (
            "192.168.44.89",
            "DE:AD:BE:44:91:7A",
            "wlan0",
            "UNSEEN MAC!",
            false,
            true,
        ),
    ];
    LanSnapshot {
        live: false,
        devices: rows
            .into_iter()
            .map(|(ip, mac, iface, svc, gw, new)| LanDevice {
                ip: ip.into(),
                mac: mac.into(),
                vendor: lookup_oui(mac),
                iface: iface.into(),
                service: svc.into(),
                is_gateway: gw,
                newly_seen: new,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linux_arp_table_and_looks_up_oui() {
        let raw = "IP address       HW type     Flags       HW address            Mask     Device\n\
                   192.168.1.1      0x1         0x2         74:83:c2:01:02:03     *        eth0\n\
                   192.168.1.9      0x1         0x0         00:00:00:00:00:00     *        eth0\n";
        let mut out = Vec::new();
        parse_proc_arp(raw, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].vendor, "Ubiquiti");
        assert!(out[0].is_gateway);
    }
}
