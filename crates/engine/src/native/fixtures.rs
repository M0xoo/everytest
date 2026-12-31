//! Fixtures: values tests ask for by name, set up on demand and torn down in reverse.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use everytest_language::Name;
use everytest_protocol::phase;
use indexmap::IndexMap;
use tokio::{sync::oneshot, task::JoinHandle};

use super::{
    World, artifacts,
    browser::Context,
    interpret::{call_and_wait, wanted_fixtures},
    launched::BrowserType,
    plugin::{self, Connection},
    request::{self, RequestFactory, Requests},
    settings, steps,
    value::{Fields, Flow, Local, Stop, Value},
};
use crate::{
    plugins::{self, Need},
    worker::BROWSER,
};

/// Options that change how tests run or what a page sees.
pub const OPTIONS: &[&str] = &[
    "acceptDownloads",
    "actionTimeout",
    "baseURL",
    "browserName",
    "bypassCSP",
    "colorScheme",
    "contrast",
    "defaultBrowserType",
    "deviceScaleFactor",
    "extraHTTPHeaders",
    "forcedColors",
    "geolocation",
    "hasTouch",
    "httpCredentials",
    "ignoreHTTPSErrors",
    "isMobile",
    "isolate",
    "javaScriptEnabled",
    "locale",
    "navigationTimeout",
    "offline",
    "permissions",
    "proxy",
    "reducedMotion",
    "screen",
    "serviceWorkers",
    "storageState",
    "testIdAttribute",
    "timezoneId",
    "userAgent",
    "viewport",
];

/// Options that say which browser it is.
const LAUNCH_OPTIONS: &[&str] = &["channel", "headless", "launchOptions"];

/// Options about what a test leaves behind.
const ARTIFACT_OPTIONS: &[&str] = &["screenshot", "trace", "video"];

/// Options for the context as a whole, for which there is no option of their own, or that is not set.
const CONTEXT_OPTIONS: &str = "contextOptions";

/// Options that change what a page sees, which are not built yet. Ignoring one would test something else.
pub const UNSUPPORTED_OPTIONS: &[&str] = &["clientCertificates"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Test,
    Worker,
}

#[derive(Clone)]
enum Source {
    Value(Value),
    Context,
    Page,
    /// Requests of their own.
    Request,
    Browser,
    Playwright,
    Plugin,
}

pub struct Definition {
    name: Name,
    source: Source,
    /// What a fixture that asks for its own name gets.
    previous: Option<Rc<Definition>>,
    scope: Scope,
    is_auto: bool,
    is_option: bool,
    /// How long it may take to set up, and to tear down, if that is not the test's time. Zero is no limit.
    timeout: Option<Duration>,
    needs: Vec<Name>,
}

/// The fixtures visible to a test, by name.
pub type Table = Rc<Fixtures>;

/// Options that are the same for all tests of a worker, in Playwright.
const WORKER_OPTIONS: &[&str] = &[
    "browserName",
    "channel",
    "connectOptions",
    "defaultBrowserType",
    "headless",
    "launchOptions",
    "screenshot",
    "trace",
    "video",
];

/// Whether all of these are the same for all tests of a worker.
pub fn are_shared(table: &Table, names: &[Name]) -> bool {
    let is_shared = |name: &Name, item: &Definition| item.scope == Scope::Worker || WORKER_OPTIONS.contains(&&**name);
    names.iter().all(|name| table.get(name).is_some_and(|item| is_shared(name, item)))
}

/// Tables made so far. The same layers give the same definitions, which is how tests share worker fixtures.
#[derive(Default)]
pub struct Tables {
    built_in: Option<Table>,
    /// What names the browser of a device, by its name.
    browsers: HashMap<Name, Value>,
    extended: HashMap<(usize, usize, Kind), (Table, Value, Table)>,
}

/// Where a layer of fixtures comes from.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    /// `test.extend()`, with the address of the config that sets the options it declares.
    Extend(usize),
    /// `test.use()`.
    Use,
    /// Values of the config for options that are there already.
    Config,
    /// Values of the config that nothing asks for.
    Rest,
}

fn built_in() -> Table {
    let definition = |name: &str, source, is_option, needs: &[&str]| {
        // These are nobody's own.
        let is_shared = matches!(source, Source::Browser | Source::Playwright);
        let scope = if is_shared { Scope::Worker } else { Scope::Test };
        let needs = needs.iter().map(|name| Name::from(*name)).collect();
        let name = Name::from(name);
        (
            Arc::clone(&name),
            Rc::new(Definition { name, source, previous: None, scope, is_auto: false, is_option, timeout: None, needs }),
        )
    };
    let options = OPTIONS.iter().chain(LAUNCH_OPTIONS).chain(ARTIFACT_OPTIONS).chain([&CONTEXT_OPTIONS]).map(|name| {
        let value = match *name {
            "isolate" => true.into(),
            "browserName" | "defaultBrowserType" => "chromium".into(),
            "locale" => "en-US".into(),
            "viewport" => Value::from_json(&serde_json::json!({ "width": 1280, "height": 720 })),
            _ => Value::Undefined,
        };
        definition(name, Source::Value(value), true, &[])
    });
    let mut table: IndexMap<_, _> = options.collect();
    let for_context: Vec<_> = OPTIONS.iter().copied().chain([CONTEXT_OPTIONS, "video"]).collect();
    table.extend([
        definition("context", Source::Context, false, &for_context),
        definition("page", Source::Page, false, &["context"]),
        definition("request", Source::Request, false, request::OPTIONS),
        definition("browser", Source::Browser, false, &[]),
        definition("playwright", Source::Playwright, false, &[]),
    ]);
    Rc::new(table)
}

/// Splits `[value, { option: true }]` into its parts.
fn declared(value: &Value) -> (Value, Value) {
    const SETTINGS: [&str; 6] = ["option", "auto", "scope", "timeout", "title", "box"];
    if let Value::List(list) = value
        && let [value, settings @ Value::Object(object)] = &list.borrow()[..]
        && SETTINGS.iter().any(|name| object.fields.borrow().contains_key(*name))
    {
        return (value.clone(), settings.clone());
    }
    (value.clone(), Value::Undefined)
}

fn define(name: &Name, value: &Value, previous: Option<&Rc<Definition>>) -> Flow<Definition> {
    let (value, settings) = declared(value);
    let flag = |name: &str, inherited: Option<bool>| match settings.field(name) {
        Value::Undefined => inherited.unwrap_or(false),
        given => given.is_true(),
    };
    let scope = match settings.field("scope") {
        Value::Text(scope) if &*scope == "worker" => Scope::Worker,
        Value::Undefined => previous.map_or(Scope::Test, |previous| previous.scope),
        _ => Scope::Test,
    };
    let timeout = match &settings {
        Value::Undefined => previous.and_then(|previous| previous.timeout),
        given => given.field("timeout").as_number().map(|limit| Duration::from_secs_f64(limit.max(0.0) / 1000.0)),
    };
    Ok(Definition {
        name: Arc::clone(name),
        timeout,
        needs: wanted_fixtures(&value)?,
        source: Source::Value(value),
        previous: previous.cloned(),
        scope,
        is_auto: flag("auto", previous.map(|previous| previous.is_auto)),
        is_option: flag("option", previous.map(|previous| previous.is_option)),
    })
}

fn address<T: ?Sized>(shared: &Rc<T>) -> usize {
    Rc::as_ptr(shared).cast::<()>().addr()
}

impl Tables {
    /// `table` with one more layer on top. The same layers give the same table.
    fn extend(
        &mut self,
        table: &Table,
        layer: &Value,
        kind: Kind,
        add: impl Fn(&mut Fixtures, &Name, &Value) -> Flow<()>,
    ) -> Flow<Table> {
        let Value::Object(object) = layer else { return Err(Stop::gap("fixtures that are not an object")) };
        let key = (address(table), address(object), kind);
        if let Some((_, _, known)) = self.extended.get(&key) {
            return Ok(Rc::clone(known));
        }
        let mut next = (**table).clone();
        for (name, value) in &*object.fields.borrow() {
            add(&mut next, name, value)?;
        }
        let next = Rc::new(next);
        if matches!(kind, Kind::Extend(_) | Kind::Use) {
            for name in object.fields.borrow().keys() {
                check(&next[name], &next, &mut Vec::new())?;
            }
        }
        // Keeping what it was made from keeps their addresses from being used again.
        self.extended.insert(key, (Rc::clone(table), layer.clone(), Rc::clone(&next)));
        Ok(next)
    }

    /// Later layers wrap earlier ones, and suites have the last word. The config sets an option where that is declared, so
    /// fixtures that build on the option get what the config says.
    pub fn resolve(&mut self, layers: &[Value], project: &Value, uses: &[Value]) -> Flow<Table> {
        let Value::Object(config) = project else { return Err(Stop::gap("options that are not an object")) };
        let mut table = Rc::clone(self.built_in.get_or_insert_with(built_in));
        table = self.extend(&table, project, Kind::Config, |table, name, value| {
            if known(table, name).is_some_and(|known| known.is_option) { set(table, name, value) } else { Ok(()) }
        })?;
        for layer in layers {
            table = self.extend(&table, layer, Kind::Extend(address(config)), |table, name, value| {
                declare(table, name, value)?;
                let configured = project.field(name);
                if declared(value).1.field("option").is_true() {
                    return set(table, name, &configured);
                }
                if table[name].is_option || matches!(configured, Value::Undefined) {
                    return Ok(());
                }
                Err(Stop::error(format!(
                    "the config sets the \"{name}\" fixture, but only options can be set there: declare it with {{ option: true }}"
                )))
            })?;
        }
        table = self.extend(&table, project, Kind::Rest, |table, name, value| {
            if known(table, name).is_none() { set(table, name, value) } else { Ok(()) }
        })?;
        for layer in uses {
            table = self.extend(&table, layer, Kind::Use, declare)?;
        }
        let is_named = table.get("browserName").is_none_or(|browser| browser.previous.is_some());
        if let Value::Text(browser) = Pool::option(&table, "defaultBrowserType")
            && !is_named
        {
            let named = || Value::object(Fields::from_iter([("browserName".into(), Value::Text(Arc::clone(&browser)))]));
            let layer = self.browsers.entry(Arc::clone(&browser)).or_insert_with(named).clone();
            table = self.extend(&table, &layer, Kind::Use, declare)?;
        }
        Ok(table)
    }
}

type Fixtures = IndexMap<Name, Rc<Definition>>;

fn known(table: &Fixtures, name: &str) -> Option<Rc<Definition>> {
    table.get(name).cloned().or_else(|| from_plugin(name))
}

fn declare(table: &mut Fixtures, name: &Name, value: &Value) -> Flow<()> {
    let definition = define(name, value, known(table, name).as_ref())?;
    table.insert(Arc::clone(name), Rc::new(definition));
    Ok(())
}

/// Gives an option what the config says for it, if it says something.
fn set(table: &mut Fixtures, name: &Name, value: &Value) -> Flow<()> {
    if !matches!(value, Value::Undefined) {
        let option = define(name, &Value::Undefined, known(table, name).as_ref())?;
        table.insert(Arc::clone(name), Rc::new(Definition { source: Source::Value(value.clone()), is_option: true, ..option }));
    }
    Ok(())
}

/// Fails for a fixture that cannot be set up before itself.
fn check(item: &Rc<Definition>, table: &Table, above: &mut Vec<Rc<Definition>>) -> Flow<()> {
    if let Some(start) = above.iter().position(|other| Rc::ptr_eq(other, item)) {
        let circle: Vec<_> = above[start..].iter().chain([item]).map(|item| format!("\"{}\"", item.name)).collect();
        return Err(Stop::error(format!("the fixtures {} form a dependency cycle", circle.join(" -> "))));
    }
    above.push(Rc::clone(item));
    let options = matches!(item.source, Source::Plugin).then(|| plugin::option_of(&item.name));
    for name in item.needs.iter().chain(&options) {
        match &item.previous {
            Some(previous) if *name == item.name => check(previous, table, above)?,
            None if *name == item.name => {
                let what = "references itself, but does not have a base implementation";
                return Err(Stop::error(format!("the \"{name}\" fixture {what}")));
            }
            // What is not there is for the test to tell.
            _ => find(table, name).map_or(Ok(()), |needed| check(&needed, table, above))?,
        }
    }
    above.pop();
    Ok(())
}

/// Which life fixtures share: a test's, a `beforeAll` or `afterAll` hook's, or a worker's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Life {
    Test,
    Hook,
    Worker,
}

enum Ending {
    /// A fixture function that waits inside of `use()`.
    Function {
        release: oneshot::Sender<()>,
        finished: JoinHandle<Flow<()>>,
    },
    Context(Rc<Context>),
    Connection(Rc<Connection>),
    None,
}

struct Live {
    definition: Rc<Definition>,
    /// What a worker fixture was made from, so that files with other options do not share it.
    sources: Vec<Value>,
    value: Value,
    ending: Ending,
}

/// Live fixtures, in the order they were set up.
pub struct Pool {
    life: Life,
    parent: Option<Rc<Pool>>,
    live: RefCell<Vec<Live>>,
}

impl Pool {
    pub fn new(life: Life, parent: Option<Rc<Pool>>) -> Rc<Self> {
        Rc::new(Self { life, parent, live: RefCell::default() })
    }

    /// The fixtures called `names`, as the object a test function gets.
    pub async fn values(self: &Rc<Self>, world: &Rc<World>, names: &[Name], table: &Table, info: &Value) -> Flow<Value> {
        let mut values = Fields::new();
        for name in names {
            let definition = &find(table, name)?;
            values.insert(Arc::clone(name), self.get(world, definition, table, info).await?);
        }
        Ok(Value::object(values))
    }

    /// Calls a function with the fixtures it asks for.
    pub async fn call(self: &Rc<Self>, world: &Rc<World>, function: &Value, table: &Table, info: &Value) -> Flow<Value> {
        let values = self.values(world, &wanted_fixtures(function)?, table, info).await?;
        call_and_wait(world, function, vec![values, info.clone()]).await
    }

    pub async fn set_up_automatic(self: &Rc<Self>, world: &Rc<World>, table: &Table, info: &Value) -> Flow<()> {
        let names: Vec<_> =
            table.values().filter(|definition| definition.is_auto).map(|definition| Arc::clone(&definition.name)).collect();
        self.values(world, &names, table, info).await.map(drop)
    }

    /// One option, without setting anything up.
    pub fn option(table: &Table, name: &str) -> Value {
        match table.get(name).map(|definition| &definition.source) {
            Some(Source::Value(value)) if !value.is_function() => value.clone(),
            _ => Value::Undefined,
        }
    }

    fn get<'a>(
        self: &'a Rc<Self>,
        world: &'a Rc<World>,
        item: &'a Rc<Definition>,
        table: &'a Table,
        info: &'a Value,
    ) -> Local2<'a, Flow<Value>> {
        Box::pin(async move {
            if let (Scope::Worker, Some(parent)) = (item.scope, &self.parent) {
                return parent.get(world, item, table, info).await;
            }
            if let Source::Value(value) = &item.source
                && !value.is_function()
            {
                return Ok(value.clone());
            }
            let sources = if self.life == Life::Worker { sources(item, table)? } else { Vec::new() };
            let is_same = |live: &&Live| {
                Rc::ptr_eq(&live.definition, item)
                    && live.sources.len() == sources.len()
                    && live.sources.iter().zip(&sources).all(|(a, b)| a.is_identical(b))
            };
            if let Some(live) = self.live.borrow().iter().find(is_same) {
                return Ok(live.value.clone());
            }
            let belongs_to_test = item.scope == Scope::Test && self.life == Life::Worker;
            if belongs_to_test || (&*item.name == "context" && self.life == Life::Hook) {
                return Err(Stop::error(format!("the \"{}\" fixture belongs to a test and cannot be used here", item.name)));
            }

            let mut needs = Fields::new();
            for name in &item.needs {
                // A fixture that asks for its own name gets the one it replaces.
                let needed = match &item.previous {
                    Some(previous) if *name == item.name => previous,
                    _ => &find(table, name)?,
                };
                needs.insert(Arc::clone(name), self.get(world, needed, table, info).await?);
            }
            let test = world.test();
            let is_setting_up = |name| {
                if let Some(test) = &test {
                    test.setting_up.replace(name);
                }
            };
            is_setting_up(Some(Arc::clone(&item.name)));
            let (value, ending) = match &item.source {
                Source::Context => {
                    let mut options = needs;
                    let more = options.shift_remove(CONTEXT_OPTIONS).unwrap_or_default();
                    add_context_options(&mut options, table, &more);
                    let video = options.shift_remove("video").unwrap_or_default();
                    artifacts::film(world, &video, &mut options);
                    let context = Context::open(&world.browser(), world, options, false).await?;
                    (Value::Host(Rc::clone(&context) as _), Ending::Context(context))
                }
                Source::Page => {
                    let Some(context) = needs.get("context").and_then(Value::as_host::<Context>) else {
                        return Err(Stop::gap("a page from a context of another kind"));
                    };
                    (Value::Host(context.new_page(world).await?), Ending::None)
                }
                Source::Request => (Requests::open(world, needs)?, Ending::None),
                Source::Plugin => {
                    let options = match table.get(&plugin::option_of(&item.name)) {
                        Some(options) => self.get(world, options, table, info).await?,
                        None => Value::Undefined,
                    };
                    let (connection, subject) = Connection::open(world, &item.name, &options).await?;
                    (subject, Ending::Connection(connection))
                }
                Source::Browser => (Value::Host(world.browser() as _), Ending::None),
                Source::Playwright => {
                    let factory = [
                        (Name::from("request"), Value::Host(Rc::new(RequestFactory)) as Value),
                        ("devices".into(), Value::clone(&world.devices)),
                    ];
                    (Value::object(factory.into_iter().chain(BrowserType::all()).collect()), Ending::None)
                }
                Source::Value(function) => {
                    let shown = of_fixture(&item.name);
                    let work = run(world, &item.name, function, Value::object(needs), info);
                    let work = steps::spend(world, phase::CODE, Some(&shown), work);
                    let of_worker = || world.project.borrow().as_ref().map(|project| project.timeout);
                    let own = item.timeout.or_else(|| of_worker().filter(|_| item.scope == Scope::Worker));
                    match (&test, own) {
                        (Some(test), Some(limit)) => test.apart(Name::clone(&item.name), limit, work).await?,
                        _ => work.await?,
                    }
                }
            };
            is_setting_up(None);
            self.live.borrow_mut().push(Live { definition: Rc::clone(item), sources, value: value.clone(), ending });
            Ok(value)
        })
    }

    /// Tears everything down, newest first, and answers what went wrong.
    pub async fn tear_down(&self, world: &Rc<World>) -> Vec<Stop> {
        let mut errors = Vec::new();
        loop {
            let Some(live) = self.live.borrow_mut().pop() else { return errors };
            let ended = match live.ending {
                Ending::Function { release, finished } => {
                    let _ = release.send(());
                    let test = world.test().filter(|_| self.life == Life::Test);
                    let general = || test.map_or_else(|| world.general_limit(), |test| test.limit());
                    let time = live.definition.timeout.unwrap_or_else(general);
                    let name = Name::clone(&live.definition.name);
                    let shown = of_fixture(&name);
                    let exceeded = move |time: Duration| {
                        format!("Fixture \"{name}\" timeout of {}ms exceeded during teardown", time.as_millis())
                    };
                    let ended = async { finished.await.unwrap_or(Ok(())) };
                    let ended = steps::spend(world, phase::CODE, Some(&shown), ended);
                    steps::within(world, time, exceeded, ended).await
                }
                Ending::Context(context) => {
                    world.line.doing("Closing the pages".to_owned(), None);
                    artifacts::close(world, &context).await
                }
                Ending::Connection(connection) => {
                    world.line.doing("Closing what the test used".to_owned(), None);
                    connection.close(world).await
                }
                Ending::None => Ok(()),
            };
            errors.extend(ended.err());
        }
    }
}

/// Adds what `contextOptions` says to options nobody set.
pub fn add_context_options(options: &mut Fields, table: &Table, more: &Value) {
    let Value::Object(more) = more else { return };
    for (name, value) in &*more.fields.borrow() {
        if table.get(name).is_none_or(|definition| definition.previous.is_none()) {
            options.insert(Arc::clone(name), value.clone());
        }
    }
}

/// The browser that the pages of a test are of, which is also the name of the plugin that drives it.
pub fn browser_of(table: &Table) -> Name {
    Pool::option(table, "browserName").as_text().map_or_else(|| BROWSER.into(), Arc::clone)
}

type Local2<'a, T> = std::pin::Pin<Box<dyn Future<Output = T> + 'a>>;

/// The plugins that fixtures cannot be set up without.
pub fn plugins(table: &Table, names: &[Name]) -> Flow<BTreeSet<Need>> {
    fn add(definition: &Rc<Definition>, table: &Table, browser: &Name, seen: &mut HashSet<usize>, plugins: &mut BTreeSet<Name>) {
        if !seen.insert(address(definition)) {
            return;
        }
        match definition.source {
            Source::Context | Source::Page | Source::Browser => drop(plugins.insert(browser.clone())),
            Source::Plugin => {
                plugins.insert(definition.name.clone());
                table
                    .get(&plugin::option_of(&definition.name))
                    .iter()
                    .for_each(|options| add(options, table, browser, seen, plugins));
            }
            Source::Value(_) | Source::Request | Source::Playwright => {}
        }
        for name in &definition.needs {
            let needed = match &definition.previous {
                Some(previous) if *name == definition.name => Some(Rc::clone(previous)),
                _ => find(table, name).ok(),
            };
            needed.iter().for_each(|needed| add(needed, table, browser, seen, plugins));
        }
    }
    let browser = browser_of(table);
    let (mut seen, mut plugins) = (HashSet::new(), BTreeSet::new());
    let automatic = table.values().filter(|definition| definition.is_auto).cloned();
    for definition in names.iter().filter_map(|name| find(table, name).ok()).chain(automatic) {
        add(&definition, table, &browser, &mut seen, &mut plugins);
    }
    let need = |plugin: Name| {
        let is_browser = plugin == browser;
        let launch = if is_browser { settings::launch(|name| Pool::option(table, name))? } else { None };
        let config = launch.map(|launch| serde_json::json!({ "launch": launch }).to_string());
        Ok(Need { plugin: plugin.to_string(), config })
    };
    plugins.into_iter().map(need).collect()
}

fn of_fixture(name: &str) -> String {
    format!("fixture \"{name}\"")
}

fn find(table: &Table, name: &str) -> Flow<Rc<Definition>> {
    known(table, name).ok_or_else(|| match plugins::not_here_yet(name) {
        Some(why) => Stop::error(why),
        None => Stop::error(format!("unknown fixture \"{name}\", and there is no plugin everytest-{name}")),
    })
}

thread_local! {
    /// Fixtures are the same when their definition is.
    static FROM_PLUGINS: RefCell<HashMap<Name, Rc<Definition>>> = RefCell::default();
}

/// Every plugin is a fixture, and what sets it up is an option, unless a test means another one by its name.
fn from_plugin(name: &str) -> Option<Rc<Definition>> {
    FROM_PLUGINS.with_borrow_mut(|known| {
        if known.contains_key(name) {
            return known.get(name).cloned();
        }
        let is_option = plugin::with_option(name).is_some_and(plugin::exists);
        if is_option || plugin::exists(name) {
            let source = if is_option { Source::Value(Value::Undefined) } else { Source::Plugin };
            let (name, scope) = (Name::from(name), Scope::Test);
            let definition = Definition {
                name: Arc::clone(&name),
                source,
                previous: None,
                scope,
                is_auto: false,
                timeout: None,
                is_option,
                needs: Vec::new(),
            };
            known.insert(name, Rc::new(definition));
        }
        known.get(name).cloned()
    })
}

fn sources(item: &Rc<Definition>, table: &Table) -> Flow<Vec<Value>> {
    let Source::Value(value) = &item.source else { return Ok(Vec::new()) };
    let mut all = vec![value.clone()];
    for name in &item.needs {
        let needed = match &item.previous {
            Some(previous) if *name == item.name => previous,
            _ => &find(table, name)?,
        };
        all.extend(sources(needed, table)?);
    }
    Ok(all)
}

/// Runs a fixture function up to where it calls `use(value)`, and leaves it waiting there.
async fn run(world: &Rc<World>, name: &Name, function: &Value, needs: Value, info: &Value) -> Flow<(Value, Ending)> {
    let (ready, is_ready) = oneshot::channel::<Value>();
    let (release, released) = oneshot::channel::<()>();
    let begin = RefCell::new(Some((ready, released)));
    let hand_over = Value::native("use", move |_, arguments| -> Local<Flow<Value>> {
        let begun = begin.borrow_mut().take();
        Box::pin(async move {
            let Some((ready, released)) = begun else { return Err(Stop::error("use() can only be called once")) };
            let _ = ready.send(arguments.into_iter().next().unwrap_or_default());
            let _ = released.await;
            Ok(Value::Undefined)
        })
    });
    let (world, function, info) = (Rc::clone(world), function.clone(), info.clone());
    let mut finished =
        steps::spawn(async move { call_and_wait(&world, &function, vec![needs, hand_over, info]).await.map(drop) });
    tokio::select! {
        biased;
        Ok(value) = is_ready => Ok((value, Ending::Function { release, finished })),
        // Its closures may keep `use` for good, so only its end tells that it was never called.
        ended = &mut finished => {
            ended.unwrap_or(Ok(()))?;
            Err(Stop::error(format!("the \"{name}\" fixture never called use()")))
        }
    }
}
