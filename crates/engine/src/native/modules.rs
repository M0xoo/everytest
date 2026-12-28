//! Loads test files and what they import.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    pin::Pin,
    rc::Rc,
    sync::Arc,
};

use everytest_language::{Export, Imported, Module, Name, Position};
use everytest_playwright::{Obstacle, Translation, translate};

use super::{
    World, bridge, browser, builtins,
    declare::{self, Suite},
    expect::{self, Expect},
    interpret::{hoist, statement},
    journal::Chance,
    request::{self, RequestFactory},
    value::{Fields, Flow, Place, Scope, Stop, Value},
};

/// What a file exports, by name.
type Exports = Rc<RefCell<Fields>>;

/// Why a file cannot run here, although it may be fine.
pub struct Gap {
    pub file: PathBuf,
    pub obstacle: Obstacle,
}

#[derive(Default)]
struct File {
    source: String,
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
}

#[derive(Clone)]
enum Found {
    Playwright,
    File(PathBuf),
    /// Something Node has to load.
    Remote,
}

enum State {
    Loading(Exports),
    Loaded(Exports),
}

/// The files read so far. They stay the same for a whole run.
#[derive(Default)]
pub struct Modules {
    files: RefCell<HashMap<PathBuf, Rc<File>>>,
    evaluated: RefCell<HashMap<PathBuf, State>>,
    suites: RefCell<HashMap<PathBuf, Rc<Suite>>>,
    /// The time and random values that test files used while they loaded.
    chances: RefCell<HashMap<PathBuf, Rc<Chance>>>,
    /// Files that run in Node.
    in_node: RefCell<HashSet<PathBuf>>,
}

impl File {
    /// The files it imports.
    fn files(&self) -> impl Iterator<Item = &Path> {
        self.imports.values().filter_map(|found| if let Found::File(path) = found { Some(path.as_path()) } else { None })
    }

    /// Whether it uses something that lives in Node, where the files `in_node` are.
    fn uses_node(&self, in_node: &HashSet<PathBuf>) -> bool {
        !self.borrowed.is_empty()
            || self.imports.values().any(|found| match found {
                Found::Remote => true,
                Found::File(path) => in_node.contains(path),
                Found::Playwright => false,
            })
    }
}

/// What Node knows besides what is known here. Any other name is not defined there either.
const OF_NODE: &[&str] = &[
    "Atomics",
    "BigInt",
    "BigInt64Array",
    "BigUint64Array",
    "BroadcastChannel",
    "CompressionStream",
    "CustomEvent",
    "DOMException",
    "DataView",
    "DecompressionStream",
    "Event",
    "EventTarget",
    "FinalizationRegistry",
    "Float16Array",
    "Intl",
    "Iterator",
    "MessageChannel",
    "MessagePort",
    "Performance",
    "PerformanceObserver",
    "Proxy",
    "ReadableStream",
    "Reflect",
    "SharedArrayBuffer",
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
    "clearImmediate",
    "crypto",
    "escape",
    "eval",
    "exports",
    "fetch",
    "global",
    "globalThis",
    "module",
    "navigator",
    "performance",
    "queueMicrotask",
    "require",
    "setImmediate",
    "structuredClone",
    "unescape",
];

const PLAYWRIGHT: [&str; 2] = ["@playwright/test", "playwright/test"];
const PLAYWRIGHT_EXPORTS: [&str; 6] = ["defineConfig", "devices", "expect", "mergeTests", "request", "test"];

/// The file an import means, trying the endings that may be left out.
fn resolve(from: &Path, name: &str) -> Option<PathBuf> {
    complete(from.parent()?.join(name))
}

/// The file at `path`, whose ending may be left out.
pub fn find(path: &Path) -> PathBuf {
    complete(path.to_owned()).unwrap_or_else(|| path.to_owned())
}

fn complete(path: PathBuf) -> Option<PathBuf> {
    let ending = |ending: &str| PathBuf::from(format!("{}{ending}", path.display()));
    // TypeScript files may be imported by the name of the JavaScript they would become.
    let source = path.extension().filter(|extension| *extension == "js").map(|_| path.with_extension("ts"));
    let candidates = [path.clone()].into_iter().chain(source);
    let candidates = candidates.chain([".ts", ".tsx", ".js", ".mjs", ".json", "/index.ts", "/index.js"].map(ending));
    let found = candidates.into_iter().find(|candidate| candidate.is_file())?;
    // The same file must not be loaded twice under different names.
    fs::canonicalize(found).ok()
}

impl Modules {
    /// Reads `path` and everything it imports, and answers what keeps it from running.
    pub fn read(&self, path: &Path) -> Flow<Vec<Gap>> {
        let mut read: Vec<(PathBuf, Rc<File>)> = Vec::new();
        let mut pending = vec![path.to_owned()];
        while let Some(path) = pending.pop() {
            if read.iter().any(|(known, _)| *known == path) {
                continue;
            }
            let known = self.files.borrow().get(&path).cloned();
            let file = match known {
                Some(file) => file,
                None => Rc::new(self::read(&path)?),
            };
            pending.extend(file.files().map(Path::to_owned));
            self.files.borrow_mut().insert(path.clone(), Rc::clone(&file));
            read.push((path, file));
        }
        self.leave_to_node(&read);
        // Only what the test still reaches without Node counts.
        let mut reached: Vec<(PathBuf, Rc<File>)> = Vec::new();
        let mut pending = vec![path.to_owned()];
        while let Some(path) = pending.pop() {
            if reached.iter().any(|(known, _)| *known == path) {
                continue;
            }
            let Some(file) = self.files.borrow().get(&path).cloned() else { continue };
            pending.extend(file.files().filter(|path| !self.in_node.borrow().contains(*path)).map(Path::to_owned));
            reached.push((path, file));
        }
        // What one file calls may be declared in any other, or belong to something that lives in Node.
        let has_remote = reached.iter().any(|(_, file)| file.uses_node(&self.in_node.borrow()));
        let is_known = |name: &Name| {
            let known = [
                builtins::METHODS,
                browser::METHODS,
                request::METHODS,
                expect::METHODS,
                declare::METHODS,
                &["env", "defineConfig", "mergeTests"],
            ];
            known.iter().any(|methods| methods.contains(&&**name))
                || (has_remote && !browser::MISSING_METHODS.contains(&&**name))
                || reached.iter().any(|(_, file)| file.declared.contains(name))
        };
        let gaps = reached.iter().flat_map(|(path, file)| {
            let unknown = file.methods.iter().filter(|(name, _)| !is_known(name));
            let unknown = unknown.map(|(name, at)| Obstacle { at: *at, what: format!("{name}()") });
            file.obstacles.iter().cloned().chain(unknown).map(|obstacle| Gap { file: path.clone(), obstacle })
        });
        Ok(gaps.collect())
    }

    /// Finds the files that have nothing to do with Playwright and need Node anyway. They run there as a whole, as do
    /// the files they import, since a file must not run twice.
    fn leave_to_node(&self, read: &[(PathBuf, Rc<File>)]) {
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
            if (file.obstacles.is_empty() && !file.uses_node(&none)) || self.in_node.borrow().contains(path) {
                continue;
            }
            // Whatever imports it may as well be there, as long as that is no test.
            for (importer, _) in read {
                let uses_playwright = |file: &File| file.imports.values().any(|found| matches!(found, Found::Playwright));
                if let Some(reached) = reach(importer, &uses_playwright)
                    && reached.contains(path)
                {
                    self.in_node.borrow_mut().extend(reached);
                }
            }
        }
    }

    /// Runs the top level of a file that was read, unless it ran already, and answers what it exports.
    pub fn exports<'a>(&'a self, world: &'a Rc<World>, path: &'a Path) -> Pin<Box<dyn Future<Output = Flow<Exports>> + 'a>> {
        Box::pin(async move {
            if let Some(State::Loading(exports) | State::Loaded(exports)) = self.evaluated.borrow().get(path) {
                return Ok(Rc::clone(exports));
            }
            let exports = Rc::new(RefCell::new(Fields::new()));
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
        let is_changed = |(path, file): &(&PathBuf, &Rc<File>)| fs::read_to_string(path).ok().as_ref() != Some(&file.source);
        files.iter().filter(is_changed).map(|(path, _)| path.clone()).collect()
    }

    /// The text of a file that was read.
    pub fn source(&self, path: &Path) -> String {
        self.files.borrow().get(path).map(|file| file.source.clone()).unwrap_or_default()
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
        let outcome = self.exports(world, path).await;
        drop(held);
        *world.declaring.borrow_mut() = None;
        outcome?;
        self.suites.borrow_mut().insert(path.to_owned(), Rc::clone(&suite));
        Ok(suite)
    }

    async fn imported(&self, world: &Rc<World>, path: &Path, file: &File, from: &Name, what: &Imported) -> Flow<Value> {
        let exports = match file.imports.get(from) {
            Some(Found::File(found)) if self.in_node.borrow().contains(found) => remote(world, path, from).await?,
            Some(Found::Remote) => remote(world, path, from).await?,
            Some(Found::File(path)) => self.exports(world, path).await?,
            _ => Rc::new(RefCell::new(playwright(world))),
        };
        let exports = exports.borrow();
        Ok(match what {
            Imported::Everything => Value::object(exports.clone()),
            Imported::Name(name) => exports.get(name).cloned().unwrap_or_default(),
        })
    }

    async fn evaluate(&self, world: &Rc<World>, path: &Path, exports: &Exports) -> Flow<()> {
        let file = self.files.borrow().get(path).cloned();
        let Some(file) = file else { return Err(Stop::error(format!("{} was never read", path.display()))) };
        if let Some(json) = &file.json {
            let value = Value::from_json(json);
            if let Value::Object(object) = &value {
                exports.borrow_mut().extend(object.fields.borrow().clone());
            }
            exports.borrow_mut().insert("default".into(), value);
            return Ok(());
        }
        let scope = Scope::of_file(path.into(), Some(Rc::clone(&world.globals)));
        let text = |path: Option<&Path>| Value::from(path.unwrap_or(Path::new("/")).display().to_string());
        scope.declare(&"__filename".into(), text(Some(path)));
        scope.declare(&"__dirname".into(), text(path.parent()));
        for name in &file.borrowed {
            scope.declare(name, world.bridge.global(world, name).await?);
        }
        for import in &file.module.imports {
            let value = self.imported(world, path, &file, &import.from, &import.what).await?;
            scope.declare(&import.local, value);
        }
        hoist(&file.module.body, &scope);
        for one in &file.module.body {
            statement(world, one, &scope).await?;
        }
        for export in &file.module.exports {
            match export {
                Export::Local { local, exported } => {
                    let value = scope.get(local).unwrap_or_default();
                    exports.borrow_mut().insert(Arc::clone(exported), value);
                }
                Export::From { from, what, exported } => {
                    let value = self.imported(world, path, &file, from, what).await?;
                    exports.borrow_mut().insert(Arc::clone(exported), value);
                }
                Export::AllFrom(from) => {
                    if let Value::Object(all) = self.imported(world, path, &file, from, &Imported::Everything).await? {
                        let all = all.fields.borrow().clone();
                        exports.borrow_mut().extend(all.into_iter().filter(|(name, _)| &**name != "default"));
                    }
                }
            }
        }
        Ok(())
    }
}

async fn remote(world: &Rc<World>, path: &Path, from: &str) -> Flow<Exports> {
    match world.bridge.load(world, path, from).await? {
        Value::Object(module) => Ok(Rc::new(RefCell::new(module.fields.take()))),
        _ => Err(Stop::error(format!("{from} exports nothing"))),
    }
}

fn read(path: &Path) -> Flow<File> {
    let source = fs::read_to_string(path).map_err(|error| Stop::error(format!("cannot read {}: {error}", path.display())))?;
    if path.extension().is_some_and(|extension| extension == "json") {
        let json =
            serde_json::from_str(&source).map_err(|error| Stop::named("SyntaxError", format!("{}: {error}", path.display())))?;
        return Ok(File { json: Some(json), source, ..File::default() });
    }
    let translated = translate(&source, path)
        .map_err(|error| Stop::named("SyntaxError", error.message).at(|| Place { file: path.into(), position: error.at }))?;
    let Translation { module, mut obstacles, globals, methods, declared } = translated;
    let mut gap = |at, what: String| obstacles.push(Obstacle { at, what });
    let known: HashSet<_> =
        builtins::globals().into_iter().map(|(name, _)| name).chain(["process", "__dirname", "__filename"]).collect();
    let mut borrowed = HashSet::new();
    for (name, at) in globals.iter().filter(|(name, _)| !known.contains(&**name)) {
        if bridge::GLOBALS.contains(&&**name) {
            borrowed.insert(Arc::clone(name));
        } else if OF_NODE.contains(&&**name) {
            gap(*at, format!("`{name}`"));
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
        if PLAYWRIGHT.contains(&&**from) {
            if let Some(Imported::Name(name)) = what
                && !PLAYWRIGHT_EXPORTS.contains(&&**name)
            {
                gap(top, format!("`{name}` of {from}"));
            }
            imports.insert(Arc::clone(from), Found::Playwright);
        } else if from.starts_with('.') {
            match resolve(path, from) {
                Some(found) => drop(imports.insert(Arc::clone(from), Found::File(found))),
                None => {
                    return Err(
                        Stop::error(format!("Cannot find module '{from}'")).at(|| Place { file: path.into(), position: top })
                    );
                }
            }
        } else {
            imports.insert(Arc::clone(from), Found::Remote);
        }
    }
    Ok(File { source, module, imports, declared, methods, obstacles, borrowed, json: None })
}

/// What `@playwright/test` exports.
fn playwright(world: &World) -> Fields {
    let config = Value::pure("defineConfig", |arguments| match arguments {
        [config] => Ok(config.clone()),
        _ => Err(Stop::gap("defineConfig() with several configs")),
    });
    let merge = Value::pure("mergeTests", declare::merge);
    [
        ("test", world.test_function.clone()),
        ("expect", Value::Host(Rc::new(Expect::default()))),
        ("devices", super::config::devices()),
        ("defineConfig", config),
        ("mergeTests", merge),
        ("request", Value::Host(Rc::new(RequestFactory))),
    ]
    .into_iter()
    .map(|(name, value)| (Name::from(name), value))
    .collect()
}
