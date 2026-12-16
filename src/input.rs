use crate::layout::{HitMap, HitTarget};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

const DOUBLE_CLICK_MS: u64 = 350;
const ORBIT_DAMPING: f32 = 0.90;
const ORBIT_SENSITIVITY: f32 = 0.02;
const MIN_PITCH: f32 = -1.2;
const MAX_PITCH: f32 = 1.2;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MouseAction {
    None,
    FocusPane(usize),
    FocusRail(usize),
    ToggleFullscreen(usize),
    CycleLayout,
    CycleTheme,
    SelectScopeTab(u8),
    SelectTelemetryTab(u8),
    SelectPlasmaTab(u8),
    SelectStarfieldTab(u8),
    SelectMatrixTab(u8),
    SelectAirProjTab(u8),
    SelectOpsecTab(u8),
    TriggerOpsecStrike,
    SelectGlobalThreatTab(u8),
    SelectSeismicTab(u8),
    SelectRadarTab(u8),
    SelectRadarProjTab(u8),
    OpenFlightSearch,
    ToggleTour,
    SelectTrackItem(usize),
    ScrollChannel(i8),
    ScrollPane { index: usize, delta: i8 },
    DragPane { index: usize, dx: i16, dy: i16 },
    EndDrag,
}

#[derive(Clone, Copy, Debug)]
struct Press {
    target: HitTarget,
    last_col: u16,
    last_row: u16,
    dragged: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MouseState {
    press: Option<Press>,
    last_click: Option<(HitTarget, u64)>,
}

impl MouseState {
    pub fn handle(&mut self, event: MouseEvent, hits: &HitMap, now_ms: u64) -> MouseAction {
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => self.press_left(event, hits),
            MouseEventKind::Up(MouseButton::Left) => self.release_left(event, hits, now_ms),
            MouseEventKind::Drag(MouseButton::Left) => self.drag_left(event),
            MouseEventKind::ScrollUp => scroll_at(hits, event.column, event.row, 1),
            MouseEventKind::ScrollDown => scroll_at(hits, event.column, event.row, -1),
            MouseEventKind::ScrollRight => scroll_at(hits, event.column, event.row, 1),
            MouseEventKind::ScrollLeft => scroll_at(hits, event.column, event.row, -1),
            _ => MouseAction::None,
        }
    }

    pub fn reset(&mut self) {
        self.press = None;
        self.last_click = None;
    }

    fn press_left(&mut self, event: MouseEvent, hits: &HitMap) -> MouseAction {
        self.press = hits.hit_test(event.column, event.row).map(|target| Press {
            target,
            last_col: event.column,
            last_row: event.row,
            dragged: false,
        });
        MouseAction::None
    }

    fn release_left(&mut self, event: MouseEvent, hits: &HitMap, now_ms: u64) -> MouseAction {
        let Some(press) = self.press.take() else {
            return MouseAction::None;
        };
        if press.dragged {
            return MouseAction::EndDrag;
        }
        if hits.hit_test(event.column, event.row) != Some(press.target) {
            return MouseAction::None;
        }
        self.click(press.target, now_ms)
    }

    fn click(&mut self, target: HitTarget, now_ms: u64) -> MouseAction {
        let double = self.last_click.is_some_and(|(last, at)| {
            last == target && now_ms.saturating_sub(at) <= DOUBLE_CLICK_MS
        });
        self.last_click = if double { None } else { Some((target, now_ms)) };
        if double {
            double_click_action(target)
        } else {
            click_action(target)
        }
    }

    fn drag_left(&mut self, event: MouseEvent) -> MouseAction {
        let Some(mut press) = self.press else {
            return MouseAction::None;
        };
        let HitTarget::Pane(index) = press.target else {
            return MouseAction::None;
        };
        let dx = axis_delta(event.column, press.last_col);
        let dy = axis_delta(event.row, press.last_row);
        press.last_col = event.column;
        press.last_row = event.row;
        press.dragged = true;
        self.press = Some(press);
        MouseAction::DragPane { index, dx, dy }
    }
}

fn click_action(target: HitTarget) -> MouseAction {
    match target {
        HitTarget::Pane(index) => MouseAction::FocusPane(index),
        HitTarget::RailSlot(index) => MouseAction::FocusRail(index),
        HitTarget::LayoutPill => MouseAction::CycleLayout,
        HitTarget::ThemePill => MouseAction::CycleTheme,
        HitTarget::ScopeTab(tab) => MouseAction::SelectScopeTab(tab),
        HitTarget::TelemetryTab(tab) => MouseAction::SelectTelemetryTab(tab),
        HitTarget::PlasmaTab(tab) => MouseAction::SelectPlasmaTab(tab),
        HitTarget::StarfieldTab(tab) => MouseAction::SelectStarfieldTab(tab),
        HitTarget::MatrixTab(tab) => MouseAction::SelectMatrixTab(tab),
        HitTarget::AirProjTab(tab) => MouseAction::SelectAirProjTab(tab),
        HitTarget::OpsecTab(tab) => MouseAction::SelectOpsecTab(tab),
        HitTarget::OpsecStrike => MouseAction::TriggerOpsecStrike,
        HitTarget::GlobalThreatTab(tab) => MouseAction::SelectGlobalThreatTab(tab),
        HitTarget::SeismicTab(tab) => MouseAction::SelectSeismicTab(tab),
        HitTarget::RadarTab(tab) => MouseAction::SelectRadarTab(tab),
        HitTarget::RadarProjTab(tab) => MouseAction::SelectRadarProjTab(tab),
        HitTarget::FlightSearch => MouseAction::OpenFlightSearch,
        HitTarget::ToggleTour => MouseAction::ToggleTour,
        HitTarget::SelectTrackItem(idx) => MouseAction::SelectTrackItem(usize::from(idx)),
    }
}

fn double_click_action(target: HitTarget) -> MouseAction {
    match target {
        HitTarget::Pane(index) | HitTarget::RailSlot(index) => MouseAction::ToggleFullscreen(index),
        _ => click_action(target),
    }
}

fn scroll_at(hits: &HitMap, col: u16, row: u16, delta: i8) -> MouseAction {
    match hits.hit_test(col, row) {
        Some(HitTarget::Pane(index)) => MouseAction::ScrollPane { index, delta },
        Some(HitTarget::RailSlot(_)) => MouseAction::ScrollChannel(delta),
        _ => MouseAction::None,
    }
}

fn axis_delta(now: u16, before: u16) -> i16 {
    (i32::from(now) - i32::from(before)).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitCamera {
    pub yaw_off: f32,
    pub pitch_off: f32,
    pub zoom: f32,
    pub yaw_vel: f32,
    pub pitch_vel: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            yaw_off: 0.0,
            pitch_off: 0.0,
            zoom: 1.0,
            yaw_vel: 0.0,
            pitch_vel: 0.0,
        }
    }
}

impl OrbitCamera {
    pub fn drag(&mut self, dx: i16, dy: i16) {
        let yaw_delta = f32::from(dx) * ORBIT_SENSITIVITY;
        let pitch_delta = f32::from(dy) * ORBIT_SENSITIVITY;
        self.yaw_off += yaw_delta;
        self.pitch_off = (self.pitch_off + pitch_delta).clamp(MIN_PITCH, MAX_PITCH);
        self.yaw_vel = yaw_delta;
        self.pitch_vel = pitch_delta;
    }

    pub fn zoom_step(&mut self, delta: i8) {
        self.zoom = (self.zoom + f32::from(delta) * 0.1).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    pub(crate) fn moving(&self) -> bool {
        self.yaw_vel != 0.0 || self.pitch_vel != 0.0
    }

    pub fn step_damping(&mut self) -> bool {
        const STILL: f32 = 0.0005;
        let (yaw, pitch) = (self.yaw_off, self.pitch_off);
        self.yaw_off += self.yaw_vel;
        self.pitch_off = (self.pitch_off + self.pitch_vel).clamp(MIN_PITCH, MAX_PITCH);
        self.yaw_vel *= ORBIT_DAMPING;
        self.pitch_vel *= ORBIT_DAMPING;
        if self.yaw_vel.abs() < STILL {
            self.yaw_vel = 0.0;
        }
        if self.pitch_vel.abs() < STILL {
            self.pitch_vel = 0.0;
        }
        (yaw, pitch) != (self.yaw_off, self.pitch_off)
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;
    use ratatui::layout::Rect;

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn hit_map() -> HitMap {
        let mut hits = HitMap::default();
        hits.push(Rect::new(0, 0, 10, 5), HitTarget::Pane(2));
        hits.push(Rect::new(10, 0, 4, 5), HitTarget::RailSlot(7));
        hits.push(Rect::new(15, 0, 4, 1), HitTarget::LayoutPill);
        hits.push(Rect::new(20, 0, 4, 1), HitTarget::ThemePill);
        hits.push(Rect::new(25, 0, 4, 1), HitTarget::ScopeTab(1));
        hits.push(Rect::new(30, 0, 4, 1), HitTarget::TelemetryTab(2));
        hits
    }

    fn click(state: &mut MouseState, hits: &HitMap, x: u16, y: u16, at: u64) -> MouseAction {
        state.handle(
            mouse(MouseEventKind::Down(MouseButton::Left), x, y),
            hits,
            at,
        );
        state.handle(mouse(MouseEventKind::Up(MouseButton::Left), x, y), hits, at)
    }

    #[test]
    fn click_targets_map_to_actions() {
        let hits = hit_map();
        let mut state = MouseState::default();
        assert_eq!(
            click(&mut state, &hits, 2, 2, 1_000),
            MouseAction::FocusPane(2)
        );
        state.reset();
        assert_eq!(
            click(&mut state, &hits, 11, 2, 2_000),
            MouseAction::FocusRail(7)
        );
        state.reset();
        assert_eq!(
            click(&mut state, &hits, 16, 0, 3_000),
            MouseAction::CycleLayout
        );
        state.reset();
        assert_eq!(
            click(&mut state, &hits, 21, 0, 4_000),
            MouseAction::CycleTheme
        );
        state.reset();
        assert_eq!(
            click(&mut state, &hits, 26, 0, 5_000),
            MouseAction::SelectScopeTab(1)
        );
        state.reset();
        assert_eq!(
            click(&mut state, &hits, 31, 0, 6_000),
            MouseAction::SelectTelemetryTab(2)
        );
    }

    #[test]
    fn double_click_uses_350_ms_window() {
        let hits = hit_map();
        let mut state = MouseState::default();
        assert_eq!(
            click(&mut state, &hits, 2, 2, 1_000),
            MouseAction::FocusPane(2)
        );
        assert_eq!(
            click(&mut state, &hits, 2, 2, 1_350),
            MouseAction::ToggleFullscreen(2)
        );
        assert_eq!(
            click(&mut state, &hits, 2, 2, 2_000),
            MouseAction::FocusPane(2)
        );
        assert_eq!(
            click(&mut state, &hits, 2, 2, 2_351),
            MouseAction::FocusPane(2)
        );
    }

    #[test]
    fn drag_emits_deltas_and_suppresses_click() {
        let hits = hit_map();
        let mut state = MouseState::default();
        state.handle(
            mouse(MouseEventKind::Down(MouseButton::Left), 2, 2),
            &hits,
            0,
        );
        assert_eq!(
            state.handle(
                mouse(MouseEventKind::Drag(MouseButton::Left), 5, 4),
                &hits,
                10
            ),
            MouseAction::DragPane {
                index: 2,
                dx: 3,
                dy: 2
            }
        );
        assert_eq!(
            state.handle(
                mouse(MouseEventKind::Drag(MouseButton::Left), 4, 6),
                &hits,
                20
            ),
            MouseAction::DragPane {
                index: 2,
                dx: -1,
                dy: 2
            }
        );
        assert_eq!(
            state.handle(
                mouse(MouseEventKind::Up(MouseButton::Left), 4, 6),
                &hits,
                30
            ),
            MouseAction::EndDrag
        );
    }

    #[test]
    fn scroll_targets_panes_and_rail() {
        let hits = hit_map();
        let mut state = MouseState::default();
        assert_eq!(
            state.handle(mouse(MouseEventKind::ScrollUp, 2, 2), &hits, 0),
            MouseAction::ScrollPane { index: 2, delta: 1 }
        );
        assert_eq!(
            state.handle(mouse(MouseEventKind::ScrollDown, 11, 2), &hits, 0),
            MouseAction::ScrollChannel(-1)
        );
        assert_eq!(
            state.handle(mouse(MouseEventKind::ScrollUp, 40, 2), &hits, 0),
            MouseAction::None
        );
    }

    #[test]
    fn camera_drag_damps_motion_and_clamps_pitch() {
        let mut camera = OrbitCamera::default();
        camera.drag(10, 200);
        assert_eq!(camera.zoom, 1.0);
        assert_eq!(camera.pitch_off, 1.2);
        let velocity = camera.yaw_vel;
        camera.step_damping();
        assert_eq!(camera.yaw_vel, velocity * 0.9);
        assert!(camera.yaw_off > 0.2);
        camera.drag(0, -500);
        camera.step_damping();
        assert_eq!(camera.pitch_off, -1.2);
    }

    #[test]
    fn camera_zoom_clamps_and_reset_restores_defaults() {
        let mut camera = OrbitCamera::default();
        for _ in 0..30 {
            camera.zoom_step(1);
        }
        assert_eq!(camera.zoom, 2.5);
        for _ in 0..50 {
            camera.zoom_step(-1);
        }
        assert_eq!(camera.zoom, 0.5);
        camera.drag(5, 5);
        camera.reset();
        assert_eq!(camera, OrbitCamera::default());
    }
}
