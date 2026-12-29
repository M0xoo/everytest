//! Reaches a machine with the `ssh` of this computer, and so with its keys, its config and the machines it knows.

use std::{process::Stdio, sync::Mutex as Held};

use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result,
    connection::{DATA, Data, ENDED, Ended, KIND, SAID, START, Said, Start, Target, WRITE},
    from_json, serve, to_json,
};
use serde_json::value::RawValue;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex, oneshot},
};

/// Only keys, no questions, and an end within 15 seconds of the other side being gone.
const OPTIONS: &[&str] = &[
    "BatchMode=yes",
    "ConnectTimeout=10",
    "ServerAliveInterval=5",
    "ServerAliveCountMax=3",
    "ClearAllForwardings=yes",
    "ForwardAgent=no",
];

/// What `ssh` ends with when it is the connection that failed.
const FAILED: i32 = 255;

struct Ssh;

struct Machine {
    host: String,
    events: Events,
    input: Mutex<Option<ChildStdin>>,
    /// Ends the program when it is dropped.
    running: Held<Option<oneshot::Sender<()>>>,
}

impl Plugin for Ssh {
    type Session = Machine;

    fn name(&self) -> &str {
        "ssh"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        Vec::new()
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Machine> {
        let Target { options, .. } = from_json(config)?;
        let host = options.get("host").and_then(|host| host.as_str()).unwrap_or_default();
        if host.is_empty() {
            return Err(PluginError::invalid("ssh needs a `host`, such as build-box or me@build-box:2222"));
        }
        Ok(Machine { host: host.to_owned(), events, input: Mutex::default(), running: Held::default() })
    }

    async fn call(&self, machine: &Machine, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            START => machine.start(&from_json::<Start>(params)?.command).await?,
            WRITE => {
                let mut input = machine.input.lock().await;
                let input = input.as_mut().ok_or_else(|| PluginError::invalid("nothing was started"))?;
                let written = input.write_all(&from_json::<Data>(params)?.data).await;
                written.map_err(|error| PluginError::closed(format!("the connection to {} is gone: {error}", machine.host)))?;
            }
            _ => return Err(PluginError::unsupported(action)),
        }
        to_json(&())
    }

    async fn close(&self, machine: &Machine) -> Result<()> {
        machine.running.lock().unwrap().take();
        Ok(())
    }
}

impl Machine {
    async fn start(&self, command: &str) -> Result<()> {
        // With a port it has to be written as an address.
        let destination = if self.host.contains(':') { format!("ssh://{}", self.host) } else { self.host.clone() };
        let mut process = Command::new("ssh")
            .arg("-T")
            .args(OPTIONS.iter().flat_map(|option| ["-o", option]))
            .args(["--", &destination, command])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| PluginError::internal(format!("cannot run `ssh`: {error}")))?;
        *self.input.lock().await = process.stdin.take();
        let (running, stopped) = oneshot::channel();
        *self.running.lock().unwrap() = Some(running);
        let (host, events) = (self.host.clone(), self.events.clone());
        tokio::spawn(async move {
            tokio::select! {
                () = follow(process, &host, &events) => {}
                _ = stopped => {}
            }
        });
        Ok(())
    }
}

/// Passes on what the program does until it ends.
async fn follow(mut process: Child, host: &str, events: &Events) {
    let (Some(mut output), Some(errors)) = (process.stdout.take(), process.stderr.take()) else { return };
    let pass_on = async {
        let mut buffer = vec![0; 32 * 1024];
        while let Ok(count @ 1..) = output.read(&mut buffer).await {
            emit(events, DATA, &Data { data: buffer[..count].to_vec() });
        }
    };
    let listen = async {
        let (mut lines, mut last) = (BufReader::new(errors).lines(), String::new());
        while let Ok(Some(line)) = lines.next_line().await {
            emit(events, SAID, &Said { text: line.clone() });
            if !line.trim().is_empty() {
                last = line;
            }
        }
        last
    };
    let ((), last) = tokio::join!(pass_on, listen);
    let code = process.wait().await.ok().and_then(|status| status.code());
    let lost = (code == Some(FAILED)).then(|| explain(host, last.trim()));
    emit(events, ENDED, &Ended { code: code.filter(|_| lost.is_none()), lost });
}

fn emit(events: &Events, name: &str, data: &impl serde::Serialize) {
    if let Ok(data) = to_json(data) {
        events.emit(name, data);
    }
}

/// What to do about what `ssh` said last.
fn explain(host: &str, said: &str) -> String {
    if said.contains("Host key verification failed") {
        format!(
            "this computer does not know {host}, or {host} is not the machine it was. Run `ssh {host}` once and compare the \
             fingerprint it shows with that of the machine"
        )
    } else if said.contains("Permission denied") {
        format!("{host} accepts none of your SSH keys, and EveryTest uses no passwords ({said})")
    } else if said.is_empty() {
        "ssh stopped without saying why".to_owned()
    } else {
        said.to_owned()
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    serve(Ssh).await
}
