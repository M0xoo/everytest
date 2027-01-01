//! Reaches a machine with the `ssh` of this computer, and so with its keys, its config and the machines it knows.
//! For a server it is also what has the machines, if it gets several: see [`machines`].

mod machines;

use std::{process::Stdio, sync::Mutex as Held};

use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result, Setting,
    connection::{DATA, Data, ENDED, Ended, KIND, SAID, START, Said, Start, Target, WRITE},
    from_json,
    machines::{KIND as MACHINES, LIST, OFFER, START as START_MACHINE, STOP, Stopped},
    serve, to_json,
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

/// How much of what `ssh` says is looked at.
const SAID_LINES: usize = 50;

#[derive(Default)]
struct Ssh {
    places: machines::Places,
}

enum Session {
    /// The way to one machine.
    Way(Machine),
    /// All that a server has.
    Hosts(Vec<String>),
}

struct Machine {
    host: String,
    /// What a server calls it, if it is one of its machines.
    name: Option<String>,
    events: Events,
    input: Mutex<Option<ChildStdin>>,
    /// Ends the program when it is dropped.
    running: Held<Option<oneshot::Sender<()>>>,
}

impl Plugin for Ssh {
    type Session = Session;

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
        vec![KIND.to_owned(), MACHINES.to_owned()]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        let setting = |name: &str, description: &str| Setting { name: name.to_owned(), description: description.to_owned() };
        Some(vec![
            setting("host", "The machine, as `ssh` takes it"),
            setting("hosts", "For a server: the machines that its runs get, each as `ssh` takes it"),
            setting("machine", "The machine to connect to, which the server fills in"),
        ])
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Session> {
        let Target { options, .. } = from_json(config)?;
        let text = |name: &str| options.get(name).and_then(|text| text.as_str());
        let way = |host, name| Session::Way(Machine { host, name, events, input: Mutex::default(), running: Held::default() });
        if let Some(hosts) = machines::hosts(&options)? {
            let Some(name) = text("machine") else { return Ok(Session::Hosts(hosts)) };
            return Ok(way(self.places.find(&hosts, name).await?, Some(name.to_owned())));
        }
        let host = text("host").unwrap_or_default();
        if host.is_empty() {
            return Err(PluginError::invalid("ssh needs a `host`, such as build-box or me@build-box:2222"));
        }
        Ok(way(host.to_owned(), None))
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        let machine = match session {
            Session::Way(machine) => machine,
            Session::Hosts(hosts) => {
                return match action {
                    OFFER => to_json(&self.places.offer(hosts).await),
                    START_MACHINE => to_json(&self.places.start(hosts, from_json(params)?).await?),
                    STOP => {
                        self.places.stop(hosts, from_json(params)?).await?;
                        to_json(&Stopped::default())
                    }
                    LIST => to_json(&self.places.list(hosts, &from_json(params)?).await),
                    _ => Err(PluginError::unsupported(action)),
                };
            }
        };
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

    async fn close(&self, session: &Session) -> Result<()> {
        if let Session::Way(machine) = session {
            machine.running.lock().unwrap().take();
        }
        Ok(())
    }
}

impl Machine {
    async fn start(&self, command: &str) -> Result<()> {
        let entering = self.name.as_ref().map(|name| machines::entering(name, command)).transpose()?;
        let mut process = ssh(&self.host, entering.as_deref().unwrap_or(command))
            .stdin(Stdio::piped())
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

/// The `ssh` that runs `command` on `host`.
fn ssh(host: &str, command: &str) -> Command {
    let mut ssh = Command::new("ssh");
    ssh.arg("-T")
        .args(OPTIONS.iter().flat_map(|option| ["-o", option]))
        .args(["--", &destination(host), command])
        // `ssh` asks nothing itself, but the one it starts for a jump host would, where nobody sees it.
        .envs([("SSH_ASKPASS_REQUIRE", "force"), ("SSH_ASKPASS", "false")])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    ssh
}

/// One word for any shell.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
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
        let (mut lines, mut said) = (BufReader::new(errors).lines(), Vec::new());
        while let Ok(Some(line)) = lines.next_line().await {
            emit(events, SAID, &Said { text: line.clone() });
            if !line.trim().is_empty() && said.len() < SAID_LINES {
                said.push(line.trim().to_owned());
            }
        }
        said
    };
    let ((), said) = tokio::join!(pass_on, listen);
    let code = process.wait().await.ok().and_then(|status| status.code());
    let lost = (code == Some(FAILED)).then(|| explain(host, &said));
    emit(events, ENDED, &Ended { code: code.filter(|_| lost.is_none()), lost });
}

fn emit(events: &Events, name: &str, data: &impl serde::Serialize) {
    if let Ok(data) = to_json(data) {
        events.emit(name, data);
    }
}

/// The machine as `ssh` takes it: with a port it has to be written as an address.
fn destination(host: &str) -> String {
    if host.contains(':') { format!("ssh://{host}") } else { host.to_owned() }
}

/// What to do about what `ssh` said.
fn explain(host: &str, said: &[String]) -> String {
    let find = |text: &str| said.iter().find(|line| line.contains(text));
    let Some(last) = said.last() else { return "ssh stopped without saying why".to_owned() };
    let command = format!("ssh {}", destination(host));
    // This is all that is left to say of a machine when the way to it is closed.
    let who = if last.contains("UNKNOWN port") { format!("the jump host on the way to {host}") } else { host.to_owned() };
    if find("HOST IDENTIFICATION HAS CHANGED").is_some() {
        format!(
            "{who} shows another host key than before. It was set up again, or something else answers in its place: ask whoever \
             runs it. If the new key is right, remove the old one from your known_hosts and run `{command}` once"
        )
    } else if find("Host key verification failed").is_some() {
        format!(
            "this computer does not know {who} yet. Run `{command}` once and compare the fingerprint it shows with that of the \
             machine"
        )
    } else if let Some(denied) = find("Permission denied") {
        format!(
            "{who} answers, but lets none of your SSH keys in, and EveryTest asks for no passwords. If your key has a passphrase, \
             unlock it first with `ssh-add`. `{command}` has to work without a question ({denied})"
        )
    } else if let Some(gone) = find("Could not resolve hostname").or_else(|| find("timed out")) {
        format!("{gone}. Is it on, and does this computer reach its network (a VPN, for example)?")
    } else {
        said.iter().rfind(|line| !line.contains("UNKNOWN port")).unwrap_or(last).clone()
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    serve(Ssh::default()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn explained(host: &str, said: &[&str]) -> String {
        explain(host, &said.iter().map(ToString::to_string).collect::<Vec<_>>())
    }

    #[test]
    fn says_what_to_do_about_what_ssh_says() {
        let failed = "Host key verification failed.";
        assert!(explained("me@box:2222", &[failed]).contains("does not know me@box:2222 yet. Run `ssh ssh://me@box:2222`"));
        let changed = "@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @";
        assert!(explained("box", &[changed, failed]).starts_with("box shows another host key than before"));
        let denied = "me@box: Permission denied (publickey).";
        assert!(explained("box", &[denied]).contains("`ssh-add`"));
        let closed = "Connection closed by UNKNOWN port 65535";
        assert!(explained("box", &[denied, closed]).starts_with("the jump host on the way to box answers"));
        let unknown = "ssh: Could not resolve hostname way";
        assert!(explained("box", &[unknown, closed]).starts_with("ssh: Could not resolve hostname way. Is it on"));
        assert!(explained("box", &["ssh: connect to host box port 22: Operation timed out"]).contains("a VPN, for example"));
        assert_eq!(
            explained("box", &["kex_exchange_identification: read: reset", closed]),
            "kex_exchange_identification: read: reset"
        );
        assert_eq!(explained("box", &[closed]), closed);
    }
}
