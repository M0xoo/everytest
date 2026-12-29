//! The server that a team shares, and what the command says to it.

mod accounts;
mod api;
mod client;
mod config;
mod http;
mod jobs;
mod limits;
mod machines;
mod projects;
mod runs;
mod secret;
mod send;
mod store;
mod story;
mod teams;
mod web;

pub use client::{allow, login, logout};
pub use http::serve;
pub use send::{Proof, Sender};
