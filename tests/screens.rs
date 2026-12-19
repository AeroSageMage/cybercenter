use cybercenter::{
    config::Config,
    credentials::SavedCredentials,
    model::Mode,
    settings::Settings,
    ui::{Screen, ViewState, draw},
};
use ratatui::{Terminal, backend::TestBackend};
use std::collections::BTreeMap;

fn view() -> ViewState {
    let mut config = Config::default();
    config.ensure_dashboards();
    config.dashboards.push(config.dashboards[0].duplicate());
    let mut signals = cybercenter::signals::SignalBus::default();
    signals.seed_demo_pulses(1_791_072_001);
    signals.space.kp = 4.5;
    signals.host.vitality = 0.42;
    ViewState {
        tick: 30,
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
        capacity: 6,
        screen: Screen::Dashboard,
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
        ai_usage: cybercenter::ai_usage::demo_ai_usage(42, 30),
        ops: Default::default(),
    }
}
fn fixture(width: u16, height: u16, kind: &str) -> String {
    let mut state = view();
    state.capacity = cybercenter::ui::capacity(width, height);
    if let Some(panel) = cybercenter::scenes::PANELS
        .iter()
        .find(|panel| panel.config_key() == kind)
    {
        state.config.dashboards[0].widgets[4].kind = *panel;
        state.screen = Screen::Fullscreen;
    }
    if let Some(view) = kind.strip_prefix("system-") {
        state.config.dashboards[0].widgets[4].kind = cybercenter::scenes::Kind::System;
        let id = state.widget().id.clone();
        let page = match view {
            "cpu" => cybercenter::telemetry::Page::Cpu,
            "memory" => cybercenter::telemetry::Page::Memory,
            "gpu" => cybercenter::telemetry::Page::Gpu,
            "tasks" => cybercenter::telemetry::Page::Tasks,
            _ => cybercenter::telemetry::Page::Io,
        };
        state.telemetry_pages.insert(id, page);
        state.screen = Screen::Fullscreen;
    }
    state.screen = match kind {
        "commands" => Screen::Commands {
            query: "channel".into(),
            cursor: 3,
        },
        "picker" => Screen::Picker {
            query: "s".into(),
            cursor: 2,
        },
        "settings" => Screen::Settings(Box::new(Settings::new(
            &state.config,
            &SavedCredentials::default(),
            0,
            Some(0),
        ))),
        "fullscreen" => Screen::Fullscreen,
        "inspector" => Screen::Inspector { scroll: 0 },
        "help" => Screen::Help,
        _ => state.screen,
    };
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|f| draw(f, &state, &BTreeMap::new()))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let mut text: String = if width == 0 {
        String::new()
    } else {
        buffer
            .content
            .chunks(width as usize)
            .map(|row| {
                let line: String = row.iter().map(|cell| cell.symbol()).collect();
                format!("{}\n", line.trim_end())
            })
            .collect()
    };
    let hash = buffer
        .content
        .iter()
        .fold(0xcbf29ce484222325u64, |mut hash, cell| {
            for b in format!(
                "{}|{:?}|{:?}|{:?}",
                cell.symbol(),
                cell.fg,
                cell.bg,
                cell.modifier
            )
            .bytes()
            {
                hash = (hash ^ b as u64).wrapping_mul(0x100000001b3);
            }
            hash
        });
    text.push_str(&format!("\nStyled buffer FNV: {hash:016x}\n"));
    text
}
fn rendered(state: &ViewState) -> (String, Vec<cybercenter::layout::HitTarget>) {
    rendered_from(state, &BTreeMap::new())
}

fn rendered_from(
    state: &ViewState,
    sources: &BTreeMap<String, cybercenter::model::Snapshot>,
) -> (String, Vec<cybercenter::layout::HitTarget>) {
    let mut terminal = Terminal::new(TestBackend::new(160, 50)).unwrap();
    let mut hits = cybercenter::layout::HitMap::default();
    terminal
        .draw(|f| cybercenter::ui::draw_with_fx(f, state, sources, &mut hits, None))
        .unwrap();
    let text = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    (
        text,
        hits.regions
            .into_iter()
            .flatten()
            .map(|region| region.target)
            .collect(),
    )
}

#[test]
fn disabled_channels_leave_the_desk_but_remain_in_the_library() {
    use cybercenter::{layout::HitTarget, scenes::Kind};
    let mut state = view();
    state.config.set_channel_disabled(Kind::Opsec, true);
    state.config.set_channel_disabled(Kind::Stocks, true);
    let (text, hits) = rendered(&state);
    assert!(!text.contains("OPSEC MAINFRAME"));
    assert!(!text.contains("MARKET TAPE"));
    for hit in hits {
        if let HitTarget::Pane(i) | HitTarget::RailSlot(i) = hit {
            assert!(state.enabled_widget_indices().contains(&i));
        }
    }
    state.screen = Screen::Picker {
        query: "opsec".into(),
        cursor: 0,
    };
    let (text, _) = rendered(&state);
    assert!(text.contains("OPSEC MAINFRAME"));
    assert!(text.contains("[OFF]"));
}

#[test]
fn channel_tabs_and_flight_search_belong_to_the_focused_pane() {
    use cybercenter::layout::HitTarget;
    let mut state = view();
    state.screen = Screen::Fullscreen;
    for (index, target) in [
        (2, HitTarget::RadarTab(1)),
        (10, HitTarget::SeismicTab(3)),
        (7, HitTarget::FlightSearch),
    ] {
        state.selected = index;
        let (_, hits) = rendered(&state);
        assert!(hits.contains(&target));
        assert!(!hits.contains(&HitTarget::OpsecStrike));
    }
    state.flight_search.active = true;
    state.flight_search.query = "cca201".into();
    let (text, _) = rendered(&state);
    assert!(text.contains("FLIGHT SEARCH"));
    assert!(text.contains("1 / 36 TRACKS"));
    assert!(text.contains("CCA201"));
}

#[test]
fn command_tabs_share_a_header_and_render_channels() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let header = "[Tab] COMMANDS | CONFIGURATIONS";
    let mut state = view();
    state.screen = Screen::Commands {
        query: String::new(),
        cursor: 0,
    };
    assert!(rendered(&state).0.contains(header));
    let mut settings = Settings::new(&state.config, &SavedCredentials::default(), 0, None);
    for code in [KeyCode::Down, KeyCode::Right, KeyCode::Char(' ')] {
        settings.key(KeyEvent::new(code, KeyModifiers::NONE));
    }
    state.screen = Screen::Settings(Box::new(settings));
    let (text, _) = rendered(&state);
    assert!(text.contains(header));
    assert!(text.contains("Feeds & Refresh"));
    assert!(text.contains("[ON]"));
    assert_eq!(text.matches("[OFF]").count(), 1);
    let Screen::Settings(settings) = &mut state.screen else {
        unreachable!()
    };
    for _ in 1..cybercenter::scenes::PANELS.len() {
        settings.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    let (scrolled, _) = rendered(&state);
    assert!(scrolled.contains("RELEASE RADAR"));
}

#[test]
fn deterministic_screen_fixtures() {
    for (width, height) in [(80, 24), (160, 50)] {
        for kind in [
            "dashboard",
            "picker",
            "commands",
            "settings",
            "flights",
            "seismology",
            "weather_radar",
            "scope",
            "system",
            "system-cpu",
            "system-memory",
            "system-gpu",
            "system-io",
            "system-tasks",
            "weather",
            "solar",
            "fullscreen",
            "satellites",
            "threats",
            "global_threats",
            "stocks",
            "moon",
            "pulse_log",
            "probe",
            "starfield",
            "plasma",
            "opsec",
        ] {
            let path = format!("tests/fixtures/{kind}-{width}x{height}.txt");
            let actual = fixture(width, height, kind);
            if std::env::var_os("UPDATE_SCREEN_FIXTURES").is_some() {
                std::fs::write(&path, &actual).unwrap();
            }
            assert_eq!(actual, std::fs::read_to_string(&path).unwrap(), "{path}");
        }
    }
}
#[test]
fn all_screens_tolerate_tiny_terminals() {
    for (width, height) in [
        (0, 0),
        (1, 0),
        (0, 1),
        (1, 1),
        (8, 3),
        (19, 7),
        (40, 12),
        (39, 35),
        (54, 18),
        (300, 80),
    ] {
        for kind in [
            "dashboard",
            "picker",
            "commands",
            "scope",
            "system",
            "system-cpu",
            "system-memory",
            "system-gpu",
            "system-io",
            "system-tasks",
            "weather",
            "weather_radar",
            "seismology",
            "solar",
            "settings",
            "fullscreen",
            "inspector",
            "help",
            "satellites",
            "flights",
            "threats",
            "global_threats",
            "stocks",
            "moon",
            "pulse_log",
            "probe",
            "opsec",
        ] {
            fixture(width, height, kind);
        }
    }
}

#[test]
fn fullscreen_dedicated_pages_render_at_wide_and_ultrawide() {
    for (width, height) in [(160, 50), (240, 45)] {
        for kind in [
            "stocks",
            "threats",
            "global_threats",
            "moon",
            "pulse_log",
            "probe",
            "weather",
        ] {
            let rendered = fixture(width, height, kind);
            assert!(!rendered.trim().is_empty(), "{kind} {width}x{height}");
        }
    }
    let stocks = fixture(160, 50, "stocks");
    assert!(stocks.contains("MARKET DESK"));
    assert!(stocks.contains("RELATIVE PERFORMANCE"));
    let threats = fixture(240, 45, "threats");
    assert!(threats.contains("GLOBAL THREAT FLOWS"));
    assert!(threats.contains("LIVE PACKET TELEMETRY"));
    assert!(!threats.contains("BALLISTIC"));
    assert!(threats.contains("HOST"));
    let radar = fixture(160, 50, "weather_radar");
    assert!(radar.contains("2D RADAR"));
    assert!(radar.contains("3D GLOBE"));
    assert!(radar.contains("Mercator"));
    assert!(radar.contains("MIAMI"));
    let moon = fixture(160, 50, "moon");
    assert!(moon.contains("LUNAR OBSERVATORY"));
    let pulse = fixture(160, 50, "pulse_log");
    assert!(pulse.contains("LIVE SPECTRUM"));
    let probe = fixture(160, 50, "probe");
    assert!(probe.contains("PROBE DIAGNOSTICS"));
    let weather = fixture(160, 50, "weather");
    assert!(weather.contains("ALL STATIONS"));
    let sats = fixture(160, 50, "satellites");
    assert!(sats.contains("SAT RECON"));
    assert!(sats.contains("TARGET DOSSIER"));
    let flights = fixture(160, 50, "flights");
    assert!(flights.contains("FLIGHT TELEMETRY DOSSIER"));
    assert!(flights.contains("F Search  A/D Proj"));
    assert!(flights.contains("[F] SEARCH"));
    assert!(flights.contains("Mercator"));
    assert!(flights.contains("Ortho 3D"));
    let starfield = fixture(160, 50, "starfield");
    assert!(starfield.contains("Deep"));
    assert!(starfield.contains("Galaxy"));
    assert!(starfield.contains("Warp"));
    let matrix = fixture(160, 50, "matrix");
    assert!(matrix.contains("Classic"));
    assert!(matrix.contains("Binary"));
    assert!(matrix.contains("Ghost"));
    let dash = fixture(160, 50, "dashboard");
    assert!(dash.contains("OHLC"));
    assert!(dash.contains("AUDIO ANALYZER"));
    assert!(dash.contains("RECON"));
    let scope = fixture(160, 50, "scope");
    assert!(scope.contains("Waterfall"));
    assert!(scope.contains("Radial"));
    assert!(scope.contains("3D Wave"));
}

#[test]
fn themes_layouts_and_new_modes_render_deterministically() {
    for theme in cybercenter::palette::ThemeId::ALL {
        let mut state = view();
        state.config.theme = theme;
        state.config.crt_scanlines = true;
        state.capacity = 12;
        let mut a = Terminal::new(TestBackend::new(160, 50)).unwrap();
        let mut b = Terminal::new(TestBackend::new(160, 50)).unwrap();
        a.draw(|f| draw(f, &state, &BTreeMap::new())).unwrap();
        b.draw(|f| draw(f, &state, &BTreeMap::new())).unwrap();
        assert_eq!(a.backend().buffer(), b.backend().buffer());
    }
    let mut state = view();
    state.capacity = 12;
    for layout in [
        cybercenter::layout::DeskLayout::ControlDesk,
        cybercenter::layout::DeskLayout::CommandGrid,
        cybercenter::layout::DeskLayout::DualScope,
        cybercenter::layout::DeskLayout::Cinema,
    ] {
        state.config.dashboards[0].layout = layout;
        let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
        term.draw(|f| draw(f, &state, &BTreeMap::new())).unwrap();
    }
}

#[test]
fn telemetry_all_six_pages_and_modes_render() {
    let ov = fixture(160, 50, "system");
    assert!(ov.contains("CORE MATRIX"));
    assert!(ov.contains("GPU 0"));
    assert!(ov.contains("NETWORK STREAM"));
    let cpu = fixture(160, 50, "system-cpu");
    assert!(cpu.contains("BLADES"));
    assert!(cpu.contains("BUSIEST PROCESSES"));
    let mem = fixture(160, 50, "system-memory");
    assert!(mem.contains("MEMORY ARCHITECTURE"));
    assert!(mem.contains("KERNEL MEMORY LEDGER"));
    assert!(mem.contains("TOP MEMORY CONSUMERS"));
    let gpu = fixture(160, 50, "system-gpu");
    assert!(gpu.contains("GPU 1/2"));
    assert!(gpu.contains("HARDWARE SENSORS"));
    assert!(gpu.contains("GPU ROSTER"));
    let io = fixture(160, 50, "system-io");
    assert!(io.contains("NETWORK INTERFACES"));
    assert!(io.contains("BLOCK DEVICES"));
    assert!(io.contains("STORAGE MOUNTS"));
    let tasks = fixture(160, 50, "system-tasks");
    assert!(tasks.contains("PROCESS CONTROL"));
    assert!(tasks.contains("SELECTED PROCESS"));
    assert!(tasks.contains("Interrupts"));
}

fn decode_b64(input: &str) -> Vec<u8> {
    let val = |b: u8| match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    for chunk in input.as_bytes().chunks(4) {
        let a = val(chunk[0]).unwrap();
        let b = val(chunk[1]).unwrap();
        out.push((a << 2) | (b >> 4));
        if let Some(c) = chunk.get(2).and_then(|&x| val(x)) {
            out.push((b << 4) | (c >> 2));
            if let Some(d) = chunk.get(3).and_then(|&x| val(x)) {
                out.push((c << 6) | d);
            }
        }
    }
    out
}

fn parse_shm_placements(wire: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    for seg in wire.split("\x1b_G").skip(1) {
        let Some(body) = seg.split("\x1b\\").next() else {
            continue;
        };
        let Some((hdr, payload)) = body.split_once(';') else {
            continue;
        };
        if !hdr.contains("a=T,t=s,f=32,") {
            continue;
        }
        let mut w = 0usize;
        let mut h = 0usize;
        for kv in hdr.split(',') {
            if let Some(v) = kv.strip_prefix("s=") {
                w = v.parse().unwrap();
            } else if let Some(v) = kv.strip_prefix("v=") {
                h = v.parse().unwrap();
            }
        }
        let name = String::from_utf8(decode_b64(payload)).unwrap();
        out.push((w, h, name));
    }
    out
}

#[cfg(target_os = "macos")]
fn read_shm_payload(name: &str) -> std::io::Result<Vec<u8>> {
    let c_name = std::ffi::CString::new(name).unwrap();
    let fd = unsafe { libc::shm_open(c_name.as_ptr(), libc::O_RDONLY, 0 as libc::c_uint) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut st) } != 0 {
        let err = std::io::Error::last_os_error();
        unsafe { libc::close(fd) };
        return Err(err);
    }
    let len = usize::try_from(st.st_size).unwrap_or(0);
    let ptr = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ,
            libc::MAP_SHARED,
            fd,
            0,
        )
    };
    if ptr == libc::MAP_FAILED {
        let err = std::io::Error::last_os_error();
        unsafe { libc::close(fd) };
        return Err(err);
    }
    let out = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec() };
    unsafe {
        let _ = libc::munmap(ptr, len);
        libc::close(fd);
    }
    Ok(out)
}

#[cfg(not(target_os = "macos"))]
fn read_shm_payload(name: &str) -> std::io::Result<Vec<u8>> {
    std::fs::read(format!("/dev/shm{name}"))
}

fn verify_shm_frame(wire: &str, min_slots: usize, label: &str) {
    let placements = parse_shm_placements(wire);
    assert!(
        placements.len() >= min_slots,
        "{label}: expected >={min_slots} GPU slots, got {}",
        placements.len()
    );
    for (pw, ph, name) in placements {
        let bytes =
            read_shm_payload(&name).unwrap_or_else(|e| panic!("{label} missing {name}: {e}"));
        let expected = pw * ph * 4;
        // Darwin rounds POSIX shm `st_size` up to the VM page size (16 KiB on Apple Silicon).
        #[cfg(target_os = "macos")]
        assert!(
            bytes.len() >= expected,
            "{label} {name}: got {} < {expected}",
            bytes.len()
        );
        #[cfg(not(target_os = "macos"))]
        assert_eq!(bytes.len(), expected);
        let pixels = &bytes[..expected];
        let first: [u8; 4] = pixels[..4].try_into().unwrap();
        assert!(
            pixels.as_chunks::<4>().0.iter().any(|&px| px != first),
            "{label} {name} rendered blank solid color"
        );
    }
}

#[cfg_attr(
    target_os = "windows",
    ignore = "POSIX shared memory is unavailable on Windows"
)]
#[test]
fn control_wall_kitty_shm_keeps_all_widgets_intact() {
    #[cfg(not(target_os = "macos"))]
    if !std::path::Path::new("/dev/shm").is_dir() {
        return;
    }
    use cybercenter::holo::kitty::{
        GpuCaps, GpuMode, cleanup_on_exit, flush_pending, set_runtime_caps,
    };
    use cybercenter::layout::DeskLayout;
    set_runtime_caps(GpuCaps {
        mode: GpuMode::KittyShm,
        cell_w: 10,
        cell_h: 20,
    });
    let cases = [
        (160, 50, DeskLayout::ControlDesk, 3, 6, 4),
        (160, 50, DeskLayout::ControlDesk, 5, 8, 5),
        (160, 50, DeskLayout::CommandGrid, 3, 7, 3),
        (240, 65, DeskLayout::CommandGrid, 5, 10, 5),
    ];
    for (w, h, layout, sel, min_cold, min_warm) in cases {
        let mut state = view();
        // Keep host telemetry in the sixth grid cell when cycling from Wireframe.
        if layout == DeskLayout::CommandGrid {
            state
                .config
                .set_channel_disabled(cybercenter::scenes::Kind::Seismology, true);
        }
        state.selected = sel;
        state.config.dashboards[0].layout = layout;
        state.capacity = cybercenter::ui::capacity(w, h);
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        let empty = BTreeMap::new();
        for frame_i in 0..4u64 {
            state.tick += 1;
            term.draw(|f| draw(f, &state, &empty)).unwrap();
            let mut wire = Vec::new();
            flush_pending(&mut wire).unwrap();
            let min_slots = if frame_i == 0 { min_cold } else { min_warm };
            let label = format!("{w}x{h} {layout:?} sel={sel} frame={frame_i}");
            verify_shm_frame(&String::from_utf8(wire).unwrap(), min_slots, &label);
        }
        let mut sink = Vec::new();
        cleanup_on_exit(&mut sink);
    }
    set_runtime_caps(GpuCaps::default());
}

#[test]
fn opsec_all_six_views_render_across_modes_and_themes() {
    use cybercenter::{opsec::OpsecMode, palette::ThemeId, scenes::Kind};
    let empty = BTreeMap::new();
    for mode in OpsecMode::ALL {
        for (w, h, theme, ascii) in [
            (80, 24, ThemeId::PhosphorMint, false),
            (160, 50, ThemeId::CrimsonOps, false),
            (220, 55, ThemeId::ArcticRadar, false),
            (80, 24, ThemeId::AmberCrt, true),
        ] {
            let mut state = view();
            state.config.theme = theme;
            state.ascii = ascii;
            state.screen = Screen::Fullscreen;
            state.config.dashboards[0].widgets[4].kind = Kind::Opsec;
            let id = state.widget().id.clone();
            let ctrl = state.opsec_ctrls.entry(id).or_default();
            ctrl.mode = mode;
            ctrl.trigger_strike(118);
            state.tick = 122;
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| draw(f, &state, &empty)).unwrap();
            let buf = term.backend().buffer();
            if ascii {
                assert!(
                    buf.content.iter().all(|c| c.symbol().is_ascii()),
                    "{mode:?} {w}x{h} emitted non-ASCII"
                );
            }
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(text.contains("OPSEC MAINFRAME"));
            assert!(text.contains("OPS/s"));
        }
    }
}

#[test]
fn global_threats_all_sections_render_across_sizes_and_themes() {
    use cybercenter::{global_threats::GlobalThreatView, palette::ThemeId, scenes::Kind};
    let empty = BTreeMap::new();
    for gview in GlobalThreatView::ALL {
        for (w, h, theme, ascii) in [
            (80, 24, ThemeId::PhosphorMint, false),
            (160, 50, ThemeId::AmberCrt, false),
            (220, 55, ThemeId::CrimsonOps, false),
            (100, 32, ThemeId::ArcticRadar, true),
        ] {
            let mut state = view();
            state.config.theme = theme;
            state.ascii = ascii;
            state.screen = Screen::Fullscreen;
            state.config.dashboards[0].widgets[4].kind = Kind::GlobalThreats;
            let id = state.widget().id.clone();
            state.global_threat_ctrls.entry(id).or_default().view = gview;
            state.tick = 110;
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| draw(f, &state, &empty)).unwrap();
            let buf = term.backend().buffer();
            if ascii {
                assert!(
                    buf.content.iter().all(|c| c.symbol().is_ascii()),
                    "{gview:?} {w}x{h} emitted non-ASCII"
                );
            }
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(text.contains("GLOBAL THREATS"));
        }
    }
}

#[test]
fn slim_holocore_top_bar_mounts_flush_and_settings_exposes_top_bar() {
    use cybercenter::layout::HitTarget;
    // Default new-user top bar has no triangle, shifts left, and starts WITHOUT the usage row.
    let desk_wide = fixture(160, 50, "dashboard");
    let wide_lines: Vec<&str> = desk_wide.lines().collect();
    assert!(
        wide_lines[0].starts_with("▌CYBERCENTER"),
        "expected flush-left brand without triangle on row 0: {}",
        wide_lines[0]
    );
    assert!(
        !wide_lines[0].contains('◢'),
        "triangle must be removed: {}",
        wide_lines[0]
    );
    assert!(
        wide_lines[1].contains('┌') || wide_lines[1].contains('┏'),
        "expected default 1-row bar without usage row: {}",
        wide_lines[1]
    );

    // Enabling usage HUD toggles cleanly to the 2-row usage layout with zero checkmark glyphs.
    let mut ai_state = view();
    ai_state.config.top_bar.ai_usage = true;
    ai_state.capacity = cybercenter::ui::capacity(160, 50);
    let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
    term.draw(|f| draw(f, &ai_state, &BTreeMap::new())).unwrap();
    let buf = term.backend().buffer();
    let r1: String = (0..160).map(|x| buf[(x, 1)].symbol()).collect();
    let r2: String = (0..160).map(|x| buf[(x, 2)].symbol()).collect();
    assert!(r1.contains("Pri") && r1.contains("runs/24h"), "row 1: {r1}");
    assert!(!r1.contains('✓') && !r1.contains('✕'), "tofu glyph: {r1}");
    assert!(
        r2.contains('┌') || r2.contains('┏'),
        "row 2 not flush: {r2}"
    );

    let desk_narrow = fixture(80, 24, "dashboard");
    let narrow_lines: Vec<&str> = desk_narrow.lines().collect();
    assert!(
        narrow_lines[0].starts_with("▌CYBER") && narrow_lines[0].contains("Control wall"),
        "expected flush top bar on row 0 at 80x24: {}",
        narrow_lines[0]
    );
    assert!(
        narrow_lines[1].contains('┌') || narrow_lines[1].contains('┏'),
        "expected 1-row top bar at 80x24: {}",
        narrow_lines[1]
    );
    let settings_wide = fixture(160, 50, "settings");
    assert!(settings_wide.contains("Top Bar"));

    // Tour/Lock toggle pill registers on Weather Radar, Air Traffic, Orbital, Seismology, Global Threats, Weather & Stocks.
    let mut click_state = view();
    click_state.screen = Screen::Fullscreen;
    for index in [0usize, 1, 2, 6, 7, 9, 10] {
        click_state.selected = index;
        let (_, hits) = rendered(&click_state);
        assert!(
            hits.contains(&HitTarget::ToggleTour),
            "channel index {index} missing clickable ToggleTour pill"
        );
    }
}

#[test]
fn coastal_demo_keeps_comparison_labels_at_both_sizes() {
    let narrow = fixture(45, 20, "coastal");
    assert!(narrow.contains("24h ago"));
    assert!(!narrow.contains("FORECAST >"));
    for (width, height) in [(80, 24), (160, 50)] {
        let screen = fixture(width, height, "coastal");
        for expected in [
            "COASTAL SIGNAL",
            "San Francisco / DEMO",
            "m MLLW",
            "DELTA",
            "TIDE dotted",
            "FORECAST >",
            "+12h",
        ] {
            assert!(
                screen.contains(expected),
                "missing {expected} at {width}x{height}:\n{screen}"
            );
        }
    }
}

#[test]
fn grid_pulse_tells_demo_intensity_and_fuel_mix_apart_at_both_sizes() {
    for (w, h) in [(80, 24), (160, 50)] {
        let screen = fixture(w, h, "grid_pulse");
        for label in [
            "GRID PULSE",
            "GREAT BRITAIN / DEMO",
            "gCO2/kWh",
            "LOW 2h",
            "GENERATION MIX",
            "CARBON FORECAST",
        ] {
            assert!(
                screen.contains(label),
                "missing {label} at {w}x{h}:\n{screen}"
            );
        }
    }
}

#[test]
fn stale_grid_screen_preserves_chart_without_recommending_a_window() {
    use cybercenter::model::{GridPeriod, GridReport, Snapshot};
    let mut state = view();
    state.mode = Mode::Live;
    state.screen = Screen::Fullscreen;
    state.config.dashboards[0].widgets[state.selected].kind = cybercenter::scenes::Kind::GridPulse;
    let now = state.clock() / 1800 * 1800;
    let periods = (0..8)
        .map(|i| GridPeriod {
            start: now + i * 1800,
            actual: None,
            forecast: Some(110),
        })
        .collect();
    let snap = Snapshot {
        fetched: now,
        grid: Some(std::sync::Arc::new(GridReport {
            periods,
            intensity_cached: true,
            ..GridReport::default()
        })),
        ..Snapshot::default()
    };
    let sources = BTreeMap::from([(format!("{}:grid", state.widget().id), snap)]);
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| draw(f, &state, &sources)).unwrap();
    let text: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(text.contains("CACHED 110"), "{text}");
    assert!(text.contains("Forecast stale"));
    assert!(text.contains("CARBON FORECAST"));
    assert!(!text.contains("LOW 2h"));
}

#[test]
fn river_gauge_separates_flow_and_height_in_fullscreen() {
    for (w, h) in [(80, 24), (160, 50)] {
        let screen = fixture(w, h, "river_gauge");
        for label in [
            "RIVER GAUGE",
            "POTOMAC / LITTLE FALLS / DEMO",
            "FLOW",
            "HEIGHT",
            "STREAMFLOW (cfs)",
            "GAUGE HEIGHT (ft)",
        ] {
            assert!(
                screen.contains(label),
                "missing {label} at {w}x{h}:\n{screen}"
            );
        }
    }
}

#[test]
fn air_quality_renders_city_comparison_and_labeled_forecast() {
    for (w, h) in [(80, 24), (160, 50)] {
        let screen = fixture(w, h, "air_quality");
        for label in [
            "AIR QUALITY",
            "DEMO / MODELED AIR",
            "San Francisco",
            "London",
            "Tokyo",
            "US AQI FORECAST",
            "PM2.5",
        ] {
            assert!(
                screen.contains(label),
                "missing {label} at {w}x{h}:\n{screen}"
            );
        }
    }
}

#[test]
fn widget_search_matches_terms_in_feed_descriptions() {
    use cybercenter::scenes::Kind;
    assert_eq!(
        cybercenter::ui::picker_items("USGS river"),
        vec![Kind::RiverGauge]
    );
    assert_eq!(
        cybercenter::ui::picker_items("US AQI"),
        vec![Kind::AirQuality]
    );
    assert_eq!(
        cybercenter::ui::picker_items("air pollution"),
        vec![Kind::AirQuality]
    );
    assert!(cybercenter::ui::picker_items("noaa tides nonexistent").is_empty());
}

#[test]
fn live_widget_picker_can_preview_simulated_data_without_using_it_in_the_widget() {
    let mut state = view();
    state.mode = Mode::Live;
    state.screen = Screen::Picker {
        query: "USGS river".into(),
        cursor: 0,
    };
    let (preview, _) = rendered(&state);
    assert!(preview.contains("DEMO PREVIEW"), "{preview}");
    assert!(preview.contains("POTOMAC / LITTLE FALLS / DEMO"));

    state.screen = Screen::Fullscreen;
    state.config.dashboards[0].widgets[state.selected].kind = cybercenter::scenes::Kind::RiverGauge;
    let (installed, _) = rendered(&state);
    assert!(installed.contains("Waiting for USGS gauge"));
    assert!(!installed.contains("POTOMAC / LITTLE FALLS / DEMO"));
}

#[test]
fn picker_prefers_loaded_live_data_to_a_demo_preview() {
    use cybercenter::model::{RiverReport, RiverSample, Snapshot};
    let mut state = view();
    state.mode = Mode::Live;
    state.config.dashboards[0].widgets[state.selected].kind = cybercenter::scenes::Kind::RiverGauge;
    state.screen = Screen::Picker {
        query: "USGS river".into(),
        cursor: 0,
    };
    let t = state.clock();
    let snap = Snapshot {
        river: Some(std::sync::Arc::new(RiverReport {
            site: "USGS-01491000".into(),
            start: t - 86400,
            end: t,
            flow: vec![RiverSample {
                time: t,
                value: 123.0,
                provisional: false,
            }],
            height: vec![],
        })),
        ..Snapshot::default()
    };
    let sources = BTreeMap::from([(format!("{}:river", state.widget().id), snap)]);
    let (preview, _) = rendered_from(&state, &sources);
    assert!(preview.contains("USGS-01491000"));
    assert!(preview.contains("FLOW 123.00"));
    assert!(!preview.contains("DEMO PREVIEW"));
}

#[test]
fn status_deck_in_demo_distinguishes_degradation_and_maintenance() {
    for (width, height) in [(45, 20), (80, 24), (160, 50)] {
        let screen = fixture(width, height, "status_deck");
        for label in [
            "STATUS DECK",
            "DEMO / PROVIDER STATUS",
            "GitHub",
            "Cloudflare",
            "npm",
            "OPERATIONAL",
            "DEGRADED",
            "MAINTENANCE",
        ] {
            assert!(
                screen.contains(label),
                "{width}x{height} missing {label}:\n{screen}"
            );
        }
    }
}

#[test]
fn status_deck_does_not_present_expired_or_missing_reports_as_operational() {
    use cybercenter::{
        model::{DeclaredStatus, ServiceId, ServiceReading, Snapshot, now},
        scenes::Kind,
    };
    let mut state = view();
    state.mode = Mode::Live;
    state.screen = Screen::Fullscreen;
    let widget = &mut state.config.dashboards[0].widgets[4];
    widget.kind = Kind::StatusDeck;
    let key = format!("{}:service-status", widget.id);
    let empty = rendered(&state).0;
    assert!(empty.contains("WAITING"));
    assert!(!empty.contains("OPERATIONAL"));
    let rows = vec![
        ServiceReading {
            id: ServiceId::GitHub,
            state: DeclaredStatus::Operational,
            description: String::new(),
            checked: now().saturating_sub(4800),
            cached: true,
        },
        ServiceReading {
            id: ServiceId::Cloudflare,
            state: DeclaredStatus::Degraded,
            description: "Provider report".into(),
            checked: now().saturating_sub(780),
            cached: true,
        },
    ];
    let snapshot = Snapshot {
        service_status: Some(std::sync::Arc::new(rows)),
        ..Snapshot::default()
    };
    let (screen, _) = rendered_from(&state, &BTreeMap::from([(key, snapshot)]));
    for label in [
        "UPSTREAM / STATUS PAGES",
        "EXPIRED",
        "CACHED 13m",
        "UNAVAILABLE",
        "DEGRADED",
    ] {
        assert!(screen.contains(label), "Missing {label}");
    }
    assert!(!screen.contains("OPERATIONAL"));
}

#[test]
fn wave_watch_keeps_observations_and_units_visible_at_two_sizes() {
    for (w, h) in [(44, 18), (80, 24), (160, 50)] {
        let r = fixture(w, h, "wave_watch");
        for text in [
            "WAVE WATCH",
            "DEMO / 46026",
            "WAVE HEIGHT",
            "PERIOD 13s",
            "FROM 282 degT",
            "Last poll",
        ] {
            assert!(r.contains(text), "At {w}x{h}: missing {text}\n{r}");
        }
    }
}

#[test]
fn a_failed_first_fetch_is_not_presented_as_loading() {
    use cybercenter::{
        model::{Snapshot, WaveReport, WaveSample, now},
        scenes::Kind,
    };
    let mut state = view();
    state.mode = Mode::Live;
    state.screen = Screen::Dashboard;
    let widget = &mut state.config.dashboards[0].widgets[4];
    widget.kind = Kind::WaveWatch;
    let key = format!("{}:wave", widget.id);
    let (waiting, _) = rendered(&state);
    assert!(waiting.contains("[WAIT]"));
    let failed = Snapshot {
        error: Some("NOAA buoy request timed out".into()),
        ..Snapshot::default()
    };
    let (error, _) = rendered_from(&state, &BTreeMap::from([(key.clone(), failed.clone())]));
    assert!(error.contains("[ERROR]"));
    assert!(error.contains("NOAA buoy request timed out"));
    let mut hours = [None; 24];
    hours[23] = Some(WaveSample {
        time: now().saturating_sub(300),
        meters: 2.1,
        dom_period: Some(14.0),
        from_deg: Some(283),
    });
    let cached = Snapshot {
        wave: Some(std::sync::Arc::new(WaveReport {
            station: "46026".into(),
            hours,
        })),
        ..failed
    };
    let (retained, _) = rendered_from(&state, &BTreeMap::from([(key, cached)]));
    assert!(retained.contains("[CACHED]"));
    assert!(retained.contains("WAVE HEIGHT 2.1 m"));
}

#[test]
fn yield_curve_preserves_dates_yield_units_and_spread_signs() {
    for (width, height) in [(44, 18), (80, 24), (160, 50)] {
        let screen = fixture(width, height, "yield_curve");
        for label in [
            "YIELD CURVE",
            "DEMO / 2026-10-01",
            "2Y 3.48%",
            "10Y 4.02%",
            "10Y - 2Y  +54 bp",
            "Prior report 2026-09-30",
        ] {
            assert!(
                screen.contains(label),
                "{width}x{height} missing {label}:\n{screen}"
            );
        }
    }
}

#[test]
fn status_deck_demo_shows_only_selected_providers() {
    let mut state = view();
    state.screen = Screen::Fullscreen;
    let widget = &mut state.config.dashboards[0].widgets[state.selected];
    widget.kind = cybercenter::scenes::Kind::StatusDeck;
    widget.status_services = vec!["Docker".into(), "OpenAI".into()];
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal
        .draw(|f| draw(f, &state, &BTreeMap::new()))
        .unwrap();
    let shown: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(shown.contains("DEMO / PROVIDER STATUS"));
    assert!(shown.contains("Docker") && shown.contains("OpenAI"));
    assert!(!shown.contains("Cloudflare") && !shown.contains("GitHub"));
}

#[test]
fn release_radar_keeps_versions_visible_without_claiming_demo_is_live() {
    for (w, h) in [(44, 18), (80, 24), (160, 50)] {
        let screen = fixture(w, h, "release_radar");
        for label in [
            "RELEASE RADAR",
            "DEMO / STABLE RELEASES",
            "masterhej/whodis",
            "masterhej/stratacat",
            "masterhej/cybercenter",
            "masterhej/aeris",
            "sample-v1.0",
        ] {
            assert!(screen.contains(label), "{w}x{h} missing {label}\n{screen}");
        }
    }
}
