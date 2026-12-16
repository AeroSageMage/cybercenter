//! Responsive beyond-btop host telemetry with 6 dedicated views:
//! Overview, Cores, Memory, GPU, Net & I/O, and interactive Tasks.
mod charts;
mod gpu_gfx;
mod pages;
use crate::keymap::WidgetOp;
use crate::{
    metrics::{Device, Host, Traffic},
    scenes::SceneState,
    theme::{
        self, AMBER, BAR, BASE, CORAL, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write,
    },
};
use charts::{Graph, graph, graph_opts, scale_time_win};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Page {
    #[default]
    Overview,
    Cpu,
    Memory,
    Gpu,
    Io,
    Tasks,
}
impl Page {
    pub const ALL: [Self; 6] = [
        Self::Overview,
        Self::Cpu,
        Self::Memory,
        Self::Gpu,
        Self::Io,
        Self::Tasks,
    ];
    pub(crate) fn step(self, next: bool) -> Self {
        let n = Self::ALL.len();
        Self::ALL[(self as usize + if next { 1 } else { n - 1 }) % n]
    }
    pub(crate) fn from_index(index: u8) -> Self {
        Self::ALL[(index as usize) % Self::ALL.len()]
    }
    pub const fn label(self) -> &'static str {
        const LABELS: [&str; 6] = ["Overview", "Cores", "Memory", "GPU", "Net & I/O", "Tasks"];
        LABELS[self as usize]
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TaskSort {
    #[default]
    Cpu,
    Mem,
    Pid,
    Threads,
    Name,
}
impl TaskSort {
    pub const fn next(self) -> Self {
        match self {
            Self::Cpu => Self::Mem,
            Self::Mem => Self::Pid,
            Self::Pid => Self::Threads,
            Self::Threads => Self::Name,
            Self::Name => Self::Cpu,
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Mem => "MEM",
            Self::Pid => "PID",
            Self::Threads => "THR",
            Self::Name => "NAME",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TelemetryCtrl {
    pub sort: TaskSort,
    pub sort_asc: bool,
    pub selected_row: usize,
    pub gpu_idx: usize,
    pub window_secs: u16,
    pub core_style: u8,
    pub net_log_scale: bool,
}
impl Default for TelemetryCtrl {
    fn default() -> Self {
        Self {
            sort: TaskSort::Cpu,
            sort_asc: false,
            selected_row: 0,
            gpu_idx: 0,
            window_secs: 60,
            core_style: 0,
            net_log_scale: false,
        }
    }
}
impl TelemetryCtrl {
    pub(crate) fn action(&mut self, page: Page, op: WidgetOp) {
        match op {
            WidgetOp::Item(delta) if delta >= 0 => {
                self.selected_row = self.selected_row.saturating_add(1).min(63);
            }
            WidgetOp::Item(_) => self.selected_row = self.selected_row.saturating_sub(1),
            WidgetOp::Zoom(delta) if delta >= 0 => {
                self.window_secs = match self.window_secs {
                    60 => 30,
                    _ => 15,
                };
            }
            WidgetOp::Zoom(_) => {
                self.window_secs = match self.window_secs {
                    15 => 30,
                    _ => 60,
                };
            }
            WidgetOp::View => match page {
                Page::Tasks | Page::Memory => self.sort = self.sort.next(),
                Page::Gpu => self.gpu_idx = self.gpu_idx.wrapping_add(1),
                Page::Cpu => self.core_style = (self.core_style + 1) % 3,
                Page::Io | Page::Overview => self.net_log_scale = !self.net_log_scale,
            },
            WidgetOp::Tour => match page {
                Page::Tasks | Page::Memory => self.sort_asc = !self.sort_asc,
                Page::Cpu | Page::Overview => self.core_style = (self.core_style + 1) % 3,
                Page::Gpu | Page::Io => {
                    self.window_secs = 60;
                    self.selected_row = 0;
                }
            },
            _ => {}
        }
    }
}

pub(crate) fn tab_rects(area: Rect) -> [(Rect, u8); 6] {
    let r = theme::inset(area, u16::from(area.width >= 14), 0);
    let visible = r.width >= 42 && r.height >= 12;
    let mut x = 0u16;
    let mut out = [(Rect::default(), 0); 6];
    for (idx, page) in Page::ALL.into_iter().enumerate() {
        let w = page.label().len() as u16 + 2;
        if visible && x + w <= r.width {
            out[idx] = (cols(row(r, 0), x, w), idx as u8);
        }
        x = x.saturating_add(w + 1);
    }
    out
}
fn rows(r: Rect, start: u16, h: u16) -> Rect {
    let y = start.min(r.height);
    Rect::new(r.x, r.y + y, r.width, h.min(r.height - y))
}
fn cols(r: Rect, start: u16, w: u16) -> Rect {
    let x = start.min(r.width);
    Rect::new(r.x + x, r.y, w.min(r.width - x), r.height)
}
fn split(r: Rect, percent: u16) -> (Rect, Rect) {
    let w = r.width.saturating_sub(2);
    let left = (u32::from(w) * u32::from(percent) / 100) as u16;
    (cols(r, 0, left), cols(r, left + 2, w - left))
}
fn section(buf: &mut Buffer, r: Rect, name: &str, detail: &str, ink: Color) {
    let line = row(r, 0);
    theme::fill(buf, line, BAR);
    let detail_w = detail.len() as u16;
    if name.len() + detail.len() + 3 <= r.width as usize {
        right(
            buf,
            cols(line, r.width - detail_w, detail_w),
            detail,
            fg(TEXT).bg(BAR),
        );
    }
    theme::ellipsize(buf, line, name, bold(ink).bg(BAR));
}
fn pair(buf: &mut Buffer, r: Rect, label: &str, value: &str, ink: Color) {
    let w = r.width.saturating_sub(value.chars().count() as u16 + 1);
    theme::ellipsize(buf, cols(r, 0, w), label, fg(MUTED));
    right(buf, r, value, fg(ink));
}
fn amount(v: f64, rate: bool) -> String {
    let unit = if rate {
        ["B/s", "KiB/s", "MiB/s", "GiB/s", "TiB/s"]
    } else {
        ["B", "KiB", "MiB", "GiB", "TiB"]
    };
    let mut n = v;
    let mut k = 0;
    while n >= 1024. && k < 4 {
        n /= 1024.;
        k += 1;
    }
    if k > 0 && n < 100. {
        format!("{n:.1} {}", unit[k])
    } else {
        format!("{n:.0} {}", unit[k])
    }
}
fn bytes(v: Option<u64>) -> String {
    v.map_or_else(|| "—".into(), |n| amount(n as f64, false))
}
fn rate(v: Option<f64>) -> String {
    v.map_or_else(|| "—".into(), |n| amount(n, true))
}
fn pct(v: Option<f64>) -> String {
    v.map_or_else(|| "—".into(), |n| format!("{n:.1}%"))
}
fn num<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map_or_else(|| "—".into(), |n| n.to_string())
}
fn uptime(secs: u64) -> String {
    let d = secs / 86400;
    let h = secs / 3600 % 24;
    let m = secs / 60 % 60;
    if d > 0 {
        format!("{d}d {h:02}h")
    } else {
        format!("{h}h {m:02}m")
    }
}
fn gauge(buf: &mut Buffer, r: Rect, ratio: Option<f64>, ink: Color, ascii: bool) {
    let Some(f) = ratio else {
        return;
    };
    if r.is_empty() {
        return;
    }
    let filled = (f.clamp(0., 1.) * f64::from(r.width)).round() as u16;
    for i in 0..r.width {
        let (ch, color) = if i < filled {
            (if ascii { '#' } else { '▰' }, ink)
        } else {
            (if ascii { '-' } else { '·' }, EDGE)
        };
        buf[(r.x + i, r.y)].set_char(ch).set_fg(color);
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, state: &SceneState, h: &Host) {
    if r.is_empty() {
        return;
    }
    let r = theme::inset(r, u16::from(r.width >= 14), 0);
    let page = state.telemetry_page;
    let ctrl = state.telemetry_ctrl;
    if r.width < 42 && r.width >= 18 && r.height >= 18 {
        portrait(buf, r, h, page, ctrl, state);
        return;
    }
    if r.height < 12 || r.width < 42 {
        compact(buf, r, h, page, ctrl, state);
        return;
    }
    tabs(buf, row(r, 0), page, state.ascii);
    identity(buf, row(r, 1), h);
    let body = rows(r, 2, r.height);
    match page {
        Page::Overview => overview(buf, body, h, ctrl, state),
        Page::Cpu => cpu_page(buf, body, h, ctrl, state),
        Page::Memory => pages::memory_page(buf, body, h, ctrl, state),
        Page::Gpu => pages::gpu_page(buf, body, h, ctrl, state),
        Page::Io => pages::io_page(buf, body, h, ctrl, state),
        Page::Tasks => pages::tasks_page(buf, body, h, ctrl, state),
    }
}
fn tabs(buf: &mut Buffer, r: Rect, page: Page, ascii: bool) {
    let mut x = 0;
    for id in Page::ALL {
        let name = format!(" {} ", id.label());
        let w = name.len() as u16;
        if x + w > r.width {
            break;
        }
        let item = cols(r, x, w);
        let style = if page == id {
            bold(BASE).bg(MINT)
        } else {
            fg(MUTED).bg(BAR)
        };
        write(buf, item, &name, style);
        x += w + 1;
    }
    if r.width.saturating_sub(x) >= 14 {
        right(
            buf,
            r,
            if ascii {
                "A/D Page  V/T"
            } else {
                "A/D Page · V/T"
            },
            fg(MUTED),
        );
    }
}
fn identity(buf: &mut Buffer, r: Rect, h: &Host) {
    let mut tags = Vec::new();
    if r.width >= 90 {
        if let Some(t) = h.hardware.cpu_celsius {
            tags.push(format!("CPU {t:.0}°C"));
        }
        if let Some(ghz) = h.hardware.clock_ghz {
            tags.push(format!("Policy 0  {ghz:.2} GHz"));
        }
    }
    if let Some(v) = h.uptime {
        tags.push(format!("Up {}", uptime(v)));
    }
    let details = tags.join("    ");
    let w = r.width.saturating_sub(details.chars().count() as u16 + 1);
    let host = &h.identity.hostname;
    let name = if w >= 45 && !h.identity.kernel.is_empty() {
        format!("{host}   Linux {}", h.identity.kernel)
    } else {
        host.clone()
    };
    theme::ellipsize(buf, cols(r, 0, w), &name, fg(TEAL));
    right(buf, r, &details, fg(MUTED));
}
fn overview(buf: &mut Buffer, r: Rect, h: &Host, ctrl: TelemetryCtrl, s: &SceneState) {
    let status = u16::from(r.height >= 12);
    let area = rows(r, 0, r.height - status);
    let top = (u32::from(area.height) * 58 / 100) as u16;
    let (cpu, ram) = split(rows(area, 0, top), 59);
    let show_cores = cpu.height >= 13 && cpu.width >= 44;
    if show_cores {
        let chart_h = (cpu.height * 46 / 100).max(6);
        cpu_panel(buf, rows(cpu, 0, chart_h), h, ctrl, s);
        cores_panel(
            buf,
            rows(cpu, chart_h, cpu.height.saturating_sub(chart_h)),
            h,
            ctrl,
            s,
        );
    } else {
        cpu_panel(buf, cpu, h, ctrl, s);
    }
    memory_and_gpu_overview(buf, ram, h, ctrl, s);
    let flow = rows(area, top + u16::from(area.height >= 22), area.height);
    let (network, disk) = split(flow, 50);
    pages::draw_upgraded_io_chart(buf, network, h, Graph::Network, ctrl, s.ascii);
    pages::draw_upgraded_io_chart(buf, disk, h, Graph::Disk, ctrl, s.ascii);
    if status == 1 {
        scheduler(buf, row(r, r.height - 1), h);
    }
}
fn memory_and_gpu_overview(
    buf: &mut Buffer,
    r: Rect,
    h: &Host,
    ctrl: TelemetryCtrl,
    s: &SceneState,
) {
    if !h.gpus.is_empty() && r.height >= 16 {
        let gpu_h = 6u16;
        memory_panel(buf, rows(r, 0, r.height - gpu_h - 1), h, ctrl, s);
        gpu_overview_card(buf, rows(r, r.height - gpu_h, gpu_h), h, s.ascii);
    } else {
        memory_panel(buf, r, h, ctrl, s);
    }
}
fn gpu_overview_card(buf: &mut Buffer, r: Rect, h: &Host, ascii: bool) {
    let Some(g) = h.gpus.first() else {
        return;
    };
    let deg = if ascii { "C" } else { "°C" };
    let tag = g
        .temp_edge_c
        .map_or_else(|| g.card.clone(), |t| format!("{t:.0}{deg}"));
    section(buf, r, &format!("GPU 0  {}", g.name), &tag, MINT);
    let busy = g.busy_pct.unwrap_or(0.0);
    let vp = g.vram_pct();
    if r.height >= 2 {
        let line = row(r, 1);
        pair(buf, line, "LOAD", &format!("{busy:.0}%"), MINT);
        gauge(
            buf,
            cols(line, 6, line.width.saturating_sub(13)),
            Some(busy / 100.0),
            MINT,
            ascii,
        );
    }
    if r.height >= 3 {
        let line = row(r, 2);
        let vs = format!("{} / {}", bytes(g.vram_used), bytes(g.vram_total));
        pair(buf, line, "VRAM", &vs, TEAL);
        let gw = line.width.saturating_sub(vs.len() as u16 + 8);
        if gw >= 4 {
            gauge(buf, cols(line, 6, gw), vp.map(|p| p / 100.0), TEAL, ascii);
        }
    }
    if r.height >= 4 {
        let clk = g
            .sclk_mhz
            .map_or_else(|| "—".into(), |m| format!("{m:.0} MHz"));
        let pwr = g.power_w.map_or_else(|| "—".into(), |w| format!("{w:.0}W"));
        pair(
            buf,
            row(r, 3),
            &format!("SCLK {clk}"),
            &format!("PWR {pwr}"),
            AMBER,
        );
    }
    if r.height >= 6 {
        graph(buf, rows(r, 4, r.height - 4), h, Graph::GpuLoad(0), ascii);
    }
}
fn cpu_panel(buf: &mut Buffer, r: Rect, h: &Host, ctrl: TelemetryCtrl, s: &SceneState) {
    if r.is_empty() {
        return;
    }
    let cpu = h.latest().and_then(|s| s.cpu);
    if r.width >= 58 && r.height >= 8 {
        processor_readout(buf, r, h, ctrl, s);
        return;
    }
    let peak = Graph::Cpu.peak(h);
    section(buf, r, "CPU UTILIZATION", &pct(cpu.map(|c| c.busy)), MINT);
    let info = row(r, 1);
    let kernel = format!("Kernel {}", pct(cpu.map(|c| c.kernel)));
    write(buf, info, &kernel, fg(charts::KERNEL));
    if r.width >= 29 {
        right(buf, info, &format!("Peak {}", pct(peak)), fg(MUTED));
    }
    let axis = u16::from(r.height >= 7);
    let area = rows(r, 2, r.height.saturating_sub(2 + axis));
    graph_opts(
        buf,
        area,
        h,
        Graph::Cpu,
        f64::from(ctrl.window_secs),
        false,
        s.ascii,
    );
    if axis > 0 {
        scale_time_win(buf, row(r, r.height - 1), ctrl.window_secs, s.ascii);
    }
}
fn processor_readout(buf: &mut Buffer, r: Rect, h: &Host, ctrl: TelemetryCtrl, s: &SceneState) {
    let sample = h.latest();
    let count = sample.map_or(0, |p| p.cores.len());
    let tag = if count == 0 {
        String::new()
    } else {
        format!("{count} logical CPUs  {}s", ctrl.window_secs)
    };
    section(buf, r, "CPU UTILIZATION", &tag, MINT);
    let body = rows(r, 1, r.height);
    let dial = cols(body, 0, 23);
    let trace = cols(body, 25, r.width);
    let cpu = sample.and_then(|p| p.cpu);
    let value = pct(cpu.map(|c| c.busy));
    if s.ascii || cpu.is_none() {
        write(buf, row(dial, 1), &value, bold(MINT));
    } else {
        digits(buf, rows(dial, 0, 3), &value);
    }
    pair(
        buf,
        row(dial, 4),
        "Kernel",
        &pct(cpu.map(|c| c.kernel)),
        charts::KERNEL,
    );
    pair(
        buf,
        row(dial, 5),
        "60s peak",
        &pct(Graph::Cpu.peak(h)),
        MINT,
    );
    pair(
        buf,
        row(dial, 6),
        "I/O wait",
        &pct(cpu.map(|c| c.wait)),
        AMBER,
    );
    graph_opts(
        buf,
        rows(trace, 0, trace.height.saturating_sub(1)),
        h,
        Graph::Cpu,
        f64::from(ctrl.window_secs),
        false,
        s.ascii,
    );
    scale_time_win(buf, row(trace, trace.height - 1), ctrl.window_secs, s.ascii);
}
fn digits(buf: &mut Buffer, r: Rect, text: &str) {
    const GLYPHS: [[u8; 5]; 12] = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 1, 1, 1],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
        [0, 0, 0, 0, 1],
        [0b11001, 0b11010, 0b00100, 0b01011, 0b10011],
    ];
    const WIDTHS: [u16; 12] = [3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 1, 5];
    let mut offset = 0;
    for ch in text.bytes() {
        let i = match ch {
            b'0'..=b'9' => (ch - b'0') as usize,
            b'.' => 10,
            b'%' => 11,
            _ => continue,
        };
        let g = GLYPHS[i];
        let w = WIDTHS[i];
        for y in 0..3.min(r.height) {
            for x in 0..w {
                if offset + x >= r.width {
                    continue;
                }
                let bit = 1 << (w - 1 - x);
                let bits = usize::from(g[y as usize * 2] & bit != 0)
                    + 2 * usize::from(g.get(y as usize * 2 + 1).is_some_and(|b| b & bit != 0));
                if bits != 0 {
                    buf[(r.x + offset + x, r.y + y)]
                        .set_char([' ', '▀', '▄', '█'][bits])
                        .set_fg(MINT);
                }
            }
        }
        offset += w + 1;
    }
}
fn cores_panel(buf: &mut Buffer, r: Rect, h: &Host, ctrl: TelemetryCtrl, s: &SceneState) {
    if r.is_empty() {
        return;
    }
    let cores = h.latest().map_or(0, |s| s.cores.len());
    let mode_lbl = ["BLADES", "SPARKS", "THERMAL"][(ctrl.core_style % 3) as usize];
    let tag = if cores == 0 {
        "—".into()
    } else {
        format!("{cores} CPUs  {mode_lbl}  (T Mode)")
    };
    section(buf, r, "CORE MATRIX", &tag, TEAL);
    let body = rows(r, 1, r.height.saturating_sub(1));
    let show_thermals = ctrl.core_style.is_multiple_of(3)
        && !h.hardware.sensors.is_empty()
        && body.height >= 10
        && cores > 0
        && cores.div_ceil(2) as u16 + 4 <= body.height;
    let matrix_h = if show_thermals {
        body.height - 4
    } else {
        body.height
    };
    gpu_gfx::core_matrix(buf, rows(body, 0, matrix_h), h, ctrl.core_style, s.ascii);
    if show_thermals {
        draw_thermal_strip(buf, rows(body, matrix_h + 1, 3), h, s.ascii);
    }
}
fn draw_thermal_strip(buf: &mut Buffer, r: Rect, h: &Host, ascii: bool) {
    let intr = h
        .interrupts
        .map_or_else(|| "—".into(), |v| format!("{v:.0}/s"));
    let ctx = h
        .switches
        .map_or_else(|| "—".into(), |v| format!("{v:.0}/s"));
    section(
        buf,
        r,
        "THERMALS & SCHEDULER",
        &format!("IRQ {intr}  CTX {ctx}"),
        AMBER,
    );
    let deg = if ascii { "C" } else { "°C" };
    let (left, right_c) = split(rows(r, 1, r.height.saturating_sub(1)), 50);
    for (i, sensor) in h.hardware.sensors.iter().take(4).enumerate() {
        let target = if i % 2 == 0 { left } else { right_c };
        let ry = (i / 2) as u16;
        if ry >= target.height {
            continue;
        }
        let col = if sensor.celsius >= 80.0 {
            CORAL
        } else if sensor.celsius >= 65.0 {
            AMBER
        } else {
            MINT
        };
        pair(
            buf,
            row(target, ry),
            &sensor.label,
            &format!("{:.1}{deg}", sensor.celsius),
            col,
        );
    }
}
fn memory_panel(buf: &mut Buffer, r: Rect, h: &Host, ctrl: TelemetryCtrl, s: &SceneState) {
    if r.is_empty() {
        return;
    }
    section(buf, r, "MEMORY", &pct(h.latest().and_then(|p| p.ram)), TEAL);
    let m = h.memory;
    let used = format!("{} / {}", bytes(m.used()), bytes(m.total));
    write(buf, row(r, 1), &used, bold(TEXT));
    gpu_gfx::memory_ribbon(buf, row(r, 2), m, s.ascii);
    pair(buf, row(r, 3), "Available", &bytes(m.available), TEXT);
    pair(buf, row(r, 4), "Page cache", &bytes(m.cached), TEXT);
    let swap = match m.swap_total {
        Some(0) => "Off".into(),
        Some(n) => format!("{} / {}", bytes(m.swap_used()), bytes(Some(n))),
        None => "—".into(),
    };
    pair(buf, row(r, 5), "Swap", &swap, TEXT);
    if r.height >= 8 {
        let chart_h = (r.height - 6).min(5);
        graph_opts(
            buf,
            rows(r, 6, chart_h),
            h,
            Graph::Memory,
            f64::from(ctrl.window_secs),
            false,
            s.ascii,
        );
        if r.height >= 15 {
            pressure(buf, rows(r, 6 + chart_h, 4), h, s.ascii);
        }
        if r.height >= 19 {
            filesystem(buf, rows(r, r.height - 3, 3), h, s.ascii);
        }
    }
}
fn filesystem(buf: &mut Buffer, r: Rect, h: &Host, ascii: bool) {
    let Some(fs) = h.hardware.root else {
        return;
    };
    let fraction = if fs.total > 0 {
        Some(fs.used as f64 / fs.total as f64)
    } else {
        None
    };
    section(
        buf,
        r,
        "ROOT FILESYSTEM",
        &pct(fraction.map(|n| 100. * n)),
        TEAL,
    );
    let totals = format!("{} / {}", bytes(Some(fs.used)), bytes(Some(fs.total)));
    write(buf, row(r, 1), &totals, fg(TEXT));
    let available = format!("{} available", bytes(Some(fs.available)));
    if totals.len() + available.len() + 2 < r.width as usize {
        right(buf, row(r, 1), &available, fg(MUTED));
    }
    gauge(buf, row(r, 2), fraction, TEAL, ascii);
}
fn pressure(buf: &mut Buffer, r: Rect, h: &Host, ascii: bool) {
    section(buf, r, "STALL TIME", "10s avg", AMBER);
    for (i, name) in ["CPU", "Memory", "I/O"].into_iter().enumerate() {
        let line = row(r, i as u16 + 1);
        let value = h.pressure[i];
        pair(buf, line, name, &pct(value), TEXT);
        gauge(
            buf,
            cols(line, 8, line.width.saturating_sub(16)),
            value.map(|v| v / 100.),
            AMBER,
            ascii,
        );
    }
}
fn scheduler(buf: &mut Buffer, r: Rect, h: &Host) {
    let load = h
        .load
        .map(|[a, b, c]| format!("{a:.2}  {b:.2}  {c:.2}"))
        .unwrap_or_else(|| "—".into());
    let label = format!("Load 1/5/15m  {load}");
    write(buf, r, &label, fg(TEAL));
    let right_text = format!(
        "{} processes   {} runnable   {} blocked",
        num(h.processes),
        num(h.runnable),
        num(h.blocked)
    );
    if label.len() + right_text.len() + 2 <= r.width as usize {
        right(buf, r, &right_text, fg(MUTED));
    }
}
fn flow_data(
    h: &Host,
    kind: Graph,
) -> (&'static str, [&'static str; 2], Traffic, Option<&[Device]>) {
    if matches!(kind, Graph::Network) {
        (
            "NETWORK",
            ["RX", "TX"],
            h.latest().map_or(Traffic::default(), |p| p.network),
            h.interfaces.as_deref(),
        )
    } else {
        (
            "DISK I/O",
            ["Read", "Write"],
            h.latest().map_or(Traffic::default(), |p| p.disk),
            h.disks.as_deref(),
        )
    }
}
fn cpu_page(buf: &mut Buffer, r: Rect, h: &Host, ctrl: TelemetryCtrl, s: &SceneState) {
    let top = ((u32::from(r.height) * 56) / 100)
        .max(8)
        .min(u32::from(r.height)) as u16;
    let (cores, cpu) = split(rows(r, 0, top), 56);
    cores_panel(buf, cores, h, ctrl, s);
    cpu_panel(buf, cpu, h, ctrl, s);
    let lower = rows(r, top + u16::from(r.height >= 20), r.height);
    if lower.width >= 94 {
        let (tasks, info) = split(lower, 66);
        pages::draw_interactive_tasks(buf, tasks, h, ctrl, "BUSIEST PROCESSES", s.ascii);
        host_stats(buf, info, h, s.ascii);
    } else {
        pages::draw_interactive_tasks(buf, lower, h, ctrl, "BUSIEST PROCESSES", s.ascii);
    }
}
fn host_stats(buf: &mut Buffer, r: Rect, h: &Host, ascii: bool) {
    section(
        buf,
        r,
        "SCHEDULER & THERMALS",
        &format!("{} procs", num(h.processes)),
        TEAL,
    );
    theme::ellipsize(buf, row(r, 1), &h.identity.processor, bold(TEXT));
    pair(
        buf,
        row(r, 2),
        "Runnable / Blocked",
        &format!("{} / {}", num(h.runnable), num(h.blocked)),
        TEXT,
    );
    pair(
        buf,
        row(r, 3),
        "Ctx switches",
        &h.switches
            .map_or_else(|| "—".into(), |n| format!("{n:.0}/s")),
        TEXT,
    );
    pair(
        buf,
        row(r, 4),
        "Interrupts",
        &h.interrupts
            .map_or_else(|| "—".into(), |n| format!("{n:.0}/s")),
        TEAL,
    );
    if let Some([a, b, c]) = h.load {
        pair(
            buf,
            row(r, 5),
            "Load 1/5/15m",
            &format!("{a:.2} {b:.2} {c:.2}"),
            MINT,
        );
    }
    let deg = if ascii { "C" } else { "°C" };
    for (idx, sens) in h.hardware.sensors.iter().take(4).enumerate() {
        let y = 7 + idx as u16;
        if y >= r.height {
            break;
        }
        let col = if sens.celsius > 80.0 {
            CORAL
        } else if sens.celsius > 65.0 {
            AMBER
        } else {
            MINT
        };
        pair(
            buf,
            row(r, y),
            &sens.label,
            &format!("{:.1}{deg}", sens.celsius),
            col,
        );
    }
}
fn compact(buf: &mut Buffer, r: Rect, h: &Host, page: Page, ctrl: TelemetryCtrl, s: &SceneState) {
    if r.is_empty() {
        return;
    }
    match page {
        Page::Cpu if r.height >= 6 => {
            let k = r.height.div_ceil(2);
            cores_panel(buf, rows(r, 0, k), h, ctrl, s);
            small_tasks(buf, rows(r, k, r.height), h);
        }
        Page::Cpu => cores_panel(buf, r, h, ctrl, s),
        Page::Gpu => gpu_overview_card(buf, r, h, s.ascii),
        Page::Memory => memory_panel(buf, r, h, ctrl, s),
        Page::Tasks => small_tasks(buf, r, h),
        Page::Io => {
            let n = r.height.div_ceil(2);
            pages::draw_upgraded_io_chart(buf, rows(r, 0, n), h, Graph::Network, ctrl, s.ascii);
            pages::draw_upgraded_io_chart(buf, rows(r, n, r.height), h, Graph::Disk, ctrl, s.ascii);
        }
        Page::Overview => compact_overview(buf, r, h, s),
    }
}
fn compact_overview(buf: &mut Buffer, r: Rect, h: &Host, s: &SceneState) {
    let cpu = h.latest().and_then(|p| p.cpu).map(|v| v.busy);
    let has_gpu = !h.gpus.is_empty() && r.height >= 8;
    let footer_rows = 5 + u16::from(has_gpu);
    section(buf, r, "CPU", &pct(cpu), MINT);
    let plot_h = r.height.saturating_sub(footer_rows).clamp(1, 5);
    graph(buf, rows(r, 1, plot_h), h, Graph::Cpu, s.ascii);
    let mut y = plot_h + 1;
    let ram = row(r, y);
    let percent = h.latest().and_then(|p| p.ram);
    pair(buf, ram, "MEM", &pct(percent), TEAL);
    gauge(
        buf,
        cols(ram, 5, ram.width.saturating_sub(14)),
        percent.map(|n| n / 100.),
        TEAL,
        s.ascii,
    );
    y += 1;
    if has_gpu && let Some(g) = h.gpus.first() {
        let gl = row(r, y);
        let gb = g.busy_pct.unwrap_or(0.0);
        let vtag = g
            .vram_pct()
            .map_or_else(|| "—".into(), |v| format!("{v:.0}%"));
        let tag = format!("{gb:.0}%  V:{vtag}");
        pair(buf, gl, "GPU", &tag, MINT);
        let gw = gl.width.saturating_sub(tag.len() as u16 + 7);
        if gw >= 4 {
            gauge(buf, cols(gl, 5, gw), Some(gb / 100.0), MINT, s.ascii);
        }
        y += 1;
    }
    compact_io(buf, row(r, y), h, Graph::Network, s.ascii);
    compact_io(buf, row(r, y + 1), h, Graph::Disk, s.ascii);
    if let Some(n) = h.processes {
        let load = h
            .load
            .map(|l| format!("Load {:.2}", l[0]))
            .unwrap_or_default();
        pair(buf, row(r, y + 2), &format!("{n} processes"), &load, MUTED);
    }
}
fn small_tasks(buf: &mut Buffer, r: Rect, h: &Host) {
    section(buf, r, "BUSIEST PROCESSES", "CPU %", MINT);
    for (i, task) in h
        .tasks
        .iter()
        .take(r.height.saturating_sub(1) as usize)
        .enumerate()
    {
        pair(buf, row(r, 1 + i as u16), &task.name, &pct(task.cpu), MINT);
    }
    if h.tasks.is_empty() {
        write(buf, row(r, 1), "Awaiting process sample", fg(MUTED));
    }
}
fn portrait(buf: &mut Buffer, r: Rect, h: &Host, page: Page, ctrl: TelemetryCtrl, s: &SceneState) {
    section(
        buf,
        r,
        &page.label().to_uppercase(),
        if s.ascii { "< > View" } else { "← → View" },
        MINT,
    );
    let body = rows(r, 1, r.height);
    match page {
        Page::Overview => {
            let chart_h = (body.height / 3).clamp(4, 10);
            let mem_h = if body.height >= 24 { 7 } else { 5 };
            cpu_panel(buf, rows(body, 0, chart_h), h, ctrl, s);
            memory_panel(buf, rows(body, chart_h, mem_h), h, ctrl, s);
            let flow = rows(body, chart_h + mem_h, body.height);
            let n = flow.height.div_ceil(2);
            pages::draw_upgraded_io_chart(buf, rows(flow, 0, n), h, Graph::Network, ctrl, s.ascii);
            pages::draw_upgraded_io_chart(
                buf,
                rows(flow, n, flow.height),
                h,
                Graph::Disk,
                ctrl,
                s.ascii,
            );
        }
        Page::Cpu => {
            let n = body.height / 3;
            cpu_panel(buf, rows(body, 0, n), h, ctrl, s);
            cores_panel(buf, rows(body, n, n), h, ctrl, s);
            small_tasks(buf, rows(body, n * 2, body.height), h);
        }
        Page::Memory => pages::memory_page(buf, body, h, ctrl, s),
        Page::Gpu => gpu_overview_card(buf, body, h, s.ascii),
        Page::Io => {
            let n = body.height / 2;
            pages::draw_upgraded_io_chart(buf, rows(body, 0, n), h, Graph::Network, ctrl, s.ascii);
            pages::draw_upgraded_io_chart(
                buf,
                rows(body, n, body.height),
                h,
                Graph::Disk,
                ctrl,
                s.ascii,
            );
        }
        Page::Tasks => small_tasks(buf, body, h),
    }
}
fn small_rate(v: Option<f64>) -> String {
    let Some(mut n) = v else {
        return "—".into();
    };
    let units = ["B", "K", "M", "G", "T"];
    let mut i = 0;
    while n >= 1024. && i < 4 {
        n /= 1024.;
        i += 1;
    }
    if n < 10. && i > 0 {
        format!("{n:.1}{}/s", units[i])
    } else {
        format!("{n:.0}{}/s", units[i])
    }
}
fn compact_io(buf: &mut Buffer, r: Rect, h: &Host, kind: Graph, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let (_, _, v, _) = flow_data(h, kind);
    let (label, incoming, outgoing) = if matches!(kind, Graph::Network) {
        ("NET", "↓", "↑")
    } else {
        ("DISK", "R", "W")
    };
    let a = format!("{incoming}{}", small_rate(v.incoming));
    let b = format!("{outgoing}{}", small_rate(v.outgoing));
    let needed = (a.chars().count() + b.chars().count() + 1) as u16;
    write(buf, r, label, fg(MUTED));
    let x = r.width.saturating_sub(needed).max(5);
    if x > 8 {
        charts::throughput_strip(buf, cols(r, 5, x - 6), h, kind, ascii);
    }
    write(buf, cols(r, x, a.chars().count() as u16), &a, fg(MINT));
    right(
        buf,
        cols(r, x + a.chars().count() as u16 + 1, needed),
        &b,
        fg(AMBER),
    );
}

pub(crate) fn legacy(buf: &mut Buffer, r: Rect, s: &crate::model::Snapshot, ascii: bool) {
    use crate::metrics::{
        CPU_PERCENT, DISK_READ_BPS, DISK_WRITE_BPS, MEMORY_PERCENT, NETWORK_RX_BPS, NETWORK_TX_BPS,
        PROCESS_COUNT,
    };
    if s.values.len() <= NETWORK_TX_BPS {
        for (i, line) in s.lines.iter().take(r.height as usize).enumerate() {
            write(buf, row(r, i as u16), line, fg(TEXT));
        }
        return;
    }
    let v = &s.values;
    section(buf, r, "CPU", &pct(Some(v[CPU_PERCENT])), MINT);
    if let Some(history) = s.histories.get("cpu") {
        let n = history.len().min(r.width as usize);
        for (i, &v) in history[history.len() - n..].iter().enumerate() {
            charts::spark_cell(
                buf,
                cols(row(r, 1), r.width - n as u16 + i as u16, 1),
                v / 100.,
                MINT,
                ascii,
            );
        }
    }
    pair(
        buf,
        row(r, 2),
        "Memory",
        &pct(Some(v[MEMORY_PERCENT])),
        TEAL,
    );
    pair(
        buf,
        row(r, 3),
        "Processes",
        &format!("{:.0}", v[PROCESS_COUNT]),
        TEXT,
    );
    pair(
        buf,
        row(r, 4),
        "Net RX / TX",
        &format!(
            "{} / {}",
            rate(Some(v[NETWORK_RX_BPS])),
            rate(Some(v[NETWORK_TX_BPS]))
        ),
        TEXT,
    );
    pair(
        buf,
        row(r, 5),
        "Disk read / write",
        &format!(
            "{} / {}",
            rate(Some(v[DISK_READ_BPS])),
            rate(Some(v[DISK_WRITE_BPS]))
        ),
        TEXT,
    );
}
