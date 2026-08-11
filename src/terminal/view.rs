//! The GPUI element that renders the terminal grid and captures keyboard
//! input.

use alacritty_terminal::{
    event::{Event as AlacEvent, Notify},
    term::cell::Flags,
    vte::ansi::{Color as AnsiColor, CursorShape as AlacCursorShape},
};
use futures::{channel::mpsc, StreamExt};
use gpui::{
    div, prelude::*, px, rgb, App, Context, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    Render, Window,
};

use super::colors;
use super::pty::{self, PtySession, NUM_COLS, NUM_LINES};

/// Preferred monospace font. Confirmed present on this system (Nerd Font
/// build of JetBrains Mono); GPUI falls back to a generic monospace family
/// if it isn't found.
const FONT_FAMILY: &str = "JetBrainsMono Nerd Font Mono";

/// A raw grid cell, decoupled from the `Term` lock's lifetime so we can
/// build the UI tree after releasing it.
struct RawCell {
    c: char,
    fg: AnsiColor,
    bg: AnsiColor,
    flags: Flags,
}

/// A contiguous run of cells in a row sharing the same rendering
/// attributes — this is what actually becomes a `div` in the tree, so
/// merging adjacent cells here is what keeps rendering fast (one span per
/// color run instead of one element per character).
struct Span {
    text: String,
    fg: u32,
    bg: Option<u32>,
    bold: bool,
}

pub struct TerminalView {
    session: PtySession,
    focus_handle: FocusHandle,
}

impl TerminalView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (tx, mut rx) = mpsc::unbounded::<AlacEvent>();
        let session = pty::spawn_shell(tx).expect("failed to spawn $SHELL in a PTY");

        // Bridges alacritty's I/O thread (which calls `EventListener::send_event`
        // synchronously, off the GPUI executor) to GPUI's async world: the
        // proxy just pushes into an unbounded channel, and this task wakes
        // up whenever there's something to read, then asks GPUI to redraw.
        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.next().await {
                match event {
                    AlacEvent::Wakeup => {
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break; // View was dropped (window closed).
                        }
                    }
                    AlacEvent::Exit | AlacEvent::ChildExit(_) => break,
                    _ => {}
                }
            }
        })
        .detach();

        Self {
            session,
            focus_handle: cx.focus_handle(),
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if let Some(bytes) = pty::keystroke_to_bytes(
            &keystroke.key,
            keystroke.key_char.as_deref(),
            keystroke.modifiers.control,
            keystroke.modifiers.alt,
        ) {
            self.session.notifier.notify(bytes);
        }
        cx.notify();
    }

    /// Snapshots the visible grid into per-row color spans. Locks the
    /// `Term` only for the duration of this call.
    fn snapshot_rows(&self) -> Vec<Vec<Span>> {
        let term = self.session.term.lock();
        let content = term.renderable_content();

        let cursor_visible = content.cursor.shape != AlacCursorShape::Hidden;
        let cursor_idx = if cursor_visible {
            let point = content.cursor.point;
            if point.line.0 >= 0 {
                let row = point.line.0 as usize;
                let col = point.column.0;
                if row < NUM_LINES && col < NUM_COLS {
                    Some(row * NUM_COLS + col)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        let cells: Vec<RawCell> = content
            .display_iter
            .map(|indexed| {
                let cell = indexed.cell;
                RawCell {
                    c: cell.c,
                    fg: cell.fg,
                    bg: cell.bg,
                    flags: cell.flags,
                }
            })
            .collect();
        drop(term);

        let mut rows = Vec::with_capacity(NUM_LINES);
        for row in 0..NUM_LINES {
            let mut spans: Vec<Span> = Vec::new();
            for col in 0..NUM_COLS {
                let idx = row * NUM_COLS + col;
                let Some(raw) = cells.get(idx) else {
                    break;
                };

                // Spacer cells belong to a wide character in the previous
                // column; skip so we don't render a phantom blank glyph.
                if raw
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }

                let bold = raw.flags.intersects(Flags::BOLD);
                let inverse = raw.flags.contains(Flags::INVERSE);
                let is_cursor = cursor_idx == Some(idx);

                let (fg, bg) = if is_cursor {
                    (colors::DEFAULT_BG, Some(colors::CURSOR_COLOR))
                } else if inverse {
                    (
                        colors::resolve(raw.bg, false),
                        Some(colors::resolve(raw.fg, bold)),
                    )
                } else {
                    (colors::resolve(raw.fg, bold), None)
                };

                match spans.last_mut() {
                    Some(last) if last.fg == fg && last.bg == bg && last.bold == bold => {
                        last.text.push(raw.c);
                    }
                    _ => spans.push(Span {
                        text: raw.c.to_string(),
                        fg,
                        bg,
                        bold,
                    }),
                }
            }
            rows.push(spans);
        }

        rows
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TerminalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.snapshot_rows();

        div()
            .key_context("Terminal")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .bg(rgb(colors::DEFAULT_BG))
            .text_color(rgb(colors::DEFAULT_FG))
            .p(px(8.))
            .font_family(FONT_FAMILY)
            .text_size(px(14.))
            .line_height(px(19.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .children(rows.into_iter().map(|spans| {
                div()
                    .flex()
                    .flex_row()
                    .whitespace_nowrap()
                    .children(spans.into_iter().filter(|s| !s.text.is_empty()).map(
                        |span| {
                            let mut el = div().text_color(rgb(span.fg));
                            if let Some(bg) = span.bg {
                                el = el.bg(rgb(bg));
                            }
                            if span.bold {
                                el = el.font_weight(FontWeight::BOLD);
                            }
                            el.child(span.text)
                        },
                    ))
            }))
    }
}
