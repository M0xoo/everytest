//! What a plugin for a format of test files has to be able to do.

use std::{
    fs,
    path::{Path, PathBuf},
};

use everytest_engine::Result;
pub use everytest_protocol::format::KIND;
use everytest_protocol::{
    ErrorCode, Method, SessionId,
    connection::Target,
    format::{CLAIMS, Claimed, Offered, Original, TRANSLATE, Written},
    from_json,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;
use tokio::time::timeout;

use super::{Checked, Checks, SOON, later, open, options_of};
use crate::plugin::Plugin;

/// Sees whether EveryTest can run the files of a format, and answers whether it can. `files` are examples of them.
pub async fn examine(program: &Path, name: &str, target: &Target, files: &[PathBuf]) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    match open(&plugin, target).await {
        Ok(session) => {
            checks.tell("leaves files to others", leaves(&plugin, session, &target.directory).await);
            for file in files {
                let file = target.directory.join(file);
                let what = format!("makes tests of {}", file.display());
                checks.tell(&what, translates(&plugin, session, &file).await);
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

async fn stranger(plugin: &Plugin, session: SessionId) -> Checked {
    match timeout(SOON, plugin.ask(Method::Call, Some(session), Some("fly"), &json!({}))).await {
        Ok(Err(error)) if error.code == ErrorCode::Unsupported => Ok(String::new()),
        Ok(Err(error)) => Err(format!("\"fly\" was answered with the code {:?} and not `unsupported`: {error}", error.code)),
        Ok(Ok(_)) => Err("\"fly\" was answered as if there were such an action".into()),
        Err(_) => Err("\"fly\" was not answered".into()),
    }
}
