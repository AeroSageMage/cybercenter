use super::*;
use crate::{
    holo::hud::PaneFocus,
    keymap::FocusMode,
    layout::{DeskZone, HitMap, HitTarget, LayoutPlan},
    theme::{AMBER, BAR, BASE, EDGE, MINT, MUTED, TEAL, TEXT, bold, fg, right, row, write},
};
use ratatui::text::Span;

pub(super) fn draw_into(frame: &mut Frame, state: &ViewState, raw: &Sources, hits: &mut HitMap) {
    let area = frame.area();
    let enabled = state.enabled_widget_indices();
    if enabled.is_empty() {
        write(
            frame.buffer_mut(),
            area,
            "No enabled channels. G Config   R Replace",
            fg(AMBER),
        );
        return;
    }
    let selected = if enabled.contains(&state.selected) {
        state.selected
    } else {
        enabled[0]
    };
    if area.width < 20 || area.height < 8 {
        pane(
            frame,
            area,
            state,
            selected,
            PaneFocus::Active,
            &instance_snapshots(state, selected, raw),
            hits,
        );
        return;
    }
    let header_height = top_bar::render(frame, area, state, hits);
    let body = crate::layout::body_rect(area, header_height);
    let count = capacity(area.width, area.height);
    if count == 1 || matches!(state.screen, Screen::Fullscreen) {
        let pfocus = if state.is_widget_active() {
            PaneFocus::Active
        } else {
            PaneFocus::Highlighted
        };
        pane(
            frame,
            body,
            state,
            selected,
            pfocus,
            &instance_snapshots(state, selected, raw),
            hits,
        );
    } else {
        wall(frame, body, state, raw, &enabled, hits);
    }
    footer(frame, area, state, hits);
}

struct SnapshotCache<'a> {
    entries: Vec<(usize, ReadySources<'a>)>,
}

impl<'a> SnapshotCache<'a> {
    fn new() -> Self {
        Self {
            entries: Vec::with_capacity(22),
        }
    }

    fn insert(&mut self, index: usize, sources: ReadySources<'a>) {
        self.entries.push((index, sources));
    }

    fn get_or_insert_with(
        &mut self,
        index: usize,
        make: impl FnOnce() -> ReadySources<'a>,
    ) -> &ReadySources<'a> {
        let pos = match self.entries.iter().position(|(i, _)| *i == index) {
            Some(pos) => pos,
            None => {
                self.entries.push((index, make()));
                self.entries.len() - 1
            }
        };
        &self.entries[pos].1
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn iter(&self) -> impl Iterator<Item = (usize, &ReadySources<'a>)> {
        self.entries.iter().map(|(i, sources)| (*i, sources))
    }
}

fn wall(
    frame: &mut Frame,
    area: Rect,
    state: &ViewState,
    raw: &Sources,
    enabled: &[usize],
    hits: &mut HitMap,
) {
    let count = capacity(frame.area().width, frame.area().height);
    let plan = state.layout_plan(area, count, enabled);
    let mut cached = SnapshotCache::new();
    if let Some(rail) = plan.rail {
        for &index in enabled.iter().skip(plan.page_start).take(plan.page_len) {
            cached.insert(index, instance_snapshots(state, index, raw));
        }
        directory(frame, rail, state, &plan, &cached, hits);
    }
    let rail_focused = plan.rail.is_some()
        && state.nav.focus == FocusMode::Mainframe
        && state.nav.zone == DeskZone::Rail;
    for slot in plan.panes_slice().iter().flatten() {
        let data =
            cached.get_or_insert_with(slot.index, || instance_snapshots(state, slot.index, raw));
        let pfocus = pane_focus(state, slot.index, rail_focused);
        pane(frame, slot.rect, state, slot.index, pfocus, data, hits);
    }
}

fn pane_focus(state: &ViewState, index: usize, rail_focused: bool) -> PaneFocus {
    if rail_focused || index != state.selected {
        return PaneFocus::Idle;
    }
    if state.is_widget_active() {
        PaneFocus::Active
    } else {
        PaneFocus::Highlighted
    }
}

fn directory<'a>(
    frame: &mut Frame,
    rect: Rect,
    state: &ViewState,
    plan: &LayoutPlan,
    data: &SnapshotCache<'a>,
    hits: &mut HitMap,
) {
    let start = plan.page_start;
    let tag = format!("{:02}–{:02}", start + 1, start + data.len());
    let rail_focus = if state.nav.focus == FocusMode::Mainframe && state.nav.zone == DeskZone::Rail
    {
        PaneFocus::Highlighted
    } else {
        PaneFocus::Idle
    };
    let accent = if rail_focus == PaneFocus::Highlighted {
        MINT
    } else {
        MUTED
    };
    let inner = crate::holo::hud::plate(
        frame,
        rect,
        "CHANNELS",
        &tag,
        accent,
        rail_focus,
        state.ascii,
    );
    if inner.is_empty() {
        return;
    }
    let stride = ((inner.height.saturating_sub(1) as usize / data.len().max(1)).clamp(1, 3)) as u16;
    let top = u16::from(inner.height as usize > data.len() * stride as usize + 1);
    for (n, (i, sources)) in data.iter().enumerate() {
        let y = top + n as u16 * stride;
        hits.push(
            Rect::new(
                inner.x,
                inner.y + y,
                inner.width,
                stride.min(inner.height.saturating_sub(y)),
            ),
            HitTarget::RailSlot(i),
        );
        directory_entry(frame, row(inner, y), state, plan, i);
        if stride > 1 {
            directory_summary(frame, row(inner, y + 1), state, i, sources);
        }
    }
    directory_footer(
        frame,
        inner,
        state,
        start,
        data.len(),
        top + data.len() as u16 * stride,
    );
}

fn directory_summary(
    frame: &mut Frame,
    r: Rect,
    state: &ViewState,
    i: usize,
    sources: &dyn SnapshotLookup,
) {
    let w = &state.widgets()[i];
    let mut s = summary(w, sources);
    if state.mode == Mode::Default && origin(w.kind, sources, state.mode) == "SIM" {
        s = format!("SIM · {s}");
    }
    theme::ellipsize(frame.buffer_mut(), inset_left(r, 4), &s, fg(MUTED));
}

fn directory_footer(
    frame: &mut Frame,
    inner: Rect,
    state: &ViewState,
    start: usize,
    count: usize,
    used: u16,
) {
    if used >= inner.height {
        return;
    }
    let size = capacity(frame.area().width, frame.area().height);
    let pages = panel_count(state).div_ceil(size);
    let status = if pages > 1 {
        format!(" PgUp/Dn  {}/{}", start / size + 1, pages)
    } else {
        format!(" {count} channels")
    };
    write(
        frame.buffer_mut(),
        row(inner, inner.height - 1),
        &status,
        fg(MUTED),
    );
}

fn directory_entry(frame: &mut Frame, r: Rect, state: &ViewState, plan: &LayoutPlan, i: usize) {
    let w = &state.widgets()[i];
    let active = i == state.selected;
    let buf = frame.buffer_mut();
    let style = if active { theme::selected() } else { fg(TEXT) };
    buf.set_style(r, style);
    let marker = if active { "▸" } else { " " };
    let index = format!("{marker}{:02} ", state.channel_number(i));
    let badge = rail_slot_badge(plan, i, state.ascii);
    let text_rect = Rect {
        width: r.width.saturating_sub(2),
        ..r
    };
    theme::ellipsize(buf, text_rect, &format!("{index}{}", w.label()), style);
    if !active {
        write(buf, text_rect, &index, fg(TEAL));
    }
    if r.width >= 10 {
        let bstyle = if active {
            style
        } else if badge == "·" || badge == "." {
            fg(MUTED)
        } else {
            fg(TEAL)
        };
        right(buf, r, badge, bstyle);
    }
}

fn rail_slot_badge(plan: &LayoutPlan, widget_index: usize, ascii: bool) -> &'static str {
    match plan.slot_for_widget(widget_index) {
        Some(0) => "H",
        Some(1) => "1",
        Some(2) => "2",
        Some(3) => "3",
        Some(4) => "4",
        Some(5) => "5",
        _ if ascii => ".",
        _ => "·",
    }
}

fn inset_left(r: Rect, n: u16) -> Rect {
    let n = r.width.min(n);
    Rect::new(r.x + n, r.y, r.width - n, r.height)
}

fn summary(widget: &Widget, sources: &dyn SnapshotLookup) -> String {
    if let Some(text) = structural_summary(widget, sources) {
        return text;
    }
    let Some(key) = widget.kind.source_key() else {
        return widget.kind.description().into();
    };
    let Some(s) = sources.get(key) else {
        return "AWAITING SOURCE".into();
    };
    finish_summary(s, kind_summary(widget.kind, s))
}

fn structural_summary(widget: &Widget, sources: &dyn SnapshotLookup) -> Option<String> {
    match widget.kind {
        Kind::Wireframe => Some(widget.mesh.name().into()),
        Kind::Globe => {
            let mut count = 0;
            sources.visit(&mut |_, snap| count += snap.points.len());
            Some(format!("{count} map points"))
        }
        _ => None,
    }
}

fn kind_summary(kind: Kind, s: &Snapshot) -> String {
    match kind {
        _ if !s.has_observations() && s.error.is_some() => "SOURCE ERROR".into(),
        _ if !s.has_observations() => "AWAITING SOURCE".into(),
        Kind::Satellites => format!("{} objects", s.points.len()),
        Kind::Threats => threat_summary(s),
        Kind::GlobalThreats => global_threat_summary(s),
        Kind::Weather => weather_summary(s),
        Kind::Seismology => s
            .seismic
            .as_ref()
            .map(|r| format!("{} events · M{:.1}", r.events.len(), r.max_magnitude))
            .unwrap_or_default(),
        Kind::WeatherRadar => s
            .radar
            .as_ref()
            .map(|r| format!("{} storms · {} active", r.cyclones.len(), r.active_count))
            .unwrap_or_default(),
        Kind::Flights => format!("{} aircraft", s.points.len()),
        Kind::System => system_summary(s),
        Kind::GridPulse => grid_summary(s),
        _ => generic_line_summary(s),
    }
}

fn threat_summary(s: &Snapshot) -> String {
    s.threats
        .as_ref()
        .and_then(|r| r.sources.as_ref())
        .map(|r| format!("{} reported sources", r.len()))
        .unwrap_or_else(|| format!("{} map points", s.points.len()))
}

fn global_threat_summary(s: &Snapshot) -> String {
    s.threats
        .as_ref()
        .and_then(|r| r.indicators.as_ref())
        .map(|i| format!("{} IPs · {} CC", i.total, i.countries.len()))
        .unwrap_or_else(|| "World threat grid".into())
}

fn weather_summary(s: &Snapshot) -> String {
    s.lines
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
        .unwrap_or_default()
}

fn grid_summary(s: &Snapshot) -> String {
    s.grid.as_ref().map_or_else(
        || "AWAITING SOURCE".into(),
        |g| match (&g.mix, g.periods.len()) {
            (Some(mix), n) if n > 0 => format!("{} fuels · {n} periods", mix.fuels.len()),
            (Some(mix), _) => format!("{} fuel shares", mix.fuels.len()),
            (None, n) => format!("{n} periods"),
        },
    )
}

fn generic_line_summary(s: &Snapshot) -> String {
    s.lines
        .first()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| "AWAITING SOURCE".into())
}

fn finish_summary(s: &Snapshot, detail: String) -> String {
    if s.error.is_some() && s.has_observations() && !s.source.starts_with("LOCAL DISPLAY DATA") {
        format!("CACHED · {detail}")
    } else {
        detail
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

pub(super) fn origin(kind: Kind, data: &dyn SnapshotLookup, mode: Mode) -> &'static str {
    if let Some(label) = fixed_origin(kind, mode) {
        return label;
    }
    let Some(key) = kind.source_key() else {
        return "SYNTH";
    };
    data.get(key)
        .map(|s| snapshot_origin(kind, s))
        .unwrap_or("WAIT")
}

fn fixed_origin(kind: Kind, mode: Mode) -> Option<&'static str> {
    match kind {
        Kind::PulseLog => Some("BUS"),
        Kind::Scope if mode == Mode::Demo => Some("SIM"),
        Kind::Scope => Some("AUDIO"),
        Kind::Globe => Some("COMPOSITE"),
        Kind::Opsec => Some("OPSEC"),
        _ => None,
    }
}

fn snapshot_origin(kind: Kind, s: &Snapshot) -> &'static str {
    if s.source.starts_with("LOCAL DISPLAY DATA") {
        return "SIM";
    }
    if s.error.is_some() {
        return if s.has_observations() {
            "CACHED"
        } else {
            "ERROR"
        };
    }
    if !s.has_observations() {
        return "WAIT";
    }
    match kind {
        Kind::System => "HOST",
        Kind::Moon => "CALC",
        Kind::Probe => "PROBE",
        _ => "FEED",
    }
}

fn pane(
    frame: &mut Frame,
    r: Rect,
    state: &ViewState,
    index: usize,
    pfocus: PaneFocus,
    data: &dyn SnapshotLookup,
    hits: &mut HitMap,
) {
    hits.push(r, HitTarget::Pane(index));
    let widget = &state.widgets()[index];
    let scene = scene(state, widget, data);
    let title = format!("{:02} {}", state.channel_number(index), widget.label());
    let accent = if pfocus != PaneFocus::Idle {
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
        pfocus,
        state.ascii,
    );
    scenes::render(frame.buffer_mut(), inner, widget.kind, &scene);
    if pfocus == PaneFocus::Highlighted {
        draw_highlight_prompt(frame, r, widget.kind, state.ascii);
        return;
    }
    if pfocus == PaneFocus::Active {
        draw_active_chrome(frame, inner, state, widget.kind, &scene, data, hits);
    }
}

fn draw_highlight_prompt(frame: &mut Frame, r: Rect, kind: Kind, ascii: bool) {
    if r.width < 26 || r.height < 4 {
        return;
    }
    let prompt = match (kind.is_interactive(), ascii) {
        (true, true) => " [E Engage] ",
        (true, false) => " ▸ E Engage ",
        (false, true) => " [E Full] ",
        (false, false) => " ▸ E Full ",
    };
    let border_bottom = Rect::new(r.x + 3, r.bottom() - 1, r.width.saturating_sub(6), 1);
    right(frame.buffer_mut(), border_bottom, prompt, fg(TEAL));
}

fn draw_active_chrome(
    frame: &mut Frame,
    inner: Rect,
    state: &ViewState,
    kind: Kind,
    scene: &SceneState,
    data: &dyn SnapshotLookup,
    hits: &mut HitMap,
) {
    hits.focused_inner = Some(inner);
    if kind == Kind::Flights {
        if state.flight_search.active {
            dialogs::flights(frame, inner, &state.flight_search, data);
            return;
        }
        flight_controls(frame, inner, scene, hits);
    }
    register_pane_tabs(kind, inner, scene, hits);
    register_track_hits(kind, inner, scene, hits);
    if kind == Kind::Wireframe && inner.width >= 27 && inner.height >= 9 {
        let line = row(theme::inset(inner, 1, 0), inner.height - 1);
        write(
            frame.buffer_mut(),
            line,
            "WASD Orbit  V Model  T Reset",
            fg(MUTED),
        );
    }
}

fn flight_controls(frame: &mut Frame, inner: Rect, scene: &SceneState, hits: &mut HitMap) {
    if inner.width < 23 || inner.is_empty() {
        return;
    }
    let flights = scene.snapshots.get("flights");
    // The scene reserves the first row for feed errors above the map.
    let offset = u16::from(flights.is_some_and(|s| s.error.is_some()) && inner.height > 1);
    let map = Rect::new(
        inner.x,
        inner.y + offset,
        inner.width,
        inner.height - offset,
    );
    if flights.is_some_and(|s| !s.points.is_empty()) && !scene.tracking.is_some_and(|t| t.table) {
        push_tabs(
            hits,
            &crate::map_proj::tab_rects(map, scene.air_projection),
            HitTarget::AirProjTab,
        );
    }
    let line = row(map, 0);
    if line.width >= 48 {
        let pill = Rect::new(line.right() - 23, line.y, 10, line.height);
        write(frame.buffer_mut(), pill, "[F] SEARCH", bold(BASE).bg(TEAL));
        hits.push(pill, HitTarget::FlightSearch);
    }
}

fn register_pane_tabs(kind: Kind, inner: Rect, scene: &scenes::SceneState<'_>, hits: &mut HitMap) {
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
        Kind::GlobalThreats => push_tabs(
            hits,
            &crate::global_threats::tab_rects(inner, scene.global_threat_ctrl.view),
            HitTarget::GlobalThreatTab,
        ),
        Kind::Seismology => push_tabs(
            hits,
            &crate::seismology::tab_rects(inner, scene.seismic_ctrl.view),
            HitTarget::SeismicTab,
        ),
        Kind::WeatherRadar => {
            push_tabs(
                hits,
                &crate::radar_view::tab_rects(inner, scene.radar_ctrl.view),
                HitTarget::RadarTab,
            );
            if scene.radar_ctrl.view == crate::radar_view::RadarView::Cyclone {
                push_tabs(
                    hits,
                    &crate::radar_view::proj_tab_rects(inner, scene.radar_ctrl.projection),
                    HitTarget::RadarProjTab,
                );
            }
        }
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

fn register_track_hits(kind: Kind, inner: Rect, scene: &scenes::SceneState<'_>, hits: &mut HitMap) {
    let (tour, items) = match kind {
        Kind::WeatherRadar => crate::radar_view::interactive_rects(
            inner,
            scene
                .snapshots
                .get("radar")
                .and_then(|s| s.radar.as_deref()),
            scene.radar_ctrl,
            scene.tick,
            scene.observer,
            scene.ascii,
        ),
        Kind::Flights | Kind::Satellites => crate::scenes::tracked_list_hits(inner, kind, scene),
        Kind::Seismology => {
            let pill = crate::seismology::tour_pill_rect(
                inner,
                scene
                    .snapshots
                    .get("seismology")
                    .and_then(|s| s.seismic.as_deref()),
                scene.seismic_ctrl,
                scene.tick,
                scene.ascii,
            );
            ((!pill.is_empty()).then_some(pill), Vec::new())
        }
        Kind::GlobalThreats => {
            let pill = crate::global_threats::tour_pill_rect(inner);
            ((!pill.is_empty()).then_some(pill), Vec::new())
        }
        Kind::Weather => scene
            .snapshots
            .get("weather")
            .map_or((None, Vec::new()), |s| {
                crate::weather_view::interactive_rects(inner, s)
            }),
        Kind::Stocks => scene
            .snapshots
            .get("stocks")
            .map_or((None, Vec::new()), |s| {
                crate::stocks_view::interactive_rects(inner, s)
            }),
        _ => (None, Vec::new()),
    };
    if let Some(rect) = tour
        && !rect.is_empty()
    {
        hits.push(rect, HitTarget::ToggleTour);
    }
    for (rect, idx) in items {
        if !rect.is_empty() {
            hits.push(rect, HitTarget::SelectTrackItem(idx));
        }
    }
}

fn push_tabs(hits: &mut HitMap, tabs: &[(Rect, u8)], target: fn(u8) -> HitTarget) {
    for &(rect, tab) in tabs {
        if !rect.is_empty() {
            hits.push(rect, target(tab));
        }
    }
}

fn write_rule(buf: &mut ratatui::buffer::Buffer, r: Rect, style: ratatui::style::Style) {
    const RULE_CHUNK: &str = "────────────────────────────────────────────────────────────────";
    if r.is_empty() {
        return;
    }
    let chunk_width = RULE_CHUNK.chars().count() as u16;
    let mut x = r.x;
    let mut remaining = r.width;
    while remaining > 0 {
        let width = remaining.min(chunk_width);
        let bytes = usize::from(width) * '─'.len_utf8();
        write(
            buf,
            Rect::new(x, r.y, width, r.height),
            &RULE_CHUNK[..bytes],
            style,
        );
        x = x.saturating_add(width);
        remaining -= width;
    }
}

fn footer(frame: &mut Frame, area: Rect, state: &ViewState, hits: &mut HitMap) {
    let top = row(area, area.height - 2);
    let line = row(area, area.height - 1);
    let buf = frame.buffer_mut();
    write_rule(buf, top, fg(EDGE));
    if !state.notice.is_empty() {
        write(buf, top, &format!(" {} ", state.notice), fg(AMBER).bg(BASE));
    }
    theme::fill(buf, line, BAR);
    if state.nav.quit_armed {
        write(
            buf,
            line,
            " Press Q again to quit  (any other key cancels) ",
            bold(BASE).bg(AMBER),
        );
        return;
    }
    let active = state.is_widget_active();
    let fullscreen = matches!(state.screen, Screen::Fullscreen);
    let entries = footer_entries(state, active, fullscreen);
    let prefix = if active {
        format!(
            " {} {} ",
            if state.ascii { "*" } else { "◆" },
            state.widget().label()
        )
    } else {
        String::new()
    };
    let keys_width = Span::raw(&prefix).width() as u16 + entries_width(&entries);
    let status = motion_status(state, area.width, keys_width);
    let left_width = if area.width >= 45 {
        area.width.saturating_sub(Span::raw(&status).width() as u16)
    } else {
        area.width
    };
    footer_keys(buf, line, left_width, &prefix, &entries, hits);
    if area.width >= 45 {
        right(
            buf,
            line,
            &status,
            fg(if state.paused { AMBER } else { TEAL }),
        );
    }
}

fn footer_entries(
    state: &ViewState,
    active: bool,
    fullscreen: bool,
) -> Vec<(&'static str, &'static str)> {
    if active {
        return crate::keymap::widget_footer_entries(state.widget().kind, fullscreen);
    }
    let engage = if state.nav.zone == DeskZone::Rail {
        "Hero"
    } else if state.widget().kind.is_interactive() {
        "Engage"
    } else {
        "Full"
    };
    vec![
        ("WASD", "Move"),
        ("E", engage),
        ("R", "Replace"),
        ("G", "Config"),
        ("V", "Layout"),
        ("T", "Rotate"),
        ("Tab", "Ch"),
        ("C", "Theme"),
        ("X", "Src"),
        ("~", "Cmds"),
        ("Z", "Help"),
        ("QQ", "Quit"),
    ]
}

fn entries_width(entries: &[(&str, &str)]) -> u16 {
    entries
        .iter()
        .map(|(key, label)| key.len() + label.len() + 3)
        .sum::<usize>() as u16
}

fn footer_keys(
    buf: &mut ratatui::buffer::Buffer,
    line: Rect,
    left_width: u16,
    prefix: &str,
    keys: &[(&str, &str)],
    hits: &mut HitMap,
) {
    let mut x = line.x;
    if !prefix.is_empty() {
        let pw = (Span::raw(prefix).width() as u16).min(left_width);
        write(
            buf,
            Rect::new(x, line.y, pw, 1),
            prefix,
            bold(BASE).bg(MINT),
        );
        x = x.saturating_add(pw);
    }
    for &(key, label) in keys {
        let text = format!(" {key} {label} ");
        if x.saturating_sub(line.x) + text.len() as u16 > left_width {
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
        "C" => Some(HitTarget::ThemePill),
        "V" => Some(HitTarget::LayoutPill),
        _ => None,
    }
}

fn motion_status(state: &ViewState, width: u16, keys_width: u16) -> String {
    let motion = if state.paused {
        "Ⅱ PAUSED"
    } else {
        "▸ RUN"
    };
    let mode_tag = if matches!(state.screen, Screen::Fullscreen) {
        "FULL"
    } else if state.is_widget_active() {
        "WIDGET"
    } else {
        state.layout().short()
    };
    let theme = state.config.theme.short();
    let verbose = format!(
        " {motion}  /  {theme} · {mode_tag}  /  {} FPS  /  {}  ",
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
    let compact = format!(" {motion}  /  {theme} · {mode_tag} ");
    if width >= keys_width + Span::raw(&compact).width() as u16 {
        return compact;
    }
    format!(" {motion} ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn control_desk_state(widget_count: usize, selected: usize) -> ViewState {
        let mut config = crate::config::Config::default();
        config.ensure_dashboards();
        let template = config.clone();
        let widgets = &mut config.dashboards[0].widgets;
        while widgets.len() < widget_count {
            widgets.push(crate::config::Widget::new(
                crate::scenes::Kind::PulseLog,
                &template,
            ));
        }
        ViewState {
            flight_search: Default::default(),
            tick: 30,
            seed: 1,
            selected,
            secondary: selected,
            nav: Default::default(),
            paused: false,
            ascii: false,
            reduced_color: false,
            mode: Mode::Live,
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
            opsec_ctrls: Default::default(),
            global_threat_ctrls: Default::default(),
            seismic_ctrls: Default::default(),
            radar_ctrls: Default::default(),
            orbit_cameras: Default::default(),
            tracking: Default::default(),
            audio: Default::default(),
            signals: Default::default(),
            ai_usage: Default::default(),
        }
    }

    #[test]
    fn rail_distinguishes_waiting_failure_cached_and_simulated() {
        let widget = Widget::new(Kind::Weather, &crate::config::Config::default());
        let mut data = Sources::new();
        assert_eq!(origin(Kind::Weather, &data, Mode::Live), "WAIT");
        assert_eq!(summary(&widget, &data), "AWAITING SOURCE");
        let mut snapshot = Snapshot {
            error: Some("timed out".into()),
            ..Snapshot::default()
        };
        data.insert("weather".into(), snapshot.clone());
        assert_eq!(origin(Kind::Weather, &data, Mode::Live), "ERROR");
        assert_eq!(summary(&widget, &data), "SOURCE ERROR");
        snapshot.lines.push("San Francisco 12°C".into());
        data.insert("weather".into(), snapshot.clone());
        assert_eq!(origin(Kind::Weather, &data, Mode::Live), "CACHED");
        assert_eq!(summary(&widget, &data), "CACHED · San Francisco 12°C");
        snapshot.source = "LOCAL DISPLAY DATA".into();
        data.insert("weather".into(), snapshot);
        assert_eq!(origin(Kind::Weather, &data, Mode::Default), "SIM");
        assert_eq!(summary(&widget, &data), "San Francisco 12°C");
    }

    #[test]
    fn grid_rail_reports_live_data_instead_of_waiting() {
        let widget = Widget::new(Kind::GridPulse, &crate::config::Config::default());
        let mut snapshot = Snapshot::default();
        crate::grid_view::demo(&mut snapshot);
        let data = Sources::from([("grid".into(), snapshot)]);
        assert_eq!(summary(&widget, &data), "6 fuels · 96 periods");
    }

    #[test]
    fn control_desk_page_two_with_28_widgets_does_not_overflow_snapshot_cache() {
        let state = control_desk_state(28, 20);
        assert_eq!(state.enabled_widget_indices().len(), 28);
        let mut terminal = Terminal::new(TestBackend::new(160, 50)).unwrap();
        terminal
            .draw(|frame| draw(frame, &state, &Sources::new()))
            .unwrap();
    }
}
