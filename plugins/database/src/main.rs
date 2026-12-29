//! What is in a database: filling it, changing it, and waiting until an app has written to it.

mod sqlite;
mod watch;

use std::{fs, path::PathBuf, sync::Mutex, time::Duration};

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Pattern, Plugin, PluginError, Result, Setup, Usage, VIEW, View, from_json, phases, serve,
    to_json,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use tokio::time::Instant;

use crate::{sqlite::Database, watch::Watch};

type Row = Map<String, Value>;

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "run", "Run one statement, with a value for each `?` in it; answers how many rows it changed"),
    (ActionKind::Act, "runFile", "Run all statements of a file"),
    (ActionKind::Act, "insert", "Add a row, or a list of them, to a table"),
    (ActionKind::Select, "query", "The rows that a statement answers, with a value for each `?` in it"),
    (ActionKind::Select, "table", "The rows of a table, or those with { column: value }"),
    (ActionKind::Read, "rows", "The rows, as objects"),
    (ActionKind::Read, "row", "The only row, as an object"),
    (ActionKind::Read, "value", "The only value"),
    (ActionKind::Read, "count", "How many rows there are"),
    (ActionKind::Read, VIEW, "The tables, and how many rows they have"),
    (ActionKind::Expect, "toHaveCount", "There are so many rows"),
    (ActionKind::Expect, "toBeEmpty", "There is no row"),
    (ActionKind::Expect, "toHaveRows", "The rows are these, in this order; columns that are left out do not matter"),
    (ActionKind::Expect, "toContainRow", "One of the rows is like this; columns that are left out do not matter"),
    (ActionKind::Expect, "toHaveValue", "The only value is this, or fits a regular expression"),
];

/// The option `databaseOptions`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// The file it is in. Without one, every test has a database of its own in memory.
    file: Option<PathBuf>,
    /// Files with statements that run when the test begins, such as a schema and what is in it.
    setup: Vec<PathBuf>,
    /// Whether all that is in the file from before is deleted first.
    fresh: bool,
}

struct Databases;

struct Session {
    directory: PathBuf,
    database: Mutex<Database>,
}

impl Plugin for Databases {
    type Session = Session;

    fn name(&self) -> &str {
        "database"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        let action = |(kind, name, about): &(ActionKind, &str, &str)| Action {
            name: (*name).into(),
            description: (*about).into(),
            kind: *kind,
        };
        ACTIONS.iter().map(action).collect()
    }

    async fn open(&self, config: Option<&serde_json::value::RawValue>, _: Events) -> Result<Session> {
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        let file = options.file.map(|file| setup.directory.join(file));
        let database = Database::open(file.as_deref())?;
        if options.fresh {
            database.clear()?;
        }
        let session = Session { directory: setup.directory, database: Mutex::new(database) };
        for file in &options.setup {
            session.run_file(file)?;
        }
        Ok(session)
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&serde_json::value::RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        if action == VIEW {
            let lines = session.database.lock().unwrap().summary()?;
            return to_json(&View { title: "The database".into(), lines, ..View::default() });
        }
        to_json(&phases::spend(phases::HANDLE, session.answer(action, &usage)).await?)
    }

    async fn close(&self, _: &Session) -> Result<()> {
        Ok(())
    }
}

impl Session {
    fn run_file(&self, file: &PathBuf) -> Result<()> {
        let path = self.directory.join(file);
        let told = |error: &dyn std::fmt::Display| PluginError::invalid(format!("{}: {error}", path.display()));
        let statements = fs::read_to_string(&path).map_err(|error| told(&error))?;
        self.database.lock().unwrap().run_all(&statements).map_err(|error| told(&error.message))
    }

    async fn answer(&self, action: &str, usage: &Usage) -> Result<Value> {
        let text = |at: usize| {
            let text = usage.args.get(at).and_then(Value::as_str);
            text.ok_or_else(|| PluginError::invalid(format!("{action}() needs a text")))
        };
        match action {
            "run" => return Ok(self.database.lock().unwrap().run(text(0)?, &usage.args[1..])?.into()),
            "runFile" => self.run_file(&text(0)?.into())?,
            "insert" => {
                let rows = match usage.args.get(1) {
                    Some(Value::Array(rows)) => rows.iter().collect(),
                    Some(row) => vec![row],
                    None => return Err(PluginError::invalid("insert() needs a table and a row")),
                };
                self.database.lock().unwrap().insert(text(0)?, &rows)?;
            }
            "rows" => return Ok(self.rows(usage)?.into_iter().map(Value::Object).collect()),
            "row" => return Ok(Value::Object(only_row(self.rows(usage)?).map_err(PluginError::invalid)?)),
            "value" => return only_value(self.rows(usage)?).map_err(PluginError::invalid),
            "count" => return Ok(self.rows(usage)?.len().into()),
            matcher => self.expect(matcher, usage).await?,
        }
        Ok(Value::Null)
    }

    fn rows(&self, usage: &Usage) -> Result<Vec<Row>> {
        let [selected] = &*usage.target else {
            return Err(PluginError::invalid("choose rows with query() or table() first"));
        };
        let first = selected.args.first().and_then(Value::as_str);
        let first = first.ok_or_else(|| PluginError::invalid(format!("{}() needs a text", selected.name)))?;
        let database = self.database.lock().unwrap();
        if selected.name == "table" {
            return database.table(first, selected.args.get(1).and_then(Value::as_object));
        }
        database.query(first, &selected.args[1..])
    }

    async fn expect(&self, matcher: &str, usage: &Usage) -> Result<()> {
        let end = Instant::now() + Duration::from_millis(usage.timeout);
        let mut watch = Watch::new(self.database.lock().unwrap().files()?);
        loop {
            watch.until_due(end).await;
            let rows = self.rows(usage)?;
            let Seen { pass, expected, received } = check(matcher, usage, &rows)?;
            if pass != usage.not {
                return Ok(());
            }
            if Instant::now() >= end {
                let not = if usage.not { "not " } else { "" };
                return Err(PluginError::timeout(format!("Expected: {not}{expected}\nReceived: {received}")));
            }
        }
    }
}

struct Seen {
    pass: bool,
    expected: String,
    received: String,
}

fn check(matcher: &str, usage: &Usage, rows: &[Row]) -> Result<Seen> {
    let wanted = usage.args.first();
    let needs = |what: &str| PluginError::invalid(format!("{matcher}() needs {what}"));
    Ok(match matcher {
        "toHaveCount" => {
            let count = wanted.and_then(Value::as_u64).ok_or_else(|| needs("a number"))?;
            let received = format!("{}\n{}", rows.len(), shown(rows));
            Seen { pass: rows.len() as u64 == count, expected: count.to_string(), received: received.trim_end().to_owned() }
        }
        "toBeEmpty" => Seen { pass: rows.is_empty(), expected: "no rows".into(), received: shown(rows) },
        "toHaveRows" => {
            let wanted = wanted.and_then(Value::as_array).ok_or_else(|| needs("a list of rows"))?;
            let pass = wanted.len() == rows.len() && wanted.iter().zip(rows).all(|(wanted, row)| is_like(wanted, row));
            let lines: Vec<_> = wanted.iter().map(|row| format!("\n  {row}")).collect();
            Seen { pass, expected: lines.concat(), received: shown(rows) }
        }
        "toContainRow" => {
            let wanted = wanted.filter(|wanted| wanted.is_object()).ok_or_else(|| needs("an object"))?;
            Seen {
                pass: rows.iter().any(|row| is_like(wanted, row)),
                expected: format!("a row like {wanted}"),
                received: shown(rows),
            }
        }
        "toHaveValue" => {
            let wanted = wanted.ok_or_else(|| needs("a value"))?;
            let received = only_value(rows.to_vec());
            let pass = received.as_ref().is_ok_and(|value| is_same(wanted, value));
            Seen { pass, expected: wanted.to_string(), received: received.map_or_else(|error| error, |value| value.to_string()) }
        }
        _ => return Err(PluginError::unsupported(matcher)),
    })
}

fn only_row(rows: Vec<Row>) -> std::result::Result<Row, String> {
    let count = rows.len();
    let mut rows = rows.into_iter();
    match (rows.next(), count) {
        (Some(row), 1) => Ok(row),
        _ => Err(format!("{count} rows, not one")),
    }
}

fn only_value(rows: Vec<Row>) -> std::result::Result<Value, String> {
    let row = only_row(rows)?;
    let count = row.len();
    let mut values = row.into_iter();
    match (values.next(), count) {
        (Some((_, value)), 1) => Ok(value),
        _ => Err(format!("a row with {count} columns, not one")),
    }
}

fn is_like(wanted: &Value, row: &Row) -> bool {
    let columns = wanted.as_object();
    columns.is_some_and(|columns| columns.iter().all(|(name, wanted)| row.get(name).is_some_and(|value| is_same(wanted, value))))
}

/// Databases have no truth values of their own, and tell whole numbers from others.
fn is_same(wanted: &Value, value: &Value) -> bool {
    match (wanted, value) {
        (Value::Bool(wanted), Value::Number(_)) => value.as_i64() == Some(i64::from(*wanted)),
        (Value::Number(wanted), Value::Number(value)) => wanted == value || wanted.as_f64() == value.as_f64(),
        (Value::Object(pattern), Value::String(text)) if pattern.contains_key("regex") => {
            Pattern::parse(wanted, false).is_ok_and(|pattern| !pattern.find(text).is_empty())
        }
        _ => wanted == value,
    }
}

fn shown(rows: &[Row]) -> String {
    const MOST: usize = 10;
    if rows.is_empty() {
        return "no rows".into();
    }
    let mut lines: Vec<_> = rows.iter().take(MOST).map(|row| format!("\n  {}", Value::Object(row.clone()))).collect();
    if rows.len() > MOST {
        lines.push(format!("\n  … and {} more", rows.len() - MOST));
    }
    lines.concat()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Databases).await
}
