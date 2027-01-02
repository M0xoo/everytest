//! For a connection that starts a program of this computer, and passes on what it does.

use std::{process::ExitStatus, time::Duration};

pub use everytest_protocol::program::{output, output_blocking, wait_with_output, wait_with_output_blocking};
use everytest_protocol::{
    connection::{DATA, Data, SAID, Said},
    to_json,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Child,
    time::timeout,
};

use crate::Events;

/// How long its output is still read once it has ended, as something that it started may hold it open.
const REST: Duration = Duration::from_secs(1);

pub fn emit(events: &Events, name: &str, data: &impl serde::Serialize) {
    if let Ok(data) = to_json(data) {
        events.emit(name, data);
    }
}

/// Passes on what the program does until it ends, and answers its code.
pub async fn follow(mut process: Child, events: &Events) -> Option<i32> {
    let (mut output, errors) = (process.stdout.take()?, process.stderr.take()?);
    let pass_on = async {
        let mut buffer = vec![0; 32 * 1024];
        while let Ok(count @ 1..) = output.read(&mut buffer).await {
            emit(events, DATA, &Data { data: buffer[..count].to_vec() });
        }
    };
    let listen = async {
        let mut lines = BufReader::new(errors).lines();
        while let Ok(Some(text)) = lines.next_line().await {
            emit(events, SAID, &Said { text });
        }
    };
    let all = async { tokio::join!(pass_on, listen) };
    tokio::pin!(all);
    let mut is_read = false;
    let status = loop {
        tokio::select! {
            status = process.wait() => break status,
            _ = &mut all, if !is_read => is_read = true,
        }
    };
    if !is_read {
        let _ = timeout(REST, all).await;
    }
    status.ok().map(code)
}

#[cfg(unix)]
fn code(status: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or_default())
}

#[cfg(windows)]
fn code(status: ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}
