//! Runs tests: hosts plugins, hands tests to workers, and reports what happened.

mod door;
mod event;
pub mod for_node;
mod ground;
mod native;
mod node;
mod output;
mod plugins;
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

pub use event::Event;
pub use ground::{Ground, Server, Step, setups};
pub use output::Output;
pub use run::{Engine, Filter, Options};
pub use runtime::cache;
pub use selection::changed_since;
pub use worker::Shard;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Setup(String),
    #[error("{context}: {source}")]
    Io { context: String, source: std::io::Error },
}

impl Error {
    fn io(context: impl Into<String>) -> impl FnOnce(std::io::Error) -> Self {
        let context = context.into();
        move |source| Self::Io { context, source }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
