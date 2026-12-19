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
    if options.emit_host_json {
        println!("{}", cybercenter::providers::fleet::emit_local_host_json());
        return Ok(());
    }
    if options.help {
        let config_hint = if cfg!(windows) {
            "%APPDATA%\\cybercenter\\config.toml (or $XDG_CONFIG_HOME)"
        } else {
            "$XDG_CONFIG_HOME/cybercenter/config.toml (default ~/.config)"
        };
        print!(
            "CYBERCENTER — Linux, macOS & Windows terminal control wall\n\nUsage: cybercenter [--demo | --live] [--config PATH] [--fps 1..60] [--seed N] [--ascii] [--theme NAME] [--layout NAME]\n\nWASD / Arrows  Move highlight (Mainframe) or operate engaged widget (A/D tabs, W/S items/rows)\nE / Enter      Engage highlighted widget -> Fullscreen   |   Esc  Drop out one level\nShift+Arrows   Reorder highlighted widget slot (Mainframe, Config Visible Widgets & Top Bar)\nR replace widget   G config   V layout / widget alt-view   T rotate / tour   F widget action   +/- zoom\nC theme   X source inspector   Z shortcuts   Space pause   ~ / ` / Ctrl+K commands & config\nTab / Shift+Tab channel   PgUp / PgDn page   1–0 channel   [ / ] or F1–F12 dashboard   QQ / Ctrl+Q quit\n\nThemes: phosphor_mint, amber_crt, arctic_radar, crimson_ops, ultraviolet\nLayouts: control_desk, command_grid, dual_scope, cinema\nConfig: {config_hint}\nCredentials: Configurations → Finnhub / OpenSky, or CYBERCENTER_FINNHUB_TOKEN / CYBERCENTER_OPENSKY_CLIENT_ID / CYBERCENTER_OPENSKY_CLIENT_SECRET\n"
        );
        return Ok(());
    }
    let config = Config::load(options.config.as_ref())?;
    app::run(&config, &options).map_err(|e| e.to_string())
}
