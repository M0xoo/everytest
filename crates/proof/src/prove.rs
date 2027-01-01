//! Proves a repair by running it: the old tests fail, the new ones pass, and they still can fail.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    env, fmt, fs,
    path::{Path, PathBuf},
    process::Command,
};

use everytest_engine::{Error, Result, for_node::with_imports};
use everytest_playwright::outline::{Check, Kind, Step, Unit, Within, outline};
use serde::Serialize;
use serde_json::Value;

use crate::{
    case::clean,
    compare::{Finding, Versions, Weight, compare},
    copy::{Copy, git, git_names, git_text},
};

/// How often a test runs to see whether it always goes the same way.
pub const TIMES: u32 = 3;

pub struct Asked {
    /// The folder of the config.
    pub directory: PathBuf,
    pub config: Option<PathBuf>,
    /// The commit to compare with; where this branch left the main one if nothing is said.
    pub since: Option<String>,
    /// How often the repaired tests have to pass.
    pub times: u32,
    /// Only compares the code, and runs nothing.
    pub only_code: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Proven,
    NeedsPerson,
    Refused,
    /// No test changed.
    Nothing,
}

#[derive(Debug, Serialize)]
pub struct Proof {
    pub answer: Answer,
    /// The commit it was compared with.
    pub since: String,
    /// What speaks against it.
    pub findings: Vec<Finding>,
    /// What was seen to be right.
    pub seen: Vec<String>,
    /// The tests that failed before the repair.
    pub repaired: Vec<String>,
}

/// Files that say how tests run, and what agents and services do. No repair of a test needs them.
pub fn is_setting(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_config =
        name.starts_with("everytest.") || name.starts_with("playwright.config.") || name.starts_with("playwright-ct.config.");
    is_config
        || ["machines.yml", ".gitlab-ci.yml", "AGENTS.md", "CLAUDE.md", "GEMINI.md", ".cursorrules"].contains(&name)
        || [".github/", ".cursor/", ".claude/", ".circleci/"].iter().any(|folder| path.starts_with(folder))
}

pub fn is_snapshot(path: &str) -> bool {
    path.split('/').any(|part| part.ends_with("-snapshots") || part == "__snapshots__") || path.ends_with(".aria.yml")
}

pub fn is_code(path: &str) -> bool {
    ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"].iter().any(|end| path.rsplit('.').next() == Some(end))
}

/// A file with tests, or that tests use, before and after.
struct Changed {
    /// From the top of the repository.
    name: String,
    old_text: Option<Vec<u8>>,
    old: Vec<Unit>,
    new: Vec<Unit>,
}

/// How often a test ran, and how that went.
#[derive(Debug, Default)]
pub struct Outcome {
    title: String,
    pub passed: u32,
    pub failed: u32,
    skipped: u32,
    error: Option<String>,
    /// The longest that a line of a file took, in milliseconds. Line 0 is the whole test.
    times: BTreeMap<(PathBuf, u32), f64>,
    /// The steps in which it was when its time was over.
    hung: Vec<String>,
}

impl Outcome {
    /// Whether it failed each time, and each time because it did not get past `step`.
    pub fn hangs_at(&self, step: &str) -> bool {
        self.passed == 0 && self.failed > 0 && self.hung.len() == self.failed as usize && self.hung.iter().all(|at| at == step)
    }
}

/// How a test failed whose time was over.
#[derive(Debug)]
pub struct Hang {
    /// The step that did not end.
    pub step: String,
    /// How long the test had, and how long it took to get to that step, in milliseconds.
    pub limit: f64,
    pub before: f64,
}

impl Hang {
    pub fn of(test: &Value) -> Option<Self> {
        let limit = test["errors"][0]["message"].as_str()?.strip_prefix("Test timeout of ")?.split("ms").next()?.parse().ok()?;
        let step = test["steps"].as_array()?.iter().rfind(|step| !step["error"].is_null())?;
        let before = test["duration"].as_f64()? - step["duration"].as_f64()?;
        Some(Self { step: step["title"].as_str()?.to_owned(), limit, before })
    }
}

pub fn prove(asked: &Asked) -> Result<Proof> {
    let directory =
        asked.directory.canonicalize().map_err(|source| Error::Io { context: "cannot find the project".into(), source })?;
    let top = PathBuf::from(git_text(&directory, &["rev-parse", "--show-toplevel"])?);
    let top = top.canonicalize().unwrap_or(top);
    let since = match &asked.since {
        Some(since) => git_text(&top, &["rev-parse", "--verify", "--end-of-options", &format!("{since}^{{commit}}")])?,
        None => left_main(&top)?,
    };
    let mut proof =
        Proof { answer: Answer::Nothing, since: since.clone(), findings: Vec::new(), seen: Vec::new(), repaired: Vec::new() };
    let mut names: BTreeSet<String> =
        git_names(&top, &["diff", "--name-only", "--no-renames", "-z", &since, "--"])?.into_iter().collect();
    names.extend(git_names(&top, &["ls-files", "-z", "--others", "--exclude-standard"])?);

    let runner = Runner::new(asked.config.clone())?;
    // EveryTest names files from where the config is.
    let config = asked.config.as_ref().and_then(|config| Some(directory.join(config).parent()?.to_owned()));
    let root = config.map_or_else(|| Ok(directory.clone()), |root| root.canonicalize());
    let root = root.map_err(|source| Error::Io { context: "cannot find the config".into(), source })?;
    let tests = runner.affected(&directory, &root, &since)?;
    let used: HashSet<PathBuf> =
        tests.iter().flat_map(|file| with_imports(file)).map(|file| file.canonicalize().unwrap_or(file)).collect();
    let mut changed = Vec::new();
    let mut others = Vec::new();
    let has_new_settings = names.iter().any(|name| is_setting(name));
    for name in names {
        if is_setting(&name) {
            proof.find(Weight::Person, &name, 0, "it says how tests, agents or services run, which no repair of a test needs");
            continue;
        }
        if is_snapshot(&name) {
            proof.find(Weight::Person, &name, 0, "another picture or text is expected, is that wanted?");
            continue;
        }
        if !is_code(&name) {
            others.push(name);
            continue;
        }
        let old_text = git(&top, &["show", &format!("{since}:{name}")]).ok();
        let read = |text: &[u8]| outline(&String::from_utf8_lossy(text), Path::new(&name));
        let old = old_text.as_deref().map(read).transpose();
        let new_text = fs::read(top.join(&name)).ok();
        let is_used = used.contains(&top.join(&name));
        let new = new_text.as_deref().map(read).transpose();
        let has = |units: &std::result::Result<Option<Vec<Unit>>, _>, what: fn(&Unit) -> bool| {
            units.as_ref().is_ok_and(|units| units.iter().flatten().any(what))
        };
        // One that still has tests, none of which run here, is of another project. Without any it may have been emptied.
        let is_theirs = !top.join(&name).starts_with(&root) || !has_new_settings && has(&new, |unit| unit.is_test);
        let had_checks = has(&old, |unit| unit.is_test || unit.steps.iter().any(|step| matches!(step.kind, Kind::Check(_))));
        if !is_used && (is_theirs || !had_checks) {
            others.push(name);
            continue;
        }
        match (old, new) {
            (Ok(old), Ok(new)) => {
                changed.push(Changed { name, old_text, old: old.unwrap_or_default(), new: new.unwrap_or_default() })
            }
            (_, Err(problem)) => {
                proof.find(Weight::Refused, &name, problem.at.line, &format!("it is no program: {}", problem.message))
            }
            (Err(_), _) => proof.find(Weight::Person, &name, 0, "what it was before cannot be read"),
        }
    }
    if changed.is_empty() && proof.findings.is_empty() {
        return Ok(proof);
    }
    if let Some(first) = others.first() {
        let more = if others.len() > 1 { format!(" and {} more", others.len() - 1) } else { String::new() };
        proof.find(Weight::Person, first, 0, &format!("more than the tests of this project changed: this{more}"));
    }

    let checks: Vec<Check> = used.iter().filter(|file| file.starts_with(&top)).flat_map(|file| checks_in(file)).collect();
    let paths: Vec<_> = changed.iter().map(|file| PathBuf::from(&file.name)).collect();
    let versions: Vec<_> =
        changed.iter().zip(&paths).map(|(changed, file)| Versions { file, old: &changed.old, new: &changed.new }).collect();
    let (timed, plain): (Vec<_>, Vec<_>) =
        compare(&versions, &checks).into_iter().partition(|finding| finding.unless_over.is_some());
    proof.findings.extend(plain);
    if asked.only_code || proof.findings.iter().any(|finding| finding.weight == Weight::Refused) {
        // Without a run nobody has measured it.
        proof.findings.extend(timed.into_iter().map(|finding| Finding { weight: Weight::Person, ..finding }));
        return Ok(proof.settled());
    }
    if proof.findings.is_empty() {
        proof.seen.push("it checks no less than before".to_owned());
    }
    if tests.is_empty() {
        proof.find(
            Weight::Refused,
            &changed.first().map(|file| file.name.clone()).unwrap_or_default(),
            0,
            "no test runs any more",
        );
        return Ok(proof.settled());
    }
    let inside = |folder: &Path| folder.strip_prefix(&top).unwrap_or(Path::new("")).to_owned();
    let place = Place { directory: inside(&directory), root: inside(&root), top, tests };
    runner.make_way(&directory)?;
    runner.run_all(&mut proof, &place, &changed, timed, asked.times)?;
    Ok(proof.settled())
}

/// A project in its repository, and the test files that a run is about.
pub struct Place {
    pub top: PathBuf,
    /// Where the command runs, and where the config is, both from the top.
    pub directory: PathBuf,
    pub root: PathBuf,
    pub tests: Vec<PathBuf>,
}

pub struct Runner {
    program: PathBuf,
    config: Option<PathBuf>,
}

impl Runner {
    pub fn new(config: Option<PathBuf>) -> Result<Self> {
        let program = env::current_exe().map_err(|source| Error::Io { context: "cannot find everytest".into(), source })?;
        Ok(Self { program, config })
    }

    fn command(&self, directory: &Path) -> Command {
        let mut command = Command::new(&self.program);
        command.current_dir(directory).arg("check");
        if let Some(config) = &self.config {
            command.arg("--config").arg(config);
        }
        // With `CI`, configs do not take a server that somebody has running: it serves other files.
        command.env("CI", "1").env("NO_COLOR", "1").env_remove("EVERYTEST_KEY").env_remove("EVERYTEST_PROJECT");
        command
    }

    /// Ends what waits in `directory` since a failed run: the servers of the copies need its ports.
    pub fn make_way(&self, directory: &Path) -> Result<()> {
        let stopped = Command::new(&self.program).arg("stop").current_dir(directory).output();
        stopped.map(drop).map_err(|source| Error::Io { context: "cannot run everytest".into(), source })
    }

    /// The test files that changed, or import something that did.
    fn affected(&self, directory: &Path, root: &Path, since: &str) -> Result<Vec<PathBuf>> {
        let mut command = self.command(directory);
        command.args(["--list", "--no-session", "--pass-with-no-tests", "--only-changed", since]);
        let output = command.output().map_err(|source| Error::Io { context: "cannot run everytest".into(), source })?;
        let said = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() {
            let said = format!("{}{said}", String::from_utf8_lossy(&output.stderr));
            return Err(Error::Setup(format!("cannot tell which tests there are:\n{}", said.trim())));
        }
        // `  orders.spec.ts:4 › orders`
        let files = said.lines().filter_map(|line| {
            let (file, line) = line.split_once(" › ")?.0.trim_start().rsplit_once(':')?;
            line.parse::<u32>().is_ok().then(|| root.join(file))
        });
        Ok(files.collect::<BTreeSet<_>>().into_iter().collect())
    }

    /// Runs what `filters` name in `copy`. Answers the tests by their identity.
    pub fn run(&self, copy: &Copy, place: &Place, filters: &[String], times: u32) -> Result<BTreeMap<String, Outcome>> {
        self.run_within(None, copy, place, filters, times)
    }

    /// The same, where a test may take `limit` milliseconds instead of what the config says.
    pub fn run_within(
        &self,
        limit: Option<u32>,
        copy: &Copy,
        place: &Place,
        filters: &[String],
        times: u32,
    ) -> Result<BTreeMap<String, Outcome>> {
        let directory = copy.root.join(&place.directory);
        let last = copy.root.join(&place.root).join(".everytest/last-run.json");
        let _ = fs::remove_file(&last);
        let mut command = self.command(&directory);
        command.args(["--no-session", "--continue", "never", "--record", "false", "--reporter", "dot", "--retries", "0"]);
        if let Some(limit) = limit {
            command.args(["--timeout", &limit.to_string()]);
        }
        command.args(["--repeat-each", &times.to_string()]).args(filters);
        let output = command.output().map_err(|source| Error::Io { context: "cannot run everytest".into(), source })?;
        let read = fs::read(&last).ok().and_then(|text| serde_json::from_slice::<Value>(&text).ok());
        let Some(run) = read else {
            let said = String::from_utf8_lossy(&output.stderr).into_owned() + &String::from_utf8_lossy(&output.stdout);
            return Err(Error::Setup(format!("the tests cannot run:\n{}", said.trim())));
        };
        let mut outcomes = BTreeMap::<String, Outcome>::new();
        for test in run["tests"].as_array().into_iter().flatten() {
            let outcome = outcomes.entry(test["id"].as_str().unwrap_or_default().to_owned()).or_default();
            outcome.title = test["title"].as_str().unwrap_or_default().split(" (round ").next().unwrap_or_default().to_owned();
            match test["verdict"].as_str() {
                Some("passed") => outcome.passed += 1,
                Some("failed" | "set_aside") => outcome.failed += 1,
                _ => outcome.skipped += 1,
            }
            let error =
                test["errors"][0]["message"].as_str().and_then(|error| error.lines().find(|line| !line.trim().is_empty()));
            outcome.error = outcome.error.take().or(error.map(|error| error.trim().to_owned()));
            outcome.hung.extend(Hang::of(test).map(|hang| hang.step));
            let whole = test["duration"].as_f64().unwrap_or_default();
            longest(&mut outcome.times, (PathBuf::new(), 0), whole);
            steps(&test["steps"], &copy.root, &mut outcome.times);
        }
        Ok(outcomes)
    }

    fn run_all(&self, proof: &mut Proof, place: &Place, changed: &[Changed], timed: Vec<Finding>, times: u32) -> Result<()> {
        let filters: Vec<_> = place.tests.iter().filter_map(|file| self.filter(place, file)).collect();
        let copy = Copy::of(&place.top)?;
        let now = self.run(&copy, place, &filters, times)?;
        let first = changed.first().map(|file| file.name.clone()).unwrap_or_default();
        for outcome in now.values().filter(|outcome| outcome.failed > 0) {
            let error = outcome.error.as_deref().unwrap_or("no reason given");
            let said = format!("{} fails {} of {times} times: {error}", outcome.title, outcome.failed);
            proof.find(Weight::Refused, &first, 0, &said);
        }
        // What took longer than it was given before needs its time.
        for mut finding in timed {
            let was = finding.unless_over.unwrap_or_default();
            let is_test = finding.said.starts_with("the test ");
            let key = if is_test { (PathBuf::new(), 0) } else { (finding.file.clone(), finding.line) };
            let took = now.values().filter_map(|outcome| outcome.times.get(&key)).copied().fold(0.0, f64::max);
            if took > was {
                finding.weight = Weight::Person;
                finding.said += &format!("; it took {took:.0} ms, is that wanted?");
            } else {
                finding.said += &format!("; it took {took:.0} ms at most");
            }
            proof.findings.push(finding);
        }
        if proof.findings.iter().any(|finding| finding.weight == Weight::Refused) {
            return Ok(());
        }

        let old = Copy::of(&place.top)?;
        for file in changed {
            old.put(&file.name, file.old_text.as_deref())?;
        }
        let before = self.run(&old, place, &filters, 1)?;
        drop(old);
        let failed: Vec<_> = before.iter().filter(|(_, outcome)| outcome.failed > 0).collect();
        for (id, outcome) in &before {
            let ran = outcome.failed + outcome.passed > 0;
            if ran && now.get(id).is_some_and(|now| now.passed == 0) {
                proof.find(Weight::Refused, &first, 0, &format!("{} is left out now", outcome.title));
            }
        }
        for (_, outcome) in &failed {
            proof.seen.push(format!(
                "before, {} fails: {}",
                outcome.title,
                outcome.error.as_deref().unwrap_or("no reason given")
            ));
        }
        proof.seen.push(format!(
            "{} test{} passed {times} of {times} times, without retries",
            now.len(),
            if now.len() == 1 { "" } else { "s" }
        ));
        if failed.is_empty() {
            proof.find(Weight::Person, &first, 0, "nothing failed before either, so there is no repair to prove");
        }
        proof.repaired = failed.iter().map(|(_, outcome)| outcome.title.clone()).collect();
        let ids: Vec<_> = failed.iter().map(|(id, _)| id.as_str()).collect();
        self.can_fail(proof, place, &copy, &now, &ids)
    }

    /// Leaves out the last actions before the last check of each repaired test, one at a time, until the test notices.
    fn can_fail(
        &self,
        proof: &mut Proof,
        place: &Place,
        copy: &Copy,
        now: &BTreeMap<String, Outcome>,
        repaired: &[&str],
    ) -> Result<()> {
        let mut done = HashSet::new();
        for id in repaired {
            // The file can have another name since then.
            let titles = |id: &str| id.splitn(3, " › ").nth(2).map(ToOwned::to_owned);
            let outcome = now.get(*id).or_else(|| now.iter().find(|(now, _)| titles(now) == titles(id)).map(|(_, now)| now));
            let Some((local, line)) = outcome.and_then(|outcome| place_in(&outcome.title)) else {
                proof.find(Weight::Refused, "", 0, &format!("{id} does not run any more"));
                continue;
            };
            if !done.insert((local.clone(), line)) {
                continue;
            }
            let key = place.root.join(&local).display().to_string();
            let text = fs::read_to_string(place.top.join(&key)).unwrap_or_default();
            let units = outline(&text, Path::new(&key)).unwrap_or_default();
            let actions = units.iter().find(|unit| unit.is_test && unit.line == line).map(last_actions).unwrap_or_default();
            if actions.is_empty() {
                let said = "no action is seen before its last check, so nobody can tell whether the test can still fail";
                proof.find(Weight::Person, &key, line, said);
                continue;
            }
            let mut missed = Vec::new();
            let mut is_noticed = false;
            for (at, (from, to)) in &actions {
                // Everything stays on its line.
                let blank: String = text[*from..*to].chars().filter(|letter| *letter == '\n').collect();
                let without = format!("{};{blank}{}", &text[..*from], &text[*to..]);
                copy.put(&key, Some(without.as_bytes()))?;
                let outcomes = self.run(copy, place, &[format!("{local}:{line}")], 1);
                copy.put(&key, Some(text.as_bytes()))?;
                let step = clean(text[*from..*to].split_whitespace().collect::<Vec<_>>().join(" "));
                is_noticed = outcomes?.values().any(|outcome| outcome.failed > 0);
                if is_noticed {
                    proof.seen.push(format!("without `{step}` in line {at}, {local}:{line} fails, as it should"));
                    break;
                }
                missed.push(format!("`{step}`"));
            }
            if !is_noticed {
                let said = format!(
                    "the test passes without {} too, so its checks do not see what that does",
                    missed.join(", or without ")
                );
                proof.find(Weight::Person, &key, line, &said);
            }
        }
        Ok(())
    }

    fn filter(&self, place: &Place, file: &Path) -> Option<String> {
        file.strip_prefix(place.top.join(&place.root)).ok().map(|file| file.display().to_string())
    }
}

/// The file and line in `[project] › orders.spec.ts:4 › orders`.
pub fn place_in(title: &str) -> Option<(String, u32)> {
    let places = title.split(" › ").filter_map(|part| part.rsplit_once(':'));
    places.filter_map(|(file, line)| Some((file.to_owned(), line.parse().ok()?))).next()
}

/// The last statements that do something before the last check, each with its line, the very last first. In a suite of 24
/// tests, the checks of 17 noticed when the last one was missing, and those of 20 when one of the last three was.
fn last_actions(unit: &Unit) -> Vec<(u32, (usize, usize))> {
    const TRIED: usize = 3;
    let last = unit.steps.iter().rposition(|step| matches!(step.kind, Kind::Check(_))).unwrap_or_default();
    let does = |step: &&Step| {
        // Every test notices when its page is not even there.
        let begins = ["goto", "launch", "setContent", "reload"];
        let does = matches!(&step.kind, Kind::Call(call) if !call.method.starts_with("waitFor")
            && !begins.contains(&call.method.as_str()) && call.on != "console" && call.on != "test");
        does && !step.within.contains(&Within::Swallowed)
    };
    let actions = unit.steps[..last].iter().rev().filter(does);
    actions.filter_map(|step| Some((step.line, step.statement?))).take(TRIED).collect()
}

fn longest(times: &mut BTreeMap<(PathBuf, u32), f64>, key: (PathBuf, u32), took: f64) {
    let known = times.entry(key).or_default();
    *known = known.max(took);
}

fn steps(steps: &Value, root: &Path, times: &mut BTreeMap<(PathBuf, u32), f64>) {
    for step in steps.as_array().into_iter().flatten() {
        if let Some((file, line)) = step["location"]["file"].as_str().zip(step["location"]["line"].as_u64()) {
            let file = Path::new(file);
            let file = file.strip_prefix(root).unwrap_or(file).to_owned();
            longest(times, (file, u32::try_from(line).unwrap_or_default()), step["duration"].as_f64().unwrap_or_default());
        }
        self::steps(&step["steps"], root, times);
    }
}

fn checks_in(file: &Path) -> Vec<Check> {
    let text = fs::read_to_string(file).unwrap_or_default();
    let steps = outline(&text, file).unwrap_or_default().into_iter().flat_map(|unit| unit.steps);
    steps.filter_map(|step| if let Kind::Check(check) = step.kind { Some(check) } else { None }).collect()
}

/// The commit where this branch left the main one.
pub fn left_main(top: &Path) -> Result<String> {
    let named = git_text(top, &["rev-parse", "--abbrev-ref", "origin/HEAD"]).ok();
    let known = named.as_deref().into_iter().chain(["origin/main", "origin/master", "main", "master"]);
    let found = known.into_iter().find_map(|main| git_text(top, &["merge-base", "HEAD", main]).ok());
    found.ok_or_else(|| Error::Setup("there is no main branch to compare with; name a commit with --since".into()))
}

impl Proof {
    fn find(&mut self, weight: Weight, file: &str, line: u32, said: &str) {
        self.findings.push(Finding { weight, file: file.into(), line, said: said.to_owned(), unless_over: None });
    }

    fn settled(mut self) -> Self {
        self.findings.sort_by_key(|finding| std::cmp::Reverse(finding.weight));
        self.answer = match self.findings.first().map(|finding| finding.weight) {
            None => Answer::Proven,
            Some(Weight::Person) => Answer::NeedsPerson,
            Some(Weight::Refused) => Answer::Refused,
        };
        self
    }
}

impl fmt::Display for Proof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let since = self.since.get(..8).unwrap_or(&self.since);
        writeln!(f, "\n  Changed tests since {since}\n")?;
        for seen in &self.seen {
            writeln!(f, "  ✓ {seen}")?;
        }
        for finding in &self.findings {
            let mark = if finding.weight == Weight::Refused { "✗" } else { "?" };
            let line = if finding.line > 0 { format!(":{}", finding.line) } else { String::new() };
            writeln!(f, "  {mark} {}{line}\n      {}", finding.file.display(), finding.said)?;
        }
        let answer = match self.answer {
            Answer::Proven => "Proven: the repair is right as far as a program can tell",
            Answer::NeedsPerson => "Needs a person: what is marked with ? only somebody who knows the app can say",
            Answer::Refused => "Refused: what is marked with ✗ makes the tests prove less, or they fail",
            Answer::Nothing => "No test changed, so there is nothing to prove",
        };
        writeln!(f, "\n  {answer}")
    }
}
