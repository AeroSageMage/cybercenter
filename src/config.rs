use crate::{layout::DeskLayout, model::Mode, palette::ThemeId, probe::ProbeSpec};
use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf};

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

pub fn config_path() -> PathBuf {
    let root = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"));
    root.join("cybercenter/config.toml")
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
            accent: if kind == crate::scenes::Kind::Wireframe {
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
            Stocks, Weather, Solar, Scope, Wireframe, Satellites, Flights, Threats, System, Matrix,
            Starfield, Plasma,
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
        if self.widgets.len() != 12 {
            return Err("each dashboard requires twelve positions".into());
        }
        for widget in &self.widgets {
            valid_id(&widget.id, ids)?;
            widget.validate()?;
        }
        Ok(())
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
pub fn atomic_write(path: &std::path::Path, bytes: &[u8], private: bool) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let parent = parent_directory(path);
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    if private {
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }
    let temp = parent.join(format!(".cybercenter-{}.tmp", new_id()));
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        fs::File::open(parent)?.sync_all()
    })();
    let _ = fs::remove_file(&temp);
    result.map_err(|e| e.to_string())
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

fn legacy_kinds(
    mut kinds: [crate::scenes::Kind; 12],
    enabled: &[String],
) -> [crate::scenes::Kind; 12] {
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
