//! Compact provider-declared service status.
use crate::{
    model::{DeclaredStatus, ServiceId, ServiceReading, Snapshot},
    scenes::SceneState,
    theme::{AMBER, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use std::sync::Arc;

const OLD_AFTER: u64 = 15 * 60;
const STALE_LIMIT: u64 = 60 * 60;

pub(crate) fn render(buf: &mut Buffer, area: Rect, scene: &SceneState) {
    let snap = scene.snapshots.get("service-status");
    let rows = snap.and_then(|s| s.service_status.as_deref());
    let headline = if scene.demo {
        "DEMO / PROVIDER STATUS"
    } else {
        "UPSTREAM / STATUS PAGES"
    };
    write(buf, row(area, 0), headline, bold(MINT));
    if area.height < 2 {
        return;
    }
    if area.height >= 6 {
        write(
            buf,
            row(area, 1),
            "Provider-reported / not an uptime test",
            fg(MUTED),
        );
    }
    if rows.is_none() {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("WAITING FOR STATUS PAGES");
        write(
            buf,
            row(area, if area.height >= 6 { 2 } else { 1 }),
            note,
            fg(MUTED),
        );
        return;
    }
    let ids = snap
        .and_then(|s| s.service_status_targets.as_deref())
        .map(Vec::as_slice)
        .unwrap_or(&ServiceId::DEFAULT);
    let expanded = usize::from(area.height) >= 4 + ids.len() * 2 && area.width >= 42;
    let first = if expanded {
        3
    } else if area.height >= 6 {
        2
    } else {
        1
    };
    if expanded {
        let header = row(area, 2);
        field(buf, header, 0, 11, "SERVICE", fg(MUTED));
        field(buf, header, 12, 13, "STATUS", fg(MUTED));
        field(buf, header, 27, 12, "LAST CHECK", fg(MUTED));
    }
    let batch_failed = snap.is_some_and(|s| s.error.is_some());
    for (i, &id) in ids.iter().enumerate() {
        let y = first + i as u16 * if expanded { 2 } else { 1 };
        if y >= area.height {
            break;
        }
        let stripe = row(area, y);
        field(buf, stripe, 0, 11, id.name(), bold(TEXT));
        let Some(entry) = rows.and_then(|r| r.iter().find(|r| r.id == id)) else {
            field(
                buf,
                stripe,
                12,
                13,
                if snap.is_none() {
                    "WAITING"
                } else {
                    "UNAVAILABLE"
                },
                fg(MUTED),
            );
            continue;
        };
        let age = if scene.demo {
            42 + i as u64 * 30
        } else {
            scene.clock.saturating_sub(entry.checked)
        };
        if age > STALE_LIMIT {
            field(buf, stripe, 12, 13, "EXPIRED", bold(AMBER));
            continue;
        }
        let cached = entry.cached || batch_failed;
        let old = age >= OLD_AFTER;
        let (value, hue) = match entry.state {
            DeclaredStatus::Operational => ("OPERATIONAL", MINT),
            DeclaredStatus::Degraded => ("DEGRADED", AMBER),
            DeclaredStatus::MajorImpact => ("MAJOR IMPACT", AMBER),
            DeclaredStatus::Maintenance => ("MAINTENANCE", TEAL),
            DeclaredStatus::Unknown => ("UNKNOWN", MUTED),
        };
        let note = if cached {
            "CACHED"
        } else if old {
            "OLD"
        } else {
            ""
        };
        let value = if area.width < 33 && !note.is_empty() {
            note
        } else {
            value
        };
        field(
            buf,
            stripe,
            12,
            13,
            value,
            bold(if old || cached { AMBER } else { hue }),
        );
        if area.width >= 33 {
            let min = age / 60;
            let age_text = if min == 0 {
                "<1m".into()
            } else {
                format!("{min}m")
            };
            let detail = if note.is_empty() {
                age_text
            } else {
                format!("{note} {age_text}")
            };
            field(
                buf,
                stripe,
                27,
                13,
                &detail,
                fg(if old || cached { AMBER } else { MUTED }),
            );
        }
        if expanded && !entry.description.is_empty() {
            field(
                buf,
                row(area, y + 1),
                2,
                area.width.saturating_sub(2),
                &entry.description,
                fg(MUTED),
            );
        }
    }
    if area.height >= 11 && area.width >= 42 {
        write(buf, row(area, area.height - 1), "X  Source pages", fg(TEAL));
    }
}

fn field(buf: &mut Buffer, line: Rect, offset: u16, width: u16, text: &str, style: Style) {
    if offset < line.width {
        write(
            buf,
            Rect::new(
                line.x + offset,
                line.y,
                width.min(line.width - offset),
                line.height,
            ),
            text,
            style,
        );
    }
}

pub(crate) fn demo(snap: &mut Snapshot, widget: &crate::config::Widget) {
    let ids = crate::config::status_targets(&widget.status_services);
    snap.lines
        .push(format!("{} simulated provider reports", ids.len()));
    snap.service_status = Some(Arc::new(
        ids.iter()
            .copied()
            .map(|id| {
                let (state, description) = match id {
                    ServiceId::Cloudflare => {
                        (DeclaredStatus::Degraded, "Simulated partial degradation")
                    }
                    ServiceId::Npm => (
                        DeclaredStatus::Maintenance,
                        "Simulated scheduled maintenance",
                    ),
                    _ => (DeclaredStatus::Operational, "All systems operational"),
                };
                ServiceReading {
                    id,
                    state,
                    description: description.into(),
                    checked: 0,
                    cached: false,
                }
            })
            .collect(),
    ));
    snap.service_status_targets = Some(Arc::new(ids));
}
