//! Shows people the page of a report.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde_json::Map;

use super::reporters::for_html;
use crate::{Error, Result};

/// Whether somebody is there to look at it, as Playwright decides it.
pub fn is_wanted(interactive: bool, env: &HashMap<String, String>) -> bool {
    interactive && !["CI", "CLAUDECODE", "COPILOT_CLI"].iter().any(|name| env.get(*name).is_some_and(|value| !value.is_empty()))
}

/// The page of the last run or of a folder, which it opens too.
pub fn show(folder: Option<&Path>, directory: &Path, env: &HashMap<String, String>) -> Result<PathBuf> {
    let options = for_html(Map::new(), env, directory);
    let usual = options.get("outputFolder").and_then(|folder| folder.as_str()).unwrap_or("playwright-report");
    let folder = directory.join(folder.unwrap_or_else(|| Path::new(usual)));
    let file = folder.join("index.html");
    if !file.is_file() {
        return Err(Error::Setup(format!("No report found at \"{}\"", folder.display())));
    }
    if !["CLAUDECODE", "COPILOT_CLI"].iter().any(|name| env.get(*name).is_some_and(|value| !value.is_empty())) {
        open(&file, env);
    }
    Ok(file)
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
