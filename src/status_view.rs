//! Provider declarations. The carrier encodes the current state, not a probe or history.
use crate::{
    holo::{self, braille, color_rgb, fb, kitty},
    model::{DeclaredStatus, ServiceId, ServiceReading, Snapshot},
    scenes::SceneState,
    theme::{self, AMBER, BAR, BASE, CORAL, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use lanes::{band, field, safe_text, split};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{f32::consts::TAU, sync::Arc};

const OLD_AFTER: u64 = 15 * 60;
const STALE_LIMIT: u64 = 60 * 60;
const FRESH_MIN_WIDTH: u16 = 45;

// The two feed views use the same table / instrument geometry.
pub(super) mod lanes {
    use ratatui::{buffer::Buffer, layout::Rect, style::Style};
    use std::borrow::Cow;

    pub(crate) fn split(
        area: Rect,
        table_width: u16,
        table_height: u16,
        min_scope: u16,
    ) -> (Rect, Rect) {
        let x = table_width.saturating_add(1);
        if area.width >= 96 && area.width > x && area.height >= min_scope {
            return (
                Rect {
                    width: table_width,
                    ..area
                },
                Rect::new(area.x + x, area.y, area.width - x, area.height),
            );
        }
        if area.height.saturating_sub(table_height) >= min_scope && area.width >= 22 {
            return (
                Rect {
                    height: table_height,
                    ..area
                },
                Rect::new(
                    area.x,
                    area.y + table_height,
                    area.width,
                    area.height - table_height,
                ),
            );
        }
        (area, Rect::default())
    }

    pub(crate) fn band(area: Rect, index: usize, count: usize) -> Rect {
        let offset = |i: usize| (usize::from(area.height) * i / count) as u16;
        let top = offset(index);
        Rect::new(area.x, area.y + top, area.width, offset(index + 1) - top)
    }

    pub(crate) fn field(
        buf: &mut Buffer,
        line: Rect,
        offset: u16,
        width: u16,
        text: &str,
        style: Style,
    ) {
        if offset < line.width {
            crate::theme::write(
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

    pub(crate) fn safe_text(text: &str, ascii: bool) -> Cow<'_, str> {
        if ascii && !text.is_ascii() {
            text.replace(|c: char| !c.is_ascii(), "?").into()
        } else {
            text.into()
        }
    }
}

struct Lane<'a> {
    id: ServiceId,
    state: DeclaredStatus,
    label: &'static str,
    hue: Color,
    age: Option<u64>,
    note: &'static str,
    description: &'a str,
}

impl<'a> Lane<'a> {
    fn read(id: ServiceId, index: usize, snap: &'a Snapshot, scene: &SceneState) -> Self {
        let rows = snap.service_status.as_deref();
        let mut lane = Self {
            id,
            state: DeclaredStatus::Unknown,
            label: if rows.is_none() {
                "WAITING"
            } else {
                "UNAVAILABLE"
            },
            hue: MUTED,
            age: None,
            note: "",
            description: "",
        };
        let Some(entry) = rows.and_then(|r| r.iter().find(|r| r.id == id)) else {
            return lane;
        };
        let age = if scene.demo {
            42 + index as u64 * 30
        } else {
            scene.clock.saturating_sub(entry.checked)
        };
        if age > STALE_LIMIT {
            lane.label = "EXPIRED";
            lane.hue = AMBER;
            return lane;
        }
        lane.age = Some(age);
        lane.state = entry.state;
        lane.note = if entry.cached || snap.error.is_some() {
            "CACHED"
        } else if age >= OLD_AFTER {
            "OLD"
        } else {
            ""
        };
        (lane.label, lane.hue) = match entry.state {
            DeclaredStatus::Operational if !lane.note.is_empty() => ("OPERATIONAL", AMBER),
            DeclaredStatus::Operational => ("OPERATIONAL", MINT),
            DeclaredStatus::Degraded => ("DEGRADED", AMBER),
            DeclaredStatus::MajorImpact => ("MAJOR IMPACT", CORAL),
            DeclaredStatus::Maintenance => ("MAINTENANCE", TEAL),
            DeclaredStatus::Unknown => ("UNKNOWN", MUTED),
        };
        lane.description = &entry.description;
        lane
    }

    fn nominal(&self) -> bool {
        self.state == DeclaredStatus::Operational && self.note.is_empty()
    }

    fn check(&self) -> String {
        let Some(age) = self.age else {
            return String::new();
        };
        let elapsed = if age < 60 {
            "<1m".into()
        } else {
            format!("{}m", age / 60)
        };
        if self.note.is_empty() {
            elapsed
        } else {
            format!("{} {elapsed}", self.note)
        }
    }
}

pub(crate) fn render(buf: &mut Buffer, area: Rect, scene: &SceneState) {
    if area.is_empty() {
        return;
    }
    let snap = scene.snapshots.get("service-status");
    let headline = if scene.demo {
        "DEMO / PROVIDER STATUS"
    } else {
        "UPSTREAM / STATUS PAGES"
    };
    let top = row(area, 0);
    theme::fill(buf, top, BAR);
    write(buf, top, headline, bold(MINT));
    let first = if area.height >= 6 {
        write(
            buf,
            row(area, 1),
            "Provider-reported / not an uptime test",
            fg(MUTED),
        );
        2
    } else {
        1
    };
    let Some(report) = snap.filter(|s| {
        s.service_status.is_some() || (s.service_status_targets.is_some() && s.error.is_none())
    }) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("WAITING FOR STATUS PAGES");
        write(
            buf,
            row(area, first),
            &safe_text(note, scene.ascii),
            fg(MUTED),
        );
        return;
    };
    let ids = report
        .service_status_targets
        .as_deref()
        .map(Vec::as_slice)
        .unwrap_or(&ServiceId::DEFAULT);
    let lanes: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(i, &id)| Lane::read(id, i, report, scene))
        .collect();
    if lanes.is_empty() {
        return;
    }
    health(buf, top, headline.len(), &lanes);
    draw_body(buf, area, first, &lanes, scene);
}

fn draw_body(buf: &mut Buffer, area: Rect, first: u16, lanes: &[Lane], scene: &SceneState) {
    let footer = u16::from(area.height >= 11 && area.width >= 42);
    if footer > 0 {
        write(buf, row(area, area.height - 1), "X  Source pages", fg(TEAL));
    }
    let body = Rect::new(
        area.x,
        area.y + first,
        area.width,
        area.height - first - footer,
    );
    let n = lanes.len() as u16;
    let expanded = area.width >= 38 && area.height >= 4 + 2 * n;
    let rows = if expanded { 1 + 2 * n } else { n };
    let (table, scope) = split(body, (area.width / 5 * 2).clamp(46, 68), rows, n + 1);
    ledger(buf, table, lanes, expanded, scene.ascii);
    if !scope.is_empty() {
        heartbeat(buf, scope, lanes, scene);
    }
}

fn health(buf: &mut Buffer, top: Rect, title: usize, lanes: &[Lane]) {
    let good = lanes.iter().filter(|l| l.nominal()).count();
    let (label, hue) = if lanes.iter().any(|l| {
        matches!(
            l.state,
            DeclaredStatus::MajorImpact | DeclaredStatus::Degraded
        )
    }) {
        ("ALERT", CORAL)
    } else if lanes
        .iter()
        .any(|l| !l.note.is_empty() || l.state == DeclaredStatus::Unknown)
    {
        ("STALE", AMBER)
    } else if good < lanes.len() {
        ("MAINT", TEAL)
    } else {
        ("NOMINAL", MINT)
    };
    let badge = format!(" {good}/{} {label} ", lanes.len());
    if usize::from(top.width) > title + badge.len() {
        theme::right(buf, top, &badge, bold(BASE).bg(hue));
    }
}

fn ledger(buf: &mut Buffer, area: Rect, lanes: &[Lane], expanded: bool, ascii: bool) {
    let mut body = area;
    if expanded {
        let header = row(area, 0);
        theme::fill(buf, header, BAR);
        field(buf, header, 2, 10, "SERVICE", fg(MUTED));
        field(buf, header, 13, 14, "STATUS", fg(MUTED));
        field(buf, header, 28, 11, "LAST CHECK", fg(MUTED));
        if area.width >= FRESH_MIN_WIDTH {
            field(buf, header, 40, 9, "FRESH", fg(MUTED));
        }
        body.y += 1;
        body.height -= 1;
    }
    let count = lanes.len().min(body.height.into());
    for (i, lane) in lanes.iter().take(count).enumerate() {
        let block = band(body, i, count);
        let rows = 1 + u16::from(expanded);
        let y = block.height.saturating_sub(rows) / 2;
        if i % 2 == 1 {
            let strip = Rect::new(
                block.x,
                block.y + y,
                block.width,
                rows.min(block.height.saturating_sub(y)),
            );
            theme::fill(buf, strip, BAR);
        }
        service_row(buf, row(block, y), lane, ascii);
        if expanded {
            field(
                buf,
                row(block, y + 1),
                2,
                block.width,
                &safe_text(lane.description.trim(), ascii),
                fg(MUTED),
            );
        }
    }
}

fn service_row(buf: &mut Buffer, line: Rect, lane: &Lane, ascii: bool) {
    let hue = if lane.note.is_empty() {
        lane.hue
    } else {
        AMBER
    };
    write(buf, line, if ascii { "*" } else { "●" }, bold(hue));
    field(buf, line, 2, 10, lane.id.name(), bold(TEXT));
    let label = if line.width < 33 && !lane.note.is_empty() {
        lane.note
    } else {
        lane.label
    };
    field(
        buf,
        line,
        13,
        14,
        &format!(" {label:<12} "),
        bold(BASE).bg(hue),
    );
    if line.width >= 34 {
        field(
            buf,
            line,
            28,
            11,
            &lane.check(),
            fg(if lane.note.is_empty() { MUTED } else { AMBER }),
        );
    }
    if line.width >= FRESH_MIN_WIDTH {
        let width = line.width - 40;
        let remaining = STALE_LIMIT.saturating_sub(lane.age.unwrap_or(STALE_LIMIT));
        let lit = (remaining * u64::from(width)).div_ceil(STALE_LIMIT) as u16;
        let (on, off) = if ascii { ("#", "-") } else { ("▰", "▱") };
        field(buf, line, 40, width, &on.repeat(lit.into()), fg(hue));
        field(
            buf,
            line,
            40 + lit,
            width,
            &off.repeat((width - lit).into()),
            fg(EDGE),
        );
    }
}

fn heartbeat(buf: &mut Buffer, area: Rect, lanes: &[Lane], scene: &SceneState) {
    let header = row(area, 0);
    theme::fill(buf, header, BAR);
    write(buf, header, "STATUS HEARTBEAT / DECLARED STATE", bold(TEAL));
    let body = Rect::new(area.x, area.y + 1, area.width, area.height - 1);
    let labels = if area.width >= 34 { 11 } else { 0 };
    for (i, lane) in lanes.iter().enumerate() {
        let strip = band(body, i, lanes.len());
        field(
            buf,
            row(strip, strip.height / 2),
            0,
            labels,
            lane.id.name(),
            bold(lane.hue),
        );
    }
    let plot = Rect::new(body.x + labels, body.y, body.width - labels, body.height);
    let phase = (scene.tick % 180) as f32 / 180.0;
    if !scene.ascii && !scene.reduced_color && gpu(plot, lanes, phase) {
        return;
    }
    braille::with_braille(plot, buf, scene.ascii, scene.reduced_color, |grid| {
        let w = (grid.width() - 1.0) as f32;
        grid.grid_vline((w * phase) as f64, EDGE, 3);
        for (i, lane) in lanes.iter().enumerate() {
            let stripe = band(plot, i, lanes.len());
            let step = f32::from(stripe.height) * 4.0;
            let y = f32::from(stripe.y - plot.y) * 4.0 + (step - 1.0) * 0.5;
            let hue = if lane.state == DeclaredStatus::Unknown {
                EDGE
            } else {
                lane.hue
            };
            trace(lane.state, w, y, step, phase, 1, |a, b| {
                grid.line((a.0.into(), a.1.into()), (b.0.into(), b.1.into()), hue, 2);
            });
            if lane.state != DeclaredStatus::Unknown {
                let cy = y - step * 0.38 * amplitude(lane.state, 6.0 * phase);
                grid.ring(((w * phase).into(), cy.into()), 1.0, hue, 3);
            }
        }
    });
}

fn gpu(area: Rect, lanes: &[Lane], phase: f32) -> bool {
    let mut key = holo::Signature::new();
    for lane in lanes {
        key.push(lane.id as u64);
        key.push(lane.state as u64);
        key.push(u64::from(!lane.note.is_empty()));
    }
    let sig = holo::sig_hash(&[
        831,
        holo::palette_hash(theme::pal()) as u64,
        key.finish(),
        phase.to_bits().into(),
    ]);
    if kitty::render_panel_raw(area, sig, |pix| draw_scope(pix, lanes, phase)) {
        holo::register_rect(area);
        return true;
    }
    false
}

fn amplitude(state: DeclaredStatus, t: f32) -> f32 {
    match state {
        DeclaredStatus::Operational => (TAU * t).sin() * 0.24,
        DeclaredStatus::Maintenance => (TAU * t * 0.5).sin() * 0.48,
        DeclaredStatus::Degraded | DeclaredStatus::MajorImpact => {
            let x = t.rem_euclid(1.0);
            let spike = |center: f32, width: f32| (1.0 - (x - center).abs() / width).max(0.0);
            let pulse = spike(0.46, 0.055) - 0.64 * spike(0.53, 0.045) + 0.24 * spike(0.66, 0.08);
            if state == DeclaredStatus::MajorImpact {
                pulse
            } else {
                pulse * 0.72
            }
        }
        DeclaredStatus::Unknown => 0.0,
    }
}

fn trace(
    state: DeclaredStatus,
    w: f32,
    y: f32,
    height: f32,
    phase: f32,
    stride: usize,
    mut segment: impl FnMut((f32, f32), (f32, f32)),
) {
    let point = |x: f32| {
        (
            x,
            y - height * 0.38 * amplitude(state, 4.0 * x / w + 2.0 * phase),
        )
    };
    let mut prev = point(0.0);
    for x in (stride..w as usize + stride).step_by(stride) {
        let next = point((x as f32).min(w));
        if state != DeclaredStatus::Maintenance || (x / stride) % 6 < 4 {
            segment(prev, next);
        }
        prev = next;
    }
}

fn draw_scope(pix: &mut fb::PixelFb, lanes: &[Lane], phase: f32) {
    fb::draw_cockpit_backdrop(pix);
    let pal = theme::pal();
    let height = pix.h as f32 / lanes.len() as f32;
    let width = pix.w.saturating_sub(1).max(1) as f32;
    let x = width * phase;
    pix.vline_1px(x as usize, color_rgb(pal.secondary), 0.48, 1);
    for (i, lane) in lanes.iter().enumerate() {
        let y = (i as f32 + 0.5) * height;
        pix.hline_1px((height * i as f32) as usize, color_rgb(pal.edge), 0.38, 2);
        if lane.state == DeclaredStatus::Unknown {
            pix.hline_1px(y as usize, color_rgb(pal.muted), 0.42, 1);
            continue;
        }
        let rgb = holo::resolve_rgb(lane.hue);
        let alpha = if lane.note.is_empty() { 0.88 } else { 0.48 };
        pix.hline_1px(y as usize, rgb, 0.22, 4);
        trace(lane.state, width, y, height, phase, 3, |a, b| {
            pix.line_aa(a, b, rgb, 0.85, 2.4, alpha, false)
        });
        let cy = y - height * 0.38 * amplitude(lane.state, 6.0 * phase);
        let radius = (height * 0.12).clamp(3.0, 10.0);
        pix.ring_aa(x, cy, radius, rgb, 0.8, 3.2, alpha, true);
        pix.pixel_blip(x, cy, rgb, color_rgb(pal.text), 2);
    }
    pix.draw_hud_ticks(color_rgb(pal.edge));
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

#[cfg(test)]
pub(super) fn test_scene(snapshots: &dyn crate::model::SnapshotLookup) -> SceneState<'_> {
    SceneState {
        tick: 15,
        clock: 1_791_072_000,
        seed: 42,
        rotation: 0,
        mesh: crate::mesh::Mesh::Trefoil,
        camera: crate::input::OrbitCamera::default(),
        scope_mode: crate::scope::ScopeMode::Waveform,
        plasma_mode: crate::plasma::PlasmaMode::Lava,
        plasma_salt: 0,
        starfield_mode: Default::default(),
        starfield_salt: 0,
        matrix_mode: Default::default(),
        matrix_salt: 0,
        air_projection: Default::default(),
        opsec_ctrl: Default::default(),
        global_threat_ctrl: Default::default(),
        seismic_ctrl: Default::default(),
        radar_ctrl: Default::default(),
        accent: MINT,
        ascii: true,
        reduced_color: false,
        reactive: true,
        telemetry_page: crate::telemetry::Page::Overview,
        telemetry_ctrl: Default::default(),
        tracking: None,
        audio: None,
        signals: None,
        probe: None,
        observer: ("Denver", 39.74, -104.99),
        demo: false,
        snapshots,
    }
}

#[cfg(test)]
pub(super) fn assert_kitty_plot(
    mut scene: SceneState<'_>,
    draw: fn(&mut Buffer, Rect, &SceneState),
    plot: Rect,
) {
    let area = Rect::new(0, 0, 96, 12);
    let caps = kitty::GpuCaps {
        mode: kitty::GpuMode::KittyDirect,
        ..Default::default()
    };
    for (ascii, reduced) in [(false, false), (false, true), (true, false)] {
        // Keep Kitty active so the view itself must honor both fallback modes.
        holo::begin_frame(caps, false, false, false);
        scene.ascii = ascii;
        scene.reduced_color = reduced;
        let mut buf = Buffer::empty(area);
        draw(&mut buf, area, &scene);
        if ascii || reduced {
            holo::skip_rects(|rects| assert!(rects.is_empty()));
            assert!(
                (plot.y..plot.bottom())
                    .any(|y| { (plot.x..plot.right()).any(|x| buf[(x, y)].symbol() != " ") })
            );
        } else {
            holo::skip_rects(|rects| assert_eq!(rects, &[plot]));
        }
    }
    holo::begin_frame(kitty::GpuCaps::default(), false, false, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn reports() -> Snapshot {
        let readings = [
            (ServiceId::GitHub, DeclaredStatus::Operational),
            (ServiceId::Cloudflare, DeclaredStatus::Degraded),
            (ServiceId::Npm, DeclaredStatus::Maintenance),
            (ServiceId::Docker, DeclaredStatus::MajorImpact),
        ]
        .into_iter()
        .map(|(id, state)| ServiceReading {
            id,
            state,
            checked: 1_791_072_000,
            cached: false,
            description: "Report — provider".into(),
        })
        .collect();
        Snapshot {
            service_status: Some(Arc::new(readings)),
            service_status_targets: Some(Arc::new(ServiceId::ALL.to_vec())),
            ..Snapshot::default()
        }
    }

    #[test]
    fn kitty_registers_only_the_heartbeat_plot() {
        let data = BTreeMap::from([("service-status".to_owned(), reports())]);
        assert_kitty_plot(test_scene(&data), render, Rect::new(58, 3, 38, 8));
    }

    #[test]
    fn failed_first_fetch_shows_error_even_with_configured_targets() {
        let snap = Snapshot {
            service_status_targets: Some(Arc::new(vec![ServiceId::GitHub])),
            error: Some("Status pages unreachable".into()),
            ..Default::default()
        };
        let data = BTreeMap::from([("service-status".to_owned(), snap)]);
        let area = Rect::new(0, 0, 44, 18);
        let mut buf = Buffer::empty(area);
        render(&mut buf, area, &test_scene(&data));
        let text: String = buf.content.iter().map(|c| c.symbol()).collect();
        assert!(text.contains("Status pages unreachable"));
        assert!(!text.contains("WAITING"));
    }

    #[test]
    fn cached_and_old_operational_carriers_are_amber() {
        let data = BTreeMap::new();
        let mut scene = test_scene(&data);
        let mut snap = reports();
        scene.clock += OLD_AFTER;
        let read =
            |snap: &Snapshot, scene: &SceneState| Lane::read(ServiceId::GitHub, 0, snap, scene).hue;
        assert_eq!(read(&snap, &scene), AMBER);
        scene.clock -= OLD_AFTER;
        assert_eq!(read(&snap, &scene), MINT);
        snap.error = Some("Refresh failed".into());
        assert_eq!(read(&snap, &scene), AMBER);
    }

    #[test]
    fn scope_has_repeatable_luminous_carriers_and_scan() {
        let snap = reports();
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        let lanes: Vec<_> = ServiceId::ALL
            .into_iter()
            .enumerate()
            .map(|(i, id)| Lane::read(id, i, &snap, &scene))
            .collect();
        let mut pix = fb::PixelFb::default();
        pix.resize_clear(320, 160);
        draw_scope(&mut pix, &lanes, 0.25);
        let frame = pix.rgba.clone();
        let [r, g, b] = color_rgb(theme::pal().text);
        assert!(frame.as_chunks::<4>().0.contains(&[r, g, b, 255]));
        draw_scope(&mut pix, &lanes, 0.25);
        assert_eq!(frame, pix.rgba);
        draw_scope(&mut pix, &lanes, 0.5);
        assert_ne!(frame, pix.rgba);
    }

    #[test]
    fn tiny_and_ascii_only_count_selected_reports() {
        let mut snap = reports();
        snap.service_status_targets = Some(Arc::new(vec![ServiceId::Docker, ServiceId::OpenAi]));
        let data = BTreeMap::from([("service-status".to_owned(), snap)]);
        let scene = test_scene(&data);
        for (w, h) in [
            (0, 0),
            (1, 1),
            (18, 4),
            (44, 18),
            (45, 20),
            (80, 24),
            (96, 12),
            (160, 50),
        ] {
            let area = Rect::new(2, 3, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &scene);
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(text.is_ascii());
            assert!(!text.contains("GitHub"));
            if w >= 44 {
                for label in [
                    "0/2 ALERT",
                    "Docker",
                    "MAJOR IMPACT",
                    "UNAVAILABLE",
                    "STATUS HEARTBEAT / DECLARED STATE",
                ] {
                    assert!(text.contains(label), "{w}x{h} missing {label}");
                }
            }
        }
    }
}
