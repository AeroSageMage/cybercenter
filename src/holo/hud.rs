//! Mecha / holographic cockpit tactical panel framing with exact 1-cell border inset.
use crate::theme::{self, BASE, EDGE, GRID, MUTED, PANEL, TEXT, bold, fg, write};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Margin, Rect},
    style::Color,
    text::Span,
};

/// Visual focus tier for tactical panel plates.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PaneFocus {
    #[default]
    Idle,
    Highlighted,
    Active,
}

/// Draws a precision tactical cockpit panel frame and returns the exact 1-cell inner rect.
pub fn plate(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    tag: &str,
    accent: Color,
    focus: PaneFocus,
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
    match focus {
        PaneFocus::Idle => {
            draw_rails(buf, area, GRID, ascii);
            draw_quiet_corners(buf, area, EDGE, ascii);
        }
        PaneFocus::Highlighted => {
            draw_rails(buf, area, EDGE, ascii);
            draw_brackets(buf, area, accent, ascii);
        }
        PaneFocus::Active => {
            draw_heavy_frame(buf, area, accent, ascii);
        }
    }
    draw_header_badges(buf, area, title, tag, accent, focus, ascii);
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

fn draw_heavy_frame(buf: &mut Buffer, area: Rect, accent: Color, ascii: bool) {
    let [tl, tr, bl, br, h, v] = if ascii {
        ['#', '#', '#', '#', '=', '|']
    } else {
        ['┏', '┓', '┗', '┛', '━', '┃']
    };
    let style = bold(accent);
    let (l, r, t, b) = (area.left(), area.right() - 1, area.top(), area.bottom() - 1);
    for x in (l + 1)..r {
        buf[(x, t)].set_char(h).set_style(style);
        buf[(x, b)].set_char(h).set_style(style);
    }
    for y in (t + 1)..b {
        buf[(l, y)].set_char(v).set_style(style);
        buf[(r, y)].set_char(v).set_style(style);
    }
    buf[(l, t)].set_char(tl).set_style(style);
    buf[(r, t)].set_char(tr).set_style(style);
    buf[(l, b)].set_char(bl).set_style(style);
    buf[(r, b)].set_char(br).set_style(style);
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
    focus: PaneFocus,
    ascii: bool,
) {
    if area.width < 6 {
        return;
    }
    let badge = badge_text(title, focus, ascii);
    let pad = if focus == PaneFocus::Highlighted && area.width >= 16 {
        3
    } else {
        1
    };
    let title_x = area.left() + pad;
    let title_w = area.right().saturating_sub(title_x + 1);
    let style = match focus {
        PaneFocus::Active => bold(BASE).bg(accent),
        PaneFocus::Highlighted => bold(accent),
        PaneFocus::Idle => fg(accent),
    };
    write(
        buf,
        Rect::new(title_x, area.top(), title_w, 1),
        &badge,
        style,
    );
    draw_tag_badge(buf, area, Span::raw(&badge).width(), tag, focus);
}

fn badge_text(title: &str, focus: PaneFocus, ascii: bool) -> String {
    match (focus, ascii) {
        (PaneFocus::Active, true) => format!(" [*] {title} "),
        (PaneFocus::Active, false) => format!(" ◆ {title} "),
        (PaneFocus::Highlighted, true) => format!(" > {title} "),
        (PaneFocus::Highlighted, false) => format!(" ▸ {title} "),
        (PaneFocus::Idle, _) => format!(" {title} "),
    }
}

fn draw_tag_badge(buf: &mut Buffer, area: Rect, badge_w: usize, tag: &str, focus: PaneFocus) {
    let display_tag = if focus == PaneFocus::Active {
        "ESC"
    } else {
        tag
    };
    if display_tag.is_empty() || badge_w + display_tag.len() + 9 >= usize::from(area.width) {
        return;
    }
    let focused = focus != PaneFocus::Idle;
    let tag_text = if focused {
        format!(" [{display_tag}] ")
    } else {
        format!(" {display_tag} ")
    };
    let tw = tag_text.len() as u16;
    let tx = area.right().saturating_sub(
        tw + if focus == PaneFocus::Highlighted {
            3
        } else {
            1
        },
    );
    write(
        buf,
        Rect::new(tx, area.top(), tw, 1),
        &tag_text,
        if focus == PaneFocus::Active {
            bold(TEXT)
        } else if focused {
            fg(TEXT)
        } else {
            fg(MUTED)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn tactical_plate_preserves_inner_rect_and_handles_tiny_and_ascii() {
        for (w, h, focus, ascii) in [
            (1, 1, PaneFocus::Active, false),
            (4, 2, PaneFocus::Idle, true),
            (40, 12, PaneFocus::Highlighted, false),
            (40, 12, PaneFocus::Active, false),
            (40, 12, PaneFocus::Active, true),
        ] {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| {
                let area = f.area();
                let inner = plate(f, area, "05 WIREFRAME", "SYNTH", theme::MINT, focus, ascii);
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
