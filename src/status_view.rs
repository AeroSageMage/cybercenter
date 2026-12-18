//! Infrastructure citadel. Each provider reports independently to the collector.
use crate::{
    holo::{
        self, braille, cache, color_rgb,
        fb::{self, PixelFb},
        kitty,
        stage25d::{self as stage, Box3D, StageBox25},
    },
    model::{DeclaredStatus as Status, ServiceId, ServiceReading, Snapshot},
    scenes::SceneState,
    theme::{self, AMBER, BAR, BASE, CORAL, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use lanes::{Point, Rgb, field, meter, rows, safe_text};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{borrow::Cow, f32::consts::TAU, sync::Arc};

const OLD_AFTER: u64 = 15 * 60;
const STALE_LIMIT: u64 = 60 * 60;

// Shared feed chrome and Kitty admission. All text inside registered areas uses palette ink.
pub(super) mod lanes {
    use crate::{
        holo::{self, fb::PixelFb, kitty, pip},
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
    description: Cow<'a, str>,
}

impl<'a> Lane<'a> {
    fn read(id: ServiceId, snap: &'a Snapshot, scene: &SceneState) -> Self {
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
            description: Cow::Borrowed(""),
        };
        let Some(entry) = snap
            .service_status
            .as_ref()
            .and_then(|v| v.iter().find(|r| r.id == id))
        else {
            return lane;
        };
        let age = if scene.demo {
            [42, 195, 480, 1030, 120][id as usize]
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
        (lane.label, lane.hue) = declaration(entry.state, lane.cached, age);
        let description = entry.description.trim();
        lane.description = match lane.state {
            Status::Operational if lane.priority() != 0 => Cow::Borrowed(""),
            Status::Operational => Cow::Borrowed(description),
            _ if description.contains("OPERATIONAL") => {
                Cow::Owned(description.replace("OPERATIONAL", "UP"))
            }
            _ => Cow::Borrowed(description),
        };
        lane
    }

    fn check(&self, demo: bool) -> String {
        let Some(age) = self.age else {
            return "--".into();
        };
        let note = match age {
            _ if self.cached => "CACHED",
            OLD_AFTER.. => "OLD",
            _ if demo => "DEMO",
            _ => "LIVE",
        };
        if age < 60 {
            format!("{note} <1m")
        } else {
            format!("{note} {}m", age / 60)
        }
    }

    fn live(&self) -> bool {
        match self.state {
            Status::Unknown => false,
            Status::Operational => self.priority() == 0,
            Status::Degraded | Status::MajorImpact | Status::Maintenance => true,
        }
    }

    fn remaining(&self) -> f32 {
        if self.state == Status::Unknown {
            return 0.;
        }
        STALE_LIMIT.saturating_sub(self.age.unwrap_or(STALE_LIMIT)) as f32 / STALE_LIMIT as f32
    }

    fn remaining_mins(&self) -> u64 {
        (self.remaining() * 60.).round() as u64
    }

    fn core_fraction(&self) -> f32 {
        self.remaining_mins() as f32 / 60.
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
        Status::Operational if age >= OLD_AFTER => ("LAST OK", AMBER),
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
        .map(|&id| Lane::read(id, report, scene))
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
    let width = match area.width {
        40..=44 => area.width - 24,
        45..=52 => area.width - 23,
        53..=59 => 29,
        _ if wide => (u32::from(area.width) * 62 / 100) as u16,
        _ => (u32::from(area.width) * 44 / 100) as u16,
    };
    let (plot, hud) = lanes::columns(body, width);
    citadel(buf, plot, lanes, scene);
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

fn incident_text<'a>(focus: &'a Lane<'_>) -> (String, &'a str) {
    if focus.priority() == 0 {
        (
            "CITADEL / NOMINAL".to_owned(),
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
                &focus.description
            },
        )
    }
}

fn incident(buf: &mut Buffer, area: Rect, focus: &Lane, ascii: bool) {
    let (mut title, note) = incident_text(focus);
    if title.len() + 4 > usize::from(area.width) {
        title = format!("{} / {}", focus.tag(), focus.label);
    }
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
    let label = if line.width < 22 && lane.state == Status::MajorImpact {
        "MAJOR"
    } else {
        lane.label
    };
    write(buf, line, lane.id.name(), bold(TEXT));
    let offset = if line.width == 22 && label.len() == 12 {
        10
    } else {
        11
    };
    field(buf, line, offset, 13, label, bold(BASE).bg(lane.hue));
    if line.width >= 37 {
        theme::right(buf, line, &lane.check(demo), fg(lane.hue))
    }
}

fn dossier(buf: &mut Buffer, area: Rect, lane: &Lane, scene: &SceneState) {
    let head = row(area, 0);
    theme::fill(buf, head, BAR);
    compact(buf, head, lane, scene.demo);
    if area.height >= 3 {
        let note = if lane.description.is_empty() {
            "No current declaration"
        } else {
            &lane.description
        };
        write(buf, row(area, 1), &safe_text(note, scene.ascii), fg(TEXT));
    }
    if area.height >= 4 {
        write(buf, row(area, 2), lane.id.homepage(), fg(MUTED));
    }
    if area.height >= 5 {
        check_window(buf, area, lane);
    }
    let bar = row(area, area.height - 1);
    let check = lane.check(scene.demo);
    let caption = if area.width >= 37 { "60m TTL" } else { &check };
    let offset = (caption.len() as u16 + 1).min(area.width);
    write(buf, bar, caption, fg(lane.hue));
    meter(
        buf,
        Rect::new(bar.x + offset, bar.y, bar.width - offset, 1),
        lane.remaining(),
        lane.hue,
        scene.ascii,
    );
}

fn check_window(buf: &mut Buffer, area: Rect, lane: &Lane) {
    let freshness = match lane.age {
        None => "NO CHECK",
        Some(age) if age > STALE_LIMIT => "EXPIRED",
        _ if lane.cached => "CACHED",
        Some(age) if age >= OLD_AFTER => "OLD",
        _ => "FRESH",
    };
    write(buf, row(area, 3), "CHECK AGE / 60 MINUTE WINDOW", fg(TEAL));
    theme::right(buf, row(area, 3), freshness, bold(lane.hue));
    if area.height >= 6 {
        write(buf, row(area, 4), "REMAINING", fg(MUTED));
        let minutes = (lane.remaining() * 60.).ceil() as u16;
        theme::right(
            buf,
            row(area, 4),
            &format!("{minutes}m / 60m"),
            bold(lane.hue),
        );
    }
}

fn compact_counts(buf: &mut Buffer, line: Rect, [ok, deg, maj, mnt, unk]: [usize; 5]) {
    let text = if line.width < 23 {
        format!("OK{ok} DG{deg} MJ{maj} MN{mnt} UN{unk}")
    } else {
        format!("OK{ok} DEG{deg} MAJ{maj} MNT{mnt} UNK{unk}")
    };
    write(buf, line, &text, fg(TEXT));
}

fn breakdown(buf: &mut Buffer, area: Rect, lanes: &[Lane], scene: &SceneState) {
    let counts = STATES.map(|(s, _, _)| lanes.iter().filter(|l| l.state == s).count());
    if area.height < 2 {
        compact_counts(buf, area, counts);
        return;
    }
    let title = row(area, 0);
    theme::fill(buf, title, BAR);
    write(buf, title, "CITADEL HEALTH", bold(TEAL));
    let mut y = 1;
    if area.height >= 6 {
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
        compact_counts(buf, row(area, 1), counts);
        y += 1;
    }
    if area.height >= y + 4 {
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

const FLOOR: f32 = -0.70;
const CROWN: f32 = 0.68;
const PLINTH: f32 = -0.68;
const CORE: f32 = 1.32;
type World = (f32, f32, f32);

struct Citadel {
    view: StageBox25,
    bounds: Box3D,
    bus: Box3D,
    terminal: Box3D,
    narrow: bool,
}

impl Citadel {
    fn fit(w: f32, h: f32, narrow: bool) -> Self {
        let (yaw, pitch, bounds, bus, terminal) = if narrow {
            (
                -0.58,
                0.34,
                Box3D::new(-0.84, 0.48, -0.74, 0.90, -1.87, 1.87),
                Box3D::new(-0.72, -0.64, FLOOR - 0.05, FLOOR, -1.72, 1.72),
                Box3D::new(-0.82, -0.57, FLOOR - 0.10, FLOOR + 0.03, -0.18, 0.18),
            )
        } else {
            (
                -0.42,
                0.36,
                Box3D::new(-1.46, 1.46, -0.74, 0.98, -0.82, 1.12),
                Box3D::new(-1.32, 1.32, FLOOR - 0.05, FLOOR, 0.90, 0.98),
                Box3D::new(-0.18, 0.18, FLOOR - 0.10, FLOOR + 0.03, 0.84, 1.10),
            )
        };
        let margins = [w * 0.025, h * 0.07, w * 0.025, h * 0.09];
        let view = StageBox25::fit(yaw, pitch, 9.0, bounds, margins, w, h);
        Self {
            view,
            bounds,
            bus,
            terminal,
            narrow,
        }
    }

    fn rack(&self, i: usize, n: usize) -> Rack {
        let t = if n == 1 {
            0.
        } else {
            2. * i as f32 / (n - 1) as f32 - 1.
        };
        let (x, z, dx, dz) = if self.narrow {
            (0.12 + 0.08 * t, 1.56 * t, 0.135, 0.10)
        } else {
            (1.12 * t, -0.31 + 0.22 * t.abs(), 0.17, 0.115)
        };
        Rack {
            shell: Box3D::new(x - dx, x + dx, FLOOR, CROWN, z - dz, z + dz),
            base: (x, FLOOR, z),
            inlet: if self.narrow {
                (x - dx, FLOOR, z)
            } else {
                (x, FLOOR, z + dz)
            },
            port: if self.narrow {
                (-0.68, FLOOR, z)
            } else {
                (x, FLOOR, 0.94)
            },
        }
    }

    fn project(&self, p: World) -> Point {
        self.view.pt(p).0
    }

    fn order(&self, n: usize) -> impl Iterator<Item = usize> {
        // With negative yaw, +x recedes and +z approaches the viewer.
        (0..n).map(move |i| if self.narrow { i } else { n - i - 1 })
    }
}

struct Rack {
    shell: Box3D,
    base: World,
    inlet: World,
    port: World,
}

impl Rack {
    fn front(&self, u: f32, y: f32) -> World {
        let b = self.shell;
        (b.x0 + u * (b.x1 - b.x0), y, b.z1)
    }

    fn trench(&self, stage: &Citadel) -> [Point; 2] {
        [self.inlet, self.port].map(|p| stage.project(p))
    }
}

fn architecture_key(lanes: &[Lane], narrow: bool) -> u64 {
    let mut key = holo::Signature::new();
    key.push(narrow.into());
    for lane in lanes {
        key.push(lane.id as u64);
        key.push(lane.state as u64);
        key.push(lane.cached.into());
        key.push(lane.live().into());
        let [r, g, b] = holo::resolve_rgb(lane.hue);
        key.push(u32::from_be_bytes([0, r, g, b]).into());
        key.push(lane.remaining_mins());
    }
    key.finish()
}

fn phase(lanes: &[Lane], tick: u64) -> f32 {
    // Common cycle for 90, 120 and 180 tick effects.
    if lanes.iter().any(Lane::live) {
        stage::anim_phase(tick, 360)
    } else {
        0.
    }
}

fn citadel(buf: &mut Buffer, area: Rect, lanes: &[Lane], scene: &SceneState) {
    let narrow = area.width < 30;
    let phase = phase(lanes, scene.tick);
    let params = architecture_key(lanes, narrow);
    let sig = holo::sig_hash(&[
        831,
        holo::palette_hash(theme::pal()).into(),
        params,
        phase.to_bits().into(),
    ]);
    let gpu = lanes::panel(area, scene, sig, |pix| {
        draw_citadel(pix, lanes, narrow, params, phase)
    });
    let (w, h) = if gpu {
        let caps = kitty::runtime_caps();
        fb::fit_fb_size(area.width, area.height, caps.cell_w, caps.cell_h)
    } else {
        (usize::from(area.width) * 2, usize::from(area.height) * 4)
    };
    let stage = Citadel::fit(w as f32, h as f32, narrow);
    if !gpu {
        braille::with_braille(area, buf, scene.ascii, scene.reduced_color, |grid| {
            wire_citadel(grid, &stage, lanes, phase)
        });
    }
    let scale = (
        f32::from(area.width) / w as f32,
        f32::from(area.height) / h as f32,
    );
    captions(buf, area, lanes, &stage, scale, gpu);
}

fn captions(
    buf: &mut Buffer,
    area: Rect,
    lanes: &[Lane],
    stage: &Citadel,
    scale: Point,
    gpu: bool,
) {
    let title = if area.width >= 22 {
        "INFRASTRUCTURE CITADEL"
    } else {
        "CITADEL"
    };
    let foot = match area.width {
        24.. => "COLLECTOR BUS // 60m TTL",
        20.. => "COLLECTOR BUS // 60m",
        _ => "BUS // 60m TTL",
    };
    lanes::overlay(buf, row(area, 0), title, TEAL, gpu);
    lanes::overlay(buf, row(area, area.height - 1), foot, MUTED, gpu);
    let mut placed = [Rect::default(); ServiceId::ALL.len()];
    for (i, lane) in lanes.iter().enumerate() {
        let mark = match lane.state {
            Status::Operational => "+",
            Status::Maintenance => "=",
            Status::Degraded => "!",
            Status::MajorImpact => "!!",
            Status::Unknown => "?",
        };
        let label = format!("{}{mark}", lane.tag());
        let (x, y) = stage.project(stage.rack(i, lanes.len()).front(0.5, FLOOR));
        let pos = ((x * scale.0).round() as u16, (y * scale.1).ceil() as u16);
        let r = plinth_tag(area, pos, label.len() as u16, &placed[..i]);
        lanes::overlay(buf, r, &label, lane.hue, gpu);
        placed[i] = r;
    }
}

fn plinth_tag(area: Rect, (x, y): (u16, u16), width: u16, placed: &[Rect]) -> Rect {
    let left = x.saturating_sub(width / 2).min(area.width - width);
    let bottom = area.height - 2;
    let target = y.clamp(1, bottom);
    let mut r = Rect::new(area.x + left, area.y + target, width, 1);
    for offset in (target..=bottom).chain((1..target).rev()) {
        r.y = area.y + offset;
        if placed.iter().all(|other| !r.intersects(*other)) {
            break;
        }
    }
    r
}

fn draw_citadel(pix: &mut PixelFb, lanes: &[Lane], narrow: bool, params: u64, phase: f32) {
    let stage = Citadel::fit(pix.w as f32, pix.h as f32, narrow);
    let key = cache::BackdropKey {
        tag: 841,
        w: pix.w as u16,
        h: pix.h as u16,
        pal_hash: holo::palette_hash(theme::pal()),
        params,
    };
    cache::get_or_render(pix, key, false, |pix| {
        foundation(pix, &stage, lanes);
        for i in stage.order(lanes.len()) {
            monolith(pix, &stage, &stage.rack(i, lanes.len()), &lanes[i]);
        }
    });
    animate(pix, &stage, lanes, phase);
}

fn foundation(pix: &mut PixelFb, stage: &Citadel, lanes: &[Lane]) {
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    let aux = color_rgb(pal.secondary);
    fb::draw_cockpit_backdrop(pix);
    stage::draw_chamber_frame(pix, edge, aux);
    let b = stage.bounds;
    stage::draw_floor_grid(
        pix,
        &stage.view,
        (b.x0, b.x1),
        (b.z0, b.z1),
        FLOOR,
        14,
        12,
        aux,
        0.36,
    );
    for block in [stage.bus, stage.terminal] {
        stage::draw_glass_prism(
            pix,
            &stage.view,
            block,
            aux,
            color_rgb(pal.text),
            140,
            false,
        );
    }
    let cap = stage.terminal.corners();
    let face = [4, 5, 6, 7].map(|i| stage.project(cap[i]));
    pix.fill_quad_over(face, color_rgb(pal.base), 0.78);
    for (i, lane) in lanes.iter().enumerate() {
        let rack = stage.rack(i, lanes.len());
        let [a, b] = rack.trench(stage);
        let ink = holo::resolve_rgb(lane.hue);
        let level = if lane.live() { 0.78 } else { 0.34 };
        pix.line_aa(a, b, edge, 2.4, 0., 0.82, false);
        pix.line_aa(a, b, color_rgb(pal.base), 1.6, 0., 1., false);
        pix.line_aa(a, b, ink, 0.55, 0., level, false);
        pix.pixel_blip(b.0, b.1, edge, stage::scale_rgb(ink, level), 2);
    }
}

fn monolith(pix: &mut PixelFb, stage: &Citadel, rack: &Rack, lane: &Lane) {
    let ink = holo::resolve_rgb(lane.hue);
    let b = rack.shell;
    let rim = color_rgb(theme::pal().text);
    if lane.state == Status::Unknown {
        stage::draw_glass_prism(pix, &stage.view, b, ink, rim, 0, true);
        return;
    }
    let ttl = PLINTH + CORE * lane.core_fraction();
    if ttl > PLINTH {
        let core = Box3D::new(
            b.x0 + 0.045,
            b.x1 - 0.045,
            PLINTH,
            ttl,
            b.z0 + 0.04,
            b.z1 - 0.04,
        );
        stage::draw_glass_prism(pix, &stage.view, core, ink, ink, 155, false);
    }
    match lane.state {
        Status::Degraded => fractured(pix, stage.view, b, ink, rim),
        Status::MajorImpact => {
            let (x, _, z) = rack.base;
            for half in [Box3D { x0: x + 0.03, ..b }, Box3D { x1: x - 0.03, ..b }] {
                stage::draw_glass_prism(pix, &stage.view, half, ink, rim, 82, false);
            }
            let (cx, cy) = stage.project((x, CROWN, z));
            pix.draw_target_reticle(
                cx,
                cy,
                ink,
                rim,
                (stage.view.cam.scale * 0.095).clamp(5., 22.),
                true,
            );
            skybeam(pix, stage.project(rack.base), ink, stage.view.cam.scale);
        }
        _ => stage::draw_glass_prism(pix, &stage.view, b, ink, rim, 58, false),
    }
    facade(rack, lane, |a, b, hw, alpha| {
        pix.line_aa(stage.project(a), stage.project(b), ink, hw, 0., alpha, true);
    });
    let old = PLINTH + CORE * 0.75;
    let [a, b] = [-0.08, 0.26].map(|u| stage.project(rack.front(u, old)));
    pix.line_aa(a, b, rim, 0.85, 0., 0.98, true);
}

fn fractured(pix: &mut PixelFb, view: StageBox25, b: Box3D, ink: Rgb, rim: Rgb) {
    let joint = CROWN - 0.45;
    stage::draw_glass_prism(pix, &view, Box3D { y1: joint, ..b }, ink, rim, 60, false);
    for (i, shift) in [2., -3., 2.].into_iter().enumerate() {
        let mut offset = view;
        offset.cam.cx += shift;
        let y1 = joint + (i + 1) as f32 * 0.15;
        let unit = Box3D {
            y0: y1 - 0.13,
            y1,
            ..b
        };
        stage::draw_glass_prism(pix, &offset, unit, ink, rim, 105, false);
    }
}

// Use the same front-face markings on both pixel and Braille displays.
fn facade(rack: &Rack, lane: &Lane, mut line: impl FnMut(World, World, f32, f32)) {
    let at = |u, y| rack.front(u, y);
    match lane.state {
        Status::Operational => {
            let alpha = if lane.live() { 0.76 } else { 0.27 };
            let remaining = lane.core_fraction();
            if remaining > 0. {
                for i in 1..=8 {
                    let y = PLINTH + CORE * remaining * i as f32 / 8.;
                    line(at(0.10, y), at(0.90, y), 0.55, alpha);
                }
            }
            if !lane.live() {
                for i in 0..10 {
                    let y = PLINTH + i as f32 * 0.125;
                    line(at(0., y), at(1., y + 0.19), 0.55, 0.68);
                }
            }
        }
        Status::Maintenance => {
            for i in 0..5 {
                let y = PLINTH + i as f32 * 0.265;
                line(at(0., y + 0.24), at(1., y + 0.03), 1.7, 0.78);
            }
        }
        Status::Degraded => {
            for y in [-0.55, -0.31, -0.07] {
                for u in [0.11, 0.89] {
                    line(at(u, y), at(0.50, y + 0.15), 1.05, 0.91);
                }
            }
        }
        Status::MajorImpact => {
            line(at(0.05, -0.47), at(0.95, 0.46), 1., 0.92);
            line(at(0.95, -0.47), at(0.05, 0.46), 1., 0.92);
        }
        Status::Unknown => {}
    }
}

// The tapered light shaft is fixed to the plinth. Cache its additive falloff
// with the architecture and animate just the laser down its centre.
fn skybeam(pix: &mut PixelFb, (x, y): Point, ink: Rgb, scale: f32) {
    let width = (scale * 0.085).clamp(4., 24.);
    for row in 0..(y as usize).min(pix.h) {
        let radius = width * (1. - 0.72 * row as f32 / y);
        for col in (x - radius) as usize..=(x + radius) as usize {
            let energy = (1. - (col as f32 - x).abs() / radius).max(0.);
            pix.blend_add(col, row, ink, energy * 0.30);
        }
    }
    pix.line_aa((x, y), (x, 0.), ink, 0.85, 3.5, 0.78, true);
}

fn animate(pix: &mut PixelFb, stage: &Citadel, lanes: &[Lane], phase: f32) {
    let text = color_rgb(theme::pal().text);
    let focus = lanes
        .iter()
        .filter(|lane| lane.live())
        .max_by_key(|lane| lane.priority());
    for (i, lane) in lanes.iter().enumerate().filter(|(_, l)| l.live()) {
        let rack = stage.rack(i, lanes.len());
        let ink = holo::resolve_rgb(lane.hue);
        let travel = (phase * 4. + i as f32 * 0.17).fract();
        stage::draw_conduit_pulse(pix, &rack.trench(stage), ink, text, travel, 1, 0.55);
        let primary = focus.is_some_and(|f| f.id == lane.id);
        match lane.state {
            Status::Operational => {
                let y = PLINTH + phase.mul_add(2., i as f32 * 0.21).fract() * 1.15;
                let [a, b] = [y, y + 0.20].map(|h| stage.project(rack.front(1., h)));
                pix.line_aa(a, b, text, 0.52, 1.2, 0.68, true);
            }
            Status::Maintenance => {
                let y = -0.62 * (TAU * phase * 2.).cos();
                let [a, b] = [0., 1.].map(|u| stage.project(rack.front(u, y)));
                pix.line_aa(a, b, ink, 1., 3., 0.95, true);
            }
            Status::Degraded => {
                let t = (phase * 3.).fract();
                wave(pix, stage, &rack, ink, t, false, primary);
            }
            Status::MajorImpact => {
                let (x, y) = stage.project(rack.base);
                let t = (phase * 4.).fract();
                pix.line_aa(
                    (x, y),
                    (x, 0.),
                    text,
                    0.55,
                    2.,
                    0.46 + 0.18 * (TAU * t).cos(),
                    true,
                );
                for pulse in [t, (t + 0.5).fract()] {
                    wave(pix, stage, &rack, ink, pulse, true, primary);
                }
            }
            Status::Unknown => {}
        }
    }
}

fn wave(
    pix: &mut PixelFb,
    stage: &Citadel,
    rack: &Rack,
    ink: Rgb,
    t: f32,
    major: bool,
    primary: bool,
) {
    let (radius, alpha) = if major {
        (0.18 + 0.44 * t, 1. - 0.85 * t)
    } else {
        (0.20 + 0.14 * t, 0.58 * (1. - t))
    };
    if primary {
        // Two dashed shock fronts or one continuous warning cost 32 segments.
        let dash = if major { 2 } else { 0 };
        stage::draw_plane_ring(
            pix,
            &stage.view,
            rack.base,
            radius,
            radius,
            ink,
            0.65,
            alpha,
            dash,
        );
    } else {
        // Concurrent incidents retain both wavefronts as projected points,
        // keeping the total frame under 50 antialiased line segments.
        let (x, y, z) = rack.base;
        for i in 0..48 {
            let (s, c) = (TAU * i as f32 / 48.).sin_cos();
            let (u, v) = stage.project((x + radius * c, y, z + radius * s));
            pix.dot_glow(u, v, ink, 0.65, 0., alpha, true);
        }
    }
}

fn dot(stage: &Citadel, p: World) -> (f64, f64) {
    let (x, y) = stage.project(p);
    (x.into(), y.into())
}

fn wire_citadel(grid: &mut braille::BrailleGrid, stage: &Citadel, lanes: &[Lane], phase: f32) {
    let b = stage.bounds;
    let at = |x, z| dot(stage, (x, FLOOR, z));
    for i in 0..=6 {
        let t = i as f32 / 6.;
        let x = b.x0 + (b.x1 - b.x0) * t;
        let z = b.z0 + (b.z1 - b.z0) * t;
        grid.line(at(x, b.z0), at(x, b.z1), EDGE, 1);
        grid.line(at(b.x0, z), at(b.x1, z), EDGE, 1);
    }
    for block in [stage.bus, stage.terminal] {
        let v = block.corners().map(|p| dot(stage, p));
        for i in 0..4 {
            grid.line(v[i + 4], v[4 + (i + 1) % 4], TEAL, 2);
        }
    }
    for i in stage.order(lanes.len()) {
        let lane = &lanes[i];
        let rack = stage.rack(i, lanes.len());
        let (a, b) = (dot(stage, rack.inlet), dot(stage, rack.port));
        grid.line(a, b, lane.hue, 2);
        if lane.live() {
            let t = f64::from((phase * 4. + i as f32 * 0.17).fract());
            grid.dot(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, TEXT, 3);
        }
        wire_rack(grid, stage, &rack, lane);
    }
}

fn wire_rack(grid: &mut braille::BrailleGrid, stage: &Citadel, rack: &Rack, lane: &Lane) {
    let v = rack.shell.corners().map(|p| dot(stage, p));
    for (a, b) in [
        (3, 2),
        (2, 1),
        (3, 7),
        (2, 6),
        (1, 5),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
    ] {
        let (p, q) = (v[a], v[b]);
        if lane.state == Status::Unknown {
            let at = |t: f64| (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
            for start in [0., 0.35, 0.70] {
                grid.line(at(start), at(start + 0.19), lane.hue, 3);
            }
        } else {
            grid.line(p, q, lane.hue, 3);
        }
    }
    facade(rack, lane, |a, b, _, alpha| {
        if alpha > 0.3 {
            grid.line(dot(stage, a), dot(stage, b), lane.hue, 3);
        }
    });
    if lane.state == Status::MajorImpact {
        let p = dot(stage, rack.base);
        grid.line(p, (p.0, 0.), lane.hue, 3);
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
        aurora_ctrl: Default::default(),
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
            |snap: &Snapshot, scene: &SceneState| Lane::read(ServiceId::GitHub, snap, scene).hue;
        assert_eq!(read(&snap, &scene), AMBER);
        scene.clock -= OLD_AFTER;
        assert_eq!(read(&snap, &scene), MINT);
        snap.error = Some("Refresh failed".into());
        assert_eq!(read(&snap, &scene), AMBER);
    }

    #[test]
    fn incident_text_preserves_outage_and_qualifies_partial_recovery() {
        let mut snap = reports();
        let ids = vec![ServiceId::Cloudflare, ServiceId::Docker, ServiceId::Npm];
        snap.service_status_targets = Some(Arc::new(ids));
        for entry in Arc::make_mut(snap.service_status.as_mut().unwrap()) {
            entry.description = "Regional outage. Search remains OPERATIONAL".into();
        }
        let data = BTreeMap::from([("service-status".into(), snap)]);
        let area = Rect::new(0, 0, 160, 50);
        let mut buf = Buffer::empty(area);
        render(&mut buf, area, &test_scene(&data));
        let text: String = buf.content.iter().map(|c| c.symbol()).collect();
        // Three dossiers and the highest-priority incident banner.
        assert_eq!(
            text.matches("Regional outage. Search remains UP").count(),
            4
        );
        assert!(!text.contains("OPERATIONAL"));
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
    fn demo_has_five_plinths_and_no_empty_dossier_rows() {
        let mut snap = Snapshot::default();
        let widget =
            crate::config::Widget::new(crate::scenes::Kind::StatusDeck, &Default::default());
        demo(&mut snap, &widget);
        let data = BTreeMap::from([("service-status".into(), snap)]);
        let mut scene = test_scene(&data);
        scene.demo = true;
        scene.ascii = false;
        for (w, h) in [(45, 20), (52, 21), (80, 24), (160, 50)] {
            let area = Rect::new(2, 1, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &scene);
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            for label in [
                "GH+",
                "CF!",
                "NPM=",
                "DCK+",
                "OAI+",
                "OLD 17m",
                "INFRASTRUCTURE CITADEL",
            ] {
                assert!(text.contains(label), "missing {label} at {w}x{h}");
            }
            assert!(text.chars().any(|c| ('⠁'..='⣿').contains(&c)));
            if w <= 52 {
                assert!(text.contains("OK3 DG1 MJ0 MN1 UN0"), "{w}x{h}");
            }
            if w == 160 {
                for label in [
                    "CITADEL HEALTH",
                    "FRESHNESS / REMAINING",
                    "COLLECTOR BUS // 60m TTL",
                ] {
                    assert!(text.contains(label));
                }
                for line in buf.content.as_chunks::<160>().0.iter().skip(1).take(48) {
                    assert!(line[100..].iter().any(|c| c.symbol() != " "));
                }
            }
        }
    }

    fn pixels(lanes: &[Lane], narrow: bool, phase: f32) -> Vec<u8> {
        let mut pix = PixelFb::default();
        pix.resize_clear(360, 320);
        draw_citadel(
            &mut pix,
            lanes,
            narrow,
            architecture_key(lanes, narrow),
            phase,
        );
        pix.rgba
    }

    #[test]
    fn gpu_citadel_renders_in_every_theme() {
        let snap = reports();
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        let lanes = ServiceId::ALL.map(|id| Lane::read(id, &snap, &scene));
        let mut frames = std::collections::HashSet::new();
        for id in crate::palette::ThemeId::ALL {
            theme::with_palette(id.palette(), || {
                let frame = pixels(&lanes, false, phase(&lanes, scene.tick));
                assert!(frame.as_chunks::<4>().0.iter().any(|p| p[..3] != [0; 3]));
                assert!(frames.insert(frame), "{id:?}");
            });
        }
    }

    #[test]
    fn twenty_minute_incidents_still_animate_independently() {
        let snap = reports();
        let data = BTreeMap::new();
        let mut scene = test_scene(&data);
        scene.clock += 20 * 60;
        for id in [ServiceId::Docker, ServiceId::Cloudflare, ServiceId::Npm] {
            let lanes = [Lane::read(id, &snap, &scene)];
            let next = phase(&lanes, 37);
            assert!(next > 0., "{id:?}");
            assert!(
                pixels(&lanes, false, 0.) != pixels(&lanes, false, next),
                "{id:?}"
            );
        }
    }

    fn rack_pixels(lane: &Lane) -> Vec<u8> {
        let stage = Citadel::fit(320., 300., false);
        let mut pix = PixelFb::default();
        pix.resize_clear(320, 300);
        monolith(&mut pix, &stage, &stage.rack(0, 1), lane);
        pix.rgba
    }

    #[test]
    fn citadel_is_repeatable_and_cache_tracks_order_layout_and_minutes() {
        let snap = reports();
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        let mut lanes = ServiceId::ALL.map(|id| Lane::read(id, &snap, &scene));
        for narrow in [false, true] {
            let first = pixels(&lanes, narrow, 0.07);
            assert!(first != pixels(&lanes, narrow, 0.19));
            assert!(first == pixels(&lanes, narrow, 0.07));
        }
        let key = architecture_key(&lanes, false);
        assert_ne!(key, architecture_key(&lanes, true));
        lanes.swap(0, 1);
        assert_ne!(key, architecture_key(&lanes, false));
        lanes.swap(0, 1);
        let rack = rack_pixels(&lanes[0]);
        lanes[0].age = Some(20);
        assert_eq!(key, architecture_key(&lanes, false));
        assert!(rack == rack_pixels(&lanes[0]));
        lanes[0].age = Some(60);
        assert_ne!(key, architecture_key(&lanes, false));
        assert!(rack != rack_pixels(&lanes[0]));
    }

    #[test]
    fn empty_core_has_no_stacked_blade_seams() {
        let snap = reports();
        let data = BTreeMap::new();
        let mut scene = test_scene(&data);
        scene.clock += STALE_LIMIT;
        let lane = Lane::read(ServiceId::GitHub, &snap, &scene);
        let rack = Citadel::fit(320., 300., false).rack(0, 1);
        assert_eq!(lane.state, Status::Operational);
        facade(&rack, &lane, |a, b, _, _| assert_ne!(a.1, b.1));
    }

    #[test]
    fn old_and_cached_glass_is_frosted_and_expired_is_hollow() {
        let mut snap = reports();
        let data = BTreeMap::new();
        let mut scene = test_scene(&data);
        let stage = Citadel::fit(360., 320., false);
        let rack = stage.rack(0, 1);
        for (age, cached) in [
            (OLD_AFTER, false),
            (13 * 60, true),
            (STALE_LIMIT + 1, false),
        ] {
            scene.clock = 1_791_072_000 + age;
            let entry = &mut Arc::make_mut(snap.service_status.as_mut().unwrap())[0];
            entry.cached = cached;
            entry.description = "OPERATIONAL".into();
            let mut lane = Lane::read(ServiceId::GitHub, &snap, &scene);
            assert_eq!((lane.hue, lane.description.as_ref()), (AMBER, ""));
            let mut hatches = 0;
            facade(&rack, &lane, |a, b, _, _| {
                hatches += usize::from(a.1 != b.1)
            });
            assert_eq!(hatches, if age > STALE_LIMIT { 0 } else { 10 });
            let render = |l: &Lane| pixels(std::slice::from_ref(l), false, 0.);
            let amber = render(&lane);
            assert!(amber == pixels(std::slice::from_ref(&lane), false, 0.4));
            lane.hue = MINT;
            let green = render(&lane);
            // The projected right rear upright falls just right of the
            // front midpoint. Sample the open space between uprights.
            let (x, y) = stage.project(rack.front(0.4, 0.));
            let changed = |row| {
                let start = 4 * (row * 360 + x as usize - 2);
                amber[start..start + 16] != green[start..start + 16]
            };
            assert_eq!(
                (y as usize - 10..y as usize + 10).any(changed),
                age <= STALE_LIMIT
            );
            assert!(amber != green);
        }
    }

    #[test]
    fn all_unknown_or_expired_freezes_even_the_collector() {
        let mut snap = reports();
        let data = BTreeMap::new();
        let mut scene = test_scene(&data);
        scene.clock += STALE_LIMIT + 1;
        for missing in [false, true] {
            if missing {
                snap.service_status = None;
            }
            let lanes = ServiceId::ALL.map(|id| Lane::read(id, &snap, &scene));
            assert!(
                lanes
                    .iter()
                    .all(|l| l.state == Status::Unknown && l.remaining() == 0.)
            );
            assert_eq!(phase(&lanes, 73), 0.);
            for narrow in [false, true] {
                assert!(pixels(&lanes, narrow, 0.) == pixels(&lanes, narrow, 0.37));
            }
        }
    }

    #[test]
    fn each_rack_has_a_distinct_single_channel_silhouette() {
        let snap = reports();
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        let mask = |state, age, cached| {
            let mut lane = Lane::read(ServiceId::GitHub, &snap, &scene);
            lane.state = state;
            lane.age = Some(age);
            lane.cached = cached;
            // Keep the ink identical so only geometry distinguishes the racks.
            rack_pixels(&lane)
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[0] > 60)
                .collect::<Vec<_>>()
        };
        let masks = STATES.map(|(state, _, _)| mask(state, 0, false));
        for (i, mask) in masks.iter().enumerate() {
            assert!(mask.iter().any(|&lit| lit));
            assert!(!masks[..i].contains(mask));
        }
        for (age, cached) in [(OLD_AFTER, false), (0, true)] {
            let frosted = mask(Status::Operational, age, cached);
            assert!(frosted.iter().any(|&lit| lit));
            assert!(!masks.contains(&frosted));
        }
    }

    #[test]
    fn major_fault_reaches_the_ceiling_and_sends_two_floor_waves() {
        let snap = reports();
        let data = BTreeMap::new();
        let scene = test_scene(&data);
        let lanes = [Lane::read(ServiceId::Docker, &snap, &scene)];
        let stage = Citadel::fit(360., 320., false);
        let rack = stage.rack(0, 1);
        let frame = pixels(&lanes, false, 0.);
        let x = stage.project(rack.base).0 as usize;
        assert!(frame[4 * x] > frame[4 * (x + 18)]);
        let mut pix = PixelFb::default();
        pix.resize_clear(360, 320);
        animate(&mut pix, &stage, &lanes, 0.);
        for r in [0.18, 0.40] {
            let (u, v) = stage.project((r, FLOOR, rack.base.2));
            let i = 4 * (v as usize * pix.w + u as usize);
            assert!(
                pix.rgba[i - 8..i + 12]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[0] > 0)
            );
        }
        assert!(frame != pixels(&lanes, false, phase(&lanes, 21)));
        assert!(frame == pixels(&lanes, false, phase(&lanes, 90)));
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
            (52, 21),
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
