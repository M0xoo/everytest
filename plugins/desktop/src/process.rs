//! Starting an app so that it does not bother whoever sits there, and noticing how it ends.

use std::{
    collections::HashMap,
    env,
    ffi::CString,
    fs::{self, File},
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, fs::MetadataExt, process::ExitStatusExt},
    },
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    ptr,
    sync::Mutex,
    time::Duration,
};

use core_foundation::{
    base::{CFType, TCFType},
    boolean::CFBoolean,
    data::CFData,
    dictionary::CFDictionary,
    number::CFNumber,
    propertylist::{create_with_data, kCFPropertyListImmutable},
    string::CFString,
};
use everytest_plugin_sdk::{PluginError, Result, program};
use tokio::{
    process::{Child, Command},
    time::{Instant, sleep},
};

use crate::{crash, start::Start};

/// How long the system may take until the program of an app runs.
const RUNS_WITHIN: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_millis(5);
const ALL_PIDS: u32 = 1;

/// For apps that are made with AppKit. They would open what was open before, and those that end with their last window would do
/// so as soon as a dialog closes, as no window of a hidden app counts.
const FOR_APPKIT: &[&str] = &["-ApplePersistenceIgnoreState", "YES", "-NSTerminateAfterLastWindowClosedDelay", "1e9"];

const STARTER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>dev.everytest.start</string>
  <key>CFBundleExecutable</key><string>Start</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSUIElement</key>{agent}
</dict>
</plist>
"#;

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

pub struct Process {
    pub pid: i32,
    kind: Kind,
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

    fn spawn(start: &Start<'_>) -> Result<Self> {
        let told = |error| PluginError::invalid(format!("cannot start {}: {error}", start.app.display()));
        let out = File::create(start.log).map_err(told)?;
        let child = Command::new(env::current_exe().map_err(told)?)
            .args(crash::to_become(start.app, "")?)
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
        Ok(Self { pid, kind: Kind::Child(Mutex::new(child)) })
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
        let mut command = opening(start, &log)?;
        let answer = program::output(&mut command).await.map_err(told)?;
        if !answer.status.success() {
            return Err(told(io::Error::other(String::from_utf8_lossy(&answer.stderr).trim().to_owned())));
        }
        let end = Instant::now() + RUNS_WITHIN;
        loop {
            // Nobody else has that file open.
            if let Some(pid) = writer_of(&log).map_err(told)? {
                let queue = watch(pid).map_err(|_| PluginError::closed("the app ended at once"))?;
                return Ok(Self { pid, kind: Kind::Watched { queue, ended: Mutex::default() } });
            }
            if Instant::now() >= end {
                return Err(PluginError::timeout(format!("{} did not start", start.app.display())));
            }
            sleep(PAUSE).await;
        }
    }

    pub fn ended(&self) -> Option<ExitStatus> {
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

fn opening(start: &Start<'_>, log: &Path) -> Result<Command> {
    let told = |error: io::Error| PluginError::invalid(format!("cannot start {}: {error}", start.app.display()));
    let about = About::of(start.app).map_err(told)?;
    let mut command = Command::new("/usr/bin/open");
    command
        .args(["-n", "-g"])
        .args((!start.shown).then_some("-j"))
        .arg("-a")
        .arg(starter(about.is("LSUIElement")).map_err(told)?)
        .arg("--stdout")
        .arg(log)
        .arg("--stderr")
        .arg(log);
    let mut environment = about.environment();
    environment.extend(start.env.clone());
    for (name, value) in environment {
        command.arg("--env").arg(format!("{name}={value}"));
    }
    command
        .arg("--args")
        .args(crash::to_become(&about.program, &about.text("CFBundleIdentifier").unwrap_or_default())?)
        .args(start.args);
    if about.is_appkit() {
        command.args(FOR_APPKIT);
    }
    Ok(command)
}

/// An app that becomes another one. macOS only keeps those out of sight that it starts itself, and lets nobody but the app itself
/// say who hears of its crash.
fn starter(is_agent: bool) -> io::Result<PathBuf> {
    static MAKES: Mutex<()> = Mutex::new(());
    let _alone = MAKES.lock().unwrap();
    let program = env::current_exe()?;
    let about = program.metadata()?;
    let of_this_build = format!("everytest-desktop-{:x}-{:x}{:x}", about.len(), about.mtime(), about.mtime_nsec());
    let directory = env::temp_dir().join(of_this_build);
    let app = directory.join(if is_agent { "Agent.app" } else { "Start.app" });
    let is_whole = || app.join("Contents/MacOS/Start").exists() && app.join("Contents/Info.plist").exists();
    if is_whole() {
        return Ok(app);
    }
    let new = directory.join(format!("{}.new", std::process::id()));
    fs::create_dir_all(new.join("Contents/MacOS"))?;
    fs::copy(&program, new.join("Contents/MacOS/Start"))?;
    fs::write(new.join("Contents/Info.plist"), STARTER.replace("{agent}", if is_agent { "<true/>" } else { "<false/>" }))?;
    // macOS deletes temporary files one by one.
    let _ = fs::remove_dir_all(&app);
    let is_moved = fs::rename(&new, &app);
    // Another process may have been first.
    if is_whole() { Ok(app) } else { is_moved.map(|()| app) }
}

/// What an app says about itself.
struct About {
    program: PathBuf,
    known: CFDictionary,
}

impl About {
    fn of(app: &Path) -> io::Result<Self> {
        let list = CFData::from_buffer(&fs::read(app.join("Contents/Info.plist"))?);
        let (list, _) = create_with_data(list, kCFPropertyListImmutable).map_err(|error| io::Error::other(error.to_string()))?;
        // SAFETY: it was created for us.
        let known = unsafe { CFType::wrap_under_create_rule(list) }.downcast_into::<CFDictionary>();
        let mut about = Self { program: PathBuf::new(), known: known.ok_or(io::ErrorKind::InvalidData)? };
        let name = about.text("CFBundleExecutable").ok_or_else(|| io::Error::other("it does not say which program it runs"))?;
        about.program = app.join("Contents/MacOS").join(name);
        Ok(about)
    }

    fn get(&self, name: &str) -> Option<CFType> {
        let value = *self.known.find(CFString::new(name).as_CFTypeRef())?;
        // SAFETY: the list has it, and what is kept counts as one more owner.
        Some(unsafe { CFType::wrap_under_get_rule(value) })
    }

    fn text(&self, name: &str) -> Option<String> {
        self.get(name)?.downcast::<CFString>().map(|text| text.to_string())
    }

    fn is(&self, name: &str) -> bool {
        let Some(value) = self.get(name) else { return false };
        let is_on = value.downcast::<CFBoolean>().map(bool::from);
        is_on
            .or_else(|| Some(value.downcast::<CFNumber>()?.to_i32()? != 0))
            .unwrap_or_else(|| matches!(self.text(name).as_deref(), Some("1" | "YES" | "true")))
    }

    /// What macOS adds to its environment.
    fn environment(&self) -> HashMap<String, String> {
        let Some(given) = self.get("LSEnvironment").and_then(|given| given.downcast::<CFDictionary>()) else {
            return HashMap::new();
        };
        let (names, values) = given.get_keys_and_values();
        // SAFETY: the list has them as long as it is there.
        let text = |text| unsafe { CFType::wrap_under_get_rule(text) }.downcast::<CFString>().map(|text| text.to_string());
        names.into_iter().zip(values).filter_map(|(name, value)| Some((text(name)?, text(value)?))).collect()
    }

    fn is_appkit(&self) -> bool {
        const SWIFT_UI: &[u8] = b"/SwiftUI.framework/";
        match self.text("NSPrincipalClass") {
            // Electron starts from a class of its own, and hands all arguments to the app.
            Some(class) => class.ends_with("Application") && class != "AtomApplication",
            None => fs::read(&self.program).unwrap_or_default().windows(SWIFT_UI.len()).any(|part| part == SWIFT_UI),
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
