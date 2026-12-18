//! GLOBAL THREATS — multi-section NetAPI global threat intelligence command deck.
//!
//! Combines three synchronized views:
//! 1. 3D World Threat Grid (re-used & modified Orbital Globe referencing live NetAPI IPs)
//! 2. Geo-Relief with regional threat pylons and a docked inspection viewport
//! 3. Flowing real-time IP Analysis Log + periodic random deep-inspection dossier
pub mod analysis;
pub mod atlas;
pub mod borders;
pub mod country_map;
pub mod globe;

use crate::{
    holo::{
        self,
        braille::{self, BrailleGrid},
        color_rgb,
        fb::PixelFb,
        kitty, palette_hash,
        pip::{self, PipId, PipLayout},
        sig_hash,
    },
    model::{Indicators, ThreatIp, ThreatReport},
    scenes::SceneState,
    theme::{self, AMBER, BAR, BASE, CORAL, EDGE, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};

const COUNTRY_DWELL: u64 = 240; // ~8.0s per rotating country @ 30fps

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum GlobalThreatView {
    #[default]
    All,
    Globe,
    Country,
    Log,
}

impl GlobalThreatView {
    pub const ALL: [Self; 4] = [Self::All, Self::Globe, Self::Country, Self::Log];

    pub const fn index(self) -> u8 {
        match self {
            Self::All => 0,
            Self::Globe => 1,
            Self::Country => 2,
            Self::Log => 3,
        }
    }

    pub const fn from_index(index: u8) -> Self {
        Self::ALL[(index as usize) % Self::ALL.len()]
    }

    pub const fn step(self, forward: bool) -> Self {
        let n = Self::ALL.len();
        let i = self.index() as usize;
        Self::ALL[if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        }]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Globe => "World Grid",
            Self::Country => "Geo-Relief",
            Self::Log => "IP Stream",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct GlobalThreatCtrl {
    pub view: GlobalThreatView,
    pub country_offset: usize,
    pub pinned_cc: Option<[u8; 2]>,
    pub locked: bool,
    pub inspect_salt: u64,
}

impl GlobalThreatCtrl {
    pub fn step_view(&mut self, forward: bool) {
        self.view = self.view.step(forward);
    }

    pub fn step_country(&mut self, forward: bool) {
        self.locked = true;
        self.pinned_cc = None;
        self.country_offset = if forward {
            self.country_offset.wrapping_add(1)
        } else {
            self.country_offset.wrapping_sub(1)
        };
    }

    pub fn pin_country(&mut self, cc: &str, offset: usize) {
        let bytes = cc.as_bytes();
        self.pinned_cc = (bytes.len() == 2).then(|| [bytes[0], bytes[1]]);
        self.country_offset = offset;
        self.locked = true;
    }

    pub fn toggle_lock(&mut self) {
        self.locked = !self.locked;
        if !self.locked {
            self.pinned_cc = None;
        }
    }

    pub fn reroll_inspect(&mut self) {
        self.inspect_salt = self.inspect_salt.wrapping_add(1);
    }
}

pub fn tour_pill_rect(area: Rect) -> Rect {
    if area.height < 6 || area.width < 46 {
        return Rect::default();
    }
    let tabs = tab_rects(area, GlobalThreatView::All);
    let end_x = tabs
        .iter()
        .filter(|(r, _)| !r.is_empty())
        .map(|(r, _)| r.right())
        .max()
        .unwrap_or(area.x + 1);
    let x = end_x.saturating_add(1);
    if x + 6 <= area.right().saturating_sub(1) {
        Rect::new(x, area.y, 6, 1)
    } else {
        Rect::default()
    }
}

pub fn current_country_code(ind: &Indicators, ctrl: GlobalThreatCtrl, tick: u64) -> (&str, usize) {
    let rot = country_rotation(ind, ctrl, tick);
    (rot.focus, rot.idx)
}

pub fn pick_country_at(
    col: u16,
    row_y: u16,
    area: Rect,
    ind: &Indicators,
    ctrl: GlobalThreatCtrl,
    tick: u64,
) -> Option<(String, usize)> {
    let show_tabs = area.height >= 6 && area.width >= 32;
    let body = Rect::new(
        area.x,
        area.y + u16::from(show_tabs),
        area.width,
        area.height.saturating_sub(u16::from(show_tabs)),
    );
    let globe_r = match ctrl.view {
        GlobalThreatView::Globe => body,
        GlobalThreatView::All if body.width >= 84 && body.height >= 22 => {
            let top_h = (u32::from(body.height) * 56 / 100).max(12) as u16;
            Rect::new(body.x, body.y, body.width / 2, top_h)
        }
        GlobalThreatView::All if body.width >= 48 && body.height >= 12 => {
            let top_h = (body.height * 58 / 100).max(7);
            Rect::new(body.x, body.y, body.width, top_h)
        }
        _ => return None,
    };
    let map = Rect::new(
        globe_r.x,
        globe_r.y + 1,
        globe_r.width,
        globe_r.height.saturating_sub(1),
    );
    if col < map.x || col >= map.right() || row_y < map.y || row_y >= map.bottom() {
        return None;
    }
    let dock = pip::compute_right_dock(map, false);
    let safe = dock.map_or(map, |d| d.safe_map);
    let g = globe::sphere(
        f64::from(safe.width) * 2.0,
        f64::from(map.height) * 4.0,
        tick,
    );
    let ranked = globe::ranked_countries(ind);
    let total = ranked.partition_point(|r| r.1 > 0);
    let mut best: Option<(String, usize, f64)> = None;
    for (idx, &(cc, _)) in ranked.iter().take(total).enumerate() {
        let Some((lat, lon)) = crate::maps::country_position(cc) else {
            continue;
        };
        let v = crate::orbit::direction(lat, lon);
        if crate::orbit::dot(v, g.front) < 0.05 {
            continue;
        }
        let Some((px, py)) = g.project(v) else {
            continue;
        };
        let d = (f64::from(safe.x) + px / 2.0 - f64::from(col))
            .hypot(f64::from(map.y) + py / 4.0 - f64::from(row_y));
        if d <= 5.0 && best.as_ref().is_none_or(|b| d < b.2) {
            best = Some((cc.to_owned(), idx, d));
        }
    }
    best.map(|(cc, idx, _)| (cc, idx))
}

pub fn tab_rects(area: Rect, _active: GlobalThreatView) -> [(Rect, u8); 4] {
    let mut out = [(Rect::default(), 0u8); 4];
    if area.height < 6 || area.width < 32 {
        return out;
    }
    let bar = row(area, 0);
    let mut x = bar.x + 1;
    let max_x = bar.right().saturating_sub(1);
    for (i, view) in GlobalThreatView::ALL.iter().enumerate() {
        let w = view.label().len() as u16 + 2;
        if x + w > max_x {
            break;
        }
        out[i] = (Rect::new(x, bar.y, w, 1), view.index());
        x = x.saturating_add(w + 1);
    }
    out
}

pub(crate) fn render(buf: &mut Buffer, area: Rect, report: &ThreatReport, state: &SceneState) {
    if area.is_empty() {
        return;
    }
    let Some(ind) = report.indicators.as_ref() else {
        write(
            buf,
            row(area, 0),
            "Awaiting NetAPI threat feed...",
            fg(MUTED),
        );
        return;
    };
    let ctrl = state.global_threat_ctrl;
    let show_tabs = area.height >= 6 && area.width >= 32;
    if show_tabs {
        draw_top_bar(buf, row(area, 0), ind, ctrl, state.ascii);
    }
    let body = Rect::new(
        area.x,
        area.y + u16::from(show_tabs),
        area.width,
        area.height.saturating_sub(u16::from(show_tabs)),
    );
    if body.is_empty() {
        return;
    }
    let rotation = country_rotation(ind, ctrl, state.tick);
    match ctrl.view {
        GlobalThreatView::All => render_all_sections(buf, body, ind, &rotation, ctrl, state),
        GlobalThreatView::Globe => globe::render_world_threat_grid(buf, body, ind, state),
        GlobalThreatView::Country => {
            country_map::render_country_map(buf, body, ind, &rotation, state)
        }
        GlobalThreatView::Log => {
            analysis::render_analysis_section(buf, body, ind, ctrl.inspect_salt, state);
        }
    }
}

struct Rotation<'a> {
    focus: &'a str,
    idx: usize,
    total: usize,
}

fn country_rotation(ind: &Indicators, ctrl: GlobalThreatCtrl, tick: u64) -> Rotation<'_> {
    let ranked = globe::ranked_countries(ind);
    let total = ranked.partition_point(|r| r.1 > 0).max(1);
    let idx = if ctrl.locked {
        ctrl.pinned_cc
            .and_then(|cc| {
                let code = std::str::from_utf8(&cc).ok()?;
                ranked[..total].iter().position(|(r, _)| *r == code)
            })
            .unwrap_or(ctrl.country_offset % total)
    } else {
        let step = (tick / COUNTRY_DWELL) as usize;
        step.wrapping_add(ctrl.country_offset) % total
    };
    Rotation {
        focus: if ranked[idx].1 == 0 {
            "US"
        } else {
            ranked[idx].0
        },
        idx,
        total,
    }
}

fn draw_top_bar(
    buf: &mut Buffer,
    bar: Rect,
    ind: &Indicators,
    ctrl: GlobalThreatCtrl,
    ascii: bool,
) {
    theme::fill(buf, bar, BAR);
    let mut x = bar.x + 1;
    let max_x = bar.right().saturating_sub(1);
    for view in GlobalThreatView::ALL {
        let label = view.label();
        let w = label.len() as u16 + 2;
        if x + w > max_x {
            break;
        }
        let st = if view == ctrl.view {
            Style::default()
                .fg(BASE)
                .bg(MINT)
                .add_modifier(Modifier::BOLD)
        } else {
            fg(MUTED).bg(BAR)
        };
        let tab = Rect::new(x, bar.y, w, 1);
        buf.set_style(tab, st);
        write(buf, theme::inset(tab, 1, 0), label, st);
        x = x.saturating_add(w + 1);
    }
    if x + 6 <= max_x {
        let pill = Rect::new(x, bar.y, 6, 1);
        let (tag, st) = if ctrl.locked {
            ("[LOCK]", bold(BASE).bg(AMBER))
        } else {
            ("[TOUR]", bold(TEAL).bg(BAR))
        };
        buf.set_style(pill, st);
        write(buf, pill, tag, st);
    }
    if bar.width >= 82 {
        let s = sep(ascii);
        let stats = format!(
            " {} IPS {s} {} CC {s} {} VECTORS ",
            grouped(ind.total as u128),
            ind.countries.len(),
            ind.families.len()
        );
        right(buf, bar, &stats, bold(CORAL).bg(BAR));
    }
}

pub(crate) const fn sep(ascii: bool) -> &'static str {
    if ascii { "|" } else { "·" }
}

pub(crate) fn clip_write(buf: &mut Buffer, area: Rect, text: &str, style: Style, ascii: bool) {
    if ascii {
        write(buf, area, &ascii_text(text), style);
    } else {
        theme::ellipsize(buf, area, text, style);
    }
}

fn render_all_sections(
    buf: &mut Buffer,
    body: Rect,
    ind: &Indicators,
    rot: &Rotation<'_>,
    ctrl: GlobalThreatCtrl,
    state: &SceneState,
) {
    if body.width >= 84 && body.height >= 22 {
        let top_h = (u32::from(body.height) * 56 / 100).max(12) as u16;
        let left_w = body.width / 2;
        let globe_r = Rect::new(body.x, body.y, left_w, top_h);
        let sep_x = body.x + left_w;
        draw_vsep(buf, sep_x, body.y, top_h, state.ascii);
        let map_r = Rect::new(
            sep_x + 1,
            body.y,
            body.width.saturating_sub(left_w + 1),
            top_h,
        );
        let hsep_y = body.y + top_h;
        draw_hsep(buf, body.x, hsep_y, body.width, state.ascii);
        let bot_r = Rect::new(
            body.x,
            hsep_y + 1,
            body.width,
            body.height.saturating_sub(top_h + 1),
        );
        globe::render_world_threat_grid(buf, globe_r, ind, state);
        country_map::render_country_map(buf, map_r, ind, rot, state);
        analysis::render_analysis_section(buf, bot_r, ind, ctrl.inspect_salt, state);
    } else if body.width >= 48 && body.height >= 12 {
        let top_h = (body.height * 58 / 100).max(7);
        let top_r = Rect::new(body.x, body.y, body.width, top_h);
        let bot_r = Rect::new(body.x, body.y + top_h, body.width, body.height - top_h);
        globe::render_world_threat_grid(buf, top_r, ind, state);
        analysis::render_analysis_section(buf, bot_r, ind, ctrl.inspect_salt, state);
    } else {
        compact_summary(buf, body, ind, rot, state.ascii);
    }
}

fn compact_summary(
    buf: &mut Buffer,
    body: Rect,
    ind: &Indicators,
    rot: &Rotation<'_>,
    ascii: bool,
) {
    let spec = atlas::cached(rot.focus);
    let hits = ind.countries.get(rot.focus).copied().unwrap_or(0);
    let s = sep(ascii);
    write(
        buf,
        row(body, 0),
        &format!("GLOBAL THREATS {s} {} IPS", grouped(ind.total as u128)),
        bold(CORAL),
    );
    if body.height >= 2 {
        write(
            buf,
            row(body, 1),
            &format!("LOCK {} ({}) {s} {hits} IPS", spec.name, spec.code),
            fg(MINT),
        );
    }
    if body.height >= 3 {
        write(
            buf,
            row(body, 2),
            &format!(
                "{} countries {s} {} vectors",
                ind.countries.len(),
                ind.families.len()
            ),
            fg(AMBER),
        );
    }
    if body.height >= 4
        && let Some(rec) = ind.records.first()
    {
        clip_write(
            buf,
            row(body, 3),
            &format!("{} {} AS{}", rec.ip, rec.top_threat, rec.asn),
            fg(TEAL),
            ascii,
        );
    }
}

fn draw_vsep(buf: &mut Buffer, x: u16, y0: u16, h: u16, ascii: bool) {
    let ch = if ascii { '|' } else { '│' };
    let st = fg(EDGE);
    for y in y0..y0.saturating_add(h) {
        buf[(x, y)].set_char(ch).set_style(st);
    }
}

fn draw_hsep(buf: &mut Buffer, x0: u16, y: u16, w: u16, ascii: bool) {
    let ch = if ascii { '-' } else { '─' };
    let st = fg(EDGE);
    for x in x0..x0.saturating_add(w) {
        buf[(x, y)].set_char(ch).set_style(st);
    }
}

fn grouped(n: u128) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn ascii_text(text: &str) -> std::borrow::Cow<'_, str> {
    if text.is_ascii() {
        text.into()
    } else {
        text.replace(|c: char| !c.is_ascii(), "?").into()
    }
}

#[derive(Clone, Copy)]
struct Target<'a> {
    spec: &'static atlas::CountrySpec,
    count: usize,
    record: Option<&'a ThreatIp>,
    region: usize,
}

impl Target<'_> {
    fn key(&self) -> u64 {
        let ip = self
            .record
            .map_or(0, |rec| atlas::ip_hash(&rec.ip, rec.asn));
        atlas::ip_hash(&self.spec.code, ip)
    }

    fn label(&self) -> &str {
        self.spec.regions[self.region].code
    }
}

// The same reservation drives the pixel projection, terminal fallback, socket
// and text. The compact ticker gets its own row outside the image slot.
struct ThreatPane<'a> {
    map: Rect,
    safe: Rect,
    dock: Option<PipLayout>,
    target: Option<Target<'a>>,
    effect: pip::LoadEffect,
    progress: f32,
    seed: u64,
    tick: u64,
    signature: u64,
}

type Pixel = (f32, f32);
type Dot = (f64, f64);

fn pixel((x, y): Dot) -> Pixel {
    ((x as f32).floor() + 0.5, (y as f32).floor() + 0.5)
}

impl<'a> ThreatPane<'a> {
    fn new(area: Rect, id: PipId, target: Option<Target<'a>>, state: &SceneState) -> Self {
        let mut map = Rect::new(area.x, area.y + 1, area.width, area.height - 1);
        let standalone = state.global_threat_ctrl.view != GlobalThreatView::All;
        let dock = pip::compute_right_dock(map, standalone);
        if dock.is_none() {
            map.height -= 1;
        }
        let key = target.as_ref().map_or(0, Target::key);
        let tick = state.tick;
        let seed = state.seed ^ key;
        let (effect, progress) = pip::acquire(id, key, tick, state.seed, state.demo);
        let safe = dock.map_or(map, |d| d.safe_map);
        let signature = sig_hash(&[
            950 + id as u64,
            seed,
            tick,
            u64::from(safe.width),
            u64::from(palette_hash(theme::pal())),
            effect as u64,
            u64::from(progress.to_bits()),
            target.map_or(0, |t| t.count as u64),
        ]);
        Self {
            map,
            safe,
            dock,
            target,
            effect,
            progress,
            seed,
            tick,
            signature,
        }
    }

    fn render(
        &self,
        buf: &mut Buffer,
        state: &SceneState,
        gpu: impl FnOnce(&mut PixelFb, usize) -> Option<Pixel>,
        fallback: impl FnOnce(&mut BrailleGrid) -> Option<Dot>,
    ) {
        let drawn = kitty::render_panel_raw(self.map, self.signature, |fb| {
            let (_, _, w, _) = pip::cell_rect_px(fb, self.map, self.safe);
            let tip = gpu(fb, w);
            fb.draw_hud_ticks(color_rgb(theme::pal().edge));
            self.card_gpu(fb, tip);
        });
        if drawn {
            holo::register_rect(self.map);
        } else {
            let tip =
                braille::with_braille(self.safe, buf, state.ascii, state.reduced_color, fallback);
            self.card_braille(buf, tip, state);
        }
        self.readout(buf, state.ascii);
    }

    fn card_gpu(&self, fb: &mut PixelFb, tip: Option<Pixel>) {
        let (Some(layout), Some(target)) = (&self.dock, self.target) else {
            return;
        };
        let accent = color_rgb(theme::pal().alert);
        pip::draw_pip_card_gpu(
            fb,
            self.map,
            layout,
            self.effect,
            self.progress,
            self.seed,
            self.tick,
            accent,
            |sub| country_map::cutout_gpu(sub, target, self.tick),
        );
        if let Some(target) = tip {
            let anchor = pip::pip_anchor_px(fb, self.map, layout, target.1);
            // Below 0.55 the shared acquisition animation jitters the reticle.
            // Keep the entire glitch on the card and the pointer on its pixel.
            pip::draw_cyber_pointer_gpu(
                fb,
                &pip::CyberPointer {
                    target,
                    anchor,
                    progress: 0.55 + 0.45 * self.progress,
                    accent,
                    seed: self.seed,
                    tick: self.tick,
                },
            );
        }
    }

    fn card_braille(&self, buf: &mut Buffer, tip: Option<Dot>, state: &SceneState) {
        let (Some(layout), Some(target)) = (&self.dock, self.target) else {
            return;
        };
        let pal = theme::pal();
        let (ascii, reduced) = (state.ascii, state.reduced_color);
        theme::fill(buf, layout.card, pal.base);
        theme::fill(buf, layout.bar, pal.bar);
        if let Some(point) = tip {
            let x = f64::from(layout.card.x - self.map.x) * 2.0 - 1.0;
            let y0 = f64::from(layout.viewport.y - self.map.y) * 4.0;
            let y1 = f64::from(layout.card.bottom() - self.map.y) * 4.0 - 2.0;
            braille::with_braille(self.map, buf, ascii, reduced, |g| {
                pip::draw_cyber_pointer_braille(g, point, (x, point.1.clamp(y0, y1)), pal.alert);
            });
        }
        braille::with_braille(layout.viewport, buf, ascii, reduced, |g| {
            country_map::cutout_braille(g, target, self.tick)
        });
        if self.progress < 1.0 {
            pip::draw_static_text(
                buf,
                layout.viewport,
                self.effect,
                self.progress,
                self.seed ^ self.tick,
                ascii,
                reduced,
            );
        }
    }

    fn readout(&self, buf: &mut Buffer, ascii: bool) {
        let pal = theme::pal();
        let foot = Rect::new(self.map.x, self.map.bottom(), self.map.width, 1);
        let Some(t) = self.target else {
            let status = self.dock.map_or(foot, |d| d.bar);
            pip::put_pal_text(buf, status, " SCANNING", pal.secondary, true, ascii);
            return;
        };
        let Some(layout) = self.dock else {
            let ip = t.record.map_or("", |r| r.ip.as_str());
            let text = format!(" {} {}  {} IPS  {ip}", t.spec.code, t.label(), t.count);
            pip::put_pal_text(buf, foot, &ascii_text(&text), pal.warn, true, ascii);
            return;
        };
        let bar = theme::inset(layout.bar, 1, 0);
        let status = if self.progress < 1.0 {
            self.effect.status()
        } else {
            "LOCK"
        };
        pip::put_pal_text(buf, bar, &t.spec.code, pal.alert, true, ascii);
        pip::put_pal_right(buf, bar, status, pal.primary, true, ascii);
        t.telemetry(buf, layout.telem, ascii);
    }
}

impl Target<'_> {
    fn telemetry(self, buf: &mut Buffer, area: Rect, ascii: bool) {
        let pal = theme::pal();
        let info = theme::inset(area, 1, 0);
        pip::put_pal_text(buf, row(info, 0), self.label(), pal.primary, true, ascii);
        let count = format!("{} IP", self.count);
        if self.label().len() + count.len() < usize::from(info.width) {
            pip::put_pal_right(buf, row(info, 0), &count, pal.warn, false, ascii);
        }
        let Some(rec) = self.record else {
            pip::put_pal_text(buf, row(info, 1), "COUNTRY TOTAL", pal.muted, false, ascii);
            pip::put_pal_text(buf, row(info, 2), &count, pal.text, true, ascii);
            return;
        };
        let ip = row(area, 1);
        pip::put_pal_text(buf, ip, &ascii_text(&rec.ip), pal.text, true, ascii);
        let vector = if ascii {
            ascii_text(&rec.top_threat)
        } else {
            rec.top_threat.as_str().into()
        };
        pip::put_pal_text(buf, row(info, 2), &vector, pal.alert, true, ascii);
        pip::put_pal_text(
            buf,
            row(info, 3),
            &format!("AS{}", rec.asn),
            pal.secondary,
            false,
            ascii,
        );
        pip::put_pal_text(
            buf,
            row(info, 4),
            &format!("{} SENSORS", rec.sensors),
            pal.muted,
            false,
            ascii,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Snapshot;

    #[test]
    fn global_threats_renders_all_views_and_sizes_safely() {
        let mut snap = Snapshot::default();
        crate::demo::threats(&mut snap);
        let report = snap.threats.as_ref().unwrap();
        let snapshots = std::collections::BTreeMap::new();
        for view in GlobalThreatView::ALL {
            for (w, h, ascii) in [
                (1, 1, false),
                (30, 8, true),
                (84, 25, true),
                (120, 36, true),
                (120, 36, false),
                (188, 46, false),
            ] {
                crate::holo::kitty::suppress_frame();
                let area = Rect::new(0, 0, w, h);
                let mut buf = Buffer::empty(area);
                let state = SceneState {
                    tick: 120,
                    clock: 1_791_072_000,
                    seed: 42,
                    rotation: 0,
                    tracking: None,
                    telemetry_page: Default::default(),
                    telemetry_ctrl: Default::default(),
                    audio: None,
                    signals: None,
                    probe: None,
                    observer: ("San Francisco", 37.77, -122.42),
                    demo: true,
                    mesh: Default::default(),
                    camera: Default::default(),
                    scope_mode: Default::default(),
                    plasma_mode: Default::default(),
                    plasma_salt: 0,
                    starfield_mode: Default::default(),
                    starfield_salt: 0,
                    matrix_mode: Default::default(),
                    matrix_salt: 0,
                    air_projection: Default::default(),
                    opsec_ctrl: Default::default(),
                    global_threat_ctrl: GlobalThreatCtrl {
                        view,
                        ..Default::default()
                    },
                    seismic_ctrl: Default::default(),
                    radar_ctrl: Default::default(),
                    aurora_ctrl: Default::default(),
                    accent: MINT,
                    ascii,
                    reduced_color: false,
                    reactive: false,
                    snapshots: &snapshots,
                };
                render(&mut buf, area, report, &state);
                if view == GlobalThreatView::All && w == 84 {
                    let titles: String = buf.content[w as usize..2 * w as usize]
                        .iter()
                        .map(|c| c.symbol())
                        .collect();
                    assert!(titles.contains("WORLD THREAT GRID"));
                    assert!(titles.contains("GEO-RELIEF"));
                }
                if ascii {
                    assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
                }
            }
        }
    }

    #[test]
    fn pip_telemetry_uses_the_active_palette_and_ascii_safe_feed_text() {
        assert_eq!(GlobalThreatView::Country.label(), "Geo-Relief");
        let area = Rect::new(2, 1, 20, 4);
        let record = ThreatIp {
            ip: "192.0.2.1".into(),
            top_threat: "tést".into(),
            ..Default::default()
        };
        let t = Target {
            spec: atlas::cached("DE"),
            count: 100,
            region: 0,
            record: Some(&record),
        };
        for id in crate::palette::ThemeId::ALL {
            let pal = id.palette();
            let mut buf = Buffer::empty(area);
            theme::with_palette(pal, || t.telemetry(&mut buf, area, true));
            assert_eq!(buf[(3, 1)].fg, pal.primary);
            assert_eq!(buf[(3, 3)].fg, pal.alert);
            assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
        }
    }

    #[test]
    fn country_rotation_cycles_through_multiple_countries() {
        let mut snap = Snapshot::default();
        crate::demo::threats(&mut snap);
        let ind = snap.threats.as_ref().unwrap().indicators.as_ref().unwrap();
        let ctrl = GlobalThreatCtrl::default();
        let a = country_rotation(ind, ctrl, 10);
        let b = country_rotation(ind, ctrl, COUNTRY_DWELL + 10);
        let c = country_rotation(ind, ctrl, COUNTRY_DWELL * 2 + 10);
        assert_ne!(a.focus, b.focus);
        assert_ne!(b.focus, c.focus);
    }
}
