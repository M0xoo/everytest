//! Chromium drops every connection that is not open yet when an address of this computer comes or goes
//! (net::ERR_NETWORK_CHANGED), also one to this computer itself. A container beside the tests does that when it starts and
//! when it stops, and no flag turns it off. So the browser is told of no change: its socket leaves the groups that the
//! kernel sends them to.

use std::{
    collections::HashSet,
    fs, io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    time::Duration,
};

use serde_json::json;
use tokio::time::sleep;

use crate::cdp::Cdp;

const GROUPS: [libc::c_uint; 4] =
    [libc::RTNLGRP_LINK, libc::RTNLGRP_NOTIFY, libc::RTNLGRP_IPV4_IFADDR, libc::RTNLGRP_IPV6_IFADDR];

/// Another thread of the browser opens the socket, so it may come a little after the first answer.
const TRIES: usize = 200;

/// Where this is not allowed, as in some containers, the browser goes on as it is.
pub async fn hide_changes(cdp: &Cdp, browser: u32) {
    if cdp.send(None, "Browser.getVersion", json!({})).await.is_err() {
        return;
    }
    for _ in 0..TRIES {
        if !matches!(leave(browser), Ok(false)) {
            break;
        }
        sleep(Duration::from_millis(5)).await;
    }
}

/// Whether the browser had a socket that hears of changes, which now hears of none.
fn leave(browser: u32) -> io::Result<bool> {
    let known = fs::read_to_string("/proc/net/netlink")?;
    let hears = |line: &str| {
        let fields: Vec<_> = line.split_whitespace().collect();
        let [_, "0", _, groups, .., inode] = fields[..] else { return None };
        (groups != "00000000").then(|| format!("socket:[{inode}]"))
    };
    let sockets: HashSet<_> = known.lines().filter_map(hears).collect();
    let mut has_left = false;
    for entry in fs::read_dir(format!("/proc/{browser}/fd"))? {
        let entry = entry?;
        let is_one = fs::read_link(entry.path()).is_ok_and(|to| to.to_str().is_some_and(|to| sockets.contains(to)));
        if let Some(number) = entry.file_name().to_str().and_then(|name| name.parse().ok()).filter(|_| is_one) {
            let socket = borrow(browser, number)?;
            for group in GROUPS {
                // SAFETY: the option is a number, and as long as it says.
                let left = unsafe {
                    let size = size_of_val(&group) as libc::socklen_t;
                    libc::setsockopt(
                        socket.as_raw_fd(),
                        libc::SOL_NETLINK,
                        libc::NETLINK_DROP_MEMBERSHIP,
                        (&raw const group).cast(),
                        size,
                    )
                };
                if left != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            has_left = true;
        }
    }
    Ok(has_left)
}

/// The descriptor `number` of the process `of`, which has to be one that we started.
fn borrow(of: u32, number: libc::c_int) -> io::Result<OwnedFd> {
    let owned = |fd: libc::c_long| match fd {
        0.. => {
            // SAFETY: the kernel has just made this descriptor for us.
            Ok(unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) })
        }
        _ => Err(io::Error::last_os_error()),
    };
    // SAFETY: both calls take only numbers.
    unsafe {
        let process = owned(libc::syscall(libc::SYS_pidfd_open, of, 0))?;
        owned(libc::syscall(libc::SYS_pidfd_getfd, process.as_raw_fd(), number, 0))
    }
}
