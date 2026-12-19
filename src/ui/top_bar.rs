//! Slim 1–2 row zero-top-padding HOLOCORE top bar & pluggable usage HUD renderer.
use crate::{
    ai_usage::{AiFeedStatus, AiLane, AiQuota, AiSubPool, AiUsageSnapshot, AiUsageState, fmt_age},
    config::{TopBarConfig, TopBarModule, TopBarStyle},
    layout::{HitMap, HitTarget},
    model::Mode,
    palette::ThemeId,
    theme::{self, AMBER, BAR, BASE, CORAL, EDGE, GRID, MINT, MUTED, TEAL, TEXT, bold, fg},
    ui::ViewState,
};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Span,
};

const NIGHT_BG: Color = ThemeId::PhosphorMint.palette().night_bg;
const FRAC_BLOCKS: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
const VERT_BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
const ASCII_LEVELS: [char; 4] = ['.', ':', '=', '#'];
const MIN_SPACER_GAP: u16 = 2;

/// Returns the number of rows (`0..=2`) consumed by the top bar for `area`.
pub fn height(area: Rect, state: &ViewState) -> u16 {
    if area.width < 20 || area.height < 8 {
        return 0;
    }
    height_for_config(area, &state.config.top_bar, state.config.ticker)
}

pub fn height_for_config(area: Rect, cfg: &TopBarConfig, ticker_on: bool) -> u16 {
    match cfg.style {
        TopBarStyle::Off => 0,
        TopBarStyle::Compact => 1,
        TopBarStyle::Dual => {
            if area.height >= 12 && row2_has_visible(cfg, ticker_on) {
                2
            } else {
                1
            }
        }
        TopBarStyle::Auto => {
            if area.width >= 116 && area.height >= 28 && row2_has_visible(cfg, ticker_on) {
                2
            } else {
                1
            }
        }
    }
}

fn row2_has_visible(cfg: &TopBarConfig, ticker_on: bool) -> bool {
    cfg.row2.iter().any(|&m| module_enabled(m, cfg, ticker_on))
}

fn row2_has_non_ai(cfg: &TopBarConfig, ticker_on: bool) -> bool {
    cfg.row2
        .iter()
        .any(|&m| !m.is_ai() && module_enabled(m, cfg, ticker_on))
}

fn module_enabled(m: TopBarModule, cfg: &TopBarConfig, ticker_on: bool) -> bool {
    m != TopBarModule::Spacer
        && (!m.is_ai() || cfg.ai_usage)
        && (m != TopBarModule::Ticker || ticker_on)
}

/// Renders the live top bar at `area.y` and registers any clickable targets in `hits`.
pub fn render(frame: &mut Frame, area: Rect, state: &ViewState, hits: &mut HitMap) -> u16 {
    let rows = height(area, state);
    if rows == 0 {
        return 0;
    }
    let ctx = BarContext::from_state(state);
    render_with_ctx(frame.buffer_mut(), area, rows, &ctx, Some(hits));
    rows
}

/// Inputs for rendering a faithful candidate preview inside Settings → Top Bar.
pub struct PreviewContext<'a> {
    pub term_area: Rect,
    pub config: &'a crate::config::Config,
    pub dashboard: usize,
    pub mode: Mode,
    pub ai_usage: &'a AiUsageState,
}

/// Renders a non-interactive candidate preview inside Settings → Top Bar.
pub fn render_preview(frame: &mut Frame, area: Rect, pctx: &PreviewContext<'_>) -> u16 {
    let cfg = &pctx.config.top_bar;
    if area.is_empty() || area.width < 12 || cfg.style == TopBarStyle::Off {
        return 0;
    }
    let rows = height_for_config(pctx.term_area, cfg, pctx.config.ticker).min(area.height);
    if rows == 0 {
        return 0;
    }
    let dash = pctx.config.dashboards.get(pctx.dashboard);
    let ctx = BarContext {
        cfg,
        ticker_on: pctx.config.ticker,
        ticker_line: "[INFO · THREAT] NetAPI feed: 33,849 compromised IPs across 14 regions",
        dashboard_idx: pctx.dashboard,
        dashboard_total: pctx.config.dashboards.len().max(1),
        dashboard_name: dash.map_or("Control wall", |d| d.name.as_str()),
        theme_short: pctx.config.theme.short(),
        layout_short: dash.map_or(crate::layout::DeskLayout::ControlDesk.short(), |d| {
            d.layout.short()
        }),
        mode: pctx.mode,
        clock: pctx
            .ai_usage
            .snapshot
            .as_ref()
            .map_or(1_791_124_329, |s| s.updated_at),
        tick: 90,
        paused: false,
        ascii: pctx.config.ascii,
        drive: 0.42,
        vitality: 0.42,
        audio_active: false,
        audio_bands: [0.3, 0.5, 0.7, 0.4],
        ai_usage: pctx.ai_usage,
    };
    let buf = frame.buffer_mut();
    render_with_ctx(buf, area, rows, &ctx, None);
    if pctx.config.reduced_color {
        apply_reduced_color(buf, Rect::new(area.x, area.y, area.width, rows));
    }
    rows
}

struct BarContext<'a> {
    cfg: &'a TopBarConfig,
    ticker_on: bool,
    ticker_line: &'a str,
    dashboard_idx: usize,
    dashboard_total: usize,
    dashboard_name: &'a str,
    theme_short: &'static str,
    layout_short: &'static str,
    mode: Mode,
    clock: u64,
    tick: u64,
    paused: bool,
    ascii: bool,
    drive: f32,
    vitality: f32,
    audio_active: bool,
    audio_bands: [f32; 4],
    ai_usage: &'a AiUsageState,
}

impl<'a> BarContext<'a> {
    fn from_state(state: &'a ViewState) -> Self {
        let dash = state.config.dashboards.get(state.dashboard);
        let audio = &state.signals.audio;
        Self {
            cfg: &state.config.top_bar,
            ticker_on: state.config.ticker,
            ticker_line: state.signals.ticker_line.as_str(),
            dashboard_idx: state.dashboard,
            dashboard_total: state.config.dashboards.len().max(1),
            dashboard_name: dash.map_or("Control wall", |d| d.name.as_str()),
            theme_short: state.config.theme.short(),
            layout_short: state.layout().short(),
            mode: state.mode,
            clock: state.clock(),
            tick: state.tick,
            paused: state.paused,
            ascii: state.ascii,
            drive: state.signals.drive,
            vitality: state.signals.host.vitality,
            audio_active: audio.active,
            audio_bands: [audio.bass, audio.mid, audio.treble, audio.beat_env],
            ai_usage: &state.ai_usage,
        }
    }

    fn snap(&self) -> Option<&'a AiUsageSnapshot> {
        self.cfg
            .ai_usage
            .then_some(self.ai_usage.snapshot.as_ref())
            .flatten()
    }

    fn caution_color(&self) -> Color {
        if self.ticker_line.starts_with("[CRIT") || self.ai_usage.is_critical() {
            CORAL
        } else if self.ticker_line.starts_with("[WARN")
            || self.ai_usage.is_low_quota()
            || self.ai_usage.status == AiFeedStatus::Stale
        {
            AMBER
        } else if self.snap().is_some_and(|s| s.active_workers > 0) {
            TEAL
        } else {
            MINT
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lod {
    Full,
    Compact,
    Micro,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotKind {
    Module(TopBarModule),
    AiCapsule,
    StandbyBadge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowItem {
    Slot(SlotKind),
    Spacer,
}

#[derive(Clone, Debug)]
struct StyledRun {
    text: String,
    style: Style,
    hit: Option<HitTarget>,
}

#[derive(Clone, Debug, Default)]
struct RenderedModule {
    runs: Vec<StyledRun>,
    width: u16,
}

impl RenderedModule {
    fn push(&mut self, text: impl Into<String>, style: Style) {
        self.push_inner(text.into(), style, None);
    }

    fn push_hit(&mut self, text: impl Into<String>, style: Style, hit: HitTarget) {
        self.push_inner(text.into(), style, Some(hit));
    }

    fn push_inner(&mut self, text: String, style: Style, hit: Option<HitTarget>) {
        let w = cell_width(&text);
        if w == 0 {
            return;
        }
        self.width = self.width.saturating_add(w);
        self.runs.push(StyledRun { text, style, hit });
    }

    fn is_empty(&self) -> bool {
        self.width == 0
    }
}

fn render_with_ctx(
    buf: &mut Buffer,
    area: Rect,
    rows: u16,
    ctx: &BarContext<'_>,
    mut hits: Option<&mut HitMap>,
) {
    let row0 = Rect::new(area.x, area.y, area.width, 1);
    let items0 = build_row0_items(ctx, rows == 1);
    render_row(buf, row0, &items0, BAR, true, ctx, hits.as_deref_mut());
    if rows >= 2 && area.height >= 2 {
        let row1 = Rect::new(area.x, area.y + 1, area.width, 1);
        render_row1(buf, row1, ctx, hits);
    }
}

fn render_row1(buf: &mut Buffer, rect: Rect, ctx: &BarContext<'_>, hits: Option<&mut HitMap>) {
    let has_non_ai = row2_has_non_ai(ctx.cfg, ctx.ticker_on);
    if ctx.cfg.ai_usage && ctx.snap().is_none() && !has_non_ai {
        render_standby_row(buf, rect, ctx);
        return;
    }
    let items1 = build_row1_items(ctx);
    render_row(buf, rect, &items1, NIGHT_BG, false, ctx, hits);
}

fn build_row0_items(ctx: &BarContext<'_>, single_row: bool) -> Vec<RowItem> {
    let mut out = collect_enabled_items(&ctx.cfg.row1, ctx);
    if !single_row {
        return out;
    }
    let r2_has_ai = ctx.cfg.row2.iter().any(|m| m.is_ai());
    let mut extra = Vec::new();
    for &m in &ctx.cfg.row2 {
        if !m.is_ai() && is_slot_active(m, ctx) {
            extra.push(RowItem::Slot(SlotKind::Module(m)));
        }
    }
    if ctx.cfg.ai_usage && r2_has_ai {
        extra.push(RowItem::Slot(SlotKind::AiCapsule));
    }
    insert_before_spacer(&mut out, extra);
    out
}

fn build_row1_items(ctx: &BarContext<'_>) -> Vec<RowItem> {
    let mut out = collect_enabled_items(&ctx.cfg.row2, ctx);
    if ctx.cfg.ai_usage && ctx.snap().is_none() && ctx.cfg.row2.iter().any(|m| m.is_ai()) {
        insert_before_spacer(&mut out, vec![RowItem::Slot(SlotKind::StandbyBadge)]);
    }
    out
}

fn collect_enabled_items(modules: &[TopBarModule], ctx: &BarContext<'_>) -> Vec<RowItem> {
    let mut out = Vec::with_capacity(modules.len());
    for &m in modules {
        if m == TopBarModule::Spacer {
            out.push(RowItem::Spacer);
        } else if is_slot_active(m, ctx) {
            out.push(RowItem::Slot(SlotKind::Module(m)));
        }
    }
    out
}

fn is_slot_active(m: TopBarModule, ctx: &BarContext<'_>) -> bool {
    if m == TopBarModule::Ticker {
        return ctx.ticker_on && !ctx.ticker_line.is_empty();
    }
    if m.is_ai() {
        return ctx.cfg.ai_usage && ctx.snap().is_some();
    }
    m != TopBarModule::Spacer
}

fn insert_before_spacer(items: &mut Vec<RowItem>, extra: Vec<RowItem>) {
    if extra.is_empty() {
        return;
    }
    if let Some(pos) = items.iter().position(|&i| i == RowItem::Spacer) {
        items.splice(pos..pos, extra);
    } else {
        items.extend(extra);
    }
}

fn render_row(
    buf: &mut Buffer,
    rect: Rect,
    items: &[RowItem],
    bg: Color,
    is_row0: bool,
    ctx: &BarContext<'_>,
    hits: Option<&mut HitMap>,
) {
    theme::fill(buf, rect, bg);
    if rect.is_empty() {
        return;
    }
    let has_bookends = rect.width >= 8;
    let first_is_lanes =
        !is_row0 && first_slot(items) == Some(SlotKind::Module(TopBarModule::AiLanes));
    let side_pad = if ctx.ascii { 2 } else { 1 };
    let left_margin = if has_bookends {
        if first_is_lanes { 0 } else { side_pad }
    } else {
        0
    };
    let right_margin = if has_bookends { side_pad } else { 0 };
    let usable = rect.width.saturating_sub(left_margin + right_margin);

    let sep_w = 3u16;
    let (rendered, spacer_slack) = plan_row(items, usable, sep_w, bg, ctx);
    paint_bookends(buf, rect, bg, is_row0, first_is_lanes, has_bookends, ctx);
    let inner = Rect::new(rect.x + left_margin, rect.y, usable, 1);
    paint_row(
        buf,
        inner,
        items,
        &rendered,
        spacer_slack,
        bg,
        ctx.ascii,
        hits,
    );
}

fn first_slot(items: &[RowItem]) -> Option<SlotKind> {
    items.iter().find_map(|item| match *item {
        RowItem::Slot(k) => Some(k),
        RowItem::Spacer => None,
    })
}

fn paint_bookends(
    buf: &mut Buffer,
    rect: Rect,
    bg: Color,
    is_row0: bool,
    skip_left: bool,
    enabled: bool,
    ctx: &BarContext<'_>,
) {
    if !enabled {
        return;
    }
    let caution = ctx.caution_color();
    let left_col = if is_row0 {
        caution
    } else {
        row1_spine_color(ctx)
    };
    let right_col = if is_row0 {
        caution
    } else if ctx.ai_usage.is_critical() {
        CORAL
    } else {
        EDGE
    };
    let (lch, rch) = if ctx.ascii {
        ('|', '|')
    } else {
        ('▌', '▐')
    };
    if !skip_left {
        buf[(rect.x, rect.y)]
            .set_char(lch)
            .set_style(fg(left_col).bg(bg));
    }
    buf[(rect.right() - 1, rect.y)]
        .set_char(rch)
        .set_style(fg(right_col).bg(bg));
}

fn row1_spine_color(ctx: &BarContext<'_>) -> Color {
    if ctx.ai_usage.is_critical() {
        CORAL
    } else if ctx.snap().is_some_and(|s| s.active_workers > 0) {
        MINT
    } else {
        TEAL
    }
}

fn plan_row(
    items: &[RowItem],
    usable: u16,
    sep_w: u16,
    bg: Color,
    ctx: &BarContext<'_>,
) -> (Vec<Option<RenderedModule>>, u16) {
    let mut lods: Vec<Lod> = items
        .iter()
        .map(|item| match item {
            RowItem::Spacer => Lod::Hidden,
            RowItem::Slot(SlotKind::Module(TopBarModule::Ticker)) => Lod::Compact,
            RowItem::Slot(_) => Lod::Full,
        })
        .collect();
    let mut rendered = build_all(items, &lods, bg, ctx, None);

    for target in [Lod::Compact, Lod::Micro, Lod::Hidden] {
        if row_used_width(items, &rendered, sep_w) <= usable {
            break;
        }
        step_wave(
            items,
            &mut lods,
            &mut rendered,
            target,
            usable,
            sep_w,
            bg,
            ctx,
        );
    }

    expand_ticker(items, &lods, &mut rendered, usable, sep_w, bg, ctx);
    let used = row_used_width(items, &rendered, sep_w);
    let has_split = spacer_splits_visible(items, &rendered);
    let slack = if has_split {
        usable.saturating_sub(used).saturating_add(MIN_SPACER_GAP)
    } else {
        0
    };
    (rendered, slack)
}

fn build_all(
    items: &[RowItem],
    lods: &[Lod],
    bg: Color,
    ctx: &BarContext<'_>,
    ticker_cap: Option<u16>,
) -> Vec<Option<RenderedModule>> {
    items
        .iter()
        .zip(lods)
        .map(|(item, &lod)| match (*item, lod) {
            (RowItem::Slot(kind), lod) if lod != Lod::Hidden => {
                let m = render_slot(kind, lod, bg, ctx, ticker_cap);
                (!m.is_empty()).then_some(m)
            }
            _ => None,
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn step_wave(
    items: &[RowItem],
    lods: &mut [Lod],
    rendered: &mut [Option<RenderedModule>],
    target: Lod,
    usable: u16,
    sep_w: u16,
    bg: Color,
    ctx: &BarContext<'_>,
) {
    let mut order: Vec<usize> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| match *item {
            RowItem::Slot(k) => Some((i, declutter_rank(k))),
            RowItem::Spacer => None,
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(i, _)| i)
        .collect();
    order.sort_by_key(|&i| match items[i] {
        RowItem::Slot(k) => declutter_rank(k),
        RowItem::Spacer => u8::MAX,
    });

    for idx in order {
        if row_used_width(items, rendered, sep_w) <= usable {
            break;
        }
        let next = next_lod(items[idx], lods[idx], target);
        if next == lods[idx] {
            continue;
        }
        lods[idx] = next;
        rendered[idx] = match (items[idx], next) {
            (RowItem::Slot(k), lod) if lod != Lod::Hidden => {
                let m = render_slot(k, lod, bg, ctx, None);
                (!m.is_empty()).then_some(m)
            }
            _ => None,
        };
    }
}

fn next_lod(item: RowItem, current: Lod, target: Lod) -> Lod {
    if item == RowItem::Slot(SlotKind::Module(TopBarModule::Ticker))
        && target == Lod::Compact
        && current == Lod::Compact
    {
        return Lod::Hidden;
    }
    if lod_order(current) >= lod_order(target) {
        current
    } else {
        target
    }
}

fn expand_ticker(
    items: &[RowItem],
    lods: &[Lod],
    rendered: &mut [Option<RenderedModule>],
    usable: u16,
    sep_w: u16,
    bg: Color,
    ctx: &BarContext<'_>,
) {
    let Some(pos) = items
        .iter()
        .position(|&i| i == RowItem::Slot(SlotKind::Module(TopBarModule::Ticker)))
    else {
        return;
    };
    if lods[pos] == Lod::Hidden {
        return;
    }
    let current = rendered[pos].as_ref().map_or(0, |m| m.width);
    let used = row_used_width(items, rendered, sep_w);
    let extra = usable.saturating_sub(used);
    if extra == 0 {
        return;
    }
    let cap = current.saturating_add(extra);
    let expanded = mod_ticker(ctx, bg, Some(cap));
    if !expanded.is_empty() {
        rendered[pos] = Some(expanded);
    }
}

fn declutter_rank(slot: SlotKind) -> u8 {
    use TopBarModule::*;
    match slot {
        SlotKind::Module(Ticker) => 0,
        SlotKind::Module(Vitality) => 1,
        SlotKind::Module(Controls) => 2,
        SlotKind::Module(AiActivity) => 3,
        SlotKind::Module(AiLanes) => 4,
        SlotKind::AiCapsule => 5,
        SlotKind::StandbyBadge => 6,
        SlotKind::Module(Dashboard) => 7,
        SlotKind::Module(AiQuotas) => 8,
        SlotKind::Module(Mode) => 9,
        SlotKind::Module(AiReviews) => 10,
        SlotKind::Module(Clock) => 11,
        SlotKind::Module(Brand) => 12,
        SlotKind::Module(Spacer) => 13,
    }
}

fn lod_order(lod: Lod) -> u8 {
    match lod {
        Lod::Full => 0,
        Lod::Compact => 1,
        Lod::Micro => 2,
        Lod::Hidden => 3,
    }
}

fn row_used_width(items: &[RowItem], rendered: &[Option<RenderedModule>], sep_w: u16) -> u16 {
    let mut total = 0u16;
    let mut prev_visible = false;
    for (item, slot) in items.iter().zip(rendered) {
        if *item == RowItem::Spacer {
            prev_visible = false;
            continue;
        }
        let Some(module) = slot else {
            continue;
        };
        if prev_visible {
            total = total.saturating_add(sep_w);
        }
        total = total.saturating_add(module.width);
        prev_visible = true;
    }
    if spacer_splits_visible(items, rendered) {
        total = total.saturating_add(MIN_SPACER_GAP);
    }
    total
}

fn spacer_splits_visible(items: &[RowItem], rendered: &[Option<RenderedModule>]) -> bool {
    let Some(sp) = items.iter().position(|&i| i == RowItem::Spacer) else {
        return false;
    };
    let left_any = rendered[..sp].iter().any(Option::is_some);
    let right_any = rendered[sp + 1..].iter().any(Option::is_some);
    left_any && right_any
}

#[allow(clippy::too_many_arguments)]
fn paint_row(
    buf: &mut Buffer,
    rect: Rect,
    items: &[RowItem],
    rendered: &[Option<RenderedModule>],
    spacer_slack: u16,
    bg: Color,
    ascii: bool,
    mut hits: Option<&mut HitMap>,
) {
    let sep = if ascii { " | " } else { " ┃ " };
    let sep_style = fg(EDGE).bg(bg);
    let mut x = rect.x;
    let limit = rect.right();
    let mut prev_visible = false;

    for (item, slot) in items.iter().zip(rendered) {
        if *item == RowItem::Spacer {
            x = x.saturating_add(spacer_slack).min(limit);
            prev_visible = false;
            continue;
        }
        let Some(module) = slot else {
            continue;
        };
        if prev_visible {
            x = write_clipped(buf, x, rect.y, limit, sep, sep_style);
        }
        x = paint_module(buf, x, rect.y, limit, module, hits.as_deref_mut());
        prev_visible = true;
    }
}

fn paint_module(
    buf: &mut Buffer,
    mut x: u16,
    y: u16,
    limit: u16,
    module: &RenderedModule,
    mut hits: Option<&mut HitMap>,
) -> u16 {
    for run in &module.runs {
        if x >= limit {
            break;
        }
        let start = x;
        x = write_clipped(buf, x, y, limit, &run.text, run.style);
        if let (Some(target), Some(map)) = (run.hit, hits.as_deref_mut())
            && x > start
        {
            map.push(Rect::new(start, y, x - start, 1), target);
        }
    }
    x
}

fn write_clipped(buf: &mut Buffer, x: u16, y: u16, limit: u16, text: &str, style: Style) -> u16 {
    let avail = limit.saturating_sub(x);
    if avail == 0 {
        return x;
    }
    buf.set_stringn(x, y, text, usize::from(avail), style);
    x.saturating_add(cell_width(text).min(avail))
}

fn render_slot(
    slot: SlotKind,
    lod: Lod,
    bg: Color,
    ctx: &BarContext<'_>,
    ticker_cap: Option<u16>,
) -> RenderedModule {
    match slot {
        SlotKind::Module(m) => render_module(m, lod, bg, ctx, ticker_cap),
        SlotKind::AiCapsule => mod_ai_capsule(ctx, lod, bg),
        SlotKind::StandbyBadge => mod_standby_badge(ctx, lod, bg),
    }
}

fn render_module(
    module: TopBarModule,
    lod: Lod,
    bg: Color,
    ctx: &BarContext<'_>,
    ticker_cap: Option<u16>,
) -> RenderedModule {
    use TopBarModule::*;
    match module {
        Brand => mod_brand(ctx, lod, bg),
        Dashboard => mod_dashboard(ctx, lod, bg),
        Ticker => mod_ticker(ctx, bg, ticker_cap.or(Some(18))),
        Vitality => mod_vitality(ctx, lod, bg),
        Controls => mod_controls(ctx, lod, bg),
        Mode => mod_mode(ctx, lod, bg),
        Clock => mod_clock(ctx, lod, bg),
        AiLanes => mod_ai_lanes(ctx, lod, bg),
        AiQuotas => mod_ai_quotas(ctx, lod, bg),
        AiActivity => mod_ai_activity(ctx, lod, bg),
        AiReviews => mod_ai_reviews(ctx, lod, bg),
        Spacer => RenderedModule::default(),
    }
}

fn mod_brand(_ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    match lod {
        Lod::Full => {
            m.push("CYBER", bold(MINT).bg(bg));
            m.push("CENTER", bold(TEXT).bg(bg));
        }
        Lod::Compact => m.push("CYBER", bold(MINT).bg(bg)),
        Lod::Micro => m.push("CC", bold(MINT).bg(bg)),
        Lod::Hidden => {}
    }
    m
}

fn mod_dashboard(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let idx = format!("{:02}/{:02}", ctx.dashboard_idx + 1, ctx.dashboard_total);
    let arrow = if ctx.ascii { " > " } else { " ▸ " };
    match lod {
        Lod::Full | Lod::Compact => {
            let max_w = if lod == Lod::Full { 24 } else { 12 };
            let clean = maybe_ascii(ctx.dashboard_name, ctx.ascii);
            let name = truncate_cells(&clean, max_w, ctx.ascii);
            m.push(idx, fg(MUTED).bg(bg));
            m.push(arrow, bold(MINT).bg(bg));
            m.push(name, bold(TEXT).bg(bg));
        }
        Lod::Micro => m.push(idx, fg(TEXT).bg(bg)),
        Lod::Hidden => {}
    }
    m
}

fn mod_ticker(ctx: &BarContext<'_>, bg: Color, cap: Option<u16>) -> RenderedModule {
    let mut m = RenderedModule::default();
    if !ctx.ticker_on || ctx.ticker_line.is_empty() {
        return m;
    }
    let prefix = if ctx.ascii { ">> " } else { "» " };
    let (p_col, tag_col, body_col) = ticker_palette(ctx.ticker_line);
    let max_total = cap.unwrap_or(u16::MAX);
    let prefix_w = cell_width(prefix);
    if max_total <= prefix_w + 4 {
        return m;
    }
    let clean = maybe_ascii(ctx.ticker_line, ctx.ascii);
    let clipped = truncate_cells(&clean, max_total - prefix_w, ctx.ascii);
    m.push(prefix, bold(p_col).bg(bg));
    if let Some((tag, rest)) = split_ticker_tag(&clipped) {
        m.push(tag, fg(tag_col).bg(bg));
        m.push(rest, fg(body_col).bg(bg));
    } else {
        m.push(clipped, fg(body_col).bg(bg));
    }
    m
}

fn ticker_palette(line: &str) -> (Color, Color, Color) {
    if line.starts_with("[CRIT") {
        (CORAL, CORAL, TEXT)
    } else if line.starts_with("[WARN") {
        (AMBER, AMBER, TEXT)
    } else {
        (MINT, MUTED, TEAL)
    }
}

fn split_ticker_tag(text: &str) -> Option<(&str, &str)> {
    if !text.starts_with('[') {
        return None;
    }
    let end = text.find(']')?;
    Some((&text[..=end], &text[end + 1..]))
}

fn mod_vitality(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let energy = ctx.drive.max(ctx.vitality).clamp(0.0, 1.0);
    let pct = (energy * 100.0).round().clamp(0.0, 100.0) as u8;
    if matches!(lod, Lod::Full | Lod::Compact) {
        for level in vitality_bars(ctx, energy) {
            let (ch, col) = wave_cell(level, ctx.ascii);
            m.push(ch.to_string(), fg(col).bg(bg));
        }
    }
    if lod == Lod::Full {
        let col = vitality_pct_color(pct);
        m.push(format!(" {:<4}", format!("{pct}%")), fg(col).bg(bg));
    }
    m
}

fn vitality_bars(ctx: &BarContext<'_>, energy: f32) -> [f32; 4] {
    if ctx.audio_active {
        return ctx
            .audio_bands
            .map(|b| (0.65 * b + 0.35 * energy).clamp(0.05, 1.0));
    }
    let phase = if ctx.paused {
        0.0
    } else {
        (ctx.tick / 6) as f32 * 0.85
    };
    let base = energy.max(0.18);
    let weights = [0.55_f32, 1.0, 0.42, 0.84];
    let mut out = [0.0_f32; 4];
    for (i, w) in weights.iter().enumerate() {
        let ripple = (phase + i as f32 * 1.45).sin() * 0.22;
        out[i] = (base * w + ripple).clamp(0.08, 1.0);
    }
    out
}

fn wave_cell(level: f32, ascii: bool) -> (char, Color) {
    let col = if level >= 0.85 {
        CORAL
    } else if level >= 0.62 {
        AMBER
    } else if level >= 0.35 {
        MINT
    } else {
        TEAL
    };
    let ch = if ascii {
        ASCII_LEVELS[((level * 3.0).round() as usize).min(3)]
    } else {
        VERT_BLOCKS[((level * 7.0).round() as usize).min(7)]
    };
    (ch, col)
}

fn vitality_pct_color(pct: u8) -> Color {
    if pct >= 90 {
        CORAL
    } else if pct >= 75 {
        AMBER
    } else {
        TEXT
    }
}

fn mod_controls(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let sep = if ctx.ascii {
        if lod == Lod::Full { " / " } else { "/" }
    } else if lod == Lod::Full {
        " · "
    } else {
        "·"
    };
    match lod {
        Lod::Full | Lod::Compact => {
            m.push_hit(ctx.theme_short, bold(MINT).bg(bg), HitTarget::ThemePill);
            m.push(sep, fg(EDGE).bg(bg));
            m.push_hit(ctx.layout_short, fg(TEAL).bg(bg), HitTarget::LayoutPill);
        }
        Lod::Micro => m.push_hit(ctx.theme_short, bold(MINT).bg(bg), HitTarget::ThemePill),
        Lod::Hidden => {}
    }
    m
}

fn mod_mode(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let (label, pill_col) = match ctx.mode {
        Mode::Live => ("LIVE", MINT),
        Mode::Demo => ("DEMO", AMBER),
        Mode::Default => ("AUTO", TEAL),
    };
    let icon = if ctx.ascii { "*" } else { "◆" };
    match lod {
        Lod::Full => m.push(format!(" {icon} {label} "), bold(BASE).bg(pill_col)),
        Lod::Compact => m.push(format!(" {label} "), bold(BASE).bg(pill_col)),
        Lod::Micro => m.push(label, bold(pill_col).bg(bg)),
        Lod::Hidden => {}
    }
    m
}

fn mod_clock(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let sec = ctx.clock % 86_400;
    let (h, min, s) = (sec / 3600, (sec / 60) % 60, sec % 60);
    match lod {
        Lod::Full => {
            m.push(format!("{h:02}:{min:02}:{s:02}"), bold(TEXT).bg(bg));
            m.push(" UTC", fg(MUTED).bg(bg));
        }
        Lod::Compact => m.push(format!("{h:02}:{min:02}:{s:02}"), bold(TEXT).bg(bg)),
        Lod::Micro => m.push(format!("{h:02}:{min:02}"), bold(TEXT).bg(bg)),
        Lod::Hidden => {}
    }
    m
}

fn mod_standby_badge(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let icon = if ctx.ascii { "o" } else { "◈" };
    match lod {
        Lod::Full => m.push(format!("{icon} USAGE: SETUP"), fg(MUTED).bg(bg)),
        Lod::Compact | Lod::Micro => m.push(format!("{icon}USE"), fg(MUTED).bg(bg)),
        Lod::Hidden => {}
    }
    m
}

fn mod_ai_capsule(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let Some(snap) = ctx.snap() else {
        return mod_standby_badge(ctx, lod, bg);
    };
    for &module in &ctx.cfg.row2 {
        if !module.is_ai() {
            continue;
        }
        let mut part = RenderedModule::default();
        push_capsule_part(&mut part, module, snap, ctx, lod, bg, !m.is_empty());
        if part.is_empty() {
            continue;
        }
        if !m.is_empty() {
            m.push(" ", fg(TEXT).bg(bg));
        }
        m.width = m.width.saturating_add(part.width);
        m.runs.extend(part.runs);
    }
    m
}

fn push_capsule_part(
    m: &mut RenderedModule,
    module: TopBarModule,
    snap: &AiUsageSnapshot,
    ctx: &BarContext<'_>,
    lod: Lod,
    bg: Color,
    has_prior: bool,
) {
    match module {
        TopBarModule::AiLanes => {
            push_compact_worker_pill(m, snap, ctx.ai_usage, bg, ctx.ascii);
        }
        TopBarModule::AiQuotas => push_capsule_quotas(m, snap, lod, bg, ctx.ascii),
        TopBarModule::AiActivity => push_capsule_activity(m, snap, ctx, lod, bg, has_prior),
        TopBarModule::AiReviews if snap.pending_reviews > 0 && (lod == Lod::Full || !has_prior) => {
            let sym = if ctx.ascii { "!" } else { "▲" };
            let col = if snap.has_alert { CORAL } else { AMBER };
            m.push(format!("{sym}{}", snap.pending_reviews), bold(col).bg(bg));
        }
        _ => {}
    }
}

fn push_capsule_quotas(
    m: &mut RenderedModule,
    snap: &AiUsageSnapshot,
    lod: Lod,
    bg: Color,
    ascii: bool,
) {
    let bars: Vec<&AiQuota> = snap
        .quotas
        .iter()
        .filter(|q| q.primary_pct.is_some())
        .collect();
    if let Some(first) = bars.first() {
        push_micro_quota_tag(m, first, lod == Lod::Full, bg, ascii);
    }
    if lod != Lod::Micro
        && let Some(second) = bars.get(1)
    {
        m.push(" ", fg(TEXT).bg(bg));
        push_micro_quota_tag(m, second, false, bg, ascii);
    }
}

fn push_capsule_activity(
    m: &mut RenderedModule,
    snap: &AiUsageSnapshot,
    ctx: &BarContext<'_>,
    lod: Lod,
    bg: Color,
    has_prior: bool,
) {
    if ctx.ai_usage.status == AiFeedStatus::Stale {
        m.push("STL!", bold(AMBER).bg(bg));
        return;
    }
    if lod != Lod::Full && has_prior {
        return;
    }
    if !snap.summary.is_empty() {
        let txt = maybe_ascii(&snap.summary, ctx.ascii);
        m.push(truncate_cells(&txt, 14, ctx.ascii), fg(TEXT).bg(bg));
    } else if snap.completed_24h > 0 {
        m.push(format!("{}", snap.completed_24h), fg(TEXT).bg(bg));
        m.push("/24h", fg(MUTED).bg(bg));
    }
}

fn push_compact_worker_pill(
    m: &mut RenderedModule,
    snap: &AiUsageSnapshot,
    state: &AiUsageState,
    bg: Color,
    ascii: bool,
) {
    let count = snap.active_workers.min(99);
    let (sym, style) = if snap.has_alert || state.is_critical() {
        (if ascii { "!" } else { "▲" }, bold(CORAL).bg(bg))
    } else if count > 0 {
        (if ascii { "*" } else { "●" }, bold(MINT).bg(bg))
    } else {
        (if ascii { "o" } else { "◈" }, fg(TEAL).bg(bg))
    };
    m.push(format!("{sym}{count:02}"), style);
}

fn mod_ai_lanes(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let Some(snap) = ctx.snap() else {
        return m;
    };
    render_spine_tile(&mut m, snap, ctx.ai_usage, lod, bg, ctx.ascii);
    if snap.lanes.is_empty() {
        return m;
    }
    if lod == Lod::Micro {
        render_lanes_micro(&mut m, snap, bg);
        return m;
    }
    let sep = if ctx.ascii { "| " } else { "┃ " };
    m.push(sep, fg(EDGE).bg(bg));
    let dot = if ctx.ascii { "  " } else { " · " };
    for (idx, lane) in snap.lanes.iter().enumerate() {
        if idx > 0 {
            m.push(dot, fg(EDGE).bg(bg));
        }
        render_lane(&mut m, lane, lod == Lod::Full, bg, ctx.ascii);
    }
    m
}

fn render_spine_tile(
    m: &mut RenderedModule,
    snap: &AiUsageSnapshot,
    state: &AiUsageState,
    lod: Lod,
    bg: Color,
    ascii: bool,
) {
    let count = snap.active_workers.min(99);
    let bar = if ascii { "|" } else { "▌" };
    let (sym, bar_style, body_style) = if snap.has_alert || state.is_critical() {
        (
            if ascii { "!" } else { "▲" },
            fg(CORAL).bg(bg),
            bold(BASE).bg(CORAL),
        )
    } else if count > 0 {
        (
            if ascii { "*" } else { "●" },
            fg(MINT).bg(bg),
            bold(BASE).bg(MINT),
        )
    } else {
        (
            if ascii { "o" } else { "◈" },
            fg(TEAL).bg(BAR),
            bold(TEAL).bg(BAR),
        )
    };
    let body = if lod == Lod::Micro {
        format!("{sym}{count:02}")
    } else {
        format!(" {sym} {count:02} ")
    };
    m.push(bar, bar_style);
    m.push(body, body_style);
}

fn render_lanes_micro(m: &mut RenderedModule, snap: &AiUsageSnapshot, bg: Color) {
    let mut active = 0usize;
    for lane in &snap.lanes {
        if lane.busy > 0 && active < 2 {
            let name = lane.short.to_ascii_uppercase();
            m.push(format!(" {name}:{}", lane.busy), bold(MINT).bg(bg));
            active += 1;
        }
    }
    if active == 0 {
        m.push(" IDLE", fg(MUTED).bg(bg));
    }
}

fn render_lane(m: &mut RenderedModule, lane: &AiLane, full: bool, bg: Color, ascii: bool) {
    let name = maybe_ascii(if full { &lane.label } else { &lane.short }, ascii);
    if lane.off {
        let suffix = if full {
            if ascii { " o off" } else { " ◇ off" }
        } else {
            " off"
        };
        m.push(name.into_owned(), fg(MUTED).bg(bg));
        m.push(suffix, fg(EDGE).bg(bg));
        return;
    }
    let name_style = if lane.busy > 0 {
        bold(TEXT).bg(bg)
    } else {
        fg(MUTED).bg(bg)
    };
    m.push(format!("{name} "), name_style);
    push_lane_pips(m, lane, bg, ascii);
}

fn push_lane_pips(m: &mut RenderedModule, lane: &AiLane, bg: Color, ascii: bool) {
    let (busy_ch, free_ch, mul) = if ascii {
        ('*', 'o', 'x')
    } else {
        ('◆', '◇', '×')
    };
    if lane.busy > 2 {
        m.push(format!("{busy_ch}{mul}{}", lane.busy), bold(MINT).bg(bg));
        return;
    }
    let slots = lane.cap.clamp(1, 2);
    let busy = lane.busy.min(slots);
    let free = slots.saturating_sub(busy);
    if busy > 0 {
        m.push(
            busy_ch.to_string().repeat(usize::from(busy)),
            bold(MINT).bg(bg),
        );
    }
    if free > 0 {
        m.push(
            free_ch.to_string().repeat(usize::from(free)),
            fg(MUTED).bg(bg),
        );
    }
}

fn mod_ai_quotas(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let Some(snap) = ctx.snap() else {
        return m;
    };
    if lod == Lod::Micro {
        render_quotas_micro(&mut m, &snap.quotas, bg, ctx.ascii);
        return m;
    }
    let div = if ctx.ascii { " / " } else { " │ " };
    let mut written = 0usize;
    for q in &snap.quotas {
        let mut sub = RenderedModule::default();
        render_quota_item(&mut sub, q, lod == Lod::Full, bg, ctx.ascii);
        if sub.is_empty() {
            continue;
        }
        if written > 0 {
            m.push(div, fg(EDGE).bg(bg));
        }
        m.width = m.width.saturating_add(sub.width);
        m.runs.extend(sub.runs);
        written += 1;
    }
    m
}

fn render_quotas_micro(m: &mut RenderedModule, quotas: &[AiQuota], bg: Color, ascii: bool) {
    let mut count = 0usize;
    for q in quotas {
        if q.primary_pct.is_some() {
            if count > 0 {
                m.push(" ", fg(TEXT).bg(bg));
            }
            push_micro_quota_tag(m, q, count == 0, bg, ascii);
            count += 1;
        } else if !q.pools.is_empty() {
            for p in q.pools.iter().take(2) {
                let Some(pct) = p.p1.or(p.p2) else { continue };
                if count > 0 {
                    m.push(" ", fg(TEXT).bg(bg));
                }
                let tag = first_upper(&p.label);
                m.push(tag, fg(MUTED).bg(bg));
                m.push(fmt_pct_bare(pct), pct_style(pct, bg));
                count += 1;
            }
        }
    }
}

fn push_micro_quota_tag(
    m: &mut RenderedModule,
    q: &AiQuota,
    show_secondary: bool,
    bg: Color,
    ascii: bool,
) {
    let Some(p1) = q.primary_pct else { return };
    m.push(first_upper(&q.label), fg(MUTED).bg(bg));
    m.push(fmt_pct_bare(p1), pct_style(p1, bg));
    if show_secondary && let Some(p2) = q.secondary_pct {
        let sep = if ascii { "/" } else { "·" };
        m.push(sep, fg(EDGE).bg(bg));
        m.push(fmt_pct_bare(p2), pct_style(p2, bg));
    }
}

fn render_quota_item(m: &mut RenderedModule, q: &AiQuota, full: bool, bg: Color, ascii: bool) {
    if q.pips_total > 0 {
        render_pips_quota(m, q, full, bg, ascii);
    } else if !q.pools.is_empty() {
        render_subpool_quota(m, q, full, bg, ascii);
    } else if q.primary_pct.is_some()
        || q.secondary_pct.is_some()
        || q.credits_k.is_some()
        || !q.value_text.is_empty()
    {
        render_bar_quota(m, q, full, bg, ascii);
    }
}

fn render_bar_quota(m: &mut RenderedModule, q: &AiQuota, full: bool, bg: Color, ascii: bool) {
    let name = maybe_ascii(if full { &q.label } else { &q.short }, ascii);
    m.push(format!("{name} "), fg(TEXT).bg(bg));
    let tight = match (q.primary_pct, q.secondary_pct) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    };
    if let Some(pct) = tight {
        push_hbar(m, pct, bg, ascii);
    }
    if full {
        render_bar_quota_full_nums(m, q, tight.is_some(), bg, ascii);
    } else {
        render_bar_quota_compact_nums(m, q, tight.is_some(), bg, ascii);
    }
}

fn render_bar_quota_full_nums(
    m: &mut RenderedModule,
    q: &AiQuota,
    has_bar: bool,
    bg: Color,
    ascii: bool,
) {
    let dot = if ascii { " " } else { "· " };
    let mut any = false;
    if let Some(p1) = q.primary_pct {
        m.push(" ", fg(TEXT).bg(bg));
        if !q.primary_lbl.is_empty() {
            m.push(
                format!("{} ", maybe_ascii(&q.primary_lbl, ascii)),
                fg(MUTED).bg(bg),
            );
        }
        m.push(fmt_pct_left(p1), pct_style(p1, bg));
        any = true;
    }
    if let Some(p2) = q.secondary_pct {
        m.push(if any { dot } else { " " }, fg(EDGE).bg(bg));
        if !q.secondary_lbl.is_empty() {
            m.push(
                format!("{} ", maybe_ascii(&q.secondary_lbl, ascii)),
                fg(MUTED).bg(bg),
            );
        }
        m.push(fmt_pct_left(p2), pct_style(p2, bg));
        any = true;
    }
    let val = quota_value_text(q, true, ascii);
    if !val.is_empty() {
        if any {
            m.push(dot, fg(EDGE).bg(bg));
        } else if has_bar {
            m.push(" ", fg(EDGE).bg(bg));
        }
        m.push(val, fg(TEAL).bg(bg));
    }
}

fn render_bar_quota_compact_nums(
    m: &mut RenderedModule,
    q: &AiQuota,
    has_bar: bool,
    bg: Color,
    ascii: bool,
) {
    match (q.primary_pct, q.secondary_pct) {
        (Some(p1), Some(p2)) => {
            m.push(" ", fg(TEXT).bg(bg));
            push_pair_pct(m, p1, p2, true, bg);
        }
        (Some(p), None) | (None, Some(p)) => {
            m.push(" ", fg(TEXT).bg(bg));
            m.push(fmt_pct_left(p), pct_style(p, bg));
        }
        (None, None) => {}
    }
    let val = quota_value_text(q, false, ascii);
    if !val.is_empty() {
        if has_bar {
            let dot = if ascii { " " } else { "·" };
            m.push(dot, fg(EDGE).bg(bg));
        }
        m.push(val, fg(TEAL).bg(bg));
    }
}

fn quota_value_text(q: &AiQuota, with_suffix: bool, ascii: bool) -> String {
    if !q.value_text.is_empty() {
        return maybe_ascii(&q.value_text, ascii).into_owned();
    }
    q.credits_k
        .map(|cr| fmt_credits(cr, with_suffix))
        .unwrap_or_default()
}

fn render_subpool_quota(m: &mut RenderedModule, q: &AiQuota, full: bool, bg: Color, ascii: bool) {
    let name = maybe_ascii(if full { &q.label } else { &q.short }, ascii);
    m.push(format!("{name} "), fg(TEXT).bg(bg));
    let sep = if ascii {
        " "
    } else if full {
        "· "
    } else {
        "·"
    };
    for (idx, pool) in q.pools.iter().enumerate() {
        if idx > 0 {
            m.push(sep, fg(EDGE).bg(bg));
        }
        render_subpool(m, pool, full, bg, ascii);
    }
}

fn render_subpool(m: &mut RenderedModule, pool: &AiSubPool, full: bool, bg: Color, ascii: bool) {
    let raw = if full || pool.short.is_empty() {
        &pool.label
    } else {
        &pool.short
    };
    m.push(format!("{} ", maybe_ascii(raw, ascii)), fg(MUTED).bg(bg));
    push_vbar(m, pool.p1, bg, ascii);
    push_vbar(m, pool.p2, bg, ascii);
    m.push(" ", fg(TEXT).bg(bg));
    match (pool.p1, pool.p2) {
        (Some(a), Some(b)) => push_pair_pct(m, a, b, full, bg),
        (Some(a), None) | (None, Some(a)) => m.push(fmt_pct_left(a), pct_style(a, bg)),
        (None, None) => m.push("--", fg(MUTED).bg(bg)),
    }
}

fn render_pips_quota(m: &mut RenderedModule, q: &AiQuota, full: bool, bg: Color, ascii: bool) {
    let label_col = if q.pips_ready > 0 { TEAL } else { MUTED };
    let pad = if full { " " } else { "" };
    m.push(
        format!("{}{pad}", maybe_ascii(&q.short, ascii)),
        fg(label_col).bg(bg),
    );
    let ready = q.pips_ready.min(q.pips_total);
    let spent = q.pips_total.saturating_sub(ready);
    let (on_ch, off_ch) = if ascii { ('#', '.') } else { ('▓', '░') };
    if ready > 0 {
        m.push(
            on_ch.to_string().repeat(usize::from(ready)),
            bold(TEAL).bg(bg),
        );
    }
    if spent > 0 {
        m.push(
            off_ch.to_string().repeat(usize::from(spent)),
            fg(EDGE).bg(bg),
        );
    }
}

fn mod_ai_activity(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let Some(snap) = ctx.snap() else {
        return m;
    };
    if ctx.ai_usage.status == AiFeedStatus::Stale {
        let age = fmt_age(ctx.clock.saturating_sub(snap.updated_at));
        render_stale_activity(&mut m, &age, snap.completed_24h, lod, bg, ctx.ascii);
        return m;
    }
    if !snap.summary.is_empty() {
        render_activity_summary(&mut m, &snap.summary, lod, bg, ctx.ascii);
        return m;
    }
    match lod {
        Lod::Full => render_activity_full(&mut m, snap, ctx.clock, bg, ctx.ascii),
        Lod::Compact => render_activity_compact(&mut m, snap, ctx.clock, bg, ctx.ascii),
        Lod::Micro if snap.completed_24h > 0 => {
            m.push(format!("{}", snap.completed_24h), fg(TEXT).bg(bg));
            m.push("/24h", fg(MUTED).bg(bg));
        }
        Lod::Micro | Lod::Hidden => {}
    }
    m
}

fn render_activity_summary(
    m: &mut RenderedModule,
    summary: &str,
    lod: Lod,
    bg: Color,
    ascii: bool,
) {
    let cap = match lod {
        Lod::Full => 32,
        Lod::Compact => 18,
        Lod::Micro => 10,
        Lod::Hidden => 0,
    };
    if cap > 0 {
        let clean = maybe_ascii(summary, ascii);
        m.push(truncate_cells(&clean, cap, ascii), fg(TEXT).bg(bg));
    }
}

fn render_stale_activity(
    m: &mut RenderedModule,
    age: &str,
    done: u32,
    lod: Lod,
    bg: Color,
    ascii: bool,
) {
    let dot = if ascii { " " } else { " · " };
    match lod {
        Lod::Full => {
            m.push(format!("STALE {age}"), bold(AMBER).bg(bg));
            if done > 0 {
                m.push(dot, fg(EDGE).bg(bg));
                m.push(format!("{done} runs/24h"), fg(MUTED).bg(bg));
            }
        }
        Lod::Compact => m.push(format!("STALE {age}"), bold(AMBER).bg(bg)),
        Lod::Micro => m.push("STL!", bold(AMBER).bg(bg)),
        Lod::Hidden => {}
    }
}

fn render_activity_full(
    m: &mut RenderedModule,
    snap: &AiUsageSnapshot,
    clock: u64,
    bg: Color,
    ascii: bool,
) {
    let dot = if ascii { " " } else { " · " };
    if let Some(lr) = &snap.last_run {
        let route = maybe_ascii(&lr.route, ascii);
        let live_age = lr
            .age_secs
            .saturating_add(clock.saturating_sub(snap.updated_at));
        m.push("last ", fg(MUTED).bg(bg));
        m.push(truncate_cells(&route, 14, ascii), fg(TEXT).bg(bg));
        m.push(" ", fg(TEXT).bg(bg));
        let (tag, col) = if lr.ok { ("OK", MINT) } else { ("ERR", CORAL) };
        m.push(tag, bold(col).bg(bg));
        m.push(format!(" {}", fmt_age(live_age)), fg(MUTED).bg(bg));
        if snap.completed_24h > 0 {
            m.push(dot, fg(EDGE).bg(bg));
        }
    }
    if snap.completed_24h > 0 {
        m.push(format!("{}", snap.completed_24h), fg(TEXT).bg(bg));
        m.push(" runs/24h", fg(MUTED).bg(bg));
    }
}

fn render_activity_compact(
    m: &mut RenderedModule,
    snap: &AiUsageSnapshot,
    clock: u64,
    bg: Color,
    ascii: bool,
) {
    let dot = if ascii { " " } else { " · " };
    if let Some(lr) = &snap.last_run
        && (!lr.ok || snap.completed_24h == 0)
    {
        let live_age = lr
            .age_secs
            .saturating_add(clock.saturating_sub(snap.updated_at));
        let (tag, col) = if lr.ok { ("OK", MINT) } else { ("ERR", CORAL) };
        m.push(tag, bold(col).bg(bg));
        m.push(format!(" {}", fmt_age(live_age)), fg(MUTED).bg(bg));
        if snap.completed_24h > 0 {
            m.push(dot, fg(EDGE).bg(bg));
        }
    }
    if snap.completed_24h > 0 {
        m.push(format!("{}", snap.completed_24h), fg(TEXT).bg(bg));
        m.push(" runs/24h", fg(MUTED).bg(bg));
    }
}

fn alert_unit(snap: &AiUsageSnapshot) -> &str {
    let raw = if snap.alert_label.is_empty() {
        "alert"
    } else {
        &snap.alert_label
    };
    if raw == "alert" && snap.pending_reviews != 1 {
        "alerts"
    } else {
        raw
    }
}

fn mod_ai_reviews(ctx: &BarContext<'_>, lod: Lod, bg: Color) -> RenderedModule {
    let mut m = RenderedModule::default();
    let Some(snap) = ctx.snap() else {
        return m;
    };
    let n = snap.pending_reviews;
    let unit = maybe_ascii(alert_unit(snap), ctx.ascii);
    if n > 0 {
        let col = if snap.has_alert || n >= 5 {
            CORAL
        } else {
            AMBER
        };
        let sym = if ctx.ascii { "!" } else { "▲" };
        let txt = if lod == Lod::Full {
            format!("{sym} {n} {unit}")
        } else {
            format!("{sym}{n}")
        };
        m.push(txt, bold(col).bg(bg));
        return m;
    }
    if lod == Lod::Full {
        m.push(format!("0 {unit}"), fg(MUTED).bg(bg));
    }
    m
}

fn standby_detail(ctx: &BarContext<'_>) -> String {
    let sep = if ctx.ascii { " - " } else { " · " };
    if ctx.ai_usage.parse_err && !ctx.ai_usage.detail.is_empty() {
        format!("{sep}{}", maybe_ascii(&ctx.ai_usage.detail, ctx.ascii))
    } else {
        format!("{sep}Set JSON source or command in ~ -> Top Bar")
    }
}

fn render_standby_row(buf: &mut Buffer, rect: Rect, ctx: &BarContext<'_>) {
    theme::fill(buf, rect, NIGHT_BG);
    if rect.width < 8 {
        return;
    }
    let (lch, rch, sep) = if ctx.ascii {
        ('|', '|', " | ")
    } else {
        ('▌', '▐', " ┃ ")
    };
    buf[(rect.x, rect.y)]
        .set_char(lch)
        .set_style(fg(TEAL).bg(BAR));
    let mut x = write_clipped(
        buf,
        rect.x + 1,
        rect.y,
        rect.right() - 1,
        " USAGE ",
        bold(TEAL).bg(BAR),
    );
    x = write_clipped(buf, x, rect.y, rect.right() - 1, sep, fg(EDGE).bg(NIGHT_BG));
    x = write_clipped(
        buf,
        x,
        rect.y,
        rect.right() - 1,
        "STANDBY",
        fg(TEXT).bg(NIGHT_BG),
    );
    let hint = " U Hide ";
    let show_hint = rect.width >= 38;
    let body_lim = rect
        .right()
        .saturating_sub(1 + if show_hint { cell_width(hint) } else { 0 });
    let detail = standby_detail(ctx);
    write_clipped(buf, x, rect.y, body_lim, &detail, fg(MUTED).bg(NIGHT_BG));
    if show_hint {
        write_clipped(
            buf,
            body_lim,
            rect.y,
            rect.right() - 1,
            hint,
            fg(MUTED).bg(NIGHT_BG),
        );
    }
    buf[(rect.right() - 1, rect.y)]
        .set_char(rch)
        .set_style(fg(EDGE).bg(NIGHT_BG));
}

fn push_hbar(m: &mut RenderedModule, pct: u8, bg: Color, ascii: bool) {
    let col = pct_color(pct);
    if ascii {
        let (filled, empty) = hbar_ascii_parts(pct);
        m.push("[", fg(EDGE).bg(bg));
        if !filled.is_empty() {
            m.push(filled, fg(col).bg(bg));
        }
        if !empty.is_empty() {
            m.push(empty, fg(EDGE).bg(bg));
        }
        m.push("]", fg(EDGE).bg(bg));
        return;
    }
    let (filled, empty) = hbar_unicode_parts(pct);
    if !filled.is_empty() {
        m.push(filled, fg(col).bg(bg));
    }
    if !empty.is_empty() {
        m.push(empty, fg(EDGE).bg(bg));
    }
}

fn hbar_unicode_parts(pct: u8) -> (String, String) {
    let p = pct.min(100);
    if p == 0 {
        return (String::new(), "░░░░".into());
    }
    let eighths = ((u16::from(p) * 32 + 50) / 100).clamp(1, 32) as usize;
    let full = eighths / 8;
    let rem = eighths % 8;
    let mut filled = "█".repeat(full);
    let mut cells = full;
    if rem > 0 && full < 4 {
        filled.push(FRAC_BLOCKS[rem]);
        cells += 1;
    }
    (filled, "░".repeat(4 - cells))
}

fn hbar_ascii_parts(pct: u8) -> (String, String) {
    let p = pct.min(100);
    if p == 0 {
        return (String::new(), "....".into());
    }
    let steps = ((u16::from(p) * 8 + 50) / 100).clamp(1, 8) as usize;
    let full = steps / 2;
    let half = steps % 2;
    let mut filled = "#".repeat(full);
    let mut cells = full;
    if half == 1 && full < 4 {
        filled.push('=');
        cells += 1;
    }
    (filled, ".".repeat(4 - cells))
}

fn push_vbar(m: &mut RenderedModule, pct: Option<u8>, bg: Color, ascii: bool) {
    let Some(raw) = pct else {
        m.push(if ascii { "-" } else { "·" }, fg(MUTED).bg(bg));
        return;
    };
    let p = raw.min(100);
    if p == 0 {
        m.push(if ascii { "." } else { "░" }, fg(EDGE).bg(bg));
        return;
    }
    let ch = if ascii {
        ASCII_LEVELS[((usize::from(p) * 3) / 100).min(3)]
    } else {
        VERT_BLOCKS[((usize::from(p) * 7) / 100).min(7)]
    };
    m.push(ch.to_string(), fg(pct_color(p)).bg(bg));
}

/// Fixed-width paired percentages (8 cells with `%`, 7 cells without `%`), left-aligned so
/// there is always a single crisp space after the preceding gauge bar and zero horizontal jitter.
fn push_pair_pct(m: &mut RenderedModule, p1: u8, p2: u8, with_pct: bool, bg: Color) {
    let a = fmt_pct_tight(p1, false);
    let b = fmt_pct_tight(p2, with_pct);
    let target = if with_pct { 8usize } else { 7usize };
    let pad = target.saturating_sub(a.len() + 1 + b.len());
    m.push(a, pct_style(p1, bg));
    m.push("/", fg(EDGE).bg(bg));
    m.push(b, pct_style(p2, bg));
    if pad > 0 {
        m.push(" ".repeat(pad), fg(TEXT).bg(bg));
    }
}

fn fmt_pct_tight(pct: u8, with_pct: bool) -> String {
    let p = pct.min(100);
    match (with_pct, p < 20) {
        (true, true) => format!("{p}%!"),
        (true, false) => format!("{p}%"),
        (false, true) => format!("{p}!"),
        (false, false) => format!("{p}"),
    }
}

/// Fixed-width 3-cell bare percentage (`"100"`, `" 96"`, `"19!"`, `" 5!"`).
fn fmt_pct_bare(pct: u8) -> String {
    let p = pct.min(100);
    if p < 20 {
        format!("{p:>2}!")
    } else {
        format!("{p:>3}")
    }
}

/// Fixed-width 4-cell left-aligned percentage (`"100%"`, `"95% "`, `"19%!"`, `"5%! "`).
fn fmt_pct_left(pct: u8) -> String {
    let p = pct.min(100);
    if p < 20 {
        format!("{:<4}", format!("{p}%!"))
    } else {
        format!("{:<4}", format!("{p}%"))
    }
}

fn maybe_ascii(text: &str, ascii: bool) -> std::borrow::Cow<'_, str> {
    if !ascii || text.is_ascii() {
        return std::borrow::Cow::Borrowed(text);
    }
    let mapped: String = text
        .chars()
        .map(|c| match c {
            c if c.is_ascii() => c,
            '·' | '–' | '—' => '-',
            '…' => '.',
            '▸' | '▶' | '»' => '>',
            _ => '?',
        })
        .collect();
    std::borrow::Cow::Owned(mapped)
}

fn fmt_credits(k: f32, with_suffix: bool) -> String {
    let unit = if with_suffix { "k cr" } else { "k" };
    if k >= 100.0 {
        format!("{k:.0}{unit}")
    } else {
        format!("{k:.1}{unit}")
    }
}

fn pct_color(pct: u8) -> Color {
    if pct < 20 {
        CORAL
    } else if pct < 50 {
        AMBER
    } else {
        MINT
    }
}

fn pct_style(pct: u8, bg: Color) -> Style {
    if pct < 20 {
        bold(CORAL).bg(bg)
    } else {
        fg(pct_color(pct)).bg(bg)
    }
}

fn first_upper(label: &str) -> String {
    label
        .chars()
        .find(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase().to_string())
        .unwrap_or_else(|| "Q".into())
}

fn cell_width(text: &str) -> u16 {
    u16::try_from(Span::raw(text).width()).unwrap_or(u16::MAX)
}

fn truncate_cells(text: &str, max_w: u16, ascii: bool) -> String {
    if cell_width(text) <= max_w {
        return text.to_owned();
    }
    if max_w == 0 {
        return String::new();
    }
    let ell = if ascii { '.' } else { '…' };
    if max_w == 1 {
        return ell.to_string();
    }
    let limit = usize::from(max_w - 1);
    let mut out = String::new();
    let mut used = 0usize;
    let mut tmp = [0u8; 4];
    for ch in text.chars() {
        let s: &str = ch.encode_utf8(&mut tmp);
        let cw = Span::raw(s).width();
        if used + cw > limit {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out.push(ell);
    out
}

fn apply_reduced_color(buf: &mut Buffer, area: Rect) {
    let clipped = area.intersection(buf.area);
    for y in clipped.top()..clipped.bottom() {
        for x in clipped.left()..clipped.right() {
            let cell = &mut buf[(x, y)];
            if cell.fg == BASE && cell.bg != BASE {
                cell.modifier.insert(Modifier::REVERSED);
            }
            if cell.fg == MUTED || cell.fg == GRID || cell.fg == EDGE {
                cell.modifier.insert(Modifier::DIM);
            }
            cell.fg = Color::White;
            cell.bg = Color::Black;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ai_usage::demo_ai_usage,
        config::{Config, TopBarModule, TopBarStyle},
        palette::ThemeId,
        ui::{Screen, ViewState, draw, draw_with_fx},
    };
    use ratatui::{Terminal, backend::TestBackend};
    use std::collections::{BTreeMap, HashSet};

    fn test_state() -> ViewState {
        let mut config = Config::default();
        config.top_bar.ai_usage = true;
        config.ensure_dashboards();
        config.dashboards.push(config.dashboards[0].duplicate());
        let mut signals = crate::signals::SignalBus::default();
        signals.seed_demo_pulses(1_791_072_001);
        signals.host.vitality = 0.42;
        signals.drive = 0.42;
        ViewState {
            tick: 90,
            seed: 42,
            selected: 4,
            secondary: 5,
            nav: Default::default(),
            paused: false,
            ascii: false,
            reduced_color: false,
            mode: Mode::Demo,
            config,
            dashboard: 0,
            capacity: 16,
            screen: Screen::Dashboard,
            notice: String::new(),
            telemetry_pages: Default::default(),
            telemetry_ctrls: Default::default(),
            scope_modes: Default::default(),
            plasma_modes: Default::default(),
            plasma_salts: Default::default(),
            starfield_modes: Default::default(),
            starfield_salts: Default::default(),
            matrix_modes: Default::default(),
            matrix_salts: Default::default(),
            air_projections: Default::default(),
            flight_search: Default::default(),
            opsec_ctrls: Default::default(),
            global_threat_ctrls: Default::default(),
            seismic_ctrls: Default::default(),
            radar_ctrls: Default::default(),
            aurora_ctrls: Default::default(),
            orbit_cameras: Default::default(),
            tracking: Default::default(),
            audio: Default::default(),
            signals,
            ai_usage: demo_ai_usage(42, 90),
            ops: Default::default(),
        }
    }

    fn row_text(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol())
            .collect::<String>()
    }

    fn mint_only_colors(target: ThemeId) -> HashSet<Color> {
        let mint = ThemeId::PhosphorMint.palette();
        let pal = target.palette();
        let target_set: HashSet<Color> = [
            pal.base,
            pal.panel,
            pal.bar,
            pal.night_bg,
            pal.grid,
            pal.edge,
            pal.muted,
            pal.text,
            pal.primary,
            pal.secondary,
            pal.warn,
            pal.alert,
            pal.reticle,
            pal.kernel,
            pal.fill_a,
            pal.fill_b,
        ]
        .into_iter()
        .collect();
        [
            mint.base,
            mint.panel,
            mint.bar,
            mint.night_bg,
            mint.grid,
            mint.edge,
            mint.muted,
            mint.text,
            mint.primary,
            mint.secondary,
            mint.warn,
            mint.alert,
            mint.reticle,
            mint.kernel,
            mint.fill_a,
            mint.fill_b,
        ]
        .into_iter()
        .filter(|c| !target_set.contains(c))
        .collect()
    }

    fn assert_matrix_case(
        w: u16,
        h: u16,
        theme: ThemeId,
        forbidden: &std::collections::HashSet<Color>,
        ascii: bool,
        reduced: bool,
        style: TopBarStyle,
    ) {
        let mut state = test_state();
        state.config.theme = theme;
        state.config.top_bar.style = style;
        state.ascii = ascii;
        state.reduced_color = reduced;
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        let mut hits = HitMap::default();
        let mut rows = 0;
        term.draw(|f| {
            let area = f.area();
            rows = render(f, area, &state, &mut hits);
            crate::palette::remap_buffer(f.buffer_mut(), area, theme.palette());
            if reduced {
                apply_reduced_color(f.buffer_mut(), area);
            }
        })
        .unwrap();
        let buf = term.backend().buffer();
        if style == TopBarStyle::Off {
            assert_eq!(rows, 0);
            return;
        }
        assert!(rows == 1 || rows == 2);
        assert!(
            !row_text(buf, 0).trim().is_empty(),
            "{w}x{h} {theme:?} {style:?} row 0 empty"
        );
        if ascii {
            assert_ascii_rows(buf, w, rows, style);
        }
        assert_color_rows(buf, w, rows, theme, forbidden, reduced);
    }

    fn assert_ascii_rows(buf: &Buffer, w: u16, rows: u16, style: TopBarStyle) {
        for y in 0..rows {
            for x in 0..w {
                assert!(
                    buf[(x, y)].symbol().is_ascii(),
                    "non-ASCII at ({x},{y}) {w} {style:?}"
                );
            }
        }
        if rows == 2 {
            let r1 = row_text(buf, 1);
            if w >= 160 {
                assert!(r1.contains('#') || r1.contains('.'), "ASCII row 1: {r1}");
            }
            assert!(!r1.contains("----"), "ASCII row 1 degraded to ----: {r1}");
        }
    }

    fn assert_color_rows(
        buf: &Buffer,
        w: u16,
        rows: u16,
        theme: ThemeId,
        forbidden: &std::collections::HashSet<Color>,
        reduced: bool,
    ) {
        for y in 0..rows {
            for x in 0..w {
                let c = &buf[(x, y)];
                if reduced {
                    assert_eq!((c.fg, c.bg), (Color::White, Color::Black));
                } else if theme != ThemeId::PhosphorMint {
                    assert!(!forbidden.contains(&c.fg), "unremapped fg in {theme:?}");
                    assert!(!forbidden.contains(&c.bg), "unremapped bg in {theme:?}");
                }
            }
        }
    }

    #[test]
    fn full_matrix_sizes_themes_ascii_reduced_and_styles() {
        let sizes = [(80, 24), (160, 50), (192, 54), (240, 45)];
        let styles = [
            TopBarStyle::Auto,
            TopBarStyle::Compact,
            TopBarStyle::Dual,
            TopBarStyle::Off,
        ];
        for (w, h) in sizes {
            for theme in ThemeId::ALL {
                let forbidden = mint_only_colors(theme);
                for ascii in [false, true] {
                    for reduced in [false, true] {
                        for style in styles {
                            assert_matrix_case(w, h, theme, &forbidden, ascii, reduced, style);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn compact_respects_ai_module_visibility_and_credits_only_has_no_fake_bar() {
        let mut state = test_state();
        state.config.top_bar.style = TopBarStyle::Compact;
        state.config.top_bar.row2 = vec![TopBarModule::AiActivity];
        let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
        let mut hits = HitMap::default();
        term.draw(|f| {
            let area = f.area();
            assert_eq!(render(f, area, &state, &mut hits), 1);
        })
        .unwrap();
        let r0 = row_text(term.backend().buffer(), 0);
        assert!(
            r0.contains("42/24h"),
            "expected activity in compact bar: {r0}"
        );
        assert!(
            !r0.contains('✓') && !r0.contains('◢'),
            "forbidden checkmark or triangle glyph in bar: {r0}"
        );
        assert!(
            !r0.contains("P95"),
            "hidden quotas leaked into compact bar: {r0}"
        );

        let mut cr_state = test_state();
        cr_state.config.top_bar.style = TopBarStyle::Dual;
        if let Some(snap) = cr_state.ai_usage.snapshot.as_mut() {
            snap.quotas = vec![AiQuota {
                id: "billing".into(),
                label: "Billing".into(),
                short: "Bil".into(),
                value_text: "$18.40".into(),
                ..Default::default()
            }];
        }
        let mut term2 = Terminal::new(TestBackend::new(160, 50)).unwrap();
        term2
            .draw(|f| {
                let area = f.area();
                assert_eq!(render(f, area, &cr_state, &mut hits), 2);
            })
            .unwrap();
        let r1 = row_text(term2.backend().buffer(), 1);
        assert!(
            r1.contains("Billing $18.40"),
            "expected value-only label: {r1}"
        );
        assert!(
            !r1.contains("████"),
            "value-only quota rendered fake 100% bar: {r1}"
        );
    }

    #[test]
    fn quota_and_worker_changes_produce_zero_horizontal_jitter() {
        for (w, h, style) in [
            (192, 54, TopBarStyle::Dual),
            (160, 50, TopBarStyle::Dual),
            (80, 24, TopBarStyle::Compact),
        ] {
            let mut baseline: Option<Vec<usize>> = None;
            for pct in 0u8..=100 {
                let mut state = test_state();
                state.config.top_bar.style = style;
                let snap = state.ai_usage.snapshot.as_mut().unwrap();
                snap.active_workers = u16::from(pct % 3);
                snap.lanes[0].busy = pct % 3;
                snap.lanes[2].busy = (pct / 2) % 3;
                snap.quotas[0].primary_pct = Some(pct);
                snap.quotas[0].secondary_pct = Some(100 - pct);
                snap.quotas[1].primary_pct = Some(pct);
                snap.quotas[2].pools[0].p1 = Some(pct);
                snap.quotas[2].pools[0].p2 = Some(100 - pct);
                snap.quotas[2].pools[1].p1 = Some(100 - pct);
                snap.quotas[2].pools[1].p2 = Some(pct);

                let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
                let mut hits = HitMap::default();
                term.draw(|f| {
                    render(f, f.area(), &state, &mut hits);
                })
                .unwrap();
                let buf = term.backend().buffer();
                let line = if style == TopBarStyle::Dual {
                    row_text(buf, 1)
                } else {
                    row_text(buf, 0)
                };
                let anchors: Vec<usize> = if style == TopBarStyle::Dual {
                    let needles = if w >= 192 {
                        ["Compute", "Pools", "Key", "42 runs/24h", "alert"]
                    } else {
                        ["Cmp", "Pls", "Key", "42 runs/24h", "alert"]
                    };
                    needles
                        .iter()
                        .map(|n| {
                            line.find(n).unwrap_or_else(|| {
                                panic!("missing {n} at {w}x{h} pct={pct}: {line}")
                            })
                        })
                        .collect()
                } else {
                    ["DEMO", "00:00:03"]
                        .iter()
                        .map(|n| {
                            line.find(n).unwrap_or_else(|| {
                                panic!("missing {n} at {w}x{h} pct={pct}: {line}")
                            })
                        })
                        .collect()
                };
                if let Some(ref expected) = baseline {
                    assert_eq!(
                        &anchors, expected,
                        "horizontal jitter at {w}x{h} pct={pct}: {line}"
                    );
                } else {
                    baseline = Some(anchors);
                }
                if style == TopBarStyle::Dual && pct < 20 {
                    assert!(line.contains('!'), "critical <20% must emit !: {line}");
                }
            }
        }
    }

    #[test]
    fn desk_integration_mounts_flush_with_zero_top_padding_and_hits() {
        // Default config starts WITHOUT AI usage row (1-row flush bar, no triangle).
        let mut default_state = test_state();
        default_state.config.top_bar.ai_usage = false;
        let mut term0 = Terminal::new(TestBackend::new(160, 50)).unwrap();
        term0
            .draw(|f| draw(f, &default_state, &BTreeMap::new()))
            .unwrap();
        let buf0 = term0.backend().buffer();
        let r0_def = row_text(buf0, 0);
        assert!(
            r0_def.starts_with("▌CYBERCENTER"),
            "brand not flush left: {r0_def}"
        );
        assert!(
            !r0_def.contains('◢'),
            "triangle should be removed: {r0_def}"
        );
        let r1_def = row_text(buf0, 1);
        assert!(
            r1_def.contains('┌') || r1_def.contains('┏'),
            "default no-AI bar must be 1 row: {r1_def}"
        );

        let mut state = test_state();
        state.config.top_bar.row1 = vec![
            TopBarModule::Brand,
            TopBarModule::Dashboard,
            TopBarModule::Spacer,
            TopBarModule::Controls,
            TopBarModule::Mode,
            TopBarModule::Clock,
        ];
        let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
        let mut hits = HitMap::default();
        term.draw(|f| draw_with_fx(f, &state, &BTreeMap::new(), &mut hits, None))
            .unwrap();
        let buf = term.backend().buffer();
        assert!(row_text(buf, 0).starts_with("▌CYBERCENTER"));
        assert!(row_text(buf, 1).contains("Pri"));
        assert!(!row_text(buf, 1).contains('✓'));
        // Body tactical panel mounts flush at row 2 (zero gap row!).
        let row2 = row_text(buf, 2);
        assert!(
            row2.contains('┌') || row2.contains('┏'),
            "row 2 not flush: {row2}"
        );
        // Controls hit targets live on row 0!
        let r0_targets: Vec<_> = hits
            .regions
            .iter()
            .flatten()
            .filter(|r| r.rect.y == 0)
            .map(|r| r.target)
            .collect();
        assert!(r0_targets.contains(&HitTarget::ThemePill));
        assert!(r0_targets.contains(&HitTarget::LayoutPill));
    }

    #[test]
    fn standby_off_ai_toggle_and_preview_behave_cleanly() {
        // Auto + ai_usage=true + standby renders helpful setup STANDBY line on row 1.
        let mut state = test_state();
        state.config.top_bar.style = TopBarStyle::Auto;
        state.ai_usage = AiUsageState::default();
        let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
        term.draw(|f| draw(f, &state, &BTreeMap::new())).unwrap();
        let r1 = row_text(term.backend().buffer(), 1);
        assert!(r1.contains("STANDBY") && r1.contains("Top Bar"), "{r1}");

        // Off reclaims all top rows so body mounts at y = 0.
        state.config.top_bar.style = TopBarStyle::Off;
        term.draw(|f| draw(f, &state, &BTreeMap::new())).unwrap();
        let r0 = row_text(term.backend().buffer(), 0);
        assert!(
            r0.contains('┌') || r0.contains('┏'),
            "Off body not at y=0: {r0}"
        );

        // Preview renders 1 row by default (ai_usage=false), 2 rows when enabled at 160x50,
        // and 1 row at 80x24 Auto, while respecting reduced_color & ascii.
        let mut pcfg = Config::default();
        pcfg.ensure_dashboards();
        pcfg.ascii = true;
        pcfg.reduced_color = true;
        let demo_ai = demo_ai_usage(42, 90);
        let mut preview_term = Terminal::new(TestBackend::new(92, 2)).unwrap();
        let mut used = 0;
        preview_term
            .draw(|f| {
                let pctx = PreviewContext {
                    term_area: Rect::new(0, 0, 160, 50),
                    config: &pcfg,
                    dashboard: 0,
                    mode: Mode::Demo,
                    ai_usage: &demo_ai,
                };
                used = render_preview(f, f.area(), &pctx);
            })
            .unwrap();
        assert_eq!(used, 1);

        pcfg.top_bar.ai_usage = true;
        preview_term
            .draw(|f| {
                let pctx = PreviewContext {
                    term_area: Rect::new(0, 0, 160, 50),
                    config: &pcfg,
                    dashboard: 0,
                    mode: Mode::Demo,
                    ai_usage: &demo_ai,
                };
                used = render_preview(f, f.area(), &pctx);
            })
            .unwrap();
        assert_eq!(used, 2);
        let pbuf = preview_term.backend().buffer();
        assert!(pbuf.content.iter().all(|c| c.symbol().is_ascii()));
        assert!(
            pbuf.content
                .iter()
                .all(|c| c.fg == Color::White && c.bg == Color::Black)
        );
        preview_term
            .draw(|f| {
                let pctx = PreviewContext {
                    term_area: Rect::new(0, 0, 80, 24),
                    config: &pcfg,
                    dashboard: 0,
                    mode: Mode::Demo,
                    ai_usage: &demo_ai,
                };
                used = render_preview(f, f.area(), &pctx);
            })
            .unwrap();
        assert_eq!(used, 1);
    }
}
