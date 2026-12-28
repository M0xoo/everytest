//! Postgres. Every test gets a copy of a database in which the setup already ran.

use std::{
    collections::{HashMap, VecDeque},
    error::Error as _,
    future::poll_fn,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use bytes::BytesMut;
use everytest_plugin_sdk::{PluginError, Result};
use serde_json::{Map, Value};
use tokio::{
    sync::{Mutex as AsyncMutex, OnceCell, watch},
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};
use tokio_postgres::{
    AsyncMessage, Client, Config, Error,
    error::{ErrorPosition, SqlState},
    types::{Format, IsNull, Kind, ToSql, Type, to_sql_checked},
};
use url::Url;

use crate::{
    Row,
    server::{self, Server},
    tls,
};

/// How long to wait before looking again at a database that cannot tell when it changes.
const PAUSE: Duration = Duration::from_millis(15);
/// The same for one that can. What a statement answers can also depend on the time of day.
const SELDOM: Duration = Duration::from_millis(500);
/// How long to wait before trying a server again that is starting.
const STARTS: Duration = Duration::from_millis(20);
const CONNECTS_WITHIN: Duration = Duration::from_secs(10);
/// A statement gets at least this long, also when the time of a check is up.
const ANSWERS_WITHIN: Duration = Duration::from_secs(1);
/// How many rows of a table are counted for the report of a failure.
const COUNTED: usize = 1000;

/// Has every table tell when something is written to it, those too that an app creates later.
const TELL: &str = "
CREATE SCHEMA everytest;
GRANT USAGE ON SCHEMA everytest TO PUBLIC;
CREATE FUNCTION everytest.tell() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  NOTIFY everytest;
  RETURN NULL;
END $$;
CREATE FUNCTION everytest.watch() RETURNS event_trigger LANGUAGE plpgsql AS $$
DECLARE made regclass;
BEGIN
  -- A table with a foreign key comes up twice.
  FOR made IN SELECT DISTINCT objid FROM pg_event_trigger_ddl_commands()
    WHERE object_type = 'table' AND schema_name !~ '^pg_' LOOP
    EXECUTE format('CREATE TRIGGER everytest AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON %s
      FOR EACH STATEMENT EXECUTE FUNCTION everytest.tell()', made);
  END LOOP;
END $$;
CREATE EVENT TRIGGER everytest ON ddl_command_end WHEN TAG IN ('CREATE TABLE', 'CREATE TABLE AS', 'SELECT INTO')
  EXECUTE FUNCTION everytest.watch();
";

const CLEAR: &str = "
DO $$
DECLARE name text;
BEGIN
  FOR name IN SELECT nspname FROM pg_namespace WHERE nspname !~ '^pg_' AND nspname <> 'information_schema' LOOP
    EXECUTE format('DROP SCHEMA %I CASCADE', name);
  END LOOP;
  CREATE SCHEMA public;
  GRANT USAGE ON SCHEMA public TO PUBLIC;
END $$";

/// What plugins left that were killed: a plugin has connections under the name its databases begin with.
const LEFT_BEHIND: &str = "
SELECT datname FROM pg_database WHERE datname ~ '^everytest_[0-9a-f]{16}_[0-9]+$'
  AND pg_get_userbyid(datdba) = current_user
  AND NOT EXISTS (SELECT FROM pg_stat_activity WHERE application_name = left(datname, 26))";

/// What is lost in a crash is not needed after it.
const SETTINGS: [&str; 8] =
    ["-c", "fsync=off", "-c", "synchronous_commit=off", "-c", "full_page_writes=off", "-c", "max_connections=500"];

/// Gets a port, the folder of the programs and one for the data, which it removes at the end.
const INSTALLED: &str = r#"
port=$1 programs=$2 data=$3
shift 3
exec 3<&0
umask 077
mkdir "$data" || exit
printf %s "$POSTGRES_PASSWORD" >"$data/password"
if "$programs/initdb" -D "$data/db" -U postgres -A scram-sha-256 --pwfile="$data/password" -E UTF8 --locale=C --no-sync >&2; then
  "$programs/postgres" -D "$data/db" -p "$port" -c listen_addresses=127.0.0.1 -c unix_socket_directories= "$@" </dev/null &
  server=$!
  # Only the server prints from here on, so its end is seen.
  exec 2>/dev/null
  cat <&3 >/dev/null
  kill -INT $server
  wait $server
fi
rm -rf "$data"
"#;

/// The servers that tests asked for, and what is ready on them.
#[derive(Default)]
pub struct Servers {
    known: AsyncMutex<HashMap<String, Arc<Host>>>,
    /// How many sessions are still to come, and how many of them at once.
    to_come: AtomicUsize,
    at_once: AtomicUsize,
}

/// A server on which databases are made.
struct Host {
    /// None if it ran before.
    server: Option<Server>,
    address: Url,
    /// What the names of its databases begin with.
    name: String,
    makes: Client,
    /// Another one, as nobody waits for a database to be dropped.
    drops: Arc<Client>,
    count: AtomicUsize,
    templates: Mutex<HashMap<u64, Arc<OnceCell<Template>>>>,
    /// The template that was used last.
    latest: Mutex<Option<Arc<OnceCell<Template>>>>,
}

/// A database in which the setup ran, and copies of it that wait for a test.
struct Template {
    name: String,
    tells: bool,
    copies: AsyncMutex<VecDeque<JoinHandle<Result<String>>>>,
}

/// The database of a test.
pub struct Database {
    client: Client,
    changes: Changes,
    address: Url,
    /// Where it was made, unless the test named it.
    made: Option<(Arc<Host>, String)>,
}

#[derive(Clone)]
pub struct Changes {
    told: watch::Receiver<()>,
    pause: Duration,
}

impl Changes {
    /// Waits until something was written, or until it is time to look anyway.
    pub async fn wait(&mut self, end: Instant) {
        let _ = timeout(self.pause.min(end.saturating_duration_since(Instant::now())), self.told.changed()).await;
    }
}

fn told(error: &Error) -> PluginError {
    if let Some(error) = error.as_db_error() {
        let detail = error.detail().map(|detail| format!(": {detail}")).unwrap_or_default();
        return PluginError::invalid(format!("{}{detail}", error.message()));
    }
    let reason = error.source().map(|reason| format!(": {reason}")).unwrap_or_default();
    PluginError::invalid(format!("{error}{reason}"))
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The name of a table, which may begin with that of its schema.
fn table_name(name: &str) -> String {
    name.split('.').map(quoted).collect::<Vec<_>>().join(".")
}

/// Never says the address, which can have a password.
fn read_address(address: &str) -> Result<Url> {
    let url = Url::parse(address).ok().filter(|url| matches!(url.scheme(), "postgres" | "postgresql"));
    url.ok_or_else(|| PluginError::invalid("the address of a database begins with postgres://"))
}

async fn connect(address: &Url, name: &str) -> std::result::Result<(Client, watch::Receiver<()>), Error> {
    let (address, tls) = tls::choose(address);
    let mut config: Config = address.as_str().parse()?;
    config.application_name(name).connect_timeout(CONNECTS_WITHIN);
    let (client, mut connection) = config.connect(tls).await?;
    let (tell, told) = watch::channel(());
    tokio::spawn(async move {
        while let Some(Ok(message)) = poll_fn(|context| connection.poll_message(context)).await {
            if let AsyncMessage::Notification(_) = message {
                tell.send_replace(());
            }
        }
    });
    Ok((client, told))
}

/// Says where, but without the user and the password.
fn unreachable(address: &Url, error: &Error) -> PluginError {
    let port = address.port().unwrap_or(5432);
    PluginError::invalid(format!(
        "no connection to {}:{port}: {}",
        address.host_str().unwrap_or("localhost"),
        told(error).message
    ))
}

/// Runs all of a file, and says in which line it went wrong.
async fn run_file(client: &Client, file: &PathBuf, statements: &str) -> Result<()> {
    let failed = |error: Error| {
        let at = match error.as_db_error().and_then(|error| error.position()) {
            Some(ErrorPosition::Original(at)) => statements.chars().take(*at as usize).filter(|c| *c == '\n').count() + 1,
            _ => return PluginError::invalid(format!("{}: {}", file.display(), told(&error).message)),
        };
        PluginError::invalid(format!("{}:{at}: {}", file.display(), told(&error).message))
    };
    client.batch_execute(statements).await.map_err(failed)
}

impl Servers {
    pub fn expect(&self, sessions: usize, at_once: usize) {
        self.to_come.store(sessions, Ordering::Relaxed);
        self.at_once.store(at_once, Ordering::Relaxed);
    }

    /// Makes copies of what was used last, for a run that may come.
    pub async fn get_ready(&self) {
        for host in self.known.lock().await.values() {
            let latest = host.latest.lock().unwrap().clone();
            if let Some(template) = latest.as_ref().and_then(|latest| latest.get()) {
                self.fill(host, template).await;
            }
        }
    }

    async fn fill(&self, host: &Arc<Host>, template: &Template) {
        let wanted = self.to_come.load(Ordering::Relaxed).min(self.at_once.load(Ordering::Relaxed));
        let mut copies = template.copies.lock().await;
        while copies.len() < wanted {
            let (host, name) = (Arc::clone(host), template.name.clone());
            copies.push_back(tokio::spawn(async move { host.make(Some(&name)).await }));
        }
    }

    async fn host(&self, wanted: &str) -> Result<Arc<Host>> {
        let mut known = self.known.lock().await;
        if let Some(host) = known.get(wanted).filter(|host| !host.makes.is_closed() && !host.drops.is_closed()) {
            return Ok(Arc::clone(host));
        }
        let host = Arc::new(Host::open(wanted).await?);
        known.insert(wanted.to_owned(), Arc::clone(&host));
        Ok(host)
    }

    /// Opens a new database on `server`, with what the files of `setup` put there.
    pub async fn open(&self, server: &str, setup: &[(PathBuf, String)]) -> Result<Database> {
        let host = self.host(server).await?;
        let cell = host.template(setup);
        let template = cell.get_or_try_init(|| host.set_up(setup)).await?;
        let _ = self.to_come.try_update(Ordering::Relaxed, Ordering::Relaxed, |count| count.checked_sub(1));
        let ready = template.copies.lock().await.pop_front();
        let name = match ready {
            Some(copy) => copy.await.map_err(PluginError::internal)??,
            None => host.make(Some(&template.name)).await?,
        };
        self.fill(&host, template).await;
        let address = host.address_of(&name);
        let (client, told_of) = connect(&address, &host.name).await.map_err(|error| unreachable(&address, &error))?;
        if template.tells {
            client.batch_execute("LISTEN everytest").await.map_err(|error| told(&error))?;
        }
        let pause = if template.tells { SELDOM } else { PAUSE };
        Ok(Database { client, changes: Changes { told: told_of, pause }, address, made: Some((host, name)) })
    }

    pub async fn shutdown(&self) {
        for host in self.known.lock().await.values() {
            match &host.server {
                Some(server) => server.stop().await,
                None => host.drop_all().await,
            }
        }
    }
}

impl Host {
    async fn open(wanted: &str) -> Result<Self> {
        let password = server::random() + &server::random();
        let environment =
            [("POSTGRES_PASSWORD", &*password), ("PGDATA", "/everytest/data"), ("POSTGRES_INITDB_ARGS", "--no-sync")];
        let server = if wanted.contains("://") {
            None
        } else if wanted == "postgres" {
            let data = std::env::temp_dir().join(format!("everytest-postgres-{}", server::random()));
            let settings = SETTINGS.map(std::path::Path::new);
            let programs = programs()?;
            let arguments: Vec<_> = [&*programs, &*data].into_iter().chain(settings).collect();
            Some(Server::from_script(INSTALLED, &arguments, &environment)?)
        } else if wanted.contains([':', '/']) {
            let command: Vec<_> = ["postgres"].into_iter().chain(SETTINGS).collect();
            Some(Server::in_container(wanted, 5432, "/everytest", &environment, &command)?)
        } else {
            let known = "an address, an image such as postgres:18, or \"postgres\" for the one that is installed";
            return Err(PluginError::invalid(format!("the server {wanted:?} is not known; it can be {known}")));
        };
        let address = match &server {
            Some(server) => read_address(&format!("postgres://postgres:{password}@127.0.0.1:{}/postgres", server.port))?,
            None => read_address(wanted)?,
        };
        let name = format!("everytest_{}", server::random());
        let makes = loop {
            match connect(&address, &name).await {
                Ok((client, _)) => break client,
                Err(error) => {
                    let is_starting = error.as_db_error().is_none_or(|error| *error.code() == SqlState::CANNOT_CONNECT_NOW);
                    let Some(server) = server.as_ref().filter(|_| is_starting) else {
                        return Err(unreachable(&address, &error));
                    };
                    server.check()?;
                    sleep(STARTS).await;
                }
            }
        };
        let (drops, _) = connect(&address, &name).await.map_err(|error| unreachable(&address, &error))?;
        let host = Self {
            server,
            address,
            name,
            makes,
            drops: Arc::new(drops),
            count: AtomicUsize::new(0),
            templates: Mutex::default(),
            latest: Mutex::default(),
        };
        if host.server.is_none() {
            for row in host.makes.query(LEFT_BEHIND, &[]).await.map_err(|error| told(&error))? {
                host.discard(row.get(0));
            }
        }
        Ok(host)
    }

    fn address_of(&self, database: &str) -> Url {
        let mut address = self.address.clone();
        address.set_path(database);
        address
    }

    /// Makes a database, and answers its name.
    async fn make(&self, template: Option<&str>) -> Result<String> {
        let name = format!("{}_{}", self.name, self.count.fetch_add(1, Ordering::Relaxed));
        let template = template.map(|template| format!(" TEMPLATE {template}")).unwrap_or_default();
        let made = self.makes.batch_execute(&format!("CREATE DATABASE {name}{template}")).await;
        made.map(|()| name).map_err(|error| told(&error))
    }

    /// Drops a database without waiting for that.
    fn discard(&self, database: &str) {
        let sql = format!("DROP DATABASE IF EXISTS {database} WITH (FORCE)");
        let drops = Arc::clone(&self.drops);
        tokio::spawn(async move { drops.batch_execute(&sql).await });
    }

    async fn drop_all(&self) {
        let mine = "SELECT datname FROM pg_database WHERE starts_with(datname, $1)";
        // It is asked after all that are being made.
        for row in self.makes.query(mine, &[&format!("{}_", self.name)]).await.unwrap_or_default() {
            let name: &str = row.get(0);
            let _ = self.drops.batch_execute(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)")).await;
        }
    }

    fn template(&self, setup: &[(PathBuf, String)]) -> Arc<OnceCell<Template>> {
        let mut hasher = DefaultHasher::new();
        setup.hash(&mut hasher);
        let cell = Arc::clone(self.templates.lock().unwrap().entry(hasher.finish()).or_default());
        *self.latest.lock().unwrap() = Some(Arc::clone(&cell));
        cell
    }

    async fn set_up(&self, setup: &[(PathBuf, String)]) -> Result<Template> {
        let name = self.make(None).await?;
        match self.run_setup(&name, setup).await {
            Ok(tells) => Ok(Template { name, tells, copies: AsyncMutex::default() }),
            Err(error) => {
                self.discard(&name);
                Err(error)
            }
        }
    }

    /// Answers whether the database tells when something is written.
    async fn run_setup(&self, database: &str, setup: &[(PathBuf, String)]) -> Result<bool> {
        let address = self.address_of(database);
        let (client, _) = connect(&address, &self.name).await.map_err(|error| unreachable(&address, &error))?;
        // Not every user of a server that ran before may do that.
        let tells = client.batch_execute(TELL).await.is_ok();
        for (file, statements) in setup {
            run_file(&client, file, statements).await?;
        }
        drop(client);
        // A database that somebody is connected to cannot be copied, and the server looks again only after 100 ms.
        let others = "SELECT FROM pg_stat_activity WHERE datname = $1";
        let end = Instant::now() + CONNECTS_WITHIN;
        while Instant::now() < end && !self.makes.query(others, &[&database]).await.map_err(|error| told(&error))?.is_empty() {
            sleep(Duration::from_millis(1)).await;
        }
        Ok(tells)
    }
}

/// The folder of an installed Postgres: the one on the path, or else the newest.
fn programs() -> Result<PathBuf> {
    let mut others = server::folders("/usr/lib/postgresql", "", "bin");
    others.extend(server::folders("/usr", "pgsql-", "bin"));
    others.extend(server::folders("/opt/homebrew/opt", "postgresql", "bin"));
    others.extend(server::folders("/usr/local/opt", "postgresql", "bin"));
    let version = |folder: &PathBuf| {
        let digits: String = folder.to_string_lossy().chars().filter(char::is_ascii_digit).collect();
        digits.parse::<u32>().unwrap_or_default()
    };
    others.sort_by_key(|folder| std::cmp::Reverse(version(folder)));
    let found = server::path()
        .into_iter()
        .chain(others)
        .find(|folder| ["initdb", "postgres"].iter().all(|name| folder.join(name).is_file()));
    found.ok_or_else(|| PluginError::invalid("no Postgres is installed here; server: 'postgres:18' starts one in a container"))
}

impl Database {
    /// Opens the database that the test named.
    pub async fn open(address: &str) -> Result<Self> {
        let address = read_address(address)?;
        let (client, told) = connect(&address, "everytest").await.map_err(|error| unreachable(&address, &error))?;
        Ok(Self { client, changes: Changes { told, pause: PAUSE }, address, made: None })
    }

    pub fn close(&self) {
        if let Some((host, name)) = &self.made {
            host.discard(name);
        }
    }

    pub fn address(&self) -> &str {
        self.address.as_str()
    }

    pub fn changes(&self) -> Changes {
        self.changes.clone()
    }

    /// Gives up on a statement that waits for a lock, so that the next ones do not wait as well.
    async fn within<T>(&self, limit: Duration, work: impl Future<Output = Result<T>>) -> Result<T> {
        if let Ok(done) = timeout(limit.max(ANSWERS_WITHIN), work).await {
            return done;
        }
        let (_, tls) = tls::choose(&self.address);
        let _ = timeout(ANSWERS_WITHIN, self.client.cancel_token().cancel_query(tls)).await;
        Err(PluginError::timeout("The database gave no answer. Another connection may hold a lock."))
    }

    pub async fn clear(&self) -> Result<()> {
        self.client.batch_execute(CLEAR).await.map_err(|error| told(&error))
    }

    pub async fn run_file(&self, file: &PathBuf, statements: &str) -> Result<()> {
        run_file(&self.client, file, statements).await
    }

    pub async fn run(&self, sql: &str, values: &[Value], limit: Duration) -> Result<u64> {
        let values: Vec<_> = values.iter().map(Given).collect();
        let values: Vec<_> = values.iter().map(|value| value as &(dyn ToSql + Sync)).collect();
        self.within(limit, async { self.client.execute(sql, &values).await.map_err(|error| told(&error)) }).await
    }

    pub async fn insert(&self, table: &str, rows: &[&Value], limit: Duration) -> Result<()> {
        let table = table_name(table);
        let rows = rows.iter().map(|row| row.as_object());
        let rows: Option<Vec<_>> = rows.collect();
        let rows = rows.ok_or_else(|| PluginError::invalid("a row is an object with the columns"))?;
        for alike in rows.chunk_by(|one, next| one.keys().eq(next.keys())) {
            let columns = alike[0].keys().map(|name| quoted(name)).collect::<Vec<_>>().join(", ");
            if columns.is_empty() {
                for _ in alike {
                    self.run(&format!("INSERT INTO {table} DEFAULT VALUES"), &[], limit).await?;
                }
                continue;
            }
            // The server knows best how the types of the table look in JSON.
            let sql = format!("INSERT INTO {table} ({columns}) SELECT {columns} FROM json_populate_recordset(NULL::{table}, $1)");
            let alike = alike.iter().map(|row| Value::Object((*row).clone())).collect();
            self.run(&sql, &[Value::Array(alike)], limit).await?;
        }
        Ok(())
    }

    pub async fn query(&self, sql: &str, values: &[Value], limit: Duration) -> Result<Vec<Row>> {
        let sql = sql.trim_end().trim_end_matches(';');
        let sql = format!("WITH everytest AS (\n{sql}\n) SELECT to_json(everytest)::text FROM everytest");
        let values: Vec<_> = values.iter().map(Given).collect();
        let values: Vec<_> = values.iter().map(|value| value as &(dyn ToSql + Sync)).collect();
        let rows = self.within(limit, async { self.client.query(&sql, &values).await.map_err(|error| told(&error)) }).await?;
        rows.iter().map(|row| serde_json::from_str(row.get(0)).map_err(PluginError::internal)).collect()
    }

    /// Of a table, in the order of its primary key, those that have all `columns`.
    pub async fn table(&self, name: &str, columns: Option<&Map<String, Value>>, limit: Duration) -> Result<Vec<Row>> {
        let table = table_name(name);
        let columns = columns.into_iter().flatten();
        let (conditions, values): (Vec<_>, Vec<_>) = columns
            .enumerate()
            .map(|(at, (name, value))| (format!("{} IS NOT DISTINCT FROM ${}", quoted(name), at + 1), value.clone()))
            .unzip();
        let conditions = if conditions.is_empty() { String::new() } else { format!(" WHERE {}", conditions.join(" AND ")) };
        let key = "SELECT attname AS name FROM pg_index JOIN pg_attribute ON attrelid = indrelid AND attnum = ANY (indkey)
            WHERE indrelid = $1::regclass AND indisprimary ORDER BY array_position(indkey::int2[], attnum)";
        let key = self.query(key, &[table.clone().into()], limit).await?;
        let key: Vec<_> = key.iter().filter_map(|row| row["name"].as_str()).map(quoted).collect();
        let order = if key.is_empty() { String::new() } else { format!(" ORDER BY {}", key.join(", ")) };
        self.query(&format!("SELECT * FROM {table}{conditions}{order}"), &values, limit).await
    }

    pub async fn summary(&self) -> Result<Vec<String>> {
        let tables = "SELECT schemaname AS schema, tablename AS name FROM pg_tables
            WHERE schemaname !~ '^pg_' AND schemaname NOT IN ('information_schema', 'everytest') ORDER BY 1, 2";
        let mut lines = Vec::new();
        for table in self.query(tables, &[], ANSWERS_WITHIN).await? {
            let [schema, name] = ["schema", "name"].map(|column| table[column].as_str().unwrap_or_default());
            let count = format!(
                "SELECT count(*) AS count FROM (SELECT FROM {}.{} LIMIT {}) counted",
                quoted(schema),
                quoted(name),
                COUNTED + 1
            );
            let rows = self.query(&count, &[], ANSWERS_WITHIN).await?;
            let count = rows.first().and_then(|row| row["count"].as_u64()).unwrap_or_default();
            let count = if count > COUNTED as u64 { format!("more than {COUNTED}") } else { count.to_string() };
            let name = if schema == "public" { name.to_owned() } else { format!("{schema}.{name}") };
            lines.push(format!("table {name:?}: {count} rows"));
        }
        Ok(lines)
    }
}

/// What a test wrote. It is sent as text, which the server reads as whatever type it needs there.
#[derive(Debug)]
struct Given<'a>(&'a Value);

impl ToSql for Given<'_> {
    fn to_sql(&self, ty: &Type, out: &mut BytesMut) -> std::result::Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        match self.0 {
            Value::Null => return Ok(IsNull::Yes),
            Value::String(text) => out.extend_from_slice(text.as_bytes()),
            Value::Array(items) if matches!(ty.kind(), Kind::Array(_)) => out.extend_from_slice(array(items).as_bytes()),
            value => out.extend_from_slice(value.to_string().as_bytes()),
        }
        Ok(IsNull::No)
    }

    fn accepts(_: &Type) -> bool {
        true
    }

    fn encode_format(&self, _: &Type) -> Format {
        Format::Text
    }

    to_sql_checked!();
}

/// A list the way Postgres writes it: `{1,"two",NULL}`.
fn array(items: &[Value]) -> String {
    let items = items.iter().map(|item| match item {
        Value::Null => "NULL".to_owned(),
        Value::Array(items) => array(items),
        Value::String(text) => format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")),
        Value::Object(_) => format!("\"{}\"", item.to_string().replace('\\', "\\\\").replace('"', "\\\"")),
        _ => item.to_string(),
    });
    format!("{{{}}}", items.collect::<Vec<_>>().join(","))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn lists_are_written_the_way_postgres_reads_them() {
        let list = json!([1, "a \"b\" \\c", null, [true]]);
        assert_eq!(array(list.as_array().unwrap()), r#"{1,"a \"b\" \\c",NULL,{true}}"#);
    }

    #[test]
    fn a_wrong_address_is_not_repeated() {
        let error = read_address("mongodb://ada:secret@localhost/shop").unwrap_err();
        assert!(!error.message.contains("secret"), "{error}");
    }
}
