//! Writes down what is said to the browser and when, for finding out where time goes.

use std::{
    env,
    fs::File,
    io::Write,
    sync::{
        LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// The file to add to, a line for each message and for the begin and the end of each call.
static LOG: LazyLock<Option<File>> =
    LazyLock::new(|| File::options().create(true).append(true).open(env::var_os("EVERYTEST_PROTOCOL_LOG")?).ok());

fn write(mut file: &File, kind: &str, text: &[u8]) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_micros();
    // In one piece, as other processes add to it too.
    let line = [format!("{now} {kind} ").as_bytes(), text, b"\n"].concat();
    let _ = file.write_all(&line);
}

pub fn sent(message: &[u8]) {
    if let Some(file) = &*LOG {
        write(file, ">", message);
    }
}

pub fn heard(message: &[u8]) {
    if let Some(file) = &*LOG {
        write(file, "<", message);
    }
}

/// A call from the engine, which ends when this is dropped.
pub struct Call(Option<u64>);

pub fn call(name: &str) -> Call {
    static CALLS: AtomicU64 = AtomicU64::new(1);
    Call(LOG.as_ref().map(|file| {
        let number = CALLS.fetch_add(1, Ordering::Relaxed);
        write(file, "(", format!("{number} {name}").as_bytes());
        number
    }))
}

impl Drop for Call {
    fn drop(&mut self) {
        if let (Some(file), Some(number)) = (&*LOG, self.0) {
            write(file, ")", number.to_string().as_bytes());
        }
    }
}

/// Trial only: suspects that are switched off, separated by commas.
pub fn without(name: &str) -> bool {
    static OFF: LazyLock<String> = LazyLock::new(|| env::var("EVERYTEST_WITHOUT").unwrap_or_default());
    OFF.split(',').any(|off| off == name)
}

static LOADS: LazyLock<tokio::sync::watch::Sender<u64>> = LazyLock::new(|| tokio::sync::watch::Sender::new(0));

/// Trial only: a page has loaded, or a session begins.
pub fn load() {
    LOADS.send_modify(|loads| *loads += 1);
}

pub fn ticket() -> u64 {
    *LOADS.borrow()
}

static COMMITS: LazyLock<tokio::sync::watch::Sender<u64>> = LazyLock::new(|| tokio::sync::watch::Sender::new(0));

/// Trial only: a page of a site has taken the place of the one before.
pub fn commit() {
    COMMITS.send_modify(|commits| *commits += 1);
}

pub fn commits() -> u64 {
    *COMMITS.borrow()
}

/// Waits until there are more commits than at `ticket`.
pub async fn committed(ticket: u64) {
    let mut commits = COMMITS.subscribe();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(1), commits.wait_for(|commits| *commits > ticket)).await;
}

/// Waits until more has loaded than at `ticket`.
pub async fn loaded(ticket: u64) {
    let mut loads = LOADS.subscribe();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(1), loads.wait_for(|loads| *loads > ticket)).await;
}
