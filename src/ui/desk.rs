use super::*;
use crate::{
    layout::{HitMap, HitTarget},
    theme::{AMBER, BAR, BASE, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::text::Span;

pub(super) fn draw_into(frame: &mut Frame, state: &ViewState, raw: &Sources, hits: &mut HitMap) {
    let area = frame.area();
    if area.width < 20 || area.height < 8 {
        if matches!(state.screen, Screen::Opsec) {
            opsec_pane(frame, area, state, hits);
        } else {
            pane(
                frame,
                area,
                state,
                state.selected,
                &instance_snapshots(state, state.selected, raw),
                hits,
            );
        }
        return;
    }
    let header_height = if area.width >= 112 && area.height >= 32 {
        let top = u16::from(area.height >= 40);
        masthead(
            frame,
            Rect {
                y: area.y + top,
                ..area
            },
            state,
        );
        4 + top
    } else {
        header(frame, area, state);
        2
    };
    let pad = u16::from(area.width >= 64);
    let body = Rect::new(
        area.x + pad,
        area.y + header_height,
        area.width - pad * 2,
        area.height - header_height - 2,
    );
    let count = capacity(area.width, area.height);
    if matches!(state.screen, Screen::Opsec) {
        opsec_pane(frame, body, state, hits);
    } else if count == 1 || matches!(state.screen, Screen::Fullscreen) {
        pane(
            frame,
            body,
            state,
            state.selected,
            &instance_snapshots(state, state.selected, raw),
            hits,
        );
    } else {
        wall(frame, body, state, raw, count, hits);
    }
    footer(frame, area, state, count, hits);
}

fn header(frame: &mut Frame, area: Rect, state: &ViewState) {
    let line = row(area, 0);
    let buf = frame.buffer_mut();
    theme::fill(buf, line, BAR);
    write(buf, line, " ▞▞ ", bold(BASE).bg(MINT));
    let brand = Rect::new(line.x + 4, line.y, 12, 1);
    write(buf, brand, " CYBERCENTER", bold(TEXT).bg(BAR));
    let mode = match state.mode {
        Mode::Demo => "DEMO",
        Mode::Default => "AUTO",
        Mode::Live => "LIVE",
    };
    let stamp = clock_string(state.clock());
    let mut status = format!(" {mode} ");
    if area.width >= 58 {
        status.push_str(&format!("   {stamp} "));
    }
    let status_width = status.len() as u16;
    let right_x = line.right().saturating_sub(status_width).max(brand.right());
    let status_rect = Rect::new(right_x, line.y, line.right().saturating_sub(right_x), 1);
    write(buf, status_rect, &status, fg(MUTED));
    write(
        buf,
        status_rect,
        &format!(" {mode} "),
        bold(if state.mode == Mode::Demo {
            AMBER
        } else {
            TEAL
        })
        .bg(BAR),
    );
    if right_x > brand.right() + 4 {
        let w = right_x - brand.right() - 1;
        let r = Rect::new(brand.right() + 1, line.y, w, 1);
        let name = &state.config.dashboards[state.dashboard].name;
        let prefix = format!(
            " /  {:02}/{:02}  ",
            state.dashboard + 1,
            state.config.dashboards.len()
        );
        write(buf, r, &format!("{prefix}{name}"), fg(TEXT));
        write(buf, r, &prefix, fg(MUTED));
    }
}

fn masthead(frame: &mut Frame, area: Rect, state: &ViewState) {
    let buf = frame.buffer_mut();
    let strip = Rect { height: 3, ..area };
    theme::fill(buf, strip, BAR);
    if state.ascii {
        write(buf, row(strip, 1), "  // CYBERCENTER", bold(MINT));
    } else {
        wordmark(buf, strip);
    }
    let left = if state.ascii { 23 } else { 60 };
    let end = strip.right() - 36;
    let context = Rect::new(strip.x + left, strip.y, end - strip.x - left, 3);
    write(
        buf,
        context,
        &format!(
            "DASHBOARD  {:02} / {:02}",
            state.dashboard + 1,
            state.config.dashboards.len()
        ),
        fg(MUTED),
    );
    write(
        buf,
        row(context, 1),
        &state.config.dashboards[state.dashboard].name,
        bold(TEXT),
    );
    if state.config.ticker
        && !state.signals.ticker_line.is_empty()
        && strip.right() > context.x + 16
    {
        let tick_r = Rect::new(
            context.x,
            row(strip, 2).y,
            strip.right().saturating_sub(context.x + 1),
            1,
        );
        theme::ellipsize(buf, tick_r, &state.signals.ticker_line, fg(TEAL));
    }
    let feeds = Rect::new(end, strip.y, 17, 3);
    let mode = match state.mode {
        Mode::Demo => "OFFLINE DEMO",
        Mode::Live => "LIVE",
        Mode::Default => "AUTO",
    };
    write(buf, feeds, "FEED MODE", fg(MUTED));
    write(
        buf,
        row(feeds, 1),
        mode,
        bold(if state.mode == Mode::Demo {
            AMBER
        } else {
            TEAL
        }),
    );
    let clock = Rect::new(feeds.right(), strip.y, 18, 3);
    write(buf, clock, "CLOCK", fg(MUTED));
    write(buf, row(clock, 1), &clock_string(state.clock()), bold(TEXT));
}

fn wordmark(buf: &mut ratatui::buffer::Buffer, strip: Rect) {
    // Four pixels across, six high. Two scan lines share one terminal cell.
    const C: [u8; 6] = [15, 8, 8, 8, 8, 15];
    const Y: [u8; 6] = [9, 9, 9, 6, 2, 2];
    const B: [u8; 6] = [14, 9, 14, 9, 9, 14];
    const E: [u8; 6] = [15, 8, 14, 8, 8, 15];
    const R: [u8; 6] = [14, 9, 14, 12, 10, 9];
    const N: [u8; 6] = [9, 13, 13, 11, 11, 9];
    const T: [u8; 6] = [15, 2, 2, 2, 2, 2];
    for (i, glyph) in [C, Y, B, E, R, C, E, N, T, E, R].iter().enumerate() {
        for y in 0..3 {
            for x in 0..4 {
                let bit = 8 >> x;
                let k = usize::from(glyph[2 * y] & bit != 0)
                    + 2 * usize::from(glyph[2 * y + 1] & bit != 0);
                let color = if i < 5 { MINT } else { TEAL };
                buf[(strip.x + 2 + (i * 5 + x) as u16, strip.y + y as u16)]
                    .set_char([' ', '▀', '▄', '█'][k])
                    .set_fg(color);
            }
        }
    }
}

fn wall(
    frame: &mut Frame,
    area: Rect,
    state: &ViewState,
    raw: &Sources,
    count: usize,
    hits: &mut HitMap,
) {
    let plan = crate::layout::solve(
        state.layout(),
        area,
        state.selected,
        state.secondary,
        state.widgets().len(),
        count,
    );
    let start = state.selected / count * count;
    let rail_data: Option<Vec<_>> = plan.rail.map(|rail| {
        let end = (start + count).min(state.widgets().len());
        let data: Vec<_> = (start..end)
            .map(|i| instance_snapshots(state, i, raw))
            .collect();
        directory(frame, rail, state, start, &data, hits);
        data
    });
    for slot in plan.panes_slice().iter().flatten() {
        if let Some(cached) = rail_data
            .as_ref()
            .and_then(|d| slot.index.checked_sub(start).and_then(|k| d.get(k)))
        {
            pane(frame, slot.rect, state, slot.index, cached, hits);
        } else {
            let data = instance_snapshots(state, slot.index, raw);
            pane(frame, slot.rect, state, slot.index, &data, hits);
        }
    }
}

fn directory(
    frame: &mut Frame,
    rect: Rect,
    state: &ViewState,
    start: usize,
    data: &[std::sync::Arc<Sources>],
    hits: &mut HitMap,
) {
    let tag = format!("{:02}–{:02}", start + 1, start + data.len());
    let inner = crate::holo::hud::plate(frame, rect, "CHANNELS", &tag, MUTED, false, state.ascii);
    if inner.is_empty() {
        return;
    }
    let stride = ((inner.height.saturating_sub(1) as usize / data.len()).clamp(1, 3)) as u16;
    let top = u16::from(inner.height as usize > data.len() * stride as usize + 1);
    for (n, sources) in data.iter().enumerate() {
        let i = start + n;
        let y = top + n as u16 * stride;
        let line = row(inner, y);
        hits.push(
            Rect::new(
                inner.x,
                inner.y + y,
                inner.width,
                stride.min(inner.height.saturating_sub(y)),
            ),
            HitTarget::RailSlot(i),
        );
        directory_entry(frame, line, state, i);
        if stride > 1 {
            let r = row(inner, y + 1);
            let w = &state.widgets()[i];
            let mut s = summary(w, sources);
            if state.mode == Mode::Default && origin(w.kind, sources, state.mode) == "SIM" {
                s = format!("SIM · {s}");
            }
            theme::ellipsize(frame.buffer_mut(), inset_left(r, 4), &s, fg(MUTED));
        }
    }
    let used = top + data.len() as u16 * stride;
    if used < inner.height {
        let pages = state.widgets().len().div_ceil(data.len());
        let status = if pages > 1 {
            format!(" PgUp/Dn  {}/{}", start / data.len() + 1, pages)
        } else {
            format!(" {} channels", data.len())
        };
        write(
            frame.buffer_mut(),
            row(inner, inner.height - 1),
            &status,
            fg(MUTED),
        );
    }
}

fn directory_entry(frame: &mut Frame, r: Rect, state: &ViewState, i: usize) {
    let w = &state.widgets()[i];
    let active = i == state.selected;
    let buf = frame.buffer_mut();
    let style = if active { theme::selected() } else { fg(TEXT) };
    buf.set_style(r, style);
    let marker = if active { "▸" } else { " " };
    let index = format!("{marker}{:02} ", i + 1);
    theme::ellipsize(buf, r, &format!("{index}{}", w.label()), style);
    if !active {
        write(buf, r, &index, fg(TEAL));
    }
}

fn inset_left(r: Rect, n: u16) -> Rect {
    let n = r.width.min(n);
    Rect::new(r.x + n, r.y, r.width - n, r.height)
}

fn summary(widget: &Widget, sources: &Sources) -> String {
    let kind = widget.kind;
    if kind == Kind::Wireframe {
        return widget.mesh.name().into();
    }
    if kind == Kind::Globe {
        return format!(
            "{} map points",
            sources.values().map(|s| s.points.len()).sum::<usize>()
        );
    }
    let Some(key) = kind.source_key() else {
        return kind.description().into();
    };
    let Some(s) = sources.get(key) else {
        return "AWAITING SOURCE".into();
    };
    match kind {
        _ if !s.has_observations() => "AWAITING SOURCE".into(),
        Kind::Satellites => format!("{} objects", s.points.len()),
        Kind::Threats => s
            .threats
            .as_ref()
            .and_then(|r| r.sources.as_ref())
            .map(|r| format!("{} reported sources", r.len()))
            .unwrap_or_else(|| format!("{} map points", s.points.len())),
        Kind::GlobalThreats => s
            .threats
            .as_ref()
            .and_then(|r| r.indicators.as_ref())
            .map(|i| format!("{} IPs · {} CC", i.total, i.countries.len()))
            .unwrap_or_else(|| "World threat grid".into()),
        Kind::Weather => s
            .lines
            .first()
            .map(|line| {
                let fields: Vec<_> = line
                    .split_whitespace()
                    .take_while(|field| !field.contains("°C"))
                    .collect();
                let city = fields.join(" ");
                let temp = line
                    .split_whitespace()
                    .find(|field| field.contains("°C"))
                    .unwrap_or("");
                format!("{city} {temp}")
            })
            .unwrap_or_default(),
        Kind::Flights => format!("{} aircraft", s.points.len()),
        Kind::System => system_summary(s),
        _ => s
            .lines
            .first()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_else(|| "AWAITING SOURCE".into()),
    }
}

fn system_summary(s: &Snapshot) -> String {
    let cpu = match s.host.as_deref() {
        Some(h) => h.latest().and_then(|v| v.cpu).map(|c| c.busy),
        None => s.values.first().copied(),
    };
    cpu.map(|v| format!("CPU  {v:.1}%"))
        .unwrap_or_else(|| "CPU sampling".into())
}

pub(super) fn supporting(selected: usize, widget_count: usize) -> impl Iterator<Item = usize> {
    let order = if widget_count >= 14 {
        [9, 13, 0, 5, 3, 8]
    } else if widget_count >= 13 {
        [8, 12, 0, 5, 3, 9]
    } else {
        [8, 9, 0, 5, 3, 7]
    };
    order
        .into_iter()
        .filter(move |&i| i != selected && i < widget_count)
        .take(5)
}

pub(super) fn origin(kind: Kind, data: &Sources, mode: Mode) -> &'static str {
    if kind == Kind::PulseLog {
        return "BUS";
    }
    if kind == Kind::Scope {
        return if mode == Mode::Demo { "SIM" } else { "AUDIO" };
    }
    if kind == Kind::Globe {
        return "COMPOSITE";
    }
    if kind == Kind::Opsec {
        return "OPSEC";
    }
    let Some(key) = kind.source_key() else {
        return "SYNTH";
    };
    let Some(s) = data.get(key) else {
        return "WAIT";
    };
    if s.source.starts_with("LOCAL DISPLAY DATA") {
        return "SIM";
    }
    if !s.has_observations() {
        return "WAIT";
    }
    if s.error.is_some() {
        return "CACHED";
    }
    match kind {
        Kind::System => "HOST",
        Kind::Moon => "CALC",
        Kind::Probe => "PROBE",
        _ => "FEED",
    }
}

fn opsec_pane(frame: &mut Frame, r: Rect, state: &ViewState, hits: &mut HitMap) {
    let mut widget = Widget::new(Kind::Opsec, &state.config);
    widget.id = "__opsec__".into();
    let empty = Sources::new();
    let scene = scene(state, &widget, &empty);
    let inner = crate::holo::hud::plate(
        frame,
        r,
        Kind::Opsec.title(),
        "OPSEC",
        scene.accent,
        true,
        state.ascii,
    );
    scenes::render(frame.buffer_mut(), inner, Kind::Opsec, &scene);
    register_pane_tabs(Kind::Opsec, inner, true, &scene, hits);
}

fn pane(
    frame: &mut Frame,
    r: Rect,
    state: &ViewState,
    index: usize,
    data: &Sources,
    hits: &mut HitMap,
) {
    hits.push(r, HitTarget::Pane(index));
    let widget = &state.widgets()[index];
    let scene = scene(state, widget, data);
    let title = format!("{:02} {}", index + 1, widget.label());
    let accent = if state.selected == index {
        scene.accent
    } else {
        TEXT
    };
    let inner = crate::holo::hud::plate(
        frame,
        r,
        &title,
        origin(widget.kind, data, state.mode),
        accent,
        state.selected == index,
        state.ascii,
    );
    scenes::render(frame.buffer_mut(), inner, widget.kind, &scene);
    register_pane_tabs(widget.kind, inner, index == state.selected, &scene, hits);
    if index == state.selected
        && widget.kind == Kind::Wireframe
        && inner.width >= 27
        && inner.height >= 9
    {
        let line = row(theme::inset(inner, 1, 0), inner.height - 1);
        write(frame.buffer_mut(), line, "D  Change model", fg(MUTED));
    }
}

fn register_pane_tabs(
    kind: Kind,
    inner: Rect,
    selected: bool,
    scene: &scenes::SceneState<'_>,
    hits: &mut HitMap,
) {
    if !selected {
        return;
    }
    match kind {
        Kind::Scope => push_tabs(
            hits,
            &crate::scope::tab_rects(inner, scene.scope_mode),
            HitTarget::ScopeTab,
        ),
        Kind::System => push_tabs(
            hits,
            &crate::telemetry::tab_rects(inner),
            HitTarget::TelemetryTab,
        ),
        Kind::Plasma => push_tabs(
            hits,
            &crate::plasma::tab_rects(inner, scene.plasma_mode),
            HitTarget::PlasmaTab,
        ),
        Kind::Starfield => push_tabs(
            hits,
            &crate::starfield::tab_rects(inner, scene.starfield_mode),
            HitTarget::StarfieldTab,
        ),
        Kind::Matrix => push_tabs(
            hits,
            &crate::matrix::tab_rects(inner, scene.matrix_mode),
            HitTarget::MatrixTab,
        ),
        Kind::Flights if !scene.tracking.is_some_and(|t| t.table) => push_tabs(
            hits,
            &crate::map_proj::tab_rects(inner, scene.air_projection),
            HitTarget::AirProjTab,
        ),
        Kind::GlobalThreats => push_tabs(
            hits,
            &crate::global_threats::tab_rects(inner, scene.global_threat_ctrl.view),
            HitTarget::GlobalThreatTab,
        ),
        Kind::Opsec => {
            push_tabs(
                hits,
                &crate::opsec::tab_rects(inner, scene.opsec_ctrl.mode),
                HitTarget::OpsecTab,
            );
            let strike = crate::opsec::strike_rect(inner);
            if !strike.is_empty() {
                hits.push(strike, HitTarget::OpsecStrike);
            }
        }
        _ => {}
    }
}

fn push_tabs(hits: &mut HitMap, tabs: &[(Rect, u8)], target: fn(u8) -> HitTarget) {
    for &(rect, tab) in tabs {
        if !rect.is_empty() {
            hits.push(rect, target(tab));
        }
    }
}

fn footer(frame: &mut Frame, area: Rect, state: &ViewState, count: usize, hits: &mut HitMap) {
    let top = row(area, area.height - 2);
    let line = row(area, area.height - 1);
    let buf = frame.buffer_mut();
    let rule = "─".repeat(area.width as usize);
    write(buf, top, &rule, fg(EDGE));
    if !state.notice.is_empty() {
        write(buf, top, &format!(" {} ", state.notice), fg(AMBER).bg(BASE));
    }
    theme::fill(buf, line, BAR);
    let focus = if matches!(state.screen, Screen::Fullscreen | Screen::Opsec) {
        ("Esc", "Back")
    } else {
        ("Enter", "Focus")
    };
    let keys_width = footer_keys_width(focus, count);
    let status = motion_status(state, area.width, keys_width);
    let left_width = if area.width >= 45 {
        area.width.saturating_sub(Span::raw(&status).width() as u16)
    } else {
        area.width
    };
    footer_keys(buf, line, left_width, focus, count, hits);
    if area.width >= 45 {
        right(
            buf,
            line,
            &status,
            fg(if state.paused { AMBER } else { TEAL }),
        );
    }
}

fn footer_channel(count: usize) -> (&'static str, &'static str) {
    if count == 1 {
        ("Tab", "Next")
    } else {
        ("Tab", "Channel")
    }
}

fn footer_entries<'a>(
    channel: (&'a str, &'a str),
    focus: (&'a str, &'a str),
) -> [(&'a str, &'a str); 12] {
    [
        ("~", "Commands"),
        channel,
        focus,
        ("W", "Layout"),
        ("E", "Theme"),
        ("R", "Replace"),
        ("A", "Source"),
        ("S", "Settings"),
        ("D", "Mode"),
        ("X", "CRT"),
        ("Z", "Help"),
        ("Q", "Quit"),
    ]
}

fn footer_keys_width(focus: (&str, &str), count: usize) -> u16 {
    footer_entries(footer_channel(count), focus)
        .iter()
        .map(|(key, label)| key.len() + label.len() + 3)
        .sum::<usize>() as u16
}

fn footer_keys(
    buf: &mut ratatui::buffer::Buffer,
    line: Rect,
    left_width: u16,
    focus: (&str, &str),
    count: usize,
    hits: &mut HitMap,
) {
    let keys = footer_entries(footer_channel(count), focus);
    let mut x = line.x;
    for (key, label) in keys {
        let text = format!(" {key} {label} ");
        if x - line.x + text.len() as u16 > left_width {
            break;
        }
        let r = Rect::new(x, line.y, text.len() as u16, 1);
        write(buf, r, &text, fg(TEXT));
        write(buf, r, &format!(" {key}"), bold(MINT));
        if let Some(target) = footer_hit(key) {
            hits.push(r, target);
        }
        x += r.width;
    }
}

fn footer_hit(key: &str) -> Option<HitTarget> {
    match key {
        "E" => Some(HitTarget::ThemePill),
        "W" => Some(HitTarget::LayoutPill),
        _ => None,
    }
}

fn motion_status(state: &ViewState, width: u16, keys_width: u16) -> String {
    let motion = if state.paused {
        "Ⅱ PAUSED"
    } else {
        "▸ RUN"
    };
    let theme = state.config.theme.short();
    let layout = state.layout().short();
    let verbose = format!(
        " {motion}  /  {theme} · {layout}  /  {} FPS  /  {}  ",
        state.config.fps,
        if state.config.rotation.enabled {
            "ROTATE"
        } else {
            "FIXED"
        }
    );
    if width >= keys_width + Span::raw(&verbose).width() as u16 {
        return verbose;
    }
    let compact = format!(" {motion}  /  {theme} · {layout} ");
    if width >= keys_width + Span::raw(&compact).width() as u16 {
        return compact;
    }
    format!(" {motion} ")
}
