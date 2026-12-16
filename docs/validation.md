# Validation Record — Cybercenter v1.6.0

Validated across **Linux (`x86_64` / `aarch64`)**, **macOS (`aarch64`, Apple M4)**, and **Windows 11 (`x86_64`, MSVC)** on 2026-12-16 with Rust 1.99.0 (`edition = "2024"`).

## Automated Quality Gates

### Linux (`./scripts/check.sh`)

Exited `0` across all four gates (plus AVX2 SIMD `-D warnings` gate):

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`RUSTFLAGS="-C target-feature=+avx2 -D warnings" cargo check --locked --all-targets`**: 0 warnings
- **`cargo test --all-targets`**: **497 passed, 0 failed**
  - `472` library unit tests (`src/lib.rs`), covering the new unified declarative `keymap` module (WASD + mirrored arrows, `Shift+Arrows` slot reordering vs Caps Lock `WASD`, `QQ` 1.5s double-tap quit & `Ctrl+Q`/`Ctrl+C` instant quit, two-stage `Mainframe → Active Widget → Fullscreen` focus state machine, `ControlDesk` rail navigation & local single-pin swap, anchored `CommandGrid`/`DualScope` pages, stale per-widget state clearing on replace/commit, 2-pane Config `Sections ↔ Fields` navigation, `Visible Widgets` `●`/`○`/`⊘` markers & searchable 31-widget `REPLACE WIDGET` chooser, clean inline-edit `Esc` draft discard, unified `Row 1 → Row 2 → Off` Top Bar cycling), HOLOCORE SIMD/SWAR/parallel worker-pool kernels, hardlink-`mmap` Linux Kitty SHM & direct APC framing, unified 12 MiB backdrop LRU cache, Slim Flush HOLOCORE Top Bar & opt-in vendor-neutral Usage HUD, `11 SEISMOLOGY`, `03 WEATHER RADAR`, Air Traffic `[F]` search & dossier, permanent `[TOUR]`/`[LOCK]` target tracking, Global Threats 2.5D Geo-Relief, 6-view OPSEC Mainframe, and Linux host telemetry
  - `12` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `12` full-screen, Slim Top Bar, Seismology, Weather Radar, Global Threats, OPSEC 6-view, Kitty SHM Control Wall, and deterministic fixture tests (`tests/screens.rs`)
  - `1` end-to-end VFX determinism & baseline parity suite (`tests/vfx_parity.rs`)
- **`lizard -l rust -C 10 -i 0 -w src tests`** (`Lizard 1.17.31`): 0 cyclomatic complexity violations above CCN 10

### macOS (`aarch64-apple-darwin`, Apple M4)

Verified natively on Apple M4 hardware via `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, live hardware telemetry tests, and `./scripts/release-macos.sh`:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`cargo test --all-targets`**: **491 passed, 0 failed**
  - `466` library unit tests (`src/lib.rs`), including native Mach/`sysctl`/`NET_RT_IFLIST2`/`libproc`/`IOAccelerator` live hardware verification, live Darwin POSIX `shm_open` + `mmap` Kitty Graphics Protocol tests, ARM64 NEON SIMD kernels, two-stage focus, 2-pane Config Visible Widgets, Seismology, Weather Radar, Slim Top Bar, Global Threats, and OPSEC Mainframe unit tests
  - `12` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `12` full-screen, Slim Top Bar, Seismology, Weather Radar, Global Threats, OPSEC 6-view, and live Darwin POSIX `shm_open` Control Wall integration tests (`tests/screens.rs`)
  - `1` VFX determinism & parity integration test (`tests/vfx_parity.rs`)

### Windows 11 (`x86_64-pc-windows-msvc`)

Verified natively on Windows 11 (`x86_64`, Intel Core i5-12500H + dual GPU) via `cargo fmt`, `cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`, live Win32/NT hardware telemetry tests, and `scripts/release-windows.ps1`:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`**: 0 warnings
- **`cargo test --all-targets --target x86_64-pc-windows-msvc`**: **484 passed, 0 failed, 1 ignored** (Unix-only POSIX Kitty SHM test skipped on Windows)
  - `460` library unit tests (`src/lib.rs`), including native Win32/NT live hardware verification, two-stage focus, 2-pane Config Visible Widgets, Seismology, Weather Radar, Slim Top Bar, Global Threats, and OPSEC Mainframe unit tests
  - `12` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `11` full-screen, Slim Top Bar, Seismology, Weather Radar, Global Threats, OPSEC 6-view, and deterministic fixture tests (`tests/screens.rs`; 1 Unix-only Kitty SHM test ignored)
  - `1` VFX determinism & parity integration test (`tests/vfx_parity.rs`)
- **PowerShell & Packaging Checks**: `install.ps1` parsed with zero Windows PowerShell 5.1 syntax errors; `cybercenter-x86_64-pc-windows-msvc.exe --help` advertises `%APPDATA%\cybercenter\config.toml` and confirms `--opsec` removal; non-TTY `--demo` exits cleanly with status `1` and diagnostic message; ZIP archive extraction SHA-256 verified against standalone executable.

## HOLOCORE Performance Benchmark (`160×50`, Release, 33 Scenes)

Measured via `examples/bench.rs` across the SIMD/SWAR, persistent worker-pool, backdrop LRU cache, and Linux hardlink-`mmap` Kitty SHM architecture (with bit-exact GPU and byte-identical Unicode / 1T-vs-MT parity verified across all scenes):

| Backend | Mean Frame Time | Flush Time | Worst-Case Frame | Peak RSS |
| --- | --- | --- | --- | --- |
| **Kitty SHM (Linux)** | `7.17 ms → 2.90 ms` (**2.47×**, 345 FPS) | `1.85 ms → 0.36 ms` (**5.09×**) | `33.50 ms → 7.88 ms` (**4.25×**, 127 FPS min) | — |
| **Kitty Direct** | `6.84 ms → 2.78 ms` (**2.46×**, 360 FPS) | `1.48 ms → 0.35 ms` (**4.19×**) | `33.10 ms → 7.75 ms` (**4.27×**) | `52.0 → 44.7 MiB` (**−7.3 MiB**) |
| **Unicode Braille** | **1.18–1.21× faster** | — | — | — |

## Release Binaries & Runtime Verification

Built via `./scripts/release.sh` & `./scripts/package-linux.sh` (Linux static `musl` via `cargo-zigbuild`, Arch `.pkg.tar.zst`, Debian `.deb`, Alpine `.apk`), `./scripts/release-macos.sh` (macOS native stripped Mach-O linking exclusively against stock Apple system frameworks), and `scripts/release-windows.ps1` (Windows native stripped MSVC PE executable & ZIP):

| Target | Artifact Size | Link / Format Check | Runtime Verification |
| --- | ---: | --- | --- |
| `x86_64-unknown-linux-musl` | 6.5 MiB | Static ELF (`musl`, stripped) | `pty_check.py` passed (`qq`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize; 8.1 ms first frame, 11,940 KiB peak RSS, 7.8% CPU at 160×50 @ 30 FPS) |
| `aarch64-unknown-linux-musl` | 5.3 MiB | Static ELF (`musl`, stripped) | Static ELF verified via `readelf` |
| Linux Packages (`.pkg.tar.zst`, `.deb`, `.apk`) | 2.5–3.2 MiB | Arch `pacman`, Debian `dpkg`, Alpine `apk` (2.14 & 3.0 PAX) | Built for `x86_64` and `aarch64` |
| `aarch64-apple-darwin` | 4.9 MiB | Mach-O 64-bit `arm64` (stock Apple system libs only) | `pty_check.py` passed natively on Apple M4 (`qq`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize; 188.7 ms first frame at 160×50 @ 30 FPS) |
| `x86_64-pc-windows-msvc` (`.exe` / `.zip`) | 5.9 MiB / 2.9 MiB | Native PE32+ x86-64 (MSVC, stripped) | Native Windows 11 484/484 tests (+1 Unix-only ignored), live Win32/NT & GPU telemetry, `--help` (`%APPDATA%`, no `--opsec`), clean non-TTY exit, and ZIP SHA-256 verification passed |
