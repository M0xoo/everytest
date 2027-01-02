//! Loads test files and what they import.

use std::{
    cell::{Cell, LazyCell, OnceCell, RefCell},
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    pin::Pin,
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use everytest_language::{Export, Imported, Module, Name, Position};
use everytest_maestro::{COMMANDS, SCRIPT, is_flow};
use everytest_playwright::{GLOBAL, OF_PROCESS, Obstacle, Translation, translate, translate_from};

use super::{
    STACK, World,
    aliases::Aliases,
    artifacts, bridge, browser, builtins, clock,
    declare::{self, Suite},
    electron::{self, Electron},
    expect::{self, Expect},
    history,
    interpret::{call_and_wait, hoist, statement},
    journal::Chance,
    launched::{self, BrowserType},
    process, promises,
    request::{self, RequestFactory},
    selector, sockets, tracing,
    value::{Fields, Flow, Host, Local, Place, Scope, Stop, Value},
    windows, workers,
};
use crate::{formats, paths};

/// The name under which a file that is no ES module, or JSON, exports all it is.
const REQUIRED: &str = "module.exports";

/// What a file exports. Its names lead to where the values are, as those can still change, and are not there yet
/// while two files import each other.
#[derive(Default)]
pub struct Exports {
    values: RefCell<Fields>,
    /// Values that are only made for those who use them.
    late: HashMap<Name, Rc<LazyCell<Value>>>,
    variables: RefCell<HashMap<Name, (Rc<Scope>, Name)>>,
    passed_on: RefCell<HashMap<Name, (Rc<Exports>, Imported)>>,
    /// The files all of whose names are passed on.
    wholes: RefCell<Vec<Rc<Exports>>>,
    /// Whether it is being looked at, which ends the search among files that pass on each other.
    is_searched: Cell<bool>,
}

impl Exports {
    fn of(values: Fields) -> Rc<Self> {
        Rc::new(Self { values: RefCell::new(values), ..Self::default() })
    }

    pub fn get(&self, what: &Imported) -> Option<Value> {
        match what {
            Imported::Name(name) => self.find(name).or_else(|| self.member(name)),
            Imported::Everything => Some(Value::object(self.all())),
            Imported::Required => self.find(&REQUIRED.into()).or_else(|| self.get(&Imported::Everything)),
        }
    }

    /// What was set on the class that `module.exports` is.
    fn member(&self, name: &Name) -> Option<Value> {
        match self.values.borrow().get(REQUIRED)? {
            Value::Class(class) => class.statics.fields.borrow().get(name).cloned(),
            _ => None,
        }
    }

    fn find(&self, name: &Name) -> Option<Value> {
        if let Some(value) = self.values.borrow().get(name) {
            return Some(value.clone());
        }
        if let Some(value) = self.late.get(name) {
            return Some(Value::clone(value));
        }
        if let Some((scope, local)) = self.variables.borrow().get(name) {
            return scope.get(local);
        }
        if let Some((exports, what)) = self.passed_on.borrow().get(name) {
            return exports.get(what);
        }
        if &**name == "default" || self.is_searched.replace(true) {
            return None;
        }
        let found = self.wholes.borrow().iter().find_map(|whole| whole.find(name));
        self.is_searched.set(false);
        found
    }

    fn names(&self) -> BTreeSet<Name> {
        let mut names: BTreeSet<Name> = self.values.borrow().keys().chain(self.late.keys()).cloned().collect();
        names.extend(self.variables.borrow().keys().cloned());
        names.extend(self.passed_on.borrow().keys().cloned());
        if !self.is_searched.replace(true) {
            let passed_on = self.wholes.borrow().iter().flat_map(|whole| whole.names()).collect::<Vec<_>>();
            names.extend(passed_on.into_iter().filter(|name| &**name != "default"));
            self.is_searched.set(false);
        }
        names.remove(REQUIRED);
        names
    }

    pub fn all(&self) -> Fields {
        self.names().into_iter().map(|name| (Arc::clone(&name), self.find(&name).unwrap_or_default())).collect()
    }
}

/// Why a file cannot run here, although it may be fine.
pub struct Gap {
    pub file: PathBuf,
    pub obstacle: Obstacle,
}

#[derive(Default)]
struct File {
    source: String,
    /// What a plugin made of it.
    code: Option<String>,
    module: Module,
    /// All there is, when it holds no code.
    json: Option<serde_json::Value>,
    /// Where each import leads.
    imports: HashMap<Name, Found>,
    declared: HashSet<Name>,
    methods: Vec<(Name, Position)>,
    obstacles: Vec<Obstacle>,
    /// Global names that lead to Node.
    borrowed: HashSet<Name>,
    /// Whether it exports with `module.exports` or `exports`.
    is_common: bool,
}

impl File {
    /// What it imports or passes on of `from`, unless that is everything.
    fn names(&self, from: &Name) -> Option<BTreeSet<Name>> {
        let imported = self.module.imports.iter().filter(|import| import.from == *from).map(|import| Some(&import.what));
        let passed_on = self.module.exports.iter().filter_map(|export| match export {
            Export::From { from: other, what, .. } if other == from => Some(Some(what)),
            Export::AllFrom(other) if other == from => Some(None),
            _ => None,
        });
        imported
            .chain(passed_on)
            .map(|what| match what {
                Some(Imported::Name(name)) => Some(Arc::clone(name)),
                Some(Imported::Everything | Imported::Required) | None => None,
            })
            .collect()
    }
}

#[derive(Clone)]
enum Found {
    Playwright,
    File(PathBuf),
    /// A file that a flow of Maestro runs as a script.
    Script(PathBuf),
    /// Something Node has to load.
    Remote,
}

enum State {
    Loading(Rc<Exports>),
    Loaded(Rc<Exports>),
}

/// The path of a file, whether it is a script, and the tsconfig for all files.
type Reading = (PathBuf, bool, Option<PathBuf>);

/// The files of a run, translated once for all its workers.
#[derive(Default)]
pub struct Translated {
    files: Mutex<HashMap<Reading, Arc<File>>>,
    /// Those that were just read because a worker is about to ask for them.
    ahead: Mutex<HashMap<PathBuf, Arc<File>>>,
}

impl Translated {
    fn read_ahead(&self, paths: &[&PathBuf], threads: usize, tsconfig: &Option<PathBuf>) {
        /// Fewer are read sooner than a thread starts.
        const EACH: usize = 16;
        let threads = threads.min(paths.len() / EACH);
        if threads < 2 {
            return;
        }
        let next = AtomicUsize::new(0);
        let work = || {
            let aliases = Aliases::with(tsconfig.clone());
            while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                if let Ok(file) = self.read(path, false, &aliases) {
                    self.ahead.lock().unwrap_or_else(PoisonError::into_inner).insert(path.to_path_buf(), file);
                }
            }
        };
        thread::scope(|scope| {
            let helpers: Vec<_> =
                (1..threads).filter_map(|_| thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work).ok()).collect();
            work();
            for helper in helpers {
                let _ = helper.join();
            }
        });
    }

    fn forget_ahead(&self) {
        self.ahead.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    fn read(&self, path: &Path, is_script: bool, aliases: &Aliases) -> Flow<Arc<File>> {
        if !is_script && let Some(file) = self.ahead.lock().unwrap_or_else(PoisonError::into_inner).remove(path) {
            return Ok(file);
        }
        let source = content(path).map_err(|error| Stop::error(format!("cannot read {}: {error}", path.display())))?;
        let key = (path.to_owned(), is_script, aliases.only());
        let files = || self.files.lock().unwrap_or_else(PoisonError::into_inner);
        // A test may have written it anew.
        // What a plugin makes of it can change without it.
        let is_claimed = formats::translated(path).is_some();
        if let Some(file) = files().get(&key).filter(|file| !is_claimed && file.source == source) {
            return Ok(Arc::clone(file));
        }
        let file = Arc::new(self::translated(path, source, is_script, aliases)?);
        files().insert(key, Arc::clone(&file));
        Ok(file)
    }
}

/// The files read so far. They stay the same for a whole run.
#[derive(Default)]
pub struct Modules {
    translated: Arc<Translated>,
    /// What `@playwright/test` exports, the same for every file.
    playwright: OnceCell<Rc<Exports>>,
    files: RefCell<HashMap<PathBuf, Arc<File>>>,
    aliases: Aliases,
    evaluated: RefCell<HashMap<PathBuf, State>>,
    suites: RefCell<HashMap<PathBuf, Rc<Suite>>>,
    /// The time and random values that test files used while they loaded.
    chances: RefCell<HashMap<PathBuf, Rc<Chance>>>,
    /// Files that run in Node.
    in_node: RefCell<HashSet<PathBuf>>,
    /// Whether the file that was read last, or what it imports, has to do with the clipboard.
    pub uses_clipboard: Cell<bool>,
    /// Whether the test file reaches anything that lives in Node.
    pub uses_node: Cell<bool>,
    /// The same for a network that is quiet, which takes all requests of a page to tell.
    pub awaits_quiet: Cell<bool>,
    /// The events that its pages have to tell from the start.
    pub needed_events: RefCell<Vec<Name>>,
}

/// Whether some code reads or fills the clipboard, or presses the keys that do.
fn is_about_clipboard(source: &str) -> bool {
    let is_chord = |(at, _): (usize, _)| {
        let key = source[at + 1..].chars().next();
        key.is_some_and(|key| "cCvVxX".contains(key)) && source[at + 2..].starts_with(['\'', '"', '`'])
    };
    source.contains("clipboard") || source.contains("Clipboard") || source.match_indices('+').any(is_chord)
}

impl File {
    /// The files it imports.
    fn files(&self) -> impl Iterator<Item = &Path> {
        self.imports.values().filter_map(|found| match found {
            Found::File(path) | Found::Script(path) => Some(path.as_path()),
            _ => None,
        })
    }

    /// Whether it was written for EveryTest, so that Node cannot run it.
    fn is_ours(&self) -> bool {
        self.imports.contains_key(OURS) || self.imports.contains_key(COMMANDS)
    }

    /// Whether it uses something that lives in Node, where the files `in_node` are.
    fn uses_node(&self, in_node: &HashSet<PathBuf>) -> bool {
        !self.borrowed.is_empty()
            || self.imports.values().any(|found| match found {
                Found::Remote => true,
                Found::File(path) => in_node.contains(path),
                Found::Playwright | Found::Script(_) => false,
            })
    }
}

/// Methods that some value has here.
static KNOWN_METHODS: std::sync::LazyLock<HashSet<&str>> = std::sync::LazyLock::new(|| {
    let known = [
        artifacts::METHODS,
        builtins::METHODS,
        process::METHODS,
        selector::METHODS,
        windows::METHODS,
        history::METHODS,
        workers::METHODS,
        browser::METHODS,
        launched::METHODS,
        electron::METHODS,
        clock::METHODS,
        sockets::METHODS,
        tracing::METHODS,
        request::METHODS,
        expect::METHODS,
        declare::METHODS,
        expect::UTILITIES,
        &["env", "defineConfig", "mergeExpects", "mergeTests"],
    ];
    known.into_iter().flatten().copied().collect()
});

/// Names that every file can use.
static KNOWN: std::sync::LazyLock<HashSet<&str>> = std::sync::LazyLock::new(|| {
    builtins::globals().into_iter().map(|(name, _)| name).chain(["process", "__dirname", "__filename"]).collect()
});

/// What Node knows besides what is known here. Any other name is not defined there either.
const OF_NODE: &[&str] = &[
    "ArrayBuffer",
    "AsyncDisposableStack",
    "Atomics",
    "BigInt",
    "BigInt64Array",
    "BigUint64Array",
    "BroadcastChannel",
    "ByteLengthQueuingStrategy",
    "CloseEvent",
    "CompressionStream",
    "CountQueuingStrategy",
    "Crypto",
    "CryptoKey",
    "CustomEvent",
    "DOMException",
    "DataView",
    "DecompressionStream",
    "DisposableStack",
    "ErrorEvent",
    "Event",
    "EventTarget",
    "FinalizationRegistry",
    "Float16Array",
    "Intl",
    "Iterator",
    "MessageChannel",
    "MessageEvent",
    "MessagePort",
    "Performance",
    "PerformanceObserver",
    "Proxy",
    "ReadableStream",
    "Reflect",
    "SharedArrayBuffer",
    "Storage",
    "SubtleCrypto",
    "SuppressedError",
    "Symbol",
    "TextDecoderStream",
    "TextEncoderStream",
    "TransformStream",
    "URLPattern",
    "WeakMap",
    "WeakRef",
    "WeakSet",
    "WebAssembly",
    "WebSocket",
    "WritableStream",
    "arguments",
    "clearImmediate",
    "crypto",
    "escape",
    "eval",
    "exports",
    "fetch",
    "global",
    "globalThis",
    "module",
    "performance",
    "queueMicrotask",
    "require",
    "setImmediate",
    "unescape",
];

const PLAYWRIGHT: [&str; 2] = ["@playwright/test", "playwright/test"];
/// The same without its test runner. Tests get apps made with Electron from there too.
const LIBRARY: [&str; 2] = ["playwright", "playwright-core"];
/// What tests import that were written for EveryTest. It has everything Playwright has.
const OURS: &str = "everytest";
const PLAYWRIGHT_EXPORTS: &[&str] = &[
    "_android",
    "_baseTest",
    "_electron",
    "_utilityTest",
    "chromium",
    "default",
    "defineConfig",
    "devices",
    "errors",
    "expect",
    "firefox",
    "mergeExpects",
    "mergeTests",
    "request",
    "selectors",
    "test",
    "webkit",
];

/// The commands of Maestro, which flows import. They are a part of this program.
const MAESTRO: &str = concat!(include_str!("maestro.ts"), include_str!("faker.ts"));
const MAESTRO_FILE: &str = "/everytest/maestro.ts";

/// Whether a file is a part of this program, which nobody wants to hear about.
pub fn is_built_in(path: &Path) -> bool {
    path == Path::new(MAESTRO_FILE)
}

fn content(path: &Path) -> std::io::Result<String> {
    if is_built_in(path) {
        return Ok(MAESTRO.to_owned());
    }
    formats::module(path).map_or_else(|| fs::read_to_string(path), Ok)
}

/// The file an import means, trying the endings that may be left out.
pub fn resolve(from: &Path, name: &str) -> Option<PathBuf> {
    complete(from.parent()?.join(name))
}

/// The file at `path`, whose ending may be left out.
pub fn find(path: &Path) -> PathBuf {
    complete(path.to_owned()).unwrap_or_else(|| path.to_owned())
}

pub fn complete(path: PathBuf) -> Option<PathBuf> {
    const ENDINGS: [&str; 9] = [".ts", ".tsx", ".mts", ".cts", ".js", ".mjs", ".cjs", ".jsx", ".json"];
    let ending = |ending: String| PathBuf::from(format!("{}{ending}", path.display()));
    // TypeScript files may be imported by the name of the JavaScript they would become.
    let sources: &[&str] = match path.extension().and_then(|extension| extension.to_str()) {
        Some("js") => &["ts", "tsx"],
        Some("jsx") => &["tsx"],
        Some("mjs") => &["mts"],
        Some("cjs") => &["cts"],
        _ => &[],
    };
    let candidates = [path.clone()].into_iter().chain(sources.iter().map(|source| path.with_extension(source)));
    let candidates = candidates.chain(ENDINGS.map(|name| ending(name.to_owned())));
    let candidates = candidates.chain(ENDINGS.map(|name| ending(format!("/index{name}"))));
    let found = candidates.into_iter().find(|candidate| candidate.is_file())?;
    // The same file must not be loaded twice under different names.
    paths::canonical(&found).ok()
}

impl Modules {
    pub fn new(translated: Arc<Translated>) -> Self {
        Self { translated, ..Self::default() }
    }

    /// Reads the files that will be asked for next, on this many threads. What is wrong with one is told when it is asked for.
    pub fn read_ahead(&self, paths: &[PathBuf], threads: usize) {
        let unread: Vec<_> = paths.iter().filter(|path| !self.files.borrow().contains_key(*path)).collect();
        self.translated.read_ahead(&unread, threads, &self.aliases.only());
    }

    /// Takes names from this tsconfig, in all files that are read from now on.
    pub fn use_tsconfig(&self, file: PathBuf) {
        self.aliases.set_only(file);
    }

    /// From now on files are read when they are asked for.
    pub fn forget_ahead(&self) {
        self.translated.forget_ahead();
    }

    /// Reads `path` and everything it imports, and answers what keeps it from running.
    pub fn read(&self, path: &Path) -> Flow<Vec<Gap>> {
        let mut read: Vec<(PathBuf, Arc<File>)> = Vec::new();
        let mut pending = vec![path.to_owned()];
        let mut scripts = HashSet::new();
        while let Some(path) = pending.pop() {
            if read.iter().any(|(known, _)| *known == path) {
                continue;
            }
            let known = self.files.borrow().get(&path).cloned();
            let file = match known {
                Some(file) => file,
                None => self.translated.read(&path, scripts.contains(&path), &self.aliases)?,
            };
            scripts.extend(file.imports.values().filter_map(|found| match found {
                Found::Script(path) => Some(path.clone()),
                _ => None,
            }));
            pending.extend(file.files().map(Path::to_owned));
            self.files.borrow_mut().insert(path.clone(), Arc::clone(&file));
            read.push((path, file));
        }
        self.awaits_quiet.set(read.iter().any(|(_, file)| file.source.contains("networkidle")));
        self.leave_to_node(&read);
        // Only what the test still reaches without Node counts.
        let mut reached: Vec<(PathBuf, Arc<File>)> = Vec::new();
        let mut pending = vec![path.to_owned()];
        while let Some(path) = pending.pop() {
            if reached.iter().any(|(known, _)| *known == path) {
                continue;
            }
            let Some(file) = self.files.borrow().get(&path).cloned() else { continue };
            pending.extend(file.files().filter(|path| !self.in_node.borrow().contains(*path)).map(Path::to_owned));
            reached.push((path, file));
        }
        let methods = reached.iter().flat_map(|(_, file)| file.methods.iter().map(|(name, _)| name));
        *self.needed_events.borrow_mut() = history::needed_by(methods);
        self.uses_clipboard.set(reached.iter().any(|(_, file)| is_about_clipboard(&file.source)));
        // What one file calls may be declared in any other, or belong to something that lives in Node.
        let has_remote = reached.iter().any(|(_, file)| file.uses_node(&self.in_node.borrow()));
        self.uses_node.set(has_remote);
        let is_known = |name: &Name| {
            KNOWN_METHODS.contains(&**name)
                || (has_remote && !browser::MISSING_METHODS.contains(&&**name))
                || reached.iter().any(|(_, file)| file.declared.contains(name))
        };
        let is_ours = self.is_ours(path);
        let gaps = reached.iter().flat_map(|(path, file)| {
            // Plugins have methods of their own, which only show when a test runs.
            let unknown = file.methods.iter().filter(|(name, _)| !is_ours && !is_known(name));
            let unknown = unknown.map(|(name, at)| Obstacle { at: *at, what: format!("{name}()") });
            file.obstacles.iter().cloned().chain(unknown).map(|obstacle| Gap { file: path.clone(), obstacle })
        });
        Ok(gaps.collect())
    }

    /// Whether a file, or one that it imports, was written for EveryTest, so that Node cannot run it.
    pub fn is_ours(&self, path: &Path) -> bool {
        if formats::translated(path).is_some() {
            return true;
        }
        let files = self.files.borrow();
        let mut reached = HashSet::from([path]);
        let mut pending = vec![path];
        while let Some(path) = pending.pop() {
            let Some((_, file)) = files.get_key_value(path) else { continue };
            if file.is_ours() {
                return true;
            }
            pending.extend(file.files().filter(|path| reached.insert(path)));
        }
        false
    }

    /// Finds the files that have nothing to do with Playwright and need Node anyway. They run there as a whole, as do
    /// the files they import, since a file must not run twice. One that knows Playwright's types gets pages from tests,
    /// which cannot be given to Node, so it only goes there if it cannot run here.
    fn leave_to_node(&self, read: &[(PathBuf, Arc<File>)]) {
        let reach = |start: &Path, stops: &dyn Fn(&File) -> bool| {
            let mut reached = HashSet::from([start.to_owned()]);
            let mut pending = vec![start.to_owned()];
            while let Some(path) = pending.pop() {
                let Some((_, file)) = read.iter().find(|(known, _)| *known == path) else { continue };
                if stops(file) {
                    return None;
                }
                pending.extend(file.files().filter(|path| reached.insert(path.to_path_buf())).map(Path::to_owned));
            }
            Some(reached)
        };
        let none = HashSet::new();
        for (path, file) in read {
            if file.obstacles.is_empty() && !file.uses_node(&none) && !self.in_node.borrow().contains(path) {
                continue;
            }
            // Whatever imports it may as well be there, as long as that is no test.
            for (importer, _) in read {
                let uses_playwright = |file: &File| {
                    file.imports.values().any(|found| matches!(found, Found::Playwright))
                        || (file.obstacles.is_empty()
                            && file
                                .module
                                .types
                                .iter()
                                .any(|from| PLAYWRIGHT.contains(&&**from) || LIBRARY.contains(&&**from) || &**from == OURS))
                };
                // What already ran here stays here.
                let ran = |path: &PathBuf| self.evaluated.borrow().contains_key(path);
                if let Some(reached) = reach(importer, &uses_playwright)
                    && reached.contains(path)
                    && (importer == path || !reached.iter().any(ran))
                {
                    self.in_node.borrow_mut().extend(reached);
                }
            }
        }
    }

    /// Runs the top level of a file that was read, unless it ran already, and answers what it exports.
    pub fn exports<'a>(&'a self, world: &'a Rc<World>, path: &'a Path) -> Pin<Box<dyn Future<Output = Flow<Rc<Exports>>> + 'a>> {
        Box::pin(async move {
            if let Some(State::Loading(exports) | State::Loaded(exports)) = self.evaluated.borrow().get(path) {
                return Ok(Rc::clone(exports));
            }
            let exports = Rc::<Exports>::default();
            self.evaluated.borrow_mut().insert(path.to_owned(), State::Loading(Rc::clone(&exports)));
            let outcome = self.evaluate(world, path, &exports).await;
            if let Err(stop) = outcome {
                self.evaluated.borrow_mut().remove(path);
                return Err(stop);
            }
            self.evaluated.borrow_mut().insert(path.to_owned(), State::Loaded(Rc::clone(&exports)));
            Ok(exports)
        })
    }

    /// The files that are not what they were when they were read.
    pub fn changed(&self) -> Vec<PathBuf> {
        let files = self.files.borrow();
        let is_changed = |(path, file): &(&PathBuf, &Arc<File>)| content(path).ok().as_ref() != Some(&file.source);
        files.iter().filter(is_changed).map(|(path, _)| path.clone()).collect()
    }

    /// The code of a file that was read, where the places in it lead.
    pub fn source(&self, path: &Path) -> String {
        self.files.borrow().get(path).map(|file| file.code.as_ref().unwrap_or(&file.source).clone()).unwrap_or_default()
    }

    /// Has a file read and run anew the next time.
    pub fn forget(&self, path: &Path) {
        self.files.borrow_mut().remove(path);
        self.evaluated.borrow_mut().remove(path);
        self.suites.borrow_mut().remove(path);
    }

    /// The tests a file declares, found by running its top level.
    pub async fn suite(&self, world: &Rc<World>, path: &Path) -> Flow<Rc<Suite>> {
        if let Some(suite) = self.suites.borrow().get(path) {
            return Ok(Rc::clone(suite));
        }
        let suite = Rc::new(Suite::default());
        *world.declaring.borrow_mut() = Some(Rc::clone(&suite));
        let chance = Rc::clone(self.chances.borrow_mut().entry(path.to_owned()).or_default());
        let held = chance.hold();
        let outcome = async {
            let exports = self.exports(world, path).await?;
            // Another flow may have run this one before, so that its top level says nothing about its tests.
            match exports.get(&Imported::Name("declare".into())).filter(|_| is_flow(path)) {
                Some(declare) => call_and_wait(world, &declare, Vec::new()).await.map(drop),
                None => Ok(()),
            }
        }
        .await;
        drop(held);
        *world.declaring.borrow_mut() = None;
        outcome?;
        self.suites.borrow_mut().insert(path.to_owned(), Rc::clone(&suite));
        Ok(suite)
    }

    async fn imported(&self, world: &Rc<World>, path: &Path, file: &File, from: &Name) -> Flow<Rc<Exports>> {
        match file.imports.get(from) {
            Some(Found::File(found)) if self.in_node.borrow().contains(found) => remote(world, path, file, from).await,
            Some(Found::Remote) => remote(world, path, file, from).await,
            Some(Found::File(path) | Found::Script(path)) => self.exports(world, path).await,
            _ => Ok(Rc::clone(self.playwright.get_or_init(|| Rc::new(playwright(world))))),
        }
    }

    async fn evaluate(&self, world: &Rc<World>, path: &Path, exports: &Exports) -> Flow<()> {
        let file = self.files.borrow().get(path).cloned();
        let Some(file) = file else { return Err(Stop::error(format!("{} was never read", path.display()))) };
        if let Some(json) = &file.json {
            let value = Value::from_json(json);
            if let Value::Object(object) = &value {
                exports.values.borrow_mut().extend(object.fields.borrow().clone());
            }
            exports.values.borrow_mut().insert("default".into(), value.clone());
            exports.values.borrow_mut().insert(REQUIRED.into(), value);
            return Ok(());
        }
        let scope = Scope::of_file(path.into(), Some(Rc::clone(&world.globals)));
        let text = |path: Option<&Path>| Value::from(path.unwrap_or(Path::new("/")).display().to_string());
        scope.declare(&"__filename".into(), text(Some(path)));
        scope.declare(&"__dirname".into(), text(path.parent()));
        let address = url::Url::from_file_path(path).map(|address| address.to_string()).unwrap_or_default();
        let about = [("url", address.into()), ("filename", text(Some(path))), ("dirname", text(path.parent()))];
        scope
            .declare(&"import.meta".into(), Value::object(about.into_iter().map(|(name, value)| (name.into(), value)).collect()));
        if is_built_in(path) {
            scope.declare(
                &"waiting".into(),
                Value::pure("waiting", |arguments| Ok(promises::waiting(&builtins::argument(arguments, 0)))),
            );
        }
        for name in &file.borrowed {
            scope.declare(name, world.bridge.global(world, name.strip_prefix(GLOBAL).unwrap_or(name)).await?);
        }
        // A file that this one imports may import this one, and gets to its functions right away.
        hoist(&file.module.body, &scope);
        for export in &file.module.exports {
            if let Export::Local { local, exported } = export {
                exports.variables.borrow_mut().insert(Arc::clone(exported), (Rc::clone(&scope), Arc::clone(local)));
            }
        }
        for import in &file.module.imports {
            let found = self.imported(world, path, &file, &import.from).await?;
            scope.import(&import.local, found, import.what.clone());
        }
        for export in &file.module.exports {
            match export {
                Export::Local { .. } => {}
                Export::From { from, what, exported } => {
                    let found = self.imported(world, path, &file, from).await?;
                    exports.passed_on.borrow_mut().insert(Arc::clone(exported), (found, what.clone()));
                }
                Export::AllFrom(from) => {
                    let found = self.imported(world, path, &file, from).await?;
                    exports.wholes.borrow_mut().push(found);
                }
            }
        }
        let module = file.is_common.then(|| {
            let all = Value::object(Fields::default());
            exports.values.borrow_mut().insert(REQUIRED.into(), all.clone());
            let module = Value::object(Fields::from_iter([("exports".into(), all.clone())]));
            scope.declare(&"module".into(), module.clone());
            scope.declare(&"exports".into(), all);
            module
        });
        for one in &file.module.body {
            statement(world, one, &scope).await?;
        }
        if let Some(module) = module {
            let all = module.field("exports");
            let mut values = exports.values.borrow_mut();
            values.insert("default".into(), all.clone());
            if let Value::Object(object) = &all {
                values.extend(object.fields.borrow().clone());
            }
            values.insert(REQUIRED.into(), all);
        }
        Ok(())
    }
}

async fn remote(world: &Rc<World>, path: &Path, file: &File, from: &Name) -> Flow<Rc<Exports>> {
    match world.bridge.load(world, path, from, file.names(from).as_ref()).await? {
        Value::Object(module) => Ok(Exports::of(module.fields.take())),
        _ => Err(Stop::error(format!("{from} exports nothing"))),
    }
}

fn translated(path: &Path, source: String, is_script: bool, aliases: &Aliases) -> Flow<File> {
    if path.extension().is_some_and(|extension| extension == "json") {
        let json =
            serde_json::from_str(&source).map_err(|error| Stop::named("SyntaxError", format!("{}: {error}", path.display())))?;
        return Ok(File { json: Some(json), source, ..File::default() });
    }
    // Styles are for the page, and nothing for the test.
    if path.extension().is_some_and(|extension| ["css", "less", "scss"].iter().any(|style| extension == *style)) {
        return Ok(File { source, ..File::default() });
    }
    let is_known = |name: &str| KNOWN.contains(name) || OF_NODE.contains(&name) || bridge::GLOBALS.contains(&name);
    let written = formats::translated(path);
    let translated = match &written {
        Some(written) => translate_from(&written.code, &written.origins),
        None if is_flow(path) => everytest_maestro::flow(&source, path, is_known),
        None if is_script => everytest_maestro::script(&source, path, is_known),
        None => translate(&source, path),
    };
    let translated = translated
        .map_err(|error| Stop::named("SyntaxError", error.message).at(|| Place { file: path.into(), position: error.at }))?;
    let Translation { module, mut obstacles, globals, mut methods, declared } = translated;
    let mut gap = |at, what: String| obstacles.push(Obstacle { at, what });
    // Known before anything runs: Node starts the test anew, and what it did to files until then would still be there.
    methods.retain(|(name, at)| {
        let of_process = name.strip_prefix(OF_PROCESS);
        if of_process.is_some_and(|method| !process::METHODS.contains(&method)) {
            gap(*at, format!("{name}()"));
        }
        of_process.is_none()
    });
    let mut borrowed = HashSet::new();
    let is_common = module.exports.is_empty() && globals.iter().any(|(name, _)| matches!(&**name, "module" | "exports"));
    for (name, at) in globals.iter().filter(|(name, _)| !KNOWN.contains(&**name)) {
        if is_common && matches!(&**name, "module" | "exports") {
            continue;
        }
        let member = name.strip_prefix(GLOBAL);
        if member.is_some_and(|member| KNOWN.contains(member) && !member.starts_with("__")) {
            continue;
        }
        if bridge::GLOBALS.contains(&member.unwrap_or(&**name)) {
            borrowed.insert(Arc::clone(name));
        } else if OF_NODE.contains(&&**name) {
            gap(*at, format!("`{name}`"));
        } else if member.is_some() {
            gap(*at, "`globalThis`".to_owned());
        }
    }
    let top = Position { line: 1, column: 1 };
    let mut imports = HashMap::new();
    let wanted = module.imports.iter().map(|import| (&import.from, Some(&import.what)));
    let handed_on = module.exports.iter().filter_map(|export| match export {
        Export::From { from, what, .. } => Some((from, Some(what))),
        Export::AllFrom(from) => Some((from, None)),
        Export::Local { .. } => None,
    });
    for (from, what) in wanted.chain(handed_on) {
        let is_for_electron = LIBRARY.contains(&&**from)
            && module
                .imports
                .iter()
                .filter(|import| import.from == *from)
                .all(|import| matches!(&import.what, Imported::Name(name) if &**name == "_electron"));
        if PLAYWRIGHT.contains(&&**from) || &**from == OURS || is_for_electron {
            if let Some(Imported::Name(name)) = what
                && !PLAYWRIGHT_EXPORTS.contains(&&**name)
            {
                gap(top, format!("`{name}` of {from}"));
            }
            imports.insert(Arc::clone(from), Found::Playwright);
        } else if &**from == COMMANDS {
            imports.insert(Arc::clone(from), Found::File(MAESTRO_FILE.into()));
        } else if let Some(found) = from.strip_prefix("format:").and_then(|name| formats::place_of(path, name)) {
            imports.insert(Arc::clone(from), Found::File(found));
        } else if let Some(script) = from.strip_prefix(SCRIPT) {
            let found = resolve(path, script);
            let found = found.ok_or_else(|| {
                Stop::error(format!("Cannot find the script {script}")).at(|| Place { file: path.into(), position: top })
            })?;
            imports.insert(Arc::clone(from), Found::Script(found));
        } else if from.starts_with('.') {
            match resolve(path, from) {
                Some(found) => drop(imports.insert(Arc::clone(from), Found::File(found))),
                // It may be asked for only if it is there.
                None if matches!(what, Some(Imported::Required)) => gap(top, format!("`require('{from}')`, which is not there")),
                None => {
                    return Err(
                        Stop::error(format!("Cannot find module '{from}'")).at(|| Place { file: path.into(), position: top })
                    );
                }
            }
        } else if let Some(found) = aliases.find(path, from) {
            imports.insert(Arc::clone(from), Found::File(found));
        } else {
            imports.insert(Arc::clone(from), Found::Remote);
        }
    }
    let code = written.map(|written| written.code.clone());
    Ok(File { source, code, module, imports, declared, methods, obstacles, borrowed, is_common, json: None })
}

/// An export that a file may import, and that only Node goes on with when it is used.
struct Untranslated(&'static str);

impl Host for Untranslated {
    fn kind(&self) -> &'static str {
        self.0
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(std::future::ready(Err(Stop::gap(format_args!("{}.{method}()", self.0)))))
    }
}

/// What `@playwright/test` exports.
fn playwright(world: &World) -> Exports {
    let config = Value::pure("defineConfig", |arguments| match arguments {
        [config] => Ok(config.clone()),
        _ => Err(Stop::gap("defineConfig() with several configs")),
    });
    let merge = Value::pure("mergeTests", declare::merge);
    let timeout =
        Value::pure("TimeoutError", |arguments| Ok(builtins::error("TimeoutError", &builtins::argument(arguments, 0).to_text())));
    let values = [
        ("default", world.test_function.clone()),
        ("test", world.test_function.clone()),
        ("expect", Expect::base()),
        ("errors", Value::object([(Name::from("TimeoutError"), timeout)].into_iter().collect())),
        ("selectors", Value::Host(Rc::clone(&world.selectors) as _)),
        ("defineConfig", config),
        ("mergeTests", merge),
        ("mergeExpects", Value::pure("mergeExpects", expect::merge)),
        ("request", Value::Host(Rc::new(RequestFactory))),
        ("chromium", Value::Host(Rc::new(BrowserType))),
        ("_electron", Value::Host(Rc::new(Electron))),
    ]
    .into_iter()
    .chain(
        ["_android", "_baseTest", "_utilityTest", "firefox", "webkit"]
            .map(|name| (name, Value::Host(Rc::new(Untranslated(name)) as _))),
    )
    .map(|(name, value)| (Name::from(name), value))
    .collect();
    let late = HashMap::from([("devices".into(), Rc::clone(&world.devices))]);
    Exports { values: RefCell::new(values), late, ..Exports::default() }
}
