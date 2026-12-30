//! Where a test has its topics: a broker that no other test uses at the same time.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_service_sdk::{ANSWERS_WITHIN, CONNECTS_WITHIN, Message, PAUSE, STARTS, Server};
use kafka_protocol::{ResponseError, records::Record};
use serde_json::Value;
use tokio::{
    sync::{Mutex as AsyncMutex, OwnedMutexGuard},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};

use crate::client::{Client, Failure};

/// The broker is killed at the end, as nobody needs its data any more.
const IN_CONTAINER: &[&str] = &["/bin/sh", "-c", r#"/etc/kafka/docker/run >&2 & trap "kill -KILL $!; exit" INT TERM; wait $!"#];

const ENVIRONMENT: &[(&str, &str)] = &[
    ("KAFKA_NODE_ID", "1"),
    ("KAFKA_PROCESS_ROLES", "broker,controller"),
    ("KAFKA_LISTENERS", "PLAINTEXT://:9092,CONTROLLER://:9093"),
    ("KAFKA_ADVERTISED_LISTENERS", "PLAINTEXT://127.0.0.1:{port}"),
    ("KAFKA_CONTROLLER_LISTENER_NAMES", "CONTROLLER"),
    ("KAFKA_LISTENER_SECURITY_PROTOCOL_MAP", "CONTROLLER:PLAINTEXT,PLAINTEXT:PLAINTEXT"),
    ("KAFKA_CONTROLLER_QUORUM_VOTERS", "1@localhost:9093"),
    ("KAFKA_OFFSETS_TOPIC_REPLICATION_FACTOR", "1"),
    ("KAFKA_OFFSETS_TOPIC_NUM_PARTITIONS", "1"),
    ("KAFKA_TRANSACTION_STATE_LOG_REPLICATION_FACTOR", "1"),
    ("KAFKA_TRANSACTION_STATE_LOG_MIN_ISR", "1"),
    ("KAFKA_GROUP_INITIAL_REBALANCE_DELAY_MS", "0"),
    ("KAFKA_LOG_DIRS", "/everytest/logs"),
    ("KAFKA_HEAP_OPTS", "-Xmx512m"),
];

/// How long one question for new messages stays open.
const LISTENS: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Brokers {
    /// Those that were started and that nobody uses now, by their images.
    free: Mutex<HashMap<String, Vec<Broker>>>,
    /// All of them, to end them.
    servers: Mutex<Vec<Arc<Server>>>,
    /// Those that the config names, which one test uses at a time.
    named: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
}

struct Broker {
    server: Arc<Server>,
    client: Arc<Client>,
}

/// The broker of a test.
pub struct Space {
    pub address: String,
    client: Arc<Client>,
    topics: AsyncMutex<HashMap<String, Topic>>,
    /// Where the topics of a named broker ended when the test began.
    began: HashMap<String, BTreeMap<i32, i64>>,
    from: Mutex<Option<From>>,
}

/// Where the broker goes after the test.
enum From {
    Image(String, Broker),
    Named { _held: OwnedMutexGuard<()> },
}

/// What was read from a topic so far.
struct Topic {
    partitions: Vec<Partition>,
    seen: Vec<Seen>,
}

struct Partition {
    number: i32,
    leader: String,
    next: i64,
}

#[derive(Clone)]
pub struct Seen {
    pub key: Option<String>,
    pub message: Message,
}

impl Broker {
    async fn start(image: &str) -> Result<Self> {
        let server = Arc::new(Server::in_container(image, &[9092], "/everytest", ENVIRONMENT, IN_CONTAINER)?);
        let address = address_of(&server);
        let client = Client::new(&address);
        while !matches!(timeout(ANSWERS_WITHIN, client.topics()).await, Ok(Ok(_))) {
            server.check()?;
            sleep(STARTS).await;
        }
        Ok(Self { server, client: Arc::new(client) })
    }

    /// Deletes all topics. With them go the places up to which groups have read them.
    async fn clear(&self) -> Result<()> {
        let topics = self.client.topics().await?;
        if topics.is_empty() {
            return Ok(());
        }
        self.client.delete(topics.keys()).await?;
        // The broker hears from its controller a little later that they are gone.
        let end = Instant::now() + CONNECTS_WITHIN;
        while !self.client.topics().await?.is_empty() {
            if Instant::now() > end {
                return Err(PluginError::timeout("The topics of the test are still there."));
            }
            sleep(PAUSE).await;
        }
        Ok(())
    }
}

fn address_of(server: &Server) -> String {
    format!("127.0.0.1:{}", server.port)
}

impl Brokers {
    /// A broker without topics, of its own for as long as the test runs.
    pub async fn space(&self, image: &str) -> Result<Space> {
        let free = self.free.lock().unwrap().get_mut(image).and_then(Vec::pop);
        let broker = match free {
            Some(broker) if broker.server.check().is_ok() => broker,
            _ => {
                let broker = Broker::start(image).await?;
                self.servers.lock().unwrap().push(Arc::clone(&broker.server));
                broker
            }
        };
        Ok(Space {
            address: address_of(&broker.server),
            client: Arc::clone(&broker.client),
            topics: AsyncMutex::default(),
            began: HashMap::new(),
            from: Mutex::new(Some(From::Image(image.to_owned(), broker))),
        })
    }

    /// The broker that the config names. Of its topics, only what comes from now on is seen.
    pub async fn named(&self, address: &str) -> Result<Space> {
        let lock = Arc::clone(self.named.lock().unwrap().entry(address.to_owned()).or_default());
        let held = lock.lock_owned().await;
        let client = Arc::new(Client::new(address));
        let topics = client.topics().await.map_err(|failure| {
            PluginError::invalid(format!("no connection to {address}: {}", PluginError::from(failure).message))
        })?;
        let mut began = HashMap::new();
        for (topic, partitions) in topics {
            let mut ends = BTreeMap::new();
            for partition in partitions.into_keys() {
                ends.insert(partition, client.end(&topic, partition).await?);
            }
            began.insert(topic, ends);
        }
        let from = Mutex::new(Some(From::Named { _held: held }));
        Ok(Space { address: address.to_owned(), client, topics: AsyncMutex::default(), began, from })
    }

    pub async fn close(&self, space: &Space) -> Result<()> {
        space.topics.lock().await.clear();
        let from = space.from.lock().unwrap().take();
        if let Some(From::Image(image, broker)) = from {
            if let Err(error) = broker.clear().await {
                broker.server.stop().await;
                return Err(error);
            }
            self.free.lock().unwrap().entry(image).or_default().push(broker);
        }
        Ok(())
    }

    pub async fn shutdown(&self) {
        let servers = std::mem::take(&mut *self.servers.lock().unwrap());
        let mut ends = JoinSet::new();
        for server in servers {
            ends.spawn(async move { server.stop().await });
        }
        ends.join_all().await;
    }
}

impl Space {
    pub async fn create(&self, topic: &str, partitions: i32) -> Result<()> {
        Ok(self.client.create(topic, partitions).await?)
    }

    /// Sends a message, to a new topic if there is none by this name.
    pub async fn send(&self, topic: &str, partition: i32, key: Option<&str>, value: &Value) -> Result<()> {
        match self.client.topics().await?.get(topic) {
            Some(partitions) if !partitions.contains_key(&partition) => {
                return Err(PluginError::invalid(format!("topic {topic:?} has no partition {partition}")));
            }
            Some(_) => {}
            None => match self.client.create(topic, 1).await {
                // The app was faster.
                Ok(()) | Err(Failure { code: Some(ResponseError::TopicAlreadyExists), .. }) => {}
                Err(failure) => return Err(failure.into()),
            },
        }
        let text = value.as_str().map_or_else(|| value.to_string(), ToOwned::to_owned);
        Ok(self.client.send(topic, partition, key, text).await?)
    }

    /// All messages of a topic that there are now.
    pub async fn read(&self, name: &str) -> Result<Vec<Seen>> {
        let mut topics = self.topics.lock().await;
        if !topics.contains_key(name) {
            let Some(known) = self.client.topics().await?.remove(name) else { return Ok(Vec::new()) };
            let mut partitions = Vec::new();
            for number in known.into_keys() {
                let leader = self.client.leader(name, number).await?;
                let next = self.began.get(name).and_then(|ends| ends.get(&number)).copied().unwrap_or_default();
                partitions.push(Partition { number, leader, next });
            }
            topics.insert(name.to_owned(), Topic { partitions, seen: Vec::new() });
        }
        let Some(Topic { partitions, seen }) = topics.get_mut(name) else { return Ok(Vec::new()) };
        for Partition { number, leader, next } in partitions {
            let end = self.client.end(name, *number).await?;
            while *next < end {
                let records = self.client.fetch(leader, name, *number, *next, Duration::ZERO).await?;
                *next = records.last().map_or(*next, |last| last.offset) + 1;
                // The end of a transaction has a place too, but is no message.
                seen.extend(records.into_iter().filter(|record| !record.control).map(|record| read(name, &record)));
            }
        }
        Ok(seen.clone())
    }

    /// Waits until the topic has more than was read, or until it is time to look anyway.
    pub async fn wait(&self, name: &str, end: Instant) {
        let left = end.saturating_duration_since(Instant::now());
        let mut asks = JoinSet::new();
        if let Some(topic) = self.topics.lock().await.get(name) {
            for Partition { number, leader, next } in &topic.partitions {
                let (client, leader, name) = (Arc::clone(&self.client), leader.clone(), name.to_owned());
                let (number, next, limit) = (*number, *next, left.min(LISTENS));
                asks.spawn(async move { client.fetch(&leader, &name, number, next, limit).await.is_ok() });
            }
        }
        // There is no such topic yet, or it is gone.
        if !matches!(timeout(left, asks.join_next()).await, Ok(Some(Ok(true)))) {
            sleep(PAUSE.min(left)).await;
        }
    }

    pub async fn topics(&self) -> Result<Vec<String>> {
        Ok(self.client.topics().await?.into_keys().collect())
    }
}

fn read(topic: &str, record: &Record) -> Seen {
    let key = record.key.as_ref().map(|key| String::from_utf8_lossy(key).into_owned());
    let to = key.as_ref().map_or_else(|| topic.to_owned(), |key| format!("{topic} {key}"));
    Seen { key, message: Message::new(to, record.value.as_deref().unwrap_or_default()) }
}
