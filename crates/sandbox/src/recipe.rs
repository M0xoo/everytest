//! Reads `everytest.yml` and says what is wrong with it, all at once.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use everytest_engine::{Error, Ground, Result, Server, Step};
use everytest_maestro::yaml::{self, Kind, Node};
use serde_json::{Map, Value};

pub const FILE: &str = "everytest.yml";

/// What `everytest.yml` says.
#[derive(Debug, Default, PartialEq)]
pub struct Recipe {
    /// Where the file is; commands run there.
    pub folder: PathBuf,
    /// What starts a machine for each run. Without it, a run gets a folder of its own.
    pub machine: Option<Machine>,
    pub setup: Vec<Setup>,
    pub services: Vec<Service>,
    pub app: Option<App>,
    pub env: Vec<(String, String)>,
    /// The names of variables that tests and the app get from whoever starts the run.
    pub secrets: Vec<String>,
    pub needs: Vec<Need>,
}

/// A plugin for sandboxes, and what it is told.
#[derive(Debug, Clone, PartialEq)]
pub struct Machine {
    pub plugin: String,
    pub options: Map<String, Value>,
}

#[derive(Debug, PartialEq)]
pub struct Setup {
    pub run: String,
    pub when: When,
}

/// When a step of the setup runs again.
#[derive(Debug, PartialEq)]
pub enum When {
    Always,
    /// When one of these files has changed.
    Changed(Vec<String>),
}

#[derive(Debug, PartialEq)]
pub enum Service {
    /// One that a plugin starts, such as `postgres: 17`.
    Plugin {
        name: String,
        plugin: String,
        options: Map<String, Value>,
    },
    Command {
        name: String,
        app: App,
    },
}

#[derive(Debug, PartialEq)]
pub struct App {
    pub run: String,
    /// The address that answers once it is ready.
    pub ready: String,
    /// How many milliseconds that may take.
    pub within: u64,
}

/// Which tests go to which kind of machine.
#[derive(Debug, Clone, PartialEq)]
pub struct Need {
    pub tests: String,
    pub system: System,
    /// What the machine has to have, such as `android`.
    pub with: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Linux,
    Mac,
    Windows,
}

/// A service with a word of its own, and what starts it.
struct Stocked {
    word: &'static str,
    plugin: &'static str,
    /// The image, without its version.
    image: &'static str,
    /// A version, for examples.
    like: &'static str,
    /// The version for whoever names none, where it says nothing to them.
    usual: Option<&'static str>,
}

const STOCK: &[Stocked] = &[
    Stocked { word: "postgres", plugin: "database", image: "postgres", like: "17", usual: None },
    Stocked { word: "mysql", plugin: "database", image: "mysql", like: "9", usual: None },
    Stocked { word: "mariadb", plugin: "database", image: "mariadb", like: "12", usual: None },
    Stocked { word: "redis", plugin: "redis", image: "redis", like: "8", usual: None },
    Stocked { word: "mongodb", plugin: "mongodb", image: "mongo", like: "8", usual: None },
    Stocked { word: "rabbitmq", plugin: "rabbitmq", image: "rabbitmq", like: "4", usual: None },
    Stocked { word: "kafka", plugin: "kafka", image: "apache/kafka", like: "3.9.1", usual: None },
    Stocked { word: "s3", plugin: "s3", image: "versity/versitygw", like: "v1.12.0", usual: Some("v1.12.0") },
];

impl Stocked {
    fn find(word: &str) -> Option<&'static Self> {
        STOCK.iter().find(|kind| kind.word == word)
    }

    /// `version` can also be a whole image, such as `pgvector/pgvector:pg17`.
    fn service(&self, name: &str, version: &str, setup: Vec<String>) -> Service {
        let is_image = version.contains(['/', ':']);
        let server = if is_image { version.to_owned() } else { format!("{}:{version}", self.image) };
        let mut options = Map::from_iter([("server".to_owned(), server.into())]);
        if !setup.is_empty() {
            options.insert("setup".to_owned(), setup.into());
        }
        Service::Plugin { name: name.to_owned(), plugin: self.plugin.to_owned(), options }
    }
}

impl Service {
    pub fn name(&self) -> &str {
        match self {
            Self::Plugin { name, .. } | Self::Command { name, .. } => name,
        }
    }

    fn command(&self) -> Option<&App> {
        if let Self::Command { app, .. } = self { Some(app) } else { None }
    }
}

impl System {
    const ALL: [(&str, Self); 3] = [("linux", Self::Linux), ("mac", Self::Mac), ("windows", Self::Windows)];

    fn read(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(known, _)| *known == name).map(|(_, system)| *system)
    }

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(_, system)| *system == self).map_or("", |(name, _)| name)
    }
}

impl Recipe {
    /// Whether tests run as if there was no file.
    pub fn is_empty(&self) -> bool {
        *self == Self { folder: self.folder.clone(), needs: self.needs.clone(), ..Self::default() }
    }

    /// The values of the secrets, which have to be in `env`.
    pub fn secrets(&self, env: &HashMap<String, String>) -> Result<HashMap<String, String>> {
        let value = |name: &String| env.get(name).filter(|value| !value.is_empty());
        let missing: Vec<_> = self.secrets.iter().filter(|name| value(name).is_none()).map(String::as_str).collect();
        if missing.is_empty() {
            return Ok(self.secrets.iter().filter_map(|name| Some((name.clone(), value(name)?.clone()))).collect());
        }
        Err(Error::Setup(format!(
            "{FILE} asks for the {} {}, which {} not set here. Set {} in the environment of this command, so not in the file",
            if missing.len() == 1 { "secret" } else { "secrets" },
            listed(&missing),
            if missing.len() == 1 { "is" } else { "are" },
            if missing.len() == 1 { "it" } else { "them" },
        )))
    }

    /// Where the address of a service may be named.
    fn texts(&self) -> Vec<&str> {
        let servers = self.services.iter().filter_map(Service::command).chain(&self.app).map(|app| &app.run);
        let texts = servers.chain(self.setup.iter().map(|setup| &setup.run)).chain(self.env.iter().map(|(_, value)| value));
        texts.map(String::as_str).collect()
    }

    /// What the engine does before the tests.
    pub fn ground(&self) -> Ground {
        let step = |setup: &Setup| Step {
            run: setup.run.clone(),
            when: match &setup.when {
                When::Always => None,
                When::Changed(files) => Some(files.iter().map(PathBuf::from).collect()),
            },
        };
        let server = |name: &str, app: &App| Server {
            name: name.to_owned(),
            run: app.run.clone(),
            ready: app.ready.clone(),
            within: app.within,
            port: None,
        };
        let (mut servers, mut services) = (Vec::new(), Vec::new());
        let texts = self.texts();
        for service in &self.services {
            match service {
                Service::Command { name, app } => servers.push(server(name, app)),
                Service::Plugin { name, plugin, options } => {
                    services.push(everytest_engine::Service {
                        name: name.clone(),
                        plugin: plugin.clone(),
                        options: options.clone(),
                        asks: asks(&texts, name),
                    });
                }
            }
        }
        servers.extend(self.app.as_ref().map(|app| server("app", app)));
        Ground {
            folder: self.folder.clone(),
            root: None,
            services,
            known: Vec::new(),
            steps: self.setup.iter().map(step).collect(),
            servers,
            env: self.env.clone(),
            secrets: self.secrets.clone(),
        }
    }
}

/// Reads the `everytest.yml` of `directory`, or of the closest folder above. `None` if there is none.
pub fn find(directory: &Path) -> Result<Option<Recipe>> {
    let Some(file) = directory.ancestors().map(|folder| folder.join(FILE)).find(|file| file.is_file()) else { return Ok(None) };
    let text =
        fs::read_to_string(&file).map_err(|source| Error::Io { context: format!("cannot read {}", file.display()), source })?;
    let folder = file.parent().unwrap_or(directory);
    read(&text, folder).map(Some).map_err(|problems| {
        let lines: Vec<_> = problems.iter().map(|(line, problem)| format!("{}:{line}: {problem}", file.display())).collect();
        Error::Setup(lines.join("\n  "))
    })
}

type Problem = (u32, String);

fn read(text: &str, folder: &Path) -> std::result::Result<Recipe, Vec<Problem>> {
    let documents = yaml::read(text).map_err(|error| vec![(error.at.line, error.message)])?;
    let mut reader = Reader { folder, problems: Vec::new() };
    let mut recipe = match documents.first() {
        Some(document) if !document.is_nothing() => reader.recipe(document),
        _ => Recipe::default(),
    };
    folder.clone_into(&mut recipe.folder);
    // As someone reads the file.
    reader.problems.sort_by_key(|(line, _)| *line);
    if reader.problems.is_empty() { Ok(recipe) } else { Err(reader.problems) }
}

struct Reader<'f> {
    folder: &'f Path,
    problems: Vec<Problem>,
}

impl Reader<'_> {
    fn wrong(&mut self, node: &Node, problem: impl Into<String>) {
        self.problems.push((node.at.line, problem.into()));
    }

    /// The entries of `node`, which have to be some of `known`. `example` shows how it is written.
    fn fields<'n>(&mut self, node: &'n Node, what: &str, known: &[&str], example: &str) -> Vec<(&'n str, &'n Node)> {
        let entries = self.entries(node, what, example);
        let mut fields = Vec::new();
        for (key, name, value) in entries {
            if known.contains(&name) {
                fields.push((name, value));
                continue;
            }
            let hint = match closest(name, known) {
                Some(known) => format!("did you mean `{known}`?"),
                None if what == FILE && SANDBOX.contains(&name) => format!("`{name}` belongs under `sandbox:`"),
                None => format!("it can have {}", listed(known)),
            };
            self.wrong(key, format!("`{name}` means nothing in {what}; {hint}"));
        }
        fields
    }

    fn entries<'n>(&mut self, node: &'n Node, what: &str, example: &str) -> Vec<(&'n Node, &'n str, &'n Node)> {
        if node.entries().is_empty() {
            self.wrong(node, format!("{what} has to be like\n\n{}\n", indented(example)));
        }
        let mut entries: Vec<(&Node, &str, &Node)> = Vec::new();
        for (key, value) in node.entries() {
            let Some(name) = key.text() else {
                self.wrong(key, format!("a name in {what} has to be a text"));
                continue;
            };
            if entries.iter().any(|(_, known, _)| *known == name) {
                self.wrong(key, format!("`{name}` is there twice; keep one of them"));
                continue;
            }
            entries.push((key, name, value));
        }
        entries
    }

    fn text(&mut self, node: &Node, what: &str, example: &str) -> Option<String> {
        let text = node.text().map(str::trim).filter(|text| !text.is_empty());
        if text.is_none() {
            self.wrong(node, format!("{what} has to be a text, like `{example}`"));
        }
        text.map(str::to_owned)
    }

    /// One text, or a list of them.
    fn texts<'n>(&mut self, node: &'n Node, what: &str, example: &str) -> Vec<(&'n Node, String)> {
        let nodes = if let Kind::List(items) = &node.kind { items.as_slice() } else { std::slice::from_ref(node) };
        if nodes.is_empty() {
            self.wrong(node, format!("{what} is empty; it has to be like `{example}`"));
        }
        nodes.iter().filter_map(|node| Some((node, self.text(node, what, example)?))).collect()
    }

    /// Files of the project, which have to be there.
    fn files(&mut self, node: &Node, what: &str, example: &str) -> Vec<String> {
        let mut files = Vec::new();
        for (node, file) in self.texts(node, what, example) {
            let path = Path::new(&file);
            if path.is_absolute() || path.components().any(|part| part.as_os_str() == "..") {
                self.wrong(node, format!("{file} is outside of the project; name a file as seen from {FILE}"));
            } else if !self.folder.join(path).is_file() {
                self.wrong(node, format!("there is no file {file} next to {FILE}"));
            }
            files.push(file);
        }
        files
    }

    fn recipe(&mut self, document: &Node) -> Recipe {
        let mut recipe = Recipe::default();
        for (name, value) in self.fields(document, FILE, &["sandbox", "needs"], EXAMPLE) {
            match name {
                "sandbox" => self.sandbox(value, &mut recipe),
                _ => recipe.needs = self.needs(value),
            }
        }
        recipe
    }

    fn sandbox(&mut self, node: &Node, recipe: &mut Recipe) {
        for (name, value) in self.fields(node, "`sandbox`", SANDBOX, EXAMPLE) {
            match name {
                "machine" => recipe.machine = self.machine(value),
                "setup" => {
                    let steps = if let Kind::List(steps) = &value.kind { steps.as_slice() } else { std::slice::from_ref(value) };
                    recipe.setup = steps.iter().filter_map(|step| self.setup(step)).collect();
                }
                "services" => {
                    let example = "services:\n  db: { postgres: 17, setup: schema.sql }";
                    let entries = self.entries(value, "`services`", example);
                    recipe.services = entries.into_iter().filter_map(|(_, name, value)| self.service(name, value)).collect();
                }
                "app" => recipe.app = self.app(value, "`app`", APP),
                "env" => {
                    for (key, name, value) in self.entries(value, "`env`", "env:\n  LOG_LEVEL: debug") {
                        if !is_variable(name) {
                            self.wrong(key, format!("`{name}` cannot be the name of a variable: letters, digits and `_` only"));
                        } else if let Kind::Scalar(text, _) = &value.kind {
                            recipe.env.push((name.to_owned(), text.clone()));
                        } else {
                            self.wrong(value, format!("the value of `{name}` has to be a text, like `{name}: debug`"));
                        }
                    }
                }
                _ => recipe.secrets = self.secrets(value),
            }
        }
        let mut names: Vec<_> = recipe.services.iter().map(Service::name).collect();
        if names.contains(&"app") {
            self.wrong(node, "a service cannot be called `app`, as the app is");
        }
        names.extend(recipe.app.as_ref().map(|_| "app"));
        let texts: Vec<_> = recipe.texts().into_iter().map(ToOwned::to_owned).collect();
        for text in &texts {
            for name in places(text).filter(|name| !names.contains(name)) {
                let known =
                    if names.is_empty() { "nothing is started here".to_owned() } else { format!("there is {}", listed(&names)) };
                self.wrong(node, format!("`{text}` means the address of `{name}`, which is not started; {known}"));
            }
        }
        let commands = recipe.services.iter().filter(|service| service.command().is_some()).map(Service::name);
        for name in commands.chain(recipe.app.as_ref().map(|_| "app")) {
            let parts = PARTS[2..].iter().map(|part| (*part).to_owned()).chain(asks(&texts, name));
            for text in parts.map(|part| format!("{{{name}.{part}}}")).filter(|part| texts.iter().any(|text| text.contains(part)))
            {
                self.wrong(node, format!("there is no `{text}`; of `{name}` there is `{{{name}.port}}` and `{{{name}.url}}`"));
            }
        }
        for setup in recipe.setup.iter().filter(|setup| setup.when != When::Always) {
            let served = recipe.services.iter().filter(|service| service.command().is_none()).map(Service::name);
            let run = [&setup.run];
            for name in served.filter(|name| places(&setup.run).any(|place| place == *name) || !asks(&run, name).is_empty()) {
                self.wrong(
                    node,
                    format!("`{}` works on `{name}`, which is new and empty in every run, so it needs `when: always`", setup.run),
                );
            }
        }
        for (name, _) in &recipe.env {
            if recipe.secrets.contains(name) {
                self.wrong(
                    node,
                    format!("`{name}` is under `env` and under `secrets`; keep it under `secrets`, without a value"),
                );
            }
        }
    }

    fn machine(&mut self, node: &Node) -> Option<Machine> {
        const EXAMPLE: &str = "machine: { plugin: vm, memory: 4096 }";
        if node.entries().is_empty() {
            return Some(Machine { plugin: self.text(node, "`machine`", "machine: vm")?, options: Map::new() });
        }
        let (mut plugin, mut options) = (None, Map::new());
        for (key, name, value) in self.entries(node, "`machine`", EXAMPLE) {
            match name {
                "plugin" => plugin = Some(self.text(value, "`plugin`", "plugin: vm")?),
                "from" => self.wrong(key, "`from` is for EveryTest itself, which keeps what `setup` made; take it out"),
                _ => drop(options.insert(name.to_owned(), value.value(&str::to_owned))),
            }
        }
        if plugin.is_none() {
            self.wrong(node, format!("`machine` needs `plugin`, which starts it, like `{EXAMPLE}`"));
        }
        Some(Machine { plugin: plugin?, options })
    }

    fn setup(&mut self, node: &Node) -> Option<Setup> {
        let example = "setup:\n  run: npm ci\n  when: [package-lock.json]";
        let fields = self.fields(node, "`setup`", &["run", "when"], example);
        let field = |wanted: &str| fields.iter().find(|(name, _)| *name == wanted).map(|(_, value)| *value);
        let run = field("run").and_then(|value| self.text(value, "`run`", "run: npm ci"));
        let when = match field("when") {
            Some(value) if value.text() == Some("always") => Some(When::Always),
            Some(value) => Some(When::Changed(self.files(value, "`when`", "when: [package-lock.json]"))),
            None => None,
        };
        if !node.entries().is_empty() {
            if field("run").is_none() {
                self.wrong(node, "`setup` needs `run`, the command, like `run: npm ci`");
            }
            if when.is_none() {
                let help = "the files that decide when it runs again, like `when: [package-lock.json]`, or `when: always`";
                self.wrong(node, format!("`setup` needs `when`, {help}"));
            }
        }
        Some(Setup { run: run?, when: when? })
    }

    fn service(&mut self, name: &str, node: &Node) -> Option<Service> {
        let what = format!("the service `{name}`");
        if node.get("run").is_some() {
            let example = format!("{name}: {{ run: node queue.js, ready: \"http://localhost:4000\" }}");
            return Some(Service::Command { name: name.to_owned(), app: self.app(node, &what, &example)? });
        }
        if node.get("plugin").is_some() {
            let example = format!("{name}: {{ plugin: ./tools/{name}.mjs }}");
            let (mut plugin, mut options) = (None, Map::new());
            for (_, field, value) in self.entries(node, &what, &example) {
                match field {
                    "plugin" => plugin = Some(self.text(value, "`plugin`", &example)?),
                    _ => drop(options.insert(field.to_owned(), value.value(&str::to_owned))),
                }
            }
            return Some(Service::Plugin { name: name.to_owned(), plugin: plugin?, options });
        }
        if let Some(kind) = node.text().and_then(Stocked::find) {
            let Some(usual) = kind.usual else {
                self.wrong(node, format!("{what} needs a version, like `{name}: {{ {}: {} }}`", kind.word, kind.like));
                return None;
            };
            return Some(kind.service(name, usual, Vec::new()));
        }
        let example = format!("{name}: {{ postgres: 17, setup: schema.sql }}");
        let (mut kinds, mut setup) = (Vec::new(), Vec::new());
        for (_, field, value) in self.entries(node, &what, &example) {
            match field {
                "setup" => setup = self.files(value, "`setup`", "setup: schema.sql"),
                kind => {
                    kinds.push((kind.to_owned(), self.text(value, &format!("the version of {kind}"), &format!("{kind}: 17"))?))
                }
            }
        }
        match <[_; 1]>::try_from(kinds) {
            Ok([(kind, version)]) => {
                let Some(stocked) = Stocked::find(&kind) else {
                    let words: Vec<_> = STOCK.iter().map(|kind| kind.word).collect();
                    let own = format!("a plugin of your own goes like `{name}: {{ plugin: ./tools/{name}.mjs }}`");
                    self.wrong(node, format!("there is no service `{kind}`, but {}; {own}", listed(&words)));
                    return None;
                };
                if !setup.is_empty() && stocked.plugin != "database" {
                    self.wrong(node, format!("`setup` is for databases with SQL, and {what} is none"));
                    return None;
                }
                Some(stocked.service(name, &version, setup))
            }
            Err(kinds) => {
                if !node.entries().is_empty() {
                    let names: Vec<_> = kinds.iter().map(|(kind, _)| kind.as_str()).collect();
                    let found = if names.is_empty() { "says no kind".to_owned() } else { format!("has {}", listed(&names)) };
                    self.wrong(node, format!("{what} {found}; it needs exactly one, like `{example}`"));
                }
                None
            }
        }
    }

    fn app(&mut self, node: &Node, what: &str, example: &str) -> Option<App> {
        let fields = self.fields(node, what, &["run", "ready", "within"], example);
        let field = |wanted: &str| fields.iter().find(|(name, _)| *name == wanted).map(|(_, value)| *value);
        let run = field("run").and_then(|value| self.text(value, "`run`", "run: npm run dev"));
        let ready = field("ready").and_then(|value| {
            let ready = self.text(value, "`ready`", "ready: http://localhost:3000")?;
            let is_address = ["http://", "https://"].iter().any(|scheme| ready.len() > scheme.len() && ready.starts_with(scheme));
            if !is_address {
                self.wrong(value, format!("`ready` has to be an address, like `http://localhost:3000`, not `{ready}`"));
            }
            is_address.then_some(ready)
        });
        if !node.entries().is_empty() {
            if field("run").is_none() {
                self.wrong(node, format!("{what} needs `run`, the command that starts it, like `run: npm run dev`"));
            }
            if field("ready").is_none() {
                let help = "the address that answers once it has started, like `ready: http://localhost:3000`";
                self.wrong(node, format!("{what} needs `ready`, {help}"));
            }
        }
        let within = field("within").and_then(|value| {
            let within = value.text().and_then(duration);
            if within.is_none() {
                self.wrong(value, "`within` is how long the start may take, like `within: 90s` or `within: 5m`");
            }
            within
        });
        Some(App { run: run?, ready: ready?, within: within.unwrap_or(60_000) })
    }

    fn secrets(&mut self, node: &Node) -> Vec<String> {
        const HELP: &str = "`secrets` has names only, like `secrets: [STRIPE_TEST_KEY]`. The values come from the environment of whoever starts the run";
        // What stands here may be a secret, so it is not repeated.
        if !node.entries().is_empty() {
            self.wrong(node, format!("{HELP}. If a real value is in this file, take it out and replace it where it is used"));
            return Vec::new();
        }
        let mut names = Vec::new();
        for (node, name) in self.texts(node, "`secrets`", "secrets: [STRIPE_TEST_KEY]") {
            if !is_variable(&name) {
                self.wrong(node, HELP);
            } else if names.contains(&name) {
                self.wrong(node, format!("`{name}` is there twice; keep one of them"));
            } else {
                names.push(name);
            }
        }
        names
    }

    fn needs(&mut self, node: &Node) -> Vec<Need> {
        let example = "needs:\n  \"tests/web/**\": linux\n  \"tests/android/**\": { linux: android }";
        let mut needs = Vec::new();
        for (_, tests, value) in self.entries(node, "`needs`", example) {
            let (system, with) = match value.entries() {
                [(system, with)] => (system.text(), with.text().map(str::to_owned)),
                _ => (value.text(), None),
            };
            match system.and_then(System::read) {
                Some(system) if with.is_some() || value.entries().is_empty() => {
                    needs.push(Need { tests: tests.to_owned(), system, with });
                }
                _ => {
                    let help = "`linux`, `mac` or `windows`, or one of them with what it has to have, like `{ linux: android }`";
                    self.wrong(value, format!("`{tests}` needs {help}"));
                }
            }
        }
        needs
    }
}

const SANDBOX: &[&str] = &["machine", "setup", "services", "app", "env", "secrets"];
const APP: &str = "app:\n  run: npm run dev\n  ready: http://localhost:3000";
const EXAMPLE: &str = "sandbox:\n  setup: { run: npm ci, when: [package-lock.json] }\n  app: { run: npm run dev, ready: \"http://localhost:3000\" }";

/// What there is to know of a service: `{name.url}`. Of a command only the first two.
const PARTS: &[&str] = &["port", "url", "host", "user", "password", "name"];

/// What `{name.port}`, `{name.url}` and the like in a text name.
fn places(text: &str) -> impl Iterator<Item = &str> {
    text.split('{').skip(1).filter_map(|rest| {
        let (inside, _) = rest.split_once('}')?;
        let (name, part) = inside.rsplit_once('.')?;
        PARTS.contains(&part).then_some(name)
    })
}

/// What the plugin of this service has to be asked for, as `{name.management}` in a text.
fn asks(texts: &[impl AsRef<str>], name: &str) -> Vec<String> {
    let start = format!("{{{name}.");
    let all = texts.iter().flat_map(|text| text.as_ref().split(&start).skip(1)).filter_map(|rest| Some(rest.split_once('}')?.0));
    let mut asks: Vec<_> = all.filter(|part| is_variable(part) && !PARTS.contains(part)).map(ToOwned::to_owned).collect();
    asks.sort();
    asks.dedup();
    asks
}

/// The milliseconds of a time such as `90s` or `5m`.
fn duration(text: &str) -> Option<u64> {
    let (number, unit) = text.split_at(text.len().checked_sub(1).filter(|end| text.is_char_boundary(*end))?);
    let unit = match unit {
        "s" => 1000,
        "m" => 60_000,
        _ => return None,
    };
    number.trim().parse::<u64>().ok().filter(|number| *number > 0)?.checked_mul(unit)
}

fn is_variable(name: &str) -> bool {
    !name.starts_with(|first: char| first.is_ascii_digit())
        && !name.is_empty()
        && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

fn indented(text: &str) -> String {
    text.lines().map(|line| format!("      {line}")).collect::<Vec<_>>().join("\n")
}

fn listed(names: &[&str]) -> String {
    let names: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
    match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, others)) => format!("{} and {last}", others.join(", ")),
        None => String::new(),
    }
}

/// The one of `known` that somebody meant who wrote `name`.
fn closest<'k>(name: &str, known: &[&'k str]) -> Option<&'k str> {
    let near = known.iter().map(|known| (distance(&name.to_lowercase(), known), *known)).min()?;
    (near.0 <= name.len().max(3) / 3).then_some(near.1)
}

/// How many letters have to change to make one word of the other.
fn distance(one: &str, other: &str) -> usize {
    let other: Vec<char> = other.chars().collect();
    let mut row: Vec<usize> = (0..=other.len()).collect();
    for (index, letter) in one.chars().enumerate() {
        let mut before = std::mem::replace(&mut row[0], index + 1);
        for (at, wanted) in other.iter().enumerate() {
            let changed = before + usize::from(letter != *wanted);
            before = row[at + 1];
            row[at + 1] = changed.min(before + 1).min(row[at] + 1);
        }
    }
    row[other.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project with a lock file and a schema.
    fn project(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("everytest-recipe-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for file in ["package-lock.json", "schema.sql"] {
            fs::write(folder.join(file), "").unwrap();
        }
        folder
    }

    fn problems(name: &str, text: &str) -> Vec<String> {
        let folder = project(name);
        let problems = read(text, &folder).unwrap_err();
        fs::remove_dir_all(folder).unwrap();
        problems.into_iter().map(|(line, problem)| format!("{line}: {problem}")).collect()
    }

    #[test]
    fn reads_what_a_run_needs() {
        let folder = project("all");
        let text = r#"
sandbox:
  machine: { plugin: vm, memory: 4096, network: [example.com], may-leave: "5" }
  setup:
    run: npm ci
    when: [package-lock.json]
  services:
    db: { postgres: 17, setup: schema.sql }
    queue: { run: node queue.js, ready: "http://localhost:4000" }
  app:
    run: npm run dev
    ready: http://localhost:3000
  env: { LOG_LEVEL: debug, EMPTY: "" }
  secrets: [STRIPE_TEST_KEY]
needs:
  "tests/web/**": linux
  "tests/android/**": { linux: android }
"#;
        let app = |run: &str, ready: &str| App { run: run.to_owned(), ready: ready.to_owned(), within: 60_000 };
        let expected = Recipe {
            folder: folder.clone(),
            machine: Some(Machine {
                plugin: "vm".to_owned(),
                options: serde_json::from_str(r#"{ "memory": 4096, "network": ["example.com"], "may-leave": "5" }"#).unwrap(),
            }),
            setup: vec![Setup { run: "npm ci".to_owned(), when: When::Changed(vec!["package-lock.json".to_owned()]) }],
            services: vec![
                Service::Plugin {
                    name: "db".to_owned(),
                    plugin: "database".to_owned(),
                    options: serde_json::from_str(r#"{ "server": "postgres:17", "setup": ["schema.sql"] }"#).unwrap(),
                },
                Service::Command { name: "queue".to_owned(), app: app("node queue.js", "http://localhost:4000") },
            ],
            app: Some(app("npm run dev", "http://localhost:3000")),
            env: vec![("LOG_LEVEL".to_owned(), "debug".to_owned()), ("EMPTY".to_owned(), String::new())],
            secrets: vec!["STRIPE_TEST_KEY".to_owned()],
            needs: vec![
                Need { tests: "tests/web/**".to_owned(), system: System::Linux, with: None },
                Need { tests: "tests/android/**".to_owned(), system: System::Linux, with: Some("android".to_owned()) },
            ],
        };
        assert_eq!(read(text, &folder).unwrap(), expected);
        let short = read("sandbox: { machine: vm }", &folder).unwrap();
        assert_eq!(short.machine, Some(Machine { plugin: "vm".to_owned(), options: Map::new() }));
        assert_eq!(read("", &folder).unwrap(), Recipe { folder: folder.clone(), ..Recipe::default() });
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn says_all_that_is_wrong_with_its_line_and_what_to_write() {
        let found = problems(
            "wrong",
            "sandbox:\n  setup: { run: npm ci, when: [yarn.lock, ../up] }\n  app:\n    run: npm start\n    redy: http://localhost:3000\n  \
             services:\n    db: { setup: schema.sql }\nneeds:\n  \"a/**\": lunix\nsetup: { run: x }\n",
        );
        assert_eq!(
            found,
            [
                "2: there is no file yarn.lock next to everytest.yml",
                "2: ../up is outside of the project; name a file as seen from everytest.yml",
                "4: `app` needs `ready`, the address that answers once it has started, like `ready: http://localhost:3000`",
                "5: `redy` means nothing in `app`; did you mean `ready`?",
                "7: the service `db` says no kind; it needs exactly one, like `db: { postgres: 17, setup: schema.sql }`",
                "9: `a/**` needs `linux`, `mac` or `windows`, or one of them with what it has to have, like `{ linux: android }`",
                "10: `setup` means nothing in everytest.yml; `setup` belongs under `sandbox:`",
            ]
        );
    }

    #[test]
    fn asks_for_what_is_missing() {
        assert_eq!(
            problems("when", "sandbox:\n  setup: { run: npm ci }")[0].split(',').next().unwrap(),
            "2: `setup` needs `when`"
        );
        assert!(problems("text", "sandbox:\n  setup: npm ci")[0].starts_with("2: `setup` has to be like\n\n      setup:\n"));
        assert!(problems("ready", "sandbox:\n  app: { run: x, ready: 3000 }")[0].contains("not `3000`"));
        assert_eq!(problems("twice", "sandbox:\n  env: { A: 1, A: 2 }"), ["2: `A` is there twice; keep one of them"]);
        assert!(problems("machine", "sandbox:\n  machine: { memory: 4096 }")[0].starts_with("2: `machine` needs `plugin`"));
        assert!(problems("from", "sandbox:\n  machine: { plugin: vm, from: a }")[0].contains("take it out"));
        assert!(problems("syntax", "sandbox:\n  app: { run: x\n")[0].contains(": "));
    }

    #[test]
    fn knows_what_is_started_and_how_long_that_may_take() {
        let folder = project("within");
        let app = |within: &str| read(&format!("sandbox:\n  app: {{ run: x, ready: \"http://a\", within: {within} }}"), &folder);
        assert_eq!(app("90s").unwrap().app.unwrap().within, 90_000);
        assert_eq!(app("5m").unwrap().app.unwrap().within, 300_000);
        for wrong in ["90", "0s", "s", "soon", "5é"] {
            assert!(app(wrong).unwrap_err()[0].1.contains("within: 90s"), "{wrong}");
        }
        fs::remove_dir_all(&folder).unwrap();
        let found = problems("places", "sandbox:\n  app: { run: x, ready: \"http://a\" }\n  env: { A: \"{app.url} {api.url}\" }");
        assert_eq!(found, ["2: `{app.url} {api.url}` means the address of `api`, which is not started; there is `app`"]);
    }

    #[test]
    fn knows_the_services_that_come_along_and_those_of_a_project() {
        let folder = project("services");
        let served = |line: &str| {
            let Service::Plugin { plugin, options, .. } = read(&format!("sandbox:\n  services:\n    x: {line}"), &folder)
                .map_err(|found| found[0].1.clone())?
                .services
                .remove(0)
            else {
                panic!("{line} is a command")
            };
            Ok::<_, String>(format!("{plugin} {}", serde_json::Value::Object(options)))
        };
        for (line, expected) in [
            ("{ mysql: 8.0 }", r#"database {"server":"mysql:8.0"}"#),
            ("{ postgres: \"pgvector/pgvector:pg17\" }", r#"database {"server":"pgvector/pgvector:pg17"}"#),
            ("{ mongodb: 8 }", r#"mongodb {"server":"mongo:8"}"#),
            ("{ kafka: 3.9.1 }", r#"kafka {"server":"apache/kafka:3.9.1"}"#),
            ("s3", r#"s3 {"server":"versity/versitygw:v1.12.0"}"#),
            ("{ plugin: ./tools/x.mjs, size: 3 }", r#"./tools/x.mjs {"size":3}"#),
        ] {
            assert_eq!(served(line).unwrap(), expected);
        }
        assert!(served("redis").unwrap_err().contains("needs a version, like `x: { redis: 8 }`"));
        assert!(served("{ postgre: 17 }").unwrap_err().starts_with("there is no service `postgre`, but `postgres`, "));
        assert!(served("{ redis: 8, setup: schema.sql }").unwrap_err().contains("for databases with SQL"));
        fs::remove_dir_all(&folder).unwrap();
        let found = problems(
            "served",
            "sandbox:\n  services: { db: { postgres: 17 } }\n  app: { run: x, ready: \"http://a\" }\n  \
             setup: { run: \"migrate {db.url}\", when: schema.sql }\n  env: { A: \"{app.password} {db.password}\" }",
        );
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].contains("there is no `{app.password}`"));
        assert!(found[1].contains("so it needs `when: always`"));
    }

    #[test]
    fn asks_a_plugin_for_what_is_not_in_its_address() {
        let recipe = "sandbox:\n  services: { q: { rabbitmq: 4 }, log: { kafka: 3 } }\n  app: { run: \"x {q.management}\", ready: \"http://a\" }\n  \
                      env: { A: \"{q.url} {q.stats} {q.management} {other.thing} {q.a b}\" }";
        let folder = project("asks");
        let services = read(recipe, &folder).unwrap().ground().services;
        assert_eq!(
            services.iter().map(|service| service.asks.clone()).collect::<Vec<_>>(),
            [vec!["management", "stats"], vec![]]
        );
        fs::remove_dir_all(&folder).unwrap();
        let found = problems("asks-app", "sandbox:\n  app: { run: \"x {app.management}\", ready: \"http://a\" }");
        assert!(found[0].contains("there is no `{app.management}`"), "{found:?}");
    }

    #[test]
    fn never_repeats_what_may_be_a_secret() {
        for text in
            ["sandbox:\n  secrets: { KEY: hunter2 }", "sandbox:\n  secrets: [KEY=hunter2]", "sandbox:\n  secrets: [KEY: hunter2]"]
        {
            let found = problems("secret", text).join("\n");
            assert!(found.starts_with("2: ") && !found.contains("hunter2"), "{found}");
        }
    }
}
