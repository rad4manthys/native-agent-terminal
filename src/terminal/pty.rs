//! PTY setup and the alacritty_terminal I/O event loop.
//!
//! This wires up: `$SHELL` running behind a real pseudoterminal, an
//! `alacritty_terminal::term::Term` that parses the shell's output into a
//! grid of cells, and a background OS thread (owned internally by
//! `alacritty_terminal::event_loop::EventLoop`) that shuttles bytes between
//! the PTY file descriptor and the `Term`.
//!
//! Terminal size is fixed for this prototype (see `NUM_COLS`/`NUM_LINES`) —
//! no dynamic resize on window resize yet.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use alacritty_terminal::{
    event::{Event as AlacEvent, EventListener, WindowSize},
    event_loop::{EventLoop, Notifier},
    grid::Dimensions,
    sync::FairMutex,
    term::{Config, Term},
    tty,
};
use futures::channel::mpsc::UnboundedSender;

/// Fixed terminal grid size for this prototype.
pub const NUM_COLS: usize = 80;
pub const NUM_LINES: usize = 24;

// Cell pixel metrics reported to the PTY (some programs use these for
// wrapping heuristics via ioctl TIOCGWINSZ). Not tied to actual on-screen
// glyph metrics yet, since we don't support resizing.
const CELL_WIDTH_PX: u16 = 8;
const CELL_HEIGHT_PX: u16 = 16;

/// Implements `alacritty_terminal::grid::Dimensions` for our fixed-size grid.
#[derive(Clone, Copy)]
pub struct FixedSize {
    pub num_lines: usize,
    pub num_cols: usize,
}

impl Dimensions for FixedSize {
    fn total_lines(&self) -> usize {
        self.num_lines
    }

    fn screen_lines(&self) -> usize {
        self.num_lines
    }

    fn columns(&self) -> usize {
        self.num_cols
    }
}

pub const TERM_SIZE: FixedSize = FixedSize {
    num_lines: NUM_LINES,
    num_cols: NUM_COLS,
};

/// Forwards `alacritty_terminal` events to a channel the GPUI side polls
/// asynchronously (see `view.rs`). This runs on alacritty's I/O thread, so
/// it must stay cheap and non-blocking.
#[derive(Clone)]
pub struct EventProxy(pub UnboundedSender<AlacEvent>);

impl EventListener for EventProxy {
    fn send_event(&self, event: AlacEvent) {
        // The receiver may be gone if the view was dropped; ignore.
        let _ = self.0.unbounded_send(event);
    }
}

pub type TermHandle = Arc<FairMutex<Term<EventProxy>>>;

pub struct PtySession {
    pub term: TermHandle,
    pub notifier: Notifier,
}

/// Spawns `$SHELL` behind a PTY and wires up alacritty's I/O event loop.
///
/// `events_tx` receives `alacritty_terminal::event::Event`s — most
/// importantly `Event::Wakeup`, sent whenever new PTY output has been
/// parsed into the grid and a redraw is warranted.
pub fn spawn_shell(events_tx: UnboundedSender<AlacEvent>) -> io::Result<PtySession> {
    let window_size = WindowSize {
        num_lines: NUM_LINES as u16,
        num_cols: NUM_COLS as u16,
        cell_width: CELL_WIDTH_PX,
        cell_height: CELL_HEIGHT_PX,
    };

    let pty_options = tty::Options {
        shell: None, // None => use the user's default shell ($SHELL).
        working_directory: None,
        drain_on_exit: true,
        env: HashMap::new(),
        #[cfg(not(windows))]
        child_signal_mask: None,
        #[cfg(windows)]
        escape_args: true,
    };

    let pty = tty::new(&pty_options, window_size, 0)?;

    let event_proxy = EventProxy(events_tx);
    let term = Term::new(Config::default(), &TERM_SIZE, event_proxy.clone());
    let term: TermHandle = Arc::new(FairMutex::new(term));

    let event_loop = EventLoop::new(term.clone(), event_proxy, pty, true, false)?;
    let pty_tx = event_loop.channel();
    // The I/O thread is detached on purpose: it's a native OS thread, so
    // dropping the `JoinHandle` doesn't stop it. It runs until the PTY is
    // closed (shell exits) or a `Msg::Shutdown` is sent through the
    // notifier.
    let _io_thread = event_loop.spawn();

    Ok(PtySession {
        term,
        notifier: Notifier(pty_tx),
    })
}

/// Translates a GPUI keystroke into the bytes the shell expects on stdin.
///
/// `key` is GPUI's `Keystroke::key` (e.g. "a", "enter", "left"). `key_char`
/// is `Keystroke::key_char` — the literal text that would be typed, already
/// case-adjusted for shift, and `None` for control characters. `control`
/// and `alt` come straight from `Keystroke::modifiers`.
pub fn keystroke_to_bytes(
    key: &str,
    key_char: Option<&str>,
    control: bool,
    alt: bool,
) -> Option<Vec<u8>> {
    // Ctrl+<letter> -> C0 control code (C-a = 0x01 .. C-z = 0x1a). GPUI
    // already reports `key` as the plain lowercase letter for ctrl
    // combinations (and blanks `key_char` for them), so we compute the
    // control byte ourselves here.
    if control {
        if key.len() == 1 {
            let ch = key.chars().next().unwrap();
            if ch.is_ascii_alphabetic() {
                let code = (ch.to_ascii_uppercase() as u8) - b'A' + 1;
                return Some(vec![code]);
            }
        }
        match key {
            "[" => return Some(vec![0x1b]),
            "]" => return Some(vec![0x1d]),
            "\\" => return Some(vec![0x1c]),
            "^" => return Some(vec![0x1e]),
            "_" => return Some(vec![0x1f]),
            _ => {}
        }
    }

    // Named / non-printable keys -> their ANSI escape sequences.
    let named: Option<&[u8]> = match key {
        "enter" => Some(b"\r"),
        "backspace" => Some(b"\x7f"),
        "tab" => Some(b"\t"),
        "escape" => Some(b"\x1b"),
        "space" => Some(b" "),
        "up" => Some(b"\x1b[A"),
        "down" => Some(b"\x1b[B"),
        "right" => Some(b"\x1b[C"),
        "left" => Some(b"\x1b[D"),
        "home" => Some(b"\x1b[H"),
        "end" => Some(b"\x1b[F"),
        "pageup" => Some(b"\x1b[5~"),
        "pagedown" => Some(b"\x1b[6~"),
        "delete" => Some(b"\x1b[3~"),
        "insert" => Some(b"\x1b[2~"),
        _ => None,
    };
    if let Some(bytes) = named {
        return Some(bytes.to_vec());
    }

    // Alt+<char> -> ESC-prefixed char (common terminal "meta" convention).
    if alt {
        if let Some(kc) = key_char.filter(|s| !s.is_empty()) {
            let mut out = vec![0x1b];
            out.extend_from_slice(kc.as_bytes());
            return Some(out);
        }
    }

    // Plain printable character.
    if let Some(kc) = key_char.filter(|s| !s.is_empty()) {
        return Some(kc.as_bytes().to_vec());
    }

    None
}
