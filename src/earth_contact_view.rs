//! HOLOCORE v3 DSCOVR L1 Earth Observatory: full-disk NASA EPIC natural-color
//! photography, contact-sheet gallery, smooth rotation timelapse, orthographic
//! observer-dayside reticle, 24-bit true-color half-block fallback, and ASCII mode.
use crate::{
    holo::{self, color_rgb, fb::PixelFb, kitty, pool, stage25d},
    model::{EarthContactSheet, EarthExposure, Snapshot},
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, BAR, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{EarthCtrl, EarthView},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::TAU;

const RAIL_W: u16 = 34;

fn format_utc(taken: u64, fmt: &str) -> String {
    i64::try_from(taken)
        .ok()
        .and_then(|t| sgp4::chrono::DateTime::from_timestamp(t, 0))
        .map_or_else(|| "--".into(), |t| t.format(fmt).to_string())
}

fn earth_ctrl(st: &SceneState) -> EarthCtrl {
    st.tracking.map(|t| t.earth).unwrap_or_default()
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let snap = st.snapshots.get("earth-epic");
    let ctrl = earth_ctrl(st);
    let sheet = snap.and_then(|s| s.earth_epic.as_deref());
    draw_header(buf, r, st, snap, sheet, ctrl);
    let Some(sheet) = sheet else {
        let msg = if snap.is_some_and(|s| s.error.is_some()) {
            " ARCHIVE UNAVAILABLE"
        } else {
            " AWAITING DSCOVR EPIC ARCHIVE"
        };
        write(buf, row(r, 2), msg, bold(AMBER));
        return;
    };
    let selected = ctrl.resolved_frame(sheet.frames.len(), st.tick);
    let Some(frame) = sheet.frames.get(selected) else {
        return;
    };
    draw_subbar(buf, r, frame, selected, sheet.frames.len(), ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, sheet, selected, ctrl);
}

fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: Option<&Snapshot>,
    sheet: Option<&EarthContactSheet>,
    ctrl: EarthCtrl,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " NASA EPIC / DSCOVR L1", bold(TEAL));
    if r.width >= 54 {
        let mode_x = head.x + 24;
        let full_sty = if ctrl.view == EarthView::FullDisk {
            theme::selected()
        } else {
            fg(MUTED).bg(BAR)
        };
        let sheet_sty = if ctrl.view == EarthView::ContactSheet {
            theme::selected()
        } else {
            fg(MUTED).bg(BAR)
        };
        write(
            buf,
            Rect::new(mode_x, head.y, 11, 1),
            " FULL DISK ",
            full_sty,
        );
        write(
            buf,
            Rect::new(mode_x + 12, head.y, 9, 1),
            " CONTACT ",
            sheet_sty,
        );
    }
    let badge = archive_status(st.demo, snap, sheet, ctrl);
    if r.width >= 76 {
        right(buf, head, badge.0, bold(badge.1));
    } else if r.height > 1 {
        write(buf, row(r, 1), badge.0, bold(badge.1));
    }
}

struct Badge(&'static str, Color);

fn archive_status(
    demo: bool,
    snap: Option<&Snapshot>,
    sheet: Option<&EarthContactSheet>,
    ctrl: EarthCtrl,
) -> Badge {
    if ctrl.timelapse {
        return Badge(" [LAPSE] ROTATION ", MINT);
    }
    if demo {
        return Badge(" [DEMO] NASA ARCHIVE ", AMBER);
    }
    if snap.is_some_and(|s| s.error.is_some()) {
        return Badge(" CACHED ARCHIVE ", AMBER);
    }
    if sheet.is_some_and(|s| s.frames.len() < s.expected) {
        return Badge(" PARTIAL ARCHIVE ", AMBER);
    }
    Badge(" [LOCK] NATURAL RGB ", MINT)
}

fn draw_subbar(
    buf: &mut Buffer,
    r: Rect,
    frame: &EarthExposure,
    selected: usize,
    total: usize,
    ctrl: EarthCtrl,
) {
    if r.height < 3 {
        return;
    }
    let line = row(r, 1);
    let utc = format_utc(frame.taken, "%Y-%m-%d %H:%MZ");
    let left = format!(
        " CAPTURED {utc}  |  CENTER {:+.1}, {:+.1}",
        frame.latitude, frame.longitude
    );
    write(buf, line, &left, bold(MINT));
    if r.width >= 74 {
        let hud = if ctrl.show_hud { "HUD" } else { "RAW" };
        let label = format!(
            " EXP {}/{total} / {:.2}x / {hud} ",
            selected + 1,
            ctrl.zoom_factor()
        );
        right(buf, line, &label, fg(TEAL));
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    sheet: &EarthContactSheet,
    selected: usize,
    ctrl: EarthCtrl,
) {
    let wide = r.width >= 96 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, sheet, selected, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_dossier_rail(buf, rail, st, sheet, selected, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 82 {
        " A/D View / W/S Frame / T Lapse / F HUD / +/- Zoom   |   ARCHIVE IMAGERY (NOT LIVE VIDEO)"
    } else {
        " A/D View / W/S Frame / T Lapse / +/- Zoom"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    sheet: &EarthContactSheet,
    selected: usize,
    ctrl: EarthCtrl,
) {
    let pal = theme::pal();
    let frame = &sheet.frames[selected];
    let obs_sig = if ctrl.show_hud {
        holo::sig_hash(&[st.observer.1.to_bits(), st.observer.2.to_bits()])
    } else {
        0
    };
    let sheet_fp = sheet.frames.iter().fold(0x4550_4943_5633u64, |acc, f| {
        holo::sig_hash(&[acc, f.fingerprint])
    });
    let sig = holo::sig_hash(&[
        sheet_fp,
        selected as u64,
        ctrl.view as u64,
        u64::from(ctrl.show_hud),
        u64::from(ctrl.zoom_step),
        obs_sig,
        u64::from(holo::palette_hash(pal)),
    ]);
    if !st.ascii
        && !st.reduced_color
        && kitty::render_panel(area, sig, |fb| {
            draw_gpu_canvas(fb, pal, sheet, selected, ctrl, st.observer);
        })
    {
        holo::register_rect(area);
        return;
    }
    if !st.ascii && !st.reduced_color {
        render_halfblock_color(buf, area, frame, ctrl.zoom_factor());
    } else {
        render_ascii_or_mono(buf, area, frame, st.ascii, ctrl.zoom_factor());
    }
}

fn draw_dossier_rail(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    sheet: &EarthContactSheet,
    selected: usize,
    ctrl: EarthCtrl,
) {
    let f = &sheet.frames[selected];
    write(buf, row(r, 0), " L1 OPTICAL DOSSIER", bold(TEAL));
    write(
        buf,
        row(r, 1),
        &format!(" RANGE  {:.3} M km", f.spacecraft_km / 1e6),
        fg(MINT),
    );
    let sun = f
        .sun_au
        .map_or_else(|| "--".into(), |au| format!("{au:.4} AU"));
    let sev = f
        .sev_deg
        .map_or_else(|| "--".into(), |deg| format!("{deg:.1} deg"));
    write(
        buf,
        row(r, 2),
        &format!(" SUN    {sun}  SEV {sev}"),
        fg(TEAL),
    );
    let moon = f
        .lunar_km
        .map_or_else(|| "--".into(), |km| format!("{:.0}k km", km / 1e3));
    write(buf, row(r, 3), &format!(" LUNAR  {moon}"), fg(MUTED));

    let (obs_name, obs_lat, obs_lon) = st.observer;
    let vis = observer_projection(f, obs_lat, obs_lon);
    let obs_line = match vis {
        Some((_, _, el)) => format!(" OBS    SUNLIT ({el:.0} deg)"),
        None => " OBS    NIGHTSIDE".into(),
    };
    write(
        buf,
        row(r, 4),
        &obs_line,
        bold(if vis.is_some() { MINT } else { AMBER }),
    );
    write(
        buf,
        row(r, 5),
        &format!(" SITE   {}", obs_name.chars().take(24).collect::<String>()),
        fg(MUTED),
    );

    write(buf, row(r, 7), " ARCHIVE EXPOSURES (W/S)", bold(TEAL));
    for (i, item) in sheet.frames.iter().enumerate() {
        let y = 8 + i as u16;
        if y + 2 >= r.height {
            break;
        }
        let mark = if i == selected { ">" } else { " " };
        let line = format!(
            " {mark}{:02} {} {:+6.1} lon",
            i + 1,
            format_utc(item.taken, "%H:%MZ"),
            item.longitude
        );
        let style = if i == selected {
            theme::selected()
        } else {
            fg(MUTED)
        };
        write(buf, row(r, y), &line, style);
    }
    let state_y = r.height.saturating_sub(2);
    if state_y > 8 + sheet.frames.len() as u16 {
        let mode = if ctrl.timelapse {
            " MODE   TIMELAPSE (T LOCK)"
        } else {
            " MODE   LOCKED (T LAPSE)"
        };
        write(buf, row(r, state_y), mode, fg(TEAL));
    }
}

/// Computes mouse click hit-testing for exposure rows, header mode pills, and Contact Sheet tiles.
pub(crate) fn pick_click(
    col: u16,
    row_y: u16,
    r: Rect,
    sheet: Option<&EarthContactSheet>,
    ctrl: EarthCtrl,
) -> Option<EarthClick> {
    if row_y == r.y && r.width >= 54 {
        let mode_x = r.x + 24;
        if col >= mode_x && col < mode_x + 11 {
            return Some(EarthClick::View(EarthView::FullDisk));
        }
        if col >= mode_x + 12 && col < mode_x + 21 {
            return Some(EarthClick::View(EarthView::ContactSheet));
        }
        if col >= r.right().saturating_sub(19) {
            return Some(EarthClick::ToggleLapse);
        }
    }
    let sheet = sheet?;
    let wide = r.width >= 96 && r.height >= 16;
    let canvas_w = if wide { r.width - RAIL_W } else { r.width };
    let canvas = Rect::new(r.x, r.y + 2, canvas_w, r.height.saturating_sub(3));
    if wide && col >= canvas.right() && row_y >= canvas.y + 8 {
        let idx = usize::from(row_y - (canvas.y + 8));
        if idx < sheet.frames.len() {
            return Some(EarthClick::Frame(idx));
        }
    }
    if ctrl.view == EarthView::ContactSheet && canvas.contains((col, row_y).into()) {
        return pick_contact_tile(col, row_y, canvas, sheet.frames.len());
    }
    None
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EarthClick {
    View(EarthView),
    ToggleLapse,
    Frame(usize),
}

fn pick_contact_tile(col: u16, row_y: u16, area: Rect, count: usize) -> Option<EarthClick> {
    if count == 0 || area.width == 0 || area.height == 0 {
        return None;
    }
    let (cols, rows) = contact_grid(count);
    let gx = (usize::from(col - area.x) * cols / usize::from(area.width)).min(cols - 1);
    let gy = (usize::from(row_y - area.y) * rows / usize::from(area.height)).min(rows - 1);
    let idx = gy * cols + gx;
    (idx < count).then_some(EarthClick::Frame(idx))
}

fn contact_grid(count: usize) -> (usize, usize) {
    if count <= 3 {
        (count.max(1), 1)
    } else {
        (3, 2)
    }
}

fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: Palette,
    sheet: &EarthContactSheet,
    selected: usize,
    ctrl: EarthCtrl,
    observer: (&str, f64, f64),
) {
    fb.fill_bg(color_rgb(pal.night_bg));
    draw_deep_stars(fb, pal, sheet.frames[selected].fingerprint);
    match ctrl.view {
        EarthView::FullDisk => {
            draw_full_disk(fb, pal, &sheet.frames[selected], ctrl, observer);
        }
        EarthView::ContactSheet => {
            draw_contact_gallery(fb, pal, sheet, selected);
        }
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn draw_deep_stars(fb: &mut PixelFb, pal: Palette, seed: u64) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let cols = [
        color_rgb(pal.text),
        color_rgb(pal.secondary),
        color_rgb(pal.primary),
    ];
    let mut s = seed ^ 0x9e37_79b9_7f4a_7c15;
    for i in 0..140usize {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        let x = ((s >> 32) as u32 as f32 / u32::MAX as f32) * w;
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        let y = ((s >> 32) as u32 as f32 / u32::MAX as f32) * h;
        let alpha = if i % 11 == 0 { 0.44 } else { 0.18 };
        fb.dot_glow(x, y, cols[i % 3], 0.45, 1.1, alpha, true);
    }
}

fn draw_full_disk(
    fb: &mut PixelFb,
    pal: Palette,
    frame: &EarthExposure,
    ctrl: EarthCtrl,
    observer: (&str, f64, f64),
) {
    let cx = fb.w as f32 * 0.5;
    let cy = fb.h as f32 * 0.5;
    let base_r = (fb.w.min(fb.h) as f32 * 0.41).max(12.0);
    let zoom = ctrl.zoom_factor();
    // Subtle atmospheric Fresnel corona behind the disc limb.
    if zoom <= 1.05 {
        fb.dot_glow(
            cx,
            cy,
            color_rgb(pal.secondary),
            base_r * 0.96,
            base_r * 0.16,
            0.28,
            true,
        );
    }
    blit_earth_disc(fb, frame, (cx, cy), base_r, zoom, color_rgb(pal.secondary));
    if zoom <= 1.05 {
        draw_optical_bezel(fb, pal, (cx, cy), base_r);
    }
    if ctrl.show_hud {
        draw_earth_hud(fb, pal, frame, (cx, cy), base_r, zoom, observer);
    }
}

fn draw_optical_bezel(fb: &mut PixelFb, pal: Palette, c: (f32, f32), radius: f32) {
    let pri = color_rgb(pal.primary);
    let sec = color_rgb(pal.secondary);
    let edge = color_rgb(pal.edge);
    fb.ring_aa(c.0, c.1, radius * 1.035, pri, 0.65, 2.4, 0.48, true);
    fb.ring_aa(c.0, c.1, radius * 1.095, edge, 0.50, 0.0, 0.52, false);
    for i in 0..48usize {
        let (sa, ca) = (TAU * i as f32 / 48.0).sin_cos();
        let major = i % 12 == 0;
        let mid = i % 4 == 0;
        let r0 = radius * 1.095;
        let r1 = radius
            * if major {
                1.17
            } else if mid {
                1.135
            } else {
                1.115
            };
        let col = if major { pri } else { sec };
        fb.line_aa(
            (c.0 + ca * r0, c.1 + sa * r0),
            (c.0 + ca * r1, c.1 + sa * r1),
            col,
            if major { 0.72 } else { 0.50 },
            if major { 1.4 } else { 0.0 },
            if major { 0.78 } else { 0.45 },
            true,
        );
    }
}

fn draw_earth_hud(
    fb: &mut PixelFb,
    pal: Palette,
    frame: &EarthExposure,
    c: (f32, f32),
    radius: f32,
    zoom: f32,
    observer: (&str, f64, f64),
) {
    let pri = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    // Subtle sub-earth centroid crosshair.
    for (dx, dy) in [(-1.0f32, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
        fb.line_aa(
            (c.0 + dx * 5.0, c.1 + dy * 5.0),
            (c.0 + dx * 11.0, c.1 + dy * 11.0),
            pri,
            0.50,
            0.0,
            0.62,
            true,
        );
    }
    // Project observer city orthographically onto the real sunlit NASA Earth disc.
    if let Some((nx, ny, _)) = observer_projection(frame, observer.1, observer.2) {
        // EPIC disc radius sits at ~0.895 of half-frame inside the square photograph.
        let px = c.0 + nx * radius * 0.97 * zoom;
        let py = c.1 - ny * radius * 0.97 * zoom;
        if px >= 6.0 && px <= fb.w as f32 - 6.0 && py >= 6.0 && py <= fb.h as f32 - 6.0 {
            fb.draw_target_reticle(px, py, warn, white, 9.0, true);
            fb.dot_glow(px, py, warn, 1.6, 5.2, 0.92, true);
            fb.pixel_blip(px, py, warn, white, 1);
        }
    }
}

/// Projects `(lat, lon)` orthographically onto the sunlit EPIC hemisphere centered at `frame`.
/// Returns `Some((nx, ny, solar_elevation_deg))` when on the visible dayside.
fn observer_projection(frame: &EarthExposure, lat: f64, lon: f64) -> Option<(f32, f32, f64)> {
    let lat0 = frame.latitude.to_radians();
    let lon0 = frame.longitude.to_radians();
    let la = lat.to_radians();
    let dl = (lon - frame.longitude).to_radians();
    let cos_c = lat0.sin() * la.sin() + lat0.cos() * la.cos() * dl.cos();
    if cos_c <= 0.04 {
        return None;
    }
    let nx = (la.cos() * dl.sin()) as f32;
    let ny = (lat0.cos() * la.sin() - lat0.sin() * la.cos() * dl.cos()) as f32;
    let _ = lon0;
    Some((nx, ny, cos_c.clamp(-1.0, 1.0).asin().to_degrees()))
}

fn draw_contact_gallery(
    fb: &mut PixelFb,
    pal: Palette,
    sheet: &EarthContactSheet,
    selected: usize,
) {
    let (cols, rows) = contact_grid(sheet.frames.len());
    let cell_w = fb.w as f32 / cols as f32;
    let cell_h = fb.h as f32 / rows as f32;
    let radius = (cell_w.min(cell_h) * 0.40).max(8.0);
    let pri = color_rgb(pal.primary);
    let sec = color_rgb(pal.secondary);
    let edge = color_rgb(pal.edge);
    for (i, frame) in sheet.frames.iter().enumerate() {
        let cx = (i % cols) as f32 * cell_w + cell_w * 0.5;
        let cy = (i / cols) as f32 * cell_h + cell_h * 0.5;
        let active = i == selected;
        if active {
            fb.dot_glow(cx, cy, pri, radius * 0.95, radius * 0.20, 0.34, true);
        }
        blit_earth_disc(fb, frame, (cx, cy), radius, 1.0, sec);
        fb.ring_aa(
            cx,
            cy,
            radius * 1.04,
            if active { pri } else { edge },
            if active { 0.85 } else { 0.50 },
            if active { 2.6 } else { 0.0 },
            if active { 0.92 } else { 0.55 },
            active,
        );
        if active {
            fb.draw_target_reticle(cx, cy, pri, color_rgb(pal.text), radius * 1.12, true);
        }
    }
}

/// Multi-threaded bilinear Earth photo blitter with smooth radial limb AA and atmospheric rim.
fn blit_earth_disc(
    fb: &mut PixelFb,
    frame: &EarthExposure,
    center: (f32, f32),
    radius: f32,
    zoom: f32,
    rim_rgb: [u8; 3],
) {
    if frame.width < 2 || frame.height < 2 || radius < 2.0 {
        return;
    }
    let clip_r = radius * if zoom > 1.05 { 1.14 } else { 1.05 };
    let x0 = (center.0 - clip_r).floor().max(0.0) as usize;
    let x1 = ((center.0 + clip_r).ceil().max(0.0) as usize).min(fb.w);
    let y0 = (center.1 - clip_r).floor().max(0.0) as usize;
    let y1 = ((center.1 + clip_r).ceil().max(0.0) as usize).min(fb.h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    // EPIC Earth fills ~0.445 of the square image width from image center.
    let uv_scale = 0.452 / (radius * zoom);
    let stride = fb.w * 4;
    let slice = &mut fb.rgba[y0 * stride..y1 * stride];
    pool::par_rows_mut(slice, stride, 1, 16, |ry0, stripe| {
        for (ry, row) in stripe.chunks_exact_mut(stride).enumerate() {
            let y = y0 + ry0 + ry;
            let dy = y as f32 + 0.5 - center.1;
            let pixels = &mut row.as_chunks_mut::<4>().0[x0..x1];
            for (i, px) in pixels.iter_mut().enumerate() {
                let dx = (x0 + i) as f32 + 0.5 - center.0;
                shade_earth_px(px, frame, dx, dy, radius, zoom, uv_scale, rim_rgb);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn shade_earth_px(
    px: &mut [u8; 4],
    frame: &EarthExposure,
    dx: f32,
    dy: f32,
    radius: f32,
    zoom: f32,
    uv_scale: f32,
    rim_rgb: [u8; 3],
) {
    let dist = (dx * dx + dy * dy).sqrt();
    let max_r = if zoom > 1.05 {
        radius * 1.12
    } else {
        radius * 1.03
    };
    if dist > max_r {
        return;
    }
    let u = 0.5 + dx * uv_scale;
    let v = 0.5 + dy * uv_scale;
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return;
    }
    let rgb = sample_rgb(frame, u, v);
    let peak = rgb[0].max(rgb[1]).max(rgb[2]);
    // Smooth dark-space ramp + radial subpixel AA removes jagged halo artifacts cleanly.
    let space_a = ((f32::from(peak) - 4.0) * (1.0 / 14.0)).clamp(0.0, 1.0);
    let edge_a = ((max_r - dist) * 0.65).clamp(0.0, 1.0);
    let alpha = (space_a * edge_a * 256.0) as u32;
    if alpha > 0 {
        crate::holo::fb::blend_px_over(px, rgb, alpha);
        if zoom <= 1.05 {
            let rim = ((dist / radius - 0.90) * 10.0).clamp(0.0, 1.0) * edge_a * space_a;
            if rim > 0.04 {
                crate::holo::fb::blend_px_add(px, rim_rgb, (rim * 58.0) as u32);
            }
        }
    }
}

#[inline(always)]
fn sample_rgb(f: &EarthExposure, u: f32, v: f32) -> [u8; 3] {
    let fx = u.clamp(0.0, 1.0) * (f.width - 1) as f32;
    let fy = v.clamp(0.0, 1.0) * (f.height - 1) as f32;
    let x0 = fx as usize;
    let y0 = fy as usize;
    let x1 = (x0 + 1).min(f.width - 1);
    let y1 = (y0 + 1).min(f.height - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let itx = 1.0 - tx;
    let ity = 1.0 - ty;
    let i00 = (y0 * f.width + x0) * 3;
    let i10 = (y0 * f.width + x1) * 3;
    let i01 = (y1 * f.width + x0) * 3;
    let i11 = (y1 * f.width + x1) * 3;
    std::array::from_fn(|c| {
        let top = f32::from(f.rgb[i00 + c]) * itx + f32::from(f.rgb[i10 + c]) * tx;
        let bot = f32::from(f.rgb[i01 + c]) * itx + f32::from(f.rgb[i11 + c]) * tx;
        (top * ity + bot * ty).round().clamp(0.0, 255.0) as u8
    })
}

/// Crisp 24-bit true-color `▀` half-block renderer for non-Kitty terminals.
fn render_halfblock_color(buf: &mut Buffer, area: Rect, frame: &EarthExposure, zoom: f32) {
    let w = f32::from(area.width.max(1));
    let h = f32::from(area.height.max(1)) * 2.0;
    let side = w.min(h) * 0.94;
    let (cx, cy) = (w * 0.5, h * 0.5);
    let scale = 0.92 / (side * zoom).max(1.0);
    let bg = color_rgb(theme::pal().night_bg);
    for row_i in 0..area.height {
        for col_i in 0..area.width {
            let x = f32::from(col_i) + 0.5;
            let y_top = f32::from(row_i) * 2.0 + 0.5;
            let y_bot = y_top + 1.0;
            let top = sample_disc_bg(frame, (x - cx) * scale, (y_top - cy) * scale, bg);
            let bot = sample_disc_bg(frame, (x - cx) * scale, (y_bot - cy) * scale, bg);
            buf[(area.x + col_i, area.y + row_i)]
                .set_char('▀')
                .set_fg(Color::Rgb(top[0], top[1], top[2]))
                .set_bg(Color::Rgb(bot[0], bot[1], bot[2]));
        }
    }
}

fn sample_disc_bg(frame: &EarthExposure, du: f32, dv: f32, bg: [u8; 3]) -> [u8; 3] {
    if du * du + dv * dv > 0.22 {
        return bg;
    }
    let rgb = sample_rgb(frame, 0.5 + du, 0.5 + dv);
    if rgb[0].max(rgb[1]).max(rgb[2]) < 7 {
        bg
    } else {
        rgb
    }
}

fn render_ascii_or_mono(
    buf: &mut Buffer,
    area: Rect,
    frame: &EarthExposure,
    ascii: bool,
    zoom: f32,
) {
    const RAMP: &[u8] = b" .:-=+*#%@";
    let w = f32::from(area.width.max(1));
    let h = f32::from(area.height.max(1));
    let side = (w * 0.5).min(h) * 0.92;
    let scale = 0.92 / (side * zoom).max(1.0);
    let ink = if ascii {
        Color::White
    } else {
        theme::ink(MINT)
    };
    for row_i in 0..area.height {
        for col_i in 0..area.width {
            let du = (f32::from(col_i) + 0.5 - w * 0.5) * 0.5 * scale;
            let dv = (f32::from(row_i) + 0.5 - h * 0.5) * scale;
            if du * du + dv * dv > 0.22 {
                continue;
            }
            let p = sample_rgb(frame, 0.5 + du, 0.5 + dv);
            let luma = (u32::from(p[0]) * 21 + u32::from(p[1]) * 72 + u32::from(p[2]) * 7) / 100;
            let ch = RAMP[((luma as usize * (RAMP.len() - 1)) / 255).min(RAMP.len() - 1)] as char;
            buf[(area.x + col_i, area.y + row_i)]
                .set_char(ch)
                .set_fg(ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observer_projection_distinguishes_dayside_and_nightside() {
        let f = EarthExposure {
            taken: 1_797_300_000,
            latitude: 0.0,
            longitude: -120.0,
            spacecraft_km: 1_500_000.0,
            sun_au: Some(1.0),
            sev_deg: Some(5.2),
            lunar_km: None,
            caption: String::new(),
            width: 64,
            height: 64,
            rgb: vec![0; 64 * 64 * 3],
            fingerprint: 1,
        };
        assert!(observer_projection(&f, 37.77, -122.42).is_some());
        assert!(observer_projection(&f, 35.68, 139.69).is_none());
    }
}
