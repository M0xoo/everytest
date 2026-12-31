//! What the time of a run went on, from the file that a run leaves. Nothing runs again for it.

mod advice;
mod compare;
mod export;
mod text;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};

pub use advice::{Cause, Finding, advise};
pub use compare::{Comparison, compare};
use everytest_protocol::{Phase, phase};
pub use export::trace;
use serde::{Deserialize, Serialize};

use crate::{Error, Result, report::LAST_RUN};

/// How many of the slowest are listed.
const MOST: usize = 10;

/// A run as its file has it.
#[derive(Deserialize)]
pub struct Run {
    duration_ms: f64,
    #[serde(default)]
    workers: usize,
    #[serde(default)]
    processors: usize,
    tests: Vec<Ran>,
    /// The folder of the project, which is left out of what is shown.
    #[serde(skip)]
    root: PathBuf,
}

#[derive(Deserialize)]
struct Ran {
    title: String,
    id: String,
    #[serde(default)]
    worker: usize,
    #[serde(default)]
    began: f64,
    /// Its tries that failed before the last one.
    #[serde(default)]
    tried: Vec<Tried>,
    #[serde(default)]
    verdict: String,
    /// Missing for a test that did not run.
    duration: Option<f64>,
    #[serde(default)]
    phases: Vec<Phase>,
    #[serde(default)]
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Tried {
    worker: usize,
    began: f64,
    duration: f64,
}

#[derive(Deserialize)]
struct Step {
    title: String,
    kind: String,
    start: f64,
    duration: f64,
    location: Option<Location>,
    #[serde(default)]
    phases: Vec<Phase>,
    #[serde(default)]
    steps: Vec<Step>,
}

#[derive(Deserialize, PartialEq)]
struct Location {
    file: PathBuf,
    line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Owner {
    App,
    Test,
    EveryTest,
    Unexplained,
}

impl Owner {
    fn of(kind: &str) -> Self {
        match kind {
            phase::LOAD
            | phase::FIND
            | phase::VISIBLE
            | phase::ENABLED
            | phase::STILL
            | phase::COVERED
            | phase::CONDITION
            | phase::REQUEST
            | phase::HANDLE => Self::App,
            phase::SLEEP | phase::CODE => Self::Test,
            phase::START | phase::CLOSE | phase::INPUT | phase::EVIDENCE | phase::NOTICE | phase::ENGINE => Self::EveryTest,
            // Why a wait ran out is not known: the app may be broken.
            _ => Self::Unexplained,
        }
    }
}

/// Whose time it was, in milliseconds. It adds up to the whole.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Owners {
    pub app: f64,
    pub test: f64,
    pub everytest: f64,
    pub unexplained: f64,
}

/// A part of the time, and what it went on.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Share {
    pub kind: String,
    pub owner: Owner,
    pub ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Profile {
    /// How long the run took.
    pub ms: f64,
    /// How long its tests took, one after another.
    pub tests_ms: f64,
    /// How long the tries took that failed and were run again. Nothing else here has a part of it.
    pub tried_ms: f64,
    /// Tests that did not say what any of their time went on.
    pub silent: usize,
    pub tests: usize,
    pub workers: usize,
    /// The part of the workers' time in which a test ran, from 0 to 1.
    pub busy: f64,
    /// Before the first test began.
    pub before_ms: f64,
    pub owners: Owners,
    pub phases: Vec<Share>,
    pub slowest_tests: Vec<SlowTest>,
    pub slowest_actions: Vec<SlowAction>,
    pub again_and_again: Vec<Repeated>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<End>,
    /// What would make the run faster, the most first.
    pub findings: Vec<Finding>,
}

#[derive(Debug, Serialize)]
pub struct SlowTest {
    pub title: String,
    pub ms: f64,
    pub phases: Vec<Share>,
}

#[derive(Debug, Serialize)]
pub struct SlowAction {
    pub title: String,
    /// The file and the line of the test.
    pub place: String,
    pub ms: f64,
    pub phases: Vec<Share>,
}

/// A fixture or a hook that more than one test had set up.
#[derive(Debug, Serialize)]
pub struct Repeated {
    pub what: String,
    pub times: usize,
    pub ms: f64,
}

/// What the run waited for at its end.
#[derive(Debug, Serialize)]
pub struct End {
    /// The test that ended last.
    pub title: String,
    pub ms: f64,
    /// Its file, if several tests of it ran one after another at the end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// How long no other worker had a test any more.
    pub alone_ms: f64,
}

/// A time that belongs to one phase. All times inside of a test are tenths of a millisecond, whose sums are exact.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Segment<'a> {
    from: u64,
    to: u64,
    kind: &'a str,
    owner: Owner,
    detail: Option<&'a str>,
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a time is never negative, and no run takes that long"
)]
fn tenths(ms: f64) -> u64 {
    (ms.max(0.0) * 10.0).round() as u64
}

#[expect(clippy::cast_precision_loss, reason = "no run takes that long")]
fn ms(tenths: u64) -> f64 {
    tenths as f64 / 10.0
}

impl Run {
    /// Reads the last run of the project in `directory`, or the one that `file` has.
    pub fn read(directory: &Path, file: Option<&Path>) -> Result<Self> {
        let path = file.map_or_else(|| directory.join(LAST_RUN), |file| directory.join(file));
        let content = fs::read(&path).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound if file.is_none() => {
                Error::Setup(format!("there is no last run in {}: everytest check leaves one", directory.display()))
            }
            _ => Error::io(format!("cannot read {}", path.display()))(error),
        })?;
        let mut run: Self = serde_json::from_slice(&content)
            .map_err(|error| Error::Setup(format!("{} is not the file of a run: {error}", path.display())))?;
        // Here, so that no way of showing a run can forget it.
        for test in &mut run.tests {
            test.title = without_secrets(&test.title);
            clean(&mut test.phases, &mut test.steps);
        }
        Ok(Self { root: directory.to_owned(), ..run })
    }

    fn ran(&self) -> impl Iterator<Item = (&Ran, u64)> {
        self.tests.iter().filter_map(|test| Some((test, tenths(test.duration?))))
    }

    fn workers(&self) -> usize {
        let seen = self.ran().map(|(test, _)| test.worker + 1).max().unwrap_or(1);
        self.workers.max(seen)
    }

    /// The file and the line of a step. One from another computer only has the file's name.
    fn place(&self, step: &Step) -> Option<String> {
        let Location { file, line } = step.location.as_ref()?;
        let known = file.strip_prefix(&self.root).unwrap_or(file).to_string_lossy();
        let is_ours = file.starts_with(&self.root);
        // It may come from a system that writes paths in another way.
        let known = if is_ours { &*known } else { known.rsplit(['/', '\\']).next()? };
        Some(format!("{known}:{line}"))
    }
}

impl Ran {
    /// Its project and its file.
    fn file(&self) -> &str {
        self.id.match_indices(" › ").nth(1).map_or(&self.id, |(at, _)| &self.id[..at])
    }

    /// Whether it says nothing of what its time went on.
    fn is_silent(&self) -> bool {
        fn has_phases(step: &Step) -> bool {
            !step.phases.is_empty() || step.steps.iter().any(has_phases)
        }
        self.duration.is_some_and(|ms| ms >= 1.0) && self.phases.is_empty() && !self.steps.iter().any(has_phases)
    }

    /// Gives every moment of the test to one phase.
    fn segments(&self) -> Vec<Segment<'_>> {
        fn add<'a>(steps: &'a [Step], into: &mut Vec<(Option<&'a Step>, &'a Phase)>) {
            for step in steps {
                into.extend(step.phases.iter().rev().map(|phase| (Some(step), phase)));
                add(&step.steps, into);
            }
        }
        let end = tenths(self.duration.unwrap_or_default());
        let mut phases: Vec<_> = self.phases.iter().rev().map(|phase| (None, phase)).collect();
        add(&self.steps, &mut phases);
        let mut edges: BTreeMap<u64, (Vec<usize>, Vec<usize>)> =
            BTreeMap::from([(0, Default::default()), (end, Default::default())]);
        let of = |phase: &Phase| (tenths(phase.at).min(end), tenths(phase.at + phase.ms).min(end));
        for (index, (_, phase)) in phases.iter().enumerate() {
            let (from, to) = of(phase);
            if from < to {
                edges.entry(from).or_default().0.push(index);
                edges.entry(to).or_default().1.push(index);
            }
        }
        // The one that began last comes last, of those that began together the shortest, and of the same the innermost.
        let rank = |index: usize| {
            let (from, to) = of(phases[index].1);
            (from, Reverse(to), index)
        };
        let mut open = BTreeSet::new();
        let mut segments: Vec<Segment> = Vec::new();
        let mut before = 0;
        for (at, (begin, over)) in edges {
            if at > before {
                let phase = open.last().map(|(_, _, index): &(u64, Reverse<u64>, usize)| phases[*index]);
                let kind = phase.map_or(phase::UNEXPLAINED, |(_, phase)| phase.kind.as_str());
                let detail = phase.and_then(|(_, phase)| phase.detail.as_deref());
                let is_meant =
                    kind == phase::LIMIT && phase.and_then(|(step, _)| step).is_some_and(|step| self.may_run_out(step));
                let owner = if is_meant { Owner::Test } else { Owner::of(kind) };
                match segments.last_mut() {
                    Some(last) if last.kind == kind && last.owner == owner && last.detail == detail => last.to = at,
                    _ => segments.push(Segment { from: before, to: at, kind, owner, detail }),
                }
            }
            for index in over {
                open.remove(&rank(index));
            }
            open.extend(begin.into_iter().map(rank));
            before = at;
        }
        segments
    }

    /// Whether the test counts on it that a wait in `step` may run out: it passed, and did not just try again until it came true.
    fn may_run_out(&self, step: &Step) -> bool {
        fn has_run_out(step: &Step) -> bool {
            step.phases.iter().any(|phase| phase.kind == phase::LIMIT) || step.steps.iter().any(has_run_out)
        }
        fn comes_true(steps: &[Step], after: &Step) -> bool {
            steps.iter().any(|step| {
                let is_again = step.start > after.start && step.location.is_some() && step.location == after.location;
                (is_again && !has_run_out(step)) || comes_true(&step.steps, after)
            })
        }
        matches!(self.verdict.as_str(), "passed" | "flaky") && !comes_true(&self.steps, step)
    }
}

/// Adds up phases, the longest first.
fn shares<'a>(segments: impl IntoIterator<Item = Segment<'a>>, with_details: bool) -> Vec<Share> {
    let mut sums: BTreeMap<(&str, Owner, Option<&str>), u64> = BTreeMap::new();
    for Segment { from, to, kind, owner, detail } in segments {
        *sums.entry((kind, owner, detail.filter(|_| with_details))).or_default() += to - from;
    }
    let mut shares: Vec<_> = sums.into_iter().collect();
    shares.sort_by_key(|(_, time)| Reverse(*time));
    let share = |((kind, owner, detail), time): ((&str, Owner, Option<&str>), u64)| Share {
        kind: kind.to_owned(),
        owner,
        ms: ms(time),
        detail: detail.map(ToOwned::to_owned),
    };
    shares.into_iter().map(share).collect()
}

/// The part of `segments` between two times.
fn within<'a>(segments: &[Segment<'a>], from: u64, to: u64) -> impl Iterator<Item = Segment<'a>> {
    let cut = move |segment: &Segment<'a>| Segment { from: segment.from.max(from), to: segment.to.min(to), ..*segment };
    segments.iter().map(cut).filter(|segment| segment.from < segment.to)
}

/// Steps that no other step is a part of, in the order they began.
fn actions<'a>(steps: &'a [Step], into: &mut Vec<&'a Step>) {
    for step in steps {
        if step.steps.is_empty() { into.push(step) } else { actions(&step.steps, into) }
    }
}

/// A title without what a test typed.
fn shown(title: &str) -> String {
    const TYPING: [&str; 8] =
        [".fill(", ".type(", ".pressSequentially(", ".insertText(", ".submit(", ".paste(", ".setInputFiles(", ".press("];
    let typed = TYPING.iter().filter_map(|call| title.find(call).map(|at| at + call.len())).min();
    typed.map_or_else(|| title.to_owned(), |at| format!("{}…)", &title[..at]))
}

/// Takes what may be a secret out of all that is shown of a test.
fn clean(phases: &mut [Phase], steps: &mut [Step]) {
    for detail in phases.iter_mut().filter_map(|phase| phase.detail.as_mut()) {
        *detail = without_secrets(detail);
    }
    for step in steps {
        step.title = without_secrets(&step.title);
        clean(&mut step.phases, &mut step.steps);
    }
}

/// A text without what the addresses in it ask for, and without who signs in with them.
fn without_secrets(text: &str) -> String {
    let mut shown = String::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        // In a word such as "user's" it quotes nothing.
        let is_quote = matches!(first, '\'' | '"' | '`') && !shown.ends_with(char::is_alphanumeric);
        if let Some(end) = is_quote.then(|| closing(&rest[1..], first)).flatten() {
            let (inside, _) = bare(&rest[1..=end]);
            shown = format!("{shown}{first}{inside}{first}");
            rest = &rest[end + 2..];
            continue;
        }
        let is_between = |letter: char| letter.is_whitespace() || "'\"`()[]{},".contains(letter);
        let end = rest.find(is_between).unwrap_or(rest.len()).max(first.len_utf8());
        let (word, is_cut) = bare(&rest[..end]);
        shown += &word;
        if is_cut {
            // Without quotes nobody knows where the address ends.
            break;
        }
        rest = &rest[end..];
    }
    shown
}

/// Where the quote that has begun is over.
fn closing(text: &str, quote: char) -> Option<usize> {
    let mut is_escaped = false;
    text.find(|letter| {
        let is_end = letter == quote && !is_escaped;
        is_escaped = letter == '\\' && !is_escaped;
        is_end
    })
}

/// Addresses without what is secret in them, and whether the end of the text is gone.
fn bare(text: &str) -> (String, bool) {
    let asks = |(at, letter): (usize, char)| {
        if !matches!(letter, '?' | '#') {
            return false;
        }
        let (before, after) = (&text[..at], &text[at + 1..]);
        let is_address =
            before.contains("//") || before.split_whitespace().next_back().is_some_and(|word| word.starts_with(['/', '*', '.']));
        if letter == '?' { is_address || after.contains('=') } else { is_address && after.contains('=') }
    };
    let asked = text.char_indices().find(|one| asks(*one)).map(|(at, _)| at);
    let mut rest = &text[..asked.unwrap_or(text.len())];
    let mut shown = String::new();
    while let Some(at) = rest.find("//") {
        let (before, after) = rest.split_at(at + 2);
        shown += before;
        let end = after.find(|letter: char| letter == '/' || letter.is_whitespace()).unwrap_or(after.len());
        let mut host = &after[..end];
        if let Some((_, name)) = host.rsplit_once('@') {
            shown += "…@";
            host = name;
        }
        let port = host.rsplit_once(']').map_or(host, |(_, port)| port).split_once(':').map_or("", |(_, port)| port);
        if !port.chars().all(|digit| digit.is_ascii_digit()) {
            // No port, so it is a password that has a letter which ends a host.
            return (shown + "…", true);
        }
        shown += host;
        rest = &after[end..];
    }
    shown += rest;
    if let Some(at) = asked {
        shown += &text[at..=at];
        shown.push('…');
    }
    (shown, asked.is_some())
}

impl Profile {
    pub fn of(run: &Run) -> Self {
        let mut all = Vec::new();
        let mut tests = Vec::new();
        let mut slow = Vec::new();
        let mut repeated: HashMap<&str, (usize, f64)> = HashMap::new();
        for (test, duration) in run.ran() {
            let segments = test.segments();
            let mut steps = Vec::new();
            actions(&test.steps, &mut steps);
            for step in steps {
                let from = tenths(step.start);
                let to = (from + tenths(step.duration)).min(duration);
                slow.push((to.saturating_sub(from), step, shares(within(&segments, from, to), true)));
            }
            // What is short is not worth knowing about, and there can be very many.
            slow.sort_by_key(|(time, ..)| Reverse(*time));
            slow.truncate(MOST);
            let mut seen: HashMap<&str, f64> = HashMap::new();
            set_ups(&test.phases, &test.steps, &mut seen);
            for (what, time) in seen {
                let known = repeated.entry(what).or_default();
                *known = (known.0 + 1, known.1 + time);
            }
            tests.push((duration, test, shares(segments.iter().copied(), false)));
            all.extend(segments);
        }
        let count = tests.len();
        let tests_ms = tests.iter().map(|(duration, ..)| duration).sum();
        let phases = shares(all, false);
        let mut owners = Owners::default();
        for owner in [Owner::App, Owner::Test, Owner::EveryTest, Owner::Unexplained] {
            let sum = phases.iter().filter(|share| share.owner == owner).map(|share| tenths(share.ms)).sum();
            *match owner {
                Owner::App => &mut owners.app,
                Owner::Test => &mut owners.test,
                Owner::EveryTest => &mut owners.everytest,
                Owner::Unexplained => &mut owners.unexplained,
            } = ms(sum);
        }
        tests.sort_by_key(|(duration, ..)| Reverse(*duration));
        let slowest_tests = tests.into_iter().take(MOST).map(|(duration, test, phases)| SlowTest {
            title: test.title.clone(),
            ms: ms(duration),
            phases,
        });
        let slowest_actions = slow.into_iter().map(|(time, step, phases)| SlowAction {
            title: shown(&step.title),
            place: run.place(step).unwrap_or_default(),
            ms: ms(time),
            phases,
        });
        let mut again_and_again: Vec<_> = repeated
            .into_iter()
            .filter(|(_, (times, time))| *times > 1 && *time >= 1.0)
            .map(|(what, (times, time))| Repeated { what: what.to_owned(), times, ms: ms(tenths(time)) })
            .collect();
        again_and_again.sort_by(|a, b| b.ms.total_cmp(&a.ms).then_with(|| a.what.cmp(&b.what)));
        again_and_again.truncate(MOST);
        let workers = run.workers();
        let tries = || run.tests.iter().flat_map(|test| &test.tried);
        let tried_ms = tries().map(|tried| tried.duration).sum::<f64>();
        #[expect(clippy::cast_precision_loss, reason = "nobody has that many workers")]
        let available = run.duration_ms * workers as f64;
        Self {
            ms: run.duration_ms,
            tests_ms: ms(tests_ms),
            tried_ms,
            silent: run.ran().filter(|(test, _)| test.is_silent()).count(),
            tests: count,
            workers,
            busy: if available > 0.0 { ((ms(tests_ms) + tried_ms) / available).min(1.0) } else { 0.0 },
            before_ms: run
                .ran()
                .map(|(test, _)| test.began)
                .chain(tries().map(|tried| tried.began))
                .reduce(f64::min)
                .unwrap_or_default(),
            owners,
            phases,
            slowest_tests: slowest_tests.collect(),
            slowest_actions: slowest_actions.collect(),
            again_and_again,
            end: end(run),
            findings: advise(run),
        }
    }
}

/// How long each fixture and each hook took in a test.
fn set_ups<'a>(phases: &'a [Phase], steps: &'a [Step], into: &mut HashMap<&'a str, f64>) {
    for phase in phases.iter().filter(|phase| phase.kind == phase::CODE) {
        if let Some(what) = &phase.detail {
            *into.entry(what).or_default() += phase.ms;
        }
    }
    steps.iter().for_each(|step| set_ups(&step.phases, &step.steps, into));
}

/// What ran at the end when the other workers were done, if there were any.
fn end(run: &Run) -> Option<End> {
    let over = |test: &Ran, duration| test.began + ms(duration);
    let (last, duration) = run.ran().max_by(|(a, a_took), (b, b_took)| over(a, *a_took).total_cmp(&over(b, *b_took)))?;
    let others = run.ran().filter(|(test, _)| test.worker != last.worker).map(|(test, duration)| over(test, duration));
    let tries = run.tests.iter().flat_map(|test| &test.tried).filter(|tried| tried.worker != last.worker);
    let before = others.chain(tries.map(|tried| tried.began + tried.duration)).reduce(f64::max)?;
    let end = over(last, duration);
    let of_file = || run.ran().filter(|(test, _)| test.file() == last.file());
    // Tests that several workers took did not wait for each other.
    let is_together = of_file().all(|(test, _)| test.worker == last.worker);
    let began = of_file().filter(|(test, duration)| over(test, *duration) > before).map(|(test, _)| test.began);
    let first = began.reduce(f64::min).filter(|_| is_together).unwrap_or(last.began);
    let alone = end - before.max(first);
    // One that ended a moment after the others is none of them.
    let is_file = first < last.began && last.began - before >= alone * 0.1;
    let file = || last.file().split(" › ").last().unwrap_or_default().to_owned();
    Some(End { title: last.title.clone(), ms: ms(duration), file: is_file.then(file), alone_ms: ms(tenths(alone)) })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    pub(super) fn run(tests: Value) -> Run {
        serde_json::from_value(json!({ "duration_ms": 3000, "workers": 2, "tests": tests })).unwrap()
    }

    pub(super) fn test(title: &str, worker: usize, began: u64, duration: u64, phases: Value) -> Value {
        json!({ "title": title, "id": title, "worker": worker, "began": began, "duration": duration, "phases": phases, "steps": [] })
    }

    fn kinds(run: &Run) -> Vec<(u64, u64, &str)> {
        run.tests[0].segments().iter().map(|segment| (segment.from, segment.to, segment.kind)).collect()
    }

    #[test]
    fn every_moment_belongs_to_the_phase_that_began_last() {
        let phases = json!([
            { "kind": "sleep", "at": 20, "ms": 30 },
            { "kind": "code", "at": 0, "ms": 90 },
            { "kind": "engine", "at": 60, "ms": 20 },
            { "kind": "input", "at": 60, "ms": 10 },
            { "kind": "close", "at": 95, "ms": 500 },
        ]);
        let run = run(json!([test("a", 0, 0, 100, phases)]));
        let expected = [
            (0, 200, "code"),
            (200, 500, "sleep"),
            (500, 600, "code"),
            (600, 700, "input"),
            (700, 800, "engine"),
            (800, 900, "code"),
            (900, 950, "unexplained"),
            (950, 1000, "close"),
        ];
        assert_eq!(kinds(&run), expected);
        let Owners { app, test, everytest, unexplained } = Profile::of(&run).owners;
        assert_eq!((app, test, everytest, unexplained), (0.0, 70.0, 25.0, 5.0));
    }

    #[test]
    fn of_phases_that_look_the_same_the_innermost_counts() {
        let same = |kind: &str| json!({ "kind": kind, "at": 0, "ms": 100 });
        let mut ran = test("a", 0, 0, 100, json!([same("code")]));
        assert_eq!(kinds(&run(json!([ran]))), [(0, 1000, "code")]);
        ran["steps"] = json!([{ "title": "odd.work()", "kind": "call", "start": 0, "duration": 100, "phases": [same("find"), same("engine")] }]);
        assert_eq!(kinds(&run(json!([ran]))), [(0, 1000, "find")]);
    }

    #[test]
    fn a_wait_that_ran_out_is_the_tests_only_if_it_counts_on_that() {
        let wait = |start: u64, kind: &str| {
            json!({ "title": "page.getByText('a').click()", "kind": "call", "start": start, "duration": 100, "location": { "file": "a.ts", "line": 3 },
                "phases": [{ "kind": kind, "at": start, "ms": 100, "detail": "find" }] })
        };
        for (verdict, steps, expected) in [
            ("passed", json!([wait(0, "limit")]), 100.0),
            ("failed", json!([wait(0, "limit")]), 0.0),
            ("passed", json!([wait(0, "limit"), wait(100, "find")]), 0.0),
        ] {
            let mut ran = test("a", 0, 0, 200, json!([]));
            (ran["verdict"], ran["steps"]) = (verdict.into(), steps);
            assert_eq!(Profile::of(&run(json!([ran]))).owners.test, expected);
        }
    }

    #[test]
    fn says_who_held_up_the_end_and_what_was_set_up_again() {
        let set_up = json!([{ "kind": "code", "at": 0, "ms": 400, "detail": "fixture \"account\"" }]);
        let profile = Profile::of(&run(json!([
            test("a", 0, 100, 500, set_up.clone()),
            test("b", 1, 100, 900, set_up),
            test("c", 0, 600, 2400, json!([])),
        ])));
        let end = profile.end.as_ref().unwrap();
        assert_eq!((end.title.as_str(), end.file.as_deref(), end.alone_ms), ("c", None, 2000.0));
        let [Repeated { what, times: 2, ms: 800.0 }] = &profile.again_and_again[..] else { panic!("{profile:?}") };
        assert_eq!(what, "fixture \"account\"");
        assert!((profile.busy - 3800.0 / 6000.0).abs() < 1e-9);
        assert_eq!(profile.before_ms, 100.0);
    }

    #[test]
    fn titles_say_neither_what_was_typed_nor_what_an_address_asks() {
        for (title, expected) in [
            ("page.getByLabel('Password').fill('hunter2')", "page.getByLabel('Password').fill(…)"),
            ("page.goto('https://a.test/b?key=1#x')", "page.goto('https://a.test/b?…')"),
            ("page.goto('/b?key=1')", "page.goto('/b?…')"),
            ("page.goto('https://a.test/b?q=a b&token=secret')", "page.goto('https://a.test/b?…')"),
            ("page.goto(\"/b?q=it's&token=secret\")", "page.goto(\"/b?…\")"),
            ("page.goto(`/b?q=a (b) 'c'&token=secret`)", "page.goto(`/b?…`)"),
            ("page.goto('/b?q=it\\'s&token=secret', { timeout: 5 })", "page.goto('/b?…', { timeout: 5 })"),
            ("page.goto('orders?token=secret')", "page.goto('orders?…')"),
            ("page.goto('/b#token=secret')", "page.goto('/b#…')"),
            ("page.locator('a[href=\"/b?token=secret\"]').click()", "page.locator('a[href=\"/b?…').click()"),
            ("page.goto('https://user:secret@a.test:3000/b')", "page.goto('https://…@a.test:3000/b')"),
            ("page.goto('https://user:se@cret@a.test/b?c')", "page.goto('https://…@a.test/b?…')"),
            ("page.goto('https://user:sec/ret@a.test')", "page.goto('https://…')"),
            ("page.goto('https://user:sec?ret@a.test')", "page.goto('https://…')"),
            ("page.goto('https://user:sec ret@a.test')", "page.goto('https://…')"),
            ("opens /b?q=a b&token=secret", "opens /b?…"),
            ("the user's page: '/b?token=secret' opens", "the user's page: '/b?…' opens"),
            ("expect(page).toHaveURL(/orders\\?token=se cret/)", "expect(page).toHaveURL(/orders\\?…"),
        ] {
            assert_eq!(shown(&without_secrets(title)), expected);
        }
    }

    #[test]
    fn titles_without_an_address_stay_as_they_are() {
        for title in [
            "page.getByText('Really?').click()",
            "expect(page.getByText('it\\'s 5 > 3')).toBeVisible()",
            "page.goto('http://[::1]:3000/b')",
            "page.goto('http://localhost:3000')",
            "page.locator('#a').click()",
            "fixture \"account\"",
            "is the user's page there? it's fine",
            "shows „Größe“ – ünï",
        ] {
            assert_eq!(without_secrets(title), title);
        }
    }

    #[test]
    fn a_run_is_read_without_secrets_and_from_any_system() {
        let folder = std::env::temp_dir().join(format!("everytest-profile-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let url = "'https://user:secret1@a.test/b?q=a b&token=secret2'";
        let mut ran = test(&format!("opens {url}"), 0, 0, 900, json!([{ "kind": "code", "at": 0, "ms": 400, "detail": url }]));
        ran["steps"] = json!([{ "title": format!("page.goto({url})"), "kind": "call", "start": 400, "duration": 500,
            "location": { "file": "C:\\Users\\somebody\\a.spec.ts", "line": 3, "column": 1 },
            "phases": [{ "kind": "request", "at": 400, "ms": 500, "detail": url }] }]);
        let file = json!({ "duration_ms": 900, "workers": 1, "processors": 1, "tests": [ran.clone(), ran] });
        fs::write(folder.join("run.json"), file.to_string()).unwrap();
        let run = Run::read(&folder, Some(Path::new("run.json"))).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let profile = Profile::of(&run);
        let all =
            [json!(profile).to_string(), profile.to_string(), trace(&run).to_string(), json!(compare(&run, &run)).to_string()];
        for said in &all {
            assert!(!said.contains("secret") && !said.contains("somebody"), "{said}");
        }
        assert_eq!(profile.slowest_actions[0].place, "a.spec.ts:3");
    }
}
