//! Real Linux multi-GPU telemetry collector via sysfs DRM (`amdgpu`, `i915`/`xe`, `hwmon`).
//! Zero external crates; zero subprocess forks unless an NVIDIA PCI card lacks sysfs counters.
use crate::model::sanitize;
use std::{fs, path::Path, process::Command};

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

const NVIDIA_QUERY: &str = "pci.bus_id,name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,power.limit,clocks.current.graphics,clocks.current.memory,fan.speed";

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

struct ProbedGpu {
    info: GpuInfo,
    vendor_hex: String,
    needs_nvidia_fallback: bool,
}

fn parse_float(text: &str) -> Option<f64> {
    text.trim().parse().ok()
}

fn parse_mib(text: &str) -> Option<u64> {
    text.trim().parse::<u64>().ok()?.checked_mul(1_u64 << 20)
}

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

fn parse_nvidia_smi_csv(text: &str) -> Vec<NvidiaSmiGpu> {
    text.lines().filter_map(parse_nvidia_smi_line).collect()
}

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

fn same_pci_slot(a: &str, b: &str) -> bool {
    normalize_pci_slot(a) == normalize_pci_slot(b)
}

fn fill_option<T: Copy>(slot: &mut Option<T>, value: Option<T>) {
    if slot.is_none() {
        *slot = value;
    }
}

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

fn read_str(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_owned())
}

fn read_u64(path: &Path) -> Option<u64> {
    read_str(path)?.parse().ok()
}

fn vendor_label(hex: &str) -> &'static str {
    match hex {
        "0x1002" => "AMD",
        "0x10de" => "NVIDIA",
        "0x8086" => "Intel",
        _ => "GPU",
    }
}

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

fn find_hwmon(dev_dir: &Path) -> Option<std::path::PathBuf> {
    fs::read_dir(dev_dir.join("hwmon"))
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.is_dir())
}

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
}
