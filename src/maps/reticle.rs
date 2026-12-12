use crate::{
    model::Point,
    theme::{self, bold},
};
use ratatui::{
    buffer::Buffer,
    layout::{Margin, Position, Rect},
    text::Span,
};

#[cfg(test)]
use crate::theme::AMBER;
#[cfg(test)]
use ratatui::style::Color;
#[cfg(test)]
const LILAC: Color = Color::Rgb(235, 161, 255);

pub(super) fn draw(buf: &mut Buffer, map: Rect, anchor: Position, point: &Point, ascii: bool) {
    let x = anchor.x;
    let y = anchor.y;
    let reticle = theme::pal().reticle;
    buf[anchor]
        .set_char(if ascii { '+' } else { '⊕' })
        .set_style(bold(reticle));

    // Opposite ticks share the pin's row or column. Only the five inked
    // cells are written, so map features run through the gaps.
    if map.height >= 5 && map.inner(Margin::new(2, 1)).contains(anchor) {
        let across = if ascii { '-' } else { '╌' };
        buf[(x - 2, y)].set_char(across).set_fg(reticle);
        buf[(x + 2, y)].set_char(across).set_fg(reticle);
        buf[(x, y - 1)]
            .set_char(if ascii { '|' } else { '╵' })
            .set_fg(reticle);
        buf[(x, y + 1)]
            .set_char(if ascii { '|' } else { '╷' })
            .set_fg(reticle);
    }
    if map.width >= 50 && map.height >= 7 && !point.label.is_empty() {
        label(buf, map, anchor, point);
    }
}

/// Stamps only the callsign label cleanly beside a pixel-locked GPU reticle.
pub(super) fn draw_label_only(buf: &mut Buffer, map: Rect, anchor: Position, point: &Point) {
    if map.width >= 50 && map.height >= 7 && !point.label.is_empty() {
        label(buf, map, anchor, point);
    }
}

fn label(buf: &mut Buffer, map: Rect, anchor: Position, point: &Point) {
    let width = Span::raw(&point.label).width().min(16) as u16;
    // Leave a cell of map between the text and the tip of the crosshair.
    let offset = 4;
    let fits_left = anchor.x - map.x >= offset - 1 + width;
    let fits_right = map.right() - anchor.x >= offset + width;
    let heads_east = point
        .aircraft
        .as_deref()
        .and_then(|a| a.heading)
        .is_some_and(|h| h.to_radians().sin() > 0.);
    let x = if fits_left && (heads_east || !fits_right) {
        anchor.x - (offset - 1 + width)
    } else if fits_right {
        anchor.x + offset
    } else {
        return;
    };
    theme::ellipsize(
        buf,
        Rect::new(x, anchor.y, width, 1),
        &point.label,
        bold(theme::pal().warn),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plot::Plot;
    use ratatui::buffer::Cell;

    #[test]
    fn sight_and_plotted_dot_share_an_anchor_on_both_sides_of_a_cell_boundary() {
        let map = Rect::new(7, 3, 13, 8);
        for (xy, expected) in [
            ((1.49, 3.49), Position::new(7, 3)),
            ((1.5, 3.5), Position::new(8, 4)),
            ((25., 31.), Position::new(19, 10)),
        ] {
            let mut plot = Plot::new(map);
            let mut buf = Buffer::empty(map);
            plot.dot(xy.0, xy.1, AMBER, 1);
            assert_eq!(plot.cell_at(xy), Some(expected));
            plot.paint(&mut buf, false);
            assert_eq!(buf[expected].fg, AMBER);
            draw(&mut buf, map, expected, &Point::default(), false);
            assert_eq!(buf[expected].symbol(), "⊕");
        }
        let plot = Plot::new(map);
        for xy in [(25.5, 5.), (8., -0.6), (f64::NAN, 0.)] {
            assert_eq!(plot.cell_at(xy), None);
        }
    }

    #[test]
    fn only_the_pin_four_ticks_and_label_touch_the_map() {
        let map = Rect::new(5, 2, 62, 10);
        let point = Point {
            label: "ORBIT-12".into(),
            ..Point::default()
        };
        for (x, ascii) in [(18, false), (62, true)] {
            let mut coast = Cell::new("⣿");
            coast
                .set_fg(crate::theme::TEAL)
                .set_bg(Color::Rgb(17, 39, 44));
            let mut buf = Buffer::filled(Rect::new(0, 0, 72, 16), coast.clone());
            let y = 7;
            draw(&mut buf, map, Position::new(x, y), &point, ascii);
            assert_eq!(buf[(x, y)].fg, LILAC);
            assert_eq!(buf[(x, y)].symbol(), if ascii { "+" } else { "⊕" });
            for dx in [x - 2, x + 2] {
                assert_eq!(buf[(dx, y)].symbol(), if ascii { "-" } else { "╌" });
            }
            assert_eq!(buf[(x, y - 1)].symbol(), if ascii { "|" } else { "╵" });
            assert_eq!(buf[(x, y + 1)].symbol(), if ascii { "|" } else { "╷" });
            assert!(buf.content.iter().all(|cell| cell.bg == coast.bg));
            assert_eq!(
                buf.content.iter().filter(|c| **c != coast).count(),
                5 + point.label.len()
            );
            let line: String = (map.left()..map.right())
                .map(|col| buf[(col, y)].symbol())
                .collect();
            assert!(line.contains("⣿ORBIT-12⣿"));
        }
    }
}
