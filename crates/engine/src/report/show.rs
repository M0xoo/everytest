//! Shows people the page of a report.

use std::{
    collections::HashMap,
    path::Path,
    process::{Command, Stdio},
};

/// Whether somebody is there to look at it, as Playwright decides it.
pub fn is_wanted(interactive: bool, env: &HashMap<String, String>) -> bool {
    interactive && !["CI", "CLAUDECODE", "COPILOT_CLI"].iter().any(|name| env.get(*name).is_some_and(|value| !value.is_empty()))
}

/// Opens a page in the browser of the system. Where there is none, the report has said where the page is.
pub fn open(file: &Path, env: &HashMap<String, String>) {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    };
    let _ = command.arg(file).envs(env).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}
