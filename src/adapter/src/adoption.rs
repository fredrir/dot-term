//! Unadopted remote panes for the tab search, asked of the mux that owns the window's layout.
use super::{Message, WindowEndpoint};
use dot_term_app::{core, ui};

/// Answers with an `adoptable` message naming `search`, so a later search drops it.
pub fn find(endpoint: WindowEndpoint, search: u64) {
    promise::spawn::spawn(async move {
        let domains = super::lua::adoptable_domains().await;
        let panes =
            match wezterm_client::domain::adoption::find_for(endpoint.mux_window_id(), domains)
                .await
            {
                Ok(panes) if panes.is_empty() => return,
                Ok(panes) => panes,
                Err(error) => return log::warn!("tabs adoptable: {error:#}"),
            };
        endpoint.send(Message::Adoptable { search, panes });
    })
    .detach();
}

pub fn entries(
    panes: Vec<codec::AdoptablePane>,
    home: Option<&str>,
    titles: &std::collections::BTreeMap<String, String>,
) -> Vec<ui::AdoptablePane> {
    panes
        .into_iter()
        .map(|found| entry(found, home, titles))
        .collect()
}

/// The owner's location labels the pane like a tab of this window.
fn entry(
    found: codec::AdoptablePane,
    home: Option<&str>,
    titles: &std::collections::BTreeMap<String, String>,
) -> ui::AdoptablePane {
    let location = found.location.unwrap_or_default();
    let place = location
        .hostname
        .split('.')
        .next()
        .filter(|host| !host.is_empty())
        .unwrap_or(&found.domain)
        .to_owned();
    let cwd = if location.cwd.is_empty() {
        found
            .entry
            .working_dir
            .map(|dir| dir.url.path().to_owned())
            .unwrap_or_default()
    } else {
        location.cwd
    };
    let tab = core::Tab {
        title: found.entry.title,
        cwd,
        home: (!location.home.is_empty()).then_some(location.home),
        repo_root: location.repo_root,
        os: location.os,
        host: location.hostname,
        domain: found.domain.clone(),
        remote: true,
        ..Default::default()
    };
    ui::AdoptablePane::new(
        found.domain,
        found.entry.pane_id as u64,
        &tab,
        home,
        titles,
        place,
    )
}

/// Shows the adopted pane's new tab in `mux_window`.
pub async fn adopt(
    endpoint: Option<WindowEndpoint>,
    mux_window: usize,
    domain: String,
    pane: u64,
) -> anyhow::Result<()> {
    let tab =
        wezterm_client::domain::adoption::adopt_into(mux_window, domain, pane as mux::pane::PaneId)
            .await?;
    if let Some(endpoint) = endpoint {
        endpoint.send(Message::ShowTab(tab as u64));
    }
    Ok(())
}
