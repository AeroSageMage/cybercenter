<div align="center">

<h1>C Y B E R C E N T E R</h1>

<p><strong>A native HiDPI Linux, macOS &amp; Windows terminal control wall.</strong><br>
Kitty GPU pixel graphics, keyless live global feeds (NASA EPIC Earth, NOAA D-RAP HF Radio, NASA/JPL CNEOS Bolides &amp; SBDB Asteroid Flybys, NASA Exoplanet Archive, USGS Geomagnetism Magnetometers, USNO/IERS Earth Rotation, USGS Seismology &amp; PB2002 Tectonics, RainViewer/NHC/EONET/GDACS Doppler Hurricane Radar, NetAPI Compromised IPs + 2.5D Geo-Relief, Yahoo Finance, CelesTrak, OpenSky/adsb.lol searchable Air Traffic, Open-Meteo, NOAA SWPC, SANS ISC), 6-page beyond-<code>btop</code> system telemetry, real-time PipeWire/PulseAudio, Core Audio &amp; WASAPI DSP, and 47 live &amp; procedural channels — packed into one native Rust binary.<br>
By <strong>ALEKSANDR ORESKIN</strong> &amp; <a href="https://cyberfracture.com"><strong>CYBERFRACTURE.COM</strong></a>.</p>

<p>
  <a href="https://github.com/masterhej/cybercenter/releases/latest/download/cybercenter-showcase.mp4"><img src="https://img.shields.io/badge/Showcase_Video-Watch_40s_1080p_Demo-00e5a0?style=for-the-badge&amp;logo=vlcmediaplayer&amp;logoColor=0b1114" alt="Watch 40s 1080p Showcase Video"></a>
  <a href="https://github.com/masterhej/cybercenter/releases/latest"><img src="https://img.shields.io/github/v/release/masterhej/cybercenter?style=for-the-badge&amp;color=38bdf8&amp;label=Release" alt="Latest Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0-8b5cf6?style=for-the-badge" alt="License AGPL-3.0-or-later"></a>
</p>

<p>
  <a href="https://github.com/masterhej/cybercenter/releases"><img src="https://img.shields.io/github/downloads/masterhej/cybercenter/total?label=Downloads&amp;color=2dd4bf" alt="Total Downloads"></a>
  <img src="https://img.shields.io/badge/Rust-1.99%2B-f97316?logo=rust&amp;logoColor=white" alt="Rust 1.99+">
  <img src="https://img.shields.io/badge/Linux-x86__64%20%7C%20aarch64-22c55e?logo=linux&amp;logoColor=white" alt="Linux x86_64 and aarch64">
  <img src="https://img.shields.io/badge/macOS-Apple_Silicon_prebuilt-64748b?logo=apple&amp;logoColor=white" alt="macOS prebuilt for Apple Silicon">
  <img src="https://img.shields.io/badge/Windows-x86__64-0ea5e9?logo=windows&amp;logoColor=white" alt="Windows x86_64">
  <img src="https://img.shields.io/badge/Graphics-Kitty_GPU_%2B_Braille-06b6d4" alt="Kitty Graphics Protocol and Braille">
  <a href="https://cyberfracture.com"><img src="https://img.shields.io/badge/CYBERFRACTURE.COM-111827?style=flat" alt="CYBERFRACTURE.COM"></a>
</p>

<a href="docs/cybercenter-showcase.mp4">
  <img src="docs/reel-hero.webp" width="100%" alt="Cybercenter v1.9.0 live animated showcase — 24-Channel Control Wall with Slim Top Bar and Usage HUD, 7 New HOLOCORE v3 Space &amp; Geophysics Observatories, NOAA OVATION Auroral Oval, Volumetric HDR Starfields, HOLOCORE 2.5D/3D Tier 2 Live Channels, Phosphor Theme Wipes, 2D/3D Weather Radar, Seismology Tectonics, and Holographic OPSEC Mainframe">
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

## Try the control wall offline

After [installing Cybercenter](#quick-start), run `cybercenter --demo` for
a deterministic tour with no network requests. If glyphs render poorly,
try `cybercenter --demo --ascii`. Press `Z` for controls and `QQ` to quit.

- **Windows x64, no install:** extract the
  [v1.9.0 portable ZIP](https://github.com/masterhej/cybercenter/releases/download/v1.9.0/cybercenter-x86_64-pc-windows-msvc.zip)
  and run `.\cybercenter.exe --demo` from the extracted folder in PowerShell.
- **macOS:** the [v1.9.0 release](https://github.com/masterhej/cybercenter/releases/tag/v1.9.0)
  includes an Apple Silicon binary. For Intel Mac, [build from source](#build-from-source-rust-199-linux-macos--windows).

## What's New in v1.9.0

- **7 New Flagship HOLOCORE v3 Live Keyless Space & Geophysics Observatories (47 Total Channels):**
  - **`EARTH EPIC` ([`examples/earth-contact-desk.toml`](examples/earth-contact-desk.toml)):** Live **NASA DSCOVR/EPIC** L1 full-disc sunlit Earth imagery decoded in pure Rust (`jpeg-decoder`) with interactive `FILMSTRIP` / `FULL-DISC` views, real-time subsolar coordinates, and Space-Weather L1 geometry telemetry.
  - **`D-RAP HF RADIO` ([`examples/radio-desk.toml`](examples/radio-desk.toml) & `05 SOLAR ACTIVITY` `V`-view):** Live **NOAA SWPC D-RAP** global ionospheric HF blackout & Highest Affected Frequency (`HAF`, MHz) observatory across `2D HAF MAP`, interactive `3D IONOSPHERE` globe, and `BAND STATUS` (1.8–30 MHz amateur/maritime/aviation propagation).
  - **`CNEOS BOLIDES` ([`examples/fireball-desk.toml`](examples/fireball-desk.toml)):** Live **NASA/JPL CNEOS** atmospheric fireball & bolide archive (backed offline by an authentic 40-row NASA/JPL archive featuring Chelyabinsk `441 kt`, Bering Sea `49 kt`, and `2008 TC3`) with interactive `3D GLOBE` shockwave blasts, `ALT / ENERGY` airburst scatter, and `HISTORY` timeline.
  - **`EXOPLANET ATLAS` ([`examples/exoplanet-desk.toml`](examples/exoplanet-desk.toml)):** Live **NASA Exoplanet Archive** (`TAP`) confirmed-worlds observatory with `ORBIT/RADIUS` habitable-zone scatter, interactive `3D GALACTIC` distance star-map, and `DISCOVERY` method telemetry.
  - **`ASTEROID FLYBY` ([`examples/flyby-desk.toml`](examples/flyby-desk.toml)):** Live **NASA/JPL SBDB Close Approach Data API** + **Apophis 2029** (`0.099 LD`, sub-GEO) benchmark (`F` toggle) with interactive drag-orbit `3D CORRIDOR` (log-radial `GEO 0.11 / 1 / 5 / 10 / 20 LD` shells + hyperbolic pulse conduit), `RANGE/TDB` scatter with 3-sigma bars, and `SIZE/VEL` kinetic hazard matrix with `10 kt` / `1 Mt` / `100 Mt` impact iso-energy contours (`1.51 ms` / `662 FPS` in Kitty SHM).
  - **`MAGNETOMETERS` ([`examples/magnetometer-desk.toml`](examples/magnetometer-desk.toml)):** Live **USGS Geomagnetism 1-minute XYZ** observatory array (`CMO` College AK, `BOU` Boulder CO, `TUC` Tucson AZ; real **May 2024 G5 Superstorm** offline demo) featuring `ARRAY DECK` (3 volumetric fluxgate pickup coils, synced strip charts, and `STORM DIAGNOSTICS` + `AURORAL GRADIENT` telemetry), interactive drag-orbit `3D HODOGRAM` magnetic tornado with floor shadow, and `GIC dB/dt` induction monitor (`3.04 ms` / `329 FPS` in Kitty SHM).
  - **`EARTH ROTATION` ([`examples/earth-rotation-desk.toml`](examples/earth-rotation-desk.toml)):** Live **USNO/IERS Bulletin A** (`finals2000A.daily`) explicitly separating IERS observed (`I`, solid) vs USNO forecast (`P`, dashed), with cached machined 96-segment `GYRO CONSOLE` polar-wobble vernier gimbal, interactive drag-orbit `3D HELIX` space-time Chandler cylinder, and `SPIN BENCH` (`UT1-UTC` phase drift & fortnightly lunar-tide `LOD` oscillations — `1.37 ms` / `729 FPS` in Kitty SHM).
- **License Update:** Relicense Cybercenter under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** while preserving full copyright & third-party attributions in [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).

### Earlier Highlights (v1.8.0)

- **Flagship HOLOCORE v3 NOAA SWPC OVATION Auroral Oval Observatory (`AURORAL OVAL` & `05 SOLAR ACTIVITY`):**
  - Pulls live global 360×181 **NOAA SWPC OVATION** short-term auroral intensity forecasts (`services.swpc.noaa.gov/json/ovation_aurora_latest.json`) with separate observation and valid UTC timestamps, magnetic-pole alignment, and zero API keys.
  - Integrated directly into **`05 SOLAR ACTIVITY`** (press **`V`** to switch between `Observatory`, `TwinPoles`, `NorthDetail`, and `SouthDetail` plus a 5th `AURORA` metrics row) and available as dedicated channel **`40 AURORAL OVAL`** (selectable via `R` Widget Picker or launched with [`examples/aurora-desk.toml`](examples/aurora-desk.toml)).
  - Renders inside a unified static-cached Kitty GPU slot (`0 B/frame` steady-state, ~`208 µs/frame` in Kitty SHM) using embedded Natural Earth polar land masks, VALID-time solar twilight shading, a 5-stop monotonic palette transfer LUT, 2.5D translucent auroral curtains, observer sky-view elevation arcs (`A`/`D` views, `F` Geo-Fixed / Sun-Fixed frame), and full half-block + `--ascii` fallbacks.
- **Volumetric HDR Cosmic Starfield Overhaul (`Meteors`, `Pulsars`, and `Warp`):**
  - **`Meteors` (`MeteorShower`):** Cached volumetric ISS-orbit sky backdrop (diagonal Milky Way dust band with dark central rift and micro-star clusters + subpixel-antialiased curved Earth horizon with floating 557 nm oxygen airglow, nightside occlusion, and golden metropolitan city-light clusters) crossed by an off-screen upper-left radiant fan of 26 Perseid meteors and 5 staggered incandescent bolides with temperature-graded ionization wakes, crackling spark trails, tapered lens flares, and scattering fragmentation airbursts (`2.82 ms` / `354 FPS` in Kitty SHM).
  - **`Pulsars` (`PulsarArray`):** Single-pass `2px` Q8 fixed-point bilinear volumetric HDR shader rendering continuous swirling, Doppler-beamed relativistic accretion plasma tori, Einstein photon-ring halos, feathered Crab-Nebula synchrotron clouds, and smooth Gaussian collimated jet plumes — layered with rotating 3D magnetic dipole cages, streaming plasma beads, twin helical jet filaments, Mach shock knots, tapered + horizontal anamorphic lens flares, a curved Roche-lobe tidal stream from an orbiting companion star, and a distant sister pulsar (`5.18 ms` / `193 FPS` in Kitty SHM).
  - **`Warp` (`WarpTunnel`):** Infinite-resolution curving logarithmic-depth (`ln(r)`) `4px` Q8 bilinear volumetric hyperspace plasma vortex with helical plasma currents, geometrically spaced relativistic compression shockwaves, smooth outer Doppler redshift, a clean glowing singularity pinhole, curved holographic arc slivers, and 4-segment tapered radial lightspeed needles (`5.30 ms` / `189 FPS` in Kitty SHM).

### Earlier Highlights (v1.7.0)

- **Flagship HOLOCORE 2.5D/3D GPU Redesign for All 8 Tier 2 Live Channels (Now Live on the 24-Channel Control Wall):**
  - Expanded the default Control Wall to show **all 24 channels (`01–24`)** on a condensed single-row `CHANNELS` rail with zero wasted vertical padding, bringing **Coastal Signal**, **Grid Pulse**, **Wave Watch**, **River Gauge**, **Yield Curve**, **Air Quality**, **Status Deck**, and **Release Radar** directly onto the main desk.
  - Built a shared zero-allocation 2.5D/3D GPU stage ([`src/holo/stage25d.rs`](src/holo/stage25d.rs)) powering flagship holographic instruments across all 8 channels: **Status Deck** (3D Infrastructure Citadel), **Release Radar** (3D Chrono-Monolith Release Vault tracking `masterhej/whodis`, `stratacat`, `cybercenter`, and `aeris` by default), **Grid Pulse** (3D HV Substation Manifold + 2.5D Carbon Ribbon), **Coastal Signal** (hydrographic tide telemetry chamber), **Air Quality**, **Wave Watch**, **River Gauge**, and **Yield Curve** — all running at `<1.2 ms/frame` in Kitty SHM.
- **HOLOCORE NOAA SWPC Geospace Upstream Solar-Wind Scope (`05 SOLAR ACTIVITY`):**
  - Fullscreen Solar Activity now includes a unified static-cached (`0 B/frame` steady-state) dual-chamber **Upstream Wind / L1** oscilloscope pulling live 1-minute **NOAA SWPC Geospace** `IMF Bz` (`nT`) and proton dynamic pressure `Pdyn` (`nPa`), with 2.5D extruded holographic ribbons, exact zero-crossing north/south color splits (`SOUTH` storm-coupling alert), shock-pressure highlights (`>= 5 nPa`), honest missing-minute gap markers, and full preservation of `Kp | 48h pred max`.
- **Tier 1 Workflow & Engine Upgrades:**
  - Lean **1–24 widget dashboards** keep exactly the panes you configure, Config supports **Add/Delete slots**, the **Widget Picker** searches titles, config keys, and feed descriptions, `X` opens a **scrollable wrapped Source Inspector**, Solar Activity plots the **NOAA 3-hour Kp timeline** (observed/estimated/predicted bins), and opt-in `CYBERCENTER_KITTY_ZLIB=1` compresses Kitty Direct graphics over slow SSH links.

### Earlier Highlights (v1.6.0)

- **Two-Stage Mainframe / Active Widget Focus & Anchored Spatial Navigation:**
  - In **Mainframe** mode, `WASD` and `↑↓←→` traverse visible panes spatially across anchored pages (and scroll the `CHANNELS` rail in Control Desk with single-slot local pin swapping — zero layout reshuffling) without accidentally mutating widget internals.
  - Press **`E` / `Enter`** (or click a pane) to **Engage** a widget in place — activating a solid heavy border, inverted `◆ TITLE` badge, `[ESC]` tag, and a dynamic widget-specific footer so `WASD`/arrows control that widget's tabs, items, rows, or 3D camera. Press **`E` / `Enter`** again for Fullscreen, and **`Esc`** steps cleanly back one level (`Fullscreen → Widget → Mainframe`; passive display-only channels jump directly between Mainframe and Fullscreen).
- **Config Overhaul — 2-Pane Arrow Traversal & Visible Widgets Replacement:**
  - Browse **`~` → Configurations** (or **`G`** on any widget) with natural 2-pane arrow/`WASD` navigation (`↑`/`↓` or `W`/`S` traverses items, `→`/`D`/`Enter` enters fields, `←`/`A`/`Esc` backs out to sections, `Esc` in inline editing discards drafts cleanly).
  - New **`Visible Widgets`** section (and Row 0 `Widget type` on every widget section) marks `●` visible, `○` off-page, and `⊘` `[OFF]` slots, opens a description-searchable 40-channel **`REPLACE WIDGET`** chooser (`Enter`/`R`, auto-enabling `[OFF]` channels while preserving slot IDs), provides explicit **Add widget** / **Delete** slot controls, and supports `Shift+↑`/`Shift+↓` slot & Top Bar module reordering.
- **Streamlined WASD-Clustered Keymap & Context-Aware 3-Column Help (`Z` / `?`):**
  - Unified all interactive controls into one consistent left-hand `WASD` cluster backed by a single declarative keymap table (`A`/`D` horizontal tabs/views/yaw · `W`/`S` vertical items/rows/pitch · `V` layout or widget alt-view/mesh/sort · `T` auto-rotate or tour/reset/shuffle · `F` search/strike/inspect · `+/-` zoom/window · `R` replace · `G` config · `C` theme · `X` source · `QQ` / `Ctrl+Q` safe quit), moving rare global toggles (CRT, Usage HUD, Audio-reactive, ASCII, Reduced colors) cleanly into `~` Commands & Config.
- **HOLOCORE Engine Performance Overhaul (2.5–8.9× Faster GPU Rendering, Bit-Exact VFX):**
  - **2.47× mean speedup** on Kitty SHM (`7.17 ms → 2.90 ms`, **345 FPS** mean across all 33 scenes at 160×50), **5.09× faster** Linux SHM flush via persistent hardlink-`mmap` buffers (`1.85 ms → 0.36 ms`), and **4.25× faster** worst-case frame time (**127 FPS** floor) — plus **2.46× faster** Kitty Direct with **−7.3 MiB** lower peak RSS and **1.2×** faster Unicode fallback.
  - Persistent multi-threaded worker pool + **AVX2 / NEON / SWAR** RGBA blending, `rgb24` packing, scanline shading, base64 encoding, and a unified 12 MiB LRU backdrop cache deliver massive per-channel gains (`Audio Waterfall` **8.89×**, `Plasma Aurora` **7.84×**, `2D Weather Radar` **5.31×**, `Plasma TieDye` **4.79×**, `OPSEC Maze3D` **4.64×**, `3D Wireframe` **3.77×**, `Lorenz Attractor` **3.52×**, `Spiral Galaxy` **3.22×**, `3D Radar Globe` **2.98×**) with zero loss in visual fidelity.
- **Slim Flush HOLOCORE Top Bar & Pluggable Usage HUD (Opt-In):**
  - Replaced the legacy multi-row masthead with a flush-left **1-row HOLOCORE Command Canopy** mounted at row 0 with zero top padding and zero gap row — reclaiming 3–4 vertical rows on desktop.
  - Toggle anytime via **`~` → Toggle Usage HUD** or **`~` → Configurations → Top Bar** between the clean **standard top bar** (default for new users) and the **Usage HUD layout** (worker lane pips, 8-step fractional quota meters, paired sub-pool bars, custom values/billing, 24h run counts or custom summary text, and alert badges).
  - Completely vendor-neutral and bring-your-own-tool: point **`~` → Configurations → Top Bar** (or `[top_bar]` in `config.toml`) at any local **JSON snapshot file** (`ai_source` / `$CYBERCENTER_USAGE_SOURCE`) or **local command** (`ai_command` / `$CYBERCENTER_USAGE_CMD`) emitting a simple open JSON schema — zero hardcoded third-party tool paths and zero network calls.
  - Customize every aspect in **`~` → Configurations → Top Bar** (with live candidate preview): switch bar styles (`Auto`, `Compact`, `Dual`, `Hidden`), cycle modules cleanly through `Row 1 → Row 2 → Off` (`Enter`/`Space`), rearrange order (`Shift+↑`/`Shift+↓`), or reset defaults.
- **Permanent Target Tracking & Click-to-Lock Across All Touring Channels:**
  - Every touring channel (**Weather Radar**, **Air Traffic**, **Orbital Objects**, **Seismology**, **Global Threats**, **Weather**, and **Market Tape**) now includes a clickable **`[TOUR]` / `[LOCK]`** pill and true **`T`** toggle to disable or resume tour mode on demand.
  - Click directly on any **hurricane** (on the 2D/3D radar map or storm roster pills), **aircraft** or **satellite** (on the map/globe or in `V` List view), **seismic event** (on the 3D globe), **country** (on the World Threat Grid), **weather station**, or **watchlist ticker** to track that single item permanently by ID across live feed refreshes.
- **`11 SEISMOLOGY` — Global Tectonic & Seismic Observatory (5 Categories):**
  - Categorizes live seismic activity across **`ALL`**, **`QUAKES`** (global earthquakes with tangent-plane expanding P-wave & S-wave shockwaves, depth-coded hypocenters, and tsunami warning beacons), **`VOLCANO`** (active surface volcanoes with 3D holographic caldera cones & rising ash plumes), **`SUBSEA`** (underwater volcanoes & hydrothermal vents with ROV sonar rings and live USGS submarine tremor swarm coupling), and **`PLATES`** (1,582 embedded **PB2002** tectonic plate boundaries colored by `SUB` subduction trenches, `DIV` mid-ocean ridges, and `TRF` transform faults with kinetic `mm/yr` slip pulses).
  - Right-docked Orbital-style **Seismic PIP** with 6 glitch-lock transitions, 1.0px chamfered cyber pointer, and category-specific live GPU mini-visualizers (3-axis broadband seismograph, 4-tier 3D caldera + magma chamber, abyssal ROV sonar cross-section, and dynamic `SUB`/`DIV`/`TRF` plate-fault tomography).
- **`03 WEATHER RADAR` — 2D Multi-Projection & 3D Holographic Globe Doppler Radar (`2D RADAR` & `3D GLOBE`):**
  - Automatically tours global hurricanes, typhoons, and tropical cyclones sourced live from **NASA EONET**, **NOAA NHC**, and **GDACS** (enriched with **Open-Meteo** storm-eye barometric pressure/gusts and live **RainViewer** Doppler precipitation tiles decoded in pure Rust).
  - **`2D RADAR`** fills the entire map edge-to-edge across **6 selectable projections** (`Mercator`, `Equirectangular`, `Ortho 3D`, `Azimuthal`, `Mollweide`, `Sinusoidal` via `V` or clickable tabs) with scanline-shaded continents, 177 embedded Natural Earth country borders, decluttered coastal city/island/country landmarks, hemisphere-accurate Coriolis spiral rainbands, historical intensity tracks, and 24h/48h/72h forecast cones.
  - **`3D GLOBE`** (`A`/`D` or `←`/`→`, mouse-drag orbitable) wraps live RainViewer precipitation, tangent-plane 3D Coriolis hurricane spirals, great-circle tracks, front-hemisphere landmarks, and a glowing meridian Doppler sweep across a translucent Fresnel holographic Earth — linked via a 1.0px chamfered cyber pointer to the right-docked Orbital **Hurricane PIP** (eye-wall cross-section, barometric trough, and wind histogram).
- **Interactive Air Traffic Search & Flight Telemetry Dossier (`08 AIR TRAFFIC`):**
  - Engage Air Traffic (`E`/`Enter`) and press **`F`** (or click **`[F] SEARCH`**) to search flights live by callsign, ICAO24 hex, registration, aircraft type, operator/country, or squawk — filtering local vectors instantly and querying keyless **`adsb.lol`** globally on demand (`Enter` locks camera & tracking while preserving zoom).
  - Upgraded right-hand **Flight Telemetry Dossier** displaying callsign, ICAO24 hex, squawk (with `7500`/`7600`/`7700` emergency highlight), aircraft type/registration, operator/country, barometric altitude + vertical climb/descent rate (`fpm`), speed, heading, coordinates, and observer range/bearing.
- **Unified `~` Commands & Configurations Deck + Visible Widgets & Two-Stage Focus:**
  - Press `~` (or `` ` `` / `Ctrl+K`) and press `Tab` to switch seamlessly between **`COMMANDS`** and **`CONFIGURATIONS`** (`Home`, **`Visible Widgets`**, **`Channels`**, `Display`, `Feeds & Refresh`, `Dashboards`, `Rotation`, `Finnhub`, `OpenSky`, **`Top Bar`**, and per-channel settings).
  - Traverse Config naturally with **2-pane arrow / `WASD` navigation** (`↑`/`↓` or `W`/`S` traverses items; `→`/`D`/`Enter` opens fields or the 40-channel **Replace Widget** chooser; `←`/`A`/`Esc` steps back; `Shift+↑`/`Shift+↓` reorders slots or top-bar modules).
  - Two-stage desk focus keeps multi-widget navigation predictable: in **Mainframe** mode, `WASD` and arrow keys traverse visible panes spatially; press **`E` / `Enter`** to **Engage** a widget (solid border + dynamic widget footer) so `WASD` / arrows control its tabs, items, or 3D camera, press **`E` / `Enter`** again for **Fullscreen**, and press **`Esc`** to drop back one level at a time.
  - Disable or re-enable any of the 40 built-in channels in **Configurations → Channels** (`Space`/`Enter`) — disabled channels are hidden from the desk and navigation and consume zero rendering or network polling.
- **Tier 1 Control-Wall Workflow & Tier 2 Live Channel Expansion:**
  - Tier 1 highlights: **lean 1–24 widget dashboards** keep exactly the panes you configure, and the default Control Wall displays all **24 channels** (`01–24`, including all 8 Tier 2 channels) on a condensed single-row `CHANNELS` rail; Config provides **Add/Delete slots**; the **description-searchable Widget Picker** matches titles, config keys, and feed descriptions; `X` opens a **scrollable wrapped Source Inspector**; Solar Activity plots the **NOAA 3h Kp timeline** in observed/estimated/predicted 3-hour bins; and opt-in `CYBERCENTER_KITTY_ZLIB=1` compresses Kitty graphics on slow SSH links.
  - Eight opt-in **HOLOCORE GPU Tier 2 live channels** — **Coastal Signal**, **Grid Pulse**, **Wave Watch**, **River Gauge**, **Yield Curve**, **Air Quality**, **Status Deck**, and **Release Radar** — are available from the Widget Picker and demonstrated together in [`examples/research-wall.toml`](examples/research-wall.toml).
- **16-Channel Control Wall, Channel-Only OPSEC Mainframe & Polish Fixes:**
  - Default Control Wall expanded to 16 channels (adding **Weather Radar** and **Seismology**; **OPSEC Mainframe** is now strictly a standard channel with no special CLI flags or errant shortcuts).
  - Includes the `09 NETWORK THREATS` / `10 GLOBAL THREATS` 3-section NetAPI Command Deck (3D World Threat Grid, 2.5D Geo-Relief across 177 Natural Earth borders, IP Analysis Stream), holographic `Breach` / `0-Day` / 4-topology `Onion` views, and left-hand `WASD` + `~` controls.
  - Fixed automatic dashboard rotation replaying the full-screen switch wipe transition (**#2** — manual switches keep transitions; unattended timer rotation switches cleanly) and fixed Weather/Feeds settings clipping long saved lists at 80 columns (**#3** — now shows item counts, ellipsized previews, and widget scope info).

---

## Why Cybercenter?

Most terminal dashboards choose between **theatrical eye candy** (fake shell loops) or **plain text tables** (functional but flat). **Cybercenter** fuses both into a single deterministic Rust executable with its own bespoke dual-tier graphics engine (**HOLOCORE**):

| Pillar | What Cybercenter Ships |
| --- | --- |
| **HOLOCORE HiDPI GPU Engine** | Multi-threaded **AVX2 / NEON / SWAR** native-resolution RGBA32 pixel engine (**127–1,254 FPS** across all 33 scenes) rendering directly into **Ghostty, Kitty, WezTerm, and Konsole** at `z=-1` (hardlink-`mmap` POSIX `/dev/shm` on Linux and `shm_open` + `mmap` on macOS locally; streaming `f=24` direct over SSH and in WezTerm on Windows) with automatic razor-sharp 2×4 Braille, half-block, and `--ascii` fallback on **Windows Terminal**, `tmux`, or any terminal. |
| **Zero-Key Live Global Feeds** | Works immediately on first run with real keyless feeds: **USGS Earthquakes + NASA EONET + USGS HANS + GDACS + PB2002 Tectonics**, **RainViewer + NOAA NHC + EONET + GDACS Doppler Hurricane Radar**, **NetAPI Compromised IPs (CC BY 4.0) + SANS ISC** (~33.8k live threat IPs across 170+ countries), **Yahoo Finance** intraday OHLC candlesticks, **CelesTrak** SGP4 orbital mechanics, **OpenSky + keyless `adsb.lol`** searchable airspace radar, **Open-Meteo** 7-day forecasts, and **NOAA SWPC** solar X-ray/Kp/wind space weather. |
| **Beyond-`btop` 6-Page Telemetry** | Dedicated `Overview`, `Cores`, `Memory`, `GPU` (Linux AMD/Intel `drm`/`hwmon` + NVIDIA `nvidia-smi`; macOS Apple Silicon &amp; discrete `IOAccelerator`; Windows display registry + NVIDIA `nvidia-smi`), `Net & I/O`, and sortable interactive `Tasks` (`procfs` on Linux, Mach/`sysctl`/`libproc` on macOS, Win32/NT `NtQuerySystemInformation`/`GetIfTable2`/`ToolHelp32` on Windows). |
| **Real-Time Audio DSP Deck** | Live PipeWire / PulseAudio (Linux), Core Audio (macOS, with automatic BlackHole / Loopback / Soundflower monitor detection), and WASAPI (Windows, mic + Stereo Mix / VB-Cable / Voicemeeter loopback) capture powering a 7-mode analyzer (**Waveform, 512-pt FFT Spectrum, XY Phase Goniometer, 64-Band HDR Waterfall, 360° Polar Radar, VU+RTA, 3D Wave Terrain**) plus live cross-channel audio reactivity. |
| **6-View OPSEC Mainframe** | Available as channel **16 OPSEC MAINFRAME** (or assignable/toggleable via Configurations → Channels): **Gibson Holographic Mainframe Core (`Breach`)**, **3D Raycast Cyber-Maze Worm Hunt (`Maze3D`)**, **4D Hyper-Pipes Immune System (`Pipes4D`)**, **Procedural Breach Terminal (`Term`)**, **Holographic Kernel Memory Manifold & Ring-0 Privilege Torus (`0-Day`)**, and **3D Morphing Darknet Onion Trace (`Onion`)** — with automatic theme-contrary danger colors. |
| **One Native Binary, Zero Bloat** | Single stripped static Linux `musl` (`5.2–6.4 MiB`), native macOS ARM64 Mach-O (`4.8 MiB`), or native Windows x64 PE (`5.9 MiB` `.exe` / `2.9 MiB` `.zip`) binary — zero third-party runtime dependencies, zero telemetry, private credential storage (`0600` on Unix, protected user-private ACL on Windows), and verified zero network syscalls in `--demo` mode. |

---

## High-Resolution Screenshots (1920×1080 HOLOCORE GPU)

| 16-Channel Control Wall & Slim Top Bar | `03 WEATHER RADAR` — 2D Mercator & Hurricane PIP |
| :---: | :---: |
| [<img src="docs/shot-control-wall.png" alt="Cybercenter 16-Channel Control Wall with Slim Flush Top Bar, Orbital Sat Recon, Telemetry, Market Tape, Audio DSP, Global Threats, and OPSEC">](docs/shot-control-wall.png) | [<img src="docs/shot-weather-radar.png" alt="Cybercenter Weather Radar 2D Mercator showing Hurricane Vesper Cat 4, forecast cone, coastal landmarks, and Orbital Hurricane PIP">](docs/shot-weather-radar.png) |
| **`11 SEISMOLOGY` — PB2002 Tectonics & Seismic PIP** | **`10 GLOBAL THREATS` — 2.5D Geo-Relief Cartography** |
| [<img src="docs/shot-seismology.png" alt="Cybercenter Seismology 3D holographic globe with PB2002 tectonic plates, P/S-wave shockwaves, and 3-axis Seismic PIP">](docs/shot-seismology.png) | [<img src="docs/shot-global-threats.png" alt="Cybercenter Global Threats 2.5D Geo-Relief country extrusion with 3D threat pylons and Orbital Threat PIP">](docs/shot-global-threats.png) |
| **`12 SYSTEM TELEMETRY` — GPU Radial Gauges & HDR** | **`16 OPSEC MAINFRAME` — Holographic Breach EMP Purge** |
| [<img src="docs/shot-telemetry-gpu.png" alt="Cybercenter System Telemetry GPU page with dual HiDPI radial gauges and HDR thermal/power histories">](docs/shot-telemetry-gpu.png) | [<img src="docs/shot-opsec.png" alt="Cybercenter OPSEC Mainframe Breach core during EMP Purge countermeasure strike">](docs/shot-opsec.png) |

---

### HOLOCORE GPU Tier 2 Research Wall

Preview all eight opt-in live data channels in an animated two-desk,
12-widget wall without fetching live feeds:

```sh
cargo run --release -- --demo --config examples/research-wall.toml
```

**Bay Area Field Desk** combines Wave Watch, Release Radar, Air Quality,
Coastal Signal, River Gauge, and Weather for configurable Bay Area
stations and cities. **Operations Desk** combines Status Deck, Yield
Curve, Grid Pulse, System Telemetry, World Pulse, and a 3D Wireframe.
Use `[` / `]` to switch desks and `E` / `Enter` to engage or fullscreen a
pane. Replace `--demo` with `--live` to request the public feeds. On
narrow terminals, PgUp/PgDn switches panes.

## Live Motion Tour

### Weather Radar, Seismology, Global Threats, Orbital & Airspace

<p align="center">
  <a href="docs/cybercenter-showcase.mp4">
    <img src="docs/reel-geospatial.webp" width="100%" alt="Cybercenter 2D/3D Weather Radar, Seismology Tectonics, Global Threats 2.5D Geo-Relief, Orbital Sat Recon, Air Traffic, and Network Threats">
  </a>
</p>

- **Orbital Objects (`SGP4`):** Propagates live CelesTrak TLE orbits over a rotating 3D orthographic Earth with pass radar, target dwell lock, and a top-right **Tactical SAT RECON** 3D spacecraft schematic + dossier card featuring randomized CRT static-acquisition transitions on every target switch (plus an abridged recon inset right inside the main Control Wall).
- **Air Traffic (6 Projections + Live Flight Search):** Live global aircraft vectors via OpenSky (or keyless `adsb.lol` automatic fallback) switchable across **Mercator**, **Equirectangular**, **Orthographic 3D**, **Azimuthal Polar**, **Mollweide**, and **Sinusoidal** map projections with centered target crosshairs, interactive **`[F] SEARCH`** (local + keyless global `adsb.lol` callsign/hex/registration/squawk lookup), and a full **Flight Telemetry Dossier**.
- **Network Threats (Live Packet Ingress Telemetry):** Aspect-locked global threat radar plotting glowing curved incoming packet trajectories from live NetAPI compromised IP clusters and SANS ISC top attackers onto your configured observer location, paired with real per-country `PROTO` (`TCP/445`, `TCP/22`, `UDP/500`, `TCP/3389`, etc.), flow pipeline stage (`SYN` / `TRANSIT` / `INSPECT` / `DROP!`), and a live `PCAP ▸` packet capture readout (source IP, ASN, L4 TCP/UDP flags, payload size, vector, and sensor count).
- **Global Threats (`10 GLOBAL THREATS` — 3-Section NetAPI Command Deck):** Directly below Network Threats, combining a **continuously rotating 3D World Threat Grid**, **2.5D Geo-Relief Cartography** (177 embedded Natural Earth country borders + 3D regional threat spike pylons), and a **flowing IP Analysis Stream + Periodic Random Deep Inspector** (engage with `E`/`Enter`, then `A`/`D` or `←`/`→` switch section, `W`/`S` or `↑`/`↓` step country, `T` lock/unlock tour, `F` inspect IP).
- **Seismology (`11 SEISMOLOGY` — Tectonic & Seismic Observatory):** Rotating 3D holographic Earth with embedded PB2002 subduction trenches, mid-ocean spreading ridges, and transform faults, categorized across `ALL`, `QUAKES`, `VOLCANO`, `SUBSEA`, and `PLATES` with P/S-wave shockwaves, 3D volcanic cones, abyssal ROV sonar vents, and category-specific Orbital PIP visualizers.
- **Coastal Signal:** Compare UTC-aligned observed and predicted water levels from a selectable seven-digit [NOAA CO-OPS tide station](https://tidesandcurrents.noaa.gov/). The 24-hour history and 12-hour forecast use MLLW metres, expose sample age and quality flags, and leave gaps rather than inventing measurements.
- **Grid Pulse:** Track Great Britain's half-hourly national carbon-intensity actuals and 48-hour forecast beside the live generation mix from the [NESO Carbon Intensity API](https://api.carbonintensity.org.uk/). Actual, forecast, cached, and missing data remain visually distinct.
- **Wave Watch:** Actual offshore wave height, dominant period, and incoming direction from a selectable [NOAA buoy](https://www.ndbc.noaa.gov/faq/measdes.shtml). The 24-hour trace leaves gaps where the buoy didn't report a wave measurement. Not a forecast or navigation product.
- **River Gauge:** Plot the last 24 hours of continuous USGS discharge (`ft³/s`) and gauge height (`ft`) for a configurable [USGS Water Data](https://api.waterdata.usgs.gov/ogcapi/v0/collections/continuous/items) station, marking provisional observations and gaps.
- **Yield Curve:** Compare the two latest published [U.S. Treasury par yield curves](https://home.treasury.gov/treasury-daily-interest-rate-xml-feed), from 3 months to 30 years. Shows the 10-year minus 2-year spread in basis points and each curve's reference date. Daily reference data, not intraday quotes.
- **Air Quality:** Compare modeled current and 48-hour US AQI, PM2.5, and PM10 for up to three configured cities from [Open-Meteo / CAMS ENSEMBLE](https://open-meteo.com/en/docs/air-quality-api). This is model output, not a regulatory monitor reading.
- **Status Deck:** GitHub, Cloudflare, and npm by default, with Docker and OpenAI available in Widget Settings. Shows what the providers report, when each source was checked, and whether a result is cached or expired. It does not test your connection.
- **Release Radar:** Tracks up to four public targets. Use `owner/repo` for GitHub stable releases, `npm:typescript` for npm’s latest tag, or `pypi:rich` for the newest upload reported by PyPI RSS. npm shows the check date, not a publication date. No credentials or package downloads.
- **Weather Radar (`03 WEATHER RADAR` — 2D 6-Projection & 3D Fresnel Globe):** Full-bleed edge-to-edge **2D multi-projection** radar (`Mercator`, `Equirect`, `Ortho 3D`, `Azimuth`, `Mollweide`, `Sinusoid`) and mouse-orbitable **3D holographic Fresnel globe** with scanline landmasses, 177 country borders, decluttered coastal/city/country landmarks, live RainViewer precipitation, Coriolis spiral rainbands, historical tracks, 72h forecast cones, and an Orbital Hurricane Telemetry PIP.

---

### Beyond-`btop` 6-Page System Telemetry

<p align="center">
  <a href="docs/cybercenter-showcase.mp4">
    <img src="docs/reel-telemetry.webp" width="100%" alt="Cybercenter 6-page System Telemetry: Overview, Cores, Memory, GPU radial gauges, Net and Disk I/O, and live Tasks">
  </a>
</p>

Engage **System Telemetry** (`E`/`Enter`) and press `A`/`D` or `←`/`→` to step through six purpose-built hardware pages (`W`/`S` or `↑`/`↓` scroll rows, `V` cycles sort/GPU/scale, `+`/`-` adjusts chart window):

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
- **3D/4D Wireframe Engine (12 Models — engage with `E`/`Enter`, `WASD`/arrows or mouse-drag to orbit, `V` to cycle model, `T` to reset):** `Trefoil Knot`, `Torus`, `Möbius Strip`, `Klein Bottle`, `RK4 Lorenz Attractor`, `Harmonic Sphere`, `4D Tesseract`, `Double Helix`, `Dyson Core`, `Kerr Black Hole`, `Hyperboloid`, and `Hopf Fibration`.
- **HD GPU Visualizers:** **8 Plasma Shaders** (`Lava`, `TieDye`, `Vortex`, `Aurora`, `Chrome`, `Mandala`, `Caustics`, `Nebula`), **6 Starfield Engines** (`Deep Space`, `Spiral Galaxy`, ISS-orbit volumetric **`Meteor Shower`** with Milky Way + glowing Earth limb + bolide airbursts, `Nebula Cluster`, volumetric Doppler-beamed **`Pulsar Array`** with helical synchrotron jets & 3D dipole cages, and curving logarithmic-depth volumetric **`Warp Tunnel`**), **6 Matrix Styles** (`Classic` Katakana, `Binary`, `Glitch`, `Reactor`, `BioCode`, `Ghost`), plus an animated boiling HDR **Solar Disc** (with `V`-switchable **NOAA OVATION Auroral Oval** dual-pole views and L1 upstream solar-wind scope) and **Lunar Phase Observatory**.

---

## OPSEC Mainframe Channel (`16 OPSEC MAINFRAME`)

<p align="center">
  <a href="docs/cybercenter-showcase.mp4">
    <img src="docs/reel-opsec.webp" width="100%" alt="Cybercenter OPSEC Mainframe: Holographic Gibson Breach Core with EMP Purge, Maze3D Raycast Worm Hunt, and 0-Day Kernel Memory Manifold">
  </a>
</p>

Focus channel **`16 OPSEC MAINFRAME`** on the Control Wall (or replace any slot via `R`, or toggle it on/off in `~` → **Configurations → Channels**) to access its 6 interactive holographic cyber-defense views:

- **`Breach` — Gibson Holographic Mainframe Core:** 14 depth-sorted translucent holographic data-monoliths around a glowing central light-well wrapped in 4 concentric geodesic firewall energy cages under curved 3D laser tendril siege, defended by orbiting ICE interceptors, live `OPS/s` + combo multiplier, and manual **`[F] STRIKE`** vertical hyper-luminance EMP purge columns & dual shockwave rings.
- **`Maze3D` — 3D Raycast Cyber-Maze Worm Hunt:** First-person DDA raycast neon corridor pursuit tracking a Z-buffered segmented red hack worm with lock-on reticle, twin white-hat purge lasers, and live top-right radar minimap.
- **`Pipes4D` — 4D Hyper-Pipes Immune System:** True 4D `(x, y, z, w)` double-perspective rotating pipe network inside a 4D Tesseract cage where luminous white-blood-cell phagocytes surf the lattice and cleanse spiky rogue viruses.
- **`Term` — Procedural Breach Terminal:** Combinatorial kernel-trace generator that erupts into crimson (or electric cyan on `Crimson Ops`) `!! [BREACH]` / `!! [ROOTKIT]` / `!! [FIREWALL BYPASS]` alerts with horizontal CRT glitch shearing, flashing emergency klaxon bars, and visible left-to-right white-hot `█` cursor live-patching back to `[PATCHED]` phosphor text.
- **`0-Day` — Holographic Kernel Memory Manifold & Ring-0 Torus:** 3D perspective translucent 16×10 virtual memory lattice erupting with vertical heap-spray data needles and polymorphic ROP-chain cascades hopping through mid-air gadget reticles toward a 4-strand twisted Ring-0 privilege torus, countered by a golden standing-wave Stack Canary curtain, sweeping cyan ASLR laser plane, and radial emerald DEP/NX containment shockwave.
- **`Onion` — 3D Darknet Multi-Hop Onion Trace:** Continuously morphing 14-relay darknet constellation cycling across 4 evolving 3D topologies (`SPHERE` → `TORUS` → `HELIX` → `CLUSTER`), dual decoy circuits, and 3 counter-trace choreographies (`REV-TRACE`, `PINCER`, `SONAR`) with shell-peeling decryption bursts.

Controls inside OPSEC Mainframe (after engaging with `E` / `Enter`): `A` / `D` or `←` / `→` or click top tabs to switch views · `F` or click `[F] STRIKE` to fire countermeasures · `T` to spawn a new breach wave · `+` / `-` to adjust threat intensity (`1`–`5`).

---

## All 47 Built-In Channels

Cybercenter ships **47 live & procedural channels**. Press `R` on any tile to replace it with any of the 47 built-in Cybercenter channels, disable/enable channels anytime in `~` → **Configurations → Channels** (24 live by default on the Control Wall — the 16 core channels plus all 8 HOLOCORE GPU Tier 2 live channels: **Coastal Signal**, **Grid Pulse**, **Wave Watch**, **River Gauge**, **Yield Curve**, **Air Quality**, **Status Deck**, and **Release Radar**), or build up to 99 custom multi-page dashboards (`F1`–`F12`, `[` / `]`). You can also launch dedicated observatory desks via [`examples/research-wall.toml`](examples/research-wall.toml), [`examples/aurora-desk.toml`](examples/aurora-desk.toml), [`examples/earth-contact-desk.toml`](examples/earth-contact-desk.toml), [`examples/radio-desk.toml`](examples/radio-desk.toml), [`examples/fireball-desk.toml`](examples/fireball-desk.toml), [`examples/exoplanet-desk.toml`](examples/exoplanet-desk.toml), [`examples/flyby-desk.toml`](examples/flyby-desk.toml), [`examples/magnetometer-desk.toml`](examples/magnetometer-desk.toml), or [`examples/earth-rotation-desk.toml`](examples/earth-rotation-desk.toml).

| Category | Channels | Highlights |
| --- | --- | --- |
| **Live Global Feeds** *(19)* | **Global Tracking**, **Orbital Objects**, **Air Traffic**, **Network Threats**, **Global Threats**, **Seismology**, **Market Tape**, **Weather**, **Weather Radar**, **Solar Activity**, **Auroral Oval**, **Lunar Phase**, **Earth EPIC**, **D-RAP HF Radio**, **CNEOS Bolides**, **Exoplanet Atlas**, **Asteroid Flyby**, **Magnetometers**, **Earth Rotation** | Multi-layer composite globe, SGP4 TLE tracking + Sat Recon, 6-projection searchable airspace + Flight Dossier, live packet ingress threat radar, 3-section NetAPI World Threat Grid + 2.5D Geo-Relief + IP Stream, 5-category USGS/EONET/HANS/GDACS/PB2002 Seismology & Tectonics, Yahoo Finance OHLC candlesticks, 7-day GPU weather cards, 2D 6-projection & 3D Fresnel Globe RainViewer/NHC/EONET/GDACS Doppler Hurricane Radar with landmarks, GOES X-ray + NOAA 3-hour Kp timeline + HDR Sun + L1 upstream solar wind, NOAA SWPC OVATION dual-pole auroral oval maps, local SunCalc lunar phase, NASA DSCOVR/EPIC full-disc Earth contact sheet, NOAA D-RAP HF ionospheric absorption, NASA/JPL CNEOS fireball airbursts, NASA Exoplanet Archive habitable-zone & galactic atlas, NASA/JPL SBDB NEO close-approach corridor & Apophis 2029 reference, USGS 1-min XYZ geomagnetic array (`CMO`/`BOU`/`TUC`) + 3D hodogram + GIC `|dB/dt|`, and USNO/IERS Bulletin A polar wobble gimbal + 3D Chandler helix + `UT1-UTC`/`LOD`. |
| **HOLOCORE GPU Tier 2 Live Channels** *(8, opt-in)* | **Coastal Signal**, **Grid Pulse**, **Wave Watch**, **River Gauge**, **Yield Curve**, **Air Quality**, **Status Deck**, **Release Radar** | NOAA CO-OPS observed/predicted tides, NESO Great Britain carbon intensity + generation mix, NOAA buoy wave traces, USGS river flow/height, U.S. Treasury curve spreads, CAMS/Open-Meteo AQI, official provider status pages, and GitHub/npm/PyPI release tracking. |
| **Live Local Ops & Probes** *(6)* | **System Telemetry**, **Audio Analyzer**, **World Pulse**, **Custom Probe**, **Process Tree**, **Event Stream** | 6-page hardware monitor, 7-mode PipeWire/PulseAudio/Core Audio/WASAPI DSP, cross-channel anomaly pulse bus & live top ticker, user-defined HTTP/JSON/RTT latency probe with secret redaction, live OS process tree, live local event stream. |
| **Host Indices & Telemetry** *(3)* | **File Index**, **Transfers**, **Manual** | Live filesystem index, active host transfer rates, built-in interactive reference manual. |
| **Generative, Holographic & OPSEC** *(11)* | **OPSEC Mainframe**, **Wireframe**, **Plasma**, **Starfield**, **Matrix**, **Code Rain**, **Hex Dump**, **Cipher Stream**, **Randomart**, **Banners**, **ASCII Art** | 6-view interactive cyber-defense engine, 12 3D/4D meshes, 8 HD fluid shaders, 6 starfields, 6 Matrix modes, procedural code/hex/cipher streams, randomart, kinetic banners, and animated ASCII spacecraft. |

---

## Themes & Desk Layouts

Switch **5 Phosphor Palettes** (`C`) with real-time wave wipe animations, toggle **CRT Scanlines** (`~` → Toggle CRT scanlines), and switch **4 Responsive Layouts** (`V` in Mainframe mode):

| Phosphor Themes (`C` / `--theme`) | Desk Layouts (`V` / `--layout`) |
| --- | --- |
| `phosphor_mint` — Classic emerald-cyan oscilloscope | `control_desk` — Asymmetric hero stage + peripheral live instruments |
| `amber_crt` — Warm vintage amber vector phosphor | `command_grid` — Balanced anchored 6-up operations matrix |
| `arctic_radar` — High-contrast ice-blue naval tactical | `dual_scope` — Anchored side-by-side dual instrument comparison |
| `crimson_ops` — Night-vision tactical red alert | `cinema` — Edge-to-edge focused presentation stage |
| `ultraviolet` — Synthwave neon violet & magenta | `E` / `Enter` — Engage widget in-place, then press again for dedicated full-screen |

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
curl -fLO https://github.com/masterhej/cybercenter/releases/download/v1.9.0/cybercenter-1.9.0-1-x86_64.pkg.tar.zst && sudo pacman -U cybercenter-1.9.0-1-x86_64.pkg.tar.zst

# Debian / Ubuntu (.deb)
curl -fLO https://github.com/masterhej/cybercenter/releases/download/v1.9.0/cybercenter_1.9.0_amd64.deb && sudo apt install ./cybercenter_1.9.0_amd64.deb

# Alpine Linux (.apk — compatible with apk 2.x and apk 3.x)
curl -fLO https://github.com/masterhej/cybercenter/releases/download/v1.9.0/cybercenter-1.9.0-r0-x86_64.apk && sudo apk add --allow-untrusted ./cybercenter-1.9.0-r0-x86_64.apk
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
cybercenter                                  # Live mode (keyless feeds + local host + audio)
cybercenter --demo                           # 100% offline deterministic showcase mode
cybercenter --theme amber_crt --layout command_grid
cybercenter --fps 60                         # Target 1..60 FPS (default 30)
cybercenter --ascii                          # Strict 7-bit ASCII / universal terminal fallback
cybercenter --config /path/to/config.toml    # Custom configuration file
```

To try the R&D panes together without changing the default wall, run
`cybercenter --demo --config examples/research-wall.toml`. Its two desks
contain 12 animated widgets, including all eight opt-in HOLOCORE GPU Tier 2
live channels, with dashboard transitions enabled. Use `[` / `]` to switch
between **Bay Area Field Desk** and **Operations Desk**. Replace `--demo`
with `--live` to request the public feeds. The grids have their most room at
132×34 or larger; focus a pane with `E` for a full-size chart. An explicit
dashboard in the config file may contain a lean **1–24 widget** set;
Cybercenter keeps exactly the panes you configured. Use **Configurations →
Visible Widgets → Add widget** to add a pane, or press **Delete** on a
selected slot to stage removal. Save with **Ctrl+S**. The last pane cannot
be removed.

> [!TIP]
> **HiDPI GPU Graphics** activate automatically in **Ghostty 1.4+, Kitty, WezTerm, and Konsole**. Set `CYBERCENTER_GPU=0` to force Unicode Braille/half-block mode, or pass `--ascii` for pure 7-bit ASCII.
> Try `CYBERCENTER_KITTY_ZLIB=1 cybercenter` on a slow SSH connection to a Kitty-compatible terminal that supports compressed graphics. It saves bandwidth at the cost of CPU time. Unset it to return to the default. Local shared-memory graphics are unchanged.

---

## Interactive Controls

Cybercenter uses a unified **left-hand `WASD` + mirrored arrow cluster** with **two-stage focus** so moving around a multi-widget wall never collides with inside-widget controls:

| Scope | Keys | Action |
| --- | --- | --- |
| **Two-Stage Focus** | `E` / `Enter` · `Esc` | Engage highlighted widget (`Mainframe → Widget → Fullscreen`; passive channels jump straight to Fullscreen) · `Esc` steps back one level |
| **Mainframe Navigation** | `WASD` / `↑↓←→` · `Shift+Arrows` | Traverse panes spatially (and Channels rail in Control Desk) · Reorder widget slots |
| **Active Widget / Fullscreen** | `A`/`D` (`←`/`→`) · `W`/`S` (`↑`/`↓`) · `V` · `T` · `F` · `+`/`-` | Tabs / views / projections · Items / rows / targets (`WASD` orbits 3D Wireframe) · Alt view / mesh / sort · Lock/Tour / reset / shuffle · Search / strike / inspect · Zoom / window |
| **Desk & Channels** | `R` · `G` · `V` · `T` · `Tab` / `Shift+Tab` · `PgUp`/`PgDn` · `1`–`0` | Replace widget · Widget config · Cycle layout (Mainframe) · Toggle auto-rotate (Mainframe) · Next/prev channel · Flip page · Jump to channel 1–10 |
| **Commands, Config & Global** | `~` / `` ` `` / `Ctrl+K` · `C` · `X` · `Z` / `?` · `Space` · `[` / `]` · `F1`–`F12` | Commands / Config deck (`Tab` flips tabs; `~` hosts CRT, Usage HUD, Audio-reactive, ASCII & Reduced Color toggles) · Cycle theme · Scrollable wrapped Source Inspector (`↑`/`↓`, `PgUp`/`PgDn`, `Home`/`End`) · Context-aware Help · Pause · Switch dashboards |
| **Config Navigation** | `↑`/`↓` (`W`/`S`) · `→`/`D`/`Enter` · `←`/`A`/`Esc` · `R` · `Delete` · `Shift+↑`/`↓` · `Ctrl+S` | Traverse sections/fields · Enter **Add widget**, fields, or the description-searchable **Replace Widget** chooser · Back to sections / discard inline edit / close · Replace a slot · Stage slot removal · Reorder Visible Widgets or Top Bar modules · Save |
| **Safe Quit** | `Q` `Q` *(1.5s)* · `Ctrl+Q` / `Ctrl+C` | Double-tap `Q` (prevents accidental exits next to `WASD`) or instant quit |
| **Mouse** | Click · Double-Click · Scroll · Drag | First click engages pane; clicks inside active pane hit tabs/targets/pills · Double-click toggles Fullscreen · Scroll zooms/steps active pane · Drag orbits 3D camera |

---

## Live Data Feeds, Datasets & Optional Credentials

Cybercenter works live **with zero API keys** and degrades gracefully if any upstream provider is temporarily unreachable. Optional tokens unlock higher rate limits or authenticated overlays and can be configured in the in-app **Settings → Providers** UI (`G`) or via environment variables. Running `cybercenter --demo` performs **zero network requests**.

### Live Network Feeds

| Provider & Endpoint | Channels | Data Supplied & Fallback Behavior | Optional Auth / Env Vars | Min Refresh |
| --- | --- | --- | --- | --- |
| **[NetAPI Compromised IPs](https://netapi.com/compromised-ips/)** (`netapi.com/api2/?method=compromised&dataset_type=ip&format=csv`, `CC BY 4.0`) | **Global Threats**, **Network Threats**, **Global Tracking** | Primary hourly gzipped CSV (~33.8k active compromised IPs across 170+ countries with category, top threat, ASN, AS name, country, sensor count & timestamps). | None required | `15m` |
| **[SANS Internet Storm Center](https://isc.sans.edu/)** (`isc.sans.edu/api/topips/records/100?json`) | **Network Threats**, **Global Threats**, **Global Tracking** | Top 100 active attacking source IP addresses & report counts, merged live alongside NetAPI indicators. | None required | `15m` |
| **[ip-api.com](https://ip-api.com/)** (`ip-api.com/batch`) | **Network Threats**, **Global Threats** | Fallback batch country GeoIP lookup used **only** when NetAPI is unavailable and SANS ISC IPs need country placement. | None required *(fallback only)* | `15m` |
| **[abuse.ch Feodo Tracker](https://feodotracker.abuse.ch/)** (`feodotracker.abuse.ch/downloads/ipblocklist.json`) | **Network Threats**, **Global Threats** | Fallback botnet C2 IP blocklist JSON queried **only** when NetAPI cannot be reached. | None required *(fallback only)* | `15m` |
| **[Yahoo Finance](https://finance.yahoo.com/)** (`query1.finance.yahoo.com/v8/finance/chart`) | **Market Tape** | Keyless 5-day hourly OHLCV candlesticks, EMA/volume history & intraday quotes for your configured watchlist. | None required | `30s` |
| **[Finnhub](https://finnhub.io/)** (`finnhub.io/api/v1/quote`) | **Market Tape** | Optional real-time quote price overlay layered onto Yahoo Finance intraday history. | `CYBERCENTER_FINNHUB_TOKEN` | `30s` |
| **[CelesTrak](https://celestrak.org/)** (`celestrak.org/NORAD/elements/gp.php`) | **Orbital Objects**, **Global Tracking** | Live `GROUP=VISUAL` + targeted NORAD `CATNR` / `NAME` GP orbital elements propagated locally via **SGP4**. | None required | `6h` |
| **[OpenSky Network](https://opensky-network.org/)** (`opensky-network.org/api/states/all`) | **Air Traffic**, **Global Tracking** | Live global ADS-B aircraft state vectors (position, altitude, velocity, heading, callsign). | `CYBERCENTER_OPENSKY_CLIENT_ID` & `CYBERCENTER_OPENSKY_CLIENT_SECRET` *(OAuth2)* | `15m` keyless / `120s` auth |
| **[adsb.lol](https://www.adsb.lol/)** (`api.adsb.lol/v2/lat/.../dist/250`, `/v2/mil`, `/v2/{callsign,hex,reg,squawk}/...`) | **Air Traffic**, **Global Tracking** | Automatic keyless ADS-B fallback (local 250 nm + global military traffic with squawk, vertical rate, type, registration & operator) plus live on-demand global flight search lookup. | None required *(automatic fallback & search)* | `15m` / on-demand |
| **[USGS Earthquake Hazards](https://earthquake.usgs.gov/)** (`earthquake.usgs.gov/earthquakes/feed/v1.0/summary/{4.5_week,2.5_day}.geojson`) | **Seismology** | Real-time global M4.5+ past-week & M2.5+ past-day earthquakes (magnitude, depth km, tsunami alert, MMI, alert color, coupled to PB2002 plate boundaries & submarine volcano tremor swarms). | None required | `5m` |
| **[NASA EONET](https://eonet.gsfc.nasa.gov/)** (`eonet.gsfc.nasa.gov/api/v3/events?status=open&category={volcanoes,severeStorms}`) | **Seismology**, **Weather Radar** | Open active global surface & submarine volcanoes plus active global tropical cyclones with full historical coordinate tracks and wind speeds (`kt`). | None required | `5m` / `10m` |
| **[USGS HANS](https://volcanoes.usgs.gov/)** (`volcanoes.usgs.gov/hans-public/api/volcano/getElevatedVolcanoes`) | **Seismology** | Elevated volcano aviation color codes (`GREEN`/`YELLOW`/`ORANGE`/`RED`) and alert levels (`ADVISORY`/`WATCH`/`WARNING`). | None required | `5m` |
| **[GDACS](https://www.gdacs.org/)** (`gdacs.org/gdacsapi/api/events/geteventlist/SEARCH?eventlist={VO,TC}`) | **Seismology**, **Weather Radar** | Global volcanic eruption alerts and active/recent tropical cyclone wind speed, severity alert level, and affected regions. | None required | `5m` / `10m` |
| **[NOAA National Hurricane Center](https://www.nhc.noaa.gov/)** (`nhc.noaa.gov/CurrentStorms.json`) | **Weather Radar** | Official active Atlantic & Eastern Pacific hurricanes/tropical storms (central pressure `mb`, intensity `kt`, movement heading/speed, classification). | None required | `10m` |
| **[RainViewer](https://www.rainviewer.com/)** (`api.rainviewer.com/public/weather-maps.json` + radar PNG tiles) | **Weather Radar** | Live global Doppler weather radar precipitation reflectivity tiles decoded in pure Rust (`flate2`) for both global sweep and storm-centered scopes. | None required | `10m` |
| **[Open-Meteo](https://open-meteo.com/)** (`api.open-meteo.com/v1/forecast`) | **Weather**, **Weather Radar** | Current temperature, humidity, feels-like, wind speed/direction, WMO condition codes, 7-day forecasts, and storm-eye sea-level pressure/gust/precip enrichment. | None required | `15m` / `10m` |
| **[NOAA SWPC](https://www.swpc.noaa.gov/)** (`services.swpc.noaa.gov`) | **Solar Activity**, **Auroral Oval** | GOES primary 6-hour X-ray flux, latest X-ray flares, planetary K-index (`Kp`) in observed/estimated/predicted 3-hour bins, real-time solar wind speed, and Geospace 1-hour upstream IMF `Bz` &amp; estimated proton dynamic pressure. | None required | `5m` |
| **[NOAA SWPC OVATION Aurora](https://www.swpc.noaa.gov/products/aurora-30-minute-forecast)** (`services.swpc.noaa.gov/json/ovation_aurora_latest.json`) | **Auroral Oval**, **Solar Activity** | Global 360×181 short-term auroral oval model grid (0–100) with separate observation/valid UTC timestamps, dual-pole maps, 2.5D meridian profile &amp; observer sky-view (model intensity, not a local cloud or visibility guarantee). | None required | `5m` |
| **[NOAA SWPC D-RAP](https://www.swpc.noaa.gov/products/d-region-absorption-predictions-d-rap)** (`services.swpc.noaa.gov/text/drap_global_frequencies.txt`) | **D-RAP HF Radio**, **Solar Activity** | Global D-Region Absorption Predictions Highest Affected Frequency (`HAF`, MHz) grid for 1.8–30 MHz HF blackout monitoring. | None required | `5m` |
| **[NASA DSCOVR / EPIC](https://epic.gsfc.nasa.gov/)** (`epic.gsfc.nasa.gov/api/natural` &amp; `/archive/natural/.../thumbs/`) | **Earth EPIC** | Full-disc sunlit Earth thumbnails from the Sun-Earth L1 point with capture UTC, Earth centroid coordinates, and Sun/DSCOVR distance metadata. | None required | `1h` |
| **[NASA/JPL CNEOS Fireball API](https://cneos.jpl.nasa.gov/fireballs/)** (`ssd-api.jpl.nasa.gov/fireball.api`) | **CNEOS Bolides** | Global atmospheric fireball &amp; bolide airburst events (UTC, lat/lon, altitude km, velocity km/s, radiated &amp; impact energy kt). | None required | `6h` |
| **[NASA Exoplanet Archive](https://exoplanetarchive.ipac.caltech.edu/)** (`exoplanetarchive.ipac.caltech.edu/TAP/sync`) | **Exoplanet Atlas** | Confirmed exoplanet TAP catalog (`pscomppars`) with orbital period, planetary radius, insolation flux, distance pc, and discovery method. | None required | `24h` |
| **[NASA/JPL SBDB CAD API](https://ssd-api.jpl.nasa.gov/doc/cad.html)** (`ssd-api.jpl.nasa.gov/cad.api`) | **Asteroid Flyby** | Upcoming 21-day Earth close approaches (`<= 0.05 AU`) with nominal/3-sigma distances, TDB time, relative velocity, diameter/H-mag, plus Apophis 2029 reference. | None required | `6h` |
| **[USGS Geomagnetism Program](https://geomag.usgs.gov/)** (`geomag.usgs.gov/ws/data/`) | **Magnetometers** | 1-minute definitive/variation XYZ geomagnetic observatory time series (`CMO` College AK, `BOU` Boulder CO, `TUC` Tucson AZ) with delta-B and `|dB/dt|` GIC induction rates. | None required | `15m` |
| **[USNO / IERS Bulletin A](https://maia.usno.navy.mil/)** (`maia.usno.navy.mil/ser7/finals2000A.daily`) | **Earth Rotation** | Daily Earth Orientation Parameters (`I` IERS observed vs `P` USNO predicted): polar motion (`X, Y` arcsec), `UT1-UTC`, and Excess Length of Day (`LOD`). | None required | `24h` |
| **[NOAA CO-OPS](https://tidesandcurrents.noaa.gov/)** (`api.tidesandcurrents.noaa.gov/api/prod/datagetter`) | **Coastal Signal** | Six-minute UTC water-level observations and tide predictions in MLLW metres for a configurable seven-digit station, including 24h history + 12h forecast. | None required | `6m` |
| **[NESO Carbon Intensity](https://api.carbonintensity.org.uk/)** (`api.carbonintensity.org.uk/intensity/.../fw48h`, `/generation`) | **Grid Pulse** | Great Britain half-hourly actual/forecast carbon intensity and live generation fuel mix. | None required | `10m` |
| **[USGS Water Data](https://api.waterdata.usgs.gov/ogcapi/v0/collections/continuous/items)** | **River Gauge** | Past-24h continuous discharge (`00060`) and gauge height (`00065`) for a configurable USGS monitoring location. | None required | `10m` |
| **[Open-Meteo Air Quality / CAMS ENSEMBLE](https://open-meteo.com/en/docs/air-quality-api)** (`air-quality-api.open-meteo.com/v1/air-quality`) | **Air Quality** | Modelled current + 48h US AQI, PM2.5, and PM10 for up to three configured cities. | None required | `15m` |
| **Official Provider Status Pages** (`www.githubstatus.com`, `www.cloudflarestatus.com`, `status.npmjs.org`, `www.dockerstatus.com`, `status.openai.com` + `/api/v2/status.json`) | **Status Deck** | Provider-declared operational/degraded/maintenance/major-impact state, check time, and cached/expired visibility. No active uptime probing. | None required | `5m` |
| **[NOAA National Data Buoy Center](https://www.ndbc.noaa.gov/)** (`www.ndbc.noaa.gov/data/5day2/{station}_5day.txt`) | **Wave Watch** | Buoy-reported wave height, dominant period, and wave direction over the most recent 24 hourly slots. | None required | `20m` |
| **[U.S. Treasury Daily Par Yield Curve](https://home.treasury.gov/treasury-daily-interest-rate-xml-feed)** (`home.treasury.gov/resource-center/data-chart-center/interest-rates/pages/xml`) | **Yield Curve** | Latest and prior daily par yield curve reference observations from 3 months to 30 years. | None required | `6h` |
| **GitHub / npm / PyPI Release Metadata** (`api.github.com/repos/{owner}/{repo}/releases/latest`, `registry.npmjs.org`, `pypi.org/rss/project`) | **Release Radar** | Stable GitHub release tags, npm latest tags/check dates, and recent PyPI upload times for up to four configured targets. | None required | `1h` |
| **Custom HTTP Probe** *(user-defined URL)* | **Custom Probe** | User-configured HTTP/HTTPS JSON dot-path metric extractor, threshold evaluator & RTT latency monitor (query/userinfo secrets auto-redacted). | Per-widget in `G` Config | `15s`–`24h` *(default `60s`)* |

### Embedded Offline Datasets & Local Host Sources (Zero Network)

| Source | Channels | Details |
| --- | --- | --- |
| **[Natural Earth](https://www.naturalearthdata.com/)** *(Public Domain)* | **Global Threats**, **Network Threats**, **Seismology**, **Weather Radar**, **Air Traffic**, **Orbital Objects**, **Global Tracking**, **Auroral Oval** | Embedded 110m coastlines, **110m Admin-0 Countries** (177 country border polygons powering 2.5D Geo-Relief & Radar underlays), and 50m country/city labels — zero map tile downloads. |
| **[PB2002 Tectonic Plates](https://doi.org/10.1029/2001GC000252)** *(Peter Bird, 2003)* | **Seismology** | 1,582 embedded tectonic plate boundary polylines classified as subduction trenches (`SUB`), spreading ridges (`DIV`), and transform faults (`TRF`) with plate pairs & relative velocities (`mm/yr`). |
| **[SunCalc](https://github.com/mourner/suncalc)** *(BSD-2-Clause)* | **Lunar Phase**, **Solar Activity**, **Auroral Oval** | Local astronomical ephemeris computing lunar illumination, phase angle, age, rise/set, and observer Alt/Az completely offline. |
| **Native OS Hardware & Process Telemetry** | **System Telemetry**, **Process Tree**, **Transfers**, **File Index**, **Event Stream** | Linux (`procfs`/`sysfs`/`drm`/`hwmon`/`nvidia-smi`), macOS (Mach `host_processor_info`/`host_statistics64`, `sysctl`, `NET_RT_IFLIST2`, `libproc`, `IOAccelerator`, `IOBlockStorageDriver`), and Windows (`NtQuerySystemInformation`, `CallNtPowerInformation`, `GlobalMemoryStatusEx`, `GetIfTable2`, `IOCTL_DISK_PERFORMANCE`, `ToolHelp32`, display registry + `nvidia-smi`). |
| **Native Real-Time Audio Capture** | **Audio Analyzer** + audio-reactive visuals | Linux **PipeWire / PulseAudio**, macOS **Core Audio** (auto-detecting BlackHole/Loopback/Soundflower), and Windows **WASAPI** (mic + Stereo Mix / VB-Cable / Voicemeeter). |
| **Custom Local Usage HUD (Opt-In)** | **HOLOCORE Top Bar** | Off by default (`U` toggles layout). Reads any user-configured local JSON file (`top_bar.ai_source` / `$CYBERCENTER_USAGE_SOURCE`) or runs a user-configured local command (`top_bar.ai_command` / `$CYBERCENTER_USAGE_CMD`, bounded 64 KiB stdout, 2.5s timeout) emitting `{ "schema": 1, "active_workers": 2, "lanes": [...], "quotas": [...], "summary": "...", "runs_24h": 42, "alerts": 0 }` — zero network calls and zero auto-probing. |

### Configuration, Credentials & Cache Paths

- **Linux / macOS:**
  - Config: `$XDG_CONFIG_HOME/cybercenter/config.toml` (default `~/.config/cybercenter/config.toml`) — see [config.example.toml](config.example.toml).
  - Credentials: `$XDG_CONFIG_HOME/cybercenter/credentials.toml` (saved atomically with `0600` permissions).
  - Cache: `$XDG_CACHE_HOME/cybercenter/` (bounded disk cache, purged automatically when credentials are removed).
- **Windows:**
  - Config & Credentials: `%APPDATA%\cybercenter\config.toml` and `%APPDATA%\cybercenter\credentials.toml` (protected user-private ACL + atomic `MoveFileExW`).
  - Cache: `%LOCALAPPDATA%\cybercenter\`.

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

See [docs/validation.md](docs/validation.md) for multi-OS verification results and [docs/hollywood-checklist.md](docs/hollywood-checklist.md) for attribution boundaries.

---

## License & Copyright

**Copyright © 2026 ALEKSANDR ORESKIN and [CYBERFRACTURE.COM](https://cyberfracture.com).**

Cybercenter is free and open-source software licensed under the **GNU Affero General Public License v3.0 or later (AGPL-3.0-or-later)**. See [LICENSE](LICENSE) for the full license text and [NOTICE](NOTICE) for third-party attributions, including [NetAPI Compromised IPs](https://netapi.com/compromised-ips/) ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)), Peter Bird PB2002 tectonic plate boundaries, SunCalc (BSD-2-Clause), Natural Earth (public-domain coastlines, country borders & labels), and visual concept inspiration from Hollywood.
