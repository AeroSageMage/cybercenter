use std::collections::BTreeMap;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};

use crate::model::Snapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Globe,
    Satellites,
    Flights,
    Threats,
    GlobalThreats,
    Stocks,
    Weather,
    Solar,
    Moon,
    System,
    Matrix,
    Code,
    Hex,
    Logs,
    Passwords,
    Randomart,
    Banners,
    Trees,
    Manuals,
    Files,
    Transfers,
    Ascii,
    Starfield,
    Wireframe,
    Plasma,
    Scope,
    PulseLog,
    Probe,
    Opsec,
    Seismology,
    WeatherRadar,
    Coastal,
    GridPulse,
    RiverGauge,
    AirQuality,
    StatusDeck,
    WaveWatch,
    YieldCurve,
    ReleaseRadar,
    AuroralOval,
    EarthContactSheet,
    RadioAbsorption,
    FireballArchive,
    ExoplanetAtlas,
    FlybyDesk,
    Magnetometer,
    EarthRotation,
    DartTsunami,
    SoundingDesk,
    MarsRelief,
    EclipseShadow,
    OceanDrifters,
    SolarButterfly,
    SaturnOccultation,
    SubsurfaceLab,
    SocketMatrix,
    PathPrism,
    PodForge,
    LanReef,
    TraceLab,
    LogRadar,
    BgpStorm,
    PatchGravity,
    TorMesh,
    CtFrontier,
    MempoolQuarry,
    OoniPressure,
    ClockOrrery,
    EhtArray,
    CosmicImpact,
    HarborClockwork,
    GridHum,
    GammaLab,
    RfFoundry,
    DsnNow,
    FleetRack,
    PolarIce,
    OceanCargo,
    CanyonRelief,
    TransitLab,
    Ridgecrest,
    Whodis,
    SolarRadio,
    AerosolPrism,
    GridEclipse,
    WaveSpectrum,
}

pub const PANELS: &[Kind] = &[
    Kind::Globe,
    Kind::Satellites,
    Kind::Flights,
    Kind::Threats,
    Kind::GlobalThreats,
    Kind::Seismology,
    Kind::Stocks,
    Kind::Weather,
    Kind::WeatherRadar,
    Kind::Solar,
    Kind::AuroralOval,
    Kind::Moon,
    Kind::System,
    Kind::Matrix,
    Kind::Code,
    Kind::Hex,
    Kind::Logs,
    Kind::Passwords,
    Kind::Randomart,
    Kind::Banners,
    Kind::Trees,
    Kind::Manuals,
    Kind::Files,
    Kind::Transfers,
    Kind::Ascii,
    Kind::Starfield,
    Kind::Wireframe,
    Kind::Plasma,
    Kind::Scope,
    Kind::PulseLog,
    Kind::Probe,
    Kind::Opsec,
    Kind::Coastal,
    Kind::GridPulse,
    Kind::RiverGauge,
    Kind::AirQuality,
    Kind::StatusDeck,
    Kind::WaveWatch,
    Kind::YieldCurve,
    Kind::ReleaseRadar,
    Kind::RadioAbsorption,
    Kind::EarthContactSheet,
    Kind::FireballArchive,
    Kind::ExoplanetAtlas,
    Kind::FlybyDesk,
    Kind::Magnetometer,
    Kind::EarthRotation,
    Kind::DartTsunami,
    Kind::SoundingDesk,
    Kind::MarsRelief,
    Kind::EclipseShadow,
    Kind::OceanDrifters,
    Kind::SolarButterfly,
    Kind::SaturnOccultation,
    Kind::SubsurfaceLab,
    Kind::SocketMatrix,
    Kind::PathPrism,
    Kind::PodForge,
    Kind::LanReef,
    Kind::TraceLab,
    Kind::LogRadar,
    Kind::BgpStorm,
    Kind::PatchGravity,
    Kind::TorMesh,
    Kind::CtFrontier,
    Kind::MempoolQuarry,
    Kind::OoniPressure,
    Kind::ClockOrrery,
    Kind::EhtArray,
    Kind::CosmicImpact,
    Kind::HarborClockwork,
    Kind::GridHum,
    Kind::GammaLab,
    Kind::RfFoundry,
    Kind::DsnNow,
    Kind::FleetRack,
    Kind::PolarIce,
    Kind::OceanCargo,
    Kind::CanyonRelief,
    Kind::TransitLab,
    Kind::Ridgecrest,
    Kind::Whodis,
    Kind::SolarRadio,
    Kind::AerosolPrism,
    Kind::GridEclipse,
    Kind::WaveSpectrum,
];

impl Kind {
    pub fn config_key(self) -> &'static str {
        const KEYS: &[&str] = &[
            "globe",
            "satellites",
            "flights",
            "threats",
            "global_threats",
            "stocks",
            "weather",
            "solar",
            "moon",
            "system",
            "matrix",
            "code",
            "hex",
            "logs",
            "passwords",
            "randomart",
            "banners",
            "trees",
            "manuals",
            "files",
            "transfers",
            "ascii",
            "starfield",
            "wireframe",
            "plasma",
            "scope",
            "pulse_log",
            "probe",
            "opsec",
            "seismology",
            "weather_radar",
            "coastal",
            "grid_pulse",
            "river_gauge",
            "air_quality",
            "status_deck",
            "wave_watch",
            "yield_curve",
            "release_radar",
            "auroral_oval",
            "earth_contact_sheet",
            "radio_absorption",
            "fireball_archive",
            "exoplanet_atlas",
            "flyby_desk",
            "magnetometer",
            "earth_rotation",
            "dart_tsunami",
            "sounding_desk",
            "mars_relief",
            "eclipse_shadow",
            "ocean_drifters",
            "solar_butterfly",
            "saturn_occultation",
            "subsurface_lab",
            "socket_matrix",
            "path_prism",
            "pod_forge",
            "lan_reef",
            "trace_lab",
            "log_radar",
            "bgp_storm",
            "patch_gravity",
            "tor_mesh",
            "ct_frontier",
            "mempool_quarry",
            "ooni_pressure",
            "clock_orrery",
            "eht_array",
            "cosmic_impact",
            "harbor_clockwork",
            "grid_hum",
            "gamma_lab",
            "rf_foundry",
            "dsn_now",
            "fleet_rack",
            "polar_ice",
            "ocean_cargo",
            "canyon_relief",
            "transit_lab",
            "ridgecrest",
            "whodis",
            "solar_radio",
            "aerosol_prism",
            "grid_eclipse",
            "wave_spectrum",
        ];
        KEYS[self as usize]
    }
    pub fn title(self) -> &'static str {
        const TITLES: &[&str] = &[
            "GLOBAL TRACKING",
            "ORBITAL OBJECTS",
            "AIR TRAFFIC",
            "NETWORK THREATS",
            "GLOBAL THREATS",
            "MARKET TAPE",
            "WEATHER",
            "SOLAR ACTIVITY",
            "LUNAR PHASE",
            "SYSTEM TELEMETRY",
            "MATRIX",
            "CODE RAIN",
            "HEX DUMP",
            "EVENT STREAM",
            "CIPHER STREAM",
            "RANDOMART",
            "BANNERS",
            "PROCESS TREE",
            "MANUAL",
            "FILE INDEX",
            "TRANSFERS",
            "ASCII ART",
            "STARFIELD",
            "WIREFRAME",
            "PLASMA",
            "AUDIO ANALYZER",
            "WORLD PULSE",
            "CUSTOM PROBE",
            "OPSEC MAINFRAME",
            "SEISMOLOGY",
            "WEATHER RADAR",
            "COASTAL SIGNAL",
            "GRID PULSE",
            "RIVER GAUGE",
            "AIR QUALITY",
            "STATUS DECK",
            "WAVE WATCH",
            "YIELD CURVE",
            "RELEASE RADAR",
            "AURORAL OVAL",
            "EARTH L1 EPIC",
            "HF ABSORPTION",
            "CNEOS BOLIDES",
            "EXOPLANET ATLAS",
            "ASTEROID FLYBY",
            "MAGNETOMETERS",
            "EARTH ROTATION",
            "DART TSUNAMI",
            "RADIOSONDE",
            "MARS MOLA 3D",
            "SOLAR ECLIPSE",
            "OCEAN DRIFTERS",
            "SOLAR BUTTERFLY",
            "SATURN RINGS",
            "SUBSURFACE LAB",
            "SOCKET MATRIX",
            "PATH PRISM",
            "POD FORGE",
            "LAN REEF",
            "TRACE LAB",
            "LOG RADAR",
            "BGP STORM",
            "PATCH GRAVITY",
            "TOR MESH",
            "CT FRONTIER",
            "MEMPOOL QUARRY",
            "OONI PRESSURE",
            "CLOCK ORRERY",
            "EHT VLBI ARRAY",
            "COSMIC IMPACT",
            "HARBOR BASIN",
            "GRID HUM ENF",
            "GAMMA LAB",
            "RF FOUNDRY",
            "NASA DSN NOW",
            "FLEET 42U RACK",
            "POLAR ICE",
            "OCEAN CARGO RADAR",
            "SEAFLOOR CANYON ATLAS",
            "KEPLER TRANSIT LAB",
            "RIDGECREST RUPTURE REPLAY",
            "WHODIS DOMAIN INTEL",
            "SOLAR RADIO REPLAY",
            "AEROSOL PRISM",
            "ECLIPSE GRID REPLAY",
            "WAVE SPECTRUM REPLAY",
        ];
        TITLES[self as usize]
    }

    pub fn description(self) -> &'static str {
        const DESCRIPTIONS: &[&str] = &[
            "Orbital, air and network overlays",
            "Earth and orbital paths",
            "World airspace and flight details",
            "Source reports and NetAPI vectors",
            "World threat grid, country map, IP stream",
            "Quotes and price history",
            "Conditions and seven-day outlook",
            "Solar disc and space weather",
            "Phase and illumination",
            "CPU, memory, processes and I/O",
            "Falling glyphs",
            "Source listing",
            "Hexadecimal byte stream",
            "Generated event log",
            "Character stream",
            "Fingerprint pattern",
            "Block lettering",
            "Process hierarchy",
            "Keyboard reference",
            "File listing",
            "Transfer meters",
            "Animated spacecraft",
            "Depth projection",
            "Parametric mesh",
            "Interference field",
            "Audio deck: wave, FFT, XY, waterfall, radial, VU, 3D",
            "Cross-feed alerts and signal bus",
            "Declarative HTTP/JSON metric",
            "Mainframe breach: 3D maze, 4D pipes, glitch term, 0-day, onion",
            "Earthquakes, active & subsea volcanoes, tectonic plate shifts",
            "Live Doppler weather radar and tropical cyclone PIP tracker",
            "NOAA tide gauge and predicted water levels",
            "Great Britain generation mix and carbon-intensity forecast",
            "USGS river flow and water level over the past day",
            "Modeled air pollution: US AQI and particles",
            "Official GitHub, Cloudflare, and npm service status",
            "NOAA buoy wave height, dominant period, and direction",
            "U.S. Treasury daily par yields by maturity",
            "Public GitHub stable releases, npm latest tags and recent PyPI uploads",
            "NOAA OVATION aurora forecast: North & South polar maps + meridian profile",
            "NASA DSCOVR EPIC full-disk sunlit Earth photography, contact sheet & timelapse",
            "NOAA SWPC D-RAP global HF radio absorption 3D globe, 2D terminator map & band rail",
            "NASA/JPL CNEOS bolide archive: 3D airburst globe, UTC timeline & atmospheric profile",
            "NASA Exoplanet Archive nearby systems (<=15 pc): 2.5D HZ orbits, 3D star map & comparator",
            "NASA/JPL CAD close approaches: 3D Earth-Moon NEO corridor, TDB range & hazard matrix",
            "USGS 1-minute ground magnetometers (CMO/BOU/TUC): coils, 3D hodogram & GIC dB/dt",
            "USNO/IERS Bulletin A polar wobble gimbal, 3D Chandler helix, UT1-UTC & day length",
            "NOAA NDBC/NCEI DART deep-ocean tsunami buoys, 3D abyssal risers & Tohoku 2011 ref",
            "Global 00Z/12Z upper-air radiosonde Skew-T/Log-P, wind hodograph & 3D wind spiral",
            "NASA MGS MOLA 16-ppd Mars 3D terrain relief (Olympus Mons & Hebes Chasma) + transects",
            "NASA/GSFC 3D solar eclipse umbra globe, corona/ring optics & 2027/2024 ground tracks",
            "NOAA AOML Global Drifter Program live Iridium buoys, 3D ocean globe & eddy current roses",
            "NASA Marshall 140-year sunspot butterfly spectrogram, 3D solar magnetic dynamo & cycle lab",
            "Cassini UVIS 3D Saturn ring system optical depth, EUV occultation laser & gap optics",
            "Perseverance RIMFAX Jezero 3D GPR trench & Apollo 15/17 lunar borehole thermal lab",
            "2.5D MDF socket patch-bay with NetAPI threat join, PID FD spine & radial port matrix",
            "Drag-orbit 3D path-jitter optical tunnel, split-horizon DNS prism & TLS/RDAP chamber",
            "Concentric hex-cell container honeycomb, Linux cgroup v2 PSI scope & port topology",
            "Drag-orbit 3D hexagonal ARP/NDP subnet floor, OUI vendor ledger & new-MAC sonar",
            "OTLP critical-path span engine, interactive latency wind tunnel & kernel lockbreaker",
            "Split-horizon 4-lane log burst spectrogram, EWMA+MAD Z-score radar & redacted stream",
            "RIPEstat BGP/RPKI & IODA v2: 16x16 /8 Hilbert churn matrix & Jacquard AS-path loom",
            "CISA KEV + FIRST EPSS: 3D stepped exploitation gravity well & munitions cartridge rack",
            "Tor Project Onionoo: 3D Guard/Middle/Exit torus, circuit chords & Nakamoto ASN gauge",
            "Certificate Transparency RFC 6962: 3D binary Merkle pyramid, CA press & xn-- watch",
            "Mempool.space: 3D isometric hydraulic fee-strata block press & confirmation quarry",
            "OONI Explorer: 3D geological censorship fault-plane core samples & test matrix",
            "RFC 5905 UDP/123 SNTP chronometer escapement dial, Allan stability & 13-root hex",
            "Event Horizon Telescope 2017 M87* (u,v) aperture, live PSF synthesis & 3D baselines",
            "NMDB neutron monitors & 3D Pierre Auger 25ns Cherenkov air-shower tank cascade",
            "Fintraffic Baltic/Finland AIS Admiralty basin with 19.47° Kelvin wakes & quay berth",
            "Zero-network pure-Rust Goertzel 50/60 Hz ENF phasor synchroscope & deviation spiral",
            "BfS ODL / EURDEP ambient gamma 3D NaI(Tl) scintillation crystal & autoradiograph",
            "SDR rtl_tcp / wideband I/Q 3D resonant-cavity RF mesa, I/Q constellation & waterfall",
            "NASA JPL Deep Space Network 3D parabolic Cassegrain dish gantries & -170dBm rack",
            "Agentless 42U datacenter 3D chassis elevation, NDJSON fleet forge & ToR fabric",
            "NOAA/NSIDC paired polar ice concentration, seasonal extent and historical comparison",
            "Live Kystverket Norway & Fintraffic Gulf of Finland commercial AIS + US coastal lanes",
            "NOAA ETOPO 2022 3D seafloor canyon relief & linked Monterey/Hudson transects",
            "NASA Kepler Q2 photometry, per-passage waterfall and phase-folded transit light curves",
            "USGS 2019 Ridgecrest 3D subsurface finite-fault slip replay & first-week aftershock catalog",
            "Whodis v2 domain investigation: 3D attribution citadel, 6-axis diagnostics radar, DNS/stack & pivot graph",
            "NASA Wind/WAVES RAD2 3D volumetric RF spectrogram terrain, spectrum & channel history",
            "NASA AERONET 3D dispersive optical crystal prism, 5-band AOD pillars & UTC observations",
            "EIA 2024 solar eclipse 3D generation-mix prism bank, signed storage wells & hourly curves",
            "NOAA NDBC 46026 3D ocean spectral energy ridge waterfall, frequency slice & swell partitions",
        ];
        DESCRIPTIONS[self as usize]
    }

    pub fn source_key(self) -> Option<&'static str> {
        match self {
            Self::OceanCargo => Some("ocean_ais"),
            Self::Whodis => Some("whodis"),
            Self::Satellites => Some("satellites"),
            Self::Flights => Some("flights"),
            Self::Threats | Self::GlobalThreats => Some("threats"),
            Self::Seismology => Some("seismology"),
            Self::Stocks => Some("stocks"),
            Self::Weather => Some("weather"),
            Self::WeatherRadar => Some("radar"),
            Self::Solar => Some("solar"),
            Self::AuroralOval => Some("aurora"),
            Self::EarthContactSheet => Some("earth-epic"),
            Self::RadioAbsorption => Some("drap"),
            Self::FireballArchive => Some("fireballs"),
            Self::ExoplanetAtlas => Some("exoplanets"),
            Self::FlybyDesk => Some("flyby"),
            Self::Magnetometer => Some("magnetometer"),
            Self::EarthRotation => Some("earth_rotation"),
            Self::DartTsunami => Some("dart"),
            Self::SoundingDesk => Some("sounding"),
            Self::OceanDrifters => Some("drifters"),
            Self::Coastal => Some("coastal"),
            Self::GridPulse => Some("grid"),
            Self::RiverGauge => Some("river"),
            Self::AirQuality => Some("air"),
            Self::StatusDeck => Some("service-status"),
            Self::WaveWatch => Some("wave"),
            Self::YieldCurve => Some("treasury"),
            Self::ReleaseRadar => Some("releases"),
            Self::Moon => Some("moon"),
            Self::System => Some("system"),
            Self::Probe => Some("probe"),
            other => crate::ext_registry::source_key(other),
        }
    }

    pub fn is_interactive(self) -> bool {
        crate::keymap::is_interactive(self)
    }
}

pub struct SceneState<'a> {
    pub tick: u64,
    pub clock: u64,
    pub seed: u64,
    pub rotation: u64,
    pub mesh: crate::mesh::Mesh,
    pub camera: crate::input::OrbitCamera,
    pub scope_mode: crate::scope::ScopeMode,
    pub plasma_mode: crate::plasma::PlasmaMode,
    pub plasma_salt: u64,
    pub starfield_mode: crate::starfield::StarfieldMode,
    pub starfield_salt: u64,
    pub matrix_mode: crate::matrix::MatrixMode,
    pub matrix_salt: u64,
    pub air_projection: crate::map_proj::AirProjection,
    pub opsec_ctrl: crate::opsec::OpsecCtrl,
    pub global_threat_ctrl: crate::global_threats::GlobalThreatCtrl,
    pub seismic_ctrl: crate::seismology::SeismicCtrl,
    pub radar_ctrl: crate::radar_view::RadarCtrl,
    pub aurora_ctrl: crate::aurora_view::AuroraCtrl,
    pub accent: Color,
    pub ascii: bool,
    pub reduced_color: bool,
    pub reactive: bool,
    pub telemetry_page: crate::telemetry::Page,
    pub telemetry_ctrl: crate::telemetry::TelemetryCtrl,
    pub tracking: Option<&'a crate::tracking::Tracking>,
    pub audio: Option<&'a crate::audio::AudioFrame>,
    pub signals: Option<&'a crate::signals::SignalBus>,
    pub probe: Option<&'a crate::probe::ProbeSpec>,
    pub observer: (&'a str, f64, f64),
    pub demo: bool,
    pub snapshots: &'a dyn crate::model::SnapshotLookup,
}

impl<'a> SceneState<'a> {
    #[cfg(test)]
    pub(crate) fn demo_for_test(
        snapshots: &'a dyn crate::model::SnapshotLookup,
        tracking: &'a crate::tracking::Tracking,
    ) -> Self {
        Self {
            tick: 120,
            clock: 1_791_072_300,
            seed: 42,
            rotation: 0,
            mesh: crate::mesh::Mesh::Torus,
            camera: crate::input::OrbitCamera::default(),
            scope_mode: crate::scope::ScopeMode::default(),
            plasma_mode: crate::plasma::PlasmaMode::default(),
            plasma_salt: 0,
            starfield_mode: crate::starfield::StarfieldMode::default(),
            starfield_salt: 0,
            matrix_mode: crate::matrix::MatrixMode::default(),
            matrix_salt: 0,
            air_projection: crate::map_proj::AirProjection::default(),
            opsec_ctrl: crate::opsec::OpsecCtrl::default(),
            global_threat_ctrl: crate::global_threats::GlobalThreatCtrl::default(),
            seismic_ctrl: crate::seismology::SeismicCtrl::default(),
            radar_ctrl: crate::radar_view::RadarCtrl::default(),
            aurora_ctrl: crate::aurora_view::AuroraCtrl::default(),
            accent: Color::Green,
            ascii: false,
            reduced_color: false,
            reactive: false,
            telemetry_page: crate::telemetry::Page::Overview,
            telemetry_ctrl: crate::telemetry::TelemetryCtrl::default(),
            tracking: Some(tracking),
            audio: None,
            signals: None,
            probe: None,
            observer: ("San Francisco", 37.7749, -122.4194),
            demo: true,
            snapshots,
        }
    }
}

pub fn render(buf: &mut Buffer, rect: Rect, kind: Kind, state: &SceneState) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    match kind {
        Kind::Globe => globe(buf, rect, state),
        Kind::Satellites => satellite_board(buf, rect, state),
        Kind::Flights => flight_board(buf, rect, state),
        Kind::Threats => threat_board(buf, rect, state),
        Kind::GlobalThreats => global_threat_board(buf, rect, state),
        Kind::System => host_board(buf, rect, state),
        Kind::Coastal => crate::coastal_view::render(buf, rect, state),
        Kind::GridPulse => crate::grid_view::render(buf, rect, state),
        Kind::RiverGauge => crate::river_view::render(buf, rect, state),
        Kind::AirQuality => crate::air_view::render(buf, rect, state),
        Kind::StatusDeck => crate::status_view::render(buf, rect, state),
        Kind::WaveWatch => crate::wave_view::render(buf, rect, state),
        Kind::YieldCurve => crate::treasury_view::render(buf, rect, state),
        Kind::ReleaseRadar => crate::release_view::render(buf, rect, state),
        Kind::Stocks | Kind::Weather | Kind::Solar | Kind::Moon => feed(buf, rect, kind, state),
        Kind::Matrix => {
            crate::matrix::render(buf, rect, state, state.matrix_mode, state.matrix_salt)
        }
        Kind::Code => code(buf, rect, state),
        Kind::Hex => hex(buf, rect, state),
        Kind::Logs => logs(buf, rect, state),
        Kind::Passwords => passwords(buf, rect, state),
        Kind::Randomart => randomart(buf, rect, state),
        Kind::Banners => banners(buf, rect, state),
        Kind::Trees => trees(buf, rect, state),
        Kind::Manuals => manuals(buf, rect),
        Kind::Files => files(buf, rect, state),
        Kind::Transfers => transfers(buf, rect, state),
        Kind::Ascii => ascii_art(buf, rect, state),
        Kind::Starfield => {
            crate::starfield::render(buf, rect, state, state.starfield_mode, state.starfield_salt)
        }
        Kind::Wireframe => crate::ascii_scenes::wireframe(buf, rect, state),
        Kind::Plasma => crate::plasma::render(buf, rect, state),
        Kind::Scope => crate::scope::render(buf, rect, state),
        Kind::PulseLog => pulse_board(buf, rect, state),
        Kind::Probe => probe_board(buf, rect, state),
        Kind::Opsec => crate::opsec::render(buf, rect, state),
        Kind::Seismology => seismology_board(buf, rect, state),
        Kind::WeatherRadar => radar_board(buf, rect, state),
        Kind::AuroralOval => crate::aurora_view::render_ctrl(buf, rect, state, state.aurora_ctrl),
        Kind::EarthContactSheet => crate::earth_contact_view::render(buf, rect, state),
        Kind::RadioAbsorption => crate::radio_view::render(buf, rect, state),
        Kind::FireballArchive => crate::fireball_view::render(buf, rect, state),
        Kind::ExoplanetAtlas => crate::exoplanet_view::render(buf, rect, state),
        Kind::FlybyDesk => crate::flyby_view::render(buf, rect, state),
        Kind::Magnetometer => crate::magnetometer_view::render(buf, rect, state),
        Kind::EarthRotation => crate::earth_rotation_view::render(buf, rect, state),
        Kind::DartTsunami => crate::dart_view::render(buf, rect, state),
        Kind::SoundingDesk => crate::sounding_view::render(buf, rect, state),
        Kind::MarsRelief => crate::mars_view::render(buf, rect, state),
        Kind::EclipseShadow => crate::eclipse_view::render(buf, rect, state),
        Kind::OceanDrifters => crate::drifters_view::render(buf, rect, state),
        Kind::SolarButterfly => crate::butterfly_view::render(buf, rect, state),
        Kind::SaturnOccultation => crate::saturn_uvis_view::render(buf, rect, state),
        Kind::SubsurfaceLab => crate::subsurface_view::render(buf, rect, state),
        Kind::PolarIce => crate::polar_ice_view::render(buf, rect, state),
        Kind::OceanCargo => crate::ocean_cargo_view::render(buf, rect, state),
        Kind::CanyonRelief => crate::canyon_relief::render(buf, rect, state),
        Kind::TransitLab => crate::transit_lab::render(buf, rect, state),
        Kind::Ridgecrest => crate::ridgecrest::render(buf, rect, state),
        Kind::Whodis => crate::whodis_view::render(buf, rect, state),
        Kind::SolarRadio => crate::solar_radio::render(buf, rect, state),
        Kind::AerosolPrism => crate::aerosol_prism::render(buf, rect, state),
        Kind::GridEclipse => crate::grid_eclipse::render(buf, rect, state),
        Kind::WaveSpectrum => crate::wave_spectrum::render(buf, rect, state),
        other if crate::ext_registry::is_ext_kind(other) => {
            crate::ext_registry::render(buf, rect, other, state)
        }
        Kind::SocketMatrix
        | Kind::PathPrism
        | Kind::PodForge
        | Kind::LanReef
        | Kind::TraceLab
        | Kind::LogRadar
        | Kind::BgpStorm
        | Kind::PatchGravity
        | Kind::TorMesh
        | Kind::CtFrontier
        | Kind::MempoolQuarry
        | Kind::OoniPressure
        | Kind::ClockOrrery
        | Kind::EhtArray
        | Kind::CosmicImpact
        | Kind::HarborClockwork
        | Kind::GridHum
        | Kind::GammaLab
        | Kind::RfFoundry
        | Kind::DsnNow
        | Kind::FleetRack => crate::ext_registry::render(buf, rect, kind, state),
    }
}

fn seismology_board(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let report = state
        .snapshots
        .get("seismology")
        .and_then(|s| s.seismic.as_deref());
    crate::seismology::render(buf, rect, report, state);
}

fn radar_board(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let report = state
        .snapshots
        .get("radar")
        .and_then(|s| s.radar.as_deref());
    crate::radar_view::render(buf, rect, report, state);
}

fn pulse_board(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let fallback = crate::signals::SignalBus::default();
    let bus = state.signals.unwrap_or(&fallback);
    crate::pulse_view::render(buf, rect, bus, state.clock, state.ascii);
}

fn probe_board(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let Some((snapshot, top)) = observed_feed(buf, rect, state, "probe") else {
        return;
    };
    let area = below(rect, top);
    crate::probe_view::render(buf, area, state.probe, snapshot, state.ascii);
}

fn ink(state: &SceneState, color: Color) -> Color {
    if state.reduced_color {
        Color::White
    } else {
        crate::theme::ink(color)
    }
}

fn put(buf: &mut Buffer, rect: Rect, x: usize, y: usize, text: &str, color: Color) {
    if x >= rect.width as usize || y >= rect.height as usize {
        return;
    }
    buf.set_stringn(
        rect.x + x as u16,
        rect.y + y as u16,
        text,
        rect.width as usize - x,
        Style::default().fg(color),
    );
}

fn hash(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn system_host<'a>(state: &SceneState<'a>) -> Option<&'a crate::metrics::Host> {
    state.snapshots.get("system")?.host.as_deref()
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn format_rate(rate: f64) -> String {
    format!("{}/s", format_bytes(rate.max(0.0) as u64))
}

fn log_clock(clock: u64) -> String {
    if clock == 0 {
        "--:--:--".into()
    } else {
        format!(
            "{:02}:{:02}:{:02}",
            clock / 3600 % 24,
            clock / 60 % 60,
            clock % 60
        )
    }
}

fn globe(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    crate::holo::geo::render_globe(buf, rect, state);
}

fn below(rect: Rect, rows: usize) -> Rect {
    let n = (rows as u16).min(rect.height);
    Rect::new(rect.x, rect.y + n, rect.width, rect.height - n)
}

fn observed_feed<'a>(
    buf: &mut Buffer,
    rect: Rect,
    state: &'a SceneState,
    key: &str,
) -> Option<(&'a Snapshot, usize)> {
    let Some(snapshot) = state.snapshots.get(key) else {
        empty_feed(buf, rect, state, "AWAITING SOURCE");
        return None;
    };
    if let Some(error) = &snapshot.error {
        put(buf, rect, 1, 0, error, ink(state, Color::Yellow));
    }
    if !snapshot.has_observations() {
        empty_feed(buf, rect, state, "SOURCE UNAVAILABLE");
        return None;
    }
    Some((snapshot, usize::from(snapshot.error.is_some())))
}

fn satellite_board(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let Some((snapshot, top)) = observed_feed(buf, rect, state, "satellites") else {
        return;
    };

    let track = state.tracking.cloned().unwrap_or_default();
    if track.radar {
        let area = below(rect, top);
        let idx = track.index(snapshot, state.tick);
        let obs = crate::pass_radar::Observer {
            name: state.observer.0,
            lat: state.observer.1,
            lon: state.observer.2,
        };
        crate::pass_radar::render(buf, area, &snapshot.points, idx, obs, state.ascii);
        return;
    }
    if !track.table
        && (rect.height >= 11 || snapshot.points.first().is_some_and(|p| p.orbit.is_some()))
    {
        let area = Rect::new(
            rect.x,
            rect.y + top as u16,
            rect.width,
            rect.height.saturating_sub(top as u16),
        );
        if !area.is_empty() {
            crate::maps::render(buf, area, Kind::Satellites, state, snapshot);
        }
        return;
    }
    let count = snapshot.points.len();
    let compact = rect.width < 50;
    let title = if compact {
        format!("{count} OBJECTS")
    } else {
        format!("ORBITAL OBJECTS / {count} TRACKED")
    };
    put(buf, rect, 1, top, &title, ink(state, Color::Cyan));
    let header = if compact {
        "OBJECT        ALT KM"
    } else {
        "OBJECT                 LAT      LON     ALT KM"
    };
    put(buf, rect, 1, top + 1, header, ink(state, Color::White));
    let rows = (rect.height as usize).saturating_sub(top + 3);
    let (offset, locked) = track.selection(snapshot, state.tick);
    draw_list_tour_pill(buf, rect, top, locked, state);
    for row in 0..rows.min(count) {
        let point = &snapshot.points[(offset + row) % count];
        let line = satellite_row(point, rect.width);
        let col = if row == 0 { Color::Green } else { Color::Cyan };
        put(buf, rect, 1, top + 2 + row, &line, ink(state, col));
    }
    if count == 0 {
        put(
            buf,
            rect,
            1,
            top + 2,
            "NO OBJECTS MATCH SELECTION",
            ink(state, Color::DarkGray),
        );
    }
    satellite_track(buf, rect, state, snapshot, top);
    list_hint(buf, rect, state, track.table);
}

fn satellite_row(point: &crate::model::Point, width: u16) -> String {
    if width < 50 {
        let name_width = (width as usize).saturating_sub(11).min(12);
        let label = clipped_label(&point.label, name_width);
        format!("{label:<name_width$} {:>8.1}", point.value)
    } else {
        let label = clipped_label(&point.label, 20);
        format!(
            "{label:<20} {:>7.2}  {:>7.2}  {:>8.1}",
            point.lat, point.lon, point.value
        )
    }
}

fn satellite_track(
    buf: &mut Buffer,
    rect: Rect,
    state: &SceneState,
    snapshot: &Snapshot,
    top: usize,
) {
    if rect.width < 20 || rect.height as usize <= top + 4 {
        return;
    }
    let y = rect.height as usize - 1;
    let width = rect.width.saturating_sub(3) as usize;
    put(
        buf,
        rect,
        1,
        y,
        &"-".repeat(width),
        ink(state, Color::DarkGray),
    );
    for point in snapshot.points.iter().take(100) {
        let x = ((point.lon + 180.0).rem_euclid(360.0) / 360.0 * width as f64) as usize;
        put(
            buf,
            rect,
            1 + x.min(width.saturating_sub(1)),
            y,
            "*",
            ink(state, Color::Yellow),
        );
    }
}

fn flight_board(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let Some((snapshot, top)) = observed_feed(buf, rect, state, "flights") else {
        return;
    };

    let track = state.tracking.cloned().unwrap_or_default();
    if track.radar {
        let area = below(rect, top);
        let idx = track.index(snapshot, state.tick);
        let obs = crate::pass_radar::Observer {
            name: state.observer.0,
            lat: state.observer.1,
            lon: state.observer.2,
        };
        crate::pass_radar::render(buf, area, &snapshot.points, idx, obs, state.ascii);
        return;
    }
    if !track.table
        && (rect.height >= 11
            || snapshot
                .points
                .first()
                .is_some_and(|p| p.aircraft.is_some()))
    {
        let area = Rect::new(
            rect.x,
            rect.y + top as u16,
            rect.width,
            rect.height.saturating_sub(top as u16),
        );
        if !area.is_empty() {
            crate::maps::render(buf, area, Kind::Flights, state, snapshot);
        }
        return;
    }
    let compact = rect.width < 50;
    let title = if compact {
        format!("{} AIRCRAFT", snapshot.points.len())
    } else {
        format!("AIRCRAFT / {} IN RESPONSE", snapshot.points.len())
    };
    put(buf, rect, 1, top, &title, ink(state, Color::Yellow));
    let header = if compact {
        "CALLSIGN       M/S"
    } else {
        "CALLSIGN              LAT      LON     SPEED M/S"
    };
    put(buf, rect, 1, top + 1, header, ink(state, Color::White));
    let rows = (rect.height as usize).saturating_sub(top + 2);
    if snapshot.points.is_empty() {
        put(
            buf,
            rect,
            1,
            top + 2,
            "NO AIRCRAFT IN RESPONSE",
            ink(state, Color::DarkGray),
        );
        return;
    }
    let (offset, locked) = track.selection(snapshot, state.tick);
    draw_list_tour_pill(buf, rect, top, locked, state);
    for row in 0..rows.min(snapshot.points.len()) {
        let point = &snapshot.points[(offset + row) % snapshot.points.len()];
        let line = flight_row(point, rect.width);
        let col = if row == 0 {
            Color::Green
        } else {
            Color::Yellow
        };
        put(buf, rect, 1, top + 2 + row, &line, ink(state, col));
    }
    list_hint(buf, rect, state, track.table);
}

fn draw_list_tour_pill(buf: &mut Buffer, rect: Rect, top: usize, locked: bool, state: &SceneState) {
    use crate::theme::{AMBER, BAR, BASE, TEAL, bold, write};
    use ratatui::style::Modifier;
    if rect.width < 26 || rect.height as usize <= top {
        return;
    }
    let y = rect.y + top as u16;
    let pill = Rect::new(rect.right().saturating_sub(7), y, 6, 1);
    let tag = if locked { "[LOCK]" } else { "[TOUR]" };
    let style = if state.reduced_color {
        if locked {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED)
        } else {
            Style::default().fg(Color::White)
        }
    } else if locked {
        bold(BASE).bg(AMBER)
    } else {
        bold(TEAL).bg(BAR)
    };
    buf.set_style(pill, style);
    write(buf, pill, tag, style);
}

pub(crate) fn tracked_list_hits(
    rect: Rect,
    kind: Kind,
    state: &SceneState,
) -> (Option<Rect>, Vec<(Rect, u16)>) {
    let key = match kind {
        Kind::Satellites => "satellites",
        Kind::Flights => "flights",
        _ => return (None, Vec::new()),
    };
    let Some(snapshot) = state.snapshots.get(key) else {
        return (None, Vec::new());
    };
    if !snapshot.has_observations() || snapshot.points.is_empty() {
        return (None, Vec::new());
    }
    let top = usize::from(snapshot.error.is_some());
    let track = state.tracking.cloned().unwrap_or_default();
    if track.radar {
        return (None, Vec::new());
    }
    if !track.table {
        let map = Rect::new(
            rect.x,
            rect.y + top as u16,
            rect.width,
            rect.height.saturating_sub(top as u16),
        );
        let pill = crate::maps::tour_pill_rect(map);
        return ((!pill.is_empty()).then_some(pill), Vec::new());
    }
    let tour = (rect.width >= 26 && rect.height as usize > top)
        .then(|| Rect::new(rect.right().saturating_sub(7), rect.y + top as u16, 6, 1));
    let pad = if kind == Kind::Satellites { 3 } else { 2 };
    let rows = (rect.height as usize).saturating_sub(top + pad);
    let offset = track.index(snapshot, state.tick);
    let count = snapshot.points.len();
    let mut hits = Vec::with_capacity(rows.min(count));
    for r in 0..rows.min(count) {
        let y = rect.y + (top + 2 + r) as u16;
        if y < rect.bottom() {
            let idx = (offset + r) % count;
            hits.push((Rect::new(rect.x, y, rect.width, 1), idx as u16));
        }
    }
    (tour, hits)
}

fn list_hint(buf: &mut Buffer, r: Rect, state: &SceneState, enabled: bool) {
    if enabled && r.width >= 28 && r.height >= 5 {
        let line = crate::theme::row(r, r.height - 1);
        for x in line.left()..line.right() {
            buf[(x, line.y)].set_char(' ');
        }
        put(
            buf,
            line,
            0,
            0,
            "W/S/Click Pick   V Map   T Lock/Tour",
            ink(state, Color::DarkGray),
        );
    }
}

fn flight_row(point: &crate::model::Point, width: u16) -> String {
    if width < 50 {
        let name_width = (width as usize).saturating_sub(11).min(12);
        let label = clipped_label(&point.label, name_width);
        format!("{label:<name_width$} {:>8}", crate::maps::speed(point))
    } else {
        let label = clipped_label(&point.label, 20);
        format!(
            "{label:<20} {:>7.2}  {:>7.2}  {:>9}",
            point.lat,
            point.lon,
            crate::maps::speed(point)
        )
    }
}

fn clipped_label(label: &str, width: usize) -> String {
    label.chars().take(width).collect()
}

fn global_threat_board(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let Some((snapshot, top)) = observed_feed(buf, rect, state, "threats") else {
        return;
    };
    if let Some(report) = snapshot.threats.as_deref() {
        crate::global_threats::render(buf, below(rect, top), report, state);
        return;
    }
    put(
        buf,
        rect,
        1,
        top,
        "AWAITING NETAPI GLOBAL THREAT FEED",
        ink(state, Color::DarkGray),
    );
}

fn threat_board(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let Some((snapshot, top)) = observed_feed(buf, rect, state, "threats") else {
        return;
    };
    if let Some(report) = snapshot.threats.as_deref() {
        crate::threat_view::render(buf, below(rect, top), report, state);
        return;
    }
    put(
        buf,
        rect,
        1,
        top,
        if rect.width < 50 {
            "REPORTED HITS"
        } else {
            "SOURCE REPORTS / INDICATORS"
        },
        ink(state, Color::Magenta),
    );
    let max_hits = snapshot
        .lines
        .iter()
        .filter_map(|line| reported_hits(line))
        .max()
        .unwrap_or(0);
    let rows = (rect.height as usize).saturating_sub(top + 1);
    for (index, line) in snapshot.lines.iter().take(rows).enumerate() {
        let y = top + 1 + index;
        if let Some(hits) = reported_hits(line) {
            threat_hit_row(buf, rect, state, y, line, hits, max_hits);
        } else {
            put(buf, rect, 1, y, line, ink(state, Color::White));
        }
    }
}

fn reported_hits(line: &str) -> Option<u64> {
    let value = line.strip_suffix(" HITS")?.split_whitespace().last()?;
    value.parse().ok()
}

fn threat_hit_row(
    buf: &mut Buffer,
    rect: Rect,
    state: &SceneState,
    y: usize,
    line: &str,
    hits: u64,
    max_hits: u64,
) {
    let width = if rect.width < 50 {
        rect.width.saturating_sub(20).min(6)
    } else {
        rect.width.saturating_sub(36)
    } as usize;
    let filled = if max_hits == 0 {
        0
    } else {
        ((hits as f64 / max_hits as f64) * width as f64).round() as usize
    };
    let bar = if state.ascii { '#' } else { '█' };
    let bars: String = std::iter::repeat_n(bar, filled.min(width)).collect();
    let count = format!("{hits} HITS");
    let label_width = (rect.width as usize).saturating_sub(count.len() + width + 3);
    let label = clipped_label(
        line.split_whitespace().next().unwrap_or_default(),
        label_width,
    );
    put(
        buf,
        rect,
        1,
        y,
        &format!("{label:<label_width$} {count} {bars}"),
        ink(state, Color::Magenta),
    );
}

#[cfg(test)]
fn is_land(lat: f64, lon: f64) -> bool {
    let lat_idx = ((90.0 - lat).clamp(0.0, 179.0)) as usize;
    let lon_idx = ((lon + 180.0).rem_euclid(360.0)) as usize;
    crate::holo::geo::mask_is_land(crate::holo::geo::land_mask(), lat_idx, lon_idx)
}

fn feed(buf: &mut Buffer, rect: Rect, kind: Kind, state: &SceneState) {
    if kind == Kind::Solar {
        if state.aurora_ctrl.solar_page == crate::aurora_view::SolarPage::HfRadio {
            crate::radio_view::render(buf, rect, state);
            return;
        }
        if let Some(view) = state.aurora_ctrl.solar_page.aurora_view() {
            let mut ctrl = state.aurora_ctrl;
            ctrl.view = view;
            crate::aurora_view::render_ctrl(buf, rect, state, ctrl);
            return;
        }
    }
    let key = kind.source_key().unwrap_or_default();
    let Some(snap) = state.snapshots.get(key) else {
        empty_feed(buf, rect, state, "AWAITING SOURCE");
        return;
    };
    if let Some(error) = &snap.error {
        put(buf, rect, 1, 0, error, ink(state, Color::Yellow));
    }
    let start = usize::from(snap.error.is_some());
    if snap.lines.is_empty() {
        let msg = if snap.error.is_some() {
            "SOURCE UNAVAILABLE"
        } else {
            "AWAITING RECORDS"
        };
        empty_feed(buf, rect, state, msg);
        return;
    }
    render_feed_view(buf, rect, kind, state, snap, start);
}

fn render_feed_view(
    buf: &mut Buffer,
    rect: Rect,
    kind: Kind,
    state: &SceneState,
    snap: &Snapshot,
    start: usize,
) {
    let area = below(rect, start);
    match kind {
        Kind::Solar => crate::solar_view::render(buf, area, state, snap),
        Kind::Weather if !snap.weather.is_empty() => {
            crate::weather_view::render(buf, area, state, snap);
        }
        Kind::Stocks => crate::stocks_view::render(buf, area, snap, state),
        Kind::Moon => crate::moon_view::render(buf, area, snap, state),
        _ => feed_lines(buf, rect, kind, state, snap, start),
    }
}

fn feed_lines(
    buf: &mut Buffer,
    rect: Rect,
    kind: Kind,
    state: &SceneState,
    snap: &Snapshot,
    start: usize,
) {
    let color = match kind {
        Kind::Weather => Color::Cyan,
        Kind::Solar => Color::Yellow,
        Kind::Moon => Color::White,
        _ => Color::Green,
    };
    for (i, line) in snap
        .lines
        .iter()
        .take(rect.height.saturating_sub(start as u16) as usize)
        .enumerate()
    {
        put(buf, rect, 1, start + i, line, ink(state, color));
    }
}

fn host_board(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let Some((snap, top)) = observed_feed(buf, rect, state, "system") else {
        return;
    };
    let area = below(rect, top);
    if let Some(host) = snap.host.as_deref() {
        crate::telemetry::render(buf, area, state, host);
    } else {
        crate::telemetry::legacy(buf, area, snap, state.ascii);
    }
}

fn empty_feed(buf: &mut Buffer, rect: Rect, state: &SceneState, label: &str) {
    let cy = rect.height as usize / 2;
    put(
        buf,
        rect,
        1,
        cy.saturating_sub(1),
        label,
        ink(state, Color::DarkGray),
    );
    let width = rect.width.saturating_sub(3) as usize;
    let scan = (state.tick / 3) as usize % width.max(1);
    for x in 0..width {
        let mark = if state.ascii {
            if x == scan {
                "*"
            } else if x % 3 == 0 {
                "."
            } else {
                "-"
            }
        } else if x == scan {
            "◆"
        } else if x % 3 == 0 {
            "·"
        } else {
            "─"
        };
        put(
            buf,
            rect,
            x + 1,
            cy + 1,
            mark,
            ink(
                state,
                if x == scan {
                    Color::Cyan
                } else {
                    Color::DarkGray
                },
            ),
        );
    }
}

fn code(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    const LINES: &[&str] = &[
        "fn trace(signal: &mut Stream) {",
        "  let origin = signal.source();",
        "  for packet in signal.iter() {",
        "    let route = mesh.resolve(packet);",
        "    if route.verified() {",
        "      archive.write(packet.hash());",
        "      telemetry.emit(route.latency());",
        "    }",
        "  }",
        "}",
        "",
        "// watching the wire...",
    ];
    for y in 0..rect.height as usize {
        let idx = (y + (state.tick / 18) as usize) % LINES.len();
        let line = format!("{:03} {}", idx + 1, LINES[idx]);
        put(
            buf,
            rect,
            1,
            y,
            &line,
            ink(
                state,
                if LINES[idx].trim().starts_with("//") {
                    Color::DarkGray
                } else {
                    Color::Cyan
                },
            ),
        );
    }
}

fn hex(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    for y in 0..rect.height as usize {
        let address = ((y as u64 + state.tick / 4) * 16) & 0xffff;
        let mut line = format!("{:04X}  ", address);
        for x in 0..((rect.width as usize).saturating_sub(12) / 3).min(16) {
            line.push_str(&format!(
                "{:02X} ",
                hash(state.seed ^ address ^ x as u64) & 255
            ));
        }
        put(
            buf,
            rect,
            0,
            y,
            &line,
            ink(
                state,
                if y % 4 == 0 {
                    Color::White
                } else {
                    Color::Cyan
                },
            ),
        );
    }
}

fn logs(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    if !state.demo {
        live_logs(buf, rect, state);
        return;
    }
    const EVENTS: &[&str] = &[
        "ROUTE VERIFIED",
        "BEACON RECEIVED",
        "CACHE ROTATED",
        "PEER DISCOVERED",
        "LINK NOMINAL",
        "FRAME DECODED",
        "HANDSHAKE COMPLETE",
        "EACCES permission denied",
        "ETIMEDOUT connection timed out",
        "EPIPE broken pipe",
        "ENOENT no such file or directory",
    ];
    for y in 0..rect.height as usize {
        let n = hash(state.seed ^ (state.tick / 12 + y as u64));
        let line = format!(
            "{:02}:{:02}:{:02}  {}",
            (n / 3600) % 24,
            (n / 60) % 60,
            n % 60,
            EVENTS[n as usize % EVENTS.len()]
        );
        put(
            buf,
            rect,
            0,
            y,
            &line,
            ink(
                state,
                if n.is_multiple_of(7) {
                    Color::Yellow
                } else {
                    Color::Green
                },
            ),
        );
    }
}

struct LiveLog {
    clock: u64,
    tag: &'static str,
    text: String,
    color: Color,
}

fn live_logs(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let rows = live_log_rows(state);
    if rows.is_empty() {
        put(
            buf,
            rect,
            1,
            0,
            "Awaiting live event telemetry",
            ink(state, Color::DarkGray),
        );
        return;
    }
    for (y, row) in rows.iter().take(rect.height as usize).enumerate() {
        let line = format!("{} {:<4} {}", log_clock(row.clock), row.tag, row.text);
        put(buf, rect, 0, y, &line, ink(state, row.color));
    }
}

fn live_log_rows(state: &SceneState) -> Vec<LiveLog> {
    let mut rows = Vec::new();
    state
        .snapshots
        .visit(&mut |key, snap| rows.push(snapshot_log(key, snap)));
    if let Some(bus) = state.signals {
        rows.extend(bus.pulses.iter_recent(64).map(pulse_log));
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.clock));
    rows
}

fn snapshot_log(key: &str, snap: &Snapshot) -> LiveLog {
    let clock = snap.observed.max(snap.fetched);
    if let Some(error) = &snap.error {
        return LiveLog {
            clock,
            tag: "ERR",
            text: format!("{key} FEED ERROR: {}", crate::model::sanitize(error)),
            color: Color::Yellow,
        };
    }
    let source = if snap.source.is_empty() {
        "local snapshot".into()
    } else {
        crate::model::sanitize(&snap.source)
    };
    LiveLog {
        clock,
        tag: "FEED",
        text: format!(
            "{key} {source} · {} records · {} points",
            snap.lines.len(),
            snap.points.len()
        ),
        color: Color::Cyan,
    }
}

fn pulse_log(event: &crate::signals::PulseEvent) -> LiveLog {
    let color = match event.severity {
        crate::signals::Severity::Info => Color::Green,
        crate::signals::Severity::Warn => Color::Yellow,
        crate::signals::Severity::Crit => Color::Magenta,
    };
    LiveLog {
        clock: event.clock,
        tag: event.severity.tag(),
        text: format!("{} {}", event.source.tag(), event.summary()),
        color,
    }
}

fn passwords(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789!@#$%&*";
    for y in 0..rect.height as usize {
        let mut line = String::new();
        for x in 0..rect.width.saturating_sub(2) as usize {
            if x % 5 == 4 {
                line.push(' ');
                continue;
            }
            let n = hash(state.seed ^ ((x as u64) << 24) ^ y as u64 ^ (state.tick / 3));
            line.push(ALPHABET[n as usize % ALPHABET.len()] as char);
        }
        put(
            buf,
            rect,
            1,
            y,
            &line,
            ink(
                state,
                if y % 3 == 0 {
                    Color::Magenta
                } else {
                    Color::Cyan
                },
            ),
        );
    }
}

fn randomart(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let chars: Vec<char> = " .o+=*BOX@%&#/^".chars().collect();
    for y in 0..rect.height as usize {
        let mut line = String::new();
        for x in 0..rect.width as usize {
            let n = hash(state.seed ^ (x as u64 * 17) ^ (y as u64 * 977) ^ (state.tick / 30));
            line.push(chars[((n & 7) + ((x ^ y) % 3) as u64) as usize % chars.len()]);
        }
        put(buf, rect, 0, y, &line, ink(state, Color::Magenta));
    }
}

fn banners(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let art = [
        " ██████╗██╗   ██╗██████╗ ███████╗██████╗ ",
        "██╔════╝╚██╗ ██╔╝██╔══██╗██╔════╝██╔══██╗",
        "██║      ╚████╔╝ ██████╔╝█████╗  ██████╔╝",
        "██║       ╚██╔╝  ██╔══██╗██╔══╝  ██╔══██╗",
        "╚██████╗   ██║   ██████╔╝███████╗██║  ██║",
        " ╚═════╝   ╚═╝   ╚═════╝ ╚══════╝╚═╝  ╚═╝",
    ];
    for (i, line) in art.iter().enumerate() {
        put(
            buf,
            rect,
            1,
            i + 1,
            line,
            ink(
                state,
                if i % 2 == 0 {
                    Color::Cyan
                } else {
                    Color::Magenta
                },
            ),
        );
    }
    put(
        buf,
        rect,
        2,
        9,
        "C O N T R O L   C E N T E R",
        ink(state, Color::White),
    );
}

fn trees(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    if !state.demo {
        live_trees(buf, rect, state);
        return;
    }
    const ROWS: &[&str] = &[
        "root",
        "├─ kernel",
        "│  ├─ scheduler",
        "│  └─ memory",
        "├─ network",
        "│  ├─ orbital",
        "│  ├─ aviation",
        "│  └─ telemetry",
        "└─ display",
        "   ├─ compositor",
        "   └─ animation",
    ];
    for (y, line) in ROWS.iter().enumerate().take(rect.height as usize) {
        put(
            buf,
            rect,
            1,
            y,
            line,
            ink(
                state,
                if line.contains('├') {
                    Color::Cyan
                } else {
                    Color::Green
                },
            ),
        );
    }
}

fn live_trees(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let Some(tasks) = live_tasks(state) else {
        put(
            buf,
            rect,
            1,
            0,
            "Awaiting live process telemetry",
            ink(state, Color::DarkGray),
        );
        return;
    };
    put(
        buf,
        rect,
        1,
        0,
        "TREE     PID     CPU%       RSS S COMMAND",
        ink(state, Color::White),
    );
    let rows = rect.height.saturating_sub(1) as usize;
    for (row, (index, depth)) in task_tree_order(tasks).into_iter().take(rows).enumerate() {
        let task = &tasks[index];
        put(
            buf,
            rect,
            1,
            row + 1,
            &task_row(task, depth),
            ink(state, task_color(task)),
        );
    }
}

fn live_tasks<'a>(state: &SceneState<'a>) -> Option<&'a [crate::metrics::Task]> {
    let tasks = system_host(state)?.tasks.as_slice();
    (!tasks.is_empty()).then_some(tasks)
}

fn task_tree_order(tasks: &[crate::metrics::Task]) -> Vec<(usize, usize)> {
    let positions: BTreeMap<u32, usize> = tasks
        .iter()
        .enumerate()
        .map(|(index, task)| (task.pid, index))
        .collect();
    let mut children: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    let mut roots = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        if task.ppid != task.pid && positions.contains_key(&task.ppid) {
            children.entry(task.ppid).or_default().push(index);
        } else {
            roots.push(index);
        }
    }
    sort_task_indices(&mut roots, tasks);
    for child in children.values_mut() {
        sort_task_indices(child, tasks);
    }
    let mut out = Vec::with_capacity(tasks.len());
    for index in roots {
        walk_task_tree(index, 0, tasks, &children, &mut out);
    }
    out
}

fn sort_task_indices(indices: &mut [usize], tasks: &[crate::metrics::Task]) {
    indices.sort_by(|&a, &b| compare_tasks(&tasks[a], &tasks[b]));
}

fn compare_tasks(a: &crate::metrics::Task, b: &crate::metrics::Task) -> std::cmp::Ordering {
    b.cpu
        .unwrap_or(-1.0)
        .total_cmp(&a.cpu.unwrap_or(-1.0))
        .then_with(|| b.rss.cmp(&a.rss))
        .then_with(|| a.pid.cmp(&b.pid))
}

fn walk_task_tree(
    index: usize,
    depth: usize,
    tasks: &[crate::metrics::Task],
    children: &BTreeMap<u32, Vec<usize>>,
    out: &mut Vec<(usize, usize)>,
) {
    out.push((index, depth));
    if depth >= 6 {
        return;
    }
    if let Some(child) = children.get(&tasks[index].pid) {
        for &index in child {
            walk_task_tree(index, depth + 1, tasks, children, out);
        }
    }
}

fn task_row(task: &crate::metrics::Task, depth: usize) -> String {
    let indent = "  ".repeat(depth.min(6));
    format!(
        "{indent}├─ {:<6} {:>5.1} {:>9} {} {}",
        task.pid,
        task.cpu.unwrap_or(0.0),
        format_bytes(task.rss.unwrap_or(0)),
        task.state,
        clipped_label(&task_command(task), 44)
    )
}

fn task_command(task: &crate::metrics::Task) -> String {
    if task.cmdline.is_empty() {
        task.name.clone()
    } else {
        task.cmdline.clone()
    }
}

fn task_color(task: &crate::metrics::Task) -> Color {
    if task.cpu.unwrap_or(0.0) >= 50.0 {
        Color::Magenta
    } else if task.state == 'R' {
        Color::Green
    } else {
        Color::Cyan
    }
}

fn manuals(buf: &mut Buffer, rect: Rect) {
    const ROWS: &[&str] = &[
        "CONTROL CENTER(1)",
        "",
        "NAVIGATION",
        "  Tab / Shift-Tab  select pane",
        "  Enter            expand pane",
        "  L                toggle rotation",
        "  Space            pause motion",
        "  I                inspect source",
        "  ?                help",
        "  Q                quit",
        "",
        "DATA",
        "  Source and age are shown in",
        "  the inspector for each feed.",
    ];
    for (y, line) in ROWS.iter().enumerate().take(rect.height as usize) {
        put(buf, rect, 1, y, line, Color::White);
    }
}

fn files(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    if !state.demo {
        live_files(buf, rect, state);
        return;
    }
    const NAMES: &[&str] = &[
        "/var/log/telemetry.log",
        "/srv/orbit/ephemeris.dat",
        "/proc/net/route",
        "/sys/class/thermal",
        "/srv/maps/geodesic.idx",
        "/var/cache/feeds",
        "/etc/control/config.toml",
    ];
    for y in 0..rect.height as usize {
        let name = NAMES[(y + (state.tick / 60) as usize) % NAMES.len()];
        put(
            buf,
            rect,
            1,
            y,
            &format!("{:06X}  {}", hash(state.seed ^ y as u64) & 0xffffff, name),
            ink(state, Color::Cyan),
        );
    }
}

#[derive(Clone)]
struct FileEntry {
    kind: &'static str,
    size: u64,
    name: String,
}

struct DirCache {
    at: std::time::Instant,
    entries: Vec<FileEntry>,
}

thread_local! {
    static CWD_FILES: std::cell::RefCell<Option<DirCache>> = const { std::cell::RefCell::new(None) };
}

fn live_files(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    if crate::dvr::in_replay() {
        put(
            buf,
            rect,
            1,
            0,
            "LIVE-ONLY  [BLACK BOX REPLAY ACTIVE — CWD NOT RECORDED]",
            ink(state, Color::Yellow),
        );
        return;
    }
    let entries = cached_cwd_entries();
    if entries.is_empty() {
        put(
            buf,
            rect,
            1,
            0,
            "No visible entries in current working directory",
            ink(state, Color::DarkGray),
        );
        return;
    }
    put(
        buf,
        rect,
        1,
        0,
        "TYPE   SIZE      NAME",
        ink(state, Color::White),
    );
    for (row, entry) in entries
        .iter()
        .take(rect.height.saturating_sub(1) as usize)
        .enumerate()
    {
        let line = format!(
            "{:<5}  {:>8}  {}",
            entry.kind,
            format_bytes(entry.size),
            crate::model::sanitize(&entry.name)
        );
        let color = if entry.kind == "DIR" {
            Color::Yellow
        } else {
            Color::Cyan
        };
        put(buf, rect, 1, row + 1, &line, ink(state, color));
    }
}

fn cached_cwd_entries() -> Vec<FileEntry> {
    CWD_FILES.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some(cached) = cache
            .as_ref()
            .filter(|entry| entry.at.elapsed() < std::time::Duration::from_secs(5))
        {
            return cached.entries.clone();
        }
        let entries = read_cwd_entries();
        *cache = Some(DirCache {
            at: std::time::Instant::now(),
            entries: entries.clone(),
        });
        entries
    })
}

fn read_cwd_entries() -> Vec<FileEntry> {
    let Ok(dir) = std::fs::read_dir(".") else {
        return Vec::new();
    };
    let mut entries: Vec<_> = dir
        .take(512)
        .filter_map(Result::ok)
        .filter_map(file_entry)
        .collect();
    entries.sort_by(file_sort);
    entries.truncate(128);
    entries
}

fn file_entry(entry: std::fs::DirEntry) -> Option<FileEntry> {
    let name = entry.file_name().into_string().ok()?;
    if hidden_or_secret(&name) {
        return None;
    }
    let metadata = entry.metadata().ok()?;
    Some(FileEntry {
        kind: file_kind(&metadata),
        size: metadata.len(),
        name,
    })
}

fn hidden_or_secret(name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    lower.contains("secret") || secret_key_name(&lower)
}

fn secret_key_name(lower: &str) -> bool {
    [".key", ".pem"]
        .iter()
        .any(|suffix| lower.ends_with(*suffix))
        || ["id_rsa", "id_dsa", "id_ed25519"]
            .iter()
            .any(|prefix| lower.starts_with(*prefix))
}

fn file_kind(metadata: &std::fs::Metadata) -> &'static str {
    if metadata.file_type().is_symlink() {
        "LINK"
    } else if metadata.is_dir() {
        "DIR"
    } else if metadata.is_file() {
        "FILE"
    } else {
        "OTHER"
    }
}

fn file_sort(a: &FileEntry, b: &FileEntry) -> std::cmp::Ordering {
    (b.kind == "DIR")
        .cmp(&(a.kind == "DIR"))
        .then_with(|| a.name.cmp(&b.name))
}

fn transfers(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    if !state.demo {
        live_transfers(buf, rect, state);
        return;
    }
    const LABELS: &[&str] = &["UPLINK", "DOWNLINK", "MESH", "ARCHIVE", "SYNC"];
    for y in 0..rect.height.min(10) as usize {
        let label = LABELS[y % LABELS.len()];
        let value =
            ((state.tick / (3 + y as u64) + hash(state.seed ^ y as u64) % 60) % 100) as usize;
        let width = rect.width.saturating_sub(20) as usize;
        let fill = value * width / 100;
        let bar = format!(
            "{}{}",
            "█".repeat(fill),
            "░".repeat(width.saturating_sub(fill))
        );
        put(
            buf,
            rect,
            1,
            y,
            &format!("{:8} [{}] {:02}%", label, bar, value),
            ink(
                state,
                if value > 80 {
                    Color::Magenta
                } else {
                    Color::Cyan
                },
            ),
        );
    }
}

struct TransferRow {
    label: String,
    rate: f64,
}

fn live_transfers(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    let rows = system_host(state).map_or_else(Vec::new, transfer_rows);
    if rows.is_empty() {
        put(
            buf,
            rect,
            1,
            0,
            "Awaiting live transfer telemetry",
            ink(state, Color::DarkGray),
        );
        return;
    }
    put(
        buf,
        rect,
        1,
        0,
        "CHANNEL         LIVE THROUGHPUT",
        ink(state, Color::White),
    );
    let max = rows.iter().map(|row| row.rate).fold(0.0_f64, f64::max);
    for (y, row) in rows
        .iter()
        .take(rect.height.saturating_sub(1) as usize)
        .enumerate()
    {
        put(
            buf,
            rect,
            1,
            y + 1,
            &transfer_line(row, max, rect.width, state.ascii),
            ink(state, transfer_color(row, max)),
        );
    }
}

fn transfer_rows(host: &crate::metrics::Host) -> Vec<TransferRow> {
    let mut rows = Vec::new();
    if let Some(interfaces) = &host.interfaces {
        push_transfer_rows(&mut rows, "NET", interfaces, "RX", "TX");
    }
    if let Some(disks) = &host.disks {
        push_transfer_rows(&mut rows, "DSK", disks, "R", "W");
    }
    rows
}

fn push_transfer_rows(
    rows: &mut Vec<TransferRow>,
    prefix: &str,
    devices: &[crate::metrics::Device],
    incoming: &str,
    outgoing: &str,
) {
    for device in devices.iter().take(8) {
        rows.push(TransferRow {
            label: format!("{prefix} {} {incoming}", device.name),
            rate: device.rate.incoming.unwrap_or(0.0),
        });
        rows.push(TransferRow {
            label: format!("{prefix} {} {outgoing}", device.name),
            rate: device.rate.outgoing.unwrap_or(0.0),
        });
    }
}

fn transfer_line(row: &TransferRow, max: f64, width: u16, ascii: bool) -> String {
    let bar_width = usize::from(width.saturating_sub(34)).clamp(4, 40);
    let filled = if max > 0.0 {
        ((row.rate / max * bar_width as f64).round() as usize).min(bar_width)
    } else {
        0
    };
    let (filled_char, empty_char) = if ascii { ('#', '-') } else { ('█', '░') };
    let bar = format!(
        "{}{}",
        filled_char.to_string().repeat(filled),
        empty_char.to_string().repeat(bar_width - filled)
    );
    let label = format!("{:<15}", clipped_label(&row.label, 15));
    format!("{label} [{bar}] {:>10}", format_rate(row.rate))
}

fn transfer_color(row: &TransferRow, max: f64) -> Color {
    if max > 0.0 && row.rate >= max {
        Color::Yellow
    } else {
        Color::Cyan
    }
}

fn ascii_art(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    const SHIP: &[&str] = &[
        r"       /\       ",
        r"  ____/  \____  ",
        r" /            \ ",
        r"| [O]      [O] |",
        r" \____/\/\____/ ",
    ];
    let span = rect.width.saturating_sub(18).max(1) as u64;
    let x = (state.tick / 3 + state.seed % span) % span;
    let y = rect.height.saturating_sub(5) as usize / 2;
    for row in 0..rect.height as usize {
        for col in 0..rect.width as usize {
            if hash(state.seed ^ ((col as u64 + state.tick / 4) << 12) ^ row as u64)
                .is_multiple_of(71)
            {
                put(buf, rect, col, row, ".", ink(state, Color::DarkGray));
            }
        }
    }
    for (i, line) in SHIP.iter().enumerate() {
        put(buf, rect, x as usize, y + i, line, ink(state, Color::Cyan));
    }
    if rect.height > 8 {
        put(
            buf,
            rect,
            1,
            rect.height as usize - 1,
            "[  ORBITAL CINEMA  ]",
            ink(state, Color::Magenta),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Point;

    fn scene_state<'a>(
        demo: bool,
        ascii: bool,
        snapshots: &'a BTreeMap<String, Snapshot>,
        signals: Option<&'a crate::signals::SignalBus>,
    ) -> SceneState<'a> {
        SceneState {
            tick: 0,
            clock: 1_791_072_000,
            seed: 1,
            rotation: 0,
            tracking: None,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            audio: None,
            signals,
            probe: None,
            observer: ("San Francisco", 37.77, -122.42),
            demo,
            mesh: Default::default(),
            camera: Default::default(),
            scope_mode: Default::default(),
            plasma_mode: Default::default(),
            plasma_salt: 0,
            starfield_mode: Default::default(),
            starfield_salt: 0,
            matrix_mode: Default::default(),
            matrix_salt: 0,
            air_projection: Default::default(),
            opsec_ctrl: Default::default(),
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
            accent: crate::theme::MINT,
            ascii,
            reduced_color: true,
            reactive: false,
            snapshots,
        }
    }

    fn render_text(
        kind: Kind,
        width: u16,
        height: u16,
        ascii: bool,
        demo: bool,
        snapshots: &BTreeMap<String, Snapshot>,
        signals: Option<&crate::signals::SignalBus>,
    ) -> String {
        let state = scene_state(demo, ascii, snapshots, signals);
        let rect = Rect::new(0, 0, width, height);
        let mut buffer = Buffer::empty(rect);
        render(&mut buffer, rect, kind, &state);
        buffer
            .content
            .chunks(width.max(1) as usize)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn live_panel_text(
        kind: Kind,
        snapshots: &BTreeMap<String, Snapshot>,
        signals: Option<&crate::signals::SignalBus>,
        width: u16,
        height: u16,
    ) -> String {
        render_text(kind, width, height, true, false, snapshots, signals)
    }

    fn panel_text(
        kind: Kind,
        snapshot: Option<Snapshot>,
        width: u16,
        height: u16,
        ascii: bool,
    ) -> String {
        let mut snapshots = BTreeMap::new();
        if let Some(snapshot) = snapshot {
            snapshots.insert(kind.source_key().unwrap().into(), snapshot);
        }
        render_text(kind, width, height, ascii, true, &snapshots, None)
    }

    #[test]
    fn geography_and_hash_are_stable() {
        assert!(is_land(40.0, -100.0));
        assert!(!is_land(0.0, -140.0));
        assert_eq!(hash(42), hash(42));
    }

    #[test]
    fn distinct_boards_use_observed_fields() {
        let satellite = Snapshot {
            points: vec![Point {
                lat: 12.25,
                lon: -42.5,
                label: "ISS".into(),
                value: 408.0,
                ..Point::default()
            }],
            ..Snapshot::default()
        };
        let flight = Snapshot {
            points: vec![Point {
                lat: 37.8,
                lon: -122.3,
                label: "FL123".into(),
                value: 220.0,
                ..Point::default()
            }],
            ..Snapshot::default()
        };
        let threat = Snapshot {
            lines: vec![
                "SANS TOP SOURCES    1".into(),
                "192.0.2.1     42 HITS".into(),
            ],
            ..Snapshot::default()
        };
        let sat = panel_text(Kind::Satellites, Some(satellite), 80, 10, true);
        let air = panel_text(Kind::Flights, Some(flight), 80, 10, true);
        let net = panel_text(Kind::Threats, Some(threat), 80, 10, true);
        assert!(sat.contains("ISS") && sat.contains("408.0") && sat.contains("ORBITAL"));
        assert!(air.contains("FL123") && air.contains("220.0") && air.contains("SPEED M/S"));
        assert!(net.contains("192.0.2.1") && net.contains("42 HITS") && net.contains('#'));
        assert!(!sat.contains("RADAR") && !air.contains("RADAR") && !net.contains("RADAR"));
    }

    #[test]
    fn missing_feeds_and_small_rectangles_stay_bounded() {
        for kind in [Kind::Satellites, Kind::Flights, Kind::Threats] {
            assert!(panel_text(kind, None, 40, 8, true).contains("AWAITING SOURCE"));
            for (width, height) in [(1, 1), (8, 3), (19, 7)] {
                let _ = panel_text(kind, Some(Snapshot::default()), width, height, true);
            }
        }
    }

    #[test]
    fn compact_boards_keep_values_visible() {
        let satellite = Snapshot {
            points: vec![Point {
                lat: 12.25,
                lon: -42.5,
                label: "LONG-SATELLITE-LABEL-123".into(),
                value: 408.0,
                ..Point::default()
            }],
            ..Snapshot::default()
        };
        let flight = Snapshot {
            points: vec![Point {
                lat: 37.8,
                lon: -122.3,
                label: "LONG-FLIGHT-CALLSIGN-123".into(),
                value: 220.0,
                ..Point::default()
            }],
            ..Snapshot::default()
        };
        let threat = Snapshot {
            lines: vec![
                "SANS TOP SOURCES    1".into(),
                "192.0.2.1     42 HITS".into(),
            ],
            ..Snapshot::default()
        };
        let sat = panel_text(Kind::Satellites, Some(satellite), 27, 8, true);
        let air = panel_text(Kind::Flights, Some(flight), 27, 8, true);
        let net = panel_text(Kind::Threats, Some(threat), 27, 8, true);
        assert!(sat.contains("408.0") && sat.contains("ALT KM"));
        assert!(air.contains("220.0") && air.contains("M/S"));
        assert!(net.contains("42 HITS") && net.contains('#'));
        assert!(!sat.contains("12.25") && !air.contains("37.80"));
    }

    fn host_snapshot(host: crate::metrics::Host) -> Snapshot {
        Snapshot {
            id: "system".into(),
            source: "test host metrics".into(),
            observed: 100,
            fetched: 100,
            host: Some(std::sync::Arc::new(host)),
            ..Snapshot::default()
        }
    }

    fn sources_with_host(host: crate::metrics::Host) -> BTreeMap<String, Snapshot> {
        BTreeMap::from([("system".into(), host_snapshot(host))])
    }

    #[test]
    fn live_trees_render_real_process_rows_and_honest_fallback() {
        let host = crate::metrics::Host {
            tasks: vec![
                crate::metrics::Task {
                    pid: 4243,
                    ppid: 4242,
                    state: 'S',
                    name: "child".into(),
                    cpu: Some(99.0),
                    rss: Some(1024),
                    ..crate::metrics::Task::default()
                },
                crate::metrics::Task {
                    pid: 4242,
                    ppid: 1,
                    state: 'R',
                    name: "worker".into(),
                    cmdline: "worker --live".into(),
                    cpu: Some(12.5),
                    rss: Some(2 * 1024 * 1024),
                    ..crate::metrics::Task::default()
                },
            ],
            ..crate::metrics::Host::default()
        };
        let shown = live_panel_text(Kind::Trees, &sources_with_host(host), None, 90, 8);
        assert!(shown.contains("4242"));
        assert!(shown.contains("12.5"));
        assert!(shown.contains("2.0 MiB"));
        assert!(shown.contains("worker --live"));
        assert!(shown.find("worker --live") < shown.find("child"));

        let empty = sources_with_host(crate::metrics::Host::default());
        let waiting = live_panel_text(Kind::Trees, &empty, None, 80, 6);
        assert!(waiting.contains("Awaiting live process telemetry"));
    }

    #[test]
    fn live_transfers_render_real_interface_and_disk_rates() {
        let host = crate::metrics::Host {
            interfaces: Some(vec![crate::metrics::Device {
                name: "eth0".into(),
                rate: crate::metrics::Traffic {
                    incoming: Some(1024.0),
                    outgoing: Some(2048.0),
                },
                ..crate::metrics::Device::default()
            }]),
            disks: Some(vec![crate::metrics::Device {
                name: "sda".into(),
                rate: crate::metrics::Traffic {
                    incoming: Some(4096.0),
                    outgoing: Some(8192.0),
                },
                ..crate::metrics::Device::default()
            }]),
            ..crate::metrics::Host::default()
        };
        let shown = live_panel_text(Kind::Transfers, &sources_with_host(host), None, 90, 10);
        assert!(shown.contains("NET eth0 RX"));
        assert!(shown.contains("NET eth0 TX"));
        assert!(shown.contains("DSK sda R"));
        assert!(shown.contains("DSK sda W"));
        assert!(shown.contains("1.0 KiB/s"));
        assert!(shown.contains("8.0 KiB/s"));
        assert!(shown.contains('#'));

        let high = TransferRow {
            label: "high".into(),
            rate: 200.0,
        };
        let low = TransferRow {
            label: "low".into(),
            rate: 100.0,
        };
        assert_eq!(
            transfer_line(&high, 200.0, 64, true).matches('#').count(),
            30
        );
        assert_eq!(
            transfer_line(&low, 200.0, 64, true).matches('#').count(),
            15
        );
    }

    #[test]
    fn live_logs_render_signal_events_and_snapshot_status() {
        let mut signals = crate::signals::SignalBus::default();
        signals.pulses.push(crate::signals::PulseEvent::new(
            101,
            crate::signals::Severity::Warn,
            crate::signals::PulseSource::Host,
            Some(Kind::System),
            "worker pressure high",
        ));
        let mut snapshots = sources_with_host(crate::metrics::Host::default());
        snapshots.insert(
            "flights".into(),
            Snapshot {
                id: "flights".into(),
                observed: 99,
                error: Some("upstream timeout".into()),
                ..Snapshot::default()
            },
        );
        let shown = live_panel_text(Kind::Logs, &snapshots, Some(&signals), 100, 10);
        assert!(shown.contains("WARN HOST worker pressure high"));
        assert!(shown.contains("system test host metrics"));
        assert!(shown.contains("flights FEED ERROR: upstream timeout"));
        assert!(!shown.contains("ROUTE VERIFIED"));
    }

    #[test]
    fn live_files_render_real_cwd_entries_without_dotfiles() {
        let empty = BTreeMap::new();
        let shown = live_panel_text(Kind::Files, &empty, None, 100, 40);
        assert!(shown.contains("TYPE"));
        assert!(shown.contains("Cargo.toml"));
        assert!(shown.contains("src"));
        assert!(shown.contains("FILE"));
        assert!(shown.contains("DIR"));
        assert!(!shown.contains(".git"));
        assert!(!shown.contains(".env"));
    }

    #[test]
    fn kind_registry_arrays_match_panels_and_serde_keys() {
        let mut seen = std::collections::BTreeSet::new();
        for &kind in PANELS {
            assert!(
                seen.insert(kind as usize),
                "duplicate Kind in PANELS: {kind:?}"
            );
            assert!(!kind.title().is_empty());
            assert!(!kind.description().is_empty());
            let serde_key = serde_json::to_string(&kind).unwrap();
            assert_eq!(
                serde_key,
                format!("\"{}\"", kind.config_key()),
                "Kind::{kind:?} config_key drift"
            );
        }
        assert_eq!(seen.len(), PANELS.len());
    }

    #[test]
    fn live_globe_reports_empty_or_failed_feeds() {
        let empty = BTreeMap::new();
        let waiting = live_panel_text(Kind::Globe, &empty, None, 90, 14);
        assert!(waiting.contains("AWAITING LIVE FEEDS"));
        assert!(!waiting.contains("000 CONTACTS"));

        let mut failed = BTreeMap::new();
        failed.insert(
            "satellites".into(),
            Snapshot {
                error: Some("upstream timeout".into()),
                ..Snapshot::default()
            },
        );
        let shown = live_panel_text(Kind::Globe, &failed, None, 100, 14);
        assert!(shown.contains("FEED ERROR: upstream timeout"));
    }

    #[test]
    fn solar_aurora_view_renders_even_when_solar_snapshot_is_missing_or_failed() {
        let mut aurora = Snapshot::default();
        crate::aurora_view::demo(&mut aurora, 7);
        let mut failed_solar = Snapshot {
            error: Some("SWPC solar outage".into()),
            ..Snapshot::default()
        };
        failed_solar.lines.clear();
        for snapshots in [
            BTreeMap::from([("aurora".into(), aurora.clone())]),
            BTreeMap::from([("aurora".into(), aurora), ("solar".into(), failed_solar)]),
        ] {
            let mut state = scene_state(false, true, &snapshots, None);
            state.aurora_ctrl.solar_page = crate::aurora_view::SolarPage::TwinPoles;
            let rect = Rect::new(0, 0, 80, 22);
            let mut buf = Buffer::empty(rect);
            render(&mut buf, rect, Kind::Solar, &state);
            let text: String = buf.content.iter().map(|cell| cell.symbol()).collect();
            assert!(text.contains("AURORAL OVAL"), "{text}");
            assert!(!text.contains("AWAITING SOURCE"), "{text}");
            assert!(!text.contains("SOURCE UNAVAILABLE"), "{text}");
        }
    }
}
