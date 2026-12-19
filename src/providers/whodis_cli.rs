//! Subprocess bridge to the `whodis` v2 CLI JSON report schema (`schema_version: 6`).

use super::*;
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_CLI_STDOUT: usize = 4 * 1024 * 1024;

pub(super) fn try_whodis_cli(target: &str, kind: TargetKind) -> Option<WhodisDossier> {
    let bin = discover_whodis_bin()?;
    let json_bytes = run_whodis_cmd(&bin, target, kind)?;
    let root: Value = serde_json::from_slice(&json_bytes).ok()?;
    let report = root
        .get("reports")
        .and_then(|r| r.as_array())
        .and_then(|a| a.first())
        .unwrap_or(&root);
    parse_whodis_report(report, target, kind)
}

pub(super) fn discover_whodis_bin() -> Option<PathBuf> {
    if let Ok(env_bin) = std::env::var("CYBERCENTER_WHODIS_BIN") {
        let p = PathBuf::from(env_bin.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(found) = find_on_path("whodis") {
        return Some(found);
    }
    if let Ok(home) = std::env::var("HOME") {
        let local = PathBuf::from(home).join(".local/bin/whodis");
        if local.is_file() {
            return Some(local);
        }
    }
    None
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(&exe_name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn run_whodis_cmd(bin: &Path, target: &str, kind: TargetKind) -> Option<Vec<u8>> {
    let mut cmd = Command::new(bin);
    if kind == TargetKind::Domain {
        cmd.args(["investigate", target, "--json", "--timeout", "16s"]);
    } else {
        cmd.args([target, "--json", "--timeout", "12s"]);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::with_capacity(32 * 1024);
        let _ = stdout.take(MAX_CLI_STDOUT as u64).read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(40));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let bytes = reader.join().ok()?;
    (!bytes.is_empty()).then_some(bytes)
}

pub(super) fn parse_whodis_report(
    report: &Value,
    target: &str,
    kind: TargetKind,
) -> Option<WhodisDossier> {
    let canonical = str_at(report, &["subject", "canonical"])
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| target.to_string());
    let mut d = WhodisDossier {
        target: canonical,
        kind,
        origin: EngineOrigin::WhodisCli,
        observed_unix: now_unix(),
        ..Default::default()
    };
    if let Some(reg) = report.get("registration") {
        parse_registration(reg, &mut d.registration);
    }
    if let Some(diag) = report.get("diagnosis") {
        parse_diagnosis(diag, &mut d);
    }
    if let Some(inv) = report.get("investigation") {
        parse_investigation(inv, &mut d);
    }
    if let Some(arr) = report.get("findings").and_then(Value::as_array) {
        parse_findings(arr, &mut d.findings);
    }
    if let Some(arr) = report.get("errors").and_then(Value::as_array) {
        for e in arr.iter().take(6) {
            if let Some(msg) = e.get("message").and_then(Value::as_str) {
                d.errors.push(msg.to_string());
            }
        }
    }
    Some(d)
}

fn parse_registration(reg: &Value, out: &mut RegistrationInfo) {
    out.protocol = str_at(reg, &["route", "protocol"])
        .unwrap_or_default()
        .to_ascii_uppercase();
    out.authority = str_at(reg, &["route", "endpoint"]).unwrap_or_default();
    let Some(obj) = reg.get("object") else {
        return;
    };
    out.registrar = str_field(obj, "registrar");
    out.iana_id = str_field(obj, "registrar_iana_id");
    out.handle = str_field(obj, "handle");
    out.country = str_field(obj, "country");
    out.asn = str_field(obj, "asn");
    out.asn_name = str_field(obj, "asn_name");
    if out.asn_name.is_empty() && !out.asn.is_empty() {
        out.asn_name = str_field(obj, "name");
    }
    out.dnssec_signed = str_field(obj, "dnssec").eq_ignore_ascii_case("signed")
        || obj
            .get("secure_dns")
            .and_then(|s| s.get("delegation_signed"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    out.ds_key_tag = obj
        .get("secure_dns")
        .and_then(|s| s.get("ds_data"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|d| d.get("key_tag"))
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    out.statuses = str_vec(obj, "status");
    out.nameservers = str_vec(obj, "nameservers");
    out.cidr = str_vec(obj, "cidr");
    parse_reg_events(obj, out);
    parse_reg_org(obj, out);
}

fn parse_reg_events(obj: &Value, out: &mut RegistrationInfo) {
    let Some(events) = obj.get("events").and_then(Value::as_array) else {
        return;
    };
    for ev in events {
        let action = str_field(ev, "action").to_ascii_lowercase();
        let date = str_field(ev, "date");
        let short = date.get(..10).unwrap_or(&date).to_string();
        if action.contains("registration") || action.contains("creat") {
            out.created = short;
            if let Some(days) = days_since_iso(&date) {
                out.age_days = days.max(0);
            }
        } else if action.contains("expir") {
            out.expires = short;
            if let Some(days) = days_since_iso(&date) {
                out.days_to_expiry = Some(-days);
            }
        } else if (action.contains("changed") || action.contains("update"))
            && out.updated.is_empty()
        {
            out.updated = short;
        }
    }
}

fn parse_reg_org(obj: &Value, out: &mut RegistrationInfo) {
    let Some(ents) = obj.get("entities").and_then(Value::as_array) else {
        return;
    };
    for ent in ents {
        let org = str_field(ent, "organization");
        let name = str_field(ent, "name");
        if !org.is_empty() {
            out.registrant_org = org;
            return;
        }
        if !name.is_empty() && out.registrant_org.is_empty() {
            out.registrant_org = name;
        }
    }
}

fn parse_diagnosis(diag: &Value, d: &mut WhodisDossier) {
    if let Some(recs) = diag
        .get("dns")
        .and_then(|x| x.get("inventory"))
        .and_then(|x| x.get("records"))
        .and_then(Value::as_array)
    {
        for r in recs.iter().take(48) {
            d.dns_records.push(DnsRec {
                owner: str_field(r, "name"),
                rtype: str_field(r, "type"),
                ttl: r.get("ttl").and_then(Value::as_u64).unwrap_or(0) as u32,
                value: str_field(r, "value"),
            });
        }
    }
    parse_delegation(diag, d);
    parse_http_tls(diag, d);
    parse_mail(diag, d);
}

fn parse_delegation(diag: &Value, d: &mut WhodisDossier) {
    let Some(hops) = diag
        .get("delegation")
        .and_then(|x| x.get("trace"))
        .and_then(Value::as_array)
    else {
        return;
    };
    for h in hops.iter().take(12) {
        d.delegation.push(DelegationHop {
            zone: str_field(h, "zone"),
            server: str_field(h, "server"),
            rcode: str_field(h, "rcode"),
            rtt_ms: ns_to_ms(h.get("duration_ns")),
            dnssec: str_field(h, "dnssec"),
            lame: h.get("lame").and_then(Value::as_bool).unwrap_or(false),
        });
    }
}

fn parse_http_tls(diag: &Value, d: &mut WhodisDossier) {
    if let Some(arr) = diag.get("http").and_then(Value::as_array)
        && let Some(best) = arr
            .iter()
            .find(|p| p.get("healthy").and_then(Value::as_bool).unwrap_or(false))
            .or_else(|| arr.first())
    {
        d.web.final_url = str_field(best, "final_url");
        if d.web.final_url.is_empty() {
            d.web.final_url = str_field(best, "url");
        }
        d.web.status = best.get("status").and_then(Value::as_u64).unwrap_or(0) as u16;
        d.web.server = str_field(best, "server");
        d.web.http3 = best.get("http3").and_then(Value::as_bool).unwrap_or(false);
        d.web.hsts = best.get("hsts_max_age").is_some();
        d.web.hsts_preload = best
            .get("hsts_preload")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        d.web.rtt_ms = ns_to_ms(best.get("duration_ns"));
    }
    if let Some(arr) = diag.get("tls").and_then(Value::as_array)
        && let Some(best) = arr
            .iter()
            .find(|p| p.get("verified").and_then(Value::as_bool).unwrap_or(false))
            .or_else(|| arr.first())
    {
        d.tls.verified = best
            .get("verified")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        d.tls.version = str_field(best, "version");
        d.tls.cipher = str_field(best, "cipher_suite");
        d.tls.alpn = str_field(best, "alpn");
        d.tls.issuer = str_field(best, "issuer");
        d.tls.subject = str_field(best, "subject");
        d.tls.ocsp_stapled = best
            .get("ocsp_stapled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        d.tls.sct_count = best.get("sct_count").and_then(Value::as_u64).unwrap_or(0) as u16;
        d.tls.sans = str_vec(best, "dns_names");
        let after = str_field(best, "not_after");
        if !after.starts_with("0001-")
            && let Some(days) = days_since_iso(&after)
        {
            d.tls.days_left = Some(-days);
        }
    }
}

fn parse_mail(diag: &Value, d: &mut WhodisDossier) {
    d.mail.null_mx = diag
        .get("null_mx")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Some(spf) = diag.get("spf") {
        d.mail.spf_present = true;
        d.mail.spf_lookups = spf.get("lookups").and_then(Value::as_u64).unwrap_or(0) as u8;
        let perm = spf
            .get("perm_error")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        d.mail.spf_policy = if perm { "permerror" } else { "configured" }.into();
    }
    if let Some(dmarc) = diag.get("dmarc") {
        d.mail.dmarc_present = true;
        d.mail.dmarc_policy = str_field(dmarc, "p");
    }
    if let Some(arr) = diag.get("mail").and_then(Value::as_array) {
        for m in arr.iter().take(6) {
            let host = str_field(m, "host");
            if !host.is_empty() {
                d.mail.mx_hosts.push(host);
            }
            d.mail.starttls |= m.get("starttls").and_then(Value::as_bool).unwrap_or(false);
            d.mail.tls_verified |= m
                .get("tls_verified")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        }
    }
    parse_mail_records(d);
}

fn parse_mail_records(d: &mut WhodisDossier) {
    for r in &d.dns_records {
        if r.rtype == "MX" {
            let host = r
                .value
                .split_whitespace()
                .last()
                .unwrap_or(&r.value)
                .trim_end_matches('.');
            if !host.is_empty() && !d.mail.mx_hosts.iter().any(|h| h.eq_ignore_ascii_case(host)) {
                d.mail.mx_hosts.push(host.to_string());
            }
        } else if r.owner.starts_with("_mta-sts.") {
            d.mail.mta_sts = true;
        } else if r.owner.starts_with("_smtp._tls.") {
            d.mail.tls_rpt = true;
        }
    }
}

fn parse_investigation(inv: &Value, d: &mut WhodisDossier) {
    d.summary = str_field(inv, "summary");
    if let Some(hp) = inv.get("homepage") {
        parse_homepage(hp, &mut d.web);
    }
    if let Some(comps) = inv.get("components").and_then(Value::as_array) {
        for c in comps.iter().take(16) {
            let ev = c
                .get("evidence")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .map(|e| format!("{}: {}", str_field(e, "field"), str_field(e, "value")))
                .unwrap_or_default();
            d.stack.push(StackEntry {
                category: str_field(c, "category"),
                name: str_field(c, "name"),
                version: str_field(c, "version"),
                role: str_field(c, "role"),
                confidence: str_field(c, "confidence").to_ascii_uppercase(),
                evidence: ev,
            });
        }
    }
    parse_networks(inv, d);
    if let Some(links) = inv.get("links").and_then(Value::as_array) {
        for l in links.iter().take(8) {
            let label = str_field(l, "label");
            let url = str_field(l, "url");
            if !label.is_empty() && !url.is_empty() {
                d.research_links.push((label, url));
            }
        }
    }
}

fn parse_homepage(hp: &Value, web: &mut WebProfile) {
    if web.status == 0 {
        web.status = hp.get("status").and_then(Value::as_u64).unwrap_or(0) as u16;
    }
    if web.final_url.is_empty() {
        web.final_url = str_field(hp, "url");
    }
    web.http_version = str_field(hp, "http_version");
    web.decoded_bytes = hp.get("decoded_bytes").and_then(Value::as_u64).unwrap_or(0) as usize;
    if let Some(sec) = hp.get("security") {
        web.hsts |= sec.get("hsts").and_then(Value::as_bool).unwrap_or(false);
        web.csp |= sec.get("csp").and_then(Value::as_bool).unwrap_or(false);
        web.frame_protection |= sec
            .get("frame_protection")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        web.no_sniff |= sec
            .get("no_sniff")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        web.referrer_policy |= sec
            .get("referrer_policy")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        web.permissions_policy |= sec
            .get("permissions_policy")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    }
    if let Some(assets) = hp.get("assets") {
        web.scripts = assets.get("scripts").and_then(Value::as_u64).unwrap_or(0) as u16;
        web.stylesheets = assets
            .get("stylesheets")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u16;
        web.images = assets.get("images").and_then(Value::as_u64).unwrap_or(0) as u16;
        web.third_party_origins = assets
            .get("third_party_origin_total")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u16;
    }
}

fn parse_networks(inv: &Value, d: &mut WhodisDossier) {
    let Some(nets) = inv.get("networks").and_then(Value::as_array) else {
        return;
    };
    for n in nets.iter().take(12) {
        let ptr = str_vec(n, "ptr").into_iter().next().unwrap_or_default();
        let cidr = str_vec(n, "cidr").into_iter().next().unwrap_or_default();
        d.networks.push(NetworkNode {
            address: str_field(n, "address"),
            ptr,
            fcrdns: str_field(n, "fcrdns"),
            asn: str_field(n, "origin_asn"),
            cidr,
            operator: str_field(n, "operator"),
            provider: str_field(n, "provider"),
            cloud_provider: str_field(n, "cloud_provider"),
            cloud_region: str_field(n, "cloud_region"),
            rpki_status: str_field(n, "rpki_status"),
            country: str_field(n, "country"),
            rtt_ms: 0.0,
        });
    }
}

fn parse_findings(arr: &[Value], out: &mut Vec<DiagFinding>) {
    for f in arr.iter().take(24) {
        let id = str_field(f, "id");
        let sev = FindingSev::parse(&str_field(f, "severity"));
        out.push(DiagFinding {
            axis: axis_for_finding(&id),
            id,
            severity: sev,
            title: str_field(f, "title"),
            summary: str_field(f, "summary"),
            subject: str_field(f, "subject"),
        });
    }
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn str_at(v: &Value, path: &[&str]) -> Option<String> {
    let mut cur = v;
    for k in path {
        cur = cur.get(*k)?;
    }
    cur.as_str().map(ToString::to_string)
}

fn str_vec(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn ns_to_ms(v: Option<&Value>) -> f32 {
    v.and_then(Value::as_u64).unwrap_or(0) as f32 / 1_000_000.0
}

/// Approximate days elapsed since an ISO-8601 date (`YYYY-MM-DD...`). Negative = future.
pub(super) fn days_since_iso(iso: &str) -> Option<i32> {
    let date = iso.get(..10)?;
    let mut parts = date.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    let target_days = civil_to_days(y, m, d);
    let now_days = (now_unix() / 86_400) as i64;
    Some((now_days - target_days).clamp(-40_000, 40_000) as i32)
}

fn civil_to_days(y: i64, m: i64, d: i64) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
