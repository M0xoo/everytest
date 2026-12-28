//! The JavaScript that runs Playwright tests, carried inside the binary.

use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

use crate::{Error, Result};

macro_rules! files {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../../../compat/playwright/", $name)))),*]
    };
}

const FILES: &[(&str, &str)] = files![
    "config.mjs",
    "connection.mjs",
    "current.mjs",
    "decorators.mjs",
    "devices.json",
    "devices.mjs",
    "emitter.mjs",
    "expect.mjs",
    "fixtures.mjs",
    "helper.mjs",
    "index.mjs",
    "journal.mjs",
    "jsx-runtime.mjs",
    "loader.mjs",
    "locator.mjs",
    "network.mjs",
    "page.mjs",
    "registry.mjs",
    "request.mjs",
    "values.mjs",
    "worker.mjs",
];

/// The variable that tells the runtime where this program is.
pub const EXECUTABLE: &str = "EVERYTEST_EXECUTABLE";

/// Where a socket for a process of ours is. A path may have 103 bytes on a Mac, and that of the folder for temporary files
/// can be longer.
pub fn socket(name: &str) -> PathBuf {
    const LONGEST: usize = 103;
    let path = env::temp_dir().join(name);
    if path.as_os_str().len() > LONGEST { Path::new("/tmp").join(name) } else { path }
}

/// Our own folder in the user's cache.
pub fn cache() -> Option<PathBuf> {
    let caches = env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
    Some(caches.or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".cache")))?.join("everytest"))
}

/// Writes the runtime to the cache unless this version is there already, and answers where one of its files is.
pub fn script(name: &str) -> Result<PathBuf> {
    let mut hasher = DefaultHasher::new();
    FILES.hash(&mut hasher);
    let directory = cache().unwrap_or_else(env::temp_dir).join(format!("runtime-{:016x}", hasher.finish()));
    if !directory.is_dir() {
        // Another run may do the same right now, so the finished directory appears in one step.
        let draft = directory.with_extension(std::process::id().to_string());
        let failed = |path: &PathBuf| Error::io(format!("cannot write {}", path.display()));
        fs::create_dir_all(&draft).map_err(failed(&draft))?;
        for (name, source) in FILES {
            fs::write(draft.join(name), source).map_err(failed(&draft))?;
        }
        if let Err(error) = fs::rename(&draft, &directory) {
            let _ = fs::remove_dir_all(&draft);
            if !directory.is_dir() {
                return Err(failed(&directory)(error));
            }
        }
    }
    Ok(directory.join(name))
}
