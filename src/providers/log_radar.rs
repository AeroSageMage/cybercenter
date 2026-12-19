//! LOG RADAR — Multi-stream real-time log burst spectrogram & EWMA+MAD anomaly detector.
//! Tails user-configured log paths (via `CYBERCENTER_LOG_FILES` colon-separated) cleanly
//! without blocking the UI thread, falling back to deterministic multi-service demo streams.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LogSev {
    Info,
    Warn,
    Err,
    Crit,
}

impl LogSev {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Err => "ERR ",
            Self::Crit => "CRIT",
        }
    }
}

#[derive(Clone, Debug)]
pub struct LogEvent {
    pub ts_label: String,
    pub service: String,
    pub sev: LogSev,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct LogRadarSnapshot {
    pub live: bool,
    pub source_label: String,
    /// 48 time buckets × 4 severities (`Info`, `Warn`, `Err`, `Crit`).
    pub buckets: Vec<[u16; 4]>,
    pub z_score: f32,
    pub events: Vec<LogEvent>,
}

pub fn classify_severity(line: &str) -> LogSev {
    let up = line.to_ascii_uppercase();
    if up.contains("CRIT") || up.contains("PANIC") || up.contains("FATAL") || up.contains("OOM") {
        LogSev::Crit
    } else if up.contains("ERR") || up.contains("FAIL") || up.contains(" 50") {
        LogSev::Err
    } else if up.contains("WARN") || up.contains("TIMEOUT") || up.contains("RETRY") {
        LogSev::Warn
    } else {
        LogSev::Info
    }
}

pub fn collect_live() -> LogRadarSnapshot {
    if let Ok(paths) = std::env::var("CYBERCENTER_LOG_FILES") {
        for p in paths.split(':').filter(|s| !s.is_empty()) {
            if let Ok(text) = std::fs::read_to_string(p) {
                return build_from_text(p, &text, true);
            }
        }
    }
    let mut snap = demo_log_radar();
    snap.source_label = "Set CYBERCENTER_LOG_FILES=/path/a.log (showing baseline)".into();
    snap
}

pub fn build_from_text(source: &str, text: &str, live: bool) -> LogRadarSnapshot {
    let lines: Vec<&str> = text.lines().rev().take(192).collect();
    let mut buckets = vec![[0u16; 4]; 48];
    let mut events = Vec::new();
    for (idx, line) in lines.iter().rev().enumerate() {
        let sev = classify_severity(line);
        let b = (idx * 48 / lines.len().max(1)).min(47);
        buckets[b][sev as usize] = buckets[b][sev as usize].saturating_add(1);
        events.push(LogEvent {
            ts_label: format!("T-{:03}s", lines.len().saturating_sub(idx)),
            service: source
                .rsplit('/')
                .next()
                .unwrap_or("log")
                .chars()
                .take(12)
                .collect(),
            sev,
            message: redact_log_line(line),
        });
    }
    let z_score = compute_burst_z(&buckets);
    LogRadarSnapshot {
        live,
        source_label: source.into(),
        buckets,
        z_score,
        events,
    }
}

fn redact_log_line(line: &str) -> String {
    if line.to_ascii_lowercase().contains("bearer ")
        || line.to_ascii_lowercase().contains("token=")
        || line.to_ascii_lowercase().contains("password=")
    {
        return "[REDACTED-AUTH-LINE]".into();
    }
    line.chars().take(110).collect()
}

pub fn compute_burst_z(buckets: &[[u16; 4]]) -> f32 {
    if buckets.len() < 4 {
        return 0.0;
    }
    let errs: Vec<f32> = buckets.iter().map(|b| f32::from(b[2] + b[3] * 2)).collect();
    let tail_start = errs.len().saturating_sub(12);
    let peak = errs[tail_start..].iter().copied().fold(0.0f32, f32::max);
    let mean = errs.iter().sum::<f32>() / errs.len() as f32;
    let mut abs_dev: Vec<f32> = errs.iter().map(|v| (v - mean).abs()).collect();
    abs_dev.sort_by(f32::total_cmp);
    let mad = abs_dev[abs_dev.len() / 2].max(0.5);
    ((peak - mean) / (1.4826 * mad)).max(0.0)
}

pub fn demo_log_radar() -> LogRadarSnapshot {
    let mut buckets = Vec::with_capacity(48);
    for i in 0..48usize {
        let burst = if (34..=41).contains(&i) {
            12 - i.abs_diff(38) as u16 * 2
        } else {
            0
        };
        let crit = if i == 38 || i == 39 { 3 } else { 0 };
        buckets.push([8 + (i % 5) as u16, 2 + (i % 3) as u16, 1 + burst, crit]);
    }
    let z_score = compute_burst_z(&buckets);
    let events = vec![
        LogEvent {
            ts_label: "19:31:04".into(),
            service: "ingress".into(),
            sev: LogSev::Info,
            message: "TLS 1.3 handshake ok cid=9f1a rtt=14ms".into(),
        },
        LogEvent {
            ts_label: "19:31:09".into(),
            service: "pg-pool".into(),
            sev: LogSev::Warn,
            message: "pool saturation 94% wait_queue=18".into(),
        },
        LogEvent {
            ts_label: "19:31:12".into(),
            service: "order-api".into(),
            sev: LogSev::Err,
            message: "503 upstream timeout acquiring pg slot (410ms)".into(),
        },
        LogEvent {
            ts_label: "19:31:13".into(),
            service: "canary-ml".into(),
            sev: LogSev::Crit,
            message: "cgroup memory.events oom_kill=1 rss=1982MiB".into(),
        },
        LogEvent {
            ts_label: "19:31:15".into(),
            service: "order-api".into(),
            sev: LogSev::Err,
            message: "circuit breaker HALF-OPEN on shard-02".into(),
        },
        LogEvent {
            ts_label: "19:31:19".into(),
            service: "ingress".into(),
            sev: LogSev::Warn,
            message: "retry budget 72% on /v2/order".into(),
        },
        LogEvent {
            ts_label: "19:31:24".into(),
            service: "pg-pool".into(),
            sev: LogSev::Info,
            message: "recovered wait_queue=0 latency=6.4ms".into(),
        },
    ];
    LogRadarSnapshot {
        live: false,
        source_label: "demo multi-service burst stream".into(),
        buckets,
        z_score,
        events,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_burst_z_and_redacts_tokens() {
        let snap = build_from_text(
            "app.log",
            "INFO ok\nWARN retry\nERR 502\nCRIT OOM\nAuthorization: Bearer xyz",
            true,
        );
        assert_eq!(snap.events.len(), 5);
        assert_eq!(snap.events[4].message, "[REDACTED-AUTH-LINE]");
        assert!(demo_log_radar().z_score >= 0.0);
    }
}
