use super::{CpuLoad, Identity, Memory};
use crate::model::sanitize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};

#[derive(Clone, Copy, Debug)]
pub(super) struct CpuCounters {
    total: u64,
    idle: u64,
    kernel: u64,
    wait: u64,
}
impl CpuCounters {
    pub(super) fn usage(self, old: Self) -> Option<CpuLoad> {
        let dt = self.total.checked_sub(old.total)?;
        if dt == 0 {
            return None;
        }
        let idle = self.idle.checked_sub(old.idle)?;
        let wait = self.wait.checked_sub(old.wait)?;
        let kernel = self.kernel.checked_sub(old.kernel)?;
        let pct = |n: u64| 100. * n.min(dt) as f64 / dt as f64;
        Some(CpuLoad {
            busy: pct(dt.checked_sub(idle + wait)?),
            kernel: pct(kernel),
            wait: pct(wait),
        })
    }
}
#[derive(Default)]
pub(super) struct CpuSnapshot {
    pub aggregate: Option<CpuCounters>,
    pub cores: BTreeMap<u32, CpuCounters>,
    pub switches: Option<u64>,
    pub interrupts: Option<u64>,
    pub runnable: Option<u64>,
    pub blocked: Option<u64>,
}
fn cpu_times(mut words: std::str::SplitWhitespace<'_>) -> Option<CpuCounters> {
    // Linux already includes guest and guest_nice in user and nice.
    let user: u64 = words.next()?.parse().ok()?;
    let nice: u64 = words.next()?.parse().ok()?;
    let system: u64 = words.next()?.parse().ok()?;
    let idle: u64 = words.next()?.parse().ok()?;
    let mut field = || words.next().unwrap_or("0").parse::<u64>().ok();
    let wait = field()?;
    let irq = field()?;
    let softirq = field()?;
    let steal = field()?;
    let kernel = system + irq + softirq;
    Some(CpuCounters {
        total: user + nice + idle + wait + kernel + steal,
        idle,
        kernel,
        wait,
    })
}
fn parse_cpu(text: &str) -> CpuSnapshot {
    let mut out = CpuSnapshot::default();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        match words.next().unwrap_or("") {
            "cpu" => out.aggregate = cpu_times(words),
            "ctxt" => out.switches = words.next().and_then(|s| s.parse().ok()),
            "intr" => out.interrupts = words.next().and_then(|s| s.parse().ok()),
            "procs_running" => out.runnable = words.next().and_then(|s| s.parse().ok()),
            "procs_blocked" => out.blocked = words.next().and_then(|s| s.parse().ok()),
            name => {
                if let Some(id) = name.strip_prefix("cpu").and_then(|s| s.parse().ok())
                    && let Some(c) = cpu_times(words)
                {
                    out.cores.insert(id, c);
                }
            }
        }
    }
    out
}

pub(super) fn cpu() -> CpuSnapshot {
    parse_cpu(&fs::read_to_string("/proc/stat").unwrap_or_default())
}
pub(super) fn identity() -> Identity {
    let tag = |path| sanitize(fs::read_to_string(path).unwrap_or_default().trim());
    let info = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let processor = info
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| matches!(key.trim(), "model name" | "Hardware" | "Processor"))
        .map(|(_, value)| sanitize(value.trim()))
        .unwrap_or_else(|| std::env::consts::ARCH.into());
    Identity {
        hostname: tag("/proc/sys/kernel/hostname"),
        kernel: tag("/proc/sys/kernel/osrelease"),
        processor,
    }
}
pub(super) fn core_frequencies() -> BTreeMap<u32, f64> {
    let mut out = BTreeMap::new();
    let Ok(dir) = fs::read_dir("/sys/devices/system/cpu") else {
        return out;
    };
    for entry in dir.filter_map(Result::ok) {
        let Some(name) = entry.file_name().into_string().ok() else {
            continue;
        };
        let Some(id) = name.strip_prefix("cpu").and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        if let Some(khz) = read_number(&entry.path().join("cpufreq/scaling_cur_freq"))
            && khz > 0.0
        {
            out.insert(id, khz / 1e6);
        }
    }
    out
}

fn parse_memory(text: &str) -> Memory {
    let mut m = Memory::default();
    for line in text.lines() {
        let Some((name, reading)) = line.split_once(':') else {
            continue;
        };
        let value = reading
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .and_then(|n| n.checked_mul(1024));
        apply_mem_field(&mut m, name, value);
    }
    m
}

fn apply_mem_field(m: &mut Memory, name: &str, value: Option<u64>) {
    let dst = match name {
        "MemTotal" => &mut m.total,
        "MemAvailable" => &mut m.available,
        "MemFree" => &mut m.free,
        "Buffers" => &mut m.buffers,
        "Cached" => &mut m.cached,
        "Active" => &mut m.active,
        "Inactive" => &mut m.inactive,
        "AnonPages" => &mut m.anon,
        "Shmem" => &mut m.shmem,
        "Slab" => &mut m.slab,
        "SReclaimable" => &mut m.reclaimable,
        "Dirty" => &mut m.dirty,
        "Writeback" => &mut m.writeback,
        "PageTables" => &mut m.page_tables,
        "SwapTotal" => &mut m.swap_total,
        "SwapFree" => &mut m.swap_free,
        "Zswapped" => &mut m.zswapped,
        _ => return,
    };
    *dst = value;
}
pub(super) fn memory() -> Memory {
    parse_memory(&fs::read_to_string("/proc/meminfo").unwrap_or_default())
}
pub(super) fn uptime() -> Option<u64> {
    let text = fs::read_to_string("/proc/uptime").ok()?;
    Some(text.split_whitespace().next()?.parse::<f64>().ok()? as u64)
}
pub(super) fn load_average() -> Option<[f64; 3]> {
    let raw = fs::read_to_string("/proc/loadavg").ok()?;
    let mut it = raw.split_whitespace();
    Some([
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    ])
}
fn pressure_prefix_avg10(raw: &str, prefix: &str) -> Option<f64> {
    raw.lines()
        .find_map(|line| line.strip_prefix(prefix))?
        .split_whitespace()
        .find_map(|v| v.strip_prefix("avg10="))?
        .parse()
        .ok()
}
#[cfg(test)]
fn pressure_avg10(raw: &str) -> Option<f64> {
    pressure_prefix_avg10(raw, "some ")
}
pub(super) fn pressures() -> ([Option<f64>; 3], [Option<f64>; 3]) {
    let keys = ["cpu", "memory", "io"];
    let raws: [Option<String>; 3] =
        keys.map(|k| fs::read_to_string(format!("/proc/pressure/{k}")).ok());
    let some = [
        raws[0]
            .as_deref()
            .and_then(|s| pressure_prefix_avg10(s, "some ")),
        raws[1]
            .as_deref()
            .and_then(|s| pressure_prefix_avg10(s, "some ")),
        raws[2]
            .as_deref()
            .and_then(|s| pressure_prefix_avg10(s, "some ")),
    ];
    let full = [
        raws[0]
            .as_deref()
            .and_then(|s| pressure_prefix_avg10(s, "full ")),
        raws[1]
            .as_deref()
            .and_then(|s| pressure_prefix_avg10(s, "full ")),
        raws[2]
            .as_deref()
            .and_then(|s| pressure_prefix_avg10(s, "full ")),
    ];
    (some, full)
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Counters {
    pub read: u64,
    pub write: u64,
    pub ops_read: u64,
    pub ops_write: u64,
    pub errors: Option<u64>,
    pub io_ms: u64,
    pub link_mbps: Option<u32>,
    pub up: Option<bool>,
}
pub(super) type DeviceCounters = BTreeMap<String, Counters>;

fn net_link_meta(name: &str) -> (Option<u32>, Option<bool>) {
    let base = std::path::Path::new("/sys/class/net").join(name);
    let speed = fs::read_to_string(base.join("speed"))
        .ok()
        .and_then(|s| s.trim().parse::<i32>().ok())
        .filter(|&v| v > 0)
        .map(|v| v as u32);
    let up = fs::read_to_string(base.join("operstate"))
        .ok()
        .map(|s| s.trim() == "up");
    (speed, up)
}

fn parse_netdev(text: &str) -> DeviceCounters {
    text.lines()
        .filter_map(|line| {
            let (name, fields) = line.rsplit_once(':')?;
            let name = name.trim();
            if name == "lo" {
                return None;
            }
            let f: Vec<u64> = fields
                .split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            let read = *f.first()?;
            let write = *f.get(8)?;
            let ops_read = f.get(1).copied().unwrap_or(0);
            let ops_write = f.get(9).copied().unwrap_or(0);
            let errs = f.get(2).copied().unwrap_or(0)
                + f.get(3).copied().unwrap_or(0)
                + f.get(10).copied().unwrap_or(0)
                + f.get(11).copied().unwrap_or(0);
            let (link_mbps, up) = net_link_meta(name);
            Some((
                sanitize(name),
                Counters {
                    read,
                    write,
                    ops_read,
                    ops_write,
                    errors: Some(errs),
                    io_ms: 0,
                    link_mbps,
                    up,
                },
            ))
        })
        .collect()
}
pub(super) fn network() -> Option<DeviceCounters> {
    Some(parse_netdev(&fs::read_to_string("/proc/net/dev").ok()?))
}
fn parse_disks(text: &str, whole: &BTreeSet<String>) -> DeviceCounters {
    text.lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let name = cols.nth(2)?;
            if !whole.contains(name) {
                return None;
            }
            let f: Vec<u64> = cols.filter_map(|s| s.parse().ok()).collect();
            let ops_read = *f.first()?;
            let read = f.get(2)?.checked_mul(512)?;
            let ops_write = f.get(4).copied().unwrap_or(0);
            let write = f.get(6)?.checked_mul(512)?;
            let io_ms = f.get(9).copied().unwrap_or(0);
            Some((
                sanitize(name),
                Counters {
                    read,
                    write,
                    ops_read,
                    ops_write,
                    errors: None,
                    io_ms,
                    link_mbps: None,
                    up: None,
                },
            ))
        })
        .collect()
}
pub(super) fn disk() -> Option<DeviceCounters> {
    let whole = fs::read_dir("/sys/block")
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with("loop") || name.starts_with("ram") || name.starts_with("fd") {
                return None;
            }
            let path = entry.path().canonicalize().ok()?;
            (!path.starts_with("/sys/devices/virtual")).then_some(name)
        })
        .collect();
    Some(parse_disks(
        &fs::read_to_string("/proc/diskstats").ok()?,
        &whole,
    ))
}

pub(super) fn hardware() -> super::Hardware {
    let khz = read_number(std::path::Path::new(
        "/sys/devices/system/cpu/cpufreq/policy0/scaling_cur_freq",
    ));
    let root = stat_mount("/");
    let mounts = collect_mounts(root);
    super::Hardware {
        cpu_celsius: cpu_temperature(),
        clock_ghz: khz.filter(|n| *n > 0.).map(|n| n / 1e6),
        root,
        mounts,
        sensors: all_thermal_sensors(),
    }
}
fn stat_mount(path: &str) -> Option<super::Filesystem> {
    let v = rustix::fs::statvfs(path).ok()?;
    let block = if v.f_frsize == 0 {
        v.f_bsize
    } else {
        v.f_frsize
    };
    Some(super::Filesystem {
        total: v.f_blocks.checked_mul(block)?,
        used: v.f_blocks.checked_sub(v.f_bfree)?.checked_mul(block)?,
        available: v.f_bavail.checked_mul(block)?,
    })
}
fn collect_mounts(root: Option<super::Filesystem>) -> Vec<super::MountInfo> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(fs) = root {
        seen.insert("/".to_owned());
        out.push(super::MountInfo {
            mount: "/".into(),
            fs,
        });
    }
    let raw = fs::read_to_string("/proc/mounts").unwrap_or_default();
    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let (Some(dev), Some(mnt)) = (parts.next(), parts.next()) else {
            continue;
        };
        if !dev.starts_with("/dev/") || seen.contains(mnt) || out.len() >= 6 {
            continue;
        }
        if let Some(fs) = stat_mount(mnt)
            && fs.total > 0
        {
            seen.insert(mnt.to_owned());
            out.push(super::MountInfo {
                mount: sanitize(mnt),
                fs,
            });
        }
    }
    out
}
fn all_thermal_sensors() -> Vec<super::ThermalSensor> {
    collect_hwmon_sensors(std::path::Path::new("/sys/class/hwmon"))
}

fn collect_hwmon_sensors(root: &std::path::Path) -> Vec<super::ThermalSensor> {
    let mut out = Vec::new();
    for dir in paths(root) {
        let driver = fs::read_to_string(dir.join("name"))
            .unwrap_or_default()
            .trim()
            .to_owned();
        for (index, input) in temp_inputs(&dir) {
            if let Some(sensor) = thermal_sensor(&dir, &driver, index, &input) {
                out.push(sensor);
            }
        }
    }
    out
}

fn temp_inputs(dir: &std::path::Path) -> Vec<(u32, std::path::PathBuf)> {
    let mut inputs: Vec<_> = paths(dir)
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?;
            let index = name
                .strip_prefix("temp")?
                .strip_suffix("_input")?
                .parse()
                .ok()?;
            Some((index, path))
        })
        .collect();
    inputs.sort_by_key(|(index, _)| *index);
    inputs
}

fn thermal_sensor(
    dir: &std::path::Path,
    driver: &str,
    index: u32,
    input: &std::path::Path,
) -> Option<super::ThermalSensor> {
    let val = read_number(input)?;
    if val <= 0.0 || val >= 150_000.0 {
        return None;
    }
    let lbl = fs::read_to_string(dir.join(format!("temp{index}_label")))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let label = match (driver.is_empty(), lbl) {
        (false, Some(l)) => sanitize(&format!("{driver}/{l}")),
        (_, Some(l)) => sanitize(&l),
        _ => sanitize(driver),
    };
    Some(super::ThermalSensor {
        label,
        celsius: val / 1000.0,
    })
}

pub(super) fn disk_temperature_c(dev_name: &str) -> Option<f64> {
    if dev_name.is_empty()
        || dev_name.contains('/')
        || dev_name.contains('\\')
        || dev_name.contains("..")
    {
        return None;
    }
    let dev = std::path::Path::new("/sys/block").join(dev_name);
    hwmon_temp1(&dev.join("device/hwmon"))
        .or_else(|| hwmon_temp1(&dev.join("device/device/hwmon")))
        .or_else(|| hwmon_temp1(&dev.join("device")))
        .map(|n| n / 1000.0)
}

fn hwmon_temp1(dir: &std::path::Path) -> Option<f64> {
    paths(dir)
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("hwmon"))
        })
        .find_map(|path| read_number(&path.join("temp1_input")))
}
fn read_number(path: &std::path::Path) -> Option<f64> {
    fs::read_to_string(path)
        .ok()?
        .trim()
        .parse::<i64>()
        .ok()
        .map(|n| n as f64)
}
fn paths(dir: &std::path::Path) -> impl Iterator<Item = std::path::PathBuf> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    entries.into_iter()
}
fn cpu_temperature() -> Option<f64> {
    let package = paths(std::path::Path::new("/sys/class/hwmon"))
        .filter_map(|path| package_temperature(&path))
        .reduce(f64::max);
    package
        .or_else(|| {
            paths(std::path::Path::new("/sys/class/thermal"))
                .filter_map(|zone| {
                    let label = fs::read_to_string(zone.join("type")).ok()?;
                    if !matches!(label.trim(), "x86_pkg_temp" | "cpu-thermal" | "cpu_thermal") {
                        return None;
                    }
                    read_number(&zone.join("temp"))
                })
                .reduce(f64::max)
        })
        .map(|n| n / 1000.)
}
fn package_temperature(dir: &std::path::Path) -> Option<f64> {
    let driver = fs::read_to_string(dir.join("name")).ok()?;
    if !matches!(driver.trim(), "coretemp" | "k10temp") {
        return None;
    }
    let mut package = None;
    let mut ccd = None;
    for path in paths(dir) {
        let Some(stem) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix("_label"))
        else {
            continue;
        };
        let Ok(label) = fs::read_to_string(&path) else {
            continue;
        };
        let Some(value) = read_number(&dir.join(format!("{stem}_input"))) else {
            continue;
        };
        if is_package_label(&label) {
            package = Some(package.map_or(value, |old| f64::max(old, value)));
        } else if label.trim().starts_with("Tccd") {
            ccd = Some(ccd.map_or(value, |old| f64::max(old, value)));
        }
    }
    package.or(ccd)
}

fn is_package_label(label: &str) -> bool {
    let label = label.trim();
    label.starts_with("Package id ") || label == "Tdie" || label == "Tctl"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_deltas_match_by_id_and_exclude_guest_ticks() {
        let old = parse_cpu("cpu 10 2 3 20 5 0 0 0 6 0\ncpu3 1 1 1 1\nctxt 42\n");
        let new = parse_cpu(
            "cpu 15 3 5 30 7 0 0 0 9 1\ncpu7 4 2 2 4\nprocs_running 4\nprocs_blocked 0\n",
        );
        let c = new
            .aggregate
            .unwrap()
            .usage(old.aggregate.unwrap())
            .unwrap();
        assert_eq!((c.busy, c.kernel, c.wait), (40., 10., 10.));
        assert!(
            old.aggregate
                .unwrap()
                .usage(new.aggregate.unwrap())
                .is_none()
        );
        assert!(old.cores.contains_key(&3) && new.cores.contains_key(&7));
        assert_eq!(
            (old.switches, new.runnable, new.blocked),
            (Some(42), Some(4), Some(0))
        );
    }
    #[test]
    fn memory_distinguishes_absent_from_zero_and_uses_bytes() {
        let m = parse_memory(
            "MemTotal: 100 kB\nMemAvailable: 25 kB\nCached: 10 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB",
        );
        assert_eq!(m.used(), Some(75 * 1024));
        assert_eq!(m.percent(), Some(75.));
        assert_eq!(m.swap_used(), Some(0));
        assert!(parse_memory("MemTotal: 100 kB").percent().is_none());
        assert_eq!(
            pressure_avg10("some avg60=2.00 avg10=0.00 total=12\nfull avg10=3.4"),
            Some(0.)
        );
        assert_eq!(pressure_avg10("full avg10=0.12"), None);
    }
    #[test]
    fn only_whole_disks_and_nonloopback_interfaces_contribute() {
        let entries = "8 0 sda 1 0 10 0 2 0 20 0\n8 1 sda1 1 0 100 0 1 0 100 0\n7 0 loop0 1 0 100 0 1 0 100 0";
        let disks = parse_disks(entries, &BTreeSet::from(["sda".into()]));
        assert_eq!(disks.len(), 1);
        assert_eq!((disks["sda"].read, disks["sda"].write), (5120, 10240));
        let net = parse_netdev(" lo: 10 1 0 0 0 0 0 0 30\n eth0: 100 0 0 0 0 0 0 0 200");
        assert_eq!(net.len(), 1);
        assert_eq!((net["eth0"].read, net["eth0"].write), (100, 200));
    }

    fn sysfs_fixture(name: &str) -> std::path::PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "cybercenter-linux-test-{}-{name}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file(dir: &std::path::Path, name: &str, contents: &str) {
        std::fs::write(dir.join(name), contents).unwrap();
    }

    #[test]
    fn k10temp_tctl_is_physical_and_tccd_is_only_a_fallback() {
        let tctl = sysfs_fixture("tctl");
        write_file(&tctl, "name", "k10temp\n");
        write_file(&tctl, "temp1_label", "Tctl\n");
        write_file(&tctl, "temp1_input", "61250\n");
        write_file(&tctl, "temp2_label", "Tccd1\n");
        write_file(&tctl, "temp2_input", "59000\n");
        assert_eq!(package_temperature(&tctl), Some(61250.0));
        std::fs::remove_dir_all(&tctl).unwrap();

        let ccd = sysfs_fixture("ccd");
        write_file(&ccd, "name", "k10temp\n");
        write_file(&ccd, "temp1_label", "Tccd1\n");
        write_file(&ccd, "temp1_input", "55000\n");
        write_file(&ccd, "temp2_label", "Tccd2\n");
        write_file(&ccd, "temp2_input", "58200\n");
        assert_eq!(package_temperature(&ccd), Some(58200.0));
        std::fs::remove_dir_all(&ccd).unwrap();
    }

    #[test]
    fn hwmon_enumerates_all_temp_inputs_in_numeric_order() {
        let root = sysfs_fixture("hwmon-root");
        let hwmon = root.join("hwmon2");
        std::fs::create_dir_all(&hwmon).unwrap();
        write_file(&hwmon, "name", "k10temp\n");
        write_file(&hwmon, "temp1_label", "Tctl\n");
        write_file(&hwmon, "temp1_input", "41000\n");
        write_file(&hwmon, "temp10_label", "Composite\n");
        write_file(&hwmon, "temp10_input", "38000\n");
        write_file(&hwmon, "temp2_label", "Tccd1\n");
        write_file(&hwmon, "temp2_input", "55000\n");
        write_file(&hwmon, "temp3_label", "Broken\n");
        write_file(&hwmon, "temp3_input", "not-a-number\n");

        let sensors = collect_hwmon_sensors(&root);
        let labels: Vec<_> = sensors.iter().map(|s| s.label.as_str()).collect();
        let temps: Vec<_> = sensors.iter().map(|s| s.celsius).collect();
        assert_eq!(
            labels,
            ["k10temp/Tctl", "k10temp/Tccd1", "k10temp/Composite"]
        );
        assert_eq!(temps, [41.0, 55.0, 38.0]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
