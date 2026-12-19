//! HOLOCORE v3 TRACE AUTOPSY, LATENCY WIND TUNNEL & LOCKBREAKER:
//! Exploded telescoping OTLP span engine with overlap-safe exclusive self_ms core,
//! interactive hydraulic latency wind tunnel (`+/-` dials synthetic delay/jitter),
//! and mechanical kernel lock contention jaws (`/proc/locks` including OFD `pid:-1`).

use crate::{
    ext_ui::{
        self, ExtClick, ExtCtrl, draw_bezier_conduit, fill_rect_f, render_holo_pane, split_body,
    },
    focus::FocusEntity,
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::trace_lab::{KernelLock, TraceLabSnapshot, TraceSpan},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" SPAN ENGINE ", " WIND TUNNEL ", " LOCKBREAKER "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> TraceLabSnapshot {
    st.snapshots
        .get("trace_lab")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::TraceLab(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::trace_lab::demo_trace_lab)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    snaps
        .get("trace_lab")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::TraceLab(v) => Some(v.spans.len()),
            _ => None,
        })
        .unwrap_or(7)
        .max(1)
}

pub(crate) fn focus_for(
    snaps: &dyn crate::model::SnapshotLookup,
    c: ExtCtrl,
    tick: u64,
) -> Option<FocusEntity> {
    let snap = snaps
        .get("trace_lab")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::TraceLab(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::trace_lab::demo_trace_lab);
    if c.view % 3 == 2 {
        let lk = snap
            .locks
            .get(c.resolved_item(snap.locks.len(), tick, 90))?;
        return (lk.pid > 0).then_some(FocusEntity::Pid(lk.pid as u32));
    }
    None
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 10)
}

fn injected_delay_ms(c: ExtCtrl) -> f32 {
    ((c.zoom + 2).max(0) as f32) * 35.0
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.spans.len(), st.tick, 90);
    let blocked = snap.locks.iter().filter(|l| l.blocked).count();
    let badge = if snap.live {
        " [LIVE] /proc/locks "
    } else {
        " [DEMO] TRACE LAB "
    };
    ext_ui::draw_header(
        buf,
        r,
        " TRACE LAB / LOCKBREAKER",
        PILLS,
        c.view % 3,
        badge,
        if blocked > 0 { CORAL } else { MINT },
    );
    draw_subbar(buf, r, &snap, sel, blocked, c);
    if r.height < 8 || r.width < 24 {
        return;
    }
    let (main_r, rail_r) = split_body(r);
    if st.ascii || st.reduced_color {
        render_ascii(buf, main_r, &snap, sel);
    } else {
        render_holo(buf, main_r, st, &snap, sel, c);
    }
    if let Some(rail) = rail_r {
        draw_rail(buf, rail, &snap, sel, c);
    }
}

fn draw_subbar(
    buf: &mut Buffer,
    r: Rect,
    snap: &TraceLabSnapshot,
    sel: usize,
    blocked: usize,
    c: ExtCtrl,
) {
    if r.height < 3 {
        return;
    }
    let sp = snap.spans.get(sel).map_or_else(
        || "-".into(),
        |s| format!("{} {} self={:.0}ms", s.service, s.op, s.self_ms),
    );
    let delay = injected_delay_ms(c);
    let txt = format!(
        " TRACE {}.. | {:.0}ms | BLOCKED {} | TUNNEL +{:.0}ms | {}",
        &snap.trace_id[..snap.trace_id.len().min(8)],
        snap.total_ms,
        blocked,
        delay,
        sp
    );
    write(
        buf,
        row(r, 1),
        &txt,
        bold(if blocked > 0 { AMBER } else { MINT }),
    );
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" [+/-] DELAY / {mode} "), fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &TraceLabSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let delay = injected_delay_ms(c);
    let sig = holo::sig_hash(&[
        440,
        u64::from(view),
        sel as u64,
        c.zoom as u64,
        stage25d::anim_step(st.tick, 96),
        u64::from(holo::palette_hash(pal)),
    ]);
    if render_holo_pane(
        r,
        440,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_span_engine(fb, p, snap, sel, phase),
            1 => draw_wind_tunnel(fb, p, snap, phase, delay),
            _ => draw_lockbreaker(fb, p, snap, phase),
        },
    ) {
        overlay_labels(buf, r, snap, sel, c);
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_span_engine(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &TraceLabSnapshot,
    sel: usize,
    phase: f32,
) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let grid = color_rgb(pal.grid);
    let total = snap.total_ms.max(1.0);
    let x0 = fb.w as f32 * 0.08;
    let span_w = fb.w as f32 * 0.84;
    for k in 0..=4 {
        let gx = x0 + span_w * k as f32 / 4.0;
        fb.line_aa(
            (gx, 20.0),
            (gx, fb.h as f32 - 20.0),
            grid,
            0.55,
            0.0,
            0.35,
            false,
        );
    }
    let n = snap.spans.len().clamp(1, 10);
    let row_h = ((fb.h as f32 - 84.0) / n as f32).clamp(22.0, 108.0);
    for (i, sp) in snap.spans.iter().take(n).enumerate() {
        let cy = 36.0 + row_h * (i as f32 + 0.5);
        let sx = x0 + (sp.start_ms / total) * span_w;
        let sw = (((sp.end_ms - sp.start_ms) / total) * span_w).max(8.0);
        let self_w = ((sp.self_ms / total) * span_w).clamp(3.0, sw);
        let col = span_color(sp, primary, secondary, warn, alert);
        let focused = i == sel;
        // Outer translucent total envelope.
        fill_rect_f(
            fb,
            sx,
            cy - row_h * 0.30,
            sw,
            row_h * 0.60,
            stage25d::scale_rgb(col, 0.32),
            0.65,
        );
        // Bright exclusive self_ms core (overlap-safe!).
        fill_rect_f(
            fb,
            sx,
            cy - row_h * 0.22,
            self_w,
            row_h * 0.44,
            col,
            if focused { 0.92 } else { 0.72 },
        );
        fb.line_aa(
            (sx, cy - row_h * 0.30),
            (sx + sw, cy - row_h * 0.30),
            if focused { text } else { col },
            if focused { 1.4 } else { 0.85 },
            2.0,
            0.9,
            true,
        );
        if let Some(pid) = &sp.parent
            && let Some(pi) = snap.spans.iter().position(|p| &p.id == pid)
        {
            let py = 36.0 + row_h * (pi as f32 + 0.5);
            draw_bezier_conduit(
                fb,
                (sx - 4.0, py),
                (sx - 18.0, py),
                (sx - 18.0, cy),
                (sx, cy),
                col,
                text,
                phase + i as f32 * 0.1,
                1,
                0.9,
                0.7,
            );
        }
    }
}

fn span_color(sp: &TraceSpan, p: [u8; 3], s: [u8; 3], w: [u8; 3], a: [u8; 3]) -> [u8; 3] {
    if sp.error {
        a
    } else if sp.self_ms > 150.0 {
        w
    } else if sp.depth >= 2 {
        s
    } else {
        p
    }
}

fn draw_wind_tunnel(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &TraceLabSnapshot,
    phase: f32,
    delay_ms: f32,
) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let alert = color_rgb(pal.alert);
    let text = color_rgb(pal.text);
    let turb = (delay_ms / 180.0).clamp(0.0, 1.0);
    let col = stage25d::lerp_rgb(primary, if turb > 0.65 { alert } else { warn }, turb);
    // Hydraulic laminar-to-turbulent streamlines passing target monolith.
    let mid_x = fb.w as f32 * 0.48;
    let mid_y = fb.h as f32 * 0.50;
    for lane in 0..11 {
        let base_y = fb.h as f32 * (0.14 + lane as f32 * 0.072);
        let mut pts = Vec::with_capacity(24);
        for k in 0..24 {
            let t = k as f32 / 23.0;
            let x = 22.0 + (fb.w as f32 - 44.0) * t;
            let wake = if x > mid_x {
                ((x - mid_x) / (fb.w as f32 * 0.45)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let deflect =
                (-((x - mid_x) / 60.0).powi(2)).exp() * if base_y < mid_y { -28.0 } else { 28.0 };
            let swirl =
                wake * (8.0 + turb * 34.0) * (t * 14.0 - phase * TAU * 2.0 + lane as f32).sin();
            pts.push((x, base_y + deflect + swirl));
        }
        stage25d::draw_conduit_pulse(
            fb,
            &pts,
            col,
            text,
            phase * (1.8 - turb * 0.9) + lane as f32 * 0.09,
            2,
            0.95,
        );
    }
    let stage = StageBox25::fit(
        0.45,
        0.28,
        5.5,
        Box3D::new(-1.5, 1.5, -1.0, 1.0, -1.0, 1.0),
        [24.0, 24.0, 24.0, 24.0],
        fb.w as f32,
        fb.h as f32,
    );
    stage25d::draw_glass_prism(
        fb,
        &stage,
        Box3D::new(-0.22, 0.22, -0.45, 0.45, -0.22, 0.22),
        col,
        text,
        118,
        false,
    );
    // Calibrated P95 latency dial on right.
    let dial = (fb.w as f32 * 0.84, fb.h as f32 * 0.50);
    let r = (fb.w.min(fb.h) as f32 * 0.16).clamp(24.0, 62.0);
    let total_p95 = (snap.total_ms * 0.25 + delay_ms * 2.2) / 600.0;
    stage25d::draw_arc_band(
        fb,
        dial,
        r * 0.72,
        r,
        -FRAC_PI_2,
        -FRAC_PI_2 + TAU * total_p95.clamp(0.1, 1.0),
        col,
        0.9,
    );
}

fn draw_lockbreaker(fb: &mut PixelFb, pal: Palette, snap: &TraceLabSnapshot, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let alert = color_rgb(pal.alert);
    let edge = color_rgb(pal.edge);
    let grid = color_rgb(pal.grid);
    let text = color_rgb(pal.text);
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.50);
    let core_r = (fb.w.min(fb.h) as f32 * 0.155).clamp(32.0, 140.0);
    for mult in [1.32f32, 1.92, 2.48] {
        fb.ring_aa(
            cx,
            cy,
            core_r * mult,
            if mult > 2.2 { edge } else { grid },
            0.85,
            0.0,
            0.45,
            false,
        );
    }
    stage25d::fill_hex_glass(fb, (cx, cy), core_r, phase * 0.4, primary, 0.28);
    stage25d::draw_hex_ring(
        fb,
        (cx, cy),
        core_r,
        phase * 0.4,
        primary,
        1.8,
        4.5,
        0.95,
        true,
    );
    stage25d::draw_hex_ring(
        fb,
        (cx, cy),
        core_r * 0.65,
        -phase * 0.6,
        secondary,
        1.0,
        2.2,
        0.78,
        true,
    );
    let n = snap.locks.len().clamp(1, 8);
    for (i, lk) in snap.locks.iter().take(n).enumerate() {
        draw_lock_jaw(
            fb,
            (cx, cy),
            core_r,
            i,
            n,
            lk,
            primary,
            secondary,
            alert,
            text,
            phase,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_lock_jaw(
    fb: &mut PixelFb,
    center: (f32, f32),
    core_r: f32,
    idx: usize,
    n: usize,
    lk: &KernelLock,
    primary: [u8; 3],
    secondary: [u8; 3],
    alert: [u8; 3],
    text: [u8; 3],
    phase: f32,
) {
    let a = -FRAC_PI_2 + TAU * idx as f32 / n as f32;
    let col = if lk.blocked {
        alert
    } else if lk.pid < 0 {
        secondary
    } else {
        primary
    };
    let r_jaw = core_r
        * if lk.blocked {
            1.72 + 0.12 * (phase * TAU).sin().abs()
        } else {
            1.38
        };
    let span = (TAU / n as f32 * 0.36).min(0.68);
    stage25d::draw_arc_band(
        fb,
        center,
        r_jaw,
        r_jaw + core_r * 0.24,
        a - span,
        a + span,
        col,
        0.86,
    );
    stage25d::draw_arc_band(
        fb,
        center,
        r_jaw + core_r * 0.32,
        r_jaw + core_r * 0.40,
        a - span * 0.6,
        a + span * 0.6,
        col,
        0.50,
    );
    let tip = (
        center.0 + (r_jaw + core_r * 0.65) * a.cos(),
        center.1 + (r_jaw + core_r * 0.65) * a.sin(),
    );
    let anchor = (center.0 + core_r * a.cos(), center.1 + core_r * a.sin());
    stage25d::draw_conduit_pulse(
        fb,
        &[tip, anchor],
        col,
        text,
        phase + idx as f32 * 0.2,
        3,
        1.5,
    );
    fb.dot_glow(tip.0, tip.1, col, 3.6, 10.0, 0.95, true);
}

fn overlay_labels(buf: &mut Buffer, r: Rect, snap: &TraceLabSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 6 || r.width < 32 {
        return;
    }
    let msg = match c.view % 3 {
        0 => snap.spans.get(sel).map_or_else(
            || " NO SPANS ".into(),
            |s| {
                format!(
                    " {} :: {} | DUR {:.0}ms | EXCL SELF {:.0}ms ",
                    s.service,
                    s.op,
                    s.end_ms - s.start_ms,
                    s.self_ms
                )
            },
        ),
        1 => format!(
            " HYDRAULIC LATENCY TUNNEL | SYNTHETIC DELAY +{:.0}ms (Press +/- to dial) ",
            injected_delay_ms(c)
        ),
        _ => {
            let blocked = snap.locks.iter().filter(|l| l.blocked).count();
            format!(
                " KERNEL LOCKS {} | CONTENDED WAITERS {} | OFD locks tagged pid:-1 ",
                snap.locks.len(),
                blocked
            )
        }
    };
    write(
        buf,
        Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
        &msg,
        bold(MINT),
    );
}

fn draw_locks_rail(buf: &mut Buffer, r: Rect, locks: &[KernelLock], sel: usize) {
    let mut y = 4u16;
    for (i, lk) in locks.iter().take(10).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let pid_s = if lk.pid < 0 {
            "pid:-1(OFD)".into()
        } else {
            format!("pid:{}", lk.pid)
        };
        let st = if lk.blocked { "WAIT!" } else { "HELD " };
        let mark = if i == sel { "▸" } else { " " };
        let col = if lk.blocked { CORAL } else { MINT };
        write(
            buf,
            row(r, y),
            &format!(" {mark} {} {} {st}", lk.kind, lk.mode),
            bold(col),
        );
        write(
            buf,
            row(r, y + 1),
            &format!("   {pid_s} {}", lk.target),
            fg(MUTED),
        );
        y += 2;
    }
}

fn draw_spans_rail(buf: &mut Buffer, r: Rect, spans: &[TraceSpan], sel: usize) {
    let mut y = 4u16;
    for (i, sp) in spans.iter().take(10).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let l1 = format!(
            "{mark}{:<12} self:{:>4.0}ms",
            &sp.service[..sp.service.len().min(12)],
            sp.self_ms
        );
        let l2 = format!("  {}", &sp.op[..sp.op.len().min(28)]);
        let sty = if sp.error {
            bold(CORAL)
        } else if i == sel {
            theme::selected()
        } else {
            fg(TEAL)
        };
        write(buf, row(r, y), &l1, sty);
        write(buf, row(r, y + 1), &l2, fg(MUTED));
        y += 2;
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &TraceLabSnapshot, sel: usize, c: ExtCtrl) {
    theme::fill(buf, r, theme::PANEL);
    let locks_mode = c.view % 3 == 2;
    let title = if locks_mode {
        " KERNEL LOCKS (/proc/locks)"
    } else {
        " OTLP SPANS (EXCL SELF MS)"
    };
    write(buf, row(r, 0), title, bold(TEAL));
    write(buf, row(r, 1), " [W/S] Select  [+/-] Delay", fg(MUTED));
    if locks_mode {
        draw_locks_rail(buf, r, &snap.locks, sel);
    } else {
        draw_spans_rail(buf, r, &snap.spans, sel);
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &TraceLabSnapshot, sel: usize) {
    write(buf, row(r, 0), " TRACE LAB (ASCII FALLBACK)", bold(TEAL));
    for (i, sp) in snap
        .spans
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<12} {:<24} {:.0}..{:.0}ms self={:.0}ms",
            if i == sel { ">" } else { " " },
            sp.service,
            sp.op,
            sp.start_ms,
            sp.end_ms,
            sp.self_ms
        );
        write(
            buf,
            row(r, i as u16 + 1),
            &s,
            fg(if sp.error { CORAL } else { MINT }),
        );
    }
}
