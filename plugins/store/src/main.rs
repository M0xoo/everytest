//! Keeps what a server of EveryTest knows in one file, which is an SQLite database.

use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result,
    connection::Target,
    from_json, serve,
    store::{Change, Entry, KIND, LIST, List, READ, Read, WRITE, Write},
    to_json,
};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde_json::value::RawValue;

const TABLES: &str = "
    PRAGMA journal_mode = WAL;
    CREATE TABLE IF NOT EXISTS entries (key TEXT PRIMARY KEY, value TEXT NOT NULL, version INTEGER NOT NULL, expires INTEGER) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS expiring ON entries (expires) WHERE expires IS NOT NULL;
    CREATE TABLE IF NOT EXISTS versions (last INTEGER NOT NULL);
    INSERT INTO versions SELECT 0 WHERE NOT EXISTS (SELECT 1 FROM versions);
";

struct Store;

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
        let sql = "SELECT key, value, version FROM entries WHERE key >= ?1 AND key > ?2 AND substr(key, 1, length(?1)) = ?1
                   AND (expires IS NULL OR expires > ?3) ORDER BY key LIMIT ?4";
        let mut statement = connection.prepare_cached(sql)?;
        let after = list.after.as_deref().unwrap_or_default();
        statement.query_map(params![list.prefix, after, now(), list.limit], entry)?.collect()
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
}

fn entry(row: &Row<'_>) -> rusqlite::Result<Entry> {
    let value: String = row.get(1)?;
    let value = serde_json::from_str(&value)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, error.into()))?;
    Ok(Entry { key: row.get(0)?, value, version: row.get(2)? })
}

impl Plugin for Store {
    type Session = Entries;

    fn name(&self) -> &str {
        "store"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        Vec::new()
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    async fn open(&self, config: Option<&RawValue>, _events: Events) -> Result<Entries> {
        let Target { directory, options } = from_json(config)?;
        let file = options.get("file").and_then(|file| file.as_str());
        let file = directory.join(file.ok_or_else(|| PluginError::invalid("store needs a `file`"))?);
        Entries::open(&file).map_err(|error| PluginError::invalid(format!("cannot open {}: {error}", file.display())))
    }

    async fn call(&self, entries: &Entries, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            READ => to_json(&entries.read(&from_json::<Read>(params)?.key).map_err(told)?),
            LIST => to_json(&entries.list(&from_json(params)?).map_err(told)?),
            WRITE => to_json(&entries.write(&from_json::<Write>(params)?.changes).map_err(told)?),
            _ => Err(PluginError::unsupported(action)),
        }
    }

    async fn close(&self, _entries: &Entries) -> Result<()> {
        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Store).await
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
    fn lists_what_begins_with_a_prefix_in_order() {
        let entries = entries();
        let keys = ["run/b", "run/a", "run_", "run/a%", "runs", "run/ä"];
        entries.write(&keys.map(|key| change(key, None, Some(1)))).unwrap();
        let list = |after: Option<&str>, limit| {
            let list = List { prefix: "run/".into(), after: after.map(Into::into), limit };
            entries.list(&list).unwrap().into_iter().map(|entry| entry.key).collect::<Vec<_>>()
        };
        assert_eq!(list(None, 10), ["run/a", "run/a%", "run/b", "run/ä"]);
        assert_eq!(list(Some("run/a"), 2), ["run/a%", "run/b"]);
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
}
