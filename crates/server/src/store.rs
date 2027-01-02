//! What the server knows, wherever the plugin keeps it.

use std::{
    env, iter,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_engine::{
    Error, Result,
    plugin::{Event, Plugin, locate},
};
use everytest_protocol::{
    ErrorCode, Method, PluginError, SessionId,
    connection::{self, Data, Start, Target},
    files::{self, DROP, Drop, FETCH, Fetch, KEEP, Keep},
    from_json,
    storage::{self, COPY, Change, Copy, Entry, LIST, List, READ, RESTORE, ROOM, Read, Restore, WRITE, Write},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::{
    sync::{Mutex, mpsc::UnboundedReceiver},
    time::timeout,
};

#[cfg(unix)]
use crate::service;
use crate::{config::Chosen, secret::random, setup::start};

/// How many entries are asked for at once.
const PAGE: usize = 500;
/// How many changes one write can have.
const CHANGES: usize = 100;
/// How large something may be to be kept in an entry, in bytes of JSON. What is larger becomes a file.
const LARGEST_ENTRY: usize = 64 << 10;

/// How long a plugin may take for an answer.
const PATIENCE: Duration = Duration::from_secs(60);
/// For all that there is.
const PATIENCE_FOR_COPY: Duration = Duration::from_secs(60 * 60);

/// A plugin with the one session that the server has of it. If it ends, the next one who needs it starts it again.
pub struct Opened {
    name: String,
    /// What it calls itself. `name` can be a path, which is nobody else's business.
    pub title: String,
    program: PathBuf,
    target: Target,
    kinds: Vec<String>,
    secrets: Vec<String>,
    running: Mutex<Arc<Running>>,
}

struct Running {
    plugin: Plugin,
    session: SessionId,
    /// What nobody may read in an error.
    secrets: Vec<String>,
}

/// A program on a machine. It belongs to the plugin as it runs now, and not to one that is started again.
#[derive(Clone)]
pub struct Joined {
    running: Arc<Running>,
    session: SessionId,
}

fn hide(secrets: &[String], text: &str) -> String {
    secrets.iter().fold(text.to_owned(), |text, secret| text.replace(secret, "***"))
}

impl Running {
    async fn start(name: &str, program: &Path, target: &Target, secrets: &[String]) -> Result<Self> {
        let plugin = Plugin::start(program, name).await?;
        let accepted = plugin.manifest.accepts(target.options.keys());
        accepted.map_err(|error| Error::Setup(format!("the plugin {name}: {}", error.message)))?;
        let opened = plugin.open(target).await;
        let failed = |error: PluginError| hide(secrets, &format!("the plugin {name} does not start: {error}"));
        let (session, _) = opened.map_err(|error| Error::Setup(failed(error)))?;
        Ok(Self { plugin, session, secrets: secrets.to_vec() })
    }

    /// Waits for an answer, but not for ever.
    async fn answer<T>(
        &self,
        asked: impl Future<Output = std::result::Result<T, PluginError>>,
    ) -> std::result::Result<T, PluginError> {
        self.answer_within(PATIENCE, asked).await
    }

    async fn answer_within<T>(
        &self,
        patience: Duration,
        asked: impl Future<Output = std::result::Result<T, PluginError>>,
    ) -> std::result::Result<T, PluginError> {
        let late = |_| PluginError::internal(format!("the plugin {} does not answer", self.plugin.manifest.name));
        timeout(patience, asked).await.map_err(late)?.map_err(|mut error| {
            error.message = hide(&self.secrets, &error.message);
            error
        })
    }
}

impl Opened {
    pub async fn open(chosen: Chosen, kind: &str, directory: &Path) -> Result<Self> {
        let name = chosen.plugin;
        let program = locate(&name, directory).ok_or_else(|| Error::Setup(format!("there is no plugin \"{name}\"")))?;
        let (mut options, mut secrets) = (chosen.options, Vec::new());
        for value in options.values_mut() {
            reveal(value, directory, &mut secrets)?;
        }
        let target = Target { directory: directory.to_owned(), options };
        let running = Running::start(&name, &program, &target, &secrets).await?;
        let title = running.plugin.manifest.name.clone();
        let kinds = running.plugin.manifest.kinds.clone();
        if !kinds.iter().any(|known| known == kind) {
            return Err(Error::Setup(format!("the plugin {name} cannot be used here: its `kinds` do not have \"{kind}\"")));
        }
        Ok(Self { name, title, program, target, kinds, secrets, running: Mutex::new(Arc::new(running)) })
    }

    pub fn is_also(&self, kind: &str) -> bool {
        self.kinds.iter().any(|known| known == kind)
    }

    async fn running(&self) -> std::result::Result<Arc<Running>, PluginError> {
        let mut running = self.running.lock().await;
        if running.plugin.has_ended() {
            eprintln!("  ! the plugin {} ended; it is started again", self.name);
            let again = Running::start(&self.name, &self.program, &self.target, &self.secrets).await;
            *running = Arc::new(again.map_err(PluginError::internal)?);
        }
        Ok(Arc::clone(&running))
    }

    /// Starts `command` on a machine that this plugin has.
    pub async fn connect(
        &self,
        machine: &str,
        command: String,
    ) -> std::result::Result<(Joined, UnboundedReceiver<Event>), PluginError> {
        let mut options = self.target.options.clone();
        options.insert("machine".to_owned(), machine.into());
        let target = Target { directory: self.target.directory.clone(), options };
        let running = self.running().await?;
        let (session, events) = running.answer(running.plugin.open(&target)).await?;
        let joined = Joined { running, session };
        let start = Start { command, here: Vec::new() };
        let started = joined.running.plugin.ask(Method::Call, Some(session), Some(connection::START), &start);
        if let Err(error) = joined.running.answer(started).await {
            joined.end();
            return Err(error);
        }
        Ok((joined, events))
    }

    pub async fn ask<T: DeserializeOwned>(&self, action: &str, params: &impl Serialize) -> std::result::Result<T, PluginError> {
        self.ask_for(PATIENCE, action, params).await
    }

    async fn ask_for<T: DeserializeOwned>(
        &self,
        patience: Duration,
        action: &str,
        params: &impl Serialize,
    ) -> std::result::Result<T, PluginError> {
        let running = self.running().await?;
        let asked = running.plugin.ask(Method::Call, Some(running.session), Some(action), params);
        let answer = running.answer_within(patience, asked).await?;
        from_json(answer.as_deref())
    }
}

impl Joined {
    pub async fn pass_on(&self, data: Vec<u8>) -> std::result::Result<(), PluginError> {
        let data = Data { data };
        let written = self.running.plugin.ask(Method::Call, Some(self.session), Some(connection::WRITE), &data);
        self.running.answer(written).await.map(|_| ())
    }

    pub fn end(&self) {
        self.running.plugin.tell(Method::Close, self.session);
    }
}

/// Puts secrets where the file only names them, as `{ secret: NAME }`.
fn reveal(value: &mut Value, directory: &Path, secrets: &mut Vec<String>) -> Result<()> {
    match value {
        Value::Object(fields) => {
            if let (1, Some(Value::String(name))) = (fields.len(), fields.get("secret")) {
                let secret = env::var(name).ok().or_else(|| of_service(name, directory)).filter(|secret| !secret.is_empty());
                let secret = secret.ok_or_else(|| {
                    let place = if start(directory) == "everytest server" {
                        "where the server starts, with Docker in .env"
                    } else {
                        "in /etc/everytest.env"
                    };
                    Error::Setup(format!("the variable {name} is not set, which server.yml names as a secret. Set it {place}"))
                })?;
                secrets.push(secret.clone());
                *value = secret.into();
                return Ok(());
            }
            fields.values_mut().try_for_each(|value| reveal(value, directory, secrets))
        }
        Value::Array(values) => values.iter_mut().try_for_each(|value| reveal(value, directory, secrets)),
        _ => Ok(()),
    }
}

/// What the service gets told, for who looks after it with a command.
#[cfg(unix)]
fn of_service(name: &str, directory: &Path) -> Option<String> {
    service::variable(name, directory)
}

#[cfg(not(unix))]
fn of_service(_: &str, _: &Path) -> Option<String> {
    None
}

/// What the files of a backup are called.
const ENTRIES: &str = "entries";
const FILES: &str = "files";
/// How much longer a file is kept than its entry, in seconds.
const SPARE: u64 = 24 * 60 * 60;

/// Something that can be too large for an entry.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Large<T> {
    Here(T),
    /// In the file with this name.
    File(String),
}

pub struct Store {
    entries: Opened,
    /// Where files are, if not with the entries.
    files: Option<Opened>,
}

/// What an entry holds, and the version it has to be changed at.
pub struct Found<T> {
    pub value: T,
    pub version: u64,
}

impl Store {
    pub async fn open(storage: Chosen, files: Option<Chosen>, directory: &Path) -> Result<Self> {
        let name = storage.plugin.clone();
        let entries = Opened::open(storage, storage::KIND, directory).await?;
        let files = match files {
            Some(files) => Some(Opened::open(files, files::KIND, directory).await?),
            None if entries.is_also(files::KIND) => None,
            None => return Err(Error::Setup(format!("the plugin {name} keeps no files, so `files` has to name one that does"))),
        };
        Ok(Self { entries, files })
    }

    fn files(&self) -> &Opened {
        self.files.as_ref().unwrap_or(&self.entries)
    }

    pub async fn read<T: DeserializeOwned>(&self, key: String) -> std::result::Result<Option<Found<T>>, PluginError> {
        let Some(entry) = self.entries.ask::<Option<Entry>>(READ, &Read { key }).await? else { return Ok(None) };
        let value = serde_json::from_value(entry.value);
        let value = value.map_err(|error| PluginError::internal(format!("cannot read the entry {}: {error}", entry.key)))?;
        Ok(Some(Found { value, version: entry.version }))
    }

    /// All entries of a group, by their names. `group` is what is before them in their keys.
    pub async fn list<T: DeserializeOwned>(&self, group: &str) -> std::result::Result<Vec<(String, Found<T>)>, PluginError> {
        let mut all = Vec::new();
        loop {
            let after = all.last().map(|(rest, _): &(String, _)| rest.clone());
            let page = self.page(group, after.as_deref(), PAGE).await?;
            let is_last = page.len() < PAGE;
            all.extend(page);
            if is_last {
                return Ok(all);
            }
        }
    }

    /// The first `limit` of them that come later than `after`.
    pub async fn page<T: DeserializeOwned>(
        &self,
        group: &str,
        after: Option<&str>,
        limit: usize,
    ) -> std::result::Result<Vec<(String, Found<T>)>, PluginError> {
        let list = List { group: group.trim_end_matches('/').to_owned(), after: after.map(ToOwned::to_owned), limit };
        let entries: Vec<Entry> = self.entries.ask(LIST, &list).await?;
        // One that mixes them up would show a team what another one has, or never come to an end.
        let mut before = after;
        for entry in &entries {
            let name = entry.key.strip_prefix(group.trim_end_matches('/')).and_then(|rest| rest.strip_prefix('/'));
            let name = name.filter(|name| before.is_none_or(|before| before < *name));
            before = Some(name.ok_or_else(|| PluginError::internal(format!("the storage lists {} for {group}", entry.key)))?);
        }
        let read = |Entry { key, value, version }| {
            let value = serde_json::from_value(value);
            let value = value.map_err(|error| PluginError::internal(format!("cannot read the entry {key}: {error}")))?;
            Ok((key.rsplit('/').next().unwrap_or_default().to_owned(), Found { value, version }))
        };
        entries.into_iter().map(read).collect()
    }

    /// Whether all the plugins here can write a copy of what they keep.
    pub async fn can_copy(&self) -> std::result::Result<bool, PluginError> {
        for plugin in iter::once(&self.entries).chain(&self.files) {
            if !plugin.running().await?.plugin.manifest.actions.iter().any(|action| action.name == COPY) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Writes a copy of everything to the folder `to`.
    pub async fn copy(&self, to: &Path) -> std::result::Result<(), PluginError> {
        self.entries.ask_for::<()>(PATIENCE_FOR_COPY, COPY, &Copy { file: to.join(ENTRIES) }).await?;
        match &self.files {
            Some(files) => files.ask_for(PATIENCE_FOR_COPY, COPY, &Copy { file: to.join(FILES) }).await,
            None => Ok(()),
        }
    }

    /// Brings back what [`Self::copy`] wrote. The files come first, as nobody finds them without the entries.
    pub async fn restore(&self, from: &Path, replace: bool) -> std::result::Result<(), PluginError> {
        if let Some(files) = &self.files {
            files.ask_for::<()>(PATIENCE_FOR_COPY, RESTORE, &Restore { file: from.join(FILES), replace }).await?;
        }
        self.entries.ask_for(PATIENCE_FOR_COPY, RESTORE, &Restore { file: from.join(ENTRIES), replace }).await
    }

    /// For how many more bytes there is room, where the storage says so.
    pub async fn room(&self) -> std::result::Result<Option<u64>, PluginError> {
        let mut least = None;
        for opened in [Some(&self.entries), self.files.as_ref()].into_iter().flatten() {
            let room = match opened.ask::<Option<u64>>(ROOM, &()).await {
                Err(error) if error.code == ErrorCode::Unsupported => None,
                room => room?,
            };
            least = least.into_iter().chain(room).min();
        }
        Ok(least)
    }

    pub async fn keep(&self, name: String, bytes: &[u8], expires: u64) -> std::result::Result<(), PluginError> {
        self.files().ask(KEEP, &Keep { name, bytes: BASE64_STANDARD.encode(bytes), expires: Some(expires) }).await
    }

    pub async fn fetch(&self, name: String) -> std::result::Result<Option<Vec<u8>>, PluginError> {
        let bytes: Option<String> = self.files().ask(FETCH, &Fetch { name }).await?;
        bytes.map(|bytes| BASE64_STANDARD.decode(bytes).map_err(PluginError::internal)).transpose()
    }

    /// Removes all files whose names begin with `prefix`.
    pub async fn drop(&self, prefix: String) -> std::result::Result<(), PluginError> {
        self.files().ask(DROP, &Drop { prefix, for_good: false }).await
    }

    /// Like `drop`, but leaves no old versions that could be brought back.
    pub async fn erase(&self, prefix: String) -> std::result::Result<(), PluginError> {
        self.files().ask(DROP, &Drop { prefix, for_good: true }).await
    }

    /// Puts something away that belongs to an entry which is written next. `prefix` is what the names of its files begin with.
    pub async fn put_away<T: Serialize>(
        &self,
        prefix: String,
        value: T,
        expires: u64,
    ) -> std::result::Result<Large<T>, PluginError> {
        let bytes = serde_json::to_vec(&value).map_err(PluginError::internal)?;
        if bytes.len() <= LARGEST_ENTRY {
            return Ok(Large::Here(value));
        }
        // Never the name of another one, as two may do it at the same time.
        let name = format!("{prefix}{}", random().map_err(PluginError::internal)?);
        // Longer than the entry, as the clock of the files may be another one.
        self.keep(name.clone(), &bytes, expires + SPARE).await?;
        Ok(Large::File(name))
    }

    /// Gets it back.
    pub async fn bring<T: DeserializeOwned>(&self, large: Large<T>) -> std::result::Result<T, PluginError> {
        match large {
            Large::Here(value) => Ok(value),
            Large::File(name) => {
                let bytes = self.fetch(name).await?;
                let bytes = bytes.ok_or_else(|| PluginError::internal("a file of a run is gone"))?;
                serde_json::from_slice(&bytes).map_err(PluginError::internal)
            }
        }
    }

    /// Removes something with all that belongs to it. If that is too much for one write, it removes a part and answers `false`, so
    /// that who asks looks again at what is left and whether it is still allowed. `last` goes last, which has what somebody needs to
    /// go on when this stops in the middle. `held` writes what must not have changed since.
    pub async fn remove(
        &self,
        mut others: Vec<Change>,
        last: Vec<Change>,
        held: Change,
    ) -> std::result::Result<bool, PluginError> {
        if others.len() + last.len() > CHANGES {
            let mut part = others.split_off(others.len().saturating_sub(CHANGES - 1));
            part.push(held);
            self.write(part).await?;
            return Ok(false);
        }
        others.extend(last);
        self.write(others).await
    }

    /// Whether all of it was written. If not, something else was faster, and nothing was.
    pub async fn write(&self, changes: Vec<Change>) -> std::result::Result<bool, PluginError> {
        self.entries.ask(WRITE, &Write { changes }).await
    }
}

/// An entry that must not be there yet.
pub fn new(key: String, value: &impl Serialize, expires: Option<u64>) -> Change {
    Change { key, version: None, value: Some(serde_json::json!(value)), expires }
}

pub fn changed(key: String, version: u64, value: &impl Serialize) -> Change {
    Change { key, version: Some(version), value: Some(serde_json::json!(value)), expires: None }
}

pub fn removed(key: String, version: u64) -> Change {
    Change { key, version: Some(version), value: None, expires: None }
}
