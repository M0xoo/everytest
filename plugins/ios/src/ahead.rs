//! What stands before the app of a test when a simulator starts it.
//!
//! After a boot iOS starts apps of its own in the background, such as Spotlight. macOS gives the background no time while
//! all cores are taken, and a simulator starts one app after the other. So the app of the test would wait until the Mac
//! has less to do.

use std::{pin::pin, time::Duration};

use everytest_plugin_sdk::program::output;
use tokio::{process::Command, time::timeout};

/// Which priority an app gets from macOS depends on its role. The headers of the system leave the name of this out.
const ROLE: libc::c_int = 6;
/// The role of an app with a window. macOS lets only apps have a role, and those of a simulator are.
const SEEN: libc::c_int = 2;
/// Most starts are over by then.
const LOOKS_AFTER: Duration = Duration::from_secs(2);
const LOOKS_EVERY: Duration = Duration::from_secs(1);
const LOOKS_WITHIN: Duration = Duration::from_secs(5);

struct Lifted {
    pid: libc::id_t,
    name: String,
    role: libc::c_int,
}

/// Does `start` in a simulator, and has macOS give time to the apps that iOS starts before. Answers which these were. They
/// do not keep that role afterwards.
pub async fn make_way<T>(udid: &str, start: impl Future<Output = T>) -> (T, Vec<String>) {
    let mut start = pin!(start);
    let mut lifted: Vec<Lifted> = Vec::new();
    let mut pause = LOOKS_AFTER;
    let done = loop {
        if let Ok(done) = timeout(pause, &mut start).await {
            break done;
        }
        pause = LOOKS_EVERY;
        let mut ps = Command::new("ps");
        ps.args(["-axo", "pid=,ppid=,command="]).kill_on_drop(true);
        let Ok(Ok(processes)) = timeout(LOOKS_WITHIN, output(&mut ps)).await else { continue };
        // Again for one that still waits: iOS may have given it its old role back.
        for (pid, name) in not_begun(&String::from_utf8_lossy(&processes.stdout), udid) {
            let role = role(pid);
            if role >= 0 && role != SEEN && set_role(pid, SEEN) && !lifted.iter().any(|app| app.pid == pid) {
                lifted.push(Lifted { pid, name: name.to_owned(), role });
            }
        }
    };
    // Most have another role from iOS by now, which stays.
    for app in lifted.iter().filter(|app| role(app.pid) == SEEN) {
        set_role(app.pid, app.role);
    }
    (done, lifted.into_iter().map(|app| app.name).collect())
}

/// The apps of a simulator that have a process but did not get to their own program yet.
fn not_begun<'a>(processes: &'a str, udid: &str) -> Vec<(libc::id_t, &'a str)> {
    let all = processes.lines().filter_map(|line| {
        let (pid, rest) = line.trim_start().split_once(' ')?;
        let (parent, command) = rest.trim_start().split_once(' ')?;
        Some((pid.parse().ok()?, parent.parse().ok()?, command.trim_start()))
    });
    let all: Vec<(libc::id_t, libc::id_t, &str)> = all.collect();
    let is_ours = |command: &str| command.starts_with("launchd_sim ") && command.contains(udid);
    let Some((simulator, ..)) = all.iter().find(|(.., command)| is_ours(command)) else { return Vec::new() };
    let children = all.iter().filter(|(_, parent, _)| parent == simulator);
    let apps = children.filter_map(|(pid, _, command)| {
        let app = command.strip_prefix("xpcproxy_sim UIKitApplication:")?;
        Some((*pid, app.split('[').next()?))
    });
    apps.collect()
}

fn role(pid: libc::id_t) -> libc::c_int {
    // SAFETY: it only takes numbers.
    unsafe { libc::getpriority(ROLE as _, pid) }
}

fn set_role(pid: libc::id_t, role: libc::c_int) -> bool {
    // SAFETY: it only takes numbers.
    unsafe { libc::setpriority(ROLE as _, pid, role) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROCESSES: &str = "    1     0 /sbin/launchd
 6101     1 launchd_sim /Users/me/Library/Developer/CoreSimulator/Devices/AAAA/data/var/run/launchd_bootstrap.plist
 6201     1 launchd_sim /Users/me/Library/Developer/CoreSimulator/Devices/BBBB/data/var/run/launchd_bootstrap.plist
 6105  6101 /Runtimes/iOS.simruntime/System/Library/CoreServices/SpringBoard.app/SpringBoard
 6422  6101 xpcproxy_sim com.apple.peopled
 6541  6101 xpcproxy_sim UIKitApplication:com.apple.Spotlight[85e0][rb-legacy]
 6641  6201 xpcproxy_sim UIKitApplication:com.apple.Spotlight[950e][rb-legacy]
";

    #[test]
    fn finds_the_apps_of_one_simulator_that_wait() {
        assert_eq!(not_begun(PROCESSES, "AAAA"), [(6541, "com.apple.Spotlight")]);
        assert_eq!(not_begun(PROCESSES, "CCCC"), []);
    }

    #[cfg(target_os = "macos")]
    unsafe extern "C" {
        fn posix_spawnattr_setprocesstype_np(attributes: *mut libc::posix_spawnattr_t, kind: libc::c_int) -> libc::c_int;
    }

    /// A process of the kind that iOS starts its apps as. A child has the kind of its parent otherwise, and macOS changes the
    /// role of apps only.
    #[cfg(target_os = "macos")]
    fn start(kind: libc::c_int) -> libc::pid_t {
        let mut pid = 0;
        let mut attributes = std::ptr::null_mut();
        let arguments = [c"sleep".as_ptr().cast_mut(), c"10".as_ptr().cast_mut(), std::ptr::null_mut()];
        let variables = [std::ptr::null_mut()];
        // SAFETY: the attributes are set up before they are used, and both lists end with a null.
        unsafe {
            assert_eq!(libc::posix_spawnattr_init(&mut attributes), 0);
            assert_eq!(posix_spawnattr_setprocesstype_np(&mut attributes, kind), 0);
            let path = c"/bin/sleep".as_ptr();
            let started =
                libc::posix_spawn(&mut pid, path, std::ptr::null(), &attributes, arguments.as_ptr(), variables.as_ptr());
            assert_eq!(started, 0);
            libc::posix_spawnattr_destroy(&mut attributes);
        }
        pid
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn changes_the_role_of_another_app() {
        const APP: libc::c_int = 0x100;
        const SERVICE: libc::c_int = 0x300;
        for (kind, changes) in [(APP, true), (SERVICE, false)] {
            let child = start(kind);
            let pid = child.cast_unsigned();
            let before = role(pid);
            assert_eq!(set_role(pid, SEEN), changes, "{}", std::io::Error::last_os_error());
            assert_eq!(role(pid), if changes { SEEN } else { before });
            assert_eq!(set_role(pid, before), changes);
            assert_eq!(role(pid), before);
            // SAFETY: it is our own child, which nobody waited for yet.
            unsafe {
                libc::kill(child, libc::SIGKILL);
                libc::waitpid(child, std::ptr::null_mut(), 0);
            }
        }
    }
}
