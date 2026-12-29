//! A desktop that nobody sees. What is in front there, what has the keyboard and where the mouse is does not touch whoever
//! sits at the computer, even where an app comes to the front by itself.

use std::{
    env,
    ffi::c_void,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    process,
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
                CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessW, GetCurrentThreadId, GetExitCodeProcess, INFINITE,
                PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject,
            },
        },
    },
    core::{Owned, PCWSTR, PWSTR},
};

use super::process::{handle, job, size_of_it, wide};

const NAME: &str = "everytest-";

/// A process stays on the desktop that it starts on, and so do the apps that it starts. So this one starts itself again on a
/// new desktop, and is only there to wait for that.
pub fn move_there() -> io::Result<()> {
    if desktop()?.starts_with(NAME) {
        // The apps have no use for them.
        return share_streams(HANDLE_FLAGS(0)).map(drop);
    }
    let name = format!("{NAME}{}", process::id());
    let _desktop = create(&name).map_err(|error| io::Error::other(format!("cannot make a desktop for the apps: {error}")))?;
    process::exit(run_there(&name)?.cast_signed())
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

/// It is there until its last process and this handle are gone.
fn create(name: &str) -> windows::core::Result<Owned<HDESK>> {
    let name = wide(name);
    // SAFETY: the name ends in a zero, and the new handle is ours to close.
    unsafe {
        let desktop = CreateDesktopW(PCWSTR(name.as_ptr()), None, None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL.0, None)?;
        Ok(Owned::new(desktop))
    }
}

/// Lets the processes that this one starts have its streams, or not.
fn share_streams(flags: HANDLE_FLAGS) -> io::Result<[HANDLE; 3]> {
    let share = |stream: RawHandle| -> io::Result<HANDLE> {
        let stream = HANDLE(stream);
        // Whoever started this may have given it no place for errors.
        if !stream.is_invalid() {
            // SAFETY: the streams are open as long as the process runs.
            unsafe { SetHandleInformation(stream, HANDLE_FLAG_INHERIT.0, flags)? };
        }
        Ok(stream)
    };
    Ok([share(io::stdin().as_raw_handle())?, share(io::stdout().as_raw_handle())?, share(io::stderr().as_raw_handle())?])
}

/// Runs this program on another desktop until it ends, and answers its exit code. It ends with this process at the latest.
fn run_there(desktop: &str) -> io::Result<u32> {
    let (program, mut desktop) = (wide(env::current_exe()?), wide(desktop));
    let [input, out, error] = share_streams(HANDLE_FLAG_INHERIT)?;
    let mut about = STARTUPINFOW {
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        dwFlags: STARTF_USESTDHANDLES,
        hStdInput: input,
        hStdOutput: out,
        hStdError: error,
        ..STARTUPINFOW::default()
    };
    about.cb = size_of_it(&about);
    let (job, mut started) = (job()?, PROCESS_INFORMATION::default());
    let mut code = 0;
    // SAFETY: all texts end in a zero and outlive the call, and the new handles are ours to close.
    unsafe {
        let flags = CREATE_NO_WINDOW | CREATE_SUSPENDED;
        CreateProcessW(PCWSTR(program.as_ptr()), None, None, None, true, flags, None, None, &about, &raw mut started)?;
        let process = OwnedHandle::from_raw_handle(started.hProcess.0);
        let thread = OwnedHandle::from_raw_handle(started.hThread.0);
        AssignProcessToJobObject(handle(&job), handle(&process))?;
        ResumeThread(handle(&thread));
        WaitForSingleObject(handle(&process), INFINITE);
        GetExitCodeProcess(handle(&process), &raw mut code)?;
    }
    Ok(code)
}
