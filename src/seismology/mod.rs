//! Seismology & Tectonic Observatory channel.
//! Categories: Global Earthquakes, Active Volcanoes, Underwater Volcanoes, Tectonic Plate Shifts.
mod globe;
mod hud;
mod pip_gfx;
pub mod plates;

use crate::{
    holo::{
        self, braille, color_rgb,
        fb::PixelFb,
        kitty, palette_hash,
        pip::{self, PipId, PipLayout},
        sig_hash,
    },
    model::{SeismicEvent, SeismicKind, SeismicReport},
    scenes::SceneState,
    theme::{self, row},
};
use globe::{CamPose, Dot, Pixel, RenderCtx};
use ratatui::{buffer::Buffer, layout::Rect};

const TOUR_DWELL: u64 = 135; // ~4.5s per target @ 30fps
const SLEW_TICKS: f64 = 36.0; // smooth 1.2s camera slew between targets

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SeismicView {
    #[default]
    All,
    Quakes,
    Volcanoes,
    Submarine,
    Plates,
}

impl SeismicView {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Quakes,
        Self::Volcanoes,
        Self::Submarine,
        Self::Plates,
    ];

    pub const fn index(self) -> u8 {
        match self {
            Self::All => 0,
            Self::Quakes => 1,
            Self::Volcanoes => 2,
            Self::Submarine => 3,
            Self::Plates => 4,
        }
    }

    pub const fn from_index(i: u8) -> Self {
        match i % 5 {
            0 => Self::All,
            1 => Self::Quakes,
            2 => Self::Volcanoes,
            3 => Self::Submarine,
            _ => Self::Plates,
        }
    }

    pub const fn next(self) -> Self {
        Self::from_index(self.index() + 1)
    }

    pub const fn prev(self) -> Self {
        Self::from_index(self.index() + 4)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Quakes => "QUAKES",
            Self::Volcanoes => "VOLCANO",
            Self::Submarine => "SUBSEA",
            Self::Plates => "PLATES",
        }
    }

    const fn matches_kind(self, kind: SeismicKind) -> bool {
        match self {
            Self::All => true,
            Self::Quakes => matches!(kind, SeismicKind::Earthquake),
            Self::Volcanoes => matches!(kind, SeismicKind::Volcano),
            Self::Submarine => matches!(kind, SeismicKind::SubmarineVolcano),
            Self::Plates => matches!(kind, SeismicKind::PlateShift),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SeismicCtrl {
    pub view: SeismicView,
    pub cursor: usize,
    pub pinned_id: Option<u64>,
    pub locked: bool,
    pub zoom_step: i8,
}

impl SeismicCtrl {
    pub fn zoom_factor(self) -> f64 {
        match self.zoom_step {
            i8::MIN..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            2 => 1.8,
            _ => 2.35,
        }
    }

    pub fn pin_event(&mut self, events: &[&SeismicEvent], idx: usize) {
        if let Some(ev) = events.get(idx) {
            self.cursor = idx;
            self.pinned_id = event_identity(ev);
            self.locked = true;
        }
    }

    pub fn resolved_index(self, events: &[&SeismicEvent], tick: u64) -> usize {
        self.resolve(
            events.len(),
            |i| events[i],
            |id| events.iter().position(|ev| event_identity(ev) == Some(id)),
            tick,
        )
    }

    fn resolve<'a>(
        self,
        len: usize,
        at: impl FnOnce(usize) -> &'a SeismicEvent,
        find: impl FnOnce(u64) -> Option<usize>,
        tick: u64,
    ) -> usize {
        if len == 0 {
            return 0;
        }
        if self.locked {
            let cur = self.cursor % len;
            if let Some(id) = self.pinned_id {
                if event_identity(at(cur)) == Some(id) {
                    return cur;
                }
                if let Some(found) = find(id) {
                    return found;
                }
            }
            cur
        } else {
            ((tick / TOUR_DWELL) as usize + self.cursor) % len
        }
    }
}

pub fn event_identity(ev: &SeismicEvent) -> Option<u64> {
    let src = if !ev.id.is_empty() {
        ev.id.as_bytes()
    } else if !ev.name.is_empty() {
        ev.name.as_bytes()
    } else {
        return None;
    };
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in src {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Some(h)
}

pub fn tour_pill_rect(
    area: Rect,
    report: Option<&SeismicReport>,
    ctrl: SeismicCtrl,
    tick: u64,
    ascii: bool,
) -> Rect {
    if area.height < 16 || area.width < 56 {
        return Rect::default();
    }
    let filtered = EventView::new(report, ctrl.view);
    let (active, _) = select_target(filtered, ctrl, tick);
    hud::sub_header_tour_rect(row(area, 1), ctrl, active, ctrl.zoom_factor(), ascii)
}

pub fn pick_event_at(
    col: u16,
    row_y: u16,
    area: Rect,
    report: Option<&SeismicReport>,
    state: &SceneState,
) -> Option<usize> {
    if area.height < 3 || area.width < 10 {
        return None;
    }
    let ctrl = state.seismic_ctrl;
    let filtered = EventView::new(report, ctrl.view);
    if filtered.is_empty() {
        return None;
    }
    let (active, prev_ev) = select_target(filtered, ctrl, state.tick);
    let cam = compute_camera(active, prev_ev, ctrl, state);
    let show_sub = area.height >= 16 && area.width >= 56;
    let top_y = area.y + 1 + u16::from(show_sub);
    let map_h = area.bottom().saturating_sub(top_y);
    if map_h < 2 {
        return None;
    }
    let mut map = Rect::new(area.x, top_y, area.width, map_h);
    let dock = pip::compute_right_dock(map, true);
    if dock.is_none() && map.height > 2 {
        map.height -= 1;
    }
    let safe = dock.map_or(map, |d| d.safe_map);
    if col < safe.x || col >= safe.right() || row_y < safe.y || row_y >= safe.bottom() {
        return None;
    }
    let g = globe::build_globe(
        f64::from(safe.width) * 2.0,
        f64::from(map.height) * 4.0,
        cam,
    );
    let mut best: Option<(usize, f64)> = None;
    for (idx, ev) in filtered.iter().enumerate() {
        let v = crate::orbit::direction(ev.lat, ev.lon);
        if crate::orbit::dot(v, g.front) < -0.05 {
            continue;
        }
        let Some((px, py)) = g.project(v) else {
            continue;
        };
        let d = (f64::from(safe.x) + px / 2.0 - f64::from(col))
            .hypot(f64::from(map.y) + py / 4.0 - f64::from(row_y));
        if d <= 5.0 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((idx, d));
        }
    }
    best.map(|(i, _)| i)
}

pub fn tab_rects(area: Rect, _active: SeismicView) -> [(Rect, u8); 5] {
    let mut out = [(Rect::default(), 0); 5];
    if area.height < 2 || area.width < 16 {
        return out;
    }
    let bar = row(area, 0);
    let mut x = bar.x + 1;
    for (idx, view) in SeismicView::ALL.iter().enumerate() {
        let w = (view.label().len() as u16) + 2;
        if x + w <= bar.right() {
            out[idx] = (Rect::new(x, bar.y, w, 1), idx as u8);
        }
        x = x.saturating_add(w + 1);
    }
    out
}

pub fn render(buf: &mut Buffer, rect: Rect, report: Option<&SeismicReport>, state: &SceneState) {
    if rect.is_empty() {
        return;
    }
    let ctrl = state.seismic_ctrl;
    hud::draw_top_bar(buf, rect, report, ctrl, state.ascii, state.reduced_color);
    if rect.height < 3 || rect.width < 10 {
        return;
    }
    let filtered = EventView::new(report, ctrl.view);
    let (active, prev_ev) = select_target(filtered, ctrl, state.tick);
    let cam = compute_camera(active, prev_ev, ctrl, state);
    let show_sub = rect.height >= 16 && rect.width >= 56;
    if show_sub {
        hud::draw_sub_header(
            buf,
            row(rect, 1),
            ctrl,
            active,
            cam.zoom,
            state.ascii,
            state.reduced_color,
        );
    }
    let top_y = rect.y + 1 + u16::from(show_sub);
    let map_h = rect.bottom().saturating_sub(top_y);
    if map_h < 2 {
        return;
    }
    let raw_map = Rect::new(rect.x, top_y, rect.width, map_h);
    let pane = SeismicPane::new(raw_map, active, cam, ctrl, state);
    let ctx = RenderCtx {
        view: ctrl.view,
        events: filtered,
        active,
        cam,
        tick: state.tick,
    };
    pane.render(buf, state, &ctx, empty_status(report, ctrl.view));
}

/// Borrow the full or category-grouped portion of a seismic report. Older
/// snapshots or synthetic fixtures can be interleaved; those preserve input
/// order through a filtered iterator rather than an allocated index list.
#[derive(Clone, Copy)]
pub(super) struct EventView<'a> {
    span: &'a [SeismicEvent],
    filter: SeismicView,
    len: usize,
}

impl<'a> EventView<'a> {
    fn new(report: Option<&'a SeismicReport>, view: SeismicView) -> Self {
        let events = report.map_or(&[][..], |r| r.events.as_slice());
        if view == SeismicView::All {
            return Self::all(events);
        }
        let matches = |ev: &SeismicEvent| view.matches_kind(ev.kind);
        let Some(first) = events.iter().position(matches) else {
            return Self::all(&[]);
        };
        let last = events.iter().rposition(matches).unwrap_or(first);
        let span = &events[first..=last];
        let len = span.iter().filter(|ev| matches(ev)).count();
        if len == span.len() {
            Self::all(span)
        } else {
            Self {
                span,
                filter: view,
                len,
            }
        }
    }

    fn all(span: &'a [SeismicEvent]) -> Self {
        Self {
            span,
            filter: SeismicView::All,
            len: span.len(),
        }
    }

    fn is_empty(self) -> bool {
        self.len == 0
    }

    fn at(self, index: usize) -> &'a SeismicEvent {
        if self.filter == SeismicView::All {
            &self.span[index]
        } else {
            self.iter().nth(index).expect("validated event index")
        }
    }

    pub(super) fn iter(self) -> impl Iterator<Item = &'a SeismicEvent> {
        let (direct, mixed) = if self.filter == SeismicView::All {
            (self.span, &[][..])
        } else {
            (&[][..], self.span)
        };
        direct.iter().chain(
            mixed
                .iter()
                .filter(move |ev| self.filter.matches_kind(ev.kind)),
        )
    }
}

pub fn filtered_events(report: Option<&SeismicReport>, view: SeismicView) -> Vec<&SeismicEvent> {
    EventView::new(report, view).iter().collect()
}

fn empty_status(report: Option<&SeismicReport>, view: SeismicView) -> &'static str {
    let Some(report) = report else {
        return "NO SOURCE SNAPSHOT";
    };
    coverage_status(report.coverage.as_ref(), view)
}

fn select_target<'a>(
    events: EventView<'a>,
    ctrl: SeismicCtrl,
    tick: u64,
) -> (Option<&'a SeismicEvent>, Option<&'a SeismicEvent>) {
    let len = events.len;
    if len == 0 {
        return (None, None);
    }
    if ctrl.locked {
        let cur = events.at(ctrl.resolve(
            len,
            |i| events.at(i),
            |id| events.iter().position(|ev| event_identity(ev) == Some(id)),
            tick,
        ));
        return (Some(cur), Some(cur));
    }
    let slot = (tick / TOUR_DWELL) as usize;
    let cur_idx = (slot + ctrl.cursor) % len;
    let prev_idx = (slot.saturating_add(len - 1) + ctrl.cursor) % len;
    (Some(events.at(cur_idx)), Some(events.at(prev_idx)))
}

fn coverage_status(
    coverage: Option<&crate::model::SeismicCoverage>,
    view: SeismicView,
) -> &'static str {
    let Some(c) = coverage else {
        return "NO MATCHES IN SNAPSHOT";
    };
    if view == SeismicView::Volcanoes {
        return volcano_feed_status(c);
    }
    if view == SeismicView::Quakes || view == SeismicView::Plates {
        return quake_feed_status(c);
    }
    "NO MATCHES IN SNAPSHOT"
}

fn quake_feed_status(c: &crate::model::SeismicCoverage) -> &'static str {
    if c.quake_week || c.quake_day {
        "NO MATCHES IN SNAPSHOT"
    } else {
        "QUAKE FEEDS UNAVAILABLE"
    }
}

fn volcano_feed_status(c: &crate::model::SeismicCoverage) -> &'static str {
    if c.eonet || c.hans || c.gdacs {
        "NO MATCHES IN SNAPSHOT"
    } else {
        "VOLCANO FEEDS UNAVAILABLE"
    }
}

fn wrap_lon(deg: f64) -> f64 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

fn smoothstep5(u: f64) -> f64 {
    let t = u.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn compute_camera(
    active: Option<&SeismicEvent>,
    prev_ev: Option<&SeismicEvent>,
    ctrl: SeismicCtrl,
    state: &SceneState,
) -> CamPose {
    let tick = state.tick;
    let (base_lat, base_lon) = match active {
        None => (
            15.0 + 12.0 * (tick as f64 * 0.007).sin(),
            wrap_lon(140.0 + (tick % 10_800) as f64 * 0.35),
        ),
        Some(cur) if ctrl.locked => (
            cur.lat + 1.8 * (tick as f64 * 0.009).cos(),
            wrap_lon(cur.lon + 4.0 * (tick as f64 * 0.012).sin()),
        ),
        Some(cur) => tour_camera_angles(cur, prev_ev.unwrap_or(cur), tick),
    };
    let lat = (base_lat + f64::from(state.camera.pitch_off).to_degrees()).clamp(-82.0, 82.0);
    let lon = wrap_lon(base_lon - f64::from(state.camera.yaw_off).to_degrees());
    let zoom = (ctrl.zoom_factor() * f64::from(state.camera.zoom)).clamp(0.65, 2.5);
    CamPose { lat, lon, zoom }
}

fn tour_camera_angles(cur: &SeismicEvent, prev: &SeismicEvent, tick: u64) -> (f64, f64) {
    let phase = (tick % TOUR_DWELL) as f64;
    let drift_lon = (phase / TOUR_DWELL as f64 - 0.5) * 14.0;
    let lat_bob = 2.4 * (tick as f64 * 0.012).sin();
    let end_lon = wrap_lon(cur.lon + drift_lon);
    if tick < TOUR_DWELL || phase >= SLEW_TICKS {
        return (cur.lat + lat_bob, end_lon);
    }
    let t = smoothstep5(phase / SLEW_TICKS);
    let start_lon = wrap_lon(prev.lon + 7.0);
    let d_lon = wrap_lon(end_lon - start_lon);
    let lat = prev.lat + (cur.lat - prev.lat) * t + lat_bob;
    let lon = wrap_lon(start_lon + d_lon * t);
    (lat, lon)
}

struct SeismicPane<'a> {
    map: Rect,
    safe: Rect,
    dock: Option<PipLayout>,
    active: Option<&'a SeismicEvent>,
    ctrl: SeismicCtrl,
    effect: pip::LoadEffect,
    progress: f32,
    seed: u64,
    tick: u64,
    signature: u64,
}

impl<'a> SeismicPane<'a> {
    fn new(
        raw_map: Rect,
        active: Option<&'a SeismicEvent>,
        cam: CamPose,
        ctrl: SeismicCtrl,
        state: &SceneState,
    ) -> Self {
        let mut map = raw_map;
        let dock = active.and_then(|_| pip::compute_right_dock(map, true));
        if dock.is_none() && map.height > 2 {
            map.height -= 1;
        }
        let key = active.map_or(0, globe::event_hash);
        let tick = state.tick;
        let seed = state.seed ^ key;
        let (effect, progress) = pip::acquire(PipId::Seismology, key, tick, state.seed, state.demo);
        let safe = dock.map_or(map, |d| d.safe_map);
        let signature = sig_hash(&[
            960 + u64::from(ctrl.view.index()),
            seed,
            tick,
            u64::from(safe.width),
            u64::from(map.height),
            u64::from(palette_hash(theme::pal())),
            effect as u64,
            u64::from(progress.to_bits()),
            (cam.lat * 100.0).round() as i64 as u64,
            (cam.lon * 100.0).round() as i64 as u64,
            (cam.zoom * 100.0).round() as u64,
        ]);
        Self {
            map,
            safe,
            dock,
            active,
            ctrl,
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
        ctx: &RenderCtx<'_>,
        empty: &'static str,
    ) {
        let drawn = kitty::render_panel_raw(self.map, self.signature, |fb| {
            let (_, _, safe_w, _) = pip::cell_rect_px(fb, self.map, self.safe);
            let tip = globe::render_gpu(fb, safe_w.max(16), ctx);
            fb.draw_hud_ticks(color_rgb(theme::pal().edge));
            self.card_gpu(fb, tip);
        });
        if drawn {
            holo::register_rect(self.map);
        } else {
            let tip =
                braille::with_braille(self.safe, buf, state.ascii, state.reduced_color, |grid| {
                    globe::render_braille(grid, ctx)
                });
            self.card_braille(buf, tip, state);
        }
        hud::draw_pip_or_footer(
            buf,
            self.map,
            self.dock,
            self.active,
            empty,
            self.ctrl,
            self.effect,
            self.progress,
            state.ascii,
            state.reduced_color,
        );
    }

    fn card_gpu(&self, fb: &mut PixelFb, tip: Option<Pixel>) {
        let (Some(layout), Some(ev)) = (&self.dock, self.active) else {
            return;
        };
        let accent = globe::event_accent_rgb(ev, theme::pal());
        pip::draw_pip_card_gpu(
            fb,
            self.map,
            layout,
            self.effect,
            self.progress,
            self.seed,
            self.tick,
            accent,
            |sub| pip_gfx::render_gpu(sub, ev, self.tick),
        );
        if let Some(target) = tip {
            let anchor = pip::pip_anchor_px(fb, self.map, layout, target.1);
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
        let (Some(layout), Some(ev)) = (&self.dock, self.active) else {
            return;
        };
        let pal = theme::pal();
        let (ascii, reduced) = (state.ascii, state.reduced_color);
        if !reduced {
            theme::fill(buf, layout.card, pal.base);
            theme::fill(buf, layout.bar, pal.bar);
        }
        if let Some(pt) = tip {
            let x = f64::from(layout.card.x.saturating_sub(self.map.x)) * 2.0 - 1.0;
            let y0 = f64::from(layout.viewport.y.saturating_sub(self.map.y)) * 4.0;
            let y1 = f64::from(layout.card.bottom().saturating_sub(self.map.y)) * 4.0 - 2.0;
            let ink = globe::event_braille_color(ev);
            braille::with_braille(self.map, buf, ascii, reduced, |g| {
                pip::draw_cyber_pointer_braille(g, pt, (x, pt.1.clamp(y0, y1)), ink);
            });
        }
        braille::with_braille(layout.viewport, buf, ascii, reduced, |g| {
            pip_gfx::render_braille(g, ev, self.tick);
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{palette::ThemeId, theme::MINT};
    use std::collections::BTreeMap;

    fn sample_report() -> SeismicReport {
        let events = vec![
            SeismicEvent {
                id: "eq-honshu".into(),
                kind: SeismicKind::Earthquake,
                name: "Honshu Trench M7.1".into(),
                region: "Off East Coast of Honshu, Japan".into(),
                lat: 38.2,
                lon: 142.4,
                magnitude: 7.1,
                depth_km: 28.0,
                plate: "PA-OK SUB".into(),
                slip_mm_yr: 84.0,
                alert: "RED".into(),
                tsunami: true,
                detail: "Megathrust rupture — tsunami watch".into(),
                observed: 1_791_072_000,
                source: "USGS".into(),
            },
            SeismicEvent {
                id: "eq-tonga".into(),
                kind: SeismicKind::Earthquake,
                name: "Tonga Deep Slab M6.2".into(),
                region: "Fiji-Tonga Subduction Zone".into(),
                lat: -20.5,
                lon: -175.2,
                magnitude: 6.2,
                depth_km: 410.0,
                plate: "PA-AU SUB".into(),
                slip_mm_yr: 92.0,
                alert: "ORANGE".into(),
                tsunami: false,
                detail: "Deep Benioff mantle tremor".into(),
                observed: 1_791_071_500,
                source: "USGS".into(),
            },
            SeismicEvent {
                id: "vol-klyuch".into(),
                kind: SeismicKind::Volcano,
                name: "Klyuchevskoy".into(),
                region: "Kamchatka Peninsula".into(),
                lat: 56.06,
                lon: 160.64,
                magnitude: 4.0,
                depth_km: 4.8,
                plate: "PA-OK SUB".into(),
                slip_mm_yr: 78.0,
                alert: "RED".into(),
                tsunami: false,
                detail: "Ash plume FL280 · thermal anomaly".into(),
                observed: 1_791_071_200,
                source: "GVP".into(),
            },
            SeismicEvent {
                id: "vol-etna".into(),
                kind: SeismicKind::Volcano,
                name: "Mt. Etna (Étná)".into(),
                region: "Sicily, Italy".into(),
                lat: 37.75,
                lon: 14.99,
                magnitude: 2.0,
                depth_km: 3.3,
                plate: "AF-EU SUB".into(),
                slip_mm_yr: 18.0,
                alert: "ORANGE".into(),
                tsunami: false,
                detail: "Strombolian SE crater lava fountaining".into(),
                observed: 1_791_071_000,
                source: "INGV".into(),
            },
            SeismicEvent {
                id: "sub-axial".into(),
                kind: SeismicKind::SubmarineVolcano,
                name: "Axial Seamount".into(),
                region: "Juan de Fuca Ridge".into(),
                lat: 45.95,
                lon: -130.0,
                magnitude: 3.2,
                depth_km: 1.5,
                plate: "JF-PA DIV".into(),
                slip_mm_yr: 56.0,
                alert: "SWARM".into(),
                tsunami: false,
                detail: "Hydrothermal inflation + 420 quakes/day".into(),
                observed: 1_791_070_800,
                source: "OOI".into(),
            },
            SeismicEvent {
                id: "sub-kolumbo".into(),
                kind: SeismicKind::SubmarineVolcano,
                name: "Kolumbo Caldera".into(),
                region: "Aegean Sea".into(),
                lat: 36.52,
                lon: 25.49,
                magnitude: 2.1,
                depth_km: 0.5,
                plate: "AF-AE SUB".into(),
                slip_mm_yr: 35.0,
                alert: "ADVISORY".into(),
                tsunami: false,
                detail: "Abyssal CO2 vent degassing".into(),
                observed: 1_791_070_400,
                source: "NOAA".into(),
            },
            SeismicEvent {
                id: "plt-nankai".into(),
                kind: SeismicKind::PlateShift,
                name: "Philippine Sea Convergence".into(),
                region: "Nankai-Ryukyu Trench".into(),
                lat: 32.1,
                lon: 134.8,
                magnitude: 5.8,
                depth_km: 18.0,
                plate: "PH-EU SUB".into(),
                slip_mm_yr: 68.0,
                alert: "ELEVATED".into(),
                tsunami: false,
                detail: "Slow-slip megathrust strain loading".into(),
                observed: 1_791_070_100,
                source: "PB2002".into(),
            },
            SeismicEvent {
                id: "plt-mar".into(),
                kind: SeismicKind::PlateShift,
                name: "Mid-Atlantic Rift".into(),
                region: "Reykjanes Spreading Ridge".into(),
                lat: 63.8,
                lon: -22.4,
                magnitude: 4.5,
                depth_km: 6.0,
                plate: "NA-EU DIV".into(),
                slip_mm_yr: 23.0,
                alert: "ACTIVE".into(),
                tsunami: false,
                detail: "Divergent dike intrusion spreading".into(),
                observed: 1_791_069_900,
                source: "PB2002".into(),
            },
            SeismicEvent {
                id: "plt-saf".into(),
                kind: SeismicKind::PlateShift,
                name: "San Andreas Shear".into(),
                region: "Central California".into(),
                lat: 35.9,
                lon: -120.4,
                magnitude: 4.9,
                depth_km: 10.0,
                plate: "PA-NA TRF".into(),
                slip_mm_yr: 48.0,
                alert: "WATCH".into(),
                tsunami: false,
                detail: "Right-lateral strike-slip creep".into(),
                observed: 1_791_069_500,
                source: "PB2002".into(),
            },
        ];
        SeismicReport {
            coverage: None,
            quake_count: 2,
            volcano_count: 2,
            submarine_count: 2,
            plate_shift_count: 3,
            max_magnitude: 7.1,
            tsunami_alerts: 1,
            events,
        }
    }

    fn make_state<'a>(
        ctrl: SeismicCtrl,
        tick: u64,
        ascii: bool,
        reduced_color: bool,
        snapshots: &'a BTreeMap<String, crate::model::Snapshot>,
    ) -> SceneState<'a> {
        SceneState {
            tick,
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
            global_threat_ctrl: Default::default(),
            seismic_ctrl: ctrl,
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
            accent: MINT,
            ascii,
            reduced_color,
            reactive: false,
            snapshots,
        }
    }

    #[test]
    fn renders_all_views_sizes_ascii_and_reduced_color_without_panic() {
        let rep = sample_report();
        let snaps = BTreeMap::new();
        for view in SeismicView::ALL {
            for (w, h, ascii, reduced) in [
                (1, 1, false, false),
                (12, 4, true, false),
                (20, 8, false, true),
                (40, 14, false, false),
                (40, 14, true, true),
                (80, 24, true, false),
                (160, 48, false, false),
            ] {
                crate::holo::kitty::suppress_frame();
                let area = Rect::new(0, 0, w, h);
                let mut buf = Buffer::empty(area);
                let ctrl = SeismicCtrl {
                    view,
                    cursor: 0,
                    pinned_id: None,
                    locked: w == 80,
                    zoom_step: 0,
                };
                let state = make_state(ctrl, 64, ascii, reduced, &snaps);
                render(&mut buf, area, Some(&rep), &state);
                if ascii {
                    assert!(
                        buf.content.iter().all(|c| c.symbol().is_ascii()),
                        "non-ascii cell in view={view:?} size={w}x{h}"
                    );
                }
            }
        }
    }

    #[test]
    fn renders_empty_or_missing_report_gracefully() {
        let snaps = BTreeMap::new();
        let empty = SeismicReport::default();
        for rep in [None, Some(&empty)] {
            crate::holo::kitty::suppress_frame();
            let area = Rect::new(0, 0, 120, 36);
            let mut buf = Buffer::empty(area);
            let state = make_state(SeismicCtrl::default(), 90, false, false, &snaps);
            render(&mut buf, area, rep, &state);
        }
    }

    #[test]
    fn borrowed_event_views_preserve_order_and_tour_selection() {
        let grouped = sample_report();
        let mut mixed = grouped.clone();
        mixed.events.swap(1, 4);
        for report in [&grouped, &mixed] {
            let all = EventView::new(Some(report), SeismicView::All);
            assert_eq!(all.span.as_ptr(), report.events.as_ptr());
            for view in SeismicView::ALL {
                let events = EventView::new(Some(report), view);
                let expected: Vec<_> = report
                    .events
                    .iter()
                    .filter(|ev| view.matches_kind(ev.kind))
                    .collect();
                assert_eq!(events.len, expected.len());
                for (i, (actual, baseline)) in events.iter().zip(&expected).enumerate() {
                    assert!(std::ptr::eq(actual, *baseline));
                    assert!(std::ptr::eq(events.at(i), *baseline));
                }
                if expected.is_empty() {
                    continue;
                }
                for locked in [false, true] {
                    let ctrl = SeismicCtrl {
                        view,
                        locked,
                        pinned_id: event_identity(expected[expected.len() - 1]),
                        ..Default::default()
                    };
                    let tick = 2 * TOUR_DWELL;
                    let (active, _) = select_target(events, ctrl, tick);
                    assert!(std::ptr::eq(
                        active.unwrap(),
                        expected[ctrl.resolved_index(&expected, tick)]
                    ));
                }
            }
        }
        assert_eq!(
            EventView::new(Some(&grouped), SeismicView::Quakes).filter,
            SeismicView::All
        );
        assert_eq!(
            EventView::new(Some(&mixed), SeismicView::Quakes).filter,
            SeismicView::Quakes
        );
    }

    #[test]
    fn quakes_view_does_not_tour_unrelated_events_when_empty() {
        let snaps = BTreeMap::new();
        for (received, banner) in [
            (true, "NO MATCHES IN SNAPSHOT"),
            (false, "QUAKE FEEDS UNAVAILABLE"),
        ] {
            let ctrl = SeismicCtrl {
                view: SeismicView::Quakes,
                ..Default::default()
            };
            let report = SeismicReport {
                coverage: Some(crate::model::SeismicCoverage {
                    quake_week: received,
                    hans: true,
                    ..Default::default()
                }),
                events: vec![SeismicEvent {
                    kind: SeismicKind::Volcano,
                    name: "UNRELATED VOLCANO".into(),
                    ..Default::default()
                }],
                volcano_count: 1,
                ..Default::default()
            };
            assert!(filtered_events(Some(&report), ctrl.view).is_empty());
            assert_eq!(filtered_events(Some(&report), SeismicView::All).len(), 1);
            for (w, h) in [(42, 16), (80, 24), (120, 36)] {
                crate::holo::kitty::suppress_frame();
                let area = Rect::new(0, 0, w, h);
                let mut buf = Buffer::empty(area);
                let state = make_state(ctrl, 90, true, false, &snaps);
                render(&mut buf, area, Some(&report), &state);
                let text: String = buf.content.iter().map(|cell| cell.symbol()).collect();
                assert!(text.contains(banner), "missing {banner} at {w}×{h}");
                assert!(!text.contains("UNRELATED VOLCANO"));
                assert!(!text.contains("[TOUR]"));
                assert!(tour_pill_rect(area, Some(&report), ctrl, 90, true).is_empty());
                assert!(pick_event_at(w / 2, h / 2, area, Some(&report), &state).is_none());
            }
        }
    }

    #[test]
    fn all_four_pip_gpu_visualizers_and_all_five_themes_render_cleanly() {
        let rep = sample_report();
        let mut fb = PixelFb::default();
        for theme_id in ThemeId::ALL {
            theme::with_palette(theme_id.palette(), || {
                for ev in &rep.events {
                    fb.resize_fill_bg(240, 150, color_rgb(theme::pal().panel));
                    pip_gfx::render_gpu(&mut fb, ev, 72);
                    assert!(fb.rgba.iter().any(|&b| b != 0));
                }
            });
        }
    }

    #[test]
    fn globe_gpu_pipeline_is_deterministic_and_projects_active_target() {
        let rep = sample_report();
        let snaps = BTreeMap::new();
        let ctrl = SeismicCtrl {
            view: SeismicView::All,
            cursor: 0,
            pinned_id: None,
            locked: true,
            zoom_step: 0,
        };
        let state = make_state(ctrl, 120, false, false, &snaps);
        let filtered = EventView::new(Some(&rep), ctrl.view);
        let (active, prev) = select_target(filtered, ctrl, state.tick);
        let cam = compute_camera(active, prev, ctrl, &state);
        let ctx = RenderCtx {
            view: ctrl.view,
            events: filtered,
            active,
            cam,
            tick: state.tick,
        };
        let mut fb_a = PixelFb::default();
        let mut fb_b = PixelFb::default();
        fb_a.resize_clear(900, 560);
        fb_b.resize_clear(900, 560);
        let tip_a = globe::render_gpu(&mut fb_a, 680, &ctx);
        let tip_b = globe::render_gpu(&mut fb_b, 680, &ctx);
        assert!(tip_a.is_some());
        assert_eq!(tip_a, tip_b);
        assert_eq!(fb_a.rgba, fb_b.rgba);
    }

    #[test]
    fn auto_tour_camera_is_continuous_across_dwell_boundaries() {
        let rep = sample_report();
        let snaps = BTreeMap::new();
        let ctrl = SeismicCtrl::default();
        let filtered = EventView::new(Some(&rep), ctrl.view);
        let s_before = make_state(ctrl, TOUR_DWELL - 1, false, false, &snaps);
        let s_at = make_state(ctrl, TOUR_DWELL, false, false, &snaps);
        let (a0, p0) = select_target(filtered, ctrl, s_before.tick);
        let (a1, p1) = select_target(filtered, ctrl, s_at.tick);
        let c0 = compute_camera(a0, p0, ctrl, &s_before);
        let c1 = compute_camera(a1, p1, ctrl, &s_at);
        assert!(
            (c0.lat - c1.lat).abs() < 0.5,
            "lat jump: {} -> {}",
            c0.lat,
            c1.lat
        );
        assert!(
            wrap_lon(c1.lon - c0.lon).abs() < 0.5,
            "lon jump: {} -> {}",
            c0.lon,
            c1.lon
        );
    }

    #[test]
    fn seismic_view_and_ctrl_helpers_behave_as_documented() {
        assert_eq!(SeismicView::ALL.len(), 5);
        for v in SeismicView::ALL {
            assert_eq!(SeismicView::from_index(v.index()), v);
            assert_eq!(v.next().prev(), v);
        }
        let mut c = SeismicCtrl {
            zoom_step: -1,
            ..Default::default()
        };
        assert!((c.zoom_factor() - 0.85).abs() < 1e-9);
        c.zoom_step = 2;
        assert!((c.zoom_factor() - 1.8).abs() < 1e-9);
    }
}
