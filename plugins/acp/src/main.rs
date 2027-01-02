//! An agent that speaks version 1 of the Agent Client Protocol: it is told where it works and what to do, says what it does
//! meanwhile, and asks before it does some of it. Nobody is there to answer, so fixed rules do.

mod rules;
mod talk;

use std::{path::PathBuf, process};

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    agent::{KIND, WORK, Work, Worked},
    connection::Target,
    from_json, serve, settings, to_json,
};
use serde_json::{Value, value::RawValue};
use tokio::sync::{Mutex, Notify};

use crate::talk::Talk;

struct Acp;

struct Agent {
    run: String,
    events: Events,
    closed: Notify,
    /// The agent, once it has work. More work goes on with the same one, which remembers the first.
    talk: Mutex<Option<(PathBuf, Talk)>>,
}

impl Plugin for Acp {
    type Session = Agent;

    fn name(&self) -> &str {
        "acp"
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
            "The command, for a shell, that starts your agent with the Agent Client Protocol, such as `opencode acp`",
        )])
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Agent> {
        let Target { options, .. } = from_json(config)?;
        let run = options.get("run").and_then(Value::as_str).unwrap_or_default();
        if run.trim().is_empty() {
            return Err(PluginError::invalid(
                "the option `run` is missing: the command that starts your agent, such as `opencode acp`",
            ));
        }
        Ok(Agent { run: run.to_owned(), events, closed: Notify::new(), talk: Mutex::default() })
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
        let mut talk = self.talk.lock().await;
        // One that failed is not asked again.
        let mut current = match talk.take() {
            Some((folder, current)) if folder == work.folder => current,
            _ => Talk::begin(&self.run, &work).await?,
        };
        let worked = current.prompt(&work.task, &self.events).await?;
        *talk = Some((work.folder, current));
        Ok(worked)
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    serve(Acp).await?;
    // On Windows the runtime would wait for the output of an agent that was ended and still runs. It ends with us.
    process::exit(0)
}
