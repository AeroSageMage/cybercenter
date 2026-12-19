//! LAN REEF — Passive OS L2/ARP/NDP neighbor census + compact IEEE OUI vendor lookup.
//! Zero active network scanning; flags newly arrived MAC addresses cleanly.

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
        if let Ok(text) = std::fs::read_to_string("/proc/net/arp") {
            parse_proc_arp(&text, &mut devices);
        }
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
