//! Test files in formats that plugins know. A plugin writes each as TypeScript before the tests are looked for, and from there on
//! they are like any other.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

use everytest_language::Position;
use everytest_protocol::{
    ErrorCode, Method, SessionId,
    connection::Target,
    format::{CLAIMS, Claimed, KIND, MODULES, Modules, Offered, Original, TRANSLATE, Written},
    from_json,
};
use serde::{Serialize, de::DeserializeOwned};
use tokio::{sync::Mutex, time::timeout};

use crate::{
    Error, Result, hash,
    plugin::{Plugin, content, is_ours, locate},
    report::Chosen,
    secrets,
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
    /// Whether it is only there for others.
    pub imported: bool,
    imports: Vec<PathBuf>,
}

#[derive(Default)]
struct Found {
    files: HashMap<PathBuf, Arc<Translated>>,
    /// By the path they have for those that import them.
    modules: HashMap<PathBuf, String>,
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
    if let Ok(output) = git.stderr(std::process::Stdio::null()).output()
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
        plugin.pick(&files, &mut found).await.map_err(|problem| Error::Setup(format!("{name}: {problem}")))?;
        running.push(plugin);
    }
    *FOUND.write().unwrap() = Some(found);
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
    secrets::fill(&mut options, env, hide).await.map_err(failed)?;
    let opened = timeout(PATIENCE, plugin.open(&Target { directory: root.to_owned(), options })).await;
    let opened = opened.map_err(|_| failed(format!("`open` was not answered in {} s", PATIENCE.as_secs())))?;
    let (session, _) = opened.map_err(|error| failed(error.message))?;
    Ok(Running { chosen, checksum, plugin, session, known: HashMap::new() })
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

    async fn pick(&mut self, files: &[PathBuf], found: &mut Found) -> std::result::Result<(), String> {
        let Claimed { files: claimed } = self.ask(CLAIMS, &Offered { files: files.to_vec() }).await?;
        if self.plugin.manifest.actions.iter().any(|action| action.name == MODULES) {
            let modules: Modules = self.ask(MODULES, &BTreeMap::<(), ()>::new()).await?;
            let modules = modules.into_iter().map(|(name, code)| (module_file(&self.chosen.name, &name), code));
            found.modules.extend(modules);
        }
        for file in claimed.iter().cloned() {
            if files.binary_search(&file).is_err() {
                return Err(format!("it claims {}, which nobody offered", file.display()));
            }
            if let Some(other) = found.files.get(&file) {
                return Err(format!("{} is claimed by {} as well", file.display(), other.plugin));
            }
            let translated = self.translate(&file, false).await?;
            let mut pending = translated.imports.clone();
            found.files.insert(file, translated);
            while let Some(file) = pending.pop() {
                if !found.files.contains_key(&file) && !claimed.contains(&file) {
                    let translated = self.translate(&file, true).await?;
                    pending.extend(translated.imports.iter().cloned());
                    found.files.insert(file, translated);
                }
            }
        }
        Ok(())
    }

    async fn translate(&mut self, file: &Path, imported: bool) -> std::result::Result<Arc<Translated>, String> {
        let is_same = |kept: &&Kept| kept.from.iter().all(|(file, known)| checksum(file).as_ref() == Some(known));
        if let Some(kept) = self.known.get(file).filter(|kept| kept.translated.imported == imported).filter(is_same) {
            return Ok(Arc::clone(&kept.translated));
        }
        let source = fs::read_to_string(file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        let mut from = vec![(file.to_owned(), hash(source.as_bytes()))];
        let written: Written = self.ask(TRANSLATE, &Original { file: file.to_owned(), source, imported }).await?;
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
            imported,
            imports: written.imports,
        });
        self.known.insert(file.to_owned(), Kept { from, translated: Arc::clone(&translated) });
        Ok(translated)
    }
}
