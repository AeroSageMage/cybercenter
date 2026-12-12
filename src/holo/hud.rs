//! Mecha / holographic cockpit tactical panel framing with exact 1-cell border inset.
use crate::theme::{self, EDGE, GRID, MUTED, PANEL, TEXT, bold, fg, write};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Margin, Rect},
    style::Color,
    text::Span,
};

/// Draws a precision tactical cockpit panel frame and returns the exact 1-cell inner rect.
pub fn plate(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    tag: &str,
    accent: Color,
    active: bool,
    ascii: bool,
) -> Rect {
    if area.is_empty() {
        return area;
    }
    let buf = frame.buffer_mut();
    theme::fill(buf, area, PANEL);
    if area.width < 2 || area.height < 2 {
        return Rect::default();
    }
    draw_rails(buf, area, if active { EDGE } else { GRID }, ascii);
    if active {
        draw_brackets(buf, area, accent, ascii);
    } else {
        draw_quiet_corners(buf, area, EDGE, ascii);
    }
    draw_header_badges(buf, area, title, tag, accent, active, ascii);
    area.inner(Margin::new(1, 1))
}

fn draw_rails(buf: &mut Buffer, area: Rect, color: Color, ascii: bool) {
    let (h_ch, v_ch) = if ascii { ('-', '|') } else { ('─', '│') };
    let (left, right) = (area.left(), area.right() - 1);
    let (top, bot) = (area.top(), area.bottom() - 1);
    for x in left..=right {
        buf[(x, top)].set_char(h_ch).set_fg(color);
        buf[(x, bot)].set_char(h_ch).set_fg(color);
    }
    for y in (top + 1)..bot {
        buf[(left, y)].set_char(v_ch).set_fg(color);
        buf[(right, y)].set_char(v_ch).set_fg(color);
    }
}

fn draw_quiet_corners(buf: &mut Buffer, area: Rect, color: Color, ascii: bool) {
    let [tl, tr, bl, br] = if ascii {
        ['+', '+', '+', '+']
    } else {
        ['┌', '┐', '└', '┘']
    };
    let (l, r, t, b) = (area.left(), area.right() - 1, area.top(), area.bottom() - 1);
    buf[(l, t)].set_char(tl).set_fg(color);
    buf[(r, t)].set_char(tr).set_fg(color);
    buf[(l, b)].set_char(bl).set_fg(color);
    buf[(r, b)].set_char(br).set_fg(color);
}

fn draw_brackets(buf: &mut Buffer, area: Rect, accent: Color, ascii: bool) {
    let [tl, tr, bl, br, h, v] = if ascii {
        ['+', '+', '+', '+', '=', '|']
    } else {
        ['┏', '┓', '┗', '┛', '━', '┃']
    };
    let (l, r, t, b) = (area.left(), area.right() - 1, area.top(), area.bottom() - 1);
    let style = bold(accent);
    buf[(l, t)].set_char(tl).set_style(style);
    buf[(r, t)].set_char(tr).set_style(style);
    buf[(l, b)].set_char(bl).set_style(style);
    buf[(r, b)].set_char(br).set_style(style);
    let h_span = ((area.width.saturating_sub(4)) / 2).min(2);
    for d in 1..=h_span {
        buf[(l + d, t)].set_char(h).set_style(style);
        buf[(r - d, t)].set_char(h).set_style(style);
        buf[(l + d, b)].set_char(h).set_style(style);
        buf[(r - d, b)].set_char(h).set_style(style);
    }
    if area.height >= 5 {
        buf[(l, t + 1)].set_char(v).set_style(style);
        buf[(r, t + 1)].set_char(v).set_style(style);
        buf[(l, b - 1)].set_char(v).set_style(style);
        buf[(r, b - 1)].set_char(v).set_style(style);
    }
}

fn draw_header_badges(
    buf: &mut Buffer,
    area: Rect,
    title: &str,
    tag: &str,
    accent: Color,
    active: bool,
    ascii: bool,
) {
    if area.width < 6 {
        return;
    }
    let badge = badge_text(title, active, ascii);
    let pad = if active && area.width >= 16 { 3 } else { 1 };
    let title_x = area.left() + pad;
    let title_w = area.right().saturating_sub(title_x + 1);
    let style = if active { bold(accent) } else { fg(accent) };
    write(
        buf,
        Rect::new(title_x, area.top(), title_w, 1),
        &badge,
        style,
    );
    draw_tag_badge(buf, area, Span::raw(&badge).width(), tag, active);
}

fn badge_text(title: &str, active: bool, ascii: bool) -> String {
    match (active, ascii) {
        (true, true) => format!(" > {title} "),
        (true, false) => format!(" ▸ {title} "),
        (false, _) => format!(" {title} "),
    }
}

fn draw_tag_badge(buf: &mut Buffer, area: Rect, badge_w: usize, tag: &str, active: bool) {
    if tag.is_empty() || badge_w + tag.len() + 9 >= usize::from(area.width) {
        return;
    }
    let tag_text = if active {
        format!(" [{tag}] ")
    } else {
        format!(" {tag} ")
    };
    let tw = tag_text.len() as u16;
    let tx = area.right().saturating_sub(tw + if active { 3 } else { 1 });
    write(
        buf,
        Rect::new(tx, area.top(), tw, 1),
        &tag_text,
        fg(if active { TEXT } else { MUTED }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn tactical_plate_preserves_inner_rect_and_handles_tiny_and_ascii() {
        for (w, h, active, ascii) in [
            (1, 1, true, false),
            (4, 2, false, true),
            (40, 12, true, false),
            (40, 12, true, true),
        ] {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| {
                let area = f.area();
                let inner = plate(f, area, "05 WIREFRAME", "SYNTH", theme::MINT, active, ascii);
                if w >= 2 && h >= 2 {
                    assert_eq!(inner, area.inner(Margin::new(1, 1)));
                }
            })
            .unwrap();
            if ascii {
                assert!(
                    term.backend()
                        .buffer()
                        .content
                        .iter()
                        .all(|c| c.symbol().is_ascii())
                );
            }
        }
    }
}
