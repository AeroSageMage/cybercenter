# Validation Record — Cybercenter v1.1.0

Validated on both **Linux (`x86_64`)** and **macOS (`aarch64`, Apple M4)** on 2026-12-12 with Rust 1.99.0 (`edition = "2024"`).

## Automated Quality Gates

### Linux (`./scripts/check.sh`)

Exited `0` across all four gates:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`cargo test --all-targets`**: **230 passed, 0 failed**
  - `213` library unit tests (`src/lib.rs`)
  - `11` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `6` full-screen, Kitty SHM Control Wall, and deterministic fixture tests (`tests/screens.rs`)
- **`lizard -l rust -C 10 -i 0 -w src tests`** (`Lizard 1.17.31`): 0 cyclomatic complexity violations above CCN 10

### macOS (`aarch64-apple-darwin`, Apple M4)

Verified natively on Apple M4 hardware via `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, live hardware telemetry tests, and `./scripts/release-macos.sh`:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`cargo test --all-targets`**: **226 passed, 0 failed**
  - `209` library unit tests (`src/lib.rs`), including native Mach/sysctl/NET_RT_IFLIST2/libproc/IOAccelerator live hardware verification (`Apple M4`, 10 cores, 16,384 MiB unified memory, GPU `Apple M4`, physical disks, interfaces, live tasks) and live Darwin POSIX `shm_open` + `mmap` Kitty Graphics Protocol tests
  - `11` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `6` full-screen & live Darwin POSIX `shm_open` Control Wall integration tests (`tests/screens.rs`)

Coverage spans all 27 built-in channels, all 6 System Telemetry pages (`Overview`, `Cores`, `Memory`, `GPU`, `Net & I/O`, `Tasks`) across Linux (`procfs`/`sysfs`/`drm`/`hwmon`/`nvidia-smi`) and macOS (Mach `host_processor_info` / `host_statistics64`, `sysctl` / `NET_RT_IFLIST2`, `libproc`, `IOAccelerator`, `IOBlockStorageDriver`), all 12 3D/4D Wireframe meshes, all 8 Plasma shaders, all 6 Starfield engines, all 6 Matrix styles, all 6 Air Traffic map projections, all 7 Audio Analyzer DSP modes (PipeWire/PulseAudio & Core Audio loopback discovery), all 5 Phosphor themes, all 4 Desk layouts, Kitty Graphics Protocol `KittyShm` (`/dev/shm` on Linux, `shm_open` + `mmap` on macOS) and `KittyDirect` APC framing, custom HTTP Probe secret redaction and RTT latency mode, atomic `0600` credential persistence, partial-success live feed parsing, and `--ascii` / reduced-color fallbacks down to `1×1` viewports.

## Release Binaries & PTY Verification

Built via `./scripts/release.sh` (Linux static `musl` via `cargo-zigbuild`, verified with `readelf` for zero `INTERP` and zero `NEEDED` shared libraries) and `./scripts/release-macos.sh` (macOS native stripped Mach-O, verified via `file` and `otool -L` to link exclusively against stock Apple system frameworks: `CoreFoundation`, `CoreAudio`, `AudioToolbox`, `libiconv`, `libSystem.B.dylib`):

| Target | Executable Size | Link Check | Runtime Verification |
| --- | ---: | --- | --- |
| `x86_64-unknown-linux-musl` | 4.4 MiB | Static ELF (`musl`, stripped) | `pty_check.py` passed (`q`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize; 17.7 ms first frame, 7,064 KiB peak RSS, 5.2% CPU at 160×50 @ 30 FPS) |
| `aarch64-unknown-linux-musl` | 3.6 MiB | Static ELF (`musl`, stripped) | Static ELF verified via `readelf` |
| `aarch64-apple-darwin` | 3.3 MiB | Mach-O 64-bit `arm64` (stock Apple system libs only) | `pty_check.py` passed natively on Apple M4 (`q`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize; 165 ms first frame at 160×50 @ 30 FPS) |
