//! The addresses that a project tells what happens in its runs, and what became of each message.

use everytest_protocol::{PluginError, storage::Change};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    accounts::{Accounts, Somebody, now},
    api::{Deliveries, Delivery, Happened, MadeWebhook, NewWebhook, Role, State, Try, Webhook},
    http::Refused,
    news::{Sent, delivery_group, due},
    projects::{no_project, touched_project},
    public::{NOT_PUBLIC, is_inside},
    runs::clock,
    secret::{random, webhook_secret},
    store::{Found, changed, new, removed},
    teams::milliseconds,
};

/// How many addresses a project can have.
const MOST: usize = 5;
const LONGEST: usize = 2000;

#[derive(Serialize, Deserialize)]
pub struct Hook {
    pub url: Url,
    /// What it wants to hear.
    pub events: Vec<Happened>,
    /// The chat that it is a channel of.
    #[serde(default)]
    pub chat: Option<String>,
    /// The only branch that it hears of.
    #[serde(default)]
    pub branch: Option<String>,
    /// What messages are signed with. It has to be here as it is, as each of them needs it.
    pub secret: String,
    /// The id of who made it.
    by: String,
    made: u64,
}

fn hook_key(account: &str, project: &str, id: &str) -> String {
    format!("hook/{account}/{project}/{id}")
}

fn no_webhook() -> Refused {
    Refused::not_found("there is no such webhook")
}

impl Hook {
    /// Whether it wants to hear this of a run. A chat hears that a branch is red only once.
    pub fn wants(&self, happened: Happened, branch: Option<&str>, previous: Option<State>) -> bool {
        self.events.contains(&happened)
            && self.branch.as_deref().is_none_or(|only| branch == Some(only))
            && !(self.chat.is_some() && happened == Happened::Failed && previous == Some(State::Failed))
    }
}

impl Accounts {
    pub async fn hooks(&self, account: &str, project: &str) -> Result<Vec<(String, Found<Hook>)>, PluginError> {
        self.store.list(&hook_key(account, project, "")).await
    }

    pub async fn hook(&self, account: &str, project: &str, id: &str) -> Result<Option<Hook>, PluginError> {
        Ok(self.store.read(hook_key(account, project, id)).await?.map(|found| found.value))
    }

    pub async fn webhooks(&self, me: &str, account: &str, project: &str) -> Result<Vec<Webhook>, Refused> {
        self.enter(me, account, Role::Owner).await?;
        let mut all = Vec::new();
        for (id, Found { value: hook, .. }) in self.hooks(account, project).await? {
            let last = self.store.page::<Sent>(&delivery_group(&id), None, 1).await?.pop();
            let last = last.map(|(_, sent)| sent.value.state);
            all.push(Webhook { last, ..self.shown_hook(id, hook).await? });
        }
        all.sort_by_key(|hook| hook.made);
        Ok(all)
    }

    async fn shown_hook(&self, id: String, hook: Hook) -> Result<Webhook, PluginError> {
        let Hook { url, events, chat, branch, by, made, .. } = hook;
        let by = self.store.read::<Somebody>(format!("person/{by}")).await?;
        let by = by.map(|somebody| somebody.value.name).unwrap_or_default();
        Ok(Webhook { id, url, events, chat, branch, by, made: milliseconds(made), last: None })
    }

    pub async fn make_webhook(
        &self,
        me: &str,
        account: &str,
        project: &str,
        webhook: NewWebhook,
    ) -> Result<MadeWebhook, Refused> {
        let NewWebhook { url, events, chat, branch } = webhook;
        if url.as_str().len() > LONGEST || !url.username().is_empty() || url.password().is_some() {
            return Err(Refused::invalid(format!("an address has at most {LONGEST} letters, and no name or password in it")));
        }
        if !matches!(url.scheme(), "https" | "http") || url.scheme() == "http" && !self.news.calls_private {
            return Err(Refused::invalid("the address has to begin with https://"));
        }
        if !self.news.calls_private && is_inside(&url) {
            return Err(Refused::invalid(NOT_PUBLIC));
        }
        if let Some(chat) = chat.as_ref().filter(|chat| !self.chats.contains_key(*chat)) {
            return Err(Refused::invalid(format!(
                "this server knows no chat {chat:?}: its owner adds it below `chats` in server.yml"
            )));
        }
        let (all, main): (&[_], _) = match chat {
            Some(_) => (&[Happened::Failed, Happened::Recovered], Some("main".to_owned())),
            None => (&Happened::ALL, None),
        };
        let (events, branch) = (events.unwrap_or_else(|| all.to_vec()), branch.or(main));
        if events.is_empty() {
            return Err(Refused::invalid("a webhook needs at least one event"));
        }
        loop {
            self.enter(me, account, Role::Owner).await?;
            // Writing it too, two that are made at the same moment are counted one after the other.
            let held = touched_project(&self.store, account, project).await?.ok_or_else(|| no_project(account, project))?;
            if self.hooks(account, project).await?.len() >= MOST {
                return Err(Refused::conflict(format!("a project can have {MOST} webhooks. Remove one first")));
            }
            let id = format!("w_{}", &random()?[..22]);
            let secret = webhook_secret()?;
            let hook = Hook {
                url: url.clone(),
                events: events.clone(),
                chat: chat.clone(),
                branch: branch.clone(),
                secret: secret.clone(),
                by: me.to_owned(),
                made: now(),
            };
            if self.store.write(vec![new(hook_key(account, project, &id), &hook, None), held]).await? {
                return Ok(MadeWebhook { secret, about: self.shown_hook(id, hook).await? });
            }
        }
    }

    pub async fn end_webhook(&self, me: &str, account: &str, project: &str, id: &str) -> Result<(), Refused> {
        self.enter(me, account, Role::Owner).await?;
        let key = hook_key(account, project, id);
        // Nobody changes one, so if it is not removed here somebody else did it.
        let found = self.store.read::<Hook>(key.clone()).await?.ok_or_else(no_webhook)?;
        self.store.write(vec![removed(key, found.version)]).await?;
        Ok(())
    }

    /// What removes the webhooks of a project.
    pub async fn without_hooks(&self, account: &str, project: &str) -> Result<Vec<Change>, PluginError> {
        let hooks = self.hooks(account, project).await?;
        Ok(hooks.into_iter().map(|(id, hook)| removed(hook_key(account, project, &id), hook.version)).collect())
    }

    /// What was sent to a webhook, the newest first.
    pub async fn deliveries(
        &self,
        me: &str,
        [account, project, id]: [&str; 3],
        after: Option<&str>,
        limit: usize,
    ) -> Result<Deliveries, Refused> {
        self.enter(me, account, Role::Owner).await?;
        self.hook(account, project, id).await?.ok_or_else(no_webhook)?;
        let mut page = self.store.page::<Sent>(&delivery_group(id), after, limit + 1).await?;
        let more = page.len() > limit;
        page.truncate(limit);
        let next = page.last().filter(|_| more).map(|(id, _)| id.clone());
        let mut deliveries = Vec::new();
        for (id, Found { value: sent, .. }) in page {
            let body = self.body(&sent).await?;
            let Sent { event, happened, run, at, state, due, tries, .. } = sent;
            deliveries.push(Delivery { id, event, happened, run, at, state, next: due, tries, body });
        }
        Ok(Deliveries { deliveries, next })
    }

    /// Sends a message again, with the same id as before.
    pub async fn deliver_again(&self, me: &str, [account, project, id]: [&str; 3], delivery: &str) -> Result<(), Refused> {
        self.enter(me, account, Role::Owner).await?;
        self.hook(account, project, id).await?.ok_or_else(no_webhook)?;
        let key = format!("{}{delivery}", delivery_group(id));
        let none = || Refused::not_found("there is no such message, or it was removed with its run");
        loop {
            let Found { value: mut sent, version } = self.store.read::<Sent>(key.clone()).await?.ok_or_else(none)?;
            self.body(&sent).await?.ok_or_else(none)?;
            let mut changes = self.not_due(&sent, id, delivery).await?;
            let now = clock();
            // Asked twice in the same millisecond, it is due already.
            if sent.due == Some(now) {
                return Ok(());
            }
            sent.again(now);
            changes.push(due(now, [account, project, id], delivery));
            changes.push(Change { expires: Some(sent.expires), ..changed(key.clone(), version, &sent) });
            if self.store.write(changes).await? {
                self.news.is_there();
                return Ok(());
            }
        }
    }
}

impl Try {
    pub fn was_heard(&self) -> bool {
        self.status.is_some_and(|status| (200..300).contains(&status))
    }
}
