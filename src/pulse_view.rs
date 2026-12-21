//! World Pulse event stream and live signal bus readout.
use crate::{
    holo,
    signals::{PulseEvent, Severity, SignalBus},
    theme::{self, AMBER, BAR, CORAL, EDGE, GRID, MINT, MUTED, TEAL, TEXT, bold, fg, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

pub fn render(buf: &mut Buffer, area: Rect, signals: &SignalBus, clock: u64, ascii: bool) {
    if area.is_empty() {
        return;
    }
    let inner = theme::inset(area, u16::from(area.width > 6), 0);
    if inner.is_empty() {
        return;
    }
    draw_banner(buf, row(inner, 0), signals, ascii);
    if inner.height < 3 {
        return;
    }
    if inner.width >= 92 && inner.height >= 18 {
        render_fullscreen(buf, inner, signals, clock, ascii);
        return;
    }
    draw_meters(buf, row(inner, 1), signals, ascii);
    let log_area = Rect::new(
        inner.x,
        inner.y + 3.min(inner.height),
        inner.width,
        inner.height.saturating_sub(3),
    );
    let upcoming = signals.schedule.upcoming();
    if !upcoming.is_empty() && log_area.height >= 4 {
        let list = Rect {
            height: log_area.height - 1,
            ..log_area
        };
        draw_events(buf, list, signals, clock, ascii);
        let next = row(log_area, log_area.height - 1);
        theme::fill(buf, next, BAR);
        write_safe(
            buf,
            next,
            &format!(" NEXT {}", upcoming_line(&upcoming[0], clock)),
            fg(AMBER),
            ascii,
        );
        return;
    }
    draw_events(buf, log_area, signals, clock, ascii);
}

/// "in 23m  19:00Z  E11 Oblique  5820 kHz USB"
fn upcoming_line(u: &crate::schedule::Upcoming, clock: u64) -> String {
    let when = if u.on_air {
        "ON AIR".to_owned()
    } else {
        let mins = u.start.saturating_sub(clock).div_ceil(60);
        if mins >= 120 {
            format!("in {}h{:02}", mins / 60, mins % 60)
        } else {
            format!("in {mins}m")
        }
    };
    let mut line = format!("{when:<7} {}Z  {}", crate::schedule::hhmm(u.start), u.name);
    if let Some(khz) = u.khz {
        line.push_str("  ");
        line.push_str(&crate::schedule::format_khz(khz));
        if !u.mode.is_empty() {
            line.push(' ');
            line.push_str(&u.mode.to_ascii_uppercase());
        }
    }
    line
}

fn render_fullscreen(buf: &mut Buffer, inner: Rect, signals: &SignalBus, clock: u64, ascii: bool) {
    let body = Rect::new(inner.x, inner.y + 2, inner.width, inner.height - 2);
    let left_w = ((u32::from(body.width) * 42 / 100) as u16).clamp(38, 60);
    let left = Rect::new(body.x, body.y, left_w, body.height);
    let sep_x = left.right() + 1;
    let right_x = sep_x + 2;
    let right = Rect::new(
        right_x,
        body.y,
        body.right().saturating_sub(right_x),
        body.height,
    );
    draw_divider(buf, sep_x, body.y, body.height, ascii);
    draw_signal_console(buf, left, signals, ascii);
    draw_event_console(buf, right, signals, clock, ascii);
}

fn draw_divider(buf: &mut Buffer, x: u16, y: u16, height: u16, ascii: bool) {
    let ch = if ascii { '|' } else { '│' };
    for dy in 0..height {
        buf[(x, y + dy)].set_char(ch).set_fg(EDGE);
    }
}

fn draw_signal_console(buf: &mut Buffer, r: Rect, signals: &SignalBus, ascii: bool) {
    let spec_h = (r.height / 3).clamp(6, 12);
    let spec_head = row(r, 0);
    theme::fill(buf, spec_head, BAR);
    write(buf, spec_head, " LIVE SPECTRUM (64-BAND FFT)", bold(TEAL));
    let mode = if signals.audio.active {
        "LIVE "
    } else {
        "IDLE "
    };
    theme::right(buf, spec_head, mode, fg(MUTED));
    let spec_area = Rect::new(r.x, r.y + 1, r.width, spec_h.saturating_sub(1));
    draw_spectrum(buf, spec_area, signals, ascii);

    let meter_y = r.y + spec_h + 1;
    if meter_y >= r.bottom() {
        return;
    }
    let meter_area = Rect::new(r.x, meter_y, r.width, r.bottom() - meter_y);
    draw_signal_gauges(buf, meter_area, signals, ascii);
}

fn draw_spectrum(buf: &mut Buffer, area: Rect, signals: &SignalBus, ascii: bool) {
    let sp = &signals.audio.spectrum;
    let sig = holo::sig_hash(&[
        540,
        u64::from(sp[0].to_bits()),
        u64::from(sp[sp.len() / 2].to_bits()),
        u64::from(sp[sp.len() - 1].to_bits()),
        u64::from(signals.audio.beat_env.to_bits()),
        holo::palette_hash(theme::pal()) as u64,
    ]);
    let gpu_drawn = holo::kitty::render_panel(area, sig, |pix| {
        holo::fb::draw_bars_gpu(pix, sp, Some(&signals.audio.peak_hold));
    });
    if gpu_drawn {
        holo::register_rect(area);
        return;
    }
    holo::encode::draw_bars(
        buf,
        area,
        &signals.audio.spectrum,
        Some(&signals.audio.peak_hold),
        ascii,
        holo::reduced_color_flag(),
    );
}

fn draw_signal_gauges(buf: &mut Buffer, r: Rect, signals: &SignalBus, ascii: bool) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " SIGNAL BUS CHANNELS", bold(TEAL));
    let gauges = [
        ("AUDIO BASS", signals.audio.bass, MINT),
        ("AUDIO MID", signals.audio.mid, TEAL),
        ("AUDIO TREB", signals.audio.treble, AMBER),
        ("BEAT ENV", signals.audio.beat_env, CORAL),
        ("HOST CPU", signals.host.cpu, MINT),
        ("HOST MEM", signals.host.mem, TEAL),
        ("VITALITY", signals.host.vitality, CORAL),
        ("SPACE KP", (signals.space.kp / 9.0).clamp(0.0, 1.0), AMBER),
        ("DRIVE", signals.drive, MINT),
    ];
    let mut y = 1u16;
    for (label, value, color) in gauges {
        if y >= r.height {
            return;
        }
        draw_wide_gauge(buf, row(r, y), label, value, color, ascii);
        y += 1;
    }
    if y + 2 < r.height {
        draw_severity_strip(buf, row(r, y + 1), signals);
    }
}

fn draw_wide_gauge(buf: &mut Buffer, r: Rect, label: &str, value: f32, color: Color, ascii: bool) {
    let clamped = value.clamp(0.0, 1.0);
    write(buf, r, &format!(" {label:<10}"), fg(MUTED));
    let bar_x = r.x + 12;
    let bar_w = r.width.saturating_sub(18);
    let filled = (clamped * f32::from(bar_w)).round() as u16;
    let on = if ascii { '#' } else { '▰' };
    let off = if ascii { '-' } else { '·' };
    for i in 0..bar_w {
        let x = bar_x + i;
        if x >= r.right() {
            break;
        }
        let (ch, ink) = if i < filled { (on, color) } else { (off, GRID) };
        buf[(x, r.y)].set_char(ch).set_fg(ink);
    }
    theme::right(buf, r, &format!("{:3.0}%", clamped * 100.0), fg(TEXT));
}

fn draw_severity_strip(buf: &mut Buffer, r: Rect, signals: &SignalBus) {
    let mut crit = 0usize;
    let mut warn = 0usize;
    let mut info = 0usize;
    for ev in signals.pulses.iter_recent(64) {
        match ev.severity {
            Severity::Crit => crit += 1,
            Severity::Warn => warn += 1,
            Severity::Info => info += 1,
        }
    }
    theme::fill(buf, r, BAR);
    let summary = format!(" CRIT {crit:<2}   WARN {warn:<2}   INFO {info:<2}");
    write(buf, r, &summary, bold(TEXT));
    write(buf, r, &format!(" CRIT {crit:<2}"), bold(CORAL));
}

fn draw_event_console(buf: &mut Buffer, r: Rect, signals: &SignalBus, clock: u64, ascii: bool) {
    if r.is_empty() {
        return;
    }
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " CROSS-FEED ANOMALY STREAM", bold(TEAL));
    theme::right(
        buf,
        head,
        &format!("{} / 64 ", signals.pulses.len()),
        fg(MUTED),
    );
    if r.height < 3 {
        return;
    }
    write(buf, row(r, 1), "SEV  SRC    EVENT", fg(MUTED));
    theme::right(buf, row(r, 1), "AGE", fg(MUTED));
    let upcoming = signals.schedule.upcoming();
    let footer_h = if upcoming.is_empty() {
        u16::from(r.height >= 12) * 3
    } else if r.height >= 12 {
        (1 + upcoming.len().min(4) as u16).min(r.height / 3)
    } else {
        0
    };
    let list_h = r.height.saturating_sub(2 + footer_h);
    draw_events(
        buf,
        Rect::new(r.x, r.y + 2, r.width, list_h),
        signals,
        clock,
        ascii,
    );
    if footer_h > 0 {
        let foot = Rect::new(r.x, r.bottom() - footer_h, r.width, footer_h);
        if upcoming.is_empty() {
            draw_rules_footer(buf, foot, signals, ascii);
        } else {
            draw_upcoming_footer(buf, foot, signals, clock, ascii);
        }
    }
}

fn draw_upcoming_footer(buf: &mut Buffer, r: Rect, signals: &SignalBus, clock: u64, ascii: bool) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " UPCOMING (schedule.toml)", bold(TEAL));
    theme::right(buf, head, "UTC ", fg(MUTED));
    for (i, u) in signals.schedule.upcoming().iter().enumerate() {
        let y = i as u16 + 1;
        if y >= r.height {
            break;
        }
        let ink = if u.on_air {
            CORAL
        } else if u.start.saturating_sub(clock) <= 5 * 60 {
            AMBER
        } else {
            TEXT
        };
        write_safe(buf, row(r, y), &upcoming_line(u, clock), fg(ink), ascii);
    }
}

fn draw_rules_footer(buf: &mut Buffer, r: Rect, signals: &SignalBus, ascii: bool) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " ACTIVE DETECTORS", bold(TEAL));
    let sep = if ascii { " | " } else { " · " };
    let line1 = format!("HOST CPU>=88% MEM>=90%{sep}SOLAR Kp>=5 FLARE M+{sep}THREATS C2>=15");
    let line2 = format!(
        "MARKETS |move|>=3%{sep}PROBE WARN/CRIT{sep}AUDIO {:<6}",
        if signals.audio.active { "LIVE" } else { "IDLE" }
    );
    write_safe(buf, row(r, 1), &line1, fg(MUTED), ascii);
    write_safe(buf, row(r, 2), &line2, fg(MUTED), ascii);
}

fn write_safe(buf: &mut Buffer, r: Rect, text: &str, style: ratatui::style::Style, ascii: bool) {
    if ascii {
        write(buf, r, text, style);
    } else {
        theme::ellipsize(buf, r, text, style);
    }
}

fn draw_banner(buf: &mut Buffer, r: Rect, signals: &SignalBus, ascii: bool) {
    theme::fill(buf, r, BAR);
    let beat = if signals.audio.beat_env > 0.45 {
        if ascii { "* BEAT" } else { "● BEAT" }
    } else if ascii {
        ". IDLE"
    } else {
        "· IDLE"
    };
    let status = format!(
        " WORLD PULSE   {} events   DRIVE {:02.0}%",
        signals.pulses.len(),
        signals.drive * 100.0
    );
    write(buf, r, &status, bold(TEAL));
    if r.width >= 38 {
        let color = if signals.audio.beat_env > 0.45 {
            MINT
        } else {
            MUTED
        };
        theme::right(buf, r, &format!("{beat} "), bold(color));
    }
}

fn draw_meters(buf: &mut Buffer, r: Rect, signals: &SignalBus, ascii: bool) {
    let items = [
        ("BAS", signals.audio.bass, MINT),
        ("MID", signals.audio.mid, TEAL),
        ("TRB", signals.audio.treble, AMBER),
        ("VIT", signals.host.vitality, CORAL),
    ];
    let slot_w = (r.width / items.len() as u16).max(1);
    for (idx, (label, val, color)) in items.into_iter().enumerate() {
        let x = r.x + idx as u16 * slot_w;
        let w = slot_w.min(r.right().saturating_sub(x));
        if w < 5 {
            break;
        }
        draw_bar(buf, Rect::new(x, r.y, w, 1), label, val, color, ascii);
    }
}

fn draw_bar(buf: &mut Buffer, r: Rect, label: &str, value: f32, color: Color, ascii: bool) {
    write(buf, r, label, fg(MUTED));
    let bar_w = r.width.saturating_sub(5).min(12);
    let filled = (value.clamp(0.0, 1.0) * f32::from(bar_w)).round() as u16;
    let on = if ascii { '#' } else { '▰' };
    let off = if ascii { '-' } else { '·' };
    for i in 0..bar_w {
        let x = r.x + 4 + i;
        if x >= r.right() {
            break;
        }
        let (ch, ink) = if i < filled { (on, color) } else { (off, GRID) };
        buf[(x, r.y)].set_char(ch).set_fg(ink);
    }
}

fn draw_events(buf: &mut Buffer, area: Rect, signals: &SignalBus, clock: u64, ascii: bool) {
    if area.is_empty() {
        return;
    }
    if signals.pulses.is_empty() {
        write(
            buf,
            area,
            "No cross-feed anomalies detected yet.",
            fg(MUTED),
        );
        return;
    }
    for (i, ev) in signals.pulses.iter_recent(area.height as usize).enumerate() {
        draw_event_row(buf, row(area, i as u16), ev, clock, ascii);
    }
}

fn draw_event_row(buf: &mut Buffer, r: Rect, ev: &PulseEvent, clock: u64, ascii: bool) {
    let sev_color = severity_color(ev.severity);
    let age = (r.width >= 36).then(|| format_age(clock.saturating_sub(ev.clock)));
    let age_w = age.as_ref().map_or(0, |value| value.len() as u16 + 1);
    let text_area = Rect {
        width: r.width.saturating_sub(age_w),
        ..r
    };
    let line = format!(
        "{:<4} {:<6} {}",
        ev.severity.tag(),
        ev.source.tag(),
        ev.summary()
    );
    if ascii {
        if line.contains('·') {
            write(buf, text_area, &line.replace('·', "-"), fg(TEXT));
        } else {
            write(buf, text_area, &line, fg(TEXT));
        }
    } else {
        theme::ellipsize(buf, text_area, &line, fg(TEXT));
    }
    write(buf, text_area, ev.severity.tag(), bold(sev_color));
    if let Some(age) = age {
        theme::right(buf, r, &age, fg(MUTED));
    }
}

fn severity_color(severity: Severity) -> Color {
    match severity {
        Severity::Info => TEAL,
        Severity::Warn => AMBER,
        Severity::Crit => CORAL,
    }
}

fn format_age(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m", seconds / 60)
    } else {
        format!("{}h", seconds / 3600)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn previous_row(buf: &mut Buffer, r: Rect, event: &PulseEvent, clock: u64, ascii: bool) {
        let age = format_age(clock.saturating_sub(event.clock));
        let prefix = format!("{:<4} {:<6} ", event.severity.tag(), event.source.tag());
        let age_w = if r.width >= 36 {
            age.len() as u16 + 1
        } else {
            0
        };
        let text_area = Rect {
            width: r.width.saturating_sub(age_w),
            ..r
        };
        let line = format!("{prefix}{}", event.summary());
        if ascii {
            write(buf, text_area, &line.replace('·', "-"), fg(TEXT));
        } else {
            theme::ellipsize(buf, text_area, &line, fg(TEXT));
        }
        write(
            buf,
            text_area,
            event.severity.tag(),
            bold(severity_color(event.severity)),
        );
        if age_w > 0 {
            theme::right(buf, r, &age, fg(MUTED));
        }
    }

    #[test]
    fn recorded_event_rows_match_before_and_after_the_allocation_change() {
        use crate::signals::PulseSource;
        for message in [
            "Docker reports operational",
            "Host · disk and memory observations",
        ] {
            let event = PulseEvent::new(100, Severity::Warn, PulseSource::Status, None, message);
            for width in [11, 35, 36, 80] {
                for ascii in [false, true] {
                    for clock in [102, 400, 7_400] {
                        let area = Rect::new(2, 3, width, 1);
                        let mut prior = Buffer::empty(area);
                        let mut current = Buffer::empty(area);
                        previous_row(&mut prior, area, &event, clock, ascii);
                        draw_event_row(&mut current, area, &event, clock, ascii);
                        assert_eq!(current, prior, "{width} {ascii} {clock}");
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "offline event console microbenchmark"]
    fn compare_event_console_allocations() {
        use crate::signals::PulseSource;
        use std::{hint::black_box, time::Instant};
        let mut bus = SignalBus::default();
        for n in 0..64 {
            bus.pulses.push(PulseEvent::new(
                n,
                Severity::Info,
                PulseSource::Status,
                None,
                "Docker reports operational (was degraded)",
            ));
        }
        let area = Rect::new(0, 0, 75, 20);
        let mut buf = Buffer::empty(area);
        for old in [true, false, false, true] {
            let time = Instant::now();
            for _ in 0..800 {
                if old {
                    for (y, event) in bus.pulses.recent(area.height as usize).iter().enumerate() {
                        previous_row(black_box(&mut buf), row(area, y as u16), event, 80, true);
                    }
                } else {
                    draw_events(black_box(&mut buf), area, &bus, 80, true);
                }
            }
            println!("old={old}, {} ns/console", time.elapsed().as_nanos() / 800);
        }
    }

    #[test]
    fn pulse_view_handles_tiny_fullscreen_and_ascii_areas() {
        let mut bus = SignalBus::default();
        bus.seed_demo_pulses(1000);
        for (w, h, ascii) in [
            (1, 1, false),
            (20, 4, true),
            (80, 20, false),
            (160, 45, false),
            (160, 45, true),
        ] {
            let area = Rect::new(0, 0, w, h);
            let mut buf = Buffer::empty(area);
            render(&mut buf, area, &bus, 1020, ascii);
            if ascii {
                assert!(buf.content.iter().all(|c| c.symbol().is_ascii()));
            }
        }
    }
}
