//! Parametric 3D hologram catalogue backed by HOLOCORE (`crate::holo::mesh3d`).
use crate::scenes::SceneState;
use ratatui::{buffer::Buffer, layout::Rect};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mesh {
    #[default]
    Trefoil,
    Torus,
    Mobius,
    Klein,
    Lorenz,
    HarmonicSphere,
    Tesseract,
    DoubleHelix,
    DysonCore,
    BlackHole,
    Hyperboloid,
    HopfFibration,
}

impl Mesh {
    pub const ALL: [Self; 12] = [
        Self::Trefoil,
        Self::Torus,
        Self::Mobius,
        Self::Klein,
        Self::Lorenz,
        Self::HarmonicSphere,
        Self::Tesseract,
        Self::DoubleHelix,
        Self::DysonCore,
        Self::BlackHole,
        Self::Hyperboloid,
        Self::HopfFibration,
    ];

    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        const NAMES: [&str; 12] = [
            "Trefoil knot",
            "Torus",
            "Möbius strip",
            "Klein bottle",
            "Lorenz attractor",
            "Harmonic sphere",
            "4D Tesseract",
            "DNA double helix",
            "Dyson core",
            "Kerr black hole",
            "Hyperboloid lattice",
            "Hopf fibration",
        ];
        NAMES[self as usize]
    }

    pub fn spec_tag(self, ascii: bool) -> &'static str {
        match self {
            Self::Lorenz => "RK4 4800 PTS",
            Self::Tesseract => "4D HYPERCUBE",
            Self::DoubleHelix => "18 BP HELIX",
            Self::DysonCore => "3-AXIS GIMBAL",
            Self::BlackHole => "KERR METRIC",
            Self::HopfFibration => "S3 24-FIBER",
            _ if ascii => "FRESNEL 64x14",
            _ => "FRESNEL 64 × 14",
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

pub fn render(buf: &mut Buffer, area: Rect, state: &SceneState) {
    crate::holo::mesh3d::render(buf, area, state);
}
