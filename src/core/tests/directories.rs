use crate::{Intent, Model, Settings, Tab, TabPane, directories};
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn directory_titles_validate_paths_hosts_and_titles() {
    let mut settings = Settings::default();
    settings
        .set(
            "directory_titles",
            json!({
                "~/hello": "Wassup",
                "~": "Home",
                "/etc/nginx": "Nginx",
                "/": "Root",
                "darkie:~/hello": "Dark hello",
                "darkie:/srv/app": "App",
                "C:/work": "Work",
            }),
        )
        .unwrap();
    assert_eq!(settings.directory_titles["~/hello"], "Wassup");

    for invalid in [
        json!({"hello": "Relative"}),
        json!({"~/hello": ""}),
        json!({"~/hello": "   "}),
        json!({"~/hello": "bad\ntitle"}),
        json!({"bad host:~/hello": "Space in host"}),
        json!({"~/hello": "A", "~/hello/": "B"}),
        json!({"darkie:~/hello": "A", "Darkie:~/hello/": "B"}),
        json!(["~/hello"]),
    ] {
        let mut s = Settings::default();
        assert!(
            s.set("directory_titles", invalid.clone()).is_err(),
            "accepted {invalid}"
        );
    }
}

#[test]
fn directory_lookup_matches_subdirectories_specificity_and_host_scope() {
    let titles = BTreeMap::from([
        ("~".to_owned(), "Home".to_owned()),
        ("~/hello".to_owned(), "Wassup".to_owned()),
        ("~/hello/sub".to_owned(), "Sub".to_owned()),
        ("darkie:~/hello".to_owned(), "Dark Wassup".to_owned()),
        ("/etc/nginx".to_owned(), "Nginx".to_owned()),
    ]);

    // Shared ~/hello works on macOS and Linux using each machine's home.
    assert_eq!(
        directories::lookup(
            &titles,
            "/Users/fredrir/hello",
            Some("/Users/fredrir"),
            "macie",
            "local"
        ),
        Some("Wassup")
    );
    assert_eq!(
        directories::lookup(
            &titles,
            "/home/fredrir/hello",
            Some("/home/fredrir"),
            "archie",
            "archie"
        ),
        Some("Wassup")
    );

    // Subdirectories match, and component boundaries are respected.
    assert_eq!(
        directories::lookup(
            &titles,
            "/Users/fredrir/hello/other/deep",
            Some("/Users/fredrir"),
            "macie",
            "local"
        ),
        Some("Wassup")
    );
    assert_eq!(
        directories::lookup(
            &titles,
            "/Users/fredrir/hello2",
            Some("/Users/fredrir"),
            "macie",
            "local"
        ),
        Some("Home")
    );

    // Host-scoped entry wins at equal path depth (including FQDN).
    assert_eq!(
        directories::lookup(
            &titles,
            "/home/fredrir/hello/other",
            Some("/home/fredrir"),
            "darkie.tailnet.ts.net",
            "archie"
        ),
        Some("Dark Wassup")
    );

    // More specific path beats shallower host-scoped path.
    assert_eq!(
        directories::lookup(
            &titles,
            "/home/fredrir/hello/sub/leaf",
            Some("/home/fredrir"),
            "darkie",
            "darkie"
        ),
        Some("Sub")
    );

    // Absolute path outside home.
    assert_eq!(
        directories::lookup(&titles, "/etc/nginx/sites", Some("/home/me"), "archie", ""),
        Some("Nginx")
    );
    assert_eq!(
        directories::lookup(&titles, "/var/log", Some("/home/me"), "archie", ""),
        None
    );
}

#[test]
fn tab_and_pane_locations_prefer_directory_titles_over_repo_root() {
    let titles = BTreeMap::from([("~/hello".to_owned(), "Wassup".to_owned())]);
    let tab = Tab {
        cwd: "/home/fredrir/hello/src".into(),
        repo_root: Some("/home/fredrir/hello".into()),
        home: Some("/home/fredrir".into()),
        host: "archie".into(),
        ..Tab::default()
    };
    assert_eq!(
        tab.location_with_titles(Some("/Users/fredrir"), &titles)
            .as_deref(),
        Some("Wassup")
    );

    let pane = TabPane {
        cwd: "/home/fredrir/hello".into(),
        home: Some("/home/fredrir".into()),
        host: "archie".into(),
        title: "zsh".into(),
        ..TabPane::default()
    };
    assert_eq!(
        pane.label_with_titles(Some("/Users/fredrir"), "archie", &titles),
        "Wassup"
    );
}

#[test]
fn set_directory_title_merges_with_lua_config_and_enforces_per_path_ownership() {
    let mut model = Model::default();
    model
        .apply_config(BTreeMap::from([(
            "directory_titles".into(),
            json!({"~/hello": "Wassup"}),
        )]))
        .unwrap();

    assert!(model.is_directory_title_owned("~/hello"));
    assert!(model.is_directory_title_owned("~/hello/"));
    assert!(!model.is_directory_title_owned("darkie:~/hello"));
    assert!(!model.is_directory_title_owned("~/work"));

    assert!(
        model
            .dispatch(Intent::SetDirectoryTitle {
                path: "~/hello/".into(),
                title: "Blocked".into(),
            })
            .is_err()
    );

    let transition = model
        .dispatch(Intent::SetDirectoryTitle {
            path: "~/work/".into(),
            title: "Work".into(),
        })
        .unwrap();
    assert!(transition.durable_changed);
    assert_eq!(model.settings.directory_titles["~/hello"], "Wassup");
    assert_eq!(model.settings.directory_titles["~/work"], "Work");

    model
        .dispatch(Intent::SetDirectoryTitle {
            path: "~/work".into(),
            title: String::new(),
        })
        .unwrap();
    assert!(!model.settings.directory_titles.contains_key("~/work"));
    assert_eq!(model.settings.directory_titles["~/hello"], "Wassup");
    assert!(!model.managed_settings().contains_key("directory_titles"));
}
