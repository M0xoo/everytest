//! Finding, launching and stopping Chromium.

use std::{
    env, fs, io,
    os::fd::{AsRawFd, OwnedFd, RawFd},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};

use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    net::unix::pipe,
    process::{Child, Command},
    sync::Mutex,
};

use crate::cdp::Cdp;

const FLAGS: &[&str] = &[
    "--remote-debugging-pipe",
    "--headless",
    "--hide-scrollbars",
    "--mute-audio",
    "--no-first-run",
    "--no-default-browser-check",
    "--no-startup-window",
    "--password-store=basic",
    "--use-mock-keychain",
    "--force-color-profile=srgb",
    "--disable-background-networking",
    "--disable-background-timer-throttling",
    "--disable-backgrounding-occluded-windows",
    "--disable-breakpad",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-extensions",
    "--disable-hang-monitor",
    "--disable-popup-blocking",
    "--disable-prompt-on-repost",
    "--disable-renderer-backgrounding",
    "--disable-sync",
    "--disable-features=Translate,MediaRouter,OptimizationHints,PaintHolding",
    "--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4",
];

/// Many Linux systems, containers above all, do not let Chromium build its sandbox. Other test tools leave it out too.
#[cfg(target_os = "linux")]
const PLATFORM_FLAGS: &[&str] = &["--no-sandbox"];
#[cfg(not(target_os = "linux"))]
const PLATFORM_FLAGS: &[&str] = &[];

/// More flags for the browser, separated by spaces.
const MORE_FLAGS: &str = "EVERYTEST_CHROMIUM_FLAGS";

pub struct Browser {
    pub cdp: Arc<Cdp>,
    process: Mutex<Child>,
    profile: PathBuf,
}

impl Browser {
    pub fn launch() -> Result<Self> {
        let executable = find_executable()?;
        let profile = env::temp_dir().join(format!("everytest-chromium-{}", std::process::id()));
        fs::create_dir_all(&profile).map_err(PluginError::internal)?;
        let (cdp, process) =
            spawn(&executable, &profile).map_err(|e| PluginError::internal(format!("{}: {e}", executable.display())))?;
        Ok(Self { cdp, process: Mutex::new(process), profile })
    }

    pub async fn stop(&self) {
        // Killing it fails only when it is already gone.
        let _ = self.process.lock().await.kill().await;
        let _ = fs::remove_dir_all(&self.profile);
    }
}

fn spawn(executable: &Path, profile: &Path) -> io::Result<(Arc<Cdp>, Child)> {
    let (browser_reads, we_write) = io::pipe()?;
    let (we_read, browser_writes) = io::pipe()?;
    let (reads, writes) = (browser_reads.as_raw_fd(), browser_writes.as_raw_fd());

    let mut command = Command::new(executable);
    command
        .args(FLAGS)
        .args(PLATFORM_FLAGS)
        .args(env::var(MORE_FLAGS).unwrap_or_default().split_whitespace())
        .arg(format!("--user-data-dir={}", profile.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // SAFETY: the closure runs between fork and exec and only calls `fcntl` and `dup2`, which are
    // async-signal-safe. Both descriptors outlive the spawn below.
    unsafe {
        command.pre_exec(move || install_pipes(reads, writes));
    }
    let process = command.spawn()?;

    let sender = pipe::Sender::from_owned_fd(OwnedFd::from(we_write))?;
    let receiver = pipe::Receiver::from_owned_fd(OwnedFd::from(we_read))?;
    Ok((Cdp::connect(sender, receiver), process))
}

/// Chromium reads commands from descriptor 3 and writes replies to descriptor 4.
fn install_pipes(reads: RawFd, writes: RawFd) -> io::Result<()> {
    let check = |fd: RawFd| if fd < 0 { Err(io::Error::last_os_error()) } else { Ok(fd) };
    // SAFETY: plain descriptor calls on descriptors this process owns. Moving both out of the way
    // first keeps the first `dup2` from closing the second one's source.
    unsafe {
        let reads = check(libc::fcntl(reads, libc::F_DUPFD_CLOEXEC, 10))?;
        let writes = check(libc::fcntl(writes, libc::F_DUPFD_CLOEXEC, 10))?;
        check(libc::dup2(reads, 3))?;
        check(libc::dup2(writes, 4))?;
    }
    Ok(())
}

fn find_executable() -> Result<PathBuf> {
    if let Some(path) = env::var_os("EVERYTEST_CHROMIUM") {
        return Ok(path.into());
    }
    downloaded_shell()
        .into_iter()
        .chain(SYSTEM.iter().map(PathBuf::from))
        .find(|path| path.is_file())
        .ok_or_else(|| PluginError::invalid("no Chromium found; set EVERYTEST_CHROMIUM to its executable"))
}

const SYSTEM: &[&str] = &[
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
];

/// The newest headless shell Playwright users already have on disk.
fn downloaded_shell() -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    let cache = if cfg!(target_os = "macos") { "Library/Caches/ms-playwright" } else { ".cache/ms-playwright" };
    let mut builds: Vec<(u32, PathBuf)> = fs::read_dir(home.join(cache))
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let build = name.strip_prefix("chromium_headless_shell-")?.parse().ok()?;
            Some((build, entry.path()))
        })
        .collect();
    builds.sort_unstable();
    let (_, directory) = builds.pop()?;
    fs::read_dir(directory).ok()?.flatten().map(|e| e.path().join("chrome-headless-shell")).find(|p| p.is_file())
}
