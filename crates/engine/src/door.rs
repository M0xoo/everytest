//! Where one process in Node comes in to talk to us: a socket, or a pipe with a name on Windows.

use std::{io, path::PathBuf};

pub use platform::{Door, Reader, Writer};

/// Where Node finds the door of that name.
fn place(name: &str) -> PathBuf {
    if cfg!(windows) { format!(r"\\.\pipe\{name}").into() } else { crate::runtime::socket(name) }
}

#[cfg(unix)]
mod platform {
    use std::{fs, path::Path};

    use tokio::net::{
        UnixListener,
        unix::{OwnedReadHalf, OwnedWriteHalf},
    };

    use super::{PathBuf, io, place};

    pub type Reader = OwnedReadHalf;
    pub type Writer = OwnedWriteHalf;

    pub struct Door {
        place: PathBuf,
        listener: UnixListener,
    }

    impl Door {
        pub fn open(name: &str) -> io::Result<Self> {
            let place = place(name);
            let _ = fs::remove_file(&place);
            let listener = UnixListener::bind(&place)?;
            Ok(Self { place, listener })
        }

        pub fn place(&self) -> &Path {
            &self.place
        }

        /// Waits for the one who comes in, and closes behind it.
        pub async fn accept(&mut self) -> io::Result<(Reader, Writer)> {
            let accepted = self.listener.accept().await;
            let _ = fs::remove_file(&self.place);
            Ok(accepted?.0.into_split())
        }
    }

    impl Drop for Door {
        fn drop(&mut self) {
            // Nobody may have come, as when Node is missing.
            let _ = fs::remove_file(&self.place);
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::path::Path;

    use tokio::{
        io::{ReadHalf, WriteHalf, split},
        net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    };

    use super::{PathBuf, io, place};

    pub type Reader = ReadHalf<NamedPipeServer>;
    pub type Writer = WriteHalf<NamedPipeServer>;

    pub struct Door {
        place: PathBuf,
        pipe: Option<NamedPipeServer>,
    }

    impl Door {
        pub fn open(name: &str) -> io::Result<Self> {
            let place = place(name);
            let pipe = ServerOptions::new().first_pipe_instance(true).max_instances(1).create(&place)?;
            Ok(Self { place, pipe: Some(pipe) })
        }

        pub fn place(&self) -> &Path {
            &self.place
        }

        /// Waits for the one who comes in. There is no room for another.
        pub async fn accept(&mut self) -> io::Result<(Reader, Writer)> {
            let pipe = self.pipe.as_ref().ok_or(io::ErrorKind::NotConnected)?;
            pipe.connect().await?;
            self.pipe.take().map(split).ok_or_else(|| io::ErrorKind::NotConnected.into())
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn leaves_nothing_behind_when_nobody_came() {
        let door = Door::open(&format!("everytest-{}-door.sock", std::process::id())).unwrap();
        let place = door.place().to_owned();
        assert!(place.exists());
        drop(door);
        assert!(!place.exists());
    }
}
