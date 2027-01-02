//! What is in a database: filling it, changing it, and waiting until an app has written to it.

mod mysql;
mod pool;
mod postgres;
mod served;
mod sqlite;
mod tls;
mod watch;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Forecast, Json, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW, View, from_json,
    phases, serve, settings, to_json,
};
use everytest_service_sdk::{fits, is_same};
use serde::Deserialize;
use serde_json::{Map, Value};
use tokio::time::Instant;

use crate::{sqlite::Database, watch::Watch};

type Row = Map<String, Value>;

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "run", "Run one statement, with a value for each `?` or `$1` in it; answers how many rows it changed"),
    (ActionKind::Act, "runFile", "Run all statements of a file"),
    (ActionKind::Act, "insert", "Add a row, or a list of them, to a table"),
    (ActionKind::Select, "query", "The rows that a statement answers, with a value for each `?` or `$1` in it"),
    (ActionKind::Select, "table", "The rows of a table, or those with { column: value }"),
    (ActionKind::Read, "rows", "The rows, as objects"),
    (ActionKind::Read, "row", "The only row, as an object"),
    (ActionKind::Read, "value", "The only value"),
    (ActionKind::Read, "count", "How many rows there are"),
    (ActionKind::Read, "address", "Where the database is, for the app to connect to"),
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
    /// The SQLite file it is in. Without a file, a url or a server, every test has an SQLite database of its own in memory.
    file: Option<PathBuf>,
    /// The address of the one database that all tests use.
    url: Option<String>,
    /// Where every test gets a database of its own: the address of a server, an image to start one from, or `postgres`,
    /// `mysql` or `mariadb` for the one that is installed.
    server: Option<String>,
    /// Files with statements that run when the test begins, such as a schema and what is in it.
    setup: Vec<PathBuf>,
    /// Whether all that is in the file or at the url from before is deleted first.
    fresh: bool,
}

#[derive(Default)]
struct Databases {
    servers: served::Servers,
}

struct Session {
    directory: PathBuf,
    database: Store,
}

enum Store {
    Sqlite { file: Option<PathBuf>, database: Mutex<Database> },
    Server(served::Database),
}

impl Plugin for Databases {
    type Session = Session;

    fn name(&self) -> &str {
        "database"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("file", "The SQLite file it is in"),
            ("url", "The address of the one database that all tests use"),
            (
                "server",
                "The address of a server, an image to start one from, or `postgres`, `mysql` or `mariadb` for the one that is installed",
            ),
            ("setup", "Files with statements that run when the test begins"),
            ("fresh", "Whether all that is in the file or at the url from before is deleted first"),
        ])
    }

    fn actions(&self) -> Vec<Action> {
        let action = |(kind, name, about): &(ActionKind, &str, &str)| Action {
            name: (*name).into(),
            description: (*about).into(),
            kind: *kind,
        };
        ACTIONS.iter().map(action).collect()
    }

    async fn prepare(&self, forecast: Forecast) -> Result<()> {
        self.servers.prepare(forecast.sessions, forecast.at_once).await;
        Ok(())
    }

    async fn open(&self, config: Option<&serde_json::value::RawValue>, _: Events) -> Result<Session> {
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        let session = |database| Session { directory: setup.directory.clone(), database };
        let session = match (options.file, options.url, options.server) {
            (file, None, None) => {
                let file = file.map(|file| setup.directory.join(file));
                let database = Mutex::new(Database::open(file.as_deref())?);
                session(Store::Sqlite { file, database })
            }
            (None, Some(url), None) => session(Store::Server(served::Database::open(&url).await?)),
            (None, None, Some(server)) => {
                let read = |file: &PathBuf| read(&setup.directory.join(file));
                let files = options.setup.iter().map(read).collect::<Result<Vec<_>>>()?;
                return Ok(session(Store::Server(self.servers.make(&server, &files).await?)));
            }
            _ => return Err(PluginError::invalid("databaseOptions take one of file, url and server")),
        };
        if options.fresh {
            match &session.database {
                Store::Sqlite { database, .. } => database.lock().unwrap().clear()?,
                Store::Server(database) => database.clear().await?,
            }
        }
        for file in &options.setup {
            session.run_file(file).await?;
        }
        Ok(session)
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&serde_json::value::RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        usage.refuse_lost(action)?;
        if action == VIEW {
            let lines = match &session.database {
                Store::Sqlite { database, .. } => database.lock().unwrap().summary()?,
                Store::Server(database) => database.summary().await?,
            };
            return to_json(&View { title: "The database".into(), lines, ..View::default() });
        }
        to_json(&phases::spend(phases::HANDLE, session.answer(action, &usage)).await?)
    }

    async fn close(&self, session: &Session) -> Result<()> {
        if let Store::Server(database) = &session.database {
            database.close();
        }
        Ok(())
    }

    async fn shutdown(&self) {
        self.servers.shutdown().await;
    }
}

/// A file with statements, and what is in it.
fn read(path: &Path) -> Result<(PathBuf, String)> {
    let statements = fs::read_to_string(path);
    let statements = statements.map_err(|error| PluginError::invalid(format!("{}: {error}", path.display())))?;
    Ok((path.to_owned(), statements))
}

impl Session {
    async fn run_file(&self, file: &PathBuf) -> Result<()> {
        let (path, statements) = read(&self.directory.join(file))?;
        match &self.database {
            Store::Sqlite { database, .. } => {
                let told = |error: PluginError| PluginError::invalid(format!("{}: {}", path.display(), error.message));
                database.lock().unwrap().run_all(&statements).map_err(told)
            }
            Store::Server(database) => database.run_file(&path, &statements).await,
        }
    }

    async fn answer(&self, action: &str, usage: &Usage) -> Result<Value> {
        let text = |at: usize| {
            let text = usage.args.get(at).and_then(Value::as_str);
            text.ok_or_else(|| PluginError::invalid(format!("{action}() needs a text")))
        };
        let limit = Duration::from_millis(usage.timeout);
        match action {
            "run" => {
                let (sql, values) = (text(0)?, &usage.args[1..]);
                return Ok(match &self.database {
                    Store::Sqlite { database, .. } => database.lock().unwrap().run(sql, values)?.into(),
                    Store::Server(database) => database.run(sql, values, limit).await?.into(),
                });
            }
            "runFile" => self.run_file(&text(0)?.into()).await?,
            "insert" => {
                let rows = match usage.args.get(1) {
                    Some(Value::Array(rows)) => rows.iter().collect(),
                    Some(row) => vec![row],
                    None => return Err(PluginError::invalid("insert() needs a table and a row")),
                };
                match &self.database {
                    Store::Sqlite { database, .. } => database.lock().unwrap().insert(text(0)?, &rows)?,
                    Store::Server(database) => database.insert(text(0)?, &rows, limit).await?,
                }
            }
            "rows" => return Ok(self.rows(usage, limit).await?.into_iter().map(Value::Object).collect()),
            "row" => return Ok(Value::Object(only_row(self.rows(usage, limit).await?).map_err(PluginError::invalid)?)),
            "value" => return only_value(self.rows(usage, limit).await?).map_err(PluginError::invalid),
            "count" => return Ok(self.rows(usage, limit).await?.len().into()),
            "address" => {
                return match &self.database {
                    Store::Sqlite { file: Some(file), .. } => Ok(file.display().to_string().into()),
                    Store::Sqlite { file: None, .. } => {
                        Err(PluginError::invalid("a database in memory has no address; give databaseOptions a file or a server"))
                    }
                    Store::Server(database) => Ok(database.address().into()),
                };
            }
            matcher => self.expect(matcher, usage).await?,
        }
        Ok(Value::Null)
    }

    async fn rows(&self, usage: &Usage, limit: Duration) -> Result<Vec<Row>> {
        let [selected] = &*usage.target else {
            return Err(PluginError::invalid("choose rows with query() or table() first"));
        };
        let first = selected.args.first().and_then(Value::as_str);
        let first = first.ok_or_else(|| PluginError::invalid(format!("{}() needs a text", selected.name)))?;
        let columns = selected.args.get(1).and_then(Value::as_object);
        match &self.database {
            Store::Sqlite { database, .. } if selected.name == "table" => database.lock().unwrap().table(first, columns),
            Store::Sqlite { database, .. } => database.lock().unwrap().query(first, &selected.args[1..]),
            Store::Server(database) if selected.name == "table" => database.table(first, columns, limit).await,
            Store::Server(database) => database.query(first, &selected.args[1..], limit).await,
        }
    }

    async fn expect(&self, matcher: &str, usage: &Usage) -> Result<()> {
        let end = Instant::now() + Duration::from_millis(usage.timeout);
        let (mut watch, mut changes) = match &self.database {
            Store::Sqlite { database, .. } => (Some(Watch::new(database.lock().unwrap().files()?)), None),
            Store::Server(database) => (None, Some(database.changes())),
        };
        loop {
            if let Some(watch) = &mut watch {
                watch.until_due(end).await;
            }
            let rows = self.rows(usage, end.saturating_duration_since(Instant::now())).await?;
            let Seen { pass, expected, received } = check(matcher, usage, &rows)?;
            if pass != usage.not {
                return Ok(());
            }
            if Instant::now() >= end {
                let not = if usage.not { "not " } else { "" };
                return Err(PluginError::timeout(format!("Expected: {not}{expected}\nReceived: {received}")));
            }
            if let Some(changes) = &mut changes {
                changes.wait(end).await;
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
    if let Some(fits) = fits(wanted, &Value::Object(row.clone()), is_same) {
        return fits;
    }
    let columns = wanted.as_object();
    columns.is_some_and(|columns| columns.iter().all(|(name, wanted)| row.get(name).is_some_and(|value| is_same(wanted, value))))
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
    serve(Databases::default()).await
}
