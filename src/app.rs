use crate::{
    config::{Config, Options},
    dsp::DspScratch,
    fx::FxEngine,
    input::{MouseAction, MouseState},
    layout::HitMap,
    metrics::{Metrics, moon},
    model::{Mode, Snapshot, now},
    providers::FeedManager,
    scenes::Kind,
    ui::{FlightAction, Screen, ViewState, draw_with_fx},
};
use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, MouseEvent, MouseEventKind},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::{
    collections::BTreeMap,
    io::{self, IsTerminal, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

type FlightLookupRx = std::sync::mpsc::Receiver<(String, Result<Vec<crate::model::Point>, String>)>;

pub struct App {
    pub view: ViewState,
    pub snapshots: BTreeMap<String, Snapshot>,
    feeds: FeedManager,
    metrics: Metrics,
    audio: crate::audio::Capture,
    dsp: DspScratch,
    fx: FxEngine,
    mouse: MouseState,
    hits: HitMap,
    started: Instant,
    booted: bool,
    screen_area: ratatui::layout::Rect,
    last_dt_ms: u32,
    elapsed: Duration,
    sampled: Duration,
    rotation_elapsed: Duration,
    path: std::path::PathBuf,
    credentials: crate::credentials::SavedCredentials,
    return_fullscreen: bool,
    demo_sig_cache: Option<(u64, u64, BTreeMap<String, Snapshot>)>,
    flight_lookup_rx: Option<FlightLookupRx>,
    ai_poller: Option<crate::ai_usage::AiUsagePoller>,
    dirty: bool,
}

fn needs_host(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::System | Kind::Trees | Kind::Logs | Kind::Transfers | Kind::PulseLog
    )
}

impl App {
    pub fn new(config: &Config, options: &Options) -> Self {
        let mut config = config.clone();
        config.ensure_dashboards();
        config.ascii |= options.ascii;
        config.reduced_color |= std::env::var_os("NO_COLOR").is_some();
        if let Some(theme) = options.theme {
            config.theme = theme;
        }
        if let Some(layout) = options.layout {
            config.dashboards[0].layout = layout;
        }
        if options.fps_explicit || options.fps != 30 {
            config.fps = options.fps;
        }
        let (credentials, notice) = match crate::credentials::SavedCredentials::load() {
            Ok(value) => (value, String::new()),
            Err(error) => (crate::credentials::SavedCredentials::default(), error),
        };
        let mut signals = crate::signals::SignalBus::default();
        if options.mode == Mode::Demo {
            signals.seed_demo_pulses(1_791_072_000);
        }
        let view = ViewState {
            tick: 0,
            seed: options.seed,
            selected: 5,
            secondary: 6,
            paused: !config.animation,
            ascii: options.ascii || config.ascii,
            reduced_color: config.reduced_color || std::env::var_os("NO_COLOR").is_some(),
            mode: options.mode,
            config: config.clone(),
            dashboard: 0,
            capacity: 16,
            screen: Screen::Dashboard,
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
            orbit_cameras: Default::default(),
            tracking: Default::default(),
            audio: Default::default(),
            signals,
            ai_usage: Default::default(),
            notice,
        };
        let mut app = Self {
            view,
            snapshots: BTreeMap::new(),
            feeds: FeedManager::new(&config, options.mode),
            metrics: Metrics::new(),
            audio: Default::default(),
            dsp: DspScratch::default(),
            fx: FxEngine::new(),
            mouse: MouseState::default(),
            hits: HitMap::default(),
            started: Instant::now(),
            booted: false,
            screen_area: ratatui::layout::Rect::new(0, 0, 160, 50),
            last_dt_ms: 33,
            elapsed: Duration::ZERO,
            sampled: Duration::from_secs(2),
            rotation_elapsed: Duration::ZERO,
            path: options
                .config
                .clone()
                .unwrap_or_else(crate::config::config_path),
            credentials,
            return_fullscreen: false,
            demo_sig_cache: None,
            flight_lookup_rx: None,
            ai_poller: None,
            dirty: true,
        };
        app.rebuild_ai_poller();
        app.configure_feeds();
        app
    }
    fn feed_widgets(&self) -> Vec<crate::config::Widget> {
        self.view
            .enabled_widget_indices()
            .into_iter()
            .map(|i| self.view.widgets()[i].clone())
            .collect()
    }

    fn configure_feeds(&mut self) {
        self.view.normalize_selection();
        self.hits.clear();
        self.mouse.reset();
        self.demo_sig_cache = None;
        let widgets = self.feed_widgets();
        let resolved = crate::credentials::Credentials::resolve_with(&self.credentials, |name| {
            std::env::var(name).ok()
        });
        self.feeds.configure(&widgets, &resolved);
        self.snapshots.retain(|key, _| match key.as_str() {
            "system" => widgets.iter().any(|w| needs_host(w.kind)),
            "moon" => widgets.iter().any(|w| w.kind == Kind::Moon),
            _ => false,
        });
        for snapshot in self.feeds.poll() {
            self.snapshots.insert(snapshot.id.clone(), snapshot);
        }
    }
    pub fn update(&mut self, delta: Duration) {
        let mut changed = !self.view.paused || self.fx.is_active();
        changed |= self.poll_feeds();
        changed |= self.poll_flight_lookup();
        let listen = self.view.mode != Mode::Demo && self.view.audio_visible();
        self.audio.update(listen, &mut self.view.audio);
        self.last_dt_ms = u32::try_from(delta.as_millis())
            .unwrap_or(u32::MAX)
            .clamp(1, 45);
        let clock_changed = self.advance_clocks(delta);
        changed |= self.poll_ai_usage();
        self.sync_settings_errors();
        if self.should_step_signals(listen, changed || clock_changed) {
            self.step_signals(self.last_dt_ms);
        }
        self.step_orbit_cameras();
        if clock_changed || listen || changed {
            self.dirty = true;
        }
    }

    fn poll_ai_usage(&mut self) -> bool {
        if !self.view.config.top_bar.ai_usage {
            return self.disable_ai_usage();
        }
        if self.view.mode == Mode::Demo {
            return self.sync_demo_ai_usage();
        }
        if self.ai_poller.is_none() {
            self.start_ai_poller();
        }
        let Some(poller) = self.ai_poller.as_mut() else {
            return false;
        };
        let Some(state) = poller.poll() else {
            return false;
        };
        if state == self.view.ai_usage {
            return false;
        }
        self.view.ai_usage = state;
        true
    }

    fn disable_ai_usage(&mut self) -> bool {
        let had_poller = self.ai_poller.take().is_some();
        let next = Self::ai_usage_off();
        let changed = self.view.ai_usage != next;
        self.view.ai_usage = next;
        had_poller || changed
    }

    fn sync_demo_ai_usage(&mut self) -> bool {
        self.ai_poller = None;
        let next = crate::ai_usage::demo_ai_usage(self.view.seed, self.view.tick);
        if next == self.view.ai_usage {
            return false;
        }
        self.view.ai_usage = next;
        true
    }

    fn ai_usage_off() -> crate::ai_usage::AiUsageState {
        crate::ai_usage::AiUsageState {
            status: crate::ai_usage::AiFeedStatus::Off,
            ..Default::default()
        }
    }

    fn rebuild_ai_poller(&mut self) {
        self.ai_poller = None;
        if !self.view.config.top_bar.ai_usage {
            self.view.ai_usage = Self::ai_usage_off();
            return;
        }
        if self.view.mode == Mode::Demo {
            self.view.ai_usage = crate::ai_usage::demo_ai_usage(self.view.seed, self.view.tick);
            return;
        }
        self.view.ai_usage = crate::ai_usage::AiUsageState::default();
        self.start_ai_poller();
    }

    fn start_ai_poller(&mut self) {
        let cfg = &self.view.config.top_bar;
        let config_dir = self
            .path
            .parent()
            .map_or_else(|| std::path::PathBuf::from("."), |path| path.to_path_buf());
        self.ai_poller = Some(crate::ai_usage::AiUsagePoller::start(
            cfg.ai_source.clone(),
            cfg.ai_command.clone(),
            config_dir,
            cfg.ai_refresh_secs,
        ));
    }

    fn poll_feeds(&mut self) -> bool {
        let mut changed = false;
        for snapshot in self.feeds.poll() {
            self.snapshots.insert(snapshot.id.clone(), snapshot);
            changed = true;
        }
        changed
    }

    fn step_orbit_cameras(&mut self) {
        if self.view.config.is_channel_disabled(Kind::Wireframe) {
            return;
        }
        for cam in self.view.orbit_cameras.values_mut() {
            cam.step_damping();
        }
    }

    fn poll_flight_lookup(&mut self) -> bool {
        let Some(rx) = &self.flight_lookup_rx else {
            return false;
        };
        let Ok((query, outcome)) = rx.try_recv() else {
            return false;
        };
        self.flight_lookup_rx = None;
        if !self.view.flight_search.active {
            return false;
        }
        match outcome {
            Ok(points) if !points.is_empty() => {
                let count = points.len();
                self.view.flight_search.remote_results = points;
                self.view.flight_search.cursor = 0;
                self.view.flight_search.status =
                    format!("ADS-B FOUND {count} MATCH(ES) FOR {query}");
            }
            Ok(_) => self.view.flight_search.status = format!("NO LIVE FLIGHT FOR {query}"),
            Err(err) => self.view.flight_search.status = format!("LOOKUP ERR: {err}"),
        }
        true
    }

    fn start_flight_lookup(&mut self, query: String) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.flight_lookup_rx = Some(rx);
        std::thread::spawn(move || {
            let result = crate::providers::lookup_flight(&query);
            let _ = tx.send((query, result));
        });
    }

    fn merge_locked_flight(&mut self, point: crate::model::Point) {
        let key = format!("{}:flights", self.view.widget().id);
        let Some(snap) = self.snapshots.get_mut(&key) else {
            return;
        };
        let icao = point.aircraft.as_deref().map(|a| a.icao.as_str());
        let exists = snap.points.iter().any(|existing| {
            existing.label == point.label
                || (icao.is_some_and(|id| !id.is_empty())
                    && existing.aircraft.as_deref().map(|a| a.icao.as_str()) == icao)
        });
        if !exists {
            snap.points.push(point);
        }
    }

    fn should_step_signals(&self, listen: bool, data_updated: bool) -> bool {
        !self.view.paused || listen || (self.view.mode != Mode::Demo && data_updated)
    }

    fn sync_settings_errors(&mut self) {
        let ai_status = self.view.ai_usage.summary_line(self.view.clock());
        let Screen::Settings(settings) = &mut self.view.screen else {
            return;
        };
        settings.ai_status = ai_status;
        settings.connection_errors = self
            .snapshots
            .values()
            .filter_map(|snapshot| {
                snapshot.error.as_ref().map(|error| {
                    format!(
                        "{}: {}",
                        snapshot.id.rsplit(':').next().unwrap_or(&snapshot.source),
                        error
                    )
                })
            })
            .collect();
    }

    fn advance_clocks(&mut self, delta: Duration) -> bool {
        let mut changed = false;
        self.sampled += delta;
        if self.sampled >= Duration::from_secs(1) {
            self.sample();
            self.sampled = Duration::ZERO;
            changed = true;
        }
        if !self.view.paused {
            self.elapsed += delta;
            self.view.tick = (self.elapsed.as_secs_f64() * 30.0) as u64;
        }
        if self.view.config.rotation.enabled
            && !self.view.flight_search.active
            && matches!(self.view.screen, Screen::Dashboard)
        {
            self.rotation_elapsed += delta;
            if self.rotation_elapsed >= Duration::from_secs(self.view.config.rotation.seconds) {
                self.select_dashboard_animated(
                    (self.view.dashboard + 1) % self.view.config.dashboards.len(),
                    false,
                );
                changed = true;
            }
        }
        changed
    }

    fn step_signals(&mut self, dt_ms: u32) {
        let clock = self.view.clock();
        let (samples, active) = if self.view.mode == Mode::Demo {
            let demo = crate::audio::Lane::demo(0, self.view.tick);
            (demo.samples, true)
        } else {
            let spk = &self.view.audio.lanes[1];
            let mic = &self.view.audio.lanes[0];
            let active = matches!(spk.status, "LIVE") || matches!(mic.status, "LIVE");
            let samples = if spk.status == "LIVE" {
                spk.samples
            } else {
                mic.samples
            };
            (samples, active)
        };
        if self.view.mode == Mode::Demo {
            let sec = self.view.tick / 30;
            let stale = self
                .demo_sig_cache
                .as_ref()
                .is_none_or(|(s, t, _)| *s != self.view.seed || *t != sec);
            if stale {
                let built = self.demo_signal_snapshots();
                self.demo_sig_cache = Some((self.view.seed, sec, built));
            }
            let snaps = &self.demo_sig_cache.as_ref().unwrap().2;
            self.view
                .signals
                .step(&mut self.dsp, dt_ms, clock, &samples, active, snaps);
        } else {
            self.view.signals.step(
                &mut self.dsp,
                dt_ms,
                clock,
                &samples,
                active,
                &self.snapshots,
            );
        }
        if self.fx_enabled()
            && let Some((_, critical)) = self.view.signals.last_alert_kind
        {
            self.fx.trigger_pulse(self.screen_area, critical);
        }
    }
    fn demo_signal_snapshots(&self) -> BTreeMap<String, Snapshot> {
        let mut snaps = BTreeMap::new();
        if !self.view.config.is_channel_disabled(Kind::Solar) {
            let mut solar = Snapshot::default();
            crate::demo::solar(&mut solar, self.view.seed, self.view.tick);
            snaps.insert("solar".into(), solar);
        }
        if !self.view.config.is_channel_disabled(Kind::System) {
            snaps.insert(
                "system".into(),
                crate::metrics::demo::snapshot(self.view.seed, self.view.tick / 30),
            );
        }
        snaps
    }
    fn select_dashboard(&mut self, index: usize) {
        self.select_dashboard_animated(index, true);
    }
    fn select_dashboard_animated(&mut self, index: usize, animate: bool) {
        if index >= self.view.config.dashboards.len() {
            return;
        }
        let changed = self.view.dashboard != index;
        self.view.dashboard = index;
        self.rotation_elapsed = Duration::ZERO;
        self.view.screen = Screen::Dashboard;
        if changed {
            self.configure_feeds();
            if animate {
                self.trigger_switch_fx();
            }
        }
    }
    fn fx_enabled(&self) -> bool {
        self.view.config.fx_transitions && !self.view.reduced_color
    }
    fn trigger_switch_fx(&mut self) {
        if self.fx_enabled() {
            let seed = (self.view.seed ^ self.view.tick) as u32;
            self.fx
                .trigger_switch(self.screen_area, self.view.palette(), seed);
        }
    }
    pub fn resize(&mut self, width: u16, height: u16) {
        self.view.capacity = crate::ui::capacity(width, height);
        self.screen_area = ratatui::layout::Rect::new(0, 0, width, height);
        self.hits.clear();
        self.mouse.reset();
        self.dirty = true;
    }
    fn sample(&mut self) {
        let timestamp = if self.view.mode == Mode::Demo {
            1_791_072_000 + self.view.tick / 30
        } else {
            now()
        };
        let enabled = self.view.enabled_widget_indices();
        if enabled
            .iter()
            .any(|&i| self.view.widgets()[i].kind == Kind::Moon)
        {
            self.snapshots.insert("moon".into(), moon(timestamp));
        }
        // Demo scenes remain deterministic, including the host-telemetry panel.
        if self.view.mode != Mode::Demo
            && enabled
                .iter()
                .any(|&i| needs_host(self.view.widgets()[i].kind))
        {
            self.snapshots.insert(
                "system".into(),
                self.metrics
                    .sample_with_tasks(self.view.task_table_visible()),
            );
        }
    }
    pub fn key(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return false;
        }
        if key.modifiers.contains(event::KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c' | 'C'))
        {
            return true;
        }
        self.dirty = true;
        if self.view.flight_search.active {
            if key.modifiers.contains(event::KeyModifiers::CONTROL) {
                return false;
            }
            match self.view.flight_key(&self.snapshots, key.code) {
                FlightAction::Locked(point) => self.merge_locked_flight(point),
                FlightAction::Lookup(query) => self.start_flight_lookup(query),
                FlightAction::None => {}
            }
            return false;
        }
        match self.view.screen {
            Screen::Picker { .. } | Screen::Commands { .. } => {
                self.search_key(key.code);
                false
            }
            Screen::Settings(_) => {
                self.settings_key(key);
                false
            }
            _ if key.modifiers.contains(event::KeyModifiers::CONTROL)
                && key.code == KeyCode::Char('k') =>
            {
                self.open_commands();
                false
            }
            _ => self.control(key.code),
        }
    }
    pub fn paste(&mut self, text: &str) {
        self.dirty = true;
        if self.view.flight_search.active {
            self.view.flight_search.append(text);
            return;
        }
        match &mut self.view.screen {
            Screen::Picker { query, cursor } | Screen::Commands { query, cursor } => {
                let remaining = 80_usize.saturating_sub(query.chars().count());
                query.extend(text.chars().filter(|c| !c.is_control()).take(remaining));
                *cursor = 0;
            }
            Screen::Settings(settings) => settings.paste(text),
            _ => {}
        }
    }
    fn screen_tracks(&self) -> bool {
        matches!(self.view.screen, Screen::Dashboard | Screen::Fullscreen)
            && !self
                .view
                .config
                .is_channel_disabled(self.view.widget().kind)
    }
    fn fire_action(&mut self, key: KeyCode) {
        match self.view.widget().kind {
            Kind::Flights => self.open_flight_search(),
            _ if key == KeyCode::Char('/') => {}
            Kind::Opsec => {
                self.view.track(&self.snapshots, key);
                self.fx.trigger_pulse(self.screen_area, false);
            }
            Kind::GlobalThreats | Kind::Seismology | Kind::WeatherRadar => {
                self.view.track(&self.snapshots, key)
            }
            _ => {}
        }
    }
    fn open_flight_search(&mut self) {
        if self.screen_tracks() && self.view.widget().kind == Kind::Flights {
            self.view.flight_search = crate::ui::FlightSearch {
                active: true,
                ..Default::default()
            };
            self.mouse.reset();
        }
    }
    fn system_scroll(&self) -> bool {
        matches!(self.view.screen, Screen::Fullscreen)
            && self.view.widget().kind == Kind::System
            && self.view.telemetry_pages.get(&self.view.widget().id)
                == Some(&crate::telemetry::Page::Tasks)
    }
    fn control(&mut self, key: KeyCode) -> bool {
        match key {
            KeyCode::Char('q' | 'Q') => return true,
            KeyCode::Left
            | KeyCode::Right
            | KeyCode::Char('v' | 'V' | '+' | '=' | '-' | 't' | 'T')
                if self.screen_tracks() =>
            {
                self.view.track(&self.snapshots, key)
            }
            KeyCode::Char('f' | 'F' | '/') if self.screen_tracks() => {
                self.fire_action(key);
            }
            KeyCode::Up | KeyCode::Down if self.system_scroll() => {
                self.view.track(&self.snapshots, key)
            }
            KeyCode::Tab | KeyCode::Down => self.select_widget(1),
            KeyCode::BackTab | KeyCode::Up => self.select_widget(-1),
            KeyCode::PageDown => self.page(1),
            KeyCode::PageUp => self.page(-1),
            KeyCode::Enter => {
                self.view.screen = if matches!(self.view.screen, Screen::Fullscreen) {
                    Screen::Dashboard
                } else {
                    Screen::Fullscreen
                };
                self.fx.trigger_focus(self.screen_area, self.view.palette());
            }
            KeyCode::Esc if matches!(self.view.screen, Screen::Inspector | Screen::Help) => {
                self.return_screen()
            }
            KeyCode::Esc => self.view.screen = Screen::Dashboard,
            KeyCode::F(index) => self.select_dashboard(index.saturating_sub(1) as usize),
            KeyCode::Char(c) => self.character(c.to_ascii_lowercase()),
            _ => {}
        }
        false
    }
    fn select_widget(&mut self, direction: isize) {
        if self.view.capacity == 1 {
            self.page(direction);
            return;
        }
        let enabled = self.view.enabled_widget_indices();
        let Some(pos) = enabled.iter().position(|&i| i == self.view.selected) else {
            self.view.normalize_selection();
            return;
        };
        let start = self.view.page_start();
        let count = self.view.capacity.min(enabled.len() - start);
        let offset = ((pos - start) as isize + direction).rem_euclid(count as isize);
        self.view.selected = enabled[start + offset as usize];
    }
    fn page(&mut self, direction: isize) {
        let enabled = self.view.enabled_widget_indices();
        let Some(pos) = enabled.iter().position(|&i| i == self.view.selected) else {
            self.view.normalize_selection();
            return;
        };
        let size = self.view.capacity;
        let pages = enabled.len().div_ceil(size);
        let page = (pos as isize / size as isize + direction).rem_euclid(pages as isize);
        self.view.selected = enabled[(page as usize * size + pos % size).min(enabled.len() - 1)];
    }
    fn character(&mut self, c: char) {
        if let Some(digit) = c.to_digit(10) {
            let pos = (digit as usize + 9) % 10;
            if let Some(&index) = self.view.enabled_widget_indices().get(pos) {
                self.view.selected = index;
                self.view.screen = Screen::Fullscreen;
            }
            return;
        }
        if self.navigation_character(c) || self.observatory_character(c) {
            return;
        }
        match c {
            ' ' => {
                self.view.paused = !self.view.paused;
                self.view.config.animation = !self.view.paused;
            }
            'a' if self.screen_tracks() => self.open_overlay(Screen::Inspector),
            'z' | '?' => self.open_overlay(Screen::Help),
            '~' | '`' => self.open_commands(),
            'd' if self.screen_tracks() => self.cycle_mesh(),
            'c' => {
                self.view.reduced_color = !self.view.reduced_color;
                self.view.config.reduced_color = self.view.reduced_color;
            }
            _ => {}
        }
    }
    fn navigation_character(&mut self, c: char) -> bool {
        match c {
            'l' => {
                self.view.config.rotation.enabled = !self.view.config.rotation.enabled;
                self.rotation_elapsed = Duration::ZERO;
                self.persist();
            }
            ']' => {
                self.select_dashboard((self.view.dashboard + 1) % self.view.config.dashboards.len())
            }
            '[' => self.select_dashboard(
                (self.view.dashboard + self.view.config.dashboards.len() - 1)
                    % self.view.config.dashboards.len(),
            ),
            'r' => {
                self.open_overlay(Screen::Picker {
                    query: String::new(),
                    cursor: 0,
                });
            }
            's' | 'g' => self.open_settings(c == 's'),
            _ => return false,
        }
        true
    }
    fn observatory_character(&mut self, c: char) -> bool {
        match c {
            'e' => self.cycle_theme(),
            'w' => self.cycle_layout(),
            'x' => {
                self.view.config.crt_scanlines = !self.view.config.crt_scanlines;
                self.persist();
            }
            'b' => {
                self.view.config.audio_reactive = !self.view.config.audio_reactive;
                self.persist();
            }
            'u' => self.toggle_ai_usage(),
            'h' | 'j' | 'k'
                if self.screen_tracks()
                    && self.view.widget().kind == crate::scenes::Kind::Wireframe =>
            {
                self.orbit_key(c);
            }
            _ => return false,
        }
        true
    }
    fn orbit_key(&mut self, c: char) {
        let id = self.view.widget().id.clone();
        let cam = self.view.orbit_cameras.entry(id).or_default();
        match c {
            'h' => cam.drag(-6, 0),
            'j' => cam.drag(0, 6),
            'k' => cam.drag(0, -6),
            _ => {}
        }
    }
    fn toggle_ai_usage(&mut self) {
        self.view.config.top_bar.ai_usage = !self.view.config.top_bar.ai_usage;
        self.persist();
        self.rebuild_ai_poller();
    }
    fn cycle_top_bar_style(&mut self) {
        self.view.config.top_bar.style = self.view.config.top_bar.style.next();
        self.persist();
    }
    fn open_top_bar_settings(&mut self) {
        self.open_settings(false);
        if let Screen::Settings(settings) = &mut self.view.screen {
            settings.show_top_bar();
        }
    }
    fn cycle_theme(&mut self) {
        self.view.config.theme = self.view.config.theme.next();
        self.persist();
        let seed = (self.view.seed ^ self.view.tick) as u32;
        self.fx
            .trigger_theme(self.screen_area, self.view.palette(), seed);
    }
    fn cycle_layout(&mut self) {
        let next = self.view.config.dashboards[self.view.dashboard]
            .layout
            .next();
        self.view.config.dashboards[self.view.dashboard].layout = next;
        self.persist();
        self.trigger_switch_fx();
    }
    pub fn mouse_event(&mut self, event: MouseEvent) {
        if self.view.flight_search.active || !self.screen_tracks() {
            return;
        }
        let now_ms = self.started.elapsed().as_millis() as u64;
        let action = self.mouse.handle(event, &self.hits, now_ms);
        self.dirty |= action != MouseAction::None;
        self.apply_mouse_action_at(action, event.column, event.row);
    }
    #[cfg(test)]
    fn apply_mouse_action(&mut self, action: MouseAction) {
        self.apply_mouse_action_at(action, 0, 0);
    }
    fn apply_mouse_action_at(&mut self, action: MouseAction, col: u16, row: u16) {
        if matches!(
            action,
            MouseAction::SelectOpsecTab(_) | MouseAction::TriggerOpsecStrike
        ) && (!self.screen_tracks() || self.view.widget().kind != Kind::Opsec)
        {
            return;
        }
        match action {
            MouseAction::FocusPane(index) => {
                if index == self.view.selected {
                    if let Some(inner) = self.hits.focused_inner {
                        self.view.pick_map_item(&self.snapshots, inner, col, row);
                    }
                } else {
                    self.focus_pane(index);
                }
            }
            MouseAction::ToggleFullscreen(index) => {
                self.focus_pane(index);
                self.control(KeyCode::Enter);
            }
            MouseAction::CycleLayout => self.cycle_layout(),
            MouseAction::CycleTheme => self.cycle_theme(),
            MouseAction::SelectScopeTab(tab) => {
                let id = self.view.widget().id.clone();
                self.view
                    .scope_modes
                    .insert(id, crate::scope::ScopeMode::from_index(tab));
            }
            MouseAction::SelectTelemetryTab(tab) => {
                let id = self.view.widget().id.clone();
                self.view
                    .telemetry_pages
                    .insert(id, crate::telemetry::Page::from_index(tab));
            }
            MouseAction::SelectPlasmaTab(tab) => {
                let id = self.view.widget().id.clone();
                self.view
                    .plasma_modes
                    .insert(id, crate::plasma::PlasmaMode::from_index(tab));
            }
            MouseAction::SelectStarfieldTab(tab) => {
                let id = self.view.widget().id.clone();
                self.view
                    .starfield_modes
                    .insert(id, crate::starfield::StarfieldMode::from_index(tab));
            }
            MouseAction::SelectMatrixTab(tab) => {
                let id = self.view.widget().id.clone();
                self.view
                    .matrix_modes
                    .insert(id, crate::matrix::MatrixMode::from_index(tab));
            }
            MouseAction::SelectAirProjTab(tab) => {
                let id = self.view.widget().id.clone();
                self.view
                    .air_projections
                    .insert(id, crate::map_proj::AirProjection::from_index(tab));
            }
            MouseAction::SelectGlobalThreatTab(tab) => {
                let id = self.view.widget().id.clone();
                self.view.global_threat_ctrls.entry(id).or_default().view =
                    crate::global_threats::GlobalThreatView::from_index(tab);
            }
            MouseAction::SelectSeismicTab(tab) => {
                let id = self.view.widget().id.clone();
                let ctrl = self.view.seismic_ctrls.entry(id).or_default();
                ctrl.view = crate::seismology::SeismicView::from_index(tab);
                ctrl.cursor = 0;
            }
            MouseAction::SelectRadarTab(tab) => {
                let id = self.view.widget().id.clone();
                self.view.radar_ctrls.entry(id).or_default().view =
                    crate::radar_view::RadarView::from_index(tab);
            }
            MouseAction::SelectRadarProjTab(tab) => {
                let id = self.view.widget().id.clone();
                let ctrl = self.view.radar_ctrls.entry(id).or_default();
                ctrl.view = crate::radar_view::RadarView::Cyclone;
                ctrl.projection = crate::map_proj::AirProjection::from_index(tab);
            }
            MouseAction::OpenFlightSearch => self.open_flight_search(),
            MouseAction::ToggleTour => self.view.track(&self.snapshots, KeyCode::Char('t')),
            MouseAction::SelectTrackItem(idx) => {
                self.view.select_track_item(&self.snapshots, idx);
            }
            MouseAction::SelectOpsecTab(tab) => {
                let id = self.view.widget().id.clone();
                self.view.opsec_ctrls.entry(id).or_default().mode =
                    crate::opsec::OpsecMode::from_index(tab);
            }
            MouseAction::TriggerOpsecStrike => {
                let id = self.view.widget().id.clone();
                self.view
                    .opsec_ctrls
                    .entry(id)
                    .or_default()
                    .trigger_strike(self.view.tick);
                self.fx.trigger_pulse(self.screen_area, false);
            }
            MouseAction::ScrollChannel(delta) => self.select_widget(if delta > 0 { -1 } else { 1 }),
            MouseAction::ScrollPane { index, delta } => self.scroll_pane(index, delta),
            MouseAction::DragPane { index, dx, dy } => self.drag_pane(index, dx, dy),
            MouseAction::None | MouseAction::EndDrag => {}
        }
    }
    fn focus_pane(&mut self, index: usize) {
        if self.view.enabled_widget_indices().contains(&index) && index != self.view.selected {
            self.view.secondary = self.view.selected;
            self.view.selected = index;
        }
    }
    fn scroll_pane(&mut self, index: usize, delta: i8) {
        self.focus_pane(index);
        let key = if delta > 0 {
            KeyCode::Char('+')
        } else {
            KeyCode::Char('-')
        };
        let kind = self.view.widget().kind;
        if matches!(
            kind,
            crate::scenes::Kind::Wireframe
                | crate::scenes::Kind::Satellites
                | crate::scenes::Kind::Flights
                | Kind::Seismology
                | Kind::WeatherRadar
        ) {
            self.view.track(&self.snapshots, key);
        } else if kind == crate::scenes::Kind::System
            && matches!(self.view.screen, Screen::Fullscreen)
            && self.view.task_table_visible()
        {
            let dir = if delta > 0 {
                KeyCode::Up
            } else {
                KeyCode::Down
            };
            self.view.track(&self.snapshots, dir);
        } else {
            let dir = if delta > 0 {
                KeyCode::Left
            } else {
                KeyCode::Right
            };
            self.view.track(&self.snapshots, dir);
        }
    }
    fn drag_pane(&mut self, index: usize, dx: i16, dy: i16) {
        self.focus_pane(index);
        let kind = self.view.widget().kind;
        let can_orbit = kind == crate::scenes::Kind::Wireframe
            || kind == Kind::Seismology
            || (kind == Kind::WeatherRadar
                && self
                    .view
                    .radar_ctrls
                    .get(&self.view.widget().id)
                    .is_some_and(|c| c.view == crate::radar_view::RadarView::Global));
        if can_orbit {
            let id = self.view.widget().id.clone();
            self.view.orbit_cameras.entry(id).or_default().drag(dx, dy);
        }
    }
    fn persist(&mut self) {
        self.view.notice = self.view.config.save(&self.path).err().unwrap_or_default();
    }
    fn return_screen(&mut self) {
        self.view.screen = if self.return_fullscreen {
            Screen::Fullscreen
        } else {
            Screen::Dashboard
        };
    }
    fn open_overlay(&mut self, screen: Screen) {
        match self.view.screen {
            Screen::Dashboard => self.return_fullscreen = false,
            Screen::Fullscreen => self.return_fullscreen = true,
            _ => {}
        }
        self.view.screen = screen;
    }
    fn open_commands(&mut self) {
        self.open_overlay(Screen::Commands {
            query: String::new(),
            cursor: 0,
        });
    }
    fn search_key(&mut self, code: KeyCode) {
        if let Screen::Commands { query, .. } = &self.view.screen {
            if matches!(code, KeyCode::Tab | KeyCode::BackTab)
                || (query.is_empty() && code == KeyCode::Char('2'))
            {
                self.open_settings(false);
                return;
            }
            if query.is_empty() && code == KeyCode::Char('1') {
                return;
            }
        }
        self.search_input(code);
    }
    fn search_input(&mut self, code: KeyCode) {
        let count = match &self.view.screen {
            Screen::Commands { query, .. } => crate::commands::items(&self.view, query).len(),
            Screen::Picker { query, .. } => crate::ui::picker_items(query).len(),
            _ => return,
        };
        let (query, cursor) = match &mut self.view.screen {
            Screen::Commands { query, cursor } | Screen::Picker { query, cursor } => {
                (query, cursor)
            }
            _ => return,
        };
        match code {
            KeyCode::Esc => self.return_screen(),
            KeyCode::Up | KeyCode::BackTab => *cursor = cursor.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => *cursor = (*cursor + 1).min(count.saturating_sub(1)),
            KeyCode::Enter => self.accept_search(),
            KeyCode::Backspace => {
                query.pop();
                *cursor = 0;
            }
            KeyCode::Char(c) if !c.is_control() && query.chars().count() < 80 => {
                query.push(c);
                *cursor = 0;
            }
            _ => {}
        }
    }
    fn accept_search(&mut self) {
        match &self.view.screen {
            Screen::Picker { query, cursor } => {
                if let Some(kind) = crate::ui::picker_items(query).get(*cursor) {
                    self.replace(*kind);
                }
            }
            Screen::Commands { query, cursor } => {
                if let Some(command) = crate::commands::items(&self.view, query).get(*cursor) {
                    let target = command.target;
                    self.return_screen();
                    self.run_command(target);
                }
            }
            _ => {}
        }
    }
    fn run_command(&mut self, target: crate::commands::Target) {
        match target {
            crate::commands::Target::Key(key) => {
                self.control(key);
            }
            crate::commands::Target::Channel(index) => self.view.selected = index,
            crate::commands::Target::ToggleAscii => {
                self.view.ascii = !self.view.ascii;
                self.view.config.ascii = self.view.ascii;
            }
            crate::commands::Target::CycleTopBarStyle => self.cycle_top_bar_style(),
            crate::commands::Target::OpenTopBarSettings => self.open_top_bar_settings(),
        }
    }
    fn cycle_mesh(&mut self) {
        let kind = self.view.widget().kind;
        let id = self.view.widget().id.clone();
        match kind {
            crate::scenes::Kind::Plasma => {
                let mode = self.view.plasma_modes.entry(id).or_default();
                *mode = mode.step(true);
                return;
            }
            crate::scenes::Kind::Starfield => {
                let mode = self.view.starfield_modes.entry(id).or_default();
                *mode = mode.step(true);
                return;
            }
            crate::scenes::Kind::Matrix => {
                let mode = self.view.matrix_modes.entry(id).or_default();
                *mode = mode.step(true);
                return;
            }
            crate::scenes::Kind::Flights => {
                let proj = self.view.air_projections.entry(id).or_default();
                *proj = proj.step(true);
                return;
            }
            crate::scenes::Kind::Scope => {
                let mode = self.view.scope_modes.entry(id).or_default();
                *mode = mode.step(true);
                return;
            }
            crate::scenes::Kind::System => {
                let page = self.view.telemetry_pages.entry(id).or_default();
                *page = page.step(true);
                return;
            }
            crate::scenes::Kind::GlobalThreats => {
                self.view
                    .global_threat_ctrls
                    .entry(id)
                    .or_default()
                    .step_view(true);
                return;
            }
            crate::scenes::Kind::Opsec => {
                self.view.opsec_ctrls.entry(id).or_default().step_mode(true);
                return;
            }
            Kind::Seismology | Kind::WeatherRadar => {
                self.view.track(&self.snapshots, KeyCode::Char('d'));
                return;
            }
            crate::scenes::Kind::Wireframe => {}
            _ => return,
        }
        let mut candidate = self.view.config.clone();
        let widget = &mut candidate.dashboards[self.view.dashboard].widgets[self.view.selected];
        widget.mesh = widget.mesh.next();
        self.save_candidate(candidate);
    }
    fn replace(&mut self, kind: crate::scenes::Kind) {
        let mut candidate = self.view.config.clone();
        candidate.set_channel_disabled(kind, false);
        let widget = &mut candidate.dashboards[self.view.dashboard].widgets[self.view.selected];
        widget.kind = kind;
        if self.save_candidate(candidate) {
            self.configure_feeds();
            self.return_screen();
        }
    }
    fn save_candidate(&mut self, candidate: Config) -> bool {
        if let Err(error) = candidate.save(&self.path) {
            self.view.notice = error;
            return false;
        }
        self.view.config = candidate;
        self.view.notice.clear();
        true
    }
    fn open_settings(&mut self, widget: bool) {
        let mut settings = crate::settings::Settings::new(
            &self.view.config,
            &self.credentials,
            self.view.dashboard,
            widget.then_some(self.view.selected),
        );
        settings.ai_status = self.view.ai_usage.summary_line(self.view.clock());
        self.open_overlay(Screen::Settings(Box::new(settings)));
    }
    fn settings_key(&mut self, key: KeyEvent) {
        let Screen::Settings(settings) = &mut self.view.screen else {
            return;
        };
        match settings.key(key) {
            crate::settings::SettingsAction::None => {}
            crate::settings::SettingsAction::Close => self.return_screen(),
            crate::settings::SettingsAction::Commands => self.open_commands(),
            crate::settings::SettingsAction::SaveAndCommands => {
                if self.save_settings() {
                    self.open_commands();
                }
            }
            crate::settings::SettingsAction::Save => {
                self.save_settings();
            }
            crate::settings::SettingsAction::SaveAndClose => {
                if self.save_settings() {
                    self.return_screen();
                }
            }
        }
    }
    fn save_settings(&mut self) -> bool {
        let Screen::Settings(settings) = &self.view.screen else {
            return false;
        };
        let candidate = settings.candidate();
        let result =
            candidate.and_then(|(config, credentials)| self.commit_settings(config, credentials));
        let success = result.is_ok();
        if let Screen::Settings(settings) = &mut self.view.screen {
            match result {
                Ok(()) => settings.saved(),
                Err(error) => settings.error = error,
            }
        }
        success
    }
    fn commit_settings(
        &mut self,
        config: Config,
        credentials: crate::credentials::SavedCredentials,
    ) -> Result<(), String> {
        let old_top_bar = &self.view.config.top_bar;
        let new_top_bar = &config.top_bar;
        let ai_changed = old_top_bar.ai_usage != new_top_bar.ai_usage
            || old_top_bar.ai_source != new_top_bar.ai_source
            || old_top_bar.ai_command != new_top_bar.ai_command
            || old_top_bar.ai_refresh_secs != new_top_bar.ai_refresh_secs;
        let changed = credentials != self.credentials;
        if changed {
            credentials.save()?;
        }
        if let Err(error) = config.save(&self.path) {
            if changed {
                self.credentials
                    .save()
                    .map_err(|_| format!("{error}; credential rollback failed"))?;
            }
            return Err(error);
        }
        let id = self.view.config.dashboards[self.view.dashboard].id.clone();
        self.view.dashboard = config
            .dashboards
            .iter()
            .position(|d| d.id == id)
            .unwrap_or(0);
        self.view.paused = !config.animation;
        self.view.ascii = config.ascii;
        self.view.reduced_color = config.reduced_color;
        self.view.config = config;
        self.credentials = credentials;
        self.rotation_elapsed = Duration::ZERO;
        if ai_changed {
            self.rebuild_ai_poller();
        }
        self.configure_feeds();
        Ok(())
    }
}

// A PTY can disappear between a frame and the cursor restoration in Terminal::drop.
// Batches terminal writes in 512 KiB and brackets frames with DEC Mode 2026 sync updates.
struct TerminalOutput {
    buf: io::BufWriter<io::Stdout>,
    sync: bool,
    in_frame: bool,
    done: Arc<AtomicBool>,
}
impl TerminalOutput {
    fn new(done: Arc<AtomicBool>) -> Self {
        Self {
            buf: io::BufWriter::with_capacity(512 * 1024, io::stdout()),
            sync: std::env::var("TERM").is_ok_and(|t| t != "dumb"),
            in_frame: false,
            done,
        }
    }
    fn note_disconnect(&self, err: &io::Error) -> bool {
        if is_terminal_disconnect(err) || !io::stdout().is_terminal() {
            self.done.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }
}
impl Write for TerminalOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        if self.sync && !self.in_frame {
            self.in_frame = true;
            let _ = self.buf.write_all(b"\x1b[?2026h");
        }
        match self.buf.write(bytes) {
            Err(err) if self.note_disconnect(&err) => Ok(bytes.len()),
            other => other,
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.sync && !self.in_frame && crate::holo::kitty::has_pending_work() {
            self.in_frame = true;
            let _ = self.buf.write_all(b"\x1b[?2026h");
        }
        let _ = crate::holo::kitty::flush_pending(&mut self.buf);
        if self.sync && self.in_frame {
            self.in_frame = false;
            let _ = self.buf.write_all(b"\x1b[?2026l");
        }
        match self.buf.flush() {
            Err(err) if self.note_disconnect(&err) => Ok(()),
            other => other,
        }
    }
}

fn is_terminal_disconnect(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::BrokenPipe
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::NotConnected
    ) || is_disconnect_errno(err.raw_os_error())
}

#[cfg(unix)]
fn is_disconnect_errno(errno: Option<i32>) -> bool {
    const EIO: i32 = 5;
    const ENXIO: i32 = 6;
    const EBADF: i32 = 9;
    matches!(errno, Some(EIO | ENXIO | EBADF))
}

#[cfg(windows)]
fn is_disconnect_errno(errno: Option<i32>) -> bool {
    const ERROR_INVALID_HANDLE: i32 = 6;
    const ERROR_BROKEN_PIPE: i32 = 109;
    const ERROR_NO_DATA: i32 = 232;
    matches!(
        errno,
        Some(ERROR_INVALID_HANDLE | ERROR_BROKEN_PIPE | ERROR_NO_DATA)
    )
}

fn stdin_connected() -> bool {
    if !io::stdin().is_terminal() {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        let mut pfd = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: 0,
            revents: 0,
        };
        // SAFETY: `pfd` points to one valid `pollfd` struct with a non-blocking zero timeout.
        let rc = unsafe { libc::poll(&mut pfd, 1, 0) };
        if rc > 0 && (pfd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0 {
            return false;
        }
    }
    true
}

fn should_continue(done: &AtomicBool) -> bool {
    !done.load(Ordering::Relaxed) && stdin_connected()
}
impl Drop for TerminalOutput {
    fn drop(&mut self) {
        if self.sync && self.in_frame {
            self.in_frame = false;
            let _ = self.buf.write_all(b"\x1b[?2026l");
            let _ = self.buf.flush();
        }
    }
}

struct TerminalGuard;
impl TerminalGuard {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let guard = Self;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            cursor::Hide,
            event::EnableBracketedPaste,
            event::EnableMouseCapture
        )?;
        Ok(guard)
    }
}
impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore();
    }
}
fn restore() {
    let mut out = io::stdout();
    crate::holo::kitty::cleanup_on_exit(&mut out);
    let _ = out.write_all(b"\x1b[?2026l");
    let _ = execute!(
        out,
        cursor::Show,
        event::DisableMouseCapture,
        event::DisableBracketedPaste,
        LeaveAlternateScreen
    );
    let _ = terminal::disable_raw_mode();
    #[cfg(windows)]
    CONSOLE_RESTORED.store(true, Ordering::Release);
}

#[cfg(unix)]
fn termination() -> io::Result<Arc<AtomicBool>> {
    let done = Arc::new(AtomicBool::new(false));
    for signal in [
        signal_hook::consts::SIGTERM,
        signal_hook::consts::SIGINT,
        signal_hook::consts::SIGHUP,
    ] {
        signal_hook::flag::register(signal, Arc::clone(&done))?;
    }
    Ok(done)
}

#[cfg(windows)]
static CONSOLE_DONE: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
#[cfg(windows)]
static CONSOLE_RESTORED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
unsafe extern "system" fn console_ctrl_handler(ctrl_type: u32) -> windows_sys::core::BOOL {
    use windows_sys::Win32::{
        Foundation::{FALSE, TRUE},
        System::Console::{
            CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT,
            CTRL_SHUTDOWN_EVENT,
        },
    };
    let handled = matches!(
        ctrl_type,
        CTRL_C_EVENT
            | CTRL_BREAK_EVENT
            | CTRL_CLOSE_EVENT
            | CTRL_LOGOFF_EVENT
            | CTRL_SHUTDOWN_EVENT
    );
    if !handled {
        return FALSE;
    }
    if let Some(done) = CONSOLE_DONE.get() {
        done.store(true, Ordering::Relaxed);
    }
    if matches!(
        ctrl_type,
        CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT
    ) {
        for _ in 0..150 {
            if CONSOLE_RESTORED.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    TRUE
}

#[cfg(windows)]
fn termination() -> io::Result<Arc<AtomicBool>> {
    use windows_sys::Win32::{
        Foundation::{FALSE, TRUE},
        System::Console::SetConsoleCtrlHandler,
    };
    CONSOLE_RESTORED.store(false, Ordering::Release);
    let done = CONSOLE_DONE
        .get_or_init(|| Arc::new(AtomicBool::new(false)))
        .clone();
    done.store(false, Ordering::Relaxed);
    if unsafe { SetConsoleCtrlHandler(Some(console_ctrl_handler), TRUE) } == FALSE {
        return Err(io::Error::last_os_error());
    }
    Ok(done)
}

pub fn run(config: &Config, options: &Options) -> io::Result<()> {
    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        return Err(io::Error::other(
            "a terminal is required; run cybercenter --help for usage",
        ));
    }
    let done = termination()?;
    let old_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        old_hook(info);
    }));
    let _guard = TerminalGuard::enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(TerminalOutput::new(Arc::clone(
        &done,
    ))))?;
    let mut app = App::new(config, options);
    let size = terminal.size()?;
    crate::holo::kitty::set_runtime_caps(crate::holo::kitty::GpuCaps::detect(
        size.width,
        size.height,
    ));
    app.resize(size.width, size.height);
    match event_loop(&mut terminal, &mut app, &done) {
        Err(err) if is_terminal_disconnect(&err) || !stdin_connected() => Ok(()),
        result => result,
    }
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<TerminalOutput>>,
    app: &mut App,
    done: &AtomicBool,
) -> io::Result<()> {
    let mut previous = Instant::now();
    while should_continue(done) {
        let started = Instant::now();
        app.update(started.duration_since(previous));
        previous = started;
        if app.dirty {
            app.dirty = false;
            terminal.draw(|frame| {
                let area = frame.area();
                app.screen_area = area;
                app.view.capacity = crate::ui::capacity(area.width, area.height);
                if !app.booted {
                    app.booted = true;
                    let seed = app.view.seed as u32;
                    app.fx.trigger_boot(area, app.view.palette(), seed);
                }
                let dt = app.last_dt_ms;
                draw_with_fx(
                    frame,
                    &app.view,
                    &app.snapshots,
                    &mut app.hits,
                    Some((&mut app.fx, dt)),
                );
            })?;
        }
        if !should_continue(done) {
            break;
        }
        let interval = if app.view.paused && !app.fx.is_active() {
            Duration::from_millis(50)
        } else {
            Duration::from_secs_f64(1.0 / app.view.config.fps as f64)
        };
        if wait_events(app, interval.saturating_sub(started.elapsed()), done)? {
            break;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum EventPoll {
    Timeout,
    Activity,
    Quit,
}

fn wait_events(app: &mut App, timeout: Duration, done: &AtomicBool) -> io::Result<bool> {
    let deadline = Instant::now() + timeout;
    loop {
        if !should_continue(done) {
            return Ok(true);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        match events(app, remaining.min(Duration::from_millis(50)))? {
            EventPoll::Quit => return Ok(true),
            EventPoll::Activity => return Ok(false),
            EventPoll::Timeout if remaining <= Duration::from_millis(50) => return Ok(false),
            EventPoll::Timeout => {}
        }
    }
}

fn events(app: &mut App, timeout: Duration) -> io::Result<EventPoll> {
    // The tty input backend needs a positive deadline to service pending key events.
    if !event::poll(timeout.max(Duration::from_millis(1)))? {
        return Ok(EventPoll::Timeout);
    }
    let mut pending_drag: Option<MouseEvent> = None;
    let mut pending_resize: Option<(u16, u16)> = None;
    for _ in 0..64 {
        match event::read()? {
            Event::Key(key) => {
                flush_pending(app, &mut pending_drag, &mut pending_resize);
                if app.key(key) {
                    return Ok(EventPoll::Quit);
                }
            }
            Event::Paste(text) => {
                flush_pending(app, &mut pending_drag, &mut pending_resize);
                app.paste(&text);
            }
            Event::Resize(w, h) => pending_resize = Some((w, h)),
            Event::Mouse(m) if matches!(m.kind, MouseEventKind::Drag(_)) => pending_drag = Some(m),
            Event::Mouse(m) => {
                flush_pending(app, &mut pending_drag, &mut pending_resize);
                app.dirty = true;
                app.mouse_event(m);
            }
            _ => {}
        }
        if !event::poll(Duration::ZERO)? {
            break;
        }
    }
    flush_pending(app, &mut pending_drag, &mut pending_resize);
    Ok(EventPoll::Activity)
}

fn flush_pending(app: &mut App, drag: &mut Option<MouseEvent>, resize: &mut Option<(u16, u16)>) {
    if let Some((w, h)) = resize.take() {
        crate::holo::kitty::update_runtime_size(w, h);
        app.resize(w, h);
    }
    if let Some(m) = drag.take() {
        app.dirty = true;
        app.mouse_event(m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> App {
        App::new(
            &Config::default(),
            &Options {
                mode: Mode::Demo,
                config: Some(
                    std::env::temp_dir()
                        .join(format!("cybercenter-app-{}.toml", crate::config::new_id())),
                ),
                ..Options::default()
            },
        )
    }

    fn transition_test_app() -> App {
        let mut a = app();
        for widget in &mut a.view.config.dashboards[0].widgets {
            widget.kind = Kind::Matrix;
        }
        for _ in 0..2 {
            a.view
                .config
                .dashboards
                .push(a.view.config.dashboards[0].duplicate());
        }
        a.view.config.rotation.seconds = 1;
        a.view.config.fx_transitions = true;
        a.view.config.reduced_color = false;
        a.view.reduced_color = false;
        a.view.mode = Mode::Live;
        a.view.paused = false;
        a.configure_feeds();
        a
    }

    fn footer_line(view: &crate::ui::ViewState) -> String {
        let width = 160;
        let height = 50;
        let mut terminal =
            Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
        let snapshots: std::collections::BTreeMap<String, crate::model::Snapshot> =
            std::collections::BTreeMap::new();
        terminal
            .draw(|frame| crate::ui::draw(frame, view, &snapshots))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let start = ((height - 1) * width) as usize;
        buffer.content[start..start + width as usize]
            .iter()
            .flat_map(|cell| cell.symbol().chars())
            .collect()
    }
    #[test]
    fn telemetry_keys_select_views_per_widget() {
        let mut a = app();
        a.view.selected = 11;
        a.view.screen = Screen::Fullscreen;
        assert_eq!(a.view.widget().kind, crate::scenes::Kind::System);
        let id = a.view.widget().id.clone();
        a.control(KeyCode::Right);
        assert_eq!(a.view.telemetry_pages[&id], crate::telemetry::Page::Cpu);
        assert!(a.view.task_table_visible());
        a.control(KeyCode::Right);
        assert_eq!(a.view.telemetry_pages[&id], crate::telemetry::Page::Memory);
        assert!(a.view.task_table_visible());
        a.control(KeyCode::Right);
        assert_eq!(a.view.telemetry_pages[&id], crate::telemetry::Page::Gpu);
        assert!(!a.view.task_table_visible());
        a.control(KeyCode::Right);
        assert_eq!(a.view.telemetry_pages[&id], crate::telemetry::Page::Io);
        assert!(!a.view.task_table_visible());
        a.control(KeyCode::Right);
        assert_eq!(a.view.telemetry_pages[&id], crate::telemetry::Page::Tasks);
        assert!(a.view.task_table_visible());
        // Interactive Tasks controls: Down selects next row, V cycles sort, + zooms window.
        a.control(KeyCode::Down);
        a.control(KeyCode::Char('v'));
        a.control(KeyCode::Char('+'));
        let ctrl = a.view.telemetry_ctrls[&id];
        assert_eq!(ctrl.selected_row, 1);
        assert_eq!(ctrl.sort, crate::telemetry::TaskSort::Mem);
        assert_eq!(ctrl.window_secs, 30);
        a.control(KeyCode::Char('5'));
        assert!(!a.view.task_table_visible());
        a.view.selected = 11;
        a.control(KeyCode::Char('a'));
        assert!(!a.view.task_table_visible());
    }

    #[test]
    fn global_threats_hotkeys_and_tabs_work() {
        use crate::global_threats::GlobalThreatView;
        let mut a = app();
        a.control(KeyCode::Char('0'));
        assert_eq!(a.view.widget().kind, crate::scenes::Kind::GlobalThreats);
        let id = a.view.widget().id.clone();
        a.control(KeyCode::Char('d'));
        assert_eq!(
            a.view.global_threat_ctrls[&id].view,
            GlobalThreatView::Globe
        );
        assert_eq!(a.view.global_threat_ctrls[&id].inspect_salt, 0);
        a.control(KeyCode::Right);
        assert_eq!(
            a.view.global_threat_ctrls[&id].view,
            GlobalThreatView::Country
        );
        a.control(KeyCode::Right);
        assert!(a.view.global_threat_ctrls[&id].locked);
        assert_eq!(a.view.global_threat_ctrls[&id].country_offset, 1);
        a.control(KeyCode::Char('t'));
        assert!(!a.view.global_threat_ctrls[&id].locked);
        a.control(KeyCode::Char('f'));
        assert_eq!(a.view.global_threat_ctrls[&id].inspect_salt, 1);
        a.apply_mouse_action(crate::input::MouseAction::SelectGlobalThreatTab(3));
        assert_eq!(a.view.global_threat_ctrls[&id].view, GlobalThreatView::Log);
    }

    #[test]
    fn navigation_and_number_switching() {
        let mut a = app();
        a.resize(80, 24);
        a.view.selected = 5;
        a.control(KeyCode::Tab);
        assert_eq!(a.view.selected, 0);
        a.control(KeyCode::BackTab);
        assert_eq!(a.view.selected, 5);
        a.control(KeyCode::PageDown);
        assert_eq!(a.view.selected, 11);
        a.control(KeyCode::Enter);
        assert!(matches!(a.view.screen, Screen::Fullscreen));
        a.control(KeyCode::Char('0'));
        assert_eq!(a.view.selected, 9);
        a.control(KeyCode::Char('2'));
        assert_eq!(a.view.selected, 1);
        a.resize(160, 50);
        assert_eq!(a.view.selected, 1);
        a.control(KeyCode::Esc);
        assert!(matches!(a.view.screen, Screen::Dashboard));
    }
    #[test]
    fn footer_shows_wasd_cluster_without_opsec() {
        let a = app();
        let footer = footer_line(&a.view);
        for expected in [
            "~ Commands",
            "W Layout",
            "E Theme",
            "R Replace",
            "A Source",
            "S Settings",
            "D Mode",
            "X CRT",
            "Z Help",
            "Q Quit",
        ] {
            assert!(footer.contains(expected), "missing {expected}: {footer}");
        }
        assert!(!footer.contains("O Opsec"));
        assert!(!footer.contains(": Commands"));
    }

    #[test]
    fn help_z_alias_and_removed_opsec_shortcut() {
        let mut a = app();
        a.control(KeyCode::Char('z'));
        assert!(matches!(a.view.screen, Screen::Help));
        a.control(KeyCode::Esc);
        assert!(matches!(a.view.screen, Screen::Dashboard));
        a.control(KeyCode::Char('?'));
        assert!(matches!(a.view.screen, Screen::Help));
        a.control(KeyCode::Esc);
        a.control(KeyCode::Char('o'));
        assert!(matches!(a.view.screen, Screen::Dashboard));
    }

    #[test]
    fn command_palette_runs_ascii_and_opens_configurations() {
        let mut a = app();
        let key = |code| KeyEvent::new(code, event::KeyModifiers::NONE);
        a.control(KeyCode::Char('~'));
        a.paste("toggle ascii");
        a.key(key(KeyCode::Enter));
        assert!(a.view.ascii);
        a.control(KeyCode::Char('~'));
        a.key(key(KeyCode::Tab));
        assert!(matches!(a.view.screen, Screen::Settings(_)));
        a.key(key(KeyCode::Tab));
        assert!(matches!(a.view.screen, Screen::Commands { .. }));
        a.key(key(KeyCode::Enter));
        assert!(matches!(a.view.screen, Screen::Settings(_)));
    }

    fn press(a: &mut App, code: KeyCode) {
        assert!(!a.key(KeyEvent::new(code, event::KeyModifiers::NONE)));
    }

    #[test]
    fn disabling_a_channel_removes_its_bindings_and_picker_restores_it() {
        let mut a = app();
        a.resize(80, 24);
        a.view.selected = 7;
        for code in [
            KeyCode::Char('~'),
            KeyCode::Tab,
            KeyCode::Right,
            KeyCode::Down,
            KeyCode::Down,
            KeyCode::Char(' '),
        ] {
            press(&mut a, code);
        }
        a.key(KeyEvent::new(
            KeyCode::Char('s'),
            event::KeyModifiers::CONTROL,
        ));
        press(&mut a, KeyCode::Esc);
        assert!(a.view.config.is_channel_disabled(Kind::Flights));
        assert!(a.feed_widgets().iter().all(|w| w.kind != Kind::Flights));
        assert!(crate::commands::items(&a.view, "air traffic").is_empty());
        assert_eq!(a.view.selected, 8);
        press(&mut a, KeyCode::Up);
        assert_eq!(a.view.selected, 6);
        for code in [
            KeyCode::Down,
            KeyCode::BackTab,
            KeyCode::Tab,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Char('8'),
        ] {
            press(&mut a, code);
            assert_ne!(a.view.widget().kind, Kind::Flights);
        }
        assert_eq!(a.view.selected, 8);
        press(&mut a, KeyCode::Char('r'));
        a.paste("air traffic");
        press(&mut a, KeyCode::Enter);
        assert_eq!(a.view.widget().kind, Kind::Flights);
        assert!(!a.view.config.is_channel_disabled(Kind::Flights));
        assert!(a.feed_widgets().iter().any(|w| w.kind == Kind::Flights));
        std::fs::remove_file(a.path).unwrap();
    }

    #[test]
    fn flight_search_click_stays_above_projection_tabs_after_a_feed_error() {
        use crate::layout::HitTarget;
        use event::MouseButton::Left;
        let mut a = app();
        a.view.mode = Mode::Live;
        press(&mut a, KeyCode::Char('8'));
        a.snapshots.insert(
            format!("{}:flights", a.view.widget().id),
            Snapshot {
                error: Some("Using cached tracks".into()),
                points: vec![crate::model::Point::default()],
                ..Default::default()
            },
        );
        let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| draw_with_fx(frame, &a.view, &a.snapshots, &mut a.hits, None))
            .unwrap();
        let rect = |target| {
            a.hits
                .regions
                .iter()
                .flatten()
                .find(|hit| hit.target == target)
                .unwrap()
                .rect
        };
        let pill = rect(HitTarget::FlightSearch);
        assert_eq!(rect(HitTarget::AirProjTab(0)).y, pill.y + 1);
        for kind in [MouseEventKind::Down(Left), MouseEventKind::Up(Left)] {
            a.mouse_event(MouseEvent {
                kind,
                column: pill.x,
                row: pill.y,
                modifiers: event::KeyModifiers::NONE,
            });
        }
        assert!(a.view.flight_search.active);
    }

    #[test]
    fn search_locks_by_icao_after_filtering_and_survives_reordering() {
        use crate::model::{Aircraft, Point};
        let mut a = app();
        a.view.mode = Mode::Live;
        press(&mut a, KeyCode::Char('8'));
        let id = a.view.widget().id.clone();
        let feed = format!("{id}:flights");
        let point = Point {
            label: "JET123".into(),
            aircraft: Some(Arc::new(Aircraft {
                icao: "abc456".into(),
                aircraft_type: "B738".into(),
                registration: "N123XY".into(),
                country: "Canada".into(),
                operator: "Polar".into(),
                squawk: "7600".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        a.snapshots.insert(
            feed.clone(),
            Snapshot {
                points: vec![
                    Point {
                        label: "JET001".into(),
                        ..Default::default()
                    },
                    point,
                ],
                ..Default::default()
            },
        );
        press(&mut a, KeyCode::Char('f'));
        a.paste("jet");
        press(&mut a, KeyCode::Down);
        assert_eq!(a.view.flight_search.cursor, 1);
        press(&mut a, KeyCode::Up);
        assert_eq!(a.view.flight_search.cursor, 0);
        press(&mut a, KeyCode::Esc);
        assert!(!a.view.flight_search.active);
        press(&mut a, KeyCode::Char('/'));
        a.paste("jet123 ABC456 n123xy b738 polar canada 760");
        press(&mut a, KeyCode::Char('0'));
        press(&mut a, KeyCode::Enter);
        assert!(!a.view.flight_search.active);
        assert_eq!(
            a.view.tracking[&id].selection(&a.snapshots[&feed], 0),
            (1, true)
        );
        a.snapshots.get_mut(&feed).unwrap().points.swap(0, 1);
        assert_eq!(
            a.view.tracking[&id].selection(&a.snapshots[&feed], 270),
            (0, true)
        );
        press(&mut a, KeyCode::Char('t'));
        assert_eq!(
            a.view.tracking[&id].selection(&a.snapshots[&feed], 270),
            (1, false)
        );
    }

    #[test]
    fn environmental_controls_step_lock_and_zoom() {
        use crate::model::{Cyclone, RadarReport, SeismicEvent, SeismicReport};
        let mut a = app();
        a.view.mode = Mode::Live;
        a.view.selected = 10;
        let id = a.view.widget().id.clone();
        a.snapshots.insert(
            format!("{id}:seismology"),
            Snapshot {
                seismic: Some(Arc::new(SeismicReport {
                    events: vec![SeismicEvent::default(); 3],
                    ..Default::default()
                })),
                ..Default::default()
            },
        );
        for code in [KeyCode::Right, KeyCode::Char('f'), KeyCode::Char('+')] {
            press(&mut a, code);
        }
        let ctrl = a.view.seismic_ctrls[&id];
        assert_eq!(ctrl.view, crate::seismology::SeismicView::Quakes);
        assert_eq!((ctrl.cursor, ctrl.locked, ctrl.zoom_step), (1, true, 1));
        press(&mut a, KeyCode::Char('t'));
        assert!(!a.view.seismic_ctrls[&id].locked);
        press(&mut a, KeyCode::Char('3'));
        let id = a.view.widget().id.clone();
        a.snapshots.insert(
            format!("{id}:radar"),
            Snapshot {
                radar: Some(Arc::new(RadarReport {
                    cyclones: vec![Cyclone::default(); 3],
                    ..Default::default()
                })),
                ..Default::default()
            },
        );
        for code in [
            KeyCode::Left,
            KeyCode::Char('d'),
            KeyCode::Char('v'),
            KeyCode::Char('-'),
        ] {
            press(&mut a, code);
        }
        let ctrl = a.view.radar_ctrls[&id];
        assert_eq!(ctrl.view, crate::radar_view::RadarView::Global);
        assert_eq!(
            ctrl.projection,
            crate::map_proj::AirProjection::Equirectangular
        );
        assert_eq!(
            (ctrl.storm_index, ctrl.locked, ctrl.zoom_step),
            (2, true, -1)
        );
        press(&mut a, KeyCode::Char('f'));
        assert_eq!(a.view.radar_ctrls[&id].storm_index, 0);
    }

    #[test]
    fn automatic_rotation_advances_without_switch_fx() {
        let mut a = transition_test_app();
        assert!(!a.fx.is_active());
        for expected in [1, 2, 0] {
            a.update(Duration::from_secs(1));
            assert_eq!(a.view.dashboard, expected);
            assert!(
                !a.fx.is_active(),
                "automatic rotation must not activate transitions"
            );
        }
    }

    #[test]
    fn manual_dashboard_and_layout_switches_activate_switch_fx() {
        let mut a = transition_test_app();
        a.view.dashboard = 2;
        a.control(KeyCode::F(1));
        assert_eq!(a.view.dashboard, 0);
        assert!(a.fx.is_active());
        a.fx.clear();
        a.control(KeyCode::Char(']'));
        assert_eq!(a.view.dashboard, 1);
        assert!(a.fx.is_active());
        a.fx.clear();
        a.control(KeyCode::Char('['));
        assert_eq!(a.view.dashboard, 0);
        assert!(a.fx.is_active());
        a.fx.clear();
        a.control(KeyCode::Char('w'));
        assert!(a.fx.is_active());
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn disabled_transitions_suppress_manual_switch_and_layout_fx() {
        let mut a = transition_test_app();
        a.view.config.fx_transitions = false;
        a.view.dashboard = 2;
        for (code, expected) in [
            (KeyCode::F(1), 0),
            (KeyCode::Char(']'), 1),
            (KeyCode::Char('['), 0),
        ] {
            a.control(code);
            assert_eq!(a.view.dashboard, expected);
            assert!(!a.fx.is_active());
        }
        let before = a.view.layout();
        a.control(KeyCode::Char('w'));
        assert_ne!(a.view.layout(), before);
        assert!(!a.fx.is_active());
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn rotation_is_independent_and_suspended() {
        let mut a = app();
        a.view
            .config
            .dashboards
            .push(a.view.config.dashboards[0].duplicate());
        a.view.paused = true;
        a.update(Duration::from_secs(12));
        assert_eq!(a.view.dashboard, 1);
        a.control(KeyCode::F(1));
        a.update(Duration::from_secs(11));
        assert_eq!(a.view.dashboard, 0);
        a.control(KeyCode::Enter);
        a.update(Duration::from_secs(20));
        assert_eq!(a.view.dashboard, 0);
        a.control(KeyCode::Esc);
        a.update(Duration::from_secs(1));
        assert_eq!(a.view.dashboard, 1);
    }
    #[test]
    fn picker_consumes_shortcuts_and_preserves_id() {
        let mut a = app();
        let id = a.view.widget().id.clone();
        a.control(KeyCode::Char('r'));
        a.key(KeyEvent::new(KeyCode::Char('q'), event::KeyModifiers::NONE));
        assert!(matches!(&a.view.screen, Screen::Picker { query, .. } if query == "q"));
        a.replace(crate::scenes::Kind::Stocks);
        assert_eq!(a.view.widget().id, id);
        assert_eq!(a.view.widget().kind, crate::scenes::Kind::Stocks);
        let restored = Config::load(Some(&a.path)).unwrap();
        assert_eq!(restored.dashboards[0].widgets[5].id, id);
        let _ = std::fs::remove_file(a.path);
    }
    #[test]
    fn dashboard_keys_and_rotation_timer_reset() {
        let mut a = app();
        for _ in 1..14 {
            a.view
                .config
                .dashboards
                .push(a.view.config.dashboards[0].duplicate());
        }
        a.control(KeyCode::F(12));
        assert_eq!(a.view.dashboard, 11);
        a.control(KeyCode::Char(']'));
        assert_eq!(a.view.dashboard, 12);
        a.update(Duration::from_secs(11));
        a.control(KeyCode::Char(']'));
        assert_eq!(a.view.dashboard, 13);
        a.update(Duration::from_secs(1));
        assert_eq!(a.view.dashboard, 13);
        a.control(KeyCode::Char(']'));
        assert_eq!(a.view.dashboard, 0);
        a.control(KeyCode::Char('['));
        assert_eq!(a.view.dashboard, 13);
        a.view.config.rotation.seconds = 2;
        a.update(Duration::from_secs(2));
        assert_eq!(a.view.dashboard, 0);
        a.view.config.rotation.enabled = false;
        a.update(Duration::from_secs(300));
        assert_eq!(a.view.dashboard, 0);
    }
    #[test]
    fn command_line_resolves_hidden_channels_and_restores_fullscreen() {
        let mut a = app();
        a.resize(80, 24);
        a.view.config.dashboards[0].widgets[11].title = "Phase display".into();
        a.control(KeyCode::Enter);
        let key = |code| KeyEvent::new(code, event::KeyModifiers::NONE);
        a.key(KeyEvent::new(
            KeyCode::Char('k'),
            event::KeyModifiers::CONTROL,
        ));
        a.paste("phase display");
        a.key(key(KeyCode::Enter));
        assert_eq!(a.view.selected, 11);
        assert!(matches!(a.view.screen, Screen::Fullscreen));
        a.control(KeyCode::Char(':'));
        assert!(matches!(a.view.screen, Screen::Fullscreen));
        a.control(KeyCode::Char('~'));
        assert!(matches!(a.view.screen, Screen::Commands { .. }));
        a.paste("inspect source");
        a.key(key(KeyCode::Enter));
        assert!(matches!(a.view.screen, Screen::Inspector));
        a.key(key(KeyCode::Esc));
        assert!(matches!(a.view.screen, Screen::Fullscreen));
        a.control(KeyCode::Char('`'));
        assert!(matches!(a.view.screen, Screen::Commands { .. }));
        a.paste("unknown-action");
        a.key(key(KeyCode::Enter));
        assert!(matches!(a.view.screen, Screen::Commands { .. }));
        a.key(key(KeyCode::Esc));
        assert!(matches!(a.view.screen, Screen::Fullscreen));
    }
    #[test]
    fn mesh_models_roundtrip_without_changing_other_widgets() {
        use crate::mesh::Mesh;
        let mut a = app();
        let id = a.view.widget().id.clone();
        for expected in [
            Mesh::Torus,
            Mesh::Mobius,
            Mesh::Klein,
            Mesh::Lorenz,
            Mesh::HarmonicSphere,
            Mesh::Tesseract,
            Mesh::DoubleHelix,
            Mesh::DysonCore,
            Mesh::BlackHole,
            Mesh::Hyperboloid,
            Mesh::HopfFibration,
            Mesh::Trefoil,
        ] {
            a.control(KeyCode::Char('d'));
            let saved = Config::load(Some(&a.path)).unwrap();
            assert_eq!(saved.dashboards[0].widgets[5].mesh, expected);
            assert_eq!(a.view.widget().id, id);
            assert_eq!(saved.dashboards[0].widgets[3].mesh, Mesh::Trefoil);
        }
        std::fs::remove_file(a.path).unwrap();
    }
    #[test]
    fn settings_pause_rotation_and_consume_quit() {
        let mut a = app();
        a.view
            .config
            .dashboards
            .push(a.view.config.dashboards[0].duplicate());
        a.control(KeyCode::Char('s'));
        assert!(!a.key(KeyEvent::new(KeyCode::Char('q'), event::KeyModifiers::NONE)));
        a.update(Duration::from_secs(60));
        assert_eq!(a.view.dashboard, 0);
        a.key(KeyEvent::new(KeyCode::Esc, event::KeyModifiers::NONE));
        assert!(matches!(a.view.screen, Screen::Dashboard));
    }
    #[test]
    fn settings_apply_and_write_failure_are_transactional() {
        let mut a = app();
        let mut candidate = a.view.config.clone();
        candidate.fps = 15;
        candidate.ascii = true;
        candidate.animation = false;
        a.commit_settings(candidate, a.credentials.clone()).unwrap();
        assert_eq!(a.view.config.fps, 15);
        assert!(a.view.ascii);
        assert!(a.view.paused);
        let original = a.view.config.dashboards[0].id.clone();
        let mut candidate = a.view.config.clone();
        candidate.dashboards[0].name = "Unsaved".into();
        std::fs::remove_file(&a.path).unwrap();
        std::fs::create_dir(&a.path).unwrap();
        assert!(a.commit_settings(candidate, a.credentials.clone()).is_err());
        assert_eq!(a.view.config.dashboards[0].name, "Control wall");
        assert_eq!(a.view.config.dashboards[0].id, original);
        std::fs::remove_dir(a.path).unwrap();
    }

    #[test]
    fn observatory_hotkeys_cycle_theme_layout_scanlines_and_scope_modes() {
        let mut a = app();
        a.control(KeyCode::Char('e'));
        assert_eq!(a.view.config.theme, crate::palette::ThemeId::AmberCrt);
        a.control(KeyCode::Char('w'));
        assert_eq!(a.view.layout(), crate::layout::DeskLayout::CommandGrid);
        a.control(KeyCode::Char('x'));
        assert!(a.view.config.crt_scanlines);
        a.control(KeyCode::Char('5'));
        let id = a.view.widget().id.clone();
        a.control(KeyCode::Right);
        assert_eq!(a.view.scope_modes[&id], crate::scope::ScopeMode::Spectrum);
        a.control(KeyCode::Right);
        assert_eq!(a.view.scope_modes[&id], crate::scope::ScopeMode::Lissajous);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn satellite_v_key_cycles_map_pass_radar_and_list() {
        let mut a = app();
        a.control(KeyCode::Char('7'));
        let id = a.view.widget().id.clone();
        a.control(KeyCode::Char('v'));
        assert!(a.view.tracking[&id].radar && !a.view.tracking[&id].table);
        a.control(KeyCode::Char('v'));
        assert!(!a.view.tracking[&id].radar && a.view.tracking[&id].table);
        a.control(KeyCode::Char('v'));
        assert!(!a.view.tracking[&id].radar && !a.view.tracking[&id].table);
    }

    #[test]
    fn stocks_arrows_select_symbols_and_theme_fx_survives_slow_tick() {
        let mut a = app();
        a.view.config.dashboards[0].widgets[5].kind = crate::scenes::Kind::Stocks;
        let id = a.view.widget().id.clone();
        a.control(KeyCode::Right);
        assert_eq!(a.view.tracking[&id].stock_index(6), Some(1));
        a.control(KeyCode::Left);
        assert_eq!(a.view.tracking[&id].stock_index(6), Some(0));
        a.control(KeyCode::Char('t'));
        assert_eq!(a.view.tracking[&id].stock_index(6), None);

        a.control(KeyCode::Char('e'));
        assert!(a.fx.is_active());
        a.update(Duration::from_millis(400));
        assert!(a.last_dt_ms <= 45, "frame dt must clamp slow sync stalls");
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn plasma_hotkeys_and_tabs_cycle_effects_and_shuffle() {
        use crate::plasma::PlasmaMode;
        let mut a = app();
        a.view.config.dashboards[0].widgets[5].kind = crate::scenes::Kind::Plasma;
        let id = a.view.widget().id.clone();
        a.control(KeyCode::Right);
        assert_eq!(a.view.plasma_modes[&id], PlasmaMode::TieDye);
        a.control(KeyCode::Char('d'));
        assert_eq!(a.view.plasma_modes[&id], PlasmaMode::Vortex);
        a.control(KeyCode::Left);
        assert_eq!(a.view.plasma_modes[&id], PlasmaMode::TieDye);
        a.control(KeyCode::Char('t'));
        assert_eq!(a.view.plasma_salts[&id], 1);
        a.apply_mouse_action(MouseAction::SelectPlasmaTab(6));
        assert_eq!(a.view.plasma_modes[&id], PlasmaMode::Caustics);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn starfield_matrix_and_air_projection_hotkeys_and_tabs_work() {
        use crate::{
            map_proj::AirProjection, matrix::MatrixMode, scenes::Kind, starfield::StarfieldMode,
        };
        let mut a = app();
        a.view.config.dashboards[0].widgets[5].kind = Kind::Starfield;
        let id = a.view.widget().id.clone();
        a.control(KeyCode::Right);
        assert_eq!(a.view.starfield_modes[&id], StarfieldMode::SpiralGalaxy);
        a.control(KeyCode::Char('d'));
        assert_eq!(a.view.starfield_modes[&id], StarfieldMode::MeteorShower);
        a.control(KeyCode::Char('t'));
        assert_eq!(a.view.starfield_salts[&id], 1);
        a.apply_mouse_action(MouseAction::SelectStarfieldTab(5));
        assert_eq!(a.view.starfield_modes[&id], StarfieldMode::WarpTunnel);

        a.view.config.dashboards[0].widgets[5].kind = Kind::Matrix;
        a.control(KeyCode::Char('d'));
        assert_eq!(a.view.matrix_modes[&id], MatrixMode::Binary);
        a.control(KeyCode::Right);
        assert_eq!(a.view.matrix_modes[&id], MatrixMode::Glitch);
        a.apply_mouse_action(MouseAction::SelectMatrixTab(4));
        assert_eq!(a.view.matrix_modes[&id], MatrixMode::BioCode);

        a.view.config.dashboards[0].widgets[5].kind = Kind::Flights;
        a.control(KeyCode::Char('d'));
        assert_eq!(a.view.air_projections[&id], AirProjection::Equirectangular);
        a.apply_mouse_action(MouseAction::SelectAirProjTab(3));
        assert_eq!(a.view.air_projections[&id], AirProjection::Azimuthal);

        a.view.config.dashboards[0].widgets[5].kind = Kind::Opsec;
        a.view.tick = 120;
        a.control(KeyCode::Right);
        assert_eq!(
            a.view.opsec_ctrls[&id].mode,
            crate::opsec::OpsecMode::Maze3d
        );
        a.control(KeyCode::Char('d'));
        assert_eq!(
            a.view.opsec_ctrls[&id].mode,
            crate::opsec::OpsecMode::Pipes4d
        );
        assert_eq!(a.view.opsec_ctrls[&id].strikes, 0);
        a.control(KeyCode::Char('v'));
        assert_eq!(
            a.view.opsec_ctrls[&id].mode,
            crate::opsec::OpsecMode::Terminal
        );
        a.control(KeyCode::Char('f'));
        assert_eq!(a.view.opsec_ctrls[&id].strikes, 1);
        assert_eq!(a.view.opsec_ctrls[&id].last_strike_tick, 120);
        a.control(KeyCode::Char('t'));
        assert_eq!(a.view.opsec_ctrls[&id].salt, 1);
        a.control(KeyCode::Char('+'));
        assert_eq!(a.view.opsec_ctrls[&id].intensity, 4);
        a.apply_mouse_action(MouseAction::SelectOpsecTab(5));
        assert_eq!(a.view.opsec_ctrls[&id].mode, crate::opsec::OpsecMode::Onion);
        a.apply_mouse_action(MouseAction::TriggerOpsecStrike);
        assert_eq!(a.view.opsec_ctrls[&id].strikes, 2);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn terminal_disconnect_recognizes_pty_hangup_errors() {
        #[cfg(unix)]
        {
            assert!(is_terminal_disconnect(&io::Error::from_raw_os_error(5)));
            assert!(is_terminal_disconnect(&io::Error::from_raw_os_error(6)));
            assert!(is_terminal_disconnect(&io::Error::from_raw_os_error(9)));
        }
        #[cfg(windows)]
        {
            assert!(is_terminal_disconnect(&io::Error::from_raw_os_error(6)));
            assert!(is_terminal_disconnect(&io::Error::from_raw_os_error(109)));
            assert!(is_terminal_disconnect(&io::Error::from_raw_os_error(232)));
        }
        assert!(is_terminal_disconnect(&io::Error::new(
            io::ErrorKind::BrokenPipe,
            "pipe closed",
        )));
        assert!(is_terminal_disconnect(&io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "eof",
        )));
        assert!(!is_terminal_disconnect(&io::Error::new(
            io::ErrorKind::PermissionDenied,
            "denied",
        )));
    }

    #[test]
    fn demo_ai_usage_defaults_off_and_u_toggles_without_poller() {
        let mut a = app();
        assert!(!a.view.config.top_bar.ai_usage);
        assert!(a.ai_poller.is_none());
        assert_eq!(a.view.ai_usage.status, crate::ai_usage::AiFeedStatus::Off);

        a.control(KeyCode::Char('u'));
        assert!(a.view.config.top_bar.ai_usage);
        assert!(a.ai_poller.is_none());
        assert_eq!(
            a.view.ai_usage,
            crate::ai_usage::demo_ai_usage(a.view.seed, a.view.tick)
        );
        assert!(Config::load(Some(&a.path)).unwrap().top_bar.ai_usage);
        a.update(Duration::from_secs(1));
        assert!(a.ai_poller.is_none());
        assert_eq!(
            a.view.ai_usage,
            crate::ai_usage::demo_ai_usage(a.view.seed, a.view.tick)
        );

        a.control(KeyCode::Char('U'));
        assert!(!a.view.config.top_bar.ai_usage);
        assert!(a.ai_poller.is_none());
        assert_eq!(a.view.ai_usage.status, crate::ai_usage::AiFeedStatus::Off);
        assert!(!Config::load(Some(&a.path)).unwrap().top_bar.ai_usage);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn commit_settings_rebuilds_ai_usage_configuration() {
        let mut a = app();
        let mut candidate = a.view.config.clone();
        candidate.top_bar.ai_usage = true;
        candidate.top_bar.ai_refresh_secs = 10;
        candidate.top_bar.ai_source = "telemetry/usage.json".into();
        candidate.top_bar.ai_command = "my-usage --json".into();
        a.commit_settings(candidate, a.credentials.clone()).unwrap();
        assert!(a.ai_poller.is_none());
        assert_eq!(a.view.ai_usage.status, crate::ai_usage::AiFeedStatus::Demo);
        assert_eq!(a.view.config.top_bar.ai_refresh_secs, 10);
        assert_eq!(a.view.config.top_bar.ai_source, "telemetry/usage.json");
        assert_eq!(a.view.config.top_bar.ai_command, "my-usage --json");

        let mut off = a.view.config.clone();
        off.top_bar.ai_usage = false;
        a.commit_settings(off, a.credentials.clone()).unwrap();
        assert!(a.ai_poller.is_none());
        assert_eq!(a.view.ai_usage.status, crate::ai_usage::AiFeedStatus::Off);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn top_bar_palette_actions_cycle_style_and_open_configuration() {
        let mut a = app();
        a.run_command(crate::commands::Target::CycleTopBarStyle);
        assert_eq!(
            a.view.config.top_bar.style,
            crate::config::TopBarStyle::Compact
        );
        assert_eq!(
            Config::load(Some(&a.path)).unwrap().top_bar.style,
            crate::config::TopBarStyle::Compact
        );

        a.run_command(crate::commands::Target::OpenTopBarSettings);
        assert!(matches!(a.view.screen, Screen::Settings(_)));
        a.sync_settings_errors();
        let expected_status = a.view.ai_usage.summary_line(a.view.clock());
        let Screen::Settings(settings) = &mut a.view.screen else {
            panic!("top bar settings did not open");
        };
        assert_eq!(settings.ai_status, expected_status);
        settings.key(KeyEvent::new(KeyCode::Enter, event::KeyModifiers::NONE));
        let (candidate, _) = settings.candidate().unwrap();
        assert_eq!(candidate.top_bar.style, crate::config::TopBarStyle::Dual);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn tour_toggle_and_click_select_lock_items_permanently() {
        let mut a = app();
        // Weather Radar (channel 3, index 2): select storm 1 -> stays locked by ID across reorder.
        a.view.selected = 2;
        let radar_id = a.view.widget().id.clone();
        let mut s0 = crate::model::Cyclone {
            id: "AL01".into(),
            name: "Alpha".into(),
            ..Default::default()
        };
        let s1 = crate::model::Cyclone {
            id: "AL02".into(),
            name: "Bravo".into(),
            ..Default::default()
        };
        a.snapshots.insert(
            format!("{radar_id}:radar"),
            crate::model::Snapshot {
                radar: Some(std::sync::Arc::new(crate::model::RadarReport {
                    cyclones: vec![s0.clone(), s1.clone()],
                    ..Default::default()
                })),
                ..Default::default()
            },
        );
        a.apply_mouse_action(MouseAction::SelectTrackItem(1));
        assert!(a.view.radar_ctrls[&radar_id].locked);
        assert_eq!(a.view.radar_ctrls[&radar_id].storm_index, 1);
        // Reorder storms in live refresh: pinned_id still tracks "Bravo" at index 0!
        s0.wind_kt = 120.0;
        let reordered = vec![s1, s0];
        assert_eq!(
            a.view.radar_ctrls[&radar_id].resolved_index(&reordered, 900),
            0
        );
        // Clicking [LOCK] resumes tour mode; clicking [TOUR] locks again.
        a.apply_mouse_action(MouseAction::ToggleTour);
        assert!(!a.view.radar_ctrls[&radar_id].locked);
        a.apply_mouse_action(MouseAction::ToggleTour);
        assert!(a.view.radar_ctrls[&radar_id].locked);

        // Air Traffic (channel 8, index 7): ToggleTour locks current flight; SelectTrackItem pins permanently.
        a.view.selected = 7;
        let air_id = a.view.widget().id.clone();
        let snap = Snapshot {
            points: crate::demo::flights(42, 0, 8),
            ..Snapshot::default()
        };
        a.snapshots
            .insert(format!("{air_id}:flights"), snap.clone());
        a.apply_mouse_action(MouseAction::SelectTrackItem(2));
        let trk = &a.view.tracking[&air_id];
        assert!(trk.tour_disabled);
        assert_eq!(trk.selection(&snap, 5000), (2, true));
        a.apply_mouse_action(MouseAction::ToggleTour);
        assert!(!a.view.tracking[&air_id].tour_disabled);
        a.apply_mouse_action(MouseAction::ToggleTour);
        assert!(a.view.tracking[&air_id].tour_disabled);
        let _ = std::fs::remove_file(a.path);
    }
}
