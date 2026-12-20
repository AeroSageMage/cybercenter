//! Tactical HUD chrome (tab bar, storm roster pill strip, NEXRAD dBZ legend)
//! and razor-sharp 2x4 Braille / strict-ASCII fallback renderers for both
//! 6-projection `2D RADAR` and `3D GLOBE`.
use super::{
    RadarCtrl, RadarView,
    doppler::{ProjectionGrid, build_proj},
    global_sweep::{GlobeCam, build_globe},
    storm::{
        Focus, active_count, cardinal, category_pill, category_short, forecast_points,
        heading_and_speed, sanitize_text, sep, short_name, storm_accent_color, wind_color,
        wrap_lon,
    },
    tab_rects,
    vortex::{
        VortexParams, fuse_dbz, sample_global_radar_dbz, sample_local_radar_dbz, sample_vortex_dbz,
    },
};
use crate::{
    global_threats::borders,
    holo::braille::BrailleGrid,
    map_proj::{AirProj, AirProjection},
    maps::{Globe, coasts_lod},
    model::{Cyclone, RadarReport},
    orbit::{direction, dot},
    scenes::SceneState,
    theme::{
        self, AMBER, BAR, BASE, CORAL, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write,
    },
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use std::cell::RefCell;

/// Draws row 0: `[2D RADAR] [3D GLOBE]` tabs + live summary counts.
pub(crate) fn draw_tab_bar(
    buf: &mut Buffer,
    area: Rect,
    report: Option<&RadarReport>,
    ctrl: RadarCtrl,
    state: &SceneState,
) {
    let bar = row(area, 0);
    if bar.is_empty() {
        return;
    }
    if !state.reduced_color {
        theme::fill(buf, bar, BAR);
    }
    let rects = tab_rects(area, ctrl.view);
    let mut tabs_right = bar.x;
    for (idx, view) in RadarView::ALL.iter().enumerate() {
        let tab = rects[idx].0;
        if tab.is_empty() {
            continue;
        }
        let active = *view == ctrl.view;
        let st = tab_style(active, state.reduced_color);
        buf.set_style(tab, st);
        write(buf, theme::inset(tab, 1, 0), view.label(), st);
        tabs_right = tab.right();
    }
    draw_tab_summary(buf, bar, tabs_right, report, state);
}

fn tab_style(active: bool, reduced: bool) -> Style {
    if reduced {
        if active {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED)
        } else {
            Style::default().fg(Color::Gray)
        }
    } else if active {
        Style::default()
            .fg(BASE)
            .bg(MINT)
            .add_modifier(Modifier::BOLD)
    } else {
        fg(MUTED).bg(BAR)
    }
}

fn draw_tab_summary(
    buf: &mut Buffer,
    bar: Rect,
    tabs_right: u16,
    report: Option<&RadarReport>,
    state: &SceneState,
) {
    let tracked = report.map_or(0, |r| r.cyclones.len());
    let active = active_count(report);
    let s = sep(state.ascii);
    let mode_tag = if tracked == 0 {
        "STANDBY DOPPLER"
    } else {
        "LIVE DOPPLER"
    };
    let text = format!(" ACTIVE: {active} {s} TRACKED: {tracked} {s} {mode_tag} ");
    let avail = bar.right().saturating_sub(tabs_right + 1);
    if usize::from(avail) >= text.len() {
        let st = if state.reduced_color {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else {
            bold(if active > 0 { CORAL } else { TEAL }).bg(BAR)
        };
        right(buf, bar, &text, st);
    } else {
        let short = format!(" {active}/{tracked} ");
        if usize::from(avail) >= short.len() {
            let st = if state.reduced_color {
                Style::default().fg(Color::White)
            } else {
                bold(AMBER).bg(BAR)
            };
            right(buf, bar, &short, st);
        }
    }
}

/// Draws active cyclone focus banner + storm roster pill strip.
pub(crate) fn draw_storm_strip(
    buf: &mut Buffer,
    strip: Rect,
    report: Option<&RadarReport>,
    focus: &Focus,
    ctrl: RadarCtrl,
    state: &SceneState,
) {
    if strip.is_empty() {
        return;
    }
    let active = focus.cyclone(report);
    let left_text = format_strip_title(active, ctrl.view.label(), state.ascii);
    let left_st = if state.reduced_color {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        bold(active.map_or(TEAL, |_| MINT))
    };
    let left_max = if strip.width >= 82 && focus.total > 0 {
        (strip.width / 2).max(34)
    } else if focus.total > 0 && strip.width >= 48 {
        strip.width.saturating_sub(14)
    } else {
        strip.width
    };
    write(
        buf,
        Rect::new(strip.x, strip.y, left_max, 1),
        &left_text,
        left_st,
    );
    if let Some(rep) = report
        && focus.total > 0
        && strip.width >= 48
    {
        draw_roster_pills(buf, strip, left_max, &rep.cyclones, focus, state);
    }
}

pub(super) fn strip_hit_rects(
    strip: Rect,
    report: Option<&RadarReport>,
    focus: &Focus,
    ascii: bool,
) -> (Option<Rect>, Vec<(Rect, u16)>) {
    if strip.is_empty() || focus.total == 0 || strip.width < 48 {
        return (None, Vec::new());
    }
    let counter_w = 7u16;
    let pill_w = 6u16;
    let tour_x = strip.right().saturating_sub(counter_w + pill_w);
    let tour_rect = Some(Rect::new(tour_x, strip.y, pill_w, 1));
    let mut pills = Vec::new();
    let Some(rep) = report else {
        return (tour_rect, pills);
    };
    if strip.width < 82 {
        return (tour_rect, pills);
    }
    let left_used = (strip.width / 2).max(34);
    let mut x = strip.x + left_used + 1;
    let right_lim = tour_x.saturating_sub(1);
    let ptr = if ascii { ">" } else { "▸" };
    for (i, c) in rep.cyclones.iter().enumerate() {
        let tag = roster_pill_tag(c, i == focus.idx, ptr, ascii);
        let w = tag.chars().count() as u16 + 2;
        if x + w > right_lim {
            break;
        }
        pills.push((Rect::new(x, strip.y, w, 1), i as u16));
        x = x.saturating_add(w + 1);
    }
    (tour_rect, pills)
}

fn roster_pill_tag(c: &Cyclone, active: bool, ptr: &str, ascii: bool) -> String {
    sanitize_text(
        &format!(
            "{}{} {}",
            if active { ptr } else { "" },
            short_name(&c.name),
            category_pill(c)
        ),
        ascii,
    )
}

fn format_strip_title(active: Option<&Cyclone>, view_label: &str, ascii: bool) -> String {
    let s = sep(ascii);
    let Some(c) = active else {
        return format!(" {view_label} {s} STANDBY DOPPLER SWEEP");
    };
    let pres = c
        .pressure_mb
        .map_or_else(String::new, |p| format!(" {s} {p:.0}MB"));
    sanitize_text(
        &format!(
            " {view_label} {s} {} {s} {} {s} {:.0}KT{pres}",
            c.name.to_uppercase(),
            category_short(c),
            c.wind_kt
        ),
        ascii,
    )
}

fn draw_roster_pills(
    buf: &mut Buffer,
    strip: Rect,
    left_used: u16,
    cyclones: &[Cyclone],
    focus: &Focus,
    state: &SceneState,
) {
    let counter = format!(" {:02}/{:02} ", focus.idx + 1, focus.total);
    let counter_w = counter.len() as u16;
    let pill_w = 6u16;
    let tour_x = strip.right().saturating_sub(counter_w + pill_w);
    let tour_rect = Rect::new(tour_x, strip.y, pill_w, 1);
    let tour_label = if focus.locked { "[LOCK]" } else { "[TOUR]" };
    let tour_st = tour_pill_style(focus.locked, state.reduced_color);
    buf.set_style(tour_rect, tour_st);
    write(buf, tour_rect, tour_label, tour_st);
    let cnt_st = if state.reduced_color {
        Style::default().fg(Color::White)
    } else {
        fg(MUTED)
    };
    right(buf, strip, &counter, cnt_st);
    if strip.width < 82 {
        return;
    }
    let mut x = strip.x + left_used + 1;
    let right_lim = tour_x.saturating_sub(1);
    let ptr = if state.ascii { ">" } else { "▸" };
    for (i, c) in cyclones.iter().enumerate() {
        let active = i == focus.idx;
        let tag = roster_pill_tag(c, active, ptr, state.ascii);
        let w = tag.chars().count() as u16 + 2;
        if x + w > right_lim {
            break;
        }
        let st = pill_style(c, active, state.reduced_color);
        let pill = Rect::new(x, strip.y, w, 1);
        buf.set_style(pill, st);
        write(buf, theme::inset(pill, 1, 0), &tag, st);
        x = x.saturating_add(w + 1);
    }
}

fn tour_pill_style(locked: bool, reduced: bool) -> Style {
    if reduced {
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
    }
}

fn pill_style(c: &Cyclone, active: bool, reduced: bool) -> Style {
    if reduced {
        if active {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED)
        } else {
            Style::default().fg(Color::Gray)
        }
    } else if active {
        Style::default()
            .fg(BASE)
            .bg(storm_accent_color(c, theme::pal(), false))
            .add_modifier(Modifier::BOLD)
    } else {
        fg(MUTED)
    }
}

/// Draws the bottom NEXRAD dBZ reflectivity legend + projection/mode hint.
pub(crate) fn draw_footer_bar(
    buf: &mut Buffer,
    foot: Rect,
    report: Option<&RadarReport>,
    focus: &Focus,
    ctrl: RadarCtrl,
    has_pip: bool,
    state: &SceneState,
) {
    if foot.is_empty() {
        return;
    }
    if !has_pip {
        draw_compact_ticker(buf, foot, focus.cyclone(report), state);
        return;
    }
    let mut x = foot.x + 1;
    let label_st = if state.reduced_color {
        Style::default().fg(Color::Gray)
    } else {
        fg(MUTED)
    };
    write(buf, Rect::new(x, foot.y, 4, 1), "dBZ ", label_st);
    x += 4;
    let swatch = if state.ascii { "#" } else { "■" };
    const DBZ_BANDS: [(&str, Color); 6] = [
        ("15", Color::Rgb(24, 174, 198)),
        ("25", Color::Rgb(36, 214, 128)),
        ("35", Color::Rgb(146, 238, 72)),
        ("45", Color::Rgb(254, 198, 54)),
        ("55", Color::Rgb(242, 62, 68)),
        ("65", Color::Rgb(238, 72, 226)),
    ];
    for (num, rgb_col) in DBZ_BANDS {
        if x + 4 >= foot.right() {
            break;
        }
        let sw_col = if state.reduced_color {
            Color::White
        } else {
            rgb_col
        };
        write(buf, Rect::new(x, foot.y, 2, 1), num, label_st);
        write(buf, Rect::new(x + 2, foot.y, 1, 1), swatch, fg(sw_col));
        x += 4;
    }
    draw_footer_right(buf, foot, x, focus, ctrl, state);
}

fn draw_footer_right(
    buf: &mut Buffer,
    foot: Rect,
    used_x: u16,
    focus: &Focus,
    ctrl: RadarCtrl,
    state: &SceneState,
) {
    let s = sep(state.ascii);
    let (full, short) = match ctrl.view {
        RadarView::Cyclone => {
            let proj = ctrl.projection.label().to_ascii_uppercase();
            let hemi = if focus.cam_lat >= 0.0 {
                "NH CCW"
            } else {
                "SH CW"
            };
            (
                format!(
                    "{proj} {s} {hemi} {s} {:.1}x {s} W/S/CLICK LOCK {s} T TOUR {s} V PROJ {s} A/D 3D ",
                    ctrl.zoom_factor()
                ),
                format!("{proj} {s} T TOUR {s} V PROJ {s} A/D 3D "),
            )
        }
        RadarView::Global => (
            format!("3D GLOBE {s} DRAG ORBIT {s} W/S/CLICK LOCK {s} T TOUR {s} A/D 2D "),
            format!("3D GLOBE {s} T TOUR {s} A/D 2D "),
        ),
    };
    let avail = usize::from(foot.right().saturating_sub(used_x + 1));
    let chosen = if avail >= full.chars().count() {
        full
    } else if avail >= short.chars().count() {
        short
    } else {
        return;
    };
    let st = if state.reduced_color {
        Style::default().fg(Color::Gray)
    } else {
        fg(MUTED)
    };
    right(buf, foot, &chosen, st);
}

fn draw_compact_ticker(buf: &mut Buffer, foot: Rect, active: Option<&Cyclone>, state: &SceneState) {
    let s = sep(state.ascii);
    let (text, col) = match active {
        Some(c) => {
            let (hdg, spd) = heading_and_speed(c);
            let pres = c
                .pressure_mb
                .map_or_else(String::new, |p| format!(" {s} {p:.0}MB"));
            (
                sanitize_text(
                    &format!(
                        " {} {s} {} {s} {:.0}KT{pres} {s} {} {spd:.0}KT",
                        short_name(&c.name),
                        category_short(c),
                        c.wind_kt,
                        cardinal(hdg)
                    ),
                    state.ascii,
                ),
                if state.reduced_color {
                    Color::White
                } else {
                    AMBER
                },
            )
        }
        None => (
            format!(" STANDBY DOPPLER {s} NO CYCLONES"),
            if state.reduced_color {
                Color::White
            } else {
                TEAL
            },
        ),
    };
    write(buf, foot, &text, bold(col));
}

/// Braille / ASCII renderer for `2D RADAR` across all 6 `AirProjection` modes.
pub(crate) fn render_2d_braille(
    grid: &mut BrailleGrid,
    report: Option<&RadarReport>,
    focus: &Focus,
    ctrl: RadarCtrl,
    tick: u64,
) -> Option<(f64, f64)> {
    let proj = build_proj(grid.width(), grid.height(), focus, ctrl);
    proj.draw_frame_braille(grid);
    draw_proj_coasts_braille(grid, &proj);
    let cyclones = report.map_or(&[][..], |r| r.cyclones.as_slice());
    draw_2d_precip_braille(grid, &proj, report, cyclones, tick);
    draw_2d_sweep_braille(grid, &proj, tick);
    draw_2d_cyclones_braille(grid, &proj, cyclones, focus)
}

fn draw_proj_coasts_braille(grid: &mut BrailleGrid, proj: &AirProj) {
    let spherical = proj.is_spherical();
    for ring in coasts_lod(grid.width() as usize, proj.zoom) {
        if !proj.is_hemisphere_visible(ring.center, ring.sin_rad) {
            continue;
        }
        let mut prev: Option<((f64, f64), f64)> = None;
        for v in &ring.verts {
            let p = if spherical {
                proj.project_vertex(v.lat, v.lon, 0.0, v.xyz)
            } else {
                proj.project(v.lat, v.lon)
            };
            let Some(cur) = p else {
                prev = None;
                continue;
            };
            if let Some((a, plon)) = prev
                && !proj.crosses_seam(plon, v.lon)
                && !proj.seam_jump(a, cur)
                && (cur.0 - a.0).abs() + (cur.1 - a.1).abs() >= 1.2
            {
                grid.line(a, cur, TEAL, 2);
            }
            prev = Some((cur, v.lon));
        }
    }
}

struct BrailleStorm {
    cyclone_idx: usize,
    params: VortexParams,
    cos_lat: f64,
}

fn active_storms_at_lat(
    storms: &[BrailleStorm],
    cyclones: &[Cyclone],
    lat: f64,
    active: &mut Vec<(usize, f32)>,
) {
    active.clear();
    for (storm_idx, storm) in storms.iter().enumerate() {
        let dy_nm = ((lat - cyclones[storm.cyclone_idx].lat) * 60.0) as f32;
        if dy_nm.abs() < 460.0 {
            active.push((storm_idx, dy_nm));
        }
    }
}

fn braille_precip_dbz(
    report: Option<&RadarReport>,
    lat: f64,
    lon: f64,
    storms: &[BrailleStorm],
    cyclones: &[Cyclone],
    active: &[(usize, f32)],
) -> f32 {
    let mut dbz = sample_global_radar_dbz(report, lat, lon);
    for &(storm_idx, dy_nm) in active {
        let storm = &storms[storm_idx];
        let c = &cyclones[storm.cyclone_idx];
        let dx_nm = (wrap_lon(lon - c.lon) * 60.0 * storm.cos_lat) as f32;
        if dx_nm.abs() < 460.0 {
            let v = sample_vortex_dbz(&storm.params, dx_nm, dy_nm);
            let live = sample_local_radar_dbz(c, storm.params.grid_side, dx_nm, dy_nm);
            dbz = dbz.max(fuse_dbz(v, live));
        }
    }
    dbz
}

fn draw_2d_precip_braille(
    grid: &mut BrailleGrid,
    proj: &AirProj,
    report: Option<&RadarReport>,
    cyclones: &[Cyclone],
    tick: u64,
) {
    type PrecipScratch = (Vec<BrailleStorm>, Vec<(usize, f32)>);
    thread_local! {
        static SCRATCH: RefCell<PrecipScratch> = const { RefCell::new((Vec::new(), Vec::new())) };
    }
    SCRATCH.with_borrow_mut(|scratch| {
        let (storms, active) = &mut *scratch;
        storms.clear();
        storms.extend(
            cyclones
                .iter()
                .enumerate()
                .map(|(cyclone_idx, c)| BrailleStorm {
                    cyclone_idx,
                    params: VortexParams::from_cyclone(c, tick),
                    cos_lat: c.lat.to_radians().cos().abs().max(0.22),
                }),
        );
        let report = report.filter(|r| !r.global_grid.is_empty());
        let gw = grid.width() as usize;
        let gh = grid.height() as usize;
        let samples = ProjectionGrid::new(proj, (0.5, 0.5), 2, gw.div_ceil(2), gh.div_ceil(2));
        active.clear();
        active.reserve(storms.len());
        for y in (0..gh).step_by(2) {
            if let Some(lat) = samples.row_lat(y / 2) {
                active_storms_at_lat(storms, cyclones, lat, active);
                if active.is_empty() && report.is_none() {
                    continue;
                }
            }
            for x in (0..gw).step_by(2) {
                let Some((lat, lon)) = samples.at(x / 2, y / 2) else {
                    continue;
                };
                if proj.is_spherical() {
                    active_storms_at_lat(storms, cyclones, lat, active);
                }
                let dbz = braille_precip_dbz(report, lat, lon, storms, cyclones, active);
                if dbz >= 18.0 {
                    let (ink, pri) = dbz_braille_ink(dbz);
                    grid.dot(x as f64, y as f64, ink, pri);
                }
            }
        }
    });
}

fn draw_2d_sweep_braille(grid: &mut BrailleGrid, proj: &AirProj, tick: u64) {
    if proj.kind() == AirProjection::Azimuthal {
        let ang = ((tick as f64) * 0.05).rem_euclid(std::f64::consts::TAU);
        let r = proj.w.min(proj.h) * 0.44 * proj.zoom;
        let (s, c) = ang.sin_cos();
        let center = (proj.w * 0.5, proj.h * 0.5);
        grid.line(center, (center.0 + c * r, center.1 + s * r), MINT, 3);
    } else {
        let sx = ((tick as f64) * 0.0055).fract() * proj.w;
        grid.line((sx, 0.0), (sx, proj.h), MINT, 2);
    }
}

fn draw_2d_cyclones_braille(
    grid: &mut BrailleGrid,
    proj: &AirProj,
    cyclones: &[Cyclone],
    focus: &Focus,
) -> Option<(f64, f64)> {
    let pal = theme::pal();
    let mut active_pt = None;
    for (idx, c) in cyclones.iter().enumerate() {
        let is_active = focus.has_cyclone && idx == focus.idx;
        draw_proj_track_braille(grid, proj, c, pal, is_active);
        let Some(eye) = proj.project(c.lat, c.lon) else {
            continue;
        };
        grid.ring(
            eye,
            if is_active { 2.6 } else { 1.5 },
            if is_active { CORAL } else { AMBER },
            4,
        );
        grid.dot(eye.0, eye.1, if is_active { TEXT } else { CORAL }, 5);
        if is_active && (0.0..proj.w).contains(&eye.0) && (0.0..proj.h).contains(&eye.1) {
            active_pt = Some(eye);
        }
    }
    active_pt
}

fn draw_proj_track_braille(
    grid: &mut BrailleGrid,
    proj: &AirProj,
    c: &Cyclone,
    pal: crate::palette::Palette,
    is_active: bool,
) {
    let mut prev: Option<((f64, f64), f64)> = None;
    for pt in &c.track {
        let Some(cur) = proj.project(pt.lat, pt.lon) else {
            prev = None;
            continue;
        };
        if let Some((a, plon)) = prev
            && !proj.crosses_seam(plon, pt.lon)
            && !proj.seam_jump(a, cur)
        {
            let ink = if is_active {
                wind_color(pt.wind_kt, pal, false)
            } else {
                EDGE
            };
            grid.line(a, cur, ink, if is_active { 4 } else { 2 });
        }
        prev = Some((cur, pt.lon));
    }
    if is_active {
        draw_proj_forecast_braille(grid, proj, c);
    }
}

fn draw_proj_forecast_braille(grid: &mut BrailleGrid, proj: &AirProj, c: &Cyclone) {
    let Some(mut fprev) = proj.project(c.lat, c.lon) else {
        return;
    };
    let mut flon = c.lon;
    for &(lat, lon, _) in &forecast_points(c) {
        let Some(next) = proj.project(lat, lon) else {
            continue;
        };
        if !proj.crosses_seam(flon, lon) && !proj.seam_jump(fprev, next) {
            grid.line(fprev, next, AMBER, 3);
            fprev = next;
            flon = lon;
        }
    }
}

fn dbz_braille_ink(dbz: f32) -> (Color, u8) {
    if dbz >= 52.0 {
        (CORAL, 4)
    } else if dbz >= 40.0 {
        (AMBER, 3)
    } else if dbz >= 28.0 {
        (MINT, 2)
    } else {
        (TEAL, 1)
    }
}

/// Braille / ASCII renderer for `3D GLOBE` Weather Earth.
pub(crate) fn render_globe_braille(
    grid: &mut BrailleGrid,
    report: Option<&RadarReport>,
    focus: &Focus,
    cam: GlobeCam,
    clock: u64,
    tick: u64,
) -> Option<(f64, f64)> {
    let globe = build_globe(grid.width(), grid.height(), cam);
    globe.earth(grid, Some(clock), 0.0);
    for ring in borders::all() {
        if dot(ring.center, globe.front) >= -ring.sin_rad - 0.02 {
            globe.path(grid, ring.xyz.iter().copied(), EDGE, 1);
        }
    }
    let lead_lon = wrap_lon(((tick * 2) % 360) as f64 - 180.0);
    let meridian = (-80..=80)
        .step_by(5)
        .map(|lat| direction(f64::from(lat), lead_lon));
    globe.path(grid, meridian, MINT, 2);
    let cyclones = report.map_or(&[][..], |r| r.cyclones.as_slice());
    draw_globe_cyclones_braille(grid, &globe, cyclones, focus)
}

fn draw_globe_cyclones_braille(
    grid: &mut BrailleGrid,
    globe: &Globe,
    cyclones: &[Cyclone],
    focus: &Focus,
) -> Option<(f64, f64)> {
    let mut active_pt = None;
    for (idx, c) in cyclones.iter().enumerate() {
        let is_active = focus.has_cyclone && idx == focus.idx;
        if let Some(eye) = draw_single_globe_cyclone_braille(grid, globe, c, is_active) {
            active_pt = Some(eye);
        }
    }
    active_pt
}

fn draw_single_globe_cyclone_braille(
    grid: &mut BrailleGrid,
    globe: &Globe,
    c: &Cyclone,
    is_active: bool,
) -> Option<(f64, f64)> {
    let pts = c.track.iter().map(|pt| direction(pt.lat, pt.lon));
    globe.path(grid, pts, if is_active { AMBER } else { EDGE }, 3);
    if is_active {
        let fpts = std::iter::once(direction(c.lat, c.lon)).chain(
            forecast_points(c)
                .into_iter()
                .map(|(la, lo, _)| direction(la, lo)),
        );
        globe.path(grid, fpts, AMBER, 3);
    }
    let v = direction(c.lat, c.lon);
    if dot(v, globe.front) <= 0.02 {
        return None;
    }
    let eye = globe.project(v)?;
    grid.ring(
        eye,
        if is_active { 2.8 } else { 1.6 },
        if is_active { CORAL } else { AMBER },
        4,
    );
    grid.dot(eye.0, eye.1, if is_active { TEXT } else { CORAL }, 5);
    is_active.then_some(eye)
}
