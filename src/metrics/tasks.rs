use super::{Task, delta_rate};
use crate::model::sanitize;
use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::fs;

#[derive(Clone, Copy)]
struct Counter {
    start: u64,
    ticks: u64,
}
struct Process {
    name: String,
    state: char,
    ppid: u32,
    threads: u32,
    counter: Counter,
    rss: Option<u64>,
}
#[cfg(any(test, target_os = "linux"))]
fn stat_u64(f: &[&str], idx: usize) -> Option<u64> {
    f.get(idx)?.parse().ok()
}
#[cfg(any(test, target_os = "linux"))]
fn parse_stat(line: &str, page: u64) -> Option<Process> {
    let (_, body) = line.split_once('(')?;
    // comm may itself contain parentheses, whitespace and newlines.
    let (name, fields) = body.rsplit_once(')')?;
    let f: Vec<&str> = fields.split_whitespace().collect();
    let state = f.first()?.chars().next().unwrap_or('?');
    let ppid = stat_u64(&f, 1).unwrap_or(0) as u32;
    let user = stat_u64(&f, 11)?;
    let system = stat_u64(&f, 12)?;
    let threads = stat_u64(&f, 17).unwrap_or(1) as u32;
    let start = stat_u64(&f, 19)?; // field 22, starttime since boot
    let rss = stat_u64(&f, 21).and_then(|r| r.checked_mul(page));
    Some(Process {
        name: sanitize(name),
        state,
        ppid,
        threads,
        counter: Counter {
            start,
            ticks: user.saturating_add(system),
        },
        rss,
    })
}
#[cfg(target_os = "linux")]
fn read_cmdline(pid: u32, fallback: &str) -> String {
    let Ok(raw) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return fallback.to_owned();
    };
    if raw.is_empty() {
        return fallback.to_owned();
    }
    let text: String = raw
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s))
        .collect::<Vec<_>>()
        .join(" ");
    let clean = sanitize(text.trim());
    if clean.is_empty() {
        fallback.to_owned()
    } else {
        clean.chars().take(120).collect()
    }
}
#[cfg(any(test, target_os = "linux"))]
fn task_cpu(c: Counter, previous: Option<&Counter>, dt: f64, hz: f64) -> Option<f64> {
    let old = previous.filter(|p| p.start == c.start)?;
    Some(100. * delta_rate(c.ticks, old.ticks, dt)? / hz)
}
/// One-core CPU percent from Mach absolute ticks (`pti_total_user` + `pti_total_system`).
#[cfg(any(test, target_os = "macos"))]
fn macos_cpu_percent(
    current: Counter,
    previous: Option<&Counter>,
    dt: f64,
    numer: u32,
    denom: u32,
) -> Option<f64> {
    let old = previous.filter(|prior| prior.start == current.start)?;
    let now = mach_ticks_to_ns(current.ticks, numer, denom)?;
    let then = mach_ticks_to_ns(old.ticks, numer, denom)?;
    Some(100. * delta_rate(now, then, dt)? / 1_000_000_000.)
}
#[cfg(any(test, target_os = "macos"))]
fn mach_ticks_to_ns(ticks: u64, numer: u32, denom: u32) -> Option<u64> {
    let denom = u64::from(denom);
    if denom == 0 {
        return None;
    }
    ticks.checked_mul(u64::from(numer))?.checked_div(denom)
}
#[derive(Default)]
pub(super) struct TaskSampler {
    previous: HashMap<u32, Counter>,
}
#[cfg(target_os = "linux")]
impl TaskSampler {
    pub(super) fn sample(&mut self, details: bool, dt: f64) -> (Option<usize>, Vec<Task>) {
        let previous = std::mem::take(&mut self.previous);
        let Ok(dir) = fs::read_dir("/proc") else {
            return (None, Vec::new());
        };
        let pids = dir
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok());
        if !details {
            return (Some(pids.count()), Vec::new());
        }
        let page = rustix::param::page_size() as u64;
        let hz = rustix::param::clock_ticks_per_second() as f64;
        let mut tasks = Vec::new();
        let mut count = 0;
        for pid in pids {
            count += 1;
            let Ok(stat) = fs::read(format!("/proc/{pid}/stat")) else {
                continue;
            };
            let Some(p) = parse_stat(&String::from_utf8_lossy(&stat), page) else {
                continue;
            };
            let cpu = task_cpu(p.counter, previous.get(&pid), dt, hz);
            self.previous.insert(pid, p.counter);
            tasks.push(Task {
                pid,
                ppid: p.ppid,
                state: p.state,
                threads: p.threads,
                cmdline: String::new(),
                name: p.name,
                cpu,
                rss: p.rss,
            });
        }
        tasks.sort_unstable_by(|a, b| {
            b.cpu
                .unwrap_or(-1.)
                .total_cmp(&a.cpu.unwrap_or(-1.))
                .then_with(|| b.rss.cmp(&a.rss))
                .then_with(|| a.pid.cmp(&b.pid))
        });
        tasks.truncate(64);
        for t in &mut tasks {
            t.cmdline = read_cmdline(t.pid, &t.name);
        }
        (Some(count), tasks)
    }
}
#[cfg(target_os = "macos")]
impl TaskSampler {
    pub(super) fn sample(&mut self, details: bool, dt: f64) -> (Option<usize>, Vec<Task>) {
        let previous = std::mem::take(&mut self.previous);
        let Some(pids) = list_pids() else {
            return (None, Vec::new());
        };
        if !details {
            return (Some(pids.len()), Vec::new());
        }
        let scale = mach_timebase().unwrap_or((0, 0));
        let tasks = collect_tasks(self, &pids, &previous, dt, scale);
        (Some(pids.len()), tasks)
    }
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
impl TaskSampler {
    pub(super) fn sample(&mut self, _details: bool, _dt: f64) -> (Option<usize>, Vec<Task>) {
        self.previous.clear();
        (None, Vec::new())
    }
}
#[cfg(target_os = "macos")]
fn list_pids() -> Option<Vec<i32>> {
    // SAFETY: a null buffer with a zero size is the documented process-count query.
    let needed = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if needed <= 0 {
        return None;
    }
    let capacity = usize::try_from(needed).ok()? + 32;
    let mut pids = vec![0i32; capacity];
    let bytes = i32::try_from(capacity * std::mem::size_of::<i32>()).ok()?;
    // SAFETY: `pids` is a writable buffer of `bytes` bytes.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast::<libc::c_void>(), bytes) };
    if count <= 0 {
        return None;
    }
    let count = usize::try_from(count).ok()?.min(pids.len());
    pids.truncate(count);
    pids.retain(|pid| *pid > 0);
    Some(pids)
}
#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn mach_timebase() -> Option<(u32, u32)> {
    let mut info = libc::mach_timebase_info { numer: 0, denom: 0 };
    // SAFETY: `info` is a valid `mach_timebase_info` out-pointer.
    let rc = unsafe { libc::mach_timebase_info(&mut info) };
    if rc != 0 || info.denom == 0 {
        return None;
    }
    Some((info.numer, info.denom))
}
#[cfg(target_os = "macos")]
fn collect_tasks(
    sampler: &mut TaskSampler,
    pids: &[i32],
    previous: &HashMap<u32, Counter>,
    dt: f64,
    scale: (u32, u32),
) -> Vec<Task> {
    let mut tasks = Vec::new();
    for &pid in pids {
        if let Some(task) = one_task(sampler, pid, previous, dt, scale) {
            tasks.push(task);
        }
    }
    keep_top_tasks(&mut tasks);
    for task in &mut tasks {
        task.cmdline = read_pidpath(task.pid, &task.name);
    }
    tasks
}
#[cfg(target_os = "macos")]
fn one_task(
    sampler: &mut TaskSampler,
    pid: i32,
    previous: &HashMap<u32, Counter>,
    dt: f64,
    scale: (u32, u32),
) -> Option<Task> {
    let pid_u = u32::try_from(pid).ok()?;
    let process = read_task(pid)?;
    let cpu = macos_cpu_percent(process.counter, previous.get(&pid_u), dt, scale.0, scale.1);
    sampler.previous.insert(pid_u, process.counter);
    Some(Task {
        pid: pid_u,
        ppid: process.ppid,
        state: process.state,
        threads: process.threads,
        cmdline: String::new(),
        name: process.name,
        cpu,
        rss: process.rss,
    })
}
#[cfg(target_os = "macos")]
fn keep_top_tasks(tasks: &mut Vec<Task>) {
    tasks.sort_unstable_by(|a, b| {
        b.cpu
            .unwrap_or(-1.)
            .total_cmp(&a.cpu.unwrap_or(-1.))
            .then_with(|| b.rss.cmp(&a.rss))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    tasks.truncate(64);
}
#[cfg(target_os = "macos")]
fn read_task(pid: i32) -> Option<Process> {
    if pid <= 0 {
        return None;
    }
    let info = taskallinfo(pid)?;
    Some(process_from_info(&info))
}
#[cfg(target_os = "macos")]
fn taskallinfo(pid: i32) -> Option<libc::proc_taskallinfo> {
    let mut info = unsafe { std::mem::zeroed::<libc::proc_taskallinfo>() };
    let size = i32::try_from(std::mem::size_of::<libc::proc_taskallinfo>()).ok()?;
    // SAFETY: `info` is writable, zeroed, and `size` is its byte length.
    let wrote = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTASKALLINFO,
            0,
            std::ptr::from_mut(&mut info).cast::<libc::c_void>(),
            size,
        )
    };
    (wrote == size).then_some(info)
}
#[cfg(target_os = "macos")]
fn process_from_info(info: &libc::proc_taskallinfo) -> Process {
    let ticks = info
        .ptinfo
        .pti_total_user
        .saturating_add(info.ptinfo.pti_total_system);
    Process {
        name: task_name(&info.pbsd.pbi_name, &info.pbsd.pbi_comm),
        state: proc_state(info.pbsd.pbi_status),
        ppid: info.pbsd.pbi_ppid,
        threads: thread_count(info.ptinfo.pti_threadnum),
        counter: Counter {
            start: start_us(info.pbsd.pbi_start_tvsec, info.pbsd.pbi_start_tvusec),
            ticks,
        },
        rss: Some(info.ptinfo.pti_resident_size),
    }
}
#[cfg(target_os = "macos")]
fn task_name(name: &[libc::c_char], comm: &[libc::c_char]) -> String {
    let name = c_chars_to_string(name);
    if name.is_empty() {
        c_chars_to_string(comm)
    } else {
        name
    }
}
#[cfg(target_os = "macos")]
fn c_chars_to_string(bytes: &[libc::c_char]) -> String {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    let owned: Vec<u8> = bytes[..end].iter().map(|byte| *byte as u8).collect();
    sanitize(&String::from_utf8_lossy(&owned))
}
#[cfg(target_os = "macos")]
fn proc_state(status: u32) -> char {
    match status {
        1 => 'I',
        2 => 'R',
        3 => 'S',
        4 => 'T',
        5 => 'Z',
        _ => '?',
    }
}
#[cfg(target_os = "macos")]
fn thread_count(raw: i32) -> u32 {
    u32::try_from(raw.max(0)).unwrap_or(0)
}
#[cfg(target_os = "macos")]
fn start_us(sec: u64, usec: u64) -> u64 {
    sec.saturating_mul(1_000_000).saturating_add(usec)
}
#[cfg(target_os = "macos")]
fn read_pidpath(pid: u32, fallback: &str) -> String {
    let Ok(pid) = i32::try_from(pid) else {
        return fallback.to_owned();
    };
    let mut buf = vec![0u8; 4096];
    let Some(cap) = u32::try_from(buf.len()).ok() else {
        return fallback.to_owned();
    };
    // SAFETY: `buf` is writable and `cap` is its length in bytes.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast::<libc::c_void>(), cap) };
    path_text(&buf, n).unwrap_or_else(|| fallback.to_owned())
}
#[cfg(target_os = "macos")]
fn path_text(buf: &[u8], n: i32) -> Option<String> {
    let n = usize::try_from(n).ok()?.min(buf.len());
    if n == 0 {
        return None;
    }
    let end = buf[..n].iter().position(|byte| *byte == 0).unwrap_or(n);
    let clean = sanitize(String::from_utf8_lossy(&buf[..end]).trim());
    if clean.is_empty() {
        return None;
    }
    Some(clean.chars().take(120).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_linux_stat_names_and_rejects_recycled_pids() {
        let line = "17 (worker ) pool) S 1 2 3 4 5 6 7 8 9 10 180 20 13 14 15 16 17 18 876 20 12";
        let p = parse_stat(line, 4096).unwrap();
        assert_eq!(p.name, "worker ) pool");
        assert_eq!(p.rss, Some(12 * 4096));
        assert_eq!(p.counter.start, 876);
        assert_eq!(
            task_cpu(
                p.counter,
                Some(&Counter {
                    start: 876,
                    ticks: 50
                }),
                1.,
                100.
            ),
            Some(150.)
        );
        assert!(
            task_cpu(
                p.counter,
                Some(&Counter {
                    start: 875,
                    ticks: 50
                }),
                1.,
                100.
            )
            .is_none()
        );
    }
    #[test]
    fn macos_cpu_percent_applies_mach_timebase_and_rejects_recycled_pids() {
        let now = Counter {
            start: 5,
            ticks: 24_000_000,
        };
        let same = Counter { start: 5, ticks: 0 };
        assert_eq!(macos_cpu_percent(now, Some(&same), 1., 125, 3), Some(100.));
        assert_eq!(macos_cpu_percent(now, Some(&same), 2., 125, 3), Some(50.));
        let half = Counter {
            start: 9,
            ticks: 500_000_000,
        };
        let zero = Counter { start: 9, ticks: 0 };
        assert_eq!(macos_cpu_percent(half, Some(&zero), 1., 1, 1), Some(50.));
        let busy = Counter {
            start: 9,
            ticks: 1_000_000_000,
        };
        assert_eq!(macos_cpu_percent(busy, Some(&zero), 0.5, 1, 1), Some(200.));
        let recycled = Counter { start: 4, ticks: 0 };
        assert!(macos_cpu_percent(now, Some(&recycled), 1., 125, 3).is_none());
        assert!(macos_cpu_percent(now, None, 1., 125, 3).is_none());
        assert!(macos_cpu_percent(now, Some(&same), 0., 125, 3).is_none());
        assert!(macos_cpu_percent(now, Some(&same), 1., 125, 0).is_none());
        let later = Counter {
            start: 5,
            ticks: 24_000_001,
        };
        assert!(macos_cpu_percent(now, Some(&later), 1., 125, 3).is_none());
    }
}
