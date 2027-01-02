//! Gives machines to the runs that wait for one, and takes them back.
//!
//! All of it is one step, which goes through the runs in the order in which they came. Whoever begins, asks for or ends a run
//! does it before the answer, and a clock does it for what nobody asks for. Nothing is kept in between except in the store, so
//! it does not matter which of several servers does it, or whether one stops in the middle: what is decided is written before a
//! machine starts, and whoever comes next goes on from there.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::Duration,
};

use everytest_engine::{Error, Result as Opening};
use everytest_protocol::{
    ErrorCode, PluginError,
    machines::{Find, KIND, LIST, List, OFFER, Offer, REACH, Reach, START, STOP, Start, Started, Stop, Stopped, Wants},
    storage::Change,
};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use tokio::time::sleep;

use crate::{
    accounts::{Accounts, now},
    api::{Bounds, Happened, Role, Share, State, Use},
    config::Chosen,
    http::Refused,
    limits::{Going, Left, Month, Part, Spent, Used, lasts, left, length, millionths, minutes, most, seconds},
    news::Details,
    runs::{Kept, Known, SILENCE, clock},
    secret::random,
    shells::Shells,
    store::{Found, Opened, Store, changed, new, removed},
    teams::{Account, account_key, milliseconds},
};

/// The group of the entries of the runs that wait.
const WAITING: &str = "waiting";
/// What the store has the name under that this server has where the machines are.
const OWNER: &str = "server/owner";
/// How long after the last time a clock outside, which anybody can be, has it look for those machines again, in milliseconds.
const LOOKS: u64 = 10_000;
/// How often a server that is its own clock does the step.
const PAUSE: Duration = Duration::from_secs(1);
/// After how many times it also looks for machines that no run has.
const ROUNDS: u32 = 60;
/// How long somebody may take to answer who is told about the budget.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often a write is tried that others are faster than.
const TRIES: usize = 20;
/// How long whoever starts or ends a machine has for it, in milliseconds. After that they stopped in the middle.
const BUSY: u64 = 60_000;
/// How long it is waited before somebody asks again whether a machine is on, in milliseconds. Its run waits for it.
const SOON: u64 = 100;
/// The same for one that did not start, or that waits for something.
const AGAIN: u64 = 2_000;
/// How often a machine may not start.
const FAILS: u32 = 3;

pub struct Machines {
    pub opened: Opened,
    pub offer: Offer,
    owner: String,
    pub shells: Shells,
}

impl Machines {
    pub async fn open(chosen: Chosen, directory: &std::path::Path, store: &Store) -> Opening<Self> {
        let name = chosen.plugin.clone();
        let opened = Opened::open(chosen, KIND, directory).await?;
        let offer = opened.ask::<Offer>(OFFER, &()).await;
        let offer = offer.map_err(|error| Error::Setup(format!("the plugin {name} does not say what it has: {error}")))?;
        let unread = |error: PluginError| Error::Setup(format!("the store cannot be read: {error}"));
        let owner = loop {
            if let Some(found) = store.read::<String>(OWNER.into()).await.map_err(unread)? {
                break found.value;
            }
            store.write(vec![new(OWNER.into(), &random()?, None)]).await.map_err(unread)?;
        };
        Ok(Self { opened, offer, owner, shells: Shells::default() })
    }

    async fn start(&self, name: String, going: &Going, wants: Wants) -> Result<Started, PluginError> {
        let start = Start { owner: self.owner.clone(), name, seconds: going.seconds, wants };
        self.opened.ask(START, &start).await
    }

    async fn stop(&self, name: String) -> Result<Option<u64>, PluginError> {
        let Stopped { cost } = self.opened.ask(STOP, &Stop { owner: self.owner.clone(), name }).await?;
        Ok(cost.map(millionths))
    }

    /// How others get to a machine alone, if they can.
    pub async fn reach(&self, name: String) -> Result<Option<Reach>, PluginError> {
        match self.opened.ask(REACH, &Find { owner: self.owner.clone(), name }).await {
            Err(error) if error.code == ErrorCode::Unsupported => Ok(None),
            answer => answer.map(Some),
        }
    }
}

/// A run that waits for a machine.
#[derive(Serialize, Deserialize)]
struct Waiting {}

/// What becomes of a run that waits.
enum Answer {
    Begin {
        /// Each of its machines.
        going: Vec<(String, Going)>,
        /// What its account used, and where that is kept.
        used: (String, Option<u64>, Used),
        /// Why there are fewer than it wanted.
        why: Option<String>,
    },
    /// It may begin later.
    Wait { why: String, is_for_all: bool },
    /// It never will.
    Refuse { why: String, is_broke: bool },
}

/// The machines of a run that begins, and the month in which it does.
type Begun = (Month, Vec<(String, Going)>);

fn waiting_key(started: u64, id: &str) -> String {
    format!("{WAITING}/{started:015}:{id}")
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

    /// Does the step again and again, for as long as the server goes on.
    pub async fn tend(self: Arc<Self>) {
        if self.machines.is_none() {
            return;
        }
        // Said once, and not every second.
        let mut problem = String::new();
        let mut round = 0;
        loop {
            match self.tick(round == 0).await {
                Ok(()) => problem.clear(),
                Err(error) if error.to_string() == problem => {}
                Err(error) => {
                    problem = error.to_string();
                    eprintln!("  ! machines: {problem}");
                }
            }
            round = (round + 1) % ROUNDS;
            sleep(PAUSE).await;
        }
    }

    /// What a clock outside does, however often it calls.
    pub async fn tick_from_outside(&self) -> Result<(), PluginError> {
        let (key, now) = ("server/looked".to_owned(), clock());
        let looked = self.store.read::<u64>(key.clone()).await?;
        let is_due = looked.as_ref().is_none_or(|looked| looked.value + LOOKS <= now);
        let change = Change { version: looked.map(|looked| looked.version), ..new(key, &now, None) };
        self.tick(is_due && self.store.write(vec![change]).await?).await
    }

    /// What a clock does. `is_whole` also looks for machines that no run has.
    pub async fn tick(&self, is_whole: bool) -> Result<(), PluginError> {
        let Some(machines) = &self.machines else { return Ok(()) };
        if is_whole {
            self.end_lost(machines).await?;
            self.forget_old_packs().await?;
        }
        let this = Month::at(now());
        for month in [this.before(), this] {
            self.look_after(machines, month).await?;
        }
        self.begin_waiting(machines).await
    }

    /// Does the step for a run that is asked for. What goes wrong with the machines is not the fault of who asks.
    pub async fn step(&self) {
        if let Err(error) = self.tick(false).await {
            eprintln!("  ! machines: {error}");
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

    /// Ends the machines of this server that are on for no run, as after it stopped at a bad moment.
    async fn end_lost(&self, machines: &Machines) -> Result<(), PluginError> {
        // In this order, as a machine is written down before it starts.
        let on: Vec<String> = machines.opened.ask(LIST, &List { owner: machines.owner.clone() }).await?;
        let month = Month::at(now());
        let (now, before) = (self.spent(month).await?.1, self.spent(month.before()).await?.1);
        for name in on.into_iter().filter(|name| !now.going.contains_key(name) && !before.going.contains_key(name)) {
            machines.stop(name).await?;
        }
        Ok(())
    }

    /// Ends the machines of the runs that are over, and starts again those that are not on yet.
    async fn look_after(&self, machines: &Machines, month: Month) -> Result<(), PluginError> {
        let (mut over, mut off) = (Vec::new(), Vec::new());
        for (name, going, is_over) in self.take(month).await? {
            if is_over { over.push((name, going)) } else { off.push((name, going)) }
        }
        let (ended, started) =
            tokio::join!(self.end_all(machines, month, over, None, None), self.start_all(machines, month, off));
        ended.and(started)
    }

    /// The machines with which there is something to do, and whether that is to end them. Nobody else gets them for a while.
    async fn take(&self, month: Month) -> Result<Vec<(String, Going, bool)>, PluginError> {
        for _ in 0..TRIES {
            let (version, mut spent) = self.spent(month).await?;
            let mut taken = Vec::new();
            for (name, going) in spent.going.iter_mut().filter(|(_, going)| going.busy < clock()) {
                let is_over = self.is_over(going).await?;
                if is_over || !going.is_on {
                    going.busy = clock() + BUSY;
                    taken.push((name.clone(), going.clone(), is_over));
                }
            }
            if taken.is_empty() || self.store.write(vec![put(spent_key(month), version, &spent, month.forgotten())]).await? {
                return Ok(taken);
            }
        }
        Ok(Vec::new())
    }

    async fn is_over(&self, going: &Going) -> Result<bool, PluginError> {
        let Some(run) = self.known(&going.run).await?.map(|known| known.run.value) else { return Ok(true) };
        let is_needed = match run.state() {
            State::Running => true,
            // Whoever began it may still fetch what the tests left there.
            State::Passed | State::Failed => !run.is_let_go && run.heard + SILENCE >= clock(),
            _ => false,
        };
        Ok(!is_needed || clock() >= going.deadline())
    }

    /// How it is with this machine, unless it is over.
    pub async fn going(&self, name: &str) -> Result<Option<Going>, PluginError> {
        let this = Month::at(now());
        for month in [this.before(), this] {
            if let Some(going) = self.spent(month).await?.1.going.remove(name) {
                return Ok(Some(going));
            }
        }
        Ok(None)
    }

    /// Starts machines that are written down already. One that does not start costs its run no minutes.
    async fn start_all(&self, machines: &Machines, month: Month, all: Vec<(String, Going)>) -> Result<(), PluginError> {
        let started = join_all(all.into_iter().map(|(name, mut going)| async move {
            let wants = self.known(&going.run).await?.map(|known| known.run.value.wants).unwrap_or_default();
            let mut why = None;
            match machines.start(name.clone(), &going, wants).await {
                Ok(Started { is_on, why }) => {
                    // One that says what it waits for can take long.
                    let pause = if why.is_some() { AGAIN } else { SOON };
                    (going.is_on, going.busy) = (is_on, if is_on { 0 } else { clock() + pause });
                    going.why = why.filter(|_| !is_on);
                }
                Err(error) => {
                    eprintln!("  ! machines: {name} does not start: {error}");
                    going.failed += 1;
                    going.why = Some(format!("it did not start and is tried again: {error}"));
                    going.busy = clock() + AGAIN;
                    if matches!(error.code, ErrorCode::Invalid | ErrorCode::Unsupported) {
                        why = Some((
                            format!("there is no such machine. The plugin {} says: {error}", machines.opened.title),
                            Some(0),
                        ));
                    } else if going.failed >= FAILS {
                        why = Some((format!("no machine could be started, which is not your fault: {error}"), None));
                    }
                }
            }
            Ok::<_, PluginError>((name, going, why))
        }));
        let (mut kept, mut given_up) = (Vec::new(), Vec::new());
        for started in started.await {
            let (name, going, why) = started?;
            match why {
                Some(why) => given_up.push((name, going, why)),
                None => kept.push((name, going)),
            }
        }
        self.note(month, kept).await?;
        for (name, going, why) in given_up {
            let (why, cost) = why;
            self.end_all(machines, month, vec![(name, going)], Some(&why), cost).await?;
        }
        Ok(())
    }

    /// Writes down how machines are.
    async fn note(&self, month: Month, all: Vec<(String, Going)>) -> Result<(), PluginError> {
        for _ in 0..TRIES {
            let (version, mut spent) = self.spent(month).await?;
            let mut is_new = false;
            for (name, going) in &all {
                if let Some(known) = spent.going.get_mut(name) {
                    known.clone_from(going);
                    is_new = true;
                }
            }
            if !is_new || self.store.write(vec![put(spent_key(month), version, &spent, month.forgotten())]).await? {
                break;
            }
        }
        Ok(())
    }

    /// Ends machines and counts what they were used. `why` says why they never came. `known` is what each cost, if the plugin
    /// does not have to say it.
    async fn end_all(
        &self,
        machines: &Machines,
        month: Month,
        all: Vec<(String, Going)>,
        why: Option<&str>,
        known: Option<u64>,
    ) -> Result<(), PluginError> {
        let ended = join_all(all.iter().map(|(name, _)| machines.stop(name.clone()))).await;
        let mut problem = None;
        // One after the other, as all of them write the same entry.
        for ((name, going), ended) in all.iter().zip(ended) {
            match ended {
                Ok(cost) => self.settle(machines, month, name, going, known.or(cost), why).await?,
                // It never came, so its run must not wait for it to go.
                Err(error) if why.is_some() => {
                    eprintln!("  ! machines: {name} does not stop: {error}");
                    self.settle(machines, month, name, going, known, why).await?;
                }
                Err(error) => problem = Some(error),
            }
        }
        problem.map_or(Ok(()), Err)
    }

    /// Counts what a machine was used, and gives back what was set aside for it.
    async fn settle(
        &self,
        machines: &Machines,
        month: Month,
        name: &str,
        going: &Going,
        cost: Option<u64>,
        why: Option<&str>,
    ) -> Result<(), PluginError> {
        for _ in 0..TRIES {
            let (version, mut spent) = self.spent(month).await?;
            if spent.going.remove(name).is_none() {
                return Ok(());
            }
            let known = self.known(&going.run).await?;
            let took = match known.as_ref().map(|known| (&known.run.value, known.run.value.state())) {
                Some((run, State::Passed | State::Failed)) => seconds(going.since, run.heard),
                _ => seconds(going.since, clock()),
            };
            let counted = |took: u32| if going.is_on { took.max(machines.offer.least).min(going.seconds) } else { 0 };
            // It was on until now, also while it waited for somebody to fetch what the tests left there.
            let was_on = counted(seconds(going.since, clock()));
            let took = counted(took);
            spent.cost += cost.unwrap_or_else(|| most(&machines.offer, was_on));
            let news = spent.news(self.limits.budget, false);
            spent.told = news.unwrap_or(spent.told);
            let (used_version, mut used) = self.used(going.used.clone()).await?;
            // Without its run it still counts for its project and its key. Only a team that is gone leaves no names.
            let has_names = known.is_some() || self.store.read::<Account>(account_key(&going.account)).await?.is_some();
            used.end(name, took, has_names);
            let mut changes = vec![
                put(spent_key(month), version, &spent, month.forgotten()),
                put(going.used.clone(), used_version, &used, month.forgotten()),
            ];
            if let Some(Known { key, run: Found { value: mut run, version }, .. }) = known {
                run.machines.retain(|machine| machine != name);
                if run.state == State::Running {
                    run.lost(going, why, self.limits.longest);
                    if run.state != State::Running {
                        changes.extend(self.news(&going.account, &run, &[Happened::Stopped], &Details::default()).await?);
                    }
                }
                changes.push(Change { expires: Some(run.expires(self.keep_runs)), ..changed(key, version, &run) });
            }
            if self.store.write(changes).await? {
                self.tell(month, news).await;
                return Ok(());
            }
        }
        Ok(())
    }

    /// Gives machines to those that wait, the first one first.
    async fn begin_waiting(&self, machines: &Machines) -> Result<(), PluginError> {
        let mut begun = Vec::new();
        for _ in 0..TRIES {
            if self.begin_some(machines, &mut begun).await? {
                break;
            }
        }
        for started in join_all(begun.into_iter().map(|(month, all)| self.start_all(machines, month, all))).await {
            started?;
        }
        Ok(())
    }

    /// Writes down which runs begin, with their machines. Answers whether it got to the last one before something else was faster.
    async fn begin_some(&self, machines: &Machines, begun: &mut Vec<Begun>) -> Result<bool, PluginError> {
        // Who came later than somebody of the same account who has to wait, or than somebody who waits for what all share.
        let mut blocked = HashMap::new();
        let mut full = None;
        for (place, waiting) in self.store.list::<Waiting>(WAITING).await? {
            let id = place.split_once(':').map_or(place.as_str(), |(_, id)| id);
            let known = self.known(id).await?.filter(|known| known.run.value.state() == State::Waiting);
            let Some(Known { account, key, run: Found { value: mut run, version }, .. }) = known else {
                self.store.write(vec![removed(format!("{WAITING}/{place}"), waiting.version)]).await?;
                continue;
            };
            let ahead = blocked.get(&account).cloned();
            if ahead.is_some() && ahead == run.why {
                continue;
            }
            let month = Month::at(now());
            let (spent_version, mut spent) = self.spent(month).await?;
            let answer = match (ahead, &full) {
                (Some(why), _) => Answer::Wait { why, is_for_all: false },
                (None, Some(why)) => Answer::Wait { why: String::clone(why), is_for_all: true },
                (None, None) => self.decide(machines, month, &account, &run, &spent).await?,
            };
            let mut changes = Vec::new();
            let mut news = None;
            let mut its = Vec::new();
            match answer {
                Answer::Begin { going, used: (its_key, its_version, used), why } => {
                    (run.state, run.why) = (State::Running, why);
                    run.machines = going.iter().map(|(name, _)| name.clone()).collect();
                    changes.push(put(its_key, its_version, &used, month.forgotten()));
                    spent.going.extend(going.iter().cloned());
                    changes.push(put(spent_key(month), spent_version, &spent, month.forgotten()));
                    its = going;
                }
                Answer::Wait { why, is_for_all } => {
                    blocked.insert(account.clone(), why.clone());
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
            if run.state == State::Refused {
                changes.extend(self.news(&account, &run, &[Happened::Stopped], &Details::default()).await?);
            }
            changes.push(Change { expires: Some(run.expires(self.keep_runs)), ..changed(key, version, &run) });
            if run.state != State::Waiting {
                changes.push(removed(format!("{WAITING}/{place}"), waiting.version));
            }
            if !self.store.write(changes).await? {
                // All is looked at again, so that nobody who came later goes first.
                return Ok(false);
            }
            self.tell(month, news).await;
            if !its.is_empty() {
                begun.push((month, its));
            }
        }
        Ok(true)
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
        // Fewer than it wanted are better than none, if there can never be more.
        let mut count = run.wanted;
        let mut fewer = None;
        let bounds = [(self.limits.runs, format!("{account} may have")), (self.limits.machines, "this server has".into())];
        for (most, who) in bounds {
            if let Some(most) = most.filter(|most| *most < count) {
                (count, fewer) = (most, Some(format!("{who} {most} at once")));
            }
        }
        // Less than a minute is not worth a start.
        let least = machines.offer.least.max(60);
        let longest = self.limits.longest.saturating_mul(60).max(least);
        let mut granted = longest.saturating_mul(u32::try_from(count).unwrap_or(u32::MAX));
        let who = [
            (of, (used.seconds, held), account.to_owned()),
            (project_limit, its_project, format!("the project {}", run.project)),
            (key_limit, its_key, "this key".to_owned()),
        ];
        for (limit, taken, who) in who {
            match left(limit.map(|limit| limit.saturating_mul(60)), taken, granted, least) {
                Left::Some(seconds) => granted = seconds,
                Left::Later => return wait(format!("the last minutes of {who} are set aside for runs that go on"), false),
                Left::Nothing => {
                    let more = self.more(is_proven).filter(|_| who == account).unwrap_or_default();
                    let (taken, limit) = (minutes(taken.0), limit.unwrap_or_default());
                    return refuse(
                        format!("{who} has used {taken} of {limit} minutes this month. {again}. {instead}{more}"),
                        false,
                    );
                }
            }
        }
        let before = self.used(used_key(&purse, month.before())).await?.1;
        if let Some(most) = self.limits.runs.filter(|most| used.held.len() + before.held.len() + count > *most) {
            return wait(format!("{account} has as many machines as it may have at once, which is {most}"), false);
        }
        let on = spent.going.len() + self.spent(month.before()).await?.1.going.len();
        if self.limits.machines.is_some_and(|most| on + count > most) {
            return wait("all machines are busy".into(), true);
        }
        let enough = usize::try_from(granted / least).unwrap_or(usize::MAX);
        if enough < count {
            (count, fewer) = (enough, Some(format!("only {} were left this month", length(granted))));
        }
        let mut each = granted / u32::try_from(count).unwrap_or(u32::MAX);
        let mut cost = most(&machines.offer, each);
        if let Some(budget) = self.limits.budget.map(millionths) {
            let rest = budget.saturating_sub(spent.cost);
            while cost * count as u64 > rest && count > 1 {
                (count, fewer) = (count - 1, Some("the budget of this server is almost used".into()));
                each = longest.min(granted / u32::try_from(count).unwrap_or(u32::MAX));
                cost = most(&machines.offer, each);
            }
            if cost > rest {
                each = lasts(&machines.offer, rest);
                cost = most(&machines.offer, each);
            }
            if each < least {
                let why =
                    format!("this server has used its budget for {}. It starts again on 1 {}", month.name(), month.next().name());
                return refuse(format!("{why}. {instead}"), true);
            }
            if spent.held() + cost * count as u64 > rest {
                return wait("the rest of this month's budget is set aside for runs that go on".into(), true);
            }
        }
        let machine = |number| {
            let part = Part { key: run.key.clone(), by: run.by.clone(), project: run.project.clone(), seconds: each };
            let name = format!("{}-{number}", run.id);
            used.held.insert(name.clone(), part);
            let going = Going {
                run: run.id.clone(),
                account: account.to_owned(),
                used: key.clone(),
                since: clock(),
                seconds: each,
                most: cost,
                is_on: false,
                why: None,
                failed: 0,
                busy: clock() + BUSY,
            };
            (name, going)
        };
        let going = (1..=count).map(machine).collect();
        let why = fewer.map(|fewer| format!("it has {count} of the {} machines it wanted: {fewer}", run.wanted));
        Ok(Answer::Begin { going, used: (key.clone(), version, used), why })
    }

    /// What somebody can do to get more minutes.
    fn more(&self, is_proven: bool) -> Option<String> {
        let most =
            self.limits.minutes.filter(|most| !is_proven && self.limits.start_minutes.is_some_and(|start| start < *most))?;
        let ways: Vec<_> = self.ways.values().map(|(way, _)| way.name.as_str()).collect();
        Some(format!(
            ". With an account at {} that is at least 30 days old, or 30 days after you first came here, it is {most} minutes",
            ways.join(" or ")
        ))
    }

    /// Tells whoever looks after this server how much of the budget is used.
    async fn tell(&self, month: Month, news: Option<u8>) {
        let (Some(percent), Some(budget)) = (news, self.limits.budget) else { return };
        let then =
            if percent >= 100 { "No new run gets a machine until the next one" } else { "At 100 % no new run gets a machine" };
        let text = format!("{}: {percent} % of the ${budget} for {} are used. {then}.", self.address, month.name());
        eprintln!("  ! {text}");
        let Some(url) = self.limits.tell.clone() else { return };
        let sent = async {
            let http = reqwest::Client::builder().timeout(PATIENCE).build()?;
            let body = serde_json::json!({ "text": text }).to_string();
            http.post(url).header("content-type", "application/json").body(body).send().await?.error_for_status()
        };
        if let Err(error) = sent.await {
            // The address is as good as a password at some services.
            eprintln!("  ! nobody could be told: {}", error.without_url());
        }
    }

    /// The minutes that an account used in this month, and how many it has.
    pub async fn minutes(&self, account: &str) -> Result<(u32, Option<u32>), PluginError> {
        let Some((purse, is_proven)) = self.purse(account).await? else { return Ok((0, None)) };
        let used = self.used(used_key(&purse, Month::at(now()))).await?.1;
        Ok((minutes(used.seconds), self.limits.of(is_proven)))
    }

    /// The minutes that each key of an account used in this month.
    pub async fn minutes_of_keys(&self, account: &str) -> Result<BTreeMap<String, u32>, PluginError> {
        let mut used = BTreeMap::new();
        if let Some((purse, _)) = self.purse(account).await? {
            for part in self.used(used_key(&purse, Month::at(now()))).await?.1.parts {
                *used.entry(part.key.unwrap_or_default()).or_default() += part.seconds;
            }
        }
        Ok(used.into_iter().map(|(key, seconds)| (key, minutes(seconds))).collect())
    }

    pub async fn usage(&self, me: &str, account: &str) -> Result<Use, Refused> {
        self.enter(me, account, Role::Viewer).await?;
        let Some((purse, is_proven)) = self.purse(account).await? else {
            return Err(Refused::not_found(format!("there is no {account}, or you are not in it")));
        };
        let month = Month::at(now());
        let used = self.used(used_key(&purse, month)).await?.1;
        let mut by: Vec<Share> = Vec::new();
        for Part { by: who, project, seconds, .. } in used.parts {
            let at = by.iter().position(|share| share.by.name == who.name && share.by.kind == who.kind).unwrap_or_else(|| {
                by.push(Share { by: who, projects: BTreeMap::new() });
                by.len() - 1
            });
            *by[at].projects.entry(project).or_default() += seconds;
        }
        by.sort_by_key(|share| std::cmp::Reverse(share.projects.values().sum::<u32>()));
        for time in by.iter_mut().flat_map(|share| share.projects.values_mut()) {
            *time = minutes(*time);
        }
        let bounds = self.machines.as_ref().map(|machines| Bounds {
            runs: self.limits.runs,
            minutes: self.limits.longest,
            processors: machines.offer.processors,
            memory: machines.offer.memory,
            days: self.keep_runs,
        });
        Ok(Use {
            used: minutes(used.seconds),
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
