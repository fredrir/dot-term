use super::SettingsPage;
use crate::icons;
use crate::settings::SettingTarget;
use dot_term_core::{
    Model, SettingDescriptor, SettingKind, Settings, distros, hosts, keybinds, padding, settings,
};
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) const CATEGORIES: &[(&str, &str, &str)] = &[
    ("all", "All", icons::ALL),
    ("layout", "Layout", icons::LAYOUT),
    ("quick_terminal", "Quick terminal", icons::TERMINAL),
    ("search", "Search", icons::SEARCH),
    ("appearance", "Tabs", icons::TAB),
    ("spaces", "Spaces", icons::SPACE),
    ("folders", "Folders", icons::FOLDER),
    ("theme", "Colors", icons::PALETTE),
    ("motion", "Motion", icons::MOTION),
    ("behavior", "General", icons::TUNE),
    ("keybinds", "Keybinds", icons::KEYBOARD_OUTLINE),
];

/// Settings from other groups also listed under a category, with the label they take there.
const ALSO_IN: &[(&str, &str, &str)] = &[
    (
        "theme",
        "quick_terminal_border_color",
        "Quick terminal border",
    ),
    (
        "theme",
        "quick_terminal_background_color",
        "Quick terminal background",
    ),
    ("theme", "search_background_color", "Search background"),
    ("theme", "search_border_color", "Search border"),
    ("theme", "search_text_color", "Search text"),
    ("theme", "search_muted_color", "Search muted text"),
    ("theme", "search_error_color", "Search error"),
    ("theme", "search_active_match_color", "Active match"),
    ("theme", "search_match_color", "Matches"),
    ("appearance", "selected_background", "Selected background"),
    ("appearance", "hover_background", "Hover background"),
    ("appearance", "tab_foreground", "Text"),
    ("appearance", "selected_foreground", "Selected text"),
    ("appearance", "local_glyph_color", "Local glyph"),
];

#[derive(Clone, Debug)]
pub(crate) struct SettingRow {
    pub key: String,
    pub label: String,
    pub group: &'static str,
    pub kind: SettingKind,
    pub description: String,
    pub keywords: String,
}

impl SettingRow {
    fn from_descriptor(field: &'static SettingDescriptor) -> Self {
        Self {
            key: field.key.into(),
            label: field.label.into(),
            group: field.group,
            kind: field.kind.clone(),
            description: field.description.into(),
            keywords: String::new(),
        }
    }
}

pub(super) fn choice_label(choice: &str) -> String {
    let mut chars = choice.chars().map(|c| if c == '_' { ' ' } else { c });
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

pub(super) fn action(field: &SettingRow) -> Option<&str> {
    field.key.strip_prefix("shortcut.")
}

fn is_host_row(key: &str) -> bool {
    key.starts_with("host.") || key == "host_add"
}

fn is_directory_row(key: &str) -> bool {
    key.starts_with("directory.") || key == "directory_add"
}

/// The heading above each row that starts a section: groups in All, named subsections anywhere.
pub(super) fn sections(fields: &[SettingRow], all: bool) -> Vec<Option<&'static str>> {
    let section = |field: &SettingRow| match field.key.as_str() {
        key if distros::id(key).is_some() => Some("Remote glyphs"),
        key if is_host_row(key) => Some("Host glyphs"),
        key if is_directory_row(key) => Some("Directory titles"),
        _ if all => Some(
            CATEGORIES
                .iter()
                .find(|(id, ..)| *id == field.group)
                .map_or(field.group, |(_, name, _)| name),
        ),
        _ => None,
    };
    fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let name = section(field)?;
            (index == 0 || section(&fields[index - 1]) != Some(name)).then_some(name)
        })
        .collect()
}

pub(super) fn heading(sections: &[Option<&str>], index: usize) -> u16 {
    match sections[index] {
        None => 0,
        Some(_) if index == 0 => 1,
        Some(_) => 2,
    }
}

pub(super) fn visible_end(
    sections: &[Option<&str>],
    start: usize,
    height: u16,
    line: u16,
) -> usize {
    let mut remaining = height;
    let mut end = start;
    for index in start..sections.len() {
        let needed = heading(sections, index) + line;
        if needed > remaining {
            break;
        }
        remaining -= needed;
        end += 1;
    }
    end
}

pub(super) struct Changed {
    current: Value,
    defaults: Value,
}

impl Changed {
    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            current: serde_json::to_value(settings).unwrap_or_default(),
            defaults: serde_json::to_value(Settings::default()).unwrap_or_default(),
        }
    }
    pub(super) fn contains(&self, field: &SettingRow) -> bool {
        SettingTarget::of(&field.key).changed(&self.current, &self.defaults)
    }
}

fn host_rows(model: &Model) -> Vec<SettingRow> {
    let mut seen = BTreeSet::new();
    let mut names = Vec::new();
    for host in model.settings.host_glyphs.keys() {
        if seen.insert(host.to_ascii_lowercase()) {
            names.push(host.clone());
        }
    }
    let mut live = BTreeSet::new();
    for tab in model.tabs.values() {
        if hosts::lookup(&model.settings.host_glyphs, &tab.host, &tab.domain).is_none()
            && let Some(name) = hosts::target_host(&tab.host, &tab.domain)
        {
            live.insert(name);
        }
        for pane in &tab.panes {
            if hosts::lookup(&model.settings.host_glyphs, &pane.host, &tab.domain).is_none()
                && let Some(name) = hosts::target_host(&pane.host, &tab.domain)
            {
                live.insert(name);
            }
        }
    }
    for host in live {
        if seen.insert(host.to_ascii_lowercase()) {
            names.push(host);
        }
    }
    let mut rows: Vec<_> = names
        .into_iter()
        .map(|host| {
            let color = hosts::lookup(&model.settings.host_glyphs, &host, "")
                .and_then(|g| g.color.as_deref())
                .unwrap_or("");
            SettingRow {
                key: format!("host.{host}"),
                label: host.clone(),
                group: "theme",
                kind: SettingKind::HostGlyphs,
                description: "Custom icon and color for this host".into(),
                keywords: format!("host_glyphs host glyph {host} {color}"),
            }
        })
        .collect();
    rows.push(SettingRow {
        key: "host_add".into(),
        label: "Add host glyph".into(),
        group: "theme",
        kind: SettingKind::HostGlyphs,
        description: "Assign a custom icon or color to a hostname".into(),
        keywords: "host_glyphs host glyph add custom icon color".into(),
    });
    rows
}

fn directory_rows(model: &Model) -> Vec<SettingRow> {
    let mut rows: Vec<_> = model
        .settings
        .directory_titles
        .iter()
        .map(|(path, title)| SettingRow {
            key: format!("directory.{path}"),
            label: path.clone(),
            group: "appearance",
            kind: SettingKind::DirectoryTitles,
            description: "Persisted tab title for this directory".into(),
            keywords: format!("directory_titles directory title {path} {title}"),
        })
        .collect();
    rows.push(SettingRow {
        key: "directory_add".into(),
        label: "Add directory title".into(),
        group: "appearance",
        kind: SettingKind::DirectoryTitles,
        description: "Set a persisted tab title for a directory path".into(),
        keywords: "directory_titles directory title add path".into(),
    });
    rows
}

impl SettingsPage {
    pub(crate) fn fields(&self, model: &Model) -> Vec<SettingRow> {
        if let Some(chord) = &self.chord {
            return keybinds::DESCRIPTORS
                .iter()
                .filter(|field| {
                    field.key.strip_prefix("shortcut.").is_some_and(|action| {
                        keybinds::bindings(&model.settings, action).contains(chord)
                    })
                })
                .map(SettingRow::from_descriptor)
                .collect();
        }
        let query = self.query.text().trim().to_lowercase();
        let borrowed = ALSO_IN
            .iter()
            .filter(|(category, ..)| *category == self.category)
            .filter_map(|(_, key, _)| settings::descriptor(key))
            .map(SettingRow::from_descriptor);
        let mut fields: Vec<SettingRow> = Vec::new();
        for field in settings::DESCRIPTORS
            .iter()
            .filter(|field| field.key != "keybinds")
        {
            match field.key {
                "distro_colors" => {
                    fields.extend(distros::DESCRIPTORS.iter().map(SettingRow::from_descriptor));
                }
                "quick_terminal_window_padding" => {
                    fields.extend(padding::DESCRIPTORS.iter().map(SettingRow::from_descriptor));
                }
                "host_glyphs" => fields.extend(host_rows(model)),
                "directory_titles" => fields.extend(directory_rows(model)),
                _ => fields.push(SettingRow::from_descriptor(field)),
            }
        }
        fields.extend(
            keybinds::DESCRIPTORS
                .iter()
                .map(SettingRow::from_descriptor),
        );
        fields.retain(|field| {
            self.category == "all"
                || field.group == self.category
                || (self.category == "keybinds" && action(field).is_some())
        });
        fields.extend(borrowed);
        fields.retain(|field| {
            query.is_empty()
                || [
                    field.key.as_str(),
                    self.label(field),
                    field.description.as_str(),
                    field.group,
                    field.keywords.as_str(),
                ]
                .iter()
                .any(|text| text.to_lowercase().contains(&query))
        });
        // Subsections stay grouped; remote glyphs close the Colors tab.
        if self.category == "theme" {
            fields.sort_by_key(|field| {
                if distros::id(&field.key).is_some() {
                    2u8
                } else if is_host_row(&field.key) {
                    1
                } else {
                    0
                }
            });
        } else if self.category == "appearance" {
            fields.sort_by_key(|field| {
                if action(field).is_some() {
                    2u8
                } else if is_directory_row(&field.key) {
                    1
                } else {
                    0
                }
            });
        } else if self.category == "all" {
            fields.sort_by_key(|field| {
                let category = CATEGORIES
                    .iter()
                    .position(|(id, ..)| *id == field.group)
                    .unwrap_or(usize::MAX);
                let subsection = if distros::id(&field.key).is_some() {
                    2u8
                } else if is_host_row(&field.key) || is_directory_row(&field.key) {
                    1
                } else {
                    0
                };
                (category, subsection)
            });
        }
        fields
    }

    pub(crate) fn label<'a>(&self, field: &'a SettingRow) -> &'a str {
        ALSO_IN
            .iter()
            .find(|(category, key, _)| *category == self.category && *key == field.key)
            .map_or(field.label.as_str(), |(.., label)| *label)
    }
}
