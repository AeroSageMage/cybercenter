# Validation Record — Cybercenter v1.8.0

Validated across **Linux (`x86_64` / `aarch64`)**, **macOS (`aarch64`, Apple M4)**, and **Windows 11 (`x86_64`, MSVC)** on 2026-12-17 with Rust 1.99.0 (`edition = "2024"`).

## Automated Quality Gates

### Linux (`./scripts/check.sh`)

Exited `0` across all four gates (plus AVX2 SIMD `-D warnings` gate):

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`RUSTFLAGS="-C target-feature=+avx2 -D warnings" cargo check --locked --all-targets`**: 0 warnings
- **`cargo test --all-targets`**: **736 passed, 0 failed, 12 ignored**
  - `691` library unit tests (`src/lib.rs`, `12` ignored live-network/external tests), covering the **HOLOCORE v3 NOAA SWPC OVATION Auroral Oval Observatory** (`src/aurora_view.rs`, `src/providers/aurora.rs`, Natural Earth polar masks, VALID-time solar twilight shading, 5-stop monotonic palette LUT, 2.5D curtains, observer sky-view, and `05 SOLAR ACTIVITY` `V` view switching), the **Volumetric HDR Cosmic Starfield Engine** (`src/starfield_fx.rs`: ISS-orbit `MeteorShower` with cached Milky Way + Earth airglow backdrop, Doppler-beamed volumetric `PulsarArray`, and logarithmic-depth curving `WarpTunnel`), the shared `holo::stage25d` 2.5D/3D GPU primitives, all 8 flagship HOLOCORE Tier 2 live channels, the **NOAA SWPC Geospace Upstream Solar-Wind Scope**, lean 1–24 widget dashboards & 24-channel condensed Control Wall rail, unified declarative `keymap` & two-stage focus, HOLOCORE SIMD/SWAR/parallel worker-pool kernels, Linux hardlink-`mmap` Kitty SHM & opt-in `CYBERCENTER_KITTY_ZLIB=1`, Slim Top Bar & opt-in Usage HUD, `11 SEISMOLOGY`, `03 WEATHER RADAR`, Air Traffic `[F]` search, Global Threats 2.5D Geo-Relief, 6-view OPSEC Mainframe, and Linux host telemetry
  - `14` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `27` full-screen, Tier 2 live channel, Slim Top Bar, Seismology, Weather Radar, Global Threats, OPSEC 6-view, Kitty SHM Control Wall, and deterministic fixture tests (`tests/screens.rs`)
  - `3` end-to-end VFX determinism, parity, additive solar-wind slot, and unified Auroral Oval slot tests (`tests/vfx_parity.rs`)
  - `1` benchmark percentile unit test (`examples/bench.rs`)
- **`lizard -l rust -C 10 -i 0 -w src tests`** (`Lizard 1.17.31`): 0 cyclomatic complexity violations above CCN 10

### macOS (`aarch64-apple-darwin`, Apple M4)

Verified natively on Apple M4 hardware via `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, and `./scripts/release-macos.sh`:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`cargo test --all-targets`**: **730 passed, 0 failed, 12 ignored**
  - `685` library unit tests (`src/lib.rs`), including native Mach/`sysctl`/`NET_RT_IFLIST2`/`libproc`/`IOAccelerator` live hardware verification, live Darwin POSIX `shm_open` + `mmap` Kitty Graphics Protocol tests, ARM64 NEON SIMD kernels, Auroral Oval Observatory, volumetric HDR Starfield modes, all 8 Tier 2 HOLOCORE views, and NOAA Geospace solar-wind scope tests
  - `14` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `27` full-screen, Tier 2, and live Darwin POSIX `shm_open` Control Wall integration tests (`tests/screens.rs`)
  - `3` VFX determinism, solar-wind slot, and Auroral Oval slot parity tests (`tests/vfx_parity.rs`)
  - `1` benchmark unit test (`examples/bench.rs`)

### Windows 11 (`x86_64-pc-windows-msvc`)

Verified natively on Windows 11 (`x86_64`, Intel Core i5-12500H + dual GPU) via `cargo fmt --all -- --check`, `cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`, and `scripts/release-windows.ps1`:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`**: 0 warnings
- **`cargo test --all-targets --target x86_64-pc-windows-msvc`**: **723 passed, 0 failed, 13 ignored** (12 live-network/external tests + 1 Unix-only POSIX Kitty SHM test skipped on Windows)
  - `679` library unit tests (`src/lib.rs`), including native Win32/NT live hardware verification, Auroral Oval Observatory, volumetric HDR Starfield modes, all 8 Tier 2 HOLOCORE views, and NOAA Geospace solar-wind scope tests
  - `14` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `26` full-screen, Tier 2, and deterministic fixture tests (`tests/screens.rs`; 1 Unix-only Kitty SHM test ignored)
  - `3` VFX determinism, solar-wind slot, and Auroral Oval slot parity tests (`tests/vfx_parity.rs`)
  - `1` benchmark unit test (`examples/bench.rs`)
- **PowerShell & Packaging Checks**: `install.ps1` parsed with zero Windows PowerShell 5.1 syntax errors; `cybercenter-x86_64-pc-windows-msvc.exe --help` exited cleanly; ZIP archive extraction SHA-256 matched standalone executable bit-for-bit (`72480ea44ccbd030ec39c9bf858493977b5737ea6ffd02866c0084a190374c5c`).

## HOLOCORE Performance Benchmark (`160×50`, Release, Kitty SHM)

Measured via `examples/bench.rs` in release mode on Linux Kitty SHM (`0/60` frames over 33.3 ms budget):

- **Auroral Oval Observatory (`aurora-oval`)**: `208.5 us/frame` (**4,796 FPS**), `0 B/frame` steady-state
- **Starfield — Meteors (`starfield-meteors`)**: `2.82 ms/frame` (**354 FPS**), cached ISS-orbit Milky Way + Earth airglow backdrop (`BackdropKey` tag `413`), `116 B/frame`
- **Starfield — Pulsars (`starfield-pulsars`)**: `5.18 ms/frame` (**193 FPS**), zero-allocation `2px` Q8 fixed-point bilinear volumetric HDR upsampler, `116 B/frame`
- **Starfield — Warp (`starfield-warp`)**: `5.30 ms/frame` (**189 FPS**), zero-allocation `4px` Q8 fixed-point bilinear volumetric HDR upsampler + Xiaolin-Wu hairline tails, `116 B/frame`
- **All 8 Tier 2 HOLOCORE 2.5D/3D channels**: `<1.20 ms/frame` mean wall time
- **Solar Activity (`solar`, with unified static-cached Upstream Solar-Wind Scope)**: `2.40 ms/frame` (**417 FPS**), `0 B/frame` steady-state for the solar-wind scope

## Release Binaries & Runtime Verification

Built via `./scripts/release.sh` & `./scripts/package-linux.sh` (Linux static `musl` via `cargo-zigbuild`, Arch `.pkg.tar.zst`, Debian `.deb`, Alpine `.apk`), `./scripts/release-macos.sh` (macOS native stripped Mach-O linking exclusively against stock Apple system frameworks), and `scripts/release-windows.ps1` (Windows native stripped MSVC PE executable & ZIP):

| Target | Artifact Size | Link / Format Check | Runtime Verification |
| --- | ---: | --- | --- |
| `x86_64-unknown-linux-musl` | 7.7 MiB | Static ELF (`musl`, stripped) | `pty_check.py` passed (`qq`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize; 5.96 ms first frame, 10,072 KiB peak RSS, 6.5% CPU at 160×50 @ 30 FPS) |
| `aarch64-unknown-linux-musl` | 6.2 MiB | Static ELF (`musl`, stripped) | Static ELF verified via `readelf` |
| Linux Packages (`.pkg.tar.zst`, `.deb`, `.apk`) | 2.9–3.8 MiB | Arch `pacman`, Debian `dpkg`, Alpine `apk` (2.14 & 3.0 PAX) | Built for `x86_64` and `aarch64` |
| `aarch64-apple-darwin` | 5.8 MiB | Mach-O 64-bit `arm64` (stock Apple system libs only) | `pty_check.py` passed natively on Apple M4 (`qq`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize; 255.4 ms first frame at 160×50 @ 30 FPS) |
| `x86_64-pc-windows-msvc` (`.exe` / `.zip`) | 7.1 MiB / 3.5 MiB | Native PE32+ x86-64 (MSVC, stripped) | Native Windows 11 723/723 tests (+13 ignored), `install.ps1` parse check, `--help`, and ZIP extraction SHA-256 verification passed |
