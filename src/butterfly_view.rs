//! HOLOCORE v3 Historical Solar Butterfly & 3D Magnetic Dynamo Observatory:
//! NASA Marshall Sunspot Database (1,907 Carrington rotations, CR 275-2181, 1874-2016)
//! rendered as a 140-year heliographic latitude spectrogram, drag-orbit 3D Magnetic Sun
//! with equatorward-migrating toroidal flux belts, and N/S hemispheric Cycle Lab.

use crate::{
    butterfly_data::{self, BINS, FIRST, MAX_AREA, ROWS},
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, OrthoCam25},
    },
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{ButterflyCtrl, ButterflyView},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{PI, TAU};

const RAIL_W: u16 = 32;
const CYCLES: &[(u16, &str, u16)] = &[
    (280, "C12", 1878),
    (460, "C13", 1890),
    (640, "C14", 1902),
    (800, "C15", 1913),
    (935, "C16", 1923),
    (1070, "C17", 1933),
    (1215, "C18", 1944),
    (1345, "C19", 1954),
    (1485, "C20", 1964),
    (1640, "C21", 1976),
    (1780, "C22", 1986),
    (1910, "C23", 1996),
    (2078, "C24", 2008),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ButterflyClick {
    View(ButterflyView),
    Cycle(usize),
    ToggleTour,
}

fn ctrl(st: &SceneState) -> ButterflyCtrl {
    st.tracking.map(|t| t.butterfly).unwrap_or_default()
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

pub(crate) fn approx_year(cr: u16) -> f32 {
    1874.36 + f32::from(cr.saturating_sub(FIRST)) * (27.2753 / 365.25)
}

fn hemi_totals(areas: &[u16; BINS]) -> (u32, u32) {
    let south: u32 = areas[..25].iter().map(|&v| u32::from(v)).sum();
    let north: u32 = areas[25..].iter().map(|&v| u32::from(v)).sum();
    (north, south)
}

fn heat_rgb(pal: Palette, norm: f32) -> [u8; 3] {
    let idx = ((norm.clamp(0.0, 1.0) * 6.0).round() as usize).min(6);
    color_rgb(pal.heat[idx])
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let cr = c.resolved_cr(st.tick);
    draw_header(buf, r, c);
    draw_subbar(buf, r, cr, c);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, cr, c);
}

fn draw_header(buf: &mut Buffer, r: Rect, c: ButterflyCtrl) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " NASA MARSHALL / SOLAR BUTTERFLY", bold(TEAL));
    if r.width >= 82 {
        let x0 = head.x + 34;
        write(
            buf,
            Rect::new(x0, head.y, 16, 1),
            " BUTTERFLY WING ",
            pill_style(c.view == ButterflyView::Wing),
        );
        write(
            buf,
            Rect::new(x0 + 17, head.y, 17, 1),
            " 3D SOLAR DYNAMO ",
            pill_style(c.view == ButterflyView::Dynamo3D),
        );
        write(
            buf,
            Rect::new(x0 + 35, head.y, 11, 1),
            " CYCLE LAB ",
            pill_style(c.view == ButterflyView::CycleLab),
        );
    }
    if r.width >= 104 {
        right(buf, head, " [HIST] 1874-2016 CR 275-2181 ", bold(MINT));
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, cr: u16, c: ButterflyCtrl) {
    if r.height < 3 {
        return;
    }
    let areas = butterfly_data::areas(cr).unwrap_or([0; BINS]);
    let (north, south) = hemi_totals(&areas);
    let total = north + south;
    let yr = approx_year(cr);
    let txt = format!(
        " CR {cr} (~{yr:.1}) | TOTAL {total} uSH | NORTH {north} | SOUTH {south} | PEAK BIN {} uSH",
        areas.iter().copied().max().unwrap_or(0)
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if total > 2500 { CORAL } else { MINT }),
    );
    if r.width >= 96 {
        let lock = if c.tour_disabled || c.pinned_cr.is_some() {
            "LOCK"
        } else {
            "SCAN"
        };
        right(
            buf,
            row(r, 1),
            &format!(" RGO/USAF/NOAA / {lock} "),
            fg(TEAL),
        );
    }
}

fn draw_body(buf: &mut Buffer, r: Rect, st: &SceneState, cr: u16, c: ButterflyCtrl) {
    let body = Rect::new(r.x, r.y + 2, r.width, r.height - 2);
    let show_rail = body.width >= 74;
    let main_w = if show_rail {
        body.width.saturating_sub(RAIL_W)
    } else {
        body.width
    };
    let main_r = Rect::new(body.x, body.y, main_w, body.height);
    if st.ascii || st.reduced_color {
        render_ascii(buf, main_r, cr, c);
    } else {
        render_visual(buf, main_r, st, cr, c);
    }
    if show_rail {
        let rail = Rect::new(body.x + main_w, body.y, RAIL_W, body.height);
        draw_rail(buf, rail, cr, c);
    }
}

fn render_visual(buf: &mut Buffer, area: Rect, st: &SceneState, cr: u16, c: ButterflyCtrl) {
    let pal = theme::pal();
    let sig = holo::sig_hash(&[
        0x4255_5454_464C,
        c.view as u64,
        u64::from(cr),
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, 60),
        u64::from(holo::palette_hash(pal)),
    ]);
    if kitty::render_panel(area, sig, |fb| draw_scene_fb(fb, st, cr, c, pal)) {
        holo::register_rect(area);
        overlay_labels(buf, area, cr, c);
        return;
    }
    render_ascii(buf, area, cr, c);
}

fn draw_scene_fb(fb: &mut PixelFb, st: &SceneState, cr: u16, c: ButterflyCtrl, pal: Palette) {
    match c.view {
        ButterflyView::Wing => draw_wing_fb(fb, cr, pal),
        ButterflyView::Dynamo3D => draw_dynamo_3d(fb, st, cr, pal),
        ButterflyView::CycleLab => draw_cycle_lab_fb(fb, cr, pal),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn draw_wing_fb(fb: &mut PixelFb, cr: u16, pal: Palette) {
    let key = BackdropKey {
        tag: 433,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: holo::palette_hash(pal),
        params: 1,
    };
    cache::get_or_render(fb, key, false, |dst| paint_wing_backdrop(dst, pal));
    let (ml, mr, mt, mb) = (22usize, 22usize, 24usize, 28usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    let frac = f32::from(cr.saturating_sub(FIRST)) / (ROWS.saturating_sub(1).max(1) as f32);
    let cx = ml as f32 + frac * (pw as f32 - 1.0);
    let bright = color_rgb(pal.text);
    let warn = color_rgb(pal.warn);
    fb.line_aa(
        (cx, mt as f32),
        (cx, (mt + ph) as f32),
        warn,
        0.9,
        3.0,
        0.92,
        true,
    );
    let areas = butterfly_data::areas(cr).unwrap_or([0; BINS]);
    for (bin, &val) in areas.iter().enumerate() {
        if val == 0 {
            continue;
        }
        let y = mt as f32 + (1.0 - (bin as f32 + 0.5) / BINS as f32) * ph as f32;
        let r = 1.6 + (f32::from(val) / f32::from(MAX_AREA)).sqrt() * 4.5;
        fb.dot_glow(cx, y, bright, r * 0.65, r * 1.9, 0.88, true);
    }
}

fn paint_wing_backdrop(fb: &mut PixelFb, pal: Palette) {
    fb.fill_bg(color_rgb(pal.panel));
    let (ml, mr, mt, mb) = (22usize, 22usize, 24usize, 28usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    let grid = color_rgb(pal.grid);
    let eq_y = (mt + ph / 2) as f32;
    fb.line_aa(
        (ml as f32, eq_y),
        ((ml + pw) as f32, eq_y),
        grid,
        0.7,
        0.0,
        0.65,
        false,
    );
    for &(ccr, _, _) in CYCLES {
        let fx = f32::from(ccr.saturating_sub(FIRST)) / (ROWS as f32);
        let x = ml as f32 + fx * pw as f32;
        fb.line_aa(
            (x, mt as f32),
            (x, (mt + ph) as f32),
            grid,
            0.5,
            0.0,
            0.35,
            false,
        );
    }
    paint_butterfly_cells(fb, (ml, mt, pw, ph), pal);
}

fn paint_butterfly_cells(fb: &mut PixelFb, rect: (usize, usize, usize, usize), pal: Palette) {
    let (ml, mt, pw, ph) = rect;
    for px in 0..pw {
        let r0 = px * ROWS / pw;
        let r1 = ((px + 1) * ROWS / pw).max(r0 + 1).min(ROWS);
        for py in 0..ph {
            let bin = BINS.saturating_sub(1).saturating_sub(py * BINS / ph.max(1));
            let mut peak = 0u16;
            for r in r0..r1 {
                if let Some(v) = butterfly_data::area_at(FIRST + r as u16, bin) {
                    peak = peak.max(v);
                }
            }
            if peak > 0 {
                let norm = (f32::from(peak) + 1.0).ln() / (f32::from(MAX_AREA) + 1.0).ln();
                let rgb = heat_rgb(pal, norm);
                fb.blend_over(ml + px, mt + py, rgb, 0.30 + norm * 0.70);
            }
        }
    }
}

fn draw_dynamo_3d(fb: &mut PixelFb, st: &SceneState, cr: u16, pal: Palette) {
    let bg = color_rgb(pal.panel);
    let cx = fb.w as f32 * 0.5;
    let cy = fb.h as f32 * 0.52;
    let rad = (fb.w.min(fb.h) as f32 * 0.32).max(24.0);
    let yaw = st.camera.yaw_off + (st.tick as f32) * 0.012;
    let pitch = (st.camera.pitch_off + 0.24).clamp(-0.9, 0.9);
    let cam = OrthoCam25::new(yaw, pitch, cx, cy, rad, 4.2);
    draw_solar_disc_and_corona(fb, (cx, cy, rad), pal, bg);
    draw_poloidal_loops(fb, &cam, pal);
    draw_toroidal_flux_belts(fb, &cam, cr, st.tick, pal);
}

fn draw_solar_disc_and_corona(fb: &mut PixelFb, geom: (f32, f32, f32), pal: Palette, bg: [u8; 3]) {
    let (cx, cy, rad) = geom;
    let corona = color_rgb(pal.warn);
    let core = color_rgb(pal.primary);
    let rim = color_rgb(pal.text);
    fb.dot_glow(cx, cy, corona, rad * 0.95, rad * 0.45, 0.38, true);
    let y0 = (cy - rad).max(0.0) as usize;
    let y1 = (cy + rad).min(fb.h.saturating_sub(1) as f32) as usize;
    let x0 = (cx - rad).max(0.0) as usize;
    let x1 = (cx + rad).min(fb.w.saturating_sub(1) as f32) as usize;
    for py in y0..=y1 {
        let dy = (py as f32 - cy) / rad;
        for px in x0..=x1 {
            let dx = (px as f32 - cx) / rad;
            let r2 = dx * dx + dy * dy;
            if r2 > 1.0 {
                continue;
            }
            let nz = (1.0 - r2).sqrt();
            let fres = (1.0 - nz).powi(3);
            let limb = 0.12 + 0.58 * nz;
            let rgb = stage25d::lerp_rgb(bg, stage25d::lerp_rgb(core, rim, fres * 0.85), limb);
            fb.blend_over(px, py, rgb, 0.96);
        }
    }
    fb.ring_aa(cx, cy, rad, rim, 1.0, 4.5, 0.65, true);
}

fn draw_poloidal_loops(fb: &mut PixelFb, cam: &OrthoCam25, pal: Palette) {
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    for k in 0..10 {
        let phi = (k as f32) * TAU / 10.0;
        let mut prev: Option<((f32, f32), f32)> = None;
        for s in 0..=32 {
            let lat = -PI * 0.48 + (s as f32 / 32.0) * PI * 0.96;
            let l_rad = 1.04 + 0.52 * lat.cos().powi(2);
            let (pt, dz, _) = cam.project((
                l_rad * lat.cos() * phi.cos(),
                l_rad * lat.sin(),
                l_rad * lat.cos() * phi.sin(),
            ));
            if let Some((q, _)) = prev {
                let alpha = if dz > -0.15 { 0.48 } else { 0.14 };
                let rgb = if k % 2 == 0 { sec } else { warn };
                fb.line_aa(q, pt, rgb, 0.75, 1.8, alpha, true);
            }
            prev = Some((pt, dz));
        }
    }
}

fn draw_toroidal_flux_belts(fb: &mut PixelFb, cam: &OrthoCam25, cr: u16, tick: u64, pal: Palette) {
    let areas = butterfly_data::areas(cr).unwrap_or([0; BINS]);
    let phase = (tick as f32) * 0.04;
    let eq_r = 1.03f32;
    draw_flux_ring(fb, cam, (eq_r, 0.0), 0.15, phase, color_rgb(pal.grid));
    for (bin, &val) in areas.iter().enumerate() {
        if val < 10 {
            continue;
        }
        let sin_lat = (butterfly_data::sine_edge(bin) + butterfly_data::sine_edge(bin + 1)) * 0.5;
        let cos_lat = (1.0 - sin_lat * sin_lat).max(0.0).sqrt();
        let norm = (f32::from(val) + 1.0).ln() / (f32::from(MAX_AREA) + 1.0).ln();
        let rgb = if norm > 0.55 {
            color_rgb(pal.text)
        } else {
            heat_rgb(pal, norm)
        };
        let r = 1.05 + norm * 0.08;
        draw_flux_ring(fb, cam, (r * cos_lat, r * sin_lat), norm, phase, rgb);
    }
}

fn draw_flux_ring(
    fb: &mut PixelFb,
    cam: &OrthoCam25,
    ry: (f32, f32),
    norm: f32,
    phase: f32,
    rgb: [u8; 3],
) {
    let (rr, yy) = ry;
    let mut prev: Option<((f32, f32), f32)> = None;
    for s in 0..=48 {
        let a = (s as f32 / 48.0) * TAU;
        let (pt, dz, _) = cam.project((rr * a.cos(), yy, rr * a.sin()));
        if let Some((q, _)) = prev
            && dz > -0.20
        {
            let alpha = ((0.55 + norm * 0.45) * (0.50 + 0.50 * dz.max(0.0))).min(1.0);
            fb.line_aa(q, pt, rgb, 1.1 + norm * 1.1, 3.2, alpha, true);
        }
        if s % 6 == 0 && dz > 0.15 && norm > 0.25 && (a + phase).sin() > 0.20 {
            fb.dot_glow(pt.0, pt.1, rgb, 2.2 + norm * 3.5, 7.0, 0.96, true);
        }
        prev = Some((pt, dz));
    }
}

fn draw_cycle_lab_fb(fb: &mut PixelFb, cr: u16, pal: Palette) {
    let key = BackdropKey {
        tag: 433,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: holo::palette_hash(pal),
        params: 2,
    };
    cache::get_or_render(fb, key, false, |dst| paint_cycle_backdrop(dst, pal));
    let (ml, mr, mt, mb) = (22usize, 22usize, 24usize, 26usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    let frac = f32::from(cr.saturating_sub(FIRST)) / (ROWS.saturating_sub(1).max(1) as f32);
    let cx = ml as f32 + frac * (pw as f32 - 1.0);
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

fn paint_cycle_backdrop(fb: &mut PixelFb, pal: Palette) {
    fb.fill_bg(color_rgb(pal.panel));
    let (ml, mr, mt, mb) = (22usize, 22usize, 24usize, 26usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    let mid = mt as f32 + ph as f32 * 0.5;
    let half = ph as f32 * 0.45;
    fb.line_aa(
        (ml as f32, mid),
        ((ml + pw) as f32, mid),
        color_rgb(pal.grid),
        0.8,
        0.0,
        0.75,
        false,
    );
    let n_rgb = color_rgb(pal.primary);
    let s_rgb = color_rgb(pal.secondary);
    for px in 0..pw {
        let cr = FIRST + ((px * ROWS) / pw) as u16;
        let areas = butterfly_data::areas(cr).unwrap_or([0; BINS]);
        let (n, s) = hemi_totals(&areas);
        let nh = (n as f32 / 5500.0).min(1.0) * half;
        let sh = (s as f32 / 5500.0).min(1.0) * half;
        let x = (ml + px) as f32;
        fb.line_aa((x, mid), (x, mid - nh), n_rgb, 0.7, 0.0, 0.80, false);
        fb.line_aa((x, mid), (x, mid + sh), s_rgb, 0.7, 0.0, 0.80, false);
    }
}

fn overlay_labels(buf: &mut Buffer, area: Rect, cr: u16, c: ButterflyCtrl) {
    if area.height < 5 || area.width < 24 {
        return;
    }
    let tag = match c.view {
        ButterflyView::Wing => format!(" +50N .. EQ .. -50S | CR {cr} ({:.1}) ", approx_year(cr)),
        ButterflyView::Dynamo3D => format!(" 3D MAGNETIC DYNAMO | DRAG ORBIT | CR {cr} "),
        ButterflyView::CycleLab => " HEMISPHERIC AREA (NORTH UP / SOUTH DOWN) ".into(),
    };
    write(buf, row(area, 0), &tag, fg(TEAL));
    write(
        buf,
        row(area, area.height - 1),
        " A/D Views  W/S Scrub CR  F Next Cycle  T Lock/Scan ",
        fg(MUTED),
    );
}

fn render_ascii(buf: &mut Buffer, area: Rect, cr: u16, c: ButterflyCtrl) {
    overlay_labels(buf, area, cr, c);
    let areas = butterfly_data::areas(cr).unwrap_or([0; BINS]);
    let rows = area.height.saturating_sub(3) as usize;
    for ry in 0..rows {
        let bin = BINS
            .saturating_sub(1)
            .saturating_sub(ry * BINS / rows.max(1));
        let v = areas[bin];
        let bar = ((usize::from(v) * area.width.saturating_sub(12) as usize)
            / usize::from(MAX_AREA))
        .min(area.width.saturating_sub(12) as usize);
        let lat = butterfly_data::latitude_bounds(bin).map_or(0.0, |(a, b)| (a + b) * 0.5);
        let line = format!("{lat:+5.0}d |{}", "#".repeat(bar));
        write(buf, row(area, 1 + ry as u16), &line, fg(MINT));
    }
}

fn draw_rail(buf: &mut Buffer, rail: Rect, cr: u16, c: ButterflyCtrl) {
    let areas = butterfly_data::areas(cr).unwrap_or([0; BINS]);
    let (north, south) = hemi_totals(&areas);
    let total = (north + south).max(1);
    let n_pct = (north * 100) / total;
    write(buf, row(rail, 0), " SOLAR CYCLES (CLICK/F)", bold(TEAL));
    write(
        buf,
        row(rail, 1),
        &format!(" N {n_pct:3}% | S {:3}% | CR {cr}", 100 - n_pct),
        fg(AMBER),
    );
    let max_rows = rail.height.saturating_sub(3) as usize;
    for (idx, &(ccr, name, yr)) in CYCLES.iter().take(max_rows).enumerate() {
        let active = cr.abs_diff(ccr) < 70 || c.cycle_idx == idx;
        let marker = if active { ">" } else { " " };
        let line = format!("{marker} {name}  {yr}  CR {ccr:<4}");
        write(
            buf,
            row(rail, 2 + idx as u16),
            &line,
            if active { bold(MINT) } else { fg(MUTED) },
        );
    }
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ButterflyClick> {
    if let Some(hit) = pick_header_tab(r, col, row_y) {
        return Some(hit);
    }
    if row_y == r.y + 1 && col >= r.x + r.width.saturating_sub(24) {
        return Some(ButterflyClick::ToggleTour);
    }
    pick_rail_click(r, col, row_y)
}

fn pick_header_tab(r: Rect, col: u16, row_y: u16) -> Option<ButterflyClick> {
    if row_y != r.y || r.width < 82 {
        return None;
    }
    let rel = col.checked_sub(r.x + 34)?;
    match rel {
        0..=15 => Some(ButterflyClick::View(ButterflyView::Wing)),
        17..=33 => Some(ButterflyClick::View(ButterflyView::Dynamo3D)),
        35..=45 => Some(ButterflyClick::View(ButterflyView::CycleLab)),
        _ => None,
    }
}

fn pick_rail_click(r: Rect, col: u16, row_y: u16) -> Option<ButterflyClick> {
    if r.width < 74 || col < r.x + r.width.saturating_sub(RAIL_W) {
        return None;
    }
    let rel = row_y.checked_sub(r.y + 4)? as usize;
    (rel < CYCLES.len()).then_some(ButterflyClick::Cycle(rel))
}

pub(crate) fn cycle_start_cr(idx: usize) -> u16 {
    CYCLES[idx % CYCLES.len()].0
}

pub(crate) fn cycle_count() -> usize {
    CYCLES.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::Snapshot, scenes::SceneState, tracking::Tracking};
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_views_and_ascii_cleanly() {
        let snaps = BTreeMap::<String, Snapshot>::new();
        for view in [
            ButterflyView::Wing,
            ButterflyView::Dynamo3D,
            ButterflyView::CycleLab,
        ] {
            let mut tr = Tracking::default();
            tr.butterfly.view = view;
            let st = SceneState::demo_for_test(&snaps, &tr);
            let mut buf = Buffer::empty(Rect::new(0, 0, 120, 34));
            render(&mut buf, Rect::new(0, 0, 120, 34), &st);
        }
        let tr = Tracking::default();
        let mut st = SceneState::demo_for_test(&snaps, &tr);
        st.ascii = true;
        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 22));
        render(&mut buf, Rect::new(0, 0, 80, 22), &st);
    }
}
