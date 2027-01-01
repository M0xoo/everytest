//! The server that a team shares, and what the command says to it.

mod accounts;
mod api;
mod backup;
mod checkup;
mod client;
mod cloud;
mod config;
mod http;
mod jobs;
mod limits;
mod machines;
mod owner;
mod projects;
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

pub use backup::{backup, restore};
pub use checkup::check as check_up;
pub use client::{allow, allowed, disallow, login, login_by_link, logout, show};
pub use cloud::{NAME as CLOUD, check};
pub use http::serve;
pub use send::{Proof, Sender, tell, tell_if_kept_back};
pub use setup::{Answers, link, setup};
