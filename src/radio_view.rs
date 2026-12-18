//! HOLOCORE v3 NOAA SWPC D-RAP HF Radio Absorption Observatory:
//! interactive 3D Fresnel ionospheric globe & 2D solar-terminator map with
//! live/demo D-RAP attenuation plasma, iso-frequency contours, HF band filter
//! spectrum rail, 24-bit half-block fallback, and strict 7-bit ASCII mode.
use crate::{
    astro,
    holo::{self, color_rgb, fb::PixelFb, geo, kitty, pool, stage25d},
    maps,
    model::{DRAP_BANDS, DrapReport, Snapshot},
    orbit::{Vec3, cross, direction, dot},
    palette::Palette,
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{RadioCtrl, RadioView},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f64::consts::TAU;

const RAIL_W: u16 = 32;
const STALE_SECS: u64 = 15 * 60;
const BAND_NAMES: [&str; 7] = ["160m", "80m", "40m", "30m", "20m", "15m", "10m"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RadioClick {
    View(RadioView),
    Band(usize),
    ToggleSpin,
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

    #[inline(always)]
    fn unproject(&self, nx: f64, ny: f64, nz: f64) -> Vec3 {
        [
            nx * self.east[0] + ny * self.north[0] + nz * self.fwd[0],
            nx * self.east[1] + ny * self.north[1] + nz * self.fwd[1],
            nx * self.east[2] + ny * self.north[2] + nz * self.fwd[2],
        ]
    }
}

fn format_utc(ts: u64, fmt: &str) -> String {
    i64::try_from(ts)
        .ok()
        .and_then(|t| sgp4::chrono::DateTime::from_timestamp(t, 0))
        .map_or_else(|| "--".into(), |t| t.format(fmt).to_string())
}

fn radio_ctrl(st: &SceneState) -> RadioCtrl {
    st.tracking.map(|t| t.radio).unwrap_or_default()
}

pub(crate) fn r_scale(peak_mhz: f32) -> (u8, &'static str, Color) {
    if peak_mhz >= 35.0 {
        (5, "EXTREME", CORAL)
    } else if peak_mhz >= 30.0 {
        (4, "SEVERE", CORAL)
    } else if peak_mhz >= 25.0 {
        (3, "STRONG", CORAL)
    } else if peak_mhz >= 15.0 {
        (2, "MODERATE", AMBER)
    } else if peak_mhz >= 5.0 {
        (1, "MINOR", AMBER)
    } else {
        (0, "NORMAL", MINT)
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let snap = st.snapshots.get("drap");
    let ctrl = radio_ctrl(st);
    let report = snap.and_then(|s| s.drap.as_deref());
    draw_header(buf, r, st, snap, report, ctrl);
    let Some(report) = report else {
        let msg = if snap.is_some_and(|s| s.error.is_some()) {
            " NOAA SWPC D-RAP UNAVAILABLE"
        } else {
            " AWAITING NOAA SWPC D-RAP GRID"
        };
        write(buf, row(r, 2), msg, bold(AMBER));
        return;
    };
    draw_subbar(buf, r, st, report, ctrl);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, report, ctrl);
}

fn draw_header(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: Option<&Snapshot>,
    report: Option<&DrapReport>,
    ctrl: RadioCtrl,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " NOAA D-RAP / HF ABSORPTION", bold(TEAL));
    if r.width >= 58 {
        let x0 = head.x + 29;
        let g_sty = pill_style(ctrl.view == RadioView::Globe3D);
        let m_sty = pill_style(ctrl.view == RadioView::Map2D);
        write(buf, Rect::new(x0, head.y, 10, 1), " 3D GLOBE ", g_sty);
        write(buf, Rect::new(x0 + 11, head.y, 8, 1), " 2D MAP ", m_sty);
    }
    let (badge, color) = status_badge(st, snap, report);
    if r.width >= 76 {
        right(buf, head, &badge, bold(color));
    } else if r.height > 1 {
        write(buf, row(r, 1), &badge, bold(color));
    }
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

fn status_badge(
    st: &SceneState,
    snap: Option<&Snapshot>,
    report: Option<&DrapReport>,
) -> (String, Color) {
    let Some(data) = report else {
        return (" [OFFLINE] ".into(), AMBER);
    };
    let (scale, _, col) = r_scale(data.peak_mhz());
    if st.demo {
        return (format!(" [DEMO] R{scale} MODEL "), AMBER);
    }
    if snap.is_some_and(|s| s.error.is_some()) {
        return (format!(" [CACHED] R{scale} "), AMBER);
    }
    if st.clock > data.valid.saturating_add(STALE_SECS) {
        return (format!(" [STALE] R{scale} "), AMBER);
    }
    (format!(" [LIVE] R{scale} HF "), col)
}

fn draw_subbar(buf: &mut Buffer, r: Rect, st: &SceneState, report: &DrapReport, ctrl: RadioCtrl) {
    if r.height < 3 {
        return;
    }
    let line = row(r, 1);
    let utc = format_utc(report.valid, "%Y-%m-%d %H:%MZ");
    let peak = report.peak_mhz();
    let (plat, plon) = report.peak_location();
    let (scale, label, col) = r_scale(peak);
    let left =
        format!(" VALID {utc} | PEAK {peak:.1} MHz ({plat:+.0},{plon:+.0}) | R{scale} {label}");
    write(buf, line, &left, bold(col));
    if r.width >= 82 {
        let local = report.sample(st.observer.1 as f32, st.observer.2 as f32);
        let filter = match ctrl.active_band_mhz() {
            Some(f) => format!("BAND {f:.1} MHz"),
            None => "ALL BANDS".into(),
        };
        let info = format!(" {filter} / OBS {local:.1} MHz ");
        right(buf, line, &info, fg(TEAL));
    }
}

fn draw_body(buf: &mut Buffer, r: Rect, st: &SceneState, report: &DrapReport, ctrl: RadioCtrl) {
    let wide = r.width >= 96 && r.height >= 16;
    let body_h = r.height.saturating_sub(3);
    let canvas = Rect::new(
        r.x,
        r.y + 2,
        if wide { r.width - RAIL_W } else { r.width },
        body_h,
    );
    render_canvas(buf, canvas, st, report, ctrl);
    if wide {
        let rail = Rect::new(canvas.right(), canvas.y, RAIL_W, canvas.height);
        draw_spectrum_rail(buf, rail, st, report, ctrl);
    }
    let foot = row(r, r.height - 1);
    let hint = if r.width >= 84 {
        " A/D View / W/S Band Filter / T Spin / Drag Orbit / +/- Zoom   |   NOAA D-RAP 1 dB CUTOFF"
    } else {
        " A/D View / W/S Band / T Spin / +/- Zoom"
    };
    write(buf, foot, hint, fg(MUTED));
}

fn draw_spectrum_rail(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    report: &DrapReport,
    ctrl: RadioCtrl,
) {
    write(buf, row(r, 0), " HF BAND BLACKOUT (W/S)", bold(TEAL));
    let all_mark = if ctrl.band_filter == 0 { ">" } else { " " };
    let all_sty = if ctrl.band_filter == 0 {
        theme::selected()
    } else {
        fg(MINT)
    };
    write(
        buf,
        row(r, 1),
        &format!(" {all_mark}ALL BANDS (CONTINUUM)"),
        all_sty,
    );
    draw_band_rows(buf, r, report, ctrl, st.ascii);
    draw_rail_telemetry(buf, r, st, report, ctrl);
}

fn draw_band_rows(buf: &mut Buffer, r: Rect, report: &DrapReport, ctrl: RadioCtrl, ascii: bool) {
    let fill_ch = if ascii { '#' } else { '█' };
    let empty_ch = if ascii { '.' } else { '░' };
    for (i, (&mhz, &name)) in DRAP_BANDS.iter().zip(BAND_NAMES.iter()).enumerate() {
        let y = 2 + i as u16;
        if y + 6 >= r.height {
            break;
        }
        let pct = report.coverage[i];
        let bars = ((pct / 100.0) * 10.0).round() as usize;
        let active = ctrl.band_filter == i + 1;
        let mark = if active { ">" } else { " " };
        let bar: String = (0..10)
            .map(|k| if k < bars { fill_ch } else { empty_ch })
            .collect();
        let line = format!(" {mark}{name:<4} {mhz:4.1}M {bar} {pct:4.1}%");
        let sty = if active {
            theme::selected()
        } else if pct >= 25.0 {
            bold(CORAL)
        } else if pct >= 5.0 {
            fg(AMBER)
        } else {
            fg(MUTED)
        };
        write(buf, row(r, y), &line, sty);
    }
}

fn draw_rail_telemetry(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    report: &DrapReport,
    ctrl: RadioCtrl,
) {
    let base = 10u16;
    if r.height <= base + 6 {
        return;
    }
    let (slat, slon) = astro::subsolar(report.valid);
    let (plat, plon) = report.peak_location();
    let local = report.sample(st.observer.1 as f32, st.observer.2 as f32);
    let (scale, label, col) = r_scale(report.peak_mhz());
    write(buf, row(r, base), " IONOSPHERE TELEMETRY", bold(TEAL));
    write(
        buf,
        row(r, base + 1),
        &format!(" SCALE  R{scale} {label}"),
        bold(col),
    );
    write(
        buf,
        row(r, base + 2),
        &format!(" SUN    {slat:+5.1}, {slon:+6.1}"),
        fg(AMBER),
    );
    write(
        buf,
        row(r, base + 3),
        &format!(" PEAK   {:.1}M ({plat:+.0},{plon:+.0})", report.peak_mhz()),
        fg(CORAL),
    );
    let obs_sty = if local >= 10.0 {
        bold(CORAL)
    } else if local >= 1.0 {
        fg(AMBER)
    } else {
        fg(MINT)
    };
    write(
        buf,
        row(r, base + 4),
        &format!(" OBS    {local:.1} MHz 1dB CUT"),
        obs_sty,
    );
    write(
        buf,
        row(r, base + 5),
        &format!(
            " SITE   {}",
            st.observer.0.chars().take(22).collect::<String>()
        ),
        fg(MUTED),
    );
    let spin = if ctrl.auto_spin {
        " ORBIT  AUTO-SPIN (T LOCK)"
    } else {
        " ORBIT  LOCKED (T SPIN)"
    };
    write(buf, row(r, r.height.saturating_sub(1)), spin, fg(TEAL));
}

/// Mouse click hit-testing for header mode pills, band filter rows, and spin toggle.
pub(crate) fn pick_click(col: u16, row_y: u16, r: Rect) -> Option<RadioClick> {
    if row_y == r.y && r.width >= 58 {
        let x0 = r.x + 29;
        if col >= x0 && col < x0 + 10 {
            return Some(RadioClick::View(RadioView::Globe3D));
        }
        if col >= x0 + 11 && col < x0 + 19 {
            return Some(RadioClick::View(RadioView::Map2D));
        }
    }
    let wide = r.width >= 96 && r.height >= 16;
    if !wide {
        return None;
    }
    let rail_x = r.right().saturating_sub(RAIL_W);
    if col < rail_x || row_y < r.y + 2 || row_y + 1 >= r.bottom() {
        return None;
    }
    let rel = row_y - (r.y + 2);
    if rel == 1 {
        return Some(RadioClick::Band(0));
    }
    if (2..=8).contains(&rel) {
        return Some(RadioClick::Band((rel - 1) as usize));
    }
    if rel + 1 == r.height.saturating_sub(3) {
        return Some(RadioClick::ToggleSpin);
    }
    None
}

fn render_canvas(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    report: &DrapReport,
    ctrl: RadioCtrl,
) {
    let pal = theme::pal();
    let spin_tick = if ctrl.view == RadioView::Globe3D && ctrl.auto_spin {
        stage25d::anim_step(st.tick, 1440)
    } else {
        0
    };
    let pulse_tick = stage25d::anim_step(st.tick, 60);
    let sig = holo::sig_hash(&[
        0x4452_4150_5633,
        report.valid,
        report.signature,
        ctrl.view as u64,
        ctrl.band_filter as u64,
        ctrl.zoom_step as u64,
        spin_tick,
        pulse_tick,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        u64::from(st.camera.zoom.to_bits()),
        u64::from(holo::palette_hash(pal)),
    ]);
    if !st.ascii
        && !st.reduced_color
        && kitty::render_panel(area, sig, |fb| {
            draw_gpu_canvas(fb, &pal, st, report, ctrl, spin_tick, pulse_tick);
        })
    {
        holo::register_rect(area);
        return;
    }
    if !st.ascii && !st.reduced_color {
        render_halfblock_map(buf, area, &pal, st, report, ctrl);
    } else {
        render_ascii_map(buf, area, st, report, ctrl);
    }
}

/// 5-stop monotonic thermal transfer LUT derived exclusively from `theme::pal()`.
fn build_plasma_lut(pal: &Palette) -> [[u8; 3]; 256] {
    let s0 = color_rgb(pal.night_bg);
    let s1 = color_rgb(pal.secondary);
    let s2 = color_rgb(pal.primary);
    let s3 = color_rgb(pal.warn);
    let s4 = color_rgb(pal.alert);
    let s5 = color_rgb(pal.kernel);
    std::array::from_fn(|i| {
        let t = i as f32 / 255.0;
        if t < 0.16 {
            stage25d::lerp_rgb(s0, s1, t / 0.16)
        } else if t < 0.42 {
            stage25d::lerp_rgb(s1, s2, (t - 0.16) / 0.26)
        } else if t < 0.68 {
            stage25d::lerp_rgb(s2, s3, (t - 0.42) / 0.26)
        } else if t < 0.88 {
            stage25d::lerp_rgb(s3, s4, (t - 0.68) / 0.20)
        } else {
            stage25d::lerp_rgb(s4, s5, (t - 0.88) / 0.12)
        }
    })
}

fn shade_drap_pixel(
    base: [u8; 3],
    mhz: f32,
    lut: &[[u8; 3]; 256],
    band_mhz: Option<f32>,
    hi: [u8; 3],
) -> [u8; 3] {
    if mhz <= 0.8 {
        return base;
    }
    let norm = ((mhz - 0.8) / 34.2).clamp(0.0, 1.0);
    let lut_rgb = lut[(norm * 255.0).round() as usize];
    let (alpha, boost) = match band_mhz {
        Some(cut) if (mhz - cut).abs() < 0.70 => (0.94, 0.52),
        Some(cut) if mhz >= cut => (0.42 + 0.48 * norm.sqrt(), 0.10),
        Some(_) => (0.08 + 0.14 * norm, 0.0),
        None => {
            let contour = is_iso_contour(mhz);
            let a = (norm.powf(0.85) * 0.86).clamp(0.0, 0.88);
            (a, if contour { 0.28 } else { 0.0 })
        }
    };
    let blended = stage25d::lerp_rgb(base, lut_rgb, alpha);
    if boost > 0.01 {
        stage25d::lerp_rgb(blended, hi, boost)
    } else {
        blended
    }
}

#[inline(always)]
fn is_iso_contour(mhz: f32) -> bool {
    [7.0f32, 14.0, 21.0, 28.0]
        .iter()
        .any(|&level| (mhz - level).abs() < 0.35)
}

fn draw_gpu_canvas(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    report: &DrapReport,
    ctrl: RadioCtrl,
    spin_tick: u64,
    pulse_tick: u64,
) {
    fb.fill_bg(color_rgb(pal.panel));
    let lut = build_plasma_lut(pal);
    let pulse = 0.5 + 0.5 * ((pulse_tick as f32 / 60.0) * std::f32::consts::TAU).sin();
    match ctrl.view {
        RadioView::Globe3D => draw_globe_3d(fb, pal, st, report, ctrl, &lut, spin_tick, pulse),
        RadioView::Map2D => draw_map_2d(fb, pal, st, report, ctrl, &lut, pulse),
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

#[allow(clippy::too_many_arguments)]
fn draw_globe_3d(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    report: &DrapReport,
    ctrl: RadioCtrl,
    lut: &[[u8; 3]; 256],
    spin_tick: u64,
    pulse: f32,
) {
    let (w, h) = (fb.w as f32, fb.h as f32);
    let zoom = (ctrl.zoom_factor() * st.camera.zoom).clamp(0.75, 2.4);
    let rad = (w.min(h) * 0.43 * zoom).max(16.0);
    let (slat, slon) = astro::subsolar(report.valid);
    let spin_deg = if ctrl.auto_spin {
        (spin_tick as f64 / 1440.0) * 360.0
    } else {
        0.0
    };
    let cam_lon = slon + spin_deg + f64::from(st.camera.yaw_off.to_degrees());
    let cam_lat = (slat * 0.45 - f64::from(st.camera.pitch_off.to_degrees())).clamp(-68.0, 68.0);
    let cam = GlobeCam::new(cam_lat, cam_lon, w * 0.5, h * 0.5, rad);
    let sun = astro::subsolar_vec(report.valid);
    draw_globe_stars(fb, pal, cam);
    rasterize_globe_surface(fb, pal, report, ctrl.active_band_mhz(), lut, cam, sun);
    draw_globe_vectors(fb, pal, cam);
    fb.ring_aa(
        cam.cx,
        cam.cy,
        rad + 0.5,
        color_rgb(pal.primary),
        0.9,
        3.6,
        0.85,
        true,
    );
    draw_globe_markers(fb, pal, st, report, cam, pulse);
}

fn draw_globe_stars(fb: &mut PixelFb, pal: &Palette, cam: GlobeCam) {
    let dim = color_rgb(pal.muted);
    let grid = color_rgb(pal.grid);
    let r2_limit = (cam.rad + 4.0) * (cam.rad + 4.0);
    let mut s = 0x5241_4449_4F33u64;
    for _ in 0..72 {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = ((s >> 33) as usize) % fb.w.max(1);
        let y = ((s >> 17) as usize) % fb.h.max(1);
        let dx = x as f32 - cam.cx;
        let dy = y as f32 - cam.cy;
        if dx * dx + dy * dy > r2_limit {
            let col = if (s & 3) == 0 { grid } else { dim };
            fb.blend_over(x, y, col, 0.48);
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

fn rasterize_globe_surface(
    fb: &mut PixelFb,
    pal: &Palette,
    report: &DrapReport,
    band_mhz: Option<f32>,
    lut: &[[u8; 3]; 256],
    cam: GlobeCam,
    sun: Vec3,
) {
    let ocean = color_rgb(pal.night_bg);
    let lit_ocean = stage25d::lerp_rgb(ocean, color_rgb(pal.secondary), 0.14);
    let rim = color_rgb(pal.primary);
    let hi = color_rgb(pal.kernel);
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
                    let wvec = cam.unproject(nx, ny, nz);
                    let lat = wvec[2].clamp(-1.0, 1.0).asin().to_degrees();
                    let lon = wvec[1].atan2(wvec[0]).to_degrees();
                    let sun_k = ((dot(wvec, sun) + 0.14) / 0.55).clamp(0.0, 1.0) as f32;
                    let base = stage25d::scale_rgb(
                        stage25d::lerp_rgb(ocean, lit_ocean, sun_k),
                        0.55 + 0.45 * nz as f32,
                    );
                    let mhz = report.sample(lat as f32, lon as f32);
                    let mut col = shade_drap_pixel(base, mhz, lut, band_mhz, hi);
                    let fres = ((1.0 - nz) as f32).powf(2.6) * 0.44;
                    col = stage25d::lerp_rgb(col, rim, fres);
                    write_2x2(stripe, stride, width, px, ly, col);
                }
            }
        },
    );
}

fn draw_globe_vectors(fb: &mut PixelFb, pal: &Palette, cam: GlobeCam) {
    let grid = color_rgb(pal.grid);
    let coast = stage25d::lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.text), 0.48);
    for ring in maps::globe_graticule_rings() {
        draw_front_polyline(fb, cam, ring, grid, 0.45, 0.28);
    }
    for (center, sin_rad, pts) in maps::globe_coast_rings() {
        if dot(*center, cam.fwd) < -*sin_rad - 0.05 {
            continue;
        }
        draw_front_polyline(fb, cam, pts, coast, 0.75, 0.78);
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

fn draw_globe_markers(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    report: &DrapReport,
    cam: GlobeCam,
    pulse: f32,
) {
    let (slat, slon) = astro::subsolar(report.valid);
    let (sx, sy, sz) = cam.project(direction(slat, slon));
    if sz > 0.02 {
        let amber = color_rgb(pal.warn);
        let hi = color_rgb(pal.kernel);
        fb.ring_aa(sx, sy, 6.0 + 3.0 * pulse, amber, 0.85, 2.6, 0.85, true);
        fb.ring_aa(sx, sy, 13.0 + 4.0 * pulse, amber, 0.55, 1.8, 0.42, true);
        fb.dot_glow(sx, sy, hi, 1.8, 5.0, 0.92, true);
    }
    let (plat, plon) = report.peak_location();
    let (px, py, pz) = cam.project(direction(f64::from(plat), f64::from(plon)));
    if pz > 0.02 && report.peak_mhz() >= 1.0 {
        let danger = color_rgb(pal.alert);
        let hi = color_rgb(pal.kernel);
        fb.ring_aa(px, py, 9.0, danger, 0.8, 2.4, 0.86, true);
        fb.line_aa((px - 12.0, py), (px - 5.0, py), hi, 0.7, 1.4, 0.85, true);
        fb.line_aa((px + 5.0, py), (px + 12.0, py), hi, 0.7, 1.4, 0.85, true);
        fb.line_aa((px, py - 12.0), (px, py - 5.0), hi, 0.7, 1.4, 0.85, true);
        fb.line_aa((px, py + 5.0), (px, py + 12.0), hi, 0.7, 1.4, 0.85, true);
    }
    let (ox, oy, oz) = cam.project(direction(st.observer.1, st.observer.2));
    if oz > 0.02 {
        let mint = color_rgb(pal.primary);
        let hi = color_rgb(pal.kernel);
        fb.dot_glow(ox, oy, mint, 1.5, 4.5, 0.9, true);
        fb.pixel_blip(ox, oy, mint, hi, 1);
    }
}

fn map_bounds(fb: &PixelFb) -> (f32, f32, f32, f32) {
    let pad_x = (fb.w as f32 * 0.03).clamp(6.0, 18.0);
    let pad_y = (fb.h as f32 * 0.05).clamp(6.0, 18.0);
    let mw = (fb.w as f32 - 2.0 * pad_x).max(16.0);
    let mh = (fb.h as f32 - 2.0 * pad_y).max(16.0);
    (pad_x, pad_y, mw, mh)
}

#[inline(always)]
fn map_xy(lat: f64, lon: f64, box_rect: (f32, f32, f32, f32)) -> (f32, f32) {
    let (x0, y0, mw, mh) = box_rect;
    let u = ((lon + 180.0) / 360.0).clamp(0.0, 1.0) as f32;
    let v = ((90.0 - lat) / 180.0).clamp(0.0, 1.0) as f32;
    (x0 + u * mw, y0 + v * mh)
}

fn draw_map_2d(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    report: &DrapReport,
    ctrl: RadioCtrl,
    lut: &[[u8; 3]; 256],
    pulse: f32,
) {
    let mbox = map_bounds(fb);
    let sun = astro::subsolar_vec(report.valid);
    rasterize_map_2d(fb, pal, report, ctrl.active_band_mhz(), lut, mbox, sun);
    draw_map_2d_vectors(fb, pal, report, mbox);
    draw_map_2d_markers(fb, pal, st, report, mbox, pulse);
}

fn rasterize_map_2d(
    fb: &mut PixelFb,
    pal: &Palette,
    report: &DrapReport,
    band_mhz: Option<f32>,
    lut: &[[u8; 3]; 256],
    mbox: (f32, f32, f32, f32),
    sun: Vec3,
) {
    let (mx0, my0, mw, mh) = mbox;
    let x0 = ((mx0.floor() as usize).min(fb.w)) & !1;
    let x1 = ((mx0 + mw).ceil() as usize).min(fb.w);
    let y0 = ((my0.floor() as usize).min(fb.h)) & !1;
    let y1 = ((my0 + mh).ceil() as usize).min(fb.h);
    let slice_y1 = (y1 + 1).min(fb.h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let ocean = color_rgb(pal.night_bg);
    let day_ocean = stage25d::lerp_rgb(ocean, color_rgb(pal.secondary), 0.14);
    let hi = color_rgb(pal.kernel);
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
                let lat = 90.0 - ((py as f64 + 1.0 - f64::from(my0)) / f64::from(mh)) * 180.0;
                let (slat, clat) = lat.to_radians().sin_cos();
                for px in (x0..x1).step_by(2) {
                    let lon = -180.0 + ((px as f64 + 1.0 - f64::from(mx0)) / f64::from(mw)) * 360.0;
                    let (slon, clon) = lon.to_radians().sin_cos();
                    let sun_dot = clon * clat * sun[0] + slon * clat * sun[1] + slat * sun[2];
                    let day = ((sun_dot + 0.14) / 0.55).clamp(0.0, 1.0) as f32;
                    let base = stage25d::lerp_rgb(stage25d::scale_rgb(ocean, 0.72), day_ocean, day);
                    let mhz = report.sample(lat as f32, lon as f32);
                    let col = shade_drap_pixel(base, mhz, lut, band_mhz, hi);
                    write_2x2(stripe, stride, width, px, ly, col);
                }
            }
        },
    );
}

fn draw_map_2d_vectors(
    fb: &mut PixelFb,
    pal: &Palette,
    report: &DrapReport,
    mbox: (f32, f32, f32, f32),
) {
    let grid = color_rgb(pal.grid);
    let coast = stage25d::lerp_rgb(color_rgb(pal.secondary), color_rgb(pal.text), 0.48);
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
            fb.line_aa(a, b, coast, 0.75, 0.0, 0.78, false);
        }
    }
    let term = astro::terminator_points(report.valid, 120);
    let amber = color_rgb(pal.warn);
    for (i, pair) in term.windows(2).enumerate() {
        if i % 2 == 0 && (pair[0].1 - pair[1].1).abs() < 90.0 {
            let a = map_xy(pair[0].0, pair[0].1, mbox);
            let b = map_xy(pair[1].0, pair[1].1, mbox);
            fb.line_aa(a, b, amber, 0.75, 1.6, 0.68, true);
        }
    }
}

fn draw_map_2d_markers(
    fb: &mut PixelFb,
    pal: &Palette,
    st: &SceneState,
    report: &DrapReport,
    mbox: (f32, f32, f32, f32),
    pulse: f32,
) {
    let (slat, slon) = astro::subsolar(report.valid);
    let (sx, sy) = map_xy(slat, slon, mbox);
    let amber = color_rgb(pal.warn);
    let hi = color_rgb(pal.kernel);
    fb.ring_aa(sx, sy, 6.0 + 3.0 * pulse, amber, 0.85, 2.4, 0.88, true);
    fb.dot_glow(sx, sy, hi, 1.8, 4.5, 0.9, true);
    if report.peak_mhz() >= 1.0 {
        let (plat, plon) = report.peak_location();
        let (px, py) = map_xy(f64::from(plat), f64::from(plon), mbox);
        fb.ring_aa(px, py, 9.0, color_rgb(pal.alert), 0.8, 2.2, 0.86, true);
    }
    let (ox, oy) = map_xy(st.observer.1, st.observer.2, mbox);
    let mint = color_rgb(pal.primary);
    fb.dot_glow(ox, oy, mint, 1.5, 4.0, 0.9, true);
    fb.pixel_blip(ox, oy, mint, hi, 1);
}

fn render_halfblock_map(
    buf: &mut Buffer,
    area: Rect,
    pal: &Palette,
    st: &SceneState,
    report: &DrapReport,
    ctrl: RadioCtrl,
) {
    let lut = build_plasma_lut(pal);
    let mask = geo::land_mask();
    let ocean = color_rgb(pal.night_bg);
    let land = stage25d::lerp_rgb(ocean, color_rgb(pal.secondary), 0.30);
    let hi = color_rgb(pal.kernel);
    let sun = astro::subsolar_vec(report.valid);
    let rows = usize::from(area.height) * 2;
    let cols = usize::from(area.width);
    if rows == 0 || cols == 0 {
        return;
    }
    for cy in 0..usize::from(area.height) {
        for cx in 0..cols {
            let lon = -180.0 + ((cx as f64 + 0.5) / cols as f64) * 360.0;
            let lat_t = 90.0 - (((cy * 2) as f64 + 0.5) / rows as f64) * 180.0;
            let lat_b = 90.0 - (((cy * 2 + 1) as f64 + 0.5) / rows as f64) * 180.0;
            let top = sample_cell_rgb(
                mask,
                report,
                ctrl.active_band_mhz(),
                &lut,
                sun,
                ocean,
                land,
                hi,
                lat_t,
                lon,
            );
            let bot = sample_cell_rgb(
                mask,
                report,
                ctrl.active_band_mhz(),
                &lut,
                sun,
                ocean,
                land,
                hi,
                lat_b,
                lon,
            );
            if let Some(cell) = buf.cell_mut((area.x + cx as u16, area.y + cy as u16)) {
                cell.set_char('▀')
                    .set_fg(Color::Rgb(top[0], top[1], top[2]))
                    .set_bg(Color::Rgb(bot[0], bot[1], bot[2]));
            }
        }
    }
    overlay_text_markers(buf, area, st, report);
}

#[allow(clippy::too_many_arguments)]
fn sample_cell_rgb(
    mask: &[u64; 1013],
    report: &DrapReport,
    band_mhz: Option<f32>,
    lut: &[[u8; 3]; 256],
    sun: Vec3,
    ocean: [u8; 3],
    land: [u8; 3],
    hi: [u8; 3],
    lat: f64,
    lon: f64,
) -> [u8; 3] {
    let lat_i = ((89.5 - lat).round() as isize).clamp(0, 179) as usize;
    let lon_i = ((lon + 179.5).round() as isize).rem_euclid(360) as usize;
    let day = 0.42 + 0.58 * ((dot(direction(lat, lon), sun) + 0.14) / 0.55).clamp(0.0, 1.0) as f32;
    let base = stage25d::scale_rgb(
        if geo::mask_is_land(mask, lat_i, lon_i) {
            land
        } else {
            ocean
        },
        day,
    );
    shade_drap_pixel(
        base,
        report.sample(lat as f32, lon as f32),
        lut,
        band_mhz,
        hi,
    )
}

fn render_ascii_map(
    buf: &mut Buffer,
    area: Rect,
    st: &SceneState,
    report: &DrapReport,
    ctrl: RadioCtrl,
) {
    const RAMP: &[u8] = b" .:-=+*#%@";
    let cols = usize::from(area.width);
    let rows = usize::from(area.height);
    if cols == 0 || rows == 0 {
        return;
    }
    let cut = ctrl.active_band_mhz().unwrap_or(0.0);
    for cy in 0..rows {
        let lat = 90.0 - ((cy as f64 + 0.5) / rows as f64) * 180.0;
        for cx in 0..cols {
            let lon = -180.0 + ((cx as f64 + 0.5) / cols as f64) * 360.0;
            let mhz = report.sample(lat as f32, lon as f32);
            let idx = if mhz < cut {
                0
            } else {
                ((mhz / 35.0).clamp(0.0, 1.0) * (RAMP.len() - 1) as f32).round() as usize
            };
            if let Some(cell) = buf.cell_mut((area.x + cx as u16, area.y + cy as u16)) {
                cell.set_char(RAMP[idx] as char).set_fg(Color::White);
            }
        }
    }
    overlay_text_markers(buf, area, st, report);
}

fn overlay_text_markers(buf: &mut Buffer, area: Rect, st: &SceneState, report: &DrapReport) {
    let (slat, slon) = astro::subsolar(report.valid);
    let (plat, plon) = report.peak_location();
    for (lat, lon, ch, col) in [
        (slat, slon, 'S', AMBER),
        (f64::from(plat), f64::from(plon), 'P', CORAL),
        (st.observer.1, st.observer.2, 'O', MINT),
    ] {
        let x = area.x + (((lon + 180.0) / 360.0).clamp(0.0, 0.999) * f64::from(area.width)) as u16;
        let y = area.y + (((90.0 - lat) / 180.0).clamp(0.0, 0.999) * f64::from(area.height)) as u16;
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_char(ch).set_fg(theme::ink(col));
        }
    }
}

/// Keeps `TAU` referenced for deterministic phase math across platforms.
#[allow(dead_code)]
fn _phase_angle(step: u64, period: u64) -> f64 {
    TAU * (step % period.max(1)) as f64 / period.max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Tracking;
    use std::collections::BTreeMap;

    #[test]
    fn renders_gpu_and_ascii_without_panic() {
        let mut snap = Snapshot::default();
        crate::providers::demo_drap(&mut snap, 7);
        let mut map = BTreeMap::new();
        map.insert("drap".to_string(), snap);
        let mut track = Tracking::default();
        track.radio.band_filter = 4;
        let st = SceneState::demo_for_test(&map, &track);
        let mut buf = Buffer::empty(Rect::new(0, 0, 110, 30));
        render(&mut buf, Rect::new(0, 0, 110, 30), &st);
        let mut fb = PixelFb::default();
        fb.resize_clear(480, 260);
        let report = map["drap"].drap.as_deref().unwrap();
        let pal = theme::pal();
        let lut = build_plasma_lut(&pal);
        draw_globe_3d(&mut fb, &pal, &st, report, track.radio, &lut, 12, 0.5);
        assert!(
            fb.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] > 40 || p[1] > 40)
        );
        draw_map_2d(&mut fb, &pal, &st, report, track.radio, &lut, 0.5);
        assert!(fb.rgba.as_chunks::<4>().0.iter().any(|p| p[2] > 40));
    }
}
