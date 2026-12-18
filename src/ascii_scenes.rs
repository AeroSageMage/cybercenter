//! Facade delegating Starfield, Wireframe, and Plasma channels to their dedicated engines.
use crate::scenes::SceneState;
use ratatui::{buffer::Buffer, layout::Rect};

/// Multi-mode HD starfield (`crate::starfield`).
pub fn starfield(buf: &mut Buffer, rect: Rect, state: &SceneState) {
    crate::starfield::render(buf, rect, state, state.starfield_mode, state.starfield_salt);
}

/// The wireframe channel runs on HOLOCORE 3D (`holo::mesh3d`).
pub use crate::mesh::render as wireframe;

/// The plasma channel runs on the Ultra-HD multi-mode engine (`crate::plasma`).
pub use crate::plasma::render as plasma;

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;
    use std::{collections::BTreeMap, sync::OnceLock};

    static EMPTY: OnceLock<BTreeMap<String, crate::model::Snapshot>> = OnceLock::new();

    fn state(tick: u64) -> SceneState<'static> {
        SceneState {
            tick,
            clock: 1_791_072_000,
            seed: 0xabc1_2312,
            rotation: 0,
            tracking: None,
            telemetry_page: Default::default(),
            telemetry_ctrl: Default::default(),
            audio: None,
            signals: None,
            probe: None,
            observer: ("San Francisco", 37.77, -122.42),
            demo: true,
            mesh: Default::default(),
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
            accent: crate::theme::MINT,
            ascii: true,
            reduced_color: false,
            reactive: false,
            snapshots: EMPTY.get_or_init(BTreeMap::new),
        }
    }

    fn render(scene: fn(&mut Buffer, Rect, &SceneState<'_>), tick: u64) -> String {
        let rect = Rect::new(0, 0, 48, 16);
        let mut buffer = Buffer::empty(rect);
        scene(&mut buffer, rect, &state(tick));
        buffer
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    }

    #[test]
    fn scenes_are_distinct_and_animate_with_tick() {
        let scenes = [
            starfield as fn(&mut Buffer, Rect, &SceneState),
            wireframe,
            plasma,
        ];
        let first: Vec<_> = scenes.iter().map(|scene| render(*scene, 0)).collect();
        let later: Vec<_> = scenes.iter().map(|scene| render(*scene, 7)).collect();
        assert_ne!(first[0], first[1]);
        assert_ne!(first[0], first[2]);
        assert_ne!(first[1], first[2]);
        for (a, b) in first.iter().zip(later) {
            assert_ne!(*a, b);
        }
    }

    #[test]
    fn tiny_rectangles_and_reduced_color_are_safe() {
        let rect = Rect::new(0, 0, 1, 1);
        for scene in [
            starfield as fn(&mut Buffer, Rect, &SceneState),
            wireframe,
            plasma,
        ] {
            let mut buffer = Buffer::empty(rect);
            let mut state = state(0);
            state.reduced_color = true;
            scene(&mut buffer, rect, &state);
            assert!(buffer.content[0].symbol().is_ascii());
            assert_eq!(buffer.content[0].fg, Color::White);
        }
    }
}
