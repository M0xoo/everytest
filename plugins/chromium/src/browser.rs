//! Finding, launching and stopping Chromium.

use std::{
    collections::BTreeMap,
    env, fs, io,
    net::Ipv4Addr,
    os::fd::{AsRawFd, OwnedFd, RawFd},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    net::{TcpStream, unix::pipe},
    process::{Child, Command},
    sync::Mutex,
    time::{sleep, timeout},
};

use crate::{
    cdp::Cdp,
    electron::{Electron, Main},
    socket::Remote,
};

#[cfg(target_os = "linux")]
use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};

const PIPE: &str = "--remote-debugging-pipe";

const FLAGS: &[&str] = &[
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
];

const HEADLESS_FLAGS: &[&str] = &[
    "--headless",
    "--hide-scrollbars",
    "--mute-audio",
    "--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4",
];

/// A server that requests go through.
#[derive(Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proxy {
    pub server: String,
    /// Domains that are asked directly, separated by commas.
    #[serde(default)]
    bypass: String,
    pub username: Option<String>,
    #[serde(default)]
    pub password: String,
}

impl Proxy {
    /// Chromium would leave out this computer on its own.
    pub fn bypassed(&self) -> String {
        const LOOPBACK: &str = "<-loopback>";
        match self.bypass.as_str() {
            "" => LOOPBACK.to_owned(),
            bypass if bypass.contains(LOOPBACK) => bypass.to_owned(),
            bypass => format!("{LOOPBACK},{bypass}"),
        }
    }
}

/// Which browser it is and how it is started.
#[derive(Clone, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Launch {
    /// A browser as its maker calls it, such as `chrome` or `msedge-beta`; `chromium` for the one with all its features.
    channel: Option<String>,
    pub executable: Option<PathBuf>,
    pub headed: bool,
    pub args: Vec<String>,
    pub proxy: Option<Proxy>,
    /// The folder where it keeps what sites store, instead of one that goes with it.
    profile: Option<PathBuf>,
    /// It runs already, and this is where.
    remote: Option<Remote>,
    /// It is an app made with Electron.
    electron: Option<Electron>,
    /// One session gets the browser as a whole. Launches with different numbers have nothing to do with each other.
    pub number: Option<u64>,
    /// Others use it too, and what they do in it is none of our business.
    pub is_public: bool,
    /// Tells it from others that are started the same way.
    start: Option<u64>,
    /// Which of our own flags to leave out.
    ignored: Ignored,
    /// Replaces our own environment.
    pub env: Option<BTreeMap<String, String>>,
}

#[derive(Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(untagged)]
enum Ignored {
    All(bool),
    Some(Vec<String>),
}

impl Default for Ignored {
    fn default() -> Self {
        Self::All(false)
    }
}

impl Launch {
    /// Whether it opens the pages it has to have on its own.
    pub fn has_own_pages(&self) -> bool {
        self.remote.is_some() || self.electron.is_some()
    }

    /// The port on which others can join it, if a flag says which.
    fn port(&self) -> Option<u16> {
        let port = self.args.iter().rev().find_map(|flag| flag.strip_prefix("--remote-debugging-port="))?;
        port.parse().ok().filter(|port| *port != 0)
    }

    /// Where the browser puts its temporary files.
    fn temporary(&self) -> PathBuf {
        let own = || env::var_os("TMPDIR").map(PathBuf::from);
        let given = self.env.as_ref().map_or_else(own, |env| env.get("TMPDIR").map(PathBuf::from));
        given.filter(|folder| !folder.as_os_str().is_empty()).unwrap_or_else(|| "/tmp".into())
    }

    /// `room` is how many bytes are free for its temporary files, if that matters.
    fn flags(&self, room: Option<u64>) -> Vec<String> {
        let is_kept = |flag: &str| match &self.ignored {
            Ignored::All(all) => !all || flag == PIPE,
            Ignored::Some(flags) => !flags.iter().any(|ignored| ignored == flag),
        };
        let headless = if self.headed { &[] } else { HEADLESS_FLAGS };
        let shared: &[&str] = if room.is_some_and(|room| room >= ENOUGH_ROOM) { &[NO_DEV_SHM] } else { &[] };
        let own = [&[PIPE], FLAGS, headless, PLATFORM_FLAGS, shared].concat();
        let own = own.into_iter().filter(|flag| is_kept(flag)).map(ToOwned::to_owned);
        let more = env::var(MORE_FLAGS).unwrap_or_default();
        let mut flags: Vec<_> = own.chain(more.split_whitespace().map(ToOwned::to_owned)).collect();
        for flag in &self.args {
            // Chromium only heeds the last list of features.
            let lists = ["--disable-features=", "--enable-features=", "--blink-settings="];
            let list = lists.into_iter().find_map(|name| Some((name, flag.strip_prefix(name)?)));
            let known = list.and_then(|(name, more)| Some((flags.iter_mut().find(|flag| flag.starts_with(name))?, more)));
            match known {
                Some((known, more)) => *known = format!("{known},{more}"),
                None => flags.push(flag.clone()),
            }
        }
        if let Some(proxy) = &self.proxy {
            flags.push(format!("--proxy-server={}", proxy.server));
            flags.push(format!("--proxy-bypass-list={}", proxy.bypassed().replace(',', ";")));
        }
        flags
    }
}

/// Many Linux systems, containers above all, do not let Chromium build its sandbox. Other test tools leave it out too.
#[cfg(target_os = "linux")]
pub const PLATFORM_FLAGS: &[&str] = &["--no-sandbox"];
#[cfg(not(target_os = "linux"))]
pub const PLATFORM_FLAGS: &[&str] = &[];

/// Has the browser keep what its processes share with its temporary files. Some pages are much slower in /dev/shm.
const NO_DEV_SHM: &str = "--disable-dev-shm-usage";

/// How many bytes have to be free for that, as a browser that finds no more room ends. 280 tests of a large project took
/// 840 MB, with four at once.
const ENOUGH_ROOM: u64 = 2 << 30;

/// With fewer bytes than this left, no more sessions begin in a browser that needs them.
const LITTLE_ROOM: u64 = ENOUGH_ROOM / 4;

/// How many bytes are free in `folder`, where the browser has a choice.
#[cfg(target_os = "linux")]
fn room_in(folder: &Path) -> Option<u64> {
    let folder = CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut found = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path ends with a zero, and what is found is only read when the call has filled it in.
    let found = unsafe {
        if libc::statvfs(folder.as_ptr(), found.as_mut_ptr()) != 0 {
            return None;
        }
        found.assume_init()
    };
    Some(found.f_bavail * found.f_frsize)
}

#[cfg(not(target_os = "linux"))]
fn room_in(_: &Path) -> Option<u64> {
    None
}

/// More flags for the browser, separated by spaces.
const MORE_FLAGS: &str = "EVERYTEST_CHROMIUM_FLAGS";

pub struct Browser {
    pub cdp: Arc<Cdp>,
    /// Nothing for a browser that somebody else started.
    process: Option<Process>,
    /// What an app made with Electron runs its own scripts in.
    pub main: Option<Main>,
    /// Where its processes keep what they share, and why, for a trace.
    pub shared_memory: Option<Value>,
    /// The folder that has to have room for what they share.
    pub fills: Option<PathBuf>,
}

/// Whether what a browser shares may soon not fit in `folder`.
pub fn is_filling(folder: &Path) -> bool {
    room_in(folder).is_some_and(|room| room < LITTLE_ROOM)
}

struct Process {
    child: Mutex<Child>,
    profile: PathBuf,
    /// The profile stays when the browser ends.
    is_kept: bool,
}

/// How long a browser may take to write down what it has to keep.
const FAREWELL: Duration = Duration::from_secs(10);

/// How long a browser may take to end when it has unlocked its profile, and an app made with Electron when its own code is over.
/// macOS may hold them for 15 seconds.
const LAST_BREATH: Duration = Duration::from_secs(2);

/// How long a browser may take to open the port it was given.
const OPENING: Duration = Duration::from_secs(5);

/// How long a browser may take to say where it can be joined.
const ANNOUNCEMENT: Duration = Duration::from_secs(30);

impl Browser {
    pub async fn launch(launch: &Launch) -> Result<Self> {
        if let Some(remote) = &launch.remote {
            return Ok(Self { cdp: remote.connect().await?, process: None, main: None, shared_memory: None, fills: None });
        }
        if let Some(electron) = &launch.electron {
            let (cdp, main, child) = electron.start(launch).await?;
            let process = Process { child: Mutex::new(child), profile: PathBuf::new(), is_kept: true };
            return Ok(Self { cdp, process: Some(process), main: Some(main), shared_memory: None, fills: None });
        }
        static LAUNCHED: AtomicUsize = AtomicUsize::new(0);
        let executable = launch.executable()?;
        let number = LAUNCHED.fetch_add(1, Ordering::Relaxed);
        let own = || env::temp_dir().join(format!("everytest-chromium-{}-{number}", std::process::id()));
        let profile = launch.profile.clone().unwrap_or_else(own);
        fs::create_dir_all(&profile).map_err(PluginError::internal)?;
        let folder = launch.temporary();
        let room = room_in(&folder);
        let flags = launch.flags(room);
        let fills = room.filter(|_| flags.iter().any(|flag| flag == NO_DEV_SHM)).map(|_| folder.clone());
        let shared_memory = room.map(|room| {
            let place = fills.as_deref().unwrap_or(Path::new("/dev/shm"));
            json!({ "sharedMemory": place, "temporaryFolder": folder, "freeMegabytes": room >> 20 })
        });
        let (cdp, mut child) = spawn(&executable, launch, flags, &profile)
            .map_err(|e| PluginError::internal(format!("{}: {e}", executable.display())))?;
        if let Some(port) = launch.port() {
            // It answers us before others can join it, who may try to at once.
            let opened = async {
                while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.is_err() {
                    sleep(Duration::from_millis(2)).await;
                }
            };
            // One that cannot have the port runs without it.
            tokio::select! {
                () = opened => {}
                _ = child.wait() => {}
                () = sleep(OPENING) => {}
            }
        }
        let process = Process { child: Mutex::new(child), profile, is_kept: launch.profile.is_some() };
        Ok(Self { cdp, process: Some(process), main: None, shared_memory, fills })
    }

    /// Where others can join it, and the number of its process.
    pub async fn endpoint(&self) -> Result<(String, Option<u32>)> {
        let private = || PluginError::invalid("nobody else can join this browser");
        let Process { child, profile, .. } = self.process.as_ref().ok_or_else(private)?;
        let file = profile.join("DevToolsActivePort");
        let written = async {
            loop {
                // Its second line comes last.
                if let Ok(text) = fs::read_to_string(&file)
                    && let Some((port, path)) = text.split_once('\n')
                    && !path.is_empty()
                {
                    return format!("ws://127.0.0.1:{port}{path}");
                }
                sleep(Duration::from_millis(2)).await;
            }
        };
        let late = |_| PluginError::timeout("the browser did not say where it can be joined");
        let address = timeout(ANNOUNCEMENT, written).await.map_err(late)?;
        Ok((address, child.lock().await.id()))
    }

    /// The number of its process.
    pub async fn number(&self) -> Option<u32> {
        self.process.as_ref()?.child.lock().await.id()
    }

    pub async fn stop(&self) {
        let Some(Process { child, profile, is_kept }) = &self.process else { return self.cdp.hang_up() };
        let mut child = child.lock().await;
        if *is_kept {
            let patience = match &self.main {
                Some(main) => {
                    let _ = timeout(FAREWELL, main.quit()).await;
                    LAST_BREATH
                }
                None => {
                    drop(self.cdp.send(None, "Browser.close", json!({})));
                    tokio::select! {
                        _ = child.wait() => LAST_BREATH,
                        patience = unlocks(profile) => patience,
                    }
                }
            };
            let _ = timeout(patience, child.wait()).await;
        }
        // Killing it fails only when it is already gone.
        let _ = child.kill().await;
        if !is_kept {
            let _ = fs::remove_dir_all(profile);
        }
    }
}

/// Waits until a browser that ends unlocks its profile. It writes down the last a moment later. Answers how long it may take for
/// that and to end.
async fn unlocks(profile: &Path) -> Duration {
    let lock = profile.join("SingletonLock");
    if !lock.is_symlink() {
        return FAREWELL;
    }
    let unlocked = async {
        while lock.is_symlink() {
            sleep(Duration::from_millis(5)).await;
        }
    };
    let _ = timeout(FAREWELL, unlocked).await;
    LAST_BREATH
}

fn spawn(executable: &Path, launch: &Launch, flags: Vec<String>, profile: &Path) -> io::Result<(Arc<Cdp>, Child)> {
    let (browser_reads, we_write) = io::pipe()?;
    let (we_read, browser_writes) = io::pipe()?;
    let (reads, writes) = (browser_reads.as_raw_fd(), browser_writes.as_raw_fd());

    let mut command = Command::new(executable);
    command
        .args(flags)
        .arg(format!("--user-data-dir={}", profile.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    if let Some(env) = &launch.env {
        command.env_clear().envs(env);
    }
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

impl Launch {
    /// What the browser says when it does not start at all, such as the library it misses.
    pub async fn trouble(&self) -> Option<PluginError> {
        if self.has_own_pages() {
            return None;
        }
        let executable = self.executable().ok()?;
        let said = Command::new(executable).arg("--version").stdin(Stdio::null()).output().await.ok()?;
        if said.status.success() {
            return None;
        }
        let said = String::from_utf8_lossy(&said.stderr);
        let help = if said.contains("shared libraries") { "; `npx playwright install-deps chromium` installs them" } else { "" };
        Some(PluginError::internal(format!("the browser does not start: {}{help}", said.trim())))
    }

    fn executable(&self) -> Result<PathBuf> {
        let missing = |what: String| PluginError::invalid(format!("{what}; set EVERYTEST_CHROMIUM to the browser to use"));
        if let Some(executable) = &self.executable {
            return Ok(executable.clone());
        }
        if let Some(channel) = self.channel.as_deref().filter(|channel| *channel != "chromium") {
            let known = places(channel).ok_or_else(|| missing(format!("there is no browser called \"{channel}\"")))?;
            let found = known.iter().map(PathBuf::from).find(|path| path.is_file());
            return found.ok_or_else(|| missing(format!("\"{channel}\" is not installed at {}", known.join(" or "))));
        }
        if let Some(path) = env::var_os("EVERYTEST_CHROMIUM") {
            return Ok(path.into());
        }
        let needs_all = self.headed || self.channel.is_some();
        let shell =
            if needs_all { None } else { downloaded("chromium_headless_shell-", &["chrome-headless-shell", "headless_shell"]) };
        let whole = || downloaded("chromium-", &["Google Chrome for Testing", "Chromium", "chrome"]);
        let installed = ["chrome", "chromium"].into_iter().flat_map(|name| places(name).unwrap_or_default());
        let found = shell.or_else(whole).or_else(|| installed.map(PathBuf::from).find(|path| path.is_file()));
        let download = if needs_all { "chromium" } else { "chromium-headless-shell" };
        // Linux servers do not have the libraries of a browser either.
        let libraries = if cfg!(target_os = "linux") { "--with-deps " } else { "" };
        found.ok_or_else(|| {
            missing(format!(
                "there is no browser yet; `npx playwright install {libraries}{download}` downloads one, or install Google Chrome"
            ))
        })
    }
}

/// Where the system keeps a browser.
fn places(channel: &str) -> Option<Vec<String>> {
    let (name, variant) = channel.split_once('-').unwrap_or((channel, ""));
    let title = match variant {
        "" => "",
        "beta" => " Beta",
        "dev" => " Dev",
        "canary" => " Canary",
        _ => return None,
    };
    let (mac, linux): (_, &[&str]) = match name {
        "chrome" => ("Google Chrome", &["/opt/google/chrome", "/usr/bin/google-chrome"]),
        "msedge" => ("Microsoft Edge", &["/opt/microsoft/msedge", "/usr/bin/microsoft-edge"]),
        "chromium" => ("Chromium", &["/usr/lib/chromium", "/usr/bin/chromium", "/usr/bin/chromium-browser"]),
        _ => return None,
    };
    if cfg!(target_os = "macos") {
        return Some(vec![format!("/Applications/{mac}{title}.app/Contents/MacOS/{mac}{title}")]);
    }
    let suffix = if variant.is_empty() { String::new() } else { format!("-{variant}") };
    let folder = format!("{}{suffix}/{name}", linux[0]);
    Some([folder].into_iter().chain(linux[1..].iter().map(|path| format!("{path}{suffix}"))).collect())
}

/// The newest build of a kind that Playwright users already have on disk.
fn downloaded(kind: &str, names: &[&str]) -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    let cache = if cfg!(target_os = "macos") { "Library/Caches/ms-playwright" } else { ".cache/ms-playwright" };
    let cache = env::var_os("PLAYWRIGHT_BROWSERS_PATH").map_or_else(|| home.join(cache), PathBuf::from);
    let mut builds: Vec<(u32, PathBuf)> = fs::read_dir(cache)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some((name.strip_prefix(kind)?.parse().ok()?, entry.path()))
        })
        .collect();
    builds.sort_unstable();
    builds.into_iter().rev().find_map(|(_, folder)| {
        let folders = fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path());
        folders
            .flat_map(|folder| {
                names.iter().flat_map(move |name| {
                    let app = folder.join(format!("{name}.app/Contents/MacOS/{name}"));
                    [folder.join(name), app]
                })
            })
            .find(|path| path.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_with_room_for_its_files_does_without_dev_shm() {
        assert!(Launch::default().flags(Some(ENOUGH_ROOM)).iter().any(|flag| flag == NO_DEV_SHM));
    }

    #[test]
    fn a_browser_with_little_room_for_its_files_uses_dev_shm() {
        assert!(Launch::default().flags(Some(ENOUGH_ROOM - 1)).iter().all(|flag| flag != NO_DEV_SHM));
    }

    /// How long the farewell takes of a browser that never ends, and unlocks its profile after `unlocks` if it does.
    async fn farewell(name: &str, unlocks: Option<Duration>) -> Duration {
        let profile = env::temp_dir().join(format!("everytest-farewell-{name}-{}", std::process::id()));
        let lock = profile.join("SingletonLock");
        fs::create_dir_all(&profile).unwrap();
        std::os::unix::fs::symlink("nobody-1", &lock).unwrap();
        let child = Command::new("sleep").arg("60").kill_on_drop(true).spawn().unwrap();
        let process = Process { child: Mutex::new(child), profile: profile.clone(), is_kept: true };
        let (cdp, _outgoing) = Cdp::new();
        let browser = Browser { cdp, process: Some(process), main: None, shared_memory: None, fills: None };
        if let Some(unlocks) = unlocks {
            tokio::spawn(async move {
                sleep(unlocks).await;
                fs::remove_file(lock)
            });
        }
        let start = tokio::time::Instant::now();
        browser.stop().await;
        fs::remove_dir_all(profile).unwrap();
        start.elapsed()
    }

    #[tokio::test]
    async fn a_browser_that_unlocked_its_profile_is_not_waited_for_much_longer() {
        let took = farewell("unlocks", Some(Duration::from_millis(300))).await;
        assert!(took >= LAST_BREATH && took < Duration::from_secs(5), "{took:?}");
    }

    #[tokio::test]
    async fn a_browser_that_keeps_its_profile_locked_has_all_the_time() {
        let took = farewell("locked", None).await;
        assert!(took >= FAREWELL, "{took:?}");
    }
}
