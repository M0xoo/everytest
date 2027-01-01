//! What would make a run faster. Everything here rests on something the run has shown, and nothing makes a test check less.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

use everytest_protocol::phase;
use serde::Serialize;

use super::{Ran, Run, Segment, Step, actions, end, ms, shown, tenths, within};

/// What saves less than this, in milliseconds or as a part of the run, is not worth a change.
const LEAST_MS: f64 = 200.0;
const LEAST_PART: f64 = 0.02;
/// What happens in this many tests happens in all of them for a reason.
const MANY: usize = 3;
/// What takes less than this each time, in tenths of a millisecond, is not slow.
const SLOW: u64 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cause {
    FixedPause,
    SameSignIn,
    SlowSetUp,
    FewWorkers,
    WaitRunsOut,
    SlowRequest,
    LastTest,
}

#[derive(Debug, Serialize)]
pub struct Finding {
    pub cause: Cause,
    /// The file and the line to change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// How much shorter the run would be: an estimate.
    pub saves_ms: f64,
    /// It may also save less.
    pub is_at_most: bool,
    /// What the run has shown.
    pub evidence: String,
    pub change: String,
}

/// A test, its moments, and its actions in order.
struct Seen<'a> {
    test: &'a Ran,
    segments: Vec<Segment<'a>>,
    actions: Vec<&'a Step>,
}

impl<'a> Seen<'a> {
    fn within(&self, step: &Step) -> impl Iterator<Item = Segment<'a>> {
        within(&self.segments, tenths(step.start), tenths(step.start + step.duration))
    }
}

/// The findings, the one that saves the most first.
pub fn advise(run: &Run) -> Vec<Finding> {
    let seen: Vec<_> = run
        .ran()
        .filter(|(test, _)| test.verdict == "passed")
        .map(|(test, _)| {
            let mut steps = Vec::new();
            actions(&test.steps, &mut steps);
            Seen { test, segments: test.segments(), actions: steps }
        })
        .collect();
    let mut findings = pauses(run, &seen);
    let (sign_in, signed_in) = sign_in(run, &seen);
    findings.extend(sign_in);
    findings.extend(set_ups(run, &seen, &signed_in));
    findings.extend(run_out(run, &seen));
    findings.extend(requests(run, &seen));
    findings.extend(last_test(run));
    findings.extend(workers(run));
    findings.retain(|finding| finding.saves_ms >= LEAST_MS.max(run.duration_ms * LEAST_PART));
    findings.sort_by(|a, b| b.saves_ms.total_cmp(&a.saves_ms));
    findings
}

/// How much less each test would take, by its id.
type Saved<'a> = HashMap<&'a str, u64>;

/// How long the workers would be busy with the tests. Tests of one file may need each other, so they stay together unless
/// several workers had some of them.
fn length(run: &Run, workers: usize, saved: &Saved) -> u64 {
    let mut files: HashMap<&str, Vec<(usize, u64)>> = HashMap::new();
    for (test, duration) in run.ran() {
        let left = duration.saturating_sub(saved.get(test.id.as_str()).copied().unwrap_or_default());
        files.entry(test.file()).or_default().push((test.worker, left));
    }
    let mut parts = Vec::new();
    for tests in files.into_values() {
        let times = tests.iter().map(|(_, time)| *time);
        if tests.iter().any(|(worker, _)| *worker != tests[0].0) { parts.extend(times) } else { parts.push(times.sum()) }
    }
    parts.sort_by_key(|time| Reverse(*time));
    let mut busy = vec![0; workers];
    for time in parts {
        if let Some(least) = busy.iter_mut().min() {
            *least += time;
        }
    }
    busy.into_iter().max().unwrap_or(0)
}

/// How much shorter the run would be. What a worker saves that is done early anyway makes no difference.
fn shorter(run: &Run, saved: &Saved) -> f64 {
    let workers = run.workers();
    ms(length(run, workers, &Saved::new()).saturating_sub(length(run, workers, saved)))
}

fn seconds(ms: f64) -> String {
    if ms < 1000.0 { format!("{ms:.0} ms") } else { format!("{:.1} s", ms / 1000.0) }
}

/// Going elsewhere waits for nothing on the page, but maybe for what the page still sends.
fn leaves(step: &Step) -> bool {
    [".goto(", ".reload(", ".goBack(", ".goForward(", ".close("].iter().any(|call| step.title.contains(call))
}

fn is_on_page(step: &Step) -> bool {
    let title = step.title.strip_prefix("expect(").unwrap_or(&step.title);
    ["page.", "page)", "locator(", "getBy", "frameLocator("].iter().any(|start| title.starts_with(start))
}

/// Fixed pauses that went on after the page was as the next step needed it.
fn pauses(run: &Run, seen: &[Seen]) -> Vec<Finding> {
    #[derive(Default)]
    struct Pause<'a> {
        times: usize,
        long: u64,
        needless: u64,
        is_seen: bool,
        saved: Saved<'a>,
    }
    let mut pauses: BTreeMap<String, Pause> = BTreeMap::new();
    for test in seen {
        let mut rest = &test.segments[..];
        // Slow motion and slow typing are asked for as such.
        let is_pause = |segment: &Segment| segment.kind == phase::SLEEP && !matches!(segment.detail, Some("slowMo" | "delay"));
        while let Some(at) = rest.iter().position(is_pause) {
            rest = &rest[at..];
            // The way to the plugin and back lies in the middle of a pause, and a moment that nobody explains.
            let is_way =
                |segment: &Segment| matches!(segment.kind, phase::ENGINE | phase::UNEXPLAINED) && segment.to - segment.from < 300;
            let is_part = |segment: &&Segment| is_pause(segment) || is_way(segment);
            let mut parts = rest.iter().take_while(is_part).count();
            while rest[parts - 1].kind != phase::SLEEP {
                parts -= 1;
            }
            let pause;
            (pause, rest) = rest.split_at(parts);
            let (from, to) = (pause[0].from, pause[parts - 1].to);
            let next = test.actions.iter().find(|step| tenths(step.start) + 5 >= to);
            // Without a next step nobody knows what it waits for, and what must not appear needs time not to.
            let Some(next) = next.filter(|step| is_on_page(step) && !leaves(step) && !step.title.contains(".not.")) else {
                continue;
            };
            let has_waited = test.within(next).any(|segment| {
                matches!(
                    segment.kind,
                    phase::FIND
                        | phase::VISIBLE
                        | phase::ENABLED
                        | phase::COVERED
                        | phase::CONDITION
                        | phase::REQUEST
                        | phase::LIMIT
                )
            });
            if has_waited {
                continue;
            }
            let unchanged = pause.iter().find(|segment| segment.detail == Some(phase::UNCHANGED));
            // A slow computer may begin or end the pause a moment outside of its step.
            let own = test.actions.iter().find(|step| {
                let (began, ended) = (tenths(step.start).max(from), tenths(step.start + step.duration).min(to));
                ended.saturating_sub(began) * 2 > to - from
            });
            let Some(place) = run.place(own.unwrap_or(next)) else { continue };
            let known = pauses.entry(place).or_insert(Pause { is_seen: true, ..Pause::default() });
            known.times += 1;
            known.long += to - from;
            let needless = to - unchanged.map_or(from, |segment| segment.from);
            known.needless += needless;
            *known.saved.entry(&test.test.id).or_default() += needless;
            known.is_seen &= unchanged.is_some();
        }
    }
    let finding = |(place, Pause { times, long, needless, is_seen, saved }): (String, Pause)| {
        let what = if times > 1 {
            format!("{times} fixed pauses, {} in all", seconds(ms(long)))
        } else {
            format!("a fixed pause of {}", seconds(ms(long)))
        };
        let ready = match (is_seen, times) {
            (true, 1) => format!("the page did not change any more after {}", seconds(ms(long - needless))),
            (true, _) => format!("the page did not change any more for {} of that", seconds(ms(needless))),
            (false, 1) => "the step after it had nothing to wait for".to_owned(),
            (false, _) => "the steps after them had nothing to wait for".to_owned(),
        };
        Finding {
            cause: Cause::FixedPause,
            place: Some(place),
            saves_ms: shorter(run, &saved),
            is_at_most: !is_seen,
            evidence: format!("{what}: {ready}"),
            change: "wait for what the next step needs instead, such as expect(…).toBeVisible(): it goes on at once".to_owned(),
        }
    };
    pauses.into_iter().map(finding).collect()
}

/// The same steps up to a password and what sends it, at the beginning of many tests. Also says which tests have them.
fn sign_in<'a>(run: &Run, seen: &[Seen<'a>]) -> (Option<Finding>, Vec<&'a str>) {
    let mut groups: HashMap<Vec<String>, Vec<(&Seen, u64)>> = HashMap::new();
    for test in seen {
        let is_password = |step: &&Step| {
            let title = step.title.to_lowercase();
            title.contains("passw")
                && (title.contains(".fill(") || title.contains(".presssequentially(") || title.contains(".type("))
        };
        let Some(typed) = test.actions.iter().position(is_password) else { continue };
        let sends = |step: &&Step| step.title.contains(".click(") || step.title.contains(".press(");
        let Some(sent) = test.actions[typed + 1..].iter().position(sends) else { continue };
        let steps = &test.actions[..=typed + 1 + sent];
        let began = tenths(steps[0].start);
        let over = |step: &Step| tenths(step.start + step.duration);
        // What waits for something right after it waits for the sign-in.
        let waits = |step: &&&Step| step.title.starts_with("expect(") || step.title.contains(".waitFor");
        let next = test.actions.get(typed + sent + 2).filter(waits);
        let time = over(next.unwrap_or(&steps[steps.len() - 1])).saturating_sub(began);
        let titles = steps.iter().map(|step| shown(&step.title)).collect();
        groups.entry(titles).or_default().push((test, time));
    }
    let Some((_, tests)) = groups.into_iter().max_by_key(|(_, tests)| tests.len()).filter(|(_, tests)| tests.len() >= MANY)
    else {
        return (None, Vec::new());
    };
    let total: u64 = tests.iter().map(|(_, time)| time).sum();
    let longest = tests.iter().map(|(_, time)| *time).max().unwrap_or_default();
    let saved = tests.iter().map(|(test, time)| (test.test.id.as_str(), *time)).collect();
    let is_password = |step: &&&Step| step.title.to_lowercase().contains("passw");
    let finding = Finding {
        cause: Cause::SameSignIn,
        place: tests[0].0.actions.iter().find(is_password).and_then(|step| run.place(step)),
        // Nothing else runs while the one that is left signs in.
        saves_ms: shorter(run, &saved) - ms(longest),
        is_at_most: false,
        evidence: format!("{} tests sign in with the same steps, {} in all", tests.len(), seconds(ms(total))),
        change: "sign in once, save it with context.storageState({ path }), and start the tests with use: { storageState }"
            .to_owned(),
    };
    (Some(finding), tests.into_iter().map(|(test, _)| test.test.id.as_str()).collect())
}

/// Fixtures that many tests set up again although no page is a part of them.
fn set_ups(run: &Run, seen: &[Seen], signed_in: &[&str]) -> Vec<Finding> {
    let mut fixtures: BTreeMap<&str, Vec<(&str, u64)>> = BTreeMap::new();
    for test in seen.iter().filter(|test| !signed_in.contains(&test.test.id.as_str())) {
        for set_up in test.test.phases.iter().filter(|phase| phase.kind == phase::CODE) {
            let Some(what) = set_up.detail.as_deref().filter(|what| what.starts_with("fixture ")) else { continue };
            let is_inside = |step: &&&Step| step.start >= set_up.at - 0.5 && step.start < set_up.at + set_up.ms;
            // A page belongs to one test, and so does what is done with it.
            if !test.actions.iter().filter(is_inside).any(|step| is_on_page(step)) {
                fixtures.entry(what).or_default().push((&test.test.id, tenths(set_up.ms)));
            }
        }
    }
    let sum = |times: &[(&str, u64)]| times.iter().map(|(_, time)| time).sum::<u64>();
    let finding = |(what, times): (&str, Vec<(&str, u64)>)| {
        let total = sum(&times);
        let count = times.len();
        #[expect(clippy::cast_precision_loss, reason = "no run has that many tests")]
        let once = ms(total) / count as f64;
        Finding {
            cause: Cause::SlowSetUp,
            place: None,
            saves_ms: shorter(run, &times.into_iter().collect()) - once,
            is_at_most: false,
            evidence: format!("{what} is set up {count} times, {} each time", seconds(once)),
            change: "give it { scope: 'worker' } if the tests do not change what it gives them: each worker sets it up once"
                .to_owned(),
        }
    };
    let is_slow = |times: &[(&str, u64)]| times.len() >= MANY && sum(times) / times.len() as u64 >= SLOW;
    fixtures.into_iter().filter(|(_, times)| is_slow(times)).map(finding).collect()
}

/// Waits that never came true, in tests that passed all the same.
fn run_out(run: &Run, seen: &[Seen]) -> Vec<Finding> {
    #[derive(Default)]
    struct Wait<'a> {
        title: String,
        times: usize,
        lost: usize,
        saved: Saved<'a>,
    }
    let mut waits: BTreeMap<String, Wait> = BTreeMap::new();
    for test in seen {
        for step in &test.actions {
            let Some(place) = run.place(step) else { continue };
            let lost: u64 =
                test.within(step).filter(|segment| segment.kind == phase::LIMIT).map(|segment| segment.to - segment.from).sum();
            let known = waits.entry(place).or_insert_with(|| Wait { title: shown(&step.title), ..Wait::default() });
            known.times += 1;
            known.lost += usize::from(lost > 0);
            *known.saved.entry(&test.test.id).or_default() += lost;
        }
    }
    let always = waits.into_iter().filter(|(_, wait)| wait.times == wait.lost);
    let finding = |(place, Wait { title, times, saved, .. }): (String, Wait)| {
        let long = seconds(ms(saved.values().sum()));
        Finding {
            cause: Cause::WaitRunsOut,
            place: Some(place),
            saves_ms: shorter(run, &saved),
            is_at_most: true,
            evidence: if times == 1 {
                format!("{title} waited {long} until its time was over, and the test passed")
            } else {
                format!("{title} ran out of time all {times} times, {long} in all, and the tests passed")
            },
            change: "find out why it never comes true; if it may be missing, wait for what tells both cases apart".to_owned(),
        }
    };
    always.map(finding).collect()
}

/// A slow answer that many tests wait for.
fn requests(run: &Run, seen: &[Seen]) -> Vec<Finding> {
    let mut requests: BTreeMap<String, (Saved, Option<String>)> = BTreeMap::new();
    for test in seen {
        for step in &test.actions {
            for Segment { from, to, detail, .. } in test.within(step).filter(|segment| segment.kind == phase::REQUEST) {
                let what = detail.map_or_else(|| shown(&step.title), ToOwned::to_owned);
                let (tests, place) = requests.entry(what).or_default();
                *tests.entry(&test.test.id).or_default() += to - from;
                if place.is_none() {
                    *place = run.place(step);
                }
            }
        }
    }
    let sum = |tests: &Saved| tests.values().sum::<u64>();
    let finding = |(what, (tests, place)): (String, (Saved, Option<String>))| Finding {
        cause: Cause::SlowRequest,
        place,
        saves_ms: shorter(run, &tests),
        is_at_most: true,
        evidence: format!("{} tests wait for {what}, {} in all", tests.len(), seconds(ms(sum(&tests)))),
        change: "make this answer faster where the tests run: look at its server first".to_owned(),
    };
    let is_slow = |tests: &Saved| tests.len() >= MANY && sum(tests) / tests.len() as u64 >= SLOW;
    requests.into_iter().filter(|(_, (tests, _))| is_slow(tests)).map(finding).collect()
}

/// What still ran when the other workers had nothing left to do.
fn last_test(run: &Run) -> Option<Finding> {
    let end = end(run)?;
    #[expect(clippy::cast_precision_loss, reason = "nobody has that many workers")]
    let workers = run.workers() as f64;
    let alone = seconds(end.alone_ms);
    let (evidence, change) = match &end.file {
        Some(file) => (
            format!("the tests of {file} ran one after another, and nothing ran next to them for the last {alone}"),
            "split the file, or run with --fully-parallel if its tests do not need each other",
        ),
        None => (
            format!("{} took {}, and ran alone for the last {alone}", end.title, seconds(end.ms)),
            "split it into tests that can run next to each other, or have it start earlier",
        ),
    };
    (end.alone_ms >= run.duration_ms * 0.1).then(|| Finding {
        cause: Cause::LastTest,
        place: None,
        saves_ms: end.alone_ms * (workers - 1.0) / workers,
        is_at_most: true,
        evidence,
        change: change.to_owned(),
    })
}

/// Workers that never rested, on a computer with processors to spare.
fn workers(run: &Run) -> Option<Finding> {
    let now = run.workers();
    let possible = run.processors / 2;
    if now >= possible {
        return None;
    }
    let waited = run.ran().map(|(_, duration)| duration).sum();
    let last = |workers: usize| length(run, workers, &Saved::new());
    #[expect(clippy::cast_precision_loss, reason = "nobody has that many workers")]
    let is_busy = ms(waited) >= run.duration_ms * now as f64 * 0.7;
    let several = if now == 1 { "1 worker was".to_owned() } else { format!("{now} workers were") };
    is_busy.then(|| Finding {
        cause: Cause::FewWorkers,
        place: None,
        saves_ms: ms(last(now).saturating_sub(last(possible))),
        is_at_most: true,
        evidence: format!("{several} busy all the time, and the computer has {} processors", run.processors),
        change: format!("run with --workers {possible}, if the tests do not share data"),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::profile::tests::{run, test};

    fn step(title: &str, line: u32, start: u64, duration: u64, phases: &Value) -> Value {
        json!({ "title": title, "kind": "call", "start": start, "duration": duration, "phases": phases,
            "location": { "file": "a.spec.ts", "line": line } })
    }

    fn found(cause: Cause, tests: Value) -> Finding {
        advise(&run(tests)).into_iter().find(|finding| finding.cause == cause).unwrap()
    }

    fn paused(title: &str) -> Value {
        let mut ran = test(title, 0, 0, 1700, json!([{ "kind": "sleep", "at": 1100, "ms": 500, "detail": "slowMo" }]));
        ran["verdict"] = json!("passed");
        ran["steps"] = json!([
            step("page.waitForTimeout(1000)", 3, 100, 1000, &json!([{ "kind": "sleep", "at": 100, "ms": 1000 }])),
            step("page.getByRole('button').click()", 4, 1600, 100, &json!([{ "kind": "input", "at": 1600, "ms": 100 }])),
        ]);
        ran
    }

    #[test]
    fn slow_motion_is_no_part_of_the_pause_before_it() {
        let finding = found(Cause::FixedPause, json!([paused("a")]));
        assert_eq!((finding.saves_ms, finding.place.as_deref()), (1000.0, Some("a.spec.ts:3")));
        assert_eq!(finding.evidence, "a fixed pause of 1.0 s: the step after it had nothing to wait for");
    }

    #[test]
    fn a_moment_that_nobody_explains_does_not_make_two_pauses_of_one() {
        // A slow computer takes a moment before the plugin gets to it, a fast one takes none that can be measured.
        for moment in [0.0, 0.1, 5.0] {
            let mut ran = paused("a");
            let told = json!([
                { "kind": "sleep", "at": 100, "ms": 1000 },
                { "kind": "engine", "at": 100.1, "ms": 990 },
                { "kind": "unexplained", "at": 100.2, "ms": 989 },
                { "kind": "sleep", "at": 100.2 + moment, "ms": 980 },
                { "kind": "sleep", "at": 300, "ms": 780.2 + moment, "detail": phase::UNCHANGED },
            ]);
            ran["steps"][0]["phases"] = told;
            let finding = found(Cause::FixedPause, json!([ran]));
            assert!(!finding.is_at_most, "{moment}: {}", finding.evidence);
            assert_eq!(finding.evidence, "a fixed pause of 1.0 s: the page did not change any more after 200 ms");
        }
    }

    #[test]
    fn a_pause_that_begins_a_moment_before_its_step_is_still_that_step() {
        let mut ran = paused("a");
        ran["phases"].as_array_mut().unwrap().push(json!({ "kind": "sleep", "at": 99.2, "ms": 0.8 }));
        assert_eq!(found(Cause::FixedPause, json!([ran])).place.as_deref(), Some("a.spec.ts:3"));
    }

    #[test]
    fn says_when_a_time_is_that_of_several_pauses() {
        let finding = found(Cause::FixedPause, json!([paused("a"), paused("b"), paused("c")]));
        assert_eq!(finding.evidence, "3 fixed pauses, 3.0 s in all: the steps after them had nothing to wait for");
    }

    #[test]
    fn the_one_sign_in_that_is_left_holds_up_every_worker() {
        let signs_in = |(title, worker, began)| {
            let mut ran = test(title, worker, began, 1000, json!([]));
            ran["verdict"] = json!("passed");
            ran["steps"] = json!([
                step("page.goto('/sign-in')", 3, 0, 500, &json!([])),
                step("page.getByLabel('Password').fill('secret')", 4, 500, 100, &json!([])),
                step("page.getByRole('button').click()", 5, 600, 400, &json!([])),
            ]);
            ran
        };
        let tests = [("a", 0, 0), ("b", 1, 0), ("c", 0, 1000), ("d", 1, 1000)].map(signs_in);
        assert_eq!(found(Cause::SameSignIn, json!(tests)).saves_ms, 1000.0);
    }

    /// Two files on two workers, one with a test and one with three.
    fn long_file() -> Value {
        let of = |file: &str, worker, began| {
            let mut ran = paused("");
            ran["id"] = json!(format!(" › {file} › at {began}"));
            (ran["worker"], ran["began"]) = (json!(worker), json!(began));
            ran
        };
        json!([of("a.ts", 0, 0), of("b.ts", 1, 0), of("b.ts", 1, 1700), of("b.ts", 1, 3400)])
    }

    #[test]
    fn saves_nothing_on_a_worker_that_is_done_early() {
        let run = run(long_file());
        assert_eq!(shorter(&run, &Saved::from([(" › a.ts › at 0", 10000)])), 0.0);
        assert_eq!(shorter(&run, &Saved::from([(" › b.ts › at 0", 10000)])), 1000.0);
    }

    #[test]
    fn names_the_file_whose_tests_held_up_the_run() {
        let finding = found(Cause::LastTest, long_file());
        assert_eq!(finding.saves_ms, 1700.0);
        assert!(finding.evidence.starts_with("the tests of b.ts ran one after another"), "{}", finding.evidence);
        assert!(finding.evidence.ends_with("for the last 3.4 s"), "{}", finding.evidence);
    }
}
