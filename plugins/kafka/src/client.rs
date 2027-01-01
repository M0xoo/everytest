//! The few requests of Kafka that a test needs.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Display,
    io,
    sync::Mutex,
    time::{Duration, UNIX_EPOCH},
};

use bytes::{BufMut, Bytes, BytesMut};
use everytest_plugin_sdk::PluginError;
use everytest_service_sdk::{CONNECTS_WITHIN, STARTS};
use kafka_protocol::{
    ResponseError,
    messages::{
        BrokerId, CreateTopicsRequest, DeleteTopicsRequest, FetchRequest, ListOffsetsRequest, MetadataRequest, ProduceRequest,
        RequestHeader, ResponseHeader, TopicName,
        create_topics_request::CreatableTopic,
        fetch_request::{FetchPartition, FetchTopic},
        list_offsets_request::{ListOffsetsPartition, ListOffsetsTopic},
        produce_request::{PartitionProduceData, TopicProduceData},
    },
    protocol::{Decodable, Encodable, HeaderVersion, Request, StrBytes},
    records::{
        Compression, NO_PARTITION_LEADER_EPOCH, NO_PRODUCER_EPOCH, NO_PRODUCER_ID, NO_SEQUENCE, Record, RecordBatchDecoder,
        RecordBatchEncoder, RecordEncodeOptions, TimestampType,
    },
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{Instant, sleep, timeout},
};

const NAME: &str = "everytest";
/// How long a broker may take to make or delete a topic, or to write.
const WORKS_WITHIN: i32 = 5000;
const MOST_BYTES: i32 = 10_000_000;
/// The end of a partition, as a time.
const LATEST: i64 = -1;

pub struct Client {
    /// The addresses in the config.
    brokers: Vec<String>,
    /// Connections that nobody uses now. One that is given up in the middle of an answer does not come back.
    free: Mutex<HashMap<String, Vec<TcpStream>>>,
}

/// The brokers that lead the partitions of each topic. A new partition has none for a moment.
pub type Topics = BTreeMap<String, BTreeMap<i32, Option<String>>>;

pub struct Failure {
    pub code: Option<ResponseError>,
    message: String,
}

pub type Result<T> = std::result::Result<T, Failure>;

impl From<Failure> for PluginError {
    fn from(failure: Failure) -> Self {
        Self::invalid(failure.message)
    }
}

fn failed(reason: impl Display) -> Failure {
    Failure { code: None, message: reason.to_string() }
}

fn good(code: i16, said: Option<&StrBytes>) -> Result<()> {
    let Some(error) = ResponseError::try_from_code(code) else { return Ok(()) };
    let message = said.map_or_else(|| error.to_string(), ToString::to_string);
    Err(Failure { code: Some(error), message })
}

fn named(topic: &str) -> TopicName {
    StrBytes::from_string(topic.to_owned()).into()
}

/// Tries again while a broker has not heard yet of a new topic or its leader.
async fn settled<T, F: Future<Output = Result<T>>>(work: impl Fn() -> F) -> Result<T> {
    let end = Instant::now() + CONNECTS_WITHIN;
    loop {
        match work().await {
            Err(Failure { code: Some(code), .. }) if code.is_retriable() && Instant::now() < end => sleep(STARTS).await,
            done => return done,
        }
    }
}

impl Client {
    pub fn new(address: &str) -> Self {
        Self { brokers: address.split(',').map(|broker| broker.trim().to_owned()).collect(), free: Mutex::default() }
    }

    async fn connection(&self, address: &str) -> io::Result<TcpStream> {
        loop {
            let Some(stream) = self.free.lock().unwrap().get_mut(address).and_then(Vec::pop) else { break };
            // The broker closes those that were quiet for long.
            if stream.try_read(&mut [0]).is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock) {
                return Ok(stream);
            }
        }
        let stream = TcpStream::connect(address).await?;
        stream.set_nodelay(true)?;
        Ok(stream)
    }

    async fn ask<R: Request>(&self, address: &str, version: i16, request: &R, limit: Duration) -> Result<R::Response> {
        let header = RequestHeader::default()
            .with_request_api_key(R::KEY)
            .with_request_api_version(version)
            .with_client_id(Some(StrBytes::from_static_str(NAME)));
        let mut message = BytesMut::new();
        message.put_i32(0);
        header.encode(&mut message, R::header_version(version)).map_err(failed)?;
        request.encode(&mut message, version).map_err(failed)?;
        let length = i32::try_from(message.len() - 4).map_err(failed)?;
        message[..4].copy_from_slice(&length.to_be_bytes());
        let talk = async {
            let mut stream = self.connection(address).await?;
            stream.write_all(&message).await?;
            let length = stream.read_i32().await?;
            let mut answer = vec![0; usize::try_from(length).map_err(io::Error::other)?];
            stream.read_exact(&mut answer).await?;
            self.free.lock().unwrap().entry(address.to_owned()).or_default().push(stream);
            io::Result::Ok(Bytes::from(answer))
        };
        let answer = timeout(limit, talk).await.map_err(|_| failed("the broker gave no answer"))?;
        let mut answer = answer.map_err(failed)?;
        ResponseHeader::decode(&mut answer, R::Response::header_version(version)).map_err(failed)?;
        R::Response::decode(&mut answer, version).map_err(failed)
    }

    /// All topics but those of the broker itself, and the broker that makes and deletes them.
    async fn known(&self) -> Result<(Topics, String)> {
        let request = MetadataRequest::default().with_topics(None);
        let mut answer = Err(failed("no address"));
        for broker in &self.brokers {
            answer = self.ask(broker, 7, &request, CONNECTS_WITHIN).await;
            if answer.is_ok() {
                break;
            }
        }
        let answer = answer?;
        let address = |id: BrokerId| {
            let broker = answer.brokers.iter().find(|broker| broker.node_id == id)?;
            Some(format!("{}:{}", broker.host, broker.port))
        };
        let mut topics = Topics::new();
        for topic in &answer.topics {
            let name = topic.name.as_ref().map(|name| name.0.to_string()).unwrap_or_default();
            if topic.is_internal || name.starts_with("__") {
                continue;
            }
            let partitions = topic.partitions.iter().map(|partition| (partition.partition_index, address(partition.leader_id)));
            topics.insert(name, partitions.collect());
        }
        Ok((topics, address(answer.controller_id).unwrap_or_else(|| self.brokers[0].clone())))
    }

    pub async fn topics(&self) -> Result<Topics> {
        Ok(self.known().await?.0)
    }

    async fn leads(&self, topic: &str, partition: i32) -> Result<String> {
        let leader = self.topics().await?.get(topic).and_then(|partitions| partitions.get(&partition)).cloned().flatten();
        let code = ResponseError::LeaderNotAvailable;
        leader.ok_or_else(|| Failure { message: code.to_string(), code: Some(code) })
    }

    /// The broker that has a partition.
    pub async fn leader(&self, topic: &str, partition: i32) -> Result<String> {
        settled(|| self.leads(topic, partition)).await
    }

    pub async fn create(&self, topic: &str, partitions: i32) -> Result<()> {
        let wanted = CreatableTopic::default().with_name(named(topic)).with_num_partitions(partitions).with_replication_factor(1);
        let request = CreateTopicsRequest::default().with_topics(vec![wanted]).with_timeout_ms(WORKS_WITHIN);
        let controller = self.known().await?.1;
        let answer = self.ask(&controller, 4, &request, CONNECTS_WITHIN).await?;
        answer.topics.iter().try_for_each(|topic| good(topic.error_code, topic.error_message.as_ref()))
    }

    pub async fn delete(&self, topics: impl Iterator<Item = &String>) -> Result<()> {
        let names = topics.map(|topic| named(topic)).collect();
        let request = DeleteTopicsRequest::default().with_topic_names(names).with_timeout_ms(WORKS_WITHIN);
        let controller = self.known().await?.1;
        let answer = self.ask(&controller, 3, &request, CONNECTS_WITHIN).await?;
        answer.responses.iter().try_for_each(|topic| good(topic.error_code, None))
    }

    pub async fn send(&self, topic: &str, partition: i32, key: Option<&str>, value: String) -> Result<()> {
        let record = Record {
            transactional: false,
            control: false,
            delete_horizon: false,
            partition_leader_epoch: NO_PARTITION_LEADER_EPOCH,
            producer_id: NO_PRODUCER_ID,
            producer_epoch: NO_PRODUCER_EPOCH,
            timestamp_type: TimestampType::Creation,
            offset: 0,
            sequence: NO_SEQUENCE,
            timestamp: UNIX_EPOCH.elapsed().map_or(0, |time| time.as_millis() as i64),
            key: key.map(|key| Bytes::copy_from_slice(key.as_bytes())),
            value: Some(value.into()),
            headers: Default::default(),
        };
        let mut records = BytesMut::new();
        let options = RecordEncodeOptions { version: 2, compression: Compression::None };
        RecordBatchEncoder::encode(&mut records, [&record], &options).map_err(failed)?;
        let data = PartitionProduceData::default().with_index(partition).with_records(Some(records.freeze()));
        let data = TopicProduceData::default().with_name(named(topic)).with_partition_data(vec![data]);
        let request = ProduceRequest::default().with_acks(-1).with_timeout_ms(WORKS_WITHIN).with_topic_data(vec![data]);
        settled(|| async {
            let leader = self.leads(topic, partition).await?;
            let answer = self.ask(&leader, 7, &request, CONNECTS_WITHIN).await?;
            let mut partitions = answer.responses.iter().flat_map(|topic| &topic.partition_responses);
            partitions.try_for_each(|partition| good(partition.error_code, None))
        })
        .await
    }

    /// Where the next message of a partition will be.
    pub async fn end(&self, topic: &str, partition: i32) -> Result<i64> {
        let wanted = ListOffsetsPartition::default().with_partition_index(partition).with_timestamp(LATEST);
        let wanted = ListOffsetsTopic::default().with_name(named(topic)).with_partitions(vec![wanted]);
        let request = ListOffsetsRequest::default().with_replica_id(BrokerId(-1)).with_topics(vec![wanted]);
        settled(|| async {
            let leader = self.leads(topic, partition).await?;
            let answer = self.ask(&leader, 3, &request, CONNECTS_WITHIN).await?;
            let found = answer.topics.iter().flat_map(|topic| &topic.partitions).next();
            let found = found.ok_or_else(|| failed("the broker did not say where a partition ends"))?;
            good(found.error_code, None).map(|()| found.offset)
        })
        .await
    }

    /// The messages from `next` on. If there are none, it waits for one, but not longer than `limit`.
    pub async fn fetch(
        &self,
        leader: &str,
        topic: &str,
        partition: i32,
        next: i64,
        limit: Duration,
    ) -> Result<(Vec<Record>, i64)> {
        let wanted =
            FetchPartition::default().with_partition(partition).with_fetch_offset(next).with_partition_max_bytes(MOST_BYTES);
        let wanted = FetchTopic::default().with_topic(named(topic)).with_partitions(vec![wanted]);
        let request = FetchRequest::default()
            .with_replica_id(BrokerId(-1))
            .with_max_wait_ms(limit.as_millis() as i32)
            .with_min_bytes(1)
            .with_max_bytes(MOST_BYTES)
            .with_session_epoch(-1)
            .with_topics(vec![wanted]);
        let answer = self.ask(leader, 10, &request, limit + CONNECTS_WITHIN).await?;
        good(answer.error_code, None)?;
        let mut found = Vec::new();
        let mut after = next;
        for partition in answer.responses.iter().flat_map(|topic| &topic.partitions) {
            good(partition.error_code, None)?;
            let mut batches = partition.records.clone().unwrap_or_default();
            while let Some(mut batch) = first_batch(&mut batches) {
                after = after.max(end_of(&batch).unwrap_or(next));
                found.extend(RecordBatchDecoder::decode(&mut batch).map_err(failed)?.records);
            }
        }
        // A batch comes as a whole, also if it began earlier.
        found.retain(|record| record.offset >= next);
        Ok((found, after))
    }
}

/// Takes a batch off the front. The last one may be cut off, and comes with the next answer.
fn first_batch(batches: &mut Bytes) -> Option<Bytes> {
    let length = batches.get(8..12)?.try_into().ok().map(i32::from_be_bytes)?;
    let length = 12 + usize::try_from(length).ok()?;
    (length <= batches.len()).then(|| batches.split_to(length))
}

/// Where the batch after this one begins. Not all that was in a batch is still there: Kafka clears old messages away.
fn end_of(batch: &[u8]) -> Option<i64> {
    let first = i64::from_be_bytes(batch.get(..8)?.try_into().ok()?);
    let last = i32::from_be_bytes(batch.get(23..27)?.try_into().ok()?);
    Some(first + i64::from(last) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_that_was_cut_off_is_left_for_later() {
        let batch = |size: u8| [&[0; 11][..], &[size], &vec![7; size.into()]].concat();
        let mut batches = Bytes::from([batch(3), batch(5), batch(9)[..15].to_vec()].concat());
        assert_eq!(first_batch(&mut batches).map(|batch| batch.len()), Some(15));
        assert_eq!(first_batch(&mut batches).map(|batch| batch.len()), Some(17));
        assert_eq!(first_batch(&mut batches), None);
    }

    #[test]
    fn a_batch_ends_where_it_ended_before_messages_were_cleared_away() {
        let batch = [&5_i64.to_be_bytes()[..], &[0; 15], &3_i32.to_be_bytes()].concat();
        assert_eq!(end_of(&batch), Some(9));
    }
}
