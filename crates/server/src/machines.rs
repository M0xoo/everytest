//! Gives machines to the runs that wait for one, and takes them back.
//!
//! One loop does all of it, in the order in which the runs came. What it decides is written before a machine starts, so a server
//! that stops in between finds out later what is on, and ends what no run has.

use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::Duration,
};

use everytest_engine::{Error, Result as Started};
use everytest_protocol::{
    PluginError,
    machines::{KIND, LIST, OFFER, Offer, START, STOP, Start, Stop, Stopped},
    store::Change,
};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize, de::IgnoredAny};
use tokio::{sync::Notify, time::timeout};

use crate::{
    accounts::{Accounts, now},
    api::{Bounds, Role, Share, State, Use},
    config::Chosen,
    http::Refused,
    limits::{Going, Left, Month, Part, Spent, Used, left, millionths, minutes, most},
    runs::{Kept, Known, SILENCE, clock},
    shells::Shells,
    store::{Found, Opened, changed, new, removed},
    teams::milliseconds,
};

/// What the names of all entries of runs begin with that wait.
const WAITING: &str = "waiting/";
/// How often the loop looks, if nothing wakes it.
const PAUSE: Duration = Duration::from_secs(1);
/// After how many times it also looks for machines that no run has.
const ROUNDS: u32 = 60;
/// How long somebody may take to answer who is told about the budget.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often a write is tried that others are faster than.
const TRIES: usize = 20;

pub struct Machines {
    pub opened: Opened,
    pub offer: Offer,
    /// Something ended, or came.
    pub news: Notify,
    pub shells: Shells,
}

impl Machines {
    pub async fn open(chosen: Chosen, directory: &std::path::Path) -> Started<Self> {
        let name = chosen.plugin.clone();
        let opened = Opened::open(chosen, KIND, directory).await?;
        let offer = opened.ask::<Offer>(OFFER, &()).await;
        let offer = offer.map_err(|error| Error::Setup(format!("the plugin {name} does not say what it has: {error}")))?;
        Ok(Self { opened, offer, news: Notify::new(), shells: Shells::default() })
    }
}

/// A run that waits for a machine.
#[derive(Serialize, Deserialize)]
struct Waiting {}

/// What becomes of a run that waits.
enum Answer {
    Begin {
        going: Going,
        version: Option<u64>,
        used: Used,
    },
    /// It may begin later.
    Wait {
        why: String,
        is_for_all: bool,
    },
    /// It never will.
    Refuse {
        why: String,
        is_broke: bool,
    },
}

fn waiting_key(started: u64, id: &str) -> String {
    format!("{WAITING}{started:015}/{id}")
}

fn spent_key(month: Month) -> String {
    format!("spent/{}", month.key())
}

fn put<T: Serialize>(key: String, version: Option<u64>, value: &T, expires: u64) -> Change {
    Change { version, ..new(key, value, Some(expires)) }
}

impl Accounts {
    /// What lets a run wait on for a minute, or begin to.
    pub async fn waits(&self, run: &Kept) -> Result<Change, PluginError> {
        let key = waiting_key(run.started, &run.id);
        let version = self.store.read::<Waiting>(key.clone()).await?.map(|waiting| waiting.version);
        Ok(put(key, version, &Waiting {}, now() + SILENCE / 1000))
    }

    /// Goes on as long as the server does.
    pub async fn tend(self: Arc<Self>) {
        let Some(machines) = &self.machines else { return };
        let mut round = 0;
        // Said once, and not every second.
        let mut problem = String::new();
        loop {
            let tended = async {
                if round % ROUNDS == 0 {
                    self.end_lost(machines).await?;
                }
                self.end_over(machines).await?;
                self.begin_waiting(machines).await
            };
            match tended.await {
                Ok(()) => problem.clear(),
                Err(error) if error.to_string() == problem => {}
                Err(error) => {
                    problem = error.to_string();
                    eprintln!("  ! machines: {problem}");
                }
            }
            round += 1;
            let _ = timeout(PAUSE, machines.news.notified()).await;
        }
    }

    async fn spent(&self, month: Month) -> Result<(Option<u64>, Spent), PluginError> {
        let found = self.store.read::<Spent>(spent_key(month)).await?;
        Ok(found.map_or_else(|| (None, Spent::default()), |found| (Some(found.version), found.value)))
    }

    async fn used(&self, key: String) -> Result<(Option<u64>, Used), PluginError> {
        let found = self.store.read::<Used>(key).await?;
        Ok(found.map_or_else(|| (None, Used::default()), |found| (Some(found.version), found.value)))
    }

    /// Ends the machines that are on for no run, as after the server stopped at a bad moment.
    async fn end_lost(&self, machines: &Machines) -> Result<(), PluginError> {
        // In this order, as a run is written down before its machine starts.
        let on: Vec<String> = machines.opened.ask(LIST, &()).await?;
        let month = Month::at(now());
        let (now, before) = (self.spent(month).await?.1, self.spent(month.before()).await?.1);
        for name in on.into_iter().filter(|name| !now.going.contains_key(name) && !before.going.contains_key(name)) {
            machines.opened.ask::<Stopped>(STOP, &Stop { name }).await?;
        }
        Ok(())
    }

    /// Ends the machines of the runs that are over.
    async fn end_over(&self, machines: &Machines) -> Result<(), PluginError> {
        let this = Month::at(now());
        for month in [this.before(), this] {
            let going = self.spent(month).await?.1.going;
            let ended = join_all(going.iter().map(|(id, going)| self.stop_if_over(machines, id, going))).await;
            // One after the other, as all of them write the same entry.
            for ((id, going), ended) in going.iter().zip(ended) {
                if let Some((took, cost)) = ended? {
                    self.settle(month, id, going, took, cost).await?;
                }
            }
        }
        Ok(())
    }

    /// Ends the machine of a run that is over. Answers how many minutes it had it, and what that cost.
    async fn stop_if_over(&self, machines: &Machines, id: &str, going: &Going) -> Result<Option<(u32, u64)>, PluginError> {
        let deadline = going.since + milliseconds(u64::from(going.minutes) * 60);
        let run = self.known(id).await?.map(|known| known.run.value);
        let state = run.as_ref().map(Kept::state);
        if state == Some(State::Running) && clock() < deadline {
            return Ok(None);
        }
        let name = id.to_owned();
        let Stopped { cost } = machines.opened.ask(STOP, &Stop { name }).await?;
        let took = match (&run, state) {
            // Its machine never came.
            (_, Some(State::Refused)) => 0,
            (Some(run), Some(State::Passed | State::Failed)) => minutes(going.since, run.heard).min(going.minutes),
            _ => minutes(going.since, clock()).min(going.minutes),
        };
        Ok(Some((took, cost.map_or_else(|| most(&machines.offer, took), millionths))))
    }

    /// Counts what a run used, and gives back what was set aside for it.
    async fn settle(&self, month: Month, id: &str, going: &Going, took: u32, cost: u64) -> Result<(), PluginError> {
        for _ in 0..TRIES {
            let (version, mut spent) = self.spent(month).await?;
            if spent.going.remove(id).is_none() {
                return Ok(());
            }
            spent.cost += cost;
            let news = spent.news(self.limits.budget, false);
            spent.told = news.unwrap_or(spent.told);
            let known = self.known(id).await?;
            let (used_version, mut used) = self.used(going.used.clone()).await?;
            used.end(id, took, known.is_some());
            let mut changes = vec![
                put(spent_key(month), version, &spent, month.forgotten()),
                put(going.used.clone(), used_version, &used, month.forgotten()),
            ];
            if let Some(Known { key, run: Found { value: mut run, version }, .. }) = known {
                if run.state == State::Running {
                    let whole = going.minutes == self.limits.longest;
                    let its = if whole { "one run may take" } else { "were left this month" };
                    run.why = Some(if run.state() == State::Stopped {
                        "nothing was heard of it for a minute".into()
                    } else {
                        format!("it was not done after the {} min that {its}", going.minutes)
                    });
                    run.state = State::Stopped;
                }
                run.is_on = false;
                changes.push(Change { expires: Some(run.expires(self.keep_runs)), ..changed(key, version, &run) });
            }
            if self.store.write(changes).await? {
                self.tell(month, news);
                return Ok(());
            }
        }
        Ok(())
    }

    /// Starts machines for those that wait, the first one first.
    async fn begin_waiting(self: &Arc<Self>, machines: &Machines) -> Result<(), PluginError> {
        // Who came later than somebody of the same account who has to wait, or than somebody who waits for what all share.
        let mut blocked = HashSet::new();
        let mut full = None;
        for (place, waiting) in self.store.list::<Waiting>(WAITING).await? {
            let id = place.split_once('/').map_or(place.as_str(), |(_, id)| id);
            let known = self.known(id).await?.filter(|known| known.run.value.state() == State::Waiting);
            let Some(Known { account, key, run: Found { value: mut run, version }, .. }) = known else {
                self.store.write(vec![removed(format!("{WAITING}{place}"), waiting.version)]).await?;
                continue;
            };
            if blocked.contains(&account) {
                continue;
            }
            let month = Month::at(now());
            let (spent_version, mut spent) = self.spent(month).await?;
            let answer = match &full {
                Some(why) => Answer::Wait { why: String::clone(why), is_for_all: true },
                None => self.decide(machines, month, &account, &run, &spent).await?,
            };
            let mut changes = Vec::new();
            let mut news = None;
            let mut minutes = None;
            match answer {
                Answer::Begin { going, version, used } => {
                    minutes = Some(going.minutes);
                    (run.state, run.is_on, run.why) = (State::Running, true, None);
                    changes.push(put(going.used.clone(), version, &used, month.forgotten()));
                    spent.going.insert(run.id.clone(), going);
                    changes.push(put(spent_key(month), spent_version, &spent, month.forgotten()));
                }
                Answer::Wait { why, is_for_all } => {
                    blocked.insert(account);
                    full = full.or_else(|| is_for_all.then(|| why.clone()));
                    if run.why.replace(why.clone()) == Some(why) {
                        continue;
                    }
                }
                Answer::Refuse { why, is_broke } => {
                    (run.state, run.why) = (State::Refused, Some(why));
                    news = spent.news(self.limits.budget, is_broke).filter(|_| is_broke);
                    if let Some(told) = news {
                        spent.told = told;
                        changes.push(put(spent_key(month), spent_version, &spent, month.forgotten()));
                    }
                }
            }
            changes.push(Change { expires: Some(run.expires(self.keep_runs)), ..changed(key, version, &run) });
            if run.state != State::Waiting {
                changes.push(removed(format!("{WAITING}{place}"), waiting.version));
            }
            // Before others see that it has one.
            let starting = minutes.map(|_| machines.shells.starting(&run.id));
            if !self.store.write(changes).await? {
                // Something was faster. All is looked at again at once, so that nobody who came later goes first.
                machines.news.notify_one();
                return Ok(());
            }
            self.tell(month, news);
            if let (Some(minutes), Some(starting)) = (minutes, starting) {
                let start = Arc::clone(self).start(run.id, minutes);
                tokio::spawn(async move {
                    start.await;
                    drop(starting);
                });
            }
        }
        Ok(())
    }

    async fn decide(
        &self,
        machines: &Machines,
        month: Month,
        account: &str,
        run: &Kept,
        spent: &Spent,
    ) -> Result<Answer, PluginError> {
        let wait = |why: String, is_for_all| Ok(Answer::Wait { why, is_for_all });
        let refuse = |why: String, is_broke| Ok(Answer::Refuse { why, is_broke });
        let Some((purse, is_proven)) = self.purse(account).await? else {
            return refuse(format!("there is no {account} any more"), false);
        };
        let key = used_key(&purse, month);
        let (version, mut used) = self.used(key.clone()).await?;
        let again = format!("They start again on 1 {}", month.next().name());
        let instead = "Until then, run it on your own computer, or on a machine of yours with --on";

        let of = self.limits.of(is_proven);
        let held = used.sum(|_| true).1;
        let its_project = used.sum(|part| part.project == run.project);
        let its_key = used.sum(|part| part.key.is_some() && part.key == run.key);
        let key_limit = match &run.key {
            Some(id) => self.key_limit(account, id).await?,
            None => None,
        };
        let project_limit = self.project_limit(account, &run.project).await?;
        let mut granted = self.limits.longest;
        let who = [
            (of, (used.minutes, held), account.to_owned()),
            (project_limit, its_project, format!("the project {}", run.project)),
            (key_limit, its_key, "this key".to_owned()),
        ];
        for (limit, taken, who) in who {
            match left(limit, taken, granted) {
                Left::Some(minutes) => granted = minutes,
                Left::Later => return wait(format!("the last minutes of {who} are set aside for runs that go on"), false),
                Left::Nothing => {
                    let more = self.more(is_proven).filter(|_| who == account).unwrap_or_default();
                    let (taken, limit) = (taken.0, limit.unwrap_or_default());
                    return refuse(
                        format!("{who} has used {taken} of {limit} minutes this month. {again}. {instead}{more}"),
                        false,
                    );
                }
            }
        }
        let before = self.used(used_key(&purse, month.before())).await?.1;
        if let Some(most) = self.limits.runs.filter(|most| used.held.len() + before.held.len() >= *most) {
            return wait(format!("{account} has {most} going on already, which is as many as it may have at once"), false);
        }
        let on = spent.going.len() + self.spent(month.before()).await?.1.going.len();
        if self.limits.machines.is_some_and(|most| on >= most) {
            return wait("all machines are busy".into(), true);
        }
        let cost = most(&machines.offer, granted);
        if let Some(budget) = self.limits.budget.map(millionths) {
            if spent.cost + cost > budget {
                let why =
                    format!("this server has used its budget for {}. It starts again on 1 {}", month.name(), month.next().name());
                return refuse(format!("{why}. {instead}"), true);
            }
            if spent.cost + spent.held() + cost > budget {
                return wait("the rest of this month's budget is set aside for runs that go on".into(), true);
            }
        }
        let part = Part { key: run.key.clone(), by: run.by.clone(), project: run.project.clone(), minutes: granted };
        used.held.insert(run.id.clone(), part);
        let going = Going { used: key, since: clock(), minutes: granted, most: cost };
        Ok(Answer::Begin { going, version, used })
    }

    /// What somebody can do to get more minutes.
    fn more(&self, is_proven: bool) -> Option<String> {
        let most =
            self.limits.minutes.filter(|most| !is_proven && self.limits.start_minutes.is_some_and(|start| start < *most))?;
        let ways: Vec<_> = self.ways.values().map(|(way, _)| way.name.as_str()).collect();
        Some(format!(". With an account at {} that is at least 30 days old it is {most} minutes", ways.join(" or ")))
    }

    async fn start(self: Arc<Self>, id: String, minutes: u32) {
        let Some(machines) = &self.machines else { return };
        let started = machines.opened.ask::<IgnoredAny>(START, &Start { name: id.clone(), minutes }).await;
        let Err(problem) = started else { return };
        eprintln!("  ! machines: the one for {id} does not start: {problem}");
        for _ in 0..TRIES {
            // The loop gives back what was set aside, and ends whatever came of it.
            let Ok(Some(Known { key, run: Found { value: mut run, version }, .. })) = self.known(&id).await else { return };
            if run.state != State::Running {
                return;
            }
            (run.state, run.why) =
                (State::Refused, Some("no machine could be started, which is not your fault. Try again".into()));
            let change = Change { expires: Some(run.expires(self.keep_runs)), ..changed(key, version, &run) };
            if !matches!(self.store.write(vec![change]).await, Ok(false)) {
                break;
            }
        }
        machines.news.notify_one();
    }

    /// Tells whoever looks after this server how much of the budget is used.
    fn tell(&self, month: Month, news: Option<u8>) {
        let (Some(percent), Some(budget)) = (news, self.limits.budget) else { return };
        let then =
            if percent >= 100 { "No new run gets a machine until the next one" } else { "At 100 % no new run gets a machine" };
        let text = format!("{}: {percent} % of the ${budget} for {} are used. {then}.", self.address, month.name());
        eprintln!("  ! {text}");
        let Some(url) = self.limits.tell.clone() else { return };
        tokio::spawn(async move {
            let sent = async {
                let http = reqwest::Client::builder().timeout(PATIENCE).build()?;
                let body = serde_json::json!({ "text": text }).to_string();
                http.post(url).header("content-type", "application/json").body(body).send().await?.error_for_status()
            };
            if let Err(error) = sent.await {
                // The address is as good as a password at some services.
                eprintln!("  ! nobody could be told: {}", error.without_url());
            }
        });
    }

    /// The minutes that an account used in this month, and how many it has.
    pub async fn minutes(&self, account: &str) -> Result<(u32, Option<u32>), PluginError> {
        let Some((purse, is_proven)) = self.purse(account).await? else { return Ok((0, None)) };
        let used = self.used(used_key(&purse, Month::at(now()))).await?.1;
        Ok((used.minutes, self.limits.of(is_proven)))
    }

    /// The minutes that each key of an account used in this month.
    pub async fn minutes_of_keys(&self, account: &str) -> Result<BTreeMap<String, u32>, PluginError> {
        let mut minutes = BTreeMap::new();
        if let Some((purse, _)) = self.purse(account).await? {
            for part in self.used(used_key(&purse, Month::at(now()))).await?.1.parts {
                *minutes.entry(part.key.unwrap_or_default()).or_default() += part.minutes;
            }
        }
        Ok(minutes)
    }

    pub async fn usage(&self, me: &str, account: &str) -> Result<Use, Refused> {
        self.enter(me, account, Role::Viewer).await?;
        let Some((purse, is_proven)) = self.purse(account).await? else {
            return Err(Refused::not_found(format!("there is no {account}, or you are not in it")));
        };
        let month = Month::at(now());
        let used = self.used(used_key(&purse, month)).await?.1;
        let mut by: Vec<Share> = Vec::new();
        for Part { by: who, project, minutes, .. } in used.parts {
            let at = by.iter().position(|share| share.by.name == who.name && share.by.kind == who.kind).unwrap_or_else(|| {
                by.push(Share { by: who, projects: BTreeMap::new() });
                by.len() - 1
            });
            *by[at].projects.entry(project).or_default() += minutes;
        }
        by.sort_by_key(|share| std::cmp::Reverse(share.projects.values().sum::<u32>()));
        let bounds = self.machines.as_ref().map(|machines| Bounds {
            runs: self.limits.runs,
            minutes: self.limits.longest,
            processors: machines.offer.processors,
            memory: machines.offer.memory,
            days: self.keep_runs,
        });
        Ok(Use {
            used: used.minutes,
            of: self.limits.of(is_proven),
            renews: milliseconds(month.next().begins()),
            by,
            limits: bounds,
            stored: self.stored(account).await?,
        })
    }

    /// Leaves of what a team used only how much it was. Whoever made it may make another one, which goes on from there.
    pub async fn without_names(&self, purse: &str) -> Result<Vec<Change>, PluginError> {
        let this = Month::at(now());
        let mut changes = Vec::new();
        for month in [this.before(), this] {
            let key = used_key(purse, month);
            if let (Some(version), mut used) = self.used(key.clone()).await? {
                used.parts.clear();
                changes.push(put(key, Some(version), &used, month.forgotten()));
            }
        }
        Ok(changes)
    }
}

fn used_key(purse: &str, month: Month) -> String {
    format!("minutes/{purse}/{}", month.key())
}
