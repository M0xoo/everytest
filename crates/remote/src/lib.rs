//! Runs tests on another machine: finds it, sends what changed, and shows what happens there.

mod agent;
mod client;
mod files;
mod kit;
mod launch;
mod machines;
mod paths;
pub mod plugin;
mod programs;
mod stream;
mod trust;
mod wire;

use std::fmt::Write;

pub use agent::act;
pub use client::{Ending, Variables, attach, check, check_here};
pub use kit::{create, examine};
pub use machines::{names, read_yaml};
pub use plugin::{describe, installed};
use sha2::{Digest, Sha256};
pub use trust::settings;
pub use wire::{Telling, Tells};

/// The SHA-256 of `content`, as text.
fn hash(content: &[u8]) -> String {
    as_text(&Sha256::digest(content))
}

fn as_text(hash: &[u8]) -> String {
    hash.iter().fold(String::with_capacity(64), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}
