//! Fullscreen keyboard settings. Changes are staged until the caller persists `candidate`.
use crate::{
    config::{City, Config, Dashboard},
    credentials::SavedCredentials,
    scenes::Kind,
    theme::{self, AMBER, BAR, BASE, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::Rect,
    text::Line,
    widgets::{List, ListItem, ListState, Paragraph},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    None,
    Save,
    SaveAndClose,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Home,
    Dashboards,
    Display,
    Rotation,
    Finnhub,
    OpenSky,
    Widget(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    DashboardName,
    Add,
    Duplicate,
    MoveUp,
    MoveDown,
    Delete,
    Fps,
    Ascii,
    ReducedColors,
    GlobalAnimation,
    Theme,
    DeskLayout,
    CrtScanlines,
    FxTransitions,
    AudioReactive,
    PulseTicker,
    RotationEnabled,
    RotationSeconds,
    Title,
    Accent,
    Mesh,
    Animation,
    Speed,
    Symbols,
    Cities,
    Satellites,
    RefreshStocks,
    RefreshWeather,
    RefreshSatellites,
    RefreshFlights,
    RefreshThreats,
    RefreshSolar,
    ProbeName,
    ProbeUrl,
    ProbeJsonPath,
    ProbeUnit,
    ProbeRefresh,
    ProbeWarnAbove,
    ProbeCritAbove,
    FinnhubToken,
    OpenSkyId,
    OpenSkySecret,
    UseFinnhubEnv,
    UseOpenSkyEnv,
    ProviderLink,
    Info,
}

#[derive(Clone)]
struct Row {
    field: Field,
    label: String,
    value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prompt {
    Exit,
    Delete,
}

pub struct Settings {
    config: Config,
    credentials: SavedCredentials,
    pub origin_dashboard: usize,
    pub origin_widget: Option<usize>,
    dashboard: usize,
    section: usize,
    field: usize,
    editing: Option<(Field, String)>,
    edit_cursor: usize,
    select_all: bool,
    prompt: Option<Prompt>,
    prompt_choice: usize,
    dirty: bool,
    pub error: String,
    pub connection_errors: Vec<String>,
}

impl Settings {
    pub fn new(
        config: &Config,
        credentials: &SavedCredentials,
        dashboard: usize,
        widget: Option<usize>,
    ) -> Self {
        let mut config = config.clone();
        config.ensure_dashboards();
        let dashboard = dashboard.min(config.dashboards.len().saturating_sub(1));
        let last = config.dashboards[dashboard].widgets.len().saturating_sub(1);
        Self {
            config,
            credentials: credentials.clone(),
            origin_dashboard: dashboard,
            origin_widget: widget,
            dashboard,
            section: widget.map_or(0, |w| 6 + w.min(last)),
            field: 0,
            editing: None,
            edit_cursor: 0,
            select_all: false,
            prompt: None,
            prompt_choice: 0,
            dirty: false,
            error: String::new(),
            connection_errors: Vec::new(),
        }
    }
    pub fn candidate(&self) -> Result<(Config, SavedCredentials), String> {
        let mut config = self.config.clone();
        config.ensure_dashboards();
        config.validate()?;
        if self.credentials.opensky_client_id.is_some()
            != self.credentials.opensky_client_secret.is_some()
        {
            return Err("OpenSky requires both Client ID and Client secret".into());
        }
        Ok((config, self.credentials.clone()))
    }
    pub fn saved(&mut self) {
        self.dirty = false;
        self.error.clear();
    }
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }
    pub fn selected_dashboard(&self) -> usize {
        self.dashboard
    }
    pub fn key(&mut self, key: KeyEvent) -> SettingsAction {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('s' | 'S'))
        {
            return self.save_action();
        }
        if self.prompt.is_some() {
            return self.prompt_key(key.code);
        }
        if self.editing.is_some() {
            return self.edit_key(key);
        }
        self.navigation_key(key.code)
    }
    pub fn paste(&mut self, text: &str) {
        self.insert_text(&text.chars().filter(|c| !c.is_control()).collect::<String>());
    }
    fn save_action(&mut self) -> SettingsAction {
        if self.editing.is_some() && !self.commit_edit() {
            return SettingsAction::None;
        }
        match self.candidate() {
            Ok(_) => {
                self.prompt = None;
                SettingsAction::Save
            }
            Err(e) => {
                self.error = e;
                SettingsAction::None
            }
        }
    }
    fn prompt_key(&mut self, code: KeyCode) -> SettingsAction {
        match code {
            KeyCode::Left | KeyCode::Up | KeyCode::BackTab => {
                self.prompt_choice =
                    (self.prompt_choice + self.prompt_count() - 1) % self.prompt_count()
            }
            KeyCode::Right | KeyCode::Down | KeyCode::Tab => {
                self.prompt_choice = (self.prompt_choice + 1) % self.prompt_count()
            }
            KeyCode::Esc => self.prompt = None,
            KeyCode::Enter => return self.choose_prompt(),
            _ => {}
        }
        SettingsAction::None
    }
    fn prompt_count(&self) -> usize {
        if self.prompt == Some(Prompt::Delete) {
            2
        } else {
            3
        }
    }
    fn choose_prompt(&mut self) -> SettingsAction {
        match (self.prompt.take(), self.prompt_choice) {
            (Some(Prompt::Exit), 0) => match self.save_action() {
                SettingsAction::Save => SettingsAction::SaveAndClose,
                action => action,
            },
            (Some(Prompt::Exit), 1) => SettingsAction::Close,
            (Some(Prompt::Delete), 0) => {
                self.delete_dashboard();
                SettingsAction::None
            }
            _ => SettingsAction::None,
        }
    }
    fn edit_key(&mut self, key: KeyEvent) -> SettingsAction {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('a' | 'A'))
        {
            self.select_all = true;
            return SettingsAction::None;
        }
        match key.code {
            KeyCode::Enter => {
                self.commit_edit();
            }
            KeyCode::Tab | KeyCode::BackTab => {
                if self.commit_edit() {
                    return self.navigation_key(key.code);
                }
            }
            KeyCode::Esc => {
                self.prompt = Some(Prompt::Exit);
                self.prompt_choice = 2;
            }
            KeyCode::Left => {
                self.edit_cursor = self.edit_cursor.saturating_sub(1);
                self.select_all = false;
            }
            KeyCode::Right => {
                self.edit_cursor = (self.edit_cursor + 1).min(self.edit_len());
                self.select_all = false;
            }
            KeyCode::Home => {
                self.edit_cursor = 0;
                self.select_all = false;
            }
            KeyCode::End => {
                self.edit_cursor = self.edit_len();
                self.select_all = false;
            }
            KeyCode::Backspace => self.remove_char(true),
            KeyCode::Delete => self.remove_char(false),
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.insert_text(&c.to_string())
            }
            _ => {}
        }
        SettingsAction::None
    }
    fn edit_len(&self) -> usize {
        self.editing
            .as_ref()
            .map_or(0, |(_, value)| value.chars().count())
    }
    fn insert_text(&mut self, inserted: &str) {
        if let Some((_, value)) = &mut self.editing {
            if self.select_all {
                value.clear();
                self.edit_cursor = 0;
                self.select_all = false;
            }
            let byte = byte_index(value, self.edit_cursor);
            value.insert_str(byte, inserted);
            self.edit_cursor += inserted.chars().count();
        }
    }
    fn remove_char(&mut self, backspace: bool) {
        if let Some((_, value)) = &mut self.editing {
            if self.select_all {
                value.clear();
                self.edit_cursor = 0;
                self.select_all = false;
                return;
            }
            let start = self.edit_cursor.saturating_sub(usize::from(backspace));
            let end = start + 1;
            if start < value.chars().count() && (!backspace || self.edit_cursor > 0) {
                value.replace_range(byte_index(value, start)..byte_index(value, end), "");
                self.edit_cursor = start;
            }
        }
    }
    fn navigation_key(&mut self, code: KeyCode) -> SettingsAction {
        match code {
            KeyCode::Esc => {
                if self.dirty {
                    self.prompt = Some(Prompt::Exit);
                    self.prompt_choice = 2;
                } else {
                    return SettingsAction::Close;
                }
            }
            KeyCode::Left => {
                self.section = self.section.saturating_sub(1);
                self.field = 0;
            }
            KeyCode::Right => {
                let max_section = 5 + self.config.dashboards[self.dashboard].widgets.len();
                self.section = (self.section + 1).min(max_section);
                self.field = 0;
            }
            KeyCode::Up | KeyCode::BackTab => {
                self.field = self.field.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Tab => {
                self.field = (self.field + 1).min(self.rows().len().saturating_sub(1));
            }
            KeyCode::Char('[') => self.dashboard = self.dashboard.saturating_sub(1),
            KeyCode::Char(']') => {
                self.dashboard =
                    (self.dashboard + 1).min(self.config.dashboards.len().saturating_sub(1))
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.activate(),
            _ => {}
        }
        SettingsAction::None
    }
    fn section(&self) -> Section {
        match self.section {
            0 => Section::Home,
            1 => Section::Dashboards,
            2 => Section::Display,
            3 => Section::Rotation,
            4 => Section::Finnhub,
            5 => Section::OpenSky,
            n => Section::Widget(n - 6),
        }
    }
    fn activate(&mut self) {
        let Some(row) = self.rows().get(self.field).cloned() else {
            return;
        };
        use Field::*;
        self.error.clear();
        if self.activate_observatory(row.field) {
            self.dirty = true;
            return;
        }
        match row.field {
            Add => self.add_dashboard(),
            Duplicate => self.duplicate_dashboard(),
            MoveUp => self.move_dashboard(-1),
            MoveDown => self.move_dashboard(1),
            Delete => {
                self.prompt = Some(Prompt::Delete);
                self.prompt_choice = 1;
                return;
            }
            Ascii => self.config.ascii = !self.config.ascii,
            ReducedColors => self.config.reduced_color = !self.config.reduced_color,
            GlobalAnimation => self.config.animation = !self.config.animation,
            RotationEnabled => self.config.rotation.enabled = !self.config.rotation.enabled,
            Animation => self.widget_mut().animation = !self.widget().animation,
            Accent => self.cycle_accent(),
            Mesh => self.widget_mut().mesh = self.widget().mesh.next(),
            ProviderLink => {
                self.section = if self.widget().kind == Kind::Stocks {
                    4
                } else {
                    5
                };
                self.field = 0;
                return;
            }
            Info => return,
            UseFinnhubEnv => self.credentials.finnhub_token = None,
            UseOpenSkyEnv => {
                self.credentials.opensky_client_id = None;
                self.credentials.opensky_client_secret = None;
            }
            _ => {
                let value = self.edit_value(row.field, row.value);
                self.edit_cursor = value.chars().count();
                self.select_all = false;
                self.editing = Some((row.field, value));
                return;
            }
        }
        if self.error.is_empty() {
            self.dirty = true;
        }
    }
    fn widget(&self) -> &crate::config::Widget {
        let widgets = &self.config.dashboards[self.dashboard].widgets;
        &widgets[self
            .section
            .saturating_sub(6)
            .min(widgets.len().saturating_sub(1))]
    }
    fn activate_observatory(&mut self, field: Field) -> bool {
        match field {
            Field::Theme => self.config.theme = self.config.theme.next(),
            Field::DeskLayout => {
                let d = &mut self.config.dashboards[self.dashboard];
                d.layout = d.layout.next();
            }
            Field::CrtScanlines => self.config.crt_scanlines = !self.config.crt_scanlines,
            Field::FxTransitions => self.config.fx_transitions = !self.config.fx_transitions,
            Field::AudioReactive => self.config.audio_reactive = !self.config.audio_reactive,
            Field::PulseTicker => self.config.ticker = !self.config.ticker,
            _ => return false,
        }
        true
    }
    fn edit_value(&self, field: Field, value: String) -> String {
        match field {
            Field::FinnhubToken => self.credentials.finnhub_token.clone().unwrap_or_default(),
            Field::OpenSkyId => self
                .credentials
                .opensky_client_id
                .clone()
                .unwrap_or_default(),
            Field::OpenSkySecret => self
                .credentials
                .opensky_client_secret
                .clone()
                .unwrap_or_default(),
            _ => value,
        }
    }
    fn widget_mut(&mut self) -> &mut crate::config::Widget {
        let widgets = &mut self.config.dashboards[self.dashboard].widgets;
        let idx = self
            .section
            .saturating_sub(6)
            .min(widgets.len().saturating_sub(1));
        &mut widgets[idx]
    }
    fn cycle_accent(&mut self) {
        const COLORS: &[&str] = &["cyan", "green", "yellow", "blue", "magenta", "red", "white"];
        let next = COLORS
            .iter()
            .position(|c| *c == self.widget().accent)
            .map_or(0, |i| (i + 1) % COLORS.len());
        self.widget_mut().accent = COLORS[next].into();
    }
    fn add_dashboard(&mut self) {
        if self.config.dashboards.len() >= 99 {
            self.error = "At most 99 dashboards".into();
            return;
        }
        let mut dashboard = Dashboard::new(&self.config);
        dashboard.name = format!("Dashboard {}", self.config.dashboards.len() + 1);
        self.config.dashboards.push(dashboard);
        self.dashboard = self.config.dashboards.len() - 1;
    }
    fn duplicate_dashboard(&mut self) {
        if self.config.dashboards.len() >= 99 {
            self.error = "At most 99 dashboards".into();
            return;
        }
        self.config.dashboards.insert(
            self.dashboard + 1,
            self.config.dashboards[self.dashboard].duplicate(),
        );
        self.dashboard += 1;
    }
    fn move_dashboard(&mut self, direction: isize) {
        let target = self.dashboard as isize + direction;
        if target >= 0 && (target as usize) < self.config.dashboards.len() {
            self.config.dashboards.swap(self.dashboard, target as usize);
            self.dashboard = target as usize;
        }
    }
    fn delete_dashboard(&mut self) {
        if self.config.dashboards.len() <= 1 {
            self.error = "At least one dashboard is required".into();
            return;
        }
        self.config.dashboards.remove(self.dashboard);
        self.dashboard = self.dashboard.min(self.config.dashboards.len() - 1);
        self.dirty = true;
    }
    fn commit_edit(&mut self) -> bool {
        let Some((field, text)) = self.editing.take() else {
            return true;
        };
        if let Err(error) = self.set_text(field, &text) {
            self.error = error;
            self.editing = Some((field, text));
            return false;
        }
        self.error.clear();
        self.dirty = true;
        true
    }
    fn set_text(&mut self, field: Field, text: &str) -> Result<(), String> {
        let previous_config = self.config.clone();
        let previous_credentials = self.credentials.clone();
        let result = self.apply_text(field, text);
        if result.is_err() {
            self.config = previous_config;
            self.credentials = previous_credentials;
        }
        result
    }
    fn apply_text(&mut self, field: Field, text: &str) -> Result<(), String> {
        use Field::*;
        let value = text.trim();
        match field {
            DashboardName => self.config.dashboards[self.dashboard].name = value.into(),
            Fps => self.config.fps = parse_number(value, 1, 60, "FPS")?,
            RotationSeconds => {
                self.config.rotation.seconds = parse_number(value, 1, 86400, "Rotation seconds")?
            }
            FinnhubToken => self.credentials.finnhub_token = nonempty(value),
            OpenSkyId => self.credentials.opensky_client_id = nonempty(value),
            OpenSkySecret => self.credentials.opensky_client_secret = nonempty(value),
            _ => self.apply_widget_text(field, value)?,
        }
        self.config.validate()?;
        Ok(())
    }
    fn apply_widget_text(&mut self, field: Field, value: &str) -> Result<(), String> {
        use Field::*;
        match field {
            Title => self.widget_mut().title = value.into(),
            Speed => {
                self.widget_mut().speed = value
                    .parse::<f64>()
                    .map_err(|_| "Speed must be a number".to_string())?
            }
            Symbols => self.widget_mut().symbols = split_items(value),
            Cities => self.widget_mut().cities = parse_cities(value)?,
            Satellites => self.widget_mut().satellites = split_items(value),
            _ => self.apply_refresh_text(field, value)?,
        }
        Ok(())
    }
    fn apply_refresh_text(&mut self, field: Field, value: &str) -> Result<(), String> {
        use Field::*;
        match field {
            RefreshStocks => {
                self.widget_mut().refresh.stocks = parse_number(value, 30, 86400, "Stocks refresh")?
            }
            RefreshWeather => {
                self.widget_mut().refresh.weather =
                    parse_number(value, 900, 86400, "Weather refresh")?
            }
            RefreshSatellites => {
                self.widget_mut().refresh.satellites =
                    parse_number(value, 21600, 86400, "Satellite refresh")?
            }
            RefreshFlights => {
                self.widget_mut().refresh.flights =
                    parse_number(value, 120, 86400, "Flights refresh")?
            }
            RefreshThreats => {
                self.widget_mut().refresh.threats =
                    parse_number(value, 900, 86400, "Threats refresh")?
            }
            RefreshSolar => {
                self.widget_mut().refresh.solar = parse_number(value, 300, 86400, "Solar refresh")?
            }
            _ => self.apply_probe_text(field, value)?,
        }
        Ok(())
    }
    fn apply_probe_text(&mut self, field: Field, value: &str) -> Result<(), String> {
        use Field::*;
        let probe = self
            .widget_mut()
            .probe
            .get_or_insert_with(crate::probe::ProbeSpec::default);
        match field {
            ProbeName => probe.name = value.into(),
            ProbeUrl => probe.url = value.into(),
            ProbeJsonPath => probe.json_path = value.into(),
            ProbeUnit => probe.unit = value.into(),
            ProbeRefresh => {
                probe.refresh_secs = parse_number(value, 15, 86400, "Probe refresh")?;
            }
            ProbeWarnAbove => probe.warn_above = parse_opt_f64(value, "Warn above")?,
            ProbeCritAbove => probe.crit_above = parse_opt_f64(value, "Crit above")?,
            _ => {}
        }
        Ok(())
    }
    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut add = |field, label: &str, value: String| {
            rows.push(Row {
                field,
                label: label.into(),
                value,
            })
        };
        match self.section() {
            Section::Home => {
                add(Field::Add, "Add dashboard", String::new());
            }
            Section::Dashboards => self.dashboard_rows(&mut add),
            Section::Display => {
                add(Field::Fps, "FPS", self.config.fps.to_string());
                add(
                    Field::Theme,
                    "Phosphor theme",
                    self.config.theme.name().into(),
                );
                add(
                    Field::DeskLayout,
                    "Desk layout",
                    self.config.dashboards[self.dashboard].layout.name().into(),
                );
                add(
                    Field::CrtScanlines,
                    "CRT scanlines",
                    yes(self.config.crt_scanlines),
                );
                add(
                    Field::FxTransitions,
                    "FX transitions",
                    yes(self.config.fx_transitions),
                );
                add(
                    Field::AudioReactive,
                    "Signal reactivity",
                    yes(self.config.audio_reactive),
                );
                add(
                    Field::PulseTicker,
                    "World-Pulse ticker",
                    yes(self.config.ticker),
                );
                add(Field::Ascii, "ASCII mode", yes(self.config.ascii));
                add(
                    Field::ReducedColors,
                    "Reduced colors",
                    yes(self.config.reduced_color),
                );
                add(
                    Field::GlobalAnimation,
                    "Global animation",
                    yes(self.config.animation),
                );
            }
            Section::Rotation => {
                add(
                    Field::RotationEnabled,
                    "Enabled",
                    yes(self.config.rotation.enabled),
                );
                add(
                    Field::RotationSeconds,
                    "Interval (seconds)",
                    self.config.rotation.seconds.to_string(),
                );
            }
            Section::Finnhub => {
                add(
                    Field::FinnhubToken,
                    "Token",
                    masked(&self.credentials.finnhub_token),
                );
                add(Field::UseFinnhubEnv, "Use environment", String::new());
            }
            Section::OpenSky => {
                add(
                    Field::OpenSkyId,
                    "Client ID",
                    masked(&self.credentials.opensky_client_id),
                );
                add(
                    Field::OpenSkySecret,
                    "Client secret",
                    masked(&self.credentials.opensky_client_secret),
                );
                add(Field::UseOpenSkyEnv, "Use environment", String::new());
            }
            Section::Widget(_) => self.widget_rows(&mut add),
        }
        rows
    }
    fn dashboard_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
        let dashboard = &self.config.dashboards[self.dashboard];
        add(Field::DashboardName, "Name", dashboard.name.clone());
        for (field, label) in [
            (Field::Add, "Add dashboard"),
            (Field::Duplicate, "Duplicate dashboard"),
            (Field::MoveUp, "Move up"),
            (Field::MoveDown, "Move down"),
            (Field::Delete, "Delete dashboard"),
        ] {
            add(field, label, String::new());
        }
    }
    fn widget_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
        let w = self.widget();
        add(Field::Title, "Custom title", w.title.clone());
        add(Field::Accent, "Accent color", w.accent.clone());
        add(Field::Animation, "Animation", yes(w.animation));
        add(Field::Speed, "Animation speed", w.speed.to_string());
        match w.kind {
            Kind::Wireframe => add(Field::Mesh, "Mesh model", w.mesh.name().into()),
            Kind::Globe => {
                add(
                    Field::Cities,
                    "Observer (Name:lat:lon)",
                    format_cities(&w.cities),
                );
                add(Field::Satellites, "Satellites", w.satellites.join(", "));
                add(
                    Field::RefreshSatellites,
                    "Satellite refresh",
                    w.refresh.satellites.to_string(),
                );
                add(
                    Field::RefreshFlights,
                    "Flight refresh",
                    w.refresh.flights.to_string(),
                );
                add(
                    Field::RefreshThreats,
                    "Threat refresh",
                    w.refresh.threats.to_string(),
                );
                add(Field::Info, "Flight limits", "120s auth / 900s anon".into());
                add(Field::ProviderLink, "OpenSky provider →", String::new());
            }
            Kind::Stocks => {
                add(Field::Symbols, "Symbols (CSV)", w.symbols.join(", "));
                add(
                    Field::RefreshStocks,
                    "Refresh seconds",
                    w.refresh.stocks.to_string(),
                );
                add(Field::ProviderLink, "Finnhub provider →", String::new());
            }
            Kind::Weather => {
                add(
                    Field::Cities,
                    "Cities (Name:lat:lon; ...)",
                    format_cities(&w.cities),
                );
                add(
                    Field::RefreshWeather,
                    "Refresh seconds",
                    w.refresh.weather.to_string(),
                );
            }
            Kind::Satellites => {
                add(
                    Field::Cities,
                    "Observer (Name:lat:lon)",
                    format_cities(&w.cities),
                );
                add(
                    Field::Satellites,
                    "Satellites (comma separated)",
                    w.satellites.join(", "),
                );
                add(
                    Field::RefreshSatellites,
                    "Refresh seconds",
                    w.refresh.satellites.to_string(),
                );
            }
            Kind::Flights => {
                add(
                    Field::Cities,
                    "Observer (Name:lat:lon)",
                    format_cities(&w.cities),
                );
                add(
                    Field::RefreshFlights,
                    "Refresh seconds",
                    w.refresh.flights.to_string(),
                );
                add(Field::ProviderLink, "OpenSky provider →", String::new());
                add(Field::Info, "Flight limits", "120s auth / 900s anon".into());
            }
            Kind::Threats | Kind::GlobalThreats => {
                add(
                    Field::Cities,
                    "Host target (Name:lat:lon)",
                    format_cities(&w.cities),
                );
                add(
                    Field::RefreshThreats,
                    "Refresh seconds",
                    w.refresh.threats.to_string(),
                );
            }
            Kind::Moon => {
                add(
                    Field::Cities,
                    "Observer (Name:lat:lon)",
                    format_cities(&w.cities),
                );
            }
            Kind::Solar => add(
                Field::RefreshSolar,
                "Refresh seconds",
                w.refresh.solar.to_string(),
            ),
            Kind::Probe => self.probe_rows(w, add),
            _ => {}
        }
    }
    fn probe_rows(&self, w: &crate::config::Widget, add: &mut impl FnMut(Field, &str, String)) {
        let p = w.probe.as_ref();
        add(
            Field::ProbeName,
            "Probe name",
            p.map_or_else(String::new, |s| s.name.clone()),
        );
        add(
            Field::ProbeUrl,
            "Probe URL (http/https)",
            p.map_or_else(String::new, |s| s.url.clone()),
        );
        add(
            Field::ProbeJsonPath,
            "JSON path (blank=RTT ms)",
            p.map_or_else(String::new, |s| s.json_path.clone()),
        );
        add(
            Field::ProbeUnit,
            "Unit",
            p.map_or_else(String::new, |s| s.unit.clone()),
        );
        add(
            Field::ProbeRefresh,
            "Refresh seconds",
            p.map_or(60, |s| s.effective_refresh()).to_string(),
        );
        add(
            Field::ProbeWarnAbove,
            "Warn above (optional)",
            p.and_then(|s| s.warn_above)
                .map_or_else(String::new, |v| v.to_string()),
        );
        add(
            Field::ProbeCritAbove,
            "Crit above (optional)",
            p.and_then(|s| s.crit_above)
                .map_or_else(String::new, |v| v.to_string()),
        );
    }
    pub fn draw(&self, frame: &mut Frame<'_>) {
        let area = frame.area();
        let inner = theme::dialog(
            frame,
            area,
            (124, 42),
            "CYBERCENTER / SETTINGS",
            if self.dirty { "UNSAVED" } else { "" },
        );
        if inner.is_empty() {
            return;
        }
        let hint_rows = if inner.height >= 7 { 2 } else { 0 };
        let body = Rect::new(
            inner.x,
            inner.y,
            inner.width,
            inner.height.saturating_sub(hint_rows),
        );
        let titles = self.section_titles();
        let rail = if body.width >= 66 {
            (body.width / 4).clamp(20, 29)
        } else {
            0
        };
        if rail > 0 {
            let r = Rect::new(body.x, body.y, rail, body.height);
            theme::fill(frame.buffer_mut(), r, BAR);
            write(
                frame.buffer_mut(),
                theme::inset(r, 1, 0),
                "SECTIONS",
                bold(MUTED),
            );
            let items: Vec<_> = titles
                .iter()
                .map(|t| ListItem::new(format!(" {t}")))
                .collect();
            let mut state = ListState::default().with_selected(Some(self.section));
            frame.render_stateful_widget(
                List::new(items)
                    .style(fg(TEXT).bg(BAR))
                    .highlight_style(theme::selected()),
                Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(1)),
                &mut state,
            );
        }
        let form = Rect::new(body.x + rail, body.y, body.width - rail, body.height);
        self.draw_form(frame, theme::inset(form, 1, 0), &titles[self.section]);
        if hint_rows > 0 {
            let footer = row(inner, inner.height - hint_rows);
            write(
                frame.buffer_mut(),
                footer,
                " ←/→ Section   ↑/↓ Field   Enter Edit",
                fg(TEAL),
            );
            write(
                frame.buffer_mut(),
                row(inner, inner.height - 1),
                " [/] Dashboard   Ctrl+S Save   Esc Back",
                fg(TEAL),
            );
        }
        if let Some(prompt) = self.prompt {
            self.draw_prompt(frame, prompt);
        }
    }
    fn section_titles(&self) -> Vec<String> {
        let mut labels = vec![
            "Home".into(),
            "Dashboards".into(),
            "Display".into(),
            "Rotation".into(),
            "Finnhub provider".into(),
            "OpenSky provider".into(),
        ];
        if let Some(dashboard) = self.config.dashboards.get(self.dashboard) {
            for (i, w) in dashboard.widgets.iter().enumerate() {
                labels.push(format!("{:>2} {}", i + 1, w.kind.title()));
            }
        }
        labels
    }
    fn draw_form(&self, frame: &mut Frame<'_>, area: Rect, section: &str) {
        let dashboard = &self.config.dashboards[self.dashboard];
        write(
            frame.buffer_mut(),
            area,
            &section.to_uppercase(),
            bold(MINT),
        );
        let second = row(area, 1);
        write(
            frame.buffer_mut(),
            second,
            &format!(
                "{:02}/{:02}  {}",
                self.dashboard + 1,
                self.config.dashboards.len(),
                dashboard.name
            ),
            fg(MUTED),
        );
        let rows = self.rows();
        let error = self.form_error();
        let error_rows = u16::from(!error.is_empty()) * 2;
        let top = if area.height > 7 { 3 } else { 2 };
        let visible = area.height.saturating_sub(top + error_rows) as usize;
        let offset = (self.field + 1).saturating_sub(visible);
        for (i, field) in rows.iter().enumerate().skip(offset).take(visible) {
            self.draw_field(
                frame,
                row(area, top + (i - offset) as u16),
                field,
                i == self.field,
            );
        }
        if !error.is_empty() {
            let y = area.bottom().saturating_sub(error_rows);
            frame.render_widget(
                Paragraph::new(error)
                    .style(fg(AMBER))
                    .wrap(ratatui::widgets::Wrap { trim: false }),
                Rect::new(area.x, y, area.width, error_rows.min(area.height)),
            );
        }
    }
    fn form_error(&self) -> &str {
        if self.error.is_empty() {
            let needle = match self.section() {
                Section::Finnhub => Some(("stocks:", "finnhub")),
                Section::OpenSky => Some(("flights:", "opensky")),
                _ => None,
            };
            if let Some((a, b)) = needle {
                return self
                    .connection_errors
                    .iter()
                    .find(|msg| {
                        let lower = msg.to_ascii_lowercase();
                        lower.starts_with(a) || lower.contains(b)
                    })
                    .map(String::as_str)
                    .unwrap_or("");
            }
        }
        &self.error
    }
    fn draw_field(&self, frame: &mut Frame<'_>, area: Rect, field: &Row, active: bool) {
        let edit = self.editing.as_ref().filter(|(key, _)| *key == field.field);
        let style = if active { theme::selected() } else { fg(TEXT) };
        let label_width = (u32::from(area.width) * 2 / 5).clamp(8, 27) as u16;
        let width = area.width.min(label_width);
        let value = Rect::new(area.x + width, area.y, area.width - width, area.height);
        let marker = if active { "▸" } else { " " };
        frame.buffer_mut().set_style(area, style);
        theme::ellipsize(
            frame.buffer_mut(),
            Rect {
                width: width.saturating_sub(1),
                ..area
            },
            &format!("{marker} {}", field.label),
            style,
        );
        let Some((key, input)) = edit else {
            write(
                frame.buffer_mut(),
                value,
                &field.value,
                if active { style } else { fg(TEAL) },
            );
            return;
        };
        if value.is_empty() {
            return;
        }
        let display = if is_secret(*key) {
            "•".repeat(input.chars().count())
        } else {
            input.clone()
        };
        let cursor = byte_index(&display, self.edit_cursor);
        let visible = scroll_start(&display[..cursor], value.width);
        write(frame.buffer_mut(), value, &display[visible..], style);
        frame.set_cursor_position((
            value.x + Line::raw(&display[visible..cursor]).width() as u16,
            value.y,
        ));
    }
    fn draw_prompt(&self, frame: &mut Frame<'_>, prompt: Prompt) {
        let area = frame.area();
        if area.width < 5 || area.height < 4 {
            return;
        }
        let (title, choices) = match prompt {
            Prompt::Exit => ("Unsaved changes", ["Save", "Discard", "Continue editing"]),
            Prompt::Delete => ("Delete dashboard?", ["Delete", "Cancel", ""]),
        };
        let rect = theme::dialog(frame, area, (52, 7), title, "");
        for (i, choice) in choices.iter().enumerate() {
            if choice.is_empty() || i as u16 + 2 >= rect.height {
                continue;
            }
            let style = if self.prompt_choice == i {
                bold(BASE).bg(AMBER)
            } else {
                fg(TEXT)
            };
            frame.render_widget(
                Paragraph::new(format!(
                    " {} {choice}",
                    if self.prompt_choice == i { "▸" } else { " " }
                ))
                .style(style),
                Rect::new(
                    rect.x + 2,
                    rect.y + 1 + i as u16,
                    rect.width.saturating_sub(4),
                    1,
                ),
            );
        }
    }
}

fn scroll_start(prefix: &str, width: u16) -> usize {
    let mut start = prefix.len();
    for (i, _) in prefix.char_indices().rev() {
        if Line::raw(&prefix[i..]).width() >= usize::from(width) {
            break;
        }
        start = i;
    }
    start
}

fn byte_index(value: &str, char_index: usize) -> usize {
    value
        .char_indices()
        .nth(char_index)
        .map_or(value.len(), |(byte, _)| byte)
}

fn yes(value: bool) -> String {
    if value { "On" } else { "Off" }.into()
}
fn masked(value: &Option<String>) -> String {
    if value.is_some() {
        "•••••• (saved override)"
    } else {
        "environment"
    }
    .into()
}
fn is_secret(field: Field) -> bool {
    matches!(
        field,
        Field::FinnhubToken | Field::OpenSkyId | Field::OpenSkySecret
    )
}
fn nonempty(s: &str) -> Option<String> {
    if s.is_empty() { None } else { Some(s.into()) }
}
fn split_items(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
fn parse_number(text: &str, min: u64, max: u64, label: &str) -> Result<u64, String> {
    let value = text
        .parse::<u64>()
        .map_err(|_| format!("{label} must be an integer"))?;
    if !(min..=max).contains(&value) {
        return Err(format!("{label} must be {min}–{max}"));
    }
    Ok(value)
}
fn format_cities(cities: &[City]) -> String {
    cities
        .iter()
        .map(|c| format!("{}:{}:{}", c.name, c.lat, c.lon))
        .collect::<Vec<_>>()
        .join("; ")
}
fn parse_cities(text: &str) -> Result<Vec<City>, String> {
    text.split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut fields = part.rsplitn(3, ':');
            let lon = fields
                .next()
                .ok_or("City format: Name:lat:lon")?
                .parse::<f64>()
                .map_err(|_| "Invalid longitude")?;
            let lat = fields
                .next()
                .ok_or("City format: Name:lat:lon")?
                .parse::<f64>()
                .map_err(|_| "Invalid latitude")?;
            let name = fields
                .next()
                .ok_or("City format: Name:lat:lon")?
                .trim()
                .to_owned();
            if name.is_empty() {
                return Err("City name is required".into());
            }
            Ok(City { name, lat, lon })
        })
        .collect()
}

fn parse_opt_f64(value: &str, label: &str) -> Result<Option<f64>, String> {
    if value.is_empty() {
        return Ok(None);
    }
    let n = value
        .parse::<f64>()
        .map_err(|_| format!("{label} must be a number"))?;
    if !n.is_finite() {
        return Err(format!("{label} must be finite"));
    }
    Ok(Some(n))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn settings(widget: Option<usize>) -> Settings {
        let mut config = Config::default();
        config.ensure_dashboards();
        Settings::new(&config, &SavedCredentials::default(), 0, widget)
    }
    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }
    #[test]
    fn stages_widget_edits_independently() {
        let mut s = settings(Some(0));
        s.key(key(KeyCode::Enter));
        s.paste("Custom");
        s.key(key(KeyCode::Enter));
        let (config, _) = s.candidate().unwrap();
        assert_eq!(config.dashboards[0].widgets[0].title, "Custom");
        assert_eq!(config.dashboards[0].widgets[1].title, "");
    }
    #[test]
    fn invalid_edit_keeps_previous_value() {
        let mut s = settings(Some(0));
        s.field = 3;
        s.key(key(KeyCode::Enter));
        s.editing = Some((Field::Speed, "99".into()));
        s.key(key(KeyCode::Enter));
        assert!(s.error.contains("animation speed"));
        assert_eq!(s.widget().speed, 1.0);
    }
    #[test]
    fn duplicate_uses_new_ids_and_delete_confirms() {
        let mut s = settings(None);
        s.section = 1;
        s.field = 2;
        s.key(key(KeyCode::Enter));
        assert_eq!(s.config.dashboards.len(), 2);
        assert_ne!(s.config.dashboards[0].id, s.config.dashboards[1].id);
        s.field = 5;
        s.key(key(KeyCode::Enter));
        assert_eq!(s.config.dashboards.len(), 2);
        s.prompt_choice = 0;
        s.key(key(KeyCode::Enter));
        assert_eq!(s.config.dashboards.len(), 1);
    }
    #[test]
    fn secret_is_masked_and_environment_action_clears_override() {
        let mut s = settings(None);
        s.section = 4;
        s.credentials.finnhub_token = Some("sensitive-token".into());
        assert!(!s.rows()[0].value.contains("sensitive-token"));
        s.field = 1;
        s.key(key(KeyCode::Enter));
        assert!(s.credentials.finnhub_token.is_none());
    }
    #[test]
    fn escape_with_edits_offers_three_choices() {
        let mut s = settings(None);
        s.section = 3;
        s.key(key(KeyCode::Enter));
        s.key(key(KeyCode::Esc));
        assert_eq!(s.prompt, Some(Prompt::Exit));
        s.prompt_choice = 1;
        assert_eq!(s.key(key(KeyCode::Enter)), SettingsAction::Close);
    }
    #[test]
    fn escape_from_title_edit_preserves_draft_until_choice() {
        let mut s = settings(Some(0));
        s.key(key(KeyCode::Enter));
        s.paste("Draft title");
        let cursor = s.edit_cursor;
        s.key(key(KeyCode::Esc));
        assert_eq!(s.prompt, Some(Prompt::Exit));
        assert_eq!(s.editing.as_ref().unwrap().1, "Draft title");
        assert_eq!(s.prompt_choice, 2);
        assert_eq!(s.key(key(KeyCode::Enter)), SettingsAction::None);
        assert_eq!(s.edit_cursor, cursor);
        s.key(key(KeyCode::Esc));
        s.prompt_choice = 0;
        assert_eq!(s.key(key(KeyCode::Enter)), SettingsAction::SaveAndClose);
        assert_eq!(
            s.candidate().unwrap().0.dashboards[0].widgets[0].title,
            "Draft title"
        );
    }
    #[test]
    fn escape_from_credential_edit_can_discard_without_staging() {
        let mut s = settings(None);
        s.section = 4;
        s.key(key(KeyCode::Enter));
        s.paste("private-token");
        s.key(key(KeyCode::Esc));
        assert_eq!(s.prompt, Some(Prompt::Exit));
        s.prompt_choice = 1;
        assert_eq!(s.key(key(KeyCode::Enter)), SettingsAction::Close);
        assert!(s.credentials.finnhub_token.is_none());
        assert!(!s.is_dirty());
    }
    #[test]
    fn tab_commits_and_moves_only_after_valid_edit() {
        let mut s = settings(None);
        s.section = 2;
        s.key(key(KeyCode::Enter));
        s.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        s.paste("0");
        s.key(key(KeyCode::Tab));
        assert_eq!(s.field, 0);
        assert!(s.editing.is_some());
        assert!(s.error.contains("FPS"));
        s.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        s.paste("24");
        s.key(key(KeyCode::Tab));
        assert_eq!(s.field, 1);
        assert!(s.editing.is_none());
        assert_eq!(s.config.fps, 24);
        s.key(key(KeyCode::BackTab));
        assert_eq!(s.field, 0);
    }
    #[test]
    fn editing_uses_unicode_character_positions() {
        let mut s = settings(Some(0));
        s.key(key(KeyCode::Enter));
        s.paste("東京");
        s.key(key(KeyCode::Left));
        s.key(key(KeyCode::Char('A')));
        assert_eq!(s.editing.as_ref().unwrap().1, "東A京");
        s.key(key(KeyCode::Home));
        s.key(key(KeyCode::Delete));
        assert_eq!(s.editing.as_ref().unwrap().1, "A京");
        s.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        s.paste("Paris");
        assert_eq!(s.editing.as_ref().unwrap().1, "Paris");
    }
    #[test]
    fn globe_exposes_all_feed_controls_and_opensky() {
        let mut s = settings(Some(4));
        s.config.dashboards[0].widgets[4].kind = Kind::Globe;
        let fields: Vec<Field> = s.rows().iter().map(|row| row.field).collect();
        for field in [
            Field::Satellites,
            Field::RefreshSatellites,
            Field::RefreshFlights,
            Field::RefreshThreats,
            Field::ProviderLink,
        ] {
            assert!(fields.contains(&field));
        }
        s.field = fields
            .iter()
            .position(|f| *f == Field::ProviderLink)
            .unwrap();
        s.key(key(KeyCode::Enter));
        assert_eq!(s.section, 5);
    }
    #[test]
    fn dashboard_limit_error_remains_visible() {
        let mut s = settings(None);
        s.section = 1;
        while s.config.dashboards.len() < 99 {
            s.add_dashboard();
        }
        s.saved();
        s.field = 1;
        s.key(key(KeyCode::Enter));
        assert_eq!(s.config.dashboards.len(), 99);
        assert!(s.error.contains("99"));
        assert!(!s.is_dirty());
    }
    #[test]
    fn unsaved_save_and_failed_write_stay_staged() {
        let mut s = settings(None);
        s.section = 3;
        s.key(key(KeyCode::Down));
        s.key(key(KeyCode::Enter));
        s.editing = Some((Field::RotationSeconds, "20".into()));
        s.key(key(KeyCode::Enter));
        s.key(key(KeyCode::Esc));
        s.prompt_choice = 0;
        assert_eq!(s.key(key(KeyCode::Enter)), SettingsAction::SaveAndClose);
        assert!(s.is_dirty());
        s.error = "disk full".into(); // Caller reports a failed persistence attempt.
        assert!(s.is_dirty());
        assert_eq!(s.candidate().unwrap().0.rotation.seconds, 20);
    }
    #[test]
    fn probe_widget_exposes_and_edits_probe_spec() {
        let mut s = settings(Some(4));
        s.config.dashboards[0].widgets[4].kind = Kind::Probe;
        let fields: Vec<Field> = s.rows().iter().map(|row| row.field).collect();
        for f in [
            Field::ProbeName,
            Field::ProbeUrl,
            Field::ProbeJsonPath,
            Field::ProbeUnit,
            Field::ProbeRefresh,
            Field::ProbeWarnAbove,
            Field::ProbeCritAbove,
        ] {
            assert!(fields.contains(&f));
        }
        s.set_text(Field::ProbeName, "API HEALTH").unwrap();
        s.set_text(Field::ProbeUrl, "https://example.com/health")
            .unwrap();
        s.set_text(Field::ProbeWarnAbove, "150").unwrap();
        let probe = s.candidate().unwrap().0.dashboards[0].widgets[4]
            .probe
            .clone()
            .unwrap();
        assert_eq!(probe.name, "API HEALTH");
        assert_eq!(probe.url, "https://example.com/health");
        assert_eq!(probe.warn_above, Some(150.0));
        assert!(s.set_text(Field::ProbeUrl, "ftp://bad.example").is_err());
    }
    #[test]
    fn opensky_half_credentials_rejected_and_errors_are_provider_specific() {
        let mut s = settings(None);
        s.credentials.opensky_client_id = Some("id-only".into());
        assert!(s.candidate().is_err());
        s.credentials.opensky_client_secret = Some("secret".into());
        assert!(s.candidate().is_ok());

        s.connection_errors = vec![
            "weather: timeout".into(),
            "flights: OpenSky 429 rate limited".into(),
        ];
        s.section = 4; // Finnhub
        assert_eq!(s.form_error(), "");
        s.section = 5; // OpenSky
        assert!(s.form_error().contains("OpenSky"));
    }
}
