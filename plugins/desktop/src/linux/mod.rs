//! Apps on Linux, used through AT-SPI and with a mouse and a keyboard on a display of their own.

pub mod app;
mod bus;
mod display;
mod home;
mod keys;
mod look;
mod node;
mod picture;
mod process;
mod wayland;
mod x11;

pub use home::Kind;
