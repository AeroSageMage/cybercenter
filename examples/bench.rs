use cybercenter::{
    config::Config,
    holo::kitty::{GpuCaps, GpuMode, set_runtime_caps},
    model::Mode,
    scenes::Kind,
    ui::{Screen, ViewState, draw},
};
use ratatui::{Terminal, backend::TestBackend};
use std::{collections::BTreeMap, time::Instant};

fn make_state(kind: Option<Kind>) -> ViewState {
    let mut config = Config::default();
    config.ensure_dashboards();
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
        tick: 30,
        seed: 42,
        selected: 4,
        secondary: 5,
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
        opsec_ctrls: Default::default(),
        global_threat_ctrls: Default::default(),
        seismic_ctrls: Default::default(),
        radar_ctrls: Default::default(),
        orbit_cameras: Default::default(),
        tracking: Default::default(),
        audio: Default::default(),
        signals,
    }
}

fn cpu_ns() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    s.split_whitespace().next()?.parse::<u64>().ok()
}

fn peak_rss_kib() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            return rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    None
}

fn bench_scene(name: &str, kind: Option<Kind>, frames: u64, _floor_us: f64) {
    let mut state = make_state(kind);
    let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
    let empty = BTreeMap::new();
    let flush_cache = std::env::var_os("BENCH_FLUSH").is_some();
    for _ in 0..5 {
        state.tick += 1;
        term.draw(|f| draw(f, &state, &empty)).unwrap();
        if flush_cache {
            let _ = cybercenter::holo::kitty::flush_pending(&mut std::io::sink());
        }
    }
    let mut draw_ns = 0u128;
    let cpu0 = cpu_ns();
    let start = Instant::now();
    for _ in 0..frames {
        state.tick += 1;
        term.draw(|f| {
            let t0 = Instant::now();
            draw(f, &state, &empty);
            draw_ns += t0.elapsed().as_nanos();
        })
        .unwrap();
        if flush_cache {
            let _ = cybercenter::holo::kitty::flush_pending(&mut std::io::sink());
        }
    }
    let full_us = start.elapsed().as_secs_f64() * 1e6 / frames as f64;
    let draw_us = draw_ns as f64 / 1e3 / frames as f64;
    let cpu_us = match (cpu0, cpu_ns()) {
        (Some(a), Some(b)) if b >= a => (b - a) as f64 / 1e3 / frames as f64,
        _ => full_us,
    };
    println!(
        "{name:<14} cpu {cpu_us:7.1} us ({:5.0} fps) | wall {full_us:7.1} us | draw {draw_us:6.1} us",
        1e6 / cpu_us.max(1.0)
    );
}

fn bench_opsec(frames: u64) {
    for mode in cybercenter::opsec::OpsecMode::ALL {
        let mut state = make_state(Some(Kind::Opsec));
        let id = state.widget().id.clone();
        state.opsec_ctrls.entry(id).or_default().mode = mode;
        let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
        let empty = BTreeMap::new();
        for _ in 0..5 {
            state.tick += 1;
            term.draw(|f| draw(f, &state, &empty)).unwrap();
        }
        let mut draw_ns = 0u128;
        let cpu0 = cpu_ns();
        let start = Instant::now();
        for _ in 0..frames {
            state.tick += 1;
            term.draw(|f| {
                let t0 = Instant::now();
                draw(f, &state, &empty);
                draw_ns += t0.elapsed().as_nanos();
            })
            .unwrap();
        }
        let full_us = start.elapsed().as_secs_f64() * 1e6 / frames as f64;
        let draw_us = draw_ns as f64 / 1e3 / frames as f64;
        let cpu_us = match (cpu0, cpu_ns()) {
            (Some(a), Some(b)) if b >= a => (b - a) as f64 / 1e3 / frames as f64,
            _ => full_us,
        };
        let label = format!("opsec-{}", mode.label().to_ascii_lowercase());
        println!(
            "{label:<14} cpu {cpu_us:7.1} us ({:5.0} fps) | wall {full_us:7.1} us | draw {draw_us:6.1} us",
            1e6 / cpu_us.max(1.0)
        );
    }
}

fn main() {
    let gpu = std::env::var_os("BENCH_GPU").is_some();
    if gpu {
        set_runtime_caps(GpuCaps {
            mode: GpuMode::KittyDirect,
            cell_w: 10,
            cell_h: 20,
        });
    }
    let mut term = Terminal::new(TestBackend::new(160, 50)).unwrap();
    for _ in 0..10 {
        term.draw(|_| {}).unwrap();
    }
    let t0 = Instant::now();
    for _ in 0..200 {
        term.draw(|_| {}).unwrap();
    }
    let floor_us = t0.elapsed().as_secs_f64() * 1e6 / 200.0;
    println!(
        "TestBackend 160x50 empty draw floor: {floor_us:.1} us/frame (mode={})\n",
        if gpu { "GPU PixelFb" } else { "Unicode" }
    );
    let frames = if gpu { 40 } else { 120 };
    let cases = [
        ("dashboard", None),
        ("wireframe", Some(Kind::Wireframe)),
        ("globe", Some(Kind::Globe)),
        ("satellites", Some(Kind::Satellites)),
        ("flights", Some(Kind::Flights)),
        ("threats", Some(Kind::Threats)),
        ("global_threats", Some(Kind::GlobalThreats)),
        ("stocks", Some(Kind::Stocks)),
        ("solar", Some(Kind::Solar)),
        ("moon", Some(Kind::Moon)),
        ("scope", Some(Kind::Scope)),
        ("system", Some(Kind::System)),
        ("plasma", Some(Kind::Plasma)),
        ("starfield", Some(Kind::Starfield)),
    ];
    for (name, kind) in cases {
        bench_scene(name, kind, frames, floor_us);
    }
    bench_opsec(frames);
    if let Some(rss) = peak_rss_kib() {
        println!(
            "\nPeak RSS (VmHWM): {:.1} MiB ({rss} KiB)",
            rss as f64 / 1024.0
        );
    }
}
