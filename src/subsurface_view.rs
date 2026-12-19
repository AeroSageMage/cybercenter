//! HOLOCORE v3 Planetary Subsurface Lab (Mars Perseverance RIMFAX + Apollo Lunar HFE):
//! Dual-world planetary subsurface observatory (`F` toggles Mars RIMFAX Sol 909 GPR vs
//! Apollo 15/17 1973 Lunar Heat Flow Experiment) featuring a drag-orbit 3D Extruded
//! Subsurface Trench / Lunar Borehole Diorama, Radargram/Thermal Wave bench, and Profile Lab.

use crate::{
    apollo_hfe_data::{self, DAYS, DEPTH_CM},
    holo::{
        self,
        cache::{self, BackdropKey},
        color_rgb,
        fb::PixelFb,
        kitty,
        stage25d::{self, OrthoCam25},
    },
    palette::Palette,
    rimfax_browse_data::{self, H as RF_H, Mode as RfMode, W as RF_W},
    scenes::SceneState,
    theme::{self, AMBER, BAR, CORAL, MINT, MUTED, TEAL, bold, fg, right, row, write},
    tracking::{SubsurfaceCtrl, SubsurfaceMode, SubsurfaceView},
};
use ratatui::{buffer::Buffer, layout::Rect};

const RAIL_W: u16 = 34;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SubsurfaceClick {
    View(SubsurfaceView),
    ToggleMission,
    ToggleLayer,
    ToggleTour,
}

fn ctrl(st: &SceneState) -> SubsurfaceCtrl {
    st.tracking.map(|t| t.subsurface).unwrap_or_default()
}

fn pill_style(active: bool) -> ratatui::style::Style {
    if active {
        theme::selected()
    } else {
        fg(MUTED).bg(BAR)
    }
}

fn heat_rgb(pal: Palette, norm: f32) -> [u8; 3] {
    let idx = ((norm.clamp(0.0, 1.0) * 6.0).round() as usize).min(6);
    color_rgb(pal.heat[idx])
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let c = ctrl(st);
    draw_header(buf, r, c);
    draw_subbar(buf, r, st.tick, c);
    if r.height < 8 || r.width < 24 {
        return;
    }
    draw_body(buf, r, st, c);
}

fn draw_header(buf: &mut Buffer, r: Rect, c: SubsurfaceCtrl) {
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    let title = match c.mission {
        SubsurfaceMode::MarsRimfax => " MARS 2020 / RIMFAX SUBSURFACE",
        SubsurfaceMode::ApolloHfe => " APOLLO HFE / LUNAR BOREHOLE",
    };
    write(buf, head, title, bold(TEAL));
    if r.width >= 82 {
        let x0 = head.x + 32;
        write(
            buf,
            Rect::new(x0, head.y, 17, 1),
            " 3D CORE TRENCH ",
            pill_style(c.view == SubsurfaceView::Core3D),
        );
        write(
            buf,
            Rect::new(x0 + 18, head.y, 15, 1),
            " CURTAIN / WAVE ",
            pill_style(c.view == SubsurfaceView::Curtain),
        );
        write(
            buf,
            Rect::new(x0 + 34, head.y, 13, 1),
            " PROFILE LAB ",
            pill_style(c.view == SubsurfaceView::ProfileLab),
        );
    }
    if r.width >= 104 {
        let badge = match c.mission {
            SubsurfaceMode::MarsRimfax => " [PDS] SOL 909 JEZERO ",
            SubsurfaceMode::ApolloHfe => " [PDS] APOLLO 15/17 1973 ",
        };
        right(buf, head, badge, bold(MINT));
    }
}

fn draw_subbar(buf: &mut Buffer, r: Rect, tick: u64, c: SubsurfaceCtrl) {
    if r.height < 3 {
        return;
    }
    let line = match c.mission {
        SubsurfaceMode::MarsRimfax => {
            let x = c.resolved_step(RF_W, tick);
            let (dist_m, ns) = rimfax_browse_data::at(x, RF_H / 2);
            let mode_s = if c.texture_layer { "TEXTURE" } else { "TONE" };
            format!(
                " JEZERO TRAVERSE {:.1} m / 150 m | MID DELAY {:.0} ns | BROWSE LAYER {mode_s} | DISPLAY SPACE",
                dist_m, ns
            )
        }
        SubsurfaceMode::ApolloHfe => {
            let d = c.resolved_step(DAYS, tick);
            let day = apollo_hfe_data::daily()[d];
            format!(
                " {} | A15 {:.2}-{:.2}K (35-139cm) | A17 {:.2}-{:.2}K (130-233cm)",
                day.date, day.kelvin[0][0], day.kelvin[0][3], day.kelvin[1][0], day.kelvin[1][3]
            )
        }
    };
    write(buf, row(r, 1), &line, bold(MINT));
    if r.width >= 96 {
        let lock = if c.tour_disabled || c.pinned_step.is_some() {
            "LOCK"
        } else {
            "SCAN"
        };
        right(
            buf,
            row(r, 1),
            &format!(" [F] SWAP WORLD / {lock} "),
            fg(TEAL),
        );
    }
}

fn draw_body(buf: &mut Buffer, r: Rect, st: &SceneState, c: SubsurfaceCtrl) {
    let body = Rect::new(r.x, r.y + 2, r.width, r.height - 2);
    let show_rail = body.width >= 76;
    let main_w = if show_rail {
        body.width.saturating_sub(RAIL_W)
    } else {
        body.width
    };
    let main_r = Rect::new(body.x, body.y, main_w, body.height);
    if st.ascii || st.reduced_color {
        render_ascii(buf, main_r, st.tick, c);
    } else {
        render_visual(buf, main_r, st, c);
    }
    if show_rail {
        draw_rail(
            buf,
            Rect::new(body.x + main_w, body.y, RAIL_W, body.height),
            st.tick,
            c,
        );
    }
}

fn render_visual(buf: &mut Buffer, area: Rect, st: &SceneState, c: SubsurfaceCtrl) {
    let pal = theme::pal();
    let step = match c.mission {
        SubsurfaceMode::MarsRimfax => c.resolved_step(RF_W, st.tick),
        SubsurfaceMode::ApolloHfe => c.resolved_step(DAYS, st.tick),
    };
    let sig = holo::sig_hash(&[
        0x5355_4253_5552,
        c.view as u64,
        c.mission as u64,
        u64::from(c.texture_layer),
        step as u64,
        u64::from(st.camera.yaw_off.to_bits()),
        u64::from(st.camera.pitch_off.to_bits()),
        stage25d::anim_step(st.tick, 60),
        u64::from(holo::palette_hash(pal)),
    ]);
    if kitty::render_panel(area, sig, |fb| draw_scene_fb(fb, st, step, c, pal)) {
        holo::register_rect(area);
        overlay_labels(buf, area, c);
        return;
    }
    render_ascii(buf, area, st.tick, c);
}

fn draw_scene_fb(fb: &mut PixelFb, st: &SceneState, step: usize, c: SubsurfaceCtrl, pal: Palette) {
    match (c.mission, c.view) {
        (SubsurfaceMode::MarsRimfax, SubsurfaceView::Core3D) => {
            draw_rimfax_3d_trench(fb, st, step, c.texture_layer, pal)
        }
        (SubsurfaceMode::MarsRimfax, SubsurfaceView::Curtain) => {
            draw_rimfax_curtain(fb, step, c.texture_layer, pal)
        }
        (SubsurfaceMode::MarsRimfax, SubsurfaceView::ProfileLab) => {
            draw_rimfax_profile(fb, step, c.texture_layer, pal)
        }
        (SubsurfaceMode::ApolloHfe, SubsurfaceView::Core3D) => {
            draw_apollo_3d_borehole(fb, st, step, pal)
        }
        (SubsurfaceMode::ApolloHfe, SubsurfaceView::Curtain) => draw_apollo_waves(fb, step, pal),
        (SubsurfaceMode::ApolloHfe, SubsurfaceView::ProfileLab) => {
            draw_apollo_gradient(fb, step, pal)
        }
    }
    stage25d::draw_chamber_frame(fb, color_rgb(pal.edge), color_rgb(pal.primary));
}

fn draw_rimfax_3d_trench(fb: &mut PixelFb, st: &SceneState, step: usize, tex: bool, pal: Palette) {
    let cx = fb.w as f32 * 0.50;
    let cy = fb.h as f32 * 0.54;
    let scale = (fb.w.min(fb.h) as f32 * 0.42).max(28.0);
    let yaw = st.camera.yaw_off - 0.34;
    let pitch = (st.camera.pitch_off + 0.30).clamp(0.08, 0.85);
    let cam = OrthoCam25::new(yaw, pitch, cx, cy, scale, 5.2);
    draw_trench_box(fb, &cam, pal);
    let mode = if tex { RfMode::Texture } else { RfMode::Tone };
    let cols = 140usize;
    let rows = 76usize;
    let cell_w = ((fb.w as f32 / cols as f32) * 0.72).ceil() as usize;
    let cell_h = ((fb.h as f32 / rows as f32) * 0.65).ceil() as usize;
    for r in 0..rows {
        let y = 0.48 - (r as f32 / (rows - 1) as f32) * 0.98;
        let ry = r * (RF_H - 1) / (rows - 1);
        for c in 0..cols {
            let x = -1.30 + (c as f32 / (cols - 1) as f32) * 2.60;
            let rx = c * (RF_W - 1) / (cols - 1);
            let norm = f32::from(rimfax_browse_data::level(rx, ry, mode)) / 15.0;
            let (pt, _, _) = cam.project((x, y, 0.36));
            let rgb = heat_rgb(pal, norm);
            fb.fill_rect_over(
                pt.0.max(0.0) as usize,
                pt.1.max(0.0) as usize,
                cell_w.max(3),
                cell_h.max(3),
                rgb,
                0.28 + norm * 0.70,
            );
        }
    }
    draw_rover_marker(fb, &cam, step, st.tick, pal);
}

fn draw_trench_box(fb: &mut PixelFb, cam: &OrthoCam25, pal: Palette) {
    let edge = color_rgb(pal.secondary);
    let grid = color_rgb(pal.grid);
    let fill = color_rgb(pal.fill_a);
    // Y-up cutaway stratigraphic slab: x in [-1.30, 1.30], y in [-0.50, 0.48], z in [-0.36, 0.36]
    let corners = [
        (-1.30, 0.48, 0.36),
        (1.30, 0.48, 0.36),
        (1.30, 0.48, -0.36),
        (-1.30, 0.48, -0.36),
        (-1.30, -0.50, 0.36),
        (1.30, -0.50, 0.36),
        (1.30, -0.50, -0.36),
        (-1.30, -0.50, -0.36),
    ];
    let p: Vec<_> = corners.iter().map(|&v| cam.project(v).0).collect();
    fb.fill_quad_over([p[0], p[1], p[2], p[3]], fill, 0.35);
    fb.fill_quad_over([p[1], p[2], p[6], p[5]], fill, 0.22);
    for &(a, b) in &[
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ] {
        fb.line_aa(p[a], p[b], edge, 1.0, 1.8, 0.85, true);
    }
    for i in 1..8 {
        let x = -1.30 + (i as f32 / 8.0) * 2.60;
        let a = cam.project((x, 0.48, 0.36)).0;
        let b = cam.project((x, 0.48, -0.36)).0;
        fb.line_aa(a, b, grid, 0.65, 0.0, 0.55, false);
    }
    for j in 1..4 {
        let y = 0.48 - (j as f32 / 4.0) * 0.98;
        let a = cam.project((1.30, y, 0.36)).0;
        let b = cam.project((1.30, y, -0.36)).0;
        fb.line_aa(a, b, grid, 0.6, 0.0, 0.48, false);
    }
}

fn draw_rover_marker(fb: &mut PixelFb, cam: &OrthoCam25, step: usize, tick: u64, pal: Palette) {
    let rx = -1.30 + (step as f32 / (RF_W - 1) as f32) * 2.60;
    let top = cam.project((rx, 0.60, 0.36)).0;
    let surf = cam.project((rx, 0.48, 0.36)).0;
    let bot = cam.project((rx, -0.50, 0.36)).0;
    let warn = color_rgb(pal.warn);
    let bright = color_rgb(pal.text);
    fb.line_aa(surf, bot, warn, 1.1, 3.2, 0.96, true);
    let cone_l = cam.project(((rx - 0.18).max(-1.30), -0.46, 0.36)).0;
    let cone_r = cam.project(((rx + 0.18).min(1.30), -0.46, 0.36)).0;
    let pulse = 0.42 + 0.45 * ((tick % 40) as f32 / 40.0);
    fb.line_aa(surf, cone_l, warn, 0.85, 2.0, pulse, true);
    fb.line_aa(surf, cone_r, warn, 0.85, 2.0, pulse, true);
    fb.dot_glow(top.0, top.1, bright, 4.5, 9.5, 0.98, true);
    fb.line_aa(
        (top.0 - 14.0, top.1 + 4.0),
        (top.0 + 14.0, top.1 + 4.0),
        warn,
        1.4,
        2.5,
        0.96,
        true,
    );
}

fn draw_rimfax_curtain(fb: &mut PixelFb, step: usize, tex: bool, pal: Palette) {
    let params = if tex { 12 } else { 11 };
    let key = BackdropKey {
        tag: 435,
        w: fb.w as u16,
        h: fb.h as u16,
        pal_hash: holo::palette_hash(pal),
        params,
    };
    cache::get_or_render(fb, key, false, |dst| paint_rimfax_backdrop(dst, tex, pal));
    let (ml, mr, mt, mb) = (22usize, 66usize, 24usize, 26usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    let cx = ml as f32 + (step as f32 / (RF_W - 1) as f32) * pw as f32;
    fb.line_aa(
        (cx, mt as f32),
        (cx, (mt + ph) as f32),
        color_rgb(pal.warn),
        1.0,
        3.0,
        0.95,
        true,
    );
    let mode = if tex { RfMode::Texture } else { RfMode::Tone };
    let ax = (ml + pw + 10) as f32;
    let mut prev: Option<(f32, f32)> = None;
    for py in 0..ph {
        let ry = py * (RF_H - 1) / ph.max(1);
        let norm = f32::from(rimfax_browse_data::level(step, ry, mode)) / 15.0;
        let pt = (ax + norm * 44.0, (mt + py) as f32);
        if let Some(p) = prev {
            fb.line_aa(p, pt, color_rgb(pal.primary), 0.9, 1.4, 0.9, true);
        }
        prev = Some(pt);
    }
}

fn paint_rimfax_backdrop(fb: &mut PixelFb, tex: bool, pal: Palette) {
    fb.fill_bg(color_rgb(pal.panel));
    let mode = if tex { RfMode::Texture } else { RfMode::Tone };
    let (ml, mr, mt, mb) = (22usize, 66usize, 24usize, 26usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    for py in 0..ph {
        let ry = py * (RF_H - 1) / ph.max(1);
        for px in 0..pw {
            let rx = px * (RF_W - 1) / pw.max(1);
            let norm = f32::from(rimfax_browse_data::level(rx, ry, mode)) / 15.0;
            fb.blend_over(ml + px, mt + py, heat_rgb(pal, norm), 0.22 + norm * 0.78);
        }
    }
}

fn draw_rimfax_profile(fb: &mut PixelFb, step: usize, tex: bool, pal: Palette) {
    fb.fill_bg(color_rgb(pal.panel));
    let mode = if tex { RfMode::Texture } else { RfMode::Tone };
    let (ml, mr, mt, mb) = (22usize, 22usize, 24usize, 26usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    let pri = color_rgb(pal.primary);
    let mut prev: Option<(f32, f32)> = None;
    for px in 0..pw {
        let rx = px * (RF_W - 1) / pw.max(1);
        let sum: u32 = (0..RF_H)
            .step_by(4)
            .map(|ry| u32::from(rimfax_browse_data::level(rx, ry, mode)))
            .sum();
        let mean = (sum as f32 / (RF_H / 4) as f32) / 15.0;
        let pt = ((ml + px) as f32, (mt + ph) as f32 - mean * ph as f32);
        if let Some(p) = prev {
            fb.line_aa(p, pt, pri, 0.9, 1.4, 0.9, true);
        }
        prev = Some(pt);
    }
    let cx = ml as f32 + (step as f32 / (RF_W - 1) as f32) * pw as f32;
    fb.line_aa(
        (cx, mt as f32),
        (cx, (mt + ph) as f32),
        color_rgb(pal.warn),
        1.0,
        3.0,
        0.95,
        true,
    );
}

fn draw_apollo_3d_borehole(fb: &mut PixelFb, st: &SceneState, day_idx: usize, pal: Palette) {
    let cx = fb.w as f32 * 0.50;
    let cy = fb.h as f32 * 0.54;
    let scale = (fb.w.min(fb.h) as f32 * 0.42).max(28.0);
    let yaw = st.camera.yaw_off - 0.30 + (st.tick as f32) * 0.004;
    let pitch = (st.camera.pitch_off + 0.28).clamp(0.08, 0.85);
    let cam = OrthoCam25::new(yaw, pitch, cx, cy, scale, 5.2);
    draw_trench_box(fb, &cam, pal);
    let day = apollo_hfe_data::daily()[day_idx % DAYS];
    let shaft_xs = [-0.58f32, 0.58f32];
    for (site, &sx) in shaft_xs.iter().enumerate() {
        let top = cam.project((sx, 0.48, 0.0)).0;
        let bot = cam.project((sx, -0.48, 0.0)).0;
        fb.line_aa(top, bot, color_rgb(pal.text), 1.4, 2.8, 0.95, true);
        fb.ring_aa(
            top.0,
            top.1,
            10.0,
            color_rgb(pal.secondary),
            1.0,
            2.0,
            0.85,
            true,
        );
        for (i, &cm) in DEPTH_CM[site].iter().enumerate() {
            let y = 0.48 - (f32::from(cm) / 245.0) * 0.94;
            let pt = cam.project((sx, y, 0.0)).0;
            let k = day.kelvin[site][i] as f32;
            let norm = ((k - 250.0) / 8.0).clamp(0.0, 1.0);
            let rgb = heat_rgb(pal, norm);
            fb.dot_glow(pt.0, pt.1, rgb, 6.0, 14.0, 0.98, true);
            fb.ring_aa(pt.0, pt.1, 14.0 + norm * 6.0, rgb, 1.0, 2.5, 0.80, true);
        }
    }
}

fn draw_apollo_waves(fb: &mut PixelFb, day_idx: usize, pal: Palette) {
    fb.fill_bg(color_rgb(pal.panel));
    let (ml, mr, mt, mb) = (22usize, 22usize, 24usize, 26usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    let rows = apollo_hfe_data::daily();
    for site in 0..2 {
        for s in 0..4 {
            let rgb = heat_rgb(pal, (site * 4 + s) as f32 / 7.0);
            let mut prev: Option<(f32, f32)> = None;
            for (d, row) in rows.iter().enumerate() {
                let x = ml as f32 + (d as f32 / (DAYS - 1) as f32) * pw as f32;
                let norm = ((row.kelvin[site][s] as f32 - 250.5) / 7.0).clamp(0.0, 1.0);
                let y = (mt + ph) as f32 - norm * ph as f32;
                if let Some(p) = prev {
                    fb.line_aa(p, (x, y), rgb, 0.9, 1.2, 0.85, true);
                }
                prev = Some((x, y));
            }
        }
    }
    let cx = ml as f32 + (day_idx as f32 / (DAYS - 1) as f32) * pw as f32;
    fb.line_aa(
        (cx, mt as f32),
        (cx, (mt + ph) as f32),
        color_rgb(pal.warn),
        1.0,
        3.0,
        0.95,
        true,
    );
}

fn draw_apollo_gradient(fb: &mut PixelFb, day_idx: usize, pal: Palette) {
    fb.fill_bg(color_rgb(pal.panel));
    let (ml, mr, mt, mb) = (28usize, 24usize, 24usize, 26usize);
    let pw = fb.w.saturating_sub(ml + mr).max(16);
    let ph = fb.h.saturating_sub(mt + mb).max(16);
    let day = apollo_hfe_data::daily()[day_idx % DAYS];
    let cols = [color_rgb(pal.primary), color_rgb(pal.warn)];
    for site in 0..2 {
        let mut prev: Option<(f32, f32)> = None;
        for (i, &cm) in DEPTH_CM[site].iter().enumerate() {
            let norm = ((day.kelvin[site][i] as f32 - 250.5) / 7.0).clamp(0.0, 1.0);
            let x = ml as f32 + norm * pw as f32;
            let y = mt as f32 + (f32::from(cm) / 250.0) * ph as f32;
            if let Some(p) = prev {
                fb.line_aa(p, (x, y), cols[site], 1.1, 2.0, 0.92, true);
            }
            fb.dot_glow(x, y, cols[site], 4.2, 8.0, 0.96, true);
            prev = Some((x, y));
        }
    }
}

fn overlay_labels(buf: &mut Buffer, area: Rect, c: SubsurfaceCtrl) {
    if area.height < 5 || area.width < 24 {
        return;
    }
    let tag = match (c.mission, c.view) {
        (SubsurfaceMode::MarsRimfax, SubsurfaceView::Core3D) => {
            " 3D JEZERO GPR TRENCH | PERSEVERANCE SOL 909 | DRAG ORBIT "
        }
        (SubsurfaceMode::MarsRimfax, SubsurfaceView::Curtain) => {
            " RIMFAX RADARGRAM (0-150m x 10-290ns) + LIVE A-SCAN "
        }
        (SubsurfaceMode::MarsRimfax, SubsurfaceView::ProfileLab) => {
            " LATERAL GPR DISPLAY ENERGY ACROSS 150m TRAVERSE "
        }
        (SubsurfaceMode::ApolloHfe, SubsurfaceView::Core3D) => {
            " 3D LUNAR BOREHOLE DIORAMA | APOLLO 15 (L) & 17 (R) "
        }
        (SubsurfaceMode::ApolloHfe, SubsurfaceView::Curtain) => {
            " 60-DAY LUNAR SUBSURFACE THERMAL WAVES (1973-04..05) "
        }
        (SubsurfaceMode::ApolloHfe, SubsurfaceView::ProfileLab) => {
            " GEOTHERMAL DEPTH GRADIENT (KELVIN vs 35..233 cm) "
        }
    };
    write(buf, row(area, 0), tag, fg(TEAL));
    write(
        buf,
        row(area, area.height - 1),
        " A/D Views  W/S Scrub  F Swap Mars/Apollo  V Layer  T Lock ",
        fg(MUTED),
    );
}

fn render_ascii(buf: &mut Buffer, area: Rect, tick: u64, c: SubsurfaceCtrl) {
    overlay_labels(buf, area, c);
    let step = match c.mission {
        SubsurfaceMode::MarsRimfax => c.resolved_step(RF_W, tick),
        SubsurfaceMode::ApolloHfe => c.resolved_step(DAYS, tick),
    };
    if c.mission == SubsurfaceMode::ApolloHfe {
        let day = apollo_hfe_data::daily()[step % DAYS];
        write(
            buf,
            row(area, 2),
            &format!(" DATE: {}", day.date),
            bold(MINT),
        );
        for (site, depths) in DEPTH_CM.iter().enumerate() {
            let name = if site == 0 { "A15" } else { "A17" };
            for (i, &cm) in depths.iter().enumerate() {
                let l = format!(" {name} {cm:3}cm : {:.2} K", day.kelvin[site][i]);
                write(buf, row(area, 3 + (site * 4 + i) as u16), &l, fg(AMBER));
            }
        }
        return;
    }
    let rows = area.height.saturating_sub(3) as usize;
    for ry in 0..rows {
        let y = ry * (RF_H - 1) / rows.max(1);
        let lv = rimfax_browse_data::level(step, y, RfMode::Tone);
        let line = format!(
            "{:3}ns |{}",
            10 + (y * 280 / RF_H),
            "#".repeat(usize::from(lv) * 2)
        );
        write(buf, row(area, 1 + ry as u16), &line, fg(MINT));
    }
}

fn draw_rail(buf: &mut Buffer, rail: Rect, tick: u64, c: SubsurfaceCtrl) {
    write(buf, row(rail, 0), " SUBSURFACE TELEMETRY", bold(TEAL));
    let m_txt = match c.mission {
        SubsurfaceMode::MarsRimfax => " [F] MARS RIMFAX (ACTIVE)",
        SubsurfaceMode::ApolloHfe => " [F] APOLLO HFE (ACTIVE)",
    };
    write(buf, row(rail, 1), m_txt, bold(MINT));
    if c.mission == SubsurfaceMode::MarsRimfax {
        let x = c.resolved_step(RF_W, tick);
        let (dist, _) = rimfax_browse_data::at(x, 0);
        write(
            buf,
            row(rail, 3),
            &format!(" TRAVERSE : {:5.1} m", dist),
            fg(AMBER),
        );
        write(buf, row(rail, 4), " SPAN     : 0 - 150 m", fg(MUTED));
        write(buf, row(rail, 5), " DELAY    : 10 - 290 ns", fg(MUTED));
        write(
            buf,
            row(rail, 6),
            if c.texture_layer {
                " [V] LAYER: RMS TEXTURE"
            } else {
                " [V] LAYER: DISPLAY TONE"
            },
            fg(TEAL),
        );
        return;
    }
    let day = apollo_hfe_data::daily()[c.resolved_step(DAYS, tick) % DAYS];
    write(
        buf,
        row(rail, 3),
        &format!(" UTC DATE : {}", day.date),
        fg(AMBER),
    );
    for (site, depths) in DEPTH_CM.iter().enumerate() {
        let lbl = if site == 0 { "A15" } else { "A17" };
        for (i, &cm) in depths.iter().enumerate() {
            let y = 5 + (site * 5 + i) as u16;
            if y < rail.height {
                let s = format!(" {lbl} {cm:3}cm {:.2}K", day.kelvin[site][i]);
                let col = if day.excluded[site][i / 2] > 0 {
                    CORAL
                } else {
                    MINT
                };
                write(buf, row(rail, y), &s, fg(col));
            }
        }
    }
}

pub(crate) fn pick_click(r: Rect, col: u16, row_y: u16) -> Option<SubsurfaceClick> {
    if let Some(hit) = pick_header_tab(r, col, row_y) {
        return Some(hit);
    }
    if row_y == r.y + 1 && col >= r.x + r.width.saturating_sub(26) {
        return Some(SubsurfaceClick::ToggleTour);
    }
    pick_rail_click(r, col, row_y)
}

fn pick_header_tab(r: Rect, col: u16, row_y: u16) -> Option<SubsurfaceClick> {
    if row_y != r.y || r.width < 82 {
        return None;
    }
    let rel = col.checked_sub(r.x + 32)?;
    match rel {
        0..=16 => Some(SubsurfaceClick::View(SubsurfaceView::Core3D)),
        18..=32 => Some(SubsurfaceClick::View(SubsurfaceView::Curtain)),
        34..=46 => Some(SubsurfaceClick::View(SubsurfaceView::ProfileLab)),
        _ => None,
    }
}

fn pick_rail_click(r: Rect, col: u16, row_y: u16) -> Option<SubsurfaceClick> {
    if r.width < 76 || col < r.x + r.width.saturating_sub(RAIL_W) {
        return None;
    }
    match row_y.checked_sub(r.y)? {
        3 => Some(SubsurfaceClick::ToggleMission),
        8 => Some(SubsurfaceClick::ToggleLayer),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::Snapshot, scenes::SceneState, tracking::Tracking};
    use std::collections::BTreeMap;

    #[test]
    fn renders_mars_and_apollo_views_cleanly() {
        let snaps = BTreeMap::<String, Snapshot>::new();
        for mission in [SubsurfaceMode::MarsRimfax, SubsurfaceMode::ApolloHfe] {
            for view in [
                SubsurfaceView::Core3D,
                SubsurfaceView::Curtain,
                SubsurfaceView::ProfileLab,
            ] {
                let mut tr = Tracking::default();
                tr.subsurface.mission = mission;
                tr.subsurface.view = view;
                let st = SceneState::demo_for_test(&snaps, &tr);
                let mut buf = Buffer::empty(Rect::new(0, 0, 120, 34));
                render(&mut buf, Rect::new(0, 0, 120, 34), &st);
            }
        }
    }
}
