//! The command line indexes actions and the active dashboard's own channels.
use crate::{
    keymap::{self, WidgetOp},
    scenes::Kind,
    ui::ViewState,
};
use crossterm::event::KeyCode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Target {
    Key(KeyCode),
    Widget(WidgetOp),
    Channel(usize),
    ToggleAscii,
    ToggleReducedColor,
    ToggleCrt,
    ToggleAfterglow,
    ToggleLoupe,
    ToggleDvr,
    CopyFocusCmd,
    ToggleReactive,
    ToggleUsageHud,
    CycleTopBarStyle,
    OpenTopBarSettings,
    OpenVisibleWidgets,
    Quit,
}

pub(crate) const MENU_SIZE: (u16, u16) = (124, 42);

pub(crate) fn menu(
    frame: &mut ratatui::Frame,
    config: bool,
    status: &str,
) -> ratatui::layout::Rect {
    use crate::theme;
    let area = frame.area();
    let inner = theme::dialog(
        frame,
        area,
        MENU_SIZE,
        "[Tab] COMMANDS | CONFIGURATIONS",
        status,
    );
    let outer = theme::dialog_rect(area, MENU_SIZE);
    let (offset, width) = if config { (18, 16) } else { (7, 10) };
    if outer.width >= 38 && outer.height > 0 {
        let tab = ratatui::layout::Rect::new(outer.x + offset, outer.y, width, 1);
        frame.buffer_mut().set_style(tab, theme::selected());
    }
    inner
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
    use Target::*;
    let motion = if state.paused {
        "Resume animation"
    } else {
        "Pause animation"
    };
    let commands = [
        ("Configurations", "G", Key(Char('g'))),
        ("Visible widgets & slots", "", OpenVisibleWidgets),
        ("Engage / toggle fullscreen", "E", Key(Enter)),
        ("Replace widget", "R", Key(Char('r'))),
        ("Cycle desk layout", "V", Key(Char('v'))),
        ("Cycle phosphor theme", "C", Key(Char('c'))),
        ("Toggle dashboard rotation", "T", Key(Char('t'))),
        ("Inspect channel source", "X", Key(Char('x'))),
        (motion, "Space", Key(Char(' '))),
        ("Next dashboard", "]", Key(Char(']'))),
        ("Previous dashboard", "[", Key(Char('['))),
        ("Next channel page", "PgDn", Key(PageDown)),
        ("Previous channel page", "PgUp", Key(PageUp)),
        ("Toggle CRT scanlines", "", ToggleCrt),
        ("Toggle P31 phosphor afterglow", "Shift+P", ToggleAfterglow),
        ("Toggle optical focus loupe", "Shift+L", ToggleLoupe),
        ("Toggle BLACK BOX time-machine DVR", "Ctrl+R", ToggleDvr),
        (
            "Copy focused entity command (OSC-52)",
            "Shift+Y",
            CopyFocusCmd,
        ),
        ("Toggle signal reactivity", "", ToggleReactive),
        ("Toggle usage HUD layout", "", ToggleUsageHud),
        ("Cycle top bar style", "", CycleTopBarStyle),
        ("Configure top bar", "", OpenTopBarSettings),
        ("Toggle reduced colors", "", ToggleReducedColor),
        ("Toggle ASCII display", "", ToggleAscii),
        ("Keyboard shortcuts", "Z", Key(Char('z'))),
        ("Quit Cybercenter", "QQ", Quit),
    ];
    let mut list: Vec<_> = commands
        .into_iter()
        .map(|(label, hint, target)| Command {
            label: label.into(),
            hint,
            target,
        })
        .collect();
    let enabled = state.enabled_widget_indices();
    if enabled.contains(&state.selected) {
        add_widget_commands(state.widget().kind, &mut list);
    }
    list.extend(enabled.into_iter().enumerate().map(|(number, i)| Command {
        label: format!("Channel {:02}  {}", number + 1, state.widgets()[i].label()),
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
    let spec = keymap::widget_keys(kind);
    let mut add = |label: String, hint: &'static str, op: WidgetOp| {
        list.push(Command {
            label,
            hint,
            target: Target::Widget(op),
        });
    };
    if !spec.orbit {
        if let Some(tab) = spec.tab {
            add(
                format!("Previous {}", tab.to_lowercase()),
                "A / ←",
                WidgetOp::Tab(-1),
            );
            add(
                format!("Next {}", tab.to_lowercase()),
                "D / →",
                WidgetOp::Tab(1),
            );
        }
        if let Some(item) = spec.item {
            add(
                format!("Previous {}", item.to_lowercase()),
                "W / ↑",
                WidgetOp::Item(-1),
            );
            add(
                format!("Next {}", item.to_lowercase()),
                "S / ↓",
                WidgetOp::Item(1),
            );
        }
    }
    if let Some(view) = spec.view {
        add(
            format!("Cycle {}", view.to_lowercase()),
            "V",
            WidgetOp::View,
        );
    }
    if let Some(tour) = spec.tour {
        add(format!("Widget: {tour}"), "T", WidgetOp::Tour);
    }
    if let Some(verb) = spec.verb {
        add(format!("Widget: {verb}"), "F", WidgetOp::Verb);
    }
    if let Some(zoom) = spec.zoom {
        add(
            format!("Increase {}", zoom.to_lowercase()),
            "+",
            WidgetOp::Zoom(1),
        );
        add(
            format!("Decrease {}", zoom.to_lowercase()),
            "-",
            WidgetOp::Zoom(-1),
        );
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
            selected: 5,
            secondary: 5,
            nav: Default::default(),
            paused: false,
            ascii: false,
            reduced_color: false,
            mode: crate::model::Mode::Demo,
            config,
            dashboard: 0,
            capacity: 16,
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
            flight_search: Default::default(),
            opsec_ctrls: Default::default(),
            global_threat_ctrls: Default::default(),
            seismic_ctrls: Default::default(),
            radar_ctrls: Default::default(),
            aurora_ctrls: Default::default(),
            orbit_cameras: Default::default(),
            tracking: Default::default(),
            audio: Default::default(),
            signals: Default::default(),
            ai_usage: Default::default(),
            ops: Default::default(),
            notice: String::new(),
        }
    }

    fn find<'a>(list: &'a [Command], label: &str) -> &'a Command {
        list.iter().find(|command| command.label == label).unwrap()
    }

    #[test]
    fn commands_use_streamlined_wasd_cluster_and_palette_only_toggles() {
        let list = items(&state(), "");
        assert_eq!(
            find(&list, "Inspect channel source").target,
            Target::Key(KeyCode::Char('x'))
        );
        assert_eq!(
            find(&list, "Replace widget").target,
            Target::Key(KeyCode::Char('r'))
        );
        assert_eq!(
            find(&list, "Cycle phosphor theme").target,
            Target::Key(KeyCode::Char('c'))
        );
        assert_eq!(
            find(&list, "Cycle desk layout").target,
            Target::Key(KeyCode::Char('v'))
        );
        assert_eq!(
            find(&list, "Keyboard shortcuts").target,
            Target::Key(KeyCode::Char('z'))
        );
        assert_eq!(find(&list, "Quit Cybercenter").target, Target::Quit);
        assert_eq!(
            find(&list, "Toggle CRT scanlines").target,
            Target::ToggleCrt
        );
        assert_eq!(
            find(&list, "Toggle usage HUD layout").target,
            Target::ToggleUsageHud
        );
        assert_eq!(
            find(&list, "Toggle reduced colors").target,
            Target::ToggleReducedColor
        );
        assert_eq!(
            find(&list, "Toggle ASCII display").target,
            Target::ToggleAscii
        );
        assert_eq!(list[0].label, "Configurations");
        let opsec = items(&state(), "opsec");
        assert_eq!(opsec.len(), 1);
        assert!(matches!(opsec[0].target, Target::Channel(_)));
        for legacy in ['o', 'i', 'p', 'y', 'm', ':', 'l', 'u', 'b', 'h', 'j', 'k'] {
            assert!(
                list.iter()
                    .all(|command| command.target != Target::Key(KeyCode::Char(legacy))),
                "legacy key {legacy} is still bound"
            );
        }
    }

    #[test]
    fn commands_widget_model_shortcut_comes_from_keymap_table() {
        let list = items(&state(), "cycle model");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].hint, "V");
        assert_eq!(list[0].target, Target::Widget(WidgetOp::View));
    }

    #[test]
    fn top_bar_commands_are_indexed_in_palette() {
        let list = items(&state(), "");
        assert_eq!(
            find(&list, "Toggle usage HUD layout").target,
            Target::ToggleUsageHud
        );
        assert_eq!(
            find(&list, "Cycle top bar style").target,
            Target::CycleTopBarStyle
        );
        assert_eq!(
            find(&list, "Configure top bar").target,
            Target::OpenTopBarSettings
        );
        assert_eq!(items(&state(), "configure top").len(), 1);
    }
}
