use mux::pane::PaneId;
use mux::tab::{PaneEntry, TabId};
use mux::window::WindowId;
use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};
use wezterm_term::{ClipboardSelection, TerminalSize};

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct GetMuxSession {}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct GetMuxSessionResponse {
    pub session: String,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct ReplacePane {
    pub pane_id: PaneId,
    pub command: Option<CommandBuilder>,
    pub command_dir: Option<String>,
    pub domain: config::keyassignment::SpawnTabDomain,
    pub wait_for_ready: bool,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct SpawnBesidePane {
    pub pane_id: PaneId,
    pub command: Option<CommandBuilder>,
    pub command_dir: Option<String>,
    pub size: TerminalSize,
    pub workspace: String,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct GetPaneCloseInfo {
    pub pane_id: PaneId,
}

#[derive(Deserialize, Serialize, PartialEq, Eq, Debug, Clone, Default)]
pub struct GetPaneCloseInfoResponse {
    pub prompt: bool,
    pub process: String,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct SendKeyDownIfBusy {
    pub pane_id: PaneId,
    pub event: termwiz::input::KeyEvent,
}

#[derive(Deserialize, Serialize, PartialEq, Eq, Debug, Clone, Default)]
pub struct SendKeyDownIfBusyResponse {
    pub sent: bool,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct GetPaneLocation {
    pub pane_id: Option<PaneId>,
}

#[derive(Deserialize, Serialize, PartialEq, Eq, Debug, Clone, Default)]
pub struct GetPaneLocationResponse {
    pub cwd: String,
    pub home: String,
    pub repo_root: Option<String>,
    pub os: String,
    pub hostname: String,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct ListAdoptablePanes {
    pub domain: String,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct ListAdoptablePanesResponse {
    pub panes: Vec<PaneEntry>,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct FindAdoptablePanes {
    pub domains: Vec<String>,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct FindAdoptablePanesResponse {
    pub panes: Vec<AdoptablePane>,
}

#[derive(Deserialize, Serialize, PartialEq, Debug, Clone)]
pub struct AdoptablePane {
    pub domain: String,
    pub entry: PaneEntry,
    pub location: Option<GetPaneLocationResponse>,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct AdoptPane {
    pub domain: String,
    pub remote_pane_id: PaneId,
    pub window_id: Option<WindowId>,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct AdoptPaneResponse {
    pub pane_id: PaneId,
    pub tab_id: TabId,
    pub window_id: WindowId,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct ServeClipboard {}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
pub struct GetClipboard {
    pub pane_id: PaneId,
    pub selection: ClipboardSelection,
}
