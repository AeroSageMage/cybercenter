<div align="center">

<h1>C Y B E R C E N T E R</h1>

<p><strong>A native HiDPI Linux, macOS &amp; Windows terminal control wall.</strong><br>
80+ live &amp; procedural channels powered by the SIMD/multi-threaded <strong>HOLOCORE v3</strong> Kitty GPU + Braille pixel engine — combining beyond-<code>btop</code> 6-page hardware telemetry, live multi-city weather &amp; Doppler storm radar, live commercial AIS shipping radar, real-time PipeWire/PulseAudio/Core Audio/WASAPI DSP, local operator &amp; SRE diagnostics, keyless planetary/space/earth/cyber/RF feeds, <strong>BLACK BOX Chrono-DVR</strong> time-travel scrubbing, <strong>SYNAPSE LENS</strong> cross-channel brushing, and volumetric GPU visualizers in one zero-dependency native Rust binary.<br>
By <strong>ALEKSANDR ORESKIN</strong> &amp; <a href="https://cyberfracture.com"><strong>CYBERFRACTURE.COM</strong></a>.</p>

<p>
  <a href="https://github.com/masterhej/cybercenter/releases/latest/download/cybercenter-showcase.mp4"><img src="https://img.shields.io/badge/Showcase_Video-Watch_62s_1080p_Demo-00e5a0?style=for-the-badge&amp;logo=vlcmediaplayer&amp;logoColor=0b1114" alt="Watch 62s 1080p Showcase Video"></a>
  <a href="https://github.com/masterhej/cybercenter/releases/latest"><img src="https://img.shields.io/github/v/release/masterhej/cybercenter?style=for-the-badge&amp;color=38bdf8&amp;label=Release" alt="Latest Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0-8b5cf6?style=for-the-badge" alt="License AGPL-3.0-or-later"></a>
</p>

<p>
  <a href="https://github.com/masterhej/cybercenter/releases"><img src="https://img.shields.io/github/downloads/masterhej/cybercenter/total?label=Downloads&amp;color=2dd4bf" alt="Total Downloads"></a>
  <img src="https://img.shields.io/badge/Channels-86_Built--In-10b981" alt="86 Built-In Channels">
  <img src="https://img.shields.io/badge/Rust-1.99%2B-f97316?logo=rust&amp;logoColor=white" alt="Rust 1.99+">
  <img src="https://img.shields.io/badge/Linux-x86__64%20%7C%20aarch64-22c55e?logo=linux&amp;logoColor=white" alt="Linux x86_64 and aarch64">
  <img src="https://img.shields.io/badge/macOS-Apple_Silicon-64748b?logo=apple&amp;logoColor=white" alt="macOS Apple Silicon">
  <img src="https://img.shields.io/badge/Windows-x86__64-0ea5e9?logo=windows&amp;logoColor=white" alt="Windows x86_64">
  <a href="https://cyberfracture.com"><img src="https://img.shields.io/badge/CYBERFRACTURE.COM-111827?style=flat" alt="CYBERFRACTURE.COM"></a>
</p>

<a href="docs/cybercenter-showcase.mp4">
  <img src="docs/cybercenter-showcase.gif" width="100%" alt="Cybercenter v1.11.0 animated showcase — 24-Channel Control Wall, System Telemetry (CPU, Cores, RAM, GPU, Net & Disk I/O), Live Multi-City Weather & 7-Day Forecast, Doppler Weather Radar, GPU Radial Gauges, Orbital Objects 3D SGP4, Saturn Rings 3D, and Volumetric Plasma">
</a>

<p>
  <sub>
    <strong><a href="docs/cybercenter-showcase.mp4">▶ Open full 62-second 1080p @ 30 FPS showcase video (with audio — in-repo MP4)</a></strong>
    &nbsp;·&nbsp;
    <a href="https://github.com/masterhej/cybercenter/releases/latest/download/cybercenter-showcase.mp4"><strong>Direct HD MP4 Download (Release)</strong></a>
    &nbsp;·&nbsp;
    Music: <em>Kuiperwave (Kuiper Conflict)</em> — CYBER FRACTURE
  </sub>
</p>

</div>

---

## Quick Start

Run `cybercenter --demo` for a 100% offline, deterministic showcase with zero network requests (or `cybercenter --demo --ascii` on minimal terminals). Press **`Z`** for controls and **`Q` `Q`** to quit.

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

- **Windows portable ZIP (no install):** extract [cybercenter-x86_64-pc-windows-msvc.zip](https://github.com/masterhej/cybercenter/releases/download/v1.11.0/cybercenter-x86_64-pc-windows-msvc.zip) and run `.\cybercenter.exe --demo`.
- **Native Linux Distro Packages (`x86_64` & `aarch64` — swap `x86_64`/`amd64` for `aarch64`/`arm64` on ARM64):**

```bash
# Arch Linux (.pkg.tar.zst)
curl -fLO https://github.com/masterhej/cybercenter/releases/download/v1.11.0/cybercenter-1.11.0-1-x86_64.pkg.tar.zst && sudo pacman -U cybercenter-1.11.0-1-x86_64.pkg.tar.zst

# Debian / Ubuntu (.deb)
curl -fLO https://github.com/masterhej/cybercenter/releases/download/v1.11.0/cybercenter_1.11.0_amd64.deb && sudo apt install ./cybercenter_1.11.0_amd64.deb

# Alpine Linux (.apk — compatible with apk 2.x and 3.x)
curl -fLO https://github.com/masterhej/cybercenter/releases/download/v1.11.0/cybercenter-1.11.0-r0-x86_64.apk && sudo apk add --allow-untrusted ./cybercenter-1.11.0-r0-x86_64.apk
```

### Build from Source (Rust 1.99+, Linux, macOS & Windows)

```bash
git clone https://github.com/masterhej/cybercenter.git
cd cybercenter
cargo build --release
./target/release/cybercenter
```

### Launch Modes & Ready-Made Observatory Desks

```bash
cybercenter                                         # Live mode (keyless global feeds + host telemetry + audio)
cybercenter --demo                                  # 100% offline deterministic showcase (zero network)
cybercenter --theme amber_crt --layout command_grid # Choose phosphor theme & desk layout
cybercenter --fps 60                                # Target 1..60 FPS (default 30)
cybercenter --ascii                                 # Strict 7-bit ASCII / universal terminal fallback
cybercenter --emit-host-json                        # Emit one NDJSON telemetry line for SSH Fleet Rack piping
CYBERCENTER_KITTY_ZLIB=1 cybercenter                # Compressed Kitty Direct graphics over slow SSH
```

Launch any dedicated single-observatory or research desk directly (swap `--demo` for `--live` on live feeds):

| Desk Config | What It Opens |
| --- | --- |
| [`examples/mars-relief-desk.toml`](examples/mars-relief-desk.toml) | NASA MGS MOLA 16-ppd **Mars 3D Relief** (`Olympus Mons` & `Hebes Chasma`) |
| [`examples/eclipse-desk.toml`](examples/eclipse-desk.toml) | NASA GSFC **Solar Eclipse Shadow** (`2027-08-02 Total` & `2027-02-06 Annular`) |
| [`examples/dart-desk.toml`](examples/dart-desk.toml) | NOAA **DART Deep-Ocean Tsunami Array** (live Cascadia buoys / 2011 Tohoku M9.1) |
| [`examples/sounding-desk.toml`](examples/sounding-desk.toml) | Global **Atmospheric Radiosonde** Skew-T/Log-P + Wind Barbs + 3D Wind Spiral |
| [`examples/drifter-desk.toml`](examples/drifter-desk.toml) | NOAA AOML **Global Ocean Drifters** (live Iridium SBD / 2012 Atlantic eddy) |
| [`examples/flyby-desk.toml`](examples/flyby-desk.toml) | NASA/JPL **Asteroid Flyby** 3D NEO Corridor + Apophis 2029 reference |
| [`examples/magnetometer-desk.toml`](examples/magnetometer-desk.toml) | USGS **Ground Magnetometers** (`CMO`/`BOU`/`TUC`, 3D Hodogram & GIC `dB/dt`) |
| [`examples/earth-rotation-desk.toml`](examples/earth-rotation-desk.toml) | USNO/IERS Bulletin A **Earth Rotation** (polar wobble gimbal & 3D Chandler helix) |
| [`examples/aurora-desk.toml`](examples/aurora-desk.toml) | NOAA SWPC **OVATION Auroral Oval** dual-pole observatory |
| [`examples/earth-contact-desk.toml`](examples/earth-contact-desk.toml) | NASA DSCOVR **Earth L1 EPIC** sunlit full-disc photography & timelapse |
| [`examples/radio-desk.toml`](examples/radio-desk.toml) | NOAA SWPC **D-RAP HF Radio Absorption** 3D ionosphere & propagation rail |
| [`examples/fireball-desk.toml`](examples/fireball-desk.toml) | NASA/JPL **CNEOS Bolides** 3D airburst archive (Chelyabinsk & global meteors) |
| [`examples/exoplanet-desk.toml`](examples/exoplanet-desk.toml) | NASA **Exoplanet Atlas** habitable-zone & 3D galactic star map |
| [`examples/solar-butterfly-desk.toml`](examples/solar-butterfly-desk.toml) | NASA Marshall **Solar Butterfly** 140-year sunspot spectrogram & 3D Solar Magnetic Dynamo |
| [`examples/saturn-occultation-desk.toml`](examples/saturn-occultation-desk.toml) | Cassini UVIS **Saturn Rings** 3D optical-depth ring system & EUV occultation laser |
| [`examples/subsurface-lab.toml`](examples/subsurface-lab.toml) | Mars Perseverance **RIMFAX Jezero GPR** 3D trench & **Apollo 15/17** lunar thermal boreholes |
| [`examples/ocean-cargo.toml`](examples/ocean-cargo.toml) | Live **Ocean Cargo Radar** (Kystverket Norway & Fintraffic Gulf of Finland AIS + NOAA US shipping lanes) |
| [`examples/canyon-relief.toml`](examples/canyon-relief.toml) | NOAA ETOPO 2022 **Seafloor Canyon Atlas** (drag-orbit 3D Monterey & Hudson submarine canyons + transects) |
| [`examples/polar-ice-desk.toml`](examples/polar-ice-desk.toml) | NOAA/NSIDC **Polar Ice Observatory** (paired Arctic & Antarctic 25 km concentration + seasonal extent bands) |
| [`examples/ridgecrest.toml`](examples/ridgecrest.toml) | USGS 2019 **Ridgecrest Rupture Replay** (drag-orbit 3D finite-fault slip prism & 1,800-event aftershock catalog) |
| [`examples/transit-lab.toml`](examples/transit-lab.toml) | NASA Kepler **Transit Lab** (Q2 DR25 phase-folded light curves, event waterfall & transit optic) |
| [`examples/harbor-basin.toml`](examples/harbor-basin.toml) | Live Fintraffic **Harbor Basin** Baltic AIS radar & Kelvin wake model basin |
| [`examples/solar-radio.toml`](examples/solar-radio.toml) | NASA Wind/WAVES RAD2 **Solar Radio Replay** (May 2024 G5 3D spectrogram & cross-sections) |
| [`examples/aerosol-prism.toml`](examples/aerosol-prism.toml) | NASA AERONET V3 **Aerosol Prism** (5-band 340–1020 nm 3D optical bench & dispersion prism) |
| [`examples/grid-eclipse.toml`](examples/grid-eclipse.toml) | U.S. EIA-930 **Eclipse Grid Replay** (Apr 8, 2024 ERCOT/CAISO 3D fuel deck & eclipse curve) |
| [`examples/wave-spectrum.toml`](examples/wave-spectrum.toml) | NOAA NDBC 46026 **Wave Spectrum Replay** (47-band 3D spectral waterfall & swell/wind-sea slice) |
| [`examples/research-wall.toml`](examples/research-wall.toml) | Two-desk 12-widget **HOLOCORE GPU Research Wall** (`[` / `]` flips desks) |

> [!TIP]
> **HiDPI GPU Graphics** activate automatically in **Ghostty 1.4+, Kitty, WezTerm, and Konsole** (hardlink-`mmap` POSIX `/dev/shm` locally; direct streaming over SSH & Windows WezTerm) with automatic razor-sharp 2×4 Braille/half-block fallback in Windows Terminal, `tmux`, or any terminal (`CYBERCENTER_GPU=0` forces Unicode fallback).
> **Desktop Audio Loopback:** Linux captures desktop output automatically via PipeWire/PulseAudio monitors; on **macOS** install [BlackHole 2ch](https://existential.audio/blackhole/) (or Loopback/Soundflower); on **Windows** enable Stereo Mix or VB-Cable/Voicemeeter.

---

## High-Resolution Gallery (1920×1050 HOLOCORE v3 GPU)

| 24-Channel Control Wall & Slim Top Bar | `SYSTEM TELEMETRY` — Beyond-`btop` Hardware Overview |
| :---: | :---: |
| [<img src="docs/shot-control-wall.png" alt="Cybercenter 24-Channel Control Wall with System Telemetry, Live Weather Forecast, Doppler Weather Radar, Orbital Objects, Audio DSP, and Market Tape">](docs/shot-control-wall.png) | [<img src="docs/shot-system-telemetry.png" alt="Cybercenter System Telemetry Overview showing CPU utilization, 12-core blade matrix, segmented memory, PSI stall time, GPU load/VRAM/power, thermals, and mirrored Network and Disk I/O streams">](docs/shot-system-telemetry.png) |
| **`WEATHER` — Live Multi-City Conditions & 7-Day Forecast** | **`WEATHER RADAR` — 2D Mercator Doppler & Hurricane PIP** |
| [<img src="docs/shot-weather.png" alt="Cybercenter Weather showing multi-city live conditions, wind, humidity, pixel-art sky icons, and 7-day high/low temperature forecast graph">](docs/shot-weather.png) | [<img src="docs/shot-weather-radar.png" alt="Cybercenter Weather Radar 2D Mercator Doppler hurricane tracking with forecast cone, coastal landmarks, and Orbital Hurricane PIP">](docs/shot-weather-radar.png) |
| **`ORBITAL OBJECTS` — Live SGP4 3D Earth & SAT RECON** | **`PLASMA` — Volumetric HDR GPU Shader Field** |
| [<img src="docs/shot-orbital.png" alt="Cybercenter Orbital Objects tracking live SGP4 satellite ground tracks over a 3D Earth with wireframe SAT RECON spacecraft dossier">](docs/shot-orbital.png) | [<img src="docs/shot-plasma.png" alt="Cybercenter Plasma volumetric HDR Aurora GPU interference shader field">](docs/shot-plasma.png) |
| **`MARS MOLA 3D` — Hebes Chasma Cutaway & Transect** | **`SATURN RINGS 3D` — Cassini UVIS & EUV Laser** |
| [<img src="docs/shot-mars-mola.png" alt="Cybercenter NASA MOLA 3D Mars Relief cutaway geological block of Hebes Chasma with glowing laser transect and synchronized cross-section">](docs/shot-mars-mola.png) | [<img src="docs/shot-saturn-rings.png" alt="Cybercenter Cassini UVIS 3D banded Saturn with translucent optical-depth ring system and glowing EUV occultation laser">](docs/shot-saturn-rings.png) |

---

## Core Architecture

| Pillar | What Cybercenter Ships |
| --- | --- |
| **HOLOCORE v3 HiDPI GPU Engine** | Multi-threaded worker pool + **AVX2 / NEON / SWAR** RGBA32 renderer with unified 12 MiB LRU backdrop caching and persistent hardlink-`mmap` Linux/macOS SHM flush — delivering **236–1,052+ FPS** on flagship 3D planetary/geophysical scenes (`0.95 ms` Radiosonde, `1.11 ms` DART, `2.50 ms` Mars 3D, `4.24 ms` Solar Eclipse at 160×50) with pure `theme::pal()` shading across all 5 phosphor themes. |
| **Zero-Key Live Global Feeds** | Works immediately on first run with 30+ real public keyless APIs across NASA, NOAA, USGS, USNO/IERS, CelesTrak, OpenSky/`adsb.lol`, RainViewer, NetAPI, SANS ISC, Yahoo Finance, Open-Meteo, NESO, and U.S. Treasury — plus honest missing-data gap handling and deterministic offline `--demo` mode with verified zero network syscalls. |
| **Beyond-`btop` 6-Page Telemetry** | Dedicated `Overview`, `Cores`, `Memory`, `GPU` (Linux AMD/Intel `drm`/`hwmon` + NVIDIA `nvidia-smi`; macOS Apple Silicon/discrete `IOAccelerator`; Windows display registry + `nvidia-smi`), `Net & I/O`, and interactive sortable `Tasks` via native OS APIs (`procfs`, Mach/`sysctl`/`libproc`, Win32/NT). |
| **Real-Time Audio DSP Deck** | Native PipeWire/PulseAudio (Linux), Core Audio (macOS), and WASAPI (Windows) capture driving a 7-mode analyzer (`Waveform`, `512-pt FFT`, `L×R XY Phase Goniometer`, `64-Band HDR Waterfall`, `360° Polar Radar`, `Dual VU+RTA`, `3D Wave Terrain`) plus cross-channel audio reactivity. |
| **Two-Stage WASD Focus & Pluggable Top Bar** | Left-hand `WASD` + arrow navigation with clean `Mainframe → Widget → Fullscreen` engagement (`E`/`Enter`, `Esc`), click-to-lock target tracking across every touring channel, and a flush 1-row HOLOCORE Top Bar with an optional vendor-neutral local **Usage HUD** (off by default; bring your own JSON snapshot or local script). |
| **BLACK BOX DVR · SYNAPSE LENS · Optical Post-FX** | `Ctrl+R` opens an in-memory 32 MiB byte-accounted **Chrono-DVR** ring to scrub/replay snapshots and export compressed `CCR1` cassettes; **SYNAPSE LENS** links clicked/selected IPs, ASNs, prefixes, PIDs, domains, and MMSIs across panes (`Shift+Y` OSC-52 copies safe read-only commands); opt-in **P31 CRT Phosphor Afterglow** (`Shift+P`) & **2.5× Optical Focus Loupe** (`Shift+L`). |
| **One Native Binary, Zero Bloat** | Single stripped static Linux `musl`, native macOS ARM64 Mach-O, or native Windows x64 PE executable (~11–12 MiB including all 86 channels & embedded planetary/geophysical archives) — zero runtime dependencies, zero telemetry, private `0600`/user-ACL credential storage, and lean 1–24 widget custom dashboards. |

---

## All 86 Built-In Channels

The default Control Wall displays **24 live channels** (`01–24`) on a condensed single-row rail. Press **`R`** on any slot to replace it with any built-in channel, toggle channels on/off in **`~` → Configurations → Channels**, or build up to 99 custom multi-page dashboards (`F1`–`F12`, `[` / `]`).

### Earth, Ocean & Atmosphere Observatories *(24)*

| Channel | Key Features & Interactive Views (`A`/`D` · `W`/`S` · `F` · `T` · Drag 3D) |
| --- | --- |
| **Mars MOLA 3D** | Authentic NASA MGS MOLA 16-ppd laser altimetry (`Olympus Mons` +21.2 km, `Hebes Chasma` −5.1 km). Drag-orbit cutaway **3D Relief** diorama block with synchronized laser transect + profile, **Topo Contour** hillshaded map with HUD landmark badges, and **Transect Lab** E–W / N–S slices (`F` switches site / MOLA shot-density mode). |
| **Solar Eclipse** | Fred Espenak / NASA GSFC central-line ephemeris (`2027-08-02 Total 6m23s`, `2027-02-06 Annular 7m51s`, `2024-04-08 Total 4m28s`) with live `T-Nd` countdown. Drag-orbit **3D Umbra Globe** + volumetric dipole Solar Corona & Diamond-Ring / Annular Ring-of-Fire optical simulator, **Path Corridor** regional ground track, and **Eclipse Optics** duration/altitude/width bench. |
| **DART Tsunami** | Live keyless NOAA NDBC Pacific/Cascadia bottom-pressure buoys (`46404`/`46407`/`46411`) with M2/K1 harmonic tidal detrending + `F` toggle to the authentic **2011 Tohoku M9.1** benchmark (`21418`/`21401`/`21413`). **Tsunami Wave** map with expanding physical `c=√(gH)` wavefront rings + 3 strip charts, drag-orbit **3D Bathymetry** abyssal BPR mooring risers + acoustic pings, and **Wave Spectra** arrival-lag bench. |
| **Radiosonde** | Live keyless 00Z/12Z global upper-air soundings (Iowa Environmental Mesonet RAOB: `KUIL`/`KOAK`/`KDNR`/`KOKX`) + authentic **NOAA IGRA 2.2 June 2021 PNW Heat Dome** (`+29.3°C` at 850 hPa, preserving `-8888` `QC-REM` rows). **Skew-T + Hodo** with dry adiabats, anti-aliased meteorological wind barbs & machined polar hodograph, drag-orbit **3D Wind Spiral**, and **Thermo Profile** jet-stream bench. |
| **Ocean Drifters** | Live keyless hourly NOAA AOML Iridium SBD real-time buoys (`SBD_RealTime`, 1,000+ global buoys with SST/SLP & derived velocities) + authentic **2012 North Atlantic Eddy** 4-buoy archive (`V` toggles **SPURS** NOAA delayed-time satellite altimetry geostrophic current comparison & heading compass). **Current Tracks**, drag-orbit **3D Ocean Globe** with Atlantic Gyre & **3D Eddy Currents Volume**, and **Velocity Roses** polar hodograph. |
| **Weather Radar** | Live tropical cyclones & Doppler precipitation (RainViewer tiles decoded in pure Rust + NOAA NHC + NASA EONET + GDACS + Open-Meteo). Edge-to-edge **2D Radar** across 6 projections (`Mercator`, `Equirect`, `Ortho 3D`, `Azimuthal`, `Mollweide`, `Sinusoidal`) and drag-orbit **3D Globe** with Coriolis spiral rainbands, forecast cones, landmarks, and Orbital Hurricane PIP. |
| **Seismology** | 5 categories (`ALL`, `QUAKES`, `VOLCANO`, `SUBSEA`, `PLATES`) combining USGS earthquakes, NASA EONET, USGS HANS, GDACS, and 1,582 embedded **PB2002** tectonic plate boundaries (`SUB`/`DIV`/`TRF`) on a drag-orbit 3D globe with P/S-wave shockwaves, 3D volcanic caldera cones, abyssal ROV sonar vents, and category-specific Orbital PIPs. |
| **Weather** | Open-Meteo current conditions, humidity, wind, WMO codes, and 7-day GPU forecast cards across configurable cities. |
| **Coastal Signal** | NOAA CO-OPS 6-minute observed vs predicted MLLW water levels (24h history + 12h forecast) in a HOLOCORE hydrographic chamber. |
| **Wave Watch** | NOAA NDBC offshore wave height, dominant period, and incoming direction traces with honest gap preservation. |
| **River Gauge** | USGS Water Data continuous 24h streamflow discharge (`ft³/s`) and gauge height (`ft`) marking provisional observations and gaps. |
| **Air Quality** | Open-Meteo / CAMS ENSEMBLE current & 48h US AQI, PM2.5, and PM10 multi-city comparison. |
| **Grid Pulse** | NESO Great Britain half-hourly carbon-intensity actuals & 48h forecast paired with a 3D HV Substation generation-mix manifold. |
| **Subsurface Lab** | Dual-world (`F` toggle) subsurface observatory: Mars 2020 Perseverance **RIMFAX Sol 909 Jezero Crater** 3D cutaway GPR trench + rover radar cone & **Apollo 15/17 1973** lunar borehole thermal shafts. |
| **Harbor Basin** | Verified keyless Fintraffic Digitraffic Marine **Baltic / Finland AIS** vessel positions & metadata (15m retry backoff, 1h cache) in a 2.5D Admiralty Model Basin with physically exact **19.47° Kelvin wave V-wakes** and VTS polar rose (demo mode adds simulated quay visits). |
| **Gamma Lab** | Keyless German BfS ODL / EURDEP ambient gamma (`μSv/h`) 3D NaI(Tl) scintillation crystal chamber, darkroom autoradiograph, and cosmic/terrestrial decade caliper. |
| **Grid Hum ENF** | Zero-network pure-Rust Goertzel **50/60 Hz Electrical Network Frequency** resonator (live mic/audio or synthetic grid load; `F` switches 50/60 Hz) with phasor synchroscope spiral & inertia pendulum. |
| **Ocean Cargo Radar** | Live keyless commercial vessel radar pulling real-time **Kystverket** (Norway / North Sea) & **Fintraffic Digitraffic** (Gulf of Finland) Class A AIS plus **NOAA** US East/West Coast shipping lanes & replays — tactical range rings, glowing coastlines, speed-scaled course arrows, graduated trails, and magnified target inset. |
| **Seafloor Canyon Atlas** | Authentic **NOAA NCEI ETOPO 2022** 15-arc-second bathymetry of **Monterey** & **Hudson** submarine canyons: drag-orbit 3D Z-exaggerated seafloor relief, north-up plan view, click-to-inspect grid cells, and synchronized E–W / N–S elevation transects relative to EGM2008. |
| **Polar Ice** | **NOAA/NSIDC Sea Ice Index v4** paired oblique Arctic & Antarctic 25 km concentration plates, 15% ice threshold & pole-hole hatching, seasonal daily extent vs 1981–2010 10th–90th percentile bands, and Sep-16 / anomaly comparison. |
| **Ridgecrest Rupture Replay** | **USGS 2019 M7.1 Ridgecrest** subsurface finite-fault inversion (`336` slip patches) on a drag-orbit 3D inclined fault prism with relative moment-rate timeline + separate **1,800-event USGS ComCat** first-week aftershock catalog & 6-hour histogram. |
| **AERONET Aerosol Prism** | **NASA AERONET V3 Level 2.0** 5-band direct-sun optical depth (`340–1020 nm`): drag-orbit **3D Optical Bench & Refractive Dispersion Prism** projecting wavelength rays onto paired 3D glass AOD columns (Fine/Coarse + Ångström exponent) and a linked diurnal scatter plot. |
| **EIA Eclipse Grid Replay** | **U.S. EIA-930** hourly generation replay of the **April 8, 2024 solar eclipse** (`ERCOT` & `CAISO`): drag-orbit **3D Fuel-Source Monolith Deck** beneath a coronal eclipse ring (reported MW & `Δ`-baseline modes with recessed storage wells) and linked 24h stepped totality curve. |
| **NOAA Wave Spectrum Replay** | **NOAA NDBC 46026** (San Francisco) 47-band directional wave spectral density replay: drag-orbit **3D Spectral Waterfall Relief** with glowing peak contour meshes & segmented timeline rail plus linked 2D spectral density slice separating swell from wind-sea bands. |

### Space, Solar, Orbital, RF & Deep-Space Observatories *(21)*

| Channel | Key Features & Interactive Views |
| --- | --- |
| **Global Tracking** | Multi-layer 3D orthographic aggregate Earth combining live orbital satellites, global air traffic, and threat trajectories. |
| **Orbital Objects** | Live CelesTrak GP elements propagated locally via **SGP4** over a rotating 3D Earth with pass radar, target dwell lock, and animated **Tactical SAT RECON** 3D spacecraft dossier. |
| **Air Traffic** | Live OpenSky + automatic keyless `adsb.lol` global aircraft vectors across 6 map projections, interactive **`[F] SEARCH`** (local + global callsign/ICAO24/reg/squawk lookup), and full Flight Telemetry Dossier. |
| **Solar Activity** | Boiling HDR Solar Disc, GOES X-ray flux, NOAA 3-hour Kp bins (observed/estimated/predicted), live **L1 Upstream Solar-Wind** oscilloscope (`IMF Bz` & `Pdyn`), plus `V`-switchable **Auroral Oval** & **HF Radio** pages. |
| **Auroral Oval** | Live 360×181 NOAA SWPC OVATION global auroral forecast with Natural Earth polar masks, solar twilight, 2.5D curtains, and observer sky-view arcs (`Geo-Fixed` / `Sun-Fixed`). |
| **Earth L1 EPIC** | Live NASA DSCOVR/EPIC full-disc sunlit Earth photography from L1 (~1.5M km) decoded in pure Rust (`jpeg-decoder`) with `FILMSTRIP` & `FULL-DISC` views and subsolar telemetry. |
| **HF Absorption** | Live NOAA SWPC D-RAP global Highest Affected Frequency (`HAF`, MHz) across `2D HAF MAP`, drag-orbit `3D IONOSPHERE`, and 1.8–30 MHz amateur/maritime/aviation `BAND STATUS`. |
| **CNEOS Bolides** | Live NASA/JPL CNEOS atmospheric fireball archive (40-row offline archive incl. Chelyabinsk `441 kt`) with `3D GLOBE` airburst shockwaves, `ALT / ENERGY` scatter, and `HISTORY` timeline. |
| **Exoplanet Atlas** | Live NASA Exoplanet Archive (`TAP`, `<=15 pc`) with conservative Kopparapu habitable-zone orbital deck, drag-orbit `3D GALACTIC` star map, and discovery telemetry. |
| **Asteroid Flyby** | Live NASA/JPL SBDB Close-Approach API (`<=0.05 AU`, 21 days) + **Apophis 2029** (`0.099 LD` sub-GEO) benchmark (`F`) with drag-orbit `3D CORRIDOR`, `RANGE/TDB` 3-sigma scatter, and `SIZE/VEL` kinetic hazard matrix. |
| **Magnetometers** | Live USGS 1-minute XYZ ground observatory array (`CMO` College AK, `BOU` Boulder CO, `TUC` Tucson AZ; real May 2024 G5 Superstorm demo) with volumetric fluxgate coils, drag-orbit `3D HODOGRAM` magnetic tornado, and `GIC dB/dt` monitor. |
| **Earth Rotation** | Live USNO/IERS Bulletin A (`finals2000A.daily`) distinguishing IERS measured (`I`) vs forecast (`P`) across machined `GYRO CONSOLE` polar-wobble gimbal, drag-orbit `3D HELIX` Chandler cylinder, and `UT1-UTC`/`LOD` bench. |
| **Lunar Phase** | Offline SunCalc astronomical ephemeris showing live phase disc, illumination, age, rise/set, and observer Alt/Az. |
| **Solar Butterfly** | NASA Marshall 140-year sunspot area archive (1,907 Carrington rotations, 1874–2016) rendered as a latitude butterfly spectrogram, drag-orbit **3D Solar Magnetic Dynamo** with migrating toroidal belts, and Cycle Lab. |
| **Saturn Rings** | Cassini UVIS 2008 solar ring occultation ingress (`1,811` radial points): drag-orbit **3D Banded Saturn** + translucent horizontal UVIS optical-depth ring system & glowing EUV laser, Transparency/Tau trace, and Ring Optics. |
| **EHT VLBI Array** | Authentic Event Horizon Telescope 2017 **M87\*** 230 GHz 7-station baseline engine: `(u,v)` Earth-rotation aperture plane, **real-time 2D Dirty Beam PSF synthesis** (`F`/click toggles ALMA/APEX/LMT/SMT/SMA/JCMT/PV live!), and 3D Earth VLBI chords. |
| **Cosmic Impact** | Keyless Oulu/NMDB multi-rigidity neutron monitors + **Pierre Auger 25 ns** 19-tank hexagonal Cherenkov air-shower cascade in drag-orbit 3D, Geiger tube bank, and wavefront isochrones. |
| **NASA DSN Now** | Live keyless 5-second **NASA JPL Deep Space Network** XML (`roxmltree`): drag-orbit **3D Steerable Parabolic Cassegrain Dish Gantries** (`Goldstone`/`Madrid`/`Canberra`) firing S/X/Ka beams at Voyager 1/JWST/MRO, `-170 dBm` carrier rack, and Az/El skyplot. |
| **RF Foundry** | Live 0–30 MHz shortwave from the best free public **KiwiSDR** nearby (or your favourite, `receiver = "host:port"`; `V` jumps to the next one): real waterfall, S-meter and demodulated audio (`F`, via `pw-play`/`aplay`) for the stations and bands listed in `~/.config/cybercenter/rf.toml` (number stations such as UVB-76, time signals, broadcast and amateur bands; edits apply live). `W/S` tune, `T` scan, `+/-` span. Optional `rtl_tcp` (`source = "rtl_tcp"`, `CYBERCENTER_RTL_TCP`) or synthetic I/Q engine (`source = "demo"`): drag-orbit **3D RF Occupancy Mesa**, **I/Q Loupe**, and 2D waterfall. |
| **Kepler Transit Lab** | **NASA Kepler MAST Q2 DR25** long-cadence photometry (`TrES-2 b`, `Kepler-10 b`): phase-folded & single-transit light curves in ppm, per-passage event waterfall with gap honesty, and limb-darkened transiting star optic. |
| **Solar Radio Replay** | **NASA Wind/WAVES RAD2** May 2024 G5 superstorm dynamic radio spectrogram (`1.075–13.825 MHz`, May 11 & May 15 sweeps): drag-orbit **3D Burst-Relief Terrain** with glowing Type-II/III spires & flare-onset curtain plus linked vertical frequency and horizontal time cross-sections. |

### Cybersecurity, Operator, Markets & Global Infrastructure *(22)*

| Channel | Key Features |
| --- | --- |
| **Whodis Domain Intel** | Integrated **[Whodis v2](https://github.com/masterhej/whodis)** domain, IP, CIDR & ASN investigatory lab (bridges installed `whodis` CLI with a zero-dependency pure-Rust RDAP/DNS/HTTPS fallback): drag-orbit **3D Attribution Citadel**, **6-Axis Diagnostics Radar + Delegation Cascade + 12-Tile Hardening Matrix**, **3D DNS TTL Cathedral + Dual Lifespan Chronometer + Tech Stack Strata**, interactive **Orbital Pivot Graph** (`V` pivots + breadcrumb trail + semantic diff ledger), and inline **`[F] TARGET`** investigator modal. |
| **Network Threats** | Live packet-ingress radar plotting curved attack trajectories from NetAPI Compromised IPs (~33.8k IPs across 170+ countries) & SANS ISC with real per-country `PROTO`, flow stages, and live `PCAP ▸` readouts. |
| **Global Threats** | 3-section NetAPI Command Deck: rotating **3D World Threat Grid**, **2.5D Geo-Relief Cartography** (177 Natural Earth country polygons + 3D threat spike pylons), and **IP Analysis Stream + Random Deep Inspector**. |
| **Market Tape** | Keyless Yahoo Finance 5-day hourly OHLCV candlesticks, EMA/volume history & intraday quotes (optional Finnhub live price overlay). |
| **Yield Curve** | U.S. Treasury daily par yield curves (3M–30Y) comparing latest vs prior reference dates and 10Y−2Y spread in basis points. |
| **Status Deck** | 3D Infrastructure Citadel tracking official provider status pages (GitHub, Cloudflare, npm, Docker, OpenAI) with cache/expiry honesty. |
| **Release Radar** | 3D Chrono-Monolith vault tracking public GitHub stable releases (`masterhej/whodis`, `stratacat`, `cybercenter`, `aeris` by default), npm tags, and PyPI RSS uploads. |
| **Custom Probe** | User-configured HTTP/HTTPS JSON dot-path metric extractor, threshold alert evaluator & RTT latency monitor with automatic secret redaction. |
| **Socket Matrix** | Live unprivileged `/proc/net` + `/proc/<pid>/fd` **2.5D MDF Patch-Bay** with real-time **NetAPI threat IP cross-join** crimson overdrive, pull-out PID FD Spine cartridges (with secret redaction), and radial port matrix. |
| **Path Prism** | Pure-Rust RFC 1035 UDP/53 split-horizon **DNS Twin-Prism Comparator** (`System` vs `1.1.1.1` vs `9.9.9.9`), drag-orbit **3D Path-Jitter Optical Tunnel** with ECMP braids & loss fractures, and TLS/RDAP handshake chamber. |
| **Pod Forge** | Pure-Rust Docker/Podman Unix-socket & Linux cgroup v2 **Hex-Cell Isolation Honeycomb** with OOM shockwaves, 3-lane kernel **PSI Scope**, and ingress port topology. |
| **LAN Reef** | Passive `/proc/net/arp` L2 neighbor census + IEEE OUI vendor lookup: drag-orbit **3D Hexagonal Subnet Floor** with extruded pylons & crimson **New-MAC Sonar Rings**, polar radar, and OUI ledger. |
| **Trace Lab** | Overlap-safe OTLP critical-path **Span Engine** (`exclusive self_ms`), interactive **Hydraulic Latency Wind Tunnel** (`+/-` dials synthetic delay!), and **Lockbreaker** mechanical contention jaws (`/proc/locks`, tagging OFD `pid:-1`). |
| **Log Radar** | Multi-stream tailer (`CYBERCENTER_LOG_FILES`) with automatic auth-token redaction, drag-orbit **3D 4-Lane Burst Heat-Ridge Terrain**, and polar **EWMA+MAD `1σ–5σ` Z-Score Radar**. |
| **BGP Storm** | Live keyless RIPEstat prefix `bgp-updates` (preserving withdrawals!) + on-demand **RPKI Validation** + Georgia Tech **IODA v2** outages: **16×16 `/8` IPv4 Hilbert Churn Matrix**, Jacquard AS-Path Loom, and IODA scope. |
| **Patch Gravity** | Live keyless **CISA KEV** joined against **FIRST EPSS**: drag-orbit **3D Stepped Exploitation Gravity Well** plunging into a Zero-Day Singularity, Vulnerability Munitions Rack, and EPSS Pareto matrix. |
| **Tor Mesh** | Live keyless **Tor Project Onionoo** relay consensus: drag-orbit **3D Counter-Rotating Guard/Middle/Exit Torus** with pulsing 3-hop circuit chords, circular chord wheel, and Nakamoto ASN Sybil-threshold gauge. |
| **CT Frontier** | Live keyless RFC 6962 **Certificate Transparency** `get-sth` poller + pure-Rust DER SAN scanner & `xn--` homoglyph watch: drag-orbit **3D Binary Merkle Pyramid** with audit beams & Rotary Issuance Press. |
| **Mempool Quarry** | Live keyless `mempool.space/api/v1` fee queue: drag-orbit **3D Isometric Hydraulic Fee-Strata Block-Press** with descending forging ram, fee strata bands, and confirmation dials. |
| **OONI Pressure** | Live keyless **OONI Explorer** censorship aggregation: drag-orbit **3D Geological Censorship Fault-Plane Core Samples** (`OK` / `ANOMALY` / `CONFIRMED BLOCK`), protocol interference matrix, and signal arcs. |
| **Clock Orrery** | Hand-rolled 48-byte **RFC 5905 UDP/123 SNTP** wire probes computing offset, delay, stratum & **Allan Deviation**: Horological Escapement Dial, Allan Scope, and **13-Root DNS Anycast Honeycomb**. |
| **Fleet 42U Rack** | Agentless **3D Isometric 42U Datacenter Chassis Elevation** driven by `CYBERCENTER_FLEET_FILE` NDJSON (`ssh host "cybercenter --emit-host-json"`), 4×4 thermal matrix, and ToR 100GbE switching fabric. |

### System Telemetry, Audio DSP & Host Ops *(8)*

| Channel | Key Features |
| --- | --- |
| **System Telemetry** | 6 hardware pages (`A`/`D`): **Overview** (pixel-digit CPU, per-core sparklines, RAM/PSI, inline GPU, mirrored Net/Disk I/O), **Cores** (per-core curves, temps & frequencies), **Memory** (active/cache/reclaimable/ZRAM/swap/PSI), **GPU** (dual radial Compute & VRAM gauges, clocks, wattage/TDP, fan RPM, multi-GPU switching), **Net & I/O** (per-NIC throughput, NVMe/SATA temps, mounts), and sortable **Tasks**. |
| **Audio Analyzer** | Live 7-mode DSP deck (`Waveform`, `512-pt FFT`, `XY Phase Goniometer`, `64-Band HDR Waterfall`, `360° Polar Radar`, `Dual VU+RTA`, `18-Slice 3D Wave Terrain`) driving optional cross-channel audio reactivity. |
| **World Pulse** | Cross-channel signal bus aggregating audio peaks, host vitality, space weather, threats, markets, probes, and provider status with hysteresis alarm rules. Also posts **upcoming-event alerts** ("in 5 min: E11 Oblique · 5820 kHz USB · 19:00Z", then "ON AIR") from `~/.config/cybercenter/schedule.toml` (UTC times, `*:MM` hourly, weekdays, one-off dates; edits apply live) and runtime events any script appends to `~/.config/cybercenter/events.jsonl` (`{"text":"...","level":"warn"}`, or with `"at"` to schedule one); alerts reach the top-bar ticker and an UPCOMING list. |
| **Process Tree · Event Stream · File Index · Transfers · Manual** | Live OS process hierarchy, local event stream, filesystem index, active host transfer meters, and built-in interactive keyboard reference. |

### Holographic Visualizers & Classic Terminal Streams *(10)*

| Channel | Key Features |
| --- | --- |
| **Starfield** | 6 volumetric HDR cosmic engines: `Deep Space`, `Spiral Galaxy`, ISS-orbit **`Meteor Shower`** (Milky Way + curved glowing Earth limb + city lights + bolide airbursts), `Nebula Cluster`, Doppler-beamed **`Pulsar Array`** (accretion torus, Einstein ring, synchrotron jets & 3D dipole cage), and curving logarithmic-depth **`Warp Tunnel`**. |
| **Wireframe · Plasma · Matrix** | **12 3D/4D Wireframes** (`Trefoil`, `Torus`, `Möbius`, `Klein`, `Lorenz`, `Harmonic Sphere`, `4D Tesseract`, `Double Helix`, `Dyson Core`, `Kerr Black Hole`, `Hyperboloid`, `Hopf Fibration`, mouse-orbitable), **8 HD Plasma Shaders** (`Lava`, `TieDye`, `Vortex`, `Aurora`, `Chrome`, `Mandala`, `Caustics`, `Nebula`), and **6 Matrix Styles** (`Classic` Katakana, `Binary`, `Glitch`, `Reactor`, `BioCode`, `Ghost`). |
| **Code Rain · Hex Dump · Cipher Stream · Randomart · Banners · ASCII Art** | Procedural hacker-terminal classic streams, SSH randomart fingerprints, kinetic block banners, and animated ASCII spacecraft. |

---

## Themes, Layouts, Top Bar & Interactive Controls

### 5 Phosphor Themes (`C`) & 4 Desk Layouts (`V`)

| Phosphor Themes (`C` / `--theme`) | Desk Layouts (`V` / `--layout`) |
| --- | --- |
| `phosphor_mint` — Classic emerald-cyan oscilloscope | `control_desk` — Asymmetric hero stage + condensed 24-channel rail |
| `amber_crt` — Warm vintage amber vector phosphor | `command_grid` — Balanced anchored 6-up operations matrix |
| `arctic_radar` — High-contrast ice-blue naval tactical | `dual_scope` — Anchored side-by-side dual instrument comparison |
| `crimson_ops` — Night-vision tactical red alert | `cinema` — Edge-to-edge focused presentation stage |
| `ultraviolet` — Synthwave neon violet & magenta | `E` / `Enter` — Engage widget in-place, press again for full-screen |

**Pluggable Slim Top Bar & Usage HUD (Opt-In):** Mounted flush at row 0 with zero top padding. Toggle between the clean standard bar (default) and the **Usage HUD** via **`~` → Toggle Usage HUD** or **`~` → Configurations → Top Bar** (customize bar style, row placement, module order, or point `ai_source` / `$CYBERCENTER_USAGE_SOURCE` or `ai_command` / `$CYBERCENTER_USAGE_CMD` at any local JSON emitter — zero hardcoded third-party tool paths and zero network calls).

### Unified `WASD` Controls & Two-Stage Focus

| Scope | Keys | Action |
| --- | --- | --- |
| **Two-Stage Focus** | `E` / `Enter` · `Esc` | Engage highlighted widget (`Mainframe → Widget → Fullscreen`; passive channels jump straight to Fullscreen) · `Esc` steps back one level |
| **Mainframe Navigation** | `WASD` / `↑↓←→` · `Shift+Arrows` | Traverse visible panes & Channels rail spatially · Reorder widget slots |
| **Active Widget / Fullscreen** | `A`/`D` (`←`/`→`) · `W`/`S` (`↑`/`↓`) · `V` · `T` · `F` · `+`/`-` | Tabs/views/projections · Items/rows/time/targets (`WASD` orbits 3D Wireframe) · Alt view/mesh/sort · Lock/Tour toggle (`[TOUR]`/`[LOCK]`) · Search/ref-toggle/site · Zoom/window |
| **Desk & Channels** | `R` · `G` · `V` · `T` · `Tab`/`Shift+Tab` · `PgUp`/`PgDn` · `1`–`0` | Replace widget (searchable 86-channel picker) · Widget config · Cycle layout · Toggle auto-rotate · Next/prev channel · Flip page · Jump to channel 1–10 |
| **DVR · Lens · Post-FX** | `Ctrl+R` · `,`/`.` · `Shift+P` · `Shift+L` · `Shift+Y` | Toggle BLACK BOX Chrono-DVR replay bar · Scrub DVR cursor · Toggle P31 CRT Phosphor Afterglow · Toggle 2.5× Optical Focus Loupe · OSC-52 copy focused Synapse Lens command |
| **Commands & Config** | `~` / `` ` `` / `Ctrl+K` · `C` · `X` · `Z` / `?` · `Space` · `[`/`]` · `F1`–`F12` | Unified Commands & 2-Pane Configurations deck (`Tab` switches tabs; arrow/`WASD` traversal, `Add`/`Delete`/`Replace` slots, enable/disable channels, `Ctrl+S` save) · Cycle theme · Scrollable Source Inspector · Context Help · Pause · Switch dashboards |
| **Safe Quit & Mouse** | `Q` `Q` *(1.5s)* · `Ctrl+Q` · Click / Double-Click / Scroll / Drag | Double-tap `Q` or instant `Ctrl+Q` · Click engages pane & hits tabs/targets/pills · Double-click fullscreens · Scroll zooms/steps · Drag orbits 3D cameras |

---

## Live Data Feeds, Embedded Datasets & Configuration

Cybercenter runs live with **zero API keys** and degrades gracefully if any upstream service is unavailable. Optional tokens (`CYBERCENTER_FINNHUB_TOKEN`, `CYBERCENTER_OPENSKY_CLIENT_ID` / `CYBERCENTER_OPENSKY_CLIENT_SECRET`) can be entered in **`G` → Settings → Providers**. `--demo` performs **zero network calls**.

### Live Keyless Network Feeds

| Provider | Channels | Data Supplied | Min Refresh |
| --- | --- | --- | --- |
| **[NOAA NDBC DART](https://www.ndbc.noaa.gov/dart.shtml)** (`ndbc.noaa.gov/data/realtime2/*.dart`) | **DART Tsunami** | Real-time deep-ocean bottom-pressure water-column buoys (`46404`, `46407`, `46411`) with M2/K1 harmonic tidal detrending | `15m` |
| **[Iowa Environmental Mesonet RAOB](https://mesonet.agron.iastate.edu/json/raob.py)** | **Radiosonde** | Global 00Z/12Z upper-air weather balloon soundings (`KUIL`, `KOAK`, `KDNR`, `KOKX`: pressure, altitude, temp, dewpoint, wind) | `1h` |
| **[NOAA AOML ERDDAP](https://erddap.aoml.noaa.gov/gdp/erddap/)** (`SBD_RealTime`) | **Ocean Drifters** | Live hourly Iridium SBD ocean drifter buoys worldwide (GPS position, SST, SLP, derived surface current velocity) | `1h` |
| **[USGS Earthquake Hazards](https://earthquake.usgs.gov/)** · **[NASA EONET](https://eonet.gsfc.nasa.gov/)** · **[USGS HANS](https://volcanoes.usgs.gov/)** · **[GDACS](https://www.gdacs.org/)** | **Seismology**, **Weather Radar** | Live M2.5+/M4.5+ earthquakes, active & submarine volcanoes, aviation alert levels, and global tropical cyclones | `5m` / `10m` |
| **[RainViewer](https://www.rainviewer.com/)** · **[NOAA NHC](https://www.nhc.noaa.gov/)** · **[Open-Meteo](https://open-meteo.com/)** | **Weather Radar**, **Weather**, **Air Quality** | Live Doppler precipitation PNG tiles, official Atlantic/Pacific hurricane tracks, 7-day forecasts, and CAMS ENSEMBLE AQI/PM2.5/PM10 | `10m` / `15m` |
| **[NOAA SWPC](https://www.swpc.noaa.gov/)** (GOES, Kp, Geospace, OVATION, D-RAP) | **Solar Activity**, **Auroral Oval**, **HF Absorption** | GOES X-ray flux, 3-hour Kp bins, L1 upstream solar wind (`Bz`/`Pdyn`), 360×181 OVATION aurora grid, and D-RAP HF absorption | `5m` |
| **[NASA DSCOVR/EPIC](https://epic.gsfc.nasa.gov/)** · **[NASA/JPL CNEOS](https://cneos.jpl.nasa.gov/fireballs/)** · **[NASA/JPL SBDB CAD](https://ssd-api.jpl.nasa.gov/doc/cad.html)** · **[NASA Exoplanet Archive](https://exoplanetarchive.ipac.caltech.edu/)** | **Earth L1 EPIC**, **CNEOS Bolides**, **Asteroid Flyby**, **Exoplanet Atlas** | Sunlit L1 Earth disc photography, bolide airburst archive, 21-day NEO close approaches, and confirmed nearby exoplanet TAP catalog | `1h`–`24h` |
| **[USGS Geomagnetism](https://geomag.usgs.gov/)** · **[USNO/IERS Bulletin A](https://maia.usno.navy.mil/)** | **Magnetometers**, **Earth Rotation** | 1-minute XYZ geomagnetic observatories (`CMO`/`BOU`/`TUC`) and daily Earth Orientation Parameters (`X/Y`, `UT1-UTC`, `LOD`) | `15m` / `24h` |
| **[CelesTrak](https://celestrak.org/)** · **[OpenSky Network](https://opensky-network.org/)** · **[adsb.lol](https://www.adsb.lol/)** | **Orbital Objects**, **Air Traffic**, **Global Tracking** | NORAD GP orbital elements (propagated via SGP4) and global ADS-B aircraft vectors + on-demand flight search *(OpenSky OAuth2 optional)* | `6h` / `15m` |
| **[NetAPI Compromised IPs](https://netapi.com/compromised-ips/)** (`CC BY 4.0`) · **[SANS ISC](https://isc.sans.edu/)** *(+ `ip-api.com` / `abuse.ch` fallback)* | **Network Threats**, **Global Threats**, **Global Tracking** | Hourly ~33.8k active compromised IPs across 170+ countries (ASN, vector, sensor count) merged with SANS ISC top attackers | `15m` |
| **[Yahoo Finance](https://finance.yahoo.com/)** *(+ optional [Finnhub](https://finnhub.io/))* · **[U.S. Treasury](https://home.treasury.gov/)** | **Market Tape**, **Yield Curve** | 5-day hourly OHLCV candlesticks + intraday quotes and daily par yield curve reference observations (3M–30Y) | `30s` / `6h` |
| **[NOAA CO-OPS](https://tidesandcurrents.noaa.gov/)** · **[NOAA NDBC](https://www.ndbc.noaa.gov/)** · **[USGS Water Data](https://api.waterdata.usgs.gov/)** · **[NESO](https://api.carbonintensity.org.uk/)** | **Coastal Signal**, **Wave Watch**, **River Gauge**, **Grid Pulse** | Observed/predicted tides, offshore buoy waves, continuous river discharge/height, and GB carbon intensity + generation mix | `6m`–`20m` |
| **Provider Status APIs** · **GitHub / npm / PyPI** · **Custom HTTP Probe** | **Status Deck**, **Release Radar**, **Custom Probe** | Official provider status JSON, public release tags/RSS metadata, and user-defined HTTP/JSON/RTT probes | `15s`–`1h` |
| **[RIPEstat](https://stat.ripe.net/)** · **[Georgia Tech IODA](https://ioda.inetintel.cc.gatech.edu/)** · **[CISA KEV](https://www.cisa.gov/known-exploited-vulnerabilities-catalog)** · **[FIRST EPSS](https://www.first.org/epss/)** | **BGP Storm**, **Patch Gravity** | Prefix BGP announcements/withdrawals, RPKI ROA validation, global outage signals, and live KEV + EPSS exploitation scores | `2m`–`30m` |
| **[Tor Onionoo](https://onionoo.torproject.org/)** · **RFC 6962 CT Logs** · **[mempool.space](https://mempool.space/)** · **[OONI Explorer](https://explorer.ooni.org/)** · **RFC 5905 SNTP** | **Tor Mesh**, **CT Frontier**, **Mempool Quarry**, **OONI Pressure**, **Clock Orrery** | Relay consensus & ASN shares, Signed Tree Heads, projected block fee strata, censorship aggregations, and UDP/123 atomic time offsets | `45s`–`5m` |
| **[NASA JPL DSN](https://eyes.nasa.gov/dsn/)** · **[Kystverket](https://kystdatahuset.kystverket.no/)** · **[Fintraffic Digitraffic](https://www.digitraffic.fi/en/marine/)** · **[BfS ODL / EURDEP](https://odlinfo.bfs.de/)** · **[Oulu NMDB](https://cosmicrays.oulu.fi/)** | **NASA DSN Now**, **Ocean Cargo Radar**, **Harbor Basin**, **Gamma Lab**, **Cosmic Impact** | 5-second deep-space dish XML, live Norwegian & Baltic/Finland commercial AIS & Port Call v2, German ambient gamma `μSv/h`, and cosmic-ray neutron monitor flux | `10s`–`5m` |

### Embedded Offline Planetary & Reference Datasets (Zero Network)

- **NASA MGS MOLA 16-ppd Altimetry (PDS MEGDR):** Embedded topographic tiles for Olympus Mons & Hebes Chasma (heights relative to Mars areoid).
- **NASA GSFC Solar Eclipse Predictions (Fred Espenak):** Besselian central-path ephemeris for `2027-08-02 Total`, `2027-02-06 Annular`, and `2024-04-08 Total`.
- **NOAA NCEI Geophysical & Atmospheric Benchmarks:** 2011-03-11 Tohoku M9.1 DART (`doi:10.7289/V5F18WNS`), NOAA IGRA 2.2 June 2021 PNW Heat Dome (`USW00094240`), NOAA Global Drifter Program v2.01 North Atlantic 2012 (`doi:10.25921/x46c-3620`, CC BY 4.0) paired with NOAA STAR delayed-time satellite altimetry (SPURS), NOAA NCEI ETOPO 2022 seafloor relief, NOAA/NSIDC Sea Ice Index v4, NOAA NDBC 46026 47-band wave spectral density, USGS 2019 Ridgecrest finite-fault & ComCat catalog, NASA Wind/WAVES RAD2 May 2024 G5 dynamic radio bursts, NASA AERONET V3 Level 2.0 direct-sun aerosol optical depth, U.S. EIA-930 April 8, 2024 solar eclipse power grid generation, NASA Kepler MAST Q2 DR25 photometry, and May 2024 G5 Superstorm magnetograms.
- **Cartography, Tectonics & Astronomy:** Public-domain Natural Earth 110m/50m coastlines, 177 country borders & city labels; Peter Bird PB2002 tectonic plate boundaries (1,582 polylines); SunCalc (BSD-2-Clause) local solar/lunar ephemeris.

### Config, Credentials & Cache Paths

- **Linux / macOS:** `$XDG_CONFIG_HOME/cybercenter/{config.toml,credentials.toml}` (`0600` credentials) · `$XDG_CACHE_HOME/cybercenter/` — see [config.example.toml](config.example.toml).
- **Windows:** `%APPDATA%\cybercenter\{config.toml,credentials.toml}` (user-private ACL + atomic replace) · `%LOCALAPPDATA%\cybercenter\`.

---

## Development & Verification

```bash
./scripts/check.sh                                                # Format, Clippy (-D warnings), all tests, Lizard CCN <= 10
python3 scripts/pty_check.py target/release/cybercenter --strace  # PTY lifecycle, signals, RSS/CPU & zero-network demo check
./scripts/release.sh && ./scripts/package-linux.sh                # Static Linux musl (x86_64 + aarch64) + .pkg.tar.zst / .deb / .apk
./scripts/release-macos.sh                                        # Native macOS Mach-O release package
powershell -ExecutionPolicy Bypass -File scripts/release-windows.ps1 # Native Windows x64 .exe + .zip release package
```

See [docs/validation.md](docs/validation.md) for multi-OS verification results and [docs/hollywood-checklist.md](docs/hollywood-checklist.md) for attribution boundaries.

---

## License & Copyright

**Copyright © 2026 ALEKSANDR ORESKIN and [CYBERFRACTURE.COM](https://cyberfracture.com).**

Cybercenter is free and open-source software licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**. See [LICENSE](LICENSE) for the full license text and [NOTICE](NOTICE) for complete third-party data and code attributions.
