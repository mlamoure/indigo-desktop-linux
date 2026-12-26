//! Map remote objects into the narrow data shared by Quick Controls and the desktop.
use crate::{Config, Item};
use serde_json::Value;
use std::collections::BTreeSet;

fn label(tag: &str) -> String {
    tag.split('-')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            let first = chars.next().unwrap_or_default();
            format!("{}{}", first.to_uppercase(), chars.as_str())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn location(tags: &[String], config: &Config) -> (String, String) {
    let mut levels = BTreeSet::new();
    let mut rooms = BTreeSet::new();
    for tag in tags {
        if let Some(mapped) = config.rooms.get(tag) {
            rooms.insert(label(tag.strip_prefix("room-").unwrap_or(tag)));
            if !mapped.is_empty() {
                levels.insert(label(mapped.strip_prefix("level-").unwrap_or(mapped)));
            }
        } else if let Some(room) = tag.strip_prefix("room-") {
            rooms.insert(label(room));
        } else if let Some(level) = tag.strip_prefix("level-") {
            levels.insert(label(level));
        } else if config.levels.contains(tag) || config.rooms.values().any(|l| l == tag) {
            levels.insert(label(tag));
        }
    }
    if rooms.len() > 1 || levels.len() > 1 {
        return ("Review".into(), "Conflicting tags".into());
    }
    match (levels.pop_first(), rooms.pop_first()) {
        (Some(level), Some(room)) => (level, room),
        (Some(level), None) => (level, "Other".into()),
        (None, room) => ("Review".into(), room.unwrap_or_else(|| "Unassigned".into())),
    }
}

fn text<'a>(raw: &'a Value, key: &str) -> &'a str {
    raw[key].as_str().unwrap_or_default()
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        _ => None,
    }
}

pub fn protected_tag(tag: &str) -> bool {
    matches!(
        tag,
        "unused" | "debug" | "ask-first" | "security" | "indigo-bar-hide"
    )
}

pub(crate) fn assign_location(item: &mut Item, config: &Config) {
    (item.level, item.room) = location(&item.tags, config);
}

fn supports_rgb(raw: &Value) -> bool {
    raw["supportsRGB"] == true && raw["supportsColor"] != false
}

fn safety_device(raw: &Value) -> bool {
    let flag = |value: &Value| {
        value == true
            || value == 1
            || value.as_str().is_some_and(|s| {
                matches!(
                    s.trim().to_ascii_lowercase().as_str(),
                    "true" | "yes" | "1" | "on"
                )
            })
    };
    for key in ["IsLockSubType", "IsOpenCloseSubType"] {
        if flag(&raw[key]) || flag(&raw["pluginProps"][key]) || flag(&raw["ownerProps"][key]) {
            return true;
        }
    }
    ["subType", "deviceTypeId", "model", "name"]
        .iter()
        .any(|key| {
            let name = text(raw, key).to_ascii_lowercase();
            let compact: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
            [
                "deadbolt",
                "dooropener",
                "doorcontroller",
                "doorbell",
                "garagecontroller",
                "garageopener",
                "garagedoor",
                "gateopener",
                "gatecontroller",
                "siren",
                "alarm",
                "valve",
                "sprinkler",
                "securitysystem",
                "openclose",
                "hacover",
            ]
            .iter()
            .any(|s| compact.contains(s))
                || compact.ends_with("lock")
                || compact.contains("doorlock")
                || name
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|s| s == "lock")
        })
}

fn category(raw: &Value, reviewed_switch: bool) -> &'static str {
    let plugin = text(raw, "pluginId");
    let kind = text(raw, "deviceTypeId");
    match (text(raw, "class"), plugin, kind) {
        ("indigo.SensorDevice", _, _) => "Sensor",
        ("indigo.DimmerDevice", "com.flyingdiver.indigoplugin.lutron-leap", "leapDimmer")
        | (
            "indigo.DimmerDevice",
            "com.nathansheldon.indigoplugin.HueLights",
            "hueBulb" | "hueLightStrips",
        )
        | ("indigo.DimmerDevice", "com.webdeck.indigoplugin.bafcontrol", "bafLight") => "Light",
        ("indigo.RelayDevice", "com.flyingdiver.indigoplugin.lutron-leap", "leapSwitch") => {
            "Switch"
        }
        ("indigo.RelayDevice", "com.perceptiveautomation.indigoplugin.zwave", "zwRelayType")
            if reviewed_switch =>
        {
            "Switch"
        }
        ("indigo.RelayDevice", _, "zwRelayType" | "relayGroup") => "Other",
        ("indigo.RelayDevice", _, _) if raw["supportsOnState"] == true => "Relay",
        ("indigo.DimmerDevice", _, _) if supports_rgb(raw) && raw["supportsOnState"] == true => {
            "Light"
        }
        _ => "Other",
    }
}

pub fn item(kind: &str, raw: &Value, config: &Config) -> Option<Item> {
    if raw["remoteDisplay"] == false {
        return None;
    }
    let id = raw["id"].as_u64()?;
    let name = raw["name"].as_str()?.to_owned();
    let tags: Vec<String> = raw["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let mut result = Item {
        id,
        name,
        kind: kind.to_owned(),
        tags,
        enabled: raw["enabled"].as_bool(),
        ..Default::default()
    };
    let enabled = raw["enabled"].as_bool().unwrap_or(kind == "ActionGroup");
    let error = text(raw, "errorState");
    let restricted = raw["configured"] == false
        || !error.is_empty()
        || raw["requiresConfirmation"] == true
        || raw["readOnly"] == true
        || result.tags.iter().any(|tag| protected_tag(tag));
    let mut details = Vec::new();
    match kind {
        "Device" => {
            if let Some(states) = raw["states"].as_object() {
                result.states = states.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            }
            assign_location(&mut result, config);
            let safety = safety_device(raw);
            let category = if config.excluded.contains(&id)
                || safety
                || result.tags.iter().any(|t| t == "indigo-bar-hide")
            {
                "Other"
            } else {
                category(raw, config.switches.contains(&id))
            };
            result.category = category.into();
            if matches!(category, "Light" | "Switch" | "Relay") {
                result.can_enable = !restricted && result.enabled.is_some();
                result.can_tag = !restricted && raw["tags"].is_array();
                result.power = raw["onState"]
                    .as_bool()
                    .or_else(|| raw["states"]["onOffState"].as_bool());
                if category == "Light" {
                    if supports_rgb(raw) {
                        result.rgb = Some(["redLevel", "greenLevel", "blueLevel"].map(|key| {
                            raw[key]
                                .as_f64()
                                .or_else(|| raw["states"][key].as_f64())
                                .unwrap_or(0.0)
                                .round()
                                .clamp(0.0, 100.0) as u8
                        }));
                    }
                    result.brightness = raw["brightness"]
                        .as_u64()
                        .or_else(|| raw["states"]["brightnessLevel"].as_u64())
                        .filter(|level| *level <= 100)
                        .map(|n| n as u8);
                }
                result.controllable = enabled
                    && !restricted
                    && result.power.is_some()
                    && raw["supportsOnState"] != false;
            }
            result.value = if !enabled {
                "Disabled".into()
            } else if !error.is_empty() {
                format!("Error · {error}")
            } else {
                match (result.power, result.brightness) {
                    (Some(false), _) => "Off".into(),
                    (Some(true), Some(n)) => format!("{n}%"),
                    (Some(true), None) => "On".into(),
                    _ => scalar(&raw["displayStateValUi"])
                        .or_else(|| scalar(&raw["sensorValue"]))
                        .or_else(|| scalar(&raw["displayStateValRaw"]))
                        .or_else(|| {
                            raw["onState"]
                                .as_bool()
                                .map(|on| if on { "On".into() } else { "Off".into() })
                        })
                        .unwrap_or_else(|| "Unavailable".into()),
                }
            };
            for key in ["model", "subType", "deviceTypeId", "pluginId"] {
                if !text(raw, key).is_empty() {
                    details.push(text(raw, key).to_owned());
                }
            }
            if let Some(n @ 0..=100) = raw["batteryLevel"].as_u64() {
                details.push(format!("Battery {n}%"));
            }
        }
        "ActionGroup" => {
            result.category = "Action group".into();
            result.controllable =
                enabled && !restricted && text(raw, "class") == "indigo.ActionGroup";
            result.value = if result.controllable {
                "Ready"
            } else {
                "Read only"
            }
            .into();
        }
        "Variable" => {
            result.category = "Variable".into();
            result.value = scalar(&raw["value"]).unwrap_or_default();
        }
        "Trigger" | "Schedule" => {
            result.category = kind.into();
            result.controllable = kind == "Schedule"
                && !restricted
                && result.enabled.is_some()
                && text(raw, "class") == "indigo.Schedule";
            result.value = if enabled { "Enabled" } else { "Disabled" }.into();
            if let Some(next) = raw["nextExecution"].as_str() {
                details.push(format!("Next run {next}"));
            }
        }
        _ => return None,
    }
    if let Some(changed) = raw["lastChanged"].as_str() {
        details.push(format!("Updated {changed}"));
    }
    result.detail = details.join(" · ");
    Some(result)
}
