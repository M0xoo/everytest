//! Tells pull requests how their runs go, through the plugins below `connections`.
//!
//! Only a run whose job proved its repository can do that, and only for pull requests there. For each project and pull request
//! there is one thing to tell, the newest, and one that tells it at a time. So nothing old comes after something new.
//!
//! What is below `alerts` is told the same way, but only when a branch begins to fail and when it passes again.

use everytest_protocol::{
    ErrorCode, PluginError,
    alert::Alert,
    news::{TELL, Tell, Told},
    storage::Change,
};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};
use url::Url;

use crate::{
    accounts::Accounts,
    api::Happened,
    jobs::Running,
    news::{AT_ONCE, PAUSES, body_key},
    runs::{Kept, clock},
    secret::{hash, uuid},
    store::{Found, Opened, changed, new, removed},
};

/// How long whoever tells has for it, in milliseconds. A plugin has a minute to answer.
const BUSY: u64 = 2 * 60_000;
const NEXT: &str = "tell";

#[derive(Clone, Serialize, Deserialize)]
enum To {
    Pull {
        connection: String,
        job: Running,
        pull: String,
    },
    /// `project` is with its account.
    Alert {
        alert: String,
        project: String,
        branch: String,
        streak: Option<Streak>,
    },
}

/// From the first failure of a branch until the service knows that it passes again.
#[derive(Clone, Serialize, Deserialize)]
struct Streak {
    key: String,
    /// Whether the newest run failed.
    is_open: bool,
    /// Whether the service knows that.
    is_known: bool,
    /// Whether the service was asked to close it, which it may have done.
    again: bool,
}

impl Streak {
    fn new() -> Result<Self, PluginError> {
        Ok(Self { key: uuid().map_err(PluginError::internal)?, is_open: true, is_known: false, again: false })
    }
}

/// What a pull request is told of one project, or an alert of one branch.
#[derive(Serialize, Deserialize)]
struct Thread {
    to: To,
    run: String,
    /// Later runs of an account have a higher one.
    number: u64,
    event: String,
    /// When it is told next.
    due: Option<u64>,
    /// Until when somebody tells it now.
    busy: Option<u64>,
    failed: usize,
    /// What the plugin wants to know the next time.
    kept: Option<Value>,
    expires: u64,
}

/// The way to a thread that is to be told something.
#[derive(Serialize, Deserialize)]
struct Next {
    thread: String,
}

fn thread_key(thread: &str) -> String {
    format!("thread/{thread}")
}

fn next_key(at: u64, thread: &str) -> String {
    format!("{NEXT}/{at:015}:{thread}")
}

fn next(at: u64, thread: &str) -> Change {
    new(next_key(at, thread), &Next { thread: thread.to_owned() }, None)
}

/// Whether the address is of something in the repository. The rest is for the plugin, which knows the service.
fn is_in(pull: &str, repository: &str) -> bool {
    let path = Url::parse(pull).map(|url| url.path().to_ascii_lowercase()).unwrap_or_default();
    path.strip_prefix('/')
        .and_then(|path| path.strip_prefix(&repository.to_ascii_lowercase()))
        .is_some_and(|rest| rest.starts_with('/') && rest.len() > 1)
}

/// What of all that happened a pull request is told.
pub fn is_told(happened: Happened) -> bool {
    matches!(happened, Happened::Started | Happened::Passed | Happened::Failed | Happened::Stopped)
}

impl Accounts {
    /// Who tells the pull request of a run, if anybody does.
    pub fn connection<'a>(&'a self, run: &'a Kept) -> Option<(&'a str, &'a Running, &'a str)> {
        let (job, pull) = (run.job.as_ref()?, run.pull.as_deref()?);
        let (name, _) = self.connections.iter().find(|(_, (ci, _))| *ci == job.way)?;
        is_in(pull, &job.repository).then_some((name, job, pull))
    }

    /// Has the pull request of a run told of an event, to be written with it.
    pub async fn tell_pull(&self, run: &Kept, event: &str) -> Result<Vec<Change>, PluginError> {
        let Some((connection, job, pull)) = self.connection(run) else { return Ok(Vec::new()) };
        let Running { account, project, id, .. } = job;
        let name = hash(&[connection, account, project, id, &pull.to_ascii_lowercase()].join("\n"));
        let found = self.store.read::<Thread>(thread_key(&name)).await?;
        let to = To::Pull { connection: connection.to_owned(), job: job.clone(), pull: pull.to_owned() };
        self.put_newest(&name, found, to, run, event, true).await
    }

    /// The alerts that hear of a run: one of CI, and of the branch itself. What a pull request calls its branch is up to its author.
    pub fn alerts_for(&self, account: &str, run: &Kept) -> Vec<&str> {
        let project = format!("{account}/{}", run.project);
        let is_of_ci = run.pull.is_none() && (run.key.is_some() || run.job.is_some());
        let branch = run.branch.as_deref().filter(|_| is_of_ci);
        let its = self.alerts.iter().filter(|(_, (watched, _))| branch.is_some_and(|branch| watched.is_for(&project, branch)));
        its.map(|(name, _)| name.as_str()).collect()
    }

    /// Has an alert told how a run ended, if that is news, to be written with it.
    pub async fn tell_alert(
        &self,
        alert: &str,
        account: &str,
        run: &Kept,
        event: &str,
        has_failed: bool,
    ) -> Result<Vec<Change>, PluginError> {
        let (project, branch) = (format!("{account}/{}", run.project), run.branch.clone().unwrap_or_default());
        let name = hash(&["alert", alert, &project, &branch].join("\n"));
        let found = self.store.read::<Thread>(thread_key(&name)).await?;
        let before = found.as_ref().and_then(|found| match &found.value.to {
            To::Alert { streak, .. } => streak.clone(),
            To::Pull { .. } => None,
        });
        let (streak, is_news) = match before {
            None if has_failed => (Some(Streak::new()?), true),
            None => (None, false),
            Some(streak) => {
                let is_known = streak.is_known && streak.is_open == has_failed;
                (Some(Streak { is_open: has_failed, is_known, ..streak }), !is_known)
            }
        };
        let to = To::Alert { alert: alert.to_owned(), project, branch, streak };
        self.put_newest(&name, found, to, run, event, is_news).await
    }

    /// Makes an event the newest of a thread, and has it told if it is news.
    async fn put_newest(
        &self,
        name: &str,
        found: Option<Found<Thread>>,
        to: To,
        run: &Kept,
        event: &str,
        is_news: bool,
    ) -> Result<Vec<Change>, PluginError> {
        let now = clock();
        let mut thread = Thread {
            to,
            run: run.id.clone(),
            number: run.number,
            event: event.to_owned(),
            due: is_news.then_some(now),
            busy: None,
            failed: 0,
            kept: None,
            expires: run.expires(self.keep_runs),
        };
        let Some(Found { value: before, version }) = found else {
            let expires = Some(thread.expires);
            let mut changes = vec![new(thread_key(name), &thread, expires)];
            changes.extend(thread.due.map(|at| next(at, name)));
            return Ok(changes);
        };
        if before.number > run.number {
            return Ok(Vec::new());
        }
        let mut changes = Vec::new();
        // Whoever tells it now sees that there is something newer, and has that told next.
        if before.busy.is_some_and(|until| until > now) {
            (thread.due, thread.busy) = (before.due, before.busy);
        } else if before.due != thread.due {
            changes.extend(self.not_next(before.due, name).await?);
            changes.extend(thread.due.map(|at| next(at, name)));
        }
        thread.kept = before.kept;
        changes.push(Change { expires: Some(thread.expires), ..changed(thread_key(name), version, &thread) });
        Ok(changes)
    }

    async fn not_next(&self, due: Option<u64>, thread: &str) -> Result<Option<Change>, PluginError> {
        let Some(at) = due else { return Ok(None) };
        let key = next_key(at, thread);
        Ok(self.store.read::<Next>(key.clone()).await?.map(|found| removed(key, found.version)))
    }

    /// Tells what is due, up to [`AT_ONCE`] threads.
    pub async fn tell_pulls(&self) -> Result<(), PluginError> {
        if self.connections.is_empty() && self.alerts.is_empty() {
            return Ok(());
        }
        let now = format!("{:015}", clock() + 1);
        let due = self.store.page::<Next>(NEXT, None, AT_ONCE).await?;
        let due = due.into_iter().filter(|(at, _)| *at < now);
        join_all(due.map(|(at, next)| self.tell_one(at, next))).await.into_iter().collect()
    }

    /// Who tells a thread, unless it is not to be told any more: its repository may not be allowed since.
    async fn who_tells(&self, to: &To) -> Result<Option<&Opened>, PluginError> {
        Ok(match to {
            To::Pull { connection, job, .. } => match self.connections.get(connection) {
                Some((_, plugin)) if self.is_allowed(job).await? => Some(plugin),
                _ => None,
            },
            To::Alert { alert, project, branch, .. } => {
                self.alerts.get(alert).filter(|(watched, _)| watched.is_for(project, branch)).map(|(_, plugin)| plugin)
            }
        })
    }

    /// Tells one thread, unless somebody else does.
    async fn tell_one(&self, at: String, found: Found<Next>) -> Result<(), PluginError> {
        let (name, was_next) = (found.value.thread, removed(format!("{NEXT}/{at}"), found.version));
        let key = thread_key(&name);
        let thread = self.store.read::<Thread>(key.clone()).await?;
        let Some(Found { value: mut thread, version }) =
            thread.filter(|thread| thread.value.due.is_some_and(|due| next_key(due, &name) == was_next.key))
        else {
            self.store.write(vec![was_next]).await?;
            return Ok(());
        };
        let body = self.store.read::<String>(body_key(&thread.run, &thread.event)).await?;
        // Its run may be removed since.
        let (Some(body), Some(plugin)) = (body, self.who_tells(&thread.to).await?) else {
            (thread.due, thread.busy) = (None, None);
            let change = Change { expires: Some(thread.expires), ..changed(key, version, &thread) };
            self.store.write(vec![was_next, change]).await?;
            return Ok(());
        };
        let until = clock() + BUSY;
        (thread.due, thread.busy) = (Some(until), Some(until));
        if let To::Alert { streak: Some(streak), .. } = &mut thread.to {
            streak.again |= !streak.is_open;
        }
        let change = Change { expires: Some(thread.expires), ..changed(key.clone(), version, &thread) };
        if !self.store.write(vec![was_next, next(until, &name), change]).await? {
            return Ok(());
        }
        let message = RawValue::from_string(body.value).map_err(PluginError::internal)?;
        let kept = thread.kept;
        let (told, whom) = match &thread.to {
            To::Pull { connection, job, pull } => {
                let (repository, id) = (job.repository.clone(), job.id.clone());
                let project = format!("{}/{}", job.account, job.project);
                let tell = Tell { repository, id, pull: pull.clone(), project, message, kept };
                (plugin.ask::<Told>(TELL, &tell).await, format!("{connection}: {pull}"))
            }
            To::Alert { alert, project, branch, streak } => {
                let Some(Streak { key, is_open, again, .. }) = streak.clone() else { return Ok(()) };
                let tell = Alert { key, is_open, again, message, kept };
                (plugin.ask::<Told>(TELL, &tell).await, format!("{alert}: {project} on {branch}"))
            }
        };
        if let Err(error) = &told {
            eprintln!("  ! {whom} cannot be told of {}: {error}", thread.run);
        }
        while let Some(Found { value: mut now, version }) = self.store.read::<Thread>(key.clone()).await? {
            if now.busy != Some(until) {
                break;
            }
            let mut changes: Vec<_> = self.not_next(now.due, &name).await?.into_iter().collect();
            (now.due, now.busy) = (None, None);
            let mut is_over = false;
            if let (Ok(_), To::Alert { streak: Some(sent), .. }, To::Alert { streak: now @ Some(_), .. }) =
                (&told, &thread.to, &mut now.to)
            {
                let is_open = now.as_ref().is_some_and(|streak| streak.is_open);
                is_over = !sent.is_open;
                *now = match (is_open, is_over) {
                    (true, true) => Some(Streak::new()?),
                    (true, false) => Some(Streak { is_known: true, again: false, ..sent.clone() }),
                    (false, true) => None,
                    (false, false) => now.take(),
                };
            }
            let is_news = match &now.to {
                To::Pull { .. } => true,
                To::Alert { streak, .. } => streak.as_ref().is_some_and(|streak| !streak.is_known),
            };
            if now.event != thread.event && is_news {
                now.due = Some(clock());
            } else if let Err(error) = &told
                && error.code != ErrorCode::Invalid
                && let Some(pause) = PAUSES.get(now.failed)
            {
                now.failed += 1;
                now.due = Some(clock() + pause);
            }
            if let Ok(Told { kept: Some(kept) }) = &told {
                now.kept = Some(kept.clone());
            }
            if is_over {
                now.kept = None;
            }
            changes.extend(now.due.map(|at| next(at, &name)));
            changes.push(Change { expires: Some(now.expires), ..changed(key.clone(), version, &now) });
            if self.store.write(changes).await? {
                if now.event != thread.event {
                    self.news.is_there();
                }
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pull_request_is_below_its_repository() {
        for pull in [
            "https://github.com/acme/shop/pull/3",
            "https://github.com/Acme/Shop/pull/3",
            "https://git.acme.com/acme/shop/-/merge_requests/3",
        ] {
            assert!(is_in(pull, "acme/shop"), "{pull}");
        }
        for pull in [
            "",
            "acme/shop/pull/3",
            "https://github.com/acme/shopping/pull/3",
            "https://github.com/acme/shop/",
            "https://github.com/acme/shop/../blog/pull/3",
            "https://github.com/?/acme/shop/pull/3",
        ] {
            assert!(!is_in(pull, "acme/shop"), "{pull}");
        }
    }
}
