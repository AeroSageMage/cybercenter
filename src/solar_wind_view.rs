//! HOLOCORE Upstream Solar-Wind Scope: dual-chamber IMF Bz (nT) & Proton Pdyn (nPa).
//! Renders inside a single static-cached Kitty GPU slot (0 B/frame steady-state) with
//! 2.5D extruded holographic ribbons, honest gap breaks, and strict Braille/ASCII fallback.
use crate::{
    holo::{
        self,
        braille::{self, BrailleGrid},
        color_rgb,
        fb::{self, PixelFb},
        kitty, stage25d,
    },
    model::{Snapshot, SolarWind},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, EDGE, GRID, MINT, MUTED, TEAL, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

const GUTTER_W: u16 = 5;
const BZ_SOUTH_ALERT: f64 = -5.0;
const PDYN_SHOCK_ALERT: f64 = 5.0;
const SIG_DOMAIN: u64 = 8273;

#[derive(Clone, Copy, Debug)]
struct ScopeScales {
    bz_lim: f64,
    pd_max: f64,
}

#[derive(Clone, Copy, Debug)]
struct ChamberGeom {
    x0: f32,
    x1: f32,
    split_y: f32,
    bz_top: f32,
    bz_bot: f32,
    bz_zero: f32,
    pd_top: f32,
    pd_bot: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct BzSeg {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    south: bool,
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, state: &SceneState, s: &Snapshot) {
    if r.width < 12 || r.height < 6 {
        return;
    }
    let is_demo = state.demo || s.source.starts_with("LOCAL DISPLAY DATA");
    render_header(buf, r, is_demo);
    let Some(wind) = s.solar_wind.as_deref() else {
        write(buf, row(r, 1), " Awaiting NOAA Geospace L1", fg(MUTED));
        return;
    };
    if wind.minutes.is_empty() {
        write(buf, row(r, 1), " Geospace stream empty", fg(MUTED));
        return;
    }
    let scales = compute_scales(wind);
    render_readout(buf, r, wind);
    let plot_h = r.height.saturating_sub(3);
    let plot_w = r.width.saturating_sub(GUTTER_W);
    if plot_h < 2 || plot_w < 4 {
        return;
    }
    let bz_rows = (plot_h / 2).max(1);
    render_gutter(buf, r, plot_h, bz_rows, scales);
    let plot = Rect::new(r.x + GUTTER_W, r.y + 2, plot_w, plot_h);
    let bz_ratio = f32::from(bz_rows) / f32::from(plot_h);
    let sig = scope_sig(wind, bz_rows, plot_h, holo::palette_hash(theme::pal()));
    let gpu_drawn = kitty::render_panel_raw(plot, sig, |pix| {
        render_gpu(pix, wind, scales, bz_ratio);
    });
    if gpu_drawn {
        holo::register_rect(plot);
    } else {
        braille::with_braille(plot, buf, state.ascii, state.reduced_color, |grid| {
            render_braille(grid, wind, scales, f64::from(bz_ratio));
        });
    }
    render_footer(buf, r, plot, wind);
}

fn render_header(buf: &mut Buffer, r: Rect, is_demo: bool) {
    let hdr = row(r, 0);
    theme::fill(buf, hdr, BAR);
    let title = if r.width >= 48 {
        " UPSTREAM WIND / L1"
    } else {
        " UPSTREAM WIND"
    };
    write(buf, hdr, title, bold(TEAL));
    let badge = match (is_demo, r.width >= 46) {
        (true, _) => "DEMO ",
        (false, true) => "NOAA GEOSPACE ",
        (false, false) => "GEOSPACE ",
    };
    let bw = badge.len() as u16;
    if r.width > title.len() as u16 + bw + 1 {
        let bx = r.right() - bw;
        write(buf, Rect::new(bx, r.y, bw, 1), badge, fg(MUTED));
    }
}

fn render_readout(buf: &mut Buffer, r: Rect, wind: &SolarWind) {
    let last = wind.minutes.last().copied().unwrap_or_default();
    let y = r.y + 1;
    let wide = r.width >= 44;
    let mut x = r.x;
    let max_x = r.right();
    x = put_span(
        buf,
        x,
        y,
        max_x,
        if wide { " IMF Bz " } else { " Bz " },
        fg(MUTED),
    );
    let (bz_txt, bz_col) = fmt_bz(last.bz_nt);
    x = put_span(buf, x, y, max_x, &bz_txt, bold(bz_col));
    if last.bz_nt.is_some_and(|v| v < BZ_SOUTH_ALERT) {
        let tag = if wide { " SOUTH" } else { " S" };
        x = put_span(buf, x, y, max_x, tag, bold(CORAL));
    }
    let sep = if wide { " | Pdyn " } else { " | P " };
    x = put_span(buf, x, y, max_x, sep, fg(MUTED));
    let (pd_txt, pd_col) = fmt_pdyn(last.pressure_npa);
    put_span(buf, x, y, max_x, &pd_txt, bold(pd_col));
}

fn put_span(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    max_x: u16,
    text: &str,
    style: ratatui::style::Style,
) -> u16 {
    let avail = max_x.saturating_sub(x);
    if avail == 0 {
        return x;
    }
    write(buf, Rect::new(x, y, avail, 1), text, style);
    x.saturating_add(text.len() as u16).min(max_x)
}

fn fmt_bz(v: Option<f64>) -> (String, Color) {
    match v {
        Some(bz) if bz < BZ_SOUTH_ALERT => (format!("{bz:+.1}nT"), CORAL),
        Some(bz) if bz < 0.0 => (format!("{bz:+.1}nT"), AMBER),
        Some(bz) => (format!("{bz:+.1}nT"), MINT),
        None => ("--".into(), MUTED),
    }
}

fn fmt_pdyn(v: Option<f64>) -> (String, Color) {
    match v {
        Some(p) if p >= PDYN_SHOCK_ALERT => (format!("{p:.1}nPa"), CORAL),
        Some(p) => (format!("{p:.1}nPa"), AMBER),
        None => ("--".into(), MUTED),
    }
}

fn render_gutter(buf: &mut Buffer, r: Rect, plot_h: u16, bz_rows: u16, s: ScopeScales) {
    let gx = r.x;
    let gy = r.y + 2;
    let put = |buf: &mut Buffer, dy: u16, txt: &str, col: Color| {
        if dy < plot_h {
            write(buf, Rect::new(gx, gy + dy, GUTTER_W, 1), txt, fg(col));
        }
    };
    put(buf, 0, &format!("{:+4.0}", s.bz_lim), MINT);
    if bz_rows >= 5 {
        put(buf, 1, "  nT", MUTED);
    }
    if bz_rows >= 3 {
        put(buf, bz_rows / 2, "   0", MUTED);
    }
    if bz_rows >= 2 {
        put(buf, bz_rows - 1, &format!("{:+4.0}", -s.bz_lim), CORAL);
    }
    let pd_rows = plot_h.saturating_sub(bz_rows);
    put(buf, bz_rows, &format!("{:4.0}", s.pd_max), AMBER);
    if pd_rows >= 4 {
        put(buf, bz_rows + 1, " nPa", MUTED);
    }
    if pd_rows >= 2 {
        put(buf, plot_h - 1, "   0", MUTED);
    }
}

fn render_footer(buf: &mut Buffer, r: Rect, plot: Rect, wind: &SolarWind) {
    let y = r.y + r.height - 1;
    let left = "-60m";
    write(buf, Rect::new(plot.x, y, plot.width, 1), left, fg(MUTED));
    let right = if plot.width >= 28 {
        format!("NOW {}", utc_hhmm(wind.end()))
    } else {
        "NOW".into()
    };
    let rw = right.len() as u16;
    if plot.width > left.len() as u16 + rw + 2 {
        let rx = plot.right() - rw;
        write(buf, Rect::new(rx, y, rw, 1), &right, fg(MUTED));
        let mid = "-30m";
        let mw = mid.len() as u16;
        let mx = plot.x + plot.width / 2 - mw / 2;
        if mx > plot.x + left.len() as u16 + 1 && mx + mw + 1 < rx {
            write(buf, Rect::new(mx, y, mw, 1), mid, fg(MUTED));
        }
    }
}

fn utc_hhmm(epoch: u64) -> String {
    let hour = (epoch / 3600) % 24;
    let min = (epoch / 60) % 60;
    format!("{hour:02}:{min:02}Z")
}

fn compute_scales(wind: &SolarWind) -> ScopeScales {
    let max_bz = wind
        .minutes
        .iter()
        .filter_map(|m| m.bz_nt.map(f64::abs))
        .fold(0.0_f64, f64::max);
    let max_pd = wind
        .minutes
        .iter()
        .filter_map(|m| m.pressure_npa)
        .fold(0.0_f64, f64::max);
    ScopeScales {
        bz_lim: nice_ceil(max_bz.max(10.0)),
        pd_max: nice_ceil(max_pd.max(8.0)),
    }
}

fn nice_ceil(v: f64) -> f64 {
    for step in [8.0, 10.0, 15.0, 20.0, 30.0, 50.0, 75.0, 100.0, 150.0, 250.0] {
        if v <= step {
            return step;
        }
    }
    500.0
}

fn scope_sig(wind: &SolarWind, bz_rows: u16, plot_h: u16, pal_hash: u32) -> u64 {
    let mut h = holo::sig_hash(&[
        SIG_DOMAIN,
        wind.start,
        wind.minutes.len() as u64,
        u64::from(bz_rows),
        u64::from(plot_h),
        u64::from(pal_hash),
    ]);
    for m in &wind.minutes {
        let bz_bits = m.bz_nt.map_or(u64::MAX, f64::to_bits);
        let pd_bits = m.pressure_npa.map_or(u64::MAX, f64::to_bits);
        h = holo::sig_hash(&[h, bz_bits, pd_bits]);
    }
    h
}

fn chamber_geom(w: usize, h: usize, bz_ratio: f32) -> ChamberGeom {
    let wf = w.saturating_sub(1).max(1) as f32;
    let hf = h.saturating_sub(1).max(1) as f32;
    let pad_x = (wf * 0.025).clamp(2.0, 10.0);
    let pad_y = (hf * 0.042).clamp(1.5, 9.0);
    let mid_pad = (hf * 0.036).clamp(1.5, 8.0);
    let x0 = pad_x.min(wf * 0.2);
    let x1 = (wf - pad_x).max(x0 + 2.0);
    let split_y = (hf * bz_ratio).round().clamp(8.0, (hf - 8.0).max(8.0));
    let bz_top = pad_y.min(split_y * 0.25);
    let bz_bot = (split_y - mid_pad).max(bz_top + 4.0);
    let bz_zero = (bz_top + bz_bot) * 0.5;
    let pd_top = (split_y + mid_pad).min(hf - 4.0);
    let pd_bot = (hf - pad_y).max(pd_top + 4.0);
    ChamberGeom {
        x0,
        x1,
        split_y,
        bz_top,
        bz_bot,
        bz_zero,
        pd_top,
        pd_bot,
    }
}

fn sample_x(i: usize, len: usize, x0: f32, x1: f32) -> f32 {
    let denom = len.saturating_sub(1).max(1) as f32;
    x0 + (i as f32 / denom) * (x1 - x0)
}

fn bz_y(v: f64, bz_lim: f64, g: &ChamberGeom) -> f32 {
    let half = (g.bz_bot - g.bz_top) * 0.5;
    let norm = (v / bz_lim).clamp(-1.0, 1.0) as f32;
    g.bz_zero - norm * half
}

fn pd_y(v: f64, pd_max: f64, g: &ChamberGeom) -> f32 {
    let norm = (v / pd_max).clamp(0.0, 1.0) as f32;
    g.pd_bot - norm * (g.pd_bot - g.pd_top)
}

fn bz_split_segments(wind: &SolarWind, bz_lim: f64, g: &ChamberGeom) -> Vec<BzSeg> {
    let len = wind.minutes.len();
    let mut out = Vec::with_capacity(len);
    for i in 0..len.saturating_sub(1) {
        let (Some(v0), Some(v1)) = (wind.minutes[i].bz_nt, wind.minutes[i + 1].bz_nt) else {
            continue;
        };
        let x0 = sample_x(i, len, g.x0, g.x1);
        let x1 = sample_x(i + 1, len, g.x0, g.x1);
        let y0 = bz_y(v0, bz_lim, g);
        let y1 = bz_y(v1, bz_lim, g);
        if (v0 < 0.0 && v1 > 0.0) || (v0 > 0.0 && v1 < 0.0) {
            let t = (v0 / (v0 - v1)) as f32;
            let xm = x0 + (x1 - x0) * t;
            out.push(BzSeg {
                x0,
                y0,
                x1: xm,
                y1: g.bz_zero,
                south: v0 < 0.0,
            });
            out.push(BzSeg {
                x0: xm,
                y0: g.bz_zero,
                x1,
                y1,
                south: v1 < 0.0,
            });
        } else {
            out.push(BzSeg {
                x0,
                y0,
                x1,
                y1,
                south: v0 < 0.0 || v1 < 0.0,
            });
        }
    }
    out
}

fn render_gpu(pix: &mut PixelFb, wind: &SolarWind, scales: ScopeScales, bz_ratio: f32) {
    if pix.w < 12 || pix.h < 12 {
        return;
    }
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    let sec = color_rgb(pal.secondary);
    fb::draw_cockpit_backdrop(pix);
    let g = chamber_geom(pix.w, pix.h, bz_ratio);
    draw_chamber_guides(pix, &g, scales);
    draw_divider_rail(pix, &g, edge, sec);
    draw_bz_gpu(pix, wind, scales.bz_lim, &g);
    draw_pd_gpu(pix, wind, scales.pd_max, &g);
    stage25d::draw_chamber_frame(pix, edge, sec);
}

fn draw_chamber_guides(pix: &mut PixelFb, g: &ChamberGeom, scales: ScopeScales) {
    let pal = theme::pal();
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let alert = color_rgb(pal.alert);
    for frac in [0.25_f32, 0.5, 0.75] {
        let x = (g.x0 + (g.x1 - g.x0) * frac).round() as usize;
        pix.vline_1px(x, grid, 0.24, 4);
    }
    let bz_half = (g.bz_bot - g.bz_top) * 0.5;
    pix.hline_1px((g.bz_zero - bz_half * 0.5) as usize, grid, 0.16, 5);
    pix.hline_1px((g.bz_zero + bz_half * 0.5) as usize, grid, 0.16, 5);
    pix.hline_1px(g.bz_zero.round() as usize, edge, 0.56, 3);
    if BZ_SOUTH_ALERT > -scales.bz_lim {
        let ay = bz_y(BZ_SOUTH_ALERT, scales.bz_lim, g);
        stage25d::fill_bayer_band(pix, ay as usize, g.bz_bot as usize, alert, 0.28, 22);
        pix.hline_1px(ay as usize, alert, 0.24, 6);
    }
    pix.hline_1px(((g.pd_top + g.pd_bot) * 0.5) as usize, grid, 0.18, 5);
    pix.hline_1px(g.pd_bot.round() as usize, edge, 0.42, 2);
    if PDYN_SHOCK_ALERT < scales.pd_max {
        let sy = pd_y(PDYN_SHOCK_ALERT, scales.pd_max, g);
        pix.hline_1px(sy as usize, alert, 0.24, 6);
    }
}

fn draw_divider_rail(pix: &mut PixelFb, g: &ChamberGeom, edge: [u8; 3], accent: [u8; 3]) {
    let sy = (g.split_y.round() as usize).min(pix.h.saturating_sub(1));
    let x0 = (g.x0 as usize).min(pix.w);
    let x1 = (g.x1.ceil() as usize).min(pix.w);
    if x1 <= x0 + 4 {
        return;
    }
    pix.blend_span_u8(sy, x0, x1, edge, 185);
    let cap = 10.min((x1 - x0) / 4);
    pix.blend_span_u8(sy, x0, x0 + cap, accent, 210);
    pix.blend_span_u8(sy, x1 - cap, x1, accent, 210);
    for frac in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
        let tx = (g.x0 + (g.x1 - g.x0) * frac).round() as usize;
        for dy in -2_isize..=2 {
            let py = (sy as isize + dy).clamp(0, pix.h as isize - 1) as usize;
            pix.blend_over(tx.min(pix.w - 1), py, accent, 0.55);
        }
    }
}

fn draw_ribbon_seg(
    pix: &mut PixelFb,
    a: (f32, f32),
    b: (f32, f32),
    base_y: f32,
    col: [u8; 3],
    core: [u8; 3],
) {
    let (dx, dy) = (3.5_f32, -2.5_f32);
    let a_bk = (a.0 + dx, a.1 + dy);
    let b_bk = (b.0 + dx, b.1 + dy);
    let dim = stage25d::scale_rgb(col, 0.55);
    stage25d::fill_scan_quad(
        pix,
        [a_bk, b_bk, (b_bk.0, base_y), (a_bk.0, base_y)],
        dim,
        34,
    );
    pix.line_aa(a_bk, b_bk, dim, 0.45, 0.0, 0.34, false);
    pix.area_fill_grad(a, b, base_y, col, 0.35);
    pix.line_aa(a, b, col, 0.95, 2.6, 0.96, true);
    pix.line_aa(a, b, core, 0.42, 0.0, 0.68, true);
}

fn draw_beacon(pix: &mut PixelFb, p: (f32, f32), col: [u8; 3], core: [u8; 3]) {
    pix.ring_aa(p.0, p.1, 4.4, col, 0.65, 1.8, 0.80, true);
    pix.dot_glow(p.0, p.1, col, 1.5, 4.2, 0.92, true);
    pix.pixel_blip(p.0, p.1, col, core, 1);
}

fn draw_gap_marker(pix: &mut PixelFb, x: f32, y_top: f32, y_bot: f32, muted: [u8; 3]) {
    let xi = (x.round() as usize).min(pix.w.saturating_sub(1));
    let y0 = (y_top as usize).min(pix.h);
    let y1 = (y_bot as usize).min(pix.h);
    for y in (y0..y1).step_by(6) {
        pix.blend_over(xi, y, muted, 0.24);
    }
}

fn draw_bz_gpu(pix: &mut PixelFb, wind: &SolarWind, bz_lim: f64, g: &ChamberGeom) {
    let pal = theme::pal();
    let north = color_rgb(pal.primary);
    let south = color_rgb(pal.alert);
    let core = color_rgb(pal.text);
    let muted = color_rgb(pal.muted);
    let len = wind.minutes.len();
    for (i, m) in wind.minutes.iter().enumerate() {
        if m.bz_nt.is_none() {
            draw_gap_marker(pix, sample_x(i, len, g.x0, g.x1), g.bz_top, g.bz_bot, muted);
        }
    }
    for seg in bz_split_segments(wind, bz_lim, g) {
        let col = if seg.south { south } else { north };
        draw_ribbon_seg(
            pix,
            (seg.x0, seg.y0),
            (seg.x1, seg.y1),
            g.bz_zero,
            col,
            core,
        );
    }
    draw_isolated_bz(pix, wind, bz_lim, g, north, south, core);
    if let Some(v) = wind.minutes.last().and_then(|m| m.bz_nt) {
        let p = (sample_x(len - 1, len, g.x0, g.x1), bz_y(v, bz_lim, g));
        draw_beacon(pix, p, if v < 0.0 { south } else { north }, core);
    }
}

fn draw_isolated_bz(
    pix: &mut PixelFb,
    wind: &SolarWind,
    bz_lim: f64,
    g: &ChamberGeom,
    north: [u8; 3],
    south: [u8; 3],
    core: [u8; 3],
) {
    let len = wind.minutes.len();
    for (i, m) in wind.minutes.iter().enumerate() {
        let Some(v) = m.bz_nt else { continue };
        let prev_ok = i > 0 && wind.minutes[i - 1].bz_nt.is_some();
        let next_ok = i + 1 < len && wind.minutes[i + 1].bz_nt.is_some();
        if !prev_ok && !next_ok {
            let p = (sample_x(i, len, g.x0, g.x1), bz_y(v, bz_lim, g));
            let col = if v < 0.0 { south } else { north };
            pix.dot_glow(p.0, p.1, col, 1.3, 3.0, 0.85, true);
            pix.pixel_blip(p.0, p.1, col, core, 1);
        }
    }
}

fn draw_pd_gpu(pix: &mut PixelFb, wind: &SolarWind, pd_max: f64, g: &ChamberGeom) {
    let pal = theme::pal();
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let core = color_rgb(pal.text);
    let muted = color_rgb(pal.muted);
    let len = wind.minutes.len();
    for i in 0..len {
        let Some(v0) = wind.minutes[i].pressure_npa else {
            draw_gap_marker(pix, sample_x(i, len, g.x0, g.x1), g.pd_top, g.pd_bot, muted);
            continue;
        };
        let p0 = (sample_x(i, len, g.x0, g.x1), pd_y(v0, pd_max, g));
        if let Some(v1) = wind.minutes.get(i + 1).and_then(|m| m.pressure_npa) {
            let p1 = (sample_x(i + 1, len, g.x0, g.x1), pd_y(v1, pd_max, g));
            let col = if v0 >= PDYN_SHOCK_ALERT || v1 >= PDYN_SHOCK_ALERT {
                alert
            } else {
                warn
            };
            draw_ribbon_seg(pix, p0, p1, g.pd_bot, col, core);
        } else if i == 0 || wind.minutes[i - 1].pressure_npa.is_none() {
            let col = if v0 >= PDYN_SHOCK_ALERT { alert } else { warn };
            pix.dot_glow(p0.0, p0.1, col, 1.3, 3.0, 0.85, true);
            pix.pixel_blip(p0.0, p0.1, col, core, 1);
        }
    }
    if let Some(v) = wind.minutes.last().and_then(|m| m.pressure_npa) {
        let p = (sample_x(len - 1, len, g.x0, g.x1), pd_y(v, pd_max, g));
        draw_beacon(
            pix,
            p,
            if v >= PDYN_SHOCK_ALERT { alert } else { warn },
            core,
        );
    }
}

fn render_braille(grid: &mut BrailleGrid, wind: &SolarWind, scales: ScopeScales, bz_ratio: f64) {
    let w = (grid.width() - 1.0).max(1.0);
    let h = (grid.height() - 1.0).max(1.0);
    let g = chamber_geom(w as usize + 1, h as usize + 1, bz_ratio as f32);
    grid.grid_hline(f64::from(g.bz_zero), EDGE, 3);
    grid.grid_hline(f64::from(g.split_y), GRID, 2);
    grid.grid_hline(f64::from(g.pd_bot), EDGE, 4);
    draw_bz_braille(grid, wind, scales.bz_lim, &g);
    draw_pd_braille(grid, wind, scales.pd_max, &g);
}

fn draw_bz_braille(grid: &mut BrailleGrid, wind: &SolarWind, bz_lim: f64, g: &ChamberGeom) {
    let base = f64::from(g.bz_zero);
    for seg in bz_split_segments(wind, bz_lim, g) {
        let a = (f64::from(seg.x0), f64::from(seg.y0));
        let b = (f64::from(seg.x1), f64::from(seg.y1));
        let ink = if seg.south { CORAL } else { MINT };
        grid.area_fill(a, b, base, GRID);
        grid.line(a, b, ink, 4);
    }
    let len = wind.minutes.len();
    if let Some(v) = wind.minutes.last().and_then(|m| m.bz_nt) {
        let x = f64::from(sample_x(len - 1, len, g.x0, g.x1));
        let y = f64::from(bz_y(v, bz_lim, g));
        grid.dot(x, y, if v < 0.0 { CORAL } else { MINT }, 5);
    }
}

fn draw_pd_braille(grid: &mut BrailleGrid, wind: &SolarWind, pd_max: f64, g: &ChamberGeom) {
    let len = wind.minutes.len();
    let base = f64::from(g.pd_bot);
    for i in 0..len {
        let Some(v0) = wind.minutes[i].pressure_npa else {
            continue;
        };
        let p0 = (
            f64::from(sample_x(i, len, g.x0, g.x1)),
            f64::from(pd_y(v0, pd_max, g)),
        );
        if let Some(v1) = wind.minutes.get(i + 1).and_then(|m| m.pressure_npa) {
            let p1 = (
                f64::from(sample_x(i + 1, len, g.x0, g.x1)),
                f64::from(pd_y(v1, pd_max, g)),
            );
            let ink = if v0 >= PDYN_SHOCK_ALERT || v1 >= PDYN_SHOCK_ALERT {
                CORAL
            } else {
                AMBER
            };
            grid.area_fill(p0, p1, base, GRID);
            grid.line(p0, p1, ink, 4);
        } else {
            grid.dot(
                p0.0,
                p0.1,
                if v0 >= PDYN_SHOCK_ALERT { CORAL } else { AMBER },
                5,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::SolarWindMinute, palette::ThemeId};

    fn sample_wind() -> SolarWind {
        SolarWind {
            start: 1_791_072_000,
            minutes: vec![
                SolarWindMinute {
                    bz_nt: Some(4.0),
                    pressure_npa: Some(1.5),
                },
                SolarWindMinute {
                    bz_nt: Some(-4.0),
                    pressure_npa: Some(6.2),
                },
                SolarWindMinute {
                    bz_nt: None,
                    pressure_npa: None,
                },
                SolarWindMinute {
                    bz_nt: Some(-8.0),
                    pressure_npa: Some(7.4),
                },
            ],
        }
    }

    #[test]
    fn signed_trace_splits_at_zero_without_bridging_missing_minutes() {
        let wind = sample_wind();
        let g = chamber_geom(200, 120, 0.5);
        let segs = bz_split_segments(&wind, 10.0, &g);
        assert_eq!(
            segs.len(),
            2,
            "crossing 4 -> -4 splits cleanly; None gap breaks trace"
        );
        assert!(!segs[0].south);
        assert!(segs[1].south);
        assert!((segs[0].y1 - g.bz_zero).abs() < 1e-3);
        assert!((segs[1].y0 - g.bz_zero).abs() < 1e-3);
        assert!((segs[0].x1 - segs[1].x0).abs() < 1e-3);
    }

    #[test]
    fn static_signature_is_invariant_across_ticks_and_sensitive_to_data_and_theme() {
        let wind = sample_wind();
        let p_mint = holo::palette_hash(ThemeId::PhosphorMint.palette());
        let p_amber = holo::palette_hash(ThemeId::AmberCrt.palette());
        let a = scope_sig(&wind, 6, 12, p_mint);
        let b = scope_sig(&wind, 6, 12, p_mint);
        assert_eq!(a, b);
        assert_ne!(a, scope_sig(&wind, 6, 12, p_amber));
        let mut changed = wind.clone();
        changed.minutes[3].bz_nt = Some(-7.5);
        assert_ne!(a, scope_sig(&changed, 6, 12, p_mint));
    }

    #[test]
    fn gpu_render_is_deterministic_and_theme_sensitive() {
        let wind = sample_wind();
        let scales = compute_scales(&wind);
        let mut a = PixelFb::default();
        let mut b = PixelFb::default();
        let mut c = PixelFb::default();
        a.resize_clear(240, 120);
        b.resize_clear(240, 120);
        c.resize_clear(240, 120);
        theme::with_palette(ThemeId::PhosphorMint.palette(), || {
            render_gpu(&mut a, &wind, scales, 0.5);
            render_gpu(&mut b, &wind, scales, 0.5);
        });
        assert_eq!(a.rgba, b.rgba);
        theme::with_palette(ThemeId::AmberCrt.palette(), || {
            render_gpu(&mut c, &wind, scales, 0.5);
        });
        assert_ne!(a.rgba, c.rgba);
    }

    #[test]
    fn ascii_and_tiny_rects_are_safe_and_strictly_ascii() {
        let mut snap = Snapshot {
            source: "LOCAL DISPLAY DATA".into(),
            solar_wind: Some(std::sync::Arc::new(sample_wind())),
            ..Snapshot::default()
        };
        let empty = std::collections::BTreeMap::new();
        let state = SceneState {
            tick: 12,
            clock: 0,
            seed: 1,
            rotation: 0,
            mesh: crate::mesh::Mesh::Torus,
            camera: Default::default(),
            scope_mode: Default::default(),
            plasma_mode: Default::default(),
            plasma_salt: 0,
            starfield_mode: Default::default(),
            starfield_salt: 0,
            matrix_mode: Default::default(),
            matrix_salt: 0,
            air_projection: Default::default(),
            opsec_ctrl: Default::default(),
            global_threat_ctrl: Default::default(),
            seismic_ctrl: Default::default(),
            radar_ctrl: Default::default(),
            aurora_ctrl: Default::default(),
            accent: MINT,
            ascii: true,
            reduced_color: false,
            reactive: false,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            tracking: None,
            audio: None,
            signals: None,
            probe: None,
            observer: ("SF", 37.77, -122.42),
            demo: true,
            snapshots: &empty,
        };
        for (w, h) in [(0, 0), (1, 1), (12, 6), (35, 15), (59, 15)] {
            let r = Rect::new(0, 0, w, h);
            let mut buf = Buffer::empty(r);
            render(&mut buf, r, &state, &snap);
            for cell in &buf.content {
                assert!(
                    cell.symbol().is_ascii(),
                    "non-ASCII symbol {:?} at {w}x{h}",
                    cell.symbol()
                );
            }
        }
        // Newest minute missing should print "--", never fabricate stale values.
        snap.solar_wind = Some(std::sync::Arc::new(SolarWind {
            start: 1_791_072_000,
            minutes: vec![
                SolarWindMinute {
                    bz_nt: Some(-9.5),
                    pressure_npa: Some(8.1),
                },
                SolarWindMinute {
                    bz_nt: None,
                    pressure_npa: None,
                },
            ],
        }));
        let r = Rect::new(0, 0, 59, 15);
        let mut buf = Buffer::empty(r);
        render(&mut buf, r, &state, &snap);
        let line1: String = (0..59).map(|x| buf[(x, 1)].symbol()).collect();
        assert!(
            line1.contains("IMF Bz --"),
            "expected honest '--', got {line1:?}"
        );
        assert!(
            line1.contains("Pdyn --"),
            "expected honest '--', got {line1:?}"
        );
    }
}
