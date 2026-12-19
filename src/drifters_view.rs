//! HOLOCORE v3 NOAA AOML Global Drifter Program Observatory:
//! live keyless hourly Iridium SBD real-time ocean drifters + authentic 2012 North Atlantic
//! mesoscale eddy experiment (`36300`, `37658`, `37663`, `37702`, doi:10.25921/x46c-3620),
//! featuring Lagrangian current trajectory chart + speed lanes, interactive drag-orbit
//! 3D Fresnel Ocean Globe, and machined Polar Current Velocity Rose / Velocity Bench.
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, Box3D, StageBox25},
    },
    maps::{Globe, globe_coast_rings, globe_graticule_rings},
    model::Snapshot,
    orbit::{Vec3, add, scale},
    palette::Palette,
    providers::{DrifterArray, DrifterFix, DrifterTrack, drifters_reference_2012},
    radar_view::backdrop_is_land,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{DrifterCtrl, DrifterView},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::TAU;
use std::sync::Arc;

const RAIL_W: u16 = 34;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DrifterClick {
    View(DrifterView),
    Track(usize),
    ToggleArchive,
    ToggleTour,
}

fn drifter_ctrl(st: &SceneState) -> DrifterCtrl {
    st.tracking.map(|t| t.drifter).unwrap_or_default()
}

pub(crate) fn resolved_array(
    snap: Option<&Snapshot>,
    ctrl: DrifterCtrl,
) -> Option<Arc<DrifterArray>> {
    if ctrl.atlantic_ref {
        return Some(drifters_reference_2012());
    }
    snap.and_then(|s| s.drifters.clone())
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

fn track_rgb(pal: &Palette, idx: usize) -> [u8; 3] {
    match idx {
        0 => color_rgb(pal.primary),
        1 => color_rgb(pal.secondary),
        2 => color_rgb(pal.warn),
        _ => color_rgb(pal.alert),
    }
}

fn track_ink(idx: usize) -> Color {
    match idx {
        0 => MINT,
        1 => TEAL,
        2 => AMBER,
        _ => CORAL,
    }
}

fn format_utc(ts: u64, fmt: &str) -> String {
    i64::try_from(ts)
        .ok()
        .and_then(|t| sgp4::chrono::DateTime::from_timestamp(t, 0))
        .map_or_else(|| "--".into(), |t| t.format(fmt).to_string())
}

fn geo_vec(lat_deg: f64, lon_deg: f64) -> Vec3 {
    let (slat, clat) = lat_deg.to_radians().sin_cos();
    let (slon, clon) = lon_deg.to_radians().sin_cos();
    [clat * clon, clat * slon, slat]
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let snap = st.snapshots.get("drifters");
    let ctrl = drifter_ctrl(st);
    if let Some(c) = ctrl.spurs {
        return crate::spurs_compare::render(buf, r, st, c);
    }
    let arr = resolved_array(snap, ctrl);
    draw_header(buf, r, st, snap, arr.as_deref(), ctrl);
    let Some(arr) = arr else {
        let msg = if snap.is_some_and(|s| s.error.is_some()) {
            " NOAA AOML OCEAN DRIFTER FEED UNAVAILABLE"
        } else {
            " AWAITING NOAA GLOBAL DRIFTER PROGRAM"
        };
        write(buf, row(r, 2), msg, bold(AMBER));
        return;
    };
    let times = arr.time_grid();
    if times.is_empty() || arr.tracks.is_empty() {
        write(buf, row(r, 2), " NO OCEAN DRIFTER FIXES", fg(MUTED));
        return;
    }
    let utc = ctrl.resolved_utc(&times, st.tick);
    draw_subbar(buf, r, &arr, utc, ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, &arr, &times, utc, ctrl);
}

fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: Option<&Snapshot>,
    arr: Option<&DrifterArray>,
    ctrl: DrifterCtrl,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " NOAA GDP / OCEAN DRIFTERS", bold(TEAL));
    if r.width >= 76 {
        let x0 = head.x + 28;
        write(
            buf,
            Rect::new(x0, head.y, 16, 1),
            " CURRENT TRACKS ",
            pill_style(ctrl.view == DrifterView::CurrentTracks),
        );
        write(
            buf,
            Rect::new(x0 + 17, head.y, 16, 1),
            " 3D OCEAN GLOBE ",
            pill_style(ctrl.view == DrifterView::OceanGlobe3D),
        );
        write(
            buf,
            Rect::new(x0 + 34, head.y, 16, 1),
            " VELOCITY ROSES ",
            pill_style(ctrl.view == DrifterView::VelocityRoses),
        );
    }
    let (badge, col) = if ctrl.atlantic_ref {
        (" [REF] ATLANTIC 2012 ", AMBER)
    } else if st.demo {
        (" [DEMO] ATLANTIC 2012 ", AMBER)
    } else if snap.is_some_and(|s| s.error.is_some()) {
        (" [ERR] AOML ERDDAP ", CORAL)
    } else if arr.is_some_and(|a| a.live) {
        (" [LIVE] IRIDIUM SBD ", MINT)
    } else {
        (" [SYNC] NOAA GDP ", TEAL)
    };
    if r.width >= 96 {
        right(buf, head, badge, bold(col));
    } else if r.height > 1 {
        write(buf, row(r, 1), badge, bold(col));
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, arr: &DrifterArray, utc: u64, ctrl: DrifterCtrl) {
    if r.height < 3 {
        return;
    }
    let tr = &arr.tracks[ctrl.track_focus % arr.tracks.len()];
    let stamp = format_utc(utc, "%Y-%m-%d %H:%MZ");
    let fix = tr.fix_near(utc, 3600);
    let info = match fix {
        Some(f) => format!(
            " {stamp} | {} | {:.2}N {:.2}E | {} | {}",
            tr.label,
            f.lat,
            f.lon,
            f.speed_ms().map_or_else(
                || "-- m/s".into(),
                |s| format!("{s:.2} m/s ({:.2}kt)", s * 1.9438)
            ),
            f.sst_c.map_or_else(
                || f.heading_deg()
                    .map_or_else(|| "HDG --".into(), |h| format!("HDG {h:03.0}deg")),
                |t| format!("SST {t:.1}C")
            )
        ),
        None => format!(" {stamp} | {} | GAP (NO FIX REPORTED)", tr.label),
    };
    write(
        buf,
        row(r, 1),
        &info,
        bold(if fix.is_none() { CORAL } else { MINT }),
    );
    if r.width >= 96 {
        let lock = if ctrl.tour_disabled || ctrl.pinned_utc.is_some() {
            "LOCK"
        } else {
            "DRIFT"
        };
        right(buf, row(r, 1), &format!(" {} / {lock} ", tr.id), fg(TEAL));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    arr: &DrifterArray,
    times: &[u64],
    utc: u64,
    ctrl: DrifterCtrl,
) {
    let wide = r.width >= 100 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, arr, times, utc, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_drifter_rail(buf, rail, arr, utc, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 92 {
        " A/D View / W/S Time / F Track-2012Ref / T Drift-Lock / Drag 3D Globe / +/- Zoom | NOAA GDP"
    } else {
        " A/D View / W/S Time / F Ref / T Lock"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_drifter_rail(buf: &mut Buffer, r: Rect, arr: &DrifterArray, utc: u64, ctrl: DrifterCtrl) {
    let focus = ctrl.track_focus % arr.tracks.len();
    let max_spd = arr.max_speed_ms().max(0.15);
    write(
        buf,
        row(r, 0),
        if arr.live {
            " MODE: LIVE IRIDIUM SBD BUOYS"
        } else {
            " MODE: ATLANTIC 2012 EDDY EXP"
        },
        bold(TEAL),
    );
    for (i, tr) in arr.tracks.iter().enumerate() {
        let y = 2 + i as u16 * 4;
        if y + 3 >= r.height {
            break;
        }
        draw_rail_card(buf, r, y, tr, i, i == focus, utc, max_spd);
    }
    draw_rail_diagnostics(buf, r, arr, utc, max_spd, ctrl);
}

#[allow(clippy::too_many_arguments)]
fn draw_rail_card(
    buf: &mut Buffer,
    r: Rect,
    y: u16,
    tr: &DrifterTrack,
    idx: usize,
    active: bool,
    utc: u64,
    max_spd: f64,
) {
    let ink = track_ink(idx);
    let mark = if active { ">" } else { " " };
    let head = format!(" {mark}{:<20} {}", tr.label, tr.id);
    write(
        buf,
        row(r, y),
        &head,
        if active { theme::selected() } else { bold(ink) },
    );
    let Some(f) = tr.fix_near(utc, 3600) else {
        write(buf, row(r, y + 1), "   UNREPORTED TELEMETRY GAP", fg(CORAL));
        write(buf, row(r, y + 2), "   (NO INTERPOLATION)", fg(MUTED));
        return;
    };
    let spd = f.speed_ms().unwrap_or(0.0);
    let hdg = f
        .heading_deg()
        .map_or_else(|| "--".into(), |h| format!("{h:03.0}deg"));
    write(
        buf,
        row(r, y + 1),
        &format!("   SPD  {spd:.2} m/s ({:.2}kt) {hdg}", spd * 1.9438),
        fg(if spd >= max_spd * 0.72 { CORAL } else { ink }),
    );
    let sub = if let Some(sst) = f.sst_c {
        format!("   {:.2}N {:.2}E | SST {sst:.1}C", f.lat, f.lon)
    } else {
        format!("   {:.2}N {:.2}E | DROGUE OK", f.lat, f.lon)
    };
    write(buf, row(r, y + 2), &sub, fg(MUTED));
}

fn draw_rail_diagnostics(
    buf: &mut Buffer,
    r: Rect,
    arr: &DrifterArray,
    utc: u64,
    max_spd: f64,
    ctrl: DrifterCtrl,
) {
    let base = 19u16;
    if base + 5 >= r.height {
        return;
    }
    write(buf, row(r, base), " OCEAN CURRENT DIAGNOSTICS", bold(TEAL));
    write(
        buf,
        row(r, base + 1),
        &format!(" PEAK   {max_spd:.2} m/s ({:.2} kt)", max_spd * 1.9438),
        bold(AMBER),
    );
    let swarm_lbl = if arr.swarm.is_empty() {
        format!(" FLEET  {} DROGUED BUOYS", arr.tracks.len())
    } else {
        format!(" SWARM  {} ACTIVE IRIDIUM", arr.swarm.len())
    };
    write(buf, row(r, base + 2), &swarm_lbl, fg(MINT));
    for (i, tr) in arr.tracks.iter().enumerate() {
        let y = base + 4 + i as u16;
        if y + 1 >= r.height {
            break;
        }
        let spd = tr
            .fix_near(utc, 3600)
            .and_then(DrifterFix::speed_ms)
            .unwrap_or(0.0);
        let frac = (spd / max_spd).clamp(0.0, 1.0);
        let fill = (frac * 12.0).round() as usize;
        let bar: String = std::iter::repeat_n('█', fill)
            .chain(std::iter::repeat_n('░', 12 - fill))
            .collect();
        write(
            buf,
            row(r, y),
            &format!(" {:<6} {bar} {:4.2}m/s", &tr.id[..tr.id.len().min(6)], spd),
            fg(track_ink(i)),
        );
    }
    let foot_y = r.height.saturating_sub(1);
    if foot_y > base + 4 {
        let mode = if ctrl.tour_disabled || ctrl.pinned_utc.is_some() {
            " MODE   LOCKED (T) | F REF"
        } else {
            " MODE   DRIFT (T LOCK) | F"
        };
        write(buf, row(r, foot_y), mode, fg(TEAL));
    }
}

fn pick_header_pill(col: u16, row_y: u16, r: Rect) -> Option<DrifterClick> {
    if row_y != r.y || r.width < 76 {
        return None;
    }
    let x0 = r.x + 28;
    if (x0..x0 + 16).contains(&col) {
        Some(DrifterClick::View(DrifterView::CurrentTracks))
    } else if (x0 + 17..x0 + 33).contains(&col) {
        Some(DrifterClick::View(DrifterView::OceanGlobe3D))
    } else if (x0 + 34..x0 + 50).contains(&col) {
        Some(DrifterClick::View(DrifterView::VelocityRoses))
    } else {
        None
    }
}

fn rail_rel_row(col: u16, row_y: u16, r: Rect) -> Option<(u16, u16)> {
    let wide = r.width >= 100 && r.height >= 16;
    if !wide || row_y < r.y + 2 || row_y >= r.y + r.height.saturating_sub(1) {
        return None;
    }
    let rail_x = r.x + r.width - RAIL_W;
    (col >= rail_x && col < r.x + r.width)
        .then_some((row_y - (r.y + 2), r.height.saturating_sub(3)))
}

pub(crate) fn pick_click(col: u16, row_y: u16, r: Rect) -> Option<DrifterClick> {
    if let Some(hit) = pick_header_pill(col, row_y, r) {
        return Some(hit);
    }
    let (rel, rail_h) = rail_rel_row(col, row_y, r)?;
    if rel == 0 {
        return Some(DrifterClick::ToggleArchive);
    }
    if rel + 1 == rail_h {
        return Some(DrifterClick::ToggleTour);
    }
    if (2..18).contains(&rel) {
        return Some(DrifterClick::Track(((rel - 2) / 4).min(3) as usize));
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    arr: &DrifterArray,
    times: &[u64],
    utc: u64,
    ctrl: DrifterCtrl,
) {
    if area.width < 12 || area.height < 6 {
        return;
    }
    let pal = theme::pal();
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let sig = holo::sig_hash(&[
        0x4452_4946_5433,
        ctrl.view as u64,
        ctrl.track_focus as u64,
        u64::from(ctrl.atlantic_ref),
        ctrl.zoom_step as u64,
        utc,
        times.len() as u64,
        arr.swarm.len() as u64,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        u64::from(st.camera.zoom.to_bits()),
        pulse_tick,
        u64::from(holo::palette_hash(pal)),
    ]);
    if !st.ascii
        && !st.reduced_color
        && kitty::render_panel(area, sig, |fb| {
            draw_gpu_canvas(fb, &pal, st, arr, times, utc, ctrl, pulse_tick);
        })
    {
        holo::register_rect(area);
        overlay_labels(buf, area, arr, times, utc, ctrl);
        return;
    }
    render_text_fallback(buf, area, st, arr, utc);
}

#[allow(clippy::too_many_arguments)]
fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    arr: &DrifterArray,
    times: &[u64],
    utc: u64,
    ctrl: DrifterCtrl,
    pulse_tick: u64,
) {
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * TAU).sin();
    match ctrl.view {
        DrifterView::CurrentTracks => draw_current_tracks(fb, pal, arr, times, utc, ctrl, pulse),
        DrifterView::OceanGlobe3D => draw_ocean_globe(fb, pal, st, arr, utc, ctrl, pulse),
        DrifterView::VelocityRoses => draw_velocity_roses(fb, pal, arr, times, utc, ctrl, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn map_ll(ll: (f64, f64), b: (f64, f64, f64, f64), mbox: (f32, f32, f32, f32)) -> (f32, f32) {
    let (lat0, lat1, lon0, lon1) = b;
    let (x0, y0, w, h) = mbox;
    let u = ((ll.1 - lon0) / (lon1 - lon0).max(0.2)).clamp(0.0, 1.0) as f32;
    let v = ((lat1 - ll.0) / (lat1 - lat0).max(0.2)).clamp(0.0, 1.0) as f32;
    (x0 + u * w, y0 + v * h)
}

fn draw_box(fb: &mut PixelFb, pal: &Palette, b: (f32, f32, f32, f32)) {
    let (x0, y0, w, h) = b;
    let edge = color_rgb(pal.edge);
    stage25d::fill_scan_quad(
        fb,
        [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)],
        color_rgb(pal.night_bg),
        155,
    );
    for (p, q) in [
        ((x0, y0), (x0 + w, y0)),
        ((x0 + w, y0), (x0 + w, y0 + h)),
        ((x0 + w, y0 + h), (x0, y0 + h)),
        ((x0, y0 + h), (x0, y0)),
    ] {
        fb.line_aa(p, q, edge, 0.65, 0.0, 0.72, false);
    }
}

fn draw_current_tracks(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DrifterArray,
    times: &[u64],
    utc: u64,
    ctrl: DrifterCtrl,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let mbox = (w * 0.03, h * 0.08, w * 0.51, h * 0.82);
    let lane_x0 = w * 0.57;
    let lane_x1 = w * 0.97;
    let bounds = arr.bounds();
    let t0 = *times.first().unwrap_or(&0);
    let t1 = *times.last().unwrap_or(&1).max(&(t0 + 3600));
    let max_spd = arr.max_speed_ms().max(0.2);
    let key = BackdropKey {
        tag: 432,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            1,
            t0,
            t1,
            arr.tracks.len() as u64,
            u64::from(ctrl.atlantic_ref),
        ]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_basin_static(fb, pal, arr, bounds, mbox, max_spd);
        for (i, tr) in arr.tracks.iter().enumerate() {
            let cy = h * (0.165 + i as f32 * 0.215);
            draw_speed_lane(
                fb,
                pal,
                tr,
                (lane_x0, lane_x1, cy, h * 0.075),
                (t0, t1),
                max_spd,
                track_rgb(pal, i),
            );
        }
    });
    draw_active_heads(fb, pal, arr, bounds, mbox, utc, max_spd, pulse);
    draw_lane_cursors(
        fb,
        pal,
        arr,
        (lane_x0, lane_x1),
        (t0, t1),
        utc,
        max_spd,
        pulse,
    );
}

fn draw_basin_static(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DrifterArray,
    bounds: (f64, f64, f64, f64),
    mbox: (f32, f32, f32, f32),
    max_spd: f64,
) {
    let (x0, y0, mw, mh) = mbox;
    let (lat0, lat1, lon0, lon1) = bounds;
    let ocean = color_rgb(pal.night_bg);
    let land = stage25d::lerp_rgb(ocean, color_rgb(pal.secondary), 0.36);
    let ix0 = x0.max(0.0) as usize;
    let ix1 = ((x0 + mw) as usize).min(fb.w);
    let iy0 = y0.max(0.0) as usize;
    let iy1 = ((y0 + mh) as usize).min(fb.h);
    for py in (iy0..iy1).step_by(2) {
        let lat = lat1 - ((py as f32 - y0) / mh.max(1.0)) as f64 * (lat1 - lat0);
        let scan = if (py / 2).is_multiple_of(2) {
            1.0
        } else {
            0.88
        };
        for px in (ix0..ix1).step_by(2) {
            let lon = lon0 + ((px as f32 - x0) / mw.max(1.0)) as f64 * (lon1 - lon0);
            let rgb = if backdrop_is_land(lat, lon) {
                land
            } else {
                ocean
            };
            fb.blend_block_u8(px, py, 2, stage25d::scale_rgb(rgb, scan), 255);
        }
    }
    draw_basin_grid(fb, pal, mbox);
    draw_basin_flow_field(fb, pal, arr, bounds, mbox, max_spd);
    for (i, tr) in arr.tracks.iter().enumerate() {
        let col = track_rgb(pal, i);
        for pair in tr.fixes.windows(2) {
            if pair[1].utc.saturating_sub(pair[0].utc) > 10_800 {
                continue;
            }
            let a = map_ll((pair[0].lat, pair[0].lon), bounds, mbox);
            let b = map_ll((pair[1].lat, pair[1].lon), bounds, mbox);
            let spd = pair[1].speed_ms().unwrap_or(0.0);
            let hw = 0.85 + (spd / max_spd).clamp(0.0, 1.0) as f32 * 1.15;
            fb.line_aa(a, b, col, hw, 2.2, 0.82, true);
        }
    }
}

fn idw_current_at(arr: &DrifterArray, lat: f64, lon: f64) -> (f64, f64) {
    let (mut sw, mut sve, mut svn) = (0.0_f64, 0.0_f64, 0.0_f64);
    for tr in &arr.tracks {
        for f in tr.fixes.iter().step_by(12) {
            let (Some(ve), Some(vn)) = (f.ve_ms, f.vn_ms) else {
                continue;
            };
            let d2 = (f.lat - lat).powi(2) + (f.lon - lon).powi(2) + 0.08;
            let w = 1.0 / (d2 * d2);
            sw += w;
            sve += w * ve;
            svn += w * vn;
        }
    }
    if sw > 1e-9 {
        (sve / sw, svn / sw)
    } else {
        (0.0, 0.0)
    }
}

fn draw_arrow_head(fb: &mut PixelFb, a: (f32, f32), b: (f32, f32), col: [u8; 3], alpha: f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    if len < 4.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (px, py) = (-uy, ux);
    let head = (len * 0.34).clamp(3.0, 7.0);
    let l1 = (
        b.0 - ux * head + px * head * 0.55,
        b.1 - uy * head + py * head * 0.55,
    );
    let l2 = (
        b.0 - ux * head - px * head * 0.55,
        b.1 - uy * head - py * head * 0.55,
    );
    fb.line_aa(b, l1, col, 0.70, 1.0, alpha, true);
    fb.line_aa(b, l2, col, 0.70, 1.0, alpha, true);
}

fn draw_basin_flow_field(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DrifterArray,
    bounds: (f64, f64, f64, f64),
    mbox: (f32, f32, f32, f32),
    max_spd: f64,
) {
    let (x0, y0, mw, mh) = mbox;
    let (lat0, lat1, lon0, lon1) = bounds;
    let sec = color_rgb(pal.secondary);
    let pri = color_rgb(pal.primary);
    let cx = x0 + mw * 0.5;
    let cy = y0 + mh * 0.5;
    for frac in [0.18f32, 0.34, 0.48] {
        fb.ring_aa(
            cx,
            cy,
            mw.min(mh) * frac,
            color_rgb(pal.grid),
            0.50,
            0.0,
            0.34,
            false,
        );
    }
    for gy in 0..11 {
        let fy = (gy as f32 + 0.5) / 11.0;
        let lat = lat1 - f64::from(fy) * (lat1 - lat0);
        let py = y0 + fy * mh;
        for gx in 0..13 {
            let fx = (gx as f32 + 0.5) / 13.0;
            let lon = lon0 + f64::from(fx) * (lon1 - lon0);
            if backdrop_is_land(lat, lon) {
                continue;
            }
            let (ve, vn) = idw_current_at(arr, lat, lon);
            let spd = ve.hypot(vn);
            if spd < 0.015 {
                continue;
            }
            let px = x0 + fx * mw;
            let k = (spd / max_spd).clamp(0.0, 1.0) as f32;
            let len = 8.0 + k * 20.0;
            let tip = (px + (ve / spd) as f32 * len, py - (vn / spd) as f32 * len);
            let col = stage25d::lerp_rgb(sec, pri, k * 0.75);
            fb.line_aa((px, py), tip, col, 0.55, 1.0, 0.28 + k * 0.28, true);
            draw_arrow_head(fb, (px, py), tip, col, 0.34 + k * 0.28);
        }
    }
}

fn draw_basin_grid(fb: &mut PixelFb, pal: &Palette, mbox: (f32, f32, f32, f32)) {
    let (x0, y0, mw, mh) = mbox;
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    for k in 1..5 {
        let f = k as f32 / 5.0;
        fb.line_aa(
            (x0 + f * mw, y0),
            (x0 + f * mw, y0 + mh),
            grid,
            0.45,
            0.0,
            0.36,
            false,
        );
        fb.line_aa(
            (x0, y0 + f * mh),
            (x0 + mw, y0 + f * mh),
            grid,
            0.45,
            0.0,
            0.36,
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

fn draw_speed_lane(
    fb: &mut PixelFb,
    pal: &Palette,
    tr: &DrifterTrack,
    geom: (f32, f32, f32, f32),
    tspan: (u64, u64),
    max_spd: f64,
    col: [u8; 3],
) {
    let (x0, x1, cy, hh) = geom;
    let top = cy - hh;
    let bot = cy + hh;
    draw_box(fb, pal, (x0, top, x1 - x0, bot - top));
    let span = (tspan.1 - tspan.0).max(3600) as f32;
    for pair in tr.fixes.windows(2) {
        let ax =
            x0 + ((pair[0].utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * (x1 - x0);
        let bx =
            x0 + ((pair[1].utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * (x1 - x0);
        if pair[1].utc.saturating_sub(pair[0].utc) > 10_800 {
            stage25d::fill_scan_quad(
                fb,
                [(ax, top), (bx, top), (bx, bot), (ax, bot)],
                color_rgb(pal.alert),
                42,
            );
            continue;
        }
        let (Some(s0), Some(s1)) = (pair[0].speed_ms(), pair[1].speed_ms()) else {
            continue;
        };
        let ay = bot - (s0 / max_spd).clamp(0.0, 1.0) as f32 * (bot - top) * 0.90;
        let by = bot - (s1 / max_spd).clamp(0.0, 1.0) as f32 * (bot - top) * 0.90;
        stage25d::fill_scan_quad(fb, [(ax, ay), (bx, by), (bx, bot), (ax, bot)], col, 46);
        fb.line_aa((ax, ay), (bx, by), col, 0.95, 1.8, 0.92, true);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_active_heads(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DrifterArray,
    bounds: (f64, f64, f64, f64),
    mbox: (f32, f32, f32, f32),
    utc: u64,
    max_spd: f64,
    pulse: f32,
) {
    let hi = color_rgb(pal.kernel);
    for (i, tr) in arr.tracks.iter().enumerate() {
        let Some(f) = tr.fix_near(utc, 3600) else {
            continue;
        };
        let (px, py) = map_ll((f.lat, f.lon), bounds, mbox);
        let col = track_rgb(pal, i);
        let spd = f.speed_ms().unwrap_or(0.0);
        let rad = 5.5 + (spd / max_spd).clamp(0.0, 1.0) as f32 * 8.0 + 2.5 * pulse;
        fb.ring_aa(px, py, rad, col, 0.90, 2.2, 0.88, true);
        fb.dot_glow(px, py, hi, 2.6, 6.5, 0.96, true);
        if let (Some(ve), Some(vn)) = (f.ve_ms, f.vn_ms) {
            let scale = 34.0 / max_spd.max(0.2) as f32;
            let tx = px + ve as f32 * scale;
            let ty = py - vn as f32 * scale;
            fb.line_aa((px, py), (tx, ty), hi, 1.1, 2.2, 0.96, true);
            draw_arrow_head(fb, (px, py), (tx, ty), hi, 0.96);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_lane_cursors(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DrifterArray,
    xs: (f32, f32),
    tspan: (u64, u64),
    utc: u64,
    max_spd: f64,
    pulse: f32,
) {
    let h = fb.h as f32;
    let span = (tspan.1 - tspan.0).max(3600) as f32;
    let cx = xs.0 + ((utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * (xs.1 - xs.0);
    let hi = color_rgb(pal.kernel);
    fb.line_aa(
        (cx, h * 0.08),
        (cx, h * 0.90),
        color_rgb(pal.reticle),
        0.75,
        2.2,
        0.82,
        true,
    );
    for (i, tr) in arr.tracks.iter().enumerate() {
        let Some(spd) = tr.fix_near(utc, 3600).and_then(DrifterFix::speed_ms) else {
            continue;
        };
        let bot = h * (0.165 + i as f32 * 0.215) + h * 0.075;
        let py = bot - (spd / max_spd).clamp(0.0, 1.0) as f32 * (h * 0.15) * 0.90;
        fb.ring_aa(cx, py, 5.0 + 2.0 * pulse, hi, 0.90, 2.0, 0.94, true);
    }
}

fn drifter_globe(st: &SceneState, arr: &DrifterArray, ctrl: DrifterCtrl, w: f32, h: f32) -> Globe {
    let (lat0, lat1, lon0, lon1) = arr.bounds();
    let clat = ((lat0 + lat1) * 0.5 + f64::from(st.camera.pitch_off).to_degrees() * 0.6)
        .clamp(-76.0, 76.0);
    let clon = (lon0 + lon1) * 0.5 + f64::from(st.camera.yaw_off).to_degrees();
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 1.85);
    let rad = f64::from((w * 0.255).min(h * 0.405) * zoom);
    let mut g = Globe::centered(f64::from(w), f64::from(h), clat, clon, 1.0);
    g.center = (f64::from(w * 0.285), f64::from(h * 0.52));
    g.radius = rad;
    g
}

fn eddy_stage(st: &SceneState, ctrl: DrifterCtrl, w: f32, h: f32) -> StageBox25 {
    let yaw = -0.52 + st.camera.yaw_off;
    let pitch = (0.48 + st.camera.pitch_off * 0.5).clamp(0.18, 1.20);
    let bounds = Box3D::new(-1.05, 1.05, -0.78, 0.85, -1.05, 1.05);
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.80, 1.85);
    let pad = (16.0 / zoom).clamp(6.0, 24.0);
    let left_m = w * 0.535;
    StageBox25::fit(
        yaw,
        pitch,
        5.2,
        bounds,
        [left_m, pad + h * 0.08, pad, pad + h * 0.05],
        w,
        h,
    )
}

fn eddy_pt(ll: (f64, f64), spd_frac: f32, bounds: (f64, f64, f64, f64)) -> (f32, f32, f32) {
    let (lat0, lat1, lon0, lon1) = bounds;
    let wx = (((ll.1 - lon0) / (lon1 - lon0).max(0.2)) as f32 * 2.0 - 1.0).clamp(-0.98, 0.98);
    let wz = (((lat1 - ll.0) / (lat1 - lat0).max(0.2)) as f32 * 2.0 - 1.0).clamp(-0.98, 0.98);
    let wy = -0.58 + spd_frac.clamp(0.0, 1.0) * 1.28;
    (wx, wy, wz)
}

fn draw_ocean_globe(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    arr: &DrifterArray,
    utc: u64,
    ctrl: DrifterCtrl,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let g = drifter_globe(st, arr, ctrl, w, h);
    let stage = eddy_stage(st, ctrl, w, h);
    let bounds = arr.bounds();
    let max_spd = arr.max_speed_ms().max(0.2);
    let key = BackdropKey {
        tag: 432,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            2,
            arr.tracks.len() as u64,
            arr.swarm.len() as u64,
            u64::from(ctrl.atlantic_ref),
            ctrl.zoom_step as u64,
            u64::from(st.camera.yaw_off.to_bits()),
            u64::from(st.camera.pitch_off.to_bits()),
            u64::from(st.camera.zoom.to_bits()),
        ]),
    };
    cache::get_or_render(fb, key, true, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_fresnel_globe(fb, pal, &g);
        draw_atlantic_gyre_arcs(fb, pal, &g);
        draw_globe_drifters_static(fb, pal, &g, arr, max_spd);
        draw_eddy_volume_static(fb, pal, &stage, arr, bounds, max_spd);
    });
    draw_globe_zoom_link(fb, pal, &g, &stage, bounds, pulse);
    draw_eddy_volume_heads(fb, pal, &stage, arr, bounds, utc, max_spd, pulse);
}

fn draw_atlantic_gyre_arcs(fb: &mut PixelFb, pal: &Palette, g: &Globe) {
    let col = stage25d::lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.primary), 0.55);
    let mut prev: Option<(f32, f32)> = None;
    for k in 0..=64 {
        let th = std::f64::consts::TAU * (k as f64 / 64.0);
        let lat = 29.0 + 13.5 * th.sin() + 1.8 * (2.0 * th).sin();
        let lon = -48.0 + 28.5 * th.cos() - 3.0 * th.sin();
        let cur = g
            .project(geo_vec(lat, lon))
            .map(|(x, y)| (x as f32, y as f32));
        if let (Some(a), Some(b)) = (prev, cur) {
            fb.line_aa(a, b, col, 0.70, 1.8, 0.36, true);
        }
        prev = cur;
    }
}

fn draw_globe_zoom_link(
    fb: &mut PixelFb,
    pal: &Palette,
    g: &Globe,
    stage: &StageBox25,
    bounds: (f64, f64, f64, f64),
    pulse: f32,
) {
    let clat = (bounds.0 + bounds.1) * 0.5;
    let clon = (bounds.2 + bounds.3) * 0.5;
    let Some((gx, gy)) = g.project(geo_vec(clat, clon)) else {
        return;
    };
    let (ux, uy) = (gx as f32, gy as f32);
    let pri = color_rgb(pal.primary);
    let hi = color_rgb(pal.kernel);
    let r = 10.0 + 4.0 * pulse;
    fb.ring_aa(ux, uy, r, pri, 0.90, 2.4, 0.88, true);
    fb.ring_aa(
        ux,
        uy,
        r * 1.9,
        color_rgb(pal.secondary),
        0.65,
        1.6,
        0.45,
        true,
    );
    fb.dot_glow(ux, uy, hi, 2.5, 6.0, 0.95, true);
    let left_top = stage.pt((-1.0, 0.72, -1.0)).0;
    let left_bot = stage.pt((-1.0, -0.60, 1.0)).0;
    fb.line_aa((ux + r, uy - 2.0), left_top, pri, 0.65, 1.4, 0.46, true);
    fb.line_aa((ux + r, uy + 2.0), left_bot, pri, 0.65, 1.4, 0.46, true);
}

fn draw_eddy_volume_static(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    arr: &DrifterArray,
    bounds: (f64, f64, f64, f64),
    max_spd: f64,
) {
    let grid = color_rgb(pal.grid);
    let sec = color_rgb(pal.secondary);
    stage25d::draw_floor_grid(fb, stage, (-1.0, 1.0), (-1.0, 1.0), -0.60, 6, 6, grid, 0.70);
    stage25d::draw_plane_ring(fb, stage, (0.0, -0.60, 0.0), 0.85, 0.85, sec, 0.55, 0.36, 3);
    stage25d::draw_plane_ring(fb, stage, (0.0, 0.68, 0.0), 0.92, 0.92, sec, 0.50, 0.24, 4);
    for (i, tr) in arr.tracks.iter().enumerate() {
        let col = track_rgb(pal, i);
        for pair in tr.fixes.windows(2) {
            if pair[1].utc.saturating_sub(pair[0].utc) > 10_800 {
                continue;
            }
            let s0 = (pair[0].speed_ms().unwrap_or(0.0) / max_spd) as f32;
            let s1 = (pair[1].speed_ms().unwrap_or(0.0) / max_spd) as f32;
            let p0 = eddy_pt((pair[0].lat, pair[0].lon), s0, bounds);
            let p1 = eddy_pt((pair[1].lat, pair[1].lon), s1, bounds);
            let t0 = stage.pt(p0).0;
            let t1 = stage.pt(p1).0;
            let b0 = stage.pt((p0.0, -0.60, p0.2)).0;
            let b1 = stage.pt((p1.0, -0.60, p1.2)).0;
            stage25d::fill_scan_quad(fb, [t0, t1, b1, b0], col, 52);
            fb.line_aa(t0, t1, col, 1.15, 2.2, 0.94, true);
            fb.line_aa(b0, b1, col, 0.55, 0.0, 0.42, false);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_eddy_volume_heads(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    arr: &DrifterArray,
    bounds: (f64, f64, f64, f64),
    utc: u64,
    max_spd: f64,
    pulse: f32,
) {
    let hi = color_rgb(pal.kernel);
    for (i, tr) in arr.tracks.iter().enumerate() {
        let Some(f) = tr.fix_near(utc, 3600) else {
            continue;
        };
        let sf = (f.speed_ms().unwrap_or(0.0) / max_spd) as f32;
        let p3 = eddy_pt((f.lat, f.lon), sf, bounds);
        let col = track_rgb(pal, i);
        stage25d::draw_drop_pillar(fb, stage, p3, -0.60, col, 0.85);
        stage25d::draw_plane_ring(
            fb,
            stage,
            (p3.0, -0.60, p3.2),
            0.09,
            0.09,
            col,
            0.70,
            0.75,
            1,
        );
        let tip = stage.pt(p3).0;
        fb.ring_aa(tip.0, tip.1, 6.5 + 3.0 * pulse, hi, 0.90, 2.4, 0.94, true);
        fb.dot_glow(tip.0, tip.1, hi, 2.6, 7.0, 0.96, true);
    }
}

fn draw_fresnel_globe(fb: &mut PixelFb, pal: &Palette, g: &Globe) {
    let (cx, cy) = g.center;
    let r = g.radius;
    let x0 = (cx - r).floor().max(0.0) as usize;
    let x1 = ((cx + r).ceil() as usize).min(fb.w);
    let y0 = (cy - r).floor().max(0.0) as usize;
    let y1 = ((cy + r).ceil() as usize).min(fb.h);
    let (ocean, sec, pri) = (
        color_rgb(pal.night_bg),
        color_rgb(pal.secondary),
        color_rgb(pal.primary),
    );
    for py in (y0..y1).step_by(2) {
        let dy = (cy - (py as f64 + 1.0)) / r;
        let scan = if (py / 2).is_multiple_of(2) {
            1.0
        } else {
            0.86
        };
        for px in (x0..x1).step_by(2) {
            let dx = ((px as f64 + 1.0) - cx) / r;
            let r2 = dx * dx + dy * dy;
            if r2 >= 1.0 {
                continue;
            }
            let dz = (1.0 - r2).sqrt();
            let v = add(
                add(scale(g.east, dx), scale(g.north, dy)),
                scale(g.front, dz),
            );
            let lat = v[2].clamp(-1.0, 1.0).asin().to_degrees();
            let lon = v[1].atan2(v[0]).to_degrees();
            let land = backdrop_is_land(lat, lon);
            let fresnel = (1.0 - dz as f32).powf(2.4);
            let base = if land {
                stage25d::lerp_rgb(ocean, sec, 0.34)
            } else {
                ocean
            };
            let lit = stage25d::lerp_rgb(base, pri, fresnel * 0.45);
            fb.blend_block_u8(px, py, 2, stage25d::scale_rgb(lit, scan), 255);
        }
    }
    draw_globe_lines(fb, pal, g);
}

fn draw_globe_lines(fb: &mut PixelFb, pal: &Palette, g: &Globe) {
    let grid = color_rgb(pal.grid);
    let sec = color_rgb(pal.secondary);
    let pri = color_rgb(pal.primary);
    for ring in globe_graticule_rings() {
        draw_globe_ring(fb, g, ring, grid, 0.45, 0.34);
    }
    for ring in globe_coast_rings() {
        draw_globe_ring(fb, g, &ring.2, sec, 0.65, 0.64);
    }
    fb.ring_aa(
        g.center.0 as f32,
        g.center.1 as f32,
        g.radius as f32,
        pri,
        1.15,
        3.2,
        0.85,
        true,
    );
}

fn draw_globe_ring(fb: &mut PixelFb, g: &Globe, ring: &[Vec3], col: [u8; 3], hw: f32, alpha: f32) {
    let mut prev: Option<(f32, f32)> = None;
    for &v in ring {
        let Some((x, y)) = g.project(v) else {
            prev = None;
            continue;
        };
        let cur = (x as f32, y as f32);
        if let Some(a) = prev {
            fb.line_aa(a, cur, col, hw, 0.0, alpha, false);
        }
        prev = Some(cur);
    }
}

fn draw_globe_drifters_static(
    fb: &mut PixelFb,
    pal: &Palette,
    g: &Globe,
    arr: &DrifterArray,
    max_spd: f64,
) {
    let (pri, warn, sec) = (
        color_rgb(pal.primary),
        color_rgb(pal.warn),
        color_rgb(pal.secondary),
    );
    for s in &arr.swarm {
        if let Some((sx, sy)) = g.project(geo_vec(s.lat, s.lon)) {
            let t = s.sst_c.map_or(0.5, |c| ((c - 2.0) / 28.0).clamp(0.0, 1.0)) as f32;
            let col = stage25d::lerp_rgb(sec, warn, t);
            fb.dot_glow(sx as f32, sy as f32, col, 1.4, 3.0, 0.72, true);
        }
    }
    for (i, tr) in arr.tracks.iter().enumerate() {
        let col = track_rgb(pal, i);
        let mut prev_top: Option<(f32, f32)> = None;
        let mut prev_sea: Option<(f32, f32)> = None;
        for f in &tr.fixes {
            let v = geo_vec(f.lat, f.lon);
            let alt = 1.0 + (f.speed_ms().unwrap_or(0.0) / max_spd).clamp(0.0, 1.0) * 0.08;
            let (Some(sea), Some(top)) = (g.project(v), g.project(scale(v, alt))) else {
                prev_top = None;
                prev_sea = None;
                continue;
            };
            let s_pt = (sea.0 as f32, sea.1 as f32);
            let t_pt = (top.0 as f32, top.1 as f32);
            if let (Some(a_top), Some(a_sea)) = (prev_top, prev_sea) {
                stage25d::fill_scan_quad(fb, [a_top, t_pt, s_pt, a_sea], col, 52);
                fb.line_aa(a_top, t_pt, col, 1.15, 2.2, 0.94, true);
            }
            prev_top = Some(t_pt);
            prev_sea = Some(s_pt);
        }
    }
    let _ = pri;
}

fn draw_velocity_roses(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DrifterArray,
    times: &[u64],
    utc: u64,
    ctrl: DrifterCtrl,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let rose_c = (w * 0.255, h * 0.50);
    let rose_r = (w * 0.215).min(h * 0.37).max(20.0);
    let top_box = (w * 0.52, h * 0.09, w * 0.445, h * 0.36);
    let bot_box = (w * 0.52, h * 0.55, w * 0.445, h * 0.36);
    let t0 = *times.first().unwrap_or(&0);
    let t1 = *times.last().unwrap_or(&1).max(&(t0 + 3600));
    let max_spd = arr.max_speed_ms().max(0.25) * 1.10;
    let focus = ctrl.track_focus % arr.tracks.len();
    let key = BackdropKey {
        tag: 432,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[3, t0, t1, focus as u64, u64::from(ctrl.atlantic_ref)]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_rose_static(fb, pal, arr, focus, rose_c, rose_r, max_spd);
        draw_rose_bench_static(fb, pal, arr, focus, top_box, bot_box, (t0, t1), max_spd);
    });
    draw_rose_cursors(
        fb,
        pal,
        arr,
        focus,
        rose_c,
        rose_r,
        top_box,
        bot_box,
        (t0, t1),
        utc,
        max_spd,
        pulse,
    );
}

fn draw_rose_static(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DrifterArray,
    focus: usize,
    center: (f32, f32),
    rad: f32,
    max_spd: f64,
) {
    let (cx, cy) = center;
    let (sec, grid) = (color_rgb(pal.secondary), color_rgb(pal.grid));
    stage25d::draw_arc_band(fb, center, rad * 0.94, rad * 1.08, 0.0, TAU, sec, 0.34);
    for k in 0..24 {
        let a = TAU * k as f32 / 24.0;
        let inner = if k % 6 == 0 { 0.85 } else { 0.92 };
        fb.line_aa(
            (cx + rad * inner * a.cos(), cy + rad * inner * a.sin()),
            (cx + rad * 1.03 * a.cos(), cy + rad * 1.03 * a.sin()),
            sec,
            0.60,
            1.0,
            0.62,
            true,
        );
    }
    for k in 1..=3 {
        fb.ring_aa(
            cx,
            cy,
            rad * 0.90 * (k as f32 / 3.0),
            grid,
            0.55,
            0.0,
            0.45,
            false,
        );
    }
    fb.line_aa(
        (cx - rad * 0.90, cy),
        (cx + rad * 0.90, cy),
        grid,
        0.55,
        0.0,
        0.50,
        false,
    );
    fb.line_aa(
        (cx, cy - rad * 0.90),
        (cx, cy + rad * 0.90),
        grid,
        0.55,
        0.0,
        0.50,
        false,
    );
    for (i, tr) in arr.tracks.iter().enumerate() {
        let col = track_rgb(pal, i);
        let mut prev: Option<(f32, f32)> = None;
        for f in &tr.fixes {
            let (Some(ve), Some(vn)) = (f.ve_ms, f.vn_ms) else {
                prev = None;
                continue;
            };
            let pt = (
                cx + (ve / max_spd).clamp(-0.95, 0.95) as f32 * rad * 0.86,
                cy - (vn / max_spd).clamp(-0.95, 0.95) as f32 * rad * 0.86,
            );
            if let Some(a) = prev {
                let (hw, al) = if i == focus {
                    (1.15, 0.92)
                } else {
                    (0.55, 0.28)
                };
                fb.line_aa(a, pt, col, hw, if i == focus { 2.2 } else { 0.8 }, al, true);
            }
            prev = Some(pt);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rose_bench_static(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DrifterArray,
    focus: usize,
    top_box: (f32, f32, f32, f32),
    bot_box: (f32, f32, f32, f32),
    tspan: (u64, u64),
    max_spd: f64,
) {
    draw_box(fb, pal, top_box);
    draw_box(fb, pal, bot_box);
    let span = (tspan.1 - tspan.0).max(3600) as f32;
    for (i, tr) in arr.tracks.iter().enumerate() {
        let col = track_rgb(pal, i);
        for pair in tr.fixes.windows(2) {
            if pair[1].utc.saturating_sub(pair[0].utc) > 10_800 {
                continue;
            }
            let (Some(s0), Some(s1)) = (pair[0].speed_ms(), pair[1].speed_ms()) else {
                continue;
            };
            let ax = top_box.0
                + ((pair[0].utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * top_box.2;
            let bx = top_box.0
                + ((pair[1].utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * top_box.2;
            let ay =
                top_box.1 + top_box.3 - (s0 / max_spd).clamp(0.0, 1.0) as f32 * top_box.3 * 0.90;
            let by =
                top_box.1 + top_box.3 - (s1 / max_spd).clamp(0.0, 1.0) as f32 * top_box.3 * 0.90;
            fb.line_aa(
                (ax, ay),
                (bx, by),
                col,
                if i == focus { 1.1 } else { 0.65 },
                1.8,
                if i == focus { 0.94 } else { 0.56 },
                true,
            );
        }
    }
    let mid_y = bot_box.1 + bot_box.3 * 0.5;
    fb.line_aa(
        (bot_box.0, mid_y),
        (bot_box.0 + bot_box.2, mid_y),
        color_rgb(pal.grid),
        0.6,
        0.0,
        0.55,
        false,
    );
    let tr = &arr.tracks[focus];
    let (sec, warn) = (color_rgb(pal.secondary), color_rgb(pal.warn));
    for pair in tr.fixes.windows(2) {
        if pair[1].utc.saturating_sub(pair[0].utc) > 10_800 {
            continue;
        }
        let ax = bot_box.0
            + ((pair[0].utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * bot_box.2;
        let bx = bot_box.0
            + ((pair[1].utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0) * bot_box.2;
        if let (Some(e0), Some(e1)) = (pair[0].ve_ms, pair[1].ve_ms) {
            let ay = mid_y - (e0 / max_spd).clamp(-1.0, 1.0) as f32 * bot_box.3 * 0.44;
            let by = mid_y - (e1 / max_spd).clamp(-1.0, 1.0) as f32 * bot_box.3 * 0.44;
            fb.line_aa((ax, ay), (bx, by), sec, 0.95, 1.8, 0.90, true);
        }
        if let (Some(n0), Some(n1)) = (pair[0].vn_ms, pair[1].vn_ms) {
            let ay = mid_y - (n0 / max_spd).clamp(-1.0, 1.0) as f32 * bot_box.3 * 0.44;
            let by = mid_y - (n1 / max_spd).clamp(-1.0, 1.0) as f32 * bot_box.3 * 0.44;
            fb.line_aa((ax, ay), (bx, by), warn, 0.95, 1.8, 0.90, true);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rose_cursors(
    fb: &mut PixelFb,
    pal: &Palette,
    arr: &DrifterArray,
    focus: usize,
    rose_c: (f32, f32),
    rose_r: f32,
    top_box: (f32, f32, f32, f32),
    bot_box: (f32, f32, f32, f32),
    tspan: (u64, u64),
    utc: u64,
    max_spd: f64,
    pulse: f32,
) {
    let hi = color_rgb(pal.kernel);
    let ret = color_rgb(pal.reticle);
    let span = (tspan.1 - tspan.0).max(3600) as f32;
    let u = ((utc.saturating_sub(tspan.0)) as f32 / span).clamp(0.0, 1.0);
    let cx = top_box.0 + u * top_box.2;
    fb.line_aa(
        (cx, top_box.1),
        (cx, top_box.1 + top_box.3),
        ret,
        0.75,
        2.0,
        0.82,
        true,
    );
    fb.line_aa(
        (cx, bot_box.1),
        (cx, bot_box.1 + bot_box.3),
        ret,
        0.75,
        2.0,
        0.82,
        true,
    );
    let tr = &arr.tracks[focus];
    if let Some(f) = tr.fix_near(utc, 3600) {
        if let (Some(ve), Some(vn)) = (f.ve_ms, f.vn_ms) {
            let pt = (
                rose_c.0 + (ve / max_spd).clamp(-0.95, 0.95) as f32 * rose_r * 0.86,
                rose_c.1 - (vn / max_spd).clamp(-0.95, 0.95) as f32 * rose_r * 0.86,
            );
            fb.line_aa(rose_c, pt, hi, 1.1, 2.4, 0.94, true);
            fb.ring_aa(pt.0, pt.1, 6.0 + 2.5 * pulse, hi, 0.90, 2.4, 0.96, true);
        }
        if let Some(s) = f.speed_ms() {
            let py =
                top_box.1 + top_box.3 - (s / max_spd).clamp(0.0, 1.0) as f32 * top_box.3 * 0.90;
            fb.ring_aa(cx, py, 5.5 + 2.0 * pulse, hi, 0.90, 2.2, 0.94, true);
        }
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

fn overlay_labels(
    buf: &mut Buffer,
    area: Rect,
    arr: &DrifterArray,
    times: &[u64],
    utc: u64,
    ctrl: DrifterCtrl,
) {
    if area.width < 36 || area.height < 12 {
        return;
    }
    match ctrl.view {
        DrifterView::CurrentTracks => overlay_tracks_labels(buf, area, arr, times, utc),
        DrifterView::OceanGlobe3D => {
            let (aw, ah) = (f32::from(area.width), f32::from(area.height));
            put_lbl(
                buf,
                area,
                2.0,
                1.0,
                "3D FRESNEL OCEAN GLOBE — ATLANTIC GYRE | DRAG TO ORBIT",
                bold(TEAL),
            );
            put_lbl(
                buf,
                area,
                aw * 0.55,
                ah * 0.05,
                "3D EDDY CURRENTS VOLUME (SPEED CURTAIN)",
                bold(MINT),
            );
        }
        DrifterView::VelocityRoses => overlay_roses_labels(buf, area, arr, times, ctrl),
    }
}

fn overlay_tracks_labels(
    buf: &mut Buffer,
    area: Rect,
    arr: &DrifterArray,
    times: &[u64],
    utc: u64,
) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let bounds = arr.bounds();
    let mbox = (aw * 0.03, ah * 0.08, aw * 0.51, ah * 0.82);
    put_lbl(
        buf,
        area,
        aw * 0.03,
        ah * 0.04,
        &format!(
            "LAGRANGIAN CURRENT TRACKS ({:.1}..{:.1}N, {:.1}..{:.1}E)",
            bounds.0, bounds.1, bounds.2, bounds.3
        ),
        bold(TEAL),
    );
    for (i, tr) in arr.tracks.iter().enumerate() {
        if let Some(f) = tr.fix_near(utc, 3600) {
            let (bx, by) = map_ll((f.lat, f.lon), bounds, mbox);
            put_lbl(buf, area, bx + 1.2, by - 0.6, &tr.id, bold(track_ink(i)));
        }
        let ly = ah * (0.048 + i as f32 * 0.215);
        put_lbl(
            buf,
            area,
            aw * 0.57,
            ly,
            &format!("{} (MAX {:.2} m/s)", tr.label, tr.max_speed_ms()),
            bold(track_ink(i)),
        );
    }
    if let (Some(&t0), Some(&t1)) = (times.first(), times.last()) {
        put_lbl(
            buf,
            area,
            aw * 0.57,
            ah * 0.925,
            &format_utc(t0, "%m-%d %HZ"),
            fg(MUTED),
        );
        put_lbl(
            buf,
            area,
            aw * 0.88,
            ah * 0.925,
            &format_utc(t1, "%m-%d %HZ"),
            fg(MUTED),
        );
    }
}

fn overlay_roses_labels(
    buf: &mut Buffer,
    area: Rect,
    arr: &DrifterArray,
    times: &[u64],
    ctrl: DrifterCtrl,
) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let max_spd = arr.max_speed_ms().max(0.25) * 1.10;
    let tr = &arr.tracks[ctrl.track_focus % arr.tracks.len()];
    put_lbl(
        buf,
        area,
        aw * 0.06,
        ah * 0.04,
        &format!("CURRENT VELOCITY ROSE (MAX {max_spd:.2} m/s)"),
        bold(MINT),
    );
    put_lbl(buf, area, aw * 0.252, ah * 0.095, "N", fg(TEAL));
    put_lbl(buf, area, aw * 0.252, ah * 0.895, "S", fg(MUTED));
    put_lbl(buf, area, aw * 0.015, ah * 0.50, "W", fg(MUTED));
    put_lbl(buf, area, aw * 0.482, ah * 0.50, "E", fg(TEAL));
    put_lbl(
        buf,
        area,
        aw * 0.265,
        ah * 0.36,
        &format!("{:.2}", max_spd * 0.33),
        fg(MUTED),
    );
    put_lbl(
        buf,
        area,
        aw * 0.265,
        ah * 0.24,
        &format!("{:.2}", max_spd * 0.67),
        fg(MUTED),
    );
    put_lbl(
        buf,
        area,
        aw * 0.52,
        ah * 0.045,
        "FLEET DRIFT SPEED COMPARISON (m/s)",
        bold(TEAL),
    );
    put_lbl(
        buf,
        area,
        aw * 0.52,
        ah * 0.505,
        &format!("{} — EAST Ve (TEAL) & NORTH Vn (AMBER) m/s", tr.label),
        bold(AMBER),
    );
    if let (Some(&t0), Some(&t1)) = (times.first(), times.last()) {
        put_lbl(
            buf,
            area,
            aw * 0.52,
            ah * 0.93,
            &format_utc(t0, "%m-%d %HZ"),
            fg(MUTED),
        );
        put_lbl(
            buf,
            area,
            aw * 0.87,
            ah * 0.93,
            &format_utc(t1, "%m-%d %HZ"),
            fg(MUTED),
        );
    }
}

fn render_text_fallback(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    arr: &DrifterArray,
    utc: u64,
) {
    if area.height < 4 || area.width < 20 {
        return;
    }
    let ch = if st.ascii { '=' } else { '━' };
    let max_spd = arr.max_speed_ms().max(0.2);
    for (i, tr) in arr.tracks.iter().enumerate() {
        let y = area.y + 1 + i as u16 * 2;
        if y >= area.bottom() {
            break;
        }
        let spd = tr
            .fix_near(utc, 3600)
            .and_then(DrifterFix::speed_ms)
            .unwrap_or(0.0);
        let len = ((spd / max_spd).clamp(0.0, 1.0) * f64::from(area.width.saturating_sub(24)))
            .round() as usize;
        let bar: String = std::iter::repeat_n(ch, len.max(1)).collect();
        write(
            buf,
            Rect::new(area.x + 1, y, area.width.saturating_sub(2), 1),
            &format!("{:<10} {:4.2}m/s {bar}", tr.id, spd),
            fg(track_ink(i)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_drifter_views_without_panic() {
        let mut snap = Snapshot::default();
        crate::providers::demo_drifters(&mut snap);
        let mut map = BTreeMap::new();
        map.insert("drifters".to_string(), snap);
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let arr = map["drifters"].drifters.as_deref().unwrap();
        let times = arr.time_grid();
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 32));
        render(&mut buf, Rect::new(0, 0, 120, 32), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let pal = theme::pal();
        for view in [
            DrifterView::CurrentTracks,
            DrifterView::OceanGlobe3D,
            DrifterView::VelocityRoses,
        ] {
            let ctrl = DrifterCtrl {
                view,
                ..DrifterCtrl::default()
            };
            draw_gpu_canvas(&mut fb, &pal, &st, arr, &times, times[60], ctrl, 15);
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
