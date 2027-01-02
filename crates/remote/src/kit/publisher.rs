//! What a plugin that proposes repairs to people has to be able to do.

use std::path::Path;

use everytest_engine::Result;
pub use everytest_protocol::publisher::KIND;
use everytest_protocol::{connection::Target, publisher::PROPOSE};

use super::{Checks, later, options_of, stranger};
use crate::plugin::Plugin;

/// Sees whether it is ready to propose something. It is asked for no proposal, as people would get it.
pub async fn examine(program: &Path, name: &str, target: &Target) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    let can = plugin.manifest.actions.iter().any(|action| action.name == PROPOSE);
    let can = if can { Ok(String::new()) } else { Err(format!("`{PROPOSE}` is not among its `actions`")) };
    checks.tell("says that it can propose a repair, which is not tried here", can);
    checks.tell("is ready with these options, and refuses an action it does not know", stranger(&plugin, target).await);
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    Ok(checks.are_fine)
}
