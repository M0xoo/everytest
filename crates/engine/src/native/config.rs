//! What a Playwright config says, settled for each project.

use std::{
    cell::OnceCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, LazyLock},
    time::Duration,
};

use everytest_language::Name;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::{
    selector,
    value::{Fields, Flow, Regex, Stop, Value},
};
use crate::{
    run::in_either_spelling,
    web_server::WebServer,
    worker::{self, Shard, Snapshots},
};

const NAMES: [&str; 9] = [
    "everytest.config.ts",
    "everytest.config.js",
    "everytest.config.mjs",
    "playwright.config.ts",
    "playwright.config.mts",
    "playwright.config.js",
    "playwright.config.mjs",
    "playwright.config.cjs",
    "playwright.config.cts",
];

/// The config file a run uses, if there is one.
pub fn find(asked: Option<&Path>, directory: &Path) -> Flow<Option<PathBuf>> {
    match asked.map(|path| directory.join(path)) {
        Some(file) if file.is_file() => Ok(Some(file)),
        Some(file) => Err(Stop::error(format!("{} does not exist", file.display()))),
        None => Ok(NAMES.iter().map(|name| directory.join(name)).find(|file| file.is_file())),
    }
}

pub struct Config {
    pub root: PathBuf,
    pub workers: Option<String>,
    pub forbid_only: bool,
    pub max_failures: usize,
    pub shard: Option<Shard>,
    pub global_timeout: Duration,
    pub fails_on_flaky: bool,
    pub is_quiet: bool,
    /// Programs that are plugins by these names.
    plugins: std::collections::BTreeMap<String, String>,
    pub web_servers: Vec<WebServer>,
    pub projects: Vec<Rc<Project>>,
    pub global_setup: Vec<PathBuf>,
    pub global_teardown: Vec<PathBuf>,
    /// As it was written.
    pub value: Value,
    /// As tests see it, all of them the same.
    described: OnceCell<Value>,
}

pub struct Project {
    pub name: String,
    pub test_dir: PathBuf,
    /// Leaves out the tests that `.gitignore` names.
    pub respects_git_ignore: bool,
    pub matches: Patterns,
    pub ignores: Patterns,
    pub grep: Patterns,
    pub grep_invert: Patterns,
    pub dependencies: Vec<String>,
    pub teardown: Option<String>,
    pub workers: Option<String>,
    pub retries: u32,
    /// How often to run every test.
    pub rounds: u32,
    pub timeout: Duration,
    pub is_fully_parallel: bool,
    pub expect_timeout: f64,
    pub output_dir: PathBuf,
    pub metadata: Value,
    pub root: PathBuf,
    /// What the config says about `expect`.
    pub expect: Fields,
    pub snapshot_dir: PathBuf,
    pub snapshot_template: Option<String>,
    pub update_snapshots: Option<Snapshots>,
    pub ignores_snapshots: bool,
    /// The options its tests run with.
    pub options: Value,
    /// As tests see it, all of them the same.
    described: OnceCell<Value>,
}

/// Regular expressions, and globs turned into them.
pub struct Patterns(Vec<Rc<Regex>>);

impl Patterns {
    fn read(value: &Value) -> Flow<Self> {
        let all = match value {
            Value::Undefined => Vec::new(),
            Value::List(list) => list.borrow().clone(),
            other => vec![other.clone()],
        };
        let patterns = all.iter().map(|pattern| match pattern {
            Value::Regex(regex) => Ok(Rc::clone(regex)),
            glob => {
                let source = format!("(?:^|/){}$", selector::glob(&glob.to_text()));
                Regex::new(source.into(), "".into()).map(Rc::new).map_err(Stop::error)
            }
        });
        patterns.collect::<Flow<_>>().map(Self)
    }

    /// One regular expression from the command line.
    pub fn from_option(option: &str, text: Option<&str>) -> Flow<Self> {
        let pattern = text.map(|text| {
            let failed = |error| Stop::error(format!("{option} \"{text}\" is not a regular expression: {error}"));
            let (source, flags) = written(text).unwrap_or((text, "gi"));
            Regex::new(source.into(), flags.into()).map(Rc::new).map_err(failed)
        });
        Ok(Self(pattern.transpose()?.into_iter().collect()))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn match_any(&self, text: &str) -> bool {
        self.0.iter().any(|pattern| pattern.matches(text))
    }

    pub fn match_path(&self, path: &str) -> bool {
        in_either_spelling(path, |path| self.match_any(path))
    }
}

/// The source and the flags of a regular expression that is written as `/source/i`.
fn written(text: &str) -> Option<(&str, &str)> {
    let (source, flags) = text.strip_prefix('/')?.rsplit_once('/')?;
    flags.bytes().all(|flag| matches!(flag, b'g' | b'i')).then_some((source, flags))
}

fn first_of(values: [Value; 2]) -> Value {
    let [first, second] = values;
    if matches!(first, Value::Undefined) { second } else { first }
}

fn whole(value: &Value) -> Option<u32> {
    super::builtins::index(value).and_then(|number| u32::try_from(number).ok())
}

fn merged(below: &Value, above: &Value) -> Fields {
    let mut fields = Fields::default();
    for value in [below, above] {
        if let Value::Object(object) = value {
            fields.extend(object.fields.borrow().clone());
        }
    }
    fields
}

/// The tsconfig that a config names for all files.
pub fn tsconfig(config: &Value, root: &Path) -> Flow<Option<PathBuf>> {
    match config.field("tsconfig") {
        Value::Undefined => Ok(None),
        Value::Text(name) => {
            let file = root.join(name.to_string());
            if file.exists() { Ok(Some(file)) } else { Err(Stop::error("config.tsconfig does not exist")) }
        }
        _ => Err(Stop::error("config.tsconfig must be a string")),
    }
}

/// The config with what the command line replaces in it, for every project.
pub fn replaced(config: &Value, overrides: &Json) -> Flow<Value> {
    let overrides = Value::from_json(overrides);
    if let (Value::List(_), Value::List(_)) = (overrides.field("projects"), config.field("projects")) {
        return Err(Stop::error(
            "Cannot use --browser option when configuration file defines projects. Specify browserName in the projects instead.",
        ));
    }
    let replace = |below: &Value| {
        let mut fields = merged(below, &overrides);
        fields.insert("use".into(), Value::object(merged(&below.field("use"), &overrides.field("use"))));
        if let plugins @ Value::Object(_) = overrides.field("plugins") {
            fields.insert("plugins".into(), Value::object(merged(&below.field("plugins"), &plugins)));
        }
        fields
    };
    let mut fields = replace(config);
    if let Value::List(projects) = config.field("projects") {
        let projects: Vec<_> = projects.borrow().iter().map(|project| Value::object(replace(project))).collect();
        fields.insert("projects".into(), Value::list(projects));
    }
    Ok(Value::object(fields))
}

/// The address tests start from when the config names none: the one server that is known by its port. The server and the
/// tests find it in the environment, too.
fn usual_address(config: &Value, environment: &Value) -> Fields {
    const NAME: &str = "PLAYWRIGHT_TEST_BASE_URL";
    if let (port @ Value::Number(_), Value::Object(variables)) = (config.field("webServer").field("port"), environment) {
        let address = format!("http://localhost:{}", port.to_text());
        variables.fields.borrow_mut().insert(NAME.into(), address.as_str().into());
    }
    let given = environment.field(NAME);
    if given.is_true() { Fields::from_iter([("baseURL".into(), given)]) } else { Fields::default() }
}

/// The variables a server gets from the config, beside those it names. `NO_COLOR` is for servers, too, where Playwright gives
/// them colors all the same.
fn variables(environment: &Value, server: &Value) -> HashMap<String, String> {
    let mut all = HashMap::from([("BROWSER".to_owned(), "none".to_owned())]);
    if !environment.field("NO_COLOR").is_true() {
        all.extend(["FORCE_COLOR", "DEBUG_COLORS"].map(|name| (name.to_owned(), "1".to_owned())));
    }
    let given = merged(environment, &server.field("env")).into_iter().filter(|(name, value)| {
        !matches!(value, Value::Undefined) && !matches!(&**name, "TEST_WORKER_INDEX" | "TEST_PARALLEL_INDEX")
    });
    all.extend(given.map(|(name, value)| (name.to_string(), value.to_text().to_string())));
    all
}

fn pattern(value: &Value) -> Option<Json> {
    let Value::Regex(regex) = value else { return None };
    Some(json!({ "source": &*regex.source, "flags": &*regex.flags }))
}

/// How a server is asked to end.
fn shutdown(given: &Value) -> Option<Json> {
    given
        .is_true()
        .then(|| json!({ "signal": given.field("signal").to_text(), "timeout": whole(&given.field("timeout")).unwrap_or(0) }))
}

/// What a config says, with the variables that were there once it was read.
pub fn settle(config: &Value, root: &Path, environment: &Value) -> Flow<Config> {
    let projects = match config.field("projects") {
        Value::List(projects) if !projects.borrow().is_empty() => projects.borrow().clone(),
        _ => vec![Value::object(Fields::default())],
    };
    let servers = match config.field("webServer") {
        Value::List(servers) => servers.borrow().clone(),
        Value::Undefined => Vec::new(),
        server => vec![server],
    };
    let plugins = config.field("plugins").to_json().unwrap_or_else(|| serde_json::json!({}));
    let plugins = serde_json::from_value(plugins)
        .map_err(|_| Stop::error("`plugins` in the config has a program for each name: { notes: './tools/notes.mjs' }"))?;
    let test_dir = config.field("testDir");
    let usual = Value::object(usual_address(config, environment));
    let shared = Value::object(merged(&usual, &config.field("use")));
    let projects = projects.iter().map(|project| {
        // What the project does not say, the config says for all of them.
        let either = |name: &str| first_of([project.field(name), config.field(name)]);
        let path =
            |value: Value, missing: &str| super::snapshots::normal(&root.join(value.as_text().map_or(missing, |path| path)));
        let options = merged(&shared, &project.field("use"));
        let usual_match = super::builtins::regex(r".*\.(spec|test)\.[cm]?[jt]sx?$".into(), "".into())?;
        let expect = merged(&config.field("expect"), &project.field("expect"));
        let texts = |value: Value| match value {
            Value::List(list) => list.borrow().iter().map(Value::to_text).collect(),
            _ => Vec::new(),
        };
        let given_dir = first_of([project.field("testDir"), test_dir.clone()]);
        let respects_git_ignore = first_of([either("respectGitIgnore"), (!given_dir.is_true()).into()]).is_true();
        let project_dir = path(given_dir, "");
        Ok(Rc::new(Project {
            name: project.field("name").as_text().map(ToString::to_string).unwrap_or_default(),
            snapshot_dir: match either("snapshotDir") {
                Value::Text(path) => root.join(&*path),
                _ => project_dir.clone(),
            },
            test_dir: project_dir,
            respects_git_ignore,
            root: root.to_owned(),
            snapshot_template: either("snapshotPathTemplate").as_text().map(ToString::to_string),
            update_snapshots: config.field("updateSnapshots").as_text().and_then(|mode| Snapshots::read(mode)),
            ignores_snapshots: either("ignoreSnapshots").is_true(),
            matches: Patterns::read(&first_of([either("testMatch"), usual_match]))?,
            ignores: Patterns::read(&either("testIgnore"))?,
            grep: Patterns::read(&either("grep"))?,
            grep_invert: Patterns::read(&either("grepInvert"))?,
            dependencies: texts(project.field("dependencies")),
            teardown: project.field("teardown").as_text().map(ToString::to_string),
            workers: workers(project),
            retries: whole(&either("retries")).unwrap_or(0),
            rounds: whole(&either("repeatEach")).unwrap_or(1),
            timeout: Duration::from_millis(whole(&either("timeout")).unwrap_or(30_000).into()),
            is_fully_parallel: either("fullyParallel").is_true(),
            expect_timeout: expect.get("timeout").and_then(Value::as_number).unwrap_or(5000.0),
            expect,
            output_dir: path(either("outputDir"), "test-results"),
            metadata: first_of([either("metadata"), Value::object(Fields::default())]),
            options: Value::object(options),
            described: OnceCell::new(),
        }))
    });
    let web_servers = servers.iter().map(|server| {
        let url = match (server.field("url"), server.field("port")) {
            (Value::Text(url), _) => Some(url.to_string()),
            (_, port @ Value::Number(_)) => Some(format!("http://localhost:{}", port.to_text())),
            _ => None,
        };
        let directory = server.field("cwd").as_text().map_or_else(|| root.to_owned(), |path| root.join(&**path));
        let is = |name: &str, wanted: &str| server.field(name).as_text().is_some_and(|text| &**text == wanted);
        let described = json!({
            "command": server.field("command").to_text(),
            "cwd": directory,
            "url": url,
            "by_port": matches!(server.field("port"), Value::Number(_)),
            "ignore_https_errors": server.field("ignoreHTTPSErrors").is_true(),
            "reuse": server.field("reuseExistingServer").is_true(),
            "timeout": whole(&server.field("timeout")).filter(|limit| *limit > 0).unwrap_or(60_000),
            "env": variables(environment, server),
            "name": server.field("name").as_text().map(ToString::to_string),
            "prints_out": is("stdout", "pipe"),
            "prints_err": !is("stderr", "ignore"),
            "out_when_ready": pattern(&server.field("wait").field("stdout")),
            "err_when_ready": pattern(&server.field("wait").field("stderr")),
            "shutdown": shutdown(&server.field("gracefulShutdown")),
        });
        serde_json::from_value(described).map_err(|error| Stop::error(format!("the `webServer` of the config: {error}")))
    });
    let paths = |value: &Value| match value {
        Value::List(list) => list.borrow().iter().map(|path| root.join(path.to_text())).collect(),
        Value::Text(path) => vec![root.join(&**path)],
        _ => Vec::new(),
    };
    Ok(Config {
        root: root.to_owned(),
        workers: workers(config),
        forbid_only: config.field("forbidOnly").is_true(),
        max_failures: super::builtins::index(&config.field("maxFailures")).unwrap_or(0),
        shard: config.field("shard").to_json().and_then(|shard| serde_json::from_value(shard).ok()),
        global_timeout: Duration::from_millis(whole(&config.field("globalTimeout")).unwrap_or(0).into()),
        fails_on_flaky: config.field("failOnFlakyTests").is_true(),
        is_quiet: config.field("quiet").is_true(),
        web_servers: web_servers.collect::<Flow<_>>()?,
        projects: projects.collect::<Flow<_>>()?,
        global_setup: paths(&config.field("globalSetup")),
        global_teardown: paths(&config.field("globalTeardown")),
        plugins,
        value: config.clone(),
        described: OnceCell::new(),
    })
}

/// How many workers a config or one of its projects asks for.
fn workers(asking: &Value) -> Option<String> {
    Some(asking.field("workers")).filter(|workers| !workers.is_nothing()).map(|workers| workers.to_text())
}

impl Config {
    /// What the engine has to know about it.
    pub fn announce(&self) -> worker::Config {
        let projects = self.projects.iter().map(|project| {
            let browser = first_of([project.options.field("browserName"), project.options.field("defaultBrowserType")]);
            worker::Project {
                name: project.name.clone(),
                dependencies: project.dependencies.clone(),
                teardown: project.teardown.clone(),
                workers: project.workers.clone(),
                browser: browser.as_text().map_or("chromium", |browser| browser).to_owned(),
            }
        });
        worker::Config {
            root: self.root.clone(),
            workers: self.workers.clone(),
            forbid_only: self.forbid_only,
            max_failures: self.max_failures,
            shard: self.shard,
            global_timeout: self.global_timeout.as_millis() as u64,
            fail_on_flaky_tests: self.fails_on_flaky,
            quiet: self.is_quiet,
            test_root: self.test_root(),
            reporter: self.value.field("reporter").to_json().unwrap_or_default(),
            plugins: self.plugins.clone(),
            formats: self.value.field("formats").to_json().unwrap_or_default(),
            secrets: self.value.field("secrets").to_json().unwrap_or_default(),
            studio: self.value.field("studio").to_json().unwrap_or_default(),
            described: self.report(),
            global_setup: !self.global_setup.is_empty(),
            global_teardown: !self.global_teardown.is_empty(),
            projects: projects.collect(),
            settled: None,
            web_servers: self.web_servers.clone(),
        }
    }
}

/// `devices`: what to set for a page to look as it does on each of them.
pub fn devices() -> Value {
    /// Read once for all workers.
    static KNOWN: LazyLock<Vec<(Name, Device)>> = LazyLock::new(|| {
        let known: IndexMap<&str, Device> = serde_json::from_str(DEVICES).expect("a list of devices");
        known.into_iter().map(|(name, device)| (name.into(), device)).collect()
    });
    let names = ["userAgent", "viewport", "deviceScaleFactor", "isMobile", "hasTouch", "defaultBrowserType", "screen"];
    let names = names.map(Name::from);
    let sides = ["width", "height"].map(Name::from);
    let size = |size: &Size| Value::object(sides.iter().cloned().zip([size.width.into(), size.height.into()]).collect());
    let device = |device: &Device| {
        let fields = [
            Value::Text(Arc::clone(&device.user_agent.0)),
            size(&device.viewport),
            device.device_scale_factor.into(),
            Value::Bool(device.is_mobile),
            Value::Bool(device.has_touch),
            Value::Text(Arc::clone(&device.default_browser_type.0)),
        ];
        Value::object(names.iter().cloned().zip(fields.into_iter().chain(device.screen.as_ref().map(size))).collect())
    };
    Value::object(KNOWN.iter().map(|(name, known)| (Arc::clone(name), device(known))).collect())
}

const DEVICES: &str = include_str!("../../../../compat/playwright/devices.json");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Device {
    user_agent: Text,
    viewport: Size,
    device_scale_factor: f64,
    is_mobile: bool,
    has_touch: bool,
    default_browser_type: Text,
    screen: Option<Size>,
}

#[derive(Deserialize)]
#[serde(from = "&str")]
struct Text(Name);

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        Self(text.into())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Size {
    width: f64,
    height: f64,
}

impl Config {
    pub fn test_root(&self) -> PathBuf {
        let folder = self.value.field("testDir");
        super::snapshots::normal(&folder.as_text().map_or_else(|| self.root.clone(), |folder| self.root.join(&**folder)))
    }

    /// The config as reports show it.
    fn report(&self) -> Json {
        let patterns = |patterns: &Patterns| patterns.0.iter().map(|pattern| format!("/{}/", pattern.source)).collect::<Vec<_>>();
        let projects = self.projects.iter().map(|project| {
            json!({
                "outputDir": project.output_dir, "repeatEach": project.rounds, "retries": project.retries,
                "metadata": project.metadata.to_json(), "id": project.name, "name": project.name, "testDir": project.test_dir,
                "testIgnore": patterns(&project.ignores), "testMatch": patterns(&project.matches),
                "timeout": project.timeout.as_millis() as u64,
            })
        });
        json!({
            "rootDir": self.test_root(), "failOnFlakyTests": self.fails_on_flaky, "forbidOnly": self.forbid_only,
            "fullyParallel": self.value.field("fullyParallel").is_true(), "globalTimeout": self.global_timeout.as_millis() as u64,
            "maxFailures": self.max_failures, "metadata": self.value.field("metadata").to_json(),
            "projects": projects.collect::<Vec<_>>(), "quiet": self.is_quiet, "shard": self.shard,
            "version": env!("CARGO_PKG_VERSION"), "workers": self.workers,
        })
    }

    /// The config as tests see it.
    pub fn describe(&self) -> Value {
        self.described.get_or_init(|| self.to_value()).clone()
    }

    fn to_value(&self) -> Value {
        let workers = crate::processors().div_ceil(2);
        let fields: [(&str, Value); 8] = [
            ("rootDir", self.test_root().display().to_string().into()),
            ("projects", Value::list(self.projects.iter().map(|project| project.describe()))),
            ("workers", self.workers.as_ref().and_then(|count| count.parse().ok()).unwrap_or(workers as f64).into()),
            ("forbidOnly", self.forbid_only.into()),
            ("maxFailures", (self.max_failures as f64).into()),
            ("fullyParallel", self.value.field("fullyParallel").is_true().into()),
            ("metadata", self.value.field("metadata")),
            ("version", env!("CARGO_PKG_VERSION").into()),
        ];
        Value::object(fields.into_iter().map(|(name, value)| (Arc::from(name), value)).collect())
    }
}

impl Project {
    /// As tests see it.
    pub fn describe(&self) -> Value {
        self.described.get_or_init(|| self.to_value()).clone()
    }

    fn to_value(&self) -> Value {
        let fields: [(&str, Value); 9] = [
            ("repeatEach", f64::from(self.rounds).into()),
            ("name", self.name.as_str().into()),
            ("testDir", self.test_dir.display().to_string().into()),
            ("outputDir", self.output_dir.display().to_string().into()),
            ("snapshotDir", self.snapshot_dir.display().to_string().into()),
            ("timeout", (self.timeout.as_secs_f64() * 1000.0).into()),
            ("retries", f64::from(self.retries).into()),
            ("metadata", self.metadata.clone()),
            ("use", self.options.clone()),
        ];
        Value::object(fields.into_iter().map(|(name, value)| (Arc::from(name), value)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_every_device_as_it_is_in_the_file() {
        let known: Json = serde_json::from_str(DEVICES).unwrap();
        assert_eq!(devices().to_json().unwrap().to_string(), known.to_string());
    }

    #[test]
    fn finds_files_by_patterns() {
        let file = Path::new("shop").join("tests").join("a.spec.ts");
        let matches = |glob: &str| Patterns::read(&glob.into()).ok().unwrap().match_path(&file.to_string_lossy());
        assert!(["tests/**", "**/tests/*.spec.ts", "a.spec.ts"].into_iter().all(matches));
        assert!(!["test/**", "tests/b.spec.ts"].into_iter().any(matches));
    }
}
