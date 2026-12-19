//! Weather Radar & Tropical Cyclone Tracker channel.
//! Features two full-bleed landmark-rich modes:
//! - `2D RADAR`: edge-to-edge 6-projection holographic weather radar (`Mercator`,
//!   `Equirectangular`, `Orthographic`, `Azimuthal`, `Mollweide`, `Sinusoidal`)
//! - `3D GLOBE`: translucent Fresnel 3D holographic weather Earth with OrbitCamera
//!
//! Both dock the Orbital Eye-Wall Cross-Section PIP via a 1.0px chamfered pointer.
mod cyclone_pip;
mod doppler;
mod global_sweep;
mod hud;
mod landmarks;
mod storm;
mod vortex;
pub(crate) use vortex::is_land as backdrop_is_land;

use crate::{
    holo::{
        self, braille, color_rgb,
        fb::{PixelFb, fit_fb_size},
        kitty, palette_hash,
        pip::{self, LoadEffect, PipId, PipLayout},
        sig_hash,
    },
    model::{Cyclone, RadarReport},
    scenes::SceneState,
    theme::{self, MUTED, TEAL, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RadarView {
    #[default]
    Cyclone,
    Global,
}

impl RadarView {
    pub const ALL: [Self; 2] = [Self::Cyclone, Self::Global];

    pub const fn index(self) -> u8 {
        match self {
            Self::Cyclone => 0,
            Self::Global => 1,
        }
    }

    pub const fn from_index(i: u8) -> Self {
        match i % 2 {
            0 => Self::Cyclone,
            _ => Self::Global,
        }
    }

    pub const fn next(self) -> Self {
        Self::from_index(self.index() + 1)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cyclone => "2D RADAR",
            Self::Global => "3D GLOBE",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RadarCtrl {
    pub view: RadarView,
    pub projection: crate::map_proj::AirProjection,
    pub storm_index: usize,
    pub pinned_id: Option<u64>,
    pub locked: bool,
    pub zoom_step: i8,
}

impl RadarCtrl {
    pub fn zoom_factor(self) -> f64 {
        match self.zoom_step {
            i8::MIN..=-1 => 0.72,
            0 => 1.0,
            1 => 1.4,
            2 => 1.9,
            _ => 2.5,
        }
    }

    pub fn pin_cyclone(&mut self, cyclones: &[Cyclone], idx: usize) {
        if let Some(c) = cyclones.get(idx) {
            self.storm_index = idx;
            self.pinned_id = storm::storm_identity(c);
            self.locked = true;
        }
    }

    pub fn resolved_index(self, cyclones: &[Cyclone], tick: u64) -> usize {
        if cyclones.is_empty() {
            return 0;
        }
        if self.locked {
            let cur = self.storm_index % cyclones.len();
            if let Some(id) = self.pinned_id {
                if storm::storm_identity(&cyclones[cur]) == Some(id) {
                    return cur;
                }
                if let Some(found) = cyclones
                    .iter()
                    .position(|c| storm::storm_identity(c) == Some(id))
                {
                    return found;
                }
            }
            cur
        } else {
            self.storm_index
                .wrapping_add((tick / storm::STORM_DWELL) as usize)
                % cyclones.len()
        }
    }
}

pub fn tab_rects(area: Rect, _active: RadarView) -> [(Rect, u8); 2] {
    let mut out = [(Rect::default(), 0); 2];
    if area.height < 2 || area.width < 18 {
        return out;
    }
    let bar = row(area, 0);
    let mut x = bar.x + 1;
    for (idx, view) in RadarView::ALL.iter().enumerate() {
        let w = (view.label().len() as u16) + 2;
        if x + w <= bar.right() {
            out[idx] = (Rect::new(x, bar.y, w, 1), idx as u8);
        }
        x = x.saturating_add(w + 1);
    }
    out
}

pub fn proj_tab_rects(area: Rect, active: crate::map_proj::AirProjection) -> [(Rect, u8); 6] {
    crate::map_proj::tab_rects(area, active)
}

pub fn interactive_rects(
    area: Rect,
    report: Option<&RadarReport>,
    ctrl: RadarCtrl,
    tick: u64,
    observer: (&str, f64, f64),
    ascii: bool,
) -> (Option<Rect>, Vec<(Rect, u16)>) {
    let show_proj = ctrl.view == RadarView::Cyclone && area.height >= 10 && area.width >= 34;
    let strip_row = 1 + u16::from(show_proj);
    let min_strip_h = if show_proj { 12 } else { 9 };
    if area.height < min_strip_h || area.width < 38 {
        return (None, Vec::new());
    }
    let strip = row(area, strip_row);
    let focus = storm::select_focus(report, ctrl, tick, observer);
    hud::strip_hit_rects(strip, report, &focus, ascii)
}

pub fn pick_storm_at(
    col: u16,
    row_y: u16,
    area: Rect,
    report: Option<&RadarReport>,
    ctrl: RadarCtrl,
    state: &SceneState,
) -> Option<usize> {
    let rep = report?;
    if rep.cyclones.is_empty() || area.width < 14 || area.height < 4 {
        return None;
    }
    let show_proj = ctrl.view == RadarView::Cyclone && area.height >= 10 && area.width >= 34;
    let strip_row = 1 + u16::from(show_proj);
    let min_strip_h = if show_proj { 12 } else { 9 };
    let show_strip = area.height >= min_strip_h && area.width >= 38;
    let top_rows = strip_row + u16::from(show_strip);
    let show_foot = area.height >= top_rows + 4 && area.width >= 24;
    let map_h = area.height.saturating_sub(top_rows + u16::from(show_foot));
    let map = Rect::new(area.x, area.y + top_rows, area.width, map_h);
    if col < map.x || col >= map.right() || row_y < map.y || row_y >= map.bottom() {
        return None;
    }
    let focus = storm::select_focus(report, ctrl, state.tick, state.observer);
    let standalone = map.width >= 96 && map.height >= 14;
    let dock = focus
        .cyclone(report)
        .and_then(|_| pip::compute_right_dock(map, standalone));
    let safe_w = f64::from(dock.map_or(map.width, |d| d.safe_map.width));
    let h = f64::from(map.height);
    let globe_cam = global_sweep::compute_globe_cam(&focus, ctrl, state);
    let proj2d = doppler::build_proj(safe_w * 2.0, h * 4.0, &focus, ctrl);
    let globe3d = global_sweep::build_globe(safe_w * 2.0, h * 4.0, globe_cam);
    nearest_cyclone(&rep.cyclones, col, row_y, map, ctrl.view, &proj2d, &globe3d)
}

fn nearest_cyclone(
    cyclones: &[Cyclone],
    col: u16,
    row_y: u16,
    map: Rect,
    view: RadarView,
    proj2d: &crate::map_proj::AirProj,
    globe3d: &crate::maps::Globe,
) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (idx, c) in cyclones.iter().enumerate() {
        let xy = match view {
            RadarView::Cyclone => proj2d.project(c.lat, c.lon),
            RadarView::Global => {
                let v = crate::orbit::direction(c.lat, c.lon);
                (crate::orbit::dot(v, globe3d.front) >= -0.05)
                    .then(|| globe3d.project(v))
                    .flatten()
            }
        };
        let Some((px, py)) = xy else { continue };
        let cx = f64::from(map.x) + px / 2.0;
        let cy = f64::from(map.y) + py / 4.0;
        let d = (cx - f64::from(col)).hypot(cy - f64::from(row_y));
        if d <= 5.5 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((idx, d));
        }
    }
    best.map(|(i, _)| i)
}

pub fn render(buf: &mut Buffer, rect: Rect, report: Option<&RadarReport>, state: &SceneState) {
    if rect.is_empty() {
        return;
    }
    let ctrl = state.radar_ctrl;
    let focus = storm::select_focus(report, ctrl, state.tick, state.observer);
    if rect.width < 14 || rect.height < 4 {
        render_tiny(buf, rect, report, &focus, state);
        return;
    }
    hud::draw_tab_bar(buf, rect, report, ctrl, state);
    let show_proj = ctrl.view == RadarView::Cyclone && rect.height >= 10 && rect.width >= 34;
    if show_proj {
        crate::map_proj::draw_tabs(buf, row(rect, 1), ctrl.projection, state.ascii);
    }
    let strip_row = 1 + u16::from(show_proj);
    let min_strip_h = if show_proj { 12 } else { 9 };
    let show_strip = rect.height >= min_strip_h && rect.width >= 38;
    if show_strip {
        hud::draw_storm_strip(buf, row(rect, strip_row), report, &focus, ctrl, state);
    }
    let top_rows = strip_row + u16::from(show_strip);
    let show_foot = rect.height >= top_rows + 4 && rect.width >= 24;
    let map_h = rect.height.saturating_sub(top_rows + u16::from(show_foot));
    let map = Rect::new(rect.x, rect.y + top_rows, rect.width, map_h);
    let standalone = map.width >= 96 && map.height >= 14;
    let dock = focus
        .cyclone(report)
        .and_then(|_| pip::compute_right_dock(map, standalone));
    let (effect, progress) = pip::acquire(
        PipId::WeatherRadar,
        focus.lock_key,
        state.tick,
        state.seed,
        state.demo,
    );
    let globe_cam = global_sweep::compute_globe_cam(&focus, ctrl, state);
    let ctx = PaneCtx {
        map,
        dock,
        effect,
        progress,
        seed: state.seed ^ focus.lock_key,
        ctrl,
        globe_cam,
        clock: state.clock,
    };
    render_radar_canvas(buf, &ctx, report, &focus, state);
    if let Some(layout) = &dock {
        cyclone_pip::draw_pip_text(buf, layout, focus.cyclone(report), effect, progress, state);
    }
    if show_foot {
        let foot = Rect::new(rect.x, map.bottom(), rect.width, 1);
        hud::draw_footer_bar(buf, foot, report, &focus, ctrl, dock.is_some(), state);
    }
}

struct PaneCtx {
    map: Rect,
    dock: Option<PipLayout>,
    effect: LoadEffect,
    progress: f32,
    seed: u64,
    ctrl: RadarCtrl,
    globe_cam: global_sweep::GlobeCam,
    clock: u64,
}

fn render_tiny(
    buf: &mut Buffer,
    rect: Rect,
    report: Option<&RadarReport>,
    focus: &storm::Focus,
    state: &SceneState,
) {
    let text = match focus.cyclone(report) {
        Some(c) => storm::sanitize_text(
            &format!("{} {:.0}KT", storm::short_name(&c.name), c.wind_kt),
            state.ascii,
        ),
        None => "RADAR STBY".into(),
    };
    write(buf, row(rect, 0), &text, fg(TEAL));
    if rect.height >= 2 {
        let sub = format!("{} TRK", focus.total);
        write(buf, row(rect, 1), &sub, fg(MUTED));
    }
}

fn frame_sig(
    ctx: &PaneCtx,
    report: Option<&RadarReport>,
    focus: &storm::Focus,
    state: &SceneState,
) -> u64 {
    let safe = ctx.dock.map_or(ctx.map, |d| d.safe_map);
    let stamp = report.map_or(0, |r| r.radar_stamp ^ (r.cyclones.len() as u64));
    sig_hash(&[
        780 + u64::from(ctx.ctrl.view.index()),
        u64::from(ctx.ctrl.projection.index()),
        ctx.seed,
        state.tick,
        ctx.clock / 60,
        focus.lock_key,
        (focus.slew * 1000.0).round() as u64,
        ctx.ctrl.zoom_factor().to_bits(),
        u64::from(state.camera.yaw_off.to_bits()),
        u64::from(state.camera.pitch_off.to_bits()),
        u64::from(state.camera.zoom.to_bits()),
        u64::from(safe.width),
        u64::from(palette_hash(theme::pal())),
        ctx.effect as u64,
        u64::from(ctx.progress.to_bits()),
        stamp,
    ])
}

fn render_radar_canvas(
    buf: &mut Buffer,
    ctx: &PaneCtx,
    report: Option<&RadarReport>,
    focus: &storm::Focus,
    state: &SceneState,
) {
    if ctx.map.is_empty() {
        return;
    }
    let sig = frame_sig(ctx, report, focus, state);
    let drawn = kitty::render_panel_raw(ctx.map, sig, |fb| {
        render_canvas_gpu(fb, ctx, report, focus, state.tick);
    });
    if drawn {
        holo::register_rect(ctx.map);
        stamp_labels_gpu_aligned(buf, ctx, report, focus, state);
    } else {
        render_canvas_braille(buf, ctx, report, focus, state);
        stamp_labels_braille_aligned(buf, ctx, report, focus, state);
    }
}

fn stamp_labels_gpu_aligned(
    buf: &mut Buffer,
    ctx: &PaneCtx,
    report: Option<&RadarReport>,
    focus: &storm::Focus,
    state: &SceneState,
) {
    let safe = ctx.dock.map_or(ctx.map, |d| d.safe_map);
    let caps = kitty::runtime_caps();
    let (fb_w, fb_h) = fit_fb_size(ctx.map.width, ctx.map.height, caps.cell_w, caps.cell_h);
    let cw = fb_w as f32 / f32::from(ctx.map.width.max(1));
    let safe_w = ((f32::from(safe.width) * cw).round() as usize).clamp(1, fb_w.max(1));
    stamp_canvas_labels(
        buf,
        safe,
        (safe_w as f64, fb_h as f64),
        ctx,
        report,
        focus,
        true,
        state,
    );
}

fn stamp_labels_braille_aligned(
    buf: &mut Buffer,
    ctx: &PaneCtx,
    report: Option<&RadarReport>,
    focus: &storm::Focus,
    state: &SceneState,
) {
    let safe = ctx.dock.map_or(ctx.map, |d| d.safe_map);
    let span = (f64::from(safe.width) * 2.0, f64::from(safe.height) * 4.0);
    stamp_canvas_labels(buf, safe, span, ctx, report, focus, false, state);
}

#[allow(clippy::too_many_arguments)]
fn stamp_canvas_labels(
    buf: &mut Buffer,
    safe: Rect,
    span: (f64, f64),
    ctx: &PaneCtx,
    report: Option<&RadarReport>,
    focus: &storm::Focus,
    has_gpu_dots: bool,
    state: &SceneState,
) {
    match ctx.ctrl.view {
        RadarView::Cyclone => {
            let proj = doppler::build_proj(span.0, span.1, focus, ctx.ctrl);
            landmarks::stamp_2d_labels(
                buf,
                safe,
                &proj,
                report,
                focus,
                proj.zoom,
                has_gpu_dots,
                state,
            );
        }
        RadarView::Global => {
            let globe = global_sweep::build_globe(span.0, span.1, ctx.globe_cam);
            landmarks::stamp_3d_labels(buf, safe, &globe, span, report, focus, has_gpu_dots, state);
        }
    }
}

fn render_canvas_gpu(
    fb: &mut PixelFb,
    ctx: &PaneCtx,
    report: Option<&RadarReport>,
    focus: &storm::Focus,
    tick: u64,
) {
    let safe = ctx.dock.map_or(ctx.map, |d| d.safe_map);
    let (_, _, safe_w, _) = pip::cell_rect_px(fb, ctx.map, safe);
    let has_pip = ctx.dock.is_some();
    let eye_px = match ctx.ctrl.view {
        RadarView::Cyclone => doppler::render_2d_radar_gpu(
            fb, safe_w, report, focus, ctx.ctrl, ctx.clock, tick, has_pip,
        ),
        RadarView::Global => global_sweep::render_globe_gpu(
            fb,
            safe_w,
            report,
            focus,
            ctx.globe_cam,
            ctx.clock,
            tick,
            has_pip,
        ),
    };
    fb.draw_hud_ticks(color_rgb(theme::pal().edge));
    if let (Some(layout), Some(cyclone)) = (&ctx.dock, focus.cyclone(report)) {
        draw_pip_and_pointer_gpu(fb, ctx, layout, cyclone, eye_px, tick);
    }
}

fn draw_pip_and_pointer_gpu(
    fb: &mut PixelFb,
    ctx: &PaneCtx,
    layout: &PipLayout,
    cyclone: &Cyclone,
    eye_px: Option<(f32, f32)>,
    tick: u64,
) {
    let accent = storm::storm_accent_rgb(cyclone, theme::pal());
    pip::draw_pip_card_gpu(
        fb,
        ctx.map,
        layout,
        ctx.effect,
        ctx.progress,
        ctx.seed,
        tick,
        accent,
        |sub| cyclone_pip::draw_viewport_gpu(sub, cyclone, tick),
    );
    if let Some(target) = eye_px {
        let anchor = pip::pip_anchor_px(fb, ctx.map, layout, target.1);
        pip::draw_cyber_pointer_gpu(
            fb,
            &pip::CyberPointer {
                target,
                anchor,
                progress: 0.55 + 0.45 * ctx.progress,
                accent,
                seed: ctx.seed,
                tick,
            },
        );
    }
}

fn render_canvas_braille(
    buf: &mut Buffer,
    ctx: &PaneCtx,
    report: Option<&RadarReport>,
    focus: &storm::Focus,
    state: &SceneState,
) {
    let safe = ctx.dock.map_or(ctx.map, |d| d.safe_map);
    let eye_pt = braille::with_braille(
        safe,
        buf,
        state.ascii,
        state.reduced_color,
        |grid| match ctx.ctrl.view {
            RadarView::Cyclone => hud::render_2d_braille(grid, report, focus, ctx.ctrl, state.tick),
            RadarView::Global => {
                hud::render_globe_braille(grid, report, focus, ctx.globe_cam, ctx.clock, state.tick)
            }
        },
    );
    if let (Some(layout), Some(cyclone)) = (&ctx.dock, focus.cyclone(report)) {
        draw_pip_braille(buf, ctx, layout, cyclone, eye_pt, state);
    }
}

fn draw_pip_braille(
    buf: &mut Buffer,
    ctx: &PaneCtx,
    layout: &PipLayout,
    cyclone: &Cyclone,
    eye_pt: Option<(f64, f64)>,
    state: &SceneState,
) {
    let pal = theme::pal();
    let (ascii, reduced) = (state.ascii, state.reduced_color);
    if !reduced {
        theme::fill(buf, layout.card, pal.base);
        theme::fill(buf, layout.bar, pal.bar);
    }
    if let Some(pt) = eye_pt {
        let ax = f64::from(layout.card.x - ctx.map.x) * 2.0 - 1.0;
        let y0 = f64::from(layout.viewport.y - ctx.map.y) * 4.0;
        let y1 = f64::from(layout.card.bottom() - ctx.map.y) * 4.0 - 2.0;
        let ink = storm::storm_accent_color(cyclone, pal, reduced);
        braille::with_braille(ctx.map, buf, ascii, reduced, |grid| {
            pip::draw_cyber_pointer_braille(grid, pt, (ax, pt.1.clamp(y0, y1)), ink);
        });
    }
    braille::with_braille(layout.viewport, buf, ascii, reduced, |grid| {
        cyclone_pip::draw_viewport_braille(grid, cyclone, state.tick);
    });
    if ctx.progress < 1.0 {
        pip::draw_static_text(
            buf,
            layout.viewport,
            ctx.effect,
            ctx.progress,
            ctx.seed ^ state.tick,
            ascii,
            reduced,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        holo::kitty::{GpuCaps, GpuMode},
        map_proj::AirProjection,
        model::StormPoint,
        theme::MINT,
    };
    use std::collections::BTreeMap;

    fn sample_report() -> RadarReport {
        let mut local_grid = vec![0u8; 32 * 32];
        for y in 0..32usize {
            for x in 0..32usize {
                let dx = x as f32 - 16.0;
                let dy = y as f32 - 16.0;
                let d = dx.hypot(dy);
                let ang = (-dy).atan2(dx);
                let cell = ((-((d - 9.5) / 3.0).powi(2)).exp()
                    * (0.5 + 0.5 * (ang - 0.6).cos()).powi(2))
                .clamp(0.0, 1.0);
                local_grid[y * 32 + x] = (cell * 235.0) as u8;
            }
        }
        let mut global_grid = vec![0u8; 64 * 32];
        for y in 0..32usize {
            let lat = 90.0 - (y as f32 + 0.5) * (180.0 / 32.0);
            for x in 0..64usize {
                let lon = (x as f32 + 0.5) * (360.0 / 64.0) - 180.0;
                let itcz = (-((lat - 6.0) / 8.0).powi(2)).exp()
                    * (0.45 + 0.55 * ((lon * 0.09).sin() * (lat * 0.15).cos()).abs());
                let front = (-((lat - 42.0 - (lon * 0.05).sin() * 8.0) / 6.5).powi(2)).exp() * 0.72;
                let v = itcz.max(front).clamp(0.0, 1.0);
                global_grid[y * 64 + x] = if v > 0.22 { (v * 210.0) as u8 } else { 0 };
            }
        }
        RadarReport {
            cyclones: vec![
                Cyclone {
                    id: "AL092026".into(),
                    name: "Hurricane Vesper".into(),
                    basin: "Atlantic".into(),
                    category: "Cat 4 Major Hurricane".into(),
                    saffir_level: 4,
                    lat: 24.8,
                    lon: -73.2,
                    wind_kt: 125.0,
                    gust_kt: Some(150.0),
                    pressure_mb: Some(944.0),
                    heading_deg: Some(295.0),
                    speed_kt: Some(14.0),
                    status: "ACTIVE".into(),
                    alert: "RED ALERT".into(),
                    region: "Bahamas".into(),
                    precip_mm_h: Some(92.0),
                    source: "NOAA NHC".into(),
                    updated: "2026-12-15T21:00Z".into(),
                    track: vec![
                        StormPoint {
                            lat: 19.6,
                            lon: -65.4,
                            wind_kt: 55.0,
                            pressure_mb: Some(994.0),
                            time: "-48h".into(),
                        },
                        StormPoint {
                            lat: 21.1,
                            lon: -67.8,
                            wind_kt: 78.0,
                            pressure_mb: Some(980.0),
                            time: "-36h".into(),
                        },
                        StormPoint {
                            lat: 22.4,
                            lon: -69.9,
                            wind_kt: 102.0,
                            pressure_mb: Some(964.0),
                            time: "-24h".into(),
                        },
                        StormPoint {
                            lat: 23.6,
                            lon: -71.6,
                            wind_kt: 118.0,
                            pressure_mb: Some(951.0),
                            time: "-12h".into(),
                        },
                        StormPoint {
                            lat: 24.8,
                            lon: -73.2,
                            wind_kt: 125.0,
                            pressure_mb: Some(944.0),
                            time: "NOW".into(),
                        },
                    ],
                    radar_grid: local_grid,
                },
                Cyclone {
                    id: "SP042026".into(),
                    name: "Tropical Cyclone Yani".into(),
                    basin: "South Pacific".into(),
                    category: "Cat 3 Cyclone".into(),
                    saffir_level: 3,
                    lat: -17.8,
                    lon: 174.6,
                    wind_kt: 105.0,
                    gust_kt: Some(130.0),
                    pressure_mb: Some(958.0),
                    heading_deg: Some(225.0),
                    speed_kt: Some(11.0),
                    status: "ACTIVE".into(),
                    alert: "ORANGE ALERT".into(),
                    region: "Fiji Sea".into(),
                    precip_mm_h: Some(74.0),
                    source: "GDACS".into(),
                    updated: "2026-12-15T20:30Z".into(),
                    track: vec![
                        StormPoint {
                            lat: -13.5,
                            lon: 179.2,
                            wind_kt: 45.0,
                            pressure_mb: Some(998.0),
                            time: "-36h".into(),
                        },
                        StormPoint {
                            lat: -15.2,
                            lon: 177.5,
                            wind_kt: 72.0,
                            pressure_mb: Some(982.0),
                            time: "-24h".into(),
                        },
                        StormPoint {
                            lat: -16.6,
                            lon: 176.0,
                            wind_kt: 92.0,
                            pressure_mb: Some(969.0),
                            time: "-12h".into(),
                        },
                        StormPoint {
                            lat: -17.8,
                            lon: 174.6,
                            wind_kt: 105.0,
                            pressure_mb: Some(958.0),
                            time: "NOW".into(),
                        },
                    ],
                    radar_grid: Vec::new(),
                },
                Cyclone {
                    id: "WP142026".into(),
                    name: "Super Typhoon Kai-Tak".into(),
                    basin: "West Pacific".into(),
                    category: "Cat 5 Super Typhoon".into(),
                    saffir_level: 5,
                    lat: 21.4,
                    lon: 128.5,
                    wind_kt: 145.0,
                    gust_kt: Some(175.0),
                    pressure_mb: Some(918.0),
                    heading_deg: Some(310.0),
                    speed_kt: Some(15.0),
                    status: "ACTIVE".into(),
                    alert: "RED ALERT".into(),
                    region: "Philippine Sea".into(),
                    precip_mm_h: Some(118.0),
                    source: "NASA EONET".into(),
                    updated: "2026-12-15T21:15Z".into(),
                    track: vec![
                        StormPoint {
                            lat: 16.0,
                            lon: 136.5,
                            wind_kt: 85.0,
                            pressure_mb: Some(972.0),
                            time: "-36h".into(),
                        },
                        StormPoint {
                            lat: 18.2,
                            lon: 133.4,
                            wind_kt: 115.0,
                            pressure_mb: Some(948.0),
                            time: "-24h".into(),
                        },
                        StormPoint {
                            lat: 19.9,
                            lon: 130.8,
                            wind_kt: 138.0,
                            pressure_mb: Some(926.0),
                            time: "-12h".into(),
                        },
                        StormPoint {
                            lat: 21.4,
                            lon: 128.5,
                            wind_kt: 145.0,
                            pressure_mb: Some(918.0),
                            time: "NOW".into(),
                        },
                    ],
                    radar_grid: Vec::new(),
                },
                Cyclone {
                    id: "IO022026".into(),
                    name: "Cyclone Amara".into(),
                    basin: "North Indian".into(),
                    category: "Cat 1 Cyclone".into(),
                    saffir_level: 1,
                    lat: 15.2,
                    lon: 87.4,
                    wind_kt: 68.0,
                    gust_kt: Some(85.0),
                    pressure_mb: Some(984.0),
                    heading_deg: Some(335.0),
                    speed_kt: Some(9.0),
                    status: "ACTIVE".into(),
                    alert: "YELLOW".into(),
                    region: "Bay of Bengal".into(),
                    precip_mm_h: Some(46.0),
                    source: "GDACS".into(),
                    updated: "2026-12-15T19:00Z".into(),
                    track: vec![
                        StormPoint {
                            lat: 11.8,
                            lon: 89.2,
                            wind_kt: 38.0,
                            pressure_mb: Some(1002.0),
                            time: "-24h".into(),
                        },
                        StormPoint {
                            lat: 13.5,
                            lon: 88.3,
                            wind_kt: 54.0,
                            pressure_mb: Some(993.0),
                            time: "-12h".into(),
                        },
                        StormPoint {
                            lat: 15.2,
                            lon: 87.4,
                            wind_kt: 68.0,
                            pressure_mb: Some(984.0),
                            time: "NOW".into(),
                        },
                    ],
                    radar_grid: Vec::new(),
                },
            ],
            active_count: 4,
            global_grid,
            global_w: 64,
            global_h: 32,
            radar_stamp: 1_791_072_000,
            radar_source: "RAINVIEWER".into(),
        }
    }

    fn make_state<'a>(
        snapshots: &'a BTreeMap<String, crate::model::Snapshot>,
        ctrl: RadarCtrl,
        tick: u64,
        ascii: bool,
        reduced_color: bool,
    ) -> SceneState<'a> {
        SceneState {
            tick,
            clock: 1_791_072_000,
            seed: 42,
            rotation: 0,
            tracking: None,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            audio: None,
            signals: None,
            probe: None,
            observer: ("San Francisco", 37.77, -122.42),
            demo: true,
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
            radar_ctrl: ctrl,
            aurora_ctrl: Default::default(),
            accent: MINT,
            ascii,
            reduced_color,
            reactive: false,
            snapshots,
        }
    }

    fn buf_text_rect(buf: &Buffer, rect: Rect) -> String {
        let mut out = String::new();
        for y in rect.top()..rect.bottom() {
            for x in rect.left()..rect.right() {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn public_api_enum_ctrl_and_tab_rects_behave() {
        assert_eq!(RadarView::ALL, [RadarView::Cyclone, RadarView::Global]);
        assert_eq!(RadarView::Cyclone.label(), "2D RADAR");
        assert_eq!(RadarView::Global.label(), "3D GLOBE");
        assert_eq!(RadarView::Cyclone.next(), RadarView::Global);
        assert_eq!(RadarView::Global.next(), RadarView::Cyclone);
        assert_eq!(RadarView::from_index(0), RadarView::Cyclone);
        assert_eq!(RadarView::from_index(1), RadarView::Global);
        assert_eq!(RadarView::from_index(3), RadarView::Global);
        assert_eq!(
            RadarCtrl {
                zoom_step: -1,
                ..Default::default()
            }
            .zoom_factor(),
            0.72
        );
        assert_eq!(RadarCtrl::default().zoom_factor(), 1.0);
        assert_eq!(
            RadarCtrl {
                zoom_step: 2,
                ..Default::default()
            }
            .zoom_factor(),
            1.9
        );
        let area = Rect::new(0, 0, 100, 24);
        let rects = tab_rects(area, RadarView::Cyclone);
        assert!(!rects[0].0.is_empty() && !rects[1].0.is_empty());
        assert_eq!(rects[0].1, 0);
        assert_eq!(rects[1].1, 1);
        let prects = proj_tab_rects(area, AirProjection::Mollweide);
        assert!(prects.iter().all(|(r, _)| !r.is_empty() && r.y == 1));
    }

    #[test]
    fn coriolis_spirals_differ_by_hemisphere_and_clear_major_eye() {
        let rep = sample_report();
        let nh = &rep.cyclones[0];
        let sh = &rep.cyclones[1];
        let vp_nh = vortex::VortexParams::from_cyclone(nh, 60);
        let vp_sh = vortex::VortexParams::from_cyclone(sh, 60);
        assert!(vp_nh.hemi > 0.0);
        assert!(vp_sh.hemi < 0.0);
        let eye_dbz = vortex::sample_vortex_dbz(&vp_nh, 0.0, 0.0);
        let wall_r = vp_nh.storm_r_nm * vp_nh.eye_r * 1.52;
        let max_wall = (0..16)
            .map(|k| {
                let a = (k as f32) * std::f32::consts::TAU / 16.0;
                vortex::sample_vortex_dbz(&vp_nh, a.cos() * wall_r, a.sin() * wall_r)
            })
            .fold(0.0_f32, f32::max);
        assert!(eye_dbz < 5.0, "expected calm eye, got {eye_dbz}");
        assert!(max_wall > 48.0, "expected intense eyewall, got {max_wall}");
        let mut mirrored = nh.clone();
        mirrored.lat = -nh.lat;
        let vp_mir = vortex::VortexParams::from_cyclone(&mirrored, 60);
        let mut diff = 0.0_f32;
        for k in 0..24 {
            let a = (k as f32) * std::f32::consts::TAU / 24.0;
            let r = vp_nh.storm_r_nm * 0.52;
            diff += (vortex::sample_vortex_dbz(&vp_nh, a.cos() * r, a.sin() * r)
                - vortex::sample_vortex_dbz(&vp_mir, a.cos() * r, a.sin() * r))
            .abs();
        }
        assert!(diff > 20.0, "NH vs SH spiral winding must differ: {diff}");
    }

    #[test]
    fn rainviewer_grids_and_land_bitmask_sample_accurately() {
        let rep = sample_report();
        let c = &rep.cyclones[0];
        let local_hit = vortex::sample_local_radar_dbz(c, 32, 110.0, 95.0);
        assert!(local_hit > 15.0, "expected local radar hit: {local_hit}");
        let global_hit = vortex::sample_global_radar_dbz(Some(&rep), 6.0, 20.0);
        assert!(
            global_hit > 15.0,
            "expected global precip hit: {global_hit}"
        );
        // Major landmasses must register as land; deep open ocean as water.
        assert!(vortex::is_land(38.0, -98.0), "central USA must be land");
        assert!(vortex::is_land(21.8, -79.0), "Cuba must be land");
        assert!(vortex::is_land(36.0, 138.0), "Japan must be land");
        assert!(vortex::is_land(-25.0, 134.0), "Australia must be land");
        assert!(!vortex::is_land(25.0, -45.0), "mid-Atlantic must be ocean");
        assert!(!vortex::is_land(0.0, -140.0), "mid-Pacific must be ocean");
        assert_eq!(landmarks::nearest_city_name(25.7, -80.2), "MIAMI");
        assert_eq!(landmarks::nearest_city_name(35.6, 139.7), "TOKYO");
    }

    #[test]
    fn tour_advances_slews_and_locks_deterministically() {
        let rep = sample_report();
        let ctrl = RadarCtrl::default();
        let f0 = storm::select_focus(Some(&rep), ctrl, 10, ("SF", 37.7, -122.4));
        let f_slew = storm::select_focus(
            Some(&rep),
            ctrl,
            storm::STORM_DWELL + 10,
            ("SF", 37.7, -122.4),
        );
        let f1 = storm::select_focus(
            Some(&rep),
            ctrl,
            storm::STORM_DWELL + 50,
            ("SF", 37.7, -122.4),
        );
        assert_eq!(f0.idx, 0);
        assert_eq!(f1.idx, 1);
        assert!(f_slew.slew > 0.0 && f_slew.slew < 1.0);
        let locked = RadarCtrl {
            locked: true,
            storm_index: 2,
            ..Default::default()
        };
        let fl = storm::select_focus(
            Some(&rep),
            locked,
            storm::STORM_DWELL * 5 + 5,
            ("SF", 37.7, -122.4),
        );
        assert_eq!(fl.idx, 2);
        assert_eq!(fl.slew, 1.0);
    }

    #[test]
    fn all_six_2d_projections_and_3d_globe_render_gpu_and_braille_cleanly() {
        let rep = sample_report();
        let empty = RadarReport::default();
        let snaps = BTreeMap::new();
        for proj in AirProjection::ALL {
            let ctrl = RadarCtrl {
                view: RadarView::Cyclone,
                projection: proj,
                storm_index: 0,
                pinned_id: None,
                locked: true,
                zoom_step: 0,
            };
            verify_ctrl_modes(&rep, &empty, &snaps, ctrl);
        }
        let globe_ctrl = RadarCtrl {
            view: RadarView::Global,
            storm_index: 2,
            locked: true,
            zoom_step: 1,
            ..Default::default()
        };
        verify_ctrl_modes(&rep, &empty, &snaps, globe_ctrl);
    }

    fn verify_ctrl_modes(
        rep: &RadarReport,
        empty: &RadarReport,
        snaps: &BTreeMap<String, crate::model::Snapshot>,
        ctrl: RadarCtrl,
    ) {
        let focus = storm::select_focus(Some(rep), ctrl, 72, ("SF", 37.7, -122.4));
        let map = Rect::new(0, 3, 140, 36);
        let dock = pip::compute_right_dock(map, true);
        let st = make_state(snaps, ctrl, 72, false, false);
        let ctx = PaneCtx {
            map,
            dock,
            effect: LoadEffect::RadarWipe,
            progress: 1.0,
            seed: 42 ^ focus.lock_key,
            ctrl,
            globe_cam: global_sweep::compute_globe_cam(&focus, ctrl, &st),
            clock: st.clock,
        };
        let mut fb = PixelFb::default();
        fb.resize_no_clear(640, 360);
        render_canvas_gpu(&mut fb, &ctx, Some(rep), &focus, 72);
        assert!(fb.rgba.iter().any(|&b| b > 40));
        for (w, h, ascii, reduced) in [
            (10, 4, true, false),
            (44, 16, false, false),
            (128, 36, false, true),
            (160, 46, true, false),
        ] {
            kitty::suppress_frame();
            let area = Rect::new(0, 0, w, h);
            let st_m = make_state(snaps, ctrl, 90, ascii, reduced);
            for maybe_rep in [Some(rep), Some(empty), None] {
                let mut buf = Buffer::empty(area);
                render(&mut buf, area, maybe_rep, &st_m);
                if ascii {
                    assert!(
                        buf.content.iter().all(|c| c.symbol().is_ascii()),
                        "non-ASCII char at {w}x{h} {ctrl:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn landmarks_appear_in_active_basin_and_never_overlap_pip() {
        let rep = sample_report();
        let snaps = BTreeMap::new();
        let area = Rect::new(0, 0, 160, 46);
        // Atlantic Hurricane Vesper: Florida / Cuba / Bahamas landmarks must appear.
        kitty::suppress_frame();
        let atl_ctrl = RadarCtrl {
            view: RadarView::Cyclone,
            projection: AirProjection::Mercator,
            storm_index: 0,
            pinned_id: None,
            locked: true,
            zoom_step: 0,
        };
        let mut buf_atl = Buffer::empty(area);
        render(
            &mut buf_atl,
            area,
            Some(&rep),
            &make_state(&snaps, atl_ctrl, 80, false, false),
        );
        let map_atl = Rect::new(0, 3, 160, 42);
        let dock_atl = pip::compute_right_dock(map_atl, true).expect("pip docked");
        let safe_atl = buf_text_rect(&buf_atl, dock_atl.safe_map);
        let atl_hits = ["MIAMI", "NASSAU", "HAVANA", "SAN JUAN", "CANCUN", "BERMUDA"]
            .into_iter()
            .filter(|name| safe_atl.contains(name))
            .count();
        assert!(
            atl_hits >= 3,
            "expected >=3 Atlantic landmarks near Vesper, got {atl_hits}\n{safe_atl}"
        );
        // Verify PIP card never gets overwritten with city landmarks.
        let pip_text = buf_text_rect(&buf_atl, dock_atl.card);
        assert!(!pip_text.contains("MIAMI") && !pip_text.contains("HAVANA"));
        // West Pacific Super Typhoon Kai-Tak: Tokyo / Taipei / Manila / Okinawa must appear.
        kitty::suppress_frame();
        let wpac_ctrl = RadarCtrl {
            view: RadarView::Cyclone,
            projection: AirProjection::Mercator,
            storm_index: 2,
            pinned_id: None,
            locked: true,
            zoom_step: 0,
        };
        let mut buf_wpac = Buffer::empty(area);
        render(
            &mut buf_wpac,
            area,
            Some(&rep),
            &make_state(&snaps, wpac_ctrl, 80, false, false),
        );
        let safe_wpac = buf_text_rect(&buf_wpac, dock_atl.safe_map);
        let wpac_hits = [
            "TOKYO",
            "TAIPEI",
            "MANILA",
            "OKINAWA",
            "HONG KONG",
            "SHANGHAI",
        ]
        .into_iter()
        .filter(|name| safe_wpac.contains(name))
        .count();
        assert!(
            wpac_hits >= 3,
            "expected >=3 West Pacific landmarks near Kai-Tak, got {wpac_hits}\n{safe_wpac}"
        );
    }

    #[test]
    fn globe_3d_responds_to_orbit_camera_offset_and_zoom() {
        let rep = sample_report();
        let snaps = BTreeMap::new();
        let ctrl = RadarCtrl {
            view: RadarView::Global,
            storm_index: 0,
            pinned_id: None,
            locked: true,
            zoom_step: 0,
            ..Default::default()
        };
        let focus = storm::select_focus(Some(&rep), ctrl, 90, ("SF", 37.7, -122.4));
        let area = Rect::new(0, 2, 140, 38);
        let dock = pip::compute_right_dock(area, true);
        let st_default = make_state(&snaps, ctrl, 90, false, false);
        let mut st_orbit = make_state(&snaps, ctrl, 90, false, false);
        st_orbit.camera.yaw_off = 0.65;
        st_orbit.camera.pitch_off = -0.25;
        st_orbit.camera.zoom = 1.25;
        let ctx_a = PaneCtx {
            map: area,
            dock,
            effect: LoadEffect::RadarWipe,
            progress: 1.0,
            seed: 42 ^ focus.lock_key,
            ctrl,
            globe_cam: global_sweep::compute_globe_cam(&focus, ctrl, &st_default),
            clock: st_default.clock,
        };
        let ctx_b = PaneCtx {
            globe_cam: global_sweep::compute_globe_cam(&focus, ctrl, &st_orbit),
            ..ctx_a
        };
        let mut fb_a = PixelFb::default();
        let mut fb_b = PixelFb::default();
        fb_a.resize_no_clear(640, 360);
        fb_b.resize_no_clear(640, 360);
        render_canvas_gpu(&mut fb_a, &ctx_a, Some(&rep), &focus, 90);
        render_canvas_gpu(&mut fb_b, &ctx_b, Some(&rep), &focus, 90);
        assert_ne!(
            fb_a.rgba, fb_b.rgba,
            "OrbitCamera drag/zoom must rotate 3D globe"
        );
    }

    #[test]
    fn gpu_render_is_deterministic_for_identical_inputs() {
        let rep = sample_report();
        let snaps = BTreeMap::new();
        let area = Rect::new(0, 3, 140, 38);
        let dock = pip::compute_right_dock(area, true);
        for ctrl in [
            RadarCtrl::default(),
            RadarCtrl {
                view: RadarView::Cyclone,
                projection: AirProjection::Mollweide,
                ..Default::default()
            },
            RadarCtrl {
                view: RadarView::Global,
                ..Default::default()
            },
        ] {
            let focus = storm::select_focus(Some(&rep), ctrl, 75, ("SF", 37.7, -122.4));
            let st = make_state(&snaps, ctrl, 75, false, false);
            let ctx = PaneCtx {
                map: area,
                dock,
                effect: LoadEffect::RadarWipe,
                progress: 1.0,
                seed: 42 ^ focus.lock_key,
                ctrl,
                globe_cam: global_sweep::compute_globe_cam(&focus, ctrl, &st),
                clock: st.clock,
            };
            let mut fb1 = PixelFb::default();
            let mut fb2 = PixelFb::default();
            fb1.resize_no_clear(720, 400);
            fb2.resize_no_clear(720, 400);
            render_canvas_gpu(&mut fb1, &ctx, Some(&rep), &focus, 75);
            render_canvas_gpu(&mut fb2, &ctx, Some(&rep), &focus, 75);
            assert_eq!(fb1.rgba, fb2.rgba);
        }
    }

    #[test]
    fn hud_and_pip_dossier_render_all_telemetry_across_all_palettes() {
        let rep = sample_report();
        let snaps = BTreeMap::new();
        let area = Rect::new(0, 0, 160, 44);
        let ctrl = RadarCtrl {
            view: RadarView::Cyclone,
            projection: AirProjection::Mercator,
            storm_index: 0,
            pinned_id: None,
            locked: true,
            zoom_step: 0,
        };
        let st = make_state(&snaps, ctrl, 96, false, false);
        for id in crate::palette::ThemeId::ALL {
            kitty::suppress_frame();
            let mut buf = Buffer::empty(area);
            theme::with_palette(id.palette(), || render(&mut buf, area, Some(&rep), &st));
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(text.contains("2D RADAR"));
            assert!(text.contains("3D GLOBE"));
            assert!(text.contains("Mercator"));
            assert!(text.contains("Mollweide"));
            assert!(text.contains("ACTIVE: 4"));
            assert!(text.contains("HURRICANE VESPER"));
            assert!(text.contains("CAT 4"));
            assert!(text.contains("944 MB"));
            assert!(text.contains("125KT"));
            assert!(text.contains("dBZ"));
        }
    }

    #[test]
    fn dump_1080p_ccsc_when_requested() {
        let Some(out_path) = std::env::var_os("RADAR_DUMP_CCSC") else {
            return;
        };
        let cols: u16 = 192;
        let rows: u16 = 54;
        let caps = GpuCaps {
            mode: GpuMode::KittyDirect,
            cell_w: 10,
            cell_h: 20,
        };
        kitty::set_runtime_caps(caps);
        let mut snap = crate::model::Snapshot::default();
        crate::demo::radar(&mut snap, 42, 96);
        let rep = snap.radar.expect("demo radar report");
        let snaps = BTreeMap::new();
        let cases = [
            (
                "01_2d_mercator_atlantic.png",
                RadarCtrl {
                    view: RadarView::Cyclone,
                    projection: AirProjection::Mercator,
                    storm_index: 0,
                    pinned_id: None,
                    locked: true,
                    zoom_step: 0,
                },
                96u64,
            ),
            (
                "02_2d_mollweide_world.png",
                RadarCtrl {
                    view: RadarView::Cyclone,
                    projection: AirProjection::Mollweide,
                    storm_index: 0,
                    pinned_id: None,
                    locked: true,
                    zoom_step: 0,
                },
                96,
            ),
            (
                "03_3d_globe_atlantic.png",
                RadarCtrl {
                    view: RadarView::Global,
                    projection: AirProjection::Mercator,
                    storm_index: 0,
                    pinned_id: None,
                    locked: true,
                    zoom_step: 0,
                },
                118,
            ),
            (
                "04_2d_mercator_wpac.png",
                RadarCtrl {
                    view: RadarView::Cyclone,
                    projection: AirProjection::Mercator,
                    storm_index: 2,
                    pinned_id: None,
                    locked: true,
                    zoom_step: 0,
                },
                140,
            ),
            (
                "05_2d_azimuthal_epac.png",
                RadarCtrl {
                    view: RadarView::Cyclone,
                    projection: AirProjection::Azimuthal,
                    storm_index: 1,
                    pinned_id: None,
                    locked: true,
                    zoom_step: 0,
                },
                168,
            ),
            (
                "06_3d_globe_wpac.png",
                RadarCtrl {
                    view: RadarView::Global,
                    projection: AirProjection::Mercator,
                    storm_index: 2,
                    pinned_id: None,
                    locked: true,
                    zoom_step: 0,
                },
                152,
            ),
            (
                "07_2d_ortho_atlantic.png",
                RadarCtrl {
                    view: RadarView::Cyclone,
                    projection: AirProjection::Orthographic,
                    storm_index: 0,
                    pinned_id: None,
                    locked: true,
                    zoom_step: 0,
                },
                196,
            ),
            (
                "08_2d_sinusoid_world.png",
                RadarCtrl {
                    view: RadarView::Cyclone,
                    projection: AirProjection::Sinusoidal,
                    storm_index: 2,
                    pinned_id: None,
                    locked: true,
                    zoom_step: 0,
                },
                224,
            ),
        ];
        let mut out = Vec::new();
        out.extend_from_slice(b"CCSC");
        out.extend_from_slice(&cols.to_le_bytes());
        out.extend_from_slice(&rows.to_le_bytes());
        out.extend_from_slice(&caps.cell_w.to_le_bytes());
        out.extend_from_slice(&caps.cell_h.to_le_bytes());
        out.extend_from_slice(&(cases.len() as u32).to_le_bytes());
        let area = Rect::new(0, 0, cols, rows);
        let pal = theme::pal();
        let bg = color_rgb(pal.panel);
        for (fi, &(name, ctrl, tick)) in cases.iter().enumerate() {
            // Prime PIP lock so steady-state 100% connected cyber pointer & eye-wall cross-section render.
            let focus = storm::select_focus(Some(&rep), ctrl, tick, ("SF", 37.77, -122.42));
            let _ = pip::acquire(
                PipId::WeatherRadar,
                focus.lock_key,
                tick.saturating_sub(30),
                42,
                true,
            );
            let mut buf = Buffer::empty(area);
            theme::fill(&mut buf, area, pal.panel);
            kitty::begin_frame(caps, false, false, false);
            let st = make_state(&snaps, ctrl, tick, false, false);
            render(&mut buf, area, Some(&rep), &st);
            let mut kbytes = Vec::new();
            let _ = kitty::flush_pending(&mut kbytes);
            append_ccsc_frame(&mut out, fi as u32, bg, name, &kbytes, &buf);
        }
        std::fs::write(out_path, out).unwrap();
    }

    fn append_ccsc_frame(
        out: &mut Vec<u8>,
        fi: u32,
        bg: [u8; 3],
        name: &str,
        kbytes: &[u8],
        buf: &Buffer,
    ) {
        out.extend_from_slice(&fi.to_le_bytes());
        out.extend_from_slice(&bg);
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&(kbytes.len() as u32).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(kbytes);
        let mut cells = Vec::with_capacity(buf.content.len() * 10);
        for cell in &buf.content {
            let fg_c = color_rgb(cell.fg);
            let bg_c = color_rgb(cell.bg);
            let mut flags = 0u8;
            if cell.modifier.contains(ratatui::style::Modifier::BOLD) {
                flags |= 1;
            }
            if cell.modifier.contains(ratatui::style::Modifier::DIM) {
                flags |= 2;
            }
            if cell.modifier.contains(ratatui::style::Modifier::REVERSED) {
                flags |= 4;
            }
            let sym = cell.symbol().as_bytes();
            let slen = sym.len().min(255) as u8;
            cells.extend_from_slice(&fg_c);
            cells.extend_from_slice(&bg_c);
            cells.push(flags);
            cells.push(slen);
            cells.extend_from_slice(&sym[..usize::from(slen)]);
        }
        out.extend_from_slice(&(cells.len() as u32).to_le_bytes());
        out.extend_from_slice(&cells);
    }
}
