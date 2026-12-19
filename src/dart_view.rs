//! HOLOCORE v3 NOAA NDBC/NCEI DART Deep-Ocean Tsunami Array:
//! live Pacific/Cascadia bottom-pressure buoys (`46404`, `46407`, `46411`) with
//! M2/K1 harmonic tidal detrending + authentic March 11, 2011 Tohoku M9.1 benchmark,
//! Pacific bathymetry wavefront map, interactive 3D abyssal column, and arrival-lag bench.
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
    providers::{DartArray, DartBuoy, DartSample, dart_reference_tohoku},
    radar_view::backdrop_is_land,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{DartCtrl, DartView},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::TAU;
use std::sync::Arc;

const RAIL_W: u16 = 34;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DartClick {
    View(DartView),
    Buoy(usize),
    CycleMode,
    ToggleTour,
}

fn dart_ctrl(st: &SceneState) -> DartCtrl {
    st.tracking.map(|t| t.dart).unwrap_or_default()
}

pub(crate) fn resolved_array(snap: Option<&Snapshot>, ctrl: DartCtrl) -> Option<Arc<DartArray>> {
    if ctrl.tohoku_ref {
        return Some(dart_reference_tohoku());
    }
    snap.and_then(|s| s.dart.clone())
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

fn buoy_rgb(pal: &Palette, idx: usize) -> [u8; 3] {
    match idx {
        0 => color_rgb(pal.primary),
        1 => color_rgb(pal.secondary),
        _ => color_rgb(pal.warn),
    }
}

fn buoy_ink(idx: usize) -> Color {
    match idx {
        0 => MINT,
        1 => TEAL,
        _ => AMBER,
    }
}

fn sample_at(buoy: &DartBuoy, utc: u64) -> Option<&DartSample> {
    if buoy.samples.is_empty() {
        return None;
    }
    let pos = buoy.samples.partition_point(|s| s.utc <= utc);
    buoy.samples.get(pos.saturating_sub(1))
}

fn alert_level(max_res: f64) -> (String, Color) {
    if max_res >= 0.50 {
        ("MAJOR TSUNAMI".into(), CORAL)
    } else if max_res >= 0.20 {
        ("TSUNAMI WARNING".into(), CORAL)
    } else if max_res >= 0.05 {
        ("WAVE ADVISORY".into(), AMBER)
    } else {
        ("DEEP-OCEAN CALM".into(), MINT)
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let snap = st.snapshots.get("dart");
    let ctrl = dart_ctrl(st);
    let arr = resolved_array(snap, ctrl);
    draw_header(buf, r, st, snap, arr.as_deref(), ctrl);
    let Some(arr) = arr else {
        let msg = if snap.is_some_and(|s| s.error.is_some()) {
            " NOAA NDBC DART FEED UNAVAILABLE"
        } else {
            " AWAITING NOAA DART TSUNAMI ARRAY"
        };
        write(buf, row(r, 2), msg, bold(AMBER));
        return;
    };
    let times = arr.common_times();
    if times.is_empty() {
        write(buf, row(r, 2), " NO DART WATER-COLUMN SAMPLES", fg(MUTED));
        return;
    }
    let cursor_utc = ctrl.resolved_utc(&times, st.tick);
    draw_subbar(buf, r, &arr, cursor_utc, ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, &arr, &times, cursor_utc, ctrl);
}

fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: Option<&Snapshot>,
    arr: Option<&DartArray>,
    ctrl: DartCtrl,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " NOAA DART / TSUNAMI ARRAY", bold(TEAL));
    if r.width >= 76 {
        let x0 = head.x + 28;
        write(
            buf,
            Rect::new(x0, head.y, 14, 1),
            " TSUNAMI WAVE ",
            pill_style(ctrl.view == DartView::TsunamiWave),
        );
        write(
            buf,
            Rect::new(x0 + 15, head.y, 15, 1),
            " 3D BATHYMETRY ",
            pill_style(ctrl.view == DartView::Bathymetry3D),
        );
        write(
            buf,
            Rect::new(x0 + 31, head.y, 14, 1),
            " WAVE SPECTRA ",
            pill_style(ctrl.view == DartView::WaveSpectra),
        );
    }
    draw_status_badge(buf, r, st.demo, snap, arr, ctrl);
}

fn draw_status_badge(
    buf: &mut Buffer,
    r: Rect,
    demo: bool,
    snap: Option<&Snapshot>,
    arr: Option<&DartArray>,
    ctrl: DartCtrl,
) {
    let (badge, col) = if ctrl.tohoku_ref {
        (" [REF] 2011 TOHOKU ", CORAL)
    } else if arr.is_none() {
        (" [OFFLINE] ", AMBER)
    } else if demo || arr.is_some_and(|a| !a.live) {
        (" [DEMO] 2011 TOHOKU ", AMBER)
    } else if snap.is_some_and(|s| s.error.is_some()) {
        (" [CACHED] NDBC DART ", AMBER)
    } else {
        (" [LIVE] NDBC DART ", MINT)
    };
    if r.width >= 96 {
        right(buf, row(r, 0), badge, bold(col));
    } else if r.height > 1 {
        write(buf, row(r, 1), badge, bold(col));
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, arr: &DartArray, cursor_utc: u64, ctrl: DartCtrl) {
    if r.height < 3 {
        return;
    }
    let mut vals = String::new();
    for b in arr.buoys.iter().flatten() {
        let res = sample_at(b, cursor_utc)
            .and_then(|s| s.residual_m)
            .map_or_else(|| "--".into(), |v| format!("{:+5.1}cm", v * 100.0));
        vals.push_str(&format!(" {} {res}", b.id));
    }
    let mode = if ctrl.raw_column {
        "RAW+TIDE"
    } else {
        "RESIDUAL"
    };
    let left = format!(
        " {} | {mode} |{vals}",
        format_utc(cursor_utc, "%Y-%m-%d %H:%MZ")
    );
    let max_res = arr.max_abs_residual();
    write(
        buf,
        row(r, 1),
        &left,
        bold(if max_res >= 0.20 { CORAL } else { MINT }),
    );
    if r.width >= 92 {
        let lock = if ctrl.tour_disabled || ctrl.pinned_utc.is_some() {
            "LOCK"
        } else {
            "SWEEP"
        };
        let fid = arr.buoys[ctrl.buoy_focus % 3]
            .as_ref()
            .map_or("--", |b| b.id.as_str());
        right(buf, row(r, 1), &format!(" BPR {fid} / {lock} "), fg(TEAL));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    arr: &DartArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: DartCtrl,
) {
    let wide = r.width >= 100 && r.height >= 16;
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
        draw_buoy_rail(buf, rail, st.ascii, arr, cursor_utc, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 90 {
        " A/D View / W/S Time / F Tohoku-Raw / T Tour-Lock / Drag 3D Orbit / +/- Zoom | NOAA DART"
    } else {
        " A/D View / W/S Time / F Mode / T Lock"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_buoy_rail(
    buf: &mut Buffer,
    r: Rect,
    ascii: bool,
    arr: &DartArray,
    cursor_utc: u64,
    ctrl: DartCtrl,
) {
    let mode = if ctrl.raw_column {
        "RAW COLUMN + TIDE"
    } else {
        "TSUNAMI RESIDUAL"
    };
    write(buf, row(r, 0), &format!(" MODE: {mode}"), bold(TEAL));
    for (i, slot) in arr.buoys.iter().enumerate() {
        let y = 2 + i as u16 * 5;
        if y + 4 >= r.height {
            break;
        }
        draw_buoy_card(buf, r, y, i, slot.as_ref(), cursor_utc, ctrl);
    }
    if r.height >= 28 {
        draw_tsunami_diagnostics(buf, r, 18, ascii, arr, cursor_utc);
    }
    let foot_y = r.height.saturating_sub(1);
    if foot_y > 16 {
        let lock = if ctrl.tour_disabled || ctrl.pinned_utc.is_some() {
            " MODE   LOCKED (T) | F REF/RAW"
        } else {
            " MODE   SWEEP (T LOCK) | F REF"
        };
        write(buf, row(r, foot_y), lock, fg(TEAL));
    }
}

fn draw_buoy_card(
    buf: &mut Buffer,
    r: Rect,
    y: u16,
    idx: usize,
    buoy: Option<&DartBuoy>,
    cursor_utc: u64,
    ctrl: DartCtrl,
) {
    let focus = (ctrl.buoy_focus % 3) == idx;
    let mark = if focus { ">" } else { " " };
    let Some(b) = buoy else {
        write(
            buf,
            row(r, y),
            &format!(" {mark}BUOY {} OFFLINE", idx + 1),
            fg(AMBER),
        );
        return;
    };
    let head = format!(" {mark}DART {} {}", b.id, b.name);
    let hsty = if focus {
        theme::selected()
    } else {
        bold(buoy_ink(idx))
    };
    write(buf, row(r, y), &head, hsty);
    let s = sample_at(b, cursor_utc);
    let res = s.and_then(|x| x.residual_m);
    let res_str = res.map_or_else(|| "   --".into(), |v| format!("{:+6.2} m", v));
    let res_col = match res.map(f64::abs) {
        Some(v) if v >= 0.20 => CORAL,
        Some(v) if v >= 0.05 => AMBER,
        _ => MINT,
    };
    let ev = if s.is_some_and(|x| x.event_mode) {
        " [EVENT!]"
    } else {
        ""
    };
    write(
        buf,
        row(r, y + 1),
        &format!("   RESID  {res_str}{ev}"),
        bold(res_col),
    );
    let obs = s
        .and_then(|x| x.observed_m)
        .map_or_else(|| "--".into(), |v| format!("{v:8.3} m"));
    write(buf, row(r, y + 2), &format!("   COL    {obs}"), fg(TEAL));
    write(
        buf,
        row(r, y + 3),
        &format!(
            "   {:.1}N {:.1}E | DEPTH {}m",
            b.lat,
            b.lon.abs(),
            b.depth_m
        ),
        fg(MUTED),
    );
}

fn draw_tsunami_diagnostics(
    buf: &mut Buffer,
    r: Rect,
    y0: u16,
    ascii: bool,
    arr: &DartArray,
    cursor_utc: u64,
) {
    let max_res = arr.max_abs_residual();
    let (status, col) = alert_level(max_res);
    write(buf, row(r, y0), " TSUNAMI DIAGNOSTICS", bold(TEAL));
    write(
        buf,
        row(r, y0 + 1),
        &format!(" ALERT   {status}"),
        bold(col),
    );
    write(
        buf,
        row(r, y0 + 2),
        &format!(" PEAK    {:+.2} m ({:.0} cm)", max_res, max_res * 100.0),
        fg(col),
    );
    if y0 + 8 >= r.height {
        return;
    }
    write(
        buf,
        row(r, y0 + 4),
        " WAVE AMPLITUDE NOW (|RES|)",
        bold(TEAL),
    );
    let (on, off) = if ascii { ('#', '-') } else { ('█', '░') };
    let scale = max_res.max(0.05);
    for (i, slot) in arr.buoys.iter().enumerate() {
        let Some(b) = slot.as_ref() else {
            continue;
        };
        let cur = sample_at(b, cursor_utc)
            .and_then(|s| s.residual_m)
            .unwrap_or(0.0);
        let fill = ((cur.abs() / scale).clamp(0.0, 1.0) * 12.0).round() as usize;
        let bar: String = std::iter::repeat_n(on, fill)
            .chain(std::iter::repeat_n(off, 12 - fill))
            .collect();
        let line = format!(" {} {bar} {:+5.0}cm", b.id, cur * 100.0);
        write(buf, row(r, y0 + 5 + i as u16), &line, fg(buoy_ink(i)));
    }
}

fn pick_header_pill(col: u16, row_y: u16, r: Rect) -> Option<DartClick> {
    if row_y != r.y || r.width < 76 {
        return None;
    }
    let x0 = r.x + 28;
    if (x0..x0 + 14).contains(&col) {
        Some(DartClick::View(DartView::TsunamiWave))
    } else if (x0 + 15..x0 + 30).contains(&col) {
        Some(DartClick::View(DartView::Bathymetry3D))
    } else if (x0 + 31..x0 + 45).contains(&col) {
        Some(DartClick::View(DartView::WaveSpectra))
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

pub(crate) fn pick_click(col: u16, row_y: u16, r: Rect) -> Option<DartClick> {
    if let Some(hit) = pick_header_pill(col, row_y, r) {
        return Some(hit);
    }
    let (rel, rail_h) = rail_rel_row(col, row_y, r)?;
    if rel == 0 {
        return Some(DartClick::CycleMode);
    }
    if rel + 1 == rail_h {
        return Some(DartClick::ToggleTour);
    }
    if (2..17).contains(&rel) {
        return Some(DartClick::Buoy(((rel - 2) / 5).min(2) as usize));
    }
    None
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    arr: &DartArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: DartCtrl,
) {
    let pal = theme::pal();
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let sig = holo::sig_hash(&[
        0x4441_5254_5633,
        times.len() as u64,
        cursor_utc,
        ctrl.view as u64,
        u64::from(ctrl.tohoku_ref),
        u64::from(ctrl.raw_column),
        ctrl.buoy_focus as u64,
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
    render_text_fallback(buf, area, st, arr, cursor_utc);
}

#[allow(clippy::too_many_arguments)]
fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    arr: &DartArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: DartCtrl,
    pulse_tick: u64,
) {
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * TAU).sin();
    match ctrl.view {
        DartView::TsunamiWave => draw_tsunami_wave(fb, pal, arr, times, cursor_utc, ctrl, pulse),
        DartView::Bathymetry3D => {
            draw_bathymetry_3d(fb, pal, st, arr, times, cursor_utc, ctrl, pulse)
        }
        DartView::WaveSpectra => draw_wave_spectra(fb, pal, arr, times, cursor_utc, ctrl, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn basin_bounds(arr: &DartArray) -> (f64, f64, f64, f64) {
    if arr.epicenter.is_some() {
        (25.0, 50.0, 128.0, 162.0)
    } else {
        (33.0, 52.0, -138.0, -118.0)
    }
}

fn map_geo_pt(
    lat: f64,
    lon: f64,
    bounds: (f64, f64, f64, f64),
    mbox: (f32, f32, f32, f32),
) -> (f32, f32) {
    let (lat0, lat1, lon0, lon1) = bounds;
    let (x0, y0, w, h) = mbox;
    let u = ((lon - lon0) / (lon1 - lon0)).clamp(0.0, 1.0) as f32;
    let v = ((lat1 - lat) / (lat1 - lat0)).clamp(0.0, 1.0) as f32;
    (x0 + u * w, y0 + v * h)
}

fn draw_basin_map_static(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DartArray,
    mbox: (f32, f32, f32, f32),
) {
    let (x0, y0, mw, mh) = mbox;
    let bounds = basin_bounds(arr);
    let (lat0, lat1, lon0, lon1) = bounds;
    let ocean = color_rgb(pal.night_bg);
    let land = stage25d::lerp_rgb(ocean, color_rgb(pal.secondary), 0.34);
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    let ix0 = x0.max(0.0) as usize;
    let ix1 = ((x0 + mw) as usize).min(fb.w);
    let iy0 = y0.max(0.0) as usize;
    let iy1 = ((y0 + mh) as usize).min(fb.h);
    for py in (iy0..iy1).step_by(2) {
        let lat = lat1 - ((py as f32 - y0) / mh.max(1.0)) as f64 * (lat1 - lat0);
        let scan = if (py / 2).is_multiple_of(2) {
            1.0
        } else {
            0.86
        };
        for px in (ix0..ix1).step_by(2) {
            let lon = lon0 + ((px as f32 - x0) / mw.max(1.0)) as f64 * (lon1 - lon0);
            let rgb = if backdrop_is_land(lat, lon) {
                land
            } else {
                ocean
            };
            fb.blend_block_u8(px, py, 2, stage25d::scale_rgb(rgb, scan), 240);
        }
    }
    for k in 1..4 {
        let f = k as f32 / 4.0;
        fb.line_aa(
            (x0 + f * mw, y0),
            (x0 + f * mw, y0 + mh),
            grid,
            0.45,
            0.0,
            0.35,
            false,
        );
        fb.line_aa(
            (x0, y0 + f * mh),
            (x0 + mw, y0 + f * mh),
            grid,
            0.45,
            0.0,
            0.35,
            false,
        );
    }
    for (a, b) in [
        ((x0, y0), (x0 + mw, y0)),
        ((x0 + mw, y0), (x0 + mw, y0 + mh)),
        ((x0 + mw, y0 + mh), (x0, y0 + mh)),
        ((x0, y0 + mh), (x0, y0)),
    ] {
        fb.line_aa(a, b, edge, 0.70, 0.0, 0.75, false);
    }
}

fn buoy_scale(arr: &DartArray, ctrl: DartCtrl) -> f64 {
    if ctrl.raw_column {
        let mut peak = 0.25_f64;
        for b in arr.buoys.iter().flatten() {
            let mean = b.samples.first().map_or(0.0, |s| s.fitted_m);
            for s in &b.samples {
                if let Some(o) = s.observed_m {
                    peak = peak.max((o - mean).abs());
                }
            }
        }
        peak * 1.15
    } else {
        (arr.max_abs_residual() * 1.12).max(0.06)
    }
}

fn sample_plot_val(b: &DartBuoy, s: &DartSample, ctrl: DartCtrl) -> Option<f64> {
    if ctrl.raw_column {
        let base = b.samples.first()?.fitted_m;
        Some(s.observed_m? - base)
    } else {
        s.residual_m
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_dart_lane_static(
    fb: &mut PixelFb,
    pal: &Palette,
    buoy: Option<&DartBuoy>,
    geom: (f32, f32, f32, f32),
    tspan: (u64, u64),
    scale: f64,
    ctrl: DartCtrl,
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
        155,
    );
    for (a, b) in [
        ((x0, top), (x1, top)),
        ((x1, top), (x1, bot)),
        ((x1, bot), (x0, bot)),
        ((x0, bot), (x0, top)),
    ] {
        fb.line_aa(a, b, edge, 0.65, 0.0, 0.68, false);
    }
    fb.line_aa((x0, cy), (x1, cy), grid, 0.6, 0.0, 0.58, false);
    for k in 1..4 {
        let gx = x0 + (k as f32 / 4.0) * (x1 - x0);
        fb.line_aa((gx, top), (gx, bot), grid, 0.45, 0.0, 0.30, false);
    }
    let Some(b) = buoy else {
        return;
    };
    let span = (tspan.1 - tspan.0).max(60) as f32;
    let base = b.samples.first().map_or(0.0, |s| s.fitted_m);
    let mut prev: Option<(f32, f32)> = None;
    let mut prev_fit: Option<(f32, f32)> = None;
    for (i, s) in b.samples.iter().enumerate() {
        let x = x0 + ((s.utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * (x1 - x0);
        if ctrl.raw_column {
            let fy = cy - (((s.fitted_m - base) / scale).clamp(-1.0, 1.0) as f32) * half_h * 0.88;
            if let Some(pf) = prev_fit
                && i.is_multiple_of(2)
            {
                fb.line_aa(pf, (x, fy), color_rgb(pal.muted), 0.65, 0.0, 0.60, false);
            }
            prev_fit = Some((x, fy));
        }
        let Some(v) = sample_plot_val(b, s, ctrl) else {
            prev = None;
            continue;
        };
        let y = cy - ((v / scale).clamp(-1.0, 1.0) as f32) * half_h * 0.88;
        if let Some((px, py)) = prev {
            let seg_col = if !ctrl.raw_column && v >= 0.25 {
                color_rgb(pal.alert)
            } else {
                col
            };
            stage25d::fill_scan_quad(fb, [(px, py), (x, y), (x, cy), (px, cy)], seg_col, 44);
            fb.line_aa((px, py), (x, y), seg_col, 0.90, 1.8, 0.92, true);
        }
        prev = Some((x, y));
    }
}

fn draw_tsunami_wave(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DartArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: DartCtrl,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let mbox = (w * 0.025, h * 0.08, w * 0.39, h * 0.82);
    let lane_x0 = w * 0.44;
    let lane_x1 = w * 0.97;
    let t0 = *times.first().unwrap_or(&0);
    let t1 = *times.last().unwrap_or(&1).max(&(t0 + 60));
    let scale = buoy_scale(arr, ctrl);
    let key = BackdropKey {
        tag: 428,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            1,
            times.len() as u64,
            t0,
            t1,
            u64::from(ctrl.tohoku_ref),
            u64::from(ctrl.raw_column),
        ]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_basin_map_static(fb, pal, arr, mbox);
        for (i, slot) in arr.buoys.iter().enumerate() {
            let cy = h * (0.19 + i as f32 * 0.30);
            let half_h = h * 0.115;
            draw_dart_lane_static(
                fb,
                pal,
                slot.as_ref(),
                (lane_x0, lane_x1, cy, half_h),
                (t0, t1),
                scale,
                ctrl,
                buoy_rgb(pal, i),
            );
        }
    });
    draw_basin_beacons(fb, pal, arr, mbox, cursor_utc, scale, pulse);
    draw_lane_cursors(
        fb,
        pal,
        arr,
        (lane_x0, lane_x1),
        (t0, t1),
        cursor_utc,
        scale,
        ctrl,
        pulse,
    );
}

fn draw_basin_beacons(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DartArray,
    mbox: (f32, f32, f32, f32),
    cursor_utc: u64,
    scale: f64,
    pulse: f32,
) {
    let bounds = basin_bounds(arr);
    let hi = color_rgb(pal.kernel);
    if let Some((elat, elon)) = arr.epicenter {
        let (ex, ey) = map_geo_pt(elat, elon, bounds, mbox);
        let alert = color_rgb(pal.alert);
        let sec = color_rgb(pal.secondary);
        // Physical shallow-water tsunami propagation front (c = sqrt(g*H) ~ 220 m/s) since 05:46:24Z
        const QUAKE_UTC: u64 = 1_299_822_384;
        if cursor_utc > QUAKE_UTC {
            let elapsed_s = (cursor_utc - QUAKE_UTC) as f64;
            let deg_r = (elapsed_s * 0.220) / 111.32;
            let px_per_deg = mbox.3 / (bounds.1 - bounds.0).max(1.0) as f32;
            let front_r = (deg_r as f32 * px_per_deg).min(mbox.2 * 1.1);
            if front_r > 6.0 {
                fb.ring_aa(ex, ey, front_r, alert, 1.05, 3.0, 0.68, true);
                if front_r > 26.0 {
                    fb.ring_aa(ex, ey, front_r * 0.72, sec, 0.70, 1.8, 0.36, true);
                }
                if front_r > 52.0 {
                    fb.ring_aa(ex, ey, front_r * 0.44, sec, 0.55, 1.2, 0.24, true);
                }
            }
        }
        fb.ring_aa(
            ex,
            ey,
            8.0 + 14.0 * pulse,
            alert,
            0.85,
            2.2,
            0.78 * (1.0 - 0.4 * pulse),
            true,
        );
        fb.ring_aa(
            ex,
            ey,
            16.0 + 26.0 * ((pulse + 0.5) % 1.0),
            alert,
            0.65,
            1.6,
            0.45,
            true,
        );
        fb.dot_glow(ex, ey, hi, 3.0, 8.0, 0.95, true);
    }
    for (i, slot) in arr.buoys.iter().enumerate() {
        let Some(b) = slot.as_ref() else {
            continue;
        };
        let (bx, by) = map_geo_pt(b.lat, b.lon, bounds, mbox);
        let col = buoy_rgb(pal, i);
        let res = sample_at(b, cursor_utc)
            .and_then(|s| s.residual_m)
            .unwrap_or(0.0);
        let amp = (res.abs() / scale.max(0.05)).clamp(0.0, 1.0) as f32;
        let ring_r = 6.0 + 22.0 * amp + 5.0 * pulse;
        fb.ring_aa(
            bx,
            by,
            ring_r,
            if amp > 0.35 {
                color_rgb(pal.alert)
            } else {
                col
            },
            0.85,
            2.4,
            0.82,
            true,
        );
        fb.dot_glow(bx, by, hi, 2.6, 6.5, 0.96, true);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_lane_cursors(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DartArray,
    xs: (f32, f32),
    tspan: (u64, u64),
    cursor_utc: u64,
    scale: f64,
    ctrl: DartCtrl,
    pulse: f32,
) {
    let h = fb.h as f32;
    let u = ((cursor_utc.saturating_sub(tspan.0)) as f32 / (tspan.1 - tspan.0).max(60) as f32)
        .clamp(0.0, 1.0);
    let cx = xs.0 + u * (xs.1 - xs.0);
    let hi = color_rgb(pal.kernel);
    fb.line_aa(
        (cx, h * 0.06),
        (cx, h * 0.91),
        color_rgb(pal.reticle),
        0.75,
        2.4,
        0.82,
        true,
    );
    for (i, slot) in arr.buoys.iter().enumerate() {
        let Some(b) = slot.as_ref() else {
            continue;
        };
        let Some(v) = sample_at(b, cursor_utc).and_then(|s| sample_plot_val(b, s, ctrl)) else {
            continue;
        };
        let cy = h * (0.19 + i as f32 * 0.30);
        let half_h = h * 0.115;
        let py = cy - ((v / scale).clamp(-1.0, 1.0) as f32) * half_h * 0.88;
        fb.ring_aa(cx, py, 5.5 + 2.5 * pulse, hi, 0.85, 2.2, 0.94, true);
        fb.dot_glow(cx, py, hi, 2.2, 5.5, 0.96, true);
    }
}

fn bathy_stage(st: &SceneState, ctrl: DartCtrl, w: f32, h: f32) -> StageBox25 {
    let yaw = -0.46 + st.camera.yaw_off;
    let pitch = (0.38 + st.camera.pitch_off * 0.6).clamp(-0.4, 1.25);
    let bounds = Box3D::new(-1.05, 1.05, -0.82, 0.82, -0.95, 0.95);
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 2.0);
    let margin = (14.0 / zoom).clamp(6.0, 26.0);
    StageBox25::fit(yaw, pitch, 5.0, bounds, [margin; 4], w, h)
}

#[allow(clippy::too_many_arguments)]
fn draw_bathymetry_3d(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    arr: &DartArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: DartCtrl,
    pulse: f32,
) {
    let stage = bathy_stage(st, ctrl, fb.w as f32, fb.h as f32);
    let t0 = *times.first().unwrap_or(&0);
    let t1 = *times.last().unwrap_or(&1).max(&(t0 + 60));
    let scale = (arr.max_abs_residual() * 1.10).max(0.06);
    let key = BackdropKey {
        tag: 428,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            2,
            times.len() as u64,
            t0,
            t1,
            u64::from(ctrl.tohoku_ref),
            ctrl.zoom_step as u64,
            u64::from(st.camera.yaw_off.to_bits()),
            u64::from(st.camera.pitch_off.to_bits()),
            u64::from(st.camera.zoom.to_bits()),
        ]),
    };
    cache::get_or_render(fb, key, true, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_bathy_static(fb, pal, &stage, arr, (t0, t1), scale);
    });
    draw_bathy_cursor(fb, pal, &stage, arr, (t0, t1), cursor_utc, scale, pulse);
}

fn draw_bathy_static(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    arr: &DartArray,
    tspan: (u64, u64),
    scale: f64,
) {
    let grid = color_rgb(pal.grid);
    let sec = color_rgb(pal.secondary);
    // Abyssal seafloor grid (-0.75) + ocean surface frame (+0.32)
    stage25d::draw_floor_grid(
        fb,
        stage,
        (-1.0, 1.0),
        (-0.85, 0.85),
        -0.75,
        8,
        6,
        grid,
        0.65,
    );
    stage25d::draw_floor_grid(fb, stage, (-1.0, 1.0), (-0.85, 0.85), 0.32, 4, 3, sec, 0.34);
    let span = (tspan.1 - tspan.0).max(60) as f32;
    for (i, slot) in arr.buoys.iter().enumerate() {
        let Some(b) = slot.as_ref() else {
            continue;
        };
        let z_lane = -0.58 + i as f32 * 0.58;
        let col = buoy_rgb(pal, i);
        let mut prev: Option<(f32, f32)> = None;
        let mut prev_base: Option<(f32, f32)> = None;
        let step = (b.samples.len() / 140).max(1);
        for s in b.samples.iter().step_by(step) {
            let Some(res) = s.residual_m else {
                prev = None;
                prev_base = None;
                continue;
            };
            let wx = -0.98 + ((s.utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * 1.96;
            let wy = 0.32 + ((res / scale).clamp(-1.0, 1.0) as f32) * 0.44;
            let cur = stage.pt((wx, wy, z_lane)).0;
            let base = stage.pt((wx, 0.32, z_lane)).0;
            if let (Some(a), Some(ab)) = (prev, prev_base) {
                let c = if res >= 0.25 {
                    color_rgb(pal.alert)
                } else {
                    col
                };
                stage25d::fill_scan_quad(fb, [a, cur, base, ab], c, 48);
                fb.line_aa(a, cur, c, 1.05, 2.2, 0.92, true);
            }
            prev = Some(cur);
            prev_base = Some(base);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_bathy_cursor(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    arr: &DartArray,
    tspan: (u64, u64),
    cursor_utc: u64,
    scale: f64,
    pulse: f32,
) {
    let span = (tspan.1 - tspan.0).max(60) as f32;
    let wx = -0.98 + ((cursor_utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * 1.96;
    let hi = color_rgb(pal.kernel);
    let ret = color_rgb(pal.reticle);
    let p_a = stage.pt((wx, 0.32, -0.82)).0;
    let p_b = stage.pt((wx, 0.32, 0.82)).0;
    fb.line_aa(p_a, p_b, ret, 0.80, 2.2, 0.78, true);
    for (i, slot) in arr.buoys.iter().enumerate() {
        let Some(b) = slot.as_ref() else {
            continue;
        };
        let z_lane = -0.58 + i as f32 * 0.58;
        let res = sample_at(b, cursor_utc)
            .and_then(|s| s.residual_m)
            .unwrap_or(0.0);
        let wy = 0.32 + ((res / scale).clamp(-1.0, 1.0) as f32) * 0.44;
        let col = buoy_rgb(pal, i);
        // Acoustic mooring riser from seabed BPR (-0.75) to surface wave crest
        stage25d::draw_drop_pillar(fb, stage, (wx, wy, z_lane), -0.75, col, 0.82);
        let mid_y = -0.75 + (wy + 0.75) * pulse;
        let mid_y2 = -0.75 + (wy + 0.75) * ((pulse + 0.5) % 1.0);
        let acoustic = stage.pt((wx, mid_y, z_lane)).0;
        let acoustic2 = stage.pt((wx, mid_y2, z_lane)).0;
        fb.ring_aa(acoustic.0, acoustic.1, 4.8, col, 0.75, 1.6, 0.72, true);
        fb.ring_aa(acoustic2.0, acoustic2.1, 3.6, col, 0.60, 1.2, 0.48, true);
        let tip = stage.pt((wx, wy, z_lane)).0;
        fb.ring_aa(tip.0, tip.1, 6.5 + 3.0 * pulse, hi, 0.90, 2.4, 0.94, true);
        fb.dot_glow(tip.0, tip.1, hi, 2.5, 6.5, 0.96, true);
    }
}

fn draw_wave_spectra(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DartArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: DartCtrl,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let x0 = w * 0.05;
    let x1 = w * 0.965;
    let t0 = *times.first().unwrap_or(&0);
    let t1 = *times.last().unwrap_or(&1).max(&(t0 + 60));
    let scale = (arr.max_abs_residual() * 1.12).max(0.06);
    let focus = ctrl.buoy_focus % 3;
    let key = BackdropKey {
        tag: 428,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            3,
            times.len() as u64,
            t0,
            t1,
            u64::from(ctrl.tohoku_ref),
            focus as u64,
        ]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_spectra_static(fb, pal, arr, (x0, x1), (t0, t1), scale, focus);
    });
    let span = (t1 - t0) as f32;
    let cx = x0 + ((cursor_utc.saturating_sub(t0)) as f32 / span).clamp(0.0, 1.0) * (x1 - x0);
    let hi = color_rgb(pal.kernel);
    fb.line_aa(
        (cx, h * 0.08),
        (cx, h * 0.90),
        color_rgb(pal.reticle),
        0.75,
        2.4,
        0.84,
        true,
    );
    if let Some(b) = arr.buoys[focus].as_ref()
        && let Some(r) = sample_at(b, cursor_utc).and_then(|s| s.residual_m)
    {
        let cy_top = h * 0.28;
        let py = cy_top - ((r / scale).clamp(-1.0, 1.0) as f32) * (h * 0.16);
        fb.ring_aa(cx, py, 6.0 + 2.5 * pulse, hi, 0.9, 2.4, 0.94, true);
        fb.dot_glow(cx, py, hi, 2.4, 6.0, 0.96, true);
    }
}

fn draw_spectra_static(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DartArray,
    xs: (f32, f32),
    tspan: (u64, u64),
    scale: f64,
    focus: usize,
) {
    let h = fb.h as f32;
    let (x0, x1) = xs;
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    // Top chamber: overlaid 3-buoy residual arrival-lag comparison
    let (t_top, t_bot, t_cy) = (h * 0.09, h * 0.47, h * 0.28);
    stage25d::fill_scan_quad(
        fb,
        [(x0, t_top), (x1, t_top), (x1, t_bot), (x0, t_bot)],
        color_rgb(pal.night_bg),
        155,
    );
    fb.line_aa((x0, t_cy), (x1, t_cy), grid, 0.60, 0.0, 0.58, false);
    for (a, b) in [
        ((x0, t_top), (x1, t_top)),
        ((x1, t_top), (x1, t_bot)),
        ((x1, t_bot), (x0, t_bot)),
        ((x0, t_bot), (x0, t_top)),
    ] {
        fb.line_aa(a, b, edge, 0.65, 0.0, 0.68, false);
    }
    let span = (tspan.1 - tspan.0).max(60) as f32;
    for (i, slot) in arr.buoys.iter().enumerate() {
        let Some(b) = slot.as_ref() else {
            continue;
        };
        let col = buoy_rgb(pal, i);
        let mut prev: Option<(f32, f32)> = None;
        for s in &b.samples {
            let Some(r) = s.residual_m else {
                prev = None;
                continue;
            };
            let x =
                x0 + ((s.utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * (x1 - x0);
            let y = t_cy - ((r / scale).clamp(-1.0, 1.0) as f32) * (h * 0.16);
            if let Some(a) = prev {
                fb.line_aa(
                    a,
                    (x, y),
                    col,
                    if i == focus { 1.15 } else { 0.80 },
                    2.0,
                    if i == focus { 0.95 } else { 0.72 },
                    true,
                );
            }
            prev = Some((x, y));
        }
    }
    // Bottom chamber: focused buoy raw observed column vs harmonic tide fit
    let raw_ctrl = DartCtrl {
        raw_column: true,
        ..DartCtrl::default()
    };
    let raw_scale = buoy_scale(arr, raw_ctrl);
    draw_dart_lane_static(
        fb,
        pal,
        arr.buoys[focus].as_ref(),
        (x0, x1, h * 0.72, h * 0.17),
        tspan,
        raw_scale,
        raw_ctrl,
        buoy_rgb(pal, focus),
    );
}

fn put_lbl(buf: &mut Buffer, area: Rect, rx: f32, ry: f32, text: &str, sty: ratatui::style::Style) {
    let x = area.x + (rx.round().max(1.0) as u16).min(area.width.saturating_sub(2));
    let y = area.y + (ry.round().max(0.0) as u16).min(area.height.saturating_sub(1));
    let max_w = area.right().saturating_sub(x);
    if max_w >= 3 {
        write(buf, Rect::new(x, y, max_w, 1), text, sty);
    }
}

#[allow(clippy::too_many_arguments)]
fn overlay_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    arr: &DartArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: DartCtrl,
) {
    if area.width < 36 || area.height < 12 {
        return;
    }
    match ctrl.view {
        DartView::TsunamiWave => overlay_wave_labels(buf, area, arr, times, ctrl),
        DartView::Bathymetry3D => overlay_bathy_labels(buf, area, st, arr, ctrl),
        DartView::WaveSpectra => overlay_spectra_labels(buf, area, arr, times, cursor_utc, ctrl),
    }
}

fn overlay_wave_labels(
    buf: &mut Buffer,
    area: Rect,
    arr: &DartArray,
    times: &[u64],
    ctrl: DartCtrl,
) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let map_lbl = if arr.epicenter.is_some() {
        "NW PACIFIC / TOHOKU BASIN"
    } else {
        "NE PACIFIC / CASCADIA BASIN"
    };
    put_lbl(buf, area, aw * 0.03, ah * 0.04, map_lbl, bold(TEAL));
    let bounds = basin_bounds(arr);
    let mbox = (aw * 0.025, ah * 0.08, aw * 0.39, ah * 0.82);
    if let Some((elat, elon)) = arr.epicenter {
        let (ex, ey) = map_geo_pt(elat, elon, bounds, mbox);
        put_lbl(
            buf,
            area,
            (ex - 7.0).max(2.0),
            ey + 1.1,
            "M9.1 EPI",
            bold(CORAL),
        );
    }
    for (i, slot) in arr.buoys.iter().enumerate() {
        let Some(b) = slot.as_ref() else {
            continue;
        };
        let (bx, by) = map_geo_pt(b.lat, b.lon, bounds, mbox);
        put_lbl(buf, area, bx + 1.2, by - 0.5, &b.id, bold(buoy_ink(i)));
        let scale = buoy_scale(arr, ctrl);
        let ly = ah * (0.048 + i as f32 * 0.30);
        put_lbl(
            buf,
            area,
            aw * 0.445,
            ly,
            &format!("DART {} {} (+/-{scale:.2}m)", b.id, b.name),
            bold(buoy_ink(i)),
        );
    }
    overlay_utc_ticks(buf, area, times, 0.44, 0.97, ah * 0.93);
}

fn overlay_utc_ticks(buf: &mut Buffer, area: Rect, times: &[u64], u0: f32, u1: f32, y_row: f32) {
    let (Some(&t0), Some(&t1)) = (times.first(), times.last()) else {
        return;
    };
    let span = t1.saturating_sub(t0);
    for k in 0..=3 {
        let f = k as f32 / 3.0;
        let ts = t0 + ((span as f64) * f64::from(f)).round() as u64;
        let lbl = format_utc(ts, "%H:%MZ");
        let x = f32::from(area.width) * (u0 + f * (u1 - u0)) - if k == 3 { 6.0 } else { 0.0 };
        put_lbl(buf, area, x, y_row, &lbl, fg(MUTED));
    }
}

fn overlay_bathy_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    arr: &DartArray,
    ctrl: DartCtrl,
) {
    let caps = kitty::runtime_caps();
    let (cw, ch) = (f32::from(caps.cell_w.max(1)), f32::from(caps.cell_h.max(1)));
    let stage = bathy_stage(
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
        "3D ABYSSAL BPR MOORING & TSUNAMI WAVEFRONT | DRAG TO ORBIT",
        bold(TEAL),
    );
    for (i, slot) in arr.buoys.iter().enumerate() {
        let Some(b) = slot.as_ref() else {
            continue;
        };
        let z_lane = -0.58 + i as f32 * 0.58;
        let pt = stage.pt((1.02, 0.36, z_lane)).0;
        put_lbl(
            buf,
            area,
            pt.0 / cw + 0.6,
            pt.1 / ch,
            &format!("{} ({}m)", b.id, b.depth_m),
            bold(buoy_ink(i)),
        );
    }
    let sea = stage.pt((-0.96, -0.78, 0.85)).0;
    put_lbl(
        buf,
        area,
        sea.0 / cw,
        sea.1 / ch,
        "ABYSSAL FLOOR (BPR)",
        fg(MUTED),
    );
}

fn overlay_spectra_labels(
    buf: &mut Buffer,
    area: Rect,
    arr: &DartArray,
    times: &[u64],
    cursor_utc: u64,
    ctrl: DartCtrl,
) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let scale = (arr.max_abs_residual() * 1.12).max(0.06);
    put_lbl(
        buf,
        area,
        aw * 0.05,
        ah * 0.045,
        &format!("MULTI-BUOY TSUNAMI ARRIVAL LAG COMPARISON (+/-{scale:.2}m)"),
        bold(TEAL),
    );
    let focus = ctrl.buoy_focus % 3;
    if let Some(b) = arr.buoys[focus].as_ref() {
        put_lbl(
            buf,
            area,
            aw * 0.05,
            ah * 0.51,
            &format!(
                "DART {} {} — OBSERVED COLUMN vs HARMONIC TIDE FIT",
                b.id, b.name
            ),
            bold(buoy_ink(focus)),
        );
        if let Some(r) = sample_at(b, cursor_utc).and_then(|s| s.residual_m)
            && let (Some(&t0), Some(&t1)) = (times.first(), times.last())
        {
            let u = ((cursor_utc.saturating_sub(t0)) as f32 / t1.saturating_sub(t0).max(60) as f32)
                .clamp(0.0, 1.0);
            let cx = aw * (0.05 + u * 0.915);
            let tag = format!("{} {:+.2}m", b.id, r);
            let tx = if cx > aw * 0.55 {
                (cx - tag.len() as f32 - 1.5).max(2.0)
            } else {
                cx + 1.5
            };
            put_lbl(buf, area, tx, ah * 0.13, &tag, bold(buoy_ink(focus)));
        }
    }
    overlay_utc_ticks(buf, area, times, 0.05, 0.965, ah * 0.925);
}

fn render_text_fallback(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    arr: &DartArray,
    cursor_utc: u64,
) {
    if area.height < 4 || area.width < 20 {
        return;
    }
    let ch = if st.ascii { '=' } else { '━' };
    let scale = arr.max_abs_residual().max(0.05);
    for (i, slot) in arr.buoys.iter().enumerate() {
        let Some(b) = slot.as_ref() else {
            continue;
        };
        let y = area.y + 1 + i as u16 * 2;
        if y >= area.bottom() {
            break;
        }
        let res = sample_at(b, cursor_utc)
            .and_then(|s| s.residual_m)
            .unwrap_or(0.0);
        let len = ((res.abs() / scale).clamp(0.0, 1.0) * f64::from(area.width.saturating_sub(22)))
            .round() as usize;
        let bar: String = std::iter::repeat_n(ch, len.max(1)).collect();
        write(
            buf,
            Rect::new(area.x + 1, y, area.width.saturating_sub(2), 1),
            &format!("{} {:+6.2}m {bar}", b.id, res),
            fg(buoy_ink(i)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_dart_views_without_panic() {
        let mut snap = Snapshot::default();
        crate::providers::demo_dart(&mut snap);
        let mut map = BTreeMap::new();
        map.insert("dart".to_string(), snap);
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let arr = map["dart"].dart.as_deref().unwrap();
        let times = arr.common_times();
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 32));
        render(&mut buf, Rect::new(0, 0, 120, 32), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let pal = theme::pal();
        for view in [
            DartView::TsunamiWave,
            DartView::Bathymetry3D,
            DartView::WaveSpectra,
        ] {
            let ctrl = DartCtrl {
                view,
                ..DartCtrl::default()
            };
            draw_gpu_canvas(&mut fb, &pal, &st, arr, &times, times[90], ctrl, 15);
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
