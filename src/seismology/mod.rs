//! Seismology & Tectonic Observatory channel.
//! Categories: Global Earthquakes, Active Volcanoes, Underwater Volcanoes, Tectonic Plate Shifts.
pub mod plates;

use crate::{
    model::SeismicReport,
    scenes::SceneState,
    theme::{MUTED, TEAL, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SeismicView {
    #[default]
    All,
    Quakes,
    Volcanoes,
    Submarine,
    Plates,
}

impl SeismicView {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Quakes,
        Self::Volcanoes,
        Self::Submarine,
        Self::Plates,
    ];

    pub const fn index(self) -> u8 {
        match self {
            Self::All => 0,
            Self::Quakes => 1,
            Self::Volcanoes => 2,
            Self::Submarine => 3,
            Self::Plates => 4,
        }
    }

    pub const fn from_index(i: u8) -> Self {
        match i % 5 {
            0 => Self::All,
            1 => Self::Quakes,
            2 => Self::Volcanoes,
            3 => Self::Submarine,
            _ => Self::Plates,
        }
    }

    pub const fn next(self) -> Self {
        Self::from_index(self.index() + 1)
    }

    pub const fn prev(self) -> Self {
        Self::from_index(self.index() + 4)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Quakes => "QUAKES",
            Self::Volcanoes => "VOLCANO",
            Self::Submarine => "SUBSEA",
            Self::Plates => "PLATES",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SeismicCtrl {
    pub view: SeismicView,
    pub cursor: usize,
    pub locked: bool,
    pub zoom_step: i8,
}

impl SeismicCtrl {
    pub fn zoom_factor(self) -> f64 {
        match self.zoom_step {
            i8::MIN..=-1 => 0.85,
            0 => 1.0,
            1 => 1.35,
            2 => 1.8,
            _ => 2.35,
        }
    }
}

pub fn tab_rects(area: Rect, _active: SeismicView) -> [(Rect, u8); 5] {
    let mut out = [(Rect::default(), 0); 5];
    if area.height < 2 || area.width < 16 {
        return out;
    }
    let bar = row(area, 0);
    let mut x = bar.x + 1;
    for (idx, view) in SeismicView::ALL.iter().enumerate() {
        let w = (view.label().len() as u16) + 2;
        if x + w <= bar.right() {
            out[idx] = (Rect::new(x, bar.y, w, 1), idx as u8);
        }
        x = x.saturating_add(w + 1);
    }
    out
}

pub fn render(buf: &mut Buffer, rect: Rect, report: Option<&SeismicReport>, state: &SceneState) {
    if rect.is_empty() {
        return;
    }
    let count = report.map_or(0, |r| r.events.len());
    write(
        buf,
        row(rect, 0),
        &format!(
            " SEISMOLOGY {}  EVENTS: {}",
            state.seismic_ctrl.view.label(),
            count
        ),
        fg(TEAL),
    );
    if rect.height > 2 {
        write(
            buf,
            row(rect, 2),
            " Initializing HOLOCORE tectonic engine...",
            fg(MUTED),
        );
    }
}
