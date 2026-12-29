//! How a session is reached by other processes of this user: a Unix socket, or a named pipe on Windows.

#[cfg(unix)]
mod system {
    use std::{fs, io, path::Path};

    use tokio::{
        io::AsyncReadExt,
        net::{UnixListener, UnixStream},
    };

    pub struct Listener(UnixListener);

    pub async fn connect(address: &Path) -> io::Result<UnixStream> {
        UnixStream::connect(address).await
    }

    /// Waits until the session at the other end hangs up, which it does when all it kept is gone.
    pub async fn ended(mut stream: UnixStream) {
        let _ = stream.read(&mut [0]).await;
    }

    impl Listener {
        pub fn bind(address: &Path) -> io::Result<Self> {
            let _ = fs::remove_file(address);
            UnixListener::bind(address).map(Self)
        }

        pub async fn accept(&mut self) -> io::Result<UnixStream> {
            Ok(self.0.accept().await?.0)
        }
    }
}

#[cfg(windows)]
mod system {
    use std::{
        ffi::OsString,
        fs, io,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        path::Path,
        time::Duration,
    };

    use tokio::{
        net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions},
        task::spawn_blocking,
        time::sleep,
    };
    use windows::Win32::{
        Foundation::HANDLE,
        System::{
            Pipes::GetNamedPipeServerProcessId,
            Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        },
    };

    /// All parts of the pipe are taken for a moment.
    const PIPE_BUSY: i32 = 231;

    pub struct Listener {
        name: OsString,
        next: NamedPipeServer,
    }

    fn name(address: &Path) -> OsString {
        let mut name = OsString::from(r"\\.\pipe\everytest-");
        name.push(address.file_name().unwrap_or_default());
        name
    }

    pub async fn connect(address: &Path) -> io::Result<NamedPipeClient> {
        loop {
            match ClientOptions::new().open(name(address)) {
                Err(error) if error.raw_os_error() == Some(PIPE_BUSY) => sleep(Duration::from_millis(5)).await,
                opened => return opened,
            }
        }
    }

    /// Waits until the process at the other end is gone, for at most 10 s. It hangs up a moment earlier, when Windows
    /// still lets nobody delete the folder it is in.
    pub async fn ended(stream: NamedPipeClient) {
        let mut id = 0;
        // SAFETY: the pipe is open, and `id` outlives the call.
        if unsafe { GetNamedPipeServerProcessId(HANDLE(stream.as_raw_handle()), &raw mut id) }.is_err() {
            return;
        }
        // SAFETY: only asks for a handle.
        let Ok(process) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, id) }) else { return };
        // SAFETY: the handle is new, and nobody else has it.
        let process = unsafe { OwnedHandle::from_raw_handle(process.0) };
        // SAFETY: the handle is open until the closure ends.
        let _ = spawn_blocking(move || unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), 10_000) }).await;
    }

    impl Listener {
        pub fn bind(address: &Path) -> io::Result<Self> {
            let name = name(address);
            let next = ServerOptions::new().first_pipe_instance(true).create(&name)?;
            // Pipes cannot be listed by whom they belong to; files can.
            fs::write(address, "")?;
            Ok(Self { name, next })
        }

        pub async fn accept(&mut self) -> io::Result<NamedPipeServer> {
            self.next.connect().await?;
            Ok(std::mem::replace(&mut self.next, ServerOptions::new().create(&self.name)?))
        }
    }
}

pub use system::{Listener, connect, ended};
