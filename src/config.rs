use crate::{layout::DeskLayout, model::Mode, palette::ThemeId, probe::ProbeSpec};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub const MAX_DASHBOARD_WIDGETS: usize = 24;
pub(crate) const COASTAL_DEFAULT_STATION: &str = "9414290";
pub(crate) const RELEASE_MAX_REPOS: usize = 12;
pub(crate) const RELEASE_DEFAULT_REPOS: [&str; 9] = [
    "masterhej/cybercenter",
    "masterhej/stratacat",
    "masterhej/whodis",
    "masterhej/aeris",
    "masterhej/cybermaps",
    "masterhej/cybersnapper",
    "masterhej/todobench",
    "masterhej/pixel-gallery-redirect",
    "masterhej/openairshipscom",
];

pub(crate) fn valid_release_repo(value: &str) -> bool {
    let Some((owner, repo)) = value.trim().split_once('/') else {
        return false;
    };
    !owner.is_empty()
        && owner.len() <= 39
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !repo.is_empty()
        && repo.len() <= 100
        && !matches!(repo, "." | "..")
        && repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Registry targets are explicit so an npm package never shadows a GitHub slug.
pub(crate) fn npm_release_name(value: &str) -> Option<&str> {
    let name = value.trim().strip_prefix("npm:")?;
    let valid_segment = |segment: &str| {
        !segment.is_empty()
            && segment.as_bytes()[0].is_ascii_alphanumeric()
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    if name.len() > 120 {
        return None;
    }
    if let Some(scope) = name.strip_prefix('@') {
        let (org, package) = scope.split_once('/')?;
        (valid_segment(org) && valid_segment(package)).then_some(name)
    } else {
        valid_segment(name).then_some(name)
    }
}

pub(crate) fn pypi_release_name(value: &str) -> Option<&str> {
    let name = value.trim().strip_prefix("pypi:")?;
    (name.len() <= 120
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')))
    .then_some(name)
}

fn canonical_pypi_name(name: &str) -> String {
    let mut name_out = String::with_capacity(name.len());
    for b in name.bytes() {
        if matches!(b, b'.' | b'_' | b'-') {
            if !name_out.ends_with('-') {
                name_out.push('-');
            }
        } else {
            name_out.push(b.to_ascii_lowercase().into());
        }
    }
    name_out
}

fn valid_release_target(value: &str) -> bool {
    valid_release_repo(value)
        || npm_release_name(value).is_some()
        || pypi_release_name(value).is_some()
}

pub(crate) fn release_repositories(configured: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for repo in configured.iter().filter(|s| valid_release_target(s)) {
        let repo = if let Some(package) = pypi_release_name(repo) {
            format!("pypi:{}", canonical_pypi_name(package))
        } else {
            repo.trim().to_ascii_lowercase()
        };
        if !out.contains(&repo) {
            out.push(repo);
        }
        if out.len() == RELEASE_MAX_REPOS {
            break;
        }
    }
    if out.is_empty() {
        out.extend(RELEASE_DEFAULT_REPOS.map(str::to_owned));
    }
    out
}

pub(crate) fn status_targets(configured: &[String]) -> Vec<crate::model::ServiceId> {
    use crate::model::ServiceId;
    let mut ids = Vec::new();
    for id in configured.iter().filter_map(|s| ServiceId::parse(s)) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        ids.extend(ServiceId::DEFAULT);
    }
    ids
}

pub(crate) const WAVE_DEFAULT_STATION: &str = "46026";

pub(crate) fn valid_wave_station(id: &str) -> bool {
    let id = id.trim();
    id.len() == 5 && id.bytes().all(|b| b.is_ascii_digit())
}

pub(crate) const RIVER_DEFAULT_STATION: &str = "01646500";

pub(crate) fn valid_river_station(id: &str) -> bool {
    (8..=15).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    pub dashboards: Vec<Dashboard>,
    pub rotation: Rotation,
    pub fps: u64,
    pub ascii: bool,
    pub symbols: Vec<String>,
    pub cities: Vec<City>,
    pub satellites: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coastal_station: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub river_station: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wave_station: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub release_repos: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status_services: Vec<String>,
    pub enabled: Vec<String>,
    pub animation: bool,
    pub reduced_color: bool,
    pub theme: ThemeId,
    pub crt_scanlines: bool,
    #[serde(default = "default_true")]
    pub fx_transitions: bool,
    #[serde(default = "default_true")]
    pub audio_reactive: bool,
    #[serde(default = "default_true")]
    pub ticker: bool,
    #[serde(default, skip_serializing_if = "TopBarConfig::is_default")]
    pub top_bar: TopBarConfig,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_channels: Vec<String>,
    pub refresh: Refresh,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct City {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Refresh {
    pub stocks: u64,
    pub satellites: u64,
    pub flights: u64,
    pub weather: u64,
    pub threats: u64,
    pub solar: u64,
    #[serde(default = "default_seismology_refresh")]
    pub seismology: u64,
    #[serde(default = "default_radar_refresh")]
    pub radar: u64,
}

fn default_seismology_refresh() -> u64 {
    300
}

fn default_radar_refresh() -> u64 {
    600
}

impl Default for Refresh {
    fn default() -> Self {
        Self {
            stocks: 30,
            satellites: 21600,
            flights: 120,
            weather: 900,
            threats: 900,
            solar: 300,
            seismology: 300,
            radar: 600,
        }
    }
}
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 2,
            dashboards: vec![],
            rotation: Rotation::default(),
            fps: 30,
            ascii: false,
            symbols: [
                "AAPL", "MSFT", "NVDA", "GOOGL", "AMZN", "META", "TSLA", "SPY",
            ]
            .map(String::from)
            .to_vec(),
            cities: vec![
                City {
                    name: "San Francisco".into(),
                    lat: 37.77,
                    lon: -122.42,
                },
                City {
                    name: "London".into(),
                    lat: 51.51,
                    lon: -0.13,
                },
                City {
                    name: "Tokyo".into(),
                    lat: 35.68,
                    lon: 139.69,
                },
            ],
            satellites: vec![],
            coastal_station: None,
            river_station: None,
            wave_station: None,
            release_repos: Vec::new(),
            status_services: Vec::new(),
            enabled: vec![],
            animation: true,
            reduced_color: false,
            theme: ThemeId::default(),
            crt_scanlines: false,
            fx_transitions: true,
            audio_reactive: true,
            ticker: true,
            top_bar: TopBarConfig::default(),
            disabled_channels: vec![],
            refresh: Refresh::default(),
        }
    }
}

#[derive(Debug)]
pub struct Options {
    pub fps_explicit: bool,
    pub mode: Mode,
    pub config: Option<PathBuf>,
    pub fps: u64,
    pub seed: u64,
    pub ascii: bool,
    pub theme: Option<ThemeId>,
    pub layout: Option<DeskLayout>,
    pub help: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            fps_explicit: false,
            mode: Mode::Default,
            config: None,
            fps: 30,
            seed: 0xC1B3,
            ascii: false,
            theme: None,
            layout: None,
            help: false,
        }
    }
}

impl Options {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            options.argument(&arg, &mut args)?;
        }
        Ok(options)
    }
    fn argument(
        &mut self,
        arg: &str,
        args: &mut impl Iterator<Item = String>,
    ) -> Result<(), String> {
        match arg {
            "--demo" => self.set_mode(Mode::Demo)?,
            "--live" => self.set_mode(Mode::Live)?,
            "--config" => self.config = Some(next_value(args, arg)?.into()),
            "--fps" => {
                self.fps = number(args, arg, 1, 60)?;
                self.fps_explicit = true;
            }
            "--seed" => self.seed = number(args, arg, 0, u64::MAX)?,
            "--ascii" => self.ascii = true,
            "--theme" | "--layout" => self.display_arg(arg, args)?,
            "--help" | "-h" => self.help = true,
            _ => return Err(format!("unknown option: {arg}")),
        }
        Ok(())
    }
    fn display_arg(
        &mut self,
        arg: &str,
        args: &mut impl Iterator<Item = String>,
    ) -> Result<(), String> {
        let raw = next_value(args, arg)?;
        if arg == "--theme" {
            self.theme =
                Some(ThemeId::from_key(&raw).ok_or_else(|| format!("unknown theme: {raw}"))?);
        } else {
            self.layout = Some(parse_layout(&raw)?);
        }
        Ok(())
    }
    fn set_mode(&mut self, mode: Mode) -> Result<(), String> {
        if self.mode != Mode::Default && self.mode != mode {
            return Err("--demo and --live are mutually exclusive".into());
        }
        self.mode = mode;
        Ok(())
    }
}

fn parse_layout(raw: &str) -> Result<DeskLayout, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "control_desk" | "desk" => Ok(DeskLayout::ControlDesk),
        "command_grid" | "grid" => Ok(DeskLayout::CommandGrid),
        "dual_scope" | "dual" => Ok(DeskLayout::DualScope),
        "cinema" | "cine" | "zen" => Ok(DeskLayout::Cinema),
        _ => Err(format!("unknown layout: {raw}")),
    }
}

fn next_value(args: &mut impl Iterator<Item = String>, arg: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{arg} requires a value"))
}
fn number(
    args: &mut impl Iterator<Item = String>,
    arg: &str,
    min: u64,
    max: u64,
) -> Result<u64, String> {
    let n = next_value(args, arg)?
        .parse::<u64>()
        .map_err(|_| format!("invalid integer for {arg}"))?;
    if !(min..=max).contains(&n) {
        return Err(format!("{arg} must be in {min}..={max}"));
    }
    Ok(n)
}

fn non_empty_path(raw: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    raw.filter(|value| !value.is_empty()).map(PathBuf::from)
}

fn config_root_for(
    xdg_config_home: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
    appdata: Option<&std::ffi::OsStr>,
    userprofile: Option<&std::ffi::OsStr>,
    windows: bool,
) -> PathBuf {
    if let Some(root) = non_empty_path(xdg_config_home) {
        return root;
    }
    if windows {
        if let Some(root) = non_empty_path(appdata) {
            return root;
        }
        if let Some(root) = non_empty_path(userprofile) {
            return root.join("AppData").join("Roaming");
        }
        return PathBuf::from(".config");
    }
    PathBuf::from(home.unwrap_or(std::ffi::OsStr::new(""))).join(".config")
}

pub(crate) fn config_root() -> PathBuf {
    let xdg_config_home = env::var_os("XDG_CONFIG_HOME");
    let home = env::var_os("HOME");
    let appdata = env::var_os("APPDATA");
    let userprofile = env::var_os("USERPROFILE");
    config_root_for(
        xdg_config_home.as_deref(),
        home.as_deref(),
        appdata.as_deref(),
        userprofile.as_deref(),
        cfg!(windows),
    )
}

pub fn config_path() -> PathBuf {
    config_root().join("cybercenter/config.toml")
}

impl Config {
    pub fn load(path: Option<&PathBuf>) -> Result<Self, String> {
        let default_path = config_path();
        let selected = path.unwrap_or(&default_path);
        let content = match fs::read_to_string(selected) {
            Ok(s) => s,
            Err(e) if path.is_none() && e.kind() == std::io::ErrorKind::NotFound => {
                let mut config = Self::default();
                config.ensure_dashboards();
                return Ok(config);
            }
            Err(e) => return Err(format!("{}: {e}", selected.display())),
        };
        let mut config: Self = toml::from_str(&content).map_err(|e| e.to_string())?;
        config.ensure_dashboards();
        config.validate()?;
        Ok(config)
    }
    pub fn validate(&self) -> Result<(), String> {
        self.validate_dashboards()?;
        self.validate_collection_sizes()?;
        self.validate_places()?;
        self.validate_stations()?;
        self.validate_feeds()?;
        validate_refresh(&self.refresh)?;
        self.top_bar.validate()?;
        Ok(())
    }

    fn validate_collection_sizes(&self) -> Result<(), String> {
        if self.symbols.len() > 8 {
            return Err("at most eight symbols are supported".into());
        }
        if self.cities.len() > 16 {
            return Err("at most sixteen cities are supported".into());
        }
        Ok(())
    }

    fn validate_places(&self) -> Result<(), String> {
        for city in &self.cities {
            validate_city(city)?;
        }
        for symbol in &self.symbols {
            validate_symbol(symbol)?;
        }
        Ok(())
    }

    fn validate_stations(&self) -> Result<(), String> {
        self.validate_coastal_station()?;
        self.validate_river_station()?;
        self.validate_wave_station()?;
        Ok(())
    }

    fn validate_coastal_station(&self) -> Result<(), String> {
        if let Some(id) = &self.coastal_station
            && !valid_coastal_station(id)
        {
            return Err("coastal_station must be a seven-digit NOAA tide station ID".into());
        }
        Ok(())
    }

    fn validate_river_station(&self) -> Result<(), String> {
        if self
            .river_station
            .as_deref()
            .is_some_and(|id| !valid_river_station(id))
        {
            return Err("river_station must be an 8–15 digit USGS station ID".into());
        }
        Ok(())
    }

    fn validate_wave_station(&self) -> Result<(), String> {
        if self
            .wave_station
            .as_deref()
            .is_some_and(|id| !valid_wave_station(id))
        {
            return Err("wave_station must be a five-digit NOAA buoy ID".into());
        }
        Ok(())
    }

    fn validate_feeds(&self) -> Result<(), String> {
        self.validate_release_repos()?;
        self.validate_status_services()?;
        Ok(())
    }

    fn validate_release_repos(&self) -> Result<(), String> {
        if self.release_repos.len() > RELEASE_MAX_REPOS
            || invalid_release_repos(&self.release_repos)
        {
            return Err(
                "release_repos accepts up to twelve public owner/repo, npm:package or pypi:package entries"
                    .into(),
            );
        }
        Ok(())
    }

    fn validate_status_services(&self) -> Result<(), String> {
        if self.status_services.len() > 5 || invalid_status_services(&self.status_services) {
            return Err(
                "status_services accepts up to five names: github, cloudflare, npm, docker, openai"
                    .into(),
            );
        }
        Ok(())
    }
}

fn valid_coastal_station(id: &str) -> bool {
    id.len() == 7 && id.bytes().all(|b| b.is_ascii_digit())
}

fn invalid_release_repos(repos: &[String]) -> bool {
    repos.iter().any(|repo| !valid_release_target(repo))
}

fn invalid_status_services(keys: &[String]) -> bool {
    keys.iter()
        .any(|key| crate::model::ServiceId::parse(key).is_none())
}
fn validate_refresh(r: &Refresh) -> Result<(), String> {
    for (name, value) in [
        ("stocks", r.stocks),
        ("weather", r.weather),
        ("satellites", r.satellites),
        ("flights", r.flights),
        ("threats", r.threats),
        ("solar", r.solar),
        ("seismology", r.seismology),
        ("radar", r.radar),
    ] {
        if !(1..=86_400).contains(&value) {
            return Err(format!("{name} refresh must be 1–86400 seconds"));
        }
    }
    Ok(())
}
fn validate_city(city: &City) -> Result<(), String> {
    if !(-90.0..=90.0).contains(&city.lat) || !(-180.0..=180.0).contains(&city.lon) {
        return Err(format!("invalid coordinates for {}", city.name));
    }
    Ok(())
}
fn validate_symbol(symbol: &str) -> Result<(), String> {
    if symbol.is_empty()
        || symbol.len() > 16
        || !symbol
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:-_".contains(&b))
    {
        return Err(format!("invalid stock symbol: {symbol}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(|s| s.to_string()))
    }
    #[test]
    fn cli_modes() {
        assert!(parse(&["--demo", "--live"]).is_err());
        assert_eq!(parse(&["--live"]).unwrap().mode, Mode::Live);
    }
    #[test]
    fn cli_bounds() {
        for args in [["--fps", "0"], ["--fps", "61"], ["--seed", "-1"]] {
            assert!(parse(&args).is_err());
        }
    }
    #[test]
    fn invalid_coordinates() {
        let mut c = Config::default();
        c.cities[0].lat = f64::NAN;
        assert!(c.validate().is_err());
    }
    #[test]
    fn rejects_unknown_keys() {
        assert!(toml::from_str::<Config>("bogus = 3").is_err());
    }

    #[test]
    fn config_root_prefers_xdg_on_every_platform() {
        let root = config_root_for(
            Some(OsStr::new("xdg-config")),
            Some(OsStr::new("home")),
            Some(OsStr::new("roaming")),
            Some(OsStr::new("profile")),
            true,
        );
        assert_eq!(root, PathBuf::from("xdg-config"));
    }

    #[test]
    fn windows_config_root_uses_appdata_then_profile_roaming() {
        let root = config_root_for(
            None,
            None,
            Some(OsStr::new("roaming")),
            Some(OsStr::new("profile")),
            true,
        );
        assert_eq!(root, PathBuf::from("roaming"));
        let fallback = config_root_for(None, None, None, Some(OsStr::new("profile")), true);
        assert_eq!(
            fallback,
            PathBuf::from("profile").join("AppData").join("Roaming")
        );
    }

    #[test]
    fn unix_config_root_keeps_home_dot_config_fallback() {
        let root = config_root_for(None, Some(OsStr::new("home")), None, None, false);
        assert_eq!(root, PathBuf::from("home").join(".config"));
    }

    #[test]
    fn atomic_write_overwrites_existing_content() {
        let root =
            std::env::temp_dir().join(format!("cybercenter-config-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let file = root.join("config.toml");
        fs::write(&file, "old").unwrap();
        atomic_write(&file, b"new-value", false).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"new-value");
        atomic_write(&file, b"short", false).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "short");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn top_bar_config_roundtrips_validates_and_reorders() {
        let mut cfg = TopBarConfig::default();
        assert!(cfg.is_default());
        assert!(!cfg.ai_usage);
        assert!(cfg.ai_source.is_empty());
        assert!(cfg.ai_command.is_empty());
        assert!(cfg.validate().is_ok());
        assert!(cfg.has_module(TopBarModule::Brand));
        assert_eq!(cfg.row_of(TopBarModule::AiQuotas), Some(1));

        // Reorder, move across rows, and configure custom usage source/command cleanly.
        cfg.ai_usage = true;
        cfg.ai_command = "python3 ~/.config/cybercenter/usage.py --json".into();
        assert!(cfg.move_module(TopBarModule::Clock, -1));
        assert!(cfg.swap_module_row(TopBarModule::Vitality));
        assert_eq!(cfg.row_of(TopBarModule::Vitality), Some(1));
        cfg.toggle_module(TopBarModule::AiReviews);
        assert!(!cfg.has_module(TopBarModule::AiReviews));
        assert!(!cfg.is_default());
        assert!(cfg.validate().is_ok());

        let full = Config {
            top_bar: cfg.clone(),
            ..Default::default()
        };
        let text = toml::to_string_pretty(&full).unwrap();
        assert!(text.contains("[top_bar]"));
        let decoded: Config = toml::from_str(&text).unwrap();
        assert_eq!(decoded.top_bar, cfg);

        // Legacy config without [top_bar] loads default.
        let legacy: Config = toml::from_str("version = 2\nticker = false\n").unwrap();
        assert_eq!(legacy.top_bar, TopBarConfig::default());
        assert!(!legacy.ticker);

        // Reject duplicates and >1 spacer per row.
        let mut dup = TopBarConfig::default();
        dup.row2.push(TopBarModule::Brand);
        assert!(dup.validate().is_err());

        let mut two_sp = TopBarConfig::default();
        two_sp.row1.push(TopBarModule::Spacer);
        assert!(two_sp.validate().is_err());
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopBarStyle {
    #[default]
    Auto,
    Compact,
    Dual,
    Off,
}

impl TopBarStyle {
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Compact,
            Self::Compact => Self::Dual,
            Self::Dual => Self::Off,
            Self::Off => Self::Auto,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Compact => "Compact (1 row)",
            Self::Dual => "Dual (2 rows)",
            Self::Off => "Hidden",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopBarModule {
    Brand,
    Dashboard,
    Ticker,
    Vitality,
    Controls,
    Mode,
    Clock,
    AiLanes,
    AiQuotas,
    AiActivity,
    AiReviews,
    Spacer,
}

impl TopBarModule {
    pub const ALL: [Self; 11] = [
        Self::Brand,
        Self::Dashboard,
        Self::Ticker,
        Self::Vitality,
        Self::Controls,
        Self::Mode,
        Self::Clock,
        Self::AiLanes,
        Self::AiQuotas,
        Self::AiActivity,
        Self::AiReviews,
    ];

    pub const fn is_ai(self) -> bool {
        matches!(
            self,
            Self::AiLanes | Self::AiQuotas | Self::AiActivity | Self::AiReviews
        )
    }

    pub const fn default_row(self) -> u8 {
        if self.is_ai() { 1 } else { 0 }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Brand => "Brand Emblem",
            Self::Dashboard => "Dashboard",
            Self::Ticker => "World-Pulse Ticker",
            Self::Vitality => "Host Vitality",
            Self::Controls => "Theme · Layout",
            Self::Mode => "Feed Mode",
            Self::Clock => "UTC Clock",
            Self::AiLanes => "Usage Worker Lanes",
            Self::AiQuotas => "Usage Quota Meters",
            Self::AiActivity => "Usage Activity",
            Self::AiReviews => "Usage Alerts",
            Self::Spacer => "Spacer (L/R Split)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TopBarConfig {
    pub style: TopBarStyle,
    pub ai_usage: bool,
    pub ai_refresh_secs: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ai_source: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ai_command: String,
    pub row1: Vec<TopBarModule>,
    pub row2: Vec<TopBarModule>,
}

impl Default for TopBarConfig {
    fn default() -> Self {
        use TopBarModule::*;
        Self {
            style: TopBarStyle::Auto,
            ai_usage: false,
            ai_refresh_secs: 5,
            ai_source: String::new(),
            ai_command: String::new(),
            row1: vec![Brand, Dashboard, Ticker, Spacer, Vitality, Mode, Clock],
            row2: vec![AiLanes, AiQuotas, Spacer, AiActivity, AiReviews],
        }
    }
}

impl TopBarConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(2..=300).contains(&self.ai_refresh_secs) {
            return Err("Usage refresh interval must be 2–300 seconds".into());
        }
        if self.ai_source.len() > 4096 || self.ai_source.chars().any(char::is_control) {
            return Err("Usage source path is invalid".into());
        }
        if self.ai_command.len() > 4096 || self.ai_command.chars().any(char::is_control) {
            return Err("Usage command is invalid".into());
        }
        if self.row1.len() > 12 || self.row2.len() > 12 {
            return Err("each top bar row supports at most 12 modules".into());
        }
        validate_top_bar_rows(&self.row1, &self.row2)
    }

    pub fn has_module(&self, module: TopBarModule) -> bool {
        self.row1.contains(&module) || self.row2.contains(&module)
    }

    pub fn row_of(&self, module: TopBarModule) -> Option<u8> {
        if self.row1.contains(&module) {
            Some(0)
        } else if self.row2.contains(&module) {
            Some(1)
        } else {
            None
        }
    }

    pub fn toggle_module(&mut self, module: TopBarModule) -> bool {
        if module == TopBarModule::Spacer {
            return false;
        }
        if let Some(pos) = self.row1.iter().position(|&m| m == module) {
            self.row1.remove(pos);
            return false;
        }
        if let Some(pos) = self.row2.iter().position(|&m| m == module) {
            self.row2.remove(pos);
            return false;
        }
        let target = if module.default_row() == 0 {
            &mut self.row1
        } else {
            &mut self.row2
        };
        if target.len() < 12 {
            target.push(module);
            true
        } else {
            false
        }
    }

    pub fn swap_module_row(&mut self, module: TopBarModule) -> bool {
        if module == TopBarModule::Spacer {
            return false;
        }
        if let Some(pos) = self.row1.iter().position(|&m| m == module) {
            if self.row2.len() >= 12 {
                return false;
            }
            self.row1.remove(pos);
            self.row2.push(module);
            return true;
        }
        if let Some(pos) = self.row2.iter().position(|&m| m == module) {
            if self.row1.len() >= 12 {
                return false;
            }
            self.row2.remove(pos);
            self.row1.push(module);
            return true;
        }
        self.toggle_module(module)
    }

    pub fn move_module(&mut self, module: TopBarModule, delta: isize) -> bool {
        if move_in_vec(&mut self.row1, module, delta) {
            return true;
        }
        move_in_vec(&mut self.row2, module, delta)
    }

    pub fn reset_layout(&mut self) {
        let def = Self::default();
        self.style = def.style;
        self.row1 = def.row1;
        self.row2 = def.row2;
    }
}

fn move_in_vec(list: &mut [TopBarModule], module: TopBarModule, delta: isize) -> bool {
    let Some(pos) = list.iter().position(|&m| m == module) else {
        return false;
    };
    let next = pos as isize + delta;
    if next < 0 || next as usize >= list.len() {
        return false;
    }
    list.swap(pos, next as usize);
    true
}

fn validate_top_bar_rows(row1: &[TopBarModule], row2: &[TopBarModule]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for row in [row1, row2] {
        let spacers = row.iter().filter(|&&m| m == TopBarModule::Spacer).count();
        if spacers > 1 {
            return Err("each top bar row supports at most one spacer".into());
        }
        for &module in row {
            if module != TopBarModule::Spacer && !seen.insert(module) {
                return Err(format!("duplicate top bar module: {}", module.label()));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rotation {
    pub enabled: bool,
    pub seconds: u64,
}
impl Default for Rotation {
    fn default() -> Self {
        Self {
            enabled: true,
            seconds: 12,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dashboard {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub layout: DeskLayout,
    pub widgets: Vec<Widget>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Widget {
    pub id: String,
    pub kind: crate::scenes::Kind,
    pub title: String,
    pub accent: String,
    #[serde(default, skip_serializing_if = "crate::mesh::Mesh::is_default")]
    pub mesh: crate::mesh::Mesh,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe: Option<ProbeSpec>,
    pub animation: bool,
    pub speed: f64,
    pub symbols: Vec<String>,
    pub cities: Vec<City>,
    pub satellites: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coastal_station: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub river_station: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wave_station: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub release_repos: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status_services: Vec<String>,
    pub refresh: Refresh,
}
pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    format!(
        "{:x}-{:x}-{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    )
}
impl Widget {
    pub fn new(kind: crate::scenes::Kind, config: &Config) -> Self {
        Self {
            id: new_id(),
            kind,
            title: String::new(),
            accent: if matches!(
                kind,
                crate::scenes::Kind::Wireframe | crate::scenes::Kind::Opsec
            ) {
                "green"
            } else {
                "cyan"
            }
            .into(),
            mesh: crate::mesh::Mesh::default(),
            probe: None,
            animation: true,
            speed: if matches!(
                kind,
                crate::scenes::Kind::Starfield | crate::scenes::Kind::Plasma
            ) {
                0.5
            } else {
                1.0
            },
            symbols: config.symbols.clone(),
            cities: config.cities.clone(),
            satellites: config.satellites.clone(),
            coastal_station: config.coastal_station.clone(),
            river_station: config.river_station.clone(),
            wave_station: config.wave_station.clone(),
            release_repos: config.release_repos.clone(),
            status_services: config.status_services.clone(),
            refresh: config.refresh.clone(),
        }
    }
    pub fn label(&self) -> &str {
        if self.title.is_empty() {
            self.kind.title()
        } else {
            &self.title
        }
    }
    pub fn feed_config(&self) -> Config {
        Config {
            symbols: self
                .symbols
                .iter()
                .map(|s| s.trim().to_ascii_uppercase())
                .collect(),
            cities: self.cities.clone(),
            satellites: self.satellites.clone(),
            coastal_station: self.coastal_station.clone(),
            river_station: self.river_station.clone(),
            wave_station: self.wave_station.clone(),
            release_repos: self.release_repos.clone(),
            status_services: self.status_services.clone(),
            refresh: self.refresh.clone(),
            ..Config::default()
        }
    }
}
impl Dashboard {
    pub fn new(config: &Config) -> Self {
        use crate::scenes::Kind::*;
        let kinds = [
            Stocks,
            Weather,
            WeatherRadar,
            Solar,
            Scope,
            Wireframe,
            Satellites,
            Flights,
            Threats,
            GlobalThreats,
            Seismology,
            System,
            Matrix,
            Starfield,
            Plasma,
            Opsec,
            Coastal,
            GridPulse,
            WaveWatch,
            RiverGauge,
            YieldCurve,
            AirQuality,
            StatusDeck,
            ReleaseRadar,
        ];
        Self {
            id: new_id(),
            name: "Control wall".into(),
            layout: DeskLayout::default(),
            widgets: legacy_kinds(kinds, &config.enabled)
                .into_iter()
                .map(|k| Widget::new(k, config))
                .collect(),
        }
    }
    pub fn duplicate(&self) -> Self {
        let mut copy = self.clone();
        copy.id = new_id();
        copy.name = format!("{} copy", copy.name.chars().take(75).collect::<String>());
        for widget in &mut copy.widgets {
            widget.id = new_id();
        }
        copy
    }
}
impl Config {
    pub fn ensure_dashboards(&mut self) {
        // Seed only configurations without an explicit dashboard collection.
        // Existing desks deliberately choose which live feeds they may run.
        if self.dashboards.is_empty() {
            self.dashboards.push(Dashboard::new(self));
        }
    }
    fn validate_dashboards(&self) -> Result<(), String> {
        if self.version != 2 {
            return Err("unsupported configuration version".into());
        }
        if self.dashboards.len() > 99 {
            return Err("at most 99 dashboards".into());
        }
        if !(1..=60).contains(&self.fps) {
            return Err("FPS must be 1–60".into());
        }
        if !(1..=86400).contains(&self.rotation.seconds) {
            return Err("rotation interval must be 1–86400 seconds".into());
        }
        let mut ids = std::collections::HashSet::new();
        for dashboard in &self.dashboards {
            dashboard.validate(&mut ids)?;
        }
        Ok(())
    }
    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        self.validate()?;
        if self.dashboards.is_empty() {
            return Err("at least one dashboard required".into());
        }
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        atomic_write(path, text.as_bytes(), false)
    }
}
impl Dashboard {
    fn validate(&self, ids: &mut std::collections::HashSet<String>) -> Result<(), String> {
        valid_id(&self.id, ids)?;
        if self.name.trim().is_empty() || !valid_label(&self.name) {
            return Err("dashboard name must contain 1–80 characters".into());
        }
        if !(1..=MAX_DASHBOARD_WIDGETS).contains(&self.widgets.len()) {
            return Err("each dashboard requires one to twenty-four positions".into());
        }
        for widget in &self.widgets {
            valid_id(&widget.id, ids)?;
            widget.validate()?;
        }
        Ok(())
    }
}
impl Config {
    pub fn is_channel_disabled(&self, kind: crate::scenes::Kind) -> bool {
        let key = kind.config_key();
        self.disabled_channels.iter().any(|k| k == key)
    }

    pub fn set_channel_disabled(&mut self, kind: crate::scenes::Kind, disabled: bool) {
        let key = kind.config_key();
        self.disabled_channels.retain(|k| k != key);
        if disabled {
            self.disabled_channels.push(key.into());
        }
    }
}

fn valid_id(id: &str, ids: &mut std::collections::HashSet<String>) -> Result<(), String> {
    if !valid_id_text(id) || !ids.insert(id.into()) {
        return Err(
            "IDs must be unique, 1–96 ASCII letters, digits, hyphens or underscores".into(),
        );
    }
    Ok(())
}
impl Widget {
    fn validate(&self) -> Result<(), String> {
        self.feed_config().validate()?;
        if !(0.1..=10.0).contains(&self.speed) {
            return Err("animation speed must be 0.1–10".into());
        }
        if !["cyan", "green", "yellow", "blue", "magenta", "red", "white"]
            .contains(&self.accent.as_str())
        {
            return Err("accent: cyan, green, yellow, blue, magenta, red, white".into());
        }
        if !valid_label(&self.title) {
            return Err("title must be at most 80 characters".into());
        }
        if let Some(probe) = &self.probe {
            probe.validate()?;
        }
        Ok(())
    }
}
pub fn atomic_write(path: &Path, bytes: &[u8], private: bool) -> Result<(), String> {
    let parent = parent_directory(path);
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    if private {
        restrict_windows_acl(parent).map_err(|e| e.to_string())?;
    }
    let temp = parent.join(format!(".cybercenter-{}.tmp", new_id()));
    let result = write_temp_file(&temp, bytes, private)
        .and_then(|()| replace_temp_file(&temp, path, parent));
    let _ = fs::remove_file(&temp);
    result.map_err(|e| e.to_string())
}

fn write_temp_file(temp: &Path, bytes: &[u8], private: bool) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = create_temp_file(temp)?;
    #[cfg(windows)]
    if private {
        restrict_windows_acl(temp)?;
    }
    #[cfg(not(windows))]
    let _ = private;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(windows)]
fn restrict_windows_acl(path: &Path) -> std::io::Result<()> {
    use windows_sys::Win32::{
        Foundation::{FALSE, LocalFree},
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
            PSECURITY_DESCRIPTOR,
        },
    };
    const SDDL_REVISION_1: u32 = 1;
    // Protected DACL granting full access only to Owner, SYSTEM, and Administrators.
    let sddl: Vec<u16> = "D:P(A;;FA;;;OW)(A;;FA;;;SY)(A;;FA;;;BA)"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        )
    } == FALSE
        || sd.is_null()
    {
        return Err(std::io::Error::last_os_error());
    }
    let result = apply_sd_dacl(path, sd);
    unsafe { LocalFree(sd) };
    result
}

#[cfg(windows)]
fn apply_sd_dacl(
    path: &Path,
    sd: windows_sys::Win32::Security::PSECURITY_DESCRIPTOR,
) -> std::io::Result<()> {
    use windows_sys::Win32::{
        Foundation::{ERROR_SUCCESS, FALSE},
        Security::{
            ACL,
            Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW},
            DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl,
            PROTECTED_DACL_SECURITY_INFORMATION,
        },
    };
    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl: *mut ACL = std::ptr::null_mut();
    if unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) } == FALSE
        || present == FALSE
    {
        return Err(std::io::Error::last_os_error());
    }
    let target = wide_path(path);
    let rc = unsafe {
        SetNamedSecurityInfoW(
            target.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(std::io::Error::from_raw_os_error(rc as i32));
    }
    Ok(())
}

#[cfg(unix)]
fn create_temp_file(temp: &Path) -> std::io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(temp)
}

#[cfg(windows)]
fn create_temp_file(temp: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temp)
}

#[cfg(unix)]
fn replace_temp_file(temp: &Path, path: &Path, parent: &Path) -> std::io::Result<()> {
    fs::rename(temp, path)?;
    fs::File::open(parent)?.sync_all()
}

#[cfg(windows)]
fn replace_temp_file(temp: &Path, path: &Path, _parent: &Path) -> std::io::Result<()> {
    use windows_sys::Win32::{
        Foundation::FALSE,
        Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW},
    };
    let existing = wide_path(temp);
    let new = wide_path(path);
    let flags = MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH;
    if unsafe { MoveFileExW(existing.as_ptr(), new.as_ptr(), flags) } == FALSE {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
fn wide_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn parent_directory(path: &std::path::Path) -> &std::path::Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."))
}

fn valid_id_text(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

fn valid_label(value: &str) -> bool {
    value.chars().count() <= 80 && !value.chars().any(char::is_control)
}

fn legacy_kinds<const N: usize>(
    mut kinds: [crate::scenes::Kind; N],
    enabled: &[String],
) -> [crate::scenes::Kind; N] {
    if enabled.is_empty() {
        return kinds;
    }
    let mut allowed: Vec<_> = crate::scenes::PANELS
        .iter()
        .copied()
        .filter(|kind| {
            enabled
                .iter()
                .any(|entry| matches_legacy_kind(*kind, entry))
        })
        .collect();
    if allowed.is_empty() {
        allowed.push(crate::scenes::Kind::Globe);
    }
    for (index, kind) in kinds.iter_mut().enumerate() {
        if !allowed.contains(kind) {
            *kind = allowed[index % allowed.len()];
        }
    }
    kinds
}
fn matches_legacy_kind(kind: crate::scenes::Kind, entry: &str) -> bool {
    let normalized = entry.to_ascii_lowercase().replace([' ', '-'], "_");
    normalized == kind.title().to_ascii_lowercase().replace(' ', "_")
        || kind.source_key() == Some(normalized.as_str())
        || normalized == kind.config_key()
}

#[cfg(test)]
mod npm_release_target_tests {
    use super::*;

    #[test]
    fn targets_canonicalize_packages_and_reject_paths_or_query_strings() {
        assert_eq!(
            release_repositories(&[
                "OWNER/Repo".into(),
                "npm:React".into(),
                "npm:@Types/Node".into(),
                "npm:react".into()
            ]),
            ["owner/repo", "npm:react", "npm:@types/node"],
        );
        for invalid in [
            "npm:",
            "npm:../foo",
            "npm:@org/..",
            "npm:foo?x=y",
            "npm:@org/p%2fq",
            "npm:@org/p/q",
        ] {
            assert!(!valid_release_target(invalid), "{invalid}");
        }
        assert_eq!(release_repositories(&[]), RELEASE_DEFAULT_REPOS);
    }
}

#[cfg(test)]
mod pypi_release_target_tests {
    use super::*;

    #[test]
    fn pypi_project_keys_follow_canonical_package_names() {
        assert_eq!(
            release_repositories(&[
                "pypi:Zope.Interface".into(),
                "pypi:zope_interface".into(),
                "npm:typescript".into()
            ]),
            ["pypi:zope-interface", "npm:typescript"]
        );
        for invalid in [
            "pypi:..",
            "pypi:some/package",
            "pypi:pkg?x=y",
            "pypi:pkg%2f",
        ] {
            assert!(!valid_release_target(invalid), "{invalid}");
        }
    }
}
