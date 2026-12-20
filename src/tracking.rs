use crate::{keymap::WidgetOp, model::Snapshot, scenes::Kind};

/// Highest manual map zoom step: `2^4` = 16x.
const MAX_ZOOM_STEP: i8 = 4;
pub const DWELL: u64 = 270;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EarthView {
    #[default]
    FullDisk,
    ContactSheet,
}

impl EarthView {
    pub const fn toggle(self) -> Self {
        match self {
            Self::FullDisk => Self::ContactSheet,
            Self::ContactSheet => Self::FullDisk,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EarthCtrl {
    pub view: EarthView,
    pub frame: Option<usize>,
    pub timelapse: bool,
    pub show_hud: bool,
    pub zoom_step: u8,
}

impl Default for EarthCtrl {
    fn default() -> Self {
        Self {
            view: EarthView::FullDisk,
            frame: None,
            timelapse: false,
            show_hud: true,
            zoom_step: 0,
        }
    }
}

impl EarthCtrl {
    pub(crate) fn resolved_frame(self, len: usize, tick: u64) -> usize {
        if len == 0 {
            return 0;
        }
        if self.timelapse {
            return ((tick / 45) as usize) % len;
        }
        self.frame.unwrap_or(len - 1) % len
    }

    pub(crate) fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            0 => 1.0,
            1 => 1.45,
            _ => 2.0,
        }
    }

    pub(crate) fn action(&mut self, len: usize, tick: u64, op: WidgetOp) {
        match op {
            WidgetOp::Tab(_) | WidgetOp::View => self.view = self.view.toggle(),
            WidgetOp::Item(delta) if len > 0 => {
                let cur = self.resolved_frame(len, tick);
                let step = if delta >= 0 { 1 } else { len - 1 };
                self.frame = Some((cur + step) % len);
                self.timelapse = false;
            }
            WidgetOp::Tour => {
                if self.timelapse {
                    self.frame = Some(self.resolved_frame(len, tick));
                    self.timelapse = false;
                } else {
                    self.timelapse = true;
                }
            }
            WidgetOp::Verb => self.show_hud = !self.show_hud,
            WidgetOp::Zoom(delta) => {
                let next = (i16::from(self.zoom_step) + i16::from(delta)).clamp(0, 2);
                self.zoom_step = next as u8;
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RadioView {
    #[default]
    Globe3D,
    Map2D,
}

impl RadioView {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Globe3D => Self::Map2D,
            Self::Map2D => Self::Globe3D,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RadioCtrl {
    pub view: RadioView,
    /// `0` = all bands, `1..=7` highlights `DRAP_BANDS[band_filter - 1]` blackout zones.
    pub band_filter: usize,
    pub auto_spin: bool,
    pub zoom_step: i8,
}

impl Default for RadioCtrl {
    fn default() -> Self {
        Self {
            view: RadioView::Globe3D,
            band_filter: 0,
            auto_spin: true,
            zoom_step: 0,
        }
    }
}

impl RadioCtrl {
    pub(crate) fn active_band_mhz(self) -> Option<f32> {
        self.band_filter
            .checked_sub(1)
            .and_then(|i| crate::model::DRAP_BANDS.get(i).copied())
    }

    pub(crate) fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub(crate) fn action(&mut self, op: WidgetOp) {
        match op {
            WidgetOp::Tab(_) | WidgetOp::View => self.view = self.view.toggle(),
            WidgetOp::Item(delta) => {
                let n = crate::model::DRAP_BANDS.len() + 1;
                let step = if delta >= 0 { 1 } else { n - 1 };
                self.band_filter = (self.band_filter + step) % n;
            }
            WidgetOp::Tour => self.auto_spin = !self.auto_spin,
            WidgetOp::Verb => self.band_filter = 0,
            WidgetOp::Zoom(delta) => {
                self.zoom_step = (self.zoom_step + delta).clamp(-1, 2);
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FireballView {
    #[default]
    Globe3D,
    Map2D,
    AtmoProfile,
}

impl FireballView {
    pub const fn next(self) -> Self {
        match self {
            Self::Globe3D => Self::Map2D,
            Self::Map2D => Self::AtmoProfile,
            Self::AtmoProfile => Self::Globe3D,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Globe3D => Self::AtmoProfile,
            Self::Map2D => Self::Globe3D,
            Self::AtmoProfile => Self::Map2D,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FireballSort {
    #[default]
    Date,
    Energy,
    Altitude,
}

impl FireballSort {
    pub const fn next(self) -> Self {
        match self {
            Self::Date => Self::Energy,
            Self::Energy => Self::Altitude,
            Self::Altitude => Self::Date,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Date => "DATE",
            Self::Energy => "ENERGY",
            Self::Altitude => "ALT",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FireballCtrl {
    pub view: FireballView,
    pub sort: FireballSort,
    pub pinned_utc: Option<u64>,
    pub tour_disabled: bool,
    pub zoom_step: i8,
}

impl FireballCtrl {
    pub(crate) fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub(crate) fn resolved_index(
        self,
        events: &[&crate::model::FireballEvent],
        tick: u64,
    ) -> usize {
        if events.is_empty() {
            return 0;
        }
        if let Some(utc) = self.pinned_utc
            && let Some(pos) = events.iter().position(|e| e.utc == utc)
        {
            return pos;
        }
        if self.tour_disabled {
            return 0;
        }
        ((tick / DWELL) as usize) % events.len()
    }

    pub(crate) fn action(
        &mut self,
        events: &[&crate::model::FireballEvent],
        tick: u64,
        op: WidgetOp,
    ) {
        match op {
            WidgetOp::Tab(delta) => {
                self.view = if delta < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                };
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(delta) if !events.is_empty() => {
                let cur = self.resolved_index(events, tick);
                let step = if delta >= 0 { 1 } else { events.len() - 1 };
                let next = (cur + step) % events.len();
                self.pinned_utc = Some(events[next].utc);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => {
                if self.tour_disabled || self.pinned_utc.is_some() {
                    self.tour_disabled = false;
                    self.pinned_utc = None;
                } else if !events.is_empty() {
                    let cur = self.resolved_index(events, tick);
                    self.pinned_utc = Some(events[cur].utc);
                    self.tour_disabled = true;
                }
            }
            WidgetOp::Verb => self.sort = self.sort.next(),
            WidgetOp::Zoom(delta) => {
                self.zoom_step = (self.zoom_step + delta).clamp(-1, 2);
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ExoplanetView {
    #[default]
    OrbitalDeck,
    LocalMap3D,
    Compare,
}

impl ExoplanetView {
    pub const fn next(self) -> Self {
        match self {
            Self::OrbitalDeck => Self::LocalMap3D,
            Self::LocalMap3D => Self::Compare,
            Self::Compare => Self::OrbitalDeck,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::OrbitalDeck => Self::Compare,
            Self::LocalMap3D => Self::OrbitalDeck,
            Self::Compare => Self::LocalMap3D,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExoplanetCtrl {
    pub view: ExoplanetView,
    pub system_idx: usize,
    pub planet_idx: usize,
    pub animate: bool,
    pub zoom_step: i8,
}

impl Default for ExoplanetCtrl {
    fn default() -> Self {
        Self {
            view: ExoplanetView::OrbitalDeck,
            system_idx: 0,
            planet_idx: 0,
            animate: true,
            zoom_step: 0,
        }
    }
}

impl ExoplanetCtrl {
    pub(crate) fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub(crate) fn action(&mut self, cat: Option<&crate::model::ExoplanetCatalog>, op: WidgetOp) {
        let sys_len = cat.map_or(0, |c| c.systems.len());
        match op {
            WidgetOp::Tab(delta) => {
                self.view = if delta < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                };
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(delta) if sys_len > 0 => {
                let step = if delta >= 0 { 1 } else { sys_len - 1 };
                self.system_idx = (self.system_idx % sys_len + step) % sys_len;
                self.planet_idx = 0;
            }
            WidgetOp::Verb if sys_len > 0 => {
                let p_len = cat
                    .and_then(|c| c.systems.get(self.system_idx % sys_len))
                    .map_or(0, |s| s.planets.len());
                if p_len > 0 {
                    self.planet_idx = (self.planet_idx + 1) % p_len;
                }
            }
            WidgetOp::Tour => self.animate = !self.animate,
            WidgetOp::Zoom(delta) => {
                self.zoom_step = (self.zoom_step + delta).clamp(-1, 2);
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FlybyView {
    #[default]
    Corridor3D,
    RangeTime,
    EnergySize,
}

impl FlybyView {
    pub const fn next(self) -> Self {
        match self {
            Self::Corridor3D => Self::RangeTime,
            Self::RangeTime => Self::EnergySize,
            Self::EnergySize => Self::Corridor3D,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Corridor3D => Self::EnergySize,
            Self::RangeTime => Self::Corridor3D,
            Self::EnergySize => Self::RangeTime,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FlybyCtrl {
    pub view: FlybyView,
    pub apophis: bool,
    pub by_distance: bool,
    pub pinned_hash: Option<u64>,
    pub tour_disabled: bool,
    pub zoom_step: i8,
}

impl FlybyCtrl {
    pub fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub fn des_hash(des: &str) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325_u64;
        for b in des.as_bytes() {
            h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    pub fn resolved_index(self, list: &[&crate::providers::FlybyApproach], tick: u64) -> usize {
        if list.is_empty() {
            return 0;
        }
        if let Some(h) = self.pinned_hash
            && let Some(pos) = list
                .iter()
                .position(|a| Self::des_hash(&a.designation) == h)
        {
            return pos;
        }
        if self.tour_disabled {
            return 0;
        }
        ((tick / DWELL) as usize) % list.len()
    }

    pub(crate) fn action(
        &mut self,
        list: &[&crate::providers::FlybyApproach],
        tick: u64,
        op: WidgetOp,
    ) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(d) if !list.is_empty() => {
                let cur = self.resolved_index(list, tick);
                let step = if d >= 0 { 1 } else { list.len() - 1 };
                let next = (cur + step) % list.len();
                self.pinned_hash = Some(Self::des_hash(&list[next].designation));
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(list, tick),
            WidgetOp::Verb => {
                if self.apophis {
                    self.apophis = false;
                    self.by_distance = !self.by_distance;
                } else {
                    self.apophis = true;
                }
            }
            WidgetOp::Zoom(d) => self.zoom_step = (self.zoom_step + d).clamp(-1, 2),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, list: &[&crate::providers::FlybyApproach], tick: u64) {
        if self.tour_disabled || self.pinned_hash.is_some() {
            self.tour_disabled = false;
            self.pinned_hash = None;
        } else if !list.is_empty() {
            let cur = self.resolved_index(list, tick);
            self.pinned_hash = Some(Self::des_hash(&list[cur].designation));
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MagnetometerView {
    #[default]
    ArrayDeck,
    Hodogram3D,
    GicRate,
}

impl MagnetometerView {
    pub const fn next(self) -> Self {
        match self {
            Self::ArrayDeck => Self::Hodogram3D,
            Self::Hodogram3D => Self::GicRate,
            Self::GicRate => Self::ArrayDeck,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::ArrayDeck => Self::GicRate,
            Self::Hodogram3D => Self::ArrayDeck,
            Self::GicRate => Self::Hodogram3D,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MagnetometerCtrl {
    pub view: MagnetometerView,
    /// `0` = X North, `1` = Y East, `2` = Z Down, `3` = `|ΔB|` vector magnitude.
    pub axis: u8,
    pub rate_mode: bool,
    pub station_focus: usize,
    pub pinned_utc: Option<u64>,
    pub tour_disabled: bool,
    pub zoom_step: i8,
}

impl MagnetometerCtrl {
    pub fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub fn resolved_utc(self, times: &[u64], tick: u64) -> u64 {
        if times.is_empty() {
            return 0;
        }
        if let Some(u) = self.pinned_utc
            && times.binary_search(&u).is_ok()
        {
            return u;
        }
        if self.tour_disabled {
            return *times.last().unwrap_or(&0);
        }
        let idx = ((tick / 4) as usize) % times.len();
        times[idx]
    }

    pub(crate) fn action(&mut self, times: &[u64], tick: u64, op: WidgetOp) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(d) if !times.is_empty() => {
                let cur = self.resolved_utc(times, tick);
                let pos = times.binary_search(&cur).unwrap_or(times.len() - 1);
                let step = if d >= 0 { 1 } else { times.len() - 1 };
                self.pinned_utc = Some(times[(pos + step) % times.len()]);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(times, tick),
            WidgetOp::Verb => {
                self.axis = (self.axis + 1) % 4;
                if self.axis == 0 {
                    self.rate_mode = !self.rate_mode;
                }
            }
            WidgetOp::Zoom(d) => self.zoom_step = (self.zoom_step + d).clamp(-1, 2),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, times: &[u64], tick: u64) {
        if self.tour_disabled || self.pinned_utc.is_some() {
            self.tour_disabled = false;
            self.pinned_utc = None;
        } else if !times.is_empty() {
            self.pinned_utc = Some(self.resolved_utc(times, tick));
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EarthRotView {
    #[default]
    GyroConsole,
    Helix3D,
    SpinTelemetry,
}

impl EarthRotView {
    pub const fn next(self) -> Self {
        match self {
            Self::GyroConsole => Self::Helix3D,
            Self::Helix3D => Self::SpinTelemetry,
            Self::SpinTelemetry => Self::GyroConsole,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::GyroConsole => Self::SpinTelemetry,
            Self::Helix3D => Self::GyroConsole,
            Self::SpinTelemetry => Self::Helix3D,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EarthRotWindow {
    #[default]
    RecentForecast,
    IersOnly,
    FullFile,
}

impl EarthRotWindow {
    pub const fn next(self) -> Self {
        match self {
            Self::RecentForecast => Self::IersOnly,
            Self::IersOnly => Self::FullFile,
            Self::FullFile => Self::RecentForecast,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::RecentForecast => "RECENT+PRED",
            Self::IersOnly => "IERS ONLY",
            Self::FullFile => "FULL FILE",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EarthRotCtrl {
    pub view: EarthRotView,
    pub window: EarthRotWindow,
    pub pinned_mjd: Option<u32>,
    pub tour_disabled: bool,
    pub zoom_step: i8,
}

impl EarthRotCtrl {
    pub fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub fn resolved_index(self, days: &[crate::providers::EarthRotationDay], tick: u64) -> usize {
        if days.is_empty() {
            return 0;
        }
        if let Some(mjd) = self.pinned_mjd
            && let Some(pos) = days.iter().position(|d| d.mjd == mjd)
        {
            return pos;
        }
        if self.tour_disabled {
            return days.len() - 1;
        }
        ((tick / 10) as usize) % days.len()
    }

    pub(crate) fn action(
        &mut self,
        days: &[crate::providers::EarthRotationDay],
        tick: u64,
        op: WidgetOp,
    ) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(d) if !days.is_empty() => {
                let cur = self.resolved_index(days, tick);
                let step = if d >= 0 { 1 } else { days.len() - 1 };
                self.pinned_mjd = Some(days[(cur + step) % days.len()].mjd);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(days, tick),
            WidgetOp::Verb => self.window = self.window.next(),
            WidgetOp::Zoom(d) => self.zoom_step = (self.zoom_step + d).clamp(-1, 2),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, days: &[crate::providers::EarthRotationDay], tick: u64) {
        if self.tour_disabled || self.pinned_mjd.is_some() {
            self.tour_disabled = false;
            self.pinned_mjd = None;
        } else if !days.is_empty() {
            let cur = self.resolved_index(days, tick);
            self.pinned_mjd = Some(days[cur].mjd);
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DartView {
    #[default]
    TsunamiWave,
    Bathymetry3D,
    WaveSpectra,
}

impl DartView {
    pub const fn next(self) -> Self {
        match self {
            Self::TsunamiWave => Self::Bathymetry3D,
            Self::Bathymetry3D => Self::WaveSpectra,
            Self::WaveSpectra => Self::TsunamiWave,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::TsunamiWave => Self::WaveSpectra,
            Self::Bathymetry3D => Self::TsunamiWave,
            Self::WaveSpectra => Self::Bathymetry3D,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DartCtrl {
    pub view: DartView,
    pub buoy_focus: usize,
    pub tohoku_ref: bool,
    pub raw_column: bool,
    pub pinned_utc: Option<u64>,
    pub tour_disabled: bool,
    pub zoom_step: i8,
}

impl DartCtrl {
    pub fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub fn resolved_utc(self, times: &[u64], tick: u64) -> u64 {
        if times.is_empty() {
            return 0;
        }
        if let Some(u) = self.pinned_utc {
            let pos = times.partition_point(|&t| t <= u);
            return times[pos.saturating_sub(1).min(times.len() - 1)];
        }
        if self.tour_disabled {
            return *times.last().unwrap_or(&0);
        }
        times[((tick / 4) as usize) % times.len()]
    }

    pub(crate) fn cycle_mode(&mut self) {
        if !self.tohoku_ref && !self.raw_column {
            self.tohoku_ref = true;
        } else if self.tohoku_ref && !self.raw_column {
            self.raw_column = true;
        } else if self.tohoku_ref {
            self.tohoku_ref = false;
        } else {
            self.raw_column = false;
        }
        self.pinned_utc = None;
    }

    pub(crate) fn action(&mut self, times: &[u64], tick: u64, op: WidgetOp) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(d) if !times.is_empty() => {
                let cur = times.partition_point(|&t| t < self.resolved_utc(times, tick));
                let step = if d >= 0 {
                    4
                } else {
                    times.len().saturating_sub(4)
                };
                self.pinned_utc = Some(times[(cur + step) % times.len()]);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(times, tick),
            WidgetOp::Verb => self.cycle_mode(),
            WidgetOp::Zoom(d) => self.zoom_step = (self.zoom_step + d).clamp(-1, 2),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, times: &[u64], tick: u64) {
        if self.tour_disabled || self.pinned_utc.is_some() {
            self.tour_disabled = false;
            self.pinned_utc = None;
        } else if !times.is_empty() {
            self.pinned_utc = Some(self.resolved_utc(times, tick));
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SoundingView {
    #[default]
    SkewTHodo,
    WindSpiral3D,
    ThermoProfile,
}

impl SoundingView {
    pub const fn next(self) -> Self {
        match self {
            Self::SkewTHodo => Self::WindSpiral3D,
            Self::WindSpiral3D => Self::ThermoProfile,
            Self::ThermoProfile => Self::SkewTHodo,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::SkewTHodo => Self::ThermoProfile,
            Self::WindSpiral3D => Self::SkewTHodo,
            Self::ThermoProfile => Self::WindSpiral3D,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SoundingCtrl {
    pub view: SoundingView,
    pub station_idx: usize,
    pub stratosphere: bool,
    pub heat_dome_ref: bool,
    pub pinned_level: Option<usize>,
    pub tour_disabled: bool,
    pub zoom_step: i8,
}

impl SoundingCtrl {
    pub fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub fn resolved_level(self, len: usize, tick: u64) -> usize {
        if len == 0 {
            return 0;
        }
        if let Some(i) = self.pinned_level {
            return i.min(len - 1);
        }
        if self.tour_disabled {
            return 0;
        }
        ((tick / 4) as usize) % len
    }

    pub(crate) fn cycle_station_or_ceiling(&mut self, station_count: usize) {
        if station_count > 1 {
            self.station_idx = (self.station_idx + 1) % station_count;
            if self.station_idx == 0 {
                self.stratosphere = !self.stratosphere;
            }
        } else {
            self.stratosphere = !self.stratosphere;
            if !self.stratosphere {
                self.heat_dome_ref = !self.heat_dome_ref;
            }
        }
        self.pinned_level = None;
    }

    pub(crate) fn action(&mut self, len: usize, stations: usize, tick: u64, op: WidgetOp) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(d) if len > 0 => {
                let cur = self.resolved_level(len, tick);
                let step = if d >= 0 { 1 } else { len - 1 };
                self.pinned_level = Some((cur + step) % len);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(len, tick),
            WidgetOp::Verb => self.cycle_station_or_ceiling(stations),
            WidgetOp::Zoom(d) => self.zoom_step = (self.zoom_step + d).clamp(-1, 2),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, len: usize, tick: u64) {
        if self.tour_disabled || self.pinned_level.is_some() {
            self.tour_disabled = false;
            self.pinned_level = None;
        } else if len > 0 {
            self.pinned_level = Some(self.resolved_level(len, tick));
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MarsView {
    #[default]
    Relief3D,
    TopoContour,
    TransectLab,
}

impl MarsView {
    pub const fn next(self) -> Self {
        match self {
            Self::Relief3D => Self::TopoContour,
            Self::TopoContour => Self::TransectLab,
            Self::TransectLab => Self::Relief3D,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Relief3D => Self::TransectLab,
            Self::TopoContour => Self::Relief3D,
            Self::TransectLab => Self::TopoContour,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MarsCtrl {
    pub view: MarsView,
    pub site_idx: usize,
    pub coverage: bool,
    pub pinned_row: Option<usize>,
    pub pinned_col: Option<usize>,
    pub tour_disabled: bool,
    pub zoom_step: i8,
}

impl MarsCtrl {
    pub fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub fn resolved_rc(self, rows: usize, cols: usize, tick: u64) -> (usize, usize) {
        let r = if let Some(pr) = self.pinned_row {
            pr.min(rows.saturating_sub(1))
        } else if self.tour_disabled {
            rows / 2
        } else {
            let phase = (tick / 6) as usize;
            let span = rows.saturating_sub(16).max(1);
            let start = span / 2;
            8 + ((start + phase) % span)
        };
        let c = self
            .pinned_col
            .map_or(cols / 2, |pc| pc.min(cols.saturating_sub(1)));
        (r, c)
    }

    pub(crate) fn cycle_site_mode(&mut self) {
        if !self.coverage {
            self.coverage = true;
        } else {
            self.coverage = false;
            self.site_idx = (self.site_idx + 1) % 2;
            self.pinned_row = None;
            self.pinned_col = None;
        }
    }

    pub(crate) fn action(&mut self, rows: usize, cols: usize, tick: u64, op: WidgetOp) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(d) if rows > 0 => {
                let (cur_r, cur_c) = self.resolved_rc(rows, cols, tick);
                let step = if d >= 0 { 4 } else { rows.saturating_sub(4) };
                self.pinned_row = Some((cur_r + step) % rows);
                self.pinned_col = Some(cur_c);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(rows, cols, tick),
            WidgetOp::Verb => self.cycle_site_mode(),
            WidgetOp::Zoom(d) => self.zoom_step = (self.zoom_step + d).clamp(-1, 2),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, rows: usize, cols: usize, tick: u64) {
        if self.tour_disabled || self.pinned_row.is_some() {
            self.tour_disabled = false;
            self.pinned_row = None;
        } else {
            let (r, c) = self.resolved_rc(rows, cols, tick);
            self.pinned_row = Some(r);
            self.pinned_col = Some(c);
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EclipseView {
    #[default]
    UmbraGlobe3D,
    PathCorridor,
    EclipseOptics,
}

impl EclipseView {
    pub const fn next(self) -> Self {
        match self {
            Self::UmbraGlobe3D => Self::PathCorridor,
            Self::PathCorridor => Self::EclipseOptics,
            Self::EclipseOptics => Self::UmbraGlobe3D,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::UmbraGlobe3D => Self::EclipseOptics,
            Self::PathCorridor => Self::UmbraGlobe3D,
            Self::EclipseOptics => Self::PathCorridor,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EclipseCtrl {
    pub view: EclipseView,
    pub eclipse_idx: usize,
    pub pinned_step: Option<usize>,
    pub tour_disabled: bool,
    pub zoom_step: i8,
}

impl EclipseCtrl {
    pub fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub fn resolved_step(self, len: usize, tick: u64) -> usize {
        if len == 0 {
            return 0;
        }
        if let Some(i) = self.pinned_step {
            return i.min(len - 1);
        }
        if self.tour_disabled {
            return len / 2;
        }
        ((tick / 4) as usize) % len
    }

    pub(crate) fn action(&mut self, len: usize, tick: u64, op: WidgetOp) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(d) if len > 0 => {
                let cur = self.resolved_step(len, tick);
                let step = if d >= 0 { 1 } else { len - 1 };
                self.pinned_step = Some((cur + step) % len);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(len, tick),
            WidgetOp::Verb => {
                self.eclipse_idx = (self.eclipse_idx + 1) % 3;
                self.pinned_step = None;
            }
            WidgetOp::Zoom(d) => self.zoom_step = (self.zoom_step + d).clamp(-1, 2),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, len: usize, tick: u64) {
        if self.tour_disabled || self.pinned_step.is_some() {
            self.tour_disabled = false;
            self.pinned_step = None;
        } else if len > 0 {
            self.pinned_step = Some(self.resolved_step(len, tick));
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DrifterView {
    #[default]
    CurrentTracks,
    OceanGlobe3D,
    VelocityRoses,
}

impl DrifterView {
    pub fn next(self) -> Self {
        match self {
            Self::CurrentTracks => Self::OceanGlobe3D,
            Self::OceanGlobe3D => Self::VelocityRoses,
            Self::VelocityRoses => Self::CurrentTracks,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::CurrentTracks => Self::VelocityRoses,
            Self::OceanGlobe3D => Self::CurrentTracks,
            Self::VelocityRoses => Self::OceanGlobe3D,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DrifterCtrl {
    pub(crate) spurs: Option<crate::spurs_compare::Ctrl>,
    pub view: DrifterView,
    pub track_focus: usize,
    pub atlantic_ref: bool,
    pub pinned_utc: Option<u64>,
    pub tour_disabled: bool,
    pub zoom_step: i8,
}

impl DrifterCtrl {
    pub fn zoom_factor(self) -> f32 {
        match self.zoom_step {
            ..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            _ => 1.75,
        }
    }

    pub fn resolved_utc(self, times: &[u64], tick: u64) -> u64 {
        if times.is_empty() {
            return 0;
        }
        if let Some(u) = self.pinned_utc {
            return u;
        }
        if self.tour_disabled {
            return times[times.len() / 2];
        }
        let idx = ((tick / 4) as usize + times.len() / 3) % times.len();
        times[idx]
    }

    pub(crate) fn action(&mut self, times: &[u64], n_tracks: usize, tick: u64, op: WidgetOp) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(d) if !times.is_empty() => {
                let cur = self.resolved_utc(times, tick);
                let pos = times.partition_point(|&t| t < cur).min(times.len() - 1);
                let step = if d >= 0 {
                    2
                } else {
                    times.len().saturating_sub(2)
                };
                self.pinned_utc = Some(times[(pos + step) % times.len()]);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(times, tick),
            WidgetOp::Verb => {
                if n_tracks > 1 && self.track_focus + 1 < n_tracks {
                    self.track_focus += 1;
                } else {
                    self.track_focus = 0;
                    self.atlantic_ref = !self.atlantic_ref;
                    self.pinned_utc = None;
                }
            }
            WidgetOp::Zoom(d) => self.zoom_step = (self.zoom_step + d).clamp(-1, 2),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, times: &[u64], tick: u64) {
        if self.tour_disabled || self.pinned_utc.is_some() {
            self.tour_disabled = false;
            self.pinned_utc = None;
        } else if !times.is_empty() {
            self.pinned_utc = Some(self.resolved_utc(times, tick));
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ButterflyView {
    #[default]
    Wing,
    Dynamo3D,
    CycleLab,
}

impl ButterflyView {
    pub fn next(self) -> Self {
        match self {
            Self::Wing => Self::Dynamo3D,
            Self::Dynamo3D => Self::CycleLab,
            Self::CycleLab => Self::Wing,
        }
    }
    pub fn prev(self) -> Self {
        match self {
            Self::Wing => Self::CycleLab,
            Self::Dynamo3D => Self::Wing,
            Self::CycleLab => Self::Dynamo3D,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ButterflyCtrl {
    pub view: ButterflyView,
    pub pinned_cr: Option<u16>,
    pub cycle_idx: usize,
    pub tour_disabled: bool,
}

impl ButterflyCtrl {
    pub fn resolved_cr(self, tick: u64) -> u16 {
        if let Some(cr) = self.pinned_cr {
            return cr.clamp(crate::butterfly_data::FIRST, crate::butterfly_data::LAST);
        }
        if self.tour_disabled {
            return 1390;
        }
        let span = u64::from(crate::butterfly_data::LAST - crate::butterfly_data::FIRST + 1);
        crate::butterfly_data::FIRST + ((tick * 2 + 1115) % span) as u16
    }

    pub(crate) fn action(&mut self, tick: u64, op: WidgetOp) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(d) => {
                let cur = self.resolved_cr(tick);
                let next = if d >= 0 {
                    cur.saturating_add(12).min(crate::butterfly_data::LAST)
                } else {
                    cur.saturating_sub(12).max(crate::butterfly_data::FIRST)
                };
                self.pinned_cr = Some(next);
                self.tour_disabled = true;
            }
            WidgetOp::Verb => {
                self.cycle_idx = (self.cycle_idx + 1) % crate::butterfly_view::cycle_count();
                self.pinned_cr = Some(crate::butterfly_view::cycle_start_cr(self.cycle_idx));
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(tick),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, tick: u64) {
        if self.tour_disabled || self.pinned_cr.is_some() {
            self.tour_disabled = false;
            self.pinned_cr = None;
        } else {
            self.pinned_cr = Some(self.resolved_cr(tick));
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SaturnUvisView {
    #[default]
    Rings3D,
    Trace,
    Optics,
}

impl SaturnUvisView {
    pub fn next(self) -> Self {
        match self {
            Self::Rings3D => Self::Trace,
            Self::Trace => Self::Optics,
            Self::Optics => Self::Rings3D,
        }
    }
    pub fn prev(self) -> Self {
        match self {
            Self::Rings3D => Self::Optics,
            Self::Trace => Self::Rings3D,
            Self::Optics => Self::Trace,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SaturnUvisCtrl {
    pub view: SaturnUvisView,
    pub pinned_idx: Option<usize>,
    pub zone_idx: usize,
    pub tour_disabled: bool,
}

impl SaturnUvisCtrl {
    pub fn resolved_index(self, len: usize, tick: u64) -> usize {
        if len == 0 {
            return 0;
        }
        if let Some(i) = self.pinned_idx {
            return i.min(len - 1);
        }
        if self.tour_disabled {
            return crate::saturn_uvis_data::nearest(crate::saturn_uvis_data::REFERENCE_M)
                .unwrap_or(len / 2);
        }
        ((tick * 3 + len as u64 / 2) as usize) % len
    }

    pub(crate) fn action(&mut self, len: usize, tick: u64, op: WidgetOp) {
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.view = self.view.next(),
            WidgetOp::Item(d) if len > 0 => {
                let cur = self.resolved_index(len, tick);
                let next = if d >= 0 {
                    (cur + 18) % len
                } else {
                    (cur + len - 18 % len) % len
                };
                self.pinned_idx = Some(next);
                self.tour_disabled = true;
            }
            WidgetOp::Verb => {
                self.zone_idx = (self.zone_idx + 1) % crate::saturn_uvis_view::zone_count();
                let target_m = crate::saturn_uvis_view::zone_mid_m(self.zone_idx);
                self.pinned_idx = crate::saturn_uvis_data::nearest(target_m);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(len, tick),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, len: usize, tick: u64) {
        if self.tour_disabled || self.pinned_idx.is_some() {
            self.tour_disabled = false;
            self.pinned_idx = None;
        } else {
            self.pinned_idx = Some(self.resolved_index(len, tick));
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SubsurfaceMode {
    #[default]
    MarsRimfax,
    ApolloHfe,
}

impl SubsurfaceMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::MarsRimfax => Self::ApolloHfe,
            Self::ApolloHfe => Self::MarsRimfax,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SubsurfaceView {
    #[default]
    Core3D,
    Curtain,
    ProfileLab,
}

impl SubsurfaceView {
    pub fn next(self) -> Self {
        match self {
            Self::Core3D => Self::Curtain,
            Self::Curtain => Self::ProfileLab,
            Self::ProfileLab => Self::Core3D,
        }
    }
    pub fn prev(self) -> Self {
        match self {
            Self::Core3D => Self::ProfileLab,
            Self::Curtain => Self::Core3D,
            Self::ProfileLab => Self::Curtain,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SubsurfaceCtrl {
    pub mission: SubsurfaceMode,
    pub view: SubsurfaceView,
    pub texture_layer: bool,
    pub pinned_step: Option<usize>,
    pub tour_disabled: bool,
}

impl SubsurfaceCtrl {
    pub fn resolved_step(self, len: usize, tick: u64) -> usize {
        if len == 0 {
            return 0;
        }
        if let Some(i) = self.pinned_step {
            return i.min(len - 1);
        }
        if self.tour_disabled {
            return len / 2;
        }
        let step = if len > 100 { tick * 2 } else { tick / 4 };
        (step as usize + len / 3) % len
    }

    pub(crate) fn action(&mut self, tick: u64, op: WidgetOp) {
        let len = match self.mission {
            SubsurfaceMode::MarsRimfax => crate::rimfax_browse_data::W,
            SubsurfaceMode::ApolloHfe => crate::apollo_hfe_data::DAYS,
        };
        match op {
            WidgetOp::Tab(d) => {
                self.view = if d < 0 {
                    self.view.prev()
                } else {
                    self.view.next()
                }
            }
            WidgetOp::View => self.texture_layer = !self.texture_layer,
            WidgetOp::Verb => {
                self.mission = self.mission.toggle();
                self.pinned_step = None;
            }
            WidgetOp::Item(d) if len > 0 => {
                let cur = self.resolved_step(len, tick);
                let delta = if len > 100 { 8 } else { 2 };
                let next = if d >= 0 {
                    (cur + delta) % len
                } else {
                    (cur + len - delta % len) % len
                };
                self.pinned_step = Some(next);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => self.toggle_tour(len, tick),
            _ => {}
        }
    }

    fn toggle_tour(&mut self, len: usize, tick: u64) {
        if self.tour_disabled || self.pinned_step.is_some() {
            self.tour_disabled = false;
            self.pinned_step = None;
        } else {
            self.pinned_step = Some(self.resolved_step(len, tick));
            self.tour_disabled = true;
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Tracking {
    pinned: Option<Target>,
    pub(crate) tour_disabled: bool,
    pub(crate) zoom: Option<u8>,
    pub(crate) table: bool,
    pub(crate) radar: bool,
    pub(crate) stock: Option<usize>,
    pub earth: EarthCtrl,
    pub radio: RadioCtrl,
    pub fireball: FireballCtrl,
    pub exoplanet: ExoplanetCtrl,
    pub flyby: FlybyCtrl,
    pub magnetometer: MagnetometerCtrl,
    pub earth_rot: EarthRotCtrl,
    pub dart: DartCtrl,
    pub sounding: SoundingCtrl,
    pub mars: MarsCtrl,
    pub eclipse: EclipseCtrl,
    pub drifter: DrifterCtrl,
    pub butterfly: ButterflyCtrl,
    pub saturn_uvis: SaturnUvisCtrl,
    pub subsurface: SubsurfaceCtrl,
    pub(crate) transit_lab: crate::transit_lab::Ctrl,
    pub(crate) ridgecrest: crate::ridgecrest::Ctrl,
    pub(crate) canyon_relief: crate::canyon_relief::Ctrl,
    pub(crate) ocean_cargo: crate::ocean_cargo_ctrl::CargoCtrl,
    pub(crate) polar_ice: crate::polar_ice_ctrl::IceCtrl,
    pub(crate) solar_radio: crate::solar_radio::Ctrl,
    pub(crate) aerosol_prism: crate::aerosol_prism::Ctrl,
    pub(crate) grid_eclipse: crate::grid_eclipse::Ctrl,
    pub(crate) wave_spectrum: crate::wave_spectrum::Ctrl,
    pub whodis: crate::whodis_ctrl::WhodisCtrl,
    pub ext: crate::ext_ui::ExtCtrl,
}
impl Tracking {
    pub(crate) fn stock_index(&self, len: usize) -> Option<usize> {
        let cap = len.max(1);
        self.stock
            .map(|i| i % cap)
            .or_else(|| self.tour_disabled.then_some(0))
    }
    pub(crate) fn is_stock_locked(&self) -> bool {
        self.tour_disabled || self.stock.is_some()
    }
    pub(crate) fn index(&self, s: &Snapshot, tick: u64) -> usize {
        self.selection(s, tick).0
    }
    pub(crate) fn selection(&self, s: &Snapshot, tick: u64) -> (usize, bool) {
        let len = s.points.len().max(s.weather.len()).max(1);
        if let Some(i) = self.pinned.as_ref().and_then(|target| target.locate(s)) {
            return (i, true);
        }
        if self.tour_disabled {
            return (0, true);
        }
        ((tick / DWELL) as usize % len, false)
    }
    pub(crate) fn pin_index(&mut self, kind: Kind, s: &Snapshot, idx: usize) {
        if kind == Kind::Stocks {
            let count = stock_count(s);
            if count > 0 {
                self.stock = Some(idx % count);
                self.tour_disabled = true;
            }
            return;
        }
        let len = s.points.len().max(s.weather.len());
        if len > 0 {
            self.pinned = Target::at(s, idx % len);
            self.tour_disabled = true;
        }
    }
    /// Manual map zoom runs 1x, 2x, 4x, 8x, 16x (`2^step`).
    pub(crate) fn scale(&self, tick: u64, locked: bool) -> f64 {
        if let Some(step) = self.zoom {
            return 2.0_f64.powi(i32::from(step));
        }
        if locked {
            return 2.0;
        }
        let t = (tick % DWELL) as f64 / DWELL as f64;
        1. + 1.8 * (std::f64::consts::PI * t).sin().powi(4)
    }
    fn observatory_action(&mut self, kind: Kind, s: &Snapshot, tick: u64, op: WidgetOp) -> bool {
        match kind {
            Kind::EarthContactSheet => {
                let len = s.earth_epic.as_ref().map_or(0, |e| e.frames.len());
                self.earth.action(len, tick, op);
            }
            Kind::RadioAbsorption => self.radio.action(op),
            Kind::FireballArchive => {
                let events = s.fireballs.as_deref().map_or(&[][..], Vec::as_slice);
                let sorted = crate::fireball_view::ordered_events(events, self.fireball.sort);
                self.fireball.action(&sorted, tick, op);
            }
            Kind::ExoplanetAtlas => self.exoplanet.action(s.exoplanets.as_deref(), op),
            _ => return self.geospace_action(kind, s, tick, op),
        }
        true
    }
    fn geospace_action(&mut self, kind: Kind, s: &Snapshot, tick: u64, op: WidgetOp) -> bool {
        match kind {
            Kind::FlybyDesk => {
                let list = crate::flyby_view::ordered_approaches(s.flyby.as_deref(), self.flyby);
                self.flyby.action(&list, tick, op);
            }
            Kind::Magnetometer => {
                let times = crate::magnetometer_view::common_times(s.magnetometer.as_deref());
                self.magnetometer.action(&times, tick, op);
            }
            Kind::EarthRotation => {
                let slice = crate::earth_rotation_view::window_slice(
                    s.earth_rotation.as_deref().unwrap_or(&[]),
                    self.earth_rot.window,
                );
                self.earth_rot.action(slice, tick, op);
            }
            _ => return self.planetary_action(kind, s, tick, op),
        }
        true
    }
    fn planetary_action(&mut self, kind: Kind, s: &Snapshot, tick: u64, op: WidgetOp) -> bool {
        match kind {
            Kind::DartTsunami => {
                let times = crate::dart_view::resolved_array(Some(s), self.dart)
                    .map(|a| a.common_times())
                    .unwrap_or_default();
                self.dart.action(&times, tick, op);
            }
            Kind::SoundingDesk => {
                let cat = crate::sounding_view::resolved_catalog(Some(s), self.sounding);
                let (len, stns) = cat.as_deref().map_or((0, 0), |c| {
                    let n = crate::sounding_view::active_sounding(c, self.sounding)
                        .map_or(0, |x| x.levels.len());
                    (n, c.soundings.len())
                });
                self.sounding.action(len, stns, tick, op);
            }
            Kind::MarsRelief => {
                let sites = crate::mola_data::sites();
                let site = &sites[self.mars.site_idx % sites.len()];
                self.mars.action(site.rows, site.cols, tick, op);
            }
            Kind::EclipseShadow => {
                let cat = crate::eclipse_data::catalog();
                let ec = &cat[self.eclipse.eclipse_idx % cat.len()];
                self.eclipse.action(ec.timed_samples().len(), tick, op);
            }
            Kind::OceanDrifters => {
                let arr = crate::drifters_view::resolved_array(Some(s), self.drifter);
                if let Some(ctrl) = &mut self.drifter.spurs {
                    if matches!(op, WidgetOp::View) {
                        self.drifter.spurs = None;
                    } else {
                        ctrl.action(op, tick);
                    }
                    return true;
                }
                if matches!(op, WidgetOp::View)
                    && arr.as_ref().is_some_and(|a| {
                        std::sync::Arc::ptr_eq(a, &crate::providers::drifters_reference_2012())
                    })
                {
                    self.drifter.spurs = Some(crate::spurs_compare::Ctrl::default());
                    return true;
                }
                let (times, n) = arr
                    .as_deref()
                    .map_or((Vec::new(), 0), |a| (a.time_grid(), a.tracks.len()));
                self.drifter.action(&times, n, tick, op);
            }
            _ => return self.rd_archive_action(kind, tick, op),
        }
        true
    }
    fn rd_archive_action(&mut self, kind: Kind, tick: u64, op: WidgetOp) -> bool {
        match kind {
            Kind::SolarButterfly => self.butterfly.action(tick, op),
            Kind::SaturnOccultation => {
                self.saturn_uvis
                    .action(crate::saturn_uvis_data::ROWS, tick, op);
            }
            Kind::SubsurfaceLab => self.subsurface.action(tick, op),
            _ => return false,
        }
        true
    }
    pub(crate) fn action(&mut self, kind: Kind, s: &Snapshot, tick: u64, op: WidgetOp) {
        if self.observatory_action(kind, s, tick, op) {
            return;
        }
        if kind == Kind::Stocks {
            self.stock_action(stock_count(s), tick, op);
            return;
        }
        match op {
            WidgetOp::Item(delta) => {
                let len = s.points.len().max(s.weather.len());
                if len > 0 {
                    let i = self.index(s, tick);
                    let offset = if delta >= 0 { 1 } else { len - 1 };
                    self.pinned = Target::at(s, (i + offset) % len);
                    self.tour_disabled = true;
                }
            }
            WidgetOp::Tour => self.toggle_tour(s, tick),
            WidgetOp::View if kind != Kind::Weather => self.cycle_view(kind),
            WidgetOp::Zoom(delta) if kind != Kind::Weather => {
                let step = self.scale(tick, self.selection(s, tick).1).log2().round() as i8;
                self.zoom = Some((step + delta).clamp(0, MAX_ZOOM_STEP) as u8);
            }
            _ => {}
        }
    }
    fn toggle_tour(&mut self, s: &Snapshot, tick: u64) {
        if self.tour_disabled || self.pinned.is_some() {
            self.tour_disabled = false;
            self.pinned = None;
            self.zoom = None;
        } else {
            let cur = self.index(s, tick);
            self.pinned = Target::at(s, cur);
            self.tour_disabled = true;
        }
    }
    fn stock_action(&mut self, len: usize, tick: u64, op: WidgetOp) {
        if len == 0 {
            return;
        }
        match op {
            WidgetOp::Item(delta) => {
                let cur = self.stock.unwrap_or_else(|| (tick / DWELL) as usize % len) % len;
                let step = if delta >= 0 { 1 } else { len - 1 };
                self.stock = Some((cur + step) % len);
                self.tour_disabled = true;
            }
            WidgetOp::Tour => {
                if self.tour_disabled || self.stock.is_some() {
                    self.tour_disabled = false;
                    self.stock = None;
                } else {
                    self.stock = Some((tick / DWELL) as usize % len);
                    self.tour_disabled = true;
                }
            }
            _ => {}
        }
    }
    fn cycle_view(&mut self, kind: Kind) {
        if kind != Kind::Satellites {
            self.table = !self.table;
            return;
        }
        if !self.radar && !self.table {
            self.radar = true;
        } else if self.radar {
            self.radar = false;
            self.table = true;
        } else {
            self.table = false;
        }
    }
}
fn stock_count(s: &Snapshot) -> usize {
    s.lines
        .iter()
        .filter(|line| line.split_whitespace().count() >= 3)
        .count()
}

#[derive(Clone, Debug)]
enum Target {
    Norad(u64),
    Aircraft(String),
    City(String),
    Label(String),
}
impl Target {
    fn at(s: &Snapshot, i: usize) -> Option<Self> {
        if let Some(city) = s.weather.get(i) {
            return Some(Self::City(city.city.clone()));
        }
        let p = s.points.get(i)?;
        if let Some(o) = &p.orbit {
            return Some(Self::Norad(o.norad));
        }
        if let Some(a) = &p.aircraft
            && !a.icao.is_empty()
        {
            return Some(Self::Aircraft(a.icao.clone()));
        }
        Some(Self::Label(p.label.clone()))
    }
    fn locate(&self, s: &Snapshot) -> Option<usize> {
        match self {
            Self::Norad(id) => s
                .points
                .iter()
                .position(|p| p.orbit.as_ref().is_some_and(|o| o.norad == *id)),
            Self::Aircraft(id) => s
                .points
                .iter()
                .position(|p| p.aircraft.as_ref().is_some_and(|a| a.icao == *id)),
            Self::City(name) => s.weather.iter().position(|c| c.city == *name),
            Self::Label(name) => s.points.iter().position(|p| p.label == *name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn track_survives_reordering_and_keeps_lock_until_toggled() {
        let mut s = Snapshot {
            points: (0..3).map(|i| crate::orbit::demo(i, 1, 1)).collect(),
            ..Snapshot::default()
        };
        let mut v = Tracking::default();
        // Pressing T during tour locks the current item permanently.
        v.action(Kind::Satellites, &s, DWELL, WidgetOp::Tour);
        assert_eq!(v.selection(&s, 5 * DWELL), (1, true));
        // Pressing T while locked resumes tour mode.
        v.action(Kind::Satellites, &s, 5 * DWELL, WidgetOp::Tour);
        assert_eq!(v.selection(&s, DWELL), (1, false));
        // Item step locks permanently and survives reordering + temporary disappearance.
        v.action(Kind::Satellites, &s, 0, WidgetOp::Item(-1));
        assert_eq!(v.selection(&s, 0), (2, true));
        let tracked = s.points[2].clone();
        s.points.swap(0, 2);
        assert_eq!(v.selection(&s, 3 * DWELL), (0, true));
        s.points.remove(0);
        assert_eq!(v.selection(&s, 4 * DWELL), (0, true));
        // When the tracked satellite returns in a later refresh, lock re-acquires it.
        s.points.push(tracked);
        assert_eq!(v.selection(&s, 5 * DWELL), (2, true));
    }
    #[test]
    fn zoom_list_and_city_controls() {
        let s = Snapshot {
            weather: ["West", "East"]
                .map(|city| crate::model::CityWeather {
                    city: city.into(),
                    ..Default::default()
                })
                .to_vec(),
            ..Snapshot::default()
        };
        let mut v = Tracking::default();
        v.action(Kind::Weather, &s, 0, WidgetOp::Item(1));
        assert_eq!(v.selection(&s, 0), (1, true));
        v.action(Kind::Weather, &s, 0, WidgetOp::View);
        assert!(!v.table);
        v.action(Kind::Flights, &s, 0, WidgetOp::View);
        assert!(v.table);
        for _ in 0..10 {
            v.action(Kind::Flights, &s, 0, WidgetOp::Zoom(1));
        }
        assert_eq!(v.scale(0, true), 16.);
        for _ in 0..10 {
            v.action(Kind::Flights, &s, 0, WidgetOp::Zoom(-1));
        }
        assert_eq!(v.scale(0, true), 1.);
        v.action(Kind::Flights, &s, 0, WidgetOp::Tour);
        assert_eq!(v.selection(&s, DWELL), (1, false));
        assert!(v.zoom.is_none());
    }
}
