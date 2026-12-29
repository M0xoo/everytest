//! What a plugin that knows secrets has to be able to do.

use std::path::Path;

use everytest_engine::Result;
pub use everytest_protocol::secrets::KIND;
use everytest_protocol::{
    ErrorCode, Method,
    connection::Target,
    secrets::{GET, Wanted},
};
use serde_json::json;
use tokio::time::timeout;

use super::{Checked, Checks, SOON, close, later, open, options_of};
use crate::plugin::Plugin;

/// Sees whether EveryTest can ask a plugin for secrets, and answers whether it can.
pub async fn examine(program: &Path, name: &str, target: &Target) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    let has_get = plugin.manifest.actions.iter().any(|action| action.name == GET);
    checks.tell("has the action `get`", has_get.then(String::new).ok_or_else(|| "its `actions` do not have it".to_owned()));
    checks.tell("says when there is no secret by a name", missing(&plugin, target).await);
    checks.tell("refuses an action it does not know", stranger(&plugin, target).await);
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    let ended = plugin.hang_up(SOON).await;
    checks.tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    Ok(checks.are_fine)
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

async fn stranger(plugin: &Plugin, target: &Target) -> Checked {
    let session = open(plugin, target).await?;
    let answer = timeout(SOON, plugin.ask(Method::Call, Some(session), Some("fly"), &json!({}))).await;
    plugin.tell(Method::Close, session);
    match answer {
        Ok(Err(error)) if error.code == ErrorCode::Unsupported => Ok(String::new()),
        Ok(Err(error)) => Err(format!("\"fly\" was answered with the code {:?} and not `unsupported`: {error}", error.code)),
        Ok(Ok(_)) => Err("\"fly\" was answered as if there were such an action".into()),
        Err(_) => Err("\"fly\" was not answered".into()),
    }
}
