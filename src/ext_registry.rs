//! Unified extension channel registry for Wave 2–4 HOLOCORE v3 observatories.
//! Keeps `app.rs`, `ui.rs`, `tracking.rs`, and `scenes.rs` flat (`CCN <= 10`).

use crate::{
    ext_ui::{ExtClick, ExtCtrl},
    focus::FocusEntity,
    model::SnapshotLookup,
    scenes::{Kind, SceneState},
};
use ratatui::{buffer::Buffer, layout::Rect};

pub(crate) fn is_ext_kind(kind: Kind) -> bool {
    source_key(kind).is_some()
}

pub(crate) fn supports_3d_drag(kind: Kind, ctrl: ExtCtrl) -> bool {
    if !ctrl.view.is_multiple_of(3) {
        return false;
    }
    matches!(
        kind,
        Kind::PathPrism
            | Kind::LanReef
            | Kind::LogRadar
            | Kind::PatchGravity
            | Kind::TorMesh
            | Kind::CtFrontier
            | Kind::MempoolQuarry
            | Kind::OoniPressure
    )
}

pub(crate) fn source_key(kind: Kind) -> Option<&'static str> {
    source_key_w2(kind).or_else(|| source_key_w3(kind))
}

fn source_key_w2(kind: Kind) -> Option<&'static str> {
    Some(match kind {
        Kind::SocketMatrix => "sockets",
        Kind::PathPrism => "net_recon",
        Kind::PodForge => "pod_forge",
        Kind::LanReef => "lan_reef",
        Kind::TraceLab => "trace_lab",
        Kind::LogRadar => "log_radar",
        _ => return None,
    })
}

fn source_key_w3(kind: Kind) -> Option<&'static str> {
    Some(match kind {
        Kind::BgpStorm => "bgp_storm",
        Kind::PatchGravity => "patch_gravity",
        Kind::TorMesh => "tor_mesh",
        Kind::CtFrontier => "ct_frontier",
        Kind::MempoolQuarry => "mempool",
        Kind::OoniPressure => "ooni_pressure",
        Kind::ClockOrrery => "clock_orrery",
        _ => return None,
    })
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, kind: Kind, st: &SceneState) {
    match kind {
        Kind::SocketMatrix => crate::sockets_view::render(buf, r, st),
        Kind::PathPrism => crate::net_recon_view::render(buf, r, st),
        Kind::PodForge => crate::pod_forge_view::render(buf, r, st),
        Kind::LanReef => crate::lan_view::render(buf, r, st),
        Kind::TraceLab => crate::trace_lab_view::render(buf, r, st),
        Kind::LogRadar => crate::log_radar_view::render(buf, r, st),
        _ => render_w3(buf, r, kind, st),
    }
}

fn render_w3(buf: &mut Buffer, r: Rect, kind: Kind, st: &SceneState) {
    match kind {
        Kind::BgpStorm => crate::bgp_view::render(buf, r, st),
        Kind::PatchGravity => crate::kev_view::render(buf, r, st),
        Kind::TorMesh => crate::tor_view::render(buf, r, st),
        Kind::CtFrontier => crate::ct_view::render(buf, r, st),
        Kind::MempoolQuarry => crate::mempool_view::render(buf, r, st),
        Kind::OoniPressure => crate::ooni_view::render(buf, r, st),
        Kind::ClockOrrery => crate::clock_orrery_view::render(buf, r, st),
        _ => {}
    }
}

pub(crate) fn pick_click(kind: Kind, r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    match kind {
        Kind::SocketMatrix => crate::sockets_view::pick_click(r, col, row_y),
        Kind::PathPrism => crate::net_recon_view::pick_click(r, col, row_y),
        Kind::PodForge => crate::pod_forge_view::pick_click(r, col, row_y),
        Kind::LanReef => crate::lan_view::pick_click(r, col, row_y),
        Kind::TraceLab => crate::trace_lab_view::pick_click(r, col, row_y),
        Kind::LogRadar => crate::log_radar_view::pick_click(r, col, row_y),
        _ => pick_click_w3(kind, r, col, row_y),
    }
}

fn pick_click_w3(kind: Kind, r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    match kind {
        Kind::BgpStorm => crate::bgp_view::pick_click(r, col, row_y),
        Kind::PatchGravity => crate::kev_view::pick_click(r, col, row_y),
        Kind::TorMesh => crate::tor_view::pick_click(r, col, row_y),
        Kind::CtFrontier => crate::ct_view::pick_click(r, col, row_y),
        Kind::MempoolQuarry => crate::mempool_view::pick_click(r, col, row_y),
        Kind::OoniPressure => crate::ooni_view::pick_click(r, col, row_y),
        Kind::ClockOrrery => crate::clock_orrery_view::pick_click(r, col, row_y),
        _ => None,
    }
}

pub(crate) fn item_count(kind: Kind, snaps: &dyn SnapshotLookup) -> usize {
    match kind {
        Kind::SocketMatrix => crate::sockets_view::item_count(snaps),
        Kind::PathPrism => crate::net_recon_view::item_count(snaps),
        Kind::PodForge => crate::pod_forge_view::item_count(snaps),
        Kind::LanReef => crate::lan_view::item_count(snaps),
        Kind::TraceLab => crate::trace_lab_view::item_count(snaps),
        Kind::LogRadar => crate::log_radar_view::item_count(snaps),
        _ => item_count_w3(kind, snaps),
    }
}

fn item_count_w3(kind: Kind, snaps: &dyn SnapshotLookup) -> usize {
    match kind {
        Kind::BgpStorm => crate::bgp_view::item_count(snaps),
        Kind::PatchGravity => crate::kev_view::item_count(snaps),
        Kind::TorMesh => crate::tor_view::item_count(snaps),
        Kind::CtFrontier => crate::ct_view::item_count(snaps),
        Kind::MempoolQuarry => crate::mempool_view::item_count(snaps),
        Kind::OoniPressure => crate::ooni_view::item_count(snaps),
        Kind::ClockOrrery => crate::clock_orrery_view::item_count(snaps),
        _ => 1,
    }
}

pub(crate) fn focus_entity(
    kind: Kind,
    snaps: &dyn SnapshotLookup,
    ctrl: ExtCtrl,
    tick: u64,
) -> Option<FocusEntity> {
    match kind {
        Kind::SocketMatrix => crate::sockets_view::focus_for(snaps, ctrl, tick),
        Kind::PathPrism => crate::net_recon_view::focus_for(snaps, ctrl, tick),
        Kind::LanReef => crate::lan_view::focus_for(snaps, ctrl, tick),
        Kind::TraceLab => crate::trace_lab_view::focus_for(snaps, ctrl, tick),
        Kind::BgpStorm => crate::bgp_view::focus_for(snaps, ctrl, tick),
        Kind::TorMesh => crate::tor_view::focus_for(snaps, ctrl, tick),
        Kind::CtFrontier => crate::ct_view::focus_for(snaps, ctrl, tick),
        _ => None,
    }
}

pub(crate) fn source_guide(kind: Kind) -> Option<(&'static str, &'static str)> {
    source_guide_w2(kind).or_else(|| source_guide_w3(kind))
}

fn source_guide_w2(kind: Kind) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        Kind::SocketMatrix => (
            "local://proc/net/{tcp,tcp6,udp,udp6} + /proc/<pid>/fd",
            "Live unprivileged OS socket table joined to PID file descriptors and cross-matched against live NetAPI threat IPs.",
        ),
        Kind::PathPrism => (
            "udp://1.1.1.1:53 | udp://9.9.9.9:53 | tcp://:443",
            "Pure-Rust RFC 1035 split-horizon DNS comparator, 3D path-jitter optical tunnel, and TLS/RDAP handshake dossier.",
        ),
        Kind::PodForge => (
            "unix:///var/run/docker.sock | $XDG_RUNTIME_DIR/podman/podman.sock | /proc/pressure/*",
            "Pure-Rust container runtime honeycomb with Linux kernel cgroup v2 CPU/Memory/IO Pressure Stall Information.",
        ),
        Kind::LanReef => (
            "local://proc/net/arp + embedded IEEE OUI registry",
            "Passive L2/ARP subnet census with zero active scanning, IEEE OUI vendor decoding, and new-MAC sonar alerts.",
        ),
        Kind::TraceLab => (
            "local://proc/locks + overlap-safe OTLP span engine",
            "Distributed trace critical-path autopsy, interactive hydraulic latency wind tunnel, and POSIX/OFD kernel lock contention jaws.",
        ),
        Kind::LogRadar => (
            "env://CYBERCENTER_LOG_FILES",
            "Multi-stream real-time log burst spectrogram with EWMA+MAD sigma deviation radar and automatic auth-token redaction.",
        ),
        _ => return None,
    })
}

fn source_guide_w3(kind: Kind) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        Kind::BgpStorm => (
            "https://stat.ripe.net/data/bgp-updates/data.json | https://api.ioda.inetintel.cc.gatech.edu/v2/",
            "RIPEstat prefix BGP announcements & withdrawals with on-demand RPKI validation and Georgia Tech IODA v2 regional outage signals.",
        ),
        Kind::PatchGravity => (
            "https://www.cisa.gov/known-exploited-vulnerabilities-catalog | https://api.first.org/data/v1/epss",
            "CISA Known Exploited Vulnerabilities joined live against FIRST EPSS exploitation probability scores.",
        ),
        Kind::TorMesh => (
            "https://onionoo.torproject.org/details?running=true",
            "Tor Project Onionoo live relay consensus weights, Guard/Middle/Exit topology, and Nakamoto ASN centralization index.",
        ),
        Kind::CtFrontier => (
            "https://oak.ct.letsencrypt.org | https://ct.googleapis.com | https://nimbus.ct.cloudflare.com",
            "RFC 6962 Certificate Transparency Signed Tree Heads, pure-Rust DER SAN scanner, and xn-- homoglyph watch.",
        ),
        Kind::MempoolQuarry => (
            "https://mempool.space/api/v1/fees/mempool-blocks",
            "Keyless mempool.space projected block queue, sat/vB fee strata, and confirmation pressure estimates.",
        ),
        Kind::OoniPressure => (
            "https://api.ooni.io/api/v1/aggregation",
            "Open Observatory of Network Interference regional censorship measurements across web, Tor, and messaging protocols.",
        ),
        Kind::ClockOrrery => (
            "udp://time.cloudflare.com:123 | time.google.com:123 | time.nist.gov:123",
            "Hand-rolled 48-byte RFC 5905 SNTP wire probes computing clock offset, RTT delay, Allan Deviation, and 13 DNS Root status.",
        ),
        _ => return None,
    })
}
