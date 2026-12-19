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
    matches!(
        kind,
        Kind::SocketMatrix
            | Kind::PathPrism
            | Kind::PodForge
            | Kind::LanReef
            | Kind::TraceLab
            | Kind::LogRadar
    )
}

pub(crate) fn supports_3d_drag(kind: Kind, ctrl: ExtCtrl) -> bool {
    match kind {
        Kind::PathPrism | Kind::LanReef | Kind::LogRadar => ctrl.view.is_multiple_of(3),
        _ => false,
    }
}

pub(crate) fn source_key(kind: Kind) -> Option<&'static str> {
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

pub(crate) fn render(buf: &mut Buffer, r: Rect, kind: Kind, st: &SceneState) {
    match kind {
        Kind::SocketMatrix => crate::sockets_view::render(buf, r, st),
        Kind::PathPrism => crate::net_recon_view::render(buf, r, st),
        Kind::PodForge => crate::pod_forge_view::render(buf, r, st),
        Kind::LanReef => crate::lan_view::render(buf, r, st),
        Kind::TraceLab => crate::trace_lab_view::render(buf, r, st),
        Kind::LogRadar => crate::log_radar_view::render(buf, r, st),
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
        _ => None,
    }
}

pub(crate) fn source_guide(kind: Kind) -> Option<(&'static str, &'static str)> {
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
