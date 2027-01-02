use crate::client::Client;
use crate::domain::ClientDomain;
use codec::WriteToPane;
use mux::domain::DomainId;
use mux::pane::PaneId;
use wezterm_term::ClipboardSelection;

impl Client {
    pub(crate) async fn offer_clipboard(&self) {
        self.serve_clipboard().await.ok();
    }
}

pub(crate) fn query(domain_id: DomainId, remote_pane_id: PaneId, selection: ClipboardSelection) {
    promise::spawn::spawn_into_main_thread(async move {
        let inner = ClientDomain::get_client_inner_for_domain(domain_id)?;
        let asked = inner
            .remote_to_local_pane_id(remote_pane_id)
            .is_some_and(|pane_id| mux::clipboard::query(pane_id, selection));
        if !asked {
            let data = selection.reply(None).into_bytes();
            let pane_id = remote_pane_id;
            inner
                .client
                .write_to_pane(WriteToPane { pane_id, data })
                .await?;
        }
        anyhow::Ok(())
    })
    .detach();
}
