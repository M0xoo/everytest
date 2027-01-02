//! What a plugin that keeps the entries or the files of a server has to be able to do.

use std::{
    path::Path,
    process,
    time::{SystemTime, UNIX_EPOCH},
};

use everytest_engine::Result;
use everytest_protocol::{
    Method, SessionId,
    connection::Target,
    files::{DROP, Drop, FETCH, Fetch, KEEP, Keep},
    from_json,
    storage::{Change, Entry, LIST, List, READ, Read, WRITE, Write},
};
pub use everytest_protocol::{files::KIND as FILES, storage::KIND};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::time::timeout;

use super::{Checked, Checks, SOON, close, later, open, options_of, stranger};
use crate::plugin::Plugin;

type Answer<T> = std::result::Result<T, String>;

/// A file in base64.
const LEFT: &str = "AP/+gA==";

/// Entries and files that only this check knows.
struct Place<'a> {
    plugin: &'a Plugin,
    session: SessionId,
    prefix: String,
}

/// Sees whether a server can keep what it knows with a plugin, and answers whether it can.
pub async fn examine(program: &Path, name: &str, target: &Target) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    checks.tell("refuses an action it does not know", stranger(&plugin, target).await);
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    let session = match open(&plugin, target).await {
        Ok(session) => session,
        Err(problem) => {
            checks.tell("opens", Err(problem));
            return Ok(false);
        }
    };
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let prefix = format!("everytest-plugin-check/{}-{}/", process::id(), since.as_nanos());
    let place = Place { plugin: &plugin, session, prefix };
    let is = |kind: &str| plugin.manifest.kinds.iter().any(|known| known == kind);
    let (has_entries, has_files) = (is(KIND), is(FILES));
    if has_entries {
        checks.tell("keeps a value as it is", place.keeps().await);
        checks.tell("does all changes or none", place.all_or_none().await);
        checks.tell("never gives a key a version it had before", place.new_versions().await);
        checks.tell("lets one of several win that write at once", place.one_wins().await);
        checks.tell("lists a group in the order of the bytes, page by page", place.lists().await);
        checks.tell("forgets what expired", place.forgets(since.as_secs()).await);
    }
    if has_files {
        checks.tell("keeps files, and removes those whose names begin alike", place.files(since.as_secs()).await);
    }
    let left = place.leave(has_entries, has_files).await;
    let prefix = place.prefix;
    checks.tell("closes", close(&plugin, session).await);
    let ended = plugin.hang_up(SOON).await;
    checks.tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    let again = Plugin::start(program, name).await?;
    let still = async {
        left?;
        let place = Place { plugin: &again, session: open(&again, target).await?, prefix };
        let has_entry = !has_entries || place.read("left").await?.is_some_and(|entry| entry.value == json!("here"));
        let has_file = !has_files || place.fetch("left").await?.is_some_and(|bytes| bytes == LEFT);
        if has_entries {
            place.clean().await?;
        }
        if has_files {
            place.drop_all().await?;
        }
        close(&again, place.session).await?;
        match (has_entry, has_file) {
            (true, true) => Ok(String::new()),
            (false, _) => Err("an entry was gone".to_owned()),
            (_, false) => Err("a file was gone".to_owned()),
        }
    };
    checks.tell("still knows it after it was started again", still.await);
    again.hang_up(SOON).await;
    Ok(checks.are_fine)
}

impl Place<'_> {
    async fn ask<T: DeserializeOwned>(&self, action: &str, params: &impl Serialize) -> Answer<T> {
        let answer = timeout(SOON, self.plugin.ask(Method::Call, Some(self.session), Some(action), params)).await;
        let answer = answer.map_err(|_| format!("`{action}` was not answered"))?;
        let answer = answer.map_err(|error| format!("`{action}` failed: {error}"))?;
        from_json(answer.as_deref()).map_err(|error| format!("`{action}` was answered with something else: {error}"))
    }

    async fn read(&self, key: &str) -> Answer<Option<Entry>> {
        self.ask(READ, &Read { key: format!("{}{key}", self.prefix) }).await
    }

    async fn version(&self, key: &str) -> Answer<u64> {
        Ok(self.read(key).await?.ok_or_else(|| format!("\"{key}\" was written, and is not there"))?.version)
    }

    fn of(&self, key: &str, version: Option<u64>, value: Option<Value>) -> Change {
        Change { key: format!("{}{key}", self.prefix), version, value, expires: None }
    }

    async fn write(&self, changes: Vec<Change>) -> Answer<bool> {
        self.ask(WRITE, &Write { changes }).await
    }

    /// Changes one entry, which has to work.
    async fn change(&self, key: &str, version: Option<u64>, value: Option<Value>) -> Answer<()> {
        let is_done = self.write(vec![self.of(key, version, value)]).await?;
        is_done.then_some(()).ok_or_else(|| format!("`write` answered false, though \"{key}\" was at the version it named"))
    }

    /// The entries of the group with this name, or those that are in none of the smaller ones.
    async fn list(&self, group: &str, after: Option<&str>, limit: usize) -> Answer<Vec<Entry>> {
        let group = format!("{}{group}", self.prefix).trim_end_matches('/').to_owned();
        self.ask(LIST, &List { group, after: after.map(str::to_owned), limit }).await
    }

    async fn fetch(&self, name: &str) -> Answer<Option<String>> {
        self.ask(FETCH, &Fetch { name: format!("{}{name}", self.prefix) }).await
    }

    async fn keep(&self, name: &str, bytes: &str, expires: Option<u64>) -> Answer<()> {
        let keep = Keep { name: format!("{}{name}", self.prefix), bytes: bytes.to_owned(), expires };
        self.ask::<Value>(KEEP, &keep).await.map(|_| ())
    }

    async fn drop_all(&self) -> Answer<()> {
        self.ask::<Value>(DROP, &Drop { prefix: self.prefix.clone(), for_good: false }).await.map(|_| ())
    }

    /// Writes what has to be there after a new start.
    async fn leave(&self, has_entries: bool, has_files: bool) -> Answer<()> {
        if has_entries {
            self.change("left", None, Some(json!("here"))).await?;
        }
        if has_files {
            self.keep("left", LEFT, None).await?;
        }
        Ok(())
    }

    async fn keeps(&self) -> Checked {
        if self.read("value").await?.is_some() {
            return Err("`read` has to answer null for a key that was never written".into());
        }
        let value = json!({ "text": "Zoë \"☃\"\n", "many": [1, 2.5, true, null], "deep": { "": {} } });
        self.change("value", None, Some(value.clone())).await?;
        match self.read("value").await? {
            Some(entry) if entry.value != value => Err(format!("{value} was written, and {} read", entry.value)),
            Some(entry) if entry.key != format!("{}value", self.prefix) => Err(format!("the `key` was \"{}\"", entry.key)),
            Some(_) => Ok(String::new()),
            None => Err("it was written, and is not there".into()),
        }
    }

    async fn all_or_none(&self) -> Checked {
        self.change("a", None, Some(json!(1))).await?;
        let version = self.version("a").await?;
        let new = || self.of("b", None, Some(json!(1)));
        for (wrong, what) in [(None, "null, though the key was there"), (Some(version + 1), "another version")] {
            if self.write(vec![new(), self.of("a", wrong, Some(json!(2)))]).await? {
                return Err(format!("`write` has to answer false when a change names {what}"));
            }
            if self.read("b").await?.is_some() || self.read("a").await?.is_none_or(|entry| entry.value != json!(1)) {
                return Err("`write` answered false, and did a part of the changes".into());
            }
        }
        if !self.write(vec![new(), self.of("a", Some(version), Some(json!(2)))]).await? {
            return Err("`write` answered false, though all versions were right".into());
        }
        let are_done = self.read("b").await?.is_some() && self.read("a").await?.is_some_and(|entry| entry.value == json!(2));
        are_done.then(String::new).ok_or_else(|| "`write` answered true, and did not do all of the changes".to_owned())
    }

    async fn new_versions(&self) -> Checked {
        let mut seen = Vec::new();
        self.change("again", None, Some(json!(1))).await?;
        for _ in 0..2 {
            let version = self.version("again").await?;
            seen.push(version);
            self.change("again", Some(version), Some(json!(1))).await?;
            let version = self.version("again").await?;
            seen.push(version);
            self.change("again", Some(version), None).await?;
            if self.read("again").await?.is_some() {
                return Err("an entry that was removed is still there".into());
            }
            self.change("again", None, Some(json!(1))).await?;
        }
        seen.push(self.version("again").await?);
        let mut different = seen.clone();
        different.sort_unstable();
        different.dedup();
        (different.len() == seen.len()).then(String::new).ok_or_else(|| {
            format!(
                "the versions of a key that was changed, removed and written again were {seen:?}. A slow writer would not notice"
            )
        })
    }

    async fn one_wins(&self) -> Checked {
        let write = |number: u32| self.write(vec![self.of("race", None, Some(json!(number)))]);
        let (a, b, c, d) = tokio::join!(write(1), write(2), write(3), write(4));
        let won = [a?, b?, c?, d?].into_iter().filter(|won| *won).count();
        (won == 1)
            .then(String::new)
            .ok_or_else(|| format!("four wrote a key that was not there, and {won} were told that they did"))
    }

    async fn lists(&self) -> Checked {
        // By UTF-16 the last two are the other way round.
        let names = ["B", "a", "a%", "b", "é", "\u{ff5e}", "\u{1f600}"];
        let write = |name: &&str| self.of(&format!("list/{name}"), None, Some(json!(name)));
        if !self.write(names.iter().rev().map(write).collect()).await? {
            return Err("`write` answered false for new keys".into());
        }
        for other in ["lisu", "list0", "list/a/b"] {
            self.change(other, None, Some(json!("in another group"))).await?;
        }
        let said = |entries: &[Entry]| entries.iter().map(|entry| entry.value.clone()).collect::<Vec<_>>();
        let all = said(&self.list("list", None, 100).await?);
        if all != names {
            return Err(format!("the names in the group are {names:?}, and the list was {}", Value::from(all)));
        }
        let page = said(&self.list("list", Some("a"), 2).await?);
        let expected = ["a%", "b"];
        let is_right = page == expected;
        is_right
            .then(String::new)
            .ok_or_else(|| format!("the 2 after \"a\" are {expected:?}, and the list was {}", Value::from(page)))
    }

    async fn forgets(&self, now: u64) -> Checked {
        let expiring = |key: &str, expires| Change { expires: Some(expires), ..self.of(key, None, Some(json!(1))) };
        self.write(vec![expiring("gone/old", now - 10), expiring("gone/new", now + 3600)]).await?;
        if self.read("gone/old").await?.is_some() || self.list("gone", None, 10).await?.len() != 1 {
            return Err("an entry whose `expires` is in the past is still there, or one with an hour left is not".into());
        }
        self.change("gone/old", None, Some(json!(2))).await.map(|()| String::new())
    }

    async fn files(&self, now: u64) -> Checked {
        if self.fetch("run/1.png").await?.is_some() {
            return Err("`fetch` has to answer null for a file that was never kept".into());
        }
        let later = Some(now + 3600);
        // Every byte but the last is one that text cannot have.
        for (name, bytes) in [("run/1.png", "AP/+gA=="), ("run/1.png", "AP/+gAE="), ("run/../2", ""), ("runs", "AA==")] {
            self.keep(name, bytes, later).await?;
            let found = self.fetch(name).await?;
            if found.as_deref() != Some(bytes) {
                return Err(format!("\"{bytes}\" was kept as \"{name}\", and {found:?} fetched"));
            }
        }
        self.keep("run/old", "AA==", Some(now - 10)).await?;
        if self.fetch("run/old").await?.is_some() {
            return Err("a file whose `expires` is in the past is still there".into());
        }
        self.ask::<Value>(DROP, &Drop { prefix: format!("{}run/", self.prefix), for_good: false }).await?;
        if self.fetch("run/1.png").await?.is_some() || self.fetch("run/../2").await?.is_some() {
            return Err("a file is still there after `drop`".into());
        }
        if self.fetch("runs").await?.is_none() {
            return Err("`drop` removed a file whose name does not begin with its `prefix`".into());
        }
        self.drop_all().await.map(|()| String::new())
    }

    /// Removes all that the checks wrote.
    async fn clean(&self) -> Answer<()> {
        let groups = ["", "list", "list/a", "gone"];
        for group in groups {
            let written = self.list(group, None, 1000).await?;
            let removed = |entry: Entry| Change { key: entry.key, version: Some(entry.version), value: None, expires: None };
            self.write(written.into_iter().map(removed).collect()).await?;
        }
        let mut is_empty = true;
        for group in groups {
            is_empty &= self.list(group, None, 1).await?.is_empty();
        }
        is_empty
            .then_some(())
            .ok_or_else(|| format!("what the checks wrote could not be removed. It begins with {}", self.prefix))
    }
}
