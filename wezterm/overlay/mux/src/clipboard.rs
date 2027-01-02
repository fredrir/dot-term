use crate::pane::PaneId;
use crate::Mux;
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Instant;
use wezterm_term::ClipboardSelection;

pub type Reader = Arc<dyn Fn(PaneId, ClipboardSelection) -> bool + Send + Sync>;

struct Client {
    id: usize,
    reader: Reader,
    last_input: Instant,
}

struct Readers {
    local: Option<Reader>,
    clients: Vec<Client>,
    next_id: usize,
}

static READERS: Mutex<Readers> = Mutex::new(Readers {
    local: None,
    clients: Vec::new(),
    next_id: 0,
});

pub fn serve_locally(reader: Reader) {
    READERS.lock().local = Some(reader);
}

pub struct ClientReader(usize);

impl ClientReader {
    pub fn new(reader: Reader) -> Self {
        let mut readers = READERS.lock();
        let id = readers.next_id;
        readers.next_id += 1;
        readers.clients.push(Client {
            id,
            reader,
            last_input: Instant::now(),
        });
        Self(id)
    }

    pub fn had_input(&self) {
        let mut readers = READERS.lock();
        if let Some(client) = readers
            .clients
            .iter_mut()
            .find(|client| client.id == self.0)
        {
            client.last_input = Instant::now();
        }
    }
}

impl Drop for ClientReader {
    fn drop(&mut self) {
        READERS.lock().clients.retain(|client| client.id != self.0);
    }
}

pub fn query(pane_id: PaneId, selection: ClipboardSelection) -> bool {
    let reader = {
        let readers = READERS.lock();
        readers.local.clone().or_else(|| {
            let latest = readers
                .clients
                .iter()
                .max_by_key(|client| client.last_input);
            latest.map(|client| Arc::clone(&client.reader))
        })
    };
    reader.is_some_and(|reader| reader(pane_id, selection))
}

pub fn answer(pane_id: PaneId, selection: ClipboardSelection, text: Option<&str>) {
    let Some(pane) = Mux::try_get().and_then(|mux| mux.get_pane(pane_id)) else {
        return;
    };
    let reply = selection.reply(text);
    std::thread::spawn(move || {
        if let Err(err) = pane.writer().write_all(reply.as_bytes()) {
            log::warn!("clipboard reply to pane {pane_id}: {err:#}");
        }
    });
}
