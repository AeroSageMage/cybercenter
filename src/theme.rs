//! Shared phosphor palette and cell-width-aware terminal chrome.
use crate::palette::{Palette, ThemeId};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear},
};
use std::cell::Cell;

thread_local! {
    static ACTIVE_PALETTE: Cell<Palette> = const { Cell::new(ThemeId::PhosphorMint.palette()) };
}

pub fn pal() -> Palette {
    ACTIVE_PALETTE.with(Cell::get)
}

pub fn with_palette<R>(palette: Palette, f: impl FnOnce() -> R) -> R {
    let previous = ACTIVE_PALETTE.with(|cell| cell.replace(palette));
    struct Guard(Palette);
    impl Drop for Guard {
        fn drop(&mut self) {
            ACTIVE_PALETTE.with(|cell| cell.set(self.0));
        }
    }
    let _guard = Guard(previous);
    f()
}

pub const BASE: Color = Color::Rgb(7, 15, 17);
pub const PANEL: Color = Color::Rgb(11, 23, 25);
pub const BAR: Color = Color::Rgb(18, 37, 37);
pub const GRID: Color = Color::Rgb(33, 60, 56);
pub const EDGE: Color = Color::Rgb(54, 86, 77);
pub const MUTED: Color = Color::Rgb(132, 165, 153);
pub const TEXT: Color = Color::Rgb(221, 236, 222);
pub const MINT: Color = Color::Rgb(164, 248, 177);
pub const TEAL: Color = Color::Rgb(87, 210, 181);
pub const AMBER: Color = Color::Rgb(253, 193, 113);
pub const CORAL: Color = Color::Rgb(247, 146, 130);

pub fn ink(color: Color) -> Color {
    pal().ink(color)
}

pub fn fg(color: Color) -> Style {
    Style::default().fg(color)
}

pub fn bold(color: Color) -> Style {
    fg(color).add_modifier(Modifier::BOLD)
}

pub fn selected() -> Style {
    bold(BASE).bg(MINT)
}

pub fn fill(buf: &mut Buffer, area: Rect, bg: Color) {
    let clipped = area.intersection(buf.area);
    if clipped.is_empty() {
        return;
    }
    let buf_w = usize::from(buf.area.width);
    let x0 = usize::from(clipped.x - buf.area.x);
    let x1 = x0 + usize::from(clipped.width);
    let y0 = usize::from(clipped.y - buf.area.y);
    let y1 = y0 + usize::from(clipped.height);
    for y in y0..y1 {
        let row = y * buf_w;
        for cell in &mut buf.content[row + x0..row + x1] {
            cell.fg = TEXT;
            cell.bg = bg;
        }
    }
}

pub fn write(buf: &mut Buffer, area: Rect, text: &str, style: Style) {
    if area.is_empty() || text.is_empty() {
        return;
    }
    let bounds = buf.area;
    if area.x >= bounds.x
        && area.x < bounds.right()
        && area.y >= bounds.y
        && area.y < bounds.bottom()
        && text.bytes().all(|b| (b' '..=b'~').contains(&b))
    {
        // Printable ASCII has one byte, one grapheme and one cell per
        // character. Grapheme-aware rendering is still used for all other
        // text, including controls and ASCII bases with combining marks.
        let count = text
            .len()
            .min(usize::from(area.width.min(bounds.right() - area.x)));
        let start = usize::from(area.y - bounds.y) * usize::from(bounds.width)
            + usize::from(area.x - bounds.x);
        for (cell, &byte) in buf.content[start..start + count]
            .iter_mut()
            .zip(text.as_bytes())
        {
            cell.set_char(char::from(byte)).set_style(style);
        }
    } else {
        buf.set_stringn(area.x, area.y, text, usize::from(area.width), style);
    }
}

pub fn ellipsize(buf: &mut Buffer, area: Rect, text: &str, style: Style) {
    if area.is_empty() || Span::raw(text).width() <= usize::from(area.width) {
        write(buf, area, text, style);
        return;
    }
    write(
        buf,
        Rect {
            width: area.width - 1,
            ..area
        },
        text,
        style,
    );
    buf[(area.right() - 1, area.y)]
        .set_char('…')
        .set_style(style);
}

pub fn right(buf: &mut Buffer, area: Rect, text: &str, style: Style) {
    let width = Span::raw(text).width();
    if width <= usize::from(area.width) {
        let width = width as u16;
        write(
            buf,
            Rect::new(area.right() - width, area.y, width, area.height),
            text,
            style,
        );
    }
}

pub fn row(area: Rect, y: u16) -> Rect {
    Rect::new(
        area.x,
        area.y.saturating_add(y),
        area.width,
        u16::from(y < area.height),
    )
}

pub fn inset(area: Rect, x: u16, y: u16) -> Rect {
    area.inner(ratatui::layout::Margin::new(x, y))
}

pub fn plate(frame: &mut Frame, area: Rect, title: &str, tag: &str, accent: Color) -> Rect {
    let title_width = Span::raw(title).width();
    let block = Block::bordered()
        .style(fg(TEXT).bg(PANEL))
        .border_style(fg(EDGE))
        .title_top(Line::styled(format!(" {title} "), bold(accent)));
    let block = if title_width + tag.len() + 8 < area.width as usize && !tag.is_empty() {
        block.title_top(Line::styled(format!(" {tag} "), fg(MUTED)).right_aligned())
    } else {
        block
    };
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

pub fn dialog_rect(area: Rect, size: (u16, u16)) -> Rect {
    let width = size.0.min(area.width);
    let height = size.1.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

pub fn dialog(frame: &mut Frame, area: Rect, size: (u16, u16), title: &str, tag: &str) -> Rect {
    let rect = dialog_rect(area, size);
    frame.render_widget(Clear, rect);
    plate(frame, rect, title, tag, MINT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_label_path_matches_ratatui_cells_and_unicode_fallback() {
        let bounds = Rect::new(11, 17, 47, 4);
        let seed = {
            let mut buf = Buffer::empty(bounds);
            buf.set_style(bounds, fg(AMBER).bg(BAR).add_modifier(Modifier::DIM));
            buf.set_stringn(11, 18, "漢字 X", 47, bold(MINT));
            buf
        };
        let style = bold(TEXT).remove_modifier(Modifier::DIM);
        let inputs = [
            "",
            " STATUS | READY 122.52 % ",
            " ~!@#$%^&*()_+ ",
            "a\r\nb\t c",
            "A\u{0301} B",
            "世界... net",
            "A👩🏽‍💻 / C",
        ];
        for text in inputs {
            for x in [11, 12, 26, 57, 58] {
                for width in [0, 1, 5, 17, 47, 80] {
                    let area = Rect::new(x, 18, width, 1);
                    let mut old = seed.clone();
                    if !area.is_empty() {
                        old.set_stringn(area.x, area.y, text, usize::from(area.width), style);
                    }
                    let mut new = seed.clone();
                    write(&mut new, area, text, style);
                    assert_eq!(old, new, "text {text:?}, x={x}, width={width}");
                }
            }
        }
    }

    #[test]
    fn right_aligned_overflowing_labels_do_not_wrap_the_measured_width() {
        let area = Rect::new(2, 3, 60, 1);
        let mut buf = Buffer::empty(area);
        let before = buf.clone();
        let text = "X".repeat(usize::from(u16::MAX) + 2);
        right(&mut buf, area, &text, bold(TEXT));
        assert_eq!(buf, before);
    }

    #[test]
    #[ignore = "timing probe: run explicitly on a quiet machine"]
    fn compare_ascii_label_writers() {
        use std::{hint::black_box, time::Instant};
        const ITER: usize = 30_000;
        let bounds = Rect::new(3, 7, 100, 24);
        let area = Rect::new(7, 8, 72, 1);
        let labels = [
            " QUAKE FEEDS UNAVAILABLE ",
            " WEB STATUS IN MINT / CACHE AGE 12 MIN ",
            "09-18 DATACENTER QUEUE OPERATIONAL - Awaiting next check",
        ];
        let style = bold(MINT);
        let measure = |candidate| {
            let mut buf = Buffer::empty(bounds);
            let start = Instant::now();
            for i in 0..ITER {
                let text = black_box(labels[i % labels.len()]);
                if candidate {
                    write(black_box(&mut buf), area, text, style);
                } else {
                    black_box(&mut buf).set_stringn(
                        area.x,
                        area.y,
                        text,
                        usize::from(area.width),
                        style,
                    );
                }
            }
            black_box(buf);
            start.elapsed().as_secs_f64() * 1e9 / ITER as f64
        };
        for i in 0..4 {
            let (base, fast) = if i % 2 == 0 {
                let base = measure(false);
                (base, measure(true))
            } else {
                let fast = measure(true);
                (measure(false), fast)
            };
            eprintln!("Ratatui {base:.1} ns/label; printable ASCII {fast:.1} ns/label");
        }
    }
}
