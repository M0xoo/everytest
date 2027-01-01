//! Where a test has its keys: a numbered database that nobody else uses.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_service_sdk::{CONNECTS_WITHIN, Changes, STARTS, Server, folders, path, random};
use redis::{
    AsyncConnectionConfig, Client, ErrorKind, IntoConnectionInfo, ProtocolVersion, PushInfo, PushKind, RedisError,
    aio::MultiplexedConnection, cmd, pipe,
};
use tokio::{
    sync::{Mutex as AsyncMutex, mpsc, watch},
    time::{Instant, sleep, timeout},
};
use url::Url;

/// The name of our connections, by which other runs see that a database is taken.
const NAME: &str = "everytest";
/// How many databases a server gets that is started.
const DATABASES: u32 = 4096;
/// How many a server has that does not say.
const USUALLY: u32 = 16;
/// How long to wait for a database that another test has.
const FREE_WITHIN: Duration = Duration::from_secs(30);

/// Gets a port, the server and a folder that is removed at the end.
const INSTALLED: &str = r#"
port=$1 server=$2 data=$3
shift 3
exec 3<&0
umask 077
mkdir "$data" || exit
printf 'requirepass %s\n' "$PASSWORD" >"$data/config"
"$server" "$data/config" --port "$port" --bind 127.0.0.1 --dir "$data" "$@" </dev/null >&2 &
process=$!
# Only the server prints from here on, so its end is seen.
exec 2>/dev/null
cat <&3 >/dev/null
kill -TERM $process
wait $process
rm -rf "$data"
"#;

#[derive(Default)]
pub struct Servers {
    known: AsyncMutex<HashMap<String, Arc<Host>>>,
}

struct Host {
    /// None if it ran before.
    server: Option<Server>,
    address: Url,
    /// Whether it tells of changes.
    tells: bool,
    connection: MultiplexedConnection,
    databases: Mutex<Databases>,
}

/// The numbers of the databases of a server.
struct Databases {
    free: VecDeque<u32>,
    taken: BTreeSet<u32>,
}

/// The database of a test.
pub struct Space {
    pub connection: MultiplexedConnection,
    pub changes: Changes,
    pub address: Url,
    /// Where its number came from, unless the test named it.
    claimed: Option<(Arc<Host>, u32)>,
}

pub fn told(error: &RedisError) -> PluginError {
    let message = match (error.code(), error.detail()) {
        (Some(code), Some(detail)) => format!("{code} {detail}"),
        _ => error.to_string(),
    };
    PluginError::invalid(message)
}

/// Never says the address, which can have a password.
fn read_address(address: &str) -> Result<Url> {
    let url = Url::parse(address).ok().filter(|url| matches!(url.scheme(), "redis" | "rediss" | "valkey" | "valkeys"));
    url.ok_or_else(|| PluginError::invalid("the address of a server begins with redis://"))
}

/// Connects, and has `told` hear what the server sends of its own accord.
async fn connect(address: &Url, told: Option<mpsc::UnboundedSender<PushInfo>>) -> redis::RedisResult<MultiplexedConnection> {
    let information = address.as_str().into_connection_info()?;
    let number = information.redis_settings().db();
    let settings = information.redis_settings().clone().set_protocol(ProtocolVersion::RESP3).set_db(0);
    let client = Client::open(information.set_redis_settings(settings))?;
    let mut config = AsyncConnectionConfig::new().set_connection_timeout(Some(CONNECTS_WITHIN)).set_response_timeout(None);
    if let Some(told) = told {
        config = config.set_push_sender(told);
    }
    let mut connection = client.get_multiplexed_async_connection_with_config(&config).await?;
    cmd("CLIENT").arg("SETNAME").arg(NAME).exec_async(&mut connection).await?;
    // Without a name it would be taken for an app there, and be closed by a run that empties the database.
    if number != 0 {
        cmd("SELECT").arg(number).exec_async(&mut connection).await?;
    }
    Ok(connection)
}

/// Says where, but without the user and the password.
fn unreachable(address: &Url, error: &RedisError) -> PluginError {
    let (host, port) = (address.host_str().unwrap_or("localhost"), address.port().unwrap_or(6379));
    PluginError::invalid(format!("no connection to {host}:{port}: {}", told(error).message))
}

/// The value of a setting. None if the user may not ask for it, as on some servers in a cloud.
async fn setting(connection: &mut MultiplexedConnection, name: &str) -> Option<String> {
    let answer: HashMap<String, String> = cmd("CONFIG").arg("GET").arg(name).query_async(connection).await.ok()?;
    answer.into_values().next()
}

impl Servers {
    /// An empty database on the server `wanted`.
    pub async fn space(&self, wanted: &str) -> Result<Space> {
        let mut known = self.known.lock().await;
        let mut host = known.get(wanted).cloned();
        if let Some(old) = &host
            && cmd("PING").exec_async(&mut old.connection.clone()).await.is_err()
        {
            host = None;
        }
        let host = match host {
            Some(host) => host,
            None => {
                let host = Arc::new(Host::open(wanted).await?);
                known.insert(wanted.to_owned(), Arc::clone(&host));
                host
            }
        };
        drop(known);
        host.space().await
    }

    pub fn release(&self, space: &Space) {
        if let Some((host, number)) = &space.claimed {
            let (host, number, connection) = (Arc::clone(host), *number, space.connection.clone());
            tokio::spawn(async move { host.release(number, connection).await });
        }
    }

    pub async fn shutdown(&self) {
        for host in self.known.lock().await.values() {
            host.stop().await;
        }
    }
}

impl Host {
    async fn open(wanted: &str) -> Result<Self> {
        let password = random() + &random();
        let count = DATABASES.to_string();
        let settings = ["--databases", &count, "--save", "", "--appendonly", "no", "--notify-keyspace-events", "KEA"];
        let server = if wanted.contains("://") {
            None
        } else if matches!(wanted, "redis" | "valkey") {
            let data = std::env::temp_dir().join(format!("everytest-redis-{}", random()));
            let program = program(wanted)?;
            let arguments: Vec<_> = [&*program, &*data].into_iter().chain(settings.map(std::path::Path::new)).collect();
            Some(Server::from_script(INSTALLED, &arguments, &[("PASSWORD", &password)])?)
        } else {
            // The image takes no password but as an argument, so one is set once it runs.
            let name = if wanted.contains("valkey") { "valkey-server" } else { "redis-server" };
            let command: Vec<_> = [name].into_iter().chain(settings).chain(["--protected-mode", "no"]).collect();
            Some(Server::in_container(wanted, &[6379], "/data", &[], &command)?)
        };
        let is_container = server.is_some() && !matches!(wanted, "redis" | "valkey");
        let mut address = match &server {
            Some(server) if is_container => read_address(&format!("redis://127.0.0.1:{}", server.port))?,
            Some(server) => read_address(&format!("redis://default:{password}@127.0.0.1:{}", server.port))?,
            None => read_address(wanted)?,
        };
        address.set_path("");
        let mut connection = loop {
            match connect(&address, None).await {
                Ok(connection) => break connection,
                Err(error) => {
                    let is_starting =
                        error.is_io_error() || error.kind() == ErrorKind::Server(redis::ServerErrorKind::BusyLoading);
                    let Some(server) = server.as_ref().filter(|_| is_starting) else {
                        return Err(unreachable(&address, &error));
                    };
                    server.check()?;
                    sleep(STARTS).await;
                }
            }
        };
        if is_container {
            let mut set = cmd("CONFIG");
            set.arg("SET").arg("requirepass").arg(&password).exec_async(&mut connection).await.map_err(|error| told(&error))?;
            // Some clients take no name for an empty one.
            let _ = address.set_username("default");
            let _ = address.set_password(Some(&password));
        }
        let events = setting(&mut connection, "notify-keyspace-events").await.unwrap_or_default();
        let count = setting(&mut connection, "databases").await.and_then(|count| count.parse().ok()).unwrap_or(USUALLY);
        // Never the first one: every connection begins there, and a test that ends closes those in its own. On a server that
        // others share, the last ones are the least likely to be in use.
        let free = if server.is_some() { (1..count).collect() } else { (1..count).rev().collect() };
        Ok(Self {
            server,
            address,
            tells: events.contains('K') && events.contains('A'),
            connection,
            databases: Mutex::new(Databases { free, taken: BTreeSet::new() }),
        })
    }

    async fn space(self: &Arc<Self>) -> Result<Space> {
        let end = Instant::now() + FREE_WITHIN;
        loop {
            let mut is_shared = false;
            let count = self.databases.lock().unwrap().free.len();
            for _ in 0..count {
                let Some(number) = self.next() else { break };
                match self.claim(number).await {
                    Ok(Ok(space)) => return Ok(space),
                    Ok(Err(is_ours)) => is_shared |= is_ours,
                    Err(error) => {
                        self.give_back(number);
                        return Err(error);
                    }
                }
                self.give_back(number);
            }
            is_shared |= !self.databases.lock().unwrap().taken.is_empty();
            if !is_shared || Instant::now() >= end {
                return Err(PluginError::invalid("the server has no empty database left that nobody uses"));
            }
            sleep(STARTS).await;
        }
    }

    fn next(&self) -> Option<u32> {
        let mut databases = self.databases.lock().unwrap();
        let number = databases.free.pop_front()?;
        databases.taken.insert(number);
        Some(number)
    }

    fn give_back(&self, number: u32) {
        let mut databases = self.databases.lock().unwrap();
        databases.taken.remove(&number);
        databases.free.push_back(number);
    }

    /// Takes a database if it is empty and nobody is connected to it, or else says whether another run has it.
    async fn claim(self: &Arc<Self>, number: u32) -> Result<std::result::Result<Space, bool>> {
        let mut address = self.address.clone();
        address.set_path(&number.to_string());
        let (tell, told_of) = watch::channel(());
        let (sender, mut pushed) = mpsc::unbounded_channel::<PushInfo>();
        let mut outside = address.clone();
        outside.set_path(if self.server.is_some() { address.path() } else { "0" });
        let connected = connect(&outside, self.tells.then_some(sender)).await;
        let mut connection = connected.map_err(|error| unreachable(&address, &error))?;
        if self.server.is_none() {
            // Goes in and looks around in one step, so that of two that come at once the second one sees the first.
            let mut enter = pipe();
            enter.atomic().cmd("SELECT").arg(number).ignore().cmd("CLIENT").arg("ID").cmd("CLIENT").arg("LIST").cmd("DBSIZE");
            let entered = enter.query_async(&mut connection).await;
            let (mine, clients, count): (u64, String, u64) = entered.map_err(|error| told(&error))?;
            let others = clients.lines().map(Other::read);
            let others: Vec<_> = others.filter(|other| other.database == Some(number) && other.id != Some(mine)).collect();
            if !others.is_empty() {
                return Ok(Err(others.iter().all(|other| other.is_ours)));
            }
            if count > 0 {
                return Ok(Err(false));
            }
        }
        let mut changes = None;
        if self.tells && connection.psubscribe(format!("__keyspace@{number}__:*")).await.is_ok() {
            changes = Some(told_of);
            tokio::spawn(async move {
                while let Some(message) = pushed.recv().await {
                    if message.kind == PushKind::PMessage {
                        tell.send_replace(());
                    }
                }
            });
        }
        Ok(Ok(Space { connection, changes: Changes::new(changes, false), address, claimed: Some((Arc::clone(self), number)) }))
    }

    /// Empties a database, and lets another test have it.
    async fn release(&self, number: u32, connection: MultiplexedConnection) {
        self.empty(number, connection).await;
        self.give_back(number);
    }

    async fn empty(&self, number: u32, mut connection: MultiplexedConnection) {
        // An app that goes on would write into the database of another test.
        let clients: String = cmd("CLIENT").arg("LIST").query_async(&mut connection).await.unwrap_or_default();
        let others = clients.lines().map(Other::read).filter(|other| other.database == Some(number) && !other.is_ours);
        for id in others.filter_map(|other| other.id) {
            let _ = cmd("CLIENT").arg("KILL").arg("ID").arg(id).exec_async(&mut connection).await;
        }
        let _ = cmd("FLUSHDB").exec_async(&mut connection).await;
    }

    async fn stop(&self) {
        if let Some(server) = &self.server {
            return server.stop().await;
        }
        let taken = self.databases.lock().unwrap().taken.clone();
        for number in taken {
            let mut address = self.address.clone();
            address.set_path(&number.to_string());
            // It can have been given back since then, and be that of another run.
            if let Ok(Ok(connection)) = timeout(CONNECTS_WITHIN, connect(&address, None)).await
                && self.databases.lock().unwrap().taken.contains(&number)
            {
                self.empty(number, connection).await;
            }
        }
    }
}

/// A line of `CLIENT LIST`.
struct Other {
    id: Option<u64>,
    database: Option<u32>,
    is_ours: bool,
}

impl Other {
    fn read(line: &str) -> Self {
        let field = |name: &str| line.split(' ').find_map(|part| part.strip_prefix(name)?.strip_prefix('='));
        Self {
            id: field("id").and_then(|id| id.parse().ok()),
            database: field("db").and_then(|number| number.parse().ok()),
            is_ours: field("name") == Some(NAME),
        }
    }
}

fn program(name: &str) -> Result<PathBuf> {
    let mut all = path();
    all.extend(folders("/opt/homebrew/opt", name, "bin"));
    all.extend(folders("/usr/local/opt", name, "bin"));
    let found = all.iter().map(|folder| folder.join(format!("{name}-server"))).find(|file| file.is_file());
    found.ok_or_else(|| {
        let image = if name == "valkey" { "valkey/valkey:9" } else { "redis:8" };
        PluginError::invalid(format!("no {name} is installed here; server: '{image}' starts one in a container"))
    })
}

impl Space {
    /// The database that the test named.
    pub async fn named(address: &str) -> Result<Self> {
        let address = read_address(address)?;
        let connection = connect(&address, None).await.map_err(|error| unreachable(&address, &error))?;
        Ok(Self { connection, changes: Changes::new(None, false), address, claimed: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_is_ours_by_its_whole_name() {
        let ours = Other::read("id=12 addr=127.0.0.1:1 laddr=127.0.0.1:2 fd=8 name=everytest age=0 idle=0 flags=N db=3 sub=0");
        assert_eq!((ours.id, ours.database, ours.is_ours), (Some(12), Some(3), true));
        let other = Other::read("id=13 addr=127.0.0.1:1 fd=8 name=everytest-app db=0");
        assert_eq!((other.database, other.is_ours), (Some(0), false));
    }
}
