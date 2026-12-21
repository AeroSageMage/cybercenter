//! Unified WASD-clustered keymap, directional helpers, and per-widget action metadata.
//!
//! Single source of truth for key resolution, dynamic footer entries, command palette
//! widget items, and the context-aware keyboard help dialog.
use crate::scenes::Kind;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Cardinal navigation direction shared by arrow keys and WASD outside text inputs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    pub const fn opposite(self) -> Self {
        match self {
            Self::Up => Self::Down,
            Self::Down => Self::Up,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Active interaction depth on the desk.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FocusMode {
    /// Multi-widget desk/grid browse mode: arrows/WASD traverse visible widgets.
    #[default]
    Mainframe,
    /// Engaged inside the highlighted widget: arrows/WASD operate widget internals.
    Widget,
}

/// Semantic operations inside an engaged interactive widget.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WidgetOp {
    /// Step main horizontal tabs/views/effects (`A` / `D`, `←` / `→`).
    Tab(i8),
    /// Step vertical items/targets/rows (`W` / `S`, `↑` / `↓`).
    Item(i8),
    /// Orbit 3D camera yaw/pitch (`WASD` / arrows on Wireframe).
    Orbit(i16, i16),
    /// Cycle alternate view / projection / mesh / sort (`V`).
    View,
    /// Toggle tour lock, reset 3D camera, shuffle shader, or escalate wave (`T`).
    Tour,
    /// Primary contextual widget action: search, strike, inspect (`F`).
    Verb,
    /// Adjust zoom, intensity, or chart window (`+` / `-`).
    Zoom(i8),
}

/// Declarative per-widget key labels powering dispatch, footer hints, Help, and Commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WidgetKeys {
    pub tab: Option<&'static str>,
    pub item: Option<&'static str>,
    pub orbit: bool,
    pub view: Option<&'static str>,
    pub tour: Option<&'static str>,
    pub verb: Option<&'static str>,
    pub zoom: Option<&'static str>,
}

const PASSIVE_KEYS: WidgetKeys = WidgetKeys {
    tab: None,
    item: None,
    orbit: false,
    view: None,
    tour: None,
    verb: None,
    zoom: None,
};

const WIDGET_KEY_TABLE: &[(Kind, WidgetKeys)] = &[
    (
        Kind::Satellites,
        WidgetKeys {
            tab: None,
            item: Some("Object"),
            orbit: false,
            view: Some("Map/Radar/List"),
            tour: Some("Tour"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::Flights,
        WidgetKeys {
            tab: Some("Proj"),
            item: Some("Flight"),
            orbit: false,
            view: Some("Map/List"),
            tour: Some("Tour"),
            verb: Some("Search"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::GlobalThreats,
        WidgetKeys {
            tab: Some("Section"),
            item: Some("Country"),
            orbit: false,
            view: None,
            tour: Some("Tour"),
            verb: Some("Inspect IP"),
            zoom: None,
        },
    ),
    (
        Kind::Stocks,
        WidgetKeys {
            tab: None,
            item: Some("Symbol"),
            orbit: false,
            view: None,
            tour: Some("Tour"),
            verb: None,
            zoom: None,
        },
    ),
    (
        Kind::Weather,
        WidgetKeys {
            tab: None,
            item: Some("City"),
            orbit: false,
            view: None,
            tour: Some("Tour"),
            verb: None,
            zoom: None,
        },
    ),
    (
        Kind::System,
        WidgetKeys {
            tab: Some("Page"),
            item: Some("Row"),
            orbit: false,
            view: Some("Sort/GPU/Scale"),
            tour: Some("Flip/Reset"),
            verb: None,
            zoom: Some("Window"),
        },
    ),
    (
        Kind::Matrix,
        WidgetKeys {
            tab: Some("Style"),
            item: None,
            orbit: false,
            view: None,
            tour: Some("Shuffle"),
            verb: None,
            zoom: None,
        },
    ),
    (
        Kind::Starfield,
        WidgetKeys {
            tab: Some("Mode"),
            item: None,
            orbit: false,
            view: None,
            tour: Some("Shuffle"),
            verb: None,
            zoom: None,
        },
    ),
    (
        Kind::Plasma,
        WidgetKeys {
            tab: Some("Effect"),
            item: None,
            orbit: false,
            view: None,
            tour: Some("Shuffle"),
            verb: None,
            zoom: None,
        },
    ),
    (
        Kind::Scope,
        WidgetKeys {
            tab: Some("Mode"),
            item: None,
            orbit: false,
            view: None,
            tour: None,
            verb: None,
            zoom: None,
        },
    ),
    (
        Kind::Wireframe,
        WidgetKeys {
            tab: Some("Orbit"),
            item: Some("Pitch"),
            orbit: true,
            view: Some("Model"),
            tour: Some("Reset Cam"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::Opsec,
        WidgetKeys {
            tab: Some("View"),
            item: None,
            orbit: false,
            view: None,
            tour: Some("Wave"),
            verb: Some("Strike"),
            zoom: Some("Intensity"),
        },
    ),
    (
        Kind::Seismology,
        WidgetKeys {
            tab: Some("Category"),
            item: Some("Event"),
            orbit: false,
            view: None,
            tour: Some("Tour"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::WeatherRadar,
        WidgetKeys {
            tab: Some("2D/3D"),
            item: Some("Storm"),
            orbit: false,
            view: Some("Proj"),
            tour: Some("Tour"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::Solar,
        WidgetKeys {
            tab: Some("Meridian"),
            item: Some("Pole"),
            orbit: false,
            view: Some("View"),
            tour: Some("Frame"),
            verb: Some("Observer"),
            zoom: Some("Thresh"),
        },
    ),
    (
        Kind::AuroralOval,
        WidgetKeys {
            tab: Some("Meridian"),
            item: Some("Pole"),
            orbit: false,
            view: Some("View"),
            tour: Some("Frame"),
            verb: Some("Observer"),
            zoom: Some("Thresh"),
        },
    ),
    (
        Kind::EarthContactSheet,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Frame"),
            orbit: false,
            view: Some("Sheet"),
            tour: Some("Lapse"),
            verb: Some("HUD"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::RadioAbsorption,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Band"),
            orbit: false,
            view: Some("Globe/2D"),
            tour: Some("Spin"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::FireballArchive,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Event"),
            orbit: false,
            view: Some("Globe/2D/Atmo"),
            tour: Some("Lock"),
            verb: Some("Sort"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::ExoplanetAtlas,
        WidgetKeys {
            tab: Some("View"),
            item: Some("System"),
            orbit: false,
            view: Some("Orb/3D/Cmp"),
            tour: Some("Anim"),
            verb: Some("Planet"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::FlybyDesk,
        WidgetKeys {
            tab: Some("View"),
            item: Some("NEO"),
            orbit: false,
            view: Some("3D/Rng/Sz"),
            tour: Some("Lock"),
            verb: Some("Ref/Sort"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::Magnetometer,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Minute"),
            orbit: false,
            view: Some("Deck/3D/GIC"),
            tour: Some("Lock"),
            verb: Some("Axis"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::EarthRotation,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Day"),
            orbit: false,
            view: Some("Gyro/3D/Sp"),
            tour: Some("Lock"),
            verb: Some("Window"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::DartTsunami,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Time"),
            orbit: false,
            view: Some("Wave/3D/Sp"),
            tour: Some("Lock"),
            verb: Some("Ref/Raw"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::SoundingDesk,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Level"),
            orbit: false,
            view: Some("Skw/3D/Th"),
            tour: Some("Lock"),
            verb: Some("Stn/Top"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::MarsRelief,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Slice"),
            orbit: false,
            view: Some("3D/Map/Tr"),
            tour: Some("Lock"),
            verb: Some("Site/Cov"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::EclipseShadow,
        WidgetKeys {
            tab: Some("View"),
            item: Some("UT"),
            orbit: false,
            view: Some("3D/Map/Op"),
            tour: Some("Lock"),
            verb: Some("Event"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::OceanDrifters,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Time"),
            orbit: false,
            view: Some("Trk/3D/Ro"),
            tour: Some("Lock"),
            verb: Some("Buoy/Ref"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::SolarButterfly,
        WidgetKeys {
            tab: Some("View"),
            item: Some("CR"),
            orbit: false,
            view: Some("Wing/3D"),
            tour: Some("Lock"),
            verb: Some("Cycle"),
            zoom: None,
        },
    ),
    (
        Kind::SaturnOccultation,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Radius"),
            orbit: false,
            view: Some("3D/Tr/Op"),
            tour: Some("Lock"),
            verb: Some("Gap"),
            zoom: None,
        },
    ),
    (
        Kind::SubsurfaceLab,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Scrub"),
            orbit: false,
            view: Some("Layer"),
            tour: Some("Lock"),
            verb: Some("World"),
            zoom: None,
        },
    ),
    (
        Kind::SocketMatrix,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Flow"),
            orbit: false,
            view: Some("Bay/FD"),
            tour: Some("Lock"),
            verb: Some("Threats"),
            zoom: None,
        },
    ),
    (
        Kind::PathPrism,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Hop"),
            orbit: false,
            view: Some("3D/DNS"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::PodForge,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Cell"),
            orbit: false,
            view: Some("Hex/PSI"),
            tour: Some("Lock"),
            verb: None,
            zoom: None,
        },
    ),
    (
        Kind::LanReef,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Host"),
            orbit: false,
            view: Some("3D/Rad"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::TraceLab,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Span"),
            orbit: false,
            view: Some("Span/Tnl"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Delay"),
        },
    ),
    (
        Kind::LogRadar,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Event"),
            orbit: false,
            view: Some("Rdg/Z"),
            tour: Some("Lock"),
            verb: None,
            zoom: None,
        },
    ),
    (
        Kind::BgpStorm,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Prefix"),
            orbit: false,
            view: Some("Hlb/Loom"),
            tour: Some("Lock"),
            verb: Some("Pfx/ASN"),
            zoom: None,
        },
    ),
    (
        Kind::PatchGravity,
        WidgetKeys {
            tab: Some("View"),
            item: Some("CVE"),
            orbit: false,
            view: Some("3D/Rack"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::TorMesh,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Relay"),
            orbit: false,
            view: Some("3D/Chrd"),
            tour: Some("Lock"),
            verb: Some("IP/ASN"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::CtFrontier,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Cert"),
            orbit: false,
            view: Some("3D/Press"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::MempoolQuarry,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Block"),
            orbit: false,
            view: Some("3D/Str"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::OoniPressure,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Region"),
            orbit: false,
            view: Some("3D/Mtx"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::ClockOrrery,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Peer"),
            orbit: false,
            view: Some("Dial/Hex"),
            tour: Some("Lock"),
            verb: None,
            zoom: None,
        },
    ),
    (
        Kind::EhtArray,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Dish"),
            orbit: false,
            view: Some("UV/PSF"),
            tour: Some("Lock"),
            verb: Some("Toggle"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::CosmicImpact,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Stn"),
            orbit: false,
            view: Some("3D/Ggr"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::HarborClockwork,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Vessel"),
            orbit: false,
            view: Some("Bsn/Quay"),
            tour: Some("Lock"),
            verb: None,
            zoom: None,
        },
    ),
    (
        Kind::GridHum,
        WidgetKeys {
            tab: Some("View"),
            item: None,
            orbit: false,
            view: Some("Phs/Spc"),
            tour: None,
            verb: Some("50/60Hz"),
            zoom: None,
        },
    ),
    (
        Kind::GammaLab,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Site"),
            orbit: false,
            view: Some("3D/Film"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::RfFoundry,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Station"),
            orbit: false,
            view: Some("Receiver"),
            tour: Some("Scan"),
            verb: Some("Sound"),
            zoom: Some("Span"),
        },
    ),
    (
        Kind::DsnNow,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Dish"),
            orbit: false,
            view: Some("3D/Rack"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::FleetRack,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Blade"),
            orbit: false,
            view: Some("3D/Grid"),
            tour: Some("Lock"),
            verb: None,
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::Ridgecrest,
        WidgetKeys {
            tab: Some("Model/Catalog"),
            item: Some("Time/Day"),
            orbit: false,
            view: Some("Color scale"),
            tour: Some("Tour/Lock"),
            verb: Some("Peak"),
            zoom: Some("Patch/Event"),
        },
    ),
    (
        Kind::Whodis,
        WidgetKeys {
            tab: Some("View"),
            item: Some("Entity"),
            orbit: true,
            view: Some("Pivot/Demo"),
            tour: Some("Tour/Lock"),
            verb: Some("Target"),
            zoom: Some("Zoom"),
        },
    ),
    (
        Kind::SolarRadio,
        WidgetKeys {
            tab: Some("Capture"),
            item: Some("Minute"),
            orbit: true,
            view: Some("3D/2D Scale"),
            tour: Some("Tour/Lock"),
            verb: Some("Catalog onset"),
            zoom: Some("Tune"),
        },
    ),
    (
        Kind::AerosolPrism,
        WidgetKeys {
            tab: Some("Site"),
            item: Some("Report"),
            orbit: true,
            view: Some("AOD/Ratio"),
            tour: Some("Tour/Lock"),
            verb: Some("Peak report"),
            zoom: Some("Band"),
        },
    ),
    (
        Kind::GridEclipse,
        WidgetKeys {
            tab: Some("Grid"),
            item: Some("Hour"),
            orbit: true,
            view: Some("Pair/Diff"),
            tour: Some("Tour/Lock"),
            verb: Some("Eclipse peak"),
            zoom: Some("Fuel"),
        },
    ),
    (
        Kind::WaveSpectrum,
        WidgetKeys {
            tab: Some("Capture"),
            item: Some("Time"),
            orbit: true,
            view: Some("3D/2D Gain"),
            tour: Some("Tour/Lock"),
            verb: Some("Peak bin"),
            zoom: Some("Bin"),
        },
    ),
    (
        Kind::TransitLab,
        WidgetKeys {
            tab: Some("Target"),
            item: Some("Bin"),
            orbit: false,
            view: Some("Folded/Single"),
            tour: Some("Tour/Lock"),
            verb: Some("Center"),
            zoom: Some("Event"),
        },
    ),
    (
        Kind::CanyonRelief,
        WidgetKeys {
            tab: Some("Canyon"),
            item: Some("Section"),
            orbit: false,
            view: Some("Plan/Relief"),
            tour: None,
            verb: Some("Section Axis"),
            zoom: Some("Point"),
        },
    ),
    (
        Kind::OceanCargo,
        WidgetKeys {
            tab: Some("Sector"),
            item: Some("Ship"),
            orbit: false,
            view: Some("Class"),
            tour: Some("Replay Play/Pause"),
            verb: Some("Clear Lock"),
            zoom: Some("Replay Minute"),
        },
    ),
    (
        Kind::PolarIce,
        WidgetKeys {
            tab: Some("Map Date"),
            item: Some("Day"),
            orbit: false,
            view: Some("Anomaly"),
            tour: Some("Tour/Lock"),
            verb: Some("Compare"),
            zoom: Some("Two Weeks"),
        },
    ),
];

/// Returns the declarative key metadata for `kind`.
pub fn widget_keys(kind: Kind) -> WidgetKeys {
    WIDGET_KEY_TABLE
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or(PASSIVE_KEYS, |(_, keys)| *keys)
}

/// Returns `true` when `kind` supports internal controls in Active Widget mode.
pub fn is_interactive(kind: Kind) -> bool {
    WIDGET_KEY_TABLE.iter().any(|(k, _)| *k == kind)
}

/// Parses cardinal navigation from arrow keys or WASD (case-insensitive, Ctrl-free).
pub fn nav_dir(key: KeyEvent) -> Option<Dir> {
    if key.modifiers.contains(KeyModifiers::CONTROL) || key.modifiers.contains(KeyModifiers::ALT) {
        return None;
    }
    match key.code {
        KeyCode::Up | KeyCode::Char('w' | 'W') => Some(Dir::Up),
        KeyCode::Down | KeyCode::Char('s' | 'S') => Some(Dir::Down),
        KeyCode::Left | KeyCode::Char('a' | 'A') => Some(Dir::Left),
        KeyCode::Right | KeyCode::Char('d' | 'D') => Some(Dir::Right),
        _ => None,
    }
}

/// Parses `Shift + Arrow` strictly on physical arrow keys so Caps Lock + WASD never reorders.
pub fn shift_arrow(key: KeyEvent) -> Option<Dir> {
    if !key.modifiers.contains(KeyModifiers::SHIFT)
        || key.modifiers.contains(KeyModifiers::CONTROL)
        || key.modifiers.contains(KeyModifiers::ALT)
    {
        return None;
    }
    match key.code {
        KeyCode::Up => Some(Dir::Up),
        KeyCode::Down => Some(Dir::Down),
        KeyCode::Left => Some(Dir::Left),
        KeyCode::Right => Some(Dir::Right),
        _ => None,
    }
}

/// Returns `true` for immediate exit combinations (`Ctrl+C`, `Ctrl+Q`).
pub fn is_instant_quit(key: KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Char('c' | 'C' | 'q' | 'Q'))
}

/// Returns `true` for `E` or `Enter` (universal engage / deeper / confirm outside text inputs).
pub fn is_engage(key: KeyEvent) -> bool {
    if key.modifiers.contains(KeyModifiers::CONTROL) || key.modifiers.contains(KeyModifiers::ALT) {
        return false;
    }
    matches!(key.code, KeyCode::Enter | KeyCode::Char('e' | 'E'))
}

/// High-level desk intent resolved from a key event and current focus mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeskIntent {
    None,
    InstantQuit,
    QuitTap,
    OpenCommands,
    OpenConfig,
    ReplaceWidget,
    OpenInspector,
    OpenHelp,
    CycleTheme,
    CycleLayout,
    ToggleRotation,
    TogglePause,
    StepChannel(isize),
    StepPage(isize),
    JumpChannel(usize),
    SelectDashboard(usize),
    StepDashboard(isize),
    Engage,
    Back,
    MoveHighlight(Dir),
    ReorderSlot(Dir),
    Widget(WidgetOp),
}

/// Resolves a key event on `Screen::Dashboard` or `Screen::Fullscreen`.
pub fn resolve_desk(key: KeyEvent, focus: FocusMode, fullscreen: bool, kind: Kind) -> DeskIntent {
    if is_instant_quit(key) {
        return DeskIntent::InstantQuit;
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('k' | 'K') => DeskIntent::OpenCommands,
            _ => DeskIntent::None,
        };
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        return DeskIntent::None;
    }
    if let Some(intent) = resolve_global_key(key.code) {
        return intent;
    }
    if fullscreen || focus == FocusMode::Widget {
        resolve_widget_key(key, kind)
    } else {
        resolve_mainframe_key(key)
    }
}

fn resolve_global_key(code: KeyCode) -> Option<DeskIntent> {
    let intent = match code {
        KeyCode::Char('q' | 'Q') => DeskIntent::QuitTap,
        KeyCode::Char('~' | '`') => DeskIntent::OpenCommands,
        KeyCode::Char('g' | 'G') => DeskIntent::OpenConfig,
        KeyCode::Char('r' | 'R') => DeskIntent::ReplaceWidget,
        KeyCode::Char('x' | 'X') => DeskIntent::OpenInspector,
        KeyCode::Char('z' | 'Z' | '?') => DeskIntent::OpenHelp,
        KeyCode::Char('c' | 'C') => DeskIntent::CycleTheme,
        KeyCode::Char(' ') => DeskIntent::TogglePause,
        KeyCode::Char('[') => DeskIntent::StepDashboard(-1),
        KeyCode::Char(']') => DeskIntent::StepDashboard(1),
        KeyCode::Tab => DeskIntent::StepChannel(1),
        KeyCode::BackTab => DeskIntent::StepChannel(-1),
        KeyCode::PageDown => DeskIntent::StepPage(1),
        KeyCode::PageUp => DeskIntent::StepPage(-1),
        KeyCode::Enter | KeyCode::Char('e' | 'E') => DeskIntent::Engage,
        KeyCode::Esc => DeskIntent::Back,
        KeyCode::F(n) if (1..=12).contains(&n) => DeskIntent::SelectDashboard(usize::from(n - 1)),
        KeyCode::Char(c) if c.is_ascii_digit() => {
            let pos = (c.to_digit(10).unwrap_or(0) as usize + 9) % 10;
            DeskIntent::JumpChannel(pos)
        }
        _ => return None,
    };
    Some(intent)
}

fn resolve_mainframe_key(key: KeyEvent) -> DeskIntent {
    if let Some(dir) = shift_arrow(key) {
        return DeskIntent::ReorderSlot(dir);
    }
    if let Some(dir) = nav_dir(key) {
        return DeskIntent::MoveHighlight(dir);
    }
    match key.code {
        KeyCode::Char('v' | 'V') => DeskIntent::CycleLayout,
        KeyCode::Char('t' | 'T') => DeskIntent::ToggleRotation,
        _ => DeskIntent::None,
    }
}

fn resolve_widget_key(key: KeyEvent, kind: Kind) -> DeskIntent {
    let spec = widget_keys(kind);
    if let Some(dir) = nav_dir(key) {
        return resolve_widget_dir(dir, spec);
    }
    let op = match key.code {
        KeyCode::Char('v' | 'V') if spec.view.is_some() => WidgetOp::View,
        KeyCode::Char('t' | 'T') if spec.tour.is_some() => WidgetOp::Tour,
        KeyCode::Char('f' | 'F') if spec.verb.is_some() => WidgetOp::Verb,
        KeyCode::Char('+' | '=') if spec.zoom.is_some() => WidgetOp::Zoom(1),
        KeyCode::Char('-') if spec.zoom.is_some() => WidgetOp::Zoom(-1),
        _ => return DeskIntent::None,
    };
    DeskIntent::Widget(op)
}

fn resolve_widget_dir(dir: Dir, spec: WidgetKeys) -> DeskIntent {
    if spec.orbit {
        let (dx, dy) = match dir {
            Dir::Left => (-6, 0),
            Dir::Right => (6, 0),
            Dir::Up => (0, -6),
            Dir::Down => (0, 6),
        };
        return DeskIntent::Widget(WidgetOp::Orbit(dx, dy));
    }
    match dir {
        Dir::Left if spec.tab.is_some() => DeskIntent::Widget(WidgetOp::Tab(-1)),
        Dir::Right if spec.tab.is_some() => DeskIntent::Widget(WidgetOp::Tab(1)),
        Dir::Up | Dir::Left if spec.item.is_some() => DeskIntent::Widget(WidgetOp::Item(-1)),
        Dir::Down | Dir::Right if spec.item.is_some() => DeskIntent::Widget(WidgetOp::Item(1)),
        _ => DeskIntent::None,
    }
}

pub(crate) fn active_widget_keys(state: &crate::ui::ViewState) -> WidgetKeys {
    let kind = state.widget().kind;
    let spec = widget_keys(kind);
    if kind == Kind::OceanDrifters
        && state
            .tracking
            .get(&state.widget().id)
            .is_some_and(|t| t.drifter.spurs.is_some())
    {
        return WidgetKeys {
            tab: Some("Buoy"),
            item: Some("Day"),
            orbit: false,
            view: Some("Exit Comparison"),
            tour: Some("Tour/Lock"),
            verb: Some("Contrast Dates"),
            zoom: Some("Week"),
        };
    }
    if kind == Kind::OceanCargo {
        return ocean_cargo_keys(state, spec);
    }
    spec
}

fn ocean_cargo_keys(state: &crate::ui::ViewState, mut spec: WidgetKeys) -> WidgetKeys {
    let Some(c) = state
        .tracking
        .get(&state.widget().id)
        .map(|t| t.ocean_cargo)
    else {
        return spec;
    };
    if c.archive() {
        spec.verb = Some(if c.lanes {
            "Replay"
        } else if c.selected.is_none() {
            "Annual Lanes"
        } else {
            "Clear Lock"
        });
        if c.lanes {
            spec.tab = Some("Coast");
            spec.item = Some("Cursor North/South");
            spec.view = Some("Year");
            spec.tour = None;
            spec.zoom = Some("Cursor East/West");
        }
    }
    spec
}

/// Builds ordered `(key, label)` footer items for Active Widget / Fullscreen mode.
pub fn widget_footer_entries(kind: Kind, fullscreen: bool) -> Vec<(&'static str, &'static str)> {
    footer_from_keys(widget_keys(kind), fullscreen)
}

pub(crate) fn footer_from_keys(
    spec: WidgetKeys,
    fullscreen: bool,
) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::with_capacity(9);
    if spec.orbit {
        out.push(("WASD", "Orbit"));
    } else {
        if let Some(tab) = spec.tab {
            out.push(("A/D", tab));
        }
        if let Some(item) = spec.item {
            out.push(("W/S", item));
        }
    }
    if let Some(view) = spec.view {
        out.push(("V", view));
    }
    if let Some(tour) = spec.tour {
        out.push(("T", tour));
    }
    if let Some(verb) = spec.verb {
        out.push(("F", verb));
    }
    if let Some(zoom) = spec.zoom {
        out.push(("+/-", zoom));
    }
    out.push(("E", if fullscreen { "Back" } else { "Full" }));
    out.push(("R", "Replace"));
    out.push(("Esc", "Back"));
    out
}

/// Builds `(key, description)` lines for the "This Widget" column of the Help overlay.
pub fn widget_help_rows(kind: Kind) -> Vec<(&'static str, String)> {
    help_from_keys(widget_keys(kind))
}

pub(crate) fn help_from_keys(spec: WidgetKeys) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    if spec.orbit {
        rows.push(("WASD / ↑↓←→", "Orbit 3D camera yaw & pitch".into()));
    } else {
        if let Some(tab) = spec.tab {
            rows.push(("A/D  ←/→", format!("Switch {}", tab.to_lowercase())));
        }
        if let Some(item) = spec.item {
            rows.push(("W/S  ↑/↓", format!("Select {}", item.to_lowercase())));
        }
    }
    if let Some(view) = spec.view {
        rows.push(("V", format!("Cycle {}", view.to_lowercase())));
    }
    if let Some(tour) = spec.tour {
        rows.push(("T", tour.into()));
    }
    if let Some(verb) = spec.verb {
        rows.push(("F", verb.into()));
    }
    if let Some(zoom) = spec.zoom {
        rows.push(("+ / −", format!("Adjust {}", zoom.to_lowercase())));
    }
    if rows.is_empty() {
        rows.push(("Display only", "Enter/E toggles fullscreen".into()));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn shift(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::SHIFT)
    }

    #[test]
    fn caps_lock_wasd_moves_without_reordering_while_shift_arrows_reorder() {
        assert_eq!(
            resolve_desk(
                shift(KeyCode::Char('W')),
                FocusMode::Mainframe,
                false,
                Kind::Wireframe
            ),
            DeskIntent::MoveHighlight(Dir::Up)
        );
        assert_eq!(
            resolve_desk(
                shift(KeyCode::Up),
                FocusMode::Mainframe,
                false,
                Kind::Wireframe
            ),
            DeskIntent::ReorderSlot(Dir::Up)
        );
    }

    #[test]
    fn mainframe_routes_arrows_and_wasd_to_highlight_never_widget_ops() {
        for key in [
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Char('w'),
            KeyCode::Char('a'),
            KeyCode::Char('s'),
            KeyCode::Char('d'),
        ] {
            assert!(matches!(
                resolve_desk(ev(key), FocusMode::Mainframe, false, Kind::WeatherRadar),
                DeskIntent::MoveHighlight(_)
            ));
        }
        assert_eq!(
            resolve_desk(
                ev(KeyCode::Char('v')),
                FocusMode::Mainframe,
                false,
                Kind::WeatherRadar
            ),
            DeskIntent::CycleLayout
        );
        assert_eq!(
            resolve_desk(
                ev(KeyCode::Char('t')),
                FocusMode::Mainframe,
                false,
                Kind::WeatherRadar
            ),
            DeskIntent::ToggleRotation
        );
        assert_eq!(
            resolve_desk(
                ev(KeyCode::Char('f')),
                FocusMode::Mainframe,
                false,
                Kind::Flights
            ),
            DeskIntent::None
        );
    }

    #[test]
    fn active_widget_routes_wasd_and_action_keys_consistently_with_footer() {
        for &kind in crate::scenes::PANELS {
            let entries = widget_footer_entries(kind, false);
            let spec = widget_keys(kind);
            assert_eq!(is_interactive(kind), !matches!(spec, PASSIVE_KEYS));
            if spec.orbit {
                assert_eq!(
                    resolve_desk(ev(KeyCode::Char('w')), FocusMode::Widget, false, kind),
                    DeskIntent::Widget(WidgetOp::Orbit(0, -6))
                );
                assert_eq!(
                    resolve_desk(ev(KeyCode::Char('d')), FocusMode::Widget, false, kind),
                    DeskIntent::Widget(WidgetOp::Orbit(6, 0))
                );
            } else {
                assert_eq!(
                    resolve_desk(ev(KeyCode::Char('d')), FocusMode::Widget, false, kind)
                        == DeskIntent::Widget(WidgetOp::Tab(1)),
                    spec.tab.is_some()
                );
                assert_eq!(
                    resolve_desk(ev(KeyCode::Char('s')), FocusMode::Widget, false, kind)
                        == DeskIntent::Widget(WidgetOp::Item(1)),
                    spec.item.is_some()
                );
            }
            assert_eq!(
                entries.iter().any(|(k, _)| *k == "V"),
                spec.view.is_some(),
                "footer V mismatch for {kind:?}"
            );
            assert_eq!(
                entries.iter().any(|(k, _)| *k == "T"),
                spec.tour.is_some(),
                "footer T mismatch for {kind:?}"
            );
            assert_eq!(
                entries.iter().any(|(k, _)| *k == "F"),
                spec.verb.is_some(),
                "footer F mismatch for {kind:?}"
            );
        }
    }

    #[test]
    fn quit_uses_double_tap_q_and_instant_ctrl_q_or_ctrl_c() {
        assert_eq!(
            resolve_desk(
                ev(KeyCode::Char('q')),
                FocusMode::Mainframe,
                false,
                Kind::Stocks
            ),
            DeskIntent::QuitTap
        );
        assert_eq!(
            resolve_desk(
                KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL),
                FocusMode::Widget,
                false,
                Kind::Stocks
            ),
            DeskIntent::InstantQuit
        );
        assert_eq!(
            resolve_desk(
                KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
                FocusMode::Widget,
                true,
                Kind::Stocks
            ),
            DeskIntent::InstantQuit
        );
    }
}
