//! Where a test has its files: a bucket that nobody else uses.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_service_sdk::{STARTS, Server, random};
use jiff::{SignedDuration, Timestamp};
use tokio::{sync::Mutex as AsyncMutex, task::JoinSet, time::sleep};
use url::Url;

use crate::s3::Client;

const USER: &str = "everytest";
/// Our buckets begin with this, then comes the run and the number of the test.
const PREFIX: &str = "everytest-";
/// A bucket this old was left by a run that was killed.
const LEFT_AFTER: SignedDuration = SignedDuration::from_hours(1);

const IN_CONTAINER: &[&str] = &[
    "/bin/sh",
    "-c",
    r#"
mkdir -p /everytest/files /everytest/about || exit
if command -v versitygw >/dev/null; then exec versitygw posix --sidecar /everytest/about /everytest/files
elif command -v rustfs >/dev/null; then exec rustfs /everytest/files
fi >&2
echo 'the image has neither versitygw nor rustfs' >&2
exit 1
"#,
];

#[derive(Default)]
pub struct Servers {
    known: AsyncMutex<HashMap<String, Arc<Host>>>,
}

struct Host {
    /// None if it ran before.
    server: Option<Server>,
    client: Client,
    address: Url,
    /// What the buckets of this run begin with.
    run: String,
    made: AtomicU64,
    open: Mutex<Vec<String>>,
    ends: Mutex<JoinSet<()>>,
}

/// The bucket of a test.
pub struct Space {
    pub client: Client,
    pub address: Url,
    pub bucket: String,
    /// Where it was made, unless the config named it.
    host: Option<Arc<Host>>,
}

fn read_address(address: &str) -> Result<Url> {
    let url = Url::parse(address).ok().filter(|url| matches!(url.scheme(), "http" | "https"));
    url.ok_or_else(|| PluginError::invalid("the address of a server begins with http:// or https://"))
}

impl Space {
    /// The bucket in the path of an address.
    pub fn named(address: &str) -> Result<Self> {
        let address = read_address(address)?;
        let bucket = address.path().trim_matches('/').to_owned();
        if bucket.is_empty() || bucket.contains('/') {
            return Err(PluginError::invalid("the url has to end with the name of a bucket"));
        }
        Ok(Self { client: Client::new(&address)?, address, bucket, host: None })
    }
}

impl Servers {
    /// A new bucket on the server `wanted`.
    pub async fn space(&self, wanted: &str) -> Result<Space> {
        let mut known = self.known.lock().await;
        let old = known.get(wanted).filter(|host| host.server.as_ref().is_none_or(|server| server.check().is_ok()));
        let host = match old {
            Some(host) => Arc::clone(host),
            None => {
                let host = Arc::new(Host::open(wanted).await?);
                known.insert(wanted.to_owned(), Arc::clone(&host));
                host
            }
        };
        drop(known);
        let bucket = format!("{}{}", host.run, host.made.fetch_add(1, Ordering::Relaxed));
        host.open.lock().unwrap().push(bucket.clone());
        host.client.make(&bucket).await?;
        let mut address = host.address.clone();
        address.set_path(&bucket);
        Ok(Space { client: host.client.clone(), address, bucket, host: Some(host) })
    }

    /// Deletes the bucket of a test, without anybody waiting for it.
    pub fn release(space: &Space) {
        let Some(host) = space.host.clone() else { return };
        let (bucket, ends) = (space.bucket.clone(), Arc::clone(&host));
        ends.ends.lock().unwrap().spawn(async move {
            if host.client.drop(&bucket).await.is_ok() {
                host.open.lock().unwrap().retain(|open| *open != bucket);
            }
        });
    }

    pub async fn shutdown(&self) {
        for (_, host) in self.known.lock().await.drain() {
            if let Some(server) = &host.server {
                server.stop().await;
                continue;
            }
            let ends = std::mem::take(&mut *host.ends.lock().unwrap());
            ends.join_all().await;
            let open = host.open.lock().unwrap().clone();
            for bucket in open {
                let _ = host.client.drop(&bucket).await;
            }
        }
    }
}

impl Host {
    async fn open(wanted: &str) -> Result<Self> {
        let run = format!("{PREFIX}{}-", random());
        if wanted.contains("://") {
            let address = read_address(wanted)?;
            let client = Client::new(&address)?;
            sweep(&client).await?;
            return Ok(Self::new(None, client, address, run));
        }
        let password = random();
        let environment = [
            ("ROOT_ACCESS_KEY", USER),
            ("ROOT_SECRET_KEY", &password),
            ("VGW_PORT", ":9000"),
            ("RUSTFS_ACCESS_KEY", USER),
            ("RUSTFS_SECRET_KEY", &password),
            ("RUSTFS_ADDRESS", ":9000"),
        ];
        let server = Server::in_container(wanted, &[9000], "/everytest", &environment, IN_CONTAINER)?;
        let address = read_address(&format!("http://{USER}:{password}@127.0.0.1:{}", server.port))?;
        let client = Client::new(&address)?;
        while client.buckets().await.is_err() {
            server.check()?;
            sleep(STARTS).await;
        }
        Ok(Self::new(Some(server), client, address, run))
    }

    fn new(server: Option<Server>, client: Client, address: Url, run: String) -> Self {
        Self { server, client, address, run, made: AtomicU64::default(), open: Mutex::default(), ends: Mutex::default() }
    }
}

/// Deletes what runs left that were killed. Others may delete it at the same time.
async fn sweep(client: &Client) -> Result<()> {
    let now = Timestamp::now();
    for bucket in client.buckets().await? {
        let is_ours = bucket.name.strip_prefix(PREFIX).and_then(|rest| rest.split_once('-')).is_some_and(|(run, number)| {
            run.len() == random().len() && run.bytes().all(|byte| byte.is_ascii_hexdigit()) && number.parse::<u64>().is_ok()
        });
        if is_ours && bucket.made.is_some_and(|made| now.duration_since(made) > LEFT_AFTER) {
            let _ = client.drop(&bucket.name).await;
        }
    }
    Ok(())
}
