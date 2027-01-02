use super::{TermWindow, TermWindowNotif};
use crate::frontend::try_front_end;
use ::window::{Clipboard, WindowOps};
use mux::pane::PaneId;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use wezterm_term::ClipboardSelection;

struct Query {
    pane_id: PaneId,
    selection: ClipboardSelection,
    answered: AtomicBool,
}

impl Query {
    fn answer(&self, text: &str) {
        if !self.answered.swap(true, Ordering::Relaxed) {
            mux::clipboard::answer(self.pane_id, self.selection, Some(text));
        }
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        if !*self.answered.get_mut() {
            mux::clipboard::answer(self.pane_id, self.selection, None);
        }
    }
}

pub(crate) fn serve() {
    mux::clipboard::serve_locally(Arc::new(|pane_id, selection| {
        promise::spawn::spawn_into_main_thread(async move {
            let query = Arc::new(Query {
                pane_id,
                selection,
                answered: AtomicBool::new(false),
            });
            let front_end = try_front_end();
            for gui in front_end
                .iter()
                .flat_map(|front_end| front_end.gui_windows())
            {
                let query = Arc::clone(&query);
                gui.window
                    .notify(TermWindowNotif::Apply(Box::new(move |term_window| {
                        term_window.answer_clipboard_query(query)
                    })));
            }
        })
        .detach();
        true
    }));
}

impl TermWindow {
    fn answer_clipboard_query(&mut self, query: Arc<Query>) {
        let typing = self
            .terminal_overlay_pane()
            .or_else(|| self.get_active_pane_no_overlay());
        let asked = typing.is_some_and(|pane| pane.pane_id() == query.pane_id);
        let (true, true, Some(window)) = (self.focused.is_some(), asked, self.window.clone())
        else {
            return;
        };
        let text = window.get_clipboard(match query.selection {
            ClipboardSelection::Clipboard => Clipboard::Clipboard,
            ClipboardSelection::PrimarySelection => Clipboard::PrimarySelection,
        });
        promise::spawn::spawn(async move {
            if let Ok(text) = text.await {
                query.answer(&text);
            }
        })
        .detach();
    }
}
