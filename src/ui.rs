use std::collections::{BTreeMap, HashMap, VecDeque};

use crate::{
    config::Widget,
    model::{Mode, Point, Snapshot, SnapshotLookup, now},
    scenes::{self, Kind, PANELS, SceneState},
    theme,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier},
};

mod desk;
mod dialogs;
pub(crate) mod top_bar;
type Sources = BTreeMap<String, Snapshot>;

enum DisplaySnapshot<'a> {
    Borrowed(&'a Snapshot),
    Shared(std::sync::Arc<Snapshot>),
    Generated(Box<Snapshot>),
}

impl DisplaySnapshot<'_> {
    fn get(&self) -> &Snapshot {
        match self {
            Self::Borrowed(snapshot) => snapshot,
            Self::Shared(snapshot) => snapshot,
            Self::Generated(snapshot) => snapshot,
        }
    }
}

type SourceKey = &'static str;
type BorrowedSlots<'a> = [Option<(SourceKey, &'a Snapshot)>; 3];
type DisplaySlots<'a> = [Option<(SourceKey, DisplaySnapshot<'a>)>; 3];
type SharedSlots = [Option<(SourceKey, std::sync::Arc<Snapshot>)>; 3];

enum ReadySources<'a> {
    Borrowed(BorrowedSlots<'a>),
    Shared(SharedSlots),
    Mixed(Box<DisplaySlots<'a>>),
}

impl SnapshotLookup for ReadySources<'_> {
    fn get(&self, key: &str) -> Option<&Snapshot> {
        match self {
            Self::Borrowed(entries) => entries
                .iter()
                .flatten()
                .find_map(|(name, s)| (*name == key).then_some(*s)),
            Self::Shared(entries) => entries
                .iter()
                .flatten()
                .find_map(|(name, s)| (*name == key).then_some(s.as_ref())),
            Self::Mixed(entries) => entries
                .iter()
                .flatten()
                .find_map(|(name, snapshot)| (*name == key).then(|| snapshot.get())),
        }
    }
    fn visit(&self, visitor: &mut dyn FnMut(&str, &Snapshot)) {
        match self {
            Self::Borrowed(entries) => {
                for (key, snapshot) in entries.iter().flatten() {
                    visitor(key, snapshot);
                }
            }
            Self::Shared(entries) => {
                for (key, snapshot) in entries.iter().flatten() {
                    visitor(key, snapshot.as_ref());
                }
            }
            Self::Mixed(entries) => {
                for (key, snapshot) in entries.iter().flatten() {
                    visitor(key, snapshot.get());
                }
            }
        }
    }
}

#[cfg(test)]
impl ReadySources<'_> {
    fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

#[cfg(test)]
impl std::ops::Index<&str> for ReadySources<'_> {
    type Output = Snapshot;
    fn index(&self, key: &str) -> &Snapshot {
        self.get(key).expect("expected source")
    }
}

pub enum Screen {
    Dashboard,
    Fullscreen,
    Picker { query: String, cursor: usize },
    Commands { query: String, cursor: usize },
    Settings(Box<crate::settings::Settings>),
    Inspector { scroll: usize },
    Help,
}

#[derive(Default)]
pub struct FlightSearch {
    pub active: bool,
    pub query: String,
    pub cursor: usize,
    pub remote_results: Vec<Point>,
    pub status: String,
}

enum FlightMatches<'a> {
    All(&'a [Point], &'a [Point]),
    Filtered(Vec<&'a Point>),
}

impl FlightMatches<'_> {
    fn len(&self) -> usize {
        match self {
            Self::All(feed, lookup) => feed.len() + lookup.len(),
            Self::Filtered(rows) => rows.len(),
        }
    }

    fn get(&self, i: usize) -> Option<&Point> {
        match self {
            Self::All(feed, lookup) => feed.get(i).or_else(|| lookup.get(i - feed.len())),
            Self::Filtered(rows) => rows.get(i).copied(),
        }
    }
}

impl FlightSearch {
    fn matches<'a>(&'a self, points: &'a [Point]) -> FlightMatches<'a> {
        if self.query.trim().is_empty() {
            return FlightMatches::All(points, &self.remote_results);
        }
        FlightMatches::Filtered(self.filtered_matches(points))
    }

    fn filtered_matches<'a>(&'a self, points: &'a [Point]) -> Vec<&'a Point> {
        let query = self.query.to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        // Reuse one buffer across the live feed, which can contain thousands of tracks.
        let mut fields = String::new();
        points
            .iter()
            .chain(self.remote_results.iter())
            .filter(|point| {
                fields.clear();
                fields.push_str(&point.label);
                if let Some(a) = &point.aircraft {
                    for field in [
                        &a.icao,
                        &a.registration,
                        &a.aircraft_type,
                        &a.description,
                        &a.operator,
                        &a.country,
                        &a.squawk,
                    ] {
                        fields.push(' ');
                        fields.push_str(field);
                    }
                }
                if fields.is_ascii() {
                    fields.make_ascii_lowercase();
                } else {
                    fields = fields.to_lowercase();
                }
                words.iter().all(|word| fields.contains(word))
            })
            .collect()
    }

    pub(crate) fn append(&mut self, text: &str) {
        let remaining = 80usize.saturating_sub(self.query.chars().count());
        self.query
            .extend(text.chars().filter(|c| !c.is_control()).take(remaining));
        self.cursor = 0;
        self.status.clear();
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DeskNav {
    pub focus: crate::keymap::FocusMode,
    pub zone: crate::layout::DeskZone,
    pub hero: Option<usize>,
    pub pins: [Option<usize>; 5],
    pub last_move: Option<(crate::keymap::Dir, crate::layout::DeskZone)>,
    pub fullscreen_from: crate::keymap::FocusMode,
    pub quit_armed: bool,
    pub screen_area: Rect,
}

#[derive(Clone, Debug, Default)]
pub struct ViewOpsState {
    pub dvr_mode: crate::dvr::DvrMode,
    pub dvr_range: Option<(u64, u64)>,
    pub dvr_frames: usize,
    pub dvr_bookmarks: Vec<(u64, u8)>,
    pub afterglow: bool,
    pub loupe: bool,
    pub loupe_cell: Option<(u16, u16)>,
    pub focus: Option<crate::focus::FocusContext>,
    pub whodis_search: crate::whodis_ctrl::WhodisSearch,
    pub whodis_session: crate::whodis_ctrl::WhodisSession,
}

pub struct ViewState {
    pub flight_search: FlightSearch,
    pub tick: u64,
    pub seed: u64,
    pub selected: usize,
    pub secondary: usize,
    pub nav: DeskNav,
    pub paused: bool,
    pub ascii: bool,
    pub reduced_color: bool,
    pub mode: Mode,
    pub config: crate::config::Config,
    pub dashboard: usize,
    pub capacity: usize,
    pub screen: Screen,
    pub notice: String,
    pub telemetry_pages: BTreeMap<String, crate::telemetry::Page>,
    pub telemetry_ctrls: BTreeMap<String, crate::telemetry::TelemetryCtrl>,
    pub scope_modes: BTreeMap<String, crate::scope::ScopeMode>,
    pub plasma_modes: BTreeMap<String, crate::plasma::PlasmaMode>,
    pub plasma_salts: BTreeMap<String, u64>,
    pub starfield_modes: BTreeMap<String, crate::starfield::StarfieldMode>,
    pub starfield_salts: BTreeMap<String, u64>,
    pub matrix_modes: BTreeMap<String, crate::matrix::MatrixMode>,
    pub matrix_salts: BTreeMap<String, u64>,
    pub air_projections: BTreeMap<String, crate::map_proj::AirProjection>,
    pub opsec_ctrls: BTreeMap<String, crate::opsec::OpsecCtrl>,
    pub global_threat_ctrls: BTreeMap<String, crate::global_threats::GlobalThreatCtrl>,
    pub seismic_ctrls: BTreeMap<String, crate::seismology::SeismicCtrl>,
    pub radar_ctrls: BTreeMap<String, crate::radar_view::RadarCtrl>,
    pub aurora_ctrls: BTreeMap<String, crate::aurora_view::AuroraCtrl>,
    pub orbit_cameras: BTreeMap<String, crate::input::OrbitCamera>,
    pub tracking: BTreeMap<String, crate::tracking::Tracking>,
    pub audio: crate::audio::AudioFrame,
    pub signals: crate::signals::SignalBus,
    pub ai_usage: crate::ai_usage::AiUsageState,
    pub ops: ViewOpsState,
}
pub(crate) enum FlightAction {
    None,
    Locked(Point),
    Lookup(String),
}

impl ViewState {
    pub fn widgets(&self) -> &[crate::config::Widget] {
        &self.config.dashboards[self.dashboard].widgets
    }
    pub fn enabled_widget_indices(&self) -> Vec<usize> {
        self.widgets()
            .iter()
            .enumerate()
            .filter(|(_, w)| !self.config.is_channel_disabled(w.kind))
            .map(|(index, _)| index)
            .collect()
    }

    pub(crate) fn channel_number(&self, index: usize) -> usize {
        self.widgets()
            .iter()
            .take(index)
            .filter(|w| !self.config.is_channel_disabled(w.kind))
            .count()
            + 1
    }

    pub(crate) fn normalize_selection(&mut self) {
        let enabled = self.enabled_widget_indices();
        if !enabled.contains(&self.selected) {
            self.selected = enabled
                .iter()
                .copied()
                .find(|&i| i > self.selected)
                .or_else(|| enabled.first().copied())
                .unwrap_or(0);
        }
        if !enabled.contains(&self.secondary) {
            self.secondary = self.selected;
        }
        if self.nav.hero.is_some_and(|h| !enabled.contains(&h)) {
            self.nav.hero = Some(self.selected);
        }
        let hero = self.desk_hero();
        let page = self.desk_page_slice(&enabled, hero);
        self.nav.pins = crate::layout::sync_desk_pins(self.nav.pins, &page, hero);
        if self.layout() != crate::layout::DeskLayout::ControlDesk
            && self.nav.zone == crate::layout::DeskZone::Rail
        {
            self.nav.zone = crate::layout::DeskZone::Pane(0);
        }
    }

    pub(crate) fn desk_hero(&self) -> usize {
        self.nav.hero.unwrap_or(self.selected)
    }

    pub(crate) fn effective_area(&self) -> Rect {
        if !self.nav.screen_area.is_empty() {
            return self.nav.screen_area;
        }
        match self.capacity {
            0..=1 => Rect::new(0, 0, 40, 12),
            2..=11 => Rect::new(0, 0, 80, 24),
            _ => Rect::new(0, 0, 160, 50),
        }
    }

    pub(crate) fn effective_body(&self) -> Rect {
        let area = self.effective_area();
        let header = top_bar::height(area, self);
        crate::layout::body_rect(area, header)
    }

    fn desk_page_slice(&self, enabled: &[usize], hero: usize) -> Vec<usize> {
        if enabled.is_empty() {
            return Vec::new();
        }
        let n = self.capacity.max(1);
        let pos = enabled.iter().position(|&i| i == hero).unwrap_or(0);
        let start = (pos / n) * n;
        enabled[start..(start + n).min(enabled.len())].to_vec()
    }

    pub(crate) fn current_plan(&self) -> crate::layout::LayoutPlan {
        let enabled = self.enabled_widget_indices();
        self.layout_plan(self.effective_body(), self.capacity, &enabled)
    }

    pub(crate) fn visible_widget_indices(&self) -> Vec<usize> {
        if matches!(self.screen, Screen::Fullscreen) {
            return vec![self.selected];
        }
        self.current_plan()
            .panes_slice()
            .iter()
            .flatten()
            .map(|p| p.index)
            .collect()
    }

    pub(crate) fn is_widget_active(&self) -> bool {
        matches!(self.screen, Screen::Fullscreen)
            || self.nav.focus == crate::keymap::FocusMode::Widget
            || self.capacity <= 1
    }

    pub(crate) fn clear_widget_state(&mut self, id: &str) {
        self.telemetry_pages.remove(id);
        self.telemetry_ctrls.remove(id);
        self.scope_modes.remove(id);
        self.plasma_modes.remove(id);
        self.plasma_salts.remove(id);
        self.starfield_modes.remove(id);
        self.starfield_salts.remove(id);
        self.matrix_modes.remove(id);
        self.matrix_salts.remove(id);
        self.air_projections.remove(id);
        self.opsec_ctrls.remove(id);
        self.global_threat_ctrls.remove(id);
        self.seismic_ctrls.remove(id);
        self.radar_ctrls.remove(id);
        self.aurora_ctrls.remove(id);
        self.orbit_cameras.remove(id);
        self.tracking.remove(id);
    }

    fn layout_plan(
        &self,
        area: Rect,
        capacity: usize,
        enabled: &[usize],
    ) -> crate::layout::LayoutPlan {
        crate::layout::solve_anchored(
            self.layout(),
            area,
            enabled,
            self.selected,
            self.desk_hero(),
            self.nav.pins,
            capacity,
        )
    }

    pub fn widget(&self) -> &crate::config::Widget {
        &self.widgets()[self.selected]
    }
    pub fn layout(&self) -> crate::layout::DeskLayout {
        self.config.dashboards[self.dashboard].layout
    }
    pub fn palette(&self) -> crate::palette::Palette {
        self.config.theme.palette()
    }
    pub fn clock(&self) -> u64 {
        if self.mode == Mode::Demo {
            demo_clock(self.tick)
        } else {
            now()
        }
    }
    fn visible(&self, wanted: impl Fn(&Widget) -> bool) -> bool {
        match self.screen {
            Screen::Fullscreen => {
                !self.config.is_channel_disabled(self.widget().kind) && wanted(self.widget())
            }
            Screen::Dashboard => self.visible_in_layout(wanted),
            _ => false,
        }
    }
    fn visible_in_layout(&self, wanted: impl Fn(&Widget) -> bool) -> bool {
        self.current_plan()
            .panes_slice()
            .iter()
            .flatten()
            .any(|slot| wanted(&self.widgets()[slot.index]))
    }
    #[cfg(test)]
    pub(crate) fn scope_visible(&self) -> bool {
        self.visible(|w| w.kind == Kind::Scope)
    }
    pub(crate) fn audio_visible(&self) -> bool {
        self.visible(|w| matches!(w.kind, Kind::Scope | Kind::PulseLog))
    }
    pub(crate) fn task_table_visible(&self) -> bool {
        self.visible(|w| self.widget_needs_tasks(w))
    }

    fn widget_needs_tasks(&self, widget: &Widget) -> bool {
        if widget.kind == Kind::Trees {
            return true;
        }
        widget.kind == Kind::System && self.system_page_needs_tasks(&widget.id)
    }

    fn system_page_needs_tasks(&self, id: &str) -> bool {
        matches!(
            self.telemetry_pages.get(id),
            Some(
                crate::telemetry::Page::Cpu
                    | crate::telemetry::Page::Memory
                    | crate::telemetry::Page::Tasks
            )
        )
    }

    pub(crate) fn flight_key(
        &mut self,
        raw: &Sources,
        key: crossterm::event::KeyCode,
    ) -> FlightAction {
        use crossterm::event::KeyCode;
        match key {
            KeyCode::Esc => self.flight_search = FlightSearch::default(),
            KeyCode::Backspace => {
                self.flight_search.query.pop();
                self.flight_search.cursor = 0;
                self.flight_search.status.clear();
            }
            KeyCode::Char(c) => self.flight_search.append(&c.to_string()),
            KeyCode::Up | KeyCode::Down | KeyCode::Enter => return self.choose_flight(raw, key),
            _ => {}
        }
        FlightAction::None
    }

    fn choose_flight(&mut self, raw: &Sources, key: crossterm::event::KeyCode) -> FlightAction {
        use crossterm::event::KeyCode;
        let data = instance_snapshots(self, self.selected, raw);
        let points = data
            .get("flights")
            .map_or(&[][..], |snapshot| snapshot.points.as_slice());
        let (next_cursor, selected) = self.pick_flight_match(points, key);
        self.flight_search.cursor = next_cursor;
        if key != KeyCode::Enter {
            self.flight_search.status.clear();
            return FlightAction::None;
        }
        if let Some(point) = selected {
            return self.lock_flight_point(point);
        }
        let query = self.flight_search.query.trim().to_string();
        if self.mode != Mode::Demo && query.len() >= 2 {
            self.flight_search.status = format!("SEARCHING GLOBAL ADS-B: {query}...");
            return FlightAction::Lookup(query);
        }
        self.flight_search.status = "NO MATCHING FLIGHT".into();
        FlightAction::None
    }

    fn pick_flight_match(
        &self,
        points: &[Point],
        key: crossterm::event::KeyCode,
    ) -> (usize, Option<Point>) {
        use crossterm::event::KeyCode;
        let matches = self.flight_search.matches(points);
        let last = matches.len().saturating_sub(1);
        let cursor = self.flight_search.cursor.min(last);
        let next = match key {
            KeyCode::Up => cursor.saturating_sub(1),
            KeyCode::Down => (cursor + 1).min(last),
            _ => cursor,
        };
        let selected = if key == KeyCode::Enter {
            matches.get(cursor).cloned()
        } else {
            None
        };
        (next, selected)
    }

    fn lock_flight_point(&mut self, point: Point) -> FlightAction {
        let result = Snapshot {
            points: vec![point.clone()],
            ..Snapshot::default()
        };
        let id = self.widget().id.clone();
        let lock = self.tracking.entry(id).or_default();
        lock.table = false;
        lock.radar = false;
        lock.action(Kind::Flights, &result, 0, crate::keymap::WidgetOp::Item(1));
        self.flight_search = FlightSearch::default();
        FlightAction::Locked(point)
    }

    pub(crate) fn track(&mut self, raw: &Sources, op: crate::keymap::WidgetOp) {
        let kind = self.widget().kind;
        match kind {
            Kind::Seismology => self.track_seismic(raw, op),
            Kind::WeatherRadar => self.track_radar(raw, op),
            Kind::Solar | Kind::AuroralOval => self.track_aurora(kind, op),
            Kind::System => self.track_system(op),
            Kind::PolarIce
            | Kind::OceanCargo
            | Kind::CanyonRelief
            | Kind::TransitLab
            | Kind::Ridgecrest
            | Kind::SolarRadio
            | Kind::AerosolPrism
            | Kind::GridEclipse
            | Kind::WaveSpectrum => self.track_rd_option_a(kind, raw, op),
            Kind::Whodis => self.track_whodis(raw, op),
            Kind::Scope => {
                if let crate::keymap::WidgetOp::Tab(delta) = op {
                    let id = self.widget().id.clone();
                    let mode = self.scope_modes.entry(id).or_default();
                    *mode = mode.step(delta >= 0);
                }
            }
            Kind::Plasma => self.track_plasma(op),
            Kind::Starfield => self.track_starfield(op),
            Kind::Matrix => self.track_matrix(op),
            Kind::Opsec => self.track_opsec(op),
            Kind::GlobalThreats => self.track_global_threats(raw, op),
            Kind::Wireframe => self.track_camera(op),
            Kind::Flights => self.track_flights(raw, op),
            Kind::Satellites
            | Kind::Weather
            | Kind::Stocks
            | Kind::EarthContactSheet
            | Kind::RadioAbsorption
            | Kind::FireballArchive
            | Kind::ExoplanetAtlas
            | Kind::FlybyDesk
            | Kind::Magnetometer
            | Kind::EarthRotation
            | Kind::DartTsunami
            | Kind::SoundingDesk
            | Kind::MarsRelief
            | Kind::EclipseShadow
            | Kind::OceanDrifters
            | Kind::SolarButterfly
            | Kind::SaturnOccultation
            | Kind::SubsurfaceLab => {
                self.track_feed(raw, op);
            }
            other if crate::ext_registry::is_ext_kind(other) => {
                self.track_ext(raw, op);
            }
            _ => {}
        }
    }

    fn track_rd_option_a(&mut self, kind: Kind, raw: &Sources, op: crate::keymap::WidgetOp) {
        let w = self.widget();
        let id = w.id.clone();
        let tick = widget_tick(self, w);
        match kind {
            Kind::PolarIce => self
                .tracking
                .entry(id)
                .or_default()
                .polar_ice
                .action(tick, op),
            Kind::CanyonRelief => self
                .tracking
                .entry(id)
                .or_default()
                .canyon_relief
                .action(op),
            Kind::TransitLab => self
                .tracking
                .entry(id)
                .or_default()
                .transit_lab
                .action(op, tick),
            Kind::Ridgecrest => self
                .tracking
                .entry(id)
                .or_default()
                .ridgecrest
                .action(op, tick),
            Kind::OceanCargo => {
                let sc = scene(self, w, raw);
                let c = sc.tracking.map(|t| t.ocean_cargo).unwrap_or_default();
                let sc_tick = sc.tick;
                let snap = raw_widget_snapshot(raw, w, c.provider());
                let source = crate::ocean_cargo_ctrl::from_snapshot(snap, sc.demo, c, sc_tick);
                let rows = crate::ocean_cargo_ctrl::visible(source, c, sc.clock);
                self.tracking
                    .entry(id)
                    .or_default()
                    .ocean_cargo
                    .action(op, sc_tick, &rows);
            }
            _ => self.track_rd2(kind, id, tick, op),
        }
    }

    fn track_rd2(&mut self, kind: Kind, id: String, tick: u64, op: crate::keymap::WidgetOp) {
        let t = self.tracking.entry(id).or_default();
        match kind {
            Kind::SolarRadio => t.solar_radio.action(op, tick),
            Kind::AerosolPrism => t.aerosol_prism.action(op, tick),
            Kind::GridEclipse => t.grid_eclipse.action(op, tick),
            Kind::WaveSpectrum => t.wave_spectrum.action(op, tick),
            _ => {}
        }
    }

    fn track_flights(&mut self, raw: &Sources, op: crate::keymap::WidgetOp) {
        if let crate::keymap::WidgetOp::Tab(delta) = op {
            let id = self.widget().id.clone();
            let proj = self.air_projections.entry(id).or_default();
            *proj = proj.step(delta >= 0);
            return;
        }
        self.track_feed(raw, op);
    }

    fn track_aurora(&mut self, kind: Kind, op: crate::keymap::WidgetOp) {
        use crate::keymap::WidgetOp::*;
        let id = self.widget().id.clone();
        let (_, lat, lon) = observer_city(self, self.widget());
        let is_hf = kind == Kind::Solar
            && self
                .aurora_ctrls
                .get(&id)
                .is_some_and(|c| c.solar_page == crate::aurora_view::SolarPage::HfRadio);
        if is_hf && !matches!(op, View) {
            self.tracking.entry(id).or_default().radio.action(op);
            return;
        }
        let ctrl = self.aurora_ctrls.entry(id).or_default();
        match op {
            Tab(delta) => ctrl.step_meridian(if delta < 0 { -5 } else { 5 }),
            Item(_) => aurora_toggle_pole(kind, ctrl),
            View => aurora_cycle_view(kind, ctrl),
            Tour => ctrl.frame = ctrl.frame.toggle(),
            Verb => {
                ctrl.focus_observer(lat, lon);
                if kind == Kind::Solar {
                    sync_solar_page(ctrl);
                }
            }
            Zoom(_) => ctrl.cycle_threshold(),
            _ => {}
        }
    }

    fn track_seismic(&mut self, raw: &Sources, op: crate::keymap::WidgetOp) {
        use crate::keymap::WidgetOp::*;
        let data = instance_snapshots(self, self.selected, raw);
        let tick = widget_tick(self, self.widget());
        let id = self.widget().id.clone();
        let report = data.get("seismology").and_then(|s| s.seismic.as_deref());
        let ctrl = self.seismic_ctrls.entry(id).or_default();
        let events = crate::seismology::filtered_events(report, ctrl.view);
        let count = events.len().max(1);
        let current = ctrl.resolved_index(&events, tick);
        match op {
            Tab(delta) => {
                ctrl.view = if delta < 0 {
                    ctrl.view.prev()
                } else {
                    ctrl.view.next()
                };
                ctrl.cursor = 0;
                ctrl.pinned_id = None;
            }
            Item(delta) => {
                let step = if delta < 0 { count - 1 } else { 1 };
                let next = (current + step) % count;
                ctrl.pin_event(&events, next);
            }
            Tour => {
                if ctrl.locked {
                    ctrl.locked = false;
                    ctrl.pinned_id = None;
                } else if !events.is_empty() {
                    ctrl.pin_event(&events, current);
                }
            }
            Zoom(delta) => adjust_zoom(&mut ctrl.zoom_step, delta),
            _ => {}
        }
    }

    fn track_radar(&mut self, raw: &Sources, op: crate::keymap::WidgetOp) {
        use crate::keymap::WidgetOp::*;
        let data = instance_snapshots(self, self.selected, raw);
        let cyclones = storms(&data);
        let count = cyclones.len().max(1);
        let tick = widget_tick(self, self.widget());
        let id = self.widget().id.clone();
        let ctrl = self.radar_ctrls.entry(id).or_default();
        let current = ctrl.resolved_index(cyclones, tick);
        match op {
            Tab(_) => ctrl.view = ctrl.view.next(),
            Item(delta) => {
                let step = if delta < 0 { count - 1 } else { 1 };
                let next = (current + step) % count;
                ctrl.pin_cyclone(cyclones, next);
                ctrl.locked = true;
            }
            View => {
                ctrl.view = crate::radar_view::RadarView::Cyclone;
                ctrl.projection = ctrl.projection.step(true);
            }
            Tour => {
                if ctrl.locked {
                    ctrl.locked = false;
                    ctrl.pinned_id = None;
                } else {
                    ctrl.pin_cyclone(cyclones, current);
                    ctrl.locked = true;
                }
            }
            Zoom(delta) => adjust_zoom(&mut ctrl.zoom_step, delta),
            _ => {}
        }
    }

    pub(crate) fn select_track_item(&mut self, raw: &Sources, idx: usize) {
        let w = self.widget();
        let (id, kind) = (w.id.clone(), w.kind);
        let data = instance_snapshots(self, self.selected, raw);
        match kind {
            Kind::WeatherRadar => {
                let cyclones = storms(&data);
                self.radar_ctrls
                    .entry(id)
                    .or_default()
                    .pin_cyclone(cyclones, idx);
            }
            Kind::Seismology => {
                let report = data.get("seismology").and_then(|s| s.seismic.as_deref());
                let ctrl = self.seismic_ctrls.entry(id).or_default();
                let events = crate::seismology::filtered_events(report, ctrl.view);
                ctrl.pin_event(&events, idx);
            }
            Kind::Flights | Kind::Satellites | Kind::Weather | Kind::Stocks => {
                if let Some(s) = kind.source_key().and_then(|k| data.get(k)) {
                    self.tracking.entry(id).or_default().pin_index(kind, s, idx);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn pick_map_item(
        &mut self,
        raw: &Sources,
        inner: Rect,
        col: u16,
        row_y: u16,
    ) -> bool {
        let widget = self.widget().clone();
        let data = instance_snapshots(self, self.selected, raw);
        let picked = find_map_pick(self, &widget, &data, inner, col, row_y);
        self.apply_map_pick(&widget, &data, picked)
    }

    fn apply_map_pick(
        &mut self,
        widget: &Widget,
        data: &dyn SnapshotLookup,
        picked: MapPick,
    ) -> bool {
        match picked {
            MapPick::None => false,
            MapPick::Radar(idx) => {
                let cyclones = storms(data);
                self.radar_ctrls
                    .entry(widget.id.clone())
                    .or_default()
                    .pin_cyclone(cyclones, idx);
                true
            }
            MapPick::Tracked(idx) => {
                let Some(s) = widget.kind.source_key().and_then(|k| data.get(k)) else {
                    return false;
                };
                self.tracking
                    .entry(widget.id.clone())
                    .or_default()
                    .pin_index(widget.kind, s, idx);
                true
            }
            MapPick::Seismic(idx) => {
                let report = data.get("seismology").and_then(|s| s.seismic.as_deref());
                let ctrl = self.seismic_ctrls.entry(widget.id.clone()).or_default();
                let events = crate::seismology::filtered_events(report, ctrl.view);
                ctrl.pin_event(&events, idx);
                true
            }
            MapPick::Country(cc, idx) => {
                self.global_threat_ctrls
                    .entry(widget.id.clone())
                    .or_default()
                    .pin_country(&cc, idx);
                true
            }
            MapPick::Earth(click) => {
                let earth = &mut self.tracking.entry(widget.id.clone()).or_default().earth;
                apply_earth_click(earth, click);
                true
            }
            MapPick::Radio(click) => {
                let radio = &mut self.tracking.entry(widget.id.clone()).or_default().radio;
                apply_radio_click(radio, click);
                true
            }
            MapPick::Fireball(click) => {
                let fb = &mut self.tracking.entry(widget.id.clone()).or_default().fireball;
                apply_fireball_click(fb, click);
                true
            }
            MapPick::Exoplanet(click) => {
                let exo = &mut self
                    .tracking
                    .entry(widget.id.clone())
                    .or_default()
                    .exoplanet;
                apply_exoplanet_click(exo, click);
                true
            }
            MapPick::Flyby(click) => {
                let f = &mut self.tracking.entry(widget.id.clone()).or_default().flyby;
                apply_flyby_click(f, click);
                true
            }
            MapPick::Mag(click) => {
                let m = &mut self
                    .tracking
                    .entry(widget.id.clone())
                    .or_default()
                    .magnetometer;
                apply_mag_click(m, click);
                true
            }
            MapPick::EarthRot(click) => {
                let e = &mut self
                    .tracking
                    .entry(widget.id.clone())
                    .or_default()
                    .earth_rot;
                apply_earth_rot_click(e, click);
                true
            }
            MapPick::Planetary(click) => {
                let track = self.tracking.entry(widget.id.clone()).or_default();
                apply_planetary_click(track, click);
                true
            }
            MapPick::RdArchive(pick) => {
                let tick = widget_tick(self, widget);
                let track = self.tracking.entry(widget.id.clone()).or_default();
                apply_rd_pick(track, pick, tick)
            }
            MapPick::Ext(click) => {
                let len = crate::ext_registry::item_count(widget.kind, data);
                let tick = widget_tick(self, widget);
                let ctrl = {
                    let t = self.tracking.entry(widget.id.clone()).or_default();
                    t.ext.apply_click(click, len, tick);
                    t.ext
                };
                if let Some(ent) = crate::ext_registry::focus_entity(widget.kind, data, ctrl, tick)
                {
                    let summary = ent.short_label();
                    self.ops.focus = Some(crate::focus::FocusContext {
                        entity: ent,
                        source: widget.kind,
                        set_at: self.clock(),
                        summary,
                    });
                }
                true
            }
            MapPick::Whodis(click) => {
                self.apply_whodis_click(widget, data, click);
                true
            }
        }
    }

    fn track_whodis(&mut self, raw: &Sources, op: crate::keymap::WidgetOp) {
        let w = self.widget().clone();
        let data = widget_snapshots(self, &w, raw);
        let tick = widget_tick(self, &w);
        let ctrl_before = self
            .tracking
            .get(&w.id)
            .map(|t| t.whodis)
            .unwrap_or_default();
        let d = crate::whodis_view::active_dossier(
            &data,
            &self.ops.whodis_session,
            ctrl_before.demo_idx,
        );
        let len = crate::whodis_view::item_count(&d, ctrl_before.view);
        let ctrl = {
            let t = self.tracking.entry(w.id).or_default();
            t.whodis.action(op, len, tick);
            t.whodis
        };
        if let Some(ent) =
            crate::whodis_view::focus_for(&data, &self.ops.whodis_session, ctrl, tick)
        {
            let summary = ent.short_label();
            self.ops.focus = Some(crate::focus::FocusContext {
                entity: ent,
                source: Kind::Whodis,
                set_at: self.clock(),
                summary,
            });
        }
    }

    fn apply_whodis_click(
        &mut self,
        widget: &Widget,
        data: &dyn SnapshotLookup,
        click: crate::whodis_view::WhodisClick,
    ) {
        use crate::whodis_view::WhodisClick::*;
        let tick = widget_tick(self, widget);
        let cur = self
            .tracking
            .get(&widget.id)
            .map(|t| t.whodis)
            .unwrap_or_default();
        let d = crate::whodis_view::active_dossier(data, &self.ops.whodis_session, cur.demo_idx);
        let len = crate::whodis_view::item_count(&d, cur.view);
        match click {
            View(v) => {
                let c = &mut self.tracking.entry(widget.id.clone()).or_default().whodis;
                c.view = v;
                c.item = 0;
            }
            OpenSearch => self.ops.whodis_search.open(&d.target),
            ToggleTour => self
                .tracking
                .entry(widget.id.clone())
                .or_default()
                .whodis
                .action(crate::keymap::WidgetOp::Tour, len, tick),
            Item(idx) if len > 0 => {
                let c = &mut self.tracking.entry(widget.id.clone()).or_default().whodis;
                c.item = idx % len;
                c.pinned = true;
            }
            Item(_) => {}
        }
        let ctrl = self
            .tracking
            .get(&widget.id)
            .map(|t| t.whodis)
            .unwrap_or_default();
        if let Some(ent) = crate::whodis_view::focus_for(data, &self.ops.whodis_session, ctrl, tick)
        {
            let summary = ent.short_label();
            self.ops.focus = Some(crate::focus::FocusContext {
                entity: ent,
                source: Kind::Whodis,
                set_at: self.clock(),
                summary,
            });
        }
    }

    fn track_ext(&mut self, raw: &Sources, op: crate::keymap::WidgetOp) {
        let w = self.widget().clone();
        if w.kind == Kind::RfFoundry
            && op == crate::keymap::WidgetOp::View
            && crate::rf_view::next_receiver()
        {
            return;
        }
        let data = widget_snapshots(self, &w, raw);
        let len = crate::ext_registry::item_count(w.kind, &data);
        let mut tick = widget_tick(self, &w);
        if w.kind == Kind::RfFoundry {
            tick = crate::rf_view::scan_tick(tick);
        }
        let ctrl = {
            let t = self.tracking.entry(w.id).or_default();
            t.ext.action(op, len, tick);
            t.ext
        };
        if let Some(ent) = crate::ext_registry::focus_entity(w.kind, &data, ctrl, tick) {
            let summary = ent.short_label();
            self.ops.focus = Some(crate::focus::FocusContext {
                entity: ent,
                source: w.kind,
                set_at: self.clock(),
                summary,
            });
        }
    }

    fn track_system(&mut self, op: crate::keymap::WidgetOp) {
        let id = self.widget().id.clone();
        if let crate::keymap::WidgetOp::Tab(delta) = op {
            let page = self.telemetry_pages.entry(id).or_default();
            *page = page.step(delta >= 0);
            return;
        }
        let page = self.telemetry_pages.get(&id).copied().unwrap_or_default();
        self.telemetry_ctrls.entry(id).or_default().action(page, op);
    }

    fn track_feed(&mut self, raw: &Sources, op: crate::keymap::WidgetOp) {
        let w = self.widget();
        let (id, kind, tick) = (w.id.clone(), w.kind, widget_tick(self, w));
        let data = widget_snapshots(self, w, raw);
        if let Some(s) = kind.source_key().and_then(|key| data.get(key)) {
            self.tracking
                .entry(id)
                .or_default()
                .action(kind, s, tick, op);
        } else if matches!(
            kind,
            Kind::DartTsunami
                | Kind::SoundingDesk
                | Kind::MarsRelief
                | Kind::EclipseShadow
                | Kind::OceanDrifters
                | Kind::SolarButterfly
                | Kind::SaturnOccultation
                | Kind::SubsurfaceLab
        ) {
            self.tracking
                .entry(id)
                .or_default()
                .action(kind, &Snapshot::default(), tick, op);
        }
    }

    fn track_camera(&mut self, op: crate::keymap::WidgetOp) {
        use crate::keymap::WidgetOp::*;
        let id = self.widget().id.clone();
        let cam = self.orbit_cameras.entry(id).or_default();
        match op {
            Zoom(delta) => cam.zoom_step(delta),
            Orbit(dx, dy) => cam.drag(dx, dy),
            Tour => cam.reset(),
            _ => {}
        }
    }

    fn track_plasma(&mut self, op: crate::keymap::WidgetOp) {
        use crate::keymap::WidgetOp::*;
        let id = self.widget().id.clone();
        match op {
            Tab(delta) => {
                let mode = self.plasma_modes.entry(id).or_default();
                *mode = mode.step(delta >= 0);
            }
            Tour => {
                let salt = self.plasma_salts.entry(id).or_insert(0);
                *salt = salt.wrapping_add(1);
            }
            _ => {}
        }
    }

    fn track_starfield(&mut self, op: crate::keymap::WidgetOp) {
        use crate::keymap::WidgetOp::*;
        let id = self.widget().id.clone();
        match op {
            Tab(delta) => {
                let mode = self.starfield_modes.entry(id).or_default();
                *mode = mode.step(delta >= 0);
            }
            Tour => {
                let salt = self.starfield_salts.entry(id).or_insert(0);
                *salt = salt.wrapping_add(1);
            }
            _ => {}
        }
    }

    fn track_matrix(&mut self, op: crate::keymap::WidgetOp) {
        use crate::keymap::WidgetOp::*;
        let id = self.widget().id.clone();
        match op {
            Tab(delta) => {
                let mode = self.matrix_modes.entry(id).or_default();
                *mode = mode.step(delta >= 0);
            }
            Tour => {
                let salt = self.matrix_salts.entry(id).or_insert(0);
                *salt = salt.wrapping_add(1);
            }
            _ => {}
        }
    }

    fn track_opsec(&mut self, op: crate::keymap::WidgetOp) {
        use crate::keymap::WidgetOp::*;
        let id = self.widget().id.clone();
        let ctrl = self.opsec_ctrls.entry(id).or_default();
        match op {
            Tab(delta) => ctrl.step_mode(delta >= 0),
            Tour => ctrl.shuffle(),
            Verb => ctrl.trigger_strike(self.tick),
            Zoom(delta) => ctrl.adjust_intensity(delta),
            _ => {}
        }
    }
    fn track_global_threats(&mut self, raw: &Sources, op: crate::keymap::WidgetOp) {
        use crate::keymap::WidgetOp::*;
        let tick = widget_tick(self, self.widget());
        let data = instance_snapshots(self, self.selected, raw);
        let ind = data
            .get("threats")
            .and_then(|s| s.threats.as_ref())
            .and_then(|r| r.indicators.as_ref());
        let id = self.widget().id.clone();
        let ctrl = self.global_threat_ctrls.entry(id).or_default();
        match op {
            Tab(delta) => ctrl.step_view(delta >= 0),
            Item(delta) => ctrl.step_country(delta >= 0),
            Tour => {
                if !ctrl.locked
                    && let Some(ind) = ind
                {
                    let (cc, idx) = crate::global_threats::current_country_code(ind, *ctrl, tick);
                    ctrl.pin_country(cc, idx);
                } else {
                    ctrl.toggle_lock();
                }
            }
            Verb => ctrl.reroll_inspect(),
            _ => {}
        }
    }
    pub fn page_start(&self) -> usize {
        self.current_plan().page_start
    }
}
fn adjust_zoom(step: &mut i8, delta: i8) {
    *step = (*step + delta).clamp(-1, 3);
}

fn sync_solar_page(ctrl: &mut crate::aurora_view::AuroraCtrl) {
    use crate::aurora_view::{AuroraView, SolarPage};
    ctrl.solar_page = match ctrl.view {
        AuroraView::DualPoles => SolarPage::TwinPoles,
        AuroraView::NorthDetail => SolarPage::NorthDetail,
        AuroraView::SouthDetail => SolarPage::SouthDetail,
    };
}

fn aurora_cycle_view(kind: Kind, ctrl: &mut crate::aurora_view::AuroraCtrl) {
    if kind == Kind::Solar {
        ctrl.solar_page = ctrl.solar_page.next();
        if let Some(view) = ctrl.solar_page.aurora_view() {
            ctrl.view = view;
        }
    } else {
        ctrl.view = ctrl.view.next();
    }
}

fn aurora_toggle_pole(kind: Kind, ctrl: &mut crate::aurora_view::AuroraCtrl) {
    ctrl.toggle_pole();
    if kind == Kind::Solar && ctrl.solar_page != crate::aurora_view::SolarPage::Observatory {
        sync_solar_page(ctrl);
    }
}

fn storms(data: &dyn SnapshotLookup) -> &[crate::model::Cyclone] {
    data.get("radar")
        .and_then(|s| s.radar.as_ref())
        .map_or(&[], |r| &r.cyclones)
}

enum MapPick {
    None,
    Radar(usize),
    Tracked(usize),
    Seismic(usize),
    Country(String, usize),
    Earth(crate::earth_contact_view::EarthClick),
    Radio(crate::radio_view::RadioClick),
    Fireball(crate::fireball_view::FireballClick),
    Exoplanet(crate::exoplanet_view::ExoplanetClick),
    Flyby(crate::flyby_view::FlybyClick),
    Mag(crate::magnetometer_view::MagClick),
    EarthRot(crate::earth_rotation_view::EarthRotClick),
    Planetary(PlanetaryClick),
    RdArchive(RdArchivePick),
    Ext(crate::ext_ui::ExtClick),
    Whodis(crate::whodis_view::WhodisClick),
}

enum RdArchivePick {
    PolarIce(crate::polar_ice_ctrl::Pick),
    OceanCargo(crate::ocean_cargo_ctrl::Pick),
    CanyonRelief(crate::canyon_relief::Pick),
    TransitLab(crate::transit_lab::Pick),
    Ridgecrest(crate::ridgecrest::Pick),
    Spurs(crate::spurs_compare::Pick),
    Rd2(Rd2Pick),
}

enum Rd2Pick {
    SolarRadio(crate::solar_radio::Pick),
    AerosolPrism(crate::aerosol_prism::Pick),
    GridEclipse(crate::grid_eclipse::Pick),
    WaveSpectrum(crate::wave_spectrum::Pick),
}

enum PlanetaryClick {
    Dart(crate::dart_view::DartClick),
    Sounding(crate::sounding_view::SoundingClick),
    Mars(crate::mars_view::MarsClick),
    Eclipse(crate::eclipse_view::EclipseClick),
    Drifter(crate::drifters_view::DrifterClick),
    Butterfly(crate::butterfly_view::ButterflyClick),
    Saturn(crate::saturn_uvis_view::SaturnClick),
    Subsurface(crate::subsurface_view::SubsurfaceClick),
}

fn apply_earth_click(
    earth: &mut crate::tracking::EarthCtrl,
    click: crate::earth_contact_view::EarthClick,
) {
    match click {
        crate::earth_contact_view::EarthClick::View(v) => earth.view = v,
        crate::earth_contact_view::EarthClick::ToggleLapse => {
            earth.timelapse = !earth.timelapse;
        }
        crate::earth_contact_view::EarthClick::Frame(idx) => {
            earth.frame = Some(idx);
            earth.timelapse = false;
            earth.view = crate::tracking::EarthView::FullDisk;
        }
    }
}

fn apply_radio_click(radio: &mut crate::tracking::RadioCtrl, click: crate::radio_view::RadioClick) {
    match click {
        crate::radio_view::RadioClick::View(v) => radio.view = v,
        crate::radio_view::RadioClick::Band(idx) => radio.band_filter = idx.min(7),
        crate::radio_view::RadioClick::ToggleSpin => radio.auto_spin = !radio.auto_spin,
    }
}

fn apply_fireball_click(
    fb: &mut crate::tracking::FireballCtrl,
    click: crate::fireball_view::FireballClick,
) {
    match click {
        crate::fireball_view::FireballClick::View(v) => fb.view = v,
        crate::fireball_view::FireballClick::EventUtc(utc) => {
            fb.pinned_utc = Some(utc);
            fb.tour_disabled = true;
        }
        crate::fireball_view::FireballClick::ToggleTour => {
            if fb.tour_disabled || fb.pinned_utc.is_some() {
                fb.tour_disabled = false;
                fb.pinned_utc = None;
            } else {
                fb.tour_disabled = true;
            }
        }
        crate::fireball_view::FireballClick::CycleSort => fb.sort = fb.sort.next(),
    }
}

fn apply_exoplanet_click(
    exo: &mut crate::tracking::ExoplanetCtrl,
    click: crate::exoplanet_view::ExoplanetClick,
) {
    match click {
        crate::exoplanet_view::ExoplanetClick::View(v) => exo.view = v,
        crate::exoplanet_view::ExoplanetClick::System(idx) => {
            exo.system_idx = idx;
            exo.planet_idx = 0;
        }
        crate::exoplanet_view::ExoplanetClick::Planet(idx) => exo.planet_idx = idx,
        crate::exoplanet_view::ExoplanetClick::ToggleAnim => exo.animate = !exo.animate,
    }
}

fn apply_flyby_click(f: &mut crate::tracking::FlybyCtrl, click: crate::flyby_view::FlybyClick) {
    use crate::flyby_view::FlybyClick::*;
    match click {
        View(v) => f.view = v,
        ApproachHash(h) => {
            f.pinned_hash = Some(h);
            f.tour_disabled = true;
        }
        ToggleCatalog => f.apophis = !f.apophis,
        ToggleTour => {
            if f.tour_disabled || f.pinned_hash.is_some() {
                f.tour_disabled = false;
                f.pinned_hash = None;
            } else {
                f.tour_disabled = true;
            }
        }
    }
}

fn apply_mag_click(
    m: &mut crate::tracking::MagnetometerCtrl,
    click: crate::magnetometer_view::MagClick,
) {
    use crate::magnetometer_view::MagClick::*;
    match click {
        View(v) => m.view = v,
        Station(s) => m.station_focus = s.min(2),
        CycleAxis => {
            m.axis = (m.axis + 1) % 4;
            if m.axis == 0 {
                m.rate_mode = !m.rate_mode;
            }
        }
        ToggleTour => {
            if m.tour_disabled || m.pinned_utc.is_some() {
                m.tour_disabled = false;
                m.pinned_utc = None;
            } else {
                m.tour_disabled = true;
            }
        }
    }
}

fn apply_earth_rot_click(
    e: &mut crate::tracking::EarthRotCtrl,
    click: crate::earth_rotation_view::EarthRotClick,
) {
    use crate::earth_rotation_view::EarthRotClick::*;
    match click {
        View(v) => e.view = v,
        DayMjd(mjd) => {
            e.pinned_mjd = Some(mjd);
            e.tour_disabled = true;
        }
        CycleWindow => e.window = e.window.next(),
        ToggleTour => {
            if e.tour_disabled || e.pinned_mjd.is_some() {
                e.tour_disabled = false;
                e.pinned_mjd = None;
            } else {
                e.tour_disabled = true;
            }
        }
    }
}

fn apply_planetary_click(track: &mut crate::tracking::Tracking, click: PlanetaryClick) {
    match click {
        PlanetaryClick::Dart(c) => apply_dart_click(&mut track.dart, c),
        PlanetaryClick::Sounding(c) => apply_sounding_click(&mut track.sounding, c),
        PlanetaryClick::Mars(c) => apply_mars_click(&mut track.mars, c),
        PlanetaryClick::Eclipse(c) => apply_eclipse_click(&mut track.eclipse, c),
        PlanetaryClick::Drifter(c) => apply_drifter_click(&mut track.drifter, c),
        PlanetaryClick::Butterfly(c) => apply_butterfly_click(&mut track.butterfly, c),
        PlanetaryClick::Saturn(c) => apply_saturn_click(&mut track.saturn_uvis, c),
        PlanetaryClick::Subsurface(c) => apply_subsurface_click(&mut track.subsurface, c),
    }
}

fn apply_rd_pick(track: &mut crate::tracking::Tracking, pick: RdArchivePick, tick: u64) -> bool {
    match pick {
        RdArchivePick::PolarIce(p) => track.polar_ice.pick(p, tick),
        RdArchivePick::OceanCargo(p) => track.ocean_cargo.pick(p, tick),
        RdArchivePick::CanyonRelief(p) => track.canyon_relief.pick(p),
        RdArchivePick::TransitLab(p) => track.transit_lab.set(p, tick),
        RdArchivePick::Ridgecrest(p) => track.ridgecrest.set(p, tick),
        RdArchivePick::Spurs(p) => {
            let Some(c) = track.drifter.spurs.as_mut() else {
                return false;
            };
            c.pick(p, tick);
        }
        RdArchivePick::Rd2(p) => apply_rd2_pick(track, p, tick),
    }
    true
}

fn apply_rd2_pick(track: &mut crate::tracking::Tracking, pick: Rd2Pick, tick: u64) {
    match pick {
        Rd2Pick::SolarRadio(p) => track.solar_radio.set(p, tick),
        Rd2Pick::AerosolPrism(p) => track.aerosol_prism.set(p, tick),
        Rd2Pick::GridEclipse(p) => track.grid_eclipse.set(p, tick),
        Rd2Pick::WaveSpectrum(p) => track.wave_spectrum.set(p, tick),
    }
}

fn apply_butterfly_click(
    b: &mut crate::tracking::ButterflyCtrl,
    click: crate::butterfly_view::ButterflyClick,
) {
    match click {
        crate::butterfly_view::ButterflyClick::View(v) => b.view = v,
        crate::butterfly_view::ButterflyClick::Cycle(i) => {
            b.cycle_idx = i;
            b.pinned_cr = Some(crate::butterfly_view::cycle_start_cr(i));
            b.tour_disabled = true;
        }
        crate::butterfly_view::ButterflyClick::ToggleTour => {
            b.tour_disabled = !b.tour_disabled;
            if !b.tour_disabled {
                b.pinned_cr = None;
            }
        }
    }
}

fn apply_saturn_click(
    s: &mut crate::tracking::SaturnUvisCtrl,
    click: crate::saturn_uvis_view::SaturnClick,
) {
    match click {
        crate::saturn_uvis_view::SaturnClick::View(v) => s.view = v,
        crate::saturn_uvis_view::SaturnClick::Zone(i) => {
            s.zone_idx = i;
            s.pinned_idx = crate::saturn_uvis_data::nearest(crate::saturn_uvis_view::zone_mid_m(i));
            s.tour_disabled = true;
        }
        crate::saturn_uvis_view::SaturnClick::ToggleTour => {
            s.tour_disabled = !s.tour_disabled;
            if !s.tour_disabled {
                s.pinned_idx = None;
            }
        }
    }
}

fn apply_subsurface_click(
    sub: &mut crate::tracking::SubsurfaceCtrl,
    click: crate::subsurface_view::SubsurfaceClick,
) {
    match click {
        crate::subsurface_view::SubsurfaceClick::View(v) => sub.view = v,
        crate::subsurface_view::SubsurfaceClick::ToggleMission => {
            sub.mission = sub.mission.toggle();
            sub.pinned_step = None;
        }
        crate::subsurface_view::SubsurfaceClick::ToggleLayer => {
            sub.texture_layer = !sub.texture_layer;
        }
        crate::subsurface_view::SubsurfaceClick::ToggleTour => {
            sub.tour_disabled = !sub.tour_disabled;
            if !sub.tour_disabled {
                sub.pinned_step = None;
            }
        }
    }
}

fn apply_drifter_click(
    d: &mut crate::tracking::DrifterCtrl,
    click: crate::drifters_view::DrifterClick,
) {
    use crate::drifters_view::DrifterClick::*;
    match click {
        View(v) => d.view = v,
        Track(idx) => d.track_focus = idx.min(3),
        ToggleArchive => {
            d.atlantic_ref = !d.atlantic_ref;
            d.pinned_utc = None;
        }
        ToggleTour => {
            if d.tour_disabled || d.pinned_utc.is_some() {
                d.tour_disabled = false;
                d.pinned_utc = None;
            } else {
                d.tour_disabled = true;
            }
        }
    }
}

fn apply_dart_click(d: &mut crate::tracking::DartCtrl, click: crate::dart_view::DartClick) {
    use crate::dart_view::DartClick::*;
    match click {
        View(v) => d.view = v,
        Buoy(b) => d.buoy_focus = b.min(2),
        CycleMode => d.tohoku_ref = !d.tohoku_ref,
        ToggleTour => {
            if d.tour_disabled || d.pinned_utc.is_some() {
                d.tour_disabled = false;
                d.pinned_utc = None;
            } else {
                d.tour_disabled = true;
            }
        }
    }
}

fn apply_sounding_click(
    s: &mut crate::tracking::SoundingCtrl,
    click: crate::sounding_view::SoundingClick,
) {
    use crate::sounding_view::SoundingClick::*;
    match click {
        View(v) => s.view = v,
        Level(idx) => {
            s.pinned_level = Some(idx);
            s.tour_disabled = true;
        }
        CycleStation => {
            s.station_idx = s.station_idx.wrapping_add(1);
            s.pinned_level = None;
        }
        ToggleTour => {
            if s.tour_disabled || s.pinned_level.is_some() {
                s.tour_disabled = false;
                s.pinned_level = None;
            } else {
                s.tour_disabled = true;
            }
        }
    }
}

fn apply_mars_click(m: &mut crate::tracking::MarsCtrl, click: crate::mars_view::MarsClick) {
    use crate::mars_view::MarsClick::*;
    match click {
        View(v) => m.view = v,
        Landmark(idx) => {
            let sites = crate::mola_data::sites();
            let site = &sites[m.site_idx % sites.len()];
            if let Some(lm) = site.landmarks.get(idx) {
                m.pinned_row = Some(lm.row);
                m.pinned_col = Some(lm.col);
                m.tour_disabled = true;
            }
        }
        CycleSiteMode => {
            m.site_idx = (m.site_idx + 1) % 2;
            m.pinned_row = None;
            m.pinned_col = None;
        }
        ToggleTour => {
            if m.tour_disabled || m.pinned_row.is_some() {
                m.tour_disabled = false;
                m.pinned_row = None;
                m.pinned_col = None;
            } else {
                m.tour_disabled = true;
            }
        }
    }
}

fn apply_eclipse_click(
    e: &mut crate::tracking::EclipseCtrl,
    click: crate::eclipse_view::EclipseClick,
) {
    use crate::eclipse_view::EclipseClick::*;
    match click {
        View(v) => e.view = v,
        Eclipse(idx) => {
            e.eclipse_idx = idx.min(2);
            e.pinned_step = None;
        }
        ToggleTour => {
            if e.tour_disabled || e.pinned_step.is_some() {
                e.tour_disabled = false;
                e.pinned_step = None;
            } else {
                e.tour_disabled = true;
            }
        }
    }
}

fn find_map_pick(
    state: &ViewState,
    widget: &Widget,
    data: &dyn SnapshotLookup,
    inner: Rect,
    col: u16,
    row_y: u16,
) -> MapPick {
    let sc = scene(state, widget, data);
    match widget.kind {
        Kind::WeatherRadar => {
            let report = data.get("radar").and_then(|s| s.radar.as_deref());
            crate::radar_view::pick_storm_at(col, row_y, inner, report, sc.radar_ctrl, &sc)
                .map_or(MapPick::None, MapPick::Radar)
        }
        Kind::Flights | Kind::Satellites => {
            let Some(s) = widget.kind.source_key().and_then(|k| data.get(k)) else {
                return MapPick::None;
            };
            let off = u16::from(s.error.is_some() && inner.height > 1);
            let area = Rect::new(
                inner.x,
                inner.y + off,
                inner.width,
                inner.height.saturating_sub(off),
            );
            crate::maps::pick_point_at(col, row_y, area, widget.kind, &sc, s)
                .map_or(MapPick::None, MapPick::Tracked)
        }
        Kind::Seismology => {
            let report = data.get("seismology").and_then(|s| s.seismic.as_deref());
            crate::seismology::pick_event_at(col, row_y, inner, report, &sc)
                .map_or(MapPick::None, MapPick::Seismic)
        }
        Kind::GlobalThreats => {
            let Some(ind) = data
                .get("threats")
                .and_then(|s| s.threats.as_ref())
                .and_then(|r| r.indicators.as_ref())
            else {
                return MapPick::None;
            };
            crate::global_threats::pick_country_at(
                col,
                row_y,
                inner,
                ind,
                sc.global_threat_ctrl,
                sc.tick,
            )
            .map_or(MapPick::None, |(cc, idx)| MapPick::Country(cc, idx))
        }
        Kind::EarthContactSheet => {
            let sheet = data.get("earth-epic").and_then(|s| s.earth_epic.as_deref());
            let ctrl = sc.tracking.map(|t| t.earth).unwrap_or_default();
            crate::earth_contact_view::pick_click(col, row_y, inner, sheet, ctrl)
                .map_or(MapPick::None, MapPick::Earth)
        }
        Kind::RadioAbsorption => {
            crate::radio_view::pick_click(col, row_y, inner).map_or(MapPick::None, MapPick::Radio)
        }
        Kind::Solar if sc.aurora_ctrl.solar_page == crate::aurora_view::SolarPage::HfRadio => {
            crate::radio_view::pick_click(col, row_y, inner).map_or(MapPick::None, MapPick::Radio)
        }
        Kind::FireballArchive => {
            let events = data
                .get("fireballs")
                .and_then(|s| s.fireballs.as_deref())
                .map(Vec::as_slice);
            let ctrl = sc.tracking.map(|t| t.fireball).unwrap_or_default();
            crate::fireball_view::pick_click(col, row_y, inner, events, ctrl, sc.tick)
                .map_or(MapPick::None, MapPick::Fireball)
        }
        Kind::ExoplanetAtlas => {
            let cat = data.get("exoplanets").and_then(|s| s.exoplanets.as_deref());
            let ctrl = sc.tracking.map(|t| t.exoplanet).unwrap_or_default();
            crate::exoplanet_view::pick_click(col, row_y, inner, cat, ctrl)
                .map_or(MapPick::None, MapPick::Exoplanet)
        }
        Kind::FlybyDesk
        | Kind::Magnetometer
        | Kind::EarthRotation
        | Kind::DartTsunami
        | Kind::SoundingDesk
        | Kind::MarsRelief
        | Kind::EclipseShadow
        | Kind::OceanDrifters
        | Kind::SolarButterfly
        | Kind::SaturnOccultation
        | Kind::SubsurfaceLab
        | Kind::PolarIce
        | Kind::OceanCargo
        | Kind::CanyonRelief
        | Kind::TransitLab
        | Kind::Ridgecrest
        | Kind::Whodis
        | Kind::SolarRadio
        | Kind::AerosolPrism
        | Kind::GridEclipse
        | Kind::WaveSpectrum => find_geospace_pick(widget.kind, &sc, data, inner, col, row_y),
        other if crate::ext_registry::is_ext_kind(other) => {
            crate::ext_registry::pick_click(other, inner, col, row_y)
                .map_or(MapPick::None, MapPick::Ext)
        }
        _ => MapPick::None,
    }
}

fn find_geospace_pick(
    kind: Kind,
    sc: &SceneState,
    data: &dyn SnapshotLookup,
    inner: Rect,
    col: u16,
    row_y: u16,
) -> MapPick {
    match kind {
        Kind::FlybyDesk => {
            let cat = data.get("flyby").and_then(|s| s.flyby.as_deref());
            let ctrl = sc.tracking.map(|t| t.flyby).unwrap_or_default();
            crate::flyby_view::pick_click(col, row_y, inner, cat, ctrl, sc.tick)
                .map_or(MapPick::None, MapPick::Flyby)
        }
        Kind::Magnetometer => crate::magnetometer_view::pick_click(col, row_y, inner)
            .map_or(MapPick::None, MapPick::Mag),
        Kind::EarthRotation => {
            let days = data
                .get("earth_rotation")
                .and_then(|s| s.earth_rotation.as_deref());
            let ctrl = sc.tracking.map(|t| t.earth_rot).unwrap_or_default();
            crate::earth_rotation_view::pick_click(col, row_y, inner, days, ctrl, sc.tick)
                .map_or(MapPick::None, MapPick::EarthRot)
        }
        _ => find_planetary_pick(kind, sc, data, inner, col, row_y),
    }
}

fn find_planetary_pick(
    kind: Kind,
    sc: &SceneState,
    data: &dyn SnapshotLookup,
    inner: Rect,
    col: u16,
    row_y: u16,
) -> MapPick {
    match kind {
        Kind::DartTsunami => crate::dart_view::pick_click(col, row_y, inner)
            .map_or(MapPick::None, |c| {
                MapPick::Planetary(PlanetaryClick::Dart(c))
            }),
        Kind::SoundingDesk => {
            let ctrl = sc.tracking.map(|t| t.sounding).unwrap_or_default();
            crate::sounding_view::pick_click(col, row_y, inner, data.get("sounding"), ctrl, sc.tick)
                .map_or(MapPick::None, |c| {
                    MapPick::Planetary(PlanetaryClick::Sounding(c))
                })
        }
        Kind::MarsRelief => crate::mars_view::pick_click(col, row_y, inner)
            .map_or(MapPick::None, |c| {
                MapPick::Planetary(PlanetaryClick::Mars(c))
            }),
        Kind::EclipseShadow => crate::eclipse_view::pick_click(col, row_y, inner)
            .map_or(MapPick::None, |c| {
                MapPick::Planetary(PlanetaryClick::Eclipse(c))
            }),
        Kind::OceanDrifters if sc.tracking.is_some_and(|t| t.drifter.spurs.is_some()) => {
            crate::spurs_compare::pick(inner, col, row_y, sc).map_or(MapPick::None, |p| {
                MapPick::RdArchive(RdArchivePick::Spurs(p))
            })
        }
        Kind::OceanDrifters => crate::drifters_view::pick_click(col, row_y, inner)
            .map_or(MapPick::None, |c| {
                MapPick::Planetary(PlanetaryClick::Drifter(c))
            }),
        _ => find_rd_archive_pick(kind, inner, col, row_y, sc),
    }
}

fn find_rd_archive_pick(kind: Kind, inner: Rect, col: u16, row_y: u16, sc: &SceneState) -> MapPick {
    match kind {
        Kind::SolarButterfly => crate::butterfly_view::pick_click(inner, col, row_y)
            .map_or(MapPick::None, |c| {
                MapPick::Planetary(PlanetaryClick::Butterfly(c))
            }),
        Kind::SaturnOccultation => crate::saturn_uvis_view::pick_click(inner, col, row_y)
            .map_or(MapPick::None, |c| {
                MapPick::Planetary(PlanetaryClick::Saturn(c))
            }),
        Kind::SubsurfaceLab => crate::subsurface_view::pick_click(inner, col, row_y)
            .map_or(MapPick::None, |c| {
                MapPick::Planetary(PlanetaryClick::Subsurface(c))
            }),
        _ => find_rd_option_a_pick(kind, inner, col, row_y, sc),
    }
}

fn find_rd_option_a_pick(
    kind: Kind,
    inner: Rect,
    col: u16,
    row_y: u16,
    sc: &SceneState,
) -> MapPick {
    match kind {
        Kind::PolarIce => crate::polar_ice_view::pick(inner, col, row_y, sc)
            .map_or(MapPick::None, |p| {
                MapPick::RdArchive(RdArchivePick::PolarIce(p))
            }),
        Kind::OceanCargo => crate::ocean_cargo_view::pick(inner, col, row_y, sc)
            .map_or(MapPick::None, |p| {
                MapPick::RdArchive(RdArchivePick::OceanCargo(p))
            }),
        Kind::CanyonRelief => crate::canyon_relief::pick(inner, col, row_y, sc)
            .map_or(MapPick::None, |p| {
                MapPick::RdArchive(RdArchivePick::CanyonRelief(p))
            }),
        Kind::TransitLab => crate::transit_lab::pick(inner, col, row_y, sc)
            .map_or(MapPick::None, |p| {
                MapPick::RdArchive(RdArchivePick::TransitLab(p))
            }),
        Kind::Ridgecrest => crate::ridgecrest::pick(inner, col, row_y, sc)
            .map_or(MapPick::None, |p| {
                MapPick::RdArchive(RdArchivePick::Ridgecrest(p))
            }),
        Kind::Whodis => {
            crate::whodis_view::pick_click(inner, col, row_y).map_or(MapPick::None, MapPick::Whodis)
        }
        _ => find_rd2_pick(kind, inner, col, row_y, sc),
    }
}

fn find_rd2_pick(kind: Kind, inner: Rect, col: u16, row_y: u16, sc: &SceneState) -> MapPick {
    let pick = match kind {
        Kind::SolarRadio => {
            crate::solar_radio::pick(inner, col, row_y, sc).map(Rd2Pick::SolarRadio)
        }
        Kind::AerosolPrism => {
            crate::aerosol_prism::pick(inner, col, row_y, sc).map(Rd2Pick::AerosolPrism)
        }
        Kind::GridEclipse => {
            crate::grid_eclipse::pick(inner, col, row_y, sc).map(Rd2Pick::GridEclipse)
        }
        Kind::WaveSpectrum => {
            crate::wave_spectrum::pick(inner, col, row_y, sc).map(Rd2Pick::WaveSpectrum)
        }
        _ => None,
    };
    pick.map_or(MapPick::None, |p| MapPick::RdArchive(RdArchivePick::Rd2(p)))
}

pub fn panel_count(state: &ViewState) -> usize {
    state.enabled_widget_indices().len()
}
pub fn capacity(width: u16, height: u16) -> usize {
    if width < 64 || height < 18 {
        1
    } else if width >= 132 && height >= 28 {
        24
    } else {
        6
    }
}
pub fn picker_items(query: &str) -> Vec<Kind> {
    let terms: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
    let descriptions = query.trim().chars().nth(1).is_some();
    PANELS
        .iter()
        .copied()
        .filter(|kind| {
            terms.iter().all(|term| {
                contains_folded(kind.title(), term)
                    || contains_folded(kind.config_key(), term)
                    || (descriptions && contains_folded(kind.description(), term))
            })
        })
        .collect()
}

fn contains_folded(text: &str, lowercase_term: &str) -> bool {
    if lowercase_term.is_ascii() {
        text.as_bytes()
            .windows(lowercase_term.len())
            .any(|part| part.eq_ignore_ascii_case(lowercase_term.as_bytes()))
    } else {
        text.to_lowercase().contains(lowercase_term)
    }
}

pub fn draw(frame: &mut Frame, state: &ViewState, snapshots: &Sources) {
    let mut hits = crate::layout::HitMap::default();
    draw_with_fx(frame, state, snapshots, &mut hits, None);
}

pub fn draw_with_fx(
    frame: &mut Frame,
    state: &ViewState,
    snapshots: &Sources,
    hits: &mut crate::layout::HitMap,
    fx: Option<(&mut crate::fx::FxEngine, u32)>,
) {
    let area = frame.area();
    let pal = state.palette();
    hits.clear();
    crate::holo::kitty::set_postfx(crate::holo::postfx::PostFxConfig {
        afterglow: state.ops.afterglow,
        decay_q8: 196,
        loupe: state.ops.loupe,
        loupe_cell: state.ops.loupe_cell,
    });
    crate::holo::begin_frame(
        crate::holo::kitty::runtime_caps(),
        state.ascii,
        state.reduced_color,
        state.config.crt_scanlines,
    );
    if should_suppress_kitty(state) {
        crate::holo::kitty::suppress_frame();
    }
    let replaying = !matches!(state.ops.dvr_mode, crate::dvr::DvrMode::Live);
    crate::dvr::with_replay(replaying, || {
        crate::whodis_ctrl::with_session(Some(&state.ops.whodis_session), || {
            crate::focus::with_focus(state.ops.focus.as_ref(), || {
                theme::with_palette(pal, || {
                    theme::fill(frame.buffer_mut(), area, theme::BASE);
                    match &state.screen {
                        Screen::Settings(settings) => {
                            desk::draw_into(frame, state, snapshots, hits);
                            remap_skip(frame.buffer_mut(), area, pal);
                            settings.draw_with_state(frame, state.mode, &state.ai_usage);
                            let rect = theme::dialog_rect(area, crate::commands::MENU_SIZE);
                            crate::palette::remap_buffer(
                                frame.buffer_mut(),
                                rect,
                                settings.preview_palette(),
                            );
                        }
                        Screen::Picker { query, cursor } => {
                            dialogs::picker(frame, state, snapshots, query, *cursor);
                            remap_skip(frame.buffer_mut(), area, pal);
                        }
                        Screen::Commands { query, cursor } => {
                            desk::draw_into(frame, state, snapshots, hits);
                            remap_skip(frame.buffer_mut(), area, pal);
                            let rect = dialogs::commands(frame, state, query, *cursor);
                            crate::palette::remap_buffer(frame.buffer_mut(), rect, pal);
                        }
                        Screen::Inspector { scroll } => {
                            desk::draw_into(frame, state, snapshots, hits);
                            remap_skip(frame.buffer_mut(), area, pal);
                            let data = instance_snapshots(state, state.selected, snapshots);
                            let rect = dialogs::inspector(frame, state, &data, *scroll);
                            crate::palette::remap_buffer(frame.buffer_mut(), rect, pal);
                        }
                        Screen::Help => {
                            desk::draw_into(frame, state, snapshots, hits);
                            remap_skip(frame.buffer_mut(), area, pal);
                            let rect = dialogs::help(frame, state);
                            crate::palette::remap_buffer(frame.buffer_mut(), rect, pal);
                        }
                        _ => {
                            desk::draw_into(frame, state, snapshots, hits);
                            remap_skip(frame.buffer_mut(), area, pal);
                        }
                    }
                    if let Some((engine, dt_ms)) = fx {
                        engine.process(
                            dt_ms,
                            frame.buffer_mut(),
                            area,
                            state.config.fx_transitions && !state.paused,
                            state.reduced_color,
                        );
                    }
                    crate::holo::skip_rects(|rects| {
                        crate::fx::apply_scanlines_skip(
                            frame.buffer_mut(),
                            area,
                            pal,
                            state.config.crt_scanlines,
                            state.reduced_color,
                            rects,
                        );
                    });
                    finish_display(frame, area, state, pal);
                });
            });
        });
    });
}

fn should_suppress_kitty(state: &ViewState) -> bool {
    state.flight_search.active
        || state.ops.whodis_search.active
        || matches!(
            state.screen,
            Screen::Settings(_) | Screen::Commands { .. } | Screen::Inspector { .. } | Screen::Help
        )
}

fn remap_skip(buf: &mut ratatui::buffer::Buffer, area: Rect, pal: crate::palette::Palette) {
    crate::holo::skip_rects(|rects| {
        crate::palette::remap_buffer_skip(buf, area, pal, rects);
    });
}

fn finish_display(frame: &mut Frame, area: Rect, state: &ViewState, pal: crate::palette::Palette) {
    finish_cells(
        frame.buffer_mut(),
        area,
        state.ascii,
        state.reduced_color,
        pal,
    );
}

fn finish_cells(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    ascii: bool,
    monochrome: bool,
    pal: crate::palette::Palette,
) {
    if ascii && buf.area == area {
        // Normal terminal frames have a contiguous viewport. Combine the
        // two accessibility transforms when both are enabled.
        finish_full_viewport(buf, monochrome, pal);
        return;
    }
    if monochrome {
        for cell in &mut buf.content {
            monochrome_cell(cell, pal);
        }
    }
    if ascii {
        // Preserve the draw rectangle when it is smaller than the buffer.
        ascii_viewport(buf, area);
    }
}

fn finish_full_viewport(
    buf: &mut ratatui::buffer::Buffer,
    monochrome: bool,
    pal: crate::palette::Palette,
) {
    if monochrome {
        for cell in &mut buf.content {
            monochrome_cell(cell, pal);
            ascii_cell(cell);
        }
        return;
    }
    for cell in &mut buf.content {
        ascii_cell(cell);
    }
}

fn ascii_viewport(buf: &mut ratatui::buffer::Buffer, area: Rect) {
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                ascii_cell(cell);
            }
        }
    }
}

#[inline]
fn monochrome_cell(cell: &mut ratatui::buffer::Cell, pal: crate::palette::Palette) {
    if cell.fg == pal.base && cell.bg != pal.base {
        cell.modifier.insert(Modifier::REVERSED);
    }
    if cell.fg == pal.muted || cell.fg == pal.grid || cell.fg == pal.edge {
        cell.modifier.insert(Modifier::DIM);
    }
    cell.fg = Color::White;
    cell.bg = Color::Black;
}

#[inline]
fn ascii_cell(cell: &mut ratatui::buffer::Cell) {
    let symbol = cell.symbol();
    if !symbol.is_ascii() {
        cell.set_symbol(ascii_symbol(symbol));
    }
}

fn local_snapshot(key: &str, seed: u64, tick: u64) -> Snapshot {
    let mut snap = Snapshot {
        id: key.into(),
        source: "LOCAL DISPLAY DATA // generated in terminal".into(),
        ..Snapshot::default()
    };
    match key {
        "satellites" => {
            snap.points = (0..23).map(|i| crate::orbit::demo(i, seed, tick)).collect();
            snap.lines
                .push(format!("{} VISUAL ORBITS", snap.points.len()));
        }
        "flights" => {
            snap.points = crate::demo::aircraft(seed, tick, 36);
            snap.lines
                .push(format!("TRACKING {} AIRCRAFT", snap.points.len()));
        }
        "threats" => {
            snap.lines = vec![
                "GENERATED SOURCE COUNTS".into(),
                "192.0.2.10    142 HITS".into(),
                "198.51.100.8   87 HITS".into(),
                "203.0.113.7    53 HITS".into(),
                "192.0.2.21    24 HITS".into(),
            ];
            crate::demo::threats(&mut snap);
            snap.points = local_points(seed ^ 128, tick, 8, "NET");
        }
        "solar" => crate::demo::solar(&mut snap, seed, tick),
        "aurora" => crate::aurora_view::demo(&mut snap, seed),
        "drap" => crate::providers::demo_drap(&mut snap, seed),
        "earth-epic" => crate::providers::demo_earth_epic(&mut snap),
        "earth_rotation" => crate::providers::demo_earth_rotation(&mut snap),
        "exoplanets" => crate::providers::demo_exoplanets(&mut snap),
        "fireballs" => crate::providers::demo_fireballs(&mut snap, seed),
        "flyby" => crate::providers::demo_flyby(&mut snap),
        "magnetometer" => crate::providers::demo_magnetometer(&mut snap),
        "dart" => crate::providers::demo_dart(&mut snap),
        "sounding" => crate::providers::demo_sounding(&mut snap),
        "drifters" => crate::providers::demo_drifters(&mut snap),
        "coastal" => crate::coastal_view::demo(&mut snap),
        "grid" => crate::grid_view::demo(&mut snap),
        "river" => crate::river_view::demo(&mut snap),
        "seismology" => crate::demo::seismology(&mut snap, seed, tick),
        "radar" => crate::demo::radar(&mut snap, seed, tick),
        "moon" => {
            snap.lines = vec![
                "PHASE       WAXING GIBBOUS".into(),
                "ILLUMINATION     71%".into(),
                "NEXT EVENT    FULL MOON".into(),
            ];
            snap.values = vec![0.71];
        }
        "system" => return crate::metrics::demo::snapshot(seed, tick / 30),
        other => crate::providers::demo_ext(other, &mut snap),
    }
    snap
}

fn local_points(seed: u64, tick: u64, count: usize, label: &str) -> Vec<Point> {
    (0..count)
        .map(|i| {
            let n = mix(seed ^ i as u64);
            let lat = (n % 13000) as f64 / 100.0 - 65.0;
            let lon = ((n >> 16) % 36000) as f64 / 100.0 - 180.0 + tick as f64 / (90.0 + i as f64);
            Point {
                lat,
                lon: (lon + 180.0).rem_euclid(360.0) - 180.0,
                label: format!("{label}-{i:02}"),
                value: 1.0,
                ..Point::default()
            }
        })
        .collect()
}

fn local_stocks(snap: &mut Snapshot, seed: u64, drift: f64, symbols: &[String]) {
    let shift = drift.floor() as u64;
    for (i, symbol) in symbols.iter().enumerate() {
        let base = 70.0 + (mix(seed ^ i as u64) % 28000) as f64 / 100.0;
        let mut walk = 0.0f64;
        let mut history = Vec::with_capacity(96);
        for j in 0..96u64 {
            let h = mix(seed ^ ((i as u64) << 16) ^ (j + shift));
            let impulse = ((h % 2001) as f64 / 1000.0 - 1.0) * 0.58;
            let burst = if (h >> 16).is_multiple_of(11) {
                impulse * 1.9
            } else {
                0.0
            };
            let regime = ((j as f64 * 0.09 + drift * 0.07 + i as f64).sin()) * 0.14;
            walk = (walk * 0.96 + impulse + burst + regime).clamp(-7.5, 7.5);
            history.push((base + walk).max(1.0));
        }
        let open = history[0];
        let price = *history.last().unwrap_or(&base);
        let change = ((price - open) / open.max(1.0)) * 100.0;
        snap.lines
            .push(format!("{symbol:<6} {price:>8.2} {change:+5.1}%"));
        snap.values.push(price);
        snap.histories.insert(symbol.clone(), history);
    }
}

fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn demo_clock(tick: u64) -> u64 {
    1_791_072_000 + tick / 30
}

fn clock_string(t: u64) -> String {
    let sec = t % 86_400;
    format!("{:02}:{:02}:{:02} UTC", sec / 3600, sec / 60 % 60, sec % 60)
}

fn instance_snapshots<'a>(
    state: &ViewState,
    index: usize,
    snapshots: &'a Sources,
) -> ReadySources<'a> {
    let widget = &state.widgets()[index];
    if state.mode == Mode::Live {
        return ReadySources::Borrowed(widget_source_keys(widget.kind, state.mode).map(|key| {
            let key = key?;
            raw_widget_snapshot(snapshots, widget, key).map(|snap| (key, snap))
        }));
    }
    if state.mode == Mode::Default {
        return ready_default_sources(state, widget, snapshots);
    }
    ready_demo_sources(state, widget, snapshots)
}

fn ready_demo_sources<'a>(
    state: &ViewState,
    widget: &Widget,
    snapshots: &'a Sources,
) -> ReadySources<'a> {
    let mut keys = widget_source_keys(widget.kind, state.mode);
    keys.sort_unstable();
    let tick = widget_tick(state, widget);
    if snapshots.is_empty() {
        return ReadySources::Shared(keys.map(|key| {
            let key = key?;
            Some((key, instance_demo_shared(key, widget, state.seed, tick)))
        }));
    }
    ReadySources::Mixed(Box::new(keys.map(|key| {
        let key = key?;
        let raw = raw_widget_snapshot(snapshots, widget, key);
        let live_only = live_only_source(key);
        let snap = if let Some(found) = raw.filter(|s| live_only || s.has_observations()) {
            DisplaySnapshot::Borrowed(found)
        } else {
            demo_display_snapshot(
                key,
                widget,
                state.seed,
                tick,
                raw.and_then(|s| s.error.as_deref()),
            )
        };
        Some((key, snap))
    })))
}

fn demo_display_snapshot<'a>(
    key: &str,
    widget: &Widget,
    seed: u64,
    tick: u64,
    error: Option<&str>,
) -> DisplaySnapshot<'a> {
    let shared = instance_demo_shared(key, widget, seed, tick);
    match error {
        None => DisplaySnapshot::Shared(shared),
        Some(err) => {
            let mut owned = (*shared).clone();
            owned.error = Some(err.to_owned());
            DisplaySnapshot::Generated(Box::new(owned))
        }
    }
}

fn widget_tick(state: &ViewState, widget: &Widget) -> u64 {
    if widget.animation {
        (state.tick as f64 * widget.speed) as u64
    } else {
        0
    }
}

fn ready_default_sources<'a>(
    state: &ViewState,
    widget: &Widget,
    snapshots: &'a Sources,
) -> ReadySources<'a> {
    enum Choice<'a> {
        Borrow(&'a Snapshot),
        Generate(Option<&'a str>),
    }

    let mut keys = widget_source_keys(widget.kind, Mode::Default);
    // Retain the owned map's original ordering for consumers that visit the feeds.
    keys.sort_unstable();
    let choices = keys.map(|key| {
        let key = key?;
        let raw = raw_widget_snapshot(snapshots, widget, key);
        let live_only = live_only_source(key);
        let choice = match raw {
            Some(snap) if live_only || snap.has_observations() => Choice::Borrow(snap),
            _ if live_only || operational_system_widget(widget.kind, Mode::Default, key) => {
                return None;
            }
            _ => Choice::Generate(raw.and_then(|snap| snap.error.as_deref())),
        };
        Some((key, choice))
    });
    if choices
        .iter()
        .flatten()
        .all(|(_, choice)| matches!(choice, Choice::Borrow(_)))
    {
        return ReadySources::Borrowed(choices.map(|entry| match entry {
            Some((key, Choice::Borrow(snapshot))) => Some((key, snapshot)),
            _ => None,
        }));
    }
    ReadySources::Mixed(Box::new(choices.map(|entry| {
        let (key, choice) = entry?;
        let snapshot = match choice {
            Choice::Borrow(snapshot) => DisplaySnapshot::Borrowed(snapshot),
            Choice::Generate(error) => {
                demo_display_snapshot(key, widget, state.seed, widget_tick(state, widget), error)
            }
        };
        Some((key, snapshot))
    })))
}

fn live_only_source(key: &str) -> bool {
    matches!(
        key,
        "aurora"
            | "drap"
            | "earth-epic"
            | "exoplanets"
            | "fireballs"
            | "flyby"
            | "magnetometer"
            | "earth_rotation"
            | "dart"
            | "sounding"
            | "drifters"
            | "coastal"
            | "grid"
            | "river"
            | "air"
            | "service-status"
            | "wave"
            | "treasury"
            | "releases"
    )
}

fn widget_snapshots(state: &ViewState, widget: &Widget, snapshots: &Sources) -> Sources {
    let mut display = BTreeMap::new();
    for key in widget_source_keys(widget.kind, state.mode)
        .into_iter()
        .flatten()
    {
        let operational = operational_system_widget(widget.kind, state.mode, key);
        let live_only = live_only_source(key);
        let raw = raw_widget_snapshot(snapshots, widget, key);
        if let Some(snapshot) =
            raw.filter(|s| state.mode == Mode::Live || live_only || s.has_observations())
        {
            display.insert(key.into(), snapshot.clone());
        } else if state.mode == Mode::Demo
            || (state.mode != Mode::Live && !operational && !live_only)
        {
            let mut generated = instance_demo(key, widget, state.seed, widget_tick(state, widget));
            generated.error = raw.and_then(|s| s.error.clone());
            display.insert(key.into(), generated);
        }
    }
    display
}

fn operational_system_widget(kind: Kind, mode: Mode, key: &str) -> bool {
    mode != Mode::Demo
        && key == "system"
        && matches!(kind, Kind::Trees | Kind::Transfers | Kind::Logs)
}

fn widget_source_keys(kind: Kind, mode: Mode) -> [Option<&'static str>; 3] {
    if kind == Kind::Globe {
        [Some("satellites"), Some("flights"), Some("threats")]
    } else if kind == Kind::Solar {
        [Some("solar"), Some("aurora"), Some("drap")]
    } else if kind == Kind::AuroralOval {
        [Some("aurora"), Some("solar"), None]
    } else if kind == Kind::OceanCargo {
        [Some("ocean_ais"), Some("baltic_ais"), None]
    } else if kind == Kind::SocketMatrix {
        [Some("sockets"), Some("threats"), None]
    } else if operational_system_widget(kind, mode, "system") {
        [Some("system"), None, None]
    } else {
        [kind.source_key(), None, None]
    }
}

fn raw_widget_snapshot<'a>(
    snapshots: &'a Sources,
    widget: &Widget,
    key: &str,
) -> Option<&'a Snapshot> {
    if matches!(key, "moon" | "system") {
        snapshots.get(key)
    } else {
        snapshots.get(&format!("{}:{key}", widget.id))
    }
}
fn demo_q_tick(key: &str, tick: u64) -> u64 {
    match key {
        "satellites" | "flights" | "threats" => tick,
        "probe" => tick / 6,
        "system" | "stocks" | "weather" | "solar" | "seismology" | "radar" => tick / 30,
        _ => 0,
    }
}

fn instance_demo_shared(
    key: &str,
    widget: &crate::config::Widget,
    seed: u64,
    tick: u64,
) -> std::sync::Arc<Snapshot> {
    let q_tick = demo_q_tick(key, tick);
    let sig = demo_cache_key(key, widget, seed, q_tick);
    if let Some(cached) = demo_cache_get(sig) {
        return cached;
    }
    let built = std::sync::Arc::new(build_instance_demo(key, widget, seed, tick));
    demo_cache_put(sig, &built);
    built
}

fn instance_demo(key: &str, widget: &crate::config::Widget, seed: u64, tick: u64) -> Snapshot {
    (*instance_demo_shared(key, widget, seed, tick)).clone()
}

fn hash_probe_spec(p: &crate::probe::ProbeSpec, h: &mut impl std::hash::Hasher) {
    use std::hash::Hash;
    p.name.hash(h);
    p.unit.hash(h);
    p.warn_above.map(f64::to_bits).hash(h);
    p.crit_above.map(f64::to_bits).hash(h);
    p.warn_below.map(f64::to_bits).hash(h);
    p.crit_below.map(f64::to_bits).hash(h);
}

fn demo_cache_key(key: &str, widget: &crate::config::Widget, seed: u64, q_tick: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    seed.hash(&mut h);
    q_tick.hash(&mut h);
    match key {
        "stocks" => widget.symbols.hash(&mut h),
        "satellites" => widget.satellites.hash(&mut h),
        "weather" | "air" => {
            for c in &widget.cities {
                c.name.hash(&mut h);
            }
        }
        "service-status" => widget.status_services.hash(&mut h),
        "releases" => widget.release_repos.hash(&mut h),
        "wave" => widget.wave_station.hash(&mut h),
        "probe" => {
            if let Some(p) = &widget.probe {
                hash_probe_spec(p, &mut h);
            }
        }
        _ => {}
    }
    h.finish()
}

#[derive(Default)]
struct DemoCache {
    entries: HashMap<u64, std::sync::Arc<Snapshot>>,
    order: VecDeque<u64>,
}

const DEMO_CACHE_CAP: usize = 128;

fn demo_cache_get(sig: u64) -> Option<std::sync::Arc<Snapshot>> {
    DEMO_CACHE.with(|cache| cache.borrow().entries.get(&sig).cloned())
}

fn demo_cache_put(sig: u64, snap: &std::sync::Arc<Snapshot>) {
    DEMO_CACHE.with(|cache| {
        let mut c = cache.borrow_mut();
        if c.entries.insert(sig, std::sync::Arc::clone(snap)).is_none() {
            c.order.push_back(sig);
            while c.entries.len() > DEMO_CACHE_CAP {
                if let Some(old) = c.order.pop_front() {
                    c.entries.remove(&old);
                }
            }
        }
    });
}

thread_local! {
    static DEMO_CACHE: std::cell::RefCell<DemoCache> =
        std::cell::RefCell::new(DemoCache::default());
}

fn build_instance_demo(
    key: &str,
    widget: &crate::config::Widget,
    seed: u64,
    tick: u64,
) -> Snapshot {
    let mut local = local_snapshot(key, seed, tick);
    match key {
        "stocks" => {
            local_stocks(
                &mut local,
                seed,
                ((tick / 30) % 120) as f64,
                &widget.symbols,
            );
        }
        "weather" => crate::demo::weather(&mut local, &widget.cities, tick),
        "air" => crate::air_view::demo(&mut local, &widget.cities),
        "service-status" => crate::status_view::demo(&mut local, widget),
        "wave" => crate::wave_view::demo(&mut local, widget),
        "treasury" => crate::treasury_view::demo(&mut local),
        "releases" => crate::release_view::demo(&mut local, widget),
        "satellites" if !widget.satellites.is_empty() => {
            local.points.truncate(widget.satellites.len());
            for (point, name) in local.points.iter_mut().zip(&widget.satellites) {
                point.label = name.clone();
            }
        }
        "probe" => {
            let spec = widget.probe.clone().unwrap_or_default();
            return crate::probe::demo_snapshot(&spec, seed, tick);
        }
        _ => {}
    }
    local
}
fn observer_city<'a>(state: &'a ViewState, widget: &'a Widget) -> (&'a str, f64, f64) {
    let city = widget
        .cities
        .first()
        .or_else(|| state.config.cities.first());
    match city {
        Some(c) => (&c.name, c.lat, c.lon),
        None => ("San Francisco", 37.77, -122.42),
    }
}
fn scene<'a>(
    state: &'a ViewState,
    widget: &'a Widget,
    data: &'a dyn SnapshotLookup,
) -> SceneState<'a> {
    SceneState {
        tick: widget_tick(state, widget),
        clock: match state.ops.dvr_mode {
            crate::dvr::DvrMode::Live => state.clock(),
            crate::dvr::DvrMode::Scrub { cursor } | crate::dvr::DvrMode::Play { cursor, .. } => {
                cursor
            }
        },
        seed: state.seed,
        rotation: 0,
        mesh: widget.mesh,
        camera: state
            .orbit_cameras
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        scope_mode: state
            .scope_modes
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        plasma_mode: state
            .plasma_modes
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        plasma_salt: state.plasma_salts.get(&widget.id).copied().unwrap_or(0),
        starfield_mode: state
            .starfield_modes
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        starfield_salt: state.starfield_salts.get(&widget.id).copied().unwrap_or(0),
        matrix_mode: state
            .matrix_modes
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        matrix_salt: state.matrix_salts.get(&widget.id).copied().unwrap_or(0),
        air_projection: state
            .air_projections
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        opsec_ctrl: state
            .opsec_ctrls
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        global_threat_ctrl: state
            .global_threat_ctrls
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        seismic_ctrl: state
            .seismic_ctrls
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        radar_ctrl: state
            .radar_ctrls
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        aurora_ctrl: state
            .aurora_ctrls
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        accent: theme::ink(widget.accent.parse().unwrap_or(Color::Cyan)),
        ascii: state.ascii,
        reduced_color: state.reduced_color,
        reactive: state.config.audio_reactive,
        tracking: state.tracking.get(&widget.id),
        telemetry_page: state
            .telemetry_pages
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        telemetry_ctrl: state
            .telemetry_ctrls
            .get(&widget.id)
            .copied()
            .unwrap_or_default(),
        audio: Some(&state.audio),
        signals: Some(&state.signals),
        probe: widget.probe.as_ref(),
        observer: observer_city(state, widget),
        demo: state.mode == Mode::Demo,
        snapshots: data,
    }
}

pub(crate) fn inspector_scroll_bounds(
    state: &ViewState,
    snapshots: &Sources,
    area: Rect,
) -> (usize, usize) {
    let data = instance_snapshots(state, state.selected, snapshots);
    let body = dialogs::inspector_body(area);
    let rows = dialogs::inspector_rows(state, &data, body.width);
    let page = usize::from(body.height).max(1);
    (rows.len().saturating_sub(page), page)
}

// Public upstream guides are available even before a feed has returned.
fn with_source_guide(kind: Kind, mut lines: Vec<String>) -> Vec<String> {
    let (guide, reading) = match kind {
        Kind::Coastal => (
            "https://api.tidesandcurrents.noaa.gov/api/prod/",
            "Observed and predicted water levels share a datum; the difference is not a surge forecast.",
        ),
        Kind::RiverGauge => (
            "https://api.waterdata.usgs.gov/",
            "Streamflow and stage are gauge reports, not forecasts; recent measurements may be provisional.",
        ),
        Kind::WaveWatch => (
            "https://www.ndbc.noaa.gov/faq/measdes.shtml",
            "Buoy measurements; gaps mean missing observations, not calm water.",
        ),
        Kind::GridPulse => (
            "https://api.carbonintensity.org.uk/",
            "Great Britain: reported generation mix and forecast carbon intensity are different products.",
        ),
        Kind::AirQuality => (
            "https://open-meteo.com/en/docs/air-quality-api",
            "Modeled air quality at the selected location, not a measurement from a local station.",
        ),
        Kind::YieldCurve => (
            "https://home.treasury.gov/treasury-daily-interest-rate-xml-feed",
            "Daily Treasury reference yields are not intraday quotes.",
        ),
        Kind::Solar => (
            "https://services.swpc.noaa.gov/",
            "NOAA solar observations and a Kp outlook with observed, estimated and predicted periods.",
        ),
        Kind::AuroralOval => (
            "https://services.swpc.noaa.gov/json/ovation_aurora_latest.json",
            "NOAA SWPC OVATION short-term aurora model (0-100); not a local cloud or visibility guarantee.",
        ),
        Kind::EarthContactSheet => (
            "https://epic.gsfc.nasa.gov/about/api",
            "NASA DSCOVR EPIC natural-color sunlit Earth archive from L1 (~1.5M km); capture timestamps are archive exposures, not live video.",
        ),
        Kind::RadioAbsorption => (
            "https://services.swpc.noaa.gov/text/drap_global_frequencies.txt",
            "NOAA SWPC D-RAP model of highest HF frequency experiencing 1 dB absorption (MHz); model output, not a local propagation guarantee.",
        ),
        Kind::FireballArchive => (
            "https://ssd-api.jpl.nasa.gov/doc/fireball.html",
            "NASA/JPL CNEOS historical bolide archive (date, radiated energy, impact yield, burst altitude, and optional ECEF velocity vectors).",
        ),
        Kind::ExoplanetAtlas => (
            "https://exoplanetarchive.ipac.caltech.edu/docs/TAP/usingTAP.html",
            "NASA Exoplanet Archive confirmed nearby systems (<=15 pc, pscomppars); schematic orbital deck with conservative Kopparapu HZ bounds, not live ephemerides.",
        ),
        Kind::FlybyDesk => (
            "https://ssd-api.jpl.nasa.gov/doc/cad.html",
            "NASA/JPL SBDB Close-Approach Data API (next 21 days within 0.05 AU, TDB timescale, 3-sigma uncertainty bounds) + Apophis 2029 reference.",
        ),
        Kind::Magnetometer => (
            "https://geomag.usgs.gov/ws/docs",
            "USGS Geomagnetism 1-minute ground observatory XYZ array (CMO College, BOU Boulder, TUC Tucson) in nanotesla; gaps are never bridged.",
        ),
        Kind::EarthRotation => (
            "https://maia.usno.navy.mil/products/bulletin-a",
            "USNO/IERS Bulletin A daily Earth orientation parameters: polar motion (mas), UT1-UTC (ms), and excess length of day (ms), distinguishing IERS measured vs. forecast.",
        ),
        _ => match planetary_source_guide(kind) {
            Some(pair) => pair,
            None => return lines,
        },
    };
    lines.push("LIVE SOURCE GUIDE".into());
    lines.push(guide.into());
    lines.push(reading.into());
    lines
}

fn planetary_source_guide(kind: Kind) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        Kind::DartTsunami => (
            "https://www.ndbc.noaa.gov/dart.shtml",
            "NOAA NDBC real-time DART deep-ocean bottom-pressure buoys (46404, 46407, 46411) with harmonic tidal detrending, plus NOAA NCEI 2011 Tohoku M9.1 archive (doi:10.7289/V5F18WNS).",
        ),
        Kind::SoundingDesk => (
            "https://mesonet.agron.iastate.edu/json/raob.py",
            "Iowa Environmental Mesonet global 00Z/12Z upper-air radiosonde soundings (KUIL, KOAK, KDNR, KOKX), plus NOAA NCEI IGRA 2.2 June 2021 PNW Heat Dome benchmark.",
        ),
        Kind::MarsRelief => (
            "https://pds-geosciences.wustl.edu/missions/mgs/megdr.html",
            "NASA Mars Global Surveyor MOLA 16-ppd laser altimetry (MEGDR, 3.7 km/px) for Olympus Mons and Hebes Chasma; heights referenced to the Mars equipotential areoid.",
        ),
        Kind::EclipseShadow => (
            "https://eclipse.gsfc.nasa.gov/SEcat5/SE2001-2100.html",
            "Eclipse Predictions by Fred Espenak, NASA's GSFC (2027-08-02 Total, 2027-02-06 Annular, 2024-04-08 Total); central-line Besselian ephemeris.",
        ),
        Kind::OceanDrifters => (
            "https://erddap.aoml.noaa.gov/gdp/erddap/",
            "NOAA AOML Global Drifter Program live hourly Iridium SBD buoys (SBD_RealTime) + 2012 North Atlantic eddy archive (doi:10.25921/x46c-3620, CC BY 4.0).",
        ),
        Kind::SolarButterfly => (
            "https://solarscience.msfc.nasa.gov/greenwch.shtml",
            "NASA Marshall / Royal Greenwich Observatory / USAF SOON / NOAA 140-year sunspot area butterfly archive (CR 275-2181, 1874-2016).",
        ),
        Kind::SaturnOccultation => (
            "https://doi.org/10.17189/1523014",
            "Cassini UVIS 2008 day 111 solar ring occultation ingress (Jarmak, Becker & Colwell 2023, NASA PDS Ring-Moon Systems Node, 1,811 rows).",
        ),
        Kind::SubsurfaceLab => (
            "https://pds-geosciences.wustl.edu/m2020/urn-nasa-pds-mars2020_rimfax/",
            "NASA Mars 2020 Perseverance RIMFAX Sol 909 Jezero Crater GPR browse radargram + NASA PDS Apollo 15 & 17 1973 Lunar Heat Flow borehole temperatures.",
        ),
        other => return crate::ext_registry::source_guide(other),
    })
}

fn rd_option_a_source_lines(kind: Kind) -> Option<Vec<String>> {
    Some(match kind {
        Kind::Ridgecrest => vec![
            "USGS / 2019 RIDGECREST ARCHIVE".into(),
            crate::ridgecrest::URL.into(),
            "Single-plane inversion and separate first-week ComCat window. Modeled slip is not observed surface offset.".into(),
        ],
        Kind::Whodis => vec![
            "WHODIS v2 // WEB HOST OBSERVATORY DOMAIN INVESTIGATION SUITE".into(),
            "https://github.com/masterhej/whodis  |  RDAP / WHOIS / RFC 1035 DNS / TLS / WAPPALYZER".into(),
            "Uses installed `whodis` CLI (`CYBERCENTER_WHODIS_BIN` / PATH) with zero-dependency pure-Rust RDAP+DNS+HTTPS fallback.".into(),
        ],
        Kind::TransitLab => vec![
            "NASA KEPLER / MAST DR25 Q2 LONG CADENCE".into(),
            crate::transit_lab::URL.into(),
            "Quality-zero PDCSAP relative to the out-of-transit median; archive, not a prediction.".into(),
        ],
        Kind::CanyonRelief => vec![
            "NOAA NCEI ETOPO 2022 / 15 ARC-SECOND SURFACE MODEL".into(),
            crate::canyon_relief::URL.into(),
            "Gridded elevations relative to EGM2008. Not for navigation.".into(),
        ],
        Kind::OceanDrifters => vec![
            "NOAA AOML GLOBAL DRIFTER PROGRAM / NOAA STAR SATELLITE ALTIMETRY".into(),
            "https://erddap.aoml.noaa.gov/gdp/erddap/".into(),
            crate::spurs_compare::SOURCE.into(),
            "2012 archive: V compares paired daily buoy and geostrophic velocities.".into(),
        ],
        Kind::OceanCargo => vec![
            "KYSTVERKET REGIONAL AIS / NOAA SELECTED REPLAY".into(),
            crate::providers::ocean_ais::URL.into(),
            "FINTRAFFIC DIGITRAFFIC / GULF OF FINLAND".into(),
            crate::providers::baltic_ais::URL.into(),
            "Fintraffic data: CC BY 4.0 · filtered and joined; tracks use successive observed reports.".into(),
            crate::ocean_cargo_view::NOAA.into(),
            "Public commercial reports only; missing positions are not inferred.".into(),
        ],
        Kind::PolarIce => vec![
            "NOAA/NSIDC SEA ICE INDEX v4 / ARCHIVE".into(),
            crate::polar_ice_view::URL.into(),
            "Observed maps and official daily extent. Below 15% is unreliable; masks are not zero ice.".into(),
        ],
        _ => return rd2_source_lines(kind),
    })
}

fn rd2_source_lines(kind: Kind) -> Option<Vec<String>> {
    Some(match kind {
        Kind::SolarRadio => vec![
            "NASA WIND/WAVES / RAD2 LEVEL 2 / ARCHIVED S ANTENNA".into(),
            crate::solar_radio::URL.into(),
            "Median receiver power in V^2/Hz. Catalog timing is separate from the samples.".into(),
        ],
        Kind::AerosolPrism => vec![
            "NASA AERONET / DIRECT SUN V3 LEVEL 2.0 / ARCHIVED".into(),
            crate::aerosol_prism::URL.into(),
            "Column aerosol optical depth; not surface air quality or composition.".into(),
        ],
        Kind::GridEclipse => vec![
            "EIA-930 / REPORTED HOURS / TEXAS AND CALIFORNIA".into(),
            crate::grid_eclipse::URL.into(),
            "Archived hour-ending average MW, not live operations or an eclipse counterfactual."
                .into(),
        ],
        Kind::WaveSpectrum => vec![
            "NOAA NDBC / BUOY 46026 / ARCHIVED CAPTURES".into(),
            crate::wave_spectrum::URL.into(),
            "Measured variance density per Hz; summary displayed only at an exact UTC match."
                .into(),
        ],
        _ => return None,
    })
}

fn source_lines(kind: Kind, snapshots: &dyn SnapshotLookup, clock: u64) -> Vec<String> {
    if kind == Kind::Whodis {
        let mut lines = rd_option_a_source_lines(kind).unwrap_or_default();
        let d = crate::whodis_ctrl::with_active_session(|sess| {
            let empty = crate::whodis_ctrl::WhodisSession::default();
            crate::whodis_view::active_dossier(snapshots, sess.unwrap_or(&empty), 0)
        });
        lines.push(String::new());
        lines.extend(crate::whodis_view::inspector_lines(&d));
        return lines;
    }
    if let Some(lines) = rd_option_a_source_lines(kind) {
        return lines;
    }
    if kind == Kind::Globe {
        return globe_sources(snapshots);
    }
    if kind == Kind::PulseLog {
        return vec![
            "SIGNAL BUS / WORLD PULSE".into(),
            "Aggregates live 512-pt audio FFT, host vitality, space weather, threats, markets, probes, and provider status.".into(),
            "Hysteresis alarm rules prevent oscillation spam and keep the last 64 events in fixed memory.".into(),
        ];
    }
    if kind == Kind::Scope {
        return vec![
            "LOCAL AUDIO / PULSEAUDIO OR PIPEWIRE-PULSE".into(),
            "Modes: Waveform, 512-pt FFT Spectrum with peak-hold, and XY Lissajous (Left/Right)."
                .into(),
            "Microphone stays strictly scope-only; XY live mode is an unlocked phase display."
                .into(),
            "Both streams open while the scope is visible and close when it is hidden.".into(),
            "Offline demo uses two deterministic reference signals.".into(),
        ];
    }
    if kind == Kind::ReleaseRadar {
        let snap = snapshots.get("releases");
        let has_npm = snap
            .and_then(|s| s.release_radar.as_deref())
            .is_some_and(|r| {
                r.repos
                    .iter()
                    .any(|repo| crate::config::npm_release_name(repo).is_some())
            });
        let has_pypi = snap
            .and_then(|s| s.release_radar.as_deref())
            .is_some_and(|r| {
                r.repos
                    .iter()
                    .any(|repo| crate::config::pypi_release_name(repo).is_some())
            });
        let mut lines = vec![
            if has_npm || has_pypi {
                "RELEASE RADAR / OFFICIAL SOURCE PAGES"
            } else {
                "GITHUB / OFFICIAL STABLE RELEASE PAGES"
            }
            .into(),
        ];
        if let Some(snapshot) = snap {
            if let Some(error) = &snapshot.error {
                lines.push(format!("ERROR  {error}"));
            }
            if let Some(radar) = &snapshot.release_radar {
                for row in radar.releases.iter().filter(|r| !r.link.is_empty()) {
                    lines.push(format!("{}  {}", row.repo, row.tag));
                    lines.push(row.link.clone());
                }
            }
        }
        if has_npm {
            lines.push(
                "npm: registry latest tag, not necessarily stable. Date is checked time.".into(),
            );
        }
        if has_pypi {
            lines.push(
                "PyPI: newest upload in the project RSS feed, not necessarily stable.".into(),
            );
        }
        lines.push("Release metadata only; no packages or files downloaded.".into());
        return lines;
    }
    if kind == Kind::StatusDeck {
        use crate::model::ServiceId;
        let snapshot = snapshots.get("service-status");
        let ids = snapshot.and_then(|s| s.service_status_targets.as_deref());
        let mut lines = vec!["OFFICIAL PROVIDER STATUS PAGES".into()];
        if let Some(error) = snapshot.and_then(|s| s.error.as_deref()) {
            lines.push(format!("ERROR  {error}"));
        }
        if ids.is_none() && snapshot.and_then(|s| s.service_status.as_deref()).is_none() {
            lines.push("Supported pages (waiting for selected reports)".into());
        }
        let display = ids.map(Vec::as_slice).unwrap_or_else(|| {
            if snapshot.and_then(|s| s.service_status.as_deref()).is_some() {
                &ServiceId::DEFAULT[..]
            } else {
                &ServiceId::ALL[..]
            }
        });
        for id in display {
            lines.push(format!("{}  {}", id.name(), id.homepage()));
        }
        lines.push("These reports do not test local connectivity.".into());
        return lines;
    }
    let Some(key) = kind.source_key() else {
        if matches!(kind, Kind::MarsRelief | Kind::EclipseShadow) {
            return with_source_guide(
                kind,
                vec![
                    "PLANETARY ARCHIVE DATASET".into(),
                    "Embedded NASA PDS / GSFC observational dataset.".into(),
                ],
            );
        }
        return vec![
            "LOCAL VISUALIZATION".into(),
            "Procedural art generated in the terminal.".into(),
        ];
    };
    let Some(s) = snapshots.get(key) else {
        return with_source_guide(
            kind,
            vec![format!("FEED: {key}"), "No snapshot received yet.".into()],
        );
    };
    if s.source.starts_with("LOCAL DISPLAY DATA") {
        let mut lines = vec![
            format!("FEED       {key}"),
            "SOURCE     PROCEDURAL DISPLAY".into(),
            "Generated locally from the session seed.".into(),
        ];
        if let Some(error) = &s.error {
            lines.push(format!("REMOTE     {error}"));
        }
        return with_source_guide(kind, lines);
    }
    let mut lines = vec![
        format!("FEED       {key}"),
        format!("SOURCE     {}", s.source),
        format!("OBSERVED   {}", utc_stamp(s.observed)),
        format!("FETCHED    {}", utc_stamp(s.fetched)),
        format!("DATA AGE   {}", age(clock, s.observed)),
        format!("CACHE AGE  {}", age(clock, s.fetched)),
        format!("POINTS     {}", s.points.len()),
        format!("RECORDS    {}", s.lines.len()),
    ];
    if let Some(error) = &s.error {
        lines.push(format!("ERROR      {error}"));
    }
    if let Some(first) = s.lines.first() {
        lines.push(format!("LATEST     {first}"));
    }
    if kind == Kind::Seismology
        && let Some(report) = s.seismic.as_deref()
    {
        if let Some(coverage) = report.coverage {
            let sources = [
                ("USGS quakes / 7 day", coverage.quake_week),
                ("USGS quakes / 1 day", coverage.quake_day),
                ("NASA EONET", coverage.eonet),
                ("USGS HANS", coverage.hans),
                ("GDACS", coverage.gdacs),
            ];
            lines.extend(sources.into_iter().map(|(source, ok)| {
                format!(
                    "{:<21} {}",
                    source,
                    if ok { "RECEIVED" } else { "UNAVAILABLE" }
                )
            }));
            lines.push("Coverage describes this snapshot, including when it is cached.".into());
        } else {
            lines.push("Individual upstream results are not recorded in this snapshot.".into());
        }
        lines.push("Subsea includes catalog locations, not only reported activity.".into());
    }
    if kind == Kind::System {
        lines.push("Local Linux counters sampled once per second.".into());
        lines.push(
            "Disk rates cover whole physical devices. Network rates cover non-loopback interfaces."
                .into(),
        );
        lines.push(
            "Process CPU uses one logical CPU as 100%. Pressure is the 10-second stall average."
                .into(),
        );
    }
    if matches!(kind, Kind::Threats | Kind::GlobalThreats) {
        lines.push(
            "NETAPI     Compromised IPs CSV (CC BY 4.0) — https://netapi.com/compromised-ips/"
                .into(),
        );
        lines.push(
            "RANKING    SANS ISC top-source report volume + NetAPI 48h sensor activity.".into(),
        );
    }
    with_source_guide(kind, lines)
}

fn globe_sources(snapshots: &dyn SnapshotLookup) -> Vec<String> {
    let mut lines = vec![
        "AGGREGATE MAP".into(),
        "Overlays combine orbital, flight, and threat points.".into(),
    ];
    for key in ["satellites", "flights", "threats"] {
        let Some(s) = snapshots.get(key) else {
            lines.push(format!("{key:<11} waiting for source"));
            continue;
        };
        let origin = if s.source.starts_with("LOCAL DISPLAY DATA") {
            "procedural"
        } else {
            &s.source
        };
        lines.push(format!("{key:<11} {:>3} points  {origin}", s.points.len()));
    }
    lines.push("Threat markers show country locations. Connecting arcs are decorative.".into());
    lines
}

fn age(clock: u64, epoch: u64) -> String {
    if epoch == 0 {
        "unknown".into()
    } else {
        format!("{} s", clock.saturating_sub(epoch))
    }
}

fn utc_stamp(epoch: u64) -> String {
    if epoch == 0 {
        return "unknown".into();
    }
    let days = (epoch / 86_400) as i64;
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02} {}", clock_string(epoch))
}

fn ascii_symbol(symbol: &str) -> &'static str {
    match symbol.chars().next().unwrap_or(' ') {
        '─' | '━' | '═' | '▁' | '▂' | '▃' | '▄' | '▅' | '▆' | '▇' | '█' | '░' | '▒' | '▓' | '▀'
        | '▔' | '▎' | '▍' | '▋' | '▊' | '▉' => "-",
        '│' | '┃' | '║' | '▌' | '▐' => "|",
        '◆' | '◇' | '◉' | '◌' | '✦' | '●' | '◈' | '·' | '▘' | '▝' | '▖' | '▗' | '▛' | '▜' | '▙'
        | '▟' => "*",
        '↗' | '→' | '»' | '◢' => ">",
        '↙' | '←' => "<",
        '✓' => "v",
        '▲' => "!",
        'Ⅱ' => "I",
        '°' | 'ö' => "o",
        'Ö' => "O",
        '…' => ".",
        '–' | '—' => "-",
        '▏' => "|",
        '×' => "x",
        '▸' | '▶' | '›' => ">",
        '▞' | '╱' => "/",
        '▚' => "\\",
        '↑' => "^",
        '↓' => "v",
        c if (0x2800..=0x28ff).contains(&(c as u32)) => "*",
        _ => "+",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

    fn state() -> ViewState {
        let mut config = crate::config::Config::default();
        config.ensure_dashboards();
        ViewState {
            tick: 30,
            seed: 1,
            selected: 5,
            secondary: 6,
            nav: Default::default(),
            paused: false,
            ascii: false,
            reduced_color: false,
            mode: Mode::Demo,
            config,
            dashboard: 0,
            capacity: 6,
            screen: Screen::Dashboard,
            notice: String::new(),
            telemetry_pages: Default::default(),
            telemetry_ctrls: Default::default(),
            scope_modes: Default::default(),
            plasma_modes: Default::default(),
            plasma_salts: Default::default(),
            starfield_modes: Default::default(),
            starfield_salts: Default::default(),
            matrix_modes: Default::default(),
            matrix_salts: Default::default(),
            air_projections: Default::default(),
            flight_search: Default::default(),
            opsec_ctrls: Default::default(),
            global_threat_ctrls: Default::default(),
            seismic_ctrls: Default::default(),
            radar_ctrls: Default::default(),
            aurora_ctrls: Default::default(),
            orbit_cameras: Default::default(),
            tracking: Default::default(),
            audio: Default::default(),
            signals: Default::default(),
            ai_usage: Default::default(),
            ops: Default::default(),
        }
    }

    #[test]
    fn renders_small_compact_and_wide() {
        for (w, h) in [(50, 16), (80, 24), (160, 50)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            terminal
                .draw(|frame| draw(frame, &state(), &BTreeMap::new()))
                .unwrap();
            let buf = terminal.backend().buffer();
            assert_eq!(buf.area.width, w);
            assert_eq!(buf.area.height, h);
        }
    }

    #[test]
    fn source_guide_does_not_claim_live_data_before_a_snapshot() {
        let no_data = source_lines(Kind::AirQuality, &BTreeMap::new(), 1000);
        assert!(
            no_data
                .iter()
                .any(|line| line == "No snapshot received yet.")
        );
        assert!(no_data.iter().any(|line| line.contains("open-meteo.com")));
        assert!(
            no_data
                .iter()
                .any(|line| line.contains("not a measurement"))
        );
        let display = BTreeMap::from([(
            "wave".into(),
            Snapshot {
                source: "LOCAL DISPLAY DATA".into(),
                error: Some("No connection".into()),
                ..Snapshot::default()
            },
        )]);
        let demo = source_lines(Kind::WaveWatch, &display, 1000);
        assert!(demo.iter().any(|line| line.contains("PROCEDURAL DISPLAY")));
        assert!(demo.iter().any(|line| line.contains("No connection")));
        assert!(demo.iter().any(|line| line.contains("ndbc.noaa.gov")));
    }

    #[test]
    fn seismology_source_info_separates_received_and_unavailable_feeds() {
        let data = BTreeMap::from([(
            "seismology".into(),
            Snapshot {
                seismic: Some(std::sync::Arc::new(crate::model::SeismicReport {
                    coverage: Some(crate::model::SeismicCoverage {
                        quake_week: true,
                        hans: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            },
        )]);
        let lines = source_lines(Kind::Seismology, &data, 1000);
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("USGS quakes / 7 day") && l.ends_with("RECEIVED"))
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("USGS quakes / 1 day") && l.ends_with("UNAVAILABLE"))
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("USGS HANS") && l.ends_with("RECEIVED"))
        );
        assert!(lines.iter().any(|l| l.contains("catalog locations")));
    }

    #[test]
    fn source_info_distinguishes_local_art() {
        assert!(source_lines(Kind::Matrix, &BTreeMap::new(), 0)[0].contains("LOCAL"));
        assert_eq!(panel_count(&state()), 24);
        assert_eq!(utc_stamp(1_704_067_200), "2024-01-01 00:00:00 UTC");
        let display = BTreeMap::new();
        assert!(
            source_lines(Kind::Globe, &display, 0)
                .iter()
                .any(|s| s.contains("AGGREGATE"))
        );
    }

    fn screen(width: u16, height: u16, view: &ViewState) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| draw(frame, view, &BTreeMap::new()))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn fingerprint(buffer: &Buffer) -> u64 {
        let mut value = 0xcbf29ce484222325u64;
        for cell in &buffer.content {
            for byte in format!("{}|{:?}|{:?};", cell.symbol(), cell.fg, cell.bg).bytes() {
                value = (value ^ byte as u64).wrapping_mul(0x100000001b3);
            }
        }
        value
    }

    fn text(buffer: &Buffer) -> String {
        buffer
            .content
            .chunks(buffer.area.width as usize)
            .map(|row| {
                let line: String = row.iter().map(|cell| cell.symbol()).collect();
                format!("{}\n", line.trim_end())
            })
            .collect()
    }

    #[test]
    fn seeded_screens_are_stable() {
        let compact = screen(80, 24, &state());
        let wide = screen(160, 50, &state());
        assert_eq!(
            fingerprint(&compact),
            fingerprint(&screen(80, 24, &state()))
        );
        assert_eq!(fingerprint(&wide), fingerprint(&screen(160, 50, &state())));
        if let Some(path) = std::env::var_os("CYBERCENTER_PREVIEW_PATH") {
            std::fs::write(path, text(&compact)).unwrap();
        }
        assert!(text(&compact).contains("WIREFRAME"));
        assert!(text(&wide).contains("MARKET TAPE"));
    }

    #[test]
    fn live_missing_data_is_honest_and_ascii_is_complete() {
        let mut view = state();
        view.selected = 0;
        view.mode = Mode::Live;
        view.ascii = true;
        view.tick = 30;
        let buffer = screen(80, 24, &view);
        assert!(buffer.content.iter().all(|cell| cell.symbol().is_ascii()));
        assert!(text(&buffer).contains("AWAITING SOURCE"));
        assert!(!text(&buffer).contains("AAPL"));
    }

    #[test]
    fn sound_inputs_follow_visible_panes() {
        let mut view = state();
        assert!(!view.scope_visible());
        view.capacity = 16;
        assert!(view.scope_visible());
        view.screen = Screen::Fullscreen;
        assert!(!view.scope_visible());
        view.selected = 4;
        assert!(view.scope_visible());
        view.screen = Screen::Picker {
            query: String::new(),
            cursor: 0,
        };
        assert!(!view.scope_visible());
        view.screen = Screen::Dashboard;
        view.selected = 5;
        view.config.dashboards[0].layout = crate::layout::DeskLayout::Cinema;
        assert!(!view.scope_visible());
        view.config.dashboards[0].layout = crate::layout::DeskLayout::DualScope;
        // Anchored DualScope pairs: (0,1), (2,3), (4,5); Scope is index 4.
        view.selected = 0;
        assert!(!view.scope_visible());
        view.selected = 5;
        assert!(view.scope_visible());
    }

    #[test]
    fn replacement_keeps_position_and_number() {
        let mut view = state();
        view.selected = 4;
        view.config.dashboards[0].widgets[4].kind = Kind::Weather;
        assert_eq!(view.widget().kind, Kind::Weather);
        assert!(text(&screen(160, 50, &view)).contains("5 WEATHER"));
        assert_eq!(panel_count(&view), 24);
    }
    #[test]
    fn duplicate_instances_resolve_only_their_own_snapshots() {
        let mut view = state();
        view.config.dashboards[0].widgets[4].kind = Kind::Stocks;
        let mut snapshots = BTreeMap::new();
        for (index, price) in [(0, 10.0), (4, 20.0)] {
            let id = format!("{}:stocks", view.widgets()[index].id);
            snapshots.insert(
                id.clone(),
                Snapshot {
                    id,
                    source: "Finnhub quote".into(),
                    values: vec![price],
                    lines: vec!["Observed".into()],
                    ..Snapshot::default()
                },
            );
        }
        assert_eq!(
            instance_snapshots(&view, 0, &snapshots)["stocks"].values,
            [10.0]
        );
        assert_eq!(
            instance_snapshots(&view, 4, &snapshots)["stocks"].values,
            [20.0]
        );
    }
    #[test]
    fn default_mode_borrows_ready_data_and_keeps_the_existing_fallback() {
        let mut view = state();
        view.mode = Mode::Default;
        view.config.dashboards[0].widgets[4].kind = Kind::Flights;
        let key = format!("{}:flights", view.widgets()[4].id);
        let mut readings = Sources::from([(
            key.clone(),
            Snapshot {
                source: "Recorded observations".into(),
                points: vec![Point {
                    label: "DEMO100".into(),
                    ..Point::default()
                }],
                ..Snapshot::default()
            },
        )]);
        let drawn = instance_snapshots(&view, 4, &readings);
        assert!(std::ptr::eq(drawn.get("flights").unwrap(), &readings[&key]));
        drop(drawn);

        readings.insert(
            key,
            Snapshot {
                error: Some("Offline".into()),
                ..Snapshot::default()
            },
        );
        let drawn = instance_snapshots(&view, 4, &readings);
        let simulated = drawn.get("flights").unwrap();
        assert!(simulated.source.starts_with("LOCAL DISPLAY DATA"));
        assert_eq!(simulated.error.as_deref(), Some("Offline"));

        view.config.dashboards[0].widgets[4].kind = Kind::WaveWatch;
        let reports = Sources::new();
        let missing = instance_snapshots(&view, 4, &reports);
        assert!(matches!(missing, ReadySources::Borrowed(_)));
        assert!(missing.get("wave").is_none());
    }

    #[test]
    fn default_globe_borrows_even_when_other_feeds_need_fallback() {
        let mut view = state();
        view.mode = Mode::Default;
        view.config.dashboards[0].widgets[4].kind = Kind::Globe;
        let stem = view.widgets()[4].id.clone();
        let mut data: Sources = ["satellites", "flights", "threats"]
            .into_iter()
            .map(|key| {
                (
                    format!("{stem}:{key}"),
                    Snapshot {
                        source: format!("{key} source"),
                        lines: vec![format!("{key} reading")],
                        ..Snapshot::default()
                    },
                )
            })
            .collect();
        let borrowed = instance_snapshots(&view, 4, &data);
        let mut order = Vec::new();
        borrowed.visit(&mut |key, val| order.push((key.to_owned(), val.source.clone())));
        assert_eq!(
            order
                .iter()
                .map(|(key, _)| key.as_str())
                .collect::<Vec<_>>(),
            ["flights", "satellites", "threats"]
        );
        assert!(matches!(borrowed, ReadySources::Borrowed(_)));
        drop(borrowed);
        data.remove(&format!("{stem}:satellites"));
        let mixed = instance_snapshots(&view, 4, &data);
        assert!(matches!(mixed, ReadySources::Mixed(_)));
        assert!(std::ptr::eq(
            mixed.get("flights").unwrap(),
            &data[&format!("{stem}:flights")]
        ));
        assert!(std::ptr::eq(
            mixed.get("threats").unwrap(),
            &data[&format!("{stem}:threats")]
        ));
        let mut mixed_order = Vec::new();
        mixed.visit(&mut |key, _| mixed_order.push(key.to_owned()));
        assert_eq!(mixed_order, ["flights", "satellites", "threats"]);
        assert!(
            mixed
                .get("satellites")
                .unwrap()
                .source
                .starts_with("LOCAL DISPLAY DATA")
        );
    }

    #[test]
    fn live_globe_borrows_each_bound_feed_without_copying_tracks() {
        let mut view = state();
        view.mode = Mode::Live;
        let widget = &mut view.config.dashboards[0].widgets[4];
        widget.kind = Kind::Globe;
        let first = format!("{}:flights", widget.id);
        let second = format!("{}:satellites", widget.id);
        let unrelated = "different-widget:threats".to_owned();
        let sources = Sources::from([
            (first.clone(), Snapshot::default()),
            (second.clone(), Snapshot::default()),
            (unrelated, Snapshot::default()),
        ]);
        let ready = instance_snapshots(&view, 4, &sources);
        assert!(std::ptr::eq(
            ready.get("flights").unwrap(),
            &sources[&first]
        ));
        assert!(std::ptr::eq(
            ready.get("satellites").unwrap(),
            &sources[&second]
        ));
        assert!(ready.get("threats").is_none());
    }

    #[test]
    fn flight_search_matches_keep_feed_then_lookup_order() {
        let feed = vec![
            Point {
                label: "DEMO1".into(),
                ..Point::default()
            },
            Point {
                label: "DEMO2".into(),
                ..Point::default()
            },
        ];
        let mut search = FlightSearch {
            remote_results: vec![Point {
                label: "OTHER7".into(),
                ..Point::default()
            }],
            ..FlightSearch::default()
        };
        for query in ["", "  ", " \t\n "] {
            search.query = query.into();
            let matches = search.matches(&feed);
            assert!(matches!(matches, FlightMatches::All(_, _)));
            assert_eq!(matches.len(), 3);
            assert_eq!(matches.get(0).unwrap().label, "DEMO1");
            assert_eq!(matches.get(1).unwrap().label, "DEMO2");
            assert_eq!(matches.get(2).unwrap().label, "OTHER7");
            assert!(matches.get(3).is_none());
        }
        search.query = "DeMo2".into();
        let matches = search.matches(&feed);
        assert!(matches!(matches, FlightMatches::Filtered(_)));
        assert_eq!(matches.len(), 1);
        assert_eq!(matches.get(0).unwrap().label, "DEMO2");
    }

    #[test]
    #[ignore = "offline comparison of blank search processing"]
    fn compare_blank_flight_search_at_feed_cap() {
        use std::{hint::black_box, sync::Arc, time::Instant};

        let metadata = Arc::new(crate::model::Aircraft {
            icao: "FAKE01".into(),
            registration: "DEMO".into(),
            aircraft_type: "SIM".into(),
            description: "Synthetic flight track".into(),
            operator: "Fixture operator".into(),
            country: "Demo region".into(),
            squawk: "0000".into(),
            ..Default::default()
        });
        let points: Vec<_> = (0..4_000)
            .map(|i| Point {
                label: format!("DEMO{i:04}"),
                aircraft: Some(Arc::clone(&metadata)),
                ..Point::default()
            })
            .collect();
        let search = FlightSearch::default();
        for old in [true, false, false, true, true, false] {
            let start = Instant::now();
            for _ in 0..300 {
                let pts = black_box(&points);
                let matches = if old {
                    FlightMatches::Filtered(search.filtered_matches(pts))
                } else {
                    search.matches(pts)
                };
                black_box(matches.len());
                for index in 0..12 {
                    black_box(matches.get(index));
                }
            }
            println!(
                "filtered_blank={old} {} ns/visible-list",
                start.elapsed().as_nanos() / 300
            );
        }
    }

    #[test]
    fn paused_kitty_globe_updates_contacts_without_advancing_the_scene() {
        use crate::holo::kitty::{self, GpuCaps, GpuMode};

        let mut view = state();
        view.mode = Mode::Live;
        view.paused = true;
        let widget = &mut view.config.dashboards[0].widgets[4];
        widget.kind = Kind::Globe;
        let widget = &view.config.dashboards[0].widgets[4];
        let caps = GpuCaps {
            mode: GpuMode::KittyDirect,
            cell_w: 10,
            cell_h: 20,
        };
        let area = Rect::new(0, 0, 32, 17);
        let draw = |sources: &Sources| {
            let mut buf = ratatui::buffer::Buffer::empty(area);
            let state = scene(&view, widget, sources);
            kitty::begin_frame(caps, false, false, false);
            scenes::render(&mut buf, area, Kind::Globe, &state);
            let mut wire = Vec::new();
            kitty::flush_pending(&mut wire).unwrap();
            wire
        };
        let mut sources = Sources::from([(
            "flights".into(),
            Snapshot {
                points: vec![Point::default(); 181],
                ..Snapshot::default()
            },
        )]);
        assert!(!draw(&sources).is_empty());
        assert!(draw(&sources).is_empty());
        sources.get_mut("flights").unwrap().points[17].lat = 22.0;
        assert!(!draw(&sources).is_empty());
        assert!(draw(&sources).is_empty());
        sources.get_mut("flights").unwrap().points[180].lat = 44.0;
        assert!(draw(&sources).is_empty()); // This point is beyond the drawing cap.
        sources.remove("flights");
        assert!(!draw(&sources).is_empty());
        assert!(draw(&sources).is_empty());
        kitty::cleanup_on_exit(&mut std::io::sink());
    }

    #[test]
    fn borrowed_live_flights_match_the_copied_render() {
        let mut view = state();
        view.mode = Mode::Live;
        let widget = &mut view.config.dashboards[0].widgets[4];
        widget.kind = Kind::Flights;
        let widget = &view.config.dashboards[0].widgets[4];
        let key = format!("{}:flights", widget.id);
        let sources = Sources::from([(
            key,
            Snapshot {
                points: crate::demo::aircraft(13, 10, 240),
                ..Snapshot::default()
            },
        )]);
        let borrowed = instance_snapshots(&view, 4, &sources);
        let owned = widget_snapshots(&view, widget, &sources);
        let borrowed_view = scene(&view, widget, &borrowed);
        let mut owned_view = scene(&view, widget, &owned);
        owned_view.clock = borrowed_view.clock;
        let area = Rect::new(0, 0, 80, 24);
        let mut a = ratatui::buffer::Buffer::empty(area);
        let mut b = ratatui::buffer::Buffer::empty(area);
        scenes::render(&mut a, area, Kind::Flights, &borrowed_view);
        scenes::render(&mut b, area, Kind::Flights, &owned_view);
        assert!(a == b);
    }

    #[test]
    fn procedural_instance_settings_do_not_mix_with_observed_history() {
        let mut view = state();
        view.config.dashboards[0].widgets[0].symbols = vec!["AMD".into()];
        let empty = BTreeMap::new();
        let demo = instance_snapshots(&view, 0, &empty);
        assert!(demo["stocks"].histories.contains_key("AMD"));
        assert!(!demo["stocks"].histories.contains_key("AAPL"));
        view.mode = Mode::Live;
        assert!(!instance_snapshots(&view, 0, &BTreeMap::new()).contains_key("stocks"));
    }

    #[test]
    fn operational_panels_share_only_the_real_system_snapshot_outside_demo() {
        let mut view = state();
        for (index, kind) in [Kind::Trees, Kind::Transfers, Kind::Logs]
            .into_iter()
            .enumerate()
        {
            view.config.dashboards[0].widgets[index].kind = kind;
        }
        let system = Snapshot {
            id: "system".into(),
            source: "test host metrics".into(),
            ..Snapshot::default()
        };
        let sources = Sources::from([("system".into(), system)]);

        view.mode = Mode::Live;
        for index in 0..3 {
            assert_eq!(
                instance_snapshots(&view, index, &sources)["system"].source,
                "test host metrics"
            );
        }

        view.mode = Mode::Demo;
        for index in 0..3 {
            assert!(!instance_snapshots(&view, index, &sources).contains_key("system"));
        }

        view.mode = Mode::Default;
        assert!(!instance_snapshots(&view, 0, &BTreeMap::new()).contains_key("system"));

        view.screen = Screen::Fullscreen;
        view.selected = 0;
        assert!(view.task_table_visible());
    }
    #[test]
    fn numbered_overflow_and_custom_titles_survive_resize() {
        let mut view = state();
        view.selected = 11;
        view.config.dashboards[0].widgets[11].title = "COPY".into();
        for (width, height) in [(80, 24), (160, 50), (40, 12)] {
            assert!(text(&screen(width, height, &view)).contains("12 COPY"));
        }
    }
    #[test]
    fn tracked_maps_keep_a_visible_center_in_monochrome_and_ascii() {
        let mut view = state();
        view.screen = Screen::Fullscreen;
        view.reduced_color = true;
        for index in [6, 7] {
            view.selected = index;
            view.ascii = false;
            let unicode = screen(80, 24, &view);
            let pin = unicode
                .content
                .iter()
                .position(|c| c.symbol() == "⊕")
                .unwrap();
            view.ascii = true;
            let plain = screen(80, 24, &view);
            assert_eq!(plain.content[pin].symbol(), "+");
            for center in [&unicode.content[pin], &plain.content[pin]] {
                assert_eq!((center.fg, center.bg), (Color::White, Color::Black));
                assert!(center.modifier.contains(Modifier::BOLD));
                assert!(!center.modifier.contains(Modifier::REVERSED));
            }
        }
    }

    #[test]
    fn telemetry_pages_keep_their_metrics_in_ascii_and_monochrome() {
        use crate::telemetry::Page;
        let mut view = state();
        view.selected = 11;
        view.screen = Screen::Fullscreen;
        view.ascii = true;
        view.reduced_color = true;
        let id = view.widget().id.clone();
        for (page, reading) in [
            (Page::Overview, "MEMORY"),
            (Page::Cpu, "BUSIEST PROCESSES"),
            (Page::Io, "INTERFACES"),
        ] {
            view.telemetry_pages.insert(id.clone(), page);
            let result = screen(100, 34, &view);
            assert!(text(&result).contains(reading));
            assert!(
                result
                    .content
                    .iter()
                    .all(|c| c.symbol().is_ascii() && c.fg == Color::White && c.bg == Color::Black)
            );
        }
    }

    #[test]
    fn numeric_system_snapshot_still_draws_without_typed_observations() {
        let mut view = state();
        view.selected = 11;
        view.screen = Screen::Fullscreen;
        view.mode = Mode::Live;
        let s = Snapshot {
            id: "system".into(),
            values: vec![12.5, 37.5, 52., 20., 10., 1800., 400.],
            ..Snapshot::default()
        };
        let sources = Sources::from([("system".into(), s)]);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &view, &sources)).unwrap();
        let shown = text(terminal.backend().buffer());
        assert!(shown.contains("12.5%") && shown.contains("37.5%"));
    }

    #[test]
    fn reduced_colors_include_picker_and_settings() {
        let mut view = state();
        view.reduced_color = true;
        view.screen = Screen::Picker {
            query: String::new(),
            cursor: 0,
        };
        assert!(
            screen(80, 24, &view)
                .content
                .iter()
                .all(|c| c.fg == Color::White && c.bg == Color::Black)
        );
        view.screen = Screen::Settings(Box::new(crate::settings::Settings::new(
            &view.config,
            &crate::credentials::SavedCredentials::default(),
            0,
            None,
        )));
        assert!(
            screen(80, 24, &view)
                .content
                .iter()
                .all(|c| c.fg == Color::White && c.bg == Color::Black)
        );
    }
}

#[cfg(test)]
mod display_finish_tests {
    use super::*;
    use ratatui::buffer::Buffer;

    fn original(
        buf: &mut Buffer,
        area: Rect,
        ascii: bool,
        monochrome: bool,
        pal: crate::palette::Palette,
    ) {
        if monochrome {
            for cell in &mut buf.content {
                if cell.fg == pal.base && cell.bg != pal.base {
                    cell.modifier.insert(Modifier::REVERSED);
                }
                if cell.fg == pal.muted || cell.fg == pal.grid || cell.fg == pal.edge {
                    cell.modifier.insert(Modifier::DIM);
                }
                cell.fg = Color::White;
                cell.bg = Color::Black;
            }
        }
        if ascii {
            for y in area.y..area.y + area.height {
                for x in area.x..area.x + area.width {
                    let Some(cell) = buf.cell_mut((x, y)) else {
                        continue;
                    };
                    if !cell.symbol().is_ascii() {
                        cell.set_symbol(ascii_symbol(cell.symbol()));
                    }
                }
            }
        }
    }

    fn template(area: Rect, pal: crate::palette::Palette) -> Buffer {
        let mut buf = Buffer::empty(area);
        let symbols = ["─", "|", "測", "x", "●", " ", "∴"];
        let colors = [pal.base, pal.primary, pal.muted, pal.grid, pal.edge];
        for (i, cell) in buf.content.iter_mut().enumerate() {
            cell.set_symbol(symbols[i % symbols.len()]);
            cell.fg = colors[i % colors.len()];
            cell.bg = colors[(i / 2) % colors.len()];
            if i % 9 == 0 {
                cell.modifier.insert(Modifier::BOLD);
            }
        }
        buf
    }

    #[test]
    fn accessibility_passes_preserve_cells_in_full_and_partial_viewports() {
        let pal = crate::palette::ThemeId::PhosphorMint.palette();
        let full = Rect::new(4, 6, 20, 8);
        let initial = template(full, pal);
        for area in [full, Rect::new(5, 6, 9, 5)] {
            for (ascii, monochrome) in [(false, false), (false, true), (true, false), (true, true)]
            {
                let mut prior = initial.clone();
                let mut current = initial.clone();
                original(&mut prior, area, ascii, monochrome, pal);
                finish_cells(&mut current, area, ascii, monochrome, pal);
                assert_eq!(current, prior);
            }
        }
    }

    #[test]
    #[ignore = "offline viewport accessibility microbenchmark"]
    fn compare_ascii_monochrome_finalize() {
        use std::{hint::black_box, time::Instant};
        let pal = crate::palette::ThemeId::PhosphorMint.palette();
        let area = Rect::new(0, 0, 160, 50);
        let initial = template(area, pal);
        let mut buf = initial.clone();
        for old in [true, false, false, true, false, true, true, false] {
            let mut elapsed = 0u128;
            for _ in 0..240 {
                buf.clone_from(&initial);
                let start = Instant::now();
                if old {
                    original(black_box(&mut buf), area, true, true, pal);
                } else {
                    finish_cells(black_box(&mut buf), area, true, true, pal);
                }
                elapsed += start.elapsed().as_nanos();
                black_box(&buf);
            }
            println!("old={old}, {} ns/finalize", elapsed / 240);
        }
    }
}
