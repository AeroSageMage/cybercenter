use std::collections::BTreeMap;

use crate::{
    config::Widget,
    model::{Mode, Point, Snapshot, now},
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
type Sources = BTreeMap<String, Snapshot>;

pub enum Screen {
    Dashboard,
    Fullscreen,
    Opsec,
    Picker { query: String, cursor: usize },
    Commands { query: String, cursor: usize },
    Settings(Box<crate::settings::Settings>),
    Inspector,
    Help,
}

pub struct ViewState {
    pub tick: u64,
    pub seed: u64,
    pub selected: usize,
    pub secondary: usize,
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
    pub orbit_cameras: BTreeMap<String, crate::input::OrbitCamera>,
    pub tracking: BTreeMap<String, crate::tracking::Tracking>,
    pub audio: crate::audio::AudioFrame,
    pub signals: crate::signals::SignalBus,
}
impl ViewState {
    pub fn widgets(&self) -> &[crate::config::Widget] {
        &self.config.dashboards[self.dashboard].widgets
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
            1_791_072_000 + self.tick / 30
        } else {
            now()
        }
    }
    fn visible(&self, wanted: impl Fn(&Widget) -> bool) -> bool {
        match self.screen {
            Screen::Fullscreen => wanted(self.widget()),
            Screen::Dashboard => self.visible_in_layout(wanted),
            _ => false,
        }
    }
    fn visible_in_layout(&self, wanted: impl Fn(&Widget) -> bool) -> bool {
        use crate::layout::DeskLayout;
        let widgets = self.widgets();
        if wanted(self.widget()) {
            return true;
        }
        match self.layout() {
            DeskLayout::ControlDesk => {
                self.capacity >= 12
                    && desk::supporting(self.selected, widgets.len()).any(|i| wanted(&widgets[i]))
            }
            DeskLayout::DualScope if widgets.len() > 1 => {
                let mut other = self.secondary % widgets.len();
                if other == self.selected {
                    other = (self.selected + 1) % widgets.len();
                }
                wanted(&widgets[other])
            }
            DeskLayout::CommandGrid => {
                let cells = if self.capacity >= 12 {
                    6
                } else if self.capacity >= 6 {
                    4
                } else {
                    1
                };
                (1..cells).any(|off| wanted(&widgets[(self.selected + off) % widgets.len()]))
            }
            DeskLayout::DualScope | DeskLayout::Cinema => false,
        }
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

    pub(crate) fn opsec_key(&self) -> String {
        if matches!(self.screen, Screen::Opsec) {
            "__opsec__".into()
        } else {
            self.widget().id.clone()
        }
    }

    pub(crate) fn opsec_active(&self) -> bool {
        matches!(self.screen, Screen::Opsec) || self.widget().kind == Kind::Opsec
    }

    pub(crate) fn track(&mut self, raw: &Sources, key: crossterm::event::KeyCode) {
        use crossterm::event::KeyCode;
        if matches!(self.screen, Screen::Opsec) {
            self.track_opsec(key);
            return;
        }
        let kind = self.widget().kind;
        match kind {
            Kind::System => self.track_system(key),
            Kind::Scope if matches!(key, KeyCode::Left | KeyCode::Right) => {
                let id = self.widget().id.clone();
                let mode = self.scope_modes.entry(id).or_default();
                *mode = mode.step(key == KeyCode::Right);
            }
            Kind::Plasma => self.track_plasma(key),
            Kind::Starfield => self.track_starfield(key),
            Kind::Matrix => self.track_matrix(key),
            Kind::Opsec => self.track_opsec(key),
            Kind::GlobalThreats => self.track_global_threats(key),
            Kind::Wireframe => self.track_camera(key),
            Kind::Satellites | Kind::Flights | Kind::Weather | Kind::Stocks => {
                self.track_feed(raw, key);
            }
            _ => {}
        }
    }

    fn track_system(&mut self, key: crossterm::event::KeyCode) {
        use crossterm::event::KeyCode;
        let id = self.widget().id.clone();
        if matches!(key, KeyCode::Left | KeyCode::Right) {
            let page = self.telemetry_pages.entry(id).or_default();
            *page = page.step(key == KeyCode::Right);
            return;
        }
        let page = self.telemetry_pages.get(&id).copied().unwrap_or_default();
        self.telemetry_ctrls
            .entry(id)
            .or_default()
            .action(page, key);
    }

    fn track_feed(&mut self, raw: &Sources, key: crossterm::event::KeyCode) {
        let w = self.widget();
        let (id, kind, tick) = (w.id.clone(), w.kind, widget_tick(self, w));
        let data = widget_snapshots(self, w, raw);
        if let Some(s) = kind.source_key().and_then(|key| data.get(key)) {
            self.tracking
                .entry(id)
                .or_default()
                .action(kind, s, tick, key);
        }
    }

    fn track_camera(&mut self, key: crossterm::event::KeyCode) {
        use crossterm::event::KeyCode;
        let id = self.widget().id.clone();
        let cam = self.orbit_cameras.entry(id).or_default();
        match key {
            KeyCode::Char('+' | '=') => cam.zoom_step(1),
            KeyCode::Char('-') => cam.zoom_step(-1),
            KeyCode::Left => cam.drag(-6, 0),
            KeyCode::Right => cam.drag(6, 0),
            KeyCode::Char('t' | 'T') => cam.reset(),
            _ => {}
        }
    }

    fn track_plasma(&mut self, key: crossterm::event::KeyCode) {
        use crossterm::event::KeyCode;
        let id = self.widget().id.clone();
        match key {
            KeyCode::Left | KeyCode::Right => {
                let mode = self.plasma_modes.entry(id).or_default();
                *mode = mode.step(key == KeyCode::Right);
            }
            KeyCode::Char('t' | 'T') => {
                let salt = self.plasma_salts.entry(id).or_insert(0);
                *salt = salt.wrapping_add(1);
            }
            _ => {}
        }
    }

    fn track_starfield(&mut self, key: crossterm::event::KeyCode) {
        use crossterm::event::KeyCode;
        let id = self.widget().id.clone();
        match key {
            KeyCode::Left | KeyCode::Right => {
                let mode = self.starfield_modes.entry(id).or_default();
                *mode = mode.step(key == KeyCode::Right);
            }
            KeyCode::Char('t' | 'T') => {
                let salt = self.starfield_salts.entry(id).or_insert(0);
                *salt = salt.wrapping_add(1);
            }
            _ => {}
        }
    }

    fn track_matrix(&mut self, key: crossterm::event::KeyCode) {
        use crossterm::event::KeyCode;
        let id = self.widget().id.clone();
        match key {
            KeyCode::Left | KeyCode::Right => {
                let mode = self.matrix_modes.entry(id).or_default();
                *mode = mode.step(key == KeyCode::Right);
            }
            KeyCode::Char('t' | 'T') => {
                let salt = self.matrix_salts.entry(id).or_insert(0);
                *salt = salt.wrapping_add(1);
            }
            _ => {}
        }
    }

    fn track_opsec(&mut self, key: crossterm::event::KeyCode) {
        use crossterm::event::KeyCode;
        let id = self.opsec_key();
        let ctrl = self.opsec_ctrls.entry(id).or_default();
        match key {
            KeyCode::Left => ctrl.step_mode(false),
            KeyCode::Right | KeyCode::Char('v' | 'V') => ctrl.step_mode(true),
            KeyCode::Char('t' | 'T') => ctrl.shuffle(),
            KeyCode::Char('f' | 'F') => ctrl.trigger_strike(self.tick),
            KeyCode::Char('+' | '=') => ctrl.adjust_intensity(1),
            KeyCode::Char('-') => ctrl.adjust_intensity(-1),
            _ => {}
        }
    }
    fn track_global_threats(&mut self, key: crossterm::event::KeyCode) {
        use crate::global_threats::GlobalThreatView;
        use crossterm::event::KeyCode;
        let id = self.widget().id.clone();
        let ctrl = self.global_threat_ctrls.entry(id).or_default();
        match key {
            KeyCode::Left => {
                if ctrl.view == GlobalThreatView::Country {
                    ctrl.step_country(false);
                } else {
                    ctrl.step_view(false);
                }
            }
            KeyCode::Right => {
                if ctrl.view == GlobalThreatView::Country {
                    ctrl.step_country(true);
                } else {
                    ctrl.step_view(true);
                }
            }
            KeyCode::Char('v' | 'V') => ctrl.step_view(true),
            KeyCode::Char('t' | 'T') => ctrl.toggle_lock(),
            KeyCode::Char('f' | 'F') => ctrl.reroll_inspect(),
            _ => {}
        }
    }
    pub fn page_start(&self) -> usize {
        self.selected / self.capacity * self.capacity
    }
}
pub fn panel_count(state: &ViewState) -> usize {
    state.widgets().len()
}
pub fn capacity(width: u16, height: u16) -> usize {
    if width < 64 || height < 18 {
        1
    } else if width >= 132 && height >= 34 {
        14
    } else {
        6
    }
}
pub fn picker_items(query: &str) -> Vec<Kind> {
    PANELS
        .iter()
        .copied()
        .filter(|kind| {
            crate::commands::matches(&format!("{} {}", kind.title(), kind.config_key()), query)
        })
        .collect()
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
    crate::holo::begin_frame(
        crate::holo::kitty::runtime_caps(),
        state.ascii,
        state.reduced_color,
        state.config.crt_scanlines,
    );
    if matches!(
        state.screen,
        Screen::Settings(_) | Screen::Commands { .. } | Screen::Inspector | Screen::Help
    ) {
        crate::holo::kitty::suppress_frame();
    }
    theme::with_palette(pal, || {
        theme::fill(frame.buffer_mut(), area, theme::BASE);
        match &state.screen {
            Screen::Settings(settings) => {
                settings.draw(frame);
                crate::palette::remap_buffer(frame.buffer_mut(), area, pal);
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
            Screen::Inspector => {
                desk::draw_into(frame, state, snapshots, hits);
                remap_skip(frame.buffer_mut(), area, pal);
                let data = instance_snapshots(state, state.selected, snapshots);
                let rect = dialogs::inspector(frame, state, &data);
                crate::palette::remap_buffer(frame.buffer_mut(), rect, pal);
            }
            Screen::Help => {
                desk::draw_into(frame, state, snapshots, hits);
                remap_skip(frame.buffer_mut(), area, pal);
                let rect = dialogs::help(frame);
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
}

fn remap_skip(buf: &mut ratatui::buffer::Buffer, area: Rect, pal: crate::palette::Palette) {
    crate::holo::skip_rects(|rects| {
        crate::palette::remap_buffer_skip(buf, area, pal, rects);
    });
}

fn finish_display(frame: &mut Frame, area: Rect, state: &ViewState, pal: crate::palette::Palette) {
    if state.reduced_color {
        for cell in &mut frame.buffer_mut().content {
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
    if state.ascii {
        asciiize(frame, area);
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
        "moon" => {
            snap.lines = vec![
                "PHASE       WAXING GIBBOUS".into(),
                "ILLUMINATION     71%".into(),
                "NEXT EVENT    FULL MOON".into(),
            ];
            snap.values = vec![0.71];
        }
        "system" => return crate::metrics::demo::snapshot(seed, tick / 30),
        _ => {}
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

fn clock_string(t: u64) -> String {
    let sec = t % 86_400;
    format!("{:02}:{:02}:{:02} UTC", sec / 3600, sec / 60 % 60, sec % 60)
}

fn instance_snapshots(
    state: &ViewState,
    index: usize,
    snapshots: &BTreeMap<String, Snapshot>,
) -> std::sync::Arc<Sources> {
    let widget = &state.widgets()[index];
    let can_cache_demo =
        state.mode == Mode::Demo && (widget.kind != Kind::Moon || !snapshots.contains_key("moon"));
    if can_cache_demo {
        let tick = widget_tick(state, widget);
        let q_tick = match widget.kind {
            Kind::Moon => 0,
            Kind::System | Kind::Stocks | Kind::Weather | Kind::Solar => tick / 30,
            Kind::Satellites
            | Kind::Flights
            | Kind::Threats
            | Kind::GlobalThreats
            | Kind::Globe
            | Kind::Probe => tick,
            _ => 0,
        };
        let sig = demo_cache_key(widget.kind.config_key(), widget, state.seed, q_tick);
        if let Some(hit) = demo_sources_get(sig) {
            return hit;
        }
        let arc = std::sync::Arc::new(widget_snapshots(state, widget, snapshots));
        demo_sources_put(sig, &arc);
        return arc;
    }
    std::sync::Arc::new(widget_snapshots(state, widget, snapshots))
}

fn demo_sources_get(sig: u64) -> Option<std::sync::Arc<Sources>> {
    DEMO_SOURCES.with(|cache| {
        let borrow = cache.borrow();
        let slot = (sig as usize) & 15;
        borrow[slot]
            .as_ref()
            .filter(|(k, _)| *k == sig)
            .map(|(_, s)| std::sync::Arc::clone(s))
    })
}

fn demo_sources_put(sig: u64, sources: &std::sync::Arc<Sources>) {
    DEMO_SOURCES.with(|cache| {
        let slot = (sig as usize) & 15;
        cache.borrow_mut()[slot] = Some((sig, std::sync::Arc::clone(sources)));
    });
}

type DemoSourcesSlot = Option<(u64, std::sync::Arc<Sources>)>;

thread_local! {
    static DEMO_SOURCES: std::cell::RefCell<[DemoSourcesSlot; 16]> =
        std::cell::RefCell::new(std::array::from_fn(|_| None));
}

fn widget_tick(state: &ViewState, widget: &Widget) -> u64 {
    if widget.animation {
        (state.tick as f64 * widget.speed) as u64
    } else {
        0
    }
}

fn widget_snapshots(state: &ViewState, widget: &Widget, snapshots: &Sources) -> Sources {
    let mut display = BTreeMap::new();
    for key in [
        "stocks",
        "weather",
        "satellites",
        "flights",
        "threats",
        "solar",
        "system",
        "moon",
        "probe",
    ]
    .into_iter()
    .filter(|key| {
        uses_feed(widget.kind, key) || operational_system_widget(widget.kind, state.mode, key)
    }) {
        let operational = operational_system_widget(widget.kind, state.mode, key);
        let raw = if matches!(key, "moon" | "system") {
            snapshots.get(key)
        } else {
            snapshots.get(&format!("{}:{key}", widget.id))
        };
        if let Some(snapshot) = raw.filter(|s| state.mode == Mode::Live || s.has_observations()) {
            display.insert(key.into(), snapshot.clone());
        } else if state.mode != Mode::Live && !operational {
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

fn uses_feed(kind: Kind, key: &str) -> bool {
    if kind == Kind::Globe {
        matches!(key, "satellites" | "flights" | "threats")
    } else {
        kind.source_key() == Some(key)
    }
}
fn instance_demo(key: &str, widget: &crate::config::Widget, seed: u64, tick: u64) -> Snapshot {
    let q_tick = match key {
        "moon" => 0,
        "system" | "stocks" | "weather" | "solar" => tick / 30,
        _ => tick,
    };
    let sig = demo_cache_key(key, widget, seed, q_tick);
    if let Some(cached) = demo_cache_get(sig) {
        return cached;
    }
    let built = build_instance_demo(key, widget, seed, tick);
    demo_cache_put(sig, &built);
    built
}

fn demo_cache_key(key: &str, widget: &crate::config::Widget, seed: u64, q_tick: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    seed.hash(&mut h);
    q_tick.hash(&mut h);
    widget.id.hash(&mut h);
    widget.symbols.hash(&mut h);
    widget.satellites.hash(&mut h);
    for c in &widget.cities {
        c.name.hash(&mut h);
    }
    if let Some(p) = &widget.probe {
        p.name.hash(&mut h);
        p.unit.hash(&mut h);
    }
    h.finish()
}

fn demo_cache_get(sig: u64) -> Option<Snapshot> {
    DEMO_CACHE.with(|cache| {
        let borrow = cache.borrow();
        let slot = (sig as usize) & 15;
        borrow[slot]
            .as_ref()
            .filter(|(k, _)| *k == sig)
            .map(|(_, s)| s.clone())
    })
}

fn demo_cache_put(sig: u64, snap: &Snapshot) {
    DEMO_CACHE.with(|cache| {
        let slot = (sig as usize) & 15;
        cache.borrow_mut()[slot] = Some((sig, snap.clone()));
    });
}

thread_local! {
    static DEMO_CACHE: std::cell::RefCell<[Option<(u64, Snapshot)>; 16]> =
        std::cell::RefCell::new(std::array::from_fn(|_| None));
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
fn scene<'a>(state: &'a ViewState, widget: &'a Widget, data: &'a Sources) -> SceneState<'a> {
    SceneState {
        tick: widget_tick(state, widget),
        clock: state.clock(),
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

fn source_lines(kind: Kind, snapshots: &BTreeMap<String, Snapshot>, clock: u64) -> Vec<String> {
    if kind == Kind::Globe {
        return globe_sources(snapshots);
    }
    if kind == Kind::PulseLog {
        return vec![
            "SIGNAL BUS / WORLD PULSE".into(),
            "Aggregates live 512-pt audio FFT, host vitality, space weather, threats, markets, and probes.".into(),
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
    let Some(key) = kind.source_key() else {
        return vec![
            "LOCAL VISUALIZATION".into(),
            "Procedural art generated in the terminal.".into(),
        ];
    };
    let Some(s) = snapshots.get(key) else {
        return vec![format!("FEED: {key}"), "No snapshot received yet.".into()];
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
        return lines;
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
    lines
}

fn globe_sources(snapshots: &BTreeMap<String, Snapshot>) -> Vec<String> {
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

fn asciiize(frame: &mut Frame, area: Rect) {
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            let Some(cell) = frame.buffer_mut().cell_mut((x, y)) else {
                continue;
            };
            let symbol = cell.symbol();
            if symbol.is_ascii() {
                continue;
            }
            cell.set_symbol(ascii_symbol(symbol));
        }
    }
}

fn ascii_symbol(symbol: &str) -> &'static str {
    match symbol.chars().next().unwrap_or(' ') {
        '─' | '━' | '═' | '▁' | '▂' | '▃' | '▄' | '▅' | '▆' | '▇' | '█' | '░' | '▒' | '▓' | '▀'
        | '▔' => "-",
        '│' | '┃' | '║' | '▌' | '▐' => "|",
        '◆' | '◇' | '◉' | '◌' | '✦' | '●' | '◈' | '·' | '▘' | '▝' | '▖' | '▗' | '▛' | '▜' | '▙'
        | '▟' => "*",
        '↗' | '→' => ">",
        '↙' | '←' => "<",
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
            selected: 4,
            secondary: 5,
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
            opsec_ctrls: Default::default(),
            global_threat_ctrls: Default::default(),
            seismic_ctrls: Default::default(),
            radar_ctrls: Default::default(),
            orbit_cameras: Default::default(),
            tracking: Default::default(),
            audio: Default::default(),
            signals: Default::default(),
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
    fn source_info_distinguishes_local_art() {
        assert!(source_lines(Kind::Matrix, &BTreeMap::new(), 0)[0].contains("LOCAL"));
        assert_eq!(panel_count(&state()), 14);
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
        view.capacity = 12;
        assert!(view.scope_visible());
        view.screen = Screen::Fullscreen;
        assert!(!view.scope_visible());
        view.selected = 3;
        assert!(view.scope_visible());
        view.screen = Screen::Picker {
            query: String::new(),
            cursor: 0,
        };
        assert!(!view.scope_visible());
        view.screen = Screen::Dashboard;
        view.selected = 4;
        view.config.dashboards[0].layout = crate::layout::DeskLayout::Cinema;
        assert!(!view.scope_visible());
        view.config.dashboards[0].layout = crate::layout::DeskLayout::DualScope;
        view.secondary = 4;
        assert!(!view.scope_visible());
        view.secondary = 3;
        assert!(view.scope_visible());
    }

    #[test]
    fn replacement_keeps_position_and_number() {
        let mut view = state();
        view.config.dashboards[0].widgets[4].kind = Kind::Weather;
        assert_eq!(view.widget().kind, Kind::Weather);
        assert!(text(&screen(160, 50, &view)).contains("5 WEATHER"));
        assert_eq!(panel_count(&view), 14);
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
    fn procedural_instance_settings_do_not_mix_with_observed_history() {
        let mut view = state();
        view.config.dashboards[0].widgets[0].symbols = vec!["AMD".into()];
        let demo = instance_snapshots(&view, 0, &BTreeMap::new());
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
        for index in [5, 6] {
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
        view.selected = 9;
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
        view.selected = 9;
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
