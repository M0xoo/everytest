//! What the server knows, wherever the plugin keeps it.

use std::path::{Path, PathBuf};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_engine::{Error, Result};
use everytest_protocol::{
    Method, PluginError, SessionId,
    connection::{self, Data, Start, Target},
    from_json,
    store::{Change, DROP, Drop, Entry, FETCH, Fetch, KEEP, KIND, Keep, LIST, List, READ, Read, WRITE, Write},
};
use everytest_remote::plugin::{Event, Plugin, locate};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Map;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::config::Chosen;

/// How many entries are asked for at once.
const PAGE: usize = 500;

/// A plugin with the one session that the server has of it.
pub struct Opened {
    plugin: Plugin,
    session: SessionId,
    directory: PathBuf,
}

impl Opened {
    pub async fn open(chosen: Chosen, kind: &str, directory: &Path) -> Result<Self> {
        let name = chosen.plugin;
        let program = locate(&name, directory).ok_or_else(|| Error::Setup(format!("there is no plugin \"{name}\"")))?;
        let plugin = Plugin::start(&program, &name).await?;
        if !plugin.manifest.kinds.iter().any(|known| known == kind) {
            return Err(Error::Setup(format!("the plugin {name} cannot be used here: its `kinds` do not have \"{kind}\"")));
        }
        let target = Target { directory: directory.to_owned(), options: chosen.options };
        let opened = plugin.open(&target).await;
        let (session, _) = opened.map_err(|error| Error::Setup(format!("the plugin {name} does not start: {error}")))?;
        Ok(Self { plugin, session, directory: directory.to_owned() })
    }

    pub fn is_also(&self, kind: &str) -> bool {
        self.plugin.manifest.kinds.iter().any(|known| known == kind)
    }

    /// Starts `command` on a machine that this plugin has.
    pub async fn connect(
        &self,
        machine: &str,
        command: String,
    ) -> std::result::Result<(SessionId, UnboundedReceiver<Event>), PluginError> {
        let options = Map::from_iter([("machine".to_owned(), machine.into())]);
        let target = Target { directory: self.directory.clone(), options };
        let (session, events) = self.plugin.open(&target).await?;
        let started = self.plugin.ask(Method::Call, Some(session), Some(connection::START), &Start { command }).await;
        if let Err(error) = started {
            self.disconnect(session);
            return Err(error);
        }
        Ok((session, events))
    }

    pub async fn pass_on(&self, session: SessionId, data: Vec<u8>) -> std::result::Result<(), PluginError> {
        self.plugin.ask(Method::Call, Some(session), Some(connection::WRITE), &Data { data }).await.map(|_| ())
    }

    pub fn disconnect(&self, session: SessionId) {
        self.plugin.tell(Method::Close, session);
    }

    pub async fn ask<T: DeserializeOwned>(&self, action: &str, params: &impl Serialize) -> std::result::Result<T, PluginError> {
        let answer = self.plugin.ask(Method::Call, Some(self.session), Some(action), params).await?;
        from_json(answer.as_deref())
    }
}

pub struct Store(Opened);

/// What an entry holds, and the version it has to be changed at.
pub struct Found<T> {
    pub value: T,
    pub version: u64,
}

impl Store {
    pub async fn open(chosen: Chosen, directory: &Path) -> Result<Self> {
        Ok(Self(Opened::open(chosen, KIND, directory).await?))
    }

    pub async fn read<T: DeserializeOwned>(&self, key: String) -> std::result::Result<Option<Found<T>>, PluginError> {
        let Some(entry) = self.0.ask::<Option<Entry>>(READ, &Read { key }).await? else { return Ok(None) };
        let value = serde_json::from_value(entry.value);
        let value = value.map_err(|error| PluginError::internal(format!("cannot read the entry {}: {error}", entry.key)))?;
        Ok(Some(Found { value, version: entry.version }))
    }

    /// All entries whose keys begin with `prefix`, with what comes after it.
    pub async fn list<T: DeserializeOwned>(&self, prefix: &str) -> std::result::Result<Vec<(String, Found<T>)>, PluginError> {
        let mut all = Vec::new();
        loop {
            let after = all.last().map(|(rest, _): &(String, _)| rest.clone());
            let page = self.page(prefix, after.as_deref(), PAGE).await?;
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
        prefix: &str,
        after: Option<&str>,
        limit: usize,
    ) -> std::result::Result<Vec<(String, Found<T>)>, PluginError> {
        let list = List { prefix: prefix.to_owned(), after: after.map(|after| format!("{prefix}{after}")), limit };
        let entries: Vec<Entry> = self.0.ask(LIST, &list).await?;
        let read = |Entry { key, value, version }| {
            let value = serde_json::from_value(value);
            let value = value.map_err(|error| PluginError::internal(format!("cannot read the entry {key}: {error}")))?;
            Ok((key.strip_prefix(prefix).unwrap_or_default().to_owned(), Found { value, version }))
        };
        entries.into_iter().map(read).collect()
    }

    pub async fn keep(&self, name: String, bytes: &[u8], expires: u64) -> std::result::Result<(), PluginError> {
        self.0.ask(KEEP, &Keep { name, bytes: BASE64_STANDARD.encode(bytes), expires: Some(expires) }).await
    }

    pub async fn fetch(&self, name: String) -> std::result::Result<Option<Vec<u8>>, PluginError> {
        let bytes: Option<String> = self.0.ask(FETCH, &Fetch { name }).await?;
        bytes.map(|bytes| BASE64_STANDARD.decode(bytes).map_err(PluginError::internal)).transpose()
    }

    /// Removes all files whose names begin with `prefix`.
    pub async fn drop(&self, prefix: String) -> std::result::Result<(), PluginError> {
        self.0.ask(DROP, &Drop { prefix }).await
    }

    /// Whether all of it was written. If not, something else was faster, and nothing was.
    pub async fn write(&self, changes: Vec<Change>) -> std::result::Result<bool, PluginError> {
        self.0.ask(WRITE, &Write { changes }).await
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
