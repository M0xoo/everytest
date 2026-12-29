//! Ends what a program that connects has started, such as `ssh`, together with it.

use std::io;
#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use tokio::process::Child;
#[cfg(windows)]
use windows::Win32::{
    Foundation::HANDLE,
    System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    },
};

/// The program and all that it starts end when this is dropped. Only for Windows, as elsewhere `end` reaches them all. There
/// they would live on and hold our own output open, and whoever reads it would wait for ever.
pub struct Together {
    #[cfg(windows)]
    _job: OwnedHandle,
}

impl Together {
    #[cfg(unix)]
    #[expect(clippy::unnecessary_wraps, reason = "it can fail on Windows")]
    pub fn with(_program: &Child) -> io::Result<Self> {
        Ok(Self {})
    }

    #[cfg(windows)]
    pub fn with(program: &Child) -> io::Result<Self> {
        let program = program.raw_handle().ok_or_else(|| io::Error::other("it has ended"))?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = u32::try_from(size_of_val(&limits)).unwrap_or_default();
        // SAFETY: the new handle is ours to close, `limits` is what this kind of information is made of, and the program's
        // handle stays open for as long as it is borrowed.
        unsafe {
            let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
            let handle = HANDLE(job.as_raw_handle());
            SetInformationJobObject(handle, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)?;
            AssignProcessToJobObject(handle, HANDLE(program))?;
            Ok(Self { _job: job })
        }
    }
}
