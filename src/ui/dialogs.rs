use super::*;
use crate::theme::{AMBER, BAR, MINT, MUTED, TEAL, TEXT, bold, fg, inset, right, row, write};
use ratatui::{
    text::Line,
    widgets::{Paragraph, Wrap},
};

pub(super) fn commands(frame: &mut Frame, state: &ViewState, query: &str, cursor: usize) -> Rect {
    let items = crate::commands::items(state, query);
    let outer = theme::dialog_rect(frame.area(), crate::commands::MENU_SIZE);
    let inner = crate::commands::menu(frame, false, &format!("{} matches", items.len()));
    let inner = inset(inner, 1, 0);
    search_input(frame, inner, "~", query, "Find an action or channel");
    let list = list_area(inner);
    let entries = items
        .iter()
        .map(|c| (c.label.as_str(), c.hint))
        .collect::<Vec<_>>();
    results(frame, list, &entries, cursor);
    hint(
        frame,
        inner,
        "↑↓ Select   Enter Run   Tab Configurations   Esc Close",
    );
    outer
}

pub(super) fn picker(
    frame: &mut Frame,
    state: &ViewState,
    raw: &Sources,
    query: &str,
    cursor: usize,
) {
    let area = frame.area();
    let slot = format!("CHANNEL {:02}", state.channel_number(state.selected));
    let inner = theme::dialog(frame, area, (112, 34), "WIDGET LIBRARY", &slot);
    let inner = inset(inner, 1, 0);
    search_input(frame, inner, "/", query, "Search widgets");
    let items = picker_items(query);
    let list = list_area(inner);
    let split = if list.width >= 62 {
        (list.width / 3).clamp(21, 31)
    } else {
        list.width
    };
    let entries = items
        .iter()
        .map(|k| {
            (
                k.title(),
                if state.config.is_channel_disabled(*k) {
                    "[OFF]"
                } else {
                    ""
                },
            )
        })
        .collect::<Vec<_>>();
    results(
        frame,
        Rect {
            width: split,
            ..list
        },
        &entries,
        cursor,
    );
    if split < list.width
        && let Some(&kind) = items.get(cursor)
    {
        let preview = Rect::new(
            list.x + split + 1,
            list.y,
            list.width - split - 1,
            list.height,
        );
        preview_widget(frame, preview, state, raw, kind);
    }
    if state.notice.is_empty() {
        hint(frame, inner, "↑↓ Select   Enter Replace   Esc Back");
    } else {
        write(
            frame.buffer_mut(),
            row(inner, inner.height.saturating_sub(1)),
            &state.notice,
            fg(AMBER),
        );
    }
}

pub(super) fn flights(frame: &mut Frame, area: Rect, search: &FlightSearch, data: &Sources) {
    let points = data.get("flights").map_or(&[][..], |s| &s.points[..]);
    let matches = search.matches(points);
    let total = points.len() + search.remote_results.len();
    let count = format!("{} / {} TRACKS", matches.len(), total);
    let inner = theme::dialog(frame, area, (86, 17), "AIR TRAFFIC / FLIGHT SEARCH", &count);
    if inner.is_empty() {
        return;
    }
    let inner = inset(inner, 1, 0);
    search_input(
        frame,
        inner,
        "/",
        &search.query,
        "Callsign, ICAO24, registration, type, operator, country or squawk",
    );
    let list = list_area(inner);
    let cursor = search.cursor.min(matches.len().saturating_sub(1));
    let offset = (cursor + 1).saturating_sub(list.height as usize);
    let labels: Vec<_> = matches
        .iter()
        .skip(offset)
        .take(list.height as usize)
        .map(|point| {
            let Some(a) = &point.aircraft else {
                return (point.label.clone(), "");
            };
            (
                format!(
                    "{:<10} {:<7} {:<10} {:<6} {} {}",
                    point.label,
                    a.icao.to_uppercase(),
                    a.registration,
                    a.aircraft_type,
                    a.operator,
                    a.country
                ),
                a.squawk.as_str(),
            )
        })
        .collect();
    let entries: Vec<_> = labels
        .iter()
        .map(|(name, code)| (name.as_str(), *code))
        .collect();
    results(frame, list, &entries, cursor.saturating_sub(offset));
    hint(
        frame,
        inner,
        &format!("↑↓ Select   Enter Lock   Esc Close   {}", search.status),
    );
}

fn preview_widget(frame: &mut Frame, r: Rect, state: &ViewState, raw: &Sources, kind: Kind) {
    if state.config.is_channel_disabled(kind) {
        let inner = theme::plate(frame, r, "PREVIEW", "[OFF]", AMBER);
        write(
            frame.buffer_mut(),
            inner,
            "Enter to enable and place this widget",
            fg(TEAL),
        );
        return;
    }
    let mut widget = state
        .widgets()
        .iter()
        .find(|w| w.kind == kind)
        .unwrap_or(state.widget())
        .clone();
    widget.kind = kind;
    let data = widget_snapshots(state, &widget, raw);
    let area = theme::plate(
        frame,
        r,
        "PREVIEW",
        desk::origin(kind, &data, state.mode),
        TEAL,
    );
    if area.height < 2 {
        return;
    }
    let info = inset(area, 1, 0);
    write(frame.buffer_mut(), info, kind.description(), fg(MUTED));
    let body = Rect::new(
        area.x,
        area.y + 2,
        area.width,
        area.height.saturating_sub(2),
    );
    scenes::render(
        frame.buffer_mut(),
        body,
        kind,
        &scene(state, &widget, &data),
    );
}

fn search_input(frame: &mut Frame, inner: Rect, prefix: &str, query: &str, placeholder: &str) {
    let field = row(inner, u16::from(inner.height >= 7));
    let buf = frame.buffer_mut();
    theme::fill(buf, field, BAR);
    write(buf, field, &format!(" {prefix} "), bold(MINT));
    if field.width < 5 {
        return;
    }
    let text = Rect::new(field.x + 3, field.y, field.width - 3, field.height);
    if query.is_empty() {
        write(buf, text, placeholder, fg(MUTED));
        return;
    }
    let mut start = 0;
    for (offset, ch) in query.char_indices() {
        if Line::raw(&query[start..]).width() < text.width as usize {
            break;
        }
        start = offset + ch.len_utf8();
    }
    write(buf, text, &format!("{}▏", &query[start..]), fg(TEXT));
}

fn list_area(inner: Rect) -> Rect {
    let margin = if inner.height >= 7 { 3 } else { 1 };
    Rect::new(
        inner.x,
        inner.y + margin,
        inner.width,
        inner.height.saturating_sub(margin + 2),
    )
}

fn results(frame: &mut Frame, r: Rect, items: &[(&str, &str)], cursor: usize) {
    if items.is_empty() {
        write(frame.buffer_mut(), r, "No matches", fg(AMBER));
        return;
    }
    let n = r.height as usize;
    let start = (cursor + 1).saturating_sub(n);
    let buf = frame.buffer_mut();
    for (index, (title, key)) in items.iter().enumerate().skip(start).take(n) {
        let line = row(r, (index - start) as u16);
        let active = index == cursor;
        let style = if active { theme::selected() } else { fg(TEXT) };
        buf.set_style(line, style);
        let mark = if active { "▸" } else { " " };
        let width = line.width.saturating_sub(key.len() as u16 + 2);
        write(
            buf,
            Rect { width, ..line },
            &format!("{mark} {title}"),
            style,
        );
        right(
            buf,
            line,
            &format!("{key} "),
            if active { style } else { fg(MUTED) },
        );
    }
}

fn hint(frame: &mut Frame, inner: Rect, s: &str) {
    write(
        frame.buffer_mut(),
        row(inner, inner.height.saturating_sub(1)),
        s,
        fg(TEAL),
    );
}

pub(super) fn inspector(frame: &mut Frame, state: &ViewState, data: &Sources) -> Rect {
    let widget = state.widget();
    let outer = theme::dialog_rect(frame.area(), (78, 19));
    let inner = theme::dialog(
        frame,
        frame.area(),
        (78, 19),
        "SOURCE INSPECTOR",
        &format!("CH {:02}", state.channel_number(state.selected)),
    );
    let inner = inset(inner, 1, 0);
    write(
        frame.buffer_mut(),
        row(inner, 1),
        widget.label(),
        bold(MINT),
    );
    let lines = source_lines(widget.kind, data, state.clock())
        .into_iter()
        .map(Line::raw)
        .collect::<Vec<_>>();
    let body = Rect::new(
        inner.x,
        inner.y + 3,
        inner.width,
        inner.height.saturating_sub(4),
    );
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .style(fg(TEXT)),
        body,
    );
    hint(frame, inner, "Esc Back");
    outer
}

pub(super) fn help(frame: &mut Frame) -> Rect {
    let outer = theme::dialog_rect(frame.area(), (76, 26));
    let inner = theme::dialog(frame, frame.area(), (76, 26), "KEYBOARD", "CYBERCENTER");
    let inner = inset(inner, 1, 0);
    const KEYS: &[(&str, &str)] = &[
        ("~ / ` / Ctrl+K", "Commands / Tab for Configurations"),
        ("Tab / Shift+Tab", "Next / previous channel"),
        ("Enter / Esc", "Fullscreen / back (or double-click)"),
        ("1–9 / 0", "Fullscreen channels 1–10"),
        ("PgUp / PgDn", "Previous / next channel page"),
        ("R", "Preview and replace a widget"),
        ("A", "Inspect the selected source"),
        ("← / →", "View, effect/mode, city or target"),
        ("T", "Resume tour / reset 3D / shuffle pattern"),
        ("+ / − / V", "Zoom, cycle map / radar / list"),
        ("D / Drag", "Cycle mesh, audio, proj, plasma/stars/matrix"),
        ("E / W / X / B", "Theme / layout / CRT scanlines / reactive"),
        ("S / G", "Widget settings / Configurations"),
        ("F / slash", "Flight search / F next event, storm or target"),
        ("F1–F12", "Select dashboard 1–12"),
        ("[ / ]", "Previous / next dashboard"),
        ("L / Space", "Rotate dashboards / pause motion"),
        ("C", "Reduced colors (ASCII in Commands/Settings)"),
        ("Z / ? / Q", "Keyboard reference / quit"),
    ];
    for (i, (key, action)) in KEYS.iter().enumerate() {
        let line = row(inner, i as u16 + 1);
        write(
            frame.buffer_mut(),
            line,
            &format!("{key:<17}{action}"),
            fg(TEXT),
        );
        write(frame.buffer_mut(), line, key, bold(TEAL));
    }
    hint(frame, inner, "Esc Back");
    outer
}
