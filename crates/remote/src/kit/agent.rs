//! What a plugin that has an agent work has to be able to do.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::id,
    time::Duration,
};

use everytest_engine::{Error, Result};
pub use everytest_protocol::agent::KIND;
use everytest_protocol::{
    Method,
    agent::{WORK, Work, Worked},
    connection::Target,
    from_json,
};
use tokio::time::{sleep, timeout};

use super::{Checked, Checks, SOON, close, later, open, options_of, stranger};
use crate::plugin::Plugin;

/// How long an agent may take for the smallest task there is.
const PATIENCE: Duration = Duration::from_secs(180);
const FILE: &str = "done.txt";

/// Sees whether an agent works where it is told to, and ends when it is told to. It gets a real task, and a small one.
pub async fn examine(program: &Path, name: &str, target: &Target) -> Result<bool> {
    let folder = env::temp_dir().join(format!("everytest-agent-{}", id()));
    fs::create_dir_all(&folder).map_err(|source| Error::Io { context: format!("cannot make {}", folder.display()), source })?;
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    checks.tell("refuses an action it does not know", stranger(&plugin, target).await);
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    checks.tell("works in the folder it is given", works(&plugin, target, &folder).await);
    checks.tell("ends when its stdin does, also in the middle of its work", leaves(plugin, target, &folder).await);
    let _ = fs::remove_dir_all(&folder);
    Ok(checks.are_fine)
}

fn small(folder: &Path) -> Work {
    let task = format!("Write a file called {FILE} with the word done in it into this folder. Do nothing else.");
    Work { folder: PathBuf::from(folder), task, tools: Vec::new() }
}

async fn works(plugin: &Plugin, target: &Target, folder: &Path) -> Checked {
    let session = open(plugin, target).await?;
    let answer = timeout(PATIENCE, plugin.ask(Method::Call, Some(session), Some(WORK), &small(folder))).await;
    let answer = answer.map_err(|_| format!("`work` was not answered in {} s", PATIENCE.as_secs()))?;
    let answer = answer.map_err(|error| format!("`work` failed: {error}"))?;
    from_json::<Worked>(answer.as_deref()).map_err(|error| format!("`work` has to answer `said`: {error}"))?;
    close(plugin, session).await?;
    let text = fs::read_to_string(folder.join(FILE)).unwrap_or_default();
    if text.contains("done") { Ok(String::new()) } else { Err(format!("it was asked to write {FILE}, and did not")) }
}

async fn leaves(plugin: Plugin, target: &Target, folder: &Path) -> Checked {
    let session = open(&plugin, target).await?;
    let _answer = plugin.send(Method::Call, Some(session), Some(WORK), &small(folder)).map_err(|error| error.to_string())?;
    sleep(Duration::from_millis(100)).await;
    plugin.hang_up(SOON).await.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned())
}
