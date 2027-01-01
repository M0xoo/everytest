//! Starting programs that end with us, and noticing how they do.

use std::{
    fs::File,
    io,
    os::unix::process::ExitStatusExt,
    process::{ExitStatus, Stdio},
    sync::Mutex,
};

use everytest_plugin_sdk::{PluginError, Result};
use tokio::process::{Child, Command};

use crate::start::Start;

/// Has the system end a program when the thread that starts it ends, also when that crashes. Those of the runtime stay.
fn ends_with_us(command: &mut Command) -> &mut Command {
    // SAFETY: between the fork and the program only this one call is made, which is allowed there.
    unsafe {
        command.pre_exec(|| match libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        })
    }
}

/// Something that apps need around them. `package` is what has to be installed for it.
pub fn serve(command: &mut Command, package: &str) -> Result<Child> {
    let command = ends_with_us(command).kill_on_drop(true).stdin(Stdio::null()).stderr(Stdio::null());
    command.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => {
            let program = command.as_std().get_program().display();
            PluginError::invalid(format!(
                "tests of desktop apps need {program}, which is not installed; the package is {package}"
            ))
        }
        _ => PluginError::internal(error),
    })
}

pub struct Process {
    child: Mutex<Child>,
    /// It leads a group of all that it starts.
    group: i32,
}

impl Process {
    pub fn start(start: &Start<'_>, surroundings: &[(&str, String)]) -> Result<Self> {
        let told = |error| PluginError::invalid(format!("cannot start {}: {error}", start.app.display()));
        let log = File::create(start.log).map_err(told)?;
        let mut command = Command::new(start.app);
        for name in
            ["AT_SPI_BUS_ADDRESS", "GTK_A11Y", "GTK_IM_MODULE", "NO_AT_BRIDGE", "QT_IM_MODULE", "XAUTHORITY", "XMODIFIERS"]
        {
            command.env_remove(name);
        }
        for (name, value) in surroundings {
            if value.is_empty() {
                command.env_remove(name)
            } else {
                command.env(name, value)
            };
        }
        command
            .args(start.args)
            .envs(start.env)
            .current_dir(start.directory)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(told)?)
            .stderr(log);
        let child = ends_with_us(&mut command).spawn().map_err(told)?;
        let group = child.id().and_then(|id| i32::try_from(id).ok()).unwrap_or_default();
        Ok(Self { child: Mutex::new(child), group })
    }

    pub fn ended(&self) -> Option<ExitStatus> {
        self.child.lock().unwrap().try_wait().ok().flatten()
    }

    pub fn farewell(&self) -> Option<String> {
        let status = self.ended()?;
        Some(match status.signal() {
            Some(signal) => format!("The app crashed with signal {signal}"),
            None => format!("The app ended with exit code {}", status.code().unwrap_or_default()),
        })
    }

    pub fn signal(&self, signal: i32) {
        if self.group > 0 {
            // SAFETY: only sends a signal, to a group that we made.
            unsafe { libc::kill(-self.group, signal) };
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.signal(libc::SIGKILL);
    }
}
