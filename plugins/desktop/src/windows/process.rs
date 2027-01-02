//! Starting an app so that it does not bother whoever sits there, and noticing how it ends.

use std::{
    collections::BTreeMap,
    env,
    ffi::{OsStr, OsString, c_void},
    fs::{self, File},
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
};

use everytest_plugin_sdk::{PluginError, Result};
use windows::{
    Win32::{
        Foundation::{HANDLE, HANDLE_FLAG_INHERIT, STILL_ACTIVE, SetHandleInformation},
        Security::{
            AppLocker::{
                SAFER_COMPUTE_TOKEN_FROM_LEVEL_FLAGS, SAFER_LEVEL_OPEN, SAFER_LEVELID_NORMALUSER, SAFER_SCOPEID_USER,
                SaferCloseLevel, SaferComputeTokenFromLevel, SaferCreateLevel,
            },
            SAFER_LEVEL_HANDLE,
        },
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PRIORITY_CLASS,
                JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList,
                JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
            },
            Threading::{
                CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, CreateProcessW,
                GetExitCodeProcess, GetPriorityClass, NORMAL_PRIORITY_CLASS, OpenProcess, PROCESS_INFORMATION,
                PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, ResumeThread,
                STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOW,
            },
        },
        UI::{Shell::IsUserAnAdmin, WindowsAndMessaging::SW_SHOWNOACTIVATE},
    },
    core::{PCWSTR, PWSTR},
};

use super::hidden;
use crate::start::Start;

/// More processes than an app has.
const MOST_PROCESSES: usize = 256;

pub struct Process {
    process: OwnedHandle,
    /// The app and all that it starts. They end with us.
    job: OwnedHandle,
}

#[repr(C)]
struct Processes {
    list: JOBOBJECT_BASIC_PROCESS_ID_LIST,
    more: [usize; MOST_PROCESSES],
}

pub fn handle(of: &impl AsRawHandle) -> HANDLE {
    HANDLE(of.as_raw_handle())
}

pub fn size_of_it<T>(_: &T) -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or_default()
}

/// Whether pages in the app are shown by WebView2, as in those made with Tauri.
fn has_browser(app: &Path) -> bool {
    let beside = ["WebView2Loader.dll", "Microsoft.Web.WebView2.Core.dll"];
    if beside.iter().any(|library| app.with_file_name(library).exists()) {
        return true;
    }
    // What looks for the browser is often a part of the program itself.
    let name: Vec<u8> = "EmbeddedBrowserWebView".encode_utf16().flat_map(u16::to_le_bytes).collect();
    fs::read(app).is_ok_and(|program| program.windows(name.len()).any(|part| part == name))
}

pub fn is_browser(process: u32) -> bool {
    let mut path = [0_u16; 1024];
    let mut length = 1024;
    // SAFETY: no more is written than there is room for, and the new handle is ours to close.
    let is_known = unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else { return false };
        let process = OwnedHandle::from_raw_handle(process.0);
        QueryFullProcessImageNameW(handle(&process), PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &raw mut length).is_ok()
    };
    is_known && String::from_utf16_lossy(&path[..length as usize]).ends_with("\\msedgewebview2.exe")
}

pub static FOLDER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn browser_folder() -> io::Result<std::path::PathBuf> {
    Ok(hidden::folder()?.join(FOLDER.load(std::sync::atomic::Ordering::Relaxed).to_string()))
}

/// The rights of a normal user, where this process has those of an administrator. For one, Windows starts the browser of an
/// app on the desktop that people see, where it cannot draw into a window on another.
fn normal_user() -> io::Result<Option<OwnedHandle>> {
    let (mut level, mut user) = (SAFER_LEVEL_HANDLE::default(), HANDLE::default());
    // SAFETY: only writes the two handles. The level is closed here, and the new token is ours to close.
    unsafe {
        if !IsUserAnAdmin().as_bool() {
            return Ok(None);
        }
        SaferCreateLevel(SAFER_SCOPEID_USER, SAFER_LEVELID_NORMALUSER, SAFER_LEVEL_OPEN, &raw mut level, None)?;
        let is_made = SaferComputeTokenFromLevel(level, None, &raw mut user, SAFER_COMPUTE_TOKEN_FROM_LEVEL_FLAGS(0), None);
        SaferCloseLevel(level)?;
        is_made?;
        Ok(Some(OwnedHandle::from_raw_handle(user.0)))
    }
}

impl Process {
    pub fn start(start: &Start<'_>) -> Result<Self> {
        Self::run(start).map_err(|error| PluginError::invalid(format!("cannot start {}: {error}", start.app.display())))
    }

    fn run(start: &Start<'_>) -> io::Result<Self> {
        let (out, input) = (File::create(start.log)?, File::open("NUL")?);
        for file in [&out, &input] {
            // SAFETY: the file is open.
            unsafe { SetHandleInformation(handle(file), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)? };
        }
        let job = job()?;
        let mut about = STARTUPINFOW {
            // The first window comes up without the keyboard, whatever the app asks for.
            dwFlags: STARTF_USESHOWWINDOW | STARTF_USESTDHANDLES,
            wShowWindow: u16::try_from(SW_SHOWNOACTIVATE.0).unwrap_or_default(),
            hStdInput: handle(&input),
            hStdOutput: handle(&out),
            hStdError: handle(&out),
            ..STARTUPINFOW::default()
        };
        about.cb = size_of_it(&about);
        let program = wide(start.app);
        let mut line = wide(command_line(start.app, start.args));
        let environment = environment(start);
        let directory = wide(start.directory);
        let user = normal_user()?.filter(|_| has_browser(start.app));
        let (program, line) = (PCWSTR(program.as_ptr()), Some(PWSTR(line.as_mut_ptr())));
        let flags = CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW;
        let (environment, directory) = (Some(environment.as_ptr().cast()), PCWSTR(directory.as_ptr()));
        let (about, mut started) = (&raw const about, PROCESS_INFORMATION::default());
        let new = &raw mut started;
        // SAFETY: all texts end in a zero and outlive the call, the environment in two. Both handles are ours to close.
        let (process, thread) = unsafe {
            // Apps that ask for an administrator do not start as anyone else.
            let is_started = user.is_some_and(|user| {
                let user = Some(handle(&user));
                CreateProcessAsUserW(user, program, line, None, None, true, flags, environment, directory, about, new).is_ok()
            });
            if !is_started {
                CreateProcessW(program, line, None, None, true, flags, environment, directory, about, new)?;
            }
            (OwnedHandle::from_raw_handle(started.hProcess.0), OwnedHandle::from_raw_handle(started.hThread.0))
        };
        let app = Self { process, job };
        // SAFETY: all handles are open. It has not run yet, so nothing it starts can get away.
        unsafe {
            AssignProcessToJobObject(handle(&app.job), handle(&app.process))?;
            ResumeThread(handle(&thread));
        }
        Ok(app)
    }

    /// The app and all that it started, as far as they still run.
    pub fn ids(&self) -> Vec<u32> {
        let mut all = Processes { list: JOBOBJECT_BASIC_PROCESS_ID_LIST::default(), more: [0; MOST_PROCESSES] };
        let size = size_of_it(&all);
        let place = (&raw mut all).cast::<c_void>();
        // SAFETY: no more than `size` bytes are written, and the list goes on in `more`.
        let known = unsafe {
            if QueryInformationJobObject(Some(handle(&self.job)), JobObjectBasicProcessIdList, place, size, None).is_err() {
                return Vec::new();
            }
            let count = usize::try_from(all.list.NumberOfProcessIdsInList).unwrap_or_default().min(MOST_PROCESSES);
            let first = (&raw const all).byte_add(std::mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList));
            std::slice::from_raw_parts(first.cast::<usize>(), count).to_vec()
        };
        known.into_iter().filter_map(|id| u32::try_from(id).ok()).collect()
    }

    /// The exit code, once the app and all that it started are gone.
    pub fn ended(&self) -> Option<u32> {
        let mut code = 0;
        // SAFETY: the handle is open, and only the code is written.
        unsafe { GetExitCodeProcess(handle(&self.process), &raw mut code) }.ok()?;
        (code != STILL_ACTIVE.0.cast_unsigned() && self.ids().is_empty()).then_some(code)
    }

    /// The code that it ended with itself. What it started may go on.
    pub fn code(&self) -> Option<u32> {
        let mut code = 0;
        // SAFETY: the handle is open, and only the code is written.
        unsafe { GetExitCodeProcess(handle(&self.process), &raw mut code) }.ok()?;
        (code != STILL_ACTIVE.0.cast_unsigned()).then_some(code)
    }

    /// All of it gets its turn from now on.
    pub fn raise(&self) {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PRIORITY_CLASS;
        limits.BasicLimitInformation.PriorityClass = NORMAL_PRIORITY_CLASS.0;
        // SAFETY: the job is open, and `limits` is what this kind of information is made of.
        let _ = unsafe {
            let limits_at = (&raw const limits).cast();
            SetInformationJobObject(handle(&self.job), JobObjectExtendedLimitInformation, limits_at, size_of_it(&limits))
        };
    }

    /// How urgent each of its processes is.
    pub fn priorities(&self) -> Vec<u32> {
        let of = |id| unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
            let process = OwnedHandle::from_raw_handle(process.0);
            Some(GetPriorityClass(handle(&process)))
        };
        self.ids().into_iter().filter_map(of).collect()
    }

    pub fn is_done(&self) -> bool {
        self.code().is_some() && self.ids().into_iter().all(is_browser)
    }

    pub fn kill(&self) {
        // SAFETY: only ends processes that belong to the job.
        let _ = unsafe { TerminateJobObject(handle(&self.job), 1) };
    }
}

/// A group of processes that ends when its last handle is closed, also when we crash.
pub fn job() -> io::Result<OwnedHandle> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: the new handle is ours to close, and `limits` is what this kind of information is made of.
    unsafe {
        let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
        let limits_at = (&raw const limits).cast();
        SetInformationJobObject(handle(&job), JobObjectExtendedLimitInformation, limits_at, size_of_it(&limits))?;
        Ok(job)
    }
}

pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Our own variables and those of the test, sorted without regard to case, as Windows wants them.
fn environment(start: &Start<'_>) -> Vec<u16> {
    let given = start.env.iter().map(|(name, value)| (OsString::from(name), OsString::from(value)));
    // Two copies of an app cannot share what their browser keeps, and that of the person is not for tests.
    let browser = browser_folder().ok().map(|folder| ("WEBVIEW2_USER_DATA_FOLDER".into(), folder.into()));
    let all: BTreeMap<_, _> = browser
        .into_iter()
        .chain(env::vars_os())
        .chain(given)
        .map(|(name, value)| (name.to_ascii_uppercase(), (name, value)))
        .collect();
    let mut block = Vec::new();
    for (name, value) in all.into_values() {
        block.extend(name.encode_wide().chain([u16::from(b'=')]).chain(value.encode_wide()).chain([0]));
    }
    block.extend([0, 0]);
    block
}

fn command_line(app: &Path, args: &[String]) -> String {
    let app = format!("\"{}\"", app.display());
    std::iter::once(app).chain(args.iter().map(|argument| quoted(argument))).collect::<Vec<_>>().join(" ")
}

/// Programs split their command line themselves, nearly all by the same rules: a backslash only counts before a quote.
fn quoted(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '\n', '"']) {
        return argument.to_owned();
    }
    let mut text = String::from('"');
    let mut backslashes = 0;
    for letter in argument.chars() {
        if letter == '"' {
            text.extend(std::iter::repeat_n('\\', backslashes + 1));
        }
        backslashes = if letter == '\\' { backslashes + 1 } else { 0 };
        text.push(letter);
    }
    text.extend(std::iter::repeat_n('\\', backslashes));
    text.push('"');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_what_would_be_split() {
        assert_eq!(quoted("plain"), "plain");
        assert_eq!(quoted(r"C:\new\"), r"C:\new\");
        assert_eq!(quoted(""), r#""""#);
        assert_eq!(quoted("two words"), r#""two words""#);
        assert_eq!(quoted(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quoted(r"C:\my files\"), r#""C:\my files\\""#);
        assert_eq!(quoted(r#"a\"b c"#), r#""a\\\"b c""#);
    }
}
