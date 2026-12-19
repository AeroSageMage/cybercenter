//! Live unprivileged local socket table & PID FD spine collector.
//! Reads `/proc/net/{tcp,tcp6,udp,udp6}` + `/proc/<pid>/fd` inodes on Linux
//! (with honest `uid:<N>` labeling for foreign-UID sockets) and deterministic
//! workstation fixtures for `--demo`.

use std::{collections::HashMap, net::Ipv4Addr};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SockProto {
    Tcp,
    Tcp6,
    Udp,
    Udp6,
}

impl SockProto {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Tcp => "TCP4",
            Self::Tcp6 => "TCP6",
            Self::Udp => "UDP4",
            Self::Udp6 => "UDP6",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SocketFlow {
    pub proto: SockProto,
    pub state: &'static str,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: String,
    pub remote_port: u16,
    pub pid: Option<u32>,
    pub process: String,
    pub uid: u32,
    pub inode: u64,
    pub rtt_ms: f32,
    pub kbps: f32,
    pub threat_hit: bool,
}

#[derive(Clone, Debug)]
pub struct FdEntry {
    pub fd: u32,
    pub kind: &'static str,
    pub target: String,
}

#[derive(Clone, Debug, Default)]
pub struct SocketSnapshot {
    pub live: bool,
    pub flows: Vec<SocketFlow>,
    pub fds: HashMap<u32, Vec<FdEntry>>,
    pub listen_count: usize,
    pub established_count: usize,
    pub threat_hits: usize,
}

impl SocketSnapshot {
    /// Cross-matches all remote socket IPs against live NetAPI compromised IPs.
    pub fn mark_threats(&mut self, bad_ips: &std::collections::HashSet<String>) {
        let mut hits = 0;
        for f in &mut self.flows {
            if !f.remote_addr.is_empty() && bad_ips.contains(&f.remote_addr) {
                f.threat_hit = true;
                hits += 1;
            }
        }
        self.threat_hits = hits;
    }
}

pub fn collect_live() -> SocketSnapshot {
    #[cfg(target_os = "linux")]
    {
        collect_linux()
    }
    #[cfg(not(target_os = "linux"))]
    {
        SocketSnapshot {
            live: true,
            ..SocketSnapshot::default()
        }
    }
}

#[cfg(target_os = "linux")]
fn collect_linux() -> SocketSnapshot {
    let (inode_map, fds) = scan_proc_fds();
    let mut flows = Vec::new();
    for (path, proto) in [
        ("/proc/net/tcp", SockProto::Tcp),
        ("/proc/net/udp", SockProto::Udp),
        ("/proc/net/tcp6", SockProto::Tcp6),
        ("/proc/net/udp6", SockProto::Udp6),
    ] {
        if let Ok(text) = std::fs::read_to_string(path) {
            parse_proc_net(&text, proto, &inode_map, &mut flows);
        }
    }
    flows.truncate(256);
    let listen_count = flows.iter().filter(|f| f.state == "LISTEN").count();
    let established_count = flows.iter().filter(|f| f.state == "ESTABLISHED").count();
    SocketSnapshot {
        live: true,
        flows,
        fds,
        listen_count,
        established_count,
        threat_hits: 0,
    }
}

#[cfg(target_os = "linux")]
type InodeProcMap = HashMap<u64, (u32, String)>;
#[cfg(target_os = "linux")]
type PidFdMap = HashMap<u32, Vec<FdEntry>>;

#[cfg(target_os = "linux")]
fn scan_proc_fds() -> (InodeProcMap, PidFdMap) {
    let mut inodes = HashMap::new();
    let mut fds = HashMap::new();
    let Ok(rd) = std::fs::read_dir("/proc") else {
        return (inodes, fds);
    };
    for ent in rd.flatten() {
        let Ok(pid) = ent.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        scan_pid_fds(pid, &mut inodes, &mut fds);
    }
    (inodes, fds)
}

#[cfg(target_os = "linux")]
fn scan_pid_fds(
    pid: u32,
    inodes: &mut HashMap<u64, (u32, String)>,
    fds: &mut HashMap<u32, Vec<FdEntry>>,
) {
    let Ok(rd) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
        return;
    };
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| format!("pid:{pid}"));
    let mut list = Vec::new();
    for ent in rd.flatten().take(48) {
        let Ok(fd_num) = ent.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(target) = std::fs::read_link(ent.path()) else {
            continue;
        };
        let t = target.to_string_lossy().into_owned();
        if let Some(ino) = parse_socket_inode(&t) {
            inodes.insert(ino, (pid, comm.clone()));
            list.push(FdEntry {
                fd: fd_num,
                kind: "SOCK",
                target: format!("socket:[{ino}]"),
            });
        } else {
            list.push(FdEntry {
                fd: fd_num,
                kind: classify_fd(&t),
                target: redact_fd_path(&t),
            });
        }
    }
    if !list.is_empty() {
        fds.insert(pid, list);
    }
}

pub fn parse_proc_net(
    text: &str,
    proto: SockProto,
    inodes: &HashMap<u64, (u32, String)>,
    out: &mut Vec<SocketFlow>,
) {
    let v6 = matches!(proto, SockProto::Tcp6 | SockProto::Udp6);
    for line in text.lines().skip(1) {
        if let Some(flow) = parse_proc_line(line, proto, v6, inodes) {
            out.push(flow);
        }
    }
}

fn parse_proc_line(
    line: &str,
    proto: SockProto,
    v6: bool,
    inodes: &HashMap<u64, (u32, String)>,
) -> Option<SocketFlow> {
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 10 {
        return None;
    }
    let (local_addr, local_port) = parse_hex_endpoint(cols[1], v6)?;
    let (remote_addr, remote_port) = parse_hex_endpoint(cols[2], v6)?;
    let state = tcp_state_name(u8::from_str_radix(cols[3], 16).unwrap_or(0));
    let uid = cols[7].parse::<u32>().unwrap_or(0);
    let inode = cols[9].parse::<u64>().unwrap_or(0);
    let (pid, process) = inodes
        .get(&inode)
        .map(|(p, n)| (Some(*p), n.clone()))
        .unwrap_or_else(|| (None, format!("uid:{uid}")));
    Some(SocketFlow {
        proto,
        state,
        local_addr,
        local_port,
        remote_addr,
        remote_port,
        pid,
        process,
        uid,
        inode,
        rtt_ms: 0.0,
        kbps: 0.0,
        threat_hit: false,
    })
}

fn parse_hex_endpoint(s: &str, v6: bool) -> Option<(String, u16)> {
    let (ip_hex, port_hex) = s.split_once(':')?;
    let port = u16::from_str_radix(port_hex, 16).ok()?;
    let addr = if v6 {
        decode_v6_hex(ip_hex)
    } else {
        let raw = u32::from_str_radix(ip_hex, 16).ok()?;
        Ipv4Addr::from(raw.to_le_bytes()).to_string()
    };
    Some((addr, port))
}

fn decode_v6_hex(hex: &str) -> String {
    if hex == "00000000000000000000000000000000" {
        return "::".into();
    }
    if hex == "00000000000000000000000001000000" {
        return "::1".into();
    }
    if hex.len() == 32
        && hex.starts_with("0000000000000000FFFF0000")
        && let Ok(v4) = u32::from_str_radix(&hex[24..32], 16)
    {
        return Ipv4Addr::from(v4.to_le_bytes()).to_string();
    }
    format!("v6:{}", &hex[..hex.len().min(12)])
}

fn tcp_state_name(code: u8) -> &'static str {
    match code {
        0x01 => "ESTABLISHED",
        0x02 => "SYN_SENT",
        0x03 => "SYN_RECV",
        0x06 => "TIME_WAIT",
        0x07 => "CLOSE",
        0x08 => "CLOSE_WAIT",
        0x0A => "LISTEN",
        _ => "OTHER",
    }
}

#[cfg(target_os = "linux")]
fn parse_socket_inode(target: &str) -> Option<u64> {
    target
        .strip_prefix("socket:[")
        .and_then(|s| s.strip_suffix(']'))
        .and_then(|s| s.parse().ok())
}

#[cfg(target_os = "linux")]
fn classify_fd(target: &str) -> &'static str {
    if target.starts_with("pipe:") {
        "PIPE"
    } else if target.starts_with("anon_inode:") {
        "ANON"
    } else if target.starts_with("/dev/") {
        "DEV"
    } else {
        "FILE"
    }
}

pub fn redact_fd_path(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    if lower.contains(".pem")
        || lower.contains(".key")
        || lower.contains("id_rsa")
        || lower.contains("id_ed25519")
        || lower.contains("credentials")
        || lower.contains(".env")
    {
        return "[REDACTED-SECRET]".into();
    }
    path.to_string()
}

pub fn demo_sockets() -> SocketSnapshot {
    let rows = [
        (
            SockProto::Tcp,
            "ESTABLISHED",
            "10.0.4.12",
            52184,
            "140.82.114.4",
            443,
            Some(4120),
            "git-remote",
            18.4,
            240.0,
            false,
        ),
        (
            SockProto::Tcp,
            "ESTABLISHED",
            "10.0.4.12",
            54812,
            "1.1.1.1",
            443,
            Some(2210),
            "firefox",
            9.2,
            680.0,
            false,
        ),
        (
            SockProto::Tcp,
            "ESTABLISHED",
            "10.0.4.12",
            49110,
            "185.220.101.44",
            8443,
            Some(9941),
            "py-worker",
            64.5,
            42.0,
            true,
        ),
        (
            SockProto::Tcp,
            "ESTABLISHED",
            "10.0.4.12",
            44320,
            "192.168.44.15",
            22,
            Some(3018),
            "ssh",
            1.1,
            1450.0,
            false,
        ),
        (
            SockProto::Tcp,
            "SYN_SENT",
            "10.0.4.12",
            58902,
            "91.198.174.192",
            443,
            Some(2210),
            "firefox",
            42.0,
            4.0,
            false,
        ),
        (
            SockProto::Tcp,
            "LISTEN",
            "127.0.0.1",
            5432,
            "0.0.0.0",
            0,
            Some(1180),
            "postgres",
            0.0,
            0.0,
            false,
        ),
        (
            SockProto::Tcp,
            "LISTEN",
            "0.0.0.0",
            22,
            "0.0.0.0",
            0,
            None,
            "uid:0",
            0.0,
            0.0,
            false,
        ),
        (
            SockProto::Udp,
            "ESTABLISHED",
            "10.0.4.12",
            51820,
            "198.51.100.77",
            51820,
            Some(884),
            "wireguard",
            14.8,
            920.0,
            false,
        ),
        (
            SockProto::Tcp,
            "TIME_WAIT",
            "10.0.4.12",
            53310,
            "151.101.1.69",
            443,
            Some(5102),
            "cargo",
            11.4,
            0.0,
            false,
        ),
        (
            SockProto::Tcp,
            "ESTABLISHED",
            "10.0.4.12",
            50214,
            "34.117.59.81",
            443,
            Some(6412),
            "cybercenter",
            16.0,
            38.0,
            false,
        ),
    ];
    let flows: Vec<SocketFlow> = rows
        .iter()
        .enumerate()
        .map(
            |(i, &(proto, state, la, lp, ra, rp, pid, proc_n, rtt_ms, kbps, threat_hit))| {
                SocketFlow {
                    proto,
                    state,
                    local_addr: la.into(),
                    local_port: lp,
                    remote_addr: ra.into(),
                    remote_port: rp,
                    pid,
                    process: proc_n.into(),
                    uid: if pid.is_none() { 0 } else { 1000 },
                    inode: 40_000 + i as u64,
                    rtt_ms,
                    kbps,
                    threat_hit,
                }
            },
        )
        .collect();
    let mut fds = HashMap::new();
    fds.insert(
        9941,
        vec![
            FdEntry {
                fd: 0,
                kind: "DEV",
                target: "/dev/null".into(),
            },
            FdEntry {
                fd: 3,
                kind: "SOCK",
                target: "socket:[40002] -> 185.220.101.44:8443".into(),
            },
            FdEntry {
                fd: 4,
                kind: "FILE",
                target: "/var/tmp/worker.state".into(),
            },
            FdEntry {
                fd: 5,
                kind: "PIPE",
                target: "pipe:[88120]".into(),
            },
            FdEntry {
                fd: 6,
                kind: "FILE",
                target: "[REDACTED-SECRET]".into(),
            },
        ],
    );
    fds.insert(
        2210,
        vec![
            FdEntry {
                fd: 12,
                kind: "SOCK",
                target: "socket:[40001] -> 1.1.1.1:443".into(),
            },
            FdEntry {
                fd: 14,
                kind: "SOCK",
                target: "socket:[40004] -> 91.198.174.192:443".into(),
            },
            FdEntry {
                fd: 19,
                kind: "ANON",
                target: "anon_inode:[eventpoll]".into(),
            },
        ],
    );
    SocketSnapshot {
        live: false,
        listen_count: 2,
        established_count: 6,
        threat_hits: 1,
        flows,
        fds,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_net_tcp_and_redacts_secrets() {
        let sample = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
                       0: 0100007F:1538 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 99123 1\n";
        let mut inodes = HashMap::new();
        inodes.insert(99123, (4242, "postgres".into()));
        let mut flows = Vec::new();
        parse_proc_net(sample, SockProto::Tcp, &inodes, &mut flows);
        assert_eq!(flows.len(), 1);
        assert_eq!(flows[0].local_addr, "127.0.0.1");
        assert_eq!(flows[0].local_port, 5432);
        assert_eq!(flows[0].state, "LISTEN");
        assert_eq!(flows[0].pid, Some(4242));
        assert_eq!(
            redact_fd_path("/home/u/.ssh/id_ed25519"),
            "[REDACTED-SECRET]"
        );
    }
}
