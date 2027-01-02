//! What the events of a run come to: how many tests failed, and why.

use std::{collections::HashMap, sync::LazyLock};

use everytest_protocol::event::{Event, Listed, Problem, Seen, Shown};
use regress::Regex;
use serde::{Deserialize, Serialize};

use crate::{
    api::{Failure, Flaky, Name, Outcome, Verdict, Went},
    runs::is_picture,
};

/// How much of a message or a screen is told where many of them are.
const LONGEST: usize = 8 * 1024;
/// How long a name is told, and how many of them.
const NAME: usize = 1024;
const NAMES: usize = 20;
/// The same for a message, with how many failures it has.
const SHORT: usize = 200;
const PARTS: usize = 5;
const FAILURES: usize = 10;
/// How long an error is told where each test has one line.
const LINE: usize = 200;

/// Tests that failed for the same reason, told by the first of them.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reason {
    pub test: String,
    pub titles: Vec<String>,
    pub file: String,
    pub line: u32,
    /// Which step it was, from 1 on, and what it did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub error: String,
    pub similar: Vec<String>,
    /// How many tests.
    pub tests: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// What the screen had then. It is not kept with the reason, only with the run.
    #[serde(skip)]
    pub seen: Option<Seen>,
    /// What else went wrong in its pages. Kept as little.
    #[serde(skip)]
    pub troubles: Vec<String>,
}

/// What is the same in all reasons that are alike.
pub type Essence = (Option<String>, String, Option<String>);

impl Reason {
    /// The same for the same reason, however long it was waited for.
    pub fn essence(&self) -> Essence {
        static TIMES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(\.\d+)?\s?m?s\b").expect("is a regular expression"));
        // The rest of the error of a step says what was there instead, which may differ.
        let error = if self.step.is_some() { self.error.lines().next().unwrap_or_default() } else { &self.error };
        (self.title.clone(), TIMES.replace_all(error, ""), self.similar.first().cloned())
    }
}

struct Step {
    /// The place of the step it is a part of, which is always an earlier one.
    parent: Option<usize>,
    is_outermost: bool,
    title: String,
    error: Option<String>,
}

/// How a test went the last time.
#[derive(Default)]
struct Try {
    steps: Vec<Step>,
    /// Where the last step with this id is among them.
    places: HashMap<u64, usize>,
    shows: Option<Shown>,
    seen: Option<Seen>,
    errors: Vec<Problem>,
    /// Errors of its pages, and requests that failed.
    troubles: Vec<String>,
    has_ended: bool,
    is_failure: bool,
    is_skipped: bool,
    is_aside: bool,
    /// It was stopped, as the run was.
    is_cut_off: bool,
    duration: f64,
    /// Why the try before this one failed, in one line.
    failed_before: Option<String>,
}

impl Try {
    /// For each step the one inside of it that failed first, or itself.
    fn blamed(&self) -> Vec<Option<&Step>> {
        let mut blamed = vec![None; self.steps.len()];
        for (at, step) in self.steps.iter().enumerate().rev() {
            blamed[at] = blamed[at].or_else(|| step.error.is_some().then_some(step));
            if let Some(parent) = step.parent
                && blamed[at].is_some()
            {
                blamed[parent] = blamed[at];
            }
        }
        blamed
    }

    /// Why it failed, in one line.
    fn line(&self, test: &Listed) -> String {
        cut(self.reason(test).error.lines().next().unwrap_or_default(), LINE)
    }

    fn trouble(&mut self, said: &str) {
        let said = cut(said.lines().next().unwrap_or_default(), LINE);
        if self.troubles.len() < NAMES && !self.troubles.contains(&said) {
            self.troubles.push(said);
        }
    }

    fn outcome(&self, test: &Listed) -> Outcome {
        let verdict = match () {
            () if !self.has_ended || self.is_cut_off => Verdict::NotRun,
            () if self.is_failure => Verdict::Failed,
            () if self.is_aside => Verdict::Aside,
            () if self.is_skipped => Verdict::Skipped,
            () if self.failed_before.is_some() => Verdict::Flaky,
            () => Verdict::Passed,
        };
        let error = match verdict {
            Verdict::Failed | Verdict::Aside => Some(self.line(test)),
            Verdict::Flaky => self.failed_before.clone(),
            _ => None,
        };
        Outcome { verdict, duration: self.has_ended.then_some(self.duration), error }
    }

    fn reason(&self, test: &Listed) -> Reason {
        // The test may have caught the error of a step, and failed for another reason.
        let is_reason = |error: &str| self.errors.is_empty() || self.errors.iter().any(|problem| problem.message.contains(error));
        let steps = self.steps.iter().zip(self.blamed()).filter(|(step, _)| step.is_outermost).enumerate();
        let blamed = steps.filter_map(|(at, (_, blamed))| {
            let blamed = blamed?;
            let error = blamed.error.as_deref().filter(|error| is_reason(error))?;
            Some((at + 1, blamed, error))
        });
        let blamed = blamed.last();
        // A step has the first line of its error only.
        let whole = self.errors.iter().find(|problem| blamed.is_none_or(|(.., error)| problem.message.contains(error)));
        let error = whole.map(|problem| problem.message.as_str()).or(blamed.map(|(.., error)| error));
        let (picture, text) = match &self.shows {
            Some(Shown::File(name)) => (Some(name.clone()).filter(|name| is_picture(name)), None),
            Some(Shown::Text(text)) => (None, Some(cut(text, LONGEST))),
            _ => (None, None),
        };
        Reason {
            test: cut(&test.id, NAME),
            titles: names(&test.titles),
            file: cut(&test.file.to_string_lossy(), NAME),
            line: test.line,
            step: blamed.map(|(at, ..)| at),
            title: blamed.map(|(_, step, _)| cut(&step.title, NAME)),
            error: cut(error.unwrap_or("The test failed, and nothing says why."), LONGEST),
            similar: self.seen.as_ref().map(|seen| names(&seen.similar)).unwrap_or_default(),
            tests: 1,
            picture,
            text,
            troubles: self.troubles.clone(),
            seen: self.seen.as_ref().map(|seen| Seen {
                title: cut(&seen.title, NAME),
                url: seen.url.as_deref().map(|url| cut(url, NAME)),
                lines: seen.lines.iter().map(|line| cut(line, NAME)).collect(),
                ..Seen::default()
            }),
        }
    }
}

/// Whether a test that ended failed. A command before this one tells only how it ended.
pub fn has_failed(status: &str, is_failure: Option<bool>) -> bool {
    is_failure.unwrap_or(matches!(status, "failed" | "timedOut"))
}

fn cut(text: &str, longest: usize) -> String {
    text[..text.floor_char_boundary(longest)].to_owned()
}

fn names(all: &[String]) -> Vec<String> {
    all.iter().take(NAMES).map(|name| cut(name, NAME)).collect()
}

fn short_names(all: &[String]) -> Vec<String> {
    all.iter().take(PARTS).map(|name| cut(name, SHORT)).collect()
}

/// Everything that is known about a run by now.
#[derive(Default)]
pub struct Story {
    listed: Vec<Listed>,
    /// Where the test with this id is among them.
    places: HashMap<String, usize>,
    tries: HashMap<String, Try>,
}

impl Story {
    pub fn hear(&mut self, event: Event) {
        match event {
            // A run that is carried on with finds its tests again.
            Event::Found { tests } => {
                for test in tests {
                    match self.places.get(&test.id) {
                        Some(at) => self.listed[*at] = test,
                        None => {
                            self.places.insert(test.id.clone(), self.listed.len());
                            self.listed.push(test);
                        }
                    }
                }
            }
            Event::Began { test, attempt, carries_on, .. } => {
                let before = self.tries.remove(&test).filter(|before| attempt > 0 && !carries_on && before.is_failure);
                let listed = self.places.get(&test).map(|at| &self.listed[*at]);
                let failed_before = before.zip(listed).map(|(before, listed)| before.line(listed));
                self.tries.insert(test, Try { failed_before, ..Try::default() });
            }
            Event::StepBegan { test, step, parent, title, .. } => {
                if let Some(now) = self.tries.get_mut(&test) {
                    let is_outermost = parent == 0;
                    let parent = now.places.get(&parent).copied().filter(|_| !is_outermost);
                    now.places.insert(step, now.steps.len());
                    now.steps.push(Step { parent, is_outermost, title, error: None });
                }
            }
            Event::StepEnded { test, step, title, error, .. } => {
                let now = self.tries.get_mut(&test);
                if let Some(ended) = now.and_then(|now| now.steps.get_mut(*now.places.get(&step)?)) {
                    ended.error = error;
                    ended.title = title.unwrap_or_else(|| std::mem::take(&mut ended.title));
                }
            }
            Event::Screen { test, shows, .. } => {
                if let Some(now) = self.tries.get_mut(&test) {
                    now.shows = Some(shows);
                }
            }
            Event::Seen { test, view } => {
                if let Some(now) = self.tries.get_mut(&test) {
                    now.seen = Some(view);
                }
            }
            Event::Request { test, method, url, status, error, .. } => {
                let why = error.or_else(|| status.filter(|status| *status >= 400).map(|status| status.to_string()));
                if let (Some(now), Some(why)) = (self.tries.get_mut(&test), why) {
                    now.trouble(&format!("{method} {url}: {why}"));
                }
            }
            Event::Ended { test, status, is_failure, is_aside, duration, errors, page_errors, .. } => {
                let now = self.tries.entry(test).or_default();
                (now.has_ended, now.is_failure) = (true, has_failed(&status, is_failure));
                now.is_skipped = status == "skipped";
                (now.is_aside, now.is_cut_off, now.duration) = (is_aside, status == "interrupted", duration);
                now.errors = errors;
                page_errors.iter().for_each(|error| now.trouble(error));
            }
            _ => {}
        }
    }

    pub fn tests(&self) -> usize {
        self.listed.len()
    }

    pub fn done(&self) -> usize {
        self.tries.values().filter(|now| now.has_ended).count()
    }

    pub fn failed(&self) -> usize {
        self.tries.values().filter(|now| now.is_failure).count()
    }

    pub fn skipped(&self) -> usize {
        self.tries.values().filter(|now| now.is_skipped).count()
    }

    /// The first tests that failed and then passed.
    pub fn flaky(&self) -> Vec<Flaky> {
        let is_flaky = |test: &&Listed| self.tries.get(&test.id).is_some_and(|now| now.outcome(test).verdict == Verdict::Flaky);
        let flaky = self.listed.iter().filter(is_flaky);
        let shown = |test: &Listed| {
            let file = cut(&test.file.to_string_lossy(), SHORT);
            Flaky { titles: short_names(&test.titles), file, line: test.line }
        };
        flaky.take(NAMES).map(shown).collect()
    }

    /// Why tests failed, in short.
    pub fn failures(&self) -> Vec<Failure> {
        let shown = |Reason { titles, file, line, error, tests, .. }: Reason| Failure {
            titles: short_names(&titles),
            file: cut(&file, SHORT),
            line,
            error: cut(&error, NAME),
            tests,
        };
        self.reasons().into_iter().take(FAILURES).map(shown).collect()
    }

    /// How each test went, in their order.
    pub fn outcomes(&self) -> Vec<Went> {
        let went = |test: &Listed| {
            let name = Name {
                test: cut(&test.id, NAME),
                project: cut(&test.project, NAME),
                file: cut(&test.file.to_string_lossy(), NAME),
                line: test.line,
                titles: names(&test.titles),
            };
            let outcome = self.tries.get(&test.id).map(|now| now.outcome(test));
            Went { name, outcome: outcome.unwrap_or(Outcome { verdict: Verdict::NotRun, duration: None, error: None }) }
        };
        self.listed.iter().map(went).collect()
    }

    /// Why tests failed, in the order of the tests.
    pub fn reasons(&self) -> Vec<Reason> {
        let mut reasons: Vec<Reason> = Vec::new();
        let mut known = HashMap::new();
        for test in &self.listed {
            let Some(now) = self.tries.get(&test.id).filter(|now| now.is_failure) else { continue };
            let reason = now.reason(test);
            let at = *known.entry(reason.essence()).or_insert(reasons.len());
            match reasons.get_mut(at) {
                Some(same) => same.tests += 1,
                None => reasons.push(reason),
            }
        }
        reasons
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn story(events: impl IntoIterator<Item = Value>) -> Story {
        let mut story = Story::default();
        events.into_iter().for_each(|event| story.hear(serde_json::from_value(event).unwrap()));
        story
    }

    fn found(ids: &[&str]) -> Value {
        let test = |id| json!({ "id": id, "project": "", "file": "a.spec.ts", "line": 3, "titles": [id], "plugins": [] });
        json!({ "event": "found", "tests": ids.iter().map(test).collect::<Vec<_>>() })
    }

    fn began(test: &str, attempt: u32) -> Value {
        json!({ "event": "began", "test": test, "attempt": attempt, "carries_on": false, "at": 0, "worker": 0 })
    }

    fn step(test: &str, step: u64, parent: u64, title: &str, error: Option<&str>) -> [Value; 2] {
        [
            json!({ "event": "step_began", "test": test, "step": step, "parent": parent, "title": title, "kind": "", "start": 0 }),
            json!({ "event": "step_ended", "test": test, "step": step, "duration": 1, "error": error, "kept": false }),
        ]
    }

    fn ended(test: &str, status: &str, error: Option<&str>) -> Value {
        let errors: Vec<_> = error.into_iter().map(|message| json!({ "message": message })).collect();
        json!({ "event": "ended", "test": test, "status": status, "is_failure": status != "passed", "duration": 1, "kept": false, "errors": errors, "page_errors": [] })
    }

    #[test]
    fn tests_that_fail_alike_are_one_reason() {
        let mut events = vec![found(&["a", "b", "c", "d"])];
        for (test, waited) in [("a", "5000ms"), ("b", "4.9s")] {
            events.push(began(test, 0));
            events.extend(step(test, 1, 0, "open", None));
            events.extend(step(test, 2, 0, "pay", Some(&format!("no button after {waited}"))));
            events.push(ended(test, "failed", Some(&format!("no button after {waited}"))));
        }
        events.extend([began("c", 0), ended("c", "timedOut", Some("too slow")), began("d", 0), ended("d", "passed", None)]);
        let story = story(events);
        assert_eq!((story.tests(), story.done(), story.failed()), (4, 4, 3));
        let reasons = story.reasons();
        let said: Vec<_> = reasons.iter().map(|reason| (reason.test.as_str(), reason.tests, reason.step)).collect();
        assert_eq!(said, [("a", 2, Some(2)), ("c", 1, None)]);
        assert_eq!(reasons[1].error, "too slow");
    }

    #[test]
    fn each_test_went_one_way() {
        let aside = json!({ "event": "ended", "test": "aside", "status": "failed", "is_failure": false, "is_aside": true, "duration": 1,
            "kept": false, "errors": [{ "message": "known" }], "page_errors": [] });
        let story = story([
            found(&["passes", "flaky", "fails", "aside", "skipped", "stopped", "never"]),
            began("passes", 0),
            ended("passes", "passed", None),
            began("flaky", 0),
            ended("flaky", "failed", Some("late\nand more")),
            began("flaky", 1),
            ended("flaky", "passed", None),
            began("fails", 0),
            ended("fails", "failed", Some("once")),
            began("fails", 1),
            ended("fails", "failed", Some("twice")),
            began("aside", 0),
            aside,
            began("skipped", 0),
            json!({ "event": "ended", "test": "skipped", "status": "skipped", "duration": 0, "kept": false, "errors": [], "page_errors": [] }),
            began("stopped", 0),
            json!({ "event": "ended", "test": "stopped", "status": "interrupted", "duration": 2, "kept": false, "errors": [], "page_errors": [] }),
        ]);
        let went: Vec<_> = story.outcomes().into_iter().map(|went| (went.outcome.verdict, went.outcome.error)).collect();
        let said = |error: &str| Some(error.to_owned());
        assert_eq!(
            went,
            [
                (Verdict::Passed, None),
                (Verdict::Flaky, said("late")),
                (Verdict::Failed, said("twice")),
                (Verdict::Aside, said("known")),
                (Verdict::Skipped, None),
                (Verdict::NotRun, None),
                (Verdict::NotRun, None),
            ]
        );
    }

    #[test]
    fn an_error_that_the_test_caught_is_not_the_reason() {
        let mut events = vec![found(&["a"]), began("a", 0)];
        events.extend(step("a", 1, 0, "outer", Some("inner failed")));
        events.extend(step("a", 2, 1, "inner", Some("inner failed")));
        events.extend(step("a", 3, 0, "caught", Some("never mind")));
        events.push(ended("a", "failed", Some("Error: inner failed\nReceived: 4")));
        let reason = story(events).reasons().remove(0);
        assert_eq!(reason.error, "Error: inner failed\nReceived: 4");
        assert_eq!((reason.step, reason.title.as_deref()), (Some(1), Some("inner")));
    }

    #[test]
    fn steps_that_claim_to_be_inside_of_each_other_do_no_harm() {
        let mut events = vec![found(&["a"]), began("a", 0)];
        for (id, parent) in [(1, 0), (2, 1), (1, 2), (2, 1), (3, 3)] {
            events.extend(step("a", id, parent, "round", Some("and round")));
        }
        events.push(ended("a", "failed", None));
        assert_eq!(story(events).reasons()[0].step, Some(1));
    }

    #[test]
    fn a_test_that_is_found_again_is_still_one() {
        let failed = || [found(&["a"]), began("a", 0), ended("a", "failed", Some("too slow"))];
        let story = story(failed().into_iter().chain(failed()));
        assert_eq!((story.tests(), story.done(), story.failed()), (1, 1, 1));
        assert_eq!(story.reasons()[0].tests, 1);
    }

    #[test]
    fn a_test_that_passes_later_has_not_failed() {
        let events =
            [found(&["a"]), began("a", 0), ended("a", "failed", Some("once")), began("a", 1), ended("a", "passed", None)];
        let story = story(events);
        assert_eq!((story.done(), story.failed(), story.reasons().len()), (1, 0, 0));
        assert_eq!(story.flaky().len(), 1);
    }

    #[test]
    fn a_test_that_is_mended_and_carried_on_with_is_not_flaky() {
        let mut again = began("a", 1);
        again["carries_on"] = true.into();
        let story = story([found(&["a"]), began("a", 0), ended("a", "failed", Some("once")), again, ended("a", "passed", None)]);
        assert!(story.flaky().is_empty());
    }
}
