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
pub use client::{Afar, Asked, Ending, Variables, attach, check, check_here, check_in, why_no_sandbox};
use everytest_engine::{hash, keeper, plugin, trust};
pub use kit::{create, examine};
pub use machines::{names, read_yaml};
pub use wire::{Telling, Tells};
