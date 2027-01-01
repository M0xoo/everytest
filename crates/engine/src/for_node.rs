//! Makes files of a project readable for Node, which the runtime asks for when it meets one.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};

use sha1::{Digest, Sha1};

use crate::{Error, Result, native::resolve};

/// Writes `file` and what it imports to `output`, each under a name made of what it holds.
pub fn write(file: &Path, output: &Path) -> Result<()> {
    fs::create_dir_all(output).map_err(Error::io(format!("cannot create {}", output.display())))?;
    let mut known = HashSet::from([file.to_owned()]);
    let mut files = vec![file.to_owned()];
    while !files.is_empty() {
        let waiting = Mutex::new(std::mem::take(&mut files));
        let found = Mutex::new(Vec::new());
        let next = || waiting.lock().ok()?.pop();
        thread::scope(|scope| {
            for _ in 0..thread::available_parallelism().map_or(1, usize::from) {
                scope.spawn(|| {
                    while let Some(file) = next() {
                        let imported = write_one(&file, output).unwrap_or_default();
                        if let Ok(mut found) = found.lock() {
                            found.extend(imported);
                        }
                    }
                });
            }
        });
        files.extend(found.into_inner().unwrap_or_default().into_iter().filter(|file| known.insert(file.clone())));
    }
    Ok(())
}

/// `file` with everything of the project that it imports, however far away.
pub fn with_imports(file: &Path) -> HashSet<PathBuf> {
    let mut known = HashSet::from([file.to_owned()]);
    let mut files = vec![file.to_owned()];
    while let Some(file) = files.pop() {
        let source = fs::read_to_string(&file).unwrap_or_default();
        let Some(written) = everytest_playwright::for_node(&source, &file) else { continue };
        let is_theirs = |found: &PathBuf| found.components().any(|part| part.as_os_str() == "node_modules");
        let imported = written.imports.iter().filter_map(|name| resolve(&file, name)).filter(|found| !is_theirs(found));
        files.extend(imported.filter(|found| known.insert(found.clone())));
    }
    known
}

/// Answers the files it imports. One that cannot be read or written stays out, and is reported by who asks for it.
fn write_one(file: &Path, output: &Path) -> Option<Vec<PathBuf>> {
    let source = fs::read_to_string(file).ok()?;
    let name: String = Sha1::digest(&source).iter().map(|byte| format!("{byte:02x}")).collect();
    let done = output.join(&name);
    if done.exists() {
        return None;
    }
    let written = everytest_playwright::for_node(&source, file)?;
    // Another process may read it right away, so it appears in one step.
    let draft = output.join(format!("{name}.{}-{:?}", std::process::id(), thread::current().id()));
    fs::write(&draft, written.code).ok()?;
    fs::rename(draft, done).ok()?;
    let is_code = |file: &PathBuf| {
        file.extension().is_some_and(|extension| ["cts", "jsx", "mts", "ts", "tsx"].iter().any(|known| extension == *known))
    };
    let near = written.imports.iter().filter(|name| name.starts_with('.'));
    Some(near.filter_map(|name| resolve(file, name)).filter(is_code).collect())
}
