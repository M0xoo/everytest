//! What a plugin that knows secrets has to be able to do.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use everytest_engine::Result;
pub use everytest_protocol::secrets::KIND;
use everytest_protocol::{
    ErrorCode, Method,
    connection::Target,
    from_json,
    secrets::{GET, Wanted},
};
use tokio::time::timeout;

use super::{Checked, Checks, SOON, close, later, open, options_of, stranger};
use crate::plugin::Plugin;

/// Somebody may have to unlock the place first.
const PATIENCE: Duration = Duration::from_secs(60);

/// Sees whether EveryTest can ask a plugin for secrets, and answers whether it can.
///
/// It should know those in `known`.
pub async fn examine(program: &Path, name: &str, target: &Target, known: &[PathBuf]) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    let has_get = plugin.manifest.actions.iter().any(|action| action.name == GET);
    checks.tell("has the action `get`", has_get.then(String::new).ok_or_else(|| "its `actions` do not have it".to_owned()));
    checks.tell("says when there is no secret by a name", missing(&plugin, target).await);
    for secret in known.iter().filter_map(|known| known.to_str()) {
        checks.tell(&format!("knows {secret}"), knows(&plugin, target, secret).await);
    }
    if known.is_empty() {
        println!("  ! Not seen: whether it knows any. Name one it has at the end: -- NAME");
    }
    checks.tell("refuses an action it does not know", stranger(&plugin, target).await);
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    let ended = plugin.hang_up(SOON).await;
    checks.tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    Ok(checks.are_fine)
}

/// Says how long it is, and not what it is.
async fn knows(plugin: &Plugin, target: &Target, name: &str) -> Checked {
    let session = open(plugin, target).await?;
    let answer = timeout(PATIENCE, plugin.ask(Method::Call, Some(session), Some(GET), &Wanted { name: name.to_owned() })).await;
    let answer = answer.map_err(|_| format!("`get` was not answered in {} s", PATIENCE.as_secs()))?;
    let value = answer.map_err(|error| format!("`get` failed: {error}"))?;
    let value: String = from_json(value.as_deref()).map_err(|_| "`get` has to answer a text".to_owned())?;
    close(plugin, session).await?;
    Ok(format!("{} characters", value.chars().count()))
}

async fn missing(plugin: &Plugin, target: &Target) -> Checked {
    let session = open(plugin, target).await?;
    let wanted = Wanted { name: "EVERYTEST_HAS_NO_SUCH_SECRET".to_owned() };
    let answer = timeout(SOON, plugin.ask(Method::Call, Some(session), Some(GET), &wanted)).await;
    match answer.map_err(|_| "`get` was not answered".to_owned())? {
        Err(error) if error.code == ErrorCode::Invalid => close(plugin, session).await,
        Err(error) => Err(format!("the code has to be `invalid`, and was {:?}: {error}", error.code)),
        Ok(_) => Err("`get` answered a name that nobody has, which would be used as a password".into()),
    }
}
