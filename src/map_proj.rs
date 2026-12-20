//! Multi-projection cartography engine for Air Traffic airspace maps.
//!
//! Supports 6 projections (`Mercator`, `Equirectangular`, `Orthographic`,
//! `Azimuthal`, `Mollweide`, `Sinusoidal`) with exact center locking so the
//! tracked target projects to `(w * 0.5, h * 0.5)` on every projection.

use crate::{
    holo::{braille::BrailleGrid, color_rgb, fb::PixelFb},
    orbit::{Vec3, cross, direction, dot},
    theme::{self, BAR, EDGE, GRID, MUTED, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f64::consts::{FRAC_PI_2, PI, SQRT_2, TAU};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum AirProjection {
    #[default]
    Mercator,
    Equirectangular,
    Orthographic,
    Azimuthal,
    Mollweide,
    Sinusoidal,
}

impl AirProjection {
    pub const ALL: [Self; 6] = [
        Self::Mercator,
        Self::Equirectangular,
        Self::Orthographic,
        Self::Azimuthal,
        Self::Mollweide,
        Self::Sinusoidal,
    ];

    pub const fn step(self, forward: bool) -> Self {
        let n = Self::ALL.len();
        let i = self.index() as usize;
        let next = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        Self::ALL[next]
    }

    pub const fn index(self) -> u8 {
        match self {
            Self::Mercator => 0,
            Self::Equirectangular => 1,
            Self::Orthographic => 2,
            Self::Azimuthal => 3,
            Self::Mollweide => 4,
            Self::Sinusoidal => 5,
        }
    }

    pub const fn from_index(index: u8) -> Self {
        Self::ALL[(index as usize) % Self::ALL.len()]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Mercator => "Mercator",
            Self::Equirectangular => "Equirect",
            Self::Orthographic => "Ortho 3D",
            Self::Azimuthal => "Azimuth",
            Self::Mollweide => "Mollweide",
            Self::Sinusoidal => "Sinusoid",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Mercator => "Web Mercator",
            Self::Equirectangular => "Equirectangular",
            Self::Orthographic => "Orthographic 3D",
            Self::Azimuthal => "Azimuthal Radar",
            Self::Mollweide => "Mollweide Equal-Area",
            Self::Sinusoidal => "Sinusoidal World",
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn paint_twilight_cell(
    fb: &mut PixelFb,
    x: usize,
    y: usize,
    ci: usize,
    ri: usize,
    d: f32,
    night: [u8; 3],
    dusk: [u8; 3],
) {
    let (col, alpha) = if d <= -0.09 {
        (night, 0.80f32)
    } else {
        let t = ((0.08 - d) * (1.0 / 0.17)).clamp(0.0, 1.0);
        let band = t * (1.0 - t) * 1.40;
        let mix = [
            (f32::from(night[0]) + f32::from(dusk[0]) * band).min(255.0) as u8,
            (f32::from(night[1]) + f32::from(dusk[1]) * band).min(255.0) as u8,
            (f32::from(night[2]) + f32::from(dusk[2]) * band).min(255.0) as u8,
        ];
        (mix, t * 0.80)
    };
    if alpha > crate::holo::fb::bayer4(ci, ri) * 0.90 {
        fb.blend_block_u8(x, y, 2, col, 205);
    }
}

fn wrap_lon(deg: f64) -> f64 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

#[inline(always)]
fn merc_y_exact(lat: f64) -> f64 {
    lat.clamp(-85.0, 85.0).to_radians().tan().asinh()
}

// Exploit odd symmetry and halve the spacing as curvature rises near
// the poles. Linear interpolation error <= step² * sec(lat) * tan(lat) / 8
// (angles in radians), below 1.2e-5 in every interval.
const MERC_ERROR: f64 = 1.2e-5;

#[inline]
fn merc_y(lat: f64) -> f64 {
    static TABLE: std::sync::OnceLock<[f64; 512]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let x = i as f64;
            merc_y_exact(match i {
                0..128 => x * (50.0 / 128.0),
                128..256 => 50.0 + (x - 128.0) * (20.0 / 128.0),
                256..384 => 70.0 + (x - 256.0) * (10.0 / 128.0),
                _ => 80.0 + (x - 384.0) * (5.0 / 127.0),
            })
        })
    });
    let a = lat.abs().min(85.0);
    let x = if a < 50.0 {
        a * (128.0 / 50.0)
    } else if a < 70.0 {
        128.0 + (a - 50.0) * (128.0 / 20.0)
    } else if a < 80.0 {
        256.0 + (a - 70.0) * (128.0 / 10.0)
    } else {
        384.0 + (a - 80.0) * (127.0 / 5.0)
    };
    let i = (x as usize).min(510);
    (table[i] + (table[i + 1] - table[i]) * (x - i as f64)).copysign(lat)
}

fn mollweide_theta(lat_rad: f64) -> f64 {
    let target = PI * lat_rad.sin();
    if target.abs() >= PI - 1e-10 {
        return FRAC_PI_2.copysign(target);
    }
    let mut theta = lat_rad;
    for _ in 0..7 {
        let two = 2.0 * theta;
        let f = two + two.sin() - target;
        let df = 2.0 + 2.0 * two.cos();
        if df.abs() < 1e-10 {
            break;
        }
        theta -= f / df;
    }
    theta.clamp(-FRAC_PI_2, FRAC_PI_2)
}

#[derive(Clone, Copy)]
pub struct AirProj {
    kind: AirProjection,
    pub w: f64,
    pub h: f64,
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
    sx: f64,
    sy: f64,
    center_y_off: f64,
    scale: f64,
    front: Vec3,
    east: Vec3,
    north: Vec3,
}

impl AirProj {
    pub fn new(w: f64, h: f64, lat: f64, lon: f64, zoom: f64, kind: AirProjection) -> Self {
        let w = w.max(1.0);
        let h = h.max(1.0);
        let lat_c = lat.clamp(-85.0, 85.0);
        let lon_c = wrap_lon(lon);
        let front = direction(lat_c, lon_c);
        let east = direction(0.0, lon_c + 90.0);
        let north = cross(front, east);
        let (sx, sy, center_y_off, scale) = match kind {
            AirProjection::Mercator => (w * zoom / 360.0, h * zoom / TAU, merc_y_exact(lat_c), 1.0),
            AirProjection::Equirectangular => (w * zoom / 360.0, h * zoom / 180.0, lat_c, 1.0),
            AirProjection::Orthographic => (0.0, 0.0, 0.0, w.min(h) * 0.44 * zoom),
            AirProjection::Azimuthal => (0.0, 0.0, 0.0, w.min(h) * 0.45 * zoom / PI),
            AirProjection::Mollweide => {
                let s = (w / (4.0 * SQRT_2)).min(h / (2.0 * SQRT_2)) * 0.94 * zoom;
                let v0 = SQRT_2 * mollweide_theta(lat_c.to_radians()).sin();
                (0.0, 0.0, v0, s)
            }
            AirProjection::Sinusoidal => {
                let s = (w / TAU).min(h / PI) * 0.94 * zoom;
                (0.0, 0.0, lat_c.to_radians(), s)
            }
        };
        Self {
            kind,
            w,
            h,
            lat: lat_c,
            lon: lon_c,
            zoom,
            sx,
            sy,
            center_y_off,
            scale,
            front,
            east,
            north,
        }
    }

    pub const fn kind(&self) -> AirProjection {
        self.kind
    }

    pub const fn is_spherical(&self) -> bool {
        matches!(
            self.kind,
            AirProjection::Orthographic | AirProjection::Azimuthal
        )
    }

    pub fn project_vertex(&self, lat: f64, lon: f64, merc_y: f64, xyz: Vec3) -> Option<(f64, f64)> {
        match self.kind {
            AirProjection::Mercator => Some((
                self.w * 0.5 + wrap_lon(lon - self.lon) * self.sx,
                self.h * 0.5 - (merc_y - self.center_y_off) * self.sy,
            )),
            AirProjection::Equirectangular => Some((
                self.w * 0.5 + wrap_lon(lon - self.lon) * self.sx,
                self.h * 0.5 - (lat.clamp(-89.5, 89.5) - self.center_y_off) * self.sy,
            )),
            AirProjection::Orthographic => self.project_ortho_xyz(xyz),
            AirProjection::Azimuthal => self.project_azimuthal_xyz(xyz),
            AirProjection::Mollweide => self.project_mollweide(lat, lon),
            AirProjection::Sinusoidal => self.project_sinusoidal(lat, lon),
        }
    }

    pub fn is_hemisphere_visible(&self, center: Vec3, sin_rad: f64) -> bool {
        if self.kind == AirProjection::Orthographic {
            dot(center, self.front) >= -sin_rad - 0.02
        } else {
            true
        }
    }

    fn project_ortho_xyz(&self, v: Vec3) -> Option<(f64, f64)> {
        if dot(v, self.front) < 0.0 {
            return None;
        }
        Some((
            self.w * 0.5 + dot(v, self.east) * self.scale,
            self.h * 0.5 - dot(v, self.north) * self.scale,
        ))
    }

    fn project_azimuthal_xyz(&self, v: Vec3) -> Option<(f64, f64)> {
        let cos_c = dot(v, self.front).clamp(-1.0, 1.0);
        let ex = dot(v, self.east);
        let ny = dot(v, self.north);
        let sin_c = ex.hypot(ny);
        if sin_c < 1e-9 {
            return if cos_c >= 0.0 {
                Some((self.w * 0.5, self.h * 0.5))
            } else {
                None
            };
        }
        let k = (cos_c.acos() / sin_c) * self.scale;
        Some((self.w * 0.5 + ex * k, self.h * 0.5 - ny * k))
    }

    /// Fast path for dots only. Keep exact geometry for lines, camera
    /// offsets and any dot that could round to a different framebuffer row.
    #[inline]
    pub(crate) fn project_dot(&self, lat: f64, lon: f64) -> Option<(f64, f64)> {
        if self.kind != AirProjection::Mercator || !lat.is_finite() {
            return self.project(lat, lon);
        }
        let y = self.h * 0.5 - (merc_y(lat) - self.center_y_off) * self.sy;
        // GPU blips narrow to f32 before rounding, Braille dots use f64.
        let error = MERC_ERROR * self.sy.abs() + f64::from(f32::EPSILON) * (y.abs() + 1.0);
        if (y.fract().abs() - 0.5).abs() <= error {
            return self.project(lat, lon);
        }
        Some((self.w * 0.5 + wrap_lon(lon - self.lon) * self.sx, y))
    }

    pub fn project(&self, lat: f64, lon: f64) -> Option<(f64, f64)> {
        match self.kind {
            AirProjection::Mercator => Some((
                self.w * 0.5 + wrap_lon(lon - self.lon) * self.sx,
                self.h * 0.5 - (merc_y_exact(lat) - self.center_y_off) * self.sy,
            )),
            AirProjection::Equirectangular => Some((
                self.w * 0.5 + wrap_lon(lon - self.lon) * self.sx,
                self.h * 0.5 - (lat.clamp(-89.5, 89.5) - self.center_y_off) * self.sy,
            )),
            AirProjection::Orthographic => self.project_ortho_xyz(direction(lat, lon)),
            AirProjection::Azimuthal => self.project_azimuthal_xyz(direction(lat, lon)),
            AirProjection::Mollweide => self.project_mollweide(lat, lon),
            AirProjection::Sinusoidal => self.project_sinusoidal(lat, lon),
        }
    }

    /// Zero-inner-trig day/night terminator shader across all 6 projections.
    pub fn shade_twilight_gpu(&self, fb: &mut PixelFb, sun: Vec3, night: [u8; 3], dusk: [u8; 3]) {
        match self.kind {
            AirProjection::Mercator | AirProjection::Equirectangular => {
                self.shade_separable_twilight(fb, sun, night, dusk);
            }
            AirProjection::Orthographic => self.shade_ortho_twilight(fb, sun, night, dusk),
            AirProjection::Azimuthal => self.shade_azimuthal_twilight(fb, sun, night, dusk),
            AirProjection::Mollweide | AirProjection::Sinusoidal => {
                self.shade_pseudo_cyl_twilight(fb, sun, night, dusk);
            }
        }
    }

    fn shade_separable_twilight(&self, fb: &mut PixelFb, sun: Vec3, night: [u8; 3], dusk: [u8; 3]) {
        let step = 3usize;
        let nx = fb.w.div_ceil(step);
        let mut cols = Vec::with_capacity(nx);
        for ci in 0..nx {
            let x = ci * step;
            let lon = wrap_lon(self.lon + (x as f64 + 1.5 - self.w * 0.5) / self.sx).to_radians();
            let (sl, cl) = lon.sin_cos();
            cols.push((cl * sun[0] + sl * sun[1]) as f32);
        }
        let sun_z = sun[2] as f32;
        for (ri, y) in (0..fb.h).step_by(step).enumerate() {
            let Some(lat) = self.unproject_lat_y(y as f64 + 1.5) else {
                continue;
            };
            let (s_lat, c_lat) = lat.to_radians().sin_cos();
            let (sl_f, cl_f) = (s_lat as f32 * sun_z, c_lat as f32);
            for (ci, &col_dot) in cols.iter().enumerate() {
                let d = cl_f * col_dot + sl_f;
                if d < 0.08 {
                    paint_twilight_cell(fb, ci * step, y, ci, ri, d, night, dusk);
                }
            }
        }
    }

    pub const fn is_separable(&self) -> bool {
        matches!(
            self.kind,
            AirProjection::Mercator | AirProjection::Equirectangular
        )
    }

    /// Longitude independent of the row, only for cylindrical projections.
    pub fn unproject_lon_x(&self, px: f64) -> Option<f64> {
        self.is_separable()
            .then(|| wrap_lon(self.lon + (px - self.w * 0.5) / self.sx))
    }

    /// Latitude independent of the column, excluding rows beyond the map.
    pub fn unproject_lat_y(&self, py: f64) -> Option<f64> {
        if !self.is_separable() {
            return None;
        }
        let v = self.center_y_off + (self.h * 0.5 - py) / self.sy;
        if self.kind == AirProjection::Mercator {
            Some(v.sinh().atan().to_degrees().clamp(-85.0, 85.0))
        } else if (-90.0..=90.0).contains(&v) {
            Some(v)
        } else {
            None
        }
    }

    fn shade_ortho_twilight(&self, fb: &mut PixelFb, sun: Vec3, night: [u8; 3], dusk: [u8; 3]) {
        let (df, de, dn) = (
            dot(self.front, sun) as f32,
            dot(self.east, sun) as f32,
            dot(self.north, sun) as f32,
        );
        let (cx, cy, inv_s) = (
            self.w as f32 * 0.5,
            self.h as f32 * 0.5,
            (self.scale as f32).recip(),
        );
        let step = 3usize;
        for (ri, y) in (0..fb.h).step_by(step).enumerate() {
            let ny = (cy - (y as f32 + 1.5)) * inv_s;
            let ny2 = ny * ny;
            if ny2 > 1.0 {
                continue;
            }
            let base = ny * dn;
            for (ci, x) in (0..fb.w).step_by(step).enumerate() {
                let ex = (x as f32 + 1.5 - cx) * inv_s;
                let r2 = ex * ex + ny2;
                if r2 > 1.0 {
                    continue;
                }
                let d = (1.0 - r2).sqrt() * df + ex * de + base;
                if d < 0.08 {
                    paint_twilight_cell(fb, x, y, ci, ri, d, night, dusk);
                }
            }
        }
    }

    fn shade_azimuthal_twilight(&self, fb: &mut PixelFb, sun: Vec3, night: [u8; 3], dusk: [u8; 3]) {
        let (df, de, dn) = (
            dot(self.front, sun) as f32,
            dot(self.east, sun) as f32,
            dot(self.north, sun) as f32,
        );
        let (cx, cy, inv_s) = (
            self.w as f32 * 0.5,
            self.h as f32 * 0.5,
            (self.scale as f32).recip(),
        );
        let step = 4usize;
        let pi_f = std::f32::consts::PI;
        for (ri, y) in (0..fb.h).step_by(step).enumerate() {
            let dy = (cy - (y as f32 + 2.0)) * inv_s;
            let dy2 = dy * dy;
            if dy2 > pi_f * pi_f {
                continue;
            }
            for (ci, x) in (0..fb.w).step_by(step).enumerate() {
                let dx = (x as f32 + 2.0 - cx) * inv_s;
                let r2 = dx * dx + dy2;
                if r2 > pi_f * pi_f {
                    continue;
                }
                let rho = r2.sqrt();
                let d = if rho < 1e-6 {
                    df
                } else {
                    let (s, c) = rho.sin_cos();
                    let k = s / rho;
                    c * df + (dx * k) * de + (dy * k) * dn
                };
                if d < 0.08 {
                    paint_twilight_cell(fb, x, y, ci, ri, d, night, dusk);
                }
            }
        }
    }

    // Latitude in radians and the cosine that sets the width of this parallel.
    fn pseudo_row(&self, y: f64) -> Option<(f64, f64)> {
        let v = (self.h * 0.5 - y) / self.scale + self.center_y_off;
        if self.kind == AirProjection::Mollweide {
            let st = v / SQRT_2;
            if st.abs() > 1.0 {
                return None;
            }
            let theta = st.asin();
            let lat_r = ((2.0 * theta + (2.0 * theta).sin()) / PI)
                .clamp(-1.0, 1.0)
                .asin();
            Some((lat_r, theta.cos()))
        } else if v.abs() > FRAC_PI_2 {
            None
        } else {
            Some((v, v.cos()))
        }
    }

    fn pseudo_row_lat(&self, y: f64) -> Option<(f64, f64)> {
        let (lat_r, cos) = self.pseudo_row(y)?;
        let u_to_dlon = if cos.abs() < 1e-9 {
            0.0
        } else if self.kind == AirProjection::Mollweide {
            PI / (2.0 * SQRT_2 * cos * self.scale)
        } else {
            1.0 / (cos * self.scale)
        };
        Some((lat_r, u_to_dlon))
    }

    /// Prepare a row for repeated calls to `unproject_with_row`. The first
    /// component is latitude in degrees except on spherical projections,
    /// where latitude varies across the row and we retain the original y.
    pub fn unproject_row_state(&self, py: f64) -> Option<(f64, f64)> {
        if self.is_separable() {
            return Some((self.unproject_lat_y(py)?, 0.0));
        }
        if self.is_spherical() {
            return Some((py, 0.0));
        }
        let (lat_r, cos) = self.pseudo_row(py)?;
        Some((lat_r.to_degrees(), cos))
    }

    #[inline]
    pub fn unproject_with_row(&self, px: f64, row: (f64, f64)) -> Option<(f64, f64)> {
        let (lat, cos) = row;
        if self.is_spherical() {
            return self.unproject(px, row.0);
        }
        if self.is_separable() {
            return Some((lat, self.unproject_lon_x(px)?));
        }
        // Keep both divisions in scalar order. Folding scale into the
        // denominator changes rounding near seams and grid boundaries.
        let u = (px - self.w * 0.5) / self.scale;
        let dlon = if cos.abs() < 1e-9 {
            0.0
        } else if self.kind == AirProjection::Mollweide {
            PI * u / (2.0 * SQRT_2 * cos)
        } else {
            u / cos
        };
        if dlon.abs() > PI {
            return None;
        }
        Some((lat, wrap_lon(self.lon + dlon.to_degrees())))
    }

    fn shade_pseudo_cyl_twilight(
        &self,
        fb: &mut PixelFb,
        sun: Vec3,
        night: [u8; 3],
        dusk: [u8; 3],
    ) {
        let step = 3usize;
        let lon0 = self.lon.to_radians();
        for (ri, y) in (0..fb.h).step_by(step).enumerate() {
            let Some((lat_r, u_to_dlon)) = self.pseudo_row_lat(y as f64 + 1.5) else {
                continue;
            };
            if u_to_dlon == 0.0 {
                continue;
            }
            let (s_lat, c_lat) = lat_r.sin_cos();
            let step_dlon = step as f64 * u_to_dlon;
            let (ds, dc) = step_dlon.sin_cos();
            let first_dlon = (1.5 - self.w * 0.5) * u_to_dlon;
            let (mut s_lon, mut c_lon) = (lon0 + first_dlon).sin_cos();
            let mut dlon = first_dlon;
            for (ci, x) in (0..fb.w).step_by(step).enumerate() {
                if dlon.abs() <= PI {
                    let d = (c_lat * (c_lon * sun[0] + s_lon * sun[1]) + s_lat * sun[2]) as f32;
                    if d < 0.08 {
                        paint_twilight_cell(fb, x, y, ci, ri, d, night, dusk);
                    }
                }
                let nc = c_lon * dc - s_lon * ds;
                let ns = s_lon * dc + c_lon * ds;
                c_lon = nc;
                s_lon = ns;
                dlon += step_dlon;
            }
        }
    }

    fn project_mollweide(&self, lat: f64, lon: f64) -> Option<(f64, f64)> {
        let theta = mollweide_theta(lat.clamp(-89.5, 89.5).to_radians());
        let dlon = wrap_lon(lon - self.lon).to_radians();
        let u = (2.0 * SQRT_2 / PI) * dlon * theta.cos();
        let v = SQRT_2 * theta.sin();
        Some((
            self.w * 0.5 + u * self.scale,
            self.h * 0.5 - (v - self.center_y_off) * self.scale,
        ))
    }

    fn project_sinusoidal(&self, lat: f64, lon: f64) -> Option<(f64, f64)> {
        let phi = lat.clamp(-89.5, 89.5).to_radians();
        let dlon = wrap_lon(lon - self.lon).to_radians();
        let u = dlon * phi.cos();
        Some((
            self.w * 0.5 + u * self.scale,
            self.h * 0.5 - (phi - self.center_y_off) * self.scale,
        ))
    }

    pub fn unproject(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        match self.kind {
            AirProjection::Mercator => {
                let lon = wrap_lon(self.lon + (x - self.w * 0.5) / self.sx);
                let ny = self.center_y_off + (self.h * 0.5 - y) / self.sy;
                Some((ny.sinh().atan().to_degrees().clamp(-85.0, 85.0), lon))
            }
            AirProjection::Equirectangular => {
                let lon = wrap_lon(self.lon + (x - self.w * 0.5) / self.sx);
                let lat = self.center_y_off + (self.h * 0.5 - y) / self.sy;
                if (-90.0..=90.0).contains(&lat) {
                    Some((lat, lon))
                } else {
                    None
                }
            }
            AirProjection::Orthographic => self.unproject_ortho(x, y),
            AirProjection::Azimuthal => self.unproject_azimuthal(x, y),
            AirProjection::Mollweide => self.unproject_mollweide(x, y),
            AirProjection::Sinusoidal => self.unproject_sinusoidal(x, y),
        }
    }

    fn unproject_ortho(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let ex = (x - self.w * 0.5) / self.scale;
        let ny = (self.h * 0.5 - y) / self.scale;
        let r2 = ex * ex + ny * ny;
        if r2 > 1.0 {
            return None;
        }
        let fz = (1.0 - r2).sqrt();
        Some(vec3_to_latlon(self.basis_vec(fz, ex, ny)))
    }

    fn unproject_azimuthal(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let dx = (x - self.w * 0.5) / self.scale;
        let dy = (self.h * 0.5 - y) / self.scale;
        let rho = dx.hypot(dy);
        if rho > PI {
            return None;
        }
        if rho < 1e-9 {
            return Some((self.lat, self.lon));
        }
        let (s, c) = rho.sin_cos();
        Some(vec3_to_latlon(self.basis_vec(
            c,
            dx / rho * s,
            dy / rho * s,
        )))
    }

    fn unproject_mollweide(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let u = (x - self.w * 0.5) / self.scale;
        let v = (self.h * 0.5 - y) / self.scale + self.center_y_off;
        let st = v / SQRT_2;
        if st.abs() > 1.0 {
            return None;
        }
        let theta = st.asin();
        let ct = theta.cos();
        let dlon = if ct.abs() < 1e-9 {
            0.0
        } else {
            PI * u / (2.0 * SQRT_2 * ct)
        };
        if dlon.abs() > PI {
            return None;
        }
        let lat = ((2.0 * theta + (2.0 * theta).sin()) / PI)
            .clamp(-1.0, 1.0)
            .asin()
            .to_degrees();
        Some((lat, wrap_lon(self.lon + dlon.to_degrees())))
    }

    fn unproject_sinusoidal(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let u = (x - self.w * 0.5) / self.scale;
        let phi = (self.h * 0.5 - y) / self.scale + self.center_y_off;
        if phi.abs() > FRAC_PI_2 {
            return None;
        }
        let cl = phi.cos();
        let dlon = if cl.abs() < 1e-9 { 0.0 } else { u / cl };
        if dlon.abs() > PI {
            return None;
        }
        Some((phi.to_degrees(), wrap_lon(self.lon + dlon.to_degrees())))
    }

    fn basis_vec(&self, fz: f64, ex: f64, ny: f64) -> Vec3 {
        [
            self.front[0] * fz + self.east[0] * ex + self.north[0] * ny,
            self.front[1] * fz + self.east[1] * ex + self.north[1] * ny,
            self.front[2] * fz + self.east[2] * ex + self.north[2] * ny,
        ]
    }

    pub fn crosses_seam(&self, lon_a: f64, lon_b: f64) -> bool {
        if self.is_spherical() {
            return false;
        }
        let da = wrap_lon(lon_a - self.lon);
        let db = wrap_lon(lon_b - self.lon);
        (da - db).abs() > 170.0
    }

    pub fn seam_jump(&self, a: (f64, f64), b: (f64, f64)) -> bool {
        let dx = (b.0 - a.0).abs();
        let dy = (b.1 - a.1).abs();
        match self.kind {
            AirProjection::Mercator | AirProjection::Equirectangular => dx >= self.sx * 160.0,
            AirProjection::Orthographic => dx.hypot(dy) > self.scale * 0.55,
            AirProjection::Azimuthal => dx.hypot(dy) > self.scale * 1.4,
            AirProjection::Mollweide | AirProjection::Sinusoidal => dx > self.scale * 2.2,
        }
    }

    pub fn draw_frame_gpu(&self, fb: &mut PixelFb) {
        let pal = theme::pal();
        let grid = color_rgb(pal.grid);
        let edge = color_rgb(pal.edge);
        let prim = color_rgb(pal.primary);
        match self.kind {
            AirProjection::Mercator | AirProjection::Equirectangular => {
                self.draw_flat_grid_gpu(fb, grid);
            }
            AirProjection::Orthographic => {
                self.draw_curved_graticule_gpu(fb, grid);
                fb.ring_aa(
                    (self.w * 0.5) as f32,
                    (self.h * 0.5) as f32,
                    self.scale as f32,
                    prim,
                    0.9,
                    2.6,
                    0.85,
                    true,
                );
            }
            AirProjection::Azimuthal => {
                self.draw_azimuthal_radar_gpu(fb, grid, edge, prim);
            }
            AirProjection::Mollweide | AirProjection::Sinusoidal => {
                self.draw_curved_graticule_gpu(fb, grid);
                self.draw_world_limb_gpu(fb, edge);
            }
        }
    }

    fn draw_flat_grid_gpu(&self, fb: &mut PixelFb, grid: [u8; 3]) {
        for lon in (-180..180).step_by(30) {
            if let Some((x, _)) = self.project(0.0, lon as f64)
                && x >= 0.0
                && (x as usize) < fb.w
            {
                fb.vline_1px(x as usize, grid, 0.24, 4);
            }
        }
        for lat in (-60..=60).step_by(30) {
            if let Some((_, y)) = self.project(lat as f64, self.lon)
                && y >= 0.0
                && (y as usize) < fb.h
            {
                fb.hline_1px(y as usize, grid, 0.24, 4);
            }
        }
    }

    fn draw_azimuthal_radar_gpu(
        &self,
        fb: &mut PixelFb,
        grid: [u8; 3],
        edge: [u8; 3],
        prim: [u8; 3],
    ) {
        let (cx, cy) = ((self.w * 0.5) as f32, (self.h * 0.5) as f32);
        for deg in [30.0f64, 60.0, 90.0, 120.0, 150.0, 180.0] {
            let r = (deg.to_radians() * self.scale) as f32;
            let (col, alpha) = if deg >= 179.0 {
                (prim, 0.72)
            } else {
                (grid, 0.34)
            };
            fb.ring_aa(cx, cy, r, col, 0.65, 0.0, alpha, false);
        }
        let max_r = (PI * self.scale) as f32;
        for k in 0..12 {
            let (s, c) = (k as f32 * std::f32::consts::TAU / 12.0).sin_cos();
            let col = if k % 3 == 0 { edge } else { grid };
            fb.line_aa(
                (cx, cy),
                (cx + c * max_r, cy + s * max_r),
                col,
                0.5,
                0.0,
                0.26,
                false,
            );
        }
    }

    fn draw_curved_graticule_gpu(&self, fb: &mut PixelFb, grid: [u8; 3]) {
        for lat in [-60.0, -30.0, 0.0, 30.0, 60.0] {
            self.stroke_geo_gpu(
                fb,
                (-180..=180).step_by(6).map(|lo| (lat, lo as f64)),
                grid,
                0.28,
            );
        }
        for lon in (-180..180).step_by(30) {
            self.stroke_geo_gpu(
                fb,
                (-84..=84).step_by(6).map(|la| (la as f64, lon as f64)),
                grid,
                0.26,
            );
        }
    }

    fn draw_world_limb_gpu(&self, fb: &mut PixelFb, edge: [u8; 3]) {
        for sign in [-1.0, 1.0] {
            let lon = wrap_lon(self.lon + sign * 179.8);
            self.stroke_geo_gpu(
                fb,
                (-88..=88).step_by(4).map(|la| (la as f64, lon)),
                edge,
                0.68,
            );
        }
    }

    fn stroke_geo_gpu(
        &self,
        fb: &mut PixelFb,
        pts: impl Iterator<Item = (f64, f64)>,
        col: [u8; 3],
        alpha: f32,
    ) {
        let mut prev: Option<(f64, f64)> = None;
        for (la, lo) in pts {
            let Some(p) = self.project(la, lo) else {
                prev = None;
                continue;
            };
            if let Some(a) = prev
                && !self.seam_jump(a, p)
            {
                fb.line_aa(
                    (a.0 as f32, a.1 as f32),
                    (p.0 as f32, p.1 as f32),
                    col,
                    0.5,
                    0.0,
                    alpha,
                    false,
                );
            }
            prev = Some(p);
        }
    }

    pub fn draw_frame_braille(&self, grid: &mut BrailleGrid) {
        match self.kind {
            AirProjection::Orthographic => {
                grid.ring((self.w * 0.5, self.h * 0.5), self.scale, EDGE, 1);
            }
            AirProjection::Azimuthal => {
                for deg in [60.0f64, 120.0, 180.0] {
                    grid.ring(
                        (self.w * 0.5, self.h * 0.5),
                        deg.to_radians() * self.scale,
                        GRID,
                        0,
                    );
                }
            }
            _ => {
                for lon in (-180..180).step_by(60) {
                    if let Some((x, _)) = self.project(0.0, lon as f64) {
                        grid.grid_vline(x, GRID, 4);
                    }
                }
                for lat in [-60.0, 0.0, 60.0] {
                    if let Some((_, y)) = self.project(lat, self.lon) {
                        grid.grid_hline(y, GRID, 4);
                    }
                }
            }
        }
    }
}

fn vec3_to_latlon(v: Vec3) -> (f64, f64) {
    let lat = v[2].clamp(-1.0, 1.0).asin().to_degrees();
    let lon = v[1].atan2(v[0]).to_degrees();
    (lat, lon)
}

pub fn tab_rects(area: Rect, active: AirProjection) -> [(Rect, u8); 6] {
    let mut out = [(Rect::default(), 0u8); 6];
    if area.height < 10 || area.width < 34 {
        return out;
    }
    let bar = row(area, 1);
    let start = tab_window_start(bar.width, active.index() as usize);
    let mut x = bar.x + 1;
    let max_x = bar.right();
    for (idx, slot) in out.iter_mut().enumerate().skip(start) {
        let mode = AirProjection::ALL[idx];
        let w = (mode.label().len() as u16 + 2).min(max_x.saturating_sub(x));
        if w < 3 {
            break;
        }
        *slot = (Rect::new(x, bar.y, w, 1), idx as u8);
        x = x.saturating_add(w + 1);
    }
    out
}

fn tab_window_start(width: u16, active: usize) -> usize {
    let total: u16 = AirProjection::ALL
        .iter()
        .map(|m| m.label().len() as u16 + 3)
        .sum::<u16>()
        + 1;
    if width >= total {
        return 0;
    }
    let mut start = active;
    let mut used = AirProjection::ALL[active].label().len() as u16 + 3;
    while start > 0 {
        let prev = AirProjection::ALL[start - 1].label().len() as u16 + 3;
        if used + prev + 2 > width {
            break;
        }
        used += prev;
        start -= 1;
    }
    start
}

pub fn draw_tabs(buf: &mut Buffer, r: Rect, active: AirProjection, ascii: bool) {
    theme::fill(buf, r, BAR);
    let mut x = r.x + 1;
    let start = tab_window_start(r.width, active.index() as usize);
    for mode in &AirProjection::ALL[start..] {
        let text = format!(" {} ", mode.label());
        let w = (text.len() as u16).min(r.right().saturating_sub(x));
        if w < 3 {
            break;
        }
        let style = if *mode == active {
            theme::selected()
        } else {
            fg(MUTED).bg(BAR)
        };
        write(buf, Rect::new(x, r.y, w, 1), &text, style);
        x = x.saturating_add(w + 1);
    }
    let hint = if ascii { "A/D Projection" } else { "A/D Proj" };
    let free = r.right().saturating_sub(x);
    if free as usize >= hint.len() + 2 {
        let hx = r.right().saturating_sub(hint.len() as u16 + 1);
        write(
            buf,
            Rect::new(hx, r.y, hint.len() as u16, 1),
            hint,
            fg(MUTED).bg(BAR),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mercator_table_preserves_dot_rows_at_max_zoom() {
        let proj = AirProj::new(1440.0, 900.0, 38.75, 0.0, 16.0, AirProjection::Mercator);
        for i in -90000..=90000 {
            let lat = f64::from(i) / 1000.0;
            let exact = proj.project(lat, 0.0).unwrap().1;
            let dot = proj.project_dot(lat, 0.0).unwrap().1;
            assert!((merc_y(lat) - merc_y_exact(lat)).abs() < MERC_ERROR);
            assert!((dot - exact).abs() < 0.05);
            assert_eq!(dot.round(), exact.round());
            assert_eq!((dot as f32).round(), (exact as f32).round());
        }
    }

    #[test]
    fn row_unprojection_matches_scalar_bits() {
        let bits = |(lat, lon): (f64, f64)| (lat.to_bits(), lon.to_bits());
        for kind in AirProjection::ALL {
            for zoom in [0.72, 1.0, 3.05] {
                let p = AirProj::new(321.0, 179.0, 37.77, 179.8, zoom, kind);
                for y in (-20..205).step_by(3) {
                    let py = f64::from(y) + 0.5;
                    let row = p.unproject_row_state(py);
                    for x in (-40..365).step_by(2) {
                        let px = f64::from(x) + 0.5;
                        let expected = p.unproject(px, py).map(bits);
                        let actual = row.and_then(|r| p.unproject_with_row(px, r));
                        assert_eq!(actual.map(bits), expected, "{kind:?} ({px}, {py})");
                        let axes = p.unproject_lat_y(py).zip(p.unproject_lon_x(px));
                        assert_eq!(
                            axes.map(bits),
                            if p.is_separable() { expected } else { None }
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn all_six_projections_lock_center_and_roundtrip_inverse() {
        for kind in AirProjection::ALL {
            for zoom in [1.0, 2.0, 4.0] {
                let p = AirProj::new(640.0, 360.0, 37.77, -122.42, zoom, kind);
                let c = p.project(37.77, -122.42).expect("center visible");
                assert!(
                    (c.0 - 320.0).abs() < 0.5 && (c.1 - 180.0).abs() < 0.5,
                    "{kind:?} zoom {zoom}: got {c:?}"
                );
                let inv = p.unproject(c.0, c.1).expect("center unprojects");
                assert!(
                    (inv.0 - 37.77).abs() < 0.25 && wrap_lon(inv.1 + 122.42).abs() < 0.25,
                    "{kind:?} inverse mismatch: {inv:?}"
                );
            }
        }
    }

    #[test]
    fn orthographic_culls_back_hemisphere_and_frames_render_safely() {
        let ortho = AirProj::new(400.0, 300.0, 0.0, 0.0, 1.0, AirProjection::Orthographic);
        assert!(ortho.project(0.0, 180.0).is_none());
        let mut fb = PixelFb::default();
        fb.resize_fill_bg(200, 120, [0, 0, 0]);
        for kind in AirProjection::ALL {
            let p = AirProj::new(200.0, 120.0, 25.0, -40.0, 1.0, kind);
            p.draw_frame_gpu(&mut fb);
        }
        let rect = Rect::new(0, 0, 80, 14);
        let mut buf = Buffer::empty(rect);
        draw_tabs(&mut buf, row(rect, 1), AirProjection::Azimuthal, true);
        assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
    }
}
