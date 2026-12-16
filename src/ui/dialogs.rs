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

pub(super) fn help(frame: &mut Frame, state: &ViewState) -> Rect {
    let size = (122, 22);
    let outer = theme::dialog_rect(frame.area(), size);
    let tag = if state.is_widget_active() {
        "WIDGET MODE"
    } else {
        "MAINFRAME MODE"
    };
    let inner = theme::dialog(frame, frame.area(), size, "KEYBOARD SHORTCUTS", tag);
    let inner = inset(inner, 1, 0);
    if inner.width < 24 || inner.height < 6 {
        return outer;
    }
    let widget_rows = crate::keymap::widget_help_rows(state.widget().kind);
    let widget_title = format!("THIS WIDGET: {}", state.widget().kind.title());
    let move_rows: &[(&str, &str)] = &[
        ("WASD / ↑↓←→", "Move highlight / widget"),
        ("E / Enter", "Engage / Fullscreen"),
        ("Esc", "Step back one level"),
        ("Shift+Arrows", "Reorder widget slot"),
        ("Tab / S-Tab", "Next / prev channel"),
        ("PgUp / PgDn", "Prev / next page"),
        ("1–9, 0", "Jump to channel 1–10"),
        ("Mouse", "Click · 2x Full · Drag"),
    ];
    let desk_rows: &[(&str, &str)] = &[
        ("R", "Replace widget"),
        ("G", "Config (this widget)"),
        ("V", "Cycle layout (Mainframe)"),
        ("T", "Auto-rotate (Mainframe)"),
        ("C", "Cycle phosphor theme"),
        ("X", "Inspect data source"),
        ("~ / Ctrl+K", "Commands & Config"),
        ("Space", "Pause / resume motion"),
        ("[ / ] / F1–12", "Switch dashboard"),
        ("Z / ?", "Keyboard shortcuts"),
        ("QQ / Ctrl+Q", "Quit safely"),
    ];
    if inner.width >= 84 {
        let col_w = (inner.width.saturating_sub(4)) / 3;
        let c0 = Rect::new(inner.x, inner.y + 1, col_w, inner.height.saturating_sub(2));
        let c1 = Rect::new(
            inner.x + col_w + 2,
            inner.y + 1,
            col_w,
            inner.height.saturating_sub(2),
        );
        let c2 = Rect::new(
            inner.x + (col_w + 2) * 2,
            inner.y + 1,
            inner.width.saturating_sub((col_w + 2) * 2),
            inner.height.saturating_sub(2),
        );
        let active = state.is_widget_active();
        draw_help_col(frame, c0, "MOVE & FOCUS", !active, move_rows);
        draw_help_col(frame, c1, "DASHBOARD", !active, desk_rows);
        draw_help_owned_col(frame, c2, &widget_title, active, &widget_rows);
    } else {
        draw_help_col(frame, inner, "MOVE & DASHBOARD", true, move_rows);
    }
    hint(
        frame,
        inner,
        "~ Commands for CRT / Usage HUD / ASCII / Reduced color   Esc Back",
    );
    outer
}

fn draw_help_col(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    highlight: bool,
    rows: &[(&str, &str)],
) {
    let owned: Vec<_> = rows.iter().map(|&(k, d)| (k, d.to_string())).collect();
    draw_help_owned_col(frame, area, title, highlight, &owned);
}

fn draw_help_owned_col(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    highlight: bool,
    rows: &[(&str, String)],
) {
    let buf = frame.buffer_mut();
    theme::ellipsize(
        buf,
        row(area, 0),
        title,
        if highlight { bold(MINT) } else { bold(TEAL) },
    );
    for (i, (key, action)) in rows.iter().enumerate() {
        let y = i as u16 + 2;
        if y >= area.height {
            break;
        }
        let line = row(area, y);
        let kwidth = 13u16.min(line.width);
        theme::ellipsize(
            buf,
            Rect {
                width: kwidth,
                ..line
            },
            key,
            bold(TEAL),
        );
        if line.width > kwidth + 1 {
            let desc = Rect::new(line.x + kwidth + 1, line.y, line.width - kwidth - 1, 1);
            theme::ellipsize(buf, desc, action, fg(TEXT));
        }
    }
}
