//! Tactical HUD chrome, top view tabs, live seismic telemetry strip,
//! right-docked Orbital PIP dossier readout, and compact Control Wall ticker.
use super::{SeismicCtrl, SeismicView, globe::is_swarm_alert, tab_rects};
use crate::{
    holo::pip::{self, LoadEffect, PipLayout},
    model::{SeismicEvent, SeismicKind, SeismicReport, sanitize},
    palette::Palette,
    theme::{self, row, write},
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};

pub(super) const fn sep(ascii: bool) -> &'static str {
    if ascii { "|" } else { "·" }
}

pub(super) fn clean_text(raw: &str, ascii: bool) -> String {
    let s = sanitize(raw);
    if !ascii || s.is_ascii() {
        return s;
    }
    s.chars()
        .map(|c| if c.is_ascii() { c } else { '?' })
        .collect()
}

fn ink(color: Color, reduced: bool) -> Color {
    if reduced { Color::White } else { color }
}

fn bar_style(fg_col: Color, pal: Palette, bold: bool, reduced: bool) -> Style {
    let mut st = Style::default().fg(ink(fg_col, reduced));
    if !reduced {
        st = st.bg(pal.bar);
    }
    if bold {
        st = st.add_modifier(Modifier::BOLD);
    }
    st
}

pub(super) fn draw_top_bar(
    buf: &mut Buffer,
    area: Rect,
    report: Option<&SeismicReport>,
    ctrl: SeismicCtrl,
    ascii: bool,
    reduced: bool,
) {
    let bar = row(area, 0);
    if bar.is_empty() {
        return;
    }
    let pal = theme::pal();
    if !reduced {
        theme::fill(buf, bar, pal.bar);
    }
    let tabs = tab_rects(area, ctrl.view);
    let mut right_edge = bar.x + 1;
    for (idx, (r, _)) in tabs.into_iter().enumerate() {
        if r.is_empty() {
            continue;
        }
        let view = SeismicView::ALL[idx];
        let active = view == ctrl.view;
        let st = tab_style(active, pal, reduced);
        buf.set_style(r, st);
        write(buf, theme::inset(r, 1, 0), view.label(), st);
        right_edge = right_edge.max(r.right() + 1);
    }
    draw_telemetry_strip(buf, bar, right_edge, report, pal, ascii, reduced);
}

fn tab_style(active: bool, pal: Palette, reduced: bool) -> Style {
    if active {
        if reduced {
            Style::default()
                .fg(Color::Black)
                .bg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(pal.base)
                .bg(pal.primary)
                .add_modifier(Modifier::BOLD)
        }
    } else {
        bar_style(pal.muted, pal, false, reduced)
    }
}

fn draw_telemetry_strip(
    buf: &mut Buffer,
    bar: Rect,
    left_used: u16,
    report: Option<&SeismicReport>,
    pal: Palette,
    ascii: bool,
    reduced: bool,
) {
    let avail = bar.right().saturating_sub(left_used);
    if avail < 10 {
        return;
    }
    let Some(rep) = report else {
        let msg = " AWAITING SEISMIC NET ";
        if avail as usize >= msg.len() {
            theme::right(buf, bar, msg, bar_style(pal.muted, pal, false, reduced));
        }
        return;
    };
    let s = sep(ascii);
    let tsunami = rep.tsunami_alerts > 0;
    let badge = if tsunami {
        format!(" {s} TSUNAMI ALERT ")
    } else {
        " ".to_string()
    };
    let full = format!(
        " EQ:{} {s} VOL:{} {s} SUB:{} {s} PLT:{} {s} MAX M{:.1}{badge}",
        rep.quake_count,
        rep.volcano_count,
        rep.submarine_count,
        rep.plate_shift_count,
        rep.max_magnitude
    );
    let mid = format!(
        " EQ:{} {s} VOL:{} {s} M{:.1}{badge}",
        rep.quake_count, rep.volcano_count, rep.max_magnitude
    );
    let short = if tsunami {
        " TSUNAMI ALERT ".to_string()
    } else {
        format!(" MAX M{:.1} ", rep.max_magnitude)
    };
    let chosen = pick_strip(&full, &mid, &short, usize::from(avail));
    if chosen.is_empty() {
        return;
    }
    let col = if tsunami { pal.alert } else { pal.warn };
    theme::right(buf, bar, chosen, bar_style(col, pal, tsunami, reduced));
}

fn pick_strip<'a>(full: &'a str, mid: &'a str, short: &'a str, avail: usize) -> &'a str {
    if full.chars().count() <= avail {
        full
    } else if mid.chars().count() <= avail {
        mid
    } else if short.chars().count() <= avail {
        short
    } else {
        ""
    }
}

pub(super) fn sub_header_tour_rect(
    area: Rect,
    ctrl: SeismicCtrl,
    active: Option<&SeismicEvent>,
    zoom: f64,
    ascii: bool,
) -> Rect {
    if area.is_empty() {
        return Rect::default();
    }
    let s = sep(ascii);
    let left_txt = format_sub_left(ctrl, active, s, ascii);
    let suffix = format_sub_suffix(active, zoom, s);
    let total_right = 6 + suffix.chars().count();
    if usize::from(area.width) <= left_txt.chars().count() + total_right + 4 {
        return Rect::default();
    }
    let x = area.right().saturating_sub(total_right as u16);
    Rect::new(x, area.y, 6, 1)
}

fn format_sub_left(
    ctrl: SeismicCtrl,
    active: Option<&SeismicEvent>,
    s: &str,
    ascii: bool,
) -> String {
    match active {
        Some(ev) => format!(
            " SEISMOLOGY {s} {} {s} {}",
            ctrl.view.label(),
            clean_text(&ev.name, ascii)
        ),
        None => format!(" SEISMOLOGY {s} {} {s} TECTONIC SCAN", ctrl.view.label()),
    }
}

fn format_sub_suffix(active: Option<&SeismicEvent>, zoom: f64, s: &str) -> String {
    match active {
        Some(ev) => format!(" {s} {} {s} {:.2}x ", format_coords(ev.lat, ev.lon), zoom),
        None => format!(" {s} PB2002 {s} {:.2}x ", zoom),
    }
}

pub(super) fn draw_sub_header(
    buf: &mut Buffer,
    area: Rect,
    ctrl: SeismicCtrl,
    active: Option<&SeismicEvent>,
    zoom: f64,
    ascii: bool,
    reduced: bool,
) {
    if area.is_empty() {
        return;
    }
    let pal = theme::pal();
    let s = sep(ascii);
    let left_txt = format_sub_left(ctrl, active, s, ascii);
    let accent = active.map_or(pal.secondary, |ev| event_banner_color(ev, pal));
    pip::put_pal_text(buf, area, &left_txt, ink(accent, reduced), true, ascii);
    let suffix = format_sub_suffix(active, zoom, s);
    let pill = sub_header_tour_rect(area, ctrl, active, zoom, ascii);
    if !pill.is_empty() {
        let tag = if ctrl.locked { "[LOCK]" } else { "[TOUR]" };
        let st = if reduced {
            if ctrl.locked {
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD | Modifier::REVERSED)
            } else {
                Style::default().fg(Color::White)
            }
        } else if ctrl.locked {
            Style::default()
                .fg(pal.base)
                .bg(pal.warn)
                .add_modifier(Modifier::BOLD)
        } else {
            bar_style(pal.secondary, pal, true, false)
        };
        buf.set_style(pill, st);
        write(buf, pill, tag, st);
        pip::put_pal_right(buf, area, &suffix, ink(pal.muted, reduced), false, ascii);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pip_or_footer(
    buf: &mut Buffer,
    map: Rect,
    dock: Option<PipLayout>,
    active: Option<&SeismicEvent>,
    ctrl: SeismicCtrl,
    effect: LoadEffect,
    progress: f32,
    ascii: bool,
    reduced: bool,
) {
    let pal = theme::pal();
    let foot = Rect::new(map.x, map.bottom(), map.width, 1);
    let Some(ev) = active else {
        let slot = dock.map_or(foot, |d| theme::inset(d.bar, 1, 0));
        pip::put_pal_text(
            buf,
            slot,
            "SCANNING TECTONIC NET",
            ink(pal.secondary, reduced),
            true,
            ascii,
        );
        return;
    };
    let Some(layout) = dock else {
        draw_compact_footer(buf, foot, ev, pal, ascii, reduced);
        return;
    };
    let bar = theme::inset(layout.bar, 1, 0);
    let badge = if ev.tsunami {
        "TSUNAMI!"
    } else {
        kind_tag(ev.kind)
    };
    let status = if progress < 0.99 {
        effect.status()
    } else if ctrl.locked {
        "LOCK"
    } else {
        "TRACK"
    };
    let badge_col = ink(event_banner_color(ev, pal), reduced);
    pip::put_pal_text(buf, bar, badge, badge_col, true, ascii);
    pip::put_pal_right(buf, bar, status, ink(pal.primary, reduced), true, ascii);
    draw_pip_dossier(buf, layout.telem, ev, pal, ascii, reduced);
}

fn draw_compact_footer(
    buf: &mut Buffer,
    foot: Rect,
    ev: &SeismicEvent,
    pal: Palette,
    ascii: bool,
    reduced: bool,
) {
    let s = sep(ascii);
    let metric = primary_metric(ev);
    let name = clean_text(&ev.name, ascii);
    let title = if name.contains(&metric) {
        name
    } else {
        format!("{metric} {name}")
    };
    let plate = if ev.plate.is_empty() {
        kind_tag(ev.kind).to_string()
    } else {
        clean_text(&ev.plate, ascii)
    };
    let text = format!(" {title} {s} D:{:.0}km {s} {plate}", ev.depth_km.abs());
    let col = ink(event_banner_color(ev, pal), reduced);
    pip::put_pal_text(buf, foot, &text, col, true, ascii);
}

fn draw_pip_dossier(
    buf: &mut Buffer,
    area: Rect,
    ev: &SeismicEvent,
    pal: Palette,
    ascii: bool,
    reduced: bool,
) {
    let info = theme::inset(area, 1, 0);
    if info.is_empty() {
        return;
    }
    let name = clean_text(&ev.name, ascii);
    let metric = primary_metric(ev);
    let r0 = row(info, 0);
    let name_w = r0.width.saturating_sub(metric.len() as u16 + 1);
    let name_r = Rect::new(r0.x, r0.y, name_w, 1);
    pip::put_pal_text(buf, name_r, &name, ink(pal.primary, reduced), true, ascii);
    pip::put_pal_right(
        buf,
        r0,
        &metric,
        ink(event_banner_color(ev, pal), reduced),
        true,
        ascii,
    );

    let line1 = format_depth_plate(ev, ascii);
    pip::put_pal_text(
        buf,
        row(info, 1),
        &line1,
        ink(pal.text, reduced),
        false,
        ascii,
    );

    let (line2, col2) = format_alert_region(ev, pal, ascii);
    pip::put_pal_text(
        buf,
        row(info, 2),
        &line2,
        ink(col2, reduced),
        ev.tsunami,
        ascii,
    );

    if info.height >= 4 {
        let detail = if ev.detail.is_empty() {
            clean_text(&ev.region, ascii)
        } else {
            clean_text(&ev.detail, ascii)
        };
        pip::put_pal_text(
            buf,
            row(info, 3),
            &detail,
            ink(pal.secondary, reduced),
            false,
            ascii,
        );
    }
    if info.height >= 5 {
        let r4 = row(info, 4);
        let coords = format_coords(ev.lat, ev.lon);
        pip::put_pal_text(buf, r4, &coords, ink(pal.muted, reduced), false, ascii);
        let src = clean_text(
            if ev.source.is_empty() {
                "PB2002"
            } else {
                &ev.source
            },
            ascii,
        );
        if coords.len() + src.len() < usize::from(r4.width) {
            pip::put_pal_right(buf, r4, &src, ink(pal.muted, reduced), false, ascii);
        }
    }
}

fn format_depth_plate(ev: &SeismicEvent, ascii: bool) -> String {
    let s = sep(ascii);
    let plate = clean_text(&ev.plate, ascii);
    if ev.slip_mm_yr > 0.5 && !plate.is_empty() {
        format!(
            "D:{:.0}km {s} {plate} {:.0}mm/y",
            ev.depth_km.abs(),
            ev.slip_mm_yr
        )
    } else if !plate.is_empty() {
        format!("D:{:.0}km {s} {plate}", ev.depth_km.abs())
    } else if ev.slip_mm_yr > 0.5 {
        format!("D:{:.0}km {s} {:.0}mm/yr", ev.depth_km.abs(), ev.slip_mm_yr)
    } else {
        format!("DEPTH {:.1} km", ev.depth_km.abs())
    }
}

fn format_alert_region(ev: &SeismicEvent, pal: Palette, ascii: bool) -> (String, Color) {
    let s = sep(ascii);
    let reg = clean_text(&ev.region, ascii);
    if ev.tsunami {
        return (format!("TSUNAMI WARNING {s} {reg}"), pal.alert);
    }
    if !ev.alert.is_empty() {
        let al = clean_text(&ev.alert, ascii);
        let col = if is_swarm_alert(&al) || al.to_ascii_uppercase().contains("ORANGE") {
            pal.warn
        } else if al.to_ascii_uppercase().contains("RED") {
            pal.alert
        } else {
            pal.secondary
        };
        return (format!("{al} {s} {reg}"), col);
    }
    (reg, pal.secondary)
}

fn primary_metric(ev: &SeismicEvent) -> String {
    match ev.kind {
        SeismicKind::Earthquake => format!("M{:.1}", ev.magnitude),
        SeismicKind::Volcano => {
            if ev.magnitude > 0.05 {
                format!("VEI {:.0}", ev.magnitude)
            } else {
                "ACTV".into()
            }
        }
        SeismicKind::SubmarineVolcano => {
            if is_swarm_alert(&ev.alert) {
                "SWARM".into()
            } else {
                format!("-{:.1}km", ev.depth_km.abs())
            }
        }
        SeismicKind::PlateShift => format!("{:.0}mm/y", ev.slip_mm_yr.max(1.0)),
    }
}

fn kind_tag(kind: SeismicKind) -> &'static str {
    match kind {
        SeismicKind::Earthquake => "QUAKE",
        SeismicKind::Volcano => "VOLCANO",
        SeismicKind::SubmarineVolcano => "SUBSEA",
        SeismicKind::PlateShift => "PLATE",
    }
}

fn event_banner_color(ev: &SeismicEvent, pal: Palette) -> Color {
    if ev.tsunami {
        return pal.alert;
    }
    match ev.kind {
        SeismicKind::Earthquake => {
            if ev.magnitude >= 5.5 || ev.depth_km < 70.0 {
                pal.alert
            } else {
                pal.warn
            }
        }
        SeismicKind::Volcano => {
            if ev.alert.to_ascii_uppercase().contains("RED") {
                pal.alert
            } else {
                pal.warn
            }
        }
        SeismicKind::SubmarineVolcano => {
            if is_swarm_alert(&ev.alert) {
                pal.warn
            } else {
                pal.reticle
            }
        }
        SeismicKind::PlateShift => pal.primary,
    }
}

fn format_coords(lat: f64, lon: f64) -> String {
    let ns = if lat >= 0.0 { 'N' } else { 'S' };
    let ew = if lon >= 0.0 { 'E' } else { 'W' };
    format!("{:.1}{ns} {:.1}{ew}", lat.abs(), lon.abs())
}
