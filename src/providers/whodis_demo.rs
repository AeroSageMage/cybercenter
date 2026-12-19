//! Interconnected deterministic offline demo dossiers (`--demo` performs ZERO network calls).

use super::*;

pub const DEMO_TARGETS: [&str; 4] = [
    "cyberfracture.com",
    "atlas-bank.example",
    "104.20.23.154",
    "AS13335",
];

pub fn demo_dossier(idx: usize) -> WhodisDossier {
    let mut d = match idx % DEMO_TARGETS.len() {
        0 => demo_cyberfracture(),
        1 => demo_atlas_bank(),
        2 => demo_ip_cloudflare(),
        _ => demo_asn_13335(),
    };
    finalize_dossier(&mut d);
    d
}

/// Resolves an offline demo dossier when pivoting inside `--demo` mode.
pub fn demo_for_target(raw: &str) -> WhodisDossier {
    let low = raw.trim().to_ascii_lowercase();
    if low.contains("atlas") || low.contains("aws") || low.contains("fastly") {
        return demo_dossier(1);
    }
    let Some((canon, kind)) = normalize_target(raw) else {
        return demo_dossier(0);
    };
    let mut d = match kind {
        TargetKind::Asn => demo_dossier(3),
        TargetKind::Ip | TargetKind::Cidr => demo_dossier(2),
        TargetKind::Domain => demo_dossier(0),
    };
    apply_demo_override(&mut d, canon, kind);
    finalize_dossier(&mut d);
    d
}

fn apply_demo_override(d: &mut WhodisDossier, canon: String, kind: TargetKind) {
    if kind == TargetKind::Asn {
        d.registration.asn = canon.clone();
    }
    d.target = canon;
    d.kind = kind;
}

fn demo_cyberfracture() -> WhodisDossier {
    WhodisDossier {
        target: "cyberfracture.com".into(),
        kind: TargetKind::Domain,
        origin: EngineOrigin::Demo,
        observed_unix: 1_776_632_400,
        elapsed_ms: 412,
        summary: "Edge: Cloudflare · Framework: Astro · DNS: Cloudflare DNS · DNSSEC: Signed"
            .into(),
        registration: RegistrationInfo {
            protocol: "RDAP".into(),
            authority: "rdap.verisign.com".into(),
            registrar: "Cloudflare, Inc.".into(),
            iana_id: "1910".into(),
            handle: "2841904_DOMAIN_COM-VRSN".into(),
            created: "2021-04-12".into(),
            updated: "2026-03-19".into(),
            expires: "2029-04-12".into(),
            age_days: 2077,
            days_to_expiry: Some(845),
            dnssec_signed: true,
            ds_key_tag: Some(2371),
            statuses: vec![
                "client transfer prohibited".into(),
                "client delete prohibited".into(),
                "client update prohibited".into(),
            ],
            nameservers: vec![
                "elliott.ns.cloudflare.com".into(),
                "hera.ns.cloudflare.com".into(),
            ],
            country: "US".into(),
            registrant_org: "CYBERFRACTURE.COM".into(),
            ..Default::default()
        },
        dns_records: vec![
            rec("cyberfracture.com", "A", 300, "104.20.23.154"),
            rec("cyberfracture.com", "A", 300, "172.66.147.243"),
            rec("cyberfracture.com", "AAAA", 300, "2606:4700:10::6814:179a"),
            rec(
                "cyberfracture.com",
                "NS",
                86400,
                "elliott.ns.cloudflare.com",
            ),
            rec("cyberfracture.com", "NS", 86400, "hera.ns.cloudflare.com"),
            rec(
                "cyberfracture.com",
                "MX",
                3600,
                "10 route1.mx.cloudflare.net",
            ),
            rec(
                "cyberfracture.com",
                "MX",
                3600,
                "20 route2.mx.cloudflare.net",
            ),
            rec(
                "cyberfracture.com",
                "TXT",
                300,
                "v=spf1 include:_spf.mx.cloudflare.net -all",
            ),
            rec(
                "_dmarc.cyberfracture.com",
                "TXT",
                3600,
                "v=DMARC1; p=reject; sp=reject; adkim=s; aspf=s",
            ),
            rec(
                "cyberfracture.com",
                "CAA",
                3600,
                "0 issue \"letsencrypt.org\"",
            ),
            rec(
                "cyberfracture.com",
                "DS",
                86400,
                "2371 13 2 C988EC423E3880EB8DD8...",
            ),
            rec("cyberfracture.com", "HTTPS", 300, "1 . alpn=\"h3,h2\""),
            rec(
                "cyberfracture.com",
                "SOA",
                1800,
                "elliott.ns.cloudflare.com dns.cloudflare.com 2026121901",
            ),
        ],
        delegation: vec![
            hop(".", "a.root-servers.net", "NOERROR", 9.4, "secure"),
            hop("com", "a.gtld-servers.net", "NOERROR", 14.2, "secure"),
            hop(
                "cyberfracture.com",
                "elliott.ns.cloudflare.com",
                "NOERROR",
                6.8,
                "secure",
            ),
            hop(
                "cyberfracture.com",
                "hera.ns.cloudflare.com",
                "NOERROR",
                7.1,
                "secure",
            ),
        ],
        networks: vec![
            net(
                "104.20.23.154",
                "AS13335",
                "104.16.0.0/12",
                "Cloudflare, Inc.",
                "Cloudflare",
                "Cloudflare Edge",
                "ANYCAST",
                "valid",
                8.2,
            ),
            net(
                "172.66.147.243",
                "AS13335",
                "172.64.0.0/13",
                "Cloudflare, Inc.",
                "Cloudflare",
                "Cloudflare Edge",
                "ANYCAST",
                "valid",
                8.9,
            ),
            net(
                "2606:4700:10::6814:179a",
                "AS13335",
                "2606:4700::/32",
                "Cloudflare, Inc.",
                "Cloudflare",
                "Cloudflare IPv6",
                "ANYCAST",
                "valid",
                7.6,
            ),
        ],
        tls: TlsInfo {
            verified: true,
            version: "TLS 1.3".into(),
            cipher: "TLS_AES_256_GCM_SHA384".into(),
            alpn: "h3".into(),
            issuer: "Google Trust Services WE1".into(),
            subject: "CN=cyberfracture.com".into(),
            days_left: Some(74),
            ocsp_stapled: true,
            sct_count: 2,
            sans: vec![
                "cyberfracture.com".into(),
                "*.cyberfracture.com".into(),
                "whodis.cyberfracture.com".into(),
                "status.cyberfracture.com".into(),
            ],
        },
        web: WebProfile {
            final_url: "https://cyberfracture.com/".into(),
            status: 200,
            http_version: "HTTP/3".into(),
            server: "cloudflare".into(),
            http3: true,
            hsts: true,
            hsts_preload: true,
            csp: true,
            frame_protection: true,
            no_sniff: true,
            referrer_policy: true,
            permissions_policy: true,
            decoded_bytes: 28_410,
            scripts: 4,
            stylesheets: 2,
            images: 9,
            third_party_origins: 1,
            rtt_ms: 21.4,
            title: "CYBERFRACTURE // SYSTEMS & SECURITY".into(),
        },
        mail: MailInfo {
            null_mx: false,
            mx_hosts: vec![
                "route1.mx.cloudflare.net".into(),
                "route2.mx.cloudflare.net".into(),
            ],
            starttls: true,
            tls_verified: true,
            spf_present: true,
            spf_policy: "hardfail (-all)".into(),
            spf_lookups: 2,
            dmarc_present: true,
            dmarc_policy: "reject".into(),
            mta_sts: true,
            tls_rpt: true,
        },
        stack: vec![
            stack(
                "edge",
                "Cloudflare",
                "",
                "Edge / WAF",
                "HIGH",
                "server: cloudflare + cf-ray",
            ),
            stack(
                "framework",
                "Astro",
                "5.4",
                "Static SSG",
                "HIGH",
                "meta generator: Astro v5.4",
            ),
            stack(
                "web_server",
                "HTTP/3 QUIC",
                "",
                "Transport",
                "HIGH",
                "alt-svc: h3=\":443\"",
            ),
            stack(
                "dns",
                "Cloudflare DNS",
                "",
                "Authoritative NS",
                "HIGH",
                "ns: elliott.ns.cloudflare.com",
            ),
            stack(
                "mail",
                "Cloudflare Routing",
                "",
                "Mail ingress",
                "HIGH",
                "mx: route1.mx.cloudflare.net",
            ),
            stack(
                "security",
                "HSTS Preload",
                "",
                "Transport lock",
                "HIGH",
                "max-age=31536000; preload",
            ),
        ],
        findings: vec![
            finding(
                "reg.epp",
                FindingSev::Pass,
                "EPP Registry Locks",
                "Delete, transfer, and update locks active.",
            ),
            finding(
                "dns.dnssec",
                FindingSev::Pass,
                "DNSSEC Chain Valid",
                "DS tag 2371 (ECDSAP256SHA256) verified from root.",
            ),
            finding(
                "dns.delegation",
                FindingSev::Pass,
                "Clean Delegation",
                "2 authoritative NS with matching glue & zero lame hops.",
            ),
            finding(
                "web.tls",
                FindingSev::Pass,
                "TLS 1.3 + OCSP + SCT",
                "Verified leaf cert valid 74d, 2 CT SCTs embedded.",
            ),
            finding(
                "web.headers",
                FindingSev::Pass,
                "Hardened Web Headers",
                "HSTS preload, CSP, XFO, nosniff, and Permissions-Policy set.",
            ),
            finding(
                "mail.dmarc",
                FindingSev::Pass,
                "Strict Mail Auth",
                "SPF -all (2 lookups), DMARC p=reject, MTA-STS active.",
            ),
            finding(
                "net.rpki",
                FindingSev::Pass,
                "RPKI ROA Valid",
                "All 3 anycast prefixes cryptographically ROA-valid under AS13335.",
            ),
            finding(
                "web.homepage",
                FindingSev::Info,
                "Lean Homepage Surface",
                "28.4 KiB decoded HTML, 4 scripts, 1 third-party origin.",
            ),
        ],
        research_links: vec![
            (
                "AlienVault OTX".into(),
                "https://otx.alienvault.com/indicator/domain/cyberfracture.com".into(),
            ),
            (
                "crt.sh CT Logs".into(),
                "https://crt.sh/?q=cyberfracture.com".into(),
            ),
            (
                "Censys Search".into(),
                "https://search.censys.io/search?q=cyberfracture.com".into(),
            ),
            (
                "RIPEstat BGPlay".into(),
                "https://stat.ripe.net/AS13335".into(),
            ),
        ],
        ..Default::default()
    }
}

fn demo_atlas_bank() -> WhodisDossier {
    WhodisDossier {
        target: "atlas-bank.example".into(),
        kind: TargetKind::Domain,
        origin: EngineOrigin::Demo,
        observed_unix: 1_776_632_400,
        elapsed_ms: 688,
        summary: "Edge: Fastly · Origin: AWS EC2 · Server: nginx 1.26 · 3 Warnings / 1 Critical"
            .into(),
        registration: RegistrationInfo {
            protocol: "RDAP".into(),
            authority: "rdap.iana.org".into(),
            registrar: "MarkMonitor Inc.".into(),
            iana_id: "292".into(),
            handle: "994120_DOMAIN_EX-IANA".into(),
            created: "2008-09-02".into(),
            updated: "2026-01-11".into(),
            expires: "2027-01-24".into(),
            age_days: 6682,
            days_to_expiry: Some(36),
            dnssec_signed: false,
            statuses: vec!["client transfer prohibited".into()],
            nameservers: vec![
                "ns-142.awsdns-17.com".into(),
                "ns-901.awsdns-48.net".into(),
                "ns-1644.awsdns-13.co.uk".into(),
            ],
            country: "CH".into(),
            registrant_org: "Atlas Financial Holdings AG".into(),
            ..Default::default()
        },
        dns_records: vec![
            rec("atlas-bank.example", "A", 60, "151.101.1.195"),
            rec("atlas-bank.example", "A", 60, "151.101.65.195"),
            rec("atlas-bank.example", "NS", 172800, "ns-142.awsdns-17.com"),
            rec("atlas-bank.example", "NS", 172800, "ns-901.awsdns-48.net"),
            rec(
                "atlas-bank.example",
                "MX",
                600,
                "10 mxa-001.gslb.pphosted.com",
            ),
            rec(
                "atlas-bank.example",
                "TXT",
                300,
                "v=spf1 include:_spf.pphosted.com ~all",
            ),
            rec(
                "_dmarc.atlas-bank.example",
                "TXT",
                300,
                "v=DMARC1; p=quarantine; pct=50",
            ),
            rec(
                "atlas-bank.example",
                "CAA",
                3600,
                "0 issue \"digicert.com\"",
            ),
        ],
        delegation: vec![
            hop(".", "b.root-servers.net", "NOERROR", 11.1, "secure"),
            hop("example", "a.iana-servers.net", "NOERROR", 18.6, "insecure"),
            hop(
                "atlas-bank.example",
                "ns-142.awsdns-17.com",
                "NOERROR",
                24.3,
                "insecure",
            ),
        ],
        networks: vec![
            net(
                "151.101.1.195",
                "AS54113",
                "151.101.0.0/16",
                "Fastly, Inc.",
                "Fastly",
                "Fastly CDN",
                "EU-CENTRAL",
                "valid",
                12.8,
            ),
            net(
                "151.101.65.195",
                "AS54113",
                "151.101.64.0/18",
                "Fastly, Inc.",
                "Fastly",
                "Fastly CDN",
                "US-EAST",
                "valid",
                19.4,
            ),
        ],
        tls: TlsInfo {
            verified: true,
            version: "TLS 1.2".into(),
            cipher: "ECDHE_RSA_WITH_AES_256_GCM_SHA384".into(),
            alpn: "h2".into(),
            issuer: "DigiCert Global G2 TLS RSA SHA256".into(),
            subject: "CN=atlas-bank.example".into(),
            days_left: Some(11),
            ocsp_stapled: false,
            sct_count: 2,
            sans: vec![
                "atlas-bank.example".into(),
                "www.atlas-bank.example".into(),
                "portal.atlas-bank.example".into(),
                "api.atlas-bank.example".into(),
            ],
        },
        web: WebProfile {
            final_url: "https://atlas-bank.example/".into(),
            status: 200,
            http_version: "HTTP/2".into(),
            server: "nginx/1.26.2".into(),
            http3: false,
            hsts: true,
            hsts_preload: false,
            csp: false,
            frame_protection: true,
            no_sniff: true,
            referrer_policy: false,
            permissions_policy: false,
            decoded_bytes: 142_800,
            scripts: 18,
            stylesheets: 7,
            images: 24,
            third_party_origins: 9,
            rtt_ms: 48.5,
            title: "Atlas Bank Online Portal".into(),
        },
        mail: MailInfo {
            null_mx: false,
            mx_hosts: vec!["mxa-001.gslb.pphosted.com".into()],
            starttls: true,
            tls_verified: true,
            spf_present: true,
            spf_policy: "softfail (~all)".into(),
            spf_lookups: 7,
            dmarc_present: true,
            dmarc_policy: "quarantine".into(),
            mta_sts: false,
            tls_rpt: false,
        },
        stack: vec![
            stack(
                "edge",
                "Fastly",
                "",
                "Edge CDN",
                "HIGH",
                "x-served-by: cache-fra19122",
            ),
            stack(
                "web_server",
                "Nginx",
                "1.26.2",
                "Origin proxy",
                "HIGH",
                "server: nginx/1.26.2",
            ),
            stack(
                "dns",
                "AWS Route 53",
                "",
                "Authoritative NS",
                "HIGH",
                "ns: awsdns",
            ),
            stack(
                "mail",
                "Proofpoint",
                "",
                "Mail gateway",
                "HIGH",
                "mx: pphosted.com",
            ),
            stack(
                "framework",
                "React",
                "18.3",
                "Frontend SPA",
                "MEDIUM",
                "script bundle signature",
            ),
        ],
        findings: vec![
            finding(
                "web.tls.expiry",
                FindingSev::Error,
                "TLS Cert Expiring Soon",
                "Leaf certificate expires in 11 days; OCSP stapling disabled.",
            ),
            finding(
                "reg.expiry",
                FindingSev::Warn,
                "Domain Renewal Window",
                "Registration expires in 36 days (2027-01-24).",
            ),
            finding(
                "dns.dnssec",
                FindingSev::Warn,
                "DNSSEC Unsigned",
                "Zone lacks DS delegation signer at parent registry.",
            ),
            finding(
                "web.csp",
                FindingSev::Warn,
                "Missing CSP Header",
                "Content-Security-Policy and Referrer-Policy absent.",
            ),
            finding(
                "mail.dmarc",
                FindingSev::Info,
                "DMARC Partial Enforcement",
                "p=quarantine pct=50; SPF uses ~all (7 lookups).",
            ),
            finding(
                "net.rpki",
                FindingSev::Pass,
                "RPKI ROA Valid",
                "Fastly prefix 151.101.0.0/16 valid for AS54113.",
            ),
        ],
        ..Default::default()
    }
}

fn demo_ip_cloudflare() -> WhodisDossier {
    WhodisDossier {
        target: "104.20.23.154".into(),
        kind: TargetKind::Ip,
        origin: EngineOrigin::Demo,
        observed_unix: 1_776_632_400,
        elapsed_ms: 194,
        summary: "CLOUDFLARENET · 104.16.0.0/12 · AS13335 · RPKI Valid · ARIN RDAP".into(),
        registration: RegistrationInfo {
            protocol: "RDAP".into(),
            authority: "rdap.arin.net".into(),
            handle: "NET-104-16-0-0-1".into(),
            created: "2014-03-28".into(),
            updated: "2024-05-14".into(),
            age_days: 4649,
            statuses: vec!["active".into()],
            country: "US".into(),
            cidr: vec!["104.16.0.0/12".into()],
            asn: "AS13335".into(),
            asn_name: "CLOUDFLARENET".into(),
            registrant_org: "Cloudflare, Inc.".into(),
            ..Default::default()
        },
        networks: vec![net(
            "104.20.23.154",
            "AS13335",
            "104.16.0.0/12",
            "Cloudflare, Inc.",
            "Cloudflare",
            "Cloudflare Edge",
            "ANYCAST",
            "valid",
            7.4,
        )],
        findings: vec![
            finding(
                "reg.rdap",
                FindingSev::Pass,
                "ARIN RDAP Allocation",
                "Direct allocation 104.16.0.0/12 to Cloudflare, Inc.",
            ),
            finding(
                "net.rpki",
                FindingSev::Pass,
                "RPKI Origin Valid",
                "Prefix 104.16.0.0/12 matches ROA for AS13335.",
            ),
        ],
        ..Default::default()
    }
}

fn demo_asn_13335() -> WhodisDossier {
    WhodisDossier {
        target: "AS13335".into(),
        kind: TargetKind::Asn,
        origin: EngineOrigin::Demo,
        observed_unix: 1_776_632_400,
        elapsed_ms: 162,
        summary: "AS13335 CLOUDFLARENET · Cloudflare, Inc. · Global Anycast Edge · ARIN".into(),
        registration: RegistrationInfo {
            protocol: "RDAP".into(),
            authority: "rdap.arin.net".into(),
            handle: "AS13335".into(),
            created: "2010-07-14".into(),
            updated: "2025-11-03".into(),
            age_days: 6002,
            statuses: vec!["active".into()],
            country: "US".into(),
            cidr: vec![
                "104.16.0.0/12".into(),
                "172.64.0.0/13".into(),
                "1.1.1.0/24".into(),
            ],
            asn: "AS13335".into(),
            asn_name: "CLOUDFLARENET".into(),
            registrant_org: "Cloudflare, Inc.".into(),
            ..Default::default()
        },
        networks: vec![
            net(
                "104.16.0.0/12",
                "AS13335",
                "104.16.0.0/12",
                "Cloudflare, Inc.",
                "Cloudflare",
                "Cloudflare",
                "GLOBAL",
                "valid",
                7.1,
            ),
            net(
                "172.64.0.0/13",
                "AS13335",
                "172.64.0.0/13",
                "Cloudflare, Inc.",
                "Cloudflare",
                "Cloudflare",
                "GLOBAL",
                "valid",
                7.8,
            ),
            net(
                "1.1.1.0/24",
                "AS13335",
                "1.1.1.0/24",
                "APNIC / Cloudflare",
                "Cloudflare",
                "1.1.1.1 Resolver",
                "GLOBAL",
                "valid",
                4.2,
            ),
        ],
        findings: vec![
            finding(
                "reg.asn",
                FindingSev::Pass,
                "ARIN Autonomous System",
                "AS13335 assigned to Cloudflare, Inc. since 2010-07-14.",
            ),
            finding(
                "net.rpki",
                FindingSev::Pass,
                "ROA Coverage",
                "Major edge prefixes signed with valid RPKI ROAs.",
            ),
        ],
        ..Default::default()
    }
}

fn rec(owner: &str, rtype: &str, ttl: u32, value: &str) -> DnsRec {
    DnsRec {
        owner: owner.into(),
        rtype: rtype.into(),
        ttl,
        value: value.into(),
    }
}

fn hop(zone: &str, server: &str, rcode: &str, rtt_ms: f32, dnssec: &str) -> DelegationHop {
    DelegationHop {
        zone: zone.into(),
        server: server.into(),
        rcode: rcode.into(),
        rtt_ms,
        dnssec: dnssec.into(),
        lame: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn net(
    address: &str,
    asn: &str,
    cidr: &str,
    operator: &str,
    provider: &str,
    cloud_provider: &str,
    cloud_region: &str,
    rpki_status: &str,
    rtt_ms: f32,
) -> NetworkNode {
    NetworkNode {
        address: address.into(),
        ptr: String::new(),
        fcrdns: "verified".into(),
        asn: asn.into(),
        cidr: cidr.into(),
        operator: operator.into(),
        provider: provider.into(),
        cloud_provider: cloud_provider.into(),
        cloud_region: cloud_region.into(),
        rpki_status: rpki_status.into(),
        country: "US".into(),
        rtt_ms,
    }
}

fn stack(
    category: &str,
    name: &str,
    version: &str,
    role: &str,
    confidence: &str,
    evidence: &str,
) -> StackEntry {
    StackEntry {
        category: category.into(),
        name: name.into(),
        version: version.into(),
        role: role.into(),
        confidence: confidence.into(),
        evidence: evidence.into(),
    }
}

fn finding(id: &str, severity: FindingSev, title: &str, summary: &str) -> DiagFinding {
    DiagFinding {
        axis: axis_for_finding(id),
        id: id.into(),
        severity,
        title: title.into(),
        summary: summary.into(),
        subject: String::new(),
    }
}
