//! Runs that a command sent: what happened in them, their pictures, and what there is to fix.
//!
//! Each batch of events is written together with the entry of its run, which says how many lines there are. So a batch that was
//! sent twice is taken once, and none is ever missing between two others.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use everytest_protocol::{PluginError, event::Event, machines::Wants, storage::Change};
use futures_util::{
    Stream, StreamExt, TryStreamExt,
    stream::{iter, unfold},
};
use serde::{Deserialize, Serialize};
use tokio::time::sleep;

use crate::{
    accounts::{Accounts, now},
    api::{
        Again, Begun, By, Fix, Fixes, Happened, Heard, JobKey, KeyFor, Kind, LARGEST, NewRun, Previous, Role, Run, Runs, State,
        Tested,
    },
    config::Clock,
    http::Refused,
    jobs::Running,
    limits::{Going, length},
    news::{Details, body_group},
    projects::{no_project, touched_project},
    secret::{hash, random},
    store::{Found, Large, changed, new, removed},
    story::{Essence, Reason, Story, has_failed},
};

/// How much one run may take, events and pictures together.
const MOST: u64 = 256 << 20;
/// What stays free on the disk, in bytes: deleting takes room too, before it gives some back.
pub const SPARE: u64 = 64 << 20;
/// How often one run may end or find its tests again, as all of it is read each time.
const ROUNDS: usize = 100;
/// How many fixes are told at once. More come once some of them are fixed.
const FIXES: usize = 1000;
/// How long nothing may be heard of a run that goes on, in milliseconds.
pub const SILENCE: u64 = 60_000;
/// How long it is not written down again that a waiting run was heard of, in milliseconds. Each time holds up who gives out machines.
const HEARD: u64 = 5_000;
/// How often somebody who follows a run gets what is new.
const PAUSE: Duration = Duration::from_millis(500);
/// How much one answer has at most where a server only goes on while it answers, in bytes.
const ANSWER: usize = 4 << 20;
/// How long a branch or a name may be.
const LONGEST: usize = 200;
/// How many machines one run can ask for.
const MACHINES: usize = 100;
/// How many entries are removed at once.
const AT_ONCE: usize = 50;
/// How many files with events are fetched at once. Each has up to 4 MB.
const FETCHED: usize = 16;
/// What the key of a machine begins with that tells about its run.
pub const TELLER: &str = "everytest_run_";
/// How long it may tell the rest after the longest run, in seconds.
const TELLS_ON: u64 = 60 * 60;
const DAY: u64 = 24 * 60 * 60;

#[derive(Clone, Serialize, Deserialize)]
pub struct Kept {
    pub id: String,
    pub number: u64,
    pub project: String,
    pub branch: Option<String>,
    commit: Option<String>,
    #[serde(default)]
    message: Option<String>,
    /// The address of the pull request that it tests.
    #[serde(default)]
    pub pull: Option<String>,
    /// The job that it came with, which proved its repository.
    #[serde(default)]
    pub job: Option<Running>,
    pub by: By,
    /// The id of the key that it came with.
    pub key: Option<String>,
    /// Milliseconds since 1970, by the clock of the server.
    pub started: u64,
    /// When something was heard of it last.
    pub heard: u64,
    pub state: State,
    pub why: Option<String>,
    /// How many machines of the server it wanted.
    #[serde(default)]
    pub wanted: usize,
    #[serde(default)]
    pub wants: Wants,
    /// The names of those it has.
    #[serde(default)]
    pub machines: Vec<String>,
    /// Whether nobody needs them any more.
    #[serde(default)]
    pub is_let_go: bool,
    duration: Option<f64>,
    tests: usize,
    done: usize,
    failed: usize,
    #[serde(default)]
    skipped: usize,
    lines: usize,
    pub bytes: u64,
    #[serde(default)]
    rounds: usize,
}

impl Kept {
    pub fn state(&self) -> State {
        let is_silent = self.heard + SILENCE < clock();
        if matches!(self.state, State::Waiting | State::Running) && is_silent { State::Stopped } else { self.state }
    }

    pub fn expires(&self, days: u32) -> u64 {
        self.started / 1000 + u64::from(days) * DAY
    }

    /// Whether events and pictures of it still count. One without machines of the server may be carried on with until somebody stops it.
    pub fn takes_more(&self) -> bool {
        if self.wanted == 0 { !self.is_let_go } else { self.state == State::Running && !self.machines.is_empty() }
    }

    pub fn takes_nothing(&self) -> Refused {
        let problem = if self.state == State::Waiting { "has not begun" } else { "is over" };
        Refused::conflict(format!("this run {problem}"))
    }

    /// One of its machines is gone, and `why` it never came. It may go on with the others.
    pub fn lost(&mut self, going: &Going, why: Option<&str>, longest: u32) {
        if let Some(why) = why {
            self.why = Some(format!("it has {} of the {} machines it wanted: {why}", self.machines.len(), self.wanted));
        }
        if !self.machines.is_empty() {
            return;
        }
        let is_silent = self.state() == State::Stopped;
        self.state = if why.is_some() { State::Refused } else { State::Stopped };
        self.why = Some(match why {
            Some(why) => why.into(),
            None if is_silent => "nothing was heard of it for a minute".into(),
            None => {
                let its = if going.seconds >= longest.saturating_mul(60) { "one run may take" } else { "were left this month" };
                format!("it was not done after the {} that {its}", length(going.seconds))
            }
        });
    }

    /// Takes in what can be told without all that was before it.
    fn hear(&mut self, event: &Event) {
        match event {
            Event::Run(run) => self.pull = run.pull.clone().map(short),
            Event::Found { tests } => self.tests += tests.len(),
            Event::Began { attempt, carries_on, .. } => {
                self.state = State::Running;
                if *attempt > 0 || *carries_on {
                    self.done = self.done.saturating_sub(1);
                    self.failed = self.failed.saturating_sub(1);
                }
            }
            Event::Ended { status, is_failure, .. } => {
                self.done += 1;
                self.failed += usize::from(has_failed(status, *is_failure));
                self.skipped += usize::from(status == "skipped");
            }
            Event::Finished { passed, duration, .. } => {
                self.state = if *passed { State::Passed } else { State::Failed };
                self.duration = Some(*duration);
            }
            _ => {}
        }
    }

    pub fn shown(self, account: &str) -> Run {
        let state = self.state();
        let Self {
            id,
            number,
            project,
            branch,
            commit,
            message,
            by,
            started,
            duration,
            tests,
            done,
            failed,
            skipped,
            why,
            pull,
            ..
        } = self;
        let duration = duration.filter(|_| state != State::Running);
        Run {
            id,
            number,
            account: account.to_owned(),
            project,
            branch,
            commit,
            message,
            by,
            started,
            duration,
            state,
            tests,
            done,
            failed,
            skipped,
            why,
            pull,
        }
    }
}

/// Who wants to see runs.
#[derive(Clone)]
pub enum Reader {
    Somebody(String),
    /// Whoever has a key sees the runs of its project.
    Project(Box<KeyFor>),
}

/// Who may tell what happens in one run.
#[derive(Serialize, Deserialize)]
struct Teller {
    account: String,
    project: String,
    run: String,
    /// The key that it came from, or the job. It is good for no longer than that one is.
    key: Option<String>,
    job: Option<Running>,
}

/// The way from the id of a run to its entry.
#[derive(Serialize, Deserialize)]
struct Place {
    account: String,
    started: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Count {
    runs: u64,
}

/// Lines of `events.jsonl`, as they are there.
#[derive(Serialize, Deserialize)]
struct Lines {
    text: Large<String>,
}

/// What the newest finished run of a project and branch says.
#[derive(Serialize, Deserialize)]
struct Newest {
    run: String,
    /// Older servers did not write it down.
    #[serde(default)]
    passed: Option<bool>,
    branch: Option<String>,
    started: u64,
    tests: usize,
    failing: usize,
    reasons: Large<Vec<Since>>,
}

#[derive(Serialize, Deserialize)]
struct Since {
    since: u64,
    reason: Reason,
}

/// The newest finished run of the main branch, and why tests failed there.
struct Main {
    branch: &'static str,
    run: String,
    reasons: HashSet<Essence>,
}

/// A run, and where it is kept.
pub struct Known {
    pub account: String,
    pub key: String,
    place: Found<Place>,
    pub run: Found<Kept>,
}

/// The newest come first when they are sorted.
fn run_key(account: &str, started: u64) -> String {
    format!("run/{account}/{}", backwards(started))
}

fn backwards(time: u64) -> String {
    format!("{:015}", 999_999_999_999_999_u64.saturating_sub(time))
}

#[derive(Serialize, Deserialize)]
struct Leaving {}

/// A run that is removed, until all that belongs to it is gone too.
fn leaving_key(id: &str) -> String {
    format!("leaving/{id}")
}

fn place_key(id: &str) -> String {
    format!("run-of/{id}")
}

fn events_key(id: &str, from: usize) -> String {
    format!("events/{id}/{from:010}")
}

fn teller_key(secret: &str) -> String {
    format!("teller/{}", hash(secret))
}

fn count_key(account: &str) -> String {
    format!("count/{account}")
}

fn newest_key(account: &str, project: &str, branch: Option<&str>) -> String {
    format!("newest/{account}/{project}:{}", hash(branch.unwrap_or_default()))
}

/// What a run has as files: its pictures, and what is too large for an entry.
pub fn file_name(id: &str, name: &str) -> String {
    format!("run/{id}/{name}")
}

pub fn clock() -> u64 {
    u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()).unwrap_or_default()
}

fn no_run() -> Refused {
    Refused::not_found("there is no such run, or it was removed")
}

/// Whether the recorder names pictures like this.
pub fn is_picture(name: &str) -> bool {
    let number = name.strip_suffix(".png").or_else(|| name.strip_suffix(".jpg"));
    number.is_some_and(|number| (1..=9).contains(&number.len()) && number.bytes().all(|digit| digit.is_ascii_digit()))
}

fn short(text: String) -> String {
    if text.chars().count() > LONGEST { text.chars().take(LONGEST).collect() } else { text }
}

pub fn events_in(text: &str) -> impl Iterator<Item = Event> {
    // A newer command may tell of something that is not known here.
    text.lines().filter_map(|line| serde_json::from_str(line).ok())
}

impl Accounts {
    pub async fn known(&self, id: &str) -> Result<Option<Known>, PluginError> {
        let Some(place) = self.store.read::<Place>(place_key(id)).await? else { return Ok(None) };
        let key = run_key(&place.value.account, place.value.started);
        let run = self.store.read::<Kept>(key.clone()).await?;
        Ok(run.map(|run| Known { account: place.value.account.clone(), key, place, run }))
    }

    /// The run, if it is one that `key` may write.
    pub async fn own(&self, key: &KeyFor, id: &str) -> Result<Known, Refused> {
        let known = self.known(id).await?.filter(|known| known.account == key.account);
        known.filter(|known| known.run.value.project == key.project).ok_or_else(no_run)
    }

    /// The run, if `me` may do with it what somebody with the role `needed` can.
    async fn seen(&self, me: &str, id: &str, needed: Role) -> Result<Known, Refused> {
        let known = self.known(id).await?.ok_or_else(no_run)?;
        // Whoever is not in the account does not get to know that there is one.
        self.enter(me, &known.account, Role::Viewer).await.map_err(|_| no_run())?;
        self.enter(me, &known.account, needed).await?;
        Ok(known)
    }

    pub async fn has_room(&self, needed: u64) -> Result<(), Refused> {
        if self.store.room().await?.is_none_or(|room| room >= needed) {
            return Ok(());
        }
        Err(Refused::conflict("the disk of this server is almost full. Tell whoever runs it to make room"))
    }

    /// Begins a run, or says how far it is.
    pub async fn begin_run(&self, key: &KeyFor, run: NewRun) -> Result<Begun, Refused> {
        let NewRun { id, branch, commit, message, person, agent, ci, machines, wants } = run;
        if machines > 0 && self.machines.is_none() {
            return Err(Refused::invalid("this server has no `machines` in its server.yml, so it only keeps runs"));
        }
        if machines as usize > MACHINES {
            return Err(Refused::invalid(format!("a run can have {MACHINES} machines, not {machines}")));
        }
        let id = format!("r_{}", &hash(&format!("{}/{}/{id}", key.account, key.project))[..22]);
        let page = format!("{}/runs/{id}", self.address.as_str().trim_end_matches('/'));
        let by = match (agent, ci, person) {
            (Some(name), ..) => By { name: short(name), kind: Kind::Agent },
            (_, Some(name), _) => By { name: short(name), kind: Kind::Ci },
            (.., Some(name)) => By { name: short(name), kind: Kind::Person },
            _ => By { name: key.name.clone(), kind: Kind::Person },
        };
        let (branch, commit, message) = (branch.map(short), commit.map(short), message.map(short));
        loop {
            if let Some(known) = self.known(&id).await? {
                return Ok(Begun { id, lines: known.run.value.lines, page });
            }
            // One that was removed had the same name, and nothing of it may get into this one.
            if self.store.read::<Leaving>(leaving_key(&id)).await?.is_some() {
                self.clear(&id).await?;
            }
            self.has_room(MOST + SPARE).await?;
            // Writing it too, a run cannot begin in a project that is deleted at the same moment.
            let project = touched_project(&self.store, &key.account, &key.project).await?;
            let project = project.ok_or_else(|| no_project(&key.account, &key.project))?;
            let count = self.store.read::<Count>(count_key(&key.account)).await?;
            let number = count.as_ref().map_or(0, |count| count.value.runs) + 1;
            let started = clock();
            let run = Kept {
                id: id.clone(),
                number,
                project: key.project.clone(),
                branch: branch.clone(),
                commit: commit.clone(),
                message: message.clone(),
                pull: None,
                job: key.job.clone(),
                by: by.clone(),
                key: key.id.clone(),
                started,
                heard: started,
                state: if machines > 0 { State::Waiting } else { State::Running },
                why: None,
                wanted: machines as usize,
                wants: wants.clone(),
                machines: Vec::new(),
                is_let_go: false,
                duration: None,
                tests: 0,
                done: 0,
                failed: 0,
                skipped: 0,
                lines: 0,
                bytes: 0,
                rounds: 0,
            };
            let expires = Some(run.expires(self.keep_runs));
            let next = Count { runs: number };
            let mut changes = vec![
                new(run_key(&key.account, started), &run, expires),
                new(place_key(&id), &Place { account: key.account.clone(), started }, expires),
                count.map_or_else(
                    || new(count_key(&key.account), &next, None),
                    |count| changed(count_key(&key.account), count.version, &next),
                ),
                project,
            ];
            if machines > 0 {
                changes.push(self.waits(&run).await?);
            }
            if self.store.write(changes).await? {
                if machines > 0 {
                    self.step().await;
                }
                return Ok(Begun { id, lines: 0, page });
            }
        }
    }

    /// Takes in the lines of a run from the line `from` on. With no lines it only hears that the run goes on.
    pub async fn hear(&self, key: &KeyFor, id: &str, from: usize, text: &str) -> Result<Heard, Refused> {
        if !text.is_empty() && !text.ends_with('\n') {
            return Err(Refused::invalid("the last line is not complete"));
        }
        let is_event = |line: &str| {
            let line = serde_json::from_str::<serde_json::Value>(line);
            line.is_ok_and(|line| line["event"].is_string())
        };
        if let Some(at) = text.lines().position(|line| !is_event(line)) {
            return Err(Refused::invalid(format!("line {} is no event", from + at)));
        }
        if !text.is_empty() {
            self.has_room(SPARE).await?;
        }
        // Put away once, however often it is tried.
        let mut kept = None;
        loop {
            let known = self.own(key, id).await;
            if known.is_err() && matches!(kept, Some(Large::File(_))) {
                // The run was removed, and with it all of its files but this one.
                self.store.drop(file_name(id, "")).await?;
            }
            let Known { account, key, run: Found { value: mut run, version }, .. } = known?;
            if text.is_empty() && !run.machines.is_empty() {
                // From the command or from the machine, which do not know how far the other one is.
                return self.stays(id).await;
            }
            // What a stopped run still tells changes nothing, and its command ends when it hears this.
            let is_stopped = run.wanted == 0 && run.state == State::Stopped;
            if from != run.lines || is_stopped {
                return Ok(Heard { lines: run.lines, state: run.state(), why: run.why });
            }
            let is_waiting = run.wanted > 0 && run.state == State::Waiting;
            if !(run.takes_more() || is_waiting && text.is_empty()) {
                if text.is_empty() {
                    return Ok(Heard { lines: run.lines, state: run.state(), why: run.why });
                }
                return Err(run.takes_nothing());
            }
            if run.state() == State::Waiting && clock() < run.heard + HEARD {
                return Ok(Heard { lines: run.lines, state: run.state, why: run.why });
            }
            run.bytes += text.len() as u64;
            if run.bytes > MOST {
                return Err(Refused::invalid("this run is too large to be kept"));
            }
            let is_first = run.lines == 0 && !text.is_empty();
            let is_back = run.wanted == 0 && run.state() == State::Stopped;
            run.heard = clock();
            run.lines += text.lines().count();
            let mut is_finished = false;
            // It is carried on with, and finds tests that it had already.
            let mut is_again = false;
            for event in events_in(text) {
                is_again |= run.tests > 0 && matches!(event, Event::Found { .. });
                is_finished = matches!(event, Event::Finished { .. }) || is_finished && !matches!(event, Event::Began { .. });
                run.hear(&event);
            }
            let expires = Some(run.expires(self.keep_runs));
            let mut changes = Vec::new();
            let mut has_ended = None;
            if !text.is_empty() {
                let text = match &kept {
                    Some(kept) => Large::clone(kept),
                    None => self.store.put_away(file_name(id, ""), text.to_owned(), run.expires(self.keep_runs)).await?,
                };
                kept = Some(text.clone());
                changes.push(new(events_key(id, from), &Lines { text }, expires));
            }
            if is_finished || is_again {
                run.rounds += 1;
                if run.rounds > ROUNDS {
                    return Err(Refused::invalid(format!("a run can end or begin again {ROUNDS} times, not more often")));
                }
                let story = self.story(id, text).await?;
                (run.tests, run.done, run.failed, run.skipped) = (story.tests(), story.done(), story.failed(), story.skipped());
                if is_finished {
                    let (newest, previous) = self.newest(&account, &mut run, &story).await?;
                    changes.extend(newest);
                    changes.push(self.outcomes(&mut run, &story).await?);
                    has_ended = Some((story, previous));
                }
            }
            if is_first {
                changes.extend(
                    self.news(
                        &account,
                        &run,
                        &[Happened::Started],
                        &Details { is_over: has_ended.is_some(), ..Details::default() },
                    )
                    .await?,
                );
            }
            if let Some((story, previous)) = has_ended {
                let is_red = previous.as_ref().is_some_and(|previous| previous.state == State::Failed);
                let details = Details { previous, failures: story.failures(), flaky: story.flaky(), is_over: true };
                let happened = [
                    (Happened::Passed, run.state == State::Passed),
                    (Happened::Failed, run.state == State::Failed),
                    (Happened::Recovered, run.state == State::Passed && is_red),
                    (Happened::Flaky, !details.flaky.is_empty()),
                ];
                let happened: Vec<_> = happened.into_iter().filter_map(|(happened, is_so)| is_so.then_some(happened)).collect();
                changes.extend(self.news(&account, &run, &happened, &details).await?);
            } else if is_first || is_back {
                changes.extend(self.watched(&account, &run).await?);
            }
            if run.state == State::Waiting {
                changes.push(self.waits(&run).await?);
            }
            changes.push(Change { expires, ..changed(key, version, &run) });
            if self.store.write(changes).await? {
                if is_first || is_finished {
                    self.news.is_there();
                }
                if run.wanted > 0 && (is_finished || text.is_empty()) {
                    self.step().await;
                    // It may have begun, or ended.
                    run = self.known(id).await?.ok_or_else(no_run)?.run.value;
                }
                return Ok(Heard { lines: run.lines, state: run.state(), why: run.why });
            }
        }
    }

    /// Hears that the machines of a run are still needed.
    async fn stays(&self, id: &str) -> Result<Heard, Refused> {
        loop {
            let Known { key, run: Found { value: mut run, version }, .. } = self.known(id).await?.ok_or_else(no_run)?;
            let heard = Heard { lines: run.lines, state: run.state(), why: run.why.clone() };
            if run.is_let_go || matches!(heard.state, State::Stopped | State::Refused) || clock() < run.heard + HEARD {
                return Ok(heard);
            }
            run.heard = clock();
            let change = Change { expires: Some(run.expires(self.keep_runs)), ..changed(key, version, &run) };
            if self.store.write(vec![change]).await? {
                self.step().await;
                return Ok(heard);
            }
        }
    }

    /// Lets a machine tell what happens in the run `id`, and nothing else.
    pub async fn let_tell(&self, key: &KeyFor, id: &str) -> Result<JobKey, Refused> {
        let known = self.own(key, id).await?;
        if known.run.value.state() != State::Running {
            return Err(Refused::conflict("this run does not go on"));
        }
        let secret = format!("{TELLER}{}", random()?);
        let KeyFor { id: from, job, .. } = key.clone();
        let teller = Teller { account: known.account, project: known.run.value.project, run: id.to_owned(), key: from, job };
        let ends = now() + u64::from(self.limits.longest) * 60 + TELLS_ON;
        self.store.write(vec![new(teller_key(&secret), &teller, Some(ends))]).await?;
        Ok(JobKey { key: secret })
    }

    pub async fn teller(&self, secret: &str) -> Result<(KeyFor, String), Refused> {
        let refused =
            || Refused::unauthorized("this is no key, or the run it is for is over, or the key of the run was withdrawn");
        let teller = self.store.read::<Teller>(teller_key(secret)).await?.ok_or_else(refused)?.value;
        let Teller { account, project, run, key, job } = teller;
        let is_good = match (&key, &job) {
            (Some(id), _) => self.is_key(&account, id).await?,
            (None, Some(job)) => self.is_allowed(job).await?,
            // A server before this one did not write down what it came from.
            (None, None) => true,
        };
        if !is_good {
            return Err(refused());
        }
        Ok((KeyFor { id: key, job, name: String::new(), account, project, reads: false, ends: 0 }, run))
    }

    /// How many bytes the runs of an account take.
    pub async fn stored(&self, account: &str) -> Result<u64, PluginError> {
        Ok(self.store.list::<Kept>(&format!("run/{account}/")).await?.iter().map(|(_, run)| run.value.bytes).sum())
    }

    /// All that happened in a run, with `text` as the last of it.
    async fn story(&self, id: &str, text: &str) -> Result<Story, PluginError> {
        let mut story = Story::default();
        let all = self.store.list::<Lines>(&format!("events/{id}/")).await?;
        let mut texts = iter(all).map(|(_, lines)| self.store.bring(lines.value.text)).buffered(FETCHED);
        while let Some(text) = texts.try_next().await? {
            events_in(&text).for_each(|event| story.hear(event));
        }
        events_in(text).for_each(|event| story.hear(event));
        Ok(story)
    }

    /// What makes this run the newest of its project and branch, unless it is not, and the one that was it before.
    async fn newest(
        &self,
        account: &str,
        run: &mut Kept,
        story: &Story,
    ) -> Result<(Option<Change>, Option<Previous>), PluginError> {
        let key = newest_key(account, &run.project, run.branch.as_deref());
        let before = self.store.read::<Newest>(key.clone()).await?;
        if before.as_ref().is_some_and(|before| before.value.started > run.started) {
            return Ok((None, None));
        }
        let previous = before.as_ref().map(|Found { value: before, .. }| {
            let has_passed = before.passed.unwrap_or(before.failing == 0);
            Previous { run: before.run.clone(), state: if has_passed { State::Passed } else { State::Failed } }
        });
        let (version, earlier) = match before {
            Some(before) => (Some(before.version), self.store.bring(before.value.reasons).await?),
            None => (None, Vec::new()),
        };
        // The first of those that are alike, so from the last one on.
        let earlier: HashMap<_, _> = earlier.iter().rev().map(|known| (known.reason.essence(), known.since)).collect();
        let since = |reason: &Reason| earlier.get(&reason.essence()).copied().unwrap_or(run.started);
        let reasons = story.reasons().into_iter().map(|reason| Since { since: since(&reason), reason });
        // Those that fit into a file.
        let mut size = 0;
        let reasons = reasons.take_while(|reason| {
            size += serde_json::to_vec(reason).map_or(0, |reason| reason.len());
            size <= LARGEST
        });
        let reasons: Vec<_> = reasons.collect();
        // They are kept besides the events, each time anew.
        run.bytes += size as u64;
        let expires = run.expires(self.keep_runs);
        let reasons = self.store.put_away(file_name(&run.id, ""), reasons, expires).await?;
        let newest = Newest {
            run: run.id.clone(),
            passed: Some(run.state == State::Passed),
            branch: run.branch.clone(),
            started: run.started,
            tests: run.tests,
            failing: run.failed,
            reasons,
        };
        let value = Some(serde_json::json!(newest));
        Ok((Some(Change { key, version, value, expires: Some(expires) }), previous))
    }

    /// Keeps a picture that an event is about to name.
    pub async fn take_picture(&self, key: &KeyFor, id: &str, name: &str, bytes: &[u8]) -> Result<(), Refused> {
        let begins: &[u8] = if name.ends_with(".png") { b"\x89PNG\r\n\x1a\n" } else { b"\xff\xd8\xff" };
        if !is_picture(name) || !bytes.starts_with(begins) {
            return Err(Refused::invalid("a picture is a PNG or a JPEG, and called by its number"));
        }
        self.has_room(SPARE).await?;
        loop {
            let Known { key, run: Found { value: mut run, version }, .. } = self.own(key, id).await?;
            if !run.takes_more() {
                return Err(run.takes_nothing());
            }
            run.bytes += bytes.len() as u64;
            run.heard = clock();
            if run.bytes > MOST {
                return Err(Refused::invalid("this run is too large to be kept"));
            }
            let expires = run.expires(self.keep_runs);
            let change = Change { expires: Some(expires), ..changed(key, version, &run) };
            if self.store.write(vec![change]).await? {
                self.store.keep(file_name(id, name), bytes, expires).await?;
                break;
            }
        }
        // It may have been removed in the meantime, and the picture came too late for that.
        if self.known(id).await?.is_none() {
            self.store.drop(file_name(id, "")).await?;
            return Err(no_run());
        }
        Ok(())
    }

    async fn read_by(&self, reader: &Reader, id: &str) -> Result<Known, Refused> {
        match reader {
            Reader::Somebody(me) => self.seen(me, id, Role::Viewer).await,
            Reader::Project(key) => self.own(key, id).await,
        }
    }

    pub async fn run(&self, reader: &Reader, id: &str) -> Result<Run, Refused> {
        let known = self.read_by(reader, id).await?;
        Ok(known.run.value.shown(&known.account))
    }

    /// What became of a run and why, for a coding agent or a terminal.
    pub async fn text(&self, reader: &Reader, id: &str) -> Result<String, Refused> {
        /// How many lines of a screen are printed. A long page has thousands.
        const SCREEN: usize = 100;
        let Known { account, run, .. } = self.read_by(reader, id).await?;
        let run = run.value;
        let story = self.story(id, "").await?;
        let on_main = if run.failed > 0 { self.on_main(&account, &run).await? } else { None };
        let state = serde_json::to_value(run.state()).map_err(PluginError::internal)?;
        let mut text = format!("{} {}", run.project, state.as_str().unwrap_or_default());
        for (what, value) in [("branch", &run.branch), ("commit", &run.commit)] {
            if let Some(value) = value {
                let _ = write!(text, ", {what} {value}");
            }
        }
        let _ = writeln!(text, "\n{} of {} tests ran, {} failed", run.done, run.tests, run.failed);
        if let Some(why) = &run.why {
            let _ = writeln!(text, "{why}");
        }
        for reason in story.reasons() {
            let _ = writeln!(text, "\n✗ {}\n  {}:{}", reason.titles.join(" › "), reason.file, reason.line);
            if let (Some(step), Some(title)) = (reason.step, &reason.title) {
                let _ = writeln!(text, "  step {step}: {title}");
            }
            for line in reason.error.lines() {
                let _ = writeln!(text, "    {line}");
            }
            if !reason.similar.is_empty() {
                let _ = writeln!(text, "  the closest: {}", reason.similar.join(", "));
            }
            if let Some(seen) = &reason.seen {
                let _ = writeln!(text, "  on the screen then: {} {}", seen.title, seen.url.as_deref().unwrap_or_default());
                for line in seen.lines.iter().take(SCREEN) {
                    let _ = writeln!(text, "    {line}");
                }
                if seen.lines.len() > SCREEN {
                    let _ = writeln!(text, "    … {} more, on the page of the run", seen.lines.len() - SCREEN);
                }
            } else if let Some(screen) = &reason.text {
                let _ = writeln!(text, "  on the screen then:");
                for line in screen.lines() {
                    let _ = writeln!(text, "    {line}");
                }
            }
            if !reason.troubles.is_empty() {
                let _ = writeln!(text, "  what else went wrong in the page:");
                for trouble in &reason.troubles {
                    let _ = writeln!(text, "    {trouble}");
                }
            }
            if let Some(Main { branch, run, reasons }) = &on_main {
                let too =
                    if reasons.contains(&reason.essence()) { "fails for the same reason on" } else { "does not fail so on" };
                let _ = writeln!(text, "  {too} {branch}: its newest run is {run}");
            }
            if reason.tests > 1 {
                let _ = writeln!(text, "  {} more failed for the same reason", reason.tests - 1);
            }
            let _ = writeln!(text, "  again: everytest check {}:{}", reason.file, reason.line);
        }
        // Whoever sent the run chose the words, and they go to a terminal.
        Ok(text.replace(|letter: char| letter.is_control() && letter != '\n', ""))
    }

    /// What to compare a run with, if it is of another branch.
    async fn on_main(&self, account: &str, run: &Kept) -> Result<Option<Main>, PluginError> {
        const MAIN: [&str; 2] = ["main", "master"];
        if run.branch.as_deref().is_none_or(|branch| MAIN.contains(&branch)) {
            return Ok(None);
        }
        for main in MAIN {
            if let Some(newest) = self.store.read::<Newest>(newest_key(account, &run.project, Some(main))).await? {
                let Newest { run, reasons, .. } = newest.value;
                let reasons = self.store.bring(reasons).await?.iter().map(|known| known.reason.essence()).collect();
                return Ok(Some(Main { branch: main, run, reasons }));
            }
        }
        Ok(None)
    }

    pub async fn picture(&self, reader: &Reader, id: &str, name: &str) -> Result<Vec<u8>, Refused> {
        self.read_by(reader, id).await?;
        if !is_picture(name) {
            return Err(Refused::not_found("there is no such picture"));
        }
        let bytes = self.store.fetch(file_name(id, name)).await?;
        bytes.ok_or_else(|| Refused::not_found("there is no such picture"))
    }

    pub async fn runs(
        &self,
        reader: &Reader,
        account: &str,
        before: Option<u64>,
        limit: usize,
        project: Option<&str>,
    ) -> Result<Runs, Refused> {
        let project = self.project_of(reader, account, project).await?;
        let is_meant = |run: &Kept| project.is_none_or(|project| run.project == project);
        let (runs, more) = self.newest_runs(account, before, limit, is_meant).await?;
        let runs: Vec<_> = runs.into_iter().map(|run| run.shown(account)).collect();
        let next = runs.last().filter(|_| more).map(|run| run.started);
        Ok(Runs { runs, more, next })
    }

    /// Of which project somebody sees the runs, if not of all.
    pub async fn project_of<'a>(
        &self,
        reader: &'a Reader,
        account: &str,
        project: Option<&'a str>,
    ) -> Result<Option<&'a str>, Refused> {
        match reader {
            Reader::Somebody(me) => {
                self.enter(me, account, Role::Viewer).await?;
                Ok(project)
            }
            Reader::Project(key) if key.account == account && project.is_none_or(|project| project == key.project) => {
                Ok(Some(key.project.as_str()))
            }
            Reader::Project(_) => Err(Refused::forbidden("a key is only for the runs of its project")),
        }
    }

    /// Those that are meant, and whether there are more.
    pub async fn newest_runs(
        &self,
        account: &str,
        before: Option<u64>,
        limit: usize,
        is_meant: impl Fn(&Kept) -> bool,
    ) -> Result<(Vec<Kept>, bool), PluginError> {
        let mut runs = Vec::new();
        let mut after = before.map(backwards);
        loop {
            let page = self.store.page::<Kept>(&format!("run/{account}/"), after.as_deref(), limit + 1).await?;
            let is_last = page.len() <= limit;
            after = page.last().map(|(key, _)| key.clone());
            runs.extend(page.into_iter().map(|(_, run)| run.value).filter(&is_meant));
            if is_last || runs.len() > limit {
                break;
            }
        }
        let more = runs.len() > limit;
        runs.truncate(limit);
        Ok((runs, more))
    }

    pub async fn fixes(&self, me: &str, account: &str) -> Result<Fixes, Refused> {
        /// Among how many of the last runs one is looked for that goes on.
        const LAST: usize = 50;
        self.enter(me, account, Role::Viewer).await?;
        let going = self.store.page::<Kept>(&format!("run/{account}/"), None, LAST).await?;
        let going: Vec<_> = going.into_iter().map(|(_, run)| run.value).filter(|run| run.state() == State::Running).collect();
        let mut newest: Vec<_> = self
            .store
            .list::<Newest>(&format!("newest/{account}/"))
            .await?
            .into_iter()
            .filter_map(|(rest, newest)| Some((rest.split_once(':')?.0.to_owned(), newest.value)))
            .collect();
        newest.sort_by_key(|(_, newest)| std::cmp::Reverse(newest.started));
        let mut projects = BTreeMap::new();
        let mut fixes = Vec::new();
        for (project, Newest { run, branch, started, tests, failing, reasons, .. }) in newest {
            let tested = projects.entry(project.clone()).or_insert((0, 0));
            *tested = (tested.0 + tests, tested.1 + failing);
            let again = going.iter().find(|other| other.project == project && other.branch == branch && other.started > started);
            let again = again.map(|run| Again { run: run.id.clone(), by: run.by.clone(), since: run.started });
            if fixes.len() >= FIXES {
                continue;
            }
            let reasons: Vec<Since> = self.store.bring(reasons).await?;
            fixes.extend(reasons.into_iter().map(|Since { since, reason }| Fix {
                project: project.clone(),
                branch: branch.clone(),
                run: run.clone(),
                reason,
                since,
                again: again.clone(),
            }));
        }
        let projects: Vec<_> = projects.into_iter().map(|(id, (tests, failing))| Tested { id, tests, failing }).collect();
        let sum = |count: fn(&Tested) -> usize| projects.iter().map(count).sum();
        Ok(Fixes { tests: sum(|project| project.tests), failing: sum(|project| project.failing), fixes, projects })
    }

    /// The lines of a run from the line `from` on. While it goes on, more of them come.
    pub async fn follow(self: Arc<Self>, reader: Reader, id: String, from: usize) -> Result<impl Stream<Item = String>, Refused> {
        self.read_by(&reader, &id).await?;
        // Who asks again has whole batches most of the time, and what is before them is not read.
        let is_batch = self.store.read::<serde::de::IgnoredAny>(events_key(&id, from)).await?.is_some();
        let begin = (self, reader, id, if is_batch { from } else { 0 }, 0);
        Ok(unfold(begin, move |(accounts, reader, id, mut at, mut sent)| async move {
            loop {
                // Asked again each time, as somebody may be taken out while they look.
                let run = accounts.read_by(&reader, &id).await.ok()?.run.value;
                if at >= run.lines {
                    if !matches!(run.state(), State::Waiting | State::Running) {
                        return None;
                    }
                    if accounts.clock == Clock::Outside {
                        return None;
                    }
                    sleep(PAUSE).await;
                    continue;
                }
                let lines = accounts.store.read::<Lines>(events_key(&id, at)).await.ok()??.value;
                let text = accounts.store.bring(lines.text).await.ok()?;
                let left_out = from.saturating_sub(at);
                at += text.lines().count();
                let rest: String = text.split_inclusive('\n').skip(left_out).collect();
                // Whoever answers only so much is asked again for the rest.
                if sent > 0 && sent + rest.len() > ANSWER && accounts.clock == Clock::Outside {
                    return None;
                }
                sent += rest.len();
                if !rest.is_empty() {
                    return Some((rest, (accounts, reader, id, at, sent)));
                }
            }
        }))
    }

    pub async fn stop_run(&self, me: &str, id: &str) -> Result<(), Refused> {
        self.seen(me, id, Role::Member).await?;
        self.stop(id).await
    }

    /// The same for whoever sends the run.
    pub async fn stop_own_run(&self, key: &KeyFor, id: &str) -> Result<(), Refused> {
        self.own(key, id).await?;
        self.stop(id).await
    }

    /// Ends a run that waits or goes on, and takes its machines at once. One that is over only gives them back.
    async fn stop(&self, id: &str) -> Result<(), Refused> {
        while let Some(Known { account, key, run: Found { value: mut run, version }, .. }) = self.known(id).await? {
            let mut changes = Vec::new();
            if matches!(run.state(), State::Waiting | State::Running) {
                (run.state, run.why) = (State::Stopped, Some("somebody stopped it".into()));
                changes = self.news(&account, &run, &[Happened::Stopped], &Details::default()).await?;
            } else if run.machines.is_empty() || run.is_let_go {
                break;
            }
            run.is_let_go = true;
            changes.push(Change { expires: Some(run.expires(self.keep_runs)), ..changed(key, version, &run) });
            if self.store.write(changes).await? {
                self.news.is_there();
                self.step().await;
                break;
            }
        }
        Ok(())
    }

    /// Removes a run and everything that belongs to it.
    pub async fn end_run(&self, me: &str, id: &str) -> Result<(), Refused> {
        self.seen(me, id, Role::Owner).await?;
        Ok(self.forget(id).await?)
    }

    async fn forget(&self, id: &str) -> Result<(), PluginError> {
        while let Some(Known { account, key, place, run }) = self.known(id).await? {
            let mut changes = vec![removed(key, run.version), removed(place_key(id), place.version)];
            // If the server ends before the rest is gone, the next one finds it by this.
            let left = self.store.read::<Leaving>(leaving_key(id)).await?;
            changes.extend(left.is_none().then(|| new(leaving_key(id), &Leaving {}, None)));
            let newest = newest_key(&account, &run.value.project, run.value.branch.as_deref());
            if let Some(found) = self.store.read::<Newest>(newest.clone()).await?.filter(|newest| newest.value.run == id) {
                changes.push(removed(newest, found.version));
            }
            if self.store.write(changes).await? {
                break;
            }
        }
        self.clear(id).await
    }

    /// Goes on with what [`Self::forget`] could not finish.
    pub async fn clear_rest(&self) -> Result<(), PluginError> {
        for (id, _) in self.store.list::<Leaving>("leaving/").await? {
            self.clear(&id).await?;
        }
        Ok(())
    }

    /// Removes what belongs to a run that is gone itself.
    async fn clear(&self, id: &str) -> Result<(), PluginError> {
        // Nobody writes them any more, so it goes on until there are none.
        for group in [format!("events/{id}/"), body_group(id)] {
            loop {
                let entries = self.store.page::<serde::de::IgnoredAny>(&group, None, AT_ONCE).await?;
                if entries.is_empty() {
                    break;
                }
                let changes = entries.into_iter().map(|(name, entry)| removed(format!("{group}{name}"), entry.version));
                self.store.write(changes.collect()).await?;
            }
        }
        self.without_outcomes(id).await?;
        self.store.drop(file_name(id, "")).await?;
        if let Some(left) = self.store.read::<Leaving>(leaving_key(id)).await? {
            self.store.write(vec![removed(leaving_key(id), left.version)]).await?;
        }
        Ok(())
    }

    /// Removes the runs of an account, or only those of one of its projects.
    pub async fn forget_runs(&self, account: &str, project: Option<&str>) -> Result<(), PluginError> {
        let runs = self.store.list::<Kept>(&format!("run/{account}/")).await?.into_iter().map(|(_, run)| run.value);
        let meant: HashSet<_> =
            runs.filter(|run| project.is_none_or(|project| run.project == project)).map(|run| run.id).collect();
        for id in meant {
            self.forget(&id).await?;
        }
        self.forget_packs(account, project).await
    }

    /// What lets an account count its runs from 1 again.
    pub async fn without_count(&self, account: &str) -> Result<Option<Change>, PluginError> {
        let count = self.store.read::<Count>(count_key(account)).await?;
        Ok(count.map(|count| removed(count_key(account), count.version)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_of_the_recorder_have_a_name() {
        assert!(is_picture("1.png") && is_picture("204.jpg"));
        for name in ["", ".png", "1.svg", "1.html", "../1.png", "a.png", "1.png/", "0000000001.png"] {
            assert!(!is_picture(name), "{name}");
        }
    }

    #[test]
    fn newer_runs_are_sorted_first() {
        assert!(run_key("acme", 1_798_500_000_001) < run_key("acme", 1_798_500_000_000));
        assert!(run_key("acme", 10_000_000_000_000) < run_key("acme", 1_798_500_000_000));
    }
}
