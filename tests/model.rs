use indigo_desktop::{Config, model::item};
use serde_json::{Value, json};

fn lamp() -> Value {
    json!({
        "id": 70, "name":"Lamp", "class":"indigo.DimmerDevice",
        "pluginId":"com.nathansheldon.indigoplugin.HueLights",
        "deviceTypeId":"hueBulb", "enabled":true, "onState":true, "brightness":45,
        "tags":["room-studio","level-upper","seasonal"]
    })
}

#[test]
fn lights_require_known_hardware_and_current_state() {
    let config = Config::default();
    let raw = lamp();
    let light = item("Device", &raw, &config).unwrap();
    assert!(light.controllable);
    assert_eq!(light.value, "45%");
    assert_eq!(light.level, "Upper");
    assert_eq!(light.room, "Studio");
    for (key, value) in [
        ("enabled", json!(false)),
        ("onState", Value::Null),
        ("supportsOnState", json!(false)),
        ("class", json!("indigo.SensorDevice")),
        ("pluginId", json!("unreviewed")),
        ("deviceTypeId", json!("relayGroup")),
        ("tags", json!(["ask-first"])),
        ("subType", json!("Lock")),
        ("errorState", json!("No response")),
    ] {
        let mut changed = raw.clone();
        changed[key] = value;
        assert!(
            !item("Device", &changed, &config).unwrap().controllable,
            "{key}"
        );
    }
    let mut hidden = raw;
    hidden["remoteDisplay"] = json!(false);
    assert!(item("Device", &hidden, &config).is_none());
}

#[test]
fn exact_rooms_inherit_level_and_conflicts_require_review() {
    let mut config = Config::default();
    config.rooms.insert("studio".into(), "main-level".into());
    config.levels.push("upper".into());
    let mut raw = lamp();
    for (tags, level, room) in [
        (json!(["studio", "seasonal"]), "Main Level", "Studio"),
        (json!(["studio", "upper"]), "Review", "Conflicting tags"),
        (json!(["studio", "room-shed"]), "Review", "Conflicting tags"),
        (json!(["upper"]), "Upper", "Other"),
        (json!(["seasonal"]), "Review", "Unassigned"),
    ] {
        raw["tags"] = tags;
        let d = item("Device", &raw, &config).unwrap();
        assert_eq!(d.level, level);
        assert_eq!(d.room, room);
    }
}

#[test]
fn switch_opt_in_never_grants_writes_to_sensors_or_unknown_relays() {
    let mut config = Config::default();
    let mut raw = json!({"id":70,"name":"Socket","enabled":true,"class":"indigo.RelayDevice",
      "pluginId":"com.perceptiveautomation.indigoplugin.zwave","deviceTypeId":"zwRelayType","onState":false});
    assert!(!item("Device", &raw, &config).unwrap().controllable);
    config.switches.push(70);
    assert!(item("Device", &raw, &config).unwrap().controllable);
    raw["deviceTypeId"] = json!("virtualRelay");
    assert!(!item("Device", &raw, &config).unwrap().controllable);
    raw["class"] = json!("indigo.SensorDevice");
    raw["displayStateValUi"] = json!("18 °C");
    let sensor = item("Device", &raw, &config).unwrap();
    assert!(!sensor.controllable);
    assert_eq!(sensor.value, "18 °C");
    assert_eq!(sensor.power, None);
    config.excluded.push(70);
    let hidden = item("Device", &lamp(), &config).unwrap();
    assert!(!hidden.controllable);
    assert_eq!(hidden.category, "Other");
}

#[test]
fn action_groups_respect_the_server_and_tags() {
    let config = Config::default();
    let mut raw = json!({"id":42,"name":"Scene","class":"indigo.ActionGroup"});
    assert!(item("ActionGroup", &raw, &config).unwrap().controllable);
    raw["tags"] = json!(["ask-first"]);
    assert!(!item("ActionGroup", &raw, &config).unwrap().controllable);
    for kind in ["Trigger", "Schedule", "Variable"] {
        assert!(!item(kind, &raw, &config).unwrap().controllable);
    }
}

#[test]
fn device_states_preserve_types_and_plugin_values() {
    let mut raw = lamp();
    raw["states"] = json!({"brightnessLevel":45,"onOffState":true,"dotted.key":"auto","blank":null,"data":[0,{"x":false}]});
    let d = item("Device", &raw, &Config::default()).unwrap();
    assert_eq!(serde_json::to_value(d.states).unwrap(), raw["states"]);
    assert!(
        item("Device", &lamp(), &Config::default())
            .unwrap()
            .states
            .is_empty()
    );
}

#[test]
fn generic_relay_requires_explicit_safe_on_off_support() {
    let cfg = Config::default();
    let zone = json!({"id":17,"name":"Zone","class":"indigo.RelayDevice","deviceTypeId":"auto_lights_zone",
        "enabled":true,"tags":[],"subType":"","supportsOnState":true,"onState":false});
    let d = item("Device", &zone, &cfg).unwrap();
    assert_eq!(d.category, "Relay");
    assert_eq!(d.power, Some(false));
    assert!(d.controllable && d.can_enable && d.can_tag);
    for (field, value) in [
        ("deviceTypeId", json!("relayGroup")),
        ("deviceTypeId", json!("ha_cover")),
        ("subType", json!("indigo.kRelayDeviceSubType.Lock")),
        ("subType", json!("GarageController")),
        ("subType", json!("DoorController")),
        ("subType", json!("Siren")),
        ("pluginProps", json!({"IsLockSubType":"true"})),
        ("pluginProps", json!({"IsOpenCloseSubType":true})),
        ("tags", json!(["ask-first"])),
        ("class", json!("indigo.SensorDevice")),
        ("supportsOnState", Value::Null),
    ] {
        let mut blocked = zone.clone();
        blocked[field] = value;
        let d = item("Device", &blocked, &cfg).unwrap();
        assert!(!d.controllable && !d.can_enable && !d.can_tag, "{field}");
    }
    let mut unknown = zone;
    unknown["onState"] = json!("false");
    assert!(!item("Device", &unknown, &cfg).unwrap().controllable);
}

#[test]
fn rgb_requires_dimmer_and_rgb_support() {
    let mut raw = lamp();
    raw["pluginId"] = json!("example");
    raw["supportsOnState"] = json!(true);
    raw["supportsColor"] = json!(true);
    raw["supportsRGB"] = json!(true);
    raw["redLevel"] = json!(87.6);
    raw["greenLevel"] = json!(25);
    raw["blueLevel"] = json!(12);
    let cfg = Config::default();
    let light = item("Device", &raw, &cfg).unwrap();
    assert_eq!(light.rgb, Some([88, 25, 12]));
    assert!(light.controllable);
    raw["supportsRGB"] = json!(false);
    assert_eq!(item("Device", &raw, &cfg).unwrap().rgb, None);
    raw["supportsRGB"] = json!(true);
    raw["class"] = json!("indigo.SensorDevice");
    assert_eq!(item("Device", &raw, &cfg).unwrap().rgb, None);
}
