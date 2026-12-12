# Validation Record — Cybercenter v1.0.0

Validated on Linux on 2026-12-12 with Rust 1.99.0 (`edition = "2024"`).

## Automated Quality Gates

`./scripts/check.sh` exited `0` across all four gates:

- **`cargo fmt --all -- --check`**: 0 formatting diffs
- **`cargo clippy --all-targets -- -D warnings`**: 0 warnings
- **`cargo test --all-targets`**: **214 passed, 0 failed**
  - `197` library unit tests (`src/lib.rs`)
  - `11` dashboard & configuration integration tests (`tests/dashboards.rs`)
  - `6` full-screen, Kitty SHM Control Wall, and deterministic fixture tests (`tests/screens.rs`)
- **`lizard -l rust -C 10 -i 0 -w src tests`** (`Lizard 1.17.31`): 0 cyclomatic complexity violations above CCN 10

Coverage spans all 27 built-in channels, all 6 System Telemetry pages (`Overview`, `Cores`, `Memory`, `GPU`, `Net & I/O`, `Tasks`), all 12 3D/4D Wireframe meshes, all 8 Plasma shaders, all 6 Starfield engines, all 6 Matrix styles, all 6 Air Traffic map projections, all 7 Audio Analyzer DSP modes, all 5 Phosphor themes, all 4 Desk layouts, Kitty Graphics Protocol `KittyShm` multi-widget slot retention and `KittyDirect` APC framing, custom HTTP Probe secret redaction and RTT latency mode, atomic `0600` credential persistence, partial-success live feed parsing, and `--ascii` / reduced-color fallbacks down to `1×1` viewports.

## Static Release Binaries & PTY Verification

Built via `./scripts/release.sh` using `cargo-zigbuild` and verified with `readelf` (no dynamic interpreter `INTERP`, no `NEEDED` shared libraries) and `scripts/pty_check.py`:

| Target | Executable Size | Static Check | Runtime Verification |
| --- | ---: | --- | --- |
| `x86_64-unknown-linux-musl` | 4.4 MiB | Static ELF (`musl`, stripped) | `pty_check.py` passed (`q`, disconnect, `SIGTERM`, `SIGINT`, `SIGHUP`, live resize) |
| `aarch64-unknown-linux-musl` | 3.6 MiB | Static ELF (`musl`, stripped) | Static ELF verified via `readelf` |

At `160×50` targeting 30 FPS in `--demo` mode, `cybercenter-x86_64-unknown-linux-musl` rendered its first terminal frame in **19.8 ms**, used **7,408 KiB** peak resident memory, and consumed **0.16 CPU seconds over 3.1 s (5.2% CPU)** while restoring terminal attributes, cursor visibility, and alternate screen state cleanly across all exit signals.
