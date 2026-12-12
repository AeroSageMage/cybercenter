use crate::{model::Snapshot, scenes::Kind};
use crossterm::event::KeyCode;
pub const DWELL: u64 = 270;

#[derive(Clone, Debug, Default)]
pub struct Tracking {
    pinned: Option<Target>,
    pub(crate) zoom: Option<u8>,
    pub(crate) table: bool,
    pub(crate) radar: bool,
    pub(crate) stock: Option<usize>,
}
impl Tracking {
    pub(crate) fn stock_index(&self, len: usize) -> Option<usize> {
        self.stock.map(|i| i % len.max(1))
    }
    pub(crate) fn index(&self, s: &Snapshot, tick: u64) -> usize {
        self.selection(s, tick).0
    }
    pub(crate) fn selection(&self, s: &Snapshot, tick: u64) -> (usize, bool) {
        let len = s.points.len().max(s.weather.len()).max(1);
        match self.pinned.as_ref().and_then(|target| target.locate(s)) {
            Some(i) => (i, true),
            None => ((tick / DWELL) as usize % len, false),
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
            let count = s
                .lines
                .iter()
                .filter(|line| line.split_whitespace().count() >= 3)
                .count();
            self.stock_action(count, tick, key);
            return;
        }
        match key {
            KeyCode::Left | KeyCode::Right => {
                let len = s.points.len().max(s.weather.len());
                if len > 0 {
                    let i = self.index(s, tick);
                    let offset = if key == KeyCode::Right { 1 } else { len - 1 };
                    self.pinned = Target::at(s, (i + offset) % len);
                }
            }
            KeyCode::Char('t' | 'T') => {
                self.pinned = None;
                self.zoom = None;
            }
            KeyCode::Char('v' | 'V') if kind != Kind::Weather => self.cycle_view(kind),
            KeyCode::Char(c) if kind != Kind::Weather => {
                let delta = if c == '-' { -1 } else { 1 };
                let step = self.scale(tick, self.selection(s, tick).1).log2().round() as i8;
                self.zoom = Some((step + delta).clamp(0, 3) as u8);
            }
            _ => {}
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
            }
            KeyCode::Char('t' | 'T') => self.stock = None,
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
    fn track_survives_reordering_and_resumes_tour_when_missing() {
        let mut s = Snapshot {
            points: (0..3).map(|i| crate::orbit::demo(i, 1, 1)).collect(),
            ..Snapshot::default()
        };
        let mut v = Tracking::default();
        v.action(Kind::Satellites, &s, 0, KeyCode::Left);
        assert_eq!(v.selection(&s, 0), (2, true));
        s.points.swap(0, 2);
        assert_eq!(v.selection(&s, 3 * DWELL), (0, true));
        s.points.remove(0);
        assert_eq!(v.selection(&s, DWELL), (1, false));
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
