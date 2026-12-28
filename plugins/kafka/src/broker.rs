//! Where a test has its topics: a broker that no other test uses at the same time.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
    time::{Duration, UNIX_EPOCH},
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_service_sdk::{ANSWERS_WITHIN, CONNECTS_WITHIN, Message, PAUSE, STARTS, Server};
use rskafka::{
    BackoffConfig,
    chrono::DateTime,
    client::{
        Client, ClientBuilder,
        error::{Error, ProtocolError},
        partition::{Compression, OffsetAt, PartitionClient, UnknownTopicHandling},
    },
    record::Record,
};
use serde_json::Value;
use tokio::{
    sync::{Mutex as AsyncMutex, OwnedMutexGuard},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};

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
const MOST_BYTES: i32 = 10_000_000;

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
    reads: PartitionClient,
    /// With a connection of its own, as a broker answers those of one connection in turn.
    waits: Arc<PartitionClient>,
    next: i64,
}

#[derive(Clone)]
pub struct Seen {
    pub key: Option<String>,
    pub message: Message,
}

fn told(error: &Error) -> PluginError {
    PluginError::invalid(match error {
        Error::ServerError { error_message: Some(said), .. } => said.clone(),
        Error::ServerError { protocol_error, .. } => protocol_error.to_string(),
        error => error.to_string(),
    })
}

async fn within<T>(limit: Duration, work: impl Future<Output = rskafka::client::error::Result<T>>) -> Result<T> {
    timeout(limit, work).await.map_err(|_| PluginError::timeout("The broker gave no answer."))?.map_err(|error| told(&error))
}

async fn connect(address: &str) -> std::result::Result<Client, Error> {
    let backoff =
        BackoffConfig { init_backoff: STARTS, max_backoff: Duration::from_millis(200), base: 2., deadline: Some(ANSWERS_WITHIN) };
    let brokers = address.split(',').map(|broker| broker.trim().to_owned()).collect();
    ClientBuilder::new(brokers).client_id("everytest").backoff_config(backoff).build().await
}

impl Broker {
    async fn start(image: &str) -> Result<Self> {
        let server = Arc::new(Server::in_container(image, &[9092], "/everytest", ENVIRONMENT, IN_CONTAINER)?);
        let address = address_of(&server);
        loop {
            server.check()?;
            if let Ok(Ok(client)) = timeout(ANSWERS_WITHIN, connect(&address)).await
                && let Ok(Ok(_)) = timeout(ANSWERS_WITHIN, client.list_topics()).await
            {
                return Ok(Self { server, client: Arc::new(client) });
            }
            sleep(STARTS).await;
        }
    }

    /// Deletes all topics. With them go the places up to which groups have read them.
    async fn clear(&self) -> Result<()> {
        let controller = self.client.controller_client().map_err(|error| told(&error))?;
        for topic in topics(&self.client).await? {
            within(CONNECTS_WITHIN, controller.delete_topic(topic, 5000)).await?;
        }
        // The broker hears from its controller a little later that they are gone.
        let end = Instant::now() + CONNECTS_WITHIN;
        while !topics(&self.client).await?.is_empty() {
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
        let failed = |reason: String| PluginError::invalid(format!("no connection to {address}: {reason}"));
        let client = timeout(CONNECTS_WITHIN, connect(address)).await.map_err(|_| failed("no answer".into()))?;
        let client = Arc::new(client.map_err(|error| failed(told(&error).message))?);
        let mut began = HashMap::new();
        for topic in within(CONNECTS_WITHIN, client.list_topics()).await? {
            let mut ends = BTreeMap::new();
            for partition in topic.partitions {
                let reader = partition_of(&client, &topic.name, partition).await?;
                ends.insert(partition, within(CONNECTS_WITHIN, reader.get_offset(OffsetAt::Latest)).await?);
            }
            began.insert(topic.name, ends);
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
        let controller = self.client.controller_client().map_err(|error| told(&error))?;
        within(CONNECTS_WITHIN, controller.create_topic(topic, partitions, 1, 5000)).await
    }

    /// Sends a message, to a new topic if there is none by this name.
    pub async fn send(&self, topic: &str, partition: i32, key: Option<&str>, value: &Value) -> Result<()> {
        let known = within(CONNECTS_WITHIN, self.client.list_topics()).await?;
        match known.iter().find(|known| known.name == topic) {
            Some(known) if !known.partitions.contains(&partition) => {
                return Err(PluginError::invalid(format!("topic {topic:?} has no partition {partition}")));
            }
            Some(_) => {}
            None => {
                let controller = self.client.controller_client().map_err(|error| told(&error))?;
                match controller.create_topic(topic, 1, 1, 5000).await {
                    // The app was faster.
                    Ok(()) | Err(Error::ServerError { protocol_error: ProtocolError::TopicAlreadyExists, .. }) => {}
                    Err(error) => return Err(told(&error)),
                }
            }
        }
        let writer = partition_of(&self.client, topic, partition).await?;
        let text = value.as_str().map_or_else(|| value.to_string(), ToOwned::to_owned);
        let key = key.map(|key| key.as_bytes().to_vec());
        let record = Record {
            key,
            value: Some(text.into_bytes()),
            headers: BTreeMap::new(),
            timestamp: DateTime::UNIX_EPOCH + UNIX_EPOCH.elapsed().unwrap_or_default(),
        };
        within(CONNECTS_WITHIN, writer.produce(vec![record], Compression::NoCompression)).await.map(|_| ())
    }

    /// All messages of a topic that there are now.
    pub async fn read(&self, name: &str) -> Result<Vec<Seen>> {
        let mut topics = self.topics.lock().await;
        if !topics.contains_key(name) {
            let known = within(CONNECTS_WITHIN, self.client.list_topics()).await?;
            let Some(known) = known.into_iter().find(|known| known.name == name) else { return Ok(Vec::new()) };
            let mut partitions = Vec::new();
            for number in known.partitions {
                let reads = partition_of(&self.client, name, number).await?;
                let waits = partition_of(&self.client, name, number).await?;
                let next = self.began.get(name).and_then(|ends| ends.get(&number)).copied().unwrap_or_default();
                partitions.push(Partition { reads, waits: Arc::new(waits), next });
            }
            topics.insert(name.to_owned(), Topic { partitions, seen: Vec::new() });
        }
        let Some(Topic { partitions, seen }) = topics.get_mut(name) else { return Ok(Vec::new()) };
        for partition in partitions {
            let end = within(CONNECTS_WITHIN, partition.reads.get_offset(OffsetAt::Latest)).await?;
            while partition.next < end {
                let (records, _) =
                    within(CONNECTS_WITHIN, partition.reads.fetch_records(partition.next, 1..MOST_BYTES, 0)).await?;
                // The end of a transaction has a place too, but is no message.
                partition.next = records.last().map_or(partition.next, |last| last.offset) + 1;
                seen.extend(records.into_iter().map(|found| read(name, found.record)));
            }
        }
        Ok(seen.clone())
    }

    /// Waits until the topic has more than was read, or until it is time to look anyway.
    pub async fn wait(&self, name: &str, end: Instant) {
        let left = end.saturating_duration_since(Instant::now());
        let mut asks = JoinSet::new();
        if let Some(topic) = self.topics.lock().await.get(name) {
            for partition in &topic.partitions {
                let (client, next) = (Arc::clone(&partition.waits), partition.next);
                let limit = left.min(LISTENS).as_millis() as i32;
                asks.spawn(async move { client.fetch_records(next, 1..MOST_BYTES, limit).await.is_ok() });
            }
        }
        // There is no such topic yet, or it is gone.
        if !matches!(timeout(left, asks.join_next()).await, Ok(Some(Ok(true)))) {
            sleep(PAUSE.min(left)).await;
        }
    }

    pub async fn topics(&self) -> Result<Vec<String>> {
        topics(&self.client).await
    }
}

async fn partition_of(client: &Client, topic: &str, number: i32) -> Result<PartitionClient> {
    within(CONNECTS_WITHIN, client.partition_client(topic, number, UnknownTopicHandling::Retry)).await
}

/// The names of all topics but those of the broker itself.
async fn topics(client: &Client) -> Result<Vec<String>> {
    let topics = within(CONNECTS_WITHIN, client.list_topics()).await?;
    let mut names: Vec<_> = topics.into_iter().map(|topic| topic.name).filter(|name| !name.starts_with("__")).collect();
    names.sort();
    Ok(names)
}

fn read(topic: &str, record: Record) -> Seen {
    let key = record.key.map(|key| String::from_utf8_lossy(&key).into_owned());
    let to = key.as_ref().map_or_else(|| topic.to_owned(), |key| format!("{topic} {key}"));
    Seen { key, message: Message::new(to, &record.value.unwrap_or_default()) }
}
