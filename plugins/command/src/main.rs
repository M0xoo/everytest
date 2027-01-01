//! An agent that is any command: it gets the task on its stdin, works in the folder, and its last lines are what it says.

use std::{
    collections::VecDeque,
    env, fs,
    path::PathBuf,
    pin::pin,
    process::{self, Stdio},
    time::Duration,
};

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    agent::{KIND, STEP, Step, Tools, WORK, Work, Worked},
    connection::Target,
    from_json, serve, settings, to_json,
};
use serde_json::{Map, Value, json, value::RawValue};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader},
    process::Command,
    sync::Notify,
    time::timeout,
};

/// What it says is the end of what it printed.
const LAST_LINES: usize = 40;
/// How long its last lines may take to arrive. What it left running has the same output, and may never end.
const LAST_WORDS: Duration = Duration::from_secs(1);

struct AnyCommand;

struct Agent {
    run: String,
    events: Events,
    closed: Notify,
}

impl Plugin for AnyCommand {
    type Session = Agent;

    fn name(&self) -> &str {
        "command"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        vec![Action { name: WORK.into(), description: "Does a task in a folder".into(), kind: ActionKind::Act }]
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[(
            "run",
            "The command, for a shell. It reads the task from its stdin. `{tools}` becomes a file that names our MCP server",
        )])
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Agent> {
        let Target { options, .. } = from_json(config)?;
        let run = options.get("run").and_then(Value::as_str).unwrap_or_default();
        if run.trim().is_empty() {
            return Err(PluginError::invalid("the option `run` is missing: the command of your agent"));
        }
        Ok(Agent { run: run.to_owned(), events, closed: Notify::new() })
    }

    async fn call(&self, agent: &Agent, action: &str, params: Option<&RawValue>) -> Result<Json> {
        if action != WORK {
            return Err(PluginError::unsupported(action));
        }
        let work = from_json(params)?;
        tokio::select! {
            worked = agent.work(work) => to_json(&worked?),
            () = agent.closed.notified() => Err(PluginError::closed("the agent was ended")),
        }
    }

    async fn close(&self, agent: &Agent) -> Result<()> {
        agent.closed.notify_one();
        Ok(())
    }
}

impl Agent {
    async fn work(&self, work: Work) -> Result<Worked> {
        let tools = self.run.contains("{tools}").then(|| ToolsFile::write(&work.tools)).transpose()?;
        let run = tools.iter().fold(self.run.clone(), |run, tools| run.replace("{tools}", &format!("\"{}\"", tools.0.display())));
        let failed = |error| PluginError::internal(format!("cannot run `{run}`: {error}"));
        let mut command = shell(&run);
        command.current_dir(&work.folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        let mut process = command.spawn().map_err(failed)?;
        let (input, output, errors) = (process.stdin.take(), process.stdout.take(), process.stderr.take());
        let (mut said, mut complained) = (VecDeque::new(), VecDeque::new());
        let status = {
            let mut talk = pin!(async {
                let tell = async {
                    if let Some(mut input) = input {
                        // One that does not read its task goes on without it.
                        let _ = input.write_all(work.task.as_bytes()).await;
                    }
                };
                tokio::join!(tell, self.follow(output, &mut said), self.follow(errors, &mut complained))
            });
            let mut ended = pin!(process.wait());
            let status = tokio::select! {
                status = &mut ended => {
                    let _ = timeout(LAST_WORDS, talk).await;
                    status
                }
                _ = &mut talk => ended.await,
            };
            status.map_err(failed)?
        };
        if !status.success() {
            let last = if complained.is_empty() { &said } else { &complained };
            let last = last.back().map(|line| format!(": {line}")).unwrap_or_default();
            return Err(PluginError::internal(format!("`{run}` ended with {status}{last}")));
        }
        Ok(Worked { said: said.into_iter().collect::<Vec<_>>().join("\n"), ..Worked::default() })
    }

    /// Tells every line, and keeps the last ones.
    async fn follow(&self, output: Option<impl AsyncRead + Unpin>, last: &mut VecDeque<String>) {
        let Some(output) = output else { return };
        let (mut reader, mut line) = (BufReader::new(output), Vec::new());
        while matches!(reader.read_until(b'\n', &mut line).await, Ok(1..)) {
            let text = String::from_utf8_lossy(&line).trim_end().to_owned();
            line.clear();
            if let Ok(step) = to_json(&Step { text: text.clone() }) {
                self.events.emit(STEP, step);
            }
            if last.len() == LAST_LINES {
                last.pop_front();
            }
            last.push_back(text);
        }
    }
}

/// Names the tools the way most agents read them. Is removed when it is dropped.
struct ToolsFile(PathBuf);

impl ToolsFile {
    fn write(tools: &[Tools]) -> Result<Self> {
        let servers: Map<_, _> = tools
            .iter()
            .filter_map(|tools| {
                let (program, arguments) = tools.command.split_first()?;
                Some((tools.name.clone(), json!({ "command": program, "args": arguments })))
            })
            .collect();
        let file = env::temp_dir().join(format!("everytest-tools-{}.json", std::process::id()));
        fs::write(&file, json!({ "mcpServers": servers }).to_string())
            .map_err(|error| PluginError::internal(format!("cannot write {}: {error}", file.display())))?;
        Ok(Self(file))
    }
}

impl Drop for ToolsFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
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

#[tokio::main]
async fn main() -> std::io::Result<()> {
    serve(AnyCommand).await?;
    // On Windows the runtime would wait for the output of an agent that was ended and still runs. It ends with us.
    process::exit(0)
}
