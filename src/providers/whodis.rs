//! WHODIS Domain Investigation Suite provider & normalized intelligence model.
//!
//! Bridges the real `whodis` v2 CLI engine (when available via `CYBERCENTER_WHODIS_BIN`,
//! `PATH`, or `~/.local/bin/whodis`) with a zero-dependency pure-Rust fallback engine
//! (RDAP + RFC 1035 UDP/53 DNS + HTTPS header/stack probe) and 4 interconnected
//! deterministic `--demo` dossiers (zero network calls in demo mode).

#[path = "whodis_cli.rs"]
mod cli;
#[path = "whodis_demo.rs"]
mod demo;
#[path = "whodis_native.rs"]
mod native;

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub use demo::{DEMO_TARGETS, demo_dossier, demo_for_target};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TargetKind {
    #[default]
    Domain,
    Ip,
    Cidr,
    Asn,
}

impl TargetKind {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Domain => "DOMAIN",
            Self::Ip => "IP",
            Self::Cidr => "CIDR",
            Self::Asn => "ASN",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EngineOrigin {
    WhodisCli,
    NativeRust,
    #[default]
    Demo,
}

impl EngineOrigin {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::WhodisCli => "[WHODIS v2]",
            Self::NativeRust => "[RUST LIVE]",
            Self::Demo => "[DEMO]",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
pub enum FindingSev {
    Pass,
    #[default]
    Info,
    Warn,
    Error,
}

impl FindingSev {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "CRIT",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "pass" | "ok" => Self::Pass,
            "warning" | "warn" => Self::Warn,
            "error" | "fail" | "critical" => Self::Error,
            _ => Self::Info,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PivotKind {
    #[default]
    Nameserver,
    Ip,
    Asn,
    Mail,
    San,
    Related,
}

impl PivotKind {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Nameserver => "NS",
            Self::Ip => "IP",
            Self::Asn => "ASN",
            Self::Mail => "MX",
            Self::San => "SAN",
            Self::Related => "REL",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RegistrationInfo {
    pub protocol: String,
    pub authority: String,
    pub registrar: String,
    pub iana_id: String,
    pub handle: String,
    pub created: String,
    pub updated: String,
    pub expires: String,
    pub age_days: i32,
    pub days_to_expiry: Option<i32>,
    pub dnssec_signed: bool,
    pub ds_key_tag: Option<u32>,
    pub statuses: Vec<String>,
    pub nameservers: Vec<String>,
    pub country: String,
    pub cidr: Vec<String>,
    pub asn: String,
    pub asn_name: String,
    pub registrant_org: String,
}

#[derive(Clone, Debug, Default)]
pub struct DnsRec {
    pub owner: String,
    pub rtype: String,
    pub ttl: u32,
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub struct DelegationHop {
    pub zone: String,
    pub server: String,
    pub rcode: String,
    pub rtt_ms: f32,
    pub dnssec: String,
    pub lame: bool,
}

#[derive(Clone, Debug, Default)]
pub struct NetworkNode {
    pub address: String,
    pub ptr: String,
    pub fcrdns: String,
    pub asn: String,
    pub cidr: String,
    pub operator: String,
    pub provider: String,
    pub cloud_provider: String,
    pub cloud_region: String,
    pub rpki_status: String,
    pub country: String,
    pub rtt_ms: f32,
}

#[derive(Clone, Debug, Default)]
pub struct TlsInfo {
    pub verified: bool,
    pub version: String,
    pub cipher: String,
    pub alpn: String,
    pub issuer: String,
    pub subject: String,
    pub days_left: Option<i32>,
    pub ocsp_stapled: bool,
    pub sct_count: u16,
    pub sans: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct WebProfile {
    pub final_url: String,
    pub status: u16,
    pub http_version: String,
    pub server: String,
    pub http3: bool,
    pub hsts: bool,
    pub hsts_preload: bool,
    pub csp: bool,
    pub frame_protection: bool,
    pub no_sniff: bool,
    pub referrer_policy: bool,
    pub permissions_policy: bool,
    pub decoded_bytes: usize,
    pub scripts: u16,
    pub stylesheets: u16,
    pub images: u16,
    pub third_party_origins: u16,
    pub rtt_ms: f32,
    pub title: String,
}

#[derive(Clone, Debug, Default)]
pub struct MailInfo {
    pub null_mx: bool,
    pub mx_hosts: Vec<String>,
    pub starttls: bool,
    pub tls_verified: bool,
    pub spf_present: bool,
    pub spf_policy: String,
    pub spf_lookups: u8,
    pub dmarc_present: bool,
    pub dmarc_policy: String,
    pub mta_sts: bool,
    pub tls_rpt: bool,
}

#[derive(Clone, Debug, Default)]
pub struct StackEntry {
    pub category: String,
    pub name: String,
    pub version: String,
    pub role: String,
    pub confidence: String,
    pub evidence: String,
}

#[derive(Clone, Debug, Default)]
pub struct DiagFinding {
    pub id: String,
    pub severity: FindingSev,
    pub axis: u8,
    pub title: String,
    pub summary: String,
    pub subject: String,
}

#[derive(Clone, Debug, Default)]
pub struct PivotTarget {
    pub kind: PivotKind,
    pub value: String,
    pub source: String,
    pub detail: String,
}

/// 6-axis diagnostic posture normalized to `[0.0, 1.0]`.
#[derive(Clone, Copy, Debug, Default)]
pub struct AxisScores {
    pub values: [f32; 6],
    pub pass: u16,
    pub info: u16,
    pub warn: u16,
    pub error: u16,
}

pub const AXIS_LABELS: [&str; 6] = [
    "REG/EPP", "DNS/SEC", "TLS/CRT", "WEB/HDR", "MAIL", "NET/RPKI",
];

#[derive(Clone, Debug, Default)]
pub struct SnapshotDiff {
    pub prev_observed: u64,
    pub deltas: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct WhodisDossier {
    pub target: String,
    pub kind: TargetKind,
    pub origin: EngineOrigin,
    pub observed_unix: u64,
    pub elapsed_ms: u32,
    pub summary: String,
    pub registration: RegistrationInfo,
    pub dns_records: Vec<DnsRec>,
    pub delegation: Vec<DelegationHop>,
    pub networks: Vec<NetworkNode>,
    pub tls: TlsInfo,
    pub web: WebProfile,
    pub mail: MailInfo,
    pub stack: Vec<StackEntry>,
    pub findings: Vec<DiagFinding>,
    pub pivots: Vec<PivotTarget>,
    pub scores: AxisScores,
    pub research_links: Vec<(String, String)>,
    pub errors: Vec<String>,
}

impl WhodisDossier {
    pub fn primary_asn_u32(&self) -> Option<u32> {
        parse_asn_u32(&self.registration.asn)
            .or_else(|| self.networks.iter().find_map(|n| parse_asn_u32(&n.asn)))
    }

    pub fn primary_ip(&self) -> Option<&str> {
        if self.kind == TargetKind::Ip {
            return Some(&self.target);
        }
        self.networks
            .first()
            .map(|n| n.address.as_str())
            .or_else(|| {
                self.dns_records
                    .iter()
                    .find(|r| r.rtype == "A" || r.rtype == "AAAA")
                    .map(|r| r.value.as_str())
            })
    }
}

pub fn parse_asn_u32(raw: &str) -> Option<u32> {
    let s = raw.trim().trim_start_matches(['A', 'a', 'S', 's']);
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u32>().ok()
}

/// Normalizes user input (domain, URL, IPv4/IPv6, CIDR, ASN) safely.
pub fn normalize_target(raw: &str) -> Option<(String, TargetKind)> {
    let mut s = raw.trim().to_string();
    if s.is_empty() || s.len() > 253 {
        return None;
    }
    if let Some((_, rest)) = s.split_once("://") {
        s = rest.split('/').next().unwrap_or("").to_string();
        if let Some((host, _)) = s.split_once(':')
            && !s.starts_with('[')
        {
            s = host.to_string();
        }
        s = s.trim_matches(['[', ']']).to_string();
    }
    let clean: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '/' | '_'))
        .collect();
    if clean.is_empty() {
        return None;
    }
    classify_clean_target(clean)
}

fn classify_clean_target(clean: String) -> Option<(String, TargetKind)> {
    if let Some(n) = parse_asn_u32(&clean)
        && (clean.starts_with("AS") || clean.starts_with("as"))
    {
        return Some((format!("AS{n}"), TargetKind::Asn));
    }
    if let Some((ip_part, prefix)) = clean.split_once('/')
        && ip_part.parse::<IpAddr>().is_ok()
        && prefix.parse::<u8>().is_ok_and(|p| p <= 128)
    {
        return Some((clean, TargetKind::Cidr));
    }
    if clean.parse::<IpAddr>().is_ok() {
        return Some((clean, TargetKind::Ip));
    }
    let dom = clean.trim_matches('.').to_ascii_lowercase();
    if dom.contains('.') && dom.len() >= 3 {
        return Some((dom, TargetKind::Domain));
    }
    None
}

/// Runs a real live investigation (preferring `whodis` v2 CLI, falling back to pure Rust).
pub fn investigate_live(raw_target: &str) -> WhodisDossier {
    let Some((target, kind)) = normalize_target(raw_target) else {
        let mut d = demo_dossier(0);
        d.errors.push(format!("Invalid target: {raw_target}"));
        return d;
    };
    let t0 = Instant::now();
    let mut dossier = match cli::try_whodis_cli(&target, kind) {
        Some(mut d) => {
            d.elapsed_ms = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
            d
        }
        None => {
            let mut d = native::investigate_native(&target, kind);
            d.elapsed_ms = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
            d
        }
    };
    finalize_dossier(&mut dossier);
    dossier
}

/// Initial background feed acquisition when the Whodis channel loads in live mode.
pub fn fetch_initial() -> WhodisDossier {
    let default = std::env::var("CYBERCENTER_WHODIS_TARGET")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "cyberfracture.com".to_string());
    investigate_live(&default)
}

pub(crate) fn finalize_dossier(d: &mut WhodisDossier) {
    if d.observed_unix == 0 {
        d.observed_unix = now_unix();
    }
    if d.pivots.is_empty() {
        d.pivots = extract_pivots(d);
    }
    d.scores = compute_axis_scores(d);
    if d.summary.is_empty() {
        d.summary = synthesize_summary(d);
    }
}

pub(crate) fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub(crate) fn axis_for_finding(id: &str) -> u8 {
    let low = id.to_ascii_lowercase();
    const RULES: &[(&[&str], u8)] = &[
        (&["reg", "whois", "rdap"], 0),
        (&["dns", "delegat", "dnssec"], 1),
        (&["tls", "cert", "tlsa"], 2),
        (&["web", "http", "homepage"], 3),
        (&["mail", "spf", "dmarc"], 4),
    ];
    for &(keys, axis) in RULES {
        if keys.iter().any(|k| low.contains(k)) {
            return axis;
        }
    }
    5
}

pub(crate) fn compute_axis_scores(d: &WhodisDossier) -> AxisScores {
    let mut s = AxisScores {
        values: [
            score_registration(d),
            score_dns(d),
            score_tls(d),
            score_web(d),
            score_mail(d),
            score_network(d),
        ],
        ..Default::default()
    };
    for f in &d.findings {
        match f.severity {
            FindingSev::Pass => s.pass += 1,
            FindingSev::Info => s.info += 1,
            FindingSev::Warn => {
                s.warn += 1;
                let a = (f.axis as usize).min(5);
                s.values[a] = (s.values[a] - 0.10).clamp(0.15, 1.0);
            }
            FindingSev::Error => {
                s.error += 1;
                let a = (f.axis as usize).min(5);
                s.values[a] = (s.values[a] - 0.22).clamp(0.10, 1.0);
            }
        }
    }
    s
}

fn score_registration(d: &WhodisDossier) -> f32 {
    let mut v = 0.45_f32;
    if !d.registration.registrar.is_empty() || !d.registration.asn_name.is_empty() {
        v += 0.22;
    }
    if d.registration
        .statuses
        .iter()
        .any(|s| s.contains("prohibited") || s.contains("active"))
    {
        v += 0.18;
    }
    if d.registration.days_to_expiry.is_some_and(|days| days > 60) {
        v += 0.15;
    }
    v.clamp(0.2, 1.0)
}

fn score_dns(d: &WhodisDossier) -> f32 {
    if d.kind != TargetKind::Domain {
        return 0.78;
    }
    let mut v = 0.30_f32;
    if !d.dns_records.is_empty() {
        v += 0.30;
    }
    if d.registration.nameservers.len() >= 2 {
        v += 0.18;
    }
    if d.registration.dnssec_signed {
        v += 0.22;
    }
    v.clamp(0.18, 1.0)
}

fn score_tls(d: &WhodisDossier) -> f32 {
    if d.kind != TargetKind::Domain {
        return 0.72;
    }
    let mut v = 0.25_f32;
    if d.tls.verified {
        v += 0.35;
    }
    if d.tls.version.contains("1.3") {
        v += 0.18;
    } else if !d.tls.version.is_empty() {
        v += 0.10;
    }
    if d.tls.ocsp_stapled || d.tls.sct_count > 0 {
        v += 0.12;
    }
    if d.tls.days_left.is_some_and(|days| days > 21) {
        v += 0.10;
    }
    v.clamp(0.15, 1.0)
}

fn score_web(d: &WhodisDossier) -> f32 {
    if d.kind != TargetKind::Domain {
        return 0.70;
    }
    let w = &d.web;
    let flags = [
        w.status > 0 && w.status < 400,
        w.hsts,
        w.csp,
        w.frame_protection,
        w.no_sniff,
        w.referrer_policy,
        w.http3,
    ];
    let hits = flags.iter().filter(|&&b| b).count() as f32;
    (0.24 + hits * 0.108).clamp(0.15, 1.0)
}

fn score_mail(d: &WhodisDossier) -> f32 {
    if d.kind != TargetKind::Domain {
        return 0.74;
    }
    let mut v = 0.28_f32;
    if d.mail.spf_present {
        v += 0.24;
    }
    if d.mail.dmarc_present {
        v += 0.26;
    }
    if d.mail.starttls || d.mail.null_mx {
        v += 0.14;
    }
    if d.mail.mta_sts || d.mail.tls_rpt {
        v += 0.08;
    }
    v.clamp(0.15, 1.0)
}

fn score_network(d: &WhodisDossier) -> f32 {
    let mut v = 0.35_f32;
    if !d.networks.is_empty() || !d.registration.cidr.is_empty() {
        v += 0.28;
    }
    if d.networks
        .iter()
        .any(|n| n.rpki_status.eq_ignore_ascii_case("valid"))
    {
        v += 0.22;
    }
    if d.networks
        .iter()
        .any(|n| !n.operator.is_empty() || !n.provider.is_empty())
    {
        v += 0.15;
    }
    v.clamp(0.2, 1.0)
}

pub(crate) fn extract_pivots(d: &WhodisDossier) -> Vec<PivotTarget> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for ns in &d.registration.nameservers {
        push_pivot(
            &mut out,
            &mut seen,
            &d.target,
            PivotKind::Nameserver,
            ns,
            "registration.ns",
            "Authoritative NS".into(),
        );
    }
    for n in &d.networks {
        let lbl = if !n.provider.is_empty() {
            &n.provider
        } else {
            &n.operator
        };
        let detail = format!("{} {lbl}", n.cidr).trim().to_string();
        push_pivot(
            &mut out,
            &mut seen,
            &d.target,
            PivotKind::Ip,
            &n.address,
            "network.ip",
            detail,
        );
        push_pivot(
            &mut out,
            &mut seen,
            &d.target,
            PivotKind::Asn,
            &n.asn,
            "network.asn",
            lbl.clone(),
        );
    }
    push_pivot(
        &mut out,
        &mut seen,
        &d.target,
        PivotKind::Asn,
        &d.registration.asn,
        "registration.asn",
        d.registration.asn_name.clone(),
    );
    for mx in &d.mail.mx_hosts {
        push_pivot(
            &mut out,
            &mut seen,
            &d.target,
            PivotKind::Mail,
            mx,
            "dns.mx",
            "Mail Exchanger".into(),
        );
    }
    for san in d.tls.sans.iter().take(6) {
        push_pivot(
            &mut out,
            &mut seen,
            &d.target,
            PivotKind::San,
            san.trim_start_matches("*."),
            "tls.san",
            "Certificate SAN".into(),
        );
    }
    out.truncate(18);
    out
}

fn push_pivot(
    out: &mut Vec<PivotTarget>,
    seen: &mut BTreeSet<String>,
    self_target: &str,
    kind: PivotKind,
    val: &str,
    source: &str,
    detail: String,
) {
    let v = val.trim().trim_end_matches('.').to_string();
    let key = format!("{}:{}", kind.tag(), v.to_ascii_lowercase());
    if v.is_empty() || v.eq_ignore_ascii_case(self_target) || !seen.insert(key) {
        return;
    }
    out.push(PivotTarget {
        kind,
        value: v,
        source: source.into(),
        detail,
    });
}

fn synthesize_summary(d: &WhodisDossier) -> String {
    let mut parts = Vec::new();
    if !d.web.server.is_empty() {
        parts.push(format!("Server: {}", d.web.server));
    }
    if let Some(n) = d.networks.first() {
        let op = if !n.provider.is_empty() {
            &n.provider
        } else {
            &n.operator
        };
        if !op.is_empty() {
            parts.push(format!("Net: {op}"));
        }
    }
    if !d.registration.registrar.is_empty() {
        parts.push(format!(
            "Reg: {}",
            short_name(&d.registration.registrar, 24)
        ));
    }
    if parts.is_empty() {
        format!("{} ({})", d.target, d.kind.badge())
    } else {
        parts.join(" · ")
    }
}

pub(crate) fn short_name(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Computes semantic changes between two observations of the same target.
pub fn compute_diff(prev: &WhodisDossier, curr: &WhodisDossier) -> SnapshotDiff {
    let mut deltas = Vec::new();
    diff_sets("IP", &ip_set(prev), &ip_set(curr), &mut deltas);
    diff_sets("NS", &ns_set(prev), &ns_set(curr), &mut deltas);
    if prev.registration.registrar != curr.registration.registrar {
        deltas.push(format!(
            "REGISTRAR {} -> {}",
            prev.registration.registrar, curr.registration.registrar
        ));
    }
    if prev.tls.days_left != curr.tls.days_left {
        deltas.push(format!(
            "TLS CERT {:?}d -> {:?}d",
            prev.tls.days_left.unwrap_or(0),
            curr.tls.days_left.unwrap_or(0)
        ));
    }
    if prev.scores.error != curr.scores.error || prev.scores.warn != curr.scores.warn {
        deltas.push(format!(
            "FINDINGS W:{} E:{} -> W:{} E:{}",
            prev.scores.warn, prev.scores.error, curr.scores.warn, curr.scores.error
        ));
    }
    if deltas.is_empty() {
        deltas.push("NO SEMANTIC DRIFT DETECTED".into());
    }
    SnapshotDiff {
        prev_observed: prev.observed_unix,
        deltas,
    }
}

fn ip_set(d: &WhodisDossier) -> BTreeSet<String> {
    d.networks.iter().map(|n| n.address.clone()).collect()
}

fn ns_set(d: &WhodisDossier) -> BTreeSet<String> {
    d.registration
        .nameservers
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect()
}

fn diff_sets(label: &str, old: &BTreeSet<String>, new: &BTreeSet<String>, out: &mut Vec<String>) {
    for added in new.difference(old) {
        out.push(format!("+{label} {added}"));
    }
    for removed in old.difference(new) {
        out.push(format!("-{label} {removed}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_normalization_handles_urls_ips_cidrs_and_asns() {
        assert_eq!(
            normalize_target("https://Example.COM/foo/bar"),
            Some(("example.com".into(), TargetKind::Domain))
        );
        assert_eq!(
            normalize_target("1.1.1.1"),
            Some(("1.1.1.1".into(), TargetKind::Ip))
        );
        assert_eq!(
            normalize_target("104.16.0.0/12"),
            Some(("104.16.0.0/12".into(), TargetKind::Cidr))
        );
        assert_eq!(
            normalize_target("as13335"),
            Some(("AS13335".into(), TargetKind::Asn))
        );
        assert_eq!(normalize_target("   "), None);
    }

    #[test]
    fn demo_dossiers_populate_scores_and_pivots() {
        for i in 0..DEMO_TARGETS.len() {
            let d = demo_dossier(i);
            assert!(!d.target.is_empty());
            assert!(!d.pivots.is_empty());
            assert!(d.scores.values.iter().all(|&v| (0.0..=1.0).contains(&v)));
        }
    }

    #[test]
    fn diff_detects_ip_change() {
        let a = demo_dossier(0);
        let mut b = a.clone();
        b.networks.push(NetworkNode {
            address: "198.51.100.99".into(),
            ..Default::default()
        });
        let diff = compute_diff(&a, &b);
        assert!(diff.deltas.iter().any(|s| s.contains("+IP 198.51.100.99")));
    }

    #[test]
    fn cli_json_v6_parser_extracts_full_investigation() {
        let sample = serde_json::json!({
            "schema_version": 6,
            "subject": {"canonical": "example.com"},
            "registration": {
                "route": {"protocol": "rdap", "endpoint": "https://rdap.verisign.com/com/v1/"},
                "object": {
                    "registrar": "IANA",
                    "dnssec": "signed",
                    "status": ["client transfer prohibited"],
                    "nameservers": ["a.iana-servers.net", "b.iana-servers.net"],
                    "events": [
                        {"action": "registration", "date": "1995-08-14T04:00:00Z"},
                        {"action": "expiration", "date": "2028-08-13T04:00:00Z"}
                    ]
                }
            },
            "diagnosis": {
                "dmarc": {"p": "reject"},
                "spf": {"lookups": 1, "perm_error": false},
                "dns": {"inventory": {"records": [{"name": "example.com", "type": "A", "ttl": 300, "value": "93.184.216.34"}]}},
                "delegation": {"trace": [{"zone": ".", "server": "a.root-servers.net", "rcode": "NOERROR", "duration_ns": 9000000, "dnssec": "secure"}]},
                "http": [{"url": "https://example.com/", "status": 200, "http3": true, "healthy": true, "server": "cloudflare"}],
                "tls": [{"verified": true, "version": "TLS 1.3", "issuer": "DigiCert", "ocsp_stapled": true, "sct_count": 2, "dns_names": ["example.com", "www.example.com"]}]
            },
            "investigation": {
                "summary": "Edge: Cloudflare",
                "components": [{"category": "edge", "name": "Cloudflare", "confidence": "high"}],
                "networks": [{"address": "93.184.216.34", "origin_asn": "AS15133", "cidr": ["93.184.216.0/24"], "operator": "Edgecast", "rpki_status": "valid"}]
            },
            "findings": [{"id": "web.tls", "severity": "pass", "title": "TLS", "summary": "OK"}]
        });
        let mut d = cli::parse_whodis_report(&sample, "example.com", TargetKind::Domain).unwrap();
        finalize_dossier(&mut d);
        assert_eq!(d.origin, EngineOrigin::WhodisCli);
        assert!(d.registration.dnssec_signed);
        assert_eq!(d.dns_records.len(), 1);
        assert_eq!(d.networks[0].asn, "AS15133");
        assert!(d.web.http3);
        assert!(d.tls.verified);
        assert!(!d.pivots.is_empty());
    }
}
