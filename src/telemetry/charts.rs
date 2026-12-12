use crate::{
    holo::{
        self,
        braille::{self, BrailleGrid},
        color_rgb,
        fb::PixelFb,
        kitty, palette_hash, resolve_rgb, sig_hash,
    },
    metrics::{CoreLoad, Host, Sample, WINDOW_SECONDS},
    theme::{self, AMBER, EDGE, GRID, MINT, MUTED, TEAL, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::sync::Arc;

pub(super) const KERNEL: Color = Color::Rgb(128, 180, 224);
const GREEN_FILL: Color = Color::Rgb(38, 91, 73);
const GOLD_FILL: Color = Color::Rgb(95, 72, 47);

#[derive(Clone, Copy)]
pub(super) enum Graph {
    Cpu,
    Memory,
    Network,
    Disk,
    GpuLoad(usize),
    GpuTherm(usize),
}
impl Graph {
    fn tag(self) -> u64 {
        match self {
            Self::Cpu => 510,
            Self::Memory => 511,
            Self::Network => 512,
            Self::Disk => 513,
            Self::GpuLoad(i) => 520 + i as u64,
            Self::GpuTherm(i) => 530 + i as u64,
        }
    }
    pub(super) fn pair(self, s: &Sample) -> [Option<f64>; 2] {
        match self {
            Self::Cpu => [s.cpu.map(|c| c.busy), s.cpu.map(|c| c.kernel)],
            Self::Memory => [s.ram, s.cached_pct],
            Self::Network => [s.network.incoming, s.network.outgoing],
            Self::Disk => [s.disk.incoming, s.disk.outgoing],
            Self::GpuLoad(i) => s
                .gpus
                .get(i)
                .map_or([None, None], |g| [g.busy_pct, g.vram_pct]),
            Self::GpuTherm(i) => s
                .gpus
                .get(i)
                .map_or([None, None], |g| [g.temp_c, g.power_w]),
        }
    }
    pub(super) fn peak(self, h: &Host) -> Option<f64> {
        h.history
            .iter()
            .flat_map(|s| self.pair(s))
            .flatten()
            .reduce(f64::max)
    }
    pub(super) fn limit(self, h: &Host) -> f64 {
        match self {
            Self::Cpu | Self::Memory | Self::GpuLoad(_) => 100.,
            Self::GpuTherm(_) => self.peak(h).unwrap_or(100.).max(100.).ceil(),
            Self::Network | Self::Disk => {
                let top = self.peak(h).unwrap_or(0.).max(1.);
                let step = (2.0_f64.powf(top.log2().floor()) / 4.).max(1.);
                (top / step).ceil() * step
            }
        }
    }
    fn mirrored(self) -> bool {
        matches!(self, Self::Network | Self::Disk)
    }
}

struct Axes {
    end: f64,
    window: f64,
    limit: f64,
    width: f64,
    height: f64,
    mirrored: bool,
    log_scale: bool,
}
impl Axes {
    fn norm(&self, v: f64) -> f64 {
        if self.log_scale && self.limit > 1.0 {
            ((1.0 + v.max(0.0)).ln() / (1.0 + self.limit).ln()).clamp(0.0, 1.0)
        } else {
            (v / self.limit).clamp(0., 1.)
        }
    }
    fn point(&self, at: f64, v: f64, lower: bool) -> (f64, f64) {
        let x = (1. - (self.end - at) / self.window) * self.width;
        let n = self.norm(v);
        let y = if self.mirrored {
            self.height * 0.5 * (1. + if lower { n } else { -n })
        } else {
            self.height * (1. - n)
        };
        (x, y)
    }
    fn baseline(&self) -> f64 {
        if self.mirrored {
            self.height * 0.5
        } else {
            self.height
        }
    }
}
pub(super) fn graph(buf: &mut Buffer, r: Rect, h: &Host, kind: Graph, ascii: bool) {
    graph_opts(buf, r, h, kind, WINDOW_SECONDS, false, ascii);
}

pub(super) fn graph_opts(
    buf: &mut Buffer,
    r: Rect,
    h: &Host,
    kind: Graph,
    window: f64,
    log_scale: bool,
    ascii: bool,
) {
    if r.is_empty() {
        return;
    }
    if kind.peak(h).is_none() {
        write(buf, row(r, r.height / 2), "Awaiting samples", fg(MUTED));
        return;
    }
    let labels = u16::from(r.width >= 32 && r.height >= 3) * 4;
    let area = Rect::new(r.x + labels, r.y, r.width - labels, r.height);
    let end = h.latest().map_or(0., |s| s.at);
    let limit = kind.limit(h);
    let win = window.clamp(15.0, WINDOW_SECONDS);
    let sig = sig_hash(&[
        kind.tag(),
        h.history.len() as u64,
        end.to_bits(),
        limit.to_bits(),
        win.to_bits(),
        u64::from(log_scale),
        palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |pix| {
        let axes = Axes {
            end,
            window: win,
            limit,
            width: (pix.w.saturating_sub(1)).max(1) as f64,
            height: (pix.h.saturating_sub(1)).max(1) as f64,
            mirrored: kind.mirrored(),
            log_scale,
        };
        grid_gpu(pix, &axes);
        trace_gpu(pix, &axes, &h.history, kind, 0);
        trace_gpu(pix, &axes, &h.history, kind, 1);
        pix.draw_hud_ticks(color_rgb(theme::pal().edge));
    });
    if gpu_drawn {
        holo::register_rect(area);
    } else {
        braille::with_braille(area, buf, ascii, holo::reduced_color_flag(), |canvas| {
            let axes = Axes {
                end,
                window: win,
                limit,
                width: (canvas.width() - 1.).max(1.),
                height: (canvas.height() - 1.).max(1.),
                mirrored: kind.mirrored(),
                log_scale,
            };
            grid(canvas, &axes);
            trace(canvas, &axes, &h.history, kind, 0);
            trace(canvas, &axes, &h.history, kind, 1);
        });
    }
    if labels > 0 {
        labels_y(buf, Rect { width: labels, ..r }, kind);
    }
}

fn grid_gpu(fb: &mut PixelFb, a: &Axes) {
    let pal = theme::pal();
    let g = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let count = if fb.h < 90 { 2 } else { 4 };
    for n in 0..=count {
        fb.hline_1px(
            (a.height * n as f64 / f64::from(count)) as usize,
            g,
            0.22,
            4,
        );
    }
    for i in 0..=6 {
        fb.vline_1px((a.width * i as f64 / 6.0) as usize, g, 0.18, 4);
    }
    if a.mirrored {
        fb.hline_1px(a.baseline() as usize, edge, 0.42, 1);
    }
}

#[inline(always)]
fn catmull(p0: f32, p1: f32, p2: f32, p3: f32, u: f32) -> f32 {
    let u2 = u * u;
    let u3 = u2 * u;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * u
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * u2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * u3)
}

fn lane_colors(graph: Graph, lane: usize, mirrored: bool) -> (Color, [u8; 3]) {
    let pal = theme::pal();
    let accent = match (graph, lane, mirrored) {
        (Graph::GpuTherm(_), 0, _) => AMBER,
        (Graph::GpuTherm(_), 1, _) => theme::CORAL,
        (Graph::GpuLoad(_), 1, _) => TEAL,
        (Graph::Memory, 1, _) => KERNEL,
        (_, 0, _) => MINT,
        (_, _, true) => AMBER,
        _ => KERNEL,
    };
    let fill = if lane == 0 {
        color_rgb(if matches!(graph, Graph::GpuTherm(_)) {
            pal.warn
        } else {
            pal.primary
        })
    } else if mirrored {
        color_rgb(pal.warn)
    } else {
        color_rgb(pal.secondary)
    };
    (accent, fill)
}

#[allow(clippy::too_many_arguments)]
fn stroke_spline_seg(
    fb: &mut PixelFb,
    pts: &[(f64, (f32, f32))],
    i: usize,
    max_y: f32,
    base: f32,
    acc_rgb: [u8; 3],
    fill_rgb: [u8; 3],
    fill_a: f32,
) {
    let p0 = pts[i.saturating_sub(1)].1;
    let p1 = pts[i].1;
    let p2 = pts[i + 1].1;
    let p3 = pts[(i + 2).min(pts.len() - 1)].1;
    let substeps = if (p2.0 - p1.0).abs() < 6.5 { 1u8 } else { 3u8 };
    let mut prev = p1;
    for step in 1..=substeps {
        let u = f32::from(step) / f32::from(substeps);
        let cy = if substeps == 1 {
            p2.1
        } else {
            catmull(p0.1, p1.1, p2.1, p3.1, u).clamp(0.0, max_y)
        };
        let cur = (p1.0 + (p2.0 - p1.0) * u, cy);
        if fill_a > 0.0 {
            fb.area_fill_grad(prev, cur, base, fill_rgb, fill_a);
        }
        fb.line_aa(prev, cur, acc_rgb, 0.85, 2.2, 0.94, true);
        prev = cur;
    }
}

type TracePts = Vec<(f64, (f32, f32))>;

fn fill_trace_pts(
    a: &Axes,
    samples: &[Arc<Sample>],
    graph: Graph,
    lane: usize,
    pts: &mut TracePts,
) -> f64 {
    let min_t = a.end - a.window - 2.0;
    pts.clear();
    let mut sum = 0.0f64;
    for s in samples {
        if s.at >= min_t
            && let Some(value) = graph.pair(s)[lane]
        {
            sum += value;
            let pt = a.point(s.at, value, lane == 1);
            pts.push((s.at, (pt.0 as f32, pt.1 as f32)));
        }
    }
    sum
}

fn trace_gpu(fb: &mut PixelFb, a: &Axes, samples: &[Arc<Sample>], graph: Graph, lane: usize) {
    let (accent, fill_rgb) = lane_colors(graph, lane, a.mirrored);
    let acc_rgb = resolve_rgb(accent);
    let base = a.baseline() as f32;
    thread_local! {
        static PTS: std::cell::RefCell<TracePts> = const { std::cell::RefCell::new(Vec::new()) };
    }
    PTS.with(|cell| {
        let mut pts = cell.borrow_mut();
        let avg_sum = fill_trace_pts(a, samples, graph, lane, &mut pts);
        if pts.is_empty() {
            return;
        }
        if pts.len() >= 4 && matches!(graph, Graph::Network | Graph::Cpu | Graph::GpuLoad(_)) {
            let avg_y = a.point(a.end, avg_sum / pts.len() as f64, lane == 1).1;
            let iy = avg_y.round().clamp(0.0, fb.h.saturating_sub(1) as f64) as usize;
            fb.hline_1px(iy, acc_rgb, 0.22, 4);
        }
        let fill_a = if a.mirrored {
            0.34
        } else if lane == 0 {
            0.28
        } else {
            0.0
        };
        for i in 0..pts.len().saturating_sub(1) {
            if pts[i + 1].0 - pts[i].0 <= 2.75 {
                stroke_spline_seg(
                    fb,
                    &pts,
                    i,
                    a.height as f32,
                    base,
                    acc_rgb,
                    fill_rgb,
                    fill_a,
                );
            }
        }
        if let Some(&(_, (x, y))) = pts.last() {
            fb.pixel_blip(x, y, acc_rgb, color_rgb(theme::pal().text), 2);
        }
    });
}
fn labels_y(buf: &mut Buffer, r: Rect, kind: Graph) {
    let (top, bottom) = match kind {
        Graph::Network => ("RX", "TX"),
        Graph::Disk => ("R", "W"),
        Graph::GpuTherm(_) => ("HI", "0"),
        _ => ("100", "0"),
    };
    write(buf, r, top, fg(MUTED));
    write(buf, row(r, r.height - 1), bottom, fg(MUTED));
    if r.height >= 5 {
        write(
            buf,
            row(r, r.height / 2),
            if kind.mirrored() { "0" } else { "50" },
            fg(MUTED),
        );
    }
}
fn grid(canvas: &mut BrailleGrid, a: &Axes) {
    let count = if a.height < 28. { 2 } else { 4 };
    for n in 0..=count {
        canvas.grid_hline(a.height * n as f64 / f64::from(count), GRID, 4);
    }
    for i in 0..=6 {
        canvas.grid_vline(a.width * i as f64 / 6., GRID, 4);
    }
    if a.mirrored {
        canvas.grid_hline(a.baseline(), EDGE, 2);
    }
}
fn trace(canvas: &mut BrailleGrid, a: &Axes, samples: &[Arc<Sample>], graph: Graph, lane: usize) {
    let accent = match (lane, a.mirrored) {
        (0, _) => MINT,
        (_, true) => AMBER,
        _ => KERNEL,
    };
    let fill = if lane == 0 { GREEN_FILL } else { GOLD_FILL };
    let mut previous: Option<(f64, (f64, f64))> = None;
    for s in samples {
        let Some(value) = graph.pair(s)[lane] else {
            previous = None;
            continue;
        };
        let p = a.point(s.at, value, lane == 1);
        if let Some((time, q)) = previous
            && s.at - time <= 2.75
        {
            if a.mirrored || lane == 0 {
                canvas.area_fill(q, p, a.baseline(), fill);
            }
            canvas.line(q, p, accent, 4);
        }
        canvas.dot(p.0, p.1, accent, 4);
        previous = Some((s.at, p));
    }
    if let Some((_, (x, y))) = previous {
        canvas.dot(x, y, accent, 4);
    }
}

const HEAT: [Color; 7] = [
    Color::Rgb(47, 78, 73),
    Color::Rgb(58, 111, 92),
    Color::Rgb(76, 161, 129),
    TEAL,
    MINT,
    AMBER,
    theme::CORAL,
];
pub(super) fn heatmap(buf: &mut Buffer, r: Rect, h: &Host, plain: bool) {
    if r.is_empty() {
        return;
    }
    let Some(current) = h.latest().filter(|p| !p.cores.is_empty()) else {
        write(buf, r, "Core data unavailable", fg(MUTED));
        return;
    };
    let n = current.cores.len();
    let rows = n.min(r.height as usize);
    let label_w = if n > rows { 10 } else { 6 };
    if r.width <= label_w {
        return;
    }
    let columns = r.width - label_w;
    let times: Vec<_> = (0..columns)
        .map(|i| {
            current.at - WINDOW_SECONDS + (f64::from(i) + 0.5) * WINDOW_SECONDS / f64::from(columns)
        })
        .collect();
    let frames: Vec<_> = times
        .iter()
        .map(|&t| {
            let i = h.history.partition_point(|s| s.at < t);
            h.history.get(i).filter(|s| s.at - t <= 1.6)
        })
        .collect();
    for row_id in 0..rows {
        let first = current.cores[n * row_id / rows].id;
        let last = current.cores[n * (row_id + 1) / rows - 1].id;
        let label = if first == last {
            format!("{first:02}")
        } else {
            format!("{first:02}–{last:02}")
        };
        let line = row(r, row_id as u16);
        write(buf, line, &label, fg(MUTED));
        for (i, frame) in frames.iter().enumerate() {
            let value = frame.and_then(|s| group(&s.cores, first, last));
            if let Some(v) = value {
                heat_cell(buf, line.x + label_w + i as u16, line.y, v, plain);
            }
        }
    }
}
fn group(cores: &[CoreLoad], first: u32, last: u32) -> Option<f64> {
    let start = cores.partition_point(|c| c.id < first);
    let end = cores.partition_point(|c| c.id <= last);
    let (total, n) = cores[start..end]
        .iter()
        .filter_map(|c| c.busy)
        .fold((0., 0), |(sum, n), v| (sum + v, n + 1));
    (n > 0).then(|| total / f64::from(n))
}
pub(super) fn heat_cell(buf: &mut Buffer, x: u16, y: u16, pct: f64, plain: bool) {
    let bucket = [3., 15., 30., 50., 70., 90.].partition_point(|&b| pct >= b);
    let glyph = if plain {
        b".:-=+*#"[bucket] as char
    } else {
        ['·', '░', '▒', '▒', '▓', '▓', '█'][bucket]
    };
    let pal = theme::pal();
    let color = if pal == crate::palette::ThemeId::PhosphorMint.palette() {
        HEAT[bucket]
    } else {
        pal.heat[bucket]
    };
    buf[(x, y)].set_char(glyph).set_fg(color);
}
pub(super) fn scale_time_win(buf: &mut Buffer, r: Rect, window_secs: u16, ascii: bool) {
    let left = if ascii {
        format!("-{window_secs}s")
    } else {
        format!("−{window_secs}s")
    };
    write(buf, r, &left, fg(MUTED));
    theme::right(buf, r, "now", fg(MUTED));
}

pub(super) fn spark_cell(buf: &mut Buffer, r: Rect, ratio: f64, ink: Color, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let level = (ratio.clamp(0., 1.) * 7.).round() as usize;
    let glyph = if ascii {
        b".:-=+*#@"[level] as char
    } else {
        ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][level]
    };
    buf[(r.x, r.y)].set_char(glyph).set_fg(ink);
}
pub(super) fn throughput_strip(buf: &mut Buffer, r: Rect, h: &Host, kind: Graph, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let Some(last) = h.latest() else {
        return;
    };
    let mut bins = vec![None::<f64>; r.width as usize];
    for s in &h.history {
        let Some(total) = kind.pair(s).into_iter().flatten().reduce(|a, b| a + b) else {
            continue;
        };
        let x =
            ((1. - (last.at - s.at) / WINDOW_SECONDS) * f64::from(r.width - 1)).round() as usize;
        if let Some(bin) = bins.get_mut(x) {
            *bin = Some(bin.unwrap_or(0.).max(total));
        }
    }
    let peak = bins.iter().flatten().copied().fold(1., f64::max);
    for (i, v) in bins.into_iter().enumerate() {
        if let Some(v) = v {
            spark_cell(
                buf,
                Rect::new(r.x + i as u16, r.y, 1, 1),
                v / peak,
                if matches!(kind, Graph::Network) {
                    TEAL
                } else {
                    AMBER
                },
                ascii,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::Traffic;

    #[test]
    fn duplex_graph_places_samples_in_time_and_leaves_gaps_open() {
        let samples = [0., 1., 60.].map(|at| {
            Arc::new(Sample {
                at,
                network: Traffic {
                    incoming: Some(4.),
                    outgoing: Some(2.),
                },
                ..Sample::default()
            })
        });
        let h = Host {
            history: samples.into(),
            ..Host::default()
        };
        let rect = Rect::new(0, 0, 25, 9);
        let mut b = Buffer::empty(rect);
        graph(&mut b, rect, &h, Graph::Network, false);
        assert!(matches!(b[(0, 0)].fg, Color::Rgb(r, g, bl) if g > r + 40 && g > bl + 30));
        assert!(matches!(b[(24, 6)].fg, Color::Rgb(r, g, bl) if r > bl + 60 && g > bl + 30));
        for x in 2..24 {
            assert!((0..rect.height).all(|y| match b[(x, y)].fg {
                Color::Rgb(r, g, bl) => r < 90 && g < 120 && bl < 100,
                _ => true,
            }));
        }
    }
}
