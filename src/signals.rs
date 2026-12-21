//! Fixed-memory SignalBus blackboard combining audio DSP, host vitality,
//! space weather, and hysteresis cross-feed anomaly rules into a PulseRing.
use crate::{
    audio::N,
    dsp::{AudioSignals, DspScratch, analyze},
    model::{DeclaredStatus, ServiceId, ServiceReading, Snapshot},
    scenes::Kind,
};
use std::collections::BTreeMap;

const RING_CAP: usize = 64;
const TEXT_CAP: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warn,
    Crit,
}

impl Severity {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Crit => "CRIT",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PulseSource {
    Host,
    Solar,
    Threats,
    Markets,
    Orbit,
    Probe,
    Audio,
    Status,
    Schedule,
    Feed,
}

impl PulseSource {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Host => "HOST",
            Self::Solar => "SOLAR",
            Self::Threats => "THREAT",
            Self::Markets => "MKT",
            Self::Orbit => "ORBIT",
            Self::Probe => "PROBE",
            Self::Audio => "AUDIO",
            Self::Status => "STATUS",
            Self::Schedule => "SCHED",
            Self::Feed => "FEED",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PulseEvent {
    pub clock: u64,
    pub severity: Severity,
    pub source: PulseSource,
    pub channel_hint: Option<Kind>,
    text: [u8; TEXT_CAP],
    len: u8,
}

impl PulseEvent {
    pub fn new(
        clock: u64,
        severity: Severity,
        source: PulseSource,
        channel_hint: Option<Kind>,
        message: &str,
    ) -> Self {
        let mut text = [0u8; TEXT_CAP];
        let mut len = 0usize;
        for ch in message.chars() {
            let need = ch.len_utf8();
            if len + need > TEXT_CAP {
                break;
            }
            ch.encode_utf8(&mut text[len..len + need]);
            len += need;
        }
        Self {
            clock,
            severity,
            source,
            channel_hint,
            text,
            len: len as u8,
        }
    }

    pub fn summary(&self) -> &str {
        std::str::from_utf8(&self.text[..usize::from(self.len)]).unwrap_or("")
    }
}

#[derive(Clone, Debug)]
pub struct PulseRing {
    items: [Option<PulseEvent>; RING_CAP],
    head: usize,
    len: usize,
    generation: u64,
}

impl Default for PulseRing {
    fn default() -> Self {
        Self {
            items: [None; RING_CAP],
            head: 0,
            len: 0,
            generation: 0,
        }
    }
}

impl PulseRing {
    pub fn push(&mut self, event: PulseEvent) {
        self.items[self.head] = Some(event);
        self.head = (self.head + 1) % RING_CAP;
        self.len = (self.len + 1).min(RING_CAP);
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn latest(&self) -> Option<&PulseEvent> {
        if self.len == 0 {
            return None;
        }
        let idx = (self.head + RING_CAP - 1) % RING_CAP;
        self.items[idx].as_ref()
    }

    /// Newest first, without copying the fixed ring's event records.
    pub fn iter_recent(&self, limit: usize) -> impl Iterator<Item = &PulseEvent> {
        (0..self.len.min(limit)).filter_map(|step| {
            let idx = (self.head + RING_CAP - 1 - step) % RING_CAP;
            self.items[idx].as_ref()
        })
    }

    pub fn recent(&self, limit: usize) -> Vec<PulseEvent> {
        let mut events = Vec::with_capacity(limit.min(self.len()));
        events.extend(self.iter_recent(limit).copied());
        events
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HostVitality {
    pub cpu: f32,
    pub mem: f32,
    pub psi: f32,
    pub io: f32,
    pub vitality: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SpaceSignals {
    pub kp: f32,
    pub xray_log: f32,
    pub flare_level: u8,
}

#[derive(Clone, Copy, Debug, Default)]
struct Latch {
    active: bool,
    last_emit: u64,
}

impl Latch {
    fn check(&mut self, clock: u64, trigger: bool, clear: bool, cooldown: u64) -> bool {
        if self.active {
            if clear {
                self.active = false;
            }
            return false;
        }
        if trigger && clock.saturating_sub(self.last_emit) >= cooldown {
            self.active = true;
            self.last_emit = clock;
            return true;
        }
        false
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Latches {
    cpu: Latch,
    mem: Latch,
    kp: Latch,
    flare: Latch,
    threat: Latch,
    market: Latch,
    probe: Latch,
    audio: Latch,
}

#[derive(Clone, Debug, Default)]
pub struct SignalBus {
    pub audio: AudioSignals,
    pub host: HostVitality,
    pub space: SpaceSignals,
    pub pulses: PulseRing,
    pub ticker_line: String,
    pub drive: f32,
    pub last_alert_kind: Option<(Kind, bool)>,
    ticker_gen: u64,
    latches: Latches,
    provider_state: [Option<(u64, DeclaredStatus)>; ServiceId::ALL.len()],
    /// Upcoming-event alerts from schedule.toml and the events.jsonl inbox.
    pub schedule: crate::schedule::Scheduler,
}

impl SignalBus {
    pub fn seed_demo_pulses(&mut self, clock: u64) {
        if !self.pulses.is_empty() {
            return;
        }
        self.pulses.push(PulseEvent::new(
            clock.saturating_sub(42),
            Severity::Info,
            PulseSource::Orbit,
            Some(Kind::Satellites),
            "KESTREL-01 ascending pass visible over horizon",
        ));
        self.pulses.push(PulseEvent::new(
            clock.saturating_sub(19),
            Severity::Warn,
            PulseSource::Solar,
            Some(Kind::Solar),
            "GOES X-ray flare C1.3 · solar wind 428 km/s",
        ));
        self.pulses.push(PulseEvent::new(
            clock.saturating_sub(6),
            Severity::Info,
            PulseSource::Threats,
            Some(Kind::Threats),
            "NetAPI feed: 33,849 compromised IPs across 14 regions",
        ));
        self.rebuild_ticker();
    }

    pub fn step(
        &mut self,
        scratch: &mut DspScratch,
        dt_ms: u32,
        clock: u64,
        audio_samples: &[f32; N],
        audio_active: bool,
        snapshots: &BTreeMap<String, Snapshot>,
    ) {
        self.last_alert_kind = None;
        self.audio = analyze(scratch, audio_samples, audio_active, dt_ms);
        self.update_host(snapshots, clock, dt_ms);
        self.update_space(snapshots, clock);
        self.check_threats(snapshots, clock);
        self.check_markets(snapshots, clock);
        self.check_probes(snapshots, clock);
        self.check_audio(clock);
        let audio_energy = (0.55 * self.audio.bass
            + 0.30 * self.audio.mid
            + 0.15 * self.audio.treble
            + 0.35 * self.audio.beat_env)
            .clamp(0.0, 1.0);
        self.drive = if self.audio.active && audio_energy > 0.02 {
            audio_energy
        } else {
            self.host.vitality
        };
        if self.ticker_gen != self.pulses.generation() {
            self.rebuild_ticker();
        }
    }

    /// Live mode only: posts due "in N min" / "ON AIR" alerts and inbox events.
    pub fn step_schedule(&mut self, clock: u64) {
        for event in self.schedule.tick(clock) {
            self.emit(event);
        }
        if self.ticker_gen != self.pulses.generation() {
            self.rebuild_ticker();
        }
    }

    /// Runs only on a newly delivered provider snapshot, not on each render.
    pub(crate) fn observe_provider_status(&mut self, clock: u64, readings: &[ServiceReading]) {
        for reading in readings {
            if reading.cached
                || reading.state == DeclaredStatus::Unknown
                || reading.checked == 0
                || reading.checked > clock
                || clock - reading.checked > 15 * 60
            {
                continue;
            }
            let Some(index) = ServiceId::ALL.iter().position(|&id| id == reading.id) else {
                continue;
            };
            let previous = self.provider_state[index];
            if previous.is_some_and(|(checked, _)| checked >= reading.checked) {
                continue;
            }
            self.provider_state[index] = Some((reading.checked, reading.state));
            let Some((_, was)) = previous.filter(|(_, state)| *state != reading.state) else {
                continue; // Initial state is a baseline, not a new incident.
            };
            let label = |state| match state {
                DeclaredStatus::Operational => "operational",
                DeclaredStatus::Degraded => "degraded",
                DeclaredStatus::MajorImpact => "major impact",
                DeclaredStatus::Maintenance => "maintenance",
                DeclaredStatus::Unknown => "unknown",
            };
            let severity = match reading.state {
                DeclaredStatus::Degraded | DeclaredStatus::MajorImpact => Severity::Warn,
                _ => Severity::Info,
            };
            // Do not trigger the host alarm animation for a remote provider's declaration.
            self.pulses.push(PulseEvent::new(
                reading.checked,
                severity,
                PulseSource::Status,
                Some(Kind::StatusDeck),
                &format!(
                    "{} reports {} (was {})",
                    reading.id.name(),
                    label(reading.state),
                    label(was)
                ),
            ));
        }
    }

    fn emit(&mut self, event: PulseEvent) {
        if let Some(kind) = event.channel_hint
            && event.severity >= Severity::Warn
        {
            self.last_alert_kind = Some((kind, event.severity == Severity::Crit));
        }
        self.pulses.push(event);
    }

    fn update_host(&mut self, snapshots: &BTreeMap<String, Snapshot>, clock: u64, dt_ms: u32) {
        let Some(snap) = snapshots.get("system") else {
            return;
        };
        let (cpu_pct, mem_pct, psi_pct, io_norm) = extract_host(snap);
        let alpha = smooth_alpha(dt_ms);
        self.host.cpu = smooth(self.host.cpu, cpu_pct / 100.0, alpha);
        self.host.mem = smooth(self.host.mem, mem_pct / 100.0, alpha);
        self.host.psi = smooth(self.host.psi, psi_pct / 100.0, alpha);
        self.host.io = smooth(self.host.io, io_norm, alpha);
        self.host.vitality = (0.45 * self.host.cpu
            + 0.25 * self.host.mem
            + 0.20 * self.host.psi
            + 0.10 * self.host.io)
            .clamp(0.0, 1.0);
        if self
            .latches
            .cpu
            .check(clock, cpu_pct >= 88.0, cpu_pct < 75.0, 60)
        {
            self.emit(PulseEvent::new(
                clock,
                Severity::Crit,
                PulseSource::Host,
                Some(Kind::System),
                &format!("Host CPU load elevated at {cpu_pct:.0}%"),
            ));
        }
        if self
            .latches
            .mem
            .check(clock, mem_pct >= 90.0, mem_pct < 80.0, 60)
        {
            self.emit(PulseEvent::new(
                clock,
                Severity::Warn,
                PulseSource::Host,
                Some(Kind::System),
                &format!("Memory utilization high at {mem_pct:.0}%"),
            ));
        }
    }

    fn update_space(&mut self, snapshots: &BTreeMap<String, Snapshot>, clock: u64) {
        let mut kp = None::<f32>;
        let mut xray = None::<f64>;
        for snap in fresh_providers(snapshots, "solar", clock) {
            if let Some(&v) = snap.histories.get("kp").and_then(|v| v.last()) {
                kp = Some(kp.map_or(v as f32, |cur| cur.max(v as f32)));
            }
            if let Some(&v) = snap.histories.get("xray").and_then(|v| v.last()) {
                xray = Some(xray.map_or(v, |cur| cur.max(v)));
            }
        }
        let (Some(kp), Some(xray)) = (
            kp.or(Some(0.0)).filter(|_| xray.is_some() || kp.is_some()),
            xray.or(Some(1e-8)),
        ) else {
            return;
        };
        self.space.kp = kp.clamp(0.0, 9.0);
        self.space.xray_log = (xray.max(1e-8).log10() as f32 + 8.0).clamp(0.0, 4.0);
        self.space.flare_level = flare_rank(xray);
        if self.latches.kp.check(clock, kp >= 5.0, kp < 4.0, 300) {
            self.emit(PulseEvent::new(
                clock,
                Severity::Warn,
                PulseSource::Solar,
                Some(Kind::Solar),
                &format!("Geomagnetic storm watch: Kp {kp:.1}"),
            ));
        }
        if self
            .latches
            .flare
            .check(clock, xray >= 1e-5, xray < 5e-6, 300)
        {
            let sev = if xray >= 1e-4 {
                Severity::Crit
            } else {
                Severity::Warn
            };
            self.emit(PulseEvent::new(
                clock,
                sev,
                PulseSource::Solar,
                Some(Kind::Solar),
                &format!("Solar X-ray flux surge: {xray:.1e} W/m2"),
            ));
        }
    }

    fn check_threats(&mut self, snapshots: &BTreeMap<String, Snapshot>, clock: u64) {
        let online = fresh_providers(snapshots, "threats", clock)
            .filter_map(|s| s.threats.as_deref()?.indicators.as_ref().map(|i| i.online))
            .max();
        let Some(online) = online else {
            return;
        };
        if self
            .latches
            .threat
            .check(clock, online >= 15, online < 10, 300)
        {
            self.emit(PulseEvent::new(
                clock,
                Severity::Warn,
                PulseSource::Threats,
                Some(Kind::Threats),
                &format!("Threat tracker surge: {online} active C2 endpoints"),
            ));
        }
    }

    fn check_markets(&mut self, snapshots: &BTreeMap<String, Snapshot>, clock: u64) {
        let mut best: Option<(&str, f64)> = None;
        for snap in fresh_providers(snapshots, "stocks", clock) {
            if let Some((sym, pct)) = biggest_move(snap)
                && best.as_ref().is_none_or(|(_, cur)| pct.abs() > cur.abs())
            {
                best = Some((sym, pct));
            }
        }
        let triggered = best.as_ref().is_some_and(|(_, pct)| pct.abs() >= 3.0);
        let cleared = best.as_ref().is_none_or(|(_, pct)| pct.abs() < 2.0);
        if self.latches.market.check(clock, triggered, cleared, 180)
            && let Some((sym, pct)) = best
        {
            self.emit(PulseEvent::new(
                clock,
                Severity::Info,
                PulseSource::Markets,
                Some(Kind::Stocks),
                &format!("Market mover: {sym} {pct:+.1}%"),
            ));
        }
    }

    fn check_probes(&mut self, snapshots: &BTreeMap<String, Snapshot>, clock: u64) {
        let mut worst: Option<(&str, f64, f64)> = None;
        for snap in fresh_providers(snapshots, "probe", clock) {
            let code = snap.values.get(1).copied().unwrap_or(0.0);
            let val = snap.values.first().copied().unwrap_or(0.0);
            if worst.as_ref().is_none_or(|(_, c, _)| code > *c) {
                worst = Some((snap.source.as_str(), code, val));
            }
        }
        let Some((source, code, val)) = worst else {
            return;
        };
        if self.latches.probe.check(clock, code >= 1.0, code < 0.5, 60) {
            let sev = if code >= 2.0 {
                Severity::Crit
            } else {
                Severity::Warn
            };
            self.emit(PulseEvent::new(
                clock,
                sev,
                PulseSource::Probe,
                Some(Kind::Probe),
                &format!("Probe threshold alert: {source} ({val:.2})"),
            ));
        }
    }

    fn check_audio(&mut self, clock: u64) {
        let peak = self.audio.peak;
        let trig = self.audio.active && peak >= 0.96;
        let clear = !self.audio.active || peak < 0.70;
        if self.latches.audio.check(clock, trig, clear, 30) {
            self.emit(PulseEvent::new(
                clock,
                Severity::Warn,
                PulseSource::Audio,
                Some(Kind::Scope),
                &format!("Live audio peak clipping at {:.0}% FS", peak * 100.0),
            ));
        }
    }

    fn rebuild_ticker(&mut self) {
        self.ticker_gen = self.pulses.generation();
        let Some(ev) = self.pulses.latest() else {
            self.ticker_line.clear();
            return;
        };
        self.ticker_line = format!(
            "[{} · {}] {}",
            ev.severity.tag(),
            ev.source.tag(),
            ev.summary()
        );
    }
}

fn smooth_alpha(dt_ms: u32) -> f32 {
    (1.0 - (-(dt_ms.max(1) as f32) / 180.0).exp()).clamp(0.02, 1.0)
}

fn smooth(prev: f32, target: f32, alpha: f32) -> f32 {
    (prev * (1.0 - alpha) + target.clamp(0.0, 1.0) * alpha).clamp(0.0, 1.0)
}

const MAX_SIGNAL_AGE_SECS: u64 = 1800;

fn is_fresh_snapshot(snap: &Snapshot, clock: u64) -> bool {
    snap.error.is_none()
        && (snap.fetched == 0 || clock.saturating_sub(snap.fetched) <= MAX_SIGNAL_AGE_SECS)
}

fn matches_provider(key: &str, provider: &str) -> bool {
    key == provider || key.strip_suffix(provider).is_some_and(|p| p.ends_with(':'))
}

fn fresh_providers<'a>(
    snapshots: &'a BTreeMap<String, Snapshot>,
    provider: &'a str,
    clock: u64,
) -> impl Iterator<Item = &'a Snapshot> {
    snapshots
        .iter()
        .filter(move |(k, snap)| matches_provider(k, provider) && is_fresh_snapshot(snap, clock))
        .map(|(_, v)| v)
}

fn extract_host(snap: &Snapshot) -> (f32, f32, f32, f32) {
    if let Some(host) = snap.host.as_deref()
        && let Some(sample) = host.latest()
    {
        let cpu = sample.cpu.map_or(0.0, |c| c.busy as f32);
        let mem = sample.ram.or_else(|| host.memory.percent()).unwrap_or(0.0) as f32;
        let psi = host.pressure.into_iter().flatten().fold(0.0_f64, f64::max) as f32;
        let io_bytes = traffic_sum(sample.network) + traffic_sum(sample.disk);
        let io = ((io_bytes.max(1.0).log10() - 4.0) / 5.0).clamp(0.0, 1.0) as f32;
        return (cpu, mem, psi, io);
    }
    let cpu = snap.values.first().copied().unwrap_or(0.0) as f32;
    let mem = snap.values.get(1).copied().unwrap_or(0.0) as f32;
    (cpu, mem, 0.0, 0.0)
}

fn traffic_sum(t: crate::metrics::Traffic) -> f64 {
    t.incoming.unwrap_or(0.0) + t.outgoing.unwrap_or(0.0)
}

fn flare_rank(xray: f64) -> u8 {
    if xray >= 1e-4 {
        4
    } else if xray >= 1e-5 {
        3
    } else if xray >= 1e-6 {
        2
    } else if xray >= 1e-7 {
        1
    } else {
        0
    }
}

fn biggest_move(snap: &Snapshot) -> Option<(&str, f64)> {
    let mut best: Option<(&str, f64)> = None;
    for line in &snap.lines {
        let mut parts = line.split_whitespace();
        let (Some(sym), Some(_price), Some(raw_pct)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Ok(pct) = raw_pct.trim_end_matches('%').parse::<f64>() else {
            continue;
        };
        if best.as_ref().is_none_or(|(_, b)| pct.abs() > b.abs()) {
            best = Some((sym, pct));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulse_ring_wraps_at_capacity_and_tracks_latest() {
        let mut ring = PulseRing::default();
        for i in 0..80_u64 {
            ring.push(PulseEvent::new(
                i,
                Severity::Info,
                PulseSource::Host,
                None,
                &format!("ev-{i}"),
            ));
        }
        assert_eq!(ring.len(), RING_CAP);
        assert_eq!(ring.latest().unwrap().summary(), "ev-79");
        assert_eq!(ring.recent(3)[2].summary(), "ev-77");
    }

    #[test]
    fn hysteresis_blocks_jitter_spam_until_clear() {
        let mut bus = SignalBus::default();
        let mut scratch = DspScratch::default();
        let mut snaps = BTreeMap::new();
        snaps.insert(
            "system".into(),
            Snapshot {
                id: "system".into(),
                values: vec![92.0, 40.0],
                ..Snapshot::default()
            },
        );
        bus.step(&mut scratch, 33, 100, &[0.0; N], false, &snaps);
        assert_eq!(bus.pulses.len(), 1);
        bus.step(&mut scratch, 33, 200, &[0.0; N], false, &snaps);
        assert_eq!(bus.pulses.len(), 1);
        snaps.get_mut("system").unwrap().values[0] = 60.0;
        bus.step(&mut scratch, 33, 210, &[0.0; N], false, &snaps);
        snaps.get_mut("system").unwrap().values[0] = 95.0;
        bus.step(&mut scratch, 33, 280, &[0.0; N], false, &snaps);
        assert_eq!(bus.pulses.len(), 2);
    }

    #[test]
    fn demo_pulses_seed_once_and_populate_ticker() {
        let mut bus = SignalBus::default();
        bus.seed_demo_pulses(1000);
        let first_len = bus.pulses.len();
        assert!(first_len >= 3);
        assert!(!bus.ticker_line.is_empty());
        bus.seed_demo_pulses(1010);
        assert_eq!(bus.pulses.len(), first_len);
    }

    #[test]
    fn skips_stale_and_errored_snapshots_and_aggregates_duplicates() {
        let mut bus = SignalBus::default();
        let mut scratch = DspScratch::default();
        let mut snaps = BTreeMap::new();
        snaps.insert(
            "w1:probe".into(),
            Snapshot {
                id: "w1:probe".into(),
                source: "STALE".into(),
                fetched: 100,
                values: vec![99.0, 2.0],
                ..Snapshot::default()
            },
        );
        snaps.insert(
            "w2:probe".into(),
            Snapshot {
                id: "w2:probe".into(),
                source: "ERR".into(),
                fetched: 5000,
                error: Some("timeout".into()),
                values: vec![99.0, 2.0],
                ..Snapshot::default()
            },
        );
        bus.step(&mut scratch, 33, 5000, &[0.0; N], false, &snaps);
        assert!(bus.pulses.is_empty());
        snaps.insert(
            "w3:probe".into(),
            Snapshot {
                id: "w3:probe".into(),
                source: "API".into(),
                fetched: 4995,
                values: vec![88.5, 2.0],
                ..Snapshot::default()
            },
        );
        bus.step(&mut scratch, 33, 5000, &[0.0; N], false, &snaps);
        assert_eq!(bus.pulses.len(), 1);
        assert!(bus.pulses.latest().unwrap().summary().contains("API"));
    }

    #[test]
    fn emits_audio_clipping_alert_on_live_peak() {
        let mut bus = SignalBus::default();
        let mut scratch = DspScratch::default();
        let snaps = BTreeMap::new();
        bus.step(&mut scratch, 33, 500, &[0.99; N], true, &snaps);
        assert_eq!(bus.pulses.len(), 1);
        assert_eq!(bus.pulses.latest().unwrap().source, PulseSource::Audio);
    }
}

#[cfg(test)]
mod provider_status_tests {
    use super::*;

    #[test]
    fn status_pulses_track_only_new_fresh_known_changes() {
        let mut bus = SignalBus::default();
        let row = |id, state, checked, cached| ServiceReading {
            id,
            state,
            checked,
            cached,
            description: String::new(),
        };
        let stable = row(ServiceId::Docker, DeclaredStatus::Operational, 1000, false);
        let degraded = row(ServiceId::Docker, DeclaredStatus::Degraded, 1100, false);
        bus.observe_provider_status(1001, std::slice::from_ref(&stable));
        bus.observe_provider_status(
            1050,
            &[row(
                ServiceId::Docker,
                DeclaredStatus::MajorImpact,
                1050,
                true,
            )],
        );
        bus.observe_provider_status(
            1080,
            &[row(ServiceId::Docker, DeclaredStatus::Unknown, 1080, false)],
        );
        assert!(bus.pulses.is_empty());
        bus.observe_provider_status(1101, &[degraded.clone(), degraded.clone()]);
        assert_eq!(bus.pulses.len(), 1);
        let pulse = bus.pulses.latest().unwrap();
        assert_eq!(pulse.channel_hint, Some(Kind::StatusDeck));
        assert_eq!(pulse.severity, Severity::Warn);
        assert_eq!(pulse.source, PulseSource::Status);
        assert_eq!(pulse.summary(), "Docker reports degraded (was operational)");
        assert_eq!(bus.last_alert_kind, None);
        bus.observe_provider_status(
            2100,
            &[
                stable,
                row(ServiceId::Docker, DeclaredStatus::Operational, 1101, false),
            ],
        );
        assert_eq!(bus.pulses.len(), 1);
        bus.observe_provider_status(
            2200,
            &[row(
                ServiceId::Docker,
                DeclaredStatus::Operational,
                2200,
                false,
            )],
        );
        assert_eq!(bus.pulses.len(), 2);
        assert_eq!(
            bus.pulses.latest().unwrap().summary(),
            "Docker reports operational (was degraded)"
        );
    }
}

#[cfg(test)]
mod borrowed_event_tests {
    use super::*;

    #[test]
    fn ring_iterator_reuses_storage_and_keeps_newest_first_after_wrap() {
        let mut ring = PulseRing::default();
        for clock in 0..70 {
            ring.push(PulseEvent::new(
                clock,
                Severity::Info,
                PulseSource::Status,
                None,
                "record",
            ));
        }
        let mut recent = ring.iter_recent(3);
        assert!(std::ptr::eq(recent.next().unwrap(), ring.latest().unwrap()));
        assert_eq!(
            recent.map(|event| event.clock).collect::<Vec<_>>(),
            [68, 67]
        );
        assert_eq!(ring.iter_recent(100).count(), 64);
        assert_eq!(ring.iter_recent(0).count(), 0);
    }
}
