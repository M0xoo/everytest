//! Every file that some entries need, each read once.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};

use oxc_resolver::{ResolveError, ResolveOptions, Resolver, TsconfigDiscovery};

use crate::module::{Asked, Module, read};

pub struct Graph {
    modules: HashMap<PathBuf, Module>,
}

/// How the older and the newer kind of module find others.
struct Finders {
    required: Resolver,
    imported: Resolver,
}

impl Finders {
    fn new() -> Self {
        let names = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        let options = |kind: &str| ResolveOptions {
            tsconfig: Some(TsconfigDiscovery::Auto),
            alias_fields: vec![names(&["browser"])],
            condition_names: names(&["browser", "module", "development", "webpack", kind]),
            extensions: names(&[".js", ".json", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".mts", ".cts"]),
            extension_alias: vec![
                (".js".to_owned(), names(&[".js", ".ts", ".tsx", ".jsx"])),
                (".mjs".to_owned(), names(&[".mjs", ".mts"])),
                (".cjs".to_owned(), names(&[".cjs", ".cts"])),
            ],
            main_fields: names(&["browser", "module", "main"]),
            ..ResolveOptions::default()
        };
        let required = Resolver::new(options("require"));
        let imported = required.clone_with_options(options("import"));
        Self { required, imported }
    }

    fn find(&self, path: &Path, Asked { name, is_import }: &Asked) -> Result<PathBuf, ResolveError> {
        // Those of Node have a stand-in of their own, unless the project has one.
        let name = name.strip_prefix("node:").unwrap_or(name);
        let resolver = if *is_import { &self.imported } else { &self.required };
        resolver.resolve_file(path, name).map(|found| found.path().to_owned())
    }
}

impl Graph {
    pub fn of(entries: &[PathBuf]) -> Self {
        struct Work {
            waiting: Vec<PathBuf>,
            known: HashSet<PathBuf>,
            /// How many files are being read, which may ask for more.
            busy: usize,
            modules: HashMap<PathBuf, Module>,
        }
        let finders = Finders::new();
        let work = Mutex::new(Work {
            waiting: entries.to_vec(),
            known: entries.iter().cloned().collect(),
            busy: 0,
            modules: HashMap::new(),
        });
        let next = || {
            loop {
                let mut now = work.lock().ok()?;
                if let Some(path) = now.waiting.pop() {
                    now.busy += 1;
                    return Some(path);
                }
                if now.busy == 0 {
                    return None;
                }
                drop(now);
                thread::yield_now();
            }
        };
        thread::scope(|scope| {
            for _ in 0..thread::available_parallelism().map_or(1, usize::from) {
                scope.spawn(|| {
                    while let Some(path) = next() {
                        let (mut module, asked) = read(&path);
                        for one in asked {
                            match finders.find(&path, &one) {
                                Ok(found) => module.imports.push((one.name, Some(found))),
                                Err(ResolveError::Ignored(_)) => module.empty.push(one.name),
                                Err(_) => module.imports.push((one.name, None)),
                            }
                        }
                        let Ok(mut now) = work.lock() else { return };
                        for found in module.imports.iter().filter_map(|(_, found)| found.as_ref()) {
                            if now.known.insert(found.clone()) {
                                now.waiting.push(found.clone());
                            }
                        }
                        now.busy -= 1;
                        now.modules.insert(path, module);
                    }
                });
            }
        });
        Self { modules: work.into_inner().map(|work| work.modules).unwrap_or_default() }
    }

    pub fn module(&self, path: &Path) -> Option<&Module> {
        self.modules.get(path)
    }

    /// `entry` and what it needs, always in the same order.
    pub fn reachable<'g>(&'g self, entry: &'g Path) -> Vec<&'g Path> {
        let mut order = vec![entry];
        let mut known = HashSet::from([entry]);
        let mut at = 0;
        while let Some(path) = order.get(at) {
            let imports = self.modules.get(*path).into_iter().flat_map(|module| &module.imports);
            let new: Vec<_> = imports.filter_map(|(_, found)| found.as_deref()).filter(|found| known.insert(found)).collect();
            order.extend(new);
            at += 1;
        }
        order
    }
}
