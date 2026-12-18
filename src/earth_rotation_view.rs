//! HOLOCORE v3 USNO/IERS Bulletin A Earth Rotation & Polar Wobble Console:
//! machined 96-segment polar-motion gimbal (`X, Y` in milliarcseconds),
//! interactive 3D space-time Chandler wobble helix, and synchronized
//! `UT1-UTC` & Excess Length-of-Day (`LOD`) atomic-clock chambers.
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
    providers::{EarthRotationDay, EarthRotationStatus},
    scenes::SceneState,
    theme::{self, AMBER, BAR, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{EarthRotCtrl, EarthRotView, EarthRotWindow},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::TAU;

const RAIL_W: u16 = 34;
const ARCSEC_TO_METERS: f64 = 30.887;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EarthRotClick {
    View(EarthRotView),
    DayMjd(u32),
    CycleWindow,
    ToggleTour,
}

pub(crate) fn window_slice(days: &[EarthRotationDay], win: EarthRotWindow) -> &[EarthRotationDay] {
    if days.is_empty() {
        return days;
    }
    match win {
        EarthRotWindow::FullFile => days,
        EarthRotWindow::IersOnly => {
            let end = days
                .iter()
                .rposition(|d| {
                    d.rotation
                        .is_some_and(|r| r.status == EarthRotationStatus::Iers)
                })
                .map_or(days.len(), |i| i + 1);
            &days[..end]
        }
        EarthRotWindow::RecentForecast => {
            let last_iers = days
                .iter()
                .rposition(|d| {
                    d.rotation
                        .is_some_and(|r| r.status == EarthRotationStatus::Iers)
                })
                .unwrap_or(days.len().saturating_sub(1));
            let lo = last_iers.saturating_sub(60);
            let hi = (last_iers + 45).min(days.len());
            &days[lo..hi]
        }
    }
}

fn rot_ctrl(st: &SceneState) -> EarthRotCtrl {
    st.tracking.map(|t| t.earth_rot).unwrap_or_default()
}

fn format_mjd_date(day: &EarthRotationDay) -> String {
    day.unix_midnight()
        .and_then(|u| i64::try_from(u).ok())
        .and_then(|t| sgp4::chrono::DateTime::from_timestamp(t, 0))
        .map_or_else(
            || format!("MJD {}", day.mjd),
            |d| d.format("%Y-%m-%d").to_string(),
        )
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

fn is_pred(day: &EarthRotationDay) -> bool {
    day.rotation
        .is_some_and(|r| r.status == EarthRotationStatus::Prediction)
        || day
            .polar
            .is_some_and(|p| p.status == EarthRotationStatus::Prediction)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let snap = st.snapshots.get("earth_rotation");
    let ctrl = rot_ctrl(st);
    let raw = snap.and_then(|s| s.earth_rotation.as_deref());
    draw_header(buf, r, st, snap, raw, ctrl);
    let Some(raw) = raw.filter(|d| !d.is_empty()) else {
        let msg = if snap.is_some_and(|s| s.error.is_some()) {
            " USNO/IERS BULLETIN A UNAVAILABLE"
        } else {
            " AWAITING USNO/IERS EARTH ORIENTATION DATA"
        };
        write(buf, row(r, 2), msg, bold(AMBER));
        return;
    };
    let days = window_slice(raw, ctrl.window);
    let idx = ctrl.resolved_index(days, st.tick);
    draw_subbar(buf, r, days, idx, ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, days, idx, ctrl);
}

fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: Option<&Snapshot>,
    raw: Option<&[EarthRotationDay]>,
    ctrl: EarthRotCtrl,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " USNO/IERS / EARTH ROTATION", bold(TEAL));
    if r.width >= 72 {
        let x0 = head.x + 29;
        write(
            buf,
            Rect::new(x0, head.y, 14, 1),
            " GYRO CONSOLE ",
            pill_style(ctrl.view == EarthRotView::GyroConsole),
        );
        write(
            buf,
            Rect::new(x0 + 15, head.y, 10, 1),
            " 3D HELIX ",
            pill_style(ctrl.view == EarthRotView::Helix3D),
        );
        write(
            buf,
            Rect::new(x0 + 26, head.y, 12, 1),
            " SPIN BENCH ",
            pill_style(ctrl.view == EarthRotView::SpinTelemetry),
        );
    }
    draw_status_badge(buf, r, st.demo, snap, raw);
}

fn draw_status_badge(
    buf: &mut Buffer,
    r: Rect,
    demo: bool,
    snap: Option<&Snapshot>,
    raw: Option<&[EarthRotationDay]>,
) {
    let (badge, col) = if raw.is_none() {
        (" [OFFLINE] ", AMBER)
    } else if demo {
        (" [DEMO] USNO ARCHIVE ", AMBER)
    } else if snap.is_some_and(|s| s.error.is_some()) {
        (" [CACHED] IERS A ", AMBER)
    } else {
        (" [LIVE] USNO IERS ", MINT)
    };
    if r.width >= 90 {
        right(buf, row(r, 0), badge, bold(col));
    } else if r.height > 1 {
        write(buf, row(r, 1), badge, bold(col));
    }
}

fn draw_subbar(
    buf: &mut Buffer,
    r: Rect,
    days: &[EarthRotationDay],
    idx: usize,
    ctrl: EarthRotCtrl,
) {
    if r.height < 3 {
        return;
    }
    let d = &days[idx];
    let pred = is_pred(d);
    let pole = d.polar.map_or_else(
        || "POLE --".into(),
        |p| format!("X:{:+.1} Y:{:+.1} mas", p.x_arcsec * 1e3, p.y_arcsec * 1e3),
    );
    let ut1 = d.rotation.map_or_else(
        || "UT1 --".into(),
        |u| format!("UT1-UTC {:+.2}ms", u.ut1_utc_seconds * 1e3),
    );
    let lod = d
        .lod_millis
        .map_or_else(|| "LOD --".into(), |l| format!("LOD {:+.3}ms", l));
    let left = format!(
        " {} (MJD {}) | {pole} | {ut1} | {lod}",
        format_mjd_date(d),
        d.mjd
    );
    write(buf, row(r, 1), &left, bold(if pred { AMBER } else { MINT }));
    if r.width >= 90 {
        let tag = if pred { "PRED" } else { "IERS" };
        let info = format!(" {} / {tag} ", ctrl.window.label());
        right(buf, row(r, 1), &info, fg(TEAL));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    days: &[EarthRotationDay],
    idx: usize,
    ctrl: EarthRotCtrl,
) {
    let wide = r.width >= 98 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, days, idx, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_eop_rail(buf, rail, days, idx, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 90 {
        " A/D View / W/S Day / F Window / T Tour-Lock / Drag 3D Helix / +/- Zoom | SOLID=IERS DASH=PRED"
    } else {
        " A/D View / W/S Day / F Win / T Lock"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_eop_rail(
    buf: &mut Buffer,
    r: Rect,
    days: &[EarthRotationDay],
    idx: usize,
    ctrl: EarthRotCtrl,
) {
    let d = &days[idx];
    let pred = is_pred(d);
    write(buf, row(r, 0), " EARTH ORIENTATION DOSSIER", bold(TEAL));
    write(
        buf,
        row(r, 1),
        &format!(" DATE   {} (MJD {})", format_mjd_date(d), d.mjd),
        bold(if pred { AMBER } else { MINT }),
    );
    let st_lbl = if pred {
        " SOURCE USNO FORECAST (P)"
    } else {
        " SOURCE IERS OBSERVED (I)"
    };
    write(buf, row(r, 2), st_lbl, fg(if pred { AMBER } else { MINT }));
    draw_pole_and_spin_stats(buf, r, d);
    draw_day_ledger(buf, r, days, idx, ctrl);
}

fn draw_pole_and_spin_stats(buf: &mut Buffer, r: Rect, d: &EarthRotationDay) {
    if let Some(p) = d.polar {
        let meters = (p.x_arcsec.hypot(p.y_arcsec)) * ARCSEC_TO_METERS;
        write(
            buf,
            row(r, 3),
            &format!(" POLE X {:+7.2} mas", p.x_arcsec * 1e3),
            fg(TEAL),
        );
        write(
            buf,
            row(r, 4),
            &format!(" POLE Y {:+7.2} mas ({meters:.1}m)", p.y_arcsec * 1e3),
            fg(TEAL),
        );
    } else {
        write(buf, row(r, 3), " POLE   --", fg(MUTED));
    }
    let ut1 = d.rotation.map_or_else(
        || " UT1-UTC --".into(),
        |u| format!(" UT1-UTC {:+7.3} ms", u.ut1_utc_seconds * 1e3),
    );
    write(buf, row(r, 5), &ut1, fg(MINT));
    let (lod_str, lod_col) = match d.lod_millis {
        Some(l) if l < 0.0 => (format!(" LOD    {l:+7.3} ms (FASTER)"), MINT),
        Some(l) => (format!(" LOD    {l:+7.3} ms (SLOWER)"), AMBER),
        None => (" LOD    -- (FORECAST)".into(), MUTED),
    };
    write(buf, row(r, 6), &lod_str, fg(lod_col));
}

fn format_ledger_row(d: &EarthRotationDay, active: bool) -> (String, ratatui::style::Style) {
    let pred = is_pred(d);
    let mark = if active { ">" } else { " " };
    let flag = if pred { "P" } else { "I" };
    let ut1 = d.rotation.map_or_else(
        || "   -- ".into(),
        |u| format!("{:+6.1}", u.ut1_utc_seconds * 1e3),
    );
    let lod = d
        .lod_millis
        .map_or_else(|| "  -- ".into(), |l| format!("{:+5.2}", l));
    let line = format!(" {mark}{flag} {} {ut1} {lod}", format_mjd_date(d));
    let sty = if active {
        theme::selected()
    } else if pred {
        fg(AMBER)
    } else {
        fg(MINT)
    };
    (line, sty)
}

fn draw_day_ledger(
    buf: &mut Buffer,
    r: Rect,
    days: &[EarthRotationDay],
    idx: usize,
    ctrl: EarthRotCtrl,
) {
    write(
        buf,
        row(r, 8),
        &format!(" LEDGER ({} / F WIN)", ctrl.window.label()),
        bold(TEAL),
    );
    let max_rows = r.height.saturating_sub(11) as usize;
    let start = window_start(idx, days.len(), max_rows);
    for (slot, (i, d)) in days
        .iter()
        .enumerate()
        .skip(start)
        .take(max_rows)
        .enumerate()
    {
        let (line, sty) = format_ledger_row(d, i == idx);
        write(buf, row(r, 9 + slot as u16), &line, sty);
    }
    let foot_y = r.height.saturating_sub(1);
    if foot_y > 9 {
        let mode = if ctrl.tour_disabled || ctrl.pinned_mjd.is_some() {
            " MODE   LOCKED (T) | F WIN"
        } else {
            " MODE   SWEEP (T LOCK) | F WIN"
        };
        write(buf, row(r, foot_y), mode, fg(TEAL));
    }
}

fn window_start(active: usize, len: usize, visible: usize) -> usize {
    if visible == 0 || len <= visible {
        return 0;
    }
    active.saturating_sub(visible / 2).min(len - visible)
}

fn pick_header_pill(col: u16, row_y: u16, r: Rect) -> Option<EarthRotClick> {
    if row_y != r.y || r.width < 72 {
        return None;
    }
    let x0 = r.x + 29;
    if (x0..x0 + 14).contains(&col) {
        Some(EarthRotClick::View(EarthRotView::GyroConsole))
    } else if (x0 + 15..x0 + 25).contains(&col) {
        Some(EarthRotClick::View(EarthRotView::Helix3D))
    } else if (x0 + 26..x0 + 38).contains(&col) {
        Some(EarthRotClick::View(EarthRotView::SpinTelemetry))
    } else {
        None
    }
}

fn rail_rel_row(col: u16, row_y: u16, r: Rect) -> Option<(u16, u16)> {
    if r.width < 98 || r.height < 16 {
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
    raw: Option<&[EarthRotationDay]>,
    ctrl: EarthRotCtrl,
    tick: u64,
) -> Option<EarthRotClick> {
    if let Some(hit) = pick_header_pill(col, row_y, r) {
        return Some(hit);
    }
    let (rel, rail_h) = rail_rel_row(col, row_y, r)?;
    if rel == 8 {
        return Some(EarthRotClick::CycleWindow);
    }
    if rel + 1 == rail_h {
        return Some(EarthRotClick::ToggleTour);
    }
    let days = window_slice(raw?, ctrl.window);
    let max_rows = rail_h.saturating_sub(11) as usize;
    let start = window_start(ctrl.resolved_index(days, tick), days.len(), max_rows);
    let slot = rel.checked_sub(9)? as usize;
    (slot < max_rows)
        .then(|| days.get(start + slot))
        .flatten()
        .map(|d| EarthRotClick::DayMjd(d.mjd))
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    days: &[EarthRotationDay],
    idx: usize,
    ctrl: EarthRotCtrl,
) {
    let pal = theme::pal();
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let sig = holo::sig_hash(&[
        0x454F_5052_5633,
        days.len() as u64,
        u64::from(days[idx].mjd),
        ctrl.view as u64,
        ctrl.window as u64,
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
            draw_gpu_canvas(fb, &pal, st, days, idx, ctrl, pulse_tick);
        })
    {
        holo::register_rect(area);
        overlay_labels(buf, area, st, days, idx, ctrl);
        return;
    }
    render_text_fallback(buf, area, st, days, idx);
}

#[allow(clippy::too_many_arguments)]
fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    days: &[EarthRotationDay],
    idx: usize,
    ctrl: EarthRotCtrl,
    pulse_tick: u64,
) {
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * TAU).sin();
    match ctrl.view {
        EarthRotView::GyroConsole => draw_gyro_console(fb, pal, days, idx, pulse),
        EarthRotView::Helix3D => draw_helix_3d(fb, pal, st, days, idx, ctrl, pulse),
        EarthRotView::SpinTelemetry => draw_spin_bench(fb, pal, days, idx, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn polar_bounds(days: &[EarthRotationDay]) -> (f64, f64, f64) {
    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for d in days {
        if let Some(p) = d.polar {
            min_x = min_x.min(p.x_arcsec);
            max_x = max_x.max(p.x_arcsec);
            min_y = min_y.min(p.y_arcsec);
            max_y = max_y.max(p.y_arcsec);
        }
    }
    if !min_x.is_finite() {
        return (0.0, 0.0, 0.25);
    }
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let half = ((max_x - min_x).max(max_y - min_y) * 0.62).max(0.05);
    (cx, cy, half)
}

fn ut1_bounds(days: &[EarthRotationDay]) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for d in days {
        if let Some(r) = d.rotation {
            let ms = r.ut1_utc_seconds * 1e3;
            lo = lo.min(ms);
            hi = hi.max(ms);
        }
    }
    if !lo.is_finite() {
        return None;
    }
    let pad = ((hi - lo) * 0.14).max(1.0);
    Some((lo - pad, hi + pad))
}

fn lod_peak(days: &[EarthRotationDay]) -> f64 {
    let mut peak = 0.5_f64;
    for d in days {
        if let Some(l) = d.lod_millis {
            peak = peak.max(l.abs());
        }
    }
    peak * 1.15
}

fn first_pred_idx(days: &[EarthRotationDay]) -> Option<usize> {
    days.iter().position(is_pred)
}

fn days_cache_sig(days: &[EarthRotationDay]) -> u64 {
    let first = days.first().map_or(0, |d| u64::from(d.mjd));
    let last = days.last().map_or(0, |d| u64::from(d.mjd));
    holo::sig_hash(&[days.len() as u64, first, last])
}

fn draw_gyro_console(
    fb: &mut PixelFb,
    pal: &Palette,
    days: &[EarthRotationDay],
    idx: usize,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let center = (w * 0.28, h * 0.51);
    let rad = (w * 0.22).min(h * 0.40).max(20.0);
    let rx0 = w * 0.55;
    let rx1 = w * 0.965;
    let ut1_box = (rx0, h * 0.09, rx1 - rx0, h * 0.36);
    let lod_box = (rx0, h * 0.54, rx1 - rx0, h * 0.36);
    let key = BackdropKey {
        tag: 427,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[1, days_cache_sig(days)]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_polar_gimbal_static(fb, pal, days, center, rad);
        draw_ut1_static(fb, pal, days, ut1_box);
        draw_lod_static(fb, pal, days, lod_box);
    });
    draw_polar_cursor(fb, pal, days, idx, center, rad, pulse);
    draw_ut1_cursor(fb, pal, days, idx, ut1_box, pulse);
    draw_lod_cursor(fb, pal, days, idx, lod_box, pulse);
}

fn draw_gimbal_bezel(fb: &mut PixelFb, pal: &Palette, center: (f32, f32), rad: f32) {
    let (cx, cy) = center;
    let edge = color_rgb(pal.secondary);
    let grid = color_rgb(pal.grid);
    // Machined 96-segment annular vernier chassis
    stage25d::draw_arc_band(fb, center, rad * 0.96, rad * 1.14, 0.0, TAU, edge, 0.36);
    for k in 0..48 {
        let a = TAU * k as f32 / 48.0;
        let inner = if k % 6 == 0 { 0.86 } else { 0.94 };
        let p0 = (cx + rad * inner * a.cos(), cy + rad * inner * a.sin());
        let p1 = (cx + rad * 1.05 * a.cos(), cy + rad * 1.05 * a.sin());
        fb.line_aa(p0, p1, edge, 0.65, 1.2, 0.68, true);
    }
    for f in [0.25f32, 0.50, 0.75, 0.96, 1.14] {
        fb.ring_aa(
            cx,
            cy,
            rad * f,
            if f > 0.9 { edge } else { grid },
            0.65,
            1.8,
            0.55,
            true,
        );
    }
    fb.line_aa(
        (cx - rad * 0.94, cy),
        (cx + rad * 0.94, cy),
        grid,
        0.55,
        0.0,
        0.48,
        false,
    );
    fb.line_aa(
        (cx, cy - rad * 0.94),
        (cx, cy + rad * 0.94),
        grid,
        0.55,
        0.0,
        0.48,
        false,
    );
}

fn draw_polar_gimbal_static(
    fb: &mut PixelFb,
    pal: &Palette,
    days: &[EarthRotationDay],
    center: (f32, f32),
    rad: f32,
) {
    draw_gimbal_bezel(fb, pal, center, rad);
    let (cx, cy) = center;
    let pri = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let (pcx, pcy, half) = polar_bounds(days);
    let map = |x: f64, y: f64| -> (f32, f32) {
        let nx = ((x - pcx) / half).clamp(-0.92, 0.92) as f32;
        let ny = ((y - pcy) / half).clamp(-0.92, 0.92) as f32;
        (cx + nx * rad * 0.88, cy - ny * rad * 0.88)
    };
    let mut prev: Option<(f32, f32)> = None;
    for (i, d) in days.iter().enumerate() {
        let Some(p) = d.polar else {
            prev = None;
            continue;
        };
        let cur = map(p.x_arcsec, p.y_arcsec);
        if let Some(a) = prev {
            let pred = p.status == EarthRotationStatus::Prediction;
            if !pred || i.is_multiple_of(2) {
                let col = if pred { warn } else { pri };
                fb.line_aa(a, cur, col, 1.05, 2.4, if pred { 0.82 } else { 0.90 }, true);
            }
        }
        prev = Some(cur);
    }
}

fn draw_polar_cursor(
    fb: &mut PixelFb,
    pal: &Palette,
    days: &[EarthRotationDay],
    idx: usize,
    center: (f32, f32),
    rad: f32,
    pulse: f32,
) {
    let Some(p) = days[idx].polar else {
        return;
    };
    let (cx, cy) = center;
    let (pcx, pcy, half) = polar_bounds(days);
    let nx = ((p.x_arcsec - pcx) / half).clamp(-0.92, 0.92) as f32;
    let ny = ((p.y_arcsec - pcy) / half).clamp(-0.92, 0.92) as f32;
    let pt = (cx + nx * rad * 0.88, cy - ny * rad * 0.88);
    let col = if p.status == EarthRotationStatus::Prediction {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.primary)
    };
    let hi = color_rgb(pal.kernel);
    fb.line_aa(center, pt, col, 0.80, 1.8, 0.78, true);
    fb.ring_aa(pt.0, pt.1, 7.0 + 3.0 * pulse, hi, 0.9, 2.6, 0.94, true);
    fb.dot_glow(pt.0, pt.1, hi, 2.8, 7.5, 0.96, true);
}

fn draw_pred_horizon(
    fb: &mut PixelFb,
    pal: &Palette,
    days: &[EarthRotationDay],
    pbox: (f32, f32, f32, f32),
) {
    let Some(pi) = first_pred_idx(days) else {
        return;
    };
    let (x0, y0, w, h) = pbox;
    let n = days.len().max(2) - 1;
    let px = x0 + (pi as f32 / n as f32) * w;
    let warn = color_rgb(pal.warn);
    for s in 0..18 {
        if s % 2 == 0 {
            let ay = y0 + (s as f32 / 18.0) * h;
            let by = y0 + ((s + 1) as f32 / 18.0) * h;
            fb.line_aa((px, ay), (px, by), warn, 0.65, 1.0, 0.58, true);
        }
    }
}

fn draw_ut1_static(
    fb: &mut PixelFb,
    pal: &Palette,
    days: &[EarthRotationDay],
    pbox: (f32, f32, f32, f32),
) {
    let (x0, y0, w, h) = pbox;
    draw_panel_box(fb, pal, pbox);
    let Some((lo, hi_v)) = ut1_bounds(days) else {
        return;
    };
    let n = days.len().max(2) - 1;
    let map_y = |ms: f64| y0 + h - (((ms - lo) / (hi_v - lo)).clamp(0.0, 1.0) as f32) * h;
    if lo < 0.0 && hi_v > 0.0 {
        let zy = map_y(0.0);
        fb.line_aa(
            (x0, zy),
            (x0 + w, zy),
            color_rgb(pal.grid),
            0.65,
            0.0,
            0.62,
            false,
        );
    }
    draw_pred_horizon(fb, pal, days, pbox);
    let (pri, warn) = (color_rgb(pal.primary), color_rgb(pal.warn));
    let mut prev: Option<(f32, f32)> = None;
    for (i, d) in days.iter().enumerate() {
        let Some(r) = d.rotation else {
            prev = None;
            continue;
        };
        let x = x0 + (i as f32 / n as f32) * w;
        let y = map_y(r.ut1_utc_seconds * 1e3);
        if let Some(a) = prev {
            let pred = r.status == EarthRotationStatus::Prediction;
            let col = if pred { warn } else { pri };
            stage25d::fill_scan_quad(
                fb,
                [a, (x, y), (x, y0 + h), (a.0, y0 + h)],
                col,
                if pred { 22 } else { 36 },
            );
            if !pred || i.is_multiple_of(2) {
                fb.line_aa(a, (x, y), col, 0.95, 2.0, 0.90, true);
            }
        }
        prev = Some((x, y));
    }
}

fn draw_ut1_cursor(
    fb: &mut PixelFb,
    pal: &Palette,
    days: &[EarthRotationDay],
    idx: usize,
    pbox: (f32, f32, f32, f32),
    pulse: f32,
) {
    let (x0, y0, w, h) = pbox;
    let n = days.len().max(2) - 1;
    let cx = x0 + (idx as f32 / n as f32) * w;
    fb.line_aa(
        (cx, y0),
        (cx, y0 + h),
        color_rgb(pal.reticle),
        0.7,
        2.2,
        0.80,
        true,
    );
    if let (Some((lo, hi_v)), Some(r)) = (ut1_bounds(days), days[idx].rotation) {
        let ms = r.ut1_utc_seconds * 1e3;
        let cy = y0 + h - (((ms - lo) / (hi_v - lo)).clamp(0.0, 1.0) as f32) * h;
        let hi = color_rgb(pal.kernel);
        fb.ring_aa(cx, cy, 5.5 + 2.5 * pulse, hi, 0.85, 2.2, 0.92, true);
        fb.dot_glow(cx, cy, hi, 2.2, 5.5, 0.95, true);
    }
}

fn draw_lod_static(
    fb: &mut PixelFb,
    pal: &Palette,
    days: &[EarthRotationDay],
    pbox: (f32, f32, f32, f32),
) {
    let (x0, y0, w, h) = pbox;
    draw_panel_box(fb, pal, pbox);
    let peak = lod_peak(days);
    let cy = y0 + h * 0.5;
    fb.line_aa(
        (x0, cy),
        (x0 + w, cy),
        color_rgb(pal.grid),
        0.65,
        0.0,
        0.65,
        false,
    );
    if let Some(pi) = first_pred_idx(days) {
        let px = x0 + (pi as f32 / (days.len().max(2) - 1) as f32) * w;
        stage25d::fill_scan_quad(
            fb,
            [(px, y0), (x0 + w, y0), (x0 + w, y0 + h), (px, y0 + h)],
            color_rgb(pal.warn),
            16,
        );
    }
    draw_pred_horizon(fb, pal, days, pbox);
    let n = days.len().max(2) - 1;
    let (pri, warn, alert, hi) = (
        color_rgb(pal.primary),
        color_rgb(pal.warn),
        color_rgb(pal.alert),
        color_rgb(pal.kernel),
    );
    let mut prev_top: Option<(f32, f32)> = None;
    for (i, d) in days.iter().enumerate() {
        let Some(lod) = d.lod_millis else {
            prev_top = None;
            continue;
        };
        let x = x0 + (i as f32 / n as f32) * w;
        let y = cy - ((lod / peak).clamp(-1.0, 1.0) as f32) * (h * 0.44);
        let col = if lod < 0.0 {
            pri
        } else if lod > 1.2 {
            alert
        } else {
            warn
        };
        fb.line_aa((x, cy), (x, y), col, 0.85, 1.6, 0.72, true);
        fb.dot_glow(x, y, hi, 1.3, 3.0, 0.78, true);
        if let Some(pt) = prev_top {
            fb.line_aa(pt, (x, y), col, 0.65, 1.2, 0.62, true);
        }
        prev_top = Some((x, y));
    }
}

fn draw_lod_cursor(
    fb: &mut PixelFb,
    pal: &Palette,
    days: &[EarthRotationDay],
    idx: usize,
    pbox: (f32, f32, f32, f32),
    pulse: f32,
) {
    let (x0, y0, w, h) = pbox;
    let n = days.len().max(2) - 1;
    let cx = x0 + (idx as f32 / n as f32) * w;
    fb.line_aa(
        (cx, y0),
        (cx, y0 + h),
        color_rgb(pal.reticle),
        0.7,
        2.2,
        0.80,
        true,
    );
    if let Some(lod) = days[idx].lod_millis {
        let peak = lod_peak(days);
        let cy = y0 + h * 0.5;
        let py = cy - ((lod / peak).clamp(-1.0, 1.0) as f32) * (h * 0.44);
        let hi = color_rgb(pal.kernel);
        fb.ring_aa(cx, py, 5.5 + 2.5 * pulse, hi, 0.85, 2.2, 0.94, true);
        fb.dot_glow(cx, py, hi, 2.2, 5.5, 0.95, true);
    }
}

fn draw_panel_box(fb: &mut PixelFb, pal: &Palette, pbox: (f32, f32, f32, f32)) {
    let (x0, y0, w, h) = pbox;
    let edge = color_rgb(pal.edge);
    stage25d::fill_scan_quad(
        fb,
        [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)],
        color_rgb(pal.night_bg),
        150,
    );
    for (a, b) in [
        ((x0, y0), (x0 + w, y0)),
        ((x0 + w, y0), (x0 + w, y0 + h)),
        ((x0 + w, y0 + h), (x0, y0 + h)),
        ((x0, y0 + h), (x0, y0)),
    ] {
        fb.line_aa(a, b, edge, 0.65, 0.0, 0.68, false);
    }
}

fn helix_stage(st: &SceneState, ctrl: EarthRotCtrl, w: f32, h: f32) -> StageBox25 {
    let yaw = -0.45 + st.camera.yaw_off;
    let pitch = (0.42 + st.camera.pitch_off * 0.6).clamp(-0.6, 1.25);
    let bounds = Box3D::new(-0.92, 0.92, -0.86, 0.86, -0.92, 0.92);
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 2.0);
    let margin = (14.0 / zoom).clamp(6.0, 26.0);
    StageBox25::fit(yaw, pitch, 5.0, bounds, [margin; 4], w, h)
}

fn draw_helix_3d(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    days: &[EarthRotationDay],
    idx: usize,
    ctrl: EarthRotCtrl,
    pulse: f32,
) {
    let stage = helix_stage(st, ctrl, fb.w as f32, fb.h as f32);
    let key = BackdropKey {
        tag: 427,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            2,
            days_cache_sig(days),
            ctrl.zoom_step as u64,
            u64::from(st.camera.yaw_off.to_bits()),
            u64::from(st.camera.pitch_off.to_bits()),
            u64::from(st.camera.zoom.to_bits()),
        ]),
    };
    cache::get_or_render(fb, key, true, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_helix_static(fb, pal, &stage, days);
    });
    draw_helix_cursor(fb, pal, &stage, days, idx, pulse);
}

fn draw_helix_static(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    days: &[EarthRotationDay],
) {
    let grid = color_rgb(pal.grid);
    let sec = color_rgb(pal.secondary);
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
    for (wy, alpha, dash) in [(-0.82f32, 0.62, 3), (0.0, 0.34, 4), (0.82, 0.48, 3)] {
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
    // 4 cylindrical frame struts + central spin axis spine
    for k in 0..4 {
        let a = TAU * k as f32 / 4.0;
        let b = stage.pt((0.88 * a.cos(), -0.82, 0.88 * a.sin())).0;
        let t = stage.pt((0.88 * a.cos(), 0.82, 0.88 * a.sin())).0;
        fb.line_aa(b, t, grid, 0.45, 0.0, 0.34, false);
    }
    let bot = stage.pt((0.0, -0.82, 0.0)).0;
    let top = stage.pt((0.0, 0.86, 0.0)).0;
    fb.line_aa(bot, top, sec, 0.70, 1.4, 0.62, true);
    draw_helix_curve(fb, pal, stage, days);
}

fn draw_helix_curve(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    days: &[EarthRotationDay],
) {
    let (pcx, pcy, half) = polar_bounds(days);
    let (pri, warn, sec) = (
        color_rgb(pal.primary),
        color_rgb(pal.warn),
        color_rgb(pal.secondary),
    );
    let n = days.len().max(2) - 1;
    let mut prev_h: Option<(f32, f32)> = None;
    let mut prev_s: Option<(f32, f32)> = None;
    for (i, d) in days.iter().enumerate() {
        let Some(p) = d.polar else {
            prev_h = None;
            prev_s = None;
            continue;
        };
        let wx = ((p.x_arcsec - pcx) / half).clamp(-0.92, 0.92) as f32;
        let wz = ((p.y_arcsec - pcy) / half).clamp(-0.92, 0.92) as f32;
        let wy = -0.78 + (i as f32 / n as f32) * 1.56;
        let cur_h = stage.pt((wx, wy, wz)).0;
        let cur_s = stage.pt((wx, -0.82, wz)).0;
        let pred = p.status == EarthRotationStatus::Prediction;
        if let Some(a) = prev_s {
            fb.line_aa(a, cur_s, sec, 0.55, 0.0, 0.45, false);
        }
        if let Some(a) = prev_h
            && (!pred || i.is_multiple_of(2))
        {
            fb.line_aa(
                a,
                cur_h,
                if pred { warn } else { pri },
                1.10,
                2.4,
                0.92,
                true,
            );
        }
        prev_h = Some(cur_h);
        prev_s = Some(cur_s);
    }
}

fn draw_helix_cursor(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    days: &[EarthRotationDay],
    idx: usize,
    pulse: f32,
) {
    let Some(p) = days[idx].polar else {
        return;
    };
    let (pcx, pcy, half) = polar_bounds(days);
    let n = days.len().max(2) - 1;
    let wx = ((p.x_arcsec - pcx) / half).clamp(-0.92, 0.92) as f32;
    let wz = ((p.y_arcsec - pcy) / half).clamp(-0.92, 0.92) as f32;
    let wy = -0.78 + (idx as f32 / n as f32) * 1.56;
    let (pri, hi) = (color_rgb(pal.primary), color_rgb(pal.kernel));
    stage25d::draw_drop_pillar(fb, stage, (wx, wy, wz), -0.82, hi, 0.82);
    stage25d::draw_plane_ring(
        fb,
        stage,
        (0.0, wy, 0.0),
        wx.hypot(wz).max(0.10),
        wx.hypot(wz).max(0.10),
        pri,
        0.60,
        0.52,
        2,
    );
    let pt = stage.pt((wx, wy, wz)).0;
    fb.ring_aa(pt.0, pt.1, 7.5 + 3.0 * pulse, hi, 0.9, 2.6, 0.94, true);
    fb.dot_glow(pt.0, pt.1, hi, 2.8, 7.5, 0.96, true);
}

fn draw_spin_bench(
    fb: &mut PixelFb,
    pal: &Palette,
    days: &[EarthRotationDay],
    idx: usize,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let x0 = w * 0.04;
    let pw = w * 0.92;
    let ut1_box = (x0, h * 0.09, pw, h * 0.37);
    let lod_box = (x0, h * 0.54, pw, h * 0.36);
    let key = BackdropKey {
        tag: 427,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[3, days_cache_sig(days)]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_ut1_static(fb, pal, days, ut1_box);
        draw_lod_static(fb, pal, days, lod_box);
    });
    draw_ut1_cursor(fb, pal, days, idx, ut1_box, pulse);
    draw_lod_cursor(fb, pal, days, idx, lod_box, pulse);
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
    days: &[EarthRotationDay],
    idx: usize,
    ctrl: EarthRotCtrl,
) {
    if area.width < 36 || area.height < 12 {
        return;
    }
    match ctrl.view {
        EarthRotView::GyroConsole => overlay_gyro_labels(buf, area, days),
        EarthRotView::Helix3D => overlay_helix_labels(buf, area, st, days, idx, ctrl),
        EarthRotView::SpinTelemetry => overlay_spin_labels(buf, area, days, idx),
    }
}

fn overlay_gyro_labels(buf: &mut Buffer, area: Rect, days: &[EarthRotationDay]) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let (_, _, half) = polar_bounds(days);
    put_lbl(
        buf,
        area,
        2.0,
        1.0,
        &format!("CHANDLER POLAR WOBBLE (+/-{:.0} mas)", half * 1e3),
        bold(MINT),
    );
    // Cardinal orientation markers around the gimbal
    put_lbl(buf, area, aw * 0.25, ah * 0.08, "+Y (90W)", fg(TEAL));
    put_lbl(buf, area, aw * 0.505, ah * 0.50, "+X", fg(TEAL));
    put_lbl(buf, area, aw * 0.015, ah * 0.50, "-X", fg(MUTED));
    put_lbl(buf, area, aw * 0.25, ah * 0.92, "-Y (90E)", fg(MUTED));
    // Right dual-chamber headers & ranges
    put_lbl(
        buf,
        area,
        aw * 0.555,
        ah * 0.045,
        "UT1 - UTC PHASE OFFSET (ms)",
        bold(TEAL),
    );
    put_lbl(
        buf,
        area,
        aw * 0.555,
        ah * 0.495,
        "EXCESS LENGTH OF DAY (ms vs 86400s)",
        bold(AMBER),
    );
    overlay_chamber_scales(buf, area, days, (0.555, 0.965), (0.09, 0.45), (0.54, 0.90));
}

fn overlay_chamber_scales(
    buf: &mut Buffer,
    area: Rect,
    days: &[EarthRotationDay],
    ux: (f32, f32),
    ut1_y: (f32, f32),
    lod_y: (f32, f32),
) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    if let Some((lo, hi_v)) = ut1_bounds(days) {
        put_lbl(
            buf,
            area,
            aw * ux.0 + 1.0,
            ah * ut1_y.0 + 0.6,
            &format!("{hi_v:+.0}ms"),
            fg(MUTED),
        );
        put_lbl(
            buf,
            area,
            aw * ux.0 + 1.0,
            ah * ut1_y.1 - 1.2,
            &format!("{lo:+.0}ms"),
            fg(MUTED),
        );
    }
    let pk = lod_peak(days);
    put_lbl(
        buf,
        area,
        aw * ux.0 + 1.0,
        ah * lod_y.0 + 0.6,
        &format!("+{pk:.2}ms"),
        fg(MUTED),
    );
    put_lbl(
        buf,
        area,
        aw * ux.0 + 1.0,
        ah * lod_y.1 - 1.2,
        &format!("-{pk:.2}ms"),
        fg(MUTED),
    );
    if let Some(pi) = first_pred_idx(days) {
        let f = pi as f32 / (days.len().max(2) - 1) as f32;
        let px = aw * (ux.0 + f * (ux.1 - ux.0));
        let mid_x = (px + aw * ux.1) * 0.5 - 10.0;
        put_lbl(
            buf,
            area,
            mid_x.max(px + 1.2),
            ah * lod_y.0 + 1.6,
            "USNO PRED (UT1 ONLY)",
            fg(AMBER),
        );
    }
}

fn overlay_helix_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    days: &[EarthRotationDay],
    idx: usize,
    ctrl: EarthRotCtrl,
) {
    let caps = kitty::runtime_caps();
    let (cw, ch) = (f32::from(caps.cell_w.max(1)), f32::from(caps.cell_h.max(1)));
    let stage = helix_stage(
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
        &format!(
            "3D SPACE-TIME CHANDLER HELIX ({} DAYS) | DRAG TO ORBIT",
            days.len()
        ),
        bold(TEAL),
    );
    let top = stage.pt((0.0, 0.88, 0.0)).0;
    put_lbl(
        buf,
        area,
        top.0 / cw + 1.0,
        top.1 / ch,
        "+TIME (Z)",
        bold(TEAL),
    );
    if let (Some(first), Some(last)) = (days.first(), days.last()) {
        let b = stage.pt((0.92, -0.82, 0.0)).0;
        let t = stage.pt((0.92, 0.82, 0.0)).0;
        put_lbl(
            buf,
            area,
            b.0 / cw + 0.8,
            b.1 / ch,
            &format_mjd_date(first),
            fg(MUTED),
        );
        put_lbl(
            buf,
            area,
            t.0 / cw + 0.8,
            t.1 / ch,
            &format_mjd_date(last),
            fg(AMBER),
        );
    }
    if let Some(p) = days[idx].polar {
        let (pcx, pcy, half) = polar_bounds(days);
        let n = days.len().max(2) - 1;
        let wx = ((p.x_arcsec - pcx) / half).clamp(-0.92, 0.92) as f32;
        let wz = ((p.y_arcsec - pcy) / half).clamp(-0.92, 0.92) as f32;
        let wy = -0.78 + (idx as f32 / n as f32) * 1.56;
        let pt = stage.pt((wx, wy, wz)).0;
        let tag = format!(
            "{} ({:+.0},{:+.0}m)",
            format_mjd_date(&days[idx]),
            p.x_arcsec * 1e3,
            p.y_arcsec * 1e3
        );
        put_lbl(
            buf,
            area,
            pt.0 / cw + 1.6,
            pt.1 / ch - 0.6,
            &tag,
            bold(MINT),
        );
    }
}

fn overlay_spin_labels(buf: &mut Buffer, area: Rect, days: &[EarthRotationDay], idx: usize) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    put_lbl(
        buf,
        area,
        2.0,
        1.0,
        "UT1 - UTC ROTATIONAL PHASE DRIFT (ms)  |  SOLID=IERS  DASH=PRED",
        bold(TEAL),
    );
    put_lbl(
        buf,
        area,
        2.0,
        ah * 0.50,
        "EXCESS LENGTH OF DAY (LOD ms)  |  BELOW ZERO = FASTER EARTH SPIN",
        bold(AMBER),
    );
    overlay_chamber_scales(buf, area, days, (0.04, 0.96), (0.09, 0.46), (0.54, 0.90));
    let n = days.len().max(2) - 1;
    let cx = aw * (0.04 + (idx as f32 / n as f32) * 0.92);
    let place_left = cx > aw * 0.45;
    if let Some(r) = days[idx].rotation {
        let lbl = format!("{:+.2}ms", r.ut1_utc_seconds * 1e3);
        let tx = if place_left {
            (cx - lbl.len() as f32 - 1.2).max(2.0)
        } else {
            cx + 1.4
        };
        put_lbl(buf, area, tx, ah * 0.14, &lbl, bold(MINT));
    }
    if let Some(lod) = days[idx].lod_millis {
        let lbl = format!("{lod:+.3}ms");
        let tx = if place_left {
            (cx - lbl.len() as f32 - 1.2).max(2.0)
        } else {
            cx + 1.4
        };
        put_lbl(buf, area, tx, ah * 0.58, &lbl, bold(AMBER));
    }
    if let (Some(first), Some(last)) = (days.first(), days.last()) {
        let y_bot = ah * 0.925;
        put_lbl(
            buf,
            area,
            aw * 0.04,
            y_bot,
            &format_mjd_date(first),
            fg(MUTED),
        );
        let end_lbl = format_mjd_date(last);
        put_lbl(
            buf,
            area,
            aw * 0.96 - end_lbl.len() as f32,
            y_bot,
            &end_lbl,
            fg(AMBER),
        );
    }
}

fn render_text_fallback(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    days: &[EarthRotationDay],
    idx: usize,
) {
    if area.height < 4 || area.width < 20 {
        return;
    }
    let ch = if st.ascii { '*' } else { '•' };
    let d = &days[idx];
    write(
        buf,
        row(area, 1),
        &format!(" {ch} {} (MJD {})", format_mjd_date(d), d.mjd),
        bold(MINT),
    );
    if let Some(p) = d.polar {
        write(
            buf,
            row(area, 2),
            &format!(
                " POLE X {:+.2} mas / Y {:+.2} mas",
                p.x_arcsec * 1e3,
                p.y_arcsec * 1e3
            ),
            fg(TEAL),
        );
    }
    if let Some(u) = d.rotation {
        write(
            buf,
            row(area, 3),
            &format!(" UT1-UTC {:+.3} ms", u.ut1_utc_seconds * 1e3),
            fg(AMBER),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_earth_rotation_views_without_panic() {
        let mut snap = Snapshot::default();
        crate::providers::demo_earth_rotation(&mut snap);
        let mut map = BTreeMap::new();
        map.insert("earth_rotation".to_string(), snap);
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let days = map["earth_rotation"].earth_rotation.as_deref().unwrap();
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 32));
        render(&mut buf, Rect::new(0, 0, 120, 32), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let pal = theme::pal();
        for view in [
            EarthRotView::GyroConsole,
            EarthRotView::Helix3D,
            EarthRotView::SpinTelemetry,
        ] {
            let ctrl = EarthRotCtrl {
                view,
                ..EarthRotCtrl::default()
            };
            draw_gpu_canvas(&mut fb, &pal, &st, days, 40, ctrl, 15);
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
