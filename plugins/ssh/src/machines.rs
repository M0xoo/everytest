//! Computers of a team as the machines of its server: each takes one run at a time.
//!
//! Which run has a computer is written on the computer itself, so it does not matter which server asks, or whether one was
//! started again. `machine.sh` has what is done there.

use std::{collections::HashMap, process::Stdio, sync::Mutex as Held, time::Duration};

use everytest_plugin_sdk::{
    PluginError, Result,
    machines::{List, Offer, Start, Started, Stop, Wants},
    program,
};
use futures_util::future::join_all;
use serde_json::{Map, Value};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

use crate::{explain, quoted, ssh};

const SCRIPT: &str = include_str!("machine.sh");
/// Puts the script where it can also be started without us, and runs it.
const RUN: &str = r#"f="$HOME/.everytest-machine.sh"; cat >"$f.$$" && mv "$f.$$" "$f" && exec sh "$f" "$0" "$@""#;
/// Goes into the home that the script made for a run. There is none any more once the run is over.
const ENTER: &str = r#". "$HOME/everytest-run/.enter""#;
/// How long a computer may take to answer.
const PATIENCE: Duration = Duration::from_secs(40);

/// What a computer says of itself.
struct Look {
    processors: u32,
    memory: u32,
    /// The server and the machine that it is at the moment, with a colon in between.
    claim: String,
}

/// The computers that `hosts` names: a list, or one text with commas.
pub fn hosts(options: &Map<String, Value>) -> Result<Option<Vec<String>>> {
    let hosts: Vec<String> = match options.get("hosts") {
        None => return Ok(None),
        Some(Value::String(hosts)) => hosts.split(',').map(|host| host.trim().to_owned()).collect(),
        Some(Value::Array(hosts)) => hosts.iter().map(|host| host.as_str().unwrap_or_default().to_owned()).collect(),
        Some(_) => Vec::new(),
    };
    if hosts.is_empty() || hosts.iter().any(String::is_empty) {
        return Err(PluginError::invalid("`hosts` is a list of machines, such as [build-1, me@build-2:2222]"));
    }
    Ok(Some(hosts))
}

/// A line for the shell of a computer that runs `command` as the machine `name`.
pub fn entering(name: &str, command: &str) -> Result<String> {
    Ok(format!("sh -c {} {} {}", quoted(ENTER), plain(name)?, quoted(command)))
}

/// Names go into a script, so they have nothing that a shell could take for something else.
fn plain(name: &str) -> Result<&str> {
    let is_plain = !name.is_empty() && name.chars().all(|letter| letter.is_ascii_alphanumeric() || "_-.".contains(letter));
    is_plain.then_some(name).ok_or_else(|| PluginError::invalid(format!("{name:?} is no name for a machine")))
}

/// Has the script do something on `host`, and answers what it printed.
async fn ask(host: &str, words: &[&str]) -> Result<String> {
    let words: Vec<String> = words.iter().map(|word| quoted(word)).collect();
    let command = format!("sh -c {} {}", quoted(RUN), words.join(" "));
    let asked = async {
        let mut process = ssh(host, &command).stdin(Stdio::piped()).spawn().map_err(PluginError::internal)?;
        if let Some(mut input) = process.stdin.take() {
            // If the computer hangs up, what it said says why.
            let _ = input.write_all(SCRIPT.as_bytes()).await;
        }
        program::wait_with_output(process).await.map_err(PluginError::internal)
    };
    let output = timeout(PATIENCE, asked).await.map_err(|_| PluginError::internal(format!("{host} does not answer")))??;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned());
    }
    let said: Vec<String> = String::from_utf8_lossy(&output.stderr).lines().map(str::to_owned).collect();
    let problem = explain(host, &said);
    // The keys and the known computers are those of the user that the server runs as, who may not be whoever reads this.
    let who = if problem.contains("`ssh ") { user().await } else { None };
    let who = who.map(|user| format!(". All of this is about {user}, the user of the server: put `sudo -u {user}` in front"));
    Err(PluginError::internal(format!("{host}: {problem}{}", who.unwrap_or_default())))
}

async fn user() -> Option<String> {
    let said = program::output(Command::new("id").arg("-un")).await.ok().filter(|said| said.status.success())?;
    Some(String::from_utf8_lossy(&said.stdout).trim().to_owned())
}

async fn look(host: &str) -> Result<Look> {
    let answer = ask(host, &["look"]).await?;
    // A login shell may greet before.
    let mut words = answer.lines().last().unwrap_or_default().split(' ');
    let mut number = || words.next().and_then(|word| word.parse().ok());
    let (Some(processors), Some(memory)) = (number(), number()) else {
        return Err(PluginError::internal(format!("{host} does not say what it has, but {answer:?}")));
    };
    Ok(Look { processors, memory, claim: words.next().unwrap_or_default().to_owned() })
}

async fn look_at(hosts: &[String]) -> Vec<(&String, Result<Look>)> {
    join_all(hosts.iter().map(|host| async move { (host, look(host).await) })).await
}

/// Where the machines are that this process has met.
#[derive(Default)]
pub struct Places(Held<HashMap<String, String>>);

impl Places {
    /// The computer that is the machine `name`.
    pub async fn find(&self, hosts: &[String], name: &str) -> Result<String> {
        let known = self.0.lock().unwrap().get(name).filter(|host| hosts.contains(host)).cloned();
        if let Some(host) = known {
            return Ok(host);
        }
        for (host, look) in look_at(hosts).await {
            if look.is_ok_and(|look| look.claim.split_once(':').is_some_and(|(_, claimed)| claimed == name)) {
                self.0.lock().unwrap().insert(name.to_owned(), host.clone());
                return Ok(host.clone());
            }
        }
        Err(PluginError::invalid(format!("there is no machine {name}")))
    }

    /// The least that any of them has. One that is off now does not keep the server from starting.
    pub async fn offer(&self, hosts: &[String]) -> Offer {
        let (mut least, mut problems) = (None, Vec::new());
        for (_, look) in look_at(hosts).await {
            match look {
                Ok(Look { processors, memory, .. }) => {
                    let (most_processors, most_memory) = least.unwrap_or((processors, memory));
                    least = Some((processors.min(most_processors), memory.min(most_memory)));
                }
                Err(error) => problems.push(error.message),
            }
        }
        let (processors, memory) = least.unwrap_or((1, 1));
        Offer { processors, memory: memory.max(1), start: 0.0, minute: 0.0, least: 0, problems }
    }

    pub async fn start(&self, hosts: &[String], start: Start) -> Result<Started> {
        let Start { owner, name, seconds, wants: Wants { system, processor, memory, region, labels } } = start;
        if region.is_some() || !labels.is_empty() {
            return Err(PluginError::invalid("nobody can choose a region or labels here"));
        }
        let (claim, seconds, memory) =
            (format!("{}:{}", plain(&owner)?, plain(&name)?), seconds.to_string(), memory.unwrap_or(0).to_string());
        let (system, processor) = (system.unwrap_or_default(), processor.unwrap_or_default());
        let words = ["start", &owner, &name, &seconds, &system, &processor, &memory];

        let mut looks = look_at(hosts).await;
        // It may have been asked for before.
        looks.sort_by_key(|(_, look)| {
            look.as_ref().map_or(3, |look| if look.claim == claim { 0 } else { 1 + u8::from(!look.claim.is_empty()) })
        });
        let (mut taken, mut problems) = (Vec::new(), Vec::new());
        for (host, look) in looks {
            let answer = match look {
                Err(error) => Err(error),
                // Whether it would do is still worth knowing.
                Ok(_) => ask(host, &words).await,
            };
            match answer.as_deref().map(|answer| answer.lines().last().unwrap_or_default()) {
                Ok("on") => {
                    self.0.lock().unwrap().insert(name, host.clone());
                    return Ok(Started { is_on: true, why: None });
                }
                Ok("taken") => taken.push(host.as_str()),
                Ok("other") => {}
                Ok(answer) => problems.push(format!("{host} answers {answer:?}")),
                Err(error) => problems.push(error.message.clone()),
            }
        }
        if !taken.is_empty() {
            problems.insert(0, format!("other runs have {}", taken.join(" and ")));
            return Ok(Started { is_on: false, why: Some(problems.join("; ")) });
        }
        if problems.is_empty() {
            return Err(PluginError::invalid("none of the `hosts` is such a machine"));
        }
        Err(PluginError::internal(problems.join("; ")))
    }

    pub async fn stop(&self, hosts: &[String], Stop { owner, name }: Stop) -> Result<()> {
        let words = ["stop", plain(&owner)?, plain(&name)?];
        let known = self.0.lock().unwrap().get(&name).cloned();
        let hosts = known.as_ref().map_or(hosts, std::slice::from_ref);
        for stopped in join_all(hosts.iter().map(|host| ask(host, &words))).await {
            // What is on a computer that does not answer is stopped once the server finds it there again, or ends by itself.
            if let Err(error) = stopped {
                eprintln!("  ! machines: {error}");
            }
        }
        self.0.lock().unwrap().remove(&name);
        Ok(())
    }

    /// Those of `owner`. What is on a computer that does not answer ends by itself.
    pub async fn list(&self, hosts: &[String], List { owner }: &List) -> Vec<String> {
        let looks = look_at(hosts).await.into_iter().filter_map(|(_, look)| look.ok());
        looks
            .filter_map(|look| look.claim.split_once(':').filter(|(its, _)| its == owner).map(|(_, name)| name.to_owned()))
            .collect()
    }
}
