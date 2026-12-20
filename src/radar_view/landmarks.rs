//! Curated global cyclone-basin geographic landmarks (coastal cities, islands,
//! and country/region anchors) with collision-free HUD label decluttering and
//! pixel-exact GPU anchor ticks for both `2D RADAR` and `3D GLOBE`.
use super::storm::{Focus, category_pill, sanitize_text, short_name, storm_accent_color};
use crate::{
    holo::{color_rgb, fb::PixelFb},
    map_proj::AirProj,
    maps::Globe,
    model::{Cyclone, RadarReport},
    orbit::{direction, dot},
    scenes::SceneState,
    theme::{self, bold, fg, write},
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use std::cell::RefCell;

#[derive(Clone, Copy)]
pub(crate) struct Landmark {
    pub name: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub priority: u8,
    pub is_region: bool,
}

const fn city(name: &'static str, lat: f64, lon: f64, priority: u8) -> Landmark {
    Landmark {
        name,
        lat,
        lon,
        priority,
        is_region: false,
    }
}

const fn region(name: &'static str, lat: f64, lon: f64) -> Landmark {
    Landmark {
        name,
        lat,
        lon,
        priority: 2,
        is_region: true,
    }
}

/// ~78 curated coastal cities, islands, and global anchors across all cyclone basins.
pub(crate) const CITIES: &[Landmark] = &[
    // Atlantic / Caribbean / Gulf of Mexico
    city("MIAMI", 25.76, -80.19, 1),
    city("NASSAU", 25.04, -77.35, 1),
    city("HAVANA", 23.11, -82.36, 1),
    city("NEW ORLEANS", 29.95, -90.07, 1),
    city("NEW YORK", 40.71, -74.01, 1),
    city("SAN JUAN", 18.47, -66.11, 1),
    city("BERMUDA", 32.30, -64.78, 1),
    city("CANCUN", 21.16, -86.85, 1),
    city("HOUSTON", 29.76, -95.37, 2),
    city("TAMPA", 27.95, -82.46, 2),
    city("JACKSONVILLE", 30.33, -81.66, 2),
    city("CHARLESTON", 32.78, -79.93, 2),
    city("KINGSTON", 17.97, -76.79, 2),
    city("VERACRUZ", 19.17, -96.13, 2),
    city("SANTO DOMINGO", 18.48, -69.93, 2),
    city("PANAMA", 8.98, -79.52, 2),
    city("CARACAS", 10.48, -66.90, 2),
    // East Pacific
    city("CABO", 22.89, -109.91, 1),
    city("ACAPULCO", 16.85, -99.82, 1),
    city("MAZATLAN", 23.24, -106.41, 2),
    city("MEXICO CITY", 19.43, -99.13, 1),
    city("LOS ANGELES", 34.05, -118.24, 2),
    city("SAN FRANCISCO", 37.77, -122.42, 1),
    // Central & West Pacific
    city("HONOLULU", 21.31, -157.86, 1),
    city("GUAM", 13.44, 144.79, 1),
    city("TOKYO", 35.68, 139.69, 1),
    city("OKINAWA", 26.21, 127.68, 1),
    city("TAIPEI", 25.03, 121.56, 1),
    city("MANILA", 14.60, 120.98, 1),
    city("HONG KONG", 22.32, 114.17, 1),
    city("SHANGHAI", 31.23, 121.47, 1),
    city("SINGAPORE", 1.35, 103.82, 1),
    city("JAKARTA", -6.21, 106.85, 1),
    city("OSAKA", 34.69, 135.50, 2),
    city("CEBU", 10.31, 123.89, 2),
    city("BUSAN", 35.18, 129.08, 2),
    city("SEOUL", 37.57, 126.98, 2),
    city("DA NANG", 16.05, 108.20, 2),
    city("HO CHI MINH", 10.82, 106.63, 2),
    city("BANGKOK", 13.76, 100.50, 2),
    // South Pacific & Australia
    city("SYDNEY", -33.87, 151.21, 1),
    city("BRISBANE", -27.47, 153.03, 1),
    city("AUCKLAND", -36.85, 174.76, 1),
    city("SUVA", -18.14, 178.44, 1),
    city("CAIRNS", -16.92, 145.77, 2),
    city("DARWIN", -12.46, 130.84, 2),
    city("PERTH", -31.95, 115.86, 2),
    city("NOUMEA", -22.28, 166.46, 2),
    city("PORT MORESBY", -9.44, 147.18, 2),
    // Indian Ocean
    city("MUMBAI", 19.08, 72.88, 1),
    city("CHENNAI", 13.08, 80.27, 1),
    city("KOLKATA", 22.57, 88.36, 1),
    city("COLOMBO", 6.93, 79.86, 1),
    city("PORT LOUIS", -20.16, 57.50, 1),
    city("DHAKA", 23.81, 90.41, 2),
    city("KARACHI", 24.86, 67.01, 2),
    city("MUSCAT", 23.59, 58.41, 2),
    city("ANTANANARIVO", -18.88, 47.51, 2),
    city("MAPUTO", -25.97, 32.57, 2),
    city("DURBAN", -29.86, 31.02, 2),
    // Global reference anchors
    city("LONDON", 51.51, -0.13, 1),
    city("CAIRO", 30.04, 31.24, 1),
    city("RIO", -22.91, -43.17, 1),
    city("CAPE TOWN", -33.92, 18.42, 1),
    city("DUBAI", 25.20, 55.27, 1),
    city("BEIJING", 39.90, 116.41, 1),
    city("DELHI", 28.61, 77.21, 1),
    city("LISBON", 38.72, -9.14, 2),
    city("MADRID", 40.42, -3.70, 2),
    city("DAKAR", 14.72, -17.47, 2),
    city("CAPE VERDE", 14.93, -23.51, 2),
    city("BUENOS AIRES", -34.60, -58.38, 2),
    city("LAGOS", 6.52, 3.38, 2),
    city("NAIROBI", -1.29, 36.82, 2),
];

/// Major country and region anchor labels for wide-scale geographic orientation.
pub(crate) const REGIONS: &[Landmark] = &[
    region("USA", 38.5, -98.0),
    region("MEXICO", 23.8, -102.5),
    region("CUBA", 21.5, -78.6),
    region("BAHAMAS", 24.4, -75.8),
    region("CANADA", 55.5, -104.0),
    region("BRAZIL", -11.5, -52.0),
    region("JAPAN", 36.5, 138.2),
    region("CHINA", 35.0, 104.0),
    region("INDIA", 21.5, 79.0),
    region("PHILIPPINES", 12.8, 122.4),
    region("INDONESIA", -2.5, 117.5),
    region("AUSTRALIA", -25.0, 134.0),
    region("NEW ZEALAND", -42.2, 172.0),
    region("MADAGASCAR", -19.5, 46.8),
    region("UK", 54.0, -2.5),
    region("SPAIN", 40.2, -4.0),
    region("FRANCE", 46.6, 2.2),
    region("EGYPT", 26.8, 30.0),
    region("SAUDI ARABIA", 24.0, 45.0),
    region("SOUTH AFRICA", -29.0, 24.0),
    region("RUSSIA", 61.5, 92.0),
    region("ARGENTINA", -37.5, -65.0),
];

/// Draws crisp 2px GPU anchor markers for visible cities on `2D RADAR`.
pub(crate) fn draw_landmarks_2d_gpu(fb: &mut PixelFb, proj: &AirProj, safe_w: usize, zoom: f64) {
    let pal = theme::pal();
    let p1_col = color_rgb(pal.primary);
    let p2_col = color_rgb(pal.secondary);
    let max_x = safe_w.saturating_sub(3) as f64;
    let max_y = fb.h.saturating_sub(3) as f64;
    for lm in CITIES {
        if lm.priority > 1 && zoom < 1.65 {
            continue;
        }
        let Some((x, y)) = proj.project(lm.lat, lm.lon) else {
            continue;
        };
        if x < 3.0 || x > max_x || y < 3.0 || y > max_y {
            continue;
        }
        let col = if lm.priority == 1 { p1_col } else { p2_col };
        draw_anchor_tick(fb, x as f32, y as f32, col, lm.priority == 1);
    }
}

/// Draws crisp 2px GPU anchor markers for front-hemisphere cities on `3D GLOBE`.
pub(crate) fn draw_landmarks_3d_gpu(fb: &mut PixelFb, globe: &Globe, safe_w: usize) {
    let pal = theme::pal();
    let p1_col = color_rgb(pal.primary);
    let p2_col = color_rgb(pal.secondary);
    let max_x = safe_w.saturating_sub(3) as f64;
    let max_y = fb.h.saturating_sub(3) as f64;
    for lm in CITIES {
        let v = direction(lm.lat, lm.lon);
        let z = dot(v, globe.front);
        if z <= 0.16 {
            continue;
        }
        let Some((x, y)) = globe.project(v) else {
            continue;
        };
        if x < 3.0 || x > max_x || y < 3.0 || y > max_y {
            continue;
        }
        let col = if lm.priority == 1 { p1_col } else { p2_col };
        draw_anchor_tick(fb, x as f32, y as f32, col, lm.priority == 1);
    }
}

fn draw_anchor_tick(fb: &mut PixelFb, x: f32, y: f32, col: [u8; 3], major: bool) {
    let ix = x.round() as usize;
    let iy = y.round() as usize;
    if major {
        fb.blend_block_u8(ix.saturating_sub(1), iy.saturating_sub(1), 2, col, 215);
        fb.blend_over_u8(ix.saturating_sub(2), iy, col, 105);
        fb.blend_over_u8(ix + 1, iy, col, 105);
        fb.blend_over_u8(ix, iy.saturating_sub(2), col, 105);
        fb.blend_over_u8(ix, iy + 1, col, 105);
    } else {
        fb.blend_block_u8(ix, iy, 2, col, 155);
    }
}

/// Maps a projected pixel/subpixel `(px, py)` inside `(span_w, span_h)` to a `safe_map` cell.
#[inline]
fn to_cell(safe: Rect, span_w: f64, span_h: f64, px: f64, py: f64) -> Option<(u16, u16)> {
    if safe.is_empty() || span_w < 1.0 || span_h < 1.0 {
        return None;
    }
    let u = px / span_w;
    let v = py / span_h;
    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
        return None;
    }
    let col = safe.x + ((u * f64::from(safe.width)).floor() as u16).min(safe.width - 1);
    let row = safe.y + ((v * f64::from(safe.height)).floor() as u16).min(safe.height - 1);
    Some((col, row))
}

struct LabelGrid {
    safe: Rect,
    w: usize,
    h: usize,
    used: Vec<bool>,
}

thread_local! {
    static LABEL_USED_SCRATCH: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
}

impl Drop for LabelGrid {
    fn drop(&mut self) {
        let used = std::mem::take(&mut self.used);
        let _ = LABEL_USED_SCRATCH.try_with(|cell| {
            let mut scratch = cell.borrow_mut();
            if used.capacity() > scratch.capacity() {
                *scratch = used;
            }
        });
    }
}

impl LabelGrid {
    fn new(safe: Rect) -> Self {
        let w = usize::from(safe.width);
        let h = usize::from(safe.height);
        let mut used = LABEL_USED_SCRATCH.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        used.clear();
        used.resize(w * h, false);
        Self { safe, w, h, used }
    }

    fn reserve(&mut self, x0: u16, y0: u16, len: u16, pad_x: u16, pad_y: u16) {
        let min_x = x0.saturating_sub(pad_x).max(self.safe.x);
        let max_x = x0.saturating_add(len + pad_x).min(self.safe.right());
        let min_y = y0.saturating_sub(pad_y).max(self.safe.y);
        let max_y = y0.saturating_add(1 + pad_y).min(self.safe.bottom());
        for y in min_y..max_y {
            let row = usize::from(y - self.safe.y) * self.w;
            for x in min_x..max_x {
                self.used[row + usize::from(x - self.safe.x)] = true;
            }
        }
    }

    fn fits(&self, x0: u16, y0: u16, len: u16) -> bool {
        if len == 0 || self.w < 4 || self.h < 3 {
            return false;
        }
        let min_x = self.safe.x + 1;
        let max_x = self.safe.right().saturating_sub(1);
        let min_y = self.safe.y + 1;
        let max_y = self.safe.bottom().saturating_sub(1);
        if x0 < min_x || x0.saturating_add(len) > max_x || y0 < min_y || y0 >= max_y {
            return false;
        }
        let row = usize::from(y0 - self.safe.y) * self.w;
        for dx in 0..len {
            if self.used[row + usize::from(x0 - self.safe.x + dx)] {
                return false;
            }
        }
        true
    }

    fn try_place(
        &mut self,
        buf: &mut Buffer,
        anchor: (u16, u16),
        text: &str,
        style: Style,
        pad: (u16, u16),
    ) -> bool {
        let len = text.chars().count() as u16;
        let (ax, ay) = anchor;
        let half = len / 2;
        let candidates = [
            (ax.saturating_add(1), ay),
            (ax.saturating_sub(len + 1), ay),
            (ax.saturating_sub(half), ay.saturating_sub(1)),
            (ax.saturating_sub(half), ay.saturating_add(1)),
        ];
        for (x, y) in candidates {
            if self.fits(x, y, len) {
                write(buf, Rect::new(x, y, len, 1), text, style);
                self.reserve(x, y, len, pad.0, pad.1);
                return true;
            }
        }
        false
    }
}

/// Stamps collision-decluttered cyclone, coastal city, and region labels onto `buf`
/// strictly inside `safe_map` for `2D RADAR`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stamp_2d_labels(
    buf: &mut Buffer,
    safe_map: Rect,
    proj: &AirProj,
    report: Option<&RadarReport>,
    focus: &Focus,
    zoom: f64,
    has_gpu_dots: bool,
    state: &SceneState,
) {
    if safe_map.width < 28 || safe_map.height < 6 {
        return;
    }
    let mut grid = LabelGrid::new(safe_map);
    let cyclones = report.map_or(&[][..], |r| r.cyclones.as_slice());
    stamp_cyclones_with(buf, &mut grid, cyclones, focus, state, |lat, lon| {
        let (px, py) = proj.project(lat, lon)?;
        to_cell(safe_map, proj.w, proj.h, px, py)
    });
    if safe_map.width < 46 || safe_map.height < 11 {
        return;
    }
    let budget = label_budget(safe_map, zoom);
    stamp_landmarks_with(
        buf,
        &mut grid,
        budget,
        zoom,
        has_gpu_dots,
        state,
        |lat, lon| {
            let (px, py) = proj.project(lat, lon)?;
            to_cell(safe_map, proj.w, proj.h, px, py)
        },
    );
}

/// Stamps collision-decluttered front-hemisphere cyclone, city, and region labels
/// onto `buf` strictly inside `safe_map` for `3D GLOBE`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stamp_3d_labels(
    buf: &mut Buffer,
    safe_map: Rect,
    globe: &Globe,
    span: (f64, f64),
    report: Option<&RadarReport>,
    focus: &Focus,
    has_gpu_dots: bool,
    state: &SceneState,
) {
    if safe_map.width < 28 || safe_map.height < 6 {
        return;
    }
    let mut grid = LabelGrid::new(safe_map);
    let cyclones = report.map_or(&[][..], |r| r.cyclones.as_slice());
    stamp_cyclones_with(buf, &mut grid, cyclones, focus, state, |lat, lon| {
        let v = direction(lat, lon);
        if dot(v, globe.front) <= 0.08 {
            return None;
        }
        let (px, py) = globe.project(v)?;
        to_cell(safe_map, span.0, span.1, px, py)
    });
    if safe_map.width < 46 || safe_map.height < 11 {
        return;
    }
    let budget = label_budget(safe_map, 1.35);
    stamp_landmarks_with(
        buf,
        &mut grid,
        budget,
        1.8,
        has_gpu_dots,
        state,
        |lat, lon| {
            let v = direction(lat, lon);
            if dot(v, globe.front) <= 0.33 {
                return None;
            }
            let (px, py) = globe.project(v)?;
            to_cell(safe_map, span.0, span.1, px, py)
        },
    );
}

fn label_budget(safe: Rect, zoom: f64) -> usize {
    let area = usize::from(safe.width) * usize::from(safe.height);
    let base = (area / 195).clamp(8, 30);
    if zoom >= 2.2 { base } else { base.min(22) }
}

fn stamp_cyclones_with(
    buf: &mut Buffer,
    grid: &mut LabelGrid,
    cyclones: &[Cyclone],
    focus: &Focus,
    state: &SceneState,
    project: impl Fn(f64, f64) -> Option<(u16, u16)>,
) {
    let pal = theme::pal();
    if let Some(active) = focus.has_cyclone.then(|| cyclones.get(focus.idx)).flatten()
        && let Some((ex, ey)) = project(active.lat, active.lon)
    {
        // Protect active eyewall center from landmark clutter, then place crisp tactical badge.
        grid.reserve(ex.saturating_sub(2), ey.saturating_sub(1), 5, 1, 1);
        let tag = sanitize_text(
            &format!("{} {}", short_name(&active.name), category_pill(active)),
            state.ascii,
        );
        let st = bold(storm_accent_color(active, pal, state.reduced_color));
        place_storm_badge(buf, grid, (ex, ey), &tag, st);
    }
    for (idx, c) in cyclones.iter().enumerate() {
        if focus.has_cyclone && idx == focus.idx {
            continue;
        }
        let Some((cx, cy)) = project(c.lat, c.lon) else {
            continue;
        };
        let tag = sanitize_text(
            &format!("{} {}", short_name(&c.name), category_pill(c)),
            state.ascii,
        );
        let st = if state.reduced_color {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else {
            bold(storm_accent_color(c, pal, false))
        };
        grid.reserve(cx.saturating_sub(1), cy, 3, 1, 0);
        place_storm_badge(buf, grid, (cx, cy), &tag, st);
    }
}

fn place_storm_badge(
    buf: &mut Buffer,
    grid: &mut LabelGrid,
    eye: (u16, u16),
    tag: &str,
    style: Style,
) {
    let len = tag.chars().count() as u16;
    let (ex, ey) = eye;
    let half = len / 2;
    let offsets = [
        (ex.saturating_sub(half), ey.saturating_add(2)),
        (ex.saturating_sub(half), ey.saturating_sub(2)),
        (ex.saturating_add(3), ey),
        (ex.saturating_sub(len + 3), ey),
    ];
    for (x, y) in offsets {
        if grid.fits(x, y, len) {
            write(buf, Rect::new(x, y, len, 1), tag, style);
            grid.reserve(x, y, len, 1, 1);
            return;
        }
    }
}

fn stamp_landmarks_with(
    buf: &mut Buffer,
    grid: &mut LabelGrid,
    budget: usize,
    zoom: f64,
    has_gpu_dots: bool,
    state: &SceneState,
    project: impl Fn(f64, f64) -> Option<(u16, u16)>,
) {
    let pal = theme::pal();
    let mut placed = 0usize;
    let dot_pfx = if has_gpu_dots {
        ""
    } else if state.ascii {
        "."
    } else {
        "·"
    };
    // Pass 1: premier coastal hubs & islands (priority 1).
    let p1_st = landmark_style(pal.text, false, state.reduced_color);
    placed += stamp_group(
        buf,
        grid,
        CITIES.iter().filter(|l| l.priority == 1),
        dot_pfx,
        p1_st,
        budget,
        &project,
    );
    // Pass 2: major country/region orientation anchors.
    let reg_st = landmark_style(pal.muted, true, state.reduced_color);
    placed += stamp_group(
        buf,
        grid,
        REGIONS.iter(),
        "",
        reg_st,
        budget.saturating_sub(placed),
        &project,
    );
    // Pass 3: secondary regional cities when zoomed into a basin or globe.
    if zoom >= 1.5 && placed < budget {
        let p2_st = landmark_style(pal.muted, false, state.reduced_color);
        stamp_group(
            buf,
            grid,
            CITIES.iter().filter(|l| l.priority == 2),
            dot_pfx,
            p2_st,
            budget.saturating_sub(placed),
            &project,
        );
    }
}

fn landmark_style(col: Color, dim: bool, reduced: bool) -> Style {
    let base = if reduced {
        Style::default().fg(if dim { Color::Gray } else { Color::White })
    } else {
        fg(col)
    };
    if dim {
        base.add_modifier(Modifier::DIM)
    } else {
        base
    }
}

fn stack_label<'a>(prefix: &str, name: &'static str, buf: &'a mut [u8; 80]) -> &'a str {
    let end = prefix.len() + name.len();
    if end > buf.len() {
        return name;
    }
    buf[..prefix.len()].copy_from_slice(prefix.as_bytes());
    buf[prefix.len()..end].copy_from_slice(name.as_bytes());
    std::str::from_utf8(&buf[..end]).unwrap_or(name)
}

fn stamp_group<'a>(
    buf: &mut Buffer,
    grid: &mut LabelGrid,
    items: impl Iterator<Item = &'a Landmark>,
    prefix: &str,
    style: Style,
    limit: usize,
    project: &impl Fn(f64, f64) -> Option<(u16, u16)>,
) -> usize {
    let mut count = 0usize;
    for lm in items {
        if count >= limit {
            break;
        }
        let Some(anchor) = project(lm.lat, lm.lon) else {
            continue;
        };
        let pad = if lm.is_region { (3, 1) } else { (2, 1) };
        let ok = if lm.is_region {
            let len = lm.name.len() as u16;
            let cx = anchor.0.saturating_sub(len / 2);
            if grid.fits(cx, anchor.1, len) {
                write(buf, Rect::new(cx, anchor.1, len, 1), lm.name, style);
                grid.reserve(cx, anchor.1, len, pad.0, pad.1);
                true
            } else {
                false
            }
        } else {
            let mut label_buf = [0u8; 80];
            let label = stack_label(prefix, lm.name, &mut label_buf);
            grid.try_place(buf, anchor, label, style, pad)
        };
        if ok {
            count += 1;
        }
    }
    count
}

/// Checks if a given city is within `max_deg` of `(lat, lon)` (used by tests/diagnostics).
#[cfg(test)]
pub(crate) fn nearest_city_name(lat: f64, lon: f64) -> &'static str {
    use super::storm::wrap_lon;
    CITIES
        .iter()
        .min_by(|a, b| {
            let da = (a.lat - lat).hypot(wrap_lon(a.lon - lon));
            let db = (b.lat - lat).hypot(wrap_lon(b.lon - lon));
            da.total_cmp(&db)
        })
        .map_or("", |l| l.name)
}
