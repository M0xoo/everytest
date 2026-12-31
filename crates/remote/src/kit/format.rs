//! What a plugin for a format of test files has to be able to do.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use everytest_engine::Result;
pub use everytest_protocol::format::KIND;
use everytest_protocol::{
    ErrorCode, Method, SessionId,
    connection::Target,
    format::{
        BEGAN, Batch, Began, CLAIMS, COLLECT, Claimed, Collected, ENDED, Ended, Offered, Original, RUN, Station, TRANSLATE, Turn,
        Worker, Written,
    },
    from_json,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;
use tokio::time::timeout;

use super::{Checked, Checks, SOON, later, open, options_of};
use crate::plugin::Plugin;

/// How long tests may run.
const LONG: Duration = Duration::from_secs(60);

/// Sees whether EveryTest can run the files of a format, and answers whether it can. `files` are examples of them.
pub async fn examine(program: &Path, name: &str, target: &Target, files: &[PathBuf]) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    let runs = plugin.manifest.actions.iter().any(|action| action.name == RUN);
    checks.tell("says which options it has", options_of(&plugin.manifest));
    match open(&plugin, target).await {
        Ok(session) => {
            checks.tell("leaves files to others", leaves(&plugin, session, &target.directory).await);
            for file in files {
                let file = target.directory.join(file);
                if !runs {
                    let what = format!("makes tests of {}", file.display());
                    checks.tell(&what, translates(&plugin, session, &file).await);
                    continue;
                }
                let found = collects(&plugin, session, &file).await;
                let (count, goes_on) = found.as_ref().map_or((0, false), |found| *found);
                let said = found.map(|(count, _)| format!("{count} tests"));
                checks.tell(&format!("finds the tests of {}", file.display()), said);
                if count > 0 {
                    let all: Vec<_> = (0..count).collect();
                    checks.tell("runs them all", runs_them(program, name, target, &file, &all, goes_on).await);
                    checks.tell(
                        "runs the last of them alone",
                        runs_them(program, name, target, &file, &all[count - 1..], goes_on).await,
                    );
                }
            }
            if files.is_empty() {
                println!("  - no file was tried; name some of the format: everytest plugin check {name} -- one.file");
            }
            checks.tell("refuses an action it does not know", stranger(&plugin, session).await);
        }
        Err(problem) => checks.tell("opens", Err(problem)),
    }
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    let ended = plugin.hang_up(SOON).await;
    checks.tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    Ok(checks.are_fine)
}

async fn ask<T: DeserializeOwned>(
    plugin: &Plugin,
    session: SessionId,
    action: &str,
    params: &impl Serialize,
) -> std::result::Result<T, String> {
    let answer = timeout(SOON, plugin.ask(Method::Call, Some(session), Some(action), params)).await;
    let answer = answer.map_err(|_| format!("`{action}` was not answered"))?;
    let answer = answer.map_err(|error| format!("`{action}` failed: {error}"))?;
    from_json(answer.as_deref()).map_err(|error| format!("the answer of `{action}` cannot be used: {error}"))
}

/// All files of a project are offered, so it must not take what is not its own.
async fn leaves(plugin: &Plugin, session: SessionId, directory: &Path) -> Checked {
    let files = ["package.json", "everytest.config.ts", "tests/login.spec.ts"].map(|file| directory.join(file)).to_vec();
    let claimed: Claimed = ask(plugin, session, CLAIMS, &Offered { files }).await?;
    match claimed.files.first() {
        None => Ok(String::new()),
        Some(file) => Err(format!("it claims {}", file.display())),
    }
}

async fn translates(plugin: &Plugin, session: SessionId, file: &Path) -> Checked {
    let source = fs::read_to_string(file).map_err(|error| error.to_string())?;
    let claimed: Claimed = ask(plugin, session, CLAIMS, &Offered { files: vec![file.to_owned()] }).await?;
    if claimed.files != [file] {
        return Err("`claims` does not take it".into());
    }
    let last = u32::try_from(source.lines().count()).unwrap_or(u32::MAX);
    let original = Original { file: file.to_owned(), source, imported: false };
    let written: Written = ask(plugin, session, TRANSLATE, &original).await?;
    if let Some(mistake) = written.errors.first() {
        return Err(format!("line {}: {}", mistake.line, mistake.message));
    }
    if written.tests == 0 {
        return Err("it says that there is no test in it".into());
    }
    let lines = written.code.lines().count();
    if written.lines.len() != lines {
        return Err(format!("`code` has {lines} lines, and `lines` says where {} of them come from", written.lines.len()));
    }
    if let Some(line) = written.lines.iter().find(|line| **line == 0 || **line > last) {
        return Err(format!("`lines` has {line}, and the file has the lines 1 to {last}"));
    }
    Ok(format!("{} tests", written.tests))
}

async fn collects(plugin: &Plugin, session: SessionId, file: &Path) -> std::result::Result<(usize, bool), String> {
    let source = fs::read_to_string(file).map_err(|error| error.to_string())?;
    let claimed: Claimed = ask(plugin, session, CLAIMS, &Offered { files: vec![file.to_owned()] }).await?;
    if claimed.files != [file] {
        return Err("`claims` does not take it".into());
    }
    let last = u32::try_from(source.lines().count()).unwrap_or(u32::MAX);
    let original = Original { file: file.to_owned(), source, imported: false };
    let collected: Collected = ask(plugin, session, COLLECT, &original).await?;
    if let Some(mistake) = collected.errors.first() {
        return Err(format!("line {}: {}", mistake.line, mistake.message));
    }
    if let Some(test) = collected.tests.iter().find(|test| test.line == 0 || test.line > last) {
        return Err(format!("\"{}\" is at line {}, and the file has the lines 1 to {last}", test.title, test.line));
    }
    match collected.tests.len() {
        0 => Err("it says that there is no test in it".into()),
        count => Ok((count, collected.goes_on)),
    }
}

/// Runs tests the way a worker does, those after a failed one in a worker of their own.
async fn runs_them(program: &Path, name: &str, target: &Target, file: &Path, tests: &[usize], goes_on: bool) -> Checked {
    let mut left = tests;
    let mut failed = 0;
    while !left.is_empty() {
        let plugin = Plugin::start(program, name).await.map_err(|error| error.to_string())?;
        let station = Station {
            directory: target.directory.clone(),
            options: target.options.clone(),
            env: std::env::vars().collect(),
            worker: Worker { index: 0, parallel_index: 0 },
        };
        let opened = timeout(SOON, plugin.open(&station)).await.map_err(|_| "`open` was not answered")?;
        let (session, mut events) = opened.map_err(|error| format!("`open` failed: {error}"))?;
        let turns = left.iter().map(|index| Turn { index: *index, attempt: 0, retries: 0, timeout: 30_000 });
        let batch = Batch { file: file.to_owned(), tests: turns.collect(), keep: false };
        let answer = timeout(LONG, plugin.ask(Method::Call, Some(session), Some(RUN), &batch)).await;
        answer.map_err(|_| "`run` was not answered in 60 s")?.map_err(|error| format!("`run` failed: {error}"))?;
        let mut began = None;
        let mut has_failed = false;
        while let Ok((event, data)) = events.try_recv() {
            let wrong = |error| format!("the event `{event}` cannot be used: {error}");
            if event == BEGAN {
                let Began { index } = from_json(data.as_deref()).map_err(wrong)?;
                if has_failed && !goes_on {
                    return Err(format!(
                        "the test {index} began after one that failed; `run` has to end there, or `collect` to say `goes_on`"
                    ));
                }
                if left.first() != Some(&index) {
                    return Err(format!("the test {index} began, and it was the turn of {:?}", left.first()));
                }
                began = Some(index);
            } else if event == ENDED {
                let ended: Ended = from_json(data.as_deref()).map_err(wrong)?;
                if began.take() != Some(ended.index) {
                    return Err(format!("the test {} ended, and did not begin", ended.index));
                }
                if !["passed", "failed", "skipped"].contains(&ended.status.as_str()) {
                    return Err(format!("the status \"{}\" is none of passed, failed and skipped", ended.status));
                }
                has_failed = ended.status == "failed" || !ended.errors.is_empty();
                failed += usize::from(has_failed);
                left = &left[1..];
            }
        }
        if (!has_failed || goes_on) && !left.is_empty() {
            return Err(format!("`run` was answered, and the test {} has not ended", left[0]));
        }
        plugin.hang_up(SOON).await;
    }
    Ok(format!("{} passed or were skipped, {failed} failed", tests.len() - failed))
}

async fn stranger(plugin: &Plugin, session: SessionId) -> Checked {
    match timeout(SOON, plugin.ask(Method::Call, Some(session), Some("fly"), &json!({}))).await {
        Ok(Err(error)) if error.code == ErrorCode::Unsupported => Ok(String::new()),
        Ok(Err(error)) => Err(format!("\"fly\" was answered with the code {:?} and not `unsupported`: {error}", error.code)),
        Ok(Ok(_)) => Err("\"fly\" was answered as if there were such an action".into()),
        Err(_) => Err("\"fly\" was not answered".into()),
    }
}
