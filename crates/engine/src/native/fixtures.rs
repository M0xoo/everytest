//! Fixtures: values tests ask for by name, set up on demand and torn down in reverse.

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use everytest_language::Name;
use indexmap::IndexMap;
use tokio::{sync::oneshot, task::JoinHandle};

use super::{
    World,
    browser::Context,
    interpret::{call_and_wait, wanted_fixtures},
    request::{self, RequestFactory, Requests},
    steps,
    value::{Fields, Flow, Local, Stop, Value},
};

/// Options that change how tests run or what a page sees.
pub const OPTIONS: &[&str] = &[
    "actionTimeout",
    "baseURL",
    "browserName",
    "defaultBrowserType",
    "deviceScaleFactor",
    "extraHTTPHeaders",
    "httpCredentials",
    "ignoreHTTPSErrors",
    "isMobile",
    "isolate",
    "navigationTimeout",
    "storageState",
    "testIdAttribute",
    "userAgent",
    "viewport",
];

/// Options that change nothing a test can see: our own timeline is always recorded, and there is one browser.
pub const HARMLESS_OPTIONS: &[&str] =
    &["channel", "contextOptions", "hasTouch", "headless", "launchOptions", "screenshot", "trace", "video"];

/// Options that change what a page sees, which are not built yet. Ignoring one would test something else.
pub const UNSUPPORTED_OPTIONS: &[&str] = &[
    "acceptDownloads",
    "bypassCSP",
    "clientCertificates",
    "colorScheme",
    "geolocation",
    "javaScriptEnabled",
    "locale",
    "offline",
    "permissions",
    "proxy",
    "timezoneId",
];

/// Fixtures of Playwright that are not built yet.
const MISSING: &[&str] = &["browser"];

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
    Playwright,
}

pub struct Definition {
    name: Name,
    source: Source,
    /// What a fixture that asks for its own name gets.
    previous: Option<Rc<Definition>>,
    scope: Scope,
    is_auto: bool,
    is_option: bool,
    needs: Vec<Name>,
}

/// The fixtures visible to a test, by name.
pub type Table = Rc<IndexMap<Name, Rc<Definition>>>;

/// Tables made so far. The same layers give the same definitions, which is how tests share worker fixtures.
#[derive(Default)]
pub struct Tables {
    built_in: Option<Table>,
    extended: HashMap<(usize, usize, bool), (Table, Value, Table)>,
}

fn built_in() -> Table {
    let definition = |name: &str, source, is_option, needs: &[&str]| {
        let needs = needs.iter().map(|name| Name::from(*name)).collect();
        let name = Name::from(name);
        (
            Arc::clone(&name),
            Rc::new(Definition { name, source, previous: None, scope: Scope::Test, is_auto: false, is_option, needs }),
        )
    };
    let options = OPTIONS.iter().chain(HARMLESS_OPTIONS).map(|name| {
        let value = match *name {
            "isolate" => true.into(),
            "browserName" | "defaultBrowserType" => "chromium".into(),
            "viewport" => Value::from_json(&serde_json::json!({ "width": 1280, "height": 720 })),
            _ => Value::Undefined,
        };
        definition(name, Source::Value(value), true, &[])
    });
    let mut table: IndexMap<_, _> = options.collect();
    table.extend([
        definition("context", Source::Context, false, OPTIONS),
        definition("page", Source::Page, false, &["context"]),
        definition("request", Source::Request, false, request::OPTIONS),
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
    Ok(Definition {
        name: Arc::clone(name),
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
    /// `table` with one more layer on top. `only_options` leaves fixtures alone, as a config does.
    fn extend(&mut self, table: &Table, layer: &Value, only_options: bool) -> Flow<Table> {
        let Value::Object(object) = layer else { return Err(Stop::gap("fixtures that are not an object")) };
        let key = (address(table), address(object), only_options);
        if let Some((_, _, known)) = self.extended.get(&key) {
            return Ok(Rc::clone(known));
        }
        let mut next = (**table).clone();
        for (name, value) in &*object.fields.borrow() {
            let known = table.get(name);
            if only_options {
                if known.is_none_or(|known| known.is_option) && !matches!(value, Value::Undefined) {
                    let option = Definition {
                        source: Source::Value(value.clone()),
                        needs: Vec::new(),
                        ..define(name, &Value::Undefined, known)?
                    };
                    next.insert(Arc::clone(name), Rc::new(Definition { is_option: true, ..option }));
                }
            } else {
                next.insert(Arc::clone(name), Rc::new(define(name, value, known)?));
            }
        }
        let next = Rc::new(next);
        // Keeping what it was made from keeps their addresses from being used again.
        self.extended.insert(key, (Rc::clone(table), layer.clone(), Rc::clone(&next)));
        Ok(next)
    }

    /// Later layers wrap earlier ones, the config sets options, and suites have the last word.
    pub fn resolve(&mut self, layers: &[Value], project: &Value, uses: &[Value]) -> Flow<Table> {
        let mut table = Rc::clone(self.built_in.get_or_insert_with(built_in));
        for layer in layers {
            table = self.extend(&table, layer, false)?;
        }
        table = self.extend(&table, project, true)?;
        for layer in uses {
            table = self.extend(&table, layer, false)?;
        }
        Ok(table)
    }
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
            let definition = find(table, name)?;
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
                    _ => find(table, name)?,
                };
                needs.insert(Arc::clone(name), self.get(world, needed, table, info).await?);
            }
            let (value, ending) = match &item.source {
                Source::Context => {
                    let context = Context::open(world, needs).await?;
                    (Value::Host(Rc::clone(&context) as _), Ending::Context(context))
                }
                Source::Page => {
                    let Some(context) = needs.get("context").and_then(Value::as_host::<Context>) else {
                        return Err(Stop::gap("a page from a context of another kind"));
                    };
                    (Value::Host(context.new_page(world).await?), Ending::None)
                }
                Source::Request => (Requests::open(world, needs)?, Ending::None),
                Source::Playwright => {
                    let factory = [(Name::from("request"), Value::Host(Rc::new(RequestFactory)))];
                    (Value::object(factory.into_iter().collect()), Ending::None)
                }
                Source::Value(function) => run(world, &item.name, function, Value::object(needs), info).await?,
            };
            self.live.borrow_mut().push(Live { definition: Rc::clone(item), sources, value: value.clone(), ending });
            Ok(value)
        })
    }

    /// Tears everything down, newest first, and answers what went wrong.
    pub async fn tear_down(&self, world: &World) -> Vec<Stop> {
        let mut errors = Vec::new();
        loop {
            let Some(live) = self.live.borrow_mut().pop() else { return errors };
            let ended = match live.ending {
                Ending::Function { release, finished } => {
                    let _ = release.send(());
                    finished.await.unwrap_or(Ok(()))
                }
                Ending::Context(context) => context.close(world).await,
                Ending::None => Ok(()),
            };
            errors.extend(ended.err());
        }
    }
}

type Local2<'a, T> = std::pin::Pin<Box<dyn Future<Output = T> + 'a>>;

fn find<'t>(table: &'t Table, name: &str) -> Flow<&'t Rc<Definition>> {
    table.get(name).ok_or_else(|| Stop::error(format!("unknown fixture \"{name}\"")))
}

/// Whether a fixture and everything it needs is there.
pub fn check(table: &Table, name: &str) -> Flow<()> {
    let Some(definition) = table.get(name) else {
        // Any other name is a mistake of the test, which is told when it runs.
        return if MISSING.contains(&name) { Err(Stop::gap(format_args!("the fixture \"{name}\""))) } else { Ok(()) };
    };
    let mut definition = Some(definition);
    while let Some(here) = definition {
        for needed in here.needs.iter().filter(|needed| ***needed != *here.name) {
            check(table, needed)?;
        }
        if here.previous.is_none() && MISSING.contains(&name) && here.needs.iter().any(|needed| **needed == *name) {
            return Err(Stop::gap(format_args!("the fixture \"{name}\"")));
        }
        definition = here.previous.as_ref();
    }
    Ok(())
}

fn sources(item: &Rc<Definition>, table: &Table) -> Flow<Vec<Value>> {
    let Source::Value(value) = &item.source else { return Ok(Vec::new()) };
    let mut all = vec![value.clone()];
    for name in &item.needs {
        let needed = match &item.previous {
            Some(previous) if *name == item.name => previous,
            _ => find(table, name)?,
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
    let finished = steps::spawn(async move { call_and_wait(&world, &function, vec![needs, hand_over, info]).await.map(drop) });
    match is_ready.await {
        Ok(value) => Ok((value, Ending::Function { release, finished })),
        // It ended without ever calling `use()`.
        Err(_) => {
            finished.await.unwrap_or(Ok(()))?;
            Err(Stop::error(format!("the \"{name}\" fixture never called use()")))
        }
    }
}
