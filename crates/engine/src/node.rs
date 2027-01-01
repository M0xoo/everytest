//! Which Node runs what has to run in Node.

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

use crate::plugin::is_program;

use everytest_protocol::program::output_blocking;

/// The variable that names another one than that on the path.
pub const NAMED: &str = "EVERYTEST_NODE";

pub fn program(named: Option<&str>) -> String {
    named.filter(|name| !name.is_empty()).unwrap_or("node").to_owned()
}

/// Where the system finds `program` from `directory` with this `PATH`. What a link there leads to is not asked: managers of
/// versions have one program behind all of theirs, which goes by the name it is called with.
pub fn locate(program: &str, path: &str, directory: &Path) -> Option<PathBuf> {
    let file = format!("{}{}", program.strip_suffix(env::consts::EXE_SUFFIX).unwrap_or(program), env::consts::EXE_SUFFIX);
    let folders = if program.contains(['/', '\\']) { vec![PathBuf::new()] } else { env::split_paths(path).collect() };
    folders.into_iter().map(|folder| directory.join(folder).join(&file)).find(|path| is_program(path))
}

/// The version of the Node that would be used, if it starts.
pub fn version(named: Option<&str>) -> Option<String> {
    let said = output_blocking(Command::new(program(named)).arg("--version")).ok().filter(|said| said.status.success())?;
    Some(String::from_utf8_lossy(&said.stdout).trim().to_owned())
}

/// Why a Node did not start.
pub fn complaint(program: &str) -> String {
    const WANTED: &str = "this needs Node.js 22.15 or newer";
    let other = format!("name another one with {NAMED}=/path/to/node");
    match output_blocking(Command::new(program).arg("--version")) {
        Err(_) => format!("{WANTED}, and there is no `{program}` here; {other}"),
        Ok(said) => {
            let version = String::from_utf8_lossy(&said.stdout).trim().trim_start_matches('v').to_owned();
            if is_enough(&version) {
                format!("Node.js {version} stopped before it was ready")
            } else {
                format!("{WANTED}, and `{program}` is {version}; {other}")
            }
        }
    }
}

/// Whether it can load files the way we need, which came to two lines of versions.
fn is_enough(version: &str) -> bool {
    let mut numbers = version.split('.').map_while(|number| number.parse::<u32>().ok());
    match (numbers.next(), numbers.next()) {
        (Some(22), Some(minor)) => minor >= 15,
        (Some(23), Some(minor)) => minor >= 5,
        (Some(major), _) => major >= 24,
        (None, _) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_versions_will_do() {
        assert!(["22.15.0", "22.23.4", "23.5.0", "24.0.0", "26.15.1"].into_iter().all(is_enough));
        assert!(!["20.20.2", "22.14.9", "23.4.0", "18.0.0", ""].into_iter().any(is_enough));
    }
}
