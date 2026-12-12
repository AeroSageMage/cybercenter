# Living Observatory — Foundational Design

**Date:** 2026-12-11
**Council Session:** `1c480ca1eca346f3` (`gemini-neon-xhigh` + `swe-2-1-high`)
**Target:** Cybercenter (`/home/user/Documents/CODE/ispeakleet`)

## Vision

Elevate Cybercenter from twelve isolated phosphor-green panels on a rigid layout into a **Living Observatory**: an interconnected, signal-reactive, multi-layout, mouse-tactile, scientifically enriched terminal mission-control desk—preserving zero new crate dependencies, zero runtime subprocesses, deterministic `--demo` rendering, full `--ascii` / `--reduced-color` compliance, and `./scripts/check.sh` (including Lizard 1.17.31 cyclomatic complexity ≤ 10 across `src/` and `tests/`).

## Architecture (Four Interlocking Planes)

1. **Render & Shader Plane (`src/palette.rs`, `src/theme.rs`, `src/fx.rs`)**
   - 5 runtime switchable CRT palettes (`PhosphorMint`, `AmberCrt`, `ArcticRadar`, `CrimsonOps`, `Ultraviolet`) applied via a scoped `Palette` with zero global mutation leaks.
   - `tachyonfx 0.25.2` `FxEngine` driving bounded, deterministic transitions (boot sweep, dashboard/layout/theme sweep, focus fade, anomaly border pulse) and an optional odd-row CRT scanline shader.
   - Authoritative final pass in `ui::finish_display`: `reduced_color` matches the active `Palette` and `asciiize` runs strictly last.

2. **Fixed-Memory Signal & World-Pulse Plane (`src/dsp.rs`, `src/signals.rs`, `src/pulse_view.rs`)**
   - Zero-allocation 512-pt radix-2 FFT (`16 kHz`, `Δf = 31.25 Hz`) producing 64 log-spaced spectrum bins, gravity peak-hold caps, bass/mid/treble envelopes, and FPS-independent spectral-flux beat detection.
   - Unified `SignalBus` blackboard combining audio DSP, host vitality (`0.45 CPU + 0.25 mem + 0.20 PSI + 0.10 I/O`), space weather, and cross-feed hysteresis anomaly rules into a fixed 64-entry `Copy` `PulseRing`.
   - Drives reactive visuals (Wireframe `HarmonicSphere`, `Plasma`, `Starfield`, `Matrix`), a cached World-Pulse ticker bar, and a new `Kind::PulseLog` event stream channel.
   - Privacy-first live capture: microphone stays strictly scope-only; speaker monitor (`@DEFAULT_MONITOR@`) captures when scope is visible or `audio_reactive` is enabled on a reactive view, seamlessly blending in host vitality when audio is silent.

3. **Multi-Layout Desk, Mouse Engine & 3D Mesh Lab (`src/ui/layout.rs`, `src/input.rs`, `src/mesh.rs`, `src/mesh/surfaces.rs`)**
   - Per-dashboard `DeskLayout`: `ControlDesk` (1+5 + rail), `CommandGrid` (equal multi-tile wall), `DualScope` (50/50 comparison), `Cinema` (minimal HUD).
   - Pure `LayoutPlan` emits a fixed `HitMap` used identically for rendering and mouse hit-testing (no coordinate drift).
   - Bounded event drain (up to 64 events/frame, coalescing drag & resize), paired `EnableMouseCapture`/`DisableMouseCapture` in `TerminalGuard` and panic hook, 350ms double-click fullscreen, scroll zoom/cycle, and drag-orbiting damped `OrbitCamera`.
   - Expanded 3D mesh library: `Trefoil`, `Torus`, `Mobius`, `Klein` (figure-8 immersion), `Lorenz` (2048-pt RK4 z-buffered 3D polyline + tracers), and `HarmonicSphere` (audio/vitality-reactive spherical harmonics), backed by reusable `MeshScratch`.

4. **Scientific Observatory, 3-Mode Scope & Custom Probe (`src/astro.rs`, `src/pass_radar.rs`, `src/scope.rs`, `src/providers/probe.rs`, `src/probe_view.rs`)**
   - `src/astro.rs` unifies solar ephemeris and GMST with the SGP4 Earth-fixed convention, powering UTC day/night terminator curves, cell-background night tinting, and northern/southern geomagnetic dipole Kp aurora ovals across both Orbital Globe and Airspace Mercator maps.
   - Observer horizon Pass Radar integrated as the 3rd view in `Satellites` (`V`: `Map -> Pass Radar -> List`), rendering a polar Az/El skyplot and upcoming AOS/TCA/max-elevation passes for the first configured city.
   - 3-mode `Signal Scope` (`←/→`): Waveform, 64-bar FFT Spectrum + peak-hold, and XY Lissajous (with 3-frame persistence trail and single-channel quadrature fallback).
   - Pure-Rust declarative HTTP/JSON `Kind::Probe` widget (`ProbeSpec` on `Widget` with `#[serde(default)]`): GET-only, dot/index path extraction, 256 KiB cap, 128-sample sparkline, warn/crit threshold pulses into `SignalBus`, and deterministic demo wave.

## Verification Strategy

- Unit tests per module covering FFT bin accuracy, spectral-flux beat & hysteresis non-spam, deterministic `tachyonfx` & palette/ASCII/monochrome invariants, `HitMap` geometry & mouse gestures, equinox subsolar/ENU math, JSON path extraction & local `TcpListener` probe fetching, and all 6 3D meshes.
- Full `./scripts/check.sh` (`cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all-targets`, Lizard 1.17.31 `-C 10`), updated deterministic screen fixtures, and headless PTY verification (`scripts/pty_check.py`).
