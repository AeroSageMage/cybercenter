use crate::{
    config::{Config, Options},
    dsp::DspScratch,
    fx::FxEngine,
    input::{MouseAction, MouseState},
    keymap::{self, DeskIntent, Dir, FocusMode, WidgetOp},
    layout::{DeskLayout, DeskZone, HitMap},
    metrics::{Metrics, moon},
    model::{Mode, Snapshot, now},
    providers::FeedManager,
    scenes::Kind,
    ui::{DeskNav, FlightAction, Screen, ViewState, draw_with_fx},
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
type WhodisLookupRx = std::sync::mpsc::Receiver<crate::providers::whodis::WhodisDossier>;

pub struct App {
    pub view: ViewState,
    pub snapshots: BTreeMap<String, Snapshot>,
    pub dvr: crate::dvr::DvrStore,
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
    return_focus: FocusMode,
    quit_armed_at: Option<Instant>,
    demo_sig_cache: Option<(u64, u64, BTreeMap<String, Snapshot>)>,
    flight_lookup_rx: Option<FlightLookupRx>,
    whodis_lookup_rx: Option<WhodisLookupRx>,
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
        } else {
            signals.schedule =
                crate::schedule::Scheduler::new(crate::schedule::Scheduler::default_dir());
        }
        let start_focus = if config.dashboards[0].layout == DeskLayout::Cinema {
            FocusMode::Widget
        } else {
            FocusMode::Mainframe
        };
        let screen_area = ratatui::layout::Rect::new(0, 0, 160, 50);
        let view = ViewState {
            tick: 0,
            seed: options.seed,
            selected: 5,
            secondary: 6,
            nav: DeskNav {
                focus: start_focus,
                zone: DeskZone::Pane(0),
                hero: Some(5),
                pins: [None; 5],
                last_move: None,
                fullscreen_from: FocusMode::Mainframe,
                quit_armed: false,
                screen_area,
            },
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
            aurora_ctrls: Default::default(),
            orbit_cameras: Default::default(),
            tracking: Default::default(),
            audio: Default::default(),
            signals,
            ai_usage: Default::default(),
            ops: Default::default(),
            notice,
        };
        let mut app = Self {
            view,
            snapshots: BTreeMap::new(),
            dvr: crate::dvr::DvrStore::default(),
            feeds: FeedManager::new(&config, options.mode),
            metrics: Metrics::new(),
            audio: Default::default(),
            dsp: DspScratch::default(),
            fx: FxEngine::new(),
            mouse: MouseState::default(),
            hits: HitMap::default(),
            started: Instant::now(),
            booted: false,
            screen_area,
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
            return_focus: start_focus,
            quit_armed_at: None,
            demo_sig_cache: None,
            flight_lookup_rx: None,
            whodis_lookup_rx: None,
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
            self.record_snapshot(snapshot);
        }
    }
    pub fn update(&mut self, delta: Duration) {
        let mut changed = !self.view.paused || self.fx.is_active();
        changed |= self.poll_feeds();
        changed |= self.poll_flight_lookup();
        changed |= self.poll_whodis_lookup();
        let listen = self.view.mode != Mode::Demo && self.view.audio_visible();
        self.audio.update(listen, &mut self.view.audio);
        self.last_dt_ms = u32::try_from(delta.as_millis())
            .unwrap_or(u32::MAX)
            .clamp(1, 45);
        let clock_changed = self.advance_clocks(delta);
        if self
            .quit_armed_at
            .is_some_and(|at| at.elapsed() >= Duration::from_millis(1500))
        {
            self.disarm_quit();
            changed = true;
        }
        changed |= self.poll_ai_usage();
        self.sync_settings_errors();
        if self.should_step_signals(listen, changed || clock_changed) {
            self.step_signals(self.last_dt_ms);
        }
        changed |= self.step_orbit_cameras();
        if self.dvr.advance_play(self.last_dt_ms) {
            self.sync_dvr_view();
            changed = true;
        }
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
        let updates = self.feeds.poll_updates();
        let changed = !updates.is_empty();
        for snapshot in updates {
            self.apply_feed_snapshot(snapshot);
        }
        changed
    }

    fn apply_feed_snapshot(&mut self, snapshot: Snapshot) {
        if self.view.mode != Mode::Demo
            && snapshot.error.is_none()
            && let Some(readings) = snapshot.service_status.as_deref()
        {
            let clock = self.view.clock();
            self.view.signals.observe_provider_status(clock, readings);
        }
        self.record_snapshot(snapshot);
    }

    fn record_snapshot(&mut self, snapshot: Snapshot) {
        let clock = self.view.clock();
        self.dvr.record(clock, &snapshot);
        self.snapshots.insert(snapshot.id.clone(), snapshot);
        self.sync_dvr_view();
    }

    fn sync_dvr_view(&mut self) {
        self.view.ops.dvr_mode = self.dvr.mode();
        self.view.ops.dvr_range = self.dvr.range();
        self.view.ops.dvr_frames = self.dvr.total_frames();
    }

    fn step_orbit_cameras(&mut self) -> bool {
        if !self.view.orbit_cameras.values().any(|cam| cam.moving()) {
            return false;
        }
        // Running animation already redraws. When paused, only a visible
        // camera settling after input should keep the render loop awake.
        let visible = (self.view.paused
            && matches!(self.view.screen, Screen::Dashboard | Screen::Fullscreen))
        .then(|| self.view.visible_widget_indices());
        let widgets = &self.view.config.dashboards[self.view.dashboard].widgets;
        let mut redraw = false;
        for (id, cam) in &mut self.view.orbit_cameras {
            if cam.moving() && cam.step_damping() {
                redraw |= visible.as_ref().is_some_and(|indices| {
                    indices.iter().any(|&i| {
                        widgets[i].id == *id
                            && !self.view.config.is_channel_disabled(widgets[i].kind)
                    })
                });
            }
        }
        redraw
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

    fn poll_whodis_lookup(&mut self) -> bool {
        let Some(rx) = &self.whodis_lookup_rx else {
            return false;
        };
        let Ok(dossier) = rx.try_recv() else {
            return false;
        };
        self.whodis_lookup_rx = None;
        self.apply_whodis_dossier(dossier);
        true
    }

    fn apply_whodis_dossier(&mut self, dossier: crate::providers::whodis::WhodisDossier) {
        let key = format!("{}:whodis", self.view.widget().id);
        let mut snap = crate::model::Snapshot {
            id: "whodis".into(),
            source: dossier.origin.badge().into(),
            observed: dossier.observed_unix,
            fetched: dossier.observed_unix,
            ..Default::default()
        };
        self.view.ops.whodis_session.complete(dossier);
        if let Some(active) = &self.view.ops.whodis_session.active {
            snap.ext = Some(std::sync::Arc::new(crate::model::ExtPayload::Whodis(
                std::sync::Arc::clone(active),
            )));
            self.snapshots.insert(key, snap);
        }
        self.fx.trigger_pulse(self.screen_area, false);
    }

    fn start_whodis_lookup(&mut self, target: String) {
        if self.view.mode == Mode::Demo {
            let d = crate::providers::whodis::demo_for_target(&target);
            self.apply_whodis_dossier(d);
            return;
        }
        self.view
            .ops
            .whodis_session
            .begin_scan(&target, self.view.tick);
        let (tx, rx) = std::sync::mpsc::channel();
        self.whodis_lookup_rx = Some(rx);
        std::thread::spawn(move || {
            let dossier = crate::providers::whodis::investigate_live(&target);
            let _ = tx.send(dossier);
        });
    }

    fn open_whodis_search(&mut self) {
        if self.screen_tracks() && self.view.widget().kind == Kind::Whodis {
            let cur = self
                .view
                .ops
                .whodis_session
                .active
                .as_deref()
                .map_or("", |d| d.target.as_str())
                .to_string();
            self.view.ops.whodis_search.open(&cur);
            self.mouse.reset();
        }
    }

    fn whodis_pivot_or_cycle(&mut self) {
        let w = self.view.widget().clone();
        let ctrl = self
            .view
            .tracking
            .get(&w.id)
            .map(|t| t.whodis)
            .unwrap_or_default();
        let d = crate::whodis_view::active_dossier(
            &self.snapshots,
            &self.view.ops.whodis_session,
            ctrl.demo_idx,
        );
        if let Some(target) = crate::whodis_view::selected_pivot(&d, ctrl, self.view.tick)
            && ctrl.view == crate::whodis_ctrl::WhodisView::PivotGraph
        {
            self.start_whodis_lookup(target);
            return;
        }
        self.view.track(&self.snapshots, WidgetOp::View);
        if self.view.mode == Mode::Demo {
            let idx = self
                .view
                .tracking
                .get(&w.id)
                .map_or(0, |t| t.whodis.demo_idx);
            let next = crate::providers::whodis::demo_dossier(idx);
            self.apply_whodis_dossier(next);
        }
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
            && !self.view.ops.whodis_search.active
            && matches!(self.view.screen, Screen::Dashboard)
            && self.view.nav.focus == FocusMode::Mainframe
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
            self.view.signals.step_schedule(clock);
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
        self.view.nav.screen_area = self.screen_area;
        self.view.normalize_selection();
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
            self.record_snapshot(moon(timestamp));
        }
        // Demo scenes remain deterministic, including the host-telemetry panel.
        if self.view.mode != Mode::Demo
            && enabled
                .iter()
                .any(|&i| needs_host(self.view.widgets()[i].kind))
        {
            let host_snap = self
                .metrics
                .sample_with_tasks(self.view.task_table_visible());
            self.record_snapshot(host_snap);
        }
    }
    pub fn key(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return false;
        }
        if keymap::is_instant_quit(key) {
            return true;
        }
        self.dirty = true;
        if self.view.flight_search.active {
            self.disarm_quit();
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
        if self.view.ops.whodis_search.active {
            self.disarm_quit();
            if key.modifiers.contains(event::KeyModifiers::CONTROL) {
                return false;
            }
            let hist = self.view.ops.whodis_session.history.clone();
            if let crate::whodis_ctrl::WhodisSearchAction::Investigate(target) =
                self.view.ops.whodis_search.handle_key(key.code, &hist)
            {
                self.start_whodis_lookup(target);
            }
            return false;
        }
        match self.view.screen {
            Screen::Picker { .. } | Screen::Commands { .. } => {
                self.disarm_quit();
                self.search_key(key.code)
            }
            Screen::Settings(_) => {
                self.disarm_quit();
                self.settings_key(key);
                false
            }
            Screen::Inspector { .. } | Screen::Help => {
                self.disarm_quit();
                self.overlay_key(key);
                false
            }
            Screen::Dashboard | Screen::Fullscreen => self.handle_desk_key(key),
        }
    }
    fn overlay_key(&mut self, key: KeyEvent) {
        let close = matches!(
            (&self.view.screen, key.code),
            (_, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('e' | 'E'))
                | (Screen::Help, KeyCode::Char('z' | 'Z' | '?'))
                | (Screen::Inspector { .. }, KeyCode::Char('x' | 'X'))
        );
        if close {
            self.return_screen();
        } else if let Screen::Inspector { scroll } = self.view.screen
            && matches!(
                key.code,
                KeyCode::Up
                    | KeyCode::Down
                    | KeyCode::PageUp
                    | KeyCode::PageDown
                    | KeyCode::Home
                    | KeyCode::End
                    | KeyCode::Char('w' | 'W' | 's' | 'S')
            )
        {
            let (max, page) =
                crate::ui::inspector_scroll_bounds(&self.view, &self.snapshots, self.screen_area);
            let scroll = scroll.min(max);
            self.view.screen = Screen::Inspector {
                scroll: match key.code {
                    KeyCode::Up | KeyCode::Char('w' | 'W') => scroll.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('s' | 'S') => (scroll + 1).min(max),
                    KeyCode::PageUp => scroll.saturating_sub(page),
                    KeyCode::PageDown => (scroll + page).min(max),
                    KeyCode::Home => 0,
                    _ => max,
                },
            };
        }
    }
    fn disarm_quit(&mut self) {
        self.quit_armed_at = None;
        self.view.nav.quit_armed = false;
    }
    fn arm_or_quit(&mut self) -> bool {
        if self
            .quit_armed_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(1500))
        {
            self.disarm_quit();
            return true;
        }
        self.quit_armed_at = Some(Instant::now());
        self.view.nav.quit_armed = true;
        false
    }
    pub fn paste(&mut self, text: &str) {
        self.dirty = true;
        if self.view.flight_search.active {
            self.view.flight_search.append(text);
            return;
        }
        if self.view.ops.whodis_search.active {
            self.view.ops.whodis_search.append(text);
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
    fn open_flight_search(&mut self) {
        if self.screen_tracks() && self.view.widget().kind == Kind::Flights {
            self.view.flight_search = crate::ui::FlightSearch {
                active: true,
                ..Default::default()
            };
            self.mouse.reset();
        }
    }
    fn handle_desk_key(&mut self, key: KeyEvent) -> bool {
        if self.handle_ops_key(key) {
            return false;
        }
        let fullscreen = matches!(self.view.screen, Screen::Fullscreen);
        let focus = if self.view.capacity <= 1 {
            FocusMode::Widget
        } else {
            self.view.nav.focus
        };
        let kind = self.view.widget().kind;
        let intent = keymap::resolve_desk(key, focus, fullscreen, kind);
        if intent == DeskIntent::QuitTap {
            return self.arm_or_quit();
        }
        let was_armed = self.quit_armed_at.is_some();
        self.disarm_quit();
        if was_armed && intent == DeskIntent::Back {
            return false;
        }
        self.apply_desk_intent(intent)
    }
    fn handle_ops_key(&mut self, key: KeyEvent) -> bool {
        use event::KeyModifiers;
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('r') {
            self.toggle_dvr();
            return true;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return false;
        }
        match key.code {
            KeyCode::Char('P') => self.toggle_afterglow(),
            KeyCode::Char('L') => self.toggle_loupe(),
            KeyCode::Char('Y') => self.copy_focus_command(),
            _ => return self.handle_dvr_key(key.code),
        }
        true
    }
    fn handle_dvr_key(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Char(',') if self.dvr.is_replaying() || self.dvr.total_frames() > 0 => {
                self.dvr.step(-30, self.view.clock());
            }
            KeyCode::Char('.') if self.dvr.is_replaying() => {
                self.dvr.step(30, self.view.clock());
            }
            KeyCode::Char(' ') if self.dvr.is_replaying() => {
                self.dvr.toggle_play(self.view.clock());
            }
            KeyCode::Esc if self.dvr.is_replaying() => self.dvr.return_live(),
            _ => return false,
        }
        self.sync_dvr_view();
        true
    }
    fn toggle_dvr(&mut self) {
        if self.dvr.is_replaying() {
            self.dvr.return_live();
            self.view.notice = "BLACK BOX: LIVE".into();
        } else {
            self.dvr.enter_scrub(self.view.clock());
            self.view.notice = "BLACK BOX: SCRUB (,/. scrub, Esc live)".into();
        }
        self.sync_dvr_view();
    }
    fn toggle_afterglow(&mut self) {
        self.view.ops.afterglow = !self.view.ops.afterglow;
        self.view.notice = if self.view.ops.afterglow {
            "P31 PHOSPHOR AFTERGLOW: ON".into()
        } else {
            "P31 PHOSPHOR AFTERGLOW: OFF".into()
        };
    }
    fn toggle_loupe(&mut self) {
        self.view.ops.loupe = !self.view.ops.loupe;
        if self.view.ops.loupe && self.view.ops.loupe_cell.is_none() {
            let area = self.view.effective_area();
            self.view.ops.loupe_cell = Some((area.x + area.width / 2, area.y + area.height / 2));
        }
        self.view.notice = if self.view.ops.loupe {
            "OPTICAL FOCUS LOUPE: ON (move mouse)".into()
        } else {
            "OPTICAL FOCUS LOUPE: OFF".into()
        };
    }
    fn copy_focus_command(&mut self) {
        let Some(cmd) = self
            .view
            .ops
            .focus
            .as_ref()
            .and_then(|ctx| ctx.entity.suggested_command())
        else {
            self.view.notice = "No focused Synapse Lens entity to copy".into();
            return;
        };
        let seq = crate::focus::osc52_sequence(&cmd);
        let _ = io::stdout().write_all(seq.as_bytes());
        let _ = io::stdout().flush();
        self.view.notice = format!("Copied (OSC-52): {cmd}");
    }
    fn apply_desk_intent(&mut self, intent: DeskIntent) -> bool {
        match intent {
            DeskIntent::None => {}
            DeskIntent::InstantQuit => return true,
            DeskIntent::QuitTap => return self.arm_or_quit(),
            DeskIntent::OpenCommands => self.open_commands(),
            DeskIntent::OpenConfig => self.open_settings(true),
            DeskIntent::ReplaceWidget => self.open_picker(),
            DeskIntent::OpenInspector if self.screen_tracks() => {
                self.open_overlay(Screen::Inspector { scroll: 0 })
            }
            DeskIntent::OpenHelp => self.open_overlay(Screen::Help),
            DeskIntent::CycleTheme => self.cycle_theme(),
            DeskIntent::CycleLayout => self.cycle_layout(),
            DeskIntent::ToggleRotation => self.toggle_rotation(),
            DeskIntent::TogglePause => self.toggle_pause(),
            DeskIntent::StepChannel(dir) => self.step_channel(dir),
            DeskIntent::StepPage(dir) => self.page(dir),
            DeskIntent::JumpChannel(pos) => self.jump_channel(pos),
            DeskIntent::SelectDashboard(idx) => self.select_dashboard(idx),
            DeskIntent::StepDashboard(dir) => self.step_dashboard(dir),
            DeskIntent::Engage => self.engage(),
            DeskIntent::Back => self.back(),
            DeskIntent::MoveHighlight(dir) => self.move_highlight(dir),
            DeskIntent::ReorderSlot(dir) => self.reorder_slot(dir),
            DeskIntent::Widget(op) if self.screen_tracks() => self.apply_widget_op(op),
            DeskIntent::OpenInspector | DeskIntent::Widget(_) => {}
        }
        false
    }
    fn open_picker(&mut self) {
        self.open_overlay(Screen::Picker {
            query: String::new(),
            cursor: 0,
        });
    }
    fn toggle_rotation(&mut self) {
        self.view.config.rotation.enabled = !self.view.config.rotation.enabled;
        self.rotation_elapsed = Duration::ZERO;
        self.persist();
    }
    fn toggle_pause(&mut self) {
        self.view.paused = !self.view.paused;
        self.view.config.animation = !self.view.paused;
    }
    fn step_dashboard(&mut self, dir: isize) {
        let len = self.view.config.dashboards.len();
        if len > 0 {
            let next = (self.view.dashboard as isize + dir).rem_euclid(len as isize) as usize;
            self.select_dashboard(next);
        }
    }
    fn engage(&mut self) {
        if matches!(self.view.screen, Screen::Fullscreen) {
            self.view.screen = Screen::Dashboard;
            self.view.nav.focus = self.view.nav.fullscreen_from;
            self.fx.trigger_focus(self.screen_area, self.view.palette());
            return;
        }
        if self.view.nav.focus == FocusMode::Mainframe {
            if self.view.layout() == DeskLayout::ControlDesk && self.view.nav.zone == DeskZone::Rail
            {
                self.view.nav.zone = DeskZone::Pane(0);
                self.view.selected = self.view.desk_hero();
            }
            if self.view.widget().kind.is_interactive() {
                self.view.nav.focus = FocusMode::Widget;
            } else {
                self.view.nav.fullscreen_from = FocusMode::Mainframe;
                self.view.screen = Screen::Fullscreen;
                self.fx.trigger_focus(self.screen_area, self.view.palette());
            }
            return;
        }
        self.view.nav.fullscreen_from = FocusMode::Widget;
        self.view.screen = Screen::Fullscreen;
        self.fx.trigger_focus(self.screen_area, self.view.palette());
    }
    fn back(&mut self) {
        if matches!(self.view.screen, Screen::Fullscreen) {
            self.view.screen = Screen::Dashboard;
            self.view.nav.focus = self.view.nav.fullscreen_from;
            self.fx.trigger_focus(self.screen_area, self.view.palette());
            return;
        }
        if self.view.nav.focus == FocusMode::Widget {
            self.view.nav.focus = FocusMode::Mainframe;
            self.view.nav.last_move = None;
        }
    }
    fn apply_widget_op(&mut self, op: WidgetOp) {
        let kind = self.view.widget().kind;
        match (kind, op) {
            (Kind::Flights, WidgetOp::Verb) => self.open_flight_search(),
            (Kind::Whodis, WidgetOp::Verb) => self.open_whodis_search(),
            (Kind::Whodis, WidgetOp::View) => self.whodis_pivot_or_cycle(),
            (Kind::Opsec, WidgetOp::Verb) => {
                self.view.track(&self.snapshots, op);
                self.fx.trigger_pulse(self.screen_area, false);
            }
            (Kind::Wireframe, WidgetOp::View) => self.cycle_wireframe_mesh(),
            _ => self.view.track(&self.snapshots, op),
        }
    }
    fn set_desk_hero(&mut self, next_hero: usize) {
        let old_hero = self.view.desk_hero();
        if old_hero != next_hero {
            for pin in &mut self.view.nav.pins {
                if *pin == Some(next_hero) {
                    *pin = Some(old_hero);
                }
            }
        }
        self.view.nav.hero = Some(next_hero);
        self.view.selected = next_hero;
        self.view.normalize_selection();
    }
    fn move_highlight(&mut self, dir: Dir) {
        let plan = self.view.current_plan();
        if self.view.layout() == DeskLayout::ControlDesk
            && plan.rail.is_some()
            && self.view.nav.zone == DeskZone::Rail
        {
            self.move_in_rail(dir, &plan);
            return;
        }
        let from = plan
            .slot_for_widget(self.view.selected)
            .map_or(self.view.nav.zone, DeskZone::Pane);
        let Some(next) = crate::layout::neighbor(&plan, from, dir, self.view.nav.last_move) else {
            return;
        };
        self.view.nav.last_move = Some((dir, from));
        self.view.nav.zone = next;
        match next {
            DeskZone::Rail => self.view.selected = self.view.desk_hero(),
            DeskZone::Pane(slot) => {
                if let Some(p) = plan.panes_slice().get(slot).and_then(|s| *s) {
                    self.view.selected = p.index;
                }
            }
        }
    }
    fn move_in_rail(&mut self, dir: Dir, plan: &crate::layout::LayoutPlan) {
        match dir {
            Dir::Up | Dir::Down => {
                let enabled = self.view.enabled_widget_indices();
                let end = (plan.page_start + plan.page_len).min(enabled.len());
                let page = &enabled[plan.page_start..end];
                if page.is_empty() {
                    return;
                }
                let cur = page
                    .iter()
                    .position(|&i| i == self.view.desk_hero())
                    .unwrap_or(0);
                let step = if dir == Dir::Down { 1isize } else { -1 };
                let next_pos = (cur as isize + step).rem_euclid(page.len() as isize) as usize;
                self.set_desk_hero(page[next_pos]);
                self.view.nav.last_move = None;
            }
            Dir::Right => {
                if let Some(p) = plan.panes_slice().first().and_then(|s| *s) {
                    self.view.nav.last_move = Some((Dir::Right, DeskZone::Rail));
                    self.view.nav.zone = DeskZone::Pane(0);
                    self.view.selected = p.index;
                }
            }
            Dir::Left => {}
        }
    }
    fn reorder_slot(&mut self, dir: Dir) {
        let plan = self.view.current_plan();
        if self.view.layout() == DeskLayout::ControlDesk
            && plan.rail.is_some()
            && self.view.nav.zone == DeskZone::Rail
        {
            self.reorder_rail_slot(dir);
            return;
        }
        let from = plan
            .slot_for_widget(self.view.selected)
            .map_or(self.view.nav.zone, DeskZone::Pane);
        let Some(DeskZone::Pane(other_slot)) = crate::layout::neighbor(&plan, from, dir, None)
        else {
            return;
        };
        let Some(other_pane) = plan.panes_slice().get(other_slot).and_then(|s| *s) else {
            return;
        };
        let a = self.view.selected;
        let b = other_pane.index;
        if a == b {
            return;
        }
        let mut candidate = self.view.config.clone();
        candidate.dashboards[self.view.dashboard].widgets.swap(a, b);
        if self.save_candidate(candidate) {
            self.swap_nav_refs(a, b);
            self.view.selected = b;
            self.view.nav.zone = DeskZone::Pane(other_slot);
            self.view.nav.last_move = None;
            self.configure_feeds();
        }
    }
    fn reorder_rail_slot(&mut self, dir: Dir) {
        let delta = match dir {
            Dir::Up => -1isize,
            Dir::Down => 1isize,
            _ => return,
        };
        let enabled = self.view.enabled_widget_indices();
        let Some(pos) = enabled.iter().position(|&i| i == self.view.selected) else {
            return;
        };
        let next_pos = pos as isize + delta;
        if next_pos < 0 || next_pos as usize >= enabled.len() {
            return;
        }
        let a = enabled[pos];
        let b = enabled[next_pos as usize];
        let mut candidate = self.view.config.clone();
        candidate.dashboards[self.view.dashboard].widgets.swap(a, b);
        if self.save_candidate(candidate) {
            self.swap_nav_refs(a, b);
            self.view.selected = b;
            self.view.nav.hero = Some(b);
            self.configure_feeds();
        }
    }
    fn swap_nav_refs(&mut self, a: usize, b: usize) {
        if self.view.nav.hero == Some(a) {
            self.view.nav.hero = Some(b);
        } else if self.view.nav.hero == Some(b) {
            self.view.nav.hero = Some(a);
        }
        for pin in &mut self.view.nav.pins {
            if *pin == Some(a) {
                *pin = Some(b);
            } else if *pin == Some(b) {
                *pin = Some(a);
            }
        }
    }
    fn step_channel(&mut self, direction: isize) {
        let enabled = self.view.enabled_widget_indices();
        if enabled.is_empty() {
            return;
        }
        let cur = enabled
            .iter()
            .position(|&i| i == self.view.selected)
            .unwrap_or(0);
        let next = enabled[(cur as isize + direction).rem_euclid(enabled.len() as isize) as usize];
        self.select_channel_preserving_depth(next);
    }
    fn jump_channel(&mut self, pos: usize) {
        if let Some(&index) = self.view.enabled_widget_indices().get(pos) {
            self.select_channel_preserving_depth(index);
        }
    }
    fn select_channel_preserving_depth(&mut self, next: usize) {
        self.view.nav.last_move = None;
        if self.view.layout() == DeskLayout::ControlDesk {
            self.set_desk_hero(next);
            if self.view.nav.zone != DeskZone::Rail {
                self.view.nav.zone = DeskZone::Pane(0);
            }
        } else {
            self.view.selected = next;
            self.view.nav.hero = Some(next);
            let plan = self.view.current_plan();
            if let Some(slot) = plan.slot_for_widget(next) {
                self.view.nav.zone = DeskZone::Pane(slot);
            }
        }
        if self.view.nav.focus == FocusMode::Widget
            && !matches!(self.view.screen, Screen::Fullscreen)
            && !self.view.widget().kind.is_interactive()
        {
            self.view.nav.focus = FocusMode::Mainframe;
        }
    }
    fn page(&mut self, direction: isize) {
        let enabled = self.view.enabled_widget_indices();
        if enabled.is_empty() {
            return;
        }
        let body = self.view.effective_body();
        let size = crate::layout::page_size(self.view.layout(), body, self.view.capacity).max(1);
        let anchor = if self.view.layout() == DeskLayout::ControlDesk {
            self.view.desk_hero()
        } else {
            self.view.selected
        };
        let pos = enabled.iter().position(|&i| i == anchor).unwrap_or(0);
        let pages = enabled.len().div_ceil(size);
        let next_page = (pos as isize / size as isize + direction).rem_euclid(pages as isize);
        let next_pos = (next_page as usize * size + pos % size).min(enabled.len() - 1);
        let next = enabled[next_pos];
        if self.view.layout() == DeskLayout::ControlDesk {
            self.view.nav.pins = [None; 5];
        }
        self.select_channel_preserving_depth(next);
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
    fn open_visible_widgets_settings(&mut self) {
        self.open_settings(false);
        if let Screen::Settings(settings) = &mut self.view.screen {
            settings.show_slots();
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
        self.view.nav.hero = Some(self.view.selected);
        self.view.nav.zone = DeskZone::Pane(0);
        self.view.nav.last_move = None;
        self.view.nav.focus = if next == DeskLayout::Cinema {
            FocusMode::Widget
        } else {
            FocusMode::Mainframe
        };
        self.view.normalize_selection();
        self.persist();
        self.trigger_switch_fx();
    }
    pub fn mouse_event(&mut self, event: MouseEvent) {
        self.disarm_quit();
        if self.view.ops.loupe {
            self.view.ops.loupe_cell = Some((event.column, event.row));
            self.dirty = true;
        }
        if self.view.flight_search.active
            || self.view.ops.whodis_search.active
            || !self.screen_tracks()
        {
            return;
        }
        let now_ms = self.started.elapsed().as_millis() as u64;
        let action = self.mouse.handle(event, &self.hits, now_ms);
        self.dirty |= action != MouseAction::None;
        self.apply_mouse_action_at(action, event.column, event.row);
    }
    #[cfg(test)]
    fn control(&mut self, code: KeyCode) -> bool {
        self.key(KeyEvent::new(code, event::KeyModifiers::NONE))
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
            MouseAction::FocusPane(index) => self.click_pane(index, col, row),
            MouseAction::FocusRail(index) => self.click_rail(index),
            MouseAction::ToggleFullscreen(index) => {
                if !self.repeat_archive_pick(index, col, row) {
                    self.double_click_pane(index);
                }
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
            MouseAction::ToggleTour => self.view.track(&self.snapshots, WidgetOp::Tour),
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
            MouseAction::ScrollChannel(delta) => self.step_channel(if delta > 0 { -1 } else { 1 }),
            MouseAction::ScrollPane { index, delta } => self.scroll_pane(index, delta),
            MouseAction::DragPane { index, dx, dy } => self.drag_pane(index, dx, dy),
            MouseAction::None | MouseAction::EndDrag => {}
        }
    }
    fn click_pane(&mut self, index: usize, col: u16, row: u16) {
        let already_active = index == self.view.selected && self.view.is_widget_active();
        if already_active {
            if let Some(inner) = self.hits.focused_inner {
                self.view.pick_map_item(&self.snapshots, inner, col, row);
            }
            return;
        }
        self.focus_pane(index);
        if self.view.widget().kind.is_interactive() {
            self.view.nav.focus = FocusMode::Widget;
        }
    }
    fn click_rail(&mut self, index: usize) {
        if !self.view.enabled_widget_indices().contains(&index) {
            return;
        }
        self.set_desk_hero(index);
        self.view.nav.zone = DeskZone::Rail;
        self.view.nav.focus = FocusMode::Mainframe;
        self.view.nav.last_move = None;
    }
    fn repeat_archive_pick(&mut self, index: usize, col: u16, row: u16) -> bool {
        let kind = self.view.widget().kind;
        let is_archive = matches!(
            kind,
            Kind::PolarIce
                | Kind::OceanCargo
                | Kind::CanyonRelief
                | Kind::TransitLab
                | Kind::Ridgecrest
                | Kind::Whodis
                | Kind::SolarRadio
                | Kind::AerosolPrism
                | Kind::GridEclipse
                | Kind::WaveSpectrum
        ) || (kind == Kind::OceanDrifters
            && self
                .view
                .tracking
                .get(&self.view.widget().id)
                .is_some_and(|t| t.drifter.spurs.is_some()));
        index == self.view.selected
            && self.view.is_widget_active()
            && is_archive
            && self
                .hits
                .focused_inner
                .is_some_and(|inner| self.view.pick_map_item(&self.snapshots, inner, col, row))
    }
    fn double_click_pane(&mut self, index: usize) {
        self.focus_pane(index);
        if matches!(self.view.screen, Screen::Fullscreen) {
            self.back();
        } else {
            self.view.nav.fullscreen_from = self.view.nav.focus;
            self.view.screen = Screen::Fullscreen;
            self.fx.trigger_focus(self.screen_area, self.view.palette());
        }
    }
    fn focus_pane(&mut self, index: usize) {
        if !self.view.enabled_widget_indices().contains(&index) {
            return;
        }
        if index != self.view.selected {
            self.view.secondary = self.view.selected;
            self.view.selected = index;
        }
        let plan = self.view.current_plan();
        if let Some(slot) = plan.slot_for_widget(index) {
            self.view.nav.zone = DeskZone::Pane(slot);
        } else if self.view.layout() == DeskLayout::ControlDesk {
            self.set_desk_hero(index);
            self.view.nav.zone = DeskZone::Pane(0);
        }
        self.view.nav.last_move = None;
    }
    fn scroll_pane(&mut self, index: usize, delta: i8) {
        if index != self.view.selected || !self.view.is_widget_active() {
            self.focus_pane(index);
            return;
        }
        let op = scroll_widget_op(
            self.view.widget().kind,
            self.view.task_table_visible(),
            delta,
        );
        self.apply_widget_op(op);
    }
    fn drag_pane(&mut self, index: usize, dx: i16, dy: i16) {
        self.focus_pane(index);
        if self.view.widget().kind.is_interactive() {
            self.view.nav.focus = FocusMode::Widget;
        }
        if self.pane_can_orbit() {
            let id = self.view.widget().id.clone();
            self.view.orbit_cameras.entry(id).or_default().drag(dx, dy);
        }
    }
    fn pane_can_orbit(&self) -> bool {
        let w = self.view.widget();
        match w.kind {
            Kind::Wireframe | Kind::Seismology => true,
            Kind::WeatherRadar => self
                .view
                .radar_ctrls
                .get(&w.id)
                .is_some_and(|c| c.view == crate::radar_view::RadarView::Global),
            Kind::RadioAbsorption => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.radio.view == crate::tracking::RadioView::Globe3D),
            Kind::FireballArchive => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.fireball.view == crate::tracking::FireballView::Globe3D),
            Kind::ExoplanetAtlas => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.exoplanet.view != crate::tracking::ExoplanetView::Compare),
            Kind::FlybyDesk => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.flyby.view == crate::tracking::FlybyView::Corridor3D),
            Kind::Magnetometer => self.view.tracking.get(&w.id).is_some_and(|t| {
                t.magnetometer.view == crate::tracking::MagnetometerView::Hodogram3D
            }),
            Kind::EarthRotation => self
                .view
                .tracking
                .get(&w.id)
                .is_some_and(|t| t.earth_rot.view == crate::tracking::EarthRotView::Helix3D),
            Kind::DartTsunami => self
                .view
                .tracking
                .get(&w.id)
                .is_some_and(|t| t.dart.view == crate::tracking::DartView::Bathymetry3D),
            Kind::SoundingDesk => self
                .view
                .tracking
                .get(&w.id)
                .is_some_and(|t| t.sounding.view == crate::tracking::SoundingView::WindSpiral3D),
            Kind::MarsRelief => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.mars.view == crate::tracking::MarsView::Relief3D),
            Kind::EclipseShadow => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.eclipse.view == crate::tracking::EclipseView::UmbraGlobe3D),
            Kind::OceanDrifters => self.view.tracking.get(&w.id).is_some_and(|t| {
                t.drifter.spurs.is_none()
                    && t.drifter.view == crate::tracking::DrifterView::OceanGlobe3D
            }),
            Kind::CanyonRelief => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.canyon_relief.is_3d()),
            Kind::Ridgecrest => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.ridgecrest.is_3d()),
            Kind::Whodis => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.whodis.view.is_3d()),
            Kind::SolarRadio | Kind::AerosolPrism | Kind::GridEclipse | Kind::WaveSpectrum => {
                self.is_rd2_3d(w.kind, &w.id)
            }
            Kind::SolarButterfly => self
                .view
                .tracking
                .get(&w.id)
                .is_some_and(|t| t.butterfly.view == crate::tracking::ButterflyView::Dynamo3D),
            Kind::SaturnOccultation => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.saturn_uvis.view == crate::tracking::SaturnUvisView::Rings3D),
            Kind::SubsurfaceLab => self
                .view
                .tracking
                .get(&w.id)
                .is_none_or(|t| t.subsurface.view == crate::tracking::SubsurfaceView::Core3D),
            other if crate::ext_registry::is_ext_kind(other) => {
                let c = self
                    .view
                    .tracking
                    .get(&w.id)
                    .map(|t| t.ext)
                    .unwrap_or_default();
                crate::ext_registry::supports_3d_drag(other, c)
            }
            Kind::Solar => {
                self.view
                    .aurora_ctrls
                    .get(&w.id)
                    .is_some_and(|c| c.solar_page == crate::aurora_view::SolarPage::HfRadio)
                    && self
                        .view
                        .tracking
                        .get(&w.id)
                        .is_none_or(|t| t.radio.view == crate::tracking::RadioView::Globe3D)
            }
            _ => false,
        }
    }
    fn is_rd2_3d(&self, kind: Kind, id: &str) -> bool {
        let t = self.view.tracking.get(id);
        match kind {
            Kind::SolarRadio => t.is_none_or(|t| t.solar_radio.is_3d()),
            Kind::AerosolPrism => t.is_none_or(|t| t.aerosol_prism.is_3d()),
            Kind::GridEclipse => t.is_none_or(|t| t.grid_eclipse.is_3d()),
            Kind::WaveSpectrum => t.is_none_or(|t| t.wave_spectrum.is_3d()),
            _ => false,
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
        self.view.nav.focus = self.return_focus;
    }
    fn open_overlay(&mut self, screen: Screen) {
        match self.view.screen {
            Screen::Dashboard => {
                self.return_fullscreen = false;
                self.return_focus = self.view.nav.focus;
            }
            Screen::Fullscreen => {
                self.return_fullscreen = true;
                self.return_focus = self.view.nav.focus;
            }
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
    fn search_key(&mut self, code: KeyCode) -> bool {
        if matches!(self.view.screen, Screen::Commands { .. })
            && matches!(code, KeyCode::Tab | KeyCode::BackTab)
        {
            self.open_settings(false);
            return false;
        }
        self.search_input(code)
    }
    fn search_input(&mut self, code: KeyCode) -> bool {
        let count = match &self.view.screen {
            Screen::Commands { query, .. } => crate::commands::items(&self.view, query).len(),
            Screen::Picker { query, .. } => crate::ui::picker_items(query).len(),
            _ => return false,
        };
        let (query, cursor) = match &mut self.view.screen {
            Screen::Commands { query, cursor } | Screen::Picker { query, cursor } => {
                (query, cursor)
            }
            _ => return false,
        };
        match code {
            KeyCode::Esc => self.return_screen(),
            KeyCode::Up | KeyCode::BackTab => *cursor = cursor.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => *cursor = (*cursor + 1).min(count.saturating_sub(1)),
            KeyCode::Enter => return self.accept_search(),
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
        false
    }
    fn accept_search(&mut self) -> bool {
        match &self.view.screen {
            Screen::Picker { query, cursor } => {
                if let Some(kind) = crate::ui::picker_items(query).get(*cursor) {
                    self.replace(*kind);
                }
                false
            }
            Screen::Commands { query, cursor } => {
                if let Some(command) = crate::commands::items(&self.view, query).get(*cursor) {
                    let target = command.target;
                    self.return_screen();
                    self.run_command(target)
                } else {
                    false
                }
            }
            _ => false,
        }
    }
    fn run_command(&mut self, target: crate::commands::Target) -> bool {
        use crate::commands::Target;
        match target {
            Target::Key(key) => {
                let ev = KeyEvent::new(key, event::KeyModifiers::NONE);
                return self.handle_desk_key(ev);
            }
            Target::Widget(op) => {
                if self.screen_tracks() {
                    self.apply_widget_op(op);
                }
            }
            Target::Channel(index) => self.select_channel_preserving_depth(index),
            Target::ToggleAscii => {
                self.view.ascii = !self.view.ascii;
                self.view.config.ascii = self.view.ascii;
            }
            Target::ToggleReducedColor => {
                self.view.reduced_color = !self.view.reduced_color;
                self.view.config.reduced_color = self.view.reduced_color;
            }
            Target::ToggleCrt => {
                self.view.config.crt_scanlines = !self.view.config.crt_scanlines;
                self.persist();
            }
            Target::ToggleAfterglow => self.toggle_afterglow(),
            Target::ToggleLoupe => self.toggle_loupe(),
            Target::ToggleDvr => self.toggle_dvr(),
            Target::CopyFocusCmd => self.copy_focus_command(),
            Target::ToggleReactive => {
                self.view.config.audio_reactive = !self.view.config.audio_reactive;
                self.persist();
            }
            Target::ToggleUsageHud => self.toggle_ai_usage(),
            Target::CycleTopBarStyle => self.cycle_top_bar_style(),
            Target::OpenTopBarSettings => self.open_top_bar_settings(),
            Target::OpenVisibleWidgets => self.open_visible_widgets_settings(),
            Target::Quit => return true,
        }
        false
    }
    fn cycle_wireframe_mesh(&mut self) {
        let mut candidate = self.view.config.clone();
        let widget = &mut candidate.dashboards[self.view.dashboard].widgets[self.view.selected];
        widget.mesh = widget.mesh.next();
        self.save_candidate(candidate);
    }
    fn replace(&mut self, kind: crate::scenes::Kind) {
        let mut candidate = self.view.config.clone();
        candidate.set_channel_disabled(kind, false);
        let widget = &mut candidate.dashboards[self.view.dashboard].widgets[self.view.selected];
        let old_id = widget.id.clone();
        let changed = widget.kind != kind;
        widget.kind = kind;
        if self.save_candidate(candidate) {
            if changed {
                self.view.clear_widget_state(&old_id);
            }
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
        let visible = self.view.visible_widget_indices();
        let mut settings = crate::settings::Settings::new_with_visible(
            &self.view.config,
            &self.credentials,
            self.view.dashboard,
            widget.then_some(self.view.selected),
            visible,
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
        let ai_changed = ai_usage_config_changed(&self.view.config.top_bar, &config.top_bar);
        self.persist_settings_bundle(&config, &credentials)?;
        let changed_ids = changed_widget_ids(&self.view.config, &config);
        let previous = &self.view.config.dashboards[self.view.dashboard];
        let dashboard = config
            .dashboards
            .iter()
            .position(|d| d.id == previous.id)
            .unwrap_or(0);
        let next = &config.dashboards[dashboard];
        if previous.id == next.id
            && !previous
                .widgets
                .iter()
                .map(|w| &w.id)
                .eq(next.widgets.iter().map(|w| &w.id))
        {
            let remap = |index: usize| {
                let id = &previous.widgets.get(index)?.id;
                next.widgets.iter().position(|w| &w.id == id)
            };
            self.view.selected = remap(self.view.selected)
                .unwrap_or_else(|| self.view.selected.min(next.widgets.len().saturating_sub(1)));
            self.view.secondary = remap(self.view.secondary).unwrap_or(self.view.selected);
            self.view.nav.hero = self.view.nav.hero.and_then(remap);
            self.view.nav.pins = self.view.nav.pins.map(|p| p.and_then(remap));
            if let DeskZone::Pane(index) = self.view.nav.zone {
                self.view.nav.zone = DeskZone::Pane(remap(index).unwrap_or(self.view.selected));
            }
            self.view.nav.last_move = None;
        }
        self.view.dashboard = dashboard;
        self.view.paused = !config.animation;
        self.view.ascii = config.ascii;
        self.view.reduced_color = config.reduced_color;
        self.view.config = config;
        for wid in &changed_ids {
            self.view.clear_widget_state(wid);
        }
        self.credentials = credentials;
        self.rotation_elapsed = Duration::ZERO;
        if ai_changed {
            self.rebuild_ai_poller();
        }
        self.configure_feeds();
        Ok(())
    }
    fn persist_settings_bundle(
        &self,
        config: &Config,
        credentials: &crate::credentials::SavedCredentials,
    ) -> Result<(), String> {
        let changed = *credentials != self.credentials;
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
        Ok(())
    }
}

fn scroll_widget_op(kind: Kind, task_table_visible: bool, delta: i8) -> WidgetOp {
    let dir = if delta > 0 { -1 } else { 1 };
    if matches!(
        kind,
        Kind::Wireframe | Kind::Satellites | Kind::Flights | Kind::Seismology | Kind::WeatherRadar
    ) {
        WidgetOp::Zoom(-dir)
    } else if kind == Kind::System && task_table_visible {
        WidgetOp::Item(dir)
    } else if keymap::widget_keys(kind).tab.is_some() {
        WidgetOp::Tab(dir)
    } else {
        WidgetOp::Item(dir)
    }
}

fn ai_usage_config_changed(
    old: &crate::config::TopBarConfig,
    new: &crate::config::TopBarConfig,
) -> bool {
    old.ai_usage != new.ai_usage
        || old.ai_source != new.ai_source
        || old.ai_command != new.ai_command
        || old.ai_refresh_secs != new.ai_refresh_secs
}

fn changed_widget_ids(old: &Config, new: &Config) -> Vec<String> {
    let mut next_kinds = BTreeMap::new();
    for w in new.dashboards.iter().flat_map(|d| &d.widgets) {
        next_kinds.insert(w.id.as_str(), w.kind);
    }
    old.dashboards
        .iter()
        .flat_map(|d| &d.widgets)
        .filter(|w| next_kinds.get(w.id.as_str()) != Some(&w.kind))
        .map(|w| w.id.clone())
        .collect()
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
                let active_snaps = app.dvr.active_sources().unwrap_or(&app.snapshots);
                draw_with_fx(
                    frame,
                    &app.view,
                    active_snaps,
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
        a.control(KeyCode::Char('x'));
        assert!(!a.view.task_table_visible());
    }

    #[test]
    fn global_threats_hotkeys_and_tabs_work() {
        use crate::global_threats::GlobalThreatView;
        let mut a = app();
        a.control(KeyCode::Char('0'));
        assert_eq!(a.view.widget().kind, crate::scenes::Kind::GlobalThreats);
        a.control(KeyCode::Enter);
        assert_eq!(a.view.nav.focus, crate::keymap::FocusMode::Widget);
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
        a.control(KeyCode::Down);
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
        assert_eq!(a.view.selected, 6);
        a.control(KeyCode::BackTab);
        assert_eq!(a.view.selected, 5);
        a.control(KeyCode::PageDown);
        assert_eq!(a.view.selected, 11);
        a.control(KeyCode::Enter);
        assert_eq!(a.view.nav.focus, crate::keymap::FocusMode::Widget);
        assert!(matches!(a.view.screen, Screen::Dashboard));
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
        assert_eq!(a.view.nav.focus, crate::keymap::FocusMode::Widget);
        a.control(KeyCode::Esc);
        assert_eq!(a.view.nav.focus, crate::keymap::FocusMode::Mainframe);
    }
    #[test]
    fn footer_shows_wasd_cluster_without_opsec() {
        let a = app();
        let footer = footer_line(&a.view);
        for expected in [
            "WASD Move",
            "E Engage",
            "R Replace",
            "G Config",
            "V Layout",
            "T Rotate",
            "Tab Ch",
            "C Theme",
            "X Src",
            "~ Cmds",
            "Z Help",
            "QQ Quit",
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
            KeyCode::Down,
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
        press(&mut a, KeyCode::Esc);
        assert!(a.view.config.is_channel_disabled(Kind::Flights));
        assert!(a.feed_widgets().iter().all(|w| w.kind != Kind::Flights));
        assert!(crate::commands::items(&a.view, "air traffic").is_empty());
        assert_eq!(a.view.selected, 8);
        press(&mut a, KeyCode::BackTab);
        assert_eq!(a.view.selected, 6);
        for code in [
            KeyCode::Tab,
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
        press(&mut a, KeyCode::Enter);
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
        press(&mut a, KeyCode::Enter);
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
        press(&mut a, KeyCode::Char('f'));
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
        press(&mut a, KeyCode::Enter);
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
        for code in [KeyCode::Right, KeyCode::Down, KeyCode::Char('+')] {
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
            KeyCode::Char('v'),
            KeyCode::Left,
            KeyCode::Up,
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
        press(&mut a, KeyCode::Down);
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
        a.control(KeyCode::Char('v'));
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
        a.control(KeyCode::Char('v'));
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
        assert!(matches!(a.view.screen, Screen::Inspector { .. }));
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
    fn feed_updates_route_provider_changes_but_not_failures_into_world_pulse() {
        use crate::model::{DeclaredStatus, ServiceId, ServiceReading};
        let mut a = app();
        a.view.mode = Mode::Live;
        let now = a.view.clock();
        let snapshot = |state, checked, error| Snapshot {
            id: "fixture:service-status".into(),
            service_status: Some(Arc::new(vec![ServiceReading {
                id: ServiceId::Docker,
                state,
                checked,
                cached: false,
                description: String::new(),
            }])),
            error,
            ..Snapshot::default()
        };
        let original = a.view.signals.pulses.generation();
        a.apply_feed_snapshot(snapshot(DeclaredStatus::Operational, now - 30, None));
        a.apply_feed_snapshot(snapshot(
            DeclaredStatus::MajorImpact,
            now - 15,
            Some("request failed".into()),
        ));
        assert_eq!(a.view.signals.pulses.generation(), original);
        a.apply_feed_snapshot(snapshot(DeclaredStatus::Degraded, now, None));
        assert_eq!(a.view.signals.pulses.generation(), original + 1);
        assert_eq!(
            a.view.signals.pulses.latest().unwrap().summary(),
            "Docker reports degraded (was operational)"
        );
    }

    #[test]
    fn a_paused_visible_camera_repaints_until_inertia_settles() {
        let mut a = app();
        a.view.config.top_bar.ai_usage = false;
        a.view.config.set_channel_disabled(Kind::Wireframe, true);
        a.view.config.dashboards[0].widgets[0].kind = Kind::Seismology;
        a.view.selected = 0;
        a.view.paused = true;
        a.view.screen = Screen::Fullscreen;
        let id = a.view.widget().id.clone();
        a.view
            .orbit_cameras
            .entry(id.clone())
            .or_default()
            .drag(4, 1);
        let pose = a.view.orbit_cameras[&id];
        let tick = a.view.tick;
        a.dirty = false;
        a.update(Duration::from_millis(20));
        assert!(a.dirty);
        assert_ne!(a.view.orbit_cameras[&id].yaw_off, pose.yaw_off);
        assert_eq!(
            a.view.tick, tick,
            "manual camera motion does not restart ticks"
        );
        for _ in 0..120 {
            a.step_orbit_cameras();
        }
        assert!(!a.view.orbit_cameras[&id].moving());
        assert!(!a.step_orbit_cameras());
        a.view.orbit_cameras.get_mut(&id).unwrap().drag(4, 1);
        a.view.selected = 1;
        let pose = a.view.orbit_cameras[&id];
        assert!(!a.step_orbit_cameras(), "hidden motion should not redraw");
        assert_ne!(a.view.orbit_cameras[&id].yaw_off, pose.yaw_off);
    }

    #[test]
    fn source_inspector_scroll_is_bounded_and_resets_on_reopen() {
        let mut a = app();
        a.resize(36, 12);
        a.view.config.dashboards[0].widgets[a.view.selected].kind = Kind::Scope;
        a.open_overlay(Screen::Inspector { scroll: 0 });
        a.control(KeyCode::End);
        let Screen::Inspector { scroll: end } = a.view.screen else {
            panic!("inspector closed")
        };
        assert!(end > 1);
        a.control(KeyCode::Down);
        assert!(matches!(a.view.screen, Screen::Inspector { scroll } if scroll == end));
        a.control(KeyCode::PageUp);
        assert!(matches!(a.view.screen, Screen::Inspector { scroll } if scroll < end));
        a.control(KeyCode::Home);
        assert!(matches!(a.view.screen, Screen::Inspector { scroll: 0 }));
        a.control(KeyCode::End);
        a.control(KeyCode::Esc);
        a.open_overlay(Screen::Inspector { scroll: 0 });
        assert!(matches!(a.view.screen, Screen::Inspector { scroll: 0 }));
    }

    #[test]
    fn inspector_wasd_scrolls_one_line() {
        let mut a = app();
        a.resize(36, 12);
        a.view.config.dashboards[0].widgets[a.view.selected].kind = Kind::Scope;
        a.open_overlay(Screen::Inspector { scroll: 0 });
        a.control(KeyCode::Char('s'));
        assert!(matches!(a.view.screen, Screen::Inspector { scroll: 1 }));
        a.control(KeyCode::Char('S'));
        assert!(matches!(a.view.screen, Screen::Inspector { scroll: 2 }));
        a.control(KeyCode::Char('w'));
        assert!(matches!(a.view.screen, Screen::Inspector { scroll: 1 }));
        a.control(KeyCode::Char('W'));
        assert!(matches!(a.view.screen, Screen::Inspector { scroll: 0 }));
        a.control(KeyCode::Char('W'));
        assert!(matches!(a.view.screen, Screen::Inspector { scroll: 0 }));
    }

    #[test]
    fn mesh_models_roundtrip_without_changing_other_widgets() {
        use crate::mesh::Mesh;
        let mut a = app();
        a.control(KeyCode::Enter);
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
            a.control(KeyCode::Char('v'));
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
        a.control(KeyCode::Char('g'));
        assert!(!a.key(KeyEvent::new(KeyCode::Char('q'), event::KeyModifiers::NONE)));
        a.update(Duration::from_secs(60));
        assert_eq!(a.view.dashboard, 0);
        a.key(KeyEvent::new(KeyCode::Esc, event::KeyModifiers::NONE));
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
        a.control(KeyCode::Char('c'));
        assert_eq!(a.view.config.theme, crate::palette::ThemeId::AmberCrt);
        a.control(KeyCode::Char('v'));
        assert_eq!(a.view.layout(), crate::layout::DeskLayout::CommandGrid);
        a.run_command(crate::commands::Target::ToggleCrt);
        assert!(a.view.config.crt_scanlines);
        a.control(KeyCode::Char('5'));
        a.control(KeyCode::Enter);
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
        a.control(KeyCode::Enter);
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
        a.control(KeyCode::Enter);
        let id = a.view.widget().id.clone();
        a.control(KeyCode::Right);
        assert_eq!(a.view.tracking[&id].stock_index(6), Some(1));
        a.control(KeyCode::Left);
        assert_eq!(a.view.tracking[&id].stock_index(6), Some(0));
        a.control(KeyCode::Char('t'));
        assert_eq!(a.view.tracking[&id].stock_index(6), None);

        a.control(KeyCode::Char('c'));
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
        a.control(KeyCode::Enter);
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
        a.control(KeyCode::Enter);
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
        a.control(KeyCode::Right);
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
    fn demo_ai_usage_defaults_off_and_palette_toggles_without_poller() {
        let mut a = app();
        assert!(!a.view.config.top_bar.ai_usage);
        assert!(a.ai_poller.is_none());
        assert_eq!(a.view.ai_usage.status, crate::ai_usage::AiFeedStatus::Off);

        a.run_command(crate::commands::Target::ToggleUsageHud);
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

        a.run_command(crate::commands::Target::ToggleUsageHud);
        assert!(!a.view.config.top_bar.ai_usage);
        assert!(a.ai_poller.is_none());
        assert_eq!(a.view.ai_usage.status, crate::ai_usage::AiFeedStatus::Off);
        assert!(!Config::load(Some(&a.path)).unwrap().top_bar.ai_usage);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn removing_a_slot_keeps_focus_and_state_on_surviving_ids() {
        let mut a = app();
        a.view.config.dashboards[0].widgets.truncate(3);
        let removed = a.view.widgets()[0].id.clone();
        let keep = a.view.widgets()[2].id.clone();
        a.view.selected = 2;
        a.view.secondary = 1;
        a.view.nav.hero = Some(2);
        a.view.nav.zone = DeskZone::Pane(2);
        a.view.matrix_salts.insert(removed.clone(), 7);
        a.view.matrix_salts.insert(keep.clone(), 9);
        let mut candidate = a.view.config.clone();
        candidate.dashboards[0].widgets.remove(0);
        a.commit_settings(candidate, a.credentials.clone()).unwrap();
        assert_eq!(a.view.selected, 1);
        assert_eq!(a.view.widget().id, keep);
        assert_eq!(a.view.secondary, 0);
        assert_eq!(a.view.nav.hero, Some(1));
        assert_eq!(a.view.nav.zone, DeskZone::Pane(1));
        assert_eq!(a.view.matrix_salts[&keep], 9);
        assert!(!a.view.matrix_salts.contains_key(&removed));
        assert_eq!(
            Config::load(Some(&a.path)).unwrap().dashboards[0]
                .widgets
                .len(),
            2
        );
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

    #[test]
    fn two_stage_focus_blocks_widget_keys_in_mainframe_and_tracks_esc_depth() {
        let mut a = app();
        a.resize(160, 50);
        a.view.config.dashboards[0].layout = crate::layout::DeskLayout::CommandGrid;
        a.view.selected = 0;
        let id0 = a.view.widget().id.clone();

        // Mainframe mode: WASD and arrows traverse grid cells and NEVER mutate widget internals.
        press(&mut a, KeyCode::Char('d'));
        assert_eq!(a.view.selected, 1);
        assert!(!a.view.tracking.contains_key(&id0));
        press(&mut a, KeyCode::Down);
        assert_eq!(a.view.selected, 4);
        assert_eq!(a.view.widget().kind, Kind::Scope);
        let scope_id = a.view.widget().id.clone();
        press(&mut a, KeyCode::Char('a'));
        assert_eq!(a.view.selected, 3);
        assert!(!a.view.scope_modes.contains_key(&scope_id));

        // Engage interactive widget (Scope at 4): Widget -> Fullscreen -> Widget -> Mainframe.
        press(&mut a, KeyCode::Right);
        assert_eq!(a.view.selected, 4);
        press(&mut a, KeyCode::Char('e'));
        assert_eq!(a.view.nav.focus, crate::keymap::FocusMode::Widget);
        assert!(matches!(a.view.screen, Screen::Dashboard));
        press(&mut a, KeyCode::Char('d'));
        assert_eq!(a.view.selected, 4);
        assert_eq!(
            a.view.scope_modes[&scope_id],
            crate::scope::ScopeMode::Spectrum
        );
        press(&mut a, KeyCode::Char('e'));
        assert!(matches!(a.view.screen, Screen::Fullscreen));
        press(&mut a, KeyCode::Esc);
        assert!(matches!(a.view.screen, Screen::Dashboard));
        assert_eq!(a.view.nav.focus, crate::keymap::FocusMode::Widget);
        press(&mut a, KeyCode::Esc);
        assert_eq!(a.view.nav.focus, crate::keymap::FocusMode::Mainframe);

        // Passive widget (PulseLog): Engage jumps directly to Fullscreen, Esc back to Mainframe.
        a.view.config.dashboards[0].widgets[0].kind = Kind::PulseLog;
        a.view.selected = 0;
        press(&mut a, KeyCode::Enter);
        assert!(matches!(a.view.screen, Screen::Fullscreen));
        press(&mut a, KeyCode::Esc);
        assert!(matches!(a.view.screen, Screen::Dashboard));
        assert_eq!(a.view.nav.focus, crate::keymap::FocusMode::Mainframe);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn control_desk_rail_navigation_and_local_pin_swap() {
        let mut a = app();
        a.resize(160, 50);
        a.view.config.dashboards[0].layout = crate::layout::DeskLayout::ControlDesk;
        let initial_hero = a.view.current_plan().panes[0].unwrap().index;
        a.view.nav.hero = Some(initial_hero);
        a.view.selected = initial_hero;
        let initial_pins = crate::layout::sync_desk_pins(
            a.view.nav.pins,
            &a.view.enabled_widget_indices(),
            initial_hero,
        );
        a.view.nav.pins = initial_pins;

        // Left from Hero enters the Channels Rail without disturbing Hero/pins.
        press(&mut a, KeyCode::Left);
        assert_eq!(a.view.nav.zone, crate::layout::DeskZone::Rail);
        assert_eq!(a.view.nav.hero, Some(initial_hero));
        assert_eq!(a.view.nav.pins, initial_pins);

        // Moving Up in Rail onto pinned channel 4 swaps only that single pin slot locally.
        press(&mut a, KeyCode::Char('w'));
        assert_eq!(a.view.nav.hero, Some(4));
        let unchanged = a
            .view
            .nav
            .pins
            .iter()
            .zip(initial_pins.iter())
            .filter(|(a, b)| a == b)
            .count();
        assert_eq!(
            unchanged, 4,
            "local pin swap must leave the other 4 pins untouched"
        );

        // Moving onto unpinned channel 2 changes Hero without touching any of the 5 pins.
        let pins_before_unpinned = a.view.nav.pins;
        a.set_desk_hero(2);
        assert_eq!(a.view.nav.hero, Some(2));
        assert_eq!(a.view.nav.pins, pins_before_unpinned);
        press(&mut a, KeyCode::Enter);
        assert!(matches!(a.view.nav.zone, crate::layout::DeskZone::Pane(_)));
        assert_eq!(a.view.nav.focus, crate::keymap::FocusMode::Widget);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn shift_arrows_reorder_slots_in_mainframe_while_caps_lock_wasd_only_moves() {
        let mut a = app();
        a.resize(160, 50);
        a.view.config.dashboards[0].layout = crate::layout::DeskLayout::CommandGrid;
        a.view.selected = 0;
        let id0 = a.view.config.dashboards[0].widgets[0].id.clone();
        let id1 = a.view.config.dashboards[0].widgets[1].id.clone();

        assert!(!a.key(KeyEvent::new(KeyCode::Right, event::KeyModifiers::SHIFT)));
        assert_eq!(a.view.selected, 1);
        assert_eq!(a.view.config.dashboards[0].widgets[1].id, id0);
        assert_eq!(a.view.config.dashboards[0].widgets[0].id, id1);
        let saved = Config::load(Some(&a.path)).unwrap();
        assert_eq!(saved.dashboards[0].widgets[1].id, id0);

        // Caps Lock 'A' moves left without swapping slots back.
        assert!(!a.key(KeyEvent::new(
            KeyCode::Char('A'),
            event::KeyModifiers::SHIFT
        )));
        assert_eq!(a.view.selected, 0);
        assert_eq!(a.view.config.dashboards[0].widgets[1].id, id0);
        assert_eq!(a.view.config.dashboards[0].widgets[0].id, id1);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn double_tap_q_quit_arms_disarms_and_ctrl_q_quits_instantly() {
        let mut a = app();
        // First Q arms quit and updates footer banner without exiting.
        assert!(!a.control(KeyCode::Char('q')));
        assert!(a.view.nav.quit_armed);
        assert!(footer_line(&a.view).contains("Press Q again to quit"));

        // Any other key disarms quit so the next Q only re-arms.
        assert!(!a.control(KeyCode::Esc));
        assert!(!a.view.nav.quit_armed);
        assert!(!a.control(KeyCode::Char('q')));
        assert!(a.view.nav.quit_armed);
        // Second Q within 1.5s exits.
        assert!(a.control(KeyCode::Char('q')));

        // Ctrl+Q and Ctrl+C quit immediately even while inside Active Widget / Fullscreen.
        let mut b = app();
        b.control(KeyCode::Enter);
        assert!(b.key(KeyEvent::new(
            KeyCode::Char('q'),
            event::KeyModifiers::CONTROL
        )));
        let mut c = app();
        c.control(KeyCode::Enter);
        c.control(KeyCode::Enter);
        assert!(c.key(KeyEvent::new(
            KeyCode::Char('c'),
            event::KeyModifiers::CONTROL
        )));
        let _ = std::fs::remove_file(a.path);
        let _ = std::fs::remove_file(b.path);
        let _ = std::fs::remove_file(c.path);
    }

    #[test]
    fn replacing_widget_clears_stale_per_widget_state() {
        let mut a = app();
        a.view.selected = 4; // Scope
        let id = a.view.widget().id.clone();
        press(&mut a, KeyCode::Enter);
        press(&mut a, KeyCode::Right);
        assert_eq!(a.view.scope_modes[&id], crate::scope::ScopeMode::Spectrum);
        a.replace(Kind::Matrix);
        assert!(!a.view.scope_modes.contains_key(&id));
        assert_eq!(a.view.widget().kind, Kind::Matrix);
        let _ = std::fs::remove_file(a.path);
    }

    #[test]
    fn solar_and_auroral_oval_controls_work_and_clear_on_replace() {
        use crate::aurora_view::{AuroraFrame, AuroraView, SolarPage};
        let mut a = app();
        a.view.config.dashboards[0].widgets[5].kind = Kind::Solar;
        let id = a.view.widget().id.clone();
        press(&mut a, KeyCode::Enter);
        assert_eq!(a.view.nav.focus, FocusMode::Widget);

        press(&mut a, KeyCode::Char('v'));
        assert_eq!(a.view.aurora_ctrls[&id].solar_page, SolarPage::TwinPoles);
        assert_eq!(a.view.aurora_ctrls[&id].view, AuroraView::DualPoles);
        press(&mut a, KeyCode::Char('v'));
        assert_eq!(a.view.aurora_ctrls[&id].solar_page, SolarPage::NorthDetail);
        assert_eq!(a.view.aurora_ctrls[&id].view, AuroraView::NorthDetail);

        press(&mut a, KeyCode::Char('s'));
        assert_eq!(a.view.aurora_ctrls[&id].view, AuroraView::SouthDetail);
        assert_eq!(a.view.aurora_ctrls[&id].solar_page, SolarPage::SouthDetail);
        press(&mut a, KeyCode::Char('w'));
        assert_eq!(a.view.aurora_ctrls[&id].view, AuroraView::NorthDetail);

        press(&mut a, KeyCode::Char('d'));
        assert_eq!(a.view.aurora_ctrls[&id].meridian_deg, 5);
        press(&mut a, KeyCode::Char('a'));
        press(&mut a, KeyCode::Char('a'));
        assert_eq!(a.view.aurora_ctrls[&id].meridian_deg, 355);

        press(&mut a, KeyCode::Char('t'));
        assert_eq!(a.view.aurora_ctrls[&id].frame, AuroraFrame::SunFixed);
        press(&mut a, KeyCode::Char('+'));
        assert_eq!(a.view.aurora_ctrls[&id].threshold, 25);
        press(&mut a, KeyCode::Char('-'));
        assert_eq!(a.view.aurora_ctrls[&id].threshold, 50);

        press(&mut a, KeyCode::Char('f'));
        assert!(a.view.aurora_ctrls[&id].show_observer);
        assert_eq!(a.view.aurora_ctrls[&id].solar_page, SolarPage::NorthDetail);
        assert_eq!(a.view.aurora_ctrls[&id].meridian_deg, 238);

        press(&mut a, KeyCode::Char('v'));
        assert_eq!(a.view.aurora_ctrls[&id].solar_page, SolarPage::SouthDetail);
        press(&mut a, KeyCode::Char('v'));
        assert_eq!(a.view.aurora_ctrls[&id].solar_page, SolarPage::HfRadio);
        press(&mut a, KeyCode::Char('v'));
        assert_eq!(a.view.aurora_ctrls[&id].solar_page, SolarPage::Observatory);

        a.open_picker();
        a.replace(Kind::AuroralOval);
        assert!(!a.view.aurora_ctrls.contains_key(&id));
        assert_eq!(a.view.nav.focus, FocusMode::Widget);
        press(&mut a, KeyCode::Char('v'));
        assert_eq!(a.view.aurora_ctrls[&id].view, AuroraView::NorthDetail);
        press(&mut a, KeyCode::Char('v'));
        assert_eq!(a.view.aurora_ctrls[&id].view, AuroraView::SouthDetail);
        press(&mut a, KeyCode::Char('v'));
        assert_eq!(a.view.aurora_ctrls[&id].view, AuroraView::DualPoles);
        let _ = std::fs::remove_file(a.path);
    }
}
