//! Tells pull requests how their runs go, through the plugins below `connections`.
//!
//! Only a run whose job proved its repository can do that, and only for pull requests there. For each project and pull request
//! there is one thing to tell, the newest, and one that tells it at a time. So nothing old comes after something new.

use everytest_protocol::{
    ErrorCode, PluginError,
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
    secret::hash,
    store::{Found, changed, new, removed},
};

/// How long whoever tells has for it, in milliseconds. A plugin has a minute to answer.
const BUSY: u64 = 2 * 60_000;
const NEXT: &str = "tell";

/// What a pull request is told of one project.
#[derive(Serialize, Deserialize)]
struct Thread {
    connection: String,
    job: Running,
    pull: String,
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

/// The way to a pull request that is to be told something.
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
        let now = clock();
        let mut thread = Thread {
            connection: connection.to_owned(),
            job: job.clone(),
            pull: pull.to_owned(),
            run: run.id.clone(),
            number: run.number,
            event: event.to_owned(),
            due: Some(now),
            busy: None,
            failed: 0,
            kept: None,
            expires: run.expires(self.keep_runs),
        };
        let Some(Found { value: before, version }) = found else {
            let expires = Some(thread.expires);
            return Ok(vec![new(thread_key(&name), &thread, expires), next(now, &name)]);
        };
        if before.number > run.number {
            return Ok(Vec::new());
        }
        let mut changes = Vec::new();
        // Whoever tells it now sees that there is something newer, and has that told next.
        if before.busy.is_some_and(|until| until > now) {
            (thread.due, thread.busy) = (before.due, before.busy);
        } else if before.due != Some(now) {
            changes.extend(self.not_next(before.due, &name).await?);
            changes.push(next(now, &name));
        }
        thread.kept = before.kept;
        changes.push(Change { expires: Some(thread.expires), ..changed(thread_key(&name), version, &thread) });
        Ok(changes)
    }

    async fn not_next(&self, due: Option<u64>, thread: &str) -> Result<Option<Change>, PluginError> {
        let Some(at) = due else { return Ok(None) };
        let key = next_key(at, thread);
        Ok(self.store.read::<Next>(key.clone()).await?.map(|found| removed(key, found.version)))
    }

    /// Tells what is due, up to [`AT_ONCE`] pull requests.
    pub async fn tell_pulls(&self) -> Result<(), PluginError> {
        if self.connections.is_empty() {
            return Ok(());
        }
        let now = format!("{:015}", clock() + 1);
        let due = self.store.page::<Next>(NEXT, None, AT_ONCE).await?;
        let due = due.into_iter().filter(|(at, _)| *at < now);
        join_all(due.map(|(at, next)| self.tell_one(at, next))).await.into_iter().collect()
    }

    /// Tells one pull request, unless somebody else does.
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
        let connection = self.connections.get(&thread.connection);
        // Its run may be removed since, or its repository not be allowed any more.
        let (Some(body), Some((_, plugin)), true) = (body, connection, self.is_allowed(&thread.job).await?) else {
            (thread.due, thread.busy) = (None, None);
            let change = Change { expires: Some(thread.expires), ..changed(key, version, &thread) };
            self.store.write(vec![was_next, change]).await?;
            return Ok(());
        };
        let until = clock() + BUSY;
        (thread.due, thread.busy) = (Some(until), Some(until));
        let change = Change { expires: Some(thread.expires), ..changed(key.clone(), version, &thread) };
        if !self.store.write(vec![was_next, next(until, &name), change]).await? {
            return Ok(());
        }
        let tell = Tell {
            repository: thread.job.repository.clone(),
            id: thread.job.id.clone(),
            pull: thread.pull,
            project: format!("{}/{}", thread.job.account, thread.job.project),
            message: RawValue::from_string(body.value).map_err(PluginError::internal)?,
            kept: thread.kept,
        };
        let told = plugin.ask::<Told>(TELL, &tell).await;
        if let Err(error) = &told {
            eprintln!("  ! {}: {} cannot be told of {}: {error}", thread.connection, tell.pull, thread.run);
        }
        while let Some(Found { value: mut now, version }) = self.store.read::<Thread>(key.clone()).await? {
            if now.busy != Some(until) {
                break;
            }
            let mut changes: Vec<_> = self.not_next(now.due, &name).await?.into_iter().collect();
            (now.due, now.busy) = (None, None);
            if now.event != thread.event {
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
