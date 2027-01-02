//! CI jobs that prove by themselves which repository they belong to, so that nobody has to keep a key for them.
//!
//! An owner allows a repository. A job of it shows the token of its CI service, and gets a key that is good for a day and stops
//! with the repository.

use everytest_protocol::{
    ErrorCode, PluginError,
    ci::{CHECK, Check, Job},
    storage::Change,
};
use serde::{Deserialize, Serialize};

use crate::{
    accounts::{Accounts, Somebody, now},
    api::{Allow, JobKey, KeyFor, NewJob, Repository, Role},
    http::Refused,
    secret::{hash, random},
    store::{changed, new, removed},
    teams::{account_key, milliseconds},
};

/// What the key of a job begins with.
pub const JOB: &str = "everytest_job_";
/// How long it is good for, in seconds.
const GOOD_FOR: u64 = 24 * 60 * 60;
/// How long a repository is allowed before its first job, in seconds. Until then only its name is known, and somebody else could
/// take that.
const WAITS: u64 = 7 * 24 * 60 * 60;
const LONGEST: usize = 200;

#[derive(Serialize, Deserialize)]
struct Allowed {
    name: String,
    by: String,
    since: u64,
    /// What the service calls it, known from its first job on. If a repository is deleted and somebody else takes its name, the
    /// jobs of that one are refused.
    id: Option<String>,
}

impl Allowed {
    fn until(&self) -> Option<u64> {
        self.id.is_none().then_some(self.since + WAITS)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Running {
    pub account: String,
    pub project: String,
    pub way: String,
    pub repository: String,
    pub id: String,
    ends: u64,
}

fn repository_key(account: &str, way: &str, name: &str) -> String {
    // The services do not tell large letters from small ones.
    format!("repository/{account}/{way}:{}", name.to_ascii_lowercase().replace('/', ":"))
}

fn job_key(id: &str) -> String {
    format!("job/{id}")
}

pub fn is_repository(name: &str) -> bool {
    let is_part = |part: &str| {
        let is_known = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        !part.is_empty() && !matches!(part, "." | "..") && part.chars().all(is_known)
    };
    name.len() <= LONGEST && name.contains('/') && name.split('/').all(is_part)
}

impl Accounts {
    pub async fn repositories(&self, me: &str, account: &str) -> Result<Vec<Repository>, Refused> {
        self.enter(me, account, Role::Member).await?;
        let mut all = Vec::new();
        for (key, allowed) in self.store.list::<Allowed>(&format!("repository/{account}/")).await? {
            let way = key.split(':').next().unwrap_or_default().to_owned();
            let until = allowed.value.until().map(milliseconds);
            let Allowed { name, by, since, .. } = allowed.value;
            let somebody = self.store.read::<Somebody>(format!("person/{by}")).await?;
            let by = somebody.map(|somebody| somebody.value.name).unwrap_or_default();
            all.push(Repository { name, way, by, since: milliseconds(since), until });
        }
        Ok(all)
    }

    /// Lets the jobs of a repository send runs to the projects of an account.
    pub async fn allow(&self, me: &str, account: &str, allow: Allow) -> Result<Repository, Refused> {
        let Allow { name, way } = allow;
        let ways: Vec<_> = self.ci.keys().map(String::as_str).collect();
        let way = match (way, ways.as_slice()) {
            (Some(way), ways) if ways.contains(&way.as_str()) => way,
            (None, [only]) => (*only).to_owned(),
            (_, []) => return Err(Refused::invalid("this server has no `ci` in its server.yml, so it needs a key")),
            (_, ways) => return Err(Refused::invalid(format!("say where the repository is with --at: {}", ways.join(", ")))),
        };
        if !is_repository(&name) {
            return Err(Refused::invalid(format!("{name:?} is no repository, such as acme/shop")));
        }
        let key = repository_key(account, &way, &name);
        loop {
            let entry = self.enter(me, account, Role::Owner).await?;
            let before = self.store.read::<Allowed>(key.clone()).await?;
            let allowed = Allowed { name: name.clone(), by: me.to_owned(), since: now(), id: None };
            let version = before.map(|before| before.version);
            let changes = vec![
                Change { version, ..new(key.clone(), &allowed, allowed.until()) },
                changed(account_key(account), entry.version, &entry.value),
            ];
            if self.store.write(changes).await? {
                let somebody = self.store.read::<Somebody>(format!("person/{me}")).await?;
                let by = somebody.map(|somebody| somebody.value.name).unwrap_or_default();
                let until = allowed.until().map(milliseconds);
                return Ok(Repository { name, way, by, since: milliseconds(allowed.since), until });
            }
        }
    }

    /// Takes that back, wherever a repository of this name is, and answers at which services. Its jobs stop at once.
    pub async fn disallow(&self, me: &str, account: &str, name: &str) -> Result<Vec<String>, Refused> {
        loop {
            self.enter(me, account, Role::Owner).await?;
            // Also at a service that server.yml does not have any more, as it may come back.
            let all = self.store.list::<Allowed>(&format!("repository/{account}/")).await?;
            let those: Vec<_> = all.into_iter().filter(|(_, allowed)| allowed.value.name.eq_ignore_ascii_case(name)).collect();
            let ways = those.iter().map(|(key, _)| key.split(':').next().unwrap_or_default().to_owned()).collect();
            let changes: Vec<_> =
                those.into_iter().map(|(key, allowed)| removed(format!("repository/{account}/{key}"), allowed.version)).collect();
            if changes.is_empty() {
                return Err(Refused::not_found(format!("{account} does not allow {name}")));
            }
            if self.store.write(changes).await? {
                return Ok(ways);
            }
        }
    }

    pub async fn without_repositories(&self, account: &str) -> Result<Vec<Change>, PluginError> {
        let prefix = format!("repository/{account}/");
        let all = self.store.list::<Allowed>(&prefix).await?;
        Ok(all.into_iter().map(|(key, allowed)| removed(format!("{prefix}{key}"), allowed.version)).collect())
    }

    /// Gives a job that shows its token a key for one project.
    pub async fn begin_job(&self, job: NewJob) -> Result<JobKey, Refused> {
        let NewJob { token, project: whole } = job;
        let (account, project) =
            whole.split_once('/').ok_or_else(|| Refused::invalid(format!("{whole:?} is no project, such as acme/shop")))?;
        let audience = self.address.as_str().trim_end_matches('/').to_owned();
        let (way, Job { repository, id }) = self.proven(&Check { token, audience }).await?;
        if !is_repository(&repository) {
            return Err(Refused::invalid(format!("{repository:?} is no repository")));
        }
        let key = repository_key(account, &way, &repository);
        loop {
            // The same answer if there is no such account, as anybody with a repository can ask.
            let allowed = self.store.read::<Allowed>(key.clone()).await?.ok_or_else(|| {
                let at = if self.ci.len() > 1 { format!(" --at {way}") } else { String::new() };
                let how = format!("An owner can change that: everytest cloud allow {repository} --to {account}{at}");
                Refused::forbidden(format!("{account} does not allow the repository {repository}. {how}"))
            })?;
            if allowed.value.id.as_ref().is_some_and(|known| *known != id) {
                let problem = format!("{repository} is not the repository that {account} allowed, but another one with its name");
                return Err(Refused::forbidden(problem));
            }
            if !self.has_project(account, project).await? {
                return Err(Refused::not_found(format!(
                    "there is no project {project} in {account}. The page `Projects and keys` of the server makes one"
                )));
            }
            let secret = format!("{JOB}{}", random()?);
            let ends = now() + GOOD_FOR;
            let running = Running {
                account: account.to_owned(),
                project: project.to_owned(),
                way: way.clone(),
                repository: repository.clone(),
                id: id.clone(),
                ends,
            };
            let known = Allowed { id: Some(id.clone()), ..allowed.value };
            let changes = vec![new(job_key(&hash(&secret)), &running, Some(ends)), changed(key.clone(), allowed.version, &known)];
            if self.store.write(changes).await? {
                return Ok(JobKey { key: secret });
            }
        }
    }

    /// Which repository a token is from, and by which of the services.
    async fn proven(&self, check: &Check) -> Result<(String, Job), Refused> {
        let mut reasons = Vec::new();
        for (way, opened) in &self.ci {
            match opened.ask(CHECK, check).await {
                Ok(job) => return Ok((way.clone(), job)),
                Err(error) if error.code == ErrorCode::Invalid => {
                    if !reasons.contains(&error.message) {
                        reasons.push(error.message);
                    }
                }
                Err(error) => return Err(error.into()),
            }
        }
        if reasons.is_empty() {
            return Err(Refused::invalid("this server has no `ci` in its server.yml, so it needs a key"));
        }
        Err(Refused::unauthorized(reasons.join(", and ")))
    }

    /// What the key of a job is for, if its repository is still allowed.
    pub async fn job(&self, secret: &str) -> Result<KeyFor, Refused> {
        let refused = || Refused::unauthorized("this job has ended, or its repository is not allowed any more");
        let running = self.store.read::<Running>(job_key(&hash(secret))).await?.ok_or_else(refused)?.value;
        let allowed = self.allowed(&running).await?.ok_or_else(refused)?;
        Ok(KeyFor {
            id: None,
            name: allowed.name,
            account: running.account.clone(),
            project: running.project.clone(),
            reads: false,
            ends: milliseconds(running.ends),
            job: Some(running),
        })
    }

    async fn allowed(&self, running: &Running) -> Result<Option<Allowed>, PluginError> {
        let key = repository_key(&running.account, &running.way, &running.repository);
        let allowed = self.store.read::<Allowed>(key).await?.map(|allowed| allowed.value);
        Ok(allowed.filter(|allowed| allowed.id.as_ref() == Some(&running.id)))
    }

    /// Whether the repository of a job is still allowed.
    pub async fn is_allowed(&self, running: &Running) -> Result<bool, PluginError> {
        Ok(self.allowed(running).await?.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_has_an_owner_and_nothing_odd() {
        for name in ["acme/shop", "Acme/shop.js", "group/part/shop_2"] {
            assert!(is_repository(name), "{name}");
        }
        for name in ["", "shop", "acme/", "/shop", "acme//shop", "acme/../shop", "acme/sh op", "acme/*", "acme/shöp"] {
            assert!(!is_repository(name), "{name}");
        }
    }
}
