pub(crate) mod settings_page;
pub(crate) mod sidebar;

use crate::theme::Theme;
use dot_term_core::{Tab, TabTitle};
use ratatui::style::Color;
use std::collections::BTreeMap;

pub(crate) fn spans_machines(tab: &Tab, theme: &Theme) -> bool {
    let mut glyphs = tab
        .panes
        .iter()
        .map(|pane| theme.machine_glyph(pane.remote, &pane.os, &pane.host, &tab.domain));
    glyphs
        .next()
        .is_some_and(|first| glyphs.any(|glyph| glyph != first))
}

pub(crate) fn tab_machine<'a>(tab: &'a Tab, theme: &'a Theme) -> Option<(&'a str, Option<Color>)> {
    if spans_machines(tab, theme) {
        return None;
    }
    let (remote, os, host) = tab
        .panes
        .iter()
        .find(|pane| pane.active)
        .map_or((tab.remote, tab.os.as_str(), tab.host.as_str()), |pane| {
            (pane.remote, pane.os.as_str(), pane.host.as_str())
        });
    Some(theme.machine_glyph(remote, os, host, &tab.domain))
}

pub(crate) fn tab_name(
    tab: &Tab,
    home: Option<&str>,
    source: TabTitle,
    directory_titles: &BTreeMap<String, String>,
) -> Option<String> {
    if let Some(title) = tab.custom_title() {
        return Some(title.to_owned());
    }
    let location = tab.location_with_titles(home, directory_titles);
    let process = tab
        .process
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty());
    match source {
        TabTitle::Directory => location,
        TabTitle::Process => process.map(str::to_owned).or(location),
        TabTitle::PaneTitle => Some(tab.title.clone())
            .filter(|title| !title.is_empty())
            .or(location),
        TabTitle::ProcessAndDirectory => match (process, location) {
            (Some(process), Some(location)) => Some(format!("{process} {location}")),
            (process, location) => process.map(str::to_owned).or(location),
        },
    }
}
