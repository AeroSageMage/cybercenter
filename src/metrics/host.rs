//! One host sample per second. History, CPU baselines and device baselines share a monotonic clock.
#[cfg(target_os = "linux")]
use super::linux as platform;
#[cfg(target_os = "macos")]
use super::macos as platform;
#[cfg(target_os = "windows")]
use super::windows as platform;
use super::{
    tasks::TaskSampler,
    types::{Counters, CpuSnapshot, DeviceCounters},
};
use crate::model::{Point, Snapshot, now};
use std::{collections::VecDeque, sync::Arc, time::Instant};

/// Stable positions in the original numeric snapshot.
pub const CPU_PERCENT: usize = 0;
pub const MEMORY_PERCENT: usize = 1;
pub const PROCESS_COUNT: usize = 2;
pub const DISK_READ_BPS: usize = 3;
pub const DISK_WRITE_BPS: usize = 4;
pub const NETWORK_RX_BPS: usize = 5;
pub const NETWORK_TX_BPS: usize = 6;
pub const WINDOW_SECONDS: f64 = 60.0;

#[derive(Clone, Default, Debug)]
pub struct Identity {
    pub hostname: String,
    pub kernel: String,
    pub processor: String,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Traffic {
    pub incoming: Option<f64>,
    pub outgoing: Option<f64>,
}
#[derive(Clone, Debug, Default)]
pub struct Device {
    pub name: String,
    pub rate: Traffic,
    pub pps_in: Option<f64>,
    pub pps_out: Option<f64>,
    pub total_in: Option<u64>,
    pub total_out: Option<u64>,
    pub errors: Option<u64>,
    pub link_mbps: Option<u32>,
    pub up: Option<bool>,
    pub busy_pct: Option<f64>,
    pub temp_c: Option<f64>,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct CpuLoad {
    pub busy: f64,
    pub kernel: f64,
    pub wait: f64,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct CoreLoad {
    pub id: u32,
    pub busy: Option<f64>,
    pub kernel: Option<f64>,
    pub wait: Option<f64>,
    pub freq_ghz: Option<f64>,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Memory {
    pub total: Option<u64>,
    pub available: Option<u64>,
    pub free: Option<u64>,
    pub buffers: Option<u64>,
    pub cached: Option<u64>,
    pub active: Option<u64>,
    pub inactive: Option<u64>,
    pub anon: Option<u64>,
    pub shmem: Option<u64>,
    pub slab: Option<u64>,
    pub reclaimable: Option<u64>,
    pub dirty: Option<u64>,
    pub writeback: Option<u64>,
    pub page_tables: Option<u64>,
    pub swap_total: Option<u64>,
    pub swap_free: Option<u64>,
    pub zswapped: Option<u64>,
}
impl Memory {
    pub fn used(self) -> Option<u64> {
        Some(self.total?.saturating_sub(self.available?))
    }
    pub fn percent(self) -> Option<f64> {
        percent(self.used()?, self.total?)
    }
    pub fn cached_percent(self) -> Option<f64> {
        percent(self.cached?, self.total?)
    }
    pub fn swap_used(self) -> Option<u64> {
        Some(self.swap_total?.saturating_sub(self.swap_free?))
    }
    pub fn swap_percent(self) -> Option<f64> {
        percent(self.swap_used()?, self.swap_total?)
    }
}
fn percent(used: u64, total: u64) -> Option<f64> {
    (total > 0).then(|| 100. * used as f64 / total as f64)
}
#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub at: f64,
    pub cpu: Option<CpuLoad>,
    pub cores: Vec<CoreLoad>,
    pub ram: Option<f64>,
    pub cached_pct: Option<f64>,
    pub swap_pct: Option<f64>,
    pub network: Traffic,
    pub disk: Traffic,
    pub gpus: Vec<super::GpuSample>,
}
#[derive(Clone, Debug, Default)]
pub struct Task {
    pub pid: u32,
    pub ppid: u32,
    pub state: char,
    pub threads: u32,
    pub name: String,
    pub cmdline: String,
    pub cpu: Option<f64>,
    pub rss: Option<u64>,
}
#[derive(Clone, Copy, Debug)]
pub struct Filesystem {
    pub total: u64,
    pub used: u64,
    pub available: u64,
}
#[derive(Clone, Debug)]
pub struct MountInfo {
    pub mount: String,
    pub fs: Filesystem,
}
#[derive(Clone, Debug)]
pub struct ThermalSensor {
    pub label: String,
    pub celsius: f64,
}
#[derive(Clone, Default, Debug)]
pub struct Hardware {
    pub cpu_celsius: Option<f64>,
    pub clock_ghz: Option<f64>,
    pub root: Option<Filesystem>,
    pub mounts: Vec<MountInfo>,
    pub sensors: Vec<ThermalSensor>,
}
#[derive(Clone, Debug, Default)]
pub struct Host {
    pub identity: Arc<Identity>,
    pub uptime: Option<u64>,
    pub load: Option<[f64; 3]>,
    pub processes: Option<usize>,
    pub runnable: Option<u64>,
    pub blocked: Option<u64>,
    pub switches: Option<f64>,
    pub interrupts: Option<f64>,
    pub memory: Memory,
    pub hardware: Hardware,
    pub pressure: [Option<f64>; 3],
    pub pressure_full: [Option<f64>; 3],
    pub gpus: Vec<super::GpuInfo>,
    pub interfaces: Option<Vec<Device>>,
    pub disks: Option<Vec<Device>>,
    pub tasks: Vec<Task>,
    pub history: Vec<Arc<Sample>>,
}
impl Host {
    pub fn latest(&self) -> Option<&Sample> {
        self.history.last().map(Arc::as_ref)
    }
    pub(crate) fn snapshot(self, source: &str, observed: u64) -> Snapshot {
        let empty = Sample::default();
        let last = self.latest().unwrap_or(&empty);
        let cpu = last.cpu.map(|c| c.busy);
        let values = [
            cpu,
            last.ram,
            self.processes.map(|v| v as f64),
            last.disk.incoming,
            last.disk.outgoing,
            last.network.incoming,
            last.network.outgoing,
        ];
        let mut s = Snapshot {
            id: "system".into(),
            source: source.into(),
            observed,
            fetched: observed,
            lines: vec![cpu.map_or_else(|| "CPU sampling".into(), |v| format!("CPU {v:.1}%"))],
            values: values.into_iter().map(Option::unwrap_or_default).collect(),
            ..Snapshot::default()
        };
        if let Some(usage) = last.ram {
            s.lines.push(format!("Memory {usage:.1}%"));
        }
        if let Some(n) = self.processes {
            s.lines.push(format!("Processes {n}"));
        }
        s.histories.insert(
            "cpu".into(),
            self.history
                .iter()
                .filter_map(|p| p.cpu.map(|c| c.busy))
                .collect(),
        );
        if let Some(value) = cpu {
            s.points.push(Point {
                label: "system".into(),
                value,
                ..Point::default()
            });
        }
        s.host = Some(Arc::new(self));
        s
    }
}

#[derive(Default)]
struct Devices {
    previous: Option<DeviceCounters>,
    read_temperature: bool,
}
impl Devices {
    fn sample(
        &mut self,
        observed: Option<DeviceCounters>,
        dt: f64,
    ) -> (Option<Vec<Device>>, Traffic) {
        let previous = std::mem::replace(&mut self.previous, observed);
        let Some(current) = self.previous.as_ref() else {
            return (None, Traffic::default());
        };
        let mut devices: Vec<_> = current
            .iter()
            .map(|(name, &value)| {
                let old = previous.as_ref().and_then(|old| old.get(name)).copied();
                Device {
                    name: name.clone(),
                    rate: rates(value, old, dt),
                    pps_in: old.and_then(|p| delta_rate(value.ops_read, p.ops_read, dt)),
                    pps_out: old.and_then(|p| delta_rate(value.ops_write, p.ops_write, dt)),
                    total_in: Some(value.read),
                    total_out: Some(value.write),
                    errors: value.errors,
                    link_mbps: value.link_mbps,
                    up: value.up,
                    busy_pct: old
                        .and_then(|p| delta_rate(value.io_ms, p.io_ms, dt))
                        .map(|ms_per_s| (ms_per_s * 0.1).clamp(0.0, 100.0)),
                    temp_c: self
                        .read_temperature
                        .then(|| platform::disk_temperature_c(name))
                        .flatten(),
                }
            })
            .collect();
        devices.sort_by(|a, b| {
            volume(b)
                .total_cmp(&volume(a))
                .then_with(|| a.name.cmp(&b.name))
        });
        let total = Traffic {
            incoming: sum(devices.iter().filter_map(|d| d.rate.incoming)),
            outgoing: sum(devices.iter().filter_map(|d| d.rate.outgoing)),
        };
        (Some(devices), total)
    }
}
fn sum(mut values: impl Iterator<Item = f64>) -> Option<f64> {
    Some(values.next()? + values.sum::<f64>())
}
fn volume(d: &Device) -> f64 {
    d.rate.incoming.unwrap_or_default() + d.rate.outgoing.unwrap_or_default()
}
fn rates(c: Counters, old: Option<Counters>, dt: f64) -> Traffic {
    let Some(p) = old else {
        return Traffic::default();
    };
    Traffic {
        incoming: delta_rate(c.read, p.read, dt),
        outgoing: delta_rate(c.write, p.write, dt),
    }
}
pub(super) fn delta_rate(current: u64, previous: u64, dt: f64) -> Option<f64> {
    if dt <= 0. {
        return None;
    }
    Some(current.checked_sub(previous)? as f64 / dt)
}

pub struct Metrics {
    identity: Option<Arc<Identity>>,
    start: Instant,
    sampled_at: Option<Instant>,
    cpu: CpuSnapshot,
    hardware: Option<(Instant, Hardware)>,
    net: Devices,
    disk: Devices,
    tasks: TaskSampler,
    history: VecDeque<Arc<Sample>>,
}
impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}
impl Metrics {
    pub fn new() -> Self {
        Self {
            identity: None,
            start: Instant::now(),
            sampled_at: None,
            cpu: Default::default(),
            hardware: None,
            net: Default::default(),
            disk: Devices {
                read_temperature: true,
                ..Devices::default()
            },
            tasks: Default::default(),
            history: Default::default(),
        }
    }
    pub fn sample(&mut self) -> Snapshot {
        self.sample_with_tasks(false)
    }
    pub fn sample_with_tasks(&mut self, with_tasks: bool) -> Snapshot {
        let instant = Instant::now();
        let at = instant.duration_since(self.start).as_secs_f64();
        let dt = self
            .sampled_at
            .replace(instant)
            .map_or(0., |prev| instant.duration_since(prev).as_secs_f64());
        let cpu = platform::cpu();
        let usage = cpu
            .aggregate
            .zip(self.cpu.aggregate)
            .and_then(|(c, p)| c.usage(p));
        let core_freqs = platform::core_frequencies();
        let cores = cpu
            .cores
            .iter()
            .map(|(&id, &c)| {
                let u = self.cpu.cores.get(&id).and_then(|&p| c.usage(p));
                CoreLoad {
                    id,
                    busy: u.map(|v| v.busy),
                    kernel: u.map(|v| v.kernel),
                    wait: u.map(|v| v.wait),
                    freq_ghz: core_freqs.get(&id).copied(),
                }
            })
            .collect();
        let switches = cpu
            .switches
            .zip(self.cpu.switches)
            .and_then(|(c, p)| delta_rate(c, p, dt));
        let interrupts = cpu
            .interrupts
            .zip(self.cpu.interrupts)
            .and_then(|(c, p)| delta_rate(c, p, dt));
        let (interfaces, network) = self.net.sample(platform::network(), dt);
        let (disks, disk) = self.disk.sample(platform::disk(), dt);
        let memory = platform::memory();
        let gpus = super::gpu::collect_gpus();
        let (processes, tasks) = self.tasks.sample(with_tasks, dt);
        let sample = Sample {
            at,
            cpu: usage,
            cores,
            ram: memory.percent(),
            cached_pct: memory.cached_percent(),
            swap_pct: memory.swap_percent(),
            network,
            disk,
            gpus: super::gpu::to_samples(&gpus),
        };
        push_sample(&mut self.history, sample);
        if self
            .hardware
            .as_ref()
            .is_none_or(|(t, _)| instant.duration_since(*t).as_secs() >= 10)
        {
            self.hardware = Some((instant, platform::hardware()));
        }
        let hardware = self
            .hardware
            .as_ref()
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let (pressure, pressure_full) = platform::pressures();
        let host = Host {
            hardware,
            identity: self
                .identity
                .get_or_insert_with(|| Arc::new(platform::identity()))
                .clone(),
            uptime: platform::uptime(),
            load: platform::load_average(),
            processes,
            runnable: cpu.runnable,
            blocked: cpu.blocked,
            switches,
            interrupts,
            memory,
            pressure,
            pressure_full,
            gpus,
            interfaces,
            disks,
            tasks,
            history: self.history.iter().cloned().collect(),
        };
        self.cpu = cpu;
        host.snapshot(platform::SOURCE_LABEL, now())
    }
}
fn push_sample(history: &mut VecDeque<Arc<Sample>>, sample: Sample) {
    let cutoff = sample.at - WINDOW_SECONDS;
    while history.front().is_some_and(|s| s.at < cutoff) {
        history.pop_front();
    }
    if history.len() >= 61 {
        history.pop_front();
    }
    history.push_back(Arc::new(sample));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_churn_and_reset_do_not_create_traffic() {
        let counters = |rows: &[(&str, u64, u64)]| {
            Some(
                rows.iter()
                    .map(|&(n, read, write)| {
                        (
                            n.into(),
                            Counters {
                                read,
                                write,
                                ..Counters::default()
                            },
                        )
                    })
                    .collect(),
            )
        };
        let mut s = Devices::default();
        assert!(
            s.sample(counters(&[("a", 100, 70), ("b", 100, 100)]), 1.)
                .1
                .incoming
                .is_none()
        );
        let (_, rates) = s.sample(counters(&[("a", 160, 4), ("c", 9000, 8000)]), 2.);
        assert_eq!(rates.incoming, Some(30.));
        assert_eq!(rates.outgoing, None);
        let (_, rates) = s.sample(counters(&[("a", 160, 4)]), 1.);
        assert_eq!(rates.incoming, Some(0.));
        assert_eq!(rates.outgoing, Some(0.));
        s.sample(None, 1.);
        assert!(
            s.sample(counters(&[("a", 160, 4)]), 1.)
                .1
                .incoming
                .is_none()
        );
    }
    #[test]
    fn history_expires_by_elapsed_time_and_is_bounded() {
        let mut q = VecDeque::new();
        for i in 0..201 {
            push_sample(
                &mut q,
                Sample {
                    at: i as f64 / 2.,
                    ..Default::default()
                },
            );
        }
        assert_eq!(q.len(), 61);
        push_sample(
            &mut q,
            Sample {
                at: 190.,
                ..Default::default()
            },
        );
        assert_eq!(q.len(), 1);
    }
}
