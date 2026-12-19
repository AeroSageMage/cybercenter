use crate::{
    keymap::WidgetOp,
    model::{ExtPayload, Snapshot, SnapshotLookup},
    ocean_cargo_lanes::{Cell, YEARS, archive_focus},
    providers::{
        baltic_ais,
        ocean_ais::{self, Class, Fix, OceanSnapshot, Vessel},
    },
};

#[derive(Clone, Copy)]
pub(crate) struct Sector {
    pub name: &'static str,
    pub west: f32,
    pub east: f32,
    pub south: f32,
    pub north: f32,
}
impl Sector {
    pub fn contains(self, p: Fix) -> bool {
        (self.west..=self.east).contains(&p.lon) && (self.south..=self.north).contains(&p.lat)
    }
}
const BALTIC: usize = 5;
pub(crate) const SECTORS: [Sector; 6] = [
    Sector {
        name: "NORTH SEA / SKAGERRAK",
        west: -4.,
        east: 13.,
        south: 53.,
        north: 61.,
    },
    Sector {
        name: "NORWEGIAN COAST",
        west: 2.,
        east: 16.,
        south: 59.5,
        north: 66.,
    },
    Sector {
        name: "NORWEGIAN FAR NORTH",
        west: 8.,
        east: 33.,
        south: 65.5,
        north: 72.8,
    },
    Sector {
        name: "SOUTHERN CALIFORNIA",
        west: -120.,
        east: -116.,
        south: 32.,
        north: 35.,
    },
    Sector {
        name: "NEW YORK BIGHT",
        west: -75.,
        east: -71.,
        south: 39.5,
        north: 42.,
    },
    Sector {
        name: "GULF OF FINLAND",
        west: 22.,
        east: 31.,
        south: 58.8,
        north: 61.,
    },
];

#[derive(Clone, Copy, Debug)]
pub(crate) enum Pick {
    Ship(u32),
    Minute(usize),
    Lane(Cell),
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct CargoCtrl {
    pub zone: usize,
    pub filter: usize,
    pub selected: Option<u32>,
    minute: usize,
    pub lanes: bool,
    pub lane_year: usize,
    pub lane_cell: Cell,
    since: Option<u64>,
}
impl Default for CargoCtrl {
    fn default() -> Self {
        Self {
            zone: 0,
            filter: 0,
            selected: None,
            minute: 20,
            lanes: false,
            lane_year: 1,
            lane_cell: Cell(0, 0),
            since: None,
        }
    }
}

pub(crate) fn source(
    data: &dyn SnapshotLookup,
    demo: bool,
    c: CargoCtrl,
    tick: u64,
) -> Option<&OceanSnapshot> {
    from_snapshot(data.get(c.provider()), demo, c, tick)
}

pub(crate) fn from_snapshot(
    snap: Option<&Snapshot>,
    demo: bool,
    c: CargoCtrl,
    tick: u64,
) -> Option<&OceanSnapshot> {
    if c.archive() {
        return Some(ocean_ais::noaa(c.zone - 3, c.minute(tick)));
    }
    if demo {
        return Some(if c.baltic() {
            baltic_ais::demo()
        } else {
            ocean_ais::demo()
        });
    }
    match snap?.ext.as_deref()? {
        ExtPayload::OceanCargo(s) => Some(s),
        _ => None,
    }
}

pub(crate) fn visible(s: Option<&OceanSnapshot>, c: CargoCtrl, clock: u64) -> Vec<&Vessel> {
    let Some(s) = s else {
        return vec![];
    };
    let clock = if s.archive { s.as_of } else { clock as i64 };
    s.vessels
        .iter()
        .filter(|v| {
            let fresh = s.archive || (-60..=720).contains(&(clock - v.reported_at));
            fresh && SECTORS[c.zone].contains(v.latest) && c.admits(v.class)
        })
        .collect()
}

impl CargoCtrl {
    pub fn baltic(self) -> bool {
        self.zone == BALTIC
    }
    pub fn provider(self) -> &'static str {
        if self.baltic() {
            "baltic_ais"
        } else {
            "ocean_ais"
        }
    }
    pub fn archive(self) -> bool {
        matches!(self.zone, 3 | 4)
    }
    pub fn minute(self, tick: u64) -> usize {
        (self.minute
            + self
                .since
                .map_or(0, |s| (tick.saturating_sub(s) / 48 % 21) as usize))
            % 21
    }
    pub fn touring(self) -> bool {
        self.since.is_some()
    }
    pub fn admits(self, class: Class) -> bool {
        matches!(
            (self.filter, class),
            (0, _) | (1, Class::Cargo) | (2, Class::Tanker)
        )
    }
    pub fn focus<'a>(self, rows: &[&'a Vessel]) -> Option<&'a Vessel> {
        match self.selected {
            Some(id) => rows.iter().copied().find(|v| v.mmsi == id),
            None => rows.first().copied(),
        }
    }
    pub fn pick(&mut self, p: Pick, tick: u64) {
        self.minute = self.minute(tick);
        self.since = None;
        match p {
            Pick::Ship(id) => self.selected = Some(id),
            Pick::Minute(m) => self.minute = m.min(20),
            Pick::Lane(cell) if self.lanes => self.lane_cell = cell,
            Pick::Lane(_) => {}
        }
    }
    pub fn action(&mut self, op: WidgetOp, tick: u64, rows: &[&Vessel]) {
        if self.lanes {
            self.lane_action(op);
            return;
        }
        match op {
            WidgetOp::Tab(d) => {
                self.zone = (self.zone as isize + isize::from(d)).rem_euclid(SECTORS.len() as isize)
                    as usize;
                self.selected = None;
                self.since = None;
            }
            WidgetOp::Item(d) => self.step(d, tick, rows),
            WidgetOp::View => {
                self.filter = (self.filter + 1) % 3;
                self.selected = None;
            }
            WidgetOp::Verb => self.verb(tick),
            _ if self.archive() => self.replay_action(op, tick),
            _ => {}
        }
    }
    fn verb(&mut self, tick: u64) {
        if self.archive() && self.selected.is_none() {
            self.minute = self.minute(tick);
            self.since = None;
            self.lanes = true;
            self.lane_cell = archive_focus(self.zone);
        } else {
            self.selected = None;
        }
    }
    fn replay_action(&mut self, op: WidgetOp, tick: u64) {
        match op {
            WidgetOp::Zoom(d) => self.pick(
                Pick::Minute(self.minute(tick).saturating_add_signed(isize::from(d))),
                tick,
            ),
            WidgetOp::Tour => {
                self.minute = self.minute(tick);
                self.since = if self.touring() { None } else { Some(tick) };
            }
            _ => {}
        }
    }
    fn lane_action(&mut self, op: WidgetOp) {
        match op {
            WidgetOp::Verb => self.lanes = false,
            WidgetOp::View => self.lane_year = (self.lane_year + 1) % YEARS.len(),
            WidgetOp::Item(d) => self.lane_cell.jog(0, d),
            WidgetOp::Zoom(d) => self.lane_cell.jog(d, 0),
            WidgetOp::Tab(_) => {
                self.zone = if self.zone == 3 { 4 } else { 3 };
                self.lane_cell = archive_focus(self.zone);
            }
            _ => {}
        }
    }
    fn step(&mut self, d: i8, tick: u64, rows: &[&Vessel]) {
        if rows.is_empty() {
            return;
        }
        let index = self
            .focus(rows)
            .and_then(|v| rows.iter().position(|m| m.mmsi == v.mmsi))
            .unwrap_or(0);
        self.pick(
            Pick::Ship(
                rows[(index as isize + isize::from(d)).rem_euclid(rows.len() as isize) as usize]
                    .mmsi,
            ),
            tick,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finland_wraps_from_norway_without_changing_noaa_archive_indices() {
        let mut c = CargoCtrl::default();
        c.action(WidgetOp::Tab(-1), 0, &[]);
        assert!(c.baltic());
        assert!(!c.archive());
        assert_eq!(c.provider(), "baltic_ais");
        assert!(from_snapshot(None, false, c, 0).is_none());
        let demo = from_snapshot(None, true, c, 0).unwrap();
        assert!(demo.archive);
        assert!(visible(Some(demo), c, 0).len() >= 20);
        c.action(WidgetOp::Verb, 0, &[]);
        assert!(!c.lanes);
        c.action(WidgetOp::Tab(-1), 0, &[]);
        assert_eq!(c.zone, 4);
        assert!(c.archive());
        assert!(from_snapshot(None, false, c, 0).unwrap().archive);
    }

    #[test]
    fn lanes_keep_replay_at_the_same_minute_and_use_a_linked_cursor() {
        let mut c = CargoCtrl {
            zone: 3,
            minute: 3,
            ..CargoCtrl::default()
        };
        c.action(WidgetOp::Tour, 100, &[]);
        c.action(WidgetOp::Verb, 196, &[]);
        assert!(c.lanes);
        assert!(!c.touring());
        assert_eq!(c.minute(196), 5);
        c.pick(Pick::Lane(Cell(50, 30)), 200);
        c.action(WidgetOp::View, 200, &[]);
        assert_eq!(c.lane_year, 0);
        assert_eq!(c.lane_cell, Cell(50, 30));
        c.action(WidgetOp::Zoom(-1), 200, &[]);
        c.action(WidgetOp::Item(1), 200, &[]);
        assert_eq!(c.lane_cell, Cell(49, 31));
        c.action(WidgetOp::Tab(1), 200, &[]);
        assert_eq!(c.lane_cell, archive_focus(4));
        c.action(WidgetOp::Verb, 200, &[]);
        assert!(!c.lanes);
        assert_eq!(c.minute(200), 5);
    }
}
