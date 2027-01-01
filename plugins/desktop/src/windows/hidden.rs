//! A desktop that nobody sees. What is in front there, what has the keyboard and where the mouse is does not touch whoever
//! sits at the computer, even where an app comes to the front by itself.

use std::{
    env,
    ffi::c_void,
    fs,
    io::{self, PipeReader, PipeWriter},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    path::PathBuf,
    sync::{Mutex, PoisonError},
    thread,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{GENERIC_ALL, HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation},
        System::{
            JobObjects::AssignProcessToJobObject,
            StationsAndDesktops::{
                CreateDesktopW, DESKTOP_CONTROL_FLAGS, GetProcessWindowStation, GetThreadDesktop, GetUserObjectInformationW,
                HDESK, UOI_FLAGS, UOI_NAME, USEROBJECTFLAGS,
            },
            Threading::{
                CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessW, GetCurrentThreadId, INFINITE, PROCESS_INFORMATION,
                ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject,
            },
        },
    },
    core::{Owned, PCWSTR, PWSTR},
};

use super::process::{handle, job, size_of_it, wide};

pub const NAME: &str = "everytest-";

/// Whether this process is one that [`run_there`] has started. Apps never get its streams, nor those that it was given.
pub fn is_there() -> io::Result<bool> {
    for stream in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()] {
        share(stream, false)?;
    }
    Ok(desktop()?.starts_with(NAME))
}

/// Whether windows can be there at all. They cannot where nobody is signed in, such as in a service or over SSH.
pub fn has_windows() -> bool {
    const IS_VISIBLE: u32 = 1;
    let mut about = USEROBJECTFLAGS::default();
    // SAFETY: no more is written than there is room for. What the process runs in is not ours to close.
    let is_told = unsafe {
        let place = (&raw mut about).cast::<c_void>();
        GetProcessWindowStation()
            .and_then(|station| GetUserObjectInformationW(HANDLE(station.0), UOI_FLAGS, Some(place), size_of_it(&about), None))
    };
    // Who does not say so may have them.
    is_told.is_err() || about.dwFlags & IS_VISIBLE != 0
}

/// The name of the desktop that this thread is on.
fn desktop() -> io::Result<String> {
    let mut name = [0_u16; 256];
    let mut length = 0;
    // SAFETY: no more is written than there is room for. The desktop is not ours to close.
    unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId())?;
        let place = (&raw mut name).cast::<c_void>();
        GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, Some(place), size_of_it(&name), Some(&raw mut length))?;
    }
    let length = name.iter().position(|unit| *unit == 0).unwrap_or(name.len());
    Ok(String::from_utf16_lossy(&name[..length]))
}

/// Where the apps on this desktop keep what no other may use. It goes with the desktop.
pub fn folder() -> io::Result<PathBuf> {
    Ok(env::temp_dir().join(desktop()?))
}

/// It is there until its last process and this handle are gone.
fn create(name: &str) -> windows::core::Result<Owned<HDESK>> {
    let name = wide(name);
    // SAFETY: the name ends in a zero, and the new handle is ours to close.
    unsafe {
        let desktop = CreateDesktopW(PCWSTR(name.as_ptr()), None, None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL.0, None)?;
        Ok(Owned::new(desktop))
    }
}

/// Lets the processes that this one starts have a stream, or not.
fn share(stream: RawHandle, is_shared: bool) -> io::Result<HANDLE> {
    let stream = HANDLE(stream);
    // Whoever started this may have given it no place for errors.
    if !stream.is_invalid() {
        let flags = if is_shared { HANDLE_FLAG_INHERIT } else { HANDLE_FLAGS(0) };
        // SAFETY: the stream is open as long as whoever calls this has it.
        unsafe { SetHandleInformation(stream, HANDLE_FLAG_INHERIT.0, flags)? };
    }
    Ok(stream)
}

/// Runs this program on a new desktop, does `work` meanwhile and waits for its end. A process stays on the desktop that it
/// starts on, and so do the apps that it starts. It ends with this process at the latest.
pub fn run_there(desktop: &str, input: PipeReader, output: PipeWriter, work: impl FnOnce()) -> io::Result<()> {
    /// A process gets all streams that are shared when it starts, also those for another one.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _desktop = create(desktop).map_err(|error| io::Error::other(format!("cannot make a desktop for the apps: {error}")))?;
    let folder = env::temp_dir().join(desktop);
    // One that was killed left it there.
    let _ = fs::remove_dir_all(&folder);
    let (program, mut desktop) = (wide(env::current_exe()?), wide(desktop));
    let (job, mut started) = (job()?, PROCESS_INFORMATION::default());
    let alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let mut about = STARTUPINFOW {
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        dwFlags: STARTF_USESTDHANDLES,
        hStdInput: share(input.as_raw_handle(), true)?,
        hStdOutput: share(output.as_raw_handle(), true)?,
        hStdError: share(io::stderr().as_raw_handle(), true)?,
        ..STARTUPINFOW::default()
    };
    about.cb = size_of_it(&about);
    // SAFETY: all texts end in a zero and outlive the call, and the new handles are ours to close.
    let process = unsafe {
        let flags = CREATE_NO_WINDOW | CREATE_SUSPENDED;
        CreateProcessW(PCWSTR(program.as_ptr()), None, None, None, true, flags, None, None, &about, &raw mut started)?;
        let process = OwnedHandle::from_raw_handle(started.hProcess.0);
        let thread = OwnedHandle::from_raw_handle(started.hThread.0);
        AssignProcessToJobObject(handle(&job), handle(&process))?;
        ResumeThread(handle(&thread));
        process
    };
    drop((input, output, alone));
    work();
    // SAFETY: the process is ours.
    unsafe { WaitForSingleObject(handle(&process), INFINITE) };
    // The last processes of an app may hold it a little longer.
    for _ in 0..100 {
        if !folder.exists() || fs::remove_dir_all(&folder).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}
