//! HOLOCORE v3 NASA/JPL CNEOS Bolide Observatory:
//! interactive 3D Fresnel airburst globe (with honest 3D ECEF entry vectors when
//! velocity components are supplied), 2D world map + full UTC log-energy timeline
//! (preserving unlocated reports), and 0-80 km atmospheric detonation cross-section.
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        geo, kitty, palette_hash, pool, stage25d,
    },
    maps,
    model::{FireballEvent, Snapshot},
    orbit::{Vec3, cross, direction, dot, norm},
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{FireballCtrl, FireballSort, FireballView},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::TAU;

const RAIL_W: u16 = 34;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FireballClick {
    View(FireballView),
    EventUtc(u64),
    ToggleTour,
    CycleSort,
}

#[derive(Clone, Copy)]
struct GlobeCam {
    fwd: Vec3,
    east: Vec3,
    north: Vec3,
    cx: f32,
    cy: f32,
    rad: f32,
}

impl GlobeCam {
    fn new(lat_deg: f64, lon_deg: f64, cx: f32, cy: f32, rad: f32) -> Self {
        let lat = lat_deg.clamp(-72.0, 72.0);
        let fwd = direction(lat, lon_deg);
        let (sl, cl) = lon_deg.to_radians().sin_cos();
        let east = [-sl, cl, 0.0];
        let north = cross(fwd, east);
        Self {
            fwd,
            east,
            north,
            cx,
            cy,
            rad,
        }
    }

    #[inline(always)]
    fn project(&self, p: Vec3) -> (f32, f32, f64) {
        let sx = self.cx + dot(p, self.east) as f32 * self.rad;
        let sy = self.cy - dot(p, self.north) as f32 * self.rad;
        (sx, sy, dot(p, self.fwd))
    }
}

pub(crate) fn ordered_events(events: &[FireballEvent], sort: FireballSort) -> Vec<&FireballEvent> {
    let mut list: Vec<&FireballEvent> = events.iter().collect();
    match sort {
        FireballSort::Date => list.sort_by_key(|e| std::cmp::Reverse(e.utc)),
        FireballSort::Energy => list.sort_by(|a, b| {
            b.radiated_gj
                .unwrap_or(-1.0)
                .total_cmp(&a.radiated_gj.unwrap_or(-1.0))
                .then_with(|| b.utc.cmp(&a.utc))
        }),
        FireballSort::Altitude => list.sort_by(|a, b| {
            b.altitude_km
                .unwrap_or(-1.0)
                .total_cmp(&a.altitude_km.unwrap_or(-1.0))
                .then_with(|| b.utc.cmp(&a.utc))
        }),
    }
    list
}

fn format_utc(ts: u64, fmt: &str) -> String {
    i64::try_from(ts)
        .ok()
        .and_then(|t| sgp4::chrono::DateTime::from_timestamp(t, 0))
        .map_or_else(|| "--".into(), |t| t.format(fmt).to_string())
}

fn fireball_ctrl(st: &SceneState) -> FireballCtrl {
    st.tracking.map(|t| t.fireball).unwrap_or_default()
}

fn event_tier_color(pal: &Palette, ev: &FireballEvent) -> [u8; 3] {
    let kt = ev
        .impact_kt
        .unwrap_or_else(|| ev.radiated_gj.unwrap_or(0.0) * 0.03);
    if kt >= 2.0 {
        color_rgb(pal.alert)
    } else if kt >= 0.5 {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.primary)
    }
}

fn event_tier_ink(ev: &FireballEvent) -> Color {
    let kt = ev
        .impact_kt
        .unwrap_or_else(|| ev.radiated_gj.unwrap_or(0.0) * 0.03);
    if kt >= 2.0 {
        CORAL
    } else if kt >= 0.5 {
        AMBER
    } else {
        MINT
    }
}

fn atmo_layer(alt_km: f64) -> &'static str {
    if alt_km < 12.0 {
        "TROPOSPHERE"
    } else if alt_km < 50.0 {
        "STRATOSPHERE"
    } else if alt_km < 85.0 {
        "MESOSPHERE"
    } else {
        "THERMOSPHERE"
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let snap = st.snapshots.get("fireballs");
    let ctrl = fireball_ctrl(st);
    let raw = snap.and_then(|s| s.fireballs.as_deref()).map(Vec::as_slice);
    draw_header(buf, r, st, snap, raw, ctrl);
    let Some(raw) = raw else {
        let msg = if snap.is_some_and(|s| s.error.is_some()) {
            " JPL CNEOS ARCHIVE UNAVAILABLE"
        } else {
            " AWAITING NASA/JPL CNEOS ARCHIVE"
        };
        write(buf, row(r, 2), msg, bold(AMBER));
        return;
    };
    if raw.is_empty() {
        write(
            buf,
            row(r, 2),
            " NO FIREBALL REPORTS IN ARCHIVE WINDOW",
            fg(MUTED),
        );
        return;
    }
    let ordered = ordered_events(raw, ctrl.sort);
    let active_idx = ctrl.resolved_index(&ordered, st.tick);
    draw_subbar(buf, r, &ordered, active_idx, ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, &ordered, active_idx, ctrl);
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: Option<&Snapshot>,
    raw: Option<&[FireballEvent]>,
    ctrl: FireballCtrl,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " NASA CNEOS / BOLIDE ARCHIVE", bold(TEAL));
    if r.width >= 68 {
        let x0 = head.x + 29;
        write(
            buf,
            Rect::new(x0, head.y, 10, 1),
            " 3D GLOBE ",
            pill_style(ctrl.view == FireballView::Globe3D),
        );
        write(
            buf,
            Rect::new(x0 + 11, head.y, 8, 1),
            " 2D MAP ",
            pill_style(ctrl.view == FireballView::Map2D),
        );
        write(
            buf,
            Rect::new(x0 + 20, head.y, 8, 1),
            " ATMO ",
            pill_style(ctrl.view == FireballView::AtmoProfile),
        );
    }
    let (badge, col) = header_badge(st.demo, snap, raw, ctrl);
    if r.width >= 82 {
        right(buf, head, badge, bold(col));
    } else if r.height > 1 {
        write(buf, row(r, 1), badge, bold(col));
    }
}

fn header_badge(
    demo: bool,
    snap: Option<&Snapshot>,
    raw: Option<&[FireballEvent]>,
    ctrl: FireballCtrl,
) -> (&'static str, Color) {
    if raw.is_none() {
        return (" [OFFLINE] ", AMBER);
    }
    if demo {
        return (" [DEMO] CNEOS ARCHIVE ", AMBER);
    }
    if snap.is_some_and(|s| s.error.is_some()) {
        return (" [CACHED] ARCHIVE ", AMBER);
    }
    if ctrl.tour_disabled || ctrl.pinned_utc.is_some() {
        return (" [LOCK] BOLIDE ", MINT);
    }
    (" [TOUR] CNEOS ", TEAL)
}

fn draw_subbar(
    buf: &mut Buffer,
    r: Rect,
    ordered: &[&FireballEvent],
    active_idx: usize,
    ctrl: FireballCtrl,
) {
    if r.height < 3 {
        return;
    }
    let ev = ordered[active_idx];
    let located = ordered.iter().filter(|e| e.location.is_some()).count();
    let utc = format_utc(ev.utc, "%Y-%m-%d %H:%MZ");
    let yield_str = ev
        .impact_kt
        .map(|k| format!("{k:.2} kt"))
        .or_else(|| ev.radiated_gj.map(|g| format!("{g:.1} GJ")))
        .unwrap_or_else(|| "--".into());
    let alt_str = ev
        .altitude_km
        .map_or_else(|| "ALT --".into(), |a| format!("{a:.1} km"));
    let left = format!(
        " {} EVENTS ({located} LOC) | {utc} / {yield_str} / {alt_str}",
        ordered.len()
    );
    write(buf, row(r, 1), &left, bold(event_tier_ink(ev)));
    if r.width >= 84 {
        let mode = if ctrl.tour_disabled || ctrl.pinned_utc.is_some() {
            "LOCK"
        } else {
            "TOUR"
        };
        let info = format!(
            " {}/{len} / SORT {} / {mode} ",
            active_idx + 1,
            ctrl.sort.label(),
            len = ordered.len()
        );
        right(buf, row(r, 1), &info, fg(TEAL));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    ordered: &[&FireballEvent],
    active_idx: usize,
    ctrl: FireballCtrl,
) {
    let wide = r.width >= 96 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, ordered, active_idx, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_dossier_rail(buf, rail, ordered, active_idx, ctrl, st.ascii);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 86 {
        " A/D View / W/S Event / F Sort / T Tour/Lock / Drag Orbit / +/- Zoom   |   HISTORICAL ARCHIVE"
    } else {
        " A/D View / W/S Event / F Sort / T Lock"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_dossier_rail(
    buf: &mut Buffer,
    r: Rect,
    ordered: &[&FireballEvent],
    active_idx: usize,
    ctrl: FireballCtrl,
    ascii: bool,
) {
    let ev = ordered[active_idx];
    write(buf, row(r, 0), " BOLIDE DETONATION DOSSIER", bold(TEAL));
    write(
        buf,
        row(r, 1),
        &format!(" UTC    {}", format_utc(ev.utc, "%Y-%m-%d %H:%M:%SZ")),
        bold(MINT),
    );
    let coord = ev.location.map_or_else(
        || " COORD  UNLOCATED (TIMELINE ONLY)".into(),
        |(lat, lon)| format!(" COORD  {lat:+6.2}, {lon:+7.2}"),
    );
    write(
        buf,
        row(r, 2),
        &coord,
        fg(if ev.location.is_some() { TEAL } else { AMBER }),
    );
    let gj = ev
        .radiated_gj
        .map_or_else(|| "--".into(), |g| format!("{g:.1} GJ"));
    let kt = ev
        .impact_kt
        .map_or_else(|| "--".into(), |k| format!("{k:.2} kt TNT"));
    write(
        buf,
        row(r, 3),
        &format!(" YIELD  {kt} ({gj})"),
        bold(event_tier_ink(ev)),
    );
    draw_altitude_and_velocity(buf, r, ev, ascii);
    draw_event_catalog(buf, r, ordered, active_idx, ctrl);
}

fn draw_altitude_and_velocity(buf: &mut Buffer, r: Rect, ev: &FireballEvent, ascii: bool) {
    let alt_line = match ev.altitude_km {
        Some(alt) => {
            let fill = ((alt / 70.0).clamp(0.0, 1.0) * 8.0).round() as usize;
            let (hi_c, lo_c) = if ascii { ('#', '.') } else { ('█', '░') };
            let bar: String = (0..8).map(|i| if i < fill { hi_c } else { lo_c }).collect();
            format!(" ALT    {alt:4.1}km {bar} {}", &atmo_layer(alt)[..5])
        }
        None => " ALT    -- (UNREPORTED)".into(),
    };
    write(buf, row(r, 4), &alt_line, fg(TEAL));
    let vel_line = match (ev.velocity_kms, ev.vel_ecef) {
        (Some(v), Some(_)) => format!(" VEL    {v:.1} km/s [3D ECEF VEC]"),
        (Some(v), None) => format!(" VEL    {v:.1} km/s (SCALAR)"),
        (None, _) => " VEL    -- (UNREPORTED)".into(),
    };
    write(
        buf,
        row(r, 5),
        &vel_line,
        fg(if ev.vel_ecef.is_some() { MINT } else { MUTED }),
    );
}

fn format_catalog_row(ev: &FireballEvent, active: bool) -> String {
    let mark = if active { ">" } else { " " };
    let loc_tag = if ev.location.is_some() { " " } else { "?" };
    let date = format_utc(ev.utc, "%y-%m-%d");
    let energy = ev
        .impact_kt
        .map(|k| format!("{k:5.2}kt"))
        .or_else(|| ev.radiated_gj.map(|g| format!("{g:5.0}GJ")))
        .unwrap_or_else(|| "   --  ".into());
    let alt = ev
        .altitude_km
        .map_or_else(|| "  -- ".into(), |a| format!("{a:4.1}k"));
    format!(" {mark}{loc_tag}{date} {energy} {alt}")
}

fn draw_event_catalog(
    buf: &mut Buffer,
    r: Rect,
    ordered: &[&FireballEvent],
    active_idx: usize,
    ctrl: FireballCtrl,
) {
    write(
        buf,
        row(r, 7),
        &format!(" ARCHIVE ({} / W/S / F SORT)", ctrl.sort.label()),
        bold(TEAL),
    );
    let max_rows = r.height.saturating_sub(10) as usize;
    let start = catalog_window_start(active_idx, ordered.len(), max_rows);
    for (slot, (idx, ev)) in ordered
        .iter()
        .enumerate()
        .skip(start)
        .take(max_rows)
        .enumerate()
    {
        let y = 8 + slot as u16;
        let line = format_catalog_row(ev, idx == active_idx);
        let sty = if idx == active_idx {
            theme::selected()
        } else {
            fg(event_tier_ink(ev))
        };
        write(buf, row(r, y), &line, sty);
    }
    let foot_y = r.height.saturating_sub(1);
    if foot_y > 8 {
        let locked = ctrl.tour_disabled || ctrl.pinned_utc.is_some();
        let mode = if locked {
            " MODE   LOCKED (T TOUR) / F SORT"
        } else {
            " MODE   AUTO-TOUR (T LOCK) / F"
        };
        write(buf, row(r, foot_y), mode, fg(TEAL));
    }
}

fn catalog_window_start(active: usize, len: usize, visible: usize) -> usize {
    if visible == 0 || len <= visible {
        return 0;
    }
    active.saturating_sub(visible / 2).min(len - visible)
}

fn pick_header_pill(col: u16, row_y: u16, r: Rect) -> Option<FireballClick> {
    if row_y != r.y || r.width < 68 {
        return None;
    }
    let x0 = r.x + 29;
    if (x0..x0 + 10).contains(&col) {
        Some(FireballClick::View(FireballView::Globe3D))
    } else if (x0 + 11..x0 + 19).contains(&col) {
        Some(FireballClick::View(FireballView::Map2D))
    } else if (x0 + 20..x0 + 28).contains(&col) {
        Some(FireballClick::View(FireballView::AtmoProfile))
    } else {
        None
    }
}

pub(crate) fn pick_click(
    col: u16,
    row_y: u16,
    r: Rect,
    events: Option<&[FireballEvent]>,
    ctrl: FireballCtrl,
    tick: u64,
) -> Option<FireballClick> {
    if let Some(hit) = pick_header_pill(col, row_y, r) {
        return Some(hit);
    }
    if r.width < 96 || r.height < 16 {
        return None;
    }
    let rail_x = r.right().saturating_sub(RAIL_W);
    if col < rail_x || row_y < r.y + 2 || row_y + 1 >= r.bottom() {
        return None;
    }
    pick_rail_click(
        row_y - (r.y + 2),
        r.height.saturating_sub(3),
        events,
        ctrl,
        tick,
    )
}

fn pick_rail_click(
    rel: u16,
    rail_h: u16,
    events: Option<&[FireballEvent]>,
    ctrl: FireballCtrl,
    tick: u64,
) -> Option<FireballClick> {
    if rel == 7 {
        return Some(FireballClick::CycleSort);
    }
    if rel + 1 == rail_h {
        return Some(FireballClick::ToggleTour);
    }
    let ordered = ordered_events(events?, ctrl.sort);
    let max_rows = rail_h.saturating_sub(10) as usize;
    let start = catalog_window_start(ctrl.resolved_index(&ordered, tick), ordered.len(), max_rows);
    let slot = rel.checked_sub(8)? as usize;
    (slot < max_rows)
        .then(|| ordered.get(start + slot))
        .flatten()
        .map(|e| FireballClick::EventUtc(e.utc))
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    ordered: &[&FireballEvent],
    active_idx: usize,
    ctrl: FireballCtrl,
) {
    let pal = theme::pal();
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let active_utc = ordered[active_idx].utc;
    let sig = holo::sig_hash(&[
        0x424F_4C49_4445,
        ordered.len() as u64,
        active_utc,
        ctrl.view as u64,
        ctrl.sort as u64,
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
            draw_gpu_canvas(fb, &pal, st, ordered, active_idx, ctrl, pulse_tick);
        })
    {
        holo::register_rect(area);
        overlay_canvas_labels(buf, area, ctrl.view);
        return;
    }
    render_text_fallback(buf, area, st, ordered, active_idx);
}

fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    ordered: &[&FireballEvent],
    active_idx: usize,
    ctrl: FireballCtrl,
    pulse_tick: u64,
) {
    fb.fill_bg(color_rgb(pal.panel));
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * TAU).sin();
    match ctrl.view {
        FireballView::Globe3D => draw_globe_3d(fb, pal, st, ordered, active_idx, ctrl, pulse),
        FireballView::Map2D => draw_map_2d(fb, pal, ordered, active_idx, pulse),
        FireballView::AtmoProfile => draw_atmo_profile(fb, pal, ordered, active_idx, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn focus_lat_lon(ordered: &[&FireballEvent], active_idx: usize) -> (f64, f64) {
    ordered[active_idx]
        .location
        .or_else(|| ordered.iter().find_map(|e| e.location))
        .unwrap_or((20.0, 0.0))
}

fn draw_globe_3d(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    ordered: &[&FireballEvent],
    active_idx: usize,
    ctrl: FireballCtrl,
    pulse: f32,
) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 2.4);
    let rad = (w.min(h) * 0.43 * zoom).max(16.0);
    let (fl, fo) = focus_lat_lon(ordered, active_idx);
    let cam_lon = fo + f64::from(st.camera.yaw_off.to_degrees());
    let cam_lat = (fl * 0.65 - f64::from(st.camera.pitch_off.to_degrees())).clamp(-68.0, 68.0);
    let cam = GlobeCam::new(cam_lat, cam_lon, w * 0.5, h * 0.5, rad);
    let key = BackdropKey {
        tag: 422,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: palette_hash(*pal),
        params: holo::sig_hash(&[
            u64::from(cam.cx.to_bits()),
            u64::from(cam.cy.to_bits()),
            u64::from(cam.rad.to_bits()),
        ]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_deep_stars(fb, pal, cam);
        rasterize_bolide_globe(fb, pal, cam);
    });
    draw_globe_vectors(fb, pal, cam);
    fb.ring_aa(
        cam.cx,
        cam.cy,
        rad + 0.5,
        color_rgb(pal.primary),
        0.9,
        3.4,
        0.84,
        true,
    );
    draw_globe_bolides(fb, pal, ordered, active_idx, cam, pulse);
}

fn draw_deep_stars(fb: &mut PixelFb, pal: &Palette, cam: GlobeCam) {
    let dim = color_rgb(pal.muted);
    let grid = color_rgb(pal.grid);
    let r2_limit = (cam.rad + 4.0) * (cam.rad + 4.0);
    let mut s = 0x434E_454F_5335u64;
    for _ in 0..84 {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = ((s >> 33) as usize) % fb.w.max(1);
        let y = ((s >> 17) as usize) % fb.h.max(1);
        let dx = x as f32 - cam.cx;
        let dy = y as f32 - cam.cy;
        if dx * dx + dy * dy > r2_limit {
            fb.blend_over(x, y, if (s & 3) == 0 { grid } else { dim }, 0.46);
        }
    }
}

fn overlay_canvas_labels(buf: &mut Buffer, area: Rect, view: FireballView) {
    if area.width < 36 || area.height < 12 {
        return;
    }
    match view {
        FireballView::Map2D => {
            let y = area.y + (f32::from(area.height) * 0.74) as u16;
            if y < area.bottom() {
                write(
                    buf,
                    Rect::new(area.x + 2, y, area.width.saturating_sub(4), 1),
                    "UTC LOG-ENERGY TIMELINE (HOLLOW DIAMOND = UNLOCATED)",
                    fg(TEAL),
                );
            }
        }
        FireballView::AtmoProfile => overlay_atmo_labels(buf, area),
        FireballView::Globe3D => {}
    }
}

fn overlay_atmo_labels(buf: &mut Buffer, area: Rect) {
    let h = f32::from(area.height);
    let y_top = area.y + (h * 0.07) as u16;
    let y_strat = area.y + (h * 0.36) as u16;
    let y_trop = area.y + (h * 0.74) as u16;
    let y_na = area.bottom().saturating_sub(2);
    for (y, lbl, col) in [
        (y_top, "80km  MESOSPHERE", TEAL),
        (y_strat, "50km  STRATOSPHERE", MINT),
        (y_trop, "12km  TROPOSPHERE", AMBER),
        (
            y_na,
            "N/A   UNREPORTED ALT  |  ENERGY: 1 GJ -> 10k GJ (LOG10)",
            MUTED,
        ),
    ] {
        if y < area.bottom() {
            write(
                buf,
                Rect::new(area.x + 2, y, area.width.saturating_sub(4), 1),
                lbl,
                fg(col),
            );
        }
    }
}

fn write_2x2(stripe: &mut [u8], stride: usize, w: usize, x: usize, ly: usize, col: [u8; 3]) {
    let px = [col[0], col[1], col[2], 255];
    let rows = stripe.len() / stride;
    let y1 = (ly + 2).min(rows);
    let x1 = (x + 2).min(w);
    for ry in ly..y1 {
        let base = ry * stride;
        for out in stripe[base + x * 4..base + x1 * 4].as_chunks_mut::<4>().0 {
            *out = px;
        }
    }
}

fn rasterize_bolide_globe(fb: &mut PixelFb, pal: &Palette, cam: GlobeCam) {
    let ocean = color_rgb(pal.night_bg);
    let rim = color_rgb(pal.primary);
    let x0 = ((cam.cx - cam.rad - 1.0).floor().max(0.0) as usize) & !1;
    let x1 = ((cam.cx + cam.rad + 1.0).ceil() as usize).min(fb.w);
    let y0 = ((cam.cy - cam.rad - 1.0).floor().max(0.0) as usize) & !1;
    let y1 = ((cam.cy + cam.rad + 1.0).ceil() as usize).min(fb.h);
    let slice_y1 = (y1 + 1).min(fb.h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let inv_r = 1.0 / f64::from(cam.rad);
    let stride = fb.w * 4;
    let width = fb.w;
    pool::par_rows_mut(
        &mut fb.rgba[y0 * stride..slice_y1 * stride],
        stride,
        2,
        24,
        |ry, stripe| {
            let rows = stripe.len() / stride;
            for ly in (0..rows).step_by(2) {
                let py = y0 + ry + ly;
                if py >= y1 {
                    break;
                }
                let ny = (f64::from(cam.cy) - (py as f64 + 1.0)) * inv_r;
                let ny2 = ny * ny;
                if ny2 >= 1.0 {
                    continue;
                }
                for px in (x0..x1).step_by(2) {
                    let nx = (px as f64 + 1.0 - f64::from(cam.cx)) * inv_r;
                    let r2 = nx * nx + ny2;
                    if r2 >= 1.0 {
                        continue;
                    }
                    let nz = (1.0 - r2).sqrt();
                    let shade = 0.55 + 0.45 * (nz as f32).powf(0.75);
                    let fres = ((1.0 - nz) as f32).powf(2.5) * 0.48;
                    let col = stage25d::lerp_rgb(stage25d::scale_rgb(ocean, shade), rim, fres);
                    write_2x2(stripe, stride, width, px, ly, col);
                }
            }
        },
    );
}

fn draw_globe_vectors(fb: &mut PixelFb, pal: &Palette, cam: GlobeCam) {
    let grid = color_rgb(pal.grid);
    let coast = stage25d::lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.primary), 0.35);
    for ring in maps::globe_graticule_rings() {
        draw_front_polyline(fb, cam, ring, grid, 0.42, 0.28);
    }
    for (center, sin_rad, pts) in maps::globe_coast_rings() {
        if dot(*center, cam.fwd) < -*sin_rad - 0.05 {
            continue;
        }
        draw_front_polyline(fb, cam, pts, coast, 0.80, 0.82);
    }
}

fn draw_front_polyline(
    fb: &mut PixelFb,
    cam: GlobeCam,
    pts: &[Vec3],
    rgb: [u8; 3],
    hw: f32,
    alpha: f32,
) {
    let mut prev: Option<(f32, f32, f64)> = None;
    for &p in pts {
        let cur = cam.project(p);
        if let Some(a) = prev
            && a.2 > -0.02
            && cur.2 > -0.02
        {
            let depth = ((a.2.min(cur.2)).clamp(0.0, 1.0) as f32) * 0.65 + 0.35;
            fb.line_aa(
                (a.0, a.1),
                (cur.0, cur.1),
                rgb,
                hw,
                0.0,
                alpha * depth,
                false,
            );
        }
        prev = Some(cur);
    }
}

fn beacon_radius(ev: &FireballEvent) -> f32 {
    let gj = ev.radiated_gj.unwrap_or(4.0).max(1.0);
    (1.8 + (gj.log10() as f32) * 1.45).clamp(2.0, 8.5)
}

fn draw_globe_bolides(
    fb: &mut PixelFb,
    pal: &Palette,
    ordered: &[&FireballEvent],
    active_idx: usize,
    cam: GlobeCam,
    pulse: f32,
) {
    let hi = color_rgb(pal.kernel);
    for (idx, ev) in ordered.iter().enumerate() {
        let Some((lat, lon)) = ev.location else {
            continue;
        };
        let p = direction(lat, lon);
        let (sx, sy, sz) = cam.project(p);
        if sz <= 0.0 {
            continue;
        }
        let col = event_tier_color(pal, ev);
        let br = beacon_radius(ev);
        if idx == active_idx {
            draw_active_globe_bolide(fb, pal, ev, p, (sx, sy), br, col, hi, cam, pulse);
        } else {
            fb.dot_glow(sx, sy, col, br * 0.55, br * 1.65, 0.72, true);
            fb.pixel_blip(sx, sy, col, hi, 1);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_active_globe_bolide(
    fb: &mut PixelFb,
    pal: &Palette,
    ev: &FireballEvent,
    pos_unit: Vec3,
    screen: (f32, f32),
    br: f32,
    col: [u8; 3],
    hi: [u8; 3],
    cam: GlobeCam,
    pulse: f32,
) {
    let (sx, sy) = screen;
    // Honest 3D entry streak ONLY when NASA supplies ECEF velocity vector components!
    if let Some(vel) = ev.vel_ecef {
        let spd = norm(vel).max(1e-6);
        let tail_len = 0.28;
        let tail_3d = [
            pos_unit[0] - (vel[0] / spd) * tail_len,
            pos_unit[1] - (vel[1] / spd) * tail_len,
            pos_unit[2] - (vel[2] / spd) * tail_len,
        ];
        let (tx, ty, _) = cam.project(tail_3d);
        let mid = ((tx + sx) * 0.5, (ty + sy) * 0.5);
        fb.line_aa(
            (tx, ty),
            (sx, sy),
            color_rgb(pal.warn),
            1.0,
            3.6,
            0.72,
            true,
        );
        fb.line_aa(mid, (sx, sy), hi, 0.85, 2.2, 0.92, true);
    }
    fb.ring_aa(sx, sy, br + 4.5 + 4.5 * pulse, col, 0.9, 2.8, 0.86, true);
    fb.ring_aa(sx, sy, br + 11.0 + 5.0 * pulse, col, 0.55, 1.8, 0.42, true);
    fb.dot_glow(sx, sy, hi, br * 0.85, br * 2.4, 0.96, true);
    fb.line_aa((sx - 15.0, sy), (sx - 7.0, sy), hi, 0.7, 1.4, 0.85, true);
    fb.line_aa((sx + 7.0, sy), (sx + 15.0, sy), hi, 0.7, 1.4, 0.85, true);
    fb.line_aa((sx, sy - 15.0), (sx, sy - 7.0), hi, 0.7, 1.4, 0.85, true);
    fb.line_aa((sx, sy + 7.0), (sx, sy + 15.0), hi, 0.7, 1.4, 0.85, true);
}

fn draw_map_2d(
    fb: &mut PixelFb,
    pal: &Palette,
    ordered: &[&FireballEvent],
    active_idx: usize,
    pulse: f32,
) {
    let pad_x = (fb.w as f32 * 0.03).clamp(6.0, 18.0);
    let pad_y = (fb.h as f32 * 0.04).clamp(6.0, 14.0);
    let usable_h = (fb.h as f32 - 2.0 * pad_y).max(32.0);
    let map_h = usable_h * 0.74;
    let mbox = (pad_x, pad_y, (fb.w as f32 - 2.0 * pad_x).max(24.0), map_h);
    let tbox = (
        pad_x,
        pad_y + map_h + 6.0,
        mbox.2,
        (usable_h - map_h - 6.0).max(16.0),
    );
    rasterize_map_2d_bg(fb, pal, mbox);
    draw_map_2d_vectors(fb, pal, mbox);
    draw_map_2d_bolides(fb, pal, ordered, active_idx, mbox, pulse);
    draw_utc_timeline(fb, pal, ordered, active_idx, tbox, pulse);
}

fn map_xy(lat: f64, lon: f64, mbox: (f32, f32, f32, f32)) -> (f32, f32) {
    let (x0, y0, mw, mh) = mbox;
    let u = ((lon + 180.0) / 360.0).clamp(0.0, 1.0) as f32;
    let v = ((90.0 - lat) / 180.0).clamp(0.0, 1.0) as f32;
    (x0 + u * mw, y0 + v * mh)
}

fn rasterize_map_2d_bg(fb: &mut PixelFb, pal: &Palette, mbox: (f32, f32, f32, f32)) {
    let (mx0, my0, mw, mh) = mbox;
    let x0 = (mx0.floor() as usize).min(fb.w);
    let x1 = ((mx0 + mw).ceil() as usize).min(fb.w);
    let y0 = (my0.floor() as usize).min(fb.h);
    let y1 = ((my0 + mh).ceil() as usize).min(fb.h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let ocean = color_rgb(pal.night_bg);
    for y in y0..y1 {
        fb.blend_span_u8(y, x0, x1, ocean, 256);
    }
}

fn draw_map_2d_vectors(fb: &mut PixelFb, pal: &Palette, mbox: (f32, f32, f32, f32)) {
    let grid = color_rgb(pal.grid);
    let coast = stage25d::lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.primary), 0.35);
    let (x0, y0, mw, mh) = mbox;
    for lat in [-60.0, -30.0, 0.0, 30.0, 60.0] {
        let (_, y) = map_xy(lat, 0.0, mbox);
        fb.line_aa((x0, y), (x0 + mw, y), grid, 0.45, 0.0, 0.32, false);
    }
    for lon in [-120.0, -60.0, 0.0, 60.0, 120.0] {
        let (x, _) = map_xy(0.0, lon, mbox);
        fb.line_aa((x, y0), (x, y0 + mh), grid, 0.45, 0.0, 0.32, false);
    }
    for ring in maps::coasts_lod(fb.w, 1.0) {
        for pair in ring.verts.windows(2) {
            if (pair[0].lon - pair[1].lon).abs() > 160.0 {
                continue;
            }
            let a = map_xy(pair[0].lat, pair[0].lon, mbox);
            let b = map_xy(pair[1].lat, pair[1].lon, mbox);
            fb.line_aa(a, b, coast, 0.78, 0.0, 0.80, false);
        }
    }
}

fn draw_map_2d_bolides(
    fb: &mut PixelFb,
    pal: &Palette,
    ordered: &[&FireballEvent],
    active_idx: usize,
    mbox: (f32, f32, f32, f32),
    pulse: f32,
) {
    let hi = color_rgb(pal.kernel);
    for (idx, ev) in ordered.iter().enumerate() {
        let Some((lat, lon)) = ev.location else {
            continue;
        };
        let (sx, sy) = map_xy(lat, lon, mbox);
        let col = event_tier_color(pal, ev);
        let br = beacon_radius(ev);
        if idx == active_idx {
            fb.ring_aa(sx, sy, br + 4.5 + 4.0 * pulse, col, 0.9, 2.6, 0.90, true);
            fb.dot_glow(sx, sy, hi, br * 0.85, br * 2.2, 0.96, true);
        } else {
            fb.dot_glow(sx, sy, col, br * 0.55, br * 1.5, 0.72, true);
            fb.pixel_blip(sx, sy, col, hi, 1);
        }
    }
}

fn draw_utc_timeline(
    fb: &mut PixelFb,
    pal: &Palette,
    ordered: &[&FireballEvent],
    active_idx: usize,
    tbox: (f32, f32, f32, f32),
    pulse: f32,
) {
    let (tx0, ty0, tw, th) = tbox;
    let edge = color_rgb(pal.edge);
    let hi = color_rgb(pal.kernel);
    fb.line_aa((tx0, ty0), (tx0 + tw, ty0), edge, 0.65, 0.0, 0.70, false);
    fb.line_aa(
        (tx0, ty0 + th),
        (tx0 + tw, ty0 + th),
        edge,
        0.65,
        0.0,
        0.60,
        false,
    );
    let min_t = ordered.iter().map(|e| e.utc).min().unwrap_or(0);
    let max_t = ordered.iter().map(|e| e.utc).max().unwrap_or(min_t + 1);
    let span = (max_t.saturating_sub(min_t)).max(1) as f64;
    let base_y = ty0 + th - 3.0;
    let usable_h = (th - 8.0).max(6.0);
    for (idx, ev) in ordered.iter().enumerate() {
        let u = ((ev.utc.saturating_sub(min_t)) as f64 / span).clamp(0.0, 1.0) as f32;
        let x = tx0 + 6.0 + u * (tw - 12.0).max(1.0);
        let log_e = (ev.radiated_gj.unwrap_or(1.0).max(1.0).log10() as f32 / 4.2).clamp(0.08, 1.0);
        let top_y = base_y - log_e * usable_h;
        let col = event_tier_color(pal, ev);
        let active = idx == active_idx;
        let alpha = if active { 0.96 } else { 0.62 };
        fb.line_aa(
            (x, base_y),
            (x, top_y),
            col,
            if active { 1.2 } else { 0.7 },
            1.6,
            alpha,
            true,
        );
        if ev.location.is_none() {
            // Hollow diamond marker distinguishes unlocated bolides honestly!
            let d = if active { 4.5 + pulse } else { 3.2 };
            let pts = [
                (x, top_y - d),
                (x + d, top_y),
                (x, top_y + d),
                (x - d, top_y),
            ];
            for i in 0..4 {
                fb.line_aa(pts[i], pts[(i + 1) % 4], hi, 0.75, 1.4, 0.92, true);
            }
        } else if active {
            fb.ring_aa(x, top_y, 4.0 + 2.5 * pulse, hi, 0.8, 2.0, 0.92, true);
        }
    }
}

fn draw_atmo_profile(
    fb: &mut PixelFb,
    pal: &Palette,
    ordered: &[&FireballEvent],
    active_idx: usize,
    pulse: f32,
) {
    let px0 = (fb.w as f32 * 0.07).clamp(16.0, 42.0);
    let px1 = fb.w as f32 - (fb.w as f32 * 0.04).clamp(10.0, 24.0);
    let py0 = (fb.h as f32 * 0.06).clamp(10.0, 22.0);
    let py1 = fb.h as f32 - (fb.h as f32 * 0.14).clamp(22.0, 44.0);
    let pw = (px1 - px0).max(20.0);
    let ph = (py1 - py0).max(20.0);
    draw_atmo_strata(fb, pal, (px0, py0, pw, ph));
    let hi = color_rgb(pal.kernel);
    for (idx, ev) in ordered.iter().enumerate() {
        let log_e = (ev.radiated_gj.unwrap_or(1.0).max(1.0).log10() as f32 / 4.2).clamp(0.02, 0.98);
        let x = px0 + log_e * pw;
        let y = match ev.altitude_km {
            Some(alt) => py1 - ((alt as f32 / 80.0).clamp(0.0, 1.0)) * ph,
            None => py1 + 12.0,
        };
        let col = event_tier_color(pal, ev);
        let br = beacon_radius(ev);
        if idx == active_idx {
            fb.line_aa((px0, y), (px0 + pw, y), col, 0.65, 1.4, 0.52, true);
            fb.line_aa((x, py0), (x, py1), col, 0.65, 1.4, 0.52, true);
            fb.ring_aa(x, y, br + 6.0 + 4.5 * pulse, col, 1.0, 3.0, 0.94, true);
            fb.dot_glow(x, y, hi, br * 1.05, br * 2.8, 0.98, true);
        } else {
            fb.ring_aa(x, y, br + 1.5, col, 0.6, 1.6, 0.58, true);
            fb.dot_glow(x, y, col, br * 0.85, br * 2.0, 0.88, true);
            fb.pixel_blip(x, y, col, hi, 1);
        }
    }
}

fn draw_atmo_strata(fb: &mut PixelFb, pal: &Palette, box_rect: (f32, f32, f32, f32)) {
    let (x0, y0, w, h) = box_rect;
    let y_trop = y0 + h * (1.0 - 12.0 / 80.0);
    let y_strat = y0 + h * (1.0 - 50.0 / 80.0);
    stage25d::fill_bayer_band(
        fb,
        y_trop as usize,
        (y0 + h) as usize,
        color_rgb(pal.secondary),
        0.30,
        48,
    );
    stage25d::fill_bayer_band(
        fb,
        y_strat as usize,
        y_trop as usize,
        color_rgb(pal.primary),
        0.22,
        34,
    );
    stage25d::fill_bayer_band(
        fb,
        y0 as usize,
        y_strat as usize,
        color_rgb(pal.grid),
        0.16,
        26,
    );
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    for y in [y0, y_strat, y_trop, y0 + h] {
        fb.line_aa((x0, y), (x0 + w, y), edge, 0.65, 0.0, 0.68, false);
    }
    for k in 0..=4 {
        let x = x0 + w * (k as f32 / 4.0);
        fb.line_aa((x, y0), (x, y0 + h), grid, 0.45, 0.0, 0.35, false);
    }
}

fn render_text_fallback(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    ordered: &[&FireballEvent],
    active_idx: usize,
) {
    if area.width < 4 || area.height < 4 {
        return;
    }
    draw_text_continents(buf, area, st.ascii);
    for (idx, ev) in ordered.iter().enumerate() {
        let Some((lat, lon)) = ev.location else {
            continue;
        };
        let x = area.x + (((lon + 180.0) / 360.0).clamp(0.0, 0.999) * f64::from(area.width)) as u16;
        let y = area.y + (((90.0 - lat) / 180.0).clamp(0.0, 0.999) * f64::from(area.height)) as u16;
        let ch = if idx == active_idx { '@' } else { '*' };
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_char(ch).set_fg(theme::ink(event_tier_ink(ev)));
        }
    }
}

fn draw_text_continents(buf: &mut Buffer, area: Rect, ascii: bool) {
    let cols = usize::from(area.width);
    let rows = usize::from(area.height);
    let mask = geo::land_mask();
    let land_ch = if ascii { '.' } else { '·' };
    for cy in 0..rows {
        let lat = 90.0 - ((cy as f64 + 0.5) / rows as f64) * 180.0;
        let li = ((89.5 - lat).round() as isize).clamp(0, 179) as usize;
        for cx in 0..cols {
            let lon = -180.0 + ((cx as f64 + 0.5) / cols as f64) * 360.0;
            let lo = ((lon + 179.5).round() as isize).rem_euclid(360) as usize;
            if geo::mask_is_land(mask, li, lo)
                && let Some(cell) = buf.cell_mut((area.x + cx as u16, area.y + cy as u16))
            {
                cell.set_char(land_ch).set_fg(theme::ink(MUTED));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_bolide_views_without_panic() {
        let mut snap = Snapshot::default();
        crate::providers::demo_fireballs(&mut snap, 3);
        let events = snap.fireballs.clone().unwrap();
        let mut map = BTreeMap::new();
        map.insert("fireballs".to_string(), snap);
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let ordered = ordered_events(&events, FireballSort::Date);
        let mut buf = Buffer::empty(Rect::new(0, 0, 110, 30));
        render(&mut buf, Rect::new(0, 0, 110, 30), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let pal = theme::pal();
        for view in [
            FireballView::Globe3D,
            FireballView::Map2D,
            FireballView::AtmoProfile,
        ] {
            let ctrl = FireballCtrl {
                view,
                ..FireballCtrl::default()
            };
            draw_gpu_canvas(&mut fb, &pal, &st, &ordered, 0, ctrl, 12);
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
