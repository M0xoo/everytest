//! Runs tests: hosts plugins, hands tests to workers, and reports what happened.

// Each function such a future is handed on to copies all of it.
#![warn(clippy::large_futures)]

mod aside;
mod disk;
mod door;
mod ending;
mod event;
pub mod for_node;
mod format_worker;
mod formats;
mod git;
mod ground;
pub mod keeper;
mod native;
mod node;
mod output;
pub mod pages;
pub mod parts;
pub mod paths;
pub mod plugin;
mod plugins;
pub mod profile;
mod record;
mod report;
mod run;
mod runtime;
mod schedule;
mod secrets;
mod selection;
pub mod services;
pub mod session;
pub mod share;
mod socket;
mod starting;
pub mod trust;
mod web_server;
mod worker;
mod zip;

use std::{fmt::Write, sync::LazyLock, thread::available_parallelism};

use everytest_protocol::mask::Mask;

pub use disk::{ENOUGH_ROOM, room_in};
pub use event::{Event, run as describe};
pub use ground::{Ground, Server, Service, Step, made};
pub use native::is_script;
pub use node::version as node_version;
pub use output::Output;
pub use record::{Arrival, record_of};
pub use report::show::show;
pub use run::{Again, Engine, Filter, KEEP_AFTER, Options};
pub use runtime::{cache, is_cypress};
pub use selection::{Listed, changed_since};
use sha2::{Digest, Sha256};
pub use web_server::{Tied, connect};
pub use worker::Shard;

/// A release such as `0.1.0`, or a preview of a commit such as `0.1.0-preview.4f4c2670`.
pub const VERSION: &str = match option_env!("EVERYTEST_RELEASE") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// How many processors there are for us. To find out takes Linux ten files each time.
fn processors() -> usize {
    static COUNT: LazyLock<usize> = LazyLock::new(|| available_parallelism().map_or(1, usize::from));
    *COUNT
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Setup(String),
    #[error("{context}: {source}")]
    Io { context: String, source: std::io::Error },
    #[error("{0}")]
    Asks(trust::Question),
}

impl Error {
    /// The same without what nobody should read.
    fn cleaned(mut self, mask: &Mask) -> Self {
        if let Self::Setup(said) | Self::Io { context: said, .. } = &mut self {
            mask.clean(said);
        }
        self
    }

    fn io(context: impl Into<String>) -> impl FnOnce(std::io::Error) -> Self {
        let context = context.into();
        move |source| Self::Io { context, source }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The SHA-256 of `content`, as text.
pub fn hash(content: &[u8]) -> String {
    Sha256::digest(content).iter().fold(String::with_capacity(64), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}
