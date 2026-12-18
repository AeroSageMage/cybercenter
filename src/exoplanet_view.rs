//! HOLOCORE v3 NASA Nearby Exoplanet Atlas (`<= 15 pc`):
//! 2.5D tilted holographic orbital deck with Kopparapu habitable-zone annulus,
//! interactive 3D 50-light-year Solar neighborhood map (real J2000 RA/Dec/dist),
//! and equilibrium-temperature vs. radius planetary comparator.
use crate::{
    holo::{
        self, color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, Box3D, OrthoCam25, StageBox25},
    },
    model::{Exoplanet, ExoplanetCatalog, ExoplanetSystem, Snapshot},
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{ExoplanetCtrl, ExoplanetView},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::TAU;

const RAIL_W: u16 = 36;
const PC_TO_LY: f64 = 3.26156;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExoplanetClick {
    View(ExoplanetView),
    System(usize),
    Planet(usize),
    ToggleAnim,
}

fn exo_ctrl(st: &SceneState) -> ExoplanetCtrl {
    st.tracking.map(|t| t.exoplanet).unwrap_or_default()
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

fn thermal_rgb(pal: &Palette, eqt: Option<f64>) -> [u8; 3] {
    match eqt {
        Some(t) if t >= 420.0 => color_rgb(pal.alert),
        Some(t) if t >= 315.0 => color_rgb(pal.warn),
        Some(t) if t >= 190.0 => color_rgb(pal.primary),
        Some(_) => color_rgb(pal.secondary),
        None => color_rgb(pal.text),
    }
}

fn thermal_ink(eqt: Option<f64>) -> Color {
    match eqt {
        Some(t) if t >= 420.0 => CORAL,
        Some(t) if t >= 315.0 => AMBER,
        Some(t) if t >= 190.0 => MINT,
        _ => TEAL,
    }
}

fn star_rgb(pal: &Palette, teff: Option<f64>) -> [u8; 3] {
    match teff {
        Some(t) if t < 3500.0 => {
            stage25d::lerp_rgb(color_rgb(pal.alert), color_rgb(pal.warn), 0.45)
        }
        Some(t) if t < 5100.0 => color_rgb(pal.warn),
        _ => stage25d::lerp_rgb(color_rgb(pal.kernel), color_rgb(pal.primary), 0.35),
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let snap = st.snapshots.get("exoplanets");
    let ctrl = exo_ctrl(st);
    let cat = snap.and_then(|s| s.exoplanets.as_deref());
    draw_header(buf, r, st, snap, cat, ctrl);
    let Some(cat) = cat.filter(|c| !c.systems.is_empty()) else {
        let msg = if snap.is_some_and(|s| s.error.is_some()) {
            " NASA EXOPLANET ARCHIVE UNAVAILABLE"
        } else {
            " AWAITING NASA EXOPLANET ARCHIVE"
        };
        write(buf, row(r, 2), msg, bold(AMBER));
        return;
    };
    let sys_i = ctrl.system_idx % cat.systems.len();
    let sys = &cat.systems[sys_i];
    let p_i = if sys.planets.is_empty() {
        0
    } else {
        ctrl.planet_idx % sys.planets.len()
    };
    draw_subbar(buf, r, sys, p_i, sys_i, cat.systems.len());
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, cat, sys_i, p_i, ctrl);
}

fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: Option<&Snapshot>,
    cat: Option<&ExoplanetCatalog>,
    ctrl: ExoplanetCtrl,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " NASA EXOPLANETS / <= 15 pc", bold(TEAL));
    if r.width >= 68 {
        let x0 = head.x + 29;
        write(
            buf,
            Rect::new(x0, head.y, 9, 1),
            " ORBITAL ",
            pill_style(ctrl.view == ExoplanetView::OrbitalDeck),
        );
        write(
            buf,
            Rect::new(x0 + 10, head.y, 8, 1),
            " 3D MAP ",
            pill_style(ctrl.view == ExoplanetView::LocalMap3D),
        );
        write(
            buf,
            Rect::new(x0 + 19, head.y, 9, 1),
            " COMPARE ",
            pill_style(ctrl.view == ExoplanetView::Compare),
        );
    }
    let badge = header_badge(st.demo, snap, cat);
    if r.width >= 84 {
        right(buf, head, badge.0, bold(badge.1));
    } else if r.height > 1 {
        write(buf, row(r, 1), badge.0, bold(badge.1));
    }
}

struct Badge(&'static str, Color);

fn header_badge(demo: bool, snap: Option<&Snapshot>, cat: Option<&ExoplanetCatalog>) -> Badge {
    if cat.is_none() {
        return Badge(" [OFFLINE] ", AMBER);
    }
    if demo {
        return Badge(" [DEMO] NASA ARCHIVE ", AMBER);
    }
    if snap.is_some_and(|s| s.error.is_some()) {
        return Badge(" [CACHED] PSCOMPPARS ", AMBER);
    }
    Badge(" [LIVE] NASA TAP ", MINT)
}

fn draw_subbar(
    buf: &mut Buffer,
    r: Rect,
    sys: &ExoplanetSystem,
    p_i: usize,
    sys_i: usize,
    sys_len: usize,
) {
    if r.height < 3 {
        return;
    }
    let spec = if sys.spectype.is_empty() {
        "--"
    } else {
        sys.spectype.as_str()
    };
    let ly = sys.distance_pc * PC_TO_LY;
    let left = format!(
        " {} ({spec}) / {ly:.1} ly ({:.2} pc) / {} WORLDS",
        sys.name,
        sys.distance_pc,
        sys.planets.len()
    );
    write(buf, row(r, 1), &left, bold(MINT));
    if r.width >= 84
        && let Some(p) = sys.planets.get(p_i)
    {
        let au = p.au.map_or_else(|| "--".into(), |v| format!("{v:.3} AU"));
        let eqt = p
            .equilibrium_kelvin
            .map_or_else(|| "--".into(), |v| format!("{v:.0}K"));
        let info = format!(" SYS {}/{sys_len} / {} / {au} / {eqt} ", sys_i + 1, p.name);
        right(buf, row(r, 1), &info, fg(thermal_ink(p.equilibrium_kelvin)));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    cat: &ExoplanetCatalog,
    sys_i: usize,
    p_i: usize,
    ctrl: ExoplanetCtrl,
) {
    let wide = r.width >= 100 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, cat, sys_i, p_i, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_dossier_rail(buf, rail, cat, sys_i, p_i, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 88 {
        " A/D View / W/S System / F Planet / T Anim / Drag Tilt / +/- Zoom | SCHEMATIC ORBITS (NO EPHEMERIS)"
    } else {
        " A/D View / W/S Sys / F World / T Anim"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_dossier_rail(
    buf: &mut Buffer,
    r: Rect,
    cat: &ExoplanetCatalog,
    sys_i: usize,
    p_i: usize,
    ctrl: ExoplanetCtrl,
) {
    let sys = &cat.systems[sys_i];
    draw_star_card(buf, r, sys);
    if let Some(p) = sys.planets.get(p_i) {
        draw_planet_card(buf, r, p);
    }
    let list_y = 11u16;
    let avail = r.height.saturating_sub(list_y + 2) as usize;
    let p_rows = sys
        .planets
        .len()
        .min(avail / 2)
        .max(1.min(sys.planets.len()));
    let s_rows = avail.saturating_sub(p_rows + 2);
    draw_world_list(buf, r, list_y, sys, p_i, p_rows);
    let sys_y = list_y + 1 + p_rows as u16;
    if s_rows > 0 && sys_y + 1 < r.height {
        draw_system_list(buf, r, sys_y, cat, sys_i, s_rows);
    }
    let foot = if ctrl.animate {
        " MOTION ILLUSTRATIVE (T STATIC)"
    } else {
        " MOTION STATIC SCHEMATIC (T ON)"
    };
    write(buf, row(r, r.height.saturating_sub(1)), foot, fg(TEAL));
}

fn draw_star_card(buf: &mut Buffer, r: Rect, sys: &ExoplanetSystem) {
    write(buf, row(r, 0), " HOST STAR & HZ MODEL", bold(TEAL));
    let teff = sys
        .teff_k
        .map_or_else(|| "--".into(), |t| format!("{t:.0}K"));
    let spec = if sys.spectype.is_empty() {
        "--"
    } else {
        sys.spectype.as_str()
    };
    write(
        buf,
        row(r, 1),
        &format!(" STAR   {} ({spec}, {teff})", sys.name),
        bold(MINT),
    );
    write(
        buf,
        row(r, 2),
        &format!(
            " DIST   {:.2} ly ({:.2} pc)",
            sys.distance_pc * PC_TO_LY,
            sys.distance_pc
        ),
        fg(TEAL),
    );
    let hz = sys.habitable_zone_au().map_or_else(
        || " HZ     -- (NO LUM DATA)".into(),
        |(a, b)| format!(" HZ     {a:.3} - {b:.3} AU (KOPP)"),
    );
    write(buf, row(r, 3), &hz, fg(MINT));
}

fn draw_planet_card(buf: &mut Buffer, r: Rect, p: &Exoplanet) {
    write(buf, row(r, 5), " SELECTED WORLD (F NEXT)", bold(TEAL));
    write(
        buf,
        row(r, 6),
        &format!(" NAME   {}", p.name),
        bold(thermal_ink(p.equilibrium_kelvin)),
    );
    let au = p.au.map_or_else(|| "--".into(), |v| format!("{v:.4} AU"));
    let per = p
        .period_days
        .map_or_else(|| "--".into(), |v| format!("{v:.1}d"));
    write(buf, row(r, 7), &format!(" ORBIT  {au} / {per}"), fg(TEAL));
    let re = p
        .radius_earth
        .map_or_else(|| "--".into(), |v| format!("{v:.2} Re"));
    let me = p
        .mass_earth
        .map_or_else(|| "--".into(), |v| format!("{v:.2} Me"));
    write(buf, row(r, 8), &format!(" SIZE   {re} / {me}"), fg(MINT));
    let eqt = p
        .equilibrium_kelvin
        .map_or_else(|| "--".into(), |v| format!("{v:.0} K"));
    let yr = p.discovered.map_or_else(|| "--".into(), |y| y.to_string());
    let meth: String = p.method.chars().take(12).collect();
    write(
        buf,
        row(r, 9),
        &format!(" EQT    {eqt} / {yr} {meth}"),
        fg(MUTED),
    );
}

fn draw_world_list(
    buf: &mut Buffer,
    r: Rect,
    top: u16,
    sys: &ExoplanetSystem,
    p_i: usize,
    max_rows: usize,
) {
    write(buf, row(r, top), " SYSTEM WORLDS (F)", bold(TEAL));
    let start = window_start(p_i, sys.planets.len(), max_rows);
    for (slot, (idx, p)) in sys
        .planets
        .iter()
        .enumerate()
        .skip(start)
        .take(max_rows)
        .enumerate()
    {
        let mark = if idx == p_i { ">" } else { " " };
        let short = p.name.strip_prefix(&sys.name).unwrap_or(&p.name).trim();
        let au = p.au.map_or_else(|| "  --  ".into(), |v| format!("{v:6.3}"));
        let re = p
            .radius_earth
            .map_or_else(|| " -- ".into(), |v| format!("{v:4.1}R"));
        let eqt = p
            .equilibrium_kelvin
            .map_or_else(|| " -- ".into(), |v| format!("{v:4.0}K"));
        let line = format!(" {mark}{short:<4} {au}AU {re} {eqt}");
        let sty = if idx == p_i {
            theme::selected()
        } else {
            fg(thermal_ink(p.equilibrium_kelvin))
        };
        write(buf, row(r, top + 1 + slot as u16), &line, sty);
    }
}

fn draw_system_list(
    buf: &mut Buffer,
    r: Rect,
    top: u16,
    cat: &ExoplanetCatalog,
    sys_i: usize,
    max_rows: usize,
) {
    write(buf, row(r, top), " NEARBY SYSTEMS (W/S)", bold(TEAL));
    let start = window_start(sys_i, cat.systems.len(), max_rows);
    for (slot, (idx, s)) in cat
        .systems
        .iter()
        .enumerate()
        .skip(start)
        .take(max_rows)
        .enumerate()
    {
        let mark = if idx == sys_i { ">" } else { " " };
        let name: String = s.name.chars().take(15).collect();
        let line = format!(
            " {mark}{name:<15} {:4.1}ly {:>2}p",
            s.distance_pc * PC_TO_LY,
            s.planets.len()
        );
        let sty = if idx == sys_i {
            theme::selected()
        } else {
            fg(MUTED)
        };
        write(buf, row(r, top + 1 + slot as u16), &line, sty);
    }
}

fn window_start(active: usize, len: usize, visible: usize) -> usize {
    if visible == 0 || len <= visible {
        return 0;
    }
    active.saturating_sub(visible / 2).min(len - visible)
}

fn pick_header_pill(col: u16, row_y: u16, r: Rect) -> Option<ExoplanetClick> {
    if row_y != r.y || r.width < 68 {
        return None;
    }
    let x0 = r.x + 29;
    if (x0..x0 + 9).contains(&col) {
        Some(ExoplanetClick::View(ExoplanetView::OrbitalDeck))
    } else if (x0 + 10..x0 + 18).contains(&col) {
        Some(ExoplanetClick::View(ExoplanetView::LocalMap3D))
    } else if (x0 + 19..x0 + 28).contains(&col) {
        Some(ExoplanetClick::View(ExoplanetView::Compare))
    } else {
        None
    }
}

pub(crate) fn pick_click(
    col: u16,
    row_y: u16,
    r: Rect,
    cat: Option<&ExoplanetCatalog>,
    ctrl: ExoplanetCtrl,
) -> Option<ExoplanetClick> {
    if let Some(hit) = pick_header_pill(col, row_y, r) {
        return Some(hit);
    }
    if r.width < 100 || r.height < 16 {
        return None;
    }
    let rail_x = r.right().saturating_sub(RAIL_W);
    if col < rail_x || row_y < r.y + 2 || row_y + 1 >= r.bottom() {
        return None;
    }
    let rail_h = r.height.saturating_sub(3);
    let rel = row_y - (r.y + 2);
    if rel + 1 == rail_h {
        return Some(ExoplanetClick::ToggleAnim);
    }
    pick_rail_lists(rel, rail_h, cat?, ctrl)
}

fn pick_rail_lists(
    rel: u16,
    rail_h: u16,
    cat: &ExoplanetCatalog,
    ctrl: ExoplanetCtrl,
) -> Option<ExoplanetClick> {
    if cat.systems.is_empty() {
        return None;
    }
    let sys_i = ctrl.system_idx % cat.systems.len();
    let sys = &cat.systems[sys_i];
    let list_y = 11u16;
    let avail = rail_h.saturating_sub(list_y + 2) as usize;
    let p_rows = sys
        .planets
        .len()
        .min(avail / 2)
        .max(1.min(sys.planets.len()));
    let s_rows = avail.saturating_sub(p_rows + 2);
    let p_start = window_start(
        ctrl.planet_idx % sys.planets.len().max(1),
        sys.planets.len(),
        p_rows,
    );
    if rel > list_y && rel <= list_y + p_rows as u16 {
        let idx = p_start + (rel - list_y - 1) as usize;
        return (idx < sys.planets.len()).then_some(ExoplanetClick::Planet(idx));
    }
    let sys_y = list_y + 1 + p_rows as u16;
    let s_start = window_start(sys_i, cat.systems.len(), s_rows);
    if rel > sys_y && rel <= sys_y + s_rows as u16 {
        let idx = s_start + (rel - sys_y - 1) as usize;
        return (idx < cat.systems.len()).then_some(ExoplanetClick::System(idx));
    }
    None
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    cat: &ExoplanetCatalog,
    sys_i: usize,
    p_i: usize,
    ctrl: ExoplanetCtrl,
) {
    let pal = theme::pal();
    let anim = if ctrl.animate {
        stage25d::anim_step(st.tick, 720)
    } else {
        0
    };
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let sig = holo::sig_hash(&[
        0x4558_4F50_5633,
        cat.systems.len() as u64,
        sys_i as u64,
        p_i as u64,
        ctrl.view as u64,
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
            draw_gpu_canvas(fb, &pal, st, cat, sys_i, p_i, ctrl, anim, pulse_tick);
        })
    {
        holo::register_rect(area);
        overlay_exo_labels(buf, area, st, cat, sys_i, ctrl);
        return;
    }
    render_text_fallback(buf, area, st, &cat.systems[sys_i], p_i);
}

#[allow(clippy::too_many_arguments)]
fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    cat: &ExoplanetCatalog,
    sys_i: usize,
    p_i: usize,
    ctrl: ExoplanetCtrl,
    anim: u64,
    pulse_tick: u64,
) {
    fb.fill_bg(color_rgb(pal.panel));
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * TAU).sin();
    match ctrl.view {
        ExoplanetView::OrbitalDeck => {
            draw_orbital_deck(fb, pal, st, &cat.systems[sys_i], p_i, ctrl, anim, pulse);
        }
        ExoplanetView::LocalMap3D => draw_local_map_3d(fb, pal, st, cat, sys_i, ctrl, pulse),
        ExoplanetView::Compare => draw_compare_chart(fb, pal, cat, sys_i, p_i, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn draw_backdrop_stars(fb: &mut PixelFb, pal: &Palette, seed: u64) {
    let dim = color_rgb(pal.muted);
    let grid = color_rgb(pal.grid);
    let mut s = seed ^ 0x4558_4F53_5441;
    for _ in 0..96 {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = ((s >> 33) as usize) % fb.w.max(1);
        let y = ((s >> 17) as usize) % fb.h.max(1);
        fb.blend_over(x, y, if (s & 3) == 0 { grid } else { dim }, 0.45);
    }
}

fn au_bounds(sys: &ExoplanetSystem) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = 0.0f64;
    for p in &sys.planets {
        if let Some(a) = p.au {
            lo = lo.min(a);
            hi = hi.max(a);
        }
    }
    if let Some((a, b)) = sys.habitable_zone_au() {
        lo = lo.min(a);
        hi = hi.max(b);
    }
    if !lo.is_finite() || hi <= 0.0 {
        return (0.01, 1.0);
    }
    ((lo * 0.55).max(0.004), (hi * 1.18).max(lo * 2.0))
}

fn map_au_radius(au: f64, lo: f64, hi: f64) -> f32 {
    let ln_lo = lo.ln();
    let ln_hi = hi.ln();
    let span = (ln_hi - ln_lo).max(0.1);
    let t = ((au.max(lo).ln() - ln_lo) / span).clamp(0.0, 1.0) as f32;
    0.20 + 0.78 * t
}

fn overlay_exo_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    cat: &ExoplanetCatalog,
    sys_i: usize,
    ctrl: ExoplanetCtrl,
) {
    if area.width < 36 || area.height < 12 {
        return;
    }
    match ctrl.view {
        ExoplanetView::OrbitalDeck => {
            if let Some((a, b)) = cat.systems[sys_i].habitable_zone_au() {
                write(
                    buf,
                    Rect::new(area.x + 2, area.y + 1, area.width.saturating_sub(4), 1),
                    &format!("KOPPARAPU HABITABLE ZONE: {a:.3} - {b:.3} AU (LOG-SCALED ORBITS)"),
                    fg(MINT),
                );
            }
        }
        ExoplanetView::LocalMap3D => overlay_local_3d_labels(buf, area, st, cat, sys_i, ctrl),
        ExoplanetView::Compare => overlay_compare_labels(buf, area),
    }
}

fn overlay_local_3d_labels(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    cat: &ExoplanetCatalog,
    sys_i: usize,
    ctrl: ExoplanetCtrl,
) {
    let caps = kitty::runtime_caps();
    let cw = f32::from(caps.cell_w.max(1));
    let ch = f32::from(caps.cell_h.max(1));
    let stage = local_map_stage(
        st,
        ctrl,
        f32::from(area.width) * cw,
        f32::from(area.height) * ch,
    );
    let mut placed: Vec<(i32, i32)> = Vec::new();
    let ((sx, sy), _) = stage.pt((0.0, 0.0, 0.0));
    try_place_label(
        buf,
        area,
        &mut placed,
        sx / cw + 1.0,
        sy / ch,
        "SOL",
        bold(AMBER),
    );
    if let Some(sel) = cat.systems.get(sys_i)
        && let Some(pos) = sel.xyz_pc()
    {
        let ((px, py), _) = stage.pt(pos);
        let tag: String = sel.name.chars().take(11).collect();
        try_place_label(
            buf,
            area,
            &mut placed,
            px / cw + 1.5,
            py / ch,
            &tag,
            bold(MINT),
        );
    }
    for (idx, sys) in cat.systems.iter().enumerate() {
        if idx == sys_i {
            continue;
        }
        let Some(pos) = sys.xyz_pc() else {
            continue;
        };
        let ((px, py), _) = stage.pt(pos);
        let tag: String = sys.name.chars().take(11).collect();
        try_place_label(
            buf,
            area,
            &mut placed,
            px / cw + 1.5,
            py / ch,
            &tag,
            fg(TEAL),
        );
    }
}

fn try_place_label(
    buf: &mut Buffer,
    area: Rect,
    placed: &mut Vec<(i32, i32)>,
    rx: f32,
    ry: f32,
    text: &str,
    sty: ratatui::style::Style,
) {
    let cx = rx.round() as i32;
    let cy = ry.round() as i32;
    if placed
        .iter()
        .any(|&(px, py)| (px - cx).abs() < 11 && (py - cy).abs() < 2)
    {
        return;
    }
    placed.push((cx, cy));
    put_label(buf, area, rx, ry, text, sty);
}

fn overlay_compare_labels(buf: &mut Buffer, area: Rect) {
    let cbox = (
        f32::from(area.width) * 0.07,
        f32::from(area.height) * 0.06,
        f32::from(area.width) * 0.89,
        f32::from(area.height) * 0.86,
    );
    for (t, r, name, col) in [
        (255.0, 1.0, "+EARTH", MINT),
        (72.0, 3.88, "+NEPTUNE", TEAL),
        (110.0, 11.2, "+JUPITER", AMBER),
    ] {
        let (x, y) = compare_xy(t, r, cbox);
        put_label(buf, area, x + 1.0, y, name, fg(col));
    }
    put_label(
        buf,
        area,
        cbox.0 + 1.0,
        cbox.1,
        "20 Re (GAS GIANT)",
        fg(MUTED),
    );
    put_label(
        buf,
        area,
        cbox.0 + cbox.2 * 0.36,
        cbox.1,
        "TEMPERATE 190-320K",
        fg(MINT),
    );
    put_label(
        buf,
        area,
        cbox.0 + 1.0,
        cbox.1 + cbox.3 - 1.0,
        "HOT (1500 K)  --  EQUILIBRIUM TEMP  --  COLD (50 K)",
        fg(TEAL),
    );
}

fn put_label(
    buf: &mut Buffer,
    area: Rect,
    rx: f32,
    ry: f32,
    text: &str,
    sty: ratatui::style::Style,
) {
    let x = area.x + (rx.round().max(1.0) as u16).min(area.width.saturating_sub(2));
    let y = area.y + (ry.round().max(0.0) as u16).min(area.height.saturating_sub(1));
    let max_w = area.right().saturating_sub(x);
    if max_w >= 3 {
        write(buf, Rect::new(x, y, max_w, 1), text, sty);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_orbital_deck(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    sys: &ExoplanetSystem,
    p_i: usize,
    ctrl: ExoplanetCtrl,
    anim: u64,
    pulse: f32,
) {
    draw_backdrop_stars(fb, pal, sys.planets.len() as u64 * 97);
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 2.2);
    let scale = (fb.w.min(fb.h) as f32 * 0.58 * zoom).max(24.0);
    let yaw = -0.35 + st.camera.yaw_off;
    let pitch = (0.48 + st.camera.pitch_off * 0.6).clamp(0.08, 1.35);
    let cam = OrthoCam25::new(
        yaw,
        pitch,
        fb.w as f32 * 0.5,
        fb.h as f32 * 0.52,
        scale,
        4.6,
    );
    let (au_lo, au_hi) = au_bounds(sys);
    draw_orbital_grid(fb, pal, &cam);
    if let Some((hz_in, hz_out)) = sys.habitable_zone_au() {
        let r_in = map_au_radius(hz_in, au_lo, au_hi);
        let r_out = map_au_radius(hz_out, au_lo, au_hi);
        draw_hz_annulus(fb, pal, &cam, r_in, r_out);
    }
    draw_host_star(fb, pal, &cam, sys, pulse);
    for (idx, p) in sys.planets.iter().enumerate() {
        draw_orbit_and_planet(
            fb,
            pal,
            &cam,
            p,
            idx,
            idx == p_i,
            (au_lo, au_hi),
            anim,
            pulse,
        );
    }
}

fn draw_orbital_grid(fb: &mut PixelFb, pal: &Palette, cam: &OrthoCam25) {
    let grid = color_rgb(pal.grid);
    for k in 0..8 {
        let ang = TAU * k as f32 / 8.0;
        let (a, _, _) = cam.project((0.12 * ang.cos(), 0.0, 0.12 * ang.sin()));
        let (b, _, _) = cam.project((1.05 * ang.cos(), 0.0, 1.05 * ang.sin()));
        fb.line_aa(a, b, grid, 0.45, 0.0, 0.25, false);
    }
    for r in [0.40f32, 0.72, 1.02] {
        draw_3d_ellipse(fb, cam, r, 0.0, grid, 0.42, 0.24, 3);
    }
}

fn draw_hz_annulus(fb: &mut PixelFb, pal: &Palette, cam: &OrthoCam25, r_in: f32, r_out: f32) {
    if r_out <= r_in + 0.01 {
        return;
    }
    let hz_col = color_rgb(pal.primary);
    const SEGS: usize = 48;
    for i in 0..SEGS {
        let a0 = TAU * i as f32 / SEGS as f32;
        let a1 = TAU * (i + 1) as f32 / SEGS as f32;
        let p0 = cam.project((r_in * a0.cos(), 0.0, r_in * a0.sin())).0;
        let p1 = cam.project((r_out * a0.cos(), 0.0, r_out * a0.sin())).0;
        let p2 = cam.project((r_out * a1.cos(), 0.0, r_out * a1.sin())).0;
        let p3 = cam.project((r_in * a1.cos(), 0.0, r_in * a1.sin())).0;
        stage25d::fill_scan_quad(fb, [p0, p1, p2, p3], hz_col, 38);
    }
    draw_3d_ellipse(fb, cam, r_in, 0.0, hz_col, 0.65, 0.56, 2);
    draw_3d_ellipse(fb, cam, r_out, 0.0, hz_col, 0.65, 0.56, 2);
}

#[allow(clippy::too_many_arguments)]
fn draw_3d_ellipse(
    fb: &mut PixelFb,
    cam: &OrthoCam25,
    a: f32,
    ecc: f32,
    rgb: [u8; 3],
    hw: f32,
    alpha: f32,
    dash_every: usize,
) {
    let e = ecc.clamp(0.0, 0.85);
    let b = a * (1.0 - e * e).sqrt();
    const SEGS: usize = 64;
    let mut prev = cam.project((a * (1.0 - e), 0.0, 0.0));
    for i in 1..=SEGS {
        let ang = TAU * i as f32 / SEGS as f32;
        let cur = cam.project((a * (ang.cos() - e), 0.0, b * ang.sin()));
        if dash_every == 0 || (i / dash_every).is_multiple_of(2) {
            let fade = cam.depth_fade((prev.1 + cur.1) * 0.5, -1.2, 1.2);
            fb.line_aa(prev.0, cur.0, rgb, hw, 0.0, alpha * fade, true);
        }
        prev = cur;
    }
}

fn draw_host_star(
    fb: &mut PixelFb,
    pal: &Palette,
    cam: &OrthoCam25,
    sys: &ExoplanetSystem,
    pulse: f32,
) {
    let ((sx, sy), _, _) = cam.project((0.0, 0.0, 0.0));
    let scol = star_rgb(pal, sys.teff_k);
    let hi = color_rgb(pal.kernel);
    let spike = 18.0 + 4.0 * pulse;
    fb.line_aa(
        (sx - spike, sy),
        (sx + spike, sy),
        scol,
        0.75,
        2.6,
        0.55,
        true,
    );
    fb.line_aa(
        (sx, sy - spike * 0.75),
        (sx, sy + spike * 0.75),
        scol,
        0.75,
        2.6,
        0.55,
        true,
    );
    fb.ring_aa(sx, sy, 10.0 + 2.5 * pulse, scol, 0.85, 3.2, 0.55, true);
    fb.dot_glow(sx, sy, scol, 5.5, 16.0, 0.90, true);
    fb.dot_glow(sx, sy, hi, 3.0, 7.0, 0.96, true);
}

#[allow(clippy::too_many_arguments)]
fn draw_orbit_and_planet(
    fb: &mut PixelFb,
    pal: &Palette,
    cam: &OrthoCam25,
    p: &Exoplanet,
    idx: usize,
    selected: bool,
    au_span: (f64, f64),
    anim: u64,
    pulse: f32,
) {
    let au = p.au.unwrap_or(au_span.0 * (1.25 + idx as f64 * 0.45));
    let a = map_au_radius(au, au_span.0, au_span.1);
    let e = p.eccentricity.unwrap_or(0.0) as f32;
    let col = thermal_rgb(pal, p.equilibrium_kelvin);
    let hi = color_rgb(pal.kernel);
    let track_a = if selected { 0.88 } else { 0.44 };
    draw_3d_ellipse(
        fb,
        cam,
        a,
        e,
        col,
        if selected { 0.95 } else { 0.55 },
        track_a,
        0,
    );
    let period = p.period_days.unwrap_or(10.0).max(1.0);
    let speed = (12.0 / period.sqrt()).clamp(0.15, 2.4) as f32;
    let base_ang = (idx as f32 * 2.17) + (anim as f32 / 720.0) * TAU * speed;
    let b = a * (1.0 - e * e).sqrt();
    let ((px, py), _, q) = cam.project((a * (base_ang.cos() - e), 0.0, b * base_ang.sin()));
    let pr = (2.4 + (p.radius_earth.unwrap_or(1.0) as f32).sqrt() * 2.2).clamp(2.8, 9.5)
        * q.clamp(0.75, 1.35);
    fb.dot_glow(px, py, col, pr * 0.65, pr * 1.9, 0.92, true);
    fb.pixel_blip(px, py, col, hi, 1);
    if selected {
        fb.ring_aa(px, py, pr + 4.5 + 3.5 * pulse, hi, 0.85, 2.4, 0.90, true);
        fb.line_aa((px - 14.0, py), (px - 6.0, py), hi, 0.7, 1.4, 0.86, true);
        fb.line_aa((px + 6.0, py), (px + 14.0, py), hi, 0.7, 1.4, 0.86, true);
    }
}

fn local_map_stage(st: &SceneState, ctrl: ExoplanetCtrl, w: f32, h: f32) -> StageBox25 {
    let yaw = -0.48 + st.camera.yaw_off;
    let pitch = (0.40 + st.camera.pitch_off * 0.6).clamp(-0.6, 1.25);
    let bounds = Box3D::new(-13.5, 13.5, -10.0, 6.5, -13.5, 13.5);
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 2.0);
    let margin = (18.0 / zoom).clamp(6.0, 28.0);
    StageBox25::fit(yaw, pitch, 48.0, bounds, [margin; 4], w, h)
}

fn draw_local_map_3d(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    cat: &ExoplanetCatalog,
    sys_i: usize,
    ctrl: ExoplanetCtrl,
    pulse: f32,
) {
    draw_backdrop_stars(fb, pal, 0x534F_4C33);
    let stage = local_map_stage(st, ctrl, fb.w as f32, fb.h as f32);
    let grid = color_rgb(pal.grid);
    stage25d::draw_floor_grid(
        fb,
        &stage,
        (-13.0, 13.0),
        (-13.0, 13.0),
        0.0,
        6,
        6,
        grid,
        0.55,
    );
    for ring_pc in [4.0f32, 8.0, 12.5] {
        stage25d::draw_plane_ring(
            fb,
            &stage,
            (0.0, 0.0, 0.0),
            ring_pc,
            ring_pc,
            color_rgb(pal.secondary),
            0.70,
            0.60,
            3,
        );
    }
    let ((sx, sy), _) = stage.pt((0.0, 0.0, 0.0));
    fb.dot_glow(sx, sy, color_rgb(pal.warn), 4.5, 14.0, 0.95, true);
    fb.dot_glow(sx, sy, color_rgb(pal.kernel), 2.5, 6.0, 0.98, true);
    for (idx, sys) in cat.systems.iter().enumerate() {
        let Some(pos) = sys.xyz_pc() else {
            continue;
        };
        draw_neighbor_star(fb, pal, &stage, (sx, sy), sys, pos, idx == sys_i, pulse);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_neighbor_star(
    fb: &mut PixelFb,
    pal: &Palette,
    stage: &StageBox25,
    sol: (f32, f32),
    sys: &ExoplanetSystem,
    pos: (f32, f32, f32),
    selected: bool,
    pulse: f32,
) {
    let col = star_rgb(pal, sys.teff_k);
    let hi = color_rgb(pal.kernel);
    stage25d::draw_drop_pillar(
        fb,
        stage,
        pos,
        0.0,
        if selected {
            color_rgb(pal.primary)
        } else {
            col
        },
        if selected { 0.85 } else { 0.45 },
    );
    let ((px, py), _) = stage.pt(pos);
    let nr = (2.4 + sys.planets.len() as f32 * 0.55).clamp(2.8, 6.5);
    if selected {
        fb.line_aa(sol, (px, py), color_rgb(pal.primary), 0.85, 2.2, 0.76, true);
        fb.ring_aa(px, py, nr + 5.0 + 3.5 * pulse, hi, 0.85, 2.4, 0.90, true);
        fb.dot_glow(px, py, hi, nr * 0.9, nr * 2.4, 0.96, true);
    } else {
        fb.dot_glow(px, py, col, nr * 0.65, nr * 1.8, 0.84, true);
        fb.pixel_blip(px, py, col, hi, 1);
    }
}

fn draw_compare_chart(
    fb: &mut PixelFb,
    pal: &Palette,
    cat: &ExoplanetCatalog,
    sys_i: usize,
    p_i: usize,
    pulse: f32,
) {
    let px0 = (fb.w as f32 * 0.07).clamp(16.0, 40.0);
    let px1 = fb.w as f32 - (fb.w as f32 * 0.04).clamp(10.0, 24.0);
    let py0 = (fb.h as f32 * 0.06).clamp(10.0, 22.0);
    let py1 = fb.h as f32 - (fb.h as f32 * 0.08).clamp(14.0, 28.0);
    let cbox = (px0, py0, (px1 - px0).max(20.0), (py1 - py0).max(20.0));
    draw_compare_axes(fb, pal, cbox);
    let hi = color_rgb(pal.kernel);
    for (si, sys) in cat.systems.iter().enumerate() {
        for (pi, p) in sys.planets.iter().enumerate() {
            let (Some(eqt), Some(rade)) = (p.equilibrium_kelvin, p.radius_earth) else {
                continue;
            };
            let (x, y) = compare_xy(eqt, rade, cbox);
            let col = thermal_rgb(pal, Some(eqt));
            let in_sys = si == sys_i;
            let active = in_sys && pi == p_i;
            if active {
                fb.line_aa(
                    (cbox.0, y),
                    (cbox.0 + cbox.2, y),
                    col,
                    0.55,
                    1.0,
                    0.45,
                    true,
                );
                fb.line_aa(
                    (x, cbox.1),
                    (x, cbox.1 + cbox.3),
                    col,
                    0.55,
                    1.0,
                    0.45,
                    true,
                );
                fb.ring_aa(x, y, 7.5 + 3.5 * pulse, hi, 0.9, 2.6, 0.92, true);
                fb.dot_glow(x, y, hi, 3.2, 8.5, 0.96, true);
            } else if in_sys {
                fb.ring_aa(x, y, 5.2, col, 0.7, 1.6, 0.76, true);
                fb.dot_glow(x, y, col, 2.4, 5.5, 0.88, true);
            } else {
                fb.dot_glow(x, y, col, 1.6, 3.8, 0.52, true);
            }
        }
    }
}

fn compare_xy(eqt_k: f64, rade: f64, cbox: (f32, f32, f32, f32)) -> (f32, f32) {
    let (x0, y0, w, h) = cbox;
    let lt = eqt_k.clamp(50.0, 1500.0).ln();
    let u = ((1500.0_f64.ln() - lt) / (1500.0_f64.ln() - 50.0_f64.ln())).clamp(0.0, 1.0) as f32;
    let lr = rade.clamp(0.4, 20.0).ln();
    let v = ((lr - 0.4_f64.ln()) / (20.0_f64.ln() - 0.4_f64.ln())).clamp(0.0, 1.0) as f32;
    (x0 + u * w, y0 + h - v * h)
}

fn draw_compare_axes(fb: &mut PixelFb, pal: &Palette, cbox: (f32, f32, f32, f32)) {
    let (x0, y0, w, h) = cbox;
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    let (hz_x0, _) = compare_xy(320.0, 1.0, cbox);
    let (hz_x1, _) = compare_xy(190.0, 1.0, cbox);
    let fill_col = color_rgb(pal.primary);
    for y in (y0 as usize..(y0 + h) as usize).step_by(2) {
        fb.blend_span_u8(y, hz_x0 as usize, (hz_x1 as usize).min(fb.w), fill_col, 24);
    }
    for t in [1000.0, 500.0, 300.0, 200.0, 100.0] {
        let (x, _) = compare_xy(t, 1.0, cbox);
        fb.line_aa((x, y0), (x, y0 + h), grid, 0.45, 0.0, 0.34, false);
    }
    for r in [0.5, 1.0, 2.0, 4.0, 11.2] {
        let (_, y) = compare_xy(255.0, r, cbox);
        fb.line_aa((x0, y), (x0 + w, y), grid, 0.45, 0.0, 0.34, false);
    }
    fb.line_aa((x0, y0 + h), (x0 + w, y0 + h), edge, 0.75, 0.0, 0.78, false);
    fb.line_aa((x0, y0), (x0, y0 + h), edge, 0.75, 0.0, 0.78, false);
    // Earth (1.0 Re, 255K) and Neptune (3.88 Re, 72K) calibration crosshairs.
    for (t, r) in [(255.0, 1.0), (72.0, 3.88), (110.0, 11.2)] {
        let (rx, ry) = compare_xy(t, r, cbox);
        fb.line_aa(
            (rx - 5.0, ry),
            (rx + 5.0, ry),
            color_rgb(pal.secondary),
            0.7,
            1.0,
            0.72,
            true,
        );
        fb.line_aa(
            (rx, ry - 5.0),
            (rx, ry + 5.0),
            color_rgb(pal.secondary),
            0.7,
            1.0,
            0.72,
            true,
        );
    }
}

fn render_text_fallback(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    sys: &ExoplanetSystem,
    p_i: usize,
) {
    if area.height < 3 || area.width < 16 {
        return;
    }
    let mid_y = area.y + area.height / 2;
    let star_x = area.x + 2;
    let star_ch = if st.ascii { '*' } else { '☀' };
    if let Some(cell) = buf.cell_mut((star_x, mid_y)) {
        cell.set_char(star_ch).set_fg(theme::ink(AMBER));
    }
    let (lo, hi) = au_bounds(sys);
    let span = area.width.saturating_sub(6) as f32;
    for (idx, p) in sys.planets.iter().enumerate() {
        let au = p.au.unwrap_or(lo);
        let frac = map_au_radius(au, lo, hi);
        let x = star_x + 2 + (frac * span).round() as u16;
        if x < area.right()
            && let Some(cell) = buf.cell_mut((x, mid_y))
        {
            let ch = if idx == p_i { '@' } else { 'o' };
            cell.set_char(ch)
                .set_fg(theme::ink(thermal_ink(p.equilibrium_kelvin)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_exoplanet_views_without_panic() {
        let mut snap = Snapshot::default();
        crate::providers::demo_exoplanets(&mut snap);
        let cat = snap.exoplanets.clone().unwrap();
        let mut map = BTreeMap::new();
        map.insert("exoplanets".to_string(), snap);
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 32));
        render(&mut buf, Rect::new(0, 0, 120, 32), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let pal = theme::pal();
        for view in [
            ExoplanetView::OrbitalDeck,
            ExoplanetView::LocalMap3D,
            ExoplanetView::Compare,
        ] {
            let ctrl = ExoplanetCtrl {
                view,
                ..ExoplanetCtrl::default()
            };
            draw_gpu_canvas(&mut fb, &pal, &st, &cat, 7, 3, ctrl, 90, 15);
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
