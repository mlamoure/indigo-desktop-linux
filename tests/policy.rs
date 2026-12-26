use indigo_desktop::{Command, demo, service::validated};
#[test]
fn validate_kind_range_and_connection() {
    let mut state = demo::snapshot();
    let dim = |value| Command::Brightness { id: 101, value };
    assert_eq!(
        validated(&state, &dim(65)).unwrap()["parameters"]["value"],
        65
    );
    for value in [0, 101, 255] {
        assert!(validated(&state, &dim(value)).is_none());
    }
    for item in &state.items {
        if item.category == "Sensor" || item.kind != "Device" {
            assert!(
                validated(
                    &state,
                    &Command::Power {
                        id: item.id,
                        on: true
                    }
                )
                .is_none()
            );
        }
    }
    assert!(validated(&state, &Command::Execute { id: 101 }).is_none());
    state.online = false;
    assert!(validated(&state, &dim(50)).is_none());
}

#[test]
fn background_is_default_but_respects_opt_out_and_demo_timeout() {
    use indigo_desktop::{Config, service::idle_expired};
    use std::time::Duration;
    for cfg in [
        Config::default(),
        serde_json::from_str("{}").unwrap(),
        serde_json::from_str(r#"{"stay_connected":true}"#).unwrap(),
    ] {
        assert!(!idle_expired(&cfg, false, Duration::from_secs(600)));
        assert!(idle_expired(&cfg, true, Duration::from_secs(60)));
    }
    let cfg: Config = serde_json::from_str(r#"{"stay_connected":false}"#).unwrap();
    assert!(!idle_expired(&cfg, false, Duration::from_secs(59)));
    assert!(idle_expired(&cfg, false, Duration::from_secs(60)));
}

#[test]
fn schedules_support_enable_and_disable_without_execution() {
    use indigo_desktop::{Config, Snapshot, model::item};
    use serde_json::json;
    for enabled in [true, false] {
        let raw = json!({"id":30,"class":"indigo.Schedule","name":"Morning","enabled":enabled});
        let schedule = item("Schedule", &raw, &Config::default()).unwrap();
        let state = Snapshot {
            online: true,
            items: vec![schedule],
            ..Default::default()
        };
        assert_eq!(
            validated(
                &state,
                &Command::Schedule {
                    id: 30,
                    enabled: !enabled
                }
            ),
            Some(
                json!({"message":"indigo.schedule.enable","objectId":30,"parameters":{"value":!enabled}})
            )
        );
        assert!(validated(&state, &Command::Schedule { id: 30, enabled }).is_none());
        assert!(validated(&state, &Command::Execute { id: 30 }).is_none());
        assert!(
            validated(
                &state,
                &Command::DeviceEnabled {
                    id: 30,
                    enabled: !enabled
                }
            )
            .is_none()
        );
    }
}

#[test]
fn typed_device_edits_use_current_capabilities_and_existing_tags() {
    use indigo_desktop::{Config, Snapshot, model::item};
    use serde_json::json;
    let mut raw = json!({"id":17,"name":"Lamp","class":"indigo.DimmerDevice","enabled":true,
        "supportsOnState":true,"onState":true,"supportsRGB":true,"tags":["room-studio"]});
    let mut state = Snapshot {
        online: true,
        tags: vec![
            "room-studio".into(),
            "level-main".into(),
            "ask-first".into(),
        ],
        ..Default::default()
    };
    let cfg = Config::default();
    state.items.push(item("Device", &raw, &cfg).unwrap());
    let color = |red| Command::Color {
        id: 17,
        red,
        green: 0,
        blue: 65,
    };
    assert_eq!(
        validated(&state, &color(100)),
        Some(json!({"message":"indigo.dimmer.setColorLevels",
        "objectId":17,"parameters":{"redLevel":100,"greenLevel":0,"blueLevel":65}}))
    );
    assert!(validated(&state, &color(101)).is_none());
    let tag = |tag: &str, add| Command::Tag {
        id: 17,
        tag: tag.into(),
        add,
    };
    assert_eq!(
        validated(&state, &tag("level-main", true)).unwrap()["message"],
        "indigo.device.add_tag"
    );
    assert_eq!(
        validated(&state, &tag("room-studio", false)).unwrap()["message"],
        "indigo.device.remove_tag"
    );
    assert!(validated(&state, &tag("room-studio", true)).is_none());
    assert!(validated(&state, &tag("unknown", true)).is_none());
    assert!(validated(&state, &tag("ask-first", true)).is_none());
    raw["enabled"] = json!(false);
    state.items[0] = item("Device", &raw, &cfg).unwrap();
    assert!(validated(&state, &color(75)).is_none());
    let enable = Command::DeviceEnabled {
        id: 17,
        enabled: true,
    };
    assert_eq!(
        validated(&state, &enable),
        Some(json!({"message":"indigo.device.enable","objectId":17,"parameters":{"value":true}}))
    );
    raw["class"] = json!("indigo.SensorDevice");
    state.items[0] = item("Device", &raw, &cfg).unwrap();
    assert!(validated(&state, &enable).is_none());
    assert!(validated(&state, &tag("level-main", true)).is_none());
    raw["class"] = json!("indigo.RelayDevice");
    raw["enabled"] = json!(true);
    state.items[0] = item("Device", &raw, &cfg).unwrap();
    assert!(validated(&state, &color(75)).is_none());
    assert_eq!(
        validated(&state, &Command::Power { id: 17, on: false }).unwrap()["message"],
        "indigo.device.turnOff"
    );
    state.items[0].tags.push("ask-first".into());
    assert!(validated(&state, &tag("ask-first", false)).is_none());
}

#[test]
fn tag_library_tracks_refresh_add_and_remove() {
    use indigo_desktop::transport::{Event, Feed};
    use serde_json::json;
    let mut feed = Feed::default();
    for (frame, tags) in [
        (
            json!({"message":"refresh","objectType":"indigo.server.tags","tags":{"room-den":{}}}),
            vec!["room-den".into()],
        ),
        (
            json!({"message":"add","objectType":"indigo.Tag","objectDict":{"name":"level-upper"}}),
            vec!["level-upper".into(), "room-den".into()],
        ),
        (
            json!({"message":"delete","objectType":"indigo.Tag","objectId":"room-den"}),
            vec!["level-upper".into()],
        ),
    ] {
        assert_eq!(feed.ingest(&frame).unwrap(), vec![Event::Tags(tags)]);
    }
}

#[test]
fn demo_controls_obey_the_same_broker_rules() {
    let state = demo::snapshot();
    let relay = state.items.iter().find(|d| d.category == "Relay").unwrap();
    for cmd in [
        Command::Power {
            id: relay.id,
            on: false,
        },
        Command::Schedule {
            id: 401,
            enabled: false,
        },
        Command::DeviceEnabled {
            id: 101,
            enabled: false,
        },
        Command::Tag {
            id: 101,
            tag: "accent".into(),
            add: true,
        },
        Command::Color {
            id: 101,
            red: 15,
            green: 35,
            blue: 100,
        },
    ] {
        assert!(validated(&state, &cmd).is_some(), "{cmd:?}");
    }
    for cmd in [
        Command::Tag {
            id: 109,
            tag: "accent".into(),
            add: true,
        },
        Command::DeviceEnabled {
            id: 109,
            enabled: false,
        },
        Command::Color {
            id: 102,
            red: 15,
            green: 35,
            blue: 100,
        },
    ] {
        assert!(validated(&state, &cmd).is_none(), "{cmd:?}");
    }
}
