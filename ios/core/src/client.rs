use std::collections::{HashMap, HashSet};
use std::io::{Cursor, ErrorKind};
use std::ops::Range;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use codec::{
    CODEC_VERSION, DecodedPdu, GetCodecVersion, GetLines, GetPaneRenderChanges, InputSerial,
    ListPanes, ListPanesResponse, Pdu, Resize, SendKeyDown, SendMouseEvent, SendPaste,
    ServeClipboard, SetClientId, SpawnV2, WriteToPane,
};
use config::keyassignment::SpawnTabDomain;
use mux::DEFAULT_WORKSPACE;
use mux::client::ClientId;
use mux::tab::PaneNode;
use termwiz::input::{KeyCode, KeyEvent, Modifiers as KeyModifiers};
use wezterm_term::input::{MouseButton, MouseEvent, MouseEventKind};
use wezterm_term::{Alert, ClipboardSelection, StableRowIndex, TerminalSize};

use crate::screen::{Position, Screen, Selection, Snapshot};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MuxError {
    #[error("{reason}")]
    Protocol { reason: String },
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PaneSummary {
    pub pane_id: u64,
    pub tab_id: u64,
    pub window_id: u64,
    pub workspace: String,
    pub tab_title: String,
    pub title: String,
    pub directory: Option<String>,
    pub tty: Option<String>,
    pub columns: u32,
    pub rows: u32,
    pub is_active: bool,
    pub panes_in_tab: u32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum MuxEvent {
    Ready { version: String },
    Incompatible { server: u64, app: u64 },
    Panes { panes: Vec<PaneSummary> },
    PanesChanged,
    PaneUpdated { pane_id: u64 },
    PaneClosed { pane_id: u64 },
    TabOpened { pane_id: u64 },
    OpenTabFailed { reason: String },
    Bell { pane_id: u64 },
    Clipboard { text: String },
    ClipboardQuery { pane_id: u64, primary: bool },
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Key {
    Character { value: String },
    Function { number: u8 },
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, uniffi::Record)]
pub struct Modifiers {
    pub control: bool,
    pub option: bool,
    pub shift: bool,
}

struct LineRequest {
    pane_id: usize,
    ranges: Vec<Range<StableRowIndex>>,
}

#[derive(Default)]
struct State {
    device: String,
    inbound: Vec<u8>,
    outbound: Vec<u8>,
    serial: u64,
    line_requests: HashMap<u64, LineRequest>,
    tab_requests: HashSet<u64>,
    screens: HashMap<usize, Screen>,
}

#[derive(uniffi::Object)]
pub struct MuxClient {
    state: Mutex<State>,
}

fn protocol(error: impl std::fmt::Display) -> MuxError {
    MuxError::Protocol {
        reason: format!("{error:#}"),
    }
}

fn decode_next(buffer: &mut Vec<u8>) -> Result<Option<DecodedPdu>, MuxError> {
    let mut cursor = Cursor::new(buffer.as_slice());
    match Pdu::decode(&mut cursor) {
        Ok(decoded) => {
            let consumed = cursor.position() as usize;
            buffer.drain(..consumed);
            Ok(Some(decoded))
        }
        Err(error) => match error.root_cause().downcast_ref::<std::io::Error>() {
            Some(cause) if cause.kind() == ErrorKind::UnexpectedEof => Ok(None),
            _ => Err(protocol(error)),
        },
    }
}

fn flatten(node: PaneNode, tab_title: &str, panes: &mut Vec<PaneSummary>) {
    match node {
        PaneNode::Empty => {}
        PaneNode::Split { left, right, .. } => {
            flatten(*left, tab_title, panes);
            flatten(*right, tab_title, panes);
        }
        PaneNode::Leaf(entry) => panes.push(PaneSummary {
            pane_id: entry.pane_id as u64,
            tab_id: entry.tab_id as u64,
            window_id: entry.window_id as u64,
            workspace: entry.workspace,
            tab_title: tab_title.to_string(),
            title: entry.title,
            directory: entry.working_dir.map(|dir| dir.url.to_string()),
            tty: entry.tty_name,
            columns: entry.size.cols as u32,
            rows: entry.size.rows as u32,
            is_active: entry.is_active_pane,
            panes_in_tab: 0,
        }),
    }
}

fn summaries(response: ListPanesResponse) -> Vec<PaneSummary> {
    let mut all = Vec::new();
    for (index, root) in response.tabs.into_iter().enumerate() {
        let title = response.tab_titles.get(index).map_or("", String::as_str);
        let mut panes = Vec::new();
        flatten(root, title, &mut panes);
        let count = panes.len() as u32;
        all.extend(panes.into_iter().map(|pane| PaneSummary {
            panes_in_tab: count,
            ..pane
        }));
    }
    all
}

impl State {
    fn send(&mut self, pdu: Pdu) -> Result<u64, MuxError> {
        self.serial += 1;
        pdu.encode(&mut self.outbound, self.serial)
            .map_err(protocol)?;
        Ok(self.serial)
    }

    fn identify(&mut self) -> Result<(), MuxError> {
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        self.send(Pdu::SetClientId(SetClientId {
            client_id: ClientId {
                hostname: self.device.clone(),
                username: "dot-term".into(),
                pid: std::process::id(),
                epoch,
                id: 0,
                ssh_auth_sock: None,
            },
            is_proxy: false,
        }))?;
        self.send(Pdu::ServeClipboard(ServeClipboard {}))?;
        self.send(Pdu::ListPanes(ListPanes {}))?;
        Ok(())
    }

    fn handle(&mut self, serial: u64, pdu: Pdu) -> Result<Option<MuxEvent>, MuxError> {
        Ok(match pdu {
            Pdu::GetCodecVersionResponse(info) if info.codec_vers == CODEC_VERSION => {
                self.identify()?;
                Some(MuxEvent::Ready {
                    version: info.version_string,
                })
            }
            Pdu::GetCodecVersionResponse(info) => Some(MuxEvent::Incompatible {
                server: info.codec_vers as u64,
                app: CODEC_VERSION as u64,
            }),
            Pdu::ListPanesResponse(response) => {
                let panes = summaries(response);
                self.screens
                    .retain(|id, _| panes.iter().any(|pane| pane.pane_id == *id as u64));
                Some(MuxEvent::Panes { panes })
            }
            Pdu::GetPaneRenderChangesResponse(delta) => {
                let pane_id = delta.pane_id;
                self.screens.entry(pane_id).or_default().apply(delta);
                Some(MuxEvent::PaneUpdated {
                    pane_id: pane_id as u64,
                })
            }
            Pdu::GetLinesResponse(response) => {
                self.line_requests.remove(&serial);
                let screen = self.screens.entry(response.pane_id).or_default();
                screen.insert(response.lines.extract_data().0);
                Some(MuxEvent::PaneUpdated {
                    pane_id: response.pane_id as u64,
                })
            }
            Pdu::SetPalette(change) => {
                let screen = self.screens.entry(change.pane_id).or_default();
                screen.set_palette(change.palette);
                Some(MuxEvent::PaneUpdated {
                    pane_id: change.pane_id as u64,
                })
            }
            Pdu::LivenessResponse(liveness) if !liveness.is_alive => Some(MuxEvent::PaneClosed {
                pane_id: liveness.pane_id as u64,
            }),
            Pdu::PaneRemoved(removed) => {
                self.screens.remove(&removed.pane_id);
                Some(MuxEvent::PaneClosed {
                    pane_id: removed.pane_id as u64,
                })
            }
            Pdu::SpawnResponse(spawned) => {
                self.tab_requests.remove(&serial);
                Some(MuxEvent::TabOpened {
                    pane_id: spawned.pane_id as u64,
                })
            }
            Pdu::NotifyAlert(notice) => match notice.alert {
                Alert::Bell => Some(MuxEvent::Bell {
                    pane_id: notice.pane_id as u64,
                }),
                Alert::TabTitleChanged(_)
                | Alert::WindowTitleChanged(_)
                | Alert::CurrentWorkingDirectoryChanged => Some(MuxEvent::PanesChanged),
                _ => None,
            },
            Pdu::TabResized(_)
            | Pdu::TabAddedToWindow(_)
            | Pdu::TabTitleChanged(_)
            | Pdu::WindowTitleChanged(_)
            | Pdu::WindowWorkspaceChanged(_) => Some(MuxEvent::PanesChanged),
            Pdu::SetClipboard(clipboard) => {
                clipboard.clipboard.map(|text| MuxEvent::Clipboard { text })
            }
            Pdu::GetClipboard(query) => Some(MuxEvent::ClipboardQuery {
                pane_id: query.pane_id as u64,
                primary: query.selection == ClipboardSelection::PrimarySelection,
            }),
            Pdu::ErrorResponse(error) if self.tab_requests.remove(&serial) => {
                Some(MuxEvent::OpenTabFailed {
                    reason: error.reason,
                })
            }
            Pdu::ErrorResponse(error) => {
                if let Some(request) = self.line_requests.remove(&serial)
                    && let Some(screen) = self.screens.get_mut(&request.pane_id)
                {
                    for range in request.ranges {
                        screen.forget_request(range);
                    }
                }
                Some(MuxEvent::Failed {
                    reason: error.reason,
                })
            }
            _ => None,
        })
    }
}

impl MuxClient {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MuxClient {
    #[uniffi::constructor]
    pub fn new(device: String) -> Self {
        Self {
            state: Mutex::new(State {
                device,
                ..State::default()
            }),
        }
    }

    pub fn start(&self) -> Result<(), MuxError> {
        self.state()
            .send(Pdu::GetCodecVersion(GetCodecVersion {}))
            .map(drop)
    }

    pub fn take_outbound(&self) -> Vec<u8> {
        std::mem::take(&mut self.state().outbound)
    }

    pub fn receive(&self, bytes: Vec<u8>) -> Result<Vec<MuxEvent>, MuxError> {
        let mut state = self.state();
        state.inbound.extend(bytes);
        let mut events = Vec::new();
        loop {
            let Some(decoded) = decode_next(&mut state.inbound)? else {
                return Ok(events);
            };
            if let Some(event) = state.handle(decoded.serial, decoded.pdu)?
                && events.last() != Some(&event)
            {
                events.push(event);
            }
        }
    }

    pub fn list_panes(&self) -> Result<(), MuxError> {
        self.state().send(Pdu::ListPanes(ListPanes {})).map(drop)
    }

    pub fn open_tab(&self, window_id: Option<u64>) -> Result<(), MuxError> {
        let mut state = self.state();
        let serial = state.send(Pdu::SpawnV2(SpawnV2 {
            domain: SpawnTabDomain::DefaultDomain,
            window_id: window_id.map(|id| id as usize),
            command: None,
            command_dir: None,
            size: TerminalSize::default(),
            workspace: DEFAULT_WORKSPACE.into(),
        }))?;
        state.tab_requests.insert(serial);
        Ok(())
    }

    pub fn refresh(&self, pane_id: u64) -> Result<(), MuxError> {
        self.state()
            .send(Pdu::GetPaneRenderChanges(GetPaneRenderChanges {
                pane_id: pane_id as usize,
            }))
            .map(drop)
    }

    pub fn set_width(&self, pane_id: u64, width: Option<u32>) {
        let mut state = self.state();
        let screen = state.screens.entry(pane_id as usize).or_default();
        screen.set_width(width.map(|width| width.max(1) as usize));
    }

    pub fn snapshot(
        &self,
        pane_id: u64,
        first_row: u64,
        count: u32,
    ) -> Result<Option<Snapshot>, MuxError> {
        let mut state = self.state();
        let pane_id = pane_id as usize;
        let Some(screen) = state.screens.get_mut(&pane_id) else {
            return Ok(None);
        };
        let snapshot = screen.snapshot(first_row, count);
        let ranges = screen.request_missing(first_row, count);
        if !ranges.is_empty() {
            let serial = state.send(Pdu::GetLines(GetLines {
                pane_id,
                lines: ranges.clone(),
            }))?;
            state
                .line_requests
                .insert(serial, LineRequest { pane_id, ranges });
        }
        Ok(Some(snapshot))
    }

    pub fn row_of(&self, pane_id: u64, position: Position) -> u64 {
        self.state()
            .screens
            .get(&(pane_id as usize))
            .map_or(0, |screen| screen.row_of(position))
    }

    pub fn word_at(&self, pane_id: u64, position: Position) -> Option<Selection> {
        self.state()
            .screens
            .get(&(pane_id as usize))?
            .word_at(position)
    }

    pub fn text(&self, pane_id: u64, from: Position, to: Position) -> String {
        self.state()
            .screens
            .get(&(pane_id as usize))
            .map_or_else(String::new, |screen| screen.text(from, to))
    }

    pub fn preview(&self, pane_id: u64) -> Option<String> {
        self.state().screens.get(&(pane_id as usize))?.preview()
    }

    pub fn write(&self, pane_id: u64, text: String) -> Result<(), MuxError> {
        self.state()
            .send(Pdu::WriteToPane(WriteToPane {
                pane_id: pane_id as usize,
                data: text.into_bytes(),
            }))
            .map(drop)
    }

    pub fn answer_clipboard(
        &self,
        pane_id: u64,
        primary: bool,
        text: Option<String>,
    ) -> Result<(), MuxError> {
        let selection = if primary {
            ClipboardSelection::PrimarySelection
        } else {
            ClipboardSelection::Clipboard
        };
        self.write(pane_id, selection.reply(text.as_deref()))
    }

    pub fn paste(&self, pane_id: u64, text: String) -> Result<(), MuxError> {
        self.state()
            .send(Pdu::SendPaste(SendPaste {
                pane_id: pane_id as usize,
                data: text,
            }))
            .map(drop)
    }

    pub fn press(&self, pane_id: u64, key: Key, modifiers: Modifiers) -> Result<(), MuxError> {
        let key = match key {
            Key::Character { value } => match value.chars().next() {
                Some(character) => KeyCode::Char(character),
                None => return Ok(()),
            },
            Key::Function { number } => KeyCode::Function(number),
            Key::Enter => KeyCode::Enter,
            Key::Tab => KeyCode::Tab,
            Key::Escape => KeyCode::Escape,
            Key::Backspace => KeyCode::Backspace,
            Key::Delete => KeyCode::Delete,
            Key::Up => KeyCode::UpArrow,
            Key::Down => KeyCode::DownArrow,
            Key::Left => KeyCode::LeftArrow,
            Key::Right => KeyCode::RightArrow,
            Key::Home => KeyCode::Home,
            Key::End => KeyCode::End,
            Key::PageUp => KeyCode::PageUp,
            Key::PageDown => KeyCode::PageDown,
        };
        let mut held = KeyModifiers::NONE;
        held.set(KeyModifiers::CTRL, modifiers.control);
        held.set(KeyModifiers::ALT, modifiers.option);
        held.set(KeyModifiers::SHIFT, modifiers.shift);
        self.state()
            .send(Pdu::SendKeyDown(SendKeyDown {
                pane_id: pane_id as usize,
                event: KeyEvent {
                    key,
                    modifiers: held,
                },
                input_serial: InputSerial::now(),
            }))
            .map(drop)
    }

    pub fn scroll(&self, pane_id: u64, lines: i32) -> Result<(), MuxError> {
        let amount = lines.unsigned_abs() as usize;
        let button = match lines {
            0 => return Ok(()),
            1.. => MouseButton::WheelUp(amount),
            _ => MouseButton::WheelDown(amount),
        };
        self.state()
            .send(Pdu::SendMouseEvent(SendMouseEvent {
                pane_id: pane_id as usize,
                event: MouseEvent {
                    kind: MouseEventKind::Press,
                    x: 0,
                    y: 0,
                    x_pixel_offset: 0,
                    y_pixel_offset: 0,
                    button,
                    modifiers: KeyModifiers::NONE,
                },
            }))
            .map(drop)
    }

    pub fn resize(
        &self,
        tab_id: u64,
        pane_id: u64,
        columns: u32,
        rows: u32,
    ) -> Result<(), MuxError> {
        self.state()
            .send(Pdu::Resize(Resize {
                containing_tab_id: tab_id as usize,
                pane_id: pane_id as usize,
                size: TerminalSize {
                    rows: rows as usize,
                    cols: columns as usize,
                    ..TerminalSize::default()
                },
            }))
            .map(drop)
    }
}

#[cfg(test)]
#[path = "../tests/client.rs"]
mod tests;
