//! Has an agent repair a failed test in a copy of the project, and proves what it did where it cannot reach.

use std::{
    env,
    fmt::{self, Write as _},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use everytest_engine::{
    Error, Result,
    plugin::{Plugin, locate, received},
};
use everytest_playwright::outline::{Kind, outline};
use everytest_protocol::{
    Method,
    agent::{KIND, STEP, Step, Tools, WORK, Work, Worked},
    connection::Target,
    from_json,
    publisher::{Proposed, State},
};
use serde::Serialize;
use serde_json::{Map, Value};
use tokio::time::{Instant, timeout, timeout_at};

use crate::{
    case::{Case, Cause, case, clean},
    copy::{Copy, git, git_names, git_text},
    propose::{Desk, Publisher},
    prove::{Answer, Asked, Proof, Runner, TIMES, Wait, is_code, is_setting, is_snapshot, prove},
};

/// Where the last repair is, from the project.
pub const PATCH: &str = ".everytest/fix/repair.patch";
/// How often a test has to pass that failed at random.
const MANY_TIMES: u32 = 20;
/// How long the plugin of an agent may take to begin, and to end.
const SOON: Duration = Duration::from_secs(30);

/// Who repairs, and how much of it there may be.
pub struct Repairer {
    /// The plugin, by its name or its path.
    pub agent: String,
    pub options: Map<String, Value>,
    /// For all tries together.
    pub limit: Duration,
    pub tries: u32,
    /// Who proposes a proven repair to people.
    pub publisher: Option<Publisher>,
}

#[derive(Debug, Serialize)]
pub struct Fix {
    pub answer: Answer,
    pub test: String,
    /// Why there is no repair, or none that is right.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    pub tries: u32,
    /// The repair, for `git apply`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proof: Option<Proof>,
    /// Where people see the repair, or why it was left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposed: Option<Proposed>,
    /// The last words of the agent. They are data, and nobody checked them.
    pub said: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// In dollars, as the agent counts them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}

/// Repairs the failed test that `wanted` names as for [`case`]. `show` gets what happens meanwhile, line by line.
pub async fn fix(directory: &Path, wanted: Option<&str>, by: &Repairer, show: &dyn Fn(&str)) -> Result<Fix> {
    let desk = match &by.publisher {
        Some(publisher) => Some(Desk::open(publisher, directory).await?),
        None => None,
    };
    let kept = desk.as_ref().map(Desk::keeps).unwrap_or_default();
    let program = locate(&by.agent, directory).ok_or_else(|| Error::Setup(format!("there is no plugin \"{}\"", by.agent)))?;
    let plugin = Plugin::start_without(&program, &by.agent, kept).await?;
    if !plugin.manifest.kinds.iter().any(|kind| kind == KIND) {
        return Err(Error::Setup(format!("the plugin {} is no agent: `{KIND}` is not among its `kinds`", by.agent)));
    }
    let refused = |error| Error::Setup(format!("the plugin {}: {error}", by.agent));
    plugin.manifest.accepts(by.options.keys()).map_err(refused)?;

    // Nobody is to take an earlier repair for that of this run.
    let _ = fs::remove_file(directory.join(PATCH));
    show("Runs the test again, to see why it fails");
    let case = case(directory, wanted, Some(Wait::Whole))?;
    let mut fix = Fix {
        answer: Answer::NeedsPerson,
        test: case.title.clone(),
        why: None,
        tries: 0,
        patch: None,
        proof: None,
        proposed: None,
        said: String::new(),
        tokens: None,
        cost: None,
    };
    if let Some(cause) = &case.cause {
        show(&cause.to_string());
        if matches!(cause, Cause::Environment { .. } | Cause::Random { failed: 0, .. }) {
            fix.why = Some("No change of a test repairs that, so no agent was asked".to_owned());
            return Ok(fix);
        }
    }

    let ground = Ground::new(directory, &case)?;
    let target = Target { directory: directory.to_owned(), options: by.options.clone() };
    let opened = timeout(SOON, plugin.open(&target)).await;
    let (session, mut events) =
        opened.map_err(|_| Error::Setup(format!("the plugin {} does not begin", by.agent)))?.map_err(refused)?;
    let end = Instant::now() + by.limit;
    let mut task = task(&case);
    while fix.tries < by.tries {
        fix.tries += 1;
        show(&format!("{} works on it", plugin.manifest.name));
        let tools = Tools { name: "everytest".to_owned(), command: vec![own_program()?, "mcp".to_owned()] };
        let work = Work { folder: ground.of_agent.root.join(&ground.inside), task, tools: vec![tools] };
        let mut answer = plugin.send(Method::Call, Some(session), Some(WORK), &work).map_err(refused)?;
        let ended = timeout_at(end, async {
            loop {
                tokio::select! {
                    biased;
                    Some((name, data)) = events.recv() => {
                        if let (STEP, Ok(step)) = (name.as_str(), from_json::<Step>(data.as_deref())) {
                            clean(step.text).lines().filter(|line| !line.trim().is_empty()).for_each(|line| show(&format!("  {line}")));
                        }
                    }
                    answer = &mut answer => return received(answer),
                }
            }
        });
        let Ok(ended) = ended.await else {
            plugin.tell(Method::Close, session);
            plugin.hang_up(SOON).await;
            fix.answer = Answer::Refused;
            fix.why = Some(format!("The agent did not end within {} minutes", by.limit.as_secs_f64() / 60.0));
            return Ok(fix);
        };
        let worked: Worked = from_json(ended.map_err(refused)?.as_deref()).map_err(refused)?;
        fix.said = clean(worked.said).trim().to_owned();
        fix.tokens = add(fix.tokens, worked.tokens, |a, b| a + b);
        fix.cost = add(fix.cost, worked.cost, |a, b| a + b);

        let changed = ground.changed()?;
        if changed.is_empty() {
            fix.answer = Answer::NeedsPerson;
            fix.why = Some("The agent changed nothing. Perhaps the test is right, and the app is not".to_owned());
            fix.proof = None;
            break;
        }
        let problem = match ground.take(&changed)? {
            Some(problem) => {
                fix.proof = None;
                problem
            }
            None => {
                show("Proves the repair, away from the agent");
                let proof = ground.prove(&case, kept)?;
                fix.answer = proof.answer;
                let problem = match proof.answer {
                    Answer::Refused => proof.to_string(),
                    _ if !proof.repaired.contains(&case.title) => {
                        "The test that failed is not among those that this repairs".to_owned()
                    }
                    _ => {
                        fix.patch = Some(ground.keep(directory)?);
                        if let (Some(desk), Answer::Proven) = (&desk, proof.answer) {
                            show("Proposes the repair");
                            let proposed = desk.propose(&ground.ours, &changed, &case, &proof, &fix.said).await;
                            fix.proposed = Some(proposed.map_err(|error| {
                                Error::Setup(format!("The repair is proven and in {PATCH}, and could not be proposed: {error}"))
                            })?);
                        }
                        fix.proof = Some(proof);
                        fix.why = None;
                        break;
                    }
                };
                fix.proof = Some(proof);
                problem
            }
        };
        fix.answer = Answer::Refused;
        show("Refused");
        task = format!(
            "Your repair was refused. Your changes are still there: correct them, by the same rules.\n\n{}\n",
            problem.trim()
        );
        fix.why = Some(problem);
    }
    plugin.tell(Method::Close, session);
    plugin.hang_up(SOON).await;
    if let Some(desk) = desk {
        desk.close().await;
    }
    Ok(fix)
}

fn add<T>(sum: Option<T>, more: Option<T>, plus: impl Fn(T, T) -> T) -> Option<T> {
    match (sum, more) {
        (Some(sum), Some(more)) => Some(plus(sum, more)),
        (sum, more) => sum.or(more),
    }
}

fn own_program() -> Result<String> {
    let program = env::current_exe().map_err(|source| Error::Io { context: "cannot find everytest".into(), source })?;
    Ok(program.display().to_string())
}

fn task(case: &Case) -> String {
    format!(
        "A test of the project in this folder fails. Find out why, and repair the test if it is the test that is wrong.\n\n\
         - Change only files of tests, not the app and no settings. What else you change is not taken.\n\
         - The test has to check no less than before. Remove, loosen or skip nothing. Add no pauses, retries or forced clicks.\n\
         - If the app is wrong, change nothing, and say in your last words what is wrong with it.\n\
         - `{}` runs the test. End what you started when you are done. Commit nothing.\n\n\
         EveryTest proves the repair afterwards. What follows is all that is known about the failure.\n\n{}",
        case.again,
        case.text()
    )
}

/// Two copies of the project: the agent works in one, and only the other is believed.
struct Ground {
    of_agent: Copy,
    ours: Copy,
    /// The commit in `ours` before the repair.
    since: String,
    /// The folder of the config, from the top.
    inside: PathBuf,
    config: Option<PathBuf>,
}

impl Ground {
    fn new(directory: &Path, case: &Case) -> Result<Self> {
        let directory =
            directory.canonicalize().map_err(|source| Error::Io { context: "cannot find the project".into(), source })?;
        let top = PathBuf::from(git_text(&directory, &["rev-parse", "--show-toplevel"])?);
        let top = top.canonicalize().unwrap_or(top);
        let ours = Copy::repository(&top)?;
        let since = git_text(&ours.root, &["rev-parse", "HEAD"])?;
        let inside = directory.strip_prefix(&top).unwrap_or(Path::new("")).to_owned();
        Ok(Self { of_agent: Copy::repository(&top)?, ours, since, inside, config: case.config.clone() })
    }

    /// The files that are not as they were, from the top. Our own repository says so, as the agent can change its own.
    fn changed(&self) -> Result<Vec<String>> {
        let ours = self.ours.root.join(".git").display().to_string();
        let theirs = self.of_agent.root.display().to_string();
        let status = ["status", "--porcelain", "-z", "--no-renames", "--untracked-files=all"];
        let arguments: Vec<_> = ["--git-dir", &ours, "--work-tree", &theirs].into_iter().chain(status).collect();
        let lines = git_names(&self.of_agent.root, &arguments)?;
        Ok(lines.iter().filter_map(|line| line.get(3..)).map(ToOwned::to_owned).collect())
    }

    /// Puts what the agent changed into our copy, or says why nothing of it is taken.
    fn take(&self, changed: &[String]) -> Result<Option<String>> {
        git(&self.ours.root, &["reset", "--quiet", "--hard", &self.since])?;
        git(&self.ours.root, &["clean", "--quiet", "--force", "-d"])?;
        let mut wrong = Vec::new();
        for name in changed {
            let file = self.of_agent.root.join(name);
            let before = git(&self.ours.root, &["show", &format!("{}:{name}", self.since)]).ok();
            let now = match file.symlink_metadata() {
                Ok(about) if about.is_file() => {
                    Some(fs::read(&file).map_err(|source| Error::Io { context: format!("cannot read {name}"), source })?)
                }
                Ok(_) => {
                    wrong.push(name);
                    continue;
                }
                Err(_) => None,
            };
            if belongs_to_tests(name, before.as_deref().or(now.as_deref()).unwrap_or_default()) {
                self.ours.put(name, now.as_deref())?;
            } else {
                wrong.push(name);
            }
        }
        if wrong.is_empty() {
            return Ok(None);
        }
        let list: String = wrong.iter().fold(String::new(), |mut list, name| {
            let _ = write!(list, "\n- {}", clean(name));
            list
        });
        Ok(Some(format!("Only files of tests may change, and these are none:{list}")))
    }

    fn prove(&self, case: &Case, hidden: &[String]) -> Result<Proof> {
        // What the agent left running has the ports of the project.
        Runner::new(None)?.make_way(&self.of_agent.root.join(&self.inside))?;
        prove(&Asked {
            directory: self.ours.root.join(&self.inside),
            config: self.config.clone(),
            since: Some(self.since.clone()),
            times: if matches!(case.cause, Some(Cause::Random { .. })) { MANY_TIMES } else { TIMES },
            only_code: false,
            wait: Wait::Whole,
            hidden: hidden.to_vec(),
        })
    }

    /// Writes the repair to a file in the project, which stays as it is otherwise.
    fn keep(&self, directory: &Path) -> Result<PathBuf> {
        git(&self.ours.root, &["add", "--all"])?;
        let patch = git(&self.ours.root, &["diff", "--cached", "--binary", "--no-ext-diff", "--no-color", &self.since])?;
        let file = directory.join(PATCH);
        let written = file.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&file, patch));
        written.map_err(|source| Error::Io { context: format!("cannot write {PATCH}"), source })?;
        Ok(PathBuf::from(PATCH))
    }
}

/// Whether a file is one of the tests: it has tests or checks, or drives a page for those that do. `text` is what it was before
/// the repair, as the agent could write anything into it.
fn belongs_to_tests(name: &str, text: &[u8]) -> bool {
    if is_setting(name) || !(is_code(name) || is_snapshot(name)) {
        return false;
    }
    if is_snapshot(name) {
        return true;
    }
    let text = String::from_utf8_lossy(text);
    let has_tests = outline(&text, Path::new(name)).is_ok_and(|units| {
        units.iter().any(|unit| unit.is_test || unit.steps.iter().any(|step| matches!(step.kind, Kind::Check(_))))
    });
    has_tests
        || ["@playwright/test", "'everytest'", "\"everytest\"", ".getBy", ".locator("].iter().any(|sign| text.contains(sign))
}

impl fmt::Display for Fix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.said.is_empty() {
            writeln!(f, "\n  The agent says, and nobody checked it:\n")?;
            self.said.lines().try_for_each(|line| writeln!(f, "    {line}"))?;
        }
        match (&self.proof, &self.why) {
            // The proof is right about the tests it is about, and would say so.
            (Some(proof), Some(why)) if proof.answer != Answer::Refused => writeln!(f, "\n  Refused: {why}")?,
            (Some(proof), _) => write!(f, "{proof}")?,
            (None, Some(why)) => writeln!(f, "\n  {}", why.replace('\n', "\n  "))?,
            (None, None) => {}
        }
        if let Some(patch) = &self.patch {
            writeln!(f, "\n  Nothing in your folder changed. This puts the repair there: git apply {}", patch.display())?;
        }
        if let Some(Proposed { state, url, why }) = &self.proposed {
            let url = url.as_deref().unwrap_or_default();
            match state {
                State::Opened => writeln!(f, "  Proposed: {url}")?,
                State::Renewed => writeln!(f, "  Proposed before, and renewed: {url}")?,
                State::Left => writeln!(f, "{}", format!("  Not proposed: {why} {url}").trim_end())?,
            }
        }
        let tokens = self.tokens.map(|tokens| format!("{tokens} tokens"));
        let used: Vec<_> = tokens.into_iter().chain(self.cost.map(|cost| format!("{cost:.2} dollars"))).collect();
        if !used.is_empty() {
            writeln!(f, "  The agent used {}", used.join(", "))?;
        }
        Ok(())
    }
}
