//! Polar observer horizon pass radar for orbital objects.
use crate::{
    astro::{LookAngle, PassSummary, look_angle, point_altitude_km, summarize_passes},
    holo::{self, color_rgb, fb::PixelFb, kitty, palette_hash, sig_hash},
    model::Point,
    plot::Plot,
    theme::{self, AMBER, BAR, EDGE, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug)]
pub struct Observer<'a> {
    pub name: &'a str,
    pub lat: f64,
    pub lon: f64,
}

pub fn render(
    buf: &mut Buffer,
    area: Rect,
    points: &[Point],
    selected: usize,
    observer: Observer<'_>,
    ascii: bool,
) {
    if area.is_empty() {
        return;
    }
    let passes = summarize_passes(points, observer.lat, observer.lon);
    let visible_count = passes.iter().filter(|p| p.visible).count();
    draw_header(buf, row(area, 0), observer, visible_count, ascii);
    if area.height < 3 {
        return;
    }
    let hint = area.width >= 38 && area.height >= 10;
    let body = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1 + u16::from(hint)),
    );
    let side = body.width >= 68 && body.height >= 9;
    let table_w = if side { 32 } else { 0 };
    let disc = Rect {
        width: body.width.saturating_sub(table_w),
        ..body
    };
    draw_disc(buf, disc, points, selected, observer, ascii);
    if side {
        let table = Rect::new(disc.right() + 1, body.y, table_w - 1, body.height);
        draw_table(buf, table, &passes, selected, ascii);
    }
    if hint {
        let line = row(area, area.height - 1);
        let text = if ascii {
            "</> Target   V Next view   T Tour"
        } else {
            "W/S Target   V Next view   T Tour"
        };
        write(buf, line, text, fg(MUTED));
    }
}

fn draw_header(buf: &mut Buffer, r: Rect, obs: Observer<'_>, visible: usize, ascii: bool) {
    theme::fill(buf, r, BAR);
    let deg = if ascii { "deg" } else { "°" };
    let sep = if ascii { "-" } else { "·" };
    let title = format!(
        " PASS RADAR  {sep}  {} ({:+.1}{deg}, {:+.1}{deg})",
        obs.name, obs.lat, obs.lon
    );
    if ascii {
        write(buf, r, &title, bold(TEAL));
    } else {
        theme::ellipsize(buf, r, &title, bold(TEAL));
    }
    if r.width >= 44 {
        theme::right(buf, r, &format!("{visible} ABOVE HORIZON "), fg(MINT));
    }
}

fn quantized_bits(value: f64, quantum: f64) -> u64 {
    (value / quantum).round() as i64 as u64
}

fn points_motion_hash(points: &[Point]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for point in points {
        for part in [
            quantized_bits(point.lat, 0.0001),
            quantized_bits(point.lon, 0.0001),
            quantized_bits(point_altitude_km(point), 0.01),
        ] {
            hash ^= part;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    if hash == 0 { 1 } else { hash }
}

fn draw_disc(
    buf: &mut Buffer,
    area: Rect,
    points: &[Point],
    selected: usize,
    obs: Observer<'_>,
    ascii: bool,
) {
    if area.width < 4 || area.height < 4 {
        return;
    }
    let sig = sig_hash(&[
        305,
        selected as u64,
        points.len() as u64,
        points_motion_hash(points),
        (obs.lat * 100.0).round() as i64 as u64,
        (obs.lon * 100.0).round() as i64 as u64,
        palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |fb| {
        draw_disc_gpu(fb, points, selected, obs);
    });
    if gpu_drawn {
        holo::register_rect(area);
        let cx = f64::from(area.width) - 0.5;
        let cy = f64::from(area.height) * 2.0 - 0.5;
        let radius = (cx.min(cy) * 0.84).max(1.0);
        draw_cardinals(buf, area, cx, cy, radius);
        return;
    }
    let mut plot = Plot::new(area);
    let cx = (plot.width() - 1.0) * 0.5;
    let cy = (plot.height() - 1.0) * 0.5;
    let radius = (cx.min(cy) * 0.84).max(1.0);
    draw_rings(&mut plot, cx, cy, radius);
    draw_satellites(&mut plot, (cx, cy, radius), points, selected, obs);
    plot.paint(buf, ascii);
    draw_cardinals(buf, area, cx, cy, radius);
}

fn draw_disc_gpu(fb: &mut PixelFb, points: &[Point], selected: usize, obs: Observer<'_>) {
    let pal = theme::pal();
    let teal = color_rgb(pal.secondary);
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let mint = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    let ret = color_rgb(pal.reticle);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.5);
    let rad = (cx.min(cy) * 0.84).max(8.0);
    for (s, col, alpha) in [
        (1.0f32, teal, 0.85),
        (0.667, grid, 0.50),
        (0.333, grid, 0.45),
    ] {
        fb.ring_aa(cx, cy, rad * s, col, 0.7, 1.4, alpha, true);
    }
    fb.line_aa((cx - rad, cy), (cx + rad, cy), grid, 0.5, 0.0, 0.42, false);
    fb.line_aa((cx, cy - rad), (cx, cy + rad), grid, 0.5, 0.0, 0.42, false);
    for k in 0..12 {
        let a = k as f32 * std::f32::consts::TAU / 12.0;
        let (s, c) = a.sin_cos();
        fb.line_aa(
            (cx + c * (rad - 6.0), cy + s * (rad - 6.0)),
            (cx + c * rad, cy + s * rad),
            edge,
            0.55,
            0.0,
            0.55,
            false,
        );
    }
    fb.draw_hud_ticks(edge);
    draw_satellites_gpu(
        fb,
        (cx, cy, rad),
        points,
        selected,
        obs,
        [mint, warn, white, ret, edge],
    );
}

fn draw_satellites_gpu(
    fb: &mut PixelFb,
    geom: (f32, f32, f32),
    points: &[Point],
    selected: usize,
    obs: Observer<'_>,
    cols: [[u8; 3]; 5],
) {
    let (cx, cy, rad) = geom;
    let [mint, warn, white, ret, edge] = cols;
    for (idx, point) in points.iter().enumerate() {
        let look = look_angle(
            obs.lat,
            obs.lon,
            point.lat,
            point.lon,
            point_altitude_km(point),
        );
        if look.el_deg < 0.0 {
            continue;
        }
        let xy = polar_xy(f64::from(cx), f64::from(cy), f64::from(rad), look);
        let (px, py) = (xy.0 as f32, xy.1 as f32);
        if idx == selected {
            fb.line_aa((cx, cy), (px, py), edge, 0.6, 0.0, 0.65, true);
            fb.pixel_blip(px, py, warn, white, 3);
            fb.draw_target_reticle(px, py, ret, warn, 11.0, true);
        } else {
            fb.pixel_blip(px, py, mint, white, 2);
        }
    }
}

fn draw_rings(plot: &mut Plot, cx: f64, cy: f64, radius: f64) {
    for &(scale, ink, layer) in &[(1.0, TEAL, 1), (0.667, GRID, 0), (0.333, GRID, 0)] {
        let r = radius * scale;
        for step in 0..120 {
            let a = TAU * step as f64 / 120.0;
            plot.dot(cx + r * a.cos(), cy + r * a.sin(), ink, layer);
        }
    }
    plot.line((cx - radius, cy), (cx + radius, cy), GRID, 0);
    plot.line((cx, cy - radius), (cx, cy + radius), GRID, 0);
}

fn draw_satellites(
    plot: &mut Plot,
    geom: (f64, f64, f64),
    points: &[Point],
    selected: usize,
    obs: Observer<'_>,
) {
    let (cx, cy, radius) = geom;
    for (idx, point) in points.iter().enumerate() {
        let look = look_angle(
            obs.lat,
            obs.lon,
            point.lat,
            point.lon,
            point_altitude_km(point),
        );
        if look.el_deg < 0.0 {
            continue;
        }
        let xy = polar_xy(cx, cy, radius, look);
        if idx == selected {
            plot.line((cx, cy), xy, EDGE, 1);
            plot.dot(xy.0, xy.1, AMBER, 4);
            plot.dot(xy.0 + 1.0, xy.1, AMBER, 4);
        } else {
            plot.dot(xy.0, xy.1, MINT, 2);
        }
    }
}

fn polar_xy(cx: f64, cy: f64, radius: f64, look: LookAngle) -> (f64, f64) {
    let r = radius * ((90.0 - look.el_deg.clamp(0.0, 90.0)) / 90.0);
    let az = look.az_deg.to_radians();
    (cx + r * az.sin(), cy - r * az.cos())
}

fn draw_cardinals(buf: &mut Buffer, area: Rect, cx: f64, cy: f64, radius: f64) {
    let mx = area.x + (cx / 2.0) as u16;
    let my = area.y + (cy / 4.0) as u16;
    let top = area.y + ((cy - radius).max(0.0) / 4.0) as u16;
    let bot = (area.y + ((cy + radius) / 4.0) as u16).min(area.bottom().saturating_sub(1));
    let left = area.x + ((cx - radius).max(0.0) / 2.0) as u16;
    let right = (area.x + ((cx + radius) / 2.0) as u16).min(area.right().saturating_sub(1));
    for (x, y, ch) in [
        (mx, top, 'N'),
        (mx, bot, 'S'),
        (left, my, 'W'),
        (right, my, 'E'),
    ] {
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_char(ch).set_style(bold(MUTED));
        }
    }
}

fn draw_table(buf: &mut Buffer, r: Rect, passes: &[PassSummary], selected: usize, ascii: bool) {
    theme::fill(buf, row(r, 0), BAR);
    write(buf, row(r, 0), "OBJECT         AZ    EL   KM", bold(TEXT));
    let deg = if ascii { "d" } else { "°" };
    for (row_idx, pass) in passes
        .iter()
        .take(r.height.saturating_sub(1) as usize)
        .enumerate()
    {
        let name: String = pass.label.chars().take(12).collect();
        let line = format!(
            "{name:<12} {:>3.0}{deg} {:>+4.0}{deg} {:>4.0}",
            pass.az_deg,
            pass.el_deg,
            pass.range_km.min(9999.0)
        );
        let style = if pass.index == selected {
            bold(AMBER)
        } else if pass.visible {
            fg(MINT)
        } else {
            fg(MUTED)
        };
        if ascii {
            write(buf, row(r, row_idx as u16 + 1), &line, style);
        } else {
            theme::ellipsize(buf, row(r, row_idx as u16 + 1), &line, style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_radar_renders_safely_across_sizes_and_ascii() {
        let points: Vec<_> = (0..12).map(|i| crate::orbit::demo(i, 42, 30)).collect();
        let obs = Observer {
            name: "San Francisco",
            lat: 37.77,
            lon: -122.42,
        };
        for (w, h, ascii) in [
            (1, 1, false),
            (40, 12, true),
            (80, 24, false),
            (120, 32, true),
        ] {
            let area = Rect::new(0, 0, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &points, 0, obs, ascii);
            if ascii {
                assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
            }
        }
    }
}
