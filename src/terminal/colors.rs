//! Maps `alacritty_terminal`/vte color values to packed `0xRRGGBB` values
//! that `gpui::rgb()` understands.
//!
//! `alacritty_terminal::term::Term` doesn't ship default RGB values for the
//! 16 ANSI colors, foreground/background/cursor etc. (`term.colors()` is
//! all-`None` until a frontend populates it) — that's normally the
//! terminal emulator's job. We do it here with a fixed, reasonably
//! pleasant dark palette (One Dark-ish) rather than the harsh primary
//! "VGA" 16 colors.

use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor};

#[rustfmt::skip]
const NAMED_16: [u32; 16] = [
    0x282c34, // 0  black
    0xe06c75, // 1  red
    0x98c379, // 2  green
    0xe5c07b, // 3  yellow
    0x61afef, // 4  blue
    0xc678dd, // 5  magenta
    0x56b6c2, // 6  cyan
    0xabb2bf, // 7  white
    0x5c6370, // 8  bright black
    0xe06c75, // 9  bright red
    0x98c379, // 10 bright green
    0xe5c07b, // 11 bright yellow
    0x61afef, // 12 bright blue
    0xc678dd, // 13 bright magenta
    0x56b6c2, // 14 bright cyan
    0xffffff, // 15 bright white
];

pub const DEFAULT_FG: u32 = 0xabb2bf;
pub const DEFAULT_BG: u32 = 0x1e1e1e;
/// Crimson accent for the cursor block.
pub const CURSOR_COLOR: u32 = 0xdc143c;

fn named(color: NamedColor) -> u32 {
    match color {
        NamedColor::Black | NamedColor::DimBlack => NAMED_16[0],
        NamedColor::Red | NamedColor::DimRed => NAMED_16[1],
        NamedColor::Green | NamedColor::DimGreen => NAMED_16[2],
        NamedColor::Yellow | NamedColor::DimYellow => NAMED_16[3],
        NamedColor::Blue | NamedColor::DimBlue => NAMED_16[4],
        NamedColor::Magenta | NamedColor::DimMagenta => NAMED_16[5],
        NamedColor::Cyan | NamedColor::DimCyan => NAMED_16[6],
        NamedColor::White | NamedColor::DimWhite => NAMED_16[7],
        NamedColor::BrightBlack => NAMED_16[8],
        NamedColor::BrightRed => NAMED_16[9],
        NamedColor::BrightGreen => NAMED_16[10],
        NamedColor::BrightYellow => NAMED_16[11],
        NamedColor::BrightBlue => NAMED_16[12],
        NamedColor::BrightMagenta => NAMED_16[13],
        NamedColor::BrightCyan => NAMED_16[14],
        NamedColor::BrightWhite => NAMED_16[15],
        NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::DimForeground => {
            DEFAULT_FG
        }
        NamedColor::Background => DEFAULT_BG,
        NamedColor::Cursor => CURSOR_COLOR,
    }
}

/// Standard xterm 256-color cube (16..=231) + grayscale ramp (232..=255).
fn indexed(index: u8) -> u32 {
    match index {
        0..=15 => NAMED_16[index as usize],
        16..=231 => {
            let i = index - 16;
            let r = i / 36;
            let g = (i / 6) % 6;
            let b = i % 6;
            let chan = |c: u8| if c == 0 { 0u32 } else { 55 + c as u32 * 40 };
            (chan(r) << 16) | (chan(g) << 8) | chan(b)
        }
        232..=255 => {
            let level = 8 + (index - 232) as u32 * 10;
            (level << 16) | (level << 8) | level
        }
    }
}

/// Resolves a cell's ANSI color to a packed `0xRRGGBB` value. `bold`
/// brightens named ANSI colors (a common terminal convention), matching
/// e.g. `ls` output looking right.
pub fn resolve(color: AnsiColor, bold: bool) -> u32 {
    match color {
        AnsiColor::Named(n) => named(if bold { n.to_bright() } else { n }),
        AnsiColor::Indexed(i) => indexed(i),
        AnsiColor::Spec(rgb) => ((rgb.r as u32) << 16) | ((rgb.g as u32) << 8) | rgb.b as u32,
    }
}
