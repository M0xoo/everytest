//! Databases that are made for tests, on servers that are started once.

use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    sync::{Mutex as AsyncMutex, OnceCell, watch},
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};

/// How long to wait before looking again at a database that cannot tell when it changes.
pub const PAUSE: Duration = Duration::from_millis(15);
/// The same for one that can. What a statement answers can also depend on the time of day.
const SELDOM: Duration = Duration::from_millis(500);
/// How long to wait before trying a server again that is starting.
pub const STARTS: Duration = Duration::from_millis(20);
pub const CONNECTS_WITHIN: Duration = Duration::from_secs(10);
/// A statement gets at least this long, also when the time of a check is up.
pub const ANSWERS_WITHIN: Duration = Duration::from_secs(1);
/// How many rows of a table are counted for the report of a failure.
pub const COUNTED: usize = 1000;

/// The files that set a database up, and what is in them.
pub type Setup = [(PathBuf, String)];

/// A server on which databases are made.
pub trait Host: Send + Sync + Sized + 'static {
    /// What all databases with the same setup have in common.
    type Template: Send + Sync + 'static;

    /// Starts the server or connects to it.
    fn open(wanted: &str) -> impl Future<Output = Result<Self>> + Send;

    fn is_alive(&self) -> impl Future<Output = bool> + Send;

    fn set_up(&self, setup: &Setup) -> impl Future<Output = Result<Self::Template>> + Send;

    /// Makes a database, and answers its name.
    fn make(&self, template: &Self::Template) -> impl Future<Output = Result<String>> + Send;

    /// Ends a server that was started, or else drops all that was made on it.
    fn stop(&self) -> impl Future<Output = ()> + Send;
}

/// The servers that tests asked for, and what is ready on them.
pub struct Hosts<H: Host> {
    known: AsyncMutex<HashMap<String, Arc<Known<H>>>>,
    /// How many sessions are still to come, and how many of them at once.
    to_come: AtomicUsize,
    at_once: AtomicUsize,
}

struct Known<H: Host> {
    host: Arc<H>,
    shelves: Mutex<HashMap<u64, Arc<Shelf<H>>>>,
    /// The one that was used last.
    latest: Mutex<Option<Arc<Shelf<H>>>>,
}

/// Databases with the same setup that wait for a test.
struct Shelf<H: Host> {
    template: OnceCell<Arc<H::Template>>,
    ready: Mutex<VecDeque<JoinHandle<Result<String>>>>,
}

impl<H: Host> Default for Hosts<H> {
    fn default() -> Self {
        Self { known: AsyncMutex::default(), to_come: AtomicUsize::new(0), at_once: AtomicUsize::new(0) }
    }
}

impl<H: Host> Hosts<H> {
    /// Makes databases like the last ones, for a run that may come.
    pub async fn prepare(&self, sessions: usize, at_once: usize) {
        self.to_come.store(sessions, Ordering::Relaxed);
        self.at_once.store(at_once, Ordering::Relaxed);
        for known in self.known.lock().await.values() {
            if let Some(shelf) = &*known.latest.lock().unwrap() {
                self.fill(&known.host, shelf);
            }
        }
    }

    fn fill(&self, host: &Arc<H>, shelf: &Shelf<H>) {
        let Some(template) = shelf.template.get() else { return };
        let wanted = self.to_come.load(Ordering::Relaxed).min(self.at_once.load(Ordering::Relaxed));
        let mut ready = shelf.ready.lock().unwrap();
        while ready.len() < wanted {
            let (host, template) = (Arc::clone(host), Arc::clone(template));
            ready.push_back(tokio::spawn(async move { host.make(&template).await }));
        }
    }

    async fn known(&self, wanted: &str) -> Result<Arc<Known<H>>> {
        let mut all = self.known.lock().await;
        if let Some(known) = all.get(wanted)
            && known.host.is_alive().await
        {
            return Ok(Arc::clone(known));
        }
        let host = Arc::new(H::open(wanted).await?);
        let known = Arc::new(Known { host, shelves: Mutex::default(), latest: Mutex::default() });
        all.insert(wanted.to_owned(), Arc::clone(&known));
        Ok(known)
    }

    /// A new database on the server `wanted`, with what the files of `setup` put there.
    pub async fn take(&self, wanted: &str, setup: &Setup) -> Result<(Arc<H>, Arc<H::Template>, String)> {
        let known = self.known(wanted).await?;
        let host = &known.host;
        let mut hasher = DefaultHasher::new();
        setup.hash(&mut hasher);
        let shelf = Arc::clone(
            known
                .shelves
                .lock()
                .unwrap()
                .entry(hasher.finish())
                .or_insert_with(|| Arc::new(Shelf { template: OnceCell::new(), ready: Mutex::default() })),
        );
        *known.latest.lock().unwrap() = Some(Arc::clone(&shelf));
        let template = shelf.template.get_or_try_init(|| async { host.set_up(setup).await.map(Arc::new) }).await?;
        let _ = self.to_come.try_update(Ordering::Relaxed, Ordering::Relaxed, |count| count.checked_sub(1));
        let ready = shelf.ready.lock().unwrap().pop_front();
        let name = match ready {
            Some(ready) => ready.await.map_err(PluginError::internal)??,
            None => host.make(template).await?,
        };
        self.fill(host, &shelf);
        Ok((Arc::clone(host), Arc::clone(template), name))
    }

    pub async fn shutdown(&self) {
        for known in self.known.lock().await.values() {
            known.host.stop().await;
        }
    }
}

/// Tells when a database may have changed.
#[derive(Clone)]
pub struct Changes {
    told: Option<watch::Receiver<()>>,
    /// Whether it has to look again soon: a server can tell of a write just before others see it.
    is_early: bool,
    looks_again: bool,
}

impl Changes {
    /// Without `told`, it looks again and again.
    pub fn new(told: Option<watch::Receiver<()>>, is_early: bool) -> Self {
        Self { told, is_early, looks_again: false }
    }

    /// Waits until something was written, or until it is time to look anyway.
    pub async fn wait(&mut self, end: Instant) {
        let left = end.saturating_duration_since(Instant::now());
        let pause = if self.told.is_none() || self.looks_again { PAUSE } else { SELDOM };
        self.looks_again = false;
        let Some(told) = &mut self.told else { return sleep(pause.min(left)).await };
        match timeout(pause.min(left), told.changed()).await {
            Ok(Ok(())) => self.looks_again = self.is_early,
            // Nobody will tell any more.
            Ok(Err(_)) => self.told = None,
            Err(_) => {}
        }
    }
}
