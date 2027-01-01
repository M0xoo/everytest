//! Programs that run in a terminal of their own.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub columns: u16,
    pub rows: u16,
}

/// Who shows what is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(windows, expect(dead_code, reason = "Windows does not say what the program asked for"))]
pub enum Echo {
    Terminal,
    /// The program, if it wants to: it gets every key as it is pressed.
    Program,
    /// Lines are edited but do not show, as when a password is asked for.
    Nobody,
}

/// A command as a test writes it.
pub enum Line {
    /// For the shell of the system.
    Shell(String),
    /// A program and its arguments.
    Program(Vec<String>),
}

/// Set by the terminal we may run in ourselves.
const NOT_OURS: [&str; 7] = ["COLUMNS", "LINES", "STY", "TERM_PROGRAM", "TERM_PROGRAM_VERSION", "TERM_SESSION_ID", "TMUX"];

/// What programs learn from their environment about the terminal they run in.
fn describe(command: &mut tokio::process::Command) {
    for name in NOT_OURS {
        command.env_remove(name);
    }
    command.env("TERM", "xterm-256color").env("COLORTERM", "truecolor");
}
