//! Dedicated beyond-btop telemetry pages: Memory, GPU, Net & I/O, and Interactive Tasks.
use super::{
    TaskSort, TelemetryCtrl, bytes,
    charts::{Graph, graph_opts, scale_time_win},
    cols, gauge, gpu_gfx, num, pair, pct, rate, rows, section, split,
};
use crate::{
    metrics::{Device, GpuInfo, Host, Task},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

// ── 1. DEDICATED MEMORY DISPLAY ──────────────────────────────────────────────

pub(super) fn memory_page(
    buf: &mut Buffer,
    r: Rect,
    h: &Host,
    ctrl: TelemetryCtrl,
    s: &SceneState,
) {
    if r.height < 8 {
        return;
    }
    let m = h.memory;
    let head_tag = format!(
        "{} / {}  ({})",
        bytes(m.used()),
        bytes(m.total),
        pct(m.percent())
    );
    section(buf, r, "MEMORY ARCHITECTURE", &head_tag, TEAL);
    // HD GPU multi-segment memory architecture ribbon across top!
    let rib_h = if r.height >= 20 { 2 } else { 1 };
    gpu_gfx::memory_ribbon(buf, rows(r, 1, rib_h), m, s.ascii);
    draw_memory_legend(buf, row(r, 1 + rib_h), m, s.ascii);
    let body = rows(r, 3 + rib_h, r.height.saturating_sub(3 + rib_h));
    if body.height < 6 {
        return;
    }
    let top_h = ((u32::from(body.height) * 52) / 100).clamp(6, 16) as u16;
    let (chart_r, ledger_r) = split(rows(body, 0, top_h), 58);
    draw_memory_history(buf, chart_r, h, ctrl, s.ascii);
    draw_memory_ledger(buf, ledger_r, h, s.demo);
    let bot = rows(body, top_h + 1, body.height.saturating_sub(top_h + 1));
    if bot.height >= 4 {
        let (procs_r, psi_r) = if bot.width >= 92 {
            split(bot, 68)
        } else {
            (bot, Rect::default())
        };
        let mut mem_ctrl = ctrl;
        mem_ctrl.sort = TaskSort::Mem;
        draw_interactive_tasks(buf, procs_r, h, mem_ctrl, "TOP MEMORY CONSUMERS", s.ascii);
        if !psi_r.is_empty() {
            draw_psi_and_swap(buf, psi_r, h, s.ascii);
        }
    }
}

fn draw_memory_legend(buf: &mut Buffer, r: Rect, m: crate::metrics::Memory, ascii: bool) {
    let dot = if ascii { "*" } else { "■" };
    let items = [
        ("Active", m.active, MINT),
        ("Anon", m.anon, TEAL),
        ("Cache", m.cached, Color::Rgb(92, 178, 232)),
        ("Shmem", m.shmem, AMBER),
        ("Slab", m.slab, CORAL),
        ("Free", m.free, MUTED),
    ];
    let mut x = 0u16;
    for (lbl, val, col) in items {
        let seg = format!("{dot} {lbl} {}  ", bytes(val));
        let w = seg.chars().count() as u16;
        if x + w > r.width {
            break;
        }
        write(buf, cols(r, x, 2), dot, bold(col));
        write(buf, cols(r, x + 2, w - 2), &seg[dot.len() + 1..], fg(TEXT));
        x += w;
    }
}

fn draw_memory_history(buf: &mut Buffer, r: Rect, h: &Host, ctrl: TelemetryCtrl, ascii: bool) {
    section(
        buf,
        r,
        "MEMORY & PAGE CACHE HISTORY",
        &format!("{}s  RAM + CACHE", ctrl.window_secs),
        MINT,
    );
    let plot_h = r.height.saturating_sub(2);
    graph_opts(
        buf,
        rows(r, 1, plot_h),
        h,
        Graph::Memory,
        f64::from(ctrl.window_secs),
        false,
        ascii,
    );
    if r.height >= 3 {
        scale_time_win(buf, row(r, r.height - 1), ctrl.window_secs, ascii);
    }
}

fn memory_ledger_source(demo: bool) -> &'static str {
    // Demo (and every Linux build) keeps the fixture label. Live platforms use native APIs.
    if cfg!(target_os = "linux") || demo {
        "/proc/meminfo"
    } else if cfg!(target_os = "windows") {
        "GlobalMemoryStatusEx"
    } else {
        "mach vm_stat"
    }
}

fn draw_memory_ledger(buf: &mut Buffer, r: Rect, h: &Host, demo: bool) {
    let m = h.memory;
    section(
        buf,
        r,
        "KERNEL MEMORY LEDGER",
        memory_ledger_source(demo),
        TEAL,
    );
    let entries: [(&str, String, Color); 10] = [
        ("Available", bytes(m.available), MINT),
        ("Active", bytes(m.active), TEXT),
        ("Inactive", bytes(m.inactive), TEXT),
        ("AnonPages", bytes(m.anon), TEAL),
        ("Page Cache", bytes(m.cached), Color::Rgb(92, 178, 232)),
        ("Shmem / tmpfs", bytes(m.shmem), AMBER),
        (
            "Slab (Recl.)",
            format!("{} ({})", bytes(m.slab), bytes(m.reclaimable)),
            CORAL,
        ),
        (
            "Dirty / WB",
            format!("{} / {}", bytes(m.dirty), bytes(m.writeback)),
            AMBER,
        ),
        ("PageTables", bytes(m.page_tables), MUTED),
        (
            "Zswap / Swap",
            format!("{} / {}", bytes(m.zswapped), bytes(m.swap_used())),
            TEAL,
        ),
    ];
    for (idx, (k, v, col)) in entries.iter().enumerate() {
        let y = 1 + idx as u16;
        if y >= r.height {
            break;
        }
        pair(buf, row(r, y), k, v, *col);
    }
}

fn draw_psi_and_swap(buf: &mut Buffer, r: Rect, h: &Host, ascii: bool) {
    section(buf, r, "PRESSURE STALL (PSI)", "some / full", AMBER);
    for (i, name) in ["CPU", "Memory", "I/O"].into_iter().enumerate() {
        let y = 1 + i as u16;
        if y >= r.height {
            break;
        }
        let line = row(r, y);
        let some = h.pressure[i];
        let full = h.pressure_full[i];
        let txt = format!("{} / {}", pct(some), pct(full));
        pair(buf, line, name, &txt, TEXT);
        let gw = line.width.saturating_sub(24);
        if gw >= 4 {
            gauge(
                buf,
                cols(line, 8, gw),
                some.map(|v| v / 100.0),
                AMBER,
                ascii,
            );
        }
    }
    if r.height >= 7 {
        let sw_r = rows(r, 5, r.height.saturating_sub(5));
        let m = h.memory;
        let sw_tag = match m.swap_total {
            Some(0) => "DISABLED".into(),
            Some(tot) => format!("{} / {}", bytes(m.swap_used()), bytes(Some(tot))),
            None => "—".into(),
        };
        section(buf, sw_r, "SWAP & ZSWAP", &sw_tag, TEAL);
        if sw_r.height >= 2 {
            gauge(
                buf,
                row(sw_r, 1),
                m.swap_percent().map(|p| p / 100.0),
                AMBER,
                ascii,
            );
        }
        if sw_r.height >= 3 {
            pair(buf, row(sw_r, 2), "Buffers", &bytes(m.buffers), TEXT);
        }
    }
}

// ── 2. DEDICATED MULTI-GPU DISPLAY ───────────────────────────────────────────

pub(super) fn gpu_page(buf: &mut Buffer, r: Rect, h: &Host, ctrl: TelemetryCtrl, s: &SceneState) {
    if r.height < 6 {
        return;
    }
    if h.gpus.is_empty() {
        draw_empty_gpu(buf, r);
        return;
    }
    let idx = ctrl.gpu_idx % h.gpus.len();
    let gpu = &h.gpus[idx];
    let head = format!(
        "GPU {}/{}  {}  [{} {}]",
        idx + 1,
        h.gpus.len(),
        gpu.name,
        gpu.driver,
        gpu.pci_slot
    );
    section(buf, r, &head, "V Switch GPU   +/- Zoom", MINT);
    let body = rows(r, 1, r.height.saturating_sub(1));
    let top_h = ((u32::from(body.height) * 52) / 100).clamp(8, 18) as u16;
    let top_area = rows(body, 0, top_h);
    let (gauges_r, specs_r) = if top_area.width >= 90 {
        split(top_area, 60)
    } else {
        (top_area, Rect::default())
    };
    draw_gpu_dials(buf, gauges_r, gpu, s.ascii);
    if !specs_r.is_empty() {
        draw_gpu_specs(buf, specs_r, h, idx, s.ascii);
    }
    let bot = rows(body, top_h + 1, body.height.saturating_sub(top_h + 1));
    if bot.height >= 5 {
        let (load_r, therm_r) = split(bot, 55);
        draw_gpu_chart(
            buf,
            load_r,
            h,
            Graph::GpuLoad(idx),
            "GPU COMPUTE & VRAM %",
            "LOAD (MINT) · VRAM (CYAN)",
            ctrl,
            s.ascii,
        );
        draw_gpu_chart(
            buf,
            therm_r,
            h,
            Graph::GpuTherm(idx),
            "GPU THERMAL & POWER",
            "TEMP °C (AMBER) · WATTS (CORAL)",
            ctrl,
            s.ascii,
        );
    }
}

fn empty_gpu_detail() -> &'static str {
    if cfg!(target_os = "macos") {
        "No IOAccelerator GPU telemetry sensors available on this host."
    } else if cfg!(target_os = "windows") {
        "No NVIDIA or Windows display telemetry sensors available on this host."
    } else {
        "No /sys/class/drm/card* hardware telemetry sensors available on this host."
    }
}

fn draw_empty_gpu(buf: &mut Buffer, r: Rect) {
    let badge = if cfg!(target_os = "linux") {
        "NO DRM GPU DETECTED"
    } else {
        "NO GPU DETECTED"
    };
    section(buf, r, "GPU TELEMETRY", badge, AMBER);
    write(buf, row(r, 2), empty_gpu_detail(), fg(MUTED));
}

fn meter_color(value: Option<f64>, high: f64, warn: f64, normal: Color) -> Color {
    match value {
        Some(v) if v >= high => CORAL,
        Some(v) if v >= warn => AMBER,
        Some(_) => normal,
        None => MUTED,
    }
}

fn draw_gpu_dials(buf: &mut Buffer, r: Rect, gpu: &GpuInfo, ascii: bool) {
    let (d0, d1) = split(r, 50);
    let busy = gpu.busy_pct;
    let busy_col = meter_color(busy, 85.0, 65.0, MINT);
    let busy_text = busy.map_or_else(|| "—".into(), |v| format!("{v:.0}%"));
    let sclk = gpu
        .sclk_mhz
        .map_or_else(|| "—".into(), |m| format!("{m:.0} MHz"));
    gpu_gfx::radial_gauge(
        buf,
        d0,
        "COMPUTE",
        busy.unwrap_or(0.0) / 100.0,
        &busy_text,
        &sclk,
        busy_col,
        ascii,
    );
    let vp = gpu.vram_pct();
    let vcol = meter_color(vp, 88.0, 70.0, TEAL);
    let vp_text = vp.map_or_else(|| "—".into(), |v| format!("{v:.0}%"));
    let vsub = format!("{}/{}", bytes(gpu.vram_used), bytes(gpu.vram_total));
    gpu_gfx::radial_gauge(
        buf,
        d1,
        "VRAM",
        vp.unwrap_or(0.0) / 100.0,
        &vp_text,
        &vsub,
        vcol,
        ascii,
    );
}

fn fmt_mhz(v: Option<f64>) -> String {
    v.map_or_else(|| "—".into(), |m| format!("{m:.0} MHz"))
}

fn fmt_temp(v: Option<f64>, deg: &str) -> String {
    v.map_or_else(|| "—".into(), |c| format!("{c:.1}{deg}"))
}

fn fmt_gpu_pwr(gpu: &GpuInfo) -> String {
    match (gpu.power_w, gpu.power_cap_w) {
        (Some(w), Some(c)) => format!("{w:.1}W / {c:.0}W"),
        (Some(w), None) => format!("{w:.1}W"),
        _ => "—".into(),
    }
}

fn fmt_gpu_fan(gpu: &GpuInfo) -> String {
    match (gpu.fan_rpm, gpu.fan_pct) {
        (Some(0), _) => "0 RPM · Passive".into(),
        (Some(rpm), Some(p)) => format!("{rpm} RPM ({p:.0}%)"),
        (Some(rpm), None) => format!("{rpm} RPM"),
        (None, Some(p)) => format!("{p:.0}% · RPM —"),
        (None, None) => "— (no sensor)".into(),
    }
}

fn draw_gpu_specs(buf: &mut Buffer, r: Rect, h: &Host, active: usize, ascii: bool) {
    let gpu = &h.gpus[active];
    section(buf, r, "HARDWARE SENSORS", &gpu.card, TEAL);
    let deg = if ascii { "C" } else { "°C" };
    let rows_data: [(&str, String, Color); 8] = [
        ("Core Clock", fmt_mhz(gpu.sclk_mhz), MINT),
        ("Mem Clock", fmt_mhz(gpu.mclk_mhz), TEAL),
        (
            "VRAM Used",
            format!("{} / {}", bytes(gpu.vram_used), bytes(gpu.vram_total)),
            TEXT,
        ),
        (
            "Shared GTT",
            format!("{} / {}", bytes(gpu.gtt_used), bytes(gpu.gtt_total)),
            MUTED,
        ),
        ("Edge Temp", fmt_temp(gpu.temp_edge_c, deg), AMBER),
        ("Hotspot", fmt_temp(gpu.temp_hotspot_c, deg), CORAL),
        ("Power Draw", fmt_gpu_pwr(gpu), AMBER),
        ("Cooling Fan", fmt_gpu_fan(gpu), TEAL),
    ];
    for (i, (k, v, col)) in rows_data.iter().enumerate() {
        if 1 + i as u16 >= r.height {
            break;
        }
        pair(buf, row(r, 1 + i as u16), k, v, *col);
    }
    if r.height >= 11
        && let (Some(w), Some(cap)) = (gpu.power_w, gpu.power_cap_w)
        && cap > 0.0
    {
        write(buf, row(r, 9), "TDP HEADROOM", fg(MUTED));
        gauge(buf, row(r, 10), Some(w / cap), AMBER, ascii);
    }
    if h.gpus.len() > 1 && r.height >= 14 {
        draw_gpu_roster(buf, rows(r, 12, r.height - 12), h, active, deg, ascii);
    }
}

fn roster_metric(value: Option<f64>, unit: &str) -> String {
    value.map_or_else(|| "  —".into(), |v| format!("{v:>3.0}{unit}"))
}

fn draw_gpu_roster(buf: &mut Buffer, r: Rect, h: &Host, active: usize, deg: &str, ascii: bool) {
    section(
        buf,
        r,
        "GPU ROSTER",
        &format!("{} detected", h.gpus.len()),
        MINT,
    );
    for (i, g) in h
        .gpus
        .iter()
        .take(r.height.saturating_sub(1) as usize)
        .enumerate()
    {
        let line = row(r, 1 + i as u16);
        let mark = if i == active {
            if ascii { ">" } else { "▸" }
        } else {
            " "
        };
        let style = if i == active { bold(MINT) } else { fg(MUTED) };
        let stat = format!(
            "{}  {}  {}",
            roster_metric(g.busy_pct, "%"),
            roster_metric(g.temp_edge_c.or(g.temp_hotspot_c), deg),
            roster_metric(g.power_w, "W"),
        );
        let name_w = line.width.saturating_sub(stat.chars().count() as u16 + 2);
        theme::ellipsize(
            buf,
            cols(line, 0, name_w),
            &format!("{mark} G{i} {}", g.name),
            style,
        );
        right(
            buf,
            line,
            &stat,
            if i == active { fg(TEXT) } else { fg(MUTED) },
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_gpu_chart(
    buf: &mut Buffer,
    r: Rect,
    h: &Host,
    kind: Graph,
    title: &str,
    sub: &str,
    ctrl: TelemetryCtrl,
    ascii: bool,
) {
    section(buf, r, title, sub, TEAL);
    let plot_h = r.height.saturating_sub(2);
    graph_opts(
        buf,
        rows(r, 1, plot_h),
        h,
        kind,
        f64::from(ctrl.window_secs),
        false,
        ascii,
    );
    if r.height >= 3 {
        scale_time_win(buf, row(r, r.height - 1), ctrl.window_secs, ascii);
    }
}

// ── 3. UPGRADED NET & I/O PAGE ───────────────────────────────────────────────

pub(super) fn io_page(buf: &mut Buffer, r: Rect, h: &Host, ctrl: TelemetryCtrl, s: &SceneState) {
    let (left, right_area) = split(r, 52);
    let chart_h = ((u32::from(r.height) * 50) / 100).clamp(7, 20) as u16;
    draw_upgraded_io_chart(
        buf,
        rows(left, 0, chart_h),
        h,
        Graph::Network,
        ctrl,
        s.ascii,
    );
    draw_net_interfaces(
        buf,
        rows(left, chart_h + 1, left.height.saturating_sub(chart_h + 1)),
        h,
        s.ascii,
    );

    draw_upgraded_io_chart(
        buf,
        rows(right_area, 0, chart_h),
        h,
        Graph::Disk,
        ctrl,
        s.ascii,
    );
    let lower = rows(
        right_area,
        chart_h + 1,
        right_area.height.saturating_sub(chart_h + 1),
    );
    let mnt_h = (h.hardware.mounts.len().min(4) as u16 + 1).min(lower.height / 2);
    draw_block_devices(
        buf,
        rows(lower, 0, lower.height.saturating_sub(mnt_h)),
        h,
        s.ascii,
    );
    if mnt_h >= 2 {
        draw_mounts(
            buf,
            rows(lower, lower.height.saturating_sub(mnt_h), mnt_h),
            h,
            s.ascii,
        );
    }
}

pub(super) fn draw_upgraded_io_chart(
    buf: &mut Buffer,
    r: Rect,
    h: &Host,
    kind: Graph,
    ctrl: TelemetryCtrl,
    ascii: bool,
) {
    if r.is_empty() {
        return;
    }
    let is_net = matches!(kind, Graph::Network);
    let name = if is_net {
        "NETWORK STREAM"
    } else {
        "DISK I/O STREAM"
    };
    let (up, dn) = if is_net {
        ("RX", "TX")
    } else {
        ("READ", "WRITE")
    };
    let tr = h.latest().map_or_else(
        Default::default,
        |p| {
            if is_net { p.network } else { p.disk }
        },
    );
    let mode_tag = if ctrl.net_log_scale { "LOG" } else { "LIN" };
    let sign = if ascii { "+/-" } else { "±" };
    let tag = format!(
        "{sign}{}  {}  {}s",
        rate(Some(kind.limit(h))),
        mode_tag,
        ctrl.window_secs
    );
    section(buf, r, name, &tag, if is_net { TEAL } else { AMBER });
    let pk = rate(kind.peak(h));
    let left_s = format!(" {up} {}", rate(tr.incoming));
    let right_s = format!("{dn} {}   PK {pk} ", rate(tr.outgoing));
    write(buf, row(r, 1), &left_s, bold(MINT));
    if left_s.len() + right_s.len() + 2 <= usize::from(r.width) {
        right(buf, row(r, 1), &right_s, fg(AMBER));
    }
    let axis = u16::from(r.height >= 6);
    let plot_h = r.height.saturating_sub(2 + axis);
    graph_opts(
        buf,
        rows(r, 2, plot_h),
        h,
        kind,
        f64::from(ctrl.window_secs),
        ctrl.net_log_scale,
        ascii,
    );
    if axis > 0 {
        scale_time_win(buf, row(r, r.height - 1), ctrl.window_secs, ascii);
    }
}

fn draw_net_interfaces(buf: &mut Buffer, r: Rect, h: &Host, ascii: bool) {
    if r.height < 2 {
        return;
    }
    let Some(devs) = h.interfaces.as_deref() else {
        section(buf, r, "NETWORK INTERFACES", "UNAVAILABLE", TEAL);
        return;
    };
    section(
        buf,
        r,
        "NETWORK INTERFACES",
        &format!("{} active  (V Log/Lin)", devs.len()),
        TEAL,
    );
    let head = row(r, 1);
    write(
        buf,
        head,
        "IFACE      ST  LINK     RX/s       TX/s",
        fg(MUTED),
    );
    if r.width >= 58 {
        right(buf, head, "PKT/s      TOTAL RX/TX ", fg(MUTED));
    }
    let peak_io = devs
        .iter()
        .map(|d| d.rate.incoming.unwrap_or(0.0) + d.rate.outgoing.unwrap_or(0.0))
        .fold(1024.0_f64, f64::max);
    for (i, d) in devs
        .iter()
        .take(r.height.saturating_sub(2) as usize)
        .enumerate()
    {
        draw_net_row(buf, row(r, 2 + i as u16), d, peak_io, ascii);
    }
}

fn draw_net_row(buf: &mut Buffer, line: Rect, d: &Device, peak_io: f64, ascii: bool) {
    let up = d.up.unwrap_or(true);
    let st = if up { "UP" } else { "DN" };
    let spd = d.link_mbps.map_or_else(|| "—".into(), |m| format!("{m}M"));
    let rx = rate(d.rate.incoming);
    let tx = rate(d.rate.outgoing);
    write(buf, cols(line, 0, 10), &d.name, bold(TEXT));
    write(
        buf,
        cols(line, 11, 2),
        st,
        bold(if up { MINT } else { CORAL }),
    );
    write(buf, cols(line, 14, 6), &spd, fg(TEAL));
    write(buf, cols(line, 21, 11), &format!("{rx:>10}"), fg(MINT));
    write(buf, cols(line, 33, 11), &format!("{tx:>10}"), fg(AMBER));
    if line.width >= 60 {
        let pps = d.pps_in.unwrap_or(0.0) + d.pps_out.unwrap_or(0.0);
        let sep = if ascii { "/" } else { "·" };
        let tot = format!(
            "{pps:>6.0}/s  {}{sep}{} ",
            bytes(d.total_in),
            bytes(d.total_out)
        );
        let tot_w = tot.chars().count() as u16;
        let bar_w = line.width.saturating_sub(46 + tot_w + 1);
        if bar_w >= 4 {
            let frac = (d.rate.incoming.unwrap_or(0.0) + d.rate.outgoing.unwrap_or(0.0)) / peak_io;
            gauge(buf, cols(line, 45, bar_w), Some(frac), MINT, ascii);
        }
        right(buf, line, &tot, fg(MUTED));
    }
}

fn draw_block_devices(buf: &mut Buffer, r: Rect, h: &Host, ascii: bool) {
    if r.height < 2 {
        return;
    }
    let Some(devs) = h.disks.as_deref() else {
        section(buf, r, "BLOCK DEVICES", "UNAVAILABLE", AMBER);
        return;
    };
    section(
        buf,
        r,
        "BLOCK DEVICES",
        &format!("{} drives", devs.len()),
        AMBER,
    );
    write(
        buf,
        row(r, 1),
        "DRIVE    READ/s     WRITE/s     IOPS   BUSY",
        fg(MUTED),
    );
    for (i, d) in devs
        .iter()
        .take(r.height.saturating_sub(2) as usize)
        .enumerate()
    {
        let line = row(r, 2 + i as u16);
        let rd = rate(d.rate.incoming);
        let wr = rate(d.rate.outgoing);
        let iops = d.pps_in.unwrap_or(0.0) + d.pps_out.unwrap_or(0.0);
        let busy = d.busy_pct.unwrap_or(0.0);
        write(buf, cols(line, 0, 8), &d.name, bold(TEXT));
        write(buf, cols(line, 9, 10), &format!("{rd:>10}"), fg(MINT));
        write(buf, cols(line, 20, 10), &format!("{wr:>10}"), fg(AMBER));
        write(buf, cols(line, 31, 7), &format!("{iops:>6.0}"), fg(TEAL));
        let busy_col = if busy > 80.0 {
            CORAL
        } else if busy > 50.0 {
            AMBER
        } else {
            MINT
        };
        write(
            buf,
            cols(line, 39, 5),
            &format!("{busy:>3.0}%"),
            bold(busy_col),
        );
        let gw = line.width.saturating_sub(45);
        if gw >= 4 {
            gauge(buf, cols(line, 45, gw), Some(busy / 100.0), busy_col, ascii);
        }
    }
}

fn draw_mounts(buf: &mut Buffer, r: Rect, h: &Host, ascii: bool) {
    if r.is_empty() || h.hardware.mounts.is_empty() {
        return;
    }
    section(
        buf,
        r,
        "STORAGE MOUNTS",
        &format!("{} volumes", h.hardware.mounts.len()),
        TEAL,
    );
    for (i, m) in h
        .hardware
        .mounts
        .iter()
        .take(r.height.saturating_sub(1) as usize)
        .enumerate()
    {
        let line = row(r, 1 + i as u16);
        let frac = if m.fs.total > 0 {
            m.fs.used as f64 / m.fs.total as f64
        } else {
            0.0
        };
        let col = if frac > 0.88 {
            CORAL
        } else if frac > 0.72 {
            AMBER
        } else {
            TEAL
        };
        theme::ellipsize(buf, cols(line, 0, 10), &m.mount, bold(TEXT));
        let summary = format!(
            "{} / {} ({:.0}%)",
            bytes(Some(m.fs.used)),
            bytes(Some(m.fs.total)),
            frac * 100.0
        );
        let sw = summary.len() as u16;
        let gw = line.width.saturating_sub(12 + sw + 2);
        if gw >= 4 {
            gauge(buf, cols(line, 11, gw), Some(frac), col, ascii);
        }
        right(buf, line, &summary, fg(col));
    }
}

// ── 4. INTERACTIVE PROCESS MANAGER (TASKS PAGE) ──────────────────────────────

pub(super) fn tasks_page(buf: &mut Buffer, r: Rect, h: &Host, ctrl: TelemetryCtrl, s: &SceneState) {
    if r.height < 5 {
        return;
    }
    let insp_h: u16 = if r.height >= 12 { 4 } else { 0 };
    let list_r = rows(r, 0, r.height.saturating_sub(insp_h));
    let selected = draw_interactive_tasks(buf, list_r, h, ctrl, "PROCESS CONTROL", s.ascii);
    if insp_h > 0 {
        draw_task_inspector(
            buf,
            rows(r, list_r.height, insp_h),
            selected.as_ref(),
            h,
            s.ascii,
        );
    }
}

pub(super) fn draw_interactive_tasks(
    buf: &mut Buffer,
    r: Rect,
    h: &Host,
    ctrl: TelemetryCtrl,
    title: &str,
    ascii: bool,
) -> Option<Task> {
    if r.height < 2 {
        return None;
    }
    let dir = if ctrl.sort_asc { "ASC" } else { "DESC" };
    let tag = format!(
        "SORT {} {dir}   V Sort  T Flip  ↑/↓ Select",
        ctrl.sort.label()
    );
    section(buf, r, title, &tag, MINT);
    let mut sorted = h.tasks.clone();
    sort_tasks(&mut sorted, ctrl.sort, ctrl.sort_asc);
    let head = row(r, 1);
    theme::fill(buf, head, BAR);
    write(buf, head, "  PID    ST THR  COMMAND", fg(MUTED).bg(BAR));
    right(buf, head, "CPU %   MEM %      RSS ", fg(MUTED).bg(BAR));
    if sorted.is_empty() {
        write(buf, row(r, 2), "Awaiting process sample", fg(MUTED));
        return None;
    }
    let sel = ctrl.selected_row.min(sorted.len().saturating_sub(1));
    let avail = r.height.saturating_sub(2) as usize;
    let start = if sel >= avail && avail > 0 {
        sel + 1 - avail
    } else {
        0
    };
    let ram_tot = h.memory.total.unwrap_or(1).max(1) as f64;
    let ceiling = sorted
        .iter()
        .filter_map(|t| t.cpu)
        .fold(100.0_f64, f64::max);
    for (off, task) in sorted.iter().skip(start).take(avail).enumerate() {
        let is_sel = start + off == sel;
        draw_task_line(
            buf,
            row(r, 2 + off as u16),
            task,
            is_sel,
            ram_tot,
            ceiling,
            ascii,
        );
    }
    sorted.get(sel).cloned()
}

fn sort_tasks(tasks: &mut [Task], by: TaskSort, asc: bool) {
    tasks.sort_unstable_by(|a, b| {
        let ord = match by {
            TaskSort::Cpu => b
                .cpu
                .unwrap_or(-1.0)
                .total_cmp(&a.cpu.unwrap_or(-1.0))
                .then_with(|| b.rss.cmp(&a.rss)),
            TaskSort::Mem => b.rss.cmp(&a.rss).then_with(|| a.pid.cmp(&b.pid)),
            TaskSort::Pid => a.pid.cmp(&b.pid),
            TaskSort::Threads => b.threads.cmp(&a.threads).then_with(|| a.pid.cmp(&b.pid)),
            TaskSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        };
        if asc { ord.reverse() } else { ord }
    });
}

fn task_state_color(st: char) -> Color {
    match st {
        'R' => MINT,
        'D' => CORAL,
        'Z' => AMBER,
        _ => MUTED,
    }
}

fn pick_style(
    selected: bool,
    sel: ratatui::style::Style,
    normal: ratatui::style::Style,
) -> ratatui::style::Style {
    if selected { sel } else { normal }
}

fn draw_task_line(
    buf: &mut Buffer,
    line: Rect,
    t: &Task,
    selected: bool,
    ram_tot: f64,
    ceiling: f64,
    ascii: bool,
) {
    let base = if selected {
        theme::selected()
    } else {
        fg(TEXT)
    };
    buf.set_style(line, base);
    let mark = if selected {
        if ascii { ">" } else { "▸" }
    } else {
        " "
    };
    write(
        buf,
        cols(line, 0, 8),
        &format!("{mark}{:>6}", t.pid),
        pick_style(selected, base, fg(MUTED)),
    );
    write(
        buf,
        cols(line, 9, 2),
        &t.state.to_string(),
        pick_style(selected, base, bold(task_state_color(t.state))),
    );
    write(
        buf,
        cols(line, 12, 3),
        &format!("{:>3}", t.threads.max(1)),
        pick_style(selected, base, fg(TEAL)),
    );
    let bar_w: u16 = if line.width >= 68 { 12 } else { 0 };
    let name_w = line.width.saturating_sub(43 + bar_w);
    theme::ellipsize(buf, cols(line, 17, name_w), &t.name, base);
    if bar_w > 0 {
        let bar_r = cols(line, 17 + name_w + 1, bar_w - 1);
        gauge(buf, bar_r, t.cpu.map(|c| c / ceiling), TEAL, ascii);
        if selected {
            buf.set_style(bar_r, base);
        }
    }
    let cpu_s = t
        .cpu
        .map_or_else(|| "     —".into(), |v| format!("{v:>5.1}%"));
    let mem_p = t.rss.map_or(0.0, |r| 100.0 * r as f64 / ram_tot);
    let tail = format!(" {cpu_s}  {mem_p:>4.1}% {:>9} ", bytes(t.rss));
    right(buf, line, &tail, pick_style(selected, base, fg(MINT)));
}

fn draw_task_inspector(buf: &mut Buffer, r: Rect, task: Option<&Task>, h: &Host, _ascii: bool) {
    if r.height < 2 {
        return;
    }
    let Some(t) = task else {
        section(buf, r, "PROCESS INSPECTOR", "NO SELECTION", MUTED);
        return;
    };
    let hdr = format!(
        "PID {}  PPID {}  STATE {}  THREADS {}",
        t.pid, t.ppid, t.state, t.threads
    );
    section(buf, r, "SELECTED PROCESS", &hdr, AMBER);
    let cmd = if t.cmdline.is_empty() {
        &t.name
    } else {
        &t.cmdline
    };
    theme::ellipsize(buf, row(r, 1), &format!(" CMD  {cmd}"), fg(TEXT));
    if r.height >= 3 {
        let tot = h.memory.total.unwrap_or(1).max(1) as f64;
        let mp = t.rss.map_or(0.0, |v| 100.0 * v as f64 / tot);
        let detail = format!(
            " CPU {}   RSS {} ({mp:.2}% of host)   Host procs {} ({} runnable, {} blocked)",
            pct(t.cpu),
            bytes(t.rss),
            num(h.processes),
            num(h.runnable),
            num(h.blocked),
        );
        theme::ellipsize(buf, row(r, 2), &detail, fg(MUTED));
    }
    if r.height >= 4 {
        let rate_str = format!(
            " Interrupts {}   Context switches {}",
            fmt_count_rate(h.interrupts),
            fmt_count_rate(h.switches),
        );
        theme::ellipsize(buf, row(r, 3), &rate_str, fg(TEAL));
    }
}

fn fmt_count_rate(v: Option<f64>) -> String {
    let Some(n) = v else {
        return "—".into();
    };
    if n >= 1_000_000.0 {
        format!("{:.2}M/s", n / 1_000_000.0)
    } else if n >= 1_000.0 {
        format!("{:.1}k/s", n / 1_000.0)
    } else {
        format!("{n:.0}/s")
    }
}
