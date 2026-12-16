use cybercenter::config::{Config, Dashboard, new_id};
use cybercenter::scenes::Kind;

fn path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("cybercenter-config-{}.toml", new_id()))
}
#[test]
fn legacy_migration_is_delayed_until_successful_save() {
    let path = path();
    let legacy = "symbols = ['AMD']\nanimation = false\n[refresh]\nstocks = 120\n";
    std::fs::write(&path, legacy).unwrap();
    let config = Config::load(Some(&path)).unwrap();
    assert_eq!(config.dashboards.len(), 1);
    assert_eq!(config.dashboards[0].widgets.len(), 16);
    assert_eq!(config.dashboards[0].widgets[0].symbols, ["AMD"]);
    assert_eq!(config.dashboards[0].widgets[0].refresh.stocks, 120);
    assert!(!config.animation);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), legacy);
    config.save(&path).unwrap();
    let loaded = Config::load(Some(&path)).unwrap();
    assert_eq!(loaded.dashboards[0].id, config.dashboards[0].id);
    assert_eq!(
        loaded.dashboards[0].widgets[0].id,
        config.dashboards[0].widgets[0].id
    );
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("version = 2")
    );
    std::fs::remove_file(path).unwrap();
}
#[test]
fn duplicates_have_independent_settings_and_new_ids() {
    let mut config = Config::default();
    config.ensure_dashboards();
    let mut copy = config.dashboards[0].duplicate();
    copy.widgets[0].symbols = vec!["AMD".into()];
    copy.widgets[0].title = "Independent".into();
    assert_ne!(copy.id, config.dashboards[0].id);
    for (a, b) in copy.widgets.iter().zip(&config.dashboards[0].widgets) {
        assert_ne!(a.id, b.id);
    }
    assert_ne!(
        copy.widgets[0].symbols,
        config.dashboards[0].widgets[0].symbols
    );
    config.dashboards.push(copy);
    config.dashboards.swap(0, 1);
    config.validate().unwrap();
}
#[test]
fn invalid_save_does_not_replace_valid_file() {
    let path = path();
    let mut config = Config::default();
    config.ensure_dashboards();
    config.save(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    config.dashboards[0].widgets[0].speed = f64::NAN;
    assert!(config.save(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    std::fs::remove_file(path).unwrap();
}
#[test]
fn dashboard_limits_and_unique_ids_are_validated() {
    let mut config = Config::default();
    for _ in 0..99 {
        config.dashboards.push(Dashboard::new(&config));
    }
    config.validate().unwrap();
    config.dashboards.push(Dashboard::new(&config));
    assert!(config.validate().is_err());
    config.dashboards.pop();
    config.dashboards[1].id = config.dashboards[0].id.clone();
    assert!(config.validate().is_err());
    config.dashboards.clear();
    assert!(config.save(&path()).is_err());
}
#[test]
fn replacement_keeps_neighbor_assignments_after_roundtrip() {
    let path = path();
    let mut config = Config::default();
    config.ensure_dashboards();
    let ids: Vec<_> = config.dashboards[0]
        .widgets
        .iter()
        .map(|w| w.id.clone())
        .collect();
    config.dashboards[0].widgets[4].kind = Kind::Weather;
    config.save(&path).unwrap();
    let restored = Config::load(Some(&path)).unwrap();
    assert_eq!(restored.dashboards[0].widgets[4].kind, Kind::Weather);
    assert_eq!(
        restored.dashboards[0]
            .widgets
            .iter()
            .map(|w| w.id.clone())
            .collect::<Vec<_>>(),
        ids
    );
    std::fs::remove_file(path).unwrap();
}
#[test]
fn write_failure_preserves_existing_target() {
    let path = path();
    std::fs::create_dir(&path).unwrap();
    let mut config = Config::default();
    config.ensure_dashboards();
    assert!(config.save(&path).is_err());
    assert!(path.is_dir());
    std::fs::remove_dir(path).unwrap();
}

#[test]
fn shipped_example_loads() {
    let example = std::path::PathBuf::from("config.example.toml");
    let config = Config::load(Some(&example)).unwrap();
    assert_eq!(config.dashboards.len(), 1);
    assert_eq!(config.rotation.seconds, 12);
}

#[test]
fn legacy_enabled_list_only_seeds_allowed_types() {
    let mut config: Config = toml::from_str("enabled = ['weather']").unwrap();
    config.ensure_dashboards();
    assert!(
        config.dashboards[0]
            .widgets
            .iter()
            .all(|w| w.kind == Kind::Weather)
    );
}

#[test]
fn new_dashboard_has_ascii_variety_and_keeps_globe_optional() {
    let dashboard = Dashboard::new(&Config::default());
    assert!(!dashboard.widgets.iter().any(|w| w.kind == Kind::Globe));
    for kind in [
        Kind::Threats,
        Kind::GlobalThreats,
        Kind::Wireframe,
        Kind::Matrix,
        Kind::Starfield,
        Kind::Plasma,
        Kind::Opsec,
    ] {
        assert!(dashboard.widgets.iter().any(|w| w.kind == kind));
    }
    let th = dashboard
        .widgets
        .iter()
        .position(|w| w.kind == Kind::Threats)
        .unwrap();
    assert_eq!(dashboard.widgets[th + 1].kind, Kind::GlobalThreats);
    assert!(cybercenter::scenes::PANELS.contains(&Kind::Globe));
}
#[test]
fn saved_globe_assignment_is_preserved() {
    let path = path();
    let mut config = Config::default();
    config.ensure_dashboards();
    config.dashboards[0].widgets[4].kind = Kind::Globe;
    config.save(&path).unwrap();
    let restored = Config::load(Some(&path)).unwrap();
    assert_eq!(restored.dashboards[0].widgets[4].kind, Kind::Globe);
    std::fs::remove_file(path).unwrap();
}
#[test]
fn widget_catalogue_keys_are_stable_and_unique() {
    let mut keys = std::collections::HashSet::new();
    for kind in cybercenter::scenes::PANELS {
        assert!(keys.insert(kind.config_key()));
        let encoded = serde_json::to_string(kind).unwrap();
        assert_eq!(encoded, format!("\"{}\"", kind.config_key()));
        assert_eq!(serde_json::from_str::<Kind>(&encoded).unwrap(), *kind);
        assert!(!kind.title().is_empty());
    }
}

#[test]
fn opsec_is_only_a_channel_and_can_be_disabled() {
    let kind = Kind::Opsec;
    let flag = format!("--{}", kind.config_key());
    assert!(cybercenter::config::Options::parse([flag]).is_err());
    let mut config = Config::default();
    config.ensure_dashboards();
    config.set_channel_disabled(kind, true);
    let saved = toml::to_string(&config).unwrap();
    let mut restored: Config = toml::from_str(&saved).unwrap();
    assert!(restored.is_channel_disabled(kind));
    restored.set_channel_disabled(kind, false);
    assert!(!restored.is_channel_disabled(kind));
}

#[test]
fn research_wall_example_keeps_two_explicit_desks_and_unique_widgets() {
    use cybercenter::scenes::Kind;
    let config = Config::load(Some(&std::path::PathBuf::from(
        "examples/research-wall.toml",
    )))
    .unwrap();
    config.validate().unwrap();
    assert!(!config.rotation.enabled);
    assert_eq!(config.dashboards.len(), 2);
    let bay = &config.dashboards[0];
    let ops = &config.dashboards[1];
    assert_eq!(bay.name, "Bay Area Field Desk");
    assert_eq!(ops.name, "Operations Desk");
    assert_eq!(bay.widgets.len(), 6);
    assert_eq!(ops.widgets.len(), 6);
    assert_eq!(bay.widgets[0].wave_station.as_deref(), Some("46026"));
    assert_eq!(bay.widgets[1].kind, Kind::ReleaseRadar);
    assert!(
        ops.widgets
            .iter()
            .any(|widget| widget.kind == Kind::YieldCurve)
    );
    let widget_ids: std::collections::BTreeSet<_> = config
        .dashboards
        .iter()
        .flat_map(|dashboard| dashboard.widgets.iter().map(|widget| &widget.id))
        .collect();
    assert_eq!(widget_ids.len(), 12);
}

#[test]
fn explicit_one_widget_desk_round_trips_without_appending_default_feeds() {
    let path = path();
    let mut config = Config::default();
    config.ensure_dashboards();
    config.dashboards[0].widgets.truncate(1);
    let id = config.dashboards[0].widgets[0].id.clone();
    config.dashboards[0].widgets[0].kind = Kind::ReleaseRadar;
    config.save(&path).unwrap();
    let mut restored = Config::load(Some(&path)).unwrap();
    restored.ensure_dashboards();
    assert_eq!(restored.dashboards[0].widgets.len(), 1);
    assert_eq!(restored.dashboards[0].widgets[0].id, id);
    assert_eq!(restored.dashboards[0].widgets[0].kind, Kind::ReleaseRadar);
    restored.dashboards[0].widgets.clear();
    assert!(restored.validate().is_err());
    std::fs::remove_file(path).unwrap();
}
