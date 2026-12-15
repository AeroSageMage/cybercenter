use crate::{
    config::{Config, Options},
    dsp::DspScratch,
    fx::FxEngine,
    input::{MouseAction, MouseState},
    layout::HitMap,
    metrics::{Metrics, moon},
    model::{Mode, Snapshot, now},
    providers::FeedManager,
    ui::{Screen, ViewState, draw_with_fx, panel_count},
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
    dirty: bool,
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
            selected: 4,
            secondary: 5,
            paused: !config.animation,
            ascii: options.ascii || config.ascii,
            reduced_color: config.reduced_color || std::env::var_os("NO_COLOR").is_some(),
            mode: options.mode,
            config: config.clone(),
            dashboard: 0,
            capacity: 13,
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
            opsec_ctrls: Default::default(),
            global_threat_ctrls: Default::default(),
            seismic_ctrls: Default::default(),
            radar_ctrls: Default::default(),
            orbit_cameras: Default::default(),
            tracking: Default::default(),
            audio: Default::default(),
            signals,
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
            dirty: true,
        };
        if options.opsec {
            app.open_opsec();
        }
        app.configure_feeds();
        app
    }
    fn configure_feeds(&mut self) {
        let resolved = crate::credentials::Credentials::resolve_with(&self.credentials, |name| {
            std::env::var(name).ok()
        });
        self.feeds.configure(self.view.widgets(), &resolved);
        self.snapshots
            .retain(|key, _| key == "system" || key == "moon");
        for snapshot in self.feeds.poll() {
            self.snapshots.insert(snapshot.id.clone(), snapshot);
        }
    }
    pub fn update(&mut self, delta: Duration) {
        let mut changed = !self.view.paused || self.fx.is_active();
        for snapshot in self.feeds.poll() {
            self.snapshots.insert(snapshot.id.clone(), snapshot);
            changed = true;
        }
        self.sync_settings_errors();
        let listen = self.view.mode != Mode::Demo && self.view.audio_visible();
        self.audio.update(listen, &mut self.view.audio);
        self.last_dt_ms = u32::try_from(delta.as_millis())
            .unwrap_or(u32::MAX)
            .clamp(1, 45);
        let clock_changed = self.advance_clocks(delta);
        if self.should_step_signals(listen, changed || clock_changed) {
            self.step_signals(self.last_dt_ms);
        }
        for cam in self.view.orbit_cameras.values_mut() {
            cam.step_damping();
        }
        if clock_changed || listen || changed {
            self.dirty = true;
        }
    }

    fn should_step_signals(&self, listen: bool, data_updated: bool) -> bool {
        !self.view.paused || listen || (self.view.mode != Mode::Demo && data_updated)
    }

    fn sync_settings_errors(&mut self) {
        let Screen::Settings(settings) = &mut self.view.screen else {
            return;
        };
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
        if self.view.config.rotation.enabled && matches!(self.view.screen, Screen::Dashboard) {
            self.rotation_elapsed += delta;
            if self.rotation_elapsed >= Duration::from_secs(self.view.config.rotation.seconds) {
                self.select_dashboard(
                    (self.view.dashboard + 1) % self.view.config.dashboards.len(),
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
        if let Some((_, critical)) = self.view.signals.last_alert_kind {
            self.fx.trigger_pulse(self.screen_area, critical);
        }
    }
    fn demo_signal_snapshots(&self) -> BTreeMap<String, Snapshot> {
        let mut snaps = BTreeMap::new();
        let mut solar = Snapshot::default();
        crate::demo::solar(&mut solar, self.view.seed, self.view.tick);
        snaps.insert("solar".into(), solar);
        snaps.insert(
            "system".into(),
            crate::metrics::demo::snapshot(self.view.seed, self.view.tick / 30),
        );
        snaps
    }
    fn select_dashboard(&mut self, index: usize) {
        if index >= self.view.config.dashboards.len() {
            return;
        }
        let changed = self.view.dashboard != index;
        self.view.dashboard = index;
        self.rotation_elapsed = Duration::ZERO;
        self.view.screen = Screen::Dashboard;
        if changed {
            self.configure_feeds();
            self.trigger_switch_fx();
        }
    }
    fn trigger_switch_fx(&mut self) {
        let seed = (self.view.seed ^ self.view.tick) as u32;
        self.fx
            .trigger_switch(self.screen_area, self.view.palette(), seed);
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
        let lunar = moon(timestamp);
        self.snapshots.insert("moon".into(), lunar);
        // Demo scenes remain deterministic, including the host-telemetry panel.
        if self.view.mode != Mode::Demo {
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
        matches!(
            self.view.screen,
            Screen::Dashboard | Screen::Fullscreen | Screen::Opsec
        )
    }
    fn fire_action(&mut self, key: KeyCode) {
        self.view.track(&self.snapshots, key);
        if self.view.opsec_active() {
            self.fx.trigger_pulse(self.screen_area, false);
        }
    }
    fn can_fire_action(&self) -> bool {
        self.screen_tracks()
            && (self.view.opsec_active()
                || self.view.widget().kind == crate::scenes::Kind::GlobalThreats)
    }
    fn system_scroll(&self) -> bool {
        matches!(self.view.screen, Screen::Fullscreen)
            && self.view.widget().kind == crate::scenes::Kind::System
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
            KeyCode::Char('f' | 'F') if self.can_fire_action() => {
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
        let start = self.view.page_start();
        let count = self.view.capacity.min(panel_count(&self.view) - start);
        self.view.selected = start
            + (self.view.selected as isize - start as isize + direction).rem_euclid(count as isize)
                as usize;
    }
    fn page(&mut self, direction: isize) {
        let count = panel_count(&self.view);
        self.view.selected = (self.view.selected as isize + direction * self.view.capacity as isize)
            .rem_euclid(count as isize) as usize;
    }
    fn character(&mut self, c: char) {
        if c.is_ascii_digit() {
            self.view.selected = if c == '0' {
                9
            } else {
                (c as u8 - b'1') as usize
            };
            self.view.screen = Screen::Fullscreen;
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
            'a' => self.open_overlay(Screen::Inspector),
            'z' | '?' => self.open_overlay(Screen::Help),
            '~' | '`' => self.open_commands(),
            'd' => self.cycle_mesh(),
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
            'h' | 'j' | 'k' if self.view.widget().kind == crate::scenes::Kind::Wireframe => {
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
    fn open_opsec(&mut self) {
        if let Some(pos) = self
            .view
            .widgets()
            .iter()
            .position(|w| w.kind == crate::scenes::Kind::Opsec)
        {
            if matches!(self.view.screen, Screen::Fullscreen) && self.view.selected == pos {
                self.view.screen = Screen::Dashboard;
            } else {
                self.view.selected = pos;
                self.view.screen = Screen::Fullscreen;
            }
        } else {
            self.view.screen = if matches!(self.view.screen, Screen::Opsec) {
                Screen::Dashboard
            } else {
                Screen::Opsec
            };
        }
        self.fx.trigger_focus(self.screen_area, self.view.palette());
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
        if !matches!(
            self.view.screen,
            Screen::Dashboard | Screen::Fullscreen | Screen::Opsec
        ) {
            return;
        }
        let now_ms = self.started.elapsed().as_millis() as u64;
        let action = self.mouse.handle(event, &self.hits, now_ms);
        self.apply_mouse_action(action);
    }
    fn apply_mouse_action(&mut self, action: MouseAction) {
        match action {
            MouseAction::FocusPane(index) => self.focus_pane(index),
            MouseAction::ToggleFullscreen(index) => {
                self.focus_pane(index);
                self.control(KeyCode::Enter);
            }
            MouseAction::CycleLayout => self.cycle_layout(),
            MouseAction::CycleTheme => self.cycle_theme(),
            MouseAction::OpenOpsec => self.open_opsec(),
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
                self.view.seismic_ctrls.entry(id).or_default().view =
                    crate::seismology::SeismicView::from_index(tab);
            }
            MouseAction::SelectRadarTab(tab) => {
                let id = self.view.widget().id.clone();
                self.view.radar_ctrls.entry(id).or_default().view =
                    crate::radar_view::RadarView::from_index(tab);
            }
            MouseAction::OpenFlightSearch => {}
            MouseAction::SelectOpsecTab(tab) => {
                let id = self.view.opsec_key();
                self.view.opsec_ctrls.entry(id).or_default().mode =
                    crate::opsec::OpsecMode::from_index(tab);
            }
            MouseAction::TriggerOpsecStrike => {
                let id = self.view.opsec_key();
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
        let count = panel_count(&self.view);
        if index < count && index != self.view.selected {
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
        if self.view.widget().kind == crate::scenes::Kind::Wireframe {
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
            crate::commands::Target::OpenOpsec => self.open_opsec(),
            crate::commands::Target::ToggleAscii => {
                self.view.ascii = !self.view.ascii;
                self.view.config.ascii = self.view.ascii;
            }
        }
    }
    fn cycle_mesh(&mut self) {
        if matches!(self.view.screen, Screen::Opsec) {
            let id = self.view.opsec_key();
            self.view.opsec_ctrls.entry(id).or_default().step_mode(true);
            return;
        }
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
        let settings = crate::settings::Settings::new(
            &self.view.config,
            &self.credentials,
            self.view.dashboard,
            widget.then_some(self.view.selected),
        );
        self.open_overlay(Screen::Settings(Box::new(settings)));
    }
    fn settings_key(&mut self, key: KeyEvent) {
        let Screen::Settings(settings) = &mut self.view.screen else {
            return;
        };
        match settings.key(key) {
            crate::settings::SettingsAction::None => {}
            crate::settings::SettingsAction::Close => self.return_screen(),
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
        self.configure_feeds();
        Ok(())
    }
}

// A PTY can disappear between a frame and the cursor restoration in Terminal::drop.
// Buffers an entire frame in 64 KiB and brackets writes with DEC Mode 2026 sync updates.
struct TerminalOutput {
    buf: io::BufWriter<io::Stdout>,
    sync: bool,
    in_frame: bool,
    done: Arc<AtomicBool>,
}
impl TerminalOutput {
    fn new(done: Arc<AtomicBool>) -> Self {
        Self {
            buf: io::BufWriter::with_capacity(65_536, io::stdout()),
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
        a.control(KeyCode::Char('0'));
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
        a.control(KeyCode::Char('0'));
        a.control(KeyCode::Char('a'));
        assert!(!a.view.task_table_visible());
    }

    #[test]
    fn global_threats_hotkeys_and_tabs_work() {
        use crate::global_threats::GlobalThreatView;
        let mut a = app();
        a.control(KeyCode::Char('9'));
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
    fn command_palette_runs_palette_only_ascii_and_opsec_targets() {
        let mut a = app();
        let key = |code| KeyEvent::new(code, event::KeyModifiers::NONE);
        a.control(KeyCode::Char('~'));
        a.paste("toggle ascii");
        a.key(key(KeyCode::Enter));
        assert!(a.view.ascii);
        a.control(KeyCode::Char('~'));
        a.paste("open opsec mainframe");
        a.key(key(KeyCode::Enter));
        assert!(a.view.opsec_active());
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
        assert_eq!(restored.dashboards[0].widgets[4].id, id);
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
            assert_eq!(saved.dashboards[0].widgets[4].mesh, expected);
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
        a.control(KeyCode::Char('4'));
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
        a.control(KeyCode::Char('6'));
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
        a.view.config.dashboards[0].widgets[4].kind = crate::scenes::Kind::Stocks;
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
        a.view.config.dashboards[0].widgets[4].kind = crate::scenes::Kind::Plasma;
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
        a.view.config.dashboards[0].widgets[4].kind = Kind::Starfield;
        let id = a.view.widget().id.clone();
        a.control(KeyCode::Right);
        assert_eq!(a.view.starfield_modes[&id], StarfieldMode::SpiralGalaxy);
        a.control(KeyCode::Char('d'));
        assert_eq!(a.view.starfield_modes[&id], StarfieldMode::MeteorShower);
        a.control(KeyCode::Char('t'));
        assert_eq!(a.view.starfield_salts[&id], 1);
        a.apply_mouse_action(MouseAction::SelectStarfieldTab(5));
        assert_eq!(a.view.starfield_modes[&id], StarfieldMode::WarpTunnel);

        a.view.config.dashboards[0].widgets[4].kind = Kind::Matrix;
        a.control(KeyCode::Char('d'));
        assert_eq!(a.view.matrix_modes[&id], MatrixMode::Binary);
        a.control(KeyCode::Right);
        assert_eq!(a.view.matrix_modes[&id], MatrixMode::Glitch);
        a.apply_mouse_action(MouseAction::SelectMatrixTab(4));
        assert_eq!(a.view.matrix_modes[&id], MatrixMode::BioCode);

        a.view.config.dashboards[0].widgets[4].kind = Kind::Flights;
        a.control(KeyCode::Char('d'));
        assert_eq!(a.view.air_projections[&id], AirProjection::Equirectangular);
        a.apply_mouse_action(MouseAction::SelectAirProjTab(3));
        assert_eq!(a.view.air_projections[&id], AirProjection::Azimuthal);

        a.view.config.dashboards[0].widgets[4].kind = Kind::Opsec;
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
}
