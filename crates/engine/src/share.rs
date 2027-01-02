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
const AWAY: Duration = if cfg!(test) { Duration::from_millis(200) } else { Duration::from_secs(30) };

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
    Over(std::result::Result<(), String>),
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
    /// Whether it knows that nothing more comes.
    is_closed: bool,
    is_gone: bool,
}

impl Hand {
    fn takes_more(&self) -> bool {
        !self.is_gone && !self.is_closed
    }
}

/// What is known of a test.
#[derive(Default, Clone)]
struct State {
    /// Whose results count.
    machine: Option<usize>,
    is_over: bool,
    is_left_out: bool,
    has_failed: bool,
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
    /// Whether all tests are done, and the last machine knows that nothing more comes.
    is_closed: bool,
    has_deadline: bool,
    /// The tries that no plugin knows of yet, as those want the files that a try names.
    untold: Vec<(usize, u32, Tried, bool)>,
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
        is_closed: false,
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
        untold: Vec::new(),
        problems: Vec::new(),
    };
    while round.hands.iter().any(|hand| !hand.is_gone) {
        let since = round.hands.iter().filter(|hand| !hand.is_gone).filter_map(|hand| hand.away).min();
        // Without another machine there is nobody to go on, so it may come back for as long as it is tried.
        let patience = since.filter(|_| round.hands.iter().any(|hand| hand.takes_more() && hand.away.is_none()));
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
                    let open = std::mem::take(&mut self.hands[machine].open);
                    self.name_missing(machine, &open);
                }
            }
            News::Away(is_away) => self.hands[machine].away = is_away.then(Instant::now),
            News::Stopped => {
                self.hands[machine].is_gone = true;
                self.is_full = true;
                self.pool.clear();
            }
            // One that never got ready is no loss, but what went wrong after its tests counts.
            News::Over(Err(why)) if self.hands[machine].is_closed && self.hands[machine].workers.is_some() => {
                self.hands[machine].is_gone = true;
                self.problems.push(format!("{}: {why}", self.hands[machine].name));
            }
            News::Over(Err(why)) => self.give_up(machine, &why),
            News::Over(Ok(())) => {
                if self.hands[machine].is_closed || self.is_full {
                    self.hands[machine].is_gone = true;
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

    /// Names the tests that a machine says are done without a word on how they went.
    fn name_missing(&self, machine: usize, open: &[usize]) {
        for test in open.iter().flat_map(|entry| &self.entries[*entry]) {
            let state = &self.states[*test];
            let was_given_up = self.is_full || self.abandoned.contains(&self.tests[*test].project);
            if !state.is_over && !state.is_left_out && !was_given_up {
                let (name, test) = (&self.hands[machine].name, &self.names[*test]);
                self.console.error_line(format_args!("  ! {name} is done, but did not say how \"{test}\" went"));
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
            self.forget(test);
        }
        self.states[test] = State { machine: Some(machine), ..State::default() };
        for tried in self.tries.remove(&(machine, test)).unwrap_or_default() {
            self.record(test, tried);
        }
    }

    fn forget(&mut self, test: usize) {
        self.report.forget(&self.tests[test]);
        self.untold.retain(|(index, ..)| *index != test);
    }

    fn record(&mut self, index: usize, (run, is_over): Try) {
        let tests = self.tests;
        let test = &tests[index];
        let Some(run) = run else {
            self.states[index].is_left_out = true;
            self.report.leave_out(test);
            return self.settle(index);
        };
        let attempt = self.report.attempt(test);
        if self.console.is_followed() {
            self.untold.push((index, attempt, run.clone(), is_over));
        }
        let has_failed = run.result.status == Status::Failed;
        let state = &mut self.states[index];
        state.is_left_out = false;
        state.is_over |= is_over;
        state.has_failed = is_over && has_failed;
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
        let there = self.hands.iter().filter(|hand| hand.takes_more()).count();
        for machine in 0..self.hands.len() {
            let hand = &self.hands[machine];
            let Some(workers) = hand.workers.filter(|_| hand.takes_more() && hand.away.is_none()) else { continue };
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
        if !self.pool.is_empty() || self.hands.iter().any(|hand| !hand.is_gone && !hand.open.is_empty()) {
            return;
        }
        // Until the files of all others are here one stays, as it has to run the tests of those that are lost.
        let mut there: Vec<_> = (0..self.hands.len()).filter(|machine| !self.hands[*machine].is_gone).collect();
        if there.len() > 1 {
            let can_stay = |machine: &usize| {
                let hand = &self.hands[*machine];
                hand.workers.is_some() && hand.takes_more() && hand.away.is_none()
            };
            let Some(stays) = there.iter().position(can_stay) else { return };
            there.remove(stays);
        } else {
            self.is_closed = !there.is_empty();
        }
        for machine in there {
            if !std::mem::replace(&mut self.hands[machine].is_closed, true) {
                self.send(machine, vec![None]);
            }
        }
    }

    /// Goes on without a machine: the others run what it had. All of it, as nobody knows what files its
    /// tests left there.
    fn give_up(&mut self, machine: usize, why: &str) {
        self.hands[machine].is_gone = true;
        self.hands[machine].list = None;
        let name = self.hands[machine].name.clone();
        let has_others = self.hands.iter().any(Hand::takes_more);
        if !has_others {
            self.problems.push(format!("{name}: {why}"));
            return;
        }
        for test in 0..self.tests.len() {
            self.tries.remove(&(machine, test));
            // What does not run again keeps what is known of it.
            let runs_again = !self.is_full && !self.abandoned.contains(&self.tests[test].project);
            if self.states[test].machine == Some(machine) && runs_again {
                self.forget(test);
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
        let run = match count {
            0 => String::new(),
            1 => ". The test it had runs on another machine".to_owned(),
            _ => format!(". The {count} tests it had run on the other machines"),
        };
        self.console.error_line(format_args!("  ! {name} is gone: {why}{run}"));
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
        for (index, attempt, mut run, is_over) in std::mem::take(&mut self.untold) {
            let test = &self.tests[index];
            self.console.began_afar(&test.id, attempt, run.place.1, run.began);
            event::afterwards(&test.id, &mut run.result).into_iter().for_each(|event| self.console.happened(|| event));
            self.console.happened(|| run.event(test, attempt, is_over));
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
        Ok(passed && is_whole && self.problems.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;
    use crate::{Output, report::Reporters};

    /// What a machine does with a test: how it ends, or nothing any more.
    type Does = fn(machine: usize, title: &str) -> Option<Status>;

    fn test(project: usize, title: &str, group: &str) -> Test {
        Test { project, file: "a.ts".into(), titles: vec![title.into()], group: group.into(), ..Test::default() }
    }

    /// Runs `tests` on two machines. Answers whether they passed, what the report says, and which machine ran what.
    async fn shared(mut tests: Vec<Test>, limit: usize, does: Does) -> (bool, String, Vec<(usize, String)>) {
        tests.iter_mut().enumerate().for_each(|(index, test)| (test.index, test.id) = (index, index.to_string()));
        let root = std::env::temp_dir().join(format!("everytest-share-{}-{}", std::process::id(), tests.len()));
        std::fs::create_dir_all(&root).unwrap();
        let config: Config = serde_json::from_value(json!({
            "root": root, "test_root": root, "workers": null, "forbid_only": false, "max_failures": limit, "shard": null,
            "global_timeout": 0, "fail_on_flaky_tests": false, "quiet": false, "reporter": [["list"]], "global_setup": false,
            "global_teardown": false, "web_servers": [], "projects": [
                { "name": "shop", "dependencies": ["setup"], "browser": "chromium" },
                { "name": "setup", "dependencies": [], "browser": "chromium" },
            ],
        }))
        .unwrap();
        let env = HashMap::new();
        let reporters = Reporters::read(&config.reporter, &env, &root, &root, None);
        let console = Console::default();
        let (printer, mut printed) = unbounded_channel();
        console.connect(Some(printer));
        let (say, news) = unbounded_channel();
        let did = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut all = Vec::new();
        for machine in 0..2 {
            let (list, mut lines) = unbounded_channel::<Vec<parts::Line>>();
            all.push(Machine { name: format!("m{machine}"), list });
            let (say, did) = (say.clone(), did.clone());
            tokio::spawn(async move {
                let say = |news| say.send((machine, news)).unwrap_or_default();
                let run = |name: &str, failed: bool| {
                    let status = if failed { "failed" } else { "passed" };
                    let result = json!({ "status": status, "duration": 1.0, "errors": [], "steps": [], "page_errors": [] });
                    let result = serde_json::from_value(result).unwrap();
                    let run = Some(Box::new(Tried { result, place: (0, 0), began: SystemTime::now() }));
                    say(News::Ran { name: name.to_owned(), run, is_over: true });
                };
                let works = |name: &str| {
                    let title = name.rsplit(" › ").next().unwrap_or_default().to_owned();
                    let status = does(machine, &title);
                    did.lock().unwrap().push((machine, title.clone()));
                    if title == "mute" {
                        return true;
                    }
                    status.inspect(|status| run(name, *status == Status::Failed)).is_some()
                };
                works("setup › a.ts › setup");
                let mut count = 0;
                say(News::Idle { workers: 1, lines: 0, now: SystemTime::now() });
                while let Some(more) = lines.recv().await {
                    for line in more {
                        count += 1;
                        let Some(names) = line else { return say(News::Over(Ok(()))) };
                        for name in names {
                            if !works(&name) {
                                return say(News::Over(Err("it burned down".to_owned())));
                            }
                            tokio::time::sleep(Duration::from_millis(2)).await;
                        }
                    }
                    say(News::Idle { workers: 1, lines: count, now: SystemTime::now() });
                    if does(machine, "rest").is_none() {
                        say(News::Away(true));
                        while lines.recv().await.is_some() {}
                        return;
                    }
                }
            });
        }
        drop(say);
        let report = Report::new(&config, &reporters, &env, &tests, &console, false);
        let machines = Machines { all, news };
        let passed = run(&tests, &config, [1].into(), report, &console, Instant::now(), machines).await.unwrap();
        console.connect(None);
        let mut said = String::new();
        while let Ok(output) = printed.try_recv() {
            if let Output::Out(text) | Output::Err(text) = output {
                said += &text;
            }
        }
        std::fs::remove_dir_all(root).unwrap();
        let did = did.lock().unwrap().clone();
        (passed, said, did)
    }

    fn times(did: &[(usize, String)], title: &str) -> usize {
        did.iter().filter(|(_, done)| done == title).count()
    }

    #[tokio::test]
    async fn every_test_runs_once_and_what_all_need_on_each() {
        let mut tests = vec![test(1, "setup", "setup")];
        tests.extend((0..20).map(|index| test(0, &format!("t{index}"), &format!("g{}", index / 2))));
        let (passed, said, did) = shared(tests, 0, |_, _| Some(Status::Passed)).await;
        assert!(passed && said.contains("21 passed"), "{said}");
        assert!((0..20).all(|index| times(&did, &format!("t{index}")) == 1) && times(&did, "setup") == 2);
        // Those of a group stay on one machine.
        let on = |title: &str| did.iter().find(|(_, done)| done == title).unwrap().0;
        assert!((0..10).all(|group| on(&format!("t{}", group * 2)) == on(&format!("t{}", group * 2 + 1))));
        assert!((0..2).all(|machine| did.iter().filter(|(on, _)| *on == machine).count() > 1));
    }

    #[tokio::test]
    async fn others_run_what_a_lost_machine_had() {
        let mut tests = vec![test(1, "setup", "setup")];
        tests.extend((0..22).map(|index| test(0, &format!("t{index}"), &index.to_string())));
        let does: Does = |machine, title| (machine == 1 || title == "setup" || title == "t0").then_some(Status::Passed);
        let (passed, said, did) = shared(tests, 0, does).await;
        assert!(passed && said.contains("23 passed"), "{said}");
        assert!(said.contains("! m0 is gone: it burned down. The "), "{said}");
        assert!((0..22).all(|index| did.contains(&(1, format!("t{index}")))));
    }

    #[tokio::test]
    async fn names_a_test_that_no_machine_speaks_of() {
        let tests = vec![test(1, "setup", "setup"), test(0, "t0", "0"), test(0, "mute", "1")];
        let (passed, said, _) = shared(tests, 0, |_, _| Some(Status::Passed)).await;
        assert!(!passed && said.contains("1 did not run"), "{said}");
        assert!(said.contains("is done, but did not say how \"shop › a.ts › mute\" went"), "{said}");
    }

    #[tokio::test]
    async fn one_stays_until_the_others_are_home() {
        // So few that each has its part at once.
        let mut tests = vec![test(1, "setup", "setup")];
        tests.extend((0..4).map(|index| test(0, &format!("t{index}"), &index.to_string())));
        let does: Does = |machine, title| (machine == 0 || title != "rest").then_some(Status::Passed);
        let shared = tokio::time::timeout(Duration::from_secs(20), shared(tests, 0, does));
        let (passed, said, did) = shared.await.expect("it waits for a machine that is lost");
        assert!(passed && said.contains("5 passed"), "{said}");
        assert!(said.contains("! m1 is gone: no connection for "), "{said}");
        assert!((0..4).all(|index| did.contains(&(0, format!("t{index}")))));
    }

    #[tokio::test]
    async fn without_any_machine_nothing_passes() {
        let mut tests = vec![test(1, "setup", "setup")];
        tests.extend((0..23).map(|index| test(0, &format!("t{index}"), &index.to_string())));
        let (passed, said, _) = shared(tests, 0, |_, title| (title == "setup" || title == "t0").then_some(Status::Passed)).await;
        assert!(!passed && said.contains("did not run") && said.contains("it burned down"), "{said}");
    }

    #[tokio::test]
    async fn what_all_need_has_failed_if_it_did_anywhere() {
        let mut tests = vec![test(1, "setup", "setup")];
        tests.extend((0..24).map(|index| test(0, &format!("t{index}"), &index.to_string())));
        let does: Does = |machine, title| Some(if machine == 1 && title == "setup" { Status::Failed } else { Status::Passed });
        let (passed, said, _) = shared(tests, 0, does).await;
        assert!(!passed && said.contains("1 failed"), "{said}");
    }

    #[tokio::test]
    async fn begins_nothing_more_after_enough_failures() {
        let mut tests = vec![test(1, "setup", "setup")];
        tests.extend((0..60).map(|index| test(0, &format!("t{index}"), &index.to_string())));
        let does: Does = |_, title| Some(if title == "setup" { Status::Passed } else { Status::Failed });
        let (passed, said, did) = shared(tests, 1, does).await;
        assert!(!passed && did.len() < 62, "{said}");
    }
}
