//! Keeps what a server of EveryTest knows in one file, which is an SQLite database.

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    connection::Target,
    files::{self, DROP, Drop, FETCH, Fetch, KEEP, Keep},
    from_json, serve,
    storage::{self, COPY, Change, Copy, Entry, LIST, List, READ, RESTORE, ROOM, Read, Restore, WRITE, Write},
    to_json,
};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde_json::value::RawValue;

/// What the tables look like. An older version does not open a newer file, as it could lose what it does not know.
const FORMAT: u32 = 1;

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

const OLD_ENTRIES: &str = "DELETE FROM entries WHERE expires <= ?1";
const OLD_FILES: &str = "DELETE FROM files WHERE expires <= ?1";

/// How many changes one write can have. This plugin could do more, but not every other one.
const MOST: usize = 100;

struct Storage;

struct Entries(Arc<Mutex<Connection>>);

fn is_full(error: &rusqlite::Error) -> bool {
    error.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull)
}

fn told(error: rusqlite::Error) -> PluginError {
    if is_full(&error) {
        return PluginError::internal("the disk of the server is full. Make room there, and it goes on by itself");
    }
    PluginError::internal(error)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl Entries {
    fn open(file: &Path) -> rusqlite::Result<Self> {
        let connection = Connection::open(file)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        is_known(&connection, "main")?;
        // Only does something in a new file.
        connection.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        connection.execute_batch(TABLES)?;
        connection.pragma_update(None, "user_version", FORMAT)?;
        Ok(Self(Arc::new(Mutex::new(connection))))
    }

    /// Removes what is too old, also if nobody writes anything.
    fn sweep(&self) {
        let connection = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            let mut hours = tokio::time::interval(Duration::from_secs(60 * 60));
            loop {
                hours.tick().await;
                let Some(connection) = connection.upgrade() else { return };
                // It is tried again in an hour.
                let _ = remove_old(&connection.lock().unwrap());
            }
        });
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
        writing.execute(OLD_ENTRIES, [now()])?;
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
        connection.execute(OLD_FILES, [now()])?;
        connection
            .execute("INSERT OR REPLACE INTO files (name, bytes, expires) VALUES (?1, ?2, ?3)", params![name, bytes, expires])?;
        Ok(())
    }

    fn fetch(&self, name: &str) -> rusqlite::Result<Option<Vec<u8>>> {
        let connection = self.0.lock().unwrap();
        let sql = "SELECT bytes FROM files WHERE name = ?1 AND (expires IS NULL OR expires > ?2)";
        connection.prepare_cached(sql)?.query_row(params![name, now()], |row| row.get(0)).optional()
    }

    fn copy(&self, file: &Path) -> rusqlite::Result<()> {
        self.0.lock().unwrap().execute("VACUUM INTO ?1", [file.to_string_lossy()]).map(|_| ())
    }

    fn restore(&self, file: &Path, replace: bool) -> rusqlite::Result<()> {
        if !file.is_file() {
            return Err(wrong(&format!("there is no {}", file.display())));
        }
        let mut connection = self.0.lock().unwrap();
        connection.execute("ATTACH ?1 AS old", [file.to_string_lossy()])?;
        let restored = bring_back(&mut connection, replace);
        connection.execute("DETACH old", [])?;
        restored
    }

    fn drop(&self, prefix: &str) -> rusqlite::Result<()> {
        let connection = self.0.lock().unwrap();
        connection.execute(
            "DELETE FROM files WHERE name >= ?1 AND name < ?1 || char(0x10ffff) AND substr(name, 1, length(?1)) = ?1",
            [prefix],
        )?;
        give_back(&connection)
    }
}

fn remove_old(connection: &Connection) -> rusqlite::Result<()> {
    let removed = connection.execute(OLD_ENTRIES, [now()])? + connection.execute(OLD_FILES, [now()])?;
    if removed > 0 { give_back(connection) } else { Ok(()) }
}

/// Gives the room of what was removed back to the disk.
fn give_back(connection: &Connection) -> rusqlite::Result<()> {
    // One page with each step.
    let mut giving = connection.prepare("PRAGMA incremental_vacuum")?;
    let mut pages = giving.query([])?;
    while pages.next()?.is_some() {}
    // Until then the file beside the database still has what was removed.
    connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
}

/// How many bytes the disk of this file still takes.
#[cfg(unix)]
fn room(entries: &Entries) -> Option<u64> {
    let file = entries.0.lock().unwrap().path().filter(|file| !file.is_empty())?.to_owned();
    let disk = rustix::fs::statvfs(file).ok()?;
    Some(disk.f_bavail * disk.f_frsize)
}

#[cfg(not(unix))]
fn room(_: &Entries) -> Option<u64> {
    None
}

fn bring_back(connection: &mut Connection, replace: bool) -> rusqlite::Result<()> {
    is_known(connection, "old")?;
    let state: String = connection.query_row("PRAGMA old.quick_check(1)", [], |row| row.get(0))?;
    if state != "ok" {
        return Err(wrong(&format!("the backup is damaged: {state}")));
    }
    let writing = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let sql = "SELECT EXISTS (SELECT 1 FROM main.entries) OR EXISTS (SELECT 1 FROM main.files)";
    if !replace && writing.query_row(sql, [], |row| row.get(0))? {
        return Err(wrong("there is something already. --replace puts the backup in its place"));
    }
    // Names the columns, as a later version may have more.
    writing.execute_batch(
        "DELETE FROM main.entries; DELETE FROM main.files;
         INSERT INTO main.entries (key, value, version, expires) SELECT key, value, version, expires FROM old.entries;
         INSERT INTO main.files (name, bytes, expires) SELECT name, bytes, expires FROM old.files;
         UPDATE main.versions SET last = max(last, (SELECT last FROM old.versions));",
    )?;
    writing.commit()
}

/// Says no to a file of a newer version.
fn is_known(connection: &Connection, schema: &str) -> rusqlite::Result<()> {
    let format: u32 = connection.query_row(&format!("PRAGMA {schema}.user_version"), [], |row| row.get(0))?;
    if format <= FORMAT {
        return Ok(());
    }
    Err(wrong("a newer version of EveryTest wrote it. Install that one, or go back to a backup"))
}

fn wrong(problem: &str) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(problem.into())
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
            action(COPY, ActionKind::Read, "Writes a copy of everything to a new file"),
            action(RESTORE, ActionKind::Act, "Brings back what a copy has"),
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
        let entries = Entries::open(&file).map_err(|error| {
            let more = if is_full(&error) { ". Make room there, and it goes on by itself" } else { "" };
            PluginError::invalid(format!("cannot open {}: {error}{more}", file.display()))
        })?;
        entries.sweep();
        Ok(entries)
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
            COPY => to_json(&entries.copy(&from_json::<Copy>(params)?.file).map_err(told)?),
            ROOM => to_json(&room(entries)),
            RESTORE => {
                let Restore { file, replace } = from_json(params)?;
                to_json(&entries.restore(&file, replace).map_err(|error| PluginError::invalid(error.to_string()))?)
            }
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
    fn what_is_too_old_is_removed_without_a_write() {
        let entries = Entries::open(Path::new(":memory:")).unwrap();
        entries.keep("new", b"new", Some(now() + 60)).unwrap();
        entries.keep("old", b"old", Some(now() - 1)).unwrap();
        entries.write(&[Change { expires: Some(now() - 1), ..change("a", None, Some(1)) }]).unwrap();
        let connection = entries.0.lock().unwrap();
        remove_old(&connection).unwrap();
        let count = |sql| connection.query_row(sql, [], |row| row.get::<_, u64>(0)).unwrap();
        assert_eq!(count("SELECT count(*) FROM files"), 1);
        assert_eq!(count("SELECT count(*) FROM entries"), 0);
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

    #[test]
    fn a_newer_file_stays_closed() {
        let folder = std::env::temp_dir().join(format!("everytest-storage-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("newer.db");
        Connection::open(&file).unwrap().pragma_update(None, "user_version", FORMAT + 1).unwrap();
        let problem = Entries::open(&file).err().unwrap().to_string();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(problem.contains("newer version"), "{problem}");
    }

    #[test]
    fn says_what_to_do_when_the_disk_is_full() {
        let full = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL), None);
        assert!(told(full).message.contains("Make room"));
        assert!(!told(rusqlite::Error::InvalidQuery).message.contains("Make room"));
    }
}
