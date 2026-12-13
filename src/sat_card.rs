//! Tactical orbital satellite recon HUD for the Orbital Objects side panel.
//!
//! Displays a top-right mini holographic/CRT satellite blueprint printout that plays
//! one of 6 randomized, non-repeating static/glitch signal-lock effects whenever a new
//! satellite is acquired, followed by a structured tactical telemetry dossier below.

use crate::{
    holo::{self, braille, color_rgb, fb::PixelFb, kitty, palette_hash, sig_hash},
    model::Point,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::{cell::RefCell, sync::OnceLock};

const TRANSITION_FRAMES: u64 = 26;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SatClass {
    SpaceStation,
    Telescope,
    Constellation,
    Navigation,
    WeatherGeo,
    ReconDish,
    IonProbe,
}

impl SatClass {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::SpaceStation => "ORBITAL LAB",
            Self::Telescope => "TELESCOPE",
            Self::Constellation => "LEO COMMS",
            Self::Navigation => "GNSS NAV",
            Self::WeatherGeo => "EARTH OBS",
            Self::ReconDish => "SAR RECON",
            Self::IonProbe => "ION RELAY",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoadEffect {
    RfSnow,
    SyncTear,
    RadarWipe,
    HexDecrypt,
    InterlaceBuild,
    BlockDecompress,
}

impl LoadEffect {
    pub const ALL: [Self; 6] = [
        Self::RfSnow,
        Self::SyncTear,
        Self::RadarWipe,
        Self::HexDecrypt,
        Self::InterlaceBuild,
        Self::BlockDecompress,
    ];

    pub const fn status(self) -> &'static str {
        match self {
            Self::RfSnow => "RF STATIC",
            Self::SyncTear => "SYNC ROLL",
            Self::RadarWipe => "SCAN WIPE",
            Self::HexDecrypt => "DECRYPT",
            Self::InterlaceBuild => "INTERLACE",
            Self::BlockDecompress => "DECOMP",
        }
    }
}

pub struct SatDossier {
    pub class: SatClass,
    pub country: &'static str,
    pub launch: &'static str,
    pub regime: &'static str,
}

#[derive(Default)]
struct ReconTransition {
    last_norad: u64,
    last_label: String,
    start_tick: u64,
    last_tick: u64,
    effect_idx: usize,
    initialized: bool,
}

thread_local! {
    static TRANSITION: RefCell<ReconTransition> = RefCell::new(ReconTransition::default());
}

fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn session_entropy(demo: bool) -> u64 {
    if demo {
        return 0;
    }
    static SALT: OnceLock<u64> = OnceLock::new();
    *SALT.get_or_init(|| {
        let ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9e37_79b9, |d| d.as_nanos() as u64);
        mix(ns ^ (u64::from(std::process::id()) << 32))
    })
}

fn pick_non_repeating_effect(prev: usize, seed: u64) -> usize {
    let n = LoadEffect::ALL.len();
    let step = 1 + (mix(seed) as usize % (n - 1));
    (prev + step) % n
}

fn update_transition(p: &Point, state: &SceneState) -> (LoadEffect, f32) {
    let norad = p.orbit.as_ref().map_or(0, |o| o.norad);
    let entropy = session_entropy(state.demo);
    TRANSITION.with(|cell| {
        let mut st = cell.borrow_mut();
        let jumped_back = state.tick < st.last_tick;
        let changed = !st.initialized || st.last_norad != norad || st.last_label != p.label;
        if changed {
            let h = state.seed ^ entropy ^ norad.wrapping_mul(0x9e37_79b9) ^ state.tick;
            st.effect_idx = if st.initialized {
                pick_non_repeating_effect(st.effect_idx, h)
            } else {
                (mix(h) as usize) % LoadEffect::ALL.len()
            };
            st.last_norad = norad;
            st.last_label.clear();
            st.last_label.push_str(&p.label);
            st.start_tick = state.tick;
            st.initialized = true;
        } else if jumped_back {
            st.start_tick = state.tick;
        }
        st.last_tick = state.tick;
        let elapsed = state.tick.saturating_sub(st.start_tick);
        let progress = (elapsed as f32 / TRANSITION_FRAMES as f32).clamp(0.0, 1.0);
        (LoadEffect::ALL[st.effect_idx], progress)
    })
}

pub fn lookup_dossier(p: &Point) -> SatDossier {
    let up = p.label.to_ascii_uppercase();
    let norad = p.orbit.as_ref().map_or(0, |o| o.norad);
    let inc = p
        .orbit
        .as_ref()
        .map_or(51.6, |o| o.normal[2].clamp(-1.0, 1.0).acos().to_degrees());
    let regime = orbit_regime(p.value, inc);
    if let Some((class, country, launch)) = curated_catalog(&up, norad) {
        return SatDossier {
            class,
            country,
            launch,
            regime,
        };
    }
    procedural_dossier(&up, norad, p.value, regime)
}

fn orbit_regime(alt_km: f64, inc_deg: f64) -> &'static str {
    if alt_km > 33_000.0 {
        "GEO"
    } else if alt_km > 8_000.0 {
        "MEO"
    } else if (95.0..=102.0).contains(&inc_deg) {
        "SSO"
    } else {
        "LEO"
    }
}

fn curated_catalog(up: &str, norad: u64) -> Option<(SatClass, &'static str, &'static str)> {
    const TABLE: &[(&[&str], u64, SatClass, &str, &str)] = &[
        (
            &["ISS", "ZARYA"],
            25544,
            SatClass::SpaceStation,
            "INTL / NASA-ESA",
            "1998-11-20",
        ),
        (
            &["TIANGONG", "CSS"],
            48274,
            SatClass::SpaceStation,
            "CHN / CMSA",
            "2021-04-29",
        ),
        (
            &["HST", "HUBBLE"],
            20580,
            SatClass::Telescope,
            "USA / NASA-ESA",
            "1990-04-24",
        ),
        (
            &["JWST", "WEBB"],
            50463,
            SatClass::Telescope,
            "INTL / NASA-CSA",
            "2021-12-25",
        ),
        (
            &["STARLINK"],
            0,
            SatClass::Constellation,
            "USA / SPACEX",
            "2023-08-17",
        ),
        (
            &["ONEWEB"],
            0,
            SatClass::Constellation,
            "UK / EUTELSAT",
            "2023-03-09",
        ),
        (
            &["GPS", "NAVSTAR"],
            0,
            SatClass::Navigation,
            "USA / USSF",
            "2021-06-17",
        ),
        (
            &["GALILEO"],
            0,
            SatClass::Navigation,
            "EU / ESA-EUSPA",
            "2021-12-05",
        ),
        (
            &["NOAA"],
            0,
            SatClass::WeatherGeo,
            "USA / NOAA",
            "2022-11-10",
        ),
        (
            &["GOES"],
            0,
            SatClass::WeatherGeo,
            "USA / NOAA-NASA",
            "2022-03-01",
        ),
        (
            &["SENTINEL"],
            0,
            SatClass::ReconDish,
            "EU / ESA-COPERN",
            "2018-04-25",
        ),
        (
            &["LANDSAT"],
            0,
            SatClass::WeatherGeo,
            "USA / NASA-USGS",
            "2021-09-27",
        ),
    ];
    for &(keys, id, class, country, launch) in TABLE {
        if (id != 0 && norad == id) || keys.iter().any(|k| up.contains(k)) {
            return Some((class, country, launch));
        }
    }
    None
}

fn procedural_dossier(up: &str, norad: u64, alt: f64, regime: &'static str) -> SatDossier {
    let class = if up.starts_with("KESTREL") {
        SatClass::ReconDish
    } else if up.starts_with("POLARIS") {
        SatClass::Navigation
    } else if up.starts_with("RELAY") {
        SatClass::Constellation
    } else if up.starts_with("MERIDIAN") {
        SatClass::WeatherGeo
    } else if up.starts_with("VECTOR") {
        SatClass::Telescope
    } else if up.starts_with("ION") {
        SatClass::IonProbe
    } else if alt < 460.0 {
        SatClass::SpaceStation
    } else {
        SatClass::IonProbe
    };
    const AGENCIES: &[&str] = &[
        "USA / NRO-USSF",
        "EU / ESA",
        "JPN / JAXA",
        "INTL / ORBNET",
        "USA / NASA",
        "CAN / CSA",
    ];
    const DATES: &[&str] = &[
        "2021-04-14",
        "2022-09-22",
        "2023-02-08",
        "2023-11-19",
        "2024-05-30",
        "2025-01-12",
    ];
    let h = mix(norad ^ (up.len() as u64).wrapping_mul(0x517c_c1b7));
    SatDossier {
        class,
        country: AGENCIES[(h as usize) % AGENCIES.len()],
        launch: DATES[((h >> 16) as usize) % DATES.len()],
        regime,
    }
}

pub fn render(buf: &mut Buffer, r: Rect, p: &Point, state: &SceneState) {
    if r.width < 8 || r.height < 4 {
        return;
    }
    let dossier = lookup_dossier(p);
    let (effect, progress) = update_transition(p, state);
    let show_screen = r.height >= 14 && r.width >= 18;
    let body_y = if show_screen {
        let screen_h = (r.height / 3).clamp(8, 12);
        let screen = Rect::new(r.x, r.y, r.width, screen_h);
        draw_recon_screen(buf, screen, p, &dossier, effect, progress, state);
        screen_h + 1
    } else {
        0
    };
    let info = Rect::new(r.x, r.y + body_y, r.width, r.height.saturating_sub(body_y));
    draw_dossier_table(buf, info, p, &dossier, progress, state.ascii);
}

/// Abridged tactical SAT RECON inset for compact main dashboard Orbital Objects tiles.
pub fn render_abridged(buf: &mut Buffer, r: Rect, p: &Point, state: &SceneState) {
    if r.width < 12 || r.height < 6 {
        return;
    }
    let dossier = lookup_dossier(p);
    let (effect, progress) = update_transition(p, state);
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " RECON", bold(TEAL));
    if r.width >= 14 {
        let (st, col) = if progress >= 0.99 {
            ("LOCK ", MINT)
        } else {
            ("SYNC ", AMBER)
        };
        right(buf, head, st, bold(col));
    }
    let meta_rows: u16 = if r.height >= 9 { 3 } else { 2 };
    let vp_h = r.height.saturating_sub(1 + meta_rows);
    if vp_h >= 3 {
        let vp = Rect::new(r.x, r.y + 1, r.width, vp_h);
        draw_viewport(buf, vp, p, dossier.class, effect, progress, state);
    }
    let my = r.y + 1 + vp_h;
    if my < r.bottom() {
        let tag = format!("{} {}", dossier.class.tag(), dossier.regime);
        put_fit(
            buf,
            Rect::new(r.x, my, r.width, 1),
            &tag,
            bold(AMBER),
            state.ascii,
        );
    }
    if my + 1 < r.bottom() {
        put_fit(
            buf,
            Rect::new(r.x, my + 1, r.width, 1),
            dossier.country,
            fg(TEXT),
            state.ascii,
        );
    }
    if my + 2 < r.bottom() {
        let ln = format!("LNCH {}", dossier.launch);
        put_fit(
            buf,
            Rect::new(r.x, my + 2, r.width, 1),
            &ln,
            fg(MUTED),
            state.ascii,
        );
    }
}

fn draw_recon_screen(
    buf: &mut Buffer,
    r: Rect,
    p: &Point,
    dossier: &SatDossier,
    effect: LoadEffect,
    progress: f32,
    state: &SceneState,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " SAT RECON", bold(TEAL));
    let (status, scol) = if progress >= 0.99 {
        ("LOCKED ", MINT)
    } else {
        (effect.status(), AMBER)
    };
    if r.width >= 20 {
        right(buf, head, status, bold(scol));
    }
    let foot_h = u16::from(r.height >= 8);
    let viewport = Rect::new(r.x, r.y + 1, r.width, r.height.saturating_sub(1 + foot_h));
    if !viewport.is_empty() {
        draw_viewport(buf, viewport, p, dossier.class, effect, progress, state);
    }
    if foot_h > 0 {
        let foot = row(r, r.height - 1);
        let sep = if state.ascii { "-" } else { "─" };
        let pct = (progress * 100.0).round() as u8;
        let tag = if progress < 0.99 {
            format!("SIG {:>3}% {} {}", pct, sep, dossier.class.tag())
        } else {
            format!("{} {} {}", dossier.class.tag(), sep, dossier.regime)
        };
        write(buf, foot, &tag, fg(MUTED));
    }
}

fn draw_viewport(
    buf: &mut Buffer,
    area: Rect,
    p: &Point,
    class: SatClass,
    effect: LoadEffect,
    progress: f32,
    state: &SceneState,
) {
    let norad = p.orbit.as_ref().map_or(0, |o| o.norad);
    if state.ascii || state.reduced_color {
        draw_viewport_braille(buf, area, class, effect, progress, norad, state);
        return;
    }
    let pal = theme::pal();
    let sig = sig_hash(&[
        709,
        norad,
        class as u64,
        effect as u64,
        state.tick,
        palette_hash(pal) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |fb| {
        render_blueprint_gpu(fb, class, effect, progress, norad, state.tick);
    });
    if gpu_drawn {
        holo::register_rect(area);
        return;
    }
    draw_viewport_braille(buf, area, class, effect, progress, norad, state);
}

pub fn render_blueprint_gpu(
    fb: &mut PixelFb,
    class: SatClass,
    effect: LoadEffect,
    progress: f32,
    norad: u64,
    tick: u64,
) {
    let pal = theme::pal();
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let prim = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    draw_blueprint_grid(fb, grid, edge);
    crate::sat_mesh::render_sat_3d_gpu(fb, class, norad, tick);
    // Subtle live tactical telemetry scanline sweeping across locked blueprint.
    if progress >= 0.99 {
        let sy = ((tick as usize * 3) % fb.h.max(1)).min(fb.h.saturating_sub(1));
        fb.hline_1px(sy, prim, 0.24, 2);
    } else {
        apply_load_effect_gpu(fb, effect, progress, norad ^ tick, prim, warn, white);
    }
    fb.draw_hud_ticks(edge);
}

fn draw_blueprint_grid(fb: &mut PixelFb, grid: [u8; 3], edge: [u8; 3]) {
    for k in 1..4 {
        fb.hline_1px((fb.h * k) / 4, grid, 0.18, 3);
        fb.vline_1px((fb.w * k) / 4, grid, 0.18, 3);
    }
    let (w, h) = (fb.w.saturating_sub(1) as f32, fb.h.saturating_sub(1) as f32);
    fb.line_aa((1.0, 1.0), (w - 1.0, 1.0), edge, 0.5, 0.0, 0.45, false);
    fb.line_aa(
        (1.0, h - 1.0),
        (w - 1.0, h - 1.0),
        edge,
        0.5,
        0.0,
        0.45,
        false,
    );
}

fn apply_load_effect_gpu(
    fb: &mut PixelFb,
    effect: LoadEffect,
    progress: f32,
    seed: u64,
    prim: [u8; 3],
    warn: [u8; 3],
    white: [u8; 3],
) {
    match effect {
        LoadEffect::RfSnow => effect_rf_snow(fb, progress, seed, prim, white),
        LoadEffect::SyncTear => effect_sync_tear(fb, progress, seed, prim, white),
        LoadEffect::RadarWipe => effect_radar_wipe(fb, progress, seed, prim, warn),
        LoadEffect::HexDecrypt => effect_hex_decrypt(fb, progress, seed, prim, warn),
        LoadEffect::InterlaceBuild => effect_interlace(fb, progress, prim, white),
        LoadEffect::BlockDecompress => effect_block_decomp(fb, progress, warn),
    }
}

fn effect_rf_snow(fb: &mut PixelFb, progress: f32, seed: u64, prim: [u8; 3], white: [u8; 3]) {
    let snow = (1.0 - progress).powf(1.25);
    let step = 2usize;
    for y in (0..fb.h).step_by(step) {
        for x in (0..fb.w).step_by(step) {
            let h = mix(seed ^ ((y as u64) << 16) ^ (x as u64));
            let r = (h & 0xff) as f32 / 255.0;
            if r < snow * 0.92 {
                let col = if (h & 512) != 0 { white } else { prim };
                fb.blend_block(
                    x,
                    y,
                    step,
                    col,
                    (0.25 + 0.65 * (r / snow.max(0.01)).min(1.0)) * snow,
                );
            }
        }
    }
}

fn effect_sync_tear(fb: &mut PixelFb, progress: f32, seed: u64, prim: [u8; 3], white: [u8; 3]) {
    let amp = ((1.0 - progress) * fb.w as f32 * 0.35) as isize;
    let stride = fb.w * 4;
    let mut row_tmp = vec![0u8; stride];
    for y in 0..fb.h {
        let band = y / 5;
        let h = mix(seed ^ (band as u64).wrapping_mul(0x517c_c1b7));
        let shift = (((h % 21) as isize - 10) * amp) / 10;
        let base = y * stride;
        row_tmp.copy_from_slice(&fb.rgba[base..base + stride]);
        for x in 0..fb.w {
            let sx = (x as isize + shift).rem_euclid(fb.w as isize) as usize;
            fb.rgba[base + x * 4..base + x * 4 + 4].copy_from_slice(&row_tmp[sx * 4..sx * 4 + 4]);
        }
    }
    let bar_y = ((progress * 2.5).fract() * fb.h as f32) as usize;
    fb.hline_1px(
        bar_y.min(fb.h.saturating_sub(1)),
        white,
        0.85 * (1.0 - progress),
        1,
    );
    fb.hline_1px(
        bar_y.saturating_add(2).min(fb.h.saturating_sub(1)),
        prim,
        0.6 * (1.0 - progress),
        1,
    );
}

fn effect_radar_wipe(fb: &mut PixelFb, progress: f32, seed: u64, prim: [u8; 3], warn: [u8; 3]) {
    let cut = (progress * fb.h as f32) as usize;
    for y in (cut..fb.h).step_by(2) {
        for x in (0..fb.w).step_by(2) {
            let h = mix(seed ^ ((y as u64) << 12) ^ x as u64);
            let lum = ((h & 63) as u8).saturating_add(14);
            fb.set_block(x, y, 2, [lum / 2, lum, lum]);
        }
    }
    if cut < fb.h {
        fb.hline_1px(cut, warn, 0.95, 1);
        if cut > 1 {
            fb.hline_1px(cut - 1, prim, 0.72, 1);
        }
    }
}

fn effect_hex_decrypt(fb: &mut PixelFb, progress: f32, seed: u64, prim: [u8; 3], warn: [u8; 3]) {
    let cols = (fb.w / 6).max(1);
    for c in 0..cols {
        let h = mix(seed ^ (c as u64).wrapping_mul(0x9e37_79b9));
        let col_done = (h & 255) as f32 / 255.0;
        if progress > col_done {
            continue;
        }
        let x0 = c * 6;
        let head = ((progress * 3.0 + col_done) % 1.0 * fb.h as f32) as usize;
        for dy in (0..fb.h).step_by(4) {
            let col = if dy.abs_diff(head) < 6 { warn } else { prim };
            let alpha = if dy.abs_diff(head) < 6 {
                0.85
            } else {
                0.38 * (1.0 - progress)
            };
            fb.blend_block(x0, dy, 4, col, alpha);
        }
    }
}

fn effect_interlace(fb: &mut PixelFb, progress: f32, prim: [u8; 3], white: [u8; 3]) {
    let stride = fb.w * 4;
    let dim = (progress * 255.0) as u16;
    for y in 0..fb.h {
        let keep = if progress < 0.5 {
            y.is_multiple_of(4)
        } else {
            y.is_multiple_of(2)
        };
        if !keep {
            let row_off = y * stride;
            for px in fb.rgba[row_off..row_off + stride].as_chunks_mut::<4>().0 {
                px[0] = ((u16::from(px[0]) * dim) >> 8) as u8;
                px[1] = ((u16::from(px[1]) * dim) >> 8) as u8;
                px[2] = ((u16::from(px[2]) * dim) >> 8) as u8;
            }
        }
    }
    let rad = (fb.w.min(fb.h) as f32 * (0.15 + progress * 0.55)).max(4.0);
    fb.ring_aa(
        fb.w as f32 * 0.5,
        fb.h as f32 * 0.5,
        rad,
        if progress < 0.5 { white } else { prim },
        0.8,
        2.0,
        (1.0 - progress) * 0.75,
        true,
    );
}

fn effect_block_decomp(fb: &mut PixelFb, progress: f32, warn: [u8; 3]) {
    let block = if progress < 0.25 {
        16usize
    } else if progress < 0.55 {
        8
    } else if progress < 0.82 {
        4
    } else {
        2
    };
    for y in (0..fb.h).step_by(block) {
        let sy = (y + block / 2).min(fb.h.saturating_sub(1));
        for x in (0..fb.w).step_by(block) {
            let sx = (x + block / 2).min(fb.w.saturating_sub(1));
            let i = (sy * fb.w + sx) * 4;
            let col = [fb.rgba[i], fb.rgba[i + 1], fb.rgba[i + 2]];
            fb.set_block(x, y, block, col);
        }
    }
    if progress < 0.85 {
        fb.hline_1px(
            (fb.h / 2).min(fb.h.saturating_sub(1)),
            warn,
            0.35 * (1.0 - progress),
            4,
        );
    }
}

fn draw_viewport_braille(
    buf: &mut Buffer,
    area: Rect,
    class: SatClass,
    effect: LoadEffect,
    progress: f32,
    norad: u64,
    state: &SceneState,
) {
    if progress < 0.92 {
        draw_static_text(
            buf,
            area,
            effect,
            progress,
            norad ^ state.tick,
            state.ascii,
            state.reduced_color,
        );
        if progress < 0.45 {
            return;
        }
    }
    braille::with_braille(area, buf, state.ascii, state.reduced_color, |grid| {
        crate::sat_mesh::render_sat_3d_braille(grid, class, norad, state.tick);
    });
}

fn draw_static_text(
    buf: &mut Buffer,
    area: Rect,
    effect: LoadEffect,
    progress: f32,
    seed: u64,
    ascii: bool,
    reduced: bool,
) {
    let glyphs: &[char] = if ascii {
        &['.', ':', '-', '=', '+', '*', '#', '%']
    } else {
        match effect {
            LoadEffect::HexDecrypt => &['0', '1', 'A', 'F', '7', '9', ':', '+'],
            LoadEffect::InterlaceBuild | LoadEffect::SyncTear => &['─', '═', '·', '░', '▒', '▓'],
            _ => &['░', '▒', '▓', '·', ':', '+', '*'],
        }
    };
    let fg_col = if reduced { Color::White } else { TEAL };
    let cut = (progress * f32::from(area.height)) as u16;
    for dy in 0..area.height {
        if effect == LoadEffect::RadarWipe && dy < cut {
            continue;
        }
        for dx in 0..area.width {
            let h = mix(seed ^ (u64::from(dy) << 12) ^ u64::from(dx));
            if ((h & 255) as f32 / 255.0) > (1.0 - progress * 0.85) {
                continue;
            }
            let ch = glyphs[(h as usize) % glyphs.len()];
            buf[(area.x + dx, area.y + dy)].set_char(ch).set_fg(fg_col);
        }
    }
}

fn build_dossier_pairs(
    p: &Point,
    dossier: &SatDossier,
    progress: f32,
    ascii: bool,
) -> Vec<(&'static str, String)> {
    let deg = if ascii { "" } else { "°" };
    let mut pairs: Vec<(&'static str, String)> = vec![
        ("Class", dossier.class.tag().into()),
        ("Country", dossier.country.into()),
        ("Launch", dossier.launch.into()),
        ("Regime", format!("{}  {:.0} km", dossier.regime, p.value)),
    ];
    if let Some(o) = &p.orbit {
        pairs.push(("NORAD", format!("#{}", o.norad)));
        let inc = o.normal[2].clamp(-1.0, 1.0).acos().to_degrees();
        let unit_d = if ascii { "d" } else { "°" };
        pairs.push(("Inclin", format!("{inc:.1}{unit_d}  {:.0}m", o.period_min)));
    }
    pairs.push(("Coords", format!("{:+.1}{deg} {:+.1}{deg}", p.lat, p.lon)));
    pairs.push((
        "Link",
        if progress >= 0.99 {
            "LOCKED // NOMINAL".into()
        } else {
            "ACQUIRING TELEM...".into()
        },
    ));
    pairs
}

fn put_fit(buf: &mut Buffer, r: Rect, text: &str, style: ratatui::style::Style, ascii: bool) {
    if ascii {
        write(buf, r, text, style);
    } else {
        theme::ellipsize(buf, r, text, style);
    }
}

fn draw_dossier_table(
    buf: &mut Buffer,
    r: Rect,
    p: &Point,
    dossier: &SatDossier,
    progress: f32,
    ascii: bool,
) {
    if r.height < 2 {
        return;
    }
    write(buf, row(r, 0), "TARGET DOSSIER", fg(MUTED));
    put_fit(buf, row(r, 1), &p.label, bold(AMBER), ascii);
    if r.height > 2 {
        let rule = if ascii { "-" } else { "─" }.repeat(usize::from(r.width));
        write(buf, row(r, 2), &rule, fg(GRID));
    }
    let pairs = build_dossier_pairs(p, dossier, progress, ascii);
    let start_y = 3u16;
    let stride = if r.height.saturating_sub(start_y) as usize >= pairs.len() * 2 {
        2
    } else {
        1
    };
    let link_col = if progress >= 0.99 { MINT } else { CORAL };
    for (idx, (k, v)) in pairs.iter().enumerate() {
        let y = start_y + (idx * stride) as u16;
        if y >= r.height {
            break;
        }
        let line = row(r, y);
        let col = if *k == "Link" { link_col } else { TEXT };
        put_fit(buf, line, &format!("{k:<8} {v}"), fg(col), ascii);
        write(buf, line, k, fg(MUTED));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn test_state(tick: u64, ascii: bool, reduced: bool) -> SceneState<'static> {
        static EMPTY: OnceLock<BTreeMap<String, crate::model::Snapshot>> = OnceLock::new();
        SceneState {
            tick,
            clock: 1_791_072_000,
            seed: 42,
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
            accent: Color::Cyan,
            ascii,
            reduced_color: reduced,
            reactive: false,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            tracking: None,
            audio: None,
            signals: None,
            probe: None,
            observer: ("San Francisco", 37.77, -122.42),
            demo: true,
            snapshots: EMPTY.get_or_init(BTreeMap::new),
        }
    }

    #[test]
    fn curated_and_procedural_dossiers_populate_country_and_launch() {
        let mut iss = crate::orbit::demo(0, 1, 10);
        iss.label = "ISS (ZARYA)".into();
        let d = lookup_dossier(&iss);
        assert_eq!(d.class, SatClass::SpaceStation);
        assert_eq!(d.launch, "1998-11-20");
        assert!(d.country.contains("NASA"));
        let proc = lookup_dossier(&crate::orbit::demo(1, 7, 10));
        assert_eq!(proc.class, SatClass::Navigation);
        assert!(!proc.launch.is_empty());
        assert!(!proc.country.is_empty());
    }

    #[test]
    fn alternating_load_effects_never_repeat_back_to_back() {
        let mut prev = 0usize;
        for i in 0..24u64 {
            let next = pick_non_repeating_effect(prev, 999 ^ i.wrapping_mul(0x517c_c1b7));
            assert_ne!(next, prev, "effect repeated at step {i}");
            prev = next;
        }
    }

    #[test]
    fn all_effects_and_classes_render_safely_in_gpu_and_ascii() {
        let mut fb = PixelFb::default();
        fb.resize_fill_bg(240, 160, [0, 0, 0]);
        for (i, eff) in LoadEffect::ALL.into_iter().enumerate() {
            render_blueprint_gpu(
                &mut fb,
                SatClass::SpaceStation,
                eff,
                0.35,
                25544 + i as u64,
                15,
            );
            render_blueprint_gpu(&mut fb, SatClass::ReconDish, eff, 1.0, 90001 + i as u64, 50);
        }
        for (w, h) in [(1, 1), (18, 12), (29, 28), (34, 42)] {
            let rect = Rect::new(0, 0, w, h);
            let p = crate::orbit::demo(2, 42, 30);
            let mut buf = Buffer::empty(rect);
            render(&mut buf, rect, &p, &test_state(30, false, false));
            let mut ascii_buf = Buffer::empty(rect);
            render(&mut ascii_buf, rect, &p, &test_state(31, true, true));
            assert!(ascii_buf.content.iter().all(|c| c.symbol().is_ascii()));
        }
    }
}
