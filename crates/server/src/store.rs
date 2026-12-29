//! What the server knows, wherever the plugin keeps it.

use std::path::Path;

use everytest_engine::{Error, Result};
use everytest_protocol::{
    Method, PluginError, SessionId,
    connection::Target,
    from_json,
    store::{Change, Entry, KIND, LIST, List, READ, Read, WRITE, Write},
};
use everytest_remote::plugin::{Plugin, locate};
use serde::{Serialize, de::DeserializeOwned};

use crate::config::Chosen;

/// How many entries are asked for at once.
const PAGE: usize = 500;

/// A plugin with the one session that the server has of it.
pub struct Opened {
    plugin: Plugin,
    session: SessionId,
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
        Ok(Self { plugin, session })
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
        let mut after = None;
        loop {
            let list = List { prefix: prefix.to_owned(), after: after.take(), limit: PAGE };
            let entries: Vec<Entry> = self.0.ask(LIST, &list).await?;
            let is_last = entries.len() < PAGE;
            after = entries.last().map(|entry| entry.key.clone());
            for Entry { key, value, version } in entries {
                let value = serde_json::from_value(value);
                let value = value.map_err(|error| PluginError::internal(format!("cannot read the entry {key}: {error}")))?;
                all.push((key.strip_prefix(prefix).unwrap_or_default().to_owned(), Found { value, version }));
            }
            if is_last {
                return Ok(all);
            }
        }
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
