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
    if !area.is_empty() {
        buf.set_stringn(area.x, area.y, text, area.width as usize, style);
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
    let width = Span::raw(text).width() as u16;
    if width <= area.width {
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
