//! Apple's command line tool for simulators.

use std::{
    env, io,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    time::Duration,
};

use everytest_plugin_sdk::{
    PluginError, Result,
    program::{output, wait_with_output},
};
use serde::Deserialize;
use tokio::{io::AsyncWriteExt, process::Command, sync::OnceCell, time::timeout};

/// It hangs at times, and says nothing then.
const LONGEST: Duration = Duration::from_secs(150);

const USUAL: &str = "/Applications/Xcode.app/Contents/Developer";

/// The Xcode to use. The one that is selected may be the command line tools alone, which have no simulators.
pub async fn xcode() -> Result<&'static Path> {
    static FOUND: OnceCell<PathBuf> = OnceCell::const_new();
    let find = async || {
        let selected = output(Command::new("xcode-select").arg("-p")).await;
        let selected = selected.map(|said| PathBuf::from(String::from_utf8_lossy(&said.stdout).trim())).ok();
        let places = [env::var_os("DEVELOPER_DIR").map(PathBuf::from), selected, Some(USUAL.into())];
        let found = places.into_iter().flatten().find(|place| place.join("Platforms/iPhoneSimulator.platform").is_dir());
        found.ok_or_else(|| PluginError::invalid("iOS simulators come with Xcode, and there is none on this computer"))
    };
    FOUND.get_or_try_init(find).await.map(PathBuf::as_path)
}

pub async fn command(arguments: &[&str]) -> Result<Command> {
    let mut command = Command::new("/usr/bin/xcrun");
    command.env("DEVELOPER_DIR", xcode().await?).arg("simctl").args(arguments);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    Ok(command)
}

pub async fn run(arguments: &[&str]) -> Result<Vec<u8>> {
    run_within(LONGEST, arguments).await
}

/// Stops the command when it takes longer.
pub async fn run_within(limit: Duration, arguments: &[&str]) -> Result<Vec<u8>> {
    let mut command = command(arguments).await?;
    said(arguments, within(limit, arguments, output(&mut command)).await?)
}

async fn within<T>(limit: Duration, arguments: &[&str], work: impl Future<Output = io::Result<T>>) -> Result<T> {
    let Ok(done) = timeout(limit, work).await else {
        let command = arguments.join(" ");
        return Err(PluginError::timeout(format!("`simctl {command}` did not end within {} s", limit.as_secs_f64())));
    };
    done.map_err(PluginError::internal)
}

pub async fn run_with(arguments: &[&str], input: &[u8]) -> Result<Vec<u8>> {
    let mut process = command(arguments).await?.stdin(Stdio::piped()).spawn().map_err(PluginError::internal)?;
    if let Some(mut stdin) = process.stdin.take() {
        stdin.write_all(input).await.map_err(PluginError::internal)?;
    }
    said(arguments, within(LONGEST, arguments, wait_with_output(process)).await?)
}

/// Ends an app without `simctl`, as the apps of a simulator are processes of the Mac.
pub fn kill(udid: &str, pid: u64) {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return };
    // The app may be gone, and its number be that of another program by now.
    if program(pid).is_some_and(|path| path.contains(&format!("/{udid}/"))) {
        // SAFETY: it takes two numbers.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
}

/// The path of what runs as this process.
#[cfg(target_os = "macos")]
fn program(pid: libc::pid_t) -> Option<String> {
    let mut path = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: it writes at most as much as the buffer is long.
    let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    path.truncate(usize::try_from(length).ok().filter(|length| *length > 0)?);
    String::from_utf8(path).ok()
}

#[cfg(not(target_os = "macos"))]
fn program(_: libc::pid_t) -> Option<String> {
    None
}

fn said(arguments: &[&str], output: Output) -> Result<Vec<u8>> {
    if output.status.success() {
        return Ok(output.stdout);
    }
    let reason = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(PluginError::internal(format!("`simctl {}` failed: {reason}", arguments.join(" "))))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Simulator {
    pub udid: String,
    pub name: String,
    pub state: String,
    #[serde(default)]
    pub is_available: bool,
    #[serde(default)]
    pub device_type_identifier: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub name: String,
    pub identifier: String,
    pub product_family: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Runtime {
    pub identifier: String,
    pub platform: Option<String>,
    pub is_available: bool,
    #[serde(default)]
    pub supported_device_types: Vec<Model>,
}

pub async fn simulators() -> Result<Vec<Simulator>> {
    #[derive(Deserialize)]
    struct Listed {
        devices: std::collections::HashMap<String, Vec<Simulator>>,
    }
    let listed: Listed = parsed(&run(&["list", "-j", "devices"]).await?)?;
    Ok(listed.devices.into_values().flatten().filter(|simulator| simulator.is_available).collect())
}

pub async fn runtimes() -> Result<Vec<Runtime>> {
    #[derive(Deserialize)]
    struct Listed {
        runtimes: Vec<Runtime>,
    }
    let listed: Listed = parsed(&run(&["list", "-j", "runtimes"]).await?)?;
    let is_ios = |runtime: &Runtime| runtime.is_available && runtime.platform.as_deref() == Some("iOS");
    Ok(listed.runtimes.into_iter().filter(is_ios).collect())
}

fn parsed<T: serde::de::DeserializeOwned>(json: &[u8]) -> Result<T> {
    serde_json::from_slice(json).map_err(PluginError::internal)
}

#[cfg(test)]
mod tests {
    use everytest_plugin_sdk::ErrorCode;

    use super::*;

    /// The app of the next test, which runs a copy of this program.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "it only ends when it is ended"]
    fn sleeps() {
        std::thread::sleep(Duration::from_secs(60));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn kills_only_what_runs_in_the_simulator() {
        let folder = env::temp_dir().join(format!("everytest-kill-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("PHONE")).unwrap();
        let app = folder.join("PHONE/app");
        std::fs::copy(env::current_exe().unwrap(), &app).unwrap();
        let mut running =
            std::process::Command::new(&app).args(["--exact", "simctl::tests::sleeps", "--ignored"]).spawn().unwrap();
        let pid = running.id().into();
        kill("OTHER", pid);
        std::thread::sleep(Duration::from_millis(100));
        assert!(running.try_wait().unwrap().is_none());
        kill("PHONE", pid);
        assert!(!running.wait().unwrap().success());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn names_the_command_that_hangs() {
        let limit = Duration::from_millis(10);
        let error = within(limit, &["bootstatus", "phone"], std::future::pending::<io::Result<()>>()).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Timeout);
        assert_eq!(error.message, "`simctl bootstatus phone` did not end within 0.01 s");
        assert_eq!(within(limit, &[], async { Ok(1) }).await.unwrap(), 1);
    }
}
