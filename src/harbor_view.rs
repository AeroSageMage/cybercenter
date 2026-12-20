//! HOLOCORE v3 HARBOR CLOCKWORK (BALTIC / FINLAND FINTRAFFIC DIGITRAFFIC AIS):
//! 2.5D Admiralty Hydrodynamic Model Basin with physically exact 19.47° Kelvin wave
//! V-wakes trailing every vessel, Isometric Quay Berth Clockwork Timeline, and VTS Rose.

use crate::{
    ext_ui::{self, ExtClick, ExtCtrl, fill_rect_f, render_holo_pane, split_body},
    focus::FocusEntity,
    holo::{self, color_rgb, fb::PixelFb, stage25d},
    model::{ExtPayload, SnapshotLookup},
    palette::Palette,
    providers::harbor::{self, HarborSnapshot, HarborSource, VesselFix},
    scenes::SceneState,
    theme::{self, AMBER, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::{FRAC_PI_2, TAU};

const PILLS: [&str; 3] = [" ADMIRALTY BASIN ", " QUAY TIMELINE ", " VTS ROSE "];
const RAIL_ITEM_Y0: u16 = 4;
const RAIL_STRIDE: u16 = 2;
const RAIL_CAPACITY: usize = 11;
/// Exact Lord Kelvin deep-water ship-wake half-angle: arcsin(1/3) ≈ 19.4712° (0.33984 rad).
const KELVIN_HALF_RAD: f32 = 0.339_837;

fn ctrl(st: &SceneState) -> ExtCtrl {
    st.tracking.map(|t| t.ext).unwrap_or_default()
}

fn payload(snaps: &dyn SnapshotLookup) -> Option<HarborSnapshot> {
    snaps
        .get("harbor")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Harbor(v) => Some((**v).clone()),
            _ => None,
        })
}

pub(crate) fn snapshot_for(st: &SceneState) -> HarborSnapshot {
    let snap = payload(st.snapshots);
    if st.demo {
        return match snap {
            Some(s) if s.source == HarborSource::Demo => s,
            _ => harbor::demo_harbor(),
        };
    }
    match snap {
        Some(s) if s.current(st.clock) => s,
        _ => HarborSnapshot::unavailable(),
    }
}

pub(crate) fn item_count(snaps: &dyn SnapshotLookup) -> usize {
    snaps
        .get("harbor")
        .and_then(|s| s.ext.as_deref())
        .and_then(|e| match e {
            ExtPayload::Harbor(v) => Some(v.vessels.len()),
            _ => None,
        })
        .unwrap_or(10)
        .max(1)
}

pub(crate) fn focus_for(snaps: &dyn SnapshotLookup, c: ExtCtrl, tick: u64) -> Option<FocusEntity> {
    let snap = payload(snaps)?;
    match snap.source {
        HarborSource::Demo => {}
        HarborSource::Live { .. } if snap.current(crate::model::now()) => {}
        _ => return None,
    }
    let v = snap
        .vessels
        .get(c.resolved_item(snap.vessels.len(), tick, 90))?;
    Some(FocusEntity::Mmsi(v.mmsi))
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<ExtClick> {
    ext_ui::pick_standard(
        r,
        col,
        row_y,
        PILLS,
        RAIL_ITEM_Y0,
        RAIL_STRIDE,
        RAIL_CAPACITY,
    )
}

fn header_badge(source: HarborSource) -> (&'static str, Color) {
    match source {
        HarborSource::Demo => (" [DEMO] BALTIC / FINLAND AIS ", MINT),
        HarborSource::Live { .. } => (" [LIVE] BALTIC / FINLAND AIS ", MINT),
        HarborSource::Unavailable => (" [NO LIVE AIS] BALTIC / FINLAND ", AMBER),
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    let snap = snapshot_for(st);
    let sel = c.resolved_item(snap.vessels.len(), st.tick, 90);
    let view = c.view % 3;
    let (badge, badge_ink) = header_badge(snap.source);
    ext_ui::draw_header(
        buf,
        r,
        " HARBOR / KELVIN BASIN",
        PILLS,
        view,
        badge,
        badge_ink,
    );
    draw_subbar(buf, r, &snap, sel, c);
    if r.height < 8 || r.width < 24 {
        return;
    }
    let (main_r, rail_r) = split_body(r);
    if st.ascii || st.reduced_color {
        render_ascii(buf, main_r, &snap, sel, usize::from(view));
    } else {
        render_holo(buf, main_r, st, &snap, sel, c);
    }
    draw_feed_notice(buf, main_r, &snap, usize::from(view));
    if let Some(rail) = rail_r {
        draw_rail(buf, rail, &snap, sel);
    }
}

fn speed_text(sog_kt: Option<f32>) -> String {
    sog_kt.map_or_else(|| "--kt".into(), |v| format!("{v:.1}kt"))
}

fn course_text(cog_deg: Option<f32>) -> String {
    cog_deg.map_or_else(|| "--°".into(), |v| format!("{v:.0}°"))
}

fn destination_text(v: &VesselFix) -> &str {
    v.port_dest.as_deref().unwrap_or("UNKNOWN")
}

fn feed_notice(snap: &HarborSnapshot, view: usize) -> Option<(&'static str, &'static str)> {
    if snap.source == HarborSource::Demo {
        return None;
    }
    if view == 1 {
        return Some((
            "LIVE QUAY VISITS UNAVAILABLE",
            "Port calls are not connected. Quay examples are demo-only.",
        ));
    }
    if snap.source == HarborSource::Unavailable {
        return Some((
            "NO CURRENT AIS POSITIONS",
            "Waiting for a fresh Fintraffic AIS report.",
        ));
    }
    if snap.vessels.is_empty() {
        return Some((
            "NO FRESH VESSELS IN VIEW",
            "Fintraffic responded; no current reports inside this basin.",
        ));
    }
    None
}

fn draw_feed_notice(buf: &mut Buffer, r: Rect, snap: &HarborSnapshot, view: usize) {
    let Some((title, detail)) = feed_notice(snap, view) else {
        return;
    };
    write(buf, row(r, 1), &format!(" {title}"), bold(AMBER));
    write(buf, row(r, 2), &format!(" {detail}"), fg(MUTED));
}

fn draw_subbar(buf: &mut Buffer, r: Rect, snap: &HarborSnapshot, sel: usize, c: ExtCtrl) {
    if r.height < 3 {
        return;
    }
    let cur = snap.vessels.get(sel).map_or_else(
        || "-".into(),
        |v| {
            format!(
                "{} [{}] {} COG {} -> {}",
                v.name,
                v.class,
                speed_text(v.sog_kt),
                course_text(v.cog_deg),
                destination_text(v)
            )
        },
    );
    let txt = format!(
        " {} | VESSELS {} | {}",
        snap.region_badge,
        snap.vessels.len(),
        cur
    );
    write(buf, row(r, 1), &txt, bold(MINT));
    if r.width >= 96 {
        let mode = if c.pinned { "LOCK" } else { "SCAN" };
        right(
            buf,
            row(r, 1),
            &format!(" 19.47° KELVIN / {mode} "),
            fg(TEAL),
        );
    }
}

fn live_as_of(snap: &HarborSnapshot) -> Option<i64> {
    match snap.source {
        HarborSource::Live { as_of } => Some(as_of),
        HarborSource::Demo | HarborSource::Unavailable => None,
    }
}

fn source_key(source: HarborSource) -> u64 {
    match source {
        HarborSource::Demo => 0,
        HarborSource::Unavailable => 1,
        HarborSource::Live { .. } => 2,
    }
}

fn holo_signature(snap: &HarborSnapshot, view: u8, sel: usize, tick: u64, pal: Palette) -> u64 {
    holo::sig_hash(&[
        451,
        u64::from(view),
        sel as u64,
        source_key(snap.source),
        snap.vessels.len() as u64,
        live_as_of(snap).unwrap_or(0) as u64,
        stage25d::anim_step(tick, 108),
        u64::from(holo::palette_hash(pal)),
    ])
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    snap: &HarborSnapshot,
    sel: usize,
    c: ExtCtrl,
) {
    let pal = theme::pal();
    let view = c.view % 3;
    let phase = stage25d::anim_phase(st.tick, 108);
    let sig = holo_signature(snap, view, sel, st.tick, pal);
    if render_holo_pane(
        r,
        451,
        sig,
        pal,
        u64::from(view),
        |_, _| {},
        |fb, p| match view {
            0 => draw_admiralty_basin(fb, p, snap, sel, phase),
            1 => draw_quay_timeline(fb, p, snap, phase),
            _ => draw_vts_rose(fb, p, snap, sel, phase),
        },
    ) {
        if let Some(v) = snap.vessels.get(sel) {
            let s = format!(
                " MMSI {} | {} ({}) | {:.2}°N {:.2}°E | SOG {} | DEST {} ",
                v.mmsi,
                v.name,
                v.class,
                v.lat,
                v.lon,
                speed_text(v.sog_kt),
                destination_text(v)
            );
            write(
                buf,
                Rect::new(r.x + 2, r.y + r.height - 2, r.width.saturating_sub(4), 1),
                &s,
                bold(MINT),
            );
        }
    } else {
        render_ascii(buf, r, snap, sel, usize::from(view));
    }
}

fn vessel_rgb(v: &VesselFix, pal: Palette) -> [u8; 3] {
    match v.class {
        "TANKER" => color_rgb(pal.alert),
        "PASSENGER" => color_rgb(pal.primary),
        "CARGO" => color_rgb(pal.secondary),
        _ => color_rgb(pal.warn),
    }
}

fn vessel_motion(v: &VesselFix, snap: &HarborSnapshot) -> Option<(f32, f32)> {
    let sog = v.sog_kt?;
    let cog = v.cog_deg?;
    if matches!(snap.source, HarborSource::Live { .. }) && sog <= 0.0 {
        None
    } else {
        Some((sog, cog))
    }
}

fn draw_admiralty_basin(
    fb: &mut PixelFb,
    pal: Palette,
    snap: &HarborSnapshot,
    sel: usize,
    phase: f32,
) {
    let grid = color_rgb(pal.grid);
    let text = color_rgb(pal.text);
    // Bathymetric graticule lines for Gulf of Finland (21..27°E, 59.6..60.6°N).
    for k in 1..6 {
        let x = fb.w as f32 * k as f32 / 6.0;
        let y = fb.h as f32 * k as f32 / 6.0;
        fb.line_aa(
            (x, 20.0),
            (x, fb.h as f32 - 20.0),
            grid,
            0.55,
            0.0,
            0.34,
            false,
        );
        fb.line_aa(
            (20.0, y),
            (fb.w as f32 - 20.0, y),
            grid,
            0.55,
            0.0,
            0.34,
            false,
        );
    }
    let pad = 54.0;
    let w = (fb.w as f32 - pad * 2.0).max(60.0);
    let h = (fb.h as f32 - pad * 2.0).max(60.0);
    for (i, v) in snap.vessels.iter().take(16).enumerate() {
        let nx = ((v.lon - 21.0) / 6.2).clamp(0.05, 0.95);
        let ny = 1.0 - ((v.lat - 59.6) / 0.95).clamp(0.05, 0.95);
        let px = pad + nx * w;
        let py = pad + ny * h;
        let col = vessel_rgb(v, pal);
        let focused = i == sel;
        if let Some((sog, cog)) = vessel_motion(v, snap) {
            let hdg = (cog - 90.0).to_radians();
            let wake_len = (24.0 + sog * 4.5).min(150.0);
            draw_kelvin_wake(fb, (px, py), hdg, wake_len, col, phase + i as f32 * 0.12);
            // Forward bow velocity vector.
            let bow = (
                px + hdg.cos() * (14.0 + sog * 1.1),
                py + hdg.sin() * (14.0 + sog * 1.1),
            );
            fb.line_aa(
                (px, py),
                bow,
                if focused { text } else { col },
                if focused { 1.8 } else { 1.1 },
                2.4,
                0.95,
                true,
            );
        }
        fb.dot_glow(
            px,
            py,
            if focused { text } else { col },
            if focused { 4.8 } else { 2.8 },
            10.0,
            0.96,
            true,
        );
        if focused {
            fb.ring_aa(
                px,
                py,
                14.0 + (phase * TAU).sin().abs() * 5.0,
                text,
                1.3,
                3.0,
                0.92,
                true,
            );
        }
    }
}

fn draw_kelvin_wake(
    fb: &mut PixelFb,
    pos: (f32, f32),
    hdg: f32,
    len: f32,
    col: [u8; 3],
    phase: f32,
) {
    let astern = hdg + std::f32::consts::PI;
    for side in [-1.0f32, 1.0] {
        let a = astern + side * KELVIN_HALF_RAD;
        let tip = (pos.0 + a.cos() * len, pos.1 + a.sin() * len);
        fb.line_aa(
            pos,
            tip,
            stage25d::scale_rgb(col, 0.85),
            1.1,
            2.6,
            0.72,
            true,
        );
    }
    // Transverse Kelvin wave crests propagating astern inside the 19.47° V-envelope.
    for crest in 1..=5 {
        let t = ((crest as f32 / 5.0) + phase * 0.25).fract().max(0.12);
        let d = t * len;
        let a1 = astern - KELVIN_HALF_RAD;
        let a2 = astern + KELVIN_HALF_RAD;
        let p1 = (pos.0 + a1.cos() * d, pos.1 + a1.sin() * d);
        let p2 = (pos.0 + a2.cos() * d, pos.1 + a2.sin() * d);
        fb.line_aa(p1, p2, col, 0.75, 1.6, (1.0 - t) * 0.65, true);
    }
}

fn draw_quay_timeline(fb: &mut PixelFb, pal: Palette, snap: &HarborSnapshot, phase: f32) {
    let primary = color_rgb(pal.primary);
    let warn = color_rgb(pal.warn);
    let edge = color_rgb(pal.edge);
    let text = color_rgb(pal.text);
    let n = snap.visits.len().clamp(1, 8);
    let rh = ((fb.h as f32 - 80.0) / n as f32).clamp(32.0, 96.0);
    let x0 = 42.0;
    let bw = (fb.w as f32 - 84.0).max(60.0);
    for (i, q) in snap.visits.iter().take(n).enumerate() {
        let y = 36.0 + i as f32 * rh;
        let frac = (q.progress_pct / 100.0).clamp(0.08, 1.0);
        let col = if q.status == "APPROACH" || q.status == "DEPARTING" {
            warn
        } else {
            primary
        };
        fill_rect_f(
            fb,
            x0,
            y + 6.0,
            bw,
            rh * 0.52,
            stage25d::scale_rgb(edge, 0.35),
            0.48,
        );
        fill_rect_f(fb, x0, y + 6.0, bw * frac, rh * 0.52, col, 0.72);
        fb.dot_glow(
            x0 + bw * frac,
            y + 6.0 + rh * 0.26,
            text,
            3.2,
            9.0 + (phase * TAU).sin().abs() * 3.0,
            0.94,
            true,
        );
    }
}

fn draw_vts_rose(fb: &mut PixelFb, pal: Palette, snap: &HarborSnapshot, sel: usize, phase: f32) {
    let primary = color_rgb(pal.primary);
    let grid = color_rgb(pal.grid);
    let (cx, cy) = (fb.w as f32 * 0.5, fb.h as f32 * 0.51);
    let rad = (fb.w.min(fb.h) as f32) * 0.41;
    for f in [0.33, 0.66, 1.0] {
        fb.ring_aa(cx, cy, rad * f, grid, 0.8, 0.0, 0.48, false);
    }
    stage25d::draw_sweep_wedge(fb, (cx, cy), rad, rad, phase * TAU, 0.60, primary, 0.34);
    for (i, v) in snap.vessels.iter().take(16).enumerate() {
        let Some((sog, cog)) = vessel_motion(v, snap) else {
            continue;
        };
        let a = -FRAC_PI_2 + cog.to_radians();
        let rr = rad * (sog / 28.0).clamp(0.14, 0.98);
        let px = cx + rr * a.cos();
        let py = cy + rr * a.sin();
        let col = vessel_rgb(v, pal);
        fb.line_aa(
            (cx, cy),
            (px, py),
            col,
            if i == sel { 1.6 } else { 0.8 },
            1.8,
            0.65,
            true,
        );
        fb.dot_glow(
            px,
            py,
            col,
            if i == sel { 4.8 } else { 2.8 },
            10.0,
            0.95,
            true,
        );
    }
}

fn utc_time(time: i64) -> String {
    sgp4::chrono::DateTime::<sgp4::chrono::Utc>::from_timestamp(time, 0)
        .map_or_else(|| "--:--:--".into(), |t| t.format("%H:%M:%S").to_string())
}

fn draw_rail(buf: &mut Buffer, r: Rect, snap: &HarborSnapshot, sel: usize) {
    theme::fill(buf, r, theme::PANEL);
    write(buf, row(r, 0), " BALTIC / FINLAND AIS", bold(TEAL));
    write(buf, row(r, 1), " [W/S] Vessel  [A/D] View", fg(MUTED));
    if let Some(as_of) = live_as_of(snap) {
        write(
            buf,
            row(r, 2),
            &format!(" AIS {} UTC", utc_time(as_of)),
            bold(TEAL),
        );
        write(buf, row(r, 3), " DEST REPORTED VIA AIS", fg(MUTED));
    }
    let mut y = RAIL_ITEM_Y0;
    for (i, v) in snap.vessels.iter().take(RAIL_CAPACITY).enumerate() {
        if y + 1 >= r.height {
            break;
        }
        let mark = if i == sel { "▸" } else { " " };
        let name: String = v.name.chars().take(16).collect();
        let l1 = format!("{mark}{:<16} {:>5}", name, speed_text(v.sog_kt));
        let l2 = format!(
            "  {:<9} {:>4} {}",
            v.class,
            course_text(v.cog_deg),
            destination_text(v)
        );
        let sty = if v.class == "TANKER" {
            bold(CORAL)
        } else if i == sel {
            theme::selected()
        } else {
            fg(TEAL)
        };
        write(buf, row(r, y), &l1, sty);
        write(
            buf,
            row(r, y + 1),
            &l2,
            fg(if v.class == "TUG" { AMBER } else { MUTED }),
        );
        y += RAIL_STRIDE;
    }
}

fn render_ascii_visits(buf: &mut Buffer, r: Rect, snap: &HarborSnapshot) {
    for (i, q) in snap
        .visits
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            " {:<16} {:<5} {:<14} {:>3.0}% {}",
            q.vessel, q.port, q.berth, q.progress_pct, q.status
        );
        write(buf, row(r, i as u16 + 1), &s, fg(MINT));
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, snap: &HarborSnapshot, sel: usize, view: usize) {
    write(
        buf,
        row(r, 0),
        " HARBOR CLOCKWORK (ASCII) BALTIC / FINLAND AIS",
        bold(TEAL),
    );
    if view == 1 {
        render_ascii_visits(buf, r, snap);
        return;
    }
    for (i, v) in snap
        .vessels
        .iter()
        .take(usize::from(r.height.saturating_sub(2)))
        .enumerate()
    {
        let s = format!(
            "{} {:<16} {:<9} {:>5} COG {:>4} -> {}",
            if i == sel { ">" } else { " " },
            v.name,
            v.class,
            speed_text(v.sog_kt),
            course_text(v.cog_deg),
            destination_text(v)
        );
        write(buf, row(r, i as u16 + 1), &s, fg(MINT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::Snapshot, tracking::Tracking};
    use std::{collections::BTreeMap, sync::Arc};

    const CLOCK: u64 = 1_791_072_000;

    fn live_snapshot(as_of: i64) -> HarborSnapshot {
        HarborSnapshot {
            source: HarborSource::Live { as_of },
            region_badge: "BALTIC / FINLAND AIS",
            vessels: vec![VesselFix {
                mmsi: 230_000_001,
                name: "LIVE FERRY".into(),
                class: "PASSENGER",
                lat: 60.1,
                lon: 24.9,
                sog_kt: Some(12.0),
                cog_deg: Some(90.0),
                port_dest: Some("FIHEL".into()),
            }],
            visits: Vec::new(),
        }
    }

    fn snapshots_with(harbor: HarborSnapshot) -> BTreeMap<String, Snapshot> {
        let snap = Snapshot {
            ext: Some(Arc::new(ExtPayload::Harbor(Arc::new(harbor)))),
            ..Snapshot::default()
        };
        BTreeMap::from([("harbor".into(), snap)])
    }

    fn render_live_text(
        snaps: &BTreeMap<String, Snapshot>,
        tracking: &Tracking,
        clock: u64,
        width: u16,
        height: u16,
    ) -> String {
        let mut st = SceneState::demo_for_test(snaps, tracking);
        st.demo = false;
        st.clock = clock;
        st.ascii = true;
        st.reduced_color = true;
        let rect = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(rect);
        render(&mut buf, rect, &st);
        buf.content
            .chunks(usize::from(width))
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn row_text(buf: &Buffer, width: u16, y: u16) -> String {
        buf.content
            .chunks(usize::from(width))
            .nth(usize::from(y))
            .unwrap()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn demo_and_unavailable_have_distinct_holo_signatures() {
        let pal = theme::pal();
        let demo = harbor::demo_harbor();
        let unavailable = HarborSnapshot::unavailable();
        assert_ne!(
            holo_signature(&demo, 0, 0, 0, pal),
            holo_signature(&unavailable, 0, 0, 0, pal)
        );

        let mut empty_demo = demo.clone();
        empty_demo.vessels.clear();
        assert_ne!(
            holo_signature(&demo, 0, 0, 0, pal),
            holo_signature(&empty_demo, 0, 0, 0, pal)
        );
        assert_eq!(empty_demo.vessels.len(), unavailable.vessels.len());
        assert_ne!(
            holo_signature(&empty_demo, 0, 0, 0, pal),
            holo_signature(&unavailable, 0, 0, 0, pal)
        );
    }

    #[test]
    fn live_rail_rows_align_with_pick_click_stride() {
        let mut snap = live_snapshot(CLOCK as i64);
        let mut second = snap.vessels[0].clone();
        second.mmsi += 1;
        second.name = "LIVE TANKER".into();
        second.class = "TANKER";
        snap.vessels.push(second);

        let outer = Rect::new(0, 0, 90, 30);
        let (_, Some(rail)) = crate::ext_ui::split_body(outer) else {
            panic!("wide harbor view must expose a vessel rail")
        };
        let mut buf = Buffer::empty(outer);
        draw_rail(&mut buf, rail, &snap, 0);
        let y0 = rail.y + 4;
        let first = row_text(&buf, outer.width, y0);
        let first_detail = row_text(&buf, outer.width, y0 + 1);
        let second_row = row_text(&buf, outer.width, y0 + 2);
        assert!(first.contains("LIVE FERRY"), "{first}");
        assert!(first_detail.contains("PASSENGER"), "{first_detail}");
        assert!(second_row.contains("LIVE TANKER"), "{second_row}");

        let col = rail.x + 1;
        assert_eq!(pick_click(outer, col, y0), Some(ExtClick::Item(0)));
        assert_eq!(pick_click(outer, col, y0 + 1), Some(ExtClick::Item(0)));
        assert_eq!(pick_click(outer, col, y0 + 2), Some(ExtClick::Item(1)));
        assert_eq!(pick_click(outer, col, y0 + 3), Some(ExtClick::Item(1)));
        assert_eq!(pick_click(outer, col, y0 + 2 * 11), None);
    }

    #[test]
    fn live_quay_notice_is_deliberate_even_on_compact_ascii() {
        let snaps = snapshots_with(live_snapshot(CLOCK as i64 - 30));
        let mut tracking = Tracking::default();
        tracking.ext.view = 1;
        let text = render_live_text(&snaps, &tracking, CLOCK, 72, 12);
        assert!(text.contains("LIVE QUAY VISITS UNAVAILABLE"), "{text}");
        assert!(
            text.contains("Port calls are not connected. Quay examples are demo-only."),
            "{text}"
        );
        assert!(!text.contains("Olympia Q1"), "{text}");
    }

    #[test]
    fn connects_no_demo_vessels_during_live_start_or_stale_input() {
        let empty = BTreeMap::new();
        let tracking = Tracking::default();
        let mut texts = vec![render_live_text(&empty, &tracking, CLOCK, 72, 12)];

        let stale = snapshots_with(live_snapshot(CLOCK as i64 - 13 * 60));
        texts.push(render_live_text(&stale, &tracking, CLOCK, 72, 12));
        let demo = snapshots_with(harbor::demo_harbor());
        texts.push(render_live_text(&demo, &tracking, CLOCK, 72, 12));

        for text in texts {
            assert!(text.contains("NO CURRENT AIS POSITIONS"), "{text}");
            assert!(!text.contains("SILJA SERENADE"), "{text}");
            assert!(!text.contains("MEGASTAR"), "{text}");
        }

        let now = crate::model::now() as i64;
        let fresh = snapshots_with(live_snapshot(now));
        assert!(focus_for(&fresh, ExtCtrl::default(), 0).is_some());
        let old = snapshots_with(live_snapshot(now - 13 * 60));
        assert!(focus_for(&old, ExtCtrl::default(), 0).is_none());
    }
}
