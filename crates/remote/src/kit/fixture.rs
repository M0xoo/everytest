//! What something to test has to be able to do.

use std::{env, path::Path, pin::pin, time::Duration};

use everytest_engine::{
    Error, Result,
    plugin::{Answer, received},
};
use everytest_protocol::{
    Action, ActionKind, ErrorCode, Method, SessionId, Setup, Usage, VIEW, View, from_json, is_internal, to_json,
};
use serde_json::{Map, Value};
use tokio::time::timeout;

use super::{Checked, Checks, SOON, close, later, options_of};
use crate::plugin::Plugin;

/// What `plugin new` calls it. In `hello` it has no kind.
pub const KIND: &str = "fixture";

/// How long a check of the plugin gets, and how much later its answer may come.
const SHORT: Duration = Duration::from_millis(300);
const LATE: Duration = Duration::from_secs(5);
/// As long as a test waits for a device to start, or for one that others use.
const LONGEST_OPENING: Duration = Duration::from_secs(600);

/// Sees whether tests can use a plugin, and answers whether they can.
pub async fn examine(program: &Path, name: &str, directory: &Path, options: &Map<String, Value>) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let given = (!options.is_empty()).then(|| to_json(options)).transpose();
    let options = given.map_err(|error| Error::Setup(error.to_string()))?;
    let setup = Setup { directory: directory.to_owned(), env: env::vars().collect(), options, timeout: Some(30_000) };
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    checks.tell("says what a test can do with it", actions(&plugin.manifest.actions));
    checks.tell("opens and closes", whole(&plugin, &setup).await);
    checks.tell("keeps two tests apart", two(&plugin, &setup).await);
    checks.tell("refuses an action it does not know", stranger(&plugin, &setup).await);
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    if plugin.manifest.actions.iter().any(|action| action.kind == ActionKind::Expect) {
        match give_up(&plugin, &setup).await {
            Err(problem) => checks.tell("gives up a check when its time is over", Err(problem)),
            Ok((waited, others)) => {
                if !waited.is_empty() {
                    checks.tell("gives up a check when its time is over", Ok(waited.join(", ")));
                }
                if !others.is_empty() {
                    let names = others.join(", ");
                    println!("  ! Not seen: whether these give up when their time is over, as they need arguments: {names}");
                }
            }
        }
    }
    if plugin.manifest.actions.iter().any(|action| action.name == VIEW) {
        checks.tell("shows what there is to see", view(&plugin, &setup).await);
    }
    let ended = plugin.hang_up(SOON).await;
    checks.tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    Ok(checks.are_fine)
}

fn actions(actions: &[Action]) -> Checked {
    let is_method = |name: &str| {
        let is_letter = |letter: char| letter.is_alphabetic() || letter == '_' || letter == '$';
        name.starts_with(is_letter) && name.chars().all(|letter| is_letter(letter) || letter.is_numeric())
    };
    let mut names = Vec::new();
    for Action { name, description, .. } in actions.iter().filter(|action| !is_internal(&action.name)) {
        if !is_method(name) {
            return Err(format!("\"{name}\" cannot be the name of a method"));
        }
        // A promise of JavaScript is whatever has a `then`.
        if name == "then" {
            return Err("an action called `then` makes `await` wait for it forever".into());
        }
        if names.contains(&name.as_str()) {
            return Err(format!("`{name}` is there twice"));
        }
        if description.trim().is_empty() {
            return Err(format!("`{name}` has no `description`, which is all that a coding agent knows of it"));
        }
        names.push(name);
    }
    if names.is_empty() { Err("its `actions` have nothing that a test can call".into()) } else { Ok(names.join(", ")) }
}

async fn open(plugin: &Plugin, setup: &Setup) -> std::result::Result<SessionId, String> {
    let opened = timeout(LONGEST_OPENING, plugin.open(setup)).await.map_err(|_| "`open` was not answered in 10 minutes")?;
    opened.map(|(session, _)| session).map_err(|error| format!("`open` failed: {error}"))
}

async fn whole(plugin: &Plugin, setup: &Setup) -> Checked {
    let session = open(plugin, setup).await?;
    close(plugin, session).await
}

async fn two(plugin: &Plugin, setup: &Setup) -> Checked {
    let first = open(plugin, setup).await?;
    let mut other = pin!(open(plugin, setup));
    let Ok(second) = timeout(SOON, &mut other).await else {
        // One that has a single device keeps the next test waiting for it.
        close(plugin, first).await?;
        close(plugin, other.await?).await?;
        return Ok("one after the other".into());
    };
    let second = second?;
    if first == second {
        return Err("both have the same session".into());
    }
    close(plugin, first).await?;
    close(plugin, second).await.map_err(|problem| format!("after the other one was closed, {problem}"))?;
    Ok(String::new())
}

/// Asks for one action, and answers with nothing if there was no answer in time.
async fn call(plugin: &Plugin, session: SessionId, action: &str, usage: &Usage) -> Option<Answer> {
    timeout(SHORT + LATE, plugin.ask(Method::Call, Some(session), Some(action), usage)).await.ok()
}

async fn stranger(plugin: &Plugin, setup: &Setup) -> Checked {
    let session = open(plugin, setup).await?;
    let answer = call(plugin, session, "fly", &Usage::default()).await;
    plugin.tell(Method::Close, session);
    match answer {
        Some(Err(error)) if error.code == ErrorCode::Closed => Err(format!("\"fly\" ended it: {error}")),
        Some(Err(_)) => Ok(String::new()),
        Some(Ok(_)) => Err("\"fly\" was answered as if there were such an action".into()),
        None => Err("\"fly\" was not answered".into()),
    }
}

/// Nobody knows here what a check wants to be called with, but all of them end, and none is met together with its opposite.
/// The checks that waited until their time was over, and those that answered something else, as they get no arguments here.
async fn give_up<'p>(plugin: &'p Plugin, setup: &Setup) -> std::result::Result<(Vec<&'p str>, Vec<&'p str>), String> {
    let (mut waited, mut others) = (Vec::new(), Vec::new());
    for Action { name, .. } in plugin.manifest.actions.iter().filter(|action| action.kind == ActionKind::Expect) {
        let session = open(plugin, setup).await?;
        let (mut met, mut has_waited) = (0, false);
        for not in [false, true] {
            let usage = Usage { not, timeout: SHORT.as_millis() as u64, ..Usage::default() };
            let answer = call(plugin, session, name, &usage).await;
            let Some(answer) = answer else {
                plugin.tell(Method::Close, session);
                return Err(format!("`{name}` got {} ms and had not answered {} s later", SHORT.as_millis(), LATE.as_secs()));
            };
            if matches!(&answer, Err(error) if error.code == ErrorCode::Closed) {
                return Err(format!("`{name}` without arguments ended it"));
            }
            has_waited |= matches!(&answer, Err(error) if error.code == ErrorCode::Timeout);
            met += u32::from(answer.is_ok());
        }
        plugin.tell(Method::Close, session);
        if met == 2 {
            return Err(format!("`{name}` is met, and with `not` as well. A check that is not met has to answer an error"));
        }
        if has_waited { &mut waited } else { &mut others }.push(name.as_str());
    }
    Ok((waited, others))
}

async fn view(plugin: &Plugin, setup: &Setup) -> Checked {
    let session = open(plugin, setup).await?;
    let answer = call(plugin, session, VIEW, &Usage::default()).await.ok_or("`view` was not answered")?;
    plugin.tell(Method::Close, session);
    let view = received(Ok(answer)).map_err(|error| format!("`view` failed: {error}"))?;
    let view: Option<View> =
        from_json(view.as_deref()).map_err(|error| format!("`view` has to answer a `title` and `lines`: {error}"))?;
    Ok(view.map(|view| view.title).unwrap_or_default())
}
