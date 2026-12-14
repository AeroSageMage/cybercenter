//! The command line indexes actions and the active dashboard's own channels.
use crate::{scenes::Kind, ui::ViewState};
use crossterm::event::KeyCode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Target {
    Key(KeyCode),
    Channel(usize),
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
    let motion = if state.paused {
        "Resume animation"
    } else {
        "Pause animation"
    };
    let commands = [
        ("Toggle fullscreen", "Enter", Enter),
        ("Open OPSEC Mainframe", "O", Char('o')),
        ("Inspect channel source", "I", Char('i')),
        ("Replace widget", "P", Char('p')),
        ("Channel settings", "S", Char('s')),
        ("Settings home", "G", Char('g')),
        (motion, "Space", Char(' ')),
        ("Next dashboard", "]", Char(']')),
        ("Previous dashboard", "[", Char('[')),
        ("Toggle dashboard rotation", "L", Char('l')),
        ("Next channel page", "PgDn", PageDown),
        ("Previous channel page", "PgUp", PageUp),
        ("Toggle ASCII display", "A", Char('a')),
        ("Toggle reduced colors", "C", Char('c')),
        ("Cycle phosphor theme", "Y", Char('y')),
        ("Cycle desk layout", "W", Char('w')),
        ("Toggle CRT scanlines", "X", Char('x')),
        ("Toggle signal reactivity", "B", Char('b')),
        ("Keyboard shortcuts", "?", Char('?')),
    ];
    let mut list: Vec<_> = commands
        .into_iter()
        .map(|(label, hint, key)| Command {
            label: label.into(),
            hint,
            target: Target::Key(key),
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
            Target::Key(_) => item.hint,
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
            add("Cycle mesh model", "M", Char('m'));
            add("Reset 3D camera", "T", Char('t'));
            add("Zoom in 3D mesh", "+", Char('+'));
            add("Zoom out 3D mesh", "-", Char('-'));
        }
        Kind::Plasma => {
            add("Next plasma effect", "M", Char('m'));
            add("Previous plasma effect", "←", KeyCode::Left);
            add("Next plasma effect", "→", KeyCode::Right);
            add("Shuffle plasma pattern", "T", Char('t'));
        }
        Kind::Starfield => {
            add("Next starfield mode", "M", Char('m'));
            add("Previous starfield mode", "←", KeyCode::Left);
            add("Next starfield mode", "→", KeyCode::Right);
            add("Shuffle starfield", "T", Char('t'));
        }
        Kind::Matrix => {
            add("Next matrix rain type", "M", Char('m'));
            add("Previous matrix rain type", "←", KeyCode::Left);
            add("Next matrix rain type", "→", KeyCode::Right);
            add("Shuffle matrix seed", "T", Char('t'));
        }
        Kind::Opsec => {
            add("Next OPSEC mainframe view", "M", Char('m'));
            add("Previous OPSEC view", "←", KeyCode::Left);
            add("Next OPSEC view", "→", KeyCode::Right);
            add("Deploy countermeasure strike", "F", Char('f'));
            add("Escalate new breach wave", "T", Char('t'));
            add("Increase threat intensity", "+", Char('+'));
            add("Decrease threat intensity", "-", Char('-'));
        }
        Kind::System => {
            add("Cycle telemetry page", "M", Char('m'));
            add("Previous telemetry page", "←", KeyCode::Left);
            add("Next telemetry page", "→", KeyCode::Right);
            add("Cycle sort / GPU / log scale", "V", Char('v'));
            add("Cycle core mode / flip sort", "T", Char('t'));
            add("Zoom chart window in", "+", Char('+'));
            add("Zoom chart window out", "-", Char('-'));
        }
        Kind::Scope => {
            add("Cycle audio visualizer", "M", Char('m'));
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
                add("Cycle map projection", "M", Char('m'));
            }
        }
        _ => {}
    }
}
