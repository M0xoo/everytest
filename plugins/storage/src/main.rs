//! Keeps what a server of EveryTest knows in one file, which is an SQLite database.

use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    connection::Target,
    files::{self, DROP, Drop, FETCH, Fetch, KEEP, Keep},
    from_json, serve,
    storage::{self, Change, Entry, LIST, List, READ, Read, WRITE, Write},
    to_json,
};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde_json::value::RawValue;

const TABLES: &str = "
    PRAGMA journal_mode = WAL;
    PRAGMA secure_delete = ON;
    CREATE TABLE IF NOT EXISTS entries (key TEXT PRIMARY KEY, value TEXT NOT NULL, version INTEGER NOT NULL, expires INTEGER) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS expiring ON entries (expires) WHERE expires IS NOT NULL;
    CREATE TABLE IF NOT EXISTS files (name TEXT PRIMARY KEY, bytes BLOB NOT NULL, expires INTEGER);
    CREATE INDEX IF NOT EXISTS expiring_files ON files (expires) WHERE expires IS NOT NULL;
    CREATE TABLE IF NOT EXISTS versions (last INTEGER NOT NULL);
    INSERT INTO versions SELECT 0 WHERE NOT EXISTS (SELECT 1 FROM versions);
";

/// How many changes one write can have. This plugin could do more, but not every other one.
const MOST: usize = 100;

struct Storage;

struct Entries(Mutex<Connection>);

fn told(error: rusqlite::Error) -> PluginError {
    PluginError::internal(error)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl Entries {
    fn open(file: &Path) -> rusqlite::Result<Self> {
        let connection = Connection::open(file)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.execute_batch(TABLES)?;
        Ok(Self(Mutex::new(connection)))
    }

    fn read(&self, key: &str) -> rusqlite::Result<Option<Entry>> {
        let connection = self.0.lock().unwrap();
        let sql = "SELECT key, value, version FROM entries WHERE key = ?1 AND (expires IS NULL OR expires > ?2)";
        connection.prepare_cached(sql)?.query_row(params![key, now()], entry).optional()
    }

    fn list(&self, list: &List) -> rusqlite::Result<Vec<Entry>> {
        let connection = self.0.lock().unwrap();
        let sql = "SELECT key, value, version FROM entries WHERE key > ?1 || ?2 AND key < ?5 AND instr(substr(key, length(?1) + 1), '/') = 0 AND (expires IS NULL OR expires > ?3) ORDER BY key LIMIT ?4";
        let mut statement = connection.prepare_cached(sql)?;
        // The sign after `/` is 0.
        let after = list.after.as_deref().unwrap_or_default();
        statement
            .query_map(params![format!("{}/", list.group), after, now(), list.limit, format!("{}0", list.group)], entry)?
            .collect()
    }

    fn write(&self, changes: &[Change]) -> rusqlite::Result<bool> {
        let mut connection = self.0.lock().unwrap();
        let writing = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        writing.execute("DELETE FROM entries WHERE expires <= ?1", [now()])?;
        for change in changes {
            let sql = "SELECT version FROM entries WHERE key = ?1";
            let version: Option<u64> = writing.query_row(sql, [&change.key], |row| row.get(0)).optional()?;
            if version != change.version {
                return Ok(false);
            }
        }
        for change in changes {
            let Some(value) = &change.value else {
                writing.execute("DELETE FROM entries WHERE key = ?1", [&change.key])?;
                continue;
            };
            let version: u64 = writing.query_row("UPDATE versions SET last = last + 1 RETURNING last", [], |row| row.get(0))?;
            writing.execute(
                "INSERT OR REPLACE INTO entries (key, value, version, expires) VALUES (?1, ?2, ?3, ?4)",
                params![change.key, value.to_string(), version, change.expires],
            )?;
        }
        writing.commit()?;
        Ok(true)
    }

    fn keep(&self, name: &str, bytes: &[u8], expires: Option<u64>) -> rusqlite::Result<()> {
        let connection = self.0.lock().unwrap();
        connection.execute("DELETE FROM files WHERE expires <= ?1", [now()])?;
        connection
            .execute("INSERT OR REPLACE INTO files (name, bytes, expires) VALUES (?1, ?2, ?3)", params![name, bytes, expires])?;
        Ok(())
    }

    fn fetch(&self, name: &str) -> rusqlite::Result<Option<Vec<u8>>> {
        let connection = self.0.lock().unwrap();
        let sql = "SELECT bytes FROM files WHERE name = ?1 AND (expires IS NULL OR expires > ?2)";
        connection.prepare_cached(sql)?.query_row(params![name, now()], |row| row.get(0)).optional()
    }

    fn drop(&self, prefix: &str) -> rusqlite::Result<()> {
        let connection = self.0.lock().unwrap();
        connection.execute("DELETE FROM files WHERE name >= ?1 AND substr(name, 1, length(?1)) = ?1", [prefix])?;
        // Until then the file beside the database still has what was removed.
        connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
    }
}

fn entry(row: &Row<'_>) -> rusqlite::Result<Entry> {
    let value: String = row.get(1)?;
    let value = serde_json::from_str(&value)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, error.into()))?;
    Ok(Entry { key: row.get(0)?, value, version: row.get(2)? })
}

impl Plugin for Storage {
    type Session = Entries;

    fn name(&self) -> &str {
        "storage"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        let action = |name: &str, kind, description: &str| Action { name: name.into(), description: description.into(), kind };
        vec![
            action(READ, ActionKind::Read, "An entry"),
            action(LIST, ActionKind::Read, "The entries whose keys begin alike"),
            action(WRITE, ActionKind::Act, "Changes entries, all or none"),
            action(KEEP, ActionKind::Act, "Keeps a file"),
            action(FETCH, ActionKind::Read, "What is in a file"),
            action(DROP, ActionKind::Act, "Removes the files whose names begin alike"),
        ]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        Some(vec![Setting { name: "file".into(), description: "The database, from the folder of server.yml".into() }])
    }

    fn kinds(&self) -> Vec<String> {
        vec![storage::KIND.into(), files::KIND.into()]
    }

    async fn open(&self, config: Option<&RawValue>, _events: Events) -> Result<Entries> {
        let Target { directory, options } = from_json(config)?;
        let file = options.get("file").and_then(|file| file.as_str());
        let file = directory.join(file.ok_or_else(|| PluginError::invalid("storage needs a `file`"))?);
        Entries::open(&file).map_err(|error| PluginError::invalid(format!("cannot open {}: {error}", file.display())))
    }

    async fn call(&self, entries: &Entries, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            READ => to_json(&entries.read(&from_json::<Read>(params)?.key).map_err(told)?),
            LIST => to_json(&entries.list(&from_json(params)?).map_err(told)?),
            WRITE if from_json::<Write>(params)?.changes.len() > MOST => {
                Err(PluginError::invalid(format!("one write can have {MOST} changes")))
            }
            WRITE => to_json(&entries.write(&from_json::<Write>(params)?.changes).map_err(told)?),
            KEEP => {
                let Keep { name, bytes, expires } = from_json(params)?;
                let bytes = BASE64_STANDARD.decode(bytes).map_err(|error| PluginError::invalid(format!("{name}: {error}")))?;
                to_json(&entries.keep(&name, &bytes, expires).map_err(told)?)
            }
            FETCH => {
                let bytes = entries.fetch(&from_json::<Fetch>(params)?.name).map_err(told)?;
                to_json(&bytes.map(|bytes| BASE64_STANDARD.encode(bytes)))
            }
            DROP => to_json(&entries.drop(&from_json::<Drop>(params)?.prefix).map_err(told)?),
            _ => Err(PluginError::unsupported(action)),
        }
    }

    async fn close(&self, _entries: &Entries) -> Result<()> {
        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Storage).await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn change(key: &str, version: Option<u64>, value: Option<u64>) -> Change {
        Change { key: key.into(), version, value: value.map(|value| json!(value)), expires: None }
    }

    fn entries() -> Entries {
        Entries::open(Path::new(":memory:")).unwrap()
    }

    #[test]
    fn writes_all_or_nothing() {
        let entries = entries();
        assert!(entries.write(&[change("a", None, Some(1)), change("b", None, Some(1))]).unwrap());
        assert!(!entries.write(&[change("c", None, Some(1)), change("a", None, Some(2))]).unwrap());
        assert!(entries.read("c").unwrap().is_none());
        let version = entries.read("a").unwrap().unwrap().version;
        assert!(entries.write(&[change("a", Some(version), Some(2))]).unwrap());
        assert!(!entries.write(&[change("a", Some(version), Some(3))]).unwrap());
        assert_eq!(entries.read("a").unwrap().unwrap().value, json!(2));
    }

    #[test]
    fn a_key_that_was_removed_does_not_get_an_old_version_back() {
        let entries = entries();
        entries.write(&[change("a", None, Some(1))]).unwrap();
        let old = entries.read("a").unwrap().unwrap().version;
        entries.write(&[change("a", Some(old), None)]).unwrap();
        entries.write(&[change("a", None, Some(1))]).unwrap();
        assert!(entries.read("a").unwrap().unwrap().version > old);
    }

    #[test]
    fn lists_a_whole_group_in_order() {
        let entries = entries();
        let keys = ["run/b", "run/a", "run_", "run/a%", "runs", "run/ä", "run/a/b"];
        entries.write(&keys.map(|key| change(key, None, Some(1)))).unwrap();
        let list = |after: Option<&str>, limit| {
            let list = List { group: "run".into(), after: after.map(Into::into), limit };
            entries.list(&list).unwrap().into_iter().map(|entry| entry.key).collect::<Vec<_>>()
        };
        assert_eq!(list(None, 10), ["run/a", "run/a%", "run/b", "run/ä"]);
        assert_eq!(list(Some("a"), 2), ["run/a%", "run/b"]);
    }

    #[test]
    fn what_expired_is_gone_and_can_be_written_again() {
        let entries = entries();
        let gone = Change { expires: Some(now() - 1), ..change("a", None, Some(1)) };
        entries.write(&[gone]).unwrap();
        assert!(entries.read("a").unwrap().is_none());
        assert!(entries.write(&[change("a", None, Some(2))]).unwrap());
        assert_eq!(entries.read("a").unwrap().unwrap().value, json!(2));
    }

    #[test]
    fn a_file_is_there_until_it_is_dropped_or_too_old() {
        let entries = Entries::open(Path::new(":memory:")).unwrap();
        entries.keep("run/a/1.png", b"old", None).unwrap();
        entries.keep("run/a/1.png", b"new", None).unwrap();
        entries.keep("run/ab/1.png", b"other", None).unwrap();
        entries.keep("run/a/2.png", b"late", Some(1)).unwrap();
        assert_eq!(entries.fetch("run/a/1.png").unwrap().unwrap(), b"new");
        assert!(entries.fetch("run/a/2.png").unwrap().is_none());
        entries.drop("run/a/").unwrap();
        assert!(entries.fetch("run/a/1.png").unwrap().is_none());
        assert_eq!(entries.fetch("run/ab/1.png").unwrap().unwrap(), b"other");
    }
}
