//! Bounded background acquisition and normalized feed snapshots.

mod air;
mod aurora;
pub(crate) mod baltic_ais;
pub mod bgp;
pub mod clock_orrery;
mod close_approaches;
mod coastal;
pub mod containers;
pub mod cosmic;
pub mod ct_logs;
mod dart;
mod drap;
mod drifters;
pub mod dsn;
mod earth_epic;
mod earth_rotation;
mod exoplanets;
mod fireballs;
pub mod fleet;
mod flights;
pub mod gamma;
mod grid;
pub mod harbor;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "Only HTTP tests still use get_json_bounded_with_headers"
    )
)]
mod http;
pub mod kev;
pub mod kiwisdr;
pub mod lan;
pub mod log_radar;
mod magnetometer;
pub mod mempool;
pub mod net_recon;
pub mod ocean_ais;
pub mod ooni;
mod releases;
pub mod rf_sdr;
mod service_status;
pub mod sockets;
pub mod tor_mesh;
pub mod trace_lab;
mod treasury;
mod wave;
pub mod whodis;
pub(crate) use grid::PERIOD as GRID_PERIOD;
mod radar;
mod river;
mod satellites;
mod seismology;
mod solar;
mod sounding;
mod stocks;
mod threats;
mod weather;

pub(crate) use close_approaches::{
    AU_KM as FLYBY_AU_KM, demo as demo_flyby, reference as flyby_reference,
};
pub use close_approaches::{Approach as FlybyApproach, Catalog as FlybyCatalog};
pub use dart::{Array as DartArray, Buoy as DartBuoy, Sample as DartSample};
pub(crate) use dart::{demo as demo_dart, reference_tohoku as dart_reference_tohoku};
pub(crate) use drap::demo as demo_drap;
pub use drifters::{DrifterArray, DrifterTrack, Fix as DrifterFix, SwarmFix as DrifterSwarmFix};
pub(crate) use drifters::{
    demo as demo_drifters, reference_atlantic_2012 as drifters_reference_2012,
};
pub(crate) use earth_epic::demo as demo_earth_epic;
pub(crate) use earth_rotation::demo_snapshot as demo_earth_rotation;
pub use earth_rotation::{Day as EarthRotationDay, Status as EarthRotationStatus};
pub(crate) use exoplanets::demo as demo_exoplanets;
pub(crate) use fireballs::demo as demo_fireballs;
pub(crate) use flights::lookup_flight;
pub(crate) use magnetometer::demo_snapshot as demo_magnetometer;
pub use magnetometer::{Array as MagnetometerArray, Station as MagnetometerStation};
pub use sounding::{Catalog as SoundingCatalog, Level as SoundingLevel, Sounding};
pub(crate) use sounding::{
    demo as demo_sounding, reference_heat_dome as sounding_reference_heat_dome,
};

use crate::config::{Config, Widget};
use crate::credentials::Credentials;
use crate::model::{Mode, Point, Snapshot, now};
use crate::scenes::Kind;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;

const CACHE_ENTRY_LIMIT: u64 = 8 * 1024 * 1024;
const CACHE_LIMIT: u64 = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 256;

#[derive(Clone)]
struct Job {
    key: String,
    provider: &'static str,
    config: Config,
    probe: Option<crate::probe::ProbeSpec>,
    credentials: Credentials,
    credential_epoch: u64,
    epoch_guard: Arc<AtomicU64>,
    ticket: u64,
}

struct ResultItem {
    key: String,
    ticket: u64,
    outcome: Option<Result<Acquired, FeedError>>,
}

struct Acquired {
    snapshot: Snapshot,
    satellite_json: Option<String>,
    min_delay: Option<u64>,
    retry_after: Option<u64>,
}

impl Acquired {
    fn respecting_retry_after(mut self, delay: Option<u64>) -> Self {
        self.retry_after = delay;
        self
    }
}

/// Match an Open-Meteo batch to requested locations without relying on response order.
fn indexed_locations<T>(
    rows: Vec<T>,
    count: usize,
    index: impl Fn(&T) -> Option<usize>,
) -> Result<Vec<Option<T>>, FeedError> {
    let mut locations: Vec<Option<T>> = (0..count).map(|_| None).collect();
    for row in rows {
        let slot = index(&row)
            .and_then(|i| locations.get_mut(i))
            .filter(|slot| slot.is_none())
            .ok_or_else(|| FeedError::new("Unexpected Open-Meteo location index"))?;
        *slot = Some(row);
    }
    Ok(locations)
}

struct FeedPair<L, R> {
    left: Option<L>,
    right: Option<R>,
    retry_after: Option<u64>,
}

/// Fetch related products at one origin. Do not make the second request after throttling.
fn fetch_pair<L, R>(
    left: impl FnOnce() -> Result<L, FeedError>,
    right: impl FnOnce() -> Result<R, FeedError>,
) -> Result<FeedPair<L, R>, FeedError> {
    let left = match left() {
        Err(err) if err.retry_after.is_some() => return Err(err),
        result => result,
    };
    match (left, right()) {
        (Ok(left), Ok(right)) => Ok(FeedPair {
            left: Some(left),
            right: Some(right),
            retry_after: None,
        }),
        (Ok(left), Err(err)) => Ok(FeedPair {
            left: Some(left),
            right: None,
            retry_after: err.retry_after,
        }),
        (Err(_), Ok(right)) => Ok(FeedPair {
            left: None,
            right: Some(right),
            retry_after: None,
        }),
        (Err(_), Err(err)) if err.retry_after.is_some() => Err(err),
        (Err(err), Err(_)) => Err(err),
    }
}

#[derive(Debug)]
struct FeedError {
    message: String,
    retry_after: Option<u64>,
}

impl FeedError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retry_after: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct DiskEntry {
    snapshot: Option<Snapshot>,
    next_request: u64,
    #[serde(default)]
    timing: RefreshTiming,
    satellite_json: Option<Arc<str>>,
    signature: String,
}

#[derive(Serialize)]
struct DiskEntryRef<'a> {
    snapshot: &'a Option<Snapshot>,
    next_request: u64,
    timing: RefreshTiming,
    satellite_json: &'a Option<Arc<str>>,
    signature: &'a str,
}

struct BoundedWriter<W> {
    inner: W,
    remaining: u64,
}

impl<W: Write> Write for BoundedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(io::Error::other("cache entry exceeds size limit"));
        }
        let written = self.inner.write(bytes)?;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn write_cache(file: impl Write, entry: &FeedEntry) -> io::Result<()> {
    let cached = DiskEntryRef {
        snapshot: &entry.snapshot,
        next_request: entry.next_request,
        timing: entry.timing,
        satellite_json: &entry.satellite_json,
        signature: &entry.signature,
    };
    let mut writer = BufWriter::new(BoundedWriter {
        inner: file,
        remaining: CACHE_ENTRY_LIMIT,
    });
    serde_json::to_writer(&mut writer, &cached).map_err(io::Error::other)?;
    writer.flush()
}

#[derive(Clone, PartialEq, Eq)]
struct Binding {
    instance: String,
    key: String,
    provider: &'static str,
    interval: u64,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
struct RefreshTiming {
    anchor: Option<u64>,
    not_before: u64,
}

struct FeedEntry {
    provider: &'static str,
    config: Config,
    probe: Option<crate::probe::ProbeSpec>,
    signature: String,
    snapshot: Option<Snapshot>,
    next_request: u64,
    timing: RefreshTiming,
    interval: u64,
    pending: bool,
    pending_ticket: u64,
    failures: u32,
    satellite_json: Option<Arc<str>>,
    satellite_orbits: Vec<satellites::PreparedOrbit>,
    satellite_window: SatelliteWindow,
    touched: u64,
}

impl FeedEntry {
    fn recalculate_due(&mut self) {
        if let Some(anchor) = self.timing.anchor {
            self.next_request = anchor
                .saturating_add(self.interval)
                .max(self.timing.not_before);
        }
    }

    fn set_timing(&mut self, anchor: u64, floor: u64) {
        self.timing = RefreshTiming {
            anchor: Some(anchor),
            not_before: floor,
        };
        self.recalculate_due();
    }

    fn clear_timing(&mut self) {
        self.timing = RefreshTiming::default();
        self.next_request = 0;
    }
}

#[derive(Default)]
struct SatelliteWindow {
    second: Option<u64>,
    current: Vec<Point>,
    next: Vec<Point>,
}

impl SatelliteWindow {
    fn invalidate(&mut self) {
        self.second = None;
    }

    fn advance(&mut self, second: u64, mut at: impl FnMut(u64) -> Vec<Point>) {
        if self.second == Some(second) {
            return;
        }
        if self.second.and_then(|t| t.checked_add(1)) == Some(second) {
            self.current = std::mem::take(&mut self.next);
        } else {
            self.current = at(second);
        }
        self.next = at(second.saturating_add(1));
        self.second = Some(second);
    }
}

pub struct FeedManager {
    mode: Mode,
    tx: Option<SyncSender<Job>>,
    rx: Option<Receiver<ResultItem>>,
    entries: HashMap<String, FeedEntry>,
    bindings: Vec<Binding>,
    satellite_keys: Vec<String>,
    credentials: Credentials,
    credential_epoch: Arc<AtomicU64>,
    next_ticket: u64,
    provider_next: HashMap<&'static str, u64>,
    publish_all: bool,
    dirty_entries: HashSet<String>,
    cache_dir: Option<PathBuf>,
    cache_writes: u8,
}

impl FeedManager {
    pub fn new(_config: &Config, mode: Mode) -> Self {
        let cache_dir = if mode == Mode::Demo {
            None
        } else {
            cache_dir()
        };
        let (tx, rx) = if mode == Mode::Demo {
            (None, None)
        } else {
            let (jobs_tx, jobs_rx) = mpsc::sync_channel(12);
            let (results_tx, results_rx) = mpsc::sync_channel(12);
            let shared = Arc::new(Mutex::new(jobs_rx));
            for _ in 0..4 {
                spawn_worker(Arc::clone(&shared), results_tx.clone());
            }
            (Some(jobs_tx), Some(results_rx))
        };
        Self {
            mode,
            tx,
            rx,
            entries: HashMap::new(),
            bindings: Vec::new(),
            satellite_keys: Vec::new(),
            credentials: Credentials::default(),
            credential_epoch: Arc::new(AtomicU64::new(0)),
            next_ticket: 0,
            provider_next: HashMap::new(),
            publish_all: true,
            dirty_entries: HashSet::new(),
            cache_dir,
            cache_writes: 0,
        }
    }

    /// Configure only widgets on the currently visible dashboard.
    pub fn configure(&mut self, widgets: &[Widget], credentials: &Credentials) {
        let bindings: Vec<_> = widgets
            .iter()
            .flat_map(|w| bindings_for(w, credentials))
            .collect();
        let changed_credentials = self.credentials != *credentials;
        if self.bindings == bindings && !changed_credentials {
            return;
        }
        self.bindings = bindings;
        self.satellite_keys.clear();
        for b in self.bindings.iter().filter(|b| b.provider == "satellites") {
            if !self.satellite_keys.contains(&b.key) {
                self.satellite_keys.push(b.key.clone());
            }
        }
        self.publish_all = true;
        if changed_credentials {
            self.change_credentials(credentials);
            self.delete_credential_caches();
        }
        self.reset_pending(changed_credentials);
        self.ensure_entries(widgets);
        self.prune_entries();
    }

    fn reset_pending(&mut self, changed_credentials: bool) {
        for entry in self.entries.values_mut() {
            if changed_credentials && matches!(entry.provider, "stocks" | "flights") {
                entry.pending = false;
            }
        }
    }

    fn reuse_satellite_cache(&mut self, target: &str) {
        let source = self
            .entries
            .iter()
            .filter(|(key, entry)| {
                key.as_str() != target
                    && entry.provider == "satellites"
                    && entry.satellite_json.is_some()
                    && entry.snapshot.is_some()
            })
            .max_by_key(|(_, entry)| entry.snapshot.as_ref().map_or(0, |s| s.fetched))
            .map(|(_, entry)| {
                (
                    entry.satellite_json.clone().unwrap_or_default(),
                    entry.snapshot.clone().unwrap_or_default(),
                    entry.next_request,
                )
            });
        let Some((json, snapshot, next_request)) = source else {
            return;
        };
        if let Some(entry) = self.entries.get_mut(target)
            && entry.snapshot.is_none()
        {
            install_satellites(entry, &json, &snapshot, next_request);
        }
    }

    fn share_satellite_result(&mut self, source: &str) {
        let Some(entry) = self.entries.get(source) else {
            return;
        };
        let (Some(json), Some(snapshot)) = (&entry.satellite_json, &entry.snapshot) else {
            return;
        };
        let json = json.clone();
        let snapshot = snapshot.clone();
        let next_request = entry.next_request;
        for (key, entry) in &mut self.entries {
            if key != source
                && entry.provider == "satellites"
                && install_satellites(entry, &json, &snapshot, next_request)
            {
                self.dirty_entries.insert(key.clone());
            }
        }
    }

    fn ensure_entries(&mut self, widgets: &[Widget]) {
        let mut needed: Vec<Binding> = Vec::new();
        for binding in &self.bindings {
            if let Some(shared) = needed.iter_mut().find(|b| b.key == binding.key) {
                shared.interval = shared.interval.min(binding.interval);
            } else {
                needed.push(binding.clone());
            }
        }
        let now = now();
        for binding in needed {
            if !self.entries.contains_key(&binding.key) {
                self.add_entry(&binding, widgets);
            }
            if let Some(entry) = self.entries.get_mut(&binding.key) {
                entry.interval = binding.interval;
                entry.recalculate_due();
                entry.touched = now;
            }
        }
    }

    fn change_credentials(&mut self, credentials: &Credentials) {
        self.credential_epoch.fetch_add(1, Ordering::AcqRel);
        self.credentials = credentials.clone();
        flights::invalidate_token(
            credentials
                .opensky_client_id
                .as_deref()
                .zip(credentials.opensky_client_secret.as_deref()),
        );
        self.provider_next.remove("stocks");
        self.provider_next.remove("flights");
        for entry in self.entries.values_mut() {
            if matches!(entry.provider, "stocks" | "flights") {
                entry.snapshot = None;
                entry.clear_timing();
            }
        }
    }

    fn delete_credential_caches(&self) {
        let Some(dir) = &self.cache_dir else {
            return;
        };
        let mut keys: HashSet<&str> = self
            .entries
            .iter()
            .filter(|(_, entry)| matches!(entry.provider, "stocks" | "flights"))
            .map(|(key, _)| key.as_str())
            .collect();
        keys.extend(
            self.bindings
                .iter()
                .filter(|binding| matches!(binding.provider, "stocks" | "flights"))
                .map(|binding| binding.key.as_str()),
        );
        for key in keys {
            let _ = fs::remove_file(dir.join(format!("{:016x}.json", stable_hash(key))));
        }
    }

    fn add_entry(&mut self, binding: &Binding, widgets: &[Widget]) {
        let (key, provider) = (binding.key.as_str(), binding.provider);
        let widget = widgets
            .iter()
            .find(|w| w.id == binding.instance)
            .expect("active binding has widget");
        let config = widget.feed_config();
        let probe = widget.probe.clone();
        let signature = signature(&config, probe.as_ref(), provider);
        let mut entry = FeedEntry {
            provider,
            config,
            probe,
            signature,
            snapshot: None,
            next_request: 0,
            timing: RefreshTiming::default(),
            interval: binding.interval,
            pending: false,
            pending_ticket: 0,
            failures: 0,
            satellite_json: None,
            satellite_orbits: Vec::new(),
            satellite_window: SatelliteWindow::default(),
            touched: now(),
        };
        self.load_cache(key, &mut entry);
        self.entries.insert(key.into(), entry);
        if provider == "satellites" {
            self.reuse_satellite_cache(key);
        }
    }

    /// Return every active snapshot, e.g. after the caller clears its display.
    pub fn poll(&mut self) -> Vec<Snapshot> {
        if self.mode == Mode::Demo {
            return Vec::new();
        }
        self.poll_tick();
        self.publish_all = false;
        self.dirty_entries.clear();
        self.bound_snapshots(true, false)
    }

    /// Return only when a worker result or a changing satellite position needs publishing.
    pub fn poll_updates(&mut self) -> Vec<Snapshot> {
        if self.mode == Mode::Demo {
            return Vec::new();
        }
        let satellites_moved = self.poll_tick();
        let all = std::mem::take(&mut self.publish_all);
        if !all && !satellites_moved && self.dirty_entries.is_empty() {
            return Vec::new();
        }
        let updates = self.bound_snapshots(all, satellites_moved);
        self.dirty_entries.clear();
        updates
    }

    fn poll_tick(&mut self) -> bool {
        self.collect();
        self.schedule();
        self.propagate_satellites()
    }

    fn bound_snapshots(&self, all: bool, satellites_moved: bool) -> Vec<Snapshot> {
        self.bindings
            .iter()
            .filter_map(|binding| {
                let broadcast = all || self.dirty_entries.contains(&binding.key);
                if !broadcast && !(satellites_moved && binding.provider == "satellites") {
                    return None;
                }
                let entry = self.entries.get(&binding.key)?;
                if !broadcast && entry.satellite_orbits.is_empty() {
                    return None;
                }
                let mut snapshot = entry.snapshot.clone()?;
                snapshot.id = format!("{}:{}", binding.instance, binding.provider);
                Some(snapshot)
            })
            .collect()
    }

    fn collect(&mut self) {
        let mut ready = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(item) = rx.try_recv() {
                ready.push(item);
            }
        }
        for item in ready {
            self.apply(item);
        }
    }

    fn apply(&mut self, mut item: ResultItem) {
        let Some(provider) = self.prepare_entry(&mut item) else {
            return;
        };
        let Some(outcome) = item.outcome.take() else {
            return;
        };
        let share_satellites = should_share_satellites(provider, outcome.is_ok());
        let applied_at = now();
        let cooldown = provider_cooldown(provider, &self.credentials);
        let shared_delay = self.record_on_entry(&item.key, provider, outcome, applied_at, cooldown);
        extend_provider_deadline(
            &mut self.provider_next,
            provider,
            applied_at.saturating_add(shared_delay),
        );
        if share_satellites {
            self.share_satellite_result(&item.key);
        }
        self.save_cache(&item.key);
        self.dirty_entries.insert(item.key);
    }

    fn prepare_entry(&mut self, item: &mut ResultItem) -> Option<&'static str> {
        let entry = self.entries.get_mut(&item.key)?;
        if !result_is_current(entry, item.ticket) {
            return None;
        }
        entry.pending = false;
        if item.outcome.is_none() {
            entry.clear_timing();
            return None;
        }
        Some(entry.provider)
    }

    fn record_on_entry(
        &mut self,
        key: &str,
        provider: &'static str,
        outcome: Result<Acquired, FeedError>,
        applied_at: u64,
        cooldown: u64,
    ) -> u64 {
        let Some(entry) = self.entries.get_mut(key) else {
            return 0;
        };
        record_outcome(entry, provider, outcome, applied_at, cooldown)
    }

    fn schedule(&mut self) {
        if self.tx.is_none() {
            return;
        }
        let now = now();
        // On an idle frame no requests are due; don't build or sort owned keys.
        if !self.bindings.iter().any(|b| {
            self.entries
                .get(&b.key)
                .is_some_and(|entry| self.is_due(entry, now))
        }) {
            return;
        }
        let mut keys: Vec<_> = self
            .bindings
            .iter()
            .map(|b| b.key.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        keys.sort_by_key(|key| {
            self.entries
                .get(key)
                .map_or(u64::MAX, |entry| entry.next_request)
        });
        for key in keys {
            if self
                .entries
                .get(&key)
                .is_some_and(|entry| self.is_due(entry, now))
            {
                self.queue_fetch(&key, now);
            }
        }
    }

    fn queue_fetch(&mut self, key: &str, now: u64) {
        let (Some(tx), Some(entry)) = (&self.tx, self.entries.get_mut(key)) else {
            return;
        };
        let job = Job {
            key: key.to_owned(),
            provider: entry.provider,
            config: entry.config.clone(),
            probe: entry.probe.clone(),
            credentials: self.credentials.clone(),
            credential_epoch: self.credential_epoch.load(Ordering::Acquire),
            epoch_guard: Arc::clone(&self.credential_epoch),
            ticket: self.next_ticket.wrapping_add(1),
        };
        if tx.try_send(job).is_ok() {
            self.next_ticket = self.next_ticket.wrapping_add(1);
            entry.pending = true;
            entry.pending_ticket = self.next_ticket;
            entry.set_timing(now, 0);
            self.provider_next.insert(
                entry.provider,
                now.saturating_add(provider_cooldown(entry.provider, &self.credentials)),
            );
            if entry.snapshot.is_none() {
                self.save_cache(key);
            }
        }
    }

    fn is_due(&self, entry: &FeedEntry, now: u64) -> bool {
        !entry.pending
            && entry.next_request <= now
            && self
                .provider_next
                .get(entry.provider)
                .is_none_or(|&next| next <= now)
    }

    fn propagate_satellites(&mut self) -> bool {
        if self.satellite_keys.is_empty() {
            return false;
        }
        let moment = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64();
        let time = moment as u64;
        let mut moved = false;
        for key in &self.satellite_keys {
            let Some(entry) = self.entries.get_mut(key) else {
                continue;
            };
            if entry.satellite_orbits.is_empty() {
                continue;
            }
            let orbits = &entry.satellite_orbits;
            entry.satellite_window.advance(time, |second| {
                satellites::prepared_positions(orbits, second).unwrap_or_default()
            });
            if let Some(snapshot) = &mut entry.snapshot {
                moved = true;
                interpolate_into(
                    &mut snapshot.points,
                    &entry.satellite_window.current,
                    &entry.satellite_window.next,
                    moment.fract(),
                );
            }
        }
        moved
    }

    fn load_cache(&self, key: &str, entry: &mut FeedEntry) {
        let Some(dir) = &self.cache_dir else {
            return;
        };
        let path = dir.join(format!("{:016x}.json", stable_hash(key)));
        if fs::metadata(&path).map_or(true, |m| m.len() > CACHE_ENTRY_LIMIT) {
            return;
        }
        let Ok(raw) = fs::read(path) else {
            return;
        };
        let Ok(cached) = serde_json::from_slice::<DiskEntry>(&raw) else {
            return;
        };
        if cached.signature != entry.signature {
            return;
        }
        entry.snapshot = cached.snapshot;
        entry.next_request = cached.next_request;
        entry.timing = cached.timing;
        entry.recalculate_due();
        if entry.provider == "satellites" {
            entry.satellite_orbits = cached
                .satellite_json
                .as_deref()
                .and_then(|s| satellites::prepare_json(s, &entry.config.satellites).ok())
                .unwrap_or_default();
            entry.satellite_json = cached.satellite_json;
        }
    }

    fn save_cache(&mut self, key: &str) {
        let (Some(dir), Some(entry)) = (&self.cache_dir, self.entries.get(key)) else {
            return;
        };
        if matches!(entry.provider, "aurora" | "drap" | "earth-epic")
            || is_ext_provider(entry.provider)
        {
            return;
        }
        if fs::create_dir_all(dir).is_err() {
            return;
        }
        let target = dir.join(format!("{:016x}.json", stable_hash(key)));
        let temp = target.with_extension("tmp");
        let Ok(file) = fs::File::create(&temp) else {
            return;
        };
        if write_cache(file, entry).is_err() || fs::rename(&temp, target).is_err() {
            let _ = fs::remove_file(temp);
            return;
        }
        if self.cache_writes.is_multiple_of(8) {
            prune_cache(dir);
        }
        self.cache_writes = self.cache_writes.wrapping_add(1);
    }

    fn prune_entries(&mut self) {
        if self.entries.len() <= MAX_ENTRIES {
            return;
        }
        let active: HashSet<_> = self.bindings.iter().map(|b| b.key.as_str()).collect();
        let mut old: Vec<_> = self
            .entries
            .iter()
            .filter(|(k, _)| !active.contains(k.as_str()))
            .map(|(k, v)| (k.clone(), v.touched))
            .collect();
        old.sort_by_key(|(_, touched)| *touched);
        for (key, _) in old.into_iter().take(self.entries.len() - MAX_ENTRIES) {
            self.entries.remove(&key);
        }
    }
}

fn result_is_current(entry: &FeedEntry, ticket: u64) -> bool {
    entry.pending && entry.pending_ticket == ticket
}

fn should_share_satellites(provider: &str, succeeded: bool) -> bool {
    provider == "satellites" && succeeded
}

fn record_outcome(
    entry: &mut FeedEntry,
    provider: &'static str,
    outcome: Result<Acquired, FeedError>,
    applied_at: u64,
    cooldown: u64,
) -> u64 {
    match outcome {
        Ok(data) => store_success(entry, provider, data, applied_at, cooldown),
        Err(err) => store_failure(entry, provider, err, applied_at, cooldown),
    }
}

fn store_success(
    entry: &mut FeedEntry,
    provider: &'static str,
    mut data: Acquired,
    applied_at: u64,
    cooldown: u64,
) -> u64 {
    let shared_delay = success_shared_delay(provider, &data, cooldown);
    let minimum_delay = data
        .min_delay
        .unwrap_or(0)
        .max(data.retry_after.unwrap_or(0));
    entry.set_timing(applied_at, applied_at.saturating_add(minimum_delay));
    entry.failures = 0;
    store_satellite_json(entry, data.satellite_json.take());
    merge_history(entry, &mut data.snapshot);
    retain_provider_partial(provider, entry.snapshot.as_ref(), &mut data.snapshot);
    entry.snapshot = Some(data.snapshot);
    shared_delay
}

fn success_shared_delay(provider: &str, data: &Acquired, cooldown: u64) -> u64 {
    let flight_delay = if provider == "flights" {
        data.min_delay.unwrap_or(0)
    } else {
        0
    };
    flight_delay
        .max(data.retry_after.unwrap_or(0))
        .max(cooldown)
}

fn store_satellite_json(entry: &mut FeedEntry, json: Option<String>) {
    let Some(json) = json else {
        return;
    };
    entry.satellite_orbits =
        satellites::prepare_json(&json, &entry.config.satellites).unwrap_or_default();
    entry.satellite_json = Some(json.into());
    entry.satellite_window.invalidate();
}

fn retain_provider_partial(provider: &str, previous: Option<&Snapshot>, snap: &mut Snapshot) {
    let Some(previous) = previous else {
        return;
    };
    if provider == "grid" {
        grid::retain_partial(previous, snap);
        return;
    }
    if provider == "service-status" {
        service_status::retain_partial(previous, snap);
        return;
    }
    if provider == "releases" {
        releases::retain_partial(previous, snap);
    }
}

fn store_failure(
    entry: &mut FeedEntry,
    provider: &'static str,
    err: FeedError,
    applied_at: u64,
    cooldown: u64,
) -> u64 {
    let shared_delay = err.retry_after.unwrap_or(0).max(cooldown);
    entry.failures = entry.failures.saturating_add(1);
    let minimum_delay = failure_backoff(entry.failures).max(err.retry_after.unwrap_or(0));
    entry.set_timing(applied_at, applied_at.saturating_add(minimum_delay));
    let snapshot = entry.snapshot.get_or_insert_with(|| empty(provider));
    snapshot.error = Some(crate::model::sanitize(&err.message));
    shared_delay
}

fn failure_backoff(failures: u32) -> u64 {
    (30u64.saturating_mul(1u64 << failures.min(7))).min(3600)
}

fn bindings_for(widget: &Widget, credentials: &Credentials) -> Vec<Binding> {
    let providers: &[&str] = match widget.kind {
        Kind::Globe => &["satellites", "flights", "threats"],
        Kind::Stocks => &["stocks"],
        Kind::Weather => &["weather"],
        Kind::Satellites => &["satellites"],
        Kind::Flights => &["flights"],
        Kind::Threats | Kind::GlobalThreats => &["threats"],
        Kind::Seismology => &["seismology"],
        Kind::WeatherRadar => &["radar"],
        Kind::Solar => &["solar", "aurora", "drap"],
        Kind::AuroralOval => &["aurora", "solar"],
        Kind::EarthContactSheet => &["earth-epic"],
        Kind::RadioAbsorption => &["drap"],
        Kind::FireballArchive => &["fireballs"],
        Kind::ExoplanetAtlas => &["exoplanets"],
        Kind::FlybyDesk => &["flyby"],
        Kind::Magnetometer => &["magnetometer"],
        Kind::EarthRotation => &["earth_rotation"],
        Kind::DartTsunami => &["dart"],
        Kind::SoundingDesk => &["sounding"],
        Kind::OceanDrifters => &["drifters"],
        Kind::Coastal => &["coastal"],
        Kind::GridPulse => &["grid"],
        Kind::RiverGauge => &["river"],
        Kind::AirQuality => &["air"],
        Kind::StatusDeck => &["service-status"],
        Kind::WaveWatch => &["wave"],
        Kind::YieldCurve => &["treasury"],
        Kind::ReleaseRadar => &["releases"],
        Kind::Probe => &["probe"],
        other => ext_providers(other),
    };
    let config = widget.feed_config();
    providers
        .iter()
        .map(|&provider| Binding {
            instance: widget.id.clone(),
            key: format!(
                "{provider}:{}",
                signature(&config, widget.probe.as_ref(), provider)
            ),
            provider,
            interval: interval(&config, widget.probe.as_ref(), provider, credentials),
        })
        .collect()
}

fn merge_history(entry: &FeedEntry, snapshot: &mut Snapshot) {
    if !matches!(entry.provider, "stocks" | "probe") {
        return;
    }
    let Some(previous) = entry
        .snapshot
        .as_ref()
        .filter(|s| s.source == snapshot.source)
    else {
        return;
    };
    for (symbol, current) in &mut snapshot.histories {
        if current.len() > 1 {
            if current.len() > 128 {
                current.drain(..current.len() - 128);
            }
            continue;
        }
        let mut values = previous.histories.get(symbol).cloned().unwrap_or_default();
        values.extend(current.iter().copied());
        if values.len() > 128 {
            values.drain(..values.len() - 128);
        }
        *current = values;
    }
}

fn install_satellites(
    entry: &mut FeedEntry,
    json: &Arc<str>,
    source: &Snapshot,
    next_request: u64,
) -> bool {
    let Ok(orbits) = satellites::prepare_json(json, &entry.config.satellites) else {
        return false;
    };
    let points = satellites::prepared_positions(&orbits, now()).unwrap_or_default();
    let mut snapshot = source.clone();
    snapshot.points = points;
    snapshot.lines = vec![format!(
        "{:>4} OBJECTS / VISUAL ORBITS",
        snapshot.points.len()
    )];
    let floor = if source.error.is_some() {
        next_request
    } else {
        0
    };
    entry.set_timing(source.fetched, floor);
    entry.snapshot = Some(snapshot);
    entry.satellite_json = Some(Arc::clone(json));
    entry.satellite_orbits = orbits;
    entry.satellite_window.invalidate();
    true
}

fn spawn_worker(rx: Arc<Mutex<Receiver<Job>>>, tx: SyncSender<ResultItem>) {
    thread::spawn(move || {
        let agent = http::shared_agent();
        loop {
            let received = { rx.lock().expect("feed queue").recv() };
            let Ok(job) = received else {
                break;
            };
            let outcome = (job.credential_epoch == job.epoch_guard.load(Ordering::Acquire))
                .then(|| fetch(agent, &job));
            if tx
                .send(ResultItem {
                    key: job.key,
                    ticket: job.ticket,
                    outcome,
                })
                .is_err()
            {
                break;
            }
        }
    });
}

fn fetch(agent: &ureq::Agent, job: &Job) -> Result<Acquired, FeedError> {
    match job.provider {
        "stocks" => stocks::fetch(agent, &job.config, job.credentials.finnhub_token.as_deref()),
        "satellites" => satellites::fetch(agent, &job.config),
        "flights" => flights::fetch(
            agent,
            job.credentials
                .opensky_client_id
                .as_deref()
                .zip(job.credentials.opensky_client_secret.as_deref()),
            job.config.cities.first().map(|city| (city.lat, city.lon)),
        ),
        "weather" => weather::fetch(agent, &job.config),
        "radar" => radar::fetch(agent),
        "threats" => threats::fetch(agent),
        "seismology" => seismology::fetch(agent),
        "solar" => solar::fetch(agent),
        "aurora" => aurora::fetch(agent),
        "drap" => drap::fetch(agent),
        "earth-epic" => earth_epic::fetch(agent),
        "earth_rotation" => earth_rotation::fetch(agent),
        "exoplanets" => exoplanets::fetch(agent),
        "fireballs" => fireballs::fetch(agent),
        "flyby" => close_approaches::fetch(agent),
        "magnetometer" => magnetometer::fetch(agent),
        "dart" => dart::fetch(agent).map(|arr| {
            let mut s = snapshot("dart", "NOAA NDBC DART", now());
            s.dart = Some(arr);
            acquired(s)
        }),
        "sounding" => sounding::fetch(agent).map(|cat| {
            let mut s = snapshot("sounding", "IEM RAOB 00Z/12Z", now());
            s.sounding = Some(cat);
            acquired(s)
        }),
        "drifters" => drifters::fetch(agent).map(|arr| {
            let mut s = snapshot("drifters", "NOAA AOML GDP SBD", now());
            s.drifters = Some(arr);
            acquired(s)
        }),
        "coastal" => coastal::fetch(agent, coastal::station(&job.config)),
        "grid" => grid::fetch(agent),
        "river" => river::fetch(agent, river::station(&job.config)),
        "air" => air::fetch(agent, &job.config.cities),
        "service-status" => service_status::fetch(agent, &job.config),
        "wave" => wave::fetch(agent, wave::station(&job.config)),
        "treasury" => treasury::fetch(agent),
        "releases" => releases::fetch(agent, &job.config),
        "probe" => {
            let spec = job.probe.clone().unwrap_or_default();
            crate::probe::fetch(agent, &spec)
                .map(acquired)
                .map_err(FeedError::new)
        }
        other => fetch_ext(agent, other),
    }
}

pub(crate) fn is_ext_provider(id: &str) -> bool {
    ext_interval(id).is_some()
}

fn ext_providers(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::SocketMatrix => &["sockets", "threats"],
        Kind::PathPrism => &["net_recon"],
        Kind::PodForge => &["pod_forge"],
        Kind::LanReef => &["lan_reef"],
        Kind::TraceLab => &["trace_lab"],
        Kind::LogRadar => &["log_radar"],
        _ => ext_providers_w3(kind),
    }
}

fn ext_providers_w3(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::BgpStorm => &["bgp_storm"],
        Kind::PatchGravity => &["patch_gravity"],
        Kind::TorMesh => &["tor_mesh"],
        Kind::CtFrontier => &["ct_frontier"],
        Kind::MempoolQuarry => &["mempool"],
        Kind::OoniPressure => &["ooni_pressure"],
        Kind::ClockOrrery => &["clock_orrery"],
        _ => ext_providers_w4(kind),
    }
}

fn ext_providers_w4(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::CosmicImpact => &["cosmic_impact"],
        Kind::HarborClockwork => &["harbor"],
        Kind::OceanCargo => &["ocean_ais", "baltic_ais"],
        Kind::GammaLab => &["gamma_lab"],
        Kind::RfFoundry => &["rf_foundry"],
        Kind::DsnNow => &["dsn_now"],
        Kind::FleetRack => &["fleet_rack"],
        Kind::Whodis => &["whodis"],
        _ => &[],
    }
}

fn ext_interval(id: &str) -> Option<u64> {
    Some(match id {
        "sockets" | "log_radar" | "rf_foundry" => 3,
        "pod_forge" | "lan_reef" | "trace_lab" | "fleet_rack" => 5,
        "dsn_now" => 10,
        "ocean_ais" | "baltic_ais" => 90,
        "net_recon" | "mempool" | "clock_orrery" | "harbor" => 45,
        "bgp_storm" | "ct_frontier" => 120,
        "tor_mesh" | "ooni_pressure" | "cosmic_impact" | "gamma_lab" | "whodis" => 300,
        "patch_gravity" => 1800,
        _ => return None,
    })
}

fn fetch_ocean_ais(agent: &ureq::Agent, provider: &str) -> Result<Acquired, FeedError> {
    let time = now();
    let (live, source) = if provider == "baltic_ais" {
        (baltic_ais::fetch(agent), baltic_ais::SOURCE)
    } else {
        (ocean_ais::fetch(agent, time as i64), ocean_ais::SOURCE)
    };
    let live = live.ok_or_else(|| {
        FeedError::new(if provider == "baltic_ais" {
            "Fintraffic AIS unavailable"
        } else {
            "Kystverket AIS unavailable"
        })
    })?;
    let mut s = snapshot(provider, source, time);
    s.ext = Some(Arc::new(crate::model::ExtPayload::OceanCargo(Arc::new(
        live,
    ))));
    Ok(acquired(s))
}

fn fetch_ext(agent: &ureq::Agent, provider: &str) -> Result<Acquired, FeedError> {
    if matches!(provider, "ocean_ais" | "baltic_ais") {
        return fetch_ocean_ais(agent, provider);
    }
    if let Some(res) = fetch_ext_w2(provider)
        .or_else(|| fetch_ext_w3(agent, provider))
        .or_else(|| fetch_ext_w4(agent, provider))
    {
        return Ok(res);
    }
    Err(FeedError::new("unknown feed"))
}

fn fetch_ext_w2(provider: &str) -> Option<Acquired> {
    use crate::model::ExtPayload;
    let (source, payload) = match provider {
        "sockets" => (
            "KERNEL /proc/net + FD SPINE",
            ExtPayload::Sockets(Arc::new(sockets::collect_live())),
        ),
        "net_recon" => (
            "RFC 1035 UDP/53 + TCP PROBE",
            ExtPayload::NetRecon(Arc::new(net_recon::probe_live("cloudflare.com"))),
        ),
        "pod_forge" => (
            "DOCKER / PODMAN / CGROUP v2 PSI",
            ExtPayload::PodForge(Arc::new(containers::collect_live())),
        ),
        "lan_reef" => (
            "KERNEL ARP/NDP NEIGHBOR TABLE",
            ExtPayload::LanReef(Arc::new(lan::collect_live())),
        ),
        "trace_lab" => (
            "OTLP SPAN + /proc/locks ENGINE",
            ExtPayload::TraceLab(Arc::new(trace_lab::collect_live())),
        ),
        "log_radar" => (
            "MULTI-STREAM LOG BURST RADAR",
            ExtPayload::LogRadar(Arc::new(log_radar::collect_live())),
        ),
        _ => return None,
    };
    let mut s = snapshot(provider, source, now());
    s.ext = Some(Arc::new(payload));
    Some(acquired(s))
}

fn fetch_ext_w3(agent: &ureq::Agent, provider: &str) -> Option<Acquired> {
    use crate::model::ExtPayload;
    let (source, payload) = match provider {
        "bgp_storm" => (
            "RIPEstat BGP+RPKI + IODA v2",
            ExtPayload::BgpStorm(Arc::new(bgp::fetch_live(agent))),
        ),
        "patch_gravity" => (
            "CISA KEV + FIRST EPSS",
            ExtPayload::PatchGravity(Arc::new(kev::fetch_live(agent))),
        ),
        "tor_mesh" => (
            "TOR PROJECT ONIONOO",
            ExtPayload::TorMesh(Arc::new(tor_mesh::fetch_live(agent))),
        ),
        "ct_frontier" => (
            "RFC 6962 CT LOGS + DER WATCH",
            ExtPayload::CtFrontier(Arc::new(ct_logs::fetch_live(agent))),
        ),
        "mempool" => (
            "MEMPOOL.SPACE FEE STRATA",
            ExtPayload::Mempool(Arc::new(mempool::fetch_live(agent))),
        ),
        "ooni_pressure" => (
            "OONI EXPLORER AGGREGATION",
            ExtPayload::Ooni(Arc::new(ooni::fetch_live(agent))),
        ),
        "clock_orrery" => (
            "RFC 5905 UDP/123 SNTP + 13-ROOTS",
            ExtPayload::ClockOrrery(Arc::new(clock_orrery::probe_live())),
        ),
        _ => return None,
    };
    let mut s = snapshot(provider, source, now());
    s.ext = Some(Arc::new(payload));
    Some(acquired(s))
}

fn fetch_ext_w4(agent: &ureq::Agent, provider: &str) -> Option<Acquired> {
    use crate::model::ExtPayload;
    let (source, payload) = match provider {
        "cosmic_impact" => (
            "NMDB OULU + PIERRE AUGER",
            ExtPayload::Cosmic(Arc::new(cosmic::fetch_live(agent))),
        ),
        "harbor" => (
            "FINTRAFFIC BALTIC AIS",
            ExtPayload::Harbor(Arc::new(harbor::fetch_live(agent))),
        ),
        "gamma_lab" => (
            "BfS ODL / EURDEP GAMMA",
            ExtPayload::Gamma(Arc::new(gamma::fetch_live(agent))),
        ),
        "rf_foundry" => (
            "KIWISDR / rtl_tcp SDR",
            ExtPayload::RfFoundry(Arc::new(rf_sdr::collect_live())),
        ),
        "dsn_now" => (
            "NASA JPL DEEP SPACE NETWORK",
            ExtPayload::Dsn(Arc::new(dsn::fetch_live(agent))),
        ),
        "fleet_rack" => (
            "AGENTLESS FLEET NDJSON RACK",
            ExtPayload::Fleet(Arc::new(fleet::collect_live())),
        ),
        "whodis" => (
            "WHODIS v2 + RDAP / DNS / TLS",
            ExtPayload::Whodis(Arc::new(whodis::fetch_initial())),
        ),
        _ => return None,
    };
    let mut s = snapshot(provider, source, now());
    s.ext = Some(Arc::new(payload));
    Some(acquired(s))
}

// Each expansion owns an independent lazy payload, so opening one demo
// channel does not initialize any of the others.
macro_rules! cached_demo {
    ($variant:ident, $build:expr) => {{
        static PAYLOAD: std::sync::OnceLock<Arc<ExtPayload>> = std::sync::OnceLock::new();
        Arc::clone(PAYLOAD.get_or_init(|| Arc::new(ExtPayload::$variant(Arc::new($build)))))
    }};
}

pub(crate) fn demo_ext(key: &str, snap: &mut Snapshot) {
    if let Some(p) = demo_ext_w2(key)
        .or_else(|| demo_ext_w3(key))
        .or_else(|| demo_ext_w4(key))
    {
        snap.ext = Some(p);
    }
}

fn demo_ext_w4(key: &str) -> Option<Arc<crate::model::ExtPayload>> {
    use crate::model::ExtPayload;
    Some(match key {
        "cosmic_impact" => cached_demo!(Cosmic, cosmic::demo_cosmic()),
        "harbor" => cached_demo!(Harbor, harbor::demo_harbor()),
        "gamma_lab" => cached_demo!(Gamma, gamma::demo_gamma()),
        "rf_foundry" => cached_demo!(RfFoundry, rf_sdr::demo_rf_foundry()),
        "dsn_now" => cached_demo!(Dsn, dsn::demo_dsn()),
        "fleet_rack" => cached_demo!(Fleet, fleet::demo_fleet()),
        "whodis" => cached_demo!(Whodis, whodis::demo_dossier(0)),
        _ => return None,
    })
}

fn demo_ext_w2(key: &str) -> Option<Arc<crate::model::ExtPayload>> {
    use crate::model::ExtPayload;
    Some(match key {
        "sockets" => cached_demo!(Sockets, sockets::demo_sockets()),
        "net_recon" => cached_demo!(NetRecon, net_recon::demo_net_recon()),
        "pod_forge" => cached_demo!(PodForge, containers::demo_pods()),
        "lan_reef" => cached_demo!(LanReef, lan::demo_lan()),
        "trace_lab" => cached_demo!(TraceLab, trace_lab::demo_trace_lab()),
        "log_radar" => cached_demo!(LogRadar, log_radar::demo_log_radar()),
        _ => return None,
    })
}

fn demo_ext_w3(key: &str) -> Option<Arc<crate::model::ExtPayload>> {
    use crate::model::ExtPayload;
    Some(match key {
        "bgp_storm" => cached_demo!(BgpStorm, bgp::demo_bgp()),
        "patch_gravity" => cached_demo!(PatchGravity, kev::demo_kev()),
        "tor_mesh" => cached_demo!(TorMesh, tor_mesh::demo_tor_mesh()),
        "ct_frontier" => cached_demo!(CtFrontier, ct_logs::demo_ct()),
        "mempool" => cached_demo!(Mempool, mempool::demo_mempool()),
        "ooni_pressure" => cached_demo!(Ooni, ooni::demo_ooni()),
        "clock_orrery" => cached_demo!(ClockOrrery, clock_orrery::demo_clock_orrery()),
        _ => return None,
    })
}

fn interval(
    config: &Config,
    probe: Option<&crate::probe::ProbeSpec>,
    id: &str,
    credentials: &Credentials,
) -> u64 {
    match id {
        "stocks" => config.refresh.stocks.max(30),
        "satellites" => config.refresh.satellites.max(21600),
        "flights" => {
            let authenticated = credentials.opensky_client_id.is_some()
                && credentials.opensky_client_secret.is_some();
            config
                .refresh
                .flights
                // Anonymous requests use keyless adsb.lol first; an anonymous
                // OpenSky fallback still reports its own 900 s min_delay.
                .max(if authenticated { 120 } else { 60 })
        }
        "weather" | "air" => config.refresh.weather.max(900),
        "radar" => config.refresh.radar.max(600),
        "coastal" => 360,
        "grid" => 600,
        "river" => 600,
        "service-status" => 300,
        "aurora" | "drap" => 300,
        "earth-epic" => 10800,
        "wave" => 1200,
        "treasury" => 21600,
        "releases" | "fireballs" | "sounding" | "drifters" => 3600,
        "flyby" => 21600,
        "magnetometer" | "dart" => 900,
        "exoplanets" | "earth_rotation" => 86400,
        "threats" => config.refresh.threats.max(900),
        "seismology" => config.refresh.seismology.max(300),
        "probe" => probe.map_or(60, crate::probe::ProbeSpec::effective_refresh),
        other => ext_interval(other).unwrap_or_else(|| config.refresh.solar.max(300)),
    }
}

fn extend_provider_deadline(
    deadlines: &mut HashMap<&'static str, u64>,
    provider: &'static str,
    until: u64,
) {
    deadlines
        .entry(provider)
        .and_modify(|old| *old = (*old).max(until))
        .or_insert(until);
}

fn provider_cooldown(id: &str, credentials: &Credentials) -> u64 {
    match id {
        "stocks" => 10,
        "flights" => {
            if credentials.opensky_client_id.is_some()
                && credentials.opensky_client_secret.is_some()
            {
                120
            } else {
                900
            }
        }
        "satellites" => 21600,
        "releases" => 300,
        _ => 1,
    }
}

fn empty(id: &str) -> Snapshot {
    Snapshot {
        id: id.into(),
        source: "unavailable".into(),
        ..Snapshot::default()
    }
}

fn stable_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

fn non_empty_env(value: Option<&std::ffi::OsStr>) -> Option<&std::ffi::OsStr> {
    value.filter(|v| !v.is_empty())
}

fn cache_root_for(
    xdg_cache_home: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
    localappdata: Option<&std::ffi::OsStr>,
    temp: Option<&std::ffi::OsStr>,
    windows: bool,
) -> Option<PathBuf> {
    if let Some(root) = non_empty_env(xdg_cache_home) {
        return Some(PathBuf::from(root));
    }
    if windows {
        return non_empty_env(localappdata)
            .map(PathBuf::from)
            .or_else(|| non_empty_env(temp).map(PathBuf::from));
    }
    non_empty_env(home).map(|root| PathBuf::from(root).join(".cache"))
}

fn cache_dir() -> Option<PathBuf> {
    let xdg_cache_home = std::env::var_os("XDG_CACHE_HOME");
    let home = std::env::var_os("HOME");
    let localappdata = std::env::var_os("LOCALAPPDATA");
    let temp = std::env::var_os("TEMP");
    cache_root_for(
        xdg_cache_home.as_deref(),
        home.as_deref(),
        localappdata.as_deref(),
        temp.as_deref(),
        cfg!(windows),
    )
    .map(|root| root.join("cybercenter"))
}

fn is_cache_file(path: &std::path::Path) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    ext == "json" && stem.len() == 16 && stem.bytes().all(|b| b.is_ascii_hexdigit())
}

fn prune_cache(dir: &PathBuf) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = read
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if !is_cache_file(&path) {
                return None;
            }
            let m = e.metadata().ok()?;
            m.is_file().then_some((path, m.len(), m.modified().ok()?))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    files.sort_by_key(|(_, _, age)| *age);
    for (path, size, _) in files {
        if total <= CACHE_LIMIT {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

fn get(
    agent: &ureq::Agent,
    url: &str,
    limit: usize,
) -> Result<(String, Option<u64>, Option<u64>), FeedError> {
    let response = agent
        .get(url)
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|error| http_error(error, None))?;
    finish_response(response, limit)
}

fn post(
    agent: &ureq::Agent,
    url: &str,
    content_type: &str,
    body: impl ureq::AsSendBody,
    limit: usize,
) -> Result<(String, Option<u64>, Option<u64>), FeedError> {
    let response = agent
        .post(url)
        .header("Content-Type", content_type)
        .config()
        .http_status_as_error(false)
        .build()
        .send(body)
        .map_err(|error| http_error(error, None))?;
    finish_response(response, limit)
}

fn finish_response(
    mut response: ureq::http::Response<ureq::Body>,
    limit: usize,
) -> Result<(String, Option<u64>, Option<u64>), FeedError> {
    if response.status().is_client_error() || response.status().is_server_error() {
        return Err(response_error(&response));
    }
    let remaining = header_number(&response, "x-rate-limit-remaining");
    let retry = retry_after(&response);
    let body = response
        .body_mut()
        .with_config()
        .limit(limit as u64)
        .read_to_string()
        .map_err(|e| FeedError::new(e.to_string()))?;
    Ok((body, remaining, retry))
}

fn response_error(response: &ureq::http::Response<ureq::Body>) -> FeedError {
    http_error(
        ureq::Error::StatusCode(response.status().as_u16()),
        retry_after(response),
    )
}

fn retry_after(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    header_number(response, "retry-after")
        .or_else(|| header_number(response, "x-rate-limit-retry-after-seconds"))
        .or_else(|| retry_after_date(response))
}

fn retry_after_date(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    let value = response.headers().get("retry-after")?.to_str().ok()?;
    let date = sgp4::chrono::DateTime::parse_from_str(value, "%a, %d %b %Y %H:%M:%S GMT").ok()?;
    let delay = date.timestamp() - now() as i64;
    (delay > 0).then_some(delay as u64)
}

fn header_number(response: &ureq::http::Response<ureq::Body>, name: &str) -> Option<u64> {
    response.headers().get(name)?.to_str().ok()?.parse().ok()
}

fn http_error(error: ureq::Error, retry_after: Option<u64>) -> FeedError {
    match error {
        ureq::Error::StatusCode(429) => FeedError {
            message: "rate limit reached".into(),
            retry_after: Some(retry_after.unwrap_or(3600)),
        },
        ureq::Error::StatusCode(503) => FeedError {
            message: "HTTP status 503".into(),
            retry_after,
        },
        ureq::Error::StatusCode(401) => FeedError::new("authentication expired or rejected"),
        ureq::Error::StatusCode(code) => FeedError::new(format!("HTTP status {code}")),
        ureq::Error::Timeout(kind) => FeedError::new(format!("request timed out: {kind:?}")),
        ureq::Error::HostNotFound => FeedError::new("provider hostname not found"),
        ureq::Error::Tls(_) => FeedError::new("TLS connection failed"),
        _ => FeedError::new("network request failed"),
    }
}

fn snapshot(id: &str, source: &str, observed: u64) -> Snapshot {
    Snapshot {
        id: id.into(),
        source: source.into(),
        observed,
        fetched: now(),
        ..Snapshot::default()
    }
}

fn acquired(snapshot: Snapshot) -> Acquired {
    Acquired {
        snapshot,
        satellite_json: None,
        min_delay: None,
        retry_after: None,
    }
}

fn signature(config: &Config, probe: Option<&crate::probe::ProbeSpec>, id: &str) -> String {
    match id {
        "stocks" => format!("{:?}", config.symbols),
        "weather" => format!("{:?}", config.cities),
        "air" => format!(
            "{:?}",
            &config.cities[..config.cities.len().min(air::MAX_CITIES)]
        ),
        "coastal" => coastal::station(config).into(),
        "river" => river::station(config).into(),
        "wave" => wave::station(config).into(),
        "releases" => crate::config::release_repositories(&config.release_repos).join(","),
        "service-status" => {
            let ids = crate::config::status_targets(&config.status_services);
            if ids == crate::model::ServiceId::DEFAULT {
                String::new() // Preserve the original key and cached default reports.
            } else {
                ids.iter().map(|id| id.key()).collect::<Vec<_>>().join(",")
            }
        }
        "satellites" => format!("{:?}", config.satellites),
        "probe" => {
            let mut identity = probe.cloned().unwrap_or_default();
            identity.refresh_secs = 0;
            format!("{identity:?}")
        }
        _ => String::new(),
    }
}

fn interpolate_into(
    output: &mut Vec<crate::model::Point>,
    current: &[crate::model::Point],
    next: &[crate::model::Point],
    fraction: f64,
) {
    output.truncate(current.len());
    output.extend_from_slice(&current[output.len()..]);
    for (i, (dest, point)) in output.iter_mut().zip(current).enumerate() {
        if dest.label != point.label {
            dest.label.clone_from(&point.label);
        }
        sync_arc(&mut dest.orbit, &point.orbit);
        sync_arc(&mut dest.aircraft, &point.aircraft);
        dest.lat = point.lat;
        dest.lon = point.lon;
        dest.value = point.value;
        if let Some(later) = next.get(i).filter(|q| q.label == point.label) {
            let delta_lon = (later.lon - point.lon + 180.0).rem_euclid(360.0) - 180.0;
            dest.lat += (later.lat - point.lat) * fraction;
            dest.lon = (point.lon + delta_lon * fraction + 180.0).rem_euclid(360.0) - 180.0;
            dest.value += (later.value - point.value) * fraction;
        }
    }
}

fn sync_arc<T>(dest: &mut Option<std::sync::Arc<T>>, source: &Option<std::sync::Arc<T>>) {
    match (dest.as_ref(), source.as_ref()) {
        (None, None) => {}
        (Some(a), Some(b)) if std::sync::Arc::ptr_eq(a, b) => {}
        _ => dest.clone_from(source),
    }
}

#[cfg(test)]
fn interpolate(
    current: &[crate::model::Point],
    next: &[crate::model::Point],
    fraction: f64,
) -> Vec<crate::model::Point> {
    current
        .iter()
        .enumerate()
        .map(|(index, point)| {
            let Some(later) = next.get(index).filter(|item| item.label == point.label) else {
                return point.clone();
            };
            let delta_lon = (later.lon - point.lon + 180.0).rem_euclid(360.0) - 180.0;
            let mut point = point.clone();
            point.lat += (later.lat - point.lat) * fraction;
            point.lon = (point.lon + delta_lon * fraction + 180.0).rem_euclid(360.0) - 180.0;
            point.value += (later.value - point.value) * fraction;
            point
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn status_decks_keep_default_cache_key_and_separate_custom_sets() {
        let mut config = crate::config::Config::default();
        assert_eq!(signature(&config, None, "service-status"), "");
        config.status_services = vec![
            "GitHub".into(),
            "cloudflare".into(),
            "npm".into(),
            "Docker".into(),
            "openai".into(),
        ];
        assert_eq!(signature(&config, None, "service-status"), "");
        config.status_services = vec!["openai".into(), "DOCKER".into(), "docker".into()];
        assert_eq!(signature(&config, None, "service-status"), "openai,docker");
    }

    use super::*;
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    fn sample_point(label: &str, lon: f64) -> crate::model::Point {
        crate::model::Point {
            lat: 20.0,
            lon,
            label: label.into(),
            value: 400.0,
            orbit: Some(Arc::new(crate::model::Orbit {
                norad: 90000,
                normal: [0.0, 0.0, 1.0],
                eccentricity: [0.0, 0.0, 0.0],
                semilatus_km: 6800.0,
                period_min: 96.0,
            })),
            aircraft: None,
        }
    }

    #[test]
    fn interpolation_reuses_storage_without_mixing_labels_or_metadata() {
        let mut current = vec![sample_point("ALPHA", 179.8), sample_point("BETA", 45.0)];
        let mut next = vec![sample_point("ALPHA", -179.8), sample_point("SWAPPED", 63.0)];
        next[0].lat = 30.0;
        next[0].value = 410.0;
        let mut actual = Vec::new();
        for fraction in [0.25, 0.5, 0.9] {
            interpolate_into(&mut actual, &current, &next, fraction);
            let original = interpolate(&current, &next, fraction);
            assert_eq!(
                serde_json::to_vec(&actual).unwrap(),
                serde_json::to_vec(&original).unwrap()
            );
        }
        let buf = actual.as_ptr();
        let label = actual[0].label.as_ptr();
        interpolate_into(&mut actual, &current, &next, 0.75);
        assert_eq!(buf, actual.as_ptr());
        assert_eq!(label, actual[0].label.as_ptr());
        assert!(actual[0].lon < -179.0);
        assert_eq!(actual[1].lon, 45.0);

        current.swap(0, 1);
        current[1].orbit = None;
        current[0].aircraft = Some(Arc::new(crate::model::Aircraft::default()));
        next.truncate(1);
        interpolate_into(&mut actual, &current, &next, 0.5);
        assert!(actual[1].orbit.is_none());
        assert!(Arc::ptr_eq(
            actual[0].aircraft.as_ref().unwrap(),
            current[0].aircraft.as_ref().unwrap()
        ));
        assert_eq!(
            serde_json::to_vec(&actual).unwrap(),
            serde_json::to_vec(&interpolate(&current, &next, 0.5)).unwrap()
        );
        interpolate_into(&mut actual, &current[..1], &[], 0.5);
        assert_eq!(actual.len(), 1);
        interpolate_into(&mut actual, &[], &[], 0.5);
        assert!(actual.is_empty());
    }

    #[test]
    #[ignore = "performance measurement"]
    fn compare_fresh_and_reused_interpolation_buffers() {
        let current: Vec<_> = (0..300)
            .map(|i| sample_point(&format!("ORBIT-{i:04}"), 100.0 + i as f64 * 0.1))
            .collect();
        let mut next = current.clone();
        for point in &mut next {
            point.lon += 0.02;
        }
        let mut output = Vec::with_capacity(current.len());
        let run = |reused: bool, output: &mut Vec<_>| {
            let start = Instant::now();
            for i in 0..5_000 {
                let fraction = (i % 100) as f64 / 100.0;
                if reused {
                    interpolate_into(output, &current, &next, fraction);
                    std::hint::black_box(&*output);
                } else {
                    std::hint::black_box(interpolate(&current, &next, fraction));
                }
            }
            start.elapsed().as_nanos() / 5_000
        };
        interpolate_into(&mut output, &current, &next, 0.5);
        for reused in [false, true, true, false, false, true] {
            println!("reused={reused} {} ns/poll", run(reused, &mut output));
        }
    }

    #[test]
    fn worker_result_updates_only_its_entry_and_shares_with_identical_widgets() {
        let config = Config::default();
        let first = Widget::new(Kind::WaveWatch, &config);
        let mut twin = first.clone();
        twin.id = crate::config::new_id();
        let mut other = Widget::new(Kind::WaveWatch, &config);
        other.wave_station = Some("44013".into());
        let flights = Widget::new(Kind::Flights, &config);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.mode = Mode::Live;
        let credentials = Credentials::default();
        let expected = [format!("{}:wave", first.id), format!("{}:wave", twin.id)];
        let wanted = [first, twin, other, flights];
        feeds.configure(&wanted, &credentials);
        assert_eq!(feeds.entries.len(), 3);
        for entry in feeds.entries.values_mut() {
            entry.snapshot = Some(snapshot(entry.provider, "cached", 10));
        }
        assert_eq!(feeds.poll_updates().len(), 4);
        let key = feeds.bindings[0].key.clone();
        let entry = feeds.entries.get_mut(&key).unwrap();
        entry.pending = true;
        entry.pending_ticket = 91;
        feeds.apply(ResultItem {
            key: key.clone(),
            ticket: 90,
            outcome: Some(Err(FeedError::new("obsolete"))),
        });
        assert!(feeds.poll_updates().is_empty());
        feeds.apply(ResultItem {
            key: key.clone(),
            ticket: 91,
            outcome: Some(Ok(acquired(snapshot("wave", "fresh", 20)))),
        });
        let output = feeds.poll_updates();
        assert_eq!(
            output.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
            expected
        );
        assert!(output.iter().all(|s| s.observed == 20));
        assert!(feeds.poll_updates().is_empty());
        let entry = feeds.entries.get_mut(&key).unwrap();
        entry.pending = true;
        entry.pending_ticket = 92;
        feeds.apply(ResultItem {
            key,
            ticket: 92,
            outcome: Some(Err(FeedError::new("offline"))),
        });
        let output = feeds.poll_updates();
        assert_eq!(
            output.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
            expected
        );
        assert!(
            output
                .iter()
                .all(|s| s.observed == 20 && s.error.as_deref() == Some("offline"))
        );
        assert_eq!(feeds.poll().len(), 4);
        assert!(feeds.poll_updates().is_empty());
    }

    #[test]
    #[ignore = "manual measurement of worker-result publication"]
    fn compare_full_and_changed_entry_publication() {
        use std::hint::black_box;
        let config = Config::default();
        let widgets = [
            Widget::new(Kind::Flights, &config),
            Widget::new(Kind::Weather, &config),
        ];
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(&widgets, &Credentials::default());
        for entry in feeds.entries.values_mut() {
            let mut saved = snapshot(entry.provider, "synthetic", 42);
            if entry.provider == "flights" {
                saved.points = (0..4_000)
                    .map(|i| Point {
                        label: format!("FIXTURE-{i:04}"),
                        value: f64::from(i),
                        ..Point::default()
                    })
                    .collect();
            }
            entry.snapshot = Some(saved);
        }
        let key = feeds
            .bindings
            .iter()
            .find(|b| b.provider == "weather")
            .unwrap()
            .key
            .clone();
        feeds.dirty_entries.insert(key);
        for all in [true, false, false, true, true, false] {
            let start = Instant::now();
            for _ in 0..1_000 {
                black_box(feeds.bound_snapshots(black_box(all), false));
            }
            println!(
                "all={all} {} ns/publication",
                start.elapsed().as_nanos() / 1_000
            );
        }
    }

    pub(super) fn accept_deadline(server: TcpListener) -> Option<TcpStream> {
        server.set_nonblocking(true).ok()?;
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match server.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    return Some(stream);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(_) => return None,
            }
        }
        None
    }

    fn limited(seconds: u64) -> FeedError {
        FeedError {
            message: "rate limit reached".into(),
            retry_after: Some(seconds),
        }
    }

    #[test]
    fn paired_products_do_not_send_another_request_after_throttling() {
        let err = fetch_pair::<(), ()>(
            || Err(limited(125)),
            || panic!("must not ask the same origin again"),
        );
        assert_eq!(err.err().unwrap().retry_after, Some(125));
        let partial = fetch_pair(|| Ok(7), || Err::<(), _>(limited(250))).unwrap();
        assert_eq!(partial.left, Some(7));
        assert_eq!(partial.right, None);
        assert_eq!(partial.retry_after, Some(250));
        let err = fetch_pair::<(), ()>(|| Err(FeedError::new("bad payload")), || Err(limited(80)));
        assert_eq!(err.err().unwrap().retry_after, Some(80));
    }

    #[test]
    fn partial_success_preserves_data_and_defers_other_gauges_on_the_origin() {
        let (config, first) = configured(Kind::RiverGauge);
        let mut second = Widget::new(Kind::RiverGauge, &config);
        second.river_station = Some("01491000".into());
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(&[first, second], &Credentials::default());
        let key = feeds.bindings[0].key.clone();
        let later_key = feeds.bindings[1].key.clone();
        for key in [&key, &later_key] {
            feeds.entries.get_mut(key).unwrap().pending = true;
        }
        let start = now();
        let acquired = acquired(snapshot("river", "test", 20)).respecting_retry_after(Some(2400));
        feeds.apply(ResultItem {
            key: key.clone(),
            ticket: 0,
            outcome: Some(Ok(acquired)),
        });
        let deadline = feeds.provider_next["river"];
        assert!(deadline >= start + 2400);
        assert!(feeds.entries[&key].next_request >= deadline);
        let late = super::acquired(snapshot("river", "already in flight", 21));
        feeds.apply(ResultItem {
            key: later_key.clone(),
            ticket: 0,
            outcome: Some(Ok(late)),
        });
        assert_eq!(feeds.provider_next["river"], deadline);
        let entry = &feeds.entries[&later_key];
        assert!(!feeds.is_due(entry, deadline - 1));
        assert_eq!(feeds.entries[&key].snapshot.as_ref().unwrap().observed, 20);
    }

    #[test]
    fn bounded_local_response() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let Some(mut stream) = accept_deadline(server) else {
                return;
            };
            let mut request = [0; 512];
            let _ = stream.read(&mut request);
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n1234567890123456").unwrap();
            let _ = stream.flush();
            let _ = stream.shutdown(Shutdown::Write);
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        assert!(get(&agent, &format!("http://{addr}"), 4).is_err());
        handle.join().unwrap();
    }

    #[test]
    fn local_timeout() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let Some(mut stream) = accept_deadline(server) else {
                return;
            };
            let mut request = [0; 512];
            let _ = stream.read(&mut request);
            thread::sleep(Duration::from_millis(200));
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK");
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_millis(50)))
            .build()
            .into();
        assert!(get(&agent, &format!("http://{addr}"), 16).is_err());
        handle.join().unwrap();
    }

    #[test]
    fn local_auth_and_rate_limit() {
        for (status, expected) in [
            (401, "authentication"),
            (429, "rate limit"),
            (503, "HTTP status 503"),
        ] {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = server.local_addr().unwrap();
            let handle = thread::spawn(move || {
                let Some(mut stream) = accept_deadline(server) else {
                    return;
                };
                let mut request = [0; 512];
                let _ = stream.read(&mut request);
                let response = format!(
                    "HTTP/1.1 {status} Error\r\nContent-Length: 0\r\nRetry-After: 17\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(response.as_bytes()).unwrap();
                let _ = stream.flush();
                let _ = stream.shutdown(Shutdown::Write);
            });
            let error = get(&ureq::agent(), &format!("http://{addr}"), 16).unwrap_err();
            assert!(error.message.contains(expected));
            if matches!(status, 429 | 503) {
                assert_eq!(error.retry_after, Some(17));
            }
            handle.join().unwrap();
        }
    }

    fn configured(kind: Kind) -> (Config, Widget) {
        let config = Config::default();
        let widget = Widget::new(kind, &config);
        (config, widget)
    }

    #[test]
    fn editing_only_refresh_retimes_the_same_live_snapshot() {
        let (config, mut widget) = configured(Kind::Stocks);
        widget.refresh.stocks = 150;
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        let credentials = Credentials::default();
        feeds.configure(std::slice::from_ref(&widget), &credentials);
        let key = feeds.bindings[0].key.clone();
        let entry = feeds.entries.get_mut(&key).unwrap();
        entry.snapshot = Some(snapshot("stocks", "fixture", 42));
        entry.set_timing(1000, 0);
        assert_eq!(entry.next_request, 1150);

        widget.refresh.stocks = 1; // The provider minimum still applies.
        feeds.configure(std::slice::from_ref(&widget), &credentials);
        let entry = &feeds.entries[&key];
        assert_eq!(feeds.entries.len(), 1);
        assert_eq!(entry.interval, 30);
        assert_eq!(entry.next_request, 1030);
        assert_eq!(entry.snapshot.as_ref().unwrap().observed, 42);
        assert!(!feeds.is_due(entry, 1029));
        assert!(feeds.is_due(entry, 1030));

        widget.refresh.stocks = 600;
        feeds.configure(&[widget], &credentials);
        assert_eq!(feeds.entries[&key].next_request, 1600);
    }

    #[test]
    fn shared_feeds_follow_fastest_visible_interval_without_new_cache_keys() {
        let (config, mut slow) = configured(Kind::Stocks);
        slow.refresh.stocks = 200;
        let mut fast = Widget::new(Kind::Stocks, &config);
        fast.refresh.stocks = 45;
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        let credentials = Credentials::default();
        feeds.configure(&[slow.clone(), fast], &credentials);
        assert_eq!(feeds.entries.len(), 1);
        let key = feeds.bindings[0].key.clone();
        let entry = feeds.entries.get_mut(&key).unwrap();
        assert_eq!(entry.interval, 45);
        entry.set_timing(1000, 0);
        assert_eq!(entry.next_request, 1045);
        feeds.configure(&[slow], &credentials);
        let entry = &feeds.entries[&key];
        assert_eq!(entry.interval, 200);
        assert_eq!(entry.next_request, 1200);
    }

    #[test]
    fn quicker_refresh_respects_entry_and_provider_retry_deadlines() {
        let (config, mut widget) = configured(Kind::Stocks);
        widget.refresh.stocks = 300;
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        let credentials = Credentials::default();
        feeds.configure(std::slice::from_ref(&widget), &credentials);
        let key = feeds.bindings[0].key.clone();
        feeds.entries.get_mut(&key).unwrap().set_timing(1000, 1250);
        feeds.provider_next.insert("stocks", 1300);

        widget.refresh.stocks = 30;
        feeds.configure(&[widget], &credentials);
        let entry = &feeds.entries[&key];
        assert_eq!(entry.next_request, 1250);
        assert!(!feeds.is_due(entry, 1249));
        assert!(!feeds.is_due(entry, 1299));
        assert!(feeds.is_due(entry, 1300));
    }

    #[test]
    fn finishing_probe_request_uses_cadence_changed_while_in_flight() {
        let (config, mut widget) = configured(Kind::Probe);
        let spec = widget.probe.get_or_insert_with(Default::default);
        spec.url = "https://example.com/measurements".into();
        spec.refresh_secs = 120;
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        let credentials = Credentials::default();
        feeds.configure(std::slice::from_ref(&widget), &credentials);
        let key = feeds.bindings[0].key.clone();
        let entry = feeds.entries.get_mut(&key).unwrap();
        entry.pending = true;
        entry.pending_ticket = 1;

        widget.probe.as_mut().unwrap().refresh_secs = 25;
        feeds.configure(&[widget], &credentials);
        assert_eq!(feeds.bindings[0].key, key);
        assert!(feeds.entries[&key].pending);
        feeds.apply(ResultItem {
            key: key.clone(),
            ticket: 1,
            outcome: Some(Ok(acquired(snapshot("probe", "fixture", 20)))),
        });
        let entry = &feeds.entries[&key];
        assert_eq!(entry.interval, 25);
        assert_eq!(entry.next_request, entry.timing.anchor.unwrap() + 25);
    }

    #[test]
    fn old_disk_deadline_stays_intact_until_a_new_anchor_is_known() {
        let legacy: DiskEntry = serde_json::from_str(
            r#"{"snapshot":null,"next_request":1800,"satellite_json":null,"signature":""}"#,
        )
        .unwrap();
        assert!(legacy.timing.anchor.is_none());
        let (config, mut widget) = configured(Kind::Stocks);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        let credentials = Credentials::default();
        feeds.configure(std::slice::from_ref(&widget), &credentials);
        let key = feeds.bindings[0].key.clone();
        let entry = feeds.entries.get_mut(&key).unwrap();
        entry.next_request = legacy.next_request;
        entry.timing = legacy.timing;
        widget.refresh.stocks = 300;
        feeds.configure(&[widget], &credentials);
        assert_eq!(feeds.entries[&key].next_request, 1800);
    }

    fn with_stock_cache(test: impl FnOnce(&mut FeedManager, &str, &std::path::Path)) {
        let (config, widget) = configured(Kind::Stocks);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(&[widget], &Credentials::default());
        let key = feeds.bindings[0].key.clone();
        let dir = std::env::temp_dir().join(format!(
            "cybercenter-cache-{}-{:?}",
            std::process::id(),
            thread::current().id()
        ));
        fs::create_dir(&dir).unwrap();
        feeds.cache_dir = Some(dir.clone());
        test(&mut feeds, &key, &dir);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn queue_fetch_skips_cache_write_for_existing_snapshot() {
        with_stock_cache(|feeds, key, dir| {
            let (tx, rx) = mpsc::sync_channel(1);
            feeds.tx = Some(tx);
            feeds.entries.get_mut(key).unwrap().snapshot = Some(snapshot("stocks", "test", 42));
            feeds.queue_fetch(key, 100);
            assert_eq!(rx.try_recv().unwrap().key, key);
            assert_eq!(feeds.cache_writes, 0);
            assert!(fs::read_dir(dir).unwrap().next().is_none());
        });
    }

    #[test]
    fn cache_prunes_on_first_write_then_every_eight_writes() {
        with_stock_cache(|feeds, key, dir| {
            let stale = dir.join("0000000000000000.json");
            for write in 1..=17 {
                if !stale.exists() {
                    fs::File::create(&stale)
                        .unwrap()
                        .set_len(CACHE_LIMIT + 1)
                        .unwrap();
                }
                feeds.save_cache(key);
                assert_eq!(stale.exists(), !matches!(write, 1 | 9 | 17));
            }
        });
    }

    #[test]
    fn oversized_cache_write_removes_temp_and_preserves_last_entry() {
        with_stock_cache(|feeds, key, dir| {
            feeds.save_cache(key);
            let target = dir.join(format!("{:016x}.json", stable_hash(key)));
            let previous = fs::read(&target).unwrap();
            feeds.entries.get_mut(key).unwrap().snapshot = Some(Snapshot {
                source: "x".repeat(CACHE_ENTRY_LIMIT as usize),
                ..Snapshot::default()
            });
            feeds.save_cache(key);
            assert!(!target.with_extension("tmp").exists());
            assert_eq!(fs::read(target).unwrap(), previous);
            assert_eq!(feeds.cache_writes, 1);
        });
    }

    #[test]
    fn streamed_cache_matches_legacy_fields_and_respects_limit() {
        let (config, widget) = configured(Kind::Stocks);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(&[widget], &Credentials::default());
        let entry = feeds.entries.get_mut(&feeds.bindings[0].key).unwrap();
        entry.snapshot = Some(snapshot("stocks", "test", 45));
        entry.satellite_json = Some(r#"[{"id":"x"}]"#.into());
        entry.set_timing(120, 200);
        let old = DiskEntry {
            snapshot: entry.snapshot.clone(),
            next_request: entry.next_request,
            timing: entry.timing,
            satellite_json: entry.satellite_json.clone(),
            signature: entry.signature.clone(),
        };
        let mut bytes = Vec::new();
        write_cache(&mut bytes, entry).unwrap();
        assert_eq!(bytes, serde_json::to_vec(&old).unwrap());
        let mut capped = BoundedWriter {
            inner: Vec::new(),
            remaining: 3,
        };
        capped.write_all(b"abc").unwrap();
        assert!(capped.write_all(b"d").is_err());
        assert_eq!(capped.inner, b"abc");
    }

    #[test]
    fn disk_timing_roundtrips_to_reapply_current_interval() {
        let old: DiskEntry = serde_json::from_str(
            r#"{"snapshot":null,"next_request":1800,"timing":{"anchor":1000,"not_before":1400},"satellite_json":null,"signature":""}"#,
        ).unwrap();
        let wire = serde_json::to_string(&old).unwrap();
        let decoded: DiskEntry = serde_json::from_str(&wire).unwrap();
        let (config, widget) = configured(Kind::Stocks);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(&[widget], &Credentials::default());
        let key = feeds.bindings[0].key.clone();
        let entry = feeds.entries.get_mut(&key).unwrap();
        entry.next_request = decoded.next_request;
        entry.timing = decoded.timing;
        entry.recalculate_due();
        assert_eq!(entry.next_request, 1400);
    }

    #[test]
    fn identical_instances_share_entry_and_keep_distinct_ids() {
        let (config, first) = configured(Kind::Stocks);
        let mut second = first.clone();
        second.id = crate::config::new_id();
        let mut feeds = FeedManager::new(&config, Mode::Default);
        feeds.configure(&[first.clone(), second.clone()], &Credentials::default());
        assert_eq!(feeds.entries.len(), 1);
        let key = feeds.bindings[0].key.clone();
        feeds.entries.get_mut(&key).unwrap().snapshot = Some(snapshot("stocks", "quote", 42));
        feeds.tx = None;
        let snapshots = feeds.poll();
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots[0].id, format!("{}:stocks", first.id));
        assert_eq!(snapshots[1].id, format!("{}:stocks", second.id));
    }

    #[test]
    fn update_poll_publishes_static_feeds_once_and_forwards_worker_changes() {
        let (config, first) = configured(Kind::Weather);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.mode = Mode::Live; // Simulated feed results: no workers or disk cache.
        feeds.configure(std::slice::from_ref(&first), &Credentials::default());
        let key = feeds.bindings[0].key.clone();
        feeds.entries.get_mut(&key).unwrap().snapshot = Some(snapshot("weather", "cache", 40));
        let first_id = format!("{}:weather", first.id);
        assert_eq!(feeds.poll_updates()[0].id, first_id);
        assert!(feeds.poll_updates().is_empty());
        assert_eq!(feeds.poll()[0].observed, 40); // Full recovery after a caller redraw/reset.

        let entry = feeds.entries.get_mut(&key).unwrap();
        entry.pending = true;
        entry.pending_ticket = 1;
        feeds.apply(ResultItem {
            key: key.clone(),
            ticket: 1,
            outcome: Some(Err(FeedError::new("offline"))),
        });
        let failed = feeds.poll_updates();
        assert_eq!(failed[0].observed, 40);
        assert_eq!(failed[0].error.as_deref(), Some("offline"));
        assert!(feeds.poll_updates().is_empty());

        let entry = feeds.entries.get_mut(&key).unwrap();
        entry.pending = true;
        entry.pending_ticket = 2;
        feeds.apply(ResultItem {
            key,
            ticket: 2,
            outcome: Some(Ok(acquired(snapshot("weather", "live", 42)))),
        });
        let recovered = feeds.poll_updates();
        assert_eq!(recovered[0].observed, 42);
        assert_eq!(recovered[0].error, None);
        assert!(feeds.poll_updates().is_empty());

        let mut replacement = first;
        replacement.id = crate::config::new_id();
        let replacement_id = format!("{}:weather", replacement.id);
        feeds.configure(&[replacement], &Credentials::default());
        assert_eq!(feeds.poll_updates()[0].id, replacement_id);
        assert!(feeds.poll_updates().is_empty());
    }

    #[test]
    fn idle_publication_does_not_suppress_due_requests() {
        let (config, widget) = configured(Kind::Coastal);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.mode = Mode::Live;
        let (tx, rx) = mpsc::sync_channel(2);
        feeds.tx = Some(tx);
        feeds.configure(&[widget], &Credentials::default());
        let key = feeds.bindings[0].key.clone();
        feeds.entries.get_mut(&key).unwrap().next_request = u64::MAX;
        assert!(feeds.poll_updates().is_empty());
        assert!(rx.try_recv().is_err());

        feeds.entries.get_mut(&key).unwrap().next_request = 0;
        assert!(feeds.poll_updates().is_empty());
        let job = rx.try_recv().expect("due request");
        assert_eq!(job.key, key);
        assert_eq!(job.provider, "coastal");
        assert!(feeds.poll_updates().is_empty());
        assert!(rx.try_recv().is_err()); // The same pending job is not queued twice.
    }

    #[test]
    fn update_poll_keeps_satellites_animating_without_republishing_weather() {
        let (config, weather) = configured(Kind::Weather);
        let sats = Widget::new(Kind::Satellites, &config);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.mode = Mode::Live;
        feeds.configure(&[weather, sats.clone()], &Credentials::default());
        for entry in feeds.entries.values_mut() {
            entry.snapshot = Some(snapshot(entry.provider, "fixture", 42));
            if entry.provider == "satellites" {
                entry.satellite_orbits =
                    satellites::prepare_json(satellites::TEST_OMM, &[]).unwrap();
                // Hold real fixture points stable for this clock second to avoid a moving epoch.
                let p = crate::model::Point {
                    lat: 10.0,
                    label: "ISS".into(),
                    ..Default::default()
                };
                entry.satellite_window.current = vec![p.clone()];
                entry.satellite_window.next = vec![p];
                entry.satellite_window.second = Some(now());
            }
        }
        assert_eq!(feeds.poll().len(), 2);
        let updates = feeds.poll_updates();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].id, format!("{}:satellites", sats.id));
    }

    #[test]
    #[ignore = "manual offline steady-state feed publication microbenchmark"]
    fn compare_full_and_incremental_feed_poll() {
        use std::hint::black_box;
        const N: usize = 20_000;
        let config = Config::default();
        let widgets: Vec<_> = [Kind::Weather, Kind::Solar, Kind::Coastal, Kind::Stocks]
            .into_iter()
            .cycle()
            .take(16)
            .map(|kind| Widget::new(kind, &config))
            .collect();
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.mode = Mode::Live;
        let (tx, _rx) = mpsc::sync_channel(1);
        feeds.tx = Some(tx);
        feeds.configure(&widgets, &Credentials::default());
        for entry in feeds.entries.values_mut() {
            let mut fixture = snapshot(entry.provider, "benchmark", 42);
            fixture.lines = vec!["live reading".into(); 8];
            fixture.histories.insert("history".into(), vec![1.0; 240]);
            entry.snapshot = Some(fixture);
            entry.next_request = u64::MAX;
        }
        for poll in [FeedManager::poll, FeedManager::poll_updates] {
            let start = Instant::now();
            let mut count = 0;
            for _ in 0..N {
                count += black_box(poll(&mut feeds)).len();
            }
            println!(
                "{count} snapshots / {N} ticks, {:.2} us/tick",
                start.elapsed().as_secs_f64() * 1e6 / N as f64
            );
        }
    }

    #[test]
    fn changed_configuration_isolates_history() {
        let (config, first) = configured(Kind::Stocks);
        let mut second = first.clone();
        second.id = crate::config::new_id();
        second.symbols = vec!["AMD".into()];
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(&[first, second], &Credentials::default());
        assert_eq!(feeds.entries.len(), 2);
        assert_ne!(feeds.bindings[0].key, feeds.bindings[1].key);
    }

    #[test]
    fn adjacent_seconds_reuse_only_the_precomputed_endpoint() {
        let mut w = SatelliteWindow::default();
        let mut calls = Vec::new();
        let mut at = |t: u64| {
            calls.push(t);
            vec![Point {
                lat: t as f64,
                ..Point::default()
            }]
        };
        w.advance(100, &mut at);
        w.advance(100, &mut at);
        w.advance(101, &mut at);
        assert_eq!(w.current[0].lat, 101.0);
        assert_eq!(w.next[0].lat, 102.0);
        w.advance(103, &mut at); // Clock skipped the precomputed second.
        w.advance(102, &mut at); // Clock rolled back.
        w.invalidate(); // New elements arrived at the same wall-clock second.
        w.advance(102, &mut at);
        assert_eq!(calls, [100, 101, 102, 103, 104, 102, 103, 102, 103]);
    }

    #[test]
    fn reused_live_positions_match_full_propagation_bit_for_bit() {
        let elements = satellites::elements(satellites::TEST_OMM).unwrap();
        let at = |t| satellites::element_positions(&elements, t, &[]).unwrap();
        let mut w = SatelliteWindow::default();
        let start = 1_594_516_747;
        for t in [start, start, start + 1, start + 4, start + 2, start + 3] {
            w.advance(t, at);
            let expected = at(t);
            let expected_next = at(t + 1);
            assert!(!expected.is_empty());
            for fraction in [0.0, 0.21, 0.93] {
                assert_eq!(
                    serde_json::to_vec(&interpolate(&w.current, &w.next, fraction)).unwrap(),
                    serde_json::to_vec(&interpolate(&expected, &expected_next, fraction)).unwrap(),
                );
            }
        }
    }

    #[test]
    fn visible_satellite_keys_deduplicate_and_rebuild_on_configuration() {
        let (config, one) = configured(Kind::Satellites);
        let globe = Widget::new(Kind::Globe, &config);
        let mut filtered = Widget::new(Kind::Satellites, &config);
        filtered.satellites = vec!["ISS".into()];
        let weather = Widget::new(Kind::Weather, &config);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(&[one, globe, filtered], &Credentials::default());
        assert_eq!(feeds.satellite_keys.len(), 2);
        assert_ne!(feeds.satellite_keys[0], feeds.satellite_keys[1]);
        feeds.configure(&[weather], &Credentials::default());
        assert!(feeds.satellite_keys.is_empty());
    }

    #[test]
    #[ignore = "manual SGP4 refresh benchmark, no network or terminal"]
    fn compare_full_and_rolling_satellite_propagation() {
        use std::hint::black_box;
        let one = satellites::elements(satellites::TEST_OMM)
            .unwrap()
            .remove(0);
        let elements: Vec<_> = (0..128)
            .map(|i| {
                let mut element = one.clone();
                element.norad_id += i;
                element
            })
            .collect();
        let at = |t| satellites::element_positions(&elements, t, &[]).unwrap();
        const TICKS: u64 = 180;
        let start = 1_594_516_747;
        for round in 0..6 {
            let order = if round % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            };
            for reuse in order {
                let mut w = SatelliteWindow::default();
                w.advance(start, at);
                let began = Instant::now();
                let mut updates = 0;
                for t in start + 1..=start + TICKS {
                    if !reuse {
                        w.invalidate();
                    }
                    w.advance(t, |second| {
                        updates += 1;
                        black_box(at(second))
                    });
                    black_box((&w.current, &w.next));
                }
                println!(
                    "{} {} propagations / {TICKS} ticks: {:.2} us/tick",
                    if reuse { "rolling" } else { "full" },
                    updates,
                    began.elapsed().as_secs_f64() * 1e6 / TICKS as f64
                );
                assert_eq!(updates, if reuse { TICKS } else { 2 * TICKS });
            }
        }
    }

    #[test]
    fn satellite_result_also_publishes_an_empty_sibling_selection() {
        let (config, first) = configured(Kind::Satellites);
        let mut empty = Widget::new(Kind::Satellites, &config);
        empty.satellites = vec!["NO_MATCH_IN_TEST_OMM".into()];
        let weather = Widget::new(Kind::Weather, &config);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.mode = Mode::Live;
        let first_id = format!("{}:satellites", first.id);
        let empty_id = format!("{}:satellites", empty.id);
        feeds.configure(&[first, empty, weather], &Credentials::default());
        for entry in feeds.entries.values_mut() {
            entry.snapshot = Some(snapshot(entry.provider, "prior", 10));
        }
        assert_eq!(feeds.poll().len(), 3);
        let key = feeds.bindings[0].key.clone();
        let entry = feeds.entries.get_mut(&key).unwrap();
        entry.pending = true;
        entry.pending_ticket = 7;
        let mut data = acquired(snapshot("satellites", "new", 20));
        data.satellite_json = Some(satellites::TEST_OMM.into());
        feeds.apply(ResultItem {
            key,
            ticket: 7,
            outcome: Some(Ok(data)),
        });
        let published = feeds.poll_updates();
        assert_eq!(published.len(), 2);
        assert_eq!(published[0].id, first_id);
        assert_eq!(published[1].id, empty_id);
        assert!(published[1].points.is_empty());
        assert_eq!(published[1].observed, 20);
        assert_eq!(
            feeds
                .poll_updates()
                .iter()
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>(),
            [first_id.as_str()]
        );
    }

    #[test]
    fn satellite_selection_reuses_cached_upstream_response() {
        let (config, first) = configured(Kind::Satellites);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(std::slice::from_ref(&first), &Credentials::default());
        let first_key = feeds.bindings[0].key.clone();
        let entry = feeds.entries.get_mut(&first_key).unwrap();
        entry.satellite_json = Some("[]".into());
        entry.snapshot = Some(snapshot("satellites", "CelesTrak", 42));
        entry.next_request = 123;
        let fetched = entry.snapshot.as_ref().unwrap().fetched;
        let mut second = first;
        second.id = crate::config::new_id();
        second.satellites = vec!["ISS".into()];
        second.refresh.satellites = 43200;
        feeds.configure(&[second], &Credentials::default());
        let second_key = feeds.bindings[0].key.clone();
        assert_ne!(first_key, second_key);
        assert_eq!(
            feeds.entries[&second_key]
                .snapshot
                .as_ref()
                .unwrap()
                .observed,
            42
        );
        assert_eq!(feeds.entries[&second_key].next_request, fetched + 43200);
        assert_eq!(feeds.entries[&first_key].next_request, 123);
    }

    #[test]
    fn old_configuration_result_cannot_replace_edited_feed() {
        let (config, mut widget) = configured(Kind::Weather);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(std::slice::from_ref(&widget), &Credentials::default());
        let old_key = feeds.bindings[0].key.clone();
        feeds.entries.get_mut(&old_key).unwrap().pending = true;
        widget.cities[0].name = "New name".into();
        feeds.configure(&[widget], &Credentials::default());
        feeds.apply(ResultItem {
            key: old_key.clone(),
            ticket: 0,
            outcome: Some(Ok(acquired(snapshot("weather", "late", 100)))),
        });
        let new_key = feeds.bindings[0].key.clone();
        assert_ne!(old_key, new_key);
        assert!(feeds.entries[&new_key].snapshot.is_none());
        assert_eq!(
            feeds.entries[&old_key].snapshot.as_ref().unwrap().observed,
            100
        );
    }

    #[test]
    fn older_ticket_cannot_replace_new_request() {
        let (config, widget) = configured(Kind::Stocks);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(&[widget], &Credentials::default());
        let key = feeds.bindings[0].key.clone();
        let entry = feeds.entries.get_mut(&key).unwrap();
        entry.pending = true;
        entry.pending_ticket = 2;
        feeds.apply(ResultItem {
            key: key.clone(),
            ticket: 1,
            outcome: Some(Ok(acquired(snapshot("stocks", "old", 100)))),
        });
        assert!(feeds.entries[&key].snapshot.is_none());
        assert!(feeds.entries[&key].pending);
    }

    #[test]
    fn credential_change_discards_authenticated_caches() {
        let (config, widget) = configured(Kind::Stocks);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(std::slice::from_ref(&widget), &Credentials::default());
        let key = feeds.bindings[0].key.clone();
        feeds.entries.get_mut(&key).unwrap().snapshot = Some(snapshot("stocks", "quote", 1));
        let credentials = Credentials {
            finnhub_token: Some("new".into()),
            ..Credentials::default()
        };
        feeds.configure(&[widget], &credentials);
        assert!(feeds.entries[&key].snapshot.is_none());
    }

    #[test]
    fn refresh_rate_is_not_part_of_feed_identity() {
        let mut config = Config::default();
        let mut probe = crate::probe::ProbeSpec {
            name: "probe".into(),
            url: "https://example.test/json".into(),
            json_path: "$.value".into(),
            refresh_secs: 30,
            ..crate::probe::ProbeSpec::default()
        };
        let stock_signature = signature(&config, None, "stocks");
        let probe_signature = signature(&config, Some(&probe), "probe");
        config.refresh.stocks = 300;
        probe.refresh_secs = 900;
        assert_eq!(signature(&config, None, "stocks"), stock_signature);
        assert_eq!(signature(&config, Some(&probe), "probe"), probe_signature);
    }

    #[test]
    fn cache_root_resolution_covers_platform_fallbacks() {
        use std::ffi::OsStr;
        assert_eq!(
            cache_root_for(
                Some(OsStr::new("xdg-cache")),
                Some(OsStr::new("home")),
                Some(OsStr::new("local")),
                Some(OsStr::new("temp")),
                true,
            ),
            Some(PathBuf::from("xdg-cache"))
        );
        assert_eq!(
            cache_root_for(
                None,
                None,
                Some(OsStr::new("local")),
                Some(OsStr::new("temp")),
                true
            ),
            Some(PathBuf::from("local"))
        );
        assert_eq!(
            cache_root_for(
                Some(OsStr::new("")),
                None,
                Some(OsStr::new("local")),
                Some(OsStr::new("temp")),
                true
            ),
            Some(PathBuf::from("local"))
        );
        assert_eq!(
            cache_root_for(None, None, None, Some(OsStr::new("temp")), true),
            Some(PathBuf::from("temp"))
        );
        assert_eq!(
            cache_root_for(None, Some(OsStr::new("home")), None, None, false),
            Some(PathBuf::from("home").join(".cache"))
        );
        assert!(is_cache_file(std::path::Path::new("0123456789abcdef.json")));
        assert!(!is_cache_file(std::path::Path::new("settings.json")));
        assert!(!is_cache_file(std::path::Path::new("0123456789abcdef.tmp")));
    }

    #[test]
    fn demo_reports_share_only_matching_payloads() {
        let mut a = Snapshot::default();
        let mut b = Snapshot::default();
        for key in ["sockets", "mempool", "harbor"] {
            demo_ext(key, &mut a);
            demo_ext(key, &mut b);
            assert!(Arc::ptr_eq(
                a.ext.as_ref().unwrap(),
                b.ext.as_ref().unwrap()
            ));
        }
        demo_drap(&mut a, 3);
        demo_drap(&mut b, 15);
        assert!(Arc::ptr_eq(
            a.drap.as_ref().unwrap(),
            b.drap.as_ref().unwrap()
        ));
        demo_drap(&mut b, 16);
        assert_ne!(a.observed, b.observed);
    }

    #[test]
    fn demo_stays_offline() {
        let (config, widget) = configured(Kind::Globe);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(&[widget], &Credentials::default());
        assert!(feeds.tx.is_none());
        assert!(feeds.cache_dir.is_none());
        assert!(feeds.poll().is_empty());
    }

    #[test]
    fn solar_binds_aurora_at_300s_and_skips_aurora_disk_cache() {
        let (config, widget) = configured(Kind::Solar);
        let dir = std::env::temp_dir().join(format!("cybercenter-aurora-cache-{}", widget.id));
        let _ = fs::remove_dir_all(&dir);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.cache_dir = Some(dir.clone());
        feeds.configure(&[widget], &Credentials::default());
        let providers: Vec<_> = feeds.bindings.iter().map(|b| b.provider).collect();
        assert_eq!(providers, ["solar", "aurora", "drap"]);
        for (idx, name) in [(1, "aurora"), (2, "drap")] {
            let binding = feeds.bindings[idx].clone();
            assert_eq!(binding.interval, 300);
            feeds.entries.get_mut(&binding.key).unwrap().snapshot =
                Some(snapshot(name, "NOAA SWPC", 42));
            feeds.save_cache(&binding.key);
            assert!(!dir.exists());
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
