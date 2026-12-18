//! HOLOCORE v3 USGS Ground Magnetometer Array (`CMO`, `BOU`, `TUC`):
//! synchronized 3-observatory volumetric fluxgate pickup coils & strip charts,
//! interactive 3D geomagnetic perturbation vector hodogram (`dX, dY, dZ`), and
//! GIC rate-of-change (`|dB/dt|` nT/min) storm intensity bench.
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
    providers::{MagnetometerArray, MagnetometerStation},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{MagnetometerCtrl, MagnetometerView},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::{FRAC_PI_2, TAU};

const RAIL_W: u16 = 34;
const CODES: [&str; 3] = ["CMO", "BOU", "TUC"];
const NAMES: [&str; 3] = ["COLLEGE AK", "BOULDER CO", "TUCSON AZ"];
const AXES: [&str; 4] = ["X NORTH", "Y EAST", "Z DOWN", "|dB| VEC"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MagClick {
    View(MagnetometerView),
    Station(usize),
    CycleAxis,
    ToggleTour,
}

pub(crate) fn common_times(arr: Option<&MagnetometerArray>) -> Vec<u64> {
    let Some(arr) = arr else {
        return Vec::new();
    };
    let mut times = Vec::new();
    for st in arr.iter().flatten() {
        for s in &st.samples {
            times.push(s.utc);
        }
    }
    times.sort_unstable();
    times.dedup();
    times
}

fn mag_ctrl(st: &SceneState) -> MagnetometerCtrl {
    st.tracking.map(|t| t.magnetometer).unwrap_or_default()
}

fn format_utc(ts: u64, fmt: &str) -> String {
    i64::try_from(ts)
        .ok()
        .and_then(|t| sgp4::chrono::DateTime::from_timestamp(t, 0))
        .map_or_else(|| "--".into(), |t| t.format(fmt).to_string())
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

fn station_rgb(pal: &Palette, idx: usize) -> [u8; 3] {
    match idx {
        0 => color_rgb(pal.primary),
        1 => color_rgb(pal.secondary),
        _ => color_rgb(pal.warn),
    }
}

fn station_ink(idx: usize) -> Color {
    match idx {
        0 => MINT,
        1 => TEAL,
        _ => AMBER,
    }
}

fn sample_at(st: &MagnetometerStation, utc: u64) -> Option<usize> {
    st.samples.binary_search_by_key(&utc, |s| s.utc).ok()
}

fn reading_at(st: &MagnetometerStation, i: usize, ctrl: MagnetometerCtrl) -> Option<f64> {
    let ax = usize::from(ctrl.axis);
    if ctrl.rate_mode {
        if ax < 3 {
            st.change(i, ax)
        } else {
            st.rate_mag(i)
        }
    } else if ax < 3 {
        st.delta(i, ax)
    } else {
        st.delta_mag(i)
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let snap = st.snapshots.get("magnetometer");
    let ctrl = mag_ctrl(st);
    let arr = snap.and_then(|s| s.magnetometer.as_deref());
    draw_header(buf, r, st, snap, arr, ctrl);
    let Some(arr) = arr else {
        let msg = if snap.is_some_and(|s| s.error.is_some()) {
            " USGS GEOMAGNETIC ARRAY UNAVAILABLE"
        } else {
            " AWAITING USGS GEOMAGNETISM ARRAY"
        };
        write(buf, row(r, 2), msg, bold(AMBER));
        return;
    };
    let times = common_times(Some(arr));
    if times.is_empty() {
        write(
            buf,
            row(r, 2),
            " NO MAGNETOMETER SAMPLES IN WINDOW",
            fg(MUTED),
        );
        return;
    }
    let cursor_utc = ctrl.resolved_utc(&times, st.tick);
    draw_subbar(buf, r, arr, cursor_utc, ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, arr, &times, cursor_utc, ctrl);
}

fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: Option<&Snapshot>,
    arr: Option<&MagnetometerArray>,
    ctrl: MagnetometerCtrl,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " USGS GEOMAG / MAG ARRAY", bold(TEAL));
    if r.width >= 72 {
        let x0 = head.x + 26;
        write(
            buf,
            Rect::new(x0, head.y, 12, 1),
            " ARRAY DECK ",
            pill_style(ctrl.view == MagnetometerView::ArrayDeck),
        );
        write(
            buf,
            Rect::new(x0 + 13, head.y, 13, 1),
            " 3D HODOGRAM ",
            pill_style(ctrl.view == MagnetometerView::Hodogram3D),
        );
        write(
            buf,
            Rect::new(x0 + 27, head.y, 11, 1),
            " GIC dB/dt ",
            pill_style(ctrl.view == MagnetometerView::GicRate),
        );
    }
    draw_status_badge(buf, r, st.demo, snap, arr);
}

fn draw_status_badge(
    buf: &mut Buffer,
    r: Rect,
    demo: bool,
    snap: Option<&Snapshot>,
    arr: Option<&MagnetometerArray>,
) {
    let (badge, col) = if arr.is_none() {
        (" [OFFLINE] ", AMBER)
    } else if demo {
        (" [DEMO] MAY 2024 G5 ", AMBER)
    } else if snap.is_some_and(|s| s.error.is_some()) {
        (" [CACHED] USGS ", AMBER)
    } else {
        (" [LIVE] USGS 1-MIN ", MINT)
    };
    if r.width >= 88 {
        right(buf, row(r, 0), badge, bold(col));
    } else if r.height > 1 {
        write(buf, row(r, 1), badge, bold(col));
    }
}

fn draw_subbar(
    buf: &mut Buffer,
    r: Rect,
    arr: &MagnetometerArray,
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
) {
    if r.height < 3 {
        return;
    }
    let ax = AXES[usize::from(ctrl.axis).min(3)];
    let unit = if ctrl.rate_mode { "nT/m" } else { "nT" };
    let mut vals = String::new();
    for i in 0..3 {
        let v = arr[i]
            .as_ref()
            .and_then(|s| reading_at(s, sample_at(s, cursor_utc)?, ctrl))
            .map_or_else(|| "--".into(), |x| format!("{x:+.0}"));
        vals.push_str(&format!(" {} {v}", CODES[i]));
    }
    let left = format!(
        " {} | {ax} ({unit}) |{vals}",
        format_utc(cursor_utc, "%Y-%m-%d %H:%MZ")
    );
    write(buf, row(r, 1), &left, bold(MINT));
    if r.width >= 86 {
        let mode = if ctrl.tour_disabled || ctrl.pinned_utc.is_some() {
            "LOCK"
        } else {
            "TOUR"
        };
        let info = format!(" FOCUS {} / {mode} ", CODES[ctrl.station_focus % 3]);
        right(buf, row(r, 1), &info, fg(TEAL));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    arr: &MagnetometerArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
) {
    let wide = r.width >= 98 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, arr, times, cursor_utc, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_station_rail(buf, rail, st.ascii, arr, times, cursor_utc, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 88 {
        " A/D View / W/S Minute / F Axis-Mode / T Tour-Lock / Drag 3D Orbit / +/- Zoom | USGS XYZ"
    } else {
        " A/D View / W/S Min / F Axis / T Lock"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_station_rail(
    buf: &mut Buffer,
    r: Rect,
    ascii: bool,
    arr: &MagnetometerArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
) {
    let ax = AXES[usize::from(ctrl.axis).min(3)];
    let mode_lbl = if ctrl.rate_mode {
        "dB/dt nT/min"
    } else {
        "DELTA nT"
    };
    write(
        buf,
        row(r, 0),
        &format!(" CHANNEL: {ax} ({mode_lbl})"),
        bold(TEAL),
    );
    for (i, slot) in arr.iter().enumerate() {
        let y = 2 + i as u16 * 5;
        if y + 4 >= r.height {
            break;
        }
        draw_station_block(buf, r, y, i, slot.as_ref(), cursor_utc, ctrl);
    }
    if r.height >= 28 {
        draw_storm_diagnostics(buf, r, 18, ascii, arr, times, cursor_utc);
    }
    let foot_y = r.height.saturating_sub(1);
    if foot_y > 16 {
        let lock = if ctrl.tour_disabled || ctrl.pinned_utc.is_some() {
            " MODE   LOCKED (T) | F AXIS"
        } else {
            " MODE   SWEEP (T LOCK) | F AXIS"
        };
        write(buf, row(r, foot_y), lock, fg(TEAL));
    }
}

fn array_storm_peaks(arr: &MagnetometerArray) -> (f64, f64, usize) {
    let mut peak_db = 0.0_f64;
    let mut peak_rate = 0.0_f64;
    let mut peak_idx = 0usize;
    for (idx, st) in arr.iter().enumerate() {
        let Some(st) = st else {
            continue;
        };
        for i in 0..st.samples.len() {
            if let Some(d) = st.delta_mag(i) {
                peak_db = peak_db.max(d);
            }
            if let Some(r) = st.rate_mag(i)
                && r > peak_rate
            {
                peak_rate = r;
                peak_idx = idx;
            }
        }
    }
    (peak_db, peak_rate, peak_idx)
}

fn draw_storm_diagnostics(
    buf: &mut Buffer,
    r: Rect,
    y0: u16,
    ascii: bool,
    arr: &MagnetometerArray,
    times: &[u64],
    cursor_utc: u64,
) {
    let (peak_db, peak_rate, peak_idx) = array_storm_peaks(arr);
    let (lvl, lvl_col) = if peak_rate >= 200.0 {
        ("G5 EXTREME GIC", CORAL)
    } else if peak_rate >= 50.0 {
        ("G3-G4 SEVERE GIC", CORAL)
    } else if peak_rate >= 15.0 {
        ("ACTIVE INDUCTION", AMBER)
    } else {
        ("QUIET BASELINE", MINT)
    };
    write(buf, row(r, y0), " STORM DIAGNOSTICS", bold(TEAL));
    write(
        buf,
        row(r, y0 + 1),
        &format!(" STATUS  {lvl}"),
        bold(lvl_col),
    );
    write(
        buf,
        row(r, y0 + 2),
        &format!(" PEAK |dB|   {peak_db:6.0} nT"),
        fg(MINT),
    );
    write(
        buf,
        row(r, y0 + 3),
        &format!(" PEAK dB/dt  {peak_rate:5.1} nT/m ({})", CODES[peak_idx]),
        fg(lvl_col),
    );
    draw_lat_gradient_bars(buf, r, y0 + 5, ascii, arr, cursor_utc, peak_db.max(50.0));
    if y0 + 10 < r.height.saturating_sub(1)
        && let (Some(&t0), Some(&t1)) = (times.first(), times.last())
    {
        let hrs = t1.saturating_sub(t0) as f64 / 3600.0;
        write(
            buf,
            row(r, y0 + 10),
            &format!(
                " SPAN  {}..{} ({hrs:.1}h)",
                format_utc(t0, "%H:%MZ"),
                format_utc(t1, "%H:%MZ")
            ),
            fg(MUTED),
        );
    }
}

fn draw_lat_gradient_bars(
    buf: &mut Buffer,
    r: Rect,
    y0: u16,
    ascii: bool,
    arr: &MagnetometerArray,
    cursor_utc: u64,
    scale: f64,
) {
    if y0 + 4 >= r.height {
        return;
    }
    write(buf, row(r, y0), " AURORAL GRADIENT (|dB| NOW)", bold(TEAL));
    let (on, off) = if ascii { ('#', '-') } else { ('█', '░') };
    for (i, slot) in arr.iter().enumerate() {
        let mag = slot
            .as_ref()
            .and_then(|s| s.delta_mag(sample_at(s, cursor_utc)?))
            .unwrap_or(0.0);
        let fill = ((mag / scale).clamp(0.0, 1.0) * 14.0).round() as usize;
        let bar: String = std::iter::repeat_n(on, fill)
            .chain(std::iter::repeat_n(off, 14 - fill))
            .collect();
        let line = format!(" {} {bar} {:5.0}nT", CODES[i], mag);
        write(buf, row(r, y0 + 1 + i as u16), &line, fg(station_ink(i)));
    }
}

fn draw_station_block(
    buf: &mut Buffer,
    r: Rect,
    y: u16,
    idx: usize,
    st: Option<&MagnetometerStation>,
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
) {
    let focus = (ctrl.station_focus % 3) == idx;
    let mark = if focus { ">" } else { " " };
    let head = format!(
        " {mark}{} {} (LAT {:.1}N)",
        CODES[idx],
        NAMES[idx],
        st.map_or(0.0, |s| s.lat)
    );
    let hsty = if focus {
        theme::selected()
    } else {
        bold(station_ink(idx))
    };
    write(buf, row(r, y), &head, hsty);
    let Some(st) = st else {
        write(buf, row(r, y + 1), "   STATION OFFLINE", fg(AMBER));
        return;
    };
    let pos = sample_at(st, cursor_utc);
    let dx = pos.and_then(|p| st.delta(p, 0));
    let dy = pos.and_then(|p| st.delta(p, 1));
    let dz = pos.and_then(|p| st.delta(p, 2));
    let rate = pos.and_then(|p| st.rate_mag(p));
    let fmt_v = |o: Option<f64>| o.map_or_else(|| "   --".into(), |v| format!("{v:+6.0}"));
    write(
        buf,
        row(r, y + 1),
        &format!("   dX{} dY{} dZ{}", fmt_v(dx), fmt_v(dy), fmt_v(dz)),
        fg(MINT),
    );
    let rate_str = rate.map_or_else(|| "--".into(), |v| format!("{v:5.1} nT/m"));
    let rate_col = match rate {
        Some(v) if v >= 50.0 => CORAL,
        Some(v) if v >= 15.0 => AMBER,
        _ => TEAL,
    };
    write(
        buf,
        row(r, y + 2),
        &format!("   |dB/dt| {rate_str}"),
        bold(rate_col),
    );
    let raw_x = pos
        .and_then(|p| st.samples[p].nt[0])
        .map_or_else(|| "--".into(), |v| format!("{v:.0} nT"));
    write(
        buf,
        row(r, y + 3),
        &format!("   RAW X   {raw_x}"),
        fg(MUTED),
    );
}

fn pick_header_pill(col: u16, row_y: u16, r: Rect) -> Option<MagClick> {
    if row_y != r.y || r.width < 72 {
        return None;
    }
    let x0 = r.x + 26;
    if (x0..x0 + 12).contains(&col) {
        Some(MagClick::View(MagnetometerView::ArrayDeck))
    } else if (x0 + 13..x0 + 26).contains(&col) {
        Some(MagClick::View(MagnetometerView::Hodogram3D))
    } else if (x0 + 27..x0 + 38).contains(&col) {
        Some(MagClick::View(MagnetometerView::GicRate))
    } else {
        None
    }
}

pub(crate) fn pick_click(col: u16, row_y: u16, r: Rect) -> Option<MagClick> {
    if let Some(hit) = pick_header_pill(col, row_y, r) {
        return Some(hit);
    }
    if r.width < 98 || r.height < 16 {
        return None;
    }
    let rail_x = r.right().saturating_sub(RAIL_W);
    if col < rail_x || row_y < r.y + 2 || row_y + 1 >= r.bottom() {
        return None;
    }
    let rel = row_y - (r.y + 2);
    if rel == 0 {
        return Some(MagClick::CycleAxis);
    }
    if rel + 1 == r.height.saturating_sub(3) {
        return Some(MagClick::ToggleTour);
    }
    if (2..17).contains(&rel) {
        return Some(MagClick::Station(((rel - 2) / 5).min(2) as usize));
    }
    None
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    arr: &MagnetometerArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
) {
    let pal = theme::pal();
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let sig = holo::sig_hash(&[
        0x4D41_474E_5633,
        times.len() as u64,
        cursor_utc,
        ctrl.view as u64,
        u64::from(ctrl.axis),
        u64::from(ctrl.rate_mode),
        ctrl.station_focus as u64,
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
            draw_gpu_canvas(fb, &pal, st, arr, times, cursor_utc, ctrl, pulse_tick);
        })
    {
        holo::register_rect(area);
        overlay_labels(buf, area, st, arr, times, cursor_utc, ctrl);
        return;
    }
    render_text_fallback(buf, area, st, arr, cursor_utc, ctrl);
}

#[allow(clippy::too_many_arguments)]
fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    arr: &MagnetometerArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
    pulse_tick: u64,
) {
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * TAU).sin();
    match ctrl.view {
        MagnetometerView::ArrayDeck => {
            draw_array_deck(fb, pal, arr, times, cursor_utc, ctrl, pulse)
        }
        MagnetometerView::Hodogram3D => {
            draw_hodogram_3d(fb, pal, st, arr, cursor_utc, ctrl, pulse);
        }
        MagnetometerView::GicRate => draw_gic_rate(fb, pal, arr, times, cursor_utc, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn max_abs_scale(arr: &MagnetometerArray, ctrl: MagnetometerCtrl) -> f64 {
    let mut peak = 25.0_f64;
    for st in arr.iter().flatten() {
        for i in 0..st.samples.len() {
            if let Some(v) = reading_at(st, i, ctrl) {
                peak = peak.max(v.abs());
            }
        }
    }
    peak * 1.12
}

fn draw_array_deck(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &MagnetometerArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
    pulse: f32,
) {
    let scale = max_abs_scale(arr, ctrl);
    let w = fb.w as f32;
    let h = fb.h as f32;
    let coil_cx = w * 0.13;
    let lane_x0 = w * 0.25;
    let lane_x1 = w * 0.965;
    let t0 = *times.first().unwrap_or(&0);
    let t1 = *times.last().unwrap_or(&1).max(&(t0 + 60));
    let key = BackdropKey {
        tag: 426,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            1,
            times.len() as u64,
            t0,
            t1,
            u64::from(ctrl.axis),
            u64::from(ctrl.rate_mode),
            ctrl.station_focus as u64,
        ]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_array_static(
            fb,
            pal,
            arr,
            (coil_cx, lane_x0, lane_x1),
            (t0, t1),
            scale,
            ctrl,
        );
    });
    let cursor_u = ((cursor_utc.saturating_sub(t0)) as f32 / (t1 - t0) as f32).clamp(0.0, 1.0);
    let cursor_x = lane_x0 + cursor_u * (lane_x1 - lane_x0);
    let hi = color_rgb(pal.kernel);
    for (i, slot) in arr.iter().enumerate() {
        let cy = h * (0.18 + i as f32 * 0.305);
        let half_h = h * 0.12;
        let col = station_rgb(pal, i);
        let cur_val = slot
            .as_ref()
            .and_then(|s| reading_at(s, sample_at(s, cursor_utc)?, ctrl));
        draw_coil_needle(
            fb,
            pal,
            (coil_cx, cy),
            (w * 0.088).min(half_h * 0.92),
            cur_val,
            scale,
            col,
            pulse,
        );
        if let Some(v) = cur_val {
            let py = cy - ((v / scale).clamp(-1.0, 1.0) as f32) * half_h * 0.88;
            fb.ring_aa(cursor_x, py, 5.5 + 2.5 * pulse, hi, 0.85, 2.2, 0.90, true);
            fb.dot_glow(cursor_x, py, hi, 2.2, 5.5, 0.95, true);
        }
    }
    fb.line_aa(
        (cursor_x, h * 0.045),
        (cursor_x, h * 0.92),
        color_rgb(pal.reticle),
        0.75,
        2.4,
        0.82,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_array_static(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &MagnetometerArray,
    xs: (f32, f32, f32),
    tspan: (u64, u64),
    scale: f64,
    ctrl: MagnetometerCtrl,
) {
    let (coil_cx, lane_x0, lane_x1) = xs;
    let w = fb.w as f32;
    let h = fb.h as f32;
    for (i, slot) in arr.iter().enumerate() {
        let cy = h * (0.18 + i as f32 * 0.305);
        let half_h = h * 0.12;
        let col = station_rgb(pal, i);
        let focus = (ctrl.station_focus % 3) == i;
        draw_coil_housing(
            fb,
            pal,
            (coil_cx, cy),
            (w * 0.088).min(half_h * 0.92),
            col,
            focus,
        );
        draw_strip_lane(
            fb,
            pal,
            slot.as_ref(),
            (lane_x0, lane_x1, cy, half_h),
            tspan,
            scale,
            ctrl,
            col,
        );
    }
}

fn draw_coil_housing(
    fb: &mut PixelFb,
    pal: &Palette,
    center: (f32, f32),
    rad: f32,
    col: [u8; 3],
    focus: bool,
) {
    let (cx, cy) = center;
    let edge = color_rgb(pal.edge);
    stage25d::draw_arc_band(fb, center, rad * 0.72, rad * 0.96, 0.0, TAU, edge, 0.34);
    fb.ring_aa(
        cx,
        cy,
        rad,
        if focus { col } else { edge },
        0.85,
        2.4,
        if focus { 0.88 } else { 0.55 },
        true,
    );
    fb.ring_aa(
        cx,
        cy,
        rad * 0.52,
        color_rgb(pal.grid),
        0.55,
        0.0,
        0.45,
        false,
    );
    for k in 0..16 {
        let a = TAU * k as f32 / 16.0;
        let inner = if k % 4 == 0 { 0.82 } else { 0.90 };
        let p0 = (cx + rad * inner * a.cos(), cy + rad * inner * a.sin());
        let p1 = (cx + rad * 1.02 * a.cos(), cy + rad * 1.02 * a.sin());
        fb.line_aa(p0, p1, edge, 0.55, 0.0, 0.58, false);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_coil_needle(
    fb: &mut PixelFb,
    pal: &Palette,
    center: (f32, f32),
    rad: f32,
    val: Option<f64>,
    scale: f64,
    col: [u8; 3],
    pulse: f32,
) {
    let (cx, cy) = center;
    let hi = color_rgb(pal.kernel);
    let Some(v) = val else {
        return;
    };
    let frac = (v / scale).clamp(-1.0, 1.0) as f32;
    let span = frac.abs() * std::f32::consts::PI * 0.82;
    let a0 = if frac >= 0.0 {
        -FRAC_PI_2
    } else {
        -FRAC_PI_2 - span
    };
    let arc_col = if frac.abs() > 0.65 {
        color_rgb(pal.alert)
    } else {
        col
    };
    stage25d::draw_arc_band(
        fb,
        center,
        rad * 0.62,
        rad * 0.94,
        a0,
        a0 + span.max(0.05),
        arc_col,
        0.86,
    );
    let needle_a = -FRAC_PI_2 + frac * std::f32::consts::PI * 0.82;
    let tip = (
        cx + rad * 0.84 * needle_a.cos(),
        cy + rad * 0.84 * needle_a.sin(),
    );
    fb.line_aa(center, tip, hi, 1.0, 2.6, 0.94, true);
    fb.dot_glow(cx, cy, col, 2.4, 6.0 + 2.0 * pulse, 0.90, true);
}

#[allow(clippy::too_many_arguments)]
fn draw_strip_lane(
    fb: &mut PixelFb,
    pal: &Palette,
    st: Option<&MagnetometerStation>,
    geom: (f32, f32, f32, f32),
    tspan: (u64, u64),
    scale: f64,
    ctrl: MagnetometerCtrl,
    col: [u8; 3],
) {
    let (x0, x1, cy, half_h) = geom;
    let top = cy - half_h;
    let bot = cy + half_h;
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    stage25d::fill_scan_quad(
        fb,
        [(x0, top), (x1, top), (x1, bot), (x0, bot)],
        color_rgb(pal.night_bg),
        150,
    );
    for (a, b) in [
        ((x0, top), (x1, top)),
        ((x1, top), (x1, bot)),
        ((x1, bot), (x0, bot)),
        ((x0, bot), (x0, top)),
    ] {
        fb.line_aa(a, b, edge, 0.65, 0.0, 0.65, false);
    }
    fb.line_aa((x0, cy), (x1, cy), grid, 0.6, 0.0, 0.55, false);
    for k in 1..4 {
        let gx = x0 + (k as f32 / 4.0) * (x1 - x0);
        fb.line_aa((gx, top), (gx, bot), grid, 0.45, 0.0, 0.30, false);
    }
    let Some(st) = st else {
        return;
    };
    let span = (tspan.1 - tspan.0).max(60) as f32;
    let mut prev: Option<(u64, f32, f32)> = None;
    for i in 0..st.samples.len() {
        let utc = st.samples[i].utc;
        let Some(v) = reading_at(st, i, ctrl) else {
            prev = None;
            continue;
        };
        let x = x0 + ((utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * (x1 - x0);
        let y = cy - ((v / scale).clamp(-1.0, 1.0) as f32) * half_h * 0.88;
        if let Some((pu, px, py)) = prev
            && utc.saturating_sub(pu) <= 120
        {
            stage25d::fill_scan_quad(fb, [(px, py), (x, y), (x, cy), (px, cy)], col, 38);
            fb.line_aa((px, py), (x, y), col, 0.85, 1.8, 0.90, true);
        }
        prev = Some((utc, x, y));
    }
}

fn hodogram_stage(st_state: &SceneState, ctrl: MagnetometerCtrl, w: f32, h: f32) -> StageBox25 {
    let yaw = -0.52 + st_state.camera.yaw_off;
    let pitch = (0.44 + st_state.camera.pitch_off * 0.6).clamp(-0.6, 1.25);
    let bounds = Box3D::new(-0.92, 0.92, -0.82, 0.82, -0.92, 0.92);
    let zoom = (ctrl.zoom_factor() * st_state.camera.zoom).clamp(0.75, 2.0);
    let margin = (14.0 / zoom).clamp(6.0, 26.0);
    StageBox25::fit(yaw, pitch, 5.0, bounds, [margin; 4], w, h)
}

fn draw_hodogram_3d(
    fb: &mut PixelFb,
    pal: &Palette,
    st_state: &SceneState,
    arr: &MagnetometerArray,
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
    pulse: f32,
) {
    let peak = hodogram_peak(arr);
    let stage = hodogram_stage(st_state, ctrl, fb.w as f32, fb.h as f32);
    let key = BackdropKey {
        tag: 426,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            2,
            ctrl.station_focus as u64,
            ctrl.zoom_step as u64,
            u64::from(st_state.camera.yaw_off.to_bits()),
            u64::from(st_state.camera.pitch_off.to_bits()),
            u64::from(st_state.camera.zoom.to_bits()),
        ]),
    };
    cache::get_or_render(fb, key, true, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_hodogram_static(fb, pal, &stage, arr, peak, ctrl.station_focus % 3);
    });
    let origin = stage.pt((0.0, 0.0, 0.0)).0;
    for (idx, st) in arr.iter().enumerate() {
        let Some(st) = st else {
            continue;
        };
        draw_hodogram_cursor(
            fb,
            pal,
            &stage,
            origin,
            st,
            idx,
            peak,
            cursor_utc,
            (ctrl.station_focus % 3) == idx,
            pulse,
        );
    }
}

fn draw_hodogram_static(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    arr: &MagnetometerArray,
    peak: f64,
    focus: usize,
) {
    let grid = color_rgb(pal.grid);
    let sec = color_rgb(pal.secondary);
    stage25d::draw_floor_grid(
        fb,
        stage,
        (-0.95, 0.95),
        (-0.95, 0.95),
        -0.80,
        6,
        6,
        grid,
        0.68,
    );
    stage25d::draw_plane_ring(fb, stage, (0.0, -0.80, 0.0), 0.85, 0.85, sec, 0.65, 0.56, 3);
    stage25d::draw_plane_ring(fb, stage, (0.0, 0.0, 0.0), 0.72, 0.72, sec, 0.60, 0.55, 2);
    // 3D XYZ reference axes radiating from origin
    let origin = stage.pt((0.0, 0.0, 0.0)).0;
    for (end, col) in [
        ((0.92, 0.0, 0.0), color_rgb(pal.primary)),
        ((0.0, 0.0, 0.92), sec),
        ((0.0, 0.78, 0.0), color_rgb(pal.warn)),
    ] {
        let p = stage.pt(end).0;
        fb.line_aa(origin, p, col, 0.65, 1.4, 0.55, true);
    }
    fb.dot_glow(
        origin.0,
        origin.1,
        color_rgb(pal.kernel),
        2.5,
        6.0,
        0.90,
        true,
    );
    for (idx, st) in arr.iter().enumerate() {
        let Some(st) = st else {
            continue;
        };
        draw_hodogram_ribbon(fb, pal, stage, st, idx, peak, idx == focus);
    }
}

fn hodogram_peak(arr: &MagnetometerArray) -> f64 {
    let mut peak = 50.0_f64;
    for st in arr.iter().flatten() {
        for i in 0..st.samples.len() {
            for ax in 0..3 {
                if let Some(v) = st.delta(i, ax) {
                    peak = peak.max(v.abs());
                }
            }
        }
    }
    peak
}

fn draw_hodogram_ribbon(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    st: &MagnetometerStation,
    idx: usize,
    peak: f64,
    focused: bool,
) {
    let col = station_rgb(pal, idx);
    let sec = color_rgb(pal.secondary);
    let inv = 1.0 / peak.max(1.0);
    let mut prev: Option<(f32, f32)> = None;
    let mut prev_s: Option<(f32, f32)> = None;
    let n = st.samples.len().max(1);
    for i in 0..st.samples.len() {
        let (Some(dx), Some(dy), Some(dz)) = (st.delta(i, 0), st.delta(i, 1), st.delta(i, 2))
        else {
            prev = None;
            prev_s = None;
            continue;
        };
        let p3 = ((dx * inv) as f32, (-dz * inv) as f32, (dy * inv) as f32);
        let cur = stage.pt(p3).0;
        let cur_s = stage.pt((p3.0, -0.80, p3.2)).0;
        let age = (i as f32 / n as f32).powf(0.75);
        if focused && let Some(a) = prev_s {
            fb.line_aa(a, cur_s, sec, 0.50, 0.0, 0.24 + 0.16 * age, false);
        }
        if let Some(a) = prev {
            let alpha = (0.24 + 0.72 * age) * if focused { 1.0 } else { 0.62 };
            fb.line_aa(
                a,
                cur,
                col,
                if focused { 1.05 } else { 0.60 },
                2.0,
                alpha,
                true,
            );
        }
        prev = Some(cur);
        prev_s = Some(cur_s);
    }
}

fn station_tip_3d(st: &MagnetometerStation, peak: f64, cursor_utc: u64) -> Option<(f32, f32, f32)> {
    let inv = 1.0 / peak.max(1.0);
    let pos = st
        .samples
        .iter()
        .rposition(|s| s.utc <= cursor_utc && s.nt.iter().all(Option::is_some))?;
    let (dx, dy, dz) = (st.delta(pos, 0)?, st.delta(pos, 1)?, st.delta(pos, 2)?);
    Some(((dx * inv) as f32, (-dz * inv) as f32, (dy * inv) as f32))
}

#[allow(clippy::too_many_arguments)]
fn draw_hodogram_cursor(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    origin: (f32, f32),
    st: &MagnetometerStation,
    idx: usize,
    peak: f64,
    cursor_utc: u64,
    focused: bool,
    pulse: f32,
) {
    let Some(p3) = station_tip_3d(st, peak, cursor_utc) else {
        return;
    };
    let col = station_rgb(pal, idx);
    let hi = color_rgb(pal.kernel);
    stage25d::draw_drop_pillar(fb, stage, p3, -0.80, col, if focused { 0.85 } else { 0.45 });
    let (pt, _) = stage.pt(p3);
    if focused {
        fb.line_aa(origin, pt, hi, 1.05, 2.8, 0.94, true);
        fb.ring_aa(pt.0, pt.1, 7.0 + 3.0 * pulse, hi, 0.9, 2.6, 0.94, true);
    }
    fb.dot_glow(
        pt.0,
        pt.1,
        if focused { hi } else { col },
        2.8,
        7.5,
        0.95,
        true,
    );
}

fn gic_box_px(fw: f32, fh: f32) -> (f32, f32, f32, f32) {
    let x0 = (fw * 0.06).clamp(14.0, 38.0);
    let x1 = fw - (fw * 0.035).clamp(8.0, 22.0);
    let y0 = (fh * 0.06).clamp(10.0, 22.0);
    let y1 = fh - (fh * 0.09).clamp(18.0, 36.0);
    (x0, y0, (x1 - x0).max(20.0), (y1 - y0).max(20.0))
}

fn draw_gic_backdrop(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &MagnetometerArray,
    times: &[u64],
    gbox: (f32, f32, f32, f32),
    max_rate: f64,
) {
    let (x0, y0, pw, ph) = gbox;
    let x1 = x0 + pw;
    let y1 = y0 + ph;
    fb.fill_bg(color_rgb(pal.panel));
    let y_50 = y1 - ((50.0 / max_rate).clamp(0.0, 1.0) as f32) * ph;
    let y_15 = y1 - ((15.0 / max_rate).clamp(0.0, 1.0) as f32) * ph;
    stage25d::fill_bayer_band(
        fb,
        y0 as usize,
        y_50 as usize,
        color_rgb(pal.alert),
        0.24,
        38,
    );
    stage25d::fill_bayer_band(
        fb,
        y_50 as usize,
        y_15 as usize,
        color_rgb(pal.warn),
        0.16,
        26,
    );
    for (rate, col) in [
        (500.0, color_rgb(pal.grid)),
        (200.0, color_rgb(pal.alert)),
        (50.0, color_rgb(pal.alert)),
        (15.0, color_rgb(pal.warn)),
        (0.0, color_rgb(pal.edge)),
    ] {
        if rate <= max_rate {
            let y = y1 - ((rate / max_rate).clamp(0.0, 1.0) as f32) * ph;
            fb.line_aa((x0, y), (x1, y), col, 0.65, 0.0, 0.58, false);
        }
    }
    let grid = color_rgb(pal.grid);
    for k in 1..4 {
        let gx = x0 + (k as f32 / 4.0) * pw;
        fb.line_aa((gx, y0), (gx, y1), grid, 0.45, 0.0, 0.30, false);
    }
    let t0 = *times.first().unwrap_or(&0);
    let span = (*times.last().unwrap_or(&1).max(&(t0 + 60)) - t0) as f32;
    for (idx, st) in arr.iter().enumerate() {
        let Some(st) = st else {
            continue;
        };
        let col = station_rgb(pal, idx);
        for i in 1..st.samples.len() {
            let Some(rate) = st.rate_mag(i) else {
                continue;
            };
            let x =
                x0 + ((st.samples[i].utc.saturating_sub(t0)) as f32 / span).clamp(0.0, 1.0) * pw;
            let y = y1 - ((rate / max_rate).clamp(0.0, 1.0) as f32) * ph;
            fb.line_aa((x, y1), (x, y), col, 0.75, 1.4, 0.76, true);
        }
    }
}

fn draw_gic_rate(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &MagnetometerArray,
    times: &[u64],
    cursor_utc: u64,
    pulse: f32,
) {
    let gbox = gic_box_px(fb.w as f32, fb.h as f32);
    let (x0, y0, pw, ph) = gbox;
    let y1 = y0 + ph;
    let max_rate = gic_peak(arr).max(60.0);
    let t0 = *times.first().unwrap_or(&0);
    let t1 = *times.last().unwrap_or(&1).max(&(t0 + 60));
    let key = BackdropKey {
        tag: 426,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[3, times.len() as u64, t0, t1]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        draw_gic_backdrop(fb, pal, arr, times, gbox, max_rate);
    });
    let span = (t1 - t0) as f32;
    let cx = x0 + ((cursor_utc.saturating_sub(t0)) as f32 / span).clamp(0.0, 1.0) * pw;
    let hi = color_rgb(pal.kernel);
    fb.line_aa((cx, y0), (cx, y1), hi, 0.85, 2.6, 0.85 + 0.1 * pulse, true);
    if let Some(r) = arr[0]
        .as_ref()
        .and_then(|s| s.rate_mag(sample_at(s, cursor_utc)?))
    {
        let py = y1 - ((r / max_rate).clamp(0.0, 1.0) as f32) * ph;
        fb.ring_aa(cx, py, 6.0 + 2.5 * pulse, hi, 0.9, 2.4, 0.94, true);
        fb.dot_glow(cx, py, hi, 2.4, 6.0, 0.96, true);
    }
}

fn gic_peak(arr: &MagnetometerArray) -> f64 {
    let mut peak = 30.0_f64;
    for st in arr.iter().flatten() {
        for i in 1..st.samples.len() {
            if let Some(r) = st.rate_mag(i) {
                peak = peak.max(r);
            }
        }
    }
    peak * 1.1
}

#[allow(clippy::too_many_arguments)]
fn overlay_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    arr: &MagnetometerArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
) {
    if area.width < 36 || area.height < 12 {
        return;
    }
    match ctrl.view {
        MagnetometerView::ArrayDeck => {
            overlay_array_labels(buf, area, arr, times, cursor_utc, ctrl)
        }
        MagnetometerView::Hodogram3D => {
            overlay_hodogram_labels(buf, area, st, arr, cursor_utc, ctrl)
        }
        MagnetometerView::GicRate => overlay_gic_labels(buf, area, arr, times, cursor_utc),
    }
}

fn put_lbl(buf: &mut Buffer, area: Rect, rx: f32, ry: f32, text: &str, sty: ratatui::style::Style) {
    let x = area.x + (rx.round().max(1.0) as u16).min(area.width.saturating_sub(2));
    let y = area.y + (ry.round().max(0.0) as u16).min(area.height.saturating_sub(1));
    let max_w = area.right().saturating_sub(x);
    if max_w >= 3 {
        write(buf, Rect::new(x, y, max_w, 1), text, sty);
    }
}

fn overlay_array_labels(
    buf: &mut Buffer,
    area: Rect,
    arr: &MagnetometerArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
) {
    let scale = max_abs_scale(arr, ctrl);
    let unit = if ctrl.rate_mode { "nT/m" } else { "nT" };
    let lx = f32::from(area.width) * 0.255;
    let cx = f32::from(area.width) * 0.07;
    for (i, slot) in arr.iter().enumerate() {
        let y_head = f32::from(area.height) * (0.055 + i as f32 * 0.305);
        put_lbl(
            buf,
            area,
            lx,
            y_head,
            &format!("{} {}  (+/-{scale:.0} {unit})", CODES[i], NAMES[i]),
            bold(station_ink(i)),
        );
        let cur_str = slot
            .as_ref()
            .and_then(|s| reading_at(s, sample_at(s, cursor_utc)?, ctrl))
            .map_or_else(|| "--".into(), |v| format!("{v:+.0} {unit}"));
        let y_coil = f32::from(area.height) * (0.295 + i as f32 * 0.305);
        put_lbl(buf, area, cx, y_coil, &cur_str, bold(station_ink(i)));
    }
    overlay_utc_ticks(buf, area, times, 0.25, 0.965, f32::from(area.height) * 0.94);
}

fn overlay_utc_ticks(buf: &mut Buffer, area: Rect, times: &[u64], u0: f32, u1: f32, y_row: f32) {
    let (Some(&t0), Some(&t1)) = (times.first(), times.last()) else {
        return;
    };
    let span = t1.saturating_sub(t0);
    for k in 0..=4 {
        let f = k as f32 / 4.0;
        let ts = t0 + ((span as f64) * f64::from(f)).round() as u64;
        let lbl = format_utc(ts, "%H:%MZ");
        let x = f32::from(area.width) * (u0 + f * (u1 - u0)) - if k == 4 { 6.0 } else { 0.0 };
        put_lbl(buf, area, x, y_row, &lbl, fg(MUTED));
    }
}

fn overlay_hodogram_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    arr: &MagnetometerArray,
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
) {
    let caps = kitty::runtime_caps();
    let (cw, ch) = (f32::from(caps.cell_w.max(1)), f32::from(caps.cell_h.max(1)));
    let stage = hodogram_stage(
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
        "3D PERTURBATION VECTOR (dX, dY, dZ nT) | DRAG TO ORBIT",
        fg(TEAL),
    );
    for (p3, txt, col) in [
        ((0.96, 0.0, 0.0), "+dX N", MINT),
        ((0.0, 0.0, 0.96), "+dY E", TEAL),
        ((0.0, 0.84, 0.0), "-dZ UP", AMBER),
    ] {
        let pt = stage.pt(p3).0;
        put_lbl(buf, area, pt.0 / cw + 0.5, pt.1 / ch, txt, fg(col));
    }
    let peak = hodogram_peak(arr);
    for (idx, slot) in arr.iter().enumerate() {
        let Some(s) = slot.as_ref() else {
            continue;
        };
        if let Some(p3) = station_tip_3d(s, peak, cursor_utc) {
            let pt = stage.pt(p3).0;
            let dy = match idx {
                1 => 0.9,
                2 => -1.1,
                _ => -0.6,
            };
            put_lbl(
                buf,
                area,
                pt.0 / cw + 1.5,
                pt.1 / ch + dy,
                CODES[idx],
                bold(station_ink(idx)),
            );
        }
    }
}

fn overlay_gic_labels(
    buf: &mut Buffer,
    area: Rect,
    arr: &MagnetometerArray,
    times: &[u64],
    cursor_utc: u64,
) {
    let caps = kitty::runtime_caps();
    let (cw, ch) = (f32::from(caps.cell_w.max(1)), f32::from(caps.cell_h.max(1)));
    let gbox = gic_box_px(f32::from(area.width) * cw, f32::from(area.height) * ch);
    let (x0, y0, pw, ph) = gbox;
    let y1 = y0 + ph;
    let max_rate = gic_peak(arr).max(60.0);
    put_lbl(
        buf,
        area,
        2.0,
        1.0,
        &format!("GIC INDUCTION RATE |dB/dt| (PEAK {max_rate:.0} nT/m | CMO / BOU / TUC)"),
        bold(CORAL),
    );
    for (rate, txt, col) in [
        (500.0, "500 nT/m", MUTED),
        (200.0, "200 nT/m EXTREME", CORAL),
        (50.0, "50 nT/m SEVERE GIC", CORAL),
        (15.0, "15 nT/m ACTIVE", AMBER),
    ] {
        if rate <= max_rate * 0.96 {
            let y = (y1 - ((rate / max_rate) as f32) * ph) / ch;
            put_lbl(buf, area, x0 / cw + 0.8, y - 0.8, txt, fg(col));
        }
    }
    if let (Some(&t0), Some(&t1)) = (times.first(), times.last()) {
        let span = t1.saturating_sub(t0).max(60) as f32;
        let cx = (x0 + ((cursor_utc.saturating_sub(t0)) as f32 / span).clamp(0.0, 1.0) * pw) / cw;
        if let Some(r) = arr[0]
            .as_ref()
            .and_then(|s| s.rate_mag(sample_at(s, cursor_utc)?))
        {
            let py = (y1 - ((r / max_rate).clamp(0.0, 1.0) as f32) * ph) / ch;
            let tag = format!("CMO {r:.1} nT/m");
            let tx = if cx + 16.0 > f32::from(area.width) {
                (cx - 15.0).max(2.0)
            } else {
                cx + 1.5
            };
            put_lbl(buf, area, tx, py - 0.8, &tag, bold(MINT));
        }
    }
    overlay_utc_ticks(
        buf,
        area,
        times,
        x0 / (f32::from(area.width) * cw),
        (x0 + pw) / (f32::from(area.width) * cw),
        y1 / ch + 0.5,
    );
}

fn render_text_fallback(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    arr: &MagnetometerArray,
    cursor_utc: u64,
    ctrl: MagnetometerCtrl,
) {
    if area.height < 4 || area.width < 20 {
        return;
    }
    let scale = max_abs_scale(arr, ctrl);
    let ch = if st.ascii { '#' } else { '█' };
    for i in 0..3 {
        let y = area.y + 1 + i as u16 * 2;
        if y >= area.bottom() {
            break;
        }
        let val = arr[i]
            .as_ref()
            .and_then(|s| reading_at(s, sample_at(s, cursor_utc)?, ctrl))
            .unwrap_or(0.0);
        let len = ((val.abs() / scale).clamp(0.0, 1.0) * f64::from(area.width.saturating_sub(16)))
            .round() as usize;
        let bar: String = std::iter::repeat_n(ch, len.max(1)).collect();
        write(
            buf,
            Rect::new(area.x + 1, y, area.width.saturating_sub(2), 1),
            &format!("{} {:+6.0} {bar}", CODES[i], val),
            fg(station_ink(i)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_magnetometer_views_without_panic() {
        let mut snap = Snapshot::default();
        crate::providers::demo_magnetometer(&mut snap);
        let mut map = BTreeMap::new();
        map.insert("magnetometer".to_string(), snap);
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let arr = map["magnetometer"].magnetometer.as_deref().unwrap();
        let times = common_times(Some(arr));
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 32));
        render(&mut buf, Rect::new(0, 0, 120, 32), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let pal = theme::pal();
        for view in [
            MagnetometerView::ArrayDeck,
            MagnetometerView::Hodogram3D,
            MagnetometerView::GicRate,
        ] {
            let ctrl = MagnetometerCtrl {
                view,
                ..MagnetometerCtrl::default()
            };
            draw_gpu_canvas(&mut fb, &pal, &st, arr, &times, times[180], ctrl, 15);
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
