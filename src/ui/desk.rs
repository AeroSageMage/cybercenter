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
    if let Some(rail) = plan.rail {
        let end = (plan.page_start + plan.page_len).min(enabled.len());
        let indices = &enabled[plan.page_start..end];
        directory(frame, rail, state, &plan, indices, hits);
    }
    let rail_focused = plan.rail.is_some()
        && state.nav.focus == FocusMode::Mainframe
        && state.nav.zone == DeskZone::Rail;
    for slot in plan.panes_slice().iter().flatten() {
        let data = instance_snapshots(state, slot.index, raw);
        let pfocus = pane_focus(state, slot.index, rail_focused);
        pane(frame, slot.rect, state, slot.index, pfocus, &data, hits);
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

fn directory(
    frame: &mut Frame,
    rect: Rect,
    state: &ViewState,
    plan: &LayoutPlan,
    indices: &[usize],
    hits: &mut HitMap,
) {
    let start = plan.page_start;
    let tag = format!("{:02}–{:02}", start + 1, start + indices.len());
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
    let size = capacity(frame.area().width, frame.area().height);
    let pages = panel_count(state).div_ceil(size);
    let show_pager = pages > 1 && inner.height > 1;
    let rows = usize::from(inner.height.saturating_sub(u16::from(show_pager)));
    let scroll = rail_scroll(indices, state.selected, rows);
    for (n, &i) in indices.iter().skip(scroll).take(rows).enumerate() {
        let line = row(inner, n as u16);
        hits.push(line, HitTarget::RailSlot(i));
        directory_entry(frame, line, state, plan, i);
    }
    if show_pager {
        let status = format!(" PgUp/Dn  {}/{}", start / size + 1, pages);
        write(
            frame.buffer_mut(),
            row(inner, inner.height - 1),
            &status,
            fg(MUTED),
        );
    }
}

fn rail_scroll(indices: &[usize], selected: usize, rows: usize) -> usize {
    if indices.len() <= rows || rows == 0 {
        return 0;
    }
    let pos = indices.iter().position(|&i| i == selected).unwrap_or(0);
    pos.saturating_sub(rows / 2)
        .min(indices.len().saturating_sub(rows))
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
        Kind::PolarIce
        | Kind::CanyonRelief
        | Kind::TransitLab
        | Kind::Ridgecrest
        | Kind::SolarRadio
        | Kind::AerosolPrism
        | Kind::GridEclipse
        | Kind::WaveSpectrum => Some("ARCHIVE"),
        Kind::OceanCargo => Some("AIS / REPLAY"),
        Kind::Whodis if mode == Mode::Demo => Some("DEMO"),
        Kind::Whodis => Some("WHODIS"),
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
    if kind == Kind::Whodis && state.ops.whodis_search.active {
        dialogs::whodis(
            frame,
            inner,
            &state.ops.whodis_search,
            &state.ops.whodis_session,
        );
        return;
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
    if !matches!(state.ops.dvr_mode, crate::dvr::DvrMode::Live) {
        draw_dvr_bar(buf, top, state);
    } else if !state.notice.is_empty() {
        write(buf, top, &format!(" {} ", state.notice), fg(AMBER).bg(BASE));
    } else if let Some(ctx) = &state.ops.focus {
        write(
            buf,
            top,
            &format!(" {}  [Shift+Y] Copy  [Esc] Clear ", ctx.badge()),
            fg(MINT).bg(BASE),
        );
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

fn draw_dvr_bar(buf: &mut ratatui::buffer::Buffer, top: Rect, state: &ViewState) {
    let (tag, cursor) = match state.ops.dvr_mode {
        crate::dvr::DvrMode::Scrub { cursor } => ("BLACK BOX SCRUB", cursor),
        crate::dvr::DvrMode::Play { cursor, speed } => {
            let label = match speed {
                1 => "BLACK BOX 1x",
                2 => "BLACK BOX 2x",
                4 => "BLACK BOX 4x",
                _ => "BLACK BOX 8x",
            };
            (label, cursor)
        }
        crate::dvr::DvrMode::Live => return,
    };
    let (lo, hi) = state.ops.dvr_range.unwrap_or((cursor, cursor));
    let behind = hi.saturating_sub(cursor);
    let prefix = format!(" {tag} -{}:{:02} ", behind / 60, behind % 60);
    let suffix = " ,/. Scrub  Space Play  Esc Live ";
    write(buf, top, &prefix, bold(BASE).bg(AMBER));
    let bar_x = top.x + prefix.len() as u16;
    let bar_w = top
        .width
        .saturating_sub(prefix.len() as u16 + suffix.len() as u16);
    if bar_w >= 8 {
        let span = hi.saturating_sub(lo).max(1);
        let pos =
            ((cursor.saturating_sub(lo) as u128 * u128::from(bar_w - 1)) / u128::from(span)) as u16;
        let fill_ch = if state.ascii { '=' } else { '━' };
        let knob_ch = if state.ascii { '|' } else { '◆' };
        for i in 0..bar_w {
            let ch = if i == pos { knob_ch } else { fill_ch };
            let st = if i <= pos { fg(AMBER) } else { fg(MUTED) };
            write(buf, Rect::new(bar_x + i, top.y, 1, 1), &ch.to_string(), st);
        }
    }
    right(buf, top, suffix, fg(TEXT).bg(BASE));
}

fn footer_entries(
    state: &ViewState,
    active: bool,
    fullscreen: bool,
) -> Vec<(&'static str, &'static str)> {
    if active {
        return crate::keymap::footer_from_keys(
            crate::keymap::active_widget_keys(state),
            fullscreen,
        );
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
            aurora_ctrls: Default::default(),
            orbit_cameras: Default::default(),
            tracking: Default::default(),
            audio: Default::default(),
            signals: Default::default(),
            ai_usage: Default::default(),
            ops: Default::default(),
        }
    }

    #[test]
    fn rail_distinguishes_waiting_failure_cached_and_simulated() {
        let mut data = Sources::new();
        assert_eq!(origin(Kind::Weather, &data, Mode::Live), "WAIT");
        let mut snapshot = Snapshot {
            error: Some("timed out".into()),
            ..Snapshot::default()
        };
        data.insert("weather".into(), snapshot.clone());
        assert_eq!(origin(Kind::Weather, &data, Mode::Live), "ERROR");
        snapshot.lines.push("San Francisco 12°C".into());
        data.insert("weather".into(), snapshot.clone());
        assert_eq!(origin(Kind::Weather, &data, Mode::Live), "CACHED");
        snapshot.source = "LOCAL DISPLAY DATA".into();
        data.insert("weather".into(), snapshot);
        assert_eq!(origin(Kind::Weather, &data, Mode::Default), "SIM");
    }

    #[test]
    fn condensed_rail_lists_all_24_channels_without_footer_or_padding() {
        let state = control_desk_state(24, 16);
        let mut terminal = Terminal::new(TestBackend::new(160, 50)).unwrap();
        terminal
            .draw(|frame| draw(frame, &state, &Sources::new()))
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("01–24"));
        assert!(text.contains("17 COASTAL SIGNAL"));
        assert!(text.contains("24 RELEASE RADAR"));
        assert!(!text.contains("24 channels"));
        assert!(!text.contains("16 channels"));
    }

    #[test]
    fn control_desk_page_two_with_28_widgets_renders_cleanly() {
        let state = control_desk_state(28, 25);
        assert_eq!(state.enabled_widget_indices().len(), 28);
        let mut terminal = Terminal::new(TestBackend::new(160, 50)).unwrap();
        terminal
            .draw(|frame| draw(frame, &state, &Sources::new()))
            .unwrap();
    }
}
