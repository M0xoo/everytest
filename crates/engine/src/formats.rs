//! Test files in formats that plugins know. A plugin writes each as TypeScript before the tests are looked for, and from there on
//! they are like any other.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

use everytest_language::Position;
use everytest_protocol::{
    ErrorCode, Method, SessionId,
    connection::Target,
    format::{
        CLAIMS, COLLECT, Claimed, Collected, Declared, KIND, MODULES, Modules, Offered, Original, Preparing, RUN, SETUP,
        Surroundings, TEARDOWN, TRANSLATE, Written,
    },
    from_json,
};
use serde::{
    Serialize,
    de::{DeserializeOwned, IgnoredAny},
};
use serde_json::{Map, Value, json};
use tokio::{sync::Mutex, time::timeout};

use crate::{
    Error, Result, hash, keeper,
    plugin::{Plugin, content, is_ours, locate},
    report::Chosen,
    trust::{self, Named},
};

/// How long one answer may take.
const PATIENCE: Duration = Duration::from_secs(60);

/// What a file of the project became.
#[derive(Debug)]
pub struct Translated {
    pub plugin: String,
    pub code: String,
    /// Where each line of `code` came from.
    pub origins: Vec<Position>,
    pub tests: usize,
    /// The plugin that runs them, by its place among the formats. `code` only declares them then.
    pub run_by: Option<usize>,
    /// Whether a failure does not end its worker, which tries again itself.
    pub goes_on: bool,
    /// Whether it is only there for others.
    pub imported: bool,
    imports: Vec<PathBuf>,
}

#[derive(Default)]
struct Found {
    files: HashMap<PathBuf, Arc<Translated>>,
    /// By the path they have for those that import them.
    modules: HashMap<PathBuf, String>,
    runners: Vec<Arc<Runner>>,
}

/// What starts a plugin that runs tests itself.
pub struct Runner {
    pub name: String,
    pub program: PathBuf,
    pub directory: PathBuf,
    /// With its secrets filled in.
    pub options: Map<String, Value>,
}

/// Files are read where nobody knows of a run, and there is one run at a time.
static FOUND: RwLock<Option<Found>> = RwLock::new(None);

/// A plugin that goes on for the runs after this one.
struct Running {
    chosen: Chosen,
    /// Of its program.
    checksum: String,
    plugin: Plugin,
    session: SessionId,
    runner: Arc<Runner>,
    known: HashMap<PathBuf, Kept>,
}

struct Kept {
    /// The file itself and all that went into it, with their checksums.
    from: Vec<(PathBuf, String)>,
    translated: Arc<Translated>,
}

static RUNNING: Mutex<Vec<Running>> = Mutex::const_new(Vec::new());

/// What `path` became, if it is in the format of a plugin.
pub fn translated(path: &Path) -> Option<Arc<Translated>> {
    FOUND.read().unwrap().as_ref()?.files.get(path).cloned()
}

/// Which format runs the tests of this file itself.
pub fn run_by(path: &Path) -> Option<usize> {
    FOUND.read().unwrap().as_ref()?.files.get(path)?.run_by
}

pub fn goes_on(path: &Path) -> bool {
    translated(path).is_some_and(|translated| translated.goes_on)
}

pub fn runner(at: usize) -> Option<Arc<Runner>> {
    FOUND.read().unwrap().as_ref()?.runners.get(at).cloned()
}

/// How many formats there are.
pub fn count() -> usize {
    FOUND.read().unwrap().as_ref().map_or(0, |found| found.runners.len())
}

/// The code of something that translated files import.
pub fn module(path: &Path) -> Option<String> {
    FOUND.read().unwrap().as_ref()?.modules.get(path).cloned()
}

/// Where `format:<name>` leads to from a translated file.
pub fn place_of(file: &Path, name: &str) -> Option<PathBuf> {
    let place = module_file(&translated(file)?.plugin, name);
    module(&place).map(|_| place)
}

fn module_file(plugin: &str, name: &str) -> PathBuf {
    PathBuf::from(format!("/everytest/formats/{}/{name}.ts", &hash(plugin.as_bytes())[..12]))
}

fn checksum(file: &Path) -> Option<String> {
    fs::read(file).ok().map(|content| hash(&content))
}

/// Where test files are, and what decides whether a plugin may run.
pub struct Place<'a> {
    /// The config.
    pub by: &'a Path,
    pub root: &'a Path,
    /// Where the projects have their tests.
    pub folders: &'a [PathBuf],
    pub env: &'a HashMap<String, String>,
    pub goes_by_lock: bool,
}

/// What git does not ignore below `root`, or everything if it is in no repository.
fn listed(root: &Path) -> Vec<PathBuf> {
    let mut git = std::process::Command::new("git");
    git.arg("-C").arg(root).args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]);
    if let Ok(output) = everytest_protocol::program::output_blocking(&mut git)
        && output.status.success()
    {
        let names = String::from_utf8_lossy(&output.stdout).into_owned();
        let files = names.split('\0').filter(|name| !name.is_empty()).map(|name| root.join(name));
        return files.filter(|file| file.is_file()).collect();
    }
    let (mut found, mut pending) = (Vec::new(), vec![root.to_owned()]);
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if name == "node_modules" || name.to_string_lossy().starts_with('.') {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(entry.path()),
                Ok(kind) if kind.is_file() => found.push(entry.path()),
                _ => {}
            }
        }
    }
    found
}

/// Has the plugins that the config names pick their files and write them as tests.
pub async fn read(chosen: Vec<Chosen>, place: &Place<'_>, hide: impl Fn(&str)) -> Result<()> {
    let Place { by, root, folders, env, goes_by_lock } = *place;
    *FOUND.write().unwrap() = None;
    let mut running = RUNNING.lock().await;
    if chosen.is_empty() {
        running.clear();
        return Ok(());
    }
    let mut files = listed(root);
    files.retain(|file| folders.iter().any(|folder| file.starts_with(folder)));
    files.sort();
    let mut before = std::mem::take(&mut *running);
    let mut found = Found::default();
    for chosen in chosen {
        let name = chosen.name.clone();
        let program = locate(&name, root).ok_or_else(|| Error::Setup(format!("there is no plugin \"{name}\" for a format")))?;
        let content = content(&name, root, &program).map_err(Error::io(format!("cannot read {}", program.display())))?;
        if !is_ours(&program) {
            let named = Named { name: &name, content: &content, by };
            trust::check(&named, goes_by_lock)?;
            if !goes_by_lock {
                trust::lock(&named, None)?;
            }
        }
        let checksum = hash(&content);
        let same = before.iter().position(|old| old.chosen == chosen && old.checksum == checksum);
        let mut plugin = match same {
            Some(at) => before.swap_remove(at),
            None => start(&program, chosen, checksum, root, env, &hide).await?,
        };
        found.runners.push(Arc::clone(&plugin.runner));
        plugin.pick(&files, &mut found).await.map_err(|problem| Error::Setup(format!("{name}: {problem}")))?;
        running.push(plugin);
    }
    *FOUND.write().unwrap() = Some(found);
    Ok(())
}

/// Has files that changed written anew, for a test that goes on. One that cannot be is no longer known.
pub async fn read_again() {
    for plugin in &mut *RUNNING.lock().await {
        let is_same = |kept: &Kept| kept.from.iter().all(|(file, known)| checksum(file).as_ref() == Some(known));
        let changed = plugin.known.iter().filter(|(_, kept)| !is_same(kept));
        let changed: Vec<_> =
            changed.map(|(file, kept)| (file.clone(), kept.translated.imported, kept.translated.run_by)).collect();
        for (file, imported, run_by) in changed {
            let translated = plugin.translate(&file, imported, run_by).await;
            let mut found = FOUND.write().unwrap();
            let Some(files) = found.as_mut().map(|found| &mut found.files) else { return };
            match translated {
                Ok(translated) => drop(files.insert(file, translated)),
                Err(_) => drop(files.remove(&file)),
            }
        }
    }
}

/// Lets these formats prepare what their tests share, and answers which variables they set.
pub async fn set_up(
    formats: &BTreeMap<usize, BTreeSet<PathBuf>>,
    env: &HashMap<String, String>,
) -> Result<HashMap<String, String>> {
    let mut changed = HashMap::new();
    for (at, plugin) in RUNNING.lock().await.iter().enumerate() {
        if let Some(files) = formats.get(&at).filter(|_| plugin.can(SETUP)) {
            let env = env.iter().chain(&changed).map(|(name, value)| (name.clone(), value.clone())).collect();
            let answer = plugin.ask::<Option<Surroundings>>(SETUP, &Preparing { env, files: files.clone() }).await;
            changed.extend(answer.map_err(|problem| plugin.failed(&problem))?.unwrap_or_default().env);
        }
    }
    Ok(changed)
}

/// Lets them clean up.
pub async fn tear_down(formats: &BTreeMap<usize, BTreeSet<PathBuf>>) -> Result<()> {
    for (at, plugin) in RUNNING.lock().await.iter().enumerate() {
        if formats.contains_key(&at) && plugin.can(TEARDOWN) {
            let answer = plugin.ask::<IgnoredAny>(TEARDOWN, &json!({})).await;
            answer.map_err(|problem| plugin.failed(&problem))?;
        }
    }
    Ok(())
}

async fn start(
    program: &Path,
    chosen: Chosen,
    checksum: String,
    root: &Path,
    env: &HashMap<String, String>,
    hide: &impl Fn(&str),
) -> Result<Running> {
    let name = &chosen.name;
    let failed = |problem: String| Error::Setup(format!("the plugin {name}: {problem}"));
    let plugin = Plugin::start(program, name).await?;
    if !plugin.manifest.kinds.iter().any(|kind| kind == KIND) {
        return Err(failed(format!("its `kinds` do not have \"{KIND}\"")));
    }
    plugin.manifest.accepts(chosen.options.keys()).map_err(|error| failed(error.message))?;
    let mut options = chosen.options.clone();
    keeper::fill(&mut options, env, hide).await.map_err(failed)?;
    let runner = Runner { name: name.clone(), program: program.to_owned(), directory: root.to_owned(), options: options.clone() };
    let opened = timeout(PATIENCE, plugin.open(&Target { directory: root.to_owned(), options })).await;
    let opened = opened.map_err(|_| failed(format!("`open` was not answered in {} s", PATIENCE.as_secs())))?;
    let (session, _) = opened.map_err(|error| failed(error.message))?;
    Ok(Running { chosen, checksum, plugin, session, runner: Arc::new(runner), known: HashMap::new() })
}

impl Running {
    async fn ask<T: DeserializeOwned>(&self, action: &str, params: &impl Serialize) -> std::result::Result<T, String> {
        let answer = self.plugin.ask(Method::Call, Some(self.session), Some(action), params);
        let answer = timeout(PATIENCE, answer).await;
        let answer = answer.map_err(|_| format!("`{action}` was not answered in {} s", PATIENCE.as_secs()))?;
        answer.and_then(|answer| from_json(answer.as_deref())).map_err(|error| match error.code {
            ErrorCode::Invalid => error.message,
            _ => format!("`{action}` failed: {}", error.message),
        })
    }

    fn failed(&self, problem: &str) -> Error {
        Error::Setup(format!("{}: {problem}", self.runner.name))
    }

    fn can(&self, action: &str) -> bool {
        self.plugin.manifest.actions.iter().any(|known| known.name == action)
    }

    async fn pick(&mut self, files: &[PathBuf], found: &mut Found) -> std::result::Result<(), String> {
        let Claimed { files: claimed } = self.ask(CLAIMS, &Offered { files: files.to_vec() }).await?;
        if self.can(MODULES) {
            let modules: Modules = self.ask(MODULES, &BTreeMap::<(), ()>::new()).await?;
            let modules = modules.into_iter().map(|(name, code)| (module_file(&self.chosen.name, &name), code));
            found.modules.extend(modules);
        }
        let run_by = self.can(RUN).then(|| found.runners.len() - 1);
        for file in claimed.iter().cloned() {
            if files.binary_search(&file).is_err() {
                return Err(format!("it claims {}, which nobody offered", file.display()));
            }
            if let Some(other) = found.files.get(&file) {
                return Err(format!("{} is claimed by {} as well", file.display(), other.plugin));
            }
            let translated = self.translate(&file, false, run_by).await?;
            let mut pending = translated.imports.clone();
            found.files.insert(file, translated);
            while let Some(file) = pending.pop() {
                if !found.files.contains_key(&file) && !claimed.contains(&file) {
                    let translated = self.translate(&file, true, None).await?;
                    pending.extend(translated.imports.iter().cloned());
                    found.files.insert(file, translated);
                }
            }
        }
        Ok(())
    }

    async fn translate(
        &mut self,
        file: &Path,
        imported: bool,
        run_by: Option<usize>,
    ) -> std::result::Result<Arc<Translated>, String> {
        let is_same = |kept: &&Kept| kept.from.iter().all(|(file, known)| checksum(file).as_ref() == Some(known));
        let is_as_before = |kept: &&Kept| kept.translated.imported == imported && kept.translated.run_by == run_by;
        if let Some(kept) = self.known.get(file).filter(is_as_before).filter(is_same) {
            return Ok(Arc::clone(&kept.translated));
        }
        let source = fs::read_to_string(file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        let mut from = vec![(file.to_owned(), hash(source.as_bytes()))];
        let original = Original { file: file.to_owned(), source, imported };
        let (written, goes_on) = match run_by {
            Some(_) => {
                let collected: Collected = self.ask(COLLECT, &original).await?;
                let goes_on = collected.goes_on;
                (declared(collected), goes_on)
            }
            None => (self.ask::<Written>(TRANSLATE, &original).await?, false),
        };
        if !written.errors.is_empty() {
            let place = |line: u32, column: u32| match (line, column) {
                (0, _) => String::new(),
                (line, 0) => format!(":{line}"),
                (line, column) => format!(":{line}:{column}"),
            };
            let mistakes = written.errors.iter();
            let mistakes =
                mistakes.map(|error| format!("{}{}: {}", file.display(), place(error.line, error.column), error.message));
            return Err(mistakes.collect::<Vec<_>>().join("\n"));
        }
        if written.tests == 0 && !imported {
            return Err(format!("it claims {}, and finds no test in it", file.display()));
        }
        from.extend(written.read.iter().filter_map(|file| Some((file.clone(), checksum(file)?))));
        let translated = Arc::new(Translated {
            plugin: self.chosen.name.clone(),
            code: written.code,
            origins: written.lines.into_iter().map(|line| Position { line: line.max(1), column: 1 }).collect(),
            tests: written.tests,
            run_by,
            goes_on,
            imported,
            imports: written.imports,
        });
        self.known.insert(file.to_owned(), Kept { from, translated: Arc::clone(&translated) });
        Ok(translated)
    }
}

/// Tests that a plugin runs itself, written as tests that do nothing: titles, tags, `--grep`, projects and retries are read
/// from them as from any other.
fn declared(Collected { tests, read, errors, .. }: Collected) -> Written {
    let mut code = vec!["import { test } from 'everytest';".to_owned()];
    let mut lines = vec![1];
    let mut around: Vec<String> = Vec::new();
    let count = tests.len();
    for Declared { title, suites, tags, line, retries, timeout, is_only } in tests {
        let same = around.iter().zip(&suites).take_while(|(a, b)| a == b).count();
        let mut text = "});".repeat(around.len() - same);
        for suite in &suites[same..] {
            text += &format!("test.describe({}, () => {{", json!(suite));
        }
        around = suites;
        let mut own = Map::new();
        own.extend(retries.map(|retries| ("retries".to_owned(), json!(retries))));
        own.extend(timeout.map(|timeout| ("timeout".to_owned(), json!(timeout))));
        let declare = if is_only { "test.only" } else { "test" };
        let tags: Vec<_> = tags.iter().map(|tag| if tag.starts_with('@') { tag.clone() } else { format!("@{tag}") }).collect();
        let test = format!("{declare}({}, {{ tag: {} }}, () => {{}});", json!(title), json!(tags));
        text += &match own.is_empty() {
            true => test,
            false => format!("test.describe(() => {{ test.describe.configure({}); {test} }});", Value::Object(own)),
        };
        code.push(text);
        lines.push(line.max(1));
    }
    code.push("});".repeat(around.len()));
    lines.push(1);
    Written { code: code.join("\n"), lines, tests: count, read, errors, ..Written::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declares_tests_in_their_suites() {
        let test = |title: &str, suites: &[&str]| Declared {
            title: title.into(),
            suites: suites.iter().map(|suite| (*suite).into()).collect(),
            line: 7,
            ..Declared::default()
        };
        let mut slow = test("c", &["x"]);
        (slow.retries, slow.is_only) = (Some(2), true);
        slow.tags = vec!["slow".into()];
        let tests = vec![test("a", &["x", "y"]), test("b", &["x", "y"]), slow];
        let written = declared(Collected { tests, ..Collected::default() });
        let expected = r#"import { test } from 'everytest';
test.describe("x", () => {test.describe("y", () => {test("a", { tag: [] }, () => {});
test("b", { tag: [] }, () => {});
});test.describe(() => { test.describe.configure({"retries":2}); test.only("c", { tag: ["@slow"] }, () => {}); });
});"#;
        assert_eq!(written.code, expected);
        assert_eq!((written.tests, written.lines), (3, vec![1, 7, 7, 7, 1]));
    }
}
