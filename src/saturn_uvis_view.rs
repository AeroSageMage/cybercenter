//! HOLOCORE v3 Cassini UVIS Saturn Ring Solar Occultation Observatory:
//! Authentic NASA PDS 2008-04-20 solar ingress (1,811 rows, 83,839-206,102 km)
//! rendered as a drag-orbit 3D oblate Saturn + translucent optical-depth ring system
//! with live EUV occultation sight-line laser, dual Transparency/Tau oscilloscope,
//! and Ring Optics zone analyzer.

use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, OrthoCam25},
    },
    palette::Palette,
    saturn_uvis_data::{self, DETECTABLE_TAU_MAX, INNER_M, OUTER_M, ROWS, Sample},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{SaturnUvisCtrl, SaturnUvisView},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::TAU;

const RAIL_W: u16 = 34;
const SATURN_EQ_KM: f32 = 60_268.0;
const RING_ZONES: &[(u32, u32, &str)] = &[
    (83_839_116, 92_000_000, "C Ring"),
    (92_000_000, 117_580_000, "B Ring"),
    (117_580_000, 122_170_000, "Cassini Div"),
    (122_170_000, 133_589_000, "A Ring Inner"),
    (133_589_000, 133_914_000, "Encke Gap"),
    (133_914_000, 136_775_000, "A Ring Outer"),
    (136_505_000, 136_547_000, "Keeler Gap"),
    (139_800_000, 140_700_000, "F Ring"),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SaturnClick {
    View(SaturnUvisView),
    Zone(usize),
    ToggleTour,
}

fn ctrl(st: &SceneState) -> SaturnUvisCtrl {
    st.tracking.map(|t| t.saturn_uvis).unwrap_or_default()
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

pub(crate) fn zone_mid_m(idx: usize) -> u32 {
    let (a, b, _) = RING_ZONES[idx % RING_ZONES.len()];
    a / 2 + b / 2
}

pub(crate) fn zone_count() -> usize {
    RING_ZONES.len()
}

fn zone_name(radius_m: u32) -> &'static str {
    for &(lo, hi, name) in RING_ZONES {
        if (lo..=hi).contains(&radius_m) {
            return name;
        }
    }
    if radius_m > 140_700_000 {
        "Outer E/G Span"
    } else {
        "Ring Span"
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let idx = c.resolved_index(ROWS, st.tick);
    let sample = saturn_uvis_data::archive()[idx];
    draw_header(buf, r, c);
    draw_subbar(buf, r, sample, c);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, idx, sample, c);
}

fn draw_header(buf: &mut Buffer, r: Rect, c: SaturnUvisCtrl) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " CASSINI UVIS / SATURN RINGS", bold(TEAL));
    if r.width >= 82 {
        let x0 = head.x + 30;
        write(
            buf,
            Rect::new(x0, head.y, 17, 1),
            " 3D SATURN RINGS ",
            pill_style(c.view == SaturnUvisView::Rings3D),
        );
        write(
            buf,
            Rect::new(x0 + 18, head.y, 19, 1),
            " OCCULTATION TRACE ",
            pill_style(c.view == SaturnUvisView::Trace),
        );
        write(
            buf,
            Rect::new(x0 + 38, head.y, 13, 1),
            " RING OPTICS ",
            pill_style(c.view == SaturnUvisView::Optics),
        );
    }
    if r.width >= 106 {
        right(buf, head, " [PDS] 2008-111 EUV INGRESS ", bold(MINT));
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, s: Sample, c: SaturnUvisCtrl) {
    if r.height < 3 {
        return;
    }
    let rad_km = s.radius_m as f64 / 1000.0;
    let sun_km = s.projected_sun_m as f64 / 1000.0;
    let trans = f64::from(s.transparency_milli) / 1000.0;
    let tau = f64::from(s.tau_e5) / 100_000.0;
    let ceil = if s.tau_e5 >= DETECTABLE_TAU_MAX {
        " [MAX-TAU]"
    } else {
        ""
    };
    let line = format!(
        " {} | R {:.0} km | EUV T={:.3} | TAU {:.3}{ceil} | SUN DIA {:.0} km",
        zone_name(s.radius_m),
        rad_km,
        trans,
        tau,
        sun_km
    );
    write(
        buf,
        row(r, 1),
        &line,
        bold(if s.tau_e5 >= DETECTABLE_TAU_MAX {
            CORAL
        } else {
            MINT
        }),
    );
    if r.width >= 96 {
        let lock = if c.tour_disabled || c.pinned_idx.is_some() {
            "LOCK"
        } else {
            "SCAN"
        };
        right(buf, row(r, 1), &format!(" B=7.36deg / {lock} "), fg(TEAL));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    idx: usize,
    sample: Sample,
    c: SaturnUvisCtrl,
) {
    let body = Rect::new(r.x, r.y + 2, r.width, r.height - 2);
    let show_rail = body.width >= 76;
    let main_w = if show_rail {
        body.width.saturating_sub(RAIL_W)
    } else {
        body.width
    };
    let main_r = Rect::new(body.x, body.y, main_w, body.height);
    if st.ascii || st.reduced_color {
        render_ascii(buf, main_r, idx, sample);
    } else {
        render_visual(buf, main_r, st, idx, sample, c);
    }
    if show_rail {
        draw_rail(
            buf,
            Rect::new(body.x + main_w, body.y, RAIL_W, body.height),
            sample,
            c,
        );
    }
}

fn render_visual(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    idx: usize,
    sample: Sample,
    c: SaturnUvisCtrl,
) {
    let pal = theme::pal();
    let sig = holo::sig_hash(&[
        0x5341_5455_524E,
        c.view as u64,
        idx as u64,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, 60),
        u64::from(holo::palette_hash(pal)),
    ]);
    if kitty::render_panel(area, sig, |fb| draw_scene_fb(fb, st, sample, c, pal)) {
        holo::register_rect(area);
        overlay_labels(buf, area, sample, c);
        return;
    }
    render_ascii(buf, area, idx, sample);
}

fn draw_scene_fb(
    fb: &mut PixelFb,
    st: &SceneState,
    sample: Sample,
    c: SaturnUvisCtrl,
    pal: Palette,
) {
    match c.view {
        SaturnUvisView::Rings3D => draw_rings_3d(fb, st, sample, pal),
        SaturnUvisView::Trace => draw_trace_fb(fb, sample, pal),
        SaturnUvisView::Optics => draw_optics_fb(fb, sample, pal),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn draw_rings_3d(fb: &mut PixelFb, st: &SceneState, sample: Sample, pal: Palette) {
    let cx = fb.w as f32 * 0.5;
    let cy = fb.h as f32 * 0.52;
    let unit = (fb.w.min(fb.h) as f32 * 0.21).max(18.0);
    let yaw = st.camera.yaw_off + 0.28 + (st.tick as f32) * 0.004;
    let pitch = (st.camera.pitch_off + 0.38).clamp(0.14, 1.05);
    let cam = OrthoCam25::new(yaw, pitch, cx, cy, unit, 6.2);
    draw_ring_annulus(fb, &cam, sample, pal, false);
    draw_saturn_body(fb, (cx, cy, unit), pal);
    draw_ring_annulus(fb, &cam, sample, pal, true);
    draw_occultation_laser(fb, &cam, sample, pal);
}

fn draw_saturn_body(fb: &mut PixelFb, geom: (f32, f32, f32), pal: Palette) {
    let (cx, cy, r_eq) = geom;
    let r_pol = r_eq * 0.90;
    let bg = color_rgb(pal.panel);
    let pri = color_rgb(pal.primary);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let y0 = (cy - r_pol).max(0.0) as usize;
    let y1 = (cy + r_pol).min(fb.h.saturating_sub(1) as f32) as usize;
    let x0 = (cx - r_eq).max(0.0) as usize;
    let x1 = (cx + r_eq).min(fb.w.saturating_sub(1) as f32) as usize;
    for py in y0..=y1 {
        let ny = (py as f32 - cy) / r_pol;
        let band = 0.5 + 0.5 * (ny * 14.0).sin();
        for px in x0..=x1 {
            let nx = (px as f32 - cx) / r_eq;
            let r2 = nx * nx + ny * ny;
            if r2 > 1.0 {
                continue;
            }
            let nz = (1.0 - r2).sqrt();
            let lam = (nx * 0.55 - ny * 0.25 + nz * 0.80).clamp(0.08, 1.0);
            let base = stage25d::lerp_rgb(sec, stage25d::lerp_rgb(pri, warn, band * 0.6), 0.55);
            let rgb = stage25d::lerp_rgb(bg, base, lam);
            fb.blend_over(px, py, rgb, 0.98);
        }
    }
}

fn draw_ring_annulus(
    fb: &mut PixelFb,
    cam: &OrthoCam25,
    sample: Sample,
    pal: Palette,
    front: bool,
) {
    let rows = saturn_uvis_data::archive();
    let max_vis_m = 148_000_000u32;
    let active_r = (sample.radius_m as f32 / 1000.0) / SATURN_EQ_KM;
    let steps = 88usize;
    for band in 0..76 {
        let rm = INNER_M + ((max_vis_m - INNER_M) as u64 * band as u64 / 75) as u32;
        let idx = saturn_uvis_data::nearest(rm).unwrap_or(0);
        let tau = (rows[idx].tau_e5 as f32 / DETECTABLE_TAU_MAX as f32).clamp(0.0, 1.0);
        let rad = (rm as f32 / 1000.0) / SATURN_EQ_KM;
        let is_cur = (rad - active_r).abs() < 0.035;
        let rgb = ring_color(pal, tau, is_cur);
        let alpha = if is_cur { 0.96 } else { 0.10 + tau * 0.72 };
        stroke_ring_half(fb, cam, rad, steps, front, rgb, alpha, is_cur);
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke_ring_half(
    fb: &mut PixelFb,
    cam: &OrthoCam25,
    rad: f32,
    steps: usize,
    front: bool,
    rgb: [u8; 3],
    alpha: f32,
    glow: bool,
) {
    let mut prev: Option<((f32, f32), f32)> = None;
    for s in 0..=steps {
        let a = (s as f32 / steps as f32) * TAU;
        let (x, z) = (rad * a.cos(), rad * a.sin());
        let (pt, dz, _) = cam.project((x, 0.0, z));
        if let Some((q, qz)) = prev {
            let is_front = (dz + qz) * 0.5 >= 0.0;
            if is_front == front {
                let in_shadow = x < -0.15 && z < 0.0 && z.abs() < 1.05;
                let a_eff = if in_shadow { alpha * 0.18 } else { alpha };
                let gw = if glow { 3.2 } else { 0.0 };
                fb.line_aa(q, pt, rgb, if glow { 1.3 } else { 0.9 }, gw, a_eff, glow);
            }
        }
        prev = Some((pt, dz));
    }
}

fn draw_occultation_laser(fb: &mut PixelFb, cam: &OrthoCam25, sample: Sample, pal: Palette) {
    let rad = ((sample.radius_m as f32 / 1000.0) / SATURN_EQ_KM).min(2.55);
    let ang = 0.42f32;
    let (px, pz) = (rad * ang.cos(), rad * ang.sin());
    let (hit, _, _) = cam.project((px, 0.0, pz));
    let (src, _, _) = cam.project((px + 0.85, 1.35, pz + 0.25));
    let (dst, _, _) = cam.project((px - 0.65, -1.05, pz - 0.20));
    let warn = color_rgb(pal.warn);
    let bright = color_rgb(pal.text);
    fb.line_aa(src, hit, warn, 1.2, 4.2, 0.96, true);
    fb.line_aa(hit, dst, color_rgb(pal.secondary), 0.9, 2.2, 0.65, true);
    fb.dot_glow(hit.0, hit.1, bright, 3.8, 9.5, 0.98, true);
    fb.ring_aa(hit.0, hit.1, 12.0, warn, 1.0, 3.0, 0.88, true);
}

fn ring_color(pal: Palette, tau: f32, is_cur: bool) -> [u8; 3] {
    if is_cur {
        return color_rgb(pal.warn);
    }
    let idx = ((tau.clamp(0.0, 1.0) * 6.0).round() as usize).min(6);
    color_rgb(pal.heat[idx])
}

fn draw_trace_fb(fb: &mut PixelFb, sample: Sample, pal: Palette) {
    let key = BackdropKey {
        tag: 434,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: holo::palette_hash(pal),
        params: 1,
    };
    cache::get_or_render(fb, key, false, |dst| paint_trace_backdrop(dst, pal));
    let (ml, mr, mt, mb) = (22usize, 22usize, 24usize, 26usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    let frac = (sample.radius_m.saturating_sub(INNER_M) as f32) / ((OUTER_M - INNER_M) as f32);
    let cx = ml as f32 + frac * pw as f32;
    fb.line_aa(
        (cx, mt as f32),
        (cx, (mt + ph) as f32),
        color_rgb(pal.warn),
        1.0,
        3.0,
        0.95,
        true,
    );
}

fn paint_trace_backdrop(fb: &mut PixelFb, pal: Palette) {
    fb.fill_bg(color_rgb(pal.panel));
    let (ml, mr, mt, mb) = (22usize, 22usize, 24usize, 26usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    let mid = mt + ph / 2;
    let lane_h = (ph / 2).saturating_sub(8).max(8) as f32;
    fb.line_aa(
        (ml as f32, mid as f32),
        ((ml + pw) as f32, mid as f32),
        color_rgb(pal.grid),
        0.8,
        0.0,
        0.75,
        false,
    );
    let pri = color_rgb(pal.primary);
    let sec = color_rgb(pal.secondary);
    let rows = saturn_uvis_data::archive();
    let mut prev_t: Option<(f32, f32)> = None;
    let mut prev_o: Option<(f32, f32)> = None;
    for s in rows {
        let fx = (s.radius_m.saturating_sub(INNER_M) as f32) / ((OUTER_M - INNER_M) as f32);
        let x = ml as f32 + fx * pw as f32;
        let t_norm = (s.transparency_milli as f32 / 1150.0).clamp(0.0, 1.0);
        let o_norm = (s.tau_e5 as f32 / DETECTABLE_TAU_MAX as f32).clamp(0.0, 1.0);
        let yt = (mid - 4) as f32 - t_norm * lane_h;
        let yo = (mt + ph) as f32 - o_norm * lane_h;
        if let Some(p) = prev_t {
            fb.line_aa(p, (x, yt), pri, 0.85, 0.0, 0.85, false);
        }
        if let Some(p) = prev_o {
            fb.line_aa(p, (x, yo), sec, 0.85, 0.0, 0.85, false);
        }
        prev_t = Some((x, yt));
        prev_o = Some((x, yo));
    }
}

fn draw_optics_fb(fb: &mut PixelFb, sample: Sample, pal: Palette) {
    fb.fill_bg(color_rgb(pal.panel));
    let rows = saturn_uvis_data::archive();
    let (ml, mr, mt, mb) = (26usize, 26usize, 28usize, 28usize);
    let pw = fb.w.saturating_sub(ml + mr).max(20);
    let ph = fb.h.saturating_sub(mt + mb).max(20);
    let bar_w = (pw / RING_ZONES.len()).saturating_sub(8).max(8);
    for (zi, &(lo, hi, _)) in RING_ZONES.iter().enumerate() {
        let (mut sum, mut cnt) = (0.0f32, 0u32);
        for s in rows {
            if (lo..=hi).contains(&s.radius_m) {
                sum += (s.tau_e5 as f32 / DETECTABLE_TAU_MAX as f32).clamp(0.0, 1.0);
                cnt += 1;
            }
        }
        let mean = if cnt > 0 { sum / cnt as f32 } else { 0.0 };
        let bx = ml + zi * (pw / RING_ZONES.len());
        let bh = (mean * ph as f32).max(4.0) as usize;
        let active = (lo..=hi).contains(&sample.radius_m);
        let rgb = ring_color(pal, mean, active);
        fb.fill_rect_over(bx, mt + ph - bh, bar_w, bh, rgb, 0.86);
    }
}

fn overlay_labels(buf: &mut Buffer, area: Rect, sample: Sample, c: SaturnUvisCtrl) {
    if area.height < 5 || area.width < 24 {
        return;
    }
    let head = match c.view {
        SaturnUvisView::Rings3D => format!(
            " 3D SATURN + UVIS RINGS | DRAG ORBIT | {} ",
            zone_name(sample.radius_m)
        ),
        SaturnUvisView::Trace => " TOP: EUV TRANSPARENCY | BOT: NORMAL OPTICAL DEPTH TAU ".into(),
        SaturnUvisView::Optics => " MEAN OPTICAL DEPTH BY RING STRUCTURE (C..F) ".into(),
    };
    write(buf, row(area, 0), &head, fg(TEAL));
    write(
        buf,
        row(area, area.height - 1),
        " A/D Views  W/S Scrub Radius  F Next Ring Gap  T Lock/Scan ",
        fg(MUTED),
    );
}

fn render_ascii(buf: &mut Buffer, area: Rect, idx: usize, sample: Sample) {
    write(
        buf,
        row(area, 0),
        &format!(
            " CASSINI UVIS ROW {idx}/{ROWS} | R={:.0} km ",
            sample.radius_m as f64 / 1000.0
        ),
        fg(TEAL),
    );
    let rows = saturn_uvis_data::archive();
    let lines = area.height.saturating_sub(2) as usize;
    for ry in 0..lines {
        let si = (ry * ROWS / lines.max(1)).min(ROWS - 1);
        let s = rows[si];
        let tau = (s.tau_e5 as f32 / DETECTABLE_TAU_MAX as f32).clamp(0.0, 1.0);
        let bar = (tau * area.width.saturating_sub(14) as f32) as usize;
        let mark = if si.abs_diff(idx) < ROWS / lines.max(1) {
            ">"
        } else {
            " "
        };
        let line = format!(
            "{mark}{:6.0}km |{}",
            s.radius_m as f64 / 1000.0,
            "#".repeat(bar)
        );
        write(buf, row(area, 1 + ry as u16), &line, fg(MINT));
    }
}

fn draw_rail(buf: &mut Buffer, rail: Rect, sample: Sample, c: SaturnUvisCtrl) {
    write(buf, row(rail, 0), " RING LANDMARKS (CLICK/F)", bold(TEAL));
    write(
        buf,
        row(rail, 1),
        &format!(" TDB {:.1}s", sample.observed_tdb_us as f64 / 1e6),
        fg(AMBER),
    );
    let max_rows = rail.height.saturating_sub(3) as usize;
    for (zi, &(lo, hi, name)) in RING_ZONES.iter().take(max_rows).enumerate() {
        let active = (lo..=hi).contains(&sample.radius_m) || c.zone_idx == zi;
        let mark = if active { ">" } else { " " };
        let line = format!(
            "{mark} {name:<13} {:>3.0}-{:>3.0}Mm",
            lo as f64 / 1e6,
            hi as f64 / 1e6
        );
        write(
            buf,
            row(rail, 2 + zi as u16),
            &line,
            if active { bold(MINT) } else { fg(MUTED) },
        );
    }
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<SaturnClick> {
    if let Some(hit) = pick_header_tab(r, col, row_y) {
        return Some(hit);
    }
    if row_y == r.y + 1 && col >= r.x + r.width.saturating_sub(24) {
        return Some(SaturnClick::ToggleTour);
    }
    pick_rail_click(r, col, row_y)
}

fn pick_header_tab(r: Rect, col: u16, row_y: u16) -> Option<SaturnClick> {
    if row_y != r.y || r.width < 82 {
        return None;
    }
    let rel = col.checked_sub(r.x + 30)?;
    match rel {
        0..=16 => Some(SaturnClick::View(SaturnUvisView::Rings3D)),
        18..=36 => Some(SaturnClick::View(SaturnUvisView::Trace)),
        38..=50 => Some(SaturnClick::View(SaturnUvisView::Optics)),
        _ => None,
    }
}

fn pick_rail_click(r: Rect, col: u16, row_y: u16) -> Option<SaturnClick> {
    if r.width < 76 || col < r.x + r.width.saturating_sub(RAIL_W) {
        return None;
    }
    let rel = row_y.checked_sub(r.y + 4)? as usize;
    (rel < RING_ZONES.len()).then_some(SaturnClick::Zone(rel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::Snapshot, scenes::SceneState, tracking::Tracking};
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_saturn_views_and_ascii() {
        let snaps = BTreeMap::<String, Snapshot>::new();
        for view in [
            SaturnUvisView::Rings3D,
            SaturnUvisView::Trace,
            SaturnUvisView::Optics,
        ] {
            let mut tr = Tracking::default();
            tr.saturn_uvis.view = view;
            let st = SceneState::demo_for_test(&snaps, &tr);
            let mut buf = Buffer::empty(Rect::new(0, 0, 120, 34));
            render(&mut buf, Rect::new(0, 0, 120, 34), &st);
        }
    }
}
