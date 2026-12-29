//! `everytest.yml`: what a run needs, and what comes of it.

mod plan;
mod recipe;

pub use plan::plan;
pub use recipe::{App, FILE, Need, Recipe, Service, Setup, System, When, find};
