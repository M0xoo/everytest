use std::{
    collections::HashMap,
    io,
    mem::MaybeUninit,
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
    path::Path,
    process::{ExitStatus, Stdio},
};

use everytest_plugin_sdk::{PluginError, Result};
pub use tokio::process::Child;
use tokio::{io::unix::AsyncFd, process::Command};

use super::{Echo, Line, Size, describe};

pub const SHELL: &str = "/bin/sh";

impl From<Size> for libc::winsize {
    fn from(size: Size) -> Self {
        Self { ws_row: size.rows, ws_col: size.columns, ws_xpixel: 0, ws_ypixel: 0 }
    }
}

/// Our end of the terminal of a program, and the program with those it started in its group.
pub struct Pty {
    end: AsyncFd<OwnedFd>,
    group: Group,
}

/// A program and those it started in its group.
pub struct Group(u32);

/// Ignored by programs whose starter ignored them, such as a shell that ran us in the background.
const KEYS_AND_GOODBYES: [libc::c_int; 5] = [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM, libc::SIGTSTP];

pub fn command(line: &Line, directory: &Path, env: &HashMap<String, String>) -> io::Result<Command> {
    let mut command = match line {
        Line::Shell(line) => {
            let mut shell = Command::new(SHELL);
            shell.args(["-c", line]);
            shell
        }
        Line::Program(parts) => {
            let mut command = Command::new(parts.first().map_or("", String::as_str));
            command.args(&parts[1..]);
            command
        }
    };
    command.current_dir(directory).env_clear().envs(env);
    Ok(command)
}

/// Takes a variable out of an environment.
pub fn forget(env: &mut HashMap<String, String>, name: &str) {
    env.remove(name);
}

/// Starts `command` in a new terminal, as the leader of its own session.
pub fn start(mut command: Command, size: Size) -> io::Result<(Pty, Child)> {
    let (ours, theirs) = open(size)?;
    describe(&mut command);
    command.stdin(Stdio::from(theirs.try_clone()?)).stdout(Stdio::from(theirs.try_clone()?)).stderr(Stdio::from(theirs));
    // SAFETY: all of these calls may be made between fork and exec.
    unsafe {
        command.pre_exec(|| {
            for signal in KEYS_AND_GOODBYES {
                libc::signal(signal, libc::SIG_DFL);
            }
            check(libc::setsid())?;
            check(libc::ioctl(0, libc::TIOCSCTTY as _, 0)).map(drop)
        });
    }
    let child = command.spawn()?;
    // SAFETY: an `OwnedFd` keeps the same descriptor open until it is dropped.
    let ours = unsafe { AsyncFd::register(ours) }.map_err(|error| error.into_parts().1)?;
    let group = Group::of(&child)?;
    Ok((Pty { end: ours, group }, child))
}

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) }
}

fn open(size: Size) -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut ours, mut theirs): (RawFd, RawFd) = (-1, -1);
    let mut size = libc::winsize::from(size);
    // SAFETY: the pointers are valid during the call, and null stands for what we do not ask for.
    check(unsafe { libc::openpty(&raw mut ours, &raw mut theirs, std::ptr::null_mut(), std::ptr::null_mut(), &raw mut size) })?;
    // SAFETY: `openpty` succeeded, so both are open and nobody else's.
    let (ours, theirs) = unsafe { (OwnedFd::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs)) };
    for end in [&ours, &theirs] {
        // SAFETY: the descriptor is open.
        check(unsafe { libc::fcntl(end.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) })?;
    }
    // SAFETY: as above.
    check(unsafe { libc::fcntl(ours.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) })?;
    Ok((ours, theirs))
}

impl Pty {
    /// Reads what is there. Nothing means that nobody has the other end any more.
    pub async fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            let mut ready = self.end.readable().await?;
            if let Ok(result) = ready.try_io(|_| self.read_now(buffer)) {
                return result;
            }
        }
    }

    /// What it printed before it ended, or an error when that was all.
    pub async fn read_last(&self, buffer: &mut [u8]) -> io::Result<usize> {
        self.read_now(buffer)
    }

    fn read_now(&self, buffer: &mut [u8]) -> io::Result<usize> {
        // SAFETY: the buffer is valid for its length.
        let count = unsafe { libc::read(self.end.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len()) };
        match usize::try_from(count) {
            Ok(count) => Ok(count),
            Err(_) => match io::Error::last_os_error() {
                // Linux says so when the last program is gone.
                error if error.raw_os_error() == Some(libc::EIO) => Ok(0),
                error => Err(error),
            },
        }
    }

    pub async fn write(&self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let mut ready = self.end.writable().await?;
            let is_over = ready.ready().is_write_closed();
            let written = ready.try_io(|end| {
                // SAFETY: the slice is valid for its length.
                let count = unsafe { libc::write(end.as_raw_fd(), bytes.as_ptr().cast(), bytes.len()) };
                usize::try_from(count).map_err(|_| io::Error::last_os_error())
            });
            match written {
                Ok(count) => bytes = &bytes[count?..],
                // Linux goes on calling it writable, though nobody is left to make room.
                Err(_) if is_over => return Err(io::ErrorKind::BrokenPipe.into()),
                Err(_) => {}
            }
        }
        Ok(())
    }

    /// Who shows what is typed right now.
    pub fn echo(&self) -> Echo {
        let mut settings = MaybeUninit::<libc::termios>::uninit();
        // SAFETY: the descriptor is open, the pointer is valid, and what it points to is only read once it is written.
        let settings = unsafe {
            if libc::tcgetattr(self.end.as_raw_fd(), settings.as_mut_ptr()) != 0 {
                return Echo::Terminal;
            }
            settings.assume_init()
        };
        match settings.c_lflag {
            flags if flags & libc::ECHO != 0 => Echo::Terminal,
            flags if flags & libc::ICANON != 0 => Echo::Nobody,
            _ => Echo::Program,
        }
    }

    pub fn resize(&self, size: Size) -> io::Result<()> {
        let size = libc::winsize::from(size);
        // SAFETY: the descriptor is open, and the pointer valid during the call.
        check(unsafe { libc::ioctl(self.end.as_raw_fd(), libc::TIOCSWINSZ, &raw const size) }).map(drop)
    }

    /// Sends the signal of this name.
    pub fn signal(&self, name: &str) -> Result<()> {
        self.group.signal(match name {
            "SIGTERM" => libc::SIGTERM,
            "SIGINT" => libc::SIGINT,
            "SIGHUP" => libc::SIGHUP,
            "SIGQUIT" => libc::SIGQUIT,
            "SIGKILL" => libc::SIGKILL,
            "SIGUSR1" => libc::SIGUSR1,
            "SIGUSR2" => libc::SIGUSR2,
            "SIGSTOP" => libc::SIGSTOP,
            "SIGCONT" => libc::SIGCONT,
            other => return Err(PluginError::invalid(format!("unknown signal \"{other}\""))),
        });
        Ok(())
    }

    /// Tells the program that its terminal closes.
    pub fn hang_up(&self) {
        self.group.signal(libc::SIGHUP);
    }

    /// Ends whatever is left.
    pub fn kill(&self) {
        self.group.kill();
    }
}

impl Group {
    /// The group of a program that leads one.
    pub fn of(child: &Child) -> io::Result<Self> {
        Ok(Self(child.id().unwrap_or_default()))
    }

    pub fn kill(&self) {
        self.signal(libc::SIGKILL);
    }

    fn signal(&self, signal: libc::c_int) {
        if let Ok(group) = libc::pid_t::try_from(self.0) {
            // SAFETY: this reads no memory. A group that is gone is an error nobody cares about.
            unsafe { libc::killpg(group, signal) };
        }
    }
}

/// The exit code as a shell reports it.
pub fn code(status: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status.code().or_else(|| status.signal().map(|signal| 128 + signal)).unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;

    use super::*;

    #[tokio::test]
    async fn programs_can_be_interrupted_whoever_started_us() {
        // SAFETY: nothing else in this process depends on the signal.
        unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
        let line = ["sh", "-c", "kill -INT $$; exit 7"].map(str::to_owned);
        let command = command(&Line::Program(line.into()), Path::new("/"), &std::env::vars().collect()).unwrap();
        let (_pty, mut child) = start(command, Size { columns: 80, rows: 24 }).unwrap();
        assert_eq!(child.wait().await.unwrap().signal(), Some(libc::SIGINT));
    }
}
