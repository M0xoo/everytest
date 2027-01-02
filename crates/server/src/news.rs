//! Tells the webhooks of a project what happened in its runs.
//!
//! A message is written together with what it is about, so none is lost when the server stops in between. Then it is sent until
//! somebody takes it. Whoever sends it moves it a minute ahead first: nobody else sends it meanwhile, and somebody does if this
//! one stops in the middle. So it may arrive twice, with the same id.

use std::{
    error::Error as _,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use everytest_engine::{Error, Result as Opening};
use everytest_protocol::{
    PluginError,
    chat::{WRITE, Write, Written},
    is_here,
    storage::Change,
};
use futures_util::future::{join, join_all};
use reqwest::{Client, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use tokio::{sync::Notify, time::sleep};

use crate::{
    accounts::{Accounts, now},
    api::{Delivered, Failure, Flaky, Happened, Message, Previous, State, Try},
    config::Clock,
    hooks::Hook,
    public::{NOT_PUBLIC, Public, is_inside, look_up},
    pulls::is_told,
    runs::{Kept, clock},
    secret::{random, signature},
    store::{Found, changed, new, removed},
};

/// How long somebody may take to answer.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long it is waited after each try that failed, in milliseconds.
pub const PAUSES: [u64; 6] = [10_000, 60_000, 10 * 60_000, 60 * 60_000, 6 * 60 * 60_000, 24 * 60 * 60_000];
/// How long whoever sends a message has for it, in milliseconds.
const BUSY: u64 = 60_000;
/// How many are sent at once.
pub const AT_ONCE: usize = 50;
/// How many of the last tries are kept.
const TRIES: usize = 20;
/// How often a server that is its own clock looks for what is due.
const ROUND: Duration = Duration::from_secs(5);
/// The runs that would go silent without anybody noticing.
const GOING: &str = "going";
const DUE: &str = "due";

pub struct News {
    http: Client,
    /// For what is on this computer, where no proxy leads.
    here: Client,
    /// Whether it also calls addresses that only this network reaches.
    pub calls_private: bool,
    is_there: AtomicBool,
    wake: Notify,
}

impl News {
    pub fn new(calls_private: bool) -> Opening<Self> {
        let client = || Client::builder().timeout(PATIENCE).redirect(Policy::none()).user_agent("EveryTest");
        // A proxy would look up the names itself.
        let guarded = || client().no_proxy().dns_resolver(Arc::new(Public(Arc::new(look_up))));
        let (http, here) = if calls_private { (client(), client().no_proxy()) } else { (guarded(), guarded()) };
        let [http, here] =
            [http, here].map(|http| http.build().map_err(|error| Error::Setup(format!("cannot call webhooks: {error}"))));
        let (http, here) = (http?, here?);
        Ok(Self { http, here, calls_private, is_there: AtomicBool::new(false), wake: Notify::new() })
    }

    /// Something is due now. Said once it is written, as whoever looks before that finds nothing.
    pub fn is_there(&self) {
        self.is_there.store(true, Ordering::Relaxed);
        self.wake.notify_one();
    }

    async fn call(&self, hook: &Hook, id: &str, body: &str) -> Try {
        let at = clock();
        let told = |status, error: Option<&str>| Try { at, status, error: error.map(ToOwned::to_owned) };
        if !self.calls_private && is_inside(&hook.url) {
            return told(None, Some(NOT_PUBLIC));
        }
        let time = now();
        let http = if hook.url.host_str().is_some_and(is_here) { &self.here } else { &self.http };
        let request = http.post(hook.url.clone()).header("content-type", "application/json");
        let request = request
            .header("webhook-id", id)
            .header("webhook-timestamp", time)
            .header("webhook-signature", signature(&hook.secret, id, time, body));
        match request.body(body.to_owned()).send().await {
            Ok(answer) if answer.status().is_redirection() => {
                told(Some(answer.status().as_u16()), Some("it leads to another address, which is not followed"))
            }
            Ok(answer) => told(Some(answer.status().as_u16()), None),
            Err(error) if error.is_timeout() => told(None, Some("no answer within 5 seconds")),
            Err(error) => {
                let mut reason = error.source();
                while let Some(inner) = reason {
                    if inner.to_string() == NOT_PUBLIC {
                        return told(None, Some(NOT_PUBLIC));
                    }
                    reason = inner.source();
                }
                told(None, Some("it cannot be reached"))
            }
        }
    }
}

/// A message for one webhook.
#[derive(Serialize, Deserialize)]
pub struct Sent {
    /// The same for all webhooks that get it.
    pub event: String,
    pub happened: Happened,
    pub run: String,
    pub at: u64,
    pub state: Delivered,
    /// When it is sent next.
    pub due: Option<u64>,
    /// How often it failed since somebody asked for it.
    failed: usize,
    pub tries: Vec<Try>,
    pub expires: u64,
}

impl Sent {
    pub fn again(&mut self, now: u64) {
        (self.state, self.due, self.failed) = (Delivered::Waiting, Some(now), 0);
    }

    fn tried(&mut self, tried: Try) {
        self.due = None;
        self.state = if tried.was_heard() {
            Delivered::Sent
        } else if let Some(pause) = PAUSES.get(self.failed) {
            self.failed += 1;
            self.due = Some(clock() + pause);
            Delivered::Waiting
        } else {
            Delivered::Failed
        };
        self.note(tried);
    }

    fn note(&mut self, tried: Try) {
        self.tries.push(tried);
        let old = self.tries.len().saturating_sub(TRIES);
        self.tries.drain(..old);
    }
}

/// The way to a message that is to be sent.
#[derive(Serialize, Deserialize)]
struct Due {
    account: String,
    project: String,
    hook: String,
    delivery: String,
}

/// A run whose end nobody may tell.
#[derive(Serialize, Deserialize)]
struct Going {}

/// What a message says besides the run.
#[derive(Default)]
pub struct Details {
    pub previous: Option<Previous>,
    pub failures: Vec<Failure>,
    pub flaky: Vec<Flaky>,
    /// Whether its end is told at the same moment, so that only webhooks hear of its begin.
    pub is_over: bool,
}

pub fn delivery_group(hook: &str) -> String {
    format!("delivery/{hook}/")
}

/// What a message says. It belongs to its run, and is removed with it.
pub fn body_group(run: &str) -> String {
    format!("news/{run}/")
}

pub fn body_key(run: &str, event: &str) -> String {
    format!("{}{event}", body_group(run))
}

fn due_key(at: u64, hook: &str, delivery: &str) -> String {
    format!("{DUE}/{at:015}:{hook}:{delivery}")
}

/// Has a message sent at a time.
pub fn due(at: u64, [account, project, hook]: [&str; 3], delivery: &str) -> Change {
    let [account, project, hook, delivery] = [account, project, hook, delivery].map(ToOwned::to_owned);
    new(due_key(at, &hook, &delivery), &Due { account, project, hook, delivery }, None)
}

impl Accounts {
    /// What tells the webhooks of its project what happened in a run, to be written with it.
    pub async fn news(
        &self,
        account: &str,
        run: &Kept,
        happened: &[Happened],
        details: &Details,
    ) -> Result<Vec<Change>, PluginError> {
        let hooks = self.hooks(account, &run.project).await?;
        let (at, expires) = (clock(), run.expires(self.keep_runs));
        let page = format!("{}/runs/{}", self.address.as_str().trim_end_matches('/'), run.id);
        let mut changes = Vec::new();
        for happened in happened.iter().copied() {
            let before = details.previous.as_ref().map(|previous| previous.state);
            let its: Vec<_> =
                hooks.iter().filter(|(_, hook)| hook.value.wants(happened, run.branch.as_deref(), before)).collect();
            let is_told =
                is_told(happened) && !(happened == Happened::Started && details.is_over) && self.connection(run).is_some();
            let is_result = matches!(happened, Happened::Passed | Happened::Failed);
            let alerts = if is_result { self.alerts_for(account, run) } else { Vec::new() };
            if its.is_empty() && !is_told && alerts.is_empty() {
                continue;
            }
            let event = format!("e_{}", &random().map_err(PluginError::internal)?[..22]);
            let message = Message {
                id: &event,
                happened,
                version: 1,
                at,
                page: &page,
                run: run.clone().shown(account),
                previous: details.previous.as_ref(),
                failures: if happened == Happened::Failed { &details.failures } else { &[] },
                flaky: if happened == Happened::Flaky { &details.flaky } else { &[] },
            };
            let body = serde_json::to_string(&message).map_err(PluginError::internal)?;
            changes.push(new(body_key(&run.id, &event), &body, Some(expires)));
            if is_told {
                changes.extend(self.tell_pull(run, &event).await?);
            }
            for alert in alerts {
                changes.extend(self.tell_alert(alert, account, run, &event, happened == Happened::Failed).await?);
            }
            // The newest come first when they are sorted.
            let delivery = format!("{:015}-{event}", 999_999_999_999_999_u64.saturating_sub(at));
            for (hook, _) in its {
                let sent = Sent {
                    event: event.clone(),
                    happened,
                    run: run.id.clone(),
                    at,
                    state: Delivered::Waiting,
                    due: Some(at),
                    failed: 0,
                    tries: Vec::new(),
                    expires,
                };
                changes.push(new(format!("{}{delivery}", delivery_group(hook)), &sent, Some(expires)));
                changes.push(due(at, [account, &run.project, hook], &delivery));
            }
        }
        Ok(changes)
    }

    /// What has a run looked after that has no machine of the server, as its command may go away without a word.
    pub async fn watched(&self, account: &str, run: &Kept) -> Result<Option<Change>, PluginError> {
        let has_nobody = self.connection(run).is_none() && self.hooks(account, &run.project).await?.is_empty();
        if run.wanted > 0 || has_nobody {
            return Ok(None);
        }
        let key = format!("{GOING}/{}", run.id);
        let version = self.store.read::<Going>(key.clone()).await?.map(|going| going.version);
        Ok(Some(Change { version, ..new(key, &Going {}, Some(run.expires(self.keep_runs))) }))
    }

    /// The text of a message, unless its run was removed.
    pub async fn body(&self, sent: &Sent) -> Result<Option<Box<RawValue>>, PluginError> {
        let body = self.store.read::<String>(body_key(&sent.run, &sent.event)).await?;
        body.map(|body| RawValue::from_string(body.value).map_err(PluginError::internal)).transpose()
    }

    /// What keeps a message from being sent when it was to be.
    pub async fn not_due(&self, sent: &Sent, hook: &str, delivery: &str) -> Result<Vec<Change>, PluginError> {
        let Some(at) = sent.due else { return Ok(Vec::new()) };
        let key = due_key(at, hook, delivery);
        let found = self.store.read::<Due>(key.clone()).await?;
        Ok(found.map(|found| removed(key, found.version)).into_iter().collect())
    }

    /// Sends what is due for as long as the server goes on.
    pub async fn tell_on(self: Arc<Self>) {
        // Said once, and not every time.
        let mut problem = String::new();
        loop {
            match self.tell_all().await {
                Ok(()) => problem.clear(),
                Err(error) if error.to_string() == problem => {}
                Err(error) => {
                    problem = error.to_string();
                    eprintln!("  ! webhooks: {problem}");
                }
            }
            tokio::select! {
                () = self.news.wake.notified() => {}
                () = sleep(ROUND) => {}
            }
        }
    }

    /// Sends what a request wrote, where nothing goes on after its answer.
    pub async fn tell_now(&self) {
        if self.clock == Clock::Outside
            && self.news.is_there.swap(false, Ordering::Relaxed)
            && let Err(error) = self.tell_written().await
        {
            eprintln!("  ! webhooks: {error}");
        }
    }

    pub async fn tell_all(&self) -> Result<(), PluginError> {
        self.tell_silent().await?;
        self.tell_written().await
    }

    async fn tell_written(&self) -> Result<(), PluginError> {
        let (hooks, pulls) = join(self.tell_due(), self.tell_pulls()).await;
        hooks.and(pulls)
    }

    /// Tells of the runs that nothing is heard of any more. They may still be carried on with, so they stay as they are.
    async fn tell_silent(&self) -> Result<(), PluginError> {
        for (id, going) in self.store.list::<Going>(GOING).await? {
            let known = self.known(&id).await?;
            let mut changes = vec![removed(format!("{GOING}/{id}"), going.version)];
            if let Some(known) = known.filter(|known| known.run.value.state == State::Running) {
                if known.run.value.state() == State::Running {
                    continue;
                }
                let mut run = known.run.value;
                run.why = Some("nothing was heard of it for a minute".into());
                changes.extend(self.news(&known.account, &run, &[Happened::Stopped], &Details::default()).await?);
            }
            self.store.write(changes).await?;
        }
        Ok(())
    }

    /// Sends what is due, up to [`AT_ONCE`] messages.
    async fn tell_due(&self) -> Result<(), PluginError> {
        let now = format!("{:015}", clock() + 1);
        let due = self.store.page::<Due>(DUE, None, AT_ONCE).await?;
        let is_full = due.len() == AT_ONCE;
        let due = due.into_iter().filter(|(name, _)| *name < now);
        let mut all = 0;
        for told in join_all(due.map(|(name, due)| self.deliver(name, due))).await {
            told?;
            all += 1;
        }
        if is_full && all == AT_ONCE {
            self.news.is_there();
        }
        Ok(())
    }

    /// A message as its address takes it.
    async fn worded(&self, hook: &Hook, message: Box<RawValue>) -> Result<String, PluginError> {
        let Some(chat) = &hook.chat else { return Ok(message.get().to_owned()) };
        let plugin =
            self.chats.get(chat).ok_or_else(|| PluginError::invalid(format!("server.yml has no chat {chat} any more")))?;
        Ok(plugin.ask::<Written>(WRITE, &Write { message }).await?.body.to_string())
    }

    /// Sends one message, unless somebody else does.
    async fn deliver(&self, name: String, found: Found<Due>) -> Result<(), PluginError> {
        let Due { account, project, hook: id, delivery } = found.value;
        let was_due = removed(format!("{DUE}/{name}"), found.version);
        let key = format!("{}{delivery}", delivery_group(&id));
        let hook = self.hook(&account, &project, &id).await?;
        let sent = self.store.read::<Sent>(key.clone()).await?;
        let (Some(hook), Some(Found { value: mut sent, version })) = (hook, sent) else {
            self.store.write(vec![was_due]).await?;
            return Ok(());
        };
        let Some(body) = self.body(&sent).await? else {
            (sent.state, sent.due) = (Delivered::Failed, None);
            sent.note(Try { at: clock(), status: None, error: Some("its run was removed".into()) });
            let change = Change { expires: Some(sent.expires), ..changed(key, version, &sent) };
            self.store.write(vec![was_due, change]).await?;
            return Ok(());
        };
        let until = clock() + BUSY;
        sent.due = Some(until);
        let change = Change { expires: Some(sent.expires), ..changed(key.clone(), version, &sent) };
        if !self.store.write(vec![was_due, due(until, [&account, &project, &id], &delivery), change]).await? {
            return Ok(());
        }
        let tried = match self.worded(&hook, body).await {
            Ok(body) => self.news.call(&hook, &sent.event, &body).await,
            Err(error) => Try { at: clock(), status: None, error: Some(error.to_string()) },
        };
        while let Some(Found { value: mut sent, version }) = self.store.read::<Sent>(key.clone()).await? {
            let mut changes = Vec::new();
            if sent.due == Some(until) {
                changes = self.not_due(&sent, &id, &delivery).await?;
                sent.tried(tried.clone());
                changes.extend(sent.due.map(|at| due(at, [&account, &project, &id], &delivery)));
            } else {
                // Somebody wants it sent again already.
                sent.note(tried.clone());
            }
            changes.push(Change { expires: Some(sent.expires), ..changed(key.clone(), version, &sent) });
            if self.store.write(changes).await? {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent() -> Sent {
        let (event, run) = ("e_1".into(), "r_1".into());
        let (state, happened) = (Delivered::Waiting, Happened::Failed);
        Sent { event, happened, run, at: 0, state, due: Some(0), failed: 0, tries: Vec::new(), expires: 0 }
    }

    fn tried(status: Option<u16>) -> Try {
        Try { at: 0, status, error: None }
    }

    #[test]
    fn waits_longer_after_each_try_and_gives_up() {
        let mut sent = sent();
        let mut before = 0;
        for _ in PAUSES {
            sent.tried(tried(Some(500)));
            let pause = sent.due.unwrap() - clock();
            assert!(pause > before && sent.state == Delivered::Waiting);
            before = pause;
        }
        sent.tried(tried(None));
        assert!(sent.due.is_none() && sent.state == Delivered::Failed);
        sent.again(7);
        assert!(sent.due == Some(7) && sent.state == Delivered::Waiting);
        sent.tried(tried(Some(204)));
        assert!(sent.due.is_none() && sent.state == Delivered::Sent && sent.tries.len() == PAUSES.len() + 2);
    }

    #[test]
    fn only_the_last_tries_are_kept() {
        let mut sent = sent();
        for status in 200..250 {
            sent.tried(tried(Some(status)));
        }
        assert!(sent.tries.len() == TRIES && sent.tries[TRIES - 1].status == Some(249));
    }

    #[test]
    fn a_redirect_does_not_count_as_heard() {
        assert!(tried(Some(299)).was_heard());
        for status in [None, Some(199), Some(302), Some(404), Some(500)] {
            assert!(!tried(status).was_heard(), "{status:?}");
        }
    }
}
