//! GPU telemetry for the host sampler.
//!
//! Linux reads sysfs DRM (`amdgpu`, `i915`/`xe`, `hwmon`) and falls back to
//! `nvidia-smi` only when an NVIDIA PCI card lacks sysfs counters.
//! macOS parses `ioreg -rc IOAccelerator -w0` and, for Apple Silicon without
//! discrete VRAM, uses three quarters of `hw.memsize` as the unified budget.
use crate::model::sanitize;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process::Command;
#[cfg(target_os = "linux")]
use std::{fs, path::Path};

#[derive(Clone, Debug, Default)]
pub struct GpuInfo {
    pub index: usize,
    pub card: String,
    pub vendor: String,
    pub name: String,
    pub driver: String,
    pub pci_slot: String,
    pub busy_pct: Option<f64>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub gtt_used: Option<u64>,
    pub gtt_total: Option<u64>,
    pub sclk_mhz: Option<f64>,
    pub mclk_mhz: Option<f64>,
    pub temp_edge_c: Option<f64>,
    pub temp_hotspot_c: Option<f64>,
    pub power_w: Option<f64>,
    pub power_cap_w: Option<f64>,
    pub fan_rpm: Option<u32>,
    pub fan_pct: Option<f64>,
}

impl GpuInfo {
    pub fn vram_pct(&self) -> Option<f64> {
        let total = self.vram_total.filter(|&t| t > 0)?;
        Some((100.0 * self.vram_used? as f64 / total as f64).clamp(0.0, 100.0))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GpuSample {
    pub busy_pct: Option<f64>,
    pub vram_pct: Option<f64>,
    pub temp_c: Option<f64>,
    pub power_w: Option<f64>,
}

#[cfg(target_os = "linux")]
const NVIDIA_QUERY: &str = "pci.bus_id,name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,power.limit,clocks.current.graphics,clocks.current.memory,fan.speed";

#[cfg(any(test, target_os = "linux"))]
#[derive(Clone, Debug, Default, PartialEq)]
struct NvidiaSmiGpu {
    pci_slot: String,
    name: String,
    busy_pct: Option<f64>,
    vram_used: Option<u64>,
    vram_total: Option<u64>,
    temp_c: Option<f64>,
    power_w: Option<f64>,
    power_cap_w: Option<f64>,
    sclk_mhz: Option<f64>,
    mclk_mhz: Option<f64>,
    fan_pct: Option<f64>,
}

#[cfg(any(test, target_os = "linux"))]
struct ProbedGpu {
    info: GpuInfo,
    vendor_hex: String,
    needs_nvidia_fallback: bool,
}

#[cfg(any(test, target_os = "linux"))]
fn parse_float(text: &str) -> Option<f64> {
    text.trim().parse().ok()
}

#[cfg(any(test, target_os = "linux"))]
fn parse_mib(text: &str) -> Option<u64> {
    text.trim().parse::<u64>().ok()?.checked_mul(1_u64 << 20)
}

#[cfg(any(test, target_os = "linux"))]
fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut chars = line.chars().peekable();
    let mut quoted = false;
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => {
                fields.push(field.trim().to_owned());
                field.clear();
            }
            _ => field.push(ch),
        }
    }
    fields.push(field.trim().to_owned());
    fields
}

#[cfg(any(test, target_os = "linux"))]
fn parse_nvidia_smi_line(line: &str) -> Option<NvidiaSmiGpu> {
    let fields = split_csv_line(line);
    if fields.len() < 11 || fields[0].is_empty() {
        return None;
    }
    let metrics_at = fields.len() - 9;
    let metrics = &fields[metrics_at..];
    Some(NvidiaSmiGpu {
        pci_slot: fields[0].clone(),
        name: sanitize(&fields[1..metrics_at].join(", ")),
        busy_pct: parse_float(&metrics[0]),
        vram_used: parse_mib(&metrics[1]),
        vram_total: parse_mib(&metrics[2]),
        temp_c: parse_float(&metrics[3]),
        power_w: parse_float(&metrics[4]),
        power_cap_w: parse_float(&metrics[5]),
        sclk_mhz: parse_float(&metrics[6]),
        mclk_mhz: parse_float(&metrics[7]),
        fan_pct: parse_float(&metrics[8]),
    })
}

#[cfg(any(test, target_os = "linux"))]
fn parse_nvidia_smi_csv(text: &str) -> Vec<NvidiaSmiGpu> {
    text.lines().filter_map(parse_nvidia_smi_line).collect()
}

#[cfg(target_os = "linux")]
fn query_nvidia_smi() -> Option<Vec<NvidiaSmiGpu>> {
    let output = Command::new("nvidia-smi")
        .arg(format!("--query-gpu={NVIDIA_QUERY}"))
        .arg("--format=csv,noheader,nounits")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    Some(parse_nvidia_smi_csv(&stdout))
}

#[cfg(any(test, target_os = "linux"))]
fn normalize_pci_slot(raw: &str) -> String {
    let slot = raw.trim().to_ascii_lowercase();
    let Some((domain, rest)) = slot.split_once(':') else {
        return slot;
    };
    let Ok(domain) = u32::from_str_radix(domain, 16) else {
        return slot;
    };
    format!("{domain:04x}:{rest}")
}

#[cfg(any(test, target_os = "linux"))]
fn same_pci_slot(a: &str, b: &str) -> bool {
    normalize_pci_slot(a) == normalize_pci_slot(b)
}

#[cfg(any(test, target_os = "linux"))]
fn fill_option<T: Copy>(slot: &mut Option<T>, value: Option<T>) {
    if slot.is_none() {
        *slot = value;
    }
}

#[cfg(any(test, target_os = "linux"))]
fn apply_nvidia_metrics(info: &mut GpuInfo, row: &NvidiaSmiGpu) {
    if !row.name.is_empty() {
        info.name = row.name.clone();
    }
    fill_option(&mut info.busy_pct, row.busy_pct);
    fill_option(&mut info.vram_used, row.vram_used);
    fill_option(&mut info.vram_total, row.vram_total);
    fill_option(&mut info.temp_edge_c, row.temp_c);
    fill_option(&mut info.power_w, row.power_w);
    fill_option(&mut info.power_cap_w, row.power_cap_w);
    fill_option(&mut info.sclk_mhz, row.sclk_mhz);
    fill_option(&mut info.mclk_mhz, row.mclk_mhz);
    fill_option(&mut info.fan_pct, row.fan_pct);
}

#[cfg(any(test, target_os = "linux"))]
fn merge_nvidia_fallback(probed: &mut [ProbedGpu], rows: &[NvidiaSmiGpu]) {
    let mut nvidia_index = 0usize;
    for gpu in probed.iter_mut() {
        if gpu.vendor_hex != "0x10de" {
            continue;
        }
        let row = rows
            .iter()
            .find(|row| same_pci_slot(&row.pci_slot, &gpu.info.pci_slot))
            .or_else(|| rows.get(nvidia_index));
        nvidia_index += 1;
        if let Some(row) = row {
            apply_nvidia_metrics(&mut gpu.info, row);
        }
    }
}

#[cfg(target_os = "linux")]
fn read_str(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_owned())
}

#[cfg(target_os = "linux")]
fn read_u64(path: &Path) -> Option<u64> {
    read_str(path)?.parse().ok()
}

#[cfg(target_os = "linux")]
fn vendor_label(hex: &str) -> &'static str {
    match hex {
        "0x1002" => "AMD",
        "0x10de" => "NVIDIA",
        "0x8086" => "Intel",
        _ => "GPU",
    }
}

#[cfg(target_os = "linux")]
fn amd_model_hint(dev: &str, vram_gib: u64) -> String {
    match dev {
        "0x73ff" => "Radeon RX 6600/6650 XT".into(),
        "0x73df" => "Radeon RX 6700/6750 XT".into(),
        "0x73bf" => "Radeon RX 6800/6900 XT".into(),
        "0x744c" => "Radeon RX 7900 XT/XTX".into(),
        "0x747e" => "Radeon RX 7700/7800 XT".into(),
        "0x7480" => "Radeon RX 7600".into(),
        "0x1638" | "0x1636" | "0x164c" => "Radeon Vega Graphics (iGPU)".into(),
        "0x15bf" | "0x15c8" | "0x164e" => "Radeon RDNA Graphics (iGPU)".into(),
        _ if vram_gib >= 2 => format!("Radeon Discrete ({dev})"),
        _ => format!("Radeon Graphics ({dev})"),
    }
}

#[cfg(target_os = "linux")]
fn parse_uevent(dev_dir: &Path) -> (String, String) {
    let raw = read_str(&dev_dir.join("uevent")).unwrap_or_default();
    let mut driver = String::new();
    let mut slot = String::new();
    for line in raw.lines() {
        if let Some(v) = line.strip_prefix("DRIVER=") {
            driver = sanitize(v);
        } else if let Some(v) = line.strip_prefix("PCI_SLOT_NAME=") {
            slot = sanitize(v);
        }
    }
    (driver, slot)
}

#[cfg(target_os = "linux")]
fn find_hwmon(dev_dir: &Path) -> Option<std::path::PathBuf> {
    fs::read_dir(dev_dir.join("hwmon"))
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.is_dir())
}

#[cfg(target_os = "linux")]
fn read_hwmon_metrics(hw: &Path, info: &mut GpuInfo) {
    info.temp_edge_c = read_u64(&hw.join("temp1_input")).map(|v| v as f64 / 1000.0);
    info.temp_hotspot_c = read_u64(&hw.join("temp2_input")).map(|v| v as f64 / 1000.0);
    info.power_w = read_u64(&hw.join("power1_average"))
        .or_else(|| read_u64(&hw.join("power1_input")))
        .map(|v| v as f64 / 1_000_000.0);
    info.power_cap_w = read_u64(&hw.join("power1_cap")).map(|v| v as f64 / 1_000_000.0);
    info.sclk_mhz = read_u64(&hw.join("freq1_input")).map(|v| v as f64 / 1_000_000.0);
    info.mclk_mhz = read_u64(&hw.join("freq2_input")).map(|v| v as f64 / 1_000_000.0);
    info.fan_rpm = read_u64(&hw.join("fan1_input")).map(|v| v as u32);
    if let (Some(pwm), Some(max)) = (read_u64(&hw.join("pwm1")), read_u64(&hw.join("pwm1_max")))
        && max > 0
    {
        info.fan_pct = Some((100.0 * pwm as f64 / max as f64).clamp(0.0, 100.0));
    }
}

#[cfg(target_os = "linux")]
fn probe_drm_card(card: &str, card_dir: &Path) -> Option<ProbedGpu> {
    let dev_dir = card_dir.join("device");
    if !dev_dir.is_dir() {
        return None;
    }
    let vendor_hex = read_str(&dev_dir.join("vendor")).unwrap_or_default();
    let device_hex = read_str(&dev_dir.join("device")).unwrap_or_default();
    let (driver, pci_slot) = parse_uevent(&dev_dir);
    let vendor = vendor_label(&vendor_hex).to_owned();
    let vram_used = read_u64(&dev_dir.join("mem_info_vram_used"));
    let vram_total = read_u64(&dev_dir.join("mem_info_vram_total"));
    let vram_gib = vram_total.unwrap_or(0) >> 30;
    let product = read_str(&dev_dir.join("product_name")).filter(|name| !name.is_empty());
    let name = if vendor_hex == "0x1002" {
        format!("AMD {}", amd_model_hint(&device_hex, vram_gib))
    } else if let Some(product) = product {
        sanitize(&product)
    } else if !driver.is_empty() {
        format!("{vendor} ({driver} {device_hex})")
    } else {
        format!("{vendor} {device_hex}")
    };
    let mut info = GpuInfo {
        index: 0,
        card: sanitize(card),
        vendor,
        name,
        driver,
        pci_slot,
        busy_pct: read_u64(&dev_dir.join("gpu_busy_percent")).map(|v| v as f64),
        vram_used,
        vram_total,
        gtt_used: read_u64(&dev_dir.join("mem_info_gtt_used")),
        gtt_total: read_u64(&dev_dir.join("mem_info_gtt_total")),
        ..GpuInfo::default()
    };
    if let Some(hw) = find_hwmon(&dev_dir) {
        read_hwmon_metrics(&hw, &mut info);
    }
    if info.sclk_mhz.is_none() {
        info.sclk_mhz = read_u64(&card_dir.join("gt_cur_freq_mhz")).map(|v| v as f64);
    }
    let needs_nvidia_fallback =
        vendor_hex == "0x10de" && (info.busy_pct.is_none() || info.vram_total.is_none());
    Some(ProbedGpu {
        info,
        vendor_hex,
        needs_nvidia_fallback,
    })
}

#[cfg(target_os = "linux")]
pub(super) fn collect_gpus() -> Vec<GpuInfo> {
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut cards: Vec<(String, std::path::PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let suffix = name.strip_prefix("card")?;
            (!suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
                .then(|| (name, e.path()))
        })
        .collect();
    cards.sort_by(|a, b| a.0.cmp(&b.0));
    let mut probed: Vec<ProbedGpu> = cards
        .into_iter()
        .filter_map(|(name, path)| probe_drm_card(&name, &path))
        .collect();
    if probed.iter().any(|gpu| gpu.needs_nvidia_fallback)
        && let Some(rows) = query_nvidia_smi()
    {
        merge_nvidia_fallback(&mut probed, &rows);
    }
    let mut gpus: Vec<GpuInfo> = probed.into_iter().map(|gpu| gpu.info).collect();
    // Put discrete high-VRAM GPU first as GPU 0 for primary visibility.
    gpus.sort_by(|a, b| {
        b.vram_total
            .unwrap_or(0)
            .cmp(&a.vram_total.unwrap_or(0))
            .then_with(|| a.card.cmp(&b.card))
    });
    for (idx, g) in gpus.iter_mut().enumerate() {
        g.index = idx;
    }
    gpus
}

#[cfg(target_os = "macos")]
pub(super) fn collect_gpus() -> Vec<GpuInfo> {
    if let Some(cached) = fresh_gpu_cache() {
        return cached;
    }
    let gpus = query_macos_gpus();
    store_gpu_cache(&gpus);
    gpus
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn collect_gpus() -> Vec<GpuInfo> {
    Vec::new()
}

#[cfg(target_os = "macos")]
fn query_macos_gpus() -> Vec<GpuInfo> {
    parse_macos_ioreg_gpus(&ioreg_accelerator_text(), host_mem_bytes())
}

#[cfg(target_os = "macos")]
fn ioreg_accelerator_text() -> String {
    let Ok(output) = Command::new("ioreg")
        .args(["-r", "-d", "1", "-c", "IOAccelerator", "-w0"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return String::new();
    };
    if !output.status.success() {
        return String::new();
    }
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[cfg(target_os = "macos")]
fn host_mem_bytes() -> Option<u64> {
    let mut bytes = 0u64;
    let mut len = std::mem::size_of::<u64>();
    // SAFETY: the name is a C string and `bytes`/`len` match a u64 sysctl slot.
    let rc = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            std::ptr::from_mut(&mut bytes).cast::<std::ffi::c_void>(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || len != std::mem::size_of::<u64>() {
        return None;
    }
    Some(bytes)
}

#[cfg(target_os = "macos")]
struct CachedGpus {
    at: std::time::Instant,
    gpus: Vec<GpuInfo>,
}

#[cfg(target_os = "macos")]
fn gpu_cache() -> &'static std::sync::Mutex<Option<CachedGpus>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<CachedGpus>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

#[cfg(target_os = "macos")]
fn fresh_gpu_cache() -> Option<Vec<GpuInfo>> {
    let guard = gpu_cache().lock().unwrap_or_else(|err| err.into_inner());
    let cached = guard.as_ref()?;
    (cached.at.elapsed() < std::time::Duration::from_secs(1)).then(|| cached.gpus.clone())
}

#[cfg(target_os = "macos")]
fn store_gpu_cache(gpus: &[GpuInfo]) {
    let mut guard = gpu_cache().lock().unwrap_or_else(|err| err.into_inner());
    *guard = Some(CachedGpus {
        at: std::time::Instant::now(),
        gpus: gpus.to_vec(),
    });
}

#[cfg(any(test, target_os = "macos"))]
fn parse_macos_ioreg_gpus(text: &str, host_mem_bytes: Option<u64>) -> Vec<GpuInfo> {
    let mut gpus = Vec::new();
    for (class_name, body) in accelerator_blocks(text) {
        if let Some(gpu) = gpu_from_block(&class_name, &body, host_mem_bytes) {
            gpus.push(gpu);
        }
    }
    number_gpus(&mut gpus);
    gpus
}

#[cfg(any(test, target_os = "macos"))]
fn accelerator_blocks(text: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut class_name = String::new();
    let mut body = String::new();
    let mut open = false;
    for line in text.lines() {
        if let Some(name) = class_from_header(line) {
            push_block(&mut blocks, &class_name, &body, open);
            class_name = name;
            body.clear();
            open = true;
        } else if open {
            body.push_str(line);
            body.push('\n');
        }
    }
    push_block(&mut blocks, &class_name, &body, open);
    blocks
}

#[cfg(any(test, target_os = "macos"))]
fn push_block(blocks: &mut Vec<(String, String)>, class_name: &str, body: &str, open: bool) {
    if open && !class_name.is_empty() {
        blocks.push((class_name.to_owned(), body.to_owned()));
    }
}

#[cfg(any(test, target_os = "macos"))]
fn class_from_header(line: &str) -> Option<String> {
    let rest = line.split("<class ").nth(1)?;
    let name = rest.split([',', '>']).next()?.trim();
    (!name.is_empty() && !name.contains(' ')).then(|| name.to_owned())
}

#[cfg(any(test, target_os = "macos"))]
fn gpu_from_block(class_name: &str, body: &str, host_mem: Option<u64>) -> Option<GpuInfo> {
    if !is_gpu_block(class_name, body) {
        return None;
    }
    let driver = driver_name(body, class_name);
    let name = model_name(body, class_name);
    let vendor = macos_vendor(&driver, &name).to_owned();
    let unified = apple_silicon(&driver, &name);
    let vram_total = vram_total_bytes(body, unified, host_mem);
    let vram_used = vram_used_bytes(body, unified);
    Some(GpuInfo {
        vendor,
        name,
        driver: sanitize(&driver),
        busy_pct: parse_busy(body),
        vram_used,
        vram_total,
        gtt_used: dict_u64(body, "Alloc system memory"),
        ..GpuInfo::default()
    })
}

#[cfg(any(test, target_os = "macos"))]
fn is_gpu_block(class_name: &str, body: &str) -> bool {
    looks_like_gpu(class_name, body) && !is_user_client(class_name) && has_gpu_metrics(body)
}

#[cfg(any(test, target_os = "macos"))]
fn is_user_client(class_name: &str) -> bool {
    let lower = class_name.to_ascii_lowercase();
    lower.contains("userclient") || lower.contains("context") || lower.contains("queue")
}

#[cfg(any(test, target_os = "macos"))]
fn looks_like_gpu(class_name: &str, body: &str) -> bool {
    let driver = dict_string(body, "IOClass").unwrap_or_default();
    let blob = format!(
        "{} {}",
        class_name.to_ascii_lowercase(),
        driver.to_ascii_lowercase()
    );
    ["agx", "accelerator", "radeon", "intel", "amd"]
        .iter()
        .any(|needle| blob.contains(needle))
}

#[cfg(any(test, target_os = "macos"))]
fn has_gpu_metrics(body: &str) -> bool {
    dict_string(body, "model").is_some()
        || dict_value(body, "Device Utilization %").is_some()
        || dict_value(body, "VRAM,totalMB").is_some()
}

#[cfg(any(test, target_os = "macos"))]
fn driver_name(body: &str, class_name: &str) -> String {
    dict_string(body, "IOClass").unwrap_or_else(|| sanitize(class_name))
}

#[cfg(any(test, target_os = "macos"))]
fn model_name(body: &str, class_name: &str) -> String {
    dict_string(body, "model").unwrap_or_else(|| sanitize(class_name))
}

#[cfg(any(test, target_os = "macos"))]
fn macos_vendor(driver: &str, model: &str) -> &'static str {
    let blob = format!(
        "{} {}",
        driver.to_ascii_lowercase(),
        model.to_ascii_lowercase()
    );
    const VENDORS: &[(&str, &str)] = &[
        ("apple", "Apple"),
        ("agx", "Apple"),
        ("amd", "AMD"),
        ("radeon", "AMD"),
        ("intel", "Intel"),
    ];
    VENDORS
        .iter()
        .find(|(needle, _)| blob.contains(needle))
        .map(|(_, vendor)| *vendor)
        .unwrap_or("GPU")
}

#[cfg(any(test, target_os = "macos"))]
fn vram_total_bytes(body: &str, unified: bool, host_mem: Option<u64>) -> Option<u64> {
    if let Some(mib) = dict_u64(body, "VRAM,totalMB") {
        return mib.checked_mul(1024 * 1024);
    }
    if unified {
        return host_mem.and_then(unified_ceiling);
    }
    None
}

#[cfg(any(test, target_os = "macos"))]
fn vram_used_bytes(body: &str, unified: bool) -> Option<u64> {
    if let Some(bytes) = dict_u64(body, "vramUsedBytes") {
        return Some(bytes);
    }
    // Only Apple Silicon unified memory maps "In use system memory" to GPU VRAM usage.
    unified
        .then(|| dict_u64(body, "In use system memory"))
        .flatten()
}

#[cfg(any(test, target_os = "macos"))]
fn unified_ceiling(bytes: u64) -> Option<u64> {
    bytes.checked_mul(3).map(|total| total / 4)
}

#[cfg(any(test, target_os = "macos"))]
fn apple_silicon(driver: &str, model: &str) -> bool {
    let driver = driver.to_ascii_lowercase();
    driver.contains("agx") || model.to_ascii_lowercase().starts_with("apple")
}

#[cfg(any(test, target_os = "macos"))]
fn parse_busy(text: &str) -> Option<f64> {
    let raw = dict_value(text, "Device Utilization %")?;
    let number: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_digit() || *ch == '.' || *ch == '-')
        .collect();
    let value = number.parse::<f64>().ok()?;
    value.is_finite().then_some(value.clamp(0.0, 100.0))
}

#[cfg(any(test, target_os = "macos"))]
fn dict_u64(text: &str, key: &str) -> Option<u64> {
    let raw = dict_value(text, key)?.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("n/a") {
        return None;
    }
    raw.parse().ok()
}

#[cfg(any(test, target_os = "macos"))]
fn dict_string(text: &str, key: &str) -> Option<String> {
    let value = dict_value(text, key)?.trim();
    if value.is_empty() {
        return None;
    }
    Some(sanitize(value))
}

#[cfg(any(test, target_os = "macos"))]
fn dict_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut rest = text;
    while let Some(index) = rest.find(&needle) {
        let after = rest[index + needle.len()..].trim_start();
        if let Some(value) = after.strip_prefix('=') {
            return Some(raw_ioreg_token(value.trim_start()));
        }
        let next = index + needle.len();
        if next >= rest.len() {
            break;
        }
        rest = &rest[next..];
    }
    None
}

#[cfg(any(test, target_os = "macos"))]
fn raw_ioreg_token(after: &str) -> &str {
    if let Some(rest) = after.strip_prefix('"') {
        let end = rest.find('"').unwrap_or(rest.len());
        return &rest[..end];
    }
    let end = after
        .find(|ch: char| ch == ',' || ch == '}' || ch.is_whitespace())
        .unwrap_or(after.len());
    &after[..end]
}

#[cfg(any(test, target_os = "macos"))]
fn number_gpus(gpus: &mut [GpuInfo]) {
    for (index, gpu) in gpus.iter_mut().enumerate() {
        gpu.index = index;
        gpu.card = format!("accel{index}");
    }
}

pub(super) fn to_samples(gpus: &[GpuInfo]) -> Vec<GpuSample> {
    gpus.iter()
        .map(|g| GpuSample {
            busy_pct: g.busy_pct,
            vram_pct: g.vram_pct(),
            temp_c: g.temp_edge_c.or(g.temp_hotspot_c),
            power_w: g.power_w,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_smi_csv_parses_metrics_and_preserves_na_as_absent() {
        let rows = parse_nvidia_smi_csv(
            "00000000:01:00.0, NVIDIA GeForce RTX 4090, 17, 1536, 24564, 43, 91.25, 450.0, 2115, 10501, 0\n\
             00000000:02:00.0, \"NVIDIA A100, SXM4 80GB\", N/A, N/A, 81920, 36, N/A, 400.0, N/A, 1215, N/A\n",
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].pci_slot, "00000000:01:00.0");
        assert_eq!(rows[0].name, "NVIDIA GeForce RTX 4090");
        assert_eq!(rows[0].busy_pct, Some(17.0));
        assert_eq!(rows[0].vram_used, Some(1536 * 1024 * 1024));
        assert_eq!(rows[0].vram_total, Some(24564 * 1024 * 1024));
        assert_eq!(rows[0].temp_c, Some(43.0));
        assert_eq!(rows[0].power_w, Some(91.25));
        assert_eq!(rows[0].power_cap_w, Some(450.0));
        assert_eq!(rows[0].sclk_mhz, Some(2115.0));
        assert_eq!(rows[0].mclk_mhz, Some(10501.0));
        assert_eq!(rows[0].fan_pct, Some(0.0));

        assert_eq!(rows[1].name, "NVIDIA A100, SXM4 80GB");
        assert_eq!(rows[1].busy_pct, None);
        assert_eq!(rows[1].vram_used, None);
        assert_eq!(rows[1].vram_total, Some(81920 * 1024 * 1024));
        assert_eq!(rows[1].power_w, None);
        assert_eq!(rows[1].fan_pct, None);
    }

    #[test]
    fn nvidia_merge_matches_normalized_pci_slot_and_fills_only_missing_metrics() {
        let rows = parse_nvidia_smi_csv(
            "00000000:01:00.0, NVIDIA RTX A, 11, 100, 1000, 40, 50.0, 100.0, 1000, 5000, 10\n\
             00000000:02:00.0, NVIDIA RTX B, 77, 200, 2000, 55, 80.0, 200.0, 2000, 7000, 20\n",
        );
        let mut probed = vec![ProbedGpu {
            info: GpuInfo {
                vendor: "NVIDIA".into(),
                pci_slot: "0000:02:00.0".into(),
                power_w: Some(12.5),
                ..GpuInfo::default()
            },
            vendor_hex: "0x10de".into(),
            needs_nvidia_fallback: true,
        }];
        merge_nvidia_fallback(&mut probed, &rows);
        assert!(probed[0].needs_nvidia_fallback);
        let gpu = &probed[0].info;
        assert_eq!(gpu.name, "NVIDIA RTX B");
        assert_eq!(gpu.busy_pct, Some(77.0));
        assert_eq!(gpu.vram_used, Some(200 * 1024 * 1024));
        assert_eq!(gpu.temp_edge_c, Some(55.0));
        assert_eq!(gpu.power_w, Some(12.5));
        assert_eq!(gpu.power_cap_w, Some(200.0));
        assert_eq!(gpu.fan_pct, Some(20.0));
    }

    #[test]
    fn pci_slots_compare_across_sysfs_and_nvidia_smi_domain_widths() {
        assert!(same_pci_slot("0000:0a:00.0", "00000000:0A:00.0"));
        assert!(!same_pci_slot("0000:0a:00.0", "00000000:0b:00.0"));
    }

    #[test]
    fn parses_apple_m4_unified_memory_and_skips_bare_accelerator() {
        let host = 16u64 * 1024 * 1024 * 1024;
        let text = "\
+-o IOAccelerator  <class IOAccelerator, id 0x100000100, registered, matched, active, busy 0 (0 ms), retain 8>
  | {
  |   \"IOClass\" = \"IOAccelerator\"
  | }
+-o AGXAcceleratorG16G  <class AGXAcceleratorG16G, id 0x100000200, registered, matched, active, busy 0 (10 ms), retain 40>
  | {
  |   \"IOClass\" = \"AGXAcceleratorG16G\"
  |   \"model\" = \"Apple M4\"
  |   \"PerformanceStatistics\" = {\"Device Utilization %\"=27,\"In use system memory\"=1610612736,\"Alloc system memory\"=3221225472}
  | }
";
        let gpus = parse_macos_ioreg_gpus(text, Some(host));
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].index, 0);
        assert_eq!(gpus[0].card, "accel0");
        assert_eq!(gpus[0].vendor, "Apple");
        assert_eq!(gpus[0].name, "Apple M4");
        assert_eq!(gpus[0].driver, "AGXAcceleratorG16G");
        assert_eq!(gpus[0].busy_pct, Some(27.0));
        assert_eq!(gpus[0].vram_used, Some(1_610_612_736));
        assert_eq!(gpus[0].gtt_used, Some(3_221_225_472));
        assert_eq!(gpus[0].vram_total, Some(host * 3 / 4));
        assert_eq!(gpus[0].pci_slot, "");
    }

    #[test]
    fn parses_discrete_amd_and_intel_vram_without_unified_ceiling() {
        let host = 64u64 * 1024 * 1024 * 1024;
        let text = "\
+-o AMDRadeonAccelerator  <class AMDRadeonAccelerator, id 0x100000300, registered, matched, active, busy 0 (3 ms), retain 20>
  | {
  |   \"IOClass\" = \"AMDRadeonX6000_AMDAccel2\"
  |   \"model\" = \"AMD Radeon Pro 5500M\"
  |   \"PerformanceStatistics\" = {\"Device Utilization %\"=41,\"VRAM,totalMB\"=8192,\"In use system memory\"=1048576,\"Alloc system memory\"=2097152}
  | }
+-o IntelAccelerator  <class IntelAccelerator, id 0x100000400, registered, matched, active, busy 0 (1 ms), retain 12>
  | {
  |   \"IOClass\" = \"IntelAccelerator\"
  |   \"model\" = \"Intel UHD Graphics 630\"
  |   \"PerformanceStatistics\" = {\"Device Utilization %\"=4,\"In use system memory\"=4096,\"Alloc system memory\"=8192}
  | }
";
        let gpus = parse_macos_ioreg_gpus(text, Some(host));
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].vendor, "AMD");
        assert_eq!(gpus[0].name, "AMD Radeon Pro 5500M");
        assert_eq!(gpus[0].driver, "AMDRadeonX6000_AMDAccel2");
        assert_eq!(gpus[0].card, "accel0");
        assert_eq!(gpus[0].busy_pct, Some(41.0));
        assert_eq!(gpus[0].vram_used, None);
        assert_eq!(gpus[0].gtt_used, Some(2_097_152));
        assert_eq!(gpus[0].vram_total, Some(8192 * 1024 * 1024));
        assert_ne!(gpus[0].vram_total, Some(host * 3 / 4));
        assert_eq!(gpus[1].index, 1);
        assert_eq!(gpus[1].card, "accel1");
        assert_eq!(gpus[1].vendor, "Intel");
        assert_eq!(gpus[1].name, "Intel UHD Graphics 630");
        assert_eq!(gpus[1].driver, "IntelAccelerator");
        assert_eq!(gpus[1].busy_pct, Some(4.0));
        assert_eq!(gpus[1].vram_used, None);
        assert_eq!(gpus[1].gtt_used, Some(8192));
        assert_eq!(gpus[1].vram_total, None);

        let with_vram = "\
+-o AMDRadeonAccelerator  <class AMDRadeonAccelerator, id 0x1>
  | {
  |   \"IOClass\" = \"AMDRadeonX6000\"
  |   \"model\" = \"AMD Radeon Pro 5500M\"
  |   \"PerformanceStatistics\" = {\"Device Utilization %\"=22,\"VRAM,totalMB\"=8192,\"vramUsedBytes\"=2147483648,\"Alloc system memory\"=524288}
  | }
";
        let gpus = parse_macos_ioreg_gpus(with_vram, Some(host));
        assert_eq!(gpus[0].vram_used, Some(2_147_483_648));
        assert_eq!(gpus[0].vram_total, Some(8192 * 1024 * 1024));
    }

    #[test]
    fn parses_multiline_stats_and_leaves_total_absent_without_host_memory() {
        let text = "\
+-o AGXAccelerator  <class AGXAccelerator, id 0x9, registered, matched, active, busy 0, retain 2>
  | {
  |   \"IOClass\" = \"AGXAccelerator\"
  |   \"model\" = \"Apple M4\"
  |   \"PerformanceStatistics\" = {
  |     \"Device Utilization %\" = 8
  |     \"In use system memory\" = 100
  |     \"Alloc system memory\" = 200
  |   }
  | }
";
        let gpus = parse_macos_ioreg_gpus(text, None);
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].vendor, "Apple");
        assert_eq!(gpus[0].name, "Apple M4");
        assert_eq!(gpus[0].driver, "AGXAccelerator");
        assert_eq!(gpus[0].busy_pct, Some(8.0));
        assert_eq!(gpus[0].vram_used, Some(100));
        assert_eq!(gpus[0].gtt_used, Some(200));
        assert_eq!(gpus[0].vram_total, None);
    }

    #[test]
    fn malformed_ioreg_metrics_are_absent_and_empty_text_is_empty() {
        let host = 8u64 * 1024 * 1024 * 1024;
        let text = "\
+-o AGXAccelerator  <class AGXAccelerator, id 0x1, registered, matched, active, busy 0, retain 1>
  | {
  |   \"IOClass\" = \"AGXAccelerator\"
  |   \"model\" = \"Apple M4\"
  |   \"PerformanceStatistics\" = {\"Device Utilization %\"=\"150%\",\"In use system memory\"=\"nope\",\"Alloc system memory\"=0,\"VRAM,totalMB\"=\"N/A\"}
  | }
not a registry object
";
        let gpus = parse_macos_ioreg_gpus(text, Some(host));
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].busy_pct, Some(100.0));
        assert_eq!(gpus[0].vram_used, None);
        assert_eq!(gpus[0].gtt_used, Some(0));
        assert_eq!(gpus[0].vram_total, Some(host * 3 / 4));
        assert!(parse_macos_ioreg_gpus("", Some(host)).is_empty());
        assert!(parse_macos_ioreg_gpus("garbage", None).is_empty());
    }

    #[test]
    fn quoted_discrete_vram_overrides_the_apple_silicon_ceiling() {
        let host = 16u64 * 1024 * 1024 * 1024;
        let text = "\
+-o AGXAccelerator  <class AGXAccelerator, id 0x1, registered, matched, active, busy 0, retain 1>
  | {
  |   \"IOClass\" = \"AGXAccelerator\"
  |   \"model\" = \"Apple M4\"
  |   \"PerformanceStatistics\" = {\"Device Utilization %\"=\"1\",\"VRAM,totalMB\"=4096,\"In use system memory\"=2,\"Alloc system memory\"=3}
  | }
";
        let gpus = parse_macos_ioreg_gpus(text, Some(host));
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].busy_pct, Some(1.0));
        assert_eq!(gpus[0].vram_total, Some(4096 * 1024 * 1024));
        assert_eq!(gpus[0].vram_used, Some(2));
        assert_eq!(gpus[0].gtt_used, Some(3));
    }

    #[test]
    fn macos_ioreg_ignores_agx_user_client_children() {
        let sample = r#"
+-o AGXAcceleratorG16G  <class AGXAcceleratorG16G, id 0x1000004c8, registered, matched, active>
  |   "PerformanceStatistics" = {"In use system memory (driver)"=0,"Alloc system memory"=478593024,"Device Utilization %"=12,"In use system memory"=11075584}
  |   "model" = "Apple M4"
  |   "IOClass" = "AGXAcceleratorG16G"
  +-o AGXDeviceUserClient  <class AGXDeviceUserClient, id 0x100000be5, !registered>
  +-o AGXDeviceUserClient  <class AGXDeviceUserClient, id 0x100000be6, !registered>
"#;
        let gpus = parse_macos_ioreg_gpus(sample, Some(16 << 30));
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].name, "Apple M4");
        assert_eq!(gpus[0].driver, "AGXAcceleratorG16G");
        assert_eq!(gpus[0].busy_pct, Some(12.0));
        assert_eq!(gpus[0].vram_used, Some(11_075_584));
        assert_eq!(gpus[0].gtt_used, Some(478_593_024));
        assert_eq!(gpus[0].vram_total, Some(12 << 30));
    }
}
