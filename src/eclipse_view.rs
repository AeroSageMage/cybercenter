//! HOLOCORE v3 NASA/GSFC Solar Eclipse Shadow Observatory:
//! interactive drag-orbit 3D Fresnel Earth globe with moving lunar umbra/annularity corridor,
//! optical Solar Corona / Diamond-Ring / Annular Ring-of-Fire simulator,
//! high-zoom regional ground track, and totality/width/geometry bench.
use crate::{
    eclipse_data::{self, Eclipse},
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty, stage25d,
    },
    maps::{Globe, globe_coast_rings, globe_graticule_rings},
    orbit::{Vec3, add, scale},
    palette::Palette,
    radar_view::backdrop_is_land,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{EclipseCtrl, EclipseView},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::TAU;

const RAIL_W: u16 = 34;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EclipseClick {
    View(EclipseView),
    Eclipse(usize),
    ToggleTour,
}

fn eclipse_ctrl(st: &SceneState) -> EclipseCtrl {
    st.tracking.map(|t| t.eclipse).unwrap_or_default()
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

fn geo_vec(lat_deg: f64, lon_deg: f64) -> Vec3 {
    let (slat, clat) = lat_deg.to_radians().sin_cos();
    let (slon, clon) = lon_deg.to_radians().sin_cos();
    [clat * clon, clat * slon, slat]
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let ctrl = eclipse_ctrl(st);
    let cat = eclipse_data::catalog();
    let ec = &cat[ctrl.eclipse_idx % cat.len()];
    let timed = ec.timed_samples();
    let idx = ctrl.resolved_step(timed.len(), st.tick);
    draw_header(buf, r, st, ec, ctrl);
    draw_subbar(buf, r, ec, idx, ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, &cat, ec, idx, ctrl);
}

fn draw_header(buf: &mut Buffer, r: Rect, st: &SceneState, ec: &Eclipse, ctrl: EclipseCtrl) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " NASA GSFC / SOLAR ECLIPSE", bold(TEAL));
    if r.width >= 76 {
        let x0 = head.x + 28;
        write(
            buf,
            Rect::new(x0, head.y, 16, 1),
            " 3D UMBRA GLOBE ",
            pill_style(ctrl.view == EclipseView::UmbraGlobe3D),
        );
        write(
            buf,
            Rect::new(x0 + 17, head.y, 15, 1),
            " PATH CORRIDOR ",
            pill_style(ctrl.view == EclipseView::PathCorridor),
        );
        write(
            buf,
            Rect::new(x0 + 33, head.y, 16, 1),
            " ECLIPSE OPTICS ",
            pill_style(ctrl.view == EclipseView::EclipseOptics),
        );
    }
    let days = ec.countdown_days(st.demo);
    let (badge, col) = if days > 0 {
        (
            format!(" [T-{days}d] {} ", ec.date_iso),
            if ec.annular { AMBER } else { MINT },
        )
    } else if days == 0 {
        (format!(" [TODAY!] {} ", ec.date_iso), CORAL)
    } else {
        (format!(" [ARCHIVE] {} ", ec.date_iso), AMBER)
    };
    if r.width >= 96 {
        right(buf, head, &badge, bold(col));
    } else if r.height > 1 {
        write(buf, row(r, 1), &badge, bold(col));
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, ec: &Eclipse, idx: usize, ctrl: EclipseCtrl) {
    if r.height < 3 {
        return;
    }
    let timed = ec.timed_samples();
    let s = timed[idx];
    let ut = s.ut_secs.map_or_else(|| "--".into(), Eclipse::format_ut);
    let kind = if ec.annular { "ANNULAR" } else { "TOTAL" };
    let left = format!(
        " {} ({kind}) | {ut} | {:.1}N {:.1}E | {} | WIDTH {:.0} km | RATIO {:.3}",
        ec.date_iso,
        s.center.0,
        s.center.1,
        Eclipse::format_dur(s.duration_s),
        s.width_km,
        s.ratio
    );
    write(
        buf,
        row(r, 1),
        &left,
        bold(if ec.annular { AMBER } else { MINT }),
    );
    if r.width >= 96 {
        let lock = if ctrl.tour_disabled || ctrl.pinned_step.is_some() {
            "LOCK"
        } else {
            "SWEEP"
        };
        right(
            buf,
            row(r, 1),
            &format!(" {}/{} / {lock} ", idx + 1, timed.len()),
            fg(TEAL),
        );
    }
}

fn draw_body(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    cat: &[Eclipse],
    ec: &Eclipse,
    idx: usize,
    ctrl: EclipseCtrl,
) {
    let wide = r.width >= 100 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, ec, idx, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_eclipse_rail(buf, rail, st.demo, cat, ec, idx, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 92 {
        " A/D View / W/S UT Step / F Eclipse / T Tour-Lock / Drag 3D Globe / +/- Zoom | NASA GSFC"
    } else {
        " A/D View / W/S Step / F Event / T Lock"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_eclipse_rail(
    buf: &mut Buffer,
    r: Rect,
    demo: bool,
    cat: &[Eclipse],
    ec: &Eclipse,
    idx: usize,
    ctrl: EclipseCtrl,
) {
    let s = ec.timed_samples()[idx];
    let ut = s.ut_secs.map_or_else(|| "--".into(), Eclipse::format_ut);
    write(buf, row(r, 0), " ECLIPSE EPHEMERIS DOSSIER", bold(TEAL));
    write(
        buf,
        row(r, 1),
        &format!(" EVENT  {}", ec.title),
        bold(if ec.annular { AMBER } else { MINT }),
    );
    write(buf, row(r, 2), &format!(" TRACK  {}", ec.region), fg(TEAL));
    write(buf, row(r, 3), &format!(" UT     {ut}"), bold(MINT));
    write(
        buf,
        row(r, 4),
        &format!(" UMBRA  {:.2}N  {:.2}E", s.center.0, s.center.1),
        fg(TEAL),
    );
    write(
        buf,
        row(r, 5),
        &format!(
            " DUR    {} | W {:.1} km",
            Eclipse::format_dur(s.duration_s),
            s.width_km
        ),
        bold(if ec.annular { AMBER } else { CORAL }),
    );
    write(
        buf,
        row(r, 6),
        &format!(
            " SUN    ALT {:.0}deg  AZ {}",
            s.solar_alt_deg,
            s.solar_az_deg
                .map_or_else(|| "--".into(), |a| format!("{a:.0}deg"))
        ),
        fg(MINT),
    );
    write(
        buf,
        row(r, 7),
        &format!(
            " RATIO  {:.3} ({})",
            s.ratio,
            if s.ratio >= 1.0 {
                "TOTALITY"
            } else {
                "ANNULAR"
            }
        ),
        fg(AMBER),
    );
    let ge = ec.greatest_eclipse;
    let gd = ec.greatest_duration;
    write(buf, row(r, 9), " NASA GSFC BENCHMARKS", bold(TEAL));
    write(
        buf,
        row(r, 10),
        &format!(
            " GE {} ({})",
            Eclipse::format_ut(ge.ut_secs),
            Eclipse::format_dur(ge.duration_s)
        ),
        fg(MINT),
    );
    write(
        buf,
        row(r, 11),
        &format!(
            " GD {} ({})",
            Eclipse::format_ut(gd.ut_secs),
            Eclipse::format_dur(gd.duration_s)
        ),
        fg(AMBER),
    );
    write(buf, row(r, 13), " ECLIPSE CATALOG (F / CLICK)", bold(TEAL));
    draw_catalog_rail(buf, r, demo, cat, ctrl);
    let foot_y = r.height.saturating_sub(1);
    if foot_y > 20 {
        let mode = if ctrl.tour_disabled || ctrl.pinned_step.is_some() {
            " MODE   LOCKED (T) | F EVENT"
        } else {
            " MODE   SWEEP (T LOCK) | F"
        };
        write(buf, row(r, foot_y), mode, fg(TEAL));
    }
}

fn draw_catalog_rail(buf: &mut Buffer, r: Rect, demo: bool, cat: &[Eclipse], ctrl: EclipseCtrl) {
    for (i, item) in cat.iter().enumerate() {
        let y = 14 + i as u16 * 2;
        if y + 2 >= r.height {
            break;
        }
        let active = (ctrl.eclipse_idx % cat.len()) == i;
        let mark = if active { ">" } else { " " };
        let days = item.countdown_days(demo);
        let tag = if days > 0 {
            format!("T-{days}d")
        } else {
            "PAST".into()
        };
        let line = format!(" {mark}{} ({tag})", item.title);
        write(
            buf,
            row(r, y),
            &line,
            if active { theme::selected() } else { fg(MINT) },
        );
        write(
            buf,
            row(r, y + 1),
            &format!("   {}", item.region),
            fg(MUTED),
        );
    }
}

fn pick_header_pill(col: u16, row_y: u16, r: Rect) -> Option<EclipseClick> {
    if row_y != r.y || r.width < 76 {
        return None;
    }
    let x0 = r.x + 28;
    if (x0..x0 + 16).contains(&col) {
        Some(EclipseClick::View(EclipseView::UmbraGlobe3D))
    } else if (x0 + 17..x0 + 32).contains(&col) {
        Some(EclipseClick::View(EclipseView::PathCorridor))
    } else if (x0 + 33..x0 + 49).contains(&col) {
        Some(EclipseClick::View(EclipseView::EclipseOptics))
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

pub(crate) fn pick_click(col: u16, row_y: u16, r: Rect) -> Option<EclipseClick> {
    if let Some(hit) = pick_header_pill(col, row_y, r) {
        return Some(hit);
    }
    let (rel, rail_h) = rail_rel_row(col, row_y, r)?;
    if rel + 1 == rail_h {
        return Some(EclipseClick::ToggleTour);
    }
    if (14..20).contains(&rel) {
        return Some(EclipseClick::Eclipse(((rel - 14) / 2).min(2) as usize));
    }
    None
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    ec: &Eclipse,
    idx: usize,
    ctrl: EclipseCtrl,
) {
    let pal = theme::pal();
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let sig = holo::sig_hash(&[
        0x4543_4C50_5633,
        ctrl.view as u64,
        ctrl.eclipse_idx as u64,
        idx as u64,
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
            draw_gpu_canvas(fb, &pal, st, ec, idx, ctrl, pulse_tick);
        })
    {
        holo::register_rect(area);
        overlay_labels(buf, area, st, ec, idx, ctrl);
        return;
    }
    render_text_fallback(buf, area, st, ec, idx);
}

fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    ec: &Eclipse,
    idx: usize,
    ctrl: EclipseCtrl,
    pulse_tick: u64,
) {
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * TAU).sin();
    match ctrl.view {
        EclipseView::UmbraGlobe3D => draw_umbra_globe(fb, pal, st, ec, idx, ctrl, pulse),
        EclipseView::PathCorridor => draw_path_corridor(fb, pal, ec, idx, pulse),
        EclipseView::EclipseOptics => draw_eclipse_optics(fb, pal, ec, idx, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn eclipse_globe(st: &SceneState, ec: &Eclipse, ctrl: EclipseCtrl, w: f32, h: f32) -> Globe {
    let ge = ec.greatest_eclipse.center;
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 1.8);
    let rad = f64::from((w * 0.28).min(h * 0.41) * zoom);
    let cx = f64::from(w * 0.31);
    let cy = f64::from(h * 0.51);
    let lon = ge.1 + f64::from(st.camera.yaw_off).to_degrees();
    let lat = (ge.0 + f64::from(st.camera.pitch_off).to_degrees() * 0.6).clamp(-78.0, 78.0);
    let mut g = Globe::centered(f64::from(w), f64::from(h), lat, lon, 1.0);
    g.center = (cx, cy);
    g.radius = rad;
    g
}

fn draw_globe_surface(fb: &mut PixelFb, pal: &Palette, g: &Globe) {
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
            0.85
        };
        for px in (x0..x1).step_by(2) {
            let dx = ((px as f64 + 1.0) - cx) / r;
            let r2 = dx * dx + dy * dy;
            if r2 >= 1.0 {
                continue;
            }
            let nz = (1.0 - r2).sqrt();
            let v = add(
                add(scale(g.east, dx), scale(g.north, dy)),
                scale(g.front, nz),
            );
            let lat = v[2].clamp(-1.0, 1.0).asin().to_degrees();
            let lon = v[1].atan2(v[0]).to_degrees();
            let light = (0.18 + 0.12 * dy - 0.08 * dx) as f32;
            let diff = if backdrop_is_land(lat, lon) {
                light + 0.24
            } else {
                light
            };
            let skin = stage25d::lerp_rgb(ocean, sec, diff.clamp(0.0, 1.0));
            let fres = (1.0 - nz).powf(2.1) as f32;
            let rgb = stage25d::scale_rgb(stage25d::lerp_rgb(skin, pri, 0.65 * fres), scan);
            fb.blend_block_u8(px, py, 2, rgb, 255);
        }
    }
    draw_globe_overlays(fb, pal, g);
}

fn draw_globe_overlays(fb: &mut PixelFb, pal: &Palette, g: &Globe) {
    let sec = color_rgb(pal.secondary);
    let pri = color_rgb(pal.primary);
    let (cx, cy) = (g.center.0 as f32, g.center.1 as f32);
    let r = g.radius as f32;
    fb.ring_aa(cx, cy, r, sec, 0.90, 2.8, 0.88, true);
    for k in 0..48 {
        let a = TAU * k as f32 / 48.0;
        let out = if k % 6 == 0 { 1.08 } else { 1.04 };
        fb.line_aa(
            (cx + r * 1.01 * a.cos(), cy + r * 1.01 * a.sin()),
            (cx + r * out * a.cos(), cy + r * out * a.sin()),
            sec,
            0.55,
            1.0,
            0.55,
            true,
        );
    }
    for ring in globe_graticule_rings() {
        for seg in ring.windows(2) {
            if let (Some(a), Some(b)) = (g.project(seg[0]), g.project(seg[1])) {
                fb.line_aa(
                    (a.0 as f32, a.1 as f32),
                    (b.0 as f32, b.1 as f32),
                    sec,
                    0.45,
                    0.8,
                    0.34,
                    true,
                );
            }
        }
    }
    for (_, _, ring) in globe_coast_rings() {
        for seg in ring.windows(2) {
            if let (Some(a), Some(b)) = (g.project(seg[0]), g.project(seg[1])) {
                fb.line_aa(
                    (a.0 as f32, a.1 as f32),
                    (b.0 as f32, b.1 as f32),
                    pri,
                    0.50,
                    1.0,
                    0.56,
                    true,
                );
            }
        }
    }
}

fn draw_globe_eclipse_track(fb: &mut PixelFb, pal: &Palette, g: &Globe, ec: &Eclipse) {
    let col = if ec.annular {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.alert)
    };
    let hi = color_rgb(pal.kernel);
    let proj = |ll: (f64, f64)| {
        g.project(geo_vec(ll.0, ll.1))
            .map(|(x, y)| (x as f32, y as f32))
    };
    for pair in ec.samples.windows(2) {
        if let [Some(a0), Some(b0), Some(b1), Some(a1)] = [
            pair[0].north.and_then(proj),
            pair[1].north.and_then(proj),
            pair[1].south.and_then(proj),
            pair[0].south.and_then(proj),
        ] {
            stage25d::fill_scan_quad(fb, [a0, b0, b1, a1], col, 96);
        }
        if let (Some(a), Some(b)) = (proj(pair[0].center), proj(pair[1].center)) {
            fb.line_aa(a, b, col, 1.15, 2.4, 0.94, true);
        }
    }
    if let Some(ge) = proj(ec.greatest_eclipse.center) {
        fb.ring_aa(ge.0, ge.1, 6.0, hi, 0.85, 2.0, 0.88, true);
    }
}

fn draw_corona_halo(
    fb: &mut PixelFb,
    pal: &Palette,
    center: (f32, f32),
    rad: f32,
    annular: bool,
    pulse: f32,
) {
    let (cx, cy) = center;
    let outer = rad * 2.15;
    let ix0 = (cx - outer).floor().max(0.0) as usize;
    let ix1 = ((cx + outer).ceil() as usize).min(fb.w);
    let iy0 = (cy - outer).floor().max(0.0) as usize;
    let iy1 = ((cy + outer).ceil() as usize).min(fb.h);
    let base_col = if annular {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.primary)
    };
    let hi = color_rgb(pal.kernel);
    let tilt = -0.32 + 0.04 * pulse;
    for py in (iy0..iy1).step_by(2) {
        let dy = py as f32 - cy;
        for px in (ix0..ix1).step_by(2) {
            let dx = px as f32 - cx;
            let dist = dx.hypot(dy);
            if dist < rad * 0.88 || dist > outer {
                continue;
            }
            let ang = dy.atan2(dx) - tilt;
            let streamer = if annular {
                1.0 + 0.18 * (4.0 * ang).cos()
            } else {
                0.55 + 0.72 * ang.cos().powi(2) + 0.22 * (6.0 * ang).cos().max(0.0)
            };
            let falloff = (-(dist - rad) / (rad * 0.42 * streamer)).exp();
            let alpha = (falloff * if annular { 150.0 } else { 185.0 }).min(210.0) as u32;
            if alpha > 4 {
                let col = stage25d::lerp_rgb(base_col, hi, (falloff * 0.75).min(1.0));
                fb.blend_block_u8(px, py, 2, col, alpha);
            }
        }
    }
}

fn draw_corona_optics(
    fb: &mut PixelFb,
    pal: &Palette,
    center: (f32, f32),
    rad: f32,
    ratio: f64,
    annular: bool,
    pulse: f32,
) {
    let (cx, cy) = center;
    let (warn, alert, pri, night, hi) = (
        color_rgb(pal.warn),
        color_rgb(pal.alert),
        color_rgb(pal.primary),
        color_rgb(pal.night_bg),
        color_rgb(pal.kernel),
    );
    draw_corona_halo(fb, pal, center, rad, annular, pulse);
    for k in 0..48 {
        let a = TAU * k as f32 / 48.0 + 0.04 * pulse;
        let eq = (a + 0.32).cos().powi(2);
        let len = rad * (1.24 + if annular { 0.30 } else { 0.68 * eq } + 0.08 * pulse);
        let p0 = (cx + rad * 0.94 * a.cos(), cy + rad * 0.94 * a.sin());
        let p1 = (cx + len * a.cos(), cy + len * a.sin());
        let col = if annular {
            warn
        } else {
            stage25d::lerp_rgb(pri, hi, eq * 0.5)
        };
        fb.line_aa(p0, p1, col, 0.55, 2.0, 0.36 + 0.22 * eq, true);
    }
    // Chromosphere glow rim + solar photosphere edge
    fb.ring_aa(
        cx,
        cy,
        rad,
        if annular { warn } else { hi },
        1.8,
        6.0,
        0.96,
        true,
    );
    let moon_r = (rad * (ratio as f32).clamp(0.84, 1.09)).max(6.0);
    let r2 = moon_r * moon_r;
    let ix0 = (cx - moon_r).floor().max(0.0) as usize;
    let ix1 = ((cx + moon_r).ceil() as usize).min(fb.w);
    let iy0 = (cy - moon_r).floor().max(0.0) as usize;
    let iy1 = ((cy + moon_r).ceil() as usize).min(fb.h);
    for py in iy0..iy1 {
        let dy = py as f32 - cy;
        for px in ix0..ix1 {
            let dx = px as f32 - cx;
            if dx * dx + dy * dy <= r2 {
                fb.set_px(px, py, night[0], night[1], night[2], 255);
            }
        }
    }
    draw_corona_limb_fx(fb, center, rad, moon_r, annular, pulse, warn, alert, hi);
}

#[allow(clippy::too_many_arguments)]
fn draw_corona_limb_fx(
    fb: &mut PixelFb,
    center: (f32, f32),
    rad: f32,
    moon_r: f32,
    annular: bool,
    pulse: f32,
    warn: [u8; 3],
    alert: [u8; 3],
    hi: [u8; 3],
) {
    let (cx, cy) = center;
    if annular {
        let ring_r = (rad + moon_r) * 0.5;
        let thick = ((rad - moon_r) * 0.52).max(1.8);
        fb.ring_aa(cx, cy, ring_r, hi, thick, 4.5, 0.96, true);
        fb.ring_aa(cx, cy, rad, warn, 1.3, 4.2, 0.94, true);
        fb.ring_aa(cx, cy, moon_r, alert, 0.85, 2.0, 0.86, true);
    } else {
        // Chromosphere prominence shimmer + blazing Diamond Ring diffraction star
        fb.ring_aa(cx, cy, moon_r + 1.0, alert, 0.75, 2.8, 0.52, true);
        let ba = -0.68_f32;
        let bx = cx + moon_r * ba.cos();
        let by = cy + moon_r * ba.sin();
        fb.dot_glow(bx, by, hi, 4.2, 18.0 + 4.0 * pulse, 0.98, true);
        use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
        for (ang, len) in [
            (0.0f32, 26.0f32),
            (FRAC_PI_2, 22.0),
            (FRAC_PI_4, 15.0),
            (-FRAC_PI_4, 15.0),
        ] {
            let (s, c) = ang.sin_cos();
            let l = len + 3.0 * pulse;
            fb.line_aa(
                (bx - l * c, by - l * s),
                (bx + l * c, by + l * s),
                hi,
                0.85,
                3.0,
                0.88,
                true,
            );
        }
    }
}

fn draw_umbra_globe(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    ec: &Eclipse,
    idx: usize,
    ctrl: EclipseCtrl,
    pulse: f32,
) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let g = eclipse_globe(st, ec, ctrl, w, h);
    let scope_box = (w * 0.625, h * 0.56, w * 0.34, h * 0.35);
    let key = BackdropKey {
        tag: 431,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            1,
            ctrl.eclipse_idx as u64,
            ctrl.zoom_step as u64,
            u64::from(st.camera.yaw_off.to_bits()),
            u64::from(st.camera.pitch_off.to_bits()),
            u64::from(st.camera.zoom.to_bits()),
        ]),
    };
    cache::get_or_render(fb, key, true, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_globe_surface(fb, pal, &g);
        draw_globe_eclipse_track(fb, pal, &g, ec);
        draw_duration_scope_static(fb, pal, ec, scope_box);
    });
    let timed = ec.timed_samples();
    let s = timed[idx];
    let hi = color_rgb(pal.kernel);
    if let Some((sx, sy)) = g.project(geo_vec(s.center.0, s.center.1)) {
        let (ux, uy) = (sx as f32, sy as f32);
        let pen_r = (16.0 + (s.width_km as f32 / 18.0)).clamp(16.0, 34.0);
        let col = if ec.annular {
            color_rgb(pal.warn)
        } else {
            color_rgb(pal.alert)
        };
        fb.ring_aa(ux, uy, pen_r + 3.0 * pulse, col, 0.85, 2.4, 0.80, true);
        fb.dot_glow(ux, uy, color_rgb(pal.night_bg), 5.0, 7.0, 0.92, false);
        fb.ring_aa(ux, uy, 6.0, hi, 0.95, 2.2, 0.96, true);
    }
    let opt_c = (w * 0.795, h * 0.27);
    let opt_r = (w * 0.074).min(h * 0.128).max(16.0);
    draw_corona_optics(fb, pal, opt_c, opt_r, s.ratio, ec.annular, pulse);
    draw_scope_cursor(fb, pal, timed, idx, scope_box, pulse);
}

fn draw_duration_scope_static(
    fb: &mut PixelFb,
    pal: &Palette,
    ec: &Eclipse,
    pbox: (f32, f32, f32, f32),
) {
    let (x0, y0, w, h) = pbox;
    let edge = color_rgb(pal.edge);
    let col = if ec.annular {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.primary)
    };
    stage25d::fill_scan_quad(
        fb,
        [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)],
        color_rgb(pal.night_bg),
        155,
    );
    for (a, b) in [
        ((x0, y0), (x0 + w, y0)),
        ((x0 + w, y0), (x0 + w, y0 + h)),
        ((x0 + w, y0 + h), (x0, y0 + h)),
        ((x0, y0 + h), (x0, y0)),
    ] {
        fb.line_aa(a, b, edge, 0.65, 0.0, 0.72, false);
    }
    let timed = ec.timed_samples();
    let max_d = timed.iter().map(|s| s.duration_s).fold(60.0_f64, f64::max) * 1.12;
    let denom = (timed.len().max(2) - 1) as f32;
    let mut prev: Option<(f32, f32)> = None;
    for (i, s) in timed.iter().enumerate() {
        let x = x0 + (i as f32 / denom) * w;
        let y = y0 + h - ((s.duration_s / max_d).clamp(0.0, 1.0) as f32) * h * 0.90;
        if let Some(a) = prev {
            stage25d::fill_scan_quad(fb, [a, (x, y), (x, y0 + h), (a.0, y0 + h)], col, 40);
            fb.line_aa(a, (x, y), col, 1.0, 2.0, 0.92, true);
        }
        prev = Some((x, y));
    }
}

fn draw_scope_cursor(
    fb: &mut PixelFb,
    pal: &Palette,
    timed: &[eclipse_data::Sample],
    idx: usize,
    pbox: (f32, f32, f32, f32),
    pulse: f32,
) {
    let (x0, y0, w, h) = pbox;
    let max_d = timed.iter().map(|s| s.duration_s).fold(60.0_f64, f64::max) * 1.12;
    let denom = (timed.len().max(2) - 1) as f32;
    let cx = x0 + (idx as f32 / denom) * w;
    let cy = y0 + h - ((timed[idx].duration_s / max_d).clamp(0.0, 1.0) as f32) * h * 0.90;
    let hi = color_rgb(pal.kernel);
    fb.line_aa(
        (cx, y0),
        (cx, y0 + h),
        color_rgb(pal.reticle),
        0.75,
        2.0,
        0.80,
        true,
    );
    fb.ring_aa(cx, cy, 5.5 + 2.5 * pulse, hi, 0.90, 2.2, 0.94, true);
}

fn corridor_bounds(ec: &Eclipse) -> (f64, f64, f64, f64) {
    let (mut lat0, mut lat1) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut lon0, mut lon1) = (f64::INFINITY, f64::NEG_INFINITY);
    for s in &ec.samples {
        lat0 = lat0.min(s.center.0);
        lat1 = lat1.max(s.center.0);
        lon0 = lon0.min(s.center.1);
        lon1 = lon1.max(s.center.1);
    }
    (
        (lat0 - 12.0).max(-82.0),
        (lat1 + 12.0).min(82.0),
        (lon0 - 14.0).max(-180.0),
        (lon1 + 14.0).min(180.0),
    )
}

fn draw_path_corridor(fb: &mut PixelFb, pal: &Palette, ec: &Eclipse, idx: usize, pulse: f32) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let mbox = (w * 0.04, h * 0.08, w * 0.92, h * 0.82);
    let bounds = corridor_bounds(ec);
    let key = BackdropKey {
        tag: 431,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[
            2,
            ec.samples.len() as u64,
            u64::from(ec.annular),
            ec.date_unix as u64,
        ]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_corridor_static(fb, pal, ec, bounds, mbox);
    });
    let s = ec.timed_samples()[idx];
    let (ux, uy) = map_ll(s.center, bounds, mbox);
    let col = if ec.annular {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.alert)
    };
    let hi = color_rgb(pal.kernel);
    fb.ring_aa(ux, uy, 14.0 + 4.0 * pulse, col, 0.90, 2.4, 0.86, true);
    fb.dot_glow(ux, uy, color_rgb(pal.night_bg), 5.0, 6.5, 0.92, false);
    fb.ring_aa(ux, uy, 6.0, hi, 0.95, 2.2, 0.96, true);
}

fn map_ll(ll: (f64, f64), b: (f64, f64, f64, f64), mbox: (f32, f32, f32, f32)) -> (f32, f32) {
    let (lat0, lat1, lon0, lon1) = b;
    let (x0, y0, w, h) = mbox;
    let u = ((ll.1 - lon0) / (lon1 - lon0).max(1.0)).clamp(0.0, 1.0) as f32;
    let v = ((lat1 - ll.0) / (lat1 - lat0).max(1.0)).clamp(0.0, 1.0) as f32;
    (x0 + u * w, y0 + v * h)
}

fn draw_corridor_static(
    fb: &mut PixelFb,
    pal: &Palette,
    ec: &Eclipse,
    bounds: (f64, f64, f64, f64),
    mbox: (f32, f32, f32, f32),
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
            0.86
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
    draw_corridor_grid(fb, pal, mbox);
    let col = if ec.annular {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.alert)
    };
    for pair in ec.samples.windows(2) {
        if let (Some(an), Some(bn), Some(bs), Some(as_)) =
            (pair[0].north, pair[1].north, pair[1].south, pair[0].south)
        {
            stage25d::fill_scan_quad(
                fb,
                [
                    map_ll(an, bounds, mbox),
                    map_ll(bn, bounds, mbox),
                    map_ll(bs, bounds, mbox),
                    map_ll(as_, bounds, mbox),
                ],
                col,
                95,
            );
        }
        fb.line_aa(
            map_ll(pair[0].center, bounds, mbox),
            map_ll(pair[1].center, bounds, mbox),
            col,
            1.2,
            2.4,
            0.94,
            true,
        );
    }
    let ge = map_ll(ec.greatest_eclipse.center, bounds, mbox);
    fb.ring_aa(
        ge.0,
        ge.1,
        7.0,
        color_rgb(pal.kernel),
        0.90,
        2.2,
        0.92,
        true,
    );
}

fn draw_corridor_grid(fb: &mut PixelFb, pal: &Palette, mbox: (f32, f32, f32, f32)) {
    let (x0, y0, mw, mh) = mbox;
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    for k in 1..6 {
        let f = k as f32 / 6.0;
        fb.line_aa(
            (x0 + f * mw, y0),
            (x0 + f * mw, y0 + mh),
            grid,
            0.45,
            0.0,
            0.34,
            false,
        );
    }
    for k in 1..4 {
        let f = k as f32 / 4.0;
        fb.line_aa(
            (x0, y0 + f * mh),
            (x0 + mw, y0 + f * mh),
            grid,
            0.45,
            0.0,
            0.34,
            false,
        );
    }
    for (a, b) in [
        ((x0, y0), (x0 + mw, y0)),
        ((x0 + mw, y0), (x0 + mw, y0 + mh)),
        ((x0 + mw, y0 + mh), (x0, y0 + mh)),
        ((x0, y0 + mh), (x0, y0)),
    ] {
        fb.line_aa(a, b, edge, 0.70, 0.0, 0.72, false);
    }
}

fn draw_eclipse_optics(fb: &mut PixelFb, pal: &Palette, ec: &Eclipse, idx: usize, pulse: f32) {
    let w = fb.w as f32;
    let h = fb.h as f32;
    let top_box = (w * 0.05, h * 0.09, w * 0.91, h * 0.36);
    let bot_box = (w * 0.05, h * 0.55, w * 0.91, h * 0.36);
    let key = BackdropKey {
        tag: 431,
        w: fb.w.min(u16::MAX as usize) as u16,
        h: fb.h.min(u16::MAX as usize) as u16,
        pal_hash: holo::palette_hash(*pal),
        params: holo::sig_hash(&[3, ec.samples.len() as u64, ec.date_unix as u64]),
    };
    cache::get_or_render(fb, key, false, |fb| {
        fb.fill_bg(color_rgb(pal.panel));
        draw_duration_scope_static(fb, pal, ec, top_box);
        draw_alt_width_static(fb, pal, ec, bot_box);
    });
    let timed = ec.timed_samples();
    draw_scope_cursor(fb, pal, timed, idx, top_box, pulse);
    let denom = (timed.len().max(2) - 1) as f32;
    let cx = bot_box.0 + (idx as f32 / denom) * bot_box.2;
    let ay = bot_box.1 + bot_box.3
        - ((timed[idx].solar_alt_deg / 95.0).clamp(0.0, 1.0) as f32) * bot_box.3 * 0.90;
    let hi = color_rgb(pal.kernel);
    fb.line_aa(
        (cx, bot_box.1),
        (cx, bot_box.1 + bot_box.3),
        color_rgb(pal.reticle),
        0.75,
        2.0,
        0.80,
        true,
    );
    fb.ring_aa(cx, ay, 5.5 + 2.5 * pulse, hi, 0.90, 2.2, 0.94, true);
}

fn draw_alt_width_static(
    fb: &mut PixelFb,
    pal: &Palette,
    ec: &Eclipse,
    pbox: (f32, f32, f32, f32),
) {
    let (x0, y0, w, h) = pbox;
    let edge = color_rgb(pal.edge);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    stage25d::fill_scan_quad(
        fb,
        [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)],
        color_rgb(pal.night_bg),
        155,
    );
    for (a, b) in [
        ((x0, y0), (x0 + w, y0)),
        ((x0 + w, y0), (x0 + w, y0 + h)),
        ((x0 + w, y0 + h), (x0, y0 + h)),
        ((x0, y0 + h), (x0, y0)),
    ] {
        fb.line_aa(a, b, edge, 0.65, 0.0, 0.72, false);
    }
    let timed = ec.timed_samples();
    let max_w = timed.iter().map(|s| s.width_km).fold(100.0_f64, f64::max) * 1.12;
    let denom = (timed.len().max(2) - 1) as f32;
    let mut prev_a: Option<(f32, f32)> = None;
    let mut prev_w: Option<(f32, f32)> = None;
    for (i, s) in timed.iter().enumerate() {
        let x = x0 + (i as f32 / denom) * w;
        let ya = y0 + h - ((s.solar_alt_deg / 95.0).clamp(0.0, 1.0) as f32) * h * 0.90;
        let yw = y0 + h - ((s.width_km / max_w).clamp(0.0, 1.0) as f32) * h * 0.90;
        if let Some(a) = prev_a {
            stage25d::fill_scan_quad(fb, [a, (x, ya), (x, y0 + h), (a.0, y0 + h)], sec, 34);
            fb.line_aa(a, (x, ya), sec, 1.0, 2.0, 0.92, true);
        }
        if let Some(a) = prev_w {
            fb.line_aa(a, (x, yw), warn, 0.90, 1.6, 0.85, true);
        }
        prev_a = Some((x, ya));
        prev_w = Some((x, yw));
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
    _st: &SceneState,
    ec: &Eclipse,
    idx: usize,
    ctrl: EclipseCtrl,
) {
    if area.width < 36 || area.height < 12 {
        return;
    }
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let s = ec.timed_samples()[idx];
    match ctrl.view {
        EclipseView::UmbraGlobe3D => {
            put_lbl(
                buf,
                area,
                2.0,
                1.0,
                &format!("{} — 3D UMBRA GLOBE | DRAG TO ORBIT", ec.title),
                bold(TEAL),
            );
            put_lbl(
                buf,
                area,
                aw * 0.64,
                ah * 0.06,
                if ec.annular {
                    "ANNULAR RING OPTICS"
                } else {
                    "SOLAR CORONA & DIAMOND RING"
                },
                bold(if ec.annular { AMBER } else { MINT }),
            );
            put_lbl(
                buf,
                area,
                aw * 0.64,
                ah * 0.468,
                &format!("MOON/SUN RATIO {:.3}", s.ratio),
                fg(TEAL),
            );
            put_lbl(
                buf,
                area,
                aw * 0.625,
                ah * 0.515,
                "CENTRAL DURATION PROFILE",
                bold(AMBER),
            );
        }
        EclipseView::PathCorridor => {
            overlay_corridor_labels(buf, area, ec, idx);
        }
        EclipseView::EclipseOptics => {
            overlay_optics_labels(buf, area, ec, idx);
        }
    }
}

fn corridor_cities(code: &str) -> &'static [(&'static str, f64, f64)] {
    match code {
        "2027Aug02T" => &[
            ("CADIZ", 36.5, -6.3),
            ("LUXOR", 25.7, 32.6),
            ("MECCA", 21.4, 39.8),
        ],
        "2027Feb06A" => &[
            ("CHILE", -41.5, -73.0),
            ("ARGENTINA", -38.5, -60.0),
            ("GHANA", 5.5, -1.5),
        ],
        _ => &[
            ("MAZATLAN", 23.2, -106.4),
            ("DALLAS", 32.8, -96.8),
            ("NIAGARA", 43.1, -79.1),
        ],
    }
}

fn overlay_corridor_labels(buf: &mut Buffer, area: Rect, ec: &Eclipse, idx: usize) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    put_lbl(
        buf,
        area,
        aw * 0.04,
        ah * 0.04,
        &format!("{} — GROUND TRACK ({})", ec.title, ec.region),
        bold(TEAL),
    );
    let bounds = corridor_bounds(ec);
    let mbox = (aw * 0.04, ah * 0.08, aw * 0.92, ah * 0.82);
    let ge = map_ll(ec.greatest_eclipse.center, bounds, mbox);
    put_lbl(buf, area, ge.0 + 1.4, ge.1 - 1.1, "GE MAX", bold(CORAL));
    for &(name, lat, lon) in corridor_cities(&ec.code) {
        let p = map_ll((lat, lon), bounds, mbox);
        put_lbl(buf, area, p.0 + 1.0, p.1 + 0.9, name, fg(MINT));
    }
    let s = ec.timed_samples()[idx];
    let cur = map_ll(s.center, bounds, mbox);
    let ut = s.ut_secs.map_or_else(|| "--".into(), Eclipse::format_ut);
    put_lbl(buf, area, cur.0 + 1.8, cur.1 - 0.2, &ut, bold(AMBER));
}

fn overlay_optics_labels(buf: &mut Buffer, area: Rect, ec: &Eclipse, idx: usize) {
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let timed = ec.timed_samples();
    let max_d = timed.iter().map(|s| s.duration_s).fold(60.0_f64, f64::max);
    let max_w = timed.iter().map(|s| s.width_km).fold(100.0_f64, f64::max);
    put_lbl(
        buf,
        area,
        aw * 0.05,
        ah * 0.045,
        &format!("CENTRAL DURATION (MAX {})", Eclipse::format_dur(max_d)),
        bold(MINT),
    );
    put_lbl(
        buf,
        area,
        aw * 0.05,
        ah * 0.505,
        &format!("SOLAR ALTITUDE (TEAL 0..90deg) & SHADOW WIDTH (AMBER 0..{max_w:.0}km)"),
        bold(AMBER),
    );
    let s = timed[idx];
    let u = idx as f32 / (timed.len().max(2) - 1) as f32;
    let cx = aw * (0.05 + u * 0.91);
    let tag = format!(
        "{} ({:.0}km)",
        Eclipse::format_dur(s.duration_s),
        s.width_km
    );
    let tx = if u > 0.65 {
        (cx - tag.len() as f32 - 1.5).max(3.0)
    } else {
        cx + 1.5
    };
    put_lbl(buf, area, tx, ah * 0.13, &tag, bold(MINT));
    for k in 0..=3 {
        let f = k as f32 / 3.0;
        let si = ((timed.len() - 1) as f32 * f).round() as usize;
        let lbl = timed[si]
            .ut_secs
            .map_or_else(|| "--".into(), Eclipse::format_ut);
        let x = aw * (0.05 + f * 0.91) - if k == 3 { 11.0 } else { 0.0 };
        put_lbl(buf, area, x, ah * 0.93, &lbl, fg(MUTED));
    }
}

fn render_text_fallback(buf: &mut Buffer, area: Rect, st: &SceneState, ec: &Eclipse, idx: usize) {
    if area.height < 4 || area.width < 20 {
        return;
    }
    let ch = if st.ascii { '*' } else { '•' };
    let s = ec.timed_samples()[idx];
    write(
        buf,
        row(area, 1),
        &format!(" {ch} {} ({})", ec.title, ec.region),
        bold(MINT),
    );
    write(
        buf,
        row(area, 2),
        &format!(
            " {} | {:.1}N {:.1}E | {} | WIDTH {:.0}km",
            s.ut_secs.map_or_else(|| "--".into(), Eclipse::format_ut),
            s.center.0,
            s.center.1,
            Eclipse::format_dur(s.duration_s),
            s.width_km
        ),
        fg(AMBER),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_all_three_eclipse_views_without_panic() {
        let map = BTreeMap::new();
        let track = Tracking::default();
        let st = SceneState::demo_for_test(&map, &track);
        let cat = eclipse_data::catalog();
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 32));
        render(&mut buf, Rect::new(0, 0, 120, 32), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let pal = theme::pal();
        for view in [
            EclipseView::UmbraGlobe3D,
            EclipseView::PathCorridor,
            EclipseView::EclipseOptics,
        ] {
            let ctrl = EclipseCtrl {
                view,
                ..EclipseCtrl::default()
            };
            draw_gpu_canvas(&mut fb, &pal, &st, &cat[0], 40, ctrl, 15);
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
