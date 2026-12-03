//! Terminal setup, restoration, and input.
//!
//! [`TerminalSession`] enters raw mode and the alternate screen through
//! Ratatui's initialization, and restores the terminal when dropped, on
//! error paths and on normal exit. Ratatui also installs a panic hook that
//! restores the terminal before the panic message is printed. Bracketed
//! paste is turned on when the terminal supports it, so pasted text arrives
//! as one event, and turned off again on drop and on panic.
//!
//! [`InputThread`] reads crossterm events on a dedicated thread, because
//! crossterm's reader blocks, and forwards them to the async event loop.

use ratatui::{DefaultTerminal, Frame};
use skeleton_tui::crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event};
use skeleton_tui::crossterm::execute;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::thread;
use std::time::Duration;
use tokio::sync::mpsc;

/// How often the input thread checks whether it should stop.
const INPUT_POLL: Duration = Duration::from_millis(100);

/// The terminal while the interface owns it.
pub struct TerminalSession {
    terminal: DefaultTerminal,
    bracketed_paste: bool,
}

impl TerminalSession {
    /// Enters raw mode and the alternate screen.
    pub fn start() -> io::Result<Self> {
        install_paste_reset_on_panic();
        let terminal = match ratatui::try_init() {
            Ok(terminal) => terminal,
            Err(error) => {
                ratatui::restore();
                return Err(error);
            }
        };
        let bracketed_paste = execute!(io::stdout(), EnableBracketedPaste).is_ok();
        Ok(Self {
            terminal,
            bracketed_paste,
        })
    }

    /// Returns the terminal size in columns and rows.
    pub fn size(&self) -> io::Result<(u16, u16)> {
        let size = self.terminal.size()?;
        Ok((size.width, size.height))
    }

    /// Draws one frame.
    pub fn draw(&mut self, render: impl FnOnce(&mut Frame<'_>)) -> io::Result<()> {
        self.terminal.draw(render).map(drop)
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if self.bracketed_paste {
            let _ = execute!(io::stdout(), DisableBracketedPaste);
        }
        ratatui::restore();
    }
}

/// Turns bracketed paste off when the program panics. Installed before
/// Ratatui's hook, which restores raw mode and the screen first and then
/// calls this one.
fn install_paste_reset_on_panic() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = execute!(io::stdout(), DisableBracketedPaste);
            previous(info);
        }));
    });
}

/// One report from the input thread.
#[derive(Debug)]
pub enum InputEvent {
    /// A terminal event.
    Event(Event),
    /// Reading terminal input failed; no more events follow.
    Failed(io::ErrorKind),
}

/// The thread that reads terminal input.
pub struct InputThread {
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl InputThread {
    /// Starts reading terminal events into `events`.
    pub fn spawn(events: mpsc::UnboundedSender<InputEvent>) -> io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name("localchat-input".to_owned())
            .spawn(move || read_input(&stopping, &events))?;
        Ok(Self {
            stop,
            handle: Some(handle),
        })
    }

    /// Stops the thread and waits for it.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_input(stop: &AtomicBool, events: &mpsc::UnboundedSender<InputEvent>) {
    while !stop.load(Ordering::Acquire) {
        let next = match event::poll(INPUT_POLL) {
            Ok(false) => continue,
            Ok(true) => event::read(),
            Err(error) => Err(error),
        };
        let report = match next {
            Ok(event) => InputEvent::Event(event),
            Err(error) => {
                let _ = events.send(InputEvent::Failed(error.kind()));
                return;
            }
        };
        if events.send(report).is_err() {
            return;
        }
    }
}
