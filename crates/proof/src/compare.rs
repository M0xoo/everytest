//! Compares the code of two versions of tests: whether the new one still checks what the old one did.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use everytest_playwright::outline::{Call, Check, Kind, Step, Unit, Within};
use serde::Serialize;

/// What a difference means, from the least to the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Weight {
    /// No code can say whether it is right.
    Person,
    /// The test proves less than before.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub weight: Weight,
    pub file: PathBuf,
    /// In the new version, or in the old one if that is all there is.
    pub line: u32,
    pub said: String,
    /// Holds only if what is on that line never took longer than this, in milliseconds.
    #[serde(skip)]
    pub unless_over: Option<f64>,
}

/// One file before and after. A file that is not there has no units.
pub struct Versions<'a> {
    pub file: &'a Path,
    pub old: &'a [Unit],
    pub new: &'a [Unit],
}

/// What Playwright waits for a check and for a whole test, if nobody says otherwise.
const CHECK_LIMIT: f64 = 5_000.0;
const TEST_LIMIT: f64 = 30_000.0;

/// Compare values. All others look at something of the app themselves, and wait for it.
const OF_VALUES: &[&str] = &[
    "toBe",
    "toBeCloseTo",
    "toBeDefined",
    "toBeFalsy",
    "toBeGreaterThan",
    "toBeGreaterThanOrEqual",
    "toBeInstanceOf",
    "toBeLessThan",
    "toBeLessThanOrEqual",
    "toBeNaN",
    "toBeNull",
    "toBeTruthy",
    "toBeUndefined",
    "toContain",
    "toContainEqual",
    "toEqual",
    "toHaveLength",
    "toHaveProperty",
    "toMatch",
    "toMatchObject",
    "toStrictEqual",
    "toThrow",
];
/// Say less about a value than the others do.
const VAGUE: &[&str] = &[
    "toBeAttached",
    "toBeDefined",
    "toBeTruthy",
    "toBeVisible",
    "toContain",
    "toContainText",
    "toBeGreaterThan",
    "toBeGreaterThanOrEqual",
    "toBeLessThan",
    "toBeLessThanOrEqual",
    "toMatch",
    "toMatchObject",
];
/// Change what the app is or answers.
const CHANGES_APP: &[&str] = &[
    "addInitScript",
    "addScriptTag",
    "addStyleTag",
    "evaluate",
    "evaluateAll",
    "exposeFunction",
    "route",
    "routeFromHAR",
    "routeWebSocket",
    "setContent",
];
/// What is given to them is part of what the test tries.
const ENTERS: &[&str] = &["fill", "press", "pressSequentially", "selectOption", "setChecked", "setInputFiles", "type", "submit"];
const PAUSES: &[&str] = &["waitForTimeout", "setTimeout", "sleep", "delay"];
const MODIFIERS: &[&str] = &["skip", "fixme", "fail", "only"];

/// What differs in a way that matters. `used` are the checks of all tests that may use what changed.
pub fn compare(files: &[Versions], used: &[Check]) -> Vec<Finding> {
    let mut findings = Vec::new();
    let (mut gone, mut came) = (Vec::new(), Vec::new());
    let mut files: Vec<_> = files.iter().map(|Versions { file, old, new }| Versions { file, old, new }).collect();
    pair_renamed(&mut files);
    for Versions { file, old, new } in &files {
        let mut comparison = Comparison { file, used, findings: &mut findings, gone: &mut gone, came: &mut came };
        comparison.units(old, new);
    }
    for (file, step, check) in gone {
        let moved = came.iter().position(|(_, new_step, new): &(PathBuf, Step, Check)| {
            *new == check && new_step.within.iter().all(|within| step.within.contains(within))
        });
        let (weight, said) = match moved {
            Some(place) => {
                let (to, step, _) = came.remove(place);
                (Weight::Person, format!("the check {} moved to {}:{}", show(&check), to.display(), step.line))
            }
            None => (Weight::Refused, format!("the check {} is gone", show(&check))),
        };
        findings.push(Finding { weight, file, line: step.line, said, unless_over: None });
    }
    findings.sort_by(|a, b| (b.weight, &a.file, a.line).cmp(&(a.weight, &b.file, b.line)));
    findings
}

/// Takes a file that is gone and a new one for the same, if most of its tests are in there.
fn pair_renamed(files: &mut Vec<Versions>) {
    let tests = |units: &[Unit]| units.iter().filter(|unit| unit.is_test).map(|unit| unit.name.clone()).collect::<Vec<_>>();
    let is_gone = |file: &Versions| file.new.is_empty() && !file.old.is_empty();
    while let Some((gone, came)) = files.iter().enumerate().filter(|(_, file)| is_gone(file)).find_map(|(place, gone)| {
        let names = tests(gone.old);
        let same = |file: &Versions| tests(file.new).iter().filter(|name| names.contains(name)).count();
        let came = files.iter().position(|file| file.old.is_empty() && !names.is_empty() && same(file) * 2 > names.len());
        came.map(|came| (place, came))
    }) {
        files[came].old = files[gone].old;
        files.remove(gone);
    }
}

struct Comparison<'a> {
    file: &'a Path,
    used: &'a [Check],
    findings: &'a mut Vec<Finding>,
    /// Checks that are only in the old version, and only in the new one.
    gone: &'a mut Vec<(PathBuf, Step, Check)>,
    came: &'a mut Vec<(PathBuf, Step, Check)>,
}

impl Comparison<'_> {
    fn find(&mut self, weight: Weight, line: u32, said: impl Into<String>) {
        self.findings.push(Finding { weight, file: self.file.to_owned(), line, said: said.into(), unless_over: None });
    }

    fn longer(&mut self, line: u32, before: f64, said: String) {
        let finding = Finding { weight: Weight::Refused, file: self.file.to_owned(), line, said, unless_over: Some(before) };
        self.findings.push(finding);
    }

    fn units(&mut self, old: &[Unit], new: &[Unit]) {
        let mut left: Vec<&Unit> = new.iter().collect();
        let mut alone = Vec::new();
        let mut pairs = Vec::new();
        for unit in old {
            match left.iter().position(|other| other.name == unit.name && other.is_test == unit.is_test) {
                Some(place) => pairs.push((unit, left.remove(place))),
                None => alone.push(unit),
            }
        }
        for unit in alone {
            let alike =
                |other: &Unit| other.steps.iter().filter(|step| unit.steps.iter().any(|old| old.kind == step.kind)).count();
            let best = (0..left.len())
                .filter(|place| left[*place].is_test == unit.is_test && alike(left[*place]) * 2 >= unit.steps.len().max(1))
                .max_by_key(|place| alike(left[*place]));
            match best {
                Some(place) => {
                    let new = left.remove(place);
                    if unit.is_test {
                        let said = format!("the test {} is now called {}", title(unit), title(new));
                        self.find(Weight::Person, new.line, said);
                    }
                    pairs.push((unit, new));
                }
                None if unit.is_test => self.find(Weight::Refused, unit.line, format!("the test {} is gone", title(unit))),
                None => pairs.push((unit, &NOTHING)),
            }
        }
        // A new test takes nothing away, but a new function can.
        pairs.extend(left.into_iter().filter(|unit| !unit.is_test).map(|unit| (&NOTHING, unit)));
        let outside = |units: &[Unit]| units.first().map(names).unwrap_or_default();
        let (old_names, new_names) = (outside(old), outside(new));
        for (old, new) in pairs {
            self.unit(&resolved(old, &old_names), &resolved(new, &new_names));
        }
    }

    fn unit(&mut self, old: &Unit, new: &Unit) {
        self.checks(old, new);
        self.calls(old, new);
        self.order(old, new);
        self.values(old, new);
        let leaves = |unit: &Unit| unit.steps.iter().filter(|step| step.kind == Kind::Leaves).count();
        if new.is_test && leaves(new) > leaves(old) {
            let line = new.steps.iter().rfind(|step| step.kind == Kind::Leaves).map_or(new.line, |step| step.line);
            self.find(Weight::Refused, line, "the test can now end before its checks");
        }
    }

    fn checks(&mut self, old: &Unit, new: &Unit) {
        let (old, new) = (checks(old), checks(new));
        let mut new_left = vec![true; new.len()];
        for (old_place, new_place) in align(&old, &new, |(_, old), (_, new)| likeness(old, new)) {
            match (old_place, new_place) {
                (Some(old_place), Some(new_place)) => {
                    new_left[new_place] = false;
                    self.check(old[old_place], new[new_place]);
                }
                (Some(place), None) => self.gone.push((self.file.to_owned(), old[place].0.clone(), old[place].1.clone())),
                _ => {}
            }
        }
        let came = new.iter().zip(new_left).filter(|(_, is_left)| *is_left);
        self.came.extend(came.map(|((step, check), _)| (self.file.to_owned(), (*step).clone(), (*check).clone())));
    }

    /// A check that is made before what it is about says nothing of it.
    fn order(&mut self, old: &Unit, new: &Unit) {
        let place = |unit: &Unit, step: &Step| unit.steps.iter().position(|other| std::ptr::eq(other, step)).unwrap_or_default();
        let (old_calls, new_calls) = (calls(old), calls(new));
        let (old_checks, new_checks) = (checks(old), checks(new));
        let steps = align(&old_calls, &new_calls, |(_, old), (_, new)| alike(old, new));
        let steps: Vec<_> = steps
            .into_iter()
            .filter_map(|(was, now)| Some((old_calls[was?], new_calls[now?])))
            .filter(|((step, _), _)| step.statement.is_some())
            .collect();
        for (was, now) in align(&old_checks, &new_checks, |(_, old), (_, new)| likeness(old, new)) {
            let Some((was, now)) = was.zip(now) else { continue };
            let ((was, _), (now, check)) = (old_checks[was], new_checks[now]);
            let is_early = |((old_call, _), (new_call, _)): &&((&Step, &Call), (&Step, &Call))| {
                place(old, old_call) < place(old, was) && place(new, new_call) > place(new, now)
            };
            if let Some((_, (_, call))) = steps.iter().find(is_early) {
                self.find(Weight::Person, now.line, format!("{} is now checked before {}", show(check), show_call(call)));
            }
        }
    }

    fn check(&mut self, (old_step, old): (&Step, &Check), (step, new): (&Step, &Check)) {
        let line = step.line;
        let written = old;
        let same = waiting(old, new);
        let old = same.as_ref().unwrap_or(old);
        for (within, said) in [
            (Within::Swallowed, "its failure is now swallowed"),
            (Within::Condition, "it is now checked only sometimes"),
            (Within::Loop, "it is now checked in a loop, which may have no turn"),
        ] {
            let count = |step: &Step| step.within.iter().filter(|inside| **inside == within).count();
            if count(step) > count(old_step) {
                let weight = if within == Within::Loop { Weight::Person } else { Weight::Refused };
                self.find(weight, line, format!("{}: {said}", show(new)));
            }
        }
        // One that compares a value is over at once.
        let waits = |check: &Check| !OF_VALUES.contains(&check.matcher.as_str()) || check.subject.contains("=>");
        if step.is_loose && waits(new) && !(old_step.is_loose && waits(written)) {
            self.find(Weight::Refused, line, format!("nothing waits for {} any more, so its failure can go unheard", show(new)));
        }
        let was = || format!("{} was {}", show(new), show(old));
        if old.is_not != new.is_not {
            self.find(Weight::Refused, line, format!("the check says the opposite: {}", was()));
            return;
        }
        if old.matcher != new.matcher {
            let is_vague = |check: &Check| VAGUE.contains(&check.matcher.as_str());
            let attached = new.matcher == "toBeAttached";
            let is_weaker = attached || is_vague(new) && !is_vague(old);
            let (weight, said) = if is_weaker {
                (Weight::Refused, "the check says less")
            } else {
                (Weight::Person, "the check is about something else")
            };
            self.find(weight, line, format!("{said}: {}", was()));
        } else if old.expected != new.expected {
            if is_looser(old, new) {
                self.find(Weight::Refused, line, format!("the check accepts more: {}", was()));
            } else {
                self.find(Weight::Person, line, format!("another value is expected, is that wanted? {}", was()));
            }
        }
        if old.subject != new.subject {
            self.subject(old, new, line);
        }
        self.options(&old.options, &new.options, line, &show(new), Some(CHECK_LIMIT));
    }

    /// The check looks at something else than before.
    fn subject(&mut self, old: &Check, new: &Check, line: u32) {
        let was = format!("{} was {}", show(new), show(old));
        let whole = ["'body'", "'html'", "':root'", "'*'"];
        let is_whole = |check: &Check| whole.iter().any(|place| check.subject.ends_with(&format!("locator({place})")));
        if is_constant(&new.subject) && !is_constant(&old.subject) {
            self.find(Weight::Refused, line, format!("the check looks at nothing of the app: {was}"));
        } else if is_whole(new) && !is_whole(old) {
            self.find(Weight::Refused, line, format!("the check accepts more, as it looks everywhere: {was}"));
        } else if OF_VALUES.contains(&new.matcher.rsplit('.').next().unwrap_or_default()) {
            self.find(Weight::Person, line, format!("the check looks at something else: {was}"));
        } else if passes_without(new) {
            self.find(
                Weight::Person,
                line,
                format!("the check also passes if nothing is found, and looks for something else: {was}"),
            );
        } else if picks(&new.subject) > picks(&old.subject) {
            self.find(Weight::Person, line, format!("the check picks one of several: {was}"));
        } else if new.expected.is_empty() && words(&old.subject) != words(&new.subject) {
            self.find(Weight::Person, line, format!("another text is expected, is that wanted? {was}"));
        }
    }

    fn options(&mut self, old: &[(String, String)], new: &[(String, String)], line: u32, what: &str, limit: Option<f64>) {
        let get = |options: &[(String, String)], name: &str| {
            options.iter().rfind(|(other, _)| other == name).map(|(_, value)| value.clone())
        };
        for (name, value) in new {
            let before = get(old, name);
            if before.as_ref() == Some(value) {
                continue;
            }
            match name.as_str() {
                "force" if value != "false" => self.find(Weight::Refused, line, format!("{what} is now forced")),
                "timeout" => {
                    let was = before.as_deref().map_or(limit, milliseconds);
                    match (was, milliseconds(value)) {
                        (Some(was), Some(now)) if now > was || now == 0.0 && was != 0.0 => {
                            self.longer(line, was, format!("{what} may take longer: {now} ms, was {was} ms"));
                        }
                        (_, None) => self.find(Weight::Person, line, format!("{what} has another time limit: {value}")),
                        _ => {}
                    }
                }
                // Only checks have a limit of their own, and only of them every option says what they accept.
                _ if limit.is_some() => {
                    self.find(Weight::Person, line, format!("{what} has another option: {name}: {value}"));
                }
                _ => {}
            }
        }
        if limit.is_some() {
            for (name, value) in old.iter().filter(|(name, _)| name != "timeout" && get(new, name).is_none()) {
                self.find(Weight::Person, line, format!("{what} lost an option: {name}: {value}"));
            }
        }
    }

    fn calls(&mut self, old: &Unit, new: &Unit) {
        let (old, new) = (calls(old), calls(new));
        for pair in align(&old, &new, |(_, old), (_, new)| alike(old, new)) {
            match pair {
                (Some(old_place), Some(new_place)) => self.call(old[old_place], new[new_place]),
                (Some(place), None) => {
                    let (step, call) = old[place];
                    let does_nothing = PAUSES.contains(&call.method.as_str())
                        || matches!(call.on.as_str(), "console" | "test" | "test.describe")
                        || call.method == "waitForLoadState";
                    if step.statement.is_some() && !does_nothing {
                        self.find(Weight::Person, step.line, format!("the step {} is left out", show_call(call)));
                    }
                }
                (None, Some(place)) => self.added(new[place]),
                (None, None) => {}
            }
        }
    }

    fn call(&mut self, (old_step, old): (&Step, &Call), (step, new): (&Step, &Call)) {
        let line = step.line;
        let swallowed = |step: &Step| step.within.contains(&Within::Swallowed);
        if swallowed(step) && !swallowed(old_step) {
            self.find(Weight::Refused, line, format!("the failure of {} is now swallowed", show_call(new)));
        }
        if new.on == "test" || new.on == "test.describe" {
            if old != new {
                self.settings(&old.arguments, &old.options, new, line);
            }
            return;
        }
        if PAUSES.contains(&new.method.as_str()) {
            if old.arguments != new.arguments && pause(new) > pause(old) {
                self.find(Weight::Refused, line, format!("{} waits longer without a reason", show_call(new)));
            }
            return;
        }
        if picks(&new.on) > picks(&old.on) {
            let said = format!("{} picks one of several: it was {}", show_call(new), show_call(old));
            self.find(Weight::Person, line, said);
        }
        if old.method != new.method {
            // What the app calls its functions is its own affair. The checks say whether they do the same.
            if ACTS.contains(&old.method.as_str()) || ACTS.contains(&new.method.as_str()) {
                self.find(
                    Weight::Person,
                    line,
                    format!("the test does something else: {} was {}", show_call(new), show_call(old)),
                );
            }
            return;
        }
        // `page.fill('#name', 'Ada')` begins with where.
        let given = |call: &Call| {
            let place = usize::from(matches!(call.on.as_str(), "page" | "frame"));
            call.arguments.iter().skip(place).cloned().collect::<Vec<_>>()
        };
        let is_input = ENTERS.contains(&new.method.as_str()) && given(old) != given(new);
        let is_helper = old.on == new.on && old.arguments != new.arguments && !POINTS.contains(&new.method.as_str());
        if is_input || is_helper && !ENTERS.contains(&new.method.as_str()) {
            let said = format!("the test tries something else: {} was {}", show_call(new), show_call(old));
            self.find(Weight::Person, line, said);
        }
        self.options(&old.options, &new.options, line, &show_call(new), None);
    }

    fn added(&mut self, (step, call): (&Step, &Call)) {
        let line = step.line;
        if call.on == "test" || call.on == "test.describe" {
            self.settings(&[], &[], call, line);
        } else if call.method == "catch" {
            self.find(Weight::Refused, line, format!("a failure is now swallowed: {}", show_call(call)));
        } else if call.method == "dispatchEvent" {
            self.find(Weight::Refused, line, format!("{} does what nobody at the screen could", show_call(call)));
        } else if PAUSES.contains(&call.method.as_str()) {
            let (weight, why) = if step.within.contains(&Within::Loop) {
                (Weight::Person, "waits between two turns of a loop")
            } else {
                (Weight::Refused, "waits without a reason")
            };
            self.find(weight, line, format!("{} {why}", show_call(call)));
        } else if CHANGES_APP.contains(&call.method.as_str()) {
            self.find(Weight::Person, line, format!("the test now changes the app or reads it from inside: {}", show_call(call)));
        } else if call.on == "expect" {
            self.find(Weight::Person, line, format!("checks are set up in another way: {}", show_call(call)));
        }
        self.options(&[], &call.options, line, &show_call(call), None);
    }

    /// `test.skip()`, `test.setTimeout(…)`, `test.describe.configure(…)` and the like.
    fn settings(&mut self, before: &[String], options: &[(String, String)], new: &Call, line: u32) {
        let method = new.method.as_str();
        let is_new = before.is_empty() && options.is_empty();
        if MODIFIERS.contains(&method) {
            if is_new || before != new.arguments {
                let what = match method {
                    "only" => "all other tests are left out",
                    "fail" => "the test is now expected to fail",
                    _ => "the test is now left out",
                };
                self.find(Weight::Refused, line, format!("{what}: test.{method}"));
            }
        } else if method == "slow" {
            if is_new {
                self.longer(line, TEST_LIMIT, "the test may take three times as long: test.slow".to_owned());
            }
        } else if method == "setTimeout" {
            let was = before.first().and_then(|value| milliseconds(value)).unwrap_or(TEST_LIMIT);
            match new.arguments.first().and_then(|value| milliseconds(value)) {
                Some(now) if now > was || now == 0.0 && was != 0.0 => {
                    self.longer(line, was, format!("the test may take longer: {now} ms, was {was} ms"));
                }
                Some(_) => {}
                None => self.find(Weight::Person, line, "the test has another time limit"),
            }
        } else {
            for (name, value) in new.options.iter().filter(|field| !options.contains(field)) {
                let is_retry = name == "retries" && value != "0";
                let weight = if is_retry { Weight::Refused } else { Weight::Person };
                self.find(weight, line, format!("the test is set up in another way: {name}: {value}"));
            }
            for (name, _) in options.iter().filter(|(name, _)| new.options.iter().all(|(other, _)| other != name)) {
                self.find(Weight::Person, line, format!("the test is set up in another way: without {name}"));
            }
        }
    }

    /// Values that have a name, answers and conditions.
    fn values(&mut self, old: &Unit, new: &Unit) {
        let mut before: HashMap<&str, Vec<&str>> = HashMap::new();
        for (_, name, value) in named(old).rev() {
            before.entry(name).or_default().push(value);
        }
        for (line, name, now) in named(new) {
            let Some(was) = before.get_mut(name).and_then(Vec::pop).filter(|was| *was != now) else { continue };
            if !is_locator(was) || !is_locator(now) {
                let what = match name {
                    "return" => format!("{} answers", title(new)),
                    "if" => "the condition".to_owned(),
                    name => name.to_owned(),
                };
                self.find(Weight::Person, line, format!("{what} is something else now: {} was {}", short(now), short(was)));
                continue;
            }
            // Where it is looked at may be in another file.
            let called = if name == "return" { new.name.last().map_or("", String::as_str) } else { name };
            let called = called.rsplit('.').next().unwrap_or(called);
            let is_it = |check: &&Check| check.subject.split(|letter: char| !letter.is_alphanumeric()).any(|word| word == called);
            let mut used = self.used.iter().filter(is_it);
            let matters = |check: &Check| passes_without(check) || check.expected.is_empty() && words(was) != words(now);
            if !new.is_test && used.any(matters) || picks(now) > picks(was) {
                let said = format!("a check looks for something else now: {called} is {}, was {}", short(now), short(was));
                self.find(Weight::Person, line, said);
            }
        }
        let expects = |unit: &Unit| {
            let imports = unit.steps.iter().filter_map(|step| match &step.kind {
                Kind::Import { from, names } if names.iter().any(|name| name == "expect" || name == "test") => {
                    Some((step.line, from.clone()))
                }
                _ => None,
            });
            imports.collect::<Vec<_>>()
        };
        for ((_, was), (line, now)) in expects(old).into_iter().zip(expects(new)) {
            if was != now {
                self.find(Weight::Person, line, format!("test or expect comes from {now}, was {was}"));
            }
        }
    }
}

static NOTHING: Unit = Unit { name: Vec::new(), is_test: false, line: 0, steps: Vec::new() };

/// What somebody at the screen does.
const ACTS: &[&str] = &[
    "check",
    "clear",
    "click",
    "dblclick",
    "dragTo",
    "fill",
    "focus",
    "goto",
    "hover",
    "press",
    "pressSequentially",
    "reload",
    "selectOption",
    "setChecked",
    "setInputFiles",
    "submit",
    "tap",
    "type",
    "uncheck",
];

/// Actions whose arguments only say where.
const POINTS: &[&str] = &["click", "dblclick", "tap", "hover", "check", "uncheck", "focus", "goto", "dragTo", "clear"];

fn title(unit: &Unit) -> String {
    unit.name.join(" › ")
}

fn checks(unit: &Unit) -> Vec<(&Step, &Check)> {
    unit.steps.iter().filter_map(|step| if let Kind::Check(check) = &step.kind { Some((step, check)) } else { None }).collect()
}

/// Without what only says where something is.
fn calls(unit: &Unit) -> Vec<(&Step, &Call)> {
    let finds = |method: &str| {
        method.starts_with("getBy")
            || matches!(method, "locator" | "frameLocator" | "filter" | "first" | "last" | "nth" | "and" | "or" | "contentFrame")
    };
    let calls = unit.steps.iter().filter_map(|step| if let Kind::Call(call) = &step.kind { Some((step, call)) } else { None });
    calls.filter(|(_, call)| !finds(&call.method)).collect()
}

fn named(unit: &Unit) -> impl DoubleEndedIterator<Item = (u32, &str, &str)> {
    unit.steps.iter().filter_map(|step| match &step.kind {
        Kind::Named { name, value } => Some((step.line, name.as_str(), value.as_str())),
        _ => None,
    })
}

/// The locators that have a name.
fn names(unit: &Unit) -> HashMap<String, String> {
    named(unit).filter(|(_, _, value)| is_locator(value)).map(|(_, name, value)| (name.to_owned(), value.to_owned())).collect()
}

/// `unit` with the locators themselves in its checks, instead of their names.
fn resolved(unit: &Unit, outside: &HashMap<String, String>) -> Unit {
    let own = names(unit);
    let mut unit = unit.clone();
    for step in &mut unit.steps {
        if let Kind::Check(check) = &mut step.kind {
            let start = if check.subject.starts_with("await ") { "await ".len() } else { 0 };
            let end = check.subject.find('.').unwrap_or(check.subject.len()).max(start);
            if let Some(locator) = own.get(&check.subject[start..end]).or_else(|| outside.get(&check.subject[start..end])) {
                check.subject.replace_range(start..end, &locator.clone());
            }
        }
    }
    unit
}

/// Pairs two lists in their order, so that the likeness of the pairs is highest. Those with none stay alone.
fn align<T>(old: &[T], new: &[T], likeness: impl Fn(&T, &T) -> u32) -> Vec<(Option<usize>, Option<usize>)> {
    let width = new.len() + 1;
    let mut best = vec![0_u32; (old.len() + 1) * width];
    let mut like = vec![0_u32; old.len() * new.len()];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            let this = likeness(&old[i], &new[j]);
            like[i * new.len() + j] = this;
            let paired = if this > 0 { best[(i + 1) * width + j + 1] + this } else { 0 };
            best[i * width + j] = paired.max(best[(i + 1) * width + j]).max(best[i * width + j + 1]);
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut pairs = Vec::new();
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() {
            let this = like[i * new.len() + j];
            if this > 0 && best[i * width + j] == best[(i + 1) * width + j + 1] + this {
                pairs.push((Some(i), Some(j)));
                (i, j) = (i + 1, j + 1);
                continue;
            }
        }
        if i < old.len() && (j == new.len() || best[i * width + j] == best[(i + 1) * width + j]) {
            pairs.push((Some(i), None));
            i += 1;
        } else {
            pairs.push((None, Some(j)));
            j += 1;
        }
    }
    pairs
}

/// `old` as the check that waits, if it compared what it read once and `new` waits at the same place:
/// `expect(await a.textContent()).toBe(b)` as `expect(a).toHaveText(b)`.
fn waiting(old: &Check, new: &Check) -> Option<Check> {
    if OF_VALUES.contains(&new.matcher.as_str()) {
        return None;
    }
    let read = old.subject.strip_prefix("await ")?;
    let is_part = match old.matcher.as_str() {
        "toBe" | "toEqual" | "toStrictEqual" => false,
        "toContain" => true,
        _ => return None,
    };
    let (subject, matcher) = [
        (".textContent()", "toHaveText"),
        (".innerText()", "toHaveText"),
        (".inputValue()", "toHaveValue"),
        (".count()", "toHaveCount"),
    ]
    .into_iter()
    .find_map(|(reads, matcher)| Some((read.strip_suffix(reads)?, matcher)))
    .filter(|(subject, _)| *subject == new.subject)?;
    let matcher = match (is_part, matcher) {
        (false, matcher) => matcher,
        (true, "toHaveText") => "toContainText",
        _ => return None,
    };
    Some(Check { subject: subject.to_owned(), matcher: matcher.to_owned(), ..old.clone() })
}

fn likeness(old: &Check, new: &Check) -> u32 {
    let same = waiting(old, new);
    let old = same.as_ref().unwrap_or(old);
    let same = [old.matcher == new.matcher, old.subject == new.subject, old.expected == new.expected, old.is_not == new.is_not];
    match same {
        [true, true, true, true] => 20,
        [true, true, _, _] => 12,
        [true, false, true, true] => 10,
        [false, true, _, _] => 8,
        // Only what it is about can still tell whether it is the same check.
        [true, false, false, true] | [false, false, true, true] => 2,
        _ => 0,
    }
}

fn alike(old: &Call, new: &Call) -> u32 {
    if old.method != new.method {
        let is_special = |call: &Call| {
            let method = call.method.as_str();
            call.on.is_empty()
                || matches!(call.on.as_str(), "test" | "test.describe" | "expect" | "console")
                || PAUSES.contains(&method)
                || CHANGES_APP.contains(&method)
                || matches!(method, "catch" | "dispatchEvent")
        };
        let is_same = old.on == new.on && old.arguments == new.arguments && !is_special(old) && !is_special(new);
        return u32::from(is_same);
    }
    match (old.on == new.on, old.arguments == new.arguments) {
        (true, true) => 10,
        (true, false) => 7,
        (false, true) => 6,
        (false, false) => 2,
    }
}

/// Whether the new check lets more through, though it is of the same kind.
fn is_looser(old: &Check, new: &Check) -> bool {
    if new.expected.len() < old.expected.len() || new.expected.iter().any(|value| value.starts_with("expect.any")) {
        return true;
    }
    old.expected.iter().zip(&new.expected).any(|(old_value, new_value)| {
        let is_text = |value: &str| value.starts_with(['\'', '"', '`']);
        let part = || new_value.trim_matches(['\'', '"', '`']);
        is_text(old_value) && new_value.starts_with('/')
            || new.matcher.contains("ontain") && is_text(old_value) && is_text(new_value) && old_value.contains(part())
    })
}

/// Whether the check is met if its locator finds nothing at all.
fn passes_without(check: &Check) -> bool {
    check.is_not
        || check.matcher == "toBeHidden"
        || check.matcher == "toHaveCount" && check.expected.first().is_some_and(|n| n == "0")
}

fn is_constant(value: &str) -> bool {
    value.starts_with(['\'', '"', '`', '[', '{', '-']) && !value.contains("${")
        || value.starts_with(|first: char| first.is_ascii_digit())
        || matches!(value, "true" | "false" | "null" | "undefined")
}

/// Whether `code` says where something is, and not what it says.
fn is_locator(code: &str) -> bool {
    const READS: &[&str] = &[
        "textContent(",
        "innerText(",
        "inputValue(",
        "getAttribute(",
        "count(",
        "evaluate",
        "allTextContents(",
        "allInnerTexts(",
        "innerHTML(",
        "isVisible(",
        "isHidden(",
        "isEnabled(",
        "isDisabled(",
        "isChecked(",
        "isEditable(",
        "boundingBox(",
        "=>",
    ];
    ["getBy", "locator(", "frameLocator("].iter().any(|finds| code.contains(finds))
        && !READS.iter().any(|reads| code.contains(reads))
        && !code.starts_with("await")
}

/// How often it takes one of several without saying which one is meant.
fn picks(locator: &str) -> usize {
    [".first()", ".last()", ".nth(", ".or("].iter().map(|pick| locator.matches(pick).count()).sum()
}

/// The texts in a locator that a person at the screen would read.
fn words(locator: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut at = 0;
    while let Some(begin) = locator[at..].find(['\'', '"', '`', '/']).map(|found| found + at) {
        let quote = locator.as_bytes()[begin];
        let mut end = begin + 1;
        while end < locator.len() && locator.as_bytes()[end] != quote {
            end += if locator.as_bytes()[end] == b'\\' { 2 } else { 1 };
        }
        let end = end.min(locator.len());
        let word = locator.get(begin + 1..end).unwrap_or_default();
        let before = &locator[..begin];
        let is_code = ["getByTestId(", "getByRole(", "locator("].iter().any(|finds| before.ends_with(finds));
        if !is_code || before.ends_with("locator(") && word.contains("text") {
            words.push(word);
        }
        at = (end + 1).min(locator.len());
        while !locator.is_char_boundary(at) {
            at += 1;
        }
    }
    words
}

/// A number of milliseconds, also if it is written as a product.
fn milliseconds(value: &str) -> Option<f64> {
    value.split('*').map(|part| part.trim().replace('_', "").parse::<f64>().ok()).try_fold(1.0, |all, part| Some(all * part?))
}

fn pause(call: &Call) -> f64 {
    call.arguments.iter().find_map(|value| milliseconds(value)).unwrap_or(f64::INFINITY)
}

fn show(check: &Check) -> String {
    let not = if check.is_not { ".not" } else { "" };
    short(&format!("expect({}){not}.{}({})", check.subject, check.matcher, check.expected.join(", ")))
}

fn show_call(call: &Call) -> String {
    let on = if call.on.is_empty() { String::new() } else { format!("{}.", call.on) };
    short(&format!("{on}{}({})", call.method, call.arguments.join(", ")))
}

/// Code on one line of a readable length.
fn short(code: &str) -> String {
    const MOST: usize = 140;
    let mut line: String = code.chars().map(|letter| if letter.is_control() { ' ' } else { letter }).take(MOST).collect();
    if code.chars().nth(MOST).is_some() {
        line.push('…');
    }
    line
}
