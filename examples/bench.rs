use cybercenter::{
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
    ui::{Screen, ViewState, draw},
};
use ratatui::{Terminal, backend::TestBackend};
use std::{collections::BTreeMap, time::Instant};

struct BenchConfig {
    mode: GpuMode,
    flush: bool,
    width: u16,
    height: u16,
    theme: ThemeId,
    filter: Option<String>,
    frames_override: Option<u64>,
}

struct Sample {
    name: String,
    cpu_us: f64,
    wall_us: f64,
    draw_us: f64,
    flush_us: f64,
    bytes_per_frame: usize,
}

struct BenchSink {
    bytes: usize,
    consume_shm: bool,
    pending: Vec<u8>,
}

impl BenchSink {
    fn new(consume_shm: bool) -> Self {
        Self {
            bytes: 0,
            consume_shm,
            pending: Vec::new(),
        }
    }

    fn drain_shm_aliases(&mut self) {
        if !self.consume_shm {
            return;
        }
        while let Some(rel) = self.pending.windows(3).position(|w| w == b"\x1b_G") {
            let start = rel + 3;
            let Some(end_rel) = self.pending[start..]
                .windows(2)
                .position(|w| w == b"\x1b\\")
            else {
                if rel > 0 {
                    self.pending.drain(..rel);
                }
                return;
            };
            let body = &self.pending[start..start + end_rel];
            if let Some(semi) = body.iter().position(|&b| b == b';') {
                let hdr = std::str::from_utf8(&body[..semi]).unwrap_or("");
                if hdr.contains("t=s")
                    && let Some(name) = decode_b64_ascii(&body[semi + 1..])
                {
                    #[cfg(all(unix, not(target_os = "macos")))]
                    {
                        let _ = std::fs::remove_file(format!("/dev/shm{name}"));
                    }
                    let _ = name;
                }
            }
            self.pending.drain(..start + end_rel + 2);
        }
        if self.pending.len() > 256 {
            let keep = self.pending.len().saturating_sub(4);
            self.pending.drain(..keep);
        }
    }
}

fn decode_b64_ascii(input: &[u8]) -> Option<String> {
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(b - b'0' + 52)),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(input.len());
    for g in input.as_chunks::<4>().0 {
        let a = val(g[0])?;
        let b = val(g[1])?;
        let c = val(g[2]).unwrap_or(0);
        let d = val(g[3]).unwrap_or(0);
        let n = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((n >> 16) & 255) as u8);
        if g[2] != b'=' {
            out.push(((n >> 8) & 255) as u8);
        }
        if g[3] != b'=' {
            out.push((n & 255) as u8);
        }
    }
    String::from_utf8(out).ok()
}

impl std::io::Write for BenchSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.bytes += buf.len();
        if self.consume_shm {
            self.pending.extend_from_slice(buf);
            self.drain_shm_aliases();
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn parse_config() -> BenchConfig {
    let mode = match std::env::var("BENCH_MODE").ok().as_deref() {
        Some("shm") => GpuMode::KittyShm,
        Some("direct") => GpuMode::KittyDirect,
        Some("unicode") => GpuMode::Disabled,
        _ if std::env::var_os("BENCH_GPU").is_some() => GpuMode::KittyDirect,
        _ => GpuMode::Disabled,
    };
    let flush = match std::env::var("BENCH_FLUSH").ok().as_deref() {
        Some("0" | "false" | "off") => false,
        Some(_) => true,
        None => mode != GpuMode::Disabled,
    };
    let (width, height) = std::env::var("BENCH_SIZE")
        .ok()
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or((160, 50));
    let theme = std::env::var("BENCH_THEME")
        .ok()
        .and_then(|k| ThemeId::from_key(&k))
        .unwrap_or(ThemeId::PhosphorMint);
    let filter = std::env::var("BENCH_FILTER").ok().filter(|s| !s.is_empty());
    let frames_override = std::env::var("BENCH_FRAMES")
        .ok()
        .and_then(|s| s.parse().ok());
    BenchConfig {
        mode,
        flush,
        width,
        height,
        theme,
        filter,
        frames_override,
    }
}

fn make_state(kind: Option<Kind>, theme: ThemeId, layout: DeskLayout) -> ViewState {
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
        orbit_cameras: Default::default(),
        tracking: Default::default(),
        audio: Default::default(),
        signals,
        ai_usage: Default::default(),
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

fn bench_state(name: &str, mut state: ViewState, cfg: &BenchConfig, frames: u64) -> Sample {
    let mut term = Terminal::new(TestBackend::new(cfg.width, cfg.height)).unwrap();
    let empty = BTreeMap::new();
    let mut warmup_sink = BenchSink::new(cfg.mode == GpuMode::KittyShm);
    for _ in 0..5 {
        state.tick += 1;
        term.draw(|f| draw(f, &state, &empty)).unwrap();
        if cfg.flush {
            let _ = flush_pending(&mut warmup_sink);
        }
    }
    let mut draw_ns = 0u128;
    let mut flush_ns = 0u128;
    let mut sink = BenchSink::new(cfg.mode == GpuMode::KittyShm);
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
        if cfg.flush {
            let f0 = Instant::now();
            let _ = flush_pending(&mut sink);
            flush_ns += f0.elapsed().as_nanos();
        }
    }
    let wall_us = start.elapsed().as_secs_f64() * 1e6 / frames as f64;
    let draw_us = draw_ns as f64 / 1e3 / frames as f64;
    let flush_us = flush_ns as f64 / 1e3 / frames as f64;
    let cpu_us = match (cpu0, cpu_ns()) {
        (Some(a), Some(b)) if b >= a => (b - a) as f64 / 1e3 / frames as f64,
        _ => wall_us,
    };
    let bytes_per_frame = sink.bytes / frames.max(1) as usize;
    println!(
        "{name:<18} wall {wall_us:7.1} us ({:5.0} fps) | draw {draw_us:7.1} us | flush {flush_us:6.1} us | cpu {cpu_us:7.1} us | {:>7} B",
        1e6 / wall_us.max(1.0),
        bytes_per_frame,
    );
    Sample {
        name: name.to_string(),
        cpu_us,
        wall_us,
        draw_us,
        flush_us,
        bytes_per_frame,
    }
}

fn build_cases(theme: ThemeId) -> Vec<(String, ViewState)> {
    let mut out = Vec::new();
    let add = |out: &mut Vec<(String, ViewState)>, name: &str, state: ViewState| {
        out.push((name.to_string(), state));
    };
    add(
        &mut out,
        "dashboard",
        make_state(None, theme, DeskLayout::ControlDesk),
    );
    add(
        &mut out,
        "command_grid",
        make_state(None, theme, DeskLayout::CommandGrid),
    );
    for (name, kind) in [
        ("wireframe", Kind::Wireframe),
        ("globe", Kind::Globe),
        ("satellites", Kind::Satellites),
        ("flights", Kind::Flights),
        ("threats", Kind::Threats),
        ("global_threats", Kind::GlobalThreats),
        ("stocks", Kind::Stocks),
        ("weather", Kind::Weather),
        ("solar", Kind::Solar),
        ("moon", Kind::Moon),
        ("scope", Kind::Scope),
        ("system", Kind::System),
        ("matrix", Kind::Matrix),
        ("plasma", Kind::Plasma),
        ("starfield", Kind::Starfield),
    ] {
        add(
            &mut out,
            name,
            make_state(Some(kind), theme, DeskLayout::ControlDesk),
        );
    }
    let mut lorenz = make_state(Some(Kind::Wireframe), theme, DeskLayout::ControlDesk);
    lorenz.config.dashboards[0].widgets[4].mesh = Mesh::Lorenz;
    add(&mut out, "wireframe-lorenz", lorenz);

    let mut radar2d = make_state(Some(Kind::WeatherRadar), theme, DeskLayout::ControlDesk);
    let rid = radar2d.widget().id.clone();
    radar2d.radar_ctrls.entry(rid).or_default().view = RadarView::Cyclone;
    add(&mut out, "radar-2d", radar2d);

    let mut radar3d = make_state(Some(Kind::WeatherRadar), theme, DeskLayout::ControlDesk);
    let rid = radar3d.widget().id.clone();
    radar3d.radar_ctrls.entry(rid).or_default().view = RadarView::Global;
    add(&mut out, "radar-3d", radar3d);

    let mut seis_all = make_state(Some(Kind::Seismology), theme, DeskLayout::ControlDesk);
    let sid = seis_all.widget().id.clone();
    seis_all.seismic_ctrls.entry(sid).or_default().view = SeismicView::All;
    add(&mut out, "seismology-all", seis_all);

    let mut seis_pl = make_state(Some(Kind::Seismology), theme, DeskLayout::ControlDesk);
    let sid = seis_pl.widget().id.clone();
    seis_pl.seismic_ctrls.entry(sid).or_default().view = SeismicView::Plates;
    add(&mut out, "seismology-plates", seis_pl);

    for (tag, mode) in [
        ("scope-waterfall", ScopeMode::Waterfall),
        ("scope-ribbon3d", ScopeMode::Ribbon3D),
    ] {
        let mut st = make_state(Some(Kind::Scope), theme, DeskLayout::ControlDesk);
        let id = st.widget().id.clone();
        st.scope_modes.insert(id, mode);
        add(&mut out, tag, st);
    }

    for (tag, mode) in [
        ("plasma-tiedye", PlasmaMode::TieDye),
        ("plasma-aurora", PlasmaMode::Aurora),
    ] {
        let mut st = make_state(Some(Kind::Plasma), theme, DeskLayout::ControlDesk);
        let id = st.widget().id.clone();
        st.plasma_modes.insert(id, mode);
        add(&mut out, tag, st);
    }

    let mut galaxy = make_state(Some(Kind::Starfield), theme, DeskLayout::ControlDesk);
    let id = galaxy.widget().id.clone();
    galaxy
        .starfield_modes
        .insert(id, StarfieldMode::SpiralGalaxy);
    add(&mut out, "starfield-galaxy", galaxy);

    for mode in OpsecMode::ALL {
        let mut st = make_state(Some(Kind::Opsec), theme, DeskLayout::ControlDesk);
        let id = st.widget().id.clone();
        st.opsec_ctrls.entry(id).or_default().mode = mode;
        let label = format!("opsec-{}", mode.label().to_ascii_lowercase());
        add(&mut out, &label, st);
    }
    out
}

fn main() {
    let cfg = parse_config();
    set_runtime_caps(GpuCaps {
        mode: cfg.mode,
        cell_w: 10,
        cell_h: 20,
    });
    let mut term = Terminal::new(TestBackend::new(cfg.width, cfg.height)).unwrap();
    for _ in 0..10 {
        term.draw(|_| {}).unwrap();
    }
    let t0 = Instant::now();
    for _ in 0..200 {
        term.draw(|_| {}).unwrap();
    }
    let floor_us = t0.elapsed().as_secs_f64() * 1e6 / 200.0;
    let mode_name = match cfg.mode {
        GpuMode::Disabled => "Unicode",
        GpuMode::KittyDirect => "KittyDirect",
        GpuMode::KittyShm => "KittyShm",
    };
    println!(
        "Bench {}x{} | mode={mode_name} | flush={} | theme={} | empty floor={floor_us:.1} us\n",
        cfg.width,
        cfg.height,
        cfg.flush,
        cfg.theme.short()
    );
    let frames = cfg
        .frames_override
        .unwrap_or(if cfg.mode == GpuMode::Disabled {
            100
        } else {
            30
        });
    let mut samples = Vec::new();
    for (name, state) in build_cases(cfg.theme) {
        if let Some(f) = &cfg.filter
            && !name.contains(f)
        {
            continue;
        }
        samples.push(bench_state(&name, state, &cfg, frames));
    }
    cleanup_on_exit(&mut std::io::sink());
    if !samples.is_empty() {
        let n = samples.len() as f64;
        let sum_wall: f64 = samples.iter().map(|s| s.wall_us).sum();
        let sum_draw: f64 = samples.iter().map(|s| s.draw_us).sum();
        let sum_flush: f64 = samples.iter().map(|s| s.flush_us).sum();
        let sum_cpu: f64 = samples.iter().map(|s| s.cpu_us).sum();
        let sum_bytes: usize = samples.iter().map(|s| s.bytes_per_frame).sum();
        let geomean = (samples.iter().map(|s| s.wall_us.max(1.0).ln()).sum::<f64>() / n).exp();
        let worst = samples
            .iter()
            .max_by(|a, b| a.wall_us.total_cmp(&b.wall_us))
            .unwrap();
        println!(
            "\nSUMMARY ({} scenes): mean wall {:7.1} us | geomean {:7.1} us | mean draw {:7.1} us | mean flush {:6.1} us | mean cpu {:7.1} us | avg {:>7} B",
            samples.len(),
            sum_wall / n,
            geomean,
            sum_draw / n,
            sum_flush / n,
            sum_cpu / n,
            sum_bytes / samples.len(),
        );
        println!(
            "WORST: {} wall {:.1} us (draw {:.1} us, flush {:.1} us)",
            worst.name, worst.wall_us, worst.draw_us, worst.flush_us
        );
    }
    if let Some(rss) = peak_rss_kib() {
        println!(
            "Peak RSS (VmHWM): {:.1} MiB ({rss} KiB)",
            rss as f64 / 1024.0
        );
    }
}
