//! WHODIS DOMAIN INTEL — HOLOCORE v3 HUD, typography overlays, right-rail
//! dossier inspector, click hit-testing, and SYNAPSE LENS entity brushing.

use crate::{
    ext_ui::{pill_style, render_holo_pane, split_body},
    focus::FocusEntity,
    holo::{self, stage25d},
    model::{ExtPayload, SnapshotLookup},
    providers::whodis::{
        AXIS_LABELS, FindingSev, PivotKind, TargetKind, WhodisDossier, parse_asn_u32, short_name,
    },
    scenes::SceneState,
    theme::{self, AMBER, BAR, BASE, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    whodis_ctrl::{WhodisCtrl, WhodisSession, WhodisView},
    whodis_gpu::{self, RenderArgs, hardening_flags},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WhodisClick {
    View(WhodisView),
    OpenSearch,
    ToggleTour,
    Item(usize),
}

pub(crate) fn dossier_for(st: &SceneState) -> Arc<WhodisDossier> {
    if let Some(active) =
        crate::whodis_ctrl::with_active_session(|s| s.and_then(|x| x.active.clone()))
    {
        return active;
    }
    if let Some(ext) = st.snapshots.get("whodis").and_then(|s| s.ext.as_deref())
        && let ExtPayload::Whodis(d) = ext
    {
        return Arc::clone(d);
    }
    let idx = st.tracking.map_or(0, |t| t.whodis.demo_idx);
    Arc::new(crate::providers::whodis::demo_dossier(idx))
}

pub(crate) fn item_count(d: &WhodisDossier, view: WhodisView) -> usize {
    let n = match view {
        WhodisView::Citadel3D => citadel_entity_count(d),
        WhodisView::DiagRadar => d.findings.len(),
        WhodisView::DnsStack => d.dns_records.len().max(d.stack.len()),
        WhodisView::PivotGraph => d.pivots.len(),
    };
    n.max(1)
}

pub(crate) fn selected_pivot(d: &WhodisDossier, ctrl: WhodisCtrl, tick: u64) -> Option<String> {
    if ctrl.view == WhodisView::PivotGraph {
        let idx = ctrl.resolved_item(d.pivots.len(), tick);
        return d.pivots.get(idx).map(|p| p.value.clone());
    }
    if ctrl.view == WhodisView::Citadel3D {
        let idx = ctrl.resolved_item(citadel_entity_count(d), tick);
        let ns_n = d.registration.nameservers.len().min(6);
        if idx < ns_n {
            return d.registration.nameservers.get(idx).cloned();
        }
        let net_i = idx - ns_n;
        if let Some(net) = d.networks.get(net_i) {
            return Some(net.address.clone());
        }
    }
    None
}

pub(crate) fn focus_for(
    snaps: &dyn SnapshotLookup,
    sess: &WhodisSession,
    ctrl: WhodisCtrl,
    tick: u64,
) -> Option<FocusEntity> {
    let d = active_dossier(snaps, sess, ctrl.demo_idx);
    if ctrl.view == WhodisView::PivotGraph
        && let Some(piv) = d.pivots.get(ctrl.resolved_item(d.pivots.len(), tick))
    {
        return focus_from_pivot(piv.kind, &piv.value);
    }
    match d.kind {
        TargetKind::Domain => Some(FocusEntity::Domain(d.target.clone())),
        TargetKind::Ip => Some(FocusEntity::Ip(d.target.clone())),
        TargetKind::Cidr => Some(FocusEntity::Prefix(d.target.clone())),
        TargetKind::Asn => parse_asn_u32(&d.target).map(FocusEntity::Asn),
    }
}

fn focus_from_pivot(kind: PivotKind, val: &str) -> Option<FocusEntity> {
    match kind {
        PivotKind::Ip => Some(FocusEntity::Ip(val.to_string())),
        PivotKind::Asn => parse_asn_u32(val).map(FocusEntity::Asn),
        _ => Some(FocusEntity::Domain(val.to_string())),
    }
}

pub(crate) fn active_dossier(
    snaps: &dyn SnapshotLookup,
    sess: &WhodisSession,
    demo_idx: usize,
) -> Arc<WhodisDossier> {
    if let Some(a) = &sess.active {
        return Arc::clone(a);
    }
    if let Some(ext) = snaps.get("whodis").and_then(|s| s.ext.as_deref())
        && let ExtPayload::Whodis(d) = ext
    {
        return Arc::clone(d);
    }
    sess.current_or_demo(demo_idx)
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let ctrl = st.tracking.map(|t| t.whodis).unwrap_or_default();
    let d = dossier_for(st);
    crate::whodis_ctrl::with_active_session(|sess| {
        let scanning = sess.is_some_and(|s| s.scanning_target.is_some());
        let sel = ctrl.resolved_item(item_count(&d, ctrl.view), st.tick);
        draw_header(buf, r, ctrl.view, &d, scanning);
        draw_subbar(buf, r, &d, ctrl, sess, st.tick);
        if r.height < 8 || r.width < 24 {
            return;
        }
        let (main_r, rail_r) = split_body(r);
        if st.ascii || st.reduced_color {
            render_ascii(buf, main_r, &d, ctrl.view, sel);
        } else if render_holo(buf, main_r, st, &d, ctrl, sel, scanning) {
            overlay_canvas_hud(buf, main_r, &d, ctrl.view, sel, sess);
        }
        if let Some(rail) = rail_r {
            draw_rail(buf, rail, &d, ctrl, sel, sess);
        }
    });
}

fn draw_header(buf: &mut Buffer, r: Rect, active: WhodisView, d: &WhodisDossier, scanning: bool) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " WHODIS DOMAIN INTEL", bold(TEAL));
    if r.width >= 76 {
        let mut x = head.x + 22;
        for view in WhodisView::ALL {
            let lbl = view.label();
            let w = lbl.len() as u16;
            if x + w + 12 >= head.right() {
                break;
            }
            write(
                buf,
                Rect::new(x, head.y, w, 1),
                lbl,
                pill_style(active == view),
            );
            x += w + 1;
        }
        if x + 24 < head.right() {
            write(
                buf,
                Rect::new(x + 1, head.y, 10, 1),
                "[F] TARGET",
                bold(BASE).bg(TEAL),
            );
        }
    }
    if r.width >= 104 {
        let (badge, col) = if scanning {
            (" [SCANNING] ", AMBER)
        } else {
            let col = if d.scores.error > 0 { CORAL } else { MINT };
            (d.origin.badge(), col)
        };
        right(buf, head, &format!(" {badge} "), bold(col));
    }
}

fn draw_subbar(
    buf: &mut Buffer,
    r: Rect,
    d: &WhodisDossier,
    ctrl: WhodisCtrl,
    sess: Option<&WhodisSession>,
    tick: u64,
) {
    if r.height < 3 {
        return;
    }
    let line = row(r, 1);
    let txt = if let Some(target) = sess.and_then(|s| s.scanning_target.as_deref()) {
        const SPIN: [char; 8] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧'];
        let ch = SPIN[((tick / 3) as usize) % SPIN.len()];
        format!(" {ch} INVESTIGATING {target} (RDAP · DNS · TLS · STACK · RPKI)...")
    } else {
        format!(
            " [{}] {} | {}ms | P:{} I:{} W:{} E:{} | {}",
            d.kind.badge(),
            d.target,
            d.elapsed_ms,
            d.scores.pass,
            d.scores.info,
            d.scores.warn,
            d.scores.error,
            short_name(&d.summary, 48),
        )
    };
    let col = if d.scores.error > 0 {
        CORAL
    } else if d.scores.warn > 0 {
        AMBER
    } else {
        MINT
    };
    write(buf, line, &txt, bold(col));
    if r.width >= 98 {
        let hint = if ctrl.view == WhodisView::PivotGraph {
            " V PIVOT | F TARGET "
        } else if ctrl.view.is_3d() {
            if ctrl.pinned {
                " DRAG 3D | LOCK "
            } else {
                " DRAG 3D | SCAN "
            }
        } else if ctrl.pinned {
            " F TARGET | LOCK "
        } else {
            " F TARGET | SCAN "
        };
        right(buf, line, hint, fg(TEAL));
    }
}

fn render_holo(
    buf: &mut Buffer,
    r: Rect,
    st: &SceneState,
    d: &WhodisDossier,
    ctrl: WhodisCtrl,
    sel: usize,
    scanning: bool,
) -> bool {
    let pal = theme::pal();
    let period = if scanning { 48 } else { 144 };
    let phase = stage25d::anim_phase(st.tick, period);
    let target_hash =
        holo::sig_hash(&[d.observed_unix, d.target.len() as u64, d.elapsed_ms as u64]);
    let sig = holo::sig_hash(&[
        462,
        u64::from(ctrl.view.index()),
        sel as u64,
        ctrl.zoom as u64,
        u64::from(scanning),
        target_hash,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, period),
        u64::from(holo::palette_hash(pal)),
    ]);
    let args = RenderArgs {
        view: ctrl.view,
        sel,
        zoom: ctrl.zoom_factor(),
        yaw: st.camera.yaw_off,
        pitch: st.camera.pitch_off,
        phase,
        scanning,
    };
    let rendered = render_holo_pane(
        r,
        462,
        sig,
        pal,
        u64::from(ctrl.view.index()),
        |_, _| {},
        |fb, p| {
            whodis_gpu::render_fb(fb, p, d, args);
        },
    );
    if !rendered {
        render_ascii(buf, r, d, ctrl.view, sel);
    }
    rendered
}

fn overlay_canvas_hud(
    buf: &mut Buffer,
    r: Rect,
    d: &WhodisDossier,
    view: WhodisView,
    sel: usize,
    sess: Option<&WhodisSession>,
) {
    if r.width < 32 || r.height < 10 {
        return;
    }
    match view {
        WhodisView::Citadel3D => overlay_citadel(buf, r, d, sel),
        WhodisView::DiagRadar => overlay_radar(buf, r, d),
        WhodisView::DnsStack => overlay_dns_stack(buf, r, d, sel),
        WhodisView::PivotGraph => overlay_pivots(buf, r, d, sel, sess),
    }
}

fn overlay_citadel(buf: &mut Buffer, r: Rect, d: &WhodisDossier, sel: usize) {
    let reg = if d.registration.registrar.is_empty() {
        d.registration.asn_name.as_str()
    } else {
        d.registration.registrar.as_str()
    };
    write(
        buf,
        Rect::new(r.x + 2, r.y + 1, r.width.saturating_sub(4), 1),
        &format!(
            "CORE: {}  |  {}",
            d.target.to_ascii_uppercase(),
            short_name(reg, 26)
        ),
        bold(MINT),
    );
    let dnssec = if d.registration.dnssec_signed {
        "SIGNED"
    } else {
        "UNSIGNED"
    };
    let exp = d
        .registration
        .days_to_expiry
        .map_or_else(|| "N/A".into(), |days| format!("{days}d"));
    write(
        buf,
        Rect::new(r.x + 2, r.y + 2, r.width.saturating_sub(4), 1),
        &format!(
            "DNSSEC: {dnssec}  EXP: {exp}  NS:{}  IP:{}  STACK:{}",
            d.registration.nameservers.len(),
            d.networks.len(),
            d.stack.len()
        ),
        fg(TEAL),
    );
    let active_lbl = citadel_entity_label(d, sel);
    let bot = Rect::new(
        r.x + 2,
        r.bottom().saturating_sub(2),
        r.width.saturating_sub(4),
        1,
    );
    write(buf, bot, &format!("LOCK: {active_lbl}"), bold(AMBER));
    if r.width >= 68 {
        right(
            buf,
            bot,
            "L3 TLS/STACK · L2 IP/ASN · L1 DNS/NS · L0 RDAP",
            fg(MUTED),
        );
    }
}

fn overlay_radar(buf: &mut Buffer, r: Rect, d: &WhodisDossier) {
    let cx = r.x as f32 + r.width as f32 * 0.30;
    let cy = r.y as f32 + r.height as f32 * 0.52;
    let rx = r.width as f32 * 0.25;
    let ry = r.height as f32 * 0.43;
    for (i, lbl) in AXIS_LABELS.iter().enumerate() {
        let a = -FRAC_PI_2 + i as f32 * TAU / 6.0;
        let pct = (d.scores.values[i] * 100.0).round() as u32;
        let text = format!("{lbl} {pct}%");
        let lx = (cx + a.cos() * rx - text.len() as f32 * 0.5).clamp(
            r.x as f32 + 1.0,
            (r.right() as f32 - text.len() as f32 - 1.0).max(r.x as f32),
        ) as u16;
        let ly = (cy + a.sin() * ry)
            .clamp(r.y as f32 + 1.0, (r.bottom() as f32 - 2.0).max(r.y as f32))
            as u16;
        let col = if pct >= 72 {
            MINT
        } else if pct >= 48 {
            AMBER
        } else {
            CORAL
        };
        write(
            buf,
            Rect::new(lx, ly, text.len() as u16, 1),
            &text,
            bold(col),
        );
    }
    let avg = (d.scores.values.iter().sum::<f32>() / 6.0 * 100.0).round() as u32;
    let ctr = format!("{avg}%");
    write(
        buf,
        Rect::new((cx - 1.5).max(r.x as f32) as u16, cy as u16, 4, 1),
        &ctr,
        bold(MINT),
    );
    overlay_radar_right(buf, r, d);
}

fn overlay_radar_right(buf: &mut Buffer, r: Rect, d: &WhodisDossier) {
    let x0 = r.x + ((r.width as f32) * 0.62) as u16;
    let rw = r.right().saturating_sub(x0 + 2);
    if rw < 16 {
        return;
    }
    write(
        buf,
        Rect::new(x0, r.y + 1, rw, 1),
        "DELEGATION TRACE",
        bold(TEAL),
    );
    let hops = d.delegation.len().clamp(1, 4);
    for (i, hop) in d.delegation.iter().take(4).enumerate() {
        let frac = 0.10 + (i as f32 + 0.16) * (0.37 / hops as f32);
        let y = (r.y + ((r.height as f32) * frac) as u16).min(r.bottom().saturating_sub(2));
        let z = if hop.zone.is_empty() { "." } else { &hop.zone };
        let line = format!(
            "{} -> {} {:.0}ms",
            short_name(z, 10),
            short_name(&hop.server, 16),
            hop.rtt_ms
        );
        write(buf, Rect::new(x0, y, rw, 1), &line, fg(MINT));
    }
    let hy = r.y + ((r.height as f32) * 0.51) as u16;
    write(
        buf,
        Rect::new(x0, hy, rw, 1),
        "HARDENING MATRIX",
        bold(TEAL),
    );
    overlay_hardening_labels(buf, r, d);
}

fn overlay_hardening_labels(buf: &mut Buffer, r: Rect, d: &WhodisDossier) {
    let flags = hardening_flags(d);
    for (i, (name, on)) in flags.iter().enumerate() {
        let col = (i % 3) as f32;
        let row_i = (i / 3) as f32;
        let fx = 0.61 + (col + 0.5) * (0.35 / 3.0);
        let fy = 0.56 + (row_i + 0.5) * (0.36 / 4.0);
        let cx = r.x + ((r.width as f32) * fx) as u16;
        let cy = r.y + ((r.height as f32) * fy) as u16;
        let lx = cx.saturating_sub((name.len() as u16) / 2);
        if cy < r.bottom().saturating_sub(1) && lx + 6 <= r.right() {
            write(
                buf,
                Rect::new(lx, cy, name.len() as u16, 1),
                name,
                if *on { bold(MINT) } else { fg(MUTED) },
            );
        }
    }
}

fn overlay_dns_stack(buf: &mut Buffer, r: Rect, d: &WhodisDossier, sel: usize) {
    write(
        buf,
        Rect::new(r.x + 2, r.y + 1, r.width.saturating_sub(4), 1),
        &format!("3D DNS TTL CATHEDRAL  ({} RECORDS)", d.dns_records.len()),
        bold(TEAL),
    );
    if let Some(rec) = d.dns_records.get(sel % d.dns_records.len().max(1)) {
        write(
            buf,
            Rect::new(r.x + 2, r.y + 2, r.width.saturating_sub(4), 1),
            &format!(
                "[{}] TTL={}s  {}",
                rec.rtype,
                rec.ttl,
                short_name(&rec.value, 46)
            ),
            bold(MINT),
        );
    }
    let mid_y = r.y + ((r.height as f32) * 0.57) as u16;
    let exp = d
        .registration
        .days_to_expiry
        .map_or_else(|| "N/A".into(), |v| format!("{v}d"));
    let tls_d = d
        .tls
        .days_left
        .map_or_else(|| "N/A".into(), |v| format!("{v}d"));
    write(
        buf,
        Rect::new(r.x + 2, mid_y, r.width / 2, 1),
        &format!("LIFESPAN CHRONO  |  OUTER REG:{exp}  INNER TLS:{tls_d}"),
        bold(TEAL),
    );
    let cx = r.x + ((r.width as f32) * 0.25) as u16;
    let cy = r.y + ((r.height as f32) * 0.78) as u16;
    write(
        buf,
        Rect::new(cx.saturating_sub(2), cy, 6, 1),
        &exp,
        bold(MINT),
    );
    let sx = r.x + ((r.width as f32) * 0.54) as u16;
    write(
        buf,
        Rect::new(sx, mid_y, r.right().saturating_sub(sx + 1), 1),
        &format!("TECH STACK STRATA ({} LAYERS)", d.stack.len()),
        bold(TEAL),
    );
    let layers = d.stack.len().clamp(1, 6);
    for (i, s) in d.stack.iter().take(6).enumerate() {
        let fy = 0.62 + (i as f32 + 0.45) * (0.32 / layers as f32);
        let y = r.y + ((r.height as f32) * fy) as u16;
        let lx = r.x + ((r.width as f32) * 0.56) as u16;
        if y < r.bottom().saturating_sub(1) && lx < r.right() {
            let lbl = format!(
                "{} {}  [{}]",
                short_name(&s.name, 16),
                s.version,
                s.confidence
            );
            write(
                buf,
                Rect::new(lx, y, r.right().saturating_sub(lx + 4), 1),
                &lbl,
                bold(MINT),
            );
        }
    }
}

fn overlay_pivots(
    buf: &mut Buffer,
    r: Rect,
    d: &WhodisDossier,
    sel: usize,
    sess: Option<&WhodisSession>,
) {
    write(
        buf,
        Rect::new(r.x + 2, r.y + 1, r.width.saturating_sub(4), 1),
        &format!("ORBITAL PIVOT GRAPH  |  NEXUS: {}", d.target),
        bold(TEAL),
    );
    if let Some(piv) = d.pivots.get(sel % d.pivots.len().max(1)) {
        write(
            buf,
            Rect::new(r.x + 2, r.y + 2, r.width.saturating_sub(4), 1),
            &format!(
                "[{}] {}  (press V to pivot)",
                piv.kind.tag(),
                short_name(&piv.value, 38)
            ),
            bold(AMBER),
        );
    }
    overlay_pivot_node_labels(buf, r, d, sel);
    if let Some(s) = sess
        && !s.breadcrumbs.is_empty()
    {
        let trail = s.breadcrumbs.join(" > ");
        write(
            buf,
            Rect::new(
                r.x + 2,
                r.bottom().saturating_sub(2),
                r.width.saturating_sub(4),
                1,
            ),
            &format!(
                "TRAIL: {}",
                short_name(&trail, r.width.saturating_sub(12) as usize)
            ),
            fg(MINT),
        );
    }
}

fn overlay_pivot_node_labels(buf: &mut Buffer, r: Rect, d: &WhodisDossier, sel: usize) {
    let total = d.pivots.len().min(16);
    let cx = r.x as f32 + r.width as f32 * 0.50;
    let cy = r.y as f32 + r.height as f32 * 0.50;
    let rx = r.width as f32 * 0.35;
    let ry = r.height as f32 * 0.35;
    for (i, piv) in d.pivots.iter().take(12).enumerate() {
        let a = -FRAC_PI_2 + (i as f32 / total.max(1) as f32) * TAU;
        let ring = match piv.kind {
            PivotKind::Nameserver | PivotKind::Mail => 0.56,
            PivotKind::Ip => 0.84,
            PivotKind::Asn | PivotKind::San | PivotKind::Related => 1.0,
        };
        let nx = cx + a.cos() * rx * ring;
        let ny = cy + a.sin() * ry * ring;
        let tag = format!("{} {}", piv.kind.tag(), short_name(&piv.value, 14));
        let lx = if a.cos() >= 0.0 {
            nx + 2.0
        } else {
            nx - tag.len() as f32 - 2.0
        };
        let px = lx.clamp(
            r.x as f32 + 1.0,
            (r.right() as f32 - tag.len() as f32 - 1.0).max(r.x as f32),
        ) as u16;
        let py = ny
            .round()
            .clamp(r.y as f32 + 3.0, (r.bottom() as f32 - 3.0).max(r.y as f32))
            as u16;
        let style = if i == sel { bold(AMBER) } else { fg(TEAL) };
        write(buf, Rect::new(px, py, tag.len() as u16, 1), &tag, style);
    }
}

fn draw_rail(
    buf: &mut Buffer,
    rail: Rect,
    d: &WhodisDossier,
    ctrl: WhodisCtrl,
    sel: usize,
    sess: Option<&WhodisSession>,
) {
    theme::fill(buf, rail, BASE);
    for y in rail.y..rail.bottom() {
        write(buf, Rect::new(rail.x, y, 1, 1), "│", fg(MUTED));
    }
    let inner = Rect::new(
        rail.x + 2,
        rail.y,
        rail.width.saturating_sub(3),
        rail.height,
    );
    if inner.width < 12 || inner.height < 6 {
        return;
    }
    draw_rail_vitals(buf, inner, d);
    let list_y = inner.y + 4;
    let list_h = inner.bottom().saturating_sub(list_y + 4);
    match ctrl.view {
        WhodisView::Citadel3D => draw_rail_entities(buf, inner, list_y, list_h, d, sel),
        WhodisView::DiagRadar => draw_rail_findings(buf, inner, list_y, list_h, d, sel),
        WhodisView::DnsStack => draw_rail_dns(buf, inner, list_y, list_h, d, sel),
        WhodisView::PivotGraph => draw_rail_pivots(buf, inner, list_y, list_h, d, sel, sess),
    }
}

fn draw_rail_vitals(buf: &mut Buffer, inner: Rect, d: &WhodisDossier) {
    write(
        buf,
        Rect::new(inner.x, inner.y, inner.width, 1),
        &format!("DOSSIER // {}", short_name(&d.target, 18)),
        bold(TEAL),
    );
    let reg = if !d.registration.registrar.is_empty() {
        d.registration.registrar.as_str()
    } else {
        d.registration.asn_name.as_str()
    };
    write(
        buf,
        Rect::new(inner.x, inner.y + 1, inner.width, 1),
        &format!("REG: {}", short_name(reg, 24)),
        fg(MINT),
    );
    let exp = d.registration.days_to_expiry.map_or_else(
        || d.registration.created.clone(),
        |v| format!("EXP {v}d ({})", d.registration.expires),
    );
    write(
        buf,
        Rect::new(inner.x, inner.y + 2, inner.width, 1),
        &short_name(&exp, 28),
        fg(MUTED),
    );
}

fn draw_rail_entities(
    buf: &mut Buffer,
    inner: Rect,
    y0: u16,
    max_h: u16,
    d: &WhodisDossier,
    sel: usize,
) {
    write(
        buf,
        Rect::new(inner.x, y0, inner.width, 1),
        "ORBITAL ENTITIES",
        bold(TEAL),
    );
    let total = citadel_entity_count(d);
    let rows = (max_h.saturating_sub(1) / 2) as usize;
    for i in 0..total.min(rows) {
        let ry = y0 + 1 + i as u16 * 2;
        let lbl = citadel_entity_label(d, i);
        let style = if i == sel {
            theme::selected()
        } else {
            fg(MINT)
        };
        write(
            buf,
            Rect::new(inner.x, ry, inner.width, 1),
            &short_name(&lbl, 29),
            style,
        );
    }
    draw_rail_footer(
        buf,
        inner,
        &format!("TLS: {} {}", d.tls.version, short_name(&d.tls.issuer, 14)),
        "W/S Select  F Target",
    );
}

fn draw_rail_findings(
    buf: &mut Buffer,
    inner: Rect,
    y0: u16,
    max_h: u16,
    d: &WhodisDossier,
    sel: usize,
) {
    write(
        buf,
        Rect::new(inner.x, y0, inner.width, 1),
        "DIAGNOSTIC FINDINGS",
        bold(TEAL),
    );
    let rows = (max_h.saturating_sub(1) / 2) as usize;
    for (i, f) in d.findings.iter().take(rows).enumerate() {
        let ry = y0 + 1 + i as u16 * 2;
        let col = sev_color(f.severity);
        let style = if i == sel {
            theme::selected()
        } else {
            bold(col)
        };
        let line = format!("[{}] {}", f.severity.tag(), short_name(&f.title, 22));
        write(buf, Rect::new(inner.x, ry, inner.width, 1), &line, style);
        write(
            buf,
            Rect::new(inner.x, ry + 1, inner.width, 1),
            &short_name(&f.summary, 29),
            fg(MUTED),
        );
    }
    let detail = d
        .findings
        .get(sel)
        .map_or("No findings", |f| f.summary.as_str());
    draw_rail_footer(buf, inner, detail, "W/S Finding  F Target");
}

fn draw_rail_dns(
    buf: &mut Buffer,
    inner: Rect,
    y0: u16,
    max_h: u16,
    d: &WhodisDossier,
    sel: usize,
) {
    write(
        buf,
        Rect::new(inner.x, y0, inner.width, 1),
        "DNS INVENTORY",
        bold(TEAL),
    );
    let rows = (max_h.saturating_sub(1) / 2) as usize;
    for (i, rec) in d.dns_records.iter().take(rows).enumerate() {
        let ry = y0 + 1 + i as u16 * 2;
        let style = if i == sel {
            theme::selected()
        } else {
            fg(MINT)
        };
        let line = format!(
            "{:<5} {:>5}s {}",
            rec.rtype,
            rec.ttl,
            short_name(&rec.value, 16)
        );
        write(buf, Rect::new(inner.x, ry, inner.width, 1), &line, style);
    }
    let val = d
        .dns_records
        .get(sel)
        .map_or("No DNS records", |r| r.value.as_str());
    draw_rail_footer(buf, inner, val, "DRAG 3D  W/S Record");
}

fn draw_rail_pivots(
    buf: &mut Buffer,
    inner: Rect,
    y0: u16,
    max_h: u16,
    d: &WhodisDossier,
    sel: usize,
    sess: Option<&WhodisSession>,
) {
    write(
        buf,
        Rect::new(inner.x, y0, inner.width, 1),
        "PIVOT TARGETS [V]",
        bold(TEAL),
    );
    let rows = (max_h.saturating_sub(1) / 2) as usize;
    for (i, piv) in d.pivots.iter().take(rows).enumerate() {
        let ry = y0 + 1 + i as u16 * 2;
        let style = if i == sel {
            theme::selected()
        } else {
            fg(MINT)
        };
        let line = format!("[{:>3}] {}", piv.kind.tag(), short_name(&piv.value, 22));
        write(buf, Rect::new(inner.x, ry, inner.width, 1), &line, style);
        write(
            buf,
            Rect::new(inner.x, ry + 1, inner.width, 1),
            &short_name(&piv.detail, 28),
            fg(MUTED),
        );
    }
    let diff_txt = sess
        .and_then(|s| s.last_diff.as_ref())
        .and_then(|df| df.deltas.first())
        .map(String::as_str)
        .unwrap_or("Press V to pivot target");
    draw_rail_footer(buf, inner, diff_txt, "V Pivot  F New Target");
}

fn draw_rail_footer(buf: &mut Buffer, inner: Rect, detail: &str, hint: &str) {
    let fy = inner.bottom().saturating_sub(3);
    write(
        buf,
        Rect::new(inner.x, fy, inner.width, 1),
        &short_name(detail, 29),
        fg(AMBER),
    );
    write(
        buf,
        Rect::new(inner.x, fy + 1, inner.width, 1),
        hint,
        fg(TEAL),
    );
}

fn citadel_entity_count(d: &WhodisDossier) -> usize {
    (d.registration.nameservers.len().min(6) + d.networks.len().min(6) + d.stack.len().min(6))
        .max(1)
}

fn citadel_entity_label(d: &WhodisDossier, idx: usize) -> String {
    let ns_n = d.registration.nameservers.len().min(6);
    if idx < ns_n {
        return format!("NS  {}", d.registration.nameservers[idx]);
    }
    let net_i = idx - ns_n;
    let net_n = d.networks.len().min(6);
    if net_i < net_n {
        let n = &d.networks[net_i];
        return format!("IP  {} {}", n.address, n.asn);
    }
    let st_i = net_i - net_n;
    if let Some(s) = d.stack.get(st_i) {
        return format!("STK {} {}", s.name, s.version);
    }
    d.target.clone()
}

fn sev_color(s: FindingSev) -> Color {
    match s {
        FindingSev::Pass => MINT,
        FindingSev::Info => TEAL,
        FindingSev::Warn => AMBER,
        FindingSev::Error => CORAL,
    }
}

fn render_ascii(buf: &mut Buffer, r: Rect, d: &WhodisDossier, view: WhodisView, sel: usize) {
    theme::fill(buf, r, BASE);
    write(
        buf,
        row(r, 0),
        &format!(
            " WHODIS {} // {} ({})",
            view.label().trim(),
            d.target,
            d.origin.badge()
        ),
        bold(MINT),
    );
    for (i, f) in d
        .findings
        .iter()
        .take(r.height.saturating_sub(3) as usize)
        .enumerate()
    {
        let style = if i == sel {
            theme::selected()
        } else {
            fg(sev_color(f.severity))
        };
        write(
            buf,
            row(r, 2 + i as u16),
            &format!(
                " [{}] {:<20} {}",
                f.severity.tag(),
                short_name(&f.title, 20),
                short_name(&f.summary, 36)
            ),
            style,
        );
    }
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<WhodisClick> {
    if row_y == r.y {
        return pick_header_click(r, col);
    }
    if row_y == r.y + 1 && col >= r.x + r.width.saturating_sub(20) {
        return Some(WhodisClick::ToggleTour);
    }
    let (_, rail) = split_body(r);
    let rail = rail?;
    if col >= rail.x && col < rail.right() && row_y >= rail.y + 5 {
        return Some(WhodisClick::Item(usize::from((row_y - (rail.y + 5)) / 2)));
    }
    None
}

fn pick_header_click(r: Rect, col: u16) -> Option<WhodisClick> {
    let mut x = r.x + 22;
    for view in WhodisView::ALL {
        let w = view.label().len() as u16;
        if col >= x && col < x + w {
            return Some(WhodisClick::View(view));
        }
        x += w + 1;
    }
    (col > x && col < x + 11).then_some(WhodisClick::OpenSearch)
}

/// Structured lines for the Cybercenter Inspector modal (`X`).
pub(crate) fn inspector_lines(d: &WhodisDossier) -> Vec<String> {
    let mut lines = vec![
        format!(
            "TARGET: {}  [{}]  ENGINE: {} ({}ms)",
            d.target,
            d.kind.badge(),
            d.origin.badge(),
            d.elapsed_ms
        ),
        format!("SUMMARY: {}", d.summary),
        format!(
            "REGISTRATION: {} via {}  |  REGISTRAR: {}  |  DNSSEC: {}",
            d.registration.protocol,
            d.registration.authority,
            d.registration.registrar,
            if d.registration.dnssec_signed {
                "SIGNED"
            } else {
                "UNSIGNED"
            }
        ),
        format!(
            "DATES: created={}  updated={}  expires={}  (days_left={:?})",
            d.registration.created,
            d.registration.updated,
            d.registration.expires,
            d.registration.days_to_expiry
        ),
        format!(
            "TLS/WEB: {} {}  status={}  issuer={}  cert_days={:?}",
            d.tls.version, d.web.http_version, d.web.status, d.tls.issuer, d.tls.days_left
        ),
        format!(
            "MAIL: SPF={} ({})  DMARC={} ({})  STARTTLS={}",
            d.mail.spf_present,
            d.mail.spf_policy,
            d.mail.dmarc_present,
            d.mail.dmarc_policy,
            d.mail.starttls
        ),
    ];
    for f in d.findings.iter().take(10) {
        lines.push(format!("[{}] {}: {}", f.severity.tag(), f.title, f.summary));
    }
    lines
}
