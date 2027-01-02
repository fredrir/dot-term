use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use wezterm_term::{Clipboard, ClipboardSelection};

fn client() -> (mux::clipboard::ClientReader, Arc<Mutex<Vec<Pdu>>>) {
    let pushed = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&pushed);
    let sender = PduSender::new(move |message| {
        assert_eq!(message.serial, 0);
        captured.lock().unwrap().push(message.pdu);
        Ok(())
    });
    (clipboard_reader(sender), pushed)
}

fn take(pushed: &Mutex<Vec<Pdu>>) -> Vec<Pdu> {
    std::mem::take(&mut pushed.lock().unwrap())
}

#[test]
fn a_clipboard_query_is_pushed_only_to_the_client_typed_at_last() {
    let selection = ClipboardSelection::PrimarySelection;
    let ask = || mux::clipboard::query(7, selection);
    let pushed = || {
        vec![Pdu::GetClipboard(GetClipboard {
            pane_id: 7,
            selection,
        })]
    };
    assert!(!ask());

    let (first, first_pushed) = client();
    let (second, second_pushed) = client();
    assert!(ask());
    assert_eq!(take(&second_pushed), pushed());

    std::thread::sleep(Duration::from_millis(2));
    first.had_input();
    assert!(ask());
    assert_eq!(take(&first_pushed), pushed());

    drop(first);
    assert!(ask());
    assert_eq!(take(&second_pushed), pushed());
    assert!(take(&first_pushed).is_empty());

    drop(second);
    assert!(!ask());
}

#[derive(Clone, Default)]
struct Input(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Input {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Input {
    /// The terminal writes from its own thread.
    fn expect(&self, expected: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.0.lock().unwrap().as_slice() != expected.as_bytes() {
            let received = String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned();
            assert!(Instant::now() < deadline, "received {:?}", received);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.0.lock().unwrap().clear();
    }
}

struct Reader(AtomicBool);

impl Clipboard for Reader {
    fn set_contents(&self, _: ClipboardSelection, _: Option<String>) -> anyhow::Result<()> {
        Ok(())
    }

    fn query_contents(&self, selection: ClipboardSelection) -> bool {
        assert_eq!(selection, ClipboardSelection::Clipboard);
        self.0.store(true, Ordering::Relaxed);
        true
    }
}

#[test]
fn a_terminal_refuses_a_clipboard_query_that_no_reader_answers() {
    let input = Input::default();
    let mut terminal = wezterm_term::Terminal::new(
        wezterm_term::TerminalSize::default(),
        Arc::new(config::TermConfig::new()),
        "test",
        "test",
        Box::new(input.clone()),
    );
    terminal.advance_bytes(b"\x1b]52;c;?\x07");
    input.expect("\x1b]52;c;\x1b\\");
    terminal.advance_bytes(b"\x1b]52;p;?\x1b\\");
    input.expect("\x1b]52;p;\x1b\\");

    let reader = Arc::new(Reader(AtomicBool::new(false)));
    let clipboard: Arc<dyn Clipboard> = reader.clone();
    terminal.set_clipboard(&clipboard);
    // The reader answers on the pane's input, so the terminal itself stays silent.
    terminal.advance_bytes(b"\x1b]52;c;?\x1b\\\x1b[>c");
    input.expect("\x1b[>1;277;0c");
    assert!(reader.0.load(Ordering::Relaxed));

    assert_eq!(
        ClipboardSelection::Clipboard.reply(Some("text")),
        "\x1b]52;c;dGV4dA==\x1b\\"
    );
}
