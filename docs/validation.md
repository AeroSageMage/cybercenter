# Validation Record — Cybercenter v1.4.0

Validated across **Linux (`x86_64` / `aarch64`)**, **macOS (`aarch64`, Apple M4)**, and **Windows 11 (`x86_64`, MSVC)** on 2026-12-15 with Rust 1.99.0 (`edition = "2024"`).

## Automated Quality Gates

### Linux (`./scripts/check.sh`)

Exited `0` across all four gates:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`cargo test --all-targets`**: **314 passed, 0 failed**
  - `295` library unit tests (`src/lib.rs`), covering NetAPI Compromised IP CSV/gzip parsing & Feodo fallback, `09 GLOBAL THREATS` 3-section channel (rotating 3D World Threat Grid, 2.5D Geo-Relief with 177 Natural Earth 110m country border polygons & extruded relief shading, Orbital-style Threat PIP with 6 glitch-lock transitions & 1.0px chamfered pointers, and IP Analysis Stream + Deep Inspector), all 6 OPSEC Mainframe views (`Breach` holographic monolith core & firewall cages, `Maze3D`, `Pipes4D`, `Term`, `0-Day` holographic kernel memory manifold & Ring-0 torus, and 4-topology morphing `Onion` circuits), `~` command palette & left-hand WASD controls, and Linux host telemetry
  - `11` dashboard & configuration integration tests (`tests/dashboards.rs`), including 14-channel Control Wall auto-upgrade preserving all existing widgets
  - `8` full-screen, Global Threats 3-section, OPSEC 6-view, Kitty SHM Control Wall, and deterministic fixture tests (`tests/screens.rs`)
- **`lizard -l rust -C 10 -i 0 -w src tests`** (`Lizard 1.17.31`): 0 cyclomatic complexity violations above CCN 10

### macOS (`aarch64-apple-darwin`, Apple M4)

Verified natively on Apple M4 hardware via `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, live hardware telemetry tests, and `./scripts/release-macos.sh`:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`cargo test --all-targets`**: **310 passed, 0 failed**
  - `291` library unit tests (`src/lib.rs`), including native Mach/`sysctl`/`NET_RT_IFLIST2`/`libproc`/`IOAccelerator` live hardware verification, live Darwin POSIX `shm_open` + `mmap` Kitty Graphics Protocol tests, Global Threats, and all OPSEC Mainframe unit tests
  - `11` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `8` full-screen, Global Threats, OPSEC 6-view, and live Darwin POSIX `shm_open` Control Wall integration tests (`tests/screens.rs`)

### Windows 11 (`x86_64-pc-windows-msvc`)

Verified natively on Windows 11 (`x86_64`, Intel Core i5-12500H + dual GPU) via `cargo fmt`, `cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`, live Win32/NT hardware telemetry tests, and `scripts/release-windows.ps1`:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`**: 0 warnings
- **`cargo test --all-targets --target x86_64-pc-windows-msvc`**: **303 passed, 0 failed, 1 ignored** (POSIX Kitty SHM test skipped on Windows)
  - `285` library unit tests (`src/lib.rs`), including native Win32/NT live hardware verification, Global Threats, and all OPSEC Mainframe unit tests
  - `11` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `7` full-screen, Global Threats, OPSEC 6-view, and deterministic fixture tests (`tests/screens.rs`; 1 Unix-only Kitty SHM test ignored)
- **PowerShell & Packaging Checks**: `install.ps1` parsed with zero Windows PowerShell 5.1 syntax errors; `cybercenter-x86_64-pc-windows-msvc.exe --help` advertises `--opsec` and `%APPDATA%\cybercenter\config.toml`; non-TTY `--demo` exits cleanly with status `1` and diagnostic message; ZIP archive extraction SHA-256 verified against standalone executable.

Coverage spans all 29 built-in channels (including the 3-section **Global Threats** channel powered by NetAPI Compromised IPs & embedded Natural Earth 110m 2.5D Geo-Relief, the 6-view holographic **OPSEC Mainframe**, and the 14-channel Control Wall), `~` command palette & left-hand WASD controls, all 6 System Telemetry pages (`Overview`, `Cores`, `Memory`, `GPU`, `Net & I/O`, `Tasks`) across Linux (`procfs`/`sysfs`/`drm`/`hwmon`/`nvidia-smi`), macOS (Mach `host_processor_info` / `host_statistics64`, `sysctl` / `NET_RT_IFLIST2`, `libproc`, `IOAccelerator`, `IOBlockStorageDriver`), and Windows (`NtQuerySystemInformation`, `CallNtPowerInformation`, `GlobalMemoryStatusEx`, `GetIfTable2`, `IOCTL_DISK_PERFORMANCE`, `ToolHelp32`, display registry + `nvidia-smi`), all 12 3D/4D Wireframe meshes, all 8 Plasma shaders, all 6 Starfield engines, all 6 Matrix styles, all 6 Air Traffic map projections, all 7 Audio Analyzer DSP modes (PipeWire/PulseAudio, Core Audio, and WASAPI loopback discovery), all 5 Phosphor themes, all 4 Desk layouts, Kitty Graphics Protocol `KittyShm` (`/dev/shm` on Linux, `shm_open` + `mmap` on macOS) and `KittyDirect` APC framing, custom HTTP Probe secret redaction and RTT latency mode, atomic private credential persistence (`0600` on Unix, protected user-private ACL + `MoveFileExW` on Windows), partial-success live feed parsing, and `--ascii` / reduced-color fallbacks down to `1×1` viewports.

## Release Binaries & Runtime Verification

Built via `./scripts/release.sh` & `./scripts/package-linux.sh` (Linux static `musl` via `cargo-zigbuild`, Arch `.pkg.tar.zst`, Debian `.deb`, Alpine `.apk`), `./scripts/release-macos.sh` (macOS native stripped Mach-O linking exclusively against stock Apple system frameworks), and `scripts/release-windows.ps1` (Windows native stripped MSVC PE executable & ZIP):

| Target | Artifact Size | Link / Format Check | Runtime Verification |
| --- | ---: | --- | --- |
| `x86_64-unknown-linux-musl` | 5.0 MiB | Static ELF (`musl`, stripped) | `pty_check.py` passed (`q`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize; 6.4 ms first frame, 9,436 KiB peak RSS, 6.5% CPU at 160×50 @ 30 FPS) |
| `aarch64-unknown-linux-musl` | 4.1 MiB | Static ELF (`musl`, stripped) | Static ELF verified via `readelf` |
| Linux Packages (`.pkg.tar.zst`, `.deb`, `.apk`) | 2.0–2.5 MiB | Arch `pacman`, Debian `dpkg`, Alpine `apk` (2.14 & 3.0 PAX) | Built for `x86_64` and `aarch64` |
| `aarch64-apple-darwin` | 3.8 MiB | Mach-O 64-bit `arm64` (stock Apple system libs only) | `pty_check.py` passed natively on Apple M4 (`q`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize; 183.9 ms first frame at 160×50 @ 30 FPS) |
| `x86_64-pc-windows-msvc` (`.exe` / `.zip`) | 4.5 MiB / 2.3 MiB | Native PE32+ x86-64 (MSVC, stripped) | Native Windows 11 303/303 tests (+1 Unix-only ignored), live Win32/NT & GPU telemetry, `--help` (`--opsec`), clean non-TTY exit, and ZIP SHA-256 verification passed |
