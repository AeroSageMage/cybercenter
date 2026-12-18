//! Tactical orbital satellite recon HUD for the Orbital Objects side panel.
//!
//! Displays a top-right mini holographic/CRT satellite blueprint printout that plays
//! one of 6 randomized, non-repeating static/glitch signal-lock effects whenever a new
//! satellite is acquired, followed by a structured tactical telemetry dossier below.

use crate::{
    holo::{
        self, braille, color_rgb,
        fb::PixelFb,
        kitty, palette_hash,
        pip::{self, PipId, mix64},
        sig_hash,
    },
    model::Point,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};

pub use crate::holo::pip::LoadEffect;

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

pub struct SatDossier {
    pub class: SatClass,
    pub country: &'static str,
    pub launch: &'static str,
    pub regime: &'static str,
}

fn mix(x: u64) -> u64 {
    mix64(x)
}

#[cfg(test)]
fn pick_non_repeating_effect(prev: usize, seed: u64) -> usize {
    let n = LoadEffect::ALL.len();
    let step = 1 + (mix64(seed) as usize % (n - 1));
    (prev + step) % n
}

fn update_transition(p: &Point, state: &SceneState) -> (LoadEffect, f32) {
    let norad = p.orbit.as_ref().map_or(0, |o| o.norad);
    let label_hash = p.label.bytes().fold(0xcbf2_9ce4_8422_2325u64, |acc, b| {
        (acc ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    let key = norad.wrapping_mul(0x9e37_79b9) ^ label_hash;
    pip::acquire(PipId::SatRecon, key, state.tick, state.seed, state.demo)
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
    pip::draw_blueprint_grid(fb, grid, edge);
    crate::sat_mesh::render_sat_3d_gpu(fb, class, norad, tick);
    // Subtle live tactical telemetry scanline sweeping across locked blueprint.
    if progress >= 0.99 {
        let sy = ((tick as usize * 3) % fb.h.max(1)).min(fb.h.saturating_sub(1));
        fb.hline_1px(sy, prim, 0.24, 2);
    } else {
        pip::apply_load_effect_gpu(fb, effect, progress, norad ^ tick, prim, warn, white);
    }
    fb.draw_hud_ticks(edge);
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
        pip::draw_static_text(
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
    use ratatui::style::Color;
    use std::{collections::BTreeMap, sync::OnceLock};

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
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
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
