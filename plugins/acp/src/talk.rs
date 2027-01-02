//! Talks with a running agent: a message of JSON-RPC on every line, in both directions.

use std::{
    collections::VecDeque,
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_plugin_sdk::{
    Events, PluginError, Result,
    agent::{STEP, Step, Work, Worked},
    to_json,
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    task::JoinHandle,
    time::timeout,
};

use crate::rules;

/// The one of the protocol that we speak.
const VERSION: u64 = 1;
/// Agents answer so while nobody is signed in.
const SIGN_IN: i64 = -32000;
const NO_SUCH_VERSION: i64 = -32022;
const NO_SUCH_METHOD: i64 = -32601;
/// Its last words are the end of what it said.
const LAST_LINES: usize = 40;
/// How long what it complained of may take to arrive once it has ended.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// Ends its agent when it is dropped.
pub struct Talk {
    run: String,
    folder: PathBuf,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    /// The last line that it wrote beside the protocol.
    complained: Arc<Mutex<String>>,
    complaints: JoinHandle<()>,
    last_id: u64,
    session: String,
    /// What the session has cost so far, in dollars.
    cost: Option<f64>,
    _process: Child,
}

/// What came back while it worked.
#[derive(Default)]
struct Heard {
    said: String,
    cost: Option<f64>,
    /// The id and the name of each thing it is about to do.
    /// Some agents name only the tool at first, and what it does with it once it begins.
    about_to: Vec<(String, String)>,
}

enum Failure {
    /// The agent answered with an error.
    Answered(i64, String),
    Broken(PluginError),
}

impl From<PluginError> for Failure {
    fn from(error: PluginError) -> Self {
        Self::Broken(error)
    }
}

impl Talk {
    /// Starts the agent and tells it where it works and which tools there are.
    pub async fn begin(run: &str, work: &Work) -> Result<Self> {
        let failed = |error| PluginError::internal(format!("cannot run `{run}`: {error}"));
        let mut command = shell(run);
        command.current_dir(&work.folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        let mut process = command.spawn().map_err(failed)?;
        let (Some(input), Some(output), Some(errors)) = (process.stdin.take(), process.stdout.take(), process.stderr.take())
        else {
            return Err(PluginError::internal("the agent has no input or output"));
        };
        let complained = Arc::<Mutex<String>>::default();
        let complaints = tokio::spawn({
            let complained = Arc::clone(&complained);
            async move {
                let (mut reader, mut line) = (BufReader::new(errors), Vec::new());
                while matches!(reader.read_until(b'\n', &mut line).await, Ok(1..)) {
                    let text = String::from_utf8_lossy(&line).trim().to_owned();
                    line.clear();
                    if !text.is_empty() {
                        *complained.lock().unwrap() = text;
                    }
                }
            }
        });
        let mut talk = Self {
            run: run.to_owned(),
            folder: work.folder.clone(),
            input,
            output: BufReader::new(output),
            complained,
            complaints,
            last_id: 0,
            session: String::new(),
            cost: None,
            _process: process,
        };
        let about = talk.greet().await?;
        let servers: Vec<_> = work
            .tools
            .iter()
            .filter_map(|tools| {
                let (program, arguments) = tools.command.split_first()?;
                Some(json!({ "name": tools.name, "command": program, "args": arguments, "env": [] }))
            })
            .collect();
        let asked = json!({ "cwd": work.folder, "mcpServers": servers });
        let session = talk.ask("session/new", asked, None).await.map_err(|failure| match failure {
            Failure::Answered(SIGN_IN, _) => {
                let ways: Vec<_> =
                    about["authMethods"].as_array().into_iter().flatten().filter_map(|way| way["name"].as_str()).collect();
                let ways = if ways.is_empty() { String::new() } else { format!(" ({})", ways.join(", ")) };
                PluginError::invalid(format!("nobody is signed in to the agent `{run}`. Sign in with it first{ways}"))
            }
            failure => talk_failed(run, failure),
        })?;
        session["sessionId"]
            .as_str()
            .ok_or_else(|| PluginError::internal(format!("`{run}` began no session")))?
            .clone_into(&mut talk.session);
        Ok(talk)
    }

    /// Agrees on the version. Answers what the agent says about itself.
    async fn greet(&mut self) -> Result<Value> {
        let about = json!({
            "protocolVersion": VERSION,
            "clientCapabilities": {},
            "clientInfo": { "name": "everytest", "version": env!("CARGO_PKG_VERSION") },
        });
        let other = |run: &str, version: &str| {
            PluginError::invalid(format!("`{run}` speaks {version} of the Agent Client Protocol, and we speak version {VERSION}"))
        };
        match self.ask("initialize", about, None).await {
            Ok(answer) if answer["protocolVersion"] == VERSION => Ok(answer),
            Ok(answer) => Err(other(&self.run, &format!("version {}", answer["protocolVersion"]))),
            Err(Failure::Answered(NO_SUCH_VERSION, _)) => Err(other(&self.run, "another version")),
            Err(failure) => Err(talk_failed(&self.run, failure)),
        }
    }

    /// Has it do `task`, and waits for the end.
    pub async fn prompt(&mut self, task: &str, events: &Events) -> Result<Worked> {
        let asked = json!({ "sessionId": self.session, "prompt": [{ "type": "text", "text": task }] });
        let mut heard = Heard::default();
        let answer = self.ask("session/prompt", asked, Some((&mut heard, events))).await;
        for (_, title) in heard.about_to.drain(..) {
            tell(&title, events);
        }
        let answer = answer.map_err(|failure| talk_failed(&self.run, failure))?;
        let why = match answer["stopReason"].as_str() {
            Some("end_turn") => None,
            Some("max_tokens") => Some("The agent stopped: it has no tokens left for this."),
            Some("max_turn_requests") => Some("The agent stopped: it may ask its model no more for this."),
            Some("refusal") => return Err(PluginError::internal(format!("`{}` refused the task", self.run))),
            other => {
                let other = other.unwrap_or("no reason");
                return Err(PluginError::internal(format!("`{}` stopped with {other}", self.run)));
            }
        };
        let mut lines: VecDeque<_> = heard.said.trim().lines().chain(why).collect();
        lines.drain(..lines.len().saturating_sub(LAST_LINES));
        // It counts the whole session.
        let cost = heard.cost.map(|cost| (cost - self.cost.unwrap_or_default()).max(0.0));
        self.cost = heard.cost.or(self.cost);
        Ok(Worked { said: Vec::from(lines).join("\n"), cost, tokens: None })
    }

    /// Sends a request and waits for its answer. What the agent tells or asks meanwhile is taken care of.
    async fn ask(
        &mut self,
        method: &str,
        params: Value,
        mut hears: Option<(&mut Heard, &Events)>,
    ) -> std::result::Result<Value, Failure> {
        self.last_id += 1;
        let id = self.last_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).await?;
        let mut line = Vec::new();
        loop {
            line.clear();
            if !matches!(self.output.read_until(b'\n', &mut line).await, Ok(1..)) {
                return Err(self.ended().await.into());
            }
            // Some agents print more than messages.
            let Ok(mut message) = serde_json::from_slice::<Value>(&line) else { continue };
            let asked = message.get_mut("id").map(Value::take);
            match (message["method"].as_str(), asked) {
                (Some(method), Some(asked)) => {
                    let mut answer = match method {
                        "session/request_permission" => json!({ "result": rules::answer(&self.folder, &message["params"]) }),
                        _ => json!({ "error": { "code": NO_SUCH_METHOD, "message": format!("{method} is not there") } }),
                    };
                    answer["jsonrpc"] = "2.0".into();
                    answer["id"] = asked;
                    self.send(&answer).await?;
                }
                (Some("session/update"), None) => {
                    if let Some((heard, events)) = &mut hears {
                        heard.take_in(&message["params"]["update"], events);
                    }
                }
                (None, Some(asked)) if asked == id => {
                    return match message.get_mut("error") {
                        Some(error) => Err(Failure::Answered(
                            error["code"].as_i64().unwrap_or_default(),
                            error["message"].as_str().unwrap_or("it does not say why").to_owned(),
                        )),
                        None => Ok(message["result"].take()),
                    };
                }
                _ => {}
            }
        }
    }

    async fn send(&mut self, message: &Value) -> Result<()> {
        let line = format!("{message}\n");
        let sent = async {
            self.input.write_all(line.as_bytes()).await?;
            self.input.flush().await
        };
        if sent.await.is_err() {
            return Err(self.ended().await);
        }
        Ok(())
    }

    /// Why there is nobody any more.
    async fn ended(&mut self) -> PluginError {
        let _ = timeout(LAST_WORDS, &mut self.complaints).await;
        let why = self.complained.lock().unwrap().clone();
        let why = if why.is_empty() { String::new() } else { format!(": {why}") };
        PluginError::internal(format!("`{}` ended before it answered{why}", self.run))
    }
}

impl Heard {
    fn take_in(&mut self, update: &Value, events: &Events) {
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => self.said += update["content"]["text"].as_str().unwrap_or_default(),
            Some("tool_call") => {
                // Its last words come after the last thing it did.
                self.said.clear();
                let title = update["title"].as_str().unwrap_or_default();
                if update["status"] == "pending" {
                    let id = update["toolCallId"].as_str().unwrap_or_default();
                    self.about_to.push((id.to_owned(), title.to_owned()));
                } else {
                    tell(title, events);
                }
            }
            Some("tool_call_update") => {
                let Some(at) = self.about_to.iter().position(|(id, _)| update["toolCallId"] == id.as_str()) else { return };
                if let Some(title) = update["title"].as_str() {
                    self.about_to[at].1 = title.to_owned();
                }
                if update["status"].as_str().is_some_and(|status| status != "pending") {
                    tell(&self.about_to.remove(at).1, events);
                }
            }
            Some("usage_update") if update["cost"]["currency"] == "USD" => {
                self.cost = update["cost"]["amount"].as_f64().or(self.cost);
            }
            _ => {}
        }
    }
}

fn tell(title: &str, events: &Events) {
    let text = title.lines().next().unwrap_or_default().to_owned();
    if let Ok(step) = to_json(&Step { text }) {
        events.emit(STEP, step);
    }
}

fn talk_failed(run: &str, failure: Failure) -> PluginError {
    match failure {
        Failure::Answered(_, why) => PluginError::internal(format!("`{run}` failed: {why}")),
        Failure::Broken(error) => error,
    }
}

#[cfg(unix)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", command]);
    shell
}

#[cfg(windows)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("cmd");
    shell.raw_arg(format!("/D /S /C \"{command}\""));
    shell
}
