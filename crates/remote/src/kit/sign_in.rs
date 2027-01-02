//! What a plugin that signs people in has to be able to do.

use std::{collections::BTreeMap, path::Path};

use everytest_engine::Result;
pub use everytest_protocol::sign_in::KIND;
use everytest_protocol::{
    ErrorCode, Method,
    connection::Target,
    from_json,
    sign_in::{BEGIN, Begin, FINISH, Finish, Page, Person},
};
use tokio::time::timeout;

use super::{Checked, Checks, SOON, close, later, open, options_of, stranger};
use crate::plugin::Plugin;

/// Sees whether people can sign in to a server with a plugin, as far as that goes without a person.
pub async fn examine(program: &Path, name: &str, target: &Target) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    checks.tell("refuses an action it does not know", stranger(&plugin, target).await);
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    checks.tell("says where the browser has to go", page(&plugin, target).await);
    checks.tell("signs nobody in who comes back with nothing", nobody(&plugin, target, &[]).await);
    let refused = [("error", "access_denied"), ("error_description", "Nobody agreed to this")];
    checks.tell("signs nobody in who was refused", nobody(&plugin, target, &refused).await);
    let ended = plugin.hang_up(SOON).await;
    checks.tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    println!("  Whether the right person is signed in only shows with one: start `everytest server` with it, and sign in");
    Ok(checks.are_fine)
}

const BACK: &str = "http://127.0.0.1:4700/v1/signed-in/check";

async fn begin(plugin: &Plugin, session: everytest_protocol::SessionId, state: &str) -> std::result::Result<Page, String> {
    let begin = Begin { back: BACK.to_owned(), state: state.to_owned() };
    let answer = timeout(SOON, plugin.ask(Method::Call, Some(session), Some(BEGIN), &begin)).await;
    let answer =
        answer.map_err(|_| "`begin` was not answered".to_owned())?.map_err(|error| format!("`begin` failed: {error}"))?;
    from_json(answer.as_deref()).map_err(|error| format!("`begin` has to answer `url` and `kept`: {error}"))
}

async fn page(plugin: &Plugin, target: &Target) -> Checked {
    let session = open(plugin, target).await?;
    let page = begin(plugin, session, "a-state-of-the-check").await?;
    close(plugin, session).await?;
    let is_page = ["https://", "http://"].iter().any(|start| page.url.starts_with(start));
    is_page.then(String::new).ok_or_else(|| format!("`url` has to be the address of a page, and was \"{}\"", page.url))
}

async fn nobody(plugin: &Plugin, target: &Target, brought: &[(&str, &str)]) -> Checked {
    let session = open(plugin, target).await?;
    let state = "a-state-of-the-check";
    let kept = begin(plugin, session, state).await?.kept;
    let mut query: BTreeMap<_, _> = brought.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
    query.insert("state".to_owned(), state.to_owned());
    let finish = Finish { back: BACK.to_owned(), kept, query };
    let answer = timeout(SOON, plugin.ask(Method::Call, Some(session), Some(FINISH), &finish)).await;
    close(plugin, session).await?;
    match answer.map_err(|_| "`finish` was not answered".to_owned())? {
        Err(error) if error.code == ErrorCode::Invalid => Ok(String::new()),
        Err(error) => {
            Err(format!("the code has to be `invalid`, so that the person reads why, and was {:?}: {error}", error.code))
        }
        Ok(answer) => match from_json::<Person>(answer.as_deref()) {
            Ok(person) => Err(format!("it signed in \"{}\", with no proof of who that is", person.name)),
            Err(_) => Err("`finish` answered, and has to fail with the code `invalid`".into()),
        },
    }
}
