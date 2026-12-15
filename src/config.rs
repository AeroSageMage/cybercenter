use crate::{layout::DeskLayout, model::Mode, palette::ThemeId, probe::ProbeSpec};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_channels: Vec<String>,
    pub refresh: Refresh,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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
            enabled: vec![],
            animation: true,
            reduced_color: false,
            theme: ThemeId::default(),
            crt_scanlines: false,
            fx_transitions: true,
            audio_reactive: true,
            ticker: true,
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
    pub opsec: bool,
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
            opsec: false,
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
            "--opsec" => self.opsec = true,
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
        if self.symbols.len() > 8 {
            return Err("at most eight symbols are supported".into());
        }
        if self.cities.len() > 16 {
            return Err("at most sixteen cities are supported".into());
        }
        for city in &self.cities {
            validate_city(city)?;
        }
        for symbol in &self.symbols {
            validate_symbol(symbol)?;
        }
        validate_refresh(&self.refresh)?;
        Ok(())
    }
}
fn validate_refresh(r: &Refresh) -> Result<(), String> {
    for (name, value) in [
        ("stocks", r.stocks),
        ("weather", r.weather),
        ("satellites", r.satellites),
        ("flights", r.flights),
        ("threats", r.threats),
        ("solar", r.solar),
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
        if self.dashboards.is_empty() {
            self.dashboards.push(Dashboard::new(self));
            return;
        }
        let template = self.clone();
        for dashboard in &mut self.dashboards {
            upgrade_dashboard_slots(dashboard, &template);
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
        if !(12..=16).contains(&self.widgets.len()) {
            return Err("each dashboard requires twelve to sixteen positions".into());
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

fn upgrade_dashboard_slots(dashboard: &mut Dashboard, template: &Config) {
    use crate::scenes::Kind;
    insert_missing_after(dashboard, template, Kind::GlobalThreats, Kind::Threats);
    insert_missing_after(dashboard, template, Kind::Seismology, Kind::GlobalThreats);
    insert_missing_after(dashboard, template, Kind::WeatherRadar, Kind::Weather);
    if dashboard.widgets.len() < 16
        && !template.is_channel_disabled(Kind::Opsec)
        && !dashboard.widgets.iter().any(|w| w.kind == Kind::Opsec)
    {
        dashboard.widgets.push(Widget::new(Kind::Opsec, template));
    }
}

fn insert_missing_after(
    dashboard: &mut Dashboard,
    template: &Config,
    kind: crate::scenes::Kind,
    after: crate::scenes::Kind,
) {
    if dashboard.widgets.len() >= 16
        || template.is_channel_disabled(kind)
        || dashboard.widgets.iter().any(|w| w.kind == kind)
    {
        return;
    }
    let pos = dashboard
        .widgets
        .iter()
        .position(|w| w.kind == after)
        .map_or(dashboard.widgets.len(), |i| i + 1);
    dashboard.widgets.insert(pos, Widget::new(kind, template));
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
