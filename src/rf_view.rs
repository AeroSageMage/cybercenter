//! HOLOCORE v3 RF FOUNDRY (SDR / `rtl_tcp` WIDEBAND SPECTRUM & I/Q LOUPE):
//! Drag-orbit 3D Resonant-Cavity Spectral Occupancy Mesa with volumetric translucent
//! waterfall curtains, Circular I/Q Constellation & Phase-Lock Loupe, and 2D Peak-Hold.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, heat_rgb, render_holo_pane, split_body},
    holo::{
        self, color_rgb,
        fb::PixelFb,
        stage25d::{self, Box3D, StageBox25},
    },
    model::ExtPayload,
    palette::Palette,
    providers::{
        kiwisdr::{self, Source, Tune},
        rf_sdr::{RfCarrier, RfFoundrySnapshot},
    },
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect};
use std::f32::consts::TAU;

const PILLS: [&str; 3] = [" 3D RF MESA ", " I/Q LOUPE ", " WATERFALL 2D "];

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

pub(crate) fn snapshot_for(st: &SceneState) -> RfFoundrySnapshot {
    st.snapshots
        .get("rf_foundry")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::RfFoundry(v) => Some((**v).clone()),
            _ => None,
        })
        .unwrap_or_else(crate::providers::rf_sdr::demo_rf_foundry)
}

/// KiwiSDR scanning (`T`) dwells 5x longer per station (15 s at 30 fps) than
/// the standard 90-tick tour, so there is time to see and hear each one.
const KIWI_SLOWDOWN: u64 = 5;

/// `V`: moves to another KiwiSDR; false when that source is not in use.
pub(crate) fn next_receiver() -> bool {
    let kiwi = kiwi_active(&kiwisdr::settings());
    if kiwi {
        kiwisdr::next_receiver();
    }
    kiwi
}

/// Tick used for scan/lock resolution; shared with the key handler so that
/// locking keeps the station currently on screen.
pub(crate) fn scan_tick(tick: u64) -> u64 {
    if kiwi_active(&kiwisdr::settings()) {
        tick / KIWI_SLOWDOWN
    } else {
        tick
    }
}

fn kiwi_active(set: &kiwisdr::RfSettings) -> bool {
    set.source == Source::KiwiSdr && !set.entries.is_empty()
}

fn mode_tag(mode: &str) -> &'static str {
    match mode {
        "lsb" => "LSB",
        "am" => "AM",
        "amn" => "AMN",
        "cw" => "CW",
        "nbfm" => "NBFM",
        _ => "USB",
    }
}

fn percentile(mut v: Vec<f32>, q: f32) -> f32 {
    if v.is_empty() {
        return -120.0;
    }
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * q) as usize]
}

/// Builds the panel snapshot from the live KiwiSDR stream and the rf.toml list.
fn kiwi_snapshot(set: &kiwisdr::RfSettings, sel: usize) -> RfFoundrySnapshot {
    let live = kiwisdr::live();
    let recent: Vec<f32> = live.rows.iter().rev().take(8).flatten().copied().collect();
    let floor = percentile(recent.clone(), 0.2);
    let top = percentile(recent, 0.998).max(floor + 30.0);
    let waterfall: Vec<Vec<f32>> = live
        .rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|v| ((v - floor) / (top - floor)).clamp(0.02, 1.0))
                .collect()
        })
        .collect();
    let carriers = set
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| RfCarrier {
            freq_mhz: (e.freq_khz / 1000.0) as f32,
            label: e.label.clone(),
            mod_kind: mode_tag(&e.mode),
            snr_db: if i == sel {
                live.smeter_dbm.map_or(0.0, |s| s - floor)
            } else {
                0.0
            },
            bw_khz: e.span_khz.unwrap_or(0.0) as f32,
            band: e.band,
        })
        .collect();
    let tuned_khz = set.entries.get(sel).map_or(0.0, |e| e.freq_khz);
    let span = (live.span_khz > 0.0 && !live.rows.is_empty()).then(|| {
        (
            (live.start_khz / 1000.0) as f32,
            ((live.start_khz + live.span_khz) / 1000.0) as f32,
        )
    });
    let mut status = if live.connected {
        live.receiver_name.clone()
    } else {
        live.status.clone()
    };
    if let Some(err) = &set.error {
        status = format!("{err} | {status}");
    }
    RfFoundrySnapshot {
        live: live.connected,
        center_mhz: (tuned_khz / 1000.0) as f32,
        sample_rate_msps: (live.span_khz / 1000.0) as f32,
        waterfall,
        iq: Vec::new(),
        carriers,
        noise_floor_dbm: floor,
        source: "KIWISDR",
        status,
        span_mhz: span,
        smeter_dbm: live.smeter_dbm.filter(|_| live.connected),
        audio: live.audio_playing,
    }
}

/// Resolves the selection, drives the KiwiSDR worker and returns what to draw.
fn resolve(st: &SceneState, c: ExtCtrl) -> (RfFoundrySnapshot, usize) {
    let set = kiwisdr::settings();
    if !kiwi_active(&set) {
        let snap = snapshot_for(st);
        let sel = c.resolved_item(snap.carriers.len(), st.tick, 90);
        return (snap, sel);
    }
    let sel = c.resolved_item(set.entries.len(), st.tick / KIWI_SLOWDOWN, 90);
    let e = &set.entries[sel];
    let audio = set.audio ^ (c.flag % 2 == 1);
    kiwisdr::request(
        Tune {
            freq_khz: e.freq_khz,
            mode: e.mode.clone(),
            zoom: kiwisdr::zoom_for(e, kiwisdr::bandwidth_khz(), c.zoom),
            audio,
        },
        (st.observer.1, st.observer.2),
    );
    (kiwi_snapshot(&set, sel), sel)
}

pub(crate) fn item_count(snaps: &dyn crate::model::SnapshotLookup) -> usize {
    let set = kiwisdr::settings();
    if kiwi_active(&set) {
        return set.entries.len();
    }
    snaps
        .get("rf_foundry")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::RfFoundry(v) => Some(v.carriers.len()),
            _ => None,
        })
        .unwrap_or(6)
        .max(1)
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(r, col, row_y, PILLS, 4, 2, 24)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let (snap, sel) = resolve(st, c);
    let badge = match (snap.source, snap.live) {
        ("KIWISDR", true) if snap.audio => " [LIVE] KIWISDR + AUDIO ".to_string(),
        ("KIWISDR", true) => " [LIVE] KIWISDR ".to_string(),
        ("KIWISDR", false) => " [....] KIWISDR ".to_string(),
        (_, true) => " [LIVE] rtl_tcp I/Q ".to_string(),
        _ => " [SYN] RF FOUNDRY ".to_string(),
    };
    ext_ui::draw_header(
        buf,
        r,
        " RF FOUNDRY / SDR + I/Q",
        PILLS,
        c.view % 3,
        &badge,
        MINT,
    );
    draw_subbar(buf, r, &snap, sel, c);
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
        draw_rail(buf, rail, &snap, sel);
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &RfFoundrySnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    if snap.source == "KIWISDR" {
        let cur = snap.carriers.get(sel);
        let freq = cur.map_or(0.0, |ca| ca.freq_mhz * 1000.0);
        let mode = cur.map_or("-", |ca| ca.mod_kind);
        let level = snap
            .smeter_dbm
            .map_or_else(|| "S --".into(), |s| format!("S {s:.0}dBm"));
        let sound = if snap.audio {
            "SOUND ON"
        } else {
            "SOUND OFF [F]"
        };
        let span = if snap.sample_rate_msps > 0.0 {
            format!("SPAN {:.1}kHz", snap.sample_rate_msps * 1000.0)
        } else {
            "SPAN --".into()
        };
        let txt = format!(
            " {freq:.2}kHz {mode} | {level} | {span} | {sound} | {}",
            snap.status
        );
        write(buf, row(r, 1), &txt, bold(MINT));
        if r.width >= 110 {
            let m = if c.pinned { "LOCK" } else { "SCAN" };
            right(buf, row(r, 1), &format!(" {m} "), fg(TEAL));
        }
        return;
    }
    let cur = snap.carriers.get(sel).map_or_else(
        || "-".into(),
        |ca| {
            format!(
                "{:.3}MHz {} [{}] SNR {:.1}dB",
                ca.freq_mhz, ca.label, ca.mod_kind, ca.snr_db
            )
        },
    );
    let txt = format!(
        " CF {:.3}MHz | {:.1} MSPS | FLOOR {:.1}dBm | {}",
        snap.center_mhz, snap.sample_rate_msps, snap.noise_floor_dbm, cur
    );
    write(buf, row(r, 1), &txt, bold(MINT));
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(buf, row(r, 1), &format!(" DRAG 3D / {mode} "), fg(TEAL));
    }
}

/// Changes whenever new live waterfall rows arrive, so the cached pane redraws.
fn data_sig(snap: &RfFoundrySnapshot) -> u64 {
    let last = snap
        .waterfall
        .last()
        .map_or(0, |r| r.iter().map(|v| (v * 1000.0) as u64).sum::<u64>());
    last ^ ((snap.waterfall.len() as u64) << 40)
        ^ u64::from(snap.smeter_dbm.unwrap_or(0.0).to_bits())
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &RfFoundrySnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 96);
    let sig = holo::sig_hash(&[
        454,
        u64::from(view),
        sel as u64,
        c.zoom as u64,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, 96),
        u64::from(holo::palette_hash(pal)),
        data_sig(snap),
    ]);
    if render_holo_pane(
        r,
        454,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_rf_mesa_3d(fb, p, st, snap, phase, c),
            1 => draw_iq_loupe(fb, p, snap, phase),
            _ => draw_waterfall_2d(fb, p, snap, sel),
        },
    ) {
        if view == 2
            && let Some((lo, hi)) = snap.span_mhz
        {
            let axis = Rect::new(r.x + 1, r.y + r.height - 3, r.width.saturating_sub(2), 1);
            write(buf, axis, &format!(" {:.2} kHz", lo * 1000.0), fg(MUTED));
            right(buf, axis, &format!("{:.2} kHz ", hi * 1000.0), fg(MUTED));
        }
        if snap.source == "KIWISDR" {
            if let Some(ca) = snap.carriers.get(sel) {
                let kind = if ca.band { "BAND" } else { "TUNED" };
                let s = format!(
                    " {kind} {:.2} kHz | {} ({}) ",
                    ca.freq_mhz * 1000.0,
                    ca.label,
                    ca.mod_kind
                );
                write(
                    buf,
                    Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                    &s,
                    bold(AMBER),
                );
            }
        } else if let Some(ca) = snap.carriers.get(sel) {
            let s = format!(
                " TUNED {:.3} MHz | {} ({}) | BW {:.1} kHz | SNR {:.1} dB ",
                ca.freq_mhz, ca.label, ca.mod_kind, ca.bw_khz, ca.snr_db
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(AMBER),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel);
    }
}

fn draw_rf_mesa_3d(
    fb: &mut PixelFb,
    pal: Palette,
    st: &SceneState,
    snap: &RfFoundrySnapshot,
    phase: f32,
    c: ExtCtrl,
) {
    let yaw = 0.44 + st.camera.yaw_off;
    let pitch = (0.40 + st.camera.pitch_off).clamp(0.12, 1.15);
    let zoom = c.zoom_factor();
    let stage = StageBox25::fit(
        yaw,
        pitch,
        6.2,
        Box3D::new(-2.5 / zoom, 2.5 / zoom, 0.0, 1.55, -1.5, 1.5),
        [24.0, 20.0, 24.0, 24.0],
        fb.w as f32,
        fb.h as f32,
    );
    if snap.waterfall.is_empty() {
        return;
    }
    let recent: Vec<Vec<f32>> = snap
        .waterfall
        .iter()
        .skip(snap.waterfall.len().saturating_sub(8))
        .map(|r| resample_max(r, 64))
        .collect();
    let rows = recent.len().clamp(1, 8);
    let shift = if snap.live {
        0
    } else {
        (phase * rows as f32) as usize
    };
    for r_idx in 0..rows {
        let sweep = &recent[(r_idx + shift) % rows];
        let z = -1.25 + 2.50 * (r_idx as f32 / (rows - 1).max(1) as f32);
        let mut prev: Option<((f32, f32), (f32, f32))> = None;
        for (bi, &amp) in sweep.iter().enumerate() {
            let x = -2.35 + 4.70 * (bi as f32 / 63.0);
            let ripple = (amp + 0.03 * (phase * TAU + bi as f32 * 0.4).sin()).clamp(0.03, 1.0);
            let h = ripple * 1.45;
            let (base_xy, _) = stage.pt((x, 0.0, z));
            let (top_xy, dz) = stage.pt((x, h, z));
            let fade = stage.fade(dz);
            let col = heat_rgb(pal, ripple);
            if let Some((pb, pt)) = prev {
                stage25d::fill_scan_quad(fb, [pb, base_xy, top_xy, pt], col, (60.0 * fade) as u32);
                fb.line_aa(pt, top_xy, col, 1.35, 2.6, 0.92 * fade, true);
            }
            if ripple > 0.78 && r_idx == rows - 1 {
                fb.dot_glow(
                    top_xy.0,
                    top_xy.1,
                    color_rgb(pal.text),
                    2.5,
                    8.0,
                    0.95,
                    true,
                );
            }
            prev = Some((base_xy, top_xy));
        }
    }
}

fn draw_iq_loupe(fb: &mut PixelFb, pal: Palette, snap: &RfFoundrySnapshot, phase: f32) {
    let primary = color_rgb(pal.primary);
    let secondary = color_rgb(pal.secondary);
    let grid = color_rgb(pal.grid);
    let text = color_rgb(pal.text);
    let (cx, cy) = (fb.w as f32 * 0.50, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.41;
    for f in [0.35, 0.70, 1.0] {
        fb.ring_aa(cx, cy, rad * f, grid, 0.8, 0.0, 0.48, false);
    }
    fb.line_aa((cx - rad, cy), (cx + rad, cy), grid, 0.7, 0.0, 0.45, false);
    fb.line_aa((cx, cy - rad), (cx, cy + rad), grid, 0.7, 0.0, 0.45, false);
    stage25d::draw_sweep_wedge(fb, (cx, cy), rad, rad, phase * TAU, 0.45, secondary, 0.25);
    if snap.iq.is_empty() {
        // KiwiSDR sends demodulated audio, not I/Q: show signal level instead.
        let norm = snap
            .smeter_dbm
            .map_or(0.0, |s| ((s + 127.0) / 80.0).clamp(0.0, 1.0));
        let floor = ((snap.noise_floor_dbm + 127.0) / 80.0).clamp(0.0, 1.0);
        fb.ring_aa(cx, cy, rad * floor.max(0.05), grid, 1.2, 0.0, 0.8, false);
        fb.ring_aa(cx, cy, rad * norm.max(0.04), primary, 3.0, 9.0, 0.95, true);
        let n = 72;
        for i in 0..n {
            if (i as f32) / (n as f32) > norm {
                break;
            }
            let a = -std::f32::consts::FRAC_PI_2 + TAU * i as f32 / n as f32;
            fb.dot_glow(
                cx + a.cos() * rad,
                cy + a.sin() * rad,
                text,
                2.0,
                6.0,
                0.9,
                true,
            );
        }
        return;
    }
    let (sc, cc) = (phase * 0.35).sin_cos();
    for (idx, &(i_v, q_v)) in snap.iq.iter().enumerate() {
        let ri = i_v * cc - q_v * sc;
        let rq = i_v * sc + q_v * cc;
        let px = cx + ri * rad * 0.92;
        let py = cy - rq * rad * 0.92;
        let col = if idx % 4 == 0 { text } else { primary };
        fb.dot_glow(px, py, col, 2.2, 7.5, 0.90, true);
    }
}

fn resample_max(row: &[f32], n: usize) -> Vec<f32> {
    if row.len() <= n {
        return row.to_vec();
    }
    let per = row.len() as f32 / n as f32;
    (0..n)
        .map(|i| {
            let a = (i as f32 * per) as usize;
            let b = (((i + 1) as f32 * per) as usize).clamp(a + 1, row.len());
            row[a..b].iter().copied().fold(0.0, f32::max)
        })
        .collect()
}

fn draw_waterfall_2d(fb: &mut PixelFb, pal: Palette, snap: &RfFoundrySnapshot, sel: usize) {
    let pad = 34.0;
    let w = (fb.w as f32 - pad * 2.0).max(40.0);
    let h = (fb.h as f32 - pad * 2.0).max(40.0);
    let rows = snap.waterfall.len().max(1);
    let bins = snap.waterfall.last().map_or(64, Vec::len).max(1);
    let cw = w / bins as f32;
    let rh = (h * 0.62) / rows as f32;
    // Newest row at the top of the curtain, older rows flowing down.
    for (ri, sweep) in snap.waterfall.iter().rev().enumerate() {
        for (bi, &amp) in sweep.iter().enumerate() {
            let col = heat_rgb(pal, amp);
            fill_rect_f(
                fb,
                pad + bi as f32 * cw,
                pad + h * 0.36 + ri as f32 * rh,
                cw + 0.5,
                rh + 0.5,
                col,
                0.25 + amp * 0.72,
            );
        }
    }
    if let Some(top) = snap.waterfall.last() {
        let mut pts = Vec::with_capacity(top.len());
        for (bi, &amp) in top.iter().enumerate() {
            pts.push((pad + (bi as f32 + 0.5) * cw, pad + h * 0.34 * (1.0 - amp)));
        }
        for seg in pts.windows(2) {
            fb.line_aa(seg[0], seg[1], color_rgb(pal.primary), 1.5, 3.0, 0.94, true);
        }
    }
    // Station / band markers for every rf.toml entry inside the visible span.
    let Some((lo, hi)) = snap.span_mhz else {
        return;
    };
    if hi <= lo {
        return;
    }
    let x_of = |mhz: f32| pad + (mhz - lo) / (hi - lo) * w;
    let (y0, y1) = (pad, pad + h);
    for (i, ca) in snap.carriers.iter().enumerate() {
        let tuned = i == sel;
        let col = if tuned {
            color_rgb(pal.secondary)
        } else {
            color_rgb(pal.text)
        };
        if ca.band {
            let half = ca.bw_khz / 2000.0;
            for edge in [ca.freq_mhz - half, ca.freq_mhz + half] {
                if edge > lo && edge < hi {
                    let x = x_of(edge);
                    fb.line_aa((x, y0), (x, y1), col, 1.0, 2.0, 0.55, false);
                }
            }
        }
        if ca.freq_mhz > lo && ca.freq_mhz < hi {
            let x = x_of(ca.freq_mhz);
            let (width, alpha) = if tuned { (1.6, 0.95) } else { (1.0, 0.6) };
            fb.line_aa(
                (x, y0 - 10.0),
                (x, y0 + h * 0.34),
                col,
                width,
                3.0,
                alpha,
                true,
            );
            fb.dot_glow(x, y0 - 12.0, col, 3.0, 8.0, 0.95, true);
        }
    }
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &RfFoundrySnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    let kiwi = snap.source == "KIWISDR";
    if kiwi {
        write(buf, row(r, 0), " STATIONS & BANDS (rf.toml)", bold(TEAL));
        write(buf, row(r, 1), " [W/S] Tune [T] Scan [F] Sound", fg(MUTED));
        write(buf, row(r, 2), " [+/-] Span [V] Next receiver", fg(MUTED));
        write(buf, row(r, 3), " [A/D] View", fg(MUTED));
    } else {
        write(buf, row(r, 0), " DETECTED RF CARRIERS", bold(TEAL));
        write(buf, row(r, 1), " [W/S] Carrier  [A/D] View", fg(MUTED));
    }
    let in_view = |ca: &RfCarrier| {
        snap.span_mhz
            .is_some_and(|(lo, hi)| ca.freq_mhz > lo && ca.freq_mhz < hi)
    };
    let mut y = 4u16;
    let cap = if kiwi { 24 } else { 9 };
    for (i, ca) in snap.carriers.iter().take(cap).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel {
            "▸"
        } else if kiwi && in_view(ca) {
            "·"
        } else {
            " "
        };
        let l1 = if kiwi {
            let kind = if ca.band { "BAND" } else { ca.mod_kind };
            format!("{mark}{:>9.1}kHz {kind:<5}", ca.freq_mhz * 1000.0)
        } else {
            format!("{mark}{:>8.3}MHz {:<6}", ca.freq_mhz, ca.mod_kind)
        };
        let name: String = ca.label.chars().take(22).collect();
        let l2 = if kiwi {
            if i == sel && ca.snr_db > 0.0 {
                format!("  {name:<18} +{:>2.0}dB", ca.snr_db)
            } else {
                format!("  {name}")
            }
        } else {
            let short: String = ca.label.chars().take(16).collect();
            format!("  {short:<16} {:>4.1}dB", ca.snr_db)
        };
        let sty = if i == sel {
            theme::selected()
        } else if !kiwi && ca.snr_db >= 30.0 {
            bold(CORAL)
        } else {
            fg(TEAL)
        };
        write(buf, row(r, y), &l1, sty);
        write(buf, row(r, y + 1), &l2, fg(MUTED));
        y += 2;
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &RfFoundrySnapshot, sel: usize) {
    write(
        buf,
        row(r, 0),
        &format!(" RF FOUNDRY (ASCII) CF {:.3}MHz", snap.center_mhz),
        bold(TEAL),
    );
    for (i, ca) in snap
        .carriers
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:>8.3} MHz {:<16} {:<6} SNR={:>4.1}dB BW={:.1}kHz",
            if i == sel { ">" } else { " " },
            ca.freq_mhz,
            ca.label,
            ca.mod_kind,
            ca.snr_db,
            ca.bw_khz
        );
        write(buf, row(r, i as u16 + 1), &s, fg(MINT));
    }
}
