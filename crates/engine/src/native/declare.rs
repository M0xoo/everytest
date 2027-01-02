//! What test files declare: `test` and everything on it, and the tests, suites and hooks that come of it.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    sync::Arc,
    time::Duration,
};

use everytest_language::Name;

use super::{
    World,
    interpret::{call, call_and_wait},
    snapshots,
    steps::{RunningTest, record},
    value::{Fields, Flow, Host, Local, Place, Stop, Value},
};

/// Every method below, for telling whether a file can run before it does.
pub const METHODS: &[&str] = &[
    "afterAll",
    "afterEach",
    "attach",
    "outputPath",
    "before",
    "beforeAll",
    "beforeEach",
    "configure",
    "describe",
    "extend",
    "fail",
    "fixme",
    "info",
    "only",
    "parallel",
    "serial",
    "setTimeout",
    "skip",
    "slow",
    "step",
    "use",
];

/// Fixtures added on top of others.
pub type Layers = Rc<[Value]>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Skip,
    Fixme,
    Fail,
    Slow,
}

impl Mark {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "skip" => Self::Skip,
            "fixme" => Self::Fixme,
            "fail" => Self::Fail,
            "slow" => Self::Slow,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::Fixme => "fixme",
            Self::Fail => "fail",
            Self::Slow => "slow",
        }
    }
}

/// A mark and why it is there.
#[derive(Clone)]
pub struct Reason {
    pub mark: Mark,
    pub text: Value,
    pub place: Option<Place>,
}

/// What `{ tag, annotation }` says about a test or a suite.
#[derive(Default)]
pub struct Details {
    pub tags: Vec<String>,
    pub annotations: Vec<Value>,
}

impl Details {
    fn new(given: &Value, place: Option<&Place>) -> Self {
        let every = |name: &str| match given.field(name) {
            Value::List(items) => items.borrow().clone(),
            Value::Undefined => Vec::new(),
            item => vec![item],
        };
        let annotated = |item: Value| annotation(&item.field("type"), &item.field("description"), place);
        Self {
            tags: every("tag").iter().map(Value::to_text).collect(),
            annotations: every("annotation").into_iter().map(annotated).collect(),
        }
    }
}

pub fn annotation(kind: &Value, description: &Value, place: Option<&Place>) -> Value {
    let mut fields = Fields::from_iter([(Name::from("type"), kind.clone())]);
    if !description.is_nothing() {
        fields.insert("description".into(), description.clone());
    }
    if let Some(place) = place {
        let location = [
            ("file", place.file.display().to_string().into()),
            ("line", f64::from(place.position.line).into()),
            ("column", f64::from(place.position.column).into()),
        ];
        let location = location.into_iter().map(|(name, value): (&str, Value)| (Name::from(name), value)).collect();
        fields.insert("location".into(), Value::object(location));
    }
    Value::object(fields)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Order {
    Serial,
    Parallel,
    Default,
}

pub struct Hook {
    pub body: Value,
    pub layers: Layers,
}

/// A mark that depends on what the test gets.
pub struct Condition {
    pub reason: Reason,
    pub holds: Value,
    pub layers: Layers,
}

#[derive(Default)]
pub struct Hooks {
    pub before_all: RefCell<Vec<Rc<Hook>>>,
    pub before_each: RefCell<Vec<Rc<Hook>>>,
    pub after_each: RefCell<Vec<Rc<Hook>>>,
    pub after_all: RefCell<Vec<Rc<Hook>>>,
}

#[derive(Default)]
pub struct Suite {
    pub title: String,
    /// Where it is, unless it is a file.
    pub place: Option<Place>,
    pub parent: Weak<Suite>,
    pub children: RefCell<Vec<Child>>,
    pub hooks: Hooks,
    pub uses: RefCell<Vec<Value>>,
    pub marks: RefCell<Vec<Reason>>,
    pub details: Details,
    pub conditions: RefCell<Vec<Rc<Condition>>>,
    pub order: Cell<Option<Order>>,
    pub timeout: Cell<Option<Duration>>,
    pub retries: Cell<Option<u32>>,
    pub is_only: bool,
}

pub enum Child {
    Suite(Rc<Suite>),
    Test(Rc<Test>),
}

pub struct Test {
    pub title: String,
    pub body: Value,
    /// The suites around it, from the file down.
    pub suites: Vec<Rc<Suite>>,
    pub layers: Layers,
    pub place: Place,
    pub is_only: bool,
    pub mark: Option<Mark>,
    pub details: Details,
}

impl Suite {
    /// From the file down to this suite.
    fn path(self: &Rc<Self>) -> Vec<Rc<Self>> {
        let mut path = vec![Rc::clone(self)];
        while let Some(parent) = path.last().and_then(|suite| suite.parent.upgrade()) {
            path.push(parent);
        }
        path.reverse();
        path
    }

    /// The tests in the order they run.
    pub fn tests(&self) -> Vec<Rc<Test>> {
        let children = self.children.borrow();
        let tests = children.iter().flat_map(|child| match child {
            Child::Suite(suite) => suite.tests(),
            Child::Test(test) => vec![Rc::clone(test)],
        });
        tests.collect()
    }
}

impl Test {
    pub fn titles(&self) -> Vec<String> {
        let suites = self.suites.iter().map(|suite| suite.title.clone());
        suites.chain([self.title.clone()]).filter(|title| !title.is_empty()).collect()
    }

    /// Every tag of it, whether given apart or written in a title, from the outside in.
    pub fn tags(&self) -> Vec<String> {
        let parts =
            self.suites.iter().map(|suite| (&suite.title, &suite.details.tags)).chain([(&self.title, &self.details.tags)]);
        let tags = parts.flat_map(|(title, given)| {
            let written = title.split_whitespace().filter_map(|word| word.find('@').map(|at| word[at..].to_owned()));
            written.chain(given.iter().cloned())
        });
        tags.collect()
    }

    /// The tags that its titles do not say.
    pub fn untold_tags(&self) -> Vec<String> {
        let titles = self.titles().join(" ");
        self.tags().into_iter().filter(|tag| !titles.contains(tag.as_str())).collect()
    }

    /// The innermost setting of the suites around this test.
    pub fn setting<T: Copy>(&self, setting: impl Fn(&Suite) -> Option<T>) -> Option<T> {
        self.suites.iter().rev().find_map(|suite| setting(suite))
    }

    pub fn is_chosen(&self) -> bool {
        self.is_only || self.suites.iter().any(|suite| suite.is_only)
    }
}

/// `test`, or one of its members such as `test.describe.only`.
pub struct TestFunction {
    layers: Layers,
    /// The members on the way here, joined by dots.
    path: String,
}

impl TestFunction {
    pub fn value(layers: Layers) -> Value {
        Value::Host(Rc::new(Self { layers, path: String::new() }))
    }

    pub fn layers(&self) -> &[Value] {
        &self.layers
    }
}

fn suite_being_declared(world: &World, what: &str) -> Flow<Rc<Suite>> {
    let suite = world.declaring.borrow().clone();
    suite.ok_or_else(|| Stop::error(format!("{what} must be called while the test file loads, not inside a test")))
}

/// Splits the arguments of `test()`, whose second one may be left out.
fn parts(arguments: &[Value]) -> (String, Value, Value) {
    let title = arguments.first().map(Value::to_text).unwrap_or_default();
    match (arguments.get(1), arguments.get(2)) {
        (Some(details @ Value::Object(_)), body) => (title, details.clone(), body.cloned().unwrap_or_default()),
        (body, _) => (title, Value::Undefined, body.cloned().unwrap_or_default()),
    }
}

fn duration(value: &Value) -> Duration {
    Duration::try_from_secs_f64(value.to_number() / 1000.0).unwrap_or_default()
}

impl Host for TestFunction {
    fn kind(&self) -> &'static str {
        "test"
    }

    fn type_name(&self) -> &'static str {
        "function"
    }

    /// The next test or file must not be declared before a group is, whatever that waits for.
    fn takes_time(&self, method: &str) -> bool {
        method == "step" || self.path.starts_with("step")
    }

    fn get(&self, name: &str) -> Option<Value> {
        if name == "expect" {
            return Some(super::expect::Expect::base());
        }
        let path = if self.path.is_empty() { name.to_owned() } else { format!("{}.{name}", self.path) };
        Some(Value::Host(Rc::new(Self { layers: Rc::clone(&self.layers), path })))
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let separator = if self.path.is_empty() || method.is_empty() { "" } else { "." };
            let path = format!("{}{separator}{method}", self.path);
            let first = arguments.first().cloned().unwrap_or_default();
            match &*path {
                "" => self.declare(&world, &arguments, None, false)?,
                "only" => self.declare(&world, &arguments, None, true)?,
                "fail.only" => self.declare(&world, &arguments, Some(Mark::Fail), true)?,
                "skip" | "fixme" | "fail" | "slow" => {
                    let mark = Mark::from_name(&path).unwrap_or(Mark::Skip);
                    let is_declaration = first.as_text().is_some() && arguments[1..].iter().any(Value::is_function);
                    if is_declaration {
                        self.declare(&world, &arguments, Some(mark), false)?
                    } else {
                        self.mark(&world, mark, &arguments)?
                    }
                }
                "describe.configure" => {
                    let suite = suite_being_declared(&world, "test.describe.configure()")?;
                    match first.field("mode").as_text().map(|mode| &**mode) {
                        Some("serial") => suite.order.set(Some(Order::Serial)),
                        Some("parallel") => suite.order.set(Some(Order::Parallel)),
                        Some(_) => suite.order.set(Some(Order::Default)),
                        None => {}
                    }
                    if let Some(retries) = super::builtins::index(&first.field("retries")) {
                        suite.retries.set(u32::try_from(retries).ok());
                    }
                    if !first.field("timeout").is_nothing() {
                        suite.timeout.set(Some(duration(&first.field("timeout"))));
                    }
                }
                "before" | "beforeAll" | "beforeEach" | "afterEach" | "afterAll" => {
                    let suite = suite_being_declared(&world, "a hook")?;
                    let hook =
                        Rc::new(Hook { body: arguments.last().cloned().unwrap_or_default(), layers: Rc::clone(&self.layers) });
                    let hooks = match &*path {
                        "beforeEach" => &suite.hooks.before_each,
                        "afterEach" => &suite.hooks.after_each,
                        "afterAll" => &suite.hooks.after_all,
                        _ => &suite.hooks.before_all,
                    };
                    hooks.borrow_mut().push(hook);
                }
                "use" => suite_being_declared(&world, "test.use()")?.uses.borrow_mut().push(first),
                "extend" => return Ok(Self::value(self.layers.iter().cloned().chain([first]).collect())),
                "step" => {
                    let body = arguments.last().cloned().unwrap_or_default();
                    return step(&world, &first.to_text(), &body).await;
                }
                "step.skip" => {}
                "setTimeout" => {
                    let time = duration(&first);
                    if !world.set_limit(time) {
                        suite_being_declared(&world, "test.setTimeout()")?.timeout.set(Some(time));
                    }
                }
                "info" => match world.test().or_else(|| world.hook.borrow().clone()) {
                    Some(running) => return Ok(running.info.clone()),
                    None => return Err(Stop::error("test.info() can only be called while a test is running")),
                },
                path => match path.strip_prefix("describe") {
                    Some(modifiers) => self.describe(&world, modifiers, &arguments).await?,
                    None => return Err(Stop::gap(format_args!("test.{path}()"))),
                },
            }
            Ok(Value::Undefined)
        })
    }
}

impl TestFunction {
    fn declare(&self, world: &World, arguments: &[Value], mark: Option<Mark>, is_only: bool) -> Flow<()> {
        let suite = suite_being_declared(world, "test()")?;
        let (title, details, body) = parts(arguments);
        let place = world.calling.borrow().clone().ok_or_else(|| Stop::error("test() was called from nowhere"))?;
        let details = Details::new(&details, Some(&place));
        let test = Test { title, body, suites: suite.path(), layers: Rc::clone(&self.layers), place, is_only, mark, details };
        suite.children.borrow_mut().push(Child::Test(Rc::new(test)));
        Ok(())
    }

    async fn describe(&self, world: &Rc<World>, modifiers: &str, arguments: &[Value]) -> Flow<()> {
        let parent = suite_being_declared(world, "test.describe()")?;
        let mut suite = Suite { parent: Rc::downgrade(&parent), place: world.calling.borrow().clone(), ..Suite::default() };
        for modifier in modifiers.split('.').filter(|modifier| !modifier.is_empty()) {
            match (modifier, Mark::from_name(modifier)) {
                ("only", _) => suite.is_only = true,
                ("serial", _) => suite.order.set(Some(Order::Serial)),
                ("parallel", _) => suite.order.set(Some(Order::Parallel)),
                (_, Some(mark)) => {
                    let place = world.calling.borrow().clone();
                    suite.marks.borrow_mut().push(Reason { mark, text: Value::Undefined, place });
                }
                _ => return Err(Stop::gap(format_args!("test.describe.{modifier}()"))),
            }
        }
        let body = if arguments.first().is_some_and(Value::is_function) {
            arguments[0].clone()
        } else {
            let (title, details, body) = parts(arguments);
            suite.title = title;
            suite.details = Details::new(&details, world.calling.borrow().as_ref());
            body
        };
        let suite = Rc::new(suite);
        parent.children.borrow_mut().push(Child::Suite(Rc::clone(&suite)));
        *world.declaring.borrow_mut() = Some(suite);
        let outcome = call(world, &body, None, Vec::new()).await;
        *world.declaring.borrow_mut() = Some(parent);
        outcome.map(drop)
    }

    /// `test.skip()` and friends without a body: about the running test, or the suite being declared.
    fn mark(&self, world: &World, mark: Mark, arguments: &[Value]) -> Flow<()> {
        let condition = arguments.first().cloned().unwrap_or(Value::Bool(true));
        let place = world.calling.borrow().clone();
        let reason = Reason { mark, text: arguments.get(1).cloned().unwrap_or_default(), place };
        if let Some(test) = world.test() {
            return if condition.is_true() { apply(&reason, &test) } else { Ok(()) };
        }
        let suite = suite_being_declared(world, "test.skip()")?;
        if condition.is_function() {
            let condition = Condition { reason, holds: condition, layers: Rc::clone(&self.layers) };
            suite.conditions.borrow_mut().push(Rc::new(condition));
        } else if condition.is_true() {
            suite.marks.borrow_mut().push(reason);
        }
        Ok(())
    }
}

/// Lets a mark have its effect on the running test.
pub fn apply(reason: &Reason, test: &RunningTest) -> Flow<()> {
    let expect = |status: &str| test.tell("expectedStatus", status.into());
    test.add("annotations", annotation(&reason.mark.name().into(), &reason.text, reason.place.as_ref()));
    match reason.mark {
        Mark::Skip | Mark::Fixme => {
            expect("skipped");
            return Err(Stop::Skipped);
        }
        Mark::Fail => {
            expect("failed");
            test.should_fail.set(true);
        }
        Mark::Slow => test.set_limit(test.limit() * 3),
    }
    Ok(())
}

/// `mergeTests(...)`: every layer of all of them, once.
pub fn merge(tests: &[Value]) -> Flow<Value> {
    let mut layers: Vec<Value> = Vec::new();
    for test in tests {
        let Some(test) = test.as_host::<TestFunction>() else { return Err(Stop::type_error("mergeTests() needs tests")) };
        for layer in test.layers() {
            if !layers.iter().any(|known| known.is_identical(layer)) {
                layers.push(layer.clone());
            }
        }
    }
    Ok(TestFunction::value(layers.into()))
}

/// The members of `test.info()` that change nothing but the running test.
pub fn info_members() -> Vec<(Name, Value)> {
    let marks = ["skip", "fixme", "fail", "slow"].map(|name| {
        let mark = Mark::from_name(name).unwrap_or(Mark::Skip);
        let body = move |world: Rc<World>, arguments: Vec<Value>| {
            let applies = arguments.first().is_none_or(Value::is_true);
            let place = world.calling.borrow().clone();
            let reason = Reason { mark, text: arguments.get(1).cloned().unwrap_or_default(), place };
            let outcome = world.test().filter(|_| applies).map_or(Ok(()), |test| apply(&reason, &test));
            std::future::ready(outcome.map(|()| Value::Undefined))
        };
        (Arc::from(name), Value::native(name, body))
    });
    let limit = Value::native("setTimeout", |world, arguments| {
        world.set_limit(duration(&arguments.first().cloned().unwrap_or_default()));
        std::future::ready(Ok(Value::Undefined))
    });
    let snapshot = Value::native("snapshotPath", |world, arguments| std::future::ready(snapshots::path(&world, &arguments)));
    let others = [("setTimeout", limit), ("snapshotPath", snapshot), ("attach", Value::native("attach", attach))];
    marks.into_iter().chain(others.map(|(name, value)| (Arc::from(name), value))).collect()
}

/// `testInfo.attach(name, { path, body, contentType })`
async fn attach(world: Rc<World>, arguments: Vec<Value>) -> Flow<Value> {
    let Some(test) = world.test() else { return Err(Stop::error("attach() needs a running test")) };
    let name = arguments.first().map(Value::to_text).unwrap_or_default();
    let options = arguments.get(1).cloned().unwrap_or_default();
    let (path, body) = (options.field("path"), options.field("body"));
    if !path.is_nothing() && !body.is_nothing() {
        return Err(Stop::error("Exactly one of \"path\" and \"body\" must be specified"));
    }
    let mut fields = Fields::from_iter([(Name::from("name"), Value::from(&*name))]);
    let mut kind = options.field("contentType");
    if path.is_nothing() {
        if kind.is_nothing() {
            kind = if body.is_nothing() || body.as_text().is_some() { "text/plain" } else { "application/octet-stream" }.into();
        }
        let body = if body.as_text().is_some() { super::web::Bytes::value(body.to_text().into_bytes()) } else { body };
        fields.insert("body".into(), body);
    } else {
        let source = std::path::PathBuf::from(path.to_text());
        if kind.is_nothing() {
            kind = super::network::type_of(&source).into();
        }
        let folder = std::path::PathBuf::from(test.info.field("outputDir").to_text()).join("attachments");
        let count = test.info.field("attachments").field("length").as_number().unwrap_or_default();
        let kept = folder.join(format!("{count}-{}", source.file_name().unwrap_or_default().to_string_lossy()));
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::copy(&source, &kept))
            .map_err(|error| Stop::error(format!("cannot attach {}: {error}", source.display())))?;
        fields.insert("path".into(), kept.display().to_string().into());
    }
    fields.insert("contentType".into(), kind);
    test.add("attachments", Value::object(fields));
    Ok(Value::Undefined)
}

/// `test.step(title, body)`, whose body can skip what is left of the step.
async fn step(world: &Rc<World>, title: &str, body: &Value) -> Flow<Value> {
    let is_skipped = Rc::new(Cell::new(false));
    let skipping = Rc::clone(&is_skipped);
    let skip = Value::native("skip", move |_, arguments| {
        let applies = arguments.first().is_none_or(Value::is_true);
        skipping.set(applies);
        std::future::ready(if applies { Err(Stop::Skipped) } else { Ok(Value::Undefined) })
    });
    let info = Value::object(Fields::from_iter([
        (Name::from("skip"), skip),
        ("attach".into(), Value::native("attach", attach)),
        ("titlePath".into(), Value::list([title.into()])),
    ]));
    let work = async {
        match call_and_wait(world, body, vec![info]).await {
            Err(Stop::Skipped) if is_skipped.get() => Ok(Value::Undefined),
            outcome => outcome,
        }
    };
    record(world, || title.to_owned(), "step", work).await
}
