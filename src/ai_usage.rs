//! Zero-C-dependency, tool-agnostic local usage & quota HUD ingestion.
//!
//! Disabled by default; users opt in via `U` or `~ → Configurations → Top Bar`
//! and point Cybercenter at their own tool via either:
//! 1. A local JSON snapshot file (`top_bar.ai_source` or `$CYBERCENTER_USAGE_SOURCE`).
//! 2. A user-configured local command (`top_bar.ai_command` or `$CYBERCENTER_USAGE_CMD`)
//!    emitting the same open JSON schema on stdout.
//!
//! Never probes personal tool paths or executes any command automatically.
//! In `--demo` mode, `demo_ai_usage(seed, tick)` synthesizes vendor-neutral
//! telemetry with zero threads, zero filesystem access, and zero subprocesses.
use serde::Deserialize;
use std::{
    env,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_HUD_BYTES: u64 = 64 * 1024;
const MAX_LANES: usize = 8;
const MAX_QUOTAS: usize = 8;
const MAX_SUBPOOLS: usize = 3;
const MAX_LABEL_CHARS: usize = 24;
const MAX_SUMMARY_CHARS: usize = 40;
const STALE_AFTER_SECS: u64 = 300;
const CMD_TIMEOUT_MS: u64 = 2500;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AiFeedStatus {
    Off,
    #[default]
    Standby,
    Demo,
    Live,
    Stale,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AiLane {
    pub id: String,
    pub label: String,
    pub short: String,
    pub busy: u8,
    pub cap: u8,
    pub off: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AiSubPool {
    pub label: String,
    pub short: String,
    pub p1: Option<u8>,
    pub p2: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AiQuota {
    pub id: String,
    pub label: String,
    pub short: String,
    pub primary_lbl: String,
    pub primary_pct: Option<u8>,
    pub secondary_lbl: String,
    pub secondary_pct: Option<u8>,
    pub credits_k: Option<f32>,
    pub value_text: String,
    pub pools: Vec<AiSubPool>,
    pub pips_ready: u8,
    pub pips_total: u8,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AiLastRun {
    pub route: String,
    pub ok: bool,
    pub age_secs: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AiUsageSnapshot {
    pub updated_at: u64,
    pub active_workers: u16,
    pub worker_cap: u16,
    pub lanes: Vec<AiLane>,
    pub quotas: Vec<AiQuota>,
    pub last_run: Option<AiLastRun>,
    pub completed_24h: u32,
    pub pending_reviews: u16,
    pub summary: String,
    pub alert_label: String,
    pub low_quota: bool,
    pub has_alert: bool,
    pub source_label: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AiUsageState {
    pub status: AiFeedStatus,
    pub snapshot: Option<AiUsageSnapshot>,
    pub seen_live: bool,
    pub parse_err: bool,
    pub detail: String,
}

impl AiUsageState {
    pub fn min_quota_pct(&self) -> Option<u8> {
        let snap = self.snapshot.as_ref()?;
        snap.quotas
            .iter()
            .flat_map(|q| {
                q.primary_pct
                    .into_iter()
                    .chain(q.secondary_pct)
                    .chain(q.pools.iter().flat_map(|p| p.p1.into_iter().chain(p.p2)))
            })
            .min()
    }

    pub fn is_low_quota(&self) -> bool {
        self.snapshot
            .as_ref()
            .is_some_and(|s| s.low_quota || self.min_quota_pct().is_some_and(|p| p < 25))
    }

    pub fn is_critical(&self) -> bool {
        self.snapshot
            .as_ref()
            .is_some_and(|s| s.has_alert || self.min_quota_pct().is_some_and(|p| p < 10))
    }

    pub fn summary_line(&self, now: u64) -> String {
        match self.status {
            AiFeedStatus::Off => "OFF (press U to enable)".into(),
            AiFeedStatus::Demo => "DEMO (simulated usage HUD)".into(),
            AiFeedStatus::Standby => {
                if self.detail.is_empty() {
                    "STANDBY (set JSON source or command)".into()
                } else {
                    format!("STANDBY ({})", self.detail)
                }
            }
            AiFeedStatus::Live | AiFeedStatus::Stale => {
                let tag = if self.status == AiFeedStatus::Live {
                    "LIVE"
                } else {
                    "STALE"
                };
                let (src, age) = self.snapshot.as_ref().map_or(("local", 0), |s| {
                    (s.source_label.as_str(), now.saturating_sub(s.updated_at))
                });
                let suffix = if self.parse_err { " !" } else { "" };
                format!("{tag} · {src} ({} ago){suffix}", fmt_age(age))
            }
        }
    }
}

pub fn fmt_age(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
        )
}

pub fn sanitize_label(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|c| !is_unsafe_char(*c))
        .take(max_chars.min(MAX_SUMMARY_CHARS))
        .collect::<String>()
        .trim()
        .to_owned()
}

pub fn demo_ai_usage(seed: u64, tick: u64) -> AiUsageState {
    let sec = tick / 30;
    let phase = (sec.wrapping_add(seed % 17)) % 24;
    let fast_busy = u8::from((phase % 6) < 2) + u8::from(phase == 1);
    let deep_busy = u8::from(phase % 8 == 3);
    let total_active = u16::from(fast_busy) + u16::from(deep_busy);
    let pri_5h = (96u8).saturating_sub((phase % 4) as u8);
    let snapshot = AiUsageSnapshot {
        updated_at: 1_791_072_000 + sec,
        active_workers: total_active,
        worker_cap: 12,
        lanes: vec![
            AiLane {
                id: "fast".into(),
                label: "Fast".into(),
                short: "Fst".into(),
                busy: fast_busy,
                cap: 2,
                off: false,
            },
            AiLane {
                id: "deep".into(),
                label: "Deep".into(),
                short: "Dep".into(),
                busy: deep_busy,
                cap: 4,
                off: false,
            },
            AiLane {
                id: "local".into(),
                label: "Local".into(),
                short: "Loc".into(),
                busy: 0,
                cap: 2,
                off: false,
            },
            AiLane {
                id: "batch".into(),
                label: "Batch".into(),
                short: "Bat".into(),
                busy: 0,
                cap: 0,
                off: true,
            },
        ],
        quotas: vec![
            AiQuota {
                id: "primary".into(),
                label: "Primary".into(),
                short: "Pri".into(),
                primary_lbl: "5h".into(),
                primary_pct: Some(pri_5h),
                secondary_lbl: "wk".into(),
                secondary_pct: Some(68),
                ..Default::default()
            },
            AiQuota {
                id: "compute".into(),
                label: "Compute".into(),
                short: "Cmp".into(),
                primary_lbl: "wk".into(),
                primary_pct: Some(63),
                value_text: "$18.40".into(),
                ..Default::default()
            },
            AiQuota {
                id: "pools".into(),
                label: "Pools".into(),
                short: "Pls".into(),
                pools: vec![
                    AiSubPool {
                        label: "PoolA".into(),
                        short: "A".into(),
                        p1: Some(96),
                        p2: Some(84),
                    },
                    AiSubPool {
                        label: "PoolB".into(),
                        short: "B".into(),
                        p1: Some(72),
                        p2: Some(45),
                    },
                ],
                ..Default::default()
            },
            AiQuota {
                id: "keys".into(),
                label: "Keys".into(),
                short: "Key".into(),
                pips_ready: 2,
                pips_total: 3,
                ..Default::default()
            },
        ],
        last_run: Some(AiLastRun {
            route: "worker-1".into(),
            ok: true,
            age_secs: 840 + (sec % 60),
        }),
        completed_24h: 42,
        pending_reviews: 1,
        summary: String::new(),
        alert_label: "alert".into(),
        low_quota: false,
        has_alert: false,
        source_label: "demo".into(),
    };
    AiUsageState {
        status: AiFeedStatus::Demo,
        snapshot: Some(snapshot),
        seen_live: true,
        parse_err: false,
        detail: "demo".into(),
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawHud {
    schema: Option<u32>,
    v: Option<u32>,
    updated_at: Option<u64>,
    at: Option<u64>,
    active_workers: Option<u16>,
    worker_cap: Option<u16>,
    lanes: Vec<RawLane>,
    workers: Vec<RawLane>,
    quotas: Vec<RawQuota>,
    meters: Vec<RawQuota>,
    quota: Vec<RawQuota>,
    last_run: Option<RawLastRun>,
    last: Option<RawLastRun>,
    completed_24h: Option<u32>,
    runs_24h: Option<u32>,
    done_24h: Option<u32>,
    pending_reviews: Option<u16>,
    alerts: Option<u16>,
    reviews: Option<u16>,
    summary: String,
    activity: String,
    alert_label: String,
    low_quota: Option<bool>,
    gemini_low: Option<bool>,
    has_alert: Option<bool>,
    pressure: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawLane {
    id: String,
    label: String,
    short: String,
    busy: u8,
    cap: u8,
    off: bool,
    state: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSubPool {
    label: String,
    short: String,
    p1: Option<u8>,
    p2: Option<u8>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawQuota {
    id: String,
    label: String,
    short: String,
    primary_lbl: String,
    primary_pct: Option<u8>,
    secondary_lbl: String,
    secondary_pct: Option<u8>,
    credits_k: Option<f32>,
    credits: Option<f64>,
    value_text: String,
    value: String,
    pools: Vec<RawSubPool>,
    pips_ready: u8,
    pips_total: u8,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawLastRun {
    route: String,
    ok: bool,
    age_secs: Option<u64>,
    age_s: Option<u64>,
}

fn has_telemetry_fields(parsed: &RawHud) -> bool {
    let flags = [
        parsed.updated_at.is_some(),
        parsed.at.is_some(),
        parsed.active_workers.is_some(),
        !parsed.lanes.is_empty(),
        !parsed.workers.is_empty(),
        !parsed.quotas.is_empty(),
        !parsed.meters.is_empty(),
        !parsed.quota.is_empty(),
        parsed.last_run.is_some(),
        parsed.last.is_some(),
        parsed.completed_24h.is_some(),
        parsed.runs_24h.is_some(),
        parsed.done_24h.is_some(),
        parsed.pending_reviews.is_some(),
        parsed.alerts.is_some(),
        parsed.reviews.is_some(),
        !parsed.summary.trim().is_empty(),
        !parsed.activity.trim().is_empty(),
    ];
    flags.into_iter().any(|present| present)
}

pub fn parse_hud_json(raw: &str, now: u64, source_label: &str) -> Result<AiUsageSnapshot, String> {
    parse_hud_json_with_fallback(raw, now, now, source_label)
}

fn pick_raw_quotas(parsed: &mut RawHud) -> Vec<RawQuota> {
    if !parsed.quotas.is_empty() {
        std::mem::take(&mut parsed.quotas)
    } else if !parsed.meters.is_empty() {
        std::mem::take(&mut parsed.meters)
    } else {
        std::mem::take(&mut parsed.quota)
    }
}

fn pick_raw_lanes(parsed: &mut RawHud) -> Vec<RawLane> {
    if !parsed.lanes.is_empty() {
        std::mem::take(&mut parsed.lanes)
    } else {
        std::mem::take(&mut parsed.workers)
    }
}

fn parse_hud_json_with_fallback(
    raw: &str,
    now: u64,
    fallback_ts: u64,
    source_label: &str,
) -> Result<AiUsageSnapshot, String> {
    if raw.len() as u64 > MAX_HUD_BYTES {
        return Err("usage payload exceeds 64 KiB".into());
    }
    let mut parsed: RawHud = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    if let Some(ver) = parsed.schema.or(parsed.v)
        && ver != 1
    {
        return Err(format!("unsupported usage schema v{ver}"));
    }
    if !has_telemetry_fields(&parsed) {
        return Err("empty or unrecognized usage payload".into());
    }
    Ok(build_snapshot(&mut parsed, now, fallback_ts, source_label))
}

fn build_snapshot(
    parsed: &mut RawHud,
    now: u64,
    fallback_ts: u64,
    source_label: &str,
) -> AiUsageSnapshot {
    let updated_at = parsed
        .updated_at
        .or(parsed.at)
        .unwrap_or(fallback_ts)
        .min(now);
    let lanes = pick_raw_lanes(parsed)
        .into_iter()
        .take(MAX_LANES)
        .map(normalize_lane)
        .collect();
    let quotas = pick_raw_quotas(parsed)
        .into_iter()
        .take(MAX_QUOTAS)
        .map(normalize_quota)
        .collect();
    let last_run = parsed
        .last_run
        .take()
        .or_else(|| parsed.last.take())
        .and_then(normalize_last);
    let low_quota = parsed.low_quota.or(parsed.gemini_low).unwrap_or(false)
        || parsed
            .pressure
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case("low"));
    let summary_raw = if parsed.summary.trim().is_empty() {
        &parsed.activity
    } else {
        &parsed.summary
    };
    let alert_label = if parsed.alert_label.trim().is_empty() {
        "alert".into()
    } else {
        sanitize_label(&parsed.alert_label, 10)
    };
    AiUsageSnapshot {
        updated_at,
        active_workers: parsed.active_workers.unwrap_or(0),
        worker_cap: parsed.worker_cap.unwrap_or(16).max(1),
        lanes,
        quotas,
        last_run,
        completed_24h: parsed
            .completed_24h
            .or(parsed.runs_24h)
            .or(parsed.done_24h)
            .unwrap_or(0),
        pending_reviews: parsed
            .alerts
            .or(parsed.pending_reviews)
            .or(parsed.reviews)
            .unwrap_or(0),
        summary: sanitize_label(summary_raw, MAX_SUMMARY_CHARS),
        alert_label,
        low_quota,
        has_alert: parsed.has_alert.unwrap_or(false),
        source_label: sanitize_label(source_label, MAX_LABEL_CHARS),
    }
}

fn normalize_lane(r: RawLane) -> AiLane {
    let label = sanitize_label(&r.label, 12);
    let short = if r.short.is_empty() {
        label.chars().take(3).collect()
    } else {
        sanitize_label(&r.short, 6)
    };
    AiLane {
        id: sanitize_label(&r.id, 12),
        label,
        short,
        busy: r.busy,
        cap: r.cap,
        off: r.off || r.state.eq_ignore_ascii_case("off"),
    }
}

fn normalize_quota(r: RawQuota) -> AiQuota {
    let label = sanitize_label(&r.label, 12);
    let short = if r.short.is_empty() {
        label.chars().take(3).collect()
    } else {
        sanitize_label(&r.short, 6)
    };
    let credits_k = r
        .credits_k
        .or_else(|| r.credits.map(|c| (c / 1000.0) as f32))
        .filter(|v| v.is_finite() && *v >= 0.0);
    let value_raw = if r.value_text.trim().is_empty() {
        &r.value
    } else {
        &r.value_text
    };
    let value_text = sanitize_label(value_raw, 14);
    let pools = r
        .pools
        .into_iter()
        .take(MAX_SUBPOOLS)
        .map(|p| AiSubPool {
            label: sanitize_label(&p.label, 10),
            short: sanitize_label(&p.short, 6),
            p1: p.p1.map(|v| v.min(100)),
            p2: p.p2.map(|v| v.min(100)),
        })
        .collect();
    AiQuota {
        id: sanitize_label(&r.id, 12),
        label,
        short,
        primary_lbl: sanitize_label(&r.primary_lbl, 4),
        primary_pct: r.primary_pct.map(|v| v.min(100)),
        secondary_lbl: sanitize_label(&r.secondary_lbl, 4),
        secondary_pct: r.secondary_pct.map(|v| v.min(100)),
        credits_k,
        value_text,
        pools,
        pips_ready: r.pips_ready.min(8),
        pips_total: r.pips_total.min(8),
    }
}

fn normalize_last(r: RawLastRun) -> Option<AiLastRun> {
    let route = sanitize_label(&r.route, 20);
    if route.is_empty() {
        return None;
    }
    Some(AiLastRun {
        route,
        ok: r.ok,
        age_secs: r.age_secs.or(r.age_s).unwrap_or(0),
    })
}

pub fn read_hud_file(path: &Path, now: u64) -> Result<AiUsageSnapshot, String> {
    let pre = fs::metadata(path).map_err(|e| e.to_string())?;
    if !pre.is_file() {
        return Err("usage source is not a regular file".into());
    }
    let file = File::open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("usage source is not a regular file".into());
    }
    if meta.len() > MAX_HUD_BYTES {
        return Err("usage file exceeds 64 KiB".into());
    }
    let mut bytes = Vec::with_capacity((meta.len() as usize).min(MAX_HUD_BYTES as usize));
    file.take(MAX_HUD_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_HUD_BYTES {
        return Err("usage file exceeds 64 KiB".into());
    }
    let raw = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let fallback_ts = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(now, |d| d.as_secs());
    let label = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("usage.json");
    parse_hud_json_with_fallback(&raw, now, fallback_ts, label)
}

fn expand_tilde(raw: &str) -> String {
    if raw == "~" {
        return home_dir().unwrap_or_else(|| raw.to_owned());
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = home_dir()
    {
        return format!("{home}/{rest}");
    }
    raw.to_owned()
}

fn home_dir() -> Option<String> {
    env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .ok()
        .filter(|h| !h.is_empty())
}

fn read_quoted(q: char, chars: &mut std::str::Chars<'_>, cur: &mut String) -> Result<(), String> {
    while let Some(c) = chars.next() {
        if c == q {
            return Ok(());
        }
        if q == '"' && c == '\\' {
            cur.push(chars.next().unwrap_or('\\'));
        } else {
            cur.push(c);
        }
    }
    Err("unclosed quote in usage command".into())
}

pub fn split_command_args(raw: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                in_token = true;
                read_quoted(c, &mut chars, &mut cur)?;
            }
            '\\' => {
                if let Some(escaped) = chars.next() {
                    cur.push(escaped);
                    in_token = true;
                }
            }
            c if c.is_whitespace() => {
                if in_token {
                    args.push(expand_tilde(&cur));
                    cur.clear();
                    in_token = false;
                }
            }
            _ => {
                cur.push(c);
                in_token = true;
            }
        }
    }
    if in_token {
        args.push(expand_tilde(&cur));
    }
    if args.is_empty() {
        return Err("usage command is empty".into());
    }
    Ok(args)
}

#[derive(Clone, Debug)]
enum LiveSource {
    File(PathBuf),
    Command(String),
    None,
}

fn resolve_source(explicit_source: &str, explicit_cmd: &str, config_dir: &Path) -> LiveSource {
    if let Some(path) = resolve_file_source(explicit_source, config_dir) {
        return LiveSource::File(path);
    }
    if !explicit_cmd.trim().is_empty() {
        return LiveSource::Command(explicit_cmd.trim().to_owned());
    }
    if let Some(cmd) = env::var("CYBERCENTER_USAGE_CMD")
        .ok()
        .filter(|v| !v.trim().is_empty())
    {
        return LiveSource::Command(cmd.trim().to_owned());
    }
    LiveSource::None
}

fn resolve_file_source(explicit: &str, config_dir: &Path) -> Option<PathBuf> {
    let raw = if !explicit.trim().is_empty() {
        explicit.trim().to_owned()
    } else {
        env::var("CYBERCENTER_USAGE_SOURCE")
            .ok()
            .filter(|v| !v.trim().is_empty())?
            .trim()
            .to_owned()
    };
    let expanded = PathBuf::from(expand_tilde(&raw));
    if expanded.is_relative() {
        Some(config_dir.join(expanded))
    } else {
        Some(expanded)
    }
}

fn kill_and_reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn spawn_bounded_reader<R: Read + Send + 'static>(
    reader: R,
) -> Result<mpsc::Receiver<Result<Vec<u8>, String>>, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("cc-usage-rd".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            let mut buf = Vec::with_capacity(4096);
            let res = match reader.take(MAX_HUD_BYTES + 1).read_to_end(&mut buf) {
                Ok(_) if buf.len() as u64 > MAX_HUD_BYTES => {
                    Err("usage output exceeds 64 KiB".into())
                }
                Ok(_) => Ok(buf),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(res);
        })
        .map_err(|e| e.to_string())?;
    Ok(rx)
}

fn wait_cmd_output(
    child: &mut Child,
    rx: &mpsc::Receiver<Result<Vec<u8>, String>>,
    deadline: Instant,
    stop: &AtomicBool,
) -> Result<Vec<u8>, String> {
    loop {
        if stop.load(Ordering::Acquire) {
            kill_and_reap(child);
            return Err("command cancelled".into());
        }
        let now = Instant::now();
        if now >= deadline {
            kill_and_reap(child);
            return Err("command timeout".into());
        }
        let step = (deadline - now).min(Duration::from_millis(25));
        match rx.recv_timeout(step) {
            Ok(res) => return res,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                kill_and_reap(child);
                return Err("command reader closed".into());
            }
        }
    }
}

fn wait_cmd_exit(child: &mut Child, deadline: Instant, stop: &AtomicBool) -> Result<(), String> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("command exited {status}")),
            Ok(None) => {}
            Err(e) => {
                kill_and_reap(child);
                return Err(e.to_string());
            }
        }
        if stop.load(Ordering::Acquire) || Instant::now() >= deadline {
            kill_and_reap(child);
            return Err("command exit timeout".into());
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn run_user_command(
    cmd_line: &str,
    now: u64,
    stop: &AtomicBool,
) -> Result<AiUsageSnapshot, String> {
    let argv = split_command_args(cmd_line)?;
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let Some(stdout) = child.stdout.take() else {
        kill_and_reap(&mut child);
        return Err("missing command stdout".into());
    };
    let rx = match spawn_bounded_reader(stdout) {
        Ok(rx) => rx,
        Err(err) => {
            kill_and_reap(&mut child);
            return Err(err);
        }
    };
    let deadline = Instant::now() + Duration::from_millis(CMD_TIMEOUT_MS);
    let bytes = wait_cmd_output(&mut child, &rx, deadline, stop)?;
    wait_cmd_exit(&mut child, deadline, stop)?;
    let raw = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let label = Path::new(&argv[0])
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("command");
    parse_hud_json(&raw, now, label)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStamp {
    mtime: Option<SystemTime>,
    len: u64,
}

fn path_stamp(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some(FileStamp {
        mtime: meta.modified().ok(),
        len: meta.len(),
    })
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

struct SharedState {
    generation: AtomicU64,
    latest: Mutex<AiUsageState>,
    stop: AtomicBool,
    wake_lock: Mutex<bool>,
    wake_cv: Condvar,
}

pub struct AiUsagePoller {
    shared: Arc<SharedState>,
    last_gen: u64,
    handle: Option<JoinHandle<()>>,
}

impl AiUsagePoller {
    pub fn start(
        explicit_source: String,
        explicit_command: String,
        config_dir: PathBuf,
        refresh_secs: u64,
    ) -> Self {
        let shared = Arc::new(SharedState {
            generation: AtomicU64::new(0),
            latest: Mutex::new(AiUsageState::default()),
            stop: AtomicBool::new(false),
            wake_lock: Mutex::new(false),
            wake_cv: Condvar::new(),
        });
        let bg = Arc::clone(&shared);
        let interval = Duration::from_secs(refresh_secs.clamp(2, 300));
        let handle = match thread::Builder::new()
            .name("cc-usage".into())
            .stack_size(128 * 1024)
            .spawn(move || poller_loop(bg, explicit_source, explicit_command, config_dir, interval))
        {
            Ok(h) => Some(h),
            Err(err) => {
                if let Ok(mut slot) = shared.latest.lock() {
                    slot.status = AiFeedStatus::Standby;
                    slot.detail = sanitize_label(&format!("poller err: {err}"), 24);
                    shared.generation.fetch_add(1, Ordering::Release);
                }
                None
            }
        };
        Self {
            shared,
            last_gen: 0,
            handle,
        }
    }

    pub fn poll(&mut self) -> Option<AiUsageState> {
        let seq = self.shared.generation.load(Ordering::Acquire);
        if seq == self.last_gen {
            return None;
        }
        let guard = self.shared.latest.try_lock().ok()?;
        self.last_gen = seq;
        Some(guard.clone())
    }
}

impl Drop for AiUsagePoller {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Ok(mut flag) = self.shared.wake_lock.lock() {
            *flag = true;
            self.shared.wake_cv.notify_all();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn poller_loop(
    shared: Arc<SharedState>,
    explicit_source: String,
    explicit_command: String,
    config_dir: PathBuf,
    interval: Duration,
) {
    let mut state = AiUsageState::default();
    let mut last_stamp: Option<FileStamp> = None;
    let mut last_read: Option<Instant> = None;
    while !shared.stop.load(Ordering::Acquire) {
        let changed = poll_once(
            &explicit_source,
            &explicit_command,
            &config_dir,
            &mut state,
            &mut last_stamp,
            &mut last_read,
            &shared.stop,
        );
        if changed && let Ok(mut slot) = shared.latest.lock() {
            *slot = state.clone();
            shared.generation.fetch_add(1, Ordering::Release);
        }
        if let Ok(guard) = shared.wake_lock.lock()
            && !shared.stop.load(Ordering::Acquire)
        {
            let _ = shared.wake_cv.wait_timeout(guard, interval);
        }
    }
}

fn poll_once(
    explicit_source: &str,
    explicit_command: &str,
    config_dir: &Path,
    state: &mut AiUsageState,
    last_stamp: &mut Option<FileStamp>,
    last_read: &mut Option<Instant>,
    stop: &AtomicBool,
) -> bool {
    let now = unix_now();
    match resolve_source(explicit_source, explicit_command, config_dir) {
        LiveSource::None => {
            *last_stamp = None;
            update_standby(state, "set JSON source or command")
        }
        LiveSource::File(path) => poll_file(&path, now, state, last_stamp, last_read, stop),
        LiveSource::Command(cmd) => {
            *last_stamp = None;
            match run_user_command(&cmd, now, stop) {
                Ok(snap) => apply_snapshot(state, snap, now),
                Err(err) => record_parse_error(state, &err, now),
            }
        }
    }
}

fn update_standby(state: &mut AiUsageState, msg: &str) -> bool {
    let changed = state.status != AiFeedStatus::Standby
        || state.detail != msg
        || state.snapshot.is_some()
        || state.parse_err;
    state.status = AiFeedStatus::Standby;
    state.snapshot = None;
    state.detail = msg.into();
    state.parse_err = false;
    changed
}

fn poll_file(
    path: &Path,
    now: u64,
    state: &mut AiUsageState,
    last_stamp: &mut Option<FileStamp>,
    last_read: &mut Option<Instant>,
    stop: &AtomicBool,
) -> bool {
    let Some(stamp) = path_stamp(path) else {
        *last_stamp = None;
        return update_standby(state, "source file not found");
    };
    if Some(stamp) == *last_stamp
        && last_read.is_some_and(|t| t.elapsed() < Duration::from_secs(10))
    {
        return refresh_staleness(state, now);
    }
    *last_stamp = Some(stamp);
    *last_read = Some(Instant::now());
    match read_hud_file(path, now) {
        Ok(snap) => apply_snapshot(state, snap, now),
        Err(err) => {
            if stop.load(Ordering::Acquire) {
                return false;
            }
            thread::sleep(Duration::from_millis(120));
            if stop.load(Ordering::Acquire) {
                return false;
            }
            match read_hud_file(path, unix_now()) {
                Ok(snap) => apply_snapshot(state, snap, unix_now()),
                Err(_) => record_parse_error(state, &err, now),
            }
        }
    }
}

fn apply_snapshot(state: &mut AiUsageState, snap: AiUsageSnapshot, now: u64) -> bool {
    let stale = now.saturating_sub(snap.updated_at) > STALE_AFTER_SECS;
    let status = if stale {
        AiFeedStatus::Stale
    } else {
        AiFeedStatus::Live
    };
    let changed =
        state.status != status || state.parse_err || state.snapshot.as_ref() != Some(&snap);
    state.status = status;
    state.seen_live = true;
    state.parse_err = false;
    state.detail = snap.source_label.clone();
    state.snapshot = Some(snap);
    changed
}

fn record_parse_error(state: &mut AiUsageState, err: &str, now: u64) -> bool {
    let prev = (state.status, state.parse_err, state.detail.clone());
    state.parse_err = true;
    state.detail = sanitize_label(err, 24);
    if state.snapshot.is_none() {
        state.status = AiFeedStatus::Standby;
    } else {
        refresh_staleness(state, now);
    }
    prev != (state.status, state.parse_err, state.detail.clone())
}

fn refresh_staleness(state: &mut AiUsageState, now: u64) -> bool {
    let Some(snap) = &state.snapshot else {
        return false;
    };
    let want = if now.saturating_sub(snap.updated_at) > STALE_AFTER_SECS {
        AiFeedStatus::Stale
    } else {
        AiFeedStatus::Live
    };
    let changed = state.status != want;
    state.status = want;
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_generic_usage_json_sanitizes_and_clamps_future() {
        let raw = r#"{
            "schema": 1, "at": 9999999999, "active_workers": 3,
            "workers": [{"id":"fast","label":"Fast\u001b[31m\u202ePool","busy":2,"cap":2}],
            "meters": [
                {"id":"p1","label":"Primary","primary_lbl":"5h","primary_pct":120,"secondary_lbl":"wk","secondary_pct":68},
                {"id":"p2","label":"Billing","value_text":"$18.40"}
            ],
            "last": {"route":"worker-a\n","ok":true,"age_s":120},
            "runs_24h": 42, "alerts": 2, "alert_label": "warn",
            "summary": "42 jobs today"
        }"#;
        let snap = parse_hud_json(raw, 1_791_072_000, "usage.json").unwrap();
        assert_eq!(snap.updated_at, 1_791_072_000);
        assert!(!snap.lanes[0].label.contains('\u{1b}'));
        assert!(!snap.lanes[0].label.contains('\u{202e}'));
        assert_eq!(snap.quotas[0].primary_pct, Some(100));
        assert_eq!(snap.quotas[1].value_text, "$18.40");
        assert_eq!(snap.last_run.as_ref().unwrap().route, "worker-a");
        assert_eq!(snap.completed_24h, 42);
        assert_eq!(snap.pending_reviews, 2);
        assert_eq!(snap.alert_label, "warn");
        assert_eq!(snap.summary, "42 jobs today");
        assert!(parse_hud_json("{}", 100, "usage.json").is_err());
        assert!(parse_hud_json(r#"{"schema":99,"runs_24h":1}"#, 100, "usage.json").is_err());
    }

    #[test]
    fn splits_quoted_commands_and_rejects_unclosed_quotes() {
        let args =
            split_command_args(r#"python3 "/tmp/my script.py" --fmt 'json' --n\ 1"#).unwrap();
        assert_eq!(
            args,
            vec!["python3", "/tmp/my script.py", "--fmt", "json", "--n 1"]
        );
        assert!(split_command_args("   ").is_err());
        assert!(split_command_args("python3 \"unclosed").is_err());
    }

    #[test]
    fn rejects_oversized_torn_and_missing_files_cleanly() {
        let huge = " ".repeat((MAX_HUD_BYTES + 8) as usize);
        assert!(parse_hud_json(&huge, 100, "usage.json").is_err());
        assert!(parse_hud_json("{\"schema\":1,", 100, "usage.json").is_err());

        let dir = env::temp_dir().join(format!("cc_usage_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("usage.json");
        let stop = AtomicBool::new(false);
        fs::write(&file, r#"{"updated_at":1791072000,"runs_24h":42}"#).unwrap();
        let mut st = AiUsageState::default();
        let mut stamp = None;
        let mut last_read = None;
        assert!(poll_file(
            &file,
            1_791_072_005,
            &mut st,
            &mut stamp,
            &mut last_read,
            &stop
        ));
        assert_eq!(st.status, AiFeedStatus::Live);
        assert_eq!(st.snapshot.as_ref().unwrap().completed_24h, 42);

        fs::write(&file, "{\"broken").unwrap();
        last_read = None;
        stamp = None;
        poll_file(
            &file,
            1_791_072_010,
            &mut st,
            &mut stamp,
            &mut last_read,
            &stop,
        );
        assert!(st.parse_err);
        assert_eq!(st.snapshot.as_ref().unwrap().completed_24h, 42);

        fs::remove_file(&file).unwrap();
        assert!(poll_file(
            &file,
            1_791_072_020,
            &mut st,
            &mut stamp,
            &mut last_read,
            &stop
        ));
        assert_eq!(st.status, AiFeedStatus::Standby);
        assert!(st.snapshot.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unconfigured_source_stays_standby_without_auto_probing() {
        assert!(matches!(
            resolve_source("", "", Path::new("/tmp")),
            LiveSource::None
        ));
    }

    #[test]
    fn demo_usage_is_deterministic_and_vendor_neutral() {
        let a = demo_ai_usage(42, 60);
        let b = demo_ai_usage(42, 60);
        assert_eq!(a, b);
        assert_eq!(a.status, AiFeedStatus::Demo);
        let snap = a.snapshot.unwrap();
        assert_eq!(snap.lanes.len(), 4);
        assert_eq!(snap.quotas.len(), 4);
        assert_eq!(snap.source_label, "demo");
    }
}
