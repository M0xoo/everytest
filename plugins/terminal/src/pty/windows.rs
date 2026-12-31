use std::{
    collections::{BTreeMap, HashMap},
    ffi::{OsStr, OsString, c_void},
    fs::OpenOptions,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    pin::pin,
    process::{self, ExitStatus},
    ptr,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    task::{Context, Poll, Waker},
    thread,
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    process::Command,
    sync::oneshot,
    time::{Instant, timeout_at},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE},
        System::{
            Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole, SetConsoleCtrlHandler},
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation, QueryInformationJobObject,
                SetInformationJobObject, TerminateJobObject,
            },
            Threading::{
                CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
                EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
                LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
            },
        },
    },
    core::{PCWSTR, PWSTR},
};

use super::{Echo, Line, Size, describe};

pub const SHELL: &str = "cmd.exe";

/// Windows starts the first two itself. The others are for its shell.
const PROGRAMS: [&str; 4] = ["exe", "com", "bat", "cmd"];

/// How long the last words of a program may take while others go on in its terminal. Windows passes on what was printed
/// some 60 times a second.
const LAST_WORDS: Duration = Duration::from_millis(100);

const KILLED: u32 = 128 + 9;
const TERMINATED: u32 = 128 + 15;

/// A command with the environment of the test.
pub fn command(line: &Line, directory: &Path, env: &HashMap<String, String>) -> io::Result<Command> {
    let mut command = match line {
        Line::Shell(line) => {
            let line = line.trim_end();
            if line.contains('\n') {
                return Err(io::Error::other("it takes a single line, so join the commands with &&"));
            }
            let mut shell = Command::new(find(SHELL, directory, env)?);
            shell.raw_arg(format!("/d /s /c \"{line}\""));
            shell
        }
        Line::Program(parts) => {
            let mut command = Command::new(find(parts.first().map_or("", String::as_str), directory, env)?);
            for part in &parts[1..] {
                command.raw_arg(quoted(part));
            }
            command
        }
    };
    command.current_dir(directory).env_clear().envs(env).creation_flags(CREATE_NO_WINDOW.0);
    Ok(command)
}

/// Takes a variable out of an environment, where `Path` and `PATH` are the same.
pub fn forget(env: &mut HashMap<String, String>, name: &str) {
    env.retain(|known, _| !known.eq_ignore_ascii_case(name));
}

/// Windows itself would look in our own folder and `PATH`, not in those of the test.
fn find(program: &str, directory: &Path, env: &HashMap<String, String>) -> io::Result<PathBuf> {
    let path = env.iter().find(|(name, _)| name.eq_ignore_ascii_case("PATH")).map_or("", |(_, path)| path);
    let folders = if program.contains(['/', '\\']) { vec![PathBuf::new()] } else { std::env::split_paths(path).collect() };
    for folder in folders {
        let place = directory.join(folder).join(program);
        let is_program = |name: &Path| {
            let kind = name.extension().unwrap_or_default();
            // The programs of the Microsoft Store are links that cannot be followed.
            PROGRAMS.iter().any(|known| kind.eq_ignore_ascii_case(known)) && name.symlink_metadata().is_ok()
        };
        let with = |kind: &&str| PathBuf::from(format!("{}.{kind}", place.display()));
        let Some(found) = std::iter::once(place.clone()).chain(PROGRAMS.iter().map(with)).find(|name| is_program(name)) else {
            continue;
        };
        if found.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("bat") || kind.eq_ignore_ascii_case("cmd")) {
            let error = format!("{} is a script for cmd.exe, so give the command as one text and not as a list", found.display());
            return Err(io::Error::other(error));
        }
        return Ok(found);
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "there is no such program"))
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

/// Our end of the terminal of a program, and the program with all that it started.
pub struct Pty {
    printed: NamedPipeServer,
    typed: NamedPipeServer,
    console: Console,
    group: Group,
    ended: OnceLock<Instant>,
}

/// Starts `command` in a new terminal.
pub fn start(mut command: Command, size: Size) -> io::Result<(Pty, Child)> {
    describe(&mut command);
    let (typed, input) = pipe(OpenOptions::new().read(true))?;
    let (printed, output) = pipe(OpenOptions::new().write(true))?;
    // SAFETY: both files are open. Windows makes handles of its own from them.
    let console = Console(Mutex::new(Some(unsafe { CreatePseudoConsole(coord(size)?, handle(&input), handle(&output), 0)? })));
    note(0, "console", now());
    let group = Group::new()?;
    group.end_with_us()?;
    let child = Child::start(&command, &console, &group)?;
    note(child.1, "started", now());
    Ok((Pty { printed, typed, console, group, ended: OnceLock::new() }, child))
}

/// Our end of a new pipe, and the other one. Those without a name cannot be waited for.
fn pipe(other: &OpenOptions) -> io::Result<(NamedPipeServer, std::fs::File)> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = format!(r"\\.\pipe\everytest-terminal-{}-{}", process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let ours = ServerOptions::new().first_pipe_instance(true).max_instances(1).create(&name)?;
    let theirs = other.open(name)?;
    // It is connected already, but reads nothing before it is told so.
    let Poll::Ready(connected) = pin!(ours.connect()).poll(&mut Context::from_waker(Waker::noop())) else {
        return Err(io::ErrorKind::NotConnected.into());
    };
    connected?;
    Ok((ours, theirs))
}

fn coord(size: Size) -> io::Result<COORD> {
    let side = |side: u16| i16::try_from(side).map_err(io::Error::other);
    Ok(COORD { X: side(size.columns)?, Y: side(size.rows)? })
}

fn handle(of: &impl AsRawHandle) -> HANDLE {
    HANDLE(of.as_raw_handle())
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn size_of_it<T>(_: &T) -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or_default()
}

impl Pty {
    /// Reads what is there. Nothing means that the terminal is closed.
    pub async fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            self.printed.readable().await?;
            match self.printed.try_read(buffer) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(0),
                result => return result,
            }
        }
    }

    /// What it printed before it ended. Windows only says that this was all when it closes the terminal, which would end
    /// programs that go on in the background.
    pub async fn read_last(&self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.group.is_empty() {
            self.console.close();
            return self.read(buffer).await;
        }
        let ended = *self.ended.get_or_init(Instant::now);
        timeout_at(ended + LAST_WORDS, self.read(buffer)).await.unwrap_or(Ok(0))
    }

    pub async fn write(&self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            self.typed.writable().await?;
            match self.typed.try_write(bytes) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                result => bytes = &bytes[result?..],
            }
        }
        Ok(())
    }

    /// Windows does not say whether the program shows what is typed, so the screen has to.
    pub fn echo(&self) -> Echo {
        Echo::Program
    }

    pub fn resize(&self, size: Size) -> io::Result<()> {
        if let Some(console) = *self.console.0.lock().unwrap() {
            // SAFETY: it is open until it is taken out of the lock.
            unsafe { ResizePseudoConsole(console, coord(size)?)? };
        }
        Ok(())
    }

    /// Does what comes closest to the signal of this name.
    pub fn signal(&self, name: &str) -> Result<()> {
        self.group.end(match name {
            "SIGTERM" => TERMINATED,
            "SIGKILL" => KILLED,
            "SIGINT" => return Err(PluginError::invalid("Windows has no SIGINT; press(\"Control+c\") interrupts a program")),
            other => return Err(PluginError::invalid(format!("Windows has no {other}, only SIGTERM and SIGKILL"))),
        });
        Ok(())
    }

    /// Tells the program that its terminal closes.
    pub fn hang_up(&self) {
        self.console.close();
    }

    /// Ends whatever is left.
    pub fn kill(&self) {
        self.group.kill();
        self.console.close();
    }
}

struct Console(Mutex<Option<HPCON>>);

impl Console {
    /// Older versions of Windows wait here until the last program is gone and its last words are read.
    fn close(&self) {
        if let Some(console) = self.0.lock().unwrap().take() {
            // SAFETY: nobody else has it any more.
            thread::spawn(move || unsafe { ClosePseudoConsole(console) });
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.close();
    }
}

/// A program and all that it started.
pub struct Group(OwnedHandle);

impl Group {
    fn new() -> io::Result<Self> {
        // SAFETY: the new handle is ours to close.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0) }))
    }

    pub fn of(child: &tokio::process::Child) -> io::Result<Self> {
        let group = Self::new()?;
        if let Some(process) = child.raw_handle() {
            // SAFETY: both handles are open. It fails only when the program is already gone.
            let _ = unsafe { AssignProcessToJobObject(handle(&group.0), HANDLE(process)) };
        }
        Ok(group)
    }

    /// Also when we crash.
    fn end_with_us(&self) -> io::Result<()> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // What asks to leave may, as with `setsid` elsewhere: a server that is to go on after its command, for example.
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        let place = (&raw const limits).cast();
        // SAFETY: `limits` is what this kind of information is made of.
        unsafe { SetInformationJobObject(handle(&self.0), JobObjectExtendedLimitInformation, place, size_of_it(&limits))? };
        Ok(())
    }

    fn is_empty(&self) -> bool {
        let mut count = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let (size, place) = (size_of_it(&count), (&raw mut count).cast());
        // SAFETY: `count` is what this kind of information is made of.
        let known =
            unsafe { QueryInformationJobObject(Some(handle(&self.0)), JobObjectBasicAccountingInformation, place, size, None) };
        known.is_ok() && count.ActiveProcesses == 0
    }

    pub fn kill(&self) {
        self.end(KILLED);
    }

    fn end(&self, code: u32) {
        // SAFETY: only ends processes that belong to the job.
        let _ = unsafe { TerminateJobObject(handle(&self.0), code) };
    }
}

/// A program in a terminal, which the standard library cannot start.
pub struct Child(oneshot::Receiver<ExitStatus>, pub u32);

impl Child {
    fn start(command: &Command, console: &Console, group: &Group) -> io::Result<Self> {
        let command = command.as_std();
        let program = wide(command.get_program());
        let mut line = OsString::from(format!("\"{}\"", command.get_program().display()));
        for argument in command.get_args() {
            line.push(" ");
            line.push(argument);
        }
        let mut line = wide(line);
        let environment = environment(command);
        let directory = wide(command.get_current_dir().unwrap_or(Path::new(".")));
        let console = console.0.lock().unwrap().unwrap_or_default();
        let jobs = [handle(&group.0)];
        let mut attributes = Attributes::new(2)?;
        // SAFETY: the console is given as itself, the jobs by their place, and both outlive the list.
        unsafe {
            attributes.add(
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                ptr::without_provenance(console.0.cast_unsigned()),
                size_of::<HPCON>(),
            )?;
            attributes.add(PROC_THREAD_ATTRIBUTE_JOB_LIST, jobs.as_ptr().cast(), size_of_val(&jobs))?;
        }
        let mut about = STARTUPINFOEXW { lpAttributeList: attributes.list(), ..STARTUPINFOEXW::default() };
        about.StartupInfo.cb = size_of_it(&about);
        // Otherwise it would get our own instead of those of its terminal.
        about.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        about.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
        about.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
        about.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
        let mut started = PROCESS_INFORMATION::default();
        // SAFETY: all texts end in a zero and outlive the call, the environment in two. Both handles are ours to close.
        let process = unsafe {
            // Programs ignore Control+C when their starter did, such as a shell that ran us in the background.
            SetConsoleCtrlHandler(None, false)?;
            CreateProcessW(
                PCWSTR(program.as_ptr()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                Some(environment.as_ptr().cast()),
                PCWSTR(directory.as_ptr()),
                &raw const about.StartupInfo,
                &raw mut started,
            )?;
            drop(OwnedHandle::from_raw_handle(started.hThread.0));
            OwnedHandle::from_raw_handle(started.hProcess.0)
        };
        let (tell, ended) = oneshot::channel();
        let pid = started.dwProcessId;
        thread::spawn(move || {
            let mut code = 0;
            // SAFETY: the handle is open, and only the code is written.
            let known = unsafe {
                WaitForSingleObject(handle(&process), INFINITE);
                GetExitCodeProcess(handle(&process), &raw mut code)
            };
            let mut times = [windows::Win32::Foundation::FILETIME::default(); 4];
            let [born, died, kernel, user] = &mut times;
            // SAFETY: the handle is open, and only the times are written.
            unsafe { windows::Win32::System::Threading::GetProcessTimes(handle(&process), born, died, kernel, user) }.unwrap();
            let since = |time: windows::Win32::Foundation::FILETIME| ((u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) - 116_444_736_000_000_000) / 10_000;
            note(pid, "born", since(times[0]));
            note(pid, "died", since(times[1]));
            note(pid, "woken", now());
            if known.is_ok() {
                let _ = tell.send(ExitStatus::from_raw(code));
            }
        });
        Ok(Self(ended, pid))
    }

    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        (&mut self.0).await.map_err(io::Error::other)
    }
}

/// What a new process gets besides the usual.
struct Attributes(Vec<usize>);

impl Attributes {
    fn new(count: u32) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: the first call only asks for the size, which the second has in bytes.
        unsafe {
            let _ = InitializeProcThreadAttributeList(None, count, None, &raw mut size);
            let mut room = vec![0; size.div_ceil(size_of::<usize>())];
            let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
            InitializeProcThreadAttributeList(Some(list), count, None, &raw mut size)?;
            Ok(Self(room))
        }
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.0.as_mut_ptr().cast())
    }

    /// # Safety
    ///
    /// `value` has to be what Windows wants for `kind`, and to outlive the list.
    unsafe fn add(&mut self, kind: u32, value: *const c_void, size: usize) -> io::Result<()> {
        // SAFETY: the list has room for as many as it was made for. The rest is up to the caller.
        unsafe { UpdateProcThreadAttribute(self.list(), 0, kind as usize, Some(value), size, None, None)? };
        Ok(())
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: `new` made the list.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// Sorted without regard to case, as Windows wants them.
fn environment(command: &std::process::Command) -> Vec<u16> {
    let all: BTreeMap<_, _> =
        command.get_envs().filter_map(|(name, value)| Some((name.to_ascii_uppercase(), (name, value?)))).collect();
    let mut block = Vec::new();
    for (name, value) in all.into_values() {
        block.extend(name.encode_wide().chain([u16::from(b'=')]).chain(value.encode_wide()).chain([0]));
    }
    block.extend([0, 0]);
    block
}

/// The exit code as a shell reports it.
pub fn code(status: ExitStatus) -> i32 {
    status.code().unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_what_programs_split() {
        assert_eq!(quoted("plain"), "plain");
        assert_eq!(quoted(""), r#""""#);
        assert_eq!(quoted(r"C:\my files\"), r#""C:\my files\\""#);
        assert_eq!(quoted(r#"a\"b c"#), r#""a\\\"b c""#);
    }
}

pub fn now() -> u64 {
    u64::try_from(std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap().as_millis()).unwrap()
}

pub fn note(pid: u32, what: &str, time: u64) {
    if let Some(file) = std::env::var_os("ET_TIMES") {
        let line = format!("{} {pid} {what} {time}\n", process::id());
        let _ = OpenOptions::new().append(true).create(true).open(file).and_then(|mut file| io::Write::write_all(&mut file, line.as_bytes()));
    }
}
