//! HOLOCORE v3 NASA Mars Global Surveyor MOLA 3D Relief Observatory:
//! interactive drag-orbit Z-buffered 3D planetary relief slab (`Olympus Mons`, `Hebes Chasma`)
//! shaded purely from `theme::pal()` with Lambertian lighting, iso-elevation contours,
//! live laser transect slicing, top-down hillshade map, and orthogonal E-W / N-S cross-sections.
use crate::{
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, OrthoCam25},
    },
    mola_data::{self, Site},
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{MarsCtrl, MarsView},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::TAU;

const RAIL_W: u16 = 34;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MarsClick {
    View(MarsView),
    Landmark(usize),
    CycleSiteMode,
    ToggleTour,
}

fn mars_ctrl(st: &SceneState) -> MarsCtrl {
    st.tracking.map(|t| t.mars).unwrap_or_default()
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let ctrl = mars_ctrl(st);
    let sites = mola_data::sites();
    let site = &sites[ctrl.site_idx % sites.len()];
    let (cur_r, cur_c) = ctrl.resolved_rc(site.rows, site.cols, st.tick);
    draw_header(buf, r, ctrl);
    draw_subbar(buf, r, site, (cur_r, cur_c), ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, site, (cur_r, cur_c), ctrl);
}

fn draw_header(buf: &mut Buffer, r: Rect, ctrl: MarsCtrl) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " NASA MOLA / MARS RELIEF", bold(TEAL));
    if r.width >= 76 {
        let x0 = head.x + 26;
        write(
            buf,
            Rect::new(x0, head.y, 11, 1),
            " 3D RELIEF ",
            pill_style(ctrl.view == MarsView::Relief3D),
        );
        write(
            buf,
            Rect::new(x0 + 12, head.y, 14, 1),
            " TOPO CONTOUR ",
            pill_style(ctrl.view == MarsView::TopoContour),
        );
        write(
            buf,
            Rect::new(x0 + 27, head.y, 14, 1),
            " TRANSECT LAB ",
            pill_style(ctrl.view == MarsView::TransectLab),
        );
    }
    let badge = if ctrl.coverage {
        " [MOLA] SHOT DENSITY "
    } else {
        " [PDS] MOLA 16 PPD "
    };
    if r.width >= 96 {
        right(
            buf,
            head,
            badge,
            bold(if ctrl.coverage { AMBER } else { MINT }),
        );
    } else if r.height > 1 {
        write(buf, row(r, 1), badge, bold(MINT));
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, site: &Site, rc: (usize, usize), ctrl: MarsCtrl) {
    if r.height < 3 {
        return;
    }
    let cell = site.get(rc.0, rc.1).unwrap();
    let (lat, lon) = site.lat_lon(rc.0, rc.1);
    let slope = site.slope_deg(rc.0, rc.1);
    let left = format!(
        " {} | {:.2}N {:.2}E | ELEV {:+} m ({:+.2} km) | SLOPE {:.1}deg | SHOTS {}",
        site.name,
        lat,
        lon,
        cell.metres,
        f64::from(cell.metres) / 1000.0,
        slope,
        cell.observations
    );
    write(
        buf,
        row(r, 1),
        &left,
        bold(if cell.metres > 10_000 { CORAL } else { MINT }),
    );
    if r.width >= 96 {
        let lock = if ctrl.tour_disabled || ctrl.pinned_row.is_some() {
            "LOCK"
        } else {
            "SCAN"
        };
        let mode = if ctrl.coverage { "SHOTS" } else { "HYPSO" };
        right(buf, row(r, 1), &format!(" {mode} / {lock} "), fg(TEAL));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    site: &Site,
    rc: (usize, usize),
    ctrl: MarsCtrl,
) {
    let wide = r.width >= 100 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, site, rc, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_geodesy_rail(buf, rail, site, rc, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 92 {
        " A/D View / W/S Transect / F Site-Coverage / T Scan-Lock / Drag 3D Orbit / +/- Zoom | MOLA"
    } else {
        " A/D View / W/S Slice / F Site / T Lock"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_geodesy_rail(buf: &mut Buffer, r: Rect, site: &Site, rc: (usize, usize), ctrl: MarsCtrl) {
    let cell = site.get(rc.0, rc.1).unwrap();
    let (lat, lon) = site.lat_lon(rc.0, rc.1);
    let slope = site.slope_deg(rc.0, rc.1);
    write(buf, row(r, 0), " PLANETARY GEODESY DOSSIER", bold(TEAL));
    write(
        buf,
        row(r, 1),
        &format!(" SITE   {}", site.name),
        bold(MINT),
    );
    write(
        buf,
        row(r, 2),
        &format!(" COORD  {:.2}N  {:.2}E", lat, lon),
        fg(TEAL),
    );
    write(
        buf,
        row(r, 3),
        &format!(
            " ELEV   {:+} m ({:+.2} km)",
            cell.metres,
            f64::from(cell.metres) / 1000.0
        ),
        bold(if cell.metres >= 0 { AMBER } else { TEAL }),
    );
    write(buf, row(r, 4), &format!(" SLOPE  {slope:.2} deg"), fg(MINT));
    let shot_str = if cell.observations == 0 {
        " SHOTS  0 (INTERPOLATED)".into()
    } else {
        format!(" SHOTS  {} MOLA LASER HITS", cell.observations)
    };
    write(
        buf,
        row(r, 5),
        &shot_str,
        fg(if cell.observations == 0 { CORAL } else { TEAL }),
    );
    write(buf, row(r, 7), " SITE METRICS (AREOID DATUM)", bold(TEAL));
    write(
        buf,
        row(r, 8),
        &format!(" PEAK   {:+} m | LOW {:+} m", site.max_m, site.min_m),
        fg(AMBER),
    );
    let relief_km = f64::from(i32::from(site.max_m) - i32::from(site.min_m)) / 1000.0;
    write(
        buf,
        row(r, 9),
        &format!(" RELIEF {relief_km:.2} km | {}x{} px", site.cols, site.rows),
        fg(MINT),
    );
    write(
        buf,
        row(r, 10),
        &format!(
            " INTERP {} / {} cells",
            site.interpolated_cells(),
            site.rows * site.cols
        ),
        fg(MUTED),
    );
    write(buf, row(r, 12), " LANDMARKS (CLICK TO JUMP)", bold(TEAL));
    draw_landmarks_rail(buf, r, site, rc);
    let foot_y = r.height.saturating_sub(1);
    if foot_y > 16 {
        let mode = if ctrl.tour_disabled || ctrl.pinned_row.is_some() {
            " MODE   LOCKED (T) | F SITE"
        } else {
            " MODE   SCAN (T LOCK) | F SITE"
        };
        write(buf, row(r, foot_y), mode, fg(TEAL));
    }
}

fn draw_landmarks_rail(buf: &mut Buffer, r: Rect, site: &Site, rc: (usize, usize)) {
    for (i, lm) in site.landmarks.iter().enumerate() {
        let y = 13 + i as u16;
        if y + 2 >= r.height {
            break;
        }
        let lm_elev = site.get(lm.row, lm.col).map_or(0, |c| c.metres);
        let active = rc.0.abs_diff(lm.row) <= 4 && rc.1.abs_diff(lm.col) <= 4;
        let mark = if active { ">" } else { " " };
        let line = format!(" {mark}{:<18} {:+6}m", lm.name, lm_elev);
        write(
            buf,
            row(r, y),
            &line,
            if active { theme::selected() } else { fg(MINT) },
        );
    }
}

fn pick_header_pill(col: u16, row_y: u16, r: Rect) -> Option<MarsClick> {
    if row_y != r.y || r.width < 76 {
        return None;
    }
    let x0 = r.x + 26;
    if (x0..x0 + 11).contains(&col) {
        Some(MarsClick::View(MarsView::Relief3D))
    } else if (x0 + 12..x0 + 26).contains(&col) {
        Some(MarsClick::View(MarsView::TopoContour))
    } else if (x0 + 27..x0 + 41).contains(&col) {
        Some(MarsClick::View(MarsView::TransectLab))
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

pub(crate) fn pick_click(col: u16, row_y: u16, r: Rect) -> Option<MarsClick> {
    if let Some(hit) = pick_header_pill(col, row_y, r) {
        return Some(hit);
    }
    let (rel, rail_h) = rail_rel_row(col, row_y, r)?;
    if rel == 0 || rel == 1 {
        return Some(MarsClick::CycleSiteMode);
    }
    if rel + 1 == rail_h {
        return Some(MarsClick::ToggleTour);
    }
    if (13..17).contains(&rel) {
        return Some(MarsClick::Landmark((rel - 13) as usize));
    }
    None
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    site: &Site,
    rc: (usize, usize),
    ctrl: MarsCtrl,
) {
    let pal = theme::pal();
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let sig = holo::sig_hash(&[
        0x4D4F_4C41_5633,
        ctrl.view as u64,
        ctrl.site_idx as u64,
        u64::from(ctrl.coverage),
        rc.0 as u64,
        rc.1 as u64,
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
            draw_gpu_canvas(fb, &pal, st, site, rc, ctrl, pulse_tick);
        })
    {
        holo::register_rect(area);
        overlay_labels(buf, area, st, site, rc, ctrl);
        return;
    }
    render_text_fallback(buf, area, st, site, rc);
}

fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    site: &Site,
    rc: (usize, usize),
    ctrl: MarsCtrl,
    pulse_tick: u64,
) {
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * TAU).sin();
    match ctrl.view {
        MarsView::Relief3D => draw_relief_3d(fb, pal, st, site, rc, ctrl, pulse),
        MarsView::TopoContour => draw_topo_contour(fb, pal, site, rc, ctrl, pulse),
        MarsView::TransectLab => draw_transect_lab(fb, pal, site, rc, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

/// Pure palette-harmonized hypsometry / shot-coverage shader (ZERO hardcoded RGB).
fn cell_tone(site: &Site, row: usize, col: usize, pal: &Palette, coverage: bool) -> [u8; 3] {
    let c = site.get(row, col).unwrap();
    let (night, edge, sec, pri, warn, alert, hi) = (
        color_rgb(pal.night_bg),
        color_rgb(pal.edge),
        color_rgb(pal.secondary),
        color_rgb(pal.primary),
        color_rgb(pal.warn),
        color_rgb(pal.alert),
        color_rgb(pal.kernel),
    );
    let shade = lambert_shade(site, row, col);
    let base = if coverage {
        if c.observations == 0 {
            alert
        } else {
            let k = (f32::from(c.observations).ln_1p() / 4.8).clamp(0.0, 1.0);
            stage25d::lerp_rgb(stage25d::lerp_rgb(night, edge, 0.45), pri, k)
        }
    } else {
        let span = ((i32::from(site.max_m) - i32::from(site.min_m)) as f32).max(1000.0);
        let t = ((f32::from(c.metres) - f32::from(site.min_m)) / span).clamp(0.0, 1.0);
        let band = if t < 0.35 {
            stage25d::lerp_rgb(stage25d::lerp_rgb(night, edge, 0.5), sec, t / 0.35)
        } else if t < 0.72 {
            stage25d::lerp_rgb(sec, pri, (t - 0.35) / 0.37)
        } else if t < 0.92 {
            stage25d::lerp_rgb(pri, warn, (t - 0.72) / 0.20)
        } else {
            stage25d::lerp_rgb(warn, hi, (t - 0.92) / 0.08)
        };
        // Subtle glowing iso-elevation contour lines every 2000m (Olympus) or 1000m (Hebes)
        let step = if site.max_m > 10_000 { 2000 } else { 1000 };
        let rem = c.metres.rem_euclid(step);
        if rem < 110 || rem > step - 110 {
            stage25d::lerp_rgb(band, hi, 0.28)
        } else {
            band
        }
    };
    stage25d::scale_rgb(base, shade)
}

fn lambert_shade(site: &Site, row: usize, col: usize) -> f32 {
    let h_at = |r: usize, c: usize| f32::from(site.get(r, c).unwrap().metres);
    let dx = h_at(row, (col + 1).min(site.cols - 1)) - h_at(row, col.saturating_sub(1));
    let dy = h_at((row + 1).min(site.rows - 1), col) - h_at(row.saturating_sub(1), col);
    let nx = -dx / 1800.0;
    let ny = -dy / 1800.0;
    let nz = 1.0;
    let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
    let dot = (nx * 0.55 + ny * -0.45 + nz * 0.72) * inv;
    (0.32 + 0.85 * dot.max(0.0)).clamp(0.28, 1.18)
}

fn relief_cam(st: &SceneState, ctrl: MarsCtrl, w: f32, h: f32) -> OrthoCam25 {
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 2.0);
    let scale = (w.min(h * 1.15) * 0.375 * zoom).max(24.0);
    let yaw = 0.44 + st.camera.yaw_off;
    let pitch = (0.56 + st.camera.pitch_off * 0.6).clamp(0.18, 1.32);
    OrthoCam25::new(yaw, pitch, w * 0.50, h * 0.34, scale, 4.4)
}

fn relief_world(site: &Site, r: usize, c: usize, metres: f32) -> (f32, f32, f32) {
    let span = ((i32::from(site.max_m) - i32::from(site.min_m)) as f32).max(2000.0);
    let max_dim = site.rows.max(site.cols) as f32;
    let wx = ((c as f32 - (site.cols - 1) as f32 * 0.5) / max_dim) * 1.95;
    let wz = ((r as f32 - (site.rows - 1) as f32 * 0.5) / max_dim) * 1.95;
    let wy = ((metres - f32::from(site.min_m)) / span) * 0.62 - 0.14;
    (wx, wy, wz)
}

fn barycentric(vs: [(f32, f32); 3], p: (f32, f32)) -> Option<[f32; 3]> {
    let (a, b, c) = (vs[0], vs[1], vs[2]);
    let det = (b.1 - c.1) * (a.0 - c.0) + (c.0 - b.0) * (a.1 - c.1);
    if det.abs() < 1e-4 {
        return None;
    }
    let u = ((b.1 - c.1) * (p.0 - c.0) + (c.0 - b.0) * (p.1 - c.1)) / det;
    let v = ((c.1 - a.1) * (p.0 - c.0) + (a.0 - c.0) * (p.1 - c.1)) / det;
    let w = 1.0 - u - v;
    (u >= -0.032 && v >= -0.032 && w >= -0.032).then_some([u, v, w])
}

fn raster_tri(fb: &mut PixelFb, pts: [(f32, f32); 3], depths: [f32; 3], ink: [u8; 3]) {
    let x0 = pts
        .iter()
        .map(|p| p.0)
        .fold(f32::INFINITY, f32::min)
        .floor()
        .max(0.0) as usize;
    let x1 = (pts
        .iter()
        .map(|p| p.0)
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil() as usize)
        .min(fb.w);
    let y0 = pts
        .iter()
        .map(|p| p.1)
        .fold(f32::INFINITY, f32::min)
        .floor()
        .max(0.0) as usize;
    let y1 = (pts
        .iter()
        .map(|p| p.1)
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil() as usize)
        .min(fb.h);
    for y in (y0..y1).step_by(2) {
        for x in (x0..x1).step_by(2) {
            if let Some([u, v, w]) = barycentric(pts, (x as f32 + 1.0, y as f32 + 1.0))
                && fb.z_update(x, y, u * depths[0] + v * depths[1] + w * depths[2])
            {
                fb.blend_block_u8(x, y, 2, ink, 255);
            }
        }
    }
}

fn draw_relief_slab_static(
    fb: &mut PixelFb,
    pal: &Palette,
    cam: &OrthoCam25,
    site: &Site,
    coverage: bool,
) {
    let edge = color_rgb(pal.secondary);
    let base_y = -0.14_f32;
    let foot_y = -0.30_f32;
    let corners = [
        (0, 0),
        (0, site.cols - 1),
        (site.rows - 1, site.cols - 1),
        (site.rows - 1, 0),
    ];
    let top_q = corners.map(|(r, c)| {
        let (wx, _, wz) = relief_world(site, r, c, f32::from(site.min_m));
        cam.project((wx, base_y, wz)).0
    });
    let bot_q = corners.map(|(r, c)| {
        let (wx, _, wz) = relief_world(site, r, c, f32::from(site.min_m));
        cam.project((wx, foot_y, wz)).0
    });
    stage25d::fill_scan_quad(fb, [top_q[2], top_q[3], bot_q[3], bot_q[2]], edge, 58);
    stage25d::fill_scan_quad(fb, [top_q[1], top_q[2], bot_q[2], bot_q[1]], edge, 38);
    for i in 0..4 {
        fb.line_aa(top_q[i], top_q[(i + 1) % 4], edge, 0.7, 1.2, 0.65, true);
        fb.line_aa(bot_q[i], bot_q[(i + 1) % 4], edge, 0.55, 0.0, 0.40, false);
        fb.line_aa(top_q[i], bot_q[i], edge, 0.60, 0.0, 0.52, false);
    }
    fb.clear_zbuf();
    let stride = if site.rows > 150 { 3 } else { 2 };
    for r in (0..site.rows - stride).step_by(stride) {
        for c in (0..site.cols - stride).step_by(stride) {
            let p00 = proj_cell(cam, site, r, c);
            let p01 = proj_cell(cam, site, r, c + stride);
            let p10 = proj_cell(cam, site, r + stride, c);
            let p11 = proj_cell(cam, site, r + stride, c + stride);
            let ink_a = cell_tone(site, r, c, pal, coverage);
            let ink_b = cell_tone(site, r + stride, c + stride, pal, coverage);
            raster_tri(fb, [p00.0, p01.0, p11.0], [p00.1, p01.1, p11.1], ink_a);
            raster_tri(fb, [p00.0, p11.0, p10.0], [p00.1, p11.1, p10.1], ink_b);
        }
    }
    draw_slab_skirts(fb, pal, cam, site, stride, foot_y);
}

fn draw_slab_skirts(
    fb: &mut PixelFb,
    pal: &Palette,
    cam: &OrthoCam25,
    site: &Site,
    stride: usize,
    foot_y: f32,
) {
    let night = color_rgb(pal.night_bg);
    let edge = color_rgb(pal.secondary);
    let south_ink = stage25d::lerp_rgb(night, edge, 0.30);
    let east_ink = stage25d::lerp_rgb(night, edge, 0.18);
    let r_end = ((site.rows - 1) / stride) * stride;
    let c_end = ((site.cols - 1) / stride) * stride;
    for c in (0..c_end).step_by(stride) {
        draw_skirt_quad(
            fb,
            cam,
            site,
            (r_end, c),
            (r_end, c + stride),
            foot_y,
            south_ink,
        );
        draw_skirt_quad(fb, cam, site, (0, c + stride), (0, c), foot_y, east_ink);
    }
    for r in (0..r_end).step_by(stride) {
        draw_skirt_quad(
            fb,
            cam,
            site,
            (r, c_end),
            (r + stride, c_end),
            foot_y,
            east_ink,
        );
        draw_skirt_quad(fb, cam, site, (r + stride, 0), (r, 0), foot_y, south_ink);
    }
}

fn draw_skirt_quad(
    fb: &mut PixelFb,
    cam: &OrthoCam25,
    site: &Site,
    a_rc: (usize, usize),
    b_rc: (usize, usize),
    foot_y: f32,
    ink: [u8; 3],
) {
    let t0 = proj_cell(cam, site, a_rc.0, a_rc.1);
    let t1 = proj_cell(cam, site, b_rc.0, b_rc.1);
    let (wa_x, _, wa_z) = relief_world(site, a_rc.0, a_rc.1, f32::from(site.min_m));
    let (wb_x, _, wb_z) = relief_world(site, b_rc.0, b_rc.1, f32::from(site.min_m));
    let (b0_p, b0_d, _) = cam.project((wa_x, foot_y, wa_z));
    let (b1_p, b1_d, _) = cam.project((wb_x, foot_y, wb_z));
    raster_tri(fb, [t0.0, t1.0, b1_p], [t0.1, t1.1, b1_d], ink);
    raster_tri(fb, [t0.0, b1_p, b0_p], [t0.1, b1_d, b0_d], ink);
}

fn proj_cell(cam: &OrthoCam25, site: &Site, r: usize, c: usize) -> ((f32, f32), f32) {
    let m = f32::from(site.get(r, c).unwrap().metres);
    let (pt, depth, _) = cam.project(relief_world(site, r, c, m));
    (pt, depth)
}

fn draw_relief_3d(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    site: &Site,
    rc: (usize, usize),
    ctrl: MarsCtrl,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let cam = relief_cam(st, ctrl, w, h);
    let key = BackdropKey {
        tag: 430,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            1,
            ctrl.site_idx as u64,
            u64::from(ctrl.coverage),
            ctrl.zoom_step as u64,
            u64::from(st.camera.yaw_off.to_bits()),
            u64::from(st.camera.pitch_off.to_bits()),
            u64::from(st.camera.zoom.to_bits()),
        ]),
    };
    cache::get_or_render(fb, key, true, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_relief_slab_static(fb, pal, &cam, site, ctrl.coverage);
    });
    // Live luminous laser transect beam draped across the 3D terrain along row `rc.0`
    let ret = color_rgb(pal.reticle);
    let hi = color_rgb(pal.kernel);
    let mut prev: Option<(f32, f32)> = None;
    for c in (0..site.cols).step_by(2) {
        let (pt, _) = proj_cell(&cam, site, rc.0, c);
        if let Some(a) = prev {
            fb.line_aa(a, pt, ret, 0.95, 2.2, 0.90, true);
        }
        prev = Some(pt);
    }
    let (cur_pt, _) = proj_cell(&cam, site, rc.0, rc.1);
    fb.ring_aa(
        cur_pt.0,
        cur_pt.1,
        7.0 + 3.0 * pulse,
        hi,
        0.90,
        2.6,
        0.95,
        true,
    );
    fb.dot_glow(cur_pt.0, cur_pt.1, hi, 2.8, 7.0, 0.96, true);
    // Integrated bottom elevation cross-section chamber
    let pbox = (w * 0.04, h * 0.72, w * 0.92, h * 0.22);
    draw_row_profile(fb, pal, site, rc.0, rc.1, pbox, pulse);
}

fn draw_row_profile(
    fb: &mut PixelFb,
    pal: &Palette,
    site: &Site,
    row_i: usize,
    col_i: usize,
    pbox: (f32, f32, f32, f32),
    pulse: f32,
) {
    let (x0, y0, w, h) = pbox;
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    let pri = color_rgb(pal.primary);
    let hi = color_rgb(pal.kernel);
    stage25d::fill_scan_quad(
        fb,
        [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)],
        color_rgb(pal.night_bg),
        175,
    );
    for (a, b) in [
        ((x0, y0), (x0 + w, y0)),
        ((x0 + w, y0), (x0 + w, y0 + h)),
        ((x0 + w, y0 + h), (x0, y0 + h)),
        ((x0, y0 + h), (x0, y0)),
    ] {
        fb.line_aa(a, b, edge, 0.65, 0.0, 0.75, false);
    }
    let lo = f32::from(site.min_m) - 500.0;
    let span = (f32::from(site.max_m) + 500.0 - lo).max(1000.0);
    let map_y = |m: f32| y0 + h - ((m - lo) / span).clamp(0.0, 1.0) * h;
    if lo < 0.0 && lo + span > 0.0 {
        let zy = map_y(0.0);
        fb.line_aa((x0, zy), (x0 + w, zy), grid, 0.60, 0.0, 0.65, false);
    }
    let mut prev: Option<(f32, f32)> = None;
    let denom = (site.cols.max(2) - 1) as f32;
    for c in 0..site.cols {
        let x = x0 + (c as f32 / denom) * w;
        let y = map_y(f32::from(site.get(row_i, c).unwrap().metres));
        if let Some(a) = prev {
            stage25d::fill_scan_quad(fb, [a, (x, y), (x, y0 + h), (a.0, y0 + h)], pri, 44);
            fb.line_aa(a, (x, y), pri, 1.0, 2.0, 0.92, true);
        }
        prev = Some((x, y));
    }
    let cx = x0 + (col_i as f32 / denom) * w;
    let cy = map_y(f32::from(site.get(row_i, col_i).unwrap().metres));
    fb.line_aa(
        (cx, y0),
        (cx, y0 + h),
        color_rgb(pal.reticle),
        0.75,
        2.0,
        0.80,
        true,
    );
    fb.ring_aa(cx, cy, 5.5 + 2.5 * pulse, hi, 0.90, 2.2, 0.95, true);
}

fn draw_col_profile(
    fb: &mut PixelFb,
    pal: &Palette,
    site: &Site,
    row_i: usize,
    col_i: usize,
    pbox: (f32, f32, f32, f32),
    pulse: f32,
) {
    let (x0, y0, w, h) = pbox;
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    let warn = color_rgb(pal.warn);
    let hi = color_rgb(pal.kernel);
    stage25d::fill_scan_quad(
        fb,
        [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)],
        color_rgb(pal.night_bg),
        175,
    );
    for (a, b) in [
        ((x0, y0), (x0 + w, y0)),
        ((x0 + w, y0), (x0 + w, y0 + h)),
        ((x0 + w, y0 + h), (x0, y0 + h)),
        ((x0, y0 + h), (x0, y0)),
    ] {
        fb.line_aa(a, b, edge, 0.65, 0.0, 0.75, false);
    }
    let lo = f32::from(site.min_m) - 500.0;
    let span = (f32::from(site.max_m) + 500.0 - lo).max(1000.0);
    let map_y = |m: f32| y0 + h - ((m - lo) / span).clamp(0.0, 1.0) * h;
    if lo < 0.0 && lo + span > 0.0 {
        let zy = map_y(0.0);
        fb.line_aa((x0, zy), (x0 + w, zy), grid, 0.60, 0.0, 0.65, false);
    }
    let mut prev: Option<(f32, f32)> = None;
    let denom = (site.rows.max(2) - 1) as f32;
    for r in 0..site.rows {
        let x = x0 + (r as f32 / denom) * w;
        let y = map_y(f32::from(site.get(r, col_i).unwrap().metres));
        if let Some(a) = prev {
            stage25d::fill_scan_quad(fb, [a, (x, y), (x, y0 + h), (a.0, y0 + h)], warn, 44);
            fb.line_aa(a, (x, y), warn, 1.0, 2.0, 0.92, true);
        }
        prev = Some((x, y));
    }
    let cx = x0 + (row_i as f32 / denom) * w;
    let cy = map_y(f32::from(site.get(row_i, col_i).unwrap().metres));
    fb.line_aa(
        (cx, y0),
        (cx, y0 + h),
        color_rgb(pal.reticle),
        0.75,
        2.0,
        0.80,
        true,
    );
    fb.ring_aa(cx, cy, 5.5 + 2.5 * pulse, hi, 0.90, 2.2, 0.95, true);
}

fn topo_box(fb_w: f32, fb_h: f32, site: &Site) -> (f32, f32, f32, f32) {
    let max_w = fb_w * 0.90;
    let max_h = fb_h * 0.82;
    let aspect = site.cols as f32 / site.rows.max(1) as f32;
    let (w, h) = if max_w / max_h > aspect {
        (max_h * aspect, max_h)
    } else {
        (max_w, max_w / aspect)
    };
    ((fb_w - w) * 0.5, (fb_h - h) * 0.52, w, h)
}

fn draw_topo_contour(
    fb: &mut PixelFb,
    pal: &Palette,
    site: &Site,
    rc: (usize, usize),
    ctrl: MarsCtrl,
    pulse: f32,
) {
    let tbox = topo_box(fb.w as f32, fb.h as f32, site);
    let key = BackdropKey {
        tag: 430,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[2, ctrl.site_idx as u64, u64::from(ctrl.coverage)]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_topo_static(fb, pal, site, tbox, ctrl.coverage);
    });
    let (x0, y0, w, h) = tbox;
    let cx = x0 + (rc.1 as f32 / (site.cols.max(2) - 1) as f32) * w;
    let cy = y0 + (rc.0 as f32 / (site.rows.max(2) - 1) as f32) * h;
    let ret = color_rgb(pal.reticle);
    let hi = color_rgb(pal.kernel);
    fb.line_aa((x0, cy), (x0 + w, cy), ret, 0.70, 1.8, 0.78, true);
    fb.line_aa((cx, y0), (cx, y0 + h), ret, 0.70, 1.8, 0.78, true);
    fb.ring_aa(cx, cy, 7.5 + 3.0 * pulse, hi, 0.90, 2.4, 0.95, true);
    fb.dot_glow(cx, cy, hi, 2.6, 6.5, 0.96, true);
}

fn draw_topo_static(
    fb: &mut PixelFb,
    pal: &Palette,
    site: &Site,
    tbox: (f32, f32, f32, f32),
    coverage: bool,
) {
    let (x0, y0, w, h) = tbox;
    let ix0 = x0.max(0.0) as usize;
    let ix1 = ((x0 + w) as usize).min(fb.w);
    let iy0 = y0.max(0.0) as usize;
    let iy1 = ((y0 + h) as usize).min(fb.h);
    for py in (iy0..iy1).step_by(2) {
        let r = (((py as f32 - y0) / h.max(1.0)) * (site.rows - 1) as f32).round() as usize;
        for px in (ix0..ix1).step_by(2) {
            let c = (((px as f32 - x0) / w.max(1.0)) * (site.cols - 1) as f32).round() as usize;
            let ink = cell_tone(
                site,
                r.min(site.rows - 1),
                c.min(site.cols - 1),
                pal,
                coverage,
            );
            fb.blend_block_u8(px, py, 2, ink, 255);
        }
    }
    let edge = color_rgb(pal.edge);
    for (a, b) in [
        ((x0, y0), (x0 + w, y0)),
        ((x0 + w, y0), (x0 + w, y0 + h)),
        ((x0 + w, y0 + h), (x0, y0 + h)),
        ((x0, y0 + h), (x0, y0)),
    ] {
        fb.line_aa(a, b, edge, 0.75, 0.0, 0.80, false);
    }
    let hi = color_rgb(pal.kernel);
    let night = color_rgb(pal.night_bg);
    let caps = kitty::runtime_caps();
    let (cw, ch) = (f32::from(caps.cell_w.max(1)), f32::from(caps.cell_h.max(1)));
    for (i, lm) in site.landmarks.iter().enumerate() {
        let lx = x0 + (lm.col as f32 / (site.cols.max(2) - 1) as f32) * w;
        let ly = y0 + (lm.row as f32 / (site.rows.max(2) - 1) as f32) * h;
        fb.ring_aa(lx, ly, 4.5, hi, 0.85, 1.6, 0.90, true);
        let (dx, dy) = landmark_offset(i, lm.name.len());
        let bx = lx + dx * cw - 4.0;
        let by = ly + dy * ch - 2.0;
        let bw = lm.name.len() as f32 * cw + 8.0;
        let bh = ch + 3.0;
        stage25d::fill_scan_quad(
            fb,
            [(bx, by), (bx + bw, by), (bx + bw, by + bh), (bx, by + bh)],
            night,
            195,
        );
    }
}

fn landmark_offset(idx: usize, name_len: usize) -> (f32, f32) {
    match idx {
        0 => (1.5, -1.6),
        1 => (1.4, -1.2),
        2 => (2.0, 1.4),
        _ => (-(name_len as f32 + 1.6), 0.2),
    }
}

fn draw_transect_lab(fb: &mut PixelFb, pal: &Palette, site: &Site, rc: (usize, usize), pulse: f32) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    fb.fill_bg(color_rgb(pal.panel));
    draw_row_profile(
        fb,
        pal,
        site,
        rc.0,
        rc.1,
        (w * 0.05, h * 0.09, w * 0.91, h * 0.36),
        pulse,
    );
    draw_col_profile(
        fb,
        pal,
        site,
        rc.0,
        rc.1,
        (w * 0.05, h * 0.55, w * 0.91, h * 0.36),
        pulse,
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

fn overlay_labels(
    buf: &mut Buffer,
    area: Rect,
    _st: &SceneState,
    site: &Site,
    rc: (usize, usize),
    ctrl: MarsCtrl,
) {
    if area.width < 36 || area.height < 12 {
        return;
    }
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let (lat, lon) = site.lat_lon(rc.0, rc.1);
    match ctrl.view {
        MarsView::Relief3D => {
            put_lbl(
                buf,
                area,
                2.0,
                1.0,
                &format!("{} — 3D MOLA RELIEF | DRAG TO ORBIT", site.subtitle),
                bold(TEAL),
            );
            put_lbl(
                buf,
                area,
                aw * 0.04,
                ah * 0.68,
                &format!("LATITUDE TRANSECT ({lat:.2}N)  |  0m AREOID LINE"),
                bold(MINT),
            );
            let m = site.get(rc.0, rc.1).unwrap().metres;
            let u = rc.1 as f32 / (site.cols.max(2) - 1) as f32;
            let cx = aw * (0.04 + u * 0.92);
            let tag = format!("{m:+}m ({:+.2}km)", f64::from(m) / 1000.0);
            let tx = if u > 0.65 {
                (cx - tag.len() as f32 - 1.5).max(3.0)
            } else {
                cx + 1.5
            };
            put_lbl(buf, area, tx, ah * 0.74, &tag, bold(AMBER));
        }
        MarsView::TopoContour => {
            put_lbl(
                buf,
                area,
                2.0,
                1.0,
                &format!(
                    "{} — HILLSHADED MOLA CONTOUR MAP ({}..{} m)",
                    site.name, site.min_m, site.max_m
                ),
                bold(TEAL),
            );
            let caps = kitty::runtime_caps();
            let (cw, ch) = (f32::from(caps.cell_w.max(1)), f32::from(caps.cell_h.max(1)));
            let tbox = topo_box(aw * cw, ah * ch, site);
            for (i, lm) in site.landmarks.iter().enumerate() {
                let lx = (tbox.0 + (lm.col as f32 / (site.cols.max(2) - 1) as f32) * tbox.2) / cw;
                let ly = (tbox.1 + (lm.row as f32 / (site.rows.max(2) - 1) as f32) * tbox.3) / ch;
                let (dx, dy) = landmark_offset(i, lm.name.len());
                put_lbl(buf, area, lx + dx, ly + dy, &lm.name, bold(MINT));
            }
        }
        MarsView::TransectLab => {
            put_lbl(
                buf,
                area,
                aw * 0.05,
                ah * 0.045,
                &format!(
                    "E-W LATITUDE CROSS-SECTION ({lat:.2}N | PEAK {:+}m)",
                    site.max_m
                ),
                bold(MINT),
            );
            put_lbl(
                buf,
                area,
                aw * 0.05,
                ah * 0.505,
                &format!(
                    "N-S LONGITUDE CROSS-SECTION ({lon:.2}E | LOW {:+}m)",
                    site.min_m
                ),
                bold(AMBER),
            );
        }
    }
}

fn render_text_fallback(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    site: &Site,
    rc: (usize, usize),
) {
    if area.height < 4 || area.width < 20 {
        return;
    }
    let ch = if st.ascii { '#' } else { '█' };
    let cell = site.get(rc.0, rc.1).unwrap();
    let (lat, lon) = site.lat_lon(rc.0, rc.1);
    write(
        buf,
        row(area, 1),
        &format!(
            " {} ({:.2}N {:.2}E) {:+}m",
            site.name, lat, lon, cell.metres
        ),
        bold(MINT),
    );
    let span = f64::from(i32::from(site.max_m) - i32::from(site.min_m)).max(1.0);
    let frac = ((f64::from(cell.metres) - f64::from(site.min_m)) / span).clamp(0.0, 1.0);
    let len = (frac * f64::from(area.width.saturating_sub(8))).round() as usize;
    let bar: String = std::iter::repeat_n(ch, len.max(1)).collect();
    write(buf, row(area, 2), &format!(" {bar}"), fg(AMBER));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_mars_views_without_panic() {
        let map = BTreeMap::new();
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let sites = mola_data::sites();
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 32));
        render(&mut buf, Rect::new(0, 0, 120, 32), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let pal = theme::pal();
        for view in [
            MarsView::Relief3D,
            MarsView::TopoContour,
            MarsView::TransectLab,
        ] {
            let ctrl = MarsCtrl {
                view,
                ..MarsCtrl::default()
            };
            draw_gpu_canvas(&mut fb, &pal, &st, &sites[0], (105, 112), ctrl, 15);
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
