//! Pure-Rust declarative HTTP/JSON Custom Probe feed and path extractor.
use crate::model::{Snapshot, now, sanitize};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Instant;

const MAX_BODY_BYTES: u64 = 256 * 1024;
const MAX_PATH_DEPTH: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeLevel {
    Ok,
    Warn,
    Crit,
}

impl ProbeLevel {
    pub const fn code(self) -> f64 {
        match self {
            Self::Ok => 0.0,
            Self::Warn => 1.0,
            Self::Crit => 2.0,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Warn => "WARN",
            Self::Crit => "CRIT",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProbeSpec {
    pub name: String,
    pub url: String,
    /// JSON path to a numeric value. Empty means measured HTTP RTT in milliseconds;
    /// `re:key` extracts plaintext `key=value` or `key: value` instead.
    pub json_path: String,
    pub unit: String,
    pub refresh_secs: u64,
    pub warn_above: Option<f64>,
    pub crit_above: Option<f64>,
    pub warn_below: Option<f64>,
    pub crit_below: Option<f64>,
}

impl ProbeSpec {
    pub fn effective_refresh(&self) -> u64 {
        if self.refresh_secs == 0 {
            60
        } else {
            self.refresh_secs.clamp(15, 86_400)
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.url.is_empty()
            && !self.url.starts_with("http://")
            && !self.url.starts_with("https://")
        {
            return Err("probe url must use http:// or https://".into());
        }
        validate_selector(&self.json_path)?;
        for value in [
            self.warn_above,
            self.crit_above,
            self.warn_below,
            self.crit_below,
        ]
        .into_iter()
        .flatten()
        {
            if !value.is_finite() {
                return Err("probe thresholds must be finite".into());
            }
        }
        Ok(())
    }

    pub fn evaluate(&self, value: f64) -> ProbeLevel {
        if self.crit_above.is_some_and(|t| value >= t)
            || self.crit_below.is_some_and(|t| value <= t)
        {
            ProbeLevel::Crit
        } else if self.warn_above.is_some_and(|t| value >= t)
            || self.warn_below.is_some_and(|t| value <= t)
        {
            ProbeLevel::Warn
        } else {
            ProbeLevel::Ok
        }
    }
}

fn validate_selector(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if let Some(prefix) = trimmed.strip_prefix("re:") {
        if prefix.trim().is_empty() {
            return Err("re: plaintext selector must not be empty".into());
        }
        if prefix.len() > 120 {
            return Err("re: plaintext selector is too long".into());
        }
        return Ok(());
    }
    parse_path(trimmed).map(|_| ())
}

#[derive(Debug, PartialEq, Eq)]
enum Segment {
    Key(String),
    Index(usize),
}

fn parse_path(raw: &str) -> Result<Vec<Segment>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let normalized = trimmed
        .strip_prefix("$.")
        .or_else(|| trimmed.strip_prefix('$'))
        .or_else(|| trimmed.strip_prefix('/'))
        .unwrap_or(trimmed);
    let mut segs = Vec::new();
    for token in normalized.split(['.', '/']).filter(|s| !s.is_empty()) {
        push_token(&mut segs, token)?;
    }
    if segs.len() > MAX_PATH_DEPTH {
        return Err(format!("json_path exceeds max depth {MAX_PATH_DEPTH}"));
    }
    Ok(segs)
}

fn push_token(segs: &mut Vec<Segment>, token: &str) -> Result<(), String> {
    if let Ok(idx) = token.parse::<usize>() {
        segs.push(Segment::Index(idx));
        return Ok(());
    }
    let Some((head, rest)) = token.split_once('[') else {
        segs.push(Segment::Key(token.to_owned()));
        return Ok(());
    };
    if !head.is_empty() {
        segs.push(Segment::Key(head.to_owned()));
    }
    for part in rest.split('[') {
        let Some(num) = part.strip_suffix(']') else {
            return Err(format!("unclosed bracket in json_path: {token}"));
        };
        let idx = num
            .parse::<usize>()
            .map_err(|_| format!("invalid array index in json_path: {num}"))?;
        segs.push(Segment::Index(idx));
    }
    Ok(())
}

pub fn extract_json_number(body: &str, path: &str) -> Result<f64, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| format!("invalid JSON: {e}"))?;
    extract_json_value(&root, path)
}

fn extract_json_value(root: &Value, path: &str) -> Result<f64, String> {
    let segs = parse_path(path)?;
    let mut cursor = root;
    for seg in &segs {
        cursor = match seg {
            Segment::Key(k) => cursor
                .get(k)
                .ok_or_else(|| format!("missing key '{k}' in JSON"))?,
            Segment::Index(i) => cursor
                .get(*i)
                .or_else(|| cursor.get(i.to_string()))
                .ok_or_else(|| format!("missing index [{i}] in JSON"))?,
        };
    }
    let number = match cursor {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
    .ok_or_else(|| "target JSON value is not numeric".to_owned())?;
    if !number.is_finite() {
        return Err("target JSON number is not finite".into());
    }
    Ok(number)
}

fn extract_metric(body: &str, selector: &str, rtt_ms: f64) -> Result<f64, String> {
    let selector = selector.trim();
    if selector.is_empty() {
        return Ok(rtt_ms);
    }
    if let Some(prefix) = selector.strip_prefix("re:") {
        return extract_plaintext_number(body, prefix);
    }
    match serde_json::from_str::<Value>(body) {
        Ok(root) => extract_json_value(&root, selector),
        Err(json_err) => extract_plaintext_number(body, selector)
            .map_err(|plain_err| format!("response is not JSON ({json_err}); {plain_err}")),
    }
}

fn extract_plaintext_number(body: &str, key: &str) -> Result<f64, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("plaintext selector must not be empty".into());
    }
    for line in body.lines() {
        if let Some(value) = scan_plaintext_line(line, key) {
            return Ok(value);
        }
    }
    Err(format!("plaintext metric '{key}' not found"))
}

fn scan_plaintext_line(line: &str, key: &str) -> Option<f64> {
    if key.ends_with(':') || key.ends_with('=') {
        return number_after_literal(line, key);
    }
    number_after_literal(line, &format!("{key}="))
        .or_else(|| number_after_literal(line, &format!("{key}:")))
}

fn number_after_literal(line: &str, needle: &str) -> Option<f64> {
    let index = line.find(needle)?;
    parse_number_prefix(&line[index + needle.len()..])
}

fn parse_number_prefix(text: &str) -> Option<f64> {
    let trimmed = text.trim_start();
    let mut end = 0usize;
    for (index, ch) in trimmed.char_indices() {
        if ch.is_ascii_digit() || matches!(ch, '+' | '-' | '.' | 'e' | 'E') {
            end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    trimmed[..end]
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

pub fn fetch(agent: &ureq::Agent, spec: &ProbeSpec) -> Result<Snapshot, String> {
    spec.validate()?;
    if spec.url.is_empty() {
        return Err("probe URL not configured".into());
    }
    let started = Instant::now();
    let mut resp = agent.get(&spec.url).call().map_err(sanitize_http_error)?;
    let rtt_ms = started.elapsed().as_secs_f64() * 1000.0;
    let body = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_string()
        .map_err(|_| "probe response exceeded size limit or read error".to_owned())?;
    let value = extract_metric(&body, &spec.json_path, rtt_ms)?;
    let level = spec.evaluate(value);
    let ts = now();
    let label = if spec.name.is_empty() {
        "HTTP PROBE"
    } else {
        &spec.name
    };
    let unit = if spec.unit.is_empty() {
        "ms"
    } else {
        &spec.unit
    };
    let mut snap = Snapshot {
        id: "probe".into(),
        source: sanitize(label),
        observed: ts,
        fetched: ts,
        lines: vec![format!("{label}  {value:.2} {unit} [{}]", level.label())],
        values: vec![value, level.code()],
        ..Snapshot::default()
    };
    snap.histories.insert("probe".into(), vec![value]);
    Ok(snap)
}

fn sanitize_http_error(error: ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(code) => format!("probe HTTP status {code}"),
        ureq::Error::Timeout(_) => "probe request timed out".into(),
        ureq::Error::HostNotFound => "probe host not found".into(),
        ureq::Error::Tls(_) => "probe TLS connection failed".into(),
        _ => "probe network request failed".into(),
    }
}

pub fn demo_snapshot(spec: &ProbeSpec, seed: u64, tick: u64) -> Snapshot {
    let label = if spec.name.is_empty() {
        "RELAY LATENCY"
    } else {
        &spec.name
    };
    let unit = if spec.unit.is_empty() {
        "ms"
    } else {
        &spec.unit
    };
    let phase = (tick / 6) as f64 * 0.25 + (seed % 97) as f64 * 0.1;
    let history: Vec<f64> = (0..48)
        .map(|i| {
            let t = phase + i as f64 * 0.22;
            42.0 + 18.0 * t.sin() + 7.5 * (t * 2.3).cos()
        })
        .collect();
    let latest = history.last().copied().unwrap_or(42.0);
    let level = spec.evaluate(latest);
    let mut snap = Snapshot {
        id: "probe".into(),
        source: format!("LOCAL DISPLAY DATA // {label}"),
        lines: vec![format!("{label}  {latest:.1} {unit} [{}]", level.label())],
        values: vec![latest, level.code()],
        ..Snapshot::default()
    };
    snap.histories.insert("probe".into(), history);
    snap
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::{Shutdown, TcpListener},
        thread,
        time::Duration,
    };

    #[test]
    fn json_path_extracts_nested_keys_arrays_and_slashes() {
        let body =
            r#"{"services":[{"latency_ms":42.5},{"latency_ms":"19.25"}],"codes":{"200":99.5}}"#;
        assert_eq!(
            extract_json_number(body, "services[0].latency_ms").unwrap(),
            42.5
        );
        assert_eq!(
            extract_json_number(body, "$.services[1].latency_ms").unwrap(),
            19.25
        );
        assert_eq!(
            extract_json_number(body, "/services/0/latency_ms").unwrap(),
            42.5
        );
        assert_eq!(extract_json_number(body, "codes.200").unwrap(), 99.5);
    }

    #[test]
    fn path_depth_and_validation_reject_bad_inputs() {
        assert!(extract_json_number("{}", "a.b.c.d.e.f.g.h.i").is_err());
        let bad = ProbeSpec {
            url: "ftp://example.invalid/x".into(),
            ..ProbeSpec::default()
        };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn thresholds_classify_ok_warn_and_crit() {
        let spec = ProbeSpec {
            warn_above: Some(50.0),
            crit_above: Some(80.0),
            warn_below: Some(10.0),
            crit_below: Some(5.0),
            ..ProbeSpec::default()
        };
        assert_eq!(spec.evaluate(25.0), ProbeLevel::Ok);
        assert_eq!(spec.evaluate(60.0), ProbeLevel::Warn);
        assert_eq!(spec.evaluate(90.0), ProbeLevel::Crit);
        assert_eq!(spec.evaluate(8.0), ProbeLevel::Warn);
        assert_eq!(spec.evaluate(2.0), ProbeLevel::Crit);
    }

    #[test]
    fn local_http_fetch_extracts_metric_and_enforces_size_limit() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            let payload = r#"{"metrics":{"rtt":37.5}}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
            let _ = stream.flush();
            let _ = stream.shutdown(Shutdown::Write);
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .into();
        let spec = ProbeSpec {
            name: "Local RTT".into(),
            url: format!("http://{addr}/status"),
            json_path: "metrics.rtt".into(),
            unit: "ms".into(),
            warn_above: Some(30.0),
            ..ProbeSpec::default()
        };
        let snap = fetch(&agent, &spec).unwrap();
        handle.join().unwrap();
        assert_eq!(snap.values, vec![37.5, ProbeLevel::Warn.code()]);
        assert_eq!(snap.histories["probe"], vec![37.5]);
    }
}
