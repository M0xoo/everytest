//! The process of a browser and the pipes to talk to it, which every system hands over in its own way.

use tokio::sync::mpsc;

pub use platform::{Process, start};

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
        sync::Arc,
    };

    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::unix::pipe,
        process::{Child, Command},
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
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        sync::{Arc, Mutex},
        thread,
    };

    use tokio::{
        process::{Child, Command},
        sync::mpsc,
    };
    use windows::Win32::{
        Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation},
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
        },
    };

    use super::gather;
    use crate::cdp::Cdp;

    pub struct Process {
        child: Child,
        /// The browser and all that it starts. They end with us, also when we are killed.
        job: OwnedHandle,
    }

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
        }
    }

    pub fn start(mut command: Command) -> io::Result<(Arc<Cdp>, Process)> {
        let job = job()?;
        let (browser_reads, we_write) = io::pipe()?;
        let (we_read, browser_writes) = io::pipe()?;
        let numbers = [handle(&browser_reads), handle(&browser_writes)].map(|end| end.0 as usize);
        command.arg(format!("--remote-debugging-io-pipes={},{}", numbers[0], numbers[1]));
        let child = {
            // A browser that starts at the same time would inherit these ends too, and keep them open.
            static STARTING: Mutex<()> = Mutex::new(());
            let _turn = STARTING.lock().unwrap();
            for end in [handle(&browser_reads), handle(&browser_writes)] {
                // SAFETY: both ends are open until the end of this block.
                unsafe { SetHandleInformation(end, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)? };
            }
            let child = command.spawn();
            drop((browser_reads, browser_writes));
            child?
        };
        let process = child.raw_handle().ok_or_else(|| io::Error::other("it ended at once"))?;
        // SAFETY: `child` keeps the handle of its process open.
        unsafe { AssignProcessToJobObject(handle(&job), HANDLE(process))? };

        let (cdp, outgoing) = Cdp::new();
        // These pipes only know how to block.
        thread::spawn(move || write(we_write, outgoing));
        let ours = Arc::clone(&cdp);
        thread::spawn(move || read(&ours, we_read));
        Ok((cdp, Process { child, job }))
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
