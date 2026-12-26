use indigo_desktop::event_log::render_log;

#[test]
fn groups_same_second_preserving_source_alignment_and_message_spacing() {
    let lines = [
        "2026-12-26T11:28:15.021000  灯  On",
        "2026-12-26T11:28:15.990000  Script  One  two\n  three",
        "2026-12-26T11:28:16.000000    Bare message",
    ];
    let (text, count) = render_log(lines.into_iter(), "", false);
    assert_eq!(count, 3);
    assert_eq!(
        text,
        concat!(
            "Dec 26, 2026 at 11:28:15 AM\n",
            "   灯      On\n",
            "   Script  One  two\n",
            "             three\n\n",
            "Dec 26, 2026 at 11:28:16 AM\n",
            "   Bare message"
        )
    );
    assert_eq!(
        render_log(std::iter::empty(), "", false),
        (String::new(), 0)
    );
}

#[test]
fn noon_midnight_and_date_changes_are_distinct() {
    let lines = [
        "2026-01-01T00:00:00  Test  A",
        "2026-01-01T12:00:00  Test  B",
        "2026-01-02T12:00:00  Test  C",
        "19:08:03  Test  D",
        "Unknown  Test  E",
    ];
    let (text, _) = render_log(lines.into_iter(), "", false);
    for expected in [
        "Jan 1, 2026 at 12:00:00 AM",
        "Jan 1, 2026 at 12:00:00 PM",
        "Jan 2, 2026 at 12:00:00 PM",
        "7:08:03 PM",
        "Unknown",
    ] {
        assert!(text.contains(expected), "{text}");
    }
}

#[test]
fn filtering_keeps_the_heading_and_matches_raw_or_displayed_time() {
    let lines = [
        "2026-12-26T18:03:04.001  Info  OK",
        "2026-12-26T18:03:04.003  Error  Offline",
    ];
    for query in ["6:03:04 pm", "18:03:04.003", "offline"] {
        let (text, count) = render_log(lines.into_iter(), query, true);
        assert_eq!(count, 1);
        assert_eq!(text, "Dec 26, 2026 at 6:03:04 PM\n   Error  Offline");
    }
}

#[test]
fn follow_only_at_the_bottom_and_without_a_selection() {
    use indigo_desktop::event_log::follows_tail;
    assert!(follows_tail(0., 0., 0., false));
    assert!(follows_tail(215., 480., 0., false));
    assert!(follows_tail(2000.5, 480., -1520., false));
    assert!(!follows_tail(2000., 480., -1500., false));
    assert!(!follows_tail(2000., 480., -1520., true));
}

#[test]
fn source_filter_groups_plugin_severities_but_displays_the_original_labels() {
    use indigo_desktop::event_log::{SourceFilter, source};
    let lines = [
        "08:01:23  Garden Light  On",
        "08:01:24  Garden Light Warning  Waiting",
        "08:01:25  Garden Light Debug  Retrying",
        "08:01:26  Garden Light Error  Failed",
        "08:01:27  Garden Light Sensor  New reading",
        "08:01:28  Error  Garden Light Error",
        "08:01:29    No source",
    ];
    assert_eq!(source("unformatted"), "Unlabeled");
    assert_eq!(source(lines[6]), "Unlabeled");
    assert_eq!(source(lines[5]), "Error");
    let mut filter = SourceFilter::default();
    assert!(lines.iter().all(|s| filter.allows(s)));
    filter.only = Some("Garden Light".into());
    let (text, count) = render_log(
        lines.into_iter().filter(|line| filter.allows(line)),
        "",
        false,
    );
    assert_eq!(count, 4);
    assert!(text.contains("Garden Light Warning"));
    assert!(text.contains("Garden Light Debug"));
    assert!(text.contains("Garden Light Error"));
    filter.hidden.insert("Garden Light".into());
    assert!(!filter.allows(lines[1]));
    filter.only = None;
    assert_eq!(lines.iter().filter(|s| filter.allows(s)).count(), 3);
    assert!(filter.allows(lines[4]));
}

#[test]
fn mini_log_exclusions_round_trip_privately() {
    use indigo_desktop::event_log::{load_hidden, save_hidden};
    use std::{collections::BTreeSet, fs, os::unix::fs::PermissionsExt, process::Command};
    // Isolate XDG_CONFIG_HOME in a child instead of mutating the test runner's environment.
    const CHILD: &str = "INDIGO_TEST_MINI_LOG_DIR";
    if let Some(tmp) = std::env::var_os(CHILD) {
        assert_eq!(std::env::var_os("XDG_CONFIG_HOME").as_ref(), Some(&tmp));
        let path = std::path::PathBuf::from(tmp).join("indigo-desktop/mini-log.json");
        assert!(load_hidden().unwrap().is_empty());
        let hidden = BTreeSet::from(["Garden Light".into(), "Unlabeled".into()]);
        save_hidden(&hidden).unwrap();
        assert_eq!(load_hidden().unwrap(), hidden);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        save_hidden(&BTreeSet::new()).unwrap();
        assert!(load_hidden().unwrap().is_empty());
        fs::write(&path, b"{").unwrap();
        assert!(load_hidden().is_err());
        return;
    }
    let tmp = std::env::temp_dir().join(format!("indigo-mini-log-test-{}", std::process::id()));
    fs::create_dir(&tmp).unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "mini_log_exclusions_round_trip_privately"])
        .env("XDG_CONFIG_HOME", &tmp)
        .env(CHILD, &tmp)
        .status()
        .unwrap();
    fs::remove_dir_all(tmp).unwrap();
    assert!(status.success());
}
