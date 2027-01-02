//! MySQL and MariaDB. They cannot copy a database, so the setup runs for every test, ahead of time.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_service_sdk::{ANSWERS_WITHIN, CONNECTS_WITHIN, Changes, STARTS, Server, folders, path, random, trusted};
use mysql_async::{
    BinlogStreamRequest, Column, Conn, Error, Opts, OptsBuilder, SslOpts, Value as Stored, binlog::events::EventData,
    consts::ColumnType, prelude::Queryable,
};
use serde_json::{Map, Value};
use tokio::{
    sync::{Mutex as AsyncMutex, watch},
    time::{sleep, timeout},
};
use tokio_stream::StreamExt;
use url::Url;

use crate::{
    Row,
    pool::{COUNTED, Host, Hosts, Setup},
};

/// What is lost in a crash is not needed after it. MariaDB writes no log of changes unless it is told to.
const SETTINGS: [&str; 9] = [
    "--innodb-flush-log-at-trx-commit=0",
    "--innodb-doublewrite=0",
    "--sync-binlog=0",
    "--log-bin=changes",
    "--binlog-format=ROW",
    "--server-id=1",
    "--max-connections=500",
    "--skip-name-resolve",
    "--loose-mysqlx=0",
];

/// The entry points of the images start a server only to set the password, and stop it again, which takes seconds. They are left to
/// images that bring more to set up.
const IN_CONTAINER: &str = r#"
if [ -n "$MYSQL_DATABASE$MYSQL_USER$MARIADB_DATABASE$MARIADB_USER$MARIADB_REPLICATION_USER$(ls /docker-entrypoint-initdb.d)" ]; then
  # Percona has it in the root folder.
  PATH=$PATH:/ exec docker-entrypoint.sh "$@"
fi
cat >/tmp/first.sql <<END
ALTER USER 'root'@'localhost' IDENTIFIED BY '$MYSQL_ROOT_PASSWORD';
CREATE USER 'root'@'%' IDENTIFIED BY '$MYSQL_ROOT_PASSWORD';
GRANT ALL ON *.* TO 'root'@'%' WITH GRANT OPTION;
END
if command -v mariadbd; then
  server=mariadbd
  mariadb-install-db --user=mysql --auth-root-authentication-method=normal --skip-test-db
else
  server=mysqld
  mysqld --user=mysql --initialize-insecure
fi && exec $server --user=mysql --init-file=/tmp/first.sql "$@"
"#;

/// Gets a port, the server, what sets up its data (which MySQL does itself) and a folder that is removed at the end.
const INSTALLED: &str = r#"
port=$1 server=$2 install=$3 data=$4
shift 4
exec 3<&0
umask 077
mkdir "$data" || exit
cat >"$data/first.sql" <<END
CREATE USER IF NOT EXISTS 'root'@'127.0.0.1';
ALTER USER 'root'@'127.0.0.1' IDENTIFIED BY '$MYSQL_ROOT_PASSWORD';
GRANT ALL ON *.* TO 'root'@'127.0.0.1' WITH GRANT OPTION;
END
if [ -n "$install" ]; then
  "$install" --no-defaults --datadir="$data/db" --auth-root-authentication-method=normal --skip-test-db >&2
else
  "$server" --no-defaults --initialize-insecure --datadir="$data/db" >&2
fi && {
  "$server" --no-defaults --datadir="$data/db" --port="$port" --bind-address=127.0.0.1 --socket="$data/socket" \
    --pid-file="$data/pid" --init-file="$data/first.sql" "$@" </dev/null &
  process=$!
  # Only the server prints from here on, so its end is seen.
  exec 2>/dev/null
  cat <&3 >/dev/null
  kill -TERM $process
  wait $process
}
rm -rf "$data"
"#;

/// What plugins left that were killed: a plugin holds a lock by the name its databases begin with.
const LEFT_BEHIND: &str = "
SELECT schema_name FROM information_schema.schemata
WHERE schema_name REGEXP '^everytest_[0-9a-f]{16}_[0-9]+$' AND IS_FREE_LOCK(LEFT(schema_name, 26)) = 1";

type Listeners = Arc<Mutex<HashMap<String, watch::Sender<()>>>>;

/// A server on which databases are made.
pub struct Mysql {
    /// None if it ran before.
    server: Option<Server>,
    address: Url,
    /// What the names of its databases begin with.
    name: String,
    /// Holds the lock that says we are here.
    holds: AsyncMutex<Conn>,
    drops: Arc<AsyncMutex<Conn>>,
    count: AtomicUsize,
    /// Who hears of the changes to a database. None if the server does not tell.
    listeners: Option<Listeners>,
}

/// The database of a test.
pub struct Database {
    options: Opts,
    /// None after it was given up on.
    connection: AsyncMutex<Option<Conn>>,
    changes: Changes,
    address: Url,
    /// Where it was made, unless the test named it.
    made: Option<(Arc<Mysql>, String)>,
}

fn told(error: &Error) -> PluginError {
    PluginError::invalid(match error {
        Error::Server(error) => error.message.clone(),
        error => error.to_string(),
    })
}

fn quoted(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// The name of a table, which may begin with that of its database.
fn table_name(name: &str) -> String {
    name.split('.').map(quoted).collect::<Vec<_>>().join(".")
}

/// Never says the address, which can have a password.
fn read_address(address: &str) -> Result<Url> {
    let url = Url::parse(address).ok().filter(|url| matches!(url.scheme(), "mysql" | "mariadb"));
    url.ok_or_else(|| PluginError::invalid("the address of a database begins with postgres:// or mysql://"))
}

/// The address the way the client wants it. Its own reader refuses options that other clients have.
fn options(address: &Url) -> Opts {
    let decoded = |text: &str| percent_encoding::percent_decode_str(text).decode_utf8_lossy().into_owned();
    let database = Some(decoded(address.path().trim_start_matches('/'))).filter(|name| !name.is_empty());
    let mode = address.query_pairs().find(|(name, _)| matches!(&**name, "ssl-mode" | "sslmode"));
    let mode = mode.map(|(_, mode)| mode.to_ascii_uppercase().replace('-', "_"));
    let checked = || {
        // Without a file, those of the public authorities are left.
        SslOpts::default().with_root_certs(trusted().ok().flatten().into_iter().map(Into::into).collect())
    };
    let tls = match mode.as_deref() {
        Some("REQUIRED" | "REQUIRE") => Some(SslOpts::default().with_danger_accept_invalid_certs(true)),
        Some("VERIFY_CA") => Some(checked().with_danger_skip_domain_validation(true)),
        Some("VERIFY_IDENTITY" | "VERIFY_FULL") => Some(checked()),
        _ => None,
    };
    let options = OptsBuilder::default()
        .ip_or_hostname(address.host_str().unwrap_or("localhost"))
        .tcp_port(address.port().unwrap_or(3306))
        .user(Some(decoded(address.username())))
        .pass(address.password().map(decoded))
        .db_name(database)
        .ssl_opts(tls)
        // Rows that are already as an UPDATE wants them count as well, as in other databases.
        .client_found_rows(true)
        .prefer_socket(false);
    options.into()
}

/// Says where it failed, but without the user and the password.
async fn connect(options: &Opts) -> std::result::Result<Conn, (PluginError, bool)> {
    let place = format!("{}:{}", options.ip_or_hostname(), options.tcp_port());
    let failed = |reason: &str, is_answer| (PluginError::invalid(format!("no connection to {place}: {reason}")), is_answer);
    match timeout(CONNECTS_WITHIN, Conn::new(options.clone())).await {
        Ok(Ok(connection)) => Ok(connection),
        Ok(Err(error)) => Err(failed(&told(&error).message, matches!(error, Error::Server(_)))),
        Err(_) => Err(failed("no answer", false)),
    }
}

async fn run_file(connection: &mut Conn, file: &Path, statements: &str) -> Result<()> {
    let failed = |error: Error| PluginError::invalid(format!("{}: {}", file.display(), told(&error).message));
    connection.query_drop(statements).await.map_err(failed)
}

/// Follows the log in which the server keeps all changes, and tells the listeners. Answers nothing if there is no such
/// log, or the user may not read it.
async fn follow(options: &Opts) -> Option<Listeners> {
    let mut connection = connect(options).await.ok()?;
    let place: Option<mysql_async::Row> = match connection.query_first("SHOW BINARY LOG STATUS").await {
        Ok(place) => place,
        // What it is called in MariaDB and before MySQL 8.2.
        Err(_) => connection.query_first("SHOW MASTER STATUS").await.ok()?,
    };
    let place = place?;
    let (file, position): (Vec<u8>, u64) = (place.get(0)?, place.get(1)?);
    let id = u32::from_str_radix(&random()[..8], 16).ok()?.max(2);
    let request = BinlogStreamRequest::new(id).with_filename(&file).with_pos(position);
    let mut events = connection.get_binlog_stream(request).await.ok()?;
    // It begins with where it is, unless it is refused.
    timeout(ANSWERS_WITHIN, events.next()).await.ok()??.ok()?;
    let listeners = Listeners::default();
    let known = Arc::downgrade(&listeners);
    tokio::spawn(async move {
        while let Some(Ok(event)) = events.next().await {
            let Some(listeners) = known.upgrade() else { return };
            let listeners = listeners.lock().unwrap();
            let tell = |database: &str| {
                if let Some(listener) = listeners.get(database) {
                    listener.send_replace(());
                }
            };
            match event.read_data() {
                Ok(Some(EventData::TableMapEvent(table))) => tell(&table.database_name()),
                Ok(Some(EventData::QueryEvent(query))) => tell(&query.schema()),
                // A compressed transaction does not say whose it is.
                Ok(Some(EventData::TransactionPayloadEvent(_))) => listeners.values().for_each(|listener| {
                    listener.send_replace(());
                }),
                _ => {}
            }
        }
        // Whoever listens finds out that nobody will tell any more.
        if let Some(listeners) = known.upgrade() {
            listeners.lock().unwrap().clear();
        }
    });
    Some(listeners)
}

/// The first of these programs that is installed.
fn program(names: &[&str]) -> Option<PathBuf> {
    let mut places = path();
    places.extend(["/usr/sbin", "/usr/libexec", "/usr/local/mysql/bin"].map(PathBuf::from));
    for start in ["mysql", "mariadb"] {
        places.extend(folders("/opt/homebrew/opt", start, "bin"));
        places.extend(folders("/usr/local/opt", start, "bin"));
    }
    let find = |name: &&str| places.iter().map(|folder| folder.join(name)).find(|file| file.is_file());
    names.iter().find_map(find)
}

fn start_installed(wanted: &str, environment: &[(&str, &str)]) -> Result<Server> {
    let is_mariadb = wanted == "mariadb";
    let missing = || {
        let (name, image) = if is_mariadb { ("MariaDB", "mariadb:11") } else { ("MySQL", "mysql:9") };
        PluginError::invalid(format!("no {name} is installed here; server: '{image}' starts one in a container"))
    };
    let server = program(&[if is_mariadb { "mariadbd" } else { "mysqld" }]).ok_or_else(missing)?;
    let install = if is_mariadb { program(&["mariadb-install-db"]).ok_or_else(missing)? } else { PathBuf::new() };
    let data = std::env::temp_dir().join(format!("everytest-mysql-{}", random()));
    let arguments: Vec<_> = [&*server, &*install, &*data].into_iter().chain(SETTINGS.map(Path::new)).collect();
    Server::from_script(INSTALLED, &arguments, environment)
}

impl Host for Mysql {
    /// The files that run in every database.
    type Template = Vec<(PathBuf, String)>;

    async fn open(wanted: &str) -> Result<Self> {
        let password = random() + &random();
        let environment = [
            ("MYSQL_ROOT_PASSWORD", &*password),
            ("MARIADB_ROOT_PASSWORD", &*password),
            // Reading all time zones takes longer than the rest of the start.
            ("MYSQL_INITDB_SKIP_TZINFO", "1"),
            ("MARIADB_INITDB_SKIP_TZINFO", "1"),
        ];
        let server = if wanted.contains("://") {
            None
        } else if matches!(wanted, "mysql" | "mariadb") {
            Some(start_installed(wanted, &environment)?)
        } else {
            let server = [&["/bin/sh", "-c", IN_CONTAINER, "sh"], &SETTINGS[..]].concat();
            // The user of Percona's images is not root, and has to write there.
            Some(Server::in_container(wanted, &[3306], "/var/lib/mysql:mode=1777", &environment, &server)?)
        };
        let address = match &server {
            Some(server) => read_address(&format!("mysql://root:{password}@127.0.0.1:{}/", server.port))?,
            None => read_address(wanted)?,
        };
        let mut everywhere = address.clone();
        everywhere.set_path("");
        let options = options(&everywhere);
        let mut holds = loop {
            match connect(&options).await {
                Ok(connection) => break connection,
                Err((error, is_answer)) => {
                    let Some(server) = server.as_ref().filter(|_| !is_answer) else { return Err(error) };
                    server.check()?;
                    sleep(STARTS).await;
                }
            }
        };
        let name = format!("everytest_{}", random());
        holds.exec_drop("DO GET_LOCK(?, 0)", (&name,)).await.map_err(|error| told(&error))?;
        let left: Vec<String> = match server {
            Some(_) => Vec::new(),
            None => holds.query(LEFT_BEHIND).await.map_err(|error| told(&error))?,
        };
        let mut drops = connect(&options).await.map_err(|(error, _)| error)?;
        drops.query_drop("SET lock_wait_timeout = 5").await.map_err(|error| told(&error))?;
        let listeners = follow(&options).await;
        let host = Self {
            server,
            address,
            name,
            holds: AsyncMutex::new(holds),
            drops: Arc::new(AsyncMutex::new(drops)),
            count: AtomicUsize::new(0),
            listeners,
        };
        left.into_iter().for_each(|name| host.discard(name));
        Ok(host)
    }

    async fn is_alive(&self) -> bool {
        self.holds.lock().await.ping().await.is_ok() && self.drops.lock().await.ping().await.is_ok()
    }

    async fn set_up(&self, setup: &Setup) -> Result<Self::Template> {
        Ok(setup.to_vec())
    }

    async fn make(&self, files: &Self::Template) -> Result<String> {
        let name = format!("{}_{}", self.name, self.count.fetch_add(1, Ordering::Relaxed));
        let mut address = self.address.clone();
        address.set_path("");
        let mut connection = connect(&options(&address)).await.map_err(|(error, _)| error)?;
        connection.query_drop(format!("CREATE DATABASE {name}")).await.map_err(|error| told(&error))?;
        connection.query_drop(format!("USE {name}")).await.map_err(|error| told(&error))?;
        for (file, statements) in files {
            if let Err(error) = run_file(&mut connection, file, statements).await {
                self.discard(name);
                return Err(error);
            }
        }
        let _ = connection.disconnect().await;
        Ok(name)
    }

    async fn stop(&self) {
        if let Some(server) = &self.server {
            return server.stop().await;
        }
        let mut connection = self.drops.lock().await;
        let mine = "SELECT schema_name FROM information_schema.schemata WHERE LEFT(schema_name, 27) = ?";
        let mine: Vec<String> = connection.exec(mine, (format!("{}_", self.name),)).await.unwrap_or_default();
        for name in mine {
            drop_database(&mut connection, &name).await;
        }
    }
}

async fn drop_database(connection: &mut Conn, name: &str) {
    // An app that is still connected can hold a lock on a table.
    let others: Vec<u64> =
        connection.exec("SELECT id FROM information_schema.processlist WHERE db = ?", (name,)).await.unwrap_or_default();
    for id in others {
        let _ = connection.query_drop(format!("KILL {id}")).await;
    }
    let _ = connection.query_drop(format!("DROP DATABASE IF EXISTS {name}")).await;
}

impl Mysql {
    /// Drops a database without waiting for that.
    fn discard(&self, name: String) {
        let drops = Arc::clone(&self.drops);
        tokio::spawn(async move { drop_database(&mut *drops.lock().await, &name).await });
    }
}

impl Database {
    /// Opens a new database on the server `wanted`.
    pub async fn make(hosts: &Hosts<Mysql>, wanted: &str, setup: &Setup) -> Result<Self> {
        let (host, _, name) = hosts.take(wanted, setup).await?;
        let mut address = host.address.clone();
        address.set_path(&name);
        let changes = host.listeners.as_ref().map(|listeners| {
            let (tell, told) = watch::channel(());
            listeners.lock().unwrap().insert(name.clone(), tell);
            told
        });
        Self::connect(address, Changes::new(changes, true), Some((host, name))).await
    }

    /// Opens the database that the test named.
    pub async fn open(address: &str) -> Result<Self> {
        Self::connect(read_address(address)?, Changes::new(None, false), None).await
    }

    async fn connect(address: Url, changes: Changes, made: Option<(Arc<Mysql>, String)>) -> Result<Self> {
        let options = options(&address);
        let connection = connect(&options).await.map_err(|(error, _)| error)?;
        Ok(Self { options, connection: AsyncMutex::new(Some(connection)), changes, address, made })
    }

    pub fn close(&self) {
        if let Some((host, name)) = &self.made {
            if let Some(listeners) = &host.listeners {
                listeners.lock().unwrap().remove(name);
            }
            host.discard(name.clone());
        }
    }

    pub fn address(&self) -> &str {
        self.address.as_str()
    }

    pub fn changes(&self) -> Changes {
        self.changes.clone()
    }

    /// Runs a statement; answers its rows, and how many it changed.
    async fn ask(&self, sql: &str, values: Vec<Stored>, limit: Duration) -> Result<(Vec<mysql_async::Row>, u64)> {
        let mut place = self.connection.lock().await;
        let mut connection = match place.take() {
            Some(connection) => connection,
            None => connect(&self.options).await.map_err(|(error, _)| error)?,
        };
        let work = async {
            // Some statements cannot be prepared, and those take no values.
            if values.is_empty() {
                let mut result = connection.query_iter(sql).await?;
                let changed = result.affected_rows();
                return Ok((result.collect().await?, changed));
            }
            let mut result = connection.exec_iter(sql, values).await?;
            let changed = result.affected_rows();
            Ok((result.collect().await?, changed))
        };
        if let Ok(done) = timeout(limit.max(ANSWERS_WITHIN), work).await {
            *place = Some(connection);
            return done.map_err(|error: Error| told(&error));
        }
        // It still waits, and what it answers later would be taken for the answer to something else.
        let id = connection.id();
        drop(connection);
        if let Ok(mut other) = connect(&self.options).await {
            let _ = other.query_drop(format!("KILL {id}")).await;
        }
        Err(PluginError::timeout("The database gave no answer. Another connection may hold a lock."))
    }

    /// Drops the database, and makes it again with the same letters.
    pub async fn clear(&self) -> Result<()> {
        let letters = "SELECT DATABASE() AS name, @@character_set_database AS letters, @@collation_database AS sorting";
        let rows = self.query(letters, &[], CONNECTS_WITHIN).await?;
        let read = |column: &str| rows.first().and_then(|row| row[column].as_str()).map(ToOwned::to_owned);
        let (Some(name), Some(letters), Some(sorting)) = (read("name"), read("letters"), read("sorting")) else {
            return Err(PluginError::invalid("the address has to name a database"));
        };
        let name = quoted(&name);
        for sql in [
            format!("DROP DATABASE {name}"),
            format!("CREATE DATABASE {name} CHARACTER SET {letters} COLLATE {sorting}"),
            format!("USE {name}"),
        ] {
            self.ask(&sql, Vec::new(), CONNECTS_WITHIN).await?;
        }
        Ok(())
    }

    pub async fn run_file(&self, file: &Path, statements: &str) -> Result<()> {
        let mut place = self.connection.lock().await;
        let connection = place.as_mut().ok_or_else(|| PluginError::invalid("the connection was given up on"))?;
        run_file(connection, file, statements).await
    }

    pub async fn run(&self, sql: &str, values: &[Value], limit: Duration) -> Result<u64> {
        Ok(self.ask(sql, values.iter().map(stored).collect(), limit).await?.1)
    }

    pub async fn insert(&self, table: &str, rows: &[&Value], limit: Duration) -> Result<()> {
        /// How many values a statement can have.
        const MOST: usize = 65_535;
        let table = table_name(table);
        let rows: Option<Vec<_>> = rows.iter().map(|row| row.as_object()).collect();
        let rows = rows.ok_or_else(|| PluginError::invalid("a row is an object with the columns"))?;
        for alike in rows.chunk_by(|one, next| one.keys().eq(next.keys())) {
            let columns = alike[0].keys().map(|name| quoted(name)).collect::<Vec<_>>().join(", ");
            let places = format!("({})", vec!["?"; alike[0].len()].join(", "));
            for some in alike.chunks(MOST / alike[0].len().max(1)) {
                let places = vec![&*places; some.len()].join(", ");
                let values = some.iter().flat_map(|row| row.values()).map(stored).collect();
                self.ask(&format!("INSERT INTO {table} ({columns}) VALUES {places}"), values, limit).await?;
            }
        }
        Ok(())
    }

    pub async fn query(&self, sql: &str, values: &[Value], limit: Duration) -> Result<Vec<Row>> {
        let (rows, _) = self.ask(sql, values.iter().map(stored).collect(), limit).await?;
        let read_row = |row: mysql_async::Row| {
            let columns = row.columns();
            columns
                .iter()
                .zip(row.unwrap())
                .map(|(column, value)| (column.name_str().into_owned(), read(value, column)))
                .collect()
        };
        Ok(rows.into_iter().map(read_row).collect())
    }

    /// Of a table, in the order of its primary key, those that have all `columns`.
    pub async fn table(&self, name: &str, columns: Option<&Map<String, Value>>, limit: Duration) -> Result<Vec<Row>> {
        let table = table_name(name);
        let (mut conditions, mut values) = (Vec::new(), Vec::new());
        for (name, value) in columns.into_iter().flatten() {
            let name = quoted(name);
            values.push(value.clone());
            // The same JSON can be written in many ways.
            if value.is_object() || value.is_array() {
                conditions.push(format!("JSON_CONTAINS({name}, ?) AND JSON_CONTAINS(?, {name})"));
                values.push(value.clone());
            } else {
                conditions.push(format!("{name} <=> ?"));
            }
        }
        let conditions = if conditions.is_empty() { String::new() } else { format!(" WHERE {}", conditions.join(" AND ")) };
        let key = self.query(&format!("SHOW KEYS FROM {table} WHERE Key_name = 'PRIMARY'"), &[], limit).await?;
        let key: Vec<_> = key.iter().filter_map(|row| row["Column_name"].as_str()).map(quoted).collect();
        let order = if key.is_empty() { String::new() } else { format!(" ORDER BY {}", key.join(", ")) };
        self.query(&format!("SELECT * FROM {table}{conditions}{order}"), &values, limit).await
    }

    pub async fn summary(&self) -> Result<Vec<String>> {
        let tables = "SELECT table_name AS name FROM information_schema.tables
            WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE' ORDER BY 1";
        let mut lines = Vec::new();
        for table in self.query(tables, &[], ANSWERS_WITHIN).await? {
            let name = table["name"].as_str().unwrap_or_default();
            let count = format!("SELECT count(*) AS count FROM (SELECT 1 FROM {} LIMIT {}) counted", quoted(name), COUNTED + 1);
            let rows = self.query(&count, &[], ANSWERS_WITHIN).await?;
            let count = rows.first().and_then(|row| row["count"].as_u64()).unwrap_or_default();
            let count = if count > COUNTED as u64 { format!("more than {COUNTED}") } else { count.to_string() };
            lines.push(format!("table {name:?}: {count} rows"));
        }
        Ok(lines)
    }
}

/// What a test wrote, as the server takes it. Lists and objects are JSON.
fn stored(value: &Value) -> Stored {
    match value {
        Value::Null => Stored::NULL,
        Value::Bool(is) => Stored::Int((*is).into()),
        Value::Number(number) => match (number.as_i64(), number.as_u64()) {
            (Some(whole), _) => Stored::Int(whole),
            (_, Some(whole)) => Stored::UInt(whole),
            _ => Stored::Double(number.as_f64().unwrap_or_default()),
        },
        Value::String(text) => Stored::Bytes(text.clone().into_bytes()),
        _ => Stored::Bytes(value.to_string().into_bytes()),
    }
}

/// What the server answered. Dates are written the way it writes them itself.
fn read(value: Stored, column: &Column) -> Value {
    use ColumnType::*;
    /// What the server says of texts that are only bytes.
    const BINARY: u16 = 63;
    let parts = |micros: u32| match usize::from(column.decimals()) {
        digits @ 1..=6 => format!(".{}", &format!("{micros:06}")[..digits]),
        _ => String::new(),
    };
    match value {
        Stored::NULL => Value::Null,
        Stored::Int(whole) => whole.into(),
        Stored::UInt(whole) => whole.into(),
        // Shortest that is the same number, and not the nearest one of twice the size.
        Stored::Float(number) => number.to_string().parse::<f64>().unwrap_or_default().into(),
        Stored::Double(number) => number.into(),
        Stored::Date(year, month, day, ..) if column.column_type() == MYSQL_TYPE_DATE => {
            format!("{year:04}-{month:02}-{day:02}").into()
        }
        Stored::Date(year, month, day, hour, minute, second, micros) => {
            format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}{}", parts(micros)).into()
        }
        Stored::Time(is_negative, days, hours, minutes, seconds, micros) => {
            let (sign, hours) = (if is_negative { "-" } else { "" }, days * 24 + u32::from(hours));
            format!("{sign}{hours:02}:{minutes:02}:{seconds:02}{}", parts(micros)).into()
        }
        Stored::Bytes(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            match column.column_type() {
                MYSQL_TYPE_DECIMAL
                | MYSQL_TYPE_NEWDECIMAL
                | MYSQL_TYPE_TINY
                | MYSQL_TYPE_SHORT
                | MYSQL_TYPE_INT24
                | MYSQL_TYPE_LONG
                | MYSQL_TYPE_LONGLONG
                | MYSQL_TYPE_YEAR
                | MYSQL_TYPE_FLOAT
                | MYSQL_TYPE_DOUBLE
                | MYSQL_TYPE_JSON => serde_json::from_str(&text).unwrap_or_else(|_| text.into()),
                MYSQL_TYPE_BIT => bytes.iter().fold(0, |all: u64, byte| all << 8 | u64::from(*byte)).into(),
                MYSQL_TYPE_VARCHAR
                | MYSQL_TYPE_VAR_STRING
                | MYSQL_TYPE_STRING
                | MYSQL_TYPE_TINY_BLOB
                | MYSQL_TYPE_BLOB
                | MYSQL_TYPE_MEDIUM_BLOB
                | MYSQL_TYPE_LONG_BLOB
                | MYSQL_TYPE_GEOMETRY
                    if column.character_set() == BINARY =>
                {
                    bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>().into()
                }
                _ => text.into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_to_answer_read_the_same() {
        let decimal = Column::new(ColumnType::MYSQL_TYPE_NEWDECIMAL);
        assert_eq!(read(Stored::Bytes(b"12.50".to_vec()), &decimal), 12.5);
        let time = Column::new(ColumnType::MYSQL_TYPE_DATETIME).with_decimals(3);
        assert_eq!(read(Stored::Date(2030, 1, 2, 3, 4, 5, 60_000), &time), "2030-01-02 03:04:05.060");
        assert_eq!(read(Stored::Bytes(b"2030-01-02 03:04:05.060".to_vec()), &time), "2030-01-02 03:04:05.060");
        assert_eq!(read(Stored::Float(0.1), &Column::new(ColumnType::MYSQL_TYPE_FLOAT)), 0.1);
    }

    #[test]
    fn an_address_may_have_options_of_other_clients() {
        let address = read_address("mariadb://ada:p%40ss@db:3307/shop?charset=utf8mb4").unwrap();
        let options = options(&address);
        assert_eq!((options.user(), options.pass(), options.db_name()), (Some("ada"), Some("p@ss"), Some("shop")));
        assert_eq!((options.ip_or_hostname(), options.tcp_port()), ("db", 3307));
    }
}
