//! Answers the clients of Appium, in whatever language a test is written, and drives the device through EveryTest's plugins.

mod android;
mod companion;
mod failure;
mod ios;
mod plugin;
mod pointers;
mod predicate;
mod recording;
mod server;
mod session;
mod tree;
mod ui_selector;
mod web;
mod xpath;

pub use server::{Options, Server};
