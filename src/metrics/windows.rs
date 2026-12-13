//! Windows host metrics. Only the Win32 calls need windows-sys, so the counter
//! conversions and parsers can also be exercised on Linux.
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use super::{
    Filesystem, Hardware, Memory, MountInfo,
    types::{Counters, CpuCounters, CpuSnapshot},
};
use crate::model::sanitize;
use std::collections::BTreeMap;

#[cfg(target_os = "windows")]
use super::{Identity, types::DeviceCounters};
#[cfg(target_os = "windows")]
use std::ptr;
#[cfg(target_os = "windows")]
use windows_sys::{
    Wdk::System::SystemInformation::{
        NtQuerySystemInformation, SystemProcessorPerformanceInformation,
    },
    Win32::{
        Foundation::{CloseHandle, ERROR_SUCCESS, INVALID_HANDLE_VALUE},
        NetworkManagement::{
            IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2},
            Ndis::IfOperStatusUp,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, GetDriveTypeW,
            GetLogicalDriveStringsW, OPEN_EXISTING,
        },
        System::{
            IO::DeviceIoControl,
            Ioctl::{DISK_PERFORMANCE, IOCTL_DISK_PERFORMANCE},
            Power::{CallNtPowerInformation, PROCESSOR_POWER_INFORMATION, ProcessorInformation},
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW},
            SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount},
            WindowsProgramming::{DRIVE_FIXED, SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION},
        },
    },
};

pub(super) const SOURCE_LABEL: &str = "windows-win32";

#[cfg(target_os = "windows")]
fn processor_buffer<T: Default + Clone>() -> Option<(Vec<T>, u32)> {
    let count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } as usize;
    let bytes = count.checked_mul(size_of::<T>())?;
    let len = u32::try_from(bytes).ok()?;
    (count > 0 && bytes <= isize::MAX as usize).then(|| (vec![T::default(); count], len))
}

#[cfg(target_os = "windows")]
pub(super) fn cpu() -> CpuSnapshot {
    let Some((mut rows, bytes)) = processor_buffer::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>()
    else {
        return CpuSnapshot::default();
    };
    let mut written = 0;
    // The vector is aligned for the SDK struct and sized in whole records.
    let status = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            rows.as_mut_ptr().cast(),
            bytes,
            &mut written,
        )
    };
    let stride = size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>() as u32;
    if status < 0 || written > bytes || !written.is_multiple_of(stride) {
        return CpuSnapshot::default();
    }
    rows.truncate((written / stride) as usize);
    cpu_snapshot(rows.iter().map(|row| CpuTimes {
        user: row.UserTime,
        kernel: row.KernelTime,
        idle: row.IdleTime,
        // The public SDK names the native InterruptCount field Reserved2.
        interrupts: row.Reserved2,
    }))
}

struct CpuTimes {
    user: i64,
    kernel: i64,
    idle: i64,
    interrupts: u32,
}

fn cpu_snapshot(rows: impl IntoIterator<Item = CpuTimes>) -> CpuSnapshot {
    let mut snap = CpuSnapshot::default();
    let (mut total, mut idle, mut kernel, mut interrupts) = (0u64, 0u64, 0u64, 0u64);
    for (id, row) in rows.into_iter().enumerate() {
        // KernelTime already includes IdleTime. Subtract per core before summing.
        let resting = row.idle.max(0) as u64;
        let system = (row.kernel.max(0) as u64).saturating_sub(resting);
        let ticks = (row.user.max(0) as u64)
            .saturating_add(system)
            .saturating_add(resting);
        snap.cores
            .insert(id as u32, CpuCounters::new(ticks, resting, system, 0));
        total = total.saturating_add(ticks);
        idle = idle.saturating_add(resting);
        kernel = kernel.saturating_add(system);
        interrupts = interrupts.saturating_add(u64::from(row.interrupts));
    }
    if !snap.cores.is_empty() {
        snap.aggregate = Some(CpuCounters::new(total, idle, kernel, 0));
        snap.interrupts = Some(interrupts);
    }
    snap
}

#[cfg(target_os = "windows")]
pub(super) fn core_frequencies() -> BTreeMap<u32, f64> {
    let Some((mut rows, bytes)) = processor_buffer::<PROCESSOR_POWER_INFORMATION>() else {
        return BTreeMap::new();
    };
    let status = unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            ptr::null(),
            0,
            rows.as_mut_ptr().cast(),
            bytes,
        )
    };
    if status < 0 {
        return BTreeMap::new();
    }
    frequencies(rows.iter().map(|row| (row.Number, row.CurrentMhz)))
}

fn frequencies(rows: impl Iterator<Item = (u32, u32)>) -> BTreeMap<u32, f64> {
    rows.filter(|&(_, mhz)| mhz > 0)
        .map(|(id, mhz)| (id, f64::from(mhz) / 1000.))
        .collect()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn wide_text(buf: &[u16]) -> Option<String> {
    let end = buf.iter().position(|&unit| unit == 0).unwrap_or(buf.len());
    let text = sanitize(String::from_utf16_lossy(&buf[..end]).trim());
    (!text.is_empty()).then_some(text)
}

fn registry_text(buf: &[u16], bytes: u32) -> Option<String> {
    if !bytes.is_multiple_of(2) {
        return None;
    }
    wide_text(buf.get(..bytes as usize / 2)?)
}

#[cfg(target_os = "windows")]
const CURRENT_VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

#[cfg(target_os = "windows")]
fn registry_string(key: &str, name: &str) -> Option<String> {
    let key = wide(key);
    let name = wide(name);
    let mut buf = [0u16; 512];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    registry_text(&buf, bytes)
}

#[cfg(target_os = "windows")]
fn build_revision() -> Option<u32> {
    let key = wide(CURRENT_VERSION);
    let name = wide("UBR");
    let mut revision = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            ptr::from_mut(&mut revision).cast(),
            &mut bytes,
        )
    };
    (status == ERROR_SUCCESS && bytes == size_of::<u32>() as u32).then_some(revision)
}

fn normalize_windows_product(product: String, build: Option<&str>) -> String {
    let is_win11 = build
        .and_then(|b| b.trim().parse::<u32>().ok())
        .is_some_and(|n| n >= 22_000);
    if is_win11 && let Some(rest) = product.strip_prefix("Windows 10") {
        format!("Windows 11{rest}")
    } else {
        product
    }
}

fn kernel_label(product: Option<String>, build: Option<String>, revision: Option<u32>) -> String {
    let product = normalize_windows_product(
        product.unwrap_or_else(|| "Windows".into()),
        build.as_deref(),
    );
    match (build, revision) {
        (Some(build), Some(rev)) => format!("{product} (build {build}.{rev})"),
        (Some(build), None) => format!("{product} (build {build})"),
        (None, _) => product,
    }
}

#[cfg(target_os = "windows")]
pub(super) fn identity() -> Identity {
    Identity {
        hostname: sanitize(std::env::var("COMPUTERNAME").unwrap_or_default().trim()),
        kernel: kernel_label(
            registry_string(CURRENT_VERSION, "ProductName"),
            registry_string(CURRENT_VERSION, "CurrentBuildNumber"),
            build_revision(),
        ),
        processor: registry_string(
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "ProcessorNameString",
        )
        .unwrap_or_else(|| std::env::consts::ARCH.into()),
    }
}

#[cfg(target_os = "windows")]
pub(super) fn memory() -> Memory {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return Memory::default();
    }
    memory_status(
        status.ullTotalPhys,
        status.ullAvailPhys,
        status.ullTotalPageFile,
        status.ullAvailPageFile,
    )
}

fn memory_status(total: u64, available: u64, page_total: u64, page_available: u64) -> Memory {
    let swap_total = page_total.saturating_sub(total);
    Memory {
        total: Some(total),
        available: Some(available),
        swap_total: Some(swap_total),
        swap_free: Some(page_available.saturating_sub(available).min(swap_total)),
        ..Memory::default()
    }
}

#[cfg(target_os = "windows")]
pub(super) fn uptime() -> Option<u64> {
    Some(unsafe { GetTickCount64() } / 1000)
}

pub(super) fn load_average() -> Option<[f64; 3]> {
    None
}

pub(super) fn pressures() -> ([Option<f64>; 3], [Option<f64>; 3]) {
    ([None; 3], [None; 3])
}

pub(super) fn disk_temperature_c(_name: &str) -> Option<f64> {
    None
}

#[derive(Clone, Copy, Default)]
struct InterfaceTraffic {
    octets: u64,
    unicast: u64,
    non_unicast: u64,
    errors: u64,
}

fn interface(
    kind: u32,
    filter: bool,
    alias: &[u16],
    up: bool,
    speed: u64,
    rx: InterfaceTraffic,
    tx: InterfaceTraffic,
) -> Option<(String, Counters)> {
    const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
    if kind == IF_TYPE_SOFTWARE_LOOPBACK || filter {
        return None;
    }
    let name = wide_text(alias)?;
    let counters = Counters {
        read: rx.octets,
        write: tx.octets,
        ops_read: rx.unicast.saturating_add(rx.non_unicast),
        ops_write: tx.unicast.saturating_add(tx.non_unicast),
        errors: Some(rx.errors.saturating_add(tx.errors)),
        link_mbps: u32::try_from(speed / 1_000_000).ok().filter(|&n| n > 0),
        up: Some(up),
        ..Counters::default()
    };
    Some((name, counters))
}

#[cfg(target_os = "windows")]
struct InterfaceTable(*mut MIB_IF_TABLE2);

#[cfg(target_os = "windows")]
impl Drop for InterfaceTable {
    fn drop(&mut self) {
        unsafe { FreeMibTable(self.0.cast()) };
    }
}

#[cfg(target_os = "windows")]
pub(super) fn network() -> Option<DeviceCounters> {
    let mut table = ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) } != ERROR_SUCCESS || table.is_null() {
        return None;
    }
    let _owner = InterfaceTable(table);
    // GetIfTable2 allocates NumEntries rows. Take the raw address so the
    // one-element SDK placeholder never becomes a Rust array reference.
    let count = unsafe { (*table).NumEntries } as usize;
    let header = std::mem::offset_of!(MIB_IF_TABLE2, Table);
    if count > (isize::MAX as usize - header) / size_of::<MIB_IF_ROW2>() {
        return None;
    }
    let mut devices = DeviceCounters::new();
    for i in 0..count {
        let row = unsafe { &*ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>().add(i) };
        // Bit 1 of InterfaceAndOperStatusFlags is FilterInterface (NDIS LWF shims).
        let is_filter = (row.InterfaceAndOperStatusFlags._bitfield & 0x02) != 0;
        if let Some((name, counters)) = interface(
            row.Type,
            is_filter,
            &row.Alias,
            row.OperStatus == IfOperStatusUp,
            row.TransmitLinkSpeed,
            InterfaceTraffic {
                octets: row.InOctets,
                unicast: row.InUcastPkts,
                non_unicast: row.InNUcastPkts,
                errors: row.InErrors,
            },
            InterfaceTraffic {
                octets: row.OutOctets,
                unicast: row.OutUcastPkts,
                non_unicast: row.OutNUcastPkts,
                errors: row.OutErrors,
            },
        ) {
            devices.insert(name, counters);
        }
    }
    Some(devices)
}

fn disk_counters(
    read: i64,
    written: i64,
    reads: u32,
    writes: u32,
    read_time: i64,
    write_time: i64,
) -> Option<Counters> {
    // Both times are in 100 ns units. Combine before rounding to milliseconds.
    let time = u64::try_from(read_time).ok()? + u64::try_from(write_time).ok()?;
    Some(Counters {
        read: u64::try_from(read).ok()?,
        write: u64::try_from(written).ok()?,
        ops_read: reads.into(),
        ops_write: writes.into(),
        io_ms: time / 10_000,
        ..Counters::default()
    })
}

#[cfg(target_os = "windows")]
fn physical_drive(index: u32) -> Option<(String, Counters)> {
    let name = format!("PhysicalDrive{index}");
    let path = wide(&format!(r"\\.\{name}"));
    let mut perf = DISK_PERFORMANCE::default();
    let len = size_of::<DISK_PERFORMANCE>() as u32;
    let mut written = 0;
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // Synchronous IOCTL. Close the handle before checking either result.
    let ok = unsafe {
        let ok = DeviceIoControl(
            handle,
            IOCTL_DISK_PERFORMANCE,
            ptr::null(),
            0,
            ptr::from_mut(&mut perf).cast(),
            len,
            &mut written,
            ptr::null_mut(),
        );
        CloseHandle(handle);
        ok
    };
    if ok == 0 || written != len {
        return None;
    }
    let counters = disk_counters(
        perf.BytesRead,
        perf.BytesWritten,
        perf.ReadCount,
        perf.WriteCount,
        perf.ReadTime,
        perf.WriteTime,
    )?;
    Some((name, counters))
}

#[cfg(target_os = "windows")]
pub(super) fn disk() -> Option<DeviceCounters> {
    let drives: DeviceCounters = (0..8).filter_map(physical_drive).collect();
    (!drives.is_empty()).then_some(drives)
}

fn drive_roots(buf: &[u16]) -> impl Iterator<Item = &[u16]> {
    // Keep the terminator for GetDriveTypeW and GetDiskFreeSpaceExW.
    buf.split_inclusive(|&unit| unit == 0)
        .take_while(|root| root.len() > 1 && root.last() == Some(&0))
}

fn mount_info(root: &[u16], total: u64, free: u64, available: u64) -> Option<MountInfo> {
    if total == 0 {
        return None;
    }
    Some(MountInfo {
        mount: wide_text(root)?,
        fs: Filesystem {
            total,
            used: total.saturating_sub(free),
            available,
        },
    })
}

#[cfg(target_os = "windows")]
fn fixed_mount(root: &[u16]) -> Option<MountInfo> {
    if root.last() != Some(&0) || unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return None;
    }
    let (mut available, mut total, mut free) = (0, 0, 0);
    if unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut available, &mut total, &mut free) } == 0 {
        return None;
    }
    mount_info(root, total, free, available)
}

#[cfg(target_os = "windows")]
fn fixed_mounts() -> Vec<MountInfo> {
    // At most 26 drive letters, each "C:\" plus a NUL, then the list terminator.
    let mut buf = [0u16; 26 * 4 + 1];
    let len = unsafe { GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) } as usize;
    if len >= buf.len() {
        return Vec::new();
    }
    drive_roots(&buf[..len]).filter_map(fixed_mount).collect()
}

fn hardware_from(
    clocks: &BTreeMap<u32, f64>,
    mut mounts: Vec<MountInfo>,
    system_drive: &str,
) -> Hardware {
    let system = system_drive.trim_end_matches('\\');
    let root = mounts
        .iter()
        .find(|info| {
            info.mount
                .trim_end_matches('\\')
                .eq_ignore_ascii_case(system)
        })
        .map(|info| info.fs);
    mounts.truncate(6);
    Hardware {
        clock_ghz: (!clocks.is_empty()).then(|| clocks.values().sum::<f64>() / clocks.len() as f64),
        root,
        mounts,
        ..Hardware::default()
    }
}

#[cfg(target_os = "windows")]
pub(super) fn hardware() -> Hardware {
    hardware_from(
        &core_frequencies(),
        fixed_mounts(),
        &std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_includes_idle_and_interrupts_sum_across_cores() {
        let snap = cpu_snapshot([
            CpuTimes {
                user: 20,
                kernel: 80,
                idle: 70,
                interrupts: u32::MAX,
            },
            CpuTimes {
                user: 0,
                kernel: 100,
                idle: 100,
                interrupts: 9,
            },
        ]);
        let zero = CpuCounters::new(0, 0, 0, 0);
        let first = snap.cores[&0].usage(zero).unwrap();
        assert_eq!((first.busy, first.kernel, first.wait), (30., 10., 0.));
        let second = snap.cores[&1].usage(zero).unwrap();
        assert_eq!((second.busy, second.kernel), (0., 0.));
        let all = snap.aggregate.unwrap().usage(zero).unwrap();
        assert_eq!((all.busy, all.kernel, all.wait), (15., 5., 0.));
        assert_eq!(snap.interrupts, Some(u64::from(u32::MAX) + 9));
    }

    #[test]
    fn cpu_usage_tracks_interval_deltas_and_rejects_counter_resets() {
        let sample = |user, kernel, idle| {
            cpu_snapshot([CpuTimes {
                user,
                kernel,
                idle,
                interrupts: 0,
            }])
            .aggregate
            .unwrap()
        };
        let before = sample(100, 900, 800);
        let after = sample(130, 970, 850);
        let load = after.usage(before).unwrap();
        assert_eq!((load.busy, load.kernel, load.wait), (50., 20., 0.));
        assert!(after.usage(after).is_none());
        assert!(before.usage(after).is_none());
    }

    #[test]
    fn cpu_saturates_each_kernel_before_aggregation_and_handles_missing_rows() {
        let snap = cpu_snapshot([
            CpuTimes {
                user: 25,
                kernel: 50,
                idle: 75,
                interrupts: 0,
            },
            CpuTimes {
                user: 0,
                kernel: 100,
                idle: 50,
                interrupts: 0,
            },
        ]);
        let zero = CpuCounters::new(0, 0, 0, 0);
        let first = snap.cores[&0].usage(zero).unwrap();
        assert_eq!((first.busy, first.kernel), (25., 0.));
        let all = snap.aggregate.unwrap().usage(zero).unwrap();
        assert_eq!((all.busy, all.kernel), (37.5, 25.));
        let empty = cpu_snapshot([]);
        assert!(empty.aggregate.is_none());
        assert!(empty.cores.is_empty());
        assert_eq!(empty.interrupts, None);
    }

    #[test]
    fn swap_excludes_physical_memory_and_bounds_free_space() {
        let gib = 1u64 << 30;
        let ram = memory_status(16 * gib, 4 * gib, 24 * gib, 6 * gib);
        assert_eq!(ram.total, Some(16 * gib));
        assert_eq!(ram.available, Some(4 * gib));
        assert_eq!(ram.percent(), Some(75.));
        assert_eq!(ram.swap_total, Some(8 * gib));
        assert_eq!(ram.swap_free, Some(2 * gib));
        assert_eq!(ram.swap_percent(), Some(75.));
        assert_eq!(memory_status(16, 4, 20, 10).swap_free, Some(4));
        assert_eq!(memory_status(16, 4, 20, 2).swap_free, Some(0));
        let disabled = memory_status(16, 4, 15, 6);
        assert_eq!(
            (disabled.swap_total, disabled.swap_free),
            (Some(0), Some(0))
        );
        assert_eq!(disabled.swap_percent(), None);
    }

    #[test]
    fn utf16_stops_at_nul_trims_and_sanitizes() {
        assert_eq!(wide("A"), [65, 0]);
        assert_eq!(
            wide_text(&wide("  網路 🖥\t \0ignored")).as_deref(),
            Some("網路 🖥")
        );
        assert_eq!(wide_text(&wide("A\u{1b}B")).as_deref(), Some("AB"));
        assert_eq!(wide_text(&[0xd800]).as_deref(), Some("�"));
        assert_eq!(wide_text(&wide(" \t ")), None);
        assert_eq!(wide_text(&[]), None);
    }

    #[test]
    fn registry_strings_respect_byte_lengths_and_partial_version_data() {
        let buf = wide("26100junk");
        let build = registry_text(&buf, 10);
        assert_eq!(build.as_deref(), Some("26100"));
        assert_eq!(registry_text(&buf, 9), None);
        assert_eq!(registry_text(&buf, 22), None);
        assert_eq!(registry_text(&buf, 0), None);
        assert_eq!(
            kernel_label(Some("Windows Pro".into()), build, Some(123)),
            "Windows Pro (build 26100.123)"
        );
        assert_eq!(
            kernel_label(
                Some("Windows 10 Pro".into()),
                Some("26100".into()),
                Some(123)
            ),
            "Windows 11 Pro (build 26100.123)"
        );
        assert_eq!(
            kernel_label(Some("Windows 10 Pro".into()), Some("19045".into()), None),
            "Windows 10 Pro (build 19045)"
        );
        assert_eq!(kernel_label(None, None, Some(123)), "Windows");
    }

    #[test]
    fn network_keeps_64_bit_counters_and_combines_packet_classes() {
        let large = 1u64 << 35;
        let rx = InterfaceTraffic {
            octets: large,
            unicast: large + 1,
            non_unicast: 2,
            errors: large,
        };
        let tx = InterfaceTraffic {
            octets: large + 5,
            unicast: 6,
            non_unicast: large,
            errors: 7,
        };
        let (name, stats) = interface(
            6,
            false,
            &wide("  LAN 1\0junk"),
            true,
            2_500_000_000,
            rx,
            tx,
        )
        .unwrap();
        assert_eq!(name, "LAN 1");
        assert_eq!((stats.read, stats.write), (large, large + 5));
        assert_eq!((stats.ops_read, stats.ops_write), (large + 3, large + 6));
        assert_eq!(stats.errors, Some(large + 7));
        assert_eq!(stats.link_mbps, Some(2500));
        assert_eq!(stats.up, Some(true));
    }

    #[test]
    fn network_filters_loopback_by_type_and_preserves_down_devices() {
        let traffic = InterfaceTraffic {
            unicast: u64::MAX,
            non_unicast: 1,
            errors: u64::MAX,
            ..Default::default()
        };
        let row = |kind, filter, name, speed| {
            interface(kind, filter, &wide(name), false, speed, traffic, traffic)
        };
        assert!(row(24, false, "Ethernet", 1000).is_none());
        assert!(row(6, true, "Ethernet-WFP Filter-0000", 1000).is_none());
        assert!(row(6, false, "  ", 1000).is_none());
        let (_, down) = row(6, false, "local", 0).unwrap();
        assert_eq!(down.up, Some(false));
        assert_eq!(down.link_mbps, None);
        assert_eq!(down.ops_read, u64::MAX);
        assert_eq!(down.errors, Some(u64::MAX));
        assert_eq!(row(6, false, "LAN", u64::MAX).unwrap().1.link_mbps, None);
    }

    #[test]
    fn disk_combines_100ns_times_before_rounding_and_rejects_negative_values() {
        let disk = disk_counters(1 << 40, 1 << 41, 7, 8, 15_100, 4_999).unwrap();
        assert_eq!((disk.read, disk.write), (1 << 40, 1 << 41));
        assert_eq!((disk.ops_read, disk.ops_write), (7, 8));
        assert_eq!(disk.io_ms, 2);
        let max = disk_counters(0, 0, 0, 0, i64::MAX, i64::MAX).unwrap();
        assert_eq!(max.io_ms, (u64::MAX - 1) / 10_000);
        assert!(disk_counters(-1, 0, 0, 0, 0, 0).is_none());
        assert!(disk_counters(0, 0, 0, 0, 0, -1).is_none());
    }

    #[test]
    fn drive_list_requires_terminators_and_preserves_quota_availability() {
        let buf = wide("C:\\\0D:\\\0\0ignored");
        let roots: Vec<_> = drive_roots(&buf).collect();
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[1], wide("D:\\"));
        assert_eq!(drive_roots(&buf[..7]).count(), 1);
        assert!(mount_info(roots[0], 0, 0, 0).is_none());
        let info = mount_info(roots[0], 100, 60, 45).unwrap();
        assert_eq!(info.mount, "C:\\");
        assert_eq!(
            (info.fs.total, info.fs.used, info.fs.available),
            (100, 40, 45)
        );
    }

    #[test]
    fn hardware_averages_reported_clocks_and_finds_system_drive_before_truncation() {
        let clocks = frequencies([(3, 2500), (1, 0), (2, 3500)].into_iter());
        assert_eq!(clocks, BTreeMap::from([(2, 3.5), (3, 2.5)]));
        let drives = ('C'..='I')
            .zip(100..)
            .map(|(letter, total)| {
                mount_info(&wide(&format!("{letter}:\\")), total, 20, 10).unwrap()
            })
            .collect();
        let hw = hardware_from(&clocks, drives, "i:");
        assert_eq!(hw.clock_ghz, Some(3.));
        assert_eq!(hw.mounts.len(), 6);
        assert_eq!(hw.root.unwrap().total, 106);
        let empty = hardware_from(&BTreeMap::new(), Vec::new(), "C:\\");
        assert!(empty.root.is_none());
        assert_eq!(empty.clock_ghz, None);
    }

    #[test]
    fn unsupported_sensors_stay_unavailable() {
        assert_eq!(SOURCE_LABEL, "windows-win32");
        assert_eq!(load_average(), None);
        assert_eq!(pressures(), ([None; 3], [None; 3]));
        assert_eq!(disk_temperature_c("PhysicalDrive0"), None);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn live_windows_host_metrics_populate_core_hardware_and_tasks() {
        let mut metrics = crate::metrics::Metrics::new();
        metrics.sample_with_tasks(true);
        std::thread::sleep(std::time::Duration::from_millis(100));
        let snap = metrics.sample_with_tasks(true);
        assert_eq!(snap.source, "windows-win32");
        let host = snap.host.as_ref().expect("host metrics snapshot");
        let latest = host.latest().expect("latest sample");
        eprintln!(
            "[windows-live] os={} cpu={} cores={} GHz={:?} ram_total={}MiB mounts={} ifaces={} disks={} gpus={} tasks={}",
            host.identity.kernel,
            host.identity.processor,
            latest.cores.len(),
            host.hardware.clock_ghz,
            host.memory.total.unwrap_or(0) >> 20,
            host.hardware.mounts.len(),
            host.interfaces.as_ref().map_or(0, Vec::len),
            host.disks.as_ref().map_or(0, Vec::len),
            host.gpus.len(),
            host.tasks.len()
        );
        assert!(!host.identity.processor.is_empty());
        assert!(!host.identity.kernel.is_empty());
        assert!(host.uptime.is_some());
        assert!(host.memory.total.unwrap_or(0) > 0);
        assert!(host.memory.available.is_some());
        assert!(host.hardware.root.is_some());
        assert!(!host.hardware.mounts.is_empty());
        assert!(host.processes.unwrap_or(0) > 0);
        assert!(!host.tasks.is_empty());
        assert!(!latest.cores.is_empty());
        assert!(latest.cpu.is_some());
    }
}
