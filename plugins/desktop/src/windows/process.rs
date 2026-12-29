//! Starting an app so that it does not bother whoever sits there, and noticing how it ends.

use std::{
    collections::BTreeMap,
    env,
    ffi::{OsStr, OsString, c_void},
    fs::File,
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
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_PROCESS_ID_LIST,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
                QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
            },
            Threading::{
                CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetExitCodeProcess,
                PROCESS_INFORMATION, ResumeThread, STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOW,
            },
        },
        UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
    },
    core::{PCWSTR, PWSTR},
};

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
        let mut started = PROCESS_INFORMATION::default();
        // SAFETY: all texts end in a zero and outlive the call, the environment in two. Both handles are ours to close.
        let (process, thread) = unsafe {
            CreateProcessW(
                PCWSTR(program.as_ptr()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                true,
                CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
                Some(environment.as_ptr().cast()),
                PCWSTR(directory.as_ptr()),
                &raw const about,
                &raw mut started,
            )?;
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
    let all: BTreeMap<_, _> =
        env::vars_os().chain(given).map(|(name, value)| (name.to_ascii_uppercase(), (name, value))).collect();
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
