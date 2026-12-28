//! Loads test files and what they import.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use everytest_language::{Export, Imported, Module, Name, Position};
use everytest_playwright::{Obstacle, Translation, translate};

use super::{
    World, browser, builtins,
    declare::{self, Suite},
    expect::{self, Expect},
    interpret::{hoist, statement},
    value::{Fields, Flow, Place, Scope, Stop, Value},
};

/// Why a file cannot run here, although it may be fine.
pub struct Gap {
    pub file: PathBuf,
    pub obstacle: Obstacle,
}

#[derive(Default)]
struct File {
    module: Module,
    /// All there is, when it holds no code.
    json: Option<serde_json::Value>,
    /// Where each import leads.
    imports: HashMap<Name, Found>,
    declared: HashSet<Name>,
    methods: Vec<(Name, Position)>,
    obstacles: Vec<Obstacle>,
}

#[derive(Clone)]
enum Found {
    Playwright,
    File(PathBuf),
}

enum State {
    Loading(Rc<RefCell<Fields>>),
    Loaded(Rc<RefCell<Fields>>),
}

/// The files read so far. They stay the same for a whole run.
#[derive(Default)]
pub struct Modules {
    files: RefCell<HashMap<PathBuf, Rc<File>>>,
    evaluated: RefCell<HashMap<PathBuf, State>>,
    suites: RefCell<HashMap<PathBuf, Rc<Suite>>>,
}

const PLAYWRIGHT: [&str; 2] = ["@playwright/test", "playwright/test"];
const PLAYWRIGHT_EXPORTS: [&str; 5] = ["defineConfig", "devices", "expect", "mergeTests", "test"];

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
            pending.extend(file.imports.values().filter_map(|found| if let Found::File(path) = found { Some(path.clone()) } else { None }));
            self.files.borrow_mut().insert(path.clone(), Rc::clone(&file));
            read.push((path, file));
        }
        // What one file calls may be declared in any other.
        let is_known = |name: &Name| {
            let known = [builtins::METHODS, browser::METHODS, expect::METHODS, declare::METHODS, &["env", "defineConfig", "mergeTests"]];
            known.iter().any(|methods| methods.contains(&&**name)) || read.iter().any(|(_, file)| file.declared.contains(name))
        };
        let gaps = read.iter().flat_map(|(path, file)| {
            let unknown = file.methods.iter().filter(|(name, _)| !is_known(name));
            let unknown = unknown.map(|(name, at)| Obstacle { at: *at, what: format!("{name}()") });
            file.obstacles.iter().cloned().chain(unknown).map(|obstacle| Gap { file: path.clone(), obstacle })
        });
        Ok(gaps.collect())
    }

    /// Runs the top level of a file that was read, unless it ran already, and answers what it exports.
    pub fn exports<'a>(&'a self, world: &'a Rc<World>, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = Flow<Rc<RefCell<Fields>>>> + 'a>> {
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

    /// The tests a file declares, found by running its top level.
    pub async fn suite(&self, world: &Rc<World>, path: &Path) -> Flow<Rc<Suite>> {
        if let Some(suite) = self.suites.borrow().get(path) {
            return Ok(Rc::clone(suite));
        }
        let suite = Rc::new(Suite::default());
        *world.declaring.borrow_mut() = Some(Rc::clone(&suite));
        let outcome = self.exports(world, path).await;
        *world.declaring.borrow_mut() = None;
        outcome?;
        self.suites.borrow_mut().insert(path.to_owned(), Rc::clone(&suite));
        Ok(suite)
    }

    async fn imported(&self, world: &Rc<World>, file: &File, from: &Name, what: &Imported) -> Flow<Value> {
        let exports = match file.imports.get(from) {
            Some(Found::File(path)) => self.exports(world, path).await?,
            _ => Rc::new(RefCell::new(playwright(world))),
        };
        let exports = exports.borrow();
        Ok(match what {
            Imported::Everything => Value::object(exports.clone()),
            Imported::Name(name) => exports.get(name).cloned().unwrap_or_default(),
        })
    }

    async fn evaluate(&self, world: &Rc<World>, path: &Path, exports: &Rc<RefCell<Fields>>) -> Flow<()> {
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
        for import in &file.module.imports {
            let value = self.imported(world, &file, &import.from, &import.what).await?;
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
                    let value = self.imported(world, &file, from, what).await?;
                    exports.borrow_mut().insert(Arc::clone(exported), value);
                }
                Export::AllFrom(from) => {
                    if let Value::Object(all) = self.imported(world, &file, from, &Imported::Everything).await? {
                        let all = all.fields.borrow().clone();
                        exports.borrow_mut().extend(all.into_iter().filter(|(name, _)| &**name != "default"));
                    }
                }
            }
        }
        Ok(())
    }
}

fn read(path: &Path) -> Flow<File> {
    let source = fs::read_to_string(path).map_err(|error| Stop::error(format!("cannot read {}: {error}", path.display())))?;
    if path.extension().is_some_and(|extension| extension == "json") {
        let json = serde_json::from_str(&source).map_err(|error| Stop::named("SyntaxError", format!("{}: {error}", path.display())))?;
        return Ok(File { json: Some(json), ..File::default() });
    }
    let translated = translate(&source, path).map_err(|error| {
        Stop::named("SyntaxError", error.message).at(|| Place { file: path.into(), position: error.at })
    })?;
    let Translation { module, mut obstacles, globals, methods, declared } = translated;
    let mut gap = |at, what: String| obstacles.push(Obstacle { at, what });
    let known: HashSet<_> = builtins::globals().into_iter().map(|(name, _)| name).chain(["process"]).collect();
    for (name, at) in globals.iter().filter(|(name, _)| !known.contains(&**name)) {
        gap(*at, format!("`{name}`"));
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
                None => return Err(Stop::error(format!("Cannot find module '{from}'")).at(|| Place { file: path.into(), position: top })),
            }
        } else {
            gap(top, format!("the package \"{from}\""));
        }
    }
    Ok(File { module, imports, declared, methods, obstacles, json: None })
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
    ]
    .into_iter()
    .map(|(name, value)| (Name::from(name), value))
    .collect()
}
