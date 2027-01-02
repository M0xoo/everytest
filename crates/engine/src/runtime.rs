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
    "clock.mjs",
    "config.mjs",
    "connection.mjs",
    "current.mjs",
    "decorators.mjs",
    "devices.json",
    "devices.mjs",
    "downloads.mjs",
    "emitter.mjs",
    "expect.mjs",
    "exposed.mjs",
    "files.mjs",
    "fixtures.mjs",
    "frames.mjs",
    "handles.mjs",
    "helper.mjs",
    "history.mjs",
    "index.mjs",
    "journal.mjs",
    "jsx-runtime.mjs",
    "loader.mjs",
    "locator.mjs",
    "network.mjs",
    "page.mjs",
    "registry.mjs",
    "reports.mjs",
    "request.mjs",
    "silence.mjs",
    "start.cjs",
    "values.mjs",
    "worker.mjs",
];

/// The script behind `page.clock`, which both runtimes put into pages.
const CLOCK: (&str, &str) = ("clock.js", include_str!("native/clock.js"));

const FOR_CYPRESS: &[(&str, &str)] = files!["cypress/", "cypress/":
    "assemble.mjs",
    "browser.mjs",
    "components.mjs",
    "cookies.mjs",
    "module.mjs",
    "mount/gone.js",
    "mount/package.json",
    "mount/react-13.js",
    "mount/react-14.js",
    "mount/react-17.js",
    "mount/react.js",
    "mount/vue-13.js",
    "mount/vue-14.js",
    "mount/vue.js",
    "next.mjs",
    "node.mjs",
    "places.mjs",
    "project.mjs",
    "reporter.mjs",
    "runtime/accessible.js",
    "runtime/actions.js",
    "runtime/assertions.js",
    "runtime/boot.js",
    "runtime/component.js",
    "runtime/control.js",
    "runtime/core.js",
    "runtime/cypress.js",
    "runtime/doubles.js",
    "runtime/elements.js",
    "runtime/errors.js",
    "runtime/events.js",
    "runtime/journal.js",
    "runtime/keyboard.js",
    "runtime/log.js",
    "runtime/matching.js",
    "runtime/modules.js",
    "runtime/network.js",
    "runtime/node.js",
    "runtime/origin.js",
    "runtime/page.js",
    "runtime/queries.js",
    "runtime/storage.js",
    "runtime/tests.js",
    "server.mjs",
    "vendor/bluebird.js",
    "vendor/buffer.js",
    "vendor/chai.js",
    "vendor/jquery.js",
    "vendor/lodash.js",
    "vendor/minimatch.js",
    "vendor/sinon.js",
    "vendor/vue-test-utils.js",
    "webpack-loader.mjs",
    "webpack.mjs",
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

/// As [`is_cypress`], where the command line may have said so, for a config with a name of its own.
pub fn runs_cypress(directory: &Path, config: Option<&Path>, overrides: &serde_json::Value) -> bool {
    overrides.get("cypress").is_some() || is_cypress(directory, config)
}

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
    let folder = |name: &str| env::var_os(name).filter(|path| !path.is_empty()).map(PathBuf::from);
    let home = || if cfg!(windows) { env::home_dir() } else { folder("HOME") };
    Some(folder("XDG_CACHE_HOME").or_else(|| Some(home()?.join(".cache")))?.join("everytest"))
}

/// Writes the runtime to the cache unless this version is there already, and answers where one of its files is.
pub fn script(name: &str) -> Result<PathBuf> {
    let mut hasher = DefaultHasher::new();
    (FILES, CLOCK, FOR_CYPRESS).hash(&mut hasher);
    let directory = cache().unwrap_or_else(env::temp_dir).join(format!("runtime-{:016x}", hasher.finish()));
    if !directory.is_dir() {
        // Another run may do the same right now, so the finished directory appears in one step.
        let draft = directory.with_extension(std::process::id().to_string());
        let failed = |path: &PathBuf| Error::io(format!("cannot write {}", path.display()));
        for folder in ["cypress/mount", "cypress/runtime", "cypress/vendor"] {
            fs::create_dir_all(draft.join(folder)).map_err(failed(&draft))?;
        }
        for (name, source) in FILES.iter().chain([&CLOCK]).chain(FOR_CYPRESS) {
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
