//! The projects of an account, and the keys for what cannot sign in: a CI system, or an agent on a server.
//!
//! Making a key also writes the entries of its account and its project. So a key cannot outlive a member who is taken out, or a
//! project that is deleted, at the same moment.

use everytest_protocol::{PluginError, storage::Change};
use serde::{Deserialize, Serialize};

use crate::{
    accounts::{Accounts, Somebody, now},
    api::{Key, KeyFor, MadeKey, NewKey, NewProject, Project, ProjectChange, Role},
    http::Refused,
    secret::{hash, random},
    store::{Found, Store, changed, new, removed},
    teams::{LONGEST, account_key, is_short, milliseconds},
};

/// What a key begins with, so that people and scanners recognise one that got lost.
pub const KEY: &str = "everytest_key_";
/// How long a key is good for if nothing else is said, in seconds.
const GOOD_FOR: u64 = 90 * 24 * 60 * 60;
/// How far the last use of a key may be behind, so that not every request writes.
const BEHIND: u64 = 60;

#[derive(Serialize, Deserialize)]
struct Kept {
    minutes: Option<u32>,
    #[serde(default = "yes")]
    keeps_files: bool,
}

fn yes() -> bool {
    true
}

impl Kept {
    fn project(&self, id: String) -> Project {
        Project { id, minutes: self.minutes, keeps_files: self.keeps_files }
    }
}

#[derive(Serialize, Deserialize)]
pub struct KeptKey {
    name: String,
    project: String,
    /// The id of who made it.
    pub by: String,
    made: u64,
    ends: u64,
    minutes: Option<u32>,
    #[serde(default)]
    reads: bool,
}

/// The way from a key to the account that it is kept under.
#[derive(Serialize, Deserialize)]
struct Under {
    account: String,
}

#[derive(Serialize, Deserialize)]
struct Used {
    last: u64,
}

fn project_key(account: &str, project: &str) -> String {
    format!("project/{account}/{project}")
}

fn key_key(account: &str, id: &str) -> String {
    format!("key/{account}/{id}")
}

fn under_key(id: &str) -> String {
    format!("under/{id}")
}

fn used_key(id: &str) -> String {
    format!("used/{id}")
}

pub fn no_project(account: &str, project: &str) -> Refused {
    Refused::not_found(format!("there is no project {project} in {account}"))
}

/// What writes a project again as it is, so that whatever is written with it fails if the project is deleted by then.
pub async fn touched_project(store: &Store, account: &str, project: &str) -> Result<Option<Change>, PluginError> {
    let kept = store.read::<Kept>(project_key(account, project)).await?;
    Ok(kept.map(|kept| changed(project_key(account, project), kept.version, &kept.value)))
}

impl Accounts {
    pub async fn projects(&self, me: &str, account: &str) -> Result<Vec<Project>, Refused> {
        self.enter(me, account, Role::Viewer).await?;
        let projects = self.store.list::<Kept>(&project_key(account, "")).await?;
        Ok(projects.into_iter().map(|(id, project)| project.value.project(id)).collect())
    }

    pub async fn has_project(&self, account: &str, id: &str) -> Result<bool, PluginError> {
        Ok(self.store.read::<Kept>(project_key(account, id)).await?.is_some())
    }

    /// How many minutes a month a project may use, if that was said.
    pub async fn project_limit(&self, account: &str, id: &str) -> Result<Option<u32>, PluginError> {
        Ok(self.store.read::<Kept>(project_key(account, id)).await?.and_then(|project| project.value.minutes))
    }

    /// Whether the server may keep the files of a project for its next run.
    pub async fn keeps_files(&self, account: &str, id: &str) -> Result<bool, PluginError> {
        Ok(self.store.read::<Kept>(project_key(account, id)).await?.is_some_and(|project| project.value.keeps_files))
    }

    pub async fn key_limit(&self, account: &str, id: &str) -> Result<Option<u32>, PluginError> {
        Ok(self.store.read::<KeptKey>(key_key(account, id)).await?.and_then(|key| key.value.minutes))
    }

    pub async fn make_project(&self, me: &str, account: &str, project: NewProject) -> Result<Project, Refused> {
        let NewProject { id } = project;
        if !is_short(&id) {
            let rule = format!("a name has small letters, digits and -, and at most {LONGEST} of them");
            return Err(Refused::invalid(format!("a project cannot be called {id:?}: {rule}")));
        }
        loop {
            let found = self.enter(me, account, Role::Member).await?;
            if self.store.read::<Kept>(project_key(account, &id)).await?.is_some() {
                return Err(Refused::conflict(format!("{account} has a project {id} already")));
            }
            let project = Kept { minutes: None, keeps_files: true };
            let changes =
                vec![new(project_key(account, &id), &project, None), changed(account_key(account), found.version, &found.value)];
            if self.store.write(changes).await? {
                return Ok(project.project(id));
            }
        }
    }

    pub async fn change_project(&self, me: &str, account: &str, id: &str, change: ProjectChange) -> Result<Project, Refused> {
        loop {
            self.enter(me, account, Role::Owner).await?;
            let key = project_key(account, id);
            let project = self.store.read::<Kept>(key.clone()).await?.ok_or_else(|| no_project(account, id))?;
            let kept = Kept {
                minutes: change.minutes.unwrap_or(project.value.minutes),
                keeps_files: change.keeps_files.unwrap_or(project.value.keeps_files),
            };
            if self.store.write(vec![changed(key, project.version, &kept)]).await? {
                if !kept.keeps_files {
                    self.forget_packs(account, Some(id)).await?;
                }
                return Ok(kept.project(id.to_owned()));
            }
        }
    }

    /// Removes a project, its keys, its webhooks and its runs.
    pub async fn end_project(&self, me: &str, account: &str, id: &str) -> Result<(), Refused> {
        loop {
            let found = self.enter(me, account, Role::Owner).await?;
            let held = changed(account_key(account), found.version, &found.value);
            let key = project_key(account, id);
            let project = self.store.read::<Kept>(key.clone()).await?.ok_or_else(|| no_project(account, id))?;
            let last = vec![removed(key, project.version)];
            let mut others = self.without_keys(account, |key| key.project == id).await?;
            others.extend(self.without_hooks(account, id).await?);
            // Before the project, as one with the same name may come after it. A run that begins now makes the write fail.
            self.forget_runs(account, Some(id)).await?;
            if self.store.remove(others, last, held).await? {
                return Ok(());
            }
        }
    }

    /// What removes all projects, webhooks and keys of an account.
    pub async fn without_projects(&self, account: &str) -> Result<Vec<Change>, PluginError> {
        let projects = self.store.list::<Kept>(&project_key(account, "")).await?;
        let mut changes = Vec::new();
        for (id, project) in projects {
            changes.push(removed(project_key(account, &id), project.version));
            changes.extend(self.without_hooks(account, &id).await?);
        }
        changes.extend(self.without_keys(account, |_| true).await?);
        Ok(changes)
    }

    /// What removes the keys of an account that `is_meant` picks.
    pub async fn without_keys(&self, account: &str, is_meant: impl Fn(&KeptKey) -> bool) -> Result<Vec<Change>, PluginError> {
        let mut changes = Vec::new();
        for (id, key) in self.store.list::<KeptKey>(&key_key(account, "")).await? {
            if is_meant(&key.value) {
                changes.extend(self.without_key(account, &id, key.version).await?);
            }
        }
        Ok(changes)
    }

    async fn without_key(&self, account: &str, id: &str, version: u64) -> Result<Vec<Change>, PluginError> {
        let mut changes = vec![removed(key_key(account, id), version)];
        if let Some(under) = self.store.read::<Under>(under_key(id)).await? {
            changes.push(removed(under_key(id), under.version));
        }
        if let Some(used) = self.store.read::<Used>(used_key(id)).await? {
            changes.push(removed(used_key(id), used.version));
        }
        Ok(changes)
    }

    pub async fn keys(&self, me: &str, account: &str) -> Result<Vec<Key>, Refused> {
        self.enter(me, account, Role::Member).await?;
        Ok(self.keys_of(account).await?.into_iter().map(|(_, key)| key).collect())
    }

    /// The keys of an account, oldest first, each with the id of who made it.
    pub async fn keys_of(&self, account: &str) -> Result<Vec<(String, Key)>, PluginError> {
        let used = self.minutes_of_keys(account).await?;
        let mut keys = Vec::new();
        for (id, Found { value: key, .. }) in self.store.list::<KeptKey>(&key_key(account, "")).await? {
            let somebody = self.store.read::<Somebody>(format!("person/{}", key.by)).await?;
            let minutes = used.get(&id).copied().unwrap_or_default();
            let last = self.store.read::<Used>(used_key(&id)).await?.map(|used| milliseconds(used.value.last));
            let name = somebody.map(|somebody| somebody.value.name).unwrap_or_default();
            keys.push((key.by.clone(), shown(id, key, name, last, minutes)));
        }
        keys.sort_by(|(_, a), (_, b)| (a.made, &a.name).cmp(&(b.made, &b.name)));
        Ok(keys)
    }

    pub async fn make_key(&self, me: &str, account: &str, key: NewKey) -> Result<MadeKey, Refused> {
        let NewKey { name, project, reads, minutes, ends } = key;
        let name = name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 60 {
            return Err(Refused::invalid("a key needs a name of at most 60 letters, such as the place where it is used"));
        }
        let made = now();
        let ends = ends.map_or(made + GOOD_FOR, |ends| ends / 1000);
        if ends <= made {
            return Err(Refused::invalid("the end of the key has to be later than now"));
        }
        if reads && minutes.is_some() {
            return Err(Refused::invalid("a key that only reads runs nothing, so it cannot have minutes"));
        }
        loop {
            let entry = self.enter(me, account, Role::Member).await?;
            let its = self.store.read::<Kept>(project_key(account, &project)).await?;
            let its = its.ok_or_else(|| no_project(account, &project))?;
            let secret = format!("{KEY}{}", random()?);
            let id = hash(&secret);
            let key = KeptKey { name: name.clone(), project: project.clone(), by: me.to_owned(), made, ends, minutes, reads };
            let changes = vec![
                new(key_key(account, &id), &key, Some(ends)),
                new(under_key(&id), &Under { account: account.to_owned() }, Some(ends)),
                changed(account_key(account), entry.version, &entry.value),
                changed(project_key(account, &project), its.version, &its.value),
            ];
            if self.store.write(changes).await? {
                let somebody = self.store.read::<Somebody>(format!("person/{me}")).await?;
                let by = somebody.map(|somebody| somebody.value.name).unwrap_or_default();
                return Ok(MadeKey { key: secret, about: shown(id, key, by, None, 0) });
            }
        }
    }

    /// Ends a key. Members can do it with those that they made, and owners with all.
    pub async fn withdraw(&self, me: &str, account: &str, id: &str) -> Result<(), Refused> {
        loop {
            self.enter(me, account, Role::Member).await?;
            let key = self.store.read::<KeptKey>(key_key(account, id)).await?;
            let key = key.ok_or_else(|| Refused::not_found("there is no such key, or it has ended"))?;
            if key.value.by != me {
                self.enter(me, account, Role::Owner).await?;
            }
            if self.store.write(self.without_key(account, id, key.version).await?).await? {
                return Ok(());
            }
        }
    }

    /// Whether nobody withdrew the key with this id, and it has not ended.
    pub async fn is_key(&self, account: &str, id: &str) -> Result<bool, PluginError> {
        Ok(self.store.read::<KeptKey>(key_key(account, id)).await?.is_some())
    }

    /// What a key is for, if it is still good.
    pub async fn key(&self, secret: &str) -> Result<KeyFor, Refused> {
        let refused = || Refused::unauthorized("this key is wrong, has ended or was withdrawn");
        let id = hash(secret);
        let account = self.store.read::<Under>(under_key(&id)).await?.ok_or_else(refused)?.value.account;
        let key = self.store.read::<KeptKey>(key_key(&account, &id)).await?.ok_or_else(refused)?.value;
        let used = self.store.read::<Used>(used_key(&id)).await?;
        let now = Used { last: now() };
        // If it is not written, somebody else has just used the key.
        match used {
            None => {
                self.store.write(vec![new(used_key(&id), &now, Some(key.ends))]).await?;
            }
            Some(used) if used.value.last + BEHIND <= now.last => {
                let change = Change { expires: Some(key.ends), ..changed(used_key(&id), used.version, &now) };
                self.store.write(vec![change]).await?;
            }
            Some(_) => {}
        }
        let KeptKey { name, project, reads, ends, .. } = key;
        Ok(KeyFor { id: Some(id), job: None, name, account, project, reads, ends: milliseconds(ends) })
    }
}

fn shown(id: String, key: KeptKey, by: String, last: Option<u64>, used: u32) -> Key {
    let KeptKey { name, project, made, ends, minutes, reads, .. } = key;
    Key { id, name, project, reads, minutes, used, by, made: milliseconds(made), ends: milliseconds(ends), last }
}
