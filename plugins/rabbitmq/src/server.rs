//! Where a test has its queues: a virtual host of its own, which tells of every message in it.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use amqprs::{
    BasicProperties, FieldValue,
    channel::{BasicConsumeArguments, Channel, QueueBindArguments, QueueDeclareArguments},
    connection::{Connection, OpenConnectionArguments},
    tls::TlsAdaptor,
};
use everytest_plugin_sdk::{PluginError, Result, is_here};
use everytest_service_sdk::{ANSWERS_WITHIN, CONNECTS_WITHIN, Changes, Message, STARTS, Server, random, trusted};
use percent_encoding::percent_decode_str;
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use tokio::{
    sync::{Mutex as AsyncMutex, watch},
    time::{sleep, timeout},
};
use url::Url;

/// The management plugin is in every image, but not on in all of them.
const IN_CONTAINER: &[&str] =
    &["sh", "-c", "echo '[rabbitmq_management].' >/etc/rabbitmq/enabled_plugins; exec docker-entrypoint.sh rabbitmq-server"];
/// For how long a virtual host is not taken for one that a run left behind, as the server tells late who is connected.
const SURELY_ALIVE: Duration = Duration::from_secs(120);

#[derive(Default)]
pub struct Servers {
    known: AsyncMutex<HashMap<String, Arc<Host>>>,
}

struct Host {
    /// None if it ran before.
    server: Option<Server>,
    address: Url,
    management: Management,
    /// What our connections and the names of our virtual hosts begin with.
    name: String,
    /// Tells other runs that this one is alive.
    alive: Connection,
    count: AtomicUsize,
    open: Mutex<BTreeSet<String>>,
    traces: AsyncMutex<()>,
}

/// The API of the management plugin.
struct Management {
    client: Client,
    address: Url,
}

/// The virtual host of a test.
pub struct Space {
    host: Arc<Host>,
    name: String,
    pub address: Url,
    pub changes: Changes,
    seen: Arc<Mutex<Vec<Seen>>>,
    listens: Mutex<Option<(Connection, Channel)>>,
}

/// A message on its way.
#[derive(Clone)]
pub struct Seen {
    /// The queue from which an app got it. None if it was published.
    pub queue: Option<String>,
    pub exchange: String,
    pub key: String,
    pub message: Message,
}

/// Never says the address, which can have a password.
fn read_address(address: &str) -> Result<Url> {
    let url = Url::parse(address).ok().filter(|url| matches!(url.scheme(), "amqp" | "amqps") && url.has_host());
    url.ok_or_else(|| PluginError::invalid("the address of a server begins with amqp://"))
}

fn place(address: &Url) -> String {
    let port = address.port().unwrap_or(if address.scheme() == "amqps" { 5671 } else { 5672 });
    format!("{}:{port}", address.host_str().unwrap_or_default())
}

/// A user or a password as it is, not as it is written in an address.
fn plain(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into()
}

fn user_of(address: &Url) -> (String, String) {
    match address.username() {
        "" => ("guest".into(), "guest".into()),
        user => (plain(user), plain(address.password().unwrap_or_default())),
    }
}

async fn connect(address: &Url, space: &str, name: &str) -> Result<Connection> {
    let place = place(address);
    let failed = |reason: String| PluginError::invalid(format!("no connection to {place}: {reason}"));
    let (user, password) = user_of(address);
    let (host, port) = place.rsplit_once(':').unwrap_or_default();
    let mut arguments = OpenConnectionArguments::new(host, port.parse().unwrap_or_default(), &user, &password);
    arguments.virtual_host(space).connection_name(name);
    if address.scheme() == "amqps" {
        let tls = trusted().and_then(|trusted| TlsAdaptor::without_client_auth(trusted.as_deref(), host.to_owned()));
        let tls = tls.map_err(|error| failed(error.to_string()))?;
        arguments.tls_adaptor(tls);
    }
    let opened = timeout(CONNECTS_WITHIN, Connection::open(&arguments)).await;
    opened.map_err(|_| failed("no answer".into()))?.map_err(|error| failed(error.to_string()))
}

impl Management {
    /// Asks at `path`, whose parts can have any character. Answers nothing if there is no such thing.
    async fn ask(&self, method: Method, path: &[&str], body: Option<Value>) -> Result<Option<Value>> {
        let mut address = self.address.clone();
        address
            .path_segments_mut()
            .map_err(|()| PluginError::invalid("management needs an address with http://"))?
            .pop_if_empty()
            .push("api")
            .extend(path);
        let (user, password) = user_of(&address);
        let _ = (address.set_username(""), address.set_password(None));
        let place = format!("{}:{}", address.host_str().unwrap_or_default(), address.port_or_known_default().unwrap_or_default());
        let mut request = self.client.request(method, address).basic_auth(user, Some(password));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let failed = |error: reqwest::Error| {
            let reason = if error.is_timeout() { "no answer" } else { "it does not run there" };
            PluginError::invalid(format!("no connection to the management plugin at {place}: {reason}"))
        };
        let answer = request.send().await.map_err(failed)?;
        let status = answer.status();
        let body: Value = serde_json::from_slice(&answer.bytes().await.map_err(failed)?).unwrap_or_default();
        match status {
            status if status.is_success() => Ok(Some(body)),
            StatusCode::NOT_FOUND => Ok(None),
            StatusCode::UNAUTHORIZED => Err(PluginError::invalid(format!("the management plugin at {place} refused the user"))),
            status => {
                let reason = body.get("reason").and_then(Value::as_str).map_or_else(|| status.to_string(), ToOwned::to_owned);
                Err(PluginError::invalid(reason))
            }
        }
    }

    async fn drop(&self, space: &str) -> Result<()> {
        self.ask(Method::DELETE, &["vhosts", space], None).await.map(|_| ())
    }

    /// Deletes what runs that were killed left behind.
    async fn clean(&self) -> Result<()> {
        let spaces = self.ask(Method::GET, &["vhosts"], None).await?.unwrap_or_default();
        let connections = self.ask(Method::GET, &["connections"], None).await?.unwrap_or_default();
        let alive: BTreeSet<_> = connections
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|connection| connection["user_provided_name"].as_str())
            .collect();
        for space in spaces.as_array().into_iter().flatten() {
            let Some(name) = space["name"].as_str() else { continue };
            let made = space["description"].as_str().and_then(|made| made.parse().ok()).map(Duration::from_secs);
            let is_old = made.is_some_and(|made| now().saturating_sub(made) > SURELY_ALIVE);
            if is_old && run_of(name).is_some_and(|run| !alive.contains(run)) {
                self.drop(name).await?;
            }
        }
        Ok(())
    }
}

fn now() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

/// The run that made the virtual host of this name, if one of ours did.
fn run_of(name: &str) -> Option<&str> {
    let (run, count) = name.rsplit_once('_')?;
    let random = run.strip_prefix("everytest_")?;
    let is_ours = random.len() == 16 && random.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    (is_ours && !count.is_empty() && count.bytes().all(|c| c.is_ascii_digit())).then_some(run)
}

impl Host {
    async fn open(wanted: &str, management: Option<&str>) -> Result<Self> {
        let client = |address: &Url| {
            let client = Client::builder().timeout(CONNECTS_WITHIN);
            let client = if address.host_str().is_some_and(is_here) { client.no_proxy() } else { client };
            client.build().map_err(PluginError::internal)
        };
        let name = format!("everytest_{}", random());
        if wanted.contains("://") {
            let address = read_address(wanted)?;
            let management = match management {
                Some(management) => {
                    Url::parse(management).map_err(|_| PluginError::invalid("management needs an address with http://"))?
                }
                None => {
                    let scheme = if address.scheme() == "amqps" { "https" } else { "http" };
                    let host = address.host_str().unwrap_or_default();
                    Url::parse(&format!("{scheme}://{host}:{}", if scheme == "https" { 15671 } else { 15672 }))
                        .map_err(PluginError::internal)?
                }
            };
            let management = Management { client: client(&management)?, address: with_user(management, &address) };
            management.clean().await?;
            let space = plain(address.path().trim_start_matches('/'));
            let alive = connect(&address, if space.is_empty() { "/" } else { &space }, &name).await?;
            return Ok(Self::new(None, address, management, name, alive));
        }
        let password = random() + &random();
        let environment = [("RABBITMQ_DEFAULT_USER", "everytest"), ("RABBITMQ_DEFAULT_PASS", &*password)];
        let server = Server::in_container(wanted, &[5672, 15672], "/var/lib/rabbitmq", &environment, IN_CONTAINER)?;
        let address = read_address(&format!("amqp://everytest:{password}@127.0.0.1:{}", server.port))?;
        let management = Url::parse(&format!("http://127.0.0.1:{}", server.ports[1])).map_err(PluginError::internal)?;
        let management = Management { client: client(&management)?, address: with_user(management, &address) };
        let alive = loop {
            server.check()?;
            let answers = timeout(ANSWERS_WITHIN, management.ask(Method::GET, &["overview"], None)).await;
            if matches!(answers, Ok(Ok(Some(_))))
                && let Ok(alive) = connect(&address, "/", &name).await
            {
                break alive;
            }
            sleep(STARTS).await;
        };
        Ok(Self::new(Some(server), address, management, name, alive))
    }

    fn new(server: Option<Server>, address: Url, management: Management, name: String, alive: Connection) -> Self {
        Self {
            server,
            address,
            management,
            name,
            alive,
            count: AtomicUsize::new(0),
            open: Mutex::default(),
            traces: AsyncMutex::default(),
        }
    }

    async fn space(self: &Arc<Self>) -> Result<Space> {
        let name = format!("{}_{}", self.name, self.count.fetch_add(1, Ordering::Relaxed));
        self.open.lock().unwrap().insert(name.clone());
        let mut about = json!({ "description": now().as_secs().to_string() });
        self.management.ask(Method::PUT, &["vhosts", &name], Some(about.clone())).await?;
        about["tracing"] = true.into();
        self.trace(&name, &about).await?;
        let (user, _) = user_of(&self.address);
        let all = json!({ "configure": ".*", "write": ".*", "read": ".*" });
        self.management.ask(Method::PUT, &["permissions", &name, &user], Some(all)).await?;
        let mut address = self.address.clone();
        address.set_path(&name);
        let (tell, told) = watch::channel(());
        let seen = Arc::default();
        let listens = listen(&address, &name, Arc::clone(&seen), tell).await?;
        let changes = Changes::new(Some(told), false);
        Ok(Space { host: Arc::clone(self), name, address, changes, seen, listens: Mutex::new(Some(listens)) })
    }

    /// Has the server send copies of the messages in a virtual host. RabbitMQ forgets one of two asked for at once,
    /// and another run may ask too.
    async fn trace(&self, name: &str, about: &Value) -> Result<()> {
        let _one = self.traces.lock().await;
        loop {
            self.management.ask(Method::PUT, &["vhosts", name], Some(about.clone())).await?;
            let host = self.management.ask(Method::GET, &["vhosts", name], None).await?;
            if host.is_some_and(|host| host["tracing"] == true) {
                return Ok(());
            }
        }
    }

    async fn stop(&self) {
        if let Some(server) = &self.server {
            return server.stop().await;
        }
        let open = self.open.lock().unwrap().clone();
        for name in open {
            let _ = self.management.drop(&name).await;
        }
    }
}

fn with_user(mut management: Url, address: &Url) -> Url {
    if management.username().is_empty() {
        let _ = management.set_username(address.username());
        let _ = management.set_password(address.password());
    }
    management
}

/// Has the server send a copy of every message that is published or delivered in a virtual host.
async fn listen(
    address: &Url,
    space: &str,
    seen: Arc<Mutex<Vec<Seen>>>,
    tell: watch::Sender<()>,
) -> Result<(Connection, Channel)> {
    let failed = |error: amqprs::error::Error| PluginError::invalid(error.to_string());
    let connection = connect(address, space, space).await?;
    let channel = connection.open_channel(None).await.map_err(failed)?;
    let mut queue = QueueDeclareArguments::new("");
    queue.exclusive(true).auto_delete(true);
    let (queue, ..) = channel.queue_declare(queue).await.map_err(failed)?.unwrap_or_default();
    channel.queue_bind(QueueBindArguments::new(&queue, "amq.rabbitmq.trace", "#")).await.map_err(failed)?;
    let mut consumer = BasicConsumeArguments::new(&queue, "everytest");
    consumer.manual_ack(false);
    let (_, mut messages) = channel.basic_consume_rx(consumer).await.map_err(failed)?;
    tokio::spawn(async move {
        while let Some(message) = messages.recv().await {
            let (Some(deliver), Some(about)) = (message.deliver, message.basic_properties) else { continue };
            let (kind, name) = deliver.routing_key().split_once('.').unwrap_or_default();
            let key = key_of(&about);
            let exchange = if kind == "publish" { name.to_owned() } else { String::new() };
            let to = if exchange.is_empty() { key.clone() } else { format!("{exchange} {key}") };
            let message = Message::new(to, &message.content.unwrap_or_default());
            let queue = (kind == "deliver").then(|| name.to_owned());
            seen.lock().unwrap().push(Seen { queue, exchange, key, message });
            tell.send_replace(());
        }
    });
    Ok((connection, channel))
}

/// The first routing key of a message.
fn key_of(about: &BasicProperties) -> String {
    let name = "routing_keys".try_into().unwrap_or_default();
    let Some(FieldValue::A(keys)) = about.headers().and_then(|headers| headers.get(&name)) else { return String::new() };
    match Vec::from(keys.clone()).into_iter().next() {
        Some(FieldValue::S(key)) => key.into(),
        _ => String::new(),
    }
}

impl Servers {
    /// A new virtual host on the server `wanted`.
    pub async fn space(&self, wanted: &str, management: Option<&str>) -> Result<Space> {
        let mut known = self.known.lock().await;
        let host = match known.get(wanted).filter(|host| host.alive.is_open()) {
            Some(host) => Arc::clone(host),
            None => {
                let host = Arc::new(Host::open(wanted, management).await?);
                known.insert(wanted.to_owned(), Arc::clone(&host));
                host
            }
        };
        drop(known);
        host.space().await
    }

    pub async fn shutdown(&self) {
        for host in self.known.lock().await.values() {
            host.stop().await;
        }
    }
}

impl Space {
    pub fn management(&self) -> &str {
        self.host.management.address.as_str()
    }

    pub async fn declare(&self, queue: &str) -> Result<()> {
        let about = json!({ "durable": true });
        self.host.management.ask(Method::PUT, &["queues", &self.name, queue], Some(about)).await.map(|_| ())
    }

    pub async fn publish(&self, exchange: &str, key: &str, body: &Value) -> Result<()> {
        let kind = if body.is_string() { "text/plain" } else { "application/json" };
        let message = json!({
            "properties": { "content_type": kind, "delivery_mode": 2 },
            "routing_key": key,
            "payload": body.as_str().map_or_else(|| body.to_string(), ToOwned::to_owned),
            "payload_encoding": "string",
        });
        let name = if exchange.is_empty() { "amq.default" } else { exchange };
        let answer = self.host.management.ask(Method::POST, &["exchanges", &self.name, name, "publish"], Some(message)).await?;
        let answer = answer.ok_or_else(|| PluginError::invalid(format!("there is no exchange {exchange:?}")))?;
        if answer["routed"] == true {
            return Ok(());
        }
        Err(PluginError::invalid(if exchange.is_empty() {
            format!("there is no queue {key:?}; declare() makes one")
        } else {
            format!("no queue takes a message with the key {key:?} from {exchange:?}")
        }))
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    pub fn close(&self) {
        let listens = self.listens.lock().unwrap().take();
        let (host, name) = (Arc::clone(&self.host), self.name.clone());
        tokio::spawn(async move {
            drop(listens);
            if host.management.drop(&name).await.is_ok() {
                host.open.lock().unwrap().remove(&name);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_is_read_as_it_is() {
        let address = read_address("amqp://a%2Fb:c=+d%40@localhost/").unwrap();
        assert_eq!(user_of(&address), ("a/b".into(), "c=+d@".into()));
        assert_eq!(place(&address), "localhost:5672");
    }

    #[test]
    fn only_our_virtual_hosts_are_deleted() {
        assert_eq!(run_of("everytest_0123456789abcdef_12"), Some("everytest_0123456789abcdef"));
        for name in ["/", "everytest_of_somebody", "everytest_0123456789abcdef_"] {
            assert_eq!(run_of(name), None);
        }
    }
}
