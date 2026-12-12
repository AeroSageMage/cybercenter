use super::{Task, delta_rate};
use crate::model::sanitize;
use std::{collections::HashMap, fs};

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
fn stat_u64(f: &[&str], idx: usize) -> Option<u64> {
    f.get(idx)?.parse().ok()
}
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
fn task_cpu(c: Counter, previous: Option<&Counter>, dt: f64, hz: f64) -> Option<f64> {
    let old = previous.filter(|p| p.start == c.start)?;
    Some(100. * delta_rate(c.ticks, old.ticks, dt)? / hz)
}
#[derive(Default)]
pub(super) struct TaskSampler {
    previous: HashMap<u32, Counter>,
}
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
}
