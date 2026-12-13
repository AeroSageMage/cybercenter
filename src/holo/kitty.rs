//! Kitty Graphics Protocol GPU presenter for Ghostty 1.4+, Kitty, WezTerm, Konsole.
//! Transmits native HiDPI RGBA32 framebuffers via zero-copy POSIX SHM (`t=s`) locally
//! or chunked base64 (`t=d`) over SSH/WezTerm, placed at `z=-1` (above panel bg, below text).
use super::fb::{PixelFb, fit_fb_size, fit_fb_size_max};
use ratatui::layout::Rect;
use std::{
    cell::RefCell,
    collections::VecDeque,
    io::{self, Write},
    time::{Duration, Instant},
};

const MAX_SLOTS: usize = 32;
const ID_BASE: u32 = 4200;
const SHM_RETAIN_FRAMES: u64 = 4;
const SHM_RETAIN_MS: u64 = 250;
const SHM_HARD_CAP: usize = MAX_SLOTS * 8;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum GpuMode {
    #[default]
    Disabled,
    KittyShm,
    KittyDirect,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GpuCaps {
    pub mode: GpuMode,
    pub cell_w: u16,
    pub cell_h: u16,
}

impl Default for GpuCaps {
    fn default() -> Self {
        Self {
            mode: GpuMode::Disabled,
            cell_w: 10,
            cell_h: 20,
        }
    }
}

impl GpuCaps {
    pub fn detect(cols: u16, rows: u16) -> Self {
        let mode = detect_mode();
        if mode == GpuMode::Disabled {
            return Self::default();
        }
        let (cell_w, cell_h) = detect_cell_pixels(cols, rows);
        Self {
            mode,
            cell_w,
            cell_h,
        }
    }

    pub fn update_size(&mut self, cols: u16, rows: u16) {
        if self.mode != GpuMode::Disabled {
            let (cw, ch) = detect_cell_pixels(cols, rows);
            self.cell_w = cw;
            self.cell_h = ch;
        }
    }

    pub fn enabled(self) -> bool {
        self.mode != GpuMode::Disabled
    }
}

fn gpu_blocked_by_env() -> bool {
    let disabled =
        std::env::var("CYBERCENTER_GPU").is_ok_and(|v| v == "0" || v.eq_ignore_ascii_case("off"));
    let mux = std::env::var_os("TMUX").is_some() || std::env::var_os("STY").is_some();
    disabled || mux || std::env::var_os("NO_COLOR").is_some()
}

fn detect_kitty_family() -> (bool, bool) {
    let term = std::env::var("TERM").unwrap_or_default();
    if term == "dumb" {
        return (false, false);
    }
    let prog = std::env::var("TERM_PROGRAM").unwrap_or_default();
    let shm_ok = prog.eq_ignore_ascii_case("ghostty")
        || std::env::var_os("GHOSTTY_RESOURCES_DIR").is_some()
        || std::env::var_os("KITTY_WINDOW_ID").is_some()
        || term.contains("ghostty")
        || term.contains("kitty");
    let direct_only =
        prog.eq_ignore_ascii_case("wezterm") || std::env::var_os("KONSOLE_VERSION").is_some();
    (shm_ok, shm_ok || direct_only)
}

fn detect_mode() -> GpuMode {
    if gpu_blocked_by_env() {
        return GpuMode::Disabled;
    }
    let (shm_cap, any_cap) = detect_kitty_family();
    if !any_cap {
        return GpuMode::Disabled;
    }
    let remote =
        std::env::var_os("SSH_TTY").is_some() || std::env::var_os("SSH_CONNECTION").is_some();
    if shm_cap && !remote && shm_supported() {
        GpuMode::KittyShm
    } else {
        GpuMode::KittyDirect
    }
}

fn shm_supported() -> bool {
    if cfg!(target_os = "windows") {
        return false;
    }
    if cfg!(target_os = "macos") {
        return true;
    }
    std::path::Path::new("/dev/shm").is_dir()
}

fn detect_cell_pixels(cols: u16, rows: u16) -> (u16, u16) {
    if let Ok(ws) = crossterm::terminal::window_size()
        && ws.width > 0
        && ws.height > 0
    {
        let c = if ws.columns > 0 {
            ws.columns
        } else {
            cols.max(1)
        };
        let r = if ws.rows > 0 { ws.rows } else { rows.max(1) };
        let cw = (ws.width / c).clamp(6, 32);
        let ch = (ws.height / r).clamp(12, 64);
        return (cw, ch);
    }
    (10, 20)
}

#[derive(Default)]
struct SlotState {
    area: Rect,
    w: usize,
    h: usize,
    sig: u64,
    crt_scanlines: bool,
    dirty: bool,
    moved: bool,
    idle_frames: u16,
    fb: PixelFb,
}

struct KittyState {
    caps: GpuCaps,
    active_for_frame: bool,
    crt_scanlines: bool,
    used_mask: u64,
    prev_mask: u64,
    next_slot: usize,
    seq: u64,
    frame_gen: u64,
    pid: u32,
    slots: [SlotState; MAX_SLOTS],
    b64_scratch: Vec<u8>,
    shm_files: VecDeque<(u64, Instant, String)>,
}

impl Default for KittyState {
    fn default() -> Self {
        Self {
            caps: GpuCaps::default(),
            active_for_frame: false,
            crt_scanlines: false,
            used_mask: 0,
            prev_mask: 0,
            next_slot: 0,
            seq: 0,
            frame_gen: 0,
            pid: std::process::id(),
            slots: std::array::from_fn(|_| SlotState::default()),
            b64_scratch: Vec::new(),
            shm_files: VecDeque::new(),
        }
    }
}

thread_local! {
    static KITTY: RefCell<KittyState> = RefCell::new(KittyState::default());
    static RUNTIME_CAPS: std::cell::Cell<GpuCaps> = const { std::cell::Cell::new(GpuCaps { mode: GpuMode::Disabled, cell_w: 10, cell_h: 20 }) };
}

pub fn set_runtime_caps(caps: GpuCaps) {
    RUNTIME_CAPS.with(|c| c.set(caps));
}

pub fn runtime_caps() -> GpuCaps {
    RUNTIME_CAPS.with(std::cell::Cell::get)
}

pub fn update_runtime_size(cols: u16, rows: u16) {
    RUNTIME_CAPS.with(|c| {
        let mut caps = c.get();
        caps.update_size(cols, rows);
        c.set(caps);
    });
}

pub fn begin_frame(caps: GpuCaps, ascii: bool, reduced_color: bool, crt_scanlines: bool) {
    KITTY.with(|cell| {
        let mut st = cell.borrow_mut();
        st.caps = caps;
        st.active_for_frame = caps.enabled() && !ascii && !reduced_color;
        st.crt_scanlines = crt_scanlines;
        st.used_mask = 0;
        st.next_slot = 0;
    });
}

/// Suppresses all pixel layers for this frame (e.g. when a modal dialog covers the desk).
pub fn suppress_frame() {
    KITTY.with(|cell| {
        let mut st = cell.borrow_mut();
        st.active_for_frame = false;
        st.used_mask = 0;
        st.next_slot = 0;
    });
}

pub fn is_active() -> bool {
    KITTY.with(|cell| cell.borrow().active_for_frame)
}

fn slot_matches(slot: &SlotState, area: Rect, pw: usize, ph: usize, sig: u64, crt: bool) -> bool {
    sig != 0
        && slot.area == area
        && slot.w == pw
        && slot.h == ph
        && slot.sig == sig
        && slot.crt_scanlines == crt
}

/// Renders a native-DPI pixel panel into the next slot if GPU mode is active.
/// Returns `true` if handled on GPU (caller skips Unicode fallback).
pub fn render_panel(area: Rect, sig: u64, draw: impl FnOnce(&mut PixelFb)) -> bool {
    render_panel_impl(area, sig, true, true, None, draw)
}

/// Renders a native-DPI pixel panel without pre-clearing `fb.rgba` (for cached-backdrop scenes).
pub fn render_panel_raw(area: Rect, sig: u64, draw: impl FnOnce(&mut PixelFb)) -> bool {
    render_panel_impl(area, sig, true, false, None, draw)
}

/// Renders a smooth HD fluid panel (GPU bilinearly scaled up to `640x360`, no default scanlines, no pre-clear).
pub fn render_panel_smooth(area: Rect, sig: u64, draw: impl FnOnce(&mut PixelFb)) -> bool {
    render_panel_impl(area, sig, false, false, Some((640, 360)), draw)
}

fn resolve_fb_size(area: Rect, caps: GpuCaps, cap: Option<(u32, u32)>) -> (usize, usize) {
    match cap {
        Some((mw, mh)) => {
            fit_fb_size_max(area.width, area.height, caps.cell_w, caps.cell_h, mw, mh)
        }
        None => fit_fb_size(area.width, area.height, caps.cell_w, caps.cell_h),
    }
}

fn acquire_slot(
    st: &mut KittyState,
    area: Rect,
    sig: u64,
    clear_bg: bool,
    cap: Option<(u32, u32)>,
) -> Option<(usize, Option<PixelFb>, bool, [u8; 3])> {
    if !st.active_for_frame || st.next_slot >= MAX_SLOTS {
        return None;
    }
    let slot_idx = st.next_slot;
    st.next_slot += 1;
    st.used_mask |= 1u64 << slot_idx;
    let (pw, ph) = resolve_fb_size(area, st.caps, cap);
    let crt = st.crt_scanlines;
    let was_active = (st.prev_mask & (1u64 << slot_idx)) != 0;
    let slot = &mut st.slots[slot_idx];
    slot.idle_frames = 0;
    if was_active && slot_matches(slot, area, pw, ph, sig, crt) {
        slot.dirty = false;
        return Some((slot_idx, None, crt, [0; 3]));
    }
    slot.moved = was_active && slot.area != area;
    slot.area = area;
    slot.w = pw;
    slot.h = ph;
    slot.sig = sig;
    slot.crt_scanlines = crt;
    slot.dirty = true;
    let bg = super::color_rgb(crate::theme::pal().panel);
    let mut fb = std::mem::take(&mut slot.fb);
    if clear_bg {
        fb.resize_fill_bg(pw, ph, bg);
    } else {
        fb.resize_no_clear(pw, ph);
    }
    Some((slot_idx, Some(fb), crt, bg))
}

fn render_panel_impl(
    area: Rect,
    sig: u64,
    default_scanlines: bool,
    clear_bg: bool,
    cap: Option<(u32, u32)>,
    draw: impl FnOnce(&mut PixelFb),
) -> bool {
    if area.is_empty() {
        return is_active();
    }
    let taken = KITTY.with(|cell| acquire_slot(&mut cell.borrow_mut(), area, sig, clear_bg, cap));
    let Some((slot_idx, maybe_fb, crt, bg)) = taken else {
        return false;
    };
    if let Some(mut fb) = maybe_fb {
        // Run user draw closure with KITTY RefCell unborrowed so panic hooks never double-borrow.
        draw(&mut fb);
        if default_scanlines || crt {
            fb.apply_micro_scanlines(crt, bg);
        }
        if !fb.zbuf_used && fb.zbuf.capacity() > 0 {
            fb.zbuf = Vec::new();
        }
        KITTY.with(|cell| {
            cell.borrow_mut().slots[slot_idx].fb = fb;
        });
    }
    true
}

fn state_has_work(st: &KittyState) -> bool {
    if st.caps.mode == GpuMode::Disabled && st.prev_mask == 0 {
        return false;
    }
    let stale = st.prev_mask & !st.used_mask;
    stale != 0 || (0..MAX_SLOTS).any(|i| (st.used_mask & (1u64 << i)) != 0 && st.slots[i].dirty)
}

pub fn has_pending_work() -> bool {
    KITTY.with(|cell| state_has_work(&cell.borrow()))
}

fn prune_old_shm(st: &mut KittyState, now: Instant) {
    let min_age = Duration::from_millis(SHM_RETAIN_MS);
    while let Some((fgen, created, _)) = st.shm_files.front() {
        let old_enough = st.frame_gen.saturating_sub(*fgen) >= SHM_RETAIN_FRAMES
            && now.saturating_duration_since(*created) >= min_age;
        if old_enough || st.shm_files.len() > SHM_HARD_CAP {
            if let Some((_, _, path)) = st.shm_files.pop_front() {
                release_shm(&path);
            }
        } else {
            break;
        }
    }
}

/// Flushes Kitty deletions and updated image placements into the synchronized frame writer.
pub fn flush_pending(out: &mut impl Write) -> io::Result<()> {
    KITTY.with(|cell| {
        let mut st = cell.borrow_mut();
        st.frame_gen = st.frame_gen.wrapping_add(1);
        prune_old_shm(&mut st, Instant::now());
        reclaim_idle_slots(&mut st);
        if !state_has_work(&st) {
            st.prev_mask = st.used_mask;
            return Ok(());
        }
        let stale = st.prev_mask & !st.used_mask;
        out.write_all(b"\x1b7")?;
        emit_deletions(out, st.used_mask, st.prev_mask, stale)?;
        for i in 0..MAX_SLOTS {
            if (st.used_mask & (1u64 << i)) != 0 && st.slots[i].dirty {
                emit_slot(out, &mut st, i)?;
            }
        }
        out.write_all(b"\x1b8")?;
        st.prev_mask = st.used_mask;
        Ok(())
    })
}

fn reclaim_idle_slots(st: &mut KittyState) {
    for i in 0..MAX_SLOTS {
        if (st.used_mask & (1u64 << i)) == 0 {
            let slot = &mut st.slots[i];
            slot.idle_frames = slot.idle_frames.saturating_add(1);
            if slot.idle_frames == 60
                && (slot.fb.rgba.capacity() > 0 || slot.fb.zbuf.capacity() > 0)
            {
                slot.fb = PixelFb::default();
                slot.sig = 0;
            }
        }
    }
}

fn emit_deletions(out: &mut impl Write, used: u64, prev: u64, stale: u64) -> io::Result<()> {
    if used == 0 && prev != 0 {
        return out.write_all(b"\x1b_Ga=d,d=A,q=2\x1b\\");
    }
    for i in 0..MAX_SLOTS {
        if (stale & (1u64 << i)) != 0 {
            write!(out, "\x1b_Ga=d,d=I,i={},q=2\x1b\\", ID_BASE + i as u32)?;
        }
    }
    Ok(())
}

fn emit_slot(out: &mut impl Write, st: &mut KittyState, i: usize) -> io::Result<()> {
    st.slots[i].dirty = false;
    let moved = std::mem::take(&mut st.slots[i].moved);
    st.seq = st.seq.wrapping_add(1);
    let (seq, pid, mode) = (st.seq, st.pid, st.caps.mode);
    let area = st.slots[i].area;
    let (w, h) = (st.slots[i].w, st.slots[i].h);
    let bytes_len = w * h * 4;
    if bytes_len == 0 {
        return Ok(());
    }
    let id = ID_BASE + i as u32;
    if moved {
        write!(out, "\x1b_Ga=d,d=I,i={id},q=2\x1b\\")?;
    }
    write!(out, "\x1b[{};{}H", area.y + 1, area.x + 1)?;
    match mode {
        GpuMode::KittyShm => {
            if !emit_slot_shm(out, st, i, id, area, w, h, bytes_len, pid, seq)? {
                emit_slot_direct(out, st, i, id, area, w, h, bytes_len)?;
            }
        }
        GpuMode::KittyDirect => emit_slot_direct(out, st, i, id, area, w, h, bytes_len)?,
        GpuMode::Disabled => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_slot_shm(
    out: &mut impl Write,
    st: &mut KittyState,
    i: usize,
    id: u32,
    area: Rect,
    w: usize,
    h: usize,
    bytes_len: usize,
    pid: u32,
    seq: u64,
) -> io::Result<bool> {
    let name = shm_name(pid, i, seq);
    if write_shm(&name, &st.slots[i].fb.rgba[..bytes_len]).is_err() {
        return Ok(false);
    }
    // Never unlink mid-frame: the terminal reads & shm_unlinks asynchronously after stdout flush.
    st.shm_files
        .push_back((st.frame_gen, Instant::now(), shm_record(&name)));
    let mut name_b64 = String::with_capacity(64);
    encode_base64(name.as_bytes(), &mut name_b64);
    write!(
        out,
        "\x1b_Ga=T,t=s,f=32,s={w},v={h},i={id},p=1,c={},r={},z=-1,C=1,q=2;{name_b64}\x1b\\",
        area.width, area.height
    )?;
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
fn emit_slot_direct(
    out: &mut impl Write,
    st: &mut KittyState,
    i: usize,
    id: u32,
    area: Rect,
    w: usize,
    h: usize,
    bytes_len: usize,
) -> io::Result<()> {
    let mut b64 = std::mem::take(&mut st.b64_scratch);
    encode_rgba_as_rgb24_base64(&st.slots[i].fb.rgba[..bytes_len], &mut b64);
    write_direct_chunks(out, id, area, w, h, &b64)?;
    st.b64_scratch = b64;
    Ok(())
}

/// Cleans up any leftover `/dev/shm` files and emits clear sequence on terminal exit.
pub fn cleanup_on_exit(out: &mut impl Write) {
    let mut emit_clear = runtime_caps().enabled();
    KITTY.with(|cell| {
        if let Ok(mut st) = cell.try_borrow_mut() {
            if st.caps.mode != GpuMode::Disabled || st.prev_mask != 0 {
                emit_clear = true;
            }
            for (_, _, path) in st.shm_files.drain(..) {
                release_shm(&path);
            }
            st.prev_mask = 0;
            st.used_mask = 0;
        }
    });
    if emit_clear {
        let _ = out.write_all(b"\x1b_Ga=d,d=A,q=2\x1b\\");
    }
}

/// POSIX shm name, always 30 bytes. macOS `PSHMNAMLEN` is 31 including the trailing NUL.
fn shm_name(pid: u32, slot: usize, seq: u64) -> String {
    format!("/c{pid:08x}{:04x}{seq:016x}", slot & 0xffff)
}

fn shm_record(name: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        name.to_owned()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        format!("/dev/shm{name}")
    }
    #[cfg(target_os = "windows")]
    {
        name.to_owned()
    }
}

fn write_shm(name: &str, data: &[u8]) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        write_shm_posix(name, data)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        write_shm_file(&shm_record(name), data)
    }
    #[cfg(target_os = "windows")]
    {
        let _ = (name, data);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "POSIX shared memory is unsupported on Windows",
        ))
    }
}

fn release_shm(record: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = shm_unlink_name(record);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::fs::remove_file(record);
    }
    #[cfg(target_os = "windows")]
    {
        let _ = record;
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn write_shm_file(path: &str, data: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    if let Err(err) = f.write_all(data) {
        drop(f);
        let _ = std::fs::remove_file(path);
        return Err(err);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn write_shm_posix(name: &str, data: &[u8]) -> io::Result<()> {
    let fd = shm_open_exclusive(name)?;
    if let Err(err) = resize_shm(fd, data.len()).and_then(|()| map_and_write_shm(fd, data)) {
        return Err(fail_shm(fd, name, err));
    }
    close_fd(fd);
    Ok(())
}

#[cfg(target_os = "macos")]
fn shm_open_exclusive(name: &str) -> io::Result<libc::c_int> {
    let c_name = std::ffi::CString::new(name)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;
    // `shm_open` is variadic in libc 0.2; pass mode as `c_uint` so arm64/x86_64 varargs stay defined.
    let fd = unsafe {
        libc::shm_open(
            c_name.as_ptr(),
            libc::O_CREAT | libc::O_EXCL | libc::O_RDWR,
            0o600 as libc::c_uint,
        )
    };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(fd)
    }
}

#[cfg(target_os = "macos")]
fn resize_shm(fd: libc::c_int, len: usize) -> io::Result<()> {
    let Ok(len) = libc::off_t::try_from(len) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "shm length exceeds off_t",
        ));
    };
    if unsafe { libc::ftruncate(fd, len) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn map_and_write_shm(fd: libc::c_int, data: &[u8]) -> io::Result<()> {
    if data.is_empty() {
        return Ok(());
    }
    // Darwin XNU POSIX shm descriptors reject `write(2)` (ENOTSUP/EINVAL); populate via `mmap`.
    let ptr = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            data.len(),
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED,
            fd,
            0,
        )
    };
    if ptr == libc::MAP_FAILED {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was truncated to `data.len()` and `mmap` succeeded for `data.len()` bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast::<u8>(), data.len());
        let _ = libc::munmap(ptr, data.len());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn shm_unlink_name(name: &str) -> io::Result<()> {
    let c_name = std::ffi::CString::new(name)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;
    if unsafe { libc::shm_unlink(c_name.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn close_fd(fd: libc::c_int) {
    loop {
        if unsafe { libc::close(fd) } == 0 {
            return;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return;
        }
    }
}

#[cfg(target_os = "macos")]
fn fail_shm(fd: libc::c_int, name: &str, err: io::Error) -> io::Error {
    close_fd(fd);
    let _ = shm_unlink_name(name);
    err
}

fn write_direct_chunks(
    out: &mut impl Write,
    id: u32,
    area: Rect,
    w: usize,
    h: usize,
    bytes: &[u8],
) -> io::Result<()> {
    const CHUNK: usize = 4096;
    let first = bytes.len().min(CHUNK);
    let more = usize::from(first < bytes.len());
    write!(
        out,
        "\x1b_Ga=T,t=d,f=24,s={w},v={h},i={id},p=1,c={},r={},z=-1,C=1,q=2,m={more};",
        area.width, area.height
    )?;
    out.write_all(&bytes[..first])?;
    out.write_all(b"\x1b\\")?;
    let mut off = first;
    while off < bytes.len() {
        let end = (off + CHUNK).min(bytes.len());
        let hdr = if end < bytes.len() {
            b"\x1b_Gm=1;"
        } else {
            b"\x1b_Gm=0;"
        };
        out.write_all(hdr)?;
        out.write_all(&bytes[off..end])?;
        out.write_all(b"\x1b\\")?;
        off = end;
    }
    Ok(())
}

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Streams opaque RGBA8888 directly into RGB24 RFC 4648 base64 (pre-sized slice write, zero bounds churn).
fn encode_rgba_as_rgb24_base64(rgba: &[u8], out: &mut Vec<u8>) {
    let pixels = rgba.len() / 4;
    let total = pixels * 4;
    out.resize(total, 0);
    let (src_groups, src_rem) = rgba[..pixels * 4].as_chunks::<12>();
    let (dst_groups, dst_rem) = out[..total].as_chunks_mut::<12>();
    for (g, d) in src_groups.iter().zip(dst_groups.iter_mut()) {
        let a = (u32::from(g[0]) << 16) | (u32::from(g[1]) << 8) | u32::from(g[2]);
        let b = (u32::from(g[4]) << 16) | (u32::from(g[5]) << 8) | u32::from(g[6]);
        let c = (u32::from(g[8]) << 16) | (u32::from(g[9]) << 8) | u32::from(g[10]);
        *d = [
            B64_TABLE[((a >> 18) & 63) as usize],
            B64_TABLE[((a >> 12) & 63) as usize],
            B64_TABLE[((a >> 6) & 63) as usize],
            B64_TABLE[(a & 63) as usize],
            B64_TABLE[((b >> 18) & 63) as usize],
            B64_TABLE[((b >> 12) & 63) as usize],
            B64_TABLE[((b >> 6) & 63) as usize],
            B64_TABLE[(b & 63) as usize],
            B64_TABLE[((c >> 18) & 63) as usize],
            B64_TABLE[((c >> 12) & 63) as usize],
            B64_TABLE[((c >> 6) & 63) as usize],
            B64_TABLE[(c & 63) as usize],
        ];
    }
    for (px, d) in src_rem
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst_rem.as_chunks_mut::<4>().0.iter_mut())
    {
        let n = (u32::from(px[0]) << 16) | (u32::from(px[1]) << 8) | u32::from(px[2]);
        *d = [
            B64_TABLE[((n >> 18) & 63) as usize],
            B64_TABLE[((n >> 12) & 63) as usize],
            B64_TABLE[((n >> 6) & 63) as usize],
            B64_TABLE[(n & 63) as usize],
        ];
    }
}

/// Zero-crate RFC 4648 base64 encoder writing into a reusable String buffer.
pub fn encode_base64(input: &[u8], out: &mut String) {
    out.clear();
    let cap = input.len().div_ceil(3) * 4;
    let mut tmp = Vec::with_capacity(cap);
    let (chunks, rem) = input.as_chunks::<3>();
    for c in chunks {
        let n = (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]);
        tmp.extend_from_slice(&[
            B64_TABLE[((n >> 18) & 63) as usize],
            B64_TABLE[((n >> 12) & 63) as usize],
            B64_TABLE[((n >> 6) & 63) as usize],
            B64_TABLE[(n & 63) as usize],
        ]);
    }
    match rem {
        [a] => {
            let n = u32::from(*a) << 16;
            tmp.extend_from_slice(&[
                B64_TABLE[((n >> 18) & 63) as usize],
                B64_TABLE[((n >> 12) & 63) as usize],
                b'=',
                b'=',
            ]);
        }
        [a, b] => {
            let n = (u32::from(*a) << 16) | (u32::from(*b) << 8);
            tmp.extend_from_slice(&[
                B64_TABLE[((n >> 18) & 63) as usize],
                B64_TABLE[((n >> 12) & 63) as usize],
                B64_TABLE[((n >> 6) & 63) as usize],
                b'=',
            ]);
        }
        _ => {}
    }
    if let Ok(s) = std::str::from_utf8(&tmp) {
        out.push_str(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        let mut out = String::new();
        for (src, exp) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("/cc-holo-1-0-1", "L2NjLWhvbG8tMS0wLTE="),
        ] {
            encode_base64(src.as_bytes(), &mut out);
            assert_eq!(out, exp);
        }
    }

    #[test]
    fn direct_kitty_flush_emits_valid_apc_and_clears_stale_slots() {
        let caps = GpuCaps {
            mode: GpuMode::KittyDirect,
            cell_w: 10,
            cell_h: 20,
        };
        begin_frame(caps, false, false, false);
        assert!(render_panel(Rect::new(2, 3, 4, 2), 99, |fb| {
            fb.set_px(0, 0, 100, 240, 180, 255);
        }));
        let mut buf = Vec::new();
        flush_pending(&mut buf).unwrap();
        let s = String::from_utf8(buf).unwrap();
        assert!(s.contains("\x1b[4;3H"));
        assert!(s.contains("a=T,t=d,f=24,s=40,v=40,i=4200,p=1,c=4,r=2,z=-1,C=1,q=2"));

        // Second frame with same signature and CRT state skips transmission!
        begin_frame(caps, false, false, false);
        assert!(render_panel(Rect::new(2, 3, 4, 2), 99, |_| unreachable!()));
        let mut buf2 = Vec::new();
        flush_pending(&mut buf2).unwrap();
        assert!(buf2.is_empty());

        // Toggling CRT scanlines invalidates the slot cache and re-transmits!
        begin_frame(caps, false, false, true);
        assert!(render_panel(Rect::new(2, 3, 4, 2), 99, |fb| {
            fb.set_px(0, 0, 100, 240, 180, 255);
        }));
        let mut buf_crt = Vec::new();
        flush_pending(&mut buf_crt).unwrap();
        assert!(!buf_crt.is_empty());

        // Suppress frame deletes the placement cleanly!
        begin_frame(caps, false, false, false);
        suppress_frame();
        let mut buf3 = Vec::new();
        flush_pending(&mut buf3).unwrap();
        assert!(String::from_utf8(buf3).unwrap().contains("a=d,d=A,q=2"));

        // Cleanup with GPU disabled emits zero Kitty APC bytes!
        set_runtime_caps(GpuCaps::default());
        begin_frame(GpuCaps::default(), false, false, false);
        let mut buf4 = Vec::new();
        cleanup_on_exit(&mut buf4);
        assert!(buf4.is_empty());
    }

    #[test]
    fn shm_name_stays_within_macos_pshmnamlen_for_large_ids() {
        let name = shm_name(u32::MAX, usize::MAX, u64::MAX);
        assert!(name.len() <= 30, "len {}", name.len());
        assert!(name.is_ascii());
        assert!(name.starts_with('/'));
        assert!(!name[1..].contains('/'));
        assert!(shm_name(1, 0, 1).len() <= 30);
        assert_eq!(
            name,
            format!("/c{:08x}{:04x}{:016x}", u32::MAX, 0xffff, u64::MAX)
        );
    }

    #[cfg(target_os = "macos")]
    fn read_shm_record(name: &str) -> io::Result<Vec<u8>> {
        let c_name = std::ffi::CString::new(name).unwrap();
        let fd = unsafe { libc::shm_open(c_name.as_ptr(), libc::O_RDONLY, 0 as libc::c_uint) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(fd, &mut st) } != 0 {
            let err = io::Error::last_os_error();
            close_fd(fd);
            return Err(err);
        }
        let len = usize::try_from(st.st_size).unwrap_or(0);
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            let err = io::Error::last_os_error();
            close_fd(fd);
            return Err(err);
        }
        let out = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec() };
        unsafe {
            let _ = libc::munmap(ptr, len);
        }
        close_fd(fd);
        Ok(out)
    }

    #[cfg(not(target_os = "macos"))]
    fn read_shm_record(path: &str) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }

    #[test]
    fn shm_flush_preserves_all_slots_in_frame_and_cleans_up() {
        if !shm_supported() {
            return;
        }
        let caps = GpuCaps {
            mode: GpuMode::KittyShm,
            cell_w: 10,
            cell_h: 20,
        };
        begin_frame(caps, false, false, false);
        for slot in 0..24u16 {
            let ok = render_panel(Rect::new(slot * 2, 0, 2, 2), u64::from(slot) + 1, |fb| {
                fb.set_px(0, 0, 120, 240, 180, 255);
            });
            assert!(ok, "slot {slot} must fit within MAX_SLOTS");
        }
        let mut out = Vec::new();
        flush_pending(&mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.matches("a=T,t=s,f=32,").count(), 24);
        let records: Vec<String> = KITTY.with(|cell| {
            cell.borrow()
                .shm_files
                .iter()
                .map(|(_, _, p)| p.clone())
                .collect()
        });
        assert_eq!(records.len(), 24);
        for rec in &records {
            let bytes = read_shm_record(rec).unwrap_or_else(|e| panic!("missing {rec}: {e}"));
            let expected = 20 * 40 * 4;
            // Darwin rounds POSIX shm `st_size` up to the VM page size (16 KiB on Apple Silicon).
            #[cfg(target_os = "macos")]
            assert!(bytes.len() >= expected, "got {} < {expected}", bytes.len());
            #[cfg(not(target_os = "macos"))]
            assert_eq!(bytes.len(), expected);
            assert_eq!(&bytes[..4], &[120, 240, 180, 255]);
        }
        let mut exit_buf = Vec::new();
        cleanup_on_exit(&mut exit_buf);
        for rec in &records {
            assert!(read_shm_record(rec).is_err(), "leaked {rec}");
        }
    }
}
