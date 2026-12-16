//! Provider declarations. Spokes terminate at the collector, never at another service.
use crate::{
    holo::{
        self, braille, color_rgb,
        fb::{self, PixelFb},
        pip, stage25d as stage,
    },
    model::{DeclaredStatus as Status, ServiceId, ServiceReading, Snapshot},
    scenes::SceneState,
    theme::{self, AMBER, BAR, BASE, CORAL, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use lanes::{Point, Rgb, field, meter, rows, safe_text};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Color,
    widgets::{Paragraph, Widget, Wrap},
};
use std::{
    f32::consts::{FRAC_PI_2, TAU},
    sync::Arc,
};

const OLD_AFTER: u64 = 15 * 60;
const STALE_LIMIT: u64 = 60 * 60;

// Shared feed chrome and Kitty admission. All text inside registered areas uses palette ink.
pub(super) mod lanes {
    use crate::{
        holo::{self, cache, fb::PixelFb, kitty, pip},
        scenes::SceneState,
        theme::{self, EDGE, fg},
    };
    use ratatui::{
        buffer::Buffer,
        layout::Rect,
        style::{Color, Style},
    };
    use std::borrow::Cow;
    pub type Point = (f32, f32);
    pub type Rgb = [u8; 3];

    pub fn rows(area: Rect, y: u16, height: u16) -> Rect {
        Rect::new(
            area.x,
            area.y.saturating_add(y),
            area.width,
            height.min(area.height.saturating_sub(y)),
        )
    }

    pub fn columns(area: Rect, width: u16) -> (Rect, Rect) {
        (
            Rect { width, ..area },
            Rect::new(
                area.x + width + 1,
                area.y,
                area.width - width - 1,
                area.height,
            ),
        )
    }

    pub fn panel(
        area: Rect,
        scene: &SceneState,
        sig: u64,
        draw: impl FnOnce(&mut PixelFb),
    ) -> bool {
        if scene.ascii || scene.reduced_color || area.width < 4 || area.height < 3 {
            return false;
        }
        if !kitty::render_panel_raw(area, sig, draw) {
            return false;
        }
        holo::register_rect(area);
        true
    }

    pub fn backdrop(pix: &mut PixelFb, tag: u16, draw: impl FnOnce(&mut PixelFb)) {
        let key = cache::BackdropKey {
            tag,
            w: pix.w as u16,
            h: pix.h as u16,
            pal_hash: holo::palette_hash(theme::pal()),
            params: 0,
        };
        cache::get_or_render(pix, key, false, draw);
    }

    pub fn overlay(buf: &mut Buffer, area: Rect, text: &str, hue: Color, gpu: bool) {
        if gpu {
            pip::put_pal_text(buf, area, text, theme::pal().remap_color(hue), true, false);
        } else {
            theme::write(buf, area, text, theme::bold(hue));
        }
    }

    pub fn meter(buf: &mut Buffer, line: Rect, fraction: f32, hue: Color, ascii: bool) {
        if line.is_empty() {
            return;
        }
        let lit = (fraction.clamp(0., 1.) * f32::from(line.width)).ceil() as u16;
        let (on, off) = if ascii { ('#', '-') } else { ('⣿', '⣀') };
        for x in 0..line.width {
            let (glyph, ink) = if x < lit { (on, hue) } else { (off, EDGE) };
            buf[(line.x + x, line.y)].set_char(glyph).set_style(fg(ink));
        }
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
    state: Status,
    label: &'static str,
    hue: Color,
    age: Option<u64>,
    cached: bool,
    description: &'a str,
}

impl<'a> Lane<'a> {
    fn read(id: ServiceId, index: usize, snap: &'a Snapshot, scene: &SceneState) -> Self {
        let mut lane = Self {
            id,
            state: Status::Unknown,
            label: if snap.service_status.is_none() {
                "WAITING"
            } else {
                "UNAVAILABLE"
            },
            hue: MUTED,
            age: None,
            cached: false,
            description: "",
        };
        let Some(entry) = snap
            .service_status
            .as_ref()
            .and_then(|v| v.iter().find(|r| r.id == id))
        else {
            return lane;
        };
        let age = if scene.demo {
            [42, 195, 480, 1030, 120][index]
        } else {
            scene.clock.saturating_sub(entry.checked)
        };
        lane.age = Some(age);
        lane.cached = entry.cached || snap.error.is_some();
        if age > STALE_LIMIT {
            lane.label = "EXPIRED";
            lane.hue = AMBER;
            return lane;
        }
        lane.state = entry.state;
        lane.description = entry.description.trim();
        (lane.label, lane.hue) = declaration(entry.state, lane.cached, age);
        lane
    }

    fn check(&self, demo: bool) -> String {
        let Some(age) = self.age else {
            return "--".into();
        };
        let note = if demo {
            "DEMO"
        } else if self.cached {
            "CACHED"
        } else if age >= OLD_AFTER {
            "OLD"
        } else {
            "LIVE"
        };
        if age < 60 {
            format!("{note} <1m")
        } else {
            format!("{note} {}m", age / 60)
        }
    }

    fn remaining(&self) -> f32 {
        STALE_LIMIT.saturating_sub(self.age.unwrap_or(STALE_LIMIT)) as f32 / STALE_LIMIT as f32
    }

    fn tag(&self) -> &'static str {
        match self.id {
            ServiceId::GitHub => "GH",
            ServiceId::Cloudflare => "CF",
            ServiceId::Npm => "NPM",
            ServiceId::Docker => "DCK",
            ServiceId::OpenAi => "OAI",
        }
    }

    fn priority(&self) -> u8 {
        match self.state {
            Status::MajorImpact => 7,
            Status::Degraded => 6,
            Status::Maintenance => 5,
            Status::Unknown if self.label == "EXPIRED" => 4,
            Status::Unknown => 3,
            Status::Operational if self.cached => 2,
            Status::Operational => u8::from(self.age >= Some(OLD_AFTER)),
        }
    }
}

fn declaration(state: Status, cached: bool, age: u64) -> (&'static str, Color) {
    match state {
        Status::Operational if cached => ("LAST OK", AMBER),
        Status::Operational if age >= OLD_AFTER => ("OPERATIONAL", AMBER),
        Status::Operational => ("OPERATIONAL", MINT),
        Status::Maintenance => ("MAINTENANCE", TEAL),
        Status::MajorImpact => ("MAJOR IMPACT", CORAL),
        Status::Degraded => ("DEGRADED", AMBER),
        Status::Unknown => ("UNAVAILABLE", MUTED),
    }
}

const STATES: [(Status, &str, Color); 5] = [
    (Status::Operational, "OK", MINT),
    (Status::Degraded, "DEG", AMBER),
    (Status::MajorImpact, "MAJ", CORAL),
    (Status::Maintenance, "MNT", TEAL),
    (Status::Unknown, "UNK", MUTED),
];

pub(crate) fn render(buf: &mut Buffer, area: Rect, scene: &SceneState) {
    if area.is_empty() {
        return;
    }
    let top = row(area, 0);
    theme::fill(buf, top, BAR);
    let title = if scene.demo {
        "DEMO / PROVIDER STATUS"
    } else {
        "UPSTREAM / STATUS PAGES"
    };
    write(buf, top, title, bold(MINT));
    let snap = scene.snapshots.get("service-status");
    let Some(report) = snap.filter(|s| {
        s.service_status.is_some() || (s.service_status_targets.is_some() && s.error.is_none())
    }) else {
        let note = snap
            .and_then(|s| s.error.as_deref())
            .unwrap_or("WAITING FOR STATUS PAGES");
        write(buf, row(area, 1), &safe_text(note, scene.ascii), fg(MUTED));
        return;
    };
    let ids = report
        .service_status_targets
        .as_deref()
        .map(Vec::as_slice)
        .unwrap_or(&ServiceId::DEFAULT);
    let lanes: Vec<_> = ids
        .iter()
        .take(ServiceId::ALL.len())
        .enumerate()
        .map(|(i, &id)| Lane::read(id, i, report, scene))
        .collect();
    let Some(focus) = lanes.iter().max_by_key(|l| l.priority()) else {
        return;
    };
    summary(buf, top, title.len(), &lanes, focus);
    if area.width < 40 || area.height < 12 {
        for (i, lane) in lanes.iter().enumerate() {
            compact(buf, row(area, i as u16 + 1), lane, scene.demo);
        }
        return;
    }
    deck(buf, area, &lanes, focus, scene);
}

fn summary(buf: &mut Buffer, top: Rect, title: usize, lanes: &[Lane], focus: &Lane) {
    let good = lanes.iter().filter(|l| l.priority() == 0).count();
    let label = match focus.state {
        Status::MajorImpact | Status::Degraded => "DEGRADED",
        Status::Maintenance => "MAINT",
        Status::Unknown if focus.label == "UNAVAILABLE" => "UNAVAIL",
        Status::Unknown => focus.label,
        Status::Operational if focus.cached => "CACHED",
        Status::Operational if focus.age >= Some(OLD_AFTER) => "OLD",
        Status::Operational => "OK",
    };
    let badge = format!(" {good}/{} {label} ", lanes.len());
    if top.width as usize > title + badge.len() {
        theme::right(buf, top, &badge, bold(BASE).bg(focus.hue));
    }
}

fn deck(buf: &mut Buffer, area: Rect, lanes: &[Lane], focus: &Lane, scene: &SceneState) {
    let wide = area.width >= 96 && area.height >= 24;
    let body = rows(area, 1, area.height - 2);
    let (plot, hud) = lanes::columns(body, area.width * if wide { 54 } else { 44 } / 100);
    mesh(buf, plot, lanes, scene);
    let n = lanes.len() as u16;
    let banner = if body.height >= 2 * n + 2 { 2 } else { 0 };
    let reserve = if wide {
        7.min(hud.height.saturating_sub(banner + 3 * n))
    } else {
        0
    };
    let card = ((hud.height - banner - reserve) / n).min(if wide { 6 } else { 4 });
    if banner > 0 {
        incident(buf, rows(hud, 0, banner), focus, scene.ascii)
    }
    for (i, lane) in lanes.iter().enumerate() {
        dossier(buf, rows(hud, banner + i as u16 * card, card), lane, scene);
    }
    let y = banner + n * card;
    breakdown(buf, rows(hud, y, hud.height - y), lanes, scene);
    let foot = row(area, area.height - 1);
    write(buf, foot, "X Source pages", bold(TEAL));
    if foot.width >= 56 {
        theme::right(
            buf,
            foot,
            "Provider reports / not an uptime test",
            fg(MUTED),
        )
    }
}

fn incident_text<'a>(focus: &Lane<'a>) -> (String, &'a str) {
    if focus.priority() == 0 {
        (
            "MESH / NOMINAL".to_owned(),
            "All selected providers report normal service",
        )
    } else if focus.state == Status::Operational {
        let note = if focus.cached {
            "Cached report"
        } else {
            "Report at least 15m old"
        };
        (format!("CHECK AGE / {}", focus.id.name()), note)
    } else {
        (
            format!("IMPACT / {} / {}", focus.id.name(), focus.label),
            if focus.description.is_empty() {
                focus.id.homepage()
            } else {
                focus.description
            },
        )
    }
}

fn incident(buf: &mut Buffer, area: Rect, focus: &Lane, ascii: bool) {
    let (title, note) = incident_text(focus);
    theme::fill(buf, area, BAR);
    for (y, text) in [title.as_str(), note].into_iter().enumerate() {
        let line = row(area, y as u16);
        let (left, right) = if ascii {
            ("|", "|")
        } else if y == 0 {
            ("┌", "┐")
        } else {
            ("└", "┘")
        };
        write(buf, line, left, bold(focus.hue));
        theme::right(buf, line, right, bold(focus.hue));
        field(
            buf,
            line,
            2,
            line.width - 4,
            &safe_text(text, ascii),
            if y == 0 { bold(focus.hue) } else { fg(TEXT) },
        );
    }
}

fn compact(buf: &mut Buffer, line: Rect, lane: &Lane, demo: bool) {
    let label = if line.width < 23 && lane.state == Status::MajorImpact {
        "MAJOR"
    } else {
        lane.label
    };
    write(buf, line, lane.id.name(), bold(TEXT));
    field(buf, line, 11, 13, label, bold(BASE).bg(lane.hue));
    if line.width >= 37 {
        theme::right(buf, line, &lane.check(demo), fg(lane.hue))
    }
}

fn dossier(buf: &mut Buffer, area: Rect, lane: &Lane, scene: &SceneState) {
    let head = row(area, 0);
    theme::fill(buf, head, BAR);
    compact(buf, head, lane, scene.demo);
    let check = lane.check(scene.demo);
    let bar = row(area, area.height - 1);
    let offset = if area.width >= 37 {
        10
    } else {
        (check.len() as u16 + 1).min(area.width)
    };
    let caption = if area.width >= 37 { "60m TTL" } else { &check };
    write(buf, bar, caption, fg(lane.hue));
    meter(
        buf,
        Rect::new(bar.x + offset, bar.y, bar.width - offset, 1),
        lane.remaining(),
        lane.hue,
        scene.ascii,
    );
    if area.height >= 3 {
        let note = safe_text(lane.description, scene.ascii);
        Paragraph::new(note.as_ref())
            .style(fg(TEXT))
            .wrap(Wrap { trim: true })
            .render(rows(area, 1, (area.height - 2).min(2)), buf);
    }
    if area.height >= 5 {
        write(buf, row(area, 3), lane.id.homepage(), fg(MUTED));
    }
    if area.height >= 6 {
        let freshness = match lane.age {
            None => "NO CHECK",
            Some(age) if age > STALE_LIMIT => "EXPIRED",
            Some(age) if age >= OLD_AFTER => "OLD",
            _ => "FRESH",
        };
        write(buf, row(area, 4), "CHECK AGE / 60 MINUTE WINDOW", fg(TEAL));
        theme::right(buf, row(area, 4), freshness, bold(lane.hue));
    }
}

fn breakdown(buf: &mut Buffer, area: Rect, lanes: &[Lane], scene: &SceneState) {
    if area.height < 2 {
        return;
    }
    let counts = STATES.map(|(s, _, _)| lanes.iter().filter(|l| l.state == s).count());
    let title = row(area, 0);
    theme::fill(buf, title, BAR);
    write(buf, title, "MESH HEALTH", bold(TEAL));
    let mut y = 1;
    if area.height >= 7 {
        for ((_, label, hue), count) in STATES.into_iter().zip(counts) {
            let line = row(area, y);
            write(buf, line, &format!("{label:<4}{count}"), bold(hue));
            meter(
                buf,
                Rect::new(line.x + 7, line.y, line.width - 7, 1),
                count as f32 / lanes.len() as f32,
                hue,
                scene.ascii,
            );
            y += 1;
        }
    } else {
        let [ok, deg, maj, mnt, unk] = counts;
        write(
            buf,
            row(area, 1),
            &format!("OK{ok} DEG{deg} MAJ{maj} MNT{mnt} UNK{unk}"),
            fg(TEXT),
        );
        y += 1;
    }
    if area.height > y + 1 {
        freshness(buf, rows(area, y, area.height - y - 1), lanes, scene)
    }
    if area.height > y {
        let policy = if area.width >= 40 {
            "FRESH <15m | OLD 15-60m | EXPIRED >60m"
        } else {
            "15m OLD / 60m LIMIT"
        };
        write(buf, row(area, area.height - 1), policy, fg(MUTED));
    }
}

fn freshness(buf: &mut Buffer, area: Rect, lanes: &[Lane], scene: &SceneState) {
    write(buf, row(area, 0), "FRESHNESS / REMAINING", bold(TEAL));
    if area.height < 2 {
        return;
    }
    let width = area.width / lanes.len() as u16;
    for (i, lane) in lanes.iter().enumerate() {
        let x = width * i as u16;
        field(
            buf,
            row(area, area.height - 1),
            x,
            width,
            lane.tag(),
            bold(lane.hue),
        );
        let lit = (lane.remaining() * f32::from(area.height - 2)).round() as u16;
        for level in 0..area.height - 2 {
            let bar = Rect::new(area.x + x, area.bottom() - 2 - level, width - 1, 1);
            meter(buf, bar, f32::from(level < lit), lane.hue, scene.ascii);
        }
    }
}

// Centers are normalized so overlays stay on their nodes even when Kitty caps the framebuffer.
fn anchor(i: usize, n: usize, wide: bool) -> Point {
    let a = -FRAC_PI_2 + TAU * i as f32 / n as f32;
    let ry = if wide { 0.325 } else { 0.28 };
    (0.5 + 0.34 * a.cos(), 0.48 + ry * a.sin())
}

fn mesh_signature(lanes: &[Lane], wide: bool, phase: f32) -> u64 {
    let mut key = holo::Signature::new();
    for lane in lanes {
        key.push(lane.id as u64);
        key.push(lane.state as u64);
        key.push(lane.cached.into());
        let [r, g, b] = holo::resolve_rgb(lane.hue);
        key.push(u32::from_be_bytes([0, r, g, b]).into());
        key.push(lane.remaining().to_bits().into());
    }
    holo::sig_hash(&[
        831,
        holo::palette_hash(theme::pal()) as u64,
        key.finish(),
        phase.to_bits().into(),
        wide as u64,
    ])
}

fn mesh(buf: &mut Buffer, area: Rect, lanes: &[Lane], scene: &SceneState) {
    let wide = area.width >= 50 && area.height >= 22;
    let phase = if lanes.iter().any(|l| l.state != Status::Unknown) {
        stage::anim_phase(scene.tick, 180)
    } else {
        0.
    };
    let sig = mesh_signature(lanes, wide, phase);
    let gpu = lanes::panel(area, scene, sig, |pix| draw_mesh(pix, lanes, wide, phase));
    if !gpu {
        braille::with_braille(area, buf, scene.ascii, scene.reduced_color, |grid| {
            wire_mesh(grid, lanes, wide, phase)
        });
    }
    for (i, lane) in lanes.iter().enumerate() {
        let (x, y) = anchor(i, lanes.len(), wide);
        let mark = match lane.state {
            Status::Operational => "+",
            Status::Maintenance => "=",
            Status::Degraded => "!",
            Status::MajorImpact => "!!",
            Status::Unknown => "?",
        };
        let len = lane.tag().len() as u16 + mark.len() as u16;
        let left = ((x * f32::from(area.width)) as u16)
            .saturating_sub(len / 2)
            .min(area.width - len);
        let below =
            ((y + if wide { 0.138 } else { 0.115 }) * f32::from(area.height)).round() as u16;
        let line = Rect::new(area.x + left, area.y + below.min(area.height - 1), len, 1);
        lanes::overlay(buf, line, &format!("{}{mark}", lane.tag()), lane.hue, gpu);
    }
    if wide {
        let inset = Rect {
            x: area.x + 2,
            width: area.width.saturating_sub(2),
            ..area
        };
        lanes::overlay(buf, row(inset, 1), "SERVICE MESH", TEAL, gpu);
        lanes::overlay(buf, row(inset, area.height - 2), "COLLAR / 60m", MUTED, gpu);
    }
}

fn wire_mesh(grid: &mut braille::BrailleGrid, lanes: &[Lane], wide: bool, phase: f32) {
    let (w, h) = (grid.width(), grid.height());
    let hub = (0.5 * w, 0.48 * h);
    let r = w.min(h) * 0.105;
    for k in 1..=3 {
        grid.ring(hub, r * k as f64, EDGE, 1)
    }
    for (i, lane) in lanes.iter().enumerate() {
        let (x, y) = anchor(i, lanes.len(), wide);
        let node = (f64::from(x) * w, f64::from(y) * h);
        let active = lane.state != Status::Unknown;
        let (dx, dy) = (node.0 - hub.0, node.1 - hub.1);
        let t = 1. - r / dx.hypot(dy);
        grid.line(hub, (hub.0 + dx * t, hub.1 + dy * t), lane.hue, 1);
        let corners = stage::hex_vertices((node.0 as f32, node.1 as f32), r as f32, 0.)
            .map(|(x, y)| (x.into(), y.into()));
        for k in 0..6 {
            let (a, b) = (corners[k], corners[(k + 1) % 6]);
            let end = if active {
                b
            } else {
                ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
            };
            grid.line(a, end, lane.hue, 2);
        }
        if active {
            let t = f64::from(phase) * t;
            grid.ring((hub.0 + dx * t, hub.1 + dy * t), 1., lane.hue, 3);
            grid.ring(node, r * 0.45, lane.hue, 3);
        }
    }
}

fn mesh_floor(pix: &mut PixelFb) {
    fb::draw_cockpit_backdrop(pix);
    let pal = theme::pal();
    let (w, h) = (pix.w as f32, pix.h as f32);
    let c = (w * 0.5, h * 0.48);
    let step = (w.min(h) / 19.).max(9.);
    let ink = color_rgb(pal.secondary);
    for col in 0..=(w / (1.5 * step)) as usize + 1 {
        for row in 0..=(h / (1.732 * step)) as usize + 1 {
            let p = (
                col as f32 * step * 1.5,
                (row as f32 - 0.5 * (col % 2) as f32) * step * 1.732,
            );
            let fade = 1. - ((p.0 - c.0) / w).hypot((p.1 - c.1) / h) * 1.5;
            stage::draw_hex_ring(
                pix,
                p,
                step * 0.97,
                0.,
                ink,
                0.4,
                0.,
                0.18 * fade.max(0.),
                false,
            );
        }
    }
    for k in 1..=4 {
        pix.ring_aa(
            c.0,
            c.1,
            w.min(h) * 0.11 * k as f32,
            ink,
            0.6,
            1.,
            0.24,
            false,
        );
    }
    stage::draw_chamber_frame(pix, color_rgb(pal.edge), ink);
    for x in [0.06 * w, 0.94 * w] {
        for y in [0.06 * h, 0.94 * h] {
            pix.draw_target_reticle(x, y, color_rgb(pal.edge), ink, 5., false);
        }
    }
}

fn draw_mesh(pix: &mut PixelFb, lanes: &[Lane], wide: bool, phase: f32) {
    lanes::backdrop(pix, 841, mesh_floor);
    let (w, h) = (pix.w as f32, pix.h as f32);
    let hub = (w * 0.5, h * 0.48);
    let r = (w.min(h) * if wide { 0.112 } else { 0.105 }).min(96.);
    let mut hub_phase = 0.;
    for (i, lane) in lanes.iter().enumerate() {
        let (x, y) = anchor(i, lanes.len(), wide);
        let node = (x * w, y * h);
        let ink = holo::resolve_rgb(lane.hue);
        let active = lane.state != Status::Unknown;
        if active {
            hub_phase = phase;
        }
        bus(pix, hub, node, r, ink, active.then_some(phase));
        reactor(pix, node, r, lane, ink, phase);
    }
    telemetry_hub(pix, hub, r, hub_phase);
}

fn bus(pix: &mut PixelFb, c: Point, node: Point, r: f32, ink: Rgb, phase: Option<f32>) {
    let a = (node.1 - c.1).atan2(node.0 - c.0);
    let (s, t) = a.sin_cos();
    let rail = if phase.is_some() {
        stage::scale_rgb(ink, 0.7)
    } else {
        stage::scale_rgb(ink, 0.34)
    };
    for side in [-1., 1.] {
        let shift = side * (r * 0.07).max(1.6);
        let start = (c.0 + t * r - s * shift, c.1 + s * r + t * shift);
        let end = (
            node.0 - t * r * 1.13 - s * shift,
            node.1 - s * r * 1.13 + t * shift,
        );
        let chamfer;
        let path: &[Point] = if (end.0 - start.0).abs() < 14. {
            &[start, end]
        } else {
            chamfer = pip::chamfer_path(start, end, 0.);
            &chamfer.0[..chamfer.1]
        };
        stage::draw_conduit_pulse(
            pix,
            path,
            rail,
            color_rgb(theme::pal().text),
            phase.unwrap_or_default() + side * 0.18,
            usize::from(phase.is_some()),
            0.8,
        );
    }
}

fn segments(pix: &mut PixelFb, c: Point, r: f32, rot: f32, ink: Rgb, n: usize) {
    let step = TAU / n as f32;
    for k in 0..n {
        let a = rot + k as f32 * step;
        stage::draw_arc_band(pix, c, r * 0.86, r, a, a + step * 0.78, ink, 0.96);
    }
}

fn telemetry_hub(pix: &mut PixelFb, c: Point, r: f32, phase: f32) {
    let pal = theme::pal();
    let (main, aux) = (color_rgb(pal.primary), color_rgb(pal.secondary));
    stage::fill_hex_glass(pix, c, r, 0., aux, 0.34);
    stage::draw_hex_ring(pix, c, r, 0., aux, 1., 3., 0.9, true);
    segments(pix, c, r * 0.8, TAU * phase, main, 6);
    segments(pix, c, r * 0.57, -TAU * phase, aux, 4);
    pix.dot_glow(c.0, c.1, main, r * 0.13, r * 0.58, 0.92, true);
    pix.pixel_blip(c.0, c.1, main, color_rgb(pal.text), 3);
}

fn reactor(pix: &mut PixelFb, c: Point, r: f32, lane: &Lane, ink: Rgb, phase: f32) {
    pix.ring_aa(
        c.0,
        c.1,
        r * 1.09,
        color_rgb(theme::pal().edge),
        1.,
        0.,
        0.8,
        false,
    );
    stage::draw_arc_band(
        pix,
        c,
        r * 1.04,
        r * 1.14,
        -FRAC_PI_2,
        TAU * lane.remaining() - FRAC_PI_2,
        ink,
        0.93,
    );
    if lane.state == Status::Unknown {
        dashed_hex(pix, c, r, ink);
        return;
    }
    stage::fill_hex_glass(pix, c, r, 0., ink, 0.2);
    for size in [1., 0.82] {
        stage::draw_hex_ring(pix, c, size * r, 0., ink, 0.8, 2.8, size * 0.88, true);
    }
    core_shape(pix, c, r * 0.63, lane.state, ink, phase);
}

fn dashed_hex(pix: &mut PixelFb, c: Point, r: f32, ink: Rgb) {
    let v = stage::hex_vertices(c, r, 0.);
    for i in 0..6 {
        let (a, b) = (v[i], v[(i + 1) % 6]);
        let at = |t: f32| (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
        for start in [0., 0.35, 0.7] {
            pix.line_aa(at(start), at(start + 0.2), ink, 0.9, 0., 0.65, false);
        }
    }
}

fn core_shape(pix: &mut PixelFb, c: Point, r: f32, state: Status, ink: Rgb, phase: f32) {
    let (x, y) = c;
    match state {
        Status::Operational => {
            stage::draw_hex_ring(pix, c, r * 0.78, TAU * phase, ink, 1., 3., 0.96, true);
            pix.dot_glow(x, y, ink, r * 0.15, r * 0.65, 0.92, true);
        }
        Status::Maintenance => {
            segments(pix, c, r, TAU * phase, ink, 3);
            segments(pix, c, r * 0.65, -TAU * phase, ink, 3);
        }
        Status::Degraded => {
            let pulse = 0.65 + 0.2 * (phase * TAU * 3.).sin();
            pix.ring_aa(x, y, r, ink, 0.9, 3., pulse, true);
            for side in [-1., 1.] {
                let tip = (x + side * r * pulse, y);
                let a = (x + side * r * 0.14, y - r * 0.7);
                let b = (a.0, y + r * 0.7);
                stage::fill_scan_tri(pix, a, tip, b, ink, 170);
                for p in [a, b] {
                    pix.line_aa(p, tip, ink, 1., 2., 0.95, true)
                }
            }
        }
        Status::MajorImpact => {
            for t in [phase, (phase + 0.5).fract()] {
                pix.ring_aa(
                    x,
                    y,
                    r * (0.24 + 0.85 * t),
                    ink,
                    1.2,
                    3.5,
                    1. - 0.75 * t,
                    true,
                );
            }
            pix.draw_target_reticle(x, y, ink, color_rgb(theme::pal().text), r * 0.52, true);
        }
        Status::Unknown => dashed_hex(pix, c, r, ink),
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
                        (Status::Degraded, "Intermittent errors on the edge network")
                    }
                    ServiceId::Npm => (Status::Maintenance, "Scheduled registry maintenance"),
                    _ => (Status::Operational, "All systems operational"),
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
    use crate::holo::kitty;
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
            (ServiceId::GitHub, Status::Operational),
            (ServiceId::Cloudflare, Status::Degraded),
            (ServiceId::Npm, Status::Maintenance),
            (ServiceId::Docker, Status::MajorImpact),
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
    fn kitty_registers_only_the_mesh() {
        let data = BTreeMap::from([("service-status".to_owned(), reports())]);
        assert_kitty_plot(test_scene(&data), render, Rect::new(0, 1, 42, 10));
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
    fn partial_fetch_reports_unavailable_and_expired_takes_precedence() {
        let mut snap = reports();
        snap.service_status_targets = Some(Arc::new(vec![ServiceId::GitHub, ServiceId::OpenAi]));
        let area = Rect::new(0, 0, 48, 12);
        let header = |snap: &Snapshot, elapsed| {
            let data = BTreeMap::from([("service-status".into(), snap.clone())]);
            let mut scene = test_scene(&data);
            scene.clock += elapsed;
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &scene);
            buf.content[..48]
                .iter()
                .map(|c| c.symbol())
                .collect::<String>()
        };
        assert!(header(&snap, 0).contains("1/2 UNAVAIL "));
        assert!(header(&snap, STALE_LIMIT + 1).contains("0/2 EXPIRED "));
        snap.service_status = None;
        assert!(header(&snap, 0).contains("0/2 WAITING "));
    }

    #[test]
    fn gpu_uses_amber_for_old_cached_and_expired_reports() {
        let data = BTreeMap::new();
        let mut scene = test_scene(&data);
        let mut snap = reports();
        let fresh = Lane::read(ServiceId::GitHub, 0, &snap, &scene).priority();
        for (age, cached) in [(OLD_AFTER, false), (0, true), (STALE_LIMIT + 1, false)] {
            scene.clock = 1_791_072_000 + age;
            Arc::make_mut(snap.service_status.as_mut().unwrap())[0].cached = cached;
            let mut lane = Lane::read(ServiceId::GitHub, 0, &snap, &scene);
            assert!(lane.priority() > fresh);
            assert_eq!(lane.hue, AMBER);
            let mut pix = PixelFb::default();
            pix.resize_clear(400, 400);
            draw_mesh(&mut pix, std::slice::from_ref(&lane), false, 0.);
            let amber = pix.rgba.clone();
            let sig = |l: &Lane| mesh_signature(std::slice::from_ref(l), false, 0.);
            let original = sig(&lane);
            lane.cached = !cached;
            assert_ne!(original, sig(&lane));
            lane.cached = cached;
            lane.hue = MINT;
            assert_ne!(original, sig(&lane));
            draw_mesh(&mut pix, &[lane], false, 0.);
            // The north node is at (200, 80), with a 42px radius.
            let changed = |y: usize| {
                let start = 4 * (y * pix.w + 192);
                amber[start..start + 64] != pix.rgba[start..start + 64]
            };
            assert!(changed(137), "rail");
            assert!(changed(44), "hex");
            assert_eq!(changed(80), age <= STALE_LIMIT, "hollow when expired");
        }
    }

    #[test]
    fn vertical_rails_are_mirrored_above_and_below_the_hub() {
        let mut pix = PixelFb::default();
        for y in [10., 190.] {
            pix.resize_clear(80, 200);
            bus(
                &mut pix,
                (40., 100.),
                (40., y),
                20.,
                holo::resolve_rgb(AMBER),
                None,
            );
            let pixels = pix.rgba.as_chunks::<4>().0;
            assert!(pixels.iter().any(|p| p[0] > 0));
            for row in pixels.as_chunks::<80>().0 {
                assert!(row.iter().eq(row.iter().rev()));
            }
        }
    }

    #[test]
    fn unknown_and_expired_mesh_freezes_including_the_hub() {
        let snap = reports();
        let data = BTreeMap::new();
        let mut scene = test_scene(&data);
        scene.clock += STALE_LIMIT + 1;
        let lanes =
            [ServiceId::GitHub, ServiceId::OpenAi].map(|id| Lane::read(id, 0, &snap, &scene));
        assert_eq!([lanes[0].label, lanes[1].label], ["EXPIRED", "UNAVAILABLE"]);
        let mut pix = PixelFb::default();
        pix.resize_clear(320, 160);
        draw_mesh(&mut pix, &lanes, true, 0.);
        let frame = pix.rgba.clone();
        draw_mesh(&mut pix, &lanes, true, 0.37);
        assert_eq!(frame, pix.rgba);
    }

    #[test]
    fn mesh_has_repeatable_luminous_cores_and_pulses() {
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
        draw_mesh(&mut pix, &lanes, false, 0.25);
        let frame = pix.rgba.clone();
        let [r, g, b] = color_rgb(theme::pal().text);
        assert!(frame.as_chunks::<4>().0.contains(&[r, g, b, 255]));
        draw_mesh(&mut pix, &lanes, false, 0.25);
        assert_eq!(frame, pix.rgba);
        draw_mesh(&mut pix, &lanes, false, 0.5);
        assert_ne!(frame, pix.rgba);
    }

    #[test]
    fn expired_reactor_is_frozen_and_discards_obsolete_claims() {
        let mut snap = reports();
        let data = BTreeMap::new();
        let mut scene = test_scene(&data);
        scene.clock += STALE_LIMIT + 1;
        Arc::make_mut(snap.service_status.as_mut().unwrap())[0].description = "OPERATIONAL".into();
        let l = Lane::read(ServiceId::GitHub, 0, &snap, &scene);
        assert_eq!((l.label, l.description, l.remaining()), ("EXPIRED", "", 0.));
        let shape = |phase| {
            let mut pix = PixelFb::default();
            pix.resize_clear(100, 100);
            reactor(
                &mut pix,
                (50., 50.),
                36.,
                &l,
                holo::resolve_rgb(l.hue),
                phase,
            );
            pix.rgba
        };
        assert_eq!(shape(0.), shape(0.4));
    }

    #[test]
    fn states_have_distinct_shapes_in_a_single_ink_channel() {
        let masks = STATES.map(|(state, _, _)| {
            let mut pix = PixelFb::default();
            pix.resize_clear(100, 100);
            core_shape(
                &mut pix,
                (50., 50.),
                32.,
                state,
                holo::resolve_rgb(MINT),
                0.25,
            );
            pix.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[..3] != [0; 3])
                .collect::<Vec<_>>()
        });
        for (i, m) in masks.iter().enumerate() {
            assert!(!masks[..i].contains(m))
        }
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
            (240, 65),
        ] {
            let area = Rect::new(2, 3, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &scene);
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(text.is_ascii());
            assert!(!text.contains("GitHub"));
            if w >= 44 {
                for label in [
                    "0/2 DEGRADED",
                    "Docker",
                    "MAJOR IMPACT",
                    "UNAVAILABLE",
                    "X Source pages",
                ] {
                    assert!(text.contains(label), "{w}x{h} missing {label}");
                }
            }
        }
    }
}
