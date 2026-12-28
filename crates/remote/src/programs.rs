//! EveryTest for the system of another machine. A build for this system has only its own programs; those for others come from the
//! release of the same version, by way of the installer.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Stdio,
};

use everytest_engine::{Error, Result, cache};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

const INSTALLER: &str = include_str!("../../../install.sh");
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Where releases are, for the installer too: an address, or a folder.
const DOWNLOADS: &str = "EVERYTEST_DOWNLOADS";
const NO_DOWNLOADS: &str = "EVERYTEST_NO_DOWNLOADS";

/// What releases call a system, such as `linux-arm64`, from what it calls itself, such as `Linux aarch64`.
pub fn named(system: &str) -> String {
    let (system, processor) = system.split_once(' ').unwrap_or((system, ""));
    let system = system.to_lowercase().replace("darwin", "macos");
    let processor = processor.to_lowercase().replace("aarch64", "arm64").replace("amd64", "x86_64");
    format!("{system}-{processor}")
}

/// The folder with the programs for `system`, which are fetched if they are not there yet. `machine` needs them.
pub async fn fetched(system: &str, machine: &str, beside: &Path, say: &dyn Fn(String)) -> Result<PathBuf> {
    let versions = cache().ok_or_else(|| Error::Setup("there is no home directory to keep programs in".into()))?;
    let versions = versions.join("programs").join(VERSION);
    let folder = versions.join(system);
    if folder.is_dir() {
        return Ok(folder);
    }
    let failed = |problem: &str| Error::Setup(format!("{machine} needs EveryTest for {system}, which is not here: {problem}"));
    let is_set = |name: &str| env::var_os(name).is_some_and(|value| !value.is_empty());
    if option_env!("EVERYTEST_RELEASE").is_none() && !is_set(DOWNLOADS) {
        return Err(failed(&format!(
            "this build is not from a release, so there is nothing to download. Build the same source for {system} and put its \
             programs into {}",
            beside.display()
        )));
    }
    let by_hand = format!(
        "To do it by hand, put the programs from everytest-{system}.tar.gz of release v{VERSION} into {}",
        folder.display()
    );
    if is_set(NO_DOWNLOADS) {
        return Err(failed(&format!("{NO_DOWNLOADS} forbids to download it. {by_hand}")));
    }
    let draft = versions.join(format!(".{system}.{}", std::process::id()));
    let installed = install(system, &draft, &folder, say).await;
    // Another run may have been faster.
    let is_there = installed.is_ok() && (fs::rename(draft.join("bin"), &folder).is_ok() || folder.is_dir());
    let _ = fs::remove_dir_all(&draft);
    match installed {
        Ok(()) if is_there => Ok(folder),
        Ok(()) => Err(failed(&format!("cannot write {}", folder.display()))),
        Err(problem) => Err(failed(&format!("{problem}\n\n  {by_hand}"))),
    }
}

async fn install(system: &str, draft: &Path, folder: &Path, say: &dyn Fn(String)) -> std::result::Result<(), String> {
    let mut installer = Command::new("sh");
    installer.args(["-c", INSTALLER]).env("EVERYTEST_SYSTEM", system).env("EVERYTEST_VERSION", VERSION);
    installer.env("EVERYTEST_INSTALL", draft).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut process = installer.kill_on_drop(true).spawn().map_err(|error| format!("cannot run `sh`: {error}"))?;
    if let Some(output) = process.stdout.take() {
        let mut lines = BufReader::new(output).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.starts_with("Downloading") {
                say(format!("{line} to {}", folder.display()));
            }
        }
    }
    let ended = process.wait_with_output().await.map_err(|error| error.to_string())?;
    if ended.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&ended.stderr);
    let why = said.lines().find_map(|line| line.strip_prefix("everytest was not installed: "));
    Err(why.unwrap_or(said.trim()).to_owned())
}

#[cfg(test)]
mod tests {
    use super::named;

    #[test]
    fn calls_systems_what_releases_call_them() {
        assert_eq!(named("Linux aarch64"), "linux-arm64");
        assert_eq!(named("Linux x86_64"), "linux-x86_64");
        assert_eq!(named("Darwin arm64"), "macos-arm64");
        assert_eq!(named("Windows AMD64"), "windows-x86_64");
    }
}
