//! HOLOCORE v3 Atmospheric Radiosonde / Weather Balloon Observatory:
//! live 00Z/12Z global upper-air soundings (IEM RAOB) + authentic June 2021 PNW Heat Dome
//! NOAA IGRA 2.2 benchmark with Skew-T/Log-P diagram, machined polar Wind Hodograph,
//! interactive 3D Wind Shear Spiral, and Thermal/Jet-Stream bench.
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, Box3D, StageBox25},
    },
    model::Snapshot,
    palette::Palette,
    providers::{Sounding, SoundingCatalog, SoundingLevel, sounding_reference_heat_dome},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{SoundingCtrl, SoundingView},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::TAU;
use std::sync::Arc;

const RAIL_W: u16 = 34;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SoundingClick {
    View(SoundingView),
    Level(usize),
    CycleStation,
    ToggleTour,
}

fn sounding_ctrl(st: &SceneState) -> SoundingCtrl {
    st.tracking.map(|t| t.sounding).unwrap_or_default()
}

pub(crate) fn resolved_catalog(
    snap: Option<&Snapshot>,
    ctrl: SoundingCtrl,
) -> Option<Arc<SoundingCatalog>> {
    if ctrl.heat_dome_ref {
        return Some(sounding_reference_heat_dome());
    }
    snap.and_then(|s| s.sounding.clone())
}

pub(crate) fn active_sounding(cat: &SoundingCatalog, ctrl: SoundingCtrl) -> Option<&Sounding> {
    if cat.soundings.is_empty() {
        return None;
    }
    Some(&cat.soundings[ctrl.station_idx % cat.soundings.len()])
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let snap = st.snapshots.get("sounding");
    let ctrl = sounding_ctrl(st);
    let cat = resolved_catalog(snap, ctrl);
    draw_header(buf, r, st, snap, cat.as_deref(), ctrl);
    let Some(cat) = cat else {
        let msg = if snap.is_some_and(|s| s.error.is_some()) {
            " UPPER-AIR RADIOSONDE FEED UNAVAILABLE"
        } else {
            " AWAITING GLOBAL RADIOSONDE SOUNDING"
        };
        write(buf, row(r, 2), msg, bold(AMBER));
        return;
    };
    let Some(snd) = active_sounding(&cat, ctrl) else {
        write(buf, row(r, 2), " NO SOUNDING PROFILES AVAILABLE", fg(MUTED));
        return;
    };
    let idx = ctrl.resolved_level(snd.levels.len(), st.tick);
    draw_subbar(buf, r, snd, idx, ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, snd, idx, ctrl);
}

fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: Option<&Snapshot>,
    cat: Option<&SoundingCatalog>,
    ctrl: SoundingCtrl,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " UPPER-AIR / RADIOSONDE", bold(TEAL));
    if r.width >= 76 {
        let x0 = head.x + 25;
        write(
            buf,
            Rect::new(x0, head.y, 15, 1),
            " SKEW-T + HODO ",
            pill_style(ctrl.view == SoundingView::SkewTHodo),
        );
        write(
            buf,
            Rect::new(x0 + 16, head.y, 16, 1),
            " 3D WIND SPIRAL ",
            pill_style(ctrl.view == SoundingView::WindSpiral3D),
        );
        write(
            buf,
            Rect::new(x0 + 33, head.y, 16, 1),
            " THERMO PROFILE ",
            pill_style(ctrl.view == SoundingView::ThermoProfile),
        );
    }
    draw_status_badge(buf, r, st.demo, snap, cat, ctrl);
}

fn draw_status_badge(
    buf: &mut Buffer,
    r: Rect,
    demo: bool,
    snap: Option<&Snapshot>,
    cat: Option<&SoundingCatalog>,
    ctrl: SoundingCtrl,
) {
    let (badge, col) = if ctrl.heat_dome_ref {
        (" [REF] 2021 HEAT DOME ", CORAL)
    } else if cat.is_none() {
        (" [OFFLINE] ", AMBER)
    } else if demo || cat.is_some_and(|c| !c.live) {
        (" [DEMO] IGRA 2021 ", AMBER)
    } else if snap.is_some_and(|s| s.error.is_some()) {
        (" [CACHED] RAOB ", AMBER)
    } else {
        (" [LIVE] IEM RAOB ", MINT)
    };
    if r.width >= 96 {
        right(buf, row(r, 0), badge, bold(col));
    } else if r.height > 1 {
        write(buf, row(r, 1), badge, bold(col));
    }
}

fn fmt_temp_label(lv: SoundingLevel) -> String {
    lv.temp_c.map_or_else(
        || if lv.qc_removed { "QC-REM" } else { "--" }.into(),
        |t| format!("{t:+.1}C"),
    )
}

fn draw_subbar(buf: &mut Buffer, r: Rect, snd: &Sounding, idx: usize, ctrl: SoundingCtrl) {
    if r.height < 3 {
        return;
    }
    let lv = snd.levels[idx];
    let t_str = fmt_temp_label(lv);
    let td_str = lv
        .dew_c
        .map_or_else(|| "--".into(), |d| format!("{d:+.1}C"));
    let w_str = lv.wind_ms.map_or_else(
        || "--".into(),
        |s| format!("{:.0}deg/{:.1}m/s", lv.wind_dir_deg.unwrap_or(0.0), s),
    );
    let left = format!(
        " {} {} ({}) | {:.0} hPa | T {t_str} Td {td_str} | {w_str}",
        snd.station, snd.name, snd.valid_utc, lv.pres_hpa
    );
    write(
        buf,
        row(r, 1),
        &left,
        bold(if lv.qc_removed { CORAL } else { MINT }),
    );
    if r.width >= 96 {
        let ceil = if ctrl.stratosphere { "10hPa" } else { "150hPa" };
        let lock = if ctrl.tour_disabled || ctrl.pinned_level.is_some() {
            "LOCK"
        } else {
            "ASCENT"
        };
        right(buf, row(r, 1), &format!(" TOP {ceil} / {lock} "), fg(TEAL));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snd: &Sounding,
    idx: usize,
    ctrl: SoundingCtrl,
) {
    let wide = r.width >= 100 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, snd, idx, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_sounding_rail(buf, rail, snd, idx, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 92 {
        " A/D View / W/S Level / F Station-Ceiling / T Lock / Drag 3D Spiral / +/- Zoom | RAOB"
    } else {
        " A/D View / W/S Level / F Stn / T Lock"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_sounding_rail(buf: &mut Buffer, r: Rect, snd: &Sounding, idx: usize, ctrl: SoundingCtrl) {
    let lv = snd.levels[idx];
    write(
        buf,
        row(r, 0),
        &format!(" {} SOUNDING DOSSIER", snd.station),
        bold(TEAL),
    );
    write(
        buf,
        row(r, 1),
        &format!(
            " PRES   {:6.1} hPa ({}m)",
            lv.pres_hpa,
            lv.height_m
                .map_or_else(|| "--".into(), |h| format!("{h:.0}"))
        ),
        bold(MINT),
    );
    let t_line = if lv.qc_removed {
        " TEMP   QC REMOVED (-8888)".into()
    } else {
        format!(
            " TEMP   {} / DEW {}",
            lv.temp_c
                .map_or_else(|| "--".into(), |t| format!("{t:+.1}C")),
            lv.dew_c
                .map_or_else(|| "--".into(), |d| format!("{d:+.1}C"))
        )
    };
    write(
        buf,
        row(r, 2),
        &t_line,
        fg(if lv.qc_removed { CORAL } else { AMBER }),
    );
    write(
        buf,
        row(r, 3),
        &format!(
            " WIND   {} / RH {}",
            lv.wind_ms.map_or_else(
                || "--".into(),
                |s| format!(
                    "{:03.0}@{:.0}kt",
                    lv.wind_dir_deg.unwrap_or(0.0),
                    s * 1.9438
                )
            ),
            lv.rh_pct()
                .map_or_else(|| "--".into(), |rh| format!("{rh:.0}%"))
        ),
        fg(TEAL),
    );
    draw_thermo_summary(buf, r, 5, snd);
    draw_level_ledger(buf, r, 12, snd, idx, ctrl);
}

fn draw_thermo_summary(buf: &mut Buffer, r: Rect, y0: u16, snd: &Sounding) {
    write(buf, row(r, y0), " ATMOSPHERIC DIAGNOSTICS", bold(TEAL));
    let t850 = snd.temp_at_hpa(850.0);
    write(
        buf,
        row(r, y0 + 1),
        &format!(
            " 850hPa {}",
            t850.map_or_else(|| "--".into(), |t| format!("{t:+.1} C"))
        ),
        bold(if t850.is_some_and(|t| t >= 24.0) {
            CORAL
        } else {
            MINT
        }),
    );
    write(
        buf,
        row(r, y0 + 2),
        &format!(
            " FREEZE {}",
            snd.freezing_level_m().map_or_else(
                || "SFC <= 0C".into(),
                |m| format!("{:.2} km ({m:.0}m)", m / 1000.0)
            )
        ),
        fg(TEAL),
    );
    write(
        buf,
        row(r, y0 + 3),
        &format!(
            " TROPO  {}",
            snd.tropopause().map_or_else(
                || "--".into(),
                |(p, h, t)| format!("{p:.0}hPa {:.1}km {t:+.0}C", h / 1000.0)
            )
        ),
        fg(MINT),
    );
    let jet = snd.jet_max().map_or_else(
        || "--".into(),
        |(p, ms, _)| format!("{:.0}kt @ {p:.0}hPa", ms * 1.9438),
    );
    let sh = snd
        .shear_0_6km_ms()
        .map_or_else(|| "--".into(), |s| format!("{s:.0}m/s"));
    write(
        buf,
        row(r, y0 + 4),
        &format!(" JET    {jet} | 6k {sh}"),
        fg(AMBER),
    );
}

fn window_start(active: usize, len: usize, visible: usize) -> usize {
    if visible == 0 || len <= visible {
        return 0;
    }
    active.saturating_sub(visible / 2).min(len - visible)
}

fn format_level_row(lv: SoundingLevel, active: bool) -> (String, ratatui::style::Style) {
    let mark = if active { ">" } else { " " };
    let t = if lv.qc_removed {
        "QC-REM".into()
    } else {
        lv.temp_c
            .map_or_else(|| "    --".into(), |v| format!("{v:+5.1}C"))
    };
    let w = lv
        .wind_ms
        .map_or_else(|| "  --".into(), |v| format!("{:4.0}k", v * 1.9438));
    let alt = lv
        .height_m
        .map_or_else(|| "  -- ".into(), |h| format!("{:4.1}k", h / 1000.0));
    let line = format!(" {mark}{:6.1} {alt} {t} {w}", lv.pres_hpa);
    let sty = if active {
        theme::selected()
    } else if lv.qc_removed {
        fg(CORAL)
    } else {
        fg(MINT)
    };
    (line, sty)
}

fn draw_level_ledger(
    buf: &mut Buffer,
    r: Rect,
    y0: u16,
    snd: &Sounding,
    idx: usize,
    ctrl: SoundingCtrl,
) {
    write(buf, row(r, y0), " PRESSURE LEDGER (F STN/TOP)", bold(TEAL));
    let max_rows = r.height.saturating_sub(y0 + 3) as usize;
    let start = window_start(idx, snd.levels.len(), max_rows);
    for (slot, (i, &lv)) in snd
        .levels
        .iter()
        .enumerate()
        .skip(start)
        .take(max_rows)
        .enumerate()
    {
        let (line, sty) = format_level_row(lv, i == idx);
        write(buf, row(r, y0 + 1 + slot as u16), &line, sty);
    }
    let foot_y = r.height.saturating_sub(1);
    if foot_y > y0 + 1 {
        let mode = if ctrl.tour_disabled || ctrl.pinned_level.is_some() {
            " MODE   LOCKED (T) | F STN/TOP"
        } else {
            " MODE   ASCENT (T LOCK) | F"
        };
        write(buf, row(r, foot_y), mode, fg(TEAL));
    }
}

fn pick_header_pill(col: u16, row_y: u16, r: Rect) -> Option<SoundingClick> {
    if row_y != r.y || r.width < 76 {
        return None;
    }
    let x0 = r.x + 25;
    if (x0..x0 + 15).contains(&col) {
        Some(SoundingClick::View(SoundingView::SkewTHodo))
    } else if (x0 + 16..x0 + 32).contains(&col) {
        Some(SoundingClick::View(SoundingView::WindSpiral3D))
    } else if (x0 + 33..x0 + 49).contains(&col) {
        Some(SoundingClick::View(SoundingView::ThermoProfile))
    } else {
        None
    }
}

fn rail_rel_row(col: u16, row_y: u16, r: Rect) -> Option<(u16, u16)> {
    if r.width < 100 || r.height < 16 {
        return None;
    }
    let rail_x = r.right().saturating_sub(RAIL_W);
    if col < rail_x || row_y < r.y + 2 || row_y + 1 >= r.bottom() {
        return None;
    }
    Some((row_y - (r.y + 2), r.height.saturating_sub(3)))
}

pub(crate) fn pick_click(
    col: u16,
    row_y: u16,
    r: Rect,
    snap: Option<&Snapshot>,
    ctrl: SoundingCtrl,
    tick: u64,
) -> Option<SoundingClick> {
    if let Some(hit) = pick_header_pill(col, row_y, r) {
        return Some(hit);
    }
    let (rel, rail_h) = rail_rel_row(col, row_y, r)?;
    if rel == 0 || rel == 12 {
        return Some(SoundingClick::CycleStation);
    }
    if rel + 1 == rail_h {
        return Some(SoundingClick::ToggleTour);
    }
    let cat = resolved_catalog(snap, ctrl)?;
    let snd = active_sounding(&cat, ctrl)?;
    let max_rows = rail_h.saturating_sub(15) as usize;
    let start = window_start(
        ctrl.resolved_level(snd.levels.len(), tick),
        snd.levels.len(),
        max_rows,
    );
    let slot = rel.checked_sub(13)? as usize;
    (slot < max_rows && start + slot < snd.levels.len())
        .then_some(SoundingClick::Level(start + slot))
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    snd: &Sounding,
    idx: usize,
    ctrl: SoundingCtrl,
) {
    let pal = theme::pal();
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let sig = holo::sig_hash(&[
        0x534E_4447_5633,
        snd.levels.len() as u64,
        idx as u64,
        ctrl.view as u64,
        ctrl.station_idx as u64,
        u64::from(ctrl.stratosphere),
        u64::from(ctrl.heat_dome_ref),
        ctrl.zoom_step as u64,
        pulse_tick,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        u64::from(st.camera.zoom.to_bits()),
        u64::from(holo::palette_hash(pal)),
    ]);
    if !st.ascii
        && !st.reduced_color
        && kitty::render_panel(area, sig, |fb| {
            draw_gpu_canvas(fb, &pal, st, snd, idx, ctrl, pulse_tick);
        })
    {
        holo::register_rect(area);
        overlay_labels(buf, area, st, snd, idx, ctrl);
        return;
    }
    render_text_fallback(buf, area, st, snd, idx);
}

#[allow(clippy::too_many_arguments)]
fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    snd: &Sounding,
    idx: usize,
    ctrl: SoundingCtrl,
    pulse_tick: u64,
) {
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * TAU).sin();
    match ctrl.view {
        SoundingView::SkewTHodo => draw_skewt_hodo(fb, pal, snd, idx, ctrl, pulse),
        SoundingView::WindSpiral3D => draw_wind_spiral_3d(fb, pal, st, snd, idx, ctrl, pulse),
        SoundingView::ThermoProfile => draw_thermo_profile(fb, pal, snd, idx, ctrl, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn pres_top(ctrl: SoundingCtrl) -> f64 {
    if ctrl.stratosphere { 20.0 } else { 150.0 }
}

fn log_p_y(pres_hpa: f64, p_top: f64, sbox: (f32, f32, f32, f32)) -> f32 {
    let (_, y0, _, h) = sbox;
    let hi = 1050.0_f64.ln();
    let lo = p_top.ln();
    let t = ((pres_hpa.clamp(p_top, 1050.0).ln() - lo) / (hi - lo)) as f32;
    y0 + t * h
}

/// Authentic Skew-T coordinate: isotherms tilt 45 degrees upward-right with decreasing pressure.
fn skew_t_xy(temp_c: f64, pres_hpa: f64, p_top: f64, sbox: (f32, f32, f32, f32)) -> (f32, f32) {
    let (x0, y0, w, h) = sbox;
    let y = log_p_y(pres_hpa, p_top, sbox);
    let fy = ((y - y0) / h.max(1.0)) as f64;
    let skew = (1.0 - fy) * 44.0;
    let u = ((temp_c + skew + 40.0) / 86.0) as f32;
    (x0 + u * w, y)
}

fn clip_to_box(p: (f32, f32), sbox: (f32, f32, f32, f32)) -> bool {
    p.0 >= sbox.0 && p.0 <= sbox.0 + sbox.2 && p.1 >= sbox.1 && p.1 <= sbox.1 + sbox.3
}

fn draw_skewt_grid(fb: &mut PixelFb, pal: &Palette, p_top: f64, sbox: (f32, f32, f32, f32)) {
    let (x0, y0, w, h) = sbox;
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    let sec = color_rgb(pal.secondary);
    stage25d::fill_scan_quad(
        fb,
        [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)],
        color_rgb(pal.night_bg),
        155,
    );
    for &p in &[
        1000.0, 925.0, 850.0, 700.0, 500.0, 300.0, 200.0, 100.0, 50.0, 20.0,
    ] {
        if p >= p_top {
            let y = log_p_y(p, p_top, sbox);
            fb.line_aa((x0, y), (x0 + w, y), grid, 0.55, 0.0, 0.50, false);
        }
    }
    for tc in (-90..=50).step_by(10) {
        let a = skew_t_xy(f64::from(tc), 1050.0, p_top, sbox);
        let b = skew_t_xy(f64::from(tc), p_top, p_top, sbox);
        let (col, hw, al) = if tc == 0 {
            (sec, 0.85, 0.72)
        } else {
            (grid, 0.45, 0.30)
        };
        draw_clipped_line(fb, a, b, sbox, col, hw, al);
    }
    draw_dry_adiabats(fb, pal, p_top, sbox);
    for (a, b) in [
        ((x0, y0), (x0 + w, y0)),
        ((x0 + w, y0), (x0 + w, y0 + h)),
        ((x0 + w, y0 + h), (x0, y0 + h)),
        ((x0, y0 + h), (x0, y0)),
    ] {
        fb.line_aa(a, b, edge, 0.70, 0.0, 0.74, false);
    }
}

fn draw_dry_adiabats(fb: &mut PixelFb, pal: &Palette, p_top: f64, sbox: (f32, f32, f32, f32)) {
    let ink = color_rgb(pal.muted);
    for theta_k in (260..=400).step_by(20) {
        let mut prev: Option<(f32, f32)> = None;
        for step in 0..=24 {
            let frac = step as f64 / 24.0;
            let p = (p_top.ln() + frac * (1050.0_f64.ln() - p_top.ln())).exp();
            let tc = f64::from(theta_k) * (p / 1000.0).powf(0.286) - 273.15;
            let pt = skew_t_xy(tc, p, p_top, sbox);
            if let Some(a) = prev
                && clip_to_box(a, sbox)
                && clip_to_box(pt, sbox)
            {
                fb.line_aa(a, pt, ink, 0.45, 0.0, 0.24, false);
            }
            prev = Some(pt);
        }
    }
}

fn draw_clipped_line(
    fb: &mut PixelFb,
    a: (f32, f32),
    b: (f32, f32),
    sbox: (f32, f32, f32, f32),
    col: [u8; 3],
    hw: f32,
    alpha: f32,
) {
    let mut prev: Option<(f32, f32)> = None;
    for k in 0..=20 {
        let t = k as f32 / 20.0;
        let pt = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
        if clip_to_box(pt, sbox) {
            if let Some(p) = prev {
                fb.line_aa(p, pt, col, hw, 0.0, alpha, false);
            }
            prev = Some(pt);
        } else {
            prev = None;
        }
    }
}

fn draw_skewt_curves(
    fb: &mut PixelFb,
    pal: &Palette,
    snd: &Sounding,
    p_top: f64,
    sbox: (f32, f32, f32, f32),
) {
    draw_skewt_qc_and_compare(fb, pal, snd, p_top, sbox);
    let (warn, alert, pri) = (
        color_rgb(pal.warn),
        color_rgb(pal.alert),
        color_rgb(pal.primary),
    );
    let mut prev_t: Option<(f32, f32)> = None;
    let mut prev_d: Option<(f32, f32)> = None;
    for lv in snd.levels.iter().filter(|l| l.pres_hpa >= p_top) {
        let cur_t = lv
            .temp_c
            .map(|t| skew_t_xy(t, lv.pres_hpa, p_top, sbox))
            .filter(|&p| clip_to_box(p, sbox));
        let cur_d = lv
            .dew_c
            .map(|d| skew_t_xy(d, lv.pres_hpa, p_top, sbox))
            .filter(|&p| clip_to_box(p, sbox));
        if let (Some(pt0), Some(pt1), Some(pd0), Some(pd1)) = (prev_t, cur_t, prev_d, cur_d) {
            stage25d::fill_scan_quad(fb, [pd0, pt0, pt1, pd1], pri, 28);
        }
        if let (Some(a), Some(b)) = (prev_t, cur_t) {
            let ink = if lv.temp_c.is_some_and(|t| t >= 22.0) {
                alert
            } else {
                warn
            };
            fb.line_aa(a, b, ink, 1.15, 2.4, 0.94, true);
        }
        if let (Some(a), Some(b)) = (prev_d, cur_d) {
            fb.line_aa(a, b, pri, 1.05, 2.2, 0.90, true);
        }
        prev_t = cur_t;
        prev_d = cur_d;
    }
}

fn draw_skewt_qc_and_compare(
    fb: &mut PixelFb,
    pal: &Palette,
    snd: &Sounding,
    p_top: f64,
    sbox: (f32, f32, f32, f32),
) {
    let (x0, _, w, _) = sbox;
    let alert = color_rgb(pal.alert);
    for lv in snd
        .levels
        .iter()
        .filter(|l| l.qc_removed && l.pres_hpa >= p_top)
    {
        let y = log_p_y(lv.pres_hpa, p_top, sbox);
        stage25d::fill_scan_quad(
            fb,
            [
                (x0, y - 2.0),
                (x0 + w, y - 2.0),
                (x0 + w, y + 2.0),
                (x0, y + 2.0),
            ],
            alert,
            34,
        );
    }
    let mut prev_c: Option<(f32, f32)> = None;
    for (i, lv) in snd.compare_levels.iter().enumerate() {
        let Some(t) = lv.temp_c.filter(|_| lv.pres_hpa >= p_top) else {
            prev_c = None;
            continue;
        };
        let pt = skew_t_xy(t, lv.pres_hpa, p_top, sbox);
        if let Some(a) = prev_c
            && i.is_multiple_of(2)
            && clip_to_box(a, sbox)
            && clip_to_box(pt, sbox)
        {
            fb.line_aa(a, pt, color_rgb(pal.muted), 0.75, 0.8, 0.56, true);
        }
        prev_c = Some(pt);
    }
}

fn draw_hodograph_static(
    fb: &mut PixelFb,
    pal: &Palette,
    snd: &Sounding,
    center: (f32, f32),
    rad: f32,
) {
    let (cx, cy) = center;
    let edge = color_rgb(pal.secondary);
    let grid = color_rgb(pal.grid);
    let pri = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    stage25d::draw_arc_band(fb, center, rad * 0.95, rad * 1.10, 0.0, TAU, edge, 0.34);
    for k in 0..24 {
        let a = TAU * k as f32 / 24.0;
        let inner = if k % 6 == 0 { 0.85 } else { 0.93 };
        fb.line_aa(
            (cx + rad * inner * a.cos(), cy + rad * inner * a.sin()),
            (cx + rad * 1.04 * a.cos(), cy + rad * 1.04 * a.sin()),
            edge,
            0.6,
            1.0,
            0.62,
            true,
        );
    }
    for f in [0.25f32, 0.50, 0.75, 0.95] {
        fb.ring_aa(
            cx,
            cy,
            rad * f,
            if f > 0.9 { edge } else { grid },
            0.6,
            1.4,
            0.50,
            true,
        );
    }
    fb.line_aa(
        (cx - rad * 0.94, cy),
        (cx + rad * 0.94, cy),
        grid,
        0.5,
        0.0,
        0.45,
        false,
    );
    fb.line_aa(
        (cx, cy - rad * 0.94),
        (cx, cy + rad * 0.94),
        grid,
        0.5,
        0.0,
        0.45,
        false,
    );
    let max_ms = snd.jet_max().map_or(35.0, |(_, s, _)| s.max(25.0)) * 1.15;
    let mut prev: Option<(f32, f32)> = None;
    for lv in &snd.levels {
        let Some((u, v)) = lv.wind_uv() else {
            prev = None;
            continue;
        };
        let px = cx + (u / max_ms).clamp(-0.95, 0.95) as f32 * rad * 0.90;
        let py = cy - (v / max_ms).clamp(-0.95, 0.95) as f32 * rad * 0.90;
        let t_alt = ((1000.0 - lv.pres_hpa) / 900.0).clamp(0.0, 1.0) as f32;
        let col = stage25d::lerp_rgb(pri, warn, t_alt);
        if let Some(a) = prev {
            fb.line_aa(a, (px, py), col, 0.95, 2.0, 0.86, true);
        }
        prev = Some((px, py));
    }
}

fn draw_wind_barb(fb: &mut PixelFb, ox: f32, oy: f32, dir_deg: f64, knots: f64, col: [u8; 3]) {
    let rad = dir_deg.to_radians() as f32;
    let dx = rad.sin();
    let dy = -rad.cos();
    let (px, py) = (-dy, dx);
    let len = 18.0_f32;
    let tip = (ox + dx * len, oy + dy * len);
    fb.line_aa((ox, oy), tip, col, 0.75, 1.4, 0.88, true);
    let mut rem = ((knots / 5.0).round() as i32) * 5;
    let mut pos = len;
    while rem >= 50 && pos > 4.0 {
        let p0 = (ox + dx * pos, oy + dy * pos);
        let p1 = (ox + dx * (pos - 4.5), oy + dy * (pos - 4.5));
        let p2 = (p0.0 + px * 7.5, p0.1 + py * 7.5);
        stage25d::fill_scan_quad(fb, [p0, p2, p1, p1], col, 210);
        pos -= 5.5;
        rem -= 50;
    }
    while rem >= 10 && pos > 3.0 {
        let base = (ox + dx * pos, oy + dy * pos);
        let end = (base.0 + px * 7.2 + dx * 1.4, base.1 + py * 7.2 + dy * 1.4);
        fb.line_aa(base, end, col, 0.70, 1.2, 0.88, true);
        pos -= 3.2;
        rem -= 10;
    }
    if rem >= 5 && pos > 2.0 {
        let base = (ox + dx * pos, oy + dy * pos);
        let end = (base.0 + px * 4.0 + dx * 0.8, base.1 + py * 4.0 + dy * 0.8);
        fb.line_aa(base, end, col, 0.65, 1.0, 0.85, true);
    }
}

fn draw_wind_barb_staff(
    fb: &mut PixelFb,
    pal: &Palette,
    snd: &Sounding,
    staff_x: f32,
    p_top: f64,
    sbox: (f32, f32, f32, f32),
) {
    let sec = color_rgb(pal.secondary);
    let pri = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    fb.line_aa(
        (staff_x, sbox.1),
        (staff_x, sbox.1 + sbox.3),
        color_rgb(pal.edge),
        0.60,
        0.0,
        0.55,
        false,
    );
    let mut last_y = -100.0_f32;
    for lv in snd.levels.iter().filter(|l| l.pres_hpa >= p_top) {
        let (Some(dir), Some(ms)) = (lv.wind_dir_deg, lv.wind_ms) else {
            continue;
        };
        let y = log_p_y(lv.pres_hpa, p_top, sbox);
        if (y - last_y).abs() < 24.0 {
            continue;
        }
        let kt = ms * 1.9438;
        let col = if kt >= 35.0 {
            warn
        } else if kt >= 15.0 {
            pri
        } else {
            sec
        };
        draw_wind_barb(fb, staff_x, y, dir, kt, col);
        last_y = y;
    }
}

fn draw_skewt_hodo(
    fb: &mut PixelFb,
    pal: &Palette,
    snd: &Sounding,
    idx: usize,
    ctrl: SoundingCtrl,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let sbox = (w * 0.055, h * 0.08, w * 0.505, h * 0.82);
    let staff_x = w * 0.598;
    let hodo_c = (w * 0.812, h * 0.49);
    let hodo_r = (w * 0.155).min(h * 0.35).max(20.0);
    let p_top = pres_top(ctrl);
    let key = BackdropKey {
        tag: 429,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            1,
            snd.levels.len() as u64,
            ctrl.station_idx as u64,
            u64::from(ctrl.stratosphere),
            u64::from(ctrl.heat_dome_ref),
        ]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_skewt_grid(fb, pal, p_top, sbox);
        draw_skewt_curves(fb, pal, snd, p_top, sbox);
        draw_wind_barb_staff(fb, pal, snd, staff_x, p_top, sbox);
        draw_hodograph_static(fb, pal, snd, hodo_c, hodo_r);
    });
    let lv = snd.levels[idx];
    let hi = color_rgb(pal.kernel);
    if lv.pres_hpa >= p_top {
        let y = log_p_y(lv.pres_hpa, p_top, sbox);
        fb.line_aa(
            (sbox.0, y),
            (sbox.0 + sbox.2, y),
            color_rgb(pal.reticle),
            0.75,
            2.2,
            0.80,
            true,
        );
        if let Some(t) = lv.temp_c {
            let pt = skew_t_xy(t, lv.pres_hpa, p_top, sbox);
            if clip_to_box(pt, sbox) {
                fb.ring_aa(pt.0, pt.1, 6.0 + 2.5 * pulse, hi, 0.9, 2.4, 0.94, true);
                fb.dot_glow(pt.0, pt.1, hi, 2.4, 6.0, 0.96, true);
            }
        }
    }
    if let Some((u, v)) = lv.wind_uv() {
        let max_ms = snd.jet_max().map_or(35.0, |(_, s, _)| s.max(25.0)) * 1.15;
        let px = hodo_c.0 + (u / max_ms).clamp(-0.95, 0.95) as f32 * hodo_r * 0.90;
        let py = hodo_c.1 - (v / max_ms).clamp(-0.95, 0.95) as f32 * hodo_r * 0.90;
        fb.line_aa(hodo_c, (px, py), hi, 0.95, 2.2, 0.90, true);
        fb.ring_aa(px, py, 6.0 + 2.5 * pulse, hi, 0.9, 2.4, 0.94, true);
        fb.dot_glow(px, py, hi, 2.4, 6.0, 0.96, true);
    }
}

fn spiral_stage(st: &SceneState, ctrl: SoundingCtrl, w: f32, h: f32) -> StageBox25 {
    let yaw = -0.48 + st.camera.yaw_off;
    let pitch = (0.40 + st.camera.pitch_off * 0.6).clamp(-0.5, 1.25);
    let bounds = Box3D::new(-0.94, 0.94, -0.88, 0.88, -0.94, 0.94);
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 2.0);
    let margin = (14.0 / zoom).clamp(6.0, 26.0);
    StageBox25::fit(yaw, pitch, 5.0, bounds, [margin; 4], w, h)
}

fn spiral_pt(lv: SoundingLevel, max_ms: f64, p_top: f64) -> Option<(f32, f32, f32)> {
    let (u, v) = lv.wind_uv()?;
    let wx = (u / max_ms).clamp(-0.92, 0.92) as f32;
    let wz = (-v / max_ms).clamp(-0.92, 0.92) as f32;
    let t_alt = ((1050.0_f64.ln() - lv.pres_hpa.clamp(p_top, 1050.0).ln())
        / (1050.0_f64.ln() - p_top.ln())) as f32;
    Some((wx, -0.80 + t_alt * 1.60, wz))
}

fn draw_wind_spiral_3d(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    snd: &Sounding,
    idx: usize,
    ctrl: SoundingCtrl,
    pulse: f32,
) {
    let stage = spiral_stage(st, ctrl, fb.w as f32, fb.h as f32);
    let p_top = pres_top(ctrl);
    let max_ms = snd.jet_max().map_or(35.0, |(_, s, _)| s.max(25.0)) * 1.15;
    let key = BackdropKey {
        tag: 429,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            2,
            snd.levels.len() as u64,
            ctrl.station_idx as u64,
            u64::from(ctrl.stratosphere),
            u64::from(ctrl.heat_dome_ref),
            ctrl.zoom_step as u64,
            u64::from(st.camera.yaw_off.to_bits()),
            u64::from(st.camera.pitch_off.to_bits()),
            u64::from(st.camera.zoom.to_bits()),
        ]),
    };
    cache::get_or_render(fb, key, true, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_spiral_static(fb, pal, &stage, snd, max_ms, p_top);
    });
    if let Some(p3) = spiral_pt(snd.levels[idx], max_ms, p_top) {
        let hi = color_rgb(pal.kernel);
        stage25d::draw_drop_pillar(fb, &stage, p3, -0.82, hi, 0.80);
        stage25d::draw_plane_ring(
            fb,
            &stage,
            (0.0, p3.1, 0.0),
            p3.0.hypot(p3.2).max(0.10),
            p3.0.hypot(p3.2).max(0.10),
            color_rgb(pal.primary),
            0.60,
            0.55,
            2,
        );
        let pt = stage.pt(p3).0;
        fb.ring_aa(pt.0, pt.1, 7.5 + 3.0 * pulse, hi, 0.9, 2.6, 0.94, true);
        fb.dot_glow(pt.0, pt.1, hi, 2.8, 7.5, 0.96, true);
    }
}

fn draw_spiral_static(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    snd: &Sounding,
    max_ms: f64,
    p_top: f64,
) {
    let grid = color_rgb(pal.grid);
    let sec = color_rgb(pal.secondary);
    let pri = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    stage25d::draw_floor_grid(
        fb,
        stage,
        (-0.95, 0.95),
        (-0.95, 0.95),
        -0.82,
        6,
        6,
        grid,
        0.68,
    );
    for (wy, alpha, dash) in [
        (-0.82f32, 0.62, 3),
        (-0.28, 0.36, 4),
        (0.28, 0.36, 4),
        (0.82, 0.50, 3),
    ] {
        stage25d::draw_plane_ring(
            fb,
            stage,
            (0.0, wy, 0.0),
            0.88,
            0.88,
            sec,
            0.60,
            alpha,
            dash,
        );
    }
    let bot = stage.pt((0.0, -0.82, 0.0)).0;
    let top = stage.pt((0.0, 0.86, 0.0)).0;
    fb.line_aa(bot, top, sec, 0.70, 1.4, 0.62, true);
    let mut prev_h: Option<(f32, f32)> = None;
    let mut prev_s: Option<(f32, f32)> = None;
    for &lv in &snd.levels {
        if lv.pres_hpa < p_top {
            continue;
        }
        let Some(p3) = spiral_pt(lv, max_ms, p_top) else {
            prev_h = None;
            prev_s = None;
            continue;
        };
        let cur_h = stage.pt(p3).0;
        let cur_s = stage.pt((p3.0, -0.82, p3.2)).0;
        let t_alt = ((p3.1 + 0.80) / 1.60).clamp(0.0, 1.0);
        let col = stage25d::lerp_rgb(pri, warn, t_alt);
        if let Some(a) = prev_s {
            fb.line_aa(a, cur_s, sec, 0.70, 1.0, 0.62, true);
        }
        if let Some(a) = prev_h {
            fb.line_aa(a, cur_h, col, 1.05, 2.2, 0.90, true);
        }
        prev_h = Some(cur_h);
        prev_s = Some(cur_s);
    }
}

fn draw_thermo_profile(
    fb: &mut PixelFb,
    pal: &Palette,
    snd: &Sounding,
    idx: usize,
    ctrl: SoundingCtrl,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let lbox = (w * 0.055, h * 0.09, w * 0.46, h * 0.80);
    let rbox = (w * 0.555, h * 0.09, w * 0.41, h * 0.80);
    let p_top = pres_top(ctrl);
    let key = BackdropKey {
        tag: 429,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            3,
            snd.levels.len() as u64,
            ctrl.station_idx as u64,
            u64::from(ctrl.stratosphere),
            u64::from(ctrl.heat_dome_ref),
        ]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_thermo_static(fb, pal, snd, lbox, rbox, p_top);
    });
    let lv = snd.levels[idx];
    if lv.pres_hpa >= p_top {
        let y = log_p_y(lv.pres_hpa, p_top, lbox);
        let ret = color_rgb(pal.reticle);
        let hi = color_rgb(pal.kernel);
        fb.line_aa(
            (lbox.0, y),
            (lbox.0 + lbox.2, y),
            ret,
            0.70,
            2.0,
            0.80,
            true,
        );
        fb.line_aa(
            (rbox.0, y),
            (rbox.0 + rbox.2, y),
            ret,
            0.70,
            2.0,
            0.80,
            true,
        );
        if let Some(t) = lv.temp_c {
            let x = lbox.0 + ((t + 85.0) / 125.0).clamp(0.0, 1.0) as f32 * lbox.2;
            fb.ring_aa(x, y, 5.5 + 2.5 * pulse, hi, 0.85, 2.2, 0.94, true);
        }
        if let Some(ms) = lv.wind_ms {
            let max_ms = snd.jet_max().map_or(40.0, |(_, s, _)| s.max(25.0)) * 1.15;
            let x = rbox.0 + (ms / max_ms).clamp(0.0, 1.0) as f32 * rbox.2;
            fb.ring_aa(x, y, 5.5 + 2.5 * pulse, hi, 0.85, 2.2, 0.94, true);
        }
    }
}

fn draw_box_frame(fb: &mut PixelFb, pal: &Palette, b: (f32, f32, f32, f32)) {
    let (x0, y0, w, h) = b;
    stage25d::fill_scan_quad(
        fb,
        [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)],
        color_rgb(pal.night_bg),
        155,
    );
    let edge = color_rgb(pal.edge);
    for (p, q) in [
        ((x0, y0), (x0 + w, y0)),
        ((x0 + w, y0), (x0 + w, y0 + h)),
        ((x0 + w, y0 + h), (x0, y0 + h)),
        ((x0, y0 + h), (x0, y0)),
    ] {
        fb.line_aa(p, q, edge, 0.65, 0.0, 0.72, false);
    }
}

fn draw_thermo_static(
    fb: &mut PixelFb,
    pal: &Palette,
    snd: &Sounding,
    lbox: (f32, f32, f32, f32),
    rbox: (f32, f32, f32, f32),
    p_top: f64,
) {
    draw_thermo_grid(fb, pal, lbox, rbox, p_top);
    let (warn, pri, sec) = (
        color_rgb(pal.warn),
        color_rgb(pal.primary),
        color_rgb(pal.secondary),
    );
    let max_ms = snd.jet_max().map_or(40.0, |(_, s, _)| s.max(25.0)) * 1.15;
    let mut prev_t: Option<(f32, f32)> = None;
    let mut prev_d: Option<(f32, f32)> = None;
    let mut prev_w: Option<(f32, f32)> = None;
    for lv in snd.levels.iter().filter(|l| l.pres_hpa >= p_top) {
        let y = log_p_y(lv.pres_hpa, p_top, lbox);
        prev_t = step_thermo_temp(fb, lbox, y, lv.temp_c, prev_t, warn, 1.1);
        prev_d = step_thermo_temp(fb, lbox, y, lv.dew_c, prev_d, pri, 0.95);
        prev_w = step_thermo_wind(fb, rbox, y, lv.wind_ms, max_ms, prev_w, sec);
    }
}

fn draw_thermo_grid(
    fb: &mut PixelFb,
    pal: &Palette,
    lbox: (f32, f32, f32, f32),
    rbox: (f32, f32, f32, f32),
    p_top: f64,
) {
    draw_box_frame(fb, pal, lbox);
    draw_box_frame(fb, pal, rbox);
    let grid = color_rgb(pal.grid);
    for &p in &[1000.0, 850.0, 700.0, 500.0, 300.0, 200.0, 100.0, 50.0] {
        if p >= p_top {
            let y = log_p_y(p, p_top, lbox);
            fb.line_aa(
                (lbox.0, y),
                (lbox.0 + lbox.2, y),
                grid,
                0.5,
                0.0,
                0.45,
                false,
            );
            fb.line_aa(
                (rbox.0, y),
                (rbox.0 + rbox.2, y),
                grid,
                0.5,
                0.0,
                0.45,
                false,
            );
        }
    }
    let zero_x = lbox.0 + (85.0 / 125.0) * lbox.2;
    fb.line_aa(
        (zero_x, lbox.1),
        (zero_x, lbox.1 + lbox.3),
        color_rgb(pal.secondary),
        0.75,
        0.0,
        0.62,
        false,
    );
}

fn step_thermo_temp(
    fb: &mut PixelFb,
    lbox: (f32, f32, f32, f32),
    y: f32,
    val: Option<f64>,
    prev: Option<(f32, f32)>,
    ink: [u8; 3],
    hw: f32,
) -> Option<(f32, f32)> {
    let v = val?;
    let pt = (
        lbox.0 + ((v + 85.0) / 125.0).clamp(0.0, 1.0) as f32 * lbox.2,
        y,
    );
    if let Some(a) = prev {
        fb.line_aa(a, pt, ink, hw, 2.0, 0.92, true);
    }
    Some(pt)
}

fn step_thermo_wind(
    fb: &mut PixelFb,
    rbox: (f32, f32, f32, f32),
    y: f32,
    ms: Option<f64>,
    max_ms: f64,
    prev: Option<(f32, f32)>,
    sec: [u8; 3],
) -> Option<(f32, f32)> {
    let ms = ms?;
    let pt = (rbox.0 + (ms / max_ms).clamp(0.0, 1.0) as f32 * rbox.2, y);
    if let Some(a) = prev {
        stage25d::fill_scan_quad(fb, [(rbox.0, a.1), a, pt, (rbox.0, y)], sec, 40);
        fb.line_aa(a, pt, sec, 1.05, 2.2, 0.92, true);
    }
    Some(pt)
}

fn put_lbl(buf: &mut Buffer, area: Rect, rx: f32, ry: f32, text: &str, sty: ratatui::style::Style) {
    let x = area.x + (rx.round().max(1.0) as u16).min(area.width.saturating_sub(2));
    let y = area.y + (ry.round().max(0.0) as u16).min(area.height.saturating_sub(1));
    let max_w = area.right().saturating_sub(x);
    if max_w >= 3 {
        write(buf, Rect::new(x, y, max_w, 1), text, sty);
    }
}

fn overlay_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    snd: &Sounding,
    idx: usize,
    ctrl: SoundingCtrl,
) {
    if area.width < 36 || area.height < 12 {
        return;
    }
    match ctrl.view {
        SoundingView::SkewTHodo => overlay_skewt_labels(buf, area, snd, ctrl),
        SoundingView::WindSpiral3D => overlay_spiral_labels(buf, area, st, snd, idx, ctrl),
        SoundingView::ThermoProfile => overlay_thermo_labels(buf, area, snd, ctrl),
    }
}

fn overlay_skewt_labels(buf: &mut Buffer, area: Rect, snd: &Sounding, ctrl: SoundingCtrl) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let sbox = (aw * 0.055, ah * 0.08, aw * 0.505, ah * 0.82);
    let p_top = pres_top(ctrl);
    put_lbl(
        buf,
        area,
        aw * 0.055,
        ah * 0.04,
        "SKEW-T / LOG-P (T AMBER | Td MINT | 0C TEAL)",
        bold(TEAL),
    );
    put_lbl(buf, area, aw * 0.578, ah * 0.04, "BARBS", fg(MUTED));
    for &p in &[1000.0, 850.0, 700.0, 500.0, 300.0, 200.0, 100.0, 50.0] {
        if p >= p_top {
            let y = log_p_y(p, p_top, sbox);
            put_lbl(buf, area, 1.0, y, &format!("{p:4.0}"), fg(MUTED));
        }
    }
    for tc in [-30, -10, 0, 10, 20, 30] {
        let (x, _) = skew_t_xy(f64::from(tc), 1050.0, p_top, sbox);
        if x > sbox.0 + 1.0 && x + 4.0 < sbox.0 + sbox.2 {
            put_lbl(
                buf,
                area,
                x - 1.0,
                sbox.1 + sbox.3 + 0.5,
                &format!("{tc:+}C"),
                fg(if tc == 0 { TEAL } else { MUTED }),
            );
        }
    }
    let max_ms = snd.jet_max().map_or(35.0, |(_, s, _)| s.max(25.0)) * 1.15;
    put_lbl(
        buf,
        area,
        aw * 0.67,
        ah * 0.04,
        &format!("WIND HODOGRAPH (MAX {max_ms:.0} m/s)"),
        bold(MINT),
    );
    put_lbl(buf, area, aw * 0.808, ah * 0.12, "N", fg(TEAL));
    put_lbl(buf, area, aw * 0.808, ah * 0.86, "S", fg(MUTED));
    put_lbl(buf, area, aw * 0.642, ah * 0.49, "W", fg(MUTED));
    put_lbl(buf, area, aw * 0.972, ah * 0.49, "E", fg(TEAL));
}

fn overlay_spiral_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    snd: &Sounding,
    idx: usize,
    ctrl: SoundingCtrl,
) {
    let caps = kitty::runtime_caps();
    let (cw, ch) = (f32::from(caps.cell_w.max(1)), f32::from(caps.cell_h.max(1)));
    let stage = spiral_stage(
        st,
        ctrl,
        f32::from(area.width) * cw,
        f32::from(area.height) * ch,
    );
    put_lbl(
        buf,
        area,
        2.0,
        1.0,
        "3D ATMOSPHERIC WIND SHEAR SPIRAL | DRAG TO ORBIT",
        bold(TEAL),
    );
    let top = stage.pt((0.0, 0.88, 0.0)).0;
    put_lbl(
        buf,
        area,
        top.0 / cw + 1.0,
        top.1 / ch,
        "+ALT (hPa)",
        bold(TEAL),
    );
    for (wy, lbl) in [(-0.28f32, "700hPa"), (0.28, "400hPa"), (0.82, "150hPa")] {
        let p = stage.pt((0.90, wy, 0.0)).0;
        put_lbl(buf, area, p.0 / cw + 0.6, p.1 / ch, lbl, fg(MUTED));
    }
    for (pt3, card) in [((0.0, -0.82, -1.04), "N"), ((1.04, -0.82, 0.0), "E")] {
        let p = stage.pt(pt3).0;
        put_lbl(buf, area, p.0 / cw, p.1 / ch, card, fg(TEAL));
    }
    let p_top = pres_top(ctrl);
    let max_ms = snd.jet_max().map_or(35.0, |(_, s, _)| s.max(25.0)) * 1.15;
    if let Some(p3) = spiral_pt(snd.levels[idx], max_ms, p_top) {
        let pt = stage.pt(p3).0;
        let lv = snd.levels[idx];
        let tag = format!(
            "{:.0}hPa {:.0}kt",
            lv.pres_hpa,
            lv.wind_ms.unwrap_or(0.0) * 1.9438
        );
        put_lbl(
            buf,
            area,
            pt.0 / cw + 1.6,
            pt.1 / ch - 0.5,
            &tag,
            bold(MINT),
        );
    }
}

fn overlay_thermo_labels(buf: &mut Buffer, area: Rect, snd: &Sounding, ctrl: SoundingCtrl) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let lbox = (aw * 0.055, ah * 0.09, aw * 0.46, ah * 0.80);
    let p_top = pres_top(ctrl);
    put_lbl(
        buf,
        area,
        aw * 0.055,
        ah * 0.045,
        "TEMPERATURE (AMBER) & DEWPOINT (MINT) C",
        bold(AMBER),
    );
    let max_ms = snd.jet_max().map_or(40.0, |(_, s, _)| s.max(25.0)) * 1.15;
    put_lbl(
        buf,
        area,
        aw * 0.555,
        ah * 0.045,
        &format!("JET STREAM WIND SPEED (0..{max_ms:.0} m/s)"),
        bold(TEAL),
    );
    for &p in &[1000.0, 850.0, 700.0, 500.0, 300.0, 200.0, 100.0] {
        if p >= p_top {
            let y = log_p_y(p, p_top, lbox);
            put_lbl(buf, area, 1.0, y, &format!("{p:4.0}"), fg(MUTED));
        }
    }
    put_lbl(buf, area, aw * 0.055, ah * 0.915, "-85C", fg(MUTED));
    put_lbl(buf, area, aw * 0.355, ah * 0.915, "0C", fg(TEAL));
    put_lbl(buf, area, aw * 0.475, ah * 0.915, "+40C", fg(AMBER));
    put_lbl(buf, area, aw * 0.555, ah * 0.915, "0 m/s", fg(MUTED));
    put_lbl(
        buf,
        area,
        aw * 0.90,
        ah * 0.915,
        &format!("{max_ms:.0}m/s"),
        fg(TEAL),
    );
}

fn render_text_fallback(buf: &mut Buffer, area: Rect, st: &SceneState, snd: &Sounding, idx: usize) {
    if area.height < 4 || area.width < 20 {
        return;
    }
    let ch = if st.ascii { '*' } else { '•' };
    let lv = snd.levels[idx];
    write(
        buf,
        row(area, 1),
        &format!(" {ch} {} {} ({})", snd.station, snd.name, snd.valid_utc),
        bold(MINT),
    );
    write(
        buf,
        row(area, 2),
        &format!(
            " PRES {:.1} hPa | TEMP {:?} | WIND {:?}",
            lv.pres_hpa, lv.temp_c, lv.wind_ms
        ),
        fg(TEAL),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_sounding_views_without_panic() {
        let mut snap = Snapshot::default();
        crate::providers::demo_sounding(&mut snap);
        let mut map = BTreeMap::new();
        map.insert("sounding".to_string(), snap);
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let cat = map["sounding"].sounding.as_deref().unwrap();
        let snd = &cat.soundings[0];
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 32));
        render(&mut buf, Rect::new(0, 0, 120, 32), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let pal = theme::pal();
        for view in [
            SoundingView::SkewTHodo,
            SoundingView::WindSpiral3D,
            SoundingView::ThermoProfile,
        ] {
            let ctrl = SoundingCtrl {
                view,
                ..SoundingCtrl::default()
            };
            draw_gpu_canvas(&mut fb, &pal, &st, snd, 15, ctrl, 15);
            assert!(
                fb.rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[0] > 40 || p[1] > 40)
            );
        }
    }
}
