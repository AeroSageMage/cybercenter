//! Bounded background acquisition and normalized feed snapshots.

mod flights;
mod radar;
mod satellites;
mod seismology;
mod solar;
mod stocks;
mod threats;
mod weather;

pub(crate) use flights::lookup_flight;

use crate::config::{Config, Widget};
use crate::credentials::Credentials;
use crate::model::{Mode, Snapshot, now};
use crate::scenes::Kind;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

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
    satellite_json: Option<String>,
    signature: String,
}

#[derive(Clone, PartialEq, Eq)]
struct Binding {
    instance: String,
    key: String,
    provider: &'static str,
}

struct FeedEntry {
    provider: &'static str,
    config: Config,
    probe: Option<crate::probe::ProbeSpec>,
    signature: String,
    snapshot: Option<Snapshot>,
    next_request: u64,
    pending: bool,
    pending_ticket: u64,
    failures: u32,
    satellite_json: Option<String>,
    satellite_elements: Vec<sgp4::Elements>,
    satellite_current: Vec<crate::model::Point>,
    satellite_next: Vec<crate::model::Point>,
    last_propagation: u64,
    touched: u64,
}

pub struct FeedManager {
    mode: Mode,
    tx: Option<SyncSender<Job>>,
    rx: Option<Receiver<ResultItem>>,
    entries: HashMap<String, FeedEntry>,
    bindings: Vec<Binding>,
    credentials: Credentials,
    credential_epoch: Arc<AtomicU64>,
    next_ticket: u64,
    provider_next: HashMap<&'static str, u64>,
    cache_dir: Option<PathBuf>,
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
            credentials: Credentials::default(),
            credential_epoch: Arc::new(AtomicU64::new(0)),
            next_ticket: 0,
            provider_next: HashMap::new(),
            cache_dir,
        }
    }

    /// Configure only widgets on the currently visible dashboard.
    pub fn configure(&mut self, widgets: &[Widget], credentials: &Credentials) {
        let bindings: Vec<_> = widgets.iter().flat_map(bindings_for).collect();
        let changed_credentials = self.credentials != *credentials;
        if self.bindings == bindings && !changed_credentials {
            return;
        }
        self.bindings = bindings;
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
            if key != source && entry.provider == "satellites" {
                install_satellites(entry, &json, &snapshot, next_request);
            }
        }
    }

    fn ensure_entries(&mut self, widgets: &[Widget]) {
        let needed: Vec<_> = self
            .bindings
            .iter()
            .map(|b| (b.key.clone(), b.provider))
            .collect();
        for (key, provider) in needed {
            if !self.entries.contains_key(&key) {
                self.add_entry(&key, provider, widgets);
            }
        }
        for binding in &self.bindings {
            if let Some(entry) = self.entries.get_mut(&binding.key) {
                entry.touched = now();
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
                entry.next_request = 0;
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

    fn add_entry(&mut self, key: &str, provider: &'static str, widgets: &[Widget]) {
        let widget = widgets
            .iter()
            .find(|w| bindings_for(w).iter().any(|b| b.key == key))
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
            pending: false,
            pending_ticket: 0,
            failures: 0,
            satellite_json: None,
            satellite_elements: Vec::new(),
            satellite_current: Vec::new(),
            satellite_next: Vec::new(),
            last_propagation: 0,
            touched: now(),
        };
        self.load_cache(key, &mut entry);
        self.entries.insert(key.into(), entry);
        if provider == "satellites" {
            self.reuse_satellite_cache(key);
        }
    }

    pub fn poll(&mut self) -> Vec<Snapshot> {
        if self.mode == Mode::Demo {
            return Vec::new();
        }
        self.collect();
        self.schedule();
        self.propagate_satellites();
        self.bindings
            .iter()
            .filter_map(|binding| {
                let mut snapshot = self.entries.get(&binding.key)?.snapshot.clone()?;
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

    fn apply(&mut self, item: ResultItem) {
        let Some(entry) = self.entries.get_mut(&item.key) else {
            return;
        };
        if !entry.pending || entry.pending_ticket != item.ticket {
            return;
        }
        entry.pending = false;
        let Some(outcome) = item.outcome else {
            entry.next_request = 0;
            return;
        };
        let provider = entry.provider;
        let share_satellites = provider == "satellites" && outcome.is_ok();
        match outcome {
            Ok(mut data) => {
                let shared_delay = if provider == "flights" {
                    data.min_delay.unwrap_or(0)
                } else {
                    0
                }
                .max(provider_cooldown(provider, &self.credentials));
                let delay = data.min_delay.unwrap_or(0).max(interval(
                    &entry.config,
                    entry.probe.as_ref(),
                    provider,
                    &self.credentials,
                ));
                entry.next_request = now().saturating_add(delay);
                self.provider_next
                    .insert(provider, now().saturating_add(shared_delay));
                entry.failures = 0;
                if let Some(json) = data.satellite_json {
                    entry.satellite_elements = satellites::elements(&json).unwrap_or_default();
                    entry.satellite_json = Some(json);
                    entry.last_propagation = 0;
                }
                merge_history(entry, &mut data.snapshot);
                entry.snapshot = Some(data.snapshot);
            }
            Err(err) => {
                let shared_delay = err
                    .retry_after
                    .unwrap_or(0)
                    .max(provider_cooldown(provider, &self.credentials));
                entry.failures = entry.failures.saturating_add(1);
                let backoff = (30u64.saturating_mul(1u64 << entry.failures.min(7))).min(3600);
                let delay = backoff.max(err.retry_after.unwrap_or(0)).max(interval(
                    &entry.config,
                    entry.probe.as_ref(),
                    provider,
                    &self.credentials,
                ));
                entry.next_request = now().saturating_add(delay);
                self.provider_next
                    .insert(provider, now().saturating_add(shared_delay));
                let snapshot = entry.snapshot.get_or_insert_with(|| empty(provider));
                snapshot.error = Some(crate::model::sanitize(&err.message));
            }
        }
        if share_satellites {
            self.share_satellite_result(&item.key);
        }
        self.save_cache(&item.key);
    }

    fn schedule(&mut self) {
        let now = now();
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
            let Some(entry) = self.entries.get_mut(&key) else {
                continue;
            };
            if entry.pending
                || entry.next_request > now
                || self
                    .provider_next
                    .get(entry.provider)
                    .is_some_and(|next| *next > now)
            {
                continue;
            }
            let Some(tx) = &self.tx else {
                break;
            };
            let job = Job {
                key: key.clone(),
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
                let next = now.saturating_add(interval(
                    &entry.config,
                    entry.probe.as_ref(),
                    entry.provider,
                    &self.credentials,
                ));
                entry.next_request = next;
                self.provider_next.insert(
                    entry.provider,
                    now.saturating_add(provider_cooldown(entry.provider, &self.credentials)),
                );
                self.save_cache(&key);
            }
        }
    }

    fn propagate_satellites(&mut self) {
        let moment = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64();
        let time = moment as u64;
        let active: HashSet<_> = self.bindings.iter().map(|b| b.key.as_str()).collect();
        for (key, entry) in &mut self.entries {
            if entry.provider != "satellites"
                || !active.contains(key.as_str())
                || entry.satellite_elements.is_empty()
            {
                continue;
            }
            if entry.last_propagation != time {
                entry.last_propagation = time;
                entry.satellite_current = satellites::element_positions(
                    &entry.satellite_elements,
                    time,
                    &entry.config.satellites,
                )
                .unwrap_or_default();
                entry.satellite_next = satellites::element_positions(
                    &entry.satellite_elements,
                    time + 1,
                    &entry.config.satellites,
                )
                .unwrap_or_default();
            }
            if let Some(snapshot) = &mut entry.snapshot {
                snapshot.points = interpolate(
                    &entry.satellite_current,
                    &entry.satellite_next,
                    moment.fract(),
                );
            }
        }
    }

    fn load_cache(&self, key: &str, entry: &mut FeedEntry) {
        let Some(dir) = &self.cache_dir else {
            return;
        };
        let path = dir.join(format!("{:016x}.json", stable_hash(key)));
        if fs::metadata(&path).map_or(true, |m| m.len() > 8 * 1024 * 1024) {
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
        if entry.provider == "satellites" {
            entry.satellite_elements = cached
                .satellite_json
                .as_deref()
                .and_then(|s| satellites::elements(s).ok())
                .unwrap_or_default();
            entry.satellite_json = cached.satellite_json;
        }
    }

    fn save_cache(&self, key: &str) {
        let (Some(dir), Some(entry)) = (&self.cache_dir, self.entries.get(key)) else {
            return;
        };
        let cached = DiskEntry {
            snapshot: entry.snapshot.clone(),
            next_request: entry.next_request,
            satellite_json: entry.satellite_json.clone(),
            signature: entry.signature.clone(),
        };
        let Ok(bytes) = serde_json::to_vec(&cached) else {
            return;
        };
        if bytes.len() > 8 * 1024 * 1024 || fs::create_dir_all(dir).is_err() {
            return;
        }
        let target = dir.join(format!("{:016x}.json", stable_hash(key)));
        let temp = dir.join(format!("{:016x}.tmp", stable_hash(key)));
        if fs::write(&temp, bytes).is_ok() {
            let _ = fs::rename(temp, target);
        }
        prune_cache(dir);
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

fn bindings_for(widget: &Widget) -> Vec<Binding> {
    let providers: &[&str] = match widget.kind {
        Kind::Globe => &["satellites", "flights", "threats"],
        Kind::Stocks => &["stocks"],
        Kind::Weather => &["weather"],
        Kind::Satellites => &["satellites"],
        Kind::Flights => &["flights"],
        Kind::Threats | Kind::GlobalThreats => &["threats"],
        Kind::Seismology => &["seismology"],
        Kind::WeatherRadar => &["radar"],
        Kind::Solar => &["solar"],
        Kind::Probe => &["probe"],
        _ => &[],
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

fn install_satellites(entry: &mut FeedEntry, json: &str, source: &Snapshot, next_request: u64) {
    let Ok(elements) = satellites::elements(json) else {
        return;
    };
    let points = satellites::element_positions(&elements, now(), &entry.config.satellites)
        .unwrap_or_default();
    let mut snapshot = source.clone();
    snapshot.points = points;
    snapshot.lines = vec![format!(
        "{:>4} OBJECTS / VISUAL ORBITS",
        snapshot.points.len()
    )];
    let deadline = source
        .fetched
        .saturating_add(entry.config.refresh.satellites.max(21600));
    entry.next_request = if source.error.is_some() {
        deadline.max(next_request)
    } else {
        deadline
    };
    entry.snapshot = Some(snapshot);
    entry.satellite_json = Some(json.into());
    entry.satellite_elements = elements;
    entry.last_propagation = 0;
}

fn spawn_worker(rx: Arc<Mutex<Receiver<Job>>>, tx: SyncSender<ResultItem>) {
    thread::spawn(move || {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent("cybercenter/1.3 (personal terminal dashboard)")
            .build();
        let agent: ureq::Agent = config.into();
        loop {
            let received = { rx.lock().expect("feed queue").recv() };
            let Ok(job) = received else {
                break;
            };
            let outcome = (job.credential_epoch == job.epoch_guard.load(Ordering::Acquire))
                .then(|| fetch(&agent, &job));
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
        "probe" => {
            let spec = job.probe.clone().unwrap_or_default();
            crate::probe::fetch(agent, &spec)
                .map(acquired)
                .map_err(FeedError::new)
        }
        _ => Err(FeedError::new("unknown feed")),
    }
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
                .max(if authenticated { 120 } else { 900 })
        }
        "weather" => config.refresh.weather.max(900),
        "radar" => config.refresh.radar.max(600),
        "threats" => config.refresh.threats.max(900),
        "seismology" => config.refresh.seismology.max(300),
        "probe" => probe.map_or(60, crate::probe::ProbeSpec::effective_refresh),
        _ => config.refresh.solar.max(300),
    }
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
    }
}

fn signature(config: &Config, probe: Option<&crate::probe::ProbeSpec>, id: &str) -> String {
    match id {
        "stocks" => format!("{:?}", config.symbols),
        "weather" => format!("{:?}", config.cities),
        "satellites" => format!("{:?}", config.satellites),
        "probe" => {
            let mut identity = probe.cloned().unwrap_or_default();
            identity.refresh_secs = 0;
            format!("{identity:?}")
        }
        _ => String::new(),
    }
}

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
    use super::*;
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::time::Instant;

    fn accept_deadline(server: TcpListener) -> Option<TcpStream> {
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
        for (status, expected) in [(401, "authentication"), (429, "rate limit")] {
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
            if status == 429 {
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
    fn demo_stays_offline() {
        let (config, widget) = configured(Kind::Globe);
        let mut feeds = FeedManager::new(&config, Mode::Demo);
        feeds.configure(&[widget], &Credentials::default());
        assert!(feeds.tx.is_none());
        assert!(feeds.cache_dir.is_none());
        assert!(feeds.poll().is_empty());
    }
}
