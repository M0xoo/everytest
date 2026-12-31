//! Shares the tests of a run between machines, and makes one report of what those say.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    time::{Duration, Instant, SystemTime},
};

use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender},
    time::timeout_at,
};

use crate::{
    Error, Result, event,
    output::Console,
    parts,
    report::{Report, Run as Tried},
    schedule::dependents,
    worker::{Config, Status, Test},
};

/// How long a machine that others can stand in for may be away.
const AWAY: Duration = Duration::from_secs(30);

/// The machines of a run.
pub struct Machines {
    pub all: Vec<Machine>,
    /// What they say, and which of them does.
    pub news: UnboundedReceiver<(usize, News)>,
}

pub struct Machine {
    pub name: String,
    /// Takes more lines for the list that [`parts::Given`] reads there. Closed for one that is given up.
    pub list: UnboundedSender<Vec<parts::Line>>,
}

pub enum News {
    /// How a test went, as [`crate::Output::Ran`] has it.
    Ran { name: String, run: Option<Box<Tried>>, is_over: bool },
    /// Everything on this many lines of its list is done.
    Idle { workers: usize, lines: usize, now: SystemTime },
    /// The connection to it is lost, or there again.
    Away(bool),
    /// Somebody ended the run.
    Stopped,
    /// Its part is over, and what that left is here; or why there is none.
    Over(std::result::Result<bool, String>),
}

/// A machine during the run.
struct Hand {
    name: String,
    /// `None` once it gets nothing more.
    list: Option<UnboundedSender<Vec<parts::Line>>>,
    /// How many tests it runs at once, once it is ready.
    workers: Option<usize>,
    /// How many workers those before it have.
    before: usize,
    /// How far its clock is ahead, in seconds.
    ahead: f64,
    lines: usize,
    /// The entries it got, and those of them that are not done.
    got: Vec<usize>,
    open: Vec<usize>,
    away: Option<Instant>,
    is_gone: bool,
}

/// What is known of a test.
#[derive(Default, Clone)]
struct State {
    /// Whose results count.
    machine: Option<usize>,
    is_over: bool,
    is_left_out: bool,
    has_failed: bool,
    /// Whether its results name files that are still on the machine.
    has_files: bool,
}

/// `None` for a try that did not happen.
type Try = (Option<Tried>, bool);

struct Round<'r> {
    tests: &'r [Test],
    console: &'r Console,
    report: Report<'r>,
    /// The tests that run in one worker together, and which of these each test is in.
    entries: Vec<Vec<usize>>,
    entry: HashMap<usize, usize>,
    names: Vec<String>,
    places: HashMap<String, usize>,
    pool: VecDeque<usize>,
    hands: Vec<Hand>,
    states: Vec<State>,
    /// What a machine said about a test before that was over there, or whose results do not count.
    tries: HashMap<(usize, usize), Vec<Try>>,
    /// The projects that run everywhere.
    needed: BTreeSet<usize>,
    dependents: Vec<BTreeSet<usize>>,
    /// The index of each worker of each machine.
    workers: HashMap<(usize, usize), usize>,
    /// Those that do not run any more, as one they depend on failed.
    abandoned: BTreeSet<usize>,
    limit: usize,
    /// Whether so many tests failed that no more begin.
    is_full: bool,
    /// Whether every machine knows that nothing more comes.
    is_closed: bool,
    has_deadline: bool,
    /// The machines that say their part failed.
    failed_there: Vec<String>,
    /// What went wrong that no test says.
    problems: Vec<String>,
}

/// Runs the tests on the machines to the end and prints the report.
pub async fn run(
    tests: &[Test],
    config: &Config,
    needed: BTreeSet<usize>,
    report: Report<'_>,
    console: &Console,
    started: Instant,
    machines: Machines,
) -> Result<bool> {
    let Machines { all, mut news } = machines;
    let named = |test: &Test| parts::name(test, &config.projects, &config.root);
    let names: Vec<_> = tests.iter().map(named).collect();
    let places: HashMap<String, usize> = names.iter().cloned().zip(0..).collect();
    let mut groups: HashMap<&str, usize> = HashMap::new();
    let mut entries: Vec<Vec<usize>> = Vec::new();
    let mut entry = HashMap::new();
    for (index, test) in tests.iter().enumerate().filter(|(_, test)| !needed.contains(&test.project)) {
        let place = *groups.entry(&test.group).or_insert(entries.len());
        if place == entries.len() {
            entries.push(Vec::new());
        }
        entries[place].push(index);
        entry.insert(index, place);
    }
    let hand = |Machine { name, list }| Hand {
        name,
        list: Some(list),
        workers: None,
        before: 0,
        ahead: 0.0,
        lines: 0,
        got: Vec::new(),
        open: Vec::new(),
        away: None,
        is_gone: false,
    };
    let mut round = Round {
        tests,
        console,
        report,
        pool: (0..entries.len()).collect(),
        entries,
        entry,
        names,
        places,
        hands: all.into_iter().map(hand).collect(),
        states: vec![State::default(); tests.len()],
        tries: HashMap::new(),
        needed,
        dependents: (0..config.projects.len()).map(|index| dependents(index, &config.projects)).collect(),
        workers: HashMap::new(),
        abandoned: BTreeSet::new(),
        limit: config.max_failures,
        is_full: false,
        is_closed: false,
        has_deadline: config.global_timeout > 0,
        failed_there: Vec::new(),
        problems: Vec::new(),
    };
    while round.hands.iter().any(|hand| !hand.is_gone) {
        let since = round.hands.iter().filter(|hand| !hand.is_gone).filter_map(|hand| hand.away).min();
        // Without another machine there is nobody to go on, so it may come back for as long as it is tried.
        let patience = since.filter(|_| round.hands.iter().any(|hand| !hand.is_gone && hand.away.is_none()));
        let next = match patience {
            Some(since) => timeout_at((since + AWAY).into(), news.recv()).await,
            None => Ok(news.recv().await),
        };
        match next {
            Ok(Some((machine, news))) => round.hear(machine, news),
            Ok(None) => break,
            Err(_) => {
                let late = |hand: &Hand| !hand.is_gone && hand.away.is_some_and(|since| since.elapsed() >= AWAY);
                let late: Vec<_> = (0..round.hands.len()).filter(|machine| late(&round.hands[*machine])).collect();
                for machine in late {
                    round.give_up(machine, &format!("no connection for {} s", AWAY.as_secs()));
                }
            }
        }
        round.hand_out();
    }
    round.finish(started.elapsed(), config.fail_on_flaky_tests)
}

impl Round<'_> {
    fn hear(&mut self, machine: usize, news: News) {
        if self.hands[machine].is_gone {
            return;
        }
        match news {
            News::Ran { name, run, is_over } => {
                if let Some(test) = self.places.get(&name).copied() {
                    let run = run.map(|run| self.seen_from_here(machine, test, *run));
                    self.take(machine, test, (run, is_over));
                }
            }
            News::Idle { workers, lines, now } => {
                if self.hands[machine].workers.is_none() {
                    let since = |time: SystemTime| time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
                    self.hands[machine].before = self.hands.iter().filter_map(|hand| hand.workers).sum();
                    self.hands[machine].workers = Some(workers);
                    self.hands[machine].ahead = since(now) - since(SystemTime::now());
                    self.report.workers = self.hands.iter().filter_map(|hand| hand.workers).sum();
                }
                if lines == self.hands[machine].lines {
                    self.hands[machine].open.clear();
                }
            }
            News::Away(is_away) => self.hands[machine].away = is_away.then(Instant::now),
            News::Stopped => {
                self.hands[machine].is_gone = true;
                self.is_full = true;
                self.pool.clear();
            }
            News::Over(Err(why)) if self.is_closed => {
                self.hands[machine].is_gone = true;
                self.problems.push(format!("{}: {why}", self.hands[machine].name));
            }
            News::Over(Err(why)) => self.give_up(machine, &why),
            News::Over(Ok(passed)) => {
                self.states.iter_mut().filter(|state| state.machine == Some(machine)).for_each(|state| state.has_files = false);
                if self.is_closed || self.is_full {
                    self.hands[machine].is_gone = true;
                    self.failed_there.extend((!passed).then(|| self.hands[machine].name.clone()));
                } else if self.has_deadline {
                    self.hands[machine].is_gone = true;
                    self.is_full = true;
                    self.pool.clear();
                    self.problems.push("the run took longer than it may".to_owned());
                } else {
                    self.give_up(machine, "it ended too early");
                }
            }
        }
    }

    /// The same with the clock, the workers and the test of this side.
    fn seen_from_here(&mut self, machine: usize, test: usize, mut run: Tried) -> Tried {
        let next = self.workers.len();
        let hand = &self.hands[machine];
        run.result.index = self.tests[test].index;
        run.place = (*self.workers.entry((machine, run.place.0)).or_insert(next), hand.before + run.place.1);
        let ahead = Duration::from_secs_f64(hand.ahead.abs());
        let began = if hand.ahead > 0.0 { run.began.checked_sub(ahead) } else { run.began.checked_add(ahead) };
        run.began = began.unwrap_or(run.began);
        run
    }

    /// Takes in a try. All tries that count are from the first machine on which the test is over, but what every machine runs
    /// has failed if it did so anywhere.
    fn take(&mut self, machine: usize, test: usize, tried: Try) {
        let has_failed = tried.1 && tried.0.as_ref().is_some_and(|run| run.result.status == Status::Failed);
        let State { machine: whose, has_failed: had_failed, .. } = self.states[test];
        if whose == Some(machine) {
            return self.record(test, tried);
        }
        let is_needed = self.needed.contains(&self.tests[test].project);
        if whose.is_some() && !is_needed {
            return;
        }
        let is_over = tried.1;
        self.states[test].is_left_out |= whose.is_none() && tried.0.is_none();
        self.tries.entry((machine, test)).or_default().push(tried);
        if is_over && (whose.is_none() || has_failed && !had_failed) {
            self.count(machine, test);
        }
        self.settle(test);
    }

    /// From now on the results from this machine are those of the test.
    fn count(&mut self, machine: usize, test: usize) {
        if self.states[test].machine.is_some() {
            self.report.forget(&self.tests[test]);
        }
        self.states[test] = State { machine: Some(machine), ..State::default() };
        for tried in self.tries.remove(&(machine, test)).unwrap_or_default() {
            self.record(test, tried);
        }
    }

    fn record(&mut self, index: usize, (run, is_over): Try) {
        let tests = self.tests;
        let test = &tests[index];
        let Some(mut run) = run else {
            self.states[index].is_left_out = true;
            self.report.leave_out(test);
            return self.settle(index);
        };
        let attempt = self.report.attempt(test);
        self.console.began_afar(&test.id, attempt, run.place.1, run.began);
        if self.console.is_followed() {
            event::afterwards(&test.id, &mut run.result).into_iter().for_each(|event| self.console.happened(|| event));
        }
        self.console.happened(|| run.event(test, attempt, is_over));
        let has_failed = run.result.status == Status::Failed;
        let state = &mut self.states[index];
        state.is_left_out = false;
        state.is_over |= is_over;
        state.has_failed = is_over && has_failed;
        state.has_files |= run.result.attachments.iter().any(|attachment| attachment["path"].is_string());
        self.report.record(test.project, &test.file, run, is_over);
        if !has_failed && test.serial.is_some() {
            // Those after it have their next try now.
            for other in self.together(index).into_iter().filter(|other| tests[*other].serial == test.serial) {
                self.states[other].is_left_out = false;
            }
        }
        if is_over && has_failed {
            self.abandoned.extend(&self.dependents[test.project]);
            self.pool.retain(|entry| !self.abandoned.contains(&tests[self.entries[*entry][0]].project));
            let failures = tests.iter().zip(&self.states).filter(|(test, state)| state.has_failed && !test.is_aside()).count();
            if self.limit > 0 && failures >= self.limit && !self.is_full {
                self.is_full = true;
                self.pool.clear();
                (0..self.hands.len()).for_each(|machine| self.send(machine, vec![Some(Vec::new())]));
            }
        }
        self.settle(index);
    }

    fn together(&self, test: usize) -> Vec<usize> {
        self.entry.get(&test).map(|entry| self.entries[*entry].clone()).unwrap_or_default()
    }

    /// Notes when the last of the tests that run together is done.
    fn settle(&mut self, test: usize) {
        let is_done = |test: &usize| self.states[*test].is_over || self.states[*test].is_left_out;
        if let Some(entry) = self.entry.get(&test)
            && self.entries[*entry].iter().all(is_done)
        {
            self.hands.iter_mut().for_each(|hand| hand.open.retain(|open| open != entry));
        }
    }

    fn send(&mut self, machine: usize, lines: Vec<parts::Line>) {
        let hand = &mut self.hands[machine];
        hand.lines += lines.len();
        // One that takes nothing any more says itself how it ended.
        let _ = hand.list.as_ref().map(|list| list.send(lines));
    }

    /// Gives every machine enough to do: much at first, so that it never waits, and little in the end, so that all end together.
    fn hand_out(&mut self) {
        if self.is_closed {
            return;
        }
        let there = self.hands.iter().filter(|hand| !hand.is_gone).count();
        for machine in 0..self.hands.len() {
            let hand = &self.hands[machine];
            let Some(workers) = hand.workers.filter(|_| !hand.is_gone && hand.away.is_none()) else { continue };
            let enough = (workers * 2).max(self.pool.len() / (there * 2));
            let more = enough.saturating_sub(hand.open.len()).min(self.pool.len());
            let given: Vec<_> = self.pool.drain(..more).collect();
            if given.is_empty() {
                continue;
            }
            let line = |entry: &usize| Some(self.entries[*entry].iter().map(|test| self.names[*test].clone()).collect());
            let lines = given.iter().map(line).collect();
            self.hands[machine].got.extend(&given);
            self.hands[machine].open.extend(given);
            self.send(machine, lines);
        }
        if self.pool.is_empty() && self.hands.iter().all(|hand| hand.is_gone || hand.open.is_empty()) {
            self.is_closed = true;
            (0..self.hands.len()).for_each(|machine| self.send(machine, vec![None]));
        }
    }

    /// Goes on without a machine: the others run what it had. A result does not count without the files it names.
    fn give_up(&mut self, machine: usize, why: &str) {
        self.hands[machine].is_gone = true;
        self.hands[machine].list = None;
        let name = self.hands[machine].name.clone();
        let has_others = self.hands.iter().any(|hand| !hand.is_gone);
        if self.is_closed || !has_others {
            self.problems.extend((!has_others).then(|| format!("{name}: {why}")));
            self.console.error_line(format_args!("  ! {name} is gone: {why}. What its tests left stays there"));
            return;
        }
        for test in 0..self.tests.len() {
            self.tries.remove(&(machine, test));
            if self.states[test].machine == Some(machine) && self.states[test].has_files {
                self.report.forget(&self.tests[test]);
                self.states[test] = State::default();
                let is_over = |machine: &usize| self.tries.get(&(*machine, test)).is_some_and(|tries| tries.iter().any(|t| t.1));
                if let Some(other) = (0..self.hands.len()).find(is_over) {
                    self.count(other, test);
                }
            }
        }
        let is_open = |entry: &usize| self.entries[*entry].iter().any(|test| !self.states[*test].is_over);
        let goes_on = |entry: &usize| !self.is_full && !self.abandoned.contains(&self.tests[self.entries[*entry][0]].project);
        let again: Vec<_> =
            std::mem::take(&mut self.hands[machine].got).into_iter().filter(|entry| is_open(entry) && goes_on(entry)).collect();
        let mut count = 0;
        for test in again.iter().flat_map(|entry| self.entries[*entry].clone()) {
            self.states[test].is_left_out = false;
            count += usize::from(!self.states[test].is_over);
        }
        self.pool.extend(again);
        let run = if count == 1 { "test it had runs" } else { "tests it had run" };
        self.console.error_line(format_args!("  ! {name} is gone: {why}. The {count} {run} on the other machines"));
    }

    fn finish(mut self, elapsed: Duration, fails_on_flaky: bool) -> Result<bool> {
        // Such as those that were interrupted.
        for test in 0..self.tests.len() {
            let has_said = |machine: &usize| self.tries.contains_key(&(*machine, test));
            if self.states[test].machine.is_none()
                && let Some(machine) = (0..self.hands.len()).find(has_said)
            {
                self.count(machine, test);
            }
        }
        if !self.is_closed && self.states.iter().all(|state| state.machine.is_none()) && !self.problems.is_empty() {
            return Err(Error::Setup(self.problems.join("\n")));
        }
        let left = self
            .tests
            .iter()
            .zip(&self.states)
            .filter(|(test, state)| state.machine.is_none() && !self.abandoned.contains(&test.project));
        let is_whole = self.is_closed || self.is_full || left.count() == 0;
        self.report.stopped = self.problems.first().cloned();
        let passed = self.report.finish(elapsed, fails_on_flaky)?;
        for problem in &self.problems {
            self.console.error_line(format_args!("  ! {problem}"));
        }
        if passed && self.problems.is_empty() {
            for name in &self.failed_there {
                self.console.error_line(format_args!("  ! {name} says that its part failed, though no test did"));
            }
        }
        Ok(passed && is_whole && self.problems.is_empty() && self.failed_there.is_empty())
    }
}
