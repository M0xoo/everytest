//! Runs tests: hosts plugins, hands tests to workers, and reports what happened.

mod door;
mod event;
pub mod for_node;
mod ground;
mod native;
mod node;
mod output;
mod plugins;
pub mod profile;
mod record;
mod report;
mod run;
mod runtime;
mod schedule;
mod secrets;
mod selection;
pub mod session;
mod socket;
mod web_server;
mod worker;
mod zip;

use everytest_protocol::mask::Mask;

pub use event::{Event, run as describe};
pub use ground::{Ground, Server, Step, made};
pub use native::is_script;
pub use output::Output;
pub use report::show;
pub use run::{Engine, Filter, KEEP_AFTER, Options};
pub use runtime::cache;
pub use selection::{Listed, changed_since};
pub use worker::Shard;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Setup(String),
    #[error("{context}: {source}")]
    Io { context: String, source: std::io::Error },
}

impl Error {
    /// The same without what nobody should read.
    fn cleaned(mut self, mask: &Mask) -> Self {
        let (Self::Setup(said) | Self::Io { context: said, .. }) = &mut self;
        mask.clean(said);
        self
    }

    fn io(context: impl Into<String>) -> impl FnOnce(std::io::Error) -> Self {
        let context = context.into();
        move |source| Self::Io { context, source }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
