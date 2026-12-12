//! Shared CPU and device counter types used by Linux and macOS collectors.
use super::CpuLoad;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub(super) struct CpuCounters {
    total: u64,
    idle: u64,
    kernel: u64,
    wait: u64,
}

impl CpuCounters {
    pub(super) fn new(total: u64, idle: u64, kernel: u64, wait: u64) -> Self {
        Self {
            total,
            idle,
            kernel,
            wait,
        }
    }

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
