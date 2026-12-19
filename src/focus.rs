//! SYNAPSE LENS — Cross-channel entity brushing, linking, and safe OSC-52 action copy.
//! One shared focus cursor carried on `SceneState` lets any pane highlight correlated
//! IPs, ASNs, prefixes, PIDs, domains, vessels, callsigns, or geographic coordinates.

use crate::scenes::Kind;

#[derive(Clone, Debug, PartialEq)]
pub enum FocusEntity {
    Ip(String),
    Asn(u32),
    Prefix(String),
    Pid(u32),
    Domain(String),
    Mmsi(u32),
    Callsign(String),
    Geo { lat: f64, lon: f64, label: String },
    Time(u64),
}

impl FocusEntity {
    pub fn short_label(&self) -> String {
        match self {
            Self::Ip(ip) => format!("IP {ip}"),
            Self::Asn(asn) => format!("AS{asn}"),
            Self::Prefix(pfx) => format!("PFX {pfx}"),
            Self::Pid(pid) => format!("PID {pid}"),
            Self::Domain(dom) => format!("DNS {dom}"),
            Self::Mmsi(mmsi) => format!("MMSI {mmsi}"),
            Self::Callsign(cs) => format!("FLT {cs}"),
            Self::Geo { lat, lon, label } => format!("{label} {lat:+.1},{lon:+.1}"),
            Self::Time(ts) => format!("T={ts}"),
        }
    }

    /// Generates a safe, sanitized, copy-only diagnostic shell snippet for the entity.
    pub fn suggested_command(&self) -> Option<String> {
        match self {
            Self::Ip(ip) if is_safe_token(ip) => {
                Some(format!("whois -h whois.cymru.com \" -v {ip}\""))
            }
            Self::Asn(asn) => Some(format!(
                "curl -s \"https://stat.ripe.net/data/prefix-overview/data.json?resource=AS{asn}\""
            )),
            Self::Prefix(pfx) if is_safe_token(pfx) => Some(format!(
                "curl -s \"https://stat.ripe.net/data/routing-status/data.json?resource={pfx}\""
            )),
            Self::Pid(pid) => Some(format!("ps -fp {pid} && ss -tunap | grep pid={pid}")),
            Self::Domain(dom) if is_safe_token(dom) => Some(format!(
                "dig +short A {dom} && openssl s_client -servername {dom} -connect {dom}:443 </dev/null"
            )),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FocusContext {
    pub entity: FocusEntity,
    pub source: Kind,
    pub set_at: u64,
    pub summary: String,
}

impl FocusContext {
    pub fn new(entity: FocusEntity, source: Kind, set_at: u64, summary: impl Into<String>) -> Self {
        Self {
            entity,
            source,
            set_at,
            summary: summary.into(),
        }
    }

    pub fn badge(&self) -> String {
        format!("LENS {}", self.entity.short_label())
    }

    pub fn matches_ip(&self, ip: &str) -> bool {
        matches!(&self.entity, FocusEntity::Ip(target) if target == ip)
    }

    pub fn matches_asn(&self, asn: u32) -> bool {
        matches!(self.entity, FocusEntity::Asn(target) if target == asn)
    }

    pub fn matches_pid(&self, pid: u32) -> bool {
        matches!(self.entity, FocusEntity::Pid(target) if target == pid)
    }

    pub fn matches_domain(&self, domain: &str) -> bool {
        matches!(&self.entity, FocusEntity::Domain(target) if target.eq_ignore_ascii_case(domain))
    }

    pub fn matches_geo(&self, lat: f64, lon: f64, deg_tol: f64) -> bool {
        matches!(
            &self.entity,
            FocusEntity::Geo {
                lat: tlat,
                lon: tlon,
                ..
            } if (lat - tlat).abs() <= deg_tol && (lon - tlon).abs() <= deg_tol
        )
    }
}

fn is_safe_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'-' | b'/' | b'_'))
}

/// Encodes an OSC-52 clipboard write sequence (`\x1b]52;c;<base64>\x07`).
pub fn osc52_sequence(text: &str) -> String {
    let encoded = b64_encode(text.as_bytes());
    format!("\x1b]52;c;{encoded}\x07")
}

fn b64_encode(bytes: &[u8]) -> String {
    const TAB: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(TAB[((n >> 18) & 63) as usize] as char);
        out.push(TAB[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TAB[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TAB[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

std::thread_local! {
    static ACTIVE_FOCUS: std::cell::RefCell<Option<FocusContext>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f` with `focus` active on the current thread (mirroring `theme::with_palette`).
pub fn with_focus<R>(focus: Option<&FocusContext>, f: impl FnOnce() -> R) -> R {
    struct Guard(Option<FocusContext>);
    impl Drop for Guard {
        fn drop(&mut self) {
            ACTIVE_FOCUS.with(|c| *c.borrow_mut() = self.0.take());
        }
    }
    let prev = ACTIVE_FOCUS.with(|c| std::mem::replace(&mut *c.borrow_mut(), focus.cloned()));
    let _guard = Guard(prev);
    f()
}

/// Reads the current frame's active Synapse Lens focus entity, if any.
pub fn with_active<R>(f: impl FnOnce(Option<&FocusContext>) -> R) -> R {
    ACTIVE_FOCUS.with(|c| f(c.borrow().as_ref()))
}

pub fn active_matches_ip(ip: &str) -> bool {
    with_active(|f| f.is_some_and(|ctx| ctx.matches_ip(ip)))
}

pub fn active_matches_asn(asn: u32) -> bool {
    with_active(|f| f.is_some_and(|ctx| ctx.matches_asn(asn)))
}

pub fn active_matches_pid(pid: u32) -> bool {
    with_active(|f| f.is_some_and(|ctx| ctx.matches_pid(pid)))
}

pub fn active_matches_geo(lat: f64, lon: f64, deg_tol: f64) -> bool {
    with_active(|f| f.is_some_and(|ctx| ctx.matches_geo(lat, lon, deg_tol)))
}

pub fn is_active() -> bool {
    with_active(|f| f.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_matching_and_safe_command_sanitization() {
        let ctx = FocusContext::new(
            FocusEntity::Ip("198.51.100.7".into()),
            Kind::Threats,
            100,
            "suspicious egress",
        );
        assert!(ctx.matches_ip("198.51.100.7"));
        assert!(!ctx.matches_ip("198.51.100.8"));
        assert!(
            ctx.entity
                .suggested_command()
                .unwrap()
                .contains("198.51.100.7")
        );

        let unsafe_dom = FocusEntity::Domain("evil.com; rm -rf /".into());
        assert!(unsafe_dom.suggested_command().is_none());
    }

    #[test]
    fn osc52_encodes_valid_sequence() {
        let seq = osc52_sequence("dig example.com");
        assert!(seq.starts_with("\x1b]52;c;"));
        assert!(seq.ends_with('\x07'));
    }
}
