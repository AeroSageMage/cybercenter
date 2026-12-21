//! Upcoming-event alerts for the World Pulse log and top-bar ticker.
//!
//! Two inputs, both in `<config dir>/cybercenter/` and both re-read while the
//! app runs:
//!
//! * `schedule.toml`: recurring or one-off events (number stations, passes,
//!   meetings). Each one posts "in N min" alerts at its lead times and an
//!   "ON AIR" alert when it starts.
//! * `events.jsonl`: an inbox any script can append to, one JSON object per
//!   line. A line without `at` shows up at once; a line with `at` becomes a
//!   one-off scheduled event with the same alerts.
//!
//! All times are UTC, as in published shortwave schedules and the app clock.
use crate::{
    scenes::Kind,
    signals::{PulseEvent, PulseSource, Severity},
};
use serde::Deserialize;
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};

const DEFAULT_LEADS: [u32; 3] = [15, 5, 1];
const MAX_LEAD_MIN: u32 = 24 * 60;
const MAX_INBOX_BYTES: u64 = 256 * 1024;
const RELOAD_EVERY_SECS: u64 = 2;
const UPCOMING_HORIZON_SECS: u64 = 24 * 3600;

pub const DEFAULT_SCHEDULE_TOML: &str = r#"# CyberCenter event schedule: alerts in the World Pulse log and top-bar ticker.
# Edit freely: the app re-reads this file within a few seconds.
#
# All times are UTC (the clock in the top bar), as on priyom.org schedules.
#
# alert_min    = minutes before the start at which "in N min" alerts are posted
#                (default [15, 5, 1]); an "ON AIR" alert follows at the start.
#
# [[event]] fields:
#   name         = "E11 Oblique"           required
#   time         = "19:00"                 HH:MM UTC, or "*:10" for every hour at :10
#   days         = ["mon", "thu"]          optional, default every day
#   date         = "2026-12-24"            optional: only on this day (one-off)
#   khz          = 5820                    optional frequency, shown in the alert
#   mode         = "usb"                   optional, shown next to the frequency
#   duration_min = 10                      optional, how long it counts as on air
#   alert_min    = [10, 2]                 optional, overrides the global list
#   level        = "warn"                  optional: info | warn | crit for ON AIR
#   note         = "..."                   optional, shown in the alert
#
# Runtime events: append JSON lines to events.jsonl next to this file, e.g.
#   echo '{"text":"Backup finished","level":"info"}' >> ~/.config/cybercenter/events.jsonl
#   echo '{"text":"E07 English Man","at":"2026-12-21T20:00Z","khz":4560,"mode":"usb"}' \
#     >> ~/.config/cybercenter/events.jsonl

alert_min = [15, 5, 1]

# Examples (uncomment and adjust; check current schedules on priyom.org):
#
# [[event]]
# name = "E11 Oblique"
# time = "19:00"
# days = ["mon", "wed", "fri"]
# khz = 5820
# mode = "usb"
# duration_min = 10
#
# [[event]]
# name = "DCF77 minute mark"
# time = "*:00"
# khz = 77.5
# mode = "cw"
# alert_min = [1]
"#;

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawFile {
    alert_min: Option<Vec<u32>>,
    #[serde(default)]
    event: Vec<RawEvent>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEvent {
    name: String,
    time: String,
    days: Option<Days>,
    date: Option<String>,
    khz: Option<f64>,
    mode: Option<String>,
    duration_min: Option<u32>,
    alert_min: Option<Vec<u32>>,
    level: Option<String>,
    note: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Days {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
struct InboxLine {
    text: String,
    level: Option<String>,
    at: Option<At>,
    khz: Option<f64>,
    mode: Option<String>,
    duration_min: Option<u32>,
    alert_min: Option<Vec<u32>>,
    note: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum At {
    Unix(u64),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
enum When {
    /// Seconds after midnight UTC, on the allowed weekdays (bit 0 = Monday).
    Daily {
        secs: u32,
        weekdays: u8,
        date: Option<u64>,
    },
    /// Every hour at this many seconds past the hour.
    Hourly {
        secs: u32,
        weekdays: u8,
        date: Option<u64>,
    },
    /// One unix timestamp.
    Once(u64),
}

#[derive(Clone, Debug)]
pub struct Event {
    key: u64,
    pub name: String,
    when: When,
    pub khz: Option<f64>,
    pub mode: String,
    pub note: String,
    duration_secs: u64,
    /// Lead times in seconds, largest first.
    leads: Vec<u64>,
    level: Severity,
}

/// The next start of a scheduled event, for the Pulse view.
#[derive(Clone, Debug, PartialEq)]
pub struct Upcoming {
    pub start: u64,
    pub name: String,
    pub khz: Option<f64>,
    pub mode: String,
    pub on_air: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Scheduler {
    dir: Option<PathBuf>,
    events: Vec<Event>,
    inbox_events: Vec<Event>,
    pub error: Option<String>,
    sched_mtime: Option<SystemTime>,
    inbox_mtime: Option<SystemTime>,
    inbox_offset: Option<u64>,
    last_reload: u64,
    last_tick: u64,
    /// (event key, start) -> stage already posted (lead index + 1, or ON_AIR).
    posted: HashMap<(u64, u64), u8>,
    upcoming: Vec<Upcoming>,
    pending: Vec<PulseEvent>,
}

const ON_AIR: u8 = u8::MAX;

impl Scheduler {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir: Some(dir),
            ..Self::default()
        }
    }

    pub fn default_dir() -> PathBuf {
        crate::config::config_root().join("cybercenter")
    }

    pub fn is_configured(&self) -> bool {
        !self.events.is_empty() || !self.inbox_events.is_empty()
    }

    pub fn upcoming(&self) -> &[Upcoming] {
        &self.upcoming
    }

    /// Runs at most once per second of `clock` and returns the alerts that became due.
    pub fn tick(&mut self, clock: u64) -> Vec<PulseEvent> {
        if clock == self.last_tick {
            return Vec::new();
        }
        self.last_tick = clock;
        if clock.saturating_sub(self.last_reload) >= RELOAD_EVERY_SECS {
            self.last_reload = clock;
            self.reload(clock);
        }
        let mut out = std::mem::take(&mut self.pending);
        let mut upcoming = Vec::new();
        for ev in self.events.iter().chain(self.inbox_events.iter()) {
            let max_lead = ev.leads.first().copied().unwrap_or(0);
            let from = clock.saturating_sub(ev.duration_secs.max(60));
            let to = clock + max_lead + 1;
            for start in ev.when.starts_between(from, to) {
                let stage = stage_at(ev, start, clock);
                let Some(stage) = stage else { continue };
                let key = (ev.key, start);
                let prev = self.posted.get(&key).copied().unwrap_or(0);
                if stage > prev {
                    self.posted.insert(key, stage);
                    out.push(alert(ev, start, clock, stage));
                }
            }
            if let Some(start) = ev
                .when
                .starts_between(from, clock + UPCOMING_HORIZON_SECS)
                .into_iter()
                .find(|&s| s + ev.duration_secs.max(60) > clock)
            {
                upcoming.push(Upcoming {
                    start,
                    name: ev.name.clone(),
                    khz: ev.khz,
                    mode: ev.mode.clone(),
                    on_air: start <= clock,
                });
            }
        }
        upcoming.sort_by_key(|u| u.start);
        self.upcoming = upcoming;
        self.posted
            .retain(|&(_, start), _| start + 2 * 86_400 > clock);
        self.inbox_events.retain(
            |e| matches!(e.when, When::Once(t) if t + e.duration_secs.max(60) + 60 > clock),
        );
        out
    }

    fn reload(&mut self, clock: u64) {
        let Some(dir) = self.dir.clone() else { return };
        let sched = dir.join("schedule.toml");
        let mtime = mtime_of(&sched);
        if mtime != self.sched_mtime || (mtime.is_none() && self.sched_mtime.is_none()) {
            self.sched_mtime = mtime;
            match std::fs::read_to_string(&sched) {
                Ok(text) => match parse_schedule(&text) {
                    Ok(events) => {
                        self.events = events;
                        self.error = None;
                    }
                    Err(e) => self.report_error(e, clock),
                },
                // Only a missing file gets the template: never replace one that exists.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(&sched, DEFAULT_SCHEDULE_TOML);
                    self.sched_mtime = mtime_of(&sched);
                    self.events.clear();
                }
                Err(e) => self.report_error(format!("schedule.toml: {e}"), clock),
            }
        }
        let inbox = dir.join("events.jsonl");
        let mtime = mtime_of(&inbox);
        if mtime != self.inbox_mtime || self.inbox_offset.is_none() {
            self.inbox_mtime = mtime;
            self.read_inbox(&inbox, clock);
        }
    }

    /// Keeps the last good schedule and posts the problem once per change.
    fn report_error(&mut self, error: String, clock: u64) {
        if self.error.as_deref() != Some(error.as_str()) {
            let kept = if self.events.is_empty() {
                " (no events loaded)"
            } else {
                " (keeping last good schedule)"
            };
            self.pending.push(PulseEvent::new(
                clock,
                Severity::Warn,
                PulseSource::Schedule,
                None,
                &format!("{error}{kept}"),
            ));
        }
        self.error = Some(error);
    }

    fn read_inbox(&mut self, path: &Path, clock: u64) {
        let Ok(mut file) = std::fs::File::open(path) else {
            self.inbox_offset = Some(0);
            return;
        };
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let first = self.inbox_offset.is_none();
        let mut offset = self.inbox_offset.unwrap_or(0);
        if offset > len {
            offset = 0; // Truncated or replaced: start over.
        }
        // Lines before startup are history: only their future `at` events count.
        let start = if first {
            len.saturating_sub(MAX_INBOX_BYTES)
        } else {
            offset.max(len.saturating_sub(MAX_INBOX_BYTES))
        };
        let mut text = String::new();
        if file.seek(SeekFrom::Start(start)).is_err() || file.read_to_string(&mut text).is_err() {
            return;
        }
        // Leave a partly written last line for the next read.
        let complete = text.rfind('\n').map_or(0, |i| i + 1);
        let consumed = start + complete as u64;
        for line in text[..complete].lines() {
            let Some(item) = parse_inbox_line(line, clock) else {
                continue;
            };
            match item {
                InboxItem::Now(ev) if !first => self.pending.push(ev),
                InboxItem::Now(_) => {}
                InboxItem::Later(ev) => {
                    if !self.inbox_events.iter().any(|e| e.key == ev.key) {
                        self.inbox_events.push(ev);
                    }
                }
            }
        }
        self.inbox_offset = Some(consumed);
    }
}

fn mtime_of(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Which alert is due now: lead index + 1 (larger = closer), ON_AIR, or none.
fn stage_at(ev: &Event, start: u64, clock: u64) -> Option<u8> {
    if clock >= start {
        return (clock < start + ev.duration_secs.max(60)).then_some(ON_AIR);
    }
    let remaining = start - clock;
    ev.leads
        .iter()
        .rposition(|&lead| remaining <= lead)
        .map(|i| i as u8 + 1)
}

fn alert(ev: &Event, start: u64, clock: u64, stage: u8) -> PulseEvent {
    let mut freq = String::new();
    if let Some(khz) = ev.khz {
        freq = format!(" · {}", format_khz(khz));
        if !ev.mode.is_empty() {
            freq.push(' ');
            freq.push_str(&ev.mode.to_ascii_uppercase());
        }
    }
    let note = if ev.note.is_empty() {
        String::new()
    } else {
        format!(" · {}", ev.note)
    };
    let hint = ev.khz.map(|_| Kind::RfFoundry);
    if stage == ON_AIR {
        let dur = if ev.duration_secs > 0 {
            format!(" ({} min)", ev.duration_secs.div_ceil(60))
        } else {
            String::new()
        };
        return PulseEvent::new(
            clock,
            ev.level,
            PulseSource::Schedule,
            hint,
            &format!("ON AIR: {}{freq}{dur}{note}", ev.name),
        );
    }
    let mins = (start - clock).div_ceil(60);
    PulseEvent::new(
        clock,
        Severity::Info,
        PulseSource::Schedule,
        None,
        &format!("in {mins} min: {}{freq} · {}Z{note}", ev.name, hhmm(start)),
    )
}

pub fn format_khz(khz: f64) -> String {
    if khz.fract().abs() < 1e-9 {
        format!("{khz:.0} kHz")
    } else {
        let s = format!("{khz:.3}");
        format!("{} kHz", s.trim_end_matches('0'))
    }
}

pub fn hhmm(t: u64) -> String {
    format!("{:02}:{:02}", t / 3600 % 24, t / 60 % 60)
}

impl When {
    /// Every start in `[from, to)`, oldest first.
    fn starts_between(&self, from: u64, to: u64) -> Vec<u64> {
        let mut out = Vec::new();
        let day_ok = |t: u64, weekdays: u8, date: Option<u64>| {
            let day = t / 86_400;
            date.is_none_or(|d| d == day) && weekdays & (1 << weekday(day)) != 0
        };
        match *self {
            When::Once(t) => {
                if (from..to).contains(&t) {
                    out.push(t);
                }
            }
            When::Daily {
                secs,
                weekdays,
                date,
            } => {
                let mut day = from / 86_400;
                while day * 86_400 < to {
                    let t = day * 86_400 + u64::from(secs);
                    if (from..to).contains(&t) && day_ok(t, weekdays, date) {
                        out.push(t);
                    }
                    day += 1;
                }
            }
            When::Hourly {
                secs,
                weekdays,
                date,
            } => {
                let mut hour = from / 3600;
                while hour * 3600 < to {
                    let t = hour * 3600 + u64::from(secs);
                    if (from..to).contains(&t) && day_ok(t, weekdays, date) {
                        out.push(t);
                    }
                    hour += 1;
                }
            }
        }
        out
    }
}

/// Monday = 0. 1970-01-01 was a Thursday.
fn weekday(day: u64) -> u32 {
    ((day + 3) % 7) as u32
}

fn parse_weekdays(days: Option<Days>) -> Result<u8, String> {
    let list = match days {
        None => return Ok(0x7f),
        Some(Days::One(s)) => s
            .split([',', ' '])
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        Some(Days::Many(v)) => v,
    };
    let mut mask = 0u8;
    for d in list {
        let d = d.trim().to_ascii_lowercase();
        let bit = match d.get(..3).unwrap_or(&d) {
            "dai" | "all" | "eve" => 0x7f,
            "mon" => 1,
            "tue" => 2,
            "wed" => 4,
            "thu" => 8,
            "fri" => 16,
            "sat" => 32,
            "sun" => 64,
            _ => return Err(format!("unknown day \"{d}\"")),
        };
        mask |= bit;
    }
    Ok(if mask == 0 { 0x7f } else { mask })
}

fn parse_hm(s: &str) -> Option<(Option<u32>, u32)> {
    let (h, m) = s.trim().trim_end_matches(['Z', 'z']).split_once(':')?;
    let m: u32 = m.parse().ok().filter(|m| *m < 60)?;
    if h == "*" {
        return Some((None, m));
    }
    let h: u32 = h.parse().ok().filter(|h| *h < 24)?;
    Some((Some(h), m))
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
fn days_from_civil(y: i64, m: u32, d: u32) -> Option<u64> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || y < 1970 {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    u64::try_from(era * 146_097 + doe - 719_468).ok()
}

fn parse_date(s: &str) -> Option<u64> {
    let mut it = s.trim().splitn(3, '-');
    let y = it.next()?.parse().ok()?;
    let m = it.next()?.parse().ok()?;
    let d = it.next()?.parse().ok()?;
    days_from_civil(y, m, d)
}

/// "2026-12-21T19:00Z", "2026-12-21 19:00:30" (UTC) or unix seconds.
fn parse_at(at: &At) -> Option<u64> {
    match at {
        At::Unix(t) => Some(*t),
        At::Text(s) => {
            let s = s.trim().trim_end_matches(['Z', 'z']);
            let s = s.strip_suffix("+00:00").unwrap_or(s);
            if let Ok(t) = s.parse::<u64>() {
                return Some(t);
            }
            let (date, time) = s.split_once(['T', 't', ' '])?;
            let day = parse_date(date)?;
            let mut parts = time.split(':');
            let h: u64 = parts.next()?.parse().ok().filter(|h| *h < 24)?;
            let m: u64 = parts.next()?.parse().ok().filter(|m| *m < 60)?;
            let sec: u64 = match parts.next() {
                Some(x) => x.split('.').next()?.parse().ok().filter(|s| *s < 61)?,
                None => 0,
            };
            Some(day * 86_400 + h * 3600 + m * 60 + sec)
        }
    }
}

fn leads_of(list: Option<&[u32]>, fallback: &[u32]) -> Vec<u64> {
    let mut v: Vec<u64> = list
        .unwrap_or(fallback)
        .iter()
        .filter(|&&m| m > 0)
        .map(|&m| u64::from(m.min(MAX_LEAD_MIN)) * 60)
        .collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v.dedup();
    v
}

fn level_of(s: Option<&str>, fallback: Severity) -> Severity {
    match s.map(str::to_ascii_lowercase).as_deref() {
        Some("info") => Severity::Info,
        Some("warn" | "warning") => Severity::Warn,
        Some("crit" | "critical") => Severity::Crit,
        _ => fallback,
    }
}

fn key_of(parts: &[&str]) -> u64 {
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

fn parse_schedule(text: &str) -> Result<Vec<Event>, String> {
    let raw: RawFile =
        toml::from_str(text).map_err(|e| format!("schedule.toml: {}", e.message()))?;
    let global = raw.alert_min.unwrap_or_else(|| DEFAULT_LEADS.to_vec());
    let mut out = Vec::with_capacity(raw.event.len());
    for e in raw.event {
        let (hour, minute) = parse_hm(&e.time).ok_or_else(|| {
            format!(
                "schedule.toml: {}: time \"{}\" is not HH:MM",
                e.name, e.time
            )
        })?;
        let weekdays =
            parse_weekdays(e.days).map_err(|m| format!("schedule.toml: {}: {m}", e.name))?;
        let date = match e.date.as_deref() {
            Some(d) => Some(parse_date(d).ok_or_else(|| {
                format!("schedule.toml: {}: date \"{d}\" is not YYYY-MM-DD", e.name)
            })?),
            None => None,
        };
        let when = match hour {
            Some(h) => When::Daily {
                secs: h * 3600 + minute * 60,
                weekdays,
                date,
            },
            None => When::Hourly {
                secs: minute * 60,
                weekdays,
                date,
            },
        };
        let khz_s = e.khz.map(|k| k.to_string()).unwrap_or_default();
        out.push(Event {
            key: key_of(&[&e.name, &e.time, &khz_s]),
            leads: leads_of(e.alert_min.as_deref(), &global),
            level: level_of(e.level.as_deref(), Severity::Warn),
            name: e.name,
            when,
            khz: e.khz.filter(|k| k.is_finite() && *k > 0.0),
            mode: e.mode.unwrap_or_default(),
            note: e.note.unwrap_or_default(),
            duration_secs: u64::from(e.duration_min.unwrap_or(0)) * 60,
        });
    }
    Ok(out)
}

enum InboxItem {
    Now(PulseEvent),
    Later(Event),
}

fn parse_inbox_line(line: &str, clock: u64) -> Option<InboxItem> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let item: InboxLine = serde_json::from_str(line).ok()?;
    let text = item.text.trim();
    if text.is_empty() {
        return None;
    }
    let Some(at) = item.at.as_ref() else {
        let sev = level_of(item.level.as_deref(), Severity::Info);
        let hint = item.khz.map(|_| Kind::RfFoundry);
        let mut msg = text.to_owned();
        if let Some(khz) = item.khz {
            msg.push_str(&format!(" · {}", format_khz(khz)));
        }
        return Some(InboxItem::Now(PulseEvent::new(
            clock,
            sev,
            PulseSource::Feed,
            hint,
            &msg,
        )));
    };
    let start = parse_at(at)?;
    let duration_secs = u64::from(item.duration_min.unwrap_or(0)) * 60;
    if start + duration_secs.max(60) <= clock {
        return None;
    }
    Some(InboxItem::Later(Event {
        key: key_of(&[text, &start.to_string()]),
        name: text.to_owned(),
        when: When::Once(start),
        khz: item.khz.filter(|k| k.is_finite() && *k > 0.0),
        mode: item.mode.unwrap_or_default(),
        note: item.note.unwrap_or_default(),
        duration_secs,
        leads: leads_of(item.alert_min.as_deref(), &DEFAULT_LEADS),
        level: level_of(item.level.as_deref(), Severity::Warn),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-21 (a Monday) 00:00 UTC.
    const MON: u64 = 1_797_811_200;

    fn sched(text: &str) -> Scheduler {
        Scheduler {
            events: parse_schedule(text).unwrap(),
            ..Scheduler::default()
        }
    }

    fn texts(v: &[PulseEvent]) -> Vec<String> {
        v.iter().map(|e| e.summary().to_owned()).collect()
    }

    #[test]
    fn civil_dates_and_weekdays() {
        assert_eq!(days_from_civil(1970, 1, 1), Some(0));
        assert_eq!(parse_date("2026-12-21").map(|d| d * 86_400), Some(MON));
        assert_eq!(weekday(MON / 86_400), 0);
        assert_eq!(
            parse_at(&At::Text("2026-12-21T19:05Z".into())),
            Some(MON + 19 * 3600 + 300)
        );
    }

    #[test]
    fn default_template_parses_with_no_events() {
        assert!(parse_schedule(DEFAULT_SCHEDULE_TOML).unwrap().is_empty());
    }

    #[test]
    fn lead_alerts_then_on_air_once_each() {
        let mut s = sched(
            "alert_min = [15, 5, 1]\n[[event]]\nname = \"E11 Oblique\"\ntime = \"19:00\"\nkhz = 5820\nmode = \"usb\"\nduration_min = 10\n",
        );
        let start = MON + 19 * 3600;
        assert!(s.tick(start - 20 * 60).is_empty());
        assert_eq!(
            texts(&s.tick(start - 15 * 60)),
            ["in 15 min: E11 Oblique · 5820 kHz USB · 19:00Z"]
        );
        assert!(s.tick(start - 14 * 60).is_empty());
        assert_eq!(
            texts(&s.tick(start - 299)),
            ["in 5 min: E11 Oblique · 5820 kHz USB · 19:00Z"]
        );
        assert_eq!(
            texts(&s.tick(start - 30)),
            ["in 1 min: E11 Oblique · 5820 kHz USB · 19:00Z"]
        );
        let on = s.tick(start + 2);
        assert_eq!(texts(&on), ["ON AIR: E11 Oblique · 5820 kHz USB (10 min)"]);
        assert_eq!(on[0].severity, Severity::Warn);
        assert_eq!(on[0].channel_hint, Some(Kind::RfFoundry));
        assert!(s.tick(start + 60).is_empty());
        assert_eq!(s.upcoming()[0].start, start);
        assert!(s.upcoming()[0].on_air);
        s.tick(start + 11 * 60);
        assert_eq!(s.upcoming()[0].start, start + 86_400);
    }

    #[test]
    fn starting_late_posts_only_the_current_stage() {
        let mut s = sched("[[event]]\nname = \"X\"\ntime = \"19:00\"\n");
        let start = MON + 19 * 3600;
        assert_eq!(texts(&s.tick(start - 200)), ["in 4 min: X · 19:00Z"]);
    }

    #[test]
    fn weekdays_and_hourly() {
        let mut s = sched("[[event]]\nname = \"T\"\ntime = \"19:00\"\ndays = \"tue\"\n");
        assert!(s.tick(MON + 20 * 3600).is_empty());
        assert_eq!(s.upcoming().len(), 1);
        assert_eq!(s.upcoming()[0].start, MON + 86_400 + 19 * 3600);
        let mut h = sched("[[event]]\nname = \"H\"\ntime = \"*:10\"\nalert_min = [2]\n");
        assert_eq!(
            texts(&h.tick(MON + 5 * 3600 + 8 * 60)),
            ["in 2 min: H · 05:10Z"]
        );
        assert_eq!(h.upcoming()[0].start, MON + 5 * 3600 + 600);
    }

    #[test]
    fn bad_time_is_reported() {
        assert!(parse_schedule("[[event]]\nname = \"x\"\ntime = \"25:00\"\n").is_err());
        assert!(
            parse_schedule("[[event]]\nname = \"x\"\ntime = \"1:00\"\ndays = \"funday\"\n")
                .is_err()
        );
    }

    #[test]
    fn schedule_errors_are_posted_and_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("cc-sched-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("schedule.toml");
        std::fs::write(&path, b"[[event]]\nname = \"x\"\ntime = \"25:00\"\n").unwrap();
        let mut s = Scheduler::new(dir.clone());
        let got = s.tick(MON + 10);
        assert_eq!(got.len(), 1);
        assert!(got[0].summary().contains("25:00"), "{}", got[0].summary());
        assert_eq!(got[0].severity, Severity::Warn);
        s.sched_mtime = None;
        assert!(s.tick(MON + 20).is_empty(), "same error posted once");
        std::fs::write(&path, b"name = \"\xff\xfe\"\n").unwrap();
        s.sched_mtime = None;
        assert_eq!(s.tick(MON + 30).len(), 1);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"name = \"\xff\xfe\"\n",
            "not overwritten"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inbox_lines_post_now_or_schedule() {
        let now = MON + 3600;
        let Some(InboxItem::Now(ev)) =
            parse_inbox_line(r#"{"text":"Backup done","level":"warn"}"#, now)
        else {
            panic!("expected immediate event");
        };
        assert_eq!(ev.summary(), "Backup done");
        assert_eq!(ev.severity, Severity::Warn);
        let Some(InboxItem::Later(ev)) = parse_inbox_line(
            r#"{"text":"E07","at":"2026-12-21T01:10Z","khz":4560,"mode":"usb"}"#,
            now,
        ) else {
            panic!("expected scheduled event");
        };
        assert_eq!(ev.when, When::Once(MON + 3600 + 600));
        assert!(parse_inbox_line(r#"{"text":"old","at":"2026-12-20T01:10Z"}"#, now).is_none());
        assert!(parse_inbox_line("not json", now).is_none());
    }

    #[test]
    fn inbox_file_is_tailed() {
        let dir = std::env::temp_dir().join(format!("cc-sched-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let inbox = dir.join("events.jsonl");
        std::fs::write(&inbox, "{\"text\":\"history\"}\n").unwrap();
        let mut s = Scheduler::new(dir.clone());
        let t = MON + 100;
        assert!(
            s.tick(t).is_empty(),
            "lines from before startup are skipped"
        );
        assert!(dir.join("schedule.toml").exists(), "template written");
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&inbox)
            .unwrap();
        std::io::Write::write_all(
            &mut f,
            b"{\"text\":\"fresh\"}\n{\"text\":\"soon\",\"at\":1797811500,\"alert_min\":[5]}\n",
        )
        .unwrap();
        drop(f);
        s.inbox_mtime = None; // mtime granularity can hide a fast append
        let got = texts(&s.tick(t + RELOAD_EVERY_SECS));
        assert_eq!(got, ["fresh", "in 4 min: soon · 00:05Z"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
