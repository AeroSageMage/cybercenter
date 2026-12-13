//! Two short in-memory audio windows. Each owner joins its capture thread on close.
use capta::{ErrorKind, Options};
#[cfg(target_os = "linux")]
use std::process::Command;
use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

pub(crate) const N: usize = 512;
const RATE: u32 = 16_000;

#[derive(Clone)]
pub(crate) struct Lane {
    pub samples: [f32; N],
    pub status: &'static str,
    last: Option<Instant>,
}
impl Default for Lane {
    fn default() -> Self {
        Self {
            samples: [0.; N],
            status: "Audio idle",
            last: None,
        }
    }
}
impl Lane {
    fn push(&mut self, samples: &[f32]) {
        let n = samples.len().min(N);
        self.samples.rotate_left(n);
        self.samples[N - n..].copy_from_slice(&samples[samples.len() - n..]);
        self.last = Some(Instant::now());
        self.status = "LIVE";
    }
    pub fn meters(&self) -> (f32, f32) {
        let power = self.samples.iter().map(|s| s * s).sum::<f32>() / N as f32;
        let peak = self
            .samples
            .iter()
            .fold(0.0_f32, |peak, s| peak.max(s.abs()));
        (power.sqrt(), peak)
    }
    pub fn demo(index: usize, tick: u64) -> Self {
        let phase = (tick % 54000) as f32 / 30.;
        let amp = 0.22 + 0.48 * (phase * (1.3 + index as f32)).sin().abs();
        let samples = std::array::from_fn(|i| {
            let t = i as f32 / RATE as f32;
            let tau = std::f32::consts::TAU;
            if index == 0 {
                amp * (0.60 * (tau * 174. * t + phase).sin()
                    + 0.25 * (tau * 520. * t + phase).sin()
                    + 0.15 * (tau * 1110. * t).cos())
            } else {
                amp * (0.65 * (tau * 98. * t + phase).sin()
                    + 0.35 * (tau * 784. * t + phase * 2.).sin())
            }
        });
        Self {
            samples,
            status: "DEMO",
            last: None,
        }
    }
}

#[derive(Default)]
pub struct AudioFrame {
    pub(crate) lanes: [Lane; 2],
}

enum Event {
    Stop,
    Lost,
}
struct Worker {
    lane: Arc<Mutex<Lane>>,
    tx: mpsc::Sender<Event>,
    handle: thread::JoinHandle<()>,
}
fn status(lane: &Mutex<Lane>, msg: &'static str) {
    *lane.lock().unwrap_or_else(|e| e.into_inner()) = Lane {
        status: msg,
        ..Lane::default()
    };
}
fn error_text(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::NoServer => "No sound server",
        ErrorKind::NoDevice => "No audio device",
        ErrorKind::PermissionDenied => "Access denied",
        ErrorKind::Disconnected => "Disconnected",
        ErrorKind::Stalled => "Stream stalled",
        ErrorKind::Busy => "Device busy",
        _ => "Audio unavailable",
    }
}
fn open(
    index: usize,
    lane: &Arc<Mutex<Lane>>,
    tx: &mpsc::Sender<Event>,
) -> Result<capta::Capture, ErrorKind> {
    if index == 1 {
        return open_monitor(lane, tx);
    }
    let devices = capta::devices().map_err(|e| e.kind())?;
    let device = if devices.iter().any(|d| d.is_default) {
        None
    } else {
        Some(devices.into_iter().next().ok_or(ErrorKind::NoDevice)?.id)
    };
    open_device(index, device, lane, tx)
}

fn open_device(
    index: usize,
    device: Option<String>,
    lane: &Arc<Mutex<Lane>>,
    tx: &mpsc::Sender<Event>,
) -> Result<capta::Capture, ErrorKind> {
    let options = Options {
        device,
        sample_rate: RATE,
        piece: Duration::from_millis(16),
        app_name: format!("Cybercenter / {}", ["microphone", "speakers"][index]),
    };
    let samples = Arc::clone(lane);
    let errors = Arc::clone(lane);
    let lost = tx.clone();
    capta::open(
        &options,
        move |chunk, _| {
            samples
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(chunk);
        },
        move |error| {
            status(&errors, error_text(error.kind()));
            let _ = lost.send(Event::Lost);
        },
    )
    .map_err(|error| error.kind())
}

#[cfg(target_os = "linux")]
fn open_monitor(
    lane: &Arc<Mutex<Lane>>,
    tx: &mpsc::Sender<Event>,
) -> Result<capta::Capture, ErrorKind> {
    let primary = "@DEFAULT_MONITOR@".to_owned();
    let primary_err = match open_device(1, Some(primary.clone()), lane, tx) {
        Ok(stream) => return Ok(stream),
        Err(kind) => kind,
    };
    for device in resolved_monitor_devices() {
        if device != primary
            && let Ok(stream) = open_device(1, Some(device), lane, tx)
        {
            return Ok(stream);
        }
    }
    Err(primary_err)
}

#[cfg(target_os = "macos")]
fn open_monitor(
    lane: &Arc<Mutex<Lane>>,
    tx: &mpsc::Sender<Event>,
) -> Result<capta::Capture, ErrorKind> {
    let devices = capta::devices().map_err(|e| e.kind())?;
    let pairs: Vec<(&str, &str)> = devices
        .iter()
        .map(|d| (d.name.as_str(), d.id.as_str()))
        .collect();
    let mut last_err = ErrorKind::NoDevice;
    for id in macos_loopback_ids(&pairs) {
        match open_device(1, Some(id), lane, tx) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_err = err,
        }
    }
    Err(last_err)
}

#[cfg(target_os = "windows")]
fn open_monitor(
    lane: &Arc<Mutex<Lane>>,
    tx: &mpsc::Sender<Event>,
) -> Result<capta::Capture, ErrorKind> {
    let devices = capta::devices().map_err(|e| e.kind())?;
    let pairs: Vec<(&str, &str)> = devices
        .iter()
        .map(|d| (d.name.as_str(), d.id.as_str()))
        .collect();
    let mut last_err = ErrorKind::NoDevice;
    for id in windows_loopback_ids(&pairs) {
        match open_device(1, Some(id), lane, tx) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_err = err,
        }
    }
    Err(last_err)
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
fn is_mic_name(lower: &str) -> bool {
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| matches!(token, "mic" | "mics" | "microphone" | "microphones"))
}

#[cfg(any(test, target_os = "windows"))]
fn windows_loopback_rank(name: &str) -> Option<u8> {
    const PREFERRED: [&str; 7] = [
        "stereo mix",
        "what u hear",
        "wave out",
        "vb-audio",
        "cable output",
        "voicemeeter",
        "loopback",
    ];
    let n = name.to_ascii_lowercase();
    if is_mic_name(&n) {
        return None;
    }
    if let Some(rank) = PREFERRED.iter().position(|needle| n.contains(needle)) {
        return Some(rank as u8);
    }
    n.contains("virtual").then_some(PREFERRED.len() as u8)
}

#[cfg(any(test, target_os = "windows"))]
fn windows_loopback_ids(devices: &[(&str, &str)]) -> Vec<String> {
    let mut ranked: Vec<(u8, usize, &str)> = devices
        .iter()
        .enumerate()
        .filter_map(|(position, &(name, id))| {
            windows_loopback_rank(name).map(|rank| (rank, position, id))
        })
        .collect();
    ranked.sort_by_key(|&(rank, position, _)| (rank, position));
    let mut out = Vec::new();
    for (_, _, id) in ranked {
        if !out.iter().any(|seen| seen == id) {
            out.push(id.to_owned());
        }
    }
    out
}

#[cfg(any(test, target_os = "macos"))]
fn macos_loopback_rank(name: &str) -> Option<u8> {
    let n = name.to_ascii_lowercase();
    if is_mic_name(&n) {
        return None;
    }
    if n.contains("blackhole")
        || n.contains("loopback")
        || n.contains("soundflower")
        || n.contains("background music")
    {
        Some(0)
    } else if n.contains("virtual") {
        Some(1)
    } else {
        None
    }
}

#[cfg(any(test, target_os = "macos"))]
fn macos_loopback_ids(devices: &[(&str, &str)]) -> Vec<String> {
    let mut primary = Vec::new();
    let mut fallback = Vec::new();
    for &(name, id) in devices {
        match macos_loopback_rank(name) {
            Some(0) if !primary.iter().any(|seen| seen == id) => primary.push(id.to_owned()),
            Some(1) if !fallback.iter().any(|seen| seen == id) => fallback.push(id.to_owned()),
            _ => {}
        }
    }
    for id in fallback {
        if !primary.contains(&id) {
            primary.push(id);
        }
    }
    primary
}

#[cfg(target_os = "linux")]
fn pactl_output(args: &[&str]) -> Option<String> {
    let output = Command::new("pactl").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(target_os = "linux")]
fn resolved_monitor_devices() -> Vec<String> {
    let sink = pactl_output(&["get-default-sink"]).unwrap_or_default();
    let sources = pactl_output(&["list", "short", "sources"]).unwrap_or_default();
    monitor_candidates(&sink, &sources)
}

#[cfg(any(test, target_os = "linux"))]
fn monitor_candidates(default_sink: &str, sources: &str) -> Vec<String> {
    let mut out = Vec::new();
    let sink = default_sink.trim();
    if !sink.is_empty() {
        out.push(format!("{sink}.monitor"));
    }
    for source in parse_monitor_sources(sources) {
        if !out.contains(&source) {
            out.push(source);
        }
    }
    out
}

#[cfg(any(test, target_os = "linux"))]
fn parse_monitor_sources(sources: &str) -> Vec<String> {
    sources
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .filter(|name| name.ends_with(".monitor"))
        .map(str::to_owned)
        .collect()
}
fn run(index: usize, lane: Arc<Mutex<Lane>>, tx: mpsc::Sender<Event>, rx: mpsc::Receiver<Event>) {
    loop {
        status(&lane, "Connecting");
        match open(index, &lane, &tx) {
            Ok(stream) => {
                {
                    let mut initial = lane.lock().unwrap_or_else(|e| e.into_inner());
                    if initial.status == "Connecting" {
                        initial.status = "Waiting for audio";
                    }
                }
                let event = rx.recv();
                drop(stream);
                if !matches!(event, Ok(Event::Lost)) {
                    break;
                }
            }
            Err(kind) => status(&lane, error_text(kind)),
        }
        if !matches!(
            rx.recv_timeout(Duration::from_secs(8)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
}
impl Worker {
    fn new(index: usize) -> Self {
        let lane = Arc::new(Mutex::new(Lane {
            status: "Connecting",
            ..Lane::default()
        }));
        let (tx, rx) = mpsc::channel();
        let (view, events) = (Arc::clone(&lane), tx.clone());
        let handle = thread::spawn(move || run(index, view, events, rx));
        Self { tx, lane, handle }
    }
    fn read(&self) -> Lane {
        let mut lane = self.lane.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if lane
            .last
            .is_some_and(|t| t.elapsed() > Duration::from_millis(450))
        {
            lane.samples.fill(0.);
            lane.status = "Waiting for audio";
        }
        lane
    }
}
#[derive(Default)]
pub(crate) struct Capture {
    workers: Vec<Worker>,
}
impl Capture {
    pub fn update(&mut self, enabled: bool, frame: &mut AudioFrame) {
        if !enabled {
            if !self.workers.is_empty() {
                self.stop();
                *frame = AudioFrame::default();
            }
            return;
        }
        if self.workers.is_empty() {
            self.workers = (0..2).map(Worker::new).collect();
        }
        for (dest, worker) in frame.lanes.iter_mut().zip(&self.workers) {
            *dest = worker.read();
        }
    }
    fn stop(&mut self) {
        for worker in &self.workers {
            let _ = worker.tx.send(Event::Stop);
        }
        for worker in self.workers.drain(..) {
            let _ = worker.handle.join();
        }
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_windows_keep_latest_samples_and_linear_levels() {
        let mut lane = Lane::default();
        lane.push(&[0.5; N + 90]);
        lane.push(&[-0.5; 32]);
        assert_eq!(lane.samples[0], 0.5);
        assert_eq!(lane.samples[N - 1], -0.5);
        assert_eq!(lane.meters(), (0.5, 0.5));
        lane.push(&[0.; N]);
        assert_eq!(lane.meters(), (0., 0.));
    }

    #[test]
    fn macos_loopback_device_matching_picks_virtual_inputs_only() {
        let devices = [
            ("MacBook Pro Microphone", "mic"),
            ("Krisp Virtual Microphone", "vmic"),
            ("Virtual Audio Bus", "vbus"),
            ("BlackHole 2ch", "bh"),
            ("Loopback Audio", "lb"),
        ];
        assert_eq!(macos_loopback_ids(&devices), vec!["bh", "lb", "vbus"]);
        assert_eq!(macos_loopback_rank("Soundflower (2ch)"), Some(0));
        assert_eq!(macos_loopback_rank("VIRTUAL 1"), Some(1));
        assert_eq!(macos_loopback_rank("Virtual Audio (Dynamic)"), Some(1));
        assert_eq!(macos_loopback_rank("OBS Virtual Mic"), None);
        assert_eq!(macos_loopback_rank("Loopback Microphone"), None);
        assert_eq!(macos_loopback_rank("Built-in Input"), None);
        assert!(macos_loopback_ids(&[("Speaker", "sp")]).is_empty());
    }

    #[test]
    fn windows_loopback_device_matching_prioritizes_known_outputs() {
        let devices = [
            ("Generic Virtual Audio", "virtual"),
            ("Microphone Array", "mic"),
            ("Voicemeeter Output", "voicemeeter"),
            ("Loopback Audio", "loopback"),
            ("Stereo Mix (Realtek)", "stereo"),
            ("CABLE Output (VB-Audio Virtual Cable)", "cable"),
            ("OBS Virtual Mic", "virtual-mic"),
            ("What U Hear", "what-u-hear"),
        ];
        assert_eq!(
            windows_loopback_ids(&devices),
            vec![
                "stereo",
                "what-u-hear",
                "cable",
                "voicemeeter",
                "loopback",
                "virtual"
            ]
        );
        assert_eq!(
            windows_loopback_rank("Stereo Mix (Microsoft Audio)"),
            Some(0)
        );
        assert_eq!(windows_loopback_rank("Wave Out Mix"), Some(2));
        assert_eq!(windows_loopback_rank("Virtual Audio Bus"), Some(7));
        assert_eq!(windows_loopback_rank("Virtual Microphone"), None);
        assert_eq!(windows_loopback_rank("Loopback Microphone"), None);
        assert_eq!(windows_loopback_rank("Built-in Input"), None);
    }

    #[test]
    fn monitor_candidates_prefer_default_sink_monitor_and_deduplicate() {
        let sources = concat!(
            "0\talsa_output.pci-0000_00_1f.3.analog-stereo.monitor\tmodule-alsa-card\ts16le\n",
            "1\teasyeffects_source\tmodule-echo-cancel\tfloat32le\n",
            "2\tbluez_output.aa_bb.monitor\tmodule-bluez5\ts16le\n"
        );
        let candidates =
            monitor_candidates("alsa_output.pci-0000_00_1f.3.analog-stereo\n", sources);
        assert_eq!(
            candidates,
            vec![
                "alsa_output.pci-0000_00_1f.3.analog-stereo.monitor".to_owned(),
                "bluez_output.aa_bb.monitor".to_owned(),
            ]
        );
    }
}
