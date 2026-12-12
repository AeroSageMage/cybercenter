//! 3D shaded aerospace CAD / holographic spacecraft renderer for `sat_card`.
//! Builds true 3D-projected spacecraft meshes (painter-sorted shaded hull faces,
//! metallic gold MLI foil, translucent photovoltaic solar cell lattices, concave
//! geodesic parabolic dishes, optical barrels, and xenon thruster plumes).
use crate::{
    holo::{braille::BrailleGrid, color_rgb, fb::PixelFb},
    sat_card::SatClass,
    theme::{self, AMBER, MINT, TEAL},
};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
struct V3(f32, f32, f32);

impl V3 {
    fn sub(self, b: Self) -> Self {
        Self(self.0 - b.0, self.1 - b.1, self.2 - b.2)
    }
    fn cross(self, b: Self) -> Self {
        Self(
            self.1 * b.2 - self.2 * b.1,
            self.2 * b.0 - self.0 * b.2,
            self.0 * b.1 - self.1 * b.0,
        )
    }
    fn dot(self, b: Self) -> f32 {
        self.0 * b.0 + self.1 * b.1 + self.2 * b.2
    }
    fn unit(self) -> Self {
        let len = (self.0 * self.0 + self.1 * self.1 + self.2 * self.2)
            .sqrt()
            .max(1e-5);
        Self(self.0 / len, self.1 / len, self.2 / len)
    }
}

#[derive(Clone, Copy)]
enum Mat {
    GoldHull,
    SilverHull,
    SolarPanel,
    DishMesh,
    Accent,
    Optic,
    Plume,
}

struct Quad {
    pts: [V3; 4],
    mat: Mat,
    grid: (u8, u8),
}

struct Edge {
    a: V3,
    b: V3,
    mat: Mat,
    thick: f32,
}

struct GlowPt {
    pos: V3,
    mat: Mat,
    rad: f32,
}

#[derive(Default)]
struct SatScene {
    quads: Vec<Quad>,
    edges: Vec<Edge>,
    glows: Vec<GlowPt>,
}

impl SatScene {
    fn quad(&mut self, pts: [V3; 4], mat: Mat, grid: (u8, u8)) {
        self.quads.push(Quad { pts, mat, grid });
    }

    fn edge(&mut self, a: V3, b: V3, mat: Mat, thick: f32) {
        self.edges.push(Edge { a, b, mat, thick });
    }

    fn glow(&mut self, pos: V3, mat: Mat, rad: f32) {
        self.glows.push(GlowPt { pos, mat, rad });
    }

    /// Extruded 3D box `[x0..x1, y0..y1, z0..z1]`.
    fn box3(&mut self, lo: V3, hi: V3, mat: Mat) {
        let (x0, y0, z0) = (lo.0, lo.1, lo.2);
        let (x1, y1, z1) = (hi.0, hi.1, hi.2);
        let faces = [
            [
                V3(x0, y0, z1),
                V3(x1, y0, z1),
                V3(x1, y1, z1),
                V3(x0, y1, z1),
            ],
            [
                V3(x1, y0, z0),
                V3(x0, y0, z0),
                V3(x0, y1, z0),
                V3(x1, y1, z0),
            ],
            [
                V3(x0, y1, z0),
                V3(x0, y1, z1),
                V3(x1, y1, z1),
                V3(x1, y1, z0),
            ],
            [
                V3(x0, y0, z1),
                V3(x0, y0, z0),
                V3(x1, y0, z0),
                V3(x1, y0, z1),
            ],
            [
                V3(x1, y0, z1),
                V3(x1, y0, z0),
                V3(x1, y1, z0),
                V3(x1, y1, z1),
            ],
            [
                V3(x0, y0, z0),
                V3(x0, y0, z1),
                V3(x0, y1, z1),
                V3(x0, y1, z0),
            ],
        ];
        for f in faces {
            self.quad(f, mat, (0, 0));
        }
    }

    /// 3D octagonal/hexagonal cylinder along an axis (`axis`: 0=X, 1=Y, 2=Z).
    #[allow(clippy::too_many_arguments)]
    fn cylinder(
        &mut self,
        center: V3,
        axis: u8,
        r0: f32,
        r1: f32,
        len: f32,
        sides: usize,
        mat: Mat,
    ) {
        let half = len * 0.5;
        let ring_pt = |r: f32, h: f32, k: usize| {
            let (s, c) = (TAU * k as f32 / sides as f32).sin_cos();
            let (dx, dy, dz) = match axis {
                0 => (h, r * c, r * s),
                1 => (r * c, h, r * s),
                _ => (r * c, r * s, h),
            };
            V3(center.0 + dx, center.1 + dy, center.2 + dz)
        };
        for k in 0..sides {
            let kn = (k + 1) % sides;
            let a = ring_pt(r0, -half, k);
            let b = ring_pt(r0, -half, kn);
            let c = ring_pt(r1, half, kn);
            let d = ring_pt(r1, half, k);
            self.quad([a, b, c, d], mat, (0, 0));
        }
        // End cap rings for crisp silhouette.
        for &(r, h) in &[(r0, -half), (r1, half)] {
            for k in 0..sides {
                self.edge(ring_pt(r, h, k), ring_pt(r, h, (k + 1) % sides), mat, 0.85);
            }
        }
    }

    /// Angled 3D solar array wing with silicon cell grid subdivisions & structural yoke.
    #[allow(clippy::too_many_arguments)]
    fn solar_wing(&mut self, root: V3, span: V3, chord: V3, cols: u8, rows: u8) {
        let p0 = V3(
            root.0 - chord.0 * 0.5,
            root.1 - chord.1 * 0.5,
            root.2 - chord.2 * 0.5,
        );
        let p1 = V3(p0.0 + span.0, p0.1 + span.1, p0.2 + span.2);
        let p2 = V3(p1.0 + chord.0, p1.1 + chord.1, p1.2 + chord.2);
        let p3 = V3(p0.0 + chord.0, p0.1 + chord.1, p0.2 + chord.2);
        self.quad([p0, p1, p2, p3], Mat::SolarPanel, (cols, rows));
        // Central structural support spine running down the wing.
        let tip = V3(root.0 + span.0, root.1 + span.1, root.2 + span.2);
        self.edge(root, tip, Mat::GoldHull, 0.8);
    }

    /// 3D concave parabolic dish (facing +Y from apex `base`, radius `rad`, depth `depth`).
    fn parabolic_dish(&mut self, base: V3, rad: f32, depth: f32, segs: usize) {
        let rings = 3usize;
        let pt = |ri: usize, k: usize| {
            let f = ri as f32 / rings as f32;
            let r = rad * f;
            let y = base.1 + depth * f * f;
            let (s, c) = (TAU * k as f32 / segs as f32).sin_cos();
            V3(base.0 + r * c, y, base.2 + r * s)
        };
        for ri in 0..rings {
            for k in 0..segs {
                let kn = (k + 1) % segs;
                let a = pt(ri, k);
                let b = pt(ri, kn);
                let c = pt(ri + 1, kn);
                let d = pt(ri + 1, k);
                self.quad([a, b, c, d], Mat::DishMesh, (0, 0));
            }
        }
        // 3-leg feed horn tripod converging at the focal point above the bowl.
        let focus = V3(base.0, base.1 + depth * 1.95, base.2);
        for leg in 0..3usize {
            let k = (leg * segs) / 3;
            self.edge(pt(rings, k), focus, Mat::SilverHull, 0.85);
        }
        self.glow(focus, Mat::Accent, 3.2);
    }
}

fn build_model(class: SatClass) -> SatScene {
    let mut s = SatScene::default();
    match class {
        SatClass::SpaceStation => build_iss(&mut s),
        SatClass::Telescope => build_telescope(&mut s),
        SatClass::Constellation => build_constellation(&mut s),
        SatClass::Navigation => build_navigation(&mut s),
        SatClass::WeatherGeo => build_weather(&mut s),
        SatClass::ReconDish => build_recon_dish(&mut s),
        SatClass::IonProbe => build_ion_probe(&mut s),
    }
    s
}

fn build_iss(s: &mut SatScene) {
    // Integrated main truss backbone (-1.15 .. +1.15 along X) with diagonal bracing.
    s.box3(V3(-1.12, -0.05, -0.05), V3(1.12, 0.05, 0.05), Mat::GoldHull);
    // Pressurized cylindrical habitation modules along Z + cross-node along X.
    s.cylinder(V3(0.0, 0.0, 0.0), 2, 0.13, 0.13, 0.92, 8, Mat::SilverHull);
    s.cylinder(V3(0.0, 0.0, 0.08), 0, 0.10, 0.10, 0.62, 8, Mat::SilverHull);
    s.cylinder(V3(0.0, -0.14, 0.10), 1, 0.07, 0.05, 0.14, 6, Mat::Optic);
    // Twin angled radiator panels near center truss.
    s.solar_wing(
        V3(-0.34, 0.0, -0.06),
        V3(0.0, 0.05, -0.34),
        V3(0.14, 0.0, 0.0),
        2,
        3,
    );
    s.solar_wing(
        V3(0.34, 0.0, -0.06),
        V3(0.0, 0.05, -0.34),
        V3(0.14, 0.0, 0.0),
        2,
        3,
    );
    // 8 large angled double-sided solar array wings (4 outer pairs).
    for sx in [-1.02f32, -0.76, 0.76, 1.02] {
        s.solar_wing(
            V3(sx, 0.06, 0.0),
            V3(0.0, 0.72, 0.18),
            V3(0.16, 0.0, 0.0),
            2,
            6,
        );
        s.solar_wing(
            V3(sx, -0.06, 0.0),
            V3(0.0, -0.72, -0.18),
            V3(0.16, 0.0, 0.0),
            2,
            6,
        );
    }
    s.glow(V3(0.0, 0.12, 0.46), Mat::Accent, 2.8);
}

fn build_telescope(s: &mut SatScene) {
    // Cylindrical Hubble-style optical barrel + aft equipment bay.
    s.cylinder(V3(0.0, 0.08, 0.0), 1, 0.23, 0.21, 0.88, 10, Mat::SilverHull);
    s.cylinder(V3(0.0, -0.44, 0.0), 1, 0.27, 0.25, 0.28, 10, Mat::GoldHull);
    // Hinged angled aperture door open at +Y end + internal optic mirror glow.
    s.quad(
        [
            V3(-0.18, 0.52, -0.10),
            V3(0.18, 0.52, -0.10),
            V3(0.16, 0.78, -0.34),
            V3(-0.16, 0.78, -0.34),
        ],
        Mat::SilverHull,
        (0, 0),
    );
    s.glow(V3(0.0, 0.50, 0.04), Mat::Optic, 5.2);
    // Twin articulated solar paddles + S-band antenna booms.
    s.edge(
        V3(-0.34, 0.02, 0.0),
        V3(0.34, 0.02, 0.0),
        Mat::GoldHull,
        1.0,
    );
    s.solar_wing(
        V3(-0.34, 0.02, 0.0),
        V3(-0.74, 0.0, 0.0),
        V3(0.0, 0.36, 0.18),
        5,
        3,
    );
    s.solar_wing(
        V3(0.34, 0.02, 0.0),
        V3(0.74, 0.0, 0.0),
        V3(0.0, 0.36, 0.18),
        5,
        3,
    );
    s.edge(
        V3(0.0, 0.18, 0.22),
        V3(0.0, 0.30, 0.56),
        Mat::SilverHull,
        0.85,
    );
    s.edge(
        V3(0.0, -0.18, -0.22),
        V3(0.0, -0.30, -0.54),
        Mat::SilverHull,
        0.85,
    );
    s.glow(V3(0.0, 0.30, 0.56), Mat::Accent, 2.4);
}

fn build_constellation(s: &mut SatScene) {
    // Low-profile beveled Starlink-style flat spacecraft chassis.
    s.box3(
        V3(-0.56, -0.46, -0.28),
        V3(0.56, -0.32, 0.28),
        Mat::SilverHull,
    );
    s.box3(
        V3(-0.44, -0.52, -0.20),
        V3(0.44, -0.46, 0.20),
        Mat::GoldHull,
    );
    // Tall single articulated overhead solar wing (shark-fin configuration).
    s.edge(V3(0.0, -0.32, 0.0), V3(0.0, -0.16, 0.0), Mat::GoldHull, 1.1);
    s.solar_wing(
        V3(0.0, -0.16, 0.0),
        V3(0.0, 0.98, 0.16),
        V3(0.62, 0.0, 0.0),
        4,
        6,
    );
    // Nadir phased-array Ka-band antenna emitters + cyan Hall ion thruster glint.
    for x in [-0.28f32, 0.0, 0.28] {
        s.glow(V3(x, -0.54, 0.0), Mat::Accent, 2.2);
    }
    s.glow(V3(0.58, -0.39, 0.0), Mat::Plume, 4.0);
}

fn build_navigation(s: &mut SatScene) {
    // Octagonal gold-foil GNSS spacecraft bus.
    s.cylinder(V3(0.0, 0.06, 0.0), 1, 0.28, 0.28, 0.46, 8, Mat::GoldHull);
    // Nadir circular L-band helical antenna array ring (8 protruding helices).
    s.cylinder(V3(0.0, -0.22, 0.0), 1, 0.22, 0.24, 0.10, 8, Mat::SilverHull);
    for k in 0..8usize {
        let (sn, cs) = (TAU * k as f32 / 8.0).sin_cos();
        let p0 = V3(0.16 * cs, -0.27, 0.16 * sn);
        let p1 = V3(0.16 * cs, -0.52, 0.16 * sn);
        s.edge(p0, p1, Mat::Accent, 0.9);
    }
    s.glow(V3(0.0, -0.52, 0.0), Mat::Optic, 3.0);
    // Twin wide articulated multi-cell solar array wings.
    s.edge(
        V3(-0.36, 0.08, 0.0),
        V3(0.36, 0.08, 0.0),
        Mat::SilverHull,
        1.0,
    );
    s.solar_wing(
        V3(-0.36, 0.08, 0.0),
        V3(-0.76, 0.0, 0.0),
        V3(0.0, 0.34, 0.16),
        5,
        3,
    );
    s.solar_wing(
        V3(0.36, 0.08, 0.0),
        V3(0.76, 0.0, 0.0),
        V3(0.0, 0.34, 0.16),
        5,
        3,
    );
}

fn build_weather(s: &mut SatScene) {
    // GOES-style 3-axis stabilized cubic observatory bus.
    s.box3(V3(-0.26, -0.26, -0.26), V3(0.26, 0.26, 0.26), Mat::GoldHull);
    // Optical ABI Earth-imager hood + glowing lens aperture.
    s.box3(
        V3(-0.16, -0.44, -0.14),
        V3(0.16, -0.26, 0.18),
        Mat::SilverHull,
    );
    s.glow(V3(0.0, -0.46, 0.04), Mat::Optic, 3.8);
    // Sweeping single asymmetric solar wing on port side.
    s.edge(
        V3(-0.26, 0.0, 0.0),
        V3(-0.36, 0.0, 0.0),
        Mat::SilverHull,
        1.0,
    );
    s.solar_wing(
        V3(-0.36, 0.0, 0.0),
        V3(-0.78, 0.06, 0.0),
        V3(0.0, 0.44, 0.18),
        5,
        3,
    );
    // Starboard conical solar-sail boom + magnetometer truss.
    s.edge(
        V3(0.26, 0.02, 0.0),
        V3(0.86, 0.10, 0.0),
        Mat::SilverHull,
        0.9,
    );
    s.cylinder(V3(0.92, 0.11, 0.0), 0, 0.04, 0.22, 0.28, 8, Mat::DishMesh);
    s.edge(
        V3(0.16, 0.26, -0.10),
        V3(0.62, 0.70, -0.28),
        Mat::GoldHull,
        0.85,
    );
    s.glow(V3(0.62, 0.70, -0.28), Mat::Accent, 2.6);
}

fn build_recon_dish(s: &mut SatScene) {
    // Hexagonal radar electronics bus + nadir optical pod.
    s.cylinder(V3(0.0, -0.28, 0.0), 1, 0.24, 0.26, 0.34, 6, Mat::GoldHull);
    s.cylinder(V3(0.0, -0.52, 0.0), 1, 0.12, 0.16, 0.14, 6, Mat::SilverHull);
    s.glow(V3(0.0, -0.60, 0.0), Mat::Optic, 3.2);
    // Large 3D concave geodesic SAR parabolic umbrella dish mounted above bus.
    s.edge(
        V3(0.0, -0.11, 0.0),
        V3(0.0, 0.04, 0.0),
        Mat::SilverHull,
        1.1,
    );
    s.parabolic_dish(V3(0.0, 0.04, 0.0), 0.62, 0.26, 12);
    // Twin articulated solar wings extending from bus sides.
    s.edge(
        V3(-0.34, -0.28, 0.0),
        V3(0.34, -0.28, 0.0),
        Mat::SilverHull,
        0.95,
    );
    s.solar_wing(
        V3(-0.34, -0.28, 0.0),
        V3(-0.68, 0.0, 0.0),
        V3(0.0, 0.26, 0.14),
        4,
        2,
    );
    s.solar_wing(
        V3(0.34, -0.28, 0.0),
        V3(0.68, 0.0, 0.0),
        V3(0.0, 0.26, 0.14),
        4,
        2,
    );
}

fn build_ion_probe(s: &mut SatScene) {
    // Octagonal deep-space relay bus.
    s.cylinder(V3(0.0, 0.0, 0.0), 1, 0.26, 0.22, 0.38, 8, Mat::GoldHull);
    // Top high-gain parabolic comms dish.
    s.parabolic_dish(V3(0.0, 0.20, 0.0), 0.36, 0.15, 10);
    // Aft xenon ion thruster nozzle + blazing cyan-white exhaust plume.
    s.cylinder(V3(0.0, -0.28, 0.0), 1, 0.16, 0.10, 0.20, 8, Mat::SilverHull);
    s.edge(V3(0.0, -0.38, 0.0), V3(0.0, -0.78, 0.0), Mat::Plume, 1.3);
    s.glow(V3(0.0, -0.44, 0.0), Mat::Plume, 6.2);
    // Twin sweeping solar wings + twin whip antennas.
    s.solar_wing(
        V3(-0.30, 0.0, 0.0),
        V3(-0.76, -0.06, 0.0),
        V3(0.0, 0.28, 0.14),
        5,
        2,
    );
    s.solar_wing(
        V3(0.30, 0.0, 0.0),
        V3(0.76, -0.06, 0.0),
        V3(0.0, 0.28, 0.14),
        5,
        2,
    );
    s.edge(
        V3(-0.22, -0.14, 0.12),
        V3(-0.66, -0.58, 0.24),
        Mat::Accent,
        0.7,
    );
    s.edge(
        V3(0.22, -0.14, -0.12),
        V3(0.66, -0.58, -0.24),
        Mat::Accent,
        0.7,
    );
}

// ── 3D CAMERA & SHADED PAINTER RENDERER ──────────────────────────────────────

struct Cam3 {
    cx: f32,
    cy: f32,
    scale: f32,
    yaw: (f32, f32),
    pitch: (f32, f32),
    roll: (f32, f32),
}

impl Cam3 {
    fn new(w: f32, h: f32, yaw_rad: f32, pitch_rad: f32, roll_rad: f32) -> Self {
        Self {
            cx: w * 0.5,
            cy: h * 0.5,
            scale: (w * 0.42).min(h * 0.48).max(8.0),
            yaw: yaw_rad.sin_cos(),
            pitch: pitch_rad.sin_cos(),
            roll: roll_rad.sin_cos(),
        }
    }

    #[inline(always)]
    fn rot(&self, p: V3) -> V3 {
        let x1 = self.yaw.1 * p.0 + self.yaw.0 * p.2;
        let z1 = self.yaw.1 * p.2 - self.yaw.0 * p.0;
        let y2 = self.pitch.1 * p.1 - self.pitch.0 * z1;
        let z2 = self.pitch.0 * p.1 + self.pitch.1 * z1;
        V3(
            self.roll.1 * x1 - self.roll.0 * y2,
            self.roll.0 * x1 + self.roll.1 * y2,
            z2,
        )
    }

    #[inline(always)]
    fn project_rot(&self, r: V3) -> (f32, f32, f32) {
        let z = self.scale * 4.4 / (4.4 - r.2 * 0.52).max(1.2);
        (self.cx + r.0 * z, self.cy - r.1 * z, r.2)
    }

    #[inline(always)]
    fn project(&self, p: V3) -> (f32, f32, f32) {
        self.project_rot(self.rot(p))
    }
}

fn cached_model(class: SatClass) -> &'static SatScene {
    static MODELS: std::sync::OnceLock<[SatScene; 7]> = std::sync::OnceLock::new();
    let all = MODELS.get_or_init(|| {
        [
            build_model(SatClass::SpaceStation),
            build_model(SatClass::Telescope),
            build_model(SatClass::Constellation),
            build_model(SatClass::Navigation),
            build_model(SatClass::WeatherGeo),
            build_model(SatClass::ReconDish),
            build_model(SatClass::IonProbe),
        ]
    });
    let idx = match class {
        SatClass::SpaceStation => 0,
        SatClass::Telescope => 1,
        SatClass::Constellation => 2,
        SatClass::Navigation => 3,
        SatClass::WeatherGeo => 4,
        SatClass::ReconDish => 5,
        SatClass::IonProbe => 6,
    };
    &all[idx]
}

#[inline(always)]
fn shade_rgb(base: [u8; 3], light: f32) -> [u8; 3] {
    let k = light.clamp(0.18, 1.35);
    [
        (f32::from(base[0]) * k).min(255.0) as u8,
        (f32::from(base[1]) * k).min(255.0) as u8,
        (f32::from(base[2]) * k).min(255.0) as u8,
    ]
}

fn mat_colors(mat: Mat) -> ([u8; 3], [u8; 3], f32) {
    let pal = theme::pal();
    let prim = color_rgb(pal.primary);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let white = color_rgb(pal.text);
    match mat {
        Mat::GoldHull => (warn, white, 0.72),
        Mat::SilverHull => (white, prim, 0.44),
        Mat::SolarPanel => (
            [sec[0] / 3, (sec[1] as u16 * 3 / 4) as u8, sec[2]],
            sec,
            0.56,
        ),
        Mat::DishMesh => ([warn[0] / 2, warn[1] / 2, warn[2] / 2], warn, 0.34),
        Mat::Accent => (prim, white, 0.90),
        Mat::Optic => (sec, white, 0.92),
        Mat::Plume => (prim, alert, 0.88),
    }
}

#[inline(always)]
fn clip_tri_edge(val: f32, slope: f32, lo: &mut f32, hi: &mut f32) {
    if slope > 1e-8 {
        *lo = lo.max(-val / slope);
    } else if slope < -1e-8 {
        *hi = hi.min(-val / slope);
    } else if val < 0.0 {
        *lo = *hi + 1.0;
    }
}

fn fill_tri(
    fb: &mut PixelFb,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    rgb: [u8; 3],
    alpha: f32,
) {
    let det = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    if det.abs() < 0.5 {
        return;
    }
    let a_u8 = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    if a_u8 == 0 {
        return;
    }
    let inv = det.recip();
    let ds = [(c.1 - a.1) * inv, -(c.0 - a.0) * inv];
    let dt = [-(b.1 - a.1) * inv, (b.0 - a.0) * inv];
    let x0 = a.0.min(b.0).min(c.0).floor().max(0.0) as usize;
    let x1 = (a.0.max(b.0).max(c.0).ceil().max(0.0) as usize).min(fb.w);
    let y0 = a.1.min(b.1).min(c.1).floor().max(0.0) as usize;
    let y1 = (a.1.max(b.1).max(c.1).ceil().max(0.0) as usize).min(fb.h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let span = (x1 - x0 - 1) as f32;
    let dx0 = x0 as f32 + 0.5 - a.0;
    let (inv_a, sr, sg, sb) = (
        256 - a_u8,
        u32::from(rgb[0]) * a_u8,
        u32::from(rgb[1]) * a_u8,
        u32::from(rgb[2]) * a_u8,
    );
    let stride = fb.w * 4;
    for y in y0..y1 {
        let dy = y as f32 + 0.5 - a.1;
        let s0 = dx0 * ds[0] + dy * ds[1];
        let t0 = dx0 * dt[0] + dy * dt[1];
        let (mut lo, mut hi) = (0.0f32, span);
        clip_tri_edge(s0 + 0.002, ds[0], &mut lo, &mut hi);
        clip_tri_edge(t0 + 0.002, dt[0], &mut lo, &mut hi);
        clip_tri_edge(1.002 - s0 - t0, -(ds[0] + dt[0]), &mut lo, &mut hi);
        if lo > hi || hi < 0.0 {
            continue;
        }
        let k0 = lo.ceil().max(0.0) as usize;
        let k1 = (hi.floor() as usize).min(x1 - x0 - 1);
        if k0 > k1 {
            continue;
        }
        let row = &mut fb.rgba[y * stride..(y + 1) * stride];
        for px in row[(x0 + k0) * 4..(x0 + k1 + 1) * 4].as_chunks_mut::<4>().0 {
            px[0] = ((u32::from(px[0]) * inv_a + sr) >> 8) as u8;
            px[1] = ((u32::from(px[1]) * inv_a + sg) >> 8) as u8;
            px[2] = ((u32::from(px[2]) * inv_a + sb) >> 8) as u8;
            px[3] = 255;
        }
    }
}

fn lerp2(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn draw_quad_gpu(fb: &mut PixelFb, cam: &Cam3, q: &Quad, r: [V3; 4]) {
    let p: [(f32, f32, f32); 4] = std::array::from_fn(|i| cam.project_rot(r[i]));
    let norm = r[1].sub(r[0]).cross(r[3].sub(r[0])).unit();
    let light_dir = V3(-0.45, 0.72, 0.52).unit();
    let lambert = 0.42 + 0.78 * norm.dot(light_dir).abs();
    let (fill_base, edge_col, fill_alpha) = mat_colors(q.mat);
    let fill_rgb = shade_rgb(fill_base, lambert);
    let p2 = [
        (p[0].0, p[0].1),
        (p[1].0, p[1].1),
        (p[2].0, p[2].1),
        (p[3].0, p[3].1),
    ];
    fill_tri(fb, p2[0], p2[1], p2[2], fill_rgb, fill_alpha);
    fill_tri(fb, p2[0], p2[2], p2[3], fill_rgb, fill_alpha);
    // Internal solar-panel photovoltaic silicon cell lattice.
    let (cols, rows) = q.grid;
    for c in 1..cols {
        let t = f32::from(c) / f32::from(cols);
        fb.line_aa(
            lerp2(p2[0], p2[1], t),
            lerp2(p2[3], p2[2], t),
            edge_col,
            0.45,
            0.0,
            0.48,
            true,
        );
    }
    for rw in 1..rows {
        let t = f32::from(rw) / f32::from(rows);
        fb.line_aa(
            lerp2(p2[0], p2[3], t),
            lerp2(p2[1], p2[2], t),
            edge_col,
            0.45,
            0.0,
            0.48,
            true,
        );
    }
    for k in 0..4 {
        fb.line_aa(p2[k], p2[(k + 1) & 3], edge_col, 0.65, 1.0, 0.86, true);
    }
}

pub(crate) fn render_sat_3d_gpu(fb: &mut PixelFb, class: SatClass, norad: u64, tick: u64) {
    let scene = cached_model(class);
    let phase = (tick as f32 * 0.018) + (norad % 31) as f32 * 0.17;
    let yaw = 0.56 + phase.sin() * 0.42;
    let pitch = 0.40 + (phase * 0.63).cos() * 0.12;
    let roll = -0.18 + (phase * 0.41).sin() * 0.06;
    let cam = Cam3::new(fb.w as f32, fb.h as f32, yaw, pitch, roll);
    // Subtle deep-space micro-stars + circular orbital drafting ring behind spacecraft.
    let pal = theme::pal();
    let edge = color_rgb(pal.edge);
    fb.ring_aa(
        cam.cx,
        cam.cy,
        cam.scale * 1.04,
        edge,
        0.5,
        0.0,
        0.24,
        false,
    );
    // Painter-sort all 3D quads back-to-front by rotated depth Z (rotate once, reuse scratch!).
    thread_local! {
        static ORDER_SCRATCH: std::cell::RefCell<Vec<(usize, f32, [V3; 4])>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    ORDER_SCRATCH.with(|cell| {
        let mut order = cell.borrow_mut();
        order.clear();
        order.reserve(scene.quads.len());
        for (idx, q) in scene.quads.iter().enumerate() {
            let r: [V3; 4] = std::array::from_fn(|k| cam.rot(q.pts[k]));
            let z = (r[0].2 + r[1].2 + r[2].2 + r[3].2) * 0.25;
            order.push((idx, z, r));
        }
        order.sort_by(|a, b| a.1.total_cmp(&b.1));
        for &(idx, _, r) in order.iter() {
            draw_quad_gpu(fb, &cam, &scene.quads[idx], r);
        }
    });
    for e in &scene.edges {
        let pa = cam.project(e.a);
        let pb = cam.project(e.b);
        let (_, col, _) = mat_colors(e.mat);
        fb.line_aa((pa.0, pa.1), (pb.0, pb.1), col, e.thick, 1.4, 0.94, true);
    }
    for g in &scene.glows {
        let pg = cam.project(g.pos);
        let (col, hi, _) = mat_colors(g.mat);
        fb.dot_glow(pg.0, pg.1, col, 0.0, g.rad * 2.2, 0.55, true);
        fb.dot_glow(pg.0, pg.1, hi, g.rad * 0.42, g.rad, 0.95, true);
    }
}

pub(crate) fn render_sat_3d_braille(
    grid: &mut BrailleGrid,
    class: SatClass,
    norad: u64,
    tick: u64,
) {
    let scene = cached_model(class);
    let phase = (tick as f32 * 0.018) + (norad % 31) as f32 * 0.17;
    let cam = Cam3::new(
        grid.width() as f32,
        grid.height() as f32,
        0.56 + phase.sin() * 0.42,
        0.40,
        -0.18,
    );
    for q in &scene.quads {
        let p: [(f64, f64); 4] = std::array::from_fn(|i| {
            let v = cam.project(q.pts[i]);
            (f64::from(v.0), f64::from(v.1))
        });
        let ink = match q.mat {
            Mat::GoldHull | Mat::DishMesh => AMBER,
            Mat::SolarPanel => TEAL,
            _ => MINT,
        };
        for k in 0..4 {
            grid.line(p[k], p[(k + 1) & 3], ink, 3);
        }
    }
    for e in &scene.edges {
        let a = cam.project(e.a);
        let b = cam.project(e.b);
        grid.line(
            (f64::from(a.0), f64::from(a.1)),
            (f64::from(b.0), f64::from(b.1)),
            AMBER,
            3,
        );
    }
}
