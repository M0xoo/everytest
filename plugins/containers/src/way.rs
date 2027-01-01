//! One program in a container, with its input and output.

use std::{process::Stdio, sync::Mutex as Held};

use everytest_plugin_sdk::{
    Events, PluginError, Result,
    connection::{DATA, Data, ENDED, Ended, SAID, Said},
    to_json,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex, oneshot},
};

pub struct Way {
    container: String,
    events: Events,
    input: Mutex<Option<ChildStdin>>,
    /// Ends the connection when it is dropped.
    running: Held<Option<oneshot::Sender<()>>>,
}

impl Way {
    pub fn new(container: String, events: Events) -> Self {
        Self { container, events, input: Mutex::default(), running: Held::default() }
    }

    pub async fn start(&self, command: &str) -> Result<()> {
        let mut process = Command::new("docker")
            .args(["exec", "--interactive", &self.container, "sh", "-c", command])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| PluginError::internal(format!("cannot run `docker`: {error}")))?;
        *self.input.lock().await = process.stdin.take();
        let (running, stopped) = oneshot::channel();
        *self.running.lock().unwrap() = Some(running);
        let events = self.events.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = follow(process, &events) => {}
                _ = stopped => {}
            }
        });
        Ok(())
    }

    pub async fn write(&self, data: &[u8]) -> Result<()> {
        let mut input = self.input.lock().await;
        let input = input.as_mut().ok_or_else(|| PluginError::invalid("nothing was started"))?;
        input.write_all(data).await.map_err(|error| PluginError::closed(format!("the container is gone: {error}")))
    }

    pub fn end(&self) {
        self.running.lock().unwrap().take();
    }
}

/// Passes on what the program does until it ends.
async fn follow(mut process: Child, events: &Events) {
    let (Some(mut output), Some(errors)) = (process.stdout.take(), process.stderr.take()) else { return };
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
    tokio::join!(pass_on, listen);
    let code = process.wait().await.ok().and_then(|status| status.code());
    emit(events, ENDED, &Ended { code, lost: None });
}

fn emit(events: &Events, name: &str, data: &impl serde::Serialize) {
    if let Ok(data) = to_json(data) {
        events.emit(name, data);
    }
}
