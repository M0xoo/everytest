//! How much room a disk has.

use std::path::Path;

/// With less than this, in bytes, a disk is full after a few runs with pictures.
pub const ENOUGH_ROOM: u64 = 1 << 30;

/// How many bytes are free for this user, if the system says so.
#[cfg(unix)]
pub fn room_in(directory: &Path) -> Option<u64> {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};

    let directory = CString::new(directory.as_os_str().as_bytes()).ok()?;
    let mut found = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path ends with a zero, and what is found is only read when the call has filled it in.
    let found = unsafe {
        if libc::statvfs(directory.as_ptr(), found.as_mut_ptr()) != 0 {
            return None;
        }
        found.assume_init()
    };
    // Smaller numbers on a Mac than on Linux.
    #[allow(clippy::useless_conversion)]
    Some(u64::from(found.f_bavail) * u64::from(found.f_frsize))
}

#[cfg(windows)]
pub fn room_in(directory: &Path) -> Option<u64> {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};

    let mut free = 0;
    // SAFETY: the number outlives the call, which writes nothing else.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(directory), Some(&raw mut free), None, None) }.ok()?;
    Some(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_much_is_free() {
        assert!(room_in(Path::new(".")).is_some_and(|room| room > 0));
        assert_eq!(room_in(Path::new("/there/is/no/such/folder")), None);
    }
}
