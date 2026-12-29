//! The JavaScript that runs Playwright and Cypress tests, carried inside the binary.

use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

use crate::{Error, Result};

macro_rules! files {
    ($from:literal, $to:literal: $($name:literal),* $(,)?) => {
        &[$((concat!($to, $name), include_str!(concat!("../../../compat/", $from, $name)))),*]
    };
}

const FILES: &[(&str, &str)] = files!["playwright/", "":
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

const FOR_CYPRESS: &[(&str, &str)] = files!["cypress/", "cypress/":
    "assemble.mjs",
    "browser.mjs",
    "cookies.mjs",
    "module.mjs",
    "node.mjs",
    "places.mjs",
    "project.mjs",
    "runtime/actions.js",
    "runtime/assertions.js",
    "runtime/boot.js",
    "runtime/control.js",
    "runtime/core.js",
    "runtime/cypress.js",
    "runtime/doubles.js",
    "runtime/elements.js",
    "runtime/errors.js",
    "runtime/events.js",
    "runtime/keyboard.js",
    "runtime/matching.js",
    "runtime/modules.js",
    "runtime/network.js",
    "runtime/node.js",
    "runtime/origin.js",
    "runtime/page.js",
    "runtime/queries.js",
    "runtime/storage.js",
    "runtime/tests.js",
    "vendor/bluebird.js",
    "vendor/buffer.js",
    "vendor/chai.js",
    "vendor/jquery.js",
    "vendor/lodash.js",
    "vendor/minimatch.js",
    "vendor/sinon.js",
    "worker.mjs",
];

/// Whether the tests here are Cypress's: its config is the one asked for, or the only one there is.
pub fn is_cypress(directory: &Path, config: Option<&Path>) -> bool {
    let is_its = |path: &Path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("cypress.config."));
    if let Some(config) = config {
        return is_its(config);
    }
    let has = |name: &str| {
        ["ts", "js", "mjs", "cjs", "mts", "cts"].iter().any(|kind| directory.join(format!("{name}.config.{kind}")).is_file())
    };
    has("cypress") && !has("everytest") && !has("playwright")
}

/// The variable that tells the runtime where this program is.
pub const EXECUTABLE: &str = "EVERYTEST_EXECUTABLE";

/// Our own folder in the user's cache.
pub fn cache() -> Option<PathBuf> {
    let caches = env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
    Some(caches.or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".cache")))?.join("everytest"))
}

/// Writes the runtime to the cache unless this version is there already, and answers where one of its files is.
pub fn script(name: &str) -> Result<PathBuf> {
    let mut hasher = DefaultHasher::new();
    (FILES, FOR_CYPRESS).hash(&mut hasher);
    let directory = cache().unwrap_or_else(env::temp_dir).join(format!("runtime-{:016x}", hasher.finish()));
    if !directory.is_dir() {
        // Another run may do the same right now, so the finished directory appears in one step.
        let draft = directory.with_extension(std::process::id().to_string());
        let failed = |path: &PathBuf| Error::io(format!("cannot write {}", path.display()));
        for folder in ["cypress/runtime", "cypress/vendor"] {
            fs::create_dir_all(draft.join(folder)).map_err(failed(&draft))?;
        }
        for (name, source) in FILES.iter().chain(FOR_CYPRESS) {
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
