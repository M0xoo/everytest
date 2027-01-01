//! Starting other programs.

use std::{io, sync::Mutex};

use tokio::process::{Child, Command};

/// Taken by whoever starts a program. On macOS a pipe is inherited for a moment, and a start waits until nobody has its own.
static TURN: Mutex<()> = Mutex::new(());

pub fn start(command: &mut Command) -> io::Result<Child> {
    let _turn = TURN.lock().unwrap();
    command.spawn()
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Duration;

    use tokio::{task::JoinSet, time::timeout};

    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn programs_start_at_the_same_moment() {
        for _ in 0..60 {
            let mut starting = JoinSet::new();
            for _ in 0..50 {
                starting.spawn_blocking(|| {
                    // As a worker starts Node: found on the path, with an environment of its own.
                    let mut command = Command::new("sleep");
                    command.arg("30").env_clear().env("PATH", "/bin:/usr/bin").kill_on_drop(true);
                    start(&mut command).unwrap()
                });
            }
            timeout(Duration::from_secs(10), starting.join_all()).await.expect("a start waits for another program to end");
        }
    }
}
