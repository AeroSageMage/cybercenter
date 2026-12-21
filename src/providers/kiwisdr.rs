//! RF FOUNDRY live source: public KiwiSDR receivers (0–30 MHz) over their
//! websocket API. One background worker keeps an audio (`SND`) and a waterfall
//! (`W/F`) stream open while the RF Foundry panel is on screen, retunes them when
//! the selected station or band changes, and pipes demodulated audio to
//! `pw-play` / `aplay` when sound is switched on. It disconnects (freeing the
//! receiver slot) a few seconds after the panel stops asking for data.
//!
//! The station and band list lives in `<config dir>/cybercenter/rf.toml`, which
//! is created with defaults on first use and re-read whenever it changes.

use serde::Deserialize;
use std::{
    collections::VecDeque,
    io::{ErrorKind, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// Downsampled waterfall width handed to the renderer.
pub const WF_BINS: usize = 256;
/// Waterfall history kept for the 2D view.
pub const WF_ROWS: usize = 64;
const KIWI_FFT: usize = 1024;
const IDLE_DISCONNECT: Duration = Duration::from_secs(8);
const LIST_URL: &str = "http://rx.linkfanel.net/kiwisdr_com.js";
const LIST_TTL: Duration = Duration::from_secs(30 * 60);
const MAX_CANDIDATES: usize = 6;

// ---------------------------------------------------------------- settings

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    KiwiSdr,
    RtlTcp,
    Demo,
}

/// One monitored station (narrow span around a frequency) or band (a range).
#[derive(Clone, Debug, PartialEq)]
pub struct RfEntry {
    pub label: String,
    pub freq_khz: f64,
    pub span_khz: Option<f64>,
    pub mode: String,
    pub band: bool,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RfSettings {
    pub source: Source,
    pub receiver: Option<String>,
    pub audio: bool,
    pub entries: Vec<RfEntry>,
    pub path: PathBuf,
    pub error: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawFile {
    source: Option<String>,
    receiver: Option<String>,
    audio: Option<bool>,
    #[serde(default)]
    station: Vec<RawStation>,
    #[serde(default)]
    band: Vec<RawBand>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStation {
    name: String,
    khz: f64,
    mode: Option<String>,
    span_khz: Option<f64>,
    note: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBand {
    name: String,
    start_khz: f64,
    end_khz: f64,
    mode: Option<String>,
    note: Option<String>,
}

pub const DEFAULT_RF_TOML: &str = r#"# CyberCenter RF FOUNDRY stations and bands.
# Edit freely: the panel re-reads this file within a few seconds.
#
# source   = "kiwisdr" (public receivers, 0-30 MHz), "rtl_tcp" (local
#            dongle via CYBERCENTER_RTL_TCP) or "demo" (synthetic, offline)
# receiver = "host:port" pins one KiwiSDR; leave it out to use the nearest
#            receiver with a free slot (from http://kiwisdr.com/public/)
# audio    = true starts with sound on ([F] toggles it in the panel)
#
# mode: usb, lsb, am, amn, cw, nbfm.  [[station]] span_khz is the waterfall
# width around the station (default ~15 kHz).  [[band]] shows a whole range;
# its audio is tuned to the middle of the band.

source = "kiwisdr"
# receiver = "178.17.3.34:8073"
audio = false

[[station]]
name = "UVB-76 The Buzzer"
khz = 4625
mode = "usb"
note = "Russian military, buzzer 24/7, voice msgs rare; best at night"

[[station]]
name = "The Pip (S30)"
khz = 5448
mode = "usb"
note = "Russian military beeper; 3756 kHz at night"

[[station]]
name = "Shannon VOLMET"
khz = 5505
mode = "usb"
note = "Aviation weather, voice, continuous"

[[station]]
name = "RWM time signal"
khz = 4996
mode = "am"
note = "Moscow time pips"

[[station]]
name = "DCF77 time signal"
khz = 77.5
mode = "cw"
span_khz = 4
note = "Germany, 1 s pulses"

[[band]]
name = "49 m broadcast"
start_khz = 5900
end_khz = 6200
mode = "am"

[[band]]
name = "40 m amateur"
start_khz = 7000
end_khz = 7200
mode = "lsb"

[[band]]
name = "31 m broadcast"
start_khz = 9400
end_khz = 9900
mode = "am"
"#;

fn rf_path() -> PathBuf {
    crate::config::config_root().join("cybercenter/rf.toml")
}

fn mode_of(m: Option<String>, band: bool) -> String {
    let m = m.unwrap_or_default().to_ascii_lowercase();
    if MODES.iter().any(|(n, ..)| *n == m) {
        m
    } else if band {
        "am".into()
    } else {
        "usb".into()
    }
}

pub fn parse_settings(text: &str, path: PathBuf) -> RfSettings {
    let (raw, error) = match toml::from_str::<RawFile>(text) {
        Ok(r) => (r, None),
        Err(e) => (
            toml::from_str::<RawFile>(DEFAULT_RF_TOML).unwrap_or_default(),
            Some(format!("rf.toml: {}", e.message())),
        ),
    };
    let source = match raw
        .source
        .as_deref()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("demo") => Source::Demo,
        Some("rtl_tcp" | "rtl-tcp" | "rtl") => Source::RtlTcp,
        _ => Source::KiwiSdr,
    };
    let mut entries: Vec<RfEntry> = raw
        .station
        .into_iter()
        .filter(|s| s.khz > 0.0 && s.khz < 32_000.0)
        .map(|s| RfEntry {
            label: s.name,
            freq_khz: s.khz,
            span_khz: s.span_khz.filter(|v| *v > 0.0),
            mode: mode_of(s.mode, false),
            band: false,
            note: s.note.unwrap_or_default(),
        })
        .collect();
    entries.extend(
        raw.band
            .into_iter()
            .filter(|b| b.end_khz > b.start_khz && b.start_khz >= 0.0)
            .map(|b| RfEntry {
                label: b.name,
                freq_khz: (b.start_khz + b.end_khz) / 2.0,
                span_khz: Some(b.end_khz - b.start_khz),
                mode: mode_of(b.mode, true),
                band: true,
                note: b.note.unwrap_or_default(),
            }),
    );
    if entries.is_empty() && error.is_none() {
        let mut d = parse_settings(DEFAULT_RF_TOML, path.clone());
        d.source = source;
        d.receiver = raw.receiver.clone();
        d.audio = raw.audio.unwrap_or(false);
        return d;
    }
    RfSettings {
        source,
        receiver: raw.receiver.filter(|r| !r.trim().is_empty()),
        audio: raw.audio.unwrap_or(false),
        entries,
        path,
        error,
    }
}

/// Current settings, re-read from disk at most every 2 s when the file changed.
pub fn settings() -> Arc<RfSettings> {
    struct Cache {
        checked: Instant,
        mtime: Option<SystemTime>,
        value: Arc<RfSettings>,
    }
    static CACHE: OnceLock<Mutex<Option<Cache>>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = guard.as_ref()
        && c.checked.elapsed() < Duration::from_secs(2)
    {
        return c.value.clone();
    }
    let path = rf_path();
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    if let Some(c) = guard.as_mut()
        && c.mtime == mtime
    {
        c.checked = Instant::now();
        return c.value.clone();
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&path, DEFAULT_RF_TOML);
            DEFAULT_RF_TOML.to_string()
        }
    };
    let value = Arc::new(parse_settings(&text, path.clone()));
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    *guard = Some(Cache {
        checked: Instant::now(),
        mtime,
        value: value.clone(),
    });
    value
}

// ---------------------------------------------------------------- tuning

/// (name, kiwi mod, low_cut Hz, high_cut Hz, tuning offset kHz)
const MODES: [(&str, &str, i32, i32, f64); 6] = [
    ("usb", "usb", 300, 2700, 0.0),
    ("lsb", "lsb", -2700, -300, 0.0),
    ("am", "am", -4900, 4900, 0.0),
    ("amn", "amn", -2500, 2500, 0.0),
    ("cw", "usb", 300, 700, -0.5),
    ("nbfm", "nbfm", -6000, 6000, 0.0),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Tune {
    pub freq_khz: f64,
    pub mode: String,
    /// Kiwi waterfall zoom (span = bandwidth / 2^zoom).
    pub zoom: u8,
    pub audio: bool,
}

/// Waterfall zoom for an entry, with the panel's `+`/`-` offset applied.
pub fn zoom_for(entry: &RfEntry, bandwidth_khz: f64, user: i8) -> u8 {
    let want = entry.span_khz.unwrap_or(15.0).max(1.0);
    let z = (bandwidth_khz / want).log2();
    let base = if entry.band { z.floor() } else { z.round() };
    (base as i32 + i32::from(user)).clamp(0, 14) as u8
}

// ---------------------------------------------------------------- shared state

#[derive(Clone, Debug, Default)]
pub struct LiveRx {
    pub connected: bool,
    pub status: String,
    pub receiver: String,
    pub receiver_name: String,
    pub bandwidth_khz: f64,
    /// Rows of `WF_BINS` dBm values, newest last.
    pub rows: VecDeque<Vec<f32>>,
    pub start_khz: f64,
    pub span_khz: f64,
    pub smeter_dbm: Option<f32>,
    pub audio_playing: bool,
    pub audio_level: f32,
    pub tuned: Option<Tune>,
}

struct Shared {
    want: Option<Tune>,
    seen: Instant,
    running: bool,
    live: LiveRx,
}

fn shared() -> &'static Mutex<Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(Shared {
            want: None,
            seen: Instant::now(),
            running: false,
            live: LiveRx {
                bandwidth_khz: 30_000.0,
                status: "connecting".into(),
                ..LiveRx::default()
            },
        })
    })
}

fn lock() -> std::sync::MutexGuard<'static, Shared> {
    shared().lock().unwrap_or_else(|e| e.into_inner())
}

/// Called by the panel every frame it is drawn: records what to tune to and
/// starts the worker if needed.
pub fn request(tune: Tune, observer: (f64, f64)) {
    let mut s = lock();
    s.want = Some(tune);
    s.seen = Instant::now();
    if !s.running {
        s.running = true;
        s.live.status = "finding receiver".into();
        let fixed = settings().receiver.clone();
        let _ = thread::Builder::new()
            .name("kiwisdr".into())
            .spawn(move || worker(fixed, observer));
    }
}

pub fn live() -> LiveRx {
    lock().live.clone()
}

pub fn bandwidth_khz() -> f64 {
    let b = lock().live.bandwidth_khz;
    if b > 1000.0 { b } else { 30_000.0 }
}

fn set_status(msg: impl Into<String>) {
    lock().live.status = msg.into();
}

fn idle() -> bool {
    lock().seen.elapsed() > IDLE_DISCONNECT
}

// ---------------------------------------------------------------- receiver list

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub host: String,
    pub port: u16,
    pub name: String,
    pub dist_km: f64,
    /// Receivable range in kHz; `None` when unknown (a receiver pinned in rf.toml).
    pub range_khz: Option<(f64, f64)>,
}

impl Candidate {
    fn covers(&self, freq_khz: f64) -> bool {
        self.range_khz
            .is_none_or(|(lo, hi)| (lo..=hi).contains(&freq_khz))
    }
}

/// Why a connected session ended without an error.
#[derive(Debug, Eq, PartialEq)]
enum End {
    Idle,
    /// The newly selected station is outside this receiver's range.
    OutOfRange,
}

fn parse_range_khz(bands: &str) -> Option<(f64, f64)> {
    let (lo, hi) = bands.split_once('-')?;
    let lo: f64 = lo.trim().parse().ok()?;
    let hi: f64 = hi.trim().parse().ok()?;
    Some((lo / 1000.0, hi / 1000.0))
}

pub fn parse_host_port(url: &str) -> Option<(String, u16)> {
    let s = url
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_start_matches("ws://");
    let s = s.split('/').next()?;
    if s.is_empty() {
        return None;
    }
    match s.rsplit_once(':') {
        Some((h, p)) => Some((h.to_string(), p.parse().ok()?)),
        None => Some((s.to_string(), 8073)),
    }
}

fn strip_trailing_commas(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut in_str = false;
    let mut esc = false;
    for (i, ch) in s.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
        } else if ch == ',' {
            let next = b[i + 1..].iter().find(|c| !c.is_ascii_whitespace());
            if matches!(next, Some(b'}' | b']')) {
                continue;
            }
        }
        out.push(ch);
    }
    out
}

fn haversine_km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, lo1, la2, lo2) = (
        a.0.to_radians(),
        a.1.to_radians(),
        b.0.to_radians(),
        b.1.to_radians(),
    );
    let h = ((la2 - la1) / 2.0).sin().powi(2)
        + la1.cos() * la2.cos() * ((lo2 - lo1) / 2.0).sin().powi(2);
    12_742.0 * h.sqrt().asin()
}

/// Nearest public receivers with a free slot that cover `freq_khz`.
pub fn rank_candidates(list_js: &str, observer: (f64, f64), freq_khz: f64) -> Vec<Candidate> {
    let (Some(a), Some(z)) = (list_js.find('['), list_js.rfind(']')) else {
        return Vec::new();
    };
    let Ok(serde_json::Value::Array(items)) =
        serde_json::from_str::<serde_json::Value>(&strip_trailing_commas(&list_js[a..=z]))
    else {
        return Vec::new();
    };
    let field = |v: &serde_json::Value, k: &str| {
        v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
    };
    let mut out: Vec<Candidate> = items
        .iter()
        .filter_map(|v| {
            if field(v, "offline") != "no" || field(v, "status") != "active" {
                return None;
            }
            let users: u32 = field(v, "users").parse().ok()?;
            let max: u32 = field(v, "users_max").parse().ok()?;
            if users >= max {
                return None;
            }
            let range_khz = parse_range_khz(&field(v, "bands"));
            let gps = field(v, "gps");
            let nums: Vec<f64> = gps
                .trim_matches(|c| c == '(' || c == ')')
                .split(',')
                .filter_map(|t| t.trim().parse().ok())
                .collect();
            let dist_km = if nums.len() == 2 {
                haversine_km(observer, (nums[0], nums[1]))
            } else {
                20_000.0
            };
            let (host, port) = parse_host_port(&field(v, "url"))?;
            let c = Candidate {
                host,
                port,
                name: field(v, "name"),
                dist_km,
                range_khz,
            };
            c.covers(freq_khz).then_some(c)
        })
        .collect();
    out.sort_by(|a, b| a.dist_km.total_cmp(&b.dist_km));
    out
}

fn public_list() -> Option<String> {
    static CACHE: OnceLock<Mutex<Option<(Instant, String)>>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new(None));
    if let Some((t, s)) = lock.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        && t.elapsed() < LIST_TTL
    {
        return Some(s.clone());
    }
    let text = super::http::get_text_bounded_with_timeout(
        super::http::shared_agent(),
        LIST_URL,
        4 * 1024 * 1024,
        15,
    )
    .ok()?;
    *lock.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), text.clone()));
    Some(text)
}

// ---------------------------------------------------------------- websocket

struct Ws {
    sock: TcpStream,
    buf: Vec<u8>,
}

impl Ws {
    fn connect(host: &str, port: u16, path: &str) -> Result<Self, String> {
        let addr = (host, port)
            .to_socket_addrs()
            .map_err(|e| e.to_string())?
            .next()
            .ok_or("no address")?;
        let mut sock =
            TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| e.to_string())?;
        sock.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let key = ws_key();
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nUser-Agent: cybercenter\r\n\r\n"
        );
        sock.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let end = loop {
            let n = sock.read(&mut chunk).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("closed during handshake".into());
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break p + 4;
            }
            if buf.len() > 16 * 1024 {
                return Err("bad handshake".into());
            }
        };
        let status = String::from_utf8_lossy(&buf[..end]);
        let first = status.lines().next().unwrap_or("").to_string();
        if !first.contains(" 101") {
            return Err(first);
        }
        buf.drain(..end);
        sock.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Self { sock, buf })
    }

    fn send(&mut self, text: &str) -> Result<(), String> {
        let data = text.as_bytes();
        let mask = ws_mask();
        let mut frame = vec![0x81u8];
        let n = data.len();
        if n < 126 {
            frame.push(0x80 | n as u8);
        } else {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(n as u16).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        frame.extend(data.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        let mut off = 0;
        let t0 = Instant::now();
        while off < frame.len() {
            match self.sock.write(&frame[off..]) {
                Ok(0) => return Err("closed".into()),
                Ok(k) => off += k,
                Err(e)
                    if e.kind() == ErrorKind::WouldBlock
                        && t0.elapsed() < Duration::from_secs(3) =>
                {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(())
    }

    /// Reads what is available; Ok(false) when nothing arrived.
    fn pump(&mut self) -> Result<bool, String> {
        let mut chunk = [0u8; 65536];
        let mut got = false;
        loop {
            match self.sock.read(&mut chunk) {
                Ok(0) => return Err("receiver closed the connection".into()),
                Ok(n) => {
                    self.buf.extend_from_slice(&chunk[..n]);
                    got = true;
                    if self.buf.len() > 4 * 1024 * 1024 {
                        return Err("backlog".into());
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(got),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    /// Next complete frame payload (opcode, bytes), if buffered.
    fn next_frame(&mut self) -> Option<(u8, Vec<u8>)> {
        let b = &self.buf;
        if b.len() < 2 {
            return None;
        }
        let op = b[0] & 0x0F;
        let masked = b[1] & 0x80 != 0;
        let mut len = usize::from(b[1] & 0x7F);
        let mut pos = 2;
        if len == 126 {
            if b.len() < 4 {
                return None;
            }
            len = usize::from(u16::from_be_bytes([b[2], b[3]]));
            pos = 4;
        } else if len == 127 {
            if b.len() < 10 {
                return None;
            }
            let mut a = [0u8; 8];
            a.copy_from_slice(&b[2..10]);
            len = u64::from_be_bytes(a) as usize;
            pos = 10;
        }
        let mask_at = pos;
        if masked {
            pos += 4;
        }
        if b.len() < pos + len {
            return None;
        }
        let mut payload = b[pos..pos + len].to_vec();
        if masked {
            let m = [b[mask_at], b[mask_at + 1], b[mask_at + 2], b[mask_at + 3]];
            for (i, x) in payload.iter_mut().enumerate() {
                *x ^= m[i % 4];
            }
        }
        self.buf.drain(..pos + len);
        Some((op, payload))
    }
}

fn rand_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish()
}

fn ws_mask() -> [u8; 4] {
    let r = rand_u64().to_le_bytes();
    [r[0], r[1], r[2], r[3]]
}

fn ws_key() -> String {
    const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut raw = [0u8; 16];
    raw[..8].copy_from_slice(&rand_u64().to_le_bytes());
    raw[8..].copy_from_slice(&rand_u64().to_le_bytes());
    let mut out = String::new();
    for c in raw.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= c.len() {
                out.push(B64[((n >> shift) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

// ---------------------------------------------------------------- audio out

struct Player {
    child: Child,
    stdin: ChildStdin,
    rate: u32,
}

impl Player {
    fn spawn(rate: u32) -> Option<Self> {
        let attempts: [(&str, Vec<String>); 2] = [
            (
                "pw-play",
                vec![
                    "--rate".into(),
                    rate.to_string(),
                    "--channels".into(),
                    "1".into(),
                    "--format".into(),
                    "s16".into(),
                    "--latency".into(),
                    "200ms".into(),
                    "-".into(),
                ],
            ),
            (
                "aplay",
                vec![
                    "-q".into(),
                    "-t".into(),
                    "raw".into(),
                    "-f".into(),
                    "S16_LE".into(),
                    "-c".into(),
                    "1".into(),
                    "-r".into(),
                    rate.to_string(),
                ],
            ),
        ];
        for (cmd, args) in attempts {
            if let Ok(mut child) = Command::new(cmd)
                .args(&args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                && let Some(stdin) = child.stdin.take()
            {
                return Some(Self { child, stdin, rate });
            }
        }
        None
    }

    fn write(&mut self, le: &[u8]) -> bool {
        self.stdin.write_all(le).is_ok()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---------------------------------------------------------------- worker

fn worker(fixed: Option<String>, observer: (f64, f64)) {
    let mut backoff = 0u32;
    while !idle() {
        let want_freq = lock().want.as_ref().map_or(5000.0, |t| t.freq_khz);
        let candidates: Vec<Candidate> = match fixed.as_deref().and_then(parse_host_port) {
            Some((host, port)) => vec![Candidate {
                name: host.clone(),
                host,
                port,
                dist_km: 0.0,
                range_khz: None,
            }],
            None => match public_list() {
                Some(js) => rank_candidates(&js, observer, want_freq)
                    .into_iter()
                    .take(MAX_CANDIDATES)
                    .collect(),
                None => {
                    set_status("receiver list unreachable");
                    Vec::new()
                }
            },
        };
        let mut last_err = format!("no free receiver covers {want_freq:.1} kHz");
        let mut switch = false;
        for c in &candidates {
            if idle() {
                break;
            }
            set_status(format!("connecting {}", c.host));
            match session(c) {
                Ok(End::Idle) => break,
                Ok(End::OutOfRange) => {
                    switch = true;
                    break;
                }
                Err(e) => last_err = format!("{}: {e}", c.host),
            }
        }
        if idle() {
            break;
        }
        if switch {
            // Pick again straight away for the new frequency.
            backoff = 0;
            let mut s = lock();
            s.live.connected = false;
            s.live.audio_playing = false;
            s.live.smeter_dbm = None;
            s.live.rows.clear();
            s.live.status = "switching receiver".into();
            continue;
        }
        {
            let mut s = lock();
            s.live.connected = false;
            s.live.audio_playing = false;
            s.live.status = last_err;
        }
        backoff = (backoff + 1).min(6);
        let until = Instant::now() + Duration::from_secs(5 * u64::from(backoff));
        while Instant::now() < until && !idle() {
            // Don't sit out the retry delay once another station is selected.
            if lock()
                .want
                .as_ref()
                .is_some_and(|t| t.freq_khz != want_freq)
            {
                backoff = 0;
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }
    }
    let mut s = lock();
    s.running = false;
    s.live.connected = false;
    s.live.audio_playing = false;
    s.live.status = "idle (panel hidden)".into();
}

fn parse_msg_kv(text: &str) -> Vec<(&str, &str)> {
    text.split(' ')
        .filter_map(|kv| kv.split_once('='))
        .collect()
}

/// Runs one connected session until the panel goes idle, a station outside the
/// receiver's range is selected, or the connection fails.
fn session(c: &Candidate) -> Result<End, String> {
    let ts = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut snd = Ws::connect(&c.host, c.port, &format!("/{ts}/SND"))?;
    let mut wf = Ws::connect(&c.host, c.port, &format!("/{ts}/W/F"))?;
    for m in [
        "SET auth t=kiwi p=",
        "SET compression=0",
        "SET agc=1 hang=0 thresh=-100 slope=6 decay=1000 manGain=50",
        "SET AR OK in=12000 out=48000",
        "SET squelch=0 max=0",
        "SET ident_user=cybercenter",
    ] {
        snd.send(m)?;
    }
    for m in [
        "SET auth t=kiwi p=",
        "SET maxdb=0 mindb=-130",
        "SET wf_speed=2",
        "SET wf_comp=0",
        "SET ident_user=cybercenter",
    ] {
        wf.send(m)?;
    }
    let mut rate = 12_000u32;
    let mut bandwidth = 30_000.0f64;
    let mut applied: Option<Tune> = None;
    let mut player: Option<Player> = None;
    let mut last_ka = Instant::now();
    let mut last_data = Instant::now();
    let mut authed = false;
    {
        let mut s = lock();
        s.live.receiver = format!("{}:{}", c.host, c.port);
        s.live.receiver_name = c.name.clone();
        s.live.rows.clear();
        s.live.status = "connected".into();
    }
    loop {
        if idle() {
            return Ok(End::Idle);
        }
        // Retune when the panel asks for something new.
        let want = lock().want.clone();
        if let Some(w) = want
            && applied.as_ref() != Some(&w)
        {
            if !c.covers(w.freq_khz) {
                return Ok(End::OutOfRange);
            }
            let (_, kmod, lo, hi, off) = MODES
                .iter()
                .copied()
                .find(|(n, ..)| *n == w.mode)
                .unwrap_or(MODES[0]);
            let freq_changed = applied
                .as_ref()
                .is_none_or(|a| a.freq_khz != w.freq_khz || a.mode != w.mode);
            if freq_changed {
                snd.send(&format!(
                    "SET mod={kmod} low_cut={lo} high_cut={hi} freq={:.3}",
                    w.freq_khz + off
                ))?;
            }
            if applied
                .as_ref()
                .is_none_or(|a| a.freq_khz != w.freq_khz || a.zoom != w.zoom)
            {
                wf.send(&format!("SET zoom={} cf={:.3}", w.zoom, w.freq_khz))?;
                lock().live.rows.clear();
            }
            if !w.audio {
                player = None;
            }
            lock().live.tuned = Some(w.clone());
            applied = Some(w);
        }
        let audio_wanted = applied.as_ref().is_some_and(|a| a.audio);
        if audio_wanted && player.as_ref().is_none_or(|p| p.rate != rate) {
            player = Player::spawn(rate);
        }

        let got_a = snd.pump()?;
        let got_b = wf.pump()?;
        while let Some((op, p)) = snd.next_frame() {
            if op == 8 {
                return Err("closed by receiver".into());
            }
            if p.starts_with(b"MSG") {
                let text = String::from_utf8_lossy(&p[4.min(p.len())..]).to_string();
                for (k, v) in parse_msg_kv(&text) {
                    match k {
                        "too_busy" if v != "0" => return Err("receiver full".into()),
                        "badp" if v != "0" => return Err("password required".into()),
                        "badp" => authed = true,
                        "down" | "inactivity_timeout" => return Err(format!("receiver {k}")),
                        "audio_rate" => {
                            if let Ok(r) = v.parse::<f64>() {
                                snd.send(&format!("SET AR OK in={} out=48000", r as u32))?;
                            }
                        }
                        "sample_rate" => {
                            if let Ok(r) = v.parse::<f64>() {
                                rate = r.round() as u32;
                            }
                        }
                        "bandwidth" => {
                            if let Ok(b) = v.parse::<f64>()
                                && b > 1e6
                            {
                                bandwidth = b / 1000.0;
                                lock().live.bandwidth_khz = bandwidth;
                            }
                        }
                        _ => {}
                    }
                }
            } else if p.starts_with(b"SND") && p.len() > 10 {
                last_data = Instant::now();
                let sm = f32::from(u16::from_be_bytes([p[8], p[9]])) * 0.1 - 127.0;
                let pcm = &p[10..];
                let mut le = Vec::with_capacity(pcm.len());
                let mut acc = 0f64;
                for s in pcm.as_chunks::<2>().0 {
                    let v = i16::from_be_bytes([s[0], s[1]]);
                    acc += f64::from(v) * f64::from(v);
                    le.extend_from_slice(&v.to_le_bytes());
                }
                let n = (pcm.len() / 2).max(1);
                if let Some(pl) = player.as_mut()
                    && !pl.write(&le)
                {
                    player = None;
                }
                let mut s = lock();
                s.live.connected = true;
                s.live.smeter_dbm = Some(sm);
                s.live.audio_level = ((acc / n as f64).sqrt() / 32768.0) as f32;
                s.live.audio_playing = player.is_some();
                if s.live.status != "live" {
                    s.live.status = "live".into();
                }
            }
        }
        while let Some((op, p)) = wf.next_frame() {
            if op == 8 {
                return Err("closed by receiver".into());
            }
            if p.starts_with(b"MSG") {
                let text = String::from_utf8_lossy(&p[4.min(p.len())..]).to_string();
                for (k, v) in parse_msg_kv(&text) {
                    if k == "too_busy" && v != "0" {
                        return Err("receiver full".into());
                    }
                }
            } else if p.starts_with(b"W/F") && p.len() >= 16 + KIWI_FFT {
                last_data = Instant::now();
                let x_bin = u32::from_le_bytes([p[4], p[5], p[6], p[7]]);
                let zoom = u32::from_le_bytes([p[8], p[9], p[10], p[11]]) & 0xFFFF;
                let full = (KIWI_FFT as f64) * f64::from(1u32 << 14);
                let start_khz = f64::from(x_bin) / full * bandwidth;
                let span_khz = bandwidth / f64::from(1u32 << zoom.min(14));
                let row = downsample(&p[16..16 + KIWI_FFT]);
                let mut s = lock();
                s.live.start_khz = start_khz;
                s.live.span_khz = span_khz;
                s.live.rows.push_back(row);
                while s.live.rows.len() > WF_ROWS {
                    s.live.rows.pop_front();
                }
            }
        }
        if last_ka.elapsed() > Duration::from_secs(5) {
            snd.send("SET keepalive")?;
            wf.send("SET keepalive")?;
            last_ka = Instant::now();
        }
        if last_data.elapsed() > Duration::from_secs(if authed { 20 } else { 12 }) {
            return Err("no data".into());
        }
        if !got_a && !got_b {
            thread::sleep(Duration::from_millis(15));
        }
    }
}

/// 1024 Kiwi bytes (dBm + 255) → `WF_BINS` peak-held dBm values.
pub fn downsample(raw: &[u8]) -> Vec<f32> {
    let per = (raw.len() / WF_BINS).max(1);
    raw.chunks(per)
        .take(WF_BINS)
        .map(|c| f32::from(c.iter().copied().max().unwrap_or(0)) - 255.0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_parses_with_stations_then_bands() {
        let s = parse_settings(DEFAULT_RF_TOML, PathBuf::from("rf.toml"));
        assert!(s.error.is_none(), "{:?}", s.error);
        assert_eq!(s.source, Source::KiwiSdr);
        assert_eq!(s.entries[0].label, "UVB-76 The Buzzer");
        assert!((s.entries[0].freq_khz - 4625.0).abs() < 1e-9);
        let band = s.entries.iter().find(|e| e.band).expect("band");
        assert_eq!(band.label, "49 m broadcast");
        assert!((band.freq_khz - 6050.0).abs() < 1e-9);
        assert_eq!(band.span_khz, Some(300.0));
    }

    #[test]
    fn bad_file_falls_back_and_reports() {
        let s = parse_settings("source = 3", PathBuf::from("rf.toml"));
        assert!(s.error.is_some());
        assert!(!s.entries.is_empty());
    }

    #[test]
    fn user_entries_and_unknown_mode() {
        let s = parse_settings(
            "source=\"demo\"\n[[station]]\nname=\"X\"\nkhz=6000\nmode=\"weird\"\n",
            PathBuf::from("rf.toml"),
        );
        assert_eq!(s.source, Source::Demo);
        assert_eq!(s.entries.len(), 1);
        assert_eq!(s.entries[0].mode, "usb");
    }

    #[test]
    fn zoom_fits_bands_and_stations() {
        let st = RfEntry {
            label: "s".into(),
            freq_khz: 4625.0,
            span_khz: None,
            mode: "usb".into(),
            band: false,
            note: String::new(),
        };
        assert_eq!(zoom_for(&st, 30_000.0, 0), 11);
        assert_eq!(zoom_for(&st, 30_000.0, 9), 14);
        let band = RfEntry {
            span_khz: Some(300.0),
            band: true,
            ..st
        };
        let z = zoom_for(&band, 30_000.0, 0);
        assert!(30_000.0 / f64::from(1u32 << z) >= 300.0);
    }

    #[test]
    fn host_port_and_candidates() {
        assert_eq!(
            parse_host_port("http://178.17.3.34:8073"),
            Some(("178.17.3.34".into(), 8073))
        );
        assert_eq!(
            parse_host_port("http://x.proxy.kiwisdr.com"),
            Some(("x.proxy.kiwisdr.com".into(), 8073))
        );
        let js = r#"var k = [
 {"status":"active","offline":"no","name":"Far","users":"0","users_max":"4","bands":"0-30000000","gps":"(10.0, 10.0)","url":"http://far:8073",},
 {"status":"active","offline":"no","name":"Near","users":"1","users_max":"4","bands":"0-30000000","gps":"(47.0, 15.0)","url":"http://near:8073",},
 {"status":"active","offline":"no","name":"Full","users":"4","users_max":"4","bands":"0-30000000","gps":"(47.0, 15.0)","url":"http://full:8073",},
 {"status":"active","offline":"no","name":"MW","users":"0","users_max":"4","bands":"0-2000000","gps":"(47.0, 15.0)","url":"http://mw:8073",},
];"#;
        let c = rank_candidates(js, (47.07, 15.44), 4625.0);
        let names: Vec<&str> = c.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Near", "Far"]);
        assert!(c[0].covers(77.5) && !c[0].covers(31_000.0));
        // The medium-wave-only receiver is offered where it does cover.
        assert!(
            rank_candidates(js, (47.07, 15.44), 77.5)
                .iter()
                .any(|c| c.name == "MW")
        );
    }

    #[test]
    fn receiver_range_decides_when_to_switch() {
        let mut c = Candidate {
            host: "h".into(),
            port: 8073,
            name: "HF only".into(),
            dist_km: 0.0,
            range_khz: parse_range_khz("1700000-30000000"),
        };
        assert!(c.covers(4625.0) && c.covers(23_031.0));
        assert!(!c.covers(77.5));
        c.range_khz = None; // pinned receiver: never switched away from
        assert!(c.covers(77.5));
        assert_eq!(parse_range_khz("junk"), None);
    }

    #[test]
    fn ws_frames_round_trip() {
        let key = ws_key();
        assert_eq!(key.len(), 24);
        assert!(key.ends_with("=="));
        let raw: Vec<u8> = (0..1024).map(|i| (i % 256) as u8).collect();
        let d = downsample(&raw);
        assert_eq!(d.len(), WF_BINS);
        assert!((d[0] - (3.0 - 255.0)).abs() < 1e-6);
    }
}
