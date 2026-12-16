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
            "CYBERCENTER — Linux, macOS & Windows terminal control wall\n\nUsage: cybercenter [--demo | --live] [--config PATH] [--fps 1..60] [--seed N] [--ascii] [--theme NAME] [--layout NAME]\n\n~ / ` or Ctrl+K commands/configurations  Tab or Up/Down channel  1–0 fullscreen  Enter / Esc focus\nW layout  E theme  R replace widget  A source inspector  S settings  D cycle mode/model\nF or / flight search  F next event/storm  T tour/shuffle/reset  G configurations  V view  X CRT scanlines  C colors  B reactive\n[ / ] or F1–F12 dashboards  L auto-rotate  PgUp / PgDn overflow  Drag 3D orbit  Space pause\nLeft/Right view, category, city or target  +/- zoom  Z / ? help  Q exit\n\nThemes: phosphor_mint, amber_crt, arctic_radar, crimson_ops, ultraviolet\nLayouts: control_desk, command_grid, dual_scope, cinema\nConfig: {config_hint}\nCredentials: Configurations → Finnhub / OpenSky, or CYBERCENTER_FINNHUB_TOKEN / CYBERCENTER_OPENSKY_CLIENT_ID / CYBERCENTER_OPENSKY_CLIENT_SECRET\n"
        );
        return Ok(());
    }
    let config = Config::load(options.config.as_ref())?;
    app::run(&config, &options).map_err(|e| e.to_string())
}
