import base64
import os
import select
import subprocess
import threading
import time

import pytest

fcntl = pytest.importorskip("fcntl")
pty = pytest.importorskip("pty")
termios = pytest.importorskip("termios")

pytestmark = pytest.mark.gui

QUERY = b"\x1b]52;c;?\x1b\\"


class Terminal:

    def __init__(self, binary, command, stdin):
        self.master, self.slave = pty.openpty()

        def own_terminal():
            os.setsid()
            fcntl.ioctl(self.slave, termios.TIOCSCTTY, 0)

        self.process = subprocess.Popen(
            [binary, command],
            preexec_fn=own_terminal,
            stdin=stdin,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )

    def read_until(self, wanted):
        seen = b""
        deadline = time.monotonic() + 5
        while not seen.endswith(wanted) and time.monotonic() < deadline:
            if select.select([self.master], [], [], 0.05)[0]:
                seen += os.read(self.master, 65536)
        return seen

    def answer(self, data):
        def write():
            rest = data
            while rest:
                rest = rest[os.write(self.master, rest) :]

        threading.Thread(target=write, daemon=True).start()

    def finish(self):
        try:
            out, err = self.process.communicate(timeout=5)
        finally:
            self.process.kill()
            os.close(self.slave)
            os.close(self.master)
        return self.process.returncode, out, err.decode()


def paste(binary, reply):
    terminal = Terminal(binary, "paste", subprocess.DEVNULL)
    assert terminal.read_until(QUERY) == QUERY
    terminal.answer(reply)
    return terminal.finish()


@pytest.mark.parametrize(
    ("text", "copied"),
    [("text\n", "text"), ("two\nlines\n\n", "two\nlines\n"), ("æøå 😀", "æøå 😀")],
)
def test_copy_sends_stdin_without_its_last_newline(wezterm_binaries, text, copied):
    terminal = Terminal(wezterm_binaries["dot-term"], "copy", subprocess.PIPE)
    terminal.process.stdin.write(text.encode())
    terminal.process.stdin.close()
    sent = terminal.read_until(b"\x1b\\")
    assert terminal.finish() == (0, b"", "")
    assert sent == b"\x1b]52;c;" + base64.b64encode(copied.encode()) + b"\x1b\\"


@pytest.mark.parametrize(
    ("reply", "printed"),
    [
        (b"\x1b]52;c;aGVsbG8=\x1b\\", b"hello"),
        (b"ls\x1b]52;c;aGVsbG8K\x07", b"hello\n"),
        (b"\x1b]52;c;" + base64.b64encode(b"x" * 300_000) + b"\x1b\\", b"x" * 300_000),
    ],
    ids=["st", "typeahead-bel", "large"],
)
def test_paste_prints_the_terminals_answer(wezterm_binaries, reply, printed):
    assert paste(wezterm_binaries["dot-term"], reply) == (0, printed, "")


@pytest.mark.parametrize(
    ("reply", "reason"),
    [(b"\x1b]52;c;\x1b\\", "nothing to paste"), (b"\x03", "interrupted")],
    ids=["refused", "interrupted"],
)
def test_paste_fails_without_an_answer_to_print(wezterm_binaries, reply, reason):
    status, out, err = paste(wezterm_binaries["dot-term"], reply)
    assert (status, out) == (1, b"")
    assert reason in err
