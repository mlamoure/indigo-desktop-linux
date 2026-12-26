//! A self-contained demonstration home. No network or stored credentials.
use crate::{Item, Snapshot};

enum Fixture {
    Dimmer(u8),
    Relay(bool),
    Switch(bool),
    Sensor(&'static str),
    Monitor(&'static str),
}

pub fn snapshot() -> Snapshot {
    use Fixture::*;
    let mut items = Vec::new();
    for (id, name, level, room, fixture) in [
        (101, "Accent Lights", "Main", "Lounge", Dimmer(65)),
        (102, "Bookshelf Lamp", "Main", "Lounge", Dimmer(35)),
        (103, "Breakfast Pendants", "Main", "Kitchen", Dimmer(0)),
        (104, "Ceiling Lights", "Main", "Studio", Dimmer(80)),
        (105, "Coffee Station", "Main", "Kitchen", Switch(false)),
        (106, "Courtyard Lights", "Outside", "Courtyard", Dimmer(45)),
        (107, "Desk Lamp", "Main", "Studio", Dimmer(70)),
        (108, "Dining Chandelier", "Main", "Dining Room", Dimmer(50)),
        (109, "Entry Motion", "Main", "Entry", Sensor("Clear")),
        (110, "Floor Lamp", "Main", "Lounge", Switch(true)),
        (111, "Garden Path", "Outside", "Garden", Switch(true)),
        (
            112,
            "Garden Temperature",
            "Outside",
            "Garden",
            Sensor("62 °F"),
        ),
        (113, "Guest Reading Lamp", "Upper", "Guest Room", Dimmer(0)),
        (114, "Hall Nightlight", "Upper", "Hall", Dimmer(15)),
        (
            115,
            "Hall Thermostat",
            "Upper",
            "Hall",
            Monitor("Heat · 68 °F"),
        ),
        (116, "Kitchen Counter", "Main", "Kitchen", Dimmer(85)),
        (117, "Kitchen Humidity", "Main", "Kitchen", Sensor("43%")),
        (118, "Lounge Temperature", "Main", "Lounge", Sensor("71 °F")),
        (119, "Porch Sconces", "Outside", "Porch", Switch(true)),
        (120, "Reading Lights", "Upper", "Bedroom", Dimmer(0)),
        (121, "Studio Air Quality", "Main", "Studio", Sensor("Good")),
        (122, "Studio Outlet", "Main", "Studio", Switch(false)),
        (123, "Vanity Lights", "Upper", "Bathroom", Dimmer(0)),
        (125, "Lounge Auto Lights", "Main", "Lounge", Relay(true)),
        (124, "Window Contact", "Upper", "Bedroom", Sensor("Closed")),
    ] {
        let (category, folder, value, power, brightness, detail) = match fixture {
            Dimmer(n) => (
                "Light",
                "Lighting",
                if n == 0 {
                    "Off".into()
                } else {
                    format!("{n}%")
                },
                Some(n > 0),
                Some(n),
                "Dimmable light",
            ),
            Relay(on) => (
                "Relay",
                "Automation",
                if on { "On" } else { "Off" }.into(),
                Some(on),
                None,
                "Automation zone",
            ),
            Switch(on) => (
                "Switch",
                "Switches",
                if on { "On" } else { "Off" }.into(),
                Some(on),
                None,
                "Wall switch",
            ),
            Sensor(reading) => (
                "Sensor",
                "Sensors",
                reading.into(),
                None,
                None,
                "Read-only sensor",
            ),
            Monitor(reading) => (
                "Other",
                "Climate",
                reading.into(),
                None,
                None,
                "Thermostat · Read only",
            ),
        };
        items.push(Item {
            id,
            name: name.into(),
            kind: "Device".into(),
            category: category.into(),
            level: level.into(),
            room: room.into(),
            folder: folder.into(),
            states: {
                let mut states = std::collections::BTreeMap::new();
                if let Some(on) = power {
                    states.insert("onOffState".into(), serde_json::json!(on));
                }
                if let Some(n) = brightness {
                    states.insert("brightnessLevel".into(), serde_json::json!(n));
                }
                if id == 101 {
                    for (key, channel) in [("redLevel", 100), ("greenLevel", 65), ("blueLevel", 32)]
                    {
                        states.insert(key.into(), serde_json::json!(channel));
                    }
                }
                if power.is_none() {
                    states.insert("sensorValue".into(), serde_json::json!(value));
                }
                states
            },
            value,
            power,
            brightness,
            pinned: matches!(id, 101 | 107 | 111 | 118 | 119),
            tags: vec![
                format!("level-{}", level.to_lowercase()),
                format!("room-{}", room.to_lowercase().replace(' ', "-")),
            ],
            detail: detail.into(),
            controllable: power.is_some(),
            rgb: (id == 101).then_some([100, 65, 32]),
            enabled: Some(true),
            can_enable: power.is_some(),
            can_tag: power.is_some(),
        });
    }
    for (id, kind, name, value, detail) in [
        (
            201,
            "ActionGroup",
            "Evening Glow",
            "Ready",
            "Soften the lounge and dining lights",
        ),
        (
            202,
            "ActionGroup",
            "Movie Night",
            "Ready",
            "Dim the lounge for a film",
        ),
        (
            203,
            "ActionGroup",
            "Welcome Home",
            "Ready",
            "Light the entry and porch",
        ),
        (
            301,
            "Trigger",
            "Entry Occupied",
            "Enabled",
            "When the entry sensor detects motion",
        ),
        (
            302,
            "Trigger",
            "Window Open",
            "Enabled",
            "When the bedroom window opens",
        ),
        (
            303,
            "Trigger",
            "Reading Time",
            "Disabled",
            "When the reading lamp turns on",
        ),
        (
            401,
            "Schedule",
            "Evening Lights",
            "Enabled",
            "Every day at sunset",
        ),
        (
            402,
            "Schedule",
            "Morning Coffee",
            "Enabled",
            "Weekdays at 07:00",
        ),
        (
            403,
            "Schedule",
            "Quiet Hours",
            "Enabled",
            "Every day at 22:00",
        ),
        (501, "Variable", "GuestMode", "False", "Household setting"),
        (502, "Variable", "HomeMode", "Evening", "Current scene"),
        (503, "Variable", "QuietHours", "False", "Household setting"),
    ] {
        items.push(Item {
            id,
            kind: kind.into(),
            name: name.into(),
            value: value.into(),
            detail: detail.into(),
            controllable: matches!(kind, "ActionGroup" | "Schedule"),
            enabled: (kind == "Schedule").then_some(value == "Enabled"),
            category: if kind == "ActionGroup" {
                "Action group"
            } else {
                kind
            }
            .into(),
            ..Default::default()
        });
    }
    let logs = [
        "18:20:00  Schedule  Evening Lights started at sunset.",
        "18:20:00  Lighting  Garden Path switched on.",
        "18:20:00  Lighting  Courtyard Lights set to 45%.",
        "18:20:03  Warning  Porch Sconces did not respond. Retrying in 5 seconds.",
        "18:20:08  Lighting  Porch Sconces confirmed on.",
        "18:24:12  Sensor  Entry Motion detected movement.",
        "18:24:12  Trigger  Entry Occupied ran Welcome Home.",
        "18:25:42  Sensor  Entry Motion returned to clear.",
        "18:30:00  Variable  HomeMode changed from Day to Evening.",
        "18:30:00  Action  Evening Glow started.",
        "18:30:00  Lighting  Accent Lights set to 65%.",
        "18:30:00  Lighting  Bookshelf Lamp set to 35%.",
        "18:30:00  Lighting  Dining Chandelier set to 50%.",
        "18:30:05  Action  Evening Glow completed.",
        "18:31:14  Sensor  Lounge Temperature changed from 70 °F to 71 °F.",
    ]
    .into_iter()
    .map(|line| format!("2026-06-12T{line}"))
    .collect();
    Snapshot {
        online: true,
        status: "Demo".into(),
        tags: items
            .iter()
            .flat_map(|i| i.tags.iter().cloned())
            .chain(["evening".into(), "accent".into()])
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
        items,
        logs,
    }
}
