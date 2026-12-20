//! HOLOCORE v3 Auroral Oval Observatory: dual-pole and polar-detail OVATION renderer.
//! Renders inside a single static-cached Kitty GPU slot (0 B/frame steady-state) using
//! real Natural Earth polar land masks, VALID-time solar twilight shading, 5-stop
//! monotonic palette transfer LUT, 2.5D translucent auroral curtains, and full
//! half-block / strict 7-bit ASCII fallbacks.
// Entry points (render_ctrl, demo, summary_line) are pub(crate) and wired by scene dispatch.
#![allow(dead_code)]
use crate::{
    astro::{self, MAG_NORTH, MAG_SOUTH},
    holo::{
        self, Signature, braille, color_rgb,
        fb::{self, PixelFb},
        kitty, stage25d,
    },
    maps,
    model::{AuroraForecast, KpPhase, Snapshot, SolarWind},
    orbit::{Vec3, cross, direction, dot},
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color, text::Span};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    f32::consts::TAU as TAU_F32,
    f64::consts::PI,
    rc::Rc,
    sync::{Arc, OnceLock},
};

const LAT_CLIP: f64 = 40.0;
const LAT_SPAN: f64 = 90.0 - LAT_CLIP;
const MASK_SIZE: usize = 256;
const STALE_GRACE_SECS: u64 = 15 * 60;
const KP_BIN_SECS: u64 = 3 * 3600;
const SIG_DOMAIN: u64 = 0x4155_524F_5241_5633;
const SKY_EL10_COS: f64 = 0.996_917_333_733_128; // cos(4.5 deg)
const HORIZ_COS: f64 = 0.982_935_351_118_719_3; // cos(10.6 deg)

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuroraView {
    #[default]
    DualPoles,
    NorthDetail,
    SouthDetail,
}

impl AuroraView {
    pub const fn next(self) -> Self {
        match self {
            Self::DualPoles => Self::NorthDetail,
            Self::NorthDetail => Self::SouthDetail,
            Self::SouthDetail => Self::DualPoles,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::DualPoles => Self::SouthDetail,
            Self::NorthDetail => Self::DualPoles,
            Self::SouthDetail => Self::NorthDetail,
        }
    }

    pub const fn is_south(self) -> bool {
        matches!(self, Self::SouthDetail)
    }

    const fn tag(self) -> u64 {
        match self {
            Self::DualPoles => 0,
            Self::NorthDetail => 1,
            Self::SouthDetail => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuroraFrame {
    #[default]
    GeoFixed,
    SunFixed,
}

impl AuroraFrame {
    pub const fn toggle(self) -> Self {
        match self {
            Self::GeoFixed => Self::SunFixed,
            Self::SunFixed => Self::GeoFixed,
        }
    }

    const fn tag(self) -> u64 {
        match self {
            Self::GeoFixed => 0,
            Self::SunFixed => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SolarPage {
    #[default]
    Observatory,
    TwinPoles,
    NorthDetail,
    SouthDetail,
    HfRadio,
}

impl SolarPage {
    pub const fn next(self) -> Self {
        match self {
            Self::Observatory => Self::TwinPoles,
            Self::TwinPoles => Self::NorthDetail,
            Self::NorthDetail => Self::SouthDetail,
            Self::SouthDetail => Self::HfRadio,
            Self::HfRadio => Self::Observatory,
        }
    }

    pub const fn aurora_view(self) -> Option<AuroraView> {
        match self {
            Self::Observatory | Self::HfRadio => None,
            Self::TwinPoles => Some(AuroraView::DualPoles),
            Self::NorthDetail => Some(AuroraView::NorthDetail),
            Self::SouthDetail => Some(AuroraView::SouthDetail),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct AuroraCtrl {
    pub view: AuroraView,
    pub frame: AuroraFrame,
    pub meridian_deg: i16,
    pub threshold: u8,
    pub show_observer: bool,
    pub solar_page: SolarPage,
}

impl Default for AuroraCtrl {
    fn default() -> Self {
        Self {
            view: AuroraView::DualPoles,
            frame: AuroraFrame::GeoFixed,
            meridian_deg: 0,
            threshold: AuroraForecast::EDGE_THRESHOLD,
            show_observer: true,
            solar_page: SolarPage::Observatory,
        }
    }
}

impl AuroraCtrl {
    pub fn step_meridian(&mut self, delta: i16) {
        let next = i32::from(self.meridian_deg) + i32::from(delta);
        self.meridian_deg = next.rem_euclid(360) as i16;
    }

    pub fn cycle_threshold(&mut self) {
        self.threshold = match self.threshold {
            10 => 25,
            25 => 50,
            _ => 10,
        };
    }

    pub fn toggle_pole(&mut self) {
        self.view = match self.view {
            AuroraView::NorthDetail => AuroraView::SouthDetail,
            AuroraView::SouthDetail | AuroraView::DualPoles => AuroraView::NorthDetail,
        };
    }

    pub fn focus_observer(&mut self, lat: f64, lon: f64) {
        self.show_observer = true;
        self.view = if lat < 0.0 {
            AuroraView::SouthDetail
        } else {
            AuroraView::NorthDetail
        };
        self.meridian_deg = (lon.round() as i32).rem_euclid(360) as i16;
    }
}

pub(crate) fn summary_line(model: &AuroraForecast) -> String {
    let n = fmt_edge_opt(model.edge_min[0], "°");
    let s = fmt_edge_opt(model.edge_min[1], "°");
    let peak = model.peaks[0].max(model.peaks[1]);
    format!("N {n} S {s} MAX {peak}")
}

pub(crate) fn demo(snap: &mut Snapshot, seed: u64) {
    let observed = 1_791_072_000 + (seed % 12) * 300;
    let valid = observed + 45 * 60;
    let forecast = build_demo_forecast(observed, valid, seed);
    snap.id = "aurora".into();
    snap.source = "LOCAL DISPLAY DATA".into();
    snap.observed = observed;
    snap.fetched = observed;
    snap.lines = vec!["OVATION / DEMO GEOMAGNETIC STORM".into()];
    snap.aurora = Some(Arc::new(forecast));
    snap.error = None;
}

fn midnight_tangent(pole: Vec3, anti_sun: Vec3) -> Vec3 {
    let d = dot(anti_sun, pole);
    let t = [
        anti_sun[0] - pole[0] * d,
        anti_sun[1] - pole[1] * d,
        anti_sun[2] - pole[2] * d,
    ];
    let len = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
    if len > 1e-6 {
        [t[0] / len, t[1] / len, t[2] / len]
    } else {
        [1.0, 0.0, 0.0]
    }
}

fn build_demo_forecast(observed: u64, valid: u64, seed: u64) -> AuroraForecast {
    let sun = astro::subsolar_vec(valid);
    let anti_sun = [-sun[0], -sun[1], -sun[2]];
    let pole_n = direction(MAG_NORTH.0, MAG_NORTH.1);
    let pole_s = direction(MAG_SOUTH.0, MAG_SOUTH.1);
    let mid_n = midnight_tangent(pole_n, anti_sun);
    let mid_s = midnight_tangent(pole_s, anti_sun);
    let phase = (seed % 360) as f64 * (PI / 180.0);
    let mut grid = vec![0u8; AuroraForecast::CELLS];
    for lat in -90..=90 {
        let (pole, mid) = if lat < 0 {
            (pole_s, mid_s)
        } else {
            (pole_n, mid_n)
        };
        let row_off = (lat + 90) as usize * AuroraForecast::WIDTH;
        for lon in 0..AuroraForecast::WIDTH {
            let v = direction(f64::from(lat), lon as f64);
            grid[row_off + lon] = demo_cell_value(v, pole, mid, lon as f64, phase);
        }
    }
    AuroraForecast::new(observed, valid, grid)
}

fn demo_cell_value(v: Vec3, pole: Vec3, mid: Vec3, lon_deg: f64, phase: f64) -> u8 {
    let sin_m = dot(v, pole).clamp(-1.0, 1.0);
    let mlat = sin_m.asin().to_degrees();
    if mlat < 35.0 {
        return 0;
    }
    let cos_m = (1.0 - sin_m * sin_m).max(1e-6).sqrt();
    let night = (dot(v, mid) / cos_m).clamp(-1.0, 1.0);
    let center = 66.8 - 2.6 * night;
    let sigma = 3.4 + 0.4 * night.max(0.0);
    let d = (mlat - center) / sigma;
    let band = (-0.5 * d * d).exp();
    let mlt = 0.42 + 0.58 * (0.5 + 0.5 * night).powf(1.2);
    let lon_r = lon_deg.to_radians();
    let wave = (lon_r * 3.0 + phase).sin() * 0.6 + (lon_r * 7.0 - phase).cos() * 0.4;
    let ripple = 0.96 + 0.04 * wave;
    (95.0 * band * mlt * ripple).round().clamp(0.0, 95.0) as u8
}

// ---------------------------------------------------------------------------
// Azimuthal-Equidistant Polar Projection (LAT_CLIP = 40.0 deg)
// ---------------------------------------------------------------------------

fn frame_yaw(frame: AuroraFrame, valid: u64, south: bool) -> f64 {
    match frame {
        AuroraFrame::GeoFixed => 0.0,
        AuroraFrame::SunFixed => {
            let (_, sub_lon) = astro::subsolar(valid);
            if south {
                sub_lon
            } else {
                astro::wrap_lon(sub_lon + 180.0)
            }
        }
    }
}

fn project_unclipped(lat: f64, lon: f64, south: bool, yaw_deg: f64) -> (f64, f64) {
    let colat = if south { 90.0 + lat } else { 90.0 - lat };
    let r = colat / LAT_SPAN;
    let (s, c) = (lon - yaw_deg).to_radians().sin_cos();
    let ny = if south { -r * c } else { r * c };
    (r * s, ny)
}

fn project(lat: f64, lon: f64, south: bool, yaw_deg: f64) -> Option<(f64, f64)> {
    let in_cap = if south {
        lat <= -LAT_CLIP
    } else {
        lat >= LAT_CLIP
    };
    in_cap.then(|| project_unclipped(lat, lon, south, yaw_deg))
}

fn unproject(nx: f64, ny: f64, south: bool, yaw_deg: f64) -> Option<(f64, f64)> {
    let r = nx.hypot(ny);
    if r > 1.0 + 1e-9 {
        return None;
    }
    let abs_lat = (90.0 - r.min(1.0) * LAT_SPAN).clamp(LAT_CLIP, 90.0);
    let lat = if south { -abs_lat } else { abs_lat };
    let y = if south { -ny } else { ny };
    let dlon = nx.atan2(y).to_degrees();
    Some((lat, astro::wrap_lon(dlon + yaw_deg)))
}

// ---------------------------------------------------------------------------
// Baked Natural Earth 256x256 Polar Land Mask (OnceLock)
// ---------------------------------------------------------------------------

struct PolarMask {
    bits: Vec<u8>,
}

impl PolarMask {
    #[inline]
    fn is_land_geo(&self, nx_geo: f64, ny_geo: f64) -> bool {
        let half = MASK_SIZE as f64 * 0.5;
        let ix = ((nx_geo + 1.0) * half).floor() as isize;
        let iy = ((ny_geo + 1.0) * half).floor() as isize;
        let limit = MASK_SIZE as isize;
        if !(0..limit).contains(&ix) || !(0..limit).contains(&iy) {
            return false;
        }
        self.bits[iy as usize * MASK_SIZE + ix as usize] != 0
    }
}

fn polar_land_mask(south: bool) -> &'static PolarMask {
    static NORTH: OnceLock<PolarMask> = OnceLock::new();
    static SOUTH: OnceLock<PolarMask> = OnceLock::new();
    if south {
        SOUTH.get_or_init(|| bake_polar_mask(true))
    } else {
        NORTH.get_or_init(|| bake_polar_mask(false))
    }
}

type CoastPt = (f64, f64, Vec3);

#[inline]
fn same_sphere_pt(a: Vec3, b: Vec3) -> bool {
    dot(a, b) > 0.999_999
}

fn closed_coast_rings() -> &'static [Vec<CoastPt>] {
    static RINGS: OnceLock<Vec<Vec<CoastPt>>> = OnceLock::new();
    RINGS.get_or_init(stitch_coast_rings)
}

fn stitch_coast_rings() -> Vec<Vec<CoastPt>> {
    let mut closed = Vec::new();
    let mut open = Vec::new();
    for ring in maps::coasts() {
        if ring.verts.len() < 3 {
            continue;
        }
        let pts: Vec<CoastPt> = ring.verts.iter().map(|v| (v.lat, v.lon, v.xyz)).collect();
        if same_sphere_pt(pts[0].2, pts[pts.len() - 1].2) {
            closed.push(pts);
        } else {
            open.push(pts);
        }
    }
    while let Some(mut chain) = open.pop() {
        extend_open_chain(&mut chain, &mut open);
        if chain.len() >= 3 && same_sphere_pt(chain[0].2, chain[chain.len() - 1].2) {
            closed.push(chain);
        }
    }
    closed
}

fn extend_open_chain(chain: &mut Vec<CoastPt>, open: &mut Vec<Vec<CoastPt>>) {
    while let Some((idx, rev)) = find_matching_piece(chain[chain.len() - 1].2, open) {
        let mut piece = open.swap_remove(idx);
        if rev {
            piece.reverse();
        }
        chain.extend_from_slice(&piece[1..]);
        if same_sphere_pt(chain[0].2, chain[chain.len() - 1].2) {
            break;
        }
    }
}

fn find_matching_piece(tail: Vec3, open: &[Vec<CoastPt>]) -> Option<(usize, bool)> {
    for (i, seg) in open.iter().enumerate() {
        if same_sphere_pt(tail, seg[0].2) {
            return Some((i, false));
        }
        if same_sphere_pt(tail, seg[seg.len() - 1].2) {
            return Some((i, true));
        }
    }
    None
}

fn ring_intersects_cap(pts: &[CoastPt], south: bool) -> bool {
    pts.len() >= 3
        && pts
            .iter()
            .any(|&(lat, _, _)| if south { lat <= -15.0 } else { lat >= 15.0 })
}

fn bake_polar_mask(south: bool) -> PolarMask {
    let half = MASK_SIZE as f64 * 0.5;
    let rings: Vec<Vec<(f64, f64)>> = closed_coast_rings()
        .iter()
        .filter(|r| ring_intersects_cap(r, south))
        .map(|r| {
            r.iter()
                .map(|&(lat, lon, _)| {
                    let (nx, ny) = project_unclipped(lat, lon, south, 0.0);
                    ((nx + 1.0) * half, (ny + 1.0) * half)
                })
                .collect()
        })
        .collect();
    let mut bits = vec![0u8; MASK_SIZE * MASK_SIZE];
    let mut xs = Vec::with_capacity(64);
    for y in 0..MASK_SIZE {
        xs.clear();
        collect_mask_xs(&rings, y as f64 + 0.5, &mut xs);
        xs.sort_by(f64::total_cmp);
        fill_mask_row(&mut bits[y * MASK_SIZE..(y + 1) * MASK_SIZE], &xs);
    }
    PolarMask { bits }
}

fn collect_mask_xs(rings: &[Vec<(f64, f64)>], sy: f64, xs: &mut Vec<f64>) {
    for ring in rings {
        let mut prev = ring[ring.len() - 1];
        for &cur in ring {
            let crosses = (prev.1 <= sy && cur.1 > sy) || (cur.1 <= sy && prev.1 > sy);
            if crosses {
                let t = (sy - prev.1) / (cur.1 - prev.1);
                xs.push(prev.0 + (cur.0 - prev.0) * t);
            }
            prev = cur;
        }
    }
}

fn fill_mask_row(row: &mut [u8], xs: &[f64]) {
    let limit = MASK_SIZE as isize;
    for pair in xs.as_chunks::<2>().0 {
        let lo = ((pair[0] - 0.5).ceil() as isize).clamp(0, limit) as usize;
        let hi = ((pair[1] - 0.5).ceil() as isize).clamp(0, limit) as usize;
        row[lo..hi].fill(1);
    }
}

// ---------------------------------------------------------------------------
// 5-Stop Monotonic Palette Transfer LUT [0..=100]
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct RampEntry {
    rgb: [u8; 3],
    alpha_u8: u32,
}

struct RampLut {
    entries: [RampEntry; 101],
}

impl RampLut {
    #[inline]
    fn get(&self, val: f32) -> RampEntry {
        let idx = val.round().clamp(0.0, 100.0) as usize;
        self.entries[idx]
    }
}

#[inline]
fn luminance(rgb: [u8; 3]) -> f32 {
    0.2126 * f32::from(rgb[0]) + 0.7152 * f32::from(rgb[1]) + 0.0722 * f32::from(rgb[2])
}

fn hue_stop_rgb(v: usize, stops: [[u8; 3]; 5]) -> [u8; 3] {
    if v <= 28 {
        stage25d::lerp_rgb(stops[0], stops[1], v.saturating_sub(5) as f32 / 23.0)
    } else if v <= 55 {
        stage25d::lerp_rgb(stops[1], stops[2], (v - 28) as f32 / 27.0)
    } else if v <= 78 {
        stage25d::lerp_rgb(stops[2], stops[3], (v - 55) as f32 / 23.0)
    } else if v <= 92 {
        stage25d::lerp_rgb(stops[3], stops[4], (v - 78) as f32 / 14.0)
    } else {
        stops[4]
    }
}

fn match_luminance(rgb: [u8; 3], hot: [u8; 3], target_l: f32) -> [u8; 3] {
    let cur = luminance(rgb).max(1.0);
    if cur >= target_l {
        stage25d::scale_rgb(rgb, target_l / cur)
    } else {
        let hot_l = luminance(hot).max(cur + 1.0);
        let t = ((target_l - cur) / (hot_l - cur)).clamp(0.0, 1.0);
        stage25d::lerp_rgb(rgb, hot, t)
    }
}

fn build_ramp_lut(pal: Palette, dim: bool) -> RampLut {
    let stops = [
        color_rgb(pal.secondary),
        color_rgb(pal.primary),
        color_rgb(pal.warn),
        color_rgb(pal.alert),
        color_rgb(pal.text),
    ];
    let (dim_l, dim_a) = if dim { (0.64, 0.72) } else { (1.0, 1.0) };
    let l_lo = 54.0 * dim_l;
    let l_hi = luminance(stops[4]).max(215.0) * dim_l;
    let mut entries = [RampEntry {
        rgb: [0, 0, 0],
        alpha_u8: 0,
    }; 101];
    let mut prev_l = 0.0f32;
    let mut prev_a = 0u32;
    for (v, slot) in entries.iter_mut().enumerate().skip(5) {
        let t = (v - 5) as f32 / 95.0;
        let target_l = (l_lo + t * (l_hi - l_lo)).max(prev_l + 0.05);
        let mut rgb = match_luminance(hue_stop_rgb(v, stops), stops[4], target_l);
        if luminance(rgb) < prev_l {
            rgb = match_luminance(rgb, stops[4], prev_l + 0.75);
        }
        prev_l = luminance(rgb);
        let a = (((0.26 + 0.70 * t) * dim_a) * 256.0).round() as u32;
        prev_a = a.clamp(prev_a, 256);
        *slot = RampEntry {
            rgb,
            alpha_u8: prev_a,
        };
    }
    RampLut { entries }
}

type RampLutCache = Vec<((u32, bool), Rc<RampLut>)>;

thread_local! {
    static RAMP_LUT_CACHE: RefCell<RampLutCache> = const { RefCell::new(Vec::new()) };
}

fn cached_ramp_lut(pal: Palette, dim: bool) -> Rc<RampLut> {
    let key = (holo::palette_hash(pal), dim);
    RAMP_LUT_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some(pos) = cache.iter().position(|(k, _)| *k == key) {
            return Rc::clone(&cache[pos].1);
        }
        let lut = Rc::new(build_ramp_lut(pal, dim));
        if cache.len() >= 16 {
            cache.remove(0);
        }
        cache.push((key, Rc::clone(&lut)));
        lut
    })
}

// ---------------------------------------------------------------------------
// Freshness State Machine
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Freshness {
    Demo,
    Live,
    Cached,
    Retry,
    Stale,
    Awaiting,
    Unavailable,
}

impl Freshness {
    const fn badge(self) -> &'static str {
        match self {
            Self::Demo => "DEMO GRID",
            Self::Live => "MODEL FORECAST",
            Self::Cached => "CACHED",
            Self::Retry => "RETRY",
            Self::Stale => "STALE MODEL",
            Self::Awaiting => "AWAITING NOAA",
            Self::Unavailable => "NOAA UNAVAILABLE",
        }
    }

    const fn is_dimmed(self) -> bool {
        matches!(self, Self::Cached | Self::Stale)
    }

    const fn color(self) -> Color {
        match self {
            Self::Demo => TEAL,
            Self::Live => MINT,
            Self::Cached | Self::Retry => AMBER,
            Self::Stale | Self::Unavailable => CORAL,
            Self::Awaiting => MUTED,
        }
    }
}

fn classify_freshness(demo: bool, clock: u64, snap: Option<&Snapshot>) -> Freshness {
    let Some(s) = snap else {
        return Freshness::Awaiting;
    };
    let Some(model) = s.aurora.as_deref() else {
        return if s.error.is_some() {
            Freshness::Unavailable
        } else {
            Freshness::Awaiting
        };
    };
    if demo || s.source.starts_with("LOCAL DISPLAY DATA") {
        return Freshness::Demo;
    }
    classify_live_model(clock, s, model.valid)
}

fn classify_live_model(clock: u64, snap: &Snapshot, valid: u64) -> Freshness {
    if clock > 0 && clock >= valid.saturating_add(STALE_GRACE_SECS) {
        return Freshness::Stale;
    }
    let cached_src = snap.source.to_ascii_uppercase().contains("CACHED");
    let expired_err = snap.error.is_some() && clock > 0 && clock >= valid;
    if cached_src || expired_err {
        return Freshness::Cached;
    }
    if snap.error.is_some() {
        return Freshness::Retry;
    }
    Freshness::Live
}

// ---------------------------------------------------------------------------
// Observer Sky-View & Space-Weather Drivers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct ObserverSky {
    you: u8,
    sky_el10: u8,
    horiz: u8,
    horiz_bearing: Option<f64>,
    twilight: &'static str,
    moon_alt: f64,
}

#[inline]
fn to_pct(val: f32) -> u8 {
    val.round().clamp(0.0, 100.0) as u8
}

fn twilight_stage(sun_el_deg: f64) -> &'static str {
    if sun_el_deg >= 0.0 {
        "DAY"
    } else if sun_el_deg >= -6.0 {
        "CIVIL"
    } else if sun_el_deg >= -12.0 {
        "NAUT"
    } else if sun_el_deg >= -18.0 {
        "ASTRO"
    } else {
        "DARK"
    }
}

fn compass_16(az_deg: f64) -> &'static str {
    const DIRS: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    let idx = ((az_deg.rem_euclid(360.0) + 11.25) / 22.5).floor() as usize % 16;
    DIRS[idx]
}

fn compute_observer_sky(model: &AuroraForecast, obs_lat: f64, obs_lon: f64) -> ObserverSky {
    let you = to_pct(model.sample(obs_lon as f32, obs_lat as f32));
    let obs_v = direction(obs_lat, obs_lon);
    let east = direction(0.0, obs_lon + 90.0);
    let north = cross(obs_v, east);
    let basis = (obs_v, east, north);
    let (sky_el10, horiz, horiz_bearing) = scan_horizon(model, (obs_lat, obs_lon), basis, you);
    let sun_el = astro::solar_elevation_deg(model.valid, obs_lat, obs_lon);
    let (moon_alt, _) = astro::lunar_look_angles(model.valid, obs_lat, obs_lon);
    ObserverSky {
        you,
        sky_el10,
        horiz,
        horiz_bearing,
        twilight: twilight_stage(sun_el),
        moon_alt,
    }
}

#[inline]
fn row_dlon(lat: i32, obs_cos: f64) -> i32 {
    let row_cos = f64::from(lat).to_radians().cos().abs().min(obs_cos);
    if row_cos < 0.25 {
        180
    } else {
        ((11.5 / row_cos).ceil() as i32).min(180)
    }
}

fn scan_horizon(
    model: &AuroraForecast,
    obs: (f64, f64),
    basis: (Vec3, Vec3, Vec3),
    you: u8,
) -> (u8, u8, Option<f64>) {
    let (obs_lat, obs_lon) = obs;
    let (obs_v, east, north) = basis;
    let lat_lo = (obs_lat - 11.0).floor().max(-90.0) as i32;
    let lat_hi = (obs_lat + 11.0).ceil().min(90.0) as i32;
    let obs_cos = obs_lat.to_radians().cos().abs();
    let c_lon = obs_lon.round() as i32;
    let (mut sky, mut horiz, mut best_v) = (you, 0u8, None);
    for lat in lat_lo..=lat_hi {
        let dlon = row_dlon(lat, obs_cos);
        for off in -dlon..=dlon {
            let lon = c_lon + off;
            let pv = direction(f64::from(lat), f64::from(lon));
            let cd = dot(obs_v, pv);
            if cd < HORIZ_COS {
                continue;
            }
            let val = to_pct(model.at(lon, lat));
            if cd >= SKY_EL10_COS {
                sky = sky.max(val);
            }
            if val > horiz {
                horiz = val;
                best_v = Some(pv);
            }
        }
    }
    let horiz = horiz.max(you);
    let bearing = best_v.map(|pv| {
        dot(pv, east)
            .atan2(dot(pv, north))
            .to_degrees()
            .rem_euclid(360.0)
    });
    (sky, horiz, bearing)
}

#[derive(Clone, Copy, Debug, Default)]
struct SpaceDrivers {
    bz_nt: Option<f64>,
    south_streak_min: usize,
    pdyn_npa: Option<f64>,
    kp: Option<(f64, KpPhase)>,
}

fn southward_streak(wind: &SolarWind) -> usize {
    let mut n = 0usize;
    for m in wind.minutes.iter().rev() {
        match m.bz_nt {
            Some(v) if v < 0.0 => n += 1,
            _ => break,
        }
    }
    n
}

fn wind_drivers(wind: Option<&SolarWind>) -> (Option<f64>, usize, Option<f64>) {
    let Some(w) = wind else {
        return (None, 0, None);
    };
    let last = w.minutes.last().copied().unwrap_or_default();
    (last.bz_nt, southward_streak(w), last.pressure_npa)
}

fn extract_space_drivers(solar: Option<&Snapshot>, valid: u64) -> SpaceDrivers {
    let Some(s) = solar else {
        return SpaceDrivers::default();
    };
    let (bz_nt, south_streak_min, pdyn_npa) = wind_drivers(s.solar_wind.as_deref());
    let kp = s.solar_kp.as_deref().and_then(|periods| {
        periods
            .iter()
            .filter(|p| p.start <= valid && valid < p.start.saturating_add(KP_BIN_SECS))
            .max_by_key(|p| p.phase)
            .map(|p| (p.index, p.phase))
    });
    SpaceDrivers {
        bz_nt,
        south_streak_min,
        pdyn_npa,
        kp,
    }
}

// ---------------------------------------------------------------------------
// Top-Level Entry Point & Terminal Layout
// ---------------------------------------------------------------------------

pub(crate) fn render_ctrl(buf: &mut Buffer, area: Rect, state: &SceneState, ctrl: AuroraCtrl) {
    if area.width < 10 || area.height < 4 {
        return;
    }
    let snap = state.snapshots.get("aurora");
    let fresh = classify_freshness(state.demo, state.clock, snap);
    render_header(buf, row(area, 0), ctrl, fresh, state.ascii);
    let Some(model) = snap.and_then(|s| s.aurora.as_deref()) else {
        render_missing(buf, area, snap, fresh);
        return;
    };
    render_time_strip(buf, row(area, 1), model, ctrl, state.ascii);
    let legend_y = area.height - 1;
    let body_h = area.height.saturating_sub(3);
    if body_h > 0 {
        let body = Rect::new(area.x, area.y + 2, area.width, body_h);
        render_body(buf, body, state, model, ctrl, fresh.is_dimmed());
    }
    let flags = (fresh.is_dimmed(), state.ascii, state.reduced_color);
    render_legend(buf, row(area, legend_y), ctrl, flags);
}

fn header_title(view: AuroraView, wide: bool) -> &'static str {
    match (view, wide) {
        (AuroraView::DualPoles, true) => " AURORAL OVAL / POLAR",
        (AuroraView::DualPoles, false) => " AURORA",
        (AuroraView::NorthDetail, true) => " AURORA / NORTH POLE",
        (AuroraView::NorthDetail, false) => " NORTH",
        (AuroraView::SouthDetail, true) => " AURORA / SOUTH POLE",
        (AuroraView::SouthDetail, false) => " SOUTH",
    }
}

fn frame_label(frame: AuroraFrame) -> &'static str {
    match frame {
        AuroraFrame::GeoFixed => "GEO",
        AuroraFrame::SunFixed => "SUN-TOP",
    }
}

fn render_header(buf: &mut Buffer, hdr: Rect, ctrl: AuroraCtrl, fresh: Freshness, ascii: bool) {
    theme::fill(buf, hdr, BAR);
    let title = header_title(ctrl.view, hdr.width >= 38);
    write(buf, hdr, title, bold(TEAL));
    let frame_tag = frame_label(ctrl.frame);
    let badge = fresh.badge();
    let sep = if ascii { " | " } else { " │ " };
    let full_len = frame_tag.len() + sep.len() + badge.len() + 1;
    if usize::from(hdr.width) > title.len() + full_len + 1 {
        let bx = hdr.right() - full_len as u16;
        let fr = Rect::new(bx, hdr.y, frame_tag.len() as u16, 1);
        write(buf, fr, frame_tag, fg(MUTED));
        let badge_x = hdr.right() - (badge.len() + 1) as u16;
        let br = Rect::new(badge_x, hdr.y, badge.len() as u16, 1);
        write(buf, br, badge, bold(fresh.color()));
    } else if usize::from(hdr.width) > title.len() + badge.len() + 2 {
        right(buf, hdr, &format!("{badge} "), bold(fresh.color()));
    }
}

fn render_missing(buf: &mut Buffer, area: Rect, snap: Option<&Snapshot>, fresh: Freshness) {
    let msg = snap
        .and_then(|s| s.error.as_deref())
        .unwrap_or("Awaiting NOAA SWPC OVATION forecast...");
    write(buf, row(area, 1), &format!(" {msg}"), fg(fresh.color()));
    if area.height >= 4 {
        write(
            buf,
            row(area, 2),
            " No fabricated oval or Kp substitution",
            fg(MUTED),
        );
    }
}

fn utc_hhmm(epoch: u64) -> String {
    let h = (epoch / 3600) % 24;
    let m = (epoch / 60) % 60;
    format!("{h:02}:{m:02}Z")
}

fn render_time_strip(
    buf: &mut Buffer,
    r: Rect,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    ascii: bool,
) {
    let lead_min = model.valid.saturating_sub(model.observed) / 60;
    let obs = utc_hhmm(model.observed);
    let val = utc_hhmm(model.valid);
    let deg = if ascii { "" } else { "°" };
    let ge = if ascii { ">=" } else { "≥" };
    let text = if r.width >= 68 {
        format!(
            " OBS {obs}  VALID {val} (+{lead_min}m)  N {} PK {}  S {} PK {}  T{ge}{}",
            fmt_edge_opt(model.edge_min[0], deg),
            model.peaks[0],
            fmt_edge_opt(model.edge_min[1], deg),
            model.peaks[1],
            ctrl.threshold
        )
    } else if r.width >= 38 {
        format!(
            " OBS {obs} VALID {val} (+{lead_min}m) T{ge}{}",
            ctrl.threshold
        )
    } else {
        format!(" {obs}->{val} +{lead_min}m")
    };
    write(buf, r, &text, fg(TEXT));
}

fn fmt_edge_opt(edge: u8, deg: &str) -> String {
    if edge == AuroraForecast::NO_EDGE {
        "--".into()
    } else {
        format!("{edge}{deg}")
    }
}

fn render_body(
    buf: &mut Buffer,
    body: Rect,
    state: &SceneState,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    dim: bool,
) {
    let (plot, deck) = split_body(body, ctrl.view);
    if !plot.is_empty() {
        render_visual_slot(buf, plot, state, model, ctrl, dim);
    }
    if !deck.is_empty() {
        match ctrl.view {
            AuroraView::DualPoles => render_dual_deck(buf, deck, model, state.ascii),
            AuroraView::NorthDetail | AuroraView::SouthDetail => {
                render_detail_deck(buf, deck, state, model, ctrl);
            }
        }
    }
}

fn split_body(body: Rect, view: AuroraView) -> (Rect, Rect) {
    let deck_h = match view {
        AuroraView::DualPoles => u16::from(body.height >= 6),
        AuroraView::NorthDetail | AuroraView::SouthDetail => {
            if body.height >= 12 {
                5
            } else if body.height >= 7 {
                3
            } else {
                0
            }
        }
    };
    let plot_h = body.height.saturating_sub(deck_h);
    (
        Rect::new(body.x, body.y, body.width, plot_h),
        Rect::new(body.x, body.y + plot_h, body.width, deck_h),
    )
}

fn render_dual_deck(buf: &mut Buffer, deck: Rect, model: &AuroraForecast, ascii: bool) {
    let deg = if ascii { "" } else { "°" };
    let n_str = format!(
        " N: EDGE {} PK {} {:.1}M km2",
        fmt_edge_opt(model.edge_min[0], deg),
        model.peaks[0],
        model.area_mkm2[0]
    );
    let s_str = format!(
        "S: EDGE {} PK {} {:.1}M km2 ",
        fmt_edge_opt(model.edge_min[1], deg),
        model.peaks[1],
        model.area_mkm2[1]
    );
    write(buf, deck, &n_str, fg(MUTED));
    if usize::from(deck.width) > n_str.len() + s_str.len() + 1 {
        right(buf, deck, &s_str, fg(MUTED));
    }
}

fn render_detail_deck(
    buf: &mut Buffer,
    deck: Rect,
    state: &SceneState,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
) {
    let (obs_name, obs_lat, obs_lon) = state.observer;
    let ascii_name;
    let obs_name = if state.ascii && !obs_name.is_ascii() {
        ascii_name = obs_name.replace(|c: char| !c.is_ascii(), "?");
        ascii_name.as_str()
    } else {
        obs_name
    };
    let sky = compute_observer_sky(model, obs_lat, obs_lon);
    let drivers = extract_space_drivers(state.snapshots.get("solar"), model.valid);
    let deg = if state.ascii { "" } else { "°" };
    let ge = if state.ascii { ">=" } else { "≥" };
    if deck.width >= 66 && deck.height >= 5 {
        let half = deck.width / 2;
        let left = Rect::new(deck.x, deck.y, half, deck.height);
        let right_r = Rect::new(deck.x + half, deck.y, deck.width - half, deck.height);
        write_sky_card(buf, left, obs_name, (obs_lat, obs_lon), sky, (deg, ge));
        write_driver_card(buf, right_r, model, ctrl, drivers, deg);
    } else {
        write_compact_deck(buf, deck, obs_name, sky, drivers, (deg, ge));
    }
}

fn take_columns(s: &str, mut remaining: usize) -> std::borrow::Cow<'_, str> {
    if s.is_ascii() {
        return s[..remaining.min(s.len())].into();
    }
    let mut short = String::new();
    for grapheme in Span::raw(s).styled_graphemes(ratatui::style::Style::default()) {
        let width = Span::raw(grapheme.symbol).width();
        if width > remaining {
            break;
        }
        remaining -= width;
        short.push_str(grapheme.symbol);
    }
    short.into()
}

fn format_you_line(width: usize, name: &str, obs: (f64, f64), you: u8) -> String {
    let (lat, lon) = obs;
    let ns = if lat >= 0.0 { 'N' } else { 'S' };
    let ew = if lon >= 0.0 { 'E' } else { 'W' };
    let val = format!(" VAL {you}");
    let coords = format!(" {:.1}{ns} {:.1}{ew}", lat.abs(), lon.abs());
    let prefix = " YOU ";
    let fixed_full = prefix.len() + coords.len() + val.len();
    if width >= fixed_full + 2 {
        let short = take_columns(name, width - fixed_full);
        return format!("{prefix}{short}{coords}{val}");
    }
    let fixed_min = prefix.len() + val.len();
    if width >= fixed_min {
        let short = take_columns(name, width - fixed_min);
        return format!("{prefix}{short}{val}");
    }
    val
}

fn format_compact_you(width: usize, name: &str, sky: ObserverSky, ge: &str) -> String {
    let bear = sky.horiz_bearing.map_or("--", compass_16);
    let (you, el10, hor) = (sky.you, sky.sky_el10, sky.horiz);
    let tail = format!(":{you} SKY{ge}10:{el10} HOR:{hor} {bear}");
    let tail_cols = Span::raw(tail.as_str()).width();
    let prefix = " YOU ";
    if width >= prefix.len() + tail_cols {
        let short = take_columns(name, width - prefix.len() - tail_cols);
        return format!("{prefix}{short}{tail}");
    }
    let min_tail = format!(" VAL {} SKY {} HOR {}", sky.you, sky.sky_el10, sky.horiz);
    if width >= min_tail.len() {
        return min_tail;
    }
    format!(" VAL {}", sky.you)
}

fn write_sky_card(
    buf: &mut Buffer,
    r: Rect,
    name: &str,
    obs: (f64, f64),
    sky: ObserverSky,
    syms: (&str, &str),
) {
    let (deg, ge) = syms;
    let bear = sky.horiz_bearing.map_or_else(
        || "--".into(),
        |az| format!("{} ({az:.0}{deg})", compass_16(az)),
    );
    write(buf, row(r, 0), " OBSERVER SKY-VIEW", bold(TEAL));
    let you_line = format_you_line(usize::from(r.width), name, obs, sky.you);
    write(buf, row(r, 1), &you_line, fg(TEXT));
    let sky_col = if sky.sky_el10 >= 25 { MINT } else { TEXT };
    let sky_line = format!(" SKY{ge}10{deg}EL (4.5{deg})  MAX {}", sky.sky_el10);
    write(buf, row(r, 2), &sky_line, fg(sky_col));
    let hor_col = if sky.horiz >= 25 { AMBER } else { TEXT };
    let hor_line = format!(" HORIZ (10.6{deg})     MAX {} {bear}", sky.horiz);
    write(buf, row(r, 3), &hor_line, fg(hor_col));
    let tw = sky.twilight;
    let ma = sky.moon_alt;
    let tw_line = format!(" TWILIGHT {tw}   MOON {ma:+.0}{deg}");
    write(buf, row(r, 4), &tw_line, fg(MUTED));
}

fn write_driver_card(
    buf: &mut Buffer,
    r: Rect,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    drv: SpaceDrivers,
    deg: &str,
) {
    write(buf, row(r, 0), " SPACE-WEATHER DRIVERS", bold(TEAL));
    let streak = drv.south_streak_min;
    let bz = match drv.bz_nt {
        Some(v) if streak > 0 => format!("{v:+.1}nT ({streak}m S)"),
        Some(v) => format!("{v:+.1}nT"),
        None => "--".into(),
    };
    let pd = drv
        .pdyn_npa
        .map_or_else(|| "--".into(), |v| format!("{v:.1}nPa"));
    let kp = drv.kp.map_or_else(
        || "--".into(),
        |(k, p)| format!("{k:.1} {}", kp_phase_tag(p)),
    );
    let (mer_pk, mer_lat) = meridian_peak(model, ctrl.view.is_south(), ctrl.meridian_deg);
    let hemi = if ctrl.view.is_south() { 'S' } else { 'N' };
    write(
        buf,
        row(r, 1),
        &format!(" IMF Bz  {bz}"),
        fg(bz_color(drv.bz_nt)),
    );
    write(buf, row(r, 2), &format!(" Pdyn    {pd}"), fg(TEXT));
    write(buf, row(r, 3), &format!(" Kp(VAL) {kp}"), fg(TEXT));
    let mer_line = format!(
        " MER {}{deg}  PK {mer_pk} @ {mer_lat:.0}{deg}{hemi}",
        ctrl.meridian_deg
    );
    write(buf, row(r, 4), &mer_line, fg(MUTED));
}

fn write_compact_deck(
    buf: &mut Buffer,
    r: Rect,
    name: &str,
    sky: ObserverSky,
    drv: SpaceDrivers,
    syms: (&str, &str),
) {
    let (deg, ge) = syms;
    let line0 = format_compact_you(usize::from(r.width), name, sky, ge);
    write(buf, row(r, 0), &line0, fg(TEXT));
    let line1 = format!(" {} MOON {:+.0}{deg}", sky.twilight, sky.moon_alt);
    write(buf, row(r, 1), &line1, fg(MUTED));
    let bz = drv
        .bz_nt
        .map_or_else(|| "--".into(), |v| format!("{v:+.1}nT"));
    let pd = drv
        .pdyn_npa
        .map_or_else(|| "--".into(), |v| format!("{v:.1}nPa"));
    let kp = drv.kp.map_or_else(
        || "--".into(),
        |(k, p)| format!("{k:.1}{}", kp_phase_tag(p)),
    );
    write(
        buf,
        row(r, 2),
        &format!(" Bz {bz} P {pd} Kp {kp}"),
        fg(MUTED),
    );
}

fn kp_phase_tag(phase: KpPhase) -> &'static str {
    match phase {
        KpPhase::Observed => "Obs",
        KpPhase::Estimated => "Est",
        KpPhase::Predicted => "Pred",
    }
}

fn bz_color(bz: Option<f64>) -> Color {
    match bz {
        Some(v) if v <= -5.0 => CORAL,
        Some(v) if v < 0.0 => AMBER,
        Some(_) => MINT,
        None => MUTED,
    }
}

fn meridian_peak(model: &AuroraForecast, south: bool, mer_deg: i16) -> (u8, f32) {
    let lon = f32::from(mer_deg);
    let (mut best_v, mut best_lat) = (0.0f32, 40.0f32);
    for step in 0..=50 {
        let abs_lat = 40.0 + step as f32;
        let lat = if south { -abs_lat } else { abs_lat };
        let v = model.sample(lon, lat);
        if v > best_v {
            best_v = v;
            best_lat = abs_lat;
        }
    }
    (to_pct(best_v), best_lat)
}

fn draw_legend_swatches(
    buf: &mut Buffer,
    r: Rect,
    mut x: u16,
    lut: &RampLut,
    ascii: bool,
    reduced: bool,
) -> u16 {
    let swatches = [12usize, 32, 56, 78, 96];
    let ascii_ch = ['.', ':', '=', '+', '*'];
    let plain = ascii || reduced;
    for (i, &v) in swatches.iter().enumerate() {
        if x >= r.right() {
            break;
        }
        let rgb = lut.entries[v].rgb;
        let col = if plain {
            TEXT
        } else {
            Color::Rgb(rgb[0], rgb[1], rgb[2])
        };
        let sym = if ascii { ascii_ch[i] } else { '█' };
        buf[(x, r.y)].set_char(sym).set_style(fg(col));
        x = x.saturating_add(1);
    }
    x
}

fn legend_caveat(w: usize) -> &'static str {
    if w >= 27 {
        "NOT LOCAL VIS"
    } else if w >= 20 {
        "NO VIS"
    } else if w >= 5 {
        "!VIS"
    } else {
        ""
    }
}

fn draw_legend_prefix(
    buf: &mut Buffer,
    r: Rect,
    budget: usize,
    lut: &RampLut,
    flags: (bool, bool),
) -> u16 {
    let (ascii, reduced) = flags;
    if budget >= 18 {
        write(buf, r, " MODEL 0-100 ", fg(MUTED));
        return draw_legend_swatches(buf, r, r.x + 13, lut, ascii, reduced);
    }
    if budget >= 12 {
        write(buf, r, " 0-100 ", fg(MUTED));
        return draw_legend_swatches(buf, r, r.x + 7, lut, ascii, reduced);
    }
    if budget >= 6 {
        return draw_legend_swatches(buf, r, r.x + 1, lut, ascii, reduced);
    }
    r.x
}

fn render_legend(buf: &mut Buffer, r: Rect, ctrl: AuroraCtrl, flags: (bool, bool, bool)) {
    let (dim, ascii, reduced) = flags;
    theme::fill(buf, r, BAR);
    let w = usize::from(r.width);
    let caveat = legend_caveat(w);
    if caveat.is_empty() {
        return;
    }
    let lut = cached_ramp_lut(theme::pal(), dim);
    let budget = w.saturating_sub(caveat.len() + 1);
    let x = draw_legend_prefix(buf, r, budget, lut.as_ref(), (ascii, reduced));
    let cav_str = format!(" {caveat}");
    let cav_rect = Rect::new(x, r.y, r.right().saturating_sub(x), 1);
    write(buf, cav_rect, &cav_str, bold(AMBER));
    let hints = match ctrl.view {
        AuroraView::DualPoles => "[V]VIEW [T]FRAME [+/-]THR [F]OBS ",
        _ => "[V]VIEW [W/S]POLE [A/D]MER [F]OBS ",
    };
    let used = usize::from(x.saturating_sub(r.x)) + cav_str.len();
    if w > used + hints.len() + 1 {
        right(buf, r, hints, fg(MUTED));
    }
}

// ---------------------------------------------------------------------------
// Unified Single Static-Cached Kitty GPU Slot + Half-Block / ASCII Fallback
// ---------------------------------------------------------------------------

fn aurora_sig(
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    dim: bool,
    obs: (f64, f64),
    pal_hash: u32,
) -> u64 {
    let mut sig = Signature::new();
    sig.push(SIG_DOMAIN);
    sig.push(model.fingerprint);
    sig.push(model.valid);
    sig.push(ctrl.view.tag());
    sig.push(ctrl.frame.tag());
    sig.push(ctrl.meridian_deg as u64);
    sig.push(u64::from(ctrl.threshold));
    sig.push(u64::from(ctrl.show_observer));
    sig.push(u64::from(dim));
    sig.push((obs.0 * 100.0).round() as i64 as u64);
    sig.push((obs.1 * 100.0).round() as i64 as u64);
    sig.push(u64::from(pal_hash));
    sig.finish()
}

fn render_visual_slot(
    buf: &mut Buffer,
    plot: Rect,
    state: &SceneState,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    dim: bool,
) {
    let obs = (state.observer.1, state.observer.2);
    let pal = theme::pal();
    let sig = aurora_sig(model, ctrl, dim, obs, holo::palette_hash(pal));
    let gpu_drawn = kitty::render_panel_raw(plot, sig, |pix| {
        render_gpu(pix, model, ctrl, dim, obs);
    });
    if gpu_drawn {
        holo::register_rect(plot);
    } else {
        let flags = (dim, state.ascii, state.reduced_color);
        render_fallback_with_sig(buf, plot, model, ctrl, obs, flags, sig);
    }
}

// ---------------------------------------------------------------------------
// GPU Framebuffer Renderer (HOLOCORE v3)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct DiscGeom {
    cx: f32,
    cy: f32,
    r: f32,
    south: bool,
    yaw_deg: f64,
}

#[derive(Clone, Copy)]
struct DiscStyle {
    ocean: [u8; 3],
    land_a: [u8; 3],
    land_b: [u8; 3],
    day_tint: [u8; 3],
    twilight_tint: [u8; 3],
    grid: [u8; 3],
    edge: [u8; 3],
    sec: [u8; 3],
    warn: [u8; 3],
    reticle: [u8; 3],
    text: [u8; 3],
}

fn build_disc_style(pal: Palette, dim: bool) -> DiscStyle {
    let k = if dim { 0.72 } else { 1.0 };
    let night = color_rgb(pal.night_bg);
    let fill_a = color_rgb(pal.fill_a);
    let edge = color_rgb(pal.edge);
    DiscStyle {
        ocean: stage25d::scale_rgb(night, 0.82 * k),
        land_a: stage25d::scale_rgb(stage25d::lerp_rgb(night, fill_a, 0.58), k),
        land_b: stage25d::scale_rgb(stage25d::lerp_rgb(night, fill_a, 0.42), k),
        day_tint: stage25d::scale_rgb(color_rgb(pal.secondary), 0.24 * k),
        twilight_tint: stage25d::scale_rgb(color_rgb(pal.warn), 0.16 * k),
        grid: stage25d::scale_rgb(color_rgb(pal.grid), k),
        edge: stage25d::scale_rgb(edge, k),
        sec: stage25d::scale_rgb(color_rgb(pal.secondary), k),
        warn: stage25d::scale_rgb(color_rgb(pal.warn), k),
        reticle: stage25d::scale_rgb(color_rgb(pal.reticle), k),
        text: stage25d::scale_rgb(color_rgb(pal.text), k),
    }
}

fn render_gpu(
    pix: &mut PixelFb,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    dim: bool,
    obs: (f64, f64),
) {
    if pix.w < 16 || pix.h < 16 {
        return;
    }
    let pal = theme::pal();
    let style = build_disc_style(pal, dim);
    let lut = cached_ramp_lut(pal, dim);
    fb::draw_cockpit_backdrop(pix);
    match ctrl.view {
        AuroraView::DualPoles => render_dual_gpu(pix, model, ctrl, &style, lut.as_ref(), obs),
        AuroraView::NorthDetail | AuroraView::SouthDetail => {
            render_detail_gpu(pix, model, ctrl, &style, lut.as_ref(), obs);
        }
    }
    stage25d::draw_chamber_frame(pix, style.edge, style.sec);
}

fn render_dual_gpu(
    pix: &mut PixelFb,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    style: &DiscStyle,
    lut: &RampLut,
    obs: (f64, f64),
) {
    let wf = pix.w as f32;
    let hf = pix.h as f32;
    let yaw_n = frame_yaw(ctrl.frame, model.valid, false);
    let yaw_s = frame_yaw(ctrl.frame, model.valid, true);
    let (north, south) = if pix.w >= pix.h {
        let mid = wf * 0.5;
        let r = (mid.min(hf) * 0.44).max(6.0);
        draw_v_divider(pix, mid.round() as usize, style.edge, style.sec);
        let n = DiscGeom {
            cx: mid * 0.5,
            cy: hf * 0.5,
            r,
            south: false,
            yaw_deg: yaw_n,
        };
        let s = DiscGeom {
            cx: mid * 1.5,
            cy: hf * 0.5,
            r,
            south: true,
            yaw_deg: yaw_s,
        };
        (n, s)
    } else {
        let mid = hf * 0.5;
        let r = (wf.min(mid) * 0.44).max(6.0);
        draw_h_divider(pix, mid.round() as usize, style.edge, style.sec);
        let n = DiscGeom {
            cx: wf * 0.5,
            cy: mid * 0.5,
            r,
            south: false,
            yaw_deg: yaw_n,
        };
        let s = DiscGeom {
            cx: wf * 0.5,
            cy: mid * 1.5,
            r,
            south: true,
            yaw_deg: yaw_s,
        };
        (n, s)
    };
    let obs_opt = ctrl.show_observer.then_some(obs);
    render_polar_disc(pix, model, north, style, lut, ctrl, None, obs_opt);
    render_polar_disc(pix, model, south, style, lut, ctrl, None, obs_opt);
}

fn render_detail_gpu(
    pix: &mut PixelFb,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    style: &DiscStyle,
    lut: &RampLut,
    obs: (f64, f64),
) {
    let south = ctrl.view.is_south();
    let yaw_deg = frame_yaw(ctrl.frame, model.valid, south);
    let obs_opt = ctrl.show_observer.then_some(obs);
    if pix.w >= pix.h * 5 / 4 {
        let split = (pix.w * 56 / 100).max(16);
        draw_v_divider(pix, split, style.edge, style.sec);
        let r = ((split as f32).min(pix.h as f32) * 0.45).max(8.0);
        let geom = DiscGeom {
            cx: split as f32 * 0.5,
            cy: pix.h as f32 * 0.5,
            r,
            south,
            yaw_deg,
        };
        render_polar_disc(
            pix,
            model,
            geom,
            style,
            lut,
            ctrl,
            Some(ctrl.meridian_deg),
            obs_opt,
        );
        let span = (split + 6, pix.w.saturating_sub(8));
        render_meridian_profile(pix, span, model, ctrl, style, lut, obs_opt);
    } else {
        let r = ((pix.w as f32).min(pix.h as f32) * 0.45).max(8.0);
        let geom = DiscGeom {
            cx: pix.w as f32 * 0.5,
            cy: pix.h as f32 * 0.5,
            r,
            south,
            yaw_deg,
        };
        render_polar_disc(
            pix,
            model,
            geom,
            style,
            lut,
            ctrl,
            Some(ctrl.meridian_deg),
            obs_opt,
        );
    }
}

fn draw_v_divider(pix: &mut PixelFb, sx: usize, edge: [u8; 3], accent: [u8; 3]) {
    if sx >= pix.w || pix.h < 12 {
        return;
    }
    let y0 = 6.min(pix.h);
    let y1 = pix.h.saturating_sub(6);
    for y in y0..y1 {
        pix.blend_over_u8(sx, y, edge, 180);
    }
    let cap = 10.min((y1 - y0) / 4);
    for y in y0..y0 + cap {
        pix.blend_over_u8(sx, y, accent, 210);
    }
    for y in y1 - cap..y1 {
        pix.blend_over_u8(sx, y, accent, 210);
    }
}

fn draw_h_divider(pix: &mut PixelFb, sy: usize, edge: [u8; 3], accent: [u8; 3]) {
    if sy >= pix.h || pix.w < 12 {
        return;
    }
    let x0 = 6.min(pix.w);
    let x1 = pix.w.saturating_sub(6);
    pix.blend_span_u8(sy, x0, x1, edge, 180);
    let cap = 10.min((x1 - x0) / 4);
    pix.blend_span_u8(sy, x0, x0 + cap, accent, 210);
    pix.blend_span_u8(sy, x1 - cap, x1, accent, 210);
}

#[allow(clippy::too_many_arguments)]
fn render_polar_disc(
    pix: &mut PixelFb,
    model: &AuroraForecast,
    geom: DiscGeom,
    style: &DiscStyle,
    lut: &RampLut,
    ctrl: AuroraCtrl,
    meridian: Option<i16>,
    obs: Option<(f64, f64)>,
) {
    fill_disc_pixels(pix, model, geom, style, lut);
    draw_disc_graticule(pix, geom, style);
    draw_disc_coastlines(pix, geom, style);
    draw_disc_mag_overlays(pix, geom, style);
    draw_disc_curtains(pix, model, geom, lut, ctrl.threshold);
    draw_disc_bezel(pix, geom, style, ctrl.frame);
    if let Some(mer) = meridian {
        draw_meridian_sweep(pix, geom, mer, style);
    }
    if let Some((lat, lon)) = obs {
        draw_observer_marker(pix, geom, lat, lon, style);
    }
}

fn fill_disc_pixels(
    pix: &mut PixelFb,
    model: &AuroraForecast,
    geom: DiscGeom,
    style: &DiscStyle,
    lut: &RampLut,
) {
    let sun = astro::subsolar_vec(model.valid);
    let mask = polar_land_mask(geom.south);
    let (sin_y, cos_y) = geom.yaw_deg.to_radians().sin_cos();
    let y0 = (geom.cy - geom.r - 1.0).floor().max(0.0) as usize;
    let y1 = ((geom.cy + geom.r + 1.0).ceil() as usize).min(pix.h);
    let x0 = (geom.cx - geom.r - 1.0).floor().max(0.0) as usize;
    let x1 = ((geom.cx + geom.r + 1.0).ceil() as usize).min(pix.w);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let inv_r = f64::from(geom.r.recip());
    let stride = pix.w * 4;
    let rows = &mut pix.rgba[y0 * stride..y1 * stride];
    holo::pool::par_rows_mut(rows, stride, 1, 8, |sy, stripe| {
        for (local_y, row) in stripe.chunks_exact_mut(stride).enumerate() {
            let y = y0 + sy + local_y;
            let ny = (y as f64 + 0.5 - f64::from(geom.cy)) * inv_r;
            let pixels = row.as_chunks_mut::<4>().0;
            for (xi, px) in pixels[x0..x1].iter_mut().enumerate() {
                let x = x0 + xi;
                let nx = (x as f64 + 0.5 - f64::from(geom.cx)) * inv_r;
                if nx * nx + ny * ny > 1.0 {
                    continue;
                }
                let geo = rotate_to_geo(nx, ny, geom.south, sin_y, cos_y);
                let rgb = shade_polar_texel(model, mask, sun, geom.south, geo, y, style, lut);
                *px = [rgb[0], rgb[1], rgb[2], 255];
            }
        }
    });
}

#[inline]
fn rotate_to_geo(nx: f64, ny: f64, south: bool, sin_y: f64, cos_y: f64) -> (f64, f64) {
    if south {
        (nx * cos_y - ny * sin_y, ny * cos_y + nx * sin_y)
    } else {
        (nx * cos_y + ny * sin_y, ny * cos_y - nx * sin_y)
    }
}

#[derive(Clone, Copy)]
struct PolarTexel {
    lat: f64,
    lon: f64,
    val: f32,
    sin_el: f32,
}

fn sample_polar_texel(
    model: &AuroraForecast,
    sun: Vec3,
    south: bool,
    geo: (f64, f64),
) -> PolarTexel {
    let (nx_geo, ny_geo) = geo;
    let r = nx_geo.hypot(ny_geo).min(1.0);
    let abs_lat = 90.0 - r * LAT_SPAN;
    let lat = if south { -abs_lat } else { abs_lat };
    let y_axis = if south { -ny_geo } else { ny_geo };
    let lon = nx_geo.atan2(y_axis).to_degrees();
    let (sin_abs_lat, cos_lat) = abs_lat.to_radians().sin_cos();
    let sin_lat = if south { -sin_abs_lat } else { sin_abs_lat };
    let inv_r = if r > 1e-12 { r.recip() } else { 0.0 };
    let sin_lon = nx_geo * inv_r;
    let cos_lon = y_axis * inv_r;
    let dir = [cos_lon * cos_lat, sin_lon * cos_lat, sin_lat];
    PolarTexel {
        lat,
        lon,
        val: model.sample(lon as f32, lat as f32),
        sin_el: dot(dir, sun) as f32,
    }
}

#[allow(clippy::too_many_arguments)]
fn shade_polar_texel(
    model: &AuroraForecast,
    mask: &PolarMask,
    sun: Vec3,
    south: bool,
    geo: (f64, f64),
    py: usize,
    style: &DiscStyle,
    lut: &RampLut,
) -> [u8; 3] {
    let texel = sample_polar_texel(model, sun, south, geo);
    shade_polar_texel_sample(mask, geo, py, style, lut, &texel)
}

fn shade_polar_texel_sample(
    mask: &PolarMask,
    geo: (f64, f64),
    py: usize,
    style: &DiscStyle,
    lut: &RampLut,
    texel: &PolarTexel,
) -> [u8; 3] {
    let (nx_geo, ny_geo) = geo;
    let base = if mask.is_land_geo(nx_geo, ny_geo) {
        if py.is_multiple_of(2) {
            style.land_a
        } else {
            style.land_b
        }
    } else {
        style.ocean
    };
    let lit = apply_solar_twilight(base, texel.sin_el, style);
    blend_aurora_texel(lit, texel.val, lut)
}

#[inline]
fn apply_solar_twilight(base: [u8; 3], sin_el: f32, style: &DiscStyle) -> [u8; 3] {
    if sin_el >= 0.0 {
        let lift = 0.10 + 0.28 * sin_el.sqrt();
        stage25d::lerp_rgb(base, style.day_tint, lift)
    } else if sin_el >= -0.1045 {
        stage25d::lerp_rgb(base, style.twilight_tint, 0.24)
    } else if sin_el >= -0.2079 {
        stage25d::scale_rgb(base, 0.88)
    } else if sin_el >= -0.3090 {
        stage25d::scale_rgb(base, 0.78)
    } else {
        stage25d::scale_rgb(base, 0.68)
    }
}

#[inline]
fn blend_aurora_texel(base: [u8; 3], val: f32, lut: &RampLut) -> [u8; 3] {
    if val < 5.0 {
        return base;
    }
    let e = lut.get(val);
    let inv = 256 - e.alpha_u8;
    let mut out = [
        ((u32::from(base[0]) * inv + u32::from(e.rgb[0]) * e.alpha_u8) >> 8) as u8,
        ((u32::from(base[1]) * inv + u32::from(e.rgb[1]) * e.alpha_u8) >> 8) as u8,
        ((u32::from(base[2]) * inv + u32::from(e.rgb[2]) * e.alpha_u8) >> 8) as u8,
    ];
    if val >= 75.0 {
        let hot = ((val - 75.0) / 25.0).clamp(0.0, 1.0) * 0.22;
        out = [
            (f32::from(out[0]) + f32::from(e.rgb[0]) * hot).min(255.0) as u8,
            (f32::from(out[1]) + f32::from(e.rgb[1]) * hot).min(255.0) as u8,
            (f32::from(out[2]) + f32::from(e.rgb[2]) * hot).min(255.0) as u8,
        ];
    }
    out
}

fn disc_xy(geom: DiscGeom, lat: f64, lon: f64) -> Option<(f32, f32)> {
    let (nx, ny) = project(lat, lon, geom.south, geom.yaw_deg)?;
    Some((geom.cx + nx as f32 * geom.r, geom.cy + ny as f32 * geom.r))
}

fn draw_disc_graticule(pix: &mut PixelFb, geom: DiscGeom, style: &DiscStyle) {
    for lat in [50.0_f32, 60.0, 70.0, 80.0] {
        let rad = geom.r * ((90.0 - lat) / LAT_SPAN as f32);
        pix.ring_aa(geom.cx, geom.cy, rad, style.grid, 0.42, 0.0, 0.34, false);
    }
    for k in 0..8 {
        let ang = k as f32 * TAU_F32 / 8.0;
        let (s, c) = ang.sin_cos();
        let p0 = (geom.cx + c * geom.r * 0.12, geom.cy + s * geom.r * 0.12);
        let p1 = (geom.cx + c * geom.r, geom.cy + s * geom.r);
        pix.line_aa(p0, p1, style.grid, 0.40, 0.0, 0.22, false);
    }
}

fn draw_disc_coastlines(pix: &mut PixelFb, geom: DiscGeom, style: &DiscStyle) {
    for ring in closed_coast_rings() {
        if !ring_intersects_cap(ring, geom.south) {
            continue;
        }
        let mut prev = disc_xy(geom, ring[0].0, ring[0].1);
        for &(lat, lon, _) in &ring[1..] {
            let cur = disc_xy(geom, lat, lon);
            if let (Some(a), Some(b)) = (prev, cur)
                && (a.0 - b.0).hypot(a.1 - b.1) < geom.r * 0.45
            {
                pix.line_aa(a, b, style.edge, 0.48, 0.0, 0.65, false);
            }
            prev = cur;
        }
    }
}

fn draw_disc_mag_overlays(pix: &mut PixelFb, geom: DiscGeom, style: &DiscStyle) {
    let pole = if geom.south { MAG_SOUTH } else { MAG_NORTH };
    for mag_lat in [60.0_f64, 70.0] {
        let ring = astro::mag_small_circle(pole, mag_lat, 72);
        for (i, seg) in ring.windows(2).enumerate() {
            if !i.is_multiple_of(2) {
                continue;
            }
            if let (Some(a), Some(b)) = (
                disc_xy(geom, seg[0].0, seg[0].1),
                disc_xy(geom, seg[1].0, seg[1].1),
            ) {
                pix.line_aa(a, b, style.reticle, 0.48, 0.0, 0.42, false);
            }
        }
    }
    if let Some((px, py)) = disc_xy(geom, pole.0, pole.1) {
        let d = 3.5f32;
        let pts = [(px, py - d), (px + d, py), (px, py + d), (px - d, py)];
        for k in 0..4 {
            pix.line_aa(
                pts[k],
                pts[(k + 1) & 3],
                style.reticle,
                0.55,
                0.8,
                0.85,
                true,
            );
        }
    }
}

#[derive(Clone, Copy)]
struct CurtainSample {
    pt: (f32, f32),
    lift: f32,
    peak: f32,
}

fn sample_curtain_ring(
    model: &AuroraForecast,
    geom: DiscGeom,
    threshold: u8,
) -> [Option<CurtainSample>; 72] {
    let thr = f32::from(threshold);
    let max_lift = (geom.r * 0.11).clamp(3.0, 12.0);
    std::array::from_fn(|i| {
        let lon = i as f64 * 5.0;
        let (eq_lat, peak) = scan_azimuth_threshold(model, geom.south, lon as f32, thr)?;
        let pt = disc_xy(geom, eq_lat, lon)?;
        let lift = max_lift * (0.28 + 0.72 * (peak / 100.0).clamp(0.0, 1.0));
        Some(CurtainSample { pt, lift, peak })
    })
}

fn interp_crossing_lat(
    step: usize,
    abs_lat: f32,
    prev_v: f32,
    v: f32,
    thr: f32,
    south: bool,
) -> f64 {
    let frac = if step == 0 || (v - prev_v).abs() < 1e-3 {
        0.0
    } else {
        ((thr - prev_v) / (v - prev_v)).clamp(0.0, 1.0)
    };
    let cross_abs = f64::from((abs_lat - 1.0 + frac).clamp(40.0, 90.0));
    if south { -cross_abs } else { cross_abs }
}

fn scan_azimuth_threshold(
    model: &AuroraForecast,
    south: bool,
    lon: f32,
    thr: f32,
) -> Option<(f64, f32)> {
    let mut prev_v = 0.0f32;
    let mut eq_lat = None;
    let mut peak = 0.0f32;
    for step in 0..=50 {
        let abs_lat = 40.0 + step as f32;
        let lat = if south { -abs_lat } else { abs_lat };
        let v = model.sample(lon, lat);
        peak = peak.max(v);
        if eq_lat.is_none() && v >= thr {
            eq_lat = Some(interp_crossing_lat(step, abs_lat, prev_v, v, thr, south));
        }
        prev_v = v;
    }
    eq_lat.map(|lat| (lat, peak))
}

fn draw_disc_curtains(
    pix: &mut PixelFb,
    model: &AuroraForecast,
    geom: DiscGeom,
    lut: &RampLut,
    threshold: u8,
) {
    let samples = sample_curtain_ring(model, geom, threshold);
    let contour_rgb = lut.get(f32::from(threshold).max(12.0)).rgb;
    for i in 0..samples.len() {
        let (Some(a), Some(b)) = (samples[i], samples[(i + 1) % samples.len()]) else {
            continue;
        };
        let top_a = (a.pt.0, a.pt.1 - a.lift);
        let top_b = (b.pt.0, b.pt.1 - b.lift);
        let col = lut.get((a.peak + b.peak) * 0.5).rgb;
        stage25d::fill_scan_quad(pix, [a.pt, b.pt, top_b, top_a], col, 48);
        pix.line_aa(top_a, top_b, col, 0.50, 1.1, 0.46, true);
        pix.line_aa(a.pt, b.pt, contour_rgb, 0.72, 1.4, 0.88, true);
    }
}

fn draw_disc_bezel(pix: &mut PixelFb, geom: DiscGeom, style: &DiscStyle, frame: AuroraFrame) {
    pix.ring_aa(geom.cx, geom.cy, geom.r, style.sec, 0.85, 3.0, 0.72, true);
    pix.ring_aa(
        geom.cx,
        geom.cy,
        geom.r - 1.5,
        style.edge,
        0.50,
        0.0,
        0.65,
        false,
    );
    for k in 0..24 {
        let ang = k as f32 * TAU_F32 / 24.0;
        let (s, c) = ang.sin_cos();
        let len = if k % 6 == 0 { 6.0 } else { 3.0 };
        let col = if frame == AuroraFrame::SunFixed && k == 18 {
            style.warn
        } else {
            style.edge
        };
        let r0 = geom.r + 1.0;
        let r1 = r0 + len;
        let p0 = (geom.cx + c * r0, geom.cy + s * r0);
        let p1 = (geom.cx + c * r1, geom.cy + s * r1);
        pix.line_aa(p0, p1, col, 0.55, 0.0, 0.65, false);
    }
}

fn draw_meridian_sweep(pix: &mut PixelFb, geom: DiscGeom, mer_deg: i16, style: &DiscStyle) {
    let lon = f64::from(mer_deg);
    let pole = (geom.cx, geom.cy);
    let rim_lat = if geom.south { -LAT_CLIP } else { LAT_CLIP };
    let Some(rim) = disc_xy(geom, rim_lat, lon) else {
        return;
    };
    pix.line_aa(pole, rim, style.reticle, 0.75, 1.8, 0.86, true);
    for abs_lat in [50.0_f64, 60.0, 70.0, 80.0] {
        let lat = if geom.south { -abs_lat } else { abs_lat };
        if let Some((tx, ty)) = disc_xy(geom, lat, lon) {
            pix.dot_glow(tx, ty, style.reticle, 1.1, 2.2, 0.75, true);
        }
    }
}

fn draw_observer_marker(pix: &mut PixelFb, geom: DiscGeom, lat: f64, lon: f64, style: &DiscStyle) {
    if let Some((ox, oy)) = disc_xy(geom, lat, lon) {
        pix.ring_aa(ox, oy, 5.2, style.warn, 0.65, 1.8, 0.85, true);
        pix.dot_glow(ox, oy, style.warn, 1.5, 4.0, 0.92, true);
        pix.pixel_blip(ox, oy, style.warn, style.text, 1);
        return;
    }
    if (lat < 0.0) == geom.south {
        let rim_lat = if geom.south { -LAT_CLIP } else { LAT_CLIP };
        if let Some((rx, ry)) = disc_xy(geom, rim_lat, lon) {
            pix.dot_glow(rx, ry, style.warn, 1.6, 3.2, 0.82, true);
            pix.pixel_blip(rx, ry, style.warn, style.text, 1);
        }
    }
}

// ---------------------------------------------------------------------------
// Detail Mode Right Chamber: 2.5D Meridian Latitude-vs-Intensity Ribbon
// ---------------------------------------------------------------------------

fn render_meridian_profile(
    pix: &mut PixelFb,
    x_span: (usize, usize),
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    style: &DiscStyle,
    lut: &RampLut,
    obs: Option<(f64, f64)>,
) {
    let (x_left, x_right) = x_span;
    if x_right <= x_left + 16 || pix.h < 24 {
        return;
    }
    let x0 = x_left as f32 + 4.0;
    let x1 = x_right as f32 - 4.0;
    let y_top = (pix.h as f32 * 0.12).clamp(6.0, 22.0);
    let y_bot = (pix.h as f32 * 0.88).max(y_top + 10.0);
    draw_profile_grid(pix, (x0, x1), (y_top, y_bot), ctrl.threshold, style);
    let south = ctrl.view.is_south();
    let pts = sample_meridian_points(model, south, ctrl.meridian_deg, (x0, x1), (y_top, y_bot));
    draw_profile_ribbon(pix, &pts, y_bot, lut, style.text);
    draw_profile_beacons(pix, &pts, (x0, x1), (y_top, y_bot), south, obs, style, lut);
}

fn draw_clipped_hline(
    pix: &mut PixelFb,
    x0: usize,
    x1: usize,
    y: usize,
    rgb: [u8; 3],
    alpha: f32,
    dash: usize,
) {
    if y >= pix.h || x0 >= pix.w {
        return;
    }
    let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    if a == 0 {
        return;
    }
    let hi = x1.min(pix.w.saturating_sub(1));
    let step = dash.max(1);
    for x in (x0..=hi).step_by(step) {
        pix.blend_over_u8(x, y, rgb, a);
    }
}

fn draw_clipped_vline(
    pix: &mut PixelFb,
    x: usize,
    y0: usize,
    y1: usize,
    rgb: [u8; 3],
    alpha: f32,
    dash: usize,
) {
    if x >= pix.w || y0 >= pix.h {
        return;
    }
    let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    if a == 0 {
        return;
    }
    let hi = y1.min(pix.h.saturating_sub(1));
    let step = dash.max(1);
    for y in (y0..=hi).step_by(step) {
        pix.blend_over_u8(x, y, rgb, a);
    }
}

fn draw_profile_grid(
    pix: &mut PixelFb,
    xs: (f32, f32),
    ys: (f32, f32),
    threshold: u8,
    style: &DiscStyle,
) {
    let (x0, x1) = xs;
    let (y_top, y_bot) = ys;
    let ix0 = x0.ceil().max(0.0) as usize;
    let ix1 = x1.floor().max(0.0) as usize;
    let iy0 = y_top.ceil().max(0.0) as usize;
    let iy1 = y_bot.floor().max(0.0) as usize;
    for lat in [50.0_f32, 60.0, 70.0, 80.0] {
        let fx = (lat - 40.0) / 50.0;
        let gx = (x0 + (x1 - x0) * fx).round() as usize;
        draw_clipped_vline(pix, gx, iy0, iy1, style.grid, 0.24, 4);
    }
    for frac in [0.25_f32, 0.5, 0.75] {
        let gy = (y_bot - (y_bot - y_top) * frac).round() as usize;
        draw_clipped_hline(pix, ix0, ix1, gy, style.grid, 0.20, 5);
    }
    pix.line_aa((x0, y_bot), (x1, y_bot), style.edge, 0.60, 0.0, 0.65, false);
    let ty = y_bot - (f32::from(threshold) / 100.0) * (y_bot - y_top);
    pix.line_aa((x0, ty), (x1, ty), style.warn, 0.55, 0.8, 0.55, true);
}

fn sample_meridian_points(
    model: &AuroraForecast,
    south: bool,
    mer_deg: i16,
    xs: (f32, f32),
    ys: (f32, f32),
) -> [(f32, f32, f32); 51] {
    let (x0, x1) = xs;
    let (y_top, y_bot) = ys;
    let lon = f32::from(mer_deg);
    std::array::from_fn(|step| {
        let frac = step as f32 / 50.0;
        let abs_lat = 40.0 + step as f32;
        let lat = if south { -abs_lat } else { abs_lat };
        let val = model.sample(lon, lat).clamp(0.0, 100.0);
        let px = x0 + (x1 - x0) * frac;
        let py = y_bot - (val / 100.0) * (y_bot - y_top);
        (px, py, val)
    })
}

fn draw_profile_ribbon(
    pix: &mut PixelFb,
    pts: &[(f32, f32, f32); 51],
    y_bot: f32,
    lut: &RampLut,
    core: [u8; 3],
) {
    let (dx, dy) = (3.5_f32, -2.5_f32);
    for w in pts.windows(2) {
        let (a, b) = ((w[0].0, w[0].1), (w[1].0, w[1].1));
        let v_mid = (w[0].2 + w[1].2) * 0.5;
        let col = lut.get(v_mid.max(8.0)).rgb;
        let dim = stage25d::scale_rgb(col, 0.52);
        let a_bk = (a.0 + dx, a.1 + dy);
        let b_bk = (b.0 + dx, b.1 + dy);
        let quad = [a_bk, b_bk, (b_bk.0, y_bot), (a_bk.0, y_bot)];
        stage25d::fill_scan_quad(pix, quad, dim, 34);
        pix.line_aa(a_bk, b_bk, dim, 0.45, 0.0, 0.34, false);
        pix.area_fill_grad(a, b, y_bot, col, 0.36);
        pix.line_aa(a, b, col, 0.95, 2.4, 0.94, true);
        pix.line_aa(a, b, core, 0.40, 0.0, 0.62, true);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_profile_beacons(
    pix: &mut PixelFb,
    pts: &[(f32, f32, f32); 51],
    xs: (f32, f32),
    ys: (f32, f32),
    south: bool,
    obs: Option<(f64, f64)>,
    style: &DiscStyle,
    lut: &RampLut,
) {
    if let Some(&(px, py, pv)) = pts.iter().max_by(|a, b| a.2.total_cmp(&b.2))
        && pv >= 5.0
    {
        let col = lut.get(pv).rgb;
        pix.ring_aa(px, py, 4.2, col, 0.65, 1.8, 0.85, true);
        pix.dot_glow(px, py, col, 1.5, 4.0, 0.92, true);
        pix.pixel_blip(px, py, col, style.text, 1);
    }
    if let Some((obs_lat, _)) = obs
        && (obs_lat < 0.0) == south
        && obs_lat.abs() >= LAT_CLIP
    {
        let fx = ((obs_lat.abs() - LAT_CLIP) / LAT_SPAN) as f32;
        let ox = xs.0 + (xs.1 - xs.0) * fx;
        pix.line_aa((ox, ys.0), (ox, ys.1), style.warn, 0.50, 0.0, 0.55, false);
    }
}

// ---------------------------------------------------------------------------
// Half-Block (braille::paint_half_blocks) & Strict 7-Bit ASCII Fallback
// ---------------------------------------------------------------------------

struct FallbackDisc {
    geom: DiscGeom,
    sin_y: f64,
    cos_y: f64,
    observer: Option<(f32, f32)>,
    meridian: Option<MeridianVec>,
}

#[derive(Clone, Copy)]
struct MeridianVec {
    vx: f64,
    vy: f64,
    len: f64,
}

enum FallbackLayout {
    Dual {
        half: usize,
        north: FallbackDisc,
        south: FallbackDisc,
    },
    Detail {
        split: usize,
        disc: FallbackDisc,
    },
}

struct FallbackCtx<'a> {
    sw: usize,
    sh: usize,
    model: &'a AuroraForecast,
    ctrl: AuroraCtrl,
    style: DiscStyle,
    lut: Rc<RampLut>,
    sun: Vec3,
    layout: FallbackLayout,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct FallbackCacheKey {
    sig: u64,
    w: u16,
    h: u16,
    ascii: bool,
    reduced: bool,
}

#[derive(Clone, Copy)]
struct CachedFallbackCell {
    x: u16,
    y: u16,
    sym: &'static str,
    fg: Color,
    bg: Option<Color>,
}

#[derive(Default)]
struct FallbackEncodedCache {
    key: Option<FallbackCacheKey>,
    cells: Vec<CachedFallbackCell>,
}

thread_local! {
    static FALLBACK_ENCODED: RefCell<FallbackEncodedCache> = RefCell::default();
}

fn render_fallback(
    buf: &mut Buffer,
    plot: Rect,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    obs: (f64, f64),
    flags: (bool, bool, bool),
) {
    let dim = flags.0;
    let sig = aurora_sig(model, ctrl, dim, obs, holo::palette_hash(theme::pal()));
    render_fallback_with_sig(buf, plot, model, ctrl, obs, flags, sig);
}

#[allow(clippy::too_many_arguments)]
fn render_fallback_with_sig(
    buf: &mut Buffer,
    plot: Rect,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    obs: (f64, f64),
    flags: (bool, bool, bool),
    sig: u64,
) {
    let (dim, ascii, reduced_color) = flags;
    let pal = theme::pal();
    let key = FallbackCacheKey {
        sig,
        w: plot.width,
        h: plot.height,
        ascii,
        reduced: reduced_color,
    };
    if replay_fallback_cache(buf, plot, key) {
        if !(ascii || reduced_color) {
            holo::register_rect(plot);
        }
        return;
    }
    let ctx = build_fallback_ctx(plot, model, ctrl, obs, pal, dim);
    let mut scratch = Buffer::empty(plot);
    braille::paint_half_blocks(
        &mut scratch,
        plot,
        |px, py| sample_fallback_px(px, py, &ctx),
        color_rgb(pal.panel),
        ascii,
        reduced_color,
    );
    let cells = capture_fallback_cells(&scratch, ascii || reduced_color);
    blit_fallback_cells(buf, plot, &cells);
    FALLBACK_ENCODED.with(|cell| {
        let mut cache = cell.borrow_mut();
        cache.key = Some(key);
        cache.cells = cells;
    });
}

fn build_fallback_ctx<'a>(
    plot: Rect,
    model: &'a AuroraForecast,
    ctrl: AuroraCtrl,
    obs: (f64, f64),
    pal: Palette,
    dim: bool,
) -> FallbackCtx<'a> {
    let sw = usize::from(plot.width);
    let sh = usize::from(plot.height) * 2;
    let obs_opt = ctrl.show_observer.then_some(obs);
    let layout = build_fallback_layout(sw, sh, model, ctrl, obs_opt);
    FallbackCtx {
        sw,
        sh,
        model,
        ctrl,
        style: build_disc_style(pal, dim),
        lut: cached_ramp_lut(pal, dim),
        sun: astro::subsolar_vec(model.valid),
        layout,
    }
}

fn build_fallback_layout(
    sw: usize,
    sh: usize,
    model: &AuroraForecast,
    ctrl: AuroraCtrl,
    obs: Option<(f64, f64)>,
) -> FallbackLayout {
    if ctrl.view == AuroraView::DualPoles {
        let half = sw / 2;
        let cy = sh as f64 * 0.5;
        let r = (half as f64 * 0.45).min(sh as f64 * 0.46).max(2.0);
        let make = |south: bool| {
            let cx = if south {
                half as f64 * 1.5
            } else {
                half as f64 * 0.5
            };
            let yaw = frame_yaw(ctrl.frame, model.valid, south);
            build_fallback_disc(disc_geom(cx, cy, r, south, yaw), false, 0, obs)
        };
        return FallbackLayout::Dual {
            half,
            north: make(false),
            south: make(true),
        };
    }
    let south = ctrl.view.is_south();
    let split = if sw >= 24 { sw * 56 / 100 } else { sw };
    let r = (split as f64 * 0.46).min(sh as f64 * 0.46).max(2.0);
    let geom = disc_geom(
        split as f64 * 0.5,
        sh as f64 * 0.5,
        r,
        south,
        frame_yaw(ctrl.frame, model.valid, south),
    );
    FallbackLayout::Detail {
        split,
        disc: build_fallback_disc(geom, true, ctrl.meridian_deg, obs),
    }
}

fn disc_geom(cx: f64, cy: f64, r: f64, south: bool, yaw_deg: f64) -> DiscGeom {
    DiscGeom {
        cx: cx as f32,
        cy: cy as f32,
        r: r as f32,
        south,
        yaw_deg,
    }
}

fn build_fallback_disc(
    geom: DiscGeom,
    show_meridian: bool,
    meridian_deg: i16,
    obs: Option<(f64, f64)>,
) -> FallbackDisc {
    let (sin_y, cos_y) = geom.yaw_deg.to_radians().sin_cos();
    let observer = obs.and_then(|(lat, lon)| observer_pin_xy(geom, lat, lon));
    let meridian = show_meridian
        .then(|| meridian_vec(geom, meridian_deg))
        .flatten();
    FallbackDisc {
        geom,
        sin_y,
        cos_y,
        observer,
        meridian,
    }
}

fn meridian_vec(geom: DiscGeom, mer_deg: i16) -> Option<MeridianVec> {
    let rim_lat = if geom.south { -LAT_CLIP } else { LAT_CLIP };
    let (rx, ry) = disc_xy(geom, rim_lat, f64::from(mer_deg))?;
    let vx = f64::from(rx - geom.cx);
    let vy = f64::from(ry - geom.cy);
    Some(MeridianVec {
        vx,
        vy,
        len: vx.hypot(vy).max(1e-6),
    })
}

fn replay_fallback_cache(buf: &mut Buffer, plot: Rect, key: FallbackCacheKey) -> bool {
    FALLBACK_ENCODED.with(|cell| {
        let cache = cell.borrow();
        if cache.key != Some(key) {
            return false;
        }
        blit_fallback_cells(buf, plot, &cache.cells);
        true
    })
}

fn capture_fallback_cells(scratch: &Buffer, plain: bool) -> Vec<CachedFallbackCell> {
    let w = usize::from(scratch.area.width);
    scratch
        .content
        .iter()
        .enumerate()
        .filter_map(|(i, cell)| {
            let sym = static_cell_symbol(cell.symbol())?;
            (sym != " ").then(|| CachedFallbackCell {
                x: (i % w) as u16,
                y: (i / w) as u16,
                sym,
                fg: cell.fg,
                bg: (!plain).then_some(cell.bg),
            })
        })
        .collect()
}

fn static_cell_symbol(sym: &str) -> Option<&'static str> {
    const SYMS: [&str; 12] = [" ", "▀", "▄", "█", ".", ":", "-", "=", "+", "*", "#", "@"];
    SYMS.iter().copied().find(|&s| s == sym)
}

fn blit_fallback_cells(buf: &mut Buffer, plot: Rect, cells: &[CachedFallbackCell]) {
    if plot.is_empty() || plot.x < buf.area.x || plot.y < buf.area.y {
        return;
    }
    let w = usize::from(buf.area.right().saturating_sub(plot.x)).min(usize::from(plot.width));
    let h = usize::from(buf.area.bottom().saturating_sub(plot.y)).min(usize::from(plot.height));
    let buf_w = usize::from(buf.area.width);
    let bx = usize::from(plot.x - buf.area.x);
    let by = usize::from(plot.y - buf.area.y);
    for cell in cells {
        let (x, y) = (usize::from(cell.x), usize::from(cell.y));
        if x >= w || y >= h {
            continue;
        }
        let dst = &mut buf.content[(by + y) * buf_w + bx + x];
        dst.set_symbol(cell.sym).set_fg(cell.fg);
        if let Some(bg) = cell.bg {
            dst.set_bg(bg);
        }
    }
}

fn sample_fallback_px(px: usize, py: usize, ctx: &FallbackCtx<'_>) -> Option<[u8; 3]> {
    match ctx.ctrl.view {
        AuroraView::DualPoles => sample_dual_fallback(px, py, ctx),
        AuroraView::NorthDetail | AuroraView::SouthDetail => sample_detail_fallback(px, py, ctx),
    }
}

fn sample_dual_fallback(px: usize, py: usize, ctx: &FallbackCtx<'_>) -> Option<[u8; 3]> {
    let FallbackLayout::Dual { half, north, south } = &ctx.layout else {
        return None;
    };
    if *half == 0 || ctx.sh == 0 {
        return None;
    }
    let disc = if px >= *half { south } else { north };
    sample_disc_fallback(px as f64 + 0.5, py as f64 + 0.5, disc, ctx)
}

fn sample_detail_fallback(px: usize, py: usize, ctx: &FallbackCtx<'_>) -> Option<[u8; 3]> {
    let FallbackLayout::Detail { split, disc } = &ctx.layout else {
        return None;
    };
    if px < *split {
        sample_disc_fallback(px as f64 + 0.5, py as f64 + 0.5, disc, ctx)
    } else if px == *split {
        Some(ctx.style.edge)
    } else {
        sample_profile_fallback(px - *split - 1, py, ctx.sw.saturating_sub(*split + 1), ctx)
    }
}

fn observer_pin_xy(geom: DiscGeom, lat: f64, lon: f64) -> Option<(f32, f32)> {
    if let Some(pt) = disc_xy(geom, lat, lon) {
        return Some(pt);
    }
    if (lat < 0.0) != geom.south {
        return None;
    }
    let rim = if geom.south { -LAT_CLIP } else { LAT_CLIP };
    disc_xy(geom, rim, lon)
}

fn fallback_observer_hit(
    fx: f64,
    fy: f64,
    pin: Option<(f32, f32)>,
    style: &DiscStyle,
) -> Option<[u8; 3]> {
    let (ox, oy) = pin?;
    let d = (fx - f64::from(ox)).hypot(fy - f64::from(oy));
    if d <= 0.75 {
        Some(style.text)
    } else if d <= 1.35 {
        Some(style.warn)
    } else {
        None
    }
}

fn fallback_meridian_hit(
    fx: f64,
    fy: f64,
    geom: DiscGeom,
    meridian: MeridianVec,
    style: &DiscStyle,
) -> Option<[u8; 3]> {
    let dx = fx - f64::from(geom.cx);
    let dy = fy - f64::from(geom.cy);
    let along = (dx * meridian.vx + dy * meridian.vy) / meridian.len;
    let perp = (dx * meridian.vy - dy * meridian.vx).abs() / meridian.len;
    ((0.0..=meridian.len).contains(&along) && perp <= 0.65).then_some(style.reticle)
}

fn is_threshold_contour(
    model: &AuroraForecast,
    south: bool,
    lat: f64,
    lon: f64,
    step_deg: f64,
    threshold: u8,
    val: f32,
) -> bool {
    let thr = f32::from(threshold);
    if val < thr {
        return false;
    }
    let lon_f = lon as f32;
    let abs_lat = lat.abs();
    let eq_abs = (abs_lat - step_deg).max(LAT_CLIP);
    let pol_abs = (abs_lat + step_deg).min(90.0);
    let eq_lat = if south { -eq_abs } else { eq_abs };
    let pol_lat = if south { -pol_abs } else { pol_abs };
    model.sample(lon_f, eq_lat as f32) < thr || model.sample(lon_f, pol_lat as f32) < thr
}

fn shade_fallback_disc_texel(
    disc: &FallbackDisc,
    geo: (f64, f64),
    py: usize,
    ctx: &FallbackCtx<'_>,
) -> [u8; 3] {
    let geom = disc.geom;
    let mask = polar_land_mask(geom.south);
    let texel = sample_polar_texel(ctx.model, ctx.sun, geom.south, geo);
    let rgb = shade_polar_texel_sample(mask, geo, py, &ctx.style, ctx.lut.as_ref(), &texel);
    let step_deg = (LAT_SPAN / f64::from(geom.r)).clamp(1.0, 6.0);
    if is_threshold_contour(
        ctx.model,
        geom.south,
        texel.lat,
        texel.lon,
        step_deg,
        ctx.ctrl.threshold,
        texel.val,
    ) {
        stage25d::lerp_rgb(rgb, ctx.style.text, 0.80)
    } else {
        rgb
    }
}

fn sample_disc_fallback(
    fx: f64,
    fy: f64,
    disc: &FallbackDisc,
    ctx: &FallbackCtx<'_>,
) -> Option<[u8; 3]> {
    if let Some(col) = fallback_observer_hit(fx, fy, disc.observer, &ctx.style) {
        return Some(col);
    }
    let geom = disc.geom;
    let nx = (fx - f64::from(geom.cx)) / f64::from(geom.r);
    let ny = (fy - f64::from(geom.cy)) / f64::from(geom.r);
    let dist = nx.hypot(ny);
    if dist > 1.04 {
        return None;
    }
    if dist > 0.96 {
        return Some(ctx.style.sec);
    }
    if let Some(meridian) = disc.meridian
        && let Some(col) = fallback_meridian_hit(fx, fy, geom, meridian, &ctx.style)
    {
        return Some(col);
    }
    let geo = rotate_to_geo(nx, ny, geom.south, disc.sin_y, disc.cos_y);
    Some(shade_fallback_disc_texel(disc, geo, fy as usize, ctx))
}

fn sample_profile_fallback(
    rx: usize,
    py: usize,
    rw: usize,
    ctx: &FallbackCtx<'_>,
) -> Option<[u8; 3]> {
    if rw < 2 || ctx.sh < 2 {
        return None;
    }
    let frac = rx as f32 / (rw - 1) as f32;
    let abs_lat = 40.0 + frac * 50.0;
    let lat = if ctx.ctrl.view.is_south() {
        -abs_lat
    } else {
        abs_lat
    };
    let val = ctx.model.sample(f32::from(ctx.ctrl.meridian_deg), lat);
    let row_val = (1.0 - py as f32 / (ctx.sh - 1) as f32) * 100.0;
    if (row_val - f32::from(ctx.ctrl.threshold)).abs() < 3.5 {
        return Some(ctx.style.warn);
    }
    (row_val <= val && val >= 5.0).then(|| ctx.lut.get(val).rgb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        holo::kitty::{GpuCaps, GpuMode},
        model::{KpPeriod, SolarWindMinute},
        palette::ThemeId,
    };
    use std::collections::BTreeMap;

    fn test_state<'a>(
        snaps: &'a BTreeMap<String, Snapshot>,
        tick: u64,
        clock: u64,
        ascii: bool,
        demo: bool,
    ) -> SceneState<'a> {
        SceneState {
            tick,
            clock,
            seed: 7,
            rotation: 0,
            mesh: crate::mesh::Mesh::Torus,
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
            accent: MINT,
            ascii,
            reduced_color: false,
            reactive: false,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            tracking: None,
            audio: None,
            signals: None,
            probe: None,
            observer: ("ANC", 61.22, -149.90),
            demo,
            snapshots: snaps,
        }
    }

    #[test]
    fn projection_round_trips_for_both_poles_and_frames() {
        let valid = 1_791_072_000;
        for south in [false, true] {
            for frame in [AuroraFrame::GeoFixed, AuroraFrame::SunFixed] {
                let yaw = frame_yaw(frame, valid, south);
                for abs_lat in [40.0, 52.5, 68.0, 84.3] {
                    let lat = if south { -abs_lat } else { abs_lat };
                    for lon in [-179.5, -90.0, -35.0, 0.0, 42.5, 90.0, 179.0] {
                        let (nx, ny) = project(lat, lon, south, yaw).expect("inside cap");
                        let (lat2, lon2) = unproject(nx, ny, south, yaw).expect("valid inverse");
                        assert!((lat - lat2).abs() < 1e-3, "lat mismatch {lat} vs {lat2}");
                        let dlon = astro::wrap_lon(lon - lon2).abs();
                        assert!(dlon < 1e-3, "lon mismatch {lon} vs {lon2}");
                    }
                }
            }
        }
    }

    #[test]
    fn projection_keeps_east_on_right_and_solar_noon_at_top() {
        let valid = 1_791_072_000;
        let (_, sub_lon) = astro::subsolar(valid);
        for south in [false, true] {
            let lat = if south { -65.0 } else { 65.0 };
            let geo_yaw = frame_yaw(AuroraFrame::GeoFixed, valid, south);
            let (ex, _) = project(lat, 90.0, south, geo_yaw).unwrap();
            let (wx, _) = project(lat, -90.0, south, geo_yaw).unwrap();
            assert!(ex > 0.45, "east must stay on right for south={south}: {ex}");
            assert!(wx < -0.45, "west must stay on left for south={south}: {wx}");

            let sun_yaw = frame_yaw(AuroraFrame::SunFixed, valid, south);
            let (nx, ny) = project(lat, sub_lon, south, sun_yaw).unwrap();
            assert!(nx.abs() < 1e-6, "solar noon x must be centered: {nx}");
            assert!(ny < -0.45, "solar noon must be at top (-y): {ny}");

            let clip_lat = if south { -35.0 } else { 35.0 };
            assert!(project(clip_lat, 0.0, south, 0.0).is_none());
            assert!(unproject(1.05, 0.0, south, 0.0).is_none());
        }
    }

    #[test]
    fn polar_land_mask_distinguishes_continents_and_oceans() {
        let north = polar_land_mask(false);
        let south = polar_land_mask(true);
        let check = |mask: &PolarMask, lat: f64, lon: f64, s: bool| {
            let (nx, ny) = project(lat, lon, s, 0.0).unwrap();
            mask.is_land_geo(nx, ny)
        };
        assert!(check(north, 72.0, -40.0, false), "Greenland must be land");
        assert!(check(north, 66.0, 100.0, false), "Siberia must be land");
        assert!(check(north, 65.0, -150.0, false), "Alaska must be land");
        assert!(
            !check(north, 88.0, 0.0, false),
            "Arctic Ocean must be ocean"
        );
        assert!(check(south, -82.0, 45.0, true), "Antarctica must be land");
        assert!(check(south, -89.5, 0.0, true), "South Pole must be land");
        assert!(
            !check(south, -58.0, 0.0, true),
            "Southern Ocean must be ocean"
        );
    }

    #[test]
    fn five_stop_ramp_luminance_is_monotonic_across_all_themes() {
        for theme in ThemeId::ALL {
            let pal = theme.palette();
            for dim in [false, true] {
                let lut = build_ramp_lut(pal, dim);
                for v in 0..=4 {
                    assert_eq!(lut.entries[v].alpha_u8, 0, "0..=4 must be transparent");
                }
                for v in 6..=100 {
                    let prev_l = luminance(lut.entries[v - 1].rgb);
                    let cur_l = luminance(lut.entries[v].rgb);
                    assert!(
                        cur_l + 1e-3 >= prev_l,
                        "{} dim={dim} v={v}: {cur_l} < {prev_l}",
                        theme.name()
                    );
                    assert!(
                        lut.entries[v].alpha_u8 >= lut.entries[v - 1].alpha_u8,
                        "{} dim={dim} alpha regression at v={v}",
                        theme.name()
                    );
                }
                let stops = [10, 30, 55, 78, 95];
                for pair in stops.windows(2) {
                    let l0 = luminance(lut.entries[pair[0]].rgb);
                    let l1 = luminance(lut.entries[pair[1]].rgb);
                    assert!(
                        l1 > l0 + 10.0,
                        "{} dim={dim} stops {pair:?} not rising",
                        theme.name()
                    );
                }
            }
        }
    }

    #[test]
    fn kitty_gpu_cache_is_zero_bytes_unchanged_and_invalidates_on_valid_change() {
        let mut snap = Snapshot::default();
        demo(&mut snap, 42);
        let base_model = (*snap.aurora.as_ref().unwrap()).as_ref().clone();
        let mut snaps = BTreeMap::from([("aurora".into(), snap)]);
        let area = Rect::new(0, 0, 64, 20);
        let ctrl = AuroraCtrl::default();
        let caps = GpuCaps {
            mode: GpuMode::KittyDirect,
            cell_w: 8,
            cell_h: 16,
        };
        let mut out = Vec::new();
        let mut buf = Buffer::empty(area);

        holo::begin_frame(caps, false, false, false);
        let s1 = test_state(&snaps, 1, 1_791_072_000, false, true);
        render_ctrl(&mut buf, area, &s1, ctrl);
        kitty::flush_pending(&mut out).unwrap();
        assert!(!out.is_empty(), "first GPU frame must transmit image");

        out.clear();
        holo::begin_frame(caps, false, false, false);
        let s2 = test_state(&snaps, 999, 1_791_072_500, false, true);
        render_ctrl(&mut buf, area, &s2, ctrl);
        kitty::flush_pending(&mut out).unwrap();
        assert_eq!(out.len(), 0, "unchanged frame must transmit 0 bytes");

        let shifted = AuroraForecast::new(
            base_model.observed,
            base_model.valid + 300,
            base_model.grid.clone(),
        );
        snaps.get_mut("aurora").unwrap().aurora = Some(Arc::new(shifted));
        out.clear();
        holo::begin_frame(caps, false, false, false);
        let s3 = test_state(&snaps, 1000, 1_791_072_500, false, true);
        render_ctrl(&mut buf, area, &s3, ctrl);
        kitty::flush_pending(&mut out).unwrap();
        assert!(!out.is_empty(), "VALID change must invalidate cache");

        holo::begin_frame(GpuCaps::default(), false, false, false);
        out.clear();
        kitty::flush_pending(&mut out).unwrap();
    }

    #[test]
    fn freshness_state_machine_covers_all_states_and_dimming() {
        let model = Arc::new(AuroraForecast::new(
            1_000,
            3_000,
            vec![0; AuroraForecast::CELLS],
        ));
        assert_eq!(classify_freshness(false, 2_000, None), Freshness::Awaiting);

        let unavail = Snapshot {
            error: Some("timeout".into()),
            ..Snapshot::default()
        };
        assert_eq!(
            classify_freshness(false, 2_000, Some(&unavail)),
            Freshness::Unavailable
        );

        let demo_s = Snapshot {
            source: "LOCAL DISPLAY DATA".into(),
            aurora: Some(Arc::clone(&model)),
            ..Snapshot::default()
        };
        assert_eq!(
            classify_freshness(true, 9_999, Some(&demo_s)),
            Freshness::Demo
        );
        assert!(!Freshness::Demo.is_dimmed());

        let live = Snapshot {
            source: "NOAA SWPC / OVATION".into(),
            aurora: Some(Arc::clone(&model)),
            ..Snapshot::default()
        };
        assert_eq!(
            classify_freshness(false, 2_500, Some(&live)),
            Freshness::Live
        );
        assert!(!Freshness::Live.is_dimmed());

        let retry = Snapshot {
            error: Some("503".into()),
            ..live.clone()
        };
        assert_eq!(
            classify_freshness(false, 2_500, Some(&retry)),
            Freshness::Retry
        );
        assert!(!Freshness::Retry.is_dimmed());

        assert_eq!(
            classify_freshness(false, 3_200, Some(&retry)),
            Freshness::Cached
        );
        assert!(Freshness::Cached.is_dimmed());

        let stale_t = 3_000 + STALE_GRACE_SECS;
        assert_eq!(
            classify_freshness(false, stale_t, Some(&live)),
            Freshness::Stale
        );
        assert!(Freshness::Stale.is_dimmed());
    }

    #[test]
    fn observer_sky_horizon_and_space_drivers_are_accurate() {
        let mut grid = vec![0u8; AuroraForecast::CELLS];
        let set = |g: &mut [u8], lon: usize, lat: i32, val: u8| {
            g[(lat + 90) as usize * AuroraForecast::WIDTH + lon] = val;
        };
        set(&mut grid, 10, 60, 15);
        set(&mut grid, 10, 63, 48);
        set(&mut grid, 10, 69, 86);
        let model = AuroraForecast::new(1_791_072_000, 1_791_075_600, grid);
        let sky = compute_observer_sky(&model, 60.0, 10.0);
        assert_eq!(sky.you, 15);
        assert_eq!(sky.sky_el10, 48);
        assert_eq!(sky.horiz, 86);
        assert_eq!(compass_16(sky.horiz_bearing.unwrap()), "N");

        let solar = Snapshot {
            solar_wind: Some(Arc::new(SolarWind {
                start: 1_791_072_000,
                minutes: vec![
                    SolarWindMinute {
                        bz_nt: Some(-9.0),
                        pressure_npa: Some(2.0),
                    },
                    SolarWindMinute {
                        bz_nt: None,
                        pressure_npa: Some(3.0),
                    },
                    SolarWindMinute {
                        bz_nt: Some(-4.5),
                        pressure_npa: Some(5.0),
                    },
                    SolarWindMinute {
                        bz_nt: Some(-6.2),
                        pressure_npa: Some(6.8),
                    },
                ],
            })),
            solar_kp: Some(Arc::new(vec![
                KpPeriod {
                    start: 1_791_072_000,
                    index: 5.3,
                    phase: KpPhase::Estimated,
                },
                KpPeriod {
                    start: 1_791_082_800,
                    index: 6.0,
                    phase: KpPhase::Predicted,
                },
            ])),
            ..Snapshot::default()
        };
        let drv = extract_space_drivers(Some(&solar), model.valid);
        assert_eq!(drv.bz_nt, Some(-6.2));
        assert_eq!(drv.south_streak_min, 2);
        assert_eq!(drv.pdyn_npa, Some(6.8));
        assert_eq!(drv.kp, Some((5.3, KpPhase::Estimated)));
    }

    #[test]
    fn demo_preset_and_controls_meet_spec() {
        let mut snap = Snapshot::default();
        demo(&mut snap, 3);
        let model = snap.aurora.as_deref().unwrap();
        assert!(
            (86..=96).contains(&model.peaks[0]),
            "N peak {}",
            model.peaks[0]
        );
        assert!(
            (86..=96).contains(&model.peaks[1]),
            "S peak {}",
            model.peaks[1]
        );
        assert!(
            (46..=55).contains(&model.edge_min[0]),
            "N edge {}",
            model.edge_min[0]
        );
        assert!(
            (46..=55).contains(&model.edge_min[1]),
            "S edge {}",
            model.edge_min[1]
        );
        assert!(summary_line(model).contains("MAX "));

        let mut ctrl = AuroraCtrl::default();
        ctrl.step_meridian(-5);
        assert_eq!(ctrl.meridian_deg, 355);
        ctrl.cycle_threshold();
        assert_eq!(ctrl.threshold, 25);
        ctrl.cycle_threshold();
        assert_eq!(ctrl.threshold, 50);
        ctrl.cycle_threshold();
        assert_eq!(ctrl.threshold, 10);
        ctrl.toggle_pole();
        assert_eq!(ctrl.view, AuroraView::NorthDetail);
        ctrl.toggle_pole();
        assert_eq!(ctrl.view, AuroraView::SouthDetail);
        ctrl.focus_observer(64.8, -147.7);
        assert_eq!(ctrl.view, AuroraView::NorthDetail);
        assert_eq!(ctrl.meridian_deg, 212);
        assert_eq!(
            SolarPage::Observatory.next().aurora_view(),
            Some(AuroraView::DualPoles)
        );
    }

    #[test]
    fn ascii_and_tiny_rects_are_strictly_ascii_and_show_caveat() {
        let mut snap = Snapshot::default();
        demo(&mut snap, 11);
        let snaps = BTreeMap::from([("aurora".into(), snap)]);
        let mut state = test_state(&snaps, 5, 1_791_072_000, true, true);
        state.observer = ("Tromsø", 69.65, 18.96);
        let views = [
            AuroraView::DualPoles,
            AuroraView::NorthDetail,
            AuroraView::SouthDetail,
        ];
        for view in views {
            let ctrl = AuroraCtrl {
                view,
                ..AuroraCtrl::default()
            };
            for (w, h) in [(0, 0), (1, 1), (10, 4), (30, 10), (50, 16), (90, 26)] {
                let area = Rect::new(0, 0, w, h);
                let mut buf = Buffer::empty(area);
                render_ctrl(&mut buf, area, &state, ctrl);
                for cell in &buf.content {
                    assert!(
                        cell.symbol().is_ascii(),
                        "non-ASCII {:?} at {w}x{h}",
                        cell.symbol()
                    );
                }
                if w >= 30 && h >= 4 {
                    let bottom: String = (0..w).map(|x| buf[(x, h - 1)].symbol()).collect();
                    assert!(
                        bottom.contains("NOT LOCAL VIS"),
                        "missing caveat at {w}x{h}: {bottom:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn scan_horizon_detects_high_latitude_cell_across_meridians() {
        let mut grid = vec![0u8; AuroraForecast::CELLS];
        grid[(82usize + 90) * AuroraForecast::WIDTH + 53] = 74;
        let model = AuroraForecast::new(1_791_072_000, 1_791_075_600, grid);
        let sky = compute_observer_sky(&model, 77.0, 0.0);
        assert_eq!(sky.horiz, 74, "77N/0E must detect 82N/53E within 10.6 deg");
        assert!(sky.horiz_bearing.is_some());
    }

    #[test]
    fn detail_deck_preserves_full_numeric_reading_for_long_observer_name() {
        let mut grid = vec![0u8; AuroraForecast::CELLS];
        grid[(60usize + 90) * AuroraForecast::WIDTH + 30] = 86;
        let model = AuroraForecast::new(1_791_072_000, 1_791_075_600, grid);
        let snap = Snapshot {
            aurora: Some(Arc::new(model)),
            ..Snapshot::default()
        };
        let snaps = BTreeMap::from([("aurora".into(), snap)]);
        let mut state = test_state(&snaps, 1, 1_791_072_000, false, true);
        state.observer = ("Saint Petersburg", 60.0, 30.0);
        let area = Rect::new(0, 0, 80, 22);
        let mut buf = Buffer::empty(area);
        let ctrl = AuroraCtrl {
            view: AuroraView::NorthDetail,
            ..AuroraCtrl::default()
        };
        render_ctrl(&mut buf, area, &state, ctrl);
        let all: String = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            all.contains("VAL 86"),
            "Saint Petersburg at 80 cols must not clip VAL 86:\n{all}"
        );
        let tight = format_you_line(34, "Saint Petersburg", (60.0, -149.9), 86);
        assert!(tight.len() <= 34 && tight.contains("VAL 86"), "{tight:?}");
        let wide = format_you_line(34, "聖彼得堡市", (60.0, -149.9), 86);
        assert!(Span::raw(wide.as_str()).width() <= 34 && wide.ends_with("VAL 86"));
    }

    #[test]
    fn legend_prioritizes_untruncated_caveat_across_narrow_and_wide_widths() {
        let ctrl = AuroraCtrl::default();
        let cases = [
            (12, "!VIS"),
            (24, "NO VIS"),
            (40, "NOT LOCAL VIS"),
            (80, "NOT LOCAL VIS"),
        ];
        for (w, expected) in cases {
            let r = Rect::new(0, 0, w, 1);
            let mut buf = Buffer::empty(r);
            render_legend(&mut buf, r, ctrl, (false, false, false));
            let line: String = (0..w).map(|x| buf[(x, 0)].symbol()).collect();
            assert!(
                line.contains(expected),
                "width {w} expected {expected:?}, got {line:?}"
            );
            assert!(
                !line.contains("NOT LOCAL V") || line.contains("NOT LOCAL VIS"),
                "width {w} truncated caveat: {line:?}"
            );
        }
    }

    #[test]
    fn profile_grid_does_not_bleed_into_left_polar_globe() {
        let mut snap = Snapshot::default();
        demo(&mut snap, 5);
        let model = snap.aurora.as_deref().unwrap();
        let pal = theme::pal();
        let style = build_disc_style(pal, false);
        let lut = build_ramp_lut(pal, false);
        let ctrl = AuroraCtrl {
            view: AuroraView::NorthDetail,
            ..AuroraCtrl::default()
        };
        let mut pix = PixelFb::default();
        pix.resize_clear(320, 180);
        let split = pix.w * 56 / 100;
        let span = (split + 6, pix.w - 8);
        render_meridian_profile(&mut pix, span, model, ctrl, &style, &lut, None);
        for y in 0..pix.h {
            for x in 0..split {
                let off = (y * pix.w + x) * 4;
                assert_eq!(
                    &pix.rgba[off..off + 4],
                    &[0u8; 4][..],
                    "profile bled into left globe at ({x}, {y})"
                );
            }
        }
        let right_touched = (0..pix.h).any(|y| {
            (span.0..span.1).any(|x| {
                let off = (y * pix.w + x) * 4;
                pix.rgba[off..off + 4] != [0, 0, 0, 0]
            })
        });
        assert!(right_touched, "profile chamber must draw grid and ribbon");
    }

    fn buffer_snapshot(buf: &Buffer) -> Vec<(String, Color, Color)> {
        buf.content
            .iter()
            .map(|c| (c.symbol().to_owned(), c.fg, c.bg))
            .collect()
    }

    fn fallback_snapshot(
        model: &AuroraForecast,
        ctrl: AuroraCtrl,
        obs: (f64, f64),
        ascii: bool,
    ) -> Vec<(String, Color, Color)> {
        let area = Rect::new(0, 0, 60, 18);
        let mut buf = Buffer::empty(area);
        render_fallback(&mut buf, area, model, ctrl, obs, (false, ascii, false));
        buffer_snapshot(&buf)
    }

    fn reset_fallback_encoded_cache() {
        FALLBACK_ENCODED.with(|cell| {
            let mut cache = cell.borrow_mut();
            cache.key = None;
            cache.cells.clear();
        });
    }

    fn stored_fallback_key() -> Option<FallbackCacheKey> {
        FALLBACK_ENCODED.with(|cell| cell.borrow().key)
    }

    fn poison_first_cached_cell() -> (u16, u16) {
        FALLBACK_ENCODED.with(|cell| {
            let mut cache = cell.borrow_mut();
            let first = cache
                .cells
                .first_mut()
                .expect("fallback cache must have cells");
            first.sym = "@";
            (first.x, first.y)
        })
    }

    fn assert_cache_miss(plot: Rect, key: FallbackCacheKey) {
        let mut probe = Buffer::empty(plot);
        assert!(!replay_fallback_cache(&mut probe, plot, key));
    }

    #[test]
    fn fallback_encoded_cache_hit_replays_identically_registers_and_invalidates() {
        let mut snap = Snapshot::default();
        demo(&mut snap, 13);
        let model = snap.aurora.as_deref().unwrap();
        let ctrl = AuroraCtrl::default();
        let obs = (61.22, -149.90);
        let area = Rect::new(0, 0, 60, 18);
        let sig = aurora_sig(model, ctrl, false, obs, holo::palette_hash(theme::pal()));
        let base_key = FallbackCacheKey {
            sig,
            w: area.width,
            h: area.height,
            ascii: false,
            reduced: false,
        };

        reset_fallback_encoded_cache();
        holo::begin_frame(GpuCaps::default(), false, false, false);
        let mut first = Buffer::empty(area);
        render_fallback(&mut first, area, model, ctrl, obs, (false, false, false));
        assert!(stored_fallback_key() == Some(base_key));
        let expected = buffer_snapshot(&first);
        assert!(expected.iter().any(|(sym, _, _)| sym != " "));

        let mut replay = Buffer::empty(area);
        assert!(replay_fallback_cache(&mut replay, area, base_key));
        assert_eq!(buffer_snapshot(&replay), expected);

        let (px, py) = poison_first_cached_cell();
        holo::begin_frame(GpuCaps::default(), false, false, false);
        let mut hit = Buffer::empty(area);
        render_fallback(&mut hit, area, model, ctrl, obs, (false, false, false));
        assert_eq!(hit[(px, py)].symbol(), "@", "render must use cached cells");
        let registrations =
            holo::skip_rects(|rects| rects.iter().filter(|&&rect| rect == area).count());
        assert_eq!(registrations, 1, "cache hit must register the plot");

        let mut dim_key = base_key;
        dim_key.sig = aurora_sig(model, ctrl, true, obs, holo::palette_hash(theme::pal()));
        assert!(dim_key != base_key);
        assert_cache_miss(area, dim_key);

        let reduced_key = FallbackCacheKey {
            reduced: true,
            ..base_key
        };
        assert!(reduced_key != base_key);
        assert_cache_miss(area, reduced_key);

        let resized = Rect::new(0, 0, area.width + 1, area.height);
        let resized_key = FallbackCacheKey {
            w: resized.width,
            ..base_key
        };
        assert!(resized_key != base_key);
        assert_cache_miss(resized, resized_key);
    }

    #[test]
    fn fallback_visibly_responds_to_observer_meridian_and_threshold() {
        let mut snap = Snapshot::default();
        demo(&mut snap, 9);
        let model = snap.aurora.as_deref().unwrap();
        let obs = (61.22, -149.90);
        for ascii in [false, true] {
            let base_dual = AuroraCtrl::default();
            let no_obs = AuroraCtrl {
                show_observer: false,
                ..base_dual
            };
            assert_ne!(
                fallback_snapshot(model, base_dual, obs, ascii),
                fallback_snapshot(model, no_obs, obs, ascii),
                "toggling show_observer must alter fallback (ascii={ascii})"
            );

            let thr_50 = AuroraCtrl {
                threshold: 50,
                ..base_dual
            };
            assert_ne!(
                fallback_snapshot(model, base_dual, obs, ascii),
                fallback_snapshot(model, thr_50, obs, ascii),
                "cycling threshold must alter disc fallback (ascii={ascii})"
            );

            let det_0 = AuroraCtrl {
                view: AuroraView::NorthDetail,
                meridian_deg: 0,
                ..base_dual
            };
            let det_90 = AuroraCtrl {
                meridian_deg: 90,
                ..det_0
            };
            assert_ne!(
                fallback_snapshot(model, det_0, obs, ascii),
                fallback_snapshot(model, det_90, obs, ascii),
                "stepping meridian_deg must alter detail fallback (ascii={ascii})"
            );
        }
    }
}
