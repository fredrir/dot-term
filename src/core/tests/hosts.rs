use crate::{HostGlyph, Intent, Model, Settings, hosts};
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn host_glyphs_accept_icon_color_or_both_and_reject_invalid_values() {
    let mut settings = Settings::default();
    settings
        .set(
            "host_glyphs",
            json!({
                "darkie": {"icon": "󰣇", "color": "#89b4fa"},
                "archie": {"color": "#a6e3a1"},
                "macie": {"icon": ""},
                "empty": {},
            }),
        )
        .unwrap();
    assert_eq!(
        settings.host_glyphs["darkie"],
        HostGlyph {
            icon: Some("󰣇".into()),
            color: Some("#89b4fa".into()),
        }
    );
    assert_eq!(
        settings.host_glyphs["archie"],
        HostGlyph {
            icon: None,
            color: Some("#a6e3a1".into()),
        }
    );
    assert_eq!(
        settings.host_glyphs["macie"],
        HostGlyph {
            icon: Some("".into()),
            color: None,
        }
    );

    for invalid in [
        json!({"": {"color": "#ffffff"}}),
        json!({"bad host": {"color": "#ffffff"}}),
        json!({"darkie": {"color": "blue"}}),
        json!({"darkie": {"icon": ""}}),
        json!({"darkie": {"icon": "   "}}),
        json!({"darkie": {"icon": "a\nb"}}),
        json!({"darkie": {"icon": "12345678901234567"}}),
        json!({"darkie": {"unknown": "x"}}),
        json!({"darkie": {"color": "#111111"}, "Darkie": {"color": "#222222"}}),
        json!(["darkie"]),
    ] {
        let mut s = Settings::default();
        assert!(
            s.set("host_glyphs", invalid.clone()).is_err(),
            "accepted {invalid}"
        );
    }
}

#[test]
fn host_lookup_matches_exact_short_name_and_domain_fallback_only_when_host_empty() {
    let entries = BTreeMap::from([
        (
            "darkie".to_owned(),
            HostGlyph {
                icon: Some("D".into()),
                color: Some("#89b4fa".into()),
            },
        ),
        (
            "darkie.prod.example".to_owned(),
            HostGlyph {
                icon: Some("P".into()),
                color: Some("#f38ba8".into()),
            },
        ),
        (
            "archie".to_owned(),
            HostGlyph {
                icon: Some("A".into()),
                color: Some("#e86464".into()),
            },
        ),
    ]);

    // Case-insensitive exact and short-name matching, plus :port stripping.
    assert_eq!(
        hosts::lookup(&entries, "Darkie", "local")
            .unwrap()
            .icon
            .as_deref(),
        Some("D")
    );
    assert_eq!(
        hosts::lookup(&entries, "darkie.tailnet.ts.net", "archie")
            .unwrap()
            .icon
            .as_deref(),
        Some("D")
    );
    assert_eq!(
        hosts::lookup(&entries, "darkie:22", "")
            .unwrap()
            .icon
            .as_deref(),
        Some("D")
    );
    // Exact FQDN beats short name.
    assert_eq!(
        hosts::lookup(&entries, "darkie.prod.example", "")
            .unwrap()
            .icon
            .as_deref(),
        Some("P")
    );
    // Relayed pane on another host through archie's domain does NOT inherit archie's glyph.
    assert_eq!(hosts::lookup(&entries, "other-box", "archie"), None);
    // When host is unknown (stock server), fall back to domain (stripping SSHMUX:/SSH:).
    assert_eq!(
        hosts::lookup(&entries, "", "SSHMUX:darkie")
            .unwrap()
            .icon
            .as_deref(),
        Some("D")
    );
    assert_eq!(
        hosts::lookup(&entries, "", "archie")
            .unwrap()
            .icon
            .as_deref(),
        Some("A")
    );
}

#[test]
fn set_host_glyph_merges_with_lua_config_and_enforces_per_host_ownership() {
    let mut model = Model::default();
    model
        .apply_config(BTreeMap::from([(
            "host_glyphs".into(),
            json!({"darkie": {"icon": "󰚀", "color": "#89b4fa"}}),
        )]))
        .unwrap();

    assert!(model.is_host_glyph_owned("darkie"));
    assert!(model.is_host_glyph_owned("Darkie"));
    assert!(!model.is_host_glyph_owned("archie"));

    // Lua-owned host cannot be overwritten from UI.
    assert!(
        model
            .dispatch(Intent::SetHostGlyph {
                host: "Darkie".into(),
                icon: Some("X".into()),
                color: None,
            })
            .is_err()
    );

    // Other hosts remain editable and coexist with Lua-owned hosts.
    let transition = model
        .dispatch(Intent::SetHostGlyph {
            host: "archie".into(),
            icon: Some("󰣇".into()),
            color: Some("#a6e3a1".into()),
        })
        .unwrap();
    assert!(transition.durable_changed);
    assert_eq!(model.settings.host_glyphs.len(), 2);
    assert_eq!(
        model.settings.host_glyphs["darkie"].color.as_deref(),
        Some("#89b4fa")
    );
    assert_eq!(
        model.settings.host_glyphs["archie"].color.as_deref(),
        Some("#a6e3a1")
    );

    // Clearing removes only the managed host and cleans up the managed map when empty.
    model
        .dispatch(Intent::SetHostGlyph {
            host: "archie".into(),
            icon: None,
            color: None,
        })
        .unwrap();
    assert!(!model.settings.host_glyphs.contains_key("archie"));
    assert!(model.settings.host_glyphs.contains_key("darkie"));
    assert!(!model.managed_settings().contains_key("host_glyphs"));
}
