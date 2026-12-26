use indigo_desktop::transport::{Event, Feed, feed_url};
use serde_json::json;

#[test]
fn only_tls_without_userinfo_or_url_keys() {
    for invalid in [
        "ws://example.org",
        "http://example.org",
        "wss://someone:pass@example.org",
        "wss://example.org/?api-key=secret",
        "wss://example.org/other",
        "wss://example.org/#key",
    ] {
        assert!(feed_url(invalid).is_none());
    }
    assert_eq!(
        feed_url("https://example.org:8176").unwrap().as_str(),
        "wss://example.org:8176/v3/api/ws/full-feed"
    );
}

#[test]
fn nested_changes_and_tag_deltas_preserve_other_fields() {
    let mut feed = Feed::default();
    let device = json!({"id":1,"name":"Lamp","states":{"brightnessLevel":30},"tags":["a","b"]});
    feed.ingest(&json!({"message":"refresh","objectType":"indigo.Device","list":[device]}))
        .unwrap();
    let patch = json!({"message":"patch","objectType":"indigo.Device","objectId":1,"patch":[
        ["change","states.brightnessLevel",[30,45]],
        ["change",["tags",0],["a","living-room"]],
        ["remove","tags",[[1,"b"]]],
        ["add","tags",[[1,"upstairs"]]],
        ["add","states",[["status","ok"]]]
    ]});
    assert_eq!(
        feed.ingest(&patch).unwrap(),
        vec![Event::Upsert(
            "Device".into(),
            json!({"id":1,"name":"Lamp","states":{"brightnessLevel":45,"status":"ok"},"tags":["living-room","upstairs"]})
        )]
    );
    let remove = json!({"message":"delete","objectType":"indigo.Device","objectId":1});
    assert_eq!(
        feed.ingest(&remove).unwrap(),
        vec![Event::Remove("Device".into(), 1)]
    );
    assert!(feed.ingest(&patch).is_none());
}

#[test]
fn folders_have_independent_ids_and_replace_on_refresh() {
    let mut feed = Feed::default();
    for kind in ["indigo.Device", "indigo.Device.Folder"] {
        feed.ingest(&json!({"message":"add","objectType":kind,"objectDict":{"id":1,"name":kind}}))
            .unwrap();
    }
    let patch = json!({"message":"patch","objectType":"indigo.Device.Folder","objectId":1,
        "patch":[["change","name",["indigo.Device.Folder","Lamps"]]]});
    assert_eq!(
        feed.ingest(&patch).unwrap(),
        vec![Event::Upsert(
            "DeviceFolder".into(),
            json!({"id":1,"name":"Lamps"})
        )]
    );
    let refresh = json!({"message":"refresh","objectType":"indigo.Device.Folder","list":[]});
    assert_eq!(
        feed.ingest(&refresh).unwrap(),
        vec![Event::Remove("DeviceFolder".into(), 1)]
    );
}

#[test]
fn error_precedes_refresh_and_log_entries_are_plain_text() {
    let mut feed = Feed::default();
    let events = feed
        .ingest(&json!({"error":"invalid","message":"refresh","objectType":"indigo.Device"}))
        .unwrap();
    assert!(matches!(events.as_slice(), [Event::Error(_)]));
    let line = json!({"timeStamp":"12:00","typeStr":"Test","message":"One\nTwo"});
    let history = json!({"message":"refresh","objectType":"indigo.LogEvent","list":[line]});
    let live = json!({"message":"add","objectType":"indigo.LogEvent","objectDict":line});
    for frame in [history, live] {
        assert_eq!(
            feed.ingest(&frame).unwrap(),
            vec![Event::Log("12:00  Test  One\nTwo".into())]
        );
    }
}
