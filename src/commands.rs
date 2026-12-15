//! The command line indexes actions and the active dashboard's own channels.
use crate::{scenes::Kind, ui::ViewState};
use crossterm::event::KeyCode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Target {
    Key(KeyCode),
    Channel(usize),
    OpenOpsec,
    ToggleAscii,
}

pub(crate) struct Command {
    pub label: String,
    pub hint: &'static str,
    pub target: Target,
}

pub(crate) fn matches(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}

pub(crate) fn items(state: &ViewState, query: &str) -> Vec<Command> {
    use KeyCode::{Char, Enter, PageDown, PageUp};
    use Target::{Key, OpenOpsec, ToggleAscii};
    let motion = if state.paused {
        "Resume animation"
    } else {
        "Pause animation"
    };
    let commands = [
        ("Toggle fullscreen", "Enter", Key(Enter)),
        ("Open OPSEC Mainframe", "", OpenOpsec),
        ("Inspect channel source", "A", Key(Char('a'))),
        ("Replace widget", "R", Key(Char('r'))),
        ("Channel settings", "S", Key(Char('s'))),
        ("Settings home", "G", Key(Char('g'))),
        (motion, "Space", Key(Char(' '))),
        ("Next dashboard", "]", Key(Char(']'))),
        ("Previous dashboard", "[", Key(Char('['))),
        ("Toggle dashboard rotation", "L", Key(Char('l'))),
        ("Next channel page", "PgDn", Key(PageDown)),
        ("Previous channel page", "PgUp", Key(PageUp)),
        ("Toggle ASCII display", "", ToggleAscii),
        ("Toggle reduced colors", "C", Key(Char('c'))),
        ("Cycle phosphor theme", "E", Key(Char('e'))),
        ("Cycle desk layout", "W", Key(Char('w'))),
        ("Toggle CRT scanlines", "X", Key(Char('x'))),
        ("Toggle signal reactivity", "B", Key(Char('b'))),
        ("Keyboard shortcuts", "Z", Key(Char('z'))),
    ];
    let mut list: Vec<_> = commands
        .into_iter()
        .map(|(label, hint, target)| Command {
            label: label.into(),
            hint,
            target,
        })
        .collect();
    let active_kind = if state.opsec_active() {
        Kind::Opsec
    } else {
        state.widget().kind
    };
    add_widget_commands(active_kind, &mut list);
    list.extend(state.widgets().iter().enumerate().map(|(i, w)| Command {
        label: format!("Channel {:02}  {}", i + 1, w.label()),
        hint: "Jump",
        target: Target::Channel(i),
    }));
    list.retain(|item| {
        let alias = match item.target {
            Target::Channel(i) => state.widgets()[i].kind.config_key(),
            _ => item.hint,
        };
        matches(&format!("{} {alias}", item.label), query)
    });
    list
}

fn add_widget_commands(kind: Kind, list: &mut Vec<Command>) {
    use KeyCode::Char;
    let mut add = |label: &str, hint, key| {
        list.push(Command {
            label: label.into(),
            hint,
            target: Target::Key(key),
        })
    };
    match kind {
        Kind::Wireframe => {
            add("Cycle mesh model", "D", Char('d'));
            add("Reset 3D camera", "T", Char('t'));
            add("Zoom in 3D mesh", "+", Char('+'));
            add("Zoom out 3D mesh", "-", Char('-'));
        }
        Kind::Plasma => {
            add("Next plasma effect", "D", Char('d'));
            add("Previous plasma effect", "←", KeyCode::Left);
            add("Next plasma effect", "→", KeyCode::Right);
            add("Shuffle plasma pattern", "T", Char('t'));
        }
        Kind::Starfield => {
            add("Next starfield mode", "D", Char('d'));
            add("Previous starfield mode", "←", KeyCode::Left);
            add("Next starfield mode", "→", KeyCode::Right);
            add("Shuffle starfield", "T", Char('t'));
        }
        Kind::Matrix => {
            add("Next matrix rain type", "D", Char('d'));
            add("Previous matrix rain type", "←", KeyCode::Left);
            add("Next matrix rain type", "→", KeyCode::Right);
            add("Shuffle matrix seed", "T", Char('t'));
        }
        Kind::GlobalThreats => {
            add("Cycle Global Threats section", "D", Char('d'));
            add("Previous section or country", "←", KeyCode::Left);
            add("Next section or country", "→", KeyCode::Right);
            add("Inspect next random IP", "F", Char('f'));
            add("Lock or resume country tour", "T", Char('t'));
        }
        Kind::Opsec => {
            add("Next OPSEC mainframe view", "D", Char('d'));
            add("Previous OPSEC view", "←", KeyCode::Left);
            add("Next OPSEC view", "→", KeyCode::Right);
            add("Deploy countermeasure strike", "F", Char('f'));
            add("Escalate new breach wave", "T", Char('t'));
            add("Increase threat intensity", "+", Char('+'));
            add("Decrease threat intensity", "-", Char('-'));
        }
        Kind::System => {
            add("Cycle telemetry page", "D", Char('d'));
            add("Previous telemetry page", "←", KeyCode::Left);
            add("Next telemetry page", "→", KeyCode::Right);
            add("Cycle sort / GPU / log scale", "V", Char('v'));
            add("Cycle core mode / flip sort", "T", Char('t'));
            add("Zoom chart window in", "+", Char('+'));
            add("Zoom chart window out", "-", Char('-'));
        }
        Kind::Scope => {
            add("Cycle audio visualizer", "D", Char('d'));
            add("Previous audio visualizer", "←", KeyCode::Left);
            add("Next audio visualizer", "→", KeyCode::Right);
        }
        Kind::Stocks => {
            add("Previous symbol", "←", KeyCode::Left);
            add("Next symbol", "→", KeyCode::Right);
            add("Resume automatic tour", "T", Char('t'));
        }
        Kind::Weather | Kind::Flights | Kind::Satellites => {
            add("Previous city or object", "←", KeyCode::Left);
            add("Next city or object", "→", KeyCode::Right);
            add("Resume automatic tour", "T", Char('t'));
            if matches!(kind, Kind::Flights | Kind::Satellites) {
                add("Zoom in", "+", Char('+'));
                add("Zoom out", "-", Char('-'));
                add("Switch map or list", "V", Char('v'));
            }
            if kind == Kind::Flights {
                add("Cycle map projection", "D", Char('d'));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> ViewState {
        let mut config = crate::config::Config::default();
        config.ensure_dashboards();
        ViewState {
            tick: 0,
            seed: 1,
            selected: 4,
            secondary: 5,
            paused: false,
            ascii: false,
            reduced_color: false,
            mode: crate::model::Mode::Demo,
            config,
            dashboard: 0,
            capacity: 14,
            screen: crate::ui::Screen::Dashboard,
            telemetry_pages: Default::default(),
            telemetry_ctrls: Default::default(),
            scope_modes: Default::default(),
            plasma_modes: Default::default(),
            plasma_salts: Default::default(),
            starfield_modes: Default::default(),
            starfield_salts: Default::default(),
            matrix_modes: Default::default(),
            matrix_salts: Default::default(),
            air_projections: Default::default(),
            opsec_ctrls: Default::default(),
            global_threat_ctrls: Default::default(),
            seismic_ctrls: Default::default(),
            radar_ctrls: Default::default(),
            orbit_cameras: Default::default(),
            tracking: Default::default(),
            audio: Default::default(),
            signals: Default::default(),
            notice: String::new(),
        }
    }

    fn find<'a>(list: &'a [Command], label: &str) -> &'a Command {
        list.iter().find(|command| command.label == label).unwrap()
    }

    #[test]
    fn commands_use_wasd_cluster_and_palette_only_targets() {
        let list = items(&state(), "");
        assert_eq!(
            find(&list, "Inspect channel source").target,
            Target::Key(KeyCode::Char('a'))
        );
        assert_eq!(
            find(&list, "Replace widget").target,
            Target::Key(KeyCode::Char('r'))
        );
        assert_eq!(
            find(&list, "Cycle phosphor theme").target,
            Target::Key(KeyCode::Char('e'))
        );
        assert_eq!(
            find(&list, "Keyboard shortcuts").target,
            Target::Key(KeyCode::Char('z'))
        );
        assert_eq!(
            find(&list, "Open OPSEC Mainframe").target,
            Target::OpenOpsec
        );
        assert_eq!(
            find(&list, "Toggle ASCII display").target,
            Target::ToggleAscii
        );
        for legacy in ['o', 'i', 'p', 'y', 'm', ':'] {
            assert!(
                list.iter()
                    .all(|command| command.target != Target::Key(KeyCode::Char(legacy))),
                "legacy key {legacy} is still bound"
            );
        }
    }

    #[test]
    fn commands_widget_mode_shortcut_is_d() {
        let list = items(&state(), "cycle mesh model");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].hint, "D");
        assert_eq!(list[0].target, Target::Key(KeyCode::Char('d')));
    }
}
