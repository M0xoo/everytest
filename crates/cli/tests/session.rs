//! The session that `everytest check` leaves for the next run.

use std::{
    env, fs,
    process::{self, Command, Output},
    time::{Duration, Instant},
};

#[test]
fn it_stays_when_the_command_that_started_it_is_over() {
    let folder = env::temp_dir().join(format!("everytest-stays-{}", process::id()));
    fs::create_dir_all(folder.join("tests")).unwrap();
    fs::write(folder.join("tests/sum.spec.ts"), "import { test } from 'everytest';\ntest('adds', () => {});\n").unwrap();
    let everytest = |command: &str| {
        let mut everytest = Command::new(env!("CARGO_BIN_EXE_everytest"));
        everytest.arg(command).current_dir(&folder).env("XDG_CACHE_HOME", folder.join("cache")).env_remove("CI");
        everytest.output().unwrap()
    };
    let text = |Output { stdout, stderr, .. }: &Output| [stdout, stderr].map(|said| String::from_utf8_lossy(said)).concat();
    let started = Instant::now();
    let ran = everytest("check");
    let took = started.elapsed();
    let stopped = everytest("stop");
    assert!(ran.status.success() && !text(&ran).contains("no session could start"), "{}", text(&ran));
    // Whoever reads what the command prints must not wait for the session as well.
    assert!(took < Duration::from_secs(60), "it took {took:?}");
    assert!(text(&stopped).contains("stopped 1 session"), "{}", text(&stopped));
    fs::remove_dir_all(&folder).unwrap();
}
