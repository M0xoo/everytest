//! Web pages in WebKit, through the WebKitGTK of the system.

mod browser;
mod host;
mod inspector;

use std::process::ExitCode;

use everytest_web::{INJECTED, WORLD};

fn main() -> ExitCode {
    if let Err(error) = host::run(INJECTED) {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
