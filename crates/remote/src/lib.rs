//! Runs tests on another machine: finds it, sends what changed, and shows what happens there.

mod about;
mod agent;
mod client;
mod files;
mod kit;
mod launch;
mod machines;
mod pack;
mod paths;
mod programs;
mod stream;
mod tunnel;
mod wire;

use std::fmt::Write;

pub use about::look;
pub use agent::act;
pub use client::{
    Afar, Asked, Ending, FOLDER, Variables, attach, check, check_app_here, check_in, join, several::check_several, why_no_sandbox,
};
use everytest_engine::{hash, keeper, plugin, trust};
pub use kit::{create, examine, read_option};
pub use machines::{Pass, Place, find, is_from_server, of_server, read_yaml};
pub use pack::{NOT_KEPT, OLD, PIECES, pieces};
pub use wire::{Packing, Telling, Tells};

/// A SHA-256 as text.
fn as_text(hash: &[u8]) -> String {
    hash.iter().fold(String::with_capacity(64), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Only on the branch that measures: when something was done.
pub fn mark(what: &str) {
    if std::env::var_os("EVERYTEST_MARKS").is_some() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        eprintln!("MARK {} {what}", now.as_millis());
    }
}
