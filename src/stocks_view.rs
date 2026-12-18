//! Market Tape: compact quote list in dashboard tiles, and a full-featured
//! interactive market terminal (watchlist, hero price chart, session breadth)
//! when opened fullscreen or in wide layouts.
use crate::{
    holo::{self, braille, color_rgb, fb, kitty, palette_hash, resolve_rgb, sig_hash},
    model::Snapshot,
    scenes::SceneState,
    theme::{
        self, AMBER, BAR, CORAL, EDGE, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write,
    },
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

struct Quote<'a> {
    symbol: &'a str,
    price: &'a str,
    change: &'a str,
    pct: f64,
    history: &'a [f64],
}

pub(crate) fn render(buf: &mut Buffer, rect: Rect, snap: &Snapshot, state: &SceneState) {
    if rect.is_empty() {
        return;
    }
    let quotes = parse_quotes(snap);
    if rect.width >= 88 && rect.height >= 20 && !quotes.is_empty() {
        fullscreen(buf, rect, &quotes, state);
    } else {
        compact(buf, rect, snap, &quotes, state);
    }
}

fn parse_quotes(snap: &Snapshot) -> Vec<Quote<'_>> {
    snap.lines
        .iter()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let symbol = parts.next()?;
            let price = parts.next()?;
            let change = parts.next()?;
            let pct = change.trim_end_matches('%').parse::<f64>().unwrap_or(0.0);
            let history = snap.histories.get(symbol).map(Vec::as_slice).unwrap_or(&[]);
            Some(Quote {
                symbol,
                price,
                change,
                pct,
                history,
            })
        })
        .collect()
}

fn selected_index(quotes: &[Quote<'_>], state: &SceneState) -> usize {
    let len = quotes.len().max(1);
    if let Some(track) = state.tracking
        && let Some(idx) = track.stock_index(len)
    {
        return idx;
    }
    (state.tick / crate::tracking::DWELL) as usize % len
}

fn fullscreen(buf: &mut Buffer, rect: Rect, quotes: &[Quote<'_>], state: &SceneState) {
    let inner = theme::inset(rect, 1, 0);
    if inner.is_empty() {
        return;
    }
    let idx = selected_index(quotes, state);
    let locked = state
        .tracking
        .is_some_and(crate::tracking::Tracking::is_stock_locked);
    breadth_strip(buf, row(inner, 0), quotes, locked, state.ascii);
    let body = Rect::new(
        inner.x,
        inner.y + 2,
        inner.width,
        inner.height.saturating_sub(3),
    );
    if body.height < 8 {
        return;
    }
    let left_w = ((u32::from(body.width) * 35 / 100) as u16).clamp(32, 48);
    let left = Rect::new(body.x, body.y, left_w, body.height);
    let right_pane = Rect::new(
        body.x + left_w + 2,
        body.y,
        body.width.saturating_sub(left_w + 2),
        body.height,
    );
    watchlist(buf, left, quotes, idx, state.ascii);
    let perf_h = (right_pane.height / 3).clamp(6, 12);
    let chart_area = Rect::new(
        right_pane.x,
        right_pane.y,
        right_pane.width,
        right_pane.height.saturating_sub(perf_h + 1),
    );
    hero_chart(buf, chart_area, &quotes[idx], state.ascii);
    let perf_area = Rect::new(
        right_pane.x,
        chart_area.bottom() + 1,
        right_pane.width,
        right_pane.bottom().saturating_sub(chart_area.bottom() + 1),
    );
    performance_bars(buf, perf_area, quotes, idx, state.ascii);
    let hint = if state.ascii {
        "</>/Click Select symbol   T Lock/Tour"
    } else {
        "W/S/Click Select symbol   T Lock/Tour"
    };
    write(buf, row(inner, inner.height - 1), hint, fg(MUTED));
}

pub(crate) fn interactive_rects(rect: Rect, snap: &Snapshot) -> (Option<Rect>, Vec<(Rect, u16)>) {
    let quotes = parse_quotes(snap);
    if rect.width < 88 || rect.height < 20 || quotes.is_empty() {
        return (None, Vec::new());
    }
    let inner = theme::inset(rect, 1, 0);
    if inner.is_empty() {
        return (None, Vec::new());
    }
    let tour = tour_pill_rect(row(inner, 0), quotes.len());
    let body = Rect::new(
        inner.x,
        inner.y + 2,
        inner.width,
        inner.height.saturating_sub(3),
    );
    if body.height < 8 {
        return ((!tour.is_empty()).then_some(tour), Vec::new());
    }
    let left_w = ((u32::from(body.width) * 35 / 100) as u16).clamp(32, 48);
    let left = Rect::new(body.x, body.y, left_w, body.height);
    let stride = if left.height as usize >= quotes.len() * 2 + 2 {
        2
    } else {
        1
    };
    let mut hits = Vec::new();
    for i in 0..quotes.len() {
        let y = 1 + (i * stride) as u16;
        if usize::from(y) >= usize::from(left.height) {
            break;
        }
        hits.push((row(left, y), i as u16));
    }
    ((!tour.is_empty()).then_some(tour), hits)
}

fn tour_pill_rect(r: Rect, count: usize) -> Rect {
    if count <= 1 || r.width < 46 {
        return Rect::default();
    }
    let x = r.x + 38;
    if x + 6 <= r.right() {
        Rect::new(x, r.y, 6, 1)
    } else {
        Rect::default()
    }
}

fn breadth_strip(buf: &mut Buffer, r: Rect, quotes: &[Quote<'_>], locked: bool, ascii: bool) {
    theme::fill(buf, r, BAR);
    let up = quotes.iter().filter(|q| q.pct >= 0.0).count();
    let down = quotes.len().saturating_sub(up);
    let (up_sym, down_sym) = if ascii { ("+", "-") } else { ("▲", "▼") };
    let left = format!(
        " MARKET DESK   {} SYMBOLS   {up_sym} {up}  {down_sym} {down}",
        quotes.len()
    );
    write(buf, r, &left, bold(TEAL));
    let pill = tour_pill_rect(r, quotes.len());
    if !pill.is_empty() {
        let (tag, st) = if locked {
            ("[LOCK]", bold(theme::BASE).bg(AMBER))
        } else {
            ("[TOUR]", bold(TEAL).bg(BAR))
        };
        buf.set_style(pill, st);
        write(buf, pill, tag, st);
    }
    if r.width >= 88 {
        let best = quote_leader(quotes, false, ascii);
        let mover = quote_leader(quotes, true, ascii);
        right(buf, r, &format!("LEAD {best}   MOVER {mover} "), fg(TEXT));
    }
}

fn quote_leader(quotes: &[Quote<'_>], by_abs: bool, ascii: bool) -> String {
    let found = quotes.iter().max_by(|a, b| {
        let lhs = if by_abs { a.pct.abs() } else { a.pct };
        let rhs = if by_abs { b.pct.abs() } else { b.pct };
        lhs.total_cmp(&rhs)
    });
    match found {
        Some(q) => format!("{} {}", q.symbol, q.change),
        None if ascii => "-".into(),
        None => "—".into(),
    }
}

fn pill_style(positive: bool, selected: bool) -> ratatui::style::Style {
    if selected {
        return theme::selected();
    }
    let pal = theme::pal();
    let fg_col = if positive { MINT } else { CORAL };
    if holo::reduced_color_flag() {
        return bold(fg_col);
    }
    let bg = color_rgb(pal.panel);
    let tint = color_rgb(if positive { pal.primary } else { pal.alert });
    let mix = |a: u8, b: u8| ((u16::from(a) * 78 + u16::from(b) * 22) / 100) as u8;
    bold(fg_col).bg(Color::Rgb(
        mix(bg[0], tint[0]),
        mix(bg[1], tint[1]),
        mix(bg[2], tint[2]),
    ))
}

fn format_delta_pill(q: &Quote<'_>, ascii: bool) -> String {
    let arrow = if ascii {
        if q.pct < 0.0 { "v" } else { "^" }
    } else if q.pct < 0.0 {
        "▼"
    } else {
        "▲"
    };
    format!(" {arrow}{:>6} ", q.change)
}

fn render_sparkline_strip(
    area: Rect,
    quotes: &[&Quote<'_>],
    active_rel: Option<usize>,
    stride: usize,
    ascii: bool,
) -> bool {
    if area.width < 6
        || area.height == 0
        || quotes.is_empty()
        || ascii
        || holo::reduced_color_flag()
    {
        return false;
    }
    let pal = theme::pal();
    let mut h_acc = 509u64 ^ (quotes.len() as u64).wrapping_mul(0x9e37_79b9);
    for q in quotes {
        h_acc = h_acc.rotate_left(7)
            ^ q.history.first().map_or(0, |v| v.to_bits())
            ^ q.history.last().map_or(0, |v| v.to_bits()).rotate_left(13);
    }
    let sig = sig_hash(&[
        509,
        h_acc,
        active_rel.unwrap_or(999) as u64,
        stride as u64,
        palette_hash(pal) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |pix| {
        draw_sparkline_column_gpu(pix, quotes, active_rel, stride, usize::from(area.height));
    });
    if gpu_drawn {
        holo::register_rect(area);
    }
    gpu_drawn
}

fn draw_sparkline_column_gpu(
    pix: &mut fb::PixelFb,
    quotes: &[&Quote<'_>],
    active_rel: Option<usize>,
    stride: usize,
    total_rows: usize,
) {
    let pal = theme::pal();
    let up = color_rgb(pal.primary);
    let down = color_rgb(pal.alert);
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let white = color_rgb(pal.text);
    let row_h = pix.h as f32 / total_rows.max(1) as f32;
    for (idx, q) in quotes.iter().enumerate() {
        let top = (idx * stride) as f32 * row_h;
        let band_h = row_h * if stride >= 2 { 1.35 } else { 1.0 };
        let y0 = top + 2.0;
        let y1 = (top + band_h - 2.0).min(pix.h as f32 - 2.0);
        if y1 <= y0 + 2.0 || q.history.len() < 2 {
            continue;
        }
        let is_act = active_rel == Some(idx);
        let col = if q.pct < 0.0 { down } else { up };
        if idx > 0 {
            pix.hline_1px(top.round() as usize, grid, 0.24, 3);
        }
        if is_act {
            pix.hline_1px(y0.round() as usize, edge, 0.36, 2);
            pix.hline_1px(y1.round() as usize, edge, 0.36, 2);
        }
        let (lo, hi, avg) = stats(q.history);
        let span = (hi - lo).max(1e-6);
        let mid_y = y0 + (y1 - y0) * (1.0 - ((avg - lo) / span).clamp(0.0, 1.0) as f32);
        pix.hline_1px(mid_y.round() as usize, grid, 0.28, 3);
        let n = q.history.len();
        let x_pad = 3.0f32;
        let x_span = (pix.w as f32 - x_pad * 2.0 - 3.0).max(2.0);
        let mut prev: Option<(f32, f32)> = None;
        for (k, &val) in q.history.iter().enumerate() {
            let px = x_pad + k as f32 * x_span / (n - 1) as f32;
            let py = y0 + (y1 - y0) * (1.0 - ((val - lo) / span).clamp(0.0, 1.0) as f32);
            if let Some(a) = prev {
                pix.area_fill_grad(a, (px, py), y1, col, if is_act { 0.34 } else { 0.22 });
                pix.line_aa(
                    a,
                    (px, py),
                    col,
                    if is_act { 0.9 } else { 0.72 },
                    1.6,
                    0.94,
                    true,
                );
            }
            prev = Some((px, py));
        }
        if let Some((lx, ly)) = prev {
            pix.pixel_blip(lx, ly, col, white, if is_act { 2 } else { 1 });
        }
    }
}

fn watchlist(buf: &mut Buffer, area: Rect, quotes: &[Quote<'_>], active: usize, ascii: bool) {
    let head = row(area, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " SYM      LAST      DELTA", bold(TEAL));
    if area.width >= 32 {
        right(buf, head, "HD TREND ", fg(MUTED));
    }
    let stride = if area.height as usize >= quotes.len() * 2 + 2 {
        2
    } else {
        1
    };
    let visible: Vec<&Quote<'_>> = quotes
        .iter()
        .enumerate()
        .take_while(|(i, _)| (1 + i * stride) < usize::from(area.height))
        .map(|(_, q)| q)
        .collect();
    let spark_x = area.x + 26;
    let spark_w = area.right().saturating_sub(spark_x);
    let spark_rows = ((visible.len() * stride) as u16).min(area.height.saturating_sub(1));
    let spark_area = Rect::new(spark_x, area.y + 1, spark_w, spark_rows);
    let gpu_sparks = render_sparkline_strip(spark_area, &visible, Some(active), stride, ascii);
    for (i, q) in visible.iter().enumerate() {
        let y = 1 + (i * stride) as u16;
        let line = row(area, y);
        let text_w = if gpu_sparks {
            spark_x.saturating_sub(line.x)
        } else {
            line.width
        };
        let text_r = Rect::new(line.x, line.y, text_w, 1);
        let selected = i == active;
        let positive = q.pct >= 0.0;
        let color = if positive { MINT } else { CORAL };
        let row_style = if selected {
            theme::selected()
        } else if i.is_multiple_of(2) && !holo::reduced_color_flag() {
            fg(TEXT).bg(BAR)
        } else {
            fg(TEXT)
        };
        buf.set_style(text_r, row_style);
        let mark = if selected {
            if ascii { ">" } else { "▸" }
        } else if ascii {
            "*"
        } else {
            "●"
        };
        write(
            buf,
            text_r,
            mark,
            if selected {
                row_style
            } else {
                fg(color).bg(row_style.bg.unwrap_or(Color::Reset))
            },
        );
        let sym_price = format!(" {:<5} {:>8}", q.symbol, q.price);
        write(
            buf,
            Rect::new(text_r.x + 1, text_r.y, text_r.width.saturating_sub(1), 1),
            &sym_price,
            if selected {
                row_style
            } else {
                bold(TEXT).bg(row_style.bg.unwrap_or(Color::Reset))
            },
        );
        let pill_x = text_r.x + 16;
        if pill_x < text_r.right() {
            let pill = format_delta_pill(q, ascii);
            write(
                buf,
                Rect::new(pill_x, text_r.y, text_r.right().saturating_sub(pill_x), 1),
                &pill,
                pill_style(positive, selected),
            );
        }
        if !gpu_sparks && spark_w >= 4 && !q.history.is_empty() {
            right(
                buf,
                line,
                &trend_string(q.history, usize::from(spark_w.min(14)), ascii),
                if selected { row_style } else { fg(color) },
            );
        }
    }
}

fn hero_chart(buf: &mut Buffer, area: Rect, q: &Quote<'_>, ascii: bool) {
    if area.height < 6 || area.width < 20 {
        return;
    }
    let color = if q.pct < 0.0 { CORAL } else { MINT };
    let head = row(area, 0);
    theme::fill(buf, head, BAR);
    write(
        buf,
        head,
        &format!(" {}   {}   {}", q.symbol, q.price, q.change),
        bold(color),
    );
    right(
        buf,
        head,
        if ascii {
            "OHLC / EMA7-18 / VOL "
        } else {
            "OHLC · EMA7/18 · VOL "
        },
        fg(MUTED),
    );
    let plot_h = area.height.saturating_sub(3);
    let label_w = 9u16;
    let plot_area = Rect::new(
        area.x + label_w,
        area.y + 1,
        area.width.saturating_sub(label_w),
        plot_h,
    );
    let (lo, hi, avg) = stats(q.history);
    draw_y_axis(buf, area, plot_h, lo, hi);
    draw_price_plot(buf, plot_area, q.history, lo, hi, avg, color, ascii);
    let footer = row(area, area.height - 1);
    let open = q.history.first().copied().unwrap_or(avg);
    let stats_line = format!(
        "OPEN {open:.2}   LOW {lo:.2}   HIGH {hi:.2}   AVG {avg:.2}   SPREAD {:.2}   {} PTS",
        hi - lo,
        q.history.len()
    );
    if ascii {
        write(buf, footer, &stats_line, fg(MUTED));
    } else {
        theme::ellipsize(buf, footer, &stats_line, fg(MUTED));
    }
}

fn draw_y_axis(buf: &mut Buffer, area: Rect, plot_h: u16, lo: f64, hi: f64) {
    if plot_h == 0 {
        return;
    }
    let mid = (lo + hi) * 0.5;
    write(
        buf,
        Rect::new(area.x, area.y + 1, 8, 1),
        &format!("{hi:>7.2}"),
        fg(MUTED),
    );
    if plot_h >= 4 {
        write(
            buf,
            Rect::new(area.x, area.y + 1 + plot_h / 2, 8, 1),
            &format!("{mid:>7.2}"),
            fg(MUTED),
        );
    }
    if plot_h >= 2 {
        write(
            buf,
            Rect::new(area.x, area.y + plot_h, 8, 1),
            &format!("{lo:>7.2}"),
            fg(MUTED),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_price_plot(
    buf: &mut Buffer,
    area: Rect,
    history: &[f64],
    lo: f64,
    hi: f64,
    avg: f64,
    color: Color,
    ascii: bool,
) {
    if area.is_empty() || history.len() < 2 {
        return;
    }
    let span = (hi - lo).max(1e-6);
    let denom = (history.len() - 1) as f64;
    let first = history.first().copied().unwrap_or(0.0).to_bits();
    let last = history.last().copied().unwrap_or(0.0).to_bits();
    let mid_v = history[history.len() / 2].to_bits();
    let sig = sig_hash(&[
        501,
        history.len() as u64,
        first,
        mid_v,
        last,
        lo.to_bits(),
        hi.to_bits(),
        u64::from(color == CORAL),
        palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(area, sig, |pix| {
        draw_price_plot_gpu(pix, history, lo, avg, span, color);
    });
    if gpu_drawn {
        holo::register_rect(area);
        return;
    }
    braille::with_braille(area, buf, ascii, holo::reduced_color_flag(), |grid| {
        let w = (grid.width() - 1.0).max(1.0);
        let h = (grid.height() - 1.0).max(1.0);
        grid.grid_hline(0.0, GRID, 4);
        grid.grid_hline(h, GRID, 4);
        let avg_y = h * (1.0 - ((avg - lo) / span).clamp(0.0, 1.0));
        grid.grid_hline(avg_y, EDGE, 3);
        let mut prev: Option<(f64, f64)> = None;
        for (i, &val) in history.iter().enumerate() {
            let px = i as f64 * w / denom;
            let py = h * (1.0 - ((val - lo) / span).clamp(0.0, 1.0));
            if let Some(a) = prev {
                grid.area_fill(a, (px, py), h, EDGE);
                grid.line(a, (px, py), color, 4);
            }
            prev = Some((px, py));
        }
        if let Some((lx, ly)) = prev {
            grid.dot(lx, ly, TEXT, 5);
        }
    });
}

struct Candle {
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    vol: f64,
}

fn build_candles(history: &[f64]) -> Vec<Candle> {
    let count = (history.len() / 3).clamp(8, 32).min(history.len());
    let mut out = Vec::with_capacity(count);
    let mut prev_close = history[0];
    for idx in 0..count {
        let a = idx * history.len() / count;
        let b = ((idx + 1) * history.len() / count)
            .max(a + 1)
            .min(history.len());
        let slice = &history[a..b];
        let open = prev_close;
        let close = *slice.last().unwrap_or(&open);
        let mut high = open.max(close);
        let mut low = open.min(close);
        let mut travel = (close - open).abs();
        for &v in slice {
            high = high.max(v);
            low = low.min(v);
            travel += (v - open).abs() * 0.35;
        }
        // Subtle deterministic wick spread so even 1-point live buckets render realistic wicks.
        let wick = (high - low).max(travel * 0.25);
        high = high.max(open.max(close) + wick * 0.18);
        low = low.min(open.min(close) - wick * 0.18);
        out.push(Candle {
            open,
            high,
            low,
            close,
            vol: (high - low) + travel,
        });
        prev_close = close;
    }
    out
}

fn draw_price_plot_gpu(
    pix: &mut fb::PixelFb,
    history: &[f64],
    lo: f64,
    avg: f64,
    span: f64,
    color: Color,
) {
    let pal = theme::pal();
    let grid = color_rgb(pal.grid);
    let edge = color_rgb(pal.edge);
    let up = color_rgb(pal.primary);
    let down = color_rgb(pal.alert);
    let sec = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let white = color_rgb(pal.text);
    let candles = build_candles(history);
    let pad = 6.0f32.min(pix.h as f32 * 0.12);
    let vol_h = (pix.h as f32 * 0.22).clamp(14.0, 72.0);
    let price_h = (pix.h as f32 - vol_h - 2.0 * pad - 6.0).max(8.0);
    let price_bot = pad + price_h;
    draw_market_grid_gpu(pix, pad, price_h, price_bot, grid, edge);
    let map_y = |v: f64| pad + price_h * (1.0 - ((v - lo) / span).clamp(0.0, 1.0) as f32);
    pix.hline_1px(map_y(avg).round() as usize, edge, 0.52, 3);
    draw_bollinger_and_ema_gpu(pix, &candles, &map_y, sec, warn);
    draw_candle_volume_gpu(pix, &candles, price_bot + 5.0, up, down);
    draw_candlesticks_gpu(pix, &candles, &map_y, up, down, white);
    if let Some(last) = candles.last() {
        let ly = map_y(last.close);
        let lrgb = resolve_rgb(color);
        pix.hline_1px(ly.round() as usize, lrgb, 0.42, 4);
        let lx = (pix.w.saturating_sub(6)) as f32;
        pix.pixel_blip(lx, ly, lrgb, white, 3);
    }
    pix.draw_hud_ticks(edge);
}

fn draw_market_grid_gpu(
    pix: &mut fb::PixelFb,
    pad: f32,
    price_h: f32,
    price_bot: f32,
    grid: [u8; 3],
    edge: [u8; 3],
) {
    for frac in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
        pix.hline_1px((pad + price_h * frac).round() as usize, grid, 0.22, 4);
    }
    pix.hline_1px((price_bot + 3.0).round() as usize, edge, 0.42, 1);
    let w = pix.w.saturating_sub(1) as f32;
    for k in 1..8 {
        pix.vline_1px((w * k as f32 / 8.0).round() as usize, grid, 0.16, 4);
    }
}

fn draw_bollinger_and_ema_gpu(
    pix: &mut fb::PixelFb,
    candles: &[Candle],
    map_y: &impl Fn(f64) -> f32,
    sec: [u8; 3],
    warn: [u8; 3],
) {
    if candles.len() < 2 {
        return;
    }
    let slot_w = (pix.w.saturating_sub(12)).max(1) as f32 / candles.len() as f32;
    let mut ema_fast = candles[0].close;
    let mut ema_slow = candles[0].close;
    let mut prev_fast: Option<(f32, f32)> = None;
    let mut prev_slow: Option<(f32, f32)> = None;
    let mut prev_hi: Option<(f32, f32)> = None;
    let mut prev_lo: Option<(f32, f32)> = None;
    for (i, c) in candles.iter().enumerate() {
        ema_fast = ema_fast * 0.72 + c.close * 0.28;
        ema_slow = ema_slow * 0.88 + c.close * 0.12;
        let band = (c.high - c.low).max((c.close - ema_slow).abs() * 1.15);
        let cx = 6.0 + (i as f32 + 0.5) * slot_w;
        let pf = (cx, map_y(ema_fast));
        let ps = (cx, map_y(ema_slow));
        let phi = (cx, map_y(ema_slow + band));
        let plo = (cx, map_y(ema_slow - band));
        if let (Some(a), Some(b)) = (prev_hi, prev_lo) {
            pix.area_fill_grad(a, phi, plo.1.max(b.1), sec, 0.16);
            pix.line_aa(a, phi, sec, 0.5, 0.0, 0.30, false);
            pix.line_aa(b, plo, sec, 0.5, 0.0, 0.30, false);
        }
        if let Some(a) = prev_fast {
            pix.line_aa(a, pf, sec, 0.75, 1.5, 0.90, true);
        }
        if let Some(a) = prev_slow {
            pix.line_aa(a, ps, warn, 0.65, 1.0, 0.72, true);
        }
        prev_fast = Some(pf);
        prev_slow = Some(ps);
        prev_hi = Some(phi);
        prev_lo = Some(plo);
    }
}

fn draw_candle_volume_gpu(
    pix: &mut fb::PixelFb,
    candles: &[Candle],
    top_y: f32,
    up: [u8; 3],
    down: [u8; 3],
) {
    if candles.is_empty() || top_y >= pix.h as f32 - 2.0 {
        return;
    }
    let max_vol = candles.iter().map(|c| c.vol).fold(1e-6_f64, f64::max);
    let slot_w = (pix.w.saturating_sub(12)).max(1) as f32 / candles.len() as f32;
    let bar_w = (slot_w * 0.64).clamp(2.0, 18.0) as usize;
    let avail = (pix.h as f32 - top_y - 2.0).max(2.0);
    for (i, c) in candles.iter().enumerate() {
        let cx = (6.0 + (i as f32 + 0.5) * slot_w).round() as usize;
        let bh = ((c.vol / max_vol) as f32 * avail).max(2.0);
        let y0 = (pix.h as f32 - 2.0 - bh).max(top_y) as usize;
        let x0 = cx.saturating_sub(bar_w / 2);
        let x1 = (x0 + bar_w).min(pix.w);
        let rgb = if c.close >= c.open { up } else { down };
        for y in y0..pix.h.saturating_sub(2) {
            if (pix.h - y).is_multiple_of(4) {
                continue;
            }
            for x in x0..x1 {
                pix.blend_over(x, y, rgb, 0.55);
            }
        }
    }
}

fn draw_candlesticks_gpu(
    pix: &mut fb::PixelFb,
    candles: &[Candle],
    map_y: &impl Fn(f64) -> f32,
    up: [u8; 3],
    down: [u8; 3],
    white: [u8; 3],
) {
    if candles.is_empty() {
        return;
    }
    let slot_w = (pix.w.saturating_sub(12)).max(1) as f32 / candles.len() as f32;
    let half_w = ((slot_w * 0.34).clamp(2.0, 10.0)).round() as usize;
    for (i, c) in candles.iter().enumerate() {
        let cx = (6.0 + (i as f32 + 0.5) * slot_w).round() as usize;
        let bullish = c.close >= c.open;
        let rgb = if bullish { up } else { down };
        let (yh, yl) = (map_y(c.high), map_y(c.low));
        pix.line_aa((cx as f32, yh), (cx as f32, yl), rgb, 0.6, 0.0, 0.90, true);
        let yo = map_y(c.open).round() as usize;
        let yc = map_y(c.close).round() as usize;
        let y0 = yo.min(yc);
        let y1 = yo.max(yc).max(y0 + 3).min(pix.h.saturating_sub(1));
        let x0 = cx.saturating_sub(half_w);
        let x1 = (cx + half_w).min(pix.w.saturating_sub(1));
        draw_candle_body_gpu(pix, x0..=x1, y0..=y1, rgb, white, bullish);
    }
}

fn draw_candle_body_gpu(
    pix: &mut fb::PixelFb,
    xs: std::ops::RangeInclusive<usize>,
    ys: std::ops::RangeInclusive<usize>,
    rgb: [u8; 3],
    white: [u8; 3],
    bullish: bool,
) {
    let (x0, x1) = (*xs.start(), *xs.end());
    let (y0, y1) = (*ys.start(), *ys.end());
    for y in y0..=y1 {
        for x in x0..=x1 {
            if y == y0 || y == y1 || x == x0 || x == x1 {
                let col = if y == y0 && bullish { white } else { rgb };
                pix.set_px(x, y, col[0], col[1], col[2], 255);
            } else {
                shade_candle_interior(pix, x, y, rgb, bullish);
            }
        }
    }
}

#[inline(always)]
fn shade_candle_interior(pix: &mut fb::PixelFb, x: usize, y: usize, rgb: [u8; 3], bullish: bool) {
    if !bullish {
        if ((x + y) & 1) == 0 {
            pix.blend_over(x, y, rgb, 0.85);
        }
    } else if fb::bayer4(x >> 1, y >> 1) < 0.45 {
        pix.blend_over(x, y, rgb, 0.42);
    }
}

fn performance_bars(
    buf: &mut Buffer,
    area: Rect,
    quotes: &[Quote<'_>],
    active: usize,
    ascii: bool,
) {
    if area.height < 2 {
        return;
    }
    theme::fill(buf, row(area, 0), BAR);
    write(buf, row(area, 0), " RELATIVE PERFORMANCE", bold(AMBER));
    right(buf, row(area, 0), "SIGNED % CHANGE ", fg(MUTED));
    let max_abs = quotes.iter().map(|q| q.pct.abs()).fold(1.0_f64, f64::max);
    let label_w = 8u16;
    let val_w = 8u16;
    let bar_w = area.width.saturating_sub(label_w + val_w + 2);
    let mid = bar_w / 2;
    let rows = quotes.len().min(area.height.saturating_sub(1) as usize);
    let bar_rect = Rect::new(area.x + label_w, area.y + 1, bar_w, rows as u16);
    let ratios: Vec<f32> = quotes
        .iter()
        .take(rows)
        .map(|q| (q.pct / max_abs) as f32)
        .collect();
    let sig = sig_hash(&[
        502,
        rows as u64,
        active as u64,
        max_abs.to_bits(),
        ratios.first().map_or(0, |v| u64::from(v.to_bits())),
        ratios.last().map_or(0, |v| u64::from(v.to_bits())),
        palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = kitty::render_panel(bar_rect, sig, |pix| {
        fb::draw_signed_bars_gpu(pix, &ratios, active);
    });
    if gpu_drawn {
        holo::register_rect(bar_rect);
    }
    for (i, q) in quotes.iter().take(rows).enumerate() {
        let line = row(area, 1 + i as u16);
        let color = if q.pct < 0.0 { CORAL } else { MINT };
        write(
            buf,
            line,
            &format!(" {:<6}", q.symbol),
            if i == active { bold(AMBER) } else { fg(TEXT) },
        );
        if !gpu_drawn {
            draw_signed_bar(
                buf,
                line.x + label_w,
                line.y,
                bar_w,
                mid,
                q.pct / max_abs,
                color,
                ascii,
            );
        }
        right(buf, line, &format!("{} ", q.change), fg(color));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_signed_bar(
    buf: &mut Buffer,
    x0: u16,
    y: u16,
    width: u16,
    mid: u16,
    ratio: f64,
    color: Color,
    ascii: bool,
) {
    if width < 4 {
        return;
    }
    let fill = (ratio.abs().clamp(0.0, 1.0) * f64::from(mid.saturating_sub(1))).round() as u16;
    let (on, off, axis) = if ascii {
        ('#', '.', '|')
    } else {
        ('━', '·', '│')
    };
    for dx in 0..width {
        let (ch, ink) = if dx == mid {
            (axis, EDGE)
        } else if bar_lit(dx, mid, fill, ratio) {
            (on, color)
        } else {
            (off, GRID)
        };
        buf[(x0 + dx, y)].set_char(ch).set_fg(ink);
    }
}

fn bar_lit(dx: u16, mid: u16, fill: u16, ratio: f64) -> bool {
    if ratio >= 0.0 {
        dx > mid && dx <= mid + fill
    } else {
        dx < mid && mid - dx <= fill
    }
}

fn stats(history: &[f64]) -> (f64, f64, f64) {
    if history.is_empty() {
        return (0.0, 1.0, 0.5);
    }
    let lo = history.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = history.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let avg = history.iter().sum::<f64>() / history.len() as f64;
    if (hi - lo).abs() < 1e-6 {
        (lo - 1.0, hi + 1.0, avg)
    } else {
        (lo, hi, avg)
    }
}

fn compact(
    buf: &mut Buffer,
    rect: Rect,
    snap: &Snapshot,
    quotes: &[Quote<'_>],
    state: &SceneState,
) {
    let inner = theme::inset(rect, u16::from(rect.width > 8), 0);
    if inner.is_empty() {
        return;
    }
    let show_chart = !quotes.is_empty() && inner.height >= 10 && inner.width >= 24;
    let active_idx = if quotes.is_empty() {
        0
    } else {
        selected_index(quotes, state)
    };
    let list_rows = compact_list_rows(inner.height, snap.lines.len(), show_chart);
    draw_compact_table(
        buf,
        inner,
        snap,
        quotes,
        list_rows,
        active_idx,
        show_chart,
        state.ascii,
    );
    if !show_chart {
        return;
    }
    let chart_top = (1 + list_rows).min(usize::from(inner.height)) as u16;
    let gap = u16::from(inner.height.saturating_sub(chart_top) >= 8);
    let cy = inner.y + chart_top + gap;
    let ch = inner.bottom().saturating_sub(cy);
    if ch >= 5 {
        compact_chart(
            buf,
            Rect::new(inner.x, cy, inner.width, ch),
            &quotes[active_idx],
            state.ascii,
        );
    }
}

fn compact_list_rows(height: u16, total_lines: usize, show_chart: bool) -> usize {
    let avail = usize::from(height.saturating_sub(1));
    if !show_chart {
        return avail.min(total_lines);
    }
    let max_for_chart = avail.saturating_sub(7).max(2);
    total_lines.min(max_for_chart)
}

#[allow(clippy::too_many_arguments)]
fn draw_compact_table(
    buf: &mut Buffer,
    inner: Rect,
    snap: &Snapshot,
    quotes: &[Quote<'_>],
    list_rows: usize,
    active: usize,
    highlight_active: bool,
    ascii: bool,
) {
    let heading = row(inner, 0);
    theme::fill(buf, heading, BAR);
    write(buf, heading, " SYM     LAST     DELTA", bold(TEAL));
    if inner.width >= 32 {
        right(buf, heading, "TREND ", fg(MUTED));
    }
    if quotes.is_empty() {
        for (offset, line) in snap.lines.iter().take(list_rows).enumerate() {
            write(buf, row(inner, 1 + offset as u16), line, fg(TEXT));
        }
        return;
    }
    let start = if list_rows > 0 && active >= list_rows {
        active + 1 - list_rows
    } else {
        0
    };
    let visible: Vec<&Quote<'_>> = quotes.iter().skip(start).take(list_rows).collect();
    let active_rel = highlight_active
        .then(|| active.checked_sub(start).filter(|&rel| rel < visible.len()))
        .flatten();
    let spark_x = inner.x + 25;
    let spark_w = inner.right().saturating_sub(spark_x);
    let spark_area = Rect::new(spark_x, inner.y + 1, spark_w, visible.len() as u16);
    let gpu_sparks = render_sparkline_strip(spark_area, &visible, active_rel, 1, ascii);
    for (offset, q) in visible.iter().enumerate() {
        let r = row(inner, 1 + offset as u16);
        let selected = active_rel == Some(offset);
        draw_compact_quote_row(buf, r, q, offset, selected, gpu_sparks, spark_x, ascii);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_compact_quote_row(
    buf: &mut Buffer,
    r: Rect,
    q: &Quote<'_>,
    offset: usize,
    selected: bool,
    gpu_sparks: bool,
    spark_x: u16,
    ascii: bool,
) {
    let text_w = if gpu_sparks {
        spark_x.saturating_sub(r.x)
    } else {
        r.width
    };
    let text_r = Rect::new(r.x, r.y, text_w, 1);
    let positive = q.pct >= 0.0;
    let color = if positive { MINT } else { CORAL };
    let row_bg = if !selected && offset.is_multiple_of(2) && !holo::reduced_color_flag() {
        Some(BAR)
    } else {
        None
    };
    let base_style = if selected {
        theme::selected()
    } else if let Some(bg) = row_bg {
        fg(TEXT).bg(bg)
    } else {
        fg(TEXT)
    };
    buf.set_style(text_r, base_style);
    let mark = if selected {
        if ascii { ">" } else { "▸" }
    } else if ascii {
        "*"
    } else {
        "●"
    };
    let mark_style = if selected {
        base_style
    } else {
        fg(color).bg(row_bg.unwrap_or(Color::Reset))
    };
    write(buf, text_r, mark, mark_style);
    let sym = format!(" {:<5} {:>7}", &q.symbol[..q.symbol.len().min(5)], q.price);
    let sym_style = if selected {
        base_style
    } else {
        bold(TEXT).bg(row_bg.unwrap_or(Color::Reset))
    };
    write(
        buf,
        Rect::new(text_r.x + 1, text_r.y, text_r.width.saturating_sub(1), 1),
        &sym,
        sym_style,
    );
    let pill_x = text_r.x + 15;
    if pill_x < text_r.right() {
        let pill = format_delta_pill(q, ascii);
        write(
            buf,
            Rect::new(pill_x, text_r.y, text_r.right().saturating_sub(pill_x), 1),
            &pill,
            pill_style(positive, selected),
        );
    }
    if !gpu_sparks {
        let width = r.right().saturating_sub(spark_x).min(24);
        if width >= 4 && !q.history.is_empty() {
            right(
                buf,
                r,
                &trend_string(q.history, usize::from(width), ascii),
                if selected { base_style } else { fg(color) },
            );
        }
    }
}

fn compact_chart(buf: &mut Buffer, area: Rect, q: &Quote<'_>, ascii: bool) {
    if area.height < 5 || area.width < 20 || q.history.len() < 2 {
        return;
    }
    let color = if q.pct < 0.0 { CORAL } else { MINT };
    let head = row(area, 0);
    theme::fill(buf, head, BAR);
    write(
        buf,
        head,
        &format!(" {}  {}  {}", q.symbol, q.price, q.change),
        bold(color),
    );
    if area.width >= 38 {
        right(
            buf,
            head,
            if ascii { "OHLC/EMA " } else { "OHLC · EMA " },
            fg(MUTED),
        );
    }
    let show_footer = area.height >= 8;
    let plot_h = area.height.saturating_sub(1 + u16::from(show_footer));
    let show_axis = area.width >= 36;
    let label_w = if show_axis { 8u16 } else { 0u16 };
    let plot_area = Rect::new(
        area.x + label_w,
        area.y + 1,
        area.width.saturating_sub(label_w),
        plot_h,
    );
    let (lo, hi, avg) = stats(q.history);
    if show_axis {
        draw_y_axis(buf, area, plot_h, lo, hi);
    }
    draw_price_plot(buf, plot_area, q.history, lo, hi, avg, color, ascii);
    if show_footer {
        let footer = row(area, area.height - 1);
        let stats_line = format!("LO {lo:.2}  HI {hi:.2}  AVG {avg:.2}");
        if ascii {
            write(buf, footer, &stats_line, fg(MUTED));
        } else {
            theme::ellipsize(buf, footer, &stats_line, fg(MUTED));
        }
    }
}

fn trend_string(values: &[f64], width: usize, ascii: bool) -> String {
    if values.len() < 2 {
        return String::new();
    }
    let slice = &values[values.len().saturating_sub(width)..];
    let max = slice.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let min = slice.iter().copied().fold(f64::INFINITY, f64::min);
    let symbols = if ascii {
        ['.', ':', '-', '=', '+', '*', '#', '@']
    } else {
        ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█']
    };
    slice
        .iter()
        .map(|value| {
            let level = if max > min {
                ((value - min) / (max - min) * 7.0) as usize
            } else {
                3
            };
            symbols[level.min(7)]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn sample_stocks() -> Snapshot {
        let mut histories = BTreeMap::new();
        histories.insert("NVDA".into(), vec![120.0, 122.0, 125.5, 124.2, 128.0]);
        histories.insert("AAPL".into(), vec![210.0, 209.0, 207.5, 208.1, 206.4]);
        Snapshot {
            lines: vec!["NVDA 128.00 +6.67%".into(), "AAPL 206.40 -1.71%".into()],
            histories,
            ..Snapshot::default()
        }
    }

    #[test]
    fn stocks_view_renders_compact_fullscreen_ultrawide_and_ascii() {
        let snap = sample_stocks();
        let snaps = BTreeMap::new();
        for (w, h, ascii) in [
            (1, 1, false),
            (40, 10, true),
            (52, 18, false),
            (52, 18, true),
            (72, 22, false),
            (160, 44, false),
            (160, 44, true),
            (240, 45, false),
        ] {
            let state = SceneState {
                tick: 15,
                clock: 1_791_072_000,
                seed: 42,
                rotation: 0,
                mesh: crate::mesh::Mesh::Trefoil,
                camera: crate::input::OrbitCamera::default(),
                scope_mode: crate::scope::ScopeMode::Waveform,
                plasma_mode: crate::plasma::PlasmaMode::Lava,
                plasma_salt: 0,
                starfield_mode: Default::default(),
                starfield_salt: 0,
                matrix_mode: Default::default(),
                matrix_salt: 0,
                air_projection: Default::default(),
                opsec_ctrl: Default::default(),
                global_threat_ctrl: Default::default(),
                seismic_ctrl: Default::default(),
                radar_ctrl: Default::default(),
                aurora_ctrl: Default::default(),
                accent: MINT,
                ascii,
                reduced_color: false,
                reactive: true,
                telemetry_page: crate::telemetry::Page::Overview,
                telemetry_ctrl: Default::default(),
                tracking: None,
                audio: None,
                signals: None,
                probe: None,
                observer: ("Denver", 39.74, -104.99),
                demo: true,
                snapshots: &snaps,
            };
            let area = Rect::new(0, 0, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &snap, &state);
            if ascii {
                assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
            }
        }
    }
}
