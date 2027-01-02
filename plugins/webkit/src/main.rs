//! Web pages in WebKit, through the WebKitGTK of the system.

mod host;

use std::process::ExitCode;

use everytest_web::WORLD;

fn main() -> ExitCode {
    if let Err(error) = host::run("") {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
