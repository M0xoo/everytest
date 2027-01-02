//! Where a test has its documents: a database of its own on a server.

use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_service_sdk::{ANSWERS_WITHIN, CONNECTS_WITHIN, Changes, STARTS, Server, folders, path, random, trusted};
use mongodb::{
    Client, Database,
    bson::{Document, doc, from_slice, to_vec},
    error::{Error, ErrorKind, WriteFailure},
    options::{ClientOptions, Tls},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::{Mutex as AsyncMutex, watch},
    time::{sleep, timeout},
};
use tokio_stream::StreamExt;

/// Only a server that belongs to a set tells of changes. It ends without waiting for its clients.
const SETTINGS: &[&str] = &[
    "--replSet",
    "everytest",
    "--wiredTigerCacheSizeGB",
    "0.5",
    "--setParameter",
    "diagnosticDataCollectionEnabled=false",
    "--setParameter",
    "shutdownTimeoutMillisForSignaledShutdown=0",
];

const IN_CONTAINER: &[&str] = &["sh", "-c", r#"exec mongod --bind_ip_all "$@" >&2"#, "mongod"];

/// Gets a port, the server and a folder that is removed at the end.
const INSTALLED: &str = r#"
port=$1 server=$2 data=$3
shift 3
exec 3<&0
umask 077
mkdir "$data" || exit
"$server" --port "$port" --bind_ip 127.0.0.1 --dbpath "$data" "$@" </dev/null >&2 &
process=$!
# Only the server prints from here on, so its end is seen.
exec 2>/dev/null
cat <&3 >/dev/null
kill -INT $process
wait $process
rm -rf "$data"
"#;

/// What a server answers that belongs to a set already.
const ALREADY: i32 = 23;

/// The tests that wait for changes, by the names of their databases.
type Listeners = Arc<Mutex<HashMap<String, watch::Sender<()>>>>;

#[derive(Default)]
pub struct Servers {
    known: AsyncMutex<HashMap<String, Arc<Host>>>,
}

struct Host {
    /// None if it ran before.
    server: Option<Server>,
    address: String,
    client: Client,
    /// What our connections and the names of our databases begin with.
    name: String,
    count: AtomicUsize,
    listeners: Option<Listeners>,
    open: Mutex<BTreeSet<String>>,
}

/// The database of a test.
pub struct Space {
    pub database: Database,
    pub address: String,
    pub changes: Changes,
    /// None if the test named it.
    host: Option<Arc<Host>>,
}

pub fn told(error: &Error) -> PluginError {
    let message = match &*error.kind {
        ErrorKind::Command(error) => error.message.clone(),
        ErrorKind::Write(WriteFailure::WriteError(error)) => error.message.clone(),
        ErrorKind::InsertMany(error) => {
            error.write_errors.iter().flatten().next().map_or_else(|| "the write failed".into(), |error| error.message.clone())
        }
        ErrorKind::ServerSelection { .. } => "no answer".into(),
        _ => error.kind.to_string(),
    };
    PluginError::invalid(message)
}

/// The parts of an address: up to the path, the database, and the options.
fn split(address: &str) -> Result<(&str, &str, &str)> {
    let start = ["mongodb://", "mongodb+srv://"].into_iter().find(|start| address.starts_with(start));
    // Never says the address, which can have a password.
    let start = start.ok_or_else(|| PluginError::invalid("the address of a server begins with mongodb://"))?.len();
    let (place, options) = address.split_once('?').unwrap_or((address, ""));
    let end = place[start..].find('/').map_or(place.len(), |at| start + at);
    Ok((&place[..end], place[end..].trim_start_matches('/'), options))
}

/// The address of another database on the same server.
fn address_of(address: &str, name: &str) -> Result<String> {
    let (place, database, options) = split(address)?;
    let mut options: Vec<_> = options.split('&').filter(|option| !option.is_empty()).map(ToOwned::to_owned).collect();
    let is_said = options.iter().any(|option| option.to_lowercase().starts_with("authsource="));
    if place.contains('@') && !is_said {
        // Where the user is known, which is otherwise the database in the address.
        options.push(format!("authSource={}", if database.is_empty() { "admin" } else { database }));
    }
    let options = if options.is_empty() { String::new() } else { format!("?{}", options.join("&")) };
    Ok(format!("{place}/{name}{options}"))
}

async fn connect(address: &str, name: &str) -> Result<Client> {
    let (place, ..) = split(address)?;
    let place = place.rsplit(['@', '/']).next().unwrap_or_default();
    let failed = |error: Error| PluginError::invalid(format!("no connection to {place}: {}", told(&error).message));
    let mut options = ClientOptions::parse(address).await.map_err(failed)?;
    if let Some(Tls::Enabled(tls)) = &mut options.tls
        && tls.ca_file_path.is_none()
    {
        tls.ca_file_path = trusted().map_err(PluginError::internal)?;
    }
    options.app_name = Some(name.to_owned());
    options.server_selection_timeout.get_or_insert(CONNECTS_WITHIN);
    let client = Client::with_options(options).map_err(failed)?;
    client.database("admin").run_command(doc! { "ping": 1 }).await.map_err(failed)?;
    Ok(client)
}

/// Asks a server that is starting, which a client would do only twice a second.
async fn ask(port: u16, command: Document) -> Option<Document> {
    let mut body = to_vec(&command).ok()?;
    let mut message = Vec::new();
    for part in [body.len() as i32 + 21, 1, 0, 2013, 0] {
        message.extend(part.to_le_bytes());
    }
    message.push(0);
    message.append(&mut body);
    let answer = async {
        let mut connection = TcpStream::connect(("127.0.0.1", port)).await?;
        connection.write_all(&message).await?;
        let mut header = [0; 21];
        connection.read_exact(&mut header).await?;
        let length = i32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let mut body = vec![0; usize::try_from(length).unwrap_or_default().saturating_sub(header.len())];
        connection.read_exact(&mut body).await?;
        std::io::Result::Ok(body)
    };
    from_slice(&timeout(ANSWERS_WITHIN, answer).await.ok()?.ok()?).ok()
}

/// Waits until the server takes writes. It does once it is the only one of its set.
async fn starts(server: &Server, inside: u16) -> Result<()> {
    let set = doc! { "_id": "everytest", "members": [{ "_id": 0, "host": format!("127.0.0.1:{inside}") }] };
    let mut is_told = false;
    loop {
        server.check()?;
        if !is_told {
            let answer = ask(server.port, doc! { "replSetInitiate": set.clone(), "$db": "admin" }).await;
            // Its first answer may have come too late. Then it says that it has begun already.
            is_told = answer.is_some_and(|answer| answer.get_f64("ok") == Ok(1.0) || answer.get_i32("code") == Ok(ALREADY));
        }
        if is_told {
            let hello = ask(server.port, doc! { "hello": 1, "$db": "admin" }).await;
            if hello.is_some_and(|hello| hello.get_bool("isWritablePrimary") == Ok(true)) {
                return Ok(());
            }
        }
        sleep(STARTS).await;
    }
}

/// Follows all changes on the server, and tells the listeners. Answers nothing if it has no such stream, or the user
/// may not read it.
async fn follow(client: &Client) -> Option<Listeners> {
    let only = [doc! { "$project": { "ns": 1 } }];
    let mut changes = client.watch().pipeline(only).await.ok()?.with_type::<Document>();
    let listeners = Listeners::default();
    let known: Weak<_> = Arc::downgrade(&listeners);
    tokio::spawn(async move {
        while let Some(Ok(change)) = changes.next().await {
            let Some(listeners) = known.upgrade() else { return };
            let name = change.get_document("ns").and_then(|place| place.get_str("db"));
            if let Some(listener) = name.ok().and_then(|name| listeners.lock().unwrap().get(name).cloned()) {
                listener.send_replace(());
            }
        }
        // Whoever listens finds out that nobody will tell any more.
        if let Some(listeners) = known.upgrade() {
            listeners.lock().unwrap().clear();
        }
    });
    Some(listeners)
}

fn program() -> Result<PathBuf> {
    let mut all = path();
    all.extend(folders("/opt/homebrew/opt", "mongodb", "bin"));
    all.extend(folders("/usr/local/opt", "mongodb", "bin"));
    let found = all.iter().map(|folder| folder.join("mongod")).find(|file| file.is_file());
    found.ok_or_else(|| PluginError::invalid("no MongoDB is installed here; server: 'mongo:8' starts one in a container"))
}

impl Host {
    async fn open(wanted: &str) -> Result<Self> {
        let (server, address) = if wanted.contains("://") {
            (None, wanted.to_owned())
        } else {
            let (server, inside) = if wanted == "mongodb" {
                let data = std::env::temp_dir().join(format!("everytest-mongodb-{}", random()));
                let program = program()?;
                let settings = SETTINGS.iter().map(std::path::Path::new);
                let arguments: Vec<_> = [&*program, &*data].into_iter().chain(settings).collect();
                let server = Server::from_script(INSTALLED, &arguments, &[])?;
                let port = server.port;
                (server, port)
            } else {
                (Server::in_container(wanted, &[27017], "/data/db", &[], &[IN_CONTAINER, SETTINGS].concat())?, 27017)
            };
            starts(&server, inside).await?;
            let address = format!("mongodb://127.0.0.1:{}/?directConnection=true", server.port);
            (Some(server), address)
        };
        let name = format!("everytest_{}", random());
        let client = connect(&address, &name).await?;
        let listeners = follow(&client).await;
        let host = Self { server, address, client, name, count: AtomicUsize::new(0), listeners, open: Mutex::default() };
        if host.server.is_none() {
            host.clean().await;
        }
        Ok(host)
    }

    /// Drops what runs that were killed left behind. Only a user who may see all connections knows which those are.
    async fn clean(&self) {
        let open = doc! { "$currentOp": { "allUsers": true, "idleConnections": true } };
        let Ok(mut connections) = self.client.database("admin").aggregate([open]).await else { return };
        let mut alive = BTreeSet::new();
        while let Some(connection) = connections.next().await {
            let Ok(connection) = connection else { return };
            alive.extend(connection.get_str("appName").map(ToOwned::to_owned));
        }
        for name in self.client.list_database_names().await.unwrap_or_default() {
            if run_of(&name).is_some_and(|run| !alive.contains(run)) {
                let _ = self.client.database(&name).drop().await;
            }
        }
    }

    fn space(self: &Arc<Self>) -> Result<Space> {
        let name = format!("{}_{}", self.name, self.count.fetch_add(1, Ordering::Relaxed));
        let address = address_of(&self.address, &name)?;
        self.open.lock().unwrap().insert(name.clone());
        let told = self.listeners.as_ref().map(|listeners| {
            let (tell, told) = watch::channel(());
            listeners.lock().unwrap().insert(name.clone(), tell);
            told
        });
        let database = self.client.database(&name);
        Ok(Space { database, address, changes: Changes::new(told, false), host: Some(Arc::clone(self)) })
    }

    async fn stop(&self) {
        if let Some(server) = &self.server {
            return server.stop().await;
        }
        let open = self.open.lock().unwrap().clone();
        for name in open {
            let _ = timeout(CONNECTS_WITHIN, self.client.database(&name).drop()).await;
        }
    }
}

/// The run that made the database of this name, if one of ours did.
fn run_of(name: &str) -> Option<&str> {
    let (run, count) = name.rsplit_once('_')?;
    let random = run.strip_prefix("everytest_")?;
    let is_ours = random.len() == 16 && random.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    (is_ours && !count.is_empty() && count.bytes().all(|c| c.is_ascii_digit())).then_some(run)
}

impl Servers {
    /// A new database on the server `wanted`.
    pub async fn space(&self, wanted: &str) -> Result<Space> {
        let mut known = self.known.lock().await;
        if let Some(host) = known.get(wanted) {
            let admin = host.client.database("admin");
            if matches!(timeout(ANSWERS_WITHIN, admin.run_command(doc! { "ping": 1 })).await, Ok(Ok(_))) {
                return host.space();
            }
        }
        let host = Arc::new(Host::open(wanted).await?);
        known.insert(wanted.to_owned(), Arc::clone(&host));
        host.space()
    }

    pub async fn shutdown(&self) {
        for host in self.known.lock().await.values() {
            host.stop().await;
        }
    }
}

impl Space {
    /// The database that the test named.
    pub async fn named(address: &str) -> Result<Self> {
        let (_, name, _) = split(address)?;
        if name.is_empty() {
            return Err(PluginError::invalid("the url needs the name of a database, as in mongodb://localhost/shop"));
        }
        let client = connect(address, "everytest").await?;
        Ok(Self { database: client.database(name), address: address.to_owned(), changes: Changes::new(None, false), host: None })
    }

    /// Deletes all documents. The collections keep their rules and indexes.
    pub async fn clear(&self) -> Result<()> {
        for name in self.collections().await? {
            self.database.collection::<Document>(&name).delete_many(doc! {}).await.map_err(|error| told(&error))?;
        }
        Ok(())
    }

    /// The names of all that is not a view or belongs to the server.
    pub async fn collections(&self) -> Result<Vec<String>> {
        let names = self.database.list_collection_names().filter(doc! { "type": "collection" }).await;
        let mut names = names.map_err(|error| told(&error))?;
        names.retain(|name| !name.starts_with("system."));
        names.sort();
        Ok(names)
    }

    pub fn close(&self) {
        let Some(host) = self.host.clone() else { return };
        let database = self.database.clone();
        if let Some(listeners) = &host.listeners {
            listeners.lock().unwrap().remove(database.name());
        }
        tokio::spawn(async move {
            if database.drop().await.is_ok() {
                host.open.lock().unwrap().remove(database.name());
            }
        });
    }
}

/// How long a statement may take.
pub fn limited(limit: Duration) -> Duration {
    limit.max(ANSWERS_WITHIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_has_the_same_address_with_another_database() {
        let of = |address| address_of(address, "mine").unwrap();
        assert_eq!(of("mongodb://localhost"), "mongodb://localhost/mine");
        assert_eq!(of("mongodb://a:1,b:2/shop?replicaSet=x"), "mongodb://a:1,b:2/mine?replicaSet=x");
        assert_eq!(of("mongodb://me:secret@a/"), "mongodb://me:secret@a/mine?authSource=admin");
        assert_eq!(of("mongodb://me:secret@a/shop?w=1"), "mongodb://me:secret@a/mine?w=1&authSource=shop");
        assert_eq!(of("mongodb+srv://me:secret@a/?authSource=b"), "mongodb+srv://me:secret@a/mine?authSource=b");
    }

    #[test]
    fn only_our_databases_are_dropped() {
        assert_eq!(run_of("everytest_0123456789abcdef_12"), Some("everytest_0123456789abcdef"));
        for name in ["everytest_of_somebody", "everytest_0123456789abcdef_", "everytest_0123456789abcdeg_1", "shop"] {
            assert_eq!(run_of(name), None);
        }
    }

    /// Reads one command and answers it, or hangs up.
    #[cfg(unix)]
    async fn answer(listener: &tokio::net::TcpListener, command: &str, answer: Option<Document>) {
        let (mut connection, _) = listener.accept().await.unwrap();
        let mut header = [0; 21];
        connection.read_exact(&mut header).await.unwrap();
        let mut body = vec![0; i32::from_le_bytes([header[0], header[1], header[2], header[3]]) as usize - 21];
        connection.read_exact(&mut body).await.unwrap();
        assert!(from_slice::<Document>(&body).unwrap().contains_key(command));
        if let Some(answer) = answer {
            let body = to_vec(&answer).unwrap();
            header[..4].copy_from_slice(&(body.len() as i32 + 21).to_le_bytes());
            connection.write_all(&[&header[..], &body].concat()).await.unwrap();
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_server_whose_first_answer_is_lost_begins_too() {
        let server = Server::from_script("cat >/dev/null", &[], &[]).unwrap();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", server.port)).await.unwrap();
        let answers = async {
            answer(&listener, "replSetInitiate", None).await;
            answer(&listener, "replSetInitiate", Some(doc! { "ok": 0.0, "code": 23 })).await;
            answer(&listener, "hello", Some(doc! { "ok": 1.0, "isWritablePrimary": true })).await;
        };
        let both = async { tokio::join!(starts(&server, 1), answers) };
        timeout(Duration::from_secs(10), both).await.expect("it waits for ever").0.unwrap();
    }
}
