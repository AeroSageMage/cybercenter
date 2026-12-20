use cybercenter::{
    aurora_view::{AuroraView, SolarPage},
    config::Config,
    holo::kitty::{GpuCaps, GpuMode, cleanup_on_exit, flush_pending, set_runtime_caps},
    layout::DeskLayout,
    mesh::Mesh,
    model::Mode,
    opsec::OpsecMode,
    palette::ThemeId,
    plasma::PlasmaMode,
    radar_view::RadarView,
    scenes::Kind,
    scope::ScopeMode,
    seismology::SeismicView,
    starfield::StarfieldMode,
    tracking::{
        DartView, EarthRotView, EarthView, EclipseView, ExoplanetView, FireballView, FlybyView,
        MagnetometerView, MarsView, RadioView, SoundingView,
    },
    ui::{Screen, ViewState, draw},
};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};
use std::{collections::BTreeMap, path::Path};

struct DecodedImage {
    id: u32,
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

fn build_state(kind: Option<Kind>, theme: ThemeId, layout: DeskLayout, tick: u64) -> ViewState {
    let mut config = Config::default();
    config.ensure_dashboards();
    config.theme = theme;
    config.dashboards[0].layout = layout;
    let mut signals = cybercenter::signals::SignalBus::default();
    signals.seed_demo_pulses(1_791_072_001);
    signals.space.kp = 4.5;
    signals.host.vitality = 0.42;
    let screen = if let Some(k) = kind {
        config.dashboards[0].widgets[4].kind = k;
        Screen::Fullscreen
    } else {
        Screen::Dashboard
    };
    ViewState {
        tick,
        seed: 42,
        selected: 4,
        secondary: 5,
        nav: Default::default(),
        paused: false,
        ascii: false,
        reduced_color: false,
        mode: Mode::Demo,
        config,
        dashboard: 0,
        capacity: 12,
        screen,
        notice: String::new(),
        telemetry_pages: Default::default(),
        telemetry_ctrls: Default::default(),
        scope_modes: Default::default(),
        plasma_modes: Default::default(),
        plasma_salts: Default::default(),
        starfield_modes: Default::default(),
        starfield_salts: Default::default(),
        matrix_modes: Default::default(),
        matrix_salts: Default::default(),
        air_projections: Default::default(),
        flight_search: Default::default(),
        opsec_ctrls: Default::default(),
        global_threat_ctrls: Default::default(),
        seismic_ctrls: Default::default(),
        radar_ctrls: Default::default(),
        aurora_ctrls: Default::default(),
        orbit_cameras: Default::default(),
        tracking: Default::default(),
        audio: Default::default(),
        signals,
        ai_usage: Default::default(),
        ops: Default::default(),
    }
}

fn set_radar_view(st: &mut ViewState, view: RadarView) {
    let id = st.widget().id.clone();
    st.radar_ctrls.entry(id).or_default().view = view;
}

fn set_seismic_view(st: &mut ViewState, view: SeismicView) {
    let id = st.widget().id.clone();
    st.seismic_ctrls.entry(id).or_default().view = view;
}

fn set_scope_mode(st: &mut ViewState, mode: ScopeMode) {
    let id = st.widget().id.clone();
    st.scope_modes.insert(id, mode);
}

fn set_plasma_mode(st: &mut ViewState, mode: PlasmaMode) {
    let id = st.widget().id.clone();
    st.plasma_modes.insert(id, mode);
}

fn set_opsec_mode(st: &mut ViewState, mode: OpsecMode) {
    let id = st.widget().id.clone();
    st.opsec_ctrls.entry(id).or_default().mode = mode;
}

fn core_cases(tick: u64) -> Vec<(&'static str, ViewState)> {
    let mut out = Vec::new();
    let base = |k| {
        build_state(
            Some(k),
            ThemeId::PhosphorMint,
            DeskLayout::ControlDesk,
            tick,
        )
    };
    out.push((
        "dashboard",
        build_state(None, ThemeId::PhosphorMint, DeskLayout::ControlDesk, tick),
    ));
    out.push((
        "command_grid",
        build_state(None, ThemeId::PhosphorMint, DeskLayout::CommandGrid, tick),
    ));
    out.push((
        "dashboard_amber",
        build_state(None, ThemeId::AmberCrt, DeskLayout::ControlDesk, tick),
    ));
    out.push(("wireframe", base(Kind::Wireframe)));
    let mut lorenz = base(Kind::Wireframe);
    lorenz.config.dashboards[0].widgets[4].mesh = Mesh::Lorenz;
    out.push(("wireframe-lorenz", lorenz));
    out.push(("globe", base(Kind::Globe)));
    out.push(("satellites", base(Kind::Satellites)));
    out.push(("flights", base(Kind::Flights)));
    out.push(("threats", base(Kind::Threats)));
    out.push(("global_threats", base(Kind::GlobalThreats)));
    out.push(("solar", base(Kind::Solar)));
    out.push(("scope", base(Kind::Scope)));
    out.push(("plasma", base(Kind::Plasma)));
    out.push(("starfield", base(Kind::Starfield)));
    out
}

fn extra_cases(tick: u64) -> Vec<(&'static str, ViewState)> {
    let mut out = Vec::new();
    let base = |k| {
        build_state(
            Some(k),
            ThemeId::PhosphorMint,
            DeskLayout::ControlDesk,
            tick,
        )
    };
    let mut r2 = base(Kind::WeatherRadar);
    set_radar_view(&mut r2, RadarView::Cyclone);
    out.push(("radar-2d", r2));
    let mut r3 = base(Kind::WeatherRadar);
    set_radar_view(&mut r3, RadarView::Global);
    out.push(("radar-3d", r3));
    let mut s_all = base(Kind::Seismology);
    set_seismic_view(&mut s_all, SeismicView::All);
    out.push(("seismology-all", s_all));
    let mut s_pl = base(Kind::Seismology);
    set_seismic_view(&mut s_pl, SeismicView::Plates);
    out.push(("seismology-plates", s_pl));
    let mut wf = base(Kind::Scope);
    set_scope_mode(&mut wf, ScopeMode::Waterfall);
    out.push(("scope-waterfall", wf));
    let mut rb = base(Kind::Scope);
    set_scope_mode(&mut rb, ScopeMode::Ribbon3D);
    out.push(("scope-ribbon3d", rb));
    let mut td = base(Kind::Plasma);
    set_plasma_mode(&mut td, PlasmaMode::TieDye);
    out.push(("plasma-tiedye", td));
    let mut au = base(Kind::Plasma);
    set_plasma_mode(&mut au, PlasmaMode::Aurora);
    out.push(("plasma-aurora", au));
    let mut gx = base(Kind::Starfield);
    let id = gx.widget().id.clone();
    gx.starfield_modes.insert(id, StarfieldMode::SpiralGalaxy);
    out.push(("starfield-galaxy", gx));
    for (name, mode) in [
        ("opsec-breach", OpsecMode::Breach),
        ("opsec-maze3d", OpsecMode::Maze3d),
        ("opsec-pipes4d", OpsecMode::Pipes4d),
        ("opsec-0-day", OpsecMode::ZeroDay),
        ("opsec-onion", OpsecMode::Onion),
    ] {
        let mut st = base(Kind::Opsec);
        set_opsec_mode(&mut st, mode);
        out.push((name, st));
    }
    out
}

fn parity_cases(tick: u64) -> Vec<(&'static str, ViewState)> {
    let mut cases = core_cases(tick);
    cases.extend(extra_cases(tick));
    for &kind in cybercenter::scenes::PANELS {
        let key = kind.config_key();
        if !cases.iter().any(|(name, _)| *name == key) {
            cases.push((
                key,
                build_state(
                    Some(kind),
                    ThemeId::PhosphorMint,
                    DeskLayout::ControlDesk,
                    tick,
                ),
            ));
        }
    }
    cases
}

fn b64_val(b: u8) -> Option<u32> {
    match b {
        b'A'..=b'Z' => Some(u32::from(b - b'A')),
        b'a'..=b'z' => Some(u32::from(b - b'a' + 26)),
        b'0'..=b'9' => Some(u32::from(b - b'0' + 52)),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn decode_b64_into(input: &[u8], out: &mut Vec<u8>) {
    let (groups, _) = input.as_chunks::<4>();
    for g in groups {
        let (Some(a), Some(b)) = (b64_val(g[0]), b64_val(g[1])) else {
            continue;
        };
        let c = b64_val(g[2]).unwrap_or(0);
        let d = b64_val(g[3]).unwrap_or(0);
        let n = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((n >> 16) & 255) as u8);
        if g[2] != b'=' {
            out.push(((n >> 8) & 255) as u8);
        }
        if g[3] != b'=' {
            out.push((n & 255) as u8);
        }
    }
}

fn parse_kv(header: &str, key: &str) -> Option<usize> {
    header
        .split(',')
        .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('=')?.parse().ok())
}

fn decode_kitty_stream(bytes: &[u8]) -> Vec<DecodedImage> {
    let mut images = Vec::new();
    let mut cur: Option<DecodedImage> = None;
    let mut pos = 0usize;
    while pos + 3 < bytes.len() {
        let Some(rel) = bytes[pos..].windows(3).position(|w| w == b"\x1b_G") else {
            break;
        };
        let start = pos + rel + 3;
        let Some(end_rel) = bytes[start..].windows(2).position(|w| w == b"\x1b\\") else {
            break;
        };
        let body = &bytes[start..start + end_rel];
        pos = start + end_rel + 2;
        let Some(semi) = body.iter().position(|&b| b == b';') else {
            continue;
        };
        let hdr = std::str::from_utf8(&body[..semi]).unwrap_or("");
        let payload = &body[semi + 1..];
        if hdr.contains("a=T") && hdr.contains("t=d") {
            let w = parse_kv(hdr, "s").unwrap_or(0);
            let h = parse_kv(hdr, "v").unwrap_or(0);
            let id = parse_kv(hdr, "i").unwrap_or(0) as u32;
            let mut rgb = Vec::with_capacity(w * h * 3);
            decode_b64_into(payload, &mut rgb);
            cur = Some(DecodedImage { id, w, h, rgb });
        } else if let Some(img) = cur.as_mut() {
            decode_b64_into(payload, &mut img.rgb);
        }
        if !hdr.contains("m=1")
            && let Some(img) = cur.take()
        {
            images.push(img);
        }
    }
    images
}

fn serialize_unicode(buf: &Buffer) -> Vec<u8> {
    let mut out = Vec::with_capacity(buf.content.len() * 12);
    for c in &buf.content {
        out.extend_from_slice(c.symbol().as_bytes());
        out.push(0);
        push_color(&mut out, c.fg);
        push_color(&mut out, c.bg);
        out.push(c.modifier.bits() as u8);
    }
    out
}

fn push_color(out: &mut Vec<u8>, color: ratatui::style::Color) {
    use ratatui::style::Color;
    match color {
        Color::Rgb(r, g, b) => out.extend_from_slice(&[1, r, g, b]),
        Color::Indexed(i) => out.extend_from_slice(&[2, i, 0, 0]),
        _ => out.extend_from_slice(&[3, format!("{color:?}").len() as u8, 0, 0]),
    }
}

fn render_gpu_direct(state: &ViewState, width: u16, height: u16) -> Vec<DecodedImage> {
    cleanup_on_exit(&mut std::io::sink());
    set_runtime_caps(GpuCaps {
        mode: GpuMode::KittyDirect,
        cell_w: 10,
        cell_h: 20,
    });
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    let empty = BTreeMap::new();
    term.draw(|f| draw(f, state, &empty)).unwrap();
    let mut wire = Vec::new();
    flush_pending(&mut wire).unwrap();
    let imgs = decode_kitty_stream(&wire);
    cleanup_on_exit(&mut std::io::sink());
    set_runtime_caps(GpuCaps::default());
    imgs
}

fn render_unicode_bytes(state: &ViewState, width: u16, height: u16) -> Vec<u8> {
    cleanup_on_exit(&mut std::io::sink());
    set_runtime_caps(GpuCaps::default());
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    let empty = BTreeMap::new();
    term.draw(|f| draw(f, state, &empty)).unwrap();
    serialize_unicode(term.backend().buffer())
}

fn encode_frame_pack(imgs: &[DecodedImage]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(imgs.len() as u32).to_le_bytes());
    for img in imgs {
        out.extend_from_slice(&img.id.to_le_bytes());
        out.extend_from_slice(&(img.w as u32).to_le_bytes());
        out.extend_from_slice(&(img.h as u32).to_le_bytes());
        out.extend_from_slice(&(img.rgb.len() as u32).to_le_bytes());
        out.extend_from_slice(&img.rgb);
    }
    out
}

fn decode_frame_pack(mut data: &[u8]) -> Vec<DecodedImage> {
    let read_u32 = |d: &mut &[u8]| -> u32 {
        let v = u32::from_le_bytes([d[0], d[1], d[2], d[3]]);
        *d = &d[4..];
        v
    };
    let count = read_u32(&mut data) as usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let id = read_u32(&mut data);
        let w = read_u32(&mut data) as usize;
        let h = read_u32(&mut data) as usize;
        let len = read_u32(&mut data) as usize;
        let rgb = data[..len].to_vec();
        data = &data[len..];
        out.push(DecodedImage { id, w, h, rgb });
    }
    out
}

fn diff_rgb(a: &[u8], b: &[u8]) -> (u8, f64, f64) {
    assert_eq!(a.len(), b.len());
    let mut max_d = 0u8;
    let mut sum_d = 0u64;
    let mut diff_px = 0u64;
    for (pa, pb) in a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0.iter()) {
        let dr = pa[0].abs_diff(pb[0]);
        let dg = pa[1].abs_diff(pb[1]);
        let db = pa[2].abs_diff(pb[2]);
        let m = dr.max(dg).max(db);
        max_d = max_d.max(m);
        sum_d += u64::from(dr) + u64::from(dg) + u64::from(db);
        if m > 0 {
            diff_px += 1;
        }
    }
    let total_ch = a.len().max(1) as f64;
    let total_px = (a.len() / 3).max(1) as f64;
    (
        max_d,
        sum_d as f64 / total_ch,
        diff_px as f64 * 100.0 / total_px,
    )
}

fn max_allowed_delta(name: &str) -> (u8, f64) {
    if name.starts_with("radar-") || name.starts_with("seismology-") {
        (2, 0.15)
    } else {
        (1, 0.05)
    }
}

fn verify_against_dir(dir: &Path) {
    for (name, state) in parity_cases(60) {
        let gpu_path = dir.join(format!("{name}.gpu.bin"));
        let uni_path = dir.join(format!("{name}.uni.bin"));
        let got_gpu = render_gpu_direct(&state, 120, 38);
        let exp_gpu = decode_frame_pack(&std::fs::read(&gpu_path).unwrap());
        assert_eq!(got_gpu.len(), exp_gpu.len(), "{name}: slot count changed");
        let (max_tol, mae_tol) = max_allowed_delta(name);
        for (g, e) in got_gpu.iter().zip(exp_gpu.iter()) {
            assert_eq!(
                (g.id, g.w, g.h),
                (e.id, e.w, e.h),
                "{name}: geometry/id mismatch"
            );
            let (md, mae, pct) = diff_rgb(&g.rgb, &e.rgb);
            assert!(
                md <= max_tol && mae <= mae_tol,
                "{name} slot {}: max_delta={md} (tol {max_tol}), mae={mae:.4} (tol {mae_tol}), diff_px={pct:.3}%",
                g.id
            );
        }
        let got_uni = render_unicode_bytes(&state, 120, 38);
        let exp_uni = std::fs::read(&uni_path).unwrap();
        assert_eq!(got_uni, exp_uni, "{name}: unicode buffer diverged");
    }
}

fn capture_to_dir(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    for (name, state) in parity_cases(60) {
        let imgs = render_gpu_direct(&state, 120, 38);
        assert!(!imgs.is_empty(), "{name}: expected GPU images");
        for img in &imgs {
            assert_eq!(img.rgb.len(), img.w * img.h * 3, "{name}: rgb byte count");
        }
        std::fs::write(
            dir.join(format!("{name}.gpu.bin")),
            encode_frame_pack(&imgs),
        )
        .unwrap();
        let uni = render_unicode_bytes(&state, 120, 38);
        std::fs::write(dir.join(format!("{name}.uni.bin")), uni).unwrap();
    }
}

#[test]
fn vfx_gpu_and_unicode_determinism_and_optional_baseline_parity() {
    if let Ok(dir) = std::env::var("CAPTURE_VFX_BASELINE") {
        capture_to_dir(Path::new(&dir));
        return;
    }
    if let Ok(dir) = std::env::var("VERIFY_VFX_BASELINE") {
        verify_against_dir(Path::new(&dir));
        return;
    }
    // Always verify deterministic repeat rendering + valid KittyDirect RGB24 framing across key scenes.
    for (name, state) in [
        (
            "dashboard",
            build_state(None, ThemeId::PhosphorMint, DeskLayout::ControlDesk, 60),
        ),
        (
            "wireframe",
            build_state(
                Some(Kind::Wireframe),
                ThemeId::PhosphorMint,
                DeskLayout::ControlDesk,
                60,
            ),
        ),
        (
            "plasma",
            build_state(
                Some(Kind::Plasma),
                ThemeId::AmberCrt,
                DeskLayout::ControlDesk,
                60,
            ),
        ),
        ("radar-2d", {
            let mut s = build_state(
                Some(Kind::WeatherRadar),
                ThemeId::PhosphorMint,
                DeskLayout::ControlDesk,
                60,
            );
            set_radar_view(&mut s, RadarView::Cyclone);
            s
        }),
        ("opsec-maze3d", {
            let mut s = build_state(
                Some(Kind::Opsec),
                ThemeId::PhosphorMint,
                DeskLayout::ControlDesk,
                60,
            );
            set_opsec_mode(&mut s, OpsecMode::Maze3d);
            s
        }),
    ] {
        let a = render_gpu_direct(&state, 96, 30);
        let b = render_gpu_direct(&state, 96, 30);
        assert!(!a.is_empty(), "{name}: missing GPU slot");
        assert_eq!(
            encode_frame_pack(&a),
            encode_frame_pack(&b),
            "{name}: non-deterministic GPU"
        );
        let ua = render_unicode_bytes(&state, 96, 30);
        let ub = render_unicode_bytes(&state, 96, 30);
        assert_eq!(ua, ub, "{name}: non-deterministic Unicode");
    }
}

#[test]
fn solar_upstream_scope_is_additive_and_deterministic() {
    let mint = build_state(
        Some(Kind::Solar),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let compact = render_gpu_direct(&mint, 80, 24);
    let wide_a = render_gpu_direct(&mint, 160, 50);
    let wide_b = render_gpu_direct(&mint, 160, 50);
    assert_eq!(
        wide_a.len(),
        compact.len() + 1,
        "wide Solar Activity should add exactly 1 unified HOLOCORE solar-wind slot"
    );
    assert_eq!(
        encode_frame_pack(&wide_a),
        encode_frame_pack(&wide_b),
        "wide Solar Activity GPU render must be deterministic"
    );
    let amber = build_state(
        Some(Kind::Solar),
        ThemeId::AmberCrt,
        DeskLayout::ControlDesk,
        60,
    );
    let wide_amber = render_gpu_direct(&amber, 160, 50);
    assert_eq!(wide_amber.len(), wide_a.len());
    assert_ne!(
        encode_frame_pack(&wide_a),
        encode_frame_pack(&wide_amber),
        "wide Solar Activity must adapt to active phosphor theme"
    );
}

fn assert_aurora_zero_byte_cache(state: &mut ViewState) -> Vec<DecodedImage> {
    cleanup_on_exit(&mut std::io::sink());
    set_runtime_caps(GpuCaps {
        mode: GpuMode::KittyDirect,
        cell_w: 10,
        cell_h: 20,
    });
    let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
    let empty = BTreeMap::new();
    term.draw(|f| draw(f, state, &empty)).unwrap();
    let mut wire = Vec::new();
    flush_pending(&mut wire).unwrap();
    let first = decode_kitty_stream(&wire);
    assert_eq!(
        first.len(),
        1,
        "Auroral Oval must render inside exactly 1 unified HOLOCORE GPU slot"
    );
    state.tick += 20;
    term.draw(|f| draw(f, state, &empty)).unwrap();
    wire.clear();
    flush_pending(&mut wire).unwrap();
    assert!(
        wire.is_empty(),
        "unchanged Auroral Oval frame must flush 0 bytes"
    );
    cleanup_on_exit(&mut std::io::sink());
    set_runtime_caps(GpuCaps::default());
    first
}

fn assert_solar_v_switch(dual_pack: &[u8]) {
    let mut solar = build_state(
        Some(Kind::Solar),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
    let empty = BTreeMap::new();
    term.draw(|f| draw(f, &solar, &empty)).unwrap();
    let text: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(
        text.contains("AURORA") && text.contains("MAX "),
        "Solar Observatory must display the 5th AURORA summary row"
    );
    let id = solar.widget().id.clone();
    {
        let ctrl = solar.aurora_ctrls.entry(id.clone()).or_default();
        ctrl.solar_page = SolarPage::TwinPoles;
        ctrl.view = AuroraView::DualPoles;
    }
    let twin = render_gpu_direct(&solar, 160, 50);
    assert_eq!(twin.len(), 1);
    assert_eq!(
        encode_frame_pack(&twin),
        dual_pack,
        "Solar V -> TwinPoles must match Auroral Oval DualPoles GPU slot"
    );
    {
        let ctrl = solar.aurora_ctrls.entry(id).or_default();
        ctrl.solar_page = SolarPage::NorthDetail;
        ctrl.view = AuroraView::NorthDetail;
    }
    let north = render_gpu_direct(&solar, 160, 50);
    assert_eq!(north.len(), 1);
    assert_ne!(
        encode_frame_pack(&north),
        dual_pack,
        "Solar V -> NorthDetail must differ from TwinPoles"
    );
}

fn assert_aurora_ascii_tiny() {
    let mut st = build_state(
        Some(Kind::AuroralOval),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    st.ascii = true;
    let empty = BTreeMap::new();
    for (w, h) in [(0, 0), (1, 1), (12, 5), (40, 14), (80, 24)] {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| draw(f, &st, &empty)).unwrap();
        assert!(
            term.backend()
                .buffer()
                .content
                .iter()
                .all(|c| c.symbol().is_ascii()),
            "Auroral Oval emitted non-ASCII at {w}x{h}"
        );
    }
}

#[test]
fn auroral_oval_unified_holocore_slot_and_solar_view_switch() {
    let mut mint = build_state(
        Some(Kind::AuroralOval),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let first = assert_aurora_zero_byte_cache(&mut mint);
    let dual_pack = encode_frame_pack(&first);
    let repeat = render_gpu_direct(&mint, 160, 50);
    assert_eq!(
        dual_pack,
        encode_frame_pack(&repeat),
        "Auroral Oval GPU render must be deterministic"
    );
    let amber = build_state(
        Some(Kind::AuroralOval),
        ThemeId::AmberCrt,
        DeskLayout::ControlDesk,
        60,
    );
    let amber_imgs = render_gpu_direct(&amber, 160, 50);
    assert_eq!(amber_imgs.len(), 1);
    assert_ne!(
        dual_pack,
        encode_frame_pack(&amber_imgs),
        "Auroral Oval must adapt to AmberCrt theme"
    );
    assert_solar_v_switch(&dual_pack);
    assert_aurora_ascii_tiny();
}

fn assert_rd_theme_and_ascii(kind: Kind) {
    let mint = build_state(
        Some(kind),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let mint_imgs = render_gpu_direct(&mint, 160, 50);
    assert_eq!(
        mint_imgs.len(),
        1,
        "{kind:?} must render a unified GPU slot"
    );
    let mint_pack = encode_frame_pack(&mint_imgs);
    let amber = build_state(Some(kind), ThemeId::AmberCrt, DeskLayout::ControlDesk, 60);
    let amber_imgs = render_gpu_direct(&amber, 160, 50);
    assert_eq!(amber_imgs.len(), 1);
    assert_ne!(
        mint_pack,
        encode_frame_pack(&amber_imgs),
        "{kind:?} must adapt to AmberCrt theme"
    );
    let mut asc = mint;
    asc.ascii = true;
    let empty = BTreeMap::new();
    for (w, h) in [(0, 0), (1, 1), (12, 5), (40, 14), (100, 28)] {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| draw(f, &asc, &empty)).unwrap();
        assert!(
            term.backend()
                .buffer()
                .content
                .iter()
                .all(|c| c.symbol().is_ascii()),
            "{kind:?} emitted non-ASCII at {w}x{h}"
        );
    }
}

fn assert_rd_view_switches() {
    let mut earth = build_state(
        Some(Kind::EarthContactSheet),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let full = encode_frame_pack(&render_gpu_direct(&earth, 160, 50));
    let id = earth.widget().id.clone();
    earth.tracking.entry(id).or_default().earth.view = EarthView::ContactSheet;
    assert_ne!(full, encode_frame_pack(&render_gpu_direct(&earth, 160, 50)));

    let mut radio = build_state(
        Some(Kind::RadioAbsorption),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let r3d = encode_frame_pack(&render_gpu_direct(&radio, 160, 50));
    let rid = radio.widget().id.clone();
    radio.tracking.entry(rid).or_default().radio.view = RadioView::Map2D;
    assert_ne!(r3d, encode_frame_pack(&render_gpu_direct(&radio, 160, 50)));

    let mut solar = build_state(
        Some(Kind::Solar),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let sid = solar.widget().id.clone();
    solar.aurora_ctrls.entry(sid).or_default().solar_page = SolarPage::HfRadio;
    assert_eq!(encode_frame_pack(&render_gpu_direct(&solar, 160, 50)), r3d);

    let mut fb = build_state(
        Some(Kind::FireballArchive),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let f3d = encode_frame_pack(&render_gpu_direct(&fb, 160, 50));
    let fid = fb.widget().id.clone();
    fb.tracking.entry(fid).or_default().fireball.view = FireballView::AtmoProfile;
    assert_ne!(f3d, encode_frame_pack(&render_gpu_direct(&fb, 160, 50)));

    let mut exo = build_state(
        Some(Kind::ExoplanetAtlas),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let eorb = encode_frame_pack(&render_gpu_direct(&exo, 160, 50));
    let eid = exo.widget().id.clone();
    exo.tracking.entry(eid).or_default().exoplanet.view = ExoplanetView::LocalMap3D;
    assert_ne!(eorb, encode_frame_pack(&render_gpu_direct(&exo, 160, 50)));

    let mut fly = build_state(
        Some(Kind::FlybyDesk),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let fc = encode_frame_pack(&render_gpu_direct(&fly, 160, 50));
    let flid = fly.widget().id.clone();
    fly.tracking.entry(flid).or_default().flyby.view = FlybyView::RangeTime;
    assert_ne!(fc, encode_frame_pack(&render_gpu_direct(&fly, 160, 50)));

    let mut mag = build_state(
        Some(Kind::Magnetometer),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let ma = encode_frame_pack(&render_gpu_direct(&mag, 160, 50));
    let mid = mag.widget().id.clone();
    mag.tracking.entry(mid).or_default().magnetometer.view = MagnetometerView::Hodogram3D;
    assert_ne!(ma, encode_frame_pack(&render_gpu_direct(&mag, 160, 50)));

    let mut rot = build_state(
        Some(Kind::EarthRotation),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let rg = encode_frame_pack(&render_gpu_direct(&rot, 160, 50));
    let roid = rot.widget().id.clone();
    rot.tracking.entry(roid).or_default().earth_rot.view = EarthRotView::Helix3D;
    assert_ne!(rg, encode_frame_pack(&render_gpu_direct(&rot, 160, 50)));

    assert_planetary_view_switches();
}

fn assert_planetary_view_switches() {
    let mut dart = build_state(
        Some(Kind::DartTsunami),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let da = encode_frame_pack(&render_gpu_direct(&dart, 160, 50));
    let did = dart.widget().id.clone();
    dart.tracking.entry(did).or_default().dart.view = DartView::Bathymetry3D;
    assert_ne!(da, encode_frame_pack(&render_gpu_direct(&dart, 160, 50)));

    let mut snd = build_state(
        Some(Kind::SoundingDesk),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    let sa = encode_frame_pack(&render_gpu_direct(&snd, 160, 50));
    let sid = snd.widget().id.clone();
    snd.tracking.entry(sid).or_default().sounding.view = SoundingView::WindSpiral3D;
    assert_ne!(sa, encode_frame_pack(&render_gpu_direct(&snd, 160, 50)));

    let mut mars = build_state(
        Some(Kind::MarsRelief),
        ThemeId::AmberCrt,
        DeskLayout::ControlDesk,
        60,
    );
    let ma = encode_frame_pack(&render_gpu_direct(&mars, 160, 50));
    let mrid = mars.widget().id.clone();
    mars.tracking.entry(mrid).or_default().mars.view = MarsView::TopoContour;
    assert_ne!(ma, encode_frame_pack(&render_gpu_direct(&mars, 160, 50)));

    let mut ec = build_state(
        Some(Kind::EclipseShadow),
        ThemeId::ArcticRadar,
        DeskLayout::ControlDesk,
        60,
    );
    let ea = encode_frame_pack(&render_gpu_direct(&ec, 160, 50));
    let eid = ec.widget().id.clone();
    ec.tracking.entry(eid).or_default().eclipse.view = EclipseView::PathCorridor;
    assert_ne!(ea, encode_frame_pack(&render_gpu_direct(&ec, 160, 50)));

    let mut dr = build_state(
        Some(Kind::OceanDrifters),
        ThemeId::ArcticRadar,
        DeskLayout::ControlDesk,
        60,
    );
    let dra = encode_frame_pack(&render_gpu_direct(&dr, 160, 50));
    let drid = dr.widget().id.clone();
    dr.tracking.entry(drid).or_default().drifter.view =
        cybercenter::tracking::DrifterView::OceanGlobe3D;
    assert_ne!(dra, encode_frame_pack(&render_gpu_direct(&dr, 160, 50)));
}

#[test]
fn rd_observatories_unified_holocore_slots_themes_and_examples() {
    for kind in [
        Kind::EarthContactSheet,
        Kind::RadioAbsorption,
        Kind::FireballArchive,
        Kind::ExoplanetAtlas,
        Kind::FlybyDesk,
        Kind::Magnetometer,
        Kind::EarthRotation,
        Kind::DartTsunami,
        Kind::SoundingDesk,
        Kind::MarsRelief,
        Kind::EclipseShadow,
        Kind::OceanDrifters,
        Kind::SolarButterfly,
        Kind::SaturnOccultation,
        Kind::SubsurfaceLab,
        Kind::SocketMatrix,
        Kind::PathPrism,
        Kind::PodForge,
        Kind::LanReef,
        Kind::TraceLab,
        Kind::LogRadar,
        Kind::BgpStorm,
        Kind::PatchGravity,
        Kind::TorMesh,
        Kind::CtFrontier,
        Kind::MempoolQuarry,
        Kind::OoniPressure,
        Kind::ClockOrrery,
        Kind::EhtArray,
        Kind::CosmicImpact,
        Kind::HarborClockwork,
        Kind::GridHum,
        Kind::GammaLab,
        Kind::RfFoundry,
        Kind::DsnNow,
        Kind::FleetRack,
        Kind::PolarIce,
        Kind::OceanCargo,
        Kind::CanyonRelief,
        Kind::TransitLab,
        Kind::Ridgecrest,
        Kind::Whodis,
        Kind::SolarRadio,
        Kind::AerosolPrism,
        Kind::GridEclipse,
        Kind::WaveSpectrum,
    ] {
        assert_rd_theme_and_ascii(kind);
    }
    assert_rd_view_switches();
    for path in [
        "examples/earth-contact-desk.toml",
        "examples/radio-desk.toml",
        "examples/fireball-desk.toml",
        "examples/exoplanet-desk.toml",
        "examples/flyby-desk.toml",
        "examples/magnetometer-desk.toml",
        "examples/earth-rotation-desk.toml",
        "examples/dart-desk.toml",
        "examples/sounding-desk.toml",
        "examples/mars-relief-desk.toml",
        "examples/eclipse-desk.toml",
        "examples/drifter-desk.toml",
        "examples/solar-butterfly-desk.toml",
        "examples/saturn-occultation-desk.toml",
        "examples/subsurface-lab.toml",
        "examples/polar-ice-desk.toml",
        "examples/ocean-cargo.toml",
        "examples/canyon-relief.toml",
        "examples/transit-lab.toml",
        "examples/ridgecrest.toml",
        "examples/whodis-desk.toml",
        "examples/harbor-basin.toml",
        "examples/solar-radio.toml",
        "examples/aerosol-prism.toml",
        "examples/grid-eclipse.toml",
        "examples/wave-spectrum.toml",
    ] {
        let pb = std::path::PathBuf::from(path);
        let cfg = Config::load(Some(&pb)).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(!cfg.dashboards.is_empty(), "{path} must define a dashboard");
    }
}

#[test]
fn ridgecrest_compact_ascii_preserves_slip_readout() {
    let mut s = build_state(
        Some(Kind::Ridgecrest),
        ThemeId::PhosphorMint,
        DeskLayout::ControlDesk,
        60,
    );
    s.ascii = true;
    let mut term = Terminal::new(TestBackend::new(68, 15)).unwrap();
    term.draw(|f| draw(f, &s, &BTreeMap::new())).unwrap();
    let text: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(text.contains("FINAL SLIP  2.525 m"), "{text}");
}

#[test]
fn rd2_holocore_observatories_keep_single_canvas_and_exact_compact_receipts() {
    for (kind, tick, needles) in [
        (
            Kind::SolarRadio,
            60,
            &[
                "11:15 UTC",
                "3.625 MHz",
                "7.593e-14 V^2/Hz",
                "+13.3 dB",
                "n=3",
            ][..],
        ),
        (
            Kind::AerosolPrism,
            0,
            &[
                "14:31:43 UTC",
                "500 NM AOD 1.800",
                "REF 1.818",
                "AE 440-870 1.726",
            ][..],
        ),
        (
            Kind::GridEclipse,
            60,
            &[
                "HE 14 CDT",
                "APR 08 3,397 MW",
                "APR 01 9,926 MW",
                "DIFF -6,529 MW",
            ][..],
        ),
        (
            Kind::WaveSpectrum,
            60,
            &["17.800 m^2/Hz", "0.058 Hz / 17.24 s", "SWELL 3.3 m / 17.4s"][..],
        ),
    ] {
        let mut s = build_state(
            Some(kind),
            ThemeId::PhosphorMint,
            DeskLayout::ControlDesk,
            tick,
        );
        let a = render_gpu_direct(&s, 120, 38);
        let b = render_gpu_direct(&s, 120, 38);
        assert_eq!(a.len(), 1, "{kind:?}");
        assert_eq!(a[0].rgb, b[0].rgb, "{kind:?}");
        s.ascii = true;
        let mut term = Terminal::new(TestBackend::new(68, 15)).unwrap();
        term.draw(|f| draw(f, &s, &BTreeMap::new())).unwrap();
        let text: String = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        for needle in needles {
            assert!(text.contains(needle), "{kind:?} missing {needle}: {text}");
        }
    }
}
