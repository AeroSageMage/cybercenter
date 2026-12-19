use crate::{
    keymap::WidgetOp,
    polar_ice_data::{DATES, series},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pick {
    Day(usize),
    Cell(usize, usize, usize),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct IceCtrl {
    pub(crate) frame: usize,
    pub(crate) anomaly: bool,
    pub(crate) delta: bool,
    pub(crate) cell: Option<(usize, usize, usize)>,
    day: usize,
    start: Option<u64>,
}
impl Default for IceCtrl {
    fn default() -> Self {
        Self {
            frame: 0,
            anomaly: false,
            delta: false,
            cell: None,
            day: date_index(0),
            start: None,
        }
    }
}
fn date_index(frame: usize) -> usize {
    series()
        .iter()
        .position(|d| d.date == DATES[frame])
        .expect("pinned ice date")
}
impl IceCtrl {
    pub(crate) fn touring(self) -> bool {
        self.start.is_some()
    }
    pub(crate) fn year_range(self) -> (usize, usize) {
        if self.day < 366 { (0, 366) } else { (366, 365) }
    }
    pub(crate) fn day(self, tick: u64) -> usize {
        let (start, len) = self.year_range();
        start
            + (self.day - start
                + self
                    .start
                    .map_or(0, |s| ((tick.saturating_sub(s) / 10) % len as u64) as usize))
                % len
    }
    pub(crate) fn pick(&mut self, pick: Pick, tick: u64) {
        self.day = self.day(tick);
        self.start = None;
        match pick {
            Pick::Day(i) => self.day = i.min(series().len() - 1),
            Pick::Cell(p, x, y) => self.cell = Some((p, x, y)),
        }
    }
    pub(crate) fn action(&mut self, tick: u64, op: WidgetOp) {
        use WidgetOp::*;
        let day = self.day(tick);
        match op {
            Tab(d) => {
                self.frame = (self.frame as isize + isize::from(d)).rem_euclid(3) as usize;
                self.pick(Pick::Day(date_index(self.frame)), tick);
            }
            Item(d) => self.pick(Pick::Day(day.saturating_add_signed(isize::from(d))), tick),
            Zoom(d) => self.pick(
                Pick::Day(day.saturating_add_signed(14 * isize::from(d))),
                tick,
            ),
            Tour => {
                let running = self.touring();
                self.pick(Pick::Day(day), tick);
                self.start = (!running).then_some(tick);
            }
            View => self.anomaly = !self.anomaly,
            Verb => self.delta = !self.delta,
            _ => {}
        }
    }
}
