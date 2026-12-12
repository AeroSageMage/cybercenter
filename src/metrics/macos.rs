//! macOS host metrics. Mach and sysctl calls are `cfg`'d to macOS so the parsers
//! stay compiled and tested on Linux without a `libc` dependency.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::{
    Filesystem, Identity, Memory, MountInfo,
    types::{Counters, CpuCounters, CpuSnapshot, DeviceCounters},
};
use crate::model::sanitize;
use std::collections::BTreeMap;

#[cfg(target_os = "macos")]
use std::ffi::CStr;

pub(super) const SOURCE_LABEL: &str = "macos-mach";

const RTM_IFINFO2: u8 = 0x12;
const IF_MSGHDR2_MIN: usize = 160;
const IFF_UP: i32 = 0x1;
const MNT_LOCAL: u32 = 0x1000;

#[cfg(target_os = "macos")]
const _: () = {
    assert!(std::mem::size_of::<libc::if_msghdr2>() == IF_MSGHDR2_MIN);
    assert!(std::mem::offset_of!(libc::if_msghdr2, ifm_data) == 32);
    assert!(std::mem::offset_of!(libc::if_data64, ifi_baudrate) == 16);
    assert!(std::mem::offset_of!(libc::if_data64, ifi_ipackets) == 24);
    assert!(std::mem::offset_of!(libc::if_data64, ifi_ierrors) == 32);
    assert!(std::mem::offset_of!(libc::if_data64, ifi_opackets) == 40);
    assert!(std::mem::offset_of!(libc::if_data64, ifi_oerrors) == 48);
    assert!(std::mem::offset_of!(libc::if_data64, ifi_ibytes) == 64);
    assert!(std::mem::offset_of!(libc::if_data64, ifi_obytes) == 72);
    assert!(libc::RTM_IFINFO2 == RTM_IFINFO2 as i32);
    assert!(libc::IFF_UP == IFF_UP);
    assert!(libc::MNT_LOCAL == MNT_LOCAL as i32);
};

pub(super) fn cpu() -> CpuSnapshot {
    cpu_snapshot_from_ticks(&read_cpu_ticks())
}

pub(super) fn cpu_snapshot_from_ticks(rows: &[[u64; 4]]) -> CpuSnapshot {
    let mut snap = CpuSnapshot::default();
    let mut sum = [0u64; 4];
    for (id, row) in rows.iter().enumerate() {
        add_ticks(&mut sum, row);
        snap.cores.insert(id as u32, counters_from_states(row));
    }
    if !rows.is_empty() {
        snap.aggregate = Some(counters_from_states(&sum));
    }
    snap
}

fn add_ticks(sum: &mut [u64; 4], row: &[u64; 4]) {
    for slot in 0..4 {
        sum[slot] = sum[slot].saturating_add(row[slot]);
    }
}

fn counters_from_states(row: &[u64; 4]) -> CpuCounters {
    let (user, system, idle, nice) = (row[0], row[1], row[2], row[3]);
    CpuCounters::new(
        user.saturating_add(nice)
            .saturating_add(system)
            .saturating_add(idle),
        idle,
        system,
        0,
    )
}

#[cfg(target_os = "macos")]
fn read_cpu_ticks() -> Vec<[u64; 4]> {
    read_cpu_ticks_macos()
}

#[cfg(not(target_os = "macos"))]
fn read_cpu_ticks() -> Vec<[u64; 4]> {
    Vec::new()
}

pub(super) fn identity() -> Identity {
    identity_impl()
}

#[cfg(target_os = "macos")]
fn identity_impl() -> Identity {
    macos_identity()
}

#[cfg(not(target_os = "macos"))]
fn identity_impl() -> Identity {
    Identity::default()
}

pub(super) fn core_frequencies() -> BTreeMap<u32, f64> {
    let mut out = BTreeMap::new();
    let Some(ghz) = cpu_clock_ghz() else {
        return out;
    };
    for id in 0..logical_cpus() {
        out.insert(id, ghz);
    }
    out
}

pub(super) fn memory() -> Memory {
    read_vm_pages()
        .map(memory_from_vm_counts)
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct VmPages {
    pub page_size: u64,
    pub total_bytes: u64,
    pub free: u64,
    pub active: u64,
    pub inactive: u64,
    pub purgeable: u64,
    pub external: u64,
    pub internal: u64,
    pub wire: u64,
    pub compressor: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

pub(super) fn memory_from_vm_counts(v: VmPages) -> Memory {
    let bytes = |pages: u64| pages.saturating_mul(v.page_size);
    Memory {
        total: Some(v.total_bytes),
        available: Some(bytes(available_pages(&v))),
        free: Some(bytes(v.free)),
        cached: Some(bytes(v.external)),
        active: Some(bytes(v.active)),
        inactive: Some(bytes(v.inactive)),
        anon: Some(bytes(v.internal)),
        slab: Some(bytes(v.wire)),
        reclaimable: Some(bytes(v.purgeable)),
        zswapped: Some(bytes(v.compressor)),
        swap_total: Some(v.swap_total),
        swap_free: Some(v.swap_free),
        ..Memory::default()
    }
}

fn available_pages(v: &VmPages) -> u64 {
    // Darwin `vm_statistics64.free_count` already includes `speculative_count`.
    v.free
        .saturating_add(v.inactive)
        .saturating_add(v.purgeable)
}

#[cfg(target_os = "macos")]
fn read_vm_pages() -> Option<VmPages> {
    read_vm_pages_macos()
}

#[cfg(not(target_os = "macos"))]
fn read_vm_pages() -> Option<VmPages> {
    None
}

pub(super) fn uptime() -> Option<u64> {
    uptime_from_boot(boot_seconds()?, now_seconds())
}

pub(super) fn uptime_from_boot(boot_sec: i64, now_sec: u64) -> Option<u64> {
    now_sec.checked_sub(u64::try_from(boot_sec).ok()?)
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

pub(super) fn load_average() -> Option<[f64; 3]> {
    let (raw, scale) = load_sample()?;
    loads_from_scaled(raw, scale)
}

pub(super) fn loads_from_scaled(raw: [u64; 3], scale: u64) -> Option<[f64; 3]> {
    if scale == 0 {
        return None;
    }
    Some(raw.map(|value| value as f64 / scale as f64))
}

pub(super) fn pressures() -> ([Option<f64>; 3], [Option<f64>; 3]) {
    ([None; 3], [None; 3])
}

pub(super) fn network() -> Option<DeviceCounters> {
    Some(assemble_network(
        &parse_iflist2(&iflist2_bytes()?),
        iface_name,
    ))
}

pub(super) fn parse_iflist2(buf: &[u8]) -> Vec<RawIface> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    while let Some(next) = next_if_msg(buf, offset) {
        if let Some(row) = raw_iface_at(buf, offset, next) {
            out.push(row);
        }
        offset = next;
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RawIface {
    pub index: u32,
    pub flags: i32,
    pub baudrate: u64,
    pub ipackets: u64,
    pub ierrors: u64,
    pub opackets: u64,
    pub oerrors: u64,
    pub ibytes: u64,
    pub obytes: u64,
}

fn next_if_msg(buf: &[u8], offset: usize) -> Option<usize> {
    let hdr = buf.get(offset..offset.checked_add(4)?)?;
    let msglen = u16::from_ne_bytes([hdr[0], hdr[1]]) as usize;
    let next = offset.checked_add(msglen)?;
    (msglen >= 4 && next <= buf.len()).then_some(next)
}

fn raw_iface_at(buf: &[u8], start: usize, end: usize) -> Option<RawIface> {
    let msg = buf.get(start..end)?;
    if msg.len() < IF_MSGHDR2_MIN || msg.get(3).copied()? != RTM_IFINFO2 {
        return None;
    }
    Some(raw_from_msg(msg))
}

fn raw_from_msg(msg: &[u8]) -> RawIface {
    RawIface {
        index: u32::from(u16::from_ne_bytes([msg[12], msg[13]])),
        flags: i32_at(msg, 8),
        baudrate: u64_at(msg, 48),
        ipackets: u64_at(msg, 56),
        ierrors: u64_at(msg, 64),
        opackets: u64_at(msg, 72),
        oerrors: u64_at(msg, 80),
        ibytes: u64_at(msg, 96),
        obytes: u64_at(msg, 104),
    }
}

fn u64_at(msg: &[u8], at: usize) -> u64 {
    msg.get(at..at + 8)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u64::from_ne_bytes)
        .unwrap_or(0)
}

fn i32_at(msg: &[u8], at: usize) -> i32 {
    msg.get(at..at + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(i32::from_ne_bytes)
        .unwrap_or(0)
}

fn assemble_network(
    raw: &[RawIface],
    mut name_of: impl FnMut(u32) -> Option<String>,
) -> DeviceCounters {
    raw.iter()
        .filter_map(|row| named_counter(row, name_of(row.index)?))
        .collect()
}

fn named_counter(row: &RawIface, name: String) -> Option<(String, Counters)> {
    if skip_iface(&name) {
        return None;
    }
    Some((sanitize(&name), counters_for_iface(row)))
}

fn skip_iface(name: &str) -> bool {
    name.is_empty() || name.starts_with("lo")
}

fn counters_for_iface(row: &RawIface) -> Counters {
    Counters {
        read: row.ibytes,
        write: row.obytes,
        ops_read: row.ipackets,
        ops_write: row.opackets,
        errors: Some(row.ierrors.saturating_add(row.oerrors)),
        io_ms: 0,
        link_mbps: baud_to_mbps(row.baudrate),
        up: Some((row.flags & IFF_UP) != 0),
    }
}

fn baud_to_mbps(baud: u64) -> Option<u32> {
    u32::try_from(baud / 1_000_000)
        .ok()
        .filter(|mbps| *mbps > 0)
}

pub(super) fn disk() -> Option<DeviceCounters> {
    Some(parse_ioreg_block_storage(&ioreg_block_text()?))
}

pub(super) fn parse_ioreg_block_storage(text: &str) -> DeviceCounters {
    let mut state = DiskBuild::default();
    let mut out = DeviceCounters::new();
    for line in text.lines() {
        feed_ioreg(&mut state, line, &mut out);
    }
    out
}

#[derive(Default)]
struct DiskBuild {
    name: Option<String>,
    read: Option<u64>,
    write: Option<u64>,
    ops_read: u64,
    ops_write: u64,
    time_read: u64,
    time_write: u64,
}

fn feed_ioreg(state: &mut DiskBuild, line: &str, out: &mut DeviceCounters) {
    if line.contains("class IOBlockStorageDriver") || line.contains("\"Statistics\"") {
        *state = DiskBuild::default();
    }
    note_stat_line(state, line);
    if state.read.is_some()
        && state.write.is_some()
        && let Some(name) = quoted_bsd_name(line)
    {
        state.name = Some(name);
    }
    emit_disk(state, out);
}

fn note_stat_line(build: &mut DiskBuild, line: &str) {
    note_opt(line, "Bytes (Read)", &mut build.read);
    note_opt(line, "Bytes (Write)", &mut build.write);
    note_u64(line, "Operations (Read)", &mut build.ops_read);
    note_u64(line, "Operations (Write)", &mut build.ops_write);
    note_u64(line, "Total Time (Read)", &mut build.time_read);
    note_u64(line, "Total Time (Write)", &mut build.time_write);
}

fn note_opt(line: &str, key: &str, slot: &mut Option<u64>) {
    if let Some(value) = dict_u64(line, key) {
        *slot = Some(value);
    }
}

fn note_u64(line: &str, key: &str, slot: &mut u64) {
    if let Some(value) = dict_u64(line, key) {
        *slot = value;
    }
}

fn emit_disk(state: &mut DiskBuild, out: &mut DeviceCounters) {
    let (Some(read), Some(write)) = (state.read, state.write) else {
        return;
    };
    let Some(name) = state.name.clone() else {
        return;
    };
    let clean = sanitize(&name);
    if clean.is_empty() {
        return;
    }
    out.insert(clean, disk_counters(state, read, write));
    *state = DiskBuild::default();
}

fn disk_counters(state: &DiskBuild, read: u64, write: u64) -> Counters {
    Counters {
        read,
        write,
        ops_read: state.ops_read,
        ops_write: state.ops_write,
        errors: None,
        io_ms: state.time_read.saturating_add(state.time_write) / 1_000_000,
        link_mbps: None,
        up: None,
    }
}

fn dict_u64(line: &str, key: &str) -> Option<u64> {
    let marker = format!("\"{key}\"");
    let rest = line.split(&marker).nth(1)?;
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn quoted_bsd_name(line: &str) -> Option<String> {
    let rest = line.split("\"BSD Name\"").nth(1)?;
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let name = rest.strip_prefix('"')?.split('"').next()?;
    (!name.is_empty()).then(|| name.to_owned())
}

pub(super) fn hardware() -> super::Hardware {
    let root = stat_mount("/");
    super::Hardware {
        cpu_celsius: None,
        clock_ghz: cpu_clock_ghz(),
        root,
        mounts: mount_list(root, scanned_mounts()),
        sensors: Vec::new(),
    }
}

fn stat_mount(path: &str) -> Option<Filesystem> {
    let v = rustix::fs::statvfs(path).ok()?;
    let block = if v.f_frsize == 0 {
        v.f_bsize
    } else {
        v.f_frsize
    };
    Some(Filesystem {
        total: v.f_blocks.checked_mul(block)?,
        used: v.f_blocks.checked_sub(v.f_bfree)?.checked_mul(block)?,
        available: v.f_bavail.checked_mul(block)?,
    })
}

pub(super) fn mount_list(root: Option<Filesystem>, found: Vec<MountInfo>) -> Vec<MountInfo> {
    let mut map = BTreeMap::new();
    for info in found {
        if keep_mount(&info) {
            map.entry(info.mount).or_insert(info.fs);
        }
    }
    if let Some(fs) = root {
        map.insert("/".to_owned(), fs);
    }
    let mut out: Vec<MountInfo> = map
        .into_iter()
        .map(|(mount, fs)| MountInfo { mount, fs })
        .collect();
    out.truncate(6);
    out
}

fn keep_mount(info: &MountInfo) -> bool {
    !info.mount.is_empty() && info.fs.total > 0
}

pub(super) fn is_real_mount(kind: &str, flags: u32, path: &str) -> bool {
    flags & MNT_LOCAL != 0
        && path.starts_with('/')
        && !path.starts_with("/System/Volumes/")
        && !is_virtual_fs(kind)
}

fn is_virtual_fs(kind: &str) -> bool {
    const VIRTUAL: &[&str] = &[
        "devfs", "autofs", "mtmd", "mtmdfs", "nullfs", "fdesc", "bindfs", "volfs", "synthfs",
    ];
    VIRTUAL.contains(&kind)
}

fn cpu_clock_ghz() -> Option<f64> {
    hz_to_ghz(cpu_hz())
}

pub(super) fn hz_to_ghz(hz: u64) -> Option<f64> {
    (hz > 0).then_some(hz as f64 / 1e9)
}

pub(super) fn disk_temperature_c(_dev_name: &str) -> Option<f64> {
    None
}

pub(super) fn processor_label(brand: Option<String>, model: Option<String>) -> String {
    brand
        .or(model)
        .unwrap_or_else(|| std::env::consts::ARCH.into())
}

pub(super) fn int_from_sysctl_bytes(buf: &[u8]) -> Option<u64> {
    match buf.len() {
        8 => Some(u64::from_ne_bytes(buf.try_into().ok()?)),
        4 => Some(u64::from(u32::from_ne_bytes(buf.try_into().ok()?))),
        _ => None,
    }
}

pub(super) fn c_buf_to_string(buf: &[u8]) -> Option<String> {
    let end = buf.iter().position(|byte| *byte == 0).unwrap_or(buf.len());
    let text = String::from_utf8_lossy(&buf[..end]).trim().to_owned();
    (!text.is_empty()).then(|| sanitize(&text))
}

#[cfg(target_os = "macos")]
fn macos_identity() -> Identity {
    Identity {
        hostname: sysctl_string(c"kern.hostname").unwrap_or_default(),
        kernel: sysctl_string(c"kern.osrelease").unwrap_or_default(),
        processor: processor_label(
            sysctl_string(c"machdep.cpu.brand_string"),
            sysctl_string(c"hw.model"),
        ),
    }
}

#[cfg(target_os = "macos")]
fn boot_seconds() -> Option<i64> {
    Some(sysctl_pod::<libc::timeval>(c"kern.boottime")?.tv_sec)
}

#[cfg(not(target_os = "macos"))]
fn boot_seconds() -> Option<i64> {
    None
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct LoadAvg {
    ldavg: [u32; 3],
    fscale: libc::c_long,
}

#[cfg(target_os = "macos")]
fn load_sample() -> Option<([u64; 3], u64)> {
    let raw = sysctl_pod::<LoadAvg>(c"vm.loadavg")?;
    let scale = u64::try_from(raw.fscale).ok()?;
    Some((
        [
            u64::from(raw.ldavg[0]),
            u64::from(raw.ldavg[1]),
            u64::from(raw.ldavg[2]),
        ],
        scale,
    ))
}

#[cfg(not(target_os = "macos"))]
fn load_sample() -> Option<([u64; 3], u64)> {
    None
}

#[cfg(target_os = "macos")]
fn logical_cpus() -> u32 {
    u32::try_from(sysctl_u64(c"hw.ncpu").unwrap_or(0)).unwrap_or(u32::MAX)
}

#[cfg(not(target_os = "macos"))]
fn logical_cpus() -> u32 {
    0
}

#[cfg(target_os = "macos")]
fn cpu_hz() -> u64 {
    sysctl_u64(c"hw.cpufrequency").unwrap_or(0)
}

#[cfg(not(target_os = "macos"))]
fn cpu_hz() -> u64 {
    0
}

#[cfg(target_os = "macos")]
fn scanned_mounts() -> Vec<MountInfo> {
    read_statfs().iter().filter_map(mount_from_statfs).collect()
}

#[cfg(not(target_os = "macos"))]
fn scanned_mounts() -> Vec<MountInfo> {
    Vec::new()
}

#[cfg(target_os = "macos")]
fn iface_name(index: u32) -> Option<String> {
    macos_iface_name(index)
}

#[cfg(not(target_os = "macos"))]
fn iface_name(_index: u32) -> Option<String> {
    None
}

#[cfg(target_os = "macos")]
fn iflist2_bytes() -> Option<Vec<u8>> {
    let mut mib = iflist_mib();
    let len = sysctl_len(&mut mib)?;
    sysctl_vec(&mut mib, len)
}

#[cfg(not(target_os = "macos"))]
fn iflist2_bytes() -> Option<Vec<u8>> {
    None
}

#[cfg(target_os = "macos")]
fn ioreg_block_text() -> Option<String> {
    let out = std::process::Command::new("ioreg")
        .args(["-r", "-l", "-d", "2", "-c", "IOBlockStorageDriver", "-w0"])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(not(target_os = "macos"))]
fn ioreg_block_text() -> Option<String> {
    None
}

#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn mach_host_port() -> libc::mach_port_t {
    static HOST_PORT: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
    // Acquire the host-port send right once per process so repeated samples never leak rights.
    *HOST_PORT.get_or_init(|| unsafe { libc::mach_host_self() })
}

#[cfg(target_os = "macos")]
fn read_cpu_ticks_macos() -> Vec<[u64; 4]> {
    let mut processors: libc::natural_t = 0;
    let mut info: libc::processor_info_array_t = std::ptr::null_mut();
    let mut info_count: libc::mach_msg_type_number_t = 0;
    let kr = unsafe {
        libc::host_processor_info(
            mach_host_port(),
            libc::PROCESSOR_CPU_LOAD_INFO,
            &mut processors,
            &mut info,
            &mut info_count,
        )
    };
    let ticks = if kr == libc::KERN_SUCCESS {
        copy_cpu_ticks(info, processors, info_count)
    } else {
        Vec::new()
    };
    free_processor_info(info, info_count);
    ticks
}

#[cfg(target_os = "macos")]
fn copy_cpu_ticks(
    info: libc::processor_info_array_t,
    processors: libc::natural_t,
    info_count: libc::mach_msg_type_number_t,
) -> Vec<[u64; 4]> {
    if info.is_null() || processors == 0 {
        return Vec::new();
    }
    let avail = (info_count as usize) / (libc::CPU_STATE_MAX as usize);
    let safe_count = (processors as usize).min(avail);
    let base = info.cast::<libc::processor_cpu_load_info>();
    (0..safe_count)
        .map(|index| tick_row(unsafe { base.add(index) }))
        .collect()
}

#[cfg(target_os = "macos")]
fn tick_row(row: *const libc::processor_cpu_load_info) -> [u64; 4] {
    let ticks = unsafe { (*row).cpu_ticks };
    [
        u64::from(ticks[libc::CPU_STATE_USER as usize]),
        u64::from(ticks[libc::CPU_STATE_SYSTEM as usize]),
        u64::from(ticks[libc::CPU_STATE_IDLE as usize]),
        u64::from(ticks[libc::CPU_STATE_NICE as usize]),
    ]
}

#[cfg(target_os = "macos")]
fn free_processor_info(
    info: libc::processor_info_array_t,
    info_count: libc::mach_msg_type_number_t,
) {
    if info.is_null() {
        return;
    }
    let bytes = (info_count as usize).saturating_mul(std::mem::size_of::<libc::natural_t>());
    #[allow(deprecated)]
    unsafe {
        let _ = libc::vm_deallocate(
            libc::mach_task_self(),
            info as libc::vm_address_t,
            bytes as libc::vm_size_t,
        );
    }
}

#[cfg(target_os = "macos")]
fn read_vm_pages_macos() -> Option<VmPages> {
    let stats = read_vm_statistics64()?;
    let total_bytes = sysctl_u64(c"hw.memsize").filter(|&v| v > 0)?;
    let page_size = sysctl_u64(c"hw.pagesize").filter(|&v| v > 0)?;
    let (swap_total, swap_free) = swap_usage().unwrap_or((0, 0));
    Some(vm_pages_from_stats(
        &stats,
        total_bytes,
        page_size,
        swap_total,
        swap_free,
    ))
}

#[cfg(target_os = "macos")]
fn read_vm_statistics64() -> Option<libc::vm_statistics64> {
    let mut count = libc::HOST_VM_INFO64_COUNT;
    let mut stats: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let kr = unsafe {
        libc::host_statistics64(
            mach_host_port(),
            libc::HOST_VM_INFO64,
            (&mut stats as *mut libc::vm_statistics64).cast(),
            &mut count,
        )
    };
    (kr == libc::KERN_SUCCESS).then_some(stats)
}

#[cfg(target_os = "macos")]
fn packed_nat(ptr: *const libc::natural_t) -> u64 {
    unsafe { u64::from(ptr.read_unaligned()) }
}

#[cfg(target_os = "macos")]
fn vm_pages_from_stats(
    stats: &libc::vm_statistics64,
    total_bytes: u64,
    page_size: u64,
    swap_total: u64,
    swap_free: u64,
) -> VmPages {
    VmPages {
        page_size,
        total_bytes,
        // Darwin `vm_statistics64.free_count` already includes `speculative_count`.
        free: packed_nat(std::ptr::addr_of!(stats.free_count)),
        active: packed_nat(std::ptr::addr_of!(stats.active_count)),
        inactive: packed_nat(std::ptr::addr_of!(stats.inactive_count)),
        purgeable: packed_nat(std::ptr::addr_of!(stats.purgeable_count)),
        external: packed_nat(std::ptr::addr_of!(stats.external_page_count)),
        internal: packed_nat(std::ptr::addr_of!(stats.internal_page_count)),
        wire: packed_nat(std::ptr::addr_of!(stats.wire_count)),
        compressor: packed_nat(std::ptr::addr_of!(stats.compressor_page_count)),
        swap_total,
        swap_free,
    }
}

#[cfg(target_os = "macos")]
fn swap_usage() -> Option<(u64, u64)> {
    let usage = sysctl_pod::<libc::xsw_usage>(c"vm.swapusage")?;
    Some((usage.xsu_total, usage.xsu_avail))
}

#[cfg(target_os = "macos")]
fn sysctl_pod<T>(name: &CStr) -> Option<T> {
    let mut value = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<T>();
    let rc = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut value as *mut T).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (rc == 0 && len >= std::mem::size_of::<T>()).then_some(value)
}

#[cfg(target_os = "macos")]
fn sysctl_u64(name: &CStr) -> Option<u64> {
    int_from_sysctl_bytes(&sysctl_bytes(name)?)
}

#[cfg(target_os = "macos")]
fn sysctl_string(name: &CStr) -> Option<String> {
    c_buf_to_string(&sysctl_bytes(name)?)
}

#[cfg(target_os = "macos")]
fn sysctl_bytes(name: &CStr) -> Option<Vec<u8>> {
    let mut len = 0usize;
    if unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    } != 0
    {
        return None;
    }
    read_sysctl(name, len)
}

#[cfg(target_os = "macos")]
fn read_sysctl(name: &CStr, mut len: usize) -> Option<Vec<u8>> {
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    let rc = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    buf.truncate(len.min(buf.len()));
    Some(buf)
}

#[cfg(target_os = "macos")]
fn iflist_mib() -> [libc::c_int; 6] {
    [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, 0]
}

#[cfg(target_os = "macos")]
fn sysctl_len(mib: &mut [libc::c_int]) -> Option<usize> {
    let mut len = 0usize;
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (rc == 0 && len > 0).then_some(len)
}

#[cfg(target_os = "macos")]
fn sysctl_vec(mib: &mut [libc::c_int], mut len: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; len];
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    buf.truncate(len.min(buf.len()));
    Some(buf)
}

#[cfg(target_os = "macos")]
fn macos_iface_name(index: u32) -> Option<String> {
    let mut buf = [0u8; 16];
    let ptr = unsafe { libc::if_indextoname(index, buf.as_mut_ptr().cast()) };
    if ptr.is_null() {
        return None;
    }
    c_buf_to_string(&buf)
}

#[cfg(target_os = "macos")]
fn read_statfs() -> Vec<libc::statfs> {
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if count <= 0 {
        return Vec::new();
    }
    let mut buf = vec![unsafe { std::mem::zeroed::<libc::statfs>() }; count as usize];
    let bytes = std::mem::size_of::<libc::statfs>().saturating_mul(buf.len());
    let wrote = unsafe {
        libc::getfsstat(
            buf.as_mut_ptr(),
            libc::c_int::try_from(bytes).unwrap_or(libc::c_int::MAX),
            libc::MNT_NOWAIT,
        )
    };
    if wrote <= 0 {
        return Vec::new();
    }
    buf.truncate((wrote as usize).min(buf.len()));
    buf
}

#[cfg(target_os = "macos")]
fn mount_from_statfs(stat: &libc::statfs) -> Option<MountInfo> {
    let kind = c_char_string(&stat.f_fstypename);
    let path = c_char_string(&stat.f_mntonname);
    if !is_real_mount(&kind, stat.f_flags, &path) {
        return None;
    }
    let fs = stat_mount(&path)?;
    (fs.total > 0).then_some(MountInfo {
        mount: sanitize(&path),
        fs,
    })
}

#[cfg(target_os = "macos")]
fn c_char_string(bytes: &[libc::c_char]) -> String {
    let mut out = Vec::with_capacity(bytes.len());
    for &ch in bytes {
        if ch == 0 {
            break;
        }
        out.push(ch as u8);
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_ticks_sum_cores_and_count_user_and_nice_as_busy() {
        let snap = cpu_snapshot_from_ticks(&[[10, 5, 80, 5], [0, 0, 50, 0]]);
        let aggregate = snap.aggregate.unwrap();
        let usage = aggregate.usage(CpuCounters::new(0, 0, 0, 0)).unwrap();
        assert!((usage.busy - 100. * 20. / 150.).abs() < 1e-9);
        assert!((usage.kernel - 100. * 5. / 150.).abs() < 1e-9);
        assert_eq!(usage.wait, 0.);
        let core = snap.cores[&0].usage(CpuCounters::new(0, 0, 0, 0)).unwrap();
        assert_eq!((core.busy, core.kernel, core.wait), (20., 5., 0.));
        assert!(snap.cores.contains_key(&1));
        assert!(CpuCounters::new(0, 0, 0, 0).usage(aggregate).is_none());
        assert!(cpu_snapshot_from_ticks(&[]).aggregate.is_none());
    }

    #[test]
    fn vm_counts_scale_pages_and_keep_swap_in_bytes() {
        let memory = memory_from_vm_counts(VmPages {
            page_size: 4096,
            total_bytes: 1024 * 4096,
            free: 1,
            active: 2,
            inactive: 3,
            purgeable: 5,
            external: 6,
            internal: 7,
            wire: 8,
            compressor: 9,
            swap_total: 100,
            swap_free: 40,
        });
        assert_eq!(memory.total, Some(1024 * 4096));
        assert_eq!(memory.free, Some(4096));
        // `free` already accounts for `speculative`, so available = free(1) + inactive(3) + purgeable(5) = 9.
        assert_eq!(memory.available, Some(9 * 4096));
        assert_eq!(memory.cached, Some(6 * 4096));
        assert_eq!(memory.active, Some(2 * 4096));
        assert_eq!(memory.inactive, Some(3 * 4096));
        assert_eq!(memory.anon, Some(7 * 4096));
        assert_eq!(memory.slab, Some(8 * 4096));
        assert_eq!(memory.reclaimable, Some(5 * 4096));
        assert_eq!(memory.zswapped, Some(9 * 4096));
        assert_eq!((memory.swap_total, memory.swap_free), (Some(100), Some(40)));
        assert_eq!(memory.buffers, None);
        assert_eq!(memory.used(), Some((1024 - 9) * 4096));
        let flat = memory_from_vm_counts(VmPages::default());
        assert_eq!(flat.percent(), None);
        assert_eq!(flat.swap_used(), Some(0));
    }

    #[test]
    fn ioreg_pairs_each_driver_and_converts_service_time_to_ms() {
        let text = r#"
+-o IOBlockStorageDriver  <class IOBlockStorageDriver, id 0x1>
  | {
  |   "Statistics" = {"Bytes (Read)"=1000,"Bytes (Write)"=2000,"Operations (Read)"=3,"Operations (Write)"=4,"Total Time (Read)"=2500000000,"Total Time (Write)"=500000000}
  | }
  +-o APPLE SSD  <class IOMedia, id 0x2>
      {
        "BSD Name" = "disk0"
      }
      +-o EFI  <class IOMedia>
        {
          "BSD Name" = "disk0s1"
        }
+-o IOBlockStorageDriver  <class IOBlockStorageDriver, id 0x3>
  | {
  |   "Statistics" = {"Bytes (Read)" = 8, "Bytes (Write)" = 9, "Operations (Read)" = 1, "Total Time (Read)" = 1000000, "Total Time (Write)" = 0}
  |   "BSD Name" = "disk2"
  | }
"Statistics" = {"Foo"=1}
"BSD Name" = "disk9"
"Bytes (Read)" = 5
"Bytes (Write)" = 6
"BSD Name" = "disk3"
"#;
        let disks = parse_ioreg_block_storage(text);
        assert_eq!(disks.len(), 3);
        assert_eq!(
            (
                disks["disk0"].read,
                disks["disk0"].write,
                disks["disk0"].ops_read,
                disks["disk0"].ops_write,
                disks["disk0"].io_ms
            ),
            (1000, 2000, 3, 4, 3000)
        );
        assert!(!disks.contains_key("disk0s1"));
        assert!(!disks.contains_key("disk9"));
        assert_eq!(
            (
                disks["disk2"].read,
                disks["disk2"].write,
                disks["disk2"].io_ms
            ),
            (8, 9, 1)
        );
        assert_eq!(disks["disk2"].ops_write, 0);
        assert_eq!(
            (
                disks["disk3"].read,
                disks["disk3"].ops_read,
                disks["disk3"].io_ms
            ),
            (5, 0, 0)
        );
    }

    #[test]
    fn iflist2_reads_64_bit_counters_and_skips_loopback() {
        let mut buf = if_msg(MsgSpec {
            kind: 1,
            index: 9,
            flags: IFF_UP,
            baud: 1,
            ipackets: 1,
            ierrors: 1,
            opackets: 1,
            oerrors: 1,
            ibytes: 1,
            obytes: 1,
        });
        buf.extend(if_msg(MsgSpec {
            kind: RTM_IFINFO2,
            index: 1,
            flags: IFF_UP,
            baud: 0,
            ipackets: 4,
            ierrors: 0,
            opackets: 5,
            oerrors: 0,
            ibytes: 6,
            obytes: 7,
        }));
        buf.extend(if_msg(MsgSpec {
            kind: RTM_IFINFO2,
            index: 2,
            flags: IFF_UP,
            baud: 1_000_000_000,
            ipackets: 3,
            ierrors: 5,
            opackets: 4,
            oerrors: 6,
            ibytes: 10,
            obytes: 20,
        }));
        buf.extend([0, 0]);
        let raw = parse_iflist2(&buf);
        assert_eq!(raw.len(), 2);
        assert_eq!(raw[0].index, 1);
        assert_eq!(
            (raw[1].ibytes, raw[1].obytes, raw[1].baudrate),
            (10, 20, 1_000_000_000)
        );
        let names = |index: u32| match index {
            1 => Some("lo0".into()),
            2 => Some("en0".into()),
            _ => None,
        };
        let devices = assemble_network(&raw, names);
        assert_eq!(devices.len(), 1);
        let en0 = &devices["en0"];
        assert_eq!(
            (en0.read, en0.write, en0.ops_read, en0.ops_write),
            (10, 20, 3, 4)
        );
        assert_eq!(en0.errors, Some(11));
        assert_eq!(en0.link_mbps, Some(1000));
        assert_eq!(en0.up, Some(true));
        assert!(parse_iflist2(&[0, 0, 0, 0]).is_empty());
        let down = RawIface {
            flags: 0,
            baudrate: 0,
            ..raw[1]
        };
        let counters = counters_for_iface(&down);
        assert_eq!(counters.up, Some(false));
        assert_eq!(counters.link_mbps, None);
    }

    #[test]
    fn sysctl_words_loads_clock_uptime_and_mounts() {
        assert_eq!(int_from_sysctl_bytes(&4096u32.to_ne_bytes()), Some(4096));
        assert_eq!(
            int_from_sysctl_bytes(&0x1_0000_0000u64.to_ne_bytes()),
            Some(0x1_0000_0000)
        );
        assert_eq!(int_from_sysctl_bytes(&[1, 2, 3]), None);
        assert_eq!(
            loads_from_scaled([65_536, 131_072, 32_768], 65_536),
            Some([1., 2., 0.5])
        );
        assert_eq!(loads_from_scaled([1, 1, 1], 0), None);
        assert_eq!(hz_to_ghz(3_200_000_000), Some(3.2));
        assert_eq!(hz_to_ghz(0), None);
        assert_eq!(uptime_from_boot(100, 250), Some(150));
        assert_eq!(uptime_from_boot(300, 250), None);
        assert_eq!(uptime_from_boot(-1, 10), None);
        assert_eq!(c_buf_to_string(b"hello\0junk"), Some("hello".into()));
        assert_eq!(c_buf_to_string(b"  hi  \0"), Some("hi".into()));
        assert_eq!(c_buf_to_string(b"\0"), None);
        assert_eq!(processor_label(Some("Apple M4".into()), None), "Apple M4");
        assert_eq!(processor_label(None, Some("Mac16,1".into())), "Mac16,1");
        assert_eq!(processor_label(None, None), std::env::consts::ARCH);
        assert!(is_real_mount("apfs", MNT_LOCAL, "/"));
        assert!(!is_real_mount("devfs", MNT_LOCAL, "/"));
        assert!(!is_real_mount("apfs", 0, "/"));
        assert!(!is_real_mount("nfs", MNT_LOCAL, "Volumes"));
        let root = Filesystem {
            total: 10,
            used: 1,
            available: 1,
        };
        let mounts = mount_list(
            Some(root),
            vec![
                MountInfo {
                    mount: "/data".into(),
                    fs: Filesystem {
                        total: 4,
                        used: 1,
                        available: 1,
                    },
                },
                MountInfo {
                    mount: "/".into(),
                    fs: Filesystem {
                        total: 1,
                        used: 0,
                        available: 0,
                    },
                },
                MountInfo {
                    mount: "/data".into(),
                    fs: Filesystem {
                        total: 7,
                        used: 1,
                        available: 1,
                    },
                },
                MountInfo {
                    mount: String::new(),
                    fs: root,
                },
                MountInfo {
                    mount: "/empty".into(),
                    fs: Filesystem {
                        total: 0,
                        used: 0,
                        available: 0,
                    },
                },
            ],
        );
        assert_eq!(mounts.len(), 2);
        assert_eq!(mounts[0].mount, "/");
        assert_eq!(mounts[0].fs.total, 10);
        assert_eq!(mounts[1].mount, "/data");
        assert_eq!(mounts[1].fs.total, 4);
        assert_eq!(SOURCE_LABEL, "macos-mach");
        assert!(pressures().0.iter().all(Option::is_none));
        assert_eq!(disk_temperature_c("disk0"), None);
        assert!(!is_real_mount("apfs", MNT_LOCAL, "/System/Volumes/VM"));
        assert!(is_real_mount("apfs", MNT_LOCAL, "/"));
        assert!(is_real_mount("apfs", MNT_LOCAL, "/Volumes/Data"));
    }

    #[test]
    fn ioreg_resets_stale_stats_across_unattached_drivers() {
        let text = r#"
+-o IOBlockStorageDriver  <class IOBlockStorageDriver, id 0x1>
  | {
  |   "Statistics" = {"Bytes (Read)"=1000,"Bytes (Write)"=2000,"Operations (Write)"=99,"Total Time (Read)"=5000000}
  | }
+-o IOBlockStorageDriver  <class IOBlockStorageDriver, id 0x2>
  | {
  |   "Statistics" = {"Bytes (Read)"=10,"Bytes (Write)"=20}
  | }
  +-o APPLE SSD  <class IOMedia, id 0x3>
      { "BSD Name" = "disk0" }
+-o IOBlockStorageDriver  <class IOBlockStorageDriver, id 0x4>
  +-o Ghost  <class IOMedia, id 0x5>
      { "BSD Name" = "disk1" }
"#;
        let disks = parse_ioreg_block_storage(text);
        assert_eq!(disks.len(), 1);
        assert_eq!(disks["disk0"].read, 10);
        assert_eq!(disks["disk0"].write, 20);
        assert_eq!(disks["disk0"].ops_write, 0);
        assert_eq!(disks["disk0"].io_ms, 0);
        assert!(!disks.contains_key("disk1"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn live_macos_host_metrics_populate_core_hardware_and_tasks() {
        let mut metrics = crate::metrics::Metrics::new();
        let _first = metrics.sample_with_tasks(true);
        std::thread::sleep(std::time::Duration::from_millis(60));
        let snap = metrics.sample_with_tasks(true);
        assert_eq!(snap.source, "macos-mach");
        let host = snap.host.as_ref().expect("host metrics snapshot");
        assert!(!host.identity.processor.is_empty());
        assert!(!host.identity.kernel.is_empty());
        assert!(host.uptime.is_some());
        assert!(host.load.is_some());
        assert!(host.memory.total.unwrap_or(0) > 0);
        assert!(host.memory.available.unwrap_or(0) > 0);
        assert!(host.hardware.root.is_some());
        assert!(host.processes.unwrap_or(0) > 0);
        assert!(!host.tasks.is_empty());
        let latest = host.latest().expect("latest sample");
        assert!(!latest.cores.is_empty());
        let gpu_names: Vec<&str> = host.gpus.iter().map(|g| g.name.as_str()).collect();
        let disk_names: Vec<&str> = host
            .disks
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|d| d.name.as_str())
            .collect();
        eprintln!(
            "[macos-live] cpu={} cores={} ram_total={}MiB gpus={:?} ifaces={} disks={:?} tasks={}",
            host.identity.processor,
            latest.cores.len(),
            host.memory.total.unwrap_or(0) >> 20,
            gpu_names,
            host.interfaces.as_ref().map_or(0, Vec::len),
            disk_names,
            host.tasks.len()
        );
    }

    struct MsgSpec {
        kind: u8,
        index: u16,
        flags: i32,
        baud: u64,
        ipackets: u64,
        ierrors: u64,
        opackets: u64,
        oerrors: u64,
        ibytes: u64,
        obytes: u64,
    }

    fn if_msg(spec: MsgSpec) -> Vec<u8> {
        let mut msg = vec![0u8; IF_MSGHDR2_MIN];
        put_u16(&mut msg, 0, IF_MSGHDR2_MIN as u16);
        msg[3] = spec.kind;
        put_i32(&mut msg, 8, spec.flags);
        put_u16(&mut msg, 12, spec.index);
        put_u64(&mut msg, 48, spec.baud);
        put_u64(&mut msg, 56, spec.ipackets);
        put_u64(&mut msg, 64, spec.ierrors);
        put_u64(&mut msg, 72, spec.opackets);
        put_u64(&mut msg, 80, spec.oerrors);
        put_u64(&mut msg, 96, spec.ibytes);
        put_u64(&mut msg, 104, spec.obytes);
        msg
    }

    fn put_u16(buf: &mut [u8], at: usize, value: u16) {
        buf[at..at + 2].copy_from_slice(&value.to_ne_bytes());
    }

    fn put_i32(buf: &mut [u8], at: usize, value: i32) {
        buf[at..at + 4].copy_from_slice(&value.to_ne_bytes());
    }

    fn put_u64(buf: &mut [u8], at: usize, value: u64) {
        buf[at..at + 8].copy_from_slice(&value.to_ne_bytes());
    }
}
