//! What stands before the app of a test when a simulator starts it.
//!
//! After a boot iOS starts apps of its own in the background, such as Spotlight. macOS gives the background no time while
//! all cores are taken, and a simulator starts one app after the other. So the app of the test would wait until the Mac
//! has less to do.

use std::{pin::pin, time::Duration};

use tokio::{process::Command, time::timeout};

/// Which priority an app gets from macOS depends on its role. The headers of the system leave the name of this out.
const ROLE: libc::c_int = 6;
/// The role of an app with a window.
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
        let processes = Command::new("ps").args(["-axo", "pid=,ppid=,command="]).kill_on_drop(true).output();
        let Ok(Ok(processes)) = timeout(LOOKS_WITHIN, processes).await else { continue };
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

    #[tokio::test]
    #[cfg(target_os = "macos")]
    async fn changes_the_role_of_another_process() {
        let mut other = Command::new("sleep").arg("10").kill_on_drop(true).spawn().unwrap();
        let pid = other.id().unwrap();
        let before = role(pid);
        assert!(set_role(pid, SEEN), "{}", std::io::Error::last_os_error());
        assert_eq!(role(pid), SEEN);
        assert!(set_role(pid, before), "{}", std::io::Error::last_os_error());
        assert_eq!(role(pid), before);
        other.kill().await.unwrap();
    }
}
