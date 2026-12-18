//! HOLOCORE v3 NASA/JPL SBDB Asteroid Flyby Observatory:
//! interactive 3D Earth-Moon-NEO approach corridor (`LD` shells, GEO ring,
//! hyperbolic flyby pulse conduit, 3-sigma uncertainty arcs), logarithmic
//! Range vs. TDB time scatter, and Velocity vs. Diameter hazard matrix.
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, OrthoCam25},
    },
    model::Snapshot,
    palette::Palette,
    providers::{FLYBY_AU_KM, FlybyApproach, FlybyCatalog, flyby_reference},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{FlybyCtrl, FlybyView},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::TAU;

const RAIL_W: u16 = 36;
const GEO_LD: f64 = 42_164.0 / 384_400.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FlybyClick {
    View(FlybyView),
    ApproachHash(u64),
    ToggleCatalog,
    ToggleTour,
}

pub(crate) fn ordered_approaches(
    cat: Option<&FlybyCatalog>,
    ctrl: FlybyCtrl,
) -> Vec<&FlybyApproach> {
    if ctrl.apophis {
        return vec![flyby_reference()];
    }
    let Some(cat) = cat else {
        return Vec::new();
    };
    let mut list: Vec<&FlybyApproach> = cat.approaches.iter().collect();
    if ctrl.by_distance {
        list.sort_by(|a, b| {
            a.nominal_au
                .total_cmp(&b.nominal_au)
                .then_with(|| a.jd_tdb.total_cmp(&b.jd_tdb))
        });
    }
    list
}

fn flyby_ctrl(st: &SceneState) -> FlybyCtrl {
    st.tracking.map(|t| t.flyby).unwrap_or_default()
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

fn risk_rgb(pal: &Palette, ld: f64) -> [u8; 3] {
    if ld <= 1.0 {
        color_rgb(pal.alert)
    } else if ld <= 5.0 {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.primary)
    }
}

fn risk_ink(ld: f64) -> Color {
    if ld <= 1.0 {
        CORAL
    } else if ld <= 5.0 {
        AMBER
    } else {
        MINT
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let snap = st.snapshots.get("flyby");
    let ctrl = flyby_ctrl(st);
    let cat = snap.and_then(|s| s.flyby.as_deref());
    draw_header(buf, r, st, snap, cat, ctrl);
    let list = ordered_approaches(cat, ctrl);
    if list.is_empty() {
        let msg = if snap.is_some_and(|s| s.error.is_some()) {
            " JPL CLOSE-APPROACH FEED UNAVAILABLE"
        } else if cat.is_some() {
            " NO EARTH APPROACHES <= 0.05 AU IN WINDOW"
        } else {
            " AWAITING NASA/JPL SBDB CAD CATALOG"
        };
        write(buf, row(r, 2), msg, bold(AMBER));
        return;
    }
    let idx = ctrl.resolved_index(&list, st.tick);
    draw_subbar(buf, r, &list, idx, ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, &list, idx, ctrl);
}

fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: Option<&Snapshot>,
    cat: Option<&FlybyCatalog>,
    ctrl: FlybyCtrl,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " NASA/JPL CAD / NEO FLYBY", bold(TEAL));
    if r.width >= 72 {
        let x0 = head.x + 27;
        write(
            buf,
            Rect::new(x0, head.y, 13, 1),
            " 3D CORRIDOR ",
            pill_style(ctrl.view == FlybyView::Corridor3D),
        );
        write(
            buf,
            Rect::new(x0 + 14, head.y, 11, 1),
            " RANGE/TDB ",
            pill_style(ctrl.view == FlybyView::RangeTime),
        );
        write(
            buf,
            Rect::new(x0 + 26, head.y, 10, 1),
            " SIZE/VEL ",
            pill_style(ctrl.view == FlybyView::EnergySize),
        );
    }
    draw_status_badge(buf, r, st.demo, snap, cat, ctrl);
}

fn draw_status_badge(
    buf: &mut Buffer,
    r: Rect,
    demo: bool,
    snap: Option<&Snapshot>,
    cat: Option<&FlybyCatalog>,
    ctrl: FlybyCtrl,
) {
    let (badge, col) = if ctrl.apophis {
        (" [REF] APOPHIS 2029 ", CORAL)
    } else if cat.is_none() {
        (" [OFFLINE] ", AMBER)
    } else if demo {
        (" [DEMO] JPL ARCHIVE ", AMBER)
    } else if snap.is_some_and(|s| s.error.is_some()) {
        (" [CACHED] JPL CAD ", AMBER)
    } else {
        (" [LIVE] JPL CAD ", MINT)
    };
    if r.width >= 88 {
        right(buf, row(r, 0), badge, bold(col));
    } else if r.height > 1 {
        write(buf, row(r, 1), badge, bold(col));
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, list: &[&FlybyApproach], idx: usize, ctrl: FlybyCtrl) {
    if r.height < 3 {
        return;
    }
    let a = list[idx];
    let ld = a.ld();
    let tag = if ctrl.apophis {
        "APOPHIS 2029 REF"
    } else {
        "21D <= 0.05 AU"
    };
    let left = format!(
        " {} ({tag}) | {} / {:.2} LD / {:.1} km/s / {} TDB",
        list.len(),
        a.designation,
        ld,
        a.relative_km_s,
        a.calendar_tdb
    );
    write(buf, row(r, 1), &left, bold(risk_ink(ld)));
    if r.width >= 88 {
        let sort = if ctrl.apophis {
            "REF"
        } else if ctrl.by_distance {
            "DIST"
        } else {
            "DATE"
        };
        let lock = if ctrl.tour_disabled || ctrl.pinned_hash.is_some() {
            "LOCK"
        } else {
            "TOUR"
        };
        let info = format!(" {}/{} / {sort} / {lock} ", idx + 1, list.len());
        right(buf, row(r, 1), &info, fg(TEAL));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    list: &[&FlybyApproach],
    idx: usize,
    ctrl: FlybyCtrl,
) {
    let wide = r.width >= 100 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, list, idx, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_dossier_rail(buf, rail, list, idx, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 90 {
        " A/D View / W/S Target / F Apophis-Sort / T Tour-Lock / Drag Orbit / +/- Zoom | TDB SCALE"
    } else {
        " A/D View / W/S Target / F Ref-Sort / T Lock"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_dossier_rail(
    buf: &mut Buffer,
    r: Rect,
    list: &[&FlybyApproach],
    idx: usize,
    ctrl: FlybyCtrl,
) {
    let a = list[idx];
    let ld = a.ld();
    write(buf, row(r, 0), " NEO APPROACH DOSSIER", bold(TEAL));
    write(
        buf,
        row(r, 1),
        &format!(
            " OBJ    {}",
            a.fullname.chars().take(26).collect::<String>()
        ),
        bold(risk_ink(ld)),
    );
    write(
        buf,
        row(r, 2),
        &format!(" TDB    {} ({})", a.calendar_tdb, a.time_sigma),
        fg(MINT),
    );
    write(
        buf,
        row(r, 3),
        &format!(" DIST   {:.3} LD ({:.5} AU)", ld, a.nominal_au),
        bold(risk_ink(ld)),
    );
    write(
        buf,
        row(r, 4),
        &format!(" KM     {:.0} km (GEO 42,164)", a.nominal_au * FLYBY_AU_KM),
        fg(TEAL),
    );
    write(
        buf,
        row(r, 5),
        &format!(" 3-SIG  {:.3} .. {:.3} LD", a.min_ld(), a.max_ld()),
        fg(MUTED),
    );
    let size_line = format_size_line(a);
    write(
        buf,
        row(r, 6),
        &format!(" V_REL  {:.2} km/s | {size_line}", a.relative_km_s),
        fg(TEAL),
    );
    draw_catalog_rows(buf, r, list, idx, ctrl);
}

fn format_size_line(a: &FlybyApproach) -> String {
    match a.estimated_diameter_m() {
        Some((m, true)) if m >= 1000.0 => format!("{:.2} km", m / 1000.0),
        Some((m, true)) => format!("{m:.0}m MEAS"),
        Some((m, false)) => format!("~{m:.0}m (H)"),
        None => "SIZE --".into(),
    }
}

fn draw_catalog_rows(
    buf: &mut Buffer,
    r: Rect,
    list: &[&FlybyApproach],
    idx: usize,
    ctrl: FlybyCtrl,
) {
    let head = if ctrl.apophis {
        " APOPHIS 2029 REF (F 21D)"
    } else if ctrl.by_distance {
        " CLOSEST APPROACHES (F REF)"
    } else {
        " UPCOMING APPROACHES (F REF)"
    };
    write(buf, row(r, 8), head, bold(TEAL));
    let max_rows = r.height.saturating_sub(11) as usize;
    let start = window_start(idx, list.len(), max_rows);
    for (slot, (i, a)) in list
        .iter()
        .enumerate()
        .skip(start)
        .take(max_rows)
        .enumerate()
    {
        let mark = if i == idx { ">" } else { " " };
        let des: String = a.designation.chars().take(11).collect();
        let line = format!(
            " {mark}{des:<11} {:5.2}LD {:4.1}k/s",
            a.ld(),
            a.relative_km_s
        );
        let sty = if i == idx {
            theme::selected()
        } else {
            fg(risk_ink(a.ld()))
        };
        write(buf, row(r, 9 + slot as u16), &line, sty);
    }
    let foot_y = r.height.saturating_sub(1);
    if foot_y > 9 {
        let mode = if ctrl.tour_disabled || ctrl.pinned_hash.is_some() {
            " MODE   LOCKED (T) | F REF"
        } else {
            " MODE   TOUR (T LOCK) | F REF"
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

fn pick_header_pill(col: u16, row_y: u16, r: Rect) -> Option<FlybyClick> {
    if row_y != r.y || r.width < 72 {
        return None;
    }
    let x0 = r.x + 27;
    if (x0..x0 + 13).contains(&col) {
        Some(FlybyClick::View(FlybyView::Corridor3D))
    } else if (x0 + 14..x0 + 25).contains(&col) {
        Some(FlybyClick::View(FlybyView::RangeTime))
    } else if (x0 + 26..x0 + 36).contains(&col) {
        Some(FlybyClick::View(FlybyView::EnergySize))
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
    cat: Option<&FlybyCatalog>,
    ctrl: FlybyCtrl,
    tick: u64,
) -> Option<FlybyClick> {
    if let Some(hit) = pick_header_pill(col, row_y, r) {
        return Some(hit);
    }
    let (rel, rail_h) = rail_rel_row(col, row_y, r)?;
    if rel == 8 {
        return Some(FlybyClick::ToggleCatalog);
    }
    if rel + 1 == rail_h {
        return Some(FlybyClick::ToggleTour);
    }
    let list = ordered_approaches(cat, ctrl);
    let max_rows = rail_h.saturating_sub(11) as usize;
    let start = window_start(ctrl.resolved_index(&list, tick), list.len(), max_rows);
    let slot = rel.checked_sub(9)? as usize;
    (slot < max_rows)
        .then(|| list.get(start + slot))
        .flatten()
        .map(|a| FlybyClick::ApproachHash(FlybyCtrl::des_hash(&a.designation)))
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    list: &[&FlybyApproach],
    idx: usize,
    ctrl: FlybyCtrl,
) {
    let pal = theme::pal();
    let anim = stage25d::anim_step(st.tick, 180);
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let sel_hash = FlybyCtrl::des_hash(&list[idx].designation);
    let sig = holo::sig_hash(&[
        0x464C_5942_5933,
        list.len() as u64,
        sel_hash,
        ctrl.view as u64,
        u64::from(ctrl.apophis),
        ctrl.zoom_step as u64,
        anim,
        pulse_tick,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        u64::from(st.camera.zoom.to_bits()),
        u64::from(holo::palette_hash(pal)),
    ]);
    if !st.ascii
        && !st.reduced_color
        && kitty::render_panel(area, sig, |fb| {
            draw_gpu_canvas(fb, &pal, st, list, idx, ctrl, anim, pulse_tick);
        })
    {
        holo::register_rect(area);
        overlay_labels(buf, area, st, list, idx, ctrl);
        return;
    }
    render_text_fallback(buf, area, st, list, idx);
}

#[allow(clippy::too_many_arguments)]
fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    list: &[&FlybyApproach],
    idx: usize,
    ctrl: FlybyCtrl,
    anim: u64,
    pulse_tick: u64,
) {
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * TAU).sin();
    let phase = anim as f32 / 180.0;
    match ctrl.view {
        FlybyView::Corridor3D => draw_corridor_3d(fb, pal, st, list, idx, ctrl, phase, pulse),
        FlybyView::RangeTime => draw_range_time(fb, pal, list, idx, pulse),
        FlybyView::EnergySize => draw_energy_size(fb, pal, list, idx, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn map_ld_radius(ld: f64) -> f32 {
    let lo = 0.06_f64.ln();
    let hi = 24.0_f64.ln();
    let t = ((ld.clamp(0.06, 24.0).ln() - lo) / (hi - lo)) as f32;
    0.16 + 0.82 * t
}

fn corridor_cam(st: &SceneState, ctrl: FlybyCtrl, w: f32, h: f32) -> OrthoCam25 {
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 2.2);
    let scale = (w.min(h) * 0.62 * zoom).max(24.0);
    let yaw = -0.38 + st.camera.yaw_off;
    let pitch = (0.50 + st.camera.pitch_off * 0.6).clamp(0.10, 1.35);
    OrthoCam25::new(yaw, pitch, w * 0.5, h * 0.52, scale, 4.6)
}

fn neo_azimuth_elev(a: &FlybyApproach) -> (f32, f32) {
    let h = FlybyCtrl::des_hash(&a.designation);
    let az = ((h & 0xFFFF) as f32 / 65535.0) * TAU;
    let elev = ((((h >> 16) & 0xFF) as f32 / 255.0) - 0.5) * 0.24;
    (az, elev)
}

#[allow(clippy::too_many_arguments)]
fn draw_corridor_3d(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    list: &[&FlybyApproach],
    idx: usize,
    ctrl: FlybyCtrl,
    phase: f32,
    pulse: f32,
) {
    let cam = corridor_cam(st, ctrl, fb.w as f32, fb.h as f32);
    let key = BackdropKey {
        tag: 425,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            1,
            ctrl.zoom_step as u64,
            u64::from(st.camera.yaw_off.to_bits()),
            u64::from(st.camera.pitch_off.to_bits()),
            u64::from(st.camera.zoom.to_bits()),
        ]),
    };
    cache::get_or_render(fb, key, true, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_starfield(fb, pal, 0x4E45_4F33);
        draw_corridor_shells(fb, pal, &cam);
    });
    // Animated radar sweep arm across the Earth corridor
    let sw = phase * TAU;
    let o = cam.project((0.0, 0.0, 0.0)).0;
    let tip = cam.project((1.0 * sw.cos(), 0.0, 1.0 * sw.sin())).0;
    fb.line_aa(o, tip, color_rgb(pal.primary), 0.70, 2.2, 0.28, true);
    draw_earth_and_moon(fb, pal, &cam, phase, pulse);
    for (i, a) in list.iter().enumerate() {
        draw_neo_node(fb, pal, &cam, a, i == idx, phase, pulse);
    }
}

fn draw_starfield(fb: &mut PixelFb, pal: &Palette, seed: u64) {
    let dim = color_rgb(pal.muted);
    let grid = color_rgb(pal.grid);
    let mut s = seed;
    for _ in 0..110 {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = ((s >> 33) as usize) % fb.w.max(1);
        let y = ((s >> 17) as usize) % fb.h.max(1);
        fb.blend_over(x, y, if (s & 3) == 0 { grid } else { dim }, 0.48);
    }
}

fn draw_corridor_shells(fb: &mut PixelFb, pal: &Palette, cam: &OrthoCam25) {
    let grid = color_rgb(pal.grid);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    // Shaded Sub-Lunar (< 1 LD) hazard annulus
    let r_geo = map_ld_radius(GEO_LD);
    let r_moon = map_ld_radius(1.0);
    for i in 0..48 {
        let a0 = TAU * i as f32 / 48.0;
        let a1 = TAU * (i + 1) as f32 / 48.0;
        let q = [
            cam.project((r_geo * a0.cos(), 0.0, r_geo * a0.sin())).0,
            cam.project((r_moon * a0.cos(), 0.0, r_moon * a0.sin())).0,
            cam.project((r_moon * a1.cos(), 0.0, r_moon * a1.sin())).0,
            cam.project((r_geo * a1.cos(), 0.0, r_geo * a1.sin())).0,
        ];
        stage25d::fill_scan_quad(fb, q, alert, 26);
    }
    for k in 0..8 {
        let ang = TAU * k as f32 / 8.0;
        let a = cam.project((0.14 * ang.cos(), 0.0, 0.14 * ang.sin())).0;
        let b = cam.project((1.02 * ang.cos(), 0.0, 1.02 * ang.sin())).0;
        fb.line_aa(a, b, grid, 0.50, 0.0, 0.34, false);
    }
    for (ld, col, dash) in [
        (GEO_LD, alert, 2),
        (1.0, warn, 0),
        (5.0, sec, 2),
        (10.0, grid, 3),
        (20.0, grid, 3),
    ] {
        draw_3d_circle(fb, cam, map_ld_radius(ld), 0.0, col, 0.72, 0.72, dash);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_3d_circle(
    fb: &mut PixelFb,
    cam: &OrthoCam25,
    r: f32,
    y: f32,
    rgb: [u8; 3],
    hw: f32,
    alpha: f32,
    dash: usize,
) {
    const SEGS: usize = 64;
    let mut prev = cam.project((r, y, 0.0));
    for i in 1..=SEGS {
        let ang = TAU * i as f32 / SEGS as f32;
        let cur = cam.project((r * ang.cos(), y, r * ang.sin()));
        if dash == 0 || (i / dash).is_multiple_of(2) {
            let fade = cam.depth_fade((prev.1 + cur.1) * 0.5, -1.2, 1.2);
            fb.line_aa(prev.0, cur.0, rgb, hw, 0.0, alpha * fade, true);
        }
        prev = cur;
    }
}

fn draw_earth_and_moon(fb: &mut PixelFb, pal: &Palette, cam: &OrthoCam25, phase: f32, pulse: f32) {
    let ((ex, ey), _, _) = cam.project((0.0, 0.0, 0.0));
    let pri = color_rgb(pal.primary);
    let sec = color_rgb(pal.secondary);
    let hi = color_rgb(pal.kernel);
    fb.ring_aa(ex, ey, 11.0 + 2.0 * pulse, pri, 0.85, 3.0, 0.65, true);
    fb.dot_glow(ex, ey, sec, 6.0, 14.0, 0.90, true);
    fb.dot_glow(ex, ey, hi, 3.0, 6.0, 0.96, true);
    // Moon gliding on the 1 LD shell
    let rm = map_ld_radius(1.0);
    let ma = 0.65 + phase * TAU * 0.25;
    let ((mx, my), _, _) = cam.project((rm * ma.cos(), 0.0, rm * ma.sin()));
    fb.ring_aa(mx, my, 5.0, color_rgb(pal.warn), 0.7, 1.8, 0.72, true);
    fb.dot_glow(mx, my, hi, 2.0, 4.5, 0.92, true);
}

#[allow(clippy::too_many_arguments)]
fn draw_neo_node(
    fb: &mut PixelFb,
    pal: &Palette,
    cam: &OrthoCam25,
    a: &FlybyApproach,
    selected: bool,
    phase: f32,
    pulse: f32,
) {
    let (az, elev) = neo_azimuth_elev(a);
    let r = map_ld_radius(a.ld());
    let r_min = map_ld_radius(a.min_ld());
    let r_max = map_ld_radius(a.max_ld());
    let (sa, ca) = az.sin_cos();
    let pos = (r * ca, elev, r * sa);
    let foot = (r * ca, 0.0, r * sa);
    let col = risk_rgb(pal, a.ld());
    let hi = color_rgb(pal.kernel);
    let ((px, py), _, q) = cam.project(pos);
    let ((fx, fy), _, _) = cam.project(foot);
    fb.line_aa(
        (px, py),
        (fx, fy),
        col,
        0.5,
        0.0,
        if selected { 0.78 } else { 0.36 },
        true,
    );
    // 3-sigma radial uncertainty segment
    let p_in = cam.project((r_min * ca, elev, r_min * sa)).0;
    let p_out = cam.project((r_max * ca, elev, r_max * sa)).0;
    fb.line_aa(
        p_in,
        p_out,
        col,
        if selected { 1.1 } else { 0.7 },
        1.6,
        0.78,
        true,
    );
    if selected {
        draw_selected_hyperbola(fb, pal, cam, a, r, az, elev, (px, py), phase, pulse);
    } else {
        let nr = (2.2 + (a.relative_km_s as f32 / 14.0)).clamp(2.2, 4.8) * q.clamp(0.75, 1.3);
        fb.dot_glow(px, py, col, nr * 0.65, nr * 1.6, 0.80, true);
        fb.pixel_blip(px, py, col, hi, 1);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_selected_hyperbola(
    fb: &mut PixelFb,
    pal: &Palette,
    cam: &OrthoCam25,
    a: &FlybyApproach,
    r: f32,
    az: f32,
    elev: f32,
    screen: (f32, f32),
    phase: f32,
    pulse: f32,
) {
    let col = risk_rgb(pal, a.ld());
    let hi = color_rgb(pal.kernel);
    let (sa, ca) = az.sin_cos();
    // Tangent hyperbolic approach curve sweeping past Earth at exact perigee radius `r`.
    let mut pts = Vec::with_capacity(25);
    for k in -12..=12 {
        let s = k as f32 / 12.0;
        let rad_bend = r + s * s * 0.26;
        let tang = s * 0.68;
        let wx = rad_bend * ca - tang * sa;
        let wz = rad_bend * sa + tang * ca;
        let wy = elev * (1.0 - s * 0.45);
        pts.push(cam.project((wx, wy, wz)).0);
    }
    stage25d::draw_conduit_pulse(fb, &pts, col, hi, phase, 4, 1.05);
    // Floor inclination ring beneath periapsis
    let foot = cam.project((r * ca, 0.0, r * sa)).0;
    fb.ring_aa(foot.0, foot.1, 5.5, col, 0.65, 1.5, 0.55, true);
    // Caliper beam from Earth to perigee
    let origin = cam.project((0.0, 0.0, 0.0)).0;
    fb.line_aa(origin, screen, color_rgb(pal.warn), 0.70, 1.8, 0.68, true);
    fb.ring_aa(
        screen.0,
        screen.1,
        8.0 + 3.5 * pulse,
        hi,
        0.95,
        2.8,
        0.92,
        true,
    );
    fb.dot_glow(screen.0, screen.1, hi, 3.2, 8.5, 0.96, true);
}

fn range_x(jd: f64, min_jd: f64, span: f64, len: usize, cbox: (f32, f32, f32, f32)) -> f32 {
    let (x0, _, w, _) = cbox;
    let pad_l = (w * 0.09).clamp(48.0, 96.0);
    let pad_r = (w * 0.04).clamp(18.0, 44.0);
    let u = if len <= 1 {
        0.5
    } else {
        ((jd - min_jd) / span).clamp(0.0, 1.0) as f32
    };
    x0 + pad_l + u * (w - pad_l - pad_r).max(1.0)
}

fn draw_range_backdrop(fb: &mut PixelFb, pal: &Palette, cbox: (f32, f32, f32, f32)) {
    let (x0, y0, w, h) = cbox;
    fb.fill_bg(color_rgb(pal.panel));
    let y_moon = range_y(1.0, cbox);
    stage25d::fill_bayer_band(
        fb,
        y_moon as usize,
        (y0 + h) as usize,
        color_rgb(pal.alert),
        0.26,
        42,
    );
    let grid = color_rgb(pal.grid);
    for (ld, col) in [
        (GEO_LD, color_rgb(pal.alert)),
        (1.0, color_rgb(pal.warn)),
        (2.0, grid),
        (5.0, color_rgb(pal.secondary)),
        (10.0, grid),
        (20.0, grid),
    ] {
        let y = range_y(ld, cbox);
        fb.line_aa((x0, y), (x0 + w, y), col, 0.6, 0.0, 0.52, false);
    }
    for k in 0..=4 {
        let pad_l = (w * 0.09).clamp(48.0, 96.0);
        let pad_r = (w * 0.04).clamp(18.0, 44.0);
        let x = x0 + pad_l + (k as f32 / 4.0) * (w - pad_l - pad_r).max(1.0);
        fb.line_aa((x, y0), (x, y0 + h), grid, 0.45, 0.0, 0.30, false);
    }
    // Apophis 2029 reference benchmark line just beneath GEO
    let y_ap = range_y(flyby_reference().ld(), cbox);
    let alert = color_rgb(pal.alert);
    for s in 0..32 {
        if s % 2 == 0 {
            let ax = x0 + (s as f32 / 32.0) * w;
            let bx = x0 + ((s + 1) as f32 / 32.0) * w;
            fb.line_aa((ax, y_ap), (bx, y_ap), alert, 0.55, 0.8, 0.48, true);
        }
    }
}

fn draw_range_time(
    fb: &mut PixelFb,
    pal: &Palette,
    list: &[&FlybyApproach],
    idx: usize,
    pulse: f32,
) {
    let cbox = chart_box_px(fb.w as f32, fb.h as f32);
    let (x0, y0, w, h) = cbox;
    let key = BackdropKey {
        tag: 425,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: 2,
    };
    cache::get_or_render(fb, key, false, |fb| draw_range_backdrop(fb, pal, cbox));
    let (min_jd, span) = jd_span(list);
    let hi = color_rgb(pal.kernel);
    for (i, a) in list.iter().enumerate() {
        let x = range_x(a.jd_tdb, min_jd, span, list.len(), cbox);
        let y = range_y(a.ld(), cbox);
        let y_lo = range_y(a.max_ld(), cbox);
        let y_hi = range_y(a.min_ld(), cbox);
        let col = risk_rgb(pal, a.ld());
        fb.line_aa((x, y_lo), (x, y_hi), col, 1.1, 1.8, 0.82, true);
        if i == idx {
            fb.line_aa((x0, y), (x0 + w, y), col, 0.55, 1.2, 0.48, true);
            fb.line_aa((x, y0), (x, y0 + h), col, 0.55, 1.2, 0.48, true);
            fb.ring_aa(x, y, 8.0 + 3.5 * pulse, hi, 0.9, 2.6, 0.92, true);
            fb.dot_glow(x, y, hi, 3.2, 8.5, 0.96, true);
        } else {
            let sz = a
                .estimated_diameter_m()
                .map_or(2.4, |(m, _)| (1.8 + m.ln().max(0.0) * 0.45) as f32)
                .clamp(2.2, 5.2);
            fb.dot_glow(x, y, col, sz, sz * 2.2, 0.86, true);
            fb.pixel_blip(x, y, col, hi, 1);
        }
    }
}

fn jd_span(list: &[&FlybyApproach]) -> (f64, f64) {
    let min_jd = list.iter().map(|a| a.jd_tdb).fold(f64::INFINITY, f64::min);
    let max_jd = list
        .iter()
        .map(|a| a.jd_tdb)
        .fold(f64::NEG_INFINITY, f64::max);
    (min_jd, (max_jd - min_jd).max(0.25))
}

fn chart_box_px(fw: f32, fh: f32) -> (f32, f32, f32, f32) {
    let x0 = (fw * 0.08).clamp(16.0, 44.0);
    let x1 = fw - (fw * 0.04).clamp(10.0, 24.0);
    let y0 = (fh * 0.06).clamp(10.0, 22.0);
    let y1 = fh - (fh * 0.09).clamp(18.0, 38.0);
    (x0, y0, (x1 - x0).max(20.0), (y1 - y0).max(20.0))
}

fn range_y(ld: f64, cbox: (f32, f32, f32, f32)) -> f32 {
    let (_, y0, _, h) = cbox;
    let lo = 0.06_f64.ln();
    let hi = 24.0_f64.ln();
    let t = ((ld.clamp(0.06, 24.0).ln() - lo) / (hi - lo)) as f32;
    y0 + h - t * h
}

fn size_xy(vel_kms: f64, diam_m: f64, cbox: (f32, f32, f32, f32)) -> (f32, f32) {
    let (x0, y0, w, h) = cbox;
    let u = ((vel_kms.clamp(1.0, 35.0) - 1.0) / 34.0) as f32;
    let v =
        ((diam_m.clamp(2.0, 1200.0).ln() - 2.0_f64.ln()) / (1200.0_f64.ln() - 2.0_f64.ln())) as f32;
    (x0 + u * w, y0 + h - v * h)
}

/// Diameter (meters) of an S-type asteroid (2600 kg/m^3) delivering `kt` kilotons TNT at `vel_kms`.
fn iso_energy_diam_m(kt: f64, vel_kms: f64) -> f64 {
    let joules = kt * 4.184e12;
    let v_ms = vel_kms * 1000.0;
    let vol = (2.0 * joules) / (2600.0 * v_ms * v_ms);
    ((6.0 * vol) / std::f64::consts::PI).cbrt()
}

fn draw_energy_iso_contours(fb: &mut PixelFb, pal: &Palette, cbox: (f32, f32, f32, f32)) {
    let (x0, y0, w, h) = cbox;
    for (kt, col) in [
        (10.0, color_rgb(pal.secondary)),
        (1000.0, color_rgb(pal.warn)),
        (100_000.0, color_rgb(pal.alert)),
    ] {
        let mut prev: Option<(f32, f32)> = None;
        for step in 0..=48 {
            let v = 2.0 + (step as f64 / 48.0) * 32.0;
            let d = iso_energy_diam_m(kt, v);
            if !(2.0..=1200.0).contains(&d) {
                prev = None;
                continue;
            }
            let pt = size_xy(v, d, cbox);
            if let Some(a) = prev
                && pt.0 >= x0
                && pt.0 <= x0 + w
                && pt.1 >= y0
                && pt.1 <= y0 + h
                && step % 2 == 0
            {
                fb.line_aa(a, pt, col, 0.55, 0.8, 0.42, true);
            }
            prev = Some(pt);
        }
    }
}

fn draw_energy_backdrop(fb: &mut PixelFb, pal: &Palette, cbox: (f32, f32, f32, f32)) {
    let (x0, y0, w, h) = cbox;
    fb.fill_bg(color_rgb(pal.panel));
    let y_140 = size_xy(10.0, 140.0, cbox).1;
    let y_50 = size_xy(10.0, 50.0, cbox).1;
    stage25d::fill_bayer_band(
        fb,
        y0 as usize,
        y_140 as usize,
        color_rgb(pal.alert),
        0.24,
        38,
    );
    stage25d::fill_bayer_band(
        fb,
        y_140 as usize,
        y_50 as usize,
        color_rgb(pal.warn),
        0.18,
        28,
    );
    let grid = color_rgb(pal.grid);
    for d in [15.0, 50.0, 140.0, 500.0] {
        let y = size_xy(10.0, d, cbox).1;
        fb.line_aa((x0, y), (x0 + w, y), grid, 0.5, 0.0, 0.42, false);
    }
    for v in [5.0, 10.0, 15.0, 20.0, 25.0, 30.0] {
        let x = size_xy(v, 20.0, cbox).0;
        fb.line_aa((x, y0), (x, y0 + h), grid, 0.45, 0.0, 0.34, false);
    }
    draw_energy_iso_contours(fb, pal, cbox);
    // Apophis reference benchmark crosshair + ring
    let ap = flyby_reference();
    let (ax, ay) = size_xy(ap.relative_km_s, 340.0, cbox);
    let alert = color_rgb(pal.alert);
    fb.ring_aa(ax, ay, 7.5, alert, 0.75, 2.0, 0.78, true);
    fb.line_aa((ax - 9.0, ay), (ax + 9.0, ay), alert, 0.8, 1.6, 0.85, true);
    fb.line_aa((ax, ay - 9.0), (ax, ay + 9.0), alert, 0.8, 1.6, 0.85, true);
}

fn draw_energy_size(
    fb: &mut PixelFb,
    pal: &Palette,
    list: &[&FlybyApproach],
    idx: usize,
    pulse: f32,
) {
    let cbox = chart_box_px(fb.w as f32, fb.h as f32);
    let (x0, y0, w, h) = cbox;
    let key = BackdropKey {
        tag: 425,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: 3,
    };
    cache::get_or_render(fb, key, false, |fb| draw_energy_backdrop(fb, pal, cbox));
    let hi = color_rgb(pal.kernel);
    for (i, a) in list.iter().enumerate() {
        let Some((dm, measured)) = a.estimated_diameter_m() else {
            continue;
        };
        let (x, y) = size_xy(a.relative_km_s, dm, cbox);
        let col = risk_rgb(pal, a.ld());
        if i == idx {
            fb.line_aa((x0, y), (x0 + w, y), col, 0.55, 1.0, 0.45, true);
            fb.line_aa((x, y0), (x, y0 + h), col, 0.55, 1.0, 0.45, true);
            fb.ring_aa(x, y, 8.0 + 3.5 * pulse, hi, 0.9, 2.6, 0.92, true);
            fb.dot_glow(x, y, hi, 3.2, 8.5, 0.96, true);
        } else if measured {
            fb.dot_glow(x, y, col, 2.8, 6.5, 0.90, true);
        } else {
            fb.ring_aa(x, y, 4.2, col, 0.75, 1.5, 0.80, true);
        }
    }
}

fn overlay_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    list: &[&FlybyApproach],
    idx: usize,
    ctrl: FlybyCtrl,
) {
    if area.width < 36 || area.height < 12 {
        return;
    }
    match ctrl.view {
        FlybyView::Corridor3D => overlay_corridor_labels(buf, area, st, list[idx], ctrl),
        FlybyView::RangeTime => overlay_range_labels(buf, area, list, idx),
        FlybyView::EnergySize => overlay_size_labels(buf, area, list[idx]),
    }
}

fn overlay_corridor_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    sel: &FlybyApproach,
    ctrl: FlybyCtrl,
) {
    let caps = kitty::runtime_caps();
    let cw = f32::from(caps.cell_w.max(1));
    let ch = f32::from(caps.cell_h.max(1));
    let cam = corridor_cam(
        st,
        ctrl,
        f32::from(area.width) * cw,
        f32::from(area.height) * ch,
    );
    let e = cam.project((0.0, 0.0, 0.0)).0;
    put_lbl(buf, area, e.0 / cw + 1.5, e.1 / ch, "EARTH", bold(MINT));
    for (ld, ang, txt, col) in [
        (GEO_LD, -1.25f32, "GEO 0.11", CORAL),
        (1.0, -0.05, "1 LD MOON", AMBER),
        (5.0, -0.45, "5 LD", TEAL),
        (20.0, -0.35, "20 LD", MUTED),
    ] {
        let r_s = map_ld_radius(ld);
        let p = cam.project((r_s * ang.cos(), 0.0, r_s * ang.sin())).0;
        put_lbl(buf, area, p.0 / cw + 0.8, p.1 / ch, txt, fg(col));
    }
    let (az, elev) = neo_azimuth_elev(sel);
    let r = map_ld_radius(sel.ld());
    let p = cam.project((r * az.cos(), elev, r * az.sin())).0;
    let tag = format!("{} ({:.2} LD)", sel.designation, sel.ld());
    put_lbl(
        buf,
        area,
        p.0 / cw + 1.5,
        p.1 / ch,
        &tag,
        bold(risk_ink(sel.ld())),
    );
    put_lbl(
        buf,
        area,
        2.0,
        1.0,
        "LOG-RADIAL LD SHELLS (GEO 0.11 / 1 / 5 / 10 / 20 LD) | SCHEMATIC AZIMUTH",
        fg(TEAL),
    );
}

fn overlay_range_labels(buf: &mut Buffer, area: Rect, list: &[&FlybyApproach], idx: usize) {
    let caps = kitty::runtime_caps();
    let (cw, ch) = (f32::from(caps.cell_w.max(1)), f32::from(caps.cell_h.max(1)));
    let cbox = chart_box_px(f32::from(area.width) * cw, f32::from(area.height) * ch);
    for (ld, txt, col) in [
        (20.0, "20 LD", MUTED),
        (10.0, "10 LD", MUTED),
        (5.0, "5 LD", TEAL),
        (2.0, "2 LD", MUTED),
        (1.0, "1.0 LD (MOON) -- SUB-LUNAR ZONE BELOW", AMBER),
        (GEO_LD, "0.11 LD (GEO) / APOPHIS 0.10 LD", CORAL),
    ] {
        let y = range_y(ld, cbox) / ch;
        put_lbl(buf, area, 2.0, y, txt, fg(col));
    }
    let (min_jd, span) = jd_span(list);
    let sel = list[idx];
    let sx = range_x(sel.jd_tdb, min_jd, span, list.len(), cbox) / cw;
    let sy = range_y(sel.ld(), cbox) / ch;
    let tag = format!("{} {:.2}LD", sel.designation, sel.ld());
    let tx = if sx + tag.len() as f32 + 3.0 > f32::from(area.width) {
        (sx - tag.len() as f32 - 2.0).max(2.0)
    } else {
        sx + 1.8
    };
    put_lbl(buf, area, tx, sy - 0.8, &tag, bold(risk_ink(sel.ld())));
    // Bottom TDB timeline labels
    let y_bot = (cbox.1 + cbox.3) / ch + 0.5;
    if let (Some(first), Some(last)) = (list.first(), list.last()) {
        let t0: String = first.calendar_tdb.chars().take(11).collect();
        let t1: String = last.calendar_tdb.chars().take(11).collect();
        put_lbl(buf, area, cbox.0 / cw + 1.0, y_bot, &t0, fg(MUTED));
        let rx = ((cbox.0 + cbox.2) / cw - t1.len() as f32 - 1.0).max(2.0);
        put_lbl(buf, area, rx, y_bot, &t1, fg(MUTED));
    }
}

fn overlay_size_labels(buf: &mut Buffer, area: Rect, sel: &FlybyApproach) {
    let caps = kitty::runtime_caps();
    let (cw, ch) = (f32::from(caps.cell_w.max(1)), f32::from(caps.cell_h.max(1)));
    let cbox = chart_box_px(f32::from(area.width) * cw, f32::from(area.height) * ch);
    for (d, txt, col) in [
        (500.0, "500m PHA CLASS", CORAL),
        (140.0, "140m PHA THRESHOLD", AMBER),
        (50.0, "50m TUNGUSKA CLASS", MINT),
        (15.0, "15m CHELYABINSK CLASS", TEAL),
    ] {
        let (_, y) = size_xy(10.0, d, cbox);
        put_lbl(buf, area, cbox.0 / cw + 0.8, y / ch, txt, fg(col));
    }
    for (kt, v_lbl, txt, col) in [
        (10.0, 27.5, "10 kt", TEAL),
        (1000.0, 27.5, "1 Mt", AMBER),
        (100_000.0, 26.0, "100 Mt", CORAL),
    ] {
        let (x, y) = size_xy(v_lbl, iso_energy_diam_m(kt, v_lbl), cbox);
        put_lbl(buf, area, x / cw, y / ch - 0.6, txt, fg(col));
    }
    let ap = flyby_reference();
    let (ax, ay) = size_xy(ap.relative_km_s, 340.0, cbox);
    put_lbl(
        buf,
        area,
        ax / cw + 1.4,
        ay / ch,
        "APOPHIS 340m",
        bold(CORAL),
    );
    if let Some((dm, _)) = sel.estimated_diameter_m() {
        let (sx, sy) = size_xy(sel.relative_km_s, dm, cbox);
        let tag = format!("{} ~{dm:.0}m", sel.designation);
        put_lbl(
            buf,
            area,
            sx / cw + 1.6,
            sy / ch - 0.8,
            &tag,
            bold(risk_ink(sel.ld())),
        );
    }
    let y_bot = (cbox.1 + cbox.3) / ch + 0.5;
    for v in [5.0, 10.0, 15.0, 20.0, 25.0, 30.0] {
        let (x, _) = size_xy(v, 20.0, cbox);
        put_lbl(
            buf,
            area,
            x / cw - 1.0,
            y_bot,
            &format!("{v:.0}k/s"),
            fg(MUTED),
        );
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

fn render_text_fallback(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    list: &[&FlybyApproach],
    idx: usize,
) {
    let rows = usize::from(area.height);
    let cols = usize::from(area.width);
    if rows < 3 || cols < 20 {
        return;
    }
    let bar_ch = if st.ascii { '=' } else { '━' };
    for (slot, (i, a)) in list.iter().enumerate().take(rows).enumerate() {
        let frac = map_ld_radius(a.ld());
        let len = ((frac * (cols.saturating_sub(22) as f32)).round() as usize).max(1);
        let bar: String = std::iter::repeat_n(bar_ch, len).collect();
        let mark = if i == idx { ">" } else { " " };
        let line = format!(" {mark}{:<10} {:5.2}LD {bar}", a.designation, a.ld());
        let sty = if i == idx {
            theme::selected()
        } else {
            fg(risk_ink(a.ld()))
        };
        write(buf, row(area, slot as u16), &line, sty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_flyby_views_without_panic() {
        let mut snap = Snapshot::default();
        crate::providers::demo_flyby(&mut snap);
        let mut map = BTreeMap::new();
        map.insert("flyby".to_string(), snap);
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let cat = map["flyby"].flyby.as_deref();
        let list = ordered_approaches(cat, track.flyby);
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 32));
        render(&mut buf, Rect::new(0, 0, 120, 32), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let pal = theme::pal();
        for view in [
            FlybyView::Corridor3D,
            FlybyView::RangeTime,
            FlybyView::EnergySize,
        ] {
            let ctrl = FlybyCtrl {
                view,
                ..FlybyCtrl::default()
            };
            draw_gpu_canvas(&mut fb, &pal, &st, &list, 0, ctrl, 45, 15);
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
