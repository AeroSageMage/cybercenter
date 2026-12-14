#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("CYBERCENTER supports Linux, macOS and Windows only");

use cybercenter::{
    app,
    config::{Config, Options},
};
use std::io::Write;

fn main() -> std::process::ExitCode {
    match start() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "cybercenter: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
fn start() -> Result<(), String> {
    let options = Options::parse(std::env::args().skip(1))?;
    if options.help {
        let config_hint = if cfg!(windows) {
            "%APPDATA%\\cybercenter\\config.toml (or $XDG_CONFIG_HOME)"
        } else {
            "$XDG_CONFIG_HOME/cybercenter/config.toml (default ~/.config)"
        };
        print!(
            "CYBERCENTER — Linux, macOS & Windows terminal control wall\n\nUsage: cybercenter [--demo | --live] [--opsec] [--config PATH] [--fps 1..60] [--seed N] [--ascii] [--theme NAME] [--layout NAME]\n\nTab or Up/Down select  1–0 fullscreen  O OPSEC mainframe  Enter / Esc focus  P widget library\nY cycle theme  W cycle layout  X CRT scanlines  B signal reactivity\nS widget settings  G settings home  F1–F12 dashboard\n[ / ] or R dashboards  L auto-rotate  PgUp / PgDn overflow\n: or Ctrl+K commands  M mesh/view  Drag 3D orbit  Space pause\nLeft/Right telemetry, OPSEC, scope, city or target  F fire countermeasure  +/- zoom  V mode  T wave/reset\nI source inspector  A / C display  ? help  Q exit\n\nThemes: phosphor_mint, amber_crt, arctic_radar, crimson_ops, ultraviolet\nLayouts: control_desk, command_grid, dual_scope, cinema\nConfig: {config_hint}\nCredentials: Settings → Providers, or CYBERCENTER_FINNHUB_TOKEN / CYBERCENTER_OPENSKY_CLIENT_ID / CYBERCENTER_OPENSKY_CLIENT_SECRET\n"
        );
        return Ok(());
    }
    let config = Config::load(options.config.as_ref())?;
    app::run(&config, &options).map_err(|e| e.to_string())
}
