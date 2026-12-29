//! The process of a browser and the pipes to talk to it, which every system hands over in its own way.

use tokio::sync::mpsc;

pub use platform::{Process, refusal, spawn, start};

/// The command and whatever queued up behind it, to go out in the same write.
fn gather(mut bytes: Vec<u8>, outgoing: &mut mpsc::UnboundedReceiver<Vec<u8>>) -> Vec<u8> {
    bytes.push(0);
    while let Ok(more) = outgoing.try_recv() {
        bytes.extend(more);
        bytes.push(0);
    }
    bytes
}

#[cfg(unix)]
mod platform {
    use std::{
        io,
        os::fd::{AsRawFd, OwnedFd, RawFd},
        path::Path,
        sync::Arc,
    };

    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::unix::pipe,
        process::{Child, ChildStderr, Command},
    };

    use super::gather;
    use crate::cdp::Cdp;

    pub struct Process(Child);

    impl Process {
        pub fn id(&self) -> Option<u32> {
            self.0.id()
        }

        pub async fn ended(&mut self) {
            let _ = self.0.wait().await;
        }

        pub async fn kill(&mut self) {
            // It fails only when the browser is already gone.
            let _ = self.0.kill().await;
        }
    }

    /// Why this browser would not talk to us, as far as that can be known before it starts.
    pub fn refusal(_: &Path) -> Option<String> {
        None
    }

    /// Starts a program that is reached in another way, and gives what it says to its stderr.
    pub fn spawn(command: &mut Command) -> io::Result<(Process, Option<ChildStderr>)> {
        let mut child = command.spawn()?;
        let errors = child.stderr.take();
        Ok((Process(child), errors))
    }

    pub fn start(mut command: Command) -> io::Result<(Arc<Cdp>, Process)> {
        let (browser_reads, we_write) = io::pipe()?;
        let (we_read, browser_writes) = io::pipe()?;
        let (reads, writes) = (browser_reads.as_raw_fd(), browser_writes.as_raw_fd());
        // SAFETY: the closure runs between fork and exec and only calls `fcntl` and `dup2`, which are
        // async-signal-safe. Both descriptors outlive the spawn below.
        unsafe {
            command.pre_exec(move || install_pipes(reads, writes));
        }
        let process = command.spawn()?;

        let mut sender = pipe::Sender::from_owned_fd(OwnedFd::from(we_write))?;
        let receiver = pipe::Receiver::from_owned_fd(OwnedFd::from(we_read))?;
        let (cdp, mut outgoing) = Cdp::new();
        tokio::spawn(async move {
            while let Some(bytes) = outgoing.recv().await {
                if sender.write_all(&gather(bytes, &mut outgoing)).await.is_err() {
                    break;
                }
            }
        });
        tokio::spawn(read(Arc::clone(&cdp), receiver));
        Ok((cdp, Process(process)))
    }

    async fn read(cdp: Arc<Cdp>, receiver: pipe::Receiver) {
        let mut reader = BufReader::with_capacity(256 * 1024, receiver);
        let mut frame = Vec::new();
        while matches!(reader.read_until(0, &mut frame).await, Ok(n) if n > 0) {
            frame.pop();
            cdp.hear(&frame);
            frame.clear();
        }
        cdp.end();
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
}

#[cfg(windows)]
mod platform {
    use std::{
        io::{self, BufRead, BufReader, PipeReader, PipeWriter, Write},
        os::windows::{
            ffi::OsStrExt,
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
        },
        path::Path,
        ptr,
        sync::{Arc, Mutex},
        thread,
        time::Duration,
    };

    use tokio::{
        process::{Child, ChildStderr, Command},
        sync::mpsc,
        time::{sleep, timeout},
    };
    use windows::{
        Win32::{
            Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation},
            Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW},
            System::{
                JobObjects::{
                    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                    JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation, QueryInformationJobObject,
                    SetInformationJobObject, TerminateJobObject,
                },
                Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW},
            },
        },
        core::{HSTRING, PCWSTR, w},
    };

    use super::gather;
    use crate::cdp::Cdp;

    /// How long those who are told to end may take.
    const FAREWELL: Duration = Duration::from_secs(5);

    pub struct Process {
        child: Child,
        /// The browser and all that it starts. They end with us, also when we are killed.
        job: OwnedHandle,
    }

    /// Taken by whoever starts a process. It would inherit the ends that are meant for another one, and keep them open.
    static STARTING: Mutex<()> = Mutex::new(());

    impl Process {
        pub fn id(&self) -> Option<u32> {
            self.child.id()
        }

        pub async fn ended(&mut self) {
            let _ = self.child.wait().await;
        }

        pub async fn kill(&mut self) {
            // SAFETY: the job is open as long as we are. It fails only when all of it is already gone.
            let _ = unsafe { TerminateJobObject(handle(&self.job), 1) };
            self.ended().await;
            // What it started may take longer, and keeps the folder they all are in from being deleted.
            let _ = timeout(FAREWELL, async {
                while is_busy(&self.job) {
                    sleep(Duration::from_millis(2)).await;
                }
            })
            .await;
        }
    }

    /// Whether anybody is left in the job.
    fn is_busy(job: &OwnedHandle) -> bool {
        let mut counts = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = size_of_val(&counts) as u32;
        let kind = JobObjectBasicAccountingInformation;
        // SAFETY: `counts` is what this kind of information is made of.
        let asked = unsafe { QueryInformationJobObject(Some(handle(job)), kind, (&raw mut counts).cast(), size, None) };
        asked.is_ok() && counts.ActiveProcesses > 0
    }

    /// The first version that takes the pipes of whoever starts it.
    const OLDEST: u32 = 117;

    /// Why this browser would not talk to us, as far as that can be known before it starts. One that a policy keeps
    /// from it says nothing at all and goes on running.
    pub fn refusal(executable: &Path) -> Option<String> {
        let about = About::of(executable)?;
        if let Some(version) = about.version().filter(|version| *version < OLDEST) {
            return Some(format!(
                "it is version {version}, and only {OLDEST} and newer can be tested on Windows; `npx playwright install chromium` downloads one"
            ));
        }
        let place = match about.product()?.as_str() {
            "Google Chrome" => r"SOFTWARE\Policies\Google\Chrome",
            "Google Chrome for Testing" => r"SOFTWARE\Policies\Google\Chrome for Testing",
            "Microsoft Edge" => r"SOFTWARE\Policies\Microsoft\Edge",
            "Chromium" => r"SOFTWARE\Policies\Chromium",
            _ => return None,
        };
        is_forbidden(place).then(|| {
            format!(
                "a policy of this computer forbids remote debugging, which tests need: RemoteDebuggingAllowed is 0 in \
                 {place}; ask whoever manages the computer to allow it, or test with another browser, such as the one \
                 that `npx playwright install chromium` downloads"
            )
        })
    }

    /// The rules for the computer count more than those for the user.
    fn is_forbidden(place: &str) -> bool {
        let rule = [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|root| {
            let (mut value, mut size) = (0_u32, 4);
            let value_at = (&raw mut value).cast();
            let name = w!("RemoteDebuggingAllowed");
            // SAFETY: `value` has room for the number that is asked for, and `size` says so.
            let found = unsafe {
                RegGetValueW(root, &HSTRING::from(place), name, RRF_RT_REG_DWORD, None, Some(value_at), Some(&raw mut size))
            };
            found.is_ok().then_some(value)
        });
        rule == Some(0)
    }

    /// What a program says about itself.
    struct About(Vec<u8>);

    impl About {
        fn of(program: &Path) -> Option<Self> {
            let path: Vec<u16> = program.as_os_str().encode_wide().chain([0]).collect();
            let path = PCWSTR(path.as_ptr());
            // SAFETY: the path ends with a zero and outlives both calls, and `about` is as long as is said.
            unsafe {
                let size = GetFileVersionInfoSizeW(path, None);
                let mut about = vec![0_u8; size as usize];
                GetFileVersionInfoW(path, None, size, about.as_mut_ptr().cast()).ok()?;
                Some(Self(about))
            }
        }

        fn version(&self) -> Option<u32> {
            let (at, size) = self.find(r"\")?;
            if size < size_of::<VS_FIXEDFILEINFO>() {
                return None;
            }
            // SAFETY: under this name there is always this structure, and it is all there.
            let fixed = unsafe { ptr::read_unaligned(at.cast::<VS_FIXEDFILEINFO>()) };
            Some(fixed.dwFileVersionMS >> 16)
        }

        /// The product, as browsers write it down in American English.
        fn product(&self) -> Option<String> {
            let (at, length) = self.find(r"\StringFileInfo\040904b0\ProductName")?;
            // SAFETY: a text has as many letters as was said, and lies in what we hold.
            let letters = (0..length).map(|index| unsafe { ptr::read_unaligned(at.cast::<u16>().add(index)) });
            Some(String::from_utf16_lossy(&letters.collect::<Vec<_>>()).trim_end_matches('\0').to_owned())
        }

        fn find(&self, name: &str) -> Option<(*const u8, usize)> {
            let (mut at, mut length) = (ptr::null_mut(), 0);
            // SAFETY: what is found lies in what we hold.
            let found = unsafe { VerQueryValueW(self.0.as_ptr().cast(), &HSTRING::from(name), &raw mut at, &raw mut length) };
            (found.as_bool() && !at.is_null()).then_some((at.cast_const().cast(), length as usize))
        }
    }

    pub fn start(mut command: Command) -> io::Result<(Arc<Cdp>, Process)> {
        let (browser_reads, we_write) = io::pipe()?;
        let (we_read, browser_writes) = io::pipe()?;
        let numbers = [handle(&browser_reads), handle(&browser_writes)].map(|end| end.0 as usize);
        command.arg(format!("--remote-debugging-io-pipes={},{}", numbers[0], numbers[1]));
        let child = {
            let _turn = STARTING.lock().unwrap();
            for end in [handle(&browser_reads), handle(&browser_writes)] {
                // SAFETY: both ends are open until the end of this block.
                unsafe { SetHandleInformation(end, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)? };
            }
            let child = command.spawn();
            drop((browser_reads, browser_writes));
            child?
        };
        let process = grouped(child)?;

        let (cdp, outgoing) = Cdp::new();
        // These pipes only know how to block.
        thread::spawn(move || write(we_write, outgoing));
        let ours = Arc::clone(&cdp);
        thread::spawn(move || read(&ours, we_read));
        Ok((cdp, process))
    }

    /// Starts a program that is reached in another way, and gives what it says to its stderr.
    pub fn spawn(command: &mut Command) -> io::Result<(Process, Option<ChildStderr>)> {
        let mut child = {
            let _turn = STARTING.lock().unwrap();
            command.spawn()?
        };
        let errors = child.stderr.take();
        Ok((grouped(child)?, errors))
    }

    fn grouped(child: Child) -> io::Result<Process> {
        let job = job()?;
        let process = child.raw_handle().ok_or_else(|| io::Error::other("it ended at once"))?;
        // SAFETY: `child` keeps the handle of its process open.
        unsafe { AssignProcessToJobObject(handle(&job), HANDLE(process))? };
        Ok(Process { child, job })
    }

    fn write(mut pipe: PipeWriter, mut outgoing: mpsc::UnboundedReceiver<Vec<u8>>) {
        while let Some(bytes) = outgoing.blocking_recv() {
            if pipe.write_all(&gather(bytes, &mut outgoing)).is_err() {
                break;
            }
        }
    }

    fn read(cdp: &Cdp, pipe: PipeReader) {
        let mut reader = BufReader::with_capacity(256 * 1024, pipe);
        let mut frame = Vec::new();
        while matches!(reader.read_until(0, &mut frame), Ok(n) if n > 0) {
            frame.pop();
            cdp.hear(&frame);
            frame.clear();
        }
        cdp.end();
    }

    /// A group of processes that ends when its last handle is closed.
    fn job() -> io::Result<OwnedHandle> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the new handle is ours to close, and `limits` is what this kind of information is made of.
        unsafe {
            let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
            let size = size_of_val(&limits) as u32;
            SetInformationJobObject(handle(&job), JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)?;
            Ok(job)
        }
    }

    fn handle(owner: &impl AsRawHandle) -> HANDLE {
        HANDLE(owner.as_raw_handle())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use tokio::process::Command;

    /// Whether anybody still calls this address, which only the test does.
    async fn is_called(address: &str) -> bool {
        let list = "Get-CimInstance Win32_Process -Filter \"Name = 'PING.EXE'\" | ForEach-Object { $_.CommandLine }";
        let said = Command::new("powershell").args(["-NoProfile", "-Command", list]).output().await.unwrap();
        String::from_utf8_lossy(&said.stdout).contains(address)
    }

    #[tokio::test]
    async fn ends_what_the_browser_started_too() {
        const ADDRESS: &str = "127.0.0.117";
        let mut command = Command::new("powershell");
        // What `start` adds to the command is a comment there.
        command.args(["-NoProfile", "-Command", &format!("ping -n 600 {ADDRESS} #")]);
        let (_cdp, mut process) = super::start(command).unwrap();
        while !is_called(ADDRESS).await {}
        process.kill().await;
        assert!(!is_called(ADDRESS).await);
    }

    #[tokio::test]
    async fn nobody_is_left_in_the_folder_of_a_browser_that_was_ended() {
        let folder = std::env::temp_dir().join(format!("everytest-ended-{}", std::process::id()));
        for _ in 0..5 {
            std::fs::create_dir_all(&folder).unwrap();
            let mut command = Command::new("powershell");
            let many = "1..12 | ForEach-Object { Start-Process ping -ArgumentList '-n 600 127.0.0.118' -NoNewWindow }; \
                        Set-Content started 1; Start-Sleep 600 #";
            command.args(["-NoProfile", "-Command", many]).current_dir(&folder);
            let (_cdp, mut process) = super::start(command).unwrap();
            while !folder.join("started").exists() {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            process.kill().await;
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }
}
