use crate::asciicast::Tty;
use anyhow::{anyhow, bail, Context};
use clap::Parser;
use std::io::{Read, Write};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use termwiz::escape::osc::Selection;
use termwiz::escape::parser::Parser as EscapeParser;
use termwiz::escape::{Action, ControlCode, OperatingSystemCommand};

#[cfg(unix)]
const TERMINAL: &str = "/dev/tty";
#[cfg(windows)]
const TERMINAL: &str = "CONOUT$";

const ANSWER: Duration = Duration::from_secs(10);

#[derive(Debug, Parser, Clone)]
pub struct CopyCommand {}

impl CopyCommand {
    pub fn run(&self) -> anyhow::Result<()> {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .context("stdin")?;
        let text = text.strip_suffix('\n').unwrap_or(&text).to_owned();
        let copy = OperatingSystemCommand::SetSelection(Selection::CLIPBOARD, text);
        let mut terminal = std::fs::OpenOptions::new()
            .write(true)
            .open(TERMINAL)
            .context("no terminal")?;
        terminal.write_all(copy.to_string().as_bytes())?;
        Ok(())
    }
}

#[derive(Debug, Parser, Clone)]
pub struct PasteCommand {}

impl PasteCommand {
    pub fn run(&self) -> anyhow::Result<()> {
        let text = Self::ask()?;
        if text.is_empty() {
            bail!("nothing to paste");
        }
        let mut stdout = std::io::stdout().lock();
        match stdout
            .write_all(text.as_bytes())
            .and_then(|()| stdout.flush())
        {
            Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error.into()),
            _ => Ok(()),
        }
    }

    fn ask() -> anyhow::Result<String> {
        let mut terminal = Tty::new().context("no terminal")?;
        let mut input = terminal.reader()?;
        terminal.set_raw()?;
        let query = OperatingSystemCommand::QuerySelection(Selection::CLIPBOARD);
        terminal.write_all(query.to_string().as_bytes())?;

        let (sender, received) = channel();
        std::thread::spawn(move || {
            let mut bytes = [0; 8192];
            while let Ok(count) = input.read(&mut bytes) {
                if count == 0 || sender.send(bytes[..count].to_vec()).is_err() {
                    break;
                }
            }
        });

        let deadline = Instant::now() + ANSWER;
        let mut parser = EscapeParser::new();
        loop {
            let bytes = received
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| anyhow!("terminal did not answer"))?;
            let mut answer = None;
            parser.parse(&bytes, |action| match action {
                Action::OperatingSystemCommand(osc) => match *osc {
                    OperatingSystemCommand::SetSelection(_, text) => answer = Some(Ok(text)),
                    OperatingSystemCommand::ClearSelection(_) => answer = Some(Ok(String::new())),
                    _ => {}
                },
                Action::Control(ControlCode::EndOfText) => {
                    answer = Some(Err(anyhow!("interrupted")))
                }
                _ => {}
            });
            if let Some(answer) = answer {
                return answer;
            }
        }
    }
}
