//! Runs tests on another machine: finds it, sends what changed, and shows what happens there.

mod agent;
mod client;
mod files;
mod kit;
mod launch;
mod machines;
mod paths;
mod programs;
mod stream;
mod wire;

pub use agent::act;
pub use client::{Ending, attach, check};
use everytest_engine::{hash, plugin, secrets, trust};
pub use kit::{create, examine};
pub use machines::{names, read_yaml};
