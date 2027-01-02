//! Symbols, generators, and going through whatever can be gone through.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    future::poll_fn,
    pin::pin,
    rc::Rc,
    sync::Arc,
    task::{Context, Poll, Waker},
};

use everytest_language::{Name, SYMBOL};

use super::{
    World,
    bridge::{Remote, read},
    builtins::{self, Items},
    interpret::{call_member, member, wait},
    value::{Fields, Flow, Host, Local, Stop, Value},
    web::Bytes,
    windows::ReadStream,
};

pub const ITERATOR: &str = "\0Symbol.iterator";
const ASYNC_ITERATOR: &str = "\0Symbol.asyncIterator";
const WELL_KNOWN: [&str; 6] = ["asyncDispose", "asyncIterator", "dispose", "hasInstance", "iterator", "toStringTag"];

// --- symbols ---

pub struct Symbol {
    /// The name of members it stands for, which nothing else can have.
    key: Name,
    description: Option<String>,
}

impl Symbol {
    fn value(key: String, description: Option<String>) -> Value {
        Value::Host(Rc::new(Self { key: key.into(), description }))
    }

    pub fn key(&self) -> &Name {
        &self.key
    }

    /// Whether anybody can get it by its name.
    pub fn is_shared(&self) -> bool {
        self.key.strip_prefix(SYMBOL).is_some_and(|name| name.starts_with("for:"))
    }

    /// `Symbol(description)`
    fn create(arguments: &[Value]) -> Flow<Value> {
        thread_local!(static NEXT: Cell<u64> = const { Cell::new(0) });
        let description = arguments.first().filter(|given| !matches!(given, Value::Undefined)).map(Value::to_text);
        let number = NEXT.replace(NEXT.get() + 1);
        Ok(Self::value(format!("{SYMBOL}{number}:{}", description.as_deref().unwrap_or_default()), description))
    }

    /// `Symbol.for(name)`: the same one for the same name.
    fn shared(arguments: &[Value]) -> Flow<Value> {
        thread_local!(static SHARED: RefCell<HashMap<String, Value>> = RefCell::default());
        let name = arguments.first().map(Value::to_text).unwrap_or_default();
        let make = || Self::value(format!("{SYMBOL}for:{name}"), Some(name.clone()));
        Ok(SHARED.with_borrow_mut(|shared| shared.entry(name.clone()).or_insert_with(make).clone()))
    }

    /// `Symbol` itself, as what it is when called and its members.
    pub fn global() -> (Value, Vec<(&'static str, Value)>) {
        let known = WELL_KNOWN.map(|name| {
            let description = format!("Symbol.{name}");
            (name, Self::value(format!("{SYMBOL}{description}"), Some(description)))
        });
        let shared = ("for", Value::pure("for", Self::shared));
        (Value::pure("Symbol", Self::create), known.into_iter().chain([shared]).collect())
    }
}

impl Host for Symbol {
    fn kind(&self) -> &'static str {
        "symbol"
    }

    fn type_name(&self) -> &'static str {
        "symbol"
    }

    fn get(&self, name: &str) -> Option<Value> {
        (name == "description").then(|| self.description.as_deref().map_or(Value::Undefined, Value::from))
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        let answer = if *method == *"toString" { Ok(self.describe().into()) } else { Err(Stop::missing(&method)) };
        Box::pin(std::future::ready(answer))
    }

    fn describe(&self) -> String {
        format!("Symbol({})", self.description.as_deref().unwrap_or_default())
    }

    fn takes_time(&self, _: &str) -> bool {
        false
    }
}

/// How a member that is known by a symbol is shown.
pub fn shown(key: &str) -> Option<String> {
    let name = key.strip_prefix(SYMBOL)?;
    Some(format!("[Symbol({})]", name.split_once(':').map_or(name, |(_, description)| description)))
}

// --- generators ---

/// How whoever goes through a generator lets it go on.
enum Resumed {
    Next(Value),
    Return(Value),
    Throw(Value),
}

/// Where a generator and whoever goes through it meet.
#[derive(Default)]
pub struct Meeting {
    yielded: RefCell<Option<Value>>,
    resumed: RefCell<Option<Resumed>>,
}

impl Meeting {
    /// Hands over a value, and waits for whoever takes it to ask for the next one.
    pub async fn hand_over(&self, value: Value) -> Flow<Value> {
        self.yielded.replace(Some(value));
        // Nothing has to wake this up: the one who asks runs the generator itself.
        let resumed = poll_fn(|_| self.resumed.take().map_or(Poll::Pending, Poll::Ready)).await;
        match resumed {
            Resumed::Next(value) => Ok(value),
            Resumed::Return(value) => Err(Stop::Return(value)),
            Resumed::Throw(error) => Err(Stop::Thrown(error)),
        }
    }
}

impl Host for Meeting {
    fn kind(&self) -> &'static str {
        "yield"
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(std::future::ready(Err(Stop::missing(&method))))
    }
}

/// A function that runs from one value it yields to the next.
pub struct Generator {
    meeting: Rc<Meeting>,
    /// Nothing once it has ended, or while it runs.
    body: RefCell<Option<Local<Flow<Value>>>>,
    has_begun: Cell<bool>,
}

enum Step {
    Yielded(Value),
    Ended(Value),
}

impl Generator {
    pub fn value(meeting: Rc<Meeting>, body: Local<Flow<Value>>) -> Value {
        Value::Host(Rc::new(Self { meeting, body: RefCell::new(Some(body)), has_begun: Cell::new(false) }))
    }

    async fn go_on(&self, how: Resumed) -> Flow<Step> {
        let Some(mut body) = self.body.take() else {
            return match how {
                Resumed::Next(_) => Ok(Step::Ended(Value::Undefined)),
                Resumed::Return(value) => Ok(Step::Ended(value)),
                Resumed::Throw(error) => Err(Stop::Thrown(error)),
            };
        };
        if self.has_begun.replace(true) {
            self.meeting.resumed.replace(Some(how));
        } else {
            // It has not reached anything yet that could take a value.
            match how {
                Resumed::Next(_) => {}
                Resumed::Return(value) => return Ok(Step::Ended(value)),
                Resumed::Throw(error) => return Err(Stop::Thrown(error)),
            }
        }
        let step = poll_fn(|context| match body.as_mut().poll(context) {
            Poll::Ready(outcome) => Poll::Ready(outcome.map(Step::Ended)),
            Poll::Pending => match self.meeting.yielded.take() {
                Some(value) => Poll::Ready(Ok(Step::Yielded(value))),
                None => Poll::Pending,
            },
        });
        let step = step.await?;
        if let Step::Yielded(_) = step {
            self.body.replace(Some(body));
        }
        Ok(step)
    }

    /// Everything it yields, for what cannot wait. Only an asynchronous generator would have to.
    pub fn rest(&self) -> Flow<Vec<Value>> {
        let mut values = Vec::new();
        loop {
            let step = pin!(tokio::task::unconstrained(self.go_on(Resumed::Next(Value::Undefined))));
            match step.poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(Ok(Step::Yielded(value))) => values.push(value),
                Poll::Ready(Ok(Step::Ended(_))) => return Ok(values),
                Poll::Ready(Err(stop)) => return Err(stop),
                Poll::Pending => return Err(Stop::gap("going through a generator that waits, here")),
            }
        }
    }
}

fn answer(value: Value, is_done: bool) -> Value {
    let fields = [("value", value), ("done", is_done.into())];
    Value::object(fields.into_iter().map(|(name, value)| (Name::from(name), value)).collect::<Fields>())
}

impl Host for Generator {
    fn kind(&self) -> &'static str {
        "Generator"
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let given = builtins::argument(&arguments, 0);
            let how = match &*method {
                "next" => Resumed::Next(given),
                "return" => Resumed::Return(given),
                "throw" => Resumed::Throw(given),
                ITERATOR | ASYNC_ITERATOR => return Ok(Value::Host(self)),
                _ => return Err(Stop::missing(&method)),
            };
            Ok(match self.go_on(how).await? {
                Step::Yielded(value) => answer(value, false),
                Step::Ended(value) => answer(value, true),
            })
        })
    }

    fn takes_time(&self, _: &str) -> bool {
        false
    }
}

// --- going through things ---

/// What a loop goes through, one by one.
pub enum Steps {
    Known(Items),
    /// Says what is next when it is asked, and may never end.
    Asked(Value),
}

impl Steps {
    pub async fn over(world: &Rc<World>, value: Value) -> Flow<Self> {
        if value.as_host::<Bytes>().is_some() {
            read(world, std::slice::from_ref(&value)).await?;
        }
        if let Some(remote) = value.as_host::<Remote>() {
            let items = remote.items(world).await?;
            if items.as_host::<Remote>().is_some() {
                return Ok(Self::Asked(items));
            }
            return Ok(Self::Known(Box::new(builtins::iterate(&items)?.into_iter())));
        }
        if value.as_host::<Generator>().is_some() {
            return Ok(Self::Asked(value));
        }
        if let Some(stream) = value.as_host::<ReadStream>() {
            return Ok(Self::Known(Box::new(stream.pieces().collect::<Vec<_>>().into_iter())));
        }
        if let Value::Object(_) = value {
            for name in [ASYNC_ITERATOR, ITERATOR] {
                if !member(world, &value, name).await?.is_nothing() {
                    let steps = wait(call_member(world, &value, &name.into(), Vec::new()).await?).await?;
                    return Ok(match &steps {
                        Value::Object(_) => Self::Asked(steps),
                        steps if steps.as_host::<Generator>().is_some() => Self::Asked(steps.clone()),
                        steps => Self::Known(Box::new(builtins::iterate(steps)?.into_iter())),
                    });
                }
            }
        }
        Ok(Self::Known(match builtins::live(&value) {
            Some(items) => items,
            None => Box::new(builtins::iterate(&value)?.into_iter()),
        }))
    }

    pub async fn next(&mut self, world: &Rc<World>) -> Flow<Option<Value>> {
        self.step(world).await.map(Result::ok)
    }

    /// What is next, or at the end what the generator returned.
    pub async fn step(&mut self, world: &Rc<World>) -> Flow<Result<Value, Value>> {
        match self {
            Self::Known(items) => Ok(items.next().ok_or(Value::Undefined)),
            Self::Asked(steps) => {
                let step = Self::ask(world, steps).await;
                if !matches!(step, Ok(Ok(_))) {
                    // It has ended, and is neither asked again nor told to.
                    *self = Self::Known(Box::new(std::iter::empty()));
                }
                step
            }
        }
    }

    async fn ask(world: &Rc<World>, steps: &Value) -> Flow<Result<Value, Value>> {
        let step = wait(call_member(world, steps, &"next".into(), Vec::new()).await?).await?;
        let is_done = member(world, &step, "done").await?.is_true();
        let value = member(world, &step, "value").await?;
        Ok(if is_done { Err(value) } else { Ok(value) })
    }

    /// Nobody wants the rest.
    pub async fn close(self, world: &Rc<World>) -> Flow<()> {
        let Self::Asked(steps) = self else { return Ok(()) };
        let name = Arc::from("return");
        if steps.as_host::<Generator>().is_some() || !member(world, &steps, &name).await?.is_nothing() {
            let said = wait(call_member(world, &steps, &name, Vec::new()).await?).await?;
            if said.is_nothing() || matches!(said, Value::Bool(_) | Value::Number(_) | Value::Text(_)) {
                return Err(Stop::type_error(format!("{} is not an object", said.show())));
            }
        }
        Ok(())
    }

    /// Nobody wants the rest after `outcome`, whose error counts more than one of the end.
    pub async fn close_after<T>(self, world: &Rc<World>, outcome: Flow<T>) -> Flow<T> {
        let closed = self.close(world).await;
        if !matches!(outcome, Err(Stop::Thrown(_))) {
            closed?;
        }
        outcome
    }

    pub async fn all(mut self, world: &Rc<World>) -> Flow<Vec<Value>> {
        if let Self::Known(items) = self {
            return Ok(items.collect());
        }
        let mut values = Vec::new();
        while let Some(value) = self.next(world).await? {
            values.push(value);
        }
        Ok(values)
    }
}
