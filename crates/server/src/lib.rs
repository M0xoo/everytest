//! The server that a team shares, and what the command says to it.

mod accounts;
mod api;
mod backup;
mod checkup;
mod client;
mod cloud;
mod config;
mod hooks;
mod http;
mod jobs;
mod limits;
mod look;
mod machines;
mod mcp;
mod news;
#[cfg(test)]
mod openapi;
mod owner;
mod pace;
mod pack;
mod projects;
mod public;
mod pulls;
mod runs;
mod secret;
mod send;
#[cfg(unix)]
mod service;
mod setup;
mod shells;
mod store;
mod story;
mod teams;
mod tested;
mod versions;
mod web;

pub use api::State;
pub use backup::{backup, restore};
pub use checkup::check as check_up;
pub use client::{allow, allowed, disallow, login, login_by_link, logout};
pub use cloud::{NAME as CLOUD, check};
pub use http::serve;
pub use look::{runs, show, stop, tests, wait};
pub use pack::carry;
pub use send::{Proof, Sender, tell, tell_if_kept_back};
pub use setup::{Answers, link, setup};
