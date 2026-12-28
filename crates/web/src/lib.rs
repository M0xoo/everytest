//! What plugins that drive browsers have in common.

pub mod keys;
pub mod params;
pub mod picture;
pub mod socket;

/// Finds elements, waits for them and checks them, inside of every document.
pub const INJECTED: &str = include_str!("injected.js");
/// The world of the scripts that are ours.
pub const WORLD: &str = "everytest";
/// What pages call to reach the test.
pub const BINDING: &str = "__everytest_call";
