//! The server that a team shares, and what the command says to it.

mod accounts;
mod api;
mod client;
mod config;
mod http;
mod projects;
mod secret;
mod store;
mod teams;
mod web;

pub use client::{login, logout};
pub use http::serve;
