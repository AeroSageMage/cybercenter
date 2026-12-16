//! Configurations tab. Changes are staged until the caller persists `candidate`.
use crate::{
    config::{City, Config, Dashboard, TopBarModule, Widget},
    credentials::SavedCredentials,
    keymap::{self, Dir},
    scenes::Kind,
    theme::{self, AMBER, BAR, BASE, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    None,
    Save,
    SaveAndClose,
    Commands,
    SaveAndCommands,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Home,
    Slots,
    Channels,
    Feeds,
    Dashboards,
    Display,
    Rotation,
    Finnhub,
    OpenSky,
    TopBar,
    Widget(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsPane {
    Sections,
    Fields,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct KindChooser {
    slot: usize,
    query: String,
    cursor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Slot(usize),
    AddSlot,
    WidgetKind,
    Channel(Kind),
    GoToSection(usize),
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
    TopBarStyle,
    AiUsage,
    AiRefresh,
    AiSource,
    AiCommand,
    ResetTopBar,
    TopBarModule(TopBarModule),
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
    RefreshSeismology,
    RefreshRadar,
    CoastalStation,
    RiverStation,
    WaveStation,
    ReleaseRepos,
    StatusServices,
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
    Commands,
    Delete,
    DeleteSlot(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Activation {
    Unhandled,
    Dirty,
    Clean,
}

const SECTIONS: &[(Section, &str)] = &[
    (Section::Home, "Home"),
    (Section::Slots, "Visible Widgets"),
    (Section::Channels, "Channels"),
    (Section::Display, "Display"),
    (Section::Feeds, "Feeds & Refresh"),
    (Section::Dashboards, "Dashboards"),
    (Section::Rotation, "Rotation"),
    (Section::Finnhub, "Finnhub"),
    (Section::OpenSky, "OpenSky"),
    (Section::TopBar, "Top Bar"),
];
const TOP_BAR_CONTROL_ROWS: usize = 7;

fn section_index(target: Section) -> usize {
    SECTIONS
        .iter()
        .position(|(section, _)| *section == target)
        .unwrap_or(0)
}

pub struct Settings {
    active_id: String,
    config: Config,
    credentials: SavedCredentials,
    pub origin_dashboard: usize,
    pub origin_widget: Option<usize>,
    visible_slots: Vec<usize>,
    dashboard: usize,
    section: usize,
    field: usize,
    pane: SettingsPane,
    chooser: Option<KindChooser>,
    editing: Option<(Field, String)>,
    edit_cursor: usize,
    select_all: bool,
    prompt: Option<Prompt>,
    prompt_choice: usize,
    dirty: bool,
    pub error: String,
    pub info_note: String,
    pub connection_errors: Vec<String>,
    pub ai_status: String,
}

impl Settings {
    pub fn new(
        config: &Config,
        credentials: &SavedCredentials,
        dashboard: usize,
        widget: Option<usize>,
    ) -> Self {
        Self::new_with_visible(config, credentials, dashboard, widget, Vec::new())
    }
    pub fn new_with_visible(
        config: &Config,
        credentials: &SavedCredentials,
        dashboard: usize,
        widget: Option<usize>,
        visible_slots: Vec<usize>,
    ) -> Self {
        let mut config = config.clone();
        config.ensure_dashboards();
        let dashboard = dashboard.min(config.dashboards.len().saturating_sub(1));
        let last = config.dashboards[dashboard].widgets.len().saturating_sub(1);
        let (section, pane) = match widget {
            Some(w) => (SECTIONS.len() + w.min(last), SettingsPane::Fields),
            None => (section_index(Section::Slots), SettingsPane::Sections),
        };
        Self {
            active_id: config.dashboards[dashboard].id.clone(),
            config,
            credentials: credentials.clone(),
            origin_dashboard: dashboard,
            origin_widget: widget,
            visible_slots,
            dashboard,
            section,
            field: 0,
            pane,
            chooser: None,
            editing: None,
            edit_cursor: 0,
            select_all: false,
            prompt: None,
            prompt_choice: 0,
            dirty: false,
            error: String::new(),
            info_note: String::new(),
            connection_errors: Vec::new(),
            ai_status: String::new(),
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
    pub fn show_top_bar(&mut self) {
        self.section = section_index(Section::TopBar);
        self.pane = SettingsPane::Fields;
        self.field = 0;
    }
    pub fn show_slots(&mut self) {
        self.section = section_index(Section::Slots);
        self.pane = SettingsPane::Fields;
        self.field = 0;
    }
    pub fn key(&mut self, key: KeyEvent) -> SettingsAction {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('s' | 'S'))
        {
            return self.save_action();
        }
        if self.prompt.is_some() {
            return self.prompt_key(key);
        }
        if self.chooser.is_some() {
            self.chooser_key(key);
            return SettingsAction::None;
        }
        if self.editing.is_some() {
            return self.edit_key(key);
        }
        self.navigation_key(key)
    }
    pub fn paste(&mut self, text: &str) {
        if let Some(chooser) = &mut self.chooser {
            let rem = 80usize.saturating_sub(chooser.query.chars().count());
            chooser
                .query
                .extend(text.chars().filter(|c| !c.is_control()).take(rem));
            chooser.cursor = 0;
            return;
        }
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
    fn prompt_key(&mut self, key: KeyEvent) -> SettingsAction {
        match key.code {
            KeyCode::Esc => self.prompt = None,
            KeyCode::Enter | KeyCode::Char('e' | 'E') => return self.choose_prompt(),
            KeyCode::BackTab => {
                self.prompt_choice =
                    (self.prompt_choice + self.prompt_count() - 1) % self.prompt_count()
            }
            KeyCode::Tab => self.prompt_choice = (self.prompt_choice + 1) % self.prompt_count(),
            _ => match keymap::nav_dir(key) {
                Some(Dir::Up | Dir::Left) => {
                    self.prompt_choice =
                        (self.prompt_choice + self.prompt_count() - 1) % self.prompt_count();
                }
                Some(Dir::Down | Dir::Right) => {
                    self.prompt_choice = (self.prompt_choice + 1) % self.prompt_count();
                }
                None => {}
            },
        }
        SettingsAction::None
    }
    fn chooser_key(&mut self, key: KeyEvent) {
        let Some(chooser) = &mut self.chooser else {
            return;
        };
        let items = crate::ui::picker_items(&chooser.query);
        let max_idx = items.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => self.chooser = None,
            KeyCode::Up | KeyCode::BackTab => chooser.cursor = chooser.cursor.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => chooser.cursor = (chooser.cursor + 1).min(max_idx),
            KeyCode::Enter => {
                if let Some(&kind) = items.get(chooser.cursor) {
                    let slot = chooser.slot;
                    self.chooser = None;
                    self.replace_slot_kind(slot, kind);
                }
            }
            KeyCode::Backspace => {
                chooser.query.pop();
                chooser.cursor = 0;
            }
            KeyCode::Char(c)
                if !c.is_control()
                    && !key.modifiers.contains(KeyModifiers::CONTROL)
                    && chooser.query.chars().count() < 80 =>
            {
                chooser.query.push(c);
                chooser.cursor = 0;
            }
            _ => {}
        }
    }
    fn open_chooser(&mut self, slot: usize) {
        let current = self.config.dashboards[self.dashboard]
            .widgets
            .get(slot)
            .map(|w| w.kind);
        let items = crate::ui::picker_items("");
        let cursor = current
            .and_then(|kind| items.iter().position(|k| *k == kind))
            .unwrap_or(0);
        self.chooser = Some(KindChooser {
            slot,
            query: String::new(),
            cursor,
        });
    }
    fn replace_slot_kind(&mut self, slot: usize, kind: Kind) {
        let count = self.config.dashboards[self.dashboard].widgets.len();
        if slot > count || (slot == count && count == crate::config::MAX_DASHBOARD_WIDGETS) {
            return;
        }
        if slot == count {
            let widget = Widget::new(kind, &self.config);
            self.config.set_channel_disabled(kind, false);
            self.config.dashboards[self.dashboard].widgets.push(widget);
            self.visible_slots.clear();
            self.dirty = true;
            self.error.clear();
            self.info_note = format!("Added {} to slot {:02}", kind.title(), slot + 1);
            self.clamp_position();
            return;
        }

        let was_off = self.config.is_channel_disabled(kind);
        if was_off {
            self.config.set_channel_disabled(kind, false);
        }
        if let Some(widget) = self.config.dashboards[self.dashboard].widgets.get_mut(slot) {
            widget.kind = kind;
            self.dirty = true;
            self.error.clear();
            self.info_note = if was_off {
                format!(
                    "Enabled {} and placed in slot {:02}",
                    kind.title(),
                    slot + 1
                )
            } else {
                format!("Slot {:02} set to {}", slot + 1, kind.title())
            };
        }
        self.clamp_position();
    }
    fn prompt_count(&self) -> usize {
        if matches!(self.prompt, Some(Prompt::Delete | Prompt::DeleteSlot(_))) {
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
            (Some(Prompt::Commands), 0) => match self.save_action() {
                SettingsAction::Save => SettingsAction::SaveAndCommands,
                action => action,
            },
            (Some(Prompt::Commands), 1) => SettingsAction::Commands,
            (Some(Prompt::DeleteSlot(slot)), 0) => {
                self.delete_widget_slot(slot);
                SettingsAction::None
            }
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
        let (handled, action) = self.edit_completion_key(key);
        if handled {
            return action;
        }
        if self.edit_cursor_key(key.code) || self.edit_delete_key(key.code) {
            return SettingsAction::None;
        }
        if let KeyCode::Char(c) = key.code
            && !key.modifiers.contains(KeyModifiers::CONTROL)
        {
            self.insert_text(&c.to_string());
        }
        SettingsAction::None
    }
    fn edit_completion_key(&mut self, key: KeyEvent) -> (bool, SettingsAction) {
        match key.code {
            KeyCode::Enter => {
                self.commit_edit();
                (true, SettingsAction::None)
            }
            KeyCode::Tab | KeyCode::BackTab => (true, self.commit_edit_and_navigate(key.code)),
            KeyCode::Esc => {
                self.editing = None;
                self.select_all = false;
                self.error.clear();
                (true, SettingsAction::None)
            }
            _ => (false, SettingsAction::None),
        }
    }
    fn commit_edit_and_navigate(&mut self, code: KeyCode) -> SettingsAction {
        if !self.commit_edit() {
            return SettingsAction::None;
        }
        let code = if code == KeyCode::Tab {
            KeyCode::Down
        } else {
            KeyCode::Up
        };
        self.fields_key(KeyEvent::new(code, KeyModifiers::NONE))
    }
    fn edit_cursor_key(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Left => self.edit_cursor = self.edit_cursor.saturating_sub(1),
            KeyCode::Right => self.edit_cursor = (self.edit_cursor + 1).min(self.edit_len()),
            KeyCode::Home => self.edit_cursor = 0,
            KeyCode::End => self.edit_cursor = self.edit_len(),
            _ => return false,
        }
        self.select_all = false;
        true
    }
    fn edit_delete_key(&mut self, code: KeyCode) -> bool {
        if !matches!(code, KeyCode::Backspace | KeyCode::Delete) {
            return false;
        }
        self.remove_char(code == KeyCode::Backspace);
        true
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
    fn navigation_key(&mut self, key: KeyEvent) -> SettingsAction {
        if self.dashboard_navigation_key(key.code) {
            self.clamp_position();
            return SettingsAction::None;
        }
        if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            return self.leave(Prompt::Commands);
        }
        if matches!(key.code, KeyCode::Char('g' | 'G')) {
            return self.leave(Prompt::Exit);
        }
        let action = match self.pane {
            SettingsPane::Sections => self.sections_key(key),
            SettingsPane::Fields => self.fields_key(key),
        };
        self.clamp_position();
        action
    }
    fn sections_key(&mut self, key: KeyEvent) -> SettingsAction {
        match key.code {
            KeyCode::Esc => return self.leave(Prompt::Exit),
            KeyCode::Enter | KeyCode::Char('e' | 'E' | ' ') => self.enter_fields(),
            KeyCode::Char('r' | 'R') => {
                if let Section::Widget(slot) = self.section() {
                    self.open_chooser(slot);
                }
            }
            _ => match keymap::nav_dir(key) {
                Some(Dir::Up) => self.change_section(-1),
                Some(Dir::Down) => self.change_section(1),
                Some(Dir::Right) => self.enter_fields(),
                _ => {}
            },
        }
        SettingsAction::None
    }
    fn enter_fields(&mut self) {
        self.pane = SettingsPane::Fields;
        self.field = 0;
        self.info_note.clear();
    }
    fn fields_key(&mut self, key: KeyEvent) -> SettingsAction {
        if self.handle_shift_reorder(key) {
            return SettingsAction::None;
        }
        match key.code {
            KeyCode::Esc => {
                self.pane = SettingsPane::Sections;
                self.error.clear();
                self.info_note.clear();
            }
            KeyCode::Enter | KeyCode::Char('e' | 'E' | ' ') => self.activate(),
            KeyCode::Delete if self.section() == Section::Slots => self.prompt_delete_widget_slot(),
            KeyCode::Char('r' | 'R') => self.activate_replace_shortcut(),
            _ => match keymap::nav_dir(key) {
                Some(Dir::Left) => {
                    self.pane = SettingsPane::Sections;
                    self.error.clear();
                    self.info_note.clear();
                }
                Some(Dir::Right) => self.activate(),
                Some(Dir::Up) => self.field = self.field.saturating_sub(1),
                Some(Dir::Down) => {
                    self.field = (self.field + 1).min(self.rows().len().saturating_sub(1));
                }
                None => {}
            },
        }
        SettingsAction::None
    }
    fn handle_shift_reorder(&mut self, key: KeyEvent) -> bool {
        let delta = match keymap::shift_arrow(key) {
            Some(Dir::Up) => -1isize,
            Some(Dir::Down) => 1isize,
            _ => return false,
        };
        match self.section() {
            Section::Slots => {
                self.move_slot(delta);
                true
            }
            Section::TopBar => {
                if let Some((module, row)) = self.current_top_bar_module() {
                    self.move_top_bar_module(module, row, delta);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }
    fn activate_replace_shortcut(&mut self) {
        match self.section() {
            Section::Slots => {
                if let Some(Row {
                    field: Field::Slot(slot),
                    ..
                }) = self.rows().get(self.field)
                {
                    self.open_chooser(*slot);
                }
            }
            Section::Widget(slot) => self.open_chooser(slot),
            _ => {}
        }
    }
    fn prompt_delete_widget_slot(&mut self) {
        if self.section() != Section::Slots
            || self.field >= self.config.dashboards[self.dashboard].widgets.len()
        {
            return;
        }
        if self.config.dashboards[self.dashboard].widgets.len() == 1 {
            self.error = "A dashboard must keep at least one widget".into();
            return;
        }
        self.prompt = Some(Prompt::DeleteSlot(self.field));
        self.prompt_choice = 1;
    }

    fn delete_widget_slot(&mut self, slot: usize) {
        let widgets = &mut self.config.dashboards[self.dashboard].widgets;
        if widgets.len() <= 1 || slot >= widgets.len() {
            return;
        }
        let removed = widgets.remove(slot);
        self.visible_slots.clear();
        self.field = self.field.min(widgets.len().saturating_sub(1));
        self.dirty = true;
        self.error.clear();
        self.info_note = format!("Removed {} (save to apply)", removed.label());
        self.clamp_position();
    }

    fn move_slot(&mut self, delta: isize) {
        let widgets = &mut self.config.dashboards[self.dashboard].widgets;
        if widgets.len() <= 1 || self.field >= widgets.len() {
            return;
        }
        let target = self.field as isize + delta;
        if target < 0 || target as usize >= widgets.len() {
            return;
        }
        widgets.swap(self.field, target as usize);
        self.field = target as usize;
        self.dirty = true;
        self.info_note.clear();
    }
    fn dashboard_navigation_key(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Char('[') => self.dashboard = self.dashboard.saturating_sub(1),
            KeyCode::Char(']') => {
                self.dashboard =
                    (self.dashboard + 1).min(self.config.dashboards.len().saturating_sub(1))
            }
            _ => return false,
        }
        true
    }
    fn change_section(&mut self, direction: isize) {
        let max_section = SECTIONS.len() - 1 + self.config.dashboards[self.dashboard].widgets.len();
        self.section = if direction < 0 {
            self.section.saturating_sub(1)
        } else {
            (self.section + 1).min(max_section)
        };
        self.field = 0;
        self.info_note.clear();
    }
    fn clamp_position(&mut self) {
        self.section = self
            .section
            .min(SECTIONS.len() + self.config.dashboards[self.dashboard].widgets.len() - 1);
        self.field = self.field.min(self.rows().len().saturating_sub(1));
    }
    fn current_top_bar_module(&self) -> Option<(TopBarModule, Option<u8>)> {
        let index = self.field.checked_sub(TOP_BAR_CONTROL_ROWS)?;
        self.top_bar_module_entries().get(index).copied()
    }
    fn top_bar_module_entries(&self) -> Vec<(TopBarModule, Option<u8>)> {
        let cfg = &self.config.top_bar;
        let row1 = cfg.row1.iter().map(|module| (*module, Some(0u8)));
        let row2 = cfg.row2.iter().map(|module| (*module, Some(1u8)));
        let omitted = TopBarModule::ALL
            .into_iter()
            .filter(|module| !cfg.has_module(*module))
            .map(|module| (module, None));
        row1.chain(row2).chain(omitted).collect()
    }
    fn move_top_bar_module(&mut self, module: TopBarModule, row: Option<u8>, delta: isize) {
        if let Some(next_row) = self.move_module_or_cross_row(module, row, delta) {
            self.track_top_bar_module(module, Some(next_row));
            self.dirty = true;
        }
    }
    fn move_module_or_cross_row(
        &mut self,
        module: TopBarModule,
        row: Option<u8>,
        delta: isize,
    ) -> Option<u8> {
        let r = row?;
        if self.move_module_in_row(module, Some(r), delta) {
            return Some(r);
        }
        if module == TopBarModule::Spacer {
            return None;
        }
        if r == 0 && delta > 0 && self.config.top_bar.row2.len() < 12 {
            self.config.top_bar.row1.retain(|&m| m != module);
            self.config.top_bar.row2.insert(0, module);
            return Some(1);
        }
        if r == 1 && delta < 0 && self.config.top_bar.row1.len() < 12 {
            self.config.top_bar.row2.retain(|&m| m != module);
            self.config.top_bar.row1.push(module);
            return Some(0);
        }
        None
    }
    fn move_module_in_row(&mut self, module: TopBarModule, row: Option<u8>, delta: isize) -> bool {
        let list = match row {
            Some(0) => &mut self.config.top_bar.row1,
            Some(1) => &mut self.config.top_bar.row2,
            _ => return false,
        };
        let Some(position) = list.iter().position(|entry| *entry == module) else {
            return false;
        };
        let next = position as isize + delta;
        if next < 0 || next as usize >= list.len() {
            return false;
        }
        list.swap(position, next as usize);
        true
    }
    fn cycle_top_bar_module(&mut self, module: TopBarModule, row: Option<u8>) {
        if module == TopBarModule::Spacer {
            return;
        }
        let target = match row {
            Some(0) if self.config.top_bar.row2.len() < 12 => {
                self.config.top_bar.row1.retain(|&m| m != module);
                self.config.top_bar.row2.push(module);
                if module == TopBarModule::Ticker {
                    self.config.ticker = true;
                }
                Some(1)
            }
            Some(0) | Some(1) => {
                self.config.top_bar.row1.retain(|&m| m != module);
                self.config.top_bar.row2.retain(|&m| m != module);
                if module == TopBarModule::Ticker {
                    self.config.ticker = false;
                }
                None
            }
            _ => {
                if module == TopBarModule::Ticker {
                    self.set_ticker_module_enabled(true);
                } else {
                    self.make_top_bar_row1_space();
                    if self.config.top_bar.row1.len() < 12 {
                        self.config.top_bar.row1.push(module);
                    }
                }
                self.config.top_bar.row_of(module)
            }
        };
        self.track_top_bar_module(module, target);
        self.dirty = true;
    }
    fn track_top_bar_module(&mut self, module: TopBarModule, row: Option<u8>) {
        if let Some(index) = self
            .top_bar_module_entries()
            .iter()
            .position(|entry| *entry == (module, row))
        {
            self.field = TOP_BAR_CONTROL_ROWS + index;
        }
    }
    fn leave(&mut self, target: Prompt) -> SettingsAction {
        if self.dirty {
            self.prompt = Some(target);
            self.prompt_choice = 2;
            SettingsAction::None
        } else if target == Prompt::Commands {
            SettingsAction::Commands
        } else {
            SettingsAction::Close
        }
    }
    fn section(&self) -> Section {
        SECTIONS
            .get(self.section)
            .map(|s| s.0)
            .unwrap_or_else(|| Section::Widget(self.section - SECTIONS.len()))
    }
    fn toggle_channel(&mut self, kind: Kind) {
        let disable = !self.config.is_channel_disabled(kind);
        let active = self
            .config
            .dashboards
            .iter()
            .find(|d| d.id == self.active_id)
            .unwrap_or(&self.config.dashboards[0]);
        if disable
            && !active
                .widgets
                .iter()
                .any(|w| w.kind != kind && !self.config.is_channel_disabled(w.kind))
        {
            self.error = "Keep at least one channel enabled on the active dashboard".into();
            return;
        }
        self.config.set_channel_disabled(kind, disable);
    }
    fn activate(&mut self) {
        let Some(row) = self.rows().get(self.field).cloned() else {
            return;
        };
        self.error.clear();
        if self.activate_observatory(row.field) {
            self.dirty = true;
            return;
        }
        match self.activate_action(row.field) {
            Activation::Dirty => {}
            Activation::Clean => return,
            Activation::Unhandled => {
                self.start_edit(row.field, row.value);
                return;
            }
        }
        if self.error.is_empty() {
            self.dirty = true;
        }
    }
    fn activate_action(&mut self, field: Field) -> Activation {
        let actions: [fn(&mut Self, Field) -> Activation; 6] = [
            Self::activate_jump_action,
            Self::activate_dashboard_action,
            Self::activate_config_action,
            Self::activate_credential_action,
            Self::activate_top_bar_action,
            Self::activate_widget_action,
        ];
        for activate in actions {
            let result = activate(self, field);
            if result != Activation::Unhandled {
                return result;
            }
        }
        Activation::Unhandled
    }
    fn activate_jump_action(&mut self, field: Field) -> Activation {
        match field {
            Field::GoToSection(index) => {
                self.section = index;
                self.pane = SettingsPane::Fields;
                self.field = 0;
            }
            Field::Slot(slot) => self.open_chooser(slot),
            Field::AddSlot => {
                self.open_chooser(self.config.dashboards[self.dashboard].widgets.len())
            }
            Field::WidgetKind => {
                if let Section::Widget(slot) = self.section() {
                    self.open_chooser(slot);
                }
            }
            Field::Delete => {
                self.prompt = Some(Prompt::Delete);
                self.prompt_choice = 1;
            }
            Field::ProviderLink => self.open_provider_section(),
            Field::Info => {}
            _ => return Activation::Unhandled,
        }
        Activation::Clean
    }
    fn open_provider_section(&mut self) {
        let provider = if self.widget().kind == Kind::Stocks {
            Section::Finnhub
        } else {
            Section::OpenSky
        };
        self.section = SECTIONS.iter().position(|s| s.0 == provider).unwrap_or(0);
        self.field = 0;
    }
    fn activate_dashboard_action(&mut self, field: Field) -> Activation {
        let handled = match field {
            Field::Add => {
                self.add_dashboard();
                true
            }
            Field::Duplicate => {
                self.duplicate_dashboard();
                true
            }
            Field::MoveUp => {
                self.move_dashboard(-1);
                true
            }
            Field::MoveDown => {
                self.move_dashboard(1);
                true
            }
            _ => false,
        };
        if handled {
            Activation::Dirty
        } else {
            Activation::Unhandled
        }
    }
    fn activate_config_action(&mut self, field: Field) -> Activation {
        let handled = match field {
            Field::Channel(kind) => {
                self.toggle_channel(kind);
                true
            }
            Field::Ascii => {
                self.config.ascii = !self.config.ascii;
                true
            }
            Field::ReducedColors => {
                self.config.reduced_color = !self.config.reduced_color;
                true
            }
            Field::GlobalAnimation => {
                self.config.animation = !self.config.animation;
                true
            }
            Field::RotationEnabled => {
                self.config.rotation.enabled = !self.config.rotation.enabled;
                true
            }
            _ => false,
        };
        if handled {
            Activation::Dirty
        } else {
            Activation::Unhandled
        }
    }
    fn activate_credential_action(&mut self, field: Field) -> Activation {
        let handled = match field {
            Field::UseFinnhubEnv => {
                self.credentials.finnhub_token = None;
                true
            }
            Field::UseOpenSkyEnv => {
                self.credentials.opensky_client_id = None;
                self.credentials.opensky_client_secret = None;
                true
            }
            _ => false,
        };
        if handled {
            Activation::Dirty
        } else {
            Activation::Unhandled
        }
    }
    fn activate_top_bar_action(&mut self, field: Field) -> Activation {
        match field {
            Field::TopBarStyle => {
                self.config.top_bar.style = self.config.top_bar.style.next();
                Activation::Dirty
            }
            Field::AiUsage => {
                self.config.top_bar.ai_usage = !self.config.top_bar.ai_usage;
                Activation::Dirty
            }
            Field::ResetTopBar => {
                self.config.top_bar.reset_layout();
                self.config.ticker = true;
                self.field = self.field.min(self.rows().len().saturating_sub(1));
                Activation::Dirty
            }
            Field::TopBarModule(module) => {
                let row = self
                    .current_top_bar_module()
                    .and_then(|(_, module_row)| module_row);
                self.cycle_top_bar_module(module, row);
                Activation::Clean
            }
            _ => Activation::Unhandled,
        }
    }
    fn activate_widget_action(&mut self, field: Field) -> Activation {
        let handled = match field {
            Field::Animation => {
                self.widget_mut().animation = !self.widget().animation;
                true
            }
            Field::Accent => {
                self.cycle_accent();
                true
            }
            Field::Mesh => {
                self.widget_mut().mesh = self.widget().mesh.next();
                true
            }
            _ => false,
        };
        if handled {
            Activation::Dirty
        } else {
            Activation::Unhandled
        }
    }
    fn start_edit(&mut self, field: Field, row_value: String) {
        let value = self.edit_value(field, row_value);
        self.edit_cursor = value.chars().count();
        self.select_all = false;
        self.editing = Some((field, value));
    }
    fn set_ticker_module_enabled(&mut self, enable: bool) {
        self.config.ticker = enable;
        if enable {
            if !self.config.top_bar.has_module(TopBarModule::Ticker) {
                self.ensure_ticker_module();
            }
        } else {
            self.config
                .top_bar
                .row1
                .retain(|&m| m != TopBarModule::Ticker);
            self.config
                .top_bar
                .row2
                .retain(|&m| m != TopBarModule::Ticker);
        }
    }
    fn ensure_ticker_module(&mut self) {
        if self.config.top_bar.row1.contains(&TopBarModule::Ticker) {
            return;
        }
        self.make_top_bar_row1_space();
        if self.config.top_bar.row2.contains(&TopBarModule::Ticker) {
            self.config.top_bar.swap_module_row(TopBarModule::Ticker);
        } else if self.config.top_bar.row1.len() < 12 {
            self.config.top_bar.row1.push(TopBarModule::Ticker);
        }
    }
    fn make_top_bar_row1_space(&mut self) {
        if self.config.top_bar.row1.len() < 12 {
            return;
        }
        let movable = self
            .config
            .top_bar
            .row1
            .iter()
            .copied()
            .rev()
            .find(|module| *module != TopBarModule::Spacer);
        if let Some(module) = movable {
            self.config.top_bar.swap_module_row(module);
        }
    }
    fn widget(&self) -> &crate::config::Widget {
        let widgets = &self.config.dashboards[self.dashboard].widgets;
        &widgets[self
            .section
            .saturating_sub(SECTIONS.len())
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
            Field::PulseTicker => self.set_ticker_module_enabled(!self.config.ticker),
            _ => return false,
        }
        true
    }
    fn edit_value(&self, field: Field, value: String) -> String {
        match field {
            Field::Cities if self.section() == Section::Feeds => format_cities(&self.config.cities),
            Field::Cities if matches!(self.section(), Section::Widget(_)) => {
                format_cities(&self.widget().cities)
            }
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
            Field::AiSource => self.config.top_bar.ai_source.clone(),
            Field::AiCommand => self.config.top_bar.ai_command.clone(),
            _ => value,
        }
    }
    fn widget_mut(&mut self) -> &mut crate::config::Widget {
        let widgets = &mut self.config.dashboards[self.dashboard].widgets;
        let idx = self
            .section
            .saturating_sub(SECTIONS.len())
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
        let value = text.trim();
        if !self.apply_scalar_text(field, value)? {
            if self.section() == Section::Feeds {
                self.apply_feed_default(field, value)?;
            } else {
                self.apply_widget_text(field, value)?;
            }
        }
        self.config.validate()?;
        Ok(())
    }
    fn apply_scalar_text(&mut self, field: Field, value: &str) -> Result<bool, String> {
        if self.apply_dashboard_text(field, value)? {
            return Ok(true);
        }
        if self.apply_top_bar_text(field, value)? {
            return Ok(true);
        }
        self.apply_credential_text(field, value)
    }
    fn apply_dashboard_text(&mut self, field: Field, value: &str) -> Result<bool, String> {
        match field {
            Field::DashboardName => self.config.dashboards[self.dashboard].name = value.into(),
            Field::Fps => self.config.fps = parse_number(value, 1, 60, "FPS")?,
            Field::RotationSeconds => {
                self.config.rotation.seconds = parse_number(value, 1, 86400, "Rotation seconds")?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    fn apply_top_bar_text(&mut self, field: Field, value: &str) -> Result<bool, String> {
        match field {
            Field::AiRefresh => {
                self.config.top_bar.ai_refresh_secs = parse_number(value, 2, 300, "Usage refresh")?;
            }
            Field::AiSource => self.config.top_bar.ai_source = value.trim().into(),
            Field::AiCommand => {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    crate::ai_usage::split_command_args(trimmed)?;
                }
                self.config.top_bar.ai_command = trimmed.into();
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    fn apply_credential_text(&mut self, field: Field, value: &str) -> Result<bool, String> {
        match field {
            Field::FinnhubToken => self.credentials.finnhub_token = nonempty(value),
            Field::OpenSkyId => self.credentials.opensky_client_id = nonempty(value),
            Field::OpenSkySecret => self.credentials.opensky_client_secret = nonempty(value),
            _ => return Ok(false),
        }
        Ok(true)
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
            CoastalStation => self.widget_mut().coastal_station = nonempty(value),
            RiverStation => self.widget_mut().river_station = nonempty(value),
            WaveStation => self.widget_mut().wave_station = nonempty(value),
            StatusServices => {
                self.widget_mut().status_services = split_items(value);
            }
            ReleaseRepos => {
                self.widget_mut().release_repos = value
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_ascii_lowercase)
                    .collect();
            }
            _ => self.apply_refresh_text(field, value)?,
        }
        Ok(())
    }
    fn apply_feed_default(&mut self, field: Field, value: &str) -> Result<(), String> {
        // Follow global edits only for widgets still using the previous default.
        let config = &mut self.config;
        match field {
            Field::Symbols => update_default(
                config,
                split_items(value),
                |c| &mut c.symbols,
                |w| &mut w.symbols,
            ),
            Field::Cities => update_default(
                config,
                parse_cities(value)?,
                |c| &mut c.cities,
                |w| &mut w.cities,
            ),
            Field::Satellites => update_default(
                config,
                split_items(value),
                |c| &mut c.satellites,
                |w| &mut w.satellites,
            ),
            _ => {
                let (slot, seconds) = refresh_value(field, value)?;
                update_default(
                    config,
                    seconds,
                    |c| slot(&mut c.refresh),
                    |w| slot(&mut w.refresh),
                );
            }
        }
        Ok(())
    }
    fn apply_refresh_text(&mut self, field: Field, value: &str) -> Result<(), String> {
        if !REFRESH_FIELDS.iter().any(|entry| entry.0 == field) {
            return self.apply_probe_text(field, value);
        }
        let (slot, seconds) = refresh_value(field, value)?;
        *slot(&mut self.widget_mut().refresh) = seconds;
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
            Section::Widget(_) => self.widget_rows(&mut add),
            section if Self::is_primary_section(section) => self.primary_rows(section, &mut add),
            section => self.secondary_rows(section, &mut add),
        }
        rows
    }
    fn is_primary_section(section: Section) -> bool {
        matches!(
            section,
            Section::Home
                | Section::Slots
                | Section::Channels
                | Section::Feeds
                | Section::Dashboards
                | Section::Display
        )
    }
    fn primary_rows(&self, section: Section, add: &mut impl FnMut(Field, &str, String)) {
        match section {
            Section::Home => Self::home_rows(add),
            Section::Slots => self.slot_rows(add),
            Section::Channels => self.channel_rows(add),
            Section::Feeds => self.feed_rows(add),
            Section::Dashboards => self.dashboard_rows(add),
            Section::Display => self.display_rows(add),
            _ => {}
        }
    }
    fn secondary_rows(&self, section: Section, add: &mut impl FnMut(Field, &str, String)) {
        match section {
            Section::TopBar => self.top_bar_rows(add),
            Section::Rotation => self.rotation_rows(add),
            Section::Finnhub => self.finnhub_rows(add),
            Section::OpenSky => self.opensky_rows(add),
            _ => {}
        }
    }
    fn home_rows(add: &mut impl FnMut(Field, &str, String)) {
        for (i, (_, title)) in SECTIONS.iter().enumerate().skip(1) {
            add(Field::GoToSection(i), title, "Open →".into());
        }
    }
    fn slot_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
        let widgets = &self.config.dashboards[self.dashboard].widgets;
        let visible = self.effective_visible_slots();
        let mut enabled_no = 0usize;
        for (i, w) in widgets.iter().enumerate() {
            let disabled = self.config.is_channel_disabled(w.kind);
            if !disabled {
                enabled_no += 1;
            }
            let (label, value) = slot_row_display(
                w,
                disabled,
                visible.contains(&i),
                enabled_no,
                self.config.ascii,
            );
            add(Field::Slot(i), &label, value);
        }
        if widgets.len() < crate::config::MAX_DASHBOARD_WIDGETS {
            add(Field::AddSlot, "Add widget", "Open picker".into());
        }
    }
    fn effective_visible_slots(&self) -> Vec<usize> {
        if self.dashboard == self.origin_dashboard && !self.visible_slots.is_empty() {
            return self.visible_slots.clone();
        }
        let d = &self.config.dashboards[self.dashboard];
        let count = match d.layout {
            crate::layout::DeskLayout::Cinema => 1,
            crate::layout::DeskLayout::DualScope => 2,
            crate::layout::DeskLayout::ControlDesk | crate::layout::DeskLayout::CommandGrid => 6,
        };
        d.widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| !self.config.is_channel_disabled(w.kind))
            .map(|(i, _)| i)
            .take(count)
            .collect()
    }
    fn channel_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
        for &kind in crate::scenes::PANELS {
            let flag = if self.config.is_channel_disabled(kind) {
                "[OFF]"
            } else {
                "[ON]"
            };
            add(Field::Channel(kind), kind.title(), flag.into());
        }
    }
    fn feed_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
        add(
            Field::Symbols,
            "Symbols (CSV)",
            self.config.symbols.join(", "),
        );
        add(
            Field::Cities,
            "Cities (Name:lat:lon)",
            cities_preview(&self.config.cities, self.config.ascii),
        );
        add(
            Field::Satellites,
            "Satellites (CSV)",
            self.config.satellites.join(", "),
        );
        let mut refresh = self.config.refresh.clone();
        for &(field, label, _, slot) in REFRESH_FIELDS {
            add(field, label, slot(&mut refresh).to_string());
        }
    }
    fn display_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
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
        add(
            Field::GoToSection(section_index(Section::TopBar)),
            "Top Bar & Usage HUD →",
            "Open →".into(),
        );
    }
    fn rotation_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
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
    fn finnhub_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
        add(
            Field::FinnhubToken,
            "Token",
            masked(&self.credentials.finnhub_token),
        );
        add(Field::UseFinnhubEnv, "Use environment", String::new());
    }
    fn opensky_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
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
    fn top_bar_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
        let cfg = &self.config.top_bar;
        add(Field::TopBarStyle, "Bar style", cfg.style.name().into());
        add(Field::AiUsage, "Usage HUD", yes(cfg.ai_usage));
        add(
            Field::AiRefresh,
            "Usage refresh (s)",
            cfg.ai_refresh_secs.to_string(),
        );
        add(
            Field::AiSource,
            "Usage source JSON",
            if cfg.ai_source.is_empty() {
                "none".into()
            } else {
                cfg.ai_source.clone()
            },
        );
        add(
            Field::AiCommand,
            "Usage command",
            if cfg.ai_command.is_empty() {
                "none".into()
            } else {
                cfg.ai_command.clone()
            },
        );
        add(
            Field::Info,
            "Usage telemetry status",
            self.ai_status.clone(),
        );
        add(Field::ResetTopBar, "Reset top bar defaults", String::new());
        self.top_bar_module_rows(add);
    }
    fn top_bar_module_rows(&self, add: &mut impl FnMut(Field, &str, String)) {
        let cfg = &self.config.top_bar;
        for (row, prefix, tag_on) in [(&cfg.row1, "R1", "[ROW 1]"), (&cfg.row2, "R2", "[ROW 2]")] {
            for (index, module) in row.iter().copied().enumerate() {
                let label = format!("{prefix} #{} {}", index + 1, module.label());
                let active = module != TopBarModule::Spacer
                    && (module != TopBarModule::Ticker || self.config.ticker);
                let tag = if module == TopBarModule::Spacer {
                    "[SPACER]"
                } else if active {
                    tag_on
                } else {
                    "[OFF]"
                };
                add(Field::TopBarModule(module), &label, tag.into());
            }
        }
        for module in TopBarModule::ALL {
            if !cfg.has_module(module) {
                let label = format!("-- {}", module.label());
                add(Field::TopBarModule(module), &label, "[OFF]".into());
            }
        }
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
        add(
            Field::WidgetKind,
            "Widget type",
            format!("{}  ▸ Replace", w.kind.title()),
        );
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
                    cities_preview(&w.cities, self.config.ascii),
                );
                add(
                    Field::RefreshWeather,
                    "Refresh seconds",
                    w.refresh.weather.to_string(),
                );
                add(Field::Info, "Scope", "This Weather widget only".into());
            }
            Kind::AirQuality => {
                add(
                    Field::Cities,
                    "Cities (first three)",
                    cities_preview(&w.cities, self.config.ascii),
                );
                add(
                    Field::RefreshWeather,
                    "Refresh seconds",
                    w.refresh.weather.to_string(),
                );
                add(Field::Info, "Source", "Open-Meteo / CAMS model".into());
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
            Kind::Seismology => add(
                Field::RefreshSeismology,
                "Refresh seconds",
                w.refresh.seismology.to_string(),
            ),
            Kind::WeatherRadar => add(
                Field::RefreshRadar,
                "Refresh seconds",
                w.refresh.radar.to_string(),
            ),
            Kind::Solar => add(
                Field::RefreshSolar,
                "Refresh seconds",
                w.refresh.solar.to_string(),
            ),
            Kind::Coastal => add(
                Field::CoastalStation,
                "NOAA tide station ID",
                w.coastal_station
                    .as_deref()
                    .unwrap_or(crate::config::COASTAL_DEFAULT_STATION)
                    .into(),
            ),
            Kind::RiverGauge => add(
                Field::RiverStation,
                "USGS gauge station ID",
                w.river_station
                    .as_deref()
                    .unwrap_or(crate::config::RIVER_DEFAULT_STATION)
                    .into(),
            ),
            Kind::WaveWatch => add(
                Field::WaveStation,
                "NOAA buoy ID",
                w.wave_station
                    .as_deref()
                    .unwrap_or(crate::config::WAVE_DEFAULT_STATION)
                    .into(),
            ),
            Kind::StatusDeck => add(
                Field::StatusServices,
                "Service names (CSV)",
                crate::config::status_targets(&w.status_services)
                    .iter()
                    .map(|id| id.key())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Kind::ReleaseRadar => add(
                Field::ReleaseRepos,
                "GitHub, npm: or pypi: (CSV)",
                crate::config::release_repositories(&w.release_repos).join(", "),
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
    pub(crate) fn preview_palette(&self) -> crate::palette::Palette {
        self.config.theme.palette()
    }
    pub fn draw(&self, frame: &mut Frame<'_>) {
        let demo_ai = crate::ai_usage::demo_ai_usage(42, 90);
        self.draw_with_state(frame, crate::model::Mode::Demo, &demo_ai);
    }
    pub fn draw_with_state(
        &self,
        frame: &mut Frame<'_>,
        mode: crate::model::Mode,
        ai_usage: &crate::ai_usage::AiUsageState,
    ) {
        let inner = crate::commands::menu(frame, true, if self.dirty { "UNSAVED" } else { "" });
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
            self.draw_sections_rail(frame, Rect::new(body.x, body.y, rail, body.height), &titles);
        }
        let form = Rect::new(body.x + rail, body.y, body.width - rail, body.height);
        self.draw_form(
            frame,
            theme::inset(form, 1, 0),
            &titles[self.section],
            mode,
            ai_usage,
        );
        self.draw_footer(frame, inner, hint_rows);
        if let Some(chooser) = &self.chooser {
            self.draw_chooser(frame, chooser);
        }
        if let Some(prompt) = self.prompt {
            self.draw_prompt(frame, prompt);
        }
    }
    fn draw_sections_rail(&self, frame: &mut Frame<'_>, r: Rect, titles: &[String]) {
        let rail_focus = self.pane == SettingsPane::Sections;
        theme::fill(frame.buffer_mut(), r, BAR);
        let header = if rail_focus {
            "▸ SECTIONS"
        } else {
            "SECTIONS"
        };
        let header_style = if rail_focus { bold(MINT) } else { bold(MUTED) };
        write(
            frame.buffer_mut(),
            theme::inset(r, 1, 0),
            header,
            header_style,
        );
        let items: Vec<_> = titles
            .iter()
            .map(|t| ListItem::new(format!(" {t}")))
            .collect();
        let mut state = ListState::default().with_selected(Some(self.section));
        let hl = if rail_focus {
            theme::selected()
        } else {
            bold(TEAL).bg(BAR)
        };
        frame.render_stateful_widget(
            List::new(items).style(fg(TEXT).bg(BAR)).highlight_style(hl),
            Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(1)),
            &mut state,
        );
    }
    fn draw_footer(&self, frame: &mut Frame<'_>, inner: Rect, hint_rows: u16) {
        if hint_rows == 0 {
            return;
        }
        let (first, second) = self.footer_hints();
        write(
            frame.buffer_mut(),
            row(inner, inner.height - hint_rows),
            first,
            fg(TEAL),
        );
        write(
            frame.buffer_mut(),
            row(inner, inner.height - 1),
            second,
            fg(TEAL),
        );
    }
    fn footer_hints(&self) -> (&'static str, &'static str) {
        if self.chooser.is_some() {
            return (
                " ↑/↓ Select widget   Type to filter   Enter Apply",
                " Esc Cancel chooser",
            );
        }
        if self.editing.is_some() {
            return (
                " Type to edit   ←/→ Cursor   Enter Apply   Tab Next field",
                " Ctrl+A Select all   Esc Cancel edit   Ctrl+S Save",
            );
        }
        if self.pane == SettingsPane::Sections {
            return (
                " ↑/↓ or W/S Section   →/D/Enter Open fields   [/] Dashboard",
                " Tab Commands   Ctrl+S Save   Esc/G Close",
            );
        }
        match self.section() {
            Section::Slots => (
                " ↑/↓ Slot   Enter Add/Replace   Del Remove   Shift+↑/↓ Reorder",
                " ←/A/Esc Sections   [/] Dashboard   Ctrl+S Save   Tab Commands",
            ),
            Section::TopBar => (
                " ↑/↓ or W/S Item   Enter/Space Cycle R1/R2/Off   Shift+↑/↓ Reorder",
                " ←/A/Esc Sections   Ctrl+S Save   Tab Commands",
            ),
            _ => (
                " ↑/↓ or W/S Field   Enter/E/Space Activate   ←/A/Esc Sections",
                " [/] Dashboard   Ctrl+S Save   Tab Commands",
            ),
        }
    }
    fn section_titles(&self) -> Vec<String> {
        let mut labels: Vec<_> = SECTIONS
            .iter()
            .map(|(_, title)| title.to_string())
            .collect();
        if let Some(dashboard) = self.config.dashboards.get(self.dashboard) {
            let mut number = 0;
            for w in &dashboard.widgets {
                if self.config.is_channel_disabled(w.kind) {
                    labels.push(format!("-- {}", w.kind.title()));
                } else {
                    number += 1;
                    labels.push(format!("{number:>2} {}", w.kind.title()));
                }
            }
        }
        labels
    }
    fn draw_form(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        section: &str,
        mode: crate::model::Mode,
        ai_usage: &crate::ai_usage::AiUsageState,
    ) {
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
        let preview_rows = self.draw_top_bar_preview(frame, area, mode, ai_usage);
        let rows = self.rows();
        let error = self.form_error();
        let error_rows = u16::from(!error.is_empty()) * 2;
        let base_top: u16 = if area.height > 7 { 3 } else { 2 };
        let top = base_top.saturating_add(preview_rows);
        let visible = area.height.saturating_sub(top + error_rows) as usize;
        let offset = (self.field + 1).saturating_sub(visible);
        let fields_focus = self.pane == SettingsPane::Fields;
        for (i, field) in rows.iter().enumerate().skip(offset).take(visible) {
            self.draw_field(
                frame,
                row(area, top + (i - offset) as u16),
                field,
                fields_focus && i == self.field,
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
        } else if !self.info_note.is_empty() && area.height > top {
            let y = area.bottom().saturating_sub(1);
            write(
                frame.buffer_mut(),
                Rect::new(area.x, y, area.width, 1),
                &self.info_note,
                fg(MINT),
            );
        }
    }
    fn draw_top_bar_preview(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        mode: crate::model::Mode,
        ai_usage: &crate::ai_usage::AiUsageState,
    ) -> u16 {
        if self.section() != Section::TopBar || area.height < 12 {
            return 0;
        }
        let preview = Rect::new(
            area.x,
            area.y + 2,
            area.width,
            area.height.saturating_sub(2),
        );
        let pctx = crate::ui::top_bar::PreviewContext {
            term_area: frame.area(),
            config: &self.config,
            dashboard: self.dashboard,
            mode,
            ai_usage,
        };
        crate::ui::top_bar::render_preview(frame, preview, &pctx)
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
            self.draw_readonly_value(frame, value, field, active, style);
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
    fn draw_readonly_value(
        &self,
        frame: &mut Frame<'_>,
        value: Rect,
        field: &Row,
        active: bool,
        style: ratatui::style::Style,
    ) {
        let value_style = if active {
            style
        } else if field.field == Field::Info {
            fg(MUTED)
        } else {
            fg(TEAL)
        };
        if self.config.ascii {
            ascii_ellipsize(frame.buffer_mut(), value, &field.value, value_style);
        } else {
            theme::ellipsize(frame.buffer_mut(), value, &field.value, value_style);
        }
    }
    fn draw_chooser(&self, frame: &mut Frame<'_>, chooser: &KindChooser) {
        let area = frame.area();
        if area.width < 12 || area.height < 8 {
            return;
        }
        let tag = format!("SLOT {:02}", chooser.slot + 1);
        let title = if chooser.slot == self.config.dashboards[self.dashboard].widgets.len() {
            "ADD WIDGET"
        } else {
            "REPLACE WIDGET"
        };
        let inner = theme::dialog(frame, area, (78, 24), title, &tag);
        let inner = theme::inset(inner, 1, 0);
        if inner.height < 4 {
            return;
        }
        let search_row = row(inner, 0);
        theme::fill(frame.buffer_mut(), search_row, BAR);
        let prompt = if chooser.query.is_empty() {
            " / Type to filter widgets..."
        } else {
            " / "
        };
        write(frame.buffer_mut(), search_row, prompt, bold(MINT));
        if !chooser.query.is_empty() && search_row.width > 4 {
            let text_area = Rect::new(search_row.x + 3, search_row.y, search_row.width - 3, 1);
            write(
                frame.buffer_mut(),
                text_area,
                &format!("{}▏", chooser.query),
                fg(TEXT),
            );
        }
        let items = crate::ui::picker_items(&chooser.query);
        let list_h = inner.height.saturating_sub(3) as usize;
        let cursor = chooser.cursor.min(items.len().saturating_sub(1));
        let start = (cursor + 1).saturating_sub(list_h.max(1));
        for (idx, kind) in items.iter().enumerate().skip(start).take(list_h) {
            let y = inner.y + 2 + (idx - start) as u16;
            let line = Rect::new(inner.x, y, inner.width, 1);
            let active = idx == cursor;
            let style = if active { theme::selected() } else { fg(TEXT) };
            frame.buffer_mut().set_style(line, style);
            let mark = if active { "▸" } else { " " };
            let off = if self.config.is_channel_disabled(*kind) {
                "[OFF] "
            } else {
                ""
            };
            let text = format!("{mark} {:<20} {off}{}", kind.title(), kind.description());
            theme::ellipsize(frame.buffer_mut(), line, &text, style);
        }
        write(
            frame.buffer_mut(),
            row(inner, inner.height.saturating_sub(1)),
            "↑/↓ Select   Enter Replace   Esc Cancel",
            fg(TEAL),
        );
    }
    fn draw_prompt(&self, frame: &mut Frame<'_>, prompt: Prompt) {
        let area = frame.area();
        if area.width < 5 || area.height < 4 {
            return;
        }
        let (title, choices) = match prompt {
            Prompt::Exit | Prompt::Commands => {
                ("Unsaved changes", ["Save", "Discard", "Continue editing"])
            }
            Prompt::Delete => ("Delete dashboard?", ["Delete", "Cancel", ""]),
            Prompt::DeleteSlot(_) => ("Remove widget from this desk?", ["Remove", "Cancel", ""]),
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

fn slot_row_display(
    w: &crate::config::Widget,
    disabled: bool,
    visible: bool,
    enabled_no: usize,
    ascii: bool,
) -> (String, String) {
    let marker = match (disabled, visible, ascii) {
        (true, _, true) => "x",
        (true, _, false) => "⊘",
        (false, true, true) => "*",
        (false, true, false) => "●",
        (false, false, true) => "o",
        (false, false, false) => "○",
    };
    let prefix = if disabled {
        format!("-- {marker}")
    } else {
        format!("{enabled_no:02} {marker}")
    };
    let label = format!("{prefix} {}", w.kind.title());
    let base = match (disabled, visible) {
        (true, _) => "[OFF]",
        (false, true) => "VISIBLE  ▸ Replace",
        (false, false) => "off-page ▸ Replace",
    };
    let value = if !w.title.is_empty() && !disabled {
        format!("{} · {base}", w.title)
    } else {
        base.into()
    };
    (label, value)
}

fn update_default<T: PartialEq + Clone>(
    config: &mut Config,
    value: T,
    global: impl Fn(&mut Config) -> &mut T,
    local: impl Fn(&mut crate::config::Widget) -> &mut T,
) {
    let old = std::mem::replace(global(config), value.clone());
    for widget in config.dashboards.iter_mut().flat_map(|d| &mut d.widgets) {
        let current = local(widget);
        if *current == old {
            *current = value.clone();
        }
    }
}

type RefreshSlot = fn(&mut crate::config::Refresh) -> &mut u64;
const REFRESH_FIELDS: &[(Field, &str, u64, RefreshSlot)] = &[
    (Field::RefreshStocks, "Stocks (s)", 30, |r| &mut r.stocks),
    (Field::RefreshWeather, "Weather (s)", 900, |r| {
        &mut r.weather
    }),
    (Field::RefreshSatellites, "Satellites (s)", 21600, |r| {
        &mut r.satellites
    }),
    (Field::RefreshFlights, "Flights (s)", 120, |r| {
        &mut r.flights
    }),
    (Field::RefreshThreats, "Threats (s)", 900, |r| {
        &mut r.threats
    }),
    (Field::RefreshSolar, "Solar (s)", 300, |r| &mut r.solar),
    (Field::RefreshSeismology, "Seismology (s)", 1, |r| {
        &mut r.seismology
    }),
    (Field::RefreshRadar, "Radar (s)", 1, |r| &mut r.radar),
];

fn refresh_value(field: Field, value: &str) -> Result<(RefreshSlot, u64), String> {
    let &(_, label, min, slot) = REFRESH_FIELDS
        .iter()
        .find(|entry| entry.0 == field)
        .ok_or("Unknown refresh field")?;
    Ok((slot, parse_number(value, min, 86400, label)?))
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
fn cities_preview(cities: &[City], ascii: bool) -> String {
    let separator = if ascii { '|' } else { '·' };
    match cities {
        [] => "0 cities".into(),
        [city] => format!("1 city {separator} {}", city.name),
        _ => format!(
            "{} cities {separator} {}",
            cities.len(),
            cities
                .iter()
                .map(|city| city.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}
fn ascii_ellipsize(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    text: &str,
    style: ratatui::style::Style,
) {
    if area.is_empty() || Span::raw(text).width() <= usize::from(area.width) {
        write(buf, area, text, style);
        return;
    }
    let width = usize::from(area.width);
    if width < 4 {
        write(buf, area, &".".repeat(width), style);
        return;
    }
    write(
        buf,
        Rect {
            width: area.width - 3,
            ..area
        },
        text,
        style,
    );
    write(
        buf,
        Rect::new(area.right() - 3, area.y, 3, area.height),
        "...",
        style,
    );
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
    use ratatui::{Terminal, backend::TestBackend};

    fn settings(widget: Option<usize>) -> Settings {
        let mut config = Config::default();
        config.ensure_dashboards();
        Settings::new(&config, &SavedCredentials::default(), 0, widget)
    }
    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }
    fn backend_line(backend: &TestBackend, y: u16) -> String {
        let buffer = backend.buffer();
        let mut line = String::new();
        for x in 0..buffer.area.width {
            line.push_str(buffer[(x, y)].symbol());
        }
        line
    }
    fn render_lines(settings: &Settings) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|frame| settings.draw(frame)).unwrap();
        (0..terminal.backend().buffer().area.height)
            .map(|y| backend_line(terminal.backend(), y))
            .collect()
    }
    fn line_containing(lines: &[String], needle: &str) -> String {
        lines
            .iter()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("missing line containing {needle:?}"))
            .clone()
    }
    fn drawn_field(row: &Row, ascii: bool, width: u16) -> String {
        let mut settings = settings(None);
        settings.config.ascii = ascii;
        let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
        terminal
            .draw(|frame| settings.draw_field(frame, Rect::new(0, 0, width, 1), row, false))
            .unwrap();
        backend_line(terminal.backend(), 0)
    }
    #[test]
    fn channels_toggle_every_kind_and_keep_a_dashboard_visible() {
        let mut s = settings(None);
        s.key(key(KeyCode::Down));
        s.key(key(KeyCode::Right));
        assert_eq!(s.section(), Section::Channels);
        assert_eq!(s.rows().len(), crate::scenes::PANELS.len());
        for i in 0..s.rows().len() {
            s.field = i;
            s.key(key(KeyCode::Enter));
        }
        assert_eq!(
            s.config.disabled_channels.len(),
            crate::scenes::PANELS.len() - 1
        );
        s.field = s.rows().iter().position(|r| r.value == "[ON]").unwrap();
        s.key(key(KeyCode::Enter));
        assert!(s.error.contains("at least one"));
        s.field = 0;
        assert_eq!(s.rows()[0].value, "[OFF]");
        s.key(key(KeyCode::Char(' ')));
        assert_eq!(s.rows()[0].value, "[ON]");
    }

    #[test]
    fn feed_defaults_preserve_local_overrides() {
        let mut s = settings(None);
        s.section = section_index(Section::Feeds);
        s.pane = SettingsPane::Fields;
        s.config.dashboards[0].widgets[0].symbols = vec!["AMD".into()];
        s.set_text(Field::Symbols, "INTC").unwrap();
        s.set_text(Field::RefreshSeismology, "450").unwrap();
        s.set_text(Field::RefreshRadar, "950").unwrap();
        let (config, _) = s.candidate().unwrap();
        assert_eq!(config.symbols, ["INTC"]);
        let widgets = &config.dashboards[0].widgets;
        assert_eq!(widgets[0].symbols, ["AMD"]);
        assert_eq!(widgets[1].symbols, ["INTC"]);
        assert_eq!(widgets[2].refresh.radar, 950);
        assert_eq!(widgets[10].refresh.seismology, 450);
    }

    #[test]
    fn stages_widget_edits_independently() {
        let mut s = settings(Some(0));
        s.key(key(KeyCode::Down));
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
        s.field = s
            .rows()
            .iter()
            .position(|row| row.field == Field::Speed)
            .unwrap();
        s.key(key(KeyCode::Enter));
        s.editing = Some((Field::Speed, "99".into()));
        s.key(key(KeyCode::Enter));
        assert!(s.error.contains("animation speed"));
        assert_eq!(s.widget().speed, 1.0);
    }
    #[test]
    fn duplicate_uses_new_ids_and_delete_confirms() {
        let mut s = settings(None);
        s.section = section_index(Section::Dashboards);
        s.pane = SettingsPane::Fields;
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
        s.section = section_index(Section::Finnhub);
        s.pane = SettingsPane::Fields;
        s.credentials.finnhub_token = Some("sensitive-token".into());
        assert!(!s.rows()[0].value.contains("sensitive-token"));
        s.field = 1;
        s.key(key(KeyCode::Enter));
        assert!(s.credentials.finnhub_token.is_none());
    }
    #[test]
    fn escape_with_edits_offers_three_choices() {
        let mut s = settings(None);
        s.section = section_index(Section::Rotation);
        s.pane = SettingsPane::Fields;
        s.key(key(KeyCode::Enter));
        s.key(key(KeyCode::Esc));
        assert_eq!(s.pane, SettingsPane::Sections);
        assert_eq!(s.prompt, None);
        s.key(key(KeyCode::Esc));
        assert_eq!(s.prompt, Some(Prompt::Exit));
        s.prompt_choice = 1;
        assert_eq!(s.key(key(KeyCode::Enter)), SettingsAction::Close);
    }
    #[test]
    fn escape_from_inline_edit_discards_draft_cleanly_and_exit_prompts_after_commit() {
        let mut s = settings(Some(0));
        s.key(key(KeyCode::Down));
        s.key(key(KeyCode::Enter));
        s.paste("Draft title");
        s.key(key(KeyCode::Esc));
        assert_eq!(s.prompt, None);
        assert!(s.editing.is_none());
        assert!(!s.is_dirty());
        assert_eq!(s.widget().title, "");

        s.key(key(KeyCode::Enter));
        s.paste("Committed title");
        s.key(key(KeyCode::Enter));
        assert!(s.is_dirty());
        s.key(key(KeyCode::Esc));
        assert_eq!(s.pane, SettingsPane::Sections);
        s.key(key(KeyCode::Esc));
        assert_eq!(s.prompt, Some(Prompt::Exit));
        s.prompt_choice = 0;
        assert_eq!(s.key(key(KeyCode::Enter)), SettingsAction::SaveAndClose);
        assert_eq!(
            s.candidate().unwrap().0.dashboards[0].widgets[0].title,
            "Committed title"
        );
    }
    #[test]
    fn escape_from_credential_edit_discards_without_staging() {
        let mut s = settings(None);
        s.section = section_index(Section::Finnhub);
        s.pane = SettingsPane::Fields;
        s.key(key(KeyCode::Enter));
        s.paste("private-token");
        s.key(key(KeyCode::Esc));
        assert!(s.editing.is_none());
        assert_eq!(s.prompt, None);
        assert!(s.credentials.finnhub_token.is_none());
        assert!(!s.is_dirty());
        s.key(key(KeyCode::Esc));
        assert_eq!(s.key(key(KeyCode::Esc)), SettingsAction::Close);
    }
    #[test]
    fn tab_commits_and_moves_only_after_valid_edit() {
        let mut s = settings(None);
        s.section = section_index(Section::Display);
        s.pane = SettingsPane::Fields;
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
        s.key(key(KeyCode::Up));
        assert_eq!(s.field, 0);
    }
    #[test]
    fn editing_uses_unicode_character_positions() {
        let mut s = settings(Some(0));
        s.key(key(KeyCode::Down));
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
        assert_eq!(s.section, section_index(Section::OpenSky));
    }
    #[test]
    fn dashboard_limit_error_remains_visible() {
        let mut s = settings(None);
        s.section = section_index(Section::Dashboards);
        s.pane = SettingsPane::Fields;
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
        s.section = section_index(Section::Rotation);
        s.pane = SettingsPane::Fields;
        s.key(key(KeyCode::Down));
        s.key(key(KeyCode::Enter));
        s.editing = Some((Field::RotationSeconds, "20".into()));
        s.key(key(KeyCode::Enter));
        s.key(key(KeyCode::Esc));
        s.key(key(KeyCode::Esc));
        s.prompt_choice = 0;
        assert_eq!(s.key(key(KeyCode::Enter)), SettingsAction::SaveAndClose);
        assert!(s.is_dirty());
        s.error = "disk full".into(); // Caller reports a failed persistence attempt.
        assert!(s.is_dirty());
        assert_eq!(s.candidate().unwrap().0.rotation.seconds, 20);
    }
    #[test]
    fn river_widget_keeps_leading_zeros_in_gauge_id() {
        let mut s = settings(Some(4));
        s.config.dashboards[0].widgets[4].kind = Kind::RiverGauge;
        assert!(
            s.rows()
                .iter()
                .any(|r| r.field == Field::RiverStation && r.value == "01646500")
        );
        s.set_text(Field::RiverStation, "01491000").unwrap();
        assert!(s.set_text(Field::RiverStation, "0149&000").is_err());
        assert_eq!(s.widget().river_station.as_deref(), Some("01491000"));
    }

    #[test]
    fn wave_station_accepts_a_five_digit_buoy_only() {
        let mut s = settings(Some(4));
        s.config.dashboards[0].widgets[4].kind = Kind::WaveWatch;
        assert!(
            s.rows()
                .iter()
                .any(|row| row.field == Field::WaveStation && row.value == "46026")
        );
        s.set_text(Field::WaveStation, "44013").unwrap();
        assert!(s.set_text(Field::WaveStation, "440/3").is_err());
        assert_eq!(s.widget().wave_station.as_deref(), Some("44013"));
    }

    #[test]
    fn coastal_widget_station_accepts_only_noaa_ids() {
        let mut s = settings(Some(4));
        s.config.dashboards[0].widgets[4].kind = Kind::Coastal;
        assert!(
            s.rows()
                .iter()
                .any(|r| r.field == Field::CoastalStation && r.value == "9414290")
        );
        s.set_text(Field::CoastalStation, "8518750").unwrap();
        assert!(s.set_text(Field::CoastalStation, "8518&50").is_err());
        assert_eq!(s.widget().coastal_station.as_deref(), Some("8518750"));
        s.set_text(Field::CoastalStation, "").unwrap();
        assert_eq!(s.widget().coastal_station, None);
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
    fn read_only_values_are_ellipsized_in_unicode_and_ascii() {
        let row = Row {
            field: Field::Title,
            label: "Label".into(),
            value: "abcdefghijklmnopqrstuvwxyz".into(),
        };
        let unicode = drawn_field(&row, false, 30);
        assert_eq!(
            unicode.chars().skip(12).take(18).collect::<String>(),
            "abcdefghijklmnopq…"
        );
        let ascii = drawn_field(&row, true, 30);
        assert_eq!(
            ascii.chars().skip(12).take(18).collect::<String>(),
            "abcdefghijklmno..."
        );
        let narrow = drawn_field(&row, true, 10);
        assert_eq!(narrow.chars().skip(8).take(2).collect::<String>(), "..");
    }

    #[test]
    fn info_values_use_muted_inactive_and_selected_active_styles() {
        let settings = settings(None);
        let row = Row {
            field: Field::Info,
            label: "Scope".into(),
            value: "This Weather widget only".into(),
        };
        let mut inactive = Terminal::new(TestBackend::new(56, 1)).unwrap();
        inactive
            .draw(|frame| settings.draw_field(frame, Rect::new(0, 0, 56, 1), &row, false))
            .unwrap();
        assert_eq!(inactive.backend().buffer()[(22, 0)].fg, MUTED);

        let mut active = Terminal::new(TestBackend::new(56, 1)).unwrap();
        active
            .draw(|frame| settings.draw_field(frame, Rect::new(0, 0, 56, 1), &row, true))
            .unwrap();
        let cell = &active.backend().buffer()[(22, 0)];
        assert_eq!(cell.fg, BASE);
        assert_eq!(cell.bg, MINT);
    }

    #[test]
    fn cities_preview_handles_empty_single_and_multiple_cities() {
        assert_eq!(cities_preview(&[], false), "0 cities");
        let one = parse_cities("Paris:48.85:2.35").unwrap();
        assert_eq!(cities_preview(&one, false), "1 city · Paris");
        assert_eq!(cities_preview(&one, true), "1 city | Paris");
        let many = parse_cities("Alpha:1:2; Beta:3:4").unwrap();
        assert_eq!(cities_preview(&many, false), "2 cities · Alpha, Beta");
        assert_eq!(cities_preview(&many, true), "2 cities | Alpha, Beta");
    }

    #[test]
    fn weather_cities_preview_counts_and_editor_reopens_raw_value() {
        for ascii in [false, true] {
            let mut settings = settings(Some(1));
            settings.config.ascii = ascii;
            let separator = if ascii { '|' } else { '·' };
            let ellipsis = if ascii { "..." } else { "…" };
            settings.field = settings
                .rows()
                .iter()
                .position(|row| row.field == Field::Cities)
                .unwrap();

            let before = line_containing(&render_lines(&settings), "cities");
            let three = format!("3 cities {separator}");
            assert!(before.contains(three.as_str()));
            assert!(before.contains(ellipsis));

            settings.key(key(KeyCode::Enter));
            let raw_three = settings.editing.as_ref().unwrap().1.clone();
            assert_eq!(raw_three, format_cities(&settings.widget().cities));
            settings.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
            let raw_four = format!("{raw_three}; Arkhangelsk:64.54:40.54");
            settings.paste(&raw_four);
            settings.key(key(KeyCode::Enter));
            assert!(settings.editing.is_none());

            let after = line_containing(&render_lines(&settings), "cities");
            let four = format!("4 cities {separator}");
            assert!(after.contains(four.as_str()));
            assert!(after.contains(ellipsis));
            assert_ne!(before, after);

            settings.key(key(KeyCode::Enter));
            assert_eq!(settings.editing.as_ref().unwrap().1, raw_four);
        }
    }

    #[test]
    fn weather_scope_and_independent_dashboard_city_counts_fit_80_columns() {
        let mut settings = settings(Some(1));
        let raw_four = format!(
            "{}; Arkhangelsk:64.54:40.54",
            format_cities(&settings.widget().cities)
        );
        settings.set_text(Field::Cities, &raw_four).unwrap();
        settings.add_dashboard();
        assert_eq!(settings.config.dashboards[1].name, "Dashboard 2");

        let second_lines = render_lines(&settings);
        assert!(second_lines.iter().any(|line| line.contains("Dashboard 2")));
        let second_cities = line_containing(&second_lines, "cities");
        assert!(second_cities.contains("3 cities"));
        assert!(!second_cities.contains("4 cities"));
        let second_scope = line_containing(&second_lines, "Scope");
        assert!(second_scope.contains("This Weather widget only"));
        assert!(!second_scope.contains('…'));

        settings.dashboard = 0;
        let control_lines = render_lines(&settings);
        assert!(
            control_lines
                .iter()
                .any(|line| line.contains("Control wall"))
        );
        let control_cities = line_containing(&control_lines, "cities");
        assert!(control_cities.contains("4 cities"));
        assert!(!control_cities.contains("3 cities"));
        let control_scope = line_containing(&control_lines, "Scope");
        assert!(control_scope.contains("This Weather widget only"));
        assert!(!control_scope.contains('…'));
    }

    #[test]
    fn feeds_cities_show_preview_and_edit_raw_coordinates() {
        let mut settings = settings(None);
        settings.section = section_index(Section::Feeds);
        settings.pane = SettingsPane::Fields;
        let index = settings
            .rows()
            .iter()
            .position(|row| row.field == Field::Cities)
            .unwrap();
        assert_eq!(
            settings.rows()[index].value,
            cities_preview(&settings.config.cities, settings.config.ascii)
        );
        settings.field = index;
        settings.key(key(KeyCode::Enter));
        assert_eq!(
            settings.editing.as_ref().unwrap().1,
            format_cities(&settings.config.cities)
        );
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
        s.section = section_index(Section::Finnhub);
        assert_eq!(s.form_error(), "");
        s.section = section_index(Section::OpenSky);
        assert!(s.form_error().contains("OpenSky"));
    }

    fn top_bar_module_index(settings: &Settings, module: TopBarModule) -> usize {
        settings
            .rows()
            .iter()
            .position(|row| row.field == Field::TopBarModule(module))
            .unwrap()
    }

    #[test]
    fn top_bar_section_link_rows_status_and_source_editor() {
        let mut s = settings(None);
        let top_bar_idx = section_index(Section::TopBar);
        assert_eq!(SECTIONS[top_bar_idx], (Section::TopBar, "Top Bar"));
        s.section = section_index(Section::Display);
        s.pane = SettingsPane::Fields;
        let link = s
            .rows()
            .iter()
            .position(|row| row.field == Field::GoToSection(top_bar_idx))
            .unwrap();
        assert_eq!(s.rows()[link].label, "Top Bar & Usage HUD →");
        s.field = link;
        s.key(key(KeyCode::Enter));
        assert_eq!(s.section, top_bar_idx);

        s.ai_status = "LIVE · usage.json (3s ago)".into();
        let rows = s.rows();
        for label in [
            "Bar style",
            "Usage HUD",
            "Usage refresh (s)",
            "Usage source JSON",
            "Usage command",
            "Usage telemetry status",
            "Reset top bar defaults",
        ] {
            assert!(rows.iter().any(|row| row.label == label), "missing {label}");
        }
        assert_eq!(rows[3].value, "none");
        assert_eq!(rows[4].value, "none");
        assert_eq!(rows[5].value, s.ai_status);
        assert!(rows.iter().any(|row| row.label.starts_with("R1 #1 ")));
        assert!(rows.iter().any(|row| row.label.starts_with("R2 #1 ")));

        s.field = 3;
        s.key(key(KeyCode::Enter));
        assert_eq!(s.editing.as_ref().unwrap().1, "");
        s.paste("telemetry/usage.json");
        s.key(key(KeyCode::Enter));
        assert_eq!(s.config.top_bar.ai_source, "telemetry/usage.json");

        s.field = 4;
        s.key(key(KeyCode::Enter));
        s.paste("python3 ~/bin/my-usage.py --json");
        s.key(key(KeyCode::Enter));
        assert_eq!(
            s.config.top_bar.ai_command,
            "python3 ~/bin/my-usage.py --json"
        );
    }

    #[test]
    fn top_bar_refresh_edit_is_bounded() {
        let mut s = settings(None);
        s.show_top_bar();
        s.field = 2;
        s.key(key(KeyCode::Enter));
        s.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        s.paste("1");
        s.key(key(KeyCode::Enter));
        assert!(s.editing.is_some());
        assert!(s.error.contains("Usage refresh"));
        assert_eq!(s.config.top_bar.ai_refresh_secs, 5);
        s.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        s.paste("30");
        s.key(key(KeyCode::Enter));
        assert!(s.editing.is_none());
        assert_eq!(s.config.top_bar.ai_refresh_secs, 30);
    }

    #[test]
    fn top_bar_modules_reorder_swap_toggle_reset_and_track_selection() {
        let mut s = settings(None);
        s.show_top_bar();
        s.field = top_bar_module_index(&s, TopBarModule::Clock);
        let before = s
            .config
            .top_bar
            .row1
            .iter()
            .position(|module| *module == TopBarModule::Clock)
            .unwrap();
        s.key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        let after = s
            .config
            .top_bar
            .row1
            .iter()
            .position(|module| *module == TopBarModule::Clock)
            .unwrap();
        assert_eq!(after, before - 1);
        assert_eq!(
            s.rows()[s.field].field,
            Field::TopBarModule(TopBarModule::Clock)
        );

        s.key(key(KeyCode::Enter));
        assert_eq!(s.config.top_bar.row_of(TopBarModule::Clock), Some(1));
        assert_eq!(
            s.rows()[s.field].field,
            Field::TopBarModule(TopBarModule::Clock)
        );
        s.key(key(KeyCode::Enter));
        assert!(!s.config.top_bar.has_module(TopBarModule::Clock));
        assert_eq!(
            s.rows()[s.field].field,
            Field::TopBarModule(TopBarModule::Clock)
        );

        s.field = s
            .rows()
            .iter()
            .position(|row| row.field == Field::ResetTopBar)
            .unwrap();
        s.key(key(KeyCode::Enter));
        assert_eq!(
            s.config.top_bar.row1,
            crate::config::TopBarConfig::default().row1
        );
        assert_eq!(
            s.config.top_bar.row2,
            crate::config::TopBarConfig::default().row2
        );
        assert_eq!(s.config.top_bar.style, crate::config::TopBarStyle::Auto);
    }

    #[test]
    fn top_bar_ticker_syncs_and_spacer_moves_without_toggling() {
        let mut s = settings(None);
        s.show_top_bar();
        s.field = top_bar_module_index(&s, TopBarModule::Ticker);
        // Row 1 -> Row 2 (still enabled) -> Off -> Row 1.
        s.key(key(KeyCode::Enter));
        assert_eq!(s.config.top_bar.row_of(TopBarModule::Ticker), Some(1));
        assert!(s.config.ticker);
        s.key(key(KeyCode::Enter));
        assert!(!s.config.top_bar.has_module(TopBarModule::Ticker));
        assert!(!s.config.ticker);
        s.key(key(KeyCode::Char(' ')));
        assert!(s.config.top_bar.row1.contains(&TopBarModule::Ticker));
        assert!(s.config.ticker);

        s.field = top_bar_module_index(&s, TopBarModule::Spacer);
        let before = s
            .config
            .top_bar
            .row1
            .iter()
            .position(|module| *module == TopBarModule::Spacer)
            .unwrap();
        s.key(key(KeyCode::Enter));
        assert_eq!(
            s.config
                .top_bar
                .row1
                .iter()
                .position(|module| *module == TopBarModule::Spacer),
            Some(before)
        );
        s.key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(
            s.config
                .top_bar
                .row1
                .iter()
                .position(|module| *module == TopBarModule::Spacer),
            Some(before - 1)
        );
        assert_eq!(
            s.rows()[s.field].field,
            Field::TopBarModule(TopBarModule::Spacer)
        );

        s.field = s
            .rows()
            .iter()
            .position(|row| {
                row.field == Field::TopBarModule(TopBarModule::Spacer)
                    && row.label.starts_with("R2 #")
            })
            .unwrap();
        let row1_before = s
            .config
            .top_bar
            .row1
            .iter()
            .position(|module| *module == TopBarModule::Spacer)
            .unwrap();
        let row2_before = s
            .config
            .top_bar
            .row2
            .iter()
            .position(|module| *module == TopBarModule::Spacer)
            .unwrap();
        s.key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(
            s.config
                .top_bar
                .row1
                .iter()
                .position(|module| *module == TopBarModule::Spacer),
            Some(row1_before)
        );
        assert_eq!(
            s.config
                .top_bar
                .row2
                .iter()
                .position(|module| *module == TopBarModule::Spacer),
            Some(row2_before - 1)
        );
        assert!(s.rows()[s.field].label.starts_with("R2 #"));
    }

    #[test]
    fn display_ticker_toggle_syncs_top_bar_module_and_reset() {
        let mut s = settings(None);
        s.config.top_bar.toggle_module(TopBarModule::Ticker);
        s.config.ticker = false;
        s.section = section_index(Section::Display);
        s.pane = SettingsPane::Fields;
        s.field = s
            .rows()
            .iter()
            .position(|row| row.field == Field::PulseTicker)
            .unwrap();
        s.key(key(KeyCode::Enter));
        assert!(s.config.ticker);
        assert!(s.config.top_bar.row1.contains(&TopBarModule::Ticker));
        s.key(key(KeyCode::Enter));
        assert!(!s.config.ticker);
        assert!(!s.config.top_bar.has_module(TopBarModule::Ticker));

        // ResetTopBar restores both default row1 placement and config.ticker = true.
        s.show_top_bar();
        s.field = s
            .rows()
            .iter()
            .position(|row| row.field == Field::ResetTopBar)
            .unwrap();
        s.key(key(KeyCode::Enter));
        assert!(s.config.ticker);
        assert!(s.config.top_bar.row1.contains(&TopBarModule::Ticker));
    }

    #[test]
    fn top_bar_footer_hints_include_reorder_controls() {
        let mut s = settings(None);
        s.show_top_bar();
        let lines = render_lines(&s);
        assert!(lines.iter().any(|line| line.contains("Cycle R1/R2/Off")));
        assert!(lines.iter().any(|line| line.contains("Shift+")));
    }

    #[test]
    fn visible_widgets_section_lists_markers_replaces_and_reorders_slots() {
        let mut config = Config::default();
        config.ensure_dashboards();
        config.set_channel_disabled(Kind::Plasma, true);
        let mut s = Settings::new_with_visible(
            &config,
            &SavedCredentials::default(),
            0,
            None,
            vec![0, 1, 2, 3, 4, 5],
        );
        assert_eq!(s.section(), Section::Slots);
        assert_eq!(s.pane, SettingsPane::Sections);
        // Enter Fields pane via Right arrow.
        s.key(key(KeyCode::Right));
        assert_eq!(s.pane, SettingsPane::Fields);
        let rows = s.rows();
        assert!(rows[0].label.starts_with("01 ●"));
        assert!(rows[6].label.starts_with("07 ○"));

        // Move down to slot 1 with Down / 's', replace via chooser with disabled Plasma.
        let slot1_id = s.config.dashboards[0].widgets[1].id.clone();
        s.key(key(KeyCode::Down));
        assert_eq!(s.field, 1);
        s.key(key(KeyCode::Enter));
        assert!(s.chooser.is_some());
        s.paste("plasma");
        s.key(key(KeyCode::Enter));
        assert!(s.chooser.is_none());
        assert_eq!(s.config.dashboards[0].widgets[1].kind, Kind::Plasma);
        assert_eq!(s.config.dashboards[0].widgets[1].id, slot1_id);
        assert!(!s.config.is_channel_disabled(Kind::Plasma));
        assert!(s.info_note.contains(Kind::Plasma.title()));
        assert!(s.info_note.starts_with("Enabled "));

        // Shift+Up reorders slot 1 into slot 0, preserving its ID and kind.
        s.key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(s.field, 0);
        assert_eq!(s.config.dashboards[0].widgets[0].kind, Kind::Plasma);
        assert_eq!(s.config.dashboards[0].widgets[0].id, slot1_id);

        // Caps-Lock 'S' navigates without reordering slots.
        s.key(KeyEvent::new(KeyCode::Char('S'), KeyModifiers::SHIFT));
        assert_eq!(s.field, 1);
        assert_eq!(s.config.dashboards[0].widgets[0].id, slot1_id);
    }

    #[test]
    fn add_and_remove_slots_stays_staged_and_preserves_survivors() {
        let mut config = Config::default();
        config.ensure_dashboards();
        config.dashboards[0].widgets.truncate(1);
        let survivor = config.dashboards[0].widgets[0].id.clone();
        let mut s =
            Settings::new_with_visible(&config, &SavedCredentials::default(), 0, None, vec![0]);
        s.key(key(KeyCode::Right));
        s.key(key(KeyCode::Delete));
        assert!(s.prompt.is_none());
        assert!(s.error.contains("at least one"));
        s.key(key(KeyCode::Down));
        assert_eq!(s.rows()[s.field].field, Field::AddSlot);
        s.key(key(KeyCode::Enter));
        assert!(s.chooser.is_some());
        s.key(key(KeyCode::Esc));
        assert!(!s.is_dirty());
        s.key(key(KeyCode::Enter));
        s.paste("yield curve");
        s.key(key(KeyCode::Enter));
        assert_eq!(s.config.dashboards[0].widgets.len(), 2);
        assert_eq!(s.config.dashboards[0].widgets[1].kind, Kind::YieldCurve);
        assert_ne!(s.config.dashboards[0].widgets[1].id, survivor);
        assert!(s.is_dirty());
        assert_eq!(config.dashboards[0].widgets.len(), 1);
        s.key(key(KeyCode::Delete));
        assert_eq!(s.prompt, Some(Prompt::DeleteSlot(1)));
        s.key(key(KeyCode::Enter)); // Cancel is the default.
        assert_eq!(s.config.dashboards[0].widgets.len(), 2);
        s.key(key(KeyCode::Delete));
        s.key(key(KeyCode::Left));
        s.key(key(KeyCode::Enter));
        assert_eq!(s.config.dashboards[0].widgets.len(), 1);
        assert_eq!(s.config.dashboards[0].widgets[0].id, survivor);
        assert!(s.candidate().is_ok());
    }

    #[test]
    fn widget_section_row_zero_replaces_widget_kind_and_left_returns_to_sections() {
        let mut s = settings(Some(2));
        assert_eq!(s.pane, SettingsPane::Fields);
        assert_eq!(s.rows()[0].field, Field::WidgetKind);
        let id = s.config.dashboards[0].widgets[2].id.clone();
        s.key(key(KeyCode::Char('r')));
        assert!(s.chooser.is_some());
        s.paste("opsec");
        s.key(key(KeyCode::Enter));
        assert_eq!(s.config.dashboards[0].widgets[2].kind, Kind::Opsec);
        assert_eq!(s.config.dashboards[0].widgets[2].id, id);
        s.key(key(KeyCode::Left));
        assert_eq!(s.pane, SettingsPane::Sections);
    }
}
