//! Weather Radar & Tropical Cyclone Tracker channel.
use crate::{
    model::RadarReport,
    scenes::SceneState,
    theme::{MUTED, TEAL, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RadarView {
    #[default]
    Cyclone,
    Global,
}

impl RadarView {
    pub const ALL: [Self; 2] = [Self::Cyclone, Self::Global];

    pub const fn index(self) -> u8 {
        match self {
            Self::Cyclone => 0,
            Self::Global => 1,
        }
    }

    pub const fn from_index(i: u8) -> Self {
        match i % 2 {
            0 => Self::Cyclone,
            _ => Self::Global,
        }
    }

    pub const fn next(self) -> Self {
        Self::from_index(self.index() + 1)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cyclone => "STORM RADAR",
            Self::Global => "GLOBAL SWEEP",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RadarCtrl {
    pub view: RadarView,
    pub storm_index: usize,
    pub locked: bool,
    pub zoom_step: i8,
}

impl RadarCtrl {
    pub fn zoom_factor(self) -> f64 {
        match self.zoom_step {
            i8::MIN..=-1 => 0.72,
            0 => 1.0,
            1 => 1.4,
            2 => 1.9,
            _ => 2.5,
        }
    }
}

pub fn tab_rects(area: Rect, _active: RadarView) -> [(Rect, u8); 2] {
    let mut out = [(Rect::default(), 0); 2];
    if area.height < 2 || area.width < 18 {
        return out;
    }
    let bar = row(area, 0);
    let mut x = bar.x + 1;
    for (idx, view) in RadarView::ALL.iter().enumerate() {
        let w = (view.label().len() as u16) + 2;
        if x + w <= bar.right() {
            out[idx] = (Rect::new(x, bar.y, w, 1), idx as u8);
        }
        x = x.saturating_add(w + 1);
    }
    out
}

pub fn render(buf: &mut Buffer, rect: Rect, report: Option<&RadarReport>, state: &SceneState) {
    if rect.is_empty() {
        return;
    }
    let count = report.map_or(0, |r| r.cyclones.len());
    write(
        buf,
        row(rect, 0),
        &format!(
            " WEATHER RADAR {}  CYCLONES: {}",
            state.radar_ctrl.view.label(),
            count
        ),
        fg(TEAL),
    );
    if rect.height > 2 {
        write(
            buf,
            row(rect, 2),
            " Initializing HOLOCORE Doppler radar...",
            fg(MUTED),
        );
    }
}
