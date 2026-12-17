# Validation Record — Cybercenter v1.7.0

Validated across **Linux (`x86_64` / `aarch64`)**, **macOS (`aarch64`, Apple M4)**, and **Windows 11 (`x86_64`, MSVC)** on 2026-12-17 with Rust 1.99.0 (`edition = "2024"`).

## Automated Quality Gates

### Linux (`./scripts/check.sh`)

Exited `0` across all four gates (plus AVX2 SIMD `-D warnings` gate):

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`RUSTFLAGS="-C target-feature=+avx2 -D warnings" cargo check --locked --all-targets`**: 0 warnings
- **`cargo test --all-targets`**: **710 passed, 0 failed, 12 ignored**
  - `666` library unit tests (`src/lib.rs`, `12` ignored live-network/external tests), covering the shared `holo::stage25d` 2.5D/3D GPU primitives, all 8 flagship HOLOCORE Tier 2 live channels (**Coastal Signal**, **Grid Pulse**, **Wave Watch**, **River Gauge**, **Yield Curve**, **Air Quality**, **Status Deck** 3D Infrastructure Citadel, and **Release Radar** 3D Chrono-Monolith Release Vault), the **NOAA SWPC Geospace 1-hour Upstream Solar-Wind Scope** (`IMF Bz` zero-crossing split, proton dynamic pressure, honest gap breaks, static signature cache), lean 1–24 widget dashboards & 24-channel condensed Control Wall rail, unified declarative `keymap` & two-stage focus, HOLOCORE SIMD/SWAR/parallel worker-pool kernels, Linux hardlink-`mmap` Kitty SHM & opt-in `CYBERCENTER_KITTY_ZLIB=1` direct framing, Slim Top Bar & opt-in Usage HUD, `11 SEISMOLOGY`, `03 WEATHER RADAR`, Air Traffic `[F]` search, Global Threats 2.5D Geo-Relief, 6-view OPSEC Mainframe, and Linux host telemetry
  - `14` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `27` full-screen, Tier 2 live channel, Slim Top Bar, Seismology, Weather Radar, Global Threats, OPSEC 6-view, Kitty SHM Control Wall, and deterministic fixture tests (`tests/screens.rs`)
  - `2` end-to-end VFX determinism, parity, and additive solar-wind slot tests (`tests/vfx_parity.rs`)
  - `1` benchmark percentile unit test (`examples/bench.rs`)
- **`lizard -l rust -C 10 -i 0 -w src tests`** (`Lizard 1.17.31`): 0 cyclomatic complexity violations above CCN 10

### macOS (`aarch64-apple-darwin`, Apple M4)

Verified natively on Apple M4 hardware via `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, and `./scripts/release-macos.sh`:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`cargo test --all-targets`**: **704 passed, 0 failed, 12 ignored**
  - `660` library unit tests (`src/lib.rs`), including native Mach/`sysctl`/`NET_RT_IFLIST2`/`libproc`/`IOAccelerator` live hardware verification, live Darwin POSIX `shm_open` + `mmap` Kitty Graphics Protocol tests, ARM64 NEON SIMD kernels, all 8 Tier 2 HOLOCORE views, and NOAA Geospace solar-wind scope tests
  - `14` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `27` full-screen, Tier 2, and live Darwin POSIX `shm_open` Control Wall integration tests (`tests/screens.rs`)
  - `2` VFX determinism & additive solar-wind slot parity tests (`tests/vfx_parity.rs`)
  - `1` benchmark unit test (`examples/bench.rs`)

### Windows 11 (`x86_64-pc-windows-msvc`)

Verified natively on Windows 11 (`x86_64`, Intel Core i5-12500H + dual GPU) via `cargo fmt --all -- --check`, `cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`, and `scripts/release-windows.ps1`:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`**: 0 warnings
- **`cargo test --all-targets --target x86_64-pc-windows-msvc`**: **697 passed, 0 failed, 13 ignored** (12 live-network/external tests + 1 Unix-only POSIX Kitty SHM test skipped on Windows)
  - `654` library unit tests (`src/lib.rs`), including native Win32/NT live hardware verification, all 8 Tier 2 HOLOCORE views, and NOAA Geospace solar-wind scope tests
  - `14` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `26` full-screen, Tier 2, and deterministic fixture tests (`tests/screens.rs`; 1 Unix-only Kitty SHM test ignored)
  - `2` VFX determinism & additive solar-wind slot parity tests (`tests/vfx_parity.rs`)
  - `1` benchmark unit test (`examples/bench.rs`)
- **PowerShell & Packaging Checks**: `install.ps1` parsed with zero Windows PowerShell 5.1 syntax errors; `cybercenter-x86_64-pc-windows-msvc.exe --help` exited cleanly; ZIP archive extraction SHA-256 matched standalone executable bit-for-bit.

## HOLOCORE Performance Benchmark (`160×50`, Release, Kitty SHM)

Measured via `examples/bench.rs` in release mode on Linux Kitty SHM:

- **All 8 redesigned Tier 2 HOLOCORE 2.5D/3D channels**: `<1.20 ms/frame` mean wall time
- **Solar Activity (`solar`, with unified static-cached Upstream Solar-Wind Scope)**: `2.40 ms/frame` (**417 FPS**), `166 us` flush, `125 B/frame` avg (`0 B/frame` steady-state for the solar-wind scope), `20.0 MiB` peak RSS

## Release Binaries & Runtime Verification

Built via `./scripts/release.sh` & `./scripts/package-linux.sh` (Linux static `musl` via `cargo-zigbuild`, Arch `.pkg.tar.zst`, Debian `.deb`, Alpine `.apk`), `./scripts/release-macos.sh` (macOS native stripped Mach-O linking exclusively against stock Apple system frameworks), and `scripts/release-windows.ps1` (Windows native stripped MSVC PE executable & ZIP):

| Target | Artifact Size | Link / Format Check | Runtime Verification |
| --- | ---: | --- | --- |
| `x86_64-unknown-linux-musl` | 7.6 MiB | Static ELF (`musl`, stripped) | `pty_check.py` passed (`qq`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize; 6.4 ms first frame, 10,524 KiB peak RSS, 5.9% CPU at 160×50 @ 30 FPS) |
| `aarch64-unknown-linux-musl` | 6.1 MiB | Static ELF (`musl`, stripped) | Static ELF verified via `readelf` |
| Linux Packages (`.pkg.tar.zst`, `.deb`, `.apk`) | 2.9–3.7 MiB | Arch `pacman`, Debian `dpkg`, Alpine `apk` (2.14 & 3.0 PAX) | Built for `x86_64` and `aarch64` |
| `aarch64-apple-darwin` | 5.7 MiB | Mach-O 64-bit `arm64` (stock Apple system libs only) | `pty_check.py` passed natively on Apple M4 (`qq`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize; 300.7 ms first frame at 160×50 @ 30 FPS) |
| `x86_64-pc-windows-msvc` (`.exe` / `.zip`) | 7.0 MiB / 3.5 MiB | Native PE32+ x86-64 (MSVC, stripped) | Native Windows 11 697/697 tests (+13 ignored), `install.ps1` parse check, `--help`, and ZIP extraction SHA-256 verification passed |
