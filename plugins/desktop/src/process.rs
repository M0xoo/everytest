//! Starting an app so that it does not bother whoever sits there, and noticing how it ends.

use std::{
    collections::{HashMap, HashSet},
    ffi::CString,
    fs::File,
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, process::ExitStatusExt},
    },
    path::Path,
    process::{ExitStatus, Stdio},
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    process::{Child, Command},
    time::{Instant, sleep},
};

use crate::{dialog, start::Start};

/// How long the system may take until the program of an app runs.
const RUNS_WITHIN: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_millis(5);
const ALL_PIDS: u32 = 1;

/// For apps that are made with AppKit. They would open what was open before, and those that end with their last window would do
/// so as soon as a dialog closes, as no window of a hidden app counts.
const FOR_APPKIT: &[&str] = &["-ApplePersistenceIgnoreState", "YES", "-NSTerminateAfterLastWindowClosedDelay", "1e9"];

unsafe extern "C" {
    fn proc_listpidspath(
        kind: u32,
        about: u32,
        path: *const libc::c_char,
        flags: u32,
        pids: *mut libc::c_void,
        size: libc::c_int,
    ) -> libc::c_int;
}

/// The signals of an app that made a mistake, unlike those that others send it to end it.
const CRASHES: &[i32] = &[libc::SIGILL, libc::SIGTRAP, libc::SIGABRT, libc::SIGFPE, libc::SIGBUS, libc::SIGSEGV, libc::SIGSYS];

pub struct Process {
    pub pid: i32,
    /// As macOS calls it.
    pub name: Mutex<String>,
    kind: Kind,
    has_crashed: AtomicBool,
}

enum Kind {
    Child(Mutex<Child>),
    /// The system started it, and tells here when it ends.
    Watched {
        queue: OwnedFd,
        ended: Mutex<Option<ExitStatus>>,
    },
}

impl Process {
    pub async fn start(start: &Start<'_>) -> Result<Self> {
        if start.app.is_dir() { Self::open(start).await } else { Self::spawn(start) }
    }

    fn new(start: &Start<'_>, pid: i32, kind: Kind) -> Self {
        let name = start.app.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Self { pid, name: Mutex::new(name), kind, has_crashed: AtomicBool::new(false) }
    }

    fn spawn(start: &Start<'_>) -> Result<Self> {
        let told = |error| PluginError::invalid(format!("cannot start {}: {error}", start.app.display()));
        let out = File::create(start.log).map_err(told)?;
        let child = Command::new(start.app)
            .args(start.args)
            .envs(start.env)
            .current_dir(start.directory)
            .stdin(Stdio::null())
            .stdout(out.try_clone().map_err(told)?)
            .stderr(out)
            .kill_on_drop(true)
            .spawn()
            .map_err(told)?;
        let pid = child.id().and_then(|pid| i32::try_from(pid).ok());
        let pid = pid.ok_or_else(|| PluginError::closed("the app ended at once"))?;
        Ok(Self::new(start, pid, Kind::Child(Mutex::new(child))))
    }

    /// Another instance of an app, never in front: one that somebody uses stays as it is.
    async fn open(start: &Start<'_>) -> Result<Self> {
        if !start.shown && start.app.join("Contents/Frameworks/Electron Framework.framework").exists() {
            return Err(PluginError::invalid(
                "an Electron app shows its windows by itself; `_electron.launch()` tests it out of sight, and \
                 desktopOptions: { shown: true } lets it onto the screen, where it may take the focus",
            ));
        }
        // The system answers with the real path of a file.
        let told = |error: io::Error| PluginError::invalid(format!("cannot start {}: {error}", start.app.display()));
        File::create(start.log).map_err(told)?;
        let log = start.log.canonicalize().map_err(told)?;
        let mut command = Command::new("/usr/bin/open");
        command
            .args(["-n", "-g"])
            .args((!start.shown).then_some("-j"))
            .arg("-a")
            .arg(start.app)
            .arg("--stdout")
            .arg(&log)
            .arg("--stderr")
            .arg(&log);
        for (name, value) in start.env {
            command.arg("--env").arg(format!("{name}={value}"));
        }
        command.arg("--args").args(start.args);
        if is_appkit(start.app).await {
            command.args(FOR_APPKIT);
        }
        let answer = command.stdin(Stdio::null()).output().await.map_err(told)?;
        if !answer.status.success() {
            return Err(told(io::Error::other(String::from_utf8_lossy(&answer.stderr).trim().to_owned())));
        }
        let end = Instant::now() + RUNS_WITHIN;
        loop {
            // Nobody else has that file open.
            if let Some(pid) = writer_of(&log).map_err(told)? {
                let queue = watch(pid).map_err(|_| PluginError::closed("the app ended at once"))?;
                return Ok(Self::new(start, pid, Kind::Watched { queue, ended: Mutex::default() }));
            }
            if Instant::now() >= end {
                return Err(PluginError::timeout(format!("{} did not start", start.app.display())));
            }
            sleep(PAUSE).await;
        }
    }

    pub fn ended(&self) -> Option<ExitStatus> {
        let status = self.status()?;
        if status.signal().is_some_and(|signal| CRASHES.contains(&signal)) && !self.has_crashed.swap(true, Ordering::Relaxed) {
            dialog::ignore(&self.name.lock().unwrap());
        }
        Some(status)
    }

    fn status(&self) -> Option<ExitStatus> {
        match &self.kind {
            Kind::Child(child) => child.lock().unwrap().try_wait().ok().flatten(),
            Kind::Watched { queue, ended } => {
                let mut ended = ended.lock().unwrap();
                if ended.is_none() {
                    *ended = ending(queue);
                }
                *ended
            }
        }
    }

    pub fn signal(&self, signal: i32) {
        if self.ended().is_none() {
            // SAFETY: only sends a signal, to a process that has not ended.
            unsafe { libc::kill(self.pid, signal) };
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.signal(libc::SIGKILL);
    }
}

async fn is_appkit(app: &Path) -> bool {
    let about = async |name| {
        let mut command = Command::new("/usr/bin/plutil");
        command.args(["-extract", name, "raw"]).arg(app.join("Contents/Info.plist"));
        let answer = command.output().await.ok().filter(|answer| answer.status.success())?;
        String::from_utf8(answer.stdout.trim_ascii().to_vec()).ok()
    };
    match about("NSPrincipalClass").await {
        // Electron starts from a class of its own, and hands all arguments to the app.
        Some(class) => class.ends_with("Application") && class != "AtomApplication",
        None => {
            const SWIFT_UI: &[u8] = b"/SwiftUI.framework/";
            let program = app.join("Contents/MacOS").join(about("CFBundleExecutable").await.unwrap_or_default());
            let program = tokio::fs::read(program).await.unwrap_or_default();
            program.windows(SWIFT_UI.len()).any(|part| part == SWIFT_UI)
        }
    }
}

fn writer_of(file: &Path) -> io::Result<Option<i32>> {
    let path = CString::new(file.as_os_str().as_bytes())?;
    let mut pids = [0_i32; 16];
    let size = libc::c_int::try_from(size_of_val(&pids)).unwrap_or_default();
    // SAFETY: the path ends in a zero, and no more than `size` bytes are written to `pids`.
    let written = unsafe { proc_listpidspath(ALL_PIDS, 0, path.as_ptr(), 0, pids.as_mut_ptr().cast(), size) };
    let count = usize::try_from(written).map_err(|_| io::Error::last_os_error())? / size_of::<i32>();
    Ok(pids[..count].iter().copied().find(|pid| *pid != 0))
}

/// A queue that hears when a process ends.
fn watch(pid: i32) -> io::Result<OwnedFd> {
    // SAFETY: the new descriptor is ours to close.
    let queue = unsafe {
        let queue = libc::kqueue();
        if queue < 0 {
            return Err(io::Error::last_os_error());
        }
        OwnedFd::from_raw_fd(queue)
    };
    let wanted = libc::kevent {
        ident: usize::try_from(pid).unwrap_or_default(),
        filter: libc::EVFILT_PROC,
        flags: libc::EV_ADD | libc::EV_ONESHOT,
        fflags: libc::NOTE_EXIT | libc::NOTE_EXITSTATUS,
        data: 0,
        udata: ptr::null_mut(),
    };
    // SAFETY: reads one event and writes none.
    let answer = unsafe { libc::kevent(queue.as_raw_fd(), &raw const wanted, 1, ptr::null_mut(), 0, ptr::null()) };
    if answer < 0 { Err(io::Error::last_os_error()) } else { Ok(queue) }
}

fn ending(queue: &OwnedFd) -> Option<ExitStatus> {
    let at_once = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: an event is numbers and a pointer that nobody follows, and one is all that is written.
    let (count, event) = unsafe {
        let mut event: libc::kevent = std::mem::zeroed();
        (libc::kevent(queue.as_raw_fd(), ptr::null(), 0, &raw mut event, 1, &raw const at_once), event)
    };
    (count > 0).then(|| ExitStatus::from_raw(i32::try_from(event.data).unwrap_or_default()))
}

/// Looks again and again for the process that runs a program, and only once at each that has been there for a while.
pub struct Finder {
    program: &'static str,
    found: Option<i32>,
    /// Since when each process is known.
    others: HashMap<i32, Instant>,
}

impl Finder {
    /// A process can begin as another program.
    const SETTLES_WITHIN: Duration = Duration::from_secs(1);

    pub fn new(program: &'static str) -> Self {
        Self { program, found: None, others: HashMap::new() }
    }

    pub fn find(&mut self) -> Option<i32> {
        if self.found.is_some_and(|pid| self.is_it(pid)) {
            return self.found;
        }
        let pids = all_processes();
        self.others.retain(|pid, _| pids.contains(pid));
        let now = Instant::now();
        self.found = pids.into_iter().find(|pid| {
            let since = *self.others.entry(*pid).or_insert(now);
            now - since < Self::SETTLES_WITHIN && self.is_it(*pid)
        });
        self.found
    }

    fn is_it(&self, pid: i32) -> bool {
        let mut path = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: it writes no more than the size it is given, and answers how many letters there are.
        let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), libc::PROC_PIDPATHINFO_MAXSIZE as u32) };
        usize::try_from(length).is_ok_and(|length| &path[..length] == self.program.as_bytes())
    }
}

fn all_processes() -> HashSet<i32> {
    let mut pids = vec![0_i32; 8192];
    let size = libc::c_int::try_from(size_of_val(&*pids)).unwrap_or_default();
    // SAFETY: it writes no more than the size it is given, and answers how many there are.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
    pids.truncate(usize::try_from(count).unwrap_or_default());
    pids.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::Finder;
    use std::{
        process::{Command, Stdio},
        thread,
        time::Duration,
    };

    #[test]
    fn finds_a_program_that_starts_ends_and_starts_again() {
        // Nearly nobody else runs it, and it waits as nobody reads what it writes.
        const YES: &str = "/usr/bin/yes";
        let mut finder = Finder::new(YES);
        finder.find();
        thread::sleep(Finder::SETTLES_WITHIN);
        for _ in 0..2 {
            let mut child = Command::new(YES).stdout(Stdio::piped()).spawn().unwrap();
            let pid = i32::try_from(child.id()).unwrap();
            let is_found = (0..200).any(|_| {
                thread::sleep(Duration::from_millis(1));
                finder.find() == Some(pid)
            });
            child.kill().unwrap();
            child.wait().unwrap();
            assert!(is_found);
            assert_ne!(finder.find(), Some(pid));
        }
    }
}
