//! Names that lead to files of the project: `paths` in a tsconfig, and `imports` in a package.json.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use serde_json::{Map, Value as Json};

use super::modules::complete;

/// A name, or what comes before and after its `*`, and where it leads.
#[derive(Debug, Clone)]
struct Alias {
    before: String,
    after: Option<String>,
    targets: Vec<PathBuf>,
}

impl Alias {
    fn new(name: &str, targets: Vec<PathBuf>) -> Self {
        let (before, after) = name.split_once('*').map_or((name, None), |(before, after)| (before, Some(after.to_owned())));
        Self { before: before.to_owned(), after, targets }
    }

    fn find(&self, name: &str) -> Option<PathBuf> {
        let rest = name.strip_prefix(&self.before)?;
        let middle = match &self.after {
            Some(after) => rest.strip_suffix(after.as_str())?,
            None => rest.is_empty().then_some("")?,
        };
        self.targets.iter().find_map(|target| complete(target.to_string_lossy().replacen('*', middle, 1).into()))
    }
}

/// The aliases of one config; those of the configs it refers to come after it.
type Config = Vec<Alias>;

#[derive(Default)]
pub struct Aliases {
    /// The tsconfig for all files, where they do not have the nearest one.
    only: RefCell<Option<PathBuf>>,
    known: RefCell<HashMap<PathBuf, Rc<Vec<Config>>>>,
    files: RefCell<HashMap<PathBuf, Rc<Settings>>>,
}

impl Aliases {
    pub fn with(only: Option<PathBuf>) -> Self {
        Self { only: RefCell::new(only), ..Self::default() }
    }

    pub fn only(&self) -> Option<PathBuf> {
        self.only.borrow().clone()
    }

    pub fn set_only(&self, file: PathBuf) {
        *self.only.borrow_mut() = Some(file);
    }

    /// The file of the project that an import of `name` in `importer` means.
    pub fn find(&self, importer: &Path, name: &str) -> Option<PathBuf> {
        let names: &[&str] = if name.starts_with('#') { &["package.json"] } else { &[] };
        let nearest = |names: &[&str]| {
            let folders = importer.ancestors().skip(1);
            folders.flat_map(|folder| names.iter().map(|name| folder.join(name)).collect::<Vec<_>>()).find(|file| file.is_file())
        };
        let typescript = self.only().or_else(|| nearest(&["tsconfig.json", "jsconfig.json"]));
        let found = typescript.into_iter().chain(nearest(names)).find_map(|file| {
            let configs = self.read(&file);
            configs.iter().find_map(|config| {
                let mut fitting: Vec<_> =
                    config.iter().filter_map(|alias| Some((alias.before.len(), alias.find(name)?))).collect();
                // The most exact one counts, and the first of those.
                fitting.sort_by_key(|(length, _)| std::cmp::Reverse(*length));
                fitting.into_iter().next().map(|(_, found)| found)
            })
        })?;
        (!found.components().any(|part| part.as_os_str() == "node_modules")).then_some(found)
    }

    fn read(&self, file: &Path) -> Rc<Vec<Config>> {
        if let Some(known) = self.known.borrow().get(file) {
            return Rc::clone(known);
        }
        let configs = if file.ends_with("package.json") {
            vec![of_package(file)]
        } else {
            of_typescript(file, &mut self.files.borrow_mut())
        };
        let configs = Rc::new(configs);
        self.known.borrow_mut().insert(file.to_owned(), Rc::clone(&configs));
        configs
    }
}

fn of_package(file: &Path) -> Config {
    let folder = file.parent().unwrap_or(file);
    let Some(Json::Object(imports)) = parse(file).remove("imports") else { return Vec::new() };
    imports
        .iter()
        .map(|(name, target)| {
            let mut found = Vec::new();
            targets(target, &mut found);
            Alias::new(name, found.into_iter().filter(|path| path.starts_with('.')).map(|path| folder.join(path)).collect())
        })
        .collect()
}

/// The paths of an import, which may depend on who asks.
fn targets(value: &Json, found: &mut Vec<String>) {
    match value {
        Json::String(path) => found.push(path.clone()),
        Json::Array(all) => all.iter().for_each(|one| targets(one, found)),
        Json::Object(conditions) => conditions
            .iter()
            .filter(|(condition, _)| matches!(condition.as_str(), "node" | "import" | "default"))
            .for_each(|(_, one)| targets(one, found)),
        _ => {}
    }
}

/// What a tsconfig and those it builds on say about names.
#[derive(Debug, Default, Clone)]
struct Settings {
    base: Option<PathBuf>,
    /// With the folder they start from.
    paths: Option<(PathBuf, Map<String, Json>)>,
    /// The configs it refers to.
    references: Vec<PathBuf>,
}

/// The config `file` and all that it refers to, each of them once: many may refer to the same.
fn of_typescript(file: &Path, files: &mut HashMap<PathBuf, Rc<Settings>>) -> Vec<Config> {
    let mut known = HashSet::new();
    let mut configs = Vec::new();
    let mut pending = vec![file.to_owned()];
    while let Some(file) = pending.pop() {
        let settings = settings(&file, files, 0);
        if known.insert(file) {
            configs.push(aliases(&settings));
            // The first one comes next, with what it refers to itself.
            pending.extend(settings.references.iter().rev().cloned());
        }
    }
    configs
}

fn aliases(settings: &Settings) -> Config {
    let mut own = Vec::new();
    if let Some((folder, paths)) = &settings.paths {
        let from = settings.base.as_ref().unwrap_or(folder);
        own.extend(paths.iter().map(|(name, targets)| {
            let targets = targets.as_array().into_iter().flatten().filter_map(Json::as_str);
            Alias::new(name, targets.map(|target| from.join(target)).collect())
        }));
    }
    own.extend(settings.base.as_ref().map(|base| Alias::new("*", vec![base.join("*")])));
    own
}

fn settings(file: &Path, files: &mut HashMap<PathBuf, Rc<Settings>>, depth: usize) -> Rc<Settings> {
    // Configs may lead in circles.
    const DEEPEST: usize = 10;
    if let Some(known) = files.get(file) {
        return Rc::clone(known);
    }
    let mut settings = Settings::default();
    if depth > DEEPEST {
        return Rc::new(settings);
    }
    let folder = file.parent().unwrap_or(file);
    let config = parse(file);
    let bases: Vec<_> = match config.get("extends") {
        Some(Json::String(base)) => vec![base.as_str()],
        Some(Json::Array(bases)) => bases.iter().filter_map(Json::as_str).collect(),
        _ => Vec::new(),
    };
    for base in bases.into_iter().filter_map(|base| extended(folder, base)) {
        let inherited = self::settings(&base, files, depth + 1);
        settings.base = inherited.base.clone().or(settings.base);
        settings.paths = inherited.paths.clone().or(settings.paths);
        settings.references.extend_from_slice(&inherited.references);
    }
    let options = config.get("compilerOptions");
    if let Some(Json::String(base)) = options.and_then(|options| options.get("baseUrl")) {
        settings.base = Some(folder.join(base));
    }
    if let Some(Json::Object(paths)) = options.and_then(|options| options.get("paths")) {
        settings.paths = Some((folder.to_owned(), paths.clone()));
    }
    for reference in config.get("references").and_then(Json::as_array).into_iter().flatten() {
        let Some(path) = reference.get("path").and_then(Json::as_str) else { continue };
        let path = folder.join(path);
        let path = if path.is_dir() { path.join("tsconfig.json") } else { path };
        settings.references.extend(crate::paths::canonical(&path));
    }
    let settings = Rc::new(settings);
    files.insert(file.to_owned(), Rc::clone(&settings));
    settings
}

/// The config another one builds on: a file, or one of a package.
fn extended(folder: &Path, name: &str) -> Option<PathBuf> {
    let existing = |path: PathBuf| {
        let with_ending = PathBuf::from(format!("{}.json", path.display()));
        let inside = path.join("tsconfig.json");
        [path, with_ending, inside].into_iter().find(|path| path.is_file())
    };
    if name.starts_with('.') || Path::new(name).is_absolute() {
        return existing(folder.join(name));
    }
    folder.ancestors().find_map(|folder| existing(folder.join("node_modules").join(name)))
}

/// A config file, which may have comments and commas too many. One that cannot be read says nothing.
fn parse(file: &Path) -> Map<String, Json> {
    let text = fs::read_to_string(file).unwrap_or_default();
    serde_json::from_str(&plain(&text)).unwrap_or_default()
}

/// JSON without comments and without commas before a closing bracket.
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(character) = rest.next() {
        match (character, rest.peek()) {
            ('"', _) => {
                plain.push('"');
                while let Some(inner) = rest.next() {
                    plain.push(inner);
                    match inner {
                        '\\' => plain.extend(rest.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            ('/', Some('/')) => while rest.next_if(|character| *character != '\n').is_some() {},
            ('/', Some('*')) => {
                rest.next();
                let mut last = ' ';
                for character in rest.by_ref() {
                    if last == '*' && character == '/' {
                        break;
                    }
                    last = character;
                }
            }
            (']' | '}', _) => {
                if plain.trim_end().ends_with(',') {
                    plain.truncate(plain.trim_end().len() - 1);
                }
                plain.push(character);
            }
            _ => plain.push(character),
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, path::Path};

    use super::{Alias, of_typescript, plain};

    #[test]
    fn reads_what_editors_accept() {
        let text = "{ // see \"docs\"\n \"a\": \"// no comment\", /* b, */ \"c\": [1, 2,], }";
        let read: serde_json::Value = serde_json::from_str(&plain(text)).unwrap();
        assert_eq!(read, serde_json::json!({ "a": "// no comment", "c": [1, 2] }));
    }

    #[test]
    fn knows_whether_a_name_fits() {
        let here = crate::paths::canonical(Path::new("src/native/aliases.rs")).unwrap();
        let folder = here.parent().unwrap();
        let alias = Alias::new("@/*.source", vec![folder.join("nowhere/*"), folder.join("*.rs")]);
        assert_eq!(alias.find("@/aliases.source"), Some(here.clone()));
        assert_eq!(alias.find("@/aliases"), None);
        assert_eq!(Alias::new("self", vec![here.clone()]).find("self"), Some(here));
    }

    #[test]
    fn reads_configs_once_that_many_refer_to() {
        let folder = std::env::temp_dir().join(format!("everytest-configs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let folder = crate::paths::canonical(&folder).unwrap();
        for at in 0..12 {
            let others: Vec<_> = (0..12).map(|other| serde_json::json!({ "path": format!("{other}.json") })).collect();
            let paths = serde_json::json!({ format!("name-{at}"): ["./file.ts"] });
            let config = serde_json::json!({ "compilerOptions": { "paths": paths }, "references": others });
            std::fs::write(folder.join(format!("{at}.json")), config.to_string()).unwrap();
        }
        let configs = of_typescript(&folder.join("0.json"), &mut HashMap::new());
        std::fs::remove_dir_all(&folder).unwrap();
        let names: Vec<_> = configs.iter().flatten().map(|alias| alias.before.as_str()).collect();
        assert_eq!(names, (0..12).map(|at| format!("name-{at}")).collect::<Vec<_>>());
    }
}
