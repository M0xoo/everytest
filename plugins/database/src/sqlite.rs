//! SQLite, which is a file or only in memory.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use rusqlite::{
    Connection, params_from_iter,
    types::{Value as Stored, ValueRef},
};
use serde_json::{Map, Value};

use crate::Row;

/// How long to wait while an app is writing.
const BUSY_FOR: Duration = Duration::from_secs(5);

pub struct Database(Connection);

fn told(error: &rusqlite::Error) -> PluginError {
    PluginError::invalid(error.to_string())
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// What a test wrote, as the database keeps it. Lists and objects are kept as JSON.
fn stored(value: &Value) -> Stored {
    match value {
        Value::Null => Stored::Null,
        Value::Bool(is) => i64::from(*is).into(),
        Value::Number(number) => match number.as_i64() {
            Some(whole) => whole.into(),
            None => number.as_f64().unwrap_or_default().into(),
        },
        Value::String(text) => text.clone().into(),
        _ => value.to_string().into(),
    }
}

fn read(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(whole) => whole.into(),
        ValueRef::Real(number) => number.into(),
        ValueRef::Text(text) => String::from_utf8_lossy(text).into(),
        ValueRef::Blob(bytes) => bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>().into(),
    }
}

impl Database {
    pub fn open(file: Option<&Path>) -> Result<Self> {
        let opened = file.map_or_else(Connection::open_in_memory, Connection::open);
        let connection = opened.map_err(|error| told(&error))?;
        connection.busy_timeout(BUSY_FOR).map_err(|error| told(&error))?;
        Ok(Self(connection))
    }

    /// The files that are open, which are none if it is only in memory.
    pub fn files(&self) -> Result<Vec<PathBuf>> {
        let list = |statement: &mut rusqlite::Statement<'_>| {
            statement.query_map([], |row| row.get::<_, Option<String>>(2))?.collect::<rusqlite::Result<Vec<_>>>()
        };
        let files = self.0.prepare("PRAGMA database_list").and_then(|mut statement| list(&mut statement));
        let files = files.map_err(|error| told(&error))?;
        Ok(files.into_iter().flatten().filter(|file| !file.is_empty()).map(PathBuf::from).collect())
    }

    fn names(&self, kinds: &str) -> Result<Vec<(String, String)>> {
        let sql =
            format!("SELECT type, name FROM sqlite_master WHERE type IN ({kinds}) AND name NOT LIKE 'sqlite_%' ORDER BY name");
        let read = |statement: &mut rusqlite::Statement<'_>| {
            statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()
        };
        self.0.prepare(&sql).and_then(|mut statement| read(&mut statement)).map_err(|error| told(&error))
    }

    /// Leaves nothing in it.
    pub fn clear(&self) -> Result<()> {
        // Views and triggers go first, as they may be about the tables.
        let drops = ["'view', 'trigger'", "'table'"].map(|kinds| self.names(kinds));
        let mut sql = "PRAGMA foreign_keys = OFF; BEGIN;".to_owned();
        for names in drops {
            for (kind, name) in names? {
                sql += &format!("DROP {kind} IF EXISTS {};", quoted(&name));
            }
        }
        self.run_all(&(sql + "COMMIT; PRAGMA foreign_keys = ON;"))
    }

    pub fn run_all(&self, statements: &str) -> Result<()> {
        self.0.execute_batch(statements).map_err(|error| told(&error))
    }

    pub fn run(&self, sql: &str, values: &[Value]) -> Result<usize> {
        self.0.execute(sql, params_from_iter(values.iter().map(stored))).map_err(|error| told(&error))
    }

    pub fn insert(&self, table: &str, rows: &[&Value]) -> Result<()> {
        for row in rows {
            let row = row.as_object().ok_or_else(|| PluginError::invalid("a row is an object with the columns"))?;
            let columns: Vec<_> = row.keys().map(|name| quoted(name)).collect();
            let places = vec!["?"; row.len()].join(", ");
            let sql = if row.is_empty() {
                format!("INSERT INTO {} DEFAULT VALUES", quoted(table))
            } else {
                format!("INSERT INTO {} ({}) VALUES ({places})", quoted(table), columns.join(", "))
            };
            self.run(&sql, &row.values().cloned().collect::<Vec<_>>())?;
        }
        Ok(())
    }

    pub fn query(&self, sql: &str, values: &[Value]) -> Result<Vec<Row>> {
        let read_all = |statement: &mut rusqlite::Statement<'_>| {
            let names: Vec<_> = statement.column_names().map(ToOwned::to_owned).collect();
            let read_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<Row> {
                names
                    .iter()
                    .enumerate()
                    .map(|(at, name)| Ok((name.clone(), read(row.get_ref(at)?))))
                    .collect::<rusqlite::Result<Map<_, _>>>()
            };
            statement.query_map(params_from_iter(values.iter().map(stored)), read_row)?.collect()
        };
        self.0.prepare(sql).and_then(|mut statement| read_all(&mut statement)).map_err(|error| told(&error))
    }

    /// Of a table, in the order they were added, those that have all `columns`.
    pub fn table(&self, name: &str, columns: Option<&Map<String, Value>>) -> Result<Vec<Row>> {
        let columns = columns.into_iter().flatten();
        let (conditions, values): (Vec<_>, Vec<_>) =
            columns.map(|(name, value)| (format!("{} IS ?", quoted(name)), value.clone())).unzip();
        let conditions = if conditions.is_empty() { String::new() } else { format!(" WHERE {}", conditions.join(" AND ")) };
        self.query(&format!("SELECT * FROM {}{conditions}", quoted(name)), &values)
    }

    pub fn summary(&self) -> Result<Vec<String>> {
        let tables = self.names("'table'")?;
        let line = |(_, name): (String, String)| {
            let count = self.query(&format!("SELECT count(*) FROM {}", quoted(&name)), &[])?;
            let count = count.into_iter().flatten().next().map_or(Value::Null, |(_, count)| count);
            Ok(format!("table {name:?}: {count} rows"))
        };
        tables.into_iter().map(line).collect()
    }
}
