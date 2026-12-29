//! What a report has to be able to do.

use std::{path::Path, sync::Arc};

use everytest_engine::{Result, plugin::received};
pub use everytest_protocol::report::KIND;
use everytest_protocol::{
    ErrorCode, Hello, Manifest, Method, PROTOCOL_VERSION, SessionId, connection::Target, from_json, report::Closing,
};
use serde_json::{Value, json};
use tokio::time::timeout;

use super::{Checked, SOON, options_of};
use crate::plugin::Plugin;

/// The events of a run, as far as a report can want them.
const EVENTS: [&str; 10] =
    ["run", "found", "began", "step_began", "step_ended", "request", "seen", "ended", "printed", "finished"];

/// Sees whether a report does all that EveryTest needs, and answers whether it does.
pub async fn examine(program: &Path, name: &str, target: Target) -> Result<bool> {
    let target = Arc::new(target);
    let plugin = Plugin::start(program, name).await?;
    let mut is_fine = true;
    let mut tell = |what: &str, checked: Checked| match checked {
        Ok(note) if note.is_empty() => println!("  ✓ {what}"),
        Ok(note) => println!("  ✓ {what} ({note})"),
        Err(problem) => {
            is_fine = false;
            println!("  ✗ {what}: {problem}");
        }
    };
    tell("says which options it has", options_of(&plugin.manifest));
    tell("wants at least one event", wants(&plugin));
    tell("refuses an action it does not know", stranger(&plugin, &target).await);
    tell("works with an EveryTest that came later", later(&plugin, &target).await);
    tell("reports a run", whole(&plugin, &target, &run("a", true)).await);
    tell("reports a run that failed before its tests", whole(&plugin, &target, &broken()).await);
    tell("keeps two runs apart", two(&plugin, &target).await);
    let ended = plugin.hang_up(SOON).await;
    tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    Ok(is_fine)
}

fn wants(plugin: &Plugin) -> Checked {
    let names: Vec<_> = plugin.manifest.actions.iter().map(|action| action.name.as_str()).collect();
    let known: Vec<_> = names.iter().copied().filter(|name| EVENTS.contains(name)).collect();
    if known.is_empty() {
        return Err(format!("its `actions` have none of {}", EVENTS.join(", ")));
    }
    let strange: Vec<_> = names.into_iter().filter(|name| !EVENTS.contains(name)).collect();
    if strange.is_empty() { Ok(known.join(", ")) } else { Err(format!("there is no event {}", strange.join(", "))) }
}

async fn open(plugin: &Plugin, target: &Target) -> std::result::Result<SessionId, String> {
    let opened = timeout(SOON, plugin.open(target)).await.map_err(|_| "`open` was not answered".to_owned())?;
    opened.map(|(session, _)| session).map_err(|error| format!("`open` failed: {error}"))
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

/// Neither a higher number, a field, nor a method that came later ends it.
async fn later(plugin: &Plugin, target: &Target) -> Checked {
    let unanswered = |what: &str| format!("{what} was not answered");
    let hello = plugin.ask(Method::Hello, None, None, &Hello { protocol: PROTOCOL_VERSION + 1 });
    let hello = timeout(SOON, hello).await.map_err(|_| unanswered("a `hello` with a higher protocol"))?;
    let hello = hello.map_err(|error| format!("a `hello` with a higher protocol was refused: {error}"))?;
    let manifest: Manifest = from_json(hello.as_deref()).map_err(|error| error.to_string())?;
    manifest.understood()?;
    let unknown = timeout(SOON, plugin.ask(Method::Unknown, None, None, &json!({}))).await;
    let answer = unknown.map_err(|_| unanswered("a method it does not know"))?;
    if !matches!(&answer, Ok(None)) && !matches!(&answer, Ok(Some(answer)) if answer.get() == "null") {
        return Err("a method it does not know has to be answered with null".into());
    }
    let mut events = run("later", true);
    for event in &mut events {
        event["came_later"] = json!({ "a": [1] });
    }
    whole(plugin, target, &events).await
}

/// Tells of a run from its beginning to its end.
async fn whole(plugin: &Plugin, target: &Target, events: &[Value]) -> Checked {
    let session = open(plugin, target).await?;
    let closing = told(plugin, session, events).await?;
    let closed = timeout(SOON, plugin.ask(Method::Close, Some(session), None, &json!({}))).await;
    closed.map_err(|_| "`close` was not answered".to_owned())?.map_err(|error| format!("`close` failed: {error}"))?;
    Ok(closing.lines.join(" / "))
}

async fn told(plugin: &Plugin, session: SessionId, events: &[Value]) -> std::result::Result<Closing, String> {
    let mut answers = Vec::new();
    for event in events {
        let name = event["event"].as_str().unwrap_or_default().to_owned();
        if !plugin.manifest.actions.iter().any(|action| action.name == name) {
            continue;
        }
        let mut params = event.clone();
        params.as_object_mut().and_then(|params| params.remove("event"));
        // Nobody waits for answers during a run, so neither does this.
        let answer = plugin.send(Method::Call, Some(session), Some(&name), &params).map_err(|error| error.to_string())?;
        answers.push((name, answer));
    }
    let mut closing = Closing::default();
    for (name, answer) in answers {
        let answer = timeout(SOON, answer).await.map_err(|_| format!("`{name}` was not answered"))?;
        let answer = received(answer).map_err(|error| format!("`{name}` failed: {error}"))?;
        if name == "finished" {
            let lines: Option<Closing> = from_json(answer.as_deref())
                .map_err(|_| "`finished` has to answer null or `{ \"lines\": [\"…\"] }`".to_owned())?;
            closing = lines.unwrap_or_default();
        }
    }
    Ok(closing)
}

async fn two(plugin: &Plugin, target: &Target) -> Checked {
    let (first, second) = (open(plugin, target).await?, open(plugin, target).await?);
    if first == second {
        return Err("both have the same session".into());
    }
    let (events, others) = (run("first", true), run("second", false));
    for (event, other) in events.iter().zip(&others) {
        told(plugin, first, std::slice::from_ref(event)).await?;
        told(plugin, second, std::slice::from_ref(other)).await?;
    }
    plugin.tell(Method::Close, first);
    plugin.tell(Method::Close, second);
    Ok(String::new())
}

/// A run of three tests: one passes, one fails and passes when it is tried again, one is skipped or fails.
fn run(id: &str, passes: bool) -> Vec<Value> {
    let test = |name: &str, line: u32| {
        json!({ "id": format!("{id}-{name}"), "project": "", "file": "tests/check.spec.ts", "line": line,
            "titles": ["a group \"with\" <signs> & ünïcode", name], "plugins": [] })
    };
    let began = |name: &str, attempt: u32| json!({ "event": "began", "test": format!("{id}-{name}"), "attempt": attempt, "carries_on": false, "at": 5, "worker": 0 });
    let ended = |name: &str, attempt: u32, status: &str| {
        let errors = if status == "failed" {
            json!([{ "message": "Error: expect(received).toBe(expected)\n\nExpected: 1\nReceived: 2", "file": "tests/check.spec.ts", "line": 4 }])
        } else {
            json!([])
        };
        json!({ "event": "ended", "test": format!("{id}-{name}"), "attempt": attempt, "status": status, "is_failure": status == "failed", "tries_again": status == "failed" && name == "flaky", "duration": 12.5, "kept": false,
            "errors": errors, "page_errors": [] })
    };
    let step = |name: &str| {
        [
            json!({ "event": "step_began", "test": format!("{id}-{name}"), "step": 1, "parent": 0, "title": "goto('/')",
                "kind": "pw:api", "start": 1, "file": "tests/check.spec.ts", "line": 3 }),
            json!({ "event": "step_ended", "test": format!("{id}-{name}"), "step": 1, "duration": 2, "error": null, "kept": false }),
        ]
    };
    let mut events = vec![
        json!({ "event": "run", "version": 1, "id": id, "started": 1_798_000_000_000_u64, "root": "/work/shop", "branch": "main" }),
        json!({ "event": "found", "tests": [test("passes", 3), test("flaky", 9), test("last", 15)] }),
        json!({ "event": "printed", "text": "hello\n", "is_error": false }),
    ];
    for (name, attempt, status) in [
        ("passes", 0, "passed"),
        ("flaky", 0, "failed"),
        ("flaky", 1, "passed"),
        ("last", 0, if passes { "skipped" } else { "failed" }),
    ] {
        events.push(began(name, attempt));
        events.extend(step(name));
        events.push(ended(name, attempt, status));
    }
    events.push(json!({ "event": "finished", "passed": passes, "duration": 60, "problem": null }));
    events
}

fn broken() -> Vec<Value> {
    vec![
        json!({ "event": "run", "version": 1, "id": "broken", "started": 1_798_000_000_000_u64, "root": "/work/shop" }),
        json!({ "event": "finished", "passed": false, "duration": 3, "problem": "some test files could not be loaded" }),
    ]
}
