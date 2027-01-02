//! Runs programs.

use std::{
    cell::{OnceCell, RefCell},
    cmp::Ordering,
    future::poll_fn,
    rc::Rc,
    sync::Arc,
    task::Poll,
    time::Duration,
};

use everytest_language::{
    Binary, Class, Entry, Expr, ExprKind, Function, Item, Logical, Method, MethodKind, Name, Parameter, Pattern, Stmt, StmtKind,
    Unary,
};
use everytest_playwright::GLOBAL;

use super::{
    World,
    bigint::{self, Big},
    bridge::{self, Remote},
    browser, builtins, counting,
    events::Blame,
    iterators::{Generator, Meeting, Steps},
    plugin::Subject,
    promises,
    proxies::Proxy,
    value::{ClassValue, Closure, Decorated, Fields, Flow, Host, Local, Native, Object, Promise, Scope, Stop, Thrown, Value},
    web::{Address, Bytes},
};

type Running<'a, T> = std::pin::Pin<Box<dyn Future<Output = Flow<T>> + 'a>>;

/// Deeper than this, a function most likely calls itself forever.
const DEEPEST: usize = 500;

/// Hidden variables of functions in classes.
const THIS: &str = "this";
const SUPER: &str = "super";
/// What a method that was taken from its object still belongs to.
const OWNER: &str = "\0owner";
const CLASS: &str = "class of this";
/// Where a generator meets whoever goes through it.
const MEETING: &str = "yield";
/// The class that `new` was asked of, while an object is being made in Node.
const TARGET: &str = "new.target";

/// Functions that hand on what they are given without looking into it.
const KEEPING: &[&str] =
    &["all", "allSettled", "any", "assign", "entries", "isArray", "isBuffer", "keys", "race", "resolve", "values"];

/// Calls any value that can be called. Whatever it began and did not wait for is a promise.
pub fn call(world: &Rc<World>, callee: &Value, this: Option<Value>, arguments: Vec<Value>) -> Local<Flow<Value>> {
    match callee {
        Value::Function(closure) => begin(world, &closure.function, &closure.scope, this, closure.class.clone(), arguments),
        Value::Native(native)
            if let Some(owner) = native.members.get(OWNER)
                && owner.type_name() != "function"
                && owner.as_host::<Subject>().is_none()
                && !this.is_some_and(|this| this.is_identical(owner)) =>
        {
            Box::pin(std::future::ready(Err(Stop::gap("a method without the object it belongs to"))))
        }
        Value::Native(native) if !KEEPING.contains(&native.name) && bridge::has_unread(world) => {
            let (world, native) = (Rc::clone(world), Rc::clone(native));
            Box::pin(async move {
                bridge::read(&world, &arguments).await?;
                (native.body)(world, arguments).await
            })
        }
        Value::Native(native) => (native.body)(Rc::clone(world), arguments),
        Value::Host(host) => Rc::clone(host).call(Rc::clone(world), "".into(), arguments),
        other => {
            let error = Stop::type_error(format!("{} is not a function", other.show()));
            Box::pin(std::future::ready(Err(error)))
        }
    }
}

/// Calls a function of the project. An asynchronous one answers a promise.
fn begin(
    world: &Rc<World>,
    function: &Arc<Function>,
    scope: &Rc<Scope>,
    this: Option<Value>,
    owner: Option<Rc<ClassValue>>,
    arguments: Vec<Value>,
) -> Local<Flow<Value>> {
    let begun = Rc::clone(world);
    let (world, function, scope) = (Rc::clone(world), Arc::clone(function), Rc::clone(scope));
    if function.is_generator {
        let meeting = Rc::<Meeting>::default();
        let scope = Scope::inside(&scope);
        scope.declare(&MEETING.into(), Value::Host(Rc::clone(&meeting) as Rc<dyn Host>));
        // What it is given is taken apart at once, and only the rest waits until it is asked.
        return Box::pin(async move {
            let inner = enter(&world, &function, &scope, this, owner.as_ref(), arguments).await?;
            let body = Box::pin(async move { run_body(&world, &function, &inner).await });
            Ok(Generator::value(meeting, body))
        });
    }
    let is_async = function.is_async;
    let work = Box::pin(async move { run_function(&world, &function, &scope, this, owner.as_ref(), arguments).await });
    if is_async { Box::pin(async move { Ok(Value::Promise(start(&begun, work).await)) }) } else { work }
}

/// Calls a function and waits for all of it.
pub async fn call_and_wait(world: &Rc<World>, callee: &Value, arguments: Vec<Value>) -> Flow<Value> {
    bridge::sync(world).await?;
    call_on_and_wait(world, callee, None, arguments).await
}

pub async fn call_on_and_wait(world: &Rc<World>, callee: &Value, this: Option<Value>, arguments: Vec<Value>) -> Flow<Value> {
    if let Value::Function(closure) = callee
        && !closure.function.is_generator
    {
        // Nothing overlaps with it, so there is no need for a promise.
        return finish(
            world,
            run_function(world, &closure.function, &closure.scope, this, closure.class.as_ref(), arguments).await?,
        )
        .await;
    }
    finish(world, call(world, callee, this, arguments).await?).await
}

/// Waits for a value, wherever it is to come from.
pub async fn finish(world: &Rc<World>, value: Value) -> Flow<Value> {
    let mut value = arrived(world, value).await?;
    while let Some(then) = own_then(world, &value).await? {
        value = arrived(world, promises::adopt(world, value, &then).await?).await?;
    }
    Ok(value)
}

/// Waits for a value as the test does, which then sees what happened in Node meanwhile.
async fn awaited(world: &Rc<World>, value: Value) -> Flow<Value> {
    let outcome = finish(world, value).await;
    bridge::sync(world).await?;
    outcome
}

/// Waits for a promise, here or in Node.
async fn arrived(world: &Rc<World>, value: Value) -> Flow<Value> {
    bridge::settled(world, wait(value).await?).await
}

/// The `then` of an object of the project that stands for a value to come, such as a query that starts once it is awaited.
async fn own_then(world: &Rc<World>, value: &Value) -> Flow<Option<Value>> {
    if !matches!(value, Value::Object(_)) {
        return Ok(None);
    }
    Ok(Some(member(world, value, "then").await?).filter(Value::is_function))
}

pub async fn wait(value: Value) -> Flow<Value> {
    let mut value = value;
    while let Value::Promise(promise) = &value {
        value = promise.wait().await?;
    }
    Ok(value)
}

/// Runs `work` as far as it gets right now, and the rest of it alongside the test.
pub async fn start(world: &World, work: Local<Flow<Value>>) -> Rc<Promise> {
    // The runtime makes tasks pause now and then, which is no reason for the test to go on without the work.
    let mut work = Box::pin(tokio::task::unconstrained(work));
    let promise = Rc::new(Promise::default());
    let blame = Blame::now(world);
    match poll_fn(|context| Poll::Ready(work.as_mut().poll(context))).await {
        Poll::Ready(outcome) => {
            let has_failed = outcome.is_err();
            promise.settle(outcome);
            if has_failed {
                tokio::task::spawn_local(report_unheard(Rc::clone(&promise), blame));
            }
        }
        Poll::Pending => {
            let settled = Rc::clone(&promise);
            super::steps::spawn(async move {
                settled.settle(work.await);
                report_unheard(settled, blame).await;
            });
        }
    }
    promise
}

/// A failure nobody waits for fails the test.
async fn report_unheard(promise: Rc<Promise>, blame: Blame) {
    // Whoever is about to wait for it gets there first.
    tokio::time::sleep(Duration::from_millis(1)).await;
    let outcome = promise.outcome.borrow().clone();
    if let Some(Err(stop)) = outcome.filter(|_| !promise.is_awaited.get()) {
        blame.take(Err(stop));
    }
}

struct Depth<'w>(&'w World);

impl Drop for Depth<'_> {
    fn drop(&mut self) {
        self.0.depth.set(self.0.depth.get() - 1);
    }
}

async fn run_function(
    world: &Rc<World>,
    function: &Function,
    scope: &Rc<Scope>,
    this: Option<Value>,
    owner: Option<&Rc<ClassValue>>,
    arguments: Vec<Value>,
) -> Flow<Value> {
    world.depth.set(world.depth.get() + 1);
    let _depth = Depth(world);
    if world.depth.get() > DEEPEST {
        return Err(Stop::named("RangeError", "Maximum call stack size exceeded"));
    }
    if counting::only_looks(function, scope, &arguments) {
        let inner = enter(world, function, scope, None, None, arguments.clone()).await?;
        inner.limit_turns(counting::FEW);
        match run_body(world, function, &inner).await {
            Err(Stop::Long) => {}
            ended => return ended,
        }
        // Nothing has changed yet, so it can begin again in Node.
        if let Some(answer) = Box::pin(counting::answer(world, function, scope, &arguments)).await? {
            return Ok(answer);
        }
    }
    let inner = enter(world, function, scope, this, owner, arguments).await?;
    run_body(world, function, &inner).await
}

async fn run_body(world: &Rc<World>, function: &Function, scope: &Rc<Scope>) -> Flow<Value> {
    match statements(world, &function.body, scope).await {
        Ok(()) => Ok(Value::Undefined),
        Err(Stop::Return(value)) => Ok(value),
        Err(other) => Err(other),
    }
}

/// The variables a function starts with.
async fn enter(
    world: &Rc<World>,
    function: &Function,
    scope: &Rc<Scope>,
    this: Option<Value>,
    owner: Option<&Rc<ClassValue>>,
    arguments: Vec<Value>,
) -> Flow<Rc<Scope>> {
    let inner = Scope::inside(scope);
    if function.has_this {
        inner.declare(&THIS.into(), this.unwrap_or_default());
    }
    if let Some(owner) = owner {
        inner.declare(&CLASS.into(), Value::Class(Rc::clone(owner)));
        inner.declare(&SUPER.into(), owner.parent.clone().map_or(Value::Undefined, Value::Class));
    }
    let mut arguments = arguments.into_iter();
    for parameter in &function.parameters {
        bind_parameter(world, &inner, parameter, arguments.next().unwrap_or_default()).await?;
    }
    if let Some(rest) = &function.rest {
        bind(world, &inner, rest, Value::list(arguments)).await?;
    }
    // A function among the defaults does not see what the body declares.
    let is_apart = function.parameters.iter().any(|parameter| parameter.default.is_some());
    Ok(if is_apart { Scope::inside(&inner) } else { inner })
}

async fn bind_parameter(world: &Rc<World>, scope: &Rc<Scope>, parameter: &Parameter, value: Value) -> Flow<()> {
    let value = match (&parameter.default, value) {
        (Some(default), Value::Undefined) => evaluate(world, default, scope).await?,
        (_, value) => value,
    };
    bind(world, scope, &parameter.pattern, value).await
}

/// Declares the variables of a pattern.
pub fn bind<'a>(world: &'a Rc<World>, scope: &'a Rc<Scope>, pattern: &'a Pattern, value: Value) -> Running<'a, ()> {
    Box::pin(async move {
        match pattern {
            Pattern::Name(name) => scope.declare(name, value),
            Pattern::Object { fields, rest } => {
                if value.is_nothing() {
                    return Err(Stop::type_error(format!("Cannot destructure '{}'", value.show())));
                }
                for (name, field) in fields {
                    let part = member(world, &value, name).await?;
                    bind_parameter(world, scope, field, part).await?;
                }
                if let Some(rest) = rest {
                    let mut left = match &value {
                        Value::Object(object) => object.fields.borrow().clone(),
                        _ => return Err(Stop::gap("the other fields of something that is no plain object")),
                    };
                    left.retain(|name, _| !fields.iter().any(|(taken, _)| taken == name));
                    scope.declare(rest, Value::object(left));
                }
            }
            Pattern::List { items, rest } => {
                let mut values = Steps::over(world, value).await?;
                let bound = async {
                    for item in items {
                        let part = values.next(world).await?.unwrap_or_default();
                        if let Some(item) = item {
                            bind_parameter(world, scope, item, part).await?;
                        }
                    }
                    Ok(())
                };
                let bound = bound.await;
                match rest {
                    Some(rest) if bound.is_ok() => bind(world, scope, rest, Value::list(values.all(world).await?)).await?,
                    _ => values.close_after(world, bound).await?,
                }
            }
        }
        Ok(())
    })
}

// --- statements ---

/// Runs statements in a scope of their own making.
pub fn statements<'a>(world: &'a Rc<World>, block: &'a [Stmt], scope: &'a Rc<Scope>) -> Running<'a, ()> {
    Box::pin(async move {
        hoist(block, scope);
        for one in block {
            statement(world, one, scope).await?;
        }
        Ok(())
    })
}

/// Functions can be called before the line that declares them.
pub fn hoist(block: &[Stmt], scope: &Rc<Scope>) {
    for one in block {
        if let StmtKind::Function(function) = &one.kind
            && let Some(name) = &function.name
        {
            scope.declare(name, closure(function, scope));
        }
    }
}

fn closure(function: &Arc<Function>, scope: &Rc<Scope>) -> Value {
    Value::Function(Rc::new(Closure { function: Arc::clone(function), scope: Rc::clone(scope), class: None }))
}

async fn block(world: &Rc<World>, body: &[Stmt], scope: &Rc<Scope>) -> Flow<()> {
    statements(world, body, &Scope::inside(scope)).await
}

/// Runs the body of a loop once, and answers whether the loop goes on.
async fn turn(world: &Rc<World>, body: &[Stmt], scope: &Rc<Scope>) -> Flow<bool> {
    // A loop that never waits for anything would keep the test's own deadline from being noticed.
    world.is_looping.set(true);
    tokio::task::consume_budget().await;
    world.is_looping.set(false);
    match block(world, body, scope).await {
        Ok(()) | Err(Stop::Continue) => Ok(true),
        Err(Stop::Break(None)) => Ok(false),
        Err(other) => Err(other),
    }
}

pub async fn statement(world: &Rc<World>, statement: &Stmt, scope: &Rc<Scope>) -> Flow<()> {
    match &statement.kind {
        StmtKind::Expr(value) if counted(world, value, scope) => Ok(()),
        StmtKind::Expr(value) => {
            let called = if let ExprKind::Wait(called) = &value.kind { called } else { value };
            if let ExprKind::Call { callee, .. } = &called.kind {
                world.unused.set(std::ptr::from_ref::<Expr>(callee.as_ref()));
            }
            evaluate(world, value, scope).await.map(drop)
        }
        StmtKind::Let { pattern, value } => {
            let value = match value {
                Some(value) => now(world, value, scope).await?,
                None => Value::Undefined,
            };
            bind(world, scope, pattern, value).await.map_err(|stop| stop.at(|| scope.place(statement.at)))
        }
        StmtKind::Function(_) => Ok(()),
        StmtKind::Class(class) => {
            let value = define_class(world, class, scope).await?;
            scope.declare(&class.name, value);
            Ok(())
        }
        StmtKind::If { condition, then, otherwise } => {
            let chosen = if now(world, condition, scope).await?.is_true() { then } else { otherwise };
            if chosen.is_empty() { Ok(()) } else { block(world, chosen, scope).await }
        }
        StmtKind::ForEach { pattern, list, body } => {
            let list = evaluate(world, list, scope).await?;
            let mut steps = Steps::over(world, list).await.map_err(|stop| stop.at(|| scope.place(statement.at)))?;
            while let Some(item) = steps.next(world).await? {
                let inner = Scope::inside(scope);
                let outcome = async {
                    bind(world, &inner, pattern, arrived(world, item).await?).await?;
                    turn(world, body, &inner).await
                };
                let outcome = outcome.await;
                if !matches!(outcome, Ok(true)) {
                    return steps.close_after(world, outcome).await.map(drop);
                }
            }
            Ok(())
        }
        StmtKind::Loop { condition, after, body, counts } => {
            let mut scope = Rc::clone(scope);
            loop {
                if let Some(condition) = condition
                    && !now(world, condition, &scope).await?.is_true()
                {
                    return Ok(());
                }
                if !turn(world, body, &scope).await? {
                    return Ok(());
                }
                if !scope.take_turn() {
                    return Err(Stop::Long);
                }
                // Without a closure or work that holds it, nobody can tell this turn's variables from the next one's.
                if *counts && Rc::strong_count(&scope) > 1 {
                    scope = scope.next_turn();
                }
                if let Some(after) = after
                    && !counted(world, after, &scope)
                {
                    evaluate(world, after, &scope).await?;
                }
            }
        }
        StmtKind::Block(body) => block(world, body, scope).await,
        StmtKind::Return(value) => {
            let value = match value {
                Some(value) => evaluate(world, value, scope).await?,
                None => Value::Undefined,
            };
            Err(Stop::Return(value))
        }
        StmtKind::Break(label) => Err(Stop::Break(label.clone())),
        StmtKind::Labeled { label, body } => match block(world, body, scope).await {
            Err(Stop::Break(Some(wanted))) if wanted == *label => Ok(()),
            outcome => outcome,
        },
        StmtKind::Continue => Err(Stop::Continue),
        StmtKind::Throw(value) => {
            let thrown = evaluate(world, value, scope).await?;
            Err(Stop::Thrown(thrown).at(|| scope.place(statement.at)))
        }
        StmtKind::Try { body, catch, finally } => {
            let mut outcome = block(world, body, scope).await;
            if let (Err(Stop::Thrown(thrown)), Some(catch)) = (&outcome, catch) {
                let inner = Scope::inside(scope);
                if let Some(pattern) = &catch.error {
                    bind(world, &inner, pattern, thrown.clone()).await?;
                }
                outcome = block(world, &catch.body, &inner).await;
            }
            // What stops the last block replaces what stopped the others.
            block(world, finally, scope).await?;
            outcome
        }
        StmtKind::Switch { value, cases } => {
            let value = evaluate(world, value, scope).await?;
            let mut first = None;
            for (index, (candidate, _)) in cases.iter().enumerate() {
                if let Some(candidate) = candidate
                    && evaluate(world, candidate, scope).await?.is_same(&value)
                {
                    first = Some(index);
                    break;
                }
            }
            let Some(first) = first.or_else(|| cases.iter().position(|(candidate, _)| candidate.is_none())) else {
                return Ok(());
            };
            let inner = Scope::inside(scope);
            for (_, body) in &cases[first..] {
                match statements(world, body, &inner).await {
                    Err(Stop::Break(None)) => break,
                    other => other?,
                }
            }
            Ok(())
        }
    }
}

// --- classes ---

async fn define_class(world: &Rc<World>, class: &Arc<Class>, scope: &Rc<Scope>) -> Flow<Value> {
    let mut above = None;
    let (parent, error) = match &class.extends {
        Some(parent) => match evaluate(world, parent, scope).await? {
            Value::Class(parent) => {
                let error = parent.error;
                above = parent.in_node.get().cloned();
                (Some(parent), error)
            }
            Value::Native(native) if builtins::ERRORS.contains(&native.name) => (None, Some(native.name)),
            other if let Some(remote) = other.as_host::<Remote>() => {
                if !remote.is_callable {
                    return Err(Stop::type_error(format!("Class extends value {} is not a constructor or null", other.show())));
                }
                above = Some(remote);
                (None, None)
            }
            other => return Err(Stop::gap(format_args!("a class that extends {}", other.show()))),
        },
        None => (None, None),
    };
    // The class sees itself, whatever becomes of its name outside.
    let inner = Scope::inside(scope);
    let value = Rc::new(ClassValue {
        class: Arc::clone(class),
        parent,
        error,
        scope: Rc::clone(&inner),
        statics: Rc::default(),
        decorated: Decorated::default(),
        in_node: OnceCell::new(),
    });
    inner.declare(&class.name, Value::Class(Rc::clone(&value)));
    for method in class.methods.iter().filter(|method| method.is_static && method.kind == MethodKind::Plain) {
        value.statics.fields.borrow_mut().insert(Arc::clone(&method.name), closure(&method.function, &inner));
    }
    let made = decorate(world, &value).await?;
    if let Some(above) = above {
        let methods = class.methods.iter().filter(|method| !method.is_static && !method.name.starts_with('#'));
        let members: Vec<_> = methods.map(|method| (method, method_of(&value, &method.function, &method.name))).collect();
        above.extend(world, &value, &members).await?;
    }
    let of_class = Scope::inside(&inner);
    of_class.declare(&THIS.into(), Value::Class(Rc::clone(&value)));
    for field in class.fields.iter().filter(|field| field.is_static) {
        let initial = match &field.value {
            Some(initial) => evaluate(world, initial, &of_class).await?,
            None => Value::Undefined,
        };
        value.statics.fields.borrow_mut().insert(Arc::clone(&field.name), initial);
    }
    Ok(made)
}

/// A method of a class as a value, or what a decorator made of it.
fn method_of(owner: &Rc<ClassValue>, function: &Arc<Function>, name: &str) -> Value {
    let decorated = owner.decorated.methods.borrow().get(name).cloned();
    decorated.unwrap_or_else(|| {
        let (function, scope) = (Arc::clone(function), Rc::clone(&owner.scope));
        Value::Function(Rc::new(Closure { function, scope, class: Some(Rc::clone(owner)) }))
    })
}

/// Lets the decorators of a class change it, and answers what became of it.
async fn decorate(world: &Rc<World>, class: &Rc<ClassValue>) -> Flow<Value> {
    let itself = Value::Class(Rc::clone(class));
    let started: Rc<RefCell<Vec<Value>>> = Rc::default();
    let mut of_statics = Vec::new();
    let methods = &class.class.methods;
    for is_static in [true, false] {
        for method in methods.iter().filter(|method| method.is_static == is_static && !method.decorators.is_empty()) {
            // It may use `super`, wherever it is called from.
            let scope = Scope::inside(&class.scope);
            scope.declare(&CLASS.into(), itself.clone());
            scope.declare(&SUPER.into(), class.parent.clone().map_or(Value::Undefined, Value::Class));
            let mut value = closure(&method.function, &scope);
            let kind = match method.kind {
                MethodKind::Plain => "method",
                MethodKind::Getter => "getter",
                MethodKind::Setter => return Err(Stop::gap("a decorator of a setter")),
            };
            for decorator in method.decorators.iter().rev() {
                let decorator = evaluate(world, decorator, &class.scope).await?;
                let about = about_part(kind, &method.name, is_static, &started);
                let made = call(world, &decorator, None, vec![value.clone(), about]).await?;
                value = if made.is_nothing() { value } else { made };
            }
            if is_static && method.kind == MethodKind::Getter {
                return Err(Stop::gap("a decorator of a static getter"));
            }
            let methods = if is_static { &class.statics.fields } else { &class.decorated.methods };
            methods.borrow_mut().insert(Arc::clone(&method.name), value);
        }
        if is_static {
            of_statics = started.take();
        } else {
            class.decorated.initializers.replace(started.take());
        }
    }
    for field in class.class.fields.iter().filter(|field| !field.decorators.is_empty()) {
        if field.is_static {
            return Err(Stop::gap("a decorator of a static field"));
        }
        let mut changes = Vec::new();
        for decorator in field.decorators.iter().rev() {
            let decorator = evaluate(world, decorator, &class.scope).await?;
            let about = about_part("field", &field.name, false, &started);
            changes.push(call(world, &decorator, None, vec![Value::Undefined, about]).await?);
        }
        changes.retain(|change| !change.is_nothing());
        class.decorated.fields.borrow_mut().insert(Arc::clone(&field.name), changes);
        class.decorated.initializers.borrow_mut().append(&mut started.borrow_mut());
    }
    let mut made = itself.clone();
    for decorator in class.class.decorators.iter().rev() {
        let decorator = evaluate(world, decorator, &class.scope).await?;
        let about = about_part("class", &class.class.name, false, &started);
        let changed = call(world, &decorator, None, vec![made.clone(), about]).await?;
        made = if changed.is_nothing() { made } else { changed };
    }
    for initializer in of_statics.into_iter().chain(started.take()) {
        call(world, &initializer, Some(itself.clone()), Vec::new()).await?;
    }
    Ok(made)
}

/// What a decorator is told about the part it is written before.
fn about_part(kind: &str, name: &Name, is_static: bool, started: &Rc<RefCell<Vec<Value>>>) -> Value {
    let started = Rc::clone(started);
    let add = Value::native("addInitializer", move |_, arguments| {
        started.borrow_mut().extend(arguments.into_iter().take(1));
        std::future::ready(Ok(Value::Undefined))
    });
    let mut fields = vec![("kind", kind.into()), ("name", Value::Text(Arc::clone(name))), ("addInitializer", add)];
    if kind != "class" {
        fields.extend([("static", is_static.into()), ("private", name.starts_with('#').into())]);
    }
    Value::object(fields.into_iter().map(|(name, value)| (name.into(), value)).collect())
}

fn construct<'a>(
    world: &'a Rc<World>,
    class: &'a Rc<ClassValue>,
    this: &'a Rc<Object>,
    arguments: Vec<Value>,
) -> Running<'a, ()> {
    Box::pin(async move {
        match (&class.class.constructor, &class.parent) {
            (Some(constructor), parent) => {
                if parent.is_none() && class.error.is_none() {
                    initialize(world, class, &Value::Object(Rc::clone(this))).await?;
                }
                let this = Some(Value::Object(Rc::clone(this)));

                match run_function(world, constructor, &class.scope, this, Some(class), arguments).await? {
                    Value::Undefined => Ok(()),
                    _ => Err(Stop::gap("a constructor that returns something")),
                }
            }
            (None, Some(parent)) => {
                construct(world, parent, this, arguments).await?;
                initialize(world, class, &Value::Object(Rc::clone(this))).await
            }
            (None, None) => {
                if let Some(kind) = class.error {
                    become_error(world, this, kind, arguments).await?;
                }
                initialize(world, class, &Value::Object(Rc::clone(this))).await
            }
        }
    })
}

/// Makes an object of a class that extends one in Node, where the object lives. `target` is the class that `new` was asked of.
fn make_in_node<'a>(
    world: &'a Rc<World>,
    class: &'a Rc<ClassValue>,
    target: &'a Rc<ClassValue>,
    arguments: Vec<Value>,
) -> Running<'a, Value> {
    Box::pin(async move {
        let Some(constructor) = &class.class.constructor else {
            let this = make_above(world, class, target, arguments).await?;
            initialize(world, class, &this).await?;
            return Ok(this);
        };
        // `super` puts the object in here, as there is none before.
        let coming = Rc::new(Object::default());
        coming.fields.borrow_mut().insert(TARGET.into(), Value::Class(Rc::clone(target)));
        let this = Some(Value::Object(Rc::clone(&coming)));
        match run_function(world, constructor, &class.scope, this, Some(class), arguments).await? {
            Value::Undefined => {}
            _ => return Err(Stop::gap("a constructor that returns something")),
        }
        let what = "Must call super constructor in derived class before accessing 'this' or returning from derived constructor";
        coming.get(THIS).ok_or_else(|| Stop::named("ReferenceError", what.to_owned()))
    })
}

/// What `super(...)` does in a class that extends one in Node.
async fn make_above(world: &Rc<World>, class: &Rc<ClassValue>, target: &Rc<ClassValue>, arguments: Vec<Value>) -> Flow<Value> {
    if let Some(parent) = &class.parent {
        return make_in_node(world, parent, target, arguments).await;
    }
    let in_node = target.in_node.get().ok_or_else(|| Stop::gap("a class in Node that is not there yet"))?;
    in_node.make(world, target, &arguments).await
}

/// Gives a new object what the errors it extends have.
async fn become_error(world: &Rc<World>, this: &Rc<Object>, kind: &'static str, arguments: Vec<Value>) -> Flow<()> {
    let Value::Error(error) = builtins::construct(world, kind, arguments).await? else { return Ok(()) };
    let mut fields = this.fields.borrow_mut();
    fields.insert("name".into(), Value::Text(Arc::clone(&error.name)));
    fields.insert("message".into(), error.message.as_str().into());
    fields.extend(error.members.borrow().clone());
    Ok(())
}

/// Gives a new object the fields its class declares.
async fn initialize(world: &Rc<World>, class: &Rc<ClassValue>, this: &Value) -> Flow<()> {
    let scope = Scope::inside(&class.scope);
    scope.declare(&THIS.into(), this.clone());
    let this_value = || Some(this.clone());
    let initializers = class.decorated.initializers.borrow().clone();
    for initializer in initializers {
        call(world, &initializer, this_value(), Vec::new()).await?;
    }
    for field in class.class.fields.iter().filter(|field| !field.is_static) {
        let mut value = match &field.value {
            Some(value) => evaluate(world, value, &scope).await?,
            None => Value::Undefined,
        };
        let changes = class.decorated.fields.borrow().get(&field.name).cloned().unwrap_or_default();
        for change in changes {
            value = call(world, &change, this_value(), vec![value]).await?;
        }
        match this {
            Value::Object(this) => drop(this.fields.borrow_mut().insert(Arc::clone(&field.name), value)),
            _ if let Some(remote) = this.as_host::<Remote>() => remote.set_own(world, &field.name, value, true).await?,
            _ => {}
        }
    }
    Ok(())
}

/// The function an object gets from its class, and the class that declares it.
fn inherited(class: &Rc<ClassValue>, name: &str) -> Option<(Rc<ClassValue>, Arc<Function>, bool)> {
    let is_it = |method: &Method| !method.is_static && method.kind != MethodKind::Setter && &*method.name == name;
    let mut class = Some(class);
    while let Some(here) = class {
        if let Some(method) = here.class.methods.iter().find(|method| is_it(method)) {
            return Some((Rc::clone(here), Arc::clone(&method.function), method.kind == MethodKind::Getter));
        }
        class = here.parent.as_ref();
    }
    None
}

/// The function of a class or one it extends that is called when a member is read or changed.
fn accessor(class: &Rc<ClassValue>, name: &str, kind: MethodKind, is_static: bool) -> Option<(Rc<ClassValue>, Arc<Function>)> {
    let mut class = Some(class);
    while let Some(here) = class {
        let is_it = |method: &&Method| method.is_static == is_static && method.kind == kind && &*method.name == name;
        if let Some(method) = here.class.methods.iter().find(is_it) {
            return Some((Rc::clone(here), Arc::clone(&method.function)));
        }
        class = here.parent.as_ref();
    }
    None
}

/// Calls a method of a class, or what a decorator made of it.
fn begin_method(
    world: &Rc<World>,
    function: &Arc<Function>,
    owner: Rc<ClassValue>,
    this: Option<Value>,
    arguments: Vec<Value>,
) -> Local<Flow<Value>> {
    let decorated = function.name.as_ref().and_then(|name| owner.decorated.methods.borrow().get(name).cloned());
    match decorated {
        Some(decorated) => call(world, &decorated, this, arguments),
        None => begin(world, function, &Rc::clone(&owner.scope), this, Some(owner), arguments),
    }
}

// --- members ---

/// Reads `object.name`.
pub async fn member(world: &Rc<World>, object: &Value, name: &str) -> Flow<Value> {
    if object.is_nothing() {
        let message = format!("Cannot read properties of {} (reading '{name}')", object.to_text());
        return Err(Stop::type_error(message));
    }
    if let Value::Object(own) = object {
        if let Some(value) = own.get(name) {
            return Ok(value);
        }
        if let (Some(class), "constructor") = (&own.class, name) {
            return Ok(Value::Class(Rc::clone(class)));
        }
        let Some((owner, function, is_getter)) = own.class.as_ref().and_then(|class| inherited(class, name)) else {
            return if own.class.is_some() && name.starts_with('#') {
                Err(Stop::gap("a private member of another class"))
            } else if is_of_objects(name) {
                Err(Stop::gap(format_args!("reading {name} of an object")))
            } else {
                Ok(Value::Undefined)
            };
        };
        if is_getter {
            return begin_method(world, &function, owner, Some(object.clone()), Vec::new()).await;
        }
        return Ok(method_of(&owner, &function, name));
    }
    if let Some(remote) = object.as_host::<Remote>() {
        let Some(own) = remote.own.get() else { return remote.member(world, name).await };
        let field = own.fields.borrow().get(name).cloned();
        return match (field, inherited(&own.class, name)) {
            (Some(field), _) => Ok(field),
            (_, Some((owner, function, true))) => begin_method(world, &function, owner, Some(object.clone()), Vec::new()).await,
            (_, Some((owner, function, false))) => Ok(method_of(&owner, &function, name)),
            _ if name == "constructor" => Ok(Value::Class(Rc::clone(&own.class))),
            _ if name.starts_with('#') => Err(Stop::gap("a private member of another class")),
            _ => remote.member(world, name).await,
        };
    }
    if let Value::Error(error) = object
        && let Some(own) = &error.object
        && !matches!(name, "message" | "name" | "stack")
        && !error.members.borrow().contains_key(name)
    {
        return Box::pin(member(world, &Value::Object(Rc::clone(own)), name)).await;
    }
    if let Some(proxy) = object.as_host::<Proxy>() {
        return Box::pin(proxy.member(world, &name.into())).await;
    }
    if let Value::Class(class) = object
        && let Some((owner, function)) = accessor(class, name, MethodKind::Getter, true)
    {
        return begin(world, &function, &Rc::clone(&owner.scope), Some(object.clone()), Some(owner), Vec::new()).await;
    }
    if let Value::Host(host) = object {
        if !matches!(name, "length" | "byteLength") {
            bridge::read(world, std::slice::from_ref(object)).await?;
        }
        return Ok(host.get(name).unwrap_or_else(|| bound(object, name)));
    }
    if let Value::Class(class) = object
        && let Some(in_node) = class.in_node.get()
        && !has_static(class, name)
        && !matches!(name, "name" | "prototype")
    {
        return in_node.member(world, name).await;
    }
    builtins::member(object, name)
}

/// Whether a class of the test has a static member, itself or from one it extends.
fn has_static(class: &Rc<ClassValue>, name: &str) -> bool {
    class.statics.fields.borrow().contains_key(name) || class.parent.as_ref().is_some_and(|parent| has_static(parent, name))
}

/// Whether the test has the member itself, of an object in Node that its class made.
fn is_own(object: &Value, name: &str) -> bool {
    object.as_host::<Remote>().is_some_and(|remote| {
        remote.own.get().is_some_and(|own| own.fields.borrow().contains_key(name) || inherited(&own.class, name).is_some())
    })
}

/// Whether every object has the member `name` in JavaScript.
pub fn is_of_objects(name: &str) -> bool {
    matches!(
        name,
        "constructor"
            | "hasOwnProperty"
            | "isPrototypeOf"
            | "propertyIsEnumerable"
            | "toLocaleString"
            | "toString"
            | "valueOf"
            | "__proto__"
            | "__defineGetter__"
            | "__defineSetter__"
            | "__lookupGetter__"
            | "__lookupSetter__"
    )
}

/// A method that was taken from its object, and still belongs to it.
fn bound(object: &Value, name: &str) -> Value {
    let (owner, name) = (object.clone(), Name::from(name));
    Value::Native(Rc::new(Native {
        name: "method",
        body: Box::new(move |world, arguments| {
            let (object, name) = (owner.clone(), Arc::clone(&name));
            Box::pin(async move { call_member(&world, &object, &name, arguments).await })
        }),
        members: [(OWNER.into(), object.clone())].into_iter().collect(),
    }))
}

/// Calls `object.name(...)`.
pub fn call_member<'a>(world: &'a Rc<World>, object: &'a Value, name: &'a Name, arguments: Vec<Value>) -> Running<'a, Value> {
    Box::pin(async move {
        match object {
            Value::Undefined | Value::Null => member(world, object, name).await,
            Value::Object(own) => {
                let field = own.get(name);
                if let Some(function) = field {
                    if !function.is_function() && !matches!(function, Value::Host(_)) {
                        return Err(Stop::type_error(format!("{name} is not a function")));
                    }
                    return call(world, &function, Some(object.clone()), arguments).await;
                }
                match own.class.as_ref().and_then(|class| inherited(class, name)) {
                    Some((owner, function, false)) => {
                        begin_method(world, &function, owner, Some(object.clone()), arguments).await
                    }
                    Some((_, _, true)) => {
                        let function = member(world, object, name).await?;
                        call(world, &function, Some(object.clone()), arguments).await
                    }
                    None if matches!(&**name, "hasOwnProperty" | "toString") => {
                        builtins::call_method(world, object, name, arguments).await
                    }
                    None if is_of_objects(name) => Err(Stop::missing(name)),
                    None => Err(Stop::type_error(format!("{name} is not a function"))),
                }
            }
            Value::Error(error)
                if let Some(own) = &error.object
                    && own.class.as_ref().is_some_and(|class| inherited(class, name).is_some()) =>
            {
                call_member(world, &Value::Object(Rc::clone(own)), name, arguments).await
            }
            Value::Host(_) if is_own(object, name) => {
                let function = member(world, object, name).await?;
                call(world, &function, Some(object.clone()), arguments).await
            }
            Value::Host(host) => {
                // A part of a buffer is made in Node.
                if !matches!(&**name, "slice" | "subarray") {
                    bridge::read(world, std::slice::from_ref(object)).await?;
                }
                if object.as_host::<Remote>().is_none() {
                    bridge::read(world, &arguments).await?;
                }
                let answer = Rc::clone(host).call(Rc::clone(world), Arc::clone(name), arguments).await?;
                browser::slow_down(world, host.kind(), name).await;
                Ok(answer)
            }
            Value::Class(own_class) => {
                let mut class = Some(own_class);
                while let Some(here) = class {
                    let function = here.statics.fields.borrow().get(name).cloned();
                    if let Some(function) = function {
                        return call(world, &function, Some(object.clone()), arguments).await;
                    }
                    class = here.parent.as_ref();
                }
                if let Some(in_node) = own_class.in_node.get()
                    && accessor(own_class, name, MethodKind::Getter, true).is_none()
                {
                    let found = in_node.invoke(world, name, Some(name), &arguments, false).await?;
                    return Ok(bridge::as_promise(world, found).await);
                }
                let function = member(world, object, name).await?;
                call(world, &function, Some(object.clone()), arguments).await
            }
            Value::Native(native) if native.members.contains_key(name) => {
                call(world, &native.members[name], None, arguments).await
            }
            Value::Function(_) | Value::Native(_) if let Some(answer) = call_as(world, object, name, &arguments) => answer.await,
            _ => builtins::call_method(world, object, name, arguments).await,
        }
    })
}

/// `call`, `apply` and `bind` of a function.
fn call_as(world: &Rc<World>, function: &Value, name: &str, arguments: &[Value]) -> Option<Local<Flow<Value>>> {
    let (this, given) = arguments.split_first().map_or((None, &[][..]), |(this, given)| (Some(this.clone()), given));
    let given = given.to_vec();
    if let (Value::Native(native), Some(this), "call" | "apply" | "bind") = (function, &this, name)
        && !this.is_nothing()
        && (native.members.get(OWNER).is_some_and(|owner| !this.is_identical(owner))
            || native.name == "from" && !matches!(this, Value::Native(made) if made.name == "Array"))
    {
        return Some(Box::pin(std::future::ready(Err(Stop::gap("a method on another object than its own")))));
    }
    match name {
        "call" => Some(call(world, function, this, given)),
        "apply" => {
            let given = given.first().map_or_else(|| Ok(Vec::new()), builtins::iterate);
            Some(match given {
                Ok(given) => call(world, function, this, given),
                Err(stop) => Box::pin(std::future::ready(Err(stop))),
            })
        }
        "bind" => {
            let function = function.clone();
            let bound = Value::native("bound", move |world, arguments| {
                call(&world, &function, this.clone(), given.iter().cloned().chain(arguments).collect())
            });
            Some(Box::pin(std::future::ready(Ok(bound))))
        }
        _ => None,
    }
}

pub async fn set_member(world: &Rc<World>, object: &Value, key: &Value, value: Value) -> Flow<()> {
    if key.as_text().is_some_and(|key| &**key == "__proto__") {
        return Err(Stop::gap("changing what an object inherits from"));
    }
    let remote = object.as_host::<Remote>();
    let (class, is_static) = match object {
        Value::Host(_) => (remote.as_ref().and_then(|remote| Some(&remote.own.get()?.class)), false),
        Value::Object(own) => (own.class.as_ref(), false),
        Value::Class(class) => (Some(class), true),
        _ => (None, false),
    };
    if let Some((owner, function)) = class.and_then(|class| accessor(class, &key.to_key(), MethodKind::Setter, is_static)) {
        let set = begin(world, &function, &Rc::clone(&owner.scope), Some(object.clone()), Some(owner), vec![value]);
        return set.await.map(drop);
    }
    match object {
        Value::Host(_) if let Some(proxy) = object.as_host::<Proxy>() => proxy.set(world, key, value).await,
        Value::Host(_) if let Some(remote) = &remote => remote.set_own(world, &key.to_text(), value, false).await,
        Value::Object(object) => {
            let key = object.key(key.to_key());
            object.fields.borrow_mut().insert(key, value);
            Ok(())
        }
        Value::Class(class) => {
            class.statics.fields.borrow_mut().insert(key.to_key(), value);
            Ok(())
        }
        Value::List(items) => {
            let Some(index) = builtins::index(key) else {
                if &*key.to_key() == "length" {
                    let length = builtins::index(&value).filter(|length| *length <= builtins::MOST_ITEMS);
                    let length = length.ok_or_else(|| Stop::gap("a list of such a length"))?;
                    if length > items.borrow().len() {
                        items.has_gaps.set(true);
                    }
                    items.borrow_mut().resize(length, Value::Undefined);
                } else if matches!(key, Value::Number(_)) || &*key.to_key() == "constructor" {
                    return Err(Stop::gap(format_args!("setting {} of a list", key.to_text())));
                } else {
                    items.members.borrow_mut().insert(key.to_key(), value);
                }
                return Ok(());
            };
            let has_gaps = &items.has_gaps;
            let mut items = items.borrow_mut();
            if index > items.len() {
                if index > builtins::MOST_ITEMS {
                    return Err(Stop::gap("a list this long"));
                }
                has_gaps.set(true);
            }
            if index >= items.len() {
                items.resize(index + 1, Value::Undefined);
            }
            items[index] = value;
            Ok(())
        }
        Value::Undefined | Value::Null => {
            let message = format!("Cannot set properties of {} (setting '{}')", object.to_text(), key.to_text());
            Err(Stop::type_error(message))
        }
        // Errors are shared, and what they are is fixed. What a project adds is not.
        Value::Error(error) if !matches!(&*key.to_text(), "message" | "name" | "stack") => {
            error.members.borrow_mut().insert(key.to_key(), value);
            Ok(())
        }
        Value::Regex(regex) if &*key.to_text() == "lastIndex" => {
            regex.last.set(builtins::index(&value).ok_or_else(|| Stop::gap("such a lastIndex"))?);
            Ok(())
        }
        Value::Host(_) if let Some(address) = object.as_host::<Address>() => address.set(&key.to_text(), &value),
        other => Err(Stop::gap(format_args!("setting a member of {}", other.show()))),
    }
}

// --- expressions ---

async fn items(world: &Rc<World>, items: &[Item], scope: &Rc<Scope>) -> Flow<Vec<Value>> {
    let mut values = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Item::One(value) => values.push(evaluate(world, value, scope).await?),
            Item::Spread(list) => {
                let list = evaluate(world, list, scope).await?;
                values.extend(Steps::over(world, list).await?.all(world).await?);
            }
        }
    }
    Ok(values)
}

pub fn evaluate<'a>(world: &'a Rc<World>, expr: &'a Expr, scope: &'a Rc<Scope>) -> Running<'a, Value> {
    Box::pin(async move { evaluate_kind(world, expr, scope).await.map_err(|stop| stop.at(|| scope.place(expr.at))) })
}

/// The members of an object that is written out.
async fn object(world: &Rc<World>, entries: &[Entry], scope: &Rc<Scope>) -> Flow<Fields> {
    let mut fields = Fields::default();
    for entry in entries {
        match entry {
            Entry::Field { key, value } => {
                let key = evaluate(world, key, scope).await?.to_key();
                if &*key == "__proto__" {
                    return Err(Stop::gap("saying what an object inherits from"));
                }
                fields.insert(key, evaluate(world, value, scope).await?);
            }
            Entry::Spread(value) => match evaluate(world, value, scope).await? {
                Value::Object(other) if other.has_accessors() => return Err(Stop::gap("spreading an object with accessors")),
                Value::Object(other) => fields.extend(other.fields.borrow().clone()),
                Value::List(list) => {
                    fields.extend(list.borrow().iter().enumerate().map(|(at, item)| (at.to_string().into(), item.clone())));
                }
                _ => {}
            },
        }
    }
    Ok(fields)
}

fn meeting(scope: &Scope) -> Flow<Rc<Meeting>> {
    scope.get(MEETING).and_then(|value| value.as_host()).ok_or_else(|| Stop::error("nobody goes through this"))
}

/// The same as `evaluate`, without a future where none is needed.
async fn now(world: &Rc<World>, expr: &Expr, scope: &Rc<Scope>) -> Flow<Value> {
    match quick(world, expr, scope) {
        Some(value) => Ok(value),
        None => evaluate(world, expr, scope).await,
    }
}

/// What an expression is that only looks at variables, numbers, lists and bytes: loops over pixels are made of these.
/// It changes nothing, so whoever gets no answer can evaluate the whole expression again.
fn quick(world: &World, expr: &Expr, scope: &Scope) -> Option<Value> {
    match &expr.kind {
        ExprKind::Bool(value) => Some(Value::Bool(*value)),
        ExprKind::Number(value) => Some(Value::Number(*value)),
        ExprKind::Name(name) => variable(world, scope, name),
        ExprKind::Member { object, key, optional: false } => {
            let ExprKind::Name(name) = &object.kind else { return None };
            let object = scope.get(name)?;
            if let ExprKind::Text(key) = &key.kind {
                return match &object {
                    Value::List(list) if &**key == "length" => Some(list.borrow().len().into()),
                    Value::Host(host) if &**key == "length" => match object.as_host::<Remote>() {
                        Some(remote) => remote.at_hand(key, None),
                        None => object.as_host::<Bytes>().and_then(|_| host.get(key)),
                    },
                    _ => None,
                };
            }
            let index = builtins::index(&quick(world, key, scope)?)?;
            match &object {
                Value::List(list) => Some(list.borrow().get(index).cloned().unwrap_or_default()),
                other => {
                    if let Some(remote) = other.as_host::<Remote>() {
                        return remote.at_hand("", Some(index));
                    }
                    let bytes = other.as_host::<Bytes>().filter(|bytes| !bytes.is_unread())?;
                    Some(bytes.content().get(index).map_or(Value::Undefined, |byte| f64::from(*byte).into()))
                }
            }
        }
        ExprKind::Unary(Unary::Not, value) => Some((!quick(world, value, scope)?.is_true()).into()),
        ExprKind::Binary(operator, a, b) if is_plain(b) => {
            let (Value::Number(a), Value::Number(b)) = (quick(world, a, scope)?, quick(world, b, scope)?) else { return None };
            calculate(*operator, a, b)
        }
        ExprKind::Logical(operator, a, b) if is_plain(b) => {
            let first = quick(world, a, scope)?;
            let is_enough = match operator {
                Logical::And => !first.is_true(),
                Logical::Or => first.is_true(),
                Logical::Default => !first.is_nothing(),
            };
            if is_enough { Some(first) } else { quick(world, b, scope) }
        }
        _ => None,
    }
}

/// Whether it is worth looking at what stands before it.
fn is_plain(expr: &Expr) -> bool {
    matches!(
        expr.kind,
        ExprKind::Bool(_)
            | ExprKind::Number(_)
            | ExprKind::Name(_)
            | ExprKind::Member { .. }
            | ExprKind::Unary(..)
            | ExprKind::Binary(..)
            | ExprKind::Logical(..)
    )
}

fn calculate(operator: Binary, a: f64, b: f64) -> Option<Value> {
    Some(match operator {
        Binary::Add => (a + b).into(),
        Binary::Subtract => (a - b).into(),
        Binary::Multiply => (a * b).into(),
        Binary::Divide => (a / b).into(),
        Binary::Less => (a < b).into(),
        Binary::LessOrEqual => (a <= b).into(),
        Binary::Greater => (a > b).into(),
        Binary::GreaterOrEqual => (a >= b).into(),
        Binary::Equal => (a == b).into(),
        Binary::NotEqual => (a != b).into(),
        _ => return None,
    })
}

/// Changes a number in a variable, as `i++` and `sum += list[i]` do, and answers whether that was all there was to do.
fn counted(world: &World, expr: &Expr, scope: &Scope) -> bool {
    let ExprKind::Update { target, operator, value, .. } = &expr.kind else { return false };
    let ExprKind::Name(name) = &target.kind else { return false };
    let Some(Value::Number(old)) = scope.get(name) else { return false };
    let Some(Value::Number(more)) = quick(world, value, scope) else { return false };
    calculate(*operator, old, more).is_some_and(|new| scope.assign(name, new))
}

async fn evaluate_kind(world: &Rc<World>, expr: &Expr, scope: &Rc<Scope>) -> Flow<Value> {
    let two = async |a, b| Flow::Ok((now(world, a, scope).await?, now(world, b, scope).await?));
    Ok(match &expr.kind {
        ExprKind::Undefined => Value::Undefined,
        ExprKind::Null => Value::Null,
        ExprKind::Bool(value) => Value::Bool(*value),
        ExprKind::Number(value) => Value::Number(*value),
        ExprKind::Text(value) => Value::Text(Arc::clone(value)),
        ExprKind::Regex { source, flags } => builtins::regex(Arc::clone(source), Arc::clone(flags))?,
        ExprKind::Template { texts, values } => {
            let mut whole = String::new();
            for (index, text) in texts.iter().enumerate() {
                whole.push_str(text);
                if let Some(value) = values.get(index) {
                    whole.push_str(&bridge::text(world, &evaluate(world, value, scope).await?).await?);
                }
            }
            whole.into()
        }
        ExprKind::List(list) => Value::list(items(world, list, scope).await?),
        ExprKind::Object(entries) => Value::object(object(world, entries, scope).await?),
        ExprKind::ObjectWithAccessors { accessors, entries } => {
            let fields = object(world, entries, scope).await?;
            let Value::Class(class) = define_class(world, accessors, scope).await? else {
                return Err(Stop::error("an object is no class"));
            };
            Value::Object(Rc::new(Object { class: Some(class), fields: RefCell::new(fields), ignores_case: false }))
        }
        ExprKind::BigInt(digits) => Big::read(digits)?,
        ExprKind::Texts { texts, raw } => builtins::texts(texts, raw),
        ExprKind::Yield(value) => {
            let value = evaluate(world, value, scope).await?;
            meeting(scope)?.hand_over(arrived(world, value).await?).await?
        }
        ExprKind::YieldAll(value) => {
            let mut steps = Steps::over(world, evaluate(world, value, scope).await?).await?;
            loop {
                match steps.step(world).await? {
                    Ok(value) => meeting(scope)?.hand_over(value).await?,
                    Err(returned) => break returned,
                };
            }
        }
        ExprKind::Function(function) => match &function.name {
            // It sees itself, whatever becomes of its name outside.
            Some(name) => {
                let inner = Scope::inside(scope);
                let itself = closure(function, &inner);
                inner.declare(name, itself.clone());
                itself
            }
            None => closure(function, scope),
        },
        ExprKind::Class(class) => define_class(world, class, scope).await?,
        ExprKind::InPage(source) => Value::InPage(Arc::clone(source)),
        ExprKind::Gap(what) => return Err(Stop::gap(what)),
        ExprKind::Name(name) => match variable(world, scope, name) {
            Some(value) => value,
            None if &**name == THIS => Value::Undefined,
            None => return Err(Stop::named("ReferenceError", format!("{name} is not defined"))),
        },
        ExprKind::Member { object, key, optional } => {
            if is_super(object) {
                return Err(Stop::gap("reading a member of `super`"));
            }
            let object = now(world, object, scope).await?;
            if *optional && object.is_nothing() {
                return Err(Stop::Nothing);
            }
            let key = now(world, key, scope).await?;
            return match (&object, builtins::index(&key)) {
                (Value::List(list), Some(index)) => Ok(list.borrow().get(index).cloned().unwrap_or_default()),
                _ => member(world, &object, &key.to_key()).await,
            };
        }
        ExprKind::Call { callee, arguments, optional } => {
            return evaluate_call(world, callee, arguments, *optional, false, scope).await;
        }
        ExprKind::Chain(inner) => match evaluate(world, inner, scope).await {
            Err(Stop::Nothing) => Value::Undefined,
            other => return other,
        },
        ExprKind::New { class, arguments } => {
            let class = evaluate(world, class, scope).await?;
            let arguments = items(world, arguments, scope).await?;
            match &class {
                Value::Class(class) if class.in_node.get().is_some() => make_in_node(world, class, class, arguments).await?,
                Value::Class(class) => {
                    let this = Rc::new(Object { class: Some(Rc::clone(class)), ..Object::default() });
                    construct(world, class, &this, arguments).await?;
                    if class.error.is_none() {
                        return Ok(Value::Object(this));
                    }
                    let [name, message] = ["name", "message"].map(|name| Value::Object(Rc::clone(&this)).field(name).to_text());
                    let Value::Error(error) = builtins::error(&name, &message) else { return Ok(Value::Object(this)) };
                    let at = Some(scope.place(expr.at));
                    Value::Error(Rc::new(Thrown { at, object: Some(this), ..(*error).clone() }))
                }
                Value::Native(native) => {
                    bridge::read(world, &arguments).await?;
                    // An error says where it was made, not where it was thrown.
                    return Ok(match builtins::construct(world, native.name, arguments).await? {
                        Value::Error(error) if error.at.is_none() => {
                            Value::Error(Rc::new(Thrown { at: Some(scope.place(expr.at)), ..(*error).clone() }))
                        }
                        made => made,
                    });
                }
                other if let Some(remote) = other.as_host::<Remote>() => remote.construct(world, &arguments).await?,
                Value::Function(_) => return Err(Stop::gap("`new` with a function that is no class")),
                other => return Err(Stop::type_error(format!("{} is not a constructor", other.show()))),
            }
        }
        ExprKind::Unary(operator, value) => {
            // `typeof` is the one thing that may ask for a name nobody declared.
            if let (Unary::TypeOf, ExprKind::Name(name)) = (operator, &value.kind)
                && variable(world, scope, name).is_none()
            {
                return Ok("undefined".into());
            }
            let value = evaluate(world, value, scope).await?;
            match operator {
                Unary::Not => (!value.is_true()).into(),
                Unary::Negative if let Some(big) = value.as_host::<Big>() => big.negative(),
                Unary::Flip if let Some(big) = value.as_host::<Big>() => big.flipped(),
                Unary::Negative => (-bridge::number(world, &value).await?).into(),
                Unary::Number => bridge::number(world, &value).await?.into(),
                Unary::TypeOf => value.type_name().into(),
                Unary::Nothing => Value::Undefined,
                Unary::Flip => f64::from(!builtins::bits(&value)).into(),
            }
        }
        ExprKind::Binary(operator, a, b) => {
            let (a, b) = two(a, b).await?;
            if let (Binary::In, Some(proxy)) = (operator, b.as_host::<Proxy>()) {
                return proxy.has(world, &a).await.map(Into::into);
            }
            if let (Binary::InstanceOf, Some(remote)) = (operator, a.as_host::<Remote>())
                && let Some(answer) = remote.is_made_by(world, &b).await?
            {
                return Ok(answer);
            }
            for value in [&a, &b] {
                if value.as_host::<Bytes>().is_some() {
                    bridge::read(world, std::slice::from_ref(value)).await?;
                }
            }
            binary(*operator, &a, &b)?
        }
        ExprKind::Logical(operator, a, b) => {
            let first = now(world, a, scope).await?;
            let is_enough = match operator {
                Logical::And => !first.is_true(),
                Logical::Or => first.is_true(),
                Logical::Default => !first.is_nothing(),
            };
            if is_enough { first } else { now(world, b, scope).await? }
        }
        ExprKind::Conditional(parts) => {
            let [condition, then, otherwise] = &**parts;
            let chosen = if evaluate(world, condition, scope).await?.is_true() { then } else { otherwise };
            evaluate(world, chosen, scope).await?
        }
        ExprKind::Assign { target, value } => {
            let target = Target::find(world, target, scope).await?;
            let value = evaluate(world, value, scope).await?;
            target.set(world, scope, value.clone()).await?;
            value
        }
        ExprKind::TakeApart { pattern, targets, value } => {
            let value = evaluate(world, value, scope).await?;
            let parts = Scope::inside(scope);
            bind(world, &parts, pattern, value.clone()).await?;
            for (name, target) in targets {
                let part = parts.get(name).unwrap_or_default();
                Target::find(world, target, scope).await?.set(world, scope, part).await?;
            }
            value
        }
        ExprKind::Delete(member) => {
            match Target::find(world, member, scope).await? {
                Target::Member { object: Value::Object(object), key } => {
                    let key = object.key(key.to_key());
                    object.fields.borrow_mut().shift_remove(&*key);
                }
                _ => return Err(Stop::gap("deleting a member of this")),
            }
            true.into()
        }
        ExprKind::Update { target, operator, value, answers_old } => {
            let target = Target::find(world, target, scope).await?;
            let old = target.get(world, scope).await?;
            let new = binary(*operator, &old, &evaluate(world, value, scope).await?)?;
            target.set(world, scope, new.clone()).await?;
            if *answers_old { builtins::to_number(&old).into() } else { new }
        }
        ExprKind::Start(work) => {
            let (world, work, scope) = (Rc::clone(world), work.clone(), Rc::clone(scope));
            let begun = Rc::clone(&world);
            Value::Promise(start(&begun, Box::pin(async move { evaluate(&world, &work, &scope).await })).await)
        }
        ExprKind::Wait(value) => match &value.kind {
            ExprKind::Call { callee, arguments, optional } => {
                let called = evaluate_call(world, callee, arguments, *optional, true, scope).await;
                awaited(world, called.map_err(|stop| stop.at(|| scope.place(value.at)))?).await?
            }
            _ => awaited(world, evaluate(world, value, scope).await?).await?,
        },
        ExprKind::Together(list) => {
            let parts = list.iter().map(|item| -> Running<Vec<Value>> {
                Box::pin(async move {
                    match item {
                        Item::One(value) => Ok(vec![finish(world, evaluate(world, value, scope).await?).await?]),
                        Item::Spread(list) => {
                            let list = {
                                let list = evaluate(world, list, scope).await?;
                                bridge::read(world, std::slice::from_ref(&list)).await?;
                                builtins::iterate(&list)?
                            };
                            for item in &list {
                                if let Value::Promise(promise) = item {
                                    promise.is_awaited.set(true);
                                }
                            }
                            let mut values = Vec::with_capacity(list.len());
                            for item in list {
                                values.push(finish(world, item).await?);
                            }
                            Ok(values)
                        }
                    }
                })
            });
            let values = together(parts.collect()).await?;
            bridge::sync(world).await?;
            Value::list(values.into_iter().flatten())
        }
    })
}

fn is_super(expr: &Expr) -> bool {
    matches!(&expr.kind, ExprKind::Name(name) if &**name == SUPER)
}

/// What a name stands for where it is used.
fn variable(world: &World, scope: &Scope, name: &str) -> Option<Value> {
    scope.get(name).or_else(|| world.globals.get(name.strip_prefix(GLOBAL)?))
}

async fn evaluate_call(
    world: &Rc<World>,
    callee: &Expr,
    arguments: &[Item],
    optional: bool,
    awaited: bool,
    scope: &Rc<Scope>,
) -> Flow<Value> {
    if is_super(callee) {
        let arguments = items(world, arguments, scope).await?;
        let (Some(Value::Object(this)), Some(Value::Class(class))) = (scope.get(THIS), scope.get(CLASS)) else {
            return Err(Stop::error("'super' keyword unexpected here"));
        };
        if class.in_node.get().is_some() {
            let Some(Value::Class(target)) = this.get(TARGET) else {
                return Err(Stop::named("ReferenceError", "Super constructor may only be called once".to_owned()));
            };
            let made = make_above(world, &class, &target, arguments).await?;
            this.fields.borrow_mut().insert(THIS.into(), made.clone());
            scope.assign(THIS, made.clone());
            initialize(world, &class, &made).await?;
            return Ok(Value::Undefined);
        }
        if let Some(parent) = &class.parent {
            construct(world, parent, &this, arguments).await?;
        } else if let Some(kind) = class.error {
            become_error(world, &this, kind, arguments).await?;
        }
        initialize(world, &class, &Value::Object(this)).await?;
        return Ok(Value::Undefined);
    }
    let ExprKind::Member { object, key, optional: optional_member } = &callee.kind else {
        let function = evaluate(world, callee, scope).await?;
        if optional && function.is_nothing() {
            return Err(Stop::Nothing);
        }
        let arguments = items(world, arguments, scope).await?;
        if !function.is_function() && !matches!(function, Value::Host(_)) {
            let name = if let ExprKind::Name(name) = &callee.kind { name.to_string() } else { function.show() };
            return Err(Stop::type_error(format!("{name} is not a function")));
        }
        *world.calling.borrow_mut() = Some(scope.place(callee.at));
        return match (&function, function.as_host::<Remote>()) {
            (Value::Function(closure), _) if awaited => {
                run_function(world, &closure.function, &closure.scope, None, closure.class.as_ref(), arguments).await
            }
            (_, Some(remote)) if awaited => {
                let title = if let ExprKind::Name(name) = &callee.kind { name } else { "function" };
                remote.invoke(world, title, None, &arguments, true).await
            }
            _ => call(world, &function, None, arguments).await,
        };
    };
    if is_super(object) {
        let name = evaluate(world, key, scope).await?.to_text();
        let arguments = items(world, arguments, scope).await?;
        let found = match scope.get(SUPER) {
            Some(Value::Class(parent)) => inherited(&parent, &name),
            _ => None,
        };
        if found.is_none()
            && let Some(Value::Class(class)) = scope.get(CLASS)
            && let Some(in_node) = class.in_node.get()
            && let Some(remote) = scope.get(THIS).and_then(|this| this.as_host::<Remote>())
        {
            let found = remote.invoke_super(world, in_node, &name, &arguments).await?;
            return wait(bridge::as_promise(world, found).await).await;
        }
        let Some((owner, function, _)) = found else {
            return Err(Stop::type_error(format!("(intermediate value).{name} is not a function")));
        };
        return wait(begin_method(world, &function, owner, scope.get(THIS), arguments).await?).await;
    }
    let object = evaluate(world, object, scope).await?;
    if *optional_member && object.is_nothing() {
        return Err(Stop::Nothing);
    }
    let key = evaluate(world, key, scope).await?;
    if optional && member(world, &object, &key.to_key()).await?.is_nothing() {
        return Err(Stop::Nothing);
    }
    let arguments = items(world, arguments, scope).await?;
    if let (Value::List(list), Some(index)) = (&object, builtins::index(&key)) {
        let function = list.borrow().get(index).cloned().unwrap_or_default();
        return call(world, &function, None, arguments).await;
    }
    let name = key.to_key();
    *world.calling.borrow_mut() = Some(scope.place(callee.at));
    if let Some(remote) = object.as_host::<Remote>().filter(|_| !is_own(&object, &name)) {
        let found = remote.invoke(world, &name, Some(&name), &arguments, awaited).await?;
        return Ok(bridge::as_promise(world, found).await);
    }
    if matches!(&object, Value::Host(host) if host.takes_time(&name)) && !awaited && !is_own(&object, &name) {
        world.is_answer_used.set(true);
        // What takes time goes on while the test does something else.
        let (world, object) = (Rc::clone(world), object.clone());
        let begun = Rc::clone(&world);
        let promise = start(&begun, Box::pin(async move { call_member(&world, &object, &name, arguments).await })).await;
        let outcome = promise.outcome.borrow().clone();
        // One that is over already is heard right here.
        promise.is_awaited.set(outcome.is_some());
        return outcome.unwrap_or(Ok(Value::Promise(promise)));
    }
    world.is_answer_used.set(!std::ptr::eq(world.unused.get(), callee));
    call_member(world, &object, &name, arguments).await
}

/// Runs everything at once. The first failure ends the wait, as in `Promise.all`.
async fn together<T>(mut parts: Vec<Running<'_, T>>) -> Flow<Vec<T>> {
    let mut done: Vec<Option<T>> = parts.iter().map(|_| None).collect();
    poll_fn(|context| {
        for (part, done) in parts.iter_mut().zip(&mut done) {
            if done.is_none()
                && let Poll::Ready(outcome) = part.as_mut().poll(context)
            {
                match outcome {
                    Ok(value) => *done = Some(value),
                    Err(stop) => return Poll::Ready(Err(stop)),
                }
            }
        }
        if done.iter().all(Option::is_some) { Poll::Ready(Ok(())) } else { Poll::Pending }
    })
    .await?;
    Ok(done.into_iter().flatten().collect())
}

/// Where an assignment goes.
enum Target {
    Variable(Name),
    Member { object: Value, key: Value },
}

impl Target {
    async fn find(world: &Rc<World>, target: &Expr, scope: &Rc<Scope>) -> Flow<Self> {
        match &target.kind {
            ExprKind::Name(name) => Ok(Self::Variable(Arc::clone(name))),
            ExprKind::Member { object, key, .. } => {
                let object = evaluate(world, object, scope).await?;
                Ok(Self::Member { object, key: evaluate(world, key, scope).await? })
            }
            _ => Err(Stop::gap("assigning to this")),
        }
    }

    async fn get(&self, world: &Rc<World>, scope: &Rc<Scope>) -> Flow<Value> {
        match self {
            Self::Variable(name) => scope.get(name).ok_or_else(|| undefined(name)),
            Self::Member { object, key } => match (object, builtins::index(key)) {
                (Value::List(list), Some(index)) => Ok(list.borrow().get(index).cloned().unwrap_or_default()),
                _ => member(world, object, &key.to_key()).await,
            },
        }
    }

    async fn set(&self, world: &Rc<World>, scope: &Rc<Scope>, value: Value) -> Flow<()> {
        match self {
            Self::Variable(name) => {
                if scope.assign(name, value) {
                    Ok(())
                } else {
                    Err(undefined(name))
                }
            }
            Self::Member { object, key } => set_member(world, object, key, value).await,
        }
    }
}

fn undefined(name: &str) -> Stop {
    Stop::named("ReferenceError", format!("{name} is not defined"))
}

fn binary(operator: Binary, a: &Value, b: &Value) -> Flow<Value> {
    if !matches!(operator, Binary::Equal | Binary::NotEqual | Binary::LooselyEqual | Binary::LooselyNotEqual) {
        for value in [a, b] {
            if value.as_host::<Remote>().is_some() {
                return Err(Stop::gap("calculating with something that lives in Node"));
            }
        }
    }
    if let Some(answer) = bigint::binary(operator, a, b) {
        return answer;
    }
    let numbers = |compute: fn(f64, f64) -> f64| compute(builtins::to_number(a), builtins::to_number(b)).into();
    let ordered = |is_it: fn(Ordering) -> bool, numbers: fn(&f64, &f64) -> bool| match (a, b) {
        (Value::Text(a), Value::Text(b)) => is_it(a.encode_utf16().cmp(b.encode_utf16())).into(),
        _ => numbers(&builtins::to_number(a), &builtins::to_number(b)).into(),
    };
    let is_plain = |value: &Value| matches!(value, Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_));
    Ok(match operator {
        Binary::Add if is_plain(a) && is_plain(b) => numbers(|a, b| a + b),
        Binary::Add => format!("{}{}", builtins::to_text(a), builtins::to_text(b)).into(),
        Binary::Subtract => numbers(|a, b| a - b),
        Binary::Multiply => numbers(|a, b| a * b),
        Binary::Divide => numbers(|a, b| a / b),
        Binary::Remainder => numbers(|a, b| a % b),
        Binary::Power => numbers(builtins::power),
        Binary::Equal => a.is_same(b).into(),
        Binary::NotEqual => (!a.is_same(b)).into(),
        Binary::LooselyEqual => a.is_loosely_same(b).into(),
        Binary::LooselyNotEqual => (!a.is_loosely_same(b)).into(),
        Binary::Less => ordered(Ordering::is_lt, f64::lt),
        Binary::LessOrEqual => ordered(Ordering::is_le, f64::le),
        Binary::Greater => ordered(Ordering::is_gt, f64::gt),
        Binary::GreaterOrEqual => ordered(Ordering::is_ge, f64::ge),
        Binary::BitAnd => f64::from(builtins::bits(a) & builtins::bits(b)).into(),
        Binary::BitOr => f64::from(builtins::bits(a) | builtins::bits(b)).into(),
        Binary::BitXor => f64::from(builtins::bits(a) ^ builtins::bits(b)).into(),
        // Only the last five bits of how far count, as these do anyway.
        Binary::ShiftLeft => f64::from(builtins::bits(a).wrapping_shl(builtins::bits(b).cast_unsigned())).into(),
        Binary::ShiftRight => f64::from(builtins::bits(a).wrapping_shr(builtins::bits(b).cast_unsigned())).into(),
        Binary::ShiftRightUnsigned => {
            f64::from(builtins::bits(a).cast_unsigned().wrapping_shr(builtins::bits(b).cast_unsigned())).into()
        }
        Binary::InstanceOf => super::expect::is_made_by(a, b)?.into(),
        Binary::In => match b {
            Value::Object(object) => {
                let key = object.key(a.to_key());
                let is_own = object.fields.borrow().contains_key(&*key);
                if !is_own && (object.has(&key) || is_of_objects(&key)) {
                    return Err(Stop::gap(format_args!("`in` for {key}")));
                }
                is_own.into()
            }
            Value::List(list) if list.has_gaps.get() => return Err(Stop::gap("`in` for a list with empty places")),
            Value::List(list) => match builtins::index(a) {
                Some(index) => (index < list.borrow().len()).into(),
                None if list.members.borrow().contains_key(&a.to_key()) => true.into(),
                None => return Err(Stop::gap("`in` for a list")),
            },
            other => {
                return Err(Stop::type_error(format!("Cannot use 'in' operator to search for {} in {}", a.show(), other.show())));
            }
        },
    })
}

/// The names a function takes from its first argument, which is how tests ask for fixtures.
pub fn wanted_fixtures(function: &Value) -> Flow<Vec<Name>> {
    let Value::Function(closure) = function else { return Ok(Vec::new()) };
    match closure.function.parameters.first().map(|parameter| &parameter.pattern) {
        None => Ok(Vec::new()),
        Some(Pattern::Object { fields, rest: None }) => Ok(fields.iter().map(|(name, _)| Arc::clone(name)).collect()),
        Some(Pattern::Name(name)) if name.starts_with('_') => Ok(Vec::new()),
        Some(_) => Err(Stop::error("the first argument must use object destructuring")),
    }
}
