//! A server that starts with the computer: a service of systemd, with a user and a folder of its own.

use std::{
    env, fs,
    io::ErrorKind,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, chown, lchown},
    path::{Path, PathBuf},
    process::Command,
};

use everytest_engine::{Error, Result};

const USER: &str = "everytest";
const FOLDER: &str = "/var/lib/everytest";
const UNIT: &str = "/etc/systemd/system/everytest.service";
/// Where the variables are that `server.yml` names, for secrets.
const VARIABLES: &str = "/etc/everytest.env";

/// Where the server of a service has its file.
pub fn config() -> PathBuf {
    Path::new(FOLDER).join("server.yml")
}

/// The file that is meant where nobody names one: that of the service, if there is one and none is here.
pub fn named(config: &Path) -> PathBuf {
    let is_meant = config == Path::new("server.yml") && !config.exists() && Path::new(UNIT).exists();
    if is_meant { self::config() } else { config.to_owned() }
}

/// The command that starts the server whose folder this is.
pub fn start_of(directory: &Path) -> &'static str {
    if directory == Path::new(FOLDER) { "sudo systemctl restart everytest" } else { "everytest server" }
}

/// A variable of the service whose folder this is.
pub fn variable(name: &str, directory: &Path) -> Option<String> {
    (directory == Path::new(FOLDER)).then(|| fs::read_to_string(VARIABLES).ok()).flatten().and_then(|text| among(&text, name))
}

/// Checks the service as its own user, with what that user has, such as SSH keys and the right to use Docker. Nothing if `config`
/// is not that of the service, or somebody else asks.
pub async fn checked(config: &Path) -> Option<bool> {
    // SAFETY: it takes nothing and cannot fail.
    if config != self::config() || unsafe { libc::geteuid() } != 0 {
        return None;
    }
    let text = fs::read_to_string(VARIABLES).unwrap_or_default();
    let names = text.lines().filter_map(|line| line.trim().split_once('=')).map(|(name, _)| name);
    let variables = names.filter(|name| !name.starts_with('#')).filter_map(|name| Some((name, among(&text, name)?)));
    let mut check = tokio::process::Command::new("runuser");
    check.args(["-u", USER, "--"]).arg(program().ok()?).args(["server", "check"]).arg(config);
    let checked = check.envs(variables).env("HOME", FOLDER).current_dir(FOLDER).status().await;
    checked.ok().map(|status| status.success())
}

/// As systemd reads them: a line for each, with or without quotes around the value.
fn among(text: &str, name: &str) -> Option<String> {
    let value = text.lines().rev().find_map(|line| line.trim().strip_prefix(name)?.strip_prefix('='))?.trim();
    let bare = ['"', '\''].iter().find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote));
    Some(bare.unwrap_or(value).to_owned())
}

/// Sees whether this computer can have the service, and makes its user and folder.
pub fn prepare() -> Result<()> {
    if !Path::new("/run/systemd/system").exists() {
        return Err(Error::Setup(
            "a service needs Linux with systemd. Leave --service out, and start the server yourself".into(),
        ));
    }
    // SAFETY: it takes nothing and cannot fail.
    if unsafe { libc::geteuid() } != 0 {
        return Err(Error::Setup("only root can add a service: put sudo in front of the same command".into()));
    }
    if Path::new(UNIT).exists() {
        return Err(Error::Setup(format!("{UNIT} is there already, and stays as it is")));
    }
    let program = program()?;
    if program.starts_with("/home") || program.starts_with("/root") {
        return Err(Error::Setup(format!(
            "{} is in the folder of one user, where a service cannot start it. Install it for all of them:\n\n    \
             curl -fsSL https://everytest.dev/install.sh | sudo EVERYTEST_INSTALL=/usr/local sh",
            program.display()
        )));
    }
    if id("-u").is_err() {
        run(Command::new("useradd").args(["--system", "--user-group", "--home-dir", FOLDER, "--shell", "/bin/false", USER]))?;
    }
    fs::DirBuilder::new().recursive(true).mode(0o700).create(FOLDER).map_err(failed(FOLDER))?;
    // It is there before anybody puts a secret into it, so that no other user can read that.
    match fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(VARIABLES) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        made => made.map(drop).map_err(failed(VARIABLES)),
    }
}

/// Gives what root wrote for a server to the user whose folder it is in.
pub fn hand_over(config: &Path) -> Result<()> {
    // SAFETY: it takes nothing and cannot fail.
    if unsafe { libc::geteuid() } != 0 {
        return Ok(());
    }
    let folder = config.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let shown = folder.display().to_string();
    let owner = fs::metadata(folder).map_err(failed(&shown))?;
    if owner.uid() == 0 { Ok(()) } else { give(folder, owner.uid(), owner.gid()) }
}

/// Gives a folder and what is right in it to somebody.
fn give(folder: &Path, user: u32, group: u32) -> Result<()> {
    let shown = folder.display().to_string();
    chown(folder, Some(user), Some(group)).map_err(failed(&shown))?;
    for entry in fs::read_dir(folder).map_err(failed(&shown))?.flatten() {
        match lchown(entry.path(), Some(user), Some(group)) {
            // What the storage only had while it was open.
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            owned => owned.map_err(failed(&shown))?,
        }
    }
    Ok(())
}

/// Starts the service, now and with the computer.
pub fn start() -> Result<()> {
    give(Path::new(FOLDER), id("-u")?, id("-g")?)?;
    fs::write(UNIT, unit(&program()?)).map_err(failed(UNIT))?;
    let started = run(Command::new("systemctl").arg("daemon-reload"))
        .and_then(|()| run(Command::new("systemctl").args(["enable", "--quiet", "--now", "everytest"])));
    // So that the same command can be tried again.
    started.inspect_err(|_| drop(fs::remove_file(UNIT)))
}

fn unit(program: &Path) -> String {
    format!(
        "[Unit]
Description=The server of EveryTest that a team shares
Wants=network-online.target
After=network-online.target
# It is tried for as long as it takes, such as until a port is free.
StartLimitIntervalSec=0

[Service]
ExecStart=\"{}\" server
User={USER}
WorkingDirectory={FOLDER}
EnvironmentFile=-{VARIABLES}
Restart=always
RestartSec=2
NoNewPrivileges=true
PrivateTmp=true
PrivateDevices=true
ProtectHome=true
ProtectSystem=strict
ReadWritePaths={FOLDER}
UMask=0077

[Install]
WantedBy=multi-user.target
",
        program.display()
    )
}

fn program() -> Result<PathBuf> {
    env::current_exe()
        .and_then(|program| program.canonicalize())
        .map_err(|source| Error::Io { context: "cannot find this program".into(), source })
}

fn id(which: &str) -> Result<u32> {
    let said = Command::new("id").args([which, USER]).output().map_err(failed("id"))?;
    let known = String::from_utf8_lossy(&said.stdout).trim().parse();
    known.map_err(|_| Error::Setup(format!("there is no user {USER}")))
}

fn run(command: &mut Command) -> Result<()> {
    let name = command.get_program().to_string_lossy().into_owned();
    let output = command.output().map_err(failed(&name))?;
    if output.status.success() {
        return Ok(());
    }
    Err(Error::Setup(format!("{name} failed: {}", String::from_utf8_lossy(&output.stderr).trim())))
}

fn failed(what: &str) -> impl Fn(std::io::Error) -> Error {
    let context = format!("cannot set up {what}");
    move |source| Error::Io { context: context.clone(), source }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_variables_as_systemd_does() {
        let text = "# SECRET=no\nSECRET=old\nSECRET_TWO=\"with space\"\n SECRET = no\nSECRET=new\nTHREE='x'\n";
        assert_eq!(among(text, "SECRET").as_deref(), Some("new"));
        assert_eq!(among(text, "SECRET_TWO").as_deref(), Some("with space"));
        assert_eq!(among(text, "THREE").as_deref(), Some("x"));
        assert_eq!(among(text, "FOUR"), None);
    }
}
