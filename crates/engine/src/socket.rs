//! How a session is reached by other processes of this user: a Unix socket, or a named pipe on Windows.

#[cfg(unix)]
mod system {
    use std::{fs, io, path::Path};

    use tokio::net::{UnixListener, UnixStream};

    pub struct Listener(UnixListener);

    pub async fn connect(address: &Path) -> io::Result<UnixStream> {
        UnixStream::connect(address).await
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
    use std::{ffi::OsString, fs, io, path::Path, time::Duration};

    use tokio::{
        net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions},
        time::sleep,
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

pub use system::{Listener, connect};
