<div align="center">

<h1>C Y B E R C E N T E R</h1>

<p><strong>A native HiDPI Linux, macOS &amp; Windows terminal control wall.</strong><br>
Kitty GPU pixel graphics, keyless live global feeds (including NetAPI Compromised IPs + 2.5D Geo-Relief cartography), 6-page beyond-<code>btop</code> system telemetry, 6-view interactive holographic OPSEC Mainframe cyber-defense engine, real-time PipeWire/PulseAudio, Core Audio &amp; WASAPI DSP, and 29 live &amp; procedural channels — packed into one ~3–5 MiB native Rust binary.<br>
By <strong>ALEKSANDR ORESKIN</strong> &amp; <a href="https://cyberfracture.com"><strong>CYBERFRACTURE.COM</strong></a>.</p>

<p>
  <a href="https://github.com/masterhej/cybercenter/releases/latest/download/cybercenter-showcase.mp4"><img src="https://img.shields.io/badge/Showcase_Video-Watch_40s_1080p_Demo-00e5a0?style=for-the-badge&amp;logo=vlcmediaplayer&amp;logoColor=0b1114" alt="Watch 40s 1080p Showcase Video"></a>
  <a href="https://github.com/masterhej/cybercenter/releases/latest"><img src="https://img.shields.io/github/v/release/masterhej/cybercenter?style=for-the-badge&amp;color=38bdf8&amp;label=Release" alt="Latest Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MPL--2.0-8b5cf6?style=for-the-badge" alt="License MPL-2.0"></a>
</p>

<p>
  <a href="https://github.com/masterhej/cybercenter/releases"><img src="https://img.shields.io/github/downloads/masterhej/cybercenter/total?label=Downloads&amp;color=2dd4bf" alt="Total Downloads"></a>
  <img src="https://img.shields.io/badge/Rust-1.99%2B-f97316?logo=rust&amp;logoColor=white" alt="Rust 1.99+">
  <img src="https://img.shields.io/badge/Linux-x86__64%20%7C%20aarch64-22c55e?logo=linux&amp;logoColor=white" alt="Linux x86_64 and aarch64">
  <img src="https://img.shields.io/badge/macOS-Apple_Silicon%20%7C%20Intel-64748b?logo=apple&amp;logoColor=white" alt="macOS Apple Silicon and Intel">
  <img src="https://img.shields.io/badge/Windows-x86__64-0ea5e9?logo=windows&amp;logoColor=white" alt="Windows x86_64">
  <img src="https://img.shields.io/badge/Graphics-Kitty_GPU_%2B_Braille-06b6d4" alt="Kitty Graphics Protocol and Braille">
  <a href="https://cyberfracture.com"><img src="https://img.shields.io/badge/CYBERFRACTURE.COM-111827?style=flat" alt="CYBERFRACTURE.COM"></a>
</p>

<a href="docs/cybercenter-showcase.mp4">
  <img src="docs/reel-hero.webp" width="100%" alt="Cybercenter live animated showcase — Control Wall, 3D Wireframes, Orbital Sat Recon, ICBM Threat Radar, and Phosphor Theme Wipes">
</a>

<p>
  <sub>
    <strong><a href="docs/cybercenter-showcase.mp4">▶ Open full 40-second 1080p @ 30 FPS showcase video (with audio — in-repo MP4)</a></strong>
    &nbsp;·&nbsp;
    <a href="https://github.com/masterhej/cybercenter/releases/latest/download/cybercenter-showcase.mp4"><strong>Direct HD MP4 Download (Release)</strong></a>
    &nbsp;·&nbsp;
    Music: <em>Kuiperwave</em> (CYBER FRACTURE)
  </sub>
</p>

</div>

---

## Why Cybercenter?

Most terminal dashboards choose between **theatrical eye candy** (fake shell loops) or **plain text tables** (functional but flat). **Cybercenter** fuses both into a single deterministic Rust executable with its own bespoke dual-tier graphics engine (**HOLOCORE**):

| Pillar | What Cybercenter Ships |
| --- | --- |
| **HOLOCORE HiDPI GPU Engine** | Renders native-resolution RGBA32 pixel framebuffers directly into **Ghostty, Kitty, WezTerm, and Konsole** at `z=-1` (zero-copy POSIX `/dev/shm` on Linux and `shm_open` + `mmap` on macOS locally; streaming `f=24` direct over SSH and in WezTerm on Windows) with automatic razor-sharp 2×4 Braille, half-block, and `--ascii` fallback on **Windows Terminal**, `tmux`, or any terminal. |
| **Zero-Key Live Global Feeds** | Works immediately on first run with real keyless feeds: **Yahoo Finance** intraday OHLC candlesticks, **CelesTrak** SGP4 orbital mechanics, **OpenSky + automatic keyless `adsb.lol`** airspace radar, **NetAPI Compromised IPs (CC BY 4.0) + SANS ISC** global threat telemetry (~33.8k live IPs across 170+ countries, with Feodo fallback), **Open-Meteo** 7-day forecasts, and **NOAA SWPC** solar X-ray/Kp space weather. |
| **Beyond-`btop` 6-Page Telemetry** | Dedicated `Overview`, `Cores`, `Memory`, `GPU` (Linux AMD/Intel `drm`/`hwmon` + NVIDIA `nvidia-smi`; macOS Apple Silicon &amp; discrete `IOAccelerator`; Windows display registry + NVIDIA `nvidia-smi`), `Net & I/O`, and sortable interactive `Tasks` (`procfs` on Linux, Mach/`sysctl`/`libproc` on macOS, Win32/NT `NtQuerySystemInformation`/`GetIfTable2`/`ToolHelp32` on Windows). |
| **Real-Time Audio DSP Deck** | Live PipeWire / PulseAudio (Linux), Core Audio (macOS, with automatic BlackHole / Loopback / Soundflower monitor detection), and WASAPI (Windows, mic + Stereo Mix / VB-Cable / Voicemeeter loopback) capture powering a 7-mode analyzer (**Waveform, 512-pt FFT Spectrum, XY Phase Goniometer, 64-Band HDR Waterfall, 360° Polar Radar, VU+RTA, 3D Wave Terrain**) plus live cross-channel audio reactivity. |
| **6-View OPSEC Mainframe** | Select channel **14 OPSEC MAINFRAME** on the Control Wall (or launch `cybercenter --opsec` / open via `~` Commands) for a zero-allocation 6-view holographic cyber-defense showcase: **Gibson Holographic Mainframe Core** (layered translucent firewall data-cages + ICE interceptors + `[F] STRIKE` vertical EMP purge column), **3D Raycast Cyber-Maze Worm Hunt**, **4D Hyper-Pipes Immune System**, **Procedural Breach Terminal** (danger-red eruption → CRT glitch shear → flashing klaxon → live `█` cursor patching), **Holographic Kernel Memory Manifold & Ring-0 Privilege Torus (`0-Day`)**, and **3D Morphing Darknet Onion Trace** — with automatic theme-contrary danger colors (crimson on non-red palettes, electric cyan on `Crimson Ops`). |
| **One Native Binary, Zero Bloat** | Single stripped static Linux `musl` (~3.6–4.5 MiB), native macOS ARM64 Mach-O (~3.3 MiB), or native Windows x64 PE (`cybercenter.exe`) binary — zero third-party runtime dependencies, zero telemetry, private credential storage (`0600` on Unix, protected user-private ACL on Windows), and `strace`-verified zero network syscalls in `--demo` mode. |

---

## Live Motion Tour

### Orbital Mechanics, Global Airspace & ICBM Threat Intercept

<p align="center">
  <a href="docs/cybercenter-showcase.mp4">
    <img src="docs/reel-geospatial.webp" width="100%" alt="Cybercenter Orbital Objects with Tactical Sat Recon static lock, Air Traffic map projections, and Network Threats ICBM ballistic arcs">
  </a>
</p>

- **Orbital Objects (`SGP4`):** Propagates live CelesTrak TLE orbits over a rotating 3D orthographic Earth with pass radar, target dwell lock, and a top-right **Tactical SAT RECON** 3D spacecraft schematic + dossier card featuring randomized CRT static-acquisition transitions on every target switch (plus an abridged recon inset right inside the main Control Wall).
- **Air Traffic (6 Projections):** Live global aircraft vectors via OpenSky (or keyless `adsb.lol` automatic fallback) switchable on the fly across **Mercator**, **Equirectangular**, **Orthographic 3D**, **Azimuthal Polar**, **Mollweide**, and **Sinusoidal** map projections with centered target crosshairs.
- **Network Threats (ICBM Intercept):** Aspect-locked global ballistic threat radar plotting animated incoming threat arcs from live NetAPI compromised IP clusters and SANS ISC top attackers directly onto your configured observer location.
- **Global Threats (`09 GLOBAL THREATS` — 3-Section NetAPI Command Deck):** Directly below Network Threats, combining a **continuously rotating 3D World Threat Grid** (bounded SLERP arcs + front-hemisphere Orbital-style Threat PIP with 6 glitch-lock transitions + 1.0px chamfered cyber pointer), **2.5D Geo-Relief Cartography** (extruded holographic country slabs across 177 embedded Natural Earth country borders + dimmed neighbors + 3D regional threat spike pylons + docked Orbital PIP & razor-thin pointer rotating across countries), and a **flowing IP Analysis Stream + Periodic Random Deep Inspector** (`[F]` next target, `T` lock/unlock country, `D` / `V` switch view).

---

### Beyond-`btop` 6-Page System Telemetry

<p align="center">
  <a href="docs/cybercenter-showcase.mp4">
    <img src="docs/reel-telemetry.webp" width="100%" alt="Cybercenter 6-page System Telemetry: Overview, Cores, Memory, GPU radial gauges, Net and Disk I/O, and live Tasks">
  </a>
</p>

Press `←` / `→` inside **System Telemetry** to step through six purpose-built hardware pages:

1. **Overview** — Pixel-digit CPU utilization, 60-second kernel/user/I/O-wait curve, per-core blade sparklines with live frequencies, segmented RAM/cache/swap bar, PSI stall pressure, inline GPU strip, thermals, and mirrored RX/TX + Disk Read/Write streams.
2. **Cores** — High-density per-core matrix with live individual load waveforms, core temperatures (`Tctl`/`Tccd*`/`coretemp`), policy frequencies, and interrupt/context-switch telemetry.
3. **Memory** — Active, page cache, reclaimable, buffers, shared, ZRAM, and swap breakdown with live allocation history and Linux PSI memory pressure.
4. **GPU** — Dual HiDPI radial gauges for **Compute %** & **VRAM %**, core/memory clocks, edge/hotspot temps, live wattage vs TDP headroom, fan RPM, multi-GPU roster switching (`V`), and 60s dual HDR history charts.
5. **Net & I/O** — Mirrored shared-scale throughput charts plus per-interface RX/TX rates, NVMe/SATA drive temperatures, and mounted filesystem capacities.
6. **Tasks** — Interactive live process control sorted by `CPU`, `MEM`, `PID`, `Threads`, or `Name` with selected command-line inspection.

---

### Audio DSP, 3D/4D Wireframes, Solar HDR & GPU Shaders

<p align="center">
  <a href="docs/cybercenter-showcase.mp4">
    <img src="docs/reel-dsp-shaders.webp" width="100%" alt="Cybercenter boiling HDR Sun, 7-mode Audio Analyzer DSP, 8 HD Plasma shaders, 6 Starfields, and Matrix rain">
  </a>
</p>

- **Audio Analyzer (7 Modes):** `Waveform`, `512-pt FFT Spectrum` (8 kHz Nyquist + peak hold + beat detector), `L×R XY Phase Goniometer`, `64-Band HDR Waterfall Spectrogram`, `360° Radial Polar`, `Dual VU + RTA`, and `18-Slice 3D Wave Terrain`.
- **3D/4D Wireframe Engine (12 Models, `D` to cycle, mouse-drag to orbit):** `Trefoil Knot`, `Torus`, `Möbius Strip`, `Klein Bottle`, `RK4 Lorenz Attractor`, `Harmonic Sphere`, `4D Tesseract`, `Double Helix`, `Dyson Core`, `Kerr Black Hole`, `Hyperboloid`, and `Hopf Fibration`.
- **HD GPU Visualizers:** **8 Plasma Shaders** (`Lava`, `TieDye`, `Vortex`, `Aurora`, `Chrome`, `Mandala`, `Caustics`, `Nebula`), **6 Starfield Engines** (`Deep Space`, `Spiral Galaxy`, `Meteor Shower`, `Nebula Cluster`, `Pulsar Array`, `Warp Tunnel`), **6 Matrix Styles** (`Classic` Katakana, `Binary`, `Glitch`, `Reactor`, `BioCode`, `Ghost`), plus an animated boiling HDR **Solar Disc** and **Lunar Phase Observatory**.

---

## OPSEC Mainframe (`14 OPSEC MAINFRAME` / `--opsec`)

Launch straight into **OPSEC MAINFRAME** with `cybercenter --opsec`, open it via `~` Commands, or focus channel **`14 OPSEC MAINFRAME`** directly on the default 14-channel Control Wall alongside all existing instruments:

- **`Breach` — Gibson Holographic Mainframe Core:** 14 depth-sorted translucent holographic data-monoliths around a glowing central light-well wrapped in 4 concentric geodesic firewall energy cages under curved 3D laser tendril siege, defended by orbiting ICE interceptors, live `OPS/s` + combo multiplier, and manual **`[F] STRIKE`** vertical hyper-luminance EMP purge columns & dual shockwave rings.
- **`Maze3D` — 3D Raycast Cyber-Maze Worm Hunt:** First-person DDA raycast neon corridor pursuit tracking a Z-buffered segmented red hack worm with lock-on reticle, twin white-hat purge lasers, and live top-right radar minimap.
- **`Pipes4D` — 4D Hyper-Pipes Immune System:** True 4D `(x, y, z, w)` double-perspective rotating pipe network inside a 4D Tesseract cage where luminous white-blood-cell phagocytes surf the lattice and cleanse spiky rogue viruses.
- **`Term` — Procedural Breach Terminal:** Combinatorial kernel-trace generator that erupts into crimson (or electric cyan on `Crimson Ops`) `!! [BREACH]` / `!! [ROOTKIT]` / `!! [FIREWALL BYPASS]` alerts with horizontal CRT glitch shearing, flashing emergency klaxon bars, and visible left-to-right white-hot `█` cursor live-patching back to `[PATCHED]` phosphor text.
- **`0-Day` — Holographic Kernel Memory Manifold & Ring-0 Torus:** 3D perspective translucent 16×10 virtual memory lattice erupting with vertical heap-spray data needles and polymorphic ROP-chain cascades hopping through mid-air gadget reticles toward a 4-strand twisted Ring-0 privilege torus, countered by a golden standing-wave Stack Canary curtain, sweeping cyan ASLR laser plane, and radial emerald DEP/NX containment shockwave.
- **`Onion` — 3D Darknet Multi-Hop Onion Trace:** Continuously morphing 14-relay darknet constellation cycling across 4 evolving 3D topologies (`SPHERE` → `TORUS` → `HELIX` → `CLUSTER`), dual decoy circuits, and 3 counter-trace choreographies (`REV-TRACE`, `PINCER`, `SONAR`) with shell-peeling decryption bursts.

Controls inside OPSEC Mainframe: `←` / `→` / `D` / `V` or click top tabs to switch views · `F` or click `[F] STRIKE` to fire countermeasures · `T` to spawn a new breach wave · `+` / `-` to adjust threat intensity (`1`–`5`).

---

## All 29 Built-In Channels

Press `R` on any tile to replace it with any of Cybercenter's 29 channels (14 live simultaneously on the default Control Wall), or build up to 99 custom multi-page dashboards (`F1`–`F12`, `[` / `]`).

| Category | Channels | Highlights |
| --- | --- | --- |
| **Live Global Feeds** *(9)* | **Global Tracking**, **Orbital Objects**, **Air Traffic**, **Network Threats**, **Global Threats**, **Market Tape**, **Weather**, **Solar Activity**, **Lunar Phase** | Multi-layer composite globe, SGP4 TLE tracking + Sat Recon, 6-projection airspace, ICBM threat radar, 3-section NetAPI World Threat Grid + 2.5D Geo-Relief + IP Stream, Yahoo Finance OHLC candlesticks + EMA/volume, 7-day GPU weather cards, GOES X-ray + Kp + HDR Sun, authoritative lunar phase + Alt/Az. |
| **Live Local Ops & Probes** *(6)* | **System Telemetry**, **Audio Analyzer**, **World Pulse**, **Custom Probe**, **Process Tree**, **Event Stream** | 6-page hardware monitor, 7-mode PipeWire/PulseAudio DSP, cross-channel anomaly pulse bus & live top ticker, user-defined HTTP/JSON/RTT latency probe with secret redaction, live `/proc` process tree, live local event stream. |
| **Host Indices & Telemetry** *(3)* | **File Index**, **Transfers**, **Manual** | Live filesystem index, active host transfer rates, built-in interactive reference manual. |
| **Generative, Holographic & OPSEC** *(11)* | **OPSEC Mainframe**, **Wireframe**, **Plasma**, **Starfield**, **Matrix**, **Code Rain**, **Hex Dump**, **Cipher Stream**, **Randomart**, **Banners**, **ASCII Art** | 6-view interactive cyber-defense engine, 12 3D/4D meshes, 8 HD fluid shaders, 6 starfields, 6 Matrix modes, procedural code/hex/cipher streams, randomart, kinetic banners, and animated ASCII spacecraft. |

---

## Themes & Desk Layouts

Switch **5 Phosphor Palettes** (`E`) with real-time wave wipe animations, toggle **CRT Scanlines** (`X`), and switch **4 Responsive Layouts** (`W`):

| Phosphor Themes (`E` / `--theme`) | Desk Layouts (`W` / `--layout`) |
| --- | --- |
| `phosphor_mint` — Classic emerald-cyan oscilloscope | `control_desk` — Asymmetric hero stage + 5 live peripheral instruments |
| `amber_crt` — Warm vintage amber vector phosphor | `command_grid` — Balanced 6-up operations matrix |
| `arctic_radar` — High-contrast ice-blue naval tactical | `dual_scope` — Side-by-side dual instrument comparison |
| `crimson_ops` — Night-vision tactical red alert | `cinema` — Edge-to-edge focused presentation stage |
| `ultraviolet` — Synthwave neon violet & magenta | `1`–`0` / `Enter` — Dedicated full-screen page for any selected channel |

---

## Quick Start

### One-Command Install (Linux, macOS & Windows)

Downloads the matching binary from [**GitHub Releases**](https://github.com/masterhej/cybercenter/releases/latest), verifies its SHA-256 checksum, and installs `cybercenter` onto your `PATH`:

```bash
# Linux (x86_64 / aarch64) & macOS (Apple Silicon)
curl -fsSL https://raw.githubusercontent.com/masterhej/cybercenter/main/install.sh | sh
```

```powershell
# Windows (x86_64 PowerShell)
irm https://raw.githubusercontent.com/masterhej/cybercenter/main/install.ps1 | iex
```

### Native Linux Distro Packages (`x86_64` & `aarch64`)

Prebuilt zero-dependency static packages are attached to every [**GitHub Release**](https://github.com/masterhej/cybercenter/releases/latest) (swap `x86_64`/`amd64` for `aarch64`/`arm64` on ARM64):

```bash
# Arch Linux (.pkg.tar.zst)
curl -fLO https://github.com/masterhej/cybercenter/releases/download/v1.4.0/cybercenter-1.4.0-1-x86_64.pkg.tar.zst && sudo pacman -U cybercenter-1.4.0-1-x86_64.pkg.tar.zst

# Debian / Ubuntu (.deb)
curl -fLO https://github.com/masterhej/cybercenter/releases/download/v1.4.0/cybercenter_1.4.0_amd64.deb && sudo apt install ./cybercenter_1.4.0_amd64.deb

# Alpine Linux (.apk — compatible with apk 2.x and apk 3.x)
curl -fLO https://github.com/masterhej/cybercenter/releases/download/v1.4.0/cybercenter-1.4.0-r0-x86_64.apk && sudo apk add --allow-untrusted ./cybercenter-1.4.0-r0-x86_64.apk
```

> [!NOTE]
> **Desktop Audio Loopback:** Linux captures desktop output automatically via PipeWire/PulseAudio monitors. On **macOS**, install [BlackHole 2ch](https://existential.audio/blackhole/) (or Loopback / Soundflower); on **Windows**, enable Stereo Mix or install VB-Cable / Voicemeeter — Cybercenter detects and prioritizes them automatically alongside your default microphone.

### Build from Source (Rust 1.99+, Linux, macOS & Windows)

```bash
git clone https://github.com/masterhej/cybercenter.git
cd cybercenter
cargo build --release
./target/release/cybercenter
```

### Common Launch Flags

```bash
cybercenter                                  # Live mode (keyless feeds + local host + audio + OPSEC)
cybercenter --opsec                          # Launch straight into fullscreen 6-view OPSEC Mainframe
cybercenter --demo                           # 100% offline deterministic showcase mode
cybercenter --theme amber_crt --layout command_grid
cybercenter --fps 60                         # Target 1..60 FPS (default 30)
cybercenter --ascii                          # Strict 7-bit ASCII / universal terminal fallback
cybercenter --config /path/to/config.toml    # Custom configuration file
```

> [!TIP]
> **HiDPI GPU Graphics** activate automatically in **Ghostty 1.4+, Kitty, WezTerm, and Konsole**. Set `CYBERCENTER_GPU=0` to force Unicode Braille/half-block mode, or pass `--ascii` for pure 7-bit ASCII.

---

## Interactive Controls

| Scope | Keys | Action |
| --- | --- | --- |
| **Commands & Channel** | `~` / `` ` `` / `Ctrl+K` · `Tab` / `Shift+Tab` / `↑` `↓` | Open command palette · Select channel on desk |
| **Focus** | `Enter` / `Esc` / `1`–`0` | Toggle fullscreen focus on selected channel |
| **WASD Desk Controls** | `W` · `E` · `R` · `A` · `S` · `D` | Layout · Theme · Replace channel · Source inspector · Channel settings · Cycle mode/model |
| **Action & Instruments** | `F` · `T` · `V` · `←` / `→` · `+` / `-` | OPSEC strike / next threat target · Tour/Shuffle/Reset · View mode · Step · Zoom |
| **Visuals & System** | `X` · `C` · `B` · `G` · `Z` / `?` · `Q` | CRT scanlines · Reduced colors · Audio-reactive · Settings home · Help · Quit |
| **Dashboards & Motion** | `[` / `]` · `F1`–`F12` · `L` · `Space` · Mouse Drag | Switch dashboards · Jump directly · Auto-rotate · Pause · Orbit 3D camera |

---

## Live Providers & Optional Credentials

Cybercenter works live **with zero API keys**. Optional tokens unlock higher rate limits or authenticated overlays and can be configured directly inside the in-app **Settings → Providers** UI (`G`) or via environment variables:

| Channel | Default Keyless Live Feed | Optional Upgrade / Env Vars | Minimum Refresh |
| --- | --- | --- | --- |
| **Market Tape** | Yahoo Finance v8 intraday OHLC & quotes | `CYBERCENTER_FINNHUB_TOKEN` *(Finnhub real-time quote overlay)* | `30s` |
| **Orbital Objects** | CelesTrak `GROUP=VISUAL` + NORAD/name SGP4 TLEs | None required | `6h` |
| **Air Traffic** | OpenSky Network + automatic keyless `adsb.lol` fallback | `CYBERCENTER_OPENSKY_CLIENT_ID` & `CYBERCENTER_OPENSKY_CLIENT_SECRET` | `120s` |
| **Network & Global Threats** | NetAPI Compromised IPs (CC BY 4.0) + SANS ISC top attackers *(Feodo fallback)* | None required | `15m` |
| **Weather** | Open-Meteo 7-day forecasts & current conditions | None required | `15m` |
| **Solar Activity** | NOAA SWPC GOES X-Ray flux, Kp index & solar wind | None required | `5m` |
| **Custom Probe** | User-configured HTTP/HTTPS JSON & RTT latency monitor | Configured per-widget in `S` Settings *(query/userinfo secrets auto-redacted)* | Configurable |

- **Configuration:** `$XDG_CONFIG_HOME/cybercenter/config.toml` (default `~/.config/cybercenter/config.toml`) — see [config.example.toml](config.example.toml).
- **Credentials:** Saved atomically with `0600` permissions in `$XDG_CONFIG_HOME/cybercenter/credentials.toml`.
- **Cache:** `$XDG_CACHE_HOME/cybercenter/` (bounded disk cache, automatically purged when credentials are removed).

---

## Development & Verification

```bash
# Format, Clippy (-D warnings), all unit/integration/screen tests, and Lizard CCN <= 10 gate
./scripts/check.sh

# PTY lifecycle, resize, signal restoration, RSS/CPU, and optional strace zero-network demo check
python3 scripts/pty_check.py target/release/cybercenter --strace

# Build stripped static x86_64 + aarch64 Linux musl release artifacts + Arch/Debian/Alpine packages
./scripts/release.sh
./scripts/package-linux.sh

# On macOS (Apple Silicon or Intel): test, build stripped Mach-O binary, run PTY checks, and package dist/
./scripts/release-macos.sh

# On Windows (PowerShell): test, build stripped x86_64 binary, and package dist/ (.zip + .exe + SHA256SUMS)
powershell -ExecutionPolicy Bypass -File scripts/release-windows.ps1
```

See [docs/validation.md](docs/validation.md) for verification notes and [docs/hollywood-checklist.md](docs/hollywood-checklist.md) for attribution boundaries.

---

## License & Copyright

**Copyright © 2026 ALEKSANDR ORESKIN and [CYBERFRACTURE.COM](https://cyberfracture.com).**

Cybercenter is free and open-source software licensed under the **Mozilla Public License Version 2.0 (MPL-2.0)**. See [LICENSE](LICENSE) for the full license text and [NOTICE](NOTICE) for third-party attributions (SunCalc BSD-2-Clause formulas, Natural Earth public-domain coastlines, and visual concept inspiration from Hollywood).
