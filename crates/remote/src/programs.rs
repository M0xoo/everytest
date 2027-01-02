//! EveryTest for the system of another machine. A build for this system has only its own programs; those for others come from the
//! release of the same version, by way of the installer.

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
};

use everytest_engine::{Error, Result, VERSION, cache};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
};

const INSTALLER: &str = include_str!("../../../install.sh");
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
pub async fn fetched(system: &str, machine: &str, beside: &Path, say: &(dyn Fn(String) + Sync)) -> Result<PathBuf> {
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
        "To do it by hand, put the programs from everytest-{system}.tar.gz of {} into {}",
        if VERSION.contains("-preview.") { "the release `preview`".to_owned() } else { format!("release v{VERSION}") },
        folder.display()
    );
    if is_set(NO_DOWNLOADS) {
        return Err(failed(&format!("{NO_DOWNLOADS} forbids to download it. {by_hand}")));
    }
    let draft = versions.join(format!(".{system}.{}", std::process::id()));
    let installed = install(system, &draft, &folder, env::var_os(DOWNLOADS), say).await;
    // Another run may have been faster.
    let is_there = installed.is_ok() && (fs::rename(draft.join("bin"), &folder).is_ok() || folder.is_dir());
    let _ = fs::remove_dir_all(&draft);
    match installed {
        Ok(()) if is_there => Ok(folder),
        Ok(()) => Err(failed(&format!("cannot write {}", folder.display()))),
        Err(problem) => Err(failed(&format!("{problem}\n\n  {by_hand}"))),
    }
}

#[cfg(unix)]
async fn shell() -> std::result::Result<PathBuf, String> {
    Ok("sh".into())
}

/// Windows has no shell for the installer, but Git brings one along, with all that the installer calls.
#[cfg(windows)]
async fn shell() -> std::result::Result<PathBuf, String> {
    let git = everytest_protocol::program::output(Command::new("git").arg("--exec-path")).await;
    let git = git.map(|output| PathBuf::from(String::from_utf8_lossy(&output.stdout).trim())).unwrap_or_default();
    let shell = git.ancestors().map(|folder| folder.join(r"bin\sh.exe")).find(|shell| shell.is_file());
    shell.ok_or_else(|| "downloading needs the shell that comes with Git for Windows, which is not here".to_owned())
}

/// A path as the shell writes it: `/c/Users/me` for `C:\Users\me`.
fn as_shell_says(path: &Path) -> OsString {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    match text.split_once(':') {
        Some((drive, rest)) if cfg!(windows) && drive.len() == 1 => {
            format!("/{}{}", drive.to_lowercase(), rest.replace('\\', "/")).into()
        }
        _ => path.into(),
    }
}

async fn install(
    system: &str,
    draft: &Path,
    folder: &Path,
    downloads: Option<OsString>,
    say: &(dyn Fn(String) + Sync),
) -> std::result::Result<(), String> {
    let mut installer = Command::new(shell().await?);
    installer
        .env("EVERYTEST_SYSTEM", system)
        .env("EVERYTEST_VERSION", VERSION)
        .env("EVERYTEST_INSTALL", as_shell_says(draft))
        .envs(downloads.map(|from| (DOWNLOADS, as_shell_says(from.as_ref()))));
    installer.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut process = installer.kill_on_drop(true).spawn().map_err(|error| format!("cannot run `sh`: {error}"))?;
    if let Some(mut input) = process.stdin.take() {
        // Not as an argument: the shell of Git cuts one of this length off. Git may also have given the script the line ends of
        // Windows, which the shell does not take.
        let script = INSTALLER.replace('\r', "");
        input.write_all(script.as_bytes()).await.map_err(|error| format!("cannot run `sh`: {error}"))?;
    }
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
    use std::{env, ffi::OsString, fs, path::Path, process};

    use crate::hash;

    use super::{VERSION, install, named};

    #[test]
    fn calls_systems_what_releases_call_them() {
        assert_eq!(named("Linux aarch64"), "linux-arm64");
        assert_eq!(named("Linux x86_64"), "linux-x86_64");
        assert_eq!(named("Darwin arm64"), "macos-arm64");
        assert_eq!(named("Windows AMD64"), "windows-x86_64");
    }

    /// On Windows this is the way through the shell of Git.
    #[tokio::test]
    async fn installs_for_another_system_only_what_is_whole() {
        let base = env::temp_dir().join(format!("everytest-programs-{}", process::id()));
        let release = base.join("releases/download").join(format!("v{VERSION}"));
        fs::create_dir_all(&release).unwrap();
        let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for name in ["everytest", "everytest-chromium"] {
            let mut header = tar::Header::new_gnu();
            header.set_size(name.len() as u64);
            header.set_mode(0o755);
            archive.append_data(&mut header, format!("everytest-linux-arm64/{name}"), name.as_bytes()).unwrap();
        }
        let archive = archive.into_inner().unwrap().finish().unwrap();
        fs::write(release.join("everytest-linux-arm64.tar.gz"), &archive).unwrap();
        let get = async |sum: &str, to: &Path| {
            fs::write(release.join("SHA256SUMS"), format!("{sum}  everytest-linux-arm64.tar.gz\n")).unwrap();
            install("linux-arm64", to, to, Some(OsString::from(base.join("releases"))), &|_| {}).await
        };
        let (whole, broken) = (base.join("whole"), base.join("broken"));
        get(&hash(&archive), &whole).await.unwrap();
        let mut found: Vec<_> = fs::read_dir(whole.join("bin")).unwrap().map(|file| file.unwrap().file_name()).collect();
        found.sort();
        assert_eq!(found, ["everytest", "everytest-chromium"]);
        assert_eq!(fs::read_to_string(whole.join("bin/everytest")).unwrap(), "everytest");
        let problem = get(&hash(b"another"), &broken).await.unwrap_err();
        assert!(problem.contains("everytest-linux-arm64.tar.gz is damaged"), "{problem}");
        assert_eq!(fs::read_dir(broken.join("bin")).unwrap().count(), 0);
        fs::remove_dir_all(base).unwrap();
    }
}
