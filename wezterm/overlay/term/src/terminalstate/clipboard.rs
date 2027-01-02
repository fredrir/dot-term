use crate::{ClipboardSelection, TerminalState};
use std::io::Write;
use wezterm_escape_parser::osc::Selection;
use wezterm_escape_parser::OperatingSystemCommand;

impl ClipboardSelection {
    pub fn reply(self, text: Option<&str>) -> String {
        let selection = match self {
            Self::Clipboard => Selection::CLIPBOARD,
            Self::PrimarySelection => Selection::PRIMARY,
        };
        OperatingSystemCommand::SetSelection(selection, text.unwrap_or_default().to_owned())
            .to_string()
    }
}

impl TerminalState {
    pub(super) fn query_selection(&mut self, selection: ClipboardSelection) {
        let answered = self
            .clipboard
            .as_ref()
            .is_some_and(|clipboard| clipboard.query_contents(selection));
        if !answered {
            self.writer.write_all(selection.reply(None).as_bytes()).ok();
            self.writer.flush().ok();
        }
    }
}
