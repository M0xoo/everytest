//! Hears a program out that prints something and ends.
//!
//! On a Mac, a program that starts at the same moment can get the other end of its output too, which then stays open as long
//! as that one runs. A browser runs for long, and `output` of the standard library and of Tokio wait for it. These do not.

use std::{
    io::{self, Read},
    pin::pin,
    process::{self, Output, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, Command},
    time::timeout,
};

/// How long the last of what it printed may take to arrive once it has ended.
const LAST_WORDS: Duration = Duration::from_secs(1);

pub async fn output(command: &mut Command) -> io::Result<Output> {
    wait_with_output(command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?).await
}

pub async fn wait_with_output(mut child: Child) -> io::Result<Output> {
    let (printed, complained) = (child.stdout.take(), child.stderr.take());
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let status = {
        let mut heard = pin!(async { tokio::join!(hear(printed, &mut stdout), hear(complained, &mut stderr)) });
        tokio::select! {
            _ = &mut heard => child.wait().await,
            status = child.wait() => {
                let _ = timeout(LAST_WORDS, &mut heard).await;
                status
            }
        }
    }?;
    Ok(Output { status, stdout, stderr })
}

async fn hear(pipe: Option<impl AsyncRead + Unpin>, heard: &mut Vec<u8>) {
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(heard).await;
    }
}

pub fn output_blocking(command: &mut process::Command) -> io::Result<Output> {
    wait_with_output_blocking(command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?)
}

pub fn wait_with_output_blocking(mut child: process::Child) -> io::Result<Output> {
    let (printed, complained) = (hear_apart(child.stdout.take()), hear_apart(child.stderr.take()));
    let status = child.wait()?;
    let end = Instant::now() + LAST_WORDS;
    let all = |heard: Receiver<Vec<u8>>| {
        let mut all = Vec::new();
        while let Ok(piece) = heard.recv_timeout(end.saturating_duration_since(Instant::now())) {
            all.extend(piece);
        }
        all
    };
    Ok(Output { status, stdout: all(printed), stderr: all(complained) })
}

fn hear_apart(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (tell, heard) = channel();
    if let Some(mut pipe) = pipe {
        thread::spawn(move || {
            let mut piece = [0; 8192];
            while let Ok(size @ 1..) = pipe.read(&mut piece) {
                if tell.send(piece[..size].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    heard
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Something else keeps both of its outputs open.
    const HELD: [&str; 2] = ["-c", "sleep 20 & echo main; echo no >&2; exit 3"];
    const SOON: Duration = Duration::from_secs(10);

    fn check(output: &Output) {
        assert_eq!((&output.stdout[..], &output.stderr[..]), (&b"main\n"[..], &b"no\n"[..]));
        assert_eq!(output.status.code(), Some(3));
    }

    #[tokio::test]
    async fn does_not_wait_for_another_program() {
        check(&timeout(SOON, output(Command::new("sh").args(HELD))).await.expect("waits for the other one").unwrap());
    }

    #[test]
    fn does_not_wait_for_another_program_without_tokio() {
        let began = Instant::now();
        check(&output_blocking(process::Command::new("sh").args(HELD)).unwrap());
        assert!(began.elapsed() < SOON, "waits for the other one");
    }

    #[tokio::test]
    async fn hears_all_of_a_long_output() {
        const LONG: [&str; 2] = ["-c", "head -c 3000000 /dev/zero"];
        assert_eq!(output(Command::new("sh").args(LONG)).await.unwrap().stdout.len(), 3_000_000);
        assert_eq!(output_blocking(process::Command::new("sh").args(LONG)).unwrap().stdout.len(), 3_000_000);
    }
}
