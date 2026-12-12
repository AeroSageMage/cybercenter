//! Sparkline and threshold status renderer for declarative JSON probes.
use crate::{
    holo::{
        self,
        braille::{self, BrailleGrid},
        color_rgb,
        fb::PixelFb,
        kitty, palette_hash, sig_hash,
    },
    model::{Snapshot, now},
    probe::{ProbeLevel, ProbeSpec},
    theme::{self, AMBER, BAR, CORAL, EDGE, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

pub fn render(
    buf: &mut Buffer,
    area: Rect,
    spec: Option<&ProbeSpec>,
    snap: &Snapshot,
    ascii: bool,
) {
    if area.is_empty() {
        return;
    }
    let inner = theme::inset(area, u16::from(area.width > 6), 0);
    if inner.is_empty() {
        return;
    }
    if inner.width >= 90 && inner.height >= 18 {
        render_fullscreen(buf, inner, spec, snap, ascii);
        return;
    }
    render_compact(buf, inner, spec, snap, ascii);
}

fn redact_url(raw: &str) -> String {
    let (without_fragment, fragment) = raw.split_once('#').unwrap_or((raw, ""));
    let (base, query) = without_fragment
        .split_once('?')
        .unwrap_or((without_fragment, ""));
    let mut out = redact_userinfo(base);
    if without_fragment.contains('?') {
        out.push('?');
        out.push_str(&redact_query(query));
    }
    if raw.contains('#') {
        out.push('#');
        out.push_str(fragment);
    }
    out
}

fn redact_userinfo(base: &str) -> String {
    let Some(scheme_end) = base.find("://") else {
        return base.to_owned();
    };
    let authority_start = scheme_end + 3;
    let rest = &base[authority_start..];
    let authority_len = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..authority_len];
    let Some(at) = authority.rfind('@') else {
        return base.to_owned();
    };
    format!(
        "{}***{}",
        &base[..authority_start],
        &base[authority_start + at..]
    )
}

fn redact_query(query: &str) -> String {
    query
        .split('&')
        .map(|param| {
            let key = param.split_once('=').map_or(param, |(key, _)| key);
            if is_sensitive_param(key) {
                format!("{key}=***")
            } else {
                param.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn is_sensitive_param(key: &str) -> bool {
    matches!(
        key.trim().to_ascii_lowercase().as_str(),
        "token" | "key" | "apikey" | "secret" | "password"
    )
}

fn freshness_label(snap: &Snapshot, now_secs: u64) -> Option<String> {
    let stamp = if snap.observed > 0 {
        snap.observed
    } else {
        snap.fetched
    };
    if stamp == 0 {
        return None;
    }
    let age = now_secs.saturating_sub(stamp);
    Some(if age < 60 {
        format!("{age}s ago")
    } else {
        format!("STALE {}m", age / 60)
    })
}

fn render_compact(
    buf: &mut Buffer,
    inner: Rect,
    spec: Option<&ProbeSpec>,
    snap: &Snapshot,
    ascii: bool,
) {
    let unit = probe_unit(spec);
    let name = probe_title(spec, snap);
    let value = snap.values.first().copied();
    let level = level_from_snap(snap, spec, value);
    draw_header(buf, row(inner, 0), &name, level, ascii);
    if inner.height < 2 {
        return;
    }
    let freshness = freshness_label(snap, now());
    draw_reading(buf, row(inner, 1), value, unit, level, freshness.as_deref());
    if inner.height < 4 {
        return;
    }
    let series = probe_series(snap);
    let chart_h = inner.height.saturating_sub(3);
    let chart = Rect::new(inner.x, inner.y + 2, inner.width, chart_h);
    draw_sparkline(buf, chart, series, spec, ascii);
    draw_footer(buf, row(inner, inner.height - 1), series, unit, ascii);
}

fn render_fullscreen(
    buf: &mut Buffer,
    inner: Rect,
    spec: Option<&ProbeSpec>,
    snap: &Snapshot,
    ascii: bool,
) {
    let unit = probe_unit(spec);
    let name = probe_title(spec, snap);
    let value = snap.values.first().copied();
    let level = level_from_snap(snap, spec, value);
    let series = probe_series(snap);

    draw_header(buf, row(inner, 0), &name, level, ascii);
    let body = Rect::new(inner.x, inner.y + 2, inner.width, inner.height - 2);
    let side_w = (body.width / 3).clamp(28, 42);
    let main_w = body.width.saturating_sub(side_w + 3);
    let main = Rect::new(body.x, body.y, main_w, body.height);
    let sep_x = main.right() + 1;
    let side = Rect::new(sep_x + 2, body.y, side_w, body.height);
    draw_divider(buf, sep_x, body.y, body.height, ascii);

    draw_hero_pane(buf, main, value, unit, level, series, spec, ascii);
    draw_diagnostics_sidebar(buf, side, spec, snap, series, unit, ascii);
}

fn draw_divider(buf: &mut Buffer, x: u16, y: u16, height: u16, ascii: bool) {
    let ch = if ascii { '|' } else { '│' };
    for dy in 0..height {
        buf[(x, y + dy)].set_char(ch).set_fg(EDGE);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_hero_pane(
    buf: &mut Buffer,
    r: Rect,
    value: Option<f64>,
    unit: &str,
    level: ProbeLevel,
    series: &[f64],
    spec: Option<&ProbeSpec>,
    ascii: bool,
) {
    draw_hero_reading(buf, row(r, 0), value, unit, level, series);
    let chart_h = r.height.saturating_sub(4);
    let chart_band = Rect::new(r.x, r.y + 2, r.width, chart_h);
    draw_labeled_sparkline(buf, chart_band, series, spec, ascii);
    draw_rich_footer(buf, row(r, r.height - 1), series, unit, ascii);
}

fn draw_hero_reading(
    buf: &mut Buffer,
    r: Rect,
    value: Option<f64>,
    unit: &str,
    level: ProbeLevel,
    series: &[f64],
) {
    let main = match value {
        Some(v) => format!(" {v:.2} {unit}"),
        None => " AWAITING PROBE".into(),
    };
    write(buf, r, &main, bold(level_color(level)));
    if let Some(v) = value
        && !series.is_empty()
    {
        let avg = series.iter().sum::<f64>() / series.len() as f64;
        let delta = v - avg;
        let meta = format!("DELTA {delta:+.2} {unit}   SAMPLES {}", series.len());
        theme::right(buf, r, &meta, fg(MUTED));
    }
}

fn draw_labeled_sparkline(
    buf: &mut Buffer,
    area: Rect,
    series: &[f64],
    spec: Option<&ProbeSpec>,
    ascii: bool,
) {
    if area.width < 12 || area.height < 4 || series.is_empty() {
        draw_sparkline(buf, area, series, spec, ascii);
        return;
    }
    let (lo, hi) = chart_bounds(series, spec);
    let axis_w = 8u16;
    let axis = Rect::new(area.x, area.y, axis_w, area.height);
    let plot_area = Rect::new(area.x + axis_w, area.y, area.width - axis_w, area.height);
    write(buf, row(axis, 0), &format!("{hi:>7.1}"), fg(MUTED));
    write(
        buf,
        row(axis, axis.height / 2),
        &format!("{:>7.1}", (lo + hi) * 0.5),
        fg(MUTED),
    );
    write(
        buf,
        row(axis, axis.height - 1),
        &format!("{lo:>7.1}"),
        fg(MUTED),
    );
    draw_sparkline(buf, plot_area, series, spec, ascii);
}

fn draw_diagnostics_sidebar(
    buf: &mut Buffer,
    r: Rect,
    spec: Option<&ProbeSpec>,
    snap: &Snapshot,
    series: &[f64],
    unit: &str,
    ascii: bool,
) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " PROBE DIAGNOSTICS", bold(TEAL));
    let url = spec.map_or("demo://synthetic".to_owned(), |s| {
        if s.url.is_empty() {
            "demo://synthetic".to_owned()
        } else {
            redact_url(&s.url)
        }
    });
    let path = spec.map_or("$.latency_ms", |s| {
        if s.json_path.is_empty() {
            "HTTP RTT ms"
        } else {
            &s.json_path
        }
    });
    let refresh = spec.map_or(60, ProbeSpec::effective_refresh);
    let freshness = freshness_label(snap, now()).unwrap_or_else(|| {
        if snap.source.starts_with("LOCAL DISPLAY") {
            "simulated".into()
        } else {
            "awaiting".into()
        }
    });
    let rows = [
        ("ENDPOINT", url),
        ("JSON PATH", path.to_string()),
        ("REFRESH", format!("{refresh}s")),
        ("FRESHNESS", freshness),
        ("SOURCE", snap.source.clone()),
    ];
    for (idx, (k, v)) in rows.into_iter().enumerate() {
        let y = 2 + idx as u16;
        if y >= r.height {
            return;
        }
        write(buf, row(r, y), &format!(" {k:<10}"), fg(MUTED));
        let val_rect = Rect::new(r.x + 11, r.y + y, r.width.saturating_sub(11), 1);
        write_safe(buf, val_rect, &v, fg(TEXT), ascii);
    }
    draw_threshold_section(buf, r, 7, spec, unit);
    draw_recent_samples(buf, r, 13, series, spec, unit);
}

fn draw_threshold_section(
    buf: &mut Buffer,
    r: Rect,
    start_y: u16,
    spec: Option<&ProbeSpec>,
    unit: &str,
) {
    if start_y + 1 >= r.height {
        return;
    }
    let head = row(r, start_y);
    theme::fill(buf, head, BAR);
    write(buf, head, " THRESHOLD BANDS", bold(TEAL));
    let bands = [
        ("CRIT ABOVE", spec.and_then(|s| s.crit_above), CORAL),
        ("WARN ABOVE", spec.and_then(|s| s.warn_above), AMBER),
        ("WARN BELOW", spec.and_then(|s| s.warn_below), AMBER),
        ("CRIT BELOW", spec.and_then(|s| s.crit_below), CORAL),
    ];
    for (i, (label, limit, color)) in bands.into_iter().enumerate() {
        let y = start_y + 1 + i as u16;
        if y >= r.height {
            break;
        }
        write(buf, row(r, y), &format!(" {label:<11}"), fg(MUTED));
        let text = limit.map_or_else(|| "none".into(), |v| format!("{v:.2} {unit}"));
        let ink = if limit.is_some() { color } else { GRID };
        theme::right(buf, row(r, y), &text, fg(ink));
    }
}

fn draw_recent_samples(
    buf: &mut Buffer,
    r: Rect,
    start_y: u16,
    series: &[f64],
    spec: Option<&ProbeSpec>,
    unit: &str,
) {
    if start_y + 2 >= r.height || series.is_empty() {
        return;
    }
    let head = row(r, start_y);
    theme::fill(buf, head, BAR);
    write(buf, head, " RECENT SAMPLES", bold(TEAL));
    let max_rows = (r.height - start_y - 1) as usize;
    for (i, &val) in series.iter().rev().take(max_rows).enumerate() {
        let y = start_y + 1 + i as u16;
        let idx = series.len() - i;
        let level = spec.map_or(ProbeLevel::Ok, |s| s.evaluate(val));
        let line = format!(" #{idx:<3}  {val:>8.2} {unit}");
        write(buf, row(r, y), &line, fg(TEXT));
        theme::right(buf, row(r, y), level.label(), bold(level_color(level)));
    }
}

fn probe_unit(spec: Option<&ProbeSpec>) -> &str {
    spec.map_or("ms", |s| if s.unit.is_empty() { "ms" } else { &s.unit })
}

fn probe_series(snap: &Snapshot) -> &[f64] {
    snap.histories
        .get("probe")
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn probe_title(spec: Option<&ProbeSpec>, snap: &Snapshot) -> String {
    if let Some(s) = spec
        && !s.name.is_empty()
    {
        return s.name.to_uppercase();
    }
    snap.source
        .strip_prefix("LOCAL DISPLAY DATA // ")
        .unwrap_or(&snap.source)
        .to_uppercase()
}

fn level_from_snap(snap: &Snapshot, spec: Option<&ProbeSpec>, value: Option<f64>) -> ProbeLevel {
    if let (Some(s), Some(v)) = (spec, value) {
        return s.evaluate(v);
    }
    match snap.values.get(1).copied().unwrap_or(0.0) as u8 {
        2 => ProbeLevel::Crit,
        1 => ProbeLevel::Warn,
        _ => ProbeLevel::Ok,
    }
}

fn level_color(level: ProbeLevel) -> Color {
    match level {
        ProbeLevel::Ok => MINT,
        ProbeLevel::Warn => AMBER,
        ProbeLevel::Crit => CORAL,
    }
}

fn draw_header(buf: &mut Buffer, r: Rect, title: &str, level: ProbeLevel, ascii: bool) {
    theme::fill(buf, r, BAR);
    write_safe(buf, r, &format!(" {title}"), bold(TEAL), ascii);
    if r.width >= 16 {
        theme::right(
            buf,
            r,
            &format!("[{}] ", level.label()),
            bold(level_color(level)),
        );
    }
}

fn draw_reading(
    buf: &mut Buffer,
    r: Rect,
    value: Option<f64>,
    unit: &str,
    level: ProbeLevel,
    freshness: Option<&str>,
) {
    let text = match value {
        Some(v) => format!(" {v:.2} {unit}"),
        None => " AWAITING PROBE".into(),
    };
    write(buf, r, &text, bold(level_color(level)));
    if let Some(age) = freshness {
        theme::right(buf, r, age, fg(MUTED));
    }
}

fn draw_sparkline(
    buf: &mut Buffer,
    area: Rect,
    series: &[f64],
    spec: Option<&ProbeSpec>,
    ascii: bool,
) {
    if area.is_empty() || series.is_empty() {
        return;
    }
    let (lo, hi) = chart_bounds(series, spec);
    let sig = sig_hash(&[
        530,
        series.len() as u64,
        series.first().copied().unwrap_or(0.0).to_bits(),
        series.last().copied().unwrap_or(0.0).to_bits(),
        lo.to_bits(),
        hi.to_bits(),
        palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |pix| {
        draw_sparkline_gpu(pix, series, lo, hi, spec);
    });
    if gpu_drawn {
        holo::register_rect(area);
        return;
    }
    braille::with_braille(area, buf, ascii, holo::reduced_color_flag(), |grid| {
        draw_sparkline_braille(grid, series, lo, hi, spec);
    });
}

fn draw_sparkline_gpu(
    pix: &mut PixelFb,
    series: &[f64],
    lo: f64,
    hi: f64,
    spec: Option<&ProbeSpec>,
) {
    let pal = theme::pal();
    let grid = color_rgb(pal.grid);
    let w = (pix.w.saturating_sub(1)).max(1) as f32;
    let h = (pix.h.saturating_sub(1)).max(1) as f32;
    for step in [0.0f32, 0.5, 1.0] {
        pix.hline_1px((h * step) as usize, grid, 0.22, 4);
    }
    draw_threshold_lines_gpu(pix, h, lo, hi, spec);
    let denom = (series.len().saturating_sub(1)).max(1) as f64;
    let (ok, warn, crit) = (
        color_rgb(pal.primary),
        color_rgb(pal.warn),
        color_rgb(pal.alert),
    );
    let mut prev: Option<(f32, f32)> = None;
    for (i, &v) in series.iter().enumerate() {
        let px = (i as f64 / denom) as f32 * w;
        let py = h * (1.0 - ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32);
        let rgb = match spec.map_or(ProbeLevel::Ok, |s| s.evaluate(v)) {
            ProbeLevel::Ok => ok,
            ProbeLevel::Warn => warn,
            ProbeLevel::Crit => crit,
        };
        if let Some(a) = prev {
            pix.area_fill_grad(a, (px, py), h, rgb, 0.30);
            pix.line_aa(a, (px, py), rgb, 0.85, 2.2, 0.96, true);
        }
        prev = Some((px, py));
    }
    if let Some((lx, ly)) = prev {
        pix.dot_glow(lx, ly, color_rgb(pal.text), 2.0, 4.5, 1.0, true);
    }
}

fn draw_sparkline_braille(
    grid: &mut BrailleGrid,
    series: &[f64],
    lo: f64,
    hi: f64,
    spec: Option<&ProbeSpec>,
) {
    let w = (grid.width() - 1.0).max(1.0);
    let h = (grid.height() - 1.0).max(1.0);
    for step in [0.0, 0.5, 1.0] {
        grid.grid_hline(h * step, GRID, 4);
    }
    draw_threshold_lines(grid, h, lo, hi, spec);
    let denom = (series.len().saturating_sub(1)).max(1) as f64;
    let mut prev: Option<(f64, f64)> = None;
    for (i, &v) in series.iter().enumerate() {
        let px = i as f64 * w / denom;
        let py = h * (1.0 - ((v - lo) / (hi - lo)).clamp(0.0, 1.0));
        let ink = spec.map_or(MINT, |s| level_color(s.evaluate(v)));
        if let Some(a) = prev {
            grid.area_fill(a, (px, py), h, EDGE);
            grid.line(a, (px, py), ink, 4);
        }
        prev = Some((px, py));
    }
    if let Some((lx, ly)) = prev {
        grid.dot(lx, ly, TEXT, 5);
    }
}

fn draw_threshold_lines_gpu(fb: &mut PixelFb, h: f32, lo: f64, hi: f64, spec: Option<&ProbeSpec>) {
    let Some(spec) = spec else {
        return;
    };
    let pal = theme::pal();
    let warn = color_rgb(pal.warn);
    let crit = color_rgb(pal.alert);
    for (limit, rgb) in [
        (spec.warn_above, warn),
        (spec.warn_below, warn),
        (spec.crit_above, crit),
        (spec.crit_below, crit),
    ] {
        if let Some(v) = limit
            && v >= lo
            && v <= hi
        {
            let y = (h * (1.0 - ((v - lo) / (hi - lo)) as f32)) as usize;
            fb.hline_1px(y, rgb, 0.52, 3);
        }
    }
}

fn draw_threshold_lines(
    canvas: &mut BrailleGrid,
    h: f64,
    lo: f64,
    hi: f64,
    spec: Option<&ProbeSpec>,
) {
    let Some(spec) = spec else {
        return;
    };
    for (limit, color) in [
        (spec.warn_above, AMBER),
        (spec.warn_below, AMBER),
        (spec.crit_above, CORAL),
        (spec.crit_below, CORAL),
    ] {
        let Some(v) = limit else {
            continue;
        };
        if v < lo || v > hi {
            continue;
        }
        let y = h * (1.0 - (v - lo) / (hi - lo));
        canvas.grid_hline(y, color, 2);
    }
}

fn chart_bounds(series: &[f64], spec: Option<&ProbeSpec>) -> (f64, f64) {
    let (mut lo, mut hi) = bounds(series);
    if let Some(s) = spec {
        let span = (hi - lo).max(1.0);
        for limit in [s.warn_above, s.crit_above, s.warn_below, s.crit_below]
            .into_iter()
            .flatten()
        {
            if limit >= lo - span * 0.6 && limit <= hi + span * 0.6 {
                lo = lo.min(limit);
                hi = hi.max(limit);
            }
        }
    }
    (lo, hi)
}

fn bounds(series: &[f64]) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &v in series {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if (hi - lo).abs() < 1e-6 {
        (lo - 1.0, hi + 1.0)
    } else {
        (lo, hi)
    }
}

fn draw_footer(buf: &mut Buffer, r: Rect, series: &[f64], unit: &str, ascii: bool) {
    if series.is_empty() {
        return;
    }
    let (lo, hi) = bounds(series);
    let avg = series.iter().sum::<f64>() / series.len() as f64;
    let text = format!("MIN {lo:.1}  AVG {avg:.1}  MAX {hi:.1} {unit}");
    write_safe(buf, r, &text, fg(MUTED), ascii);
}

fn draw_rich_footer(buf: &mut Buffer, r: Rect, series: &[f64], unit: &str, ascii: bool) {
    if series.is_empty() {
        return;
    }
    let (lo, hi) = bounds(series);
    let avg = series.iter().sum::<f64>() / series.len() as f64;
    let mut sorted = series.to_vec();
    sorted.sort_by(f64::total_cmp);
    let p95_idx = ((sorted.len() as f64 * 0.95).ceil() as usize).saturating_sub(1);
    let p95 = sorted[p95_idx.min(sorted.len() - 1)];
    let text = format!(" MIN {lo:.1}   AVG {avg:.1}   P95 {p95:.1}   MAX {hi:.1} {unit}");
    write_safe(buf, r, &text, fg(MUTED), ascii);
}

fn write_safe(buf: &mut Buffer, r: Rect, text: &str, style: ratatui::style::Style, ascii: bool) {
    if ascii {
        write(buf, r, text, style);
    } else {
        theme::ellipsize(buf, r, text, style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_view_renders_across_sizes_and_ascii() {
        let spec = ProbeSpec {
            name: "API RTT".into(),
            unit: "ms".into(),
            warn_above: Some(50.0),
            crit_above: Some(80.0),
            ..ProbeSpec::default()
        };
        let snap = crate::probe::demo_snapshot(&spec, 7, 30);
        for (w, h, ascii) in [
            (1, 1, false),
            (24, 5, true),
            (64, 16, false),
            (160, 45, false),
            (160, 45, true),
        ] {
            let area = Rect::new(0, 0, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, Some(&spec), &snap, ascii);
            if ascii {
                assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
            }
        }
    }
}
