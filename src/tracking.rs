use crate::{model::Snapshot, scenes::Kind};
use crossterm::event::KeyCode;
pub const DWELL: u64 = 270;

#[derive(Clone, Debug, Default)]
pub struct Tracking {
    pinned: Option<Target>,
    pub(crate) tour_disabled: bool,
    pub(crate) zoom: Option<u8>,
    pub(crate) table: bool,
    pub(crate) radar: bool,
    pub(crate) stock: Option<usize>,
}
impl Tracking {
    pub(crate) fn stock_index(&self, len: usize) -> Option<usize> {
        let cap = len.max(1);
        self.stock
            .map(|i| i % cap)
            .or_else(|| self.tour_disabled.then_some(0))
    }
    pub(crate) fn is_stock_locked(&self) -> bool {
        self.tour_disabled || self.stock.is_some()
    }
    pub(crate) fn index(&self, s: &Snapshot, tick: u64) -> usize {
        self.selection(s, tick).0
    }
    pub(crate) fn selection(&self, s: &Snapshot, tick: u64) -> (usize, bool) {
        let len = s.points.len().max(s.weather.len()).max(1);
        if let Some(i) = self.pinned.as_ref().and_then(|target| target.locate(s)) {
            return (i, true);
        }
        if self.tour_disabled {
            return (0, true);
        }
        ((tick / DWELL) as usize % len, false)
    }
    pub(crate) fn pin_index(&mut self, kind: Kind, s: &Snapshot, idx: usize) {
        if kind == Kind::Stocks {
            let count = stock_count(s);
            if count > 0 {
                self.stock = Some(idx % count);
                self.tour_disabled = true;
            }
            return;
        }
        let len = s.points.len().max(s.weather.len());
        if len > 0 {
            self.pinned = Target::at(s, idx % len);
            self.tour_disabled = true;
        }
    }
    pub(crate) fn scale(&self, tick: u64, locked: bool) -> f64 {
        if let Some(step) = self.zoom {
            return 2.0_f64.powi(i32::from(step));
        }
        if locked {
            return 2.0;
        }
        let t = (tick % DWELL) as f64 / DWELL as f64;
        1. + 1.8 * (std::f64::consts::PI * t).sin().powi(4)
    }
    pub(crate) fn action(&mut self, kind: Kind, s: &Snapshot, tick: u64, key: KeyCode) {
        if kind == Kind::Stocks {
            self.stock_action(stock_count(s), tick, key);
            return;
        }
        match key {
            KeyCode::Left | KeyCode::Right => {
                let len = s.points.len().max(s.weather.len());
                if len > 0 {
                    let i = self.index(s, tick);
                    let offset = if key == KeyCode::Right { 1 } else { len - 1 };
                    self.pinned = Target::at(s, (i + offset) % len);
                    self.tour_disabled = true;
                }
            }
            KeyCode::Char('t' | 'T') => self.toggle_tour(s, tick),
            KeyCode::Char('v' | 'V') if kind != Kind::Weather => self.cycle_view(kind),
            KeyCode::Char(c) if kind != Kind::Weather => {
                let delta = if c == '-' { -1 } else { 1 };
                let step = self.scale(tick, self.selection(s, tick).1).log2().round() as i8;
                self.zoom = Some((step + delta).clamp(0, 3) as u8);
            }
            _ => {}
        }
    }
    fn toggle_tour(&mut self, s: &Snapshot, tick: u64) {
        if self.tour_disabled || self.pinned.is_some() {
            self.tour_disabled = false;
            self.pinned = None;
            self.zoom = None;
        } else {
            let cur = self.index(s, tick);
            self.pinned = Target::at(s, cur);
            self.tour_disabled = true;
        }
    }
    fn stock_action(&mut self, len: usize, tick: u64, key: KeyCode) {
        if len == 0 {
            return;
        }
        match key {
            KeyCode::Left | KeyCode::Right => {
                let cur = self.stock.unwrap_or_else(|| (tick / DWELL) as usize % len) % len;
                let step = if key == KeyCode::Right { 1 } else { len - 1 };
                self.stock = Some((cur + step) % len);
                self.tour_disabled = true;
            }
            KeyCode::Char('t' | 'T') => {
                if self.tour_disabled || self.stock.is_some() {
                    self.tour_disabled = false;
                    self.stock = None;
                } else {
                    self.stock = Some((tick / DWELL) as usize % len);
                    self.tour_disabled = true;
                }
            }
            _ => {}
        }
    }
    fn cycle_view(&mut self, kind: Kind) {
        if kind != Kind::Satellites {
            self.table = !self.table;
            return;
        }
        if !self.radar && !self.table {
            self.radar = true;
        } else if self.radar {
            self.radar = false;
            self.table = true;
        } else {
            self.table = false;
        }
    }
}
fn stock_count(s: &Snapshot) -> usize {
    s.lines
        .iter()
        .filter(|line| line.split_whitespace().count() >= 3)
        .count()
}

#[derive(Clone, Debug)]
enum Target {
    Norad(u64),
    Aircraft(String),
    City(String),
    Label(String),
}
impl Target {
    fn at(s: &Snapshot, i: usize) -> Option<Self> {
        if let Some(city) = s.weather.get(i) {
            return Some(Self::City(city.city.clone()));
        }
        let p = s.points.get(i)?;
        if let Some(o) = &p.orbit {
            return Some(Self::Norad(o.norad));
        }
        if let Some(a) = &p.aircraft
            && !a.icao.is_empty()
        {
            return Some(Self::Aircraft(a.icao.clone()));
        }
        Some(Self::Label(p.label.clone()))
    }
    fn locate(&self, s: &Snapshot) -> Option<usize> {
        match self {
            Self::Norad(id) => s
                .points
                .iter()
                .position(|p| p.orbit.as_ref().is_some_and(|o| o.norad == *id)),
            Self::Aircraft(id) => s
                .points
                .iter()
                .position(|p| p.aircraft.as_ref().is_some_and(|a| a.icao == *id)),
            Self::City(name) => s.weather.iter().position(|c| c.city == *name),
            Self::Label(name) => s.points.iter().position(|p| p.label == *name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn track_survives_reordering_and_keeps_lock_until_toggled() {
        let mut s = Snapshot {
            points: (0..3).map(|i| crate::orbit::demo(i, 1, 1)).collect(),
            ..Snapshot::default()
        };
        let mut v = Tracking::default();
        // Pressing T during tour locks the current item permanently.
        v.action(Kind::Satellites, &s, DWELL, KeyCode::Char('t'));
        assert_eq!(v.selection(&s, 5 * DWELL), (1, true));
        // Pressing T while locked resumes tour mode.
        v.action(Kind::Satellites, &s, 5 * DWELL, KeyCode::Char('t'));
        assert_eq!(v.selection(&s, DWELL), (1, false));
        // Arrow pick locks permanently and survives reordering + temporary disappearance.
        v.action(Kind::Satellites, &s, 0, KeyCode::Left);
        assert_eq!(v.selection(&s, 0), (2, true));
        let tracked = s.points[2].clone();
        s.points.swap(0, 2);
        assert_eq!(v.selection(&s, 3 * DWELL), (0, true));
        s.points.remove(0);
        assert_eq!(v.selection(&s, 4 * DWELL), (0, true));
        // When the tracked satellite returns in a later refresh, lock re-acquires it.
        s.points.push(tracked);
        assert_eq!(v.selection(&s, 5 * DWELL), (2, true));
    }
    #[test]
    fn zoom_list_and_city_controls() {
        let s = Snapshot {
            weather: ["West", "East"]
                .map(|city| crate::model::CityWeather {
                    city: city.into(),
                    ..Default::default()
                })
                .to_vec(),
            ..Snapshot::default()
        };
        let mut v = Tracking::default();
        v.action(Kind::Weather, &s, 0, KeyCode::Right);
        assert_eq!(v.selection(&s, 0), (1, true));
        v.action(Kind::Weather, &s, 0, KeyCode::Char('v'));
        assert!(!v.table);
        v.action(Kind::Flights, &s, 0, KeyCode::Char('v'));
        assert!(v.table);
        for _ in 0..10 {
            v.action(Kind::Flights, &s, 0, KeyCode::Char('+'));
        }
        assert_eq!(v.scale(0, true), 8.);
        for _ in 0..10 {
            v.action(Kind::Flights, &s, 0, KeyCode::Char('-'));
        }
        assert_eq!(v.scale(0, true), 1.);
        v.action(Kind::Flights, &s, 0, KeyCode::Char('t'));
        assert_eq!(v.selection(&s, DWELL), (1, false));
        assert!(v.zoom.is_none());
    }
}
